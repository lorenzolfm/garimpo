#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectLookup {
    Id(database::types::ProjectId),
    Slug(database::types::ProjectSlug),
    PublicId(database::types::Uuidv7),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeLookup {
    PublicId(database::types::Uuidv7),
    Name(database::types::sentinel::SentinelProbeName),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredProjectObservability {
    pub row: database::queries::observability::ProjectObservabilityRow,
    pub effective_loki_selector: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectObservabilityView {
    pub project_id: database::types::ProjectId,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub observability: Option<ConfiguredProjectObservability>,
    pub probes: Vec<database::queries::observability::ProjectProbeWithFeed>,
    pub feeds: Vec<database::queries::data_sources::FeedRef>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum GetProjectObservabilityOutcome {
    Found(Box<ProjectObservabilityView>),
    ProjectNotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetProjectObservabilityRequest {
    pub namespace: database::types::observability::KubernetesNamespace,
    pub service_names: database::types::observability::ObservabilityServiceNames,
    pub loki_selector: Option<database::types::observability::ObservabilityLokiSelector>,
    pub tempo_service: Option<database::types::observability::ObservabilityServiceName>,
    pub enabled: bool,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetProjectObservabilityOutcome {
    Saved {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        observability: Box<database::queries::observability::ProjectObservabilityRow>,
        effective_loki_selector: String,
    },
    ProjectNotFound,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpsertProjectProbeRequest {
    pub probe_public_id: Option<database::types::Uuidv7>,
    pub name: database::types::sentinel::SentinelProbeName,
    pub feed: FeedChoice,
    pub draft: ProbeDraft,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedChoice {
    PublicId(database::types::Uuidv7),
    Default,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProbeDraft {
    pub kind: database::types::observability::ProjectProbeKind,
    pub query: database::types::observability::ObservabilityProbeQuery,
    pub threshold: Option<database::types::observability::ProbeThreshold>,
    pub window_seconds: database::types::observability::ObservabilityWindowSeconds,
    pub severity: database::types::observability::ProjectProbeSeverity,
}

impl ProbeDraft {
    fn on(
        &self,
        feed_type: database::types::data_sources::DataSourceFeedType,
    ) -> Result<
        database::types::observability::ValidatedProbeSpec,
        database::types::observability::ObservabilityValueError,
    > {
        database::types::observability::ValidatedProbeSpec::try_new(
            self.kind,
            feed_type,
            self.query.clone(),
            self.threshold,
            self.window_seconds,
            self.severity,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnusableFeed {
    NotFound,
    Missing(database::types::data_sources::DataSourceFeedUid),
    NoneConnected(database::types::data_sources::DataSourceFeedType),
    Several(database::types::data_sources::DataSourceFeedType),
    Invalid(database::types::observability::ObservabilityValueError),
}

impl std::fmt::Display for UnusableFeed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => formatter.write_str("feed not found"),
            Self::Missing(uid) => {
                write!(formatter, "feed {} is gone from its Grafana", uid.as_str())
            },
            Self::NoneConnected(feed_type) => write!(
                formatter,
                "no connected data source has a {} feed: connect a Grafana first",
                feed_type.label()
            ),
            Self::Several(feed_type) => write!(
                formatter,
                "several {} feeds are connected: name one by its feed_public_id",
                feed_type.label()
            ),
            Self::Invalid(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for UnusableFeed {}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum UpsertProbeTxOutcome {
    Saved { probe: Box<database::queries::observability::ProjectProbeWithFeed>, created: bool },
    ProbeNotFound,
    NameConflict,
    TooManyProbes,
    UnusableFeed(UnusableFeed),
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum UpsertProjectProbeOutcome {
    Saved {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        probe: Box<database::queries::observability::ProjectProbeWithFeed>,
        created: bool,
    },
    ProjectNotFound,
    ProbeNotFound,
    NameConflict,
    TooManyProbes,
    UnusableFeed(UnusableFeed),
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum SetProjectProbeEnabledOutcome {
    Updated {
        project_public_id: database::types::Uuidv7,
        probe: Box<database::queries::observability::ProjectProbeWithFeed>,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteProbeTxOutcome {
    Deleted(Box<database::queries::observability::ProjectProbeWithFeed>),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteProbeByIdOutcome {
    Deleted {
        project_public_id: database::types::Uuidv7,
        probe: Box<database::queries::observability::ProjectProbeWithFeed>,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteProjectProbeOutcome {
    Deleted {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        probe: Box<database::queries::observability::ProjectProbeWithFeed>,
    },
    ProjectNotFound,
    ProbeNotFound,
}

fn escape_logql_regex_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 4);
    for ch in value.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[must_use]
pub fn build_loki_selector_preview(
    namespace: &database::types::observability::KubernetesNamespace,
    service_names: &[database::types::observability::ObservabilityServiceName],
    loki_selector_override: Option<&database::types::observability::ObservabilityLokiSelector>,
) -> String {
    if let Some(custom) = loki_selector_override {
        return custom.as_str().to_owned();
    }
    match service_names {
        [] => format!(r#"{{namespace="{}"}}"#, namespace.as_str()),
        [single] => {
            format!(r#"{{namespace="{}", service_name="{}"}}"#, namespace.as_str(), single.as_str())
        },
        many => {
            let pattern: Vec<String> =
                many.iter().map(|name| escape_logql_regex_literal(name.as_str())).collect();
            format!(
                r#"{{namespace="{}", service_name=~"{}"}}"#,
                namespace.as_str(),
                pattern.join("|")
            )
        },
    }
}

#[must_use]
pub fn effective_loki_selector(
    scope: &database::queries::observability::ProjectObservabilityRow,
) -> String {
    let services = scope.service_names_list();
    build_loki_selector_preview(&scope.namespace, &services, scope.loki_selector.as_ref())
}

pub(crate) async fn resolve_project(
    connection: &mut database::ReadConnection<'_>,
    lookup: &ProjectLookup,
) -> Result<Option<database::queries::projects::ProjectRow>, database::Error> {
    match lookup {
        ProjectLookup::Id(id) => database::queries::projects::get_by_id(connection, *id).await,
        ProjectLookup::Slug(slug) => {
            database::queries::projects::get_by_slug(connection, slug).await
        },
        ProjectLookup::PublicId(public_id) => {
            database::queries::projects::get_by_public_id(connection, *public_id).await
        },
    }
}

pub(crate) async fn project_slug(
    connection: &mut database::ReadConnection<'_>,
    lookup: &ProjectLookup,
) -> Result<Option<database::types::ProjectSlug>, database::Error> {
    Ok(resolve_project(connection, lookup).await?.map(|project| project.slug))
}

const fn default_feed_type(
    kind: database::types::observability::ProjectProbeKind,
) -> database::types::data_sources::DataSourceFeedType {
    match kind {
        database::types::observability::ProjectProbeKind::Metrics => {
            database::types::data_sources::DataSourceFeedType::Prometheus
        },
        database::types::observability::ProjectProbeKind::Logs => {
            database::types::data_sources::DataSourceFeedType::Loki
        },
        database::types::observability::ProjectProbeKind::Traces => {
            database::types::data_sources::DataSourceFeedType::Tempo
        },
    }
}

async fn feed_of(
    connection: &mut database::ReadConnection<'_>,
    feed_id: database::types::DataSourceFeedId,
) -> Result<database::queries::data_sources::FeedRef, database::Error> {
    let found = database::queries::data_sources::get_feed_by_id(connection, feed_id).await?;
    Ok(found.unwrap_or_else(|| unreachable!("project_probes_feed_fkey keeps a probe's feed")))
}

async fn with_feed(
    connection: &mut database::ReadConnection<'_>,
    probe: database::queries::observability::ProjectProbeRow,
) -> Result<Box<database::queries::observability::ProjectProbeWithFeed>, database::Error> {
    let feed = feed_of(connection, probe.feed_id).await?;
    Ok(Box::new(database::queries::observability::ProjectProbeWithFeed { probe, feed }))
}

pub(crate) async fn only_feed(
    connection: &mut database::ReadConnection<'_>,
    wanted: database::types::data_sources::DataSourceFeedType,
) -> Result<Result<database::queries::data_sources::FeedRef, UnusableFeed>, database::Error> {
    let mut matching: Vec<_> = database::queries::data_sources::list_feeds(connection)
        .await?
        .into_iter()
        .filter(|found| {
            found.feed.feed_type == wanted
                && found.feed.missing_since.is_none()
                && found.source.enabled
        })
        .collect();
    let Some(only) = matching.pop() else {
        return Ok(Err(UnusableFeed::NoneConnected(wanted)));
    };
    Ok(if matching.is_empty() { Ok(only) } else { Err(UnusableFeed::Several(wanted)) })
}

async fn choose_feed(
    connection: &mut database::ReadConnection<'_>,
    existing: Option<&database::queries::observability::ProjectProbeRow>,
    choice: FeedChoice,
    draft: &ProbeDraft,
) -> Result<Result<database::queries::data_sources::FeedRef, UnusableFeed>, database::Error> {
    let found = match choice {
        FeedChoice::PublicId(public_id) => {
            let found = database::queries::data_sources::get_feed(connection, public_id).await?;
            let Some(found) = found else {
                return Ok(Err(UnusableFeed::NotFound));
            };
            found
        },
        FeedChoice::Default => {
            if let Some(existing) = existing
                && draft.kind.allows_feed(existing.feed_type)
            {
                return feed_of(connection, existing.feed_id).await.map(Ok);
            }
            match only_feed(connection, default_feed_type(draft.kind)).await? {
                Ok(only) => only,
                Err(unusable) => return Ok(Err(unusable)),
            }
        },
    };
    let is_current = existing.is_some_and(|row| row.feed_id == found.feed.id);
    if found.feed.missing_since.is_some() && !is_current {
        return Ok(Err(UnusableFeed::Missing(found.feed.uid)));
    }
    Ok(Ok(found))
}

pub async fn get_project_observability_in_tx(
    connection: &mut database::ReadConnection<'_>,
    lookup: &ProjectLookup,
) -> Result<GetProjectObservabilityOutcome, database::Error> {
    let Some(project) = resolve_project(connection, lookup).await? else {
        return Ok(GetProjectObservabilityOutcome::ProjectNotFound);
    };
    let observability =
        database::queries::observability::get_project_observability(connection, project.id)
            .await?
            .map(|row| {
                let effective_loki_selector = effective_loki_selector(&row);
                ConfiguredProjectObservability { row, effective_loki_selector }
            });
    let probes =
        database::queries::observability::list_project_probes(connection, project.id).await?;
    let feeds = database::queries::data_sources::list_feeds(connection).await?;
    Ok(GetProjectObservabilityOutcome::Found(Box::new(ProjectObservabilityView {
        project_id: project.id,
        project_public_id: project.public_id,
        project_slug: project.slug,
        observability,
        probes,
        feeds,
    })))
}

pub async fn get_project_observability(
    pool: &database::Pool,
    lookup: ProjectLookup,
) -> Result<GetProjectObservabilityOutcome, database::Error> {
    pool.read(async move |connection| get_project_observability_in_tx(connection, &lookup).await)
        .await
}

pub async fn set_project_observability_in_tx(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    request: &SetProjectObservabilityRequest,
) -> Result<database::queries::observability::ProjectObservabilityRow, database::Error> {
    let params = database::queries::observability::UpsertProjectObservabilityParams {
        namespace: request.namespace.clone(),
        service_names: request.service_names.clone(),
        loki_selector: request.loki_selector.clone(),
        tempo_service: request.tempo_service.clone(),
        enabled: request.enabled,
    };
    database::queries::observability::upsert_project_observability(connection, project_id, &params)
        .await
}

pub async fn set_project_observability(
    pool: &database::Pool,
    lookup: ProjectLookup,
    request: SetProjectObservabilityRequest,
) -> Result<SetProjectObservabilityOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(project) = resolve_project(connection, &lookup).await? else {
            return Ok(SetProjectObservabilityOutcome::ProjectNotFound);
        };
        let observability =
            set_project_observability_in_tx(connection, project.id, &request).await?;
        let effective = effective_loki_selector(&observability);
        Ok(SetProjectObservabilityOutcome::Saved {
            project_public_id: project.public_id,
            project_slug: project.slug,
            observability: Box::new(observability),
            effective_loki_selector: effective,
        })
    })
    .await
}

pub async fn upsert_project_probe_in_tx(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    request: &UpsertProjectProbeRequest,
) -> Result<UpsertProbeTxOutcome, database::Error> {
    let locked =
        database::queries::observability::lock_project_for_probe_write(connection, project_id)
            .await?;
    assert!(locked, "caller resolved project before upsert_project_probe_in_tx");
    let existing = match request.probe_public_id {
        Some(public_id) => {
            let found = database::queries::observability::get_project_probe_by_public_id(
                connection, public_id,
            )
            .await?;
            let Some(existing) = found.filter(|probe| probe.project_id == project_id) else {
                return Ok(UpsertProbeTxOutcome::ProbeNotFound);
            };
            if existing.name != request.name
                && database::queries::observability::get_project_probe_by_name(
                    connection,
                    project_id,
                    &request.name,
                )
                .await?
                .is_some()
            {
                return Ok(UpsertProbeTxOutcome::NameConflict);
            }
            Some(existing)
        },
        None => {
            database::queries::observability::get_project_probe_by_name(
                connection,
                project_id,
                &request.name,
            )
            .await?
        },
    };
    let feed =
        match choose_feed(connection, existing.as_ref(), request.feed, &request.draft).await? {
            Ok(feed) => feed,
            Err(unusable) => return Ok(UpsertProbeTxOutcome::UnusableFeed(unusable)),
        };
    let spec = match request.draft.on(feed.feed.feed_type) {
        Ok(spec) => spec,
        Err(error) => {
            return Ok(UpsertProbeTxOutcome::UnusableFeed(UnusableFeed::Invalid(error)));
        },
    };
    let params = database::queries::observability::UpsertProjectProbeParams {
        name: request.name.clone(),
        feed_id: feed.feed.id,
        spec,
        enabled: request.enabled,
    };
    if let Some(existing) = existing {
        let probe = database::queries::observability::update_project_probe(
            connection,
            existing.id,
            &params,
        )
        .await?;
        let probe =
            Box::new(database::queries::observability::ProjectProbeWithFeed { probe, feed });
        return Ok(UpsertProbeTxOutcome::Saved { probe, created: false });
    }

    let existing_count =
        database::queries::observability::count_project_probes(connection, project_id).await?;
    if existing_count >= database::types::observability::PROJECT_PROBES_MAX {
        return Ok(UpsertProbeTxOutcome::TooManyProbes);
    }
    let public_id = database::types::Uuidv7::new(connection.now());
    let probe = database::queries::observability::insert_project_probe(
        connection, project_id, public_id, &params,
    )
    .await?;
    let probe = Box::new(database::queries::observability::ProjectProbeWithFeed { probe, feed });
    Ok(UpsertProbeTxOutcome::Saved { probe, created: true })
}

pub async fn upsert_project_probe(
    pool: &database::Pool,
    lookup: ProjectLookup,
    request: UpsertProjectProbeRequest,
) -> Result<UpsertProjectProbeOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(project) = resolve_project(connection, &lookup).await? else {
            return Ok(UpsertProjectProbeOutcome::ProjectNotFound);
        };
        let outcome = upsert_project_probe_in_tx(connection, project.id, &request).await?;
        Ok(match outcome {
            UpsertProbeTxOutcome::Saved { probe, created } => UpsertProjectProbeOutcome::Saved {
                project_public_id: project.public_id,
                project_slug: project.slug,
                probe,
                created,
            },
            UpsertProbeTxOutcome::ProbeNotFound => UpsertProjectProbeOutcome::ProbeNotFound,
            UpsertProbeTxOutcome::NameConflict => UpsertProjectProbeOutcome::NameConflict,
            UpsertProbeTxOutcome::TooManyProbes => UpsertProjectProbeOutcome::TooManyProbes,
            UpsertProbeTxOutcome::UnusableFeed(unusable) => {
                UpsertProjectProbeOutcome::UnusableFeed(unusable)
            },
        })
    })
    .await
}

pub async fn set_project_probe_enabled(
    pool: &database::Pool,
    probe_public_id: database::types::Uuidv7,
    enabled: bool,
) -> Result<SetProjectProbeEnabledOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(updated) = database::queries::observability::set_project_probe_enabled(
            connection,
            probe_public_id,
            enabled,
        )
        .await?
        else {
            return Ok(SetProjectProbeEnabledOutcome::NotFound);
        };
        let project =
            database::queries::mcp_read::get_project_ref_by_id(connection, updated.project_id)
                .await?;
        Ok(SetProjectProbeEnabledOutcome::Updated {
            project_public_id: project.public_id,
            probe: with_feed(connection, updated).await?,
        })
    })
    .await
}

pub async fn delete_project_probe_in_tx(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    probe_lookup: &ProbeLookup,
) -> Result<DeleteProbeTxOutcome, database::Error> {
    let deleted = match probe_lookup {
        ProbeLookup::PublicId(public_id) => {
            database::queries::observability::delete_project_probe_by_project_and_public_id(
                connection, project_id, *public_id,
            )
            .await?
        },
        ProbeLookup::Name(name) => {
            database::queries::observability::delete_project_probe_by_project_and_name(
                connection, project_id, name,
            )
            .await?
        },
    };
    Ok(match deleted {
        Some(probe) => DeleteProbeTxOutcome::Deleted(with_feed(connection, probe).await?),
        None => DeleteProbeTxOutcome::NotFound,
    })
}

pub async fn delete_project_probe(
    pool: &database::Pool,
    project_lookup: ProjectLookup,
    probe_lookup: ProbeLookup,
) -> Result<DeleteProjectProbeOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(project) = resolve_project(connection, &project_lookup).await? else {
            return Ok(DeleteProjectProbeOutcome::ProjectNotFound);
        };
        match delete_project_probe_in_tx(connection, project.id, &probe_lookup).await? {
            DeleteProbeTxOutcome::Deleted(probe) => Ok(DeleteProjectProbeOutcome::Deleted {
                project_public_id: project.public_id,
                project_slug: project.slug,
                probe,
            }),
            DeleteProbeTxOutcome::NotFound => Ok(DeleteProjectProbeOutcome::ProbeNotFound),
        }
    })
    .await
}

pub async fn delete_project_probe_by_public_id(
    pool: &database::Pool,
    probe_public_id: database::types::Uuidv7,
) -> Result<DeleteProbeByIdOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(deleted) = database::queries::observability::delete_project_probe_by_public_id(
            connection,
            probe_public_id,
        )
        .await?
        else {
            return Ok(DeleteProbeByIdOutcome::NotFound);
        };
        let project =
            database::queries::mcp_read::get_project_ref_by_id(connection, deleted.project_id)
                .await?;
        Ok(DeleteProbeByIdOutcome::Deleted {
            project_public_id: project.public_id,
            probe: with_feed(connection, deleted).await?,
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    #[test]
    fn loki_selector_preview_prefers_override_and_escapes_service_regex() {
        let ns: database::types::observability::KubernetesNamespace = "prod-eu".parse().unwrap();
        let single: Vec<database::types::observability::ObservabilityServiceName> =
            vec!["api.v1".parse().unwrap()];
        let multi: Vec<database::types::observability::ObservabilityServiceName> =
            vec!["api.v1".parse().unwrap(), "worker-1".parse().unwrap()];
        let custom = database::types::observability::ObservabilityLokiSelector::parse_trimmed(
            r#"{namespace="prod-eu", app="custom"}"#,
        )
        .unwrap();

        assert_eq!(super::build_loki_selector_preview(&ns, &[], None), r#"{namespace="prod-eu"}"#);
        assert_eq!(
            super::build_loki_selector_preview(&ns, &single, None),
            r#"{namespace="prod-eu", service_name="api.v1"}"#
        );
        assert_eq!(
            super::build_loki_selector_preview(&ns, &multi, None),
            r#"{namespace="prod-eu", service_name=~"api\.v1|worker-1"}"#
        );
        assert_eq!(
            super::build_loki_selector_preview(&ns, &multi, Some(&custom)),
            r#"{namespace="prod-eu", app="custom"}"#
        );
    }

    #[tokio::test]
    async fn feature_crud_enforces_uniqueness_and_isolation_across_projects() {
        let test_db = database::testing::test_database().await;
        let pool = database::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();

        database::within(
            database::Budget::of(1),
            pool.write(async |conn| {
                for (index, slug) in ["alpha", "beta"].into_iter().enumerate() {
                    let repo_id = i64::try_from(index + 1).unwrap();
                    let outcome = database::queries::projects::upsert_project(
                        conn,
                        &database::queries::projects::UpsertProject {
                            slug: slug.parse().unwrap(),
                            github_owner: "acme".parse().unwrap(),
                            github_repo: slug.parse().unwrap(),
                            github_repo_id: database::types::PositiveBigint::try_from(repo_id)
                                .unwrap(),
                            installation_id: database::types::PositiveBigint::try_from(99).unwrap(),
                            default_branch: database::types::NonEmptyText::try_from(
                                "main".to_owned(),
                            )
                            .unwrap(),
                            visibility: database::types::ProjectVisibility::Public,
                            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                            default_labels: Vec::new(),
                            config_override_toml: None,
                            enabled: true,
                        },
                    )
                    .await?;
                    assert!(matches!(
                        outcome,
                        database::queries::projects::UpsertProjectOutcome::Upserted(_)
                    ));
                }
                Ok(())
            }),
        )
        .await
        .unwrap();

        let source =
            crate::data_sources::testing::connected(&pool, "homelab", &[("loki", "loki")]).await;
        let feed = super::FeedChoice::PublicId(source.feeds[0].public_id);

        let saved_scope = database::within(
            database::Budget::of(1),
            super::set_project_observability(
                &pool,
                super::ProjectLookup::Slug("alpha".parse().unwrap()),
                super::SetProjectObservabilityRequest {
                    namespace: "alpha-ns".parse().unwrap(),
                    service_names:
                        database::types::observability::ObservabilityServiceNames::parse_list([
                            "alpha-api",
                        ])
                        .unwrap(),
                    loki_selector: None,
                    tempo_service: Some("alpha-api".parse().unwrap()),
                    enabled: true,
                },
            ),
        )
        .await
        .unwrap();
        let super::SetProjectObservabilityOutcome::Saved { effective_loki_selector, .. } =
            saved_scope
        else {
            panic!("expected saved scope");
        };
        assert_eq!(effective_loki_selector, r#"{namespace="alpha-ns", service_name="alpha-api"}"#);

        let created = database::within(
            database::Budget::of(1),
            super::upsert_project_probe(
                &pool,
                super::ProjectLookup::Slug("alpha".parse().unwrap()),
                super::UpsertProjectProbeRequest {
                    probe_public_id: None,
                    name: "error-logs".parse().unwrap(),
                    feed,
                    draft: super::ProbeDraft {
                        kind: database::types::observability::ProjectProbeKind::Logs,
                        query:
                            database::types::observability::ObservabilityProbeQuery::parse_trimmed(
                                r#"{namespace="alpha-ns", service_name="alpha-api"}"#,
                            )
                            .unwrap(),
                        threshold: None,
                        window_seconds:
                            database::types::observability::ObservabilityWindowSeconds::DEFAULT,
                        severity: database::types::observability::ProjectProbeSeverity::Warning,
                    },
                    enabled: true,
                },
            ),
        )
        .await
        .unwrap();
        let super::UpsertProjectProbeOutcome::Saved { probe, created: was_created, .. } = created
        else {
            panic!("expected created probe");
        };
        assert!(was_created);

        let cross_project = database::within(
            database::Budget::of(1),
            super::upsert_project_probe(
                &pool,
                super::ProjectLookup::Slug("beta".parse().unwrap()),
                super::UpsertProjectProbeRequest {
                    probe_public_id: Some(probe.probe.public_id),
                    name: "hijack".parse().unwrap(),
                    feed,
                    draft: super::ProbeDraft {
                        kind: database::types::observability::ProjectProbeKind::Logs,
                        query:
                            database::types::observability::ObservabilityProbeQuery::parse_trimmed(
                                r#"{namespace="beta-ns"}"#,
                            )
                            .unwrap(),
                        threshold: None,
                        window_seconds:
                            database::types::observability::ObservabilityWindowSeconds::DEFAULT,
                        severity: database::types::observability::ProjectProbeSeverity::Info,
                    },
                    enabled: true,
                },
            ),
        )
        .await
        .unwrap();
        assert!(matches!(cross_project, super::UpsertProjectProbeOutcome::ProbeNotFound));

        let view = database::within(
            database::Budget::of(1),
            super::get_project_observability(
                &pool,
                super::ProjectLookup::Slug("alpha".parse().unwrap()),
            ),
        )
        .await
        .unwrap();
        let super::GetProjectObservabilityOutcome::Found(view) = view else {
            panic!("expected view");
        };
        assert_eq!(view.probes.len(), 1);
        assert_eq!(view.probes, std::slice::from_ref(&*probe));

        let deleted = database::within(
            database::Budget::of(1),
            super::delete_project_probe(
                &pool,
                super::ProjectLookup::Slug("alpha".parse().unwrap()),
                super::ProbeLookup::Name("error-logs".parse().unwrap()),
            ),
        )
        .await
        .unwrap();
        assert!(matches!(deleted, super::DeleteProjectProbeOutcome::Deleted { .. }));

        let delete_again = database::within(
            database::Budget::of(1),
            super::delete_project_probe_by_public_id(&pool, probe.probe.public_id),
        )
        .await
        .unwrap();
        assert!(matches!(delete_again, super::DeleteProbeByIdOutcome::NotFound));
    }
}
