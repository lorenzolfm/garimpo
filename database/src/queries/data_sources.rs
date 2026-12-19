use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const DATA_SOURCES_MAX: u16 = 16;
pub const FEEDS_PER_DATA_SOURCE_MAX: u16 = 64;
pub const FEED_USERS_LISTED_MAX: u16 = 20;

const FEEDS_LISTED_MAX: u16 = DATA_SOURCES_MAX * FEEDS_PER_DATA_SOURCE_MAX * 2;

const fn nonzero(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(value) => value,
        None => unreachable!(),
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::data_sources, check_for_backend(diesel::pg::Pg))]
pub struct DataSourceRow {
    pub id: crate::types::DataSourceId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::data_sources::DataSourceName,
    pub kind: crate::types::data_sources::DataSourceKind,
    pub base_url: crate::types::data_sources::DataSourceBaseUrl,
    pub token_access: crate::types::data_sources::DataSourceTokenAccess,
    pub enabled: bool,
    pub last_checked_at: time::OffsetDateTime,
    pub last_check_outcome: crate::types::data_sources::DataSourceCheckOutcome,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::data_sources, check_for_backend(diesel::pg::Pg))]
pub struct SealedConnection {
    pub id: crate::types::DataSourceId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::data_sources::DataSourceName,
    pub base_url: crate::types::data_sources::DataSourceBaseUrl,
    pub token: crate::types::SealedBytea<seal::Sensitive>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::data_source_feeds, check_for_backend(diesel::pg::Pg))]
pub struct DataSourceFeedRow {
    pub id: crate::types::DataSourceFeedId,
    pub public_id: crate::types::Uuidv7,
    pub data_source_id: crate::types::DataSourceId,
    pub uid: crate::types::data_sources::DataSourceFeedUid,
    pub name: crate::types::data_sources::DataSourceFeedName,
    pub feed_type: crate::types::data_sources::DataSourceFeedType,
    pub missing_since: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::data_sources, check_for_backend(diesel::pg::Pg))]
pub struct FeedSource {
    pub id: crate::types::DataSourceId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::data_sources::DataSourceName,
    pub enabled: bool,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct FeedRef {
    #[diesel(embed)]
    pub feed: DataSourceFeedRow,
    #[diesel(embed)]
    pub source: FeedSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFeed {
    pub uid: crate::types::data_sources::DataSourceFeedUid,
    pub name: crate::types::data_sources::DataSourceFeedName,
    pub feed_type: crate::types::data_sources::DataSourceFeedType,
}

impl FoundFeed {
    fn is(&self, row: &DataSourceFeedRow) -> bool {
        self.uid == row.uid && self.feed_type == row.feed_type
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InsertDataSource {
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::data_sources::DataSourceName,
    pub base_url: crate::types::data_sources::DataSourceBaseUrl,
    pub token: crate::types::SealedBytea<seal::Sensitive>,
    pub token_access: crate::types::data_sources::DataSourceTokenAccess,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct FeedUser {
    #[diesel(select_expression = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
    #[diesel(select_expression = crate::schema::project_probes::name)]
    pub probe_name: crate::types::sentinel::SentinelProbeName,
}

#[must_use]
pub fn is_name_conflict(error: &crate::Error) -> bool {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) => info.constraint_name() == Some("data_sources_name_unique"),
        _ => false,
    }
}

#[must_use]
pub fn is_limit_exceeded(error: &crate::Error) -> bool {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::CheckViolation,
            info,
        )) => info.constraint_name() == Some("data_sources_limit"),
        _ => false,
    }
}

