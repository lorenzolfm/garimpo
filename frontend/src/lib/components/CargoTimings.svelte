<script lang="ts">
  import { hasCacheMiss, perPackageMisses, type CargoTiming } from "$lib/cargo-log";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";

  let { timings }: { timings: CargoTiming[] } = $props();
  const rebuilds = $derived(timings.filter(hasCacheMiss));
  const count = $derived(rebuilds.reduce((sum, timing) => sum + timing.external, 0));
  const seconds = $derived(rebuilds.reduce((sum, timing) => sum + timing.seconds, 0));
  const packages = $derived(perPackageMisses(timings));

  function externalWork(count: number) {
    return count === 1
      ? "1 external crate build or check"
      : `${count} external crate builds or checks`;
  }

  function duration(seconds: number) {
    return `${Number(seconds.toFixed(2))}s`;
  }
</script>

<section class="space-y-2 border-b border-border-subtle px-4 py-3 text-sm">
  {#if count}
    <AlertBanner tone="warning" title="Possible dependency cache miss">
      <p>
        After restoring cached dependencies, Cargo ran {externalWork(count)}. The affected commands
        took {duration(seconds)} in total.
      </p>
      {#each packages as group}
        <p class="mt-2">
          <code class="block break-all text-xs">
            {#if group.derivation}{group.derivation}&gt;{/if}
            {group.command}
          </code>
          {externalWork(group.external)} · {duration(group.seconds)} across all
          {group.commands} per-crate commands
        </p>
      {/each}
    </AlertBanner>
  {/if}
  <details>
    <summary class="cursor-pointer font-semibold">Cargo commands ({timings.length})</summary>
    <table class="mt-2 w-full text-left text-xs">
      <thead class="text-fg-muted">
        <tr>
          <th scope="col" class="py-1">Command</th>
          <th scope="col" class="px-2 text-right">External builds or checks</th>
          <th scope="col" class="text-right">Duration</th>
        </tr>
      </thead>
      <tbody>
        {#each timings as timing}
          <tr class="border-t border-border-subtle">
            <td class="break-all py-1 font-mono">
              {#if timing.derivation}
                <span class="text-fg-muted">{timing.derivation}&gt;</span>
              {/if}
              {timing.command}
            </td>
            <td
              class="px-2 text-right font-mono"
              class:text-status-warning-text={hasCacheMiss(timing)}
            >
              {timing.external}
            </td>
            <td class="text-right font-mono">{timing.seconds}s</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </details>
</section>
