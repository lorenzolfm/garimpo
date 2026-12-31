<script lang="ts">
  import {
    addCrateNames,
    MAX_CRATES_PER_COMMAND,
    externalWork,
    filterCargoTimings,
    hasCacheMiss,
    perPackageMisses,
    sortCargoTimings,
    type CargoTiming,
    type CargoTimingSort,
  } from "$lib/cargo-log";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import DiagnosticSection from "$lib/components/ui/DiagnosticSection.svelte";
  import SegmentedToggle, {
    type SegmentedToggleOption,
  } from "$lib/components/ui/SegmentedToggle.svelte";
  import StatusBadge, { type StatusTone } from "$lib/components/ui/StatusBadge.svelte";
  import {
    formatDurationSeconds,
    MISSING_DURATION_LABEL,
    MISSING_DURATION_SYMBOL,
  } from "$lib/diagnostic-duration";
  import { assertInvariant } from "$lib/invariant";

  const MAX_VISIBLE_CRATES = 6;
  const MAX_SUMMARY_CRATES = 8;

  const sortOptions: readonly SegmentedToggleOption<CargoTimingSort>[] = [
    { value: "rebuilds", label: "Rebuilds" },
    { value: "slowest", label: "Slowest" },
    { value: "original", label: "Original" },
  ];

  let { timings }: { timings: CargoTiming[] } = $props();
  let detailsOpenOverride = $state<boolean | null>(null);
  let cacheMissesOnly = $state(false);
  let sortOverride = $state<CargoTimingSort | null>(null);

  const rebuilds = $derived(timings.filter(hasCacheMiss));
  const hasCacheMisses = $derived(rebuilds.length > 0);
  const count = $derived(rebuilds.reduce((sum, timing) => sum + timing.external, 0));
  const isOpen = $derived(detailsOpenOverride ?? hasCacheMisses);
  const effectiveCacheMissesOnly = $derived(cacheMissesOnly && hasCacheMisses);
  const sortOrder = $derived<CargoTimingSort>(
    sortOverride ?? (hasCacheMisses ? "rebuilds" : "original"),
  );
  const visibleTimings = $derived(
    sortCargoTimings(filterCargoTimings(timings, effectiveCacheMissesOnly), sortOrder),
  );

  $effect(() => {
    if (!hasCacheMisses && cacheMissesOnly) {
      cacheMissesOnly = false;
    }
  });
  function sumTimingSeconds(items: readonly CargoTiming[]): number | null {
    if (items.length === 0) {
      return null;
    }
    let sum = 0;
    for (const timing of items) {
      if (timing.seconds === null) {
        return null;
      }
      assertInvariant(
        Number.isFinite(timing.seconds) && timing.seconds >= 0,
        `CargoTiming.seconds must be finite and non-negative, got ${timing.seconds}`,
      );
      sum += timing.seconds;
    }
    return sum;
  }

  const rebuildSeconds = $derived(sumTimingSeconds(rebuilds));
  const rebuildDuration = $derived(formatDurationSeconds(rebuildSeconds));
  const totalSeconds = $derived(sumTimingSeconds(timings));
  const totalDuration = $derived(formatDurationSeconds(totalSeconds));
  const sectionMeta = $derived(
    `${timings.length} ${timings.length === 1 ? "command" : "commands"}${
      totalDuration !== null ? ` · ${totalDuration}` : ""
    }`,
  );
  const disclosureLabel = $derived(
    `Cargo commands (${
      effectiveCacheMissesOnly ? `${visibleTimings.length} of ${timings.length}` : timings.length
    })`,
  );
  const disclosureMeta = $derived(totalDuration !== null ? `${totalDuration} total` : undefined);
  const packages = $derived(perPackageMisses(timings));
  const rebuiltCrates = $derived.by(() => {
    const names = new Set<string>();
    for (const timing of rebuilds) {
      addCrateNames(names, timing);
    }
    return [...names];
  });

  function handleDetailsToggle(nextOpen: boolean) {
    assertInvariant(typeof nextOpen === "boolean", "details toggle state must be a boolean");
    if (nextOpen !== isOpen) {
      detailsOpenOverride = nextOpen;
    }
  }

  const commandColumns: DataTableColumns = [
    { label: "Command" },
    { label: "Status" },
    { label: "External builds or checks", align: "right" },
    { label: "Duration", align: "right" },
  ];

  const statuses = {
    running: { label: "Running", tone: "info" },
    failed: { label: "Failed", tone: "error" },
    finished: { label: "Finished", tone: "ok" },
    incomplete: { label: "Incomplete", tone: "neutral" },
  } satisfies Record<CargoTiming["status"], { label: string; tone: StatusTone }>;

  function formatCrateList(crates: readonly string[], max: number): string {
    const visible = crates.slice(0, max);
    if (crates.length === MAX_CRATES_PER_COMMAND) return `${visible.join(", ")}…`;
    const extra = crates.length - visible.length;
    return extra > 0 ? `${visible.join(", ")} (+${extra} more)` : visible.join(", ");
  }
