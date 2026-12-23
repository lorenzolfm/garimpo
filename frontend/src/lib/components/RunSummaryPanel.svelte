<script lang="ts">
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
  import { Button, SectionHeading, SurfaceCard } from "$lib/components/ui";
  import { partitionRunSummaryItems, type RunSummaryItem } from "$lib/run-summary";
  import type { AnnotationStyle, JobView } from "$lib/runs";

  type StyleFilter = "all" | AnnotationStyle;

  interface Props {
    runId: string;
    items: readonly RunSummaryItem[];
    selectedJobId: string | null;
    onSelectJob: (job: JobView) => void;
  }

  const STYLE_FILTER_ORDER: readonly AnnotationStyle[] = ["error", "warning", "success", "info"];

  const STYLE_LABELS: Record<AnnotationStyle, string> = {
    error: "Error",
    warning: "Warning",
    success: "Success",
    info: "Info",
  };

  let { runId, items, selectedJobId, onSelectJob }: Props = $props();

  let collapsed = $state(false);
  let activeStyleFilter = $state<StyleFilter>("all");
  let cardCollapseOverrides = $state<Record<string, boolean>>({});

  $effect(() => {
    void runId;
    return () => {
      collapsed = false;
      activeStyleFilter = "all";
      cardCollapseOverrides = {};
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

  const availableStyles = $derived(STYLE_FILTER_ORDER.filter((style) => styleCounts[style] > 0));
  const showStyleFilters = $derived(availableStyles.length > 1);
  const effectiveStyleFilter = $derived<StyleFilter>(
    activeStyleFilter === "all" || styleCounts[activeStyleFilter] > 0 ? activeStyleFilter : "all",
  );
  const filteredItems = $derived(
    effectiveStyleFilter === "all"
      ? items
      : items.filter((item) => item.style === effectiveStyleFilter),
  );
  const partitioned = $derived(partitionRunSummaryItems(filteredItems));

  function selectStyleFilter(filter: StyleFilter) {
    activeStyleFilter = filter;
    if (collapsed) {
      collapsed = false;
    }
  }

  function toggleCardCollapsed(id: string) {
    cardCollapseOverrides = {
      ...cardCollapseOverrides,
      [id]: !(cardCollapseOverrides[id] ?? false),
    };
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
  {@const isCardCollapsed = canCollapse && (cardCollapseOverrides[item.id] ?? false)}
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
        <h3 class={`truncate text-sm font-semibold tracking-tight ${styleAccentText(item.style)}`}>
          {item.title}
        </h3>
        <span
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
                "min-h-9 shrink-0 gap-1.5",
                isSelected && "border-accent/70! hover:border-accent!",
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
              aria-controls={cardBodyId}
              aria-label={`${isCardCollapsed ? "Expand" : "Collapse"} ${item.title}`}
              onclick={() => toggleCardCollapsed(item.id)}
              class="min-h-9 shrink-0 gap-1 font-mono text-[11px]"
            >
              <span>{isCardCollapsed ? "Expand" : "Collapse"}</span>
              <span aria-hidden="true">{isCardCollapsed ? "▾" : "▴"}</span>
            </Button>
          {/if}
        </div>
      {/if}
    </div>
    {#if !isCardCollapsed}
      <div id={cardBodyId} class="px-4 py-3.5">
        <MarkdownSummary content={item.markdown} embedded={true} tableCaption={item.title} />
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
            <Button
              type="button"
              variant="plain"
              aria-pressed={effectiveStyleFilter === "all"}
              onclick={() => selectStyleFilter("all")}
              class={[
                "inline-flex min-h-9 items-center rounded-control border px-2.5 font-mono " +
                  "text-[11px] font-medium tabular-nums",
                effectiveStyleFilter === "all"
                  ? "border-accent/60 bg-surface-elevated text-fg-primary"
                  : "border-border-subtle bg-canvas/70 text-fg-secondary " +
                    "hover:border-border-default hover:text-fg-primary",
              ]}
            >
              All ({items.length})
            </Button>
            {#each availableStyles as style (style)}
              <Button
                type="button"
                variant="plain"
                aria-pressed={effectiveStyleFilter === style}
                onclick={() => selectStyleFilter(style)}
                class={[
                  "inline-flex min-h-9 items-center rounded-control border px-2.5 font-mono " +
                    "text-[11px] font-medium tabular-nums",
                  effectiveStyleFilter === style
                    ? "border-accent/60 bg-surface-elevated text-fg-primary"
                    : "border-border-subtle bg-canvas/70 text-fg-secondary " +
                      "hover:border-border-default hover:text-fg-primary",
                ]}
              >
                {STYLE_LABELS[style]} ({styleCounts[style]})
              </Button>
            {/each}
          </div>
        {/if}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          aria-expanded={!collapsed}
          aria-controls="run-summary-body"
          onclick={() => {
            collapsed = !collapsed;
          }}
          class="min-h-9 gap-1.5 font-mono text-[11px]"
        >
          <span>{collapsed ? "Expand" : "Collapse"}</span>
          <span aria-hidden="true">{collapsed ? "▾" : "▴"}</span>
        </Button>
      </div>
    </div>

    {#if !collapsed}
      <div id="run-summary-body" class="max-h-[32rem] space-y-4 overflow-y-auto p-5">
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
    {/if}
  </SurfaceCard>
{/if}
