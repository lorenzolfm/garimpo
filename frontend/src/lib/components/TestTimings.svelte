<script lang="ts">
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import type { NextestSuite } from "$lib/proto/garimpo/v1/control";

  let { suites }: { suites: NextestSuite[] } = $props();

  const columns: DataTableColumns = [
    { label: "Test" },
    { label: "Duration", align: "right" },
    {
      label: "Change from main median",
      align: "right",
      title: "Median of up to three earlier main runs",
    },
  ];

  function seconds(ms: number): string {
    return `${ms / 1000}s`;
  }
</script>

{#each suites as suite}
  <section class="space-y-3 border-b border-border-subtle px-4 py-3 text-sm">
    <div class="flex flex-wrap items-baseline gap-x-3">
      <h3 class="font-semibold text-fg-primary">Slowest tests</h3>
      <span class="text-fg-secondary">
        {suite.totalMs === undefined ? "At least " : ""}{suite.testCount}
        {suite.testCount === 1 ? "test" : "tests"}
        {#if suite.totalMs !== undefined}in {seconds(suite.totalMs)}{/if}
      </span>
    </div>
    {#if suite.last}
      <p class="text-fg-secondary">
        {#if suite.last.aloneMs !== undefined}
          <code class="break-all">{suite.last.name}</code> ran alone for about
          <strong>{seconds(suite.last.aloneMs)}</strong> at the end.
        {:else}
          <code class="break-all">{suite.last.name}</code> finished last. Time alone is unavailable.
        {/if}
      </p>
    {/if}
    <DataTable
      variant="embedded"
      density="compact"
      caption="Slowest tests"
      {columns}
      class="rounded-control border border-border-subtle"
    >
      {#each suite.slowest as test}
        <tr class="transition-colors hover:bg-surface-subtle">
          <td class="px-4 py-2 font-mono text-xs break-all text-fg-primary">{test.name}</td>
          <td class="px-4 py-2 text-right font-mono text-xs whitespace-nowrap text-fg-primary">
            {seconds(test.ms)}
          </td>
          <td
            class={[
              "px-4 py-2 text-right font-mono text-xs whitespace-nowrap",
              test.mainMs !== undefined && test.ms > test.mainMs
                ? "text-status-warning-text"
                : "text-fg-secondary",
            ]}
          >
            {#if test.mainMs !== undefined}
              {test.ms > test.mainMs ? "+" : ""}{seconds(test.ms - test.mainMs)}
            {:else}
              <span aria-label="No main baseline">—</span>
            {/if}
          </td>
        </tr>
      {/each}
    </DataTable>
  </section>
{/each}
