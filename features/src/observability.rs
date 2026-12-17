#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectLookup {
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
    pub probes: Vec<database::queries::observability::ProjectProbeRow>,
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
    pub spec: database::types::observability::ValidatedProbeSpec,
    pub enabled: bool,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum UpsertProbeTxOutcome {
    Saved { probe: database::queries::observability::ProjectProbeRow, created: bool },
    ProbeNotFound,
    NameConflict,
    TooManyProbes,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum UpsertProjectProbeOutcome {
    Saved {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        probe: database::queries::observability::ProjectProbeRow,
        created: bool,
    },
    ProjectNotFound,
    ProbeNotFound,
    NameConflict,
    TooManyProbes,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum SetProjectProbeEnabledOutcome {
    Updated {
        project_public_id: database::types::Uuidv7,
        probe: database::queries::observability::ProjectProbeRow,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteProbeTxOutcome {
    Deleted(database::queries::observability::ProjectProbeRow),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteProbeByIdOutcome {
    Deleted {
        project_public_id: database::types::Uuidv7,
        probe: database::queries::observability::ProjectProbeRow,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteProjectProbeOutcome {
    Deleted {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        probe: database::queries::observability::ProjectProbeRow,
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

async fn resolve_project(
    connection: &mut database::ReadConnection<'_>,
    lookup: &ProjectLookup,
) -> Result<Option<database::queries::projects::ProjectRow>, database::Error> {
    match lookup {
        ProjectLookup::Slug(slug) => {
            database::queries::projects::get_by_slug(connection, slug).await
        },
        ProjectLookup::PublicId(public_id) => {
            database::queries::projects::get_by_public_id(connection, *public_id).await
        },
    }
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
    Ok(GetProjectObservabilityOutcome::Found(Box::new(ProjectObservabilityView {
        project_id: project.id,
        project_public_id: project.public_id,
        project_slug: project.slug,
        observability,
        probes,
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
    let params = database::queries::observability::UpsertProjectProbeParams {
        name: request.name.clone(),
        spec: request.spec.clone(),
        enabled: request.enabled,
    };
    if let Some(public_id) = request.probe_public_id {
        let Some(existing) =
            database::queries::observability::get_project_probe_by_public_id(connection, public_id)
                .await?
        else {
            return Ok(UpsertProbeTxOutcome::ProbeNotFound);
        };
        if existing.project_id != project_id {
            return Ok(UpsertProbeTxOutcome::ProbeNotFound);
        }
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
        let updated = database::queries::observability::update_project_probe(
            connection,
            existing.id,
            &params,
        )
        .await?;
        return Ok(UpsertProbeTxOutcome::Saved { probe: updated, created: false });
    }

    if let Some(existing) = database::queries::observability::get_project_probe_by_name(
        connection,
        project_id,
        &request.name,
    )
    .await?
    {
        let updated = database::queries::observability::update_project_probe(
            connection,
            existing.id,
            &params,
        )
        .await?;
        return Ok(UpsertProbeTxOutcome::Saved { probe: updated, created: false });
    }

    let existing_count =
        database::queries::observability::count_project_probes(connection, project_id).await?;
    if existing_count >= database::types::observability::PROJECT_PROBES_MAX {
        return Ok(UpsertProbeTxOutcome::TooManyProbes);
    }
    let public_id = database::types::Uuidv7::new(connection.now());
    let created = database::queries::observability::insert_project_probe(
        connection, project_id, public_id, &params,
    )
    .await?;
    Ok(UpsertProbeTxOutcome::Saved { probe: created, created: true })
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
            probe: updated,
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
        Some(probe) => DeleteProbeTxOutcome::Deleted(probe),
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
        Ok(DeleteProbeByIdOutcome::Deleted { project_public_id: project.public_id, probe: deleted })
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
                    spec: database::types::observability::ValidatedProbeSpec::try_new(
                        database::types::observability::ProjectProbeKind::Logs,
                        database::types::observability::ObservabilityDatasourceUid::Loki,
                        database::types::observability::ObservabilityProbeQuery::parse_trimmed(
                            r#"{namespace="alpha-ns", service_name="alpha-api"}"#,
                        )
                        .unwrap(),
                        None,
                        database::types::observability::ObservabilityWindowSeconds::DEFAULT,
                        database::types::observability::ProjectProbeSeverity::Warning,
                    )
                    .unwrap(),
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
                    probe_public_id: Some(probe.public_id),
                    name: "hijack".parse().unwrap(),
                    spec: database::types::observability::ValidatedProbeSpec::try_new(
                        database::types::observability::ProjectProbeKind::Logs,
                        database::types::observability::ObservabilityDatasourceUid::Loki,
                        database::types::observability::ObservabilityProbeQuery::parse_trimmed(
                            r#"{namespace="beta-ns"}"#,
                        )
                        .unwrap(),
                        None,
                        database::types::observability::ObservabilityWindowSeconds::DEFAULT,
                        database::types::observability::ProjectProbeSeverity::Info,
                    )
                    .unwrap(),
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
        assert_eq!(view.probes[0].public_id, probe.public_id);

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
            super::delete_project_probe_by_public_id(&pool, probe.public_id),
        )
        .await
        .unwrap();
        assert!(matches!(delete_again, super::DeleteProbeByIdOutcome::NotFound));
    }
}
