<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import {
    nextEnabledOptionIndex,
    type SegmentedToggleOption,
  } from "$lib/components/ui/SegmentedToggle.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { createLazyComponentController, type LazyComponentState } from "$lib/lazy-component";
  import { partitionRunSummaryItems, type RunSummaryItem } from "$lib/run-summary";
  import { ssrOptionalViewers, type MarkdownSummaryComponent } from "$lib/runs-ssr-viewers";
  import { ANNOTATION_STYLES_BY_PRIORITY, type AnnotationStyle, type JobView } from "$lib/runs";
  import { NO_SCROLL_FADES, verticalScrollFades } from "$lib/scroll-fades";

  type StyleFilter = "all" | AnnotationStyle;

  interface Props {
    runId: string;
    items: readonly RunSummaryItem[];
    selectedJobId: string | null;
    onSelectJob: (job: JobView) => void;
    initialMarkdownSummary?: MarkdownSummaryComponent | null;
  }

  const STYLE_FILTER_LABELS: Record<StyleFilter, string> = {
    all: "All",
    error: "Error",
    warning: "Warning",
    success: "Success",
    info: "Info",
  };

  let { runId, items, selectedJobId, onSelectJob, initialMarkdownSummary }: Props = $props();

  let collapsed = $state(false);
  let activeStyleFilter = $state<StyleFilter>("all");
  let collapsedCardIds = $state.raw<ReadonlySet<string>>(new Set());
  let bodyElement = $state<HTMLDivElement | null>(null);
  let verticalFades = $state.raw(NO_SCROLL_FADES);
  let styleFilterElements: Array<HTMLButtonElement | undefined> = [];
  const resolvedInitialMarkdownSummary = untrack(() =>
    initialMarkdownSummary !== undefined
      ? initialMarkdownSummary
      : ssrOptionalViewers.markdownSummary,
  );
  let markdownSummaryState = $state.raw<LazyComponentState<MarkdownSummaryComponent>>(
    resolvedInitialMarkdownSummary !== null
      ? { kind: "loaded", component: resolvedInitialMarkdownSummary }
      : { kind: "idle" },
  );
  const markdownSummaryLoader = createLazyComponentController<MarkdownSummaryComponent>({
    label: "run summary markdown",
    load: () => import("$lib/components/MarkdownSummary.svelte"),
    initial: resolvedInitialMarkdownSummary,
    onStateChange: (next) => {
      markdownSummaryState = next;
    },
  });

  onDestroy(() => {
    markdownSummaryLoader.dispose();
  });

  $effect(() => {
    if (initialMarkdownSummary !== undefined && initialMarkdownSummary !== null) {
      markdownSummaryLoader.seed(initialMarkdownSummary);
    }
  });

  $effect(() => {
    void runId;
    if (items.length > 0) {
      markdownSummaryLoader.ensure();
    }
  });

  $effect(() => {
    void runId;
    return () => {
      collapsed = false;
      activeStyleFilter = "all";
      collapsedCardIds = new Set();
      verticalFades = NO_SCROLL_FADES;
      markdownSummaryLoader.resetFailed();
      scrollBodyToTop();
    };
  });

  const styleCounts = $derived.by(() => {
    const counts: Record<AnnotationStyle, number> = {
      error: 0,
      warning: 0,
      success: 0,
      info: 0,
    };
    for (const item of items) {
      counts[item.style] += 1;
    }
    return counts;
  });

  const availableStyles = $derived(
    ANNOTATION_STYLES_BY_PRIORITY.filter((style) => styleCounts[style] > 0),
  );
  const showStyleFilters = $derived(availableStyles.length > 1);
  const styleFilters = $derived<readonly StyleFilter[]>(["all", ...availableStyles]);
  const styleFilterOptions = $derived<readonly SegmentedToggleOption<StyleFilter>[]>(
    styleFilters.map((filter) => ({
      value: filter,
      label: `${STYLE_FILTER_LABELS[filter]} (${
        filter === "all" ? items.length : styleCounts[filter]
      })`,
    })),
  );
  const effectiveStyleFilter = $derived<StyleFilter>(
    showStyleFilters && styleFilters.includes(activeStyleFilter) ? activeStyleFilter : "all",
  );
  const filteredItems = $derived(
    effectiveStyleFilter === "all"
      ? items
      : items.filter((item) => item.style === effectiveStyleFilter),
  );
  const partitioned = $derived(partitionRunSummaryItems(filteredItems));

  function updateScrollFades() {
    if (collapsed || bodyElement === null || !bodyElement.isConnected) {
      verticalFades = NO_SCROLL_FADES;
      return;
    }
    verticalFades = verticalScrollFades(bodyElement);
  }

  $effect(() => {
    const element = bodyElement;
    if (collapsed || element === null) {
      verticalFades = NO_SCROLL_FADES;
      return;
    }
    updateScrollFades();
    if (typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(() => {
      updateScrollFades();
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
      verticalFades = NO_SCROLL_FADES;
    };
  });

  $effect(() => {
    void runId;
    void effectiveStyleFilter;
    void filteredItems;
    void collapsedCardIds;
    void markdownSummaryState;
    if (collapsed || bodyElement === null) {
      verticalFades = NO_SCROLL_FADES;
      return;
    }
    void tick().then(() => {
      updateScrollFades();
    });
  });

  function scrollBodyToTop() {
    if (bodyElement !== null) {
      bodyElement.scrollTop = 0;
      updateScrollFades();
    }
  }

  function selectStyleFilter(filter: StyleFilter) {
    activeStyleFilter = filter;
    collapsed = false;
    scrollBodyToTop();
  }

  function handleStyleFilterKeydown(event: KeyboardEvent, currentIndex: number) {
    if (
      event.defaultPrevented ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.isComposing
    ) {
      return;
    }
    const nextIndex = nextEnabledOptionIndex(styleFilterOptions, currentIndex, event.key);
    if (nextIndex === null) {
      return;
    }
    event.preventDefault();
    const nextFilter = styleFilterOptions[nextIndex]?.value;
    if (nextFilter === undefined) {
      return;
    }
    selectStyleFilter(nextFilter);
    if (nextIndex !== currentIndex) {
      void tick().then(() => {
        const targetIndex = styleFilters.indexOf(nextFilter);
        const targetElement = targetIndex >= 0 ? styleFilterElements[targetIndex] : undefined;
        if (targetElement && targetElement.isConnected && !targetElement.disabled) {
          targetElement.focus();
        }
      });
    }
  }

  function toggleCardCollapsed(id: string) {
    const next = new Set(collapsedCardIds);
    if (!next.delete(id)) {
      next.add(id);
    }
    collapsedCardIds = next;
  }

  function styleShellClasses(style: AnnotationStyle): string {
    switch (style) {
      case "error":
        return "border-status-error-border bg-status-error-bg/60";
      case "warning":
        return "border-status-warning-border bg-status-warning-bg/60";
      case "success":
        return "border-status-ok-border bg-surface-elevated/45";
      case "info":
        return "border-border-subtle bg-surface-elevated/35";
    }
  }

  function styleHeaderBorder(style: AnnotationStyle): string {
    switch (style) {
      case "error":
        return "border-status-error-border";
      case "warning":
        return "border-status-warning-border";
      case "success":
        return "border-status-ok-border/60";
      case "info":
        return "border-border-subtle";
    }
  }

  function styleAccentText(style: AnnotationStyle): string {
    switch (style) {
      case "error":
        return "text-status-error-text";
      case "warning":
        return "text-status-warning-text";
      case "success":
        return "text-status-ok-text";
      case "info":
        return "text-status-info-text";
    }
  }

  function styleIconLabel(style: AnnotationStyle): string {
    switch (style) {
      case "error":
        return "!";
      case "warning":
        return "▲";
      case "success":
        return "✓";
      case "info":
        return "i";
    }
  }
</script>

{#snippet renderItemCard(item: RunSummaryItem)}
  {@const job = item.job}
  {@const isSelected = job !== null && job.id === selectedJobId}
  {@const canCollapse = item.layout === "card"}
  {@const isCardCollapsed = canCollapse && collapsedCardIds.has(item.id)}
  {@const cardToggleLabel = isCardCollapsed ? "Expand" : "Collapse"}
  {@const cardBodyId = `run-summary-card-body-${item.id}`}
  <article
    class={`overflow-hidden rounded-lg border transition-colors ${styleShellClasses(item.style)}`}
    data-annotation-style={item.style}
    data-annotation-context={item.context}
  >
    <div
      class={[
        "flex flex-wrap items-center justify-between gap-2 px-4 py-3",
        !isCardCollapsed && `border-b ${styleHeaderBorder(item.style)}`,
      ]}
    >
      <div class="flex min-w-0 flex-wrap items-center gap-2">
        <span
          aria-hidden="true"
          class={`inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full border
                  border-current/30 font-mono text-[11px] font-semibold
                  ${styleAccentText(item.style)}`}
        >
          {styleIconLabel(item.style)}
        </span>
        <h3
          title={item.title}
          class={`truncate text-sm font-semibold tracking-tight ${styleAccentText(item.style)}`}
        >
          {item.title}
        </h3>
        <span
          title={item.jobName}
          class={[
            "inline-block max-w-44 truncate rounded border border-border-subtle " +
              "bg-canvas/70 px-2 py-0.5 font-mono text-[11px]",
            job !== null ? "text-fg-secondary" : "text-fg-muted",
          ]}
        >
          {item.jobName}
        </span>
      </div>
      {#if job !== null || canCollapse}
        <div class="flex shrink-0 items-center gap-1.5">
          {#if job !== null}
            <Button
              type="button"
              variant="secondary"
              size="sm"
              onclick={() => onSelectJob(job)}
              aria-label={`Jump to job ${item.jobName}`}
              aria-current={isSelected ? "true" : undefined}
              class={[
                "shrink-0 gap-1.5",
                isSelected && "border-fg-primary! hover:border-fg-primary!",
              ]}
            >
              <span>Jump to job</span>
              <span aria-hidden="true">→</span>
            </Button>
          {/if}
          {#if canCollapse}
            <Button
              type="button"
              variant="secondary"
              size="sm"
              aria-expanded={!isCardCollapsed}
              aria-controls={!isCardCollapsed ? cardBodyId : undefined}
              aria-label={`${cardToggleLabel} ${item.title} for ${item.jobName}`}
              onclick={() => toggleCardCollapsed(item.id)}
              class="shrink-0 gap-1 font-mono text-[11px]"
            >
              <span>{cardToggleLabel}</span>
              <span aria-hidden="true">{isCardCollapsed ? "▾" : "▴"}</span>
            </Button>
          {/if}
        </div>
      {/if}
    </div>
    {#if !isCardCollapsed}
      <div id={cardBodyId} class="px-4 py-3.5">
        {#if markdownSummaryState.kind === "loaded"}
          {@const MarkdownSummaryView = markdownSummaryState.component}
          <MarkdownSummaryView content={item.markdown} embedded={true} tableCaption={item.title} />
        {:else if markdownSummaryState.kind === "failed"}
          <AlertBanner tone="error" title="Could not load summary">
            {#snippet action()}
              <Button
                type="button"
                size="sm"
                variant="secondary"
                onclick={markdownSummaryLoader.retry}
              >
                Retry
              </Button>
            {/snippet}
            <p>The markdown viewer failed to load. Check your connection and try again.</p>
          </AlertBanner>
        {:else}
          <div role="status" class="text-xs text-fg-muted">Loading summary…</div>
        {/if}
      </div>
    {/if}
  </article>
{/snippet}

{#if items.length > 0}
  <SurfaceCard
    as="section"
    padding="none"
    ariaLabelledby="run-summary-heading"
    class="overflow-hidden"
  >
    <div
      class={[
        "flex flex-wrap items-center justify-between gap-2 bg-surface-header/60 px-5 py-3.5",
        !collapsed && "border-b border-border-subtle",
      ]}
    >
      <div class="flex flex-wrap items-center gap-3">
        <SectionHeading id="run-summary-heading" title="Run Summary" />
        <span
          class="rounded-full border border-border-subtle bg-canvas/70 px-2.5 py-0.5 font-mono
                 text-[11px] tabular-nums text-fg-secondary"
        >
          {#if effectiveStyleFilter === "all"}
            {items.length}
            {items.length === 1 ? "annotation" : "annotations"}
          {:else}
            {filteredItems.length} of {items.length} annotations
          {/if}
        </span>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        {#if showStyleFilters}
          <div
            role="group"
            aria-label="Filter annotations by style"
            class="flex flex-wrap items-center gap-1"
          >
            {#each styleFilters as filter, index (filter)}
              <Button
                bind:element={styleFilterElements[index]}
                type="button"
                variant="plain"
                aria-pressed={effectiveStyleFilter === filter}
                tabindex={effectiveStyleFilter === filter ? 0 : -1}
                onclick={() => selectStyleFilter(filter)}
                onkeydown={(event: KeyboardEvent) => handleStyleFilterKeydown(event, index)}
                class={[
                  "inline-flex min-h-11 sm:min-h-9 items-center rounded-control border px-2.5 " +
                    "font-mono text-[11px] font-medium tabular-nums",
                  effectiveStyleFilter === filter
                    ? "border-fg-primary bg-surface-elevated text-fg-primary"
                    : "border-border-control bg-canvas/70 text-fg-secondary " +
                      "hover:border-fg-secondary hover:text-fg-primary",
                ]}
              >
                {STYLE_FILTER_LABELS[filter]} ({filter === "all"
                  ? items.length
                  : styleCounts[filter]})
              </Button>
            {/each}
          </div>
        {/if}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          aria-expanded={!collapsed}
          aria-controls={!collapsed ? "run-summary-body" : undefined}
          onclick={() => {
            collapsed = !collapsed;
          }}
          class="gap-1.5 font-mono text-[11px]"
        >
          <span>{collapsed ? "Expand" : "Collapse"}</span>
          <span aria-hidden="true">{collapsed ? "▾" : "▴"}</span>
        </Button>
      </div>
    </div>

    {#if !collapsed}
      <div class="relative">
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div
          bind:this={bodyElement}
          id="run-summary-body"
          tabindex="0"
          role="region"
          aria-label="Run summary annotations"
          onscroll={updateScrollFades}
          class="max-h-[32rem] space-y-4 overflow-y-auto p-5 focus-visible:outline-2
                 focus-visible:-outline-offset-2 focus-visible:outline-fg-primary"
        >
          {#if partitioned.banners.length > 0}
            <div class="space-y-3">
              {#each partitioned.banners as item (item.id)}
                {@render renderItemCard(item)}
              {/each}
            </div>
          {/if}
          {#if partitioned.cards.length > 0}
            <div
              class={partitioned.cards.length === 1
                ? "grid grid-cols-1 gap-4"
                : "grid grid-cols-1 gap-4 lg:grid-cols-2"}
            >
              {#each partitioned.cards as item (item.id)}
                {@render renderItemCard(item)}
              {/each}
            </div>
          {/if}
        </div>
        {#if verticalFades.showStartFade}
          <div
            aria-hidden="true"
            data-run-summary-overflow-top="true"
            class="pointer-events-none absolute inset-x-0 top-0 z-10 h-6 bg-linear-to-b
                   from-surface to-transparent"
          ></div>
        {/if}
        {#if verticalFades.showEndFade}
          <div
            aria-hidden="true"
            data-run-summary-overflow-bottom="true"
            class="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-6 bg-linear-to-t
                   from-surface to-transparent"
          ></div>
        {/if}
      </div>
    {/if}
  </SurfaceCard>
{/if}
