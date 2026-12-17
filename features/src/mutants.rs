pub enum Scope {
    Project(database::types::ProjectId),
    Run(database::types::RunId),
}

pub async fn list_jobs(
    pool: &database::Pool,
    scope: Scope,
) -> Result<Vec<database::queries::runs::JobRow>, database::Error> {
    pool.read(async move |connection| match scope {
        Scope::Project(id) => database::queries::runs::latest_mutation_jobs(connection, id).await,
        Scope::Run(id) => {
            let mut jobs = database::queries::runs::list_jobs_for_run(connection, id).await?;
            jobs.retain(|job| {
                job.kind == database::types::JobKind::Mutation && job.state.is_terminal()
            });
            Ok(jobs)
        },
    })
    .await
}

pub struct Report {
    pub current: artifacts::mutants::MutationReport,
    pub total: Option<u64>,
    pub previous_run_id: Option<database::types::RunId>,
    pub newly_missed: std::collections::BTreeSet<artifacts::mutants::MutantKey>,
}

async fn load_report(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::runs::JobRow,
) -> Result<Option<artifacts::mutants::MutationReport>, database::Error> {
    let artifacts = database::queries::fuzz::list_artifacts_for_jobs(connection, &[job.id]).await?;
    let Some(artifact) = artifacts.iter().find(|row| {
        row.kind == database::types::ArtifactKind::MutationReport
            && row.relative_path.ends_with("/report.json")
    }) else {
        return Ok(None);
    };
    let Some(bytes) =
        database::queries::runs::get_artifact_with_payload(connection, artifact.public_id)
            .await?
            .and_then(|row| row.payload)
    else {
        return Ok(None);
    };
    let Ok(report) = serde_json::from_slice::<artifacts::mutants::MutationReport>(&bytes) else {
        return Ok(None);
    };
    Ok((report.missed_mutants.len() <= artifacts::mutants::OUTCOMES_MAX).then_some(report))
}

#[must_use]
pub enum GetReportOutcome {
    Found(Report),
    Unavailable,
}

pub async fn get_report(
    pool: &database::Pool,
    job_id: database::types::JobId,
) -> Result<GetReportOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(job) = database::queries::fuzz::get_job_by_id(connection, job_id).await? else {
            return Ok(GetReportOutcome::Unavailable);
        };
        if job.kind != database::types::JobKind::Mutation || !job.state.is_terminal() {
            return Ok(GetReportOutcome::Unavailable);
        }
        let Some(current) = load_report(connection, &job).await? else {
            return Ok(GetReportOutcome::Unavailable);
        };
        let Some(run) = database::queries::fuzz::get_run_by_id(connection, job.run_id).await?
        else {
            return Ok(GetReportOutcome::Unavailable);
        };
        let total = job.summary_json["total"].as_u64();
        let mut newly_missed = std::collections::BTreeSet::new();
        let mut previous_run_id = None;
        if let Some(previous) =
            database::queries::runs::previous_mutation_job(connection, run.project_id, &job).await?
            && let Some(report) = load_report(connection, &previous).await?
        {
            previous_run_id = Some(previous.run_id);
            newly_missed.extend(
                artifacts::mutants::diff_reports(&report, &current)
                    .newly_missed
                    .iter()
                    .map(artifacts::mutants::SurvivingMutant::key),
            );
        }
        Ok(GetReportOutcome::Found(Report { current, total, previous_run_id, newly_missed }))
    })
    .await
}
