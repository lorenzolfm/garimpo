#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProjectProbeDispatch {
    Metrics { comparison: sentinel::config::Comparison, threshold: f64 },
    Logs,
    TracesTempo { comparison: sentinel::config::Comparison, threshold: f64 },
    TracesPrometheus { comparison: sentinel::config::Comparison, threshold: f64 },
}

#[derive(Debug, Clone)]
pub struct ProjectProbeTarget {
    pub project_slug: String,
    pub project_repo: sentinel::config::Repo,
    pub probe_name: sentinel::config::ProbeName,
    pub dispatch: ProjectProbeDispatch,
    pub data_source_id: database::types::DataSourceId,
    pub datasource_uid: sentinel::config::DatasourceUid,
    pub query: String,
    pub window_seconds: database::types::observability::ObservabilityWindowSeconds,
    pub severity: sentinel::finding::Severity,
    pub default_subject: String,
}

impl ProjectProbeTarget {
    #[must_use]
    pub const fn is_slow(&self) -> bool {
        match self.dispatch {
            ProjectProbeDispatch::Metrics { .. } => false,
            ProjectProbeDispatch::Logs
            | ProjectProbeDispatch::TracesTempo { .. }
            | ProjectProbeDispatch::TracesPrometheus { .. } => {
                self.window_seconds.window_minutes() >= sentinel::config::SLOW_WINDOW_MINUTES_MIN
            },
        }
    }
}

#[derive(Debug, Default)]
pub struct LoadedProjectProbes {
    pub probes: Vec<ProjectProbeTarget>,
    pub repos: Vec<sentinel::config::Repo>,
    pub failures: Vec<(sentinel::config::ProbeName, String)>,
    pub connections: Vec<database::queries::data_sources::SealedConnection>,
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

fn resolve_threshold(
    threshold: Option<database::types::observability::ProbeThreshold>,
) -> (sentinel::config::Comparison, f64) {
    match threshold {
        Some(value) => (map_comparison(value.comparator()), value.value()),
        None => (sentinel::config::Comparison::Above, 0.0),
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
        let execution = row.probe.execution();
        let datasource_uid = sentinel::config::DatasourceUid::parse(row.feed.feed.uid.as_str())
            .unwrap_or_else(|error| {
                unreachable!("DataSourceFeedUid is a valid DatasourceUid: {error}")
            });
        let dispatch = match execution {
            database::types::observability::ProbeExecutionSpec::Metrics { threshold } => {
                let (comparison, threshold) = resolve_threshold(threshold);
                ProjectProbeDispatch::Metrics { comparison, threshold }
            },
            database::types::observability::ProbeExecutionSpec::Logs => ProjectProbeDispatch::Logs,
            database::types::observability::ProbeExecutionSpec::Traces {
                feed: database::types::observability::TraceProbeFeed::Tempo,
                threshold,
            } => {
                let (comparison, threshold) = resolve_threshold(threshold);
                ProjectProbeDispatch::TracesTempo { comparison, threshold }
            },
            database::types::observability::ProbeExecutionSpec::Traces {
                feed: database::types::observability::TraceProbeFeed::Prometheus,
                threshold,
            } => {
                let (comparison, threshold) = resolve_threshold(threshold);
                ProjectProbeDispatch::TracesPrometheus { comparison, threshold }
            },
        };
        let is_traces = matches!(
            dispatch,
            ProjectProbeDispatch::TracesTempo { .. }
                | ProjectProbeDispatch::TracesPrometheus { .. }
        );
        let default_subject = row
            .observability
            .as_ref()
            .and_then(|scope| {
                if is_traces {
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
            dispatch,
            data_source_id: row.feed.source.id,
            datasource_uid,
            query: row.probe.query.into_string(),
            window_seconds: row.probe.window_seconds,
            severity: map_severity(row.probe.severity),
            default_subject,
        });
    }
    let used: std::collections::BTreeSet<database::types::DataSourceId> =
        loaded.probes.iter().map(|probe| probe.data_source_id).collect();
    if !used.is_empty() {
        let ids: Vec<database::types::DataSourceId> = used.into_iter().collect();
        loaded.connections =
            database::queries::data_sources::list_sealed_connections(connection, &ids).await?;
        assert_eq!(loaded.connections.len(), ids.len());
    }
    Ok(loaded)
}
