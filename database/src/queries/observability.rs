use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::project_probes::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::project_observability::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::project_probes::table, crate::schema::project_observability::table);
pair_not_equal!(crate::schema::project_probes::table, crate::schema::data_source_feeds::table);
pair_not_equal!(crate::schema::project_probes::table, crate::schema::data_sources::table);
pair_not_equal!(crate::schema::projects::table, crate::schema::data_source_feeds::table);
pair_not_equal!(crate::schema::projects::table, crate::schema::data_sources::table);
pair_not_equal!(
    crate::schema::project_observability::table,
    crate::schema::data_source_feeds::table
);
pair_not_equal!(crate::schema::project_observability::table, crate::schema::data_sources::table);
pair_not_equal!(crate::schema::data_source_feeds::table, crate::schema::data_sources::table);

diesel::joinable!(crate::schema::project_probes -> crate::schema::data_source_feeds (feed_id));

pub const PROBES_PER_PROJECT_LIMIT: u16 = 64;
pub const ACTIVE_PROBES_SCAN_MAX: u16 = 512;

const _: () = assert!(
    PROBES_PER_PROJECT_LIMIT == 64 && crate::types::observability::PROJECT_PROBES_MAX == 64
);
const _: () = assert!(ACTIVE_PROBES_SCAN_MAX > 0);

const fn nonzero_u16(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

const PROBES_PER_PROJECT_LIMIT_NZ: std::num::NonZeroU16 = nonzero_u16(PROBES_PER_PROJECT_LIMIT);
const ACTIVE_PROBES_SCAN_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(ACTIVE_PROBES_SCAN_MAX);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::project_observability, check_for_backend(diesel::pg::Pg))]
pub struct ProjectObservabilityRow {
    pub project_id: crate::types::ProjectId,
    pub namespace: crate::types::observability::KubernetesNamespace,
    pub service_names: Vec<Option<String>>,
    pub loki_selector: Option<crate::types::observability::ObservabilityLokiSelector>,
    pub tempo_service: Option<crate::types::observability::ObservabilityServiceName>,
    pub enabled: bool,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

impl ProjectObservabilityRow {
    #[must_use]
    pub fn service_names_list(&self) -> Vec<crate::types::observability::ObservabilityServiceName> {
        assert!(
            self.service_names.len()
                <= crate::types::observability::OBSERVABILITY_SERVICE_NAMES_MAX
        );
        self.service_names
            .iter()
            .map(|item| {
                let Some(raw) = item.as_deref() else {
                    unreachable!("project_observability_service_names_valid forbids NULL elements");
                };
                raw.parse::<crate::types::observability::ObservabilityServiceName>().unwrap_or_else(
                    |error| {
                        unreachable!(
                            "project_observability_service_names_valid enforces valid names: \
                             {error}"
                        )
                    },
                )
            })
            .collect()
    }
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::project_probes, check_for_backend(diesel::pg::Pg))]
pub struct ProjectProbeRow {
    pub id: crate::types::ProjectProbeId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::sentinel::SentinelProbeName,
    pub kind: crate::types::observability::ProjectProbeKind,
    pub feed_type: crate::types::data_sources::DataSourceFeedType,
    pub query: crate::types::observability::ObservabilityProbeQuery,
    pub threshold_value: Option<f64>,
    pub threshold_comparator: Option<crate::types::observability::ProbeThresholdComparator>,
    pub window_seconds: crate::types::observability::ObservabilityWindowSeconds,
    pub severity: crate::types::observability::ProjectProbeSeverity,
    pub enabled: bool,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
    pub feed_id: crate::types::DataSourceFeedId,
}

impl ProjectProbeRow {
    #[must_use]
    pub fn threshold(&self) -> Option<crate::types::observability::ProbeThreshold> {
        match (self.threshold_comparator, self.threshold_value) {
            (Some(comparator), Some(value)) => Some(
                crate::types::observability::ProbeThreshold::try_new(comparator, value)
                    .unwrap_or_else(|error| {
                        unreachable!(
                            "project_probes_threshold_consistent guarantees finite value: {error}"
                        )
                    }),
            ),
            (None, None) => None,
            _ => unreachable!("project_probes_threshold_consistent pairs comparator and value"),
        }
    }

