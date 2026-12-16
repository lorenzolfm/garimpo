<script lang="ts">
  import type { CargoTiming } from "$lib/cargo-log";

  let { timings }: { timings: CargoTiming[] } = $props();
  const rebuilds = $derived(timings.filter((timing) => timing.rebuilt));
  const count = $derived(rebuilds.reduce((sum, timing) => sum + timing.external, 0));
  const seconds = $derived(rebuilds.reduce((sum, timing) => sum + timing.seconds, 0));
</script>

<section class="space-y-2 border-b border-zinc-800 px-4 py-3 text-sm">
  {#if count}
    <p class="text-amber-300">
      Possible dependency cache miss. Cargo built or checked {count} external {count === 1
        ? "crate"
        : "crates"} after restoring cached dependencies. The affected commands took {Number(
        seconds.toFixed(2),
      )}s in total.
    </p>
  {/if}
  <details>
    <summary class="cursor-pointer font-semibold">Cargo commands ({timings.length})</summary>
    <table class="mt-2 w-full text-left text-xs">
      <thead class="text-fg-muted">
        <tr>
          <th scope="col" class="py-1">Command</th>
          <th scope="col" class="px-2 text-right">External crates</th>
          <th scope="col" class="text-right">Duration</th>
        </tr>
      </thead>
      <tbody>
        {#each timings as timing}
          <tr class="border-t border-zinc-800">
            <td class="break-all py-1 font-mono">
              {#if timing.derivation}
                <span class="text-fg-muted">{timing.derivation}&gt;</span>
              {/if}
              {timing.command}
            </td>
            <td class="px-2 text-right font-mono" class:text-amber-300={timing.rebuilt}>
              {timing.external}
            </td>
            <td class="text-right font-mono">{timing.seconds}s</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </details>
</section>
