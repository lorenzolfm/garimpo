mod cargo;
mod derivations;
mod fleet;
pub(crate) mod fuzzing;
mod holds;
mod recheck;
mod shifts;

pub use derivations::BuildLog;
pub use derivations::BuildScan;
pub use derivations::Derivation;
pub use derivations::DerivationBuild;
pub use fuzzing::NoWorkRuns;
pub use holds::CompletedRun;
pub use holds::FinishedJob;

pub const SUGGEST_WINDOW_DAYS_DEFAULT: u16 = 30;
pub const SWEEP_PROJECT_TRANSACTIONS_MAX: u16 = 2;
pub const SWEEP_ALL_TRANSACTIONS_MAX: u16 =
    3 + SWEEP_PROJECT_TRANSACTIONS_MAX * database::types::insights::INSIGHT_PROJECTS_MAX;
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
const _: () = assert!(database::queries::insights::CARGO_LOG_SCAN_BYTES_MAX == 512 * 1024);
const _: () = assert!(CARGO_SCAN_CHECKS_MAX == 16);
const _: () = assert!(CACHE_RUNS_PER_CHECK == 8);
const _: () = assert!(database::queries::insights::CARGO_LOG_SCAN_JOBS_MAX >= 128);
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
    pub enabled: bool,
    pub total_runs: u32,
    pub crashed_runs: u32,
    pub no_work_runs: u32,
    pub latest_no_work: fuzzing::NoWorkRuns,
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
pub struct CargoCommandRun {
    pub derivation: String,
    pub command: String,
    pub external_crates: u32,
    pub workspace_crates: u32,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CargoJobScan {
    pub check_name: String,
    pub run_id: database::types::RunId,
    pub commands: Vec<CargoCommandRun>,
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
    pub completed_runs: Vec<holds::CompletedRun>,
    pub build_scans: Vec<derivations::BuildScan>,
    pub cargo_scans: Vec<CargoJobScan>,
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

    fn period_since(&self, since: Option<time::OffsetDateTime>) -> String {
        since.map_or_else(
            || self.recent_period(),
            |since| recheck::period_between(since, self.window_end),
        )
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
    pub baseline_since: Option<time::OffsetDateTime>,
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

impl SweepSummary {
    fn merge(&mut self, other: Self) {
        self.projects_scanned = self.projects_scanned.saturating_add(other.projects_scanned);
        self.suggestions_generated =
            self.suggestions_generated.saturating_add(other.suggestions_generated);
        self.created = self.created.saturating_add(other.created);
        self.updated = self.updated.saturating_add(other.updated);
        self.skipped = self.skipped.saturating_add(other.skipped);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum SweepProjectOutcome {
    Swept(SweepSummary),
    ProjectNotFound,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckCard {
    SlowestCheck,
    SharedDerivation,
    FlakyCheck,
    CargoCacheMiss,
}

impl CheckCard {
    const ALL: [Self; 4] =
        [Self::SlowestCheck, Self::SharedDerivation, Self::FlakyCheck, Self::CargoCacheMiss];

    const fn prefix(self) -> &'static str {
        match self {
            Self::SlowestCheck => "metrics:slowest-check",
            Self::SharedDerivation => "metrics:shared-derivation",
            Self::FlakyCheck => "metrics:flaky-check",
            Self::CargoCacheMiss => "metrics:cargo-cache-miss",
        }
    }

    fn of(fingerprint: &database::types::insights::InsightFingerprint) -> Option<Self> {
        Self::ALL.into_iter().find(|card| {
            fingerprint
                .as_str()
                .strip_prefix(card.prefix())
                .is_some_and(|rest| rest.starts_with(':'))
        })
    }

    fn fingerprint(self, name: &str) -> database::types::insights::InsightFingerprint {
        let prefix = self.prefix();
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
        database::types::sentinel::SentinelProbeKind::Flaky => "flaky",
        database::types::sentinel::SentinelProbeKind::Digest => "digest",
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
    fuzzing::suggest_no_work(inputs, out);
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
            baseline_since: None,
            baseline_sample_count: make_sample_count(crash.occurrence_count.max(1)),
        });
    }

    for target_stats in &inputs.fuzz_targets {
        if target_stats.total_runs >= FUZZ_CRASH_RATE_MIN_RUNS {
            let crash_rate = (f64::from(target_stats.crashed_runs)
                / f64::from(target_stats.total_runs))
            .clamp(0.0, 1.0);
            if crash_rate >= FUZZ_CRASH_RATE_THRESHOLD {
                let fp = fuzzing::crash_rate_fingerprint(&target_stats.target_name);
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
                        "{} crashed in {}/{} recent fuzz runs.",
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
                    baseline_since: None,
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
                    baseline_since: None,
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
                baseline_since: None,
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
            baseline_since: None,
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

fn over_budget_seconds(series: &crate::performance::CheckDurationSeries) -> Option<f64> {
    if series.kind.is_batch() {
        return None;
    }
    series.uncached_p50_seconds.filter(|p50| p50.is_finite() && *p50 > CHECK_BUDGET_SECONDS)
}

fn describe_durations(
    series: &crate::performance::CheckDurationSeries,
    typical_seconds: f64,
) -> String {
    assert!(series.sample_count > 0);
    assert!(series.cached_count < series.sample_count);
    let cached_share = f64::from(series.cached_count) / f64::from(series.sample_count);
    format!(
        "It takes a median of {} over {} uncached runs. {} of {} runs ({:.0}%) were cached.",
        format_duration_brief(typical_seconds),
        series.sample_count - series.cached_count,
        series.cached_count,
        series.sample_count,
        cached_share * 100.0
    )
}

fn suggest_shared_derivation(
    inputs: &SuggestionInputs,
    current: &[shifts::CurrentCheck],
    name: &str,
    shared: &derivations::SharedDerivation,
) -> Option<SuggestedInsight> {
    let members =
        || current.iter().filter(|check| shared.held_checks.contains(&check.series.check_name));
    let (slowest, typical) = members()
        .filter_map(|check| Some((check, over_budget_seconds(&check.series)?)))
        .max_by(|(_, left), (_, right)| left.total_cmp(right))?;
    let since = slowest.shift.map(|shift| shift.since);
    let checks = shared.held_checks.iter().map(String::as_str).collect();
    let hold = holds::HoldSummary::of(&inputs.completed_runs, &checks, since)?;
    let saving = shared.saving(&inputs.completed_runs, since)?;
    let rank_score = weekly_rank(hold.runs, saving.seconds, inputs.recent_days)?;
    let metric = database::types::insights::InsightMetric::JobDurationP95;
    let baseline_value =
        database::types::insights::MetricValue::try_new(metric, slowest.series.p95_seconds?)
            .ok()?;
    let target = database::types::insights::InsightTarget::try_new(
        metric,
        check_or_project_scope(&slowest.series.check_name),
    )
    .unwrap_or_else(|_| unreachable!("JobDurationP95 accepts check/project"));
    let jobs = shared.jobs_label();
    let held_jobs = shared.held_checks.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
    let median_build = format_duration_brief(saving.median_build);
    let evidence = make_evidence(
        &format!(
            "{name} took a median of {median_build} in the sampled runs from {}. It takes most of \
             the time of {held_jobs}.",
            inputs.period_since(since)
        ),
        Some("shared_derivation_build"),
        Some(&format!("project=\"{}\" derivation=\"{name}\"", inputs.project_slug)),
        Some(&format!("/runs/{}", *saving.latest_run)),
        Some(&format!("Inspect run #{}", *saving.latest_run)),
        hold.runs,
        std::iter::once(format!(
            "Projected from {} sampled runs to {} uncached runs. Each counts at most the time \
             spent on {name}.",
            saving.sampled_runs, saving.uncached_runs
        ))
        .chain(slowest.describe_shift())
        .chain(members().map(|check| &check.series).filter_map(|series| {
            if series.cached_count >= series.sample_count {
                return None;
            }
            let durations = describe_durations(series, series.uncached_p50_seconds?);
            Some(format!("{}: {durations}", series.check_name))
        }))
        .collect(),
    );
    Some(SuggestedInsight {
        signal_kind: database::types::insights::InsightSignalKind::Metrics,
        fingerprint: CheckCard::SharedDerivation.fingerprint(name),
        target,
        title: make_title(&format!("Building {name} holds up {jobs}")),
        summary: make_summary(&format!(
            "{held_jobs}: {} The slowest takes a median of {} when uncached.",
            hold.describe(),
            format_duration_brief(typical)
        )),
        action: make_action(&format!(
            "{jobs} need the same derivation, {name}. Jobs that share a Nix store wait while one \
             of them builds it."
        )),
        evidence,
        options: make_options(vec![
            make_option(
                &format!("Speed up the build of {name}"),
                "Shortens every job that needs it. Compare its phases in the linked run first.",
                database::types::insights::OptionEffort::Medium,
                true,
            ),
            make_option(
                "Merge the jobs that need it into one check",
                "Frees the slots of the waiting jobs but does not shorten the run by itself.",
                database::types::insights::OptionEffort::Low,
                false,
            ),
        ]),
        expected_impact: weekly_impact(rank_score),
        confidence: make_confidence(0.60 + f64::from(saving.sampled_runs.min(8)) * 0.03),
        rank_score,
        baseline_value,
        baseline_days: inputs.recent_days,
        baseline_since: since,
        baseline_sample_count: make_sample_count(slowest.series.sample_count),
    })
}

fn suggest_metrics_and_ci(
    inputs: &SuggestionInputs,
    findings: &derivations::BuildFindings,
    out: &mut Vec<SuggestedInsight>,
) {
    let kind = database::types::insights::InsightSignalKind::Metrics;
    let period = inputs.recent_period();
    let current = shifts::CurrentCheck::all(inputs);

    let mut held_by_shared_builds = std::collections::BTreeSet::new();
    for (name, shared) in &findings.shared {
        if let Some(suggestion) = suggest_shared_derivation(inputs, &current, name, shared) {
            held_by_shared_builds.extend(shared.held_checks.iter().map(String::as_str));
            out.push(suggestion);
        }
    }

    for check in &current {
        let slowest = &check.series;
        let since = check.shift.map(|shift| shift.since);
        if inputs.is_removed(&slowest.check_name)
            || held_by_shared_builds.contains(slowest.check_name.as_str())
        {
            continue;
        }
        let Some(typical) = over_budget_seconds(slowest) else { continue };
        let checks = std::iter::once(slowest.check_name.as_str()).collect();
        let Some(hold) = holds::HoldSummary::of(&inputs.completed_runs, &checks, since) else {
            continue;
        };
        let Some(rank_score) =
            weekly_rank(slowest.sample_count, hold.weekly_seconds(), inputs.recent_days)
        else {
            continue;
        };
        let Some(p95) = slowest.p95_seconds.filter(|v| v.is_finite()) else { continue };
        let step = inputs.slow_steps.get(&slowest.check_name);
        let cause = step.map_or(
            "Step and derivation timings are missing from the sampled logs.",
            String::as_str,
        );
        let trend = duration_trend(
            inputs.daily_durations.get(&slowest.check_name).map_or(&[][..], Vec::as_slice),
        );
        let durations = describe_durations(slowest, typical);
        let fp = CheckCard::SlowestCheck.fingerprint(&slowest.check_name);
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
                "Check {} from {}: {durations} The p95 over all runs is {}.",
                slowest.check_name,
                inputs.period_since(since),
                format_duration_brief(p95)
            ),
            Some("job_duration_p95"),
            Some(&query),
            Some(&link),
            Some("View check duration trend"),
            slowest.sample_count,
            check
                .describe_shift()
                .into_iter()
                .chain([
                    hold.describe_estimate(inputs.recent_days),
                    trend.clone(),
                    cause.to_owned(),
                    findings.describe(&slowest.check_name),
                ])
                .collect(),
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
                "{} exceeds the 5 min budget (median {} uncached)",
                slowest.check_name,
                format_duration_brief(typical)
            )),
            summary: make_summary(&format!(
                "{} {durations} {}",
                hold.describe(),
                check.describe_shift().as_deref().unwrap_or(&trend)
            )),
            action: make_action(cause),
            evidence,
            options,
            expected_impact: weekly_impact(rank_score),
            confidence,
            rank_score,
            baseline_value,
            baseline_days: inputs.recent_days,
            baseline_since: since,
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
            && !check.has_settled()
    }) {
        let Some(duration) = inputs
            .check_duration_series
            .iter()
            .find(|series| series.check_name == flaky.check_name)
            .and_then(|series| series.uncached_p50_seconds)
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
        let fp = CheckCard::FlakyCheck.fingerprint(&flaky.check_name);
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
            baseline_since: None,
            baseline_sample_count: make_sample_count(flaky.evaluated_commits),
        });
    }

    cargo::suggest_cache_misses(inputs, findings, &current, out);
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
                baseline_since: None,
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
                    baseline_since: None,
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
                    baseline_since: None,
                    baseline_sample_count: make_sample_count(finding.sighting_count.max(1)),
                });
            },
            database::types::sentinel::SentinelProbeKind::Crash
            | database::types::sentinel::SentinelProbeKind::Mutants
            | database::types::sentinel::SentinelProbeKind::Failures
            | database::types::sentinel::SentinelProbeKind::Traces
            | database::types::sentinel::SentinelProbeKind::Flaky
            | database::types::sentinel::SentinelProbeKind::Digest => {},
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
            baseline_since: None,
            baseline_sample_count: make_sample_count(anomaly.sample_count.max(1)),
        });
    }
}

