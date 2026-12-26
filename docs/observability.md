# Observability

`garimpo` exports OpenTelemetry traces, logs, and metrics over OTLP/HTTP (`application/x-protobuf`, gzip-compressed) whenever `OTEL_EXPORTER_OTLP_ENDPOINT` (or a signal-specific `OTEL_EXPORTER_OTLP_*_ENDPOINT`) is configured. Metrics use cumulative temporality and export every `10s`.

## Metrics

Every metric exported by `garimpo` uses bounded-cardinality labels. Run IDs, commit SHAs, PR numbers, and GitHub delivery IDs are **never** attached as metric labels.

### Domain CI, Queue, Worker, and GitHub Metrics

All instruments below are created on the `garimpo` meter (`features::SERVICE_NAME`).

| OTel Name | Mimir Name (`dev lgtm`) | Type | Unit | Labels | Recorded Where |
| --- | --- | --- | --- | --- | --- |
| `garimpo.jobs` | `garimpo_jobs` | Gauge (`u64`) | `{job}` | `project.slug`, `check.name`, `job.state` | Leader-only periodic DB query (`10s`); previously non-zero series are zeroed when their count drops to `0` (capped at `1024` groups per tick). Leaves out the jobs of held runs. |
| `garimpo.runs` | `garimpo_runs` | Gauge (`u64`) | `{run}` | `project.slug`, `run.state` | Leader-only periodic DB query (`10s`) over unfinished runs; a series is zeroed when its count drops to `0`. |
| `garimpo.jobs.leases.overdue` | `garimpo_jobs_leases_overdue` | Gauge (`u64`) | `{job}` | *(none)* | Leader-only periodic DB query (`10s`); active jobs (`leased`, `running`, `stopping`) whose lease is more than `60s` past expiry. Also emits a `WARN` log while non-zero. |
| `garimpo.workers` | `garimpo_workers` | Gauge (`u64`) | `{worker}` | `worker.status` | Leader-only periodic DB query (`10s`); always emits all five statuses (`online`, `gated`, `offline`, `draining`, `revoked`). Workers disk-gated for more than `15m` also emit a `WARN` log and one fleet alert per episode on configured notification channels. |
| `garimpo.jobs.completed` | `garimpo_jobs_completed` | Counter (`u64`) | `{job}` | `project.slug`, `check.name`, `job.state`, `worker.name` *(optional)*, `failure.cause` *(optional)*, `job.retried` *(optional)* | Whenever a job transitions into a terminal state, and for each failed attempt that is [retried](worker.md#automatic-retries) (`complete_job`, `cancel_run`, `ingest_github_webhook` when a newer commit supersedes a queued run, `reap_stale`, `release_unstarted_lease`, `revoke_worker`, `tick_batch_scheduler`). |
| `garimpo.jobs.out_of_memory` | `garimpo_jobs_out_of_memory` | Counter (`u64`) | `{job}` | `worker.name`, `check.name` | For each job attempt whose worker says that the kernel killed its Nix daemon [for its memory](design/008-placement.md#step-7-723--implemented-the-memory-of-the-nix-daemon) (`complete_job`). |
| `garimpo.job.queue.wait` | `garimpo_job_queue_wait_{bucket,count,sum}` | Histogram (`f64`) | `s` | `project.slug`, `check.name`, `worker.name` | When a worker leases a queued job (`lease_job`), measuring `leased_at - queued_at`. |
| `garimpo.job.run.duration` | `garimpo_job_run_duration_{bucket,count,sum}` | Histogram (`f64`) | `s` | `project.slug`, `check.name`, `job.state`, `worker.name` *(optional)* | Whenever a job that reached `running` (`started_at IS NOT NULL`) transitions to a terminal state, measuring `finished_at - started_at`. |
| `garimpo.github.webhooks` | `garimpo_github_webhooks` | Counter (`u64`) | `{delivery}` | `webhook.result`, `project.slug` *(optional)* | On every GitHub webhook delivery handled by `/webhooks/github` (`ingest_github_webhook` and header validation), replayed from the delivery log, or recovered from GitHub. A missed delivery whose payload GitHub cannot return counts as `bad_request`. |
| `garimpo.github.webhooks.recovered` | `garimpo_github_webhooks_recovered` | Counter (`u64`) | `{delivery}` | `webhook.result`, `project.slug` *(optional)* | When the leader recovers a delivery that garimpo missed or answered with a 5xx. It also counts in `garimpo.github.webhooks`. |
| `garimpo.github.check_run.failures` | `garimpo_github_check_run_failures` | Counter (`u64`) | `{failure}` | `check_run.stage`, `project.slug` *(optional)*, `check.name` *(optional)* | When the outbox `ReportCheckRun` handler fails to load job context, call GitHub Checks API, or persist the Check Run ID. |
| `garimpo.github.pull_requests` | `garimpo_github_pull_requests` | Gauge (`u64`) | `{pull_request}` | `project.slug`, `pull_request.author`, `pull_request.state` | Leader-only periodic DB query (`10s`) over `project_pull_requests` for enabled, backfilled projects; per project, top 8 authors by total PRs plus `other`, emitting `open`, `merged`, and `closed`. |
| `garimpo.worker.nix.builds` | `garimpo_worker_nix_builds` | Counter (`u64`) | `{build}` | `worker.name`, `project.slug`, `nix.build.result` | When a worker completes a job (`CompleteJob`) and includes `stats.nix_builds` (built fresh vs served from cache). |
| `garimpo.worker.eval.cache` | `garimpo_worker_eval_cache` | Counter (`u64`) | `{derivation}` | `worker.name`, `project.slug`, `eval.cache.status` | When a worker completes a job (`CompleteJob`) and includes `stats.eval_cache_status`. |
| `garimpo.worker.phase.duration` | `garimpo_worker_phase_duration_{bucket,count,sum}` | Histogram (`f64`) | `s` | `worker.name`, `project.slug`, `worker.phase` | When a worker completes a job (`CompleteJob`) and reports phase durations (`checkout`, `eval`, `build`, `upload`). |
| `garimpo.worker.log.bytes_lost` | `garimpo_worker_log_bytes_lost` | Counter (`u64`) | `By` | `worker.name`, `project.slug` | When a worker completes a job (`CompleteJob`) and reports non-zero `stats.log_bytes_lost`. |
| `garimpo.worker.headroom.cores_free` | `garimpo_worker_headroom_cores_free` | ObservableGauge (`f64`) | `{core}` | `worker.name` | Leader-only periodic DB query (`10s`); fresh live free CPU cores per worker (omitted when stale `> 30s` or unknown). |
| `garimpo.worker.headroom.memory_available` | `garimpo_worker_headroom_memory_available` | ObservableGauge (`u64`) | `MiBy` | `worker.name` | Leader-only periodic DB query (`10s`); fresh live available memory in MiB against the tightest host/cgroup/Nix-daemon limit (omitted when stale or unknown). |
| `garimpo.worker.headroom.disk_free` | `garimpo_worker_headroom_disk_free` | ObservableGauge (`u64`) | `MiBy` | `worker.name`, `disk.mount` | Leader-only periodic DB query (`10s`); fresh free disk on `root` and `nix_store` (omitted when stale or unknown). |
| `garimpo.worker.headroom.owner_active` | `garimpo_worker_headroom_owner_active` | ObservableGauge (`u64`) | `{state}` | `worker.name` | Leader-only periodic DB query (`10s`); `1` when owner is active, `0` when away, for fresh reports. |
| `garimpo.worker.headroom.age` | `garimpo_worker_headroom_age` | ObservableGauge (`u64`) | `s` | `worker.name` | Leader-only periodic DB query (`10s`); seconds since last headroom report for non-revoked workers that have reported headroom. |
| `garimpo.job.peak_memory` | `garimpo_job_peak_memory_{bucket,count,sum}` | Histogram (`f64`) | `MiBy` | `project.slug`, `job.kind`, `worker.arch`, `worker.name` | On `CompleteJob` when the worker measured `stats.resources.peak_memory_mib` (no PR-controlled `check.name` label). |
| `garimpo.job.cpu_time` | `garimpo_job_cpu_time_{bucket,count,sum}` | Histogram (`f64`) | `s` | `project.slug`, `job.kind`, `worker.arch`, `worker.name` | On `CompleteJob` when the worker measured `stats.resources.cpu_time_ms` (no PR-controlled `check.name` label). |
| `garimpo.job.cpu_cores` | `garimpo_job_cpu_cores_{bucket,count,sum}` | Histogram (`f64`) | `{core}` | `project.slug`, `job.kind`, `worker.arch`, `worker.name` | On `CompleteJob` when the worker measured `stats.resources.cpu_cores_millicores` (no PR-controlled `check.name` label). |
| `garimpo.sentinel.sweeps` | `garimpo_sentinel_sweeps` | Counter (`u64`) | `{sweep}` | `sentinel.trigger`, `sentinel.result` | When a Sentinel sweep ends, or is refused because another runs or Sentinel is paused. |
| `garimpo.sentinel.probe.failures` | `garimpo_sentinel_probe_failures` | Counter (`u64`) | `{probe}` | *(none)* | When a finished sweep had probes that failed. |
| `garimpo.sentinel.budget.refusals` | `garimpo_sentinel_budget_refusals` | Counter (`u64`) | `{suggestion}` | `sentinel.budget` | When a finished sweep held a suggestion back because a budget was spent. A finding counts again in each sweep that holds it. |
| `garimpo.sentinel.github.writes` | `garimpo_sentinel_github_writes` | Counter (`u64`) | `{write}` | `sentinel.write`, `sentinel.result` | When the outbox delivers a write that a person filed, or gives up on it. Issues filed are `sentinel.write="open"` with `sentinel.result="written"`. |
| `garimpo.sentinel.findings` | `garimpo_sentinel_findings` | Gauge (`u64`) | `{finding}` | `sentinel.state` | Leader-only periodic DB query (`10s`); always emits all six states. |
| `garimpo.sentinel.suggestions.waiting` | `garimpo_sentinel_suggestions_waiting` | Gauge (`u64`) | `{suggestion}` | *(none)* | Leader-only periodic DB query (`10s`); suggestions that wait for a person. |
| `garimpo.sentinel.suggestions.last_day` | `garimpo_sentinel_suggestions_last_day` | Gauge (`u64`) | `{suggestion}` | *(none)* | Leader-only periodic DB query (`10s`); suggestions made in the last 24 hours and not withdrawn, which the daily budget counts. |
| `garimpo.sentinel.paused` | `garimpo_sentinel_paused` | Gauge (`u64`) | `{state}` | *(none)* | Leader-only periodic DB query (`10s`); `1` while Sentinel is paused, else `0`. |
| `garimpo.sentinel.outcomes` | `garimpo_sentinel_outcomes` | Gauge (`u64`) | `{finding}` | `sentinel.outcome` | Leader-only periodic DB query (`10s`) of the scorecard that the last hourly sweep stored; findings raised in the last 28 days. Absent until the first scorecard. |
| `garimpo.sentinel.precision` | `garimpo_sentinel_precision` | Gauge (`f64`) | `1` | *(none)* | Same scorecard; acted on / (acted on + dismissed + ignored). Absent while nothing is decided. |
| `garimpo.sentinel.time_to_action` | `garimpo_sentinel_time_to_action` | Gauge (`f64`) | `s` | *(none)* | Same scorecard; median time from raising a finding to acting on it. Absent while nobody acted. |
| `garimpo.sentinel.fixes` | `garimpo_sentinel_fixes` | Gauge (`u64`) | `{fix}` | `sentinel.fix` | Same scorecard; issues closed as completed in the last 28 days, by what happened to their signal. |

> Note: Mimir's OTLP endpoint in `dev lgtm` translates dots to underscores without adding `_total` or `_seconds` suffixes (for example, `garimpo_jobs_completed` and `garimpo_job_queue_wait_bucket`). Collectors or Prometheus backends configured with OTel suffix translation will append `_total` to counters, `_seconds` to durations and `_ratio` to gauges with the unit `1`.

### Delivery Gauges

The leader reads these from Postgres once a minute, and they stop when it stops leading. The
[Sentinel probes](design/007-sentinel.md#the-homelab-probes) of the homelab read them.

| OTel Name | Mimir Name (`dev lgtm`) | Type | Unit | Labels | Value |
| --- | --- | --- | --- | --- | --- |
| `garimpo.job.running.duration` | `garimpo_job_running_duration` | ObservableGauge (`f64`) | `s` | `project.slug`, `check.name` | How long the oldest running job of a check has run, once that is 10 minutes. Leaves out fuzz and mutation jobs. |
| `garimpo.job.running.p95` | `garimpo_job_running_p95` | ObservableGauge (`f64`) | `s` | `project.slug`, `check.name` | The p95 of the last 100 uncached successes of that check in 30 days. Only next to `garimpo.job.running.duration`, and only from 5 successes. |
| `garimpo.job.queued.oldest` | `garimpo_job_queued_oldest` | ObservableGauge (`f64`) | `s` | `project.slug`, `job.lane` | How long the job that has waited longest has been ready: its needs are met and its run isn't held. Leaves out fuzz and mutation jobs. |
| `garimpo.job.network_failures` | `garimpo_job_network_failures` | ObservableGauge (`f64`) | `{job}` | `project.slug` | Jobs of the last 24 hours that failed on the network. |
| `garimpo.deploy.last.duration` | `garimpo_deploy_last_duration` | ObservableGauge (`f64`) | `s` | `project.slug`, `check.name` | How long the last finished deploy of the default branch ran, within 7 days. A deploy is a step with secrets on a push. |
| `garimpo.deploy.last.failed` | `garimpo_deploy_last_failed` | ObservableGauge (`f64`) | `{deploy}` | `project.slug`, `check.name` | `1` when that deploy failed and `0` when it worked. A cancelled deploy doesn't count. |
| `garimpo.schedule.failing_slots` | `garimpo_schedule_failing_slots` | ObservableGauge (`f64`) | `{slot}` | `project.slug`, `job.kind` | Latest slots in a row that failed or didn't run, within 28 days. The highest of the project's schedules. |
| `garimpo.worker.unavailable` | `garimpo_worker_unavailable` | ObservableGauge (`f64`) | `s` | `worker.name`, `worker.status`, `worker.gate` | How long a worker has been offline or gated. |
| `garimpo.worker.build.behind` | `garimpo_worker_build_behind` | ObservableGauge (`f64`) | `s` | `worker.name` | `0` on the newest build, or how long ago a worker first reported a newer one. Leaves out offline workers. |

A worker's build is a hash of the sources that it was built from (`nix/worker-build.nix`, and
`workerBuild` in `nix/files.nix`), so two machines with the same sources report the same build on any
platform. Only the crates that the worker is made of count, without their tests. A worker built
without Nix reports none.

The homelab's Mimir adds the unit to a name, so `garimpo.job.queued.oldest` is
`garimpo_job_queued_oldest_seconds` there.

#### Label Reference

| Label | Bounded Values / Source | Present On |
| --- | --- | --- |
| `project.slug` | Registered project slug (`projects.slug`, e.g. `garimpo`). Omitted on `garimpo.github.webhooks` when no registered project matched (invalid signature, malformed request, duplicate, ignored, unregistered repo, or DB error), and on `garimpo.github.check_run.failures` if DB context lookup failed. | `garimpo.jobs`, `garimpo.runs`, `garimpo.jobs.completed`, `garimpo.job.queue.wait`, `garimpo.job.run.duration`, `garimpo.github.webhooks`, `garimpo.github.webhooks.recovered`, `garimpo.github.check_run.failures`, `garimpo.github.pull_requests`, `garimpo.worker.nix.builds`, `garimpo.worker.eval.cache`, `garimpo.worker.phase.duration`, `garimpo.worker.log.bytes_lost`, `garimpo.job.running.duration`, `garimpo.job.running.p95`, `garimpo.job.queued.oldest`, `garimpo.job.network_failures`, `garimpo.deploy.last.duration`, `garimpo.deploy.last.failed`, `garimpo.schedule.failing_slots` |
| `run.state` | Unfinished run state (`runs.state`): `held`, `pending`, `waiting`, `running`. | `garimpo.runs` |
| `check.name` | Job / check name (`jobs.name`, e.g. `nix-flake-check`, `clippy`). Omitted on `garimpo.github.check_run.failures` if DB context lookup failed. | `garimpo.jobs`, `garimpo.jobs.completed`, `garimpo.jobs.out_of_memory`, `garimpo.job.queue.wait`, `garimpo.job.run.duration`, `garimpo.github.check_run.failures`, `garimpo.job.running.duration`, `garimpo.job.running.p95`, `garimpo.deploy.last.duration`, `garimpo.deploy.last.failed` |
| `worker.name` | Enrolled worker name (`workers.name`, e.g. `homelab-2`). Omitted on `garimpo.jobs.completed` and `garimpo.job.run.duration` when no worker was assigned (for example, a job cancelled while queued or cascade-cancelled). | `garimpo.jobs.completed`, `garimpo.jobs.out_of_memory`, `garimpo.job.queue.wait`, `garimpo.job.run.duration`, `garimpo.worker.nix.builds`, `garimpo.worker.eval.cache`, `garimpo.worker.phase.duration`, `garimpo.worker.log.bytes_lost`, `garimpo.worker.unavailable`, `garimpo.worker.build.behind` |
| `job.state` | Job state enum (`jobs.state`): non-terminal (`queued`, `leased`, `running`, `stopping`) and terminal (`succeeded`, `failed`, `cancelled`, `timed_out`, `worker_lost`, `crashed`, `incomplete`, `preempted`). `garimpo.jobs.completed` and `garimpo.job.run.duration` only emit terminal states. | `garimpo.jobs`, `garimpo.jobs.completed`, `garimpo.job.run.duration` |
| `failure.cause` | [Why the job failed](ci-insights.md#why-jobs-failed) (`jobs.failure_cause`): `code`, `deploy`, `infrastructure`, `network`, `timeout`, `unknown`, `dependency`. Omitted when the job didn't fail. | `garimpo.jobs.completed` |
| `job.retried` | Why a failed attempt ran again: `automatic` (because of its cause) or `setting` (its `retries` or `max_attempts`). `job.state` is then the state that the attempt would have ended in. Omitted for the last attempt, so a query for finished jobs needs `job_retried=""`. | `garimpo.jobs.completed` |
| `worker.status` | Worker status enum (`workers.status`): `online`, `gated`, `offline`, `draining`, `revoked`. | `garimpo.workers`, `garimpo.worker.unavailable` |
| `webhook.result` | Delivery disposition: `accepted`, `deduplicated`, `duplicate`, `ignored`, `rejected`, `invalid_signature`, `bad_request`, `error`. | `garimpo.github.webhooks`, `garimpo.github.webhooks.recovered` |
| `check_run.stage` | Check Run report stage: `queued`, `in_progress`, `completed`. | `garimpo.github.check_run.failures` |
| `nix.build.result` | Nix build cache outcome: `built` (executed on worker) or `cached` (served from cache). | `garimpo.worker.nix.builds` |
| `eval.cache.status` | `nix-eval-jobs` derivation cache status: `local`, `cached`, `not_built`, `unknown`. | `garimpo.worker.eval.cache` |
| `job.lane` | `deploy` for jobs that get secrets, which the deploy worker runs one at a time, or `build` for the others. | `garimpo.job.queued.oldest` |
| `worker.gate` | What holds a gated worker back (`workers.gate_kind`), or `none` for an offline worker. | `garimpo.worker.unavailable` |
| `worker.phase` | `checkout`, `eval`, `build`, `upload` | `garimpo.worker.phase.duration` |
| `pull_request.author` | GitHub login of the pull request author (or `ghost` for deleted accounts), bounded per project to the 8 authors with the most pull requests across all states (ties broken alphabetically), with all remaining authors summed under `other`. | `garimpo.github.pull_requests` |
| `pull_request.state` | Pull request state: `open` (open now), `merged` (merged, all time), or `closed` (closed without a merge, all time). | `garimpo.github.pull_requests` |
| `disk.mount` | Headroom disk mount enum: `root` or `nix_store`. | `garimpo.worker.headroom.disk_free` |
| `job.kind` | Job kind enum: `nix_eval`, `nix_build`, `step`, `fuzz`, `mutation`. | `garimpo.job.peak_memory`, `garimpo.job.cpu_time`, `garimpo.job.cpu_cores`, `garimpo.schedule.failing_slots` |
| `worker.arch` | Required worker architecture enum: `x86_64`, `aarch64`, `i686`. | `garimpo.job.peak_memory`, `garimpo.job.cpu_time`, `garimpo.job.cpu_cores` |
| `sentinel.trigger` | What started the sweep: `schedule` or `person`. | `garimpo.sentinel.sweeps` |
| `sentinel.result` | Sweeps: `finished`, `paused`, `already_running`, `timed_out`, `failed`. Writes: `written`, `refused`. | `garimpo.sentinel.sweeps`, `garimpo.sentinel.github.writes` |
| `sentinel.budget` | The spent budget: `hour`, `day`, `repository_hour`, `repository_day`. | `garimpo.sentinel.budget.refusals` |
| `sentinel.write` | `open`, `comment`, `reopen`, `quiet`. | `garimpo.sentinel.github.writes` |
| `sentinel.state` | Finding state: `held`, `open`, `quiet`, `closed_completed`, `closed_not_planned`, `muted`. | `garimpo.sentinel.findings` |
| `sentinel.outcome` | What people did with a finding: `acted`, `dismissed`, `ignored`, `undecided`. | `garimpo.sentinel.outcomes` |
| `sentinel.fix` | The signal after a fix: `gone`, `reduced`, `unchanged`, `too_early`, `unknown`. | `garimpo.sentinel.fixes` |

[`dashboards/sentinel.json`](dashboards/sentinel.json) is a Grafana dashboard of the Sentinel
metrics. Import it and choose the Mimir data source.

#### Time Held, Waiting and Running

Postgres keeps three totals for each run and updates them when the run changes state:

- `runs.held_micros`: time waiting for a person.
- `runs.waiting_micros`: time in `pending` or `waiting`, with no job on a worker.
- `runs.running_micros`: time with at least one job leased, running or stopping.

An unfinished run is also in its current state since `runs.state_since`, which the totals don't
include yet. The time between a run's end and its rerun counts nowhere.

`/performance` shows push to result per day, with waiting and running apart, and people apart from
bots. It leaves out held time. A dashboard that reads Postgres, such as Metabase, can use:

```sql
SELECT
  date_trunc('day', r.created_at) AS day,
  r.released_at IS NULL
    AND (r.pr_sender_is_bot IS TRUE OR r.actor LIKE '%[bot]') AS bot,
  count(*) AS runs,
  percentile_cont(0.5) WITHIN GROUP (ORDER BY r.waiting_micros / 1e6) AS waiting_p50_seconds,
  percentile_cont(0.5) WITHIN GROUP (ORDER BY r.running_micros / 1e6) AS running_p50_seconds,
  percentile_cont(0.95) WITHIN GROUP (
    ORDER BY (r.waiting_micros + r.running_micros) / 1e6
  ) AS result_p95_seconds
FROM runs AS r
WHERE r.trigger_event IN ('push', 'pull_request')
  AND r.state IN ('succeeded', 'failed')
GROUP BY 1, 2
ORDER BY 1, 2;
```

A run that a person started counts as a person's run.

#### Pull Request Gauge Sync and GitHub API Budget

Only the leader syncs and exports `garimpo.github.pull_requests`. Pull requests are stored in
Postgres (`project_pull_requests` and `project_pull_request_syncs`), so restarts export the
persisted counts immediately without dropping to zero or re-fetching history.

- **Initial backfill (once per project):** The leader paginates
  `GET /repos/{owner}/{repo}/pulls?state=all&sort=updated&direction=desc&per_page=100` using a
  repo-scoped `pull_requests: read` token (`ceil(total_prs / 100)` calls, capped at `100` pages /
  `10,000` pull requests). A project is exported only after its backfill succeeds, so the first
  export includes full history.
- **Webhook updates (`0` API calls):** Every signed `pull_request` webhook delivery for a
  registered project updates `project_pull_requests` in the same transaction without changing CI
  routing, priority, or check reporting, so opens, merges, and closes appear on the next `10s`
  gauge tick.
- **Periodic reconcile (every `4m`, checked every `1m`):** After backfill, each refresh requests
  `GET /repos/{owner}/{repo}/pulls?state=all&sort=updated&direction=desc&per_page=100` and stops as
  soon as it passes the previous watermark minus a `5m` overlap. In steady state (fewer than `100`
  pull requests updated since the last refresh), a refresh makes **1 API call per project** (plus
  at most `1` token-mint call every `50m` when the cached repo token expires), capped at **`10`
  pages per project per refresh**.
- **Failure handling:** When GitHub refuses or cannot be reached, the leader logs a `WARN` naming
  the project and error and leaves the stored rows untouched. The last known numbers keep
  exporting and are not zeroed.

The `upload` phase measures time spent on log upload RPCs. Cache uploads run before job
completion under the active lease. The worker logs `elapsed_ms` after a successful upload.

#### Histogram Buckets

- `garimpo.job.queue.wait` (seconds): `[0.1, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0]`
- `garimpo.job.run.duration` (seconds): `[1.0, 5.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0, 1800.0, 3600.0, 7200.0, 14400.0]`
- `garimpo.worker.phase.duration` (seconds): `[0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0, 14400.0]`
- `garimpo.job.peak_memory` (MiB): `[16.0, 32.0, 64.0, 128.0, 256.0, 512.0, 1024.0, 2048.0, 4096.0, 8192.0, 16384.0, 32768.0, 65536.0]`
- `garimpo.job.cpu_time` (seconds): `[0.1, 0.5, 1.0, 5.0, 15.0, 30.0, 60.0, 180.0, 600.0, 1800.0, 3600.0, 14400.0]`
- `garimpo.job.cpu_cores` (cores): `[0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0]`

### Existing Infrastructure Metrics

For completeness, the server also exports these infrastructure instruments:

| OTel Name | Meter | Type | Unit | Labels |
| --- | --- | --- | --- | --- |
| `garimpo.outbox` | `garimpo` | Gauge (`u64`) | `{message}` | `message.state`, `message.address` |
| `garimpo.outbox.created` | `garimpo` | Counter (`u64`) | `{message}` | `message.address` |
| `garimpo.outbox.processed` | `garimpo` | Counter (`u64`) | `{message}` | `message.outcome`, `message.address` |
| `admin.logs.unanswered` | `garimpo` | Counter (`u64`) | `{request}` | *(none)* |
| `http.server.request.duration` | `telemetry` | Histogram (`f64`) | `s` | `http.request.method`, `http.route` *(optional)*, `http.response.status_code`, `url.scheme`, `error.type` *(optional)* |
| `rpc.server.call.duration` | `telemetry` | Histogram (`f64`) | `s` | `rpc.system.name`, `rpc.method`, `rpc.response.status_code`, `error.type` *(optional)* |
| `db.client.connection.count` | `database` | ObservableUpDownCounter (`i64`) | `{connection}` | `db.client.connection.state`, `db.client.connection.pool.name` |
| `db.client.connection.wait_time` | `database` | Histogram (`f64`) | `s` | `db.client.connection.pool.name` |
| `db.client.operation.duration` | `database` | Histogram (`f64`) | `s` | `db.system.name`, `db.operation.name`, `error.type` *(optional)* |
| `db.transaction.serialization_failures` | `database` | Counter (`u64`) | `{attempt}` | `db.transaction.mode` |
| `db.transaction.exhausted` | `database` | Counter (`u64`) | `{transaction}` | `db.transaction.mode` |

`garimpo.outbox.created` counts a message once the transaction that sent it commits.
`garimpo.outbox.processed` counts it once it is `handled`, `dead` or `expired`, not each failed try.
A message that was handled but couldn't be deleted isn't counted yet: it is delivered again, and
counts when it ends. A dead message that is revived counts again when it ends.

Neither counts a message when the answer to its commit is lost, as the commit may have failed.
`garimpo admin` commands export no metrics, so `garimpo.outbox.created` misses what
`garimpo admin sentinel file` sends, and `garimpo.outbox.processed` still counts it.

Every database transaction that fails with a serialization failure (`40001`) or a deadlock
(`40P01`) is retried, up to 10 attempts, after a jittered pause that doubles from 10 ms to 500 ms
and adds at most 4.26 s in all. `db.transaction.serialization_failures` counts both, and
`error.type` tells them apart as `serialization_failure` and `deadlock_detected`. After the last
attempt, or when a statement times out on a lock, the client gets `503` or `ABORTED`. A lock timeout
during the `COMMIT` leaves its outcome unknown, so the client gets `500` or `UNKNOWN`. The sweep for
missed webhooks delivers a GitHub webhook again after either answer.

`garimpo admin worker update` and `garimpo admin worker revoke` have no client that tries again, so
they try up to 5 times when the worker's row stays locked. Each `LeaseJob` locks that row, and a busy
worker has many of them in line.

### UploadNar

The existing `rpc.server.call.duration` histogram keeps its labels and finite buckets through
10 seconds and adds 15, 30, 60 and 120 seconds. The HTTP histogram is unchanged.

The queries below use the local `dev lgtm` names. For the Grafana dashboard backed by
the Prometheus exporter with unit suffixes enabled, use these series instead and add
`job="garimpo/garimpo"` to each selector to isolate the server.

| Measurement | Series with unit suffixes |
| --- | --- |
| RPC latency | `rpc_server_call_duration_seconds_bucket` |
| Upload phases | `garimpo_nar_upload_duration_seconds_bucket` |
| Effective throughput | `garimpo_nar_upload_throughput_bytes_per_second_bucket` |

For p99 RPC latency in seconds, including setup, authorization and publication, use

```promql
histogram_quantile(0.99, sum by (le) (
  rate(rpc_server_call_duration_bucket{rpc_method="garimpo.v1.WorkerService/UploadNar"}[6h])
))
```

The `garimpo` meter records two histograms once the server successfully records the narinfo.
An upload that transfers bytes and loses a publication race counts, even if its response says
`AlreadyPresent`. A cache hit before transfer and any failed upload produce no upload samples.
Use the RPC histogram grouped by `rpc_response_status_code` to investigate failures.

`garimpo.nar.upload.duration` measures seconds per upload with a single label, `upload.phase`
(`upload_phase` in Mimir). Each phase gets one observation per upload.

| Phase | Measured work |
| --- | --- |
| `transfer` | Wall time from the chunk loop's start through sending the finish marker. |
| `receive` | Total time awaiting and decoding stream messages, including end of stream. |
| `backpressure` | Total time sending chunks and finish to the bounded writer channel. |
| `storage` | Temp file setup, writes, compressed SHA-256, `sync_all` and close. |
| `verify` | Inline zstd decode during chunk writes, frame completion, size and uncompressed SHA-256. |

Do not add the phases. Transfer includes receive, backpressure and handler validation.
Backpressure includes send overhead and scheduling delays even when the channel has room.
Storage and verify exclude waits for chunks and overlap transfer during chunk ingestion;
final hash checks complete before `sync_all`.
Store locking, final placement and database work appear only in the overall RPC time.
To compare p99 seconds by phase, use

```promql
histogram_quantile(0.99, sum by (le, upload_phase) (
  rate(garimpo_nar_upload_duration_bucket[6h])
))
```

`garimpo.nar.upload.throughput` has no labels. It divides actual compressed bytes by transfer
seconds (`By/s`), skipping the rate if the clock reports zero elapsed time. A slow writer can
reduce this rate by blocking sends. The buckets double from 64 KiB/s to 4 GiB/s.
For median effective throughput in MiB/s, use

```promql
histogram_quantile(0.5, sum by (le) (
  rate(garimpo_nar_upload_throughput_bucket[6h])
)) / 1048576
```

## Viewing Locally with `dev lgtm`

1. Start the local LGTM stack (Loki, Tempo, Mimir, Alloy, Grafana):

   ```sh
   dev lgtm
   ```

2. Point the server at Alloy's OTLP HTTP endpoint in `.env.override` (or the environment) and run `garimpo`:

   ```sh
   OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318
   ```

   ```sh
   dev run
   ```

3. Open Grafana at <http://127.0.0.1:3000> -> **Explore** -> **Mimir** and query any of the PromQL series above (for example, `garimpo_jobs`, `garimpo_jobs_leases_overdue`, `garimpo_workers`, `garimpo_jobs_completed`, `garimpo_job_queue_wait_bucket`, `garimpo_job_run_duration_bucket`, `garimpo_github_webhooks`, `garimpo_github_check_run_failures`).

## Data Sources

A signed-in admin connects a Grafana under **Data sources** (`/data-sources`), with no deployment
change. Project probes then read its Loki, Prometheus (or Mimir) and Tempo datasources, which
garimpo calls **feeds**.

1. **Create a token.** In Grafana, add a service account with the **Viewer** role and create a
   token for it. garimpo warns when a token can do more than read.
2. **Connect.** Paste the Grafana URL and the token. garimpo first checks that the URL answers as
   a Grafana, without the token, then lists the datasources. An unreachable host, a redirect,
   something other than Grafana, a refused token and a token that sees no usable feed each show
   their own error, and nothing is saved.
3. **Map the project.** On the project's observability page, choose feeds and **Suggest scope**.
   garimpo proposes the services named like the project's slug (for `elo`: `elo`, `elo-signet`,
   `elo-testnet4`). Nothing is saved until a person saves the scope.
4. **Add a probe** and choose its feed. Metrics need a Prometheus feed, logs a Loki feed, and
   traces a Tempo or Prometheus feed. The next sweep runs it.
5. **Or ask for probes.** With [analysis turned on](analyst.md#opt-in) and a runner paired,
   **Propose probes** asks an agent for some, and you
   [accept, edit or reject](analyst.md#proposed-probes) each one.

Rules garimpo keeps:

- The token is sealed in Postgres, bound to its own row. No page, API answer, log line or trace
  shows it. To change it, paste a new one. To change the URL, connect a new data source.
- Requests go only to the host of the base URL, with a timeout and a size limit. Redirects are
  never followed.
- The URL must use `https`. Plain `http` is an explicit choice for a private or in-cluster host,
  and garimpo refuses it when the name resolves to a public address.
- A data source that probes use can't be disconnected. The error names the probes.
- garimpo keeps at most 64 feeds of one Grafana: first those that probes use, then those it
  already knows.
- A datasource that disappears from Grafana is marked missing at the next check. Its probes stay.

### Analyst Queries

An MCP token of scope `analyst` reads the signals of one project through this Grafana: see
[Signal Tools](mcp.md#signal-tools-analyst-scope-only). The project's saved scope decides what it
can read. garimpo parses every query and writes the scoped one itself, so a query that it doesn't
fully understand is refused.

| Signal | Scope added | What the caller writes |
| --- | --- | --- |
| Logs | The scope's Loki selector, or `namespace` and `service_name` from the scope | A pipeline, after the selector |
| Metrics | A `job` matcher in every selector | PromQL |
| Traces | `resource.service.name` is the scope's Tempo service, or one of its services | A condition on one span |

For metrics, `job` must be a service of the project, alone or after a `/` and the project's slug,
its namespace, or one of its services (for `elo`: `elo`, `elo-signet`, `elo/elo-signet`). Series
with any other `job`, or with none, stay out of reach.

Refused queries:

- **PromQL:** comments, the `@` modifier, negative offsets, unknown functions, labels starting with
  `__` other than `__name__`, over 16 selectors, over 2 nested subqueries, a subquery with over
  11000 points across the window and its own range, and ranges or offsets reaching over 14 days
  back.
- **LogQL:** a stream selector, a metric query, and the stages `line_format`, `label_format`,
  `unwrap`, `drop`, `keep` and `distinct`.
- **TraceQL:** braces, pipelines, and fields that aren't the span's own, such as `rootServiceName`
  and `parent.*`.

Limits to know about:

- Widening a project's scope widens what its analyst tokens can read, at once.
- Traces are matched by service name alone. Two projects that share a service name see each
  other's spans.
- Secrets of known shapes are replaced by `[REDACTED]` in signal results. This catches accidents
  and isn't a boundary: a secret of an unknown shape passes. `job_log` is redacted the same way for
  `analyst` tokens, and not for `read` and `write` ones.
