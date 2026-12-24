pub const FINGERPRINT_HEX_LEN: usize = 16;
pub const PROBE_NAME_LEN_MAX: usize = 64;
pub const SUBJECT_CHARS_MAX: usize = 128;
pub const TITLE_CHARS_MAX: usize = 120;
pub const REPO_OWNER_LEN_MAX: usize = 39;
pub const REPO_NAME_LEN_MAX: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SentinelValueError(&'static str);

impl std::fmt::Display for SentinelValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for SentinelValueError {}

crate::types::ci::sql_enum! {
    pub SentinelProbeKind as crate::schema::sql_types::SentinelProbeKind, "sentinel_probe_kind" {
        Metric => "metric",
        Logs => "logs",
        Alert => "alert",
        Failures => "failures",
        Mutants => "mutants",
        Crash => "crash",
        Traces => "traces",
        Flaky => "flaky",
        Digest => "digest",
    }
}

crate::types::ci::sql_enum! {
    pub SentinelSeverity as crate::schema::sql_types::SentinelSeverity, "sentinel_severity" {
        Info => "info",
        Warning => "warning",
        Critical => "critical",
    }
}

crate::types::ci::sql_enum! {
    pub SentinelFindingState
        as crate::schema::sql_types::SentinelFindingState, "sentinel_finding_state"
    {
        Held => "held",
        Open => "open",
        Quiet => "quiet",
        ClosedCompleted => "closed_completed",
        ClosedNotPlanned => "closed_not_planned",
        Muted => "muted",
    }
}

impl SentinelFindingState {
    #[must_use]
    pub const fn counts_missed_sweeps(self) -> bool {
        match self {
            Self::Held | Self::Open | Self::Quiet | Self::ClosedCompleted => true,
            Self::ClosedNotPlanned | Self::Muted => false,
        }
    }
}

crate::types::ci::sql_enum! {
    pub SentinelActionKind
        as crate::schema::sql_types::SentinelActionKind, "sentinel_action_kind"
    {
        Open => "open",
        Comment => "comment",
        Reopen => "reopen",
        Quiet => "quiet",
        Keep => "keep",
        Hold => "hold",
        FileIssue => "file_issue",
        Mute => "mute",
        Snooze => "snooze",
        Unmute => "unmute",
    }
}

crate::types::ci::sql_enum! {
    pub SentinelActionStatus
        as crate::schema::sql_types::SentinelActionStatus, "sentinel_action_status"
    {
        Recorded => "recorded",
        Enqueued => "enqueued",
        Succeeded => "succeeded",
        Failed => "failed",
        Suggested => "suggested",
        Withdrawn => "withdrawn",
    }
}

crate::types::ci::sql_enum! {
    pub SentinelOutcome as crate::schema::sql_types::SentinelOutcome, "sentinel_outcome" {
        Completed => "completed",
        NotPlanned => "not_planned",
    }
}

crate::types::ci::sql_enum! {
    pub SentinelChangeStatus
        as crate::schema::sql_types::SentinelChangeStatus, "sentinel_change_status"
    {
        Suggested => "suggested",
        Accepted => "accepted",
        Rejected => "rejected",
        Reverted => "reverted",
        Withdrawn => "withdrawn",
    }
}

macro_rules! sentinel_text_domain {
    ($name:ident as $sql:ty, $validate:ident) => {
        #[derive(
            Debug,
            Clone,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            diesel::expression::AsExpression,
            diesel::deserialize::FromSqlRow,
        )]
        #[diesel(sql_type = $sql)]
        pub struct $name(String);

        impl $name {
            pub fn parse(raw: String) -> Result<Self, SentinelValueError> {
                $validate(&raw)?;
                Ok(Self(raw))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[must_use]
            pub fn into_string(self) -> String {
                self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl std::str::FromStr for $name {
            type Err = SentinelValueError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::parse(text.to_owned())
            }
        }

        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
                    self.0.as_str(),
                    &mut out.reborrow(),
                )
            }
        }

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                Self::parse(text).map_err(Into::into)
            }
        }
    };
}

fn validate_fingerprint(value: &str) -> Result<(), SentinelValueError> {
    if value.len() != FINGERPRINT_HEX_LEN
        || !value.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(SentinelValueError("fingerprint must be 16 lowercase hex characters"));
    }
    Ok(())
}

