<script lang="ts">
  import {
    hasCacheMiss,
    perPackageMisses,
    type CargoTiming,
    type CargoTimingStatus,
  } from "$lib/cargo-log";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";

  const MAX_VISIBLE_CRATES = 6;
  const MAX_SUMMARY_CRATES = 8;

  let { timings }: { timings: CargoTiming[] } = $props();
  const rebuilds = $derived(timings.filter(hasCacheMiss));
  const count = $derived(rebuilds.reduce((sum, timing) => sum + timing.external, 0));
  const seconds = $derived(rebuilds.reduce((sum, timing) => sum + (timing.seconds ?? 0), 0));
  const hasMeasuredRebuildDuration = $derived(
    rebuilds.some((timing) => timing.seconds !== null && timing.seconds > 0),
  );
  const packages = $derived(perPackageMisses(timings));
  const rebuiltCrates = $derived.by(() => {
    const seen = new Set<string>();
    const names: string[] = [];
    for (const timing of rebuilds) {
      for (const crate of timing.crates ?? []) {
        if (!seen.has(crate)) {
          seen.add(crate);
          names.push(crate);
        }
      }
    }
    return names;
  });

  function externalWork(workCount: number) {
    return workCount === 1
      ? "1 external crate build or check"
      : `${workCount} external crate builds or checks`;
  }

  function duration(totalSeconds: number) {
    return `${Number(totalSeconds.toFixed(2))}s`;
  }

  function resolveStatus(timing: CargoTiming): CargoTimingStatus {
    return timing.status ?? "finished";
  }

  function statusLabel(status: CargoTimingStatus): string {
    switch (status) {
      case "running":
        return "Running";
      case "failed":
        return "Failed";
      default:
        return "Finished";
    }
  }

  function statusClass(status: CargoTimingStatus): string {
    switch (status) {
      case "running":
        return "text-status-info-text";
      case "failed":
        return "text-status-error-text";
      default:
        return "text-status-ok-text";
    }
  }

  function formatCrateList(crates: readonly string[] | undefined, max: number): string {
    if (!crates || crates.length === 0) {
      return "";
    }
    const visible = crates.slice(0, max);
    const extra = crates.length - visible.length;
    return extra > 0 ? `${visible.join(", ")} (+${extra} more)` : visible.join(", ");
  }
</script>

<section class="space-y-2 border-b border-border-subtle px-5 py-3 text-sm">
  {#if count}
    <AlertBanner tone="warning" title="Possible dependency cache miss">
      <p>
        After restoring cached dependencies, Cargo ran {externalWork(
          count,
        )}.{#if hasMeasuredRebuildDuration}
          {" "}The affected commands took {duration(seconds)} in total.{/if}
      </p>
      {#if rebuiltCrates.length > 0}
        <p class="mt-1 font-mono text-xs text-fg-secondary">
          Rebuilt crates: {formatCrateList(rebuiltCrates, MAX_SUMMARY_CRATES)}
        </p>
      {/if}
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
    <summary class="cursor-pointer font-semibold text-fg-primary">
      Cargo commands ({timings.length})
    </summary>
    <table class="mt-2 w-full text-left text-xs">
      <thead class="text-fg-muted">
        <tr>
          <th scope="col" class="py-1">Command</th>
          <th scope="col" class="px-2">Status</th>
          <th scope="col" class="px-2 text-right">External builds or checks</th>
          <th scope="col" class="text-right">Duration</th>
        </tr>
      </thead>
      <tbody>
        {#each timings as timing}
          {@const status = resolveStatus(timing)}
          {@const crateSummary = formatCrateList(timing.crates, MAX_VISIBLE_CRATES)}
          {@const missed = hasCacheMiss(timing)}
          <tr class="border-t border-border-subtle">
            <td class="py-1.5 font-mono text-fg-primary">
              <div class="break-all">
                {#if timing.derivation}
                  <span class="text-fg-muted">{timing.derivation}&gt;</span>
                {/if}
                {timing.command}
              </div>
              {#if crateSummary}
                <div
                  class={[
                    "mt-0.5 text-[11px]",
                    missed ? "text-status-warning-text" : "text-fg-muted",
                  ]}
                >
                  {crateSummary}
                </div>
              {/if}
            </td>
            <td class={["px-2 font-mono whitespace-nowrap", statusClass(status)]}>
              {statusLabel(status)}
            </td>
            <td
              class={[
                "px-2 text-right font-mono",
                missed ? "text-status-warning-text" : "text-fg-secondary",
              ]}
            >
              {timing.external}
            </td>
            <td class="text-right font-mono whitespace-nowrap text-fg-secondary">
              {timing.seconds !== null ? `${timing.seconds}s` : "—"}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </details>
</section>
