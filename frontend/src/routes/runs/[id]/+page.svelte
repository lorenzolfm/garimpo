<script lang="ts">
  import { enhance } from "$app/forms";
  import JobLogViewer from "$lib/components/JobLogViewer.svelte";
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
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
  import { appendSegment, groupByJob, LogChunkDecoder, type JobLog } from "$lib/run-log";
  import type { ActionData, PageData } from "./$types";

  const PENDING_CHUNKS_MAX = 256;

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let live = $state<RunSnapshot | null>(null);
  const run = $derived<RunView>(live?.run ?? data.run);
  const jobs = $derived<JobView[]>(live?.jobs ?? data.jobs);
  let logs = $state<Record<string, JobLog>>({});
  let connection = $state<"connecting" | "live" | "ended" | "retrying">("connecting");
  let problems = $state<string[]>([]);
  let now = $state(new Date());
  let flushed = $state(0);
  let unfollowed = $state<Record<string, boolean>>({});
  let streamGeneration = $state(0);
  let rerunningJobId = $state<string | null>(null);

  const decoder = new LogChunkDecoder();
  let pending: LogChunkView[] = [];
  let frame: number | undefined;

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
        logs[jobId] = { segments: [], bytes: 0 };
      }
      const log = logs[jobId];
      for (const segment of delta.segments) {
        appendSegment(log.segments, segment.stream, segment.text);
      }
      log.bytes += delta.bytes;
    }
    flushed += 1;
  }

  function enqueue(chunk: LogChunkView) {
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

  function reconnectStream() {
    connection = "connecting";
    streamGeneration += 1;
  }

  $effect(() => {
    const runId = data.run.id;
    void streamGeneration;
    connection = "connecting";
    const source = new EventSource(`/runs/${runId}/events`);
    source.addEventListener("open", () => {
      connection = "live";
    });
    source.addEventListener("reset", () => {
      discardPending();
      logs = {};
      decoder.clear();
      problems = [];
    });
    source.addEventListener("run", (event) => {
      const snapshot = JSON.parse((event as MessageEvent<string>).data) as RunSnapshot;
      live = snapshot;
    });
    source.addEventListener("log", (event) => {
      enqueue(JSON.parse((event as MessageEvent<string>).data) as LogChunkView);
    });
    source.addEventListener("problem", (event) => {
      const { message } = JSON.parse((event as MessageEvent<string>).data) as { message: string };
      problems = [...problems, message];
    });
    source.addEventListener("end", () => {
      connection = "ended";
      source.close();
    });
    source.addEventListener("error", () => {
      if (connection !== "ended") {
        connection = "retrying";
      }
    });
    const timer = setInterval(() => {
      now = new Date();
    }, 1_000);
    return () => {
      source.close();
      clearInterval(timer);
      discardPending();
    };
  });
</script>

<section class="space-y-6">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="space-y-1">
      <a href="/runs" class="text-xs text-fg-secondary hover:text-zinc-300">← Runs</a>
      <h1 class="flex items-center gap-3 text-2xl font-semibold tracking-tight">
        Run #{run.id}
        <span class={`rounded border px-2 py-0.5 font-mono text-sm ${stateTone(run.state)}`}>
          {run.state}
        </span>
      </h1>
      <p class="font-mono text-xs text-zinc-400">
        {data.project?.slug ?? `project ${run.projectId}`} ·
        {run.refName.replace(/^refs\/heads\//, "")} ·
        {#if data.project}
          <a
            href={`https://github.com/${data.project.repository}/commit/${run.headSha}`}
            class="hover:text-zinc-200"
            rel="noreferrer"
            target="_blank">{shortSha(run.headSha)}</a
          >
        {:else}
          {shortSha(run.headSha)}
        {/if}
        · {run.trigger} by {run.actor}
      </p>
      <p class="text-xs text-fg-muted">
        created {formatTime(run.createdAt)} · took {formatDuration(
          run.startedAt,
          run.finishedAt,
          now,
        )}
        {#if run.cancelReason}· cancel reason: {run.cancelReason}{/if}
      </p>
    </div>

    <div class="flex items-center gap-3">
      <span class="font-mono text-xs text-fg-muted" aria-live="polite">
        {#if connection === "live"}
          <span class="text-emerald-400">●</span> live
        {:else if connection === "retrying"}
          <span class="text-amber-400">●</span> reconnecting
        {:else if connection === "ended"}
          stream ended
        {:else}
          connecting
        {/if}
      </span>
      {#if !isTerminalRun(run.state)}
        <form method="POST" action="?/cancel" use:enhance>
          <button
            type="submit"
            class="rounded border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium
                   text-zinc-300 transition-colors hover:border-rose-500/60 hover:text-rose-300"
          >
            Cancel run
          </button>
        </form>
      {/if}
    </div>
  </div>

  {#if form?.problem}
    <p
      role="alert"
      class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300"
    >
      {form.problem}
    </p>
  {/if}
  {#each problems as message, index (index)}
    <p
      role="alert"
      class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300"
    >
      {message}
    </p>
  {/each}

  {#each jobs as job (job.id)}
    {@const log = logs[job.id]}
    {@const workerLabel = formatWorkerLabel(job.workerId, data.workerNames)}
    <article class="overflow-hidden rounded-lg border border-zinc-800 bg-zinc-900/40">
      <header
        class="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800
               bg-zinc-900/60 px-4 py-3"
      >
        <div class="flex items-center gap-3">
          <span class="font-mono text-sm font-semibold">{job.name}</span>
          <span class={`rounded border px-2 py-0.5 font-mono text-xs ${stateTone(job.state)}`}>
            {job.state}
          </span>
          {#if job.exitCode !== null}
            <span class="font-mono text-xs text-zinc-400">exit {job.exitCode}</span>
          {/if}
        </div>
        <div class="flex flex-wrap items-center gap-3">
          <div class="font-mono text-xs text-fg-muted">
            attempt {job.attempt}/{job.maxAttempts}
            {#if workerLabel !== null}· {workerLabel}{/if}
            · {formatDuration(job.startedAt, job.finishedAt, now)}
            {#if log}· {(log.bytes / 1024).toFixed(1)} KiB{/if}
          </div>
          {#if isRerunnableJob(job.state)}
            <form
              method="POST"
              action="?/rerun"
              use:enhance={() => {
                rerunningJobId = job.id;
                return async ({ result, update }) => {
                  rerunningJobId = null;
                  if (result.type === "success") {
                    const payload = result.data as
                      { run?: RunView | null; job?: JobView | null } | undefined;
                    if (payload?.run && payload?.job) {
                      const updatedJob = payload.job;
                      live = {
                        run: payload.run,
                        jobs: jobs.map((candidate) =>
                          candidate.id === updatedJob.id ? updatedJob : candidate,
                        ),
                      };
                    }
                    unfollowed[job.id] = false;
                    await update({ reset: false });
                    reconnectStream();
                  } else {
                    await update({ reset: false });
                  }
                };
              }}
            >
              <input type="hidden" name="jobId" value={job.id} />
              <button
                type="submit"
                disabled={rerunningJobId === job.id}
                class="rounded-md border border-amber-400/50 bg-amber-400/5 px-3 py-1 text-xs
                       font-medium text-amber-300 transition-colors hover:border-amber-400
                       hover:bg-amber-400/15 disabled:cursor-not-allowed disabled:opacity-50"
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
      <JobLogViewer
        runId={run.id}
        jobId={job.id}
        jobName={job.name}
        jobState={job.state}
        segments={log?.segments ?? []}
        appended={flushed}
        unfollowed={unfollowed[job.id] === true}
        onUnfollowedChange={(value) => {
          unfollowed[job.id] = value;
        }}
      />
    </article>
  {/each}
</section>
