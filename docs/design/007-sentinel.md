# Sentinel: Watch the Homelab, File the Work

Records how `garimpo` keeps an eye on the systems it watches through Grafana, and how it turns
what it sees into tracked GitHub issues. The pure rules live in the `sentinel`
crate; the calls to Grafana and GitHub live in the root `garimpo` crate.

`garimpo` already finds bugs on purpose (fuzzing, mutation testing). Sentinel finds them by
accident: a metric crossing a line, a service that starts logging errors, a Grafana alert that
keeps firing. Both end the same way: a tracked, deduplicated, actionable issue in the right repo.

## 1. The Loop

```text
 observe ──▶ detect ──▶ triage ──▶ act ──▶ learn
 Grafana     findings   plan       GitHub   humans close issues;
 (Mimir,     with a     against    issues,  "not planned" mutes,
 Loki,       stable     the        comments, "completed" + recurrence
 alerts)     print      ledger     reopens   reopens as a regression
```

1. **Observe.** Each sweep asks Grafana a fixed set of configured questions (**probes**).
2. **Detect.** Pure rules turn the answers into **findings**, each with a stable **fingerprint**.
3. **Triage.** A pure planner compares the findings with the **ledger** (what is already tracked)
   under a **policy** (mutes, severity floor, budgets) and emits a **plan** of actions.
4. **Act.** The plan is printed (dry run, the default) or carried out against GitHub (`--act`).
5. **Learn.** Humans answer through GitHub itself. How an issue is closed changes what Sentinel
   does next time, so the loop tunes itself without a second UI.

## 2. Observe: Probes

Sentinel reads external telemetry from **Grafana** with one URL and one read-only service-account
token. Mimir and Loki are reached through Grafana's datasource proxy
(`/api/datasources/proxy/uid/<uid>/...`) and alert state through Grafana's Alertmanager API, so
adding a datasource never adds a credential.

| Probe kind | Question asked | Grafana API |
| --- | --- | --- |
| `metric` | Which series of this PromQL breach a threshold right now? | `api/v1/query` (instant) |
| `logs` | Which services log more errors than their own baseline? | Loki `query` + `query_range` |
| `alerts` | Which Grafana alerts fire, unsilenced? | `alertmanager/grafana/api/v2/alerts` |

### Metric Probes

A metric probe is a PromQL expression, a comparison (`>`, `>=`, `<`, `<=`) and a threshold. Every
returned series that breaches is one signal. `identity_labels` name the labels that tell two
series apart (and enter the fingerprint); `subject_label` names the label that routes it.

Sentinel is stateless between sweeps, so **duration lives in the query**: write
`min_over_time(x[30m]) > 0.9`, not "`x > 0.9` for 30 minutes".

### Log Probes

A log probe watches a Loki stream selector (e.g. `{namespace="default"}`) for lines whose
`detected_level` is one of `levels` (default `error`, `critical`, `fatal`), per `subject_label`
(default `service_name`):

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
firing, from `startsAt`). Grafana already did the detection; Sentinel only adds the tracking.
The fingerprint is `(probe, alertname, identity labels)`.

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
fingerprint. Project and Grafana findings share one plan, severity floor and opening budget.
The project repository enters the ledger lookup even when the project has no current findings.
Owner and repository names compare case-insensitively. If the selected GitHub issue for a test
fingerprint belongs to another repository, Sentinel holds the write. Check for a transferred
issue or a copied marker before retrying.

- **Crash** (critical). Sentinel groups the latest 500 unacknowledged crash artifacts by the
  worker's signature, which includes the target, crash kind and normalized top frames. The
  newest input in each group supplies the reproducer and regression test from `artifacts::report`.
  Small inputs can appear inline in the issue. Larger or unavailable inputs use a file path.
  Acknowledge the group in Garimpo to clear the signal.
- **Mutants** (warning). The latest successful mutation job per target supplies the survivors.
  Incomplete jobs leave the previous completed result in effect. Each file and function gets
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
and shown as held. With it, they share the plan, severity floor and opening budget of the others.

