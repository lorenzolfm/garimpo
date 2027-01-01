mod cargo;
mod derivations;
mod fleet;
pub(crate) mod fuzz_trends;
pub(crate) mod fuzzing;
mod holds;
mod recheck;
mod shifts;

pub use derivations::BuildLog;
pub use derivations::BuildScan;
pub use derivations::Derivation;
pub use derivations::DerivationBuild;
pub use fuzz_trends::FuzzHistory;
pub use fuzz_trends::FuzzRun;
pub use fuzzing::NoWorkRuns;
pub use holds::CompletedRun;
pub use holds::FinishedJob;

pub const SUGGEST_WINDOW_DAYS_DEFAULT: u16 = 30;
pub const SWEEP_PROJECT_TRANSACTIONS_MAX: u16 = 2;
pub const SWEEP_ALL_TRANSACTIONS_MAX: u16 =
    4 + SWEEP_PROJECT_TRANSACTIONS_MAX * database::types::insights::INSIGHT_PROJECTS_MAX;
const RECENT_DAYS_MAX: u16 = 7;
const CARGO_SCAN_CHECKS_MAX: usize = 16;
const CARGO_LOG_SCAN_BYTES_MAX: usize = 512 * 1024;
pub const CARGO_LOG_LINE_BYTES_MAX: usize = 4_096;
const CARGO_LOG_BUILDS_MAX: usize = 64;
pub const CARGO_LOG_COMMANDS_MAX: usize = 256;

const CHECK_BUDGET_SECONDS: f64 = 300.0;
const LOW: database::types::insights::OptionEffort = database::types::insights::OptionEffort::Low;
const MEDIUM: database::types::insights::OptionEffort =
    database::types::insights::OptionEffort::Medium;
