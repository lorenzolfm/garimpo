<script lang="ts">
  import { goto } from "$app/navigation";
  import { navigating } from "$app/state";
  import TrendChart, { type ChartSeries } from "$lib/components/performance/TrendChart.svelte";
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
    windowOptions,
    workerSeriesStyle,
    type InsightEvaluationView,
    type InsightMetricName,
    type InsightView,
    type WindowDays,
  } from "$lib/performance";
  import { workerStatusTone } from "$lib/machines";
  import { formatTime } from "$lib/runs";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const perf = $derived(data.performance);
  const insights = $derived(perf?.insights ?? []);

  let selectedCheckName = $state<string | null>(null);
  const activeCheck = $derived.by(() => {
    const list = perf?.checkDurationSeries ?? [];
    if (list.length === 0) return null;
    if (selectedCheckName !== null) {
      const match = list.find((c) => c.checkName === selectedCheckName);
      if (match) return match;
    }
    return list[0];
  });

  const runDates = $derived(perf?.runDurationDaily.map((d) => d.date) ?? []);
  const runSeries: ChartSeries[] = $derived(
    perf
      ? [
          {
            label: "p50",
            color: "#38bdf8",
            values: perf.runDurationDaily.map((d) => d.p50Seconds),
          },
          {
            label: "p95",
            color: "#fbbf24",
            values: perf.runDurationDaily.map((d) => d.p95Seconds),
            dashed: true,
          },
        ]
      : [],
  );
  const RUN_METRICS: readonly InsightMetricName[] = ["run_duration_p50", "run_duration_p95"];
  const runAnnotations = $derived(buildAnnotations(insights, runDates, RUN_METRICS));

  const waitDates = $derived(perf?.queueWaitDaily.map((d) => d.date) ?? []);
  const waitSeries: ChartSeries[] = $derived(
    perf
      ? [
          {
            label: "p50",
            color: "#34d399",
            values: perf.queueWaitDaily.map((d) => d.p50Seconds),
          },
          {
            label: "p95",
            color: "#f59e0b",
            values: perf.queueWaitDaily.map((d) => d.p95Seconds),
            dashed: true,
          },
        ]
      : [],
  );
  const WAIT_METRICS: readonly InsightMetricName[] = ["queue_wait_p50", "queue_wait_p95"];
  const waitAnnotations = $derived(buildAnnotations(insights, waitDates, WAIT_METRICS));

  const failDates = $derived(perf?.failureRateDaily.map((d) => d.date) ?? []);
  const failSeries: ChartSeries[] = $derived(
    perf
      ? [
          {
            label: "infra",
            color: "#fbbf24",
            values: perf.failureRateDaily.map((d) => d.infraFailureRate),
          },
          {
            label: "code",
            color: "#fb7185",
            values: perf.failureRateDaily.map((d) => d.codeFailureRate),
          },
        ]
      : [],
  );
  const FAIL_METRICS: readonly InsightMetricName[] = [
    "failure_rate",
    "infra_failure_rate",
    "code_failure_rate",
  ];
  const failAnnotations = $derived(buildAnnotations(insights, failDates, FAIL_METRICS));

  const flakyDates = $derived(perf?.flakyRateDaily.map((d) => d.date) ?? []);
  const flakySeries: ChartSeries[] = $derived(
    perf
      ? [
          {
            label: "flaky rate",
            color: "#c084fc",
            values: perf.flakyRateDaily.map((d) => d.flakyRate),
          },
        ]
      : [],
  );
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
          },
          {
            label: "p95",
            color: "#fbbf24",
            values: activeCheck.daily.map((d) => d.p95Seconds),
            dashed: true,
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

  const workerDates = $derived(perf?.workerUtilisation[0]?.daily.map((d) => d.date) ?? []);
  const workerSeries: ChartSeries[] = $derived(
    perf
      ? perf.workerUtilisation.map((worker, idx) => {
          const style = workerSeriesStyle(idx);
          return {
            key: worker.workerId,
            label:
              worker.status === "revoked"
                ? `${worker.workerName} (revoked #${worker.workerId})`
                : worker.workerName,
            color: style.color,
            dashArray: style.dashArray,
            values: worker.daily.map((d) => d.utilisation),
          };
        })
      : [],
  );
  const WORKER_METRICS: readonly InsightMetricName[] = ["worker_utilisation"];
  const workerAnnotations = $derived(buildAnnotations(insights, workerDates, WORKER_METRICS));

  const isUpdating = $derived(navigating.to?.url.pathname === "/performance");

  function selectProject(slug: string): void {
    void goto(`/performance?project=${encodeURIComponent(slug)}&days=${data.windowDays}`);
  }

  function selectWindow(days: WindowDays): void {
    const slug = data.selectedSlug ?? perf?.project.slug;
    const query = slug ? `?project=${encodeURIComponent(slug)}&days=${days}` : `?days=${days}`;
    void goto(`/performance${query}`);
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

<section class="space-y-8">
  <div class="flex flex-wrap items-end justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight text-fg-primary">Performance</h1>
      <p class="mt-1 text-sm text-fg-secondary">
        CI latency, queue wait, machine utilisation, failure split, flaky checks, and tracked
        insights.
      </p>
    </div>

    {#if data.projects.length > 0}
      <div class="flex flex-wrap items-center gap-3">
        <label class="flex items-center gap-2 text-xs text-fg-secondary">
          <span class="font-mono uppercase tracking-wider text-fg-muted">project</span>
          <select
            aria-label="Project"
            class="rounded-control border border-border-default bg-surface px-3 py-1.5 font-mono
                   text-xs text-fg-primary focus:border-accent focus:outline-none"
            value={data.selectedSlug ?? ""}
            onchange={(event) => selectProject(event.currentTarget.value)}
          >
            {#each data.projects as proj (proj.id)}
              <option value={proj.slug}>{proj.slug} ({proj.repository})</option>
            {/each}
          </select>
        </label>

        <div
          class="inline-flex rounded-control border border-border-default bg-surface p-0.5
                 font-mono text-xs"
          role="group"
          aria-label="Time window"
        >
          {#each windowOptions() as days (days)}
            <button
              type="button"
              onclick={() => selectWindow(days)}
              aria-pressed={data.windowDays === days}
              class={`rounded px-2.5 py-1 transition-colors ${
                data.windowDays === days
                  ? "bg-accent text-canvas font-semibold"
                  : "text-fg-secondary hover:text-fg-primary"
              }`}
            >
              {days}d
            </button>
          {/each}
        </div>

        {#if isUpdating}
          <div
            class="inline-flex items-center gap-1.5 font-mono text-xs text-fg-secondary"
            role="status"
            aria-live="polite"
          >
            <svg
              class="h-3.5 w-3.5 animate-spin text-accent"
              viewBox="0 0 24 24"
              fill="none"
              aria-hidden="true"
            >
              <circle
                cx="12"
                cy="12"
                r="9"
                stroke="currentColor"
                stroke-opacity="0.25"
                stroke-width="2.5"
              />
              <path
                d="M21 12a9 9 0 0 0-9-9"
                stroke="currentColor"
                stroke-linecap="round"
                stroke-width="2.5"
              />
            </svg>
            <span>Updating…</span>
          </div>
        {/if}
      </div>
    {/if}
  </div>

  {#if data.problem}
    <p class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300">
      Could not load performance data: {data.problem}
    </p>
  {:else if data.projects.length === 0 || !perf}
    <p class="text-sm text-fg-secondary">
      No projects registered yet. Once a project has runs, CI performance trends will appear here.
    </p>
  {:else}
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

    <div
      class={`grid gap-4 transition-opacity lg:grid-cols-2 ${isUpdating ? "opacity-60" : ""}`}
      aria-busy={isUpdating}
    >
      <TrendChart
        title="Run duration (p50 / p95)"
        subtitle={`Daily completed runs for ${perf.project.slug}`}
        dates={runDates}
        series={runSeries}
        unit="seconds"
        annotations={runAnnotations}
      />
      <TrendChart
        title="Queue wait (p50 / p95)"
        subtitle="Time from ready-to-run until a worker starts execution"
        dates={waitDates}
        series={waitSeries}
        unit="seconds"
        annotations={waitAnnotations}
      />
      <TrendChart
        title="Failure rate: infrastructure vs code"
        subtitle="Worker lost, timeouts, cache & HTTP errors separated from code failures"
        dates={failDates}
        series={failSeries}
        unit="percent"
        annotations={failAnnotations}
      />
      <TrendChart
        title="Flaky checks rate"
        subtitle="Checks that failed then passed on the same commit"
        dates={flakyDates}
        series={flakySeries}
        unit="percent"
        annotations={flakyAnnotations}
      />
    </div>

    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="text-lg font-semibold text-fg-primary">Checks</h2>
          <p class="text-xs text-fg-secondary">
            Job duration p50/p95, failure breakdown, and flaky commits per check (slowest first).
          </p>
        </div>
        {#if perf.checkDurationSeries.length > 0}
          <div class="flex flex-wrap gap-1.5">
            {#each perf.checkDurationSeries.slice(0, 8) as check (check.checkName)}
              <button
                type="button"
                onclick={() => {
                  selectedCheckName = check.checkName;
                }}
                class={`rounded-control border px-2.5 py-1 font-mono text-xs transition-colors ${
                  activeCheck?.checkName === check.checkName
                    ? "border-accent bg-accent/15 text-accent"
                    : "border-border-default bg-surface text-fg-secondary hover:text-fg-primary"
                }`}
              >
                {check.checkName}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      {#if activeCheck}
        <TrendChart
          title={`Job duration: ${activeCheck.checkName}`}
          subtitle="Daily p50 and p95 execution duration"
          dates={checkDates}
          series={checkSeries}
          unit="seconds"
          annotations={checkAnnotations}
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
                <th class="px-4 py-2.5">check</th>
                <th class="px-4 py-2.5">runs</th>
                <th class="px-4 py-2.5">p50</th>
                <th class="px-4 py-2.5">p95</th>
                <th class="px-4 py-2.5">infra fails</th>
                <th class="px-4 py-2.5">code fails</th>
                <th class="px-4 py-2.5">flaky</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border-subtle bg-surface">
              {#each perf.checkDurationSeries as check (check.checkName)}
                <tr class="hover:bg-surface-elevated/60">
                  <td class="px-4 py-2.5 font-mono font-medium text-fg-primary">
                    {check.checkName}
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
                        check.evaluatedCommits > 0
                          ? check.flakyCommits / check.evaluatedCommits
                          : 0,
                      )})
                    {:else}
                      0
                    {/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </div>

    <div class="space-y-4">
      <div>
        <h2 class="text-lg font-semibold text-fg-primary">Worker utilisation</h2>
        <p class="text-xs text-fg-secondary">
          Fraction of available worker slot-time spent executing jobs per machine.
        </p>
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
        />

        <div class="overflow-x-auto rounded-lg border border-border-default">
          <table class="w-full text-left text-sm">
            <thead
              class="bg-surface-elevated font-mono text-[11px] uppercase tracking-wider
                     text-fg-muted"
            >
              <tr>
                <th class="px-4 py-2.5">machine</th>
                <th class="px-4 py-2.5">status</th>
                <th class="px-4 py-2.5">slots</th>
                <th class="px-4 py-2.5">busy time</th>
                <th class="px-4 py-2.5">utilisation</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border-subtle bg-surface">
              {#each perf.workerUtilisation as worker (worker.workerId)}
                <tr class="hover:bg-surface-elevated/60">
                  <td class="px-4 py-2.5 font-mono font-semibold text-fg-primary">
                    {worker.workerName}
                  </td>
                  <td class="px-4 py-2.5">
                    <span
                      class={`rounded border px-2 py-0.5 font-mono text-xs ${workerStatusTone(
                        worker.status,
                      )}`}
                    >
                      {worker.status}
                    </span>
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
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </div>

    <div class="space-y-4">
      <div>
        <h2 class="text-lg font-semibold text-fg-primary">Tracked insights</h2>
        <p class="text-xs text-fg-secondary">
          Changes tracked against their baseline metric. Create one via
          <code class="font-mono text-fg-primary">garimpo admin insight create</code>.
        </p>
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
                    class="rounded-control border border-border-default bg-surface-subtle px-2
                           py-0.5 font-mono text-xs text-accent hover:border-accent"
                  >
                    #{insight.githubIssueNumber}
                  </a>
                {/if}
              </div>

              <p class="text-xs text-fg-secondary">{insight.action}</p>

              <div
                class="grid grid-cols-3 gap-2 rounded-lg border border-border-subtle
                       bg-surface-elevated/60 p-3 font-mono text-xs"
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
  {/if}
</section>