The server alone can open the sealed token, so the `garimpo sentinel sweep` CLI skips project
probes and prints how many it skipped. Issues for their findings carry no Grafana Explore link,
because `[sentinel].grafana_url` may name a different Grafana.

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
| `title` | One line, no markup, at most 120 chars. |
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

Before any `Open`, `Comment` or `Reopen`, the policy is applied in this order, and everything it
holds back is still reported in the sweep summary with its reason:

1. **Mutes** from config (`[[mute]]` by fingerprint, or by probe and subject).
2. **Severity floor** (`min_severity`, default `warning`).
3. **Budgets**, the guard against a 3 a.m. issue storm:
   - `max_opened_per_sweep` (default 3) and `max_opened_per_day` (default 10, counted from the
     ledger's `created_at` over the last 24 hours across every routed repo);
   - `max_comments_per_sweep` (default 5).

   Findings compete for budget by severity (critical first), then by fingerprint, so a sweep is
   deterministic for a given input.

The planner is a pure function `plan(findings, ledger, policy, now) -> Plan` with no I/O and an
explicit `now`.

## 5. Act: Issues

**Routing.** `[[route]]` entries are tried in order; the first whose `subjects` patterns match
(`*` wildcards) picks the repository and extra labels. `default_repo` catches the rest. Each route
also sets its **evidence policy**: `templates` (default) or `raw`. A public repository must never
receive raw log lines; with `templates` only masked templates leave the homelab.

**Issue shape.**

- **Title:** `[sentinel] <subject>: <title>`, at most 256 chars.
- **Labels:** `sentinel`, `sentinel:<severity>`, `sentinel:<kind>`, plus the route's labels.
- **Body:** what was seen, the evidence (log templates inside fenced code blocks whose fence is
  longer than any backtick run they contain, so nothing in a log line renders as markup,
  @-mentions someone, or links an issue), Grafana Explore links, the probe's runbook, and a short
  "what next" telling the reader how closing the issue teaches Sentinel.
- **Marker:** the last line of the body is
  `<!-- garimpo-sentinel:v1 fingerprint=<16 hex> probe=<name> -->`. Only issues carrying both the
  `sentinel` label and a well-formed marker are ledger entries; a marker in a body that GitHub
  reports as authored by another account is ignored.

Bodies are capped below GitHub's 65,536-character limit with evidence truncated first.

**Dry run is the default.** `garimpo sentinel sweep` prints the plan, the rendered titles and
bodies, and every held finding with its reason. `garimpo sentinel sweep --act` carries it out.

## 6. Learn: How Closing an Issue Teaches Sentinel

- **Close as "not planned"** → that fingerprint is muted until someone reopens the issue.
- **Close as "completed"** → if the finding comes back, Sentinel reopens it as a regression,
  so a fix that did not hold is never silently re-filed as new.
- **Edit labels or title freely** → only the marker identifies the issue.
- **Tune the probe** → `garimpo.toml`-style review: `sentinel.toml` is plain text in git.

## 7. Phasing

**v1 (this note):** pure `sentinel` crate; Grafana and GitHub clients and the
`garimpo sentinel sweep [--act]` command in the root crate (reusing the HTTP/TLS transport in
`src/github/client.rs`); deployed from `lorenzolfm/homelab` under `apps/garimpo/` (see
[gitops-runbook.md](../gitops-runbook.md)). `examples/sentinel-garimpo.toml` watches `garimpo`
itself and routes exclusively to `lorenzolfm/garimpo`; `examples/sentinel-homelab.toml` watches
the full homelab and routes each service to its repository (`garimpo`, `elo`, `serialmint`,
`lune`, `hohoyou`, `despesas`, falling back to `homelab`) with `templates` evidence by default.

**v2:**

- **AI-assisted triage (`lorenzolfm/garimpo#109`, implemented):** after Sentinel's deterministic
  planner decides `Open`, `Comment` or `Reopen`, an optional read-only model call reads the
  finding's evidence (masked log templates only — never raw log lines — metric values, alert
  annotations, Grafana links, and recent runs, jobs, workers and crashes via `garimpo`'s read-only
  MCP server) and writes the `#### AI triage` section (what we think is happening, suspected
  component, next diagnostic step). Hard rules:
  - the model receives no tool definitions and cannot add or alter GitHub actions, repos, labels or
    markers;
  - tokens are read-only for Grafana (`Viewer`) and `garimpo` MCP (`read` scope), and issues-only
    for GitHub (no `contents` or `pull_requests` scope);
  - all evidence and MCP payloads are framed as untrusted data;
  - output is length-capped, stripped of `@mentions`, raw HTML/comments, and links outside Grafana,
    GitHub (`github.com`) and `garimpo`;
  - model calls are capped by `max_model_calls_per_day` (persisted over a 24 h sliding window via
    `SENTINEL_MODEL_STATE_FILE`); if the cap is reached or the model fails, Sentinel falls back to
    its plain body;
  - dry run is the default (prints the plan and rendered bodies); `--act` is required to write.
