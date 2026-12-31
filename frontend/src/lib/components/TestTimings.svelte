<script lang="ts">
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import DiagnosticSection from "$lib/components/ui/DiagnosticSection.svelte";
  import {
    formatDurationDeltaMs,
    formatDurationMs,
    MISSING_DURATION_LABEL,
    MISSING_DURATION_SYMBOL,
  } from "$lib/diagnostic-duration";
  import { assertInvariant } from "$lib/invariant";
  import type { NextestSuite } from "$lib/proto/garimpo/v1/control";

  type BaselineDelta =
    | { readonly kind: "no_baseline" }
    | { readonly kind: "unavailable" }
    | { readonly kind: "delta"; readonly text: string; readonly isSlowdown: boolean };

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
    assertInvariant(
      Number.isInteger(total) && total > 0,
      `suite total must be a positive integer, got ${total}`,
    );
    assertInvariant(
      Number.isInteger(index) && index >= 0 && index < total,
      `suite index ${index} out of range 0..${total}`,
    );
    return total > 1 ? `Slowest tests (Suite ${index + 1} of ${total})` : "Slowest tests";
  }

  function suiteMeta(suite: NextestSuite): string {
    assertInvariant(
      Number.isInteger(suite.testCount) && suite.testCount >= 0,
      `suite testCount must be a non-negative integer, got ${suite.testCount}`,
    );
    const prefix = suite.totalMs === undefined ? "At least " : "";
    const unit = suite.testCount === 1 ? "test" : "tests";
    const totalDuration = formatDurationMs(suite.totalMs);
    return totalDuration !== null
      ? `${prefix}${suite.testCount} ${unit} in ${totalDuration}`
      : `${prefix}${suite.testCount} ${unit}`;
  }

  function resolveBaselineDelta(ms: number, mainMs: number | undefined): BaselineDelta {
    if (mainMs === undefined) {
      return { kind: "no_baseline" };
    }
    if (!Number.isFinite(ms) || ms < 0 || !Number.isFinite(mainMs) || mainMs < 0) {
      return { kind: "unavailable" };
    }
    const text = formatDurationDeltaMs(ms - mainMs);
    assertInvariant(
      text !== null,
      `finite durations ms=${ms} and mainMs=${mainMs} must produce a delta`,
    );
    return { kind: "delta", text, isSlowdown: text.startsWith("+") };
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
        {@const delta = resolveBaselineDelta(test.ms, test.mainMs)}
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
              delta.kind === "delta" && delta.isSlowdown
                ? "text-status-warning-text"
                : "text-fg-secondary",
            ]}
          >
            {#if delta.kind === "delta"}
              {delta.text}
            {:else if delta.kind === "no_baseline"}
              <span aria-label="No main baseline">{MISSING_DURATION_SYMBOL}</span>
            {:else}
              <span aria-label={MISSING_DURATION_LABEL}>{MISSING_DURATION_SYMBOL}</span>
            {/if}
          </td>
        </tr>
      {/each}
    </DataTable>
  </DiagnosticSection>
{/each}
