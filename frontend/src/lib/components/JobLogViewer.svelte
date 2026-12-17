<script lang="ts">
  import { tick, untrack } from "svelte";
  import { ansiStyleClass, ansiStyleToCss, type StyledRun } from "$lib/ansi";
  import { Button } from "$lib/components/ui";
  import { isLineSelected, selectJobLine, type JobLineSelection } from "$lib/log-line-links";
  import { LogPages, pageForLine } from "$lib/log-pages";
  import {
    applyLineHighlights,
    logDownloadFilename,
    MAX_HIGHLIGHT_MATCHES,
    searchLogLines,
    type LineMatch,
  } from "$lib/log-search";
  import {
    SCROLL_SLACK_PX,
    canFollowStream,
    isAutoScrollPaused,
    type StreamConnection,
  } from "$lib/run-detail-controls";
  import {
    formatLineFragment,
    hasJobLogOutput,
    joinJobLogText,
    parsePageAnsiRuns,
    segmentStreamBadge,
    type JobLog,
    type LogLine,
  } from "$lib/run-log";
  import { streamBadgeClass, type JobView, type LogStreamName } from "$lib/runs";

  interface Props {
    runId: string;
    job: JobView;
    log: JobLog | undefined;
    connection: StreamConnection;
    pinnedPage?: number | null;
    activeLine?: number | null;
    selectedLines?: JobLineSelection | null;
    pendingScrollLine?: number | null;
    onPinnedPageChange?: (page: number | null) => void;
    onSelectLine?: (line: number) => void;
    onSelectLines?: (selection: JobLineSelection) => void;
    onLineRevealed?: (line: number) => void;
  }

  let {
    runId,
    job,
    log,
    connection,
    pinnedPage = null,
    activeLine = null,
    selectedLines = null,
    pendingScrollLine = null,
    onPinnedPageChange,
    onSelectLine,
    onSelectLines,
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
  let anchorLine = $state<number | null>(null);

  const pages = $derived(new LogPages(log?.segments ?? []));
  const summary = $derived.by(() => {
    const index = pages;
    void log?.bytes;
    return untrack(() => index.update());
  });
  const pageIndex = $derived(Math.min(pinnedPage ?? summary.lastPage, summary.lastPage));
  const lines = $derived.by(() => {
    void summary;
    return pages.read(pageIndex);
  });
  const pageRuns = $derived(parsePageAnsiRuns(lines));
  const pagePlainLines = $derived(
    pageRuns.map((runs) => ({ plainText: runs.map((run) => run.text).join("") })),
  );
  const focusLineNumber = $derived(
    selectedLines !== null && selectedLines.jobId === job.id ? selectedLines.startLine : activeLine,
  );
  const tabLine = $derived(
    focusLineNumber !== null &&
      focusLineNumber <= summary.lineCount &&
      pageForLine(focusLineNumber) === pageIndex
      ? focusLineNumber
      : lines[0]?.number,
  );
  const firstErrorLine = $derived(summary.firstError);
  const search = $derived.by(() => {
    void summary;
    return query === "" ? null : pages.search(query);
  });
  const matchOffset = $derived(search?.offsets[pageIndex] ?? 0);
  const highlights = $derived(
    search === null
      ? null
      : searchLogLines(pagePlainLines, query, Math.max(0, MAX_HIGHLIGHT_MATCHES - matchOffset)),
  );
  const navigableCount = $derived(search?.matchPages.length ?? 0);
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

  const canFollow = $derived(canFollowStream(connection));

  $effect(() => {
    if (selectedLines !== null && selectedLines.jobId === job.id) {
      anchorLine = selectedLines.startLine;
    } else if (activeLine !== null) {
      anchorLine = activeLine;
    }
  });

  $effect(() => {
    void summary;
    if (canFollow && pane !== undefined && pinnedPage === null) {
      pane.scrollTop = pane.scrollHeight;
    }
  });

  $effect(() => {
    if (query === "") {
      return;
    }
    void revealNonce;
    void activeMatch;
    untrack(() => {
      if (activeMatch !== null && search !== null) {
        onPinnedPageChange?.(search.matchPages[activeMatch]);
        void tick().then(revealActiveMatch);
      }
    });
  });

  $effect(() => {
    const target = pendingScrollLine;
    if (target === null || target > summary.lineCount) {
      return;
    }
    untrack(() => {
      onPinnedPageChange?.(pageForLine(target));
      void tick().then(() => {
        if (target === pendingScrollLine && revealLine(target, false)) {
          onLineRevealed?.(target);
        }
      });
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
    onSelectLine?.(firstErrorLine);
    const target = firstErrorLine;
    onPinnedPageChange?.(pageForLine(target));
    void tick().then(() => revealLine(target, true));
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
    pinnedScrollTop = pane.scrollTop;
  }

  function revealLine(lineNumber: number, focusAnchor: boolean): boolean {
    if (pane === undefined) {
      return false;
    }
    const row = pane.querySelector<HTMLElement>(`[data-line-number="${lineNumber}"]`);
    if (row === null) {
      return false;
    }
    pane.scrollIntoView({ block: "nearest" });
    const paneRect = pane.getBoundingClientRect();
    const rowRect = row.getBoundingClientRect();
    pane.scrollTop += rowRect.top - paneRect.top - (pane.clientHeight - rowRect.height) / 2;
    pinnedScrollTop = pane.scrollTop;
    if (focusAnchor) {
      row.querySelector<HTMLAnchorElement>("a")?.focus({ preventScroll: true });
    }
    return true;
  }

  function isLineHighlighted(lineNumber: number): boolean {
    if (selectedLines !== null) {
      return isLineSelected(selectedLines, job.id, lineNumber);
    }
    return activeLine === lineNumber;
  }

  function onLineAnchorClick(event: MouseEvent, lineNumber: number) {
    if (event.ctrlKey || event.metaKey || event.altKey || event.button !== 0) {
      return;
    }
    event.preventDefault();
    onPinnedPageChange?.(pageIndex);
    if (onSelectLines !== undefined) {
      const current =
        selectedLines ??
        (activeLine !== null
          ? { jobId: job.id, startLine: activeLine, endLine: activeLine }
          : null);
      const next = selectJobLine(current, anchorLine, job.id, lineNumber, event.shiftKey);
      anchorLine = next.anchorLine;
      onSelectLines(next.selection);
    } else {
      anchorLine = lineNumber;
      onSelectLine?.(lineNumber);
    }
    revealLine(lineNumber, true);
  }

  function onLineKeydown(event: KeyboardEvent) {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) {
      return;
    }
    const row = (event.currentTarget as HTMLAnchorElement).parentElement;
    if (!row || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) {
      return;
    }
    const next = event.key === "ArrowUp" ? row.previousElementSibling : row.nextElementSibling;
    const anchor = next?.querySelector("a");
    if (anchor) {
      event.preventDefault();
      anchor.focus();
    }
  }

  let pinnedScrollTop: number | null = null;

  function changePage(index: number) {
    onPinnedPageChange?.(index);
    if (pane !== undefined) {
      pane.scrollTop = 0;
      pinnedScrollTop = pane.scrollTop;
    }
  }

  function syncFollowing(element: HTMLElement) {
    if (element.scrollTop === pinnedScrollTop || !canFollow) {
      return;
    }
    pinnedScrollTop = null;
    const scrollPaused =
      pageIndex < summary.lastPage || isAutoScrollPaused(connection, element, SCROLL_SLACK_PX);
    const next = scrollPaused ? pageIndex : null;
    if (next !== pinnedPage) {
      onPinnedPageChange?.(next);
    }
  }

  function follow() {
    if (!canFollow) {
      return;
    }
    pinnedScrollTop = null;
    onPinnedPageChange?.(null);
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
      if (searchInput !== "") {
        event.stopPropagation();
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
        aria-label={`Jump to first error in ${job.name} (line ${firstErrorLine})`}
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

{#snippet lineRuns(runs: readonly StyledRun[], matches: readonly LineMatch[] | undefined)}
  {#if matches === undefined || matches.length === 0}
    {#each runs as run, i (i)}
      {@const css = ansiStyleToCss(run.style)}
      {@const cls = ansiStyleClass(run.style)}
      {#if css !== undefined || cls !== ""}<span style={css} class={cls || undefined}
          >{run.text}</span
        >{:else}{run.text}{/if}
    {/each}
  {:else}
    {#each applyLineHighlights(runs, matches) as part, i (i)}
      {@const css = ansiStyleToCss(part.style)}
      {@const cls = ansiStyleClass(part.style)}
      {#if part.matchIndex !== null}<mark
          data-match-index={part.matchIndex + matchOffset}
          class={matchClass(part.matchIndex + matchOffset === activeMatch)}>{part.text}</mark
        >{:else if css !== undefined || cls !== ""}<span style={css} class={cls || undefined}
          >{part.text}</span
        >{:else}{part.text}{/if}
    {/each}
  {/if}
{/snippet}

{#if summary.lastPage > 0}
  <nav
    aria-label="Log pages"
    class="flex flex-wrap items-center justify-center gap-2 px-2 py-2 text-xs"
  >
    <Button
      variant="secondary"
      size="sm"
      disabled={pageIndex === 0}
      onclick={() => changePage(pageIndex - 1)}>Previous lines</Button
    >
    <span class="font-mono text-fg-secondary" role="status">
      {lines[0].number}–{lines[lines.length - 1].number} of {summary.lineCount}
    </span>
    <Button
      variant="secondary"
      size="sm"
      disabled={pageIndex === summary.lastPage}
      onclick={() => changePage(pageIndex + 1)}>Next lines</Button
    >
  </nav>
{/if}

<div class="relative">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre
    bind:this={pane}
    onscroll={(event) => syncFollowing(event.currentTarget)}
    class={LOG_CLASS}
    role="region"
    aria-label={`log of ${job.name}`}
    tabindex="0">{#if lines.length > 0}{#each lines as line, i (line.number)}{@const badge =
          segmentStreamBadge(lines, i)}{@const isActive = isLineHighlighted(
          line.number,
        )}{@const runs = pageRuns[i]}{@const lineMatches = highlights?.matchesByLine.get(i)}<span
          id={`job-${job.id}-L${line.number}`}
          data-line-number={line.number}
          data-error-line={line.isError ? "true" : undefined}
          data-active-line={isActive ? "true" : undefined}
          class={lineRowClass(line, isActive)}
          ><a
            href={formatLineFragment(job.id, line.number)}
            onclick={(event) => onLineAnchorClick(event, line.number)}
            aria-label={`Line ${line.number} of ${job.name}`}
            aria-current={isActive ? "location" : undefined}
            tabindex={tabLine === line.number ? 0 : -1}
            onkeydown={onLineKeydown}
            class={gutterClass(isActive)}>{line.number}</a
          ><span class={streamClass(line.stream)}
            >{#if badge}<span class={streamBadgeClass(badge.stream)}>{badge.label}</span
              >{" "}{/if}{#if runs.length === 0}&nbsp;{:else}{@render lineRuns(
                runs,
                lineMatches,
              )}{/if}</span
          ></span
        >{/each}{:else}<span class="block px-4 py-1 text-fg-muted">{placeholder(job.state)}</span
      >{/if}</pre>
  {#if canFollow && pinnedPage !== null}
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
