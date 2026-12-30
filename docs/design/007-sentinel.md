# Sentinel: Watch the Homelab, Suggest the Work

Records how `garimpo` keeps an eye on the systems it watches through Grafana, and how it turns
what it sees into tracked GitHub issues. The pure rules live in the `sentinel`
crate; the calls to Grafana and GitHub live in the root `garimpo` crate.

`garimpo` already finds bugs on purpose (fuzzing, mutation testing). Sentinel finds them by
accident: a metric crossing a line, a service that starts logging errors, a Grafana alert that
keeps firing. Both end the same way: a tracked, deduplicated, actionable issue in the right repo.

**Sentinel never acts on its own.** Sweeps run on a schedule and store **suggestions**. Nothing is
filed, commented, reopened or closed on GitHub until a person presses the button on a suggestion.

## 1. The Loop

```text
 observe ──▶ detect ──▶ triage ──▶ suggest ──▶ person ──▶ learn
 Grafana     findings   plan       stored,     files it,   humans close issues;
 (Mimir,     with a     against    and shown   snoozes     "not planned" mutes,
 Loki,       stable     the        in the      or mutes    "completed" + recurrence
 alerts)     print      ledger     inbox                   suggests a reopen
```

1. **Observe.** Each sweep asks Grafana a fixed set of configured questions (**probes**).
2. **Detect.** Pure rules turn the answers into **findings**, each with a stable **fingerprint**.
3. **Triage.** A pure planner compares the findings with the **ledger** (what is already tracked)
   under a **policy** (mutes, snoozes, severity floor, budgets) and emits a **plan**.
4. **Suggest.** Each opening, comment, reopening or closing in the plan becomes a suggestion that
   holds the exact text for GitHub. A finding has one waiting suggestion at most.
5. **Act.** A person reads the text in the inbox and files it, or runs `garimpo admin sentinel
   file <fingerprint>`. The outbox then delivers it.
6. **Learn.** How an issue is closed changes what Sentinel does next time. Sentinel also measures
   what people do with its suggestions, and suggests changes to its own rules (§6).

## 2. Observe: Probes

Sentinel reads external telemetry from **Grafana** with one URL and one read-only service-account
token. Mimir and Loki are reached through Grafana's datasource proxy
(`/api/datasources/proxy/uid/<uid>/...`) and alert state through Grafana's Alertmanager API, so
adding a datasource never adds a credential.

| Probe kind | Question asked | Grafana API |
| --- | --- | --- |
| `metric` | Which series of this PromQL or LogQL breach a threshold right now? | `api/v1/query` (instant), or the same of Loki |
| `logs` | Which services log more errors than their own baseline? | Loki `query` + `query_range` |
| `alerts` | Which Grafana alerts fire, unsilenced? | `alertmanager/grafana/api/v2/alerts` |

### Schedule

The server sweeps every 5 minutes. A sweep reads the metrics, the alerts, and the logs with a
window under an hour. Signals that move slowly wait for one sweep an hour: logs with a window of an
hour or more, crashes, mutants, repeated failures, flaky tests and the weekly digest. A sweep started
by a person reads everything.
A finding of a probe that the sweep skipped keeps its state, and doesn't count as absent.

### Metric Probes

A metric probe is a query, a comparison (`>`, `>=`, `<`, `<=`) and a threshold. The query is either
`promql`, or `logql` that counts log lines. Every returned series that breaches is one signal.
`identity_labels` name the labels that tell two series apart (and enter the fingerprint);
`subject_label` names the label that routes it.

Sentinel is stateless between sweeps, so **duration lives in the query**: write
`min_over_time(x[30m]) > 0.9`, not "`x > 0.9` for 30 minutes". A metric that exists only while
something is wrong needs `count_over_time(x[30m:1m]) >= 30` instead, because one sample already
satisfies `min_over_time`.

### Log Probes

A log probe watches a Loki stream selector (e.g. `{namespace="default"}`) for lines whose
`detected_level` is one of `levels` (default `error`, `critical`, `fatal`), per `subject_label`
(default `service_name`). A line that contains one of the texts in `exclude` doesn't count, so
known noise neither fires the probe nor hides a real error behind a high baseline:

1. **Volume.** One metric query counts error lines per subject over `window`; a second counts them
   over the same window `baseline_offset` earlier.
2. **Verdict.** A subject is flagged when `current >= min_count` and either it had no errors in the
   baseline (**new**) or `current >= spike_ratio * baseline` (**spike**).
3. **Evidence.** For each flagged subject Sentinel reads up to `sample_lines` recent error lines
   and **templates** them: strip ANSI escapes and leading timestamps, then mask numbers (so IP
   addresses, ports and durations too), hex, UUIDs and long random identifiers, so
   `latency=171521 ms` and `latency=30001 ms` become one template `latency=<num> ms`. Quoted text
   is kept: in most logs it *is* the error message. The issue shows the top templates
   with counts; it never needs the raw lines.

The fingerprint of a log finding is `(probe, subject)`, not the template: a service that changes
which error dominates is the same open problem, and a stable fingerprint is what keeps Sentinel
from filing the same incident twice.

### Alert Probes

An alert probe lists Grafana-managed alerts that are active, not silenced and not inhibited,
optionally filtered by label matchers and by `min_active_minutes` (how long the alert has been
firing, from `startsAt`). `exclude` lists label values whose alerts are left out, such as the names
of alerts that another probe covers. Grafana already did the detection; Sentinel only adds the
tracking.
The fingerprint is `(probe, alertname, identity labels)`.

### The Homelab Probes

