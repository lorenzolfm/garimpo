const RUNS_PER_TARGET_MAX: usize = 10;
const CRASH_RATE_PREFIX: &str = "fuzz:crash-rate";
const NO_WORK: &str = "fuzz:no-work";
const NO_WORK_MIN_RUNS: u32 = 3;
const NAMED_MAX: usize = 3;
const CRASHES_UNCONFIRMED: &str = "Recent runs of this fuzz target no longer confirm the crash \
                                   rate. A run that timed out without a crash does not count.";
const WORK_RESUMED: &str = "Recent fuzz runs no longer confirm that a target does no work.";
const FINISHED: [database::types::JobState; 4] = [
    database::types::JobState::Succeeded,
    database::types::JobState::Crashed,
    database::types::JobState::TimedOut,
    database::types::JobState::Failed,
];
const _: () = assert!(RUNS_PER_TARGET_MAX >= 3);
const _: () = assert!(NAMED_MAX > 0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoWorkRuns {
    pub timed_out: u32,
    pub failed: u32,
}

impl NoWorkRuns {
    const fn total(self) -> u32 {
        self.timed_out.saturating_add(self.failed)
    }

    fn describe(self) -> String {
        match (self.timed_out, self.failed) {
            (timed_out, 0) => format!("{timed_out} timed out"),
            (0, failed) => format!("{failed} failed"),
            (timed_out, failed) => format!("{timed_out} timed out, {failed} failed"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RunResult {
    Crashed,
    TimedOutWithoutWork,
    FailedWithoutWork,
    Other,
}

impl RunResult {
    fn of(state: database::types::JobState, metrics: &crate::fuzz::FuzzMetrics) -> Self {
        assert!(FINISHED.contains(&state));
        if state == database::types::JobState::Crashed || metrics.crashes_found > 0 {
            return Self::Crashed;
        }
        if metrics.executions.unwrap_or(0) > 0 {
            return Self::Other;
        }
        if state == database::types::JobState::TimedOut {
            return Self::TimedOutWithoutWork;
        }
        if state == database::types::JobState::Failed {
            return Self::FailedWithoutWork;
        }
        Self::Other
    }

    const fn did_no_work(self) -> bool {
        matches!(self, Self::TimedOutWithoutWork | Self::FailedWithoutWork)
    }
}

pub(super) fn count(runs: usize) -> u32 {
    u32::try_from(runs).unwrap_or(u32::MAX)
}

pub(super) fn crashed_runs(results: &[RunResult]) -> u32 {
    count(results.iter().filter(|result| **result == RunResult::Crashed).count())
}

pub(super) fn no_work_runs(results: &[RunResult]) -> u32 {
    count(results.iter().filter(|result| result.did_no_work()).count())
}

pub(super) fn latest_no_work(results: &[RunResult]) -> NoWorkRuns {
    let mut runs = NoWorkRuns::default();
    for result in results {
        match result {
            RunResult::TimedOutWithoutWork => runs.timed_out += 1,
            RunResult::FailedWithoutWork => runs.failed += 1,
            RunResult::Crashed | RunResult::Other => break,
        }
    }
    runs
}

fn target_of(name: &str) -> &str {
    name.strip_prefix("fuzz:").unwrap_or(name)
}

fn belongs_to(
    job: &database::queries::runs::JobRow,
    target_id: Option<database::types::TargetId>,
    target_name: &str,
) -> bool {
    target_of(job.name.as_str()) == target_name
        || (target_id.is_some() && job.target_id == target_id)
}

pub(super) fn finished<'jobs>(
    jobs: &'jobs [database::queries::runs::JobRow],
    target: &database::queries::projects::TargetRow,
) -> impl Iterator<Item = &'jobs database::queries::runs::JobRow> {
    jobs.iter().filter(|job| {
        FINISHED.contains(&job.state) && belongs_to(job, Some(target.id), target.name.as_str())
    })
}

pub(super) fn finished_runs<'jobs>(
    jobs: &'jobs [database::queries::runs::JobRow],
    target: &database::queries::projects::TargetRow,
) -> Vec<&'jobs database::queries::runs::JobRow> {
    finished(jobs, target).take(RUNS_PER_TARGET_MAX).collect()
}

pub(super) fn subject(targets: &[&str]) -> String {
    if let [only] = targets {
        return format!("Fuzz target {}", crate::insights::wording::name(only));
    }
    let mut names: Vec<_> = targets
        .iter()
        .take(NAMED_MAX)
        .map(|target| crate::insights::wording::name(target))
        .collect();
    if targets.len() > names.len() {
        names.push(format!("{} more", targets.len() - names.len()));
    }
    format!("{} fuzz targets ({})", targets.len(), names.join(", "))
}

pub(super) fn them(targets: &[&str]) -> String {
    match targets {
        [only] => crate::insights::wording::name(only),
        _ => format!("these {} fuzz targets", targets.len()),
    }
}

pub(super) async fn load_artifacts(
    connection: &mut database::ReadConnection<'_>,
    jobs: &[&database::queries::runs::JobRow],
) -> Result<Vec<database::queries::runs::JobArtifactRow>, database::Error> {
    let ids: Vec<_> = jobs
        .iter()
        .map(|job| job.id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    database::queries::fuzz::list_artifacts_for_jobs(connection, &ids).await
}

pub(super) fn results_from_artifacts(
    jobs: &[&database::queries::runs::JobRow],
    artifacts: &[database::queries::runs::JobArtifactRow],
) -> std::collections::BTreeMap<database::types::JobId, RunResult> {
    let mut by_job = std::collections::BTreeMap::<_, Vec<_>>::new();
    for artifact in artifacts {
        by_job.entry(artifact.job_id).or_default().push(artifact);
    }
    jobs.iter()
        .map(|job| {
            let artifacts = by_job.get(&job.id).map_or(&[][..], Vec::as_slice);
            let metrics = crate::fuzz::extract_fuzz_metrics(job, artifacts);
            (job.id, RunResult::of(job.state, &metrics))
        })
        .collect()
}

pub(super) async fn load_results(
    connection: &mut database::ReadConnection<'_>,
    jobs: &[&database::queries::runs::JobRow],
) -> Result<std::collections::BTreeMap<database::types::JobId, RunResult>, database::Error> {
    let artifacts = load_artifacts(connection, jobs).await?;
    Ok(results_from_artifacts(jobs, &artifacts))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FuzzCard {
    CrashRate,
    NoWork,
}

impl FuzzCard {
    pub(crate) fn of(fingerprint: &database::types::insights::InsightFingerprint) -> Option<Self> {
        if fingerprint.as_str() == NO_WORK {
            return Some(Self::NoWork);
        }
        fingerprint
            .as_str()
            .strip_prefix(CRASH_RATE_PREFIX)
            .is_some_and(|rest| rest.starts_with(':'))
            .then_some(Self::CrashRate)
    }

    const fn counts(self, result: RunResult) -> bool {
        match self {
            Self::CrashRate => matches!(result, RunResult::Crashed),
            Self::NoWork => result.did_no_work(),
        }
    }
}

pub(super) fn crash_rate_fingerprint(
    target: &str,
) -> database::types::insights::InsightFingerprint {
    crate::insights::suggest::sanitize_fingerprint(CRASH_RATE_PREFIX, target)
}

pub(crate) async fn measure(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    card: FuzzCard,
    target: &database::types::insights::InsightTarget,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> Result<crate::performance::TargetMeasurement, database::Error> {
    assert!(window_end >= window_start);
    let jobs = database::queries::fuzz::list_fuzz_jobs_for_project(connection, project_id).await?;
    let targets =
        database::queries::projects::list_targets_for_project(connection, project_id).await?;
    let check = match target.scope() {
        database::types::insights::InsightScope::Check(check) => {
            let name = target_of(check.as_str());
            let found = targets.iter().find(|row| {
                row.kind == database::types::JobKind::Fuzz && row.name.as_str() == name
            });
            Some((found.map(|row| row.id), name))
        },
        database::types::insights::InsightScope::Project
        | database::types::insights::InsightScope::Machine(_) => None,
    };
    let in_scope: Vec<_> = jobs
        .iter()
        .filter(|job| {
            FINISHED.contains(&job.state)
                && job.finished_at.is_some_and(|at| at >= window_start && at < window_end)
                && check.is_none_or(|(id, name)| belongs_to(job, id, name))
        })
        .collect();
    let results = load_results(connection, &in_scope).await?;
    if results.is_empty() {
        return Ok(crate::performance::TargetMeasurement::NoSamples);
    }
    let total = count(results.len());
    let counted = count(results.values().filter(|result| card.counts(**result)).count());
    let value = database::types::insights::MetricValue::try_new(
        target.metric(),
        f64::from(counted) / f64::from(total),
    )
    .unwrap_or_else(|_| unreachable!("a share of runs is a valid ratio"));
    Ok(crate::performance::TargetMeasurement::Measured {
        value,
        sample_count: crate::insights::suggest::make_sample_count(total),
    })
}

pub(super) fn judge(
    inputs: &crate::insights::suggest::SuggestionInputs,
    confirmed: &crate::insights::suggest::recheck::Confirmed,
    card: &database::queries::insights::OpenSuggestion,
) -> Option<database::queries::insights::RecheckVerdict> {
    let kind = FuzzCard::of(&card.fingerprint)?;
    if confirmed.contains(&card.fingerprint) {
        return Some(database::queries::insights::RecheckVerdict::Confirmed);
    }
    let (holds_evidence, reason) = match kind {
        FuzzCard::CrashRate => (
            inputs
                .fuzz_targets
                .iter()
                .find(|stats| crash_rate_fingerprint(&stats.target_name) == card.fingerprint)
                .is_some_and(|stats| {
                    stats.crashed_runs == 0
                        || stats.total_runs >= crate::insights::suggest::FUZZ_CRASH_RATE_MIN_RUNS
                }),
            CRASHES_UNCONFIRMED,
        ),
        FuzzCard::NoWork => (
            inputs.fuzz_targets.iter().any(|stats| stats.total_runs >= NO_WORK_MIN_RUNS),
            WORK_RESUMED,
        ),
    };
    Some(if holds_evidence {
        database::queries::insights::RecheckVerdict::Expire(reason.into())
    } else {
        database::queries::insights::RecheckVerdict::Unverified(
            "Too few finished fuzz runs to check this card against.".to_owned(),
        )
    })
}

pub(super) fn suggest_no_work(
    inputs: &crate::insights::suggest::SuggestionInputs,
    out: &mut Vec<crate::insights::suggest::SuggestedInsight>,
) {
    let enabled: Vec<_> = inputs.fuzz_targets.iter().filter(|stats| stats.enabled).collect();
    let idle: Vec<_> =
        enabled.iter().filter(|stats| stats.latest_no_work.total() >= NO_WORK_MIN_RUNS).collect();
    if idle.is_empty() {
        return;
    }
    let kind = database::types::insights::InsightSignalKind::Fuzz;
    let metric = database::types::insights::InsightMetric::FailureRate;
    let runs = idle.iter().fold(NoWorkRuns::default(), |sum, stats| NoWorkRuns {
        timed_out: sum.timed_out.saturating_add(stats.latest_no_work.timed_out),
        failed: sum.failed.saturating_add(stats.latest_no_work.failed),
    });
    let sampled = enabled.iter().fold(0_u32, |sum, stats| sum.saturating_add(stats.total_runs));
    let no_work = enabled.iter().fold(0_u32, |sum, stats| sum.saturating_add(stats.no_work_runs));
    assert!(no_work >= NO_WORK_MIN_RUNS);
    assert!(sampled >= no_work);
    let share = (f64::from(no_work) / f64::from(sampled)).clamp(0.0, 1.0);

    let names: Vec<_> = idle.iter().map(|stats| stats.target_name.as_str()).collect();
    let subject = subject(&names);
    let them = them(&names);
    let ended = runs.describe();
    let finding = format!(
        "{subject} did not try a single input in the latest {} runs: {ended}.",
        runs.total()
    );
    let gain = if idle.len() == 1 {
        "Its runs then test the code again instead of only holding a slot."
    } else {
        "Targets that share one cause recover together."
    };

    let details: Vec<_> = idle
        .iter()
        .map(|stats| {
            let latest = stats.latest_no_work;
            let runs = latest.total();
            format!("{}: latest {runs} runs: {}", stats.target_name, latest.describe())
        })
        .collect();

    let confidence =
        crate::insights::suggest::make_confidence(0.75 + f64::from(runs.total().min(10)) * 0.02);
    out.push(crate::insights::suggest::SuggestedInsight {
        signal_kind: kind,
        fingerprint: database::types::insights::InsightFingerprint::parse(NO_WORK.to_owned())
            .unwrap_or_else(|_| unreachable!("valid fuzz fingerprint")),
        target: database::types::insights::InsightTarget::try_new(
            metric,
            database::types::insights::InsightScope::Project,
        )
        .unwrap_or_else(|_| unreachable!("FailureRate accepts Project scope")),
        title: crate::insights::suggest::make_title(&crate::insights::wording::no_work_title(
            &inputs.project_slug,
            &names,
        )),
        summary: crate::insights::suggest::make_summary(&finding),
        action: crate::insights::suggest::make_action(
            "Read the log of the latest run and find out why it ended before the fuzzer started.",
        ),
        evidence: crate::insights::suggest::make_evidence(
            &finding,
            Some("fuzz_runs_without_executions"),
            None,
            Some(&format!("/projects/{}/fuzzing", inputs.project_slug)),
            Some("View fuzzing targets"),
            runs.total(),
            details,
        ),
        options: crate::insights::suggest::make_options(vec![
            crate::insights::suggest::make_option(
                &format!("Correct the image or the build of {them}"),
                &format!(
                    "The log of the latest run says which of them stops it before the fuzzer \
                     starts. {gain}"
                ),
                [
                    crate::insights::suggest::HIGH,
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                ],
                true,
            ),
            crate::insights::suggest::make_option(
                &format!("Give {them} more time for a run"),
                "It helps only if the setup uses up the time limit. A longer run also holds its \
                 slot for longer.",
                [
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::LOW,
                ],
                false,
            ),
            crate::insights::suggest::make_option(
                &format!("Pause {them} until the cause is fixed"),
                "The slot is then free for other targets. Nothing fuzzes this code in the \
                 meantime.",
                [
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::MEDIUM,
                ],
                false,
            ),
        ]),
        expected_impact: crate::insights::suggest::make_impact(
            "The fuzzing slots test code again instead of ending without a result",
        ),
        confidence,
        rank_score: crate::insights::suggest::make_rank(
            80.0 + share * 20.0,
            confidence,
            kind,
            &inputs.outcome_history,
        ),
        baseline_value: database::types::insights::MetricValue::try_new(metric, share)
            .unwrap_or_else(|_| unreachable!("clamped ratio is valid")),
        baseline_days: inputs.window_days,
        baseline_since: None,
        baseline_sample_count: crate::insights::suggest::make_sample_count(sampled),
    });
}
