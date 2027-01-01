<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import { afterNavigate } from "$app/navigation";
  import CreateInsightDrawer from "$lib/components/performance/CreateInsightDrawer.svelte";
  import TrendChart, { type ChartSeries } from "$lib/components/performance/TrendChart.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { failureCauseColor } from "$lib/failures";
  import { itemHref, kindHref } from "$lib/inbox";
  import { workerStatusTone } from "$lib/machines";
  import {
    buildAnnotations,
    formatDeltaPercent,
    formatMetricValue,
    formatPercent,
    formatScope,
    formatSeconds,
    insightStateLabel,
    insightStateTone,
    metricLabel,
    workerSeriesStyle,
    type CheckDurationView,
    type InsightEvaluationView,
    type InsightMetricName,
    type InsightView,
    type ProjectPerformanceView,
    type RunTimeSeriesView,
  } from "$lib/performance";

  type Props = {
    performance: ProjectPerformanceView;
    activeCheck: CheckDurationView | null;
    isPending?: boolean;
    onSelectCheck: (checkName: string) => void;
  };

  let { performance: perf, activeCheck, isPending = false, onSelectCheck }: Props = $props();

  const insights = $derived(perf.insights);
  const checkNames = $derived(perf.checkDurationSeries.map((c) => c.checkName));
  const machineNames = $derived(perf.workerUtilisation.map((w) => w.workerName));

  let drawer = $state.raw<{
    projectId: string;
    metric: InsightMetricName;
    scope: string;
  } | null>(null);

  afterNavigate(() => {
    drawer = null;
  });

  function openDrawer(metric: InsightMetricName, scope: string): void {
    drawer = { projectId: perf.project.id, metric, scope };
  }

  const runDates = $derived(perf.runDurationDaily.map((d) => d.date));
  const runSeries: ChartSeries[] = $derived([
    {
      label: "p50",
      color: "var(--color-chart-aqua)",
      values: perf.runDurationDaily.map((d) => d.p50Seconds),
      dashPattern: "solid",
      markerShape: "circle",
    },
    {
      label: "p95",
      color: "var(--color-chart-orange)",
      values: perf.runDurationDaily.map((d) => d.p95Seconds),
      dashPattern: "dashed",
      markerShape: "diamond",
    },
  ]);
  const RUN_METRICS: readonly InsightMetricName[] = ["run_duration_p50", "run_duration_p95"];
  const runAnnotations = $derived(buildAnnotations(insights, runDates, RUN_METRICS));

  const PUSH_TO_RESULT_TITLES: Record<RunTimeSeriesView["sender"], string> = {
    person: "Push to result: people",
    bot: "Push to result: bots",
  };

  function pushToResultSeries(series: RunTimeSeriesView): ChartSeries[] {
    return [
      {
        label: "waiting p50",
        color: "var(--color-chart-orange)",
        values: series.daily.map((d) => d.waitingP50Seconds),
        dashPattern: "dashed",
        markerShape: "diamond",
      },
      {
        label: "running p50",
        color: "var(--color-chart-aqua)",
        values: series.daily.map((d) => d.runningP50Seconds),
        dashPattern: "solid",
        markerShape: "circle",
      },
      {
        label: "total p50",
        color: "var(--color-chart-green)",
        values: series.daily.map((d) => d.resultP50Seconds),
        dashPattern: "solid",
        markerShape: "square",
      },
      {
        label: "total p95",
        color: "var(--color-chart-pink)",
        values: series.daily.map((d) => d.resultP95Seconds),
        dashPattern: "dashed",
        markerShape: "triangle",
      },
    ];
  }

  const waitDates = $derived(perf.queueWaitDaily.map((d) => d.date));
  const waitSeries: ChartSeries[] = $derived([
    {
      label: "p50",
      color: "var(--color-chart-aqua)",
      values: perf.queueWaitDaily.map((d) => d.p50Seconds),
      dashPattern: "solid",
      markerShape: "circle",
    },
    {
      label: "p95",
      color: "var(--color-chart-orange)",
      values: perf.queueWaitDaily.map((d) => d.p95Seconds),
      dashPattern: "dashed",
      markerShape: "diamond",
    },
  ]);
  const WAIT_METRICS: readonly InsightMetricName[] = ["queue_wait_p50", "queue_wait_p95"];
  const waitAnnotations = $derived(buildAnnotations(insights, waitDates, WAIT_METRICS));

  const failDates = $derived(perf.failureRateDaily.map((d) => d.date));
  const failSeries: ChartSeries[] = $derived([
    {
      label: "infra",
      color: failureCauseColor("infrastructure"),
      values: perf.failureRateDaily.map((d) => d.infraFailureRate),
      dashPattern: "solid",
      markerShape: "circle",
    },
    {
      label: "code",
      color: failureCauseColor("code"),
      values: perf.failureRateDaily.map((d) => d.codeFailureRate),
      dashPattern: "dashed",
      markerShape: "square",
    },
  ]);
  const FAIL_METRICS: readonly InsightMetricName[] = [
    "failure_rate",
    "infra_failure_rate",
    "code_failure_rate",
  ];
  const failAnnotations = $derived(buildAnnotations(insights, failDates, FAIL_METRICS));

  const flakyDates = $derived(perf.flakyRateDaily.map((d) => d.date));
  const flakySeries: ChartSeries[] = $derived([
    {
      label: "flaky rate",
      color: "var(--color-chart-violet)",
      values: perf.flakyRateDaily.map((d) => d.flakyRate),
      dashPattern: "solid",
      markerShape: "triangle",
    },
  ]);
  const FLAKY_METRICS: readonly InsightMetricName[] = ["flaky_rate"];
  const flakyAnnotations = $derived(buildAnnotations(insights, flakyDates, FLAKY_METRICS));

  const checkDates = $derived(activeCheck?.daily.map((d) => d.date) ?? []);
  const checkSeries: ChartSeries[] = $derived(
    activeCheck
      ? [
          {
            label: "p50",
            color: "var(--color-chart-aqua)",
            values: activeCheck.daily.map((d) => d.p50Seconds),
            dashPattern: "solid",
            markerShape: "circle",
          },
          {
            label: "p95",
            color: "var(--color-chart-orange)",
            values: activeCheck.daily.map((d) => d.p95Seconds),
            dashPattern: "dashed",
            markerShape: "diamond",
          },
        ]
      : [],
  );
  const CHECK_METRICS: readonly InsightMetricName[] = ["job_duration_p50", "job_duration_p95"];
  const checkAnnotations = $derived(
    buildAnnotations(
      insights.filter(
        (item) =>
          item.scope.kind === "project" ||
          (item.scope.kind === "check" && item.scope.name === activeCheck?.checkName),
      ),
      checkDates,
      CHECK_METRICS,
    ),
  );

  const workerDates = $derived(perf.workerUtilisation[0]?.daily.map((d) => d.date) ?? []);
  const workerSeries: ChartSeries[] = $derived(
    perf.workerUtilisation.map((worker, idx) => {
      const style = workerSeriesStyle(idx);
      return {
        key: worker.workerId,
        label:
          worker.status === "revoked"
            ? `${worker.workerName} (revoked #${worker.workerId})`
            : worker.workerName,
        color: style.color,
        dashPattern: style.dashPattern,
        markerShape: style.markerShape,
        values: worker.daily.map((d) => d.utilisation),
      };
    }),
  );
  const WORKER_METRICS: readonly InsightMetricName[] = ["worker_utilisation"];
  const workerAnnotations = $derived(buildAnnotations(insights, workerDates, WORKER_METRICS));

  const CHECK_COLUMNS: DataTableColumns = [
    { label: "check" },
    { label: "runs", align: "right" },
    { label: "p50", align: "right" },
    { label: "p95", align: "right" },
    { label: "infra fails", align: "right" },
    { label: "code fails", align: "right" },
    { label: "flaky", align: "right" },
    { label: "action", align: "right" },
  ];

  const WORKER_COLUMNS: DataTableColumns = [
    { label: "machine" },
    { label: "status" },
    { label: "slots", align: "right" },
    { label: "busy time", align: "right" },
    { label: "utilisation", align: "right" },
    { label: "action", align: "right" },
  ];

  function issueUrl(repository: string, issueNumber: number): string {
    return `https://github.com/${repository}/issues/${issueNumber}`;
  }

  function evaluationOf(insight: InsightView): InsightEvaluationView | null {
    return insight.state === "improved" ||
      insight.state === "no_change" ||
      insight.state === "worse"
      ? insight.evaluation
      : null;
  }
