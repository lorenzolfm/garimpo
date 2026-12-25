<script lang="ts">
  import {
    ciCalendarRunStatus,
    ciFrequentRunsSummary,
    formatDateTimeInZone,
    formatMinuteOfDay,
    isValidIanaTimeZone,
    type CiCalendarEntry,
    type CiCalendarStatus,
  } from "$lib/schedule";

  interface Props {
    entry: CiCalendarEntry;
    dayLabel: string;
    browserTimeZone: string;
    compact?: boolean;
  }

  let { entry, dayLabel, browserTimeZone, compact = false }: Props = $props();

  const DOT_CLASSES: Record<CiCalendarStatus["tone"], string> = {
    ok: "bg-status-ok-dot",
    error: "bg-status-error-dot",
    warning: "bg-status-warning-dot",
    info: "bg-status-info-dot",
    neutral: "bg-status-neutral-dot",
    missed: "bg-status-missed-dot",
  };

  const status = $derived.by((): CiCalendarStatus => {
    if (entry.kind === "run") {
      return ciCalendarRunStatus(entry.outcome, entry.readiness);
    }
    const { missed, skipped } = entry.counts;
    const tone = missed > 0 ? "missed" : skipped > 0 ? "warning" : "neutral";
    return { label: ciFrequentRunsSummary(entry.counts), tone };
  });
  const href = $derived.by((): string | null => {
    if (entry.kind === "frequent") {
      return `/runs?project=${encodeURIComponent(entry.projectSlug)}&trigger=schedule`;
    }
    return entry.outcome.kind === "started" ? `/runs/${entry.outcome.runId}` : null;
  });
  const time = $derived(entry.kind === "run" ? formatMinuteOfDay(entry.minuteOfDay) : null);
  const cron = $derived(entry.label === entry.cronExpression ? null : entry.cronExpression);
  const accessibleLabel = $derived(
    `CI schedule ${[entry.label, entry.projectSlug, time ?? cron].filter(Boolean).join(", ")} ` +
      `on ${dayLabel}: ${status.label}`,
  );
  const scheduleTime = $derived(
    entry.kind === "run" &&
      entry.timeZone !== browserTimeZone &&
      isValidIanaTimeZone(entry.timeZone)
      ? `${formatDateTimeInZone(entry.scheduledAt, entry.timeZone)} ${entry.timeZone}`
      : null,
  );
  const hoverText = $derived(
    [entry.label, entry.projectSlug, cron, scheduleTime, status.label]
      .filter((part) => part !== null)
      .join(" · "),
  );
  const boxClass = $derived([
    "block rounded-md border border-dashed border-border-strong text-fg-primary",
    compact ? "px-1.5 py-1" : "min-h-11 px-3 py-2",
    href !== null && "transition-colors hover:border-accent/60 hover:bg-accent/8",
  ]);
</script>

{#snippet content()}
  <span class="flex min-w-0 items-baseline gap-1.5">
    {#if time !== null}
      <span class={["shrink-0 font-mono font-semibold", compact ? "text-[11px]" : "text-xs"]}>
        {time}
      </span>
    {:else}
      <span aria-hidden="true" class="shrink-0 font-mono text-[11px] text-fg-muted">↻</span>
    {/if}
    <span class={["truncate font-medium", compact ? "text-[11px]" : "text-sm"]}>
      {entry.label}
    </span>
  </span>
  <span
    class={[
      "mt-0.5 flex min-w-0 flex-wrap items-center gap-x-1.5 font-mono text-fg-secondary",
      compact ? "text-[10px]" : "text-xs",
    ]}
  >
    <span class="max-w-full truncate">{entry.projectSlug}</span>
    <span class="min-w-0">
      <span
        aria-hidden="true"
        class={[
          "mr-0.5 inline-block h-1.5 w-1.5 rounded-full align-middle",
          DOT_CLASSES[status.tone],
        ]}
      ></span>
      <span>{status.label}</span>
    </span>
  </span>
{/snippet}

{#if href !== null}
  <a {href} title={hoverText} aria-label={accessibleLabel} class={boxClass}>
    {@render content()}
  </a>
{:else}
  <div title={hoverText} class={boxClass}>
    {@render content()}
  </div>
{/if}
