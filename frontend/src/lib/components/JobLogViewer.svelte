<script lang="ts">
  import { untrack } from "svelte";
  import { Button } from "$lib/components/ui";
  import { logDownloadFilename, searchLogSegments } from "$lib/log-search";
  import {
    SCROLL_SLACK_PX,
    isAutoScrollPaused,
    type StreamConnection,
  } from "$lib/run-detail-controls";
  import {
    findFirstErrorLine,
    formatLineFragment,
    hasJobLogOutput,
    indexLogLines,
    joinJobLogText,
    lineStreamBadge,
    type JobLog,
    type LogLine,
  } from "$lib/run-log";
  import { streamBadgeClass, type JobView, type LogStreamName } from "$lib/runs";

  interface Props {
    runId: string;
    job: JobView;
    log: JobLog | undefined;
    flushed: number;
    connection: StreamConnection;
    unfollowed: boolean;
    activeLine?: number | null;
    pendingScrollLine?: number | null;
    onUnfollowedChange: (unfollowed: boolean) => void;
    onSelectLine?: (line: number) => void;
    onLineRevealed?: (line: number) => void;
  }

  let {
    runId,
    job,
    log,
    flushed,
    connection,
    unfollowed,
    activeLine = null,
    pendingScrollLine = null,
    onUnfollowedChange,
    onSelectLine,
    onLineRevealed,
  }: Props = $props();

  const SEARCH_DEBOUNCE_MS = 120;
  const DOWNLOAD_URL_REVOKE_DELAY_MS = 1_000;
  const LOG_CLASS =
    "max-h-[70vh] lg:max-h-[max(18rem,calc(100vh-16rem))] overflow-auto bg-canvas py-2 " +
    "font-mono text-xs leading-relaxed whitespace-pre-wrap break-all " +
    "focus-visible:-outline-offset-2";

  let pane = $state<HTMLElement | undefined>(undefined);
  let searchElement = $state<HTMLInputElement | undefined>(undefined);
  let searchInput = $state("");
  let query = $state("");
  let requestedMatch = $state(0);
  let revealNonce = $state(0);

  const lines = $derived(log === undefined ? [] : (log.lines ?? indexLogLines(log.segments)));
  const firstErrorLine = $derived(findFirstErrorLine(lines));
  const search = $derived(query === "" ? null : searchLogSegments(lines, query));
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
    if (canFollow && pane !== undefined && !unfollowed && pendingScrollLine == null) {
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

  $effect(() => {
    const target = pendingScrollLine;
    void flushed;
    const count = lines.length;
    if (target === null || target === undefined || target > count) {
      return;
    }
    untrack(() => {
      if (revealLine(target, false)) {
        onLineRevealed?.(target);
      }
    });
  });

  export function focusSearch() {
    searchElement?.focus();
    searchElement?.select();
  }

  export function nextMatch() {
    stepMatch(1);
  }

  export function prevMatch() {
    stepMatch(-1);
  }

  export function jumpToFirstError() {
    if (firstErrorLine === null) {
      return;
    }
    onSelectLine?.(firstErrorLine.number);
    revealLine(firstErrorLine.number, true);
  }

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

  function revealLine(lineNumber: number, focusAnchor: boolean): boolean {
    if (pane === undefined) {
      return false;
    }
    const row = pane.querySelector<HTMLElement>(`[data-line-number="${lineNumber}"]`);
    if (row === null) {
      return false;
    }
    pane.closest("article")?.scrollIntoView({ block: "nearest" });
    const paneRect = pane.getBoundingClientRect();
    const rowRect = row.getBoundingClientRect();
    pane.scrollTop += rowRect.top - paneRect.top - (pane.clientHeight - rowRect.height) / 2;
    syncFollowing(pane);
    if (focusAnchor) {
      row.querySelector<HTMLAnchorElement>("a")?.focus({ preventScroll: true });
    }
    return true;
  }

  function onLineAnchorClick(event: MouseEvent, lineNumber: number) {
    event.preventDefault();
    onSelectLine?.(lineNumber);
    revealLine(lineNumber, true);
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
    } else if (event.key === "Escape") {
      event.stopPropagation();
      if (searchInput !== "") {
        searchInput = "";
      } else {
        searchElement?.blur();
      }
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
        return "text-fg-primary";
      case "stderr":
        return "text-fg-secondary";
      case "system":
        return "text-status-warning-text";
      default:
        return assertNeverStream(stream);
    }
  }

  function lineRowClass(line: LogLine, isActive: boolean): string {
    const base = "grid grid-cols-[auto_1fr] items-baseline gap-x-3 border-l-2 pr-4 pl-3.5 py-px";
    if (isActive) {
      return `${base} border-accent bg-status-warning-bg`;
    }
    if (line.isError) {
      return `${base} border-status-error-border bg-status-error-bg/50`;
    }
    return `${base} border-transparent hover:bg-surface-subtle`;
  }

  function gutterClass(isActive: boolean): string {
    const base =
      "min-w-[3.5ch] select-none rounded-xs text-right tabular-nums transition-colors " +
      "hover:text-fg-primary";
    return isActive ? `${base} font-semibold text-accent` : `${base} text-fg-muted`;
  }

  function matchClass(active: boolean): string {
    return active
      ? "rounded-xs bg-accent font-semibold text-canvas"
      : "rounded-xs bg-status-warning-bg text-status-warning-text";
  }
