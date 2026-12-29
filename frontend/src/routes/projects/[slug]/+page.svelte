<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import DataTable from "$lib/components/ui/DataTable.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import type { DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import { runStateLabel, runTriggerLabel } from "$lib/labels";
  import { heldRunCountLabel, shortSha, stateTone } from "$lib/runs";
  import { ciScheduleReadinessLabel, ciScheduleReadinessTone } from "$lib/schedule";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const slug = $derived(data.project.slug);
  const unackedCount = $derived(data.unacknowledgedCrashCount);
  const fuzzTargetCount = $derived(data.fuzzTargetCount);
  const ciSchedules = $derived(data.ciSchedules);
  const ciSchedulesProblem = $derived(data.ciSchedulesProblem);

  const runColumns: DataTableColumns = [
    { label: "Run" },
    { label: "State" },
    { label: "Ref" },
    { label: "Commit" },
    { label: "Trigger" },
    { label: "Created", align: "right" },
  ];

  const ciScheduleColumns: DataTableColumns = [
    { label: "Name" },
    { label: "Cron" },
    { label: "Branch" },
    { label: "Time zone" },
    { label: "Next run" },
    { label: "Last fired" },
    { label: "Readiness", align: "right" },
  ];
</script>

<div class="space-y-6">
  {#if unackedCount > 0}
    <AlertBanner tone="error">
      <span>
        {unackedCount === 1
          ? "1 unacknowledged fuzz crash needs triage."
          : `${unackedCount} unacknowledged fuzz crashes need triage.`}
      </span>
      <a
        href={`/projects/${slug}/fuzzing`}
        class="ml-2 font-mono font-semibold underline underline-offset-2"
      >
        Open Fuzzing tab
      </a>
    </AlertBanner>
  {/if}

  {#if data.heldRunsProblem}
    <AlertBanner tone="warning">Could not count held runs: {data.heldRunsProblem}</AlertBanner>
  {:else if data.heldRuns && data.heldRuns.count > 0}
    {@const heldCount = heldRunCountLabel(data.heldRuns)}
    <AlertBanner tone="warning">
      <span>
        {heldCount === "1"
          ? "1 held bot PR run is waiting for manual release."
          : `${heldCount} held bot PR runs are waiting for manual release.`}
      </span>
      <a
        href={`/runs?project=${encodeURIComponent(slug)}&state=held`}
        class="ml-2 font-mono font-semibold underline underline-offset-2"
      >
        Review held runs
      </a>
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="fuzzing-overview-heading" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2
          id="fuzzing-overview-heading"
          class="text-lg font-semibold tracking-tight text-fg-primary"
        >
          Fuzzing
        </h2>
        <p class="mt-1 text-sm text-fg-secondary">
          {#if fuzzTargetCount === 0}
            No fuzz targets synced yet.
          {:else}
            {fuzzTargetCount} fuzz {fuzzTargetCount === 1 ? "target" : "targets"} configured ·
            {unackedCount} unacknowledged
            {unackedCount === 1 ? "crash" : "crashes"}.
          {/if}
        </p>
      </div>
      <Button href={`/projects/${slug}/fuzzing`} variant="warning" size="sm" class="min-h-9">
        Open Fuzzing tab
      </Button>
    </div>
  </SurfaceCard>

  <SurfaceCard as="section" ariaLabelledby="scheduled-ci-heading" class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 id="scheduled-ci-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
          Scheduled CI
        </h2>
        <p class="mt-1 text-sm text-fg-secondary">
          {#if ciSchedulesProblem}
            Declarative CI schedules synced read-only from
            <code class="font-mono text-fg-primary">garimpo.toml</code>.
          {:else if ciSchedules.length === 0}
            No declarative CI schedules synced from
            <code class="font-mono text-fg-primary">garimpo.toml</code>.
          {:else}
            {ciSchedules.length} declarative CI
            {ciSchedules.length === 1 ? "schedule" : "schedules"} synced read-only from
            <code class="font-mono text-fg-primary">garimpo.toml</code>.
          {/if}
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <a
          href={`/runs?project=${encodeURIComponent(slug)}&trigger=schedule`}
          class="inline-flex min-h-9 items-center rounded-control border border-border-control
                 bg-surface-subtle px-3 text-xs font-medium text-fg-primary transition-colors
                 hover:border-fg-secondary hover:bg-surface-elevated"
        >
          Scheduled runs
        </a>
        <a
          href={`/schedule?project=${encodeURIComponent(slug)}&book=0`}
          class="inline-flex min-h-9 items-center rounded-control border
                 border-border-control bg-surface-subtle px-3.5 text-xs font-semibold
                 text-fg-primary transition-colors hover:border-fg-secondary
                 hover:bg-surface-elevated"
        >
          View schedule
        </a>
      </div>
    </div>

    {#if ciSchedulesProblem}
      <AlertBanner tone="error">Could not load CI schedules: {ciSchedulesProblem}</AlertBanner>
    {:else if ciSchedules.length === 0}
      <p class="text-sm text-fg-secondary">
        Add <code class="font-mono text-fg-primary">[[triggers.schedules]]</code> entries to
        <code class="font-mono text-fg-primary">garimpo.toml</code> to run CI on a cron schedule.
      </p>
    {:else}
      <DataTable
        caption={`Declarative CI schedules for ${slug}`}
        columns={ciScheduleColumns}
        density="compact"
      >
        {#each ciSchedules as schedule (schedule.publicId)}
          <tr class="hover:bg-surface-subtle">
            <td class="px-4 py-2.5 text-sm font-medium text-fg-primary">
              {schedule.name ?? "—"}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs tabular-nums text-fg-primary">
              {schedule.cronExpression}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
              {schedule.branch}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
              {schedule.timeZone}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs tabular-nums text-fg-primary">
              <Timestamp iso={schedule.nextRunAt} />
            </td>
            <td class="px-4 py-2.5 font-mono text-xs tabular-nums text-fg-muted">
              {#if schedule.lastRun}
                <a
                  href={`/runs/${schedule.lastRun.runId}`}
                  class="text-fg-primary underline underline-offset-4 hover:decoration-2"
                >
                  <Timestamp iso={schedule.lastRun.scheduledAt} />
                </a>
              {:else if schedule.lastFiredAt}
                <Timestamp iso={schedule.lastFiredAt} />
              {:else}
                Never
              {/if}
            </td>
            <td class="px-4 py-2.5 text-right">
              <StatusBadge
                tone={ciScheduleReadinessTone(schedule.readiness)}
                label={ciScheduleReadinessLabel(schedule.readiness)}
                size="sm"
                live={false}
              />
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </SurfaceCard>

  {#if data.badge}
    <SurfaceCard as="section" ariaLabelledby="status-badge-heading" class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2
            id="status-badge-heading"
            class="text-lg font-semibold tracking-tight text-fg-primary"
          >
            Status badge
          </h2>
          <p class="mt-1 text-sm text-fg-secondary">
            Live build status for <span class="font-mono">{data.project.defaultBranch}</span
            >.{#if data.project.visibility === "private"}
              Includes a scoped token for this private project.
            {/if}
          </p>
        </div>
        <img
          src={data.badge.src}
          alt={`Build status badge for ${slug}`}
          class="h-5 w-auto rounded-xs"
        />
      </div>

      <div class="space-y-2">
        <div class="flex items-center justify-between gap-2">
          <span class="font-mono text-xs text-fg-secondary">Markdown snippet</span>
          <CopyButton
            value={data.badge.markdown}
            label="Copy Markdown"
            statusMessage="Copied badge Markdown snippet"
            variant="secondary"
            size="sm"
            class="font-mono"
          />
        </div>
        <pre
          class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3.5 py-3
               font-mono text-xs text-fg-primary"><code>{data.badge.markdown}</code></pre>
      </div>
    </SurfaceCard>
  {/if}

  <section aria-labelledby="recent-runs-heading" class="space-y-3">
    <h2 id="recent-runs-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
      Recent runs
    </h2>
    {#if data.runsProblem}
      <AlertBanner tone="error">Could not load recent runs: {data.runsProblem}</AlertBanner>
    {:else if data.recentRuns.length === 0}
      <p class="text-sm text-fg-secondary">No runs recorded for {slug} yet.</p>
    {:else}
      <DataTable caption={`Recent runs for ${slug}`} columns={runColumns} density="compact">
        {#each data.recentRuns as run (run.id)}
          <tr class="hover:bg-surface-subtle">
            <td class="px-4 py-2.5 font-mono text-xs">
              <a
                href={`/runs/${run.id}`}
                class="font-semibold text-fg-primary underline underline-offset-2
                       hover:decoration-2"
              >
                #{run.id}
              </a>
            </td>
            <td class="px-4 py-2.5">
              <StatusBadge
                tone={stateTone(run.state)}
                label={runStateLabel(run.state)}
                size="sm"
                live={false}
              />
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
              {run.refName.replace(/^refs\/heads\//, "")}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
              {shortSha(run.headSha)}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-muted">
              {runTriggerLabel(run.trigger)} · {run.actor}
            </td>
            <td class="px-4 py-2.5 text-right font-mono text-xs text-fg-muted">
              <Timestamp iso={run.createdAt} />
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>
</div>