#[must_use]
pub fn synthesize_suggestions(inputs: &SuggestionInputs) -> Vec<SuggestedInsight> {
    ranked_suggestions(inputs, &derivations::BuildFindings::of(inputs)).0
}

fn ranked_suggestions(
    inputs: &SuggestionInputs,
    findings: &derivations::BuildFindings,
) -> (
    Vec<SuggestedInsight>,
    std::collections::BTreeSet<database::types::insights::InsightFingerprint>,
) {
    let mut raw = Vec::new();
    suggest_fuzzing(inputs, &mut raw);
    suggest_mutation(inputs, &mut raw);
    suggest_metrics_and_ci(inputs, findings, &mut raw);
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
    workspace: u32,
}

impl CargoBuildState {
    fn new(restored: bool, command: &str) -> Self {
        Self { restored, command: command.to_owned(), external: 0, workspace: 0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CrateSource {
    External,
    Workspace,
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

fn parse_crate_source(body: &str) -> Option<CrateSource> {
    let rest = body.strip_prefix("Compiling ").or_else(|| body.strip_prefix("Checking "))?;
    let (_crate_name, after_name) = rest.split_once(" v")?;
    if !after_name.starts_with(|first: char| first.is_ascii_digit()) {
        return None;
    }
    let Some((_, source)) = after_name.split_once(" (") else {
        return Some(CrateSource::External);
    };
    if ["https://", "http://", "ssh://", "git://"].iter().any(|scheme| source.starts_with(scheme)) {
        Some(CrateSource::External)
    } else if source.starts_with('/') {
        Some(CrateSource::Workspace)
    } else {
        None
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
    restored: Vec<CargoCommandRun>,
    slowest: Option<(String, f64)>,
    builds: derivations::BuildLog,
}

fn process_cargo_log_line(
    stream: database::types::JobLogStream,
    raw_line: &str,
    at: time::OffsetDateTime,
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
                builds.insert(String::new(), CargoBuildState::new(false, cmd));
            }
        }
        return;
    }
    let (derivation, body) = split_derivation_prefix(line);
    scan.builds.read_line(derivation, body, at);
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
            CargoBuildState::new(!is_deps_derivation(derivation), "cargo"),
        );
    } else if let Some(cmd) = parse_cargo_command(body) {
        let restored = builds.get(derivation).is_some_and(|b| b.restored);
        builds.insert(derivation.to_owned(), CargoBuildState::new(restored, cmd));
    } else if let Some(source) = parse_crate_source(body) {
        match source {
            CrateSource::External => {
                let entry = builds
                    .entry(derivation.to_owned())
                    .or_insert_with(|| CargoBuildState::new(false, "cargo"));
                entry.external = entry.external.saturating_add(1);
            },
            CrateSource::Workspace => {
                if let Some(entry) = builds.get_mut(derivation) {
                    entry.workspace = entry.workspace.saturating_add(1);
                }
            },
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
            builds.insert(derivation.to_owned(), CargoBuildState::new(true, "cargo"));
            scan.restored.push(CargoCommandRun {
                derivation: derivation.to_owned(),
                command: state.command,
                external_crates: state.external,
                workspace_crates: state.workspace,
                seconds,
            });
        }
    } else if body.starts_with("error: could not compile ")
        && let Some(entry) = builds.get_mut(derivation)
    {
        if entry.restored {
            entry.external = 0;
            entry.workspace = 0;
        } else {
            builds.remove(derivation);
        }
    }
}