</script>

<div
  class="flex flex-wrap items-center justify-between gap-2.5 border-b border-border-subtle px-4
         py-2"
>
  <div class="flex flex-wrap items-center gap-2">
    <input
      bind:this={searchElement}
      type="search"
      bind:value={searchInput}
      onkeydown={onSearchKeydown}
      placeholder="Search logs…"
      aria-label={`Search logs of ${job.name}`}
      class="min-h-9 w-56 rounded-control border border-border-default bg-canvas px-2.5 font-mono
             text-xs text-fg-primary placeholder:text-fg-muted sm:w-64"
    />
    <Button
      type="button"
      variant="secondary"
      size="sm"
      class="min-h-9"
      onclick={() => stepMatch(-1)}
      disabled={navigableCount === 0}
      aria-label={`Previous match in ${job.name}`}
    >
      ↑
    </Button>
    <Button
      type="button"
      variant="secondary"
      size="sm"
      class="min-h-9"
      onclick={() => stepMatch(1)}
      disabled={navigableCount === 0}
      aria-label={`Next match in ${job.name}`}
    >
      ↓
    </Button>
    <span class="font-mono text-xs text-fg-muted" role="status">
      {#if search !== null}
        {activeMatch === null ? "No matches" : `${activeMatch + 1} of ${search.totalMatches}`}
        {#if search.capped}(first {navigableCount} highlighted){/if}
      {/if}
    </span>
  </div>
  <div class="flex flex-wrap items-center gap-2">
    {#if firstErrorLine !== null}
      <Button
        type="button"
        variant="danger"
        size="sm"
        class="min-h-9"
        onclick={jumpToFirstError}
        aria-label={`Jump to first error in ${job.name} (line ${firstErrorLine.number})`}
      >
        Jump to first error
      </Button>
    {/if}
    <Button
      type="button"
      variant="secondary"
      size="sm"
      class="min-h-9"
      onclick={download}
      disabled={!hasJobLogOutput(log)}
      aria-label={`Download logs for ${job.name}`}
    >
      Download
    </Button>
  </div>
</div>

{#snippet lineText(text: string, index: number)}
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
    tabindex="0">{#if lines.length > 0}{#each lines as line, i (line.number)}{@const badge =
          lineStreamBadge(lines, i)}{@const isActive = activeLine === line.number}<div
          id={`job-${job.id}-L${line.number}`}
          data-line-number={line.number}
          data-error-line={line.isError ? "true" : undefined}
          data-active-line={isActive ? "true" : undefined}
          class={lineRowClass(line, isActive)}><a
            href={formatLineFragment(job.id, line.number)}
            onclick={(event) => onLineAnchorClick(event, line.number)}
            aria-label={`Line ${line.number} of ${job.name}`}
            aria-current={isActive ? "location" : undefined}
            class={gutterClass(isActive)}>{line.number}</a
          ><span class={streamClass(line.stream)}
            >{#if badge}<span class={streamBadgeClass(badge.stream)}>{badge.label}</span
              >{" "}{/if}{#if line.text.length === 0}&nbsp;{:else}{@render lineText(
                line.text,
                i,
              )}{/if}</span
          ></div>{/each}{:else}<span class="block px-4 py-1 text-fg-muted"
        >{placeholder(job.state)}</span
      >{/if}</pre>
  {#if unfollowed}
    <button
      type="button"
      aria-label={`Follow live logs for ${job.name}`}
      onclick={follow}
      class="absolute right-4 bottom-4 inline-flex min-h-9 items-center gap-1.5 rounded-full
             bg-accent px-3.5 py-1.5 text-xs font-semibold text-canvas shadow-lg shadow-canvas/80
             transition-colors hover:bg-accent-hover"
    >
      <span aria-hidden="true">&darr;</span>
      <span>Follow live logs</span>
    </button>
  {/if}
</div>
