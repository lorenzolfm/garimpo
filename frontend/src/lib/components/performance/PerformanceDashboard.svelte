<script lang="ts">
  import { afterNavigate } from "$app/navigation";
  import CreateInsightDrawer from "$lib/components/performance/CreateInsightDrawer.svelte";
  import TrendChart, { type ChartSeries } from "$lib/components/performance/TrendChart.svelte";
  import { StatusBadge } from "$lib/components/ui";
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
  } from "$lib/performance";
  import { formatTime } from "$lib/runs";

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
      color: "#38bdf8",
      values: perf.runDurationDaily.map((d) => d.p50Seconds),
      dashPattern: "solid",
      markerShape: "circle",
    },
    {
      label: "p95",
      color: "#fbbf24",
      values: perf.runDurationDaily.map((d) => d.p95Seconds),
      dashPattern: "dashed",
      markerShape: "diamond",
    },
  ]);
  const RUN_METRICS: readonly InsightMetricName[] = ["run_duration_p50", "run_duration_p95"];
  const runAnnotations = $derived(buildAnnotations(insights, runDates, RUN_METRICS));

  const waitDates = $derived(perf.queueWaitDaily.map((d) => d.date));
  const waitSeries: ChartSeries[] = $derived([
    {
      label: "p50",
      color: "#34d399",
      values: perf.queueWaitDaily.map((d) => d.p50Seconds),
      dashPattern: "solid",
      markerShape: "circle",
    },
    {
      label: "p95",
      color: "#f59e0b",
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
      color: "#fbbf24",
      values: perf.failureRateDaily.map((d) => d.infraFailureRate),
      dashPattern: "solid",
      markerShape: "circle",
    },
    {
      label: "code",
      color: "#fb7185",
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
      color: "#c084fc",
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
            color: "#38bdf8",
            values: activeCheck.daily.map((d) => d.p50Seconds),
            dashPattern: "solid",
            markerShape: "circle",
          },
          {
            label: "p95",
            color: "#fbbf24",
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

  function checkRowButtonClass(active: boolean): string {
    const base =
      "cursor-pointer rounded-control border px-2.5 py-1 text-left font-mono transition-colors";
    return active
      ? `${base} border-accent/40 bg-accent/15 font-semibold text-accent`
      : `${base} border-transparent text-fg-primary hover:border-border-default hover:text-accent`;
  }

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
    <div class="surface-card rounded-card border border-border-default p-4">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Run duration</div>
      <div class="mt-2 font-mono text-lg font-semibold text-fg-primary">
        {formatSeconds(perf.summary.runP50Seconds)}
        <span class="text-xs font-normal text-fg-secondary">p50</span>
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary">
        p95 {formatSeconds(perf.summary.runP95Seconds)} · {perf.summary.totalRuns} runs
      </div>
    </div>

    <div class="surface-card rounded-card border border-border-default p-4">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Queue wait</div>
      <div class="mt-2 font-mono text-lg font-semibold text-fg-primary">
        {formatSeconds(perf.summary.queueWaitP50Seconds)}
        <span class="text-xs font-normal text-fg-secondary">p50</span>
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary">
        p95 {formatSeconds(perf.summary.queueWaitP95Seconds)}
      </div>
    </div>

    <div class="surface-card rounded-card border border-border-default p-4">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
        Infra vs code fails
      </div>
      <div class="mt-2 font-mono text-lg font-semibold text-amber-300">
        {formatPercent(perf.summary.infraFailureRate)}
        <span class="text-xs font-normal text-fg-secondary">infra</span>
      </div>
      <div class="mt-0.5 font-mono text-xs text-rose-300">
        {formatPercent(perf.summary.codeFailureRate)} code ({perf.summary.infraFailures}/
        {perf.summary.codeFailures} of {perf.summary.totalTerminalJobs})
      </div>
    </div>

    <div class="surface-card rounded-card border border-border-default p-4">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Flaky checks</div>
      <div class="mt-2 font-mono text-lg font-semibold text-purple-300">
        {formatPercent(perf.summary.flakyRate)}
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary">
        {perf.summary.flakyPairs} / {perf.summary.evaluatedPairs} check commits
      </div>
    </div>

    <div class="surface-card rounded-card border border-border-default p-4">
      <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
        Tracked insights
      </div>
      <div class="mt-2 font-mono text-lg font-semibold text-fg-primary">
        {insights.length}
      </div>
      <div class="mt-0.5 font-mono text-xs text-fg-secondary">
        {insights.filter((i) => i.state === "improved").length} improved ·
        {insights.filter((i) => i.state === "worse").length} worse
      </div>
    </div>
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
      subtitle="Worker lost, timeouts, cache & HTTP errors separated from code failures"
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
        <h2 class="text-lg font-semibold text-fg-primary">Checks</h2>
        <p class="text-xs text-fg-secondary">
          Job duration p50/p95, failure breakdown, and flaky commits per check (slowest first).
          Select any check to inspect its daily trend.
        </p>
      </div>
      {#if activeCheck !== null}
        <label class="flex items-center gap-2 text-xs text-fg-secondary">
          <span class="font-mono uppercase tracking-wider text-fg-muted">check</span>
          <select
            aria-label="Check"
            class="rounded-control border border-border-default bg-surface px-3 py-1.5 font-mono
                 text-xs text-fg-primary focus:border-accent"
            value={activeCheck.checkName}
            onchange={(event) => onSelectCheck(event.currentTarget.value)}
          >
            {#each perf.checkDurationSeries as check, index (check.checkName)}
              <option value={check.checkName}>
                {check.checkName} ({index + 1} of {perf.checkDurationSeries.length})
              </option>
            {/each}
          </select>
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
      <p class="text-sm text-fg-secondary">No completed checks in this window.</p>
    {:else}
      <div class="overflow-x-auto rounded-lg border border-border-default">
        <table class="w-full text-left text-sm">
          <thead
            class="bg-surface-elevated font-mono text-[11px] uppercase tracking-wider
                 text-fg-muted"
          >
            <tr>
              <th scope="col" class="px-4 py-2.5">check</th>
              <th scope="col" class="px-4 py-2.5">runs</th>
              <th scope="col" class="px-4 py-2.5">p50</th>
              <th scope="col" class="px-4 py-2.5">p95</th>
              <th scope="col" class="px-4 py-2.5">infra fails</th>
              <th scope="col" class="px-4 py-2.5">code fails</th>
              <th scope="col" class="px-4 py-2.5">flaky</th>
              <th scope="col" class="px-4 py-2.5 text-right">action</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border-subtle bg-surface">
            {#each perf.checkDurationSeries as check, idx (check.checkName)}
              {@const isActive = activeCheck?.checkName === check.checkName}
              <tr
                data-check-row={check.checkName}
                data-selected={isActive ? "true" : undefined}
                onclick={() => onSelectCheck(check.checkName)}
                class={`cursor-pointer transition-colors ${
                  isActive ? "bg-accent/10" : "hover:bg-surface-elevated/60"
                }`}
              >
                <td
                  class={`px-4 py-2.5 font-mono font-medium ${
                    isActive ? "border-l-2 border-l-accent pl-3.5" : ""
                  }`}
                >
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      aria-pressed={isActive}
                      onclick={(event) => {
                        event.stopPropagation();
                        onSelectCheck(check.checkName);
                      }}
                      class={checkRowButtonClass(isActive)}
                    >
                      {check.checkName}
                    </button>
                    {#if isActive}
                      <span
                        class="rounded border border-accent/30 bg-accent/15 px-1.5 py-0.5
                               font-mono text-[10px] text-accent"
                      >
                        rank {idx + 1}
                      </span>
                    {/if}
                  </div>
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
                  {check.sampleCount}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-sky-300">
                  {formatSeconds(check.p50Seconds)}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-amber-300">
                  {formatSeconds(check.p95Seconds)}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-amber-200">
                  {check.infraFailures}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-rose-300">
                  {check.codeFailures}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-purple-300">
                  {#if check.flakyCommits > 0}
                    {check.flakyCommits}/{check.evaluatedCommits} ({formatPercent(
                      check.evaluatedCommits > 0 ? check.flakyCommits / check.evaluatedCommits : 0,
                    )})
                  {:else}
                    0
                  {/if}
                </td>
                <td class="px-4 py-2.5 text-right">
                  <button
                    type="button"
                    onclick={(event) => {
                      event.stopPropagation();
                      onSelectCheck(check.checkName);
                      openDrawer("job_duration_p95", `check:${check.checkName}`);
                    }}
                    class={`rounded-control border px-2.5 py-1 text-xs font-medium
                            transition-colors ${
                              isActive
                                ? "border-accent/40 bg-accent/15 text-accent hover:bg-accent/25"
                                : "border-border-default bg-surface text-fg-secondary " +
                                  "hover:border-border-strong hover:text-fg-primary"
                            }`}
                  >
                    Track
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>

  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-fg-primary">Worker utilisation</h2>
        <p class="text-xs text-fg-secondary">
          Fraction of available worker slot-time spent executing jobs per machine.
        </p>
      </div>
      <a
        href="/machines"
        class="inline-flex items-center gap-1 rounded-control border border-border-default
               bg-surface px-3 py-1.5 text-xs font-medium text-fg-secondary transition-colors
               hover:border-border-strong hover:text-fg-primary"
      >
        <span>View machines</span>
        <span aria-hidden="true">→</span>
      </a>
    </div>

    {#if perf.workerUtilisation.length === 0}
      <p class="text-sm text-fg-secondary">No enrolled machines found.</p>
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

      <div class="overflow-x-auto rounded-lg border border-border-default">
        <table class="w-full text-left text-sm">
          <thead
            class="bg-surface-elevated font-mono text-[11px] uppercase tracking-wider
                 text-fg-muted"
          >
            <tr>
              <th scope="col" class="px-4 py-2.5">machine</th>
              <th scope="col" class="px-4 py-2.5">status</th>
              <th scope="col" class="px-4 py-2.5">slots</th>
              <th scope="col" class="px-4 py-2.5">busy time</th>
              <th scope="col" class="px-4 py-2.5">utilisation</th>
              <th scope="col" class="px-4 py-2.5 text-right">action</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border-subtle bg-surface">
            {#each perf.workerUtilisation as worker (worker.workerId)}
              <tr class="hover:bg-surface-elevated/60">
                <td class="px-4 py-2.5 font-mono font-semibold text-fg-primary">
                  <a
                    href="/machines"
                    class="underline-offset-4 transition-colors
                           hover:text-accent hover:underline"
                  >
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
                <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
                  {worker.maxConcurrency}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
                  {formatSeconds(worker.totalBusySeconds)}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-emerald-300">
                  {formatPercent(worker.overallUtilisation)}
                </td>
                <td class="px-4 py-2.5 text-right">
                  <button
                    type="button"
                    onclick={() => {
                      openDrawer("worker_utilisation", `machine:${worker.workerName}`);
                    }}
                    class="rounded-control border border-border-default bg-surface px-2.5 py-1
                           text-xs font-medium text-fg-secondary transition-colors
                           hover:border-border-strong hover:text-fg-primary"
                  >
                    Track
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>

  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-lg font-semibold text-fg-primary">Tracked insights</h2>
        <p class="text-xs text-fg-secondary">
          Changes tracked against their baseline metric and evaluated after deployment.
        </p>
      </div>
      <button
        type="button"
        onclick={() => {
          const defaultScope = activeCheck ? `check:${activeCheck.checkName}` : "project";
          const defaultMetric: InsightMetricName = activeCheck
            ? "job_duration_p95"
            : "run_duration_p95";
          openDrawer(defaultMetric, defaultScope);
        }}
        class="rounded-control bg-accent px-3.5 py-1.5 text-xs font-semibold text-canvas
               transition-colors hover:bg-accent-hover"
      >
        New insight
      </button>
    </div>

    {#if insights.length === 0}
      <p class="text-sm text-fg-secondary">
        No tracked insights for {perf.project.slug} yet.
      </p>
    {:else}
      <div class="grid gap-4 md:grid-cols-2">
        {#each insights as insight (insight.id)}
          {@const evaluation = evaluationOf(insight)}
          <article class="surface-card rounded-card border border-border-default p-4 space-y-3">
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div class="space-y-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span
                    class={"rounded border px-2 py-0.5 font-mono text-[11px] font-medium " +
                      insightStateTone(insight.state)}
                  >
                    {insightStateLabel(insight.state)}
                  </span>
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
                  class="inline-flex min-h-6 items-center rounded-control border
                       border-border-default bg-surface-subtle px-2.5 py-1 font-mono text-xs
                       text-accent hover:border-accent"
                >
                  #{insight.githubIssueNumber}
                </a>
              {/if}
            </div>

            <p class="text-xs text-fg-secondary">{insight.action}</p>

            <div
              class="grid grid-cols-1 gap-2 rounded-lg border border-border-subtle
                   bg-surface-elevated/60 p-3 font-mono text-xs sm:grid-cols-3"
            >
              <div>
                <div class="text-[10px] uppercase tracking-wider text-fg-muted">Before</div>
                <div class="mt-0.5 text-sm font-semibold text-fg-primary">
                  {formatMetricValue(insight.metric, insight.baselineValue)}
                </div>
                <div class="text-[10px] text-fg-muted">
                  {insight.baselineSampleCount} samples
                </div>
              </div>
              <div>
                <div class="text-[10px] uppercase tracking-wider text-fg-muted">After</div>
                <div class="mt-0.5 text-sm font-semibold text-fg-primary">
                  {formatMetricValue(insight.metric, evaluation?.resultValue ?? null)}
                </div>
                <div class="text-[10px] text-fg-muted">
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
                <div class="text-[10px] uppercase tracking-wider text-fg-muted">Delta</div>
                <div class="mt-0.5 text-sm font-semibold text-fg-primary">
                  {formatDeltaPercent(
                    insight.baselineValue,
                    evaluation?.resultValue ?? null,
                    insight.metric,
                  )}
                </div>
                <div class="text-[10px] text-fg-muted">
                  ±{formatPercent(insight.thresholdRatio)} threshold
                </div>
              </div>
            </div>

            <div class="flex flex-wrap gap-x-4 gap-y-1 font-mono text-[11px] text-fg-muted">
              {#if insight.state !== "open"}
                <span>tracking since {formatTime(insight.trackingStartedAt)}</span>
              {/if}
              {#if evaluation !== null}
                <span>evaluated {formatTime(evaluation.evaluatedAt)}</span>
              {/if}
            </div>
          </article>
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
