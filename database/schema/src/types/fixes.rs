pub const RUNNING_VERSION_DIGITS_MIN: usize = 7;

const _: () = assert!(RUNNING_VERSION_DIGITS_MIN <= crate::types::commit::COMMIT_DIGITS);

crate::types::diesel_macros::sql_enum! {
    pub FixWatchState as crate::schema::sql_types::FixWatchState, "fix_watch_state" {
        Waiting => "waiting",
        Watching => "watching",
        Judged => "judged",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub FixVerdict as crate::schema::sql_types::FixVerdict, "fix_verdict" {
        Fixed => "fixed",
        NotFixed => "not_fixed",
        Worse => "worse",
        CantTell => "cant_tell",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub FixStage as crate::schema::sql_types::FixStage, "fix_stage" {
        Before => "before",
        Waiting => "waiting",
        BeforeDeploy => "before_deploy",
        Soon => "soon",
        Hour => "hour",
        Last => "last",
        Asked => "asked",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub FixReadOutcome as crate::schema::sql_types::FixReadOutcome, "fix_read_outcome" {
        Found => "found",
        Quiet => "quiet",
        Unreadable => "unreadable",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub FixEventKind as crate::schema::sql_types::FixEventKind, "fix_event_kind" {
        Merged => "merged",
        Deployed => "deployed",
        DeployedAgain => "deployed_again",
        RolledBack => "rolled_back",
        Stuck => "stuck",
        Checked => "checked",
        Judged => "judged",
        Overruled => "overruled",
        Commented => "commented",
        Reopened => "reopened",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub MetricGoal as crate::schema::sql_types::MetricGoal, "metric_goal" {
        Lower => "lower",
        Higher => "higher",
    }
}

crate::types::diesel_macros::validated_text_domain!(
    RunningVersion as "running_version" over RunningVersion,
    check: check_running_version
);

fn check_running_version(value: &str) -> Result<(), &'static str> {
    let digits = RUNNING_VERSION_DIGITS_MIN..=crate::types::commit::COMMIT_DIGITS;
    let is_hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    if !digits.contains(&value.len()) || !value.bytes().all(is_hex) {
        return Err("must be 7..=40 lowercase hex digits");
    }
    Ok(())
}

impl From<crate::types::Commit> for RunningVersion {
    fn from(commit: crate::types::Commit) -> Self {
        Self::try_from(commit.to_string())
            .unwrap_or_else(|_| unreachable!("a commit is 40 lowercase hex digits"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_running_version_is_a_short_or_a_whole_commit() {
        let is_valid = |text: &str| crate::types::fixes::RunningVersion::try_from(text).is_ok();
        for valid in ["34d5b12", &"a".repeat(40)] {
            assert!(is_valid(valid), "{valid}");
        }
        for invalid in ["34d5b1", "34D5B12", "latest1", "", &"a".repeat(41)] {
            assert!(!is_valid(invalid), "{invalid}");
        }
    }
}
