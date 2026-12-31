const EARLIER_RUNS_MIN: usize = 5;
const RECENT_RUNS_MIN: usize = 8;
const RUNS_MIN: usize = EARLIER_RUNS_MIN + RECENT_RUNS_MIN;
const RATIO_MIN: f64 = 1.5;
const SECONDS_MIN: f64 = 30.0;
const AGREEMENT_MIN: f64 = 0.7;
const _: () = assert!(EARLIER_RUNS_MIN > 0);
const _: () = assert!(RECENT_RUNS_MIN >= 8);
const _: () = assert!(crate::insights::suggest::CACHE_RUNS_PER_CHECK <= 8);

pub(super) type Sample = (time::OffsetDateTime, f64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Shift {
    pub(super) since: time::OffsetDateTime,
    pub(super) earlier_seconds: f64,
    pub(super) recent_seconds: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct CurrentCheck {
    pub(super) series: crate::performance::CheckDurationSeries,
    pub(super) shift: Option<Shift>,
}

impl Shift {
    pub(super) fn latest(mut samples: Vec<Sample>, settled: time::Duration) -> Option<Self> {
        samples.retain(|(_, seconds)| seconds.is_finite());
        samples.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.total_cmp(&right.1)));
        let mut rest = samples.as_slice();
        let mut found = None;
        while rest.len() >= RUNS_MIN {
            let start = match strongest(rest, settled) {
                Some((split, shift)) => {
                    found = Some(shift);
                    split
                },
                None => rest.len() / 2,
            };
            assert!(start > 0);
            rest = &rest[start..];
        }
        found
    }

    pub(super) fn of_jobs(jobs: &[&crate::insights::suggest::holds::FinishedJob]) -> Option<Self> {
        let samples = jobs
            .iter()
            .filter(|job| job.passed && !job.cached)
            .map(|job| (job.started_at, job.seconds()))
            .collect();
        Self::latest(samples, time::Duration::ZERO)
    }

    pub(super) fn of_check(
        inputs: &crate::insights::suggest::SuggestionInputs,
        check: &str,
    ) -> Option<Self> {
        let samples = inputs
            .completed_runs
            .iter()
            .flat_map(|run| &run.jobs)
            .filter(|job| job.check_name == check && job.passed && !job.cached)
            .map(|job| (job.started_at, job.seconds()))
            .collect();
        Self::latest(samples, time::Duration::ZERO)
    }

    pub(super) fn is_faster(&self) -> bool {
        self.recent_seconds < self.earlier_seconds
    }

    pub(super) fn describe(&self, subject: &str) -> String {
        let since = self.since.to_offset(time::UtcOffset::UTC);
        format!(
            "{subject} went from {} to {} on {} at {:02}:{:02} UTC. The estimate uses only the \
             runs since then.",
            crate::insights::wording::duration(self.earlier_seconds),
            crate::insights::wording::duration(self.recent_seconds),
            since.date(),
            since.hour(),
            since.minute()
        )
    }
}

impl CurrentCheck {
    pub(super) fn all(inputs: &crate::insights::suggest::SuggestionInputs) -> Vec<Self> {
        let mut jobs_by_check: std::collections::BTreeMap<
            &str,
            Vec<&crate::insights::suggest::holds::FinishedJob>,
        > = std::collections::BTreeMap::new();
        for run in &inputs.completed_runs {
            for job in &run.jobs {
                jobs_by_check.entry(job.check_name.as_str()).or_default().push(job);
            }
        }
        inputs
            .check_duration_series
            .iter()
            .map(|series| {
                let jobs =
                    jobs_by_check.get(series.check_name.as_str()).map_or(&[][..], Vec::as_slice);
                Self::of(jobs, series)
            })
            .collect()
    }

    fn of(
        jobs: &[&crate::insights::suggest::holds::FinishedJob],
        series: &crate::performance::CheckDurationSeries,
    ) -> Self {
        let mut series = series.clone();
        let shift = Shift::of_jobs(jobs);
        if let Some(shift) = &shift {
            let recent: Vec<_> =
                jobs.iter().copied().filter(|job| job.started_at >= shift.since).collect();
            let seconds: Vec<f64> = recent.iter().map(|job| job.seconds()).collect();
            let cached = recent.iter().filter(|job| job.cached).count();
            assert!(seconds.len() - cached >= RECENT_RUNS_MIN);
            series.sample_count = u32::try_from(seconds.len()).unwrap_or(u32::MAX);
            series.cached_count = u32::try_from(cached).unwrap_or(u32::MAX);
            series.p50_seconds = crate::performance::percentile(&seconds, 0.50);
            series.p95_seconds = crate::performance::percentile(&seconds, 0.95);
            series.uncached_p50_seconds = Some(shift.recent_seconds);
        }
        Self { series, shift }
    }

