#[derive(Debug, Clone)]
pub struct ProjectProbeTarget {
    pub project_slug: String,
    pub project_repo: sentinel::config::Repo,
    pub probe_name: sentinel::config::ProbeName,
    pub kind: database::types::observability::ProjectProbeKind,
    pub datasource_uid: sentinel::config::DatasourceUid,
    pub query: String,
    pub comparison: sentinel::config::Comparison,
    pub threshold: f64,
    pub window_seconds: u32,
    pub severity: sentinel::finding::Severity,
    pub default_subject: String,
}

#[derive(Debug, Default)]
pub struct LoadedProjectProbes {
    pub probes: Vec<ProjectProbeTarget>,
    pub repos: Vec<sentinel::config::Repo>,
    pub failures: Vec<(sentinel::config::ProbeName, String)>,
}

#[must_use]
pub const fn map_severity(
    severity: database::types::observability::ProjectProbeSeverity,
) -> sentinel::finding::Severity {
    match severity {
        database::types::observability::ProjectProbeSeverity::Info => {
            sentinel::finding::Severity::Info
        },
        database::types::observability::ProjectProbeSeverity::Warning => {
            sentinel::finding::Severity::Warning
        },
        database::types::observability::ProjectProbeSeverity::High
        | database::types::observability::ProjectProbeSeverity::Critical => {
            sentinel::finding::Severity::Critical
        },
    }
}

#[must_use]
pub const fn map_comparison(
    comparator: database::types::observability::ProbeThresholdComparator,
) -> sentinel::config::Comparison {
    match comparator {
        database::types::observability::ProbeThresholdComparator::Gt => {
            sentinel::config::Comparison::Above
        },
        database::types::observability::ProbeThresholdComparator::Gte => {
            sentinel::config::Comparison::AtLeast
        },
        database::types::observability::ProbeThresholdComparator::Lt => {
            sentinel::config::Comparison::Below
        },
        database::types::observability::ProbeThresholdComparator::Lte => {
            sentinel::config::Comparison::AtMost
        },
    }
}

pub async fn load_active_probes_in_tx(
    connection: &mut database::ReadConnection<'_>,
) -> Result<LoadedProjectProbes, database::Error> {
    let rows = database::queries::observability::list_active_project_probes(connection).await?;
    let mut loaded = LoadedProjectProbes::default();
    for row in rows {
        let repo_text = format!("{}/{}", row.github_owner.as_str(), row.github_repo.as_str());
        let Ok(project_repo) = sentinel::config::Repo::parse(&repo_text) else {
            if let Ok(probe_name) = sentinel::config::ProbeName::parse(row.probe.name.as_str()) {
                loaded.failures.push((
                    probe_name,
                    format!(
                        "invalid repository {repo_text} for project {}",
                        row.project_slug.as_str()
                    ),
                ));
            }
            continue;
        };
        let probe_name = sentinel::config::ProbeName::parse(row.probe.name.as_str())
            .unwrap_or_else(|error| {
                unreachable!("SentinelProbeName matches sentinel::ProbeName: {error}")
            });
        let datasource_uid =
            sentinel::config::DatasourceUid::parse(row.probe.datasource_uid.as_str())
                .unwrap_or_else(|error| {
                    unreachable!("ObservabilityDatasourceUid is a valid DatasourceUid: {error}")
                });
        let (comparison, threshold) = match row.probe.threshold() {
            Some(t) => (map_comparison(t.comparator()), t.value()),
            None => (sentinel::config::Comparison::Above, 0.0),
        };
        let window_seconds = u32::try_from(row.probe.window_seconds.get())
            .unwrap_or_else(|_| unreachable!("ObservabilityWindowSeconds is positive"));
        let default_subject = row
            .observability
            .as_ref()
            .and_then(|scope| {
                if row.probe.kind == database::types::observability::ProjectProbeKind::Traces {
                    scope.tempo_service.as_ref().map(|svc| svc.as_str().to_owned())
                } else {
                    scope.service_names_list().first().map(|svc| svc.as_str().to_owned())
                }
            })
            .unwrap_or_else(|| row.project_slug.as_str().to_owned());

        loaded.repos.push(project_repo.clone());
        loaded.probes.push(ProjectProbeTarget {
            project_slug: row.project_slug.into_string(),
            project_repo,
            probe_name,
            kind: row.probe.kind,
            datasource_uid,
            query: row.probe.query.into_string(),
            comparison,
            threshold,
            window_seconds,
            severity: map_severity(row.probe.severity),
            default_subject,
        });
    }
    Ok(loaded)
}

pub async fn load_active_probes(pool: &database::Pool) -> Result<LoadedProjectProbes, String> {
    pool.read(async move |connection| load_active_probes_in_tx(connection).await)
        .await
        .map_err(|error| error.to_string())
}