- **Postgres ledger and in-process cron.** Findings, sightings (`last_seen`, consecutive absent
  sweeps) and actions in Postgres; the sweep becomes a `garimpo::cron::Cron` and each GitHub write
  an outbox `Outside` message, so a crash mid-sweep never half-files an issue. With `last_seen`
  Sentinel can comment "quiet for 24 h" and offer to close.
- **Sentinel UI (#210, implemented).** The `/sentinel` inbox filters findings by state and minimum
  severity. Expand a finding’s evidence to see its observations and Grafana links. **▶ File issue**
  asks the signed-in admin to verify with a passkey or their password and configured second factor.
  The finding shows the queued write, then links to the GitHub issue when the outbox delivers it.
  **Mute** records a reason. **Sweep now** runs a sweep and displays its tally and actions.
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
  A 202 acknowledges the database commit. The outbox applies the triage policy and delivers the
  GitHub writes. Live opening and reopening jobs reserve daily slots across notifications and
  sweeps. A delivered reopen counts for 24 hours. A delivered open counts once across the local
  actions and GitHub ledger. Manual filing can still bypass admission.
  When multiple Grafana label sets share a finding, the triage worker checks Grafana for active
  instances of that fingerprint before filing or quieting it. It also checks a repeated firing
  for an episode a sweep has already observed as absent.
  A resolution advances only its finding's last-seen time and starts the
  `quiet_after_hours` wait from the last observation or resolution, whichever is later. A later
  sweep can deliver the Quiet comment when that wait expires. The server reserves a serial outbox
  slot for webhook triage and checks for 75 usable Postgres connections across two pods and a
  command.
- **Test signals (#212, implemented).** [Project test probes](#project-test-probes) bring fuzz
  crashes, surviving mutants and repeated failures into the same planner, ledger and budgets.

## 8. `sentinel.toml` Reference

All tables deny unknown fields; `sentinel::config::parse(&str)` collects every validation error in
one pass, as `project_config` does.

```toml
[sentinel]
default_repo = "lorenzolfm/homelab"      # owner/name
grafana_url = "https://grafana.example"  # links in issues point here
garimpo_url = "https://garimpo.example"  # optional; allowed host for AI triage links
min_severity = "warning"
max_opened_per_sweep = 3
max_opened_per_day = 10
max_comments_per_sweep = 5
max_model_calls_per_day = 20
recurrence_after_hours = 24

[[route]]
subjects = ["elo", "elo-*"]
repo = "lorenzolfm/elo"
labels = ["ops"]
evidence = "templates"                   # or "raw" (private repos only)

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

[[log_probe]]
name = "error-logs"
datasource_uid = "loki"
selector = '{namespace="default"}'
window_minutes = 60
baseline_offset_hours = 24
min_count = 20
spike_ratio = 4.0
sample_lines = 200
severity = "warning"

[[alert_probe]]
name = "grafana-alerts"
min_active_minutes = 30
identity_labels = ["alertname"]

[[mute]]
probe = "error-logs"
subject = "litd"
reason = "litd logs errors by design; tracked upstream"
```
