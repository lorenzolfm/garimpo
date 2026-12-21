<script lang="ts">
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
  import { Button, SectionHeading, SurfaceCard } from "$lib/components/ui";
  import { partitionRunSummaryItems, type RunSummaryItem } from "$lib/run-summary";
  import type { AnnotationStyle, JobView } from "$lib/runs";

  interface Props {
    items: readonly RunSummaryItem[];
    selectedJobId: string | null;
    onSelectJob: (job: JobView) => void;
  }

  let { items, selectedJobId, onSelectJob }: Props = $props();

  let collapsed = $state(false);
  const partitioned = $derived(partitionRunSummaryItems(items));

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
  <article
    class={`overflow-hidden rounded-lg border transition-colors ${styleShellClasses(item.style)}`}
    data-annotation-style={item.style}
    data-annotation-context={item.context}
  >
    <div
      class={`flex flex-wrap items-center justify-between gap-2 border-b px-4 py-3
              ${styleHeaderBorder(item.style)}`}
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
            "inline-flex max-w-44 items-center truncate rounded border border-border-subtle " +
              "bg-canvas/70 px-2 py-0.5 font-mono text-[11px]",
            job !== null ? "text-fg-secondary" : "text-fg-muted",
          ]}
        >
          {item.jobName}
        </span>
      </div>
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
    </div>
    <div class="px-4 py-3.5">
      <MarkdownSummary content={item.markdown} embedded={true} />
    </div>
  </article>
{/snippet}

{#if partitioned.total > 0}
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
          {partitioned.total}
          {partitioned.total === 1 ? "annotation" : "annotations"}
        </span>
      </div>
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

    {#if !collapsed}
      <div id="run-summary-body" class="space-y-4 p-5">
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
