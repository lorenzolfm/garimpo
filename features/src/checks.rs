pub const ERROR_BYTES_MAX: usize = 4_096;
pub const FAILED_PROBES_MAX: usize = 50;
pub const STEPS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(500).unwrap();

const PROBE_ERROR_CHARS_MAX: usize = 500;

pub type SourceCheck = database::queries::source_checks::SourceCheck;
pub type Success = database::queries::source_checks::Success;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FailedProbe {
    pub probe: String,
    pub error: String,
}

impl FailedProbe {
    #[must_use]
    pub fn new(probe: &sentinel::config::ProbeName, error: &str) -> Self {
        let error = error.trim().chars().take(PROBE_ERROR_CHARS_MAX).collect();
        Self { probe: probe.as_str().to_owned(), error }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decided {
    Suggested,
    Started,
    Kept,
    Held,
}

impl Decided {
    const fn of(action: &database::queries::sentinel::SentinelAction) -> Self {
        match action.status {
            database::types::sentinel::SentinelActionStatus::Suggested => Self::Suggested,
            database::types::sentinel::SentinelActionStatus::Enqueued
            | database::types::sentinel::SentinelActionStatus::Succeeded => Self::Started,
            database::types::sentinel::SentinelActionStatus::Recorded
            | database::types::sentinel::SentinelActionStatus::Failed
            | database::types::sentinel::SentinelActionStatus::Withdrawn => match action.kind {
                database::types::sentinel::SentinelActionKind::Keep => Self::Kept,
                _ => Self::Held,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Step {
    pub fingerprint: String,
    pub decided: Decided,
    pub reason: Option<String>,
    pub issue_url: Option<String>,
}

impl Step {
    fn of(action: &database::queries::sentinel::SentinelAction) -> Self {
        Self {
            fingerprint: action.fingerprint.as_str().to_owned(),
            decided: Decided::of(action),
            reason: action.reason.as_ref().map(|reason| (**reason).to_owned()),
            issue_url: action.issue_url.as_ref().map(|url| (**url).to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SweepReport {
    pub findings_observed: u32,
    pub probe_failures: u32,
    pub failed_probes: Vec<FailedProbe>,
    pub tally: sentinel::triage::Tally,
    pub steps_total: u32,
    pub steps: Vec<Step>,
}

impl SweepReport {
    #[must_use]
    pub fn of(summary: &crate::sentinel::SweepSummary) -> Self {
        let crate::sentinel::SweepSummary {
            findings_observed,
            probe_failures,
            failed_probes,
            tally,
            actions,
            ..
        } = summary;
        Self {
            findings_observed: *findings_observed,
            probe_failures: *probe_failures,
            failed_probes: failed_probes.iter().take(FAILED_PROBES_MAX).cloned().collect(),
            tally: *tally,
            steps_total: u32::try_from(actions.len()).unwrap_or(u32::MAX),
            steps: actions.iter().take(usize::from(STEPS_MAX.get())).map(Step::of).collect(),
        }
    }

    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self)
            .unwrap_or_else(|error| unreachable!("SweepReport always serializes: {error}"))
    }

    fn from_json(stored: serde_json::Value) -> Option<Self> {
        match serde_json::from_value(stored) {
            Ok(report) => Some(report),
            Err(error) => {
                tracing::error!(%error, "the stored report of the last sweep can't be read");
                None
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastSweep {
    pub report: SweepReport,
    pub titles: std::collections::BTreeMap<String, String>,
}

pub(crate) async fn last_sweep(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Option<LastSweep>, database::Error> {
    let stored = database::queries::source_checks::sentinel_report(connection).await?;
    let Some(report) = stored.and_then(SweepReport::from_json) else {
        return Ok(None);
    };
    let fingerprints: Vec<_> = report
        .steps
        .iter()
        .filter_map(|step| step.fingerprint.parse().ok())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let titles =
        database::queries::sentinel::findings_by_fingerprint(connection, &fingerprints, STEPS_MAX)
            .await?
            .into_iter()
            .map(|row| (row.fingerprint.as_str().to_owned(), row.title.as_str().to_owned()))
            .collect();
    Ok(Some(LastSweep { report, titles }))
}

fn bounded(error: &str) -> database::types::NonEmptyText {
    let error = error.trim();
    let end = error.floor_char_boundary(ERROR_BYTES_MAX);
    crate::sentinel::non_empty(error[..end].trim_end())
        .or_else(|| crate::sentinel::non_empty("it gave no reason"))
        .unwrap_or_else(|| unreachable!("the fallback has text"))
}

pub async fn list(pool: &database::Pool) -> Result<Vec<SourceCheck>, database::Error> {
    let checks = pool
        .read(async |connection| database::queries::source_checks::list(connection).await)
        .await?;
    assert!(
        checks.windows(2).all(|pair| matches!(pair, [left, right] if left.source != right.source))
    );
    for check in &checks {
        assert!(check.checked_at.is_some() || check.failure.is_some());
    }
    Ok(checks)
}

pub async fn worked(pool: &database::Pool, success: Success) {
    let source = success.source();
    let recorded = pool
        .write(async move |connection| {
            database::queries::source_checks::record_success(connection, &success).await
        })
        .await;
    if let Err(error) = recorded {
        tracing::warn!(?source, %error, "couldn't record that a source was checked");
    }
}

pub async fn failed(
    pool: &database::Pool,
    source: database::types::inbox::CheckSource,
    error: &str,
) {
    let error = bounded(error);
    let recorded = pool
        .write(async move |connection| {
            database::queries::source_checks::record_failure(connection, source, &error).await
        })
        .await;
    if let Err(error) = recorded {
        tracing::warn!(?source, %error, "couldn't record that a source failed");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_error_is_cut_at_a_character_and_an_empty_one_still_says_something() {
        let long = "é".repeat(super::ERROR_BYTES_MAX);
        let cut = super::bounded(&long);
        assert_eq!(cut.len(), super::ERROR_BYTES_MAX);
        assert!(long.starts_with(&*cut));
        assert_eq!(&*super::bounded(" \n "), "it gave no reason");
    }

    #[tokio::test]
    async fn a_failing_source_keeps_its_last_good_check_and_since_when_it_fails() {
        let database = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
        let connections = std::num::NonZeroU16::new(2).unwrap();
        let pool = &database::testing::pool(database.url(), connections, wait).unwrap();
        let source = database::types::inbox::CheckSource::Insights;
        let read = async || {
            let checks = pool
                .read(async |connection| database::queries::source_checks::list(connection).await)
                .await
                .unwrap();
            checks.into_iter().next()
        };
        assert_eq!(read().await, None);

        super::worked(pool, super::Success::Insights).await;
        let first = read().await.unwrap();
        assert_eq!(first.failure, None);
        super::failed(pool, source, "Grafana timed out").await;
        let failing = read().await.unwrap();
        assert_eq!(failing.checked_at, first.checked_at);
        super::failed(pool, source, "Grafana said no").await;
        let still = read().await.unwrap();
        let (before, after) = (failing.failure.unwrap(), still.failure.unwrap());
        assert_eq!(before.since, after.since);
        assert_eq!(&*after.error, "Grafana said no");

        super::worked(pool, super::Success::Insights).await;
        let last = read().await.unwrap();
        assert_eq!(last.failure, None);
        assert!(last.checked_at > first.checked_at);
    }
}
