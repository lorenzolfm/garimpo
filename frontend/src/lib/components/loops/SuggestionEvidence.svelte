<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import PageEvidence from "$lib/components/loops/PageEvidence.svelte";
  import SignalChart from "$lib/components/loops/SignalChart.svelte";
  import DataTable from "$lib/components/ui/DataTable.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import type { SuggestionDetailView } from "$lib/loops";

  let { detail }: { detail: SuggestionDetailView } = $props();

  const suggestion = $derived(detail.item.suggestion);
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
</script>

<div class="space-y-5">
  <div class="space-y-3">
    <SectionHeading id="measured" title="What garimpo checked" level="h3" />
    <p class="text-sm text-fg-secondary">
      {#if detail.design}
        garimpo opened the page itself and drew each design below in the same browser.
      {:else if detail.pages.length > 0}
        garimpo visited the pages itself, ran each query again and checked that each run is in this
        project. The words beside them are the agent's.
      {:else}
        garimpo ran each query again and checked that each run is in this project. The words beside
        them are the agent's.
      {/if}
    </p>
    <ul class="space-y-3">
      {#each detail.pages as page}
        <PageEvidence {page} {suggestion} projectSlug={detail.item.projectSlug} />
      {/each}
      {#each detail.runs as run}
        <li class="space-y-1 rounded-control border border-border-subtle p-4">
          <p class="wrap-anywhere">{run.note}</p>
          <p class="flex flex-wrap gap-x-3 text-xs text-fg-secondary">
            <a class={link} href={`/runs/${run.runId}`}>Run {run.runId}</a>
            <span>{run.state}</span>
            <span class="font-mono wrap-anywhere">{run.refName}</span>
            <span class="font-mono">{run.headSha.slice(0, 8)}</span>
            <RelativeTime iso={run.createdAt} />
          </p>
        </li>
      {/each}
      {#each detail.signals as signal}
        <li class="space-y-2 rounded-control border border-border-subtle p-4">
          <p class="wrap-anywhere">{signal.note}</p>
          <p class="text-xs text-fg-secondary wrap-anywhere">
            {signal.measure}
            {#if signal.series && signal.series !== "{}"}of <span class="font-mono"
                >{signal.series}</span
              >{/if}
            was {signal.observedValue} (the agent said {signal.citedValue}), from
            <RelativeTime iso={signal.windowStart} /> to <RelativeTime iso={signal.windowEnd} />
          </p>
          <SignalChart label={signal.note} points={signal.points} />
          <pre
            class="rounded-control bg-canvas p-3 font-mono text-xs whitespace-pre-wrap
                     wrap-anywhere">{signal.query}</pre>
        </li>
      {/each}
    </ul>
  </div>
  {#if detail.comparison.length > 0}
    <div class="space-y-3">
      <SectionHeading id="comparison" title="Compared with competitors" level="h3" />
      <p class="text-sm text-fg-secondary">
        The agent's reading of the screenshots above. garimpo didn't check it.
      </p>
      <DataTable
        caption="This product compared with its competitors"
        columns={[{ label: "Aspect" }, { label: "This product" }, { label: "Competitors" }]}
      >
        {#each detail.comparison as row}
          <tr class="align-top">
            <th scope="row" class="min-w-32 px-4 py-3 text-left font-medium wrap-anywhere">
              {row.aspect}
            </th>
            <td class="min-w-48 px-4 py-3 wrap-anywhere">{row.ours}</td>
            <td class="min-w-48 px-4 py-3 wrap-anywhere">{row.theirs}</td>
          </tr>
        {/each}
      </DataTable>
    </div>
  {/if}
</div>
