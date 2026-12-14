<script lang="ts">
  import { logDownloadFilename, searchLogSegments, type LogSegment } from "$lib/log-search";
  import type { LogStreamName } from "$lib/runs";

  interface Props {
    runId: string;
    jobId: string;
    jobName: string;
    jobState: string;
    segments: LogSegment[];
    appended: number;
    unfollowed: boolean;
    onUnfollowedChange: (unfollowed: boolean) => void;
  }

  let {
    runId,
    jobId,
    jobName,
    jobState,
    segments,
    appended,
    unfollowed,
    onUnfollowedChange,
  }: Props = $props();

  const SCROLL_SLACK_PX = 48;
  const SEARCH_DEBOUNCE_MS = 120;
  const LOG_CLASS =
    "max-h-[65vh] overflow-auto bg-zinc-950 px-4 py-3 font-mono text-xs leading-relaxed " +
    "whitespace-pre-wrap break-all";

  let pane = $state<HTMLElement | undefined>(undefined);
  let searchInput = $state("");
  let debouncedQuery = $state("");
  let activeMatch = $state(0);
  let copyState = $state<"idle" | "copied" | "failed">("idle");
  let copyResetTimer: ReturnType<typeof setTimeout> | undefined;

  const hasLog = $derived(segments.length > 0);

  $effect(() => {
    const next = searchInput.trim();
    if (next.length === 0) {
      debouncedQuery = "";
      activeMatch = 0;
      return;
    }
    const timer = setTimeout(() => {
      debouncedQuery = next;
      activeMatch = 0;
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  });

  const searchResult = $derived(
    debouncedQuery.length > 0 ? searchLogSegments(segments, debouncedQuery) : null,
  );

  const matchCount = $derived(searchResult?.totalMatches ?? 0);
  const navigableCount = $derived(searchResult?.highlightedMatches ?? 0);

  $effect(() => {
    if (navigableCount === 0) {
      activeMatch = 0;
    } else if (activeMatch >= navigableCount) {
      activeMatch = navigableCount - 1;
    }
  });

  $effect(() => {
    void appended;
    if (pane !== undefined && !unfollowed) {
      pane.scrollTop = pane.scrollHeight;
    }
  });

  $effect(() => {
    if (debouncedQuery.length === 0 || navigableCount === 0 || pane === undefined) {
      return;
    }
    const target = pane.querySelector<HTMLElement>(`mark[data-match-index="${activeMatch}"]`);
    if (target !== null) {
      onUnfollowedChange(true);
      target.scrollIntoView({ block: "center", behavior: "smooth" });
    }
  });

  $effect(() => {
    return () => {
      if (copyResetTimer !== undefined) {
        clearTimeout(copyResetTimer);
      }
    };
  });

  function placeholder(state: string): string {
    return state === "queued" ? "Waiting for a worker…" : "No output yet.";
  }

  function streamClass(stream: LogStreamName): string {
    switch (stream) {
      case "stderr":
        return "text-zinc-300";
      case "system":
        return "text-amber-300/80";
      default:
        return "text-zinc-100";
    }
  }

  function onScroll(element: HTMLElement) {
    const scrolledUp =
      element.scrollHeight - element.scrollTop - element.clientHeight >= SCROLL_SLACK_PX;
    if (scrolledUp !== unfollowed) {
      onUnfollowedChange(scrolledUp);
    }
  }

  function jumpToBottom() {
    onUnfollowedChange(false);
    if (pane !== undefined) {
      pane.scrollTop = pane.scrollHeight;
    }
  }

  function prevMatch() {
    if (navigableCount === 0) {
      return;
    }
    activeMatch = (activeMatch - 1 + navigableCount) % navigableCount;
  }

  function nextMatch() {
    if (navigableCount === 0) {
      return;
    }
    activeMatch = (activeMatch + 1) % navigableCount;
  }

  function onSearchKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      if (event.shiftKey) {
        prevMatch();
      } else {
        nextMatch();
      }
    } else if (event.key === "Escape") {
      searchInput = "";
      debouncedQuery = "";
      activeMatch = 0;
    }
  }

  function plainLogText(): string {
    return segments.map((part) => part.text).join("");
  }

  async function copyLogs() {
    if (!hasLog) {
      return;
    }
    if (copyResetTimer !== undefined) {
      clearTimeout(copyResetTimer);
    }
    try {
      await navigator.clipboard.writeText(plainLogText());
      copyState = "copied";
    } catch {
      copyState = "failed";
    }
    copyResetTimer = setTimeout(() => {
      copyState = "idle";
    }, 2_000);
  }

  function downloadLogs() {
    if (!hasLog) {
      return;
    }
    const blob = new Blob([plainLogText()], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = logDownloadFilename(runId, jobName);
    document.body.append(link);
    link.click();
    link.remove();
    URL.revokeObjectURL(url);
  }
</script>

<div
  class="flex flex-wrap items-center justify-between gap-2.5 border-b border-zinc-800 bg-zinc-900/70
         px-4 py-2"
>
  <div class="flex flex-wrap items-center gap-2">
    <div class="relative flex items-center">
      <input
        type="search"
        bind:value={searchInput}
        onkeydown={onSearchKeydown}
        placeholder="Search logs…"
        aria-label={`Search logs of ${jobName}`}
        id={`log-search-${jobId}`}
        class="w-56 rounded-md border border-zinc-700/80 bg-zinc-950 py-1 pr-20 pl-2.5 font-mono
               text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-amber-400
               focus:outline-none sm:w-64"
      />
      {#if debouncedQuery.length > 0}
        <span
          class="pointer-events-none absolute right-2.5 font-mono text-[11px] text-zinc-400"
          aria-live="polite"
        >
          {#if matchCount === 0}
            0 / 0
          {:else}
            {activeMatch + 1} / {matchCount}
          {/if}
        </span>
      {/if}
    </div>

    <div
      class="inline-flex items-center overflow-hidden rounded-md border border-zinc-700/80
             bg-zinc-900"
    >
      <button
        type="button"
        onclick={prevMatch}
        disabled={navigableCount === 0}
        title="Previous match (Shift+Enter)"
        aria-label={`Previous match in ${jobName}`}
        class="px-2 py-1 font-mono text-xs text-zinc-300 transition-colors hover:bg-zinc-800
               hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-40"
      >
        ↑
      </button>
      <span class="h-4 w-px bg-zinc-800" aria-hidden="true"></span>
      <button
        type="button"
        onclick={nextMatch}
        disabled={navigableCount === 0}
        title="Next match (Enter)"
        aria-label={`Next match in ${jobName}`}
        class="px-2 py-1 font-mono text-xs text-zinc-300 transition-colors hover:bg-zinc-800
               hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-40"
      >
        ↓
      </button>
    </div>

    {#if searchResult?.capped}
      <span class="font-mono text-[11px] text-amber-300/80">
        showing first {navigableCount} highlights
      </span>
    {/if}
  </div>

  <div class="flex items-center gap-2">
    <button
      type="button"
      onclick={copyLogs}
      disabled={!hasLog}
      class="rounded-md border border-zinc-700/80 bg-zinc-900 px-2.5 py-1 text-xs font-medium
             text-zinc-300 transition-colors hover:border-zinc-600 hover:bg-zinc-800
             hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-40"
    >
      {#if copyState === "copied"}
        Copied
      {:else if copyState === "failed"}
        Copy failed
      {:else}
        Copy
      {/if}
    </button>
    <button
      type="button"
      onclick={downloadLogs}
      disabled={!hasLog}
      class="rounded-md border border-zinc-700/80 bg-zinc-900 px-2.5 py-1 text-xs font-medium
             text-zinc-300 transition-colors hover:border-zinc-600 hover:bg-zinc-800
             hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-40"
    >
      Download
    </button>
  </div>
</div>

<div class="relative">
  <pre
    bind:this={pane}
    onscroll={(event) => onScroll(event.currentTarget)}
    class={LOG_CLASS}
    aria-label={`log of ${jobName}`}>{#if hasLog}{#if searchResult !== null}{#each searchResult.segments as seg, i (i)}<span
            class={streamClass(seg.stream)}
            >{#each seg.parts as part, j (j)}{#if part.matchIndex !== null}<mark
                  data-match-index={part.matchIndex}
                  class={part.matchIndex === activeMatch
                    ? "rounded-xs bg-amber-400 px-0.5 font-semibold text-zinc-950"
                    : "rounded-xs bg-amber-400/25 text-amber-100"}>{part.text}</mark
                >{:else}{part.text}{/if}{/each}</span
          >{/each}{:else}{#each segments as part, i (i)}<span class={streamClass(part.stream)}
            >{part.text}</span
          >{/each}{/if}{:else}<span class="text-zinc-600">{placeholder(jobState)}</span>{/if}</pre>

  {#if unfollowed}
    <button
      type="button"
      onclick={jumpToBottom}
      class="absolute right-4 bottom-3 inline-flex items-center gap-1.5 rounded-full border
             border-zinc-700 bg-zinc-900/95 px-3 py-1 font-mono text-xs text-zinc-100 shadow-lg
             backdrop-blur-xs transition-colors hover:border-amber-400/60 hover:bg-zinc-800"
    >
      Jump to bottom ↓
    </button>
  {/if}
</div>