fn validate_probe_name(value: &str) -> Result<(), SentinelValueError> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > PROBE_NAME_LEN_MAX {
        return Err(SentinelValueError("probe name must be 1..=64 bytes"));
    }
    if !bytes[0].is_ascii_lowercase() {
        return Err(SentinelValueError("probe name must start with a lowercase ASCII letter"));
    }
    if !bytes.iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
    {
        return Err(SentinelValueError("probe name holds only lowercase letters, digits and '-'"));
    }
    Ok(())
}

fn validate_subject(value: &str) -> Result<(), SentinelValueError> {
    if value.is_empty() || value.chars().count() > SUBJECT_CHARS_MAX {
        return Err(SentinelValueError("subject must be 1..=128 characters"));
    }
    if value.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
        return Err(SentinelValueError("subject must not contain control characters"));
    }
    Ok(())
}

fn validate_title(value: &str) -> Result<(), SentinelValueError> {
    if value.is_empty() || value.chars().count() > TITLE_CHARS_MAX {
        return Err(SentinelValueError("title must be 1..=120 characters"));
    }
    if value.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
        return Err(SentinelValueError("title must not contain control characters"));
    }
    Ok(())
}

fn validate_repo(value: &str) -> Result<(), SentinelValueError> {
    let Some((owner, name)) = value.split_once('/') else {
        return Err(SentinelValueError("repo must be owner/name"));
    };
    if name.contains('/') {
        return Err(SentinelValueError("repo must be owner/name"));
    }
    let owner_bytes = owner.as_bytes();
    if owner_bytes.is_empty()
        || owner_bytes.len() > REPO_OWNER_LEN_MAX
        || !owner_bytes[0].is_ascii_alphanumeric()
        || !owner_bytes[owner_bytes.len() - 1].is_ascii_alphanumeric()
        || !owner_bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
    {
        return Err(SentinelValueError("invalid repo owner"));
    }
    let name_bytes = name.as_bytes();
    if name_bytes.is_empty()
        || name_bytes.len() > REPO_NAME_LEN_MAX
        || name == "."
        || name == ".."
        || !name_bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(SentinelValueError("invalid repo name"));
    }
    Ok(())
}

sentinel_text_domain!(
    SentinelFingerprint as crate::schema::sql_types::SentinelFingerprint,
    validate_fingerprint
);
sentinel_text_domain!(
    SentinelProbeName as crate::schema::sql_types::SentinelProbeName,
    validate_probe_name
);
sentinel_text_domain!(
    SentinelSubject as crate::schema::sql_types::SentinelSubject,
    validate_subject
);
sentinel_text_domain!(SentinelTitle as crate::schema::sql_types::SentinelTitle, validate_title);
sentinel_text_domain!(SentinelRepo as crate::schema::sql_types::SentinelRepo, validate_repo);

#[cfg(test)]
mod tests {
    #[test]
    fn sentinel_domain_parsers_validate_bounds_and_syntax() {
        assert!("0123456789abcdef".parse::<crate::types::sentinel::SentinelFingerprint>().is_ok());
        assert!("0123456789ABCDEF".parse::<crate::types::sentinel::SentinelFingerprint>().is_err());
        assert!("short".parse::<crate::types::sentinel::SentinelFingerprint>().is_err());

        assert!("pod-restarts-1".parse::<crate::types::sentinel::SentinelProbeName>().is_ok());
        assert!("1bad".parse::<crate::types::sentinel::SentinelProbeName>().is_err());

        assert!("lorenzolfm/garimpo".parse::<crate::types::sentinel::SentinelRepo>().is_ok());
        assert!("a/b".parse::<crate::types::sentinel::SentinelRepo>().is_ok());
        assert!("invalid".parse::<crate::types::sentinel::SentinelRepo>().is_err());
        assert!("a/b/c".parse::<crate::types::sentinel::SentinelRepo>().is_err());
        assert!("acme-/repo".parse::<crate::types::sentinel::SentinelRepo>().is_err());
        assert!("-acme/repo".parse::<crate::types::sentinel::SentinelRepo>().is_err());
        assert!("acme/.".parse::<crate::types::sentinel::SentinelRepo>().is_err());
        assert!("acme/..".parse::<crate::types::sentinel::SentinelRepo>().is_err());
    }
}
