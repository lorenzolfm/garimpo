<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import { onDestroy, tick } from "svelte";
  import { CargoLog, type CargoTiming } from "$lib/cargo-log";
  import CargoTimings from "$lib/components/CargoTimings.svelte";
  import TestTimings from "$lib/components/TestTimings.svelte";
  import type { JobTestTimings } from "$lib/proto/garimpo/v1/control";
  import MutationReport from "$lib/components/MutationReport.svelte";
  import FuzzJobSummaryCard from "$lib/components/FuzzJobSummaryCard.svelte";
  import JobLogViewer from "$lib/components/JobLogViewer.svelte";
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
  import {
    AlertBanner,
    Button,
    LiveRefreshControl,
    PageHeader,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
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
  const incomplete = $derived(
    run.state === "succeeded" && jobs.some((job) => job.state === "incomplete"),
  );
  const runTone = $derived(stateTone(incomplete ? "incomplete" : run.state));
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
  let rerunningRunMode = $state<"failed_only" | "all" | null>(null);
  const rerunInFlight = $derived(rerunningJobId !== null || rerunningRunMode !== null);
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
      rerunningRunMode = null;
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
      if (jobs.some((job) => job.kind === "fuzz" || job.kind === "mutation")) {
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
    paused = false;
    streamGeneration += 1;
    statusAnnouncement = `Rerunning ${jobName}.`;
  }

  function onRunRerunSucceeded(mode: "failed_only" | "all", versionBeforeRerun: number) {
    if (liveVersion === versionBeforeRerun) {
      live = null;
    }
    paused = false;
    streamGeneration += 1;
    statusAnnouncement =
      mode === "failed_only"
        ? `Rerunning failed jobs for run #${run.id}.`
        : `Rerunning all jobs for run #${run.id}.`;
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

<div class="space-y-6">
  <span class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {statusAnnouncement}
  </span>

  <PageHeader title={`Run #${run.id}`}>
    {#snippet eyebrow()}
      <a
        href="/runs"
        class="-ml-2 inline-flex min-h-9 items-center gap-1.5 rounded-control px-2 font-mono
               text-xs font-medium text-fg-secondary transition-colors hover:bg-surface-elevated
               hover:text-fg-primary"
      >
        ← Runs
      </a>
    {/snippet}

    <span class="block font-mono text-xs text-fg-secondary">
      {#if data.project}
        <a
          href={`/projects/${data.project.slug}`}
          class="rounded-sm underline-offset-2 transition-colors hover:text-fg-primary
                 hover:underline">{data.project.slug}</a
        >
      {:else}
        project {run.projectId}
      {/if}
      ·
      {run.refName.replace(/^refs\/heads\//, "")} ·
      {#if data.project}
        <a
          href={`https://github.com/${data.project.repository}/commit/${run.headSha}`}
          class="rounded-sm text-accent transition-colors hover:text-accent-hover"
          rel="noreferrer"
          target="_blank">{shortSha(run.headSha)}</a
        >
      {:else}
        {shortSha(run.headSha)}
      {/if}
      · {runTriggerLabel(run.trigger)} by {run.actor}{#if run.priority}
        · {run.priority} priority{/if}
    </span>
    <span class="mt-1 block font-mono text-xs text-fg-muted">
      created {formatTime(run.createdAt)} · took {formatDuration(
        run.startedAt,
        run.finishedAt,
        now,
      )}
      {#if run.cancelReason}· cancel reason: {runCancelReasonLabel(run.cancelReason)}{/if}
    </span>
    {#each data.mcpActions as action}
      {@const label =
        {
          trigger_run: "triggered",
          rerun_job: "rerun",
          cancel_run: "cancelled",
          acknowledge_crash: "crash acknowledged",
        }[action.tool] ?? action.tool}
      <span class="mt-1 block font-mono text-xs text-fg-muted">
        {label} by mcp:{action.name} · {formatTime(action.at)}
      </span>
    {/each}
    {#if data.project?.mode === "shadow"}
      <span
        class="mt-2 inline-block rounded-control border border-status-info-border
               bg-status-info-bg px-2.5 py-1 text-xs text-status-info-text"
      >
        Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating
        projects.
      </span>
    {/if}

    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <StatusBadge
          tone={runTone}
          label={incomplete ? jobStateLabel("incomplete") : runStateLabel(run.state)}
          size="sm"
        />
        {#if data.project?.mode === "shadow"}
          <StatusBadge tone="info" label="shadow" size="sm" live={false} />
        {/if}
        {#if connection === "ended"}
          <span class="font-mono text-xs text-fg-muted">stream ended</span>
        {:else if connection === "disconnected"}
          <span class="font-mono text-xs text-fg-muted" aria-live="polite">
            <span class="text-status-error-dot">●</span> disconnected
          </span>
          <div class="flex items-center gap-2">
            <Button
              href={`/login?next=${encodeURIComponent(`/runs/${data.run.id}`)}`}
              variant="secondary"
              size="sm"
              class="min-h-9"
            >
              Sign in again
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              class="min-h-9"
              onclick={() => {
                statusAnnouncement = "Reloading stream.";
                streamGeneration += 1;
              }}
            >
              Reload stream
            </Button>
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
                <Button
                  type="submit"
                  variant="danger"
                  size="sm"
                  class="min-h-9"
                  disabled={submittingCancel}
                >
                  {submittingCancel ? "Cancelling…" : "Confirm cancel"}
                </Button>
              </form>
              <button
                bind:this={keepRunningButton}
                type="button"
                disabled={submittingCancel}
                onclick={() => void dismissCancelConfirmation()}
                class="inline-flex min-h-9 items-center rounded-control border border-border-default
                       bg-surface-elevated px-3.5 text-xs font-medium text-fg-primary
                       transition-colors hover:border-border-strong hover:bg-surface
                       disabled:cursor-not-allowed disabled:opacity-60"
              >
                Keep running
              </button>
            </div>
          {:else}
            <button
              bind:this={cancelTriggerButton}
              type="button"
              onclick={() => void openCancelConfirmation()}
              class="inline-flex min-h-9 items-center rounded-control border border-border-default
                     bg-surface-elevated px-3.5 text-xs font-medium text-fg-primary
                     transition-colors hover:border-status-error-border
                     hover:text-status-error-text"
            >
              Cancel run
            </button>
          {/if}
        {:else}
          <div class="flex flex-wrap items-center gap-2">
            {#if run.state === "failed" || run.state === "cancelled"}
              <form
                method="POST"
                action="?/rerunRun"
                use:enhance={() => {
                  const submittedRunId = data.run.id;
                  const versionBeforeRerun = liveVersion;
                  rerunningRunMode = "failed_only";
                  return async ({ result, update }) => {
                    try {
                      await update({ reset: false });
                      if (
                        !destroyed &&
                        result.type === "success" &&
                        data.run.id === submittedRunId
                      ) {
                        onRunRerunSucceeded("failed_only", versionBeforeRerun);
                      }
                    } finally {
                      if (data.run.id === submittedRunId && rerunningRunMode === "failed_only") {
                        rerunningRunMode = null;
                      }
                    }
                  };
                }}
              >
                <input type="hidden" name="mode" value="failed_only" />
                <button
                  type="submit"
                  disabled={rerunInFlight}
                  class="inline-flex min-h-9 items-center rounded-control border
                         border-status-warning-border bg-status-warning-bg px-3.5 text-xs
                         font-medium text-status-warning-text transition-colors hover:border-accent
                         hover:bg-surface-elevated disabled:cursor-not-allowed disabled:opacity-50"
                >
                  {rerunningRunMode === "failed_only" ? "Rerunning failed…" : "Rerun failed jobs"}
                </button>
              </form>
            {/if}
            <form
              method="POST"
              action="?/rerunRun"
              use:enhance={() => {
                const submittedRunId = data.run.id;
                const versionBeforeRerun = liveVersion;
                rerunningRunMode = "all";
                return async ({ result, update }) => {
                  try {
                    await update({ reset: false });
                    if (!destroyed && result.type === "success" && data.run.id === submittedRunId) {
                      onRunRerunSucceeded("all", versionBeforeRerun);
                    }
                  } finally {
                    if (data.run.id === submittedRunId && rerunningRunMode === "all") {
                      rerunningRunMode = null;
                    }
                  }
                };
              }}
            >
              <input type="hidden" name="mode" value="all" />
              <button
                type="submit"
                disabled={rerunInFlight}
                class="inline-flex min-h-9 items-center rounded-control border
                       border-border-default bg-surface-elevated px-3.5 text-xs font-medium
                       text-fg-primary transition-colors hover:border-border-strong
                       hover:bg-surface disabled:cursor-not-allowed disabled:opacity-50"
              >
                {rerunningRunMode === "all" ? "Rerunning all…" : "Rerun all jobs"}
              </button>
            </form>
          </div>
        {/if}
      </div>
    {/snippet}
  </PageHeader>

  {#if form?.problem}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}
  {#if streamProblem}
    <AlertBanner tone="error">{streamProblem}</AlertBanner>
  {/if}

  {#each jobs as job (job.id)}
    {@const log = logs[job.id]}
    {@const report = timings[job.id]}
    {@const mutation = data.mutations?.find((item) => item.jobId === job.id)}
    {@const fuzzSummary = data.fuzzSummaries?.[job.id]}
    {@const hasOutput = hasJobLogOutput(log)}
    {@const workerLabel = formatWorkerLabel(job.workerId, data.workerNames)}
    <SurfaceCard
      as="article"
      id={`job-${job.id}`}
      padding="none"
      class="scroll-mt-20 overflow-hidden"
    >
      <header
        class="flex flex-wrap items-center justify-between gap-3 border-b border-border-subtle
               bg-surface-header/60 px-5 py-3"
      >
        <div class="flex flex-wrap items-center gap-2.5">
          <h2 class="font-mono text-sm font-semibold wrap-anywhere text-fg-primary">{job.name}</h2>
          <StatusBadge
            tone={stateTone(job.state)}
            label={jobStateLabel(job.state)}
            size="sm"
            live={false}
          />
          {#if job.exitCode !== null}
            <span class="font-mono text-xs text-fg-secondary">exit {job.exitCode}</span>
          {/if}
          {#if unfollowed[job.id]}
            <StatusBadge tone="warning" label="Auto-scroll paused" size="sm" live={false} />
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
            class="inline-flex min-h-9 items-center gap-1.5 rounded-control border
                   border-border-default bg-surface-elevated px-3 text-xs font-medium
                   text-fg-primary transition-colors hover:border-border-strong hover:bg-surface
                   disabled:cursor-not-allowed disabled:opacity-50"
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
          {#if run.state !== "succeeded" && isRerunnableJob(job.state)}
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
                disabled={rerunInFlight}
                aria-label={`Rerun job ${job.name}`}
                class="inline-flex min-h-9 items-center rounded-control border
                       border-status-warning-border bg-status-warning-bg px-3 text-xs font-medium
                       text-status-warning-text transition-colors hover:border-accent
                       hover:bg-surface-elevated disabled:cursor-not-allowed disabled:opacity-50"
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
      {#if mutation}
        <MutationReport report={mutation} />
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
    </SurfaceCard>
  {/each}
</div>