</script>

<div class={`space-y-8 transition-opacity ${isPending ? "opacity-60" : ""}`}>
  <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-5">
    <SurfaceCard as="div" padding="sm">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Run duration</div>
      <div class="mt-2 font-mono text-lg font-semibold text-fg-primary tabular-nums">
        {formatSeconds(perf.summary.runP50Seconds)}
        <span class="text-xs font-normal text-fg-secondary">p50</span>
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary tabular-nums">
        p95 {formatSeconds(perf.summary.runP95Seconds)} · {perf.summary.totalRuns} runs
      </div>
    </SurfaceCard>

    <SurfaceCard as="div" padding="sm">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Queue wait</div>
      <div class="mt-2 font-mono text-lg font-semibold text-fg-primary tabular-nums">
        {formatSeconds(perf.summary.queueWaitP50Seconds)}
        <span class="text-xs font-normal text-fg-secondary">p50</span>
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary tabular-nums">
        p95 {formatSeconds(perf.summary.queueWaitP95Seconds)}
      </div>
    </SurfaceCard>

    <SurfaceCard as="div" padding="sm">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
        Infra vs code fails
      </div>
      <div class="mt-2 font-mono text-lg font-semibold text-status-warning-text tabular-nums">
        {formatPercent(perf.summary.infraFailureRate)}
        <span class="text-xs font-normal text-fg-secondary">infra</span>
      </div>
      <div class="mt-0.5 font-mono text-xs text-status-error-text tabular-nums">
        {formatPercent(perf.summary.codeFailureRate)} code ({perf.summary.infraFailures}/
        {perf.summary.codeFailures} of {perf.summary.totalTerminalJobs})
      </div>
    </SurfaceCard>

    <SurfaceCard as="div" padding="sm">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Flaky checks</div>
      <div class="mt-2 font-mono text-lg font-semibold text-category-text tabular-nums">
        {formatPercent(perf.summary.flakyRate)}
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary tabular-nums">
        {perf.summary.flakyPairs} / {perf.summary.evaluatedPairs} check commits
      </div>
    </SurfaceCard>

    <SurfaceCard as="div" padding="sm">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
        Tracked insights
      </div>
      <div class="mt-2 font-mono text-lg font-semibold text-fg-primary tabular-nums">
        {insights.length}
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary tabular-nums">
        {insights.filter((i) => i.state === "improved").length} improved ·
        {insights.filter((i) => i.state === "worse").length} worse
      </div>
    </SurfaceCard>
  </div>

  <div class="grid gap-4 lg:grid-cols-2">
    <TrendChart
      title="Run duration (p50 / p95)"
      subtitle={`Daily completed runs for ${perf.project.slug}`}
      dates={runDates}
      series={runSeries}
      unit="seconds"
      annotations={runAnnotations}
      onTrack={() => openDrawer("run_duration_p95", "project")}
    />
    {#each perf.pushToResult ?? [] as series (series.sender)}
      <TrendChart
        title={PUSH_TO_RESULT_TITLES[series.sender]}
        subtitle="Finished push and pull request runs. Time held for a person is left out"
        dates={series.daily.map((d) => d.date)}
        series={pushToResultSeries(series)}
        unit="seconds"
      />
    {/each}
    <TrendChart
      title="Queue wait (p50 / p95)"
      subtitle="Time from ready-to-run until a worker starts execution"
      dates={waitDates}
      series={waitSeries}
      unit="seconds"
      annotations={waitAnnotations}
      onTrack={() => openDrawer("queue_wait_p95", "project")}
    />
    <TrendChart
      title="Failure rate: infrastructure vs code"
      subtitle="Jobs that failed for a worker, network, deploy or time limit, apart from code"
      dates={failDates}
      series={failSeries}
      unit="percent"
      annotations={failAnnotations}
      onTrack={() => openDrawer("failure_rate", "project")}
    />
    <TrendChart
      title="Flaky checks rate"
      subtitle="Checks that failed then passed on the same commit"
      dates={flakyDates}
      series={flakySeries}
      unit="percent"
      annotations={flakyAnnotations}
      onTrack={() => openDrawer("flaky_rate", "project")}
    />
  </div>

  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <SectionHeading title="Checks" />
        <p class="mt-1 text-xs text-fg-secondary">
          Job duration p50/p95, failure breakdown, and flaky commits per check (slowest first).
          Select any check to inspect its daily trend.
        </p>
      </div>
      {#if activeCheck !== null}
        <label class="flex items-center gap-2 text-xs text-fg-secondary">
          <span class="font-mono uppercase tracking-wider text-fg-muted">check</span>
          <SelectInput
            aria-label="Check"
            size="sm"
            value={activeCheck.checkName}
            onchange={(event) => onSelectCheck(event.currentTarget.value)}
          >
            {#each perf.checkDurationSeries as check, index (check.checkName)}
              <option value={check.checkName}>
                {check.checkName} ({index + 1} of {perf.checkDurationSeries.length})
              </option>
            {/each}
          </SelectInput>
        </label>
      {/if}
    </div>

    {#if activeCheck}
      {@const selectedCheck = activeCheck}
      <TrendChart
        title={`Job duration: ${selectedCheck.checkName}`}
        subtitle="Daily p50 and p95 execution duration"
        dates={checkDates}
        series={checkSeries}
        unit="seconds"
        annotations={checkAnnotations}
        onTrack={() => openDrawer("job_duration_p95", `check:${selectedCheck.checkName}`)}
      />
    {/if}

    {#if perf.checkDurationSeries.length === 0}
      <SurfaceCard as="div" padding="sm">
        <p class="text-sm text-fg-secondary">No completed checks in this window.</p>
      </SurfaceCard>
    {:else}
      <DataTable caption="Check performance summary" density="compact" columns={CHECK_COLUMNS}>
        {#each perf.checkDurationSeries as check, idx (check.checkName)}
          {@const isActive = activeCheck?.checkName === check.checkName}
          <tr
            data-check-row={check.checkName}
            data-selected={isActive ? "true" : undefined}
            class={`transition-colors ${
              isActive ? "bg-surface-elevated" : "hover:bg-surface-elevated/60"
            }`}
          >
            <td
              class={`px-4 py-2.5 font-mono font-medium ${
                isActive ? "border-l-2 border-l-fg-primary pl-3.5" : ""
              }`}
            >
              <div class="flex items-center gap-2">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  aria-pressed={isActive}
                  onclick={() => onSelectCheck(check.checkName)}
                  class="text-left font-mono aria-pressed:border-fg-primary
                         aria-pressed:bg-surface-elevated aria-pressed:font-semibold"
                >
                  {check.checkName}
                </Button>
                {#if isActive}
                  <span
                    class="rounded border border-border-strong bg-surface px-1.5 py-0.5
                           font-mono text-xs whitespace-nowrap text-fg-primary tabular-nums"
                  >
                    rank {idx + 1}
                  </span>
                {/if}
              </div>
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-fg-secondary tabular-nums"
            >
              {check.sampleCount}
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-status-info-text tabular-nums"
            >
              {formatSeconds(check.p50Seconds)}
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-status-warning-text tabular-nums"
            >
              {formatSeconds(check.p95Seconds)}
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-status-warning-text tabular-nums"
            >
              {check.infraFailures}
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-status-error-text tabular-nums"
            >
              {check.codeFailures}
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-category-text tabular-nums"
            >
              {#if check.flakyCommits > 0}
                {check.flakyCommits}/{check.evaluatedCommits} ({formatPercent(
                  check.evaluatedCommits > 0 ? check.flakyCommits / check.evaluatedCommits : 0,
                )})
              {:else}
                0
              {/if}
            </td>
            <td class="px-4 py-2.5 text-right">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                aria-label={`Track ${check.checkName}`}
                onclick={() => {
                  onSelectCheck(check.checkName);
                  openDrawer("job_duration_p95", `check:${check.checkName}`);
                }}
              >
                Track
              </Button>
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </div>

  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <SectionHeading title="Worker utilisation" />
        <p class="mt-1 text-xs text-fg-secondary">
          Fraction of available worker slot-time spent executing jobs per machine.
        </p>
      </div>
      <Button href="/machines" variant="secondary" size="sm" class="gap-1">
        <span>View machines</span>
        <span aria-hidden="true">→</span>
      </Button>
    </div>

    {#if perf.workerUtilisation.length === 0}
      <SurfaceCard as="div" padding="sm">
        <p class="text-sm text-fg-secondary">No enrolled machines found.</p>
      </SurfaceCard>
    {:else}
      <TrendChart
        title="Worker utilisation per machine"
        subtitle="Daily slot utilisation across active machines"
        dates={workerDates}
        series={workerSeries}
        unit="percent"
        annotations={workerAnnotations}
        maxOverride={1}
        onTrack={() => {
          const firstWorker = perf.workerUtilisation[0];
          openDrawer("worker_utilisation", firstWorker ? `machine:${firstWorker.workerName}` : "");
        }}
      />

      <DataTable caption="Worker utilisation summary" density="compact" columns={WORKER_COLUMNS}>
        {#each perf.workerUtilisation as worker (worker.workerId)}
          <tr class="hover:bg-surface-elevated/60">
            <td class="px-4 py-2.5 font-mono font-semibold text-fg-primary">
              <a href="/machines" class="underline-offset-4 transition-colors hover:underline">
                {worker.workerName}
              </a>
            </td>
            <td class="px-4 py-2.5">
              <StatusBadge
                tone={workerStatusTone(worker.status)}
                label={worker.status}
                size="sm"
                live={false}
              />
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-fg-secondary tabular-nums"
            >
              {worker.maxConcurrency}
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-fg-secondary tabular-nums"
            >
              {formatSeconds(worker.totalBusySeconds)}
            </td>
            <td
              class="px-4 py-2.5 text-right font-mono text-xs whitespace-nowrap
                   text-status-ok-text tabular-nums"
            >
              {formatPercent(worker.overallUtilisation)}
            </td>
            <td class="px-4 py-2.5 text-right">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                aria-label={`Track ${worker.workerName}`}
                onclick={() => {
                  openDrawer("worker_utilisation", `machine:${worker.workerName}`);
                }}
              >
                Track
              </Button>
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </div>

  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <SectionHeading title="Tracked insights" />
        <p class="mt-1 text-xs text-fg-secondary">
          Changes tracked against their baseline metric and evaluated after deployment.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          href={kindHref("insight", perf.project.slug)}
          variant="secondary"
          size="sm"
          class="gap-1"
        >
          <span>View all in the inbox</span>
          <span aria-hidden="true">→</span>
        </Button>
        <Button
          type="button"
          size="sm"
          onclick={() => {
            const defaultScope = activeCheck ? `check:${activeCheck.checkName}` : "project";
            const defaultMetric: InsightMetricName = activeCheck
              ? "job_duration_p95"
              : "run_duration_p95";
            openDrawer(defaultMetric, defaultScope);
          }}
        >
          New insight
        </Button>
      </div>
    </div>

    {#if insights.length === 0}
      <SurfaceCard as="div" padding="sm">
        <p class="text-sm text-fg-secondary">
          No tracked insights for {perf.project.slug} yet.
        </p>
      </SurfaceCard>
    {:else}
      <div class="grid gap-4 md:grid-cols-2">
        {#each insights as insight (insight.id)}
          {@const evaluation = evaluationOf(insight)}
          <SurfaceCard as="article" padding="sm" class="space-y-3">
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div class="space-y-1">
                <div class="flex flex-wrap items-center gap-2">
                  <StatusBadge
                    tone={insightStateTone(insight.state)}
                    label={insightStateLabel(insight.state)}
                    size="sm"
                    live={false}
                  />
                  <span class="font-mono text-xs text-fg-secondary">
                    {metricLabel(insight.metric)}
                  </span>
                  <span class="font-mono text-xs text-fg-muted">
                    {formatScope(insight.scope)}
                  </span>
                </div>
                <h3 class="text-sm font-semibold text-fg-primary">{insight.title}</h3>
              </div>
              {#if insight.githubIssueNumber !== null}
                <a
                  href={issueUrl(perf.project.repository, insight.githubIssueNumber)}
                  target="_blank"
                  rel="noreferrer"
                  class="inline-flex min-h-11 items-center gap-1 rounded-control border
                       border-border-control bg-surface-subtle px-2.5 py-1 font-mono text-xs
                       text-fg-primary hover:border-fg-primary sm:min-h-9"
                >
                  <span>#{insight.githubIssueNumber}</span>
                  <span aria-hidden="true">↗</span>
                  <span class="sr-only"> (opens in a new tab)</span>
                </a>
              {/if}
            </div>

            <p class="text-xs text-fg-secondary">{insight.action}</p>

            <div
              class="grid grid-cols-1 gap-2 rounded-lg border border-border-subtle
                   bg-surface-elevated/60 p-3 font-mono text-xs tabular-nums sm:grid-cols-3"
            >
              <div>
                <div class="text-xs uppercase tracking-wider text-fg-muted">Before</div>
                <div class="mt-0.5 text-sm font-semibold text-fg-primary">
                  {formatMetricValue(insight.metric, insight.baselineValue)}
                </div>
                <div class="text-xs text-fg-muted">
                  {insight.baselineSampleCount} samples
                </div>
              </div>
              <div>
                <div class="text-xs uppercase tracking-wider text-fg-muted">After</div>
                <div class="mt-0.5 text-sm font-semibold text-fg-primary">
                  {formatMetricValue(insight.metric, evaluation?.resultValue ?? null)}
                </div>
                <div class="text-xs text-fg-muted">
                  {#if evaluation !== null}
                    {evaluation.sampleCount} samples
                  {:else if insight.state === "tracking"}
                    waiting {insight.reflectWindowDays}d / {insight.reflectMinRuns} runs
                  {:else}
                    not started
                  {/if}
                </div>
              </div>
              <div>
                <div class="text-xs uppercase tracking-wider text-fg-muted">Delta</div>
                <div class="mt-0.5 text-sm font-semibold text-fg-primary">
                  {formatDeltaPercent(
                    insight.baselineValue,
                    evaluation?.resultValue ?? null,
                    insight.metric,
                  )}
                </div>
                <div class="text-xs text-fg-muted">
                  ±{formatPercent(insight.thresholdRatio)} threshold
                </div>
              </div>
            </div>

            <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
              <div class="flex flex-wrap gap-x-4 gap-y-1 font-mono text-[11px] text-fg-muted">
                {#if insight.state !== "open"}
                  <span>tracking since <RelativeTime iso={insight.trackingStartedAt} /></span>
                {/if}
                {#if evaluation !== null}
                  <span>evaluated <RelativeTime iso={evaluation.evaluatedAt} /></span>
                {/if}
              </div>
              <a
                href={itemHref({ kind: "insight", id: insight.id })}
                class="inline-flex items-center gap-1 text-xs font-medium text-fg-primary
                       underline underline-offset-4 hover:decoration-2"
              >
                <span>Open in the inbox</span>
                <span aria-hidden="true">→</span>
              </a>
            </div>
          </SurfaceCard>
        {/each}
      </div>
    {/if}
  </div>
</div>

{#if drawer && drawer.projectId === perf.project.id}
  <CreateInsightDrawer
    projectSlug={perf.project.slug}
    {checkNames}
    {machineNames}
    initialMetric={drawer.metric}
    initialScope={drawer.scope}
    onclose={() => (drawer = null)}
  />
{/if}
