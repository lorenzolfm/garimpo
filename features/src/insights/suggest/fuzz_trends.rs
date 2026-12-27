const RUNS_MAX: usize = 30;
const STUCK_RUNS_MIN: usize = 3;
const STUCK_EXECUTIONS_MIN: u64 = 10_000;
const SLOW_RUNS_MIN: usize = 2;
const EARLIER_RUNS_MIN: usize = 3;
const EARLIER_RUNS_MAX: usize = 8;
const KEPT_SPEED_MAX: f64 = 0.7;
const USUAL_SPEED_MIN: f64 = 100.0;
const SINGLE_TARGET_PREFIXES: [&str; 2] = ["fuzz:stagnant-corpus:", "fuzz:exec-rate:"];
pub(super) const SINGLE_TARGET_REPLACED: &str =
    "One card for the whole project now covers its stuck fuzz targets, and one its slower ones.";
const _: () = assert!(STUCK_RUNS_MIN <= RUNS_MAX);
const _: () = assert!(EARLIER_RUNS_MIN <= EARLIER_RUNS_MAX);
const _: () = assert!(SLOW_RUNS_MIN + EARLIER_RUNS_MAX <= RUNS_MAX);
const _: () = assert!(KEPT_SPEED_MAX > 0.0 && KEPT_SPEED_MAX < 1.0);
#[expect(clippy::as_conversions, reason = "a u16 to a usize, which widens, as `From` isn't const")]
const _: () = assert!(
    database::types::insights::INSIGHT_EVIDENCE_DETAILS_MAX
        >= database::queries::projects::TARGETS_PER_PROJECT_MAX as usize
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuzzRun {
    pub run_id: database::types::RunId,
    pub finished_at: Option<time::OffsetDateTime>,
    pub crashed: bool,
    pub executions: u64,
    pub execs_per_sec: Option<u32>,
    pub coverage_edges: Option<u32>,
    pub corpus_files: Option<u32>,
}

impl FuzzRun {
    fn of(job: &database::queries::runs::JobRow) -> Self {
        let number = |key: &str| job.summary_json[key].as_u64();
        let small = |key: &str| number(key).map(|value| u32::try_from(value).unwrap_or(u32::MAX));
        Self {
            run_id: job.run_id,
            finished_at: job.finished_at,
            crashed: job.state == database::types::JobState::Crashed
                || number("crash_count").is_some_and(|crashes| crashes > 0),
            executions: number("executions").unwrap_or(0),
            execs_per_sec: small("execs_per_sec"),
            coverage_edges: small("coverage_edges"),
            corpus_files: small("corpus_files"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzHistory {
    pub target_name: String,
    pub runs: Vec<FuzzRun>,
}

pub(super) fn histories(
    targets: &[database::queries::projects::TargetRow],
    jobs: &[database::queries::runs::JobRow],
) -> Vec<FuzzHistory> {
    targets
        .iter()
        .filter(|target| target.enabled && target.kind == database::types::JobKind::Fuzz)
        .map(|target| FuzzHistory {
            target_name: target.name.clone().into_string(),
            runs: crate::insights::suggest::fuzzing::finished(jobs, target)
                .take(RUNS_MAX)
                .map(FuzzRun::of)
                .collect(),
        })
        .filter(|history| !history.runs.is_empty())
        .collect()
}

struct Stuck<'history> {
    target: &'history str,
    runs: usize,
    edges: u32,
    executions: u64,
    corpus_files: Option<u32>,
}

impl<'history> Stuck<'history> {
    fn of(history: &'history FuzzHistory) -> Option<Self> {
        let measured = history.runs.iter().filter_map(|run| Some((run.coverage_edges?, run)));
        let (edges, latest) = measured.clone().next()?;
        let same: Vec<_> = measured
            .take_while(|(reached, _)| *reached == edges)
            .map(|(_, run)| run)
            .filter(|run| run.executions >= STUCK_EXECUTIONS_MIN)
            .collect();
        (same.len() >= STUCK_RUNS_MIN).then(|| Self {
            target: &history.target_name,
            runs: same.len(),
            edges,
            executions: same.iter().fold(0, |sum, run| sum.saturating_add(run.executions)),
            corpus_files: latest.corpus_files,
        })
    }

    fn describe(&self) -> String {
        let Self { target, runs, edges, executions, .. } = self;
        let corpus = self.corpus_files.map(|files| format!(" and {files} corpus files"));
        format!(
            "{target}: {edges} edges{} for {runs} runs, over {executions} executions",
            corpus.unwrap_or_default()
        )
    }
}

fn stuck_targets(histories: &[FuzzHistory]) -> Vec<Stuck<'_>> {
    let mut stuck: Vec<_> = histories.iter().filter_map(Stuck::of).collect();
    stuck.sort_by_key(|found| {
        (std::cmp::Reverse(found.runs), std::cmp::Reverse(found.executions), found.target)
    });
    stuck
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    run_id: database::types::RunId,
    speed: f64,
    edges: f64,
}

impl Sample {
    fn of(run: &FuzzRun) -> Option<Self> {
        if run.crashed {
            return None;
        }
        Some(Self {
            run_id: run.run_id,
            speed: f64::from(run.execs_per_sec?),
            edges: f64::from(run.coverage_edges?),
        })
    }
}

struct Usual {
    speed: f64,
    edges: f64,
}

impl Usual {
    fn of<'sample>(earlier: impl Iterator<Item = &'sample Sample>) -> Option<Self> {
        let earlier: Vec<_> = earlier.take(EARLIER_RUNS_MAX).collect();
        if earlier.len() < EARLIER_RUNS_MIN {
            return None;
        }
        let speeds: Vec<_> = earlier.iter().map(|sample| sample.speed).collect();
        let speed = crate::performance::percentile(&speeds, 0.5)?;
        let edges = earlier
            .iter()
            .filter(|sample| sample.speed > KEPT_SPEED_MAX * speed)
            .map(|sample| sample.edges)
            .fold(0.0, f64::max);
        Some(Self { speed, edges })
    }
}

fn pace_of_others(
    others: &[&[Sample]],
    run: database::types::RunId,
    last_earlier: database::types::RunId,
) -> Option<f64> {
    let paces: Vec<_> = others
        .iter()
        .filter_map(|samples| {
            let speed = samples.iter().find(|sample| sample.run_id == run)?.speed;
            let earlier = samples.iter().filter(|sample| sample.run_id <= last_earlier);
            let usual = Usual::of(earlier)?.speed;
            (usual > 0.0).then_some(speed / usual)
        })
        .collect();
    crate::performance::percentile(&paces, 0.5)
}

struct Slower<'history> {
    target: &'history str,
    runs: usize,
    usual: f64,
    speed: f64,
    edges: f64,
    others: Option<f64>,
}

impl<'history> Slower<'history> {
    fn of(target: &'history str, samples: &[Sample], others: &[&[Sample]]) -> Option<Self> {
        (SLOW_RUNS_MIN..samples.len()).rev().find_map(|runs| {
            let (recent, earlier) = samples.split_at(runs);
            let last_earlier = earlier.first()?.run_id;
            let usual = Usual::of(earlier.iter())?;
            let grew = recent.iter().any(|sample| sample.edges > usual.edges);
            if usual.speed < USUAL_SPEED_MIN || grew {
                return None;
            }
            let paces: Vec<Option<f64>> = recent
                .iter()
                .map(|sample| {
                    let kept = sample.speed / usual.speed;
                    if others.is_empty() {
                        return (kept <= KEPT_SPEED_MAX).then_some(None);
                    }
                    let pace = pace_of_others(others, sample.run_id, last_earlier)?;
                    (kept <= KEPT_SPEED_MAX * pace.min(1.0)).then_some(Some(pace))
                })
                .collect::<Option<_>>()?;
            let latest = recent.first()?;
            Some(Self {
                target,
                runs,
                usual: usual.speed,
                speed: latest.speed,
                edges: latest.edges,
                others: paces.first().copied().flatten(),
            })
        })
    }

    fn kept(&self) -> f64 {
        (self.speed / self.usual).clamp(0.0, 1.0)
    }

    fn describe(&self) -> String {
        let others = self.others.map(|pace| {
            let kept = pace * 100.0;
            format!(". The other targets of that run kept {kept:.0}% of their usual speed")
        });
        format!(
            "{}: {:.0} exec/s, {:.0}% below its usual {:.0}, for {} runs at {:.0} edges{}",
            self.target,
            self.speed,
            (1.0 - self.kept()) * 100.0,
            self.usual,
            self.runs,
            self.edges,
            others.unwrap_or_default(),
        )
    }
}

fn speed_samples(histories: &[FuzzHistory]) -> Vec<Vec<Sample>> {
    let mut samples: Vec<Vec<_>> = histories
        .iter()
        .map(|history| history.runs.iter().filter_map(Sample::of).collect())
        .collect();
    if samples.iter().filter(|samples| !samples.is_empty()).count() < 2 {
        return samples;
    }
    let mut targets_by_run = std::collections::BTreeMap::<_, std::collections::BTreeSet<_>>::new();
    for (target, samples) in samples.iter().enumerate() {
        for sample in samples {
            targets_by_run.entry(sample.run_id).or_default().insert(target);
        }
    }
    for samples in &mut samples {
        samples.retain(|sample| targets_by_run[&sample.run_id].len() > 1);
    }
    samples
}

fn slower_targets(histories: &[FuzzHistory]) -> Vec<Slower<'_>> {
    let samples = speed_samples(histories);
    assert_eq!(samples.len(), histories.len());
    let mut slower: Vec<_> = histories
        .iter()
        .enumerate()
        .filter_map(|(index, history)| {
            let others: Vec<&[Sample]> = samples
                .iter()
                .enumerate()
                .filter(|(other, samples)| *other != index && !samples.is_empty())
                .map(|(_, samples)| samples.as_slice())
                .collect();
            Slower::of(&history.target_name, &samples[index], &others)
        })
        .collect();
    slower.sort_by(|left, right| {
        left.kept().total_cmp(&right.kept()).then_with(|| left.target.cmp(right.target))
    });
    slower
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrendCard {
    Stuck,
    Slower,
}

impl TrendCard {
    const ALL: [Self; 2] = [Self::Stuck, Self::Slower];

    const fn key(self) -> &'static str {
        match self {
            Self::Stuck => "fuzz:stuck",
            Self::Slower => "fuzz:slower",
        }
    }

    const fn gone(self) -> &'static str {
        match self {
            Self::Stuck => "The latest runs no longer show an enabled fuzz target that is stuck.",
            Self::Slower => {
                "The latest runs no longer show an enabled fuzz target that is clearly slower \
                 than before."
            },
        }
    }

    pub(crate) fn of(fingerprint: &database::types::insights::InsightFingerprint) -> Option<Self> {
        Self::ALL.into_iter().find(|card| fingerprint.as_str() == card.key())
    }

    fn targets(self, histories: &[FuzzHistory]) -> Vec<&str> {
        match self {
            Self::Stuck => stuck_targets(histories).iter().map(|found| found.target).collect(),
            Self::Slower => slower_targets(histories).iter().map(|found| found.target).collect(),
        }
    }

    fn can_judge(self, histories: &[FuzzHistory]) -> bool {
        match self {
            Self::Stuck => histories.iter().any(|history| {
                let measured = history.runs.iter().filter(|run| run.coverage_edges.is_some());
                measured.count() >= STUCK_RUNS_MIN
            }),
            Self::Slower => speed_samples(histories)
                .iter()
                .any(|samples| samples.len() >= SLOW_RUNS_MIN + EARLIER_RUNS_MIN),
        }
    }
}

