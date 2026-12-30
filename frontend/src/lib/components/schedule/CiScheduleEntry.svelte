<script lang="ts">
  import { assertNever } from "$lib/invariant";
  import {
    ciCalendarFrequentStatus,
    ciCalendarRunStatus,
    formatDateTimeInZone,
    formatMinuteOfDay,
    isDifferentTimeZone,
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

  const status = $derived(
    entry.kind === "run"
      ? ciCalendarRunStatus(entry.outcome, entry.readiness)
      : ciCalendarFrequentStatus(entry.counts, entry.readiness),
  );
  const href = $derived.by((): string | null => {
    if (entry.kind === "frequent") {
      return `/runs?project=${encodeURIComponent(entry.projectSlug)}&trigger=schedule`;
    }
    return entry.outcome.kind === "started" ? `/runs/${entry.outcome.runId}` : null;
  });
  const time = $derived(entry.kind === "run" ? formatMinuteOfDay(entry.minuteOfDay) : null);
  const cron = $derived(entry.label === entry.cronExpression ? null : entry.cronExpression);
  const scheduleTime = $derived(
    entry.kind === "run" &&
      isDifferentTimeZone(entry.timeZone, browserTimeZone) &&
      isValidIanaTimeZone(entry.timeZone)
      ? `${formatDateTimeInZone(entry.scheduledAt, entry.timeZone)} ${entry.timeZone}`
      : null,
  );
  const accessibleLabel = $derived.by(() => {
    switch (entry.kind) {
      case "run": {
        const heading = [entry.label, entry.projectSlug, time].filter(Boolean).join(", ");
        const details = [status.label, cron, scheduleTime].filter(Boolean).join(", ");
        return `CI schedule ${heading} on ${dayLabel}: ${details}`;
      }
      case "frequent": {
        const heading = [entry.label, entry.projectSlug, cron].filter(Boolean).join(", ");
        return `CI schedule ${heading} on ${dayLabel}: ${status.label}`;
      }
      default:
        return assertNever(entry);
    }
  });
  const hoverText = $derived(
    [entry.label, entry.projectSlug, cron, scheduleTime, status.label]
      .filter((part) => part !== null)
      .join(" · "),
  );
  const boxClass = $derived([
    "block rounded-md border border-dashed border-border-control text-fg-primary",
    compact ? "min-h-11 px-2 py-1.5" : "min-h-11 px-3 py-2",
    href !== null && "transition-colors hover:border-fg-primary hover:bg-surface-elevated",
  ]);
</script>

{#snippet content()}
  <span class="flex min-w-0 items-baseline gap-1.5">
    {#if time !== null}
      <span class="shrink-0 font-mono text-xs font-semibold">
        {time}
      </span>
    {:else}
      <span aria-hidden="true" class="shrink-0 font-mono text-xs text-fg-muted">↻</span>
    {/if}
    <span class={["truncate font-medium", compact ? "text-xs" : "text-sm"]}>
      {entry.label}
    </span>
  </span>
  <span
    class="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-1.5 font-mono text-xs text-fg-secondary"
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
  {#if cron !== null || scheduleTime !== null}
    {#if compact}
      <span class="mt-0.5 block min-w-0 truncate font-mono text-xs text-fg-secondary">
        {[cron, scheduleTime].filter((part) => part !== null).join(" · ")}
      </span>
    {:else}
      <span
        class="mt-1 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-xs
               text-fg-secondary"
      >
        {#if cron !== null}
          <span>{cron}</span>
        {/if}
        {#if scheduleTime !== null}
          <span>{scheduleTime}</span>
        {/if}
      </span>
    {/if}
  {/if}
{/snippet}

{#if href !== null}
  <a {href} title={hoverText} aria-label={accessibleLabel} class={boxClass}>
    {@render content()}
  </a>
{:else}
  <div role="group" aria-label={accessibleLabel} title={hoverText} class={boxClass}>
    {@render content()}
  </div>
{/if}