    pub(super) fn describe_shift(&self) -> Option<String> {
        self.shift.as_ref().map(|shift| {
            let check = crate::insights::wording::name(&self.series.check_name);
            shift.describe(&format!("A typical run of check {check}"))
        })
    }
}

fn strongest(samples: &[Sample], settled: time::Duration) -> Option<(usize, Shift)> {
    assert!(samples.len() >= RUNS_MIN);
    let newest = samples.last()?.0;
    let total = as_f64(samples.len());
    let ranks = mid_ranks(samples);
    let mut rank_sum = 0.0;
    let mut best: Option<(usize, f64)> = None;
    for (split, rank) in (1..).zip(&ranks) {
        rank_sum += rank;
        if split == samples.len() {
            break;
        }
        if samples[split - 1].0 == samples[split].0 {
            continue;
        }
        let lead = (2.0 * rank_sum - as_f64(split) * (total + 1.0)).abs();
        if best.is_none_or(|(_, strongest)| lead > strongest) {
            best = Some((split, lead));
        }
    }
    let (split, lead) = best?;
    if split < EARLIER_RUNS_MIN
        || samples.len() - split < RECENT_RUNS_MIN
        || newest - samples[split].0 < settled
    {
        return None;
    }
    let pairs = as_f64(split) * as_f64(samples.len() - split);
    if lead / pairs < AGREEMENT_MIN {
        return None;
    }
    let median = |part: &[Sample]| {
        let seconds: Vec<f64> = part.iter().map(|(_, seconds)| *seconds).collect();
        crate::performance::percentile(&seconds, 0.5)
    };
    let (earlier, recent) = samples.split_at(split);
    let (earlier_seconds, recent_seconds) = (median(earlier)?, median(recent)?);
    let (low, high) = (earlier_seconds.min(recent_seconds), earlier_seconds.max(recent_seconds));
    if high - low < SECONDS_MIN || high < low * RATIO_MIN {
        return None;
    }
    Some((split, Shift { since: recent[0].0, earlier_seconds, recent_seconds }))
}

fn mid_ranks(samples: &[Sample]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by(|left, right| samples[*left].1.total_cmp(&samples[*right].1));
    let mut ranks = vec![0.0; samples.len()];
    let mut below = 0;
    for tied in order.chunk_by(|left, right| samples[*left].1.total_cmp(&samples[*right].1).is_eq())
    {
        let rank = as_f64(below) + f64::midpoint(as_f64(tied.len()), 1.0);
        for index in tied {
            ranks[*index] = rank;
        }
        below += tied.len();
    }
    ranks
}