pub(super) fn is_about_a_single_target(
    fingerprint: &database::types::insights::InsightFingerprint,
) -> bool {
    SINGLE_TARGET_PREFIXES.iter().any(|prefix| fingerprint.as_str().starts_with(prefix))
}

pub(super) fn judge(
    inputs: &crate::insights::suggest::SuggestionInputs,
    confirmed: &crate::insights::suggest::recheck::Confirmed,
    card: &database::queries::insights::OpenSuggestion,
) -> Option<database::queries::insights::RecheckVerdict> {
    let kind = TrendCard::of(&card.fingerprint)?;
    if confirmed.contains(&card.fingerprint) {
        return Some(database::queries::insights::RecheckVerdict::Confirmed);
    }
    let histories = &inputs.fuzz_histories;
    Some(if !histories.is_empty() && !kind.can_judge(histories) {
        database::queries::insights::RecheckVerdict::Unverified(
            "Too few finished fuzz runs to check this card against.".to_owned(),
        )
    } else {
        database::queries::insights::RecheckVerdict::Expire(kind.gone().into())
    })
}

fn share(
    metric: database::types::insights::InsightMetric,
    part: usize,
    whole: usize,
) -> (database::types::insights::MetricValue, database::types::NonNegativeInteger) {
    let [part, whole] = [part, whole].map(crate::insights::suggest::fuzzing::count);
    assert!(part <= whole);
    assert!(whole > 0);
    let value =
        database::types::insights::MetricValue::try_new(metric, f64::from(part) / f64::from(whole))
            .unwrap_or_else(|_| unreachable!("a share of targets is a valid ratio"));
    (value, crate::insights::suggest::make_sample_count(whole))
}

