pub use artifacts::junit::{
    JunitFailureKind, JunitSuiteSummary, JunitTestFailure, JunitTestReport,
};

pub const GITHUB_CHECK_FAILING_TESTS_MAX: usize = 10;

pub async fn ingest_junit_artifact(
    pool: &database::Pool,
    job_id: database::types::JobId,
    attempt: database::types::NonNegativeSmallint,
    relative_path: &str,
    artifact_public_id: &str,
    payload: &[u8],
) -> Result<(), database::Error> {
    let parsed = match artifacts::junit::parse_junit_xml(payload, Some(artifact_public_id)) {
        Ok(report) => report,
        Err(error) => {
            tracing::warn!(
                job_id = *job_id,
                attempt = *attempt,
                relative_path,
                %error,
                "failed to parse JUnit XML artifact; recording non-fatal warning"
            );
            let mut fallback = artifacts::junit::JunitTestReport::default();
            fallback
                .push_warning(&format!("Could not parse JUnit report `{relative_path}`: {error}"));
            fallback
        },
    };
    merge_job_test_report(pool, job_id, attempt, parsed).await
}

pub async fn merge_job_test_report(
    pool: &database::Pool,
    job_id: database::types::JobId,
    attempt: database::types::NonNegativeSmallint,
    incoming: artifacts::junit::JunitTestReport,
) -> Result<(), database::Error> {
    if incoming.is_empty() {
        return Ok(());
    }
    pool.write(async move |connection| {
        let existing_json =
            database::queries::ci_runs::get_job_test_report_for_update(connection, job_id, attempt)
                .await?;
        let mut combined = existing_json
            .and_then(|value| {
                serde_json::from_value::<artifacts::junit::JunitTestReport>(value).ok()
            })
            .unwrap_or_default();
        combined.merge_from(incoming.clone());
        let report_json = serde_json::to_value(&combined).unwrap_or_else(|error| {
            unreachable!("JunitTestReport serializes to JSON object: {error}")
        });
        let input = database::queries::ci_runs::UpsertJobTestReport {
            job_id,
            attempt,
            report_json,
            passed_count: saturating_non_negative_i32(combined.passed),
            failed_count: saturating_non_negative_i32(combined.failed),
            errored_count: saturating_non_negative_i32(combined.errored),
            skipped_count: saturating_non_negative_i32(combined.skipped),
        };
        database::queries::ci_runs::upsert_job_test_report(connection, &input).await
    })
    .await
}

pub async fn get_job_test_report(
    pool: &database::Pool,
    job_id: database::types::JobId,
    attempt: database::types::NonNegativeSmallint,
) -> Result<Option<artifacts::junit::JunitTestReport>, database::Error> {
    let raw = pool
        .read(async move |connection| {
            database::queries::ci_runs::get_job_test_report(connection, job_id, attempt).await
        })
        .await?;
    let Some(value) = raw else {
        return Ok(None);
    };
    match serde_json::from_value::<artifacts::junit::JunitTestReport>(value) {
        Ok(report) if !report.is_empty() => Ok(Some(report)),
        Ok(_) => Ok(None),
        Err(error) => {
            tracing::warn!(
                job_id = *job_id,
                attempt = *attempt,
                %error,
                "stored job_test_reports JSON could not be deserialized"
            );
            Ok(None)
        },
    }
}

pub(crate) fn extract_attempt_from_metadata(
    metadata_json: &serde_json::Value,
) -> Option<database::types::NonNegativeSmallint> {
    let raw = metadata_json.get("attempt")?.as_u64()?;
    let value = i16::try_from(raw).ok()?;
    database::types::NonNegativeSmallint::try_from(value).ok()
}

fn saturating_non_negative_i32(value: u32) -> database::types::NonNegativeInteger {
    let clamped = i32::try_from(value).unwrap_or(i32::MAX);
    database::types::NonNegativeInteger::try_from(clamped)
        .unwrap_or_else(|_| unreachable!("clamped u32 is non-negative i32"))
}
