<script lang="ts">
  import type { NextestSuite } from "$lib/proto/garimpo/v1/control";

  let { suites }: { suites: NextestSuite[] } = $props();

  function seconds(ms: number): string {
    return `${ms / 1000}s`;
  }
</script>

{#each suites as suite}
  <section class="space-y-3 border-b border-zinc-800 px-4 py-3 text-sm">
    <div class="flex flex-wrap items-baseline gap-x-3">
      <h3 class="font-semibold">Slowest tests</h3>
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
    <table class="w-full text-left text-xs">
      <thead class="text-fg-muted">
        <tr>
          <th scope="col" class="py-1">Test</th>
          <th scope="col" class="px-2 text-right">Duration</th>
          <th scope="col" class="text-right" title="Median of up to three earlier main runs">
            Change from main median
          </th>
        </tr>
      </thead>
      <tbody>
        {#each suite.slowest as test}
          <tr class="border-t border-zinc-800">
            <td class="break-all py-1 font-mono">{test.name}</td>
            <td class="px-2 text-right font-mono">{seconds(test.ms)}</td>
            <td
              class="text-right font-mono"
              class:text-amber-300={test.mainMs !== undefined && test.ms > test.mainMs}
            >
              {#if test.mainMs !== undefined}
                {test.ms > test.mainMs ? "+" : ""}{seconds(test.ms - test.mainMs)}
              {:else}
                <span aria-label="No main baseline">—</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </section>
{/each}