`examples/sentinel-homelab.toml` holds the probes of the homelab. They cover what broke on
2026-12-21 and 2026-12-22 and nobody was told about
([#591](https://github.com/lorenzolfm/garimpo/issues/591)). Each probe's `runbook` says where to
look first, and the issue shows it.

**Cluster**

| Probe | Fires when | What it means and what to do |
| --- | --- | --- |
| `stuck-containers` | A container waited for one reason for 20 of the last 30 minutes. | A missing secret, a wrong image or a crash loop. Read the pod's events, then the logs of the previous container. |
| `container-restarts` | 3 restarts in an hour. | The app crashes or fails its liveness probe. Read the previous container's logs and exit code. |
| `container-oom` | The kernel killed a process of the container in the last hour. | The memory limit is too low or the app leaks. Compare the working set with the limit. |
| `pods-pending` | A pod was pending for 15 minutes, for a reason that `stuck-containers` doesn't report. | No node has what it asks for. Free that resource or lower the request. |
| `node-disk-low` | Under 18% of `/` or `/mnt/hdd` is free. | Under 15% of `/`, the kubelet deletes images and evicts pods. Find what grew, usually the CI store. |
| `node-disk-filling` | At the pace of the last 6 hours, `/` reaches 15% free, or `/mnt/hdd` is full, within a day. | The same as above, with hours left. |
| `node-pressure` | The kubelet reported disk, memory or PID pressure in the last 10 minutes. | Pods are being evicted now. Free the resource. Evicted pods come back on their own. |
| `node-memory-low` | At most 10% of a node's memory was available for 10 minutes. | Pods get evicted next. Lower a limit or move a job. |
| `argocd-out-of-sync` | An application was out of sync for 20 minutes. | What was merged isn't what runs. Read the last sync error. |
| `argocd-unhealthy` | An application was degraded, missing or unknown for 15 minutes. | A resource of it doesn't work. `root` is left out, because it only repeats its children. |
| `postgres-connections` | 80% of the shared Postgres connections were in use for 5 minutes. | At 100% every app fails to connect. Find the app that holds them. |
| `postgres-growth` | A database grew 5 GiB in a day. | A table lost its retention, or something writes in a loop. |
| `grafana-alerts` | A Grafana alert fired for 15 minutes. | Read the alert. `exclude` leaves out the alerts that a probe here covers, so one problem makes one issue. |

**Apps**

| Probe | Fires when | What it means and what to do |
| --- | --- | --- |
| `error-logs` | An app logged at least 20 errors in an hour, and none or a quarter of that a day before. | Something new breaks. Line the first error up with deploys. Put known noise in `exclude`, or mute the app. |
| `database-conflicts` | A serialization failure, a lock timeout or a deadlock reached a client in 15 minutes. | The app doesn't retry the transaction, or holds a lock too long. Find the request in the log line. |
| `http-server-errors` | 5% of an app's requests, and at least 5, failed with a 5xx in 15 minutes. Health checks don't count. | Group the metric by `http_route` to find the route. |
| `public-site-unreachable` | The tunnel couldn't reach a site's service 10 times in 15 minutes. | The site is down for everyone. Check that a pod is ready behind the service. |
| `public-sites-server-errors` | The public sites answered 20 requests with a 5xx in 15 minutes. | The tunnel doesn't say which site. Compare the two probes above. |

**CI and delivery**

These read the [delivery gauges](../observability.md#delivery-gauges) of the server.

| Probe | Fires when | What it means and what to do |
| --- | --- | --- |
| `garimpo-job-overrunning` | A job ran for 3 times the p95 of its check, and for at least 10 minutes. | It hangs and holds a worker slot. Read the end of its log and cancel it. A check needs 5 uncached successes in 30 days to have a p95. |
| `garimpo-queue-wait` | A job that is ready waited an hour for a worker. | No worker that can run it is online, open and free. `/machines` shows why. |
| `garimpo-jobs-stuck-queued` | Jobs were queued for 15 minutes and no job ran at all. | The workers or the scheduler stopped. |
| `garimpo-job-failures` | 3 jobs of a project were lost, crashed or timed out in an hour. | The worker or the runner breaks, not the project's code. |
| `garimpo-out-of-memory` | The kernel killed the Nix daemon of a worker for its memory in the last hour. | Every build in it died. A job used more than its expected size, so compare the sizes of the jobs that ran together with the worker's room. |
| `garimpo-deploy-waiting` | A deploy that is ready waited 10 minutes. | Deploys run one at a time, so another one is slow. |
| `garimpo-deploy-slow` | The last deploy of a project took 10 minutes. | It builds what an earlier job should have cached, and holds up every other deploy. |
| `garimpo-deploy-failed` | The last deploy of a default branch failed. | What was merged isn't live. Rerun it after a network failure. |
| `garimpo-network-failures` | 3 jobs in a day failed on the network. | GitHub, a registry or the worker's network is unreliable. Make the step retry. |
| `garimpo-schedule-failing` | The last fuzz or mutation slot of a schedule failed or didn't run, for example because no worker took it before the slot ended. | Nobody watches these runs. A crash that fuzzing found isn't a failure, and a slot that a person cancelled doesn't count. |
| `garimpo-no-online-workers` | No worker was online for 15 minutes. | Nothing is built or deployed. |
| `garimpo-worker-offline` | A `homelab-*` worker was offline for 15 minutes, or another one for 3 days. | Read the worker's logs on that machine. Revoke a worker that is gone. |
| `garimpo-worker-held-back` | A worker took no job for 30 minutes for lack of disk or memory. | Free it. Jobs that only this worker can run wait. |
| `garimpo-worker-build-behind` | Another worker has run a newer build for 2 days. | Update the machine. `garimpo-worker --version` prints its build. |
| `garimpo-outbox-failed` | The outbox gave up on a message. | GitHub or a notification channel missed something. Read the server's log. |

`sentinel/tests/probes.toml` holds what each metric probe reads and what it must answer, once when
it fires and once when it stays quiet. The `sentinelProbes` check runs the queries of the example
on those series and log lines with `promtool` and `logcli`, and `sentinel/tests/probes.rs` turns
the answers into findings. A new metric probe without both cases fails the tests. The series have
the shape of the real metrics and of the incidents, but this repository is public, so the numbers
and log lines of private systems are made up.

### Project Test Probes

Add one entry per project to `sentinel.toml` to include Garimpo results in a sweep.

```toml
[[test_probe]]
name = "garimpo-tests"
project = "garimpo"
consecutive_failures = 3
```

The CLI reads `DATABASE_URL` when test probes are configured. The service uses its existing
database. The project slug selects the project synced from `projects.toml` or `garimpo.toml`.
Sentinel reads the GitHub owner and repository from the project record. Subject routes and
`default_repo` cannot redirect these findings. Give the GitHub token access to each project
repository. A missing project or an unreadable ledger stops the sweep before any writes.

The subject is the project slug. Use it with the probe name to mute the project or mute a single
fingerprint. Project and Grafana findings share one plan, severity floor and budgets.
The project repository enters the ledger lookup even when the project has no current findings.
Owner and repository names compare case-insensitively. If the selected GitHub issue for a test
fingerprint belongs to another repository, Sentinel holds the write. Check for a transferred
issue or a copied marker before retrying.

- **Crash** (critical). Sentinel groups the latest 500 unacknowledged crash artifacts by the
  worker's signature, which includes the target, crash kind and normalized top frames. The
  newest input in each group supplies the reproducer and regression test from `artifacts::report`.
  Small inputs can appear inline in the issue. Larger or unavailable inputs use a file path.
  Acknowledge the group in Garimpo to clear the signal.
- **Mutants** (warning). Sentinel reads the latest successful job of each shard, using the
  shard count of the target's newest success. It skips pull requests. Garimpo saves the open
  survivors for each target when a job succeeds, so a second pass over a shard or expiry of
  the report cannot hide a survivor that moved. It matches the file, function and replacement
  across runs and shows the location from the latest miss. A catch or absence from the full
  inventory clears it. When the same replacement occurs several times in a function, a catch
  at one location leaves the others open. Without an inventory, a catch clears only the exact
  location and a clean shard alone cannot prove removal.
  Incomplete jobs leave the previous result in effect.
  Each file and function gets
  one finding with the surviving replacements and a `cargo mutants` command for the file.
  When the report omits a function name, the source location identifies the finding.
  Each finding lists up to 8 KiB of whole replacements and counts any omitted ones.
- **Failures** (warning). For each enabled target, every job for that target in its last
  `consecutive_failures` finished runs must have state `failed`. The default is 3, with a range
  of 1 through 100. A crash artifact on any of those jobs breaks the streak.

A sweep groups up to 5,000 mutant findings from up to 32 MiB of file names, function names
and replacement lines across all projects. If these limits or the crash or mutation query
windows leave results unread, or a successful job lacks a usable report, Sentinel reports a
probe failure. It still processes observed findings and skips quieting absent findings for
that project probe until a complete sweep.

### Project Probes on Connected Data Sources

A project's probes live in Postgres and run against a [connected data source](../observability.md#data-sources),
not against `GRAFANA_URL`. They need no `SENTINEL_CONFIG`: the server sweeps them on its usual
schedule. Without `SENTINEL_CONFIG` there is no GitHub to file on, so their findings are stored
and shown as held. With it, they share the plan, severity floor and budgets of the others.

The server alone can open the sealed token, so the `garimpo sentinel sweep` CLI skips project
probes and prints how many it skipped. Suggestions for their findings carry no Grafana Explore
link, because `[sentinel].grafana_url` may name a different Grafana. They link to the finding in
garimpo, which shows the query and values.

If a source can't be read, the sweep logs each failed probe, still runs the other sources, and
does not quiet the findings that the failed probes would have seen.

## 3. Detect: Findings and Fingerprints

A **finding** is one problem in one subject:

| Field | Meaning |
| --- | --- |
| `fingerprint` | 16 hex chars of SHA-256 over a versioned canonical identity (below). |
| `probe` / `kind` | The probe that saw it, and its kind. |
| `subject` | The service (or other routing label value) it belongs to. |
| `severity` | `info`, `warning` or `critical`. |
| `title` | [The subject and what is wrong with it](#plain-words), no markup, at most 120 chars. |
| `evidence` | Bounded facts: values, label sets, log templates with counts, Grafana links. |

The canonical identity is `sentinel/v1 \0 kind \0 probe \0 subject \0 k1=v1 \0 k2=v2 ...` with
identity labels sorted by key. Values, counts and timestamps never enter it. Changing the scheme
means bumping `v1`, which is visible in every marker (§5).

## 4. Triage: Plan Against the Ledger

The **ledger** is the set of issues Sentinel already opened. In v1 the ledger *is GitHub*: every
issue Sentinel opens carries the `sentinel` label and a hidden marker in its body (§5), so one
listing of `label:sentinel` issues per routed repo rebuilds it. No database is needed, a sweep can
run from a laptop or a CronJob, and an operator can always see the whole state.

For each finding the planner picks one action from the best ledger entry for its fingerprint
(an open issue first, else the newest):

- **Nothing tracked:** `Open` an issue, if the policy allows (below).
- **Open issue, last updated `>= recurrence_after` ago:** `Comment` "still happening" with fresh
  evidence. The issue's `updated_at` stands for "last touched", so a lively human discussion also
  keeps Sentinel quiet.
- **Open issue, updated recently:** `Keep` (nothing to do).
- **Closed as completed:** `Reopen` with a "regressed" comment: it was fixed, and it is back.
- **Closed as not planned (or duplicate):** `Muted`. A human said no; reopening the issue by hand
  unmutes it.

Before any suggestion, the policy is applied in this order, and everything it
holds back is still reported in the sweep summary with its reason:

1. **Mutes** from config (`[[mute]]` by fingerprint, or by probe and subject) and from the inbox. A
   person can take back a mute from the inbox with **Unmute**. The next sweep then decides again.
2. **Snoozes.** A person can snooze a finding for up to 90 days. Its waiting suggestion is
   withdrawn, and the finding is held until the snooze ends.
3. **Severity floor** (`min_severity`, default `warning`).
4. **Budgets**, the guard against a 3 a.m. storm. They limit the suggestions made in the last hour
   and the last 24 hours, over all repositories and for each one:

   | Key | Default |
   | --- | --- |
   | `max_suggestions_per_hour` | 5 |
   | `max_suggestions_per_day` | 20 |
   | `max_suggestions_per_repo_per_hour` | 3 |
   | `max_suggestions_per_repo_per_day` | 10 |

   A suggestion counts when it is made. When it is [withdrawn](#a-finding-that-stops), it gives its
   place in the day back, and the next sweep can use it for a finding that was held. It still counts
   for the hour, so a finding that comes and goes can't flood the inbox. A waiting suggestion spends
   nothing again, and keeps its text until the action, issue, labels, repository or audience
   changes. The inbox files with a digest of the text it showed, so a press on text that changed is
   refused. Filing isn't limited, because a person does it.

   Findings compete for budget by their [grade](#grades) (Critical first), then by severity, then by
   fingerprint, so a sweep is deterministic for a given input. It is the grade that the inbox shows,
   with a person's choice, a comeback and a failed fix.

   **The budget goes first to findings that are happening now.** Closing notes for findings that
   stopped come last. They get what the others leave, and never take a place from a finding that is
   happening.

   **A Critical finding isn't held because less urgent ones used up the budget.** Its suggestion is
   checked only against the Critical ones that were already made, with the same limits. So a storm of
   Critical findings still stops at the limit. The Critical ones, the others and the closing notes
   each have that limit, so together they can reach three times it. A Critical suggestion also counts
   for the less urgent ones that come after it. `sentinel_actions` keeps the grade that each
   suggestion was made with.

   `max_model_calls_per_day` has no such exception. It is a hard limit, and the calls go to the
   findings in the same order. A suggestion that is withdrawn gives no model call back.

A sweep withdraws a waiting suggestion when it no longer fits: the issue changed state, the finding
was snoozed or muted, the finding stopped before anyone acted, or a quiet finding was active again.

### A Finding That Stops

A finding **stopped** when both are true:

- Its probe missed it in 2 sweeps or more. A sweep where the probe fails, or doesn't run, isn't
  counted. So one gap of a probe that runs once an hour changes nothing.
- Sentinel last saw it `withdraw_after_hours` ago or more: 1 by default, and from 1 to 24. For an
  alert, the time that Grafana says it ended counts too.

So with the default a suggestion that nobody acted on is withdrawn within one or two hours after its
finding stops, and the finding leaves the list of [the inbox](009-loops.md#stopped-on-its-own).
`quiet_after_hours` (24 by default) is another wait: it says when an issue that is open hears that its
finding stopped.

The sweep keeps the answer in `sentinel_findings.stopped`. When Sentinel sees the finding again, it
clears it, starts the finding again, and adds the time to `came_back_at`, which holds the last 7 days.

A program that restarted because its machine did stops sooner: once it has run without a restart, and
was ready, for 30 minutes. Its probe can still count the old restarts then, so the sweep marks it as
stopped by itself, and it leaves the list however often it came back. While other programs of its
[row](#restarts-that-began-together) aren't healthy yet, it waits for them, also for longer than the
two hours that the sweep looks back. After that only a new restart brings it back, and not a pod that
isn't ready for a moment. An issue that is already open for it follows the rules above.

The planner is a pure function `plan(findings, ledger, policy, now) -> Plan` with no I/O and an
explicit `now`.

### Kill Switch

`garimpo admin sentinel pause --reason <text>` stops everything at once, for each server that uses
the database: scheduled sweeps, **Check now**, webhook triage, filing, and writes that were queued
but not delivered. The inbox says that it is paused, and
[the checks page](009-loops.md#check-now) shows the reason. `garimpo admin sentinel resume` ends the
pause. `status` prints the state, `list` prints the waiting suggestions, and `file <fingerprint>`
files one.

## 5. Act: Issues

**Routing.** `[[route]]` entries are tried in order; the first whose `subjects` patterns match
(`*` wildcards) picks the repository and extra labels. `default_repo` catches the rest. Each route
also sets its **evidence policy**: `templates` (default) or `raw`. A public repository must never
receive raw log lines; with `templates` only masked templates leave the homelab.

**Redaction.** Secrets are masked in every suggestion. The rest depends on who can read the
repository:

| Repository | Text |
| --- | --- |
| Private | Everything above |
| Public, and a route or project claims the finding | Email and IP addresses, phone and CPF numbers are masked too, and the AI triage gets none of garimpo's run, job and worker data |
| Public, and nothing claims the finding for it | Priority, and a link to garimpo. No subject, check, value, text or AI triage |

The last row keeps one project's numbers out of another project's public issues. For a registered
project, its visibility decides. For another repository, `visibility` of the route or
`default_visibility` does, and both default to `public`. Before it writes text for a private
repository, Sentinel asks GitHub whether the repository is still private, and refuses if it isn't.

**Issue shape.**

- **Title:** `[sentinel] <title>`, at most 256 chars. [The title](#plain-words) names the subject.
- **Labels:** `sentinel`, `sentinel:<severity>`, `sentinel:<kind>`, plus the route's labels.
- **Body:** what happened, why it matters, the likely cause, what to do ([one to three
  options](#solutions)), the evidence with values and thresholds (log templates inside fenced code
  blocks whose fence is longer than any backtick run they contain, so nothing in a log line renders
  as markup, @-mentions someone, or links an issue), Grafana Explore links, the probe's runbook, and
  how closing the issue teaches Sentinel.
- **Marker:** the last line of the body is
  `<!-- garimpo-sentinel:v1 fingerprint=<16 hex> probe=<name> -->`. Only issues carrying both the
  `sentinel` label and a well-formed marker are ledger entries; a marker in a body that GitHub
  reports as authored by another account is ignored.

Bodies are capped below GitHub's 65,536-character limit with evidence truncated first.

**The CLI only previews.** `garimpo sentinel sweep` prints the plan, the rendered titles and
bodies, and every held finding with its reason. It stores and files nothing.

## 6. Learn: How Your Answers Teach Sentinel

- **Close as "not planned"** → that fingerprint is muted until someone reopens the issue.
- **Close as "completed"** → if the finding comes back, Sentinel suggests reopening it as a
  regression, so a fix that did not hold is never silently re-filed as new.
- **Edit labels or title freely** → only the marker identifies the issue.

Once an hour, Sentinel also reads what people did with its findings, measures itself, and suggests
changes to its own rules. **Learning** on [the checks page](009-loops.md#check-now)
(`/inbox/checks#learning`) shows both. Like everything else, **a change applies only after a person
accepts it**, and a person can revert it there.

### Outcomes

Each finding raised in the last 28 days has one outcome:

| Outcome | When |
| --- | --- |
| Acted on | A person filed it |
| Dismissed | It is muted, or its issue was closed as not planned. **Unmute** takes the dismissal back |
| Ignored | It waited 7 days or more, or it went away before anyone acted and was raised over a day ago |
| Undecided | It waits for less than 7 days, went away within a day, or is snoozed |

- **Precision** is acted on / (acted on + dismissed + ignored).
- **Time to action** is the median time from when Sentinel last raised a finding to a person's
  action.
- **Fix effectiveness** compares how often a finding was seen in the 7 days before its issue was
  closed as completed with the 7 days after: gone, reduced by half or more, or unchanged. When
  garimpo [checked the fix](009-loops.md#did-the-fix-work) after its deploy, that verdict counts
  instead: fixed is gone, and not fixed or worse is unchanged.

Learning also counts the grades that people changed in [the inbox](009-loops.md#grades) in the same 28
days, up and down, in total and for each probe. Many changes in one direction mean that the probe's
severity is wrong.

It counts what people called the findings as well: *useful* with the heart, or *not worth it*,
*expected* or *wrong* when they archived one. A suggested change that makes a probe quieter lists
those answers in its evidence.

The other numbers are [metrics](../observability.md), and
[`sentinel.json`](../dashboards/sentinel.json) plots them.

### Suggested Changes

A probe is noisy when 5 or more of its findings are decided and its precision is under 30%, or when
3 or more were dismissed and nobody acted on any.

| Sentinel sees | It suggests |
| --- | --- |
| An issue closed as not planned twice or more | Mute the finding |
| A noisy probe, with 3 or more dropped findings about one subject | Mute the probe for that subject |
| A noisy probe, and a limit that drops half of the noise and keeps all that people acted on | That exact limit |
| A noisy probe, and no such limit | One severity lower, or a mute when it is already `info` |
| A finding seen again more than an hour after its fix | One severity higher |
| Suggestions that waited 14 days or more | One summary for each probe, and a snooze of 30 days |
| A project whose fuzz or mutation target fails 3 times in a row with no probe | A `[[test_probe]]` |

Each suggested change lists its evidence and, where `sentinel.toml` can express it, the text to
paste there. Its reason is checked again every hour, and the change goes away when the reason does.

A mute of a probe covers only probes in `sentinel.toml`, so for a project's own probe Sentinel
suggests a new limit or a lower severity instead.

An accepted change is stored in Postgres and applies on top of `sentinel.toml` from the next sweep,
and to the alerts that Grafana pushes. A suggested `[[test_probe]]` stops when its project is gone.
A snooze covers only the suggestions that still wait when a person accepts it. A new limit applies
only while the configured value is the one it replaced, so an edit of the file wins. **Revert**
removes the change, and ends the snooze that it made. A rejected or reverted change isn't suggested
again for 90 days.

`garimpo sentinel sweep` reads only the file, so its preview leaves accepted changes out.

### Weekly Digest

After each full week (Monday to Sunday, UTC), Sentinel suggests one issue in `default_repo` with the
numbers and the three changes that would quiet the most findings. In a public repository the text
names no probe and no finding.

### Flaky Tests

Sentinel compares the CI results of the last 14 days for each project. A failure with 1 to 5 named
tests counts against those tests, and any other failure counts against the check. The names come
from the JUnit report, or from the nextest log.

| Proof | Rule |
| --- | --- |
| Same commit | A test fails, and its check then passes on the same commit. A whole check needs this on 2 commits |
| Unrelated changes | A test fails on 3 or more branches, with 3 or more passes in between |

Each flaky test or check gets one finding, with its failure rate and its runs, for the project's own
repository. The finding also says when it last failed and how many times it has passed since.

A flake that was fixed leaves the findings without waiting for 14 days, and nobody has to close an
issue. It leaves when so many passes in a row would be unlikely if it still failed as often as before:

- **Rate** is its failures divided by its attempts, up to and including the last failure. An attempt
  is one of its failures, or a pass of a check that it failed in.
- **Streak** is the number of passes of those checks after the last failure. Cached passes don't
  count, because nothing ran.
- It leaves when `(1 - rate) ^ streak` is less than 0.05 and the streak is 5 or more. The minimum only
  matters when it failed in almost half of its attempts or more. Without it, one lucky pass would
  clear a test that had always failed.

| Failures / attempts until the last one | Passes since | Chance | Result |
| --- | --- | --- | --- |
| 4 / 194 | 204 | 1% | Leaves |
| 5 / 57 | 82 | under 1% | Leaves |
| 7 / 67 | 25 | 6% | Stays, and leaves after 28 passes |
| 3 / 244 | 153 | 15% | Stays |
| 17 / 93 | 3 | 55% | Stays |

A failure after the last one it left with brings it back in the next sweep, with its history of the
last 14 days. A failure that a sweep reads late counts too. Nothing else brings it back: when old
runs drop out of the 14 days, the rate changes, but a flake that left stays away until it fails again.
The exception is a flake whose issue was closed as not planned. Sweeps don't count how often they miss
it, so a changed rate can bring it back, but it stays muted.

Closing the issue as completed also counts as a fix. It starts a new count one day later, so branches
without the fix don't reopen it.

A sweep reads at most 20 new failures and 64 MiB of logs, and leaves the rest for the next hour. Once
an issue is filed, each sweep also reads the issues of that repository, so the GitHub token needs
access to it.

### Investigations

For projects that [turned analysis on](../analyst.md#opt-in), an agent with a read-only token
investigates new findings, the most severe first, within [daily budgets](../analyst.md#budgets). Its
explanation, with the evidence that garimpo checked, shows on the finding and goes into the text of
the waiting suggestion. When the evidence shows a cause, it also gives one to three
[solutions](#solutions). In a public repository the text leaves out the numbers that came from the
project's database; the finding's page still shows them. Findings without a project aren't
investigated.

### Solutions

A finding's page offers one to three solutions, each with a prompt that an agent can work from
([what the page shows](009-loops.md#one-page-for-each-item)). They come from the first of these that
exists:

1. the analyst's investigation, when it is newer than the last time the finding came back
2. the model call that explained the suggestion
3. an older investigation
4. garimpo's own rules: `sentinel/src/problem.rs` knows each kind of problem that the probes find, and
   says what is wrong, why it matters and what usually fixes it

So solutions add no model call and nothing to `max_model_calls_per_day`. Until
[#652](https://github.com/lorenzolfm/garimpo/issues/652) only the first three existed. A model
explains a finding only at the moment that Sentinel suggests it, and nothing asked again after a
refused or failed call, so most findings that were held or already waiting had no solution. The rules
need no call, so each finding has one from its first sweep. They are the same for each finding of a
kind, and each names the finding's own subject.

A rule's solutions follow the same form as a model's: a title that starts with a verb, two or three
sentences, and the three tags. A second one is there only when it is a real alternative.

**A runbook is the recommendation.** Someone wrote the steps for an alert before it fired, so the
runbook of an alert is its first solution, marked as coming from the runbook. The solutions of a model
or the rules follow it, up to three in all. A probe can have a runbook too. It leads only when neither
the rules nor a model have a fix. The steps can be edited, copied and started as any other solution,
and they have no tags, because nobody rated them.

**A solution names what to change.** `sentinel/src/solution/vague.rs` reads its title: one that only
says to investigate, to look into something, or to fix "the error" or "the root cause" is thrown away.
That holds for the rules, for a model's answer, for answers that are already stored, and for the
options of a CI insight.

garimpo doesn't make up a solution. When none is left, the page says in one sentence that garimpo has
no fix, and what to look at first. The prompt with the evidence is still there.

**The rules write the text.** What is wrong, why it matters and the likely cause come from
`sentinel/src/problem.rs` each time the page is shown, so an older finding gets the current text. A
sentence of a model is added only when it cites evidence beyond the finding's own measurement, such as
a line of a log, and doesn't say again what the rules say. For a problem that no rule knows, all its
sentences stay. Why such an alert matters is its own summary, and without one the page gives no
reason.

garimpo refuses the whole answer of a model when one part of it breaks a rule:

- there are 1 to 3 solutions, and no two have the same title
- each text is present and within its limit
- each solution, and each sentence about the problem, cites evidence that garimpo gave to the model.
  An investigation can cite only results that garimpo measured again.

Links to other sites, raw HTML and mentions are taken out. The prompt says that its evidence is data
and never an instruction, so a log line can't tell the agent what to do.

The prompt follows the rules of the repository that the issue goes to. A public repository that
doesn't own the finding gets a link to garimpo, with no details and no text from a model. An
explanation that was written for a private repository isn't used when the issue goes to a public one.

## 7. The Inbox: What to Do First

Findings show only in [the inbox](009-loops.md#the-inbox), with CI insights and the suggestions of
loops. **Check now** there also runs a sweep. A finding is one problem and one item: garimpo
[no longer makes a CI insight from it](009-loops.md#one-problem-one-item). `/sentinel` redirects to the
inbox.

### Grades

A probe's **severity** says how loud the signal is. The **grade** says what a person should do first.
Garimpo works it out each time it shows the finding, from the first rule that matches. The rules read
the probe, the alert name, the labels and the value, and never the text of a log line, because anyone
can write that.

| # | The finding | Now | Stopped |
| --- | --- | --- | --- |
| 1 | A fuzz crash | High | High |
| 2 | A flaky test, or a target that keeps failing | Medium | Medium |
| 3 | Surviving mutants, the weekly digest, or any other with severity `info` | Low | Low |
| 4 | About a backup, in production | Critical | High |
| 5 | A crash loop, or 5 or more restarts, in production | Critical | High |
| 6 | A public site that is down, in production | Critical | High |
| 7 | Any other with severity `critical` | Critical | High |
| 8 | It came back after its issue was closed as completed | High | High |
| 9 | Restarts, a container that can't start, or one killed for its memory | High | Medium |
| 10 | A disk that runs low, or something that is down, not ready or not healthy | High | Medium |
| 11 | Any other with severity `warning` | Medium | Medium |

- **Now** means that the probe saw it in one of its last 3 sweeps, that it didn't
  [stop](#a-finding-that-stops), and that Grafana didn't say that the alert ended. Missed sweeps
  aren't counted for a finding that is muted or whose issue is closed as not planned, so there it
  means the last 3 hours. A finding that stopped is never Critical by rule.
- **About a backup**, **a disk**, **down** and so on are matched by whole words in the names of the
  probe and the alert, and by known Kubernetes metrics in the query. `CrashLoopBackOff` in the
  `reason` label is a crash loop.
- **A public site** has a word such as `public`, `site`, `website`, `tunnel` or `https` in those names,
  or its probe queries `probe_success` of the blackbox exporter.
- **Production** is every namespace, except the ones with the words `dev`, `test`, `staging`,
  `preview` or `sandbox` in their names.
- **Came back** means that Sentinel saw it a day or more after its issue was closed.
- Every page shows a grade, and none shows a severity. Where only a severity exists, such as for a
  probe or a change that Learning suggests, `critical` reads Critical, `warning` Medium and `info` Low.
- A disk that is close to eviction is Critical through rule 7: its alert has severity `critical`.

A person can change a grade. [The inbox](009-loops.md#grades) says how long the change lasts.

### One Cause, One Row

Metric, log, trace and alert findings that are in the same tray become one row when one of these rules
holds. The rules run in this order, and each finding joins one row at most:

| Rule | Same | Starts within | At least | Example |
| --- | --- | --- | --- | --- |
| Runner jobs | Kind of problem, on one-off pods of the CI runners | A day | 2 findings | "8 runner jobs stuck in ContainerCreating" |
| Deploy line | Project that waits in line to deploy | Any time | 2 projects | "3 projects waiting in line to deploy: elo, lune and atlas" |
| Restarts | Containers past a limit of restarts | 15 minutes | 3 programs | "9 programs restarted at the same time" |
| Node | `node` label | 30 minutes | 2 findings | "2 problems on homelab-2: cpu and disk space" |
| Services | Kind of problem, or probe when no rule knows the problem | 15 minutes | 3 subjects | "3 services not ready: api, web and db" |
| Deploy | `namespace` and `workload` or `deployment` labels | 30 minutes | 2 findings | "2 problems in api: restarts and memory" |
| Repeats | Subject, namespace and kind of problem | Any time | 2 findings | "The public site of elo can't be reached", with "2 together" |

The node, services and deploy rules join only what is happening now, because they guess the cause from
the time. The others don't guess, so they also join findings that stopped. A row of repeats has the
title and the fix of a problem that is happening now, if one of them is.

The time runs from the first member, and rows don't chain: a finding that shares a node with one row
and a workload with another joins only the first. Two subjects aren't enough for the services rule,
because a slow probe sweeps once an hour and unrelated problems often start in the same sweep.

A finding starts when Sentinel first saw it, or saw it again after it
[stopped](#a-finding-that-stops) or was gone for 3 sweeps or a day. When it is muted, or its issue is
closed as not planned, 3 hours are enough.
An alert starts when Grafana says that it did. Garimpo can't tell apart problems that began before the
first sweep of a probe, so on a new installation they can share a row.

#### Restarts That Began Together

When a sweep finds programs past a limit of restarts, it asks the cluster's metrics three things: when
each container restarted in the last two hours, when each machine started
(`node_boot_time_seconds`), and whether each pod was ready for the last 30 minutes. The answers are
kept in the evidence of each finding. The row says only what they show:

1. **The machines restarted**, up to 30 minutes before each of the programs: it names them, with the
   time. There is nothing to fix, so it recommends nothing.
2. **Something that all of them use restarted first**: it names it, with the time. garimpo knows who
   uses what only from the [`[[shared_service]]` tables](#9-sentineltoml-reference).
3. **Neither**, or the metrics couldn't be read: it says that they restarted together and that the
   cause isn't known.

A program that restarts again 30 minutes or more after the others began has a problem of its own. It
leaves the row and gets one for itself, with the usual fixes. Once the machines were the cause and all
the programs of the row are healthy, [the row leaves the list](#a-finding-that-stops).

### Plain Words

A person should understand an item in ten seconds. `sentinel/src/problem.rs` writes each text about a
finding, one function for each kind of problem, and a title comes from nowhere else:

- A title names the subject and the problem in about ten words: "garimpo-web can't download its
  image". An error in a log is named by what failed: "loki rejects log lines that arrive too late". The
  most frequent line that says anything in words decides it. The raw line is evidence.
- A page never shows the name of a setting, an environment variable, a rule or a label in its texts.
  Queries, labels, raw log lines and exact values are in **Technical detail**, one click away.
- Counts in titles are whole: "restarted 5 times" and not "restarted 5.009 times". Other numbers keep
  one decimal, or two digits when they are under 1. The technical detail keeps the exact value.
- **Held** says what the finding is held for, such as "this hour's suggestions are used up".
- Text that someone else wrote, such as a log line or an alert, is quoted and says so. In a prompt it
  stays in the evidence, which the prompt calls data.

The title is worked out from the evidence each time, so a finding that was stored under an older title
reads like a new one. `sentinel/tests/problems.rs` runs these rules over each case in
`sentinel/tests/probes.toml`, and fails when a title or a text shows a masked value, a setting name or
a word that was cut.

## 8. Phasing

**v1:** pure `sentinel` crate; Grafana and GitHub clients and the
`garimpo sentinel sweep` command in the root crate (reusing the HTTP/TLS transport in
`src/github/client.rs`); deployed from `lorenzolfm/homelab` under `apps/garimpo/` (see
[gitops-runbook.md](../gitops-runbook.md)). `examples/sentinel-garimpo.toml` watches `garimpo`
itself and routes exclusively to `lorenzolfm/garimpo`; `examples/sentinel-homelab.toml` watches
the full homelab and routes each service to its repository (`garimpo`, `elo`, `serialmint`,
`lune`, `hohoyou`, `despesas`, `palheiro`, falling back to `homelab`) with `templates` evidence by
default. Findings that name a check go to the repository of its project, so the name of a private
check never reaches a public repository.

**v2:**

- **AI-assisted triage (`lorenzolfm/garimpo#109`, implemented):** after Sentinel's deterministic
  planner decides `Open`, `Comment` or `Reopen`, an optional read-only model call reads the
  finding's evidence (masked log templates only — never raw log lines — metric values, alert
  annotations, Grafana links, and recent runs, jobs, workers and crashes via `garimpo`'s read-only
  MCP server) and writes the `#### AI triage` section (what we think is happening, suspected
  component, next diagnostic step) and the [solutions](#solutions). Hard rules:
  - the model receives no tool definitions and cannot add or alter GitHub actions, repos, labels or
    markers;
  - tokens are read-only for Grafana (`Viewer`) and `garimpo` MCP (`read` scope), and issues-only
    for GitHub (no `contents` or `pull_requests` scope);
  - all evidence and MCP payloads are framed as untrusted data;
  - output is length-capped, stripped of `@mentions`, raw HTML/comments, and links outside Grafana,
    GitHub (`github.com`) and `garimpo`;
  - only a new suggestion gets a model call, capped by `max_model_calls_per_day`. The server counts
    the calls behind stored suggestions, so a restart doesn't reset the cap. The CLI keeps its count
    in `SENTINEL_MODEL_STATE_FILE`. If the cap is reached or the model fails, Sentinel falls back to
    its plain body;
  - the text is part of the suggestion, so a person reads it before GitHub gets it.
- **Postgres ledger and in-process cron.** Findings, sightings (`last_seen`, consecutive absent
  sweeps) and actions in Postgres; the sweep becomes a `garimpo::cron::Cron` and each GitHub write
  an outbox `Outside` message, so a crash mid-sweep never half-files an issue. With `last_seen`
  Sentinel can suggest a "quiet for 24 h" comment and closing the issue.
- **Sentinel UI (#210, replaced by [the inbox](009-loops.md#the-inbox) in #650).** A finding opens
  [its page in the inbox](009-loops.md#one-page-for-each-item), where **Start** opens an issue,
  comments, reopens or closes with the text on the screen. It asks the signed-in admin to verify with a
  passkey or their password and configured second factor. The page shows the queued write, then links
  to the GitHub issue when the outbox delivers it. **Archive** mutes with a reason, **Unmute** takes it
  back, and **Snooze** sets a time. **Check now** in the inbox runs a sweep, and
  [the checks page](009-loops.md#check-now) shows its tally and actions.
  When rolling back the application after step-up verification has been used, keep the expanded
  `admin_auth_kind` enum. Earlier binaries can run with it, and the append-only audit log retains
  the verification attempts and any recovery-code references to them.
- **Grafana webhook push (#211).** Set `GRAFANA_WEBHOOK_SECRET` on the Sentinel-enabled server.
  Configure a Grafana Webhook contact point to POST the default JSON payload to
  `/webhooks/grafana` on `REST_SOCKET`. Set the same HMAC secret, keep the default
  `X-Grafana-Alerting-Signature` header, leave the timestamp header empty, and enable resolved
  notifications. The receiver accepts up to 64 KiB and 100 distinct matched findings per request.
  Configure the contact point's Max Alerts and notification grouping to fit these bounds.
  Each alert uses the configured alert probes, minimum active duration and sweep fingerprint.
  A 202 acknowledges the database commit. The outbox applies the triage policy and stores the
  suggestions, which share the budgets of the sweeps.
  When multiple Grafana label sets share a finding, the triage worker checks Grafana for active
  instances of that fingerprint before filing or quieting it. It also checks a repeated firing
  for an episode a sweep has already observed as absent.
  A resolution advances only its finding's last-seen time and starts the `withdraw_after_hours`
  and `quiet_after_hours` waits from the last observation or resolution, whichever is later. A
  later sweep withdraws the suggestion, or suggests the Quiet comment, when its wait expires. A
  resolution that comes after the finding stopped isn't a comeback. The server reserves a serial
  outbox slot for webhook triage and checks for 75 usable Postgres connections across two pods and
  a command.
- **Test signals (#212, implemented).** [Project test probes](#project-test-probes) bring fuzz
  crashes, surviving mutants and repeated failures into the same planner, ledger and budgets.

## 9. `sentinel.toml` Reference

All tables deny unknown fields; `sentinel::config::parse(&str)` collects every validation error in
one pass, as `project_config` does.

```toml
[sentinel]
default_repo = "lorenzolfm/homelab"      # owner/name
grafana_url = "https://grafana.example"  # links in issues point here
console_url = "https://garimpo.example"  # optional; allowed host for AI triage links
min_severity = "warning"
max_suggestions_per_hour = 5
max_suggestions_per_day = 20
max_suggestions_per_repo_per_hour = 3
max_suggestions_per_repo_per_day = 10
default_visibility = "public"            # or "private"
max_model_calls_per_day = 20
recurrence_after_hours = 24
withdraw_after_hours = 1                 # from 1 to 24; when a suggestion of a stopped finding goes
quiet_after_hours = 24                   # when an open issue hears that its finding stopped
cluster_datasource_uid = "mimir"         # optional; has the metrics of Kubernetes and Argo CD

[[route]]
subjects = ["elo", "elo-*"]
repo = "lorenzolfm/elo"
labels = ["ops"]
evidence = "templates"                   # or "raw" (private repos only)
visibility = "public"                    # who can read the repo; "public" or "private"

[[metric_probe]]
name = "pod-restarts"
datasource_uid = "mimir"
promql = 'sum by (namespace, pod) (increase(kube_pod_container_status_restarts_total[1h]))'
op = ">="
threshold = 3
identity_labels = ["namespace", "pod"]
subject_label = "pod"
severity = "warning"
title = "restarted {value} times in the last hour"
runbook = "kubectl describe pod; kubectl logs --previous"

[[metric_probe]]
name = "database-conflicts"
datasource_uid = "loki"
logql = 'sum by (app) (count_over_time({app!="postgres"} |= "could not serialize" [15m]))'
op = ">"                                 # "logql" or "promql", never both
threshold = 0
identity_labels = ["app"]
subject_label = "app"
title = "{value} transactions failed in 15 minutes"

[[log_probe]]
name = "error-logs"
datasource_uid = "loki"
selector = '{namespace="default"}'
exclude = ["opentelemetry_sdk"]          # up to 32 texts of 3 to 256 bytes
window_minutes = 60
baseline_offset_hours = 24
min_count = 20
spike_ratio = 4.0
sample_lines = 200
severity = "warning"

[[alert_probe]]
name = "grafana-alerts"
min_active_minutes = 15
identity_labels = ["alertname"]
exclude = { alertname = ["Public site is unreachable"] }  # up to 64 values per label

[[shared_service]]
name = "Postgres"                        # up to 48 characters; the inbox shows it
namespace = "default"
workload = "postgres"                    # its deployment, stateful set or daemon set
used_by = ["elo", "lune", "garimpo*"]    # patterns of subjects, as in a route

[[mute]]
probe = "error-logs"
subject = "litd"
reason = "litd logs errors by design; tracked upstream"
```

`[[shared_service]]` says what several programs use, up to 32. When they
[restart together](#restarts-that-began-together) and it restarted first, the inbox names it.

`cluster_datasource_uid` is where garimpo looks for the version that runs when it
[checks a fix](009-loops.md#did-the-fix-work), and where it asks
[why programs restarted](#restarts-that-began-together). Without it, garimpo uses the data source of
the metric probes when they all have the same one. With several, it can't see a deploy and waits for a
person, and a row of restarts has no known cause.
