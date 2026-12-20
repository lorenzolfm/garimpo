<script lang="ts">
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
  import { Button } from "$lib/components/ui";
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
  {@const isSelected = item.job !== null && item.job.id === selectedJobId}
  <article
    class={`overflow-hidden rounded-md border transition-colors ${styleShellClasses(item.style)}`}
    data-annotation-style={item.style}
    data-annotation-context={item.context}
  >
    <div
      class={`flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2.5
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
        <h3 class={`truncate text-xs font-semibold tracking-tight ${styleAccentText(item.style)}`}>
          {item.title}
        </h3>
        {#if item.job !== null}
          <Button
            type="button"
            variant="plain"
            size="sm"
            onclick={() => onSelectJob(item.job!)}
            aria-label={`Select job ${item.jobName}`}
            class={`max-w-44 truncate border px-1.5 py-0.5 font-mono text-[11px]
                    ${
                      isSelected
                        ? "border-accent/60 bg-accent/15 text-fg-primary"
                        : "border-border-subtle bg-canvas/70 text-fg-secondary " +
                          "hover:border-accent/50 hover:text-fg-primary"
                    }`}
          >
            {item.jobName}
          </Button>
        {:else}
          <span
            class="inline-flex max-w-44 items-center truncate rounded border border-border-subtle
                   bg-canvas/70 px-1.5 py-0.5 font-mono text-[11px] text-fg-muted"
          >
            {item.jobName}
          </span>
        {/if}
      </div>
      {#if item.job !== null}
        <Button
          type="button"
          variant="plain"
          size="sm"
          onclick={() => onSelectJob(item.job!)}
          aria-label={`Jump to job ${item.jobName}`}
          class="shrink-0 gap-1 px-2 py-1 font-mono text-[11px] font-medium text-fg-secondary
                 hover:bg-surface-elevated hover:text-fg-primary"
        >
          <span>Jump to job</span>
          <span aria-hidden="true">→</span>
        </Button>
      {/if}
    </div>
    <div class="px-3.5 py-3">
      <MarkdownSummary content={item.markdown} embedded={true} />
    </div>
  </article>
{/snippet}

{#if partitioned.total > 0}
  <section
    aria-label="Run Summary"
    class="overflow-hidden rounded-lg border border-border-subtle bg-surface"
  >
    <div
      class="flex flex-wrap items-center justify-between gap-2 border-b border-border-subtle
             bg-surface-header px-4 py-3"
    >
      <div class="flex items-center gap-2.5">
        <span
          aria-hidden="true"
          class="inline-flex h-5 w-5 items-center justify-center rounded border border-accent/30
                 bg-accent/10 font-mono text-[11px] font-semibold text-accent"
        >
          ≡
        </span>
        <h2 class="text-sm font-semibold tracking-tight text-fg-primary">Run Summary</h2>
        <span
          class="rounded-full border border-border-subtle bg-canvas/70 px-2 py-0.5 font-mono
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
        class="gap-1.5 font-mono text-[11px]"
      >
        <span>{collapsed ? "Expand" : "Collapse"}</span>
        <span aria-hidden="true">{collapsed ? "▾" : "▴"}</span>
      </Button>
    </div>

    {#if !collapsed}
      <div id="run-summary-body" class="space-y-4 p-4">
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
  </section>
{/if}
