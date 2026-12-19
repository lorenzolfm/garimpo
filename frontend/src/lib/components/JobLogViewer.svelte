<script lang="ts">
  import { tick, untrack } from "svelte";
  import { ansiStyleClass, ansiStyleToCss, DEFAULT_ANSI_STYLE, type StyledRun } from "$lib/ansi";
  import { Button, TextInput } from "$lib/components/ui";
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
    parseLogGroupMarker,
    parsePageAnsiRuns,
    segmentStreamBadge,
    type JobLog,
    type LogGroup,
    type LogLine,
  } from "$lib/run-log";
  import { streamBadgeClass, type JobView, type LogStreamName } from "$lib/runs";

  interface Props {
    runId: string;
    job: JobView;
    log: JobLog | undefined;
    connection: StreamConnection;
    pinnedPage: number | null;
    selectedLines?: JobLineSelection | null;
    pendingScrollLine?: number | null;
    onPinnedPageChange: (page: number | null) => void;
    onSelectLines?: (selection: JobLineSelection) => void;
    onLineRevealed?: (line: number) => void;
  }

  let {
    runId,
    job,
    log,
    connection,
    pinnedPage,
    selectedLines = null,
    pendingScrollLine = null,
    onPinnedPageChange,
    onSelectLines,
    onLineRevealed,
  }: Props = $props();

  const SEARCH_DEBOUNCE_MS = 120;
  const DOWNLOAD_URL_REVOKE_DELAY_MS = 1_000;
  const CHEVRON_PATH =
    "M6.22 3.22a.75.75 0 0 1 1.06 0l4.25 4.25a.75.75 0 0 1 0 1.06l-4.25 4.25" +
    "a.75.75 0 0 1-1.06-1.06L9.94 8 6.22 4.28a.75.75 0 0 1 0-1.06Z";
  const LOG_CLASS =
    "max-h-[70vh] lg:max-h-[max(18rem,calc(100vh-16rem))] overflow-auto bg-canvas py-2 " +
    "font-mono text-xs leading-relaxed whitespace-pre-wrap break-all " +
    "focus-visible:-outline-offset-2";

  type PageLineNode = {
    readonly kind: "line";
    readonly line: LogLine;
    readonly index: number;
    readonly depth: number;
  };
  type PageGroupNode = {
    readonly kind: "group";
    readonly group: LogGroup;
    readonly continuation: boolean;
    readonly headerLine: LogLine | null;
    readonly headerIndex: number | null;
    readonly depth: number;
    readonly children: PageNode[];
  };
  type PageNode = PageLineNode | PageGroupNode;

  let pane = $state<HTMLElement | undefined>(undefined);
  let searchElement = $state<HTMLInputElement | undefined>(undefined);
  let searchInput = $state("");
  let query = $state("");
  let requestedMatch = $state(0);
  let revealNonce = $state(0);
  let overrideJobId = $state<string | null>(null);
  let groupOverrides = $state<Record<string, boolean>>({});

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
  const allGroups = $derived.by(() => {
    void summary;
    return pages.groups();
  });
  const hasGroups = $derived(allGroups.length > 0);
  const pageNodes = $derived.by<PageNode[]>(() => {
    void summary;
    const roots: PageNode[] = [];
    const stack: PageGroupNode[] = [];
    const pushNode = (node: PageNode) => {
      const parent = stack.at(-1);
      if (parent !== undefined) {
        parent.children.push(node);
      } else {
        roots.push(node);
      }
    };
    for (const group of pages.startGroups(pageIndex)) {
      const node: PageGroupNode = {
        kind: "group",
        group,
        continuation: true,
        headerLine: null,
        headerIndex: null,
        depth: stack.length,
        children: [],
      };
      pushNode(node);
      stack.push(node);
    }
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      const marker = parseLogGroupMarker(line.stream, line.text);
      if (marker?.kind === "start") {
        if (marker.syntax === "buildkite") {
          let buildkiteIndex = -1;
          for (let j = stack.length - 1; j >= 0; j -= 1) {
            if (stack[j].group.syntax === "buildkite") {
              buildkiteIndex = j;
              break;
            }
          }
          if (buildkiteIndex !== -1) {
            stack.length = buildkiteIndex;
          }
        }
        const group = pages.group(`group-${line.number}`);
        if (group !== undefined) {
          const node: PageGroupNode = {
            kind: "group",
            group,
            continuation: false,
            headerLine: line,
            headerIndex: i,
            depth: stack.length,
            children: [],
          };
          pushNode(node);
          stack.push(node);
          continue;
        }
      }
      if (marker?.kind === "end") {
        const top = stack.at(-1);
        if (top !== undefined && top.group.syntax === "github") {
          stack.pop();
          continue;
        }
      }
      pushNode({ kind: "line", line, index: i, depth: stack.length });
    }
    return roots;
  });
  const pageRuns = $derived(parsePageAnsiRuns(lines, pages.startStyles(pageIndex)).runs);
  const pagePlainLines = $derived(
    pageRuns.map((runs) => ({ plainText: runs.map((run) => run.text).join("") })),
  );
  const focusLineNumber = $derived(
    selectedLines !== null && selectedLines.jobId === job.id ? selectedLines.startLine : null,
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
    const currentJobId = job.id;
    if (overrideJobId !== currentJobId) {
      overrideJobId = currentJobId;
      groupOverrides = {};
    }
  });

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
        onPinnedPageChange(search.matchPages[activeMatch]);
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
      expandGroupsForLine(target);
      onPinnedPageChange(pageForLine(target));
      void tick().then(() => {
        if (target === pendingScrollLine && revealLine(target, false)) {
          onLineRevealed?.(target);
        }
      });
    });
  });

  function groupContainsSelectedLine(group: LogGroup): boolean {
    if (selectedLines === null || selectedLines.jobId !== job.id) {
      return false;
    }
    return selectedLines.startLine <= group.endLine && selectedLines.endLine > group.startLine;
  }

  function isGroupExpanded(group: LogGroup): boolean {
    if (overrideJobId === job.id && Object.hasOwn(groupOverrides, group.id)) {
      return groupOverrides[group.id];
    }
    return group.defaultExpanded || group.hasError || groupContainsSelectedLine(group);
  }

  function setGroupOverride(groupId: string, expanded: boolean) {
    if (overrideJobId !== job.id) {
      overrideJobId = job.id;
      groupOverrides = { [groupId]: expanded };
      return;
    }
    groupOverrides = { ...groupOverrides, [groupId]: expanded };
  }

  function toggleGroup(group: LogGroup) {
    setGroupOverride(group.id, !isGroupExpanded(group));
  }

  function setAllGroupsExpanded(expanded: boolean) {
    const next: Record<string, boolean> = {};
    for (const group of allGroups) {
      next[group.id] = expanded;
    }
    overrideJobId = job.id;
    groupOverrides = next;
  }

  function expandGroupsForLine(lineNumber: number): boolean {
    const enclosing = pages.enclosingGroupsForLine(lineNumber);
    let changed = false;
    const next = overrideJobId === job.id ? { ...groupOverrides } : {};
    for (const group of enclosing) {
      if (!isGroupExpanded(group)) {
        next[group.id] = true;
        changed = true;
      }
    }
    if (changed) {
      overrideJobId = job.id;
      groupOverrides = next;
    }
    return changed;
  }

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
    const target = firstErrorLine;
    expandGroupsForLine(target);
    onSelectLines?.({ jobId: job.id, startLine: target, endLine: target });
    onPinnedPageChange(pageForLine(target));
    void tick().then(() => revealLine(target, true));
  }

  function scrollToActiveMatch() {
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

  function revealActiveMatch() {
    if (pane === undefined || activeMatch === null) {
      return;
    }
    const localMatchIndex = activeMatch - matchOffset;
    const targetLineIndex = highlights?.matchLineIndices[localMatchIndex];
    const targetLine = targetLineIndex === undefined ? undefined : lines[targetLineIndex];
    if (targetLine !== undefined && expandGroupsForLine(targetLine.number)) {
      void tick().then(scrollToActiveMatch);
      return;
    }
    scrollToActiveMatch();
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

  function onLineAnchorClick(event: MouseEvent, lineNumber: number) {
    if (event.ctrlKey || event.metaKey || event.altKey || event.button !== 0) {
      return;
    }
    event.preventDefault();
    onPinnedPageChange(pageIndex);
    const next = selectJobLine(selectedLines, anchorLine, job.id, lineNumber, event.shiftKey);
    anchorLine = next.anchorLine;
    onSelectLines?.(next.selection);
    revealLine(lineNumber, true);
  }

  function onLineKeydown(event: KeyboardEvent) {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) {
      return;
    }
    if (pane === undefined || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) {
      return;
    }
    const current = event.currentTarget as HTMLElement;
    const navTarget =
      current.dataset.logNav === "true"
        ? current
        : (current
            .closest<HTMLElement>("[data-line-number]")
            ?.querySelector<HTMLElement>('[data-log-nav="true"]') ?? current);
    const items = Array.from(pane.querySelectorAll<HTMLElement>('[data-log-nav="true"]'));
    const index = items.indexOf(navTarget);
    if (index === -1) {
      return;
    }
    const next = items[event.key === "ArrowUp" ? index - 1 : index + 1];
    if (next !== undefined) {
      event.preventDefault();
      next.focus();
    }
  }

  let pinnedScrollTop: number | null = null;
  let anchorLine: number | null = null;

  function changePage(index: number) {
    onPinnedPageChange(index);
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
      onPinnedPageChange(next);
    }
  }

  function follow() {
    if (!canFollow) {
      return;
    }
    pinnedScrollTop = null;
    onPinnedPageChange(null);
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

  function groupHeaderRowClass(group: LogGroup, isActive: boolean): string {
    const base =
      "grid grid-cols-[auto_1fr] items-center gap-x-3 border-y border-l-2 pr-4 pl-3.5 py-1";
    if (isActive) {
      return `${base} border-l-accent border-y-border-subtle bg-status-warning-bg`;
    }
    if (group.hasError) {
      return (
        `${base} border-l-status-error-border border-y-border-subtle ` +
        "bg-status-error-bg/50 hover:bg-status-error-bg/70"
      );
    }
    return (
      `${base} border-l-transparent border-y-border-subtle ` +
      "bg-surface-elevated/70 hover:bg-surface-elevated"
    );
  }

  function formatGroupLineCount(count: number): string {
    return count === 1 ? "1 line" : `${count} lines`;
  }

  function groupTitleMatches(
    headerIndex: number | null,
    title: string,
  ): readonly LineMatch[] | undefined {
    if (headerIndex === null || highlights === null) {
      return undefined;
    }
    const raw = highlights.matchesByLine.get(headerIndex);
    if (raw === undefined || raw.length === 0) {
      return undefined;
    }
    const plainText = pagePlainLines[headerIndex]?.plainText ?? "";
    const offset = plainText.indexOf(title);
    if (offset < 0) {
      return undefined;
    }
    const adjusted: LineMatch[] = [];
    for (const match of raw) {
      const start = Math.max(0, match.start - offset);
      const end = Math.min(title.length, match.end - offset);
      if (end > start) {
        adjusted.push({ ...match, start, end });
      }
    }
    return adjusted.length > 0 ? adjusted : undefined;
  }

  function groupContentId(group: LogGroup): string {
    return `job-${job.id}-${group.id}`;
  }

  function groupDepthStyle(depth: number): string | undefined {
    return depth > 0 ? `padding-left:${depth * 0.75}rem` : undefined;
  }

  function nodeKey(node: PageNode): string {
    return node.kind === "line"
      ? `L-${node.line.number}`
      : `G-${node.group.id}-${node.continuation ? "c" : "s"}`;
  }
</script>

<div
  class="flex flex-wrap items-center justify-between gap-2.5 border-b border-border-subtle px-4
         py-2"
>
  <div class="flex flex-wrap items-center gap-2">
    <TextInput
      bind:element={searchElement}
      type="search"
      size="sm"
      mono
      bind:value={searchInput}
      onkeydown={onSearchKeydown}
      placeholder="Search logs…"
      aria-label={`Search logs of ${job.name}`}
      wrapperClass="w-56 sm:w-64"
      class="min-h-9"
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
    {#if hasGroups}
      <Button
        type="button"
        variant="secondary"
        size="sm"
        class="min-h-9"
        onclick={() => setAllGroupsExpanded(true)}
        aria-label={`Expand all log groups in ${job.name}`}
      >
        Expand all
      </Button>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        class="min-h-9"
        onclick={() => setAllGroupsExpanded(false)}
        aria-label={`Collapse all log groups in ${job.name}`}
      >
        Collapse all
      </Button>
    {/if}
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

{#snippet renderNodes(
  nodes: readonly PageNode[],
)}{#each nodes as node (nodeKey(node))}{#if node.kind === "line"}{@const line =
        node.line}{@const badge = segmentStreamBadge(lines, node.index)}{@const isActive =
        isLineSelected(selectedLines, job.id, line.number)}{@const runs =
        pageRuns[node.index]}{@const lineMatches = highlights?.matchesByLine.get(node.index)}<span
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
          data-log-nav="true"
          onkeydown={onLineKeydown}
          class={gutterClass(isActive)}>{line.number}</a
        ><span
          style={groupDepthStyle(node.depth > 1 ? node.depth - 1 : 0)}
          class={node.depth > 0
            ? `${streamClass(line.stream)} border-l border-border-default pl-3`
            : streamClass(line.stream)}
          >{#if badge}<span class={streamBadgeClass(badge.stream)}>{badge.label}</span
            >{" "}{/if}{#if runs.length === 0}&nbsp;{:else}{@render lineRuns(
              runs,
              lineMatches,
            )}{/if}</span
        ></span
      >{:else}{@const group = node.group}{@const expanded =
        isGroupExpanded(group)}{@const contentId = groupContentId(group)}{@const isActive =
        node.headerLine !== null &&
        isLineSelected(selectedLines, job.id, node.headerLine.number)}{@const titleMatches =
        groupTitleMatches(node.headerIndex, group.title)}<span
        id={node.headerLine !== null ? `job-${job.id}-L${node.headerLine.number}` : undefined}
        data-line-number={node.headerLine?.number}
        data-active-line={isActive ? "true" : undefined}
        data-group-row={group.id}
        class={groupHeaderRowClass(group, isActive)}
        >{#if node.headerLine !== null}<a
            href={formatLineFragment(job.id, node.headerLine.number)}
            onclick={(event) => onLineAnchorClick(event, node.headerLine!.number)}
            aria-label={`Line ${node.headerLine.number} of ${job.name}`}
            aria-current={isActive ? "location" : undefined}
            tabindex={tabLine === node.headerLine.number ? 0 : -1}
            onkeydown={onLineKeydown}
            class={gutterClass(isActive)}>{node.headerLine.number}</a
          >{:else}<span
            aria-hidden="true"
            class="min-w-[3.5ch] select-none text-right text-fg-muted tabular-nums">…</span
          >{/if}<Button
          variant="plain"
          type="button"
          style={groupDepthStyle(node.depth)}
          data-log-nav="true"
          data-group-header="true"
          data-group-id={group.id}
          data-group-continuation={node.continuation ? "true" : undefined}
          data-group-error={group.hasError ? "true" : undefined}
          aria-expanded={expanded}
          aria-controls={contentId}
          onclick={() => toggleGroup(group)}
          onkeydown={onLineKeydown}
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 rounded-xs
                 text-left select-none focus-visible:-outline-offset-2"
          ><span class="flex min-w-0 items-center gap-1.5"
            ><svg
              aria-hidden="true"
              viewBox="0 0 16 16"
              fill="currentColor"
              class={`h-3.5 w-3.5 shrink-0 transition-transform ${
                expanded ? "rotate-90" : ""
              } ${group.hasError ? "text-status-error-dot" : "text-fg-muted"}`}
              ><path fill-rule="evenodd" d={CHEVRON_PATH} clip-rule="evenodd" /></svg
            ><span class="truncate font-semibold text-fg-primary"
              >{@render lineRuns(
                [{ text: group.title, style: DEFAULT_ANSI_STYLE }],
                titleMatches,
              )}</span
            >{#if node.continuation}<span class="shrink-0 text-[11px] font-normal text-fg-muted"
                >(continued)</span
              >{/if}</span
          ><span class="shrink-0 font-mono text-[11px] font-normal text-fg-muted tabular-nums"
            >{formatGroupLineCount(group.lineCount)}</span
          ></Button
        ></span
      >{#if expanded}<span id={contentId} class="block">{@render renderNodes(node.children)}</span
        >{:else}<span id={contentId} hidden></span>{/if}{/if}{/each}{/snippet}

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
    tabindex="0">{#if lines.length > 0}{@render renderNodes(pageNodes)}{:else}<span
        class="block px-4 py-1 text-fg-muted">{placeholder(job.state)}</span
      >{/if}</pre>
  {#if canFollow && pinnedPage !== null}
    <Button
      type="button"
      variant="primary"
      size="sm"
      aria-label={`Follow live logs for ${job.name}`}
      onclick={follow}
      class="absolute right-4 bottom-4 min-h-9 gap-1.5 rounded-full shadow-lg shadow-canvas/80"
    >
      <span aria-hidden="true">&darr;</span>
      <span>Follow live logs</span>
    </Button>
  {/if}
</div>
