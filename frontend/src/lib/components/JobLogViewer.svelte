<script lang="ts">
  import { viewerZone } from "$lib/viewer-zone.svelte";
  import { formatTimeZoneSuffix, utcFullTitle } from "$lib/format";
  import { tick, untrack } from "svelte";
  import { ansiStyleClass, ansiStyleToCss, DEFAULT_ANSI_STYLE, type StyledRun } from "$lib/ansi";
  import Button from "$lib/components/ui/Button.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { assertInvariant } from "$lib/invariant";
  import { resolveHorizontalLogNav, resolveRovingNavKey } from "$lib/log-keyboard-nav";
  import { isLineSelected, selectJobLine, type JobLineSelection } from "$lib/log-line-links";
  import {
    formatErrorStepperLabel,
    LogPages,
    pageForLine,
    resolveActiveErrorIndex,
    stepErrorIndex,
  } from "$lib/log-pages";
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
    compactLogTimeLabel,
    formatLineFragment,
    hasJobLogOutput,
    joinJobLogText,
    logTimeLabel,
    parsePageAnsiRuns,
    segmentStreamBadge,
    type JobLog,
    type LogGroup,
    type LogLine,
  } from "$lib/run-log";
  import {
    jobPlaceholderText,
    streamBadgeClass,
    type JobView,
    type LogStreamName,
  } from "$lib/runs";

  interface Props {
    runId: string;
    job: JobView;
    log: JobLog | undefined;
    connection: StreamConnection;
    pinnedPage: number | null;
    now?: Date;
    showTimes?: boolean;
    selectedLines?: JobLineSelection | null;
    pendingScrollLine?: number | null;
    onPinnedPageChange: (page: number | null) => void;
    onSelectLines?: (selection: JobLineSelection) => void;
    onLineRevealed?: (line: number) => void;
    onAnnounce?: (message: string) => void;
  }

  let {
    runId,
    job,
    log,
    connection,
    pinnedPage,
    now = new Date(),
    showTimes = $bindable(false),
    selectedLines = null,
    pendingScrollLine = null,
    onPinnedPageChange,
    onSelectLines,
    onLineRevealed,
    onAnnounce,
  }: Props = $props();

  const SEARCH_DEBOUNCE_MS = 120;
  const DOWNLOAD_URL_REVOKE_DELAY_MS = 1_000;
  const CHEVRON_PATH =
    "M6.22 3.22a.75.75 0 0 1 1.06 0l4.25 4.25a.75.75 0 0 1 0 1.06l-4.25 4.25" +
    "a.75.75 0 0 1-1.06-1.06L9.94 8 6.22 4.28a.75.75 0 0 1 0-1.06Z";
  const LOG_CLASS =
    "always-dark max-h-[70vh] lg:max-h-[max(18rem,calc(100vh-16rem))] overflow-auto " +
    "bg-canvas py-2 " +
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
    readonly headerIndex: number | null;
    readonly depth: number;
    readonly children: PageNode[];
  };
  type GroupExpansion = "none" | "expanded" | "collapsed" | "mixed";
  type PageNode = PageLineNode | PageGroupNode | { readonly kind: "end"; readonly line: LogLine };

  let pane = $state<HTMLElement | undefined>(undefined);
  let searchElement = $state<HTMLInputElement | undefined>(undefined);
  let searchInput = $state("");
  let query = $state("");
  let requestedMatch = $state(0);
  let revealNonce = $state(0);
  let overrideJobId = $state<string | null>(null);
  let groupOverrides = $state<Partial<Record<string, boolean>>>({});
  let focusedNav = $state<{ jobId: string; key: string } | null>(null);
  let uncontrolledErrorLine = $state<{ jobId: string; line: number } | null>(null);

  const firstTimedAt = $derived(
    log?.segments.find((segment) => segment.receivedAt)?.receivedAt ?? null,
  );
  const showTimesColumn = $derived(showTimes && firstTimedAt !== null);
  const pages = $derived(new LogPages(log?.segments ?? []));
  const summary = $derived.by(() => {
    const index = pages;
    void log?.bytes;
    return untrack(() => index.update());
  });
  const lineColWidth = $derived(`${Math.max(3.5, String(summary.lineCount).length + 0.5)}ch`);
  const pageIndex = $derived(Math.min(pinnedPage ?? summary.lastPage, summary.lastPage));
  const isTailPage = $derived(pageIndex === summary.lastPage);
  const tailRevision = $derived(isTailPage ? summary.tailRevision : -1);
  const lines = $derived.by(() => {
    void tailRevision;
    return pages.read(pageIndex);
  });
  const groupExpansion = $derived.by<GroupExpansion>(() => {
    void summary;
    let expansion: GroupExpansion = "none";
    for (const group of pages.groups()) {
      const current = isGroupExpanded(group) ? "expanded" : "collapsed";
      if (expansion !== "none" && expansion !== current) {
        return "mixed";
      }
      expansion = current;
    }
    return expansion;
  });
  const pageHasTailGroup = $derived.by(() => {
    if (isTailPage) {
      return true;
    }
    void summary.lastPage;
    return pages.hasGroupSpanningToTail(pageIndex);
  });
  const pageNodesRevision = $derived(pageHasTailGroup ? summary.tailRevision : -1);
  const pageNodes = $derived.by<PageNode[]>(() => {
    void pageNodesRevision;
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
    const pushGroup = (group: LogGroup, headerIndex: number | null) => {
      const node: PageGroupNode = {
        kind: "group",
        group,
        headerIndex,
        depth: stack.length,
        children: [],
      };
      pushNode(node);
      stack.push(node);
    };
    for (const group of pages.startGroups(pageIndex)) {
      pushGroup(group, null);
    }
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      while (stack.length > 0 && stack[stack.length - 1].group.endLine < line.number) {
        stack.pop();
      }
      const group = pages.group(`group-${line.number}`);
      if (group !== undefined) {
        pushGroup(group, i);
      } else if (pages.isGroupEnd(line.number)) {
        pushNode({ kind: "end", line });
      } else {
        pushNode({ kind: "line", line, index: i, depth: stack.length });
      }
    }
    return roots;
  });
  const pageRuns = $derived(parsePageAnsiRuns(lines, pages.startStyles(pageIndex)).runs);
  const pagePlainLines = $derived(pages.searchableLines(lines));
  const focusLineNumber = $derived(
    selectedLines !== null && selectedLines.jobId === job.id ? selectedLines.startLine : null,
  );
  const visibleNavKeys = $derived.by(() => collectVisibleNavKeys(pageNodes));
  const rovingKey = $derived.by(() => {
    const preferredKeys: string[] = [];
    if (
      focusLineNumber !== null &&
      focusLineNumber <= summary.lineCount &&
      pageForLine(focusLineNumber) === pageIndex
    ) {
      preferredKeys.push(`L-${focusLineNumber}`, `G-group-${focusLineNumber}-s`);
      const enclosing = pages.enclosingGroupsForLine(focusLineNumber);
      for (let i = enclosing.length - 1; i >= 0; i -= 1) {
        const group = enclosing[i];
        preferredKeys.push(`G-${group.id}-s`, `G-${group.id}-c`);
      }
    }
    return resolveRovingNavKey({
      visibleKeys: visibleNavKeys,
      focusedKey: focusedNav?.jobId === job.id ? focusedNav.key : null,
      preferredKeys,
    });
  });
  const errorLines = $derived(summary.errorLines);
  const navigableErrorCount = $derived(errorLines.length);
  const errorCount = $derived(summary.errorCount);
  const firstErrorLine = $derived(summary.firstError);
  const activeErrorIndex = $derived.by<number | null>(() => {
    if (navigableErrorCount === 0) {
      return null;
    }
    if (selectedLines !== null && selectedLines.jobId === job.id) {
      return resolveActiveErrorIndex(errorLines, selectedLines.startLine);
    }
    if (
      onSelectLines === undefined &&
      uncontrolledErrorLine !== null &&
      uncontrolledErrorLine.jobId === job.id
    ) {
      return resolveActiveErrorIndex(errorLines, uncontrolledErrorLine.line);
    }
    return null;
  });
  const errorStepperLabel = $derived(
    formatErrorStepperLabel(activeErrorIndex, errorCount, navigableErrorCount),
  );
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
    if (focusedNav?.jobId !== currentJobId) {
      focusedNav = null;
    }
    if (uncontrolledErrorLine?.jobId !== currentJobId) {
      uncontrolledErrorLine = null;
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
      focusedNav = null;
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
    const override = overrideJobId === job.id ? groupOverrides[group.id] : undefined;
    if (override !== undefined) {
      return override;
    }
    return group.defaultExpanded || group.hasError || groupContainsSelectedLine(group);
  }

  function setFocusedNavKey(key: string) {
    focusedNav = { jobId: job.id, key };
  }

  function collectVisibleNavKeys(nodes: readonly PageNode[]): ReadonlySet<string> {
    const keys = new Set<string>();
    const pending = [...nodes].reverse();
    while (pending.length > 0) {
      const node = pending.pop();
      if (node === undefined || node.kind === "end") {
        continue;
      }
      keys.add(nodeKey(node));
      if (node.kind === "group" && isGroupExpanded(node.group)) {
        for (let index = node.children.length - 1; index >= 0; index -= 1) {
          pending.push(node.children[index]);
        }
      }
    }
    return keys;
  }

  function setGroupOverride(groupId: string, expanded: boolean) {
    if (overrideJobId !== job.id) {
      overrideJobId = job.id;
      groupOverrides = { [groupId]: expanded };
      return;
    }
    groupOverrides[groupId] = expanded;
  }

  function toggleGroup(group: LogGroup) {
    setGroupOverride(group.id, !isGroupExpanded(group));
  }

  function setAllGroupsExpanded(expanded: boolean) {
    const next: Record<string, boolean> = {};
    for (const group of pages.groups()) {
      next[group.id] = expanded;
    }
    overrideJobId = job.id;
    groupOverrides = next;
  }

  function expandGroupsForLine(lineNumber: number): boolean {
    const enclosing = pages.enclosingGroupsForLine(lineNumber);
    let changed = false;
    for (const group of enclosing) {
      if (!isGroupExpanded(group)) {
        setGroupOverride(group.id, true);
        changed = true;
      }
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

  function jumpToErrorIndex(index: number) {
    assertInvariant(
      Number.isInteger(index) && index >= 0 && index < navigableErrorCount,
      `error index ${index} out of bounds for ${navigableErrorCount}`,
    );
    const target = errorLines[index];
    assertInvariant(target !== undefined, `missing error line at index ${index}`);
    const targetJobId = job.id;
    if (onSelectLines === undefined) {
      uncontrolledErrorLine = { jobId: targetJobId, line: target };
    }
    expandGroupsForLine(target);
    onSelectLines?.({ jobId: targetJobId, startLine: target, endLine: target });
    onPinnedPageChange(pageForLine(target));
    onAnnounce?.(`Error ${index + 1} of ${errorCount}, line ${target} in ${job.name}.`);
    void tick().then(() => {
      if (job.id === targetJobId) {
        revealLine(target, true);
      }
    });
  }

  export function nextError() {
    const next = stepErrorIndex(activeErrorIndex, navigableErrorCount, 1);
    if (next === null) {
      return;
    }
    jumpToErrorIndex(next);
  }

  export function prevError() {
    const prev = stepErrorIndex(activeErrorIndex, navigableErrorCount, -1);
    if (prev === null) {
      return;
    }
    jumpToErrorIndex(prev);
  }

  export function jumpToFirstError() {
    if (navigableErrorCount === 0) {
      return;
    }
    jumpToErrorIndex(0);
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
    uncontrolledErrorLine = null;
    onPinnedPageChange(pageIndex);
    const next = selectJobLine(selectedLines, anchorLine, job.id, lineNumber, event.shiftKey);
    anchorLine = next.anchorLine;
    onSelectLines?.(next.selection);
    revealLine(lineNumber, true);
  }

  function horizontalRow(container: HTMLElement, target: HTMLElement) {
    const groupId = target.dataset.groupId;
    if (groupId === undefined) {
      return { kind: "line" } as const;
    }
    if (target.getAttribute("aria-expanded") === "false") {
      return { kind: "collapsed", groupId } as const;
    }
    const firstChild = container.querySelector<HTMLElement>(
      `[data-group-content="${groupId}"] [data-log-nav="true"]`,
    );
    return { kind: "expanded", groupId, firstChild } as const;
  }

  function onLineKeydown(event: KeyboardEvent) {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) {
      return;
    }
    if (pane === undefined) {
      return;
    }
    const current = event.currentTarget;
    if (!(current instanceof HTMLElement)) {
      return;
    }
    const row = current.closest<HTMLElement>("[data-group-row]");
    const navTarget =
      current.dataset.logNav === "true"
        ? current
        : row?.querySelector<HTMLElement>('[data-log-nav="true"]');
    if (!navTarget) {
      return;
    }
    if (event.key === "F2" && navTarget.dataset.groupHeader === "true") {
      const target = current === navTarget ? row?.querySelector("a") : navTarget;
      if (target) {
        event.preventDefault();
        target.focus();
      }
      return;
    }
    if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
      const parentId = navTarget.closest<HTMLElement>("[data-group-content]")?.dataset.groupContent;
      const parent =
        parentId === undefined
          ? null
          : pane.querySelector<HTMLElement>(
              `[data-group-header="true"][data-group-id="${parentId}"]`,
            );
      const action = resolveHorizontalLogNav<HTMLElement>(
        event.key,
        horizontalRow(pane, navTarget),
        parent,
      );
      if (action.type === "none") {
        return;
      }
      event.preventDefault();
      if (action.type === "focus") {
        action.target.focus();
      } else {
        setGroupOverride(action.groupId, action.type === "expand");
      }
      return;
    }
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") {
      return;
    }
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
    const text = joinJobLogText(
      log,
      showTimes ? { startedAt: job.startedAt, zone: viewerZone.current } : null,
    );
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

  function placeholder(shown: JobView): string {
    return jobPlaceholderText(shown, now);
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

  function rowGridClass(): string {
    return showTimesColumn
      ? "grid grid-cols-[var(--log-line-col)_minmax(0,1fr)] " +
          "sm:grid-cols-[17ch_var(--log-line-col)_minmax(0,1fr)]"
      : "grid grid-cols-[var(--log-line-col)_minmax(0,1fr)]";
  }

  function lineRowClass(line: LogLine, isActive: boolean): string {
    const base = `${rowGridClass()} items-baseline gap-x-3 border-l-2 pr-4 pl-3.5 py-px`;
    if (isActive) {
      return `${base} border-fg-primary bg-status-warning-bg`;
    }
    if (line.isError) {
      return `${base} border-status-error-border bg-status-error-bg/50`;
    }
    return `${base} border-transparent hover:bg-surface-subtle`;
  }

  function lineLabel(line: LogLine): string {
    const label = `Line ${line.number} of ${job.name}`;
    return showTimesColumn && line.receivedAt !== undefined
      ? `${label}, ${logTimeLabel(line.receivedAt, job.startedAt, viewerZone.current)}`
      : label;
  }

  function gutterPlacementClass(hasTime: boolean): string {
    if (!showTimesColumn) {
      return "";
    }
    return hasTime
      ? "col-start-1 row-start-2 sm:col-start-2 sm:row-start-1"
      : "col-start-1 row-start-1 sm:col-start-2 sm:row-start-1";
  }

  function contentPlacementClass(hasTime: boolean): string {
    if (!showTimesColumn) {
      return "min-w-0";
    }
    return hasTime
      ? "col-start-2 row-start-2 min-w-0 sm:col-start-3 sm:row-start-1"
      : "col-start-2 row-start-1 min-w-0 sm:col-start-3 sm:row-start-1";
  }

  function gutterClass(isActive: boolean, hasTime: boolean): string {
    const base =
      "w-full select-none rounded-xs text-right tabular-nums transition-colors " +
      "hover:text-fg-primary";
    const placement = gutterPlacementClass(hasTime);
    const tone = isActive ? "font-semibold text-fg-primary" : "text-fg-muted";
    return placement ? `${placement} ${base} ${tone}` : `${base} ${tone}`;
  }

  function matchClass(active: boolean): string {
    return active
      ? "rounded-xs bg-fg-primary font-semibold text-canvas"
      : "rounded-xs bg-status-warning-bg text-status-warning-text";
  }

  function groupHeaderRowClass(group: LogGroup, isActive: boolean): string {
    const base = `${rowGridClass()} items-center gap-x-3 border-y border-l-2 pr-4 pl-3.5 py-0.5`;
    if (isActive) {
      return `${base} border-l-fg-primary border-y-border-subtle bg-status-warning-bg`;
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

  function groupContentId(group: LogGroup): string {
    return `job-${job.id}-${group.id}`;
  }

  function groupDepthStyle(depth: number): string | undefined {
    return depth > 0 ? `padding-left:${depth * 0.75}rem` : undefined;
  }

  function nodeKey(node: PageNode): string {
    return node.kind !== "group"
      ? `L-${node.line.number}`
      : `G-${node.group.id}-${node.headerIndex === null ? "c" : "s"}`;
  }
</script>

<div
  class="flex flex-wrap items-center justify-between gap-2.5 border-b border-border-subtle px-4
         py-2"
>
  <div class="flex flex-wrap items-center gap-2">
    <div class="relative">
      <TextInput
        bind:element={searchElement}
        type="search"
        size="sm"
        mono
        bind:value={searchInput}
        onkeydown={onSearchKeydown}
        placeholder="Search logs…"
        aria-label={`Search logs of ${job.name}`}
        aria-keyshortcuts="/"
        wrapperClass="w-56 sm:w-64"
        class="min-h-9 pr-8"
      />
      {#if searchInput === ""}
        <kbd
          aria-hidden="true"
          class="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 rounded-xs border
                 border-border-default bg-surface-elevated px-1.5 py-0.5 font-mono text-[10px]
                 leading-none text-fg-muted"
        >
          /
        </kbd>
      {/if}
    </div>
    <Button
      type="button"
      variant="secondary"
      size="sm"
      class="min-h-9 gap-1.5"
      onclick={() => stepMatch(-1)}
      disabled={navigableCount === 0}
      aria-keyshortcuts="Shift+N"
      aria-label={`Previous match in ${job.name}`}
      title="Previous match (N)"
    >
      <span aria-hidden="true">↑</span>
      <kbd
        aria-hidden="true"
        class="rounded-xs border border-border-default bg-canvas px-1 py-px font-mono text-[10px]
               leading-none text-fg-muted"
      >
        N
      </kbd>
    </Button>
    <Button
      type="button"
      variant="secondary"
      size="sm"
      class="min-h-9 gap-1.5"
      onclick={() => stepMatch(1)}
      disabled={navigableCount === 0}
      aria-keyshortcuts="n"
      aria-label={`Next match in ${job.name}`}
      title="Next match (n)"
    >
      <span aria-hidden="true">↓</span>
      <kbd
        aria-hidden="true"
        class="rounded-xs border border-border-default bg-canvas px-1 py-px font-mono text-[10px]
               leading-none text-fg-muted"
      >
        n
      </kbd>
    </Button>
    <span class="font-mono text-xs text-fg-muted tabular-nums" role="status">
      {#if search !== null}
        {activeMatch === null ? "No matches" : `${activeMatch + 1} of ${search.totalMatches}`}
        {#if search.capped}(first {navigableCount} highlighted){/if}
      {/if}
    </span>
    {#if firstErrorLine !== null && navigableErrorCount > 0}
      <div
        data-error-stepper
        class="inline-flex min-h-9 items-center gap-1.5 rounded-control border
               border-status-error-border bg-status-error-bg px-2 font-mono text-xs
               text-status-error-text tabular-nums"
      >
        <span data-error-stepper-status>{errorStepperLabel}</span>
        <div class="flex items-center gap-0.5">
          <Button
            type="button"
            variant="plain"
            class="inline-flex min-h-7 items-center gap-1 rounded-xs px-1.5 py-0.5
                   text-status-error-text hover:bg-surface/40"
            onclick={prevError}
            aria-keyshortcuts="Shift+E"
            aria-label={`Previous error in ${job.name} (${errorCount} total, ` +
              `first at line ${firstErrorLine})`}
            title="Previous error (E)"
          >
            <span aria-hidden="true">↑</span>
            <kbd
              aria-hidden="true"
              class="rounded-xs border border-status-error-border bg-canvas/60 px-1 py-px font-mono
                     text-[10px] leading-none"
            >
              E
            </kbd>
          </Button>
          <Button
            type="button"
            variant="plain"
            class="inline-flex min-h-7 items-center gap-1 rounded-xs px-1.5 py-0.5
                   text-status-error-text hover:bg-surface/40"
            onclick={nextError}
            aria-keyshortcuts="e"
            aria-label={`Next error in ${job.name} (${errorCount} total, ` +
              `first at line ${firstErrorLine})`}
            title="Next error (e)"
          >
            <span aria-hidden="true">↓</span>
            <kbd
              aria-hidden="true"
              class="rounded-xs border border-status-error-border bg-canvas/60 px-1 py-px font-mono
                     text-[10px] leading-none"
            >
              e
            </kbd>
          </Button>
        </div>
      </div>
    {/if}
  </div>
  <div class="flex flex-wrap items-center gap-2">
    {#if firstTimedAt !== null}
      <Button
        type="button"
        variant="secondary"
        size="sm"
        class="min-h-9 aria-pressed:border-fg-primary aria-pressed:bg-surface-elevated
               aria-pressed:font-semibold"
        aria-pressed={showTimes}
        onclick={() => (showTimes = !showTimes)}
      >
        {showTimes
          ? `Hide times (${formatTimeZoneSuffix(firstTimedAt, viewerZone.current)})`
          : "Show times"}
      </Button>
    {/if}
    {#if groupExpansion !== "none"}
      <Button
        type="button"
        variant="secondary"
        size="sm"
        class="min-h-9"
        disabled={groupExpansion === "expanded"}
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
        disabled={groupExpansion === "collapsed"}
        onclick={() => setAllGroupsExpanded(false)}
        aria-label={`Collapse all log groups in ${job.name}`}
      >
        Collapse all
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

{#snippet lineTimeCell(
  receivedAt: string | undefined,
  isGroupHeader: boolean,
)}{#if showTimesColumn && receivedAt !== undefined}<time
      datetime={receivedAt}
      title={utcFullTitle(receivedAt)}
      aria-hidden="true"
      class={isGroupHeader
        ? "col-start-2 row-start-1 pt-1 text-[11px] leading-tight text-fg-muted " +
          "tabular-nums whitespace-nowrap select-none sm:col-start-1 sm:row-start-1 " +
          "sm:pt-0 sm:text-left sm:text-xs sm:leading-relaxed"
        : "col-start-2 row-start-1 mb-0.5 text-[11px] leading-tight text-fg-muted " +
          "tabular-nums whitespace-nowrap select-none sm:col-start-1 sm:row-start-1 " +
          "sm:mb-0 sm:text-left sm:text-xs sm:leading-relaxed"}
      >{compactLogTimeLabel(receivedAt, job.startedAt, viewerZone.current)}</time
    >{/if}{/snippet}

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
)}{#each nodes as node (nodeKey(node))}{#if node.kind === "end"}<span
        id={`job-${job.id}-L${node.line.number}`}
        data-line-number={node.line.number}
        class="block h-0"
        aria-hidden="true"
      ></span>{:else if node.kind === "line"}{@const line = node.line}{@const key =
        nodeKey(node)}{@const badge = segmentStreamBadge(lines, node.index)}{@const isActive =
        isLineSelected(selectedLines, job.id, line.number)}{@const runs =
        pageRuns[node.index]}{@const lineMatches = highlights?.matchesByLine.get(
        node.index,
      )}{@const hasTime = line.receivedAt !== undefined}<span
        id={`job-${job.id}-L${line.number}`}
        data-line-number={line.number}
        data-error-line={line.isError ? "true" : undefined}
        data-active-line={isActive ? "true" : undefined}
        class={lineRowClass(line, isActive)}
        >{@render lineTimeCell(line.receivedAt, false)}<a
          href={formatLineFragment(job.id, line.number)}
          onclick={(event) => onLineAnchorClick(event, line.number)}
          aria-label={lineLabel(line)}
          aria-current={isActive ? "location" : undefined}
          tabindex={rovingKey === key ? 0 : -1}
          data-log-nav="true"
          onfocus={() => setFocusedNavKey(key)}
          onkeydown={onLineKeydown}
          class={gutterClass(isActive, hasTime)}>{line.number}</a
        ><span
          style={groupDepthStyle(node.depth > 1 ? node.depth - 1 : 0)}
          class={[
            contentPlacementClass(hasTime),
            streamClass(line.stream),
            node.depth > 0 && "border-l border-border-default pl-3",
          ]}
          >{#if badge}<span class={streamBadgeClass(badge.stream)}>{badge.label}</span
            >{" "}{/if}{#if runs.length === 0}&nbsp;{:else}{@render lineRuns(
              runs,
              lineMatches,
            )}{/if}</span
        ></span
      >{:else}{@const group = node.group}{@const key = nodeKey(node)}{@const expanded =
        isGroupExpanded(group)}{@const contentId = groupContentId(group)}{@const headerLine =
        node.headerIndex === null ? undefined : lines[node.headerIndex]}{@const hasHeaderTime =
        headerLine?.receivedAt !== undefined}{@const isActive =
        node.headerIndex !== null &&
        isLineSelected(selectedLines, job.id, group.startLine)}{@const titleMatches =
        node.headerIndex === null
          ? undefined
          : highlights?.matchesByLine.get(node.headerIndex)}<span
        id={node.headerIndex !== null ? `job-${job.id}-L${group.startLine}` : undefined}
        data-line-number={node.headerIndex === null ? undefined : group.startLine}
        data-active-line={isActive ? "true" : undefined}
        data-group-row={group.id}
        class={groupHeaderRowClass(group, isActive)}
        >{@render lineTimeCell(headerLine?.receivedAt, true)}{#if headerLine !== undefined}<a
            href={formatLineFragment(job.id, group.startLine)}
            onclick={(event) => onLineAnchorClick(event, group.startLine)}
            aria-label={lineLabel(headerLine)}
            aria-current={isActive ? "location" : undefined}
            tabindex={-1}
            onfocus={() => setFocusedNavKey(key)}
            onkeydown={onLineKeydown}
            class={gutterClass(isActive, hasHeaderTime)}>{group.startLine}</a
          >{:else}<span
            aria-hidden="true"
            class={[
              gutterPlacementClass(false),
              "w-full select-none text-right text-fg-muted tabular-nums",
            ]}>…</span
          >{/if}<Button
          variant="plain"
          type="button"
          style={groupDepthStyle(node.depth)}
          tabindex={rovingKey === key ? 0 : -1}
          data-log-nav="true"
          data-group-header="true"
          aria-keyshortcuts={node.headerIndex === null ? undefined : "F2"}
          title={node.headerIndex === null ? undefined : "Press F2 to focus the line link"}
          data-group-id={group.id}
          data-group-continuation={node.headerIndex === null ? "true" : undefined}
          data-group-error={group.hasError ? "true" : undefined}
          aria-expanded={expanded}
          aria-controls={contentId}
          onclick={() => toggleGroup(group)}
          onfocus={() => setFocusedNavKey(key)}
          onkeydown={onLineKeydown}
          class={[
            contentPlacementClass(hasHeaderTime),
            "flex min-h-9 w-full cursor-pointer items-center justify-between gap-3 rounded-xs",
            "text-left select-none focus-visible:-outline-offset-2",
          ]}
          ><span class="flex min-w-0 items-center gap-1.5"
            ><svg
              aria-hidden="true"
              viewBox="0 0 16 16"
              fill="currentColor"
              class={`h-3.5 w-3.5 shrink-0 transition-transform ${
                expanded ? "rotate-90" : ""
              } ${group.hasError ? "text-status-error-dot" : "text-fg-muted"}`}
              ><path fill-rule="evenodd" d={CHEVRON_PATH} clip-rule="evenodd" /></svg
            ><span class="min-w-0 break-all whitespace-pre-wrap font-semibold text-fg-primary"
              >{@render lineRuns(
                [{ text: group.title, style: DEFAULT_ANSI_STYLE }],
                titleMatches,
              )}</span
            >{#if node.headerIndex === null}<span
                class="shrink-0 text-[11px] font-normal text-fg-muted">(continued)</span
              >{/if}</span
          ><span class="shrink-0 font-mono text-[11px] font-normal text-fg-muted tabular-nums"
            >{formatGroupLineCount(group.lineCount)}</span
          ></Button
        ></span
      >{#if expanded}<span id={contentId} data-group-content={group.id} class="block"
          >{@render renderNodes(node.children)}</span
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
    style={`--log-line-col:${lineColWidth}`}
    class={LOG_CLASS}
    role="region"
    aria-label={`log of ${job.name}`}
    tabindex="0">{#if lines.length > 0}{@render renderNodes(pageNodes)}{:else}<span
        class="block px-4 py-1 text-fg-muted">{placeholder(job)}</span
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