fn scan_cargo_log(chunks: &[database::queries::insights::JobLogChunkForScan]) -> CargoScan {
    let mut remaining_bytes = CARGO_LOG_SCAN_BYTES_MAX;
    let mut completed_commands: usize = 0;
    let mut tails: std::collections::BTreeMap<database::types::JobLogStream, String> =
        std::collections::BTreeMap::new();
    let mut builds: std::collections::BTreeMap<String, CargoBuildState> =
        std::collections::BTreeMap::new();
    let mut scan = CargoScan::default();
    let mut ended_at = None;

    for chunk in chunks {
        if remaining_bytes == 0 || completed_commands >= CARGO_LOG_COMMANDS_MAX {
            break;
        }
        ended_at = Some(chunk.created_at);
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
                chunk.created_at,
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
        if let Some(ended_at) = ended_at
            && !tail.is_empty()
        {
            process_cargo_log_line(
                stream,
                &tail,
                ended_at,
                &mut builds,
                &mut completed_commands,
                &mut scan,
            );
        }
    }
    assert!(builds.len() <= CARGO_LOG_BUILDS_MAX);
    assert!(scan.restored.len() <= CARGO_LOG_COMMANDS_MAX);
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
                suggested_only: false,
                after: None,
            },
            finding_limit,
        )
        .await?;
        sentinel_findings.extend(page.findings);
    }
    Ok(SharedSweepContext { sentinel_findings })
}

fn longest_checks(
    seconds_by_check: std::collections::BTreeMap<&str, f64>,
) -> impl Iterator<Item = &str> {
    let mut checks: Vec<_> = seconds_by_check.into_iter().collect();
    checks.sort_by(|(_, left), (_, right)| right.total_cmp(left));
    checks.into_iter().take(CARGO_SCAN_CHECKS_MAX).map(|(check, _)| check)
}

struct ScannableCargoJob {
    job_id: database::types::JobId,
    check_name: String,
    run_id: database::types::RunId,
    started_at: time::OffsetDateTime,
    finished_at: time::OffsetDateTime,
}

