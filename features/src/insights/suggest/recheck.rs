const REMOVED: &str = "The project's latest complete runs no longer include this check.";
const UNCONFIRMED: &str = "Recent runs no longer confirm this suggestion.";
const FASTER: &str =
    "The check got clearly faster, and its recent runs no longer confirm this suggestion.";
const SHARED_REPLACED: &str = "The insight about the build that this check shares now covers it.";
const FLEET_REPLACED: &str = "The insight about the wait for workers now covers this.";
const COPIED: &str = "The inbox shows its Sentinel finding instead of this copy.";

pub(super) type Confirmed =
    std::collections::BTreeSet<database::types::insights::InsightFingerprint>;

pub(super) fn recent_period(
    end: time::OffsetDateTime,
    days: crate::insights::BaselineDays,
) -> String {
    period_between(end - time::Duration::days(i64::from(days.days())), end)
}

pub(super) fn period_between(start: time::OffsetDateTime, end: time::OffsetDateTime) -> String {
    assert!(start <= end);
    let utc = time::UtcOffset::UTC;
    format!("{} to {}", start.to_offset(utc).date(), end.to_offset(utc).date())
}

fn unless_too_few(
    samples: u32,
    noun: &str,
    days: crate::insights::BaselineDays,
) -> database::queries::insights::RecheckVerdict {
    let days = days.days();
    let needed = crate::insights::suggest::CI_MIN_SAMPLES;
    if samples == 0 {
        return database::queries::insights::RecheckVerdict::Unverified(format!(
            "No recent {noun}. The last {days} days have nothing to check this card against."
        ));
    }
    if samples < needed {
        return database::queries::insights::RecheckVerdict::Unverified(format!(
            "Too few recent {noun}. The last {days} days have {samples} of the {needed} needed \
             to check this card."
        ));
    }
    database::queries::insights::RecheckVerdict::Expire(UNCONFIRMED.into())
}

pub(super) fn judge_open(
    inputs: &crate::insights::suggest::SuggestionInputs,
    findings: &crate::insights::suggest::derivations::BuildFindings,
    confirmed: &Confirmed,
    card: &database::queries::insights::OpenSuggestion,
) -> database::queries::insights::RecheckVerdict {
    if card.fingerprint.copied_finding().is_some() {
        return database::queries::insights::RecheckVerdict::Expire(COPIED.into());
    }
    if crate::insights::suggest::fuzz_trends::is_about_a_single_target(&card.fingerprint) {
        return database::queries::insights::RecheckVerdict::Expire(
            crate::insights::suggest::fuzz_trends::SINGLE_TARGET_REPLACED.into(),
        );
    }
    judge_check(inputs, findings, confirmed, card)
}

pub(super) fn judge_check(
    inputs: &crate::insights::suggest::SuggestionInputs,
    findings: &crate::insights::suggest::derivations::BuildFindings,
    confirmed: &Confirmed,
    card: &database::queries::insights::OpenSuggestion,
) -> database::queries::insights::RecheckVerdict {
    if let Some(verdict) = crate::insights::suggest::fuzzing::judge(inputs, confirmed, card)
        .or_else(|| crate::insights::suggest::fuzz_trends::judge(inputs, confirmed, card))
    {
        return verdict;
    }
    let Some(kind) = crate::insights::suggest::CheckCard::of(&card.fingerprint) else {
        return database::queries::insights::RecheckVerdict::Keep;
    };
    if confirmed.contains(&card.fingerprint) {
        return database::queries::insights::RecheckVerdict::Confirmed;
    }
    let Some(check) = card.scope_value.as_deref() else {
        return database::queries::insights::RecheckVerdict::Expire(UNCONFIRMED.into());
    };
    if inputs.is_removed(check) {
        return database::queries::insights::RecheckVerdict::Expire(REMOVED.into());
    }
    if kind == crate::insights::suggest::CheckCard::SlowestCheck
        && let Some((name, _)) = findings.shared_by(check)
        && confirmed
            .contains(&crate::insights::suggest::CheckCard::SharedDerivation.fingerprint(name))
    {
        return database::queries::insights::RecheckVerdict::Expire(SHARED_REPLACED.into());
    }
    let (samples, noun, from_logs) = match kind {
        crate::insights::suggest::CheckCard::SlowestCheck
        | crate::insights::suggest::CheckCard::SharedDerivation => {
            let series =
                inputs.check_duration_series.iter().find(|series| series.check_name == check);
            let from_logs = kind == crate::insights::suggest::CheckCard::SharedDerivation;
            (series.map(|series| series.sample_count), "runs", from_logs)
        },
        crate::insights::suggest::CheckCard::FlakyCheck => {
            let commits = inputs.flaky_checks.iter().find(|flaky| flaky.check_name == check);
            (commits.map(|flaky| flaky.evaluated_commits), "runs on different commits", false)
        },
        crate::insights::suggest::CheckCard::CargoCacheMiss => (
            inputs.successful_runs.get(check).copied(),
            "successful runs that built something",
            true,
        ),
    };
    let settled =
        inputs.flaky_checks.iter().find(|flaky| flaky.check_name == check && flaky.has_settled());
    if kind == crate::insights::suggest::CheckCard::FlakyCheck
        && let Some(flaky) = settled
    {
        return database::queries::insights::RecheckVerdict::Expire(
            format!(
                "The check passed on {} commits since it last failed at random, too many for luck.",
                flaky.passes_since_flake
            )
            .into(),
        );
    }
    let verdict = unless_too_few(samples.unwrap_or(0), noun, inputs.recent_days);
    let expires = matches!(verdict, database::queries::insights::RecheckVerdict::Expire(_));
    if from_logs && expires && !inputs.scanned_checks.contains(check) {
        return database::queries::insights::RecheckVerdict::Unverified(format!(
            "garimpo did not read the logs of this check this time. It skips runs that had \
             nothing to build, and reads up to {} checks per project.",
            crate::insights::suggest::CARGO_SCAN_CHECKS_MAX
        ));
    }
    if expires
        && kind != crate::insights::suggest::CheckCard::FlakyCheck
        && crate::insights::suggest::shifts::Shift::of_check(inputs, check)
            .is_some_and(|shift| shift.is_faster())
    {
        return database::queries::insights::RecheckVerdict::Expire(FASTER.into());
    }
    verdict
}

pub(super) fn judge_queue(
    runs: u32,
    days: crate::insights::BaselineDays,
    confirmed: &Confirmed,
    card: &database::queries::insights::OpenSuggestion,
) -> database::queries::insights::RecheckVerdict {
    if confirmed.contains(&card.fingerprint) {
        return database::queries::insights::RecheckVerdict::Confirmed;
    }
    if !confirmed.is_empty() {
        return database::queries::insights::RecheckVerdict::Expire(FLEET_REPLACED.into());
    }
    unless_too_few(runs, "runs", days)
}
