pub const LOOP_NAME_BYTES_MAX: usize = 80;
pub const LOOP_TEXT_BYTES_MAX: usize = 8_192;
pub const URL_BYTES_MAX: usize = 2_048;
pub const RUNS_PER_WEEK_MAX: i16 = 35;
pub const TOKENS_PER_WEEK_MIN: i64 = 100_000;
pub const TOKENS_PER_WEEK_MAX: i64 = 100_000_000;

crate::types::ci::sql_enum! {
    pub LoopCadence as crate::schema::sql_types::LoopCadence, "loop_cadence" {
        Manual => "manual",
        Daily => "daily",
        Weekly => "weekly",
    }
}

crate::types::ci::sql_enum! {
    pub ContextKind as crate::schema::sql_types::ContextKind, "context_kind" {
        Link => "link",
        Note => "note",
        Instruction => "instruction",
        DesignSystem => "design_system",
    }
}

crate::types::ci::sql_enum! {
    pub SuggestionState as crate::schema::sql_types::SuggestionState, "suggestion_state" {
        New => "new",
        Started => "started",
        InProgress => "in_progress",
        ReadyForReview => "ready_for_review",
        Merged => "merged",
        Closed => "closed",
        Reflected => "reflected",
        Dismissed => "dismissed",
    }
}

impl SuggestionState {
    pub const TRACKED: [Self; 3] = [Self::Started, Self::InProgress, Self::ReadyForReview];

    #[must_use]
    pub const fn is_tracked(self) -> bool {
        matches!(self, Self::Started | Self::InProgress | Self::ReadyForReview)
    }

    #[must_use]
    pub const fn awaits_reflection(self) -> bool {
        matches!(self, Self::Merged | Self::Closed)
    }
}

crate::types::ci::sql_enum! {
    pub SuggestionLevel as crate::schema::sql_types::SuggestionLevel, "suggestion_level" {
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

crate::types::ci::sql_enum! {
    pub SuggestionOutcome as crate::schema::sql_types::SuggestionOutcome, "suggestion_outcome" {
        Worked => "worked",
        DidNotWork => "did_not_work",
        Unclear => "unclear",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopRead {
    Runs,
    JobLogs,
    Tests,
    Signals,
    Insights,
}

impl LoopRead {
    pub const ALL: [Self; 5] =
        [Self::Runs, Self::JobLogs, Self::Tests, Self::Signals, Self::Insights];
}

fn check_loop_name(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > LOOP_NAME_BYTES_MAX {
        return Err("must be 1..=80 bytes");
    }
    if value.starts_with(' ') || value.ends_with(' ') {
        return Err("must not start or end with a space");
    }
    if value.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
        return Err("must be one line without control characters");
    }
    Ok(())
}

fn check_loop_text(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > LOOP_TEXT_BYTES_MAX {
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

fn check_context_url(value: &str) -> Result<(), &'static str> {
    if value.len() > URL_BYTES_MAX {
        return Err("must be at most 2048 bytes");
    }
    if !has_host(value, "https://") {
        return Err("must be an https:// address");
    }
    if value.chars().any(|found| found.is_whitespace() || found.is_control()) {
        return Err("must not contain spaces");
    }
    Ok(())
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

crate::types::domain_text::validated_text_domain!(
    LoopName as "loop_name" over LoopName,
    check: check_loop_name
);
crate::types::domain_text::validated_text_domain!(
    LoopText as "loop_text" over LoopText,
    check: check_loop_text
);
crate::types::domain_text::validated_text_domain!(
    ContextUrl as "context_url" over ContextUrl,
    check: check_context_url
);
crate::types::domain_text::validated_text_domain!(
    GithubIssueUrl as "github_issue_url" over GithubIssueUrl,
    check: check_issue_url
);

#[cfg(test)]
mod tests {
    #[test]
    fn a_context_link_is_an_https_address() {
        for good in ["https://a.example", "https://a.example/b?c#d", "https://a?b"] {
            assert!(super::ContextUrl::try_from(good).is_ok(), "{good}");
        }
        for bad in ["", "http://a.example", "https://", "https:///a", "javascript:alert(1)"] {
            assert!(super::ContextUrl::try_from(bad).is_err(), "{bad}");
        }
        assert!(super::ContextUrl::try_from("https://a.example/b c").is_err());
        assert!(super::GithubIssueUrl::try_from("http://127.0.0.1/issues/1").is_ok());
    }

    #[test]
    fn a_name_is_one_trimmed_line() {
        assert!(super::LoopName::try_from("Trustworthy tests").is_ok());
        for bad in ["", " a", "a ", "a\nb"] {
            assert!(super::LoopName::try_from(bad).is_err(), "{bad:?}");
        }
        assert!(super::LoopName::try_from("a".repeat(81)).is_err());
    }
}
