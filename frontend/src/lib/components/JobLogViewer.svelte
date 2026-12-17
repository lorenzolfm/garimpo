<script lang="ts">
  import { untrack } from "svelte";
  import { logDownloadFilename, searchLogSegments } from "$lib/log-search";
  import {
    SCROLL_SLACK_PX,
    isAutoScrollPaused,
    type StreamConnection,
  } from "$lib/run-detail-controls";
  import { hasJobLogOutput, joinJobLogText, segmentStreamBadge, type JobLog } from "$lib/run-log";
  import { streamBadgeClass, type JobView, type LogStreamName } from "$lib/runs";

  interface Props {
    runId: string;
    job: JobView;
    log: JobLog | undefined;
    flushed: number;
    connection: StreamConnection;
    unfollowed: boolean;
    onUnfollowedChange: (unfollowed: boolean) => void;
  }

  let { runId, job, log, flushed, connection, unfollowed, onUnfollowedChange }: Props = $props();

  const SEARCH_DEBOUNCE_MS = 120;
  const DOWNLOAD_URL_REVOKE_DELAY_MS = 1_000;
  const LOG_CLASS =
    "max-h-[70vh] lg:max-h-[max(18rem,calc(100vh-16rem))] overflow-auto bg-zinc-950 px-4 py-3 " +
    "font-mono text-xs leading-relaxed whitespace-pre-wrap break-all " +
    "focus-visible:-outline-offset-2";
  const BUTTON_CLASS =
    "inline-flex min-h-9 items-center rounded border border-zinc-700 bg-zinc-900 px-3 text-xs " +
    "font-medium text-zinc-200 transition-colors hover:border-zinc-600 hover:bg-zinc-800 " +
    "disabled:cursor-not-allowed disabled:opacity-50";

  let pane = $state<HTMLElement | undefined>(undefined);
  let searchInput = $state("");
  let query = $state("");
  let requestedMatch = $state(0);
  let revealNonce = $state(0);

  const segments = $derived(log?.segments ?? []);
  const search = $derived(query === "" ? null : searchLogSegments(segments, query));
  const navigableCount = $derived(search?.highlightedMatches ?? 0);
  const activeMatch = $derived<number | null>(
    navigableCount === 0 ? null : Math.max(0, Math.min(requestedMatch, navigableCount - 1)),
  );

  $effect(() => {
    const next = searchInput.trim();
    const timer = setTimeout(
      () => {
        if (query !== next) {
          query = next;
          requestedMatch = 0;
          revealNonce += 1;
        }
      },
      next === "" ? 0 : SEARCH_DEBOUNCE_MS,
    );
    return () => clearTimeout(timer);
  });

  const canFollow = $derived(
    connection !== "paused" && connection !== "ended" && connection !== "disconnected",
  );

  $effect(() => {
    void flushed;
    if (canFollow && pane !== undefined && !unfollowed) {
      pane.scrollTop = pane.scrollHeight;
    }
  });

  $effect(() => {
    if (query === "") {
      return;
    }
    void requestedMatch;
    void revealNonce;
    untrack(revealActiveMatch);
  });

  function revealActiveMatch() {
    if (pane === undefined || activeMatch === null) {
      return;
    }
    const target = pane.querySelector<HTMLElement>(`mark[data-match-index="${activeMatch}"]`);
    if (target === null) {
      return;
    }
    const paneRect = pane.getBoundingClientRect();
    const targetRect = target.getBoundingClientRect();
    pane.scrollTop += targetRect.top - paneRect.top - (pane.clientHeight - targetRect.height) / 2;
    syncFollowing(pane);
  }

  function syncFollowing(element: HTMLElement) {
    const scrollPaused = isAutoScrollPaused(connection, element, SCROLL_SLACK_PX);
    if (scrollPaused !== unfollowed) {
      onUnfollowedChange(scrollPaused);
    }
  }

  function follow() {
    if (!canFollow) {
      return;
    }
    onUnfollowedChange(false);
    if (pane !== undefined) {
      pane.scrollTop = pane.scrollHeight;
      pane.focus();
    }
  }

  function stepMatch(step: 1 | -1) {
    if (navigableCount > 0 && activeMatch !== null) {
      requestedMatch = (activeMatch + step + navigableCount) % navigableCount;
      revealNonce += 1;
    }
  }

  function onSearchKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      const pending = searchInput.trim();
      if (pending !== query) {
        query = pending;
        requestedMatch = 0;
        revealNonce += 1;
      } else {
        stepMatch(event.shiftKey ? -1 : 1);
      }
    } else if (event.key === "Escape" && searchInput !== "") {
      event.stopPropagation();
      searchInput = "";
    }
  }

  function download() {
    const text = joinJobLogText(log);
    if (text.length === 0) {
      return;
    }
    const url = URL.createObjectURL(new Blob([text], { type: "text/plain;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = logDownloadFilename(runId, job.name);
    try {
      document.body.append(link);
      link.click();
    } finally {
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), DOWNLOAD_URL_REVOKE_DELAY_MS);
    }
  }

  function placeholder(state: string): string {
    return state === "queued" ? "Waiting for a worker…" : "No output yet.";
  }

  function assertNeverStream(stream: never): never {
    throw new Error(`Invariant violation: unexpected LogStreamName ${String(stream)}`);
  }

  function streamClass(stream: LogStreamName): string {
    switch (stream) {
      case "stdout":
        return "text-zinc-100";
      case "stderr":
        return "text-zinc-300";
      case "system":
        return "text-amber-300/80";
      default:
        return assertNeverStream(stream);
    }
  }

  function matchClass(active: boolean): string {
    return active
      ? "rounded-xs bg-amber-400 font-semibold text-zinc-950"
      : "rounded-xs bg-amber-400/25 text-amber-100";
  }
</script>

<div class="flex flex-wrap items-center justify-between gap-2.5 border-b border-zinc-800 px-4 py-2">
  <div class="flex flex-wrap items-center gap-2">
    <input
      type="search"
      bind:value={searchInput}
      onkeydown={onSearchKeydown}
      placeholder="Search logs…"
      aria-label={`Search logs of ${job.name}`}
      class="min-h-9 w-56 rounded border border-zinc-700 bg-zinc-950 px-2.5 font-mono text-xs
             text-zinc-100 placeholder:text-fg-muted sm:w-64"
    />
    <button
      type="button"
      onclick={() => stepMatch(-1)}
      disabled={navigableCount === 0}
      aria-label={`Previous match in ${job.name}`}
      class={BUTTON_CLASS}>↑</button
    >
    <button
      type="button"
      onclick={() => stepMatch(1)}
      disabled={navigableCount === 0}
      aria-label={`Next match in ${job.name}`}
      class={BUTTON_CLASS}>↓</button
    >
    <span class="font-mono text-xs text-fg-muted" role="status">
      {#if search !== null}
        {activeMatch === null ? "No matches" : `${activeMatch + 1} of ${search.totalMatches}`}
        {#if search.capped}(first {navigableCount} highlighted){/if}
      {/if}
    </span>
  </div>
  <button
    type="button"
    onclick={download}
    disabled={!hasJobLogOutput(log)}
    aria-label={`Download logs for ${job.name}`}
    class={BUTTON_CLASS}>Download</button
  >
</div>

{#snippet segmentText(text: string, index: number)}
  {#if search === null}{text}{:else}
    {#each search.segments[index].parts as part, i (i)}
      {#if part.matchIndex === null}{part.text}{:else}
        <mark data-match-index={part.matchIndex} class={matchClass(part.matchIndex === activeMatch)}
          >{part.text}</mark
        >
      {/if}
    {/each}
  {/if}
{/snippet}

<div class="relative">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre
    bind:this={pane}
    onscroll={(event) => syncFollowing(event.currentTarget)}
    class={LOG_CLASS}
    role="region"
    aria-label={`log of ${job.name}`}
    tabindex="0">{#if log}{#each segments as part, i (i)}{@const badge = segmentStreamBadge(
          segments,
          i,
        )}<span class={streamClass(part.stream)}
          >{#if badge}<span class={streamBadgeClass(badge.stream)}>{badge.label}</span
            >{" "}{/if}{@render segmentText(part.text, i)}</span
        >{/each}{:else}<span class="text-fg-muted">{placeholder(job.state)}</span>{/if}</pre>
  {#if unfollowed}
    <button
      type="button"
      aria-label={`Follow live logs for ${job.name}`}
      onclick={follow}
      class="absolute right-4 bottom-4 inline-flex min-h-9 items-center gap-1.5 rounded-full
             bg-amber-400 px-3.5 py-1.5 text-xs font-semibold text-zinc-950 shadow-lg
             shadow-zinc-950/80 transition-colors hover:bg-amber-300"
    >
      <span aria-hidden="true">&darr;</span>
      <span>Follow live logs</span>
    </button>
  {/if}
</div>
