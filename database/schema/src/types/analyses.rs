pub const ANALYST_NAME_BYTES_MAX: usize = 64;
pub const ANALYST_PROSE_BYTES_MAX: usize = 2_048;
pub const ANALYST_SERIES_BYTES_MAX: usize = 2_048;
pub const ANALYSIS_HARNESS_BYTES_MAX: usize = 32;
pub const ANALYSIS_MODEL_BYTES_MAX: usize = 64;
pub const ATTEMPTS_MAX: i16 = 3;

crate::types::diesel_macros::sql_enum! {
    pub AnalysisKind as crate::schema::sql_types::AnalysisKind, "an", "analysis_kind" {
        Observe => "observe",
        Investigate => "investigate",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub AnalysisTrigger as crate::schema::sql_types::AnalysisTrigger, "an", "analysis_trigger" {
        Manual => "manual",
        Finding => "finding",
        Daily => "daily",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub AnalysisState as crate::schema::sql_types::AnalysisState, "an", "analysis_state" {
        Queued => "queued",
        Leased => "leased",
        Verifying => "verifying",
        Completed => "completed",
        Failed => "failed",
        Cancelled => "cancelled",
    }
}

impl AnalysisState {
    pub const OPEN: [Self; 3] = [Self::Queued, Self::Leased, Self::Verifying];
}

crate::types::diesel_macros::sql_enum! {
    pub AnalysisFailure as crate::schema::sql_types::AnalysisFailure, "an", "analysis_failure" {
        InvalidResult => "invalid_result",
        HarnessError => "harness_error",
        Timeout => "timeout",
        LeaseExpired => "lease_expired",
        VerificationUnavailable => "verification_unavailable",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub AnalysisItem as crate::schema::sql_types::AnalysisItem, "an", "analysis_item" {
        Probe => "probe",
        Insight => "insight",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub AnalysisRejection as crate::schema::sql_types::AnalysisRejection,
    "an", "analysis_rejection" {
        Invalid => "invalid",
        CitesNothing => "cites_nothing",
        UnknownResult => "unknown_result",
        ValueNotReproduced => "value_not_reproduced",
        Duplicate => "duplicate",
        OutOfScope => "out_of_scope",
        NoData => "no_data",
        AlwaysFiring => "always_firing",
        TooMany => "too_many",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub EvidenceMeasure as crate::schema::sql_types::EvidenceMeasure, "an", "evidence_measure" {
        Last => "last",
        Min => "min",
        Max => "max",
        Mean => "mean",
        Lines => "lines",
        Spans => "spans",
        MaxDurationMs => "max_duration_ms",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub InsightDismissal as crate::schema::sql_types::InsightDismissal, "an", "insight_dismissal" {
        Wrong => "wrong",
        Known => "known",
        NotWorthIt => "not_worth_it",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub BetterDirection as crate::schema::sql_types::BetterDirection, "better_direction" {
        Lower => "lower",
        Higher => "higher",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub AnalystInsightOutcome as crate::schema::sql_types::AnalystInsightOutcome,
    "an", "analyst_insight_outcome" {
        Improved => "improved",
        NoChange => "no_change",
        Worse => "worse",
        Unclear => "unclear",
    }
}

impl EvidenceMeasure {
    #[must_use]
    pub const fn measures(self, kind: crate::types::observability::ProjectProbeKind) -> bool {
        match kind {
            crate::types::observability::ProjectProbeKind::Metrics => {
                matches!(self, Self::Last | Self::Min | Self::Max | Self::Mean)
            },
            crate::types::observability::ProjectProbeKind::Logs => matches!(self, Self::Lines),
            crate::types::observability::ProjectProbeKind::Traces => {
                matches!(self, Self::Spans | Self::MaxDurationMs)
            },
        }
    }
}

fn check_analyst_name(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > ANALYST_NAME_BYTES_MAX {
        return Err("must be 1..=64 bytes");
    }
    let is_word = |word: &str| {
        !word.is_empty()
            && word.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    if !value.split(['.', '_', '-']).all(is_word) {
        return Err("must be lowercase alphanumeric words joined by '.', '_' or '-'");
    }
    Ok(())
}

fn check_analysis_harness(value: &str) -> Result<(), &'static str> {
    if !value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        || value.len() > ANALYSIS_HARNESS_BYTES_MAX
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err("must be a lowercase word of 1..=32 bytes");
    }
    Ok(())
}

fn check_analysis_model(value: &str) -> Result<(), &'static str> {
    if !value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        || value.len() > ANALYSIS_MODEL_BYTES_MAX
        || !value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-' | b'[' | b']')
        })
    {
        return Err("must be a model name of 1..=64 bytes");
    }
    Ok(())
}

fn check_analyst_prose(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > ANALYST_PROSE_BYTES_MAX {
        return Err("must be 1..=2048 bytes");
    }
    if value.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
        return Err("must not contain control characters");
    }
    Ok(())
}

fn check_analyst_series(value: &str) -> Result<(), &'static str> {
    if value.len() > ANALYST_SERIES_BYTES_MAX {
        return Err("must be at most 2048 bytes");
    }
    if value.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
        return Err("must not contain control characters");
    }
    Ok(())
}

crate::types::diesel_macros::validated_text_domain!(
    AnalystName as "analyst_name" over AnalystName,
    check: check_analyst_name
);
crate::types::diesel_macros::validated_text_domain!(
    AnalysisHarness as "analysis_harness" over AnalysisHarness,
    check: check_analysis_harness
);
crate::types::diesel_macros::validated_text_domain!(
    AnalysisModel as "analysis_model" over AnalysisModel,
    check: check_analysis_model
);
crate::types::diesel_macros::validated_text_domain!(
    AnalystProse as "analyst_prose" over AnalystProse,
    check: check_analyst_prose
);
crate::types::diesel_macros::validated_text_domain!(
    AnalystSeries as "analyst_series" over AnalystSeries,
    check: check_analyst_series
);

#[cfg(test)]
mod tests {
    #[test]
    fn a_measure_belongs_to_one_kind_of_signal() {
        for measure in super::EvidenceMeasure::ALL {
            let kinds = crate::types::observability::ProjectProbeKind::ALL
                .iter()
                .filter(|kind| measure.measures(**kind))
                .count();
            assert_eq!(kinds, 1, "{measure:?}");
        }
    }

    #[test]
    fn names_are_words() {
        for good in ["homelab", "homelab-2", "a.b_c"] {
            assert!(super::AnalystName::try_from(good).is_ok(), "{good}");
        }
        for bad in ["", "-a", "a-", "a--b", "Upper", "a b"] {
            assert!(super::AnalystName::try_from(bad).is_err(), "{bad}");
        }
        for good in ["claude-opus-5-5", "claude-sonnet-5-5[1m]", "gpt-5.5"] {
            assert!(super::AnalysisModel::try_from(good).is_ok(), "{good}");
        }
        for bad in ["", "[1m]", "a b", "sk\n"] {
            assert!(super::AnalysisModel::try_from(bad).is_err(), "{bad:?}");
        }
        for good in ["claude", "anthropic", "openai"] {
            assert!(super::AnalysisHarness::try_from(good).is_ok(), "{good}");
        }
        for bad in ["", "Claude Code", "OpenAI", "api_key", "-anthropic"] {
            assert!(super::AnalysisHarness::try_from(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn prose_holds_lines_but_no_control_characters() {
        assert!(super::AnalystProse::try_from("one\n\ttwo").is_ok());
        assert!(super::AnalystProse::try_from("bell\u{7}").is_err());
        assert!(super::AnalystProse::try_from("x".repeat(2_049)).is_err());
        assert!(super::AnalystSeries::try_from("").is_ok());
        assert!(super::AnalystSeries::try_from("a\nb").is_err());
    }
}

pub const BRIEF_BYTES_MAX: usize = 8_192;
pub const URL_BYTES_MAX: usize = 2_048;
crate::types::diesel_macros::sql_enum! {
    pub SolutionLevel as crate::schema::sql_types::SuggestionLevel, "suggestion_level" {
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

fn check_brief(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > BRIEF_BYTES_MAX {
        return Err("must be 1..=8192 bytes");
    }
    if value.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
        return Err("must not contain control characters");
    }
    Ok(())
}

fn has_host(value: &str, scheme: &str) -> bool {
    value
        .strip_prefix(scheme)
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .is_some_and(|host| !host.is_empty())
}

fn check_issue_url(value: &str) -> Result<(), &'static str> {
    if value.len() > URL_BYTES_MAX {
        return Err("must be at most 2048 bytes");
    }
    if !has_host(value, "https://") && !has_host(value, "http://") {
        return Err("must be an http(s) address");
    }
    if value.chars().any(|found| found.is_whitespace() || found.is_control()) {
        return Err("must not contain spaces");
    }
    Ok(())
}

crate::types::diesel_macros::validated_text_domain!(
    SolutionBrief as "loop_text" over LoopText,
    check: check_brief
);
crate::types::diesel_macros::validated_text_domain!(
    GithubIssueUrl as "github_issue_url" over GithubIssueUrl,
    check: check_issue_url
);