struct ProjectSweepData {
    window_days: crate::insights::BaselineDays,
    recent_days: crate::insights::BaselineDays,
    window_start: time::OffsetDateTime,
    recent_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
    current_checks: Option<std::collections::BTreeSet<String>>,
    jobs: Vec<database::queries::performance::PerformanceJob>,
    completed_runs: Vec<holds::CompletedRun>,
    successful_runs: std::collections::BTreeMap<String, u32>,
    scanned_checks: std::collections::BTreeSet<String>,
    scannable_jobs: Vec<ScannableCargoJob>,
    log_chunks_by_job: std::collections::BTreeMap<
        database::types::JobId,
        Vec<database::queries::insights::JobLogChunkForScan>,
    >,
    targets: Vec<database::queries::projects::TargetRow>,
    fuzz_jobs: Vec<database::queries::runs::JobRow>,
    crash_artifacts: Vec<database::queries::runs::JobArtifactRow>,
    fuzz_artifacts: Vec<database::queries::runs::JobArtifactRow>,
    priority_config: crate::mutants::PriorityConfig,
    mutation_jobs: Vec<database::queries::runs::JobRow>,
    mutation_payloads: crate::mutants::MutationReportPayloads,
    project_observability: Option<database::queries::observability::ProjectObservabilityRow>,
    outcome_history: std::collections::BTreeMap<
        database::types::insights::InsightSignalKind,
        database::queries::insights::SignalOutcomeCounts,
    >,
}

async fn fetch_project_sweep_data(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::ci_projects::Project,
    window_days: crate::insights::BaselineDays,
    recent_days: crate::insights::BaselineDays,
    window_end: time::OffsetDateTime,
) -> Result<ProjectSweepData, database::Error> {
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
    let completed_runs = holds::completed_runs(&jobs, recent_start);
    let completed: std::collections::BTreeSet<_> =
        completed_runs.iter().map(|run| run.run_id).collect();
    let scannable = || {
        recent_jobs.iter().filter_map(|job| {
            let finished = job.state == database::types::JobState::Succeeded
                && completed.contains(&job.run_id)
                && !crate::performance::is_cached(job);
            finished.then_some((job, job.started_at?, job.finished_at?))
        })
    };
    let mut seconds_by_check = std::collections::BTreeMap::new();
    for (job, started_at, finished_at) in scannable() {
        *seconds_by_check.entry(job.name.as_str()).or_insert(0.0) +=
            (finished_at - started_at).as_seconds_f64().max(0.0);
    }
    let scanned_checks: std::collections::BTreeSet<String> =
        longest_checks(seconds_by_check).map(str::to_owned).collect();
    let mut successful_runs = std::collections::BTreeMap::new();
    let mut scannable_jobs = Vec::new();
    let mut scan_job_ids = Vec::new();
    for (job, started_at, finished_at) in scannable() {
        let name = job.name.as_str();
        let count = successful_runs.entry(name.to_owned()).or_insert(0);
        *count += 1;
        if *count > CACHE_RUNS_PER_CHECK {
            continue;
        }
        if !scanned_checks.contains(name) {
            continue;
        }
        scan_job_ids.push(job.id);
        scannable_jobs.push(ScannableCargoJob {
            job_id: job.id,
            check_name: name.to_owned(),
            run_id: job.run_id,
            started_at,
            finished_at,
        });
    }
    let log_chunks_by_job =
        database::queries::insights::list_job_log_chunks_for_scan_batch(connection, &scan_job_ids)
            .await?;

    let targets =
        database::queries::projects::list_targets_for_project(connection, project.id).await?;
    let fuzz_jobs =
        database::queries::fuzz::list_fuzz_jobs_for_project(connection, project.id).await?;
    let crash_artifacts = database::queries::fuzz::list_unacknowledged_project_crash_artifacts(
        connection, project.id,
    )
    .await?
    .into_rows();
    let sampled_fuzz: Vec<_> = targets
        .iter()
        .filter(|target| target.kind == database::types::JobKind::Fuzz)
        .flat_map(|target| fuzzing::finished_runs(&fuzz_jobs, target))
        .collect();
    let fuzz_artifacts = fuzzing::load_artifacts(connection, &sampled_fuzz).await?;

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
    let mutation_payloads =
        crate::mutants::load_mutation_report_payloads(connection, &mutation_jobs).await?;

    let project_observability =
        database::queries::observability::get_project_observability(connection, project.id).await?;
    let outcome_history =
        database::queries::insights::list_signal_outcome_counts(connection, project.id).await?;

    Ok(ProjectSweepData {
        window_days,
        recent_days,
        window_start,
        recent_start,
        window_end,
        current_checks,
        jobs,
        completed_runs,
        successful_runs,
        scanned_checks,
        scannable_jobs,
        log_chunks_by_job,
        targets,
        fuzz_jobs,
        crash_artifacts,
        fuzz_artifacts,
        priority_config,
        mutation_jobs,
        mutation_payloads,
        project_observability,
        outcome_history,
    })
}

