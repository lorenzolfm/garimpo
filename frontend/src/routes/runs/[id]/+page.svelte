<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import { onDestroy, tick } from "svelte";
  import { CargoLog, type CargoTiming } from "$lib/cargo-log";
  import CargoTimings from "$lib/components/CargoTimings.svelte";
  import TestTimings from "$lib/components/TestTimings.svelte";
  import type { JobTestTimings } from "$lib/proto/garimpo/v1/control";
  import FuzzJobSummaryCard from "$lib/components/FuzzJobSummaryCard.svelte";
  import JobLogViewer from "$lib/components/JobLogViewer.svelte";
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
  import { AlertBanner, LiveRefreshControl } from "$lib/components/ui";
  import { jobStateLabel, runCancelReasonLabel, runStateLabel, runTriggerLabel } from "$lib/labels";
  import {
    formatDuration,
    formatTime,
    formatWorkerLabel,
    isRerunnableJob,
    isTerminalRun,
    shortSha,
    stateTone,
    type JobView,
    type LogChunkView,
    type RunSnapshot,
    type RunView,
  } from "$lib/runs";
  import {
    appendSegment,
    groupByJob,
    hasJobLogOutput,
    joinJobLogText,
    LogChunkDecoder,
    type JobLog,
  } from "$lib/run-log";
  import {
    COPY_FEEDBACK_DURATION_MS,
    clearCopyFeedbackIfMatching,
    copyButtonAriaLabel,
    copyButtonText,
    copyFeedbackCopied,
    copyFeedbackFailed,
    createStreamRetryBudget,
    transitionCancelFlow,
    type CancelFlowState,
    type CopyFeedback,
    type StreamConnection,
  } from "$lib/run-detail-controls";
  import type { ActionData, PageData } from "./$types";

  const PENDING_CHUNKS_MAX = 256;
  let { data, form }: { data: PageData; form: ActionData } = $props();

  const runId = $derived(data.run.id);
  let live = $state<RunSnapshot | null>(null);
  let liveVersion = 0;
  const run = $derived<RunView>(live?.run ?? data.run);
  const jobs = $derived<JobView[]>(live?.jobs ?? data.jobs);
  let timings = $state<Record<string, JobTestTimings>>({});
  type LiveLog = JobLog & { cargo: CargoLog; commands: CargoTiming[] };
  let logs = $state<Record<string, LiveLog>>({});
  let connection = $state<StreamConnection>("connecting");
  let streamProblem = $state<string | null>(null);
  let now = $state(new Date());
  let paused = $state(false);
  let refreshing = false;
  let flushed = $state(0);
  let unfollowed = $state<Record<string, boolean>>({});
  let copyFeedback = $state<CopyFeedback>({ kind: "idle" });
  let copyTimer: ReturnType<typeof setTimeout> | null = null;
  let copyRequestId = 0;
  let destroyed = false;
  let statusAnnouncement = $state("");
  let streamGeneration = $state(0);
  let rerunningJobId = $state<string | null>(null);
  let cancelState = $state<CancelFlowState>("idle");
  let cancelTriggerButton = $state<HTMLButtonElement | undefined>(undefined);
  let keepRunningButton = $state<HTMLButtonElement | undefined>(undefined);

  const decoder = new LogChunkDecoder();
  const lastSeq = new Map<string, bigint>();
  let pending: LogChunkView[] = [];
  let frame: number | undefined;

  function clearCopyTimer() {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
      copyTimer = null;
    }
  }

  function resetCopyFeedback() {
    copyRequestId += 1;
    clearCopyTimer();
    copyFeedback = { kind: "idle" };
  }

  onDestroy(() => {
    destroyed = true;
    clearCopyTimer();
  });

  $effect(() => {
    if (isTerminalRun(run.state)) {
      cancelState = transitionCancelFlow(cancelState, { kind: "run_terminal" });
    }
  });

  function cancelFrame() {
    if (frame !== undefined) {
      cancelAnimationFrame(frame);
      frame = undefined;
    }
  }

  function flush() {
    cancelFrame();
    const batch = pending;
    pending = [];
    for (const [jobId, delta] of groupByJob(batch.map((chunk) => decoder.decode(chunk)))) {
      if (logs[jobId] === undefined) {
        logs[jobId] = { segments: [], bytes: 0, cargo: new CargoLog(), commands: [] };
      }
      const log = logs[jobId];
      for (const segment of delta.segments) {
        log.commands.push(...log.cargo.append(segment));
        appendSegment(log.segments, segment.stream, segment.text);
      }
      log.bytes += delta.bytes;
    }
    flushed += 1;
  }

  function enqueue(chunk: LogChunkView) {
    const seq = BigInt(chunk.seq);
    const previous = lastSeq.get(chunk.jobId);
    if (previous !== undefined && seq <= previous) {
      return;
    }
    lastSeq.set(chunk.jobId, seq);
    pending.push(chunk);
    if (pending.length < PENDING_CHUNKS_MAX) {
      frame ??= requestAnimationFrame(flush);
    } else {
      flush();
    }
  }

  function discardPending() {
    pending = [];
    cancelFrame();
  }

  $effect(() => {
    void runId;
    return () => {
      live = null;
      liveVersion += 1;
      logs = {};
      timings = {};
      unfollowed = {};
      streamProblem = null;
      decoder.clear();
      lastSeq.clear();
      discardPending();
      paused = false;
      connection = "connecting";
      rerunningJobId = null;
      cancelState = transitionCancelFlow(cancelState, { kind: "run_changed" });
      resetCopyFeedback();
      statusAnnouncement = "";
    };
  });

  $effect(() => {
    const currentRunId = runId;
    void streamGeneration;
    if (paused) {
      connection = "paused";
      unfollowed = {};
      return;
    }
    connection = "connecting";
    now = new Date();
    let active = true;
    const onStreamError = createStreamRetryBudget();
    const source = new EventSource(`/runs/${currentRunId}/events`);
    const timer = setInterval(() => {
      now = new Date();
    }, 1_000);
    source.addEventListener("open", () => {
      if (!active) {
        return;
      }
      connection = "live";
    });
    source.addEventListener("reset", () => {
      if (!active) {
        return;
      }
      discardPending();
      logs = {};
      timings = {};
      unfollowed = {};
      decoder.clear();
      lastSeq.clear();
      streamProblem = null;
    });
    source.addEventListener("run", (event) => {
      if (!active) {
        return;
      }
      const snapshot = JSON.parse((event as MessageEvent<string>).data) as RunSnapshot;
      streamProblem = null;
      live = snapshot;
      liveVersion += 1;
    });
    source.addEventListener("log", (event) => {
      if (!active) {
        return;
      }
      enqueue(JSON.parse((event as MessageEvent<string>).data) as LogChunkView);
    });
    source.addEventListener("test-timings", (event) => {
      if (active) {
        const { jobId, report } = JSON.parse((event as MessageEvent<string>).data) as {
          jobId: string;
          report: JobTestTimings;
        };
        timings[jobId] = report;
      }
    });
    source.addEventListener("problem", (event) => {
      if (!active) {
        return;
      }
      const { message } = JSON.parse((event as MessageEvent<string>).data) as { message: string };
      streamProblem = message;
    });
    source.addEventListener("end", () => {
      if (!active) {
        return;
      }
      if (pending.length > 0) {
        flush();
      }
      active = false;
      connection = "ended";
      unfollowed = {};
      statusAnnouncement = "Stream ended.";
      source.close();
      clearInterval(timer);
      if (jobs.some((job) => job.kind === "fuzz")) {
        void invalidateAll();
      }
    });
    source.addEventListener("error", () => {
      if (!active) {
        return;
      }
      connection = onStreamError(source.readyState === EventSource.CLOSED);
      if (connection === "disconnected") {
        if (pending.length > 0) {
          flush();
        }
        active = false;
        source.close();
        clearInterval(timer);
        unfollowed = {};
        statusAnnouncement = "Stream disconnected.";
      }
    });
    return () => {
      active = false;
      source.close();
      clearInterval(timer);
      discardPending();
    };
  });

  function togglePause() {
    if (connection === "ended" || connection === "disconnected") {
      return;
    }
    paused = !paused;
    if (paused) {
      connection = "paused";
      unfollowed = {};
    } else {
      connection = "connecting";
    }
  }

  async function refresh() {
    if (refreshing) {
      return;
    }
    const startedRunId = runId;
    const versionBeforeRefresh = liveVersion;
    now = new Date();
    refreshing = true;
    try {
      await invalidateAll();
      if (!destroyed && runId === startedRunId && liveVersion === versionBeforeRefresh) {
        live = null;
      }
    } catch (caught) {
      console.error("Refreshing run failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  function setUnfollowed(job: JobView, value: boolean) {
    unfollowed[job.id] = value;
    statusAnnouncement = value
      ? `Auto-scroll paused for ${job.name}.`
      : `Following live logs for ${job.name}.`;
  }

  function onRerunSucceeded(jobName: string, versionBeforeRerun: number) {
    if (liveVersion === versionBeforeRerun) {
      live = null;
    }
    streamGeneration += 1;
    statusAnnouncement = `Rerunning ${jobName}.`;
  }

  function scheduleCopyFeedbackReset(jobId: string, announcement: string) {
    clearCopyTimer();
    copyTimer = setTimeout(() => {
      copyFeedback = clearCopyFeedbackIfMatching(copyFeedback, jobId);
      if (statusAnnouncement === announcement) {
        statusAnnouncement = "";
      }
      copyTimer = null;
    }, COPY_FEEDBACK_DURATION_MS);
  }

  async function copyLogs(job: JobView) {
    const text = joinJobLogText(logs[job.id]);
    if (text.length === 0) {
      return;
    }
    const requestId = ++copyRequestId;
    try {
      if (typeof navigator === "undefined" || navigator.clipboard === undefined) {
        throw new Error("Clipboard API is unavailable in this browser context.");
      }
      await navigator.clipboard.writeText(text);
      if (destroyed || requestId !== copyRequestId) {
        return;
      }
      const announcement = `Copied logs for ${job.name}.`;
      copyFeedback = copyFeedbackCopied(job.id);
      statusAnnouncement = announcement;
      scheduleCopyFeedbackReset(job.id, announcement);
    } catch (caught) {
      console.error("Copying job logs failed:", caught);
      if (destroyed || requestId !== copyRequestId) {
        return;
      }
      const announcement = `Could not copy logs for ${job.name}.`;
      copyFeedback = copyFeedbackFailed(job.id);
      statusAnnouncement = announcement;
      scheduleCopyFeedbackReset(job.id, announcement);
    }
  }

  async function openCancelConfirmation() {
    cancelState = transitionCancelFlow(cancelState, { kind: "request" });
    statusAnnouncement = `Confirm cancellation for run #${run.id}.`;
    await tick();
    if (!destroyed && cancelState === "confirming") {
      keepRunningButton?.focus();
    }
  }

  async function dismissCancelConfirmation() {
    if (cancelState !== "confirming") {
      return;
    }
    cancelState = transitionCancelFlow(cancelState, { kind: "dismiss" });
    statusAnnouncement = `Kept run #${run.id} running.`;
    await tick();
    if (!destroyed && cancelState === "idle") {
      cancelTriggerButton?.focus();
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && cancelState === "confirming") {
      void dismissCancelConfirmation();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<section class="space-y-6">
  <span class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {statusAnnouncement}
  </span>

  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="space-y-1">
      <a
        href="/runs"
        class="-ml-2 inline-flex min-h-9 items-center gap-1.5 rounded px-2 text-xs font-medium
               text-fg-secondary transition-colors hover:bg-zinc-900 hover:text-fg-primary"
      >
        ← Runs
      </a>
      <h1 class="flex flex-wrap items-center gap-3 text-2xl font-semibold tracking-tight">
        Run #{run.id}
        <span class={`rounded border px-2 py-0.5 font-mono text-sm ${stateTone(run.state)}`}>
          {runStateLabel(run.state)}
        </span>
        {#if data.project?.mode === "shadow"}
          <span
            class="rounded border border-violet-500/40 bg-violet-500/10 px-2 py-0.5 font-mono
                   text-xs uppercase text-violet-300"
          >
            shadow
          </span>
        {/if}
      </h1>
      <p class="font-mono text-xs text-fg-secondary">
        {#if data.project}
          <a
            href={`/projects/${data.project.slug}`}
            class="underline-offset-2 hover:text-fg-primary hover:underline">{data.project.slug}</a
          >
        {:else}
          project {run.projectId}
        {/if}
        ·
        {run.refName.replace(/^refs\/heads\//, "")} ·
        {#if data.project}
          <a
            href={`https://github.com/${data.project.repository}/commit/${run.headSha}`}
            class="hover:text-fg-primary"
            rel="noreferrer"
            target="_blank">{shortSha(run.headSha)}</a
          >
        {:else}
          {shortSha(run.headSha)}
        {/if}
        · {runTriggerLabel(run.trigger)} by {run.actor}{#if run.priority}
          · {run.priority} priority{/if}
      </p>
      <p class="text-xs text-fg-muted">
        created {formatTime(run.createdAt)} · took {formatDuration(
          run.startedAt,
          run.finishedAt,
          now,
        )}
        {#if run.cancelReason}· cancel reason: {runCancelReasonLabel(run.cancelReason)}{/if}
      </p>
      {#if data.project?.mode === "shadow"}
        <p
          class="inline-block rounded border border-violet-500/30 bg-violet-500/10 px-2.5 py-1
                 text-xs text-violet-200"
        >
          Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating
          projects.
        </p>
      {/if}
    </div>

    <div class="flex flex-wrap items-center gap-3">
      {#if connection === "ended"}
        <span class="font-mono text-xs text-fg-muted">stream ended</span>
      {:else if connection === "disconnected"}
        <span class="font-mono text-xs text-fg-muted" aria-live="polite">
          <span class="text-rose-400">●</span> disconnected
        </span>
        <div class="flex items-center gap-2">
          <a
            href={`/login?next=${encodeURIComponent(`/runs/${data.run.id}`)}`}
            class="inline-flex min-h-9 items-center rounded border border-zinc-700 bg-zinc-900
                   px-2.5 text-xs font-medium text-zinc-200 transition-colors
                   hover:border-amber-400/60 hover:text-amber-300"
          >
            Sign in again
          </a>
          <button
            type="button"
            onclick={() => {
              statusAnnouncement = "Reloading stream.";
              streamGeneration += 1;
            }}
            class="inline-flex min-h-9 items-center rounded border border-zinc-700 bg-zinc-900
                   px-2.5 text-xs font-medium text-zinc-300 transition-colors
                   hover:border-zinc-600 hover:text-zinc-100"
          >
            Reload stream
          </button>
        </div>
      {:else}
        <LiveRefreshControl
          paused={connection === "paused"}
          status={connection === "paused" ? "live" : connection}
          onToggle={togglePause}
          onRefresh={() => void refresh()}
        />
      {/if}
      {#if !isTerminalRun(run.state)}
        {#if cancelState !== "idle"}
          {@const submittingCancel = cancelState === "submitting"}
          <div
            role="group"
            aria-label={`Confirm cancellation for run #${run.id}`}
            class="flex flex-wrap items-center gap-2"
          >
            <form
              method="POST"
              action="?/cancel"
              use:enhance={() => {
                const submittedRunId = data.run.id;
                cancelState = transitionCancelFlow(cancelState, { kind: "submit" });
                return async ({ update }) => {
                  try {
                    await update();
                  } finally {
                    if (data.run.id === submittedRunId) {
                      cancelState = transitionCancelFlow(cancelState, { kind: "settled" });
                    }
                  }
                };
              }}
            >
              <button
                type="submit"
                disabled={submittingCancel}
                class="inline-flex min-h-9 items-center rounded border border-rose-500/50
                       bg-rose-500/15 px-3.5 text-xs font-medium text-rose-200 transition-colors
                       hover:bg-rose-500/25 disabled:cursor-not-allowed disabled:opacity-60"
              >
                {submittingCancel ? "Cancelling…" : "Confirm cancel"}
              </button>
            </form>
            <button
              bind:this={keepRunningButton}
              type="button"
              disabled={submittingCancel}
              onclick={() => void dismissCancelConfirmation()}
              class="inline-flex min-h-9 items-center rounded border border-zinc-700 bg-zinc-900
                     px-3.5 text-xs font-medium text-zinc-200 transition-colors
                     hover:border-zinc-600 hover:bg-zinc-800 disabled:cursor-not-allowed
                     disabled:opacity-60"
            >
              Keep running
            </button>
          </div>
        {:else}
          <button
            bind:this={cancelTriggerButton}
            type="button"
            onclick={() => void openCancelConfirmation()}
            class="inline-flex min-h-9 items-center rounded border border-zinc-700 bg-zinc-900
                   px-3.5 text-xs font-medium text-zinc-200 transition-colors
                   hover:border-rose-500/60 hover:text-rose-300"
          >
            Cancel run
          </button>
        {/if}
      {/if}
    </div>
  </div>

  {#if form?.problem}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}
  {#if streamProblem}
    <AlertBanner tone="error">{streamProblem}</AlertBanner>
  {/if}

  {#each jobs as job (job.id)}
    {@const log = logs[job.id]}
    {@const report = timings[job.id]}
    {@const fuzzSummary = data.fuzzSummaries?.[job.id]}
    {@const hasOutput = hasJobLogOutput(log)}
    {@const workerLabel = formatWorkerLabel(job.workerId, data.workerNames)}
    <article
      id={`job-${job.id}`}
      class="scroll-mt-20 overflow-hidden rounded-lg border border-zinc-800 bg-zinc-900/40"
    >
      <header
        class="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800 px-4 py-3"
      >
        <div class="flex flex-wrap items-center gap-2.5">
          <span class="font-mono text-sm font-semibold">{job.name}</span>
          <span class={`rounded border px-2 py-0.5 font-mono text-xs ${stateTone(job.state)}`}>
            {jobStateLabel(job.state)}
          </span>
          {#if job.exitCode !== null}
            <span class="font-mono text-xs text-fg-secondary">exit {job.exitCode}</span>
          {/if}
          {#if unfollowed[job.id]}
            <span
              class="rounded border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 font-mono
                     text-xs text-amber-300"
            >
              Auto-scroll paused
            </span>
          {/if}
        </div>
        <div class="flex flex-wrap items-center gap-3">
          <div class="font-mono text-xs text-fg-muted">
            attempt {job.attempt}/{job.maxAttempts}
            {#if workerLabel !== null}· {workerLabel}{/if}
            · {formatDuration(job.startedAt, job.finishedAt, now)}
            {#if log}· {(log.bytes / 1024).toFixed(1)} KiB{/if}
          </div>
          <button
            type="button"
            disabled={!hasOutput}
            aria-label={copyButtonAriaLabel(copyFeedback, job.id, job.name)}
            onclick={() => void copyLogs(job)}
            class="inline-flex min-h-9 items-center gap-1.5 rounded border border-zinc-700
                   bg-zinc-900 px-3 text-xs font-medium text-zinc-200 transition-colors
                   hover:border-zinc-600 hover:bg-zinc-800 disabled:cursor-not-allowed
                   disabled:opacity-50"
          >
            <svg
              aria-hidden="true"
              viewBox="0 0 16 16"
              fill="none"
              stroke="currentColor"
              stroke-width="1.5"
              class="h-3.5 w-3.5 shrink-0"
            >
              <rect x="5.5" y="5.5" width="8" height="8" rx="1.25" />
              <path
                d="M10.5 5.5V3.75A1.25 1.25 0 0 0 9.25 2.5h-5.5
                   A1.25 1.25 0 0 0 2.5 3.75v5.5a1.25 1.25 0 0 0 1.25 1.25H5.5"
              />
            </svg>
            <span>{copyButtonText(copyFeedback, job.id)}</span>
          </button>
          {#if isRerunnableJob(job.state)}
            <form
              method="POST"
              action="?/rerun"
              use:enhance={() => {
                const submittedRunId = data.run.id;
                const submittedJobId = job.id;
                const submittedJobName = job.name;
                const versionBeforeRerun = liveVersion;
                rerunningJobId = submittedJobId;
                return async ({ result, update }) => {
                  try {
                    await update({ reset: false });
                    if (!destroyed && result.type === "success" && data.run.id === submittedRunId) {
                      onRerunSucceeded(submittedJobName, versionBeforeRerun);
                    }
                  } finally {
                    if (data.run.id === submittedRunId && rerunningJobId === submittedJobId) {
                      rerunningJobId = null;
                    }
                  }
                };
              }}
            >
              <input type="hidden" name="jobId" value={job.id} />
              <button
                type="submit"
                disabled={rerunningJobId !== null}
                aria-label={`Rerun job ${job.name}`}
                class="inline-flex min-h-9 items-center rounded border border-amber-400/50
                       bg-amber-400/5 px-3 text-xs font-medium text-amber-300 transition-colors
                       hover:border-amber-400 hover:bg-amber-400/15 disabled:cursor-not-allowed
                       disabled:opacity-50"
              >
                {rerunningJobId === job.id ? "Rerunning…" : "Rerun job"}
              </button>
            </form>
          {/if}
        </div>
      </header>
      {#if job.summary}
        <MarkdownSummary content={job.summary} />
      {/if}
      {#if fuzzSummary}
        <FuzzJobSummaryCard summary={fuzzSummary} projectSlug={data.project?.slug ?? null} />
      {/if}
      {#if job.finishedAt && report?.attempt === job.attempt}
        <TestTimings suites={report.suites} />
      {/if}
      {#if log?.commands.length}
        <CargoTimings timings={log.commands} />
      {/if}
      <JobLogViewer
        runId={run.id}
        {job}
        {log}
        {flushed}
        {connection}
        unfollowed={unfollowed[job.id] === true}
        onUnfollowedChange={(value) => setUnfollowed(job, value)}
      />
    </article>
  {/each}
</section>
