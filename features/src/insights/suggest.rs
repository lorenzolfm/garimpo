mod fleet;
mod recheck;

pub const SUGGEST_WINDOW_DAYS_DEFAULT: u16 = 30;
const RECENT_DAYS_MAX: u16 = 7;
const CARGO_SCAN_CHECKS_MAX: usize = 16;
const CARGO_LOG_SCAN_BYTES_MAX: usize = 512 * 1024;
const CARGO_LOG_LINE_BYTES_MAX: usize = 4_096;
const CARGO_LOG_BUILDS_MAX: usize = 64;
const CARGO_LOG_COMMANDS_MAX: usize = 256;

const CHECK_BUDGET_SECONDS: f64 = 300.0;
const CI_MIN_SAMPLES: u32 = 5;
const CI_MIN_WEEKLY_MINUTES: f64 = 10.0;
const FLAKY_CHECK_MIN_RATE: f64 = 0.05;
const QUEUE_WAIT_P95_MIN_SECONDS: f64 = 60.0;
const CACHE_RUNS_PER_CHECK: u32 = 8;
const CARGO_CACHE_MISS_MIN_EXTERNAL_CRATES: u32 = 5;
const FUZZ_CRASH_RATE_MIN_RUNS: u32 = 3;
const FUZZ_CRASH_RATE_THRESHOLD: f64 = 0.20;
const FUZZ_EXEC_REGRESSION_DROP_RATIO: f64 = 0.30;
const FUZZ_EXEC_REGRESSION_MIN_PREV: u64 = 100;
const FUZZ_STAGNANT_MIN_RUNS: u32 = 3;
const FUZZ_STAGNANT_MIN_EXECS: u64 = 10_000;
const MUTATION_CLUSTER_MIN_SURVIVORS: u32 = 2;
const MUTATION_CLUSTER_TOP_MAX: usize = 5;
const MUTATION_REFLECT_WINDOW_DAYS: i16 = 1;
const MUTATION_REFLECT_MIN_RUNS: i32 = 1;
const SUGGESTIONS_PER_PROJECT_MAX: usize = 64;
const SENTINEL_LABELS_SCAN_MAX: usize = 64;
const _: () = assert!(SUGGEST_WINDOW_DAYS_DEFAULT >= 1);
const _: () = assert!(RECENT_DAYS_MAX >= 1);
const _: () = assert!(RECENT_DAYS_MAX < SUGGEST_WINDOW_DAYS_DEFAULT);
const _: () = assert!(CARGO_SCAN_CHECKS_MAX > 0);
const _: () = assert!(CARGO_LOG_SCAN_BYTES_MAX > 0);
const _: () = assert!(MUTATION_CLUSTER_TOP_MAX > 0);
const _: () = assert!(SUGGESTIONS_PER_PROJECT_MAX > 0);
const _: () = assert!(SENTINEL_LABELS_SCAN_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzCrashSignal {
    pub signature: String,
    pub target_name: String,
    pub kind: String,
    pub occurrence_count: u32,
    pub artifact_public_id: Option<database::types::Uuidv7>,
    pub error_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzTargetRunStats {
    pub target_name: String,
    pub total_runs: u32,
    pub crashed_runs: u32,
    pub latest_execs_per_sec: Option<u64>,
    pub previous_execs_per_sec: Option<u64>,
    pub stagnant_runs: u32,
    pub latest_executions: Option<u64>,
    pub latest_coverage_edges: Option<u64>,
    pub latest_corpus_files: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationClusterSignal {
    pub package: String,
    pub file: String,
    pub function_name: Option<String>,
    pub surviving_count: u32,
    pub total_mutants: u32,
    pub priority_tier: crate::mutants::PriorityTier,
    pub priority_score: u32,
    pub mutant_kinds: Vec<crate::mutants::MutantKindCount>,
    pub sample_survivors: Vec<String>,
    pub sample_diffs: Vec<String>,
    pub exclude_re: String,
    pub run_id: Option<database::types::RunId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CargoCacheMissSignal {
    pub check_name: String,
    pub run_id: database::types::RunId,
    pub external_crates: u32,
    pub rebuild_seconds: f64,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SentinelFindingSignal {
    pub fingerprint: String,
    pub probe: String,
    pub kind: database::types::sentinel::SentinelProbeKind,
    pub subject: String,
    pub severity: database::types::sentinel::SentinelSeverity,
    pub title: String,
    pub evidence_json: serde_json::Value,
    pub sighting_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceAnomalySignal {
    pub fingerprint: String,
    pub service: String,
    pub span_name: String,
    pub p95_ms: f64,
    pub error_rate: f64,
    pub sample_count: u32,
    pub query: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SuggestionInputs {
    pub project_slug: String,
    pub window_days: crate::insights::BaselineDays,
    pub recent_days: crate::insights::BaselineDays,
    pub window_end: time::OffsetDateTime,
    pub current_checks: Option<std::collections::BTreeSet<String>>,
    pub daily_durations:
        std::collections::BTreeMap<String, Vec<crate::performance::DailyDurationPoint>>,
    pub slow_steps: std::collections::BTreeMap<String, String>,
    pub successful_runs: std::collections::BTreeMap<String, u32>,
    pub scanned_checks: std::collections::BTreeSet<String>,
    pub check_duration_series: Vec<crate::performance::CheckDurationSeries>,
    pub flaky_checks: Vec<crate::performance::FlakyCheckSummary>,
    pub fuzz_crashes: Vec<FuzzCrashSignal>,
    pub fuzz_targets: Vec<FuzzTargetRunStats>,
    pub mutation_clusters: Vec<MutationClusterSignal>,
    pub cargo_cache_misses: Vec<CargoCacheMissSignal>,
    pub sentinel_findings: Vec<SentinelFindingSignal>,
    pub trace_anomalies: Vec<TraceAnomalySignal>,
    pub outcome_history: std::collections::BTreeMap<
        database::types::insights::InsightSignalKind,
        database::queries::insights::SignalOutcomeCounts,
    >,
}

fn is_batch_check(name: &str) -> bool {
    database::types::JobKind::BATCH
        .iter()
        .any(|kind| name.strip_prefix(kind.as_str()).is_some_and(|target| target.starts_with(':')))
}

impl SuggestionInputs {
    fn is_removed(&self, check: &str) -> bool {
        !is_batch_check(check)
            && self.current_checks.as_ref().is_some_and(|current| !current.contains(check))
    }

    fn recent_period(&self) -> String {
        recheck::recent_period(self.window_end, self.recent_days)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SuggestedInsight {
    pub signal_kind: database::types::insights::InsightSignalKind,
    pub fingerprint: database::types::insights::InsightFingerprint,
    pub target: database::types::insights::InsightTarget,
    pub title: database::types::insights::InsightTitle,
    pub summary: database::types::insights::InsightSummary,
    pub action: database::types::insights::InsightAction,
    pub evidence: database::types::insights::InsightEvidence,
    pub options: database::types::insights::InsightOptions,
    pub expected_impact: database::types::insights::InsightExpectedImpact,
    pub confidence: database::types::insights::InsightConfidence,
    pub rank_score: database::types::insights::InsightRankScore,
    pub baseline_value: database::types::insights::MetricValue,
    pub baseline_days: crate::insights::BaselineDays,
    pub baseline_sample_count: database::types::NonNegativeInteger,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SweepSummary {
    pub projects_scanned: u32,
    pub suggestions_generated: u32,
    pub created: u32,
    pub updated: u32,
    pub skipped: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum SweepProjectOutcome {
    Swept(SweepSummary),
    ProjectNotFound,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CargoCacheMissHit {
    pub external_crates: u32,
    pub rebuild_seconds: f64,
    pub command: String,
}

fn sanitize_single_line(raw: &str, max_bytes: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_bytes));
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        let extra = usize::from(pending_space) + ch.len_utf8();
        if out.len() + extra > max_bytes {
            break;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    if out.is_empty() {
        out.push('-');
    }
    assert!(out.len() <= max_bytes);
    out
}

fn sanitize_fingerprint(prefix: &str, key: &str) -> database::types::insights::InsightFingerprint {
    let mut out = String::with_capacity(database::types::insights::INSIGHT_FINGERPRINT_BYTES_MAX);
    for ch in prefix.chars().chain(std::iter::once(':')).chain(key.chars()) {
        let lower = ch.to_ascii_lowercase();
        let mapped = if matches!(lower, 'a'..='z' | '0'..='9' | '.' | '_' | ':' | '/' | '-') {
            lower
        } else {
            '-'
        };
        if out.len() >= database::types::insights::INSIGHT_FINGERPRINT_BYTES_MAX {
            break;
        }
        out.push(mapped);
    }
    let trimmed = out.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    let candidate =
        if trimmed.is_empty() { "signal:unknown".to_owned() } else { trimmed.to_owned() };
    database::types::insights::InsightFingerprint::parse(candidate)
        .unwrap_or_else(|_| unreachable!("sanitized fingerprint matches InsightFingerprint bounds"))
}

fn check_fingerprint(prefix: &str, name: &str) -> database::types::insights::InsightFingerprint {
    if let Ok(key) =
        database::types::insights::InsightFingerprint::parse(format!("{prefix}:{name}"))
    {
        return key;
    }
    let digest: [u8; 32] = <sha2::Sha256 as sha2::Digest>::digest(name.as_bytes()).into();
    let hex = database::types::nix_cache::encode_hex_sha256(&digest.into());
    database::types::insights::InsightFingerprint::parse(format!("{prefix}::{hex}"))
        .unwrap_or_else(|_| unreachable!("check prefix and digest fit the fingerprint"))
}

fn make_title(raw: &str) -> database::types::insights::InsightTitle {
    let clean = sanitize_single_line(raw, database::types::insights::INSIGHT_TITLE_BYTES_MAX);
    database::types::insights::InsightTitle::parse(clean)
        .unwrap_or_else(|_| unreachable!("sanitized title is valid"))
}

fn make_summary(raw: &str) -> database::types::insights::InsightSummary {
    let clean = sanitize_single_line(raw, database::types::insights::INSIGHT_SUMMARY_BYTES_MAX);
    database::types::insights::InsightSummary::parse(clean)
        .unwrap_or_else(|_| unreachable!("sanitized summary is valid"))
}

fn make_action(raw: &str) -> database::types::insights::InsightAction {
    let clean = sanitize_single_line(raw, database::types::insights::INSIGHT_ACTION_BYTES_MAX);
    database::types::insights::InsightAction::parse(clean)
        .unwrap_or_else(|_| unreachable!("sanitized action is valid"))
}

fn make_impact(raw: &str) -> database::types::insights::InsightExpectedImpact {
    let clean =
        sanitize_single_line(raw, database::types::insights::INSIGHT_EXPECTED_IMPACT_BYTES_MAX);
    database::types::insights::InsightExpectedImpact::parse(clean)
        .unwrap_or_else(|_| unreachable!("sanitized expected impact is valid"))
}

fn make_confidence(raw: f64) -> database::types::insights::InsightConfidence {
    let clamped = if raw.is_finite() { raw.clamp(0.1, 0.99) } else { 0.5 };
    database::types::insights::InsightConfidence::try_new(clamped)
        .unwrap_or_else(|_| unreachable!("clamped confidence is valid"))
}

fn make_rank(
    base_score: f64,
    confidence: database::types::insights::InsightConfidence,
    signal_kind: database::types::insights::InsightSignalKind,
    history: &std::collections::BTreeMap<
        database::types::insights::InsightSignalKind,
        database::queries::insights::SignalOutcomeCounts,
    >,
) -> database::types::insights::InsightRankScore {
    let multiplier = history.get(&signal_kind).map_or(1.0, |counts| {
        let total = counts.improved.saturating_add(counts.no_change).saturating_add(counts.worse);
        if total == 0 {
            1.0
        } else {
            let positive = f64::from(counts.improved) / f64::from(total);
            (0.7 + 0.5 * positive).clamp(0.7, 1.2)
        }
    });
    let safe_base = if base_score.is_finite() { base_score.max(0.0) } else { 0.0 };
    let raw = (safe_base * confidence.get() * multiplier).max(0.0);
    let score = database::types::insights::InsightRankScore::try_new(if raw.is_finite() {
        raw
    } else {
        0.0
    })
    .unwrap_or_else(|_| unreachable!("non-negative finite rank score is valid"));
    assert!(score.get().is_finite());
    assert!(score.get() >= 0.0);
    score
}

fn make_option(
    title: &str,
    tradeoffs: &str,
    effort: database::types::insights::OptionEffort,
    recommended: bool,
) -> database::types::insights::InsightOption {
    database::types::insights::InsightOption::try_new(
        sanitize_single_line(title, database::types::insights::INSIGHT_OPTION_TITLE_BYTES_MAX),
        sanitize_single_line(
            tradeoffs,
            database::types::insights::INSIGHT_OPTION_TRADEOFFS_BYTES_MAX,
        ),
        effort,
        recommended,
    )
    .unwrap_or_else(|_| unreachable!("sanitized option satisfies InsightOption bounds"))
}

fn make_evidence(
    summary: &str,
    metric_name: Option<&str>,
    query: Option<&str>,
    link: Option<&str>,
    link_label: Option<&str>,
    sample_count: u32,
    details: Vec<String>,
) -> database::types::insights::InsightEvidence {
    let clean_summary = sanitize_single_line(
        summary,
        database::types::insights::INSIGHT_EVIDENCE_SUMMARY_BYTES_MAX,
    );
    let clean_metric = metric_name.map(|raw| sanitize_single_line(raw, 128));
    let clean_query = query.map(|raw| {
        sanitize_single_line(raw, database::types::insights::INSIGHT_EVIDENCE_QUERY_BYTES_MAX)
    });
    let clean_link =
        link.filter(|raw| database::types::insights::is_safe_evidence_link(raw)).map(str::to_owned);
    let clean_label = link_label.map(|raw| sanitize_single_line(raw, 128));
    let clean_details: Vec<String> = details
        .into_iter()
        .take(database::types::insights::INSIGHT_EVIDENCE_DETAILS_MAX)
        .map(|entry| {
            sanitize_single_line(
                &entry,
                database::types::insights::INSIGHT_EVIDENCE_DETAIL_BYTES_MAX,
            )
        })
        .collect();
    database::types::insights::InsightEvidence::try_new(
        database::types::insights::InsightEvidenceInput {
            summary: clean_summary,
            metric_name: clean_metric,
            query: clean_query,
            link: clean_link,
            link_label: clean_label,
            sample_count,
            details: clean_details,
        },
    )
    .unwrap_or_else(|_| unreachable!("sanitized evidence satisfies InsightEvidence bounds"))
}

fn make_options(
    options: Vec<database::types::insights::InsightOption>,
) -> database::types::insights::InsightOptions {
    assert!((2..=3).contains(&options.len()));
    assert_eq!(options.iter().filter(|opt| opt.recommended()).count(), 1);
    database::types::insights::InsightOptions::try_new(options)
        .unwrap_or_else(|_| unreachable!("sanitized options are valid"))
}

fn make_sample_count(count: u32) -> database::types::NonNegativeInteger {
    let capped = i32::try_from(count).unwrap_or(i32::MAX);
    database::types::NonNegativeInteger::try_from(capped)
        .unwrap_or_else(|_| unreachable!("non-negative i32 fits NonNegativeInteger"))
}

fn check_or_project_scope(name: &str) -> database::types::insights::InsightScope {
    database::types::JobName::try_from(name.to_owned()).map_or(
        database::types::insights::InsightScope::Project,
        database::types::insights::InsightScope::Check,
    )
}

fn format_duration_brief(seconds: f64) -> String {
    if seconds >= 60.0 { format!("{:.1}m", seconds / 60.0) } else { format!("{seconds:.0}s") }
}

fn severity_label(severity: database::types::sentinel::SentinelSeverity) -> &'static str {
    match severity {
        database::types::sentinel::SentinelSeverity::Info => "info",
        database::types::sentinel::SentinelSeverity::Warning => "warning",
        database::types::sentinel::SentinelSeverity::Critical => "critical",
    }
}

fn probe_kind_label(kind: database::types::sentinel::SentinelProbeKind) -> &'static str {
    match kind {
        database::types::sentinel::SentinelProbeKind::Metric => "metric",
        database::types::sentinel::SentinelProbeKind::Logs => "logs",
        database::types::sentinel::SentinelProbeKind::Alert => "alert",
        database::types::sentinel::SentinelProbeKind::Failures => "failures",
        database::types::sentinel::SentinelProbeKind::Mutants => "mutants",
        database::types::sentinel::SentinelProbeKind::Crash => "crash",
        database::types::sentinel::SentinelProbeKind::Traces => "traces",
    }
}

fn is_trace_finding(finding: &SentinelFindingSignal) -> bool {
    if finding.kind == database::types::sentinel::SentinelProbeKind::Traces {
        return true;
    }
    let probe_lower = finding.probe.to_ascii_lowercase();
    if probe_lower.contains("tempo")
        || probe_lower.contains("trace")
        || probe_lower.contains("span")
    {
        return true;
    }
    if finding.evidence_json["kind"].as_str() == Some("traces") {
        return true;
    }
    if let Some(uid) = finding.evidence_json["datasource_uid"].as_str()
        && uid.to_ascii_lowercase().contains("tempo")
    {
        return true;
    }
    if let Some(query) = finding.evidence_json["query"].as_str() {
        let lower = query.to_ascii_lowercase();
        if lower.contains("traces_spanmetrics")
            || lower.contains("span_duration")
            || lower.contains("tempo")
        {
            return true;
        }
    }
    finding.evidence_json.get("span_name").is_some()
        || finding.evidence_json.get("trace_id").is_some()
}

fn suggest_fuzzing(inputs: &SuggestionInputs, out: &mut Vec<SuggestedInsight>) {
    let kind = database::types::insights::InsightSignalKind::Fuzz;
    for crash in &inputs.fuzz_crashes {
        let fp = sanitize_fingerprint("fuzz:crash", &crash.signature);
        let metric = database::types::insights::InsightMetric::FailureRate;
        let scope = check_or_project_scope(&format!("fuzz:{}", crash.target_name));
        let target = database::types::insights::InsightTarget::try_new(metric, scope)
            .unwrap_or_else(|_| unreachable!("FailureRate accepts check and project scopes"));
        let baseline_value = database::types::insights::MetricValue::try_new(metric, 1.0)
            .unwrap_or_else(|_| unreachable!("1.0 is valid ratio"));
        let confidence = make_confidence(0.75 + (f64::from(crash.occurrence_count.min(10)) * 0.02));
        let rank_score = make_rank(
            95.0 + f64::from(crash.occurrence_count.min(20)),
            confidence,
            kind,
            &inputs.outcome_history,
        );
        let link = crash.artifact_public_id.map_or_else(
            || format!("/projects/{}/fuzzing", inputs.project_slug),
            |id| format!("/projects/{}/crashes/{}", inputs.project_slug, *id),
        );
        let mut details = vec![
            format!("target: {}", crash.target_name),
            format!("kind: {}", crash.kind),
            format!("occurrences: {}", crash.occurrence_count),
        ];
        if let Some(err) = crash.error_summary.as_deref() {
            details.push(sanitize_single_line(err, 220));
        }
        let query =
            format!("fuzz_target=\"{}\" signature=\"{}\"", crash.target_name, crash.signature);
        let evidence = make_evidence(
            &format!(
                "Unacknowledged {} crash in fuzz target {} ({} occurrence(s), signature {}).",
                crash.kind, crash.target_name, crash.occurrence_count, crash.signature
            ),
            Some("fuzz_unacknowledged_crashes"),
            Some(&query),
            Some(&link),
            Some("Inspect crash report"),
            crash.occurrence_count.max(1),
            details,
        );
        let options = make_options(vec![
            make_option(
                "Fix root cause and lock reproducer as a regression test",
                "Eliminates the crash permanently and prevents regressions; \
                 requires debugging and code review.",
                database::types::insights::OptionEffort::Medium,
                true,
            ),
            make_option(
                "Add strict input boundary guard before the panicking path",
                "Fast mitigation with low blast radius, but may mask deeper invariant violations.",
                database::types::insights::OptionEffort::Low,
                false,
            ),
            make_option(
                "Minimize crash input and add to checked-in seed corpus",
                "Speeds up local reproduction and CI replay, but does not resolve the crash alone.",
                database::types::insights::OptionEffort::Low,
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&format!(
                "Fix {} crash in fuzz target {}",
                crash.kind, crash.target_name
            )),
            summary: make_summary(&format!(
                "Fuzzing found {} unacknowledged {} crash occurrence(s) in {}.",
                crash.occurrence_count, crash.kind, crash.target_name
            )),
            action: make_action(&format!(
                "Reproduce and fix crash {} in fuzz target {} and commit a regression test.",
                crash.signature, crash.target_name
            )),
            evidence,
            options,
            expected_impact: make_impact(&format!(
                "Eliminate {} recurring fuzz crash(es) on {}",
                crash.occurrence_count, crash.target_name
            )),
            confidence,
            rank_score,
            baseline_value,
            baseline_days: inputs.window_days,
            baseline_sample_count: make_sample_count(crash.occurrence_count.max(1)),
        });
    }

    for target_stats in &inputs.fuzz_targets {
        if target_stats.total_runs >= FUZZ_CRASH_RATE_MIN_RUNS {
            let crash_rate = (f64::from(target_stats.crashed_runs)
                / f64::from(target_stats.total_runs))
            .clamp(0.0, 1.0);
            if crash_rate >= FUZZ_CRASH_RATE_THRESHOLD {
                let fp = sanitize_fingerprint("fuzz:crash-rate", &target_stats.target_name);
                let metric = database::types::insights::InsightMetric::FailureRate;
                let scope = check_or_project_scope(&format!("fuzz:{}", target_stats.target_name));
                let target = database::types::insights::InsightTarget::try_new(metric, scope)
                    .unwrap_or_else(|_| unreachable!("FailureRate accepts check/project"));
                let baseline_value =
                    database::types::insights::MetricValue::try_new(metric, crash_rate)
                        .unwrap_or_else(|_| unreachable!("clamped ratio is valid"));
                let confidence =
                    make_confidence(0.65 + (f64::from(target_stats.total_runs.min(10)) * 0.025));
                let rank_score =
                    make_rank(75.0 + crash_rate * 30.0, confidence, kind, &inputs.outcome_history);
                let query = format!("fuzz_target=\"{}\"", target_stats.target_name);
                let link = format!("/projects/{}/fuzzing", inputs.project_slug);
                let evidence = make_evidence(
                    &format!(
                        "Fuzz target {} crashed in {}/{} recent runs ({:.0}% crash rate).",
                        target_stats.target_name,
                        target_stats.crashed_runs,
                        target_stats.total_runs,
                        crash_rate * 100.0
                    ),
                    Some("fuzz_crash_rate"),
                    Some(&query),
                    Some(&link),
                    Some("View fuzzing targets"),
                    target_stats.total_runs,
                    vec![format!(
                        "crashed runs: {}/{}",
                        target_stats.crashed_runs, target_stats.total_runs
                    )],
                );
                let options = make_options(vec![
                    make_option(
                        "Triage and fix the highest-frequency crash signature",
                        "Restores productive fuzzing time and stops repeated slot failures; \
                         requires root-cause fix.",
                        database::types::insights::OptionEffort::Medium,
                        true,
                    ),
                    make_option(
                        "Split harness into smaller parser and state-machine targets",
                        "Isolates noisy panics from deeper coverage exploration; \
                         adds target maintenance.",
                        database::types::insights::OptionEffort::High,
                        false,
                    ),
                    make_option(
                        "Add timeout/allocation guardrails in fuzz harness",
                        "Prevents OOM/timeout noise quickly, though real bugs must still be fixed.",
                        database::types::insights::OptionEffort::Low,
                        false,
                    ),
                ]);
                out.push(SuggestedInsight {
                    signal_kind: kind,
                    fingerprint: fp,
                    target,
                    title: make_title(&format!(
                        "Reduce {:.0}% crash rate on fuzz target {}",
                        crash_rate * 100.0,
                        target_stats.target_name
                    )),
                    summary: make_summary(&format!(
                        "{} failed {}/{} recent fuzz runs.",
                        target_stats.target_name,
                        target_stats.crashed_runs,
                        target_stats.total_runs
                    )),
                    action: make_action(&format!(
                        "Resolve recurring crashes in fuzz target {} \
                         so batch slots explore new coverage.",
                        target_stats.target_name
                    )),
                    evidence,
                    options,
                    expected_impact: make_impact(&format!(
                        "Drop {} crash rate from {:.0}% to <5%",
                        target_stats.target_name,
                        crash_rate * 100.0
                    )),
                    confidence,
                    rank_score,
                    baseline_value,
                    baseline_days: inputs.window_days,
                    baseline_sample_count: make_sample_count(target_stats.total_runs),
                });
            }
        }

        if let (Some(latest), Some(previous)) =
            (target_stats.latest_execs_per_sec, target_stats.previous_execs_per_sec)
            && previous >= FUZZ_EXEC_REGRESSION_MIN_PREV
            && latest < previous
        {
            let drop_bps =
                u128::from(previous - latest).saturating_mul(10_000) / u128::from(previous);
            let drop_ratio = f64::from(u32::try_from(drop_bps).unwrap_or(10_000)) / 10_000.0;
            if drop_ratio >= FUZZ_EXEC_REGRESSION_DROP_RATIO {
                let fp = sanitize_fingerprint("fuzz:exec-rate", &target_stats.target_name);
                let metric = database::types::insights::InsightMetric::JobDurationP95;
                let scope = check_or_project_scope(&format!("fuzz:{}", target_stats.target_name));
                let target = database::types::insights::InsightTarget::try_new(metric, scope)
                    .unwrap_or_else(|_| unreachable!("JobDurationP95 accepts check/project"));
                let baseline_value =
                    database::types::insights::MetricValue::try_new(metric, drop_ratio * 100.0)
                        .unwrap_or_else(|_| unreachable!("non-negative finite value is valid"));
                let confidence = make_confidence(0.72);
                let rank_score =
                    make_rank(62.0 + drop_ratio * 25.0, confidence, kind, &inputs.outcome_history);
                let query = format!("fuzz_target=\"{}\"", target_stats.target_name);
                let link = format!("/projects/{}/fuzzing", inputs.project_slug);
                let evidence = make_evidence(
                    &format!(
                        "Fuzz target {} exec rate dropped {:.0}% ({} -> {} exec/s).",
                        target_stats.target_name,
                        drop_ratio * 100.0,
                        previous,
                        latest
                    ),
                    Some("fuzz_execs_per_sec"),
                    Some(&query),
                    Some(&link),
                    Some("View fuzzing telemetry"),
                    target_stats.total_runs.max(2),
                    vec![
                        format!("previous exec/s: {previous}"),
                        format!("latest exec/s: {latest}"),
                    ],
                );
                let options = make_options(vec![
                    make_option(
                        "Profile hot allocations or quadratic loops introduced in harness",
                        "Restores fuzz throughput directly; needs flamegraph or perf comparison.",
                        database::types::insights::OptionEffort::Medium,
                        true,
                    ),
                    make_option(
                        "Bound max_len and skip oversized inputs in fuzz harness",
                        "Immediately recovers exec/s, but narrows maximum input size explored.",
                        database::types::insights::OptionEffort::Low,
                        false,
                    ),
                    make_option(
                        "Minimize bloated corpus entries slowing per-iteration replay",
                        "Reduces corpus overhead without code edits; \
                         may need periodic re-minimization.",
                        database::types::insights::OptionEffort::Low,
                        false,
                    ),
                ]);
                out.push(SuggestedInsight {
                    signal_kind: kind,
                    fingerprint: fp,
                    target,
                    title: make_title(&format!(
                        "Recover {:.0}% exec-rate drop on fuzz target {}",
                        drop_ratio * 100.0,
                        target_stats.target_name
                    )),
                    summary: make_summary(&format!(
                        "Throughput on {} regressed from {} to {} exec/s.",
                        target_stats.target_name, previous, latest
                    )),
                    action: make_action(&format!(
                        "Profile and restore fuzz throughput on {} (down {:.0}% from {} exec/s).",
                        target_stats.target_name,
                        drop_ratio * 100.0,
                        previous
                    )),
                    evidence,
                    options,
                    expected_impact: make_impact(&format!(
                        "Restore ~{} exec/s throughput on {}",
                        previous, target_stats.target_name
                    )),
                    confidence,
                    rank_score,
                    baseline_value,
                    baseline_days: inputs.window_days,
                    baseline_sample_count: make_sample_count(target_stats.total_runs.max(2)),
                });
            }
        }

        if target_stats.stagnant_runs >= FUZZ_STAGNANT_MIN_RUNS
            && target_stats.latest_executions.unwrap_or(0) >= FUZZ_STAGNANT_MIN_EXECS
        {
            let fp = sanitize_fingerprint("fuzz:stagnant-corpus", &target_stats.target_name);
            let metric = database::types::insights::InsightMetric::FailureRate;
            let scope = check_or_project_scope(&format!("fuzz:{}", target_stats.target_name));
            let target = database::types::insights::InsightTarget::try_new(metric, scope)
                .unwrap_or_else(|_| unreachable!("FailureRate accepts check/project"));
            let baseline_value = database::types::insights::MetricValue::try_new(metric, 0.0)
                .unwrap_or_else(|_| unreachable!("0.0 is valid"));
            let confidence = make_confidence(0.68);
            let rank_score = make_rank(52.0, confidence, kind, &inputs.outcome_history);
            let edges = target_stats.latest_coverage_edges.unwrap_or(0);
            let files = target_stats.latest_corpus_files.unwrap_or(0);
            let execs = target_stats.latest_executions.unwrap_or(0);
            let query = format!("fuzz_target=\"{}\"", target_stats.target_name);
            let link = format!("/projects/{}/fuzzing", inputs.project_slug);
            let evidence = make_evidence(
                &format!(
                    "Fuzz target {} had no coverage edge growth across {} consecutive runs \
                     ({} edges, {} corpus files, {} execs).",
                    target_stats.target_name, target_stats.stagnant_runs, edges, files, execs
                ),
                Some("fuzz_coverage_edges"),
                Some(&query),
                Some(&link),
                Some("Inspect fuzz corpus"),
                target_stats.stagnant_runs,
                vec![
                    format!("stagnant runs: {}", target_stats.stagnant_runs),
                    format!("coverage edges: {edges}"),
                    format!("corpus files: {files}"),
                ],
            );
            let options = make_options(vec![
                make_option(
                    "Add realistic seed inputs and a libFuzzer dictionary",
                    "Unblocks magic-byte/header parsing quickly with low code risk.",
                    database::types::insights::OptionEffort::Low,
                    true,
                ),
                make_option(
                    "Switch target to structure-aware Arbitrary input generation",
                    "Reaches deep semantic branches much faster; requires updating harness types.",
                    database::types::insights::OptionEffort::Medium,
                    false,
                ),
                make_option(
                    "Reduce fuzzing slot frequency for saturated target",
                    "Frees worker budget for active targets, but lowers chance of rare deep bugs.",
                    database::types::insights::OptionEffort::Low,
                    false,
                ),
            ]);
            out.push(SuggestedInsight {
                signal_kind: kind,
                fingerprint: fp,
                target,
                title: make_title(&format!(
                    "Unblock stagnant fuzz corpus on {}",
                    target_stats.target_name
                )),
                summary: make_summary(&format!(
                    "Coverage edges stalled at {} over {} runs of {}.",
                    edges, target_stats.stagnant_runs, target_stats.target_name
                )),
                action: make_action(&format!(
                    "Enrich seeds or use structure-aware fuzzing for {} \
                     to break past {} coverage edges.",
                    target_stats.target_name, edges
                )),
                evidence,
                options,
                expected_impact: make_impact(&format!(
                    "Resume coverage edge growth on {}",
                    target_stats.target_name
                )),
                confidence,
                rank_score,
                baseline_value,
                baseline_days: inputs.window_days,
                baseline_sample_count: make_sample_count(target_stats.stagnant_runs),
            });
        }
    }
}

fn suggest_mutation(inputs: &SuggestionInputs, out: &mut Vec<SuggestedInsight>) {
    let kind = database::types::insights::InsightSignalKind::Mutation;
    let mut ranked_clusters: Vec<&MutationClusterSignal> = inputs
        .mutation_clusters
        .iter()
        .filter(|cluster| {
            cluster.surviving_count >= MUTATION_CLUSTER_MIN_SURVIVORS
                || (cluster.surviving_count >= 1
                    && cluster.priority_tier >= crate::mutants::PriorityTier::Security)
        })
        .collect();
    ranked_clusters.sort_by(|left, right| {
        right
            .priority_score
            .cmp(&left.priority_score)
            .then_with(|| right.priority_tier.cmp(&left.priority_tier))
            .then_with(|| right.surviving_count.cmp(&left.surviving_count))
            .then_with(|| left.package.cmp(&right.package))
            .then_with(|| left.file.cmp(&right.file))
            .then_with(|| left.function_name.cmp(&right.function_name))
    });
    for cluster in ranked_clusters.into_iter().take(MUTATION_CLUSTER_TOP_MAX) {
        let fp = crate::mutants::cluster_fingerprint(
            &cluster.package,
            &cluster.file,
            cluster.function_name.as_deref(),
        );
        let metric = database::types::insights::InsightMetric::MutationClusterSurvivors;
        let target = database::types::insights::InsightTarget::try_new(
            metric,
            database::types::insights::InsightScope::Project,
        )
        .unwrap_or_else(|_| unreachable!("MutationClusterSurvivors accepts Project scope"));
        let baseline_value = database::types::insights::MetricValue::try_new(
            metric,
            f64::from(cluster.surviving_count),
        )
        .unwrap_or_else(|_| unreachable!("u32 survivor count is non-negative finite"));
        let confidence =
            make_confidence(0.72 + (f64::from(cluster.surviving_count.min(10)) * 0.025));
        let rank_score = make_rank(
            55.0 + f64::from(cluster.priority_score.min(120)),
            confidence,
            kind,
            &inputs.outcome_history,
        );
        let cluster_label = match cluster.function_name.as_deref() {
            Some(fn_name) if !fn_name.trim().is_empty() => {
                format!("{}::{}", cluster.file, fn_name.trim())
            },
            _ => cluster.file.clone(),
        };
        let survivor_noun =
            if cluster.surviving_count == 1 { "surviving mutant" } else { "surviving mutants" };
        let kinds_summary = if cluster.mutant_kinds.is_empty() {
            String::new()
        } else {
            cluster
                .mutant_kinds
                .iter()
                .take(4)
                .map(|entry| format!("{} ({})", entry.kind, entry.count))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut details = vec![
            format!("package: {}", cluster.package),
            format!(
                "priority: {} (score {})",
                cluster.priority_tier.as_str(),
                cluster.priority_score
            ),
        ];
        if !kinds_summary.is_empty() {
            details.push(format!("kinds: {kinds_summary}"));
        }
        if !cluster.exclude_re.is_empty() {
            details.push(format!("exclude_re: {}", cluster.exclude_re));
        }
        for sample in cluster.sample_survivors.iter().take(4) {
            details.push(sanitize_single_line(sample, 220));
        }
        for diff in cluster.sample_diffs.iter().take(2) {
            let clean_diff = sanitize_single_line(diff, 210);
            if clean_diff != "-" {
                details.push(format!("diff: {clean_diff}"));
            }
        }
        let query = match cluster.function_name.as_deref() {
            Some(fn_name) if !fn_name.trim().is_empty() => format!(
                "package=\"{}\" file=\"{}\" function=\"{}\"",
                cluster.package,
                cluster.file,
                fn_name.trim()
            ),
            _ => format!("package=\"{}\" file=\"{}\"", cluster.package, cluster.file),
        };
        let link = format!("/projects/{}/mutants", inputs.project_slug);
        let evidence = make_evidence(
            &format!(
                "{} {} clustered in {} (package {}, {} priority).",
                cluster.surviving_count,
                survivor_noun,
                cluster_label,
                cluster.package,
                cluster.priority_tier.as_str(),
            ),
            Some("mutation_cluster_survivors"),
            Some(&query),
            Some(&link),
            Some("Inspect surviving mutant cluster"),
            cluster.surviving_count,
            details,
        );
        let exclude_hint = if cluster.exclude_re.is_empty() {
            "exclude_re".to_owned()
        } else {
            format!("exclude_re '{}'", cluster.exclude_re)
        };
        let options = make_options(vec![
            make_option(
                &format!("Add behavioral or invariant test for {cluster_label}"),
                &format!(
                    "Directly kills all {} {} in this cluster with minimal production risk; \
                     locks the contract against regressions.",
                    cluster.surviving_count, survivor_noun
                ),
                database::types::insights::OptionEffort::Medium,
                true,
            ),
            make_option(
                &format!("Delete dead or unreachable branch in {cluster_label}"),
                "Removes untested code paths permanently and shrinks maintenance surface; \
                 verify no edge-case callers rely on the branch.",
                database::types::insights::OptionEffort::Medium,
                false,
            ),
            make_option(
                "Exclude as equivalent in .cargo/mutants.toml",
                &format!(
                    "Mutes provably equivalent mutants cleanly in git via {exclude_hint}; \
                     review carefully so real test gaps are not hidden."
                ),
                database::types::insights::OptionEffort::Low,
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&format!(
                "Kill {} {} in {cluster_label}",
                cluster.surviving_count, survivor_noun
            )),
            summary: make_summary(&format!(
                "Offline mutation testing clustered {} actionable {} in {} ({}, {} priority).",
                cluster.surviving_count,
                survivor_noun,
                cluster_label,
                cluster.package,
                cluster.priority_tier.as_str()
            )),
            action: make_action(&format!(
                "Add a behavioral or invariant test covering the {} {} in {} (package {}).",
                cluster.surviving_count, survivor_noun, cluster_label, cluster.package
            )),
            evidence,
            options,
            expected_impact: make_impact(&format!(
                "Kill {} {} in {cluster_label}",
                cluster.surviving_count, survivor_noun
            )),
            confidence,
            rank_score,
            baseline_value,
            baseline_days: inputs.window_days,
            baseline_sample_count: make_sample_count(cluster.surviving_count),
        });
    }
}

fn weekly_rank(
    samples: u32,
    seconds: f64,
    days: crate::insights::BaselineDays,
) -> Option<database::types::insights::InsightRankScore> {
    let minutes = seconds * 7.0 / (60.0 * f64::from(days.days()));
    if samples < CI_MIN_SAMPLES || minutes < CI_MIN_WEEKLY_MINUTES {
        return None;
    }
    database::types::insights::InsightRankScore::try_new(minutes).ok()
}

fn weekly_impact(
    rank: database::types::insights::InsightRankScore,
) -> database::types::insights::InsightExpectedImpact {
    make_impact(&format!("~{:.1} min lost/week", rank.get()))
}

fn duration_trend(daily: &[crate::performance::DailyDurationPoint]) -> String {
    let mut days = daily.iter().filter_map(|day| Some((day.date, day.p95_seconds?)));
    if let Some((start, first)) = days.next()
        && let Some((end, last)) = days.next_back()
    {
        format!(
            "Daily p95 went from {} on {start} to {} on {end}.",
            format_duration_brief(first),
            format_duration_brief(last)
        )
    } else {
        "Trend unavailable. Fewer than two days have duration data.".to_owned()
    }
}

fn suggest_metrics_and_ci(inputs: &SuggestionInputs, out: &mut Vec<SuggestedInsight>) {
    let kind = database::types::insights::InsightSignalKind::Metrics;
    let period = inputs.recent_period();

    for slowest in &inputs.check_duration_series {
        if inputs.is_removed(&slowest.check_name) {
            continue;
        }
        let Some(p50) = slowest.p50_seconds.filter(|v| v.is_finite()) else { continue };
        let excess = (p50 - CHECK_BUDGET_SECONDS).max(0.0);
        let Some(rank_score) = weekly_rank(
            slowest.sample_count,
            excess * f64::from(slowest.sample_count),
            inputs.recent_days,
        ) else {
            continue;
        };
        let Some(p95) = slowest.p95_seconds.filter(|v| v.is_finite() && *v >= p50) else {
            continue;
        };
        let step = inputs.slow_steps.get(&slowest.check_name);
        let cause = step.map_or(
            "Step and derivation timings are missing from the sampled logs.",
            String::as_str,
        );
        let trend = duration_trend(
            inputs.daily_durations.get(&slowest.check_name).map_or(&[][..], Vec::as_slice),
        );
        let fp = check_fingerprint("metrics:slowest-check", &slowest.check_name);
        let metric = database::types::insights::InsightMetric::JobDurationP95;
        let scope = check_or_project_scope(&slowest.check_name);
        let target = database::types::insights::InsightTarget::try_new(metric, scope)
            .unwrap_or_else(|_| unreachable!("JobDurationP95 accepts check/project"));
        let baseline_value = database::types::insights::MetricValue::try_new(metric, p95)
            .unwrap_or_else(|_| unreachable!("p95 is non-negative finite"));
        let confidence = make_confidence(0.60 + (f64::from(slowest.sample_count.min(30)) * 0.012));
        let query = format!("project=\"{}\" check=\"{}\"", inputs.project_slug, slowest.check_name);
        let link =
            format!("/performance?project={}&check={}", inputs.project_slug, slowest.check_name);
        let evidence = make_evidence(
            &format!(
                "Check {} has p95 duration {} (p50 {}) across {} runs from {period}.",
                slowest.check_name,
                format_duration_brief(p95),
                format_duration_brief(p50),
                slowest.sample_count
            ),
            Some("job_duration_p95"),
            Some(&query),
            Some(&link),
            Some("View check duration trend"),
            slowest.sample_count,
            vec![
                format!(
                    "Median excess over 5 min was {} per run over {} days.",
                    format_duration_brief(excess),
                    inputs.recent_days.days()
                ),
                trend.clone(),
                cause.to_owned(),
            ],
        );
        let options = make_options(vec![
            make_option(
                "Compare per-step timings on a median run and a slow run",
                "Identifies the stage behind the delay when both runs have timings.",
                database::types::insights::OptionEffort::Low,
                step.is_some(),
            ),
            make_option(
                "Record per-step timings on the next run",
                "Adds instrumentation and makes nested builds visible.",
                database::types::insights::OptionEffort::Medium,
                step.is_none(),
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&format!(
                "{} exceeds the 5 min budget (p95 {})",
                slowest.check_name,
                format_duration_brief(p95)
            )),
            summary: make_summary(&trend),
            action: make_action(cause),
            evidence,
            options,
            expected_impact: weekly_impact(rank_score),
            confidence,
            rank_score,
            baseline_value,
            baseline_days: inputs.recent_days,
            baseline_sample_count: make_sample_count(slowest.sample_count),
        });
    }

    for flaky in inputs.flaky_checks.iter().filter(|check| {
        !inputs.is_removed(&check.check_name)
            && check.flaky_commits >= 1
            && check.evaluated_commits >= CI_MIN_SAMPLES
            && check.flaky_rate.is_finite()
            && check.flaky_rate >= FLAKY_CHECK_MIN_RATE
            && check.flaky_rate <= 1.0
    }) {
        let Some(duration) = inputs
            .check_duration_series
            .iter()
            .find(|series| series.check_name == flaky.check_name)
            .and_then(|series| series.p50_seconds)
        else {
            continue;
        };
        let Some(rank_score) = weekly_rank(
            flaky.evaluated_commits,
            duration * f64::from(flaky.flaky_commits),
            inputs.recent_days,
        ) else {
            continue;
        };
        let fp = check_fingerprint("metrics:flaky-check", &flaky.check_name);
        let metric = database::types::insights::InsightMetric::FlakyRate;
        let scope = check_or_project_scope(&flaky.check_name);
        let target = database::types::insights::InsightTarget::try_new(metric, scope)
            .unwrap_or_else(|_| unreachable!("FlakyRate accepts check/project"));
        let baseline_value =
            database::types::insights::MetricValue::try_new(metric, flaky.flaky_rate)
                .unwrap_or_else(|_| unreachable!("flaky_rate is in 0.0..=1.0"));
        let confidence =
            make_confidence(0.65 + (f64::from(flaky.evaluated_commits.min(20)) * 0.015));
        let query = format!("project=\"{}\" check=\"{}\"", inputs.project_slug, flaky.check_name);
        let link =
            format!("/performance?project={}&check={}", inputs.project_slug, flaky.check_name);
        let evidence = make_evidence(
            &format!(
                "Check {} flaked on {}/{} commits ({:.1}% flaky rate) from {period}.",
                flaky.check_name,
                flaky.flaky_commits,
                flaky.evaluated_commits,
                flaky.flaky_rate * 100.0
            ),
            Some("flaky_rate"),
            Some(&query),
            Some(&link),
            Some("View flaky check history"),
            flaky.evaluated_commits,
            vec![format!(
                "Estimated one {} rerun per flaky commit over {} days.",
                format_duration_brief(duration),
                inputs.recent_days.days()
            )],
        );
        let options = make_options(vec![
            make_option(
                "Compare the failing and passing logs for the same commit",
                "Uses existing logs but needs both attempts to be retained.",
                database::types::insights::OptionEffort::Low,
                true,
            ),
            make_option(
                "Replay the failing commit on the original worker",
                "Can reveal machine-specific failures at the cost of extra runs.",
                database::types::insights::OptionEffort::Medium,
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&format!(
                "Stabilize flaky check {} ({:.1}% flake rate)",
                flaky.check_name,
                flaky.flaky_rate * 100.0
            )),
            summary: make_summary(&format!(
                "{} failed then passed on the same commit in {}/{} commits.",
                flaky.check_name, flaky.flaky_commits, flaky.evaluated_commits
            )),
            action: make_action("Job outcomes do not identify the failing test or step."),
            evidence,
            options,
            expected_impact: weekly_impact(rank_score),
            confidence,
            rank_score,
            baseline_value,
            baseline_days: inputs.recent_days,
            baseline_sample_count: make_sample_count(flaky.evaluated_commits),
        });
    }

    let mut by_check = std::collections::BTreeMap::new();
    for miss in &inputs.cargo_cache_misses {
        if !inputs.is_removed(&miss.check_name)
            && miss.external_crates >= CARGO_CACHE_MISS_MIN_EXTERNAL_CRATES
            && miss.rebuild_seconds.is_finite()
            && miss.rebuild_seconds > 0.0
        {
            by_check
                .entry(&miss.check_name)
                .or_insert_with(std::collections::BTreeMap::new)
                .insert(miss.run_id, miss);
        }
    }
    for hits in by_check.values() {
        let Some(miss) = hits.values().next_back() else { continue };
        let count = u32::try_from(hits.len()).unwrap_or(u32::MAX);
        let total = hits.values().map(|hit| hit.rebuild_seconds).sum::<f64>();
        let Some(&runs) = inputs.successful_runs.get(&miss.check_name) else { continue };
        let scanned = runs.min(CACHE_RUNS_PER_CHECK);
        if scanned < count {
            continue;
        }
        let projected = total * f64::from(runs) / f64::from(scanned);
        let Some(rank_score) = weekly_rank(count, projected, inputs.recent_days) else { continue };
        let rebuild_seconds = total / f64::from(count);
        let fp = check_fingerprint("metrics:cargo-cache-miss", &miss.check_name);
        let metric = database::types::insights::InsightMetric::JobDurationP95;
        let scope = check_or_project_scope(&miss.check_name);
        let target = database::types::insights::InsightTarget::try_new(metric, scope)
            .unwrap_or_else(|_| unreachable!("JobDurationP95 accepts check/project"));
        let Some(series) = inputs
            .check_duration_series
            .iter()
            .find(|series| series.check_name == miss.check_name && series.sample_count >= count)
        else {
            continue;
        };
        let Some(baseline_value) = series.p95_seconds.and_then(|seconds| {
            database::types::insights::MetricValue::try_new(metric, seconds).ok()
        }) else {
            continue;
        };
        let confidence = make_confidence(0.82);
        let query = format!("check=\"{}\" command=\"{}\"", miss.check_name, miss.command);
        let link = format!("/runs/{}", *miss.run_id);
        let link_label = format!("Inspect run #{}", *miss.run_id);
        let evidence = make_evidence(
            &format!(
                "{} rebuilt external crates after restoring artifacts in {} runs from {period}.",
                miss.check_name, count
            ),
            Some("cargo_dependency_cache_miss"),
            Some(&query),
            Some(&link),
            Some(&link_label),
            count,
            vec![
                format!("Latest command rebuilt {} crates: {}", miss.external_crates, miss.command),
                format!("Mean build time on a miss: {}", format_duration_brief(rebuild_seconds)),
                format!(
                    "Projected {count} misses in {scanned} scans across {runs} successful runs."
                ),
            ],
        );
        let options = make_options(vec![
            make_option(
                "Align cargo flags, features, and RUSTFLAGS with the deps derivation",
                "Restores full dependency cache hits cleanly; \
                 requires auditing flake.nix check args.",
                database::types::insights::OptionEffort::Low,
                true,
            ),
            make_option(
                "Create a dedicated cargoArtifacts derivation for this check profile",
                "Guarantees cache alignment for specialized flags (e.g. clippy/test); \
                 adds one derivation.",
                database::types::insights::OptionEffort::Medium,
                false,
            ),
            make_option(
                "Verify Nix cache push and substituter hits for deps",
                "Fixes cold-worker rebuilds if cache uploads were skipped; \
                 needs cache diagnostics.",
                database::types::insights::OptionEffort::Low,
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&format!(
                "Repeated Cargo dependency rebuilds in {}",
                miss.check_name
            )),
            summary: make_summary(&format!(
                "{} runs averaged {} compiling after restoring cargoArtifacts.",
                count,
                format_duration_brief(rebuild_seconds)
            )),
            action: make_action(&format!(
                "Compare {} flags with the cached build. Run #{} rebuilt {} crates.",
                miss.command, *miss.run_id, miss.external_crates
            )),
            evidence,
            options,
            expected_impact: weekly_impact(rank_score),
            confidence,
            rank_score,
            baseline_value,
            baseline_days: inputs.recent_days,
            baseline_sample_count: make_sample_count(series.sample_count),
        });
    }
}

fn suggest_sentinel_signals(inputs: &SuggestionInputs, out: &mut Vec<SuggestedInsight>) {
    for finding in &inputs.sentinel_findings {
        if is_trace_finding(finding) {
            let kind = database::types::insights::InsightSignalKind::Traces;
            let fp = sanitize_fingerprint("traces:sentinel", &finding.fingerprint);
            let metric = database::types::insights::InsightMetric::RunDurationP95;
            let target = database::types::insights::InsightTarget::try_new(
                metric,
                database::types::insights::InsightScope::Project,
            )
            .unwrap_or_else(|_| unreachable!("RunDurationP95 accepts Project scope"));
            let observed_ms = finding.evidence_json["p95_ms"]
                .as_f64()
                .or_else(|| finding.evidence_json["value"].as_f64())
                .unwrap_or(0.0)
                .max(0.0);
            let baseline_value =
                database::types::insights::MetricValue::try_new(metric, observed_ms / 1000.0)
                    .unwrap_or_else(|_| unreachable!("non-negative finite value is valid"));
            let severity_boost = match finding.severity {
                database::types::sentinel::SentinelSeverity::Critical => 90.0,
                database::types::sentinel::SentinelSeverity::Warning => 70.0,
                database::types::sentinel::SentinelSeverity::Info => 45.0,
            };
            let confidence = make_confidence(0.75);
            let rank_score = make_rank(severity_boost, confidence, kind, &inputs.outcome_history);
            let query = finding.evidence_json["query"].as_str();
            let span_name =
                finding.evidence_json["span_name"].as_str().unwrap_or(finding.subject.as_str());
            let link = format!("/sentinel/{}", finding.fingerprint);
            let evidence = make_evidence(
                &format!("Trace anomaly on {} ({}): {}.", span_name, finding.probe, finding.title),
                Some("trace_span_anomaly"),
                query,
                Some(&link),
                Some("Inspect trace finding"),
                finding.sighting_count.max(1),
                vec![
                    format!("probe: {}", finding.probe),
                    format!("severity: {}", severity_label(finding.severity)),
                ],
            );
            let options = make_options(vec![
                make_option(
                    &format!("Optimize or cache slow/failing span on {span_name}"),
                    "Directly reduces tail latency and span error rate; requires trace profiling.",
                    database::types::insights::OptionEffort::Medium,
                    true,
                ),
                make_option(
                    "Add bounded timeout and circuit breaker at span boundary",
                    "Contains cascading latency spikes quickly; may surface controlled fallbacks.",
                    database::types::insights::OptionEffort::Low,
                    false,
                ),
                make_option(
                    "Parallelize independent downstream calls inside the request trace",
                    "Cuts end-to-end duration when spans are serial; adds concurrency complexity.",
                    database::types::insights::OptionEffort::High,
                    false,
                ),
            ]);
            out.push(SuggestedInsight {
                signal_kind: kind,
                fingerprint: fp,
                target,
                title: make_title(&format!("Resolve trace anomaly: {}", finding.title)),
                summary: make_summary(&format!(
                    "Tempo/Sentinel reported a {} trace anomaly on {}.",
                    severity_label(finding.severity),
                    span_name
                )),
                action: make_action(&format!(
                    "Investigate slow or failing spans on {} ({}).",
                    span_name, finding.title
                )),
                evidence,
                options,
                expected_impact: make_impact(&format!(
                    "Eliminate tail latency / span errors on {span_name}"
                )),
                confidence,
                rank_score,
                baseline_value,
                baseline_days: inputs.window_days,
                baseline_sample_count: make_sample_count(finding.sighting_count.max(1)),
            });
            continue;
        }

        match finding.kind {
            database::types::sentinel::SentinelProbeKind::Logs => {
                let kind = database::types::insights::InsightSignalKind::Logs;
                let fp = sanitize_fingerprint("logs:sentinel", &finding.fingerprint);
                let metric = database::types::insights::InsightMetric::FailureRate;
                let target = database::types::insights::InsightTarget::try_new(
                    metric,
                    database::types::insights::InsightScope::Project,
                )
                .unwrap_or_else(|_| unreachable!("FailureRate accepts Project scope"));
                let current = finding.evidence_json["current"].as_f64().unwrap_or(1.0).max(0.0);
                let baseline = finding.evidence_json["baseline"].as_f64().unwrap_or(0.0).max(0.0);
                let sampled = finding.evidence_json["sampled"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(finding.sighting_count.max(1));
                let ratio = if baseline > 0.0 {
                    (current / (current + baseline)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let baseline_value = database::types::insights::MetricValue::try_new(metric, ratio)
                    .unwrap_or_else(|_| unreachable!("clamped ratio is valid"));
                let severity_boost = match finding.severity {
                    database::types::sentinel::SentinelSeverity::Critical => 88.0,
                    database::types::sentinel::SentinelSeverity::Warning => 68.0,
                    database::types::sentinel::SentinelSeverity::Info => 46.0,
                };
                let confidence = make_confidence(0.76);
                let rank_score =
                    make_rank(severity_boost, confidence, kind, &inputs.outcome_history);
                let query = finding.evidence_json["lines_query"]
                    .as_str()
                    .or_else(|| finding.evidence_json["volume_query"].as_str());
                let mut details = vec![
                    format!("subject: {}", finding.subject),
                    format!("current volume: {current:.0} vs baseline {baseline:.0}"),
                ];
                if let Some(templates) = finding.evidence_json["templates"].as_array() {
                    for tpl in templates.iter().take(3) {
                        if let Some(text) = tpl["template"].as_str() {
                            let count = tpl["count"].as_u64().unwrap_or(0);
                            details.push(sanitize_single_line(&format!("({count}x) {text}"), 220));
                        }
                    }
                }
                let link = format!("/sentinel/{}", finding.fingerprint);
                let evidence = make_evidence(
                    &format!(
                        "Log error burst on {}: {} (current {:.0} vs baseline {:.0}).",
                        finding.subject, finding.title, current, baseline
                    ),
                    Some("loki_error_log_burst"),
                    query,
                    Some(&link),
                    Some("Inspect Loki finding"),
                    sampled.max(1),
                    details,
                );
                let options = make_options(vec![
                    make_option(
                        &format!("Fix root cause of repeated error pattern in {}", finding.subject),
                        "Eliminates the underlying error burst and log noise; requires code fix.",
                        database::types::insights::OptionEffort::Medium,
                        true,
                    ),
                    make_option(
                        "Add bounded backoff or graceful handling for transient errors",
                        "Prevents log storms during dependency hiccups; \
                         does not fix upstream faults.",
                        database::types::insights::OptionEffort::Low,
                        false,
                    ),
                    make_option(
                        "Deduplicate or downgrade non-actionable diagnostic log lines",
                        "Cuts Loki ingestion and alert noise quickly; \
                         risk of hiding real failures if overused.",
                        database::types::insights::OptionEffort::Low,
                        false,
                    ),
                ]);
                out.push(SuggestedInsight {
                    signal_kind: kind,
                    fingerprint: fp,
                    target,
                    title: make_title(&format!("Address log burst: {}", finding.title)),
                    summary: make_summary(&format!(
                        "Loki detected a {} error log pattern on {}.",
                        severity_label(finding.severity),
                        finding.subject
                    )),
                    action: make_action(&format!(
                        "Eliminate repeated error log burst on {} ({}).",
                        finding.subject, finding.title
                    )),
                    evidence,
                    options,
                    expected_impact: make_impact(&format!(
                        "Return {} error logs to baseline ({:.0})",
                        finding.subject, baseline
                    )),
                    confidence,
                    rank_score,
                    baseline_value,
                    baseline_days: inputs.window_days,
                    baseline_sample_count: make_sample_count(sampled.max(1)),
                });
            },
            database::types::sentinel::SentinelProbeKind::Metric
            | database::types::sentinel::SentinelProbeKind::Alert => {
                let kind = database::types::insights::InsightSignalKind::Metrics;
                let fp = sanitize_fingerprint("metrics:sentinel", &finding.fingerprint);
                let metric = database::types::insights::InsightMetric::FailureRate;
                let target = database::types::insights::InsightTarget::try_new(
                    metric,
                    database::types::insights::InsightScope::Project,
                )
                .unwrap_or_else(|_| unreachable!("FailureRate accepts Project scope"));
                let value = finding.evidence_json["value"].as_f64().unwrap_or(0.0).max(0.0);
                let threshold = finding.evidence_json["threshold"].as_f64().unwrap_or(0.0).max(0.0);
                let normalized = if value <= 1.0 { value } else { 1.0 };
                let baseline_value =
                    database::types::insights::MetricValue::try_new(metric, normalized)
                        .unwrap_or_else(|_| unreachable!("clamped ratio is valid"));
                let severity_boost = match finding.severity {
                    database::types::sentinel::SentinelSeverity::Critical => 92.0,
                    database::types::sentinel::SentinelSeverity::Warning => 72.0,
                    database::types::sentinel::SentinelSeverity::Info => 48.0,
                };
                let confidence = make_confidence(0.80);
                let rank_score =
                    make_rank(severity_boost, confidence, kind, &inputs.outcome_history);
                let query = finding.evidence_json["query"].as_str();
                let link = format!("/sentinel/{}", finding.fingerprint);
                let evidence = make_evidence(
                    &format!(
                        "Sentinel {} finding on {}: {} (value {:.3}, threshold {:.3}).",
                        probe_kind_label(finding.kind),
                        finding.subject,
                        finding.title,
                        value,
                        threshold
                    ),
                    Some(finding.probe.as_str()),
                    query,
                    Some(&link),
                    Some("Inspect Sentinel finding"),
                    finding.sighting_count.max(1),
                    vec![
                        format!("probe: {}", finding.probe),
                        format!("severity: {}", severity_label(finding.severity)),
                    ],
                );
                let options = make_options(vec![
                    make_option(
                        &format!("Investigate regression on {} and fix hot path", finding.subject),
                        "Restores service SLO directly; \
                         requires checking recent deploys and metrics.",
                        database::types::insights::OptionEffort::Medium,
                        true,
                    ),
                    make_option(
                        "Add targeted capacity or rate limiting on affected endpoint",
                        "Mitigates user impact quickly; may defer underlying efficiency fix.",
                        database::types::insights::OptionEffort::Low,
                        false,
                    ),
                    make_option(
                        "Refine alert threshold and add multi-window burn-rate guard",
                        "Eliminates noisy flapping alerts if threshold is over-sensitive; \
                         does not fix real regressions.",
                        database::types::insights::OptionEffort::Low,
                        false,
                    ),
                ]);
                out.push(SuggestedInsight {
                    signal_kind: kind,
                    fingerprint: fp,
                    target,
                    title: make_title(&format!("Resolve metric regression: {}", finding.title)),
                    summary: make_summary(&format!(
                        "Mimir/Sentinel triggered a {} finding on {}.",
                        severity_label(finding.severity),
                        finding.subject
                    )),
                    action: make_action(&format!(
                        "Remediate {} regression on {} ({}).",
                        finding.probe, finding.subject, finding.title
                    )),
                    evidence,
                    options,
                    expected_impact: make_impact(&format!(
                        "Bring {} back within threshold ({:.3})",
                        finding.subject, threshold
                    )),
                    confidence,
                    rank_score,
                    baseline_value,
                    baseline_days: inputs.window_days,
                    baseline_sample_count: make_sample_count(finding.sighting_count.max(1)),
                });
            },
            database::types::sentinel::SentinelProbeKind::Crash
            | database::types::sentinel::SentinelProbeKind::Mutants
            | database::types::sentinel::SentinelProbeKind::Failures
            | database::types::sentinel::SentinelProbeKind::Traces => {},
        }
    }
}

fn suggest_trace_anomalies(inputs: &SuggestionInputs, out: &mut Vec<SuggestedInsight>) {
    let kind = database::types::insights::InsightSignalKind::Traces;
    for anomaly in &inputs.trace_anomalies {
        if !anomaly.p95_ms.is_finite() {
            continue;
        }
        let p95_ms = anomaly.p95_ms.max(0.0);
        let error_rate =
            if anomaly.error_rate.is_finite() { anomaly.error_rate.clamp(0.0, 1.0) } else { 0.0 };
        let fp = sanitize_fingerprint("traces:anomaly", &anomaly.fingerprint);
        let metric = database::types::insights::InsightMetric::RunDurationP95;
        let target = database::types::insights::InsightTarget::try_new(
            metric,
            database::types::insights::InsightScope::Project,
        )
        .unwrap_or_else(|_| unreachable!("RunDurationP95 accepts Project scope"));
        let p95_secs = p95_ms / 1000.0;
        let baseline_value = database::types::insights::MetricValue::try_new(metric, p95_secs)
            .unwrap_or_else(|_| unreachable!("non-negative finite value is valid"));
        let confidence = make_confidence(0.70 + (f64::from(anomaly.sample_count.min(20)) * 0.012));
        let rank_score = make_rank(
            70.0 + (error_rate * 30.0) + (p95_secs * 2.0).min(20.0),
            confidence,
            kind,
            &inputs.outcome_history,
        );
        let evidence = make_evidence(
            &format!(
                "Span {} in {} has p95 {:.0}ms and {:.1}% error rate across {} traces.",
                anomaly.span_name,
                anomaly.service,
                p95_ms,
                error_rate * 100.0,
                anomaly.sample_count
            ),
            Some("tempo_span_p95_ms"),
            anomaly.query.as_deref(),
            anomaly.link.as_deref(),
            Some("Open trace query"),
            anomaly.sample_count.max(1),
            vec![
                format!("service: {}", anomaly.service),
                format!("span: {}", anomaly.span_name),
                format!("p95: {:.0}ms, error rate: {:.1}%", p95_ms, error_rate * 100.0),
            ],
        );
        let options = make_options(vec![
            make_option(
                &format!(
                    "Optimize {} query/serialization inside {}",
                    anomaly.span_name, anomaly.service
                ),
                "Cuts tail latency directly and reduces downstream contention; requires profiling.",
                database::types::insights::OptionEffort::Medium,
                true,
            ),
            make_option(
                "Add short-TTL caching or batching on repeated span calls",
                "Quick latency win for read-heavy spans; introduces cache invalidation tradeoffs.",
                database::types::insights::OptionEffort::Medium,
                false,
            ),
            make_option(
                "Enforce strict per-span deadline and fallback handling",
                "Caps worst-case tail latency fast; requires acceptable degraded-mode behavior.",
                database::types::insights::OptionEffort::Low,
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&format!(
                "Fix slow/failing span {} in {} ({:.0}ms p95)",
                anomaly.span_name, anomaly.service, p95_ms
            )),
            summary: make_summary(&format!(
                "Tempo traces show {} in {} running at {:.0}ms p95 with {:.1}% errors.",
                anomaly.span_name,
                anomaly.service,
                p95_ms,
                error_rate * 100.0
            )),
            action: make_action(&format!(
                "Optimize or bound span {} in {} to cut p95 latency from {:.0}ms.",
                anomaly.span_name, anomaly.service, p95_ms
            )),
            evidence,
            options,
            expected_impact: make_impact(&format!(
                "Cut {} p95 latency below {:.0}ms",
                anomaly.span_name,
                (p95_ms * 0.5).max(50.0)
            )),
            confidence,
            rank_score,
            baseline_value,
            baseline_days: inputs.window_days,
            baseline_sample_count: make_sample_count(anomaly.sample_count.max(1)),
        });
    }
}

#[must_use]
pub fn synthesize_suggestions(inputs: &SuggestionInputs) -> Vec<SuggestedInsight> {
    ranked_suggestions(inputs).0
}

fn ranked_suggestions(
    inputs: &SuggestionInputs,
) -> (
    Vec<SuggestedInsight>,
    std::collections::BTreeSet<database::types::insights::InsightFingerprint>,
) {
    let mut raw = Vec::new();
    suggest_fuzzing(inputs, &mut raw);
    suggest_mutation(inputs, &mut raw);
    suggest_metrics_and_ci(inputs, &mut raw);
    suggest_sentinel_signals(inputs, &mut raw);
    suggest_trace_anomalies(inputs, &mut raw);

    raw.sort_by(|left, right| {
        right
            .rank_score
            .get()
            .total_cmp(&left.rank_score.get())
            .then_with(|| right.confidence.get().total_cmp(&left.confidence.get()))
            .then_with(|| left.fingerprint.cmp(&right.fingerprint))
    });

    let mut seen = std::collections::BTreeSet::new();
    let mut deduped = Vec::with_capacity(raw.len().min(SUGGESTIONS_PER_PROJECT_MAX));
    for suggestion in raw {
        if seen.insert(suggestion.fingerprint.clone())
            && deduped.len() < SUGGESTIONS_PER_PROJECT_MAX
        {
            deduped.push(suggestion);
        }
    }
    assert!(deduped.len() <= SUGGESTIONS_PER_PROJECT_MAX);
    (deduped, seen)
}

struct CargoBuildState {
    restored: bool,
    command: String,
    external: u32,
}

fn strip_ansi_codes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            assert_eq!(chars.next(), Some('['));
            for code in chars.by_ref() {
                if ('\x40'..='\x7e').contains(&code) {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn split_derivation_prefix(line: &str) -> (&str, &str) {
    if let Some((prefix, rest)) = line.split_once('>')
        && !prefix.is_empty()
        && prefix.len() <= 192
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'))
    {
        return (prefix, rest.trim_start());
    }
    ("", line)
}

fn is_deps_derivation(derivation: &str) -> bool {
    derivation == "deps"
        || derivation.starts_with("deps-")
        || derivation.ends_with("-deps")
        || derivation.contains("-deps-")
}

fn parse_cargo_command(body: &str) -> Option<&str> {
    let stripped = body
        .strip_prefix("$ ")
        .or_else(|| {
            let pluses = body.trim_start_matches('+');
            if pluses.len() < body.len() {
                pluses.strip_prefix(" command ").or_else(|| pluses.strip_prefix(' '))
            } else {
                None
            }
        })
        .unwrap_or(body);
    if stripped.starts_with("cargo ") { Some(stripped) } else { None }
}

fn is_external_crate_line(body: &str) -> bool {
    let Some(rest) = body.strip_prefix("Compiling ").or_else(|| body.strip_prefix("Checking "))
    else {
        return false;
    };
    let Some((_crate_name, after_name)) = rest.split_once(" v") else {
        return false;
    };
    if !after_name.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
        return false;
    }
    match after_name.split_once(" (") {
        None => true,
        Some((_, source_tail)) => {
            source_tail.starts_with("https://")
                || source_tail.starts_with("http://")
                || source_tail.starts_with("ssh://")
                || source_tail.starts_with("git://")
        },
    }
}

fn parse_finished_seconds(body: &str) -> Option<f64> {
    if !body.starts_with("Finished `") {
        return None;
    }
    let (_, tail) = body.split_once(" target(s) in ")?;
    let trimmed = tail.strip_suffix('s')?;
    if let Some((mins_str, secs_str)) = trimmed.split_once("m ") {
        let mins: f64 = mins_str.parse().ok()?;
        let secs: f64 = secs_str.parse().ok()?;
        let total = mins * 60.0 + secs;
        (mins.is_finite() && secs.is_finite() && mins >= 0.0 && secs >= 0.0 && total.is_finite())
            .then_some(total)
    } else {
        let secs: f64 = trimmed.parse().ok()?;
        (secs.is_finite() && secs >= 0.0).then_some(secs)
    }
}

#[derive(Default)]
struct CargoScan {
    worst: Option<CargoCacheMissHit>,
    slowest: Option<(String, f64)>,
}

fn process_cargo_log_line(
    stream: database::types::JobLogStream,
    raw_line: &str,
    builds: &mut std::collections::BTreeMap<String, CargoBuildState>,
    completed_commands: &mut usize,
    scan: &mut CargoScan,
) {
    if raw_line.len() > CARGO_LOG_LINE_BYTES_MAX || *completed_commands >= CARGO_LOG_COMMANDS_MAX {
        return;
    }
    let cleaned = strip_ansi_codes(raw_line);
    let line = cleaned.trim();
    if stream == database::types::JobLogStream::System {
        if line.starts_with("[garimpo-worker] running `")
            || line.starts_with("[garimpo-worker] building derivation `")
            || line.starts_with("[garimpo-worker] fetching ")
        {
            builds.clear();
            if let Some(cmd) =
                line.strip_prefix("[garimpo-worker] running `").and_then(|s| s.strip_suffix('`'))
                && cmd.starts_with("cargo ")
            {
                builds.insert(
                    String::new(),
                    CargoBuildState { restored: false, command: cmd.to_owned(), external: 0 },
                );
            }
        }
        return;
    }
    let (derivation, body) = split_derivation_prefix(line);
    if body.starts_with("cargoArtifacts not set") || body == "Running phase: unpackPhase" {
        builds.remove(derivation);
        return;
    }
    if !builds.contains_key(derivation) && builds.len() >= CARGO_LOG_BUILDS_MAX {
        return;
    }
    if body.starts_with("decompressing cargo artifacts from ")
        || body.starts_with("copying cargo artifacts from ")
    {
        builds.insert(
            derivation.to_owned(),
            CargoBuildState {
                restored: !is_deps_derivation(derivation),
                command: "cargo".to_owned(),
                external: 0,
            },
        );
    } else if let Some(cmd) = parse_cargo_command(body) {
        let restored = builds.get(derivation).is_some_and(|b| b.restored);
        builds.insert(
            derivation.to_owned(),
            CargoBuildState { restored, command: cmd.to_owned(), external: 0 },
        );
    } else if is_external_crate_line(body) {
        if let Some(entry) = builds.get_mut(derivation) {
            entry.external = entry.external.saturating_add(1);
        } else {
            builds.insert(
                derivation.to_owned(),
                CargoBuildState { restored: false, command: "cargo".to_owned(), external: 1 },
            );
        }
    } else if let Some(seconds) = parse_finished_seconds(body) {
        *completed_commands += 1;
        let previous = builds.remove(derivation);
        let step = if derivation.is_empty() {
            previous.as_ref().map(|state| state.command.as_str()).filter(|cmd| *cmd != "cargo")
        } else {
            Some(derivation)
        };
        if let Some(step) = step
            && scan.slowest.as_ref().is_none_or(|(_, s)| seconds > *s)
        {
            scan.slowest = Some((step.to_owned(), seconds));
        }
        if let Some(state) = previous
            && state.restored
        {
            builds.insert(
                derivation.to_owned(),
                CargoBuildState { restored: true, command: state.command.clone(), external: 0 },
            );
            if state.external > 0 {
                let hit = CargoCacheMissHit {
                    external_crates: state.external,
                    rebuild_seconds: seconds,
                    command: state.command,
                };
                let replace = scan.worst.as_ref().is_none_or(|cur| {
                    hit.external_crates > cur.external_crates
                        || (hit.external_crates == cur.external_crates
                            && hit.rebuild_seconds > cur.rebuild_seconds)
                });
                if replace {
                    scan.worst = Some(hit);
                }
            }
        }
    } else if body.starts_with("error: could not compile ")
        && let Some(entry) = builds.get_mut(derivation)
    {
        if entry.restored {
            entry.external = 0;
        } else {
            builds.remove(derivation);
        }
    }
}

#[must_use]
pub fn scan_cargo_log_for_cache_misses(
    chunks: &[database::queries::insights::JobLogChunkForScan],
) -> Option<CargoCacheMissHit> {
    scan_cargo_log(chunks).worst
}

fn scan_cargo_log(chunks: &[database::queries::insights::JobLogChunkForScan]) -> CargoScan {
    let mut remaining_bytes = CARGO_LOG_SCAN_BYTES_MAX;
    let mut completed_commands: usize = 0;
    let mut tails: std::collections::BTreeMap<database::types::JobLogStream, String> =
        std::collections::BTreeMap::new();
    let mut builds: std::collections::BTreeMap<String, CargoBuildState> =
        std::collections::BTreeMap::new();
    let mut scan = CargoScan::default();

    for chunk in chunks {
        if remaining_bytes == 0 || completed_commands >= CARGO_LOG_COMMANDS_MAX {
            break;
        }
        let raw = String::from_utf8_lossy(chunk.data.as_bytes());
        let slice_len = raw.len().min(remaining_bytes);
        let mut cut = slice_len;
        while cut > 0 && !raw.is_char_boundary(cut) {
            cut -= 1;
        }
        remaining_bytes -= cut;
        let mut buffer = tails.remove(&chunk.stream).unwrap_or_default();
        buffer.push_str(&raw[..cut]);

        let mut start = 0;
        while start < buffer.len() && completed_commands < CARGO_LOG_COMMANDS_MAX {
            let Some(rel_end) = buffer[start..].find('\n') else {
                break;
            };
            let end = start + rel_end;
            process_cargo_log_line(
                chunk.stream,
                &buffer[start..end],
                &mut builds,
                &mut completed_commands,
                &mut scan,
            );
            start = end + 1;
        }
        let remainder = &buffer[start..];
        let keep = remainder.len().min(CARGO_LOG_LINE_BYTES_MAX + 1);
        let mut keep_cut = keep;
        while keep_cut > 0 && !remainder.is_char_boundary(keep_cut) {
            keep_cut -= 1;
        }
        tails.insert(chunk.stream, remainder[..keep_cut].to_owned());
    }
    for (stream, tail) in tails {
        if !tail.is_empty() {
            process_cargo_log_line(stream, &tail, &mut builds, &mut completed_commands, &mut scan);
        }
    }
    assert!(builds.len() <= CARGO_LOG_BUILDS_MAX);
    scan
}

fn subject_matches_identifier(subject: &str, identifier: &str) -> bool {
    if subject.eq_ignore_ascii_case(identifier) {
        return true;
    }
    subject
        .split(['/', ':', '.', ' ', '\t', ',', ';'])
        .any(|segment| segment.eq_ignore_ascii_case(identifier))
}

fn finding_label_value<'a>(
    finding: &'a database::queries::sentinel::SentinelFinding,
    key: &str,
) -> Option<&'a str> {
    let labels = finding.evidence_json["labels"].as_array()?;
    for pair in labels.iter().take(SENTINEL_LABELS_SCAN_MAX) {
        if let Some(arr) = pair.as_array()
            && arr.len() == 2
            && let (Some(name), Some(val)) = (arr[0].as_str(), arr[1].as_str())
            && name.eq_ignore_ascii_case(key)
        {
            return Some(val);
        }
    }
    None
}

fn finding_matches_project(
    finding: &database::queries::sentinel::SentinelFinding,
    project: &database::queries::ci_projects::Project,
    observability: Option<&database::queries::observability::ProjectObservabilityRow>,
) -> bool {
    if let Some(tagged_slug) = finding.evidence_json["project_slug"].as_str() {
        return tagged_slug.eq_ignore_ascii_case(project.slug.as_str());
    }
    if let (Some(owner), Some(name)) = (
        finding.evidence_json["project_repo"]["owner"].as_str(),
        finding.evidence_json["project_repo"]["name"].as_str(),
    ) {
        return owner.eq_ignore_ascii_case(project.github_owner.as_str())
            && name.eq_ignore_ascii_case(project.github_repo.as_str());
    }
    let repo_full = format!("{}/{}", project.github_owner.as_str(), project.github_repo.as_str());
    if let Some(issue_repo) = finding.issue_repo.as_ref() {
        return issue_repo.as_str().eq_ignore_ascii_case(&repo_full);
    }
    let slug = project.slug.as_str();
    let repo = project.github_repo.as_str();
    let subject = finding.subject.as_str();
    if let Some(obs) = observability.filter(|row| row.enabled) {
        if let Some(found_ns) = finding_label_value(finding, "namespace")
            && !found_ns.eq_ignore_ascii_case(obs.namespace.as_str())
        {
            return false;
        }
        let configured_services = obs.service_names_list();
        if configured_services.iter().any(|svc| subject_matches_identifier(subject, svc.as_str())) {
            return true;
        }
        if let Some(tempo_svc) = obs.tempo_service.as_ref()
            && subject_matches_identifier(subject, tempo_svc.as_str())
        {
            return true;
        }
        if let Some(labels) = finding.evidence_json["labels"].as_array() {
            for pair in labels.iter().take(SENTINEL_LABELS_SCAN_MAX) {
                if let Some(arr) = pair.as_array()
                    && arr.len() == 2
                    && let Some(val) = arr[1].as_str()
                    && (configured_services
                        .iter()
                        .any(|svc| val.eq_ignore_ascii_case(svc.as_str()))
                        || obs
                            .tempo_service
                            .as_ref()
                            .is_some_and(|svc| val.eq_ignore_ascii_case(svc.as_str())))
                {
                    return true;
                }
            }
        }
    }
    if subject_matches_identifier(subject, slug) || subject_matches_identifier(subject, repo) {
        return true;
    }
    if let Some(labels) = finding.evidence_json["labels"].as_array() {
        for pair in labels.iter().take(SENTINEL_LABELS_SCAN_MAX) {
            if let Some(arr) = pair.as_array()
                && arr.len() == 2
                && let Some(val) = arr[1].as_str()
                && (val.eq_ignore_ascii_case(slug) || val.eq_ignore_ascii_case(repo))
            {
                return true;
            }
        }
    }
    false
}

struct SharedSweepContext {
    sentinel_findings: Vec<database::queries::sentinel::SentinelFinding>,
}

async fn load_shared_sweep_context(
    connection: &mut database::ReadConnection<'_>,
) -> Result<SharedSweepContext, database::Error> {
    let mut sentinel_findings = Vec::new();
    let finding_limit = std::num::NonZeroU16::new(database::queries::sentinel::LIST_LIMIT_DEFAULT)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_DEFAULT is positive"));
    for state in [
        database::types::sentinel::SentinelFindingState::Open,
        database::types::sentinel::SentinelFindingState::Held,
    ] {
        let page = database::queries::sentinel::list_findings(
            connection,
            &database::queries::sentinel::ListFindingsFilter {
                state: Some(state),
                min_severity: None,
                after: None,
            },
            finding_limit,
        )
        .await?;
        sentinel_findings.extend(page.findings);
    }
    Ok(SharedSweepContext { sentinel_findings })
}

async fn collect_project_inputs(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::ci_projects::Project,
    shared: &SharedSweepContext,
    window_days: crate::insights::BaselineDays,
    recent_days: crate::insights::BaselineDays,
    window_end: time::OffsetDateTime,
    fleet: Option<&mut fleet::FleetQueue>,
) -> Result<SuggestionInputs, database::Error> {
    let window_start = window_end - time::Duration::days(i64::from(window_days.days()));
    let recent_start = window_end - time::Duration::days(i64::from(recent_days.days()));
    assert!(window_end > recent_start);
    assert!(recent_start >= window_start);
    let history_start = window_end
        - time::Duration::days(i64::from(window_days.days().max(SUGGEST_WINDOW_DAYS_DEFAULT)));
    let current_checks =
        database::queries::performance::list_current_checks(connection, project, history_start)
            .await?
            .map(|checks| checks.into_iter().map(|name| name.as_str().to_owned()).collect());
    let jobs = database::queries::performance::list_project_jobs_in_window(
        connection,
        project.id,
        window_start,
        window_end,
    )
    .await?;
    assert!(jobs.is_sorted_by(|left, right| left.created_at >= right.created_at));
    let recent_jobs = &jobs[..jobs.partition_point(|job| job.created_at >= recent_start)];
    let measure = |jobs, start| {
        crate::performance::compute_project_performance(
            project.clone(),
            &[],
            jobs,
            &[],
            &[],
            Vec::new(),
            start,
            window_end,
        )
    };
    let recent = measure(recent_jobs, recent_start);
    let daily_durations = measure(&jobs, window_start)
        .check_duration_series
        .into_iter()
        .map(|series| (series.check_name, series.daily))
        .collect();

    if let Some(fleet) = fleet {
        fleet.observe(project, &jobs, recent_start);
    }
    let mut cargo_cache_misses = Vec::new();
    let mut slow_steps = std::collections::BTreeMap::new();
    let mut successful_runs = std::collections::BTreeMap::new();
    let mut scanned_checks = std::collections::BTreeSet::new();
    let mut timings = std::collections::BTreeMap::new();
    for job in recent_jobs.iter().filter(|job| job.state == database::types::JobState::Succeeded) {
        let name = job.name.as_str();
        let count = successful_runs.entry(name.to_owned()).or_insert(0);
        *count += 1;
        if *count > CACHE_RUNS_PER_CHECK {
            continue;
        }
        if scanned_checks.len() >= CARGO_SCAN_CHECKS_MAX && !scanned_checks.contains(name) {
            continue;
        }
        scanned_checks.insert(name.to_owned());
        let chunks =
            database::queries::insights::list_job_log_chunks_for_scan(connection, job.id).await?;
        let scan = scan_cargo_log(&chunks);
        if let Some((step, seconds)) = scan.slowest
            && timings.get(name).is_none_or(|longest| seconds > *longest)
        {
            timings.insert(name, seconds);
            slow_steps.insert(
                name.to_owned(),
                format!(
                    "Slowest sampled Cargo step was {} ({}) in run #{}.",
                    step,
                    format_duration_brief(seconds),
                    *job.run_id
                ),
            );
        }
        if let Some(hit) = scan.worst {
            cargo_cache_misses.push(CargoCacheMissSignal {
                check_name: name.to_owned(),
                run_id: job.run_id,
                external_crates: hit.external_crates,
                rebuild_seconds: hit.rebuild_seconds,
                command: hit.command,
            });
        }
    }

    let targets =
        database::queries::projects::list_targets_for_project(connection, project.id).await?;
    let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
        targets.iter().map(|t| (t.id, t.name.clone().into_string())).collect();
    let fuzz_jobs =
        database::queries::fuzz::list_fuzz_jobs_for_project(connection, project.id).await?;
    let crash_artifacts = database::queries::fuzz::list_unacknowledged_project_crash_artifacts(
        connection, project.id,
    )
    .await?
    .into_rows();
    let jobs_by_id: std::collections::BTreeMap<
        database::types::JobId,
        &database::queries::runs::JobRow,
    > = fuzz_jobs.iter().map(|job| (job.id, job)).collect();

    let mut crash_groups: std::collections::BTreeMap<String, FuzzCrashSignal> =
        std::collections::BTreeMap::new();
    for artifact in &crash_artifacts {
        let Some(job) = jobs_by_id.get(&artifact.job_id) else {
            continue;
        };
        let sig = crate::fuzz::resolve_crash_signature(artifact, job, &targets_by_id);
        let target_name = job
            .target_id
            .and_then(|id| targets_by_id.get(&id).cloned())
            .or_else(|| job.summary_json["target"].as_str().map(str::to_owned))
            .unwrap_or_else(|| {
                job.name.as_str().strip_prefix("fuzz:").unwrap_or(&job.name).to_owned()
            });
        let kind = artifact.metadata_json["kind"].as_str().unwrap_or("crash").to_owned();
        let error_summary = artifact.metadata_json["error_summary"].as_str().map(str::to_owned);
        crash_groups
            .entry(sig.clone())
            .and_modify(|entry| {
                entry.occurrence_count = entry.occurrence_count.saturating_add(1);
            })
            .or_insert(FuzzCrashSignal {
                signature: sig,
                target_name,
                kind,
                occurrence_count: 1,
                artifact_public_id: Some(artifact.public_id),
                error_summary,
            });
    }
    let fuzz_crashes: Vec<FuzzCrashSignal> = crash_groups.into_values().collect();

    let mut fuzz_targets = Vec::new();
    for target in targets.iter().filter(|t| t.kind == database::types::JobKind::Fuzz) {
        let matching: Vec<&database::queries::runs::JobRow> = fuzz_jobs
            .iter()
            .filter(|job| {
                matches!(
                    job.state,
                    database::types::JobState::Succeeded
                        | database::types::JobState::Crashed
                        | database::types::JobState::TimedOut
                        | database::types::JobState::Failed
                ) && (job.target_id == Some(target.id)
                    || job.name.as_str().strip_prefix("fuzz:").unwrap_or(&job.name)
                        == target.name.as_str())
            })
            .take(10)
            .collect();
        if matching.is_empty() {
            continue;
        }
        let total_runs = u32::try_from(matching.len()).unwrap_or(u32::MAX);
        let crashed_runs = u32::try_from(
            matching
                .iter()
                .filter(|job| {
                    matches!(
                        job.state,
                        database::types::JobState::Crashed | database::types::JobState::TimedOut
                    )
                })
                .count(),
        )
        .unwrap_or(u32::MAX);
        let latest = matching[0];
        let latest_execs_per_sec = latest.summary_json["execs_per_sec"].as_u64();
        let previous_execs_per_sec =
            matching.get(1).and_then(|job| job.summary_json["execs_per_sec"].as_u64());
        let latest_executions = latest.summary_json["executions"].as_u64();
        let latest_coverage_edges = latest.summary_json["coverage_edges"].as_u64();
        let latest_corpus_files = latest.summary_json["corpus_files"].as_u64();
        let stagnant_runs = if let Some(edges) = latest_coverage_edges {
            u32::try_from(
                matching
                    .iter()
                    .take_while(|job| job.summary_json["coverage_edges"].as_u64() == Some(edges))
                    .count(),
            )
            .unwrap_or(u32::MAX)
        } else {
            0
        };
        fuzz_targets.push(FuzzTargetRunStats {
            target_name: target.name.clone().into_string(),
            total_runs,
            crashed_runs,
            latest_execs_per_sec,
            previous_execs_per_sec,
            stagnant_runs,
            latest_executions,
            latest_coverage_edges,
            latest_corpus_files,
        });
    }

    let priority_config = database::queries::projects::get_by_id(connection, project.id)
        .await?
        .as_ref()
        .map_or_default(crate::mutants::PriorityConfig::from_project_row);
    let windowed_mutation_jobs = database::queries::runs::completed_mutation_jobs_in_window(
        connection,
        project.id,
        window_start,
        window_end,
    )
    .await?;
    let mutation_jobs = if windowed_mutation_jobs.is_empty() {
        database::queries::runs::latest_completed_mutation_jobs(connection, project.id)
            .await?
            .into_rows()
    } else {
        windowed_mutation_jobs
    };
    let aggregated_mutants =
        crate::mutants::aggregate_mutation_jobs(connection, &mutation_jobs, &[]).await?;
    let clustered_mutants = crate::mutants::cluster_survivors(
        &aggregated_mutants.missed_mutants,
        &std::collections::BTreeSet::new(),
        &priority_config,
    );
    let mutation_clusters: Vec<MutationClusterSignal> = clustered_mutants
        .actionable
        .into_iter()
        .map(|cluster| MutationClusterSignal {
            package: cluster.package,
            file: cluster.file,
            function_name: cluster.function_name,
            surviving_count: cluster.survivor_count,
            total_mutants: aggregated_mutants.total_mutants,
            priority_tier: cluster.priority_tier,
            priority_score: cluster.priority_score,
            mutant_kinds: cluster.mutant_kinds,
            sample_survivors: cluster
                .mutants
                .iter()
                .take(5)
                .map(|item| {
                    format!(
                        "{}:{} {}",
                        item.mutant.line(),
                        item.mutant.column(),
                        item.mutant.replacement
                    )
                })
                .collect(),
            sample_diffs: cluster.sample_diffs,
            exclude_re: cluster.exclusion.exclude_re,
            run_id: aggregated_mutants.latest_run_id,
        })
        .collect();

    let project_observability =
        database::queries::observability::get_project_observability(connection, project.id).await?;
    let mut sentinel_findings = Vec::new();
    for finding in &shared.sentinel_findings {
        if !finding_matches_project(finding, project, project_observability.as_ref()) {
            continue;
        }
        sentinel_findings.push(SentinelFindingSignal {
            fingerprint: finding.fingerprint.as_str().to_owned(),
            probe: finding.probe.as_str().to_owned(),
            kind: finding.kind,
            subject: finding.subject.as_str().to_owned(),
            severity: finding.severity,
            title: finding.title.as_str().to_owned(),
            evidence_json: finding.evidence_json.clone(),
            sighting_count: 1,
        });
    }

    let outcome_history =
        database::queries::insights::list_signal_outcome_counts(connection, project.id).await?;

    Ok(SuggestionInputs {
        project_slug: project.slug.as_str().to_owned(),
        window_days,
        recent_days,
        window_end,
        current_checks,
        daily_durations,
        slow_steps,
        successful_runs,
        scanned_checks,
        check_duration_series: recent.check_duration_series,
        flaky_checks: recent.flaky_checks,
        fuzz_crashes,
        fuzz_targets,
        mutation_clusters,
        cargo_cache_misses,
        sentinel_findings,
        trace_anomalies: Vec::new(),
        outcome_history,
    })
}

async fn save_suggestions(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    suggestions: Vec<SuggestedInsight>,
    summary: &mut SweepSummary,
) -> Result<(), database::Error> {
    let window_end = connection.now().get();
    for suggestion in suggestions {
        let window_start =
            window_end - time::Duration::days(i64::from(suggestion.baseline_days.days()));
        summary.suggestions_generated += 1;
        let (reflect_window_days, reflect_min_runs) = if suggestion.target.metric()
            == database::types::insights::InsightMetric::MutationClusterSurvivors
        {
            (
                database::types::insights::ReflectWindowDays::try_new(MUTATION_REFLECT_WINDOW_DAYS)
                    .unwrap_or_else(|_| unreachable!("MUTATION_REFLECT_WINDOW_DAYS is valid")),
                database::types::insights::ReflectMinRuns::try_new(MUTATION_REFLECT_MIN_RUNS)
                    .unwrap_or_else(|_| unreachable!("MUTATION_REFLECT_MIN_RUNS is valid")),
            )
        } else {
            (
                database::types::insights::ReflectWindowDays::default_days(),
                database::types::insights::ReflectMinRuns::default_runs(),
            )
        };
        let new_insight = database::queries::insights::NewInsight {
            project_id,
            signal_kind: suggestion.signal_kind,
            fingerprint: Some(suggestion.fingerprint),
            target: suggestion.target,
            title: suggestion.title,
            summary: Some(suggestion.summary),
            action: suggestion.action,
            evidence: suggestion.evidence,
            options: suggestion.options,
            expected_impact: Some(suggestion.expected_impact),
            confidence: suggestion.confidence,
            rank_score: suggestion.rank_score,
            baseline_value: suggestion.baseline_value,
            baseline_window_start: window_start,
            baseline_window_end: window_end,
            baseline_sample_count: suggestion.baseline_sample_count,
            threshold_ratio: database::types::insights::ThresholdRatio::DEFAULT,
            reflect_window_days,
            reflect_min_runs,
            github_issue_number: None,
        };
        match database::queries::insights::upsert_suggested_insight(connection, &new_insight)
            .await?
        {
            database::queries::insights::UpsertSuggestedOutcome::Created(_) => {
                summary.created = summary.created.saturating_add(1);
            },
            database::queries::insights::UpsertSuggestedOutcome::Updated(_) => {
                summary.updated = summary.updated.saturating_add(1);
            },
            database::queries::insights::UpsertSuggestedOutcome::AlreadyTrackedOrDismissed => {
                summary.skipped = summary.skipped.saturating_add(1);
            },
        }
    }
    Ok(())
}

fn recent_days(window_days: crate::insights::BaselineDays) -> crate::insights::BaselineDays {
    crate::insights::BaselineDays::try_new(window_days.days().min(RECENT_DAYS_MAX))
        .unwrap_or_else(|_| unreachable!("a shorter window is still positive"))
}

async fn sweep_project_on_connection(
    connection: &mut database::WriteConnection<'_>,
    project: &database::queries::ci_projects::Project,
    shared: &SharedSweepContext,
    window_days: crate::insights::BaselineDays,
    fleet: Option<&mut fleet::FleetQueue>,
    summary: &mut SweepSummary,
) -> Result<(), database::Error> {
    let end = connection.now().get();
    let recent = recent_days(window_days);
    let inputs =
        collect_project_inputs(connection, project, shared, window_days, recent, end, fleet)
            .await?;
    let (suggestions, confirmed) = ranked_suggestions(&inputs);
    save_suggestions(connection, project.id, suggestions, summary).await?;
    database::queries::insights::recheck_open_suggestions(
        connection,
        database::queries::insights::RecheckScope::Project(project.id),
        &|card| recheck::judge_check(&inputs, &confirmed, card),
    )
    .await?;
    summary.projects_scanned += 1;
    Ok(())
}

pub async fn sweep_project_suggestions(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    window_days: crate::insights::BaselineDays,
) -> Result<SweepProjectOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(project) =
            database::queries::ci_projects::find_project_by_id(connection, project_id).await?
        else {
            return Ok(SweepProjectOutcome::ProjectNotFound);
        };
        let shared = load_shared_sweep_context(connection).await?;
        let mut summary = SweepSummary::default();
        sweep_project_on_connection(connection, &project, &shared, window_days, None, &mut summary)
            .await?;
        Ok(SweepProjectOutcome::Swept(summary))
    })
    .await
}

pub async fn sweep_all_projects(
    pool: &database::Pool,
    window_days: crate::insights::BaselineDays,
) -> Result<SweepSummary, database::Error> {
    pool.write(async move |connection| {
        let enabled = database::queries::ci_projects::list_insight_projects(connection).await?;
        let shared = load_shared_sweep_context(connection).await?;
        let mut total = SweepSummary::default();
        let mut fleet = fleet::FleetQueue::default();
        for project in enabled {
            sweep_project_on_connection(
                connection,
                &project,
                &shared,
                window_days,
                Some(&mut fleet),
                &mut total,
            )
            .await?;
        }
        let workers = database::queries::performance::list_online_capacity(connection).await?;
        let cause = fleet.occupancy(connection).await?;
        let recent = recent_days(window_days);
        let end = connection.now().get();
        let mut confirmed = std::collections::BTreeSet::new();
        if let Some((owner, suggestion)) = fleet.suggestion(&workers, recent, end, &cause) {
            confirmed.insert(suggestion.fingerprint.clone());
            save_suggestions(connection, owner, vec![suggestion], &mut total).await?;
        }
        let runs = fleet.run_count();
        database::queries::insights::recheck_open_suggestions(
            connection,
            database::queries::insights::RecheckScope::FleetQueue,
            &|card| recheck::judge_queue(runs, recent, &confirmed, card),
        )
        .await?;
        Ok(total)
    })
    .await
}

#[cfg(test)]
mod tests {
    #[test]
    fn synthesizes_ranked_deduplicated_suggestions_across_all_five_signals() {
        let inputs = super::SuggestionInputs {
            project_slug: "garimpo".to_owned(),
            window_days: crate::insights::BaselineDays::DEFAULT,
            recent_days: crate::insights::BaselineDays::try_new(7).unwrap(),
            window_end: time::OffsetDateTime::UNIX_EPOCH,
            current_checks: None,
            daily_durations: std::collections::BTreeMap::new(),
            scanned_checks: std::collections::BTreeSet::new(),
            slow_steps: std::collections::BTreeMap::new(),
            successful_runs: std::collections::BTreeMap::new(),
            check_duration_series: vec![crate::performance::CheckDurationSeries {
                check_name: "nix-flake-check".to_owned(),
                sample_count: 12,
                p50_seconds: Some(420.0),
                p95_seconds: Some(910.0),
                infra_failures: 0,
                code_failures: 1,
                evaluated_commits: 10,
                flaky_commits: 0,
                daily: Vec::new(),
            }],
            flaky_checks: vec![crate::performance::FlakyCheckSummary {
                check_name: "clippy".to_owned(),
                evaluated_commits: 10,
                flaky_commits: 2,
                flaky_rate: 0.20,
            }],
            fuzz_crashes: vec![super::FuzzCrashSignal {
                signature: "cbor_reader:panic:index_oob".to_owned(),
                target_name: "cbor_reader".to_owned(),
                kind: "crash".to_owned(),
                occurrence_count: 4,
                artifact_public_id: None,
                error_summary: Some("index out of bounds".to_owned()),
            }],
            fuzz_targets: vec![super::FuzzTargetRunStats {
                target_name: "seal_open".to_owned(),
                total_runs: 5,
                crashed_runs: 2,
                latest_execs_per_sec: Some(400),
                previous_execs_per_sec: Some(1000),
                stagnant_runs: 4,
                latest_executions: Some(25_000),
                latest_coverage_edges: Some(312),
                latest_corpus_files: Some(48),
            }],
            mutation_clusters: vec![super::MutationClusterSignal {
                package: "database".to_owned(),
                file: "database/src/queries/insights.rs".to_owned(),
                function_name: Some("check_bounds".to_owned()),
                surviving_count: 6,
                total_mutants: 18,
                priority_tier: crate::mutants::PriorityTier::Core,
                priority_score: 28,
                mutant_kinds: vec![crate::mutants::MutantKindCount {
                    kind: "BinaryOperator".to_owned(),
                    count: 6,
                }],
                sample_survivors: vec!["120:5 replace > with >=".to_owned()],
                sample_diffs: Vec::new(),
                exclude_re: r"database/src/queries/insights\.rs:.*check_bounds".to_owned(),
                run_id: None,
            }],
            cargo_cache_misses: vec![super::CargoCacheMissSignal {
                check_name: "clippy".to_owned(),
                run_id: database::types::RunId::try_from(99_i64).unwrap(),
                external_crates: 140,
                rebuild_seconds: 184.0,
                command: "cargo clippy --workspace".to_owned(),
            }],
            sentinel_findings: vec![
                super::SentinelFindingSignal {
                    fingerprint: "a1b2c3d4e5f60708".to_owned(),
                    probe: "loki-errors".to_owned(),
                    kind: database::types::sentinel::SentinelProbeKind::Logs,
                    subject: "garimpo".to_owned(),
                    severity: database::types::sentinel::SentinelSeverity::Warning,
                    title: "DB pool timeout burst".to_owned(),
                    evidence_json: serde_json::json!({
                        "kind": "logs",
                        "lines_query": "{service=\"garimpo\"} |= \"ERROR\"",
                        "current": 120.0,
                        "baseline": 4.0,
                        "sampled": 50,
                        "templates": [{"template": "pool timed out", "count": 42}]
                    }),
                    sighting_count: 3,
                },
                super::SentinelFindingSignal {
                    fingerprint: "1122334455667788".to_owned(),
                    probe: "mimir-5xx".to_owned(),
                    kind: database::types::sentinel::SentinelProbeKind::Metric,
                    subject: "garimpo".to_owned(),
                    severity: database::types::sentinel::SentinelSeverity::Critical,
                    title: "Elevated 5xx error ratio".to_owned(),
                    evidence_json: serde_json::json!({
                        "kind": "metric",
                        "datasource_uid": "mimir",
                        "query": "sum(rate(http_5xx[5m]))",
                        "value": 0.08,
                        "threshold": 0.01
                    }),
                    sighting_count: 2,
                },
                super::SentinelFindingSignal {
                    fingerprint: "99aabbccddeeff00".to_owned(),
                    probe: "tempo-slow-spans".to_owned(),
                    kind: database::types::sentinel::SentinelProbeKind::Metric,
                    subject: "garimpo".to_owned(),
                    severity: database::types::sentinel::SentinelSeverity::Warning,
                    title: "Slow gRPC GetRun span".to_owned(),
                    evidence_json: serde_json::json!({
                        "kind": "traces",
                        "datasource_uid": "tempo",
                        "span_name": "ControlService/GetRun",
                        "p95_ms": 1450.0,
                        "query": "traces_spanmetrics_latency_bucket"
                    }),
                    sighting_count: 5,
                },
            ],
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };

        let suggestions = super::synthesize_suggestions(&inputs);
        let kinds: std::collections::BTreeSet<_> =
            suggestions.iter().map(|s| s.signal_kind).collect();
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Fuzz));
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Mutation));
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Metrics));
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Logs));
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Traces));

        for window in suggestions.windows(2) {
            assert!(window[0].rank_score.get() >= window[1].rank_score.get());
        }
        let mut seen_fp = std::collections::BTreeSet::new();
        for item in &suggestions {
            assert!(seen_fp.insert(item.fingerprint.clone()));
            assert!((2..=3).contains(&item.options.as_slice().len()));
            assert_eq!(item.options.as_slice().iter().filter(|o| o.recommended()).count(), 1);
            assert_ne!(item.evidence.summary(), "");
        }
    }

    #[test]
    fn check_identity_preserves_case_and_the_full_job_name() {
        let key = |name| super::check_fingerprint("metrics:slowest-check", name);
        assert_eq!(key("build").as_str(), "metrics:slowest-check:build");
        assert_ne!(key("Build"), key("build"));
        let common = "a".repeat(127);
        assert_ne!(key(&format!("{common}1")), key(&format!("{common}2")));
    }

    #[test]
    fn qualifying_checks_stay_confirmed_beyond_the_write_limit() {
        let inputs = super::SuggestionInputs {
            project_slug: "garimpo".to_owned(),
            window_days: crate::insights::BaselineDays::try_new(7).unwrap(),
            recent_days: crate::insights::BaselineDays::try_new(7).unwrap(),
            window_end: time::OffsetDateTime::UNIX_EPOCH,
            current_checks: None,
            daily_durations: std::collections::BTreeMap::new(),
            scanned_checks: std::collections::BTreeSet::new(),
            slow_steps: std::collections::BTreeMap::new(),
            successful_runs: std::collections::BTreeMap::new(),
            check_duration_series: (0..=super::SUGGESTIONS_PER_PROJECT_MAX)
                .map(|i| crate::performance::CheckDurationSeries {
                    check_name: format!("check-{i}"),
                    sample_count: 5,
                    p50_seconds: Some(420.0),
                    p95_seconds: Some(420.0),
                    infra_failures: 0,
                    code_failures: 0,
                    evaluated_commits: 5,
                    flaky_commits: 0,
                    daily: Vec::new(),
                })
                .collect(),
            flaky_checks: Vec::new(),
            fuzz_crashes: Vec::new(),
            fuzz_targets: Vec::new(),
            mutation_clusters: Vec::new(),
            cargo_cache_misses: Vec::new(),
            sentinel_findings: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };
        let (saved, confirmed) = super::ranked_suggestions(&inputs);
        assert_eq!(saved.len(), super::SUGGESTIONS_PER_PROJECT_MAX);
        assert_eq!(confirmed.len(), saved.len() + 1);
        let unsaved = confirmed
            .iter()
            .find(|key| saved.iter().all(|suggestion| suggestion.fingerprint != **key))
            .unwrap();
        let card = database::queries::insights::OpenSuggestion {
            id: database::types::InsightId::try_from(1).unwrap(),
            fingerprint: unsaved.clone(),
            scope_value: None,
        };
        assert_eq!(
            super::recheck::judge_check(&inputs, &confirmed, &card),
            database::queries::insights::RecheckVerdict::Confirmed
        );
    }

    #[test]
    fn cargo_log_scanner_detects_rebuilt_external_crates_and_ignores_deps_derivation() {
        let make_chunk = |stream, text: &str| database::queries::insights::JobLogChunkForScan {
            stream,
            data: database::types::ci::JobLogChunkData::try_from(text.as_bytes().to_vec()).unwrap(),
        };

        let rebuilt_log = concat!(
            "garimpo-clippy> copying cargo artifacts from /nix/store/abc-deps\n",
            "garimpo-clippy> + cargo clippy --workspace\n",
            "garimpo-clippy>    Compiling serde v1.0.230\n",
            "garimpo-clippy>    Checking tokio v1.54.1\n",
            "garimpo-clippy>    Checking database v0.1.0 (/build/source/database)\n",
            "garimpo-clippy>     Finished `dev` profile [unoptimized] target(s) in 1m 12.5s\n",
        );
        let hit = super::scan_cargo_log_for_cache_misses(&[make_chunk(
            database::types::JobLogStream::Stderr,
            rebuilt_log,
        )])
        .expect("should detect cache miss");
        assert_eq!(hit.external_crates, 2);
        assert!((hit.rebuild_seconds - 72.5).abs() < 1e-6);
        assert_eq!(hit.command, "cargo clippy --workspace");

        let deps_only_log = concat!(
            "garimpo-deps> copying cargo artifacts from /nix/store/empty\n",
            "garimpo-deps> + cargo build\n",
            "garimpo-deps>    Compiling serde v1.0.230\n",
            "garimpo-deps>     Finished `dev` profile [unoptimized] target(s) in 40.0s\n",
        );
        assert!(
            super::scan_cargo_log_for_cache_misses(&[make_chunk(
                database::types::JobLogStream::Stderr,
                deps_only_log,
            )])
            .is_none()
        );

        let ansi_and_eof_log = concat!(
            "garimpo-test> copying cargo artifacts from /nix/store/abc-deps\n",
            "garimpo-test> \x1b[2K+ cargo nextest run\n",
            "garimpo-test> \x1b[1;32m   Compiling\x1b[0m serde v1.0.230\n",
            "garimpo-test>     Finished `test` profile [unoptimized] target(s) in 12.5s",
        );
        let eof_hit = super::scan_cargo_log_for_cache_misses(&[make_chunk(
            database::types::JobLogStream::Stderr,
            ansi_and_eof_log,
        )])
        .expect("should detect cache miss across CSI 2K and EOF without trailing newline");
        assert_eq!(eof_hit.external_crates, 1);
        assert_eq!(eof_hit.command, "cargo nextest run");
        assert!((eof_hit.rebuild_seconds - 12.5).abs() < 1e-6);

        assert!(
            super::parse_finished_seconds("Finished `dev` profile target(s) in -1.0s").is_none()
        );
    }

    #[test]
    fn synthesizes_valid_evidence_for_extreme_and_non_finite_inputs() {
        let long_cmd = format!("cargo clippy --features {}\r--all-targets", "a".repeat(2048));
        let long_subject = "é".repeat(120);
        let inputs = super::SuggestionInputs {
            project_slug: "garimpo".to_owned(),
            window_days: crate::insights::BaselineDays::DEFAULT,
            recent_days: crate::insights::BaselineDays::try_new(7).unwrap(),
            window_end: time::OffsetDateTime::UNIX_EPOCH,
            current_checks: None,
            daily_durations: std::collections::BTreeMap::new(),
            scanned_checks: std::collections::BTreeSet::new(),
            slow_steps: std::collections::BTreeMap::new(),
            successful_runs: std::collections::BTreeMap::from([("clippy".to_owned(), 10)]),
            check_duration_series: vec![
                crate::performance::CheckDurationSeries {
                    check_name: "clippy".to_owned(),
                    sample_count: 12,
                    p50_seconds: Some(250.0),
                    p95_seconds: Some(850.0),
                    infra_failures: 0,
                    code_failures: 2,
                    evaluated_commits: 10,
                    flaky_commits: 0,
                    daily: Vec::new(),
                },
                crate::performance::CheckDurationSeries {
                    check_name: "slow".to_owned(),
                    sample_count: 10,
                    p50_seconds: Some(f64::NAN),
                    p95_seconds: Some(f64::INFINITY),
                    infra_failures: 0,
                    code_failures: 0,
                    evaluated_commits: 0,
                    flaky_commits: 0,
                    daily: Vec::new(),
                },
            ],
            flaky_checks: vec![crate::performance::FlakyCheckSummary {
                check_name: "bad-flake".to_owned(),
                evaluated_commits: 10,
                flaky_commits: 2,
                flaky_rate: f64::NAN,
            }],
            fuzz_crashes: vec![super::FuzzCrashSignal {
                signature: "sig".repeat(120),
                target_name: "target".to_owned(),
                kind: format!("crash\x07{}", "x".repeat(300)),
                occurrence_count: 2,
                artifact_public_id: None,
                error_summary: Some("boom\x00line".to_owned()),
            }],
            fuzz_targets: Vec::new(),
            mutation_clusters: Vec::new(),
            cargo_cache_misses: (1_i64..=6)
                .map(|id| super::CargoCacheMissSignal {
                    check_name: "clippy".to_owned(),
                    run_id: database::types::RunId::try_from(id).unwrap(),
                    external_crates: 10,
                    rebuild_seconds: if id == 6 { f64::INFINITY } else { 600.0 },
                    command: long_cmd.clone(),
                })
                .collect(),
            sentinel_findings: vec![super::SentinelFindingSignal {
                fingerprint: "abcd1234abcd1234".to_owned(),
                probe: "loki-errors".to_owned(),
                kind: database::types::sentinel::SentinelProbeKind::Logs,
                subject: long_subject,
                severity: database::types::sentinel::SentinelSeverity::Warning,
                title: "Long multibyte subject".to_owned(),
                evidence_json: serde_json::json!({ "current": 10.0, "baseline": 1.0 }),
                sighting_count: 1,
            }],
            trace_anomalies: vec![super::TraceAnomalySignal {
                fingerprint: "trace-bad".to_owned(),
                service: "svc".to_owned(),
                span_name: "op".to_owned(),
                p95_ms: f64::INFINITY,
                error_rate: f64::NAN,
                sample_count: 5,
                query: Some("q".repeat(2000)),
                link: Some("javascript:alert(1)".to_owned()),
            }],
            outcome_history: std::collections::BTreeMap::new(),
        };

        let suggestions = super::synthesize_suggestions(&inputs);
        assert!(suggestions.len() >= 3);
        let cache = suggestions
            .iter()
            .find(|item| item.fingerprint.as_str() == "metrics:cargo-cache-miss:clippy")
            .unwrap();
        assert_eq!(cache.evidence.sample_count(), 5);
        assert_eq!(*cache.baseline_sample_count, 12);
        assert!((cache.baseline_value.get() - 850.0).abs() < f64::EPSILON);
        for item in &suggestions {
            assert!(item.evidence.validate().is_ok());
            let json = item.evidence.to_json();
            assert!(database::types::insights::InsightEvidence::from_json(&json).is_ok());
        }
    }

    #[test]
    fn subject_matching_avoids_cross_project_substring_leakage() {
        assert!(super::subject_matches_identifier("garimpo", "garimpo"));
        assert!(super::subject_matches_identifier("prod/garimpo:api", "garimpo"));
        assert!(!super::subject_matches_identifier("service", "ci"));
        assert!(!super::subject_matches_identifier("api-gateway", "api"));
    }

    #[test]
    fn reflect_outcome_history_adjusts_ranking_weight() {
        let mut boosted = std::collections::BTreeMap::new();
        boosted.insert(
            database::types::insights::InsightSignalKind::Mutation,
            database::queries::insights::SignalOutcomeCounts {
                improved: 4,
                no_change: 0,
                worse: 0,
            },
        );
        let mut penalized = std::collections::BTreeMap::new();
        penalized.insert(
            database::types::insights::InsightSignalKind::Mutation,
            database::queries::insights::SignalOutcomeCounts {
                improved: 0,
                no_change: 2,
                worse: 2,
            },
        );
        let conf = database::types::insights::InsightConfidence::try_new(0.8).unwrap();
        let high = super::make_rank(
            50.0,
            conf,
            database::types::insights::InsightSignalKind::Mutation,
            &boosted,
        );
        let low = super::make_rank(
            50.0,
            conf,
            database::types::insights::InsightSignalKind::Mutation,
            &penalized,
        );
        assert!(high.get() > low.get());
    }

    #[test]
    fn mutation_suggestions_rank_by_priority_and_emit_three_stitch_loop_options() {
        let inputs = super::SuggestionInputs {
            project_slug: "garimpo".to_owned(),
            window_days: crate::insights::BaselineDays::DEFAULT,
            recent_days: crate::insights::BaselineDays::try_new(7).unwrap(),
            window_end: time::OffsetDateTime::UNIX_EPOCH,
            current_checks: None,
            daily_durations: std::collections::BTreeMap::new(),
            scanned_checks: std::collections::BTreeSet::new(),
            slow_steps: std::collections::BTreeMap::new(),
            successful_runs: std::collections::BTreeMap::new(),
            check_duration_series: Vec::new(),
            flaky_checks: Vec::new(),
            fuzz_crashes: Vec::new(),
            fuzz_targets: Vec::new(),
            mutation_clusters: vec![
                super::MutationClusterSignal {
                    package: "misc".to_owned(),
                    file: "misc/src/helper.rs".to_owned(),
                    function_name: Some("parse_csv".to_owned()),
                    surviving_count: 4,
                    total_mutants: 20,
                    priority_tier: crate::mutants::PriorityTier::Standard,
                    priority_score: 12,
                    mutant_kinds: vec![crate::mutants::MutantKindCount {
                        kind: "BinaryOperator".to_owned(),
                        count: 4,
                    }],
                    sample_survivors: vec!["12:4 replace == with !=".to_owned()],
                    sample_diffs: Vec::new(),
                    exclude_re: r"misc/src/helper\.rs:.*parse_csv".to_owned(),
                    run_id: None,
                },
                super::MutationClusterSignal {
                    package: "seal".to_owned(),
                    file: "seal/src/lib.rs".to_owned(),
                    function_name: Some("open".to_owned()),
                    surviving_count: 4,
                    total_mutants: 20,
                    priority_tier: crate::mutants::PriorityTier::Security,
                    priority_score: 37,
                    mutant_kinds: vec![crate::mutants::MutantKindCount {
                        kind: "BinaryOperator".to_owned(),
                        count: 4,
                    }],
                    sample_survivors: vec!["42:8 replace == with !=".to_owned()],
                    sample_diffs: Vec::new(),
                    exclude_re: r"seal/src/lib\.rs:.*open".to_owned(),
                    run_id: None,
                },
            ],
            cargo_cache_misses: Vec::new(),
            sentinel_findings: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };

        let suggestions = super::synthesize_suggestions(&inputs);
        assert_eq!(suggestions.len(), 2);
        assert!(suggestions[0].title.as_str().contains("seal/src/lib.rs::open"));
        assert!(suggestions[1].title.as_str().contains("misc/src/helper.rs::parse_csv"));
        assert_eq!(
            suggestions[0].target.metric(),
            database::types::insights::InsightMetric::MutationClusterSurvivors
        );
        assert!((suggestions[0].baseline_value.get() - 4.0).abs() < 1e-6);
        let opts = suggestions[0].options.as_slice();
        assert_eq!(opts.len(), 3);
        assert!(opts[0].recommended());
        assert!(opts[0].title().contains("behavioral or invariant test"));
        assert!(opts[1].title().contains("Delete dead or unreachable branch"));
        assert!(opts[2].title().contains(".cargo/mutants.toml"));
    }

    #[test]
    fn project_observability_and_tagged_sentinel_findings_isolate_projects() {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let project_a = database::queries::ci_projects::Project {
            id: database::types::ProjectId::try_from(1).unwrap(),
            slug: "alpha".parse().unwrap(),
            github_owner: "acme".parse().unwrap(),
            github_repo: "alpha".parse().unwrap(),
            github_repo_id: None,
            installation_id: None,
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            visibility: database::types::ProjectVisibility::Public,
            mode: database::types::ProjectMode::Gate,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            config_override_toml: None,
            cache_name: None,
            cache_push_branches: database::types::ci::CachePushBranches::default(),
            enabled: true,
            managed_in_git: false,
            created_at: now,
            updated_at: now,
        };
        let project_b = database::queries::ci_projects::Project {
            id: database::types::ProjectId::try_from(2).unwrap(),
            slug: "beta".parse().unwrap(),
            github_owner: "acme".parse().unwrap(),
            github_repo: "beta".parse().unwrap(),
            ..project_a.clone()
        };
        let obs_a = database::queries::observability::ProjectObservabilityRow {
            project_id: project_a.id,
            namespace: "prod-a".parse().unwrap(),
            service_names: vec![Some("shared-api".to_owned())],
            loki_selector: None,
            tempo_service: Some("alpha-trace".parse().unwrap()),
            enabled: true,
            created_at: now,
            updated_at: now,
        };
        let obs_b = database::queries::observability::ProjectObservabilityRow {
            project_id: project_b.id,
            namespace: "prod-b".parse().unwrap(),
            service_names: vec![Some("shared-api".to_owned())],
            loki_selector: None,
            tempo_service: Some("beta-trace".parse().unwrap()),
            enabled: true,
            created_at: now,
            updated_at: now,
        };

        let tagged_finding = database::queries::sentinel::SentinelFinding {
            fingerprint: "0123456789abcdef".parse().unwrap(),
            probe: "trace-errors".parse().unwrap(),
            kind: database::types::sentinel::SentinelProbeKind::Traces,
            subject: "shared-api".parse().unwrap(),
            severity: database::types::sentinel::SentinelSeverity::Critical,
            title: "3 error traces".parse().unwrap(),
            state: database::types::sentinel::SentinelFindingState::Open,
            issue_repo: None,
            issue_number: None,
            issue_url: None,
            issue_created_at: None,
            issue_updated_at: None,
            hold_reason: None,
            mute_reason: None,
            runbook: None,
            evidence_json: serde_json::json!({
                "kind": "traces",
                "datasource_uid": "tempo",
                "query": "{ status = error }",
                "project_slug": "alpha",
                "project_repo": { "owner": "acme", "name": "alpha" },
                "value": 3.0,
                "p95_ms": 420.0
            }),
            first_seen: now,
            last_seen: now,
            absent_sweeps: database::types::NonNegativeInteger::try_from(0).unwrap(),
            quiet_notified_at: None,
            updated_at: now,
        };
        assert!(super::finding_matches_project(&tagged_finding, &project_a, Some(&obs_a)));
        assert!(!super::finding_matches_project(&tagged_finding, &project_b, Some(&obs_b)));

        let scoped_by_ns = database::queries::sentinel::SentinelFinding {
            kind: database::types::sentinel::SentinelProbeKind::Metric,
            evidence_json: serde_json::json!({
                "kind": "metric",
                "labels": [["namespace", "prod-b"], ["service_name", "shared-api"]]
            }),
            ..tagged_finding
        };
        assert!(!super::finding_matches_project(&scoped_by_ns, &project_a, Some(&obs_a)));
        assert!(super::finding_matches_project(&scoped_by_ns, &project_b, Some(&obs_b)));
    }

    #[test]
    fn a_cache_card_expires_only_when_the_sweep_read_the_logs_of_its_check() {
        let mut inputs = super::SuggestionInputs {
            project_slug: "garimpo".to_owned(),
            window_days: crate::insights::BaselineDays::DEFAULT,
            recent_days: crate::insights::BaselineDays::try_new(7).unwrap(),
            window_end: time::OffsetDateTime::UNIX_EPOCH,
            current_checks: None,
            daily_durations: std::collections::BTreeMap::new(),
            scanned_checks: std::collections::BTreeSet::new(),
            slow_steps: std::collections::BTreeMap::new(),
            successful_runs: std::collections::BTreeMap::from([("clippy".to_owned(), 10)]),
            check_duration_series: Vec::new(),
            flaky_checks: Vec::new(),
            fuzz_crashes: Vec::new(),
            fuzz_targets: Vec::new(),
            mutation_clusters: Vec::new(),
            cargo_cache_misses: Vec::new(),
            sentinel_findings: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };
        let card = database::queries::insights::OpenSuggestion {
            id: database::types::InsightId::try_from(1).unwrap(),
            fingerprint: super::check_fingerprint("metrics:cargo-cache-miss", "clippy"),
            scope_value: Some(
                database::types::NonEmptyText::try_from("clippy".to_owned()).unwrap(),
            ),
        };
        let confirmed = std::collections::BTreeSet::new();
        assert!(matches!(
            super::recheck::judge_check(&inputs, &confirmed, &card),
            database::queries::insights::RecheckVerdict::Unverified(note)
                if note.contains("did not read the logs")
        ));
        inputs.scanned_checks.insert("clippy".to_owned());
        assert!(matches!(
            super::recheck::judge_check(&inputs, &confirmed, &card),
            database::queries::insights::RecheckVerdict::Expire(_)
        ));
    }
}
