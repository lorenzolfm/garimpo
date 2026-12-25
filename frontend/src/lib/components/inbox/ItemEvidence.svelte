<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import SignalChart from "$lib/components/loops/SignalChart.svelte";
  import { activityText } from "$lib/inbox";
  import { isInternal, type ItemChartView, type SourceView } from "$lib/inbox-item";
  import { formatPoint } from "$lib/loops";

  interface Props {
    sources: SourceView[];
    chart: ItemChartView | null;
    now: number;
  }

  let { sources, chart, now }: Props = $props();

  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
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
    {#each sources as source (source.id)}
      <li
        id={`source-${source.id}`}
        tabindex="-1"
        class="flex scroll-mt-20 flex-col gap-1 py-3 focus:bg-accent/10 sm:flex-row sm:gap-4"
      >
        <span class="shrink-0 text-sm font-medium sm:w-36">{source.label}</span>
        <span class="min-w-0 flex-1 font-mono text-xs whitespace-pre-wrap wrap-anywhere"
          >{source.text}</span
        >
        <span class="flex shrink-0 gap-3 text-xs text-fg-secondary">
          {#if source.url}
            <a
              class={link}
              href={source.url}
              aria-label={`Open the source: ${source.label}`}
              rel={isInternal(source.url) ? undefined : "noopener noreferrer"}>Open</a
            >
          {/if}
          {#if source.at}<RelativeTime iso={source.at} {now} text={activityText} />{/if}
        </span>
      </li>
    {:else}
      <li class="py-3 text-sm text-fg-secondary">
        This item has no source that garimpo can show here.
      </li>
    {/each}
  </ul>
</div>