    #[must_use]
    pub fn execution(&self) -> crate::types::observability::ProbeExecutionSpec {
        crate::types::observability::ProbeExecutionSpec::try_new(
            self.kind,
            self.feed_type,
            self.threshold(),
        )
        .unwrap_or_else(|error| {
            unreachable!(
                "project_probes_kind_feed_type_valid and project_probes_threshold_consistent \
                 guarantee a valid execution spec: {error}"
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveProjectProbeRow {
    pub probe: ProjectProbeRow,
    pub feed: crate::queries::data_sources::FeedRef,
    pub project_slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub observability: Option<ProjectObservabilityRow>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectRepoRef {
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(check_for_backend(diesel::pg::Pg))]
struct JoinedActiveProbe {
    #[diesel(embed)]
    probe: ProjectProbeRow,
    #[diesel(embed)]
    feed: crate::queries::data_sources::FeedRef,
    #[diesel(embed)]
    project: ProjectRepoRef,
    #[diesel(embed)]
    observability: Option<ProjectObservabilityRow>,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct ProjectProbeWithFeed {
    #[diesel(embed)]
    pub probe: ProjectProbeRow,
    #[diesel(embed)]
    pub feed: crate::queries::data_sources::FeedRef,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertProjectObservabilityParams {
    pub namespace: crate::types::observability::KubernetesNamespace,
    pub service_names: crate::types::observability::ObservabilityServiceNames,
    pub loki_selector: Option<crate::types::observability::ObservabilityLokiSelector>,
    pub tempo_service: Option<crate::types::observability::ObservabilityServiceName>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpsertProjectProbeParams {
    pub name: crate::types::sentinel::SentinelProbeName,
    pub feed_id: crate::types::DataSourceFeedId,
    pub spec: crate::types::observability::ValidatedProbeSpec,
    pub enabled: bool,
}

#[must_use]
pub fn is_probe_name_conflict(error: &crate::Error) -> bool {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) => info.constraint_name() == Some("project_probes_project_name_unique"),
        _ => false,
    }
}

#[must_use]
pub fn is_probe_limit_exceeded(error: &crate::Error) -> bool {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::CheckViolation,
            info,
        )) => info.constraint_name() == Some("project_probes_per_project_limit"),
        _ => false,
    }
}

pub async fn lock_project_for_probe_write(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<bool, crate::Error> {
    let locked: Option<crate::types::ProjectId> = crate::schema::projects::table
        .find(project_id)
        .select(crate::schema::projects::id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    Ok(locked.is_some())
}

pub async fn get_project_observability(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<ProjectObservabilityRow>, crate::Error> {
    crate::schema::project_observability::table
        .find(project_id)
        .select(ProjectObservabilityRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn upsert_project_observability(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    params: &UpsertProjectObservabilityParams,
) -> Result<ProjectObservabilityRow, crate::Error> {
    let now = connection.now().get();
    let service_names = params.service_names.to_sql_array();
    diesel::insert_into(crate::schema::project_observability::table)
        .values((
            crate::schema::project_observability::project_id.eq(project_id),
            crate::schema::project_observability::namespace.eq(&params.namespace),
            crate::schema::project_observability::service_names.eq(&service_names),
            crate::schema::project_observability::loki_selector.eq(params.loki_selector.as_ref()),
            crate::schema::project_observability::tempo_service.eq(params.tempo_service.as_ref()),
            crate::schema::project_observability::enabled.eq(params.enabled),
            crate::schema::project_observability::created_at.eq(now),
            crate::schema::project_observability::updated_at.eq(now),
        ))
        .on_conflict(crate::schema::project_observability::project_id)
        .do_update()
        .set((
            crate::schema::project_observability::namespace.eq(&params.namespace),
            crate::schema::project_observability::service_names.eq(&service_names),
            crate::schema::project_observability::loki_selector.eq(params.loki_selector.as_ref()),
            crate::schema::project_observability::tempo_service.eq(params.tempo_service.as_ref()),
            crate::schema::project_observability::enabled.eq(params.enabled),
            crate::schema::project_observability::updated_at.eq(
                crate::queries::sql_functions::greatest_timestamptz(
                    crate::schema::project_observability::updated_at,
                    now,
                ),
            ),
        ))
        .returning(ProjectObservabilityRow::as_select())
        .get_one(connection)
        .await
}

pub async fn list_project_probes(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<ProjectProbeWithFeed>, crate::Error> {
    crate::schema::project_probes::table
        .inner_join(
            crate::schema::data_source_feeds::table.inner_join(crate::schema::data_sources::table),
        )
        .filter(crate::schema::project_probes::project_id.eq(project_id))
        .order((crate::schema::project_probes::name.asc(), crate::schema::project_probes::id.asc()))
        .select(ProjectProbeWithFeed::as_select())
        .load_up_to(connection, PROBES_PER_PROJECT_LIMIT_NZ)
        .await
}

pub async fn count_project_probes(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<usize, crate::Error> {
    let count: i64 = crate::schema::project_probes::table
        .filter(crate::schema::project_probes::project_id.eq(project_id))
        .count()
        .load_one(connection)
        .await?;
    assert!(count >= 0);
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

pub async fn get_project_probe_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<ProjectProbeRow>, crate::Error> {
    crate::schema::project_probes::table
        .filter(crate::schema::project_probes::public_id.eq(public_id))
        .select(ProjectProbeRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_project_probe_by_name(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    name: &crate::types::sentinel::SentinelProbeName,
) -> Result<Option<ProjectProbeRow>, crate::Error> {
    crate::schema::project_probes::table
        .filter(crate::schema::project_probes::project_id.eq(project_id))
        .filter(crate::schema::project_probes::name.eq(name))
        .select(ProjectProbeRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn insert_project_probe(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    public_id: crate::types::Uuidv7,
    params: &UpsertProjectProbeParams,
) -> Result<ProjectProbeRow, crate::Error> {
    let now = connection.now().get();
    let threshold_value =
        params.spec.threshold().map(crate::types::observability::ProbeThreshold::value);
    let threshold_comparator =
        params.spec.threshold().map(crate::types::observability::ProbeThreshold::comparator);
    diesel::insert_into(crate::schema::project_probes::table)
        .values((
            crate::schema::project_probes::public_id.eq(public_id),
            crate::schema::project_probes::project_id.eq(project_id),
            crate::schema::project_probes::name.eq(&params.name),
            crate::schema::project_probes::kind.eq(params.spec.kind()),
            crate::schema::project_probes::feed_type.eq(params.spec.feed_type()),
            crate::schema::project_probes::feed_id.eq(params.feed_id),
            crate::schema::project_probes::query.eq(params.spec.query()),
            crate::schema::project_probes::threshold_value.eq(threshold_value),
            crate::schema::project_probes::threshold_comparator.eq(threshold_comparator),
            crate::schema::project_probes::window_seconds.eq(params.spec.window_seconds()),
            crate::schema::project_probes::severity.eq(params.spec.severity()),
            crate::schema::project_probes::enabled.eq(params.enabled),
            crate::schema::project_probes::created_at.eq(now),
            crate::schema::project_probes::updated_at.eq(now),
        ))
        .returning(ProjectProbeRow::as_select())
        .get_one(connection)
        .await
}

pub async fn update_project_probe(
    connection: &mut crate::WriteConnection<'_>,
    probe_id: crate::types::ProjectProbeId,
    params: &UpsertProjectProbeParams,
) -> Result<ProjectProbeRow, crate::Error> {
    let now = connection.now().get();
    let threshold_value =
        params.spec.threshold().map(crate::types::observability::ProbeThreshold::value);
    let threshold_comparator =
        params.spec.threshold().map(crate::types::observability::ProbeThreshold::comparator);
    diesel::update(crate::schema::project_probes::table.find(probe_id))
        .set((
            crate::schema::project_probes::name.eq(&params.name),
            crate::schema::project_probes::kind.eq(params.spec.kind()),
            crate::schema::project_probes::feed_type.eq(params.spec.feed_type()),
            crate::schema::project_probes::feed_id.eq(params.feed_id),
            crate::schema::project_probes::query.eq(params.spec.query()),
            crate::schema::project_probes::threshold_value.eq(threshold_value),
            crate::schema::project_probes::threshold_comparator.eq(threshold_comparator),
            crate::schema::project_probes::window_seconds.eq(params.spec.window_seconds()),
            crate::schema::project_probes::severity.eq(params.spec.severity()),
            crate::schema::project_probes::enabled.eq(params.enabled),
            crate::schema::project_probes::updated_at.eq(
                crate::queries::sql_functions::greatest_timestamptz(
                    crate::schema::project_probes::updated_at,
                    now,
                ),
            ),
        ))
        .returning(ProjectProbeRow::as_select())
        .get_one(connection)
        .await
}

pub async fn set_project_probe_enabled(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    enabled: bool,
) -> Result<Option<ProjectProbeRow>, crate::Error> {
    let now = connection.now().get();
    diesel::update(
        crate::schema::project_probes::table
            .filter(crate::schema::project_probes::public_id.eq(public_id)),
    )
    .set((
        crate::schema::project_probes::enabled.eq(enabled),
        crate::schema::project_probes::updated_at.eq(
            crate::queries::sql_functions::greatest_timestamptz(
                crate::schema::project_probes::updated_at,
                now,
            ),
        ),
    ))
    .returning(ProjectProbeRow::as_select())
    .get_at_most_one(connection)
    .await
}

pub async fn delete_project_probe_by_public_id(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<ProjectProbeRow>, crate::Error> {
    diesel::delete(
        crate::schema::project_probes::table
            .filter(crate::schema::project_probes::public_id.eq(public_id)),
    )
    .returning(ProjectProbeRow::as_select())
    .get_at_most_one(connection)
    .await
}

pub async fn delete_project_probe_by_project_and_public_id(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    public_id: crate::types::Uuidv7,
) -> Result<Option<ProjectProbeRow>, crate::Error> {
    diesel::delete(
        crate::schema::project_probes::table
            .filter(crate::schema::project_probes::project_id.eq(project_id))
            .filter(crate::schema::project_probes::public_id.eq(public_id)),
    )
    .returning(ProjectProbeRow::as_select())
    .get_at_most_one(connection)
    .await
}

pub async fn delete_project_probe_by_project_and_name(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    name: &crate::types::sentinel::SentinelProbeName,
) -> Result<Option<ProjectProbeRow>, crate::Error> {
    diesel::delete(
        crate::schema::project_probes::table
            .filter(crate::schema::project_probes::project_id.eq(project_id))
            .filter(crate::schema::project_probes::name.eq(name)),
    )
    .returning(ProjectProbeRow::as_select())
    .get_at_most_one(connection)
    .await
}

pub async fn list_active_project_probes(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<ActiveProjectProbeRow>, crate::Error> {
    let rows: Vec<JoinedActiveProbe> = crate::schema::project_probes::table
        .inner_join(
            crate::schema::projects::table.left_join(crate::schema::project_observability::table),
        )
        .inner_join(
            crate::schema::data_source_feeds::table.inner_join(crate::schema::data_sources::table),
        )
        .filter(crate::schema::data_sources::enabled.eq(true))
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::project_probes::enabled.eq(true))
        .filter(
            crate::schema::project_observability::enabled
                .is_null()
                .or(crate::schema::project_observability::enabled.eq(true)),
        )
        .order((
            crate::schema::projects::slug.asc(),
            crate::schema::project_probes::name.asc(),
            crate::schema::project_probes::id.asc(),
        ))
        .select(JoinedActiveProbe::as_select())
        .load_up_to(connection, ACTIVE_PROBES_SCAN_MAX_NZ)
        .await?;

    Ok(rows
        .into_iter()
        .map(|row| ActiveProjectProbeRow {
            probe: row.probe,
            feed: row.feed,
            project_slug: row.project.slug,
            github_owner: row.project.github_owner,
            github_repo: row.project.github_repo,
            observability: row.observability,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    async fn seed_project(
        connection: &mut crate::WriteConnection<'_>,
        slug: &str,
        owner: &str,
        repo: &str,
    ) -> crate::types::ProjectId {
        let outcome = crate::queries::projects::upsert_project(
            connection,
            &crate::queries::projects::UpsertProject {
                slug: slug.parse().unwrap(),
                github_owner: owner.parse().unwrap(),
                github_repo: repo.parse().unwrap(),
                github_repo_id: crate::types::PositiveBigint::try_from(1001).unwrap(),
                installation_id: crate::types::PositiveBigint::try_from(2001).unwrap(),
                default_branch: crate::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: crate::types::ProjectVisibility::Public,
                trust_policy: crate::types::ci::TrustPolicy::AnyAuthor,
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
            },
        )
        .await
        .unwrap();
        match outcome {
            crate::queries::projects::UpsertProjectOutcome::Upserted(row) => row.id,
            crate::queries::projects::UpsertProjectOutcome::ManagedInGit => {
                panic!("unexpected managed_in_git outcome")
            },
        }
    }

    async fn seed_feeds(
        connection: &mut crate::WriteConnection<'_>,
    ) -> Result<
        (crate::types::DataSourceId, Vec<crate::queries::data_sources::DataSourceFeedRow>),
        crate::Error,
    > {
        let token: seal::Ciphertext<seal::Sensitive> =
            seal::Seal::seal(&seal::testing::cipher(), "a token").unwrap();
        let source = crate::queries::data_sources::insert_data_source(
            connection,
            &crate::queries::data_sources::InsertDataSource {
                public_id: crate::types::Uuidv7::new(connection.now()),
                name: "homelab".parse().unwrap(),
                base_url: "https://grafana.example.com".parse().unwrap(),
                token: crate::types::SealedBytea::from(&token),
                token_access: crate::types::data_sources::DataSourceTokenAccess::Viewer,
            },
        )
        .await?;
        let feeds = crate::types::data_sources::DataSourceFeedType::ALL.iter().map(|feed_type| {
            crate::queries::data_sources::FoundFeed {
                uid: feed_type.label().parse().unwrap(),
                name: feed_type.label().parse().unwrap(),
                feed_type: *feed_type,
            }
        });
        let feeds: Vec<_> = feeds.collect();
        let saved = crate::queries::data_sources::save_feeds(connection, source.id, &feeds).await?;
        Ok((source.id, saved))
    }

    #[tokio::test]
    async fn observability_crud_and_active_probe_scoping_work() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();

        let project_id = crate::within(
            crate::Budget::of(1),
            pool.write(async |conn| Ok(seed_project(conn, "obs-proj", "acme", "obs-proj").await)),
        )
        .await
        .unwrap();

        let (source_id, feeds) = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| seed_feeds(connection).await),
        )
        .await
        .unwrap();
        let feed_id = feeds
            .iter()
            .find(|feed| {
                feed.feed_type == crate::types::data_sources::DataSourceFeedType::Prometheus
            })
            .unwrap()
            .id;

        let scope = crate::within(
            crate::Budget::of(1),
            pool.write(async move |conn| {
                super::upsert_project_observability(
                    conn,
                    project_id,
                    &super::UpsertProjectObservabilityParams {
                        namespace: "prod-obs".parse().unwrap(),
                        service_names:
                            crate::types::observability::ObservabilityServiceNames::parse_list([
                                "obs-api",
                                "obs-worker",
                            ])
                            .unwrap(),
                        loki_selector: Some(
                            crate::types::observability::ObservabilityLokiSelector::parse_trimmed(
                                r#"{namespace="prod-obs", service_name="obs-api"}"#,
                            )
                            .unwrap(),
                        ),
                        tempo_service: Some("obs-api".parse().unwrap()),
                        enabled: true,
                    },
                )
                .await
            }),
        )
        .await
        .unwrap();
        assert_eq!(scope.namespace.as_str(), "prod-obs");
        assert_eq!(scope.service_names_list().len(), 2);

        let loaded_scope = crate::within(
            crate::Budget::of(1),
            pool.read(async move |conn| super::get_project_observability(conn, project_id).await),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(loaded_scope, scope);

        let probe = crate::within(
            crate::Budget::of(1),
            pool.write(async move |conn| {
                let probe_id = crate::types::Uuidv7::new(conn.now());
                super::insert_project_probe(
                    conn,
                    project_id,
                    probe_id,
                    &super::UpsertProjectProbeParams {
                        name: "http-5xx-rate".parse().unwrap(),
                        feed_id,
                        spec: crate::types::observability::ValidatedProbeSpec::try_new(
                            crate::types::observability::ProjectProbeKind::Metrics,
                            crate::types::data_sources::DataSourceFeedType::Prometheus,
                            crate::types::observability::ObservabilityProbeQuery::parse_trimmed(
                                "sum(rate(http_5xx[5m]))",
                            )
                            .unwrap(),
                            Some(
                                crate::types::observability::ProbeThreshold::try_new(
                                    crate::types::observability::ProbeThresholdComparator::Gt,
                                    0.05,
                                )
                                .unwrap(),
                            ),
                            crate::types::observability::ObservabilityWindowSeconds::new(900)
                                .unwrap(),
                            crate::types::observability::ProjectProbeSeverity::High,
                        )
                        .unwrap(),
                        enabled: true,
                    },
                )
                .await
            }),
        )
        .await
        .unwrap();
        let probe_id = probe.public_id;
        assert_eq!(probe.threshold().unwrap().value(), 0.05);

        let active = crate::within(
            crate::Budget::of(1),
            pool.read(async move |conn| super::list_active_project_probes(conn).await),
        )
        .await
        .unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].project_slug.as_str(), "obs-proj");
        assert!(active[0].observability.is_some());
        assert_eq!(active[0].feed.feed.id, feed_id);
        assert_eq!(active[0].feed.source.id, source_id);

        let paused_name: crate::types::data_sources::DataSourceName = "homelab".parse().unwrap();
        for (enabled, expected) in [(false, 0), (true, 1)] {
            let name = &paused_name;
            let active = crate::within(
                crate::Budget::of(1),
                pool.write(async move |connection| {
                    crate::queries::data_sources::set_data_source_name_and_enabled(
                        connection, source_id, name, enabled,
                    )
                    .await?;
                    super::list_active_project_probes(connection).await
                }),
            )
            .await
            .unwrap();
            assert_eq!(active.len(), expected, "the source's enabled is {enabled}");
        }

        crate::within(
            crate::Budget::of(1),
            pool.write(async move |conn| {
                super::upsert_project_observability(
                    conn,
                    project_id,
                    &super::UpsertProjectObservabilityParams {
                        namespace: "prod-obs".parse().unwrap(),
                        service_names:
                            crate::types::observability::ObservabilityServiceNames::parse_list([
                                "obs-api",
                            ])
                            .unwrap(),
                        loki_selector: None,
                        tempo_service: None,
                        enabled: false,
                    },
                )
                .await
            }),
        )
        .await
        .unwrap();
        let active_with_disabled_scope = crate::within(
            crate::Budget::of(1),
            pool.read(async move |conn| super::list_active_project_probes(conn).await),
        )
        .await
        .unwrap();
        assert_eq!(active_with_disabled_scope.len(), 0);

        crate::within(
            crate::Budget::of(1),
            pool.write(async move |conn| {
                super::upsert_project_observability(
                    conn,
                    project_id,
                    &super::UpsertProjectObservabilityParams {
                        namespace: "prod-obs".parse().unwrap(),
                        service_names:
                            crate::types::observability::ObservabilityServiceNames::parse_list([
                                "obs-api",
                                "obs-worker",
                            ])
                            .unwrap(),
                        loki_selector: None,
                        tempo_service: Some("obs-api".parse().unwrap()),
                        enabled: true,
                    },
                )
                .await
            }),
        )
        .await
        .unwrap();

        let updated = crate::within(
            crate::Budget::of(1),
            pool.write(async move |conn| {
                super::update_project_probe(
                    conn,
                    probe.id,
                    &super::UpsertProjectProbeParams {
                        name: "http-5xx-rate".parse().unwrap(),
                        feed_id,
                        spec: crate::types::observability::ValidatedProbeSpec::try_new(
                            crate::types::observability::ProjectProbeKind::Metrics,
                            crate::types::data_sources::DataSourceFeedType::Prometheus,
                            crate::types::observability::ObservabilityProbeQuery::parse_trimmed(
                                "sum(rate(http_5xx[10m]))",
                            )
                            .unwrap(),
                            Some(
                                crate::types::observability::ProbeThreshold::try_new(
                                    crate::types::observability::ProbeThresholdComparator::Gte,
                                    1.0,
                                )
                                .unwrap(),
                            ),
                            crate::types::observability::ObservabilityWindowSeconds::new(1_800)
                                .unwrap(),
                            crate::types::observability::ProjectProbeSeverity::Critical,
                        )
                        .unwrap(),
                        enabled: true,
                    },
                )
                .await
            }),
        )
        .await
        .unwrap();
        assert_eq!(updated.severity, crate::types::observability::ProjectProbeSeverity::Critical);

        let disabled = crate::within(
            crate::Budget::of(1),
            pool.write(async move |conn| {
                super::set_project_probe_enabled(conn, probe_id, false).await
            }),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(!disabled.enabled);

        let active_after_disable = crate::within(
            crate::Budget::of(1),
            pool.read(async move |conn| super::list_active_project_probes(conn).await),
        )
        .await
        .unwrap();
        assert_eq!(active_after_disable.len(), 0);

        let deleted = crate::within(
            crate::Budget::of(1),
            pool.write(async move |conn| {
                super::delete_project_probe_by_public_id(conn, probe_id).await
            }),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(deleted.public_id, probe_id);

        let listed = crate::within(
            crate::Budget::of(1),
            pool.read(async move |conn| super::list_project_probes(conn, project_id).await),
        )
        .await
        .unwrap();
        assert_eq!(listed.len(), 0);
    }

    #[tokio::test]
    async fn postgres_check_constraints_reject_illegal_observability_states() {
        let test_db = crate::testing::test_database().await;
        let (client, connection) =
            tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(1).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| seed_feeds(connection).await),
        )
        .await
        .unwrap();

        let row = client
            .query_one(
                "INSERT INTO projects (
                   public_id, slug, github_owner, github_repo, default_branch, visibility,
                   trusted_authors_only, trusted_authors, allow_forks, default_labels,
                   enabled, created_at, updated_at
                 ) VALUES (
                   '01900000-0000-7000-8000-000000000201'::uuidv7,
                   'check-obs', 'acme', 'check-obs', 'main', 'public',
                   false, ARRAY[]::text[], false, ARRAY[]::text[],
                   true, now(), now()
                 ) RETURNING id",
                &[],
            )
            .await
            .unwrap();
        let project_id: i64 = row.get(0);

        let bad_sql_cases = [
            "INSERT INTO project_observability (
               project_id, namespace, service_names, loki_selector, tempo_service,
               enabled, created_at, updated_at
             ) VALUES ($1, 'BadUpper', ARRAY[]::text[], NULL, NULL, true, now(), now())",
            "INSERT INTO project_observability (
               project_id, namespace, service_names, loki_selector, tempo_service,
               enabled, created_at, updated_at
             ) VALUES ($1, 'default', ARRAY['dup', 'dup']::text[], NULL, NULL, true, now(), now())",
            "INSERT INTO project_observability (
               project_id, namespace, service_names, loki_selector, tempo_service,
               enabled, created_at, updated_at
             ) VALUES ($1, 'default', ARRAY[]::text[], '{}', NULL, true, now(), now())",
            "INSERT INTO project_observability (
               project_id, namespace, service_names, loki_selector, tempo_service,
               enabled, created_at, updated_at
             ) VALUES ($1, 'default', ARRAY[]::text[], '{   }', NULL, true, now(), now())",
            "INSERT INTO project_probes (
               public_id, project_id, name, kind, feed_type, feed_id, query,
               threshold_value, threshold_comparator, window_seconds, severity,
               enabled, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000207'::uuidv7,
               $1, 'lead-nl', 'metrics', 'prometheus',
               (SELECT id FROM data_source_feeds WHERE feed_type = 'prometheus'),
               E'\nup',
               NULL, NULL, 300, 'warning', true, now(), now()
             )",
            "INSERT INTO project_probes (
               public_id, project_id, name, kind, feed_type, feed_id, query,
               threshold_value, threshold_comparator, window_seconds, severity,
               enabled, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000208'::uuidv7,
               $1, 'lead-tab', 'metrics', 'prometheus',
               (SELECT id FROM data_source_feeds WHERE feed_type = 'prometheus'),
               E'\tup',
               NULL, NULL, 300, 'warning', true, now(), now()
             )",
            "INSERT INTO project_probes (
               public_id, project_id, name, kind, feed_type, feed_id, query,
               threshold_value, threshold_comparator, window_seconds, severity,
               enabled, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000202'::uuidv7,
               $1, 'bad-ds', 'metrics', 'loki',
               (SELECT id FROM data_source_feeds WHERE feed_type = 'loki'),
               'up',
               0.0, 'gt', 300, 'warning', true, now(), now()
             )",
            "INSERT INTO project_probes (
               public_id, project_id, name, kind, feed_type, feed_id, query,
               threshold_value, threshold_comparator, window_seconds, severity,
               enabled, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000203'::uuidv7,
               $1, 'half-thresh', 'metrics', 'prometheus',
               (SELECT id FROM data_source_feeds WHERE feed_type = 'prometheus'),
               'up',
               1.0, NULL, 300, 'warning', true, now(), now()
             )",
            "INSERT INTO project_probes (
               public_id, project_id, name, kind, feed_type, feed_id, query,
               threshold_value, threshold_comparator, window_seconds, severity,
               enabled, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000204'::uuidv7,
               $1, 'nan-thresh', 'metrics', 'prometheus',
               (SELECT id FROM data_source_feeds WHERE feed_type = 'prometheus'),
               'up',
               'NaN'::float8, 'gt', 300, 'warning', true, now(), now()
             )",
            "INSERT INTO project_probes (
               public_id, project_id, name, kind, feed_type, feed_id, query,
               threshold_value, threshold_comparator, window_seconds, severity,
               enabled, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000205'::uuidv7,
               $1, 'log-thresh', 'logs', 'loki',
               (SELECT id FROM data_source_feeds WHERE feed_type = 'loki'),
               '{namespace=\"default\"}',
               5.0, 'gt', 300, 'warning', true, now(), now()
             )",
            "INSERT INTO project_probes (
               public_id, project_id, name, kind, feed_type, feed_id, query,
               threshold_value, threshold_comparator, window_seconds, severity,
               enabled, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000206'::uuidv7,
               $1, 'bad-window', 'metrics', 'prometheus',
               (SELECT id FROM data_source_feeds WHERE feed_type = 'prometheus'),
               'up',
               NULL, NULL, 10, 'warning', true, now(), now()
             )",
        ];

        for (index, sql) in bad_sql_cases.iter().enumerate() {
            let err = client.execute(*sql, &[&project_id]).await;
            assert!(err.is_err(), "expected constraint failure on case {index}");
        }

        client
            .execute(
                "INSERT INTO project_observability (
                   project_id, namespace, service_names, loki_selector, tempo_service,
                   enabled, created_at, updated_at
                 ) VALUES ($1, 'default', ARRAY[]::text[], NULL, NULL, true, now(), now())",
                &[&project_id],
            )
            .await
            .unwrap();
        let immut_obs = client
            .execute(
                "UPDATE project_observability
                 SET created_at = created_at - interval '1 second'
                 WHERE project_id = $1",
                &[&project_id],
            )
            .await;
        assert!(immut_obs.is_err(), "created_at must be immutable on project_observability");

        for index in 0..64_u32 {
            let uuid = format!("01900000-0000-7000-8000-00000000{:04x}", index + 0x0300);
            let name = format!("probe-{index}");
            client
                .execute(
                    "INSERT INTO project_probes (
                       public_id, project_id, name, kind, feed_type, feed_id, query,
                       threshold_value, threshold_comparator, window_seconds, severity,
                       enabled, created_at, updated_at
                     ) VALUES (
                       $1::text::uuidv7, $2, $3::text::sentinel_probe_name, 'metrics', 'prometheus',
                       (SELECT id FROM data_source_feeds WHERE feed_type = 'prometheus'),
                       'up', NULL, NULL, 300, 'warning', true, now(), now()
                     )",
                    &[&uuid, &project_id, &name],
                )
                .await
                .unwrap();
        }
        let over_limit = client
            .execute(
                "INSERT INTO project_probes (
                   public_id, project_id, name, kind, feed_type, feed_id, query,
                   threshold_value, threshold_comparator, window_seconds, severity,
                   enabled, created_at, updated_at
                 ) VALUES (
                   '01900000-0000-7000-8000-0000000003ff'::uuidv7,
                   $1, 'probe-64', 'metrics', 'prometheus',
                   (SELECT id FROM data_source_feeds WHERE feed_type = 'prometheus'),
                   'up',
                   NULL, NULL, 300, 'warning', true, now(), now()
                 )",
                &[&project_id],
            )
            .await;
        assert!(over_limit.is_err(), "65th probe must violate project_probes_per_project_limit");

        let immut_probe = client
            .execute(
                "UPDATE project_probes
                 SET created_at = created_at - interval '1 second'
                 WHERE project_id = $1 AND name = 'probe-0'",
                &[&project_id],
            )
            .await;
        assert!(immut_probe.is_err(), "created_at must be immutable on project_probes");
    }
}
