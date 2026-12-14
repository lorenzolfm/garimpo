<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    AlertBanner,
    Button,
    PageHeader,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import {
    formatDuration,
    formatTime,
    isTerminalRun,
    shortSha,
    stateTone,
    type JobView,
    type LogChunkView,
    type LogStreamName,
    type RunSnapshot,
    type RunView,
  } from "$lib/runs";
  import type { ActionData, PageData } from "./$types";

  type Segment = { stream: LogStreamName; text: string };
  type JobLog = { segments: Segment[]; bytes: number };

  const ANSI = /\x1b\[[0-9;?]*[ -/]*[@-~]/g;
  const SCROLL_SLACK_PX = 48;
  const LOG_CLASS =
    "max-h-[65vh] overflow-auto bg-canvas px-4 py-3 font-mono text-xs leading-relaxed " +
    "whitespace-pre-wrap break-all";

  function placeholder(state: string): string {
    return state === "queued" ? "Waiting for a worker…" : "No output yet.";
  }

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let live = $state<RunSnapshot | null>(null);
  const run = $derived<RunView>(live?.run ?? data.run);
  const jobs = $derived<JobView[]>(live?.jobs ?? data.jobs);
  let logs = $state<Record<string, JobLog>>({});
  let connection = $state<"connecting" | "live" | "ended" | "retrying">("connecting");
  let problems = $state<string[]>([]);
  let now = $state(new Date());
  let appended = $state(0);
  let panes = $state<Record<string, HTMLElement | undefined>>({});
  let unfollowed = $state<Record<string, boolean>>({});

  const decoders = new Map<string, TextDecoder>();

  function decoderFor(jobId: string, stream: LogStreamName): TextDecoder {
    const key = `${jobId}:${stream}`;
    let decoder = decoders.get(key);
    if (decoder === undefined) {
      decoder = new TextDecoder("utf-8");
      decoders.set(key, decoder);
    }
    return decoder;
  }

  function append(chunk: LogChunkView) {
    const binary = atob(chunk.data);
    const bytes = Uint8Array.from(binary, (char) => char.charCodeAt(0));
    const text = decoderFor(chunk.jobId, chunk.stream)
      .decode(bytes, { stream: true })
      .replace(ANSI, "");
    const log = logs[chunk.jobId] ?? { segments: [], bytes: 0 };
    const last = log.segments.at(-1);
    if (last !== undefined && last.stream === chunk.stream) {
      last.text += text;
    } else {
      log.segments.push({ stream: chunk.stream, text });
    }
    log.bytes += bytes.length;
    logs[chunk.jobId] = log;
    appended += 1;
  }

  $effect(() => {
    const source = new EventSource(`/runs/${data.run.id}/events`);
    source.addEventListener("open", () => {
      connection = "live";
    });
    source.addEventListener("reset", () => {
      logs = {};
      decoders.clear();
      problems = [];
    });
    source.addEventListener("run", (event) => {
      const snapshot = JSON.parse((event as MessageEvent<string>).data) as RunSnapshot;
      live = snapshot;
    });
    source.addEventListener("log", (event) => {
      append(JSON.parse((event as MessageEvent<string>).data) as LogChunkView);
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
    };
  });

  $effect(() => {
    void appended;
    for (const [jobId, pane] of Object.entries(panes)) {
      if (pane !== undefined && unfollowed[jobId] !== true) {
        pane.scrollTop = pane.scrollHeight;
      }
    }
  });

  function onScroll(jobId: string, pane: HTMLElement) {
    unfollowed[jobId] = pane.scrollHeight - pane.scrollTop - pane.clientHeight >= SCROLL_SLACK_PX;
  }

  function streamClass(stream: LogStreamName): string {
    switch (stream) {
      case "stderr":
        return "text-fg-secondary";
      case "system":
        return "text-accent-hover/80";
      default:
        return "text-fg-primary";
    }
  }
</script>

<div class="space-y-6">
  <div>
    <a
      href="/runs"
      class="text-xs font-medium text-fg-muted transition-colors hover:text-fg-primary">← Runs</a
    >
  </div>

  <PageHeader title={`Run #${run.id}`}>
    <span class="block font-mono text-xs text-fg-secondary">
      {data.project?.slug ?? `project ${run.projectId}`} ·
      {run.refName.replace(/^refs\/heads\//, "")} ·
      {#if data.project}
        <a
          href={`https://github.com/${data.project.repository}/commit/${run.headSha}`}
          class="transition-colors hover:text-fg-primary"
          rel="noreferrer"
          target="_blank">{shortSha(run.headSha)}</a
        >
      {:else}
        {shortSha(run.headSha)}
      {/if}
      · {run.trigger} by {run.actor}
    </span>
    <span class="mt-1 block text-xs text-fg-muted">
      created {formatTime(run.createdAt)} · took {formatDuration(
        run.startedAt,
        run.finishedAt,
        now,
      )}
      {#if run.cancelReason}· cancel reason: {run.cancelReason}{/if}
    </span>

    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <StatusBadge tone={stateTone(run.state)} label={run.state} />
        <span class="font-mono text-xs text-fg-muted" aria-live="polite">
          {#if connection === "live"}
            <span class="text-status-ok-dot">●</span> live
          {:else if connection === "retrying"}
            <span class="text-status-warning-dot">●</span> reconnecting
          {:else if connection === "ended"}
            stream ended
          {:else}
            connecting
          {/if}
        </span>
        {#if !isTerminalRun(run.state)}
          <form method="POST" action="?/cancel" use:enhance>
            <Button type="submit" variant="destructive" size="sm">Cancel run</Button>
          </form>
        {/if}
      </div>
    {/snippet}
  </PageHeader>

  {#if form?.problem}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}
  {#each problems as message, index (index)}
    <AlertBanner tone="error">{message}</AlertBanner>
  {/each}

  {#each jobs as job (job.id)}
    {@const log = logs[job.id]}
    <SurfaceCard padding="none" class="overflow-hidden">
      <header
        class="flex flex-wrap items-center justify-between gap-3 border-b border-border-subtle px-5
               py-3.5"
      >
        <div class="flex flex-wrap items-center gap-3">
          <SectionHeading title={job.name} />
          <StatusBadge tone={stateTone(job.state)} label={job.state} size="sm" live={false} />
          {#if job.exitCode !== null}
            <span class="font-mono text-xs text-fg-secondary">exit {job.exitCode}</span>
          {/if}
        </div>
        <div class="font-mono text-xs text-fg-muted">
          attempt {job.attempt}/{job.maxAttempts}
          {#if job.workerId}· worker {job.workerId}{/if}
          · {formatDuration(job.startedAt, job.finishedAt, now)}
          {#if log}· {(log.bytes / 1024).toFixed(1)} KiB{/if}
        </div>
      </header>
      {#if job.summary}
        <p class="border-b border-border-subtle px-5 py-2.5 text-xs text-fg-secondary">
          {job.summary}
        </p>
      {/if}
      <pre
        bind:this={panes[job.id]}
        onscroll={(event) => onScroll(job.id, event.currentTarget)}
        class={LOG_CLASS}
        aria-label={`log of ${job.name}`}>{#if log}{#each log.segments as part, i (i)}<span
              class={streamClass(part.stream)}>{part.text}</span
            >{/each}{:else}<span class="text-fg-muted">{placeholder(job.state)}</span>{/if}</pre>
    </SurfaceCard>
  {/each}
</div>
