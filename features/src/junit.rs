pub use artifacts::junit::JunitFailureKind;
pub use artifacts::junit::JunitTestReport;

pub const GITHUB_CHECK_FAILING_TESTS_MAX: usize = 10;

pub(crate) fn parse_junit_artifact(
    relative_path: &str,
    payload: &[u8],
) -> artifacts::junit::JunitTestReport {
    artifacts::junit::parse_junit_xml(payload).unwrap_or_else(|error| {
        tracing::warn!(relative_path, %error, "recording an unparseable JUnit report as a warning");
        let mut fallback = artifacts::junit::JunitTestReport::default();
        fallback.push_warning(&format!("Could not parse JUnit report `{relative_path}`: {error}"));
        fallback
    })
}

pub(crate) async fn merge_leased_job_test_report(
    connection: &mut database::WriteConnection<'_>,
    artifact: &database::queries::runs::JobArtifactRow,
    mut incoming: artifacts::junit::JunitTestReport,
) -> Result<(), database::Error> {
    assert_eq!(artifact.kind, database::types::ArtifactKind::JunitReport);
    if incoming.is_empty() {
        return Ok(());
    }
    incoming.set_artifact_public_id(&artifact.public_id.to_string());
    let job_id = artifact.job_id;
    let attempt = database::queries::ci_runs::get_job_current_attempt(connection, job_id).await?;
    let mut combined = database::queries::ci_runs::get_job_test_report(connection, job_id, attempt)
        .await?
        .as_ref()
        .and_then(|stored| decode_test_report(job_id, attempt, stored))
        .unwrap_or_default();
    combined.merge_from(incoming);
    let report_json = serde_json::to_value(&combined)
        .unwrap_or_else(|error| unreachable!("JunitTestReport serializes to JSON: {error}"));
    database::queries::ci_runs::upsert_job_test_report(connection, job_id, attempt, &report_json)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum GetJobTestReportOutcome {
    Found(Box<artifacts::junit::JunitTestReport>),
    NotFound,
}

pub async fn get_job_test_report(
    pool: &database::Pool,
    job_id: database::types::JobId,
    attempt: database::types::NonNegativeSmallint,
) -> Result<GetJobTestReportOutcome, database::Error> {
    let stored = pool
        .read(async move |connection| {
            database::queries::ci_runs::get_job_test_report(connection, job_id, attempt).await
        })
        .await?;
    Ok(match stored.as_ref().and_then(|stored| decode_test_report(job_id, attempt, stored)) {
        Some(report) => GetJobTestReportOutcome::Found(Box::new(report)),
        None => GetJobTestReportOutcome::NotFound,
    })
}

pub(crate) fn decode_test_report(
    job_id: database::types::JobId,
    attempt: database::types::NonNegativeSmallint,
    stored: &serde_json::Value,
) -> Option<artifacts::junit::JunitTestReport> {
    <artifacts::junit::JunitTestReport as serde::Deserialize>::deserialize(stored)
        .inspect_err(|error| {
            tracing::warn!(
                job_id = *job_id,
                attempt = *attempt,
                %error,
                "stored job_test_reports JSON could not be deserialized"
            );
        })
        .ok()
}
