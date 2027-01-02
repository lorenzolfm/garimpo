<script lang="ts">
  import InlineCode from "$lib/components/InlineCode.svelte";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import SignalChart from "$lib/components/inbox/SignalChart.svelte";
  import { evidenceView, isInternal, type ItemChartView, type SourceView } from "$lib/inbox-item";
  import { formatPoint } from "$lib/solutions";

  interface Props {
    sources: SourceView[];
    chart: ItemChartView | null;
    now: number;
  }

  let { sources, chart, now }: Props = $props();

  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
  const facts = $derived(sources.map((source) => ({ source, ...evidenceView(source) })));
</script>

<div class="space-y-6">
  {#if chart}
    <div class="space-y-2">
      <h3 class="font-medium">{chart.label}</h3>
      {#if chart.points.length > 1}
        <SignalChart label={chart.label} points={chart.points} line={chart.line} />
      {:else}
        <p class="text-sm">
          {formatPoint(chart.points[0].value)}{chart.line ? `, ${chart.line.label}` : ""}. The chart
          needs a second sweep.
        </p>
      {/if}
    </div>
  {/if}
  <ul class="divide-y divide-border-subtle">
    {#each facts as { source, line, detail, detailLabel } (source.id)}
      <li
        id={`source-${source.id}`}
        tabindex="-1"
        class="grid scroll-mt-20 gap-x-4 gap-y-1 py-3 focus:bg-surface-elevated
               sm:grid-cols-[9rem_minmax(0,1fr)_auto]"
      >
        <span class="text-sm font-medium wrap-anywhere">{source.label}</span>
        <p class="min-w-0 text-sm wrap-anywhere"><InlineCode text={line} /></p>
        <span class="flex shrink-0 items-baseline gap-3 text-xs text-fg-secondary">
          {#if source.at}<RelativeTime iso={source.at} {now} />{/if}
          {#if source.url}
            {@const external = !isInternal(source.url)}
            <a
              class={[link, "inline-flex min-h-11 items-center sm:min-h-7"]}
              href={source.url}
              aria-label={external
                ? `Open the source: ${source.label} (opens in new tab)`
                : `Open the source: ${source.label}`}
              target={external ? "_blank" : undefined}
              rel={external ? "noopener noreferrer" : undefined}>Open</a
            >
          {/if}
        </span>
        {#if detail}
          <details class="min-w-0 text-xs text-fg-secondary sm:col-span-2 sm:col-start-2">
            <summary class="cursor-pointer py-3 hover:text-fg-primary sm:py-1"
              >{detailLabel}<span class="sr-only"> of {source.label}</span></summary
            >
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <pre
              tabindex="0"
              role="region"
              aria-label={`${detailLabel}: ${source.label}`}
              class="mt-1 max-h-80 overflow-auto rounded-control bg-canvas p-3 font-mono
                     whitespace-pre-wrap wrap-anywhere">{detail}</pre>
          </details>
        {/if}
      </li>
    {:else}
      <li class="py-3 text-sm text-fg-secondary">
        This item has no source that garimpo can show here.
      </li>
    {/each}
  </ul>
</div>