pub(crate) async fn measure(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    card: TrendCard,
    metric: database::types::insights::InsightMetric,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> Result<crate::performance::TargetMeasurement, database::Error> {
    assert!(window_end >= window_start);
    let mut jobs =
        database::queries::fuzz::list_fuzz_jobs_for_project(connection, project_id).await?;
    jobs.retain(|job| job.finished_at.is_some_and(|at| at < window_end));
    let targets =
        database::queries::projects::list_targets_for_project(connection, project_id).await?;
    let histories = histories(&targets, &jobs);
    let ran: std::collections::BTreeSet<_> = histories
        .iter()
        .filter(|history| {
            let latest = history.runs.first().and_then(|run| run.finished_at);
            latest.is_some_and(|finished| finished >= window_start)
        })
        .map(|history| history.target_name.as_str())
        .collect();
    if ran.is_empty() {
        return Ok(crate::performance::TargetMeasurement::NoSamples);
    }
    let found = card.targets(&histories).iter().filter(|target| ran.contains(*target)).count();
    let (value, sample_count) = share(metric, found, ran.len());
    Ok(crate::performance::TargetMeasurement::Measured { value, sample_count })
}

struct Text {
    title: String,
    finding: String,
    action: &'static str,
    impact: &'static str,
    metric_name: &'static str,
    details: Vec<String>,
    runs: usize,
    options: database::types::insights::InsightOptions,
    confidence: f64,
    rank: f64,
}

fn stuck_text(project: &str, stuck: &[Stuck<'_>]) -> Option<Text> {
    let worst = stuck.first()?;
    let names: Vec<_> = stuck.iter().map(|found| found.target).collect();
    let subject = crate::insights::suggest::fuzzing::subject(&names);
    let them = crate::insights::suggest::fuzzing::them(&names);
    let finding = if let [only] = stuck {
        format!(
            "{subject} reached no new code in its latest {} runs. It stays at {} covered branches.",
            only.runs,
            crate::insights::wording::count(only.edges)
        )
    } else {
        format!(
            "{subject} reached no new code in at least their latest {STUCK_RUNS_MIN} runs. The \
             worst is {}, with {} runs at {} covered branches.",
            crate::insights::wording::name(worst.target),
            worst.runs,
            crate::insights::wording::count(worst.edges)
        )
    };
    Some(Text {
        title: crate::insights::wording::stuck_title(project, &names),
        finding,
        action: "Give the listed targets better example inputs or structured ones, the worst \
                 first, so that they reach new code.",
        impact: "The fuzzing slots spend their time on runs that reach new code",
        metric_name: "fuzz_coverage_edges",
        details: stuck.iter().map(Stuck::describe).collect(),
        runs: stuck.iter().map(|found| found.runs).sum(),
        options: crate::insights::suggest::make_options(vec![
            crate::insights::suggest::make_option(
                &format!("Add realistic example inputs for {them}"),
                "Good examples and a list of the format's keywords get the fuzzer past the first \
                 checks of the input. No product code changes.",
                [
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::LOW,
                ],
                true,
            ),
            crate::insights::suggest::make_option(
                &format!("Generate structured inputs for {them}"),
                "The fuzzer then starts from valid values and gets deeper into the code. Somebody \
                 has to describe the types of the input in the harness.",
                [
                    crate::insights::suggest::HIGH,
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                ],
                false,
            ),
            crate::insights::suggest::make_option(
                &format!("Run {them} less often"),
                "The slots are then free for targets that still find something. A rare problem in \
                 this code would show up later.",
                [
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::MEDIUM,
                ],
                false,
            ),
        ]),
        confidence: 0.68,
        rank: 52.0,
    })
}

fn slower_text(project: &str, slower: &[Slower<'_>]) -> Option<Text> {
    let worst = slower.first()?;
    let names: Vec<_> = slower.iter().map(|found| found.target).collect();
    let subject = crate::insights::suggest::fuzzing::subject(&names);
    let them = crate::insights::suggest::fuzzing::them(&names);
    let lost = 1.0 - worst.kept();
    let speeds = format!(
        "from {} to {} inputs a second",
        crate::insights::wording::number(worst.usual),
        crate::insights::wording::number(worst.speed)
    );
    let finding = if let [only] = slower {
        format!(
            "{subject} fell {speeds}, and its latest {} runs show it. It reached no new code that \
             explains it.",
            only.runs
        )
    } else {
        format!(
            "{subject} are clearly slower than before, in at least their latest {SLOW_RUNS_MIN} \
             runs. They reached no new code that explains it. The worst is {}, which got {} \
             slower, {speeds}.",
            crate::insights::wording::name(worst.target),
            crate::insights::wording::percent(lost)
        )
    };
    Some(Text {
        title: crate::insights::wording::slower_title(project, &names, lost),
        finding,
        action: "Find what slowed the listed targets since their earlier runs, the worst first, \
                 and restore their speed.",
        impact: "The fuzz targets try as many inputs in each run as before",
        metric_name: "fuzz_execs_per_sec",
        details: slower.iter().map(Slower::describe).collect(),
        runs: slower.iter().map(|found| found.runs).sum(),
        options: crate::insights::suggest::make_options(vec![
            crate::insights::suggest::make_option(
                &format!("Remove the new work that makes {them} slower"),
                "Compare a profile of the harness from before and after the change. Look for new \
                 allocations and for loops that grow with the input.",
                [
                    crate::insights::suggest::HIGH,
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                ],
                true,
            ),
            crate::insights::suggest::make_option(
                &format!("Limit the size of the inputs of {them}"),
                "The speed comes back at once. The fuzzer then never tries larger inputs, so a \
                 problem there stays hidden.",
                [
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::MEDIUM,
                ],
                false,
            ),
            crate::insights::suggest::make_option(
                &format!("Clean up the saved inputs of {them}"),
                "Fewer and smaller inputs make each run start faster. The code stays the same, but \
                 the cleanup has to run again from time to time.",
                [
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                    crate::insights::suggest::LOW,
                ],
                false,
            ),
        ]),
        confidence: 0.72,
        rank: 62.0 + (1.0 - worst.kept()) * 25.0,
    })
}

pub(super) fn suggest(
    inputs: &crate::insights::suggest::SuggestionInputs,
    out: &mut Vec<crate::insights::suggest::SuggestedInsight>,
) {
    let histories = &inputs.fuzz_histories;
    for card in TrendCard::ALL {
        let text = match card {
            TrendCard::Stuck => stuck_text(&inputs.project_slug, &stuck_targets(histories)),
            TrendCard::Slower => slower_text(&inputs.project_slug, &slower_targets(histories)),
        };
        let Some(text) = text else {
            continue;
        };
        let kind = database::types::insights::InsightSignalKind::Fuzz;
        let metric = database::types::insights::InsightMetric::FailureRate;
        let (baseline_value, baseline_sample_count) =
            share(metric, text.details.len(), histories.len());
        let confidence = crate::insights::suggest::make_confidence(text.confidence);
        out.push(crate::insights::suggest::SuggestedInsight {
            signal_kind: kind,
            fingerprint: database::types::insights::InsightFingerprint::parse(
                card.key().to_owned(),
            )
            .unwrap_or_else(|_| unreachable!("valid fuzz fingerprint")),
            target: database::types::insights::InsightTarget::try_new(
                metric,
                database::types::insights::InsightScope::Project,
            )
            .unwrap_or_else(|_| unreachable!("FailureRate accepts Project scope")),
            title: crate::insights::suggest::make_title(&text.title),
            summary: crate::insights::suggest::make_summary(&text.finding),
            action: crate::insights::suggest::make_action(text.action),
            evidence: crate::insights::suggest::make_evidence(
                &text.finding,
                Some(text.metric_name),
                None,
                Some(&format!("/projects/{}/fuzzing", inputs.project_slug)),
                Some("View fuzzing targets"),
                crate::insights::suggest::fuzzing::count(text.runs),
                text.details,
            ),
            options: text.options,
            expected_impact: crate::insights::suggest::make_impact(text.impact),
            confidence,
            rank_score: crate::insights::suggest::make_rank(
                text.rank,
                confidence,
                kind,
                &inputs.outcome_history,
            ),
            baseline_value,
            baseline_days: inputs.window_days,
            baseline_since: None,
            baseline_sample_count,
        });
    }
}

#[cfg(test)]
mod tests {
    const STEADY: [(u32, u32); 8] = [(1_000, 50); 8];

    fn history(name: &str, oldest_first: &[(u32, u32)]) -> super::FuzzHistory {
        let mut runs: Vec<_> = (1_i64..)
            .zip(oldest_first)
            .map(|(night, (speed, edges))| super::FuzzRun {
                run_id: database::types::RunId::try_from(night).unwrap(),
                finished_at: Some(time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(night)),
                crashed: false,
                executions: u64::from(*speed) * 300,
                execs_per_sec: Some(*speed),
                coverage_edges: Some(*edges),
                corpus_files: Some(9),
            })
            .collect();
        runs.reverse();
        super::FuzzHistory { target_name: name.to_owned(), runs }
    }

    fn nights(parts: &[(usize, (u32, u32))]) -> Vec<(u32, u32)> {
        parts.iter().flat_map(|(count, run)| std::iter::repeat_n(*run, *count)).collect()
    }

    fn slower(histories: &[super::FuzzHistory]) -> Vec<&str> {
        super::TrendCard::Slower.targets(histories)
    }

    #[test]
    fn a_target_that_slowed_because_it_reached_deeper_code_is_not_slower() {
        for since in 1..=20 {
            let utreexo = nights(&[(8, (310_252, 889)), (since, (5_037, 2_207))]);
            let histories = [
                history("utreexo", &utreexo),
                history("rpc", &nights(&[(8 + since, (18_000, 3_598))])),
                history("frame", &nights(&[(8 + since, (19_000, 376))])),
            ];
            assert_eq!(slower(&histories), [""; 0], "{since} nights later");
        }
    }

    #[test]
    fn a_busy_machine_slows_every_target_and_none_is_listed() {
        let kept = [80, 76, 72, 69, 66, 65, 62];
        let busy = |nights_busy: usize, culprit: u32| -> Vec<super::FuzzHistory> {
            kept.iter()
                .copied()
                .chain([culprit])
                .enumerate()
                .map(|(index, kept)| {
                    let runs = nights(&[(6, (1_000, 50)), (nights_busy, (kept * 10, 50))]);
                    history(&format!("target-{index}"), &runs)
                })
                .collect()
        };
        for nights_busy in 1..=5 {
            assert_eq!(slower(&busy(nights_busy, 62)), [""; 0]);
        }
        assert_eq!(slower(&busy(1, 30)), [""; 0]);
        for nights_busy in 2..=5 {
            assert_eq!(slower(&busy(nights_busy, 30)), ["target-7"]);
        }
    }

    #[test]
    fn a_slower_target_is_listed_from_its_second_slow_run_until_it_recovers() {
        let after = |slow: usize, recovered: usize| {
            let runs = nights(&[(8, (1_000, 50)), (slow, (500, 50)), (recovered, (950, 50))]);
            let steady = nights(&[(8 + slow + recovered, (2_000, 70))]);
            [history("parser", &runs), history("rpc", &steady), history("frame", &steady)]
        };
        assert_eq!(slower(&after(1, 0)), [""; 0]);
        for slow in 2..=20 {
            assert_eq!(slower(&after(slow, 0)), ["parser"], "{slow} slow nights");
            assert_eq!(slower(&after(slow, 1)), [""; 0], "{slow} slow nights, then one normal");
        }
        let found = after(4, 0);
        let found = super::slower_targets(&found);
        assert_eq!(
            found[0].describe(),
            "parser: 500 exec/s, 50% below its usual 1000, for 4 runs at 50 edges. The other \
             targets of that run kept 100% of their usual speed"
        );
    }

    #[test]
    fn a_drop_needs_a_known_and_sufficient_history() {
        let steady = history("rpc", &STEADY);
        let with = |runs: &[(u32, u32)]| {
            let histories = [history("parser", runs), steady.clone()];
            slower(&histories).len()
        };
        assert_eq!(with(&nights(&[(3, (1_000, 50)), (2, (700, 50))])), 1);
        assert_eq!(with(&nights(&[(3, (1_000, 50)), (2, (701, 50))])), 0);
        assert_eq!(with(&nights(&[(2, (1_000, 50)), (2, (500, 50))])), 0);
        assert_eq!(with(&nights(&[(3, (99, 50)), (2, (10, 50))])), 0);
        assert_eq!(with(&nights(&[(3, (1_000, 50)), (1, (500, 50)), (1, (500, 51))])), 0);
        assert_eq!(with(&nights(&[(5, (1_000, 50)), (1, (1_000, 51)), (2, (500, 51))])), 1);

        let mut crashing = history("parser", &nights(&[(6, (1_000, 50)), (2, (100, 50))]));
        crashing.runs[0].crashed = true;
        assert_eq!(slower(&[crashing.clone(), steady.clone()]), [""; 0]);
        crashing.runs[0].crashed = false;
        assert_eq!(slower(&[crashing, steady]), ["parser"]);
    }

    #[test]
    fn a_target_that_almost_stopped_is_listed_and_does_not_hide_the_others() {
        let steady = history("rpc", &STEADY);
        for speed in [1, 0] {
            let fell = history("parser", &nights(&[(6, (1_000, 50)), (2, (speed, 50))]));
            assert_eq!(slower(&[fell, steady.clone()]), ["parser"], "{speed} exec/s");
        }
        let halved = history("parser", &nights(&[(6, (1_000, 50)), (2, (500, 50))]));
        let stopped = history("frame", &[(0, 50); 8]);
        assert_eq!(slower(&[halved, steady, stopped]), ["parser"]);
    }

    #[test]
    fn a_run_of_one_target_alone_counts_only_when_the_project_has_no_other() {
        let runs = nights(&[(6, (1_000, 50)), (2, (500, 50))]);
        let steady = history("rpc", &STEADY[..6]);
        let histories = [history("parser", &runs), steady];
        assert_eq!(slower(&histories), [""; 0]);
        assert_eq!(slower(&histories[..1]), ["parser"]);
        let found = super::slower_targets(&histories[..1]);
        assert!(!found[0].describe().contains("other targets"));

        let mut listed = history("parser", &nights(&[(6, (1_000, 50)), (3, (500, 50))]));
        listed.runs[0].execs_per_sec = Some(990);
        assert_eq!(slower(&[listed, history("rpc", &STEADY)]), ["parser"]);
    }

    #[test]
    fn stuck_targets_are_listed_the_longest_first_until_they_reach_new_code() {
        let mut histories = vec![
            history("short", &nights(&[(3, (1_000, 40)), (3, (1_000, 41))])),
            history("long", &nights(&[(9, (1_000, 60))])),
            history("busy", &nights(&[(6, (9_000, 80))])),
            history("lazy", &nights(&[(6, (1_000, 90))])),
            history("growing", &nights(&[(5, (1_000, 70)), (1, (1_000, 71))])),
            history("new", &nights(&[(2, (1_000, 30))])),
            history("tiny", &nights(&[(9, (20, 30))])),
        ];
        let stuck = |histories: &[super::FuzzHistory]| {
            super::stuck_targets(histories).iter().map(super::Stuck::describe).collect::<Vec<_>>()
        };
        assert_eq!(
            stuck(&histories),
            [
                "long: 60 edges and 9 corpus files for 9 runs, over 2700000 executions",
                "busy: 80 edges and 9 corpus files for 6 runs, over 16200000 executions",
                "lazy: 90 edges and 9 corpus files for 6 runs, over 1800000 executions",
                "short: 41 edges and 9 corpus files for 3 runs, over 900000 executions",
            ]
        );

        histories[1].runs[0].coverage_edges = Some(61);
        histories[2].runs[0].coverage_edges = None;
        histories[3].runs[0].executions = 5;
        assert_eq!(super::TrendCard::Stuck.targets(&histories), ["busy", "lazy", "short"]);
    }

    #[test]
    fn a_project_gets_one_card_for_each_trend_with_every_target_in_it() {
        let targets = usize::from(database::queries::projects::TARGETS_PER_PROJECT_MAX);
        let fell = nights(&[(6, (1_000, 50)), (2, (500, 50))]);
        let mut inputs = crate::insights::suggest::tests::inputs_for(Vec::new(), Vec::new());
        inputs.fuzz_histories = (0..targets)
            .map(|index| {
                let slow = index < 20;
                history(&format!("target-{index:03}"), if slow { &fell } else { &STEADY })
            })
            .collect();
        inputs.fuzz_histories[7].runs[0].execs_per_sec = Some(100);
        let cards = crate::insights::suggest::synthesize_suggestions(&inputs);
        let [slower, stuck] = cards.as_slice() else {
            panic!("expected two cards, got {}", cards.len());
        };
        assert_eq!(slower.fingerprint.as_str(), "fuzz:slower");
        assert_eq!(slower.title.as_str(), "20 fuzz targets of garimpo got slower");
        assert_eq!(slower.evidence.details().len(), 20);
        assert!(slower.evidence.details()[0].starts_with("target-007: 100 exec/s, 90% below"));
        assert!((slower.baseline_value.get() - 20.0 / 128.0).abs() < 1e-9);
        assert_eq!(stuck.fingerprint.as_str(), "fuzz:stuck");
        assert_eq!(stuck.title.as_str(), "128 fuzz targets of garimpo find no new code");
        assert_eq!(stuck.evidence.details().len(), targets);
        assert!(
            stuck.evidence.summary().contains("(target-020, target-021, target-022, 125 more)")
        );
        assert!((stuck.baseline_value.get() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_card_closes_without_a_listed_target_and_waits_when_nothing_can_be_judged() {
        let judge = |key: &str, histories: Vec<super::FuzzHistory>| {
            let mut inputs = crate::insights::suggest::tests::inputs_for(Vec::new(), Vec::new());
            inputs.fuzz_histories = histories;
            let findings = crate::insights::suggest::derivations::BuildFindings::of(&inputs);
            let (_, confirmed) = crate::insights::suggest::ranked_suggestions(&inputs, &findings);
            let card = database::queries::insights::OpenSuggestion {
                id: database::types::InsightId::try_from(1).unwrap(),
                fingerprint: database::types::insights::InsightFingerprint::parse(key.to_owned())
                    .unwrap(),
                scope_value: None,
            };
            let verdict = |judge: fn(_, _, _, _) -> _| judge(&inputs, &findings, &confirmed, &card);
            [
                verdict(crate::insights::suggest::recheck::judge_open),
                verdict(crate::insights::suggest::recheck::judge_check),
            ]
        };
        let is_open = |verdict: &database::queries::insights::RecheckVerdict| {
            !matches!(verdict, database::queries::insights::RecheckVerdict::Expire(_))
        };
        for card in super::TrendCard::ALL {
            let growing = [(1_000, 50), (1_000, 51), (1_000, 52), (1_000, 53), (1_000, 54)];
            let mut healthy = history("parser", &growing);
            assert!(!judge(card.key(), vec![healthy.clone()]).iter().any(is_open));
            assert!(!judge(card.key(), Vec::new()).iter().any(is_open));
            healthy.runs.truncate(2);
            for verdict in judge(card.key(), vec![healthy]) {
                assert!(matches!(
                    verdict,
                    database::queries::insights::RecheckVerdict::Unverified(_)
                ));
            }
            let fell = nights(&[(6, (1_000, 50)), (3, (500, 50))]);
            for verdict in judge(card.key(), vec![history("parser", &fell)]) {
                assert_eq!(verdict, database::queries::insights::RecheckVerdict::Confirmed);
            }
        }
        for key in ["fuzz:stagnant-corpus:parser", "fuzz:exec-rate:parser"] {
            let [open, started] = judge(key, vec![history("parser", &STEADY)]);
            assert!(!is_open(&open));
            assert_eq!(started, database::queries::insights::RecheckVerdict::Keep);
        }
    }
}