pub async fn list_data_sources(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<DataSourceRow>, crate::Error> {
    crate::schema::data_sources::table
        .order(crate::schema::data_sources::name.asc())
        .select(DataSourceRow::as_select())
        .load_up_to(connection, const { nonzero(DATA_SOURCES_MAX) })
        .await
}

pub async fn list_feeds(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<FeedRef>, crate::Error> {
    crate::schema::data_source_feeds::table
        .inner_join(crate::schema::data_sources::table)
        .order((
            crate::schema::data_sources::name.asc(),
            crate::schema::data_source_feeds::feed_type.asc(),
            crate::schema::data_source_feeds::uid.asc(),
        ))
        .select(FeedRef::as_select())
        .load_up_to(connection, const { nonzero(FEEDS_LISTED_MAX) })
        .await
}

pub async fn get_data_source(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<DataSourceRow>, crate::Error> {
    crate::schema::data_sources::table
        .filter(crate::schema::data_sources::public_id.eq(public_id))
        .select(DataSourceRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_sealed_connection(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<SealedConnection>, crate::Error> {
    crate::schema::data_sources::table
        .filter(crate::schema::data_sources::public_id.eq(public_id))
        .select(SealedConnection::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_sealed_connections(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::DataSourceId],
) -> Result<Vec<SealedConnection>, crate::Error> {
    crate::schema::data_sources::table
        .filter(crate::schema::data_sources::id.eq_any(ids))
        .order(crate::schema::data_sources::id.asc())
        .select(SealedConnection::as_select())
        .load_up_to(connection, const { nonzero(DATA_SOURCES_MAX) })
        .await
}

pub async fn get_feed(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<FeedRef>, crate::Error> {
    crate::schema::data_source_feeds::table
        .inner_join(crate::schema::data_sources::table)
        .filter(crate::schema::data_source_feeds::public_id.eq(public_id))
        .select(FeedRef::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_feed_by_id(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::DataSourceFeedId,
) -> Result<Option<FeedRef>, crate::Error> {
    crate::schema::data_source_feeds::table
        .inner_join(crate::schema::data_sources::table)
        .filter(crate::schema::data_source_feeds::id.eq(id))
        .select(FeedRef::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn lock_data_source(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<DataSourceRow>, crate::Error> {
    crate::schema::data_sources::table
        .filter(crate::schema::data_sources::public_id.eq(public_id))
        .select(DataSourceRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

pub async fn lock_feeds(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::DataSourceId,
) -> Result<(), crate::Error> {
    let locked: Vec<crate::types::DataSourceFeedId> = crate::schema::data_source_feeds::table
        .filter(crate::schema::data_source_feeds::data_source_id.eq(id))
        .order(crate::schema::data_source_feeds::id.asc())
        .select(crate::schema::data_source_feeds::id)
        .for_update()
        .load_up_to(connection, const { nonzero(FEEDS_LISTED_MAX) })
        .await?;
    drop(locked);
    Ok(())
}

pub async fn insert_data_source(
    connection: &mut crate::WriteConnection<'_>,
    params: &InsertDataSource,
) -> Result<DataSourceRow, crate::Error> {
    let now = connection.now().get();
    diesel::insert_into(crate::schema::data_sources::table)
        .values((
            crate::schema::data_sources::public_id.eq(params.public_id),
            crate::schema::data_sources::name.eq(&params.name),
            crate::schema::data_sources::kind
                .eq(crate::types::data_sources::DataSourceKind::Grafana),
            crate::schema::data_sources::base_url.eq(&params.base_url),
            crate::schema::data_sources::token.eq(&params.token),
            crate::schema::data_sources::token_access.eq(params.token_access),
            crate::schema::data_sources::enabled.eq(true),
            crate::schema::data_sources::last_checked_at.eq(now),
            crate::schema::data_sources::last_check_outcome
                .eq(crate::types::data_sources::DataSourceCheckOutcome::Healthy),
            crate::schema::data_sources::created_at.eq(now),
            crate::schema::data_sources::updated_at.eq(now),
        ))
        .returning(DataSourceRow::as_select())
        .get_one(connection)
        .await
}

pub async fn set_data_source_name_and_enabled(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::DataSourceId,
    name: &crate::types::data_sources::DataSourceName,
    enabled: bool,
) -> Result<DataSourceRow, crate::Error> {
    let now = connection.now().get();
    diesel::update(crate::schema::data_sources::table.find(id))
        .set((
            crate::schema::data_sources::name.eq(name),
            crate::schema::data_sources::enabled.eq(enabled),
            crate::schema::data_sources::updated_at.eq(
                crate::queries::sql_functions::greatest_timestamptz(
                    crate::schema::data_sources::updated_at,
                    now,
                ),
            ),
        ))
        .returning(DataSourceRow::as_select())
        .get_one(connection)
        .await
}

pub async fn set_data_source_token(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::DataSourceId,
    token: &crate::types::SealedBytea<seal::Sensitive>,
) -> Result<(), crate::Error> {
    let now = connection.now().get();
    diesel::update(crate::schema::data_sources::table.find(id))
        .set((
            crate::schema::data_sources::token.eq(token),
            crate::schema::data_sources::updated_at.eq(
                crate::queries::sql_functions::greatest_timestamptz(
                    crate::schema::data_sources::updated_at,
                    now,
                ),
            ),
        ))
        .execute_one(connection)
        .await
}

pub async fn record_check(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::DataSourceId,
    outcome: crate::types::data_sources::DataSourceCheckOutcome,
    token_access: Option<crate::types::data_sources::DataSourceTokenAccess>,
) -> Result<DataSourceRow, crate::Error> {
    let now = connection.now().get();
    diesel::update(crate::schema::data_sources::table.find(id))
        .set((
            crate::schema::data_sources::last_check_outcome.eq(outcome),
            crate::schema::data_sources::last_checked_at.eq(
                crate::queries::sql_functions::greatest_timestamptz(
                    crate::schema::data_sources::last_checked_at,
                    now,
                ),
            ),
            token_access.map(|access| crate::schema::data_sources::token_access.eq(access)),
        ))
        .returning(DataSourceRow::as_select())
        .get_one(connection)
        .await
}

pub async fn delete_data_source(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::DataSourceId,
) -> Result<(), crate::Error> {
    diesel::delete(crate::schema::data_sources::table.find(id)).execute_one(connection).await
}

pub async fn list_feed_users(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::DataSourceId,
) -> Result<Vec<FeedUser>, crate::Error> {
    crate::schema::project_probes::table
        .inner_join(crate::schema::projects::table)
        .inner_join(crate::schema::data_source_feeds::table)
        .filter(crate::schema::data_source_feeds::data_source_id.eq(id))
        .order((crate::schema::projects::slug.asc(), crate::schema::project_probes::name.asc()))
        .select(FeedUser::as_select())
        .load_up_to(connection, const { nonzero(FEED_USERS_LISTED_MAX) })
        .await
}

fn within_limit<'a>(
    known: &[DataSourceFeedRow],
    used: &[crate::types::DataSourceFeedId],
    found: &'a [FoundFeed],
) -> Vec<&'a FoundFeed> {
    let mut kept: Vec<&FoundFeed> = found.iter().collect();
    kept.sort_by_key(|feed| match known.iter().find(|row| feed.is(row)) {
        Some(row) if used.contains(&row.id) => 0_u8,
        Some(_) => 1,
        None => 2,
    });
    kept.truncate(usize::from(FEEDS_PER_DATA_SOURCE_MAX));
    kept
}

pub async fn save_feeds(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::DataSourceId,
    found: &[FoundFeed],
) -> Result<Vec<DataSourceFeedRow>, crate::Error> {
    assert_ne!(found, []);
    let now = connection.now();
    let known: Vec<DataSourceFeedRow> = feeds_of(connection, id).await?;
    let known_ids: Vec<crate::types::DataSourceFeedId> = known.iter().map(|row| row.id).collect();
    let used: Vec<crate::types::DataSourceFeedId> = crate::schema::project_probes::table
        .filter(crate::schema::project_probes::feed_id.eq_any(&known_ids))
        .select(crate::schema::project_probes::feed_id)
        .distinct()
        .load_up_to(connection, const { nonzero(FEEDS_LISTED_MAX) })
        .await?;
    let kept = within_limit(&known, &used, found);
    let (missing, unused): (Vec<_>, Vec<_>) = known
        .iter()
        .filter(|row| !kept.iter().any(|feed| feed.is(row)))
        .map(|row| row.id)
        .partition(|gone| used.contains(gone));
    diesel::delete(
        crate::schema::data_source_feeds::table
            .filter(crate::schema::data_source_feeds::id.eq_any(&unused)),
    )
    .execute_at_most(connection, unused.len())
    .await?;
    diesel::update(
        crate::schema::data_source_feeds::table
            .filter(crate::schema::data_source_feeds::id.eq_any(&missing))
            .filter(crate::schema::data_source_feeds::missing_since.is_null()),
    )
    .set((
        crate::schema::data_source_feeds::missing_since.eq(now.get()),
        crate::schema::data_source_feeds::updated_at.eq(now.get()),
    ))
    .execute_at_most(connection, missing.len())
    .await?;

    for feed in &kept {
        if known.iter().any(|row| missing.contains(&row.id) && row.uid == feed.uid) {
            continue;
        }
        diesel::insert_into(crate::schema::data_source_feeds::table)
            .values((
                crate::schema::data_source_feeds::public_id.eq(crate::types::Uuidv7::new(now)),
                crate::schema::data_source_feeds::data_source_id.eq(id),
                crate::schema::data_source_feeds::uid.eq(&feed.uid),
                crate::schema::data_source_feeds::name.eq(&feed.name),
                crate::schema::data_source_feeds::feed_type.eq(feed.feed_type),
                crate::schema::data_source_feeds::created_at.eq(now.get()),
                crate::schema::data_source_feeds::updated_at.eq(now.get()),
            ))
            .on_conflict((
                crate::schema::data_source_feeds::data_source_id,
                crate::schema::data_source_feeds::uid,
            ))
            .do_update()
            .set((
                crate::schema::data_source_feeds::name.eq(&feed.name),
                crate::schema::data_source_feeds::missing_since.eq(None::<time::OffsetDateTime>),
                crate::schema::data_source_feeds::updated_at.eq(
                    crate::queries::sql_functions::greatest_timestamptz(
                        crate::schema::data_source_feeds::updated_at,
                        now.get(),
                    ),
                ),
            ))
            .execute_one(connection)
            .await?;
    }
    let saved = feeds_of(connection, id).await?;
    assert!(saved.iter().filter(|row| row.missing_since.is_none()).count() <= kept.len());
    Ok(saved)
}

pub async fn feeds_of(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::DataSourceId,
) -> Result<Vec<DataSourceFeedRow>, crate::Error> {
    crate::schema::data_source_feeds::table
        .filter(crate::schema::data_source_feeds::data_source_id.eq(id))
        .order((
            crate::schema::data_source_feeds::feed_type.asc(),
            crate::schema::data_source_feeds::uid.asc(),
        ))
        .select(DataSourceFeedRow::as_select())
        .load_up_to(connection, const { nonzero(FEEDS_LISTED_MAX) })
        .await
}

#[cfg(test)]
mod tests {
    const PROJECT: &str = "INSERT INTO projects (
        public_id, slug, github_owner, github_repo, default_branch, visibility,
        trusted_authors_only, trusted_authors, allow_forks, default_labels,
        enabled, created_at, updated_at
      ) VALUES (
        '01900000-0000-7000-8000-000000000201'::uuidv7, 'elo', 'acme', 'elo', 'main', 'public',
        false, ARRAY[]::text[], false, ARRAY[]::text[], true, now(), now()
      )";

    async fn setup() -> (crate::testing::TestDatabase, crate::Pool, tokio_postgres::Client) {
        let test_database = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_database.url(),
            std::num::NonZeroU16::new(2).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        client.batch_execute(PROJECT).await.unwrap();
        (test_database, pool, client)
    }

    fn found(
        uid: &str,
        name: &str,
        feed_type: crate::types::data_sources::DataSourceFeedType,
    ) -> super::FoundFeed {
        super::FoundFeed { uid: uid.parse().unwrap(), name: name.parse().unwrap(), feed_type }
    }

    async fn insert(
        connection: &mut crate::WriteConnection<'_>,
        name: &str,
    ) -> Result<super::DataSourceRow, crate::Error> {
        let token: seal::Ciphertext<seal::Sensitive> =
            seal::Seal::seal(&seal::testing::cipher(), "a token").unwrap();
        let public_id = crate::types::Uuidv7::new(connection.now());
        super::insert_data_source(
            connection,
            &super::InsertDataSource {
                public_id,
                name: name.parse().unwrap(),
                base_url: "https://grafana.example.com".parse().unwrap(),
                token: crate::types::SealedBytea::from(&token),
                token_access: crate::types::data_sources::DataSourceTokenAccess::Viewer,
            },
        )
        .await
    }

    async fn probe_on(client: &tokio_postgres::Client, feed: crate::types::DataSourceFeedId) {
        client
            .execute(
                "INSERT INTO project_probes (
                   public_id, project_id, name, kind, feed_type, feed_id, query,
                   window_seconds, severity, enabled, created_at, updated_at
                 ) SELECT '01900000-0000-7000-8000-000000000301'::uuidv7, p.id, 'errors',
                     'logs', f.feed_type, f.id, '{app=\"elo\"}', 300, 'warning', true, now(), now()
                   FROM projects p, data_source_feeds f WHERE f.id = $1",
                &[&*feed],
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_check_adds_renames_and_drops_feeds_and_keeps_the_used_ones_as_missing() {
        let (_test_database, pool, client) = setup().await;
        let loki = crate::types::data_sources::DataSourceFeedType::Loki;
        let tempo = crate::types::data_sources::DataSourceFeedType::Tempo;
        let prometheus = crate::types::data_sources::DataSourceFeedType::Prometheus;

        let (source, first) = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let source = insert(connection, "homelab").await?;
                let feeds = [found("loki", "Loki", loki), found("tempo", "Tempo", tempo)];
                let saved = super::save_feeds(connection, source.id, &feeds).await?;
                Ok((source, saved))
            }),
        )
        .await
        .unwrap();
        let used = first.iter().find(|feed| feed.uid.as_str() == "loki").unwrap().id;
        probe_on(&client, used).await;

        let second = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let feeds = [found("mimir", "Mimir", prometheus), found("loki", "Moved", tempo)];
                super::save_feeds(connection, source.id, &feeds).await
            }),
        )
        .await
        .unwrap();
        let seen: Vec<(&str, &str, bool)> = second
            .iter()
            .map(|feed| (feed.uid.as_str(), feed.name.as_str(), feed.missing_since.is_some()))
            .collect();
        assert_eq!(seen, [("mimir", "Mimir", false), ("loki", "Loki", true)]);

        let third = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let feeds = [found("loki", "Loki 2", loki)];
                super::save_feeds(connection, source.id, &feeds).await
            }),
        )
        .await
        .unwrap();
        assert_eq!(third.len(), 1);
        assert_eq!((third[0].id, third[0].name.as_str()), (used, "Loki 2"));
        assert_eq!(third[0].missing_since, None);
    }

    #[tokio::test]
    async fn feeds_over_the_limit_never_push_out_the_saved_ones() {
        let (_test_database, pool, client) = setup().await;
        let loki = crate::types::data_sources::DataSourceFeedType::Loki;
        let save = async |source: crate::types::DataSourceId, feeds: &[super::FoundFeed]| {
            crate::within(
                crate::Budget::of(1),
                pool.write(async |connection| super::save_feeds(connection, source, feeds).await),
            )
            .await
            .unwrap()
        };
        let source = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| insert(connection, "homelab").await),
        )
        .await
        .unwrap()
        .id;
        let saved = [found("y-saved", "Saved", loki), found("z-used", "Used", loki)];
        let first = save(source, &saved).await;
        let used = first.iter().find(|feed| feed.uid.as_str() == "z-used").unwrap().id;
        probe_on(&client, used).await;

        let max = usize::from(super::FEEDS_PER_DATA_SOURCE_MAX);
        let mut grown: Vec<super::FoundFeed> =
            (0..max).map(|index| found(&format!("a-{index}"), "New", loki)).collect();
        grown.extend(saved);
        let second = save(source, &grown).await;

        assert_eq!(second.len(), max);
        assert!(second.iter().all(|feed| feed.missing_since.is_none()));
        for feed in &first {
            assert!(second.contains(feed), "{feed:?}");
        }
    }

    #[tokio::test]
    async fn a_source_that_probes_use_is_named_by_them_and_never_deleted() {
        let (_test_database, pool, client) = setup().await;
        let loki = crate::types::data_sources::DataSourceFeedType::Loki;
        let (source, feeds) = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let source = insert(connection, "homelab").await?;
                let feeds = [found("loki", "Loki", loki)];
                let saved = super::save_feeds(connection, source.id, &feeds).await?;
                Ok((source, saved))
            }),
        )
        .await
        .unwrap();
        probe_on(&client, feeds[0].id).await;

        let users = crate::within(
            crate::Budget::of(1),
            pool.read(async |connection| super::list_feed_users(connection, source.id).await),
        )
        .await
        .unwrap();
        let named: Vec<(&str, &str)> = users
            .iter()
            .map(|user| (user.project_slug.as_str(), user.probe_name.as_str()))
            .collect();
        assert_eq!(named, [("elo", "errors")]);

        let refused = client.execute("DELETE FROM data_sources", &[]).await.unwrap_err();
        let refused = refused.as_db_error().unwrap();
        assert_eq!(refused.constraint(), Some("project_probes_feed_fkey"));

        client.batch_execute("DELETE FROM project_probes").await.unwrap();
        client.batch_execute("DELETE FROM data_sources").await.unwrap();
        let left = client.query_one("SELECT count(*) FROM data_source_feeds", &[]).await.unwrap();
        assert_eq!(left.get::<_, i64>(0), 0);
    }

    #[tokio::test]
    async fn names_are_unique_and_the_number_of_sources_is_limited() {
        let (_test_database, pool, _client) = setup().await;
        let add = async |name: &str| {
            crate::within(
                crate::Budget::of(1),
                pool.write(async |connection| insert(connection, name).await),
            )
            .await
        };
        for index in 0..super::DATA_SOURCES_MAX - 1 {
            add(&format!("source-{index}")).await.unwrap();
        }

        assert!(super::is_name_conflict(&add("source-0").await.unwrap_err()));
        add("the-last").await.unwrap();
        assert!(super::is_limit_exceeded(&add("one-more").await.unwrap_err()));
    }

    #[tokio::test]
    async fn postgres_refuses_what_a_data_source_can_not_be() {
        let (_test_database, pool, client) = setup().await;
        let loki = crate::types::data_sources::DataSourceFeedType::Loki;
        let source = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let source = insert(connection, "homelab").await?;
                let feeds = [found("loki", "Loki", loki)];
                super::save_feeds(connection, source.id, &feeds).await?;
                Ok(source)
            }),
        )
        .await
        .unwrap();
        assert!(*source.id > 0);

        let mut accepted = Vec::new();
        for sql in [
            "UPDATE data_sources SET base_url = 'https://evil.example.com'",
            "UPDATE data_sources SET public_id = '01900000-0000-7000-8000-0000000000ff'::uuidv7",
            "UPDATE data_sources SET name = 'Home Lab'",
            "UPDATE data_sources SET token = decode('0002', 'hex')",
            "UPDATE data_sources SET last_checked_at = last_checked_at - interval '1 second'",
            "UPDATE data_source_feeds SET feed_type = 'tempo'",
            "UPDATE data_source_feeds SET uid = 'other'",
            "UPDATE data_source_feeds SET name = ''",
            "INSERT INTO data_source_feeds
               (public_id, data_source_id, uid, name, feed_type, created_at, updated_at)
             SELECT '01900000-0000-7000-8000-0000000000fe'::uuidv7, id, 'loki', 'Loki', 'loki',
                    now(), now() FROM data_sources",
            "INSERT INTO project_probes (public_id, project_id, name, kind, feed_type, feed_id,
               query, window_seconds, severity, enabled, created_at, updated_at)
             SELECT '01900000-0000-7000-8000-0000000000fd'::uuidv7, p.id, 'wrong-kind', 'metrics',
                    'loki', f.id, 'up', 300, 'warning', true, now(), now()
               FROM projects p, data_source_feeds f",
            "INSERT INTO project_probes (public_id, project_id, name, kind, feed_type, feed_id,
               query, window_seconds, severity, enabled, created_at, updated_at)
             SELECT '01900000-0000-7000-8000-0000000000fc'::uuidv7, p.id, 'wrong-type', 'metrics',
                    'prometheus', f.id, 'up', 300, 'warning', true, now(), now()
               FROM projects p, data_source_feeds f",
        ] {
            if client.execute(sql, &[]).await.is_ok() {
                accepted.push(sql);
            }
        }
        assert!(accepted.is_empty(), "{}", accepted.join("\n"));
    }
}