fn build_project_inputs(
    project: &database::queries::ci_projects::Project,
    shared: &SharedSweepContext,
    data: ProjectSweepData,
    fleet: Option<&mut fleet::FleetQueue>,
) -> SuggestionInputs {
    let recent_jobs =
        &data.jobs[..data.jobs.partition_point(|job| job.created_at >= data.recent_start)];
    let recent = crate::performance::compute_project_performance(
        project.clone(),
        &[],
        recent_jobs,
        &[],
        &[],
        Vec::new(),
        data.recent_start,
        data.window_end,
    );
    let daily_durations = if data.window_start == data.recent_start {
        recent
            .check_duration_series
            .iter()
            .map(|series| (series.check_name.clone(), series.daily.clone()))
            .collect()
    } else {
        crate::performance::compute_daily_check_durations(
            &data.jobs,
            data.window_start,
            data.window_end,
        )
    };

    if let Some(fleet) = fleet {
        fleet.observe(project, &data.jobs, data.recent_start);
    }

    let mut cargo_scans = Vec::new();
    let mut slow_steps = std::collections::BTreeMap::new();
    let mut build_scans = Vec::new();
    let mut timings = std::collections::BTreeMap::new();
    for job in data.scannable_jobs {
        let chunks = data.log_chunks_by_job.get(&job.job_id).map_or(&[][..], Vec::as_slice);
        let scan = scan_cargo_log(chunks);
        if let Some((step, seconds)) = scan.slowest
            && timings.get(job.check_name.as_str()).is_none_or(|longest| seconds > *longest)
        {
            timings.insert(job.check_name.clone(), seconds);
            slow_steps.insert(
                job.check_name.clone(),
                format!(
                    "Slowest sampled Cargo step was {} ({}) in run #{}.",
                    step,
                    format_duration_brief(seconds),
                    *job.run_id
                ),
            );
        }
        build_scans.push(derivations::BuildScan {
            check_name: job.check_name.clone(),
            run_id: job.run_id,
            started_at: job.started_at,
            finished_at: job.finished_at,
            log: scan.builds,
        });
        if !scan.restored.is_empty() {
            cargo_scans.push(CargoJobScan {
                check_name: job.check_name,
                run_id: job.run_id,
                commands: scan.restored,
            });
        }
    }

    let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
        data.targets.iter().map(|t| (t.id, t.name.clone().into_string())).collect();
    let jobs_by_id: std::collections::BTreeMap<
        database::types::JobId,
        &database::queries::runs::JobRow,
    > = data.fuzz_jobs.iter().map(|job| (job.id, job)).collect();

    let mut crash_groups: std::collections::BTreeMap<String, FuzzCrashSignal> =
        std::collections::BTreeMap::new();
    for artifact in &data.crash_artifacts {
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

    let runs_by_target: Vec<_> = data
        .targets
        .iter()
        .filter(|target| target.kind == database::types::JobKind::Fuzz)
        .map(|target| (target, fuzzing::finished_runs(&data.fuzz_jobs, target)))
        .filter(|(_, matching)| !matching.is_empty())
        .collect();
    let sampled: Vec<_> =
        runs_by_target.iter().flat_map(|(_, matching)| matching.iter().copied()).collect();
    let results_by_job = fuzzing::results_from_artifacts(&sampled, &data.fuzz_artifacts);

    let mut fuzz_targets = Vec::new();
    for (target, matching) in runs_by_target {
        let results: Vec<_> =
            matching.iter().filter_map(|job| results_by_job.get(&job.id).copied()).collect();
        assert_eq!(results.len(), matching.len());
        let total_runs = u32::try_from(matching.len()).unwrap_or(u32::MAX);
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
            enabled: target.enabled,
            total_runs,
            crashed_runs: fuzzing::crashed_runs(&results),
            no_work_runs: fuzzing::no_work_runs(&results),
            latest_no_work: fuzzing::latest_no_work(&results),
            latest_execs_per_sec,
            previous_execs_per_sec,
            stagnant_runs,
            latest_executions,
            latest_coverage_edges,
            latest_corpus_files,
        });
    }

    let aggregated_mutants = crate::mutants::aggregate_mutation_jobs_from_payloads(
        &data.mutation_jobs,
        &data.mutation_payloads,
        &[],
    );
    let clustered_mutants = crate::mutants::cluster_survivors(
        &aggregated_mutants.missed_mutants,
        &std::collections::BTreeSet::new(),
        &data.priority_config,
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

    let mut sentinel_findings = Vec::new();
    for finding in &shared.sentinel_findings {
        if !finding_matches_project(finding, project, data.project_observability.as_ref()) {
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

    SuggestionInputs {
        project_slug: project.slug.as_str().to_owned(),
        window_days: data.window_days,
        recent_days: data.recent_days,
        window_end: data.window_end,
        current_checks: data.current_checks,
        daily_durations,
        slow_steps,
        successful_runs: data.successful_runs,
        scanned_checks: data.scanned_checks,
        check_duration_series: recent.check_duration_series,
        flaky_checks: recent.flaky_checks,
        fuzz_crashes,
        fuzz_targets,
        mutation_clusters,
        completed_runs: data.completed_runs,
        build_scans,
        cargo_scans,
        sentinel_findings,
        trace_anomalies: Vec::new(),
        outcome_history: data.outcome_history,
    }
}

async fn save_suggestions(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    suggestions: &[SuggestedInsight],
    window_end: time::OffsetDateTime,
    summary: &mut SweepSummary,
) -> Result<(), database::Error> {
    for suggestion in suggestions {
        let window_start = suggestion.baseline_since.unwrap_or_else(|| {
            window_end - time::Duration::days(i64::from(suggestion.baseline_days.days()))
        });
        assert!(window_start < window_end);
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
            fingerprint: Some(suggestion.fingerprint.clone()),
            target: suggestion.target.clone(),
            title: suggestion.title.clone(),
            summary: Some(suggestion.summary.clone()),
            action: suggestion.action.clone(),
            evidence: suggestion.evidence.clone(),
            options: suggestion.options.clone(),
            expected_impact: Some(suggestion.expected_impact.clone()),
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

async fn persist_project_sweep(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    inputs: SuggestionInputs,
    findings: derivations::BuildFindings,
    suggestions: Vec<SuggestedInsight>,
    confirmed: std::collections::BTreeSet<database::types::insights::InsightFingerprint>,
) -> Result<SweepSummary, database::Error> {
    let state = std::sync::Arc::new((inputs, findings, suggestions, confirmed));
    pool.write(async move |connection| {
        let (inputs, findings, suggestions, confirmed) = state.as_ref();
        let mut summary = SweepSummary::default();
        save_suggestions(connection, project_id, suggestions, inputs.window_end, &mut summary)
            .await?;
        let scope = database::queries::insights::RecheckScope::Project(project_id);
        let judge = |card: &database::queries::insights::OpenSuggestion| {
            recheck::judge_check(inputs, findings, confirmed, card)
        };
        database::queries::insights::recheck_open_suggestions(
            connection,
            scope,
            inputs.window_end,
            &judge,
        )
        .await?;
        database::queries::insights::recheck_filed_suggestions(
            connection,
            scope,
            inputs.window_end,
            &judge,
        )
        .await?;
        summary.projects_scanned = 1;
        Ok(summary)
    })
    .await
}

pub async fn sweep_project_suggestions(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    window_days: crate::insights::BaselineDays,
) -> Result<SweepProjectOutcome, database::Error> {
    let recent = recent_days(window_days);
    let fetched = Box::pin(pool.read(async move |connection| {
        let Some(project) =
            database::queries::ci_projects::find_project_by_id(connection, project_id).await?
        else {
            return Ok(None);
        };
        let shared = load_shared_sweep_context(connection).await?;
        let end = connection.now().get();
        let data = fetch_project_sweep_data(connection, &project, window_days, recent, end).await?;
        Ok(Some((project, shared, data)))
    }))
    .await?;
    let Some((project, shared, data)) = fetched else {
        return Ok(SweepProjectOutcome::ProjectNotFound);
    };
    let inputs = build_project_inputs(&project, &shared, data, None);
    let findings = derivations::BuildFindings::of(&inputs);
    let (suggestions, confirmed) = ranked_suggestions(&inputs, &findings);
    let summary =
        Box::pin(persist_project_sweep(pool, project.id, inputs, findings, suggestions, confirmed))
            .await?;
    Ok(SweepProjectOutcome::Swept(summary))
}

pub async fn sweep_all_projects(
    pool: &database::Pool,
    window_days: crate::insights::BaselineDays,
) -> Result<SweepSummary, database::Error> {
    let (enabled, shared, end) = Box::pin(pool.read(async move |connection| {
        let enabled = database::queries::ci_projects::list_insight_projects(connection).await?;
        let shared = load_shared_sweep_context(connection).await?;
        Ok((enabled, shared, connection.now().get()))
    }))
    .await?;
    let recent = recent_days(window_days);
    let mut total = SweepSummary::default();
    let mut fleet = fleet::FleetQueue::default();
    for project in enabled {
        let project = std::sync::Arc::new(project);
        let read_project = std::sync::Arc::clone(&project);
        let data = Box::pin(pool.read(async move |connection| {
            fetch_project_sweep_data(connection, &read_project, window_days, recent, end).await
        }))
        .await?;
        let inputs = build_project_inputs(&project, &shared, data, Some(&mut fleet));
        let findings = derivations::BuildFindings::of(&inputs);
        let (suggestions, confirmed) = ranked_suggestions(&inputs, &findings);
        let project_summary = Box::pin(persist_project_sweep(
            pool,
            project.id,
            inputs,
            findings,
            suggestions,
            confirmed,
        ))
        .await?;
        total.merge(project_summary);
    }
    let fleet = std::sync::Arc::new(fleet);
    let read_fleet = std::sync::Arc::clone(&fleet);
    let (workers, cause) = pool
        .read(async move |connection| {
            let workers = database::queries::performance::list_online_capacity(connection).await?;
            let cause = read_fleet.occupancy(connection).await?;
            Ok((workers, cause))
        })
        .await?;
    let mut confirmed = std::collections::BTreeSet::new();
    let fleet_suggestion = fleet.suggestion(&workers, recent, end, &cause);
    if let Some((_, suggestion)) = &fleet_suggestion {
        confirmed.insert(suggestion.fingerprint.clone());
    }
    let runs = fleet.run_count();
    let fleet_write = std::sync::Arc::new((fleet_suggestion, confirmed));
    let fleet_summary = pool
        .write(async move |connection| {
            let (fleet_suggestion, confirmed) = fleet_write.as_ref();
            let mut summary = SweepSummary::default();
            if let Some((owner, suggestion)) = fleet_suggestion {
                save_suggestions(
                    connection,
                    *owner,
                    std::slice::from_ref(suggestion),
                    end,
                    &mut summary,
                )
                .await?;
            }
            let scope = database::queries::insights::RecheckScope::FleetQueue;
            let judge = |card: &database::queries::insights::OpenSuggestion| {
                recheck::judge_queue(runs, recent, confirmed, card)
            };
            database::queries::insights::recheck_open_suggestions(connection, scope, end, &judge)
                .await?;
            database::queries::insights::recheck_filed_suggestions(connection, scope, end, &judge)
                .await?;
            Ok(summary)
        })
        .await?;
    total.merge(fleet_summary);
    Ok(total)
}

#[cfg(test)]
mod tests {
    pub(super) fn completed_run(
        id: i64,
        jobs: &[(&str, i64, i64, bool)],
    ) -> super::holds::CompletedRun {
        let at = |seconds| time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(seconds);
        super::holds::CompletedRun {
            run_id: database::types::RunId::try_from(id).unwrap(),
            jobs: jobs
                .iter()
                .map(|(name, started, finished, cached)| super::holds::FinishedJob {
                    check_name: (*name).to_owned(),
                    started_at: at(*started),
                    finished_at: at(*finished),
                    cached: *cached,
                    passed: true,
                })
                .collect(),
        }
    }

    #[test]
    fn a_job_that_runs_for_its_whole_slot_is_not_over_the_check_budget() {
        let runs = (1..=8).map(|id| completed_run(id, &[("fuzz:forwarded", 0, 430, false)]));
        let mut inputs = inputs_for(runs.collect(), Vec::new());
        let over_budget = |inputs: &super::SuggestionInputs| {
            super::over_budget_seconds(&inputs.check_duration_series[0])
        };
        assert_eq!(over_budget(&inputs), Some(430.0));
        for kind in [database::types::JobKind::Fuzz, database::types::JobKind::Mutation] {
            inputs.check_duration_series[0].kind = kind;
            assert_eq!(over_budget(&inputs), None);
            let mut suggested = Vec::new();
            let findings = super::derivations::BuildFindings::default();
            super::suggest_metrics_and_ci(&inputs, &findings, &mut suggested);
            assert_eq!(suggested, []);
        }
    }

    pub(super) fn inputs_for(
        completed_runs: Vec<super::holds::CompletedRun>,
        build_scans: Vec<super::derivations::BuildScan>,
    ) -> super::SuggestionInputs {
        let week = crate::insights::BaselineDays::try_new(7).unwrap();
        let mut durations = std::collections::BTreeMap::<_, (Vec<f64>, Vec<f64>)>::new();
        for job in completed_runs.iter().flat_map(|run| &run.jobs) {
            let seconds = (job.finished_at - job.started_at).as_seconds_f64();
            let (all, uncached) = durations.entry(job.check_name.clone()).or_default();
            all.push(seconds);
            if !job.cached {
                uncached.push(seconds);
            }
        }
        let count = |samples: &[f64]| u32::try_from(samples.len()).unwrap();
        super::SuggestionInputs {
            project_slug: "garimpo".to_owned(),
            window_days: week,
            recent_days: week,
            window_end: time::OffsetDateTime::UNIX_EPOCH,
            current_checks: None,
            daily_durations: std::collections::BTreeMap::new(),
            scanned_checks: build_scans.iter().map(|scan| scan.check_name.clone()).collect(),
            slow_steps: std::collections::BTreeMap::new(),
            successful_runs: durations
                .iter()
                .map(|(check, (_, uncached))| (check.clone(), count(uncached)))
                .collect(),
            check_duration_series: durations
                .into_iter()
                .map(|(check_name, (all, uncached))| crate::performance::CheckDurationSeries {
                    check_name,
                    kind: database::types::JobKind::NixBuild,
                    sample_count: count(&all),
                    p50_seconds: crate::performance::percentile(&all, 0.5),
                    p95_seconds: crate::performance::percentile(&all, 0.95),
                    cached_count: count(&all) - count(&uncached),
                    uncached_p50_seconds: crate::performance::percentile(&uncached, 0.5),
                    infra_failures: 0,
                    code_failures: 0,
                    evaluated_commits: count(&all),
                    flaky_commits: 0,
                    daily: Vec::new(),
                })
                .collect(),
            flaky_checks: Vec::new(),
            fuzz_crashes: Vec::new(),
            fuzz_targets: Vec::new(),
            mutation_clusters: Vec::new(),
            completed_runs,
            build_scans,
            cargo_scans: Vec::new(),
            sentinel_findings: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        }
    }

    #[test]
    fn only_the_check_that_finishes_last_is_credited_with_its_lead() {
        let runs = (1..=20)
            .map(|id| completed_run(id, &[("image", 0, 640, false), ("tests", 0, 600, false)]))
            .collect();
        let cards = super::synthesize_suggestions(&inputs_for(runs, Vec::new()));
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].fingerprint.as_str(), "metrics:slowest-check:image");
        assert!((cards[0].rank_score.get() - 20.0 * 40.0 / 60.0).abs() < 1e-9);
        let summary = cards[0].summary.as_str();
        assert!(summary.contains("Finished last in 20 of 20 runs"), "{summary}");
        assert!(summary.contains("a median of 40s"), "{summary}");
        let details = cards[0].evidence.details();
        assert!(details.iter().any(|line| line.starts_with("The sampled logs cannot show")));
    }

    #[test]
    fn a_usually_cached_check_reports_its_uncached_duration_and_cached_share() {
        let runs = (1..=20)
            .map(|id| {
                let cached = id > 4;
                let finished = if cached { 1 } else { 600 };
                completed_run(id, &[("image", 0, finished, cached), ("lint", 0, 60, false)])
            })
            .collect();
        let cards = super::synthesize_suggestions(&inputs_for(runs, Vec::new()));
        assert_eq!(cards.len(), 1);
        assert!(cards[0].title.as_str().contains("median 10.0m uncached"));
        assert!((cards[0].rank_score.get() - 4.0 * 540.0 / 60.0).abs() < 1e-9);
        let summary = cards[0].summary.as_str();
        assert!(summary.contains("Finished last in 4 of 20 runs"), "{summary}");
        assert!(summary.contains("10.0m over 4 uncached runs"), "{summary}");
        assert!(summary.contains("16 of 20 runs (80%) were cached"), "{summary}");
    }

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
                kind: database::types::JobKind::NixBuild,
                sample_count: 12,
                p50_seconds: Some(420.0),
                p95_seconds: Some(910.0),
                cached_count: 0,
                uncached_p50_seconds: Some(420.0),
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
                commits_until_flake: 10,
                passes_since_flake: 0,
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
                enabled: true,
                total_runs: 5,
                crashed_runs: 2,
                no_work_runs: 0,
                latest_no_work: super::fuzzing::NoWorkRuns::default(),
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
            completed_runs: (1..=12)
                .map(|id| completed_run(id, &[("nix-flake-check", 0, 420, false)]))
                .collect(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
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
        assert!(suggestions.iter().any(|suggestion| {
            suggestion.fingerprint.as_str() == "metrics:slowest-check:nix-flake-check"
        }));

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
        let key = |name| super::CheckCard::SlowestCheck.fingerprint(name);
        assert_eq!(key("build").as_str(), "metrics:slowest-check:build");
        assert_ne!(key("Build"), key("build"));
        for card in super::CheckCard::ALL {
            assert_eq!(super::CheckCard::of(&card.fingerprint("build")), Some(card));
            assert_eq!(super::CheckCard::of(&card.fingerprint(&"a".repeat(255))), Some(card));
        }
        let other = database::types::insights::InsightFingerprint::parse(
            "metrics:slowest-checks:build".to_owned(),
        );
        assert_eq!(super::CheckCard::of(&other.unwrap()), None);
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
                    kind: database::types::JobKind::NixBuild,
                    sample_count: 5,
                    p50_seconds: Some(420.0),
                    p95_seconds: Some(420.0),
                    cached_count: 0,
                    uncached_p50_seconds: Some(420.0),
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
            completed_runs: (0_i64..)
                .take(super::SUGGESTIONS_PER_PROJECT_MAX + 1)
                .map(|i| completed_run(i + 1, &[(&format!("check-{i}"), 0, 900, false)]))
                .collect(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
            sentinel_findings: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };
        let findings = super::derivations::BuildFindings::of(&inputs);
        let (saved, confirmed) = super::ranked_suggestions(&inputs, &findings);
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
            super::recheck::judge_check(&inputs, &findings, &confirmed, &card),
            database::queries::insights::RecheckVerdict::Confirmed
        );
    }

    #[test]
    fn cargo_log_scanner_records_every_restored_command_and_ignores_the_deps_derivation() {
        let make_chunk = |stream, text: &str| database::queries::insights::JobLogChunkForScan {
            stream,
            data: database::types::ci::JobLogChunkData::try_from(text.as_bytes().to_vec()).unwrap(),
            created_at: time::OffsetDateTime::UNIX_EPOCH,
        };

        let rebuilt_log = concat!(
            "garimpo-clippy> copying cargo artifacts from /nix/store/abc-deps\n",
            "garimpo-clippy> + cargo clippy --workspace\n",
            "garimpo-clippy>    Compiling serde v1.0.230\n",
            "garimpo-clippy>    Checking tokio v1.54.1\n",
            "garimpo-clippy>    Checking database v0.1.0 (/build/source/database)\n",
            "garimpo-clippy>     Finished `dev` profile [unoptimized] target(s) in 1m 12.5s\n",
            "garimpo-clippy> + cargo clippy -p seal\n",
            "garimpo-clippy>    Checking seal v0.1.0 (/build/source/seal)\n",
            "garimpo-clippy>     Finished `dev` profile [unoptimized] target(s) in 3s\n",
            "garimpo-clippy>    Compiling fork v0.1.0 (https://github.com/a/b?rev=c#c)\n",
            "garimpo-clippy>     Finished `dev` profile [unoptimized] target(s) in 4s\n",
        );
        let scan = |text| {
            super::scan_cargo_log(&[make_chunk(database::types::JobLogStream::Stderr, text)])
                .restored
        };
        let run =
            |derivation: &str, command: &str, crates: (u32, u32), seconds| super::CargoCommandRun {
                derivation: derivation.to_owned(),
                command: command.to_owned(),
                external_crates: crates.0,
                workspace_crates: crates.1,
                seconds,
            };
        assert_eq!(
            scan(rebuilt_log),
            [
                run("garimpo-clippy", "cargo clippy --workspace", (2, 1), 72.5),
                run("garimpo-clippy", "cargo clippy -p seal", (0, 1), 3.0),
                run("garimpo-clippy", "cargo", (1, 0), 4.0),
            ]
        );

        let deps_only_log = concat!(
            "garimpo-deps> copying cargo artifacts from /nix/store/empty\n",
            "garimpo-deps> + cargo build\n",
            "garimpo-deps>    Compiling serde v1.0.230\n",
            "garimpo-deps>     Finished `dev` profile [unoptimized] target(s) in 40.0s\n",
        );
        assert_eq!(scan(deps_only_log), []);

        let ansi_and_eof_log = concat!(
            "garimpo-test> copying cargo artifacts from /nix/store/abc-deps\n",
            "garimpo-test> \x1b[2K+ cargo nextest run\n",
            "garimpo-test> \x1b[1;32m   Compiling\x1b[0m serde v1.0.230\n",
            "garimpo-test>     Finished `test` profile [unoptimized] target(s) in 12.5s",
        );
        assert_eq!(
            scan(ansi_and_eof_log),
            [run("garimpo-test", "cargo nextest run", (1, 0), 12.5)]
        );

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
                    kind: database::types::JobKind::NixBuild,
                    sample_count: 12,
                    p50_seconds: Some(250.0),
                    p95_seconds: Some(850.0),
                    cached_count: 0,
                    uncached_p50_seconds: Some(250.0),
                    infra_failures: 0,
                    code_failures: 2,
                    evaluated_commits: 10,
                    flaky_commits: 0,
                    daily: Vec::new(),
                },
                crate::performance::CheckDurationSeries {
                    check_name: "slow".to_owned(),
                    kind: database::types::JobKind::NixBuild,
                    sample_count: 10,
                    p50_seconds: Some(f64::NAN),
                    p95_seconds: Some(f64::INFINITY),
                    cached_count: 0,
                    uncached_p50_seconds: Some(f64::NAN),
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
                commits_until_flake: 10,
                passes_since_flake: 0,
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
            completed_runs: (1..=6)
                .map(|id| completed_run(id, &[("clippy", 0, 900, false)]))
                .collect(),
            build_scans: Vec::new(),
            cargo_scans: (1_i64..=6)
                .map(|id| super::CargoJobScan {
                    check_name: "clippy".to_owned(),
                    run_id: database::types::RunId::try_from(id).unwrap(),
                    commands: vec![super::CargoCommandRun {
                        derivation: "clippy".to_owned(),
                        command: long_cmd.clone(),
                        external_crates: 10,
                        workspace_crates: 1,
                        seconds: if id == 6 { f64::INFINITY } else { 600.0 },
                    }],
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
    fn mutation_suggestions_rank_by_priority_and_emit_three_options() {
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
            completed_runs: Vec::new(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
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
            hold_bot_pull_requests: false,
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
            active_since: now,
            absent_sweeps: database::types::NonNegativeInteger::try_from(0).unwrap(),
            snoozed_until: None,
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
    fn a_flaky_card_expires_once_the_check_stopped_flaking() {
        let jobs = [("lint", 0, 600, false)];
        let mut inputs = inputs_for((1..=36).map(|id| completed_run(id, &jobs)).collect(), vec![]);
        let card = database::queries::insights::OpenSuggestion {
            id: database::types::InsightId::try_from(1).unwrap(),
            fingerprint: super::CheckCard::FlakyCheck.fingerprint("lint"),
            scope_value: Some(database::types::NonEmptyText::try_from("lint".to_owned()).unwrap()),
        };
        let mut judge = |passes_since_flake| {
            inputs.flaky_checks = vec![crate::performance::FlakyCheckSummary {
                check_name: "lint".to_owned(),
                evaluated_commits: 20 + passes_since_flake,
                flaky_commits: 4,
                flaky_rate: 4.0 / f64::from(20 + passes_since_flake),
                commits_until_flake: 20,
                passes_since_flake,
            }];
            let findings = super::derivations::BuildFindings::of(&inputs);
            let (_, confirmed) = super::ranked_suggestions(&inputs, &findings);
            super::recheck::judge_check(&inputs, &findings, &confirmed, &card)
        };
        assert_eq!(judge(15), database::queries::insights::RecheckVerdict::Confirmed);
        assert!(matches!(
            judge(16),
            database::queries::insights::RecheckVerdict::Expire(reason)
                if reason.starts_with("The check passed on 16 commits since it last flaked")
        ));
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
            completed_runs: Vec::new(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
            sentinel_findings: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };
        let card = database::queries::insights::OpenSuggestion {
            id: database::types::InsightId::try_from(1).unwrap(),
            fingerprint: super::CheckCard::CargoCacheMiss.fingerprint("clippy"),
            scope_value: Some(
                database::types::NonEmptyText::try_from("clippy".to_owned()).unwrap(),
            ),
        };
        let findings = super::derivations::BuildFindings::default();
        let confirmed = std::collections::BTreeSet::new();
        assert!(matches!(
            super::recheck::judge_check(&inputs, &findings, &confirmed, &card),
            database::queries::insights::RecheckVerdict::Unverified(note)
                if note.contains("did not read the logs")
        ));
        inputs.scanned_checks.insert("clippy".to_owned());
        assert!(matches!(
            super::recheck::judge_check(&inputs, &findings, &confirmed, &card),
            database::queries::insights::RecheckVerdict::Expire(_)
        ));
    }
}