pub(super) fn as_f64(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    fn at(hours: i64) -> time::OffsetDateTime {
        time::OffsetDateTime::UNIX_EPOCH + time::Duration::hours(hours)
    }

    fn samples(parts: &[(usize, f64)]) -> Vec<super::Sample> {
        let seconds = parts.iter().flat_map(|(count, seconds)| vec![*seconds; *count]);
        (0..).map(at).zip(seconds).collect()
    }

    fn latest(parts: &[(usize, f64)]) -> Option<super::Shift> {
        super::Shift::latest(samples(parts), time::Duration::ZERO)
    }

    fn inputs(parts: &[(usize, i64)]) -> crate::insights::suggest::SuggestionInputs {
        let seconds = parts.iter().flat_map(|(count, seconds)| vec![*seconds; *count]);
        let runs = (1..)
            .zip(seconds)
            .map(|(id, seconds)| {
                let start = id * 3_600;
                let jobs =
                    [("image", start, start + seconds, false), ("lint", start, start + 10, false)];
                crate::insights::suggest::tests::completed_run(id, &jobs)
            })
            .collect();
        let mut inputs = crate::insights::suggest::tests::inputs_for(runs, Vec::new());
        inputs.window_end = at(24 * 7);
        inputs
    }

    fn card(
        inputs: &crate::insights::suggest::SuggestionInputs,
    ) -> Option<crate::insights::suggest::SuggestedInsight> {
        let mut cards = crate::insights::suggest::synthesize_suggestions(inputs);
        assert!(cards.len() <= 1);
        cards.pop()
    }

    fn verdict(
        inputs: &crate::insights::suggest::SuggestionInputs,
    ) -> database::queries::insights::RecheckVerdict {
        let findings = crate::insights::suggest::derivations::BuildFindings::of(inputs);
        let (_, confirmed) = crate::insights::suggest::ranked_suggestions(inputs, &findings);
        let open = database::queries::insights::OpenSuggestion {
            id: database::types::InsightId::try_from(1).unwrap(),
            fingerprint: crate::insights::suggest::CheckCard::SlowestCheck.fingerprint("image"),
            scope_value: Some(database::types::NonEmptyText::try_from("image".to_owned()).unwrap()),
        };
        crate::insights::suggest::recheck::judge_check(inputs, &findings, &confirmed, &open)
    }

    #[test]
    fn a_check_that_got_fast_expires_after_enough_recent_runs() {
        for recent in [2, 3, super::RECENT_RUNS_MIN - 1] {
            let inputs = inputs(&[(30, 600), (recent, 90)]);
            let card = card(&inputs).unwrap();
            assert_eq!(card.baseline_since, None);
            assert_eq!(verdict(&inputs), database::queries::insights::RecheckVerdict::Confirmed);
        }
        let inputs = inputs(&[(30, 600), (super::RECENT_RUNS_MIN, 90)]);
        assert!(card(&inputs).is_none());
        assert!(matches!(
            verdict(&inputs),
            database::queries::insights::RecheckVerdict::Expire(reason)
                if reason.contains("clearly faster")
        ));
    }

    #[test]
    fn a_check_that_changed_is_estimated_from_its_recent_runs() {
        for (earlier, recent, medians) in [
            (60, 600, "check image went from 1 min to 10 min on 1970-01-01 at 21:00 UTC."),
            (1_200, 600, "check image went from 20 min to 10 min on 1970-01-01 at 21:00 UTC."),
        ] {
            let card = card(&inputs(&[(20, earlier), (10, recent)])).unwrap();
            assert_eq!(card.fingerprint.as_str(), "metrics:slowest-check:image");
            assert!((card.rank_score.get() - 30.0 * 590.0 / 60.0).abs() < 1e-9);
            assert_eq!(card.baseline_since, Some(at(21)));
            assert_eq!(*card.baseline_sample_count, 10);
            assert!((card.baseline_value.get() - 600.0).abs() < 1e-9);
            let details = card.evidence.details();
            assert!(details[0].contains(medians), "{details:?}");
            let estimate = details.last().unwrap();
            assert!(estimate.contains("the 10 most recent runs by 1.6 h"), "{details:?}");
            assert!(estimate.contains("all 30 runs of the last 7 days"), "{details:?}");
            assert!(card.summary.as_str().contains("takes 10 min in a typical run"));
            assert!(card.evidence.summary().contains("from 1970-01-01 to 1970-01-08"));
        }
    }

    #[test]
    fn runs_that_failed_fast_or_were_cached_do_not_make_a_check_faster() {
        for (passed, cached) in [(false, false), (true, true)] {
            let mut inputs = inputs(&[(20, 600), (12, 90)]);
            for job in inputs.completed_runs[20..].iter_mut().flat_map(|run| &mut run.jobs) {
                (job.passed, job.cached) = (passed, cached);
            }
            assert_eq!(super::Shift::of_check(&inputs, "image"), None);
        }
    }

    #[test]
    fn scattered_fast_runs_and_small_changes_are_not_a_shift() {
        let mut scattered = samples(&[(40, 600.0)]);
        for index in [3, 9, 14, 22, 30, 33, 38] {
            scattered[index].1 = 60.0;
        }
        assert_eq!(super::Shift::latest(scattered, time::Duration::ZERO), None);
        assert_eq!(latest(&[(20, 600.0), (20, 450.0)]), None);
        assert_eq!(latest(&[(20, 40.0), (20, 15.0)]), None);
        assert_eq!(latest(&[(4, 600.0), (20, 60.0)]), None);
        assert_eq!(latest(&[]), None);
    }

    #[test]
    fn a_few_slow_runs_from_old_branches_do_not_hide_a_shift() {
        let mut mixed = samples(&[(20, 600.0), (20, 90.0)]);
        mixed[25].1 = 600.0;
        mixed[31].1 = 600.0;
        let shift = super::Shift::latest(mixed, time::Duration::ZERO).unwrap();
        assert_eq!(shift.since, at(20));
        assert!(shift.is_faster());
        assert!((shift.recent_seconds - 90.0).abs() < 1e-9);
    }

    #[test]
    fn the_latest_of_several_shifts_counts() {
        for recent_seconds in [120.0, 60.0] {
            let shift = latest(&[(20, 60.0), (12, 600.0), (9, recent_seconds)]).unwrap();
            let expected = super::Shift { since: at(32), earlier_seconds: 600.0, recent_seconds };
            assert_eq!(shift, expected);
        }
    }
}
