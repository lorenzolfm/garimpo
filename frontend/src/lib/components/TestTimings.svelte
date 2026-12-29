<script lang="ts">
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import DiagnosticSection from "$lib/components/ui/DiagnosticSection.svelte";
  import {
    formatDurationDeltaMs,
    formatDurationMs,
    MISSING_DURATION_LABEL,
    MISSING_DURATION_SYMBOL,
  } from "$lib/diagnostic-duration";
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

  function suiteLabel(index: number, total: number): string {
    return total > 1 ? `Slowest tests (Suite ${index + 1} of ${total})` : "Slowest tests";
  }

  function suiteMeta(suite: NextestSuite): string {
    const prefix = suite.totalMs === undefined ? "At least " : "";
    const unit = suite.testCount === 1 ? "test" : "tests";
    const totalDuration = formatDurationMs(suite.totalMs);
    return totalDuration !== null
      ? `${prefix}${suite.testCount} ${unit} in ${totalDuration}`
      : `${prefix}${suite.testCount} ${unit}`;
  }
</script>

{#each suites as suite, index}
  {@const heading = suiteLabel(index, suites.length)}
  {@const aloneDuration = formatDurationMs(suite.last?.aloneMs)}
  <DiagnosticSection title={heading} meta={suiteMeta(suite)}>
    {#if suite.last}
      <p class="text-fg-secondary">
        {#if aloneDuration !== null}
          <code class="break-all">{suite.last.name}</code> ran alone for about
          <strong class="font-mono tabular-nums">{aloneDuration}</strong> at the end.
        {:else}
          <code class="break-all">{suite.last.name}</code> finished last. Time alone is unavailable.
        {/if}
      </p>
    {/if}
    <DataTable
      variant="embedded"
      density="compact"
      caption={heading}
      {columns}
      class="rounded-control border border-border-subtle"
    >
      {#each suite.slowest as test}
        {@const duration = formatDurationMs(test.ms)}
        {@const delta =
          test.mainMs !== undefined ? formatDurationDeltaMs(test.ms - test.mainMs) : null}
        <tr class="transition-colors hover:bg-surface-subtle">
          <td class="px-4 py-2 font-mono text-xs break-all text-fg-primary">{test.name}</td>
          <td
            class="px-4 py-2 text-right font-mono text-xs whitespace-nowrap text-fg-primary
                   tabular-nums"
          >
            {#if duration !== null}
              {duration}
            {:else}
              <span aria-label={MISSING_DURATION_LABEL}>{MISSING_DURATION_SYMBOL}</span>
            {/if}
          </td>
          <td
            class={[
              "px-4 py-2 text-right font-mono text-xs whitespace-nowrap tabular-nums",
              test.mainMs !== undefined && test.ms > test.mainMs
                ? "text-status-warning-text"
                : "text-fg-secondary",
            ]}
          >
            {#if delta !== null}
              {delta}
            {:else}
              <span aria-label="No main baseline">{MISSING_DURATION_SYMBOL}</span>
            {/if}
          </td>
        </tr>
      {/each}
    </DataTable>
  </DiagnosticSection>
{/each}