</script>

{#snippet cacheMissBadge()}
  <StatusBadge
    tone="warning"
    label={`${count} ${count === 1 ? "cache miss" : "cache misses"}`}
    size="sm"
    live={false}
  />
{/snippet}

{#snippet cacheMissAlert()}
  <AlertBanner tone="warning" title="Possible dependency cache miss">
    <p class="tabular-nums">
      After restoring cached dependencies, Cargo ran {externalWork(
        count,
      )}.{#if rebuildDuration !== null}
        {" "}The affected commands took {rebuildDuration} in total.{/if}
    </p>
    {#if rebuiltCrates.length > 0}
      <p class="mt-1 font-mono text-xs wrap-anywhere text-fg-secondary">
        Observed crates: {formatCrateList(rebuiltCrates, MAX_SUMMARY_CRATES)}
      </p>
    {/if}
    {#each packages as group}
      {@const groupDuration = formatDurationSeconds(group.seconds)}
      <p class="mt-2 tabular-nums">
        <code class="block break-all text-xs">
          {#if group.derivation}{group.derivation}&gt;{/if}
          {group.command}
        </code>
        {externalWork(group.external)} ·
        {#if groupDuration === null}
          {group.commands} per-crate commands
        {:else}
          {groupDuration} across all {group.commands} per-crate commands
        {/if}
      </p>
    {/each}
  </AlertBanner>
{/snippet}

{#snippet cargoCommandsTable()}
  <div
    class="flex flex-wrap items-center justify-between gap-2 border-b border-border-subtle
           px-3 py-2"
  >
    <CheckboxInput
      label="Cache misses only"
      bind:checked={
        () => effectiveCacheMissesOnly,
        (next) => {
          cacheMissesOnly = next && hasCacheMisses;
        }
      }
      disabled={!hasCacheMisses}
      class="w-fit py-1.5"
    />
    <SegmentedToggle
      label="Sort Cargo commands"
      hideLabel
      layout="wrap"
      options={sortOptions}
      value={sortOrder}
      onchange={(next) => {
        sortOverride = next;
      }}
    />
  </div>
  <DataTable
    variant="embedded"
    density="compact"
    caption="Cargo command timings"
    columns={commandColumns}
  >
    {#each visibleTimings as timing}
      {@const status = statuses[timing.status]}
      {@const crateSummary = formatCrateList(timing.crates, MAX_VISIBLE_CRATES)}
      {@const missed = hasCacheMiss(timing)}
      {@const formattedDuration = formatDurationSeconds(timing.seconds)}
      <tr class="transition-colors hover:bg-surface-subtle">
        <td class="px-4 py-2 font-mono text-xs text-fg-primary">
          <div class="break-all">
            {#if timing.derivation}
              <span class="text-fg-muted">{timing.derivation}&gt;</span>
            {/if}
            {timing.command}
          </div>
          {#if crateSummary}
            <div
              class={[
                "mt-0.5 text-[11px] wrap-anywhere",
                missed ? "text-status-warning-text" : "text-fg-muted",
              ]}
            >
              {crateSummary}
            </div>
          {/if}
        </td>
        <td class="px-4 py-2 whitespace-nowrap">
          <StatusBadge tone={status.tone} label={status.label} size="sm" live={false} />
        </td>
        <td
          class={[
            "px-4 py-2 text-right font-mono text-xs whitespace-nowrap tabular-nums",
            missed ? "text-status-warning-text" : "text-fg-secondary",
          ]}
        >
          {timing.external}
        </td>
        <td
          class="px-4 py-2 text-right font-mono text-xs whitespace-nowrap text-fg-secondary
                 tabular-nums"
        >
          {#if formattedDuration !== null}
            {formattedDuration}
          {:else}
            <span aria-label={MISSING_DURATION_LABEL}>{MISSING_DURATION_SYMBOL}</span>
          {/if}
        </td>
      </tr>
    {/each}
  </DataTable>
{/snippet}

<DiagnosticSection
  title="Cargo Commands"
  meta={sectionMeta}
  badges={hasCacheMisses ? cacheMissBadge : undefined}
  alert={hasCacheMisses ? cacheMissAlert : undefined}
  disclosure={{
    label: disclosureLabel,
    meta: disclosureMeta,
    open: isOpen,
    onToggle: handleDetailsToggle,
    content: cargoCommandsTable,
  }}
/>
