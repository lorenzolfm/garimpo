macro_rules! shapes_of_one_value {
    ($($type:ty),+ $(,)?) => {
        $(impl database_runtime::Shape for $type {})+
    };
}

shapes_of_one_value!(
    crate::schema::sql_types::AdminEmailLowerBlindIndex,
    crate::schema::sql_types::AdminRecoveryCodeBlindIndex,
    crate::schema::sql_types::CiConfigToml,
    crate::schema::sql_types::ContextKind,
    crate::schema::sql_types::GitCommit,
    crate::schema::sql_types::InsightFingerprint,
    crate::schema::sql_types::InsightMetric,
    crate::schema::sql_types::InsightScopeKind,
    crate::schema::sql_types::InsightSignalKind,
    crate::schema::sql_types::InsightState,
    crate::schema::sql_types::InsightTitle,
    crate::schema::sql_types::JobName,
    crate::schema::sql_types::JobState,
    crate::schema::sql_types::KeyCheckBlindIndex,
    crate::schema::sql_types::NixStoreHash,
    crate::schema::sql_types::SentinelRepo,
    crate::schema::sql_types::Sha256,
    crate::schema::sql_types::NonNegativeBigint,
    crate::schema::sql_types::NonNegativeInteger,
    crate::schema::sql_types::NonNegativeSmallint,
    crate::schema::sql_types::PositiveBigint,
    crate::schema::sql_types::PositiveInteger,
    crate::schema::sql_types::PositiveSmallint,
    crate::schema::sql_types::RunState,
    crate::schema::sql_types::SealedRegular,
    crate::schema::sql_types::SealedSensitive,
    crate::schema::sql_types::Tautology,
    crate::schema::sql_types::Uuidv7,
    crate::schema::sql_types::WebpImage,
    crate::schema::sql_types::WorkerArch,
    crate::schema::sql_types::WorkerStatus,
    crate::sql_functions::DueProjectFindingSql,
    crate::sql_functions::PullRequestAuthorCountSql,
    crate::sql_functions::RecentJobDurationSql,
);