const HIGH: database::types::insights::OptionEffort = database::types::insights::OptionEffort::High;
const CI_MIN_SAMPLES: u32 = 5;
const CI_MIN_WEEKLY_MINUTES: f64 = 10.0;
const FLAKY_CHECK_MIN_RATE: f64 = 0.05;
const QUEUE_WAIT_P95_MIN_SECONDS: f64 = 60.0;
const CACHE_RUNS_PER_CHECK: u32 = 8;
const FUZZ_CRASH_RATE_MIN_RUNS: u32 = 3;
const FUZZ_CRASH_RATE_THRESHOLD: f64 = 0.20;
const MUTATION_CLUSTER_MIN_SURVIVORS: u32 = 2;
const MUTATION_CLUSTER_TOP_MAX: usize = 5;
const MUTATION_REFLECT_WINDOW_DAYS: i16 = 1;
const MUTATION_REFLECT_MIN_RUNS: i32 = 1;
const SUGGESTIONS_PER_PROJECT_MAX: usize = 64;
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationClusterSignal {
    pub tool: project_config::MutationTool,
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
    pub exclude_re: Option<String>,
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
    pub fuzz_histories: Vec<fuzz_trends::FuzzHistory>,
    pub mutation_clusters: Vec<MutationClusterSignal>,
    pub completed_runs: Vec<holds::CompletedRun>,
    pub build_scans: Vec<derivations::BuildScan>,
    pub cargo_scans: Vec<CargoJobScan>,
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

type Ratings = [database::types::insights::OptionEffort; 3];

fn make_option(
    title: &str,
    tradeoffs: &str,
    [impact, scope, risk]: Ratings,
    recommended: bool,
) -> database::types::insights::InsightOption {
    database::types::insights::InsightOption::try_new(
        sanitize_single_line(title, database::types::insights::INSIGHT_OPTION_TITLE_BYTES_MAX),
        sanitize_single_line(
            tradeoffs,
            database::types::insights::INSIGHT_OPTION_TRADEOFFS_BYTES_MAX,
        ),
        scope,
        recommended,
    )
    .unwrap_or_else(|_| unreachable!("sanitized option satisfies InsightOption bounds"))
    .rated(database::types::insights::OptionRatings { impact, scope, risk })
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

fn suggest_fuzzing(inputs: &SuggestionInputs, out: &mut Vec<SuggestedInsight>) {
    fuzzing::suggest_no_work(inputs, out);
    fuzz_trends::suggest(inputs, out);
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
        let named = crate::insights::wording::name(&crash.target_name);
        let times = crate::insights::wording::plural(crash.occurrence_count, "run", "runs");
        let mut details = vec![format!("signature: {}", crash.signature)];
        details.push(format!("kind: {}", crash.kind));
        if let Some(err) = crash.error_summary.as_deref() {
            details.push(sanitize_single_line(err, 220));
        }
        let query =
            format!("fuzz_target=\"{}\" signature=\"{}\"", crash.target_name, crash.signature);
        let evidence = make_evidence(
            &format!("{times} of fuzz target {named} ended in the same crash."),
            Some("fuzz_unacknowledged_crashes"),
            Some(&query),
            Some(&link),
            Some("Inspect crash report"),
            crash.occurrence_count.max(1),
            details,
        );
        let options = make_options(vec![
            make_option(
                &format!("Fix the crash in {named} and keep its input as a test"),
                "Run the saved input against the target, find the first wrong assumption, and fix \
                 it there. The input then stays as a regression test, so the crash can't come \
                 back unseen.",
                [HIGH, MEDIUM, LOW],
                true,
            ),
            make_option(
                &format!("Reject the bad input before {named} uses it"),
                "Check the input at the edge and return an error instead of crashing. It is \
                 quicker, but it can hide a deeper mistake in the same code.",
                [MEDIUM, LOW, MEDIUM],
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&crate::insights::wording::fuzz_crash_title(
                &inputs.project_slug,
                &crash.target_name,
                &crash.kind,
            )),
            summary: make_summary(&format!(
                "Fuzzing found an input that breaks {named}. {times} ended in this crash, and \
                 nobody has marked it as known."
            )),
            action: make_action(&format!(
                "Reproduce the crash of fuzz target {}, fix it, and commit a regression test.",
                crash.target_name
            )),
            evidence,
            options,
            expected_impact: make_impact(&format!(
                "Fuzzing gets past this crash and tests the code of {named} behind it"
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
                let named = crate::insights::wording::name(&target_stats.target_name);
                let query = format!("fuzz_target=\"{}\"", target_stats.target_name);
                let link = format!("/projects/{}/fuzzing", inputs.project_slug);
                let evidence = make_evidence(
                    &format!(
                        "{} of the {} latest runs of fuzz target {named} crashed.",
                        target_stats.crashed_runs, target_stats.total_runs
                    ),
                    Some("fuzz_crash_rate"),
                    Some(&query),
                    Some(&link),
                    Some("View fuzzing targets"),
                    target_stats.total_runs,
                    Vec::new(),
                );
                let options = make_options(vec![
                    make_option(
                        &format!("Add the newest crash of {named} as a test and fix it"),
                        &format!(
                            "Most runs of {named} end at a crash. Once it is fixed, they go past \
                             that point and reach code that they never tested."
                        ),
                        [HIGH, MEDIUM, LOW],
                        true,
                    ),
                    make_option(
                        &format!("Split {named} into smaller fuzz targets"),
                        "Give the part that crashes a target of its own. The rest of the code \
                         then gets its full time, but there is one more target to maintain.",
                        [MEDIUM, HIGH, LOW],
                        false,
                    ),
                ]);
                out.push(SuggestedInsight {
                    signal_kind: kind,
                    fingerprint: fp,
                    target,
                    title: make_title(&crate::insights::wording::crash_rate_title(
                        &inputs.project_slug,
                        &target_stats.target_name,
                        target_stats.crashed_runs,
                        target_stats.total_runs,
                    )),
                    summary: make_summary(&format!(
                        "{} of the runs of {named} crash, and a run that crashes stops early.",
                        crate::insights::wording::percent(crash_rate)
                    )),
                    action: make_action(&format!(
                        "Fix the crashes that fuzz target {} keeps hitting, so that its runs \
                         reach new code.",
                        target_stats.target_name
                    )),
                    evidence,
                    options,
                    expected_impact: make_impact(&format!(
                        "The runs of {named} use their whole time to look for new problems"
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
        let place =
            crate::insights::wording::code_place(&cluster.file, cluster.function_name.as_deref());
        let changes =
            crate::insights::wording::plural(cluster.surviving_count, "change", "changes");
        let mut details = vec![format!("package: {}", cluster.package)];
        details.push(match cluster.function_name.as_deref().map(str::trim) {
            Some(function) if !function.is_empty() => format!("code: {}::{function}", cluster.file),
            _ => format!("code: {}", cluster.file),
        });
        details.push(format!(
            "priority: {} (score {})",
            cluster.priority_tier.as_str(),
            cluster.priority_score
        ));
        let kinds: Vec<_> = cluster
            .mutant_kinds
            .iter()
            .take(4)
            .map(|entry| format!("{} ({})", entry.kind, entry.count))
            .collect();
        if !kinds.is_empty() {
            details.push(format!("kinds: {}", kinds.join(", ")));
        }
        if let Some(exclude_re) = cluster.exclude_re.as_deref().filter(|value| !value.is_empty()) {
            details.push(format!("exclude_re: {exclude_re}"));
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
            &format!("garimpo made {changes} in {place}, and every test still passed."),
            Some("mutation_cluster_survivors"),
            Some(&query),
            Some(&link),
            Some("Inspect surviving mutant cluster"),
            cluster.surviving_count,
            details,
        );
        let them = if cluster.surviving_count == 1 { "it" } else { "each of them" };
        let options = make_options(vec![
            make_option(
                &format!("Add a test that checks what {place} does"),
                &format!(
                    "Write a test that fails for {them}. The evidence lists what garimpo changed. \
                     Only tests change, so nothing can break in production."
                ),
                [MEDIUM, MEDIUM, LOW],
                true,
            ),
            make_option(
                &format!("Remove the code of {place} that nothing needs"),
                "If no caller depends on the changed lines, delete them. Look at the callers \
                 first, because a rare case may still need them.",
                [LOW, MEDIUM, MEDIUM],
                false,
            ),
            make_option(
                &format!("Exclude the changes of {place} that don't matter"),
                match cluster.tool {
                    project_config::MutationTool::CargoMutants => {
                        "Some changes don't alter what the code does, so no test can notice them. \
                         List those in .cargo/mutants.toml. An entry that is too wide hides real \
                         gaps."
                    },
                    project_config::MutationTool::Stryker => {
                        "Some changes don't alter what the code does, so no test can notice them. \
                         Disable those in your Stryker config or with a Stryker disable comment. \
                         An entry that is too wide hides real gaps."
                    },
                },
                [LOW, LOW, MEDIUM],
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&crate::insights::wording::mutants_title(
                &inputs.project_slug,
                &place,
                cluster.surviving_count,
            )),
            summary: make_summary(&format!(
                "garimpo changed the code of {place} in {}, and every test still passed. A real \
                 mistake in the same lines would pass too.",
                crate::insights::wording::plural(cluster.surviving_count, "way", "ways")
            )),
            action: make_action(&format!(
                "Add tests that fail for the changes that garimpo made in {place} (package {}).",
                cluster.package
            )),
            evidence,
            options,
            expected_impact: make_impact(&format!("The tests of {place} catch real mistakes")),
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
    make_impact(&crate::insights::wording::lost_a_week(rank.get()))
}

fn duration_trend(daily: &[crate::performance::DailyDurationPoint]) -> Option<String> {
    let mut days = daily.iter().filter_map(|day| Some((day.date, day.p95_seconds?)));
    let (start, first) = days.next()?;
    let (end, last) = days.next_back()?;
    Some(format!(
        "The slowest runs of a day went from {} on {start} to {} on {end}.",
        crate::insights::wording::duration(first),
        crate::insights::wording::duration(last)
    ))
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
    let ran = series.sample_count - series.cached_count;
    let typical = crate::insights::wording::duration(typical_seconds);
    let runs = crate::insights::wording::plural(ran, "run", "runs");
    let measured = format!("It takes {typical} in a typical run, measured over {runs}.");
    if series.cached_count == 0 {
        return measured;
    }
    let share = f64::from(series.cached_count) / f64::from(series.sample_count);
    format!(
        "{measured} Another {} ({}) had nothing to build.",
        crate::insights::wording::plural(series.cached_count, "run", "runs"),
        crate::insights::wording::percent(share)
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
    let needed: Vec<_> = shared.needed_by.iter().map(String::as_str).collect();
    let build = crate::insights::wording::name(name);
    let median_build = crate::insights::wording::duration(saving.median_build);
    let evidence = make_evidence(
        &format!(
            "Building {build} took {median_build} in a typical run from {}, most of the time of \
             the checks that wait for it.",
            inputs.period_since(since)
        ),
        Some("shared_derivation_build"),
        Some(&format!("project=\"{}\" derivation=\"{name}\"", inputs.project_slug)),
        Some(&format!("/runs/{}", *saving.latest_run)),
        Some(&format!("Inspect run #{}", *saving.latest_run)),
        hold.runs,
        std::iter::once(format!(
            "garimpo read the logs of {} runs and projects them to all {} runs that built \
             something. Each counts at most the time of this build.",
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
        title: make_title(&crate::insights::wording::shared_build_title(
            &inputs.project_slug,
            name,
            &needed,
        )),
        summary: make_summary(&format!(
            "{jobs} need {build}, and one builds it while the others wait. {} The slowest of \
             them takes {} in a typical run.",
            hold.describe("They"),
            crate::insights::wording::duration(typical)
        )),
        action: make_action(&format!(
            "{jobs} need the same build, {name}. Checks that share a Nix store wait while one of \
             them builds it."
        )),
        evidence,
        options: make_options(vec![
            make_option(
                &format!("Speed up the build of {build}"),
                &format!(
                    "{jobs} wait for it, so a faster build shortens all of them. Compare its \
                     phases in the linked run, and start with the longest one."
                ),
                [HIGH, MEDIUM, LOW],
                true,
            ),
            make_option(
                &format!("Merge the checks that need {build} into one"),
                "One check then builds it once, and the slots of the waiting ones are free for \
                 other work. The run itself doesn't get shorter.",
                [LOW, MEDIUM, MEDIUM],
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
            "The logs that garimpo read don't show which step takes the time.",
            String::as_str,
        );
        let trend = duration_trend(
            inputs.daily_durations.get(&slowest.check_name).map_or(&[][..], Vec::as_slice),
        );
        let durations = describe_durations(slowest, typical);
        let named = crate::insights::wording::name(&slowest.check_name);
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
                "Check {named} from {}: {durations} 1 run in 20 takes {} or more.",
                inputs.period_since(since),
                crate::insights::wording::duration(p95)
            ),
            Some("job_duration_p95"),
            Some(&query),
            Some(&link),
            Some("View check duration trend"),
            slowest.sample_count,
            check
                .describe_shift()
                .into_iter()
                .chain([cause.to_owned(), findings.describe(&slowest.check_name)])
                .chain(trend)
                .chain([hold.describe_estimate(inputs.recent_days)])
                .collect(),
        );
        let first = if step.is_some() {
            make_option(
                &format!("Shorten the longest step of check {named}"),
                &format!(
                    "{cause} Cache what it builds again, or move it to a check that runs beside \
                     this one."
                ),
                [HIGH, MEDIUM, LOW],
                true,
            )
        } else {
            make_option(
                &format!("Shorten the step of check {named} that varies most"),
                &format!(
                    "{cause} Open the logs of a typical run and of a slow one side by side to find \
                     that step."
                ),
                [MEDIUM, LOW, LOW],
                true,
            )
        };
        let options = make_options(vec![
            first,
            make_option(
                &format!("Split check {named} into two that run at the same time"),
                "The run then waits only for the longer half. It needs one more free worker slot, \
                 and both halves build what they share.",
                [MEDIUM, MEDIUM, LOW],
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&crate::insights::wording::slow_check_title(
                &inputs.project_slug,
                &slowest.check_name,
                typical,
                CHECK_BUDGET_SECONDS,
            )),
            summary: make_summary(&format!(
                "Check {named} takes {} in a typical run, and garimpo expects at most {}. {}",
                crate::insights::wording::duration(typical),
                crate::insights::wording::duration(CHECK_BUDGET_SECONDS),
                hold.describe("It")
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
        let named = crate::insights::wording::name(&flaky.check_name);
        let query = format!("project=\"{}\" check=\"{}\"", inputs.project_slug, flaky.check_name);
        let link =
            format!("/performance?project={}&check={}", inputs.project_slug, flaky.check_name);
        let evidence = make_evidence(
            &format!(
                "Check {named} failed and then passed on {} of {} commits ({}) from {period}.",
                flaky.flaky_commits,
                flaky.evaluated_commits,
                crate::insights::wording::percent(flaky.flaky_rate)
            ),
            Some("flaky_rate"),
            Some(&query),
            Some(&link),
            Some("View flaky check history"),
            flaky.evaluated_commits,
            vec![format!(
                "The estimate counts one more run of {} for each of these commits, over {} days.",
                crate::insights::wording::duration(duration),
                inputs.recent_days.days()
            )],
        );
        let options = make_options(vec![
            make_option(
                &format!("Make the tests of check {named} wait for events and share nothing"),
                "Most tests that fail at random wait for a fixed time, or share a port, a file or \
                 a row with another one. The two logs of a commit where it failed and then passed \
                 show which.",
                [HIGH, MEDIUM, LOW],
                true,
            ),
            make_option(
                &format!("Run check {named} on another worker"),
                "If it stops failing there, the machine is the cause and not the code. Fewer \
                 workers can take it in the meantime.",
                [MEDIUM, LOW, LOW],
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&crate::insights::wording::flaky_check_title(
                &inputs.project_slug,
                &flaky.check_name,
            )),
            summary: make_summary(&format!(
                "Check {named} failed and then passed on the same code, on {} of {} commits.",
                flaky.flaky_commits, flaky.evaluated_commits
            )),
            action: make_action(
                "Compare a failed attempt with one that passed on the same commit, and fix what \
                 differs.",
            ),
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
        let (span, service) = (
            crate::insights::wording::name(&anomaly.span_name),
            crate::insights::wording::name(&anomaly.service),
        );
        let slowest = crate::insights::wording::duration(p95_secs);
        let failed = crate::insights::wording::percent(error_rate);
        let evidence = make_evidence(
            &format!(
                "1 call in 20 of {span} in {service} takes {slowest} or more, and {failed} of the \
                 calls fail. garimpo looked at {}.",
                crate::insights::wording::plural(anomaly.sample_count, "trace", "traces")
            ),
            Some("tempo_span_p95_ms"),
            anomaly.query.as_deref(),
            anomaly.link.as_deref(),
            Some("Open trace query"),
            anomaly.sample_count.max(1),
            vec![
                format!("service: {}", anomaly.service),
                format!("span: {}", anomaly.span_name),
                format!("p95: {p95_ms:.0}ms, error rate: {:.1}%", error_rate * 100.0),
            ],
        );
        let first = if error_rate >= crate::insights::wording::FAILING_FROM {
            make_option(
                &format!("Correct the call that fails in {span} of {service}"),
                "It is the last call of a failed trace, and its error says what it needs. Trying \
                 again only hides it.",
                [HIGH, MEDIUM, LOW],
                true,
            )
        } else {
            make_option(
                &format!("Speed up {span} in {service}"),
                "Open the slowest trace and find the call that takes the time. Fix that query or \
                 call first, because the rest waits for it.",
                [HIGH, MEDIUM, LOW],
                true,
            )
        };
        let options = make_options(vec![
            first,
            make_option(
                &format!("Reuse the last answer of {span} for a few seconds"),
                "Repeated reads then get an answer at once. People can see data that is a few \
                 seconds old.",
                [MEDIUM, MEDIUM, MEDIUM],
                false,
            ),
            make_option(
                &format!("Set a time limit for {span}"),
                "A slow call then fails fast instead of holding up everything behind it. Its \
                 callers need a sensible answer for that case.",
                [MEDIUM, LOW, MEDIUM],
                false,
            ),
        ]);
        out.push(SuggestedInsight {
            signal_kind: kind,
            fingerprint: fp,
            target,
            title: make_title(&crate::insights::wording::slow_span_title(
                &anomaly.service,
                &anomaly.span_name,
                p95_ms,
                error_rate,
            )),
            summary: make_summary(&format!(
                "Some calls of {span} in {service} take {slowest} or more, and {failed} of them \
                 fail."
            )),
            action: make_action(&format!(
                "Find what makes {} in {} slow, and fix or bound it.",
                anomaly.span_name, anomaly.service
            )),
            evidence,
            options,
            expected_impact: make_impact(&format!(
                "Requests that call {span} get an answer sooner"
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

#[cfg(test)]
#[must_use]
pub(crate) fn synthesize_suggestions(inputs: &SuggestionInputs) -> Vec<SuggestedInsight> {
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
pub struct CargoScan {
    pub restored: Vec<CargoCommandRun>,
    pub slowest: Option<(String, f64)>,
    pub builds: derivations::BuildLog,
}

pub struct CargoLogScanner {
    remaining_bytes: usize,
    completed_commands: usize,
    tails: std::collections::BTreeMap<database::types::JobLogStream, String>,
    builds: std::collections::BTreeMap<String, CargoBuildState>,
    scan: CargoScan,
    ended_at: Option<time::OffsetDateTime>,
}

impl Default for CargoLogScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl CargoLogScanner {
    #[must_use]
    pub fn new() -> Self {
        Self {
            remaining_bytes: CARGO_LOG_SCAN_BYTES_MAX,
            completed_commands: 0,
            tails: std::collections::BTreeMap::new(),
            builds: std::collections::BTreeMap::new(),
            scan: CargoScan::default(),
            ended_at: None,
        }
    }

    #[must_use]
    pub const fn is_full(&self) -> bool {
        self.remaining_bytes == 0 || self.completed_commands >= CARGO_LOG_COMMANDS_MAX
    }

    pub fn append_text(&mut self, stream: database::types::JobLogStream, raw: &str) {
        self.append(stream, raw, time::OffsetDateTime::UNIX_EPOCH);
    }

    fn append(
        &mut self,
        stream: database::types::JobLogStream,
        raw: &str,
        at: time::OffsetDateTime,
    ) {
        if self.is_full() {
            return;
        }
        self.ended_at = Some(at);
        let slice_len = raw.len().min(self.remaining_bytes);
        let cut = raw.floor_char_boundary(slice_len);
        self.remaining_bytes -= slice_len;
        let mut buffer = self.tails.remove(&stream).unwrap_or_default();
        buffer.push_str(&raw[..cut]);

        let mut start = 0;
        while start < buffer.len() && self.completed_commands < CARGO_LOG_COMMANDS_MAX {
            let Some(rel_end) = buffer[start..].find('\n') else {
                break;
            };
            let end = start + rel_end;
            process_cargo_log_line(
                stream,
                &buffer[start..end],
                at,
                &mut self.builds,
                &mut self.completed_commands,
                &mut self.scan,
            );
            start = end + 1;
        }
        let remainder = &buffer[start..];
        if !remainder.is_empty() {
            let keep = remainder.ceil_char_boundary(CARGO_LOG_LINE_BYTES_MAX + 1);
            assert!(keep <= CARGO_LOG_LINE_BYTES_MAX + 4);
            assert_eq!(keep > CARGO_LOG_LINE_BYTES_MAX, remainder.len() > CARGO_LOG_LINE_BYTES_MAX);
            self.tails.insert(stream, remainder[..keep].to_owned());
        }
    }

    #[must_use]
    pub fn finish(mut self) -> CargoScan {
        for (stream, tail) in self.tails {
            if let Some(ended_at) = self.ended_at
                && !tail.is_empty()
            {
                process_cargo_log_line(
                    stream,
                    &tail,
                    ended_at,
                    &mut self.builds,
                    &mut self.completed_commands,
                    &mut self.scan,
                );
            }
        }
        assert!(self.builds.len() <= CARGO_LOG_BUILDS_MAX);
        assert!(self.scan.restored.len() <= CARGO_LOG_COMMANDS_MAX);
        self.scan
    }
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
    let mut scanner = CargoLogScanner::new();
    for chunk in chunks {
        if scanner.is_full() {
            break;
        }
        let raw = String::from_utf8_lossy(chunk.data.as_bytes());
        scanner.append(chunk.stream, &raw, chunk.created_at);
    }
    scanner.finish()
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
        outcome_history,
    })
}

fn build_project_inputs(
    project: &database::queries::ci_projects::Project,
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
                    "The longest step that garimpo timed is {}, with {} in run #{}.",
                    step,
                    crate::insights::wording::duration(seconds),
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
        fuzz_targets.push(FuzzTargetRunStats {
            target_name: target.name.clone().into_string(),
            enabled: target.enabled,
            total_runs,
            crashed_runs: fuzzing::crashed_runs(&results),
            no_work_runs: fuzzing::no_work_runs(&results),
            latest_no_work: fuzzing::latest_no_work(&results),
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
        .map(|cluster| {
            let tool = cluster
                .mutants
                .first()
                .and_then(|item| aggregated_mutants.mutant_tools.get(&item.mutant.key()).copied())
                .unwrap_or(project_config::MutationTool::CargoMutants);
            let exclude_re = match tool {
                project_config::MutationTool::CargoMutants => {
                    cluster.exclusion.map(|exclusion| exclusion.exclude_re)
                },
                project_config::MutationTool::Stryker => None,
            };
            MutationClusterSignal {
                tool,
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
                exclude_re,
                run_id: aggregated_mutants.latest_run_id,
            }
        })
        .collect();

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
        fuzz_histories: fuzz_trends::histories(&data.targets, &data.fuzz_jobs),
        mutation_clusters,
        completed_runs: data.completed_runs,
        build_scans,
        cargo_scans,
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
        database::queries::insights::recheck_open_suggestions(
            connection,
            scope,
            inputs.window_end,
            &|card| recheck::judge_open(inputs, findings, confirmed, card),
        )
        .await?;
        database::queries::insights::recheck_filed_suggestions(
            connection,
            scope,
            inputs.window_end,
            &|card| recheck::judge_check(inputs, findings, confirmed, card),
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
        let end = connection.now().get();
        let data = fetch_project_sweep_data(connection, &project, window_days, recent, end).await?;
        Ok(Some((project, data)))
    }))
    .await?;
    let Some((project, data)) = fetched else {
        return Ok(SweepProjectOutcome::ProjectNotFound);
    };
    let inputs = build_project_inputs(&project, data, None);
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
    let swept = Box::pin(sweep_each_project(pool, window_days)).await;
    match &swept {
        Ok(_) => crate::checks::worked(pool, crate::checks::Success::Insights).await,
        Err(error) => {
            let source = database::types::inbox::CheckSource::Insights;
            crate::checks::failed(pool, source, &error.to_string()).await;
        },
    }
    swept
}

async fn sweep_each_project(
    pool: &database::Pool,
    window_days: crate::insights::BaselineDays,
) -> Result<SweepSummary, database::Error> {
    let (enabled, end) = Box::pin(pool.read(async move |connection| {
        let enabled = database::queries::ci_projects::list_insight_projects(connection).await?;
        Ok((enabled, connection.now().get()))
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
        let inputs = build_project_inputs(&project, data, Some(&mut fleet));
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
mod reading_tests;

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
            fuzz_histories: Vec::new(),
            mutation_clusters: Vec::new(),
            completed_runs,
            build_scans,
            cargo_scans: Vec::new(),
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
        assert!(summary.contains("It finished last in 20 of 20 runs"), "{summary}");
        assert!(summary.contains("kept a typical one open 40 s longer"), "{summary}");
        let details = cards[0].evidence.details();
        assert!(
            details
                .iter()
                .any(|line| line.contains("don't show whether another check needs the build"))
        );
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
        let title = cards[0].title.as_str();
        assert_eq!(title, "Check image of garimpo takes 2 times its time budget");
        assert!((cards[0].rank_score.get() - 4.0 * 540.0 / 60.0).abs() < 1e-9);
        let summary = cards[0].summary.as_str();
        assert!(summary.contains("It finished last in 4 of 20 runs"), "{summary}");
        assert!(summary.contains("takes 10 min in a typical run"), "{summary}");
        let measured = cards[0].evidence.summary();
        assert!(measured.contains("10 min in a typical run, measured over 4 runs."), "{measured}");
        assert!(measured.contains("Another 16 runs (80%) had nothing to build."), "{measured}");
    }

    #[test]
    fn synthesizes_ranked_deduplicated_suggestions_across_its_signals() {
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
            }],
            fuzz_histories: Vec::new(),
            mutation_clusters: vec![super::MutationClusterSignal {
                tool: project_config::MutationTool::CargoMutants,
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
                exclude_re: Some(r"database/src/queries/insights\.rs:.*check_bounds".to_owned()),
                run_id: None,
            }],
            completed_runs: (1..=12)
                .map(|id| completed_run(id, &[("nix-flake-check", 0, 420, false)]))
                .collect(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
            trace_anomalies: vec![super::TraceAnomalySignal {
                fingerprint: "traces:anomaly:get-run".to_owned(),
                service: "garimpo".to_owned(),
                span_name: "ControlService/GetRun".to_owned(),
                p95_ms: 1450.0,
                error_rate: 0.02,
                sample_count: 5,
                query: None,
                link: None,
            }],
            outcome_history: std::collections::BTreeMap::new(),
        };

        let suggestions = super::synthesize_suggestions(&inputs);
        let kinds: std::collections::BTreeSet<_> =
            suggestions.iter().map(|s| s.signal_kind).collect();
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Fuzz));
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Mutation));
        assert!(kinds.contains(&database::types::insights::InsightSignalKind::Metrics));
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
            fuzz_histories: Vec::new(),
            mutation_clusters: Vec::new(),
            completed_runs: (0_i64..)
                .take(super::SUGGESTIONS_PER_PROJECT_MAX + 1)
                .map(|i| completed_run(i + 1, &[(&format!("check-{i}"), 0, 900, false)]))
                .collect(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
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
    fn cargo_log_limits_count_bytes_even_across_a_split_utf8_character() {
        let stream = database::types::JobLogStream::Stderr;
        let mut scanner = super::CargoLogScanner::new();
        let command = format!("{:width$}🦀", "cargo test", width = super::CARGO_LOG_LINE_BYTES_MAX);
        scanner.append_text(stream, &command);
        scanner.append_text(stream, "\nFinished `test` profile [debug] target(s) in 1s\n");
        assert_eq!(scanner.finish().slowest, None);

        let mut scanner = super::CargoLogScanner::new();
        scanner.append_text(stream, &"a".repeat(super::CARGO_LOG_SCAN_BYTES_MAX - 1));
        assert!(!scanner.is_full());
        scanner.append_text(stream, "é");
        assert!(scanner.is_full());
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
            fuzz_histories: Vec::new(),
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
        assert_eq!(suggestions.len(), 2, "the crash and the cache miss: {suggestions:?}");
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
            fuzz_histories: Vec::new(),
            mutation_clusters: vec![
                super::MutationClusterSignal {
                    tool: project_config::MutationTool::CargoMutants,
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
                    exclude_re: Some(r"misc/src/helper\.rs:.*parse_csv".to_owned()),
                    run_id: None,
                },
                super::MutationClusterSignal {
                    tool: project_config::MutationTool::CargoMutants,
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
                    exclude_re: Some(r"seal/src/lib\.rs:.*open".to_owned()),
                    run_id: None,
                },
            ],
            completed_runs: Vec::new(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };

        let suggestions = super::synthesize_suggestions(&inputs);
        assert_eq!(suggestions.len(), 2);
        assert!(
            suggestions[0].title.as_str().ends_with("miss 4 changes in open of seal/src/lib.rs")
        );
        assert!(
            suggestions[1].title.as_str().ends_with("miss 4 changes in parse_csv of helper.rs")
        );
        assert_eq!(
            suggestions[0].target.metric(),
            database::types::insights::InsightMetric::MutationClusterSurvivors
        );
        assert!((suggestions[0].baseline_value.get() - 4.0).abs() < 1e-6);
        let opts = suggestions[0].options.as_slice();
        assert_eq!(opts.len(), 3);
        assert!(opts[0].recommended());
        assert!(opts[0].title().starts_with("Add a test that checks what open"));
        assert!(opts[1].title().starts_with("Remove the code of open"));
        assert!(opts[2].tradeoffs().contains(".cargo/mutants.toml"));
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
                if reason.starts_with("The check passed on 16 commits since it last failed")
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
            fuzz_histories: Vec::new(),
            mutation_clusters: Vec::new(),
            completed_runs: Vec::new(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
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

    #[test]
    fn stryker_mutation_cluster_insight_omits_cargo_mutants_guidance() {
        let inputs = super::SuggestionInputs {
            project_slug: "acme".to_owned(),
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
            fuzz_histories: Vec::new(),
            mutation_clusters: vec![super::MutationClusterSignal {
                tool: project_config::MutationTool::Stryker,
                package: "frontend".to_owned(),
                file: "frontend/src/lib/mutants.ts".to_owned(),
                function_name: None,
                surviving_count: 5,
                total_mutants: 20,
                priority_tier: crate::mutants::PriorityTier::Core,
                priority_score: 25,
                mutant_kinds: vec![crate::mutants::MutantKindCount {
                    kind: "ArithmeticOperator".to_owned(),
                    count: 5,
                }],
                sample_survivors: vec!["12:4 ArithmeticOperator: replace with -".to_owned()],
                sample_diffs: Vec::new(),
                exclude_re: None,
                run_id: None,
            }],
            completed_runs: Vec::new(),
            build_scans: Vec::new(),
            cargo_scans: Vec::new(),
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        };
        let suggestions = super::synthesize_suggestions(&inputs);
        let mutation = suggestions
            .iter()
            .find(|item| item.signal_kind == database::types::insights::InsightSignalKind::Mutation)
            .expect("mutation insight suggested");
        let options_text = format!("{:?}", mutation.options);
        assert!(!options_text.contains(".cargo/mutants.toml"), "{options_text}");
        assert!(options_text.contains("Stryker"), "{options_text}");
        assert!(
            !mutation.evidence.details().iter().any(|line| line.starts_with("exclude_re:")),
            "{:?}",
            mutation.evidence.details()
        );
    }
}
