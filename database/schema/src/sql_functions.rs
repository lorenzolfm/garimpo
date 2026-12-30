diesel::define_sql_function! {
    #[sql_name = "starts_with"]
    fn artifact_path_starts_with(
        path: crate::schema::sql_types::ArtifactRelativePath,
        prefix: diesel::sql_types::Text,
    ) -> diesel::sql_types::Bool;
}

diesel::define_sql_function! {
    fn job_step_policy(
        kind: crate::schema::sql_types::JobKind,
        spec_json: diesel::sql_types::Jsonb,
    ) -> diesel::sql_types::Jsonb;
}

diesel::define_sql_function! {
    fn job_matrix_capacity_available(
        run_id: diesel::sql_types::BigInt,
        matrix_group: diesel::sql_types::Nullable<crate::schema::sql_types::JobName>,
        max_parallel: diesel::sql_types::Nullable<crate::schema::sql_types::PositiveSmallint>,
    ) -> diesel::sql_types::Bool;
}

diesel::define_sql_function! {
    fn ready_successor(
        candidate: diesel::sql_types::BigInt,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::BigInt>;
}

diesel::define_sql_function! {
    fn worker_rooted_nix_runs(
        target_worker: diesel::sql_types::BigInt,
    ) -> diesel::sql_types::Integer;
}

diesel::define_sql_function! {
    fn worker_accepts_commit(
        rule: crate::schema::sql_types::WorkerCodeRule,
        named: diesel::sql_types::Nullable<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        >,
        run_project_id: diesel::sql_types::BigInt,
        run_head_sha: crate::schema::sql_types::GitCommit,
    ) -> diesel::sql_types::Bool;
}

diesel::define_sql_function! {
    fn slot_worker_name(
        target_run_id: diesel::sql_types::BigInt,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Text>;
}

diesel::define_sql_function! {
    fn job_queued_at(
        run_id: diesel::sql_types::BigInt,
        dependencies: diesel::sql_types::Array<
            diesel::sql_types::Nullable<diesel::sql_types::Text>,
        >,
        policy: diesel::sql_types::Jsonb,
        attempts: crate::schema::sql_types::NonNegativeSmallint,
        check_id: diesel::sql_types::Nullable<crate::schema::sql_types::PositiveBigint>,
        created: diesel::sql_types::Timestamptz,
        updated: diesel::sql_types::Timestamptz,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>;
}

diesel::define_sql_function! {
    fn job_secret_names(
        kind: crate::schema::sql_types::JobKind,
        spec_json: diesel::sql_types::Jsonb,
    ) -> diesel::sql_types::Array<diesel::sql_types::Text>;
}

diesel::define_sql_function! {
    fn run_may_receive_secrets(
        project_id: diesel::sql_types::BigInt,
        event: crate::schema::sql_types::RunTriggerEvent,
        ref_name: crate::schema::sql_types::GitRefName,
        names: diesel::sql_types::Array<diesel::sql_types::Text>,
    ) -> diesel::sql_types::Bool;
}

diesel::define_sql_function! {
    #[sql_name = "octet_length"]
    fn annotation_octet_length(
        data: crate::schema::sql_types::AnnotationMarkdown,
    ) -> diesel::sql_types::Integer;
}

diesel::define_sql_function! {
    #[sql_name = "octet_length"]
    fn chunk_octet_length(
        data: crate::schema::sql_types::JobLogChunkData,
    ) -> diesel::sql_types::Integer;
}

diesel::define_sql_function! {
    #[aggregate]
    #[sql_name = "max"]
    fn max_non_negative_bigint(
        value: crate::schema::sql_types::NonNegativeBigint,
    ) -> diesel::sql_types::Nullable<crate::schema::sql_types::NonNegativeBigint>;
}

diesel::define_sql_function! {
    fn utc_day(at: diesel::sql_types::Timestamptz) -> diesel::sql_types::Date;
}

diesel::define_sql_function! {
    fn run_failure_cause(
        target_run_id: diesel::sql_types::BigInt,
        target_state: crate::schema::sql_types::RunState,
    ) -> diesel::sql_types::Nullable<crate::schema::sql_types::JobFailureCause>;
}

pub type RunCause = run_failure_cause<crate::schema::runs::id, crate::schema::runs::state>;

#[must_use]
pub fn run_cause() -> RunCause {
    run_failure_cause(crate::schema::runs::id, crate::schema::runs::state)
}

diesel::define_sql_function! {
    #[aggregate]
    #[sql_name = "min"]
    fn min_non_negative_bigint(
        value: crate::schema::sql_types::NonNegativeBigint,
    ) -> diesel::sql_types::Nullable<crate::schema::sql_types::NonNegativeBigint>;
}

diesel::define_sql_function! {
    #[aggregate]
    #[sql_name = "min"]
    fn min_non_negative_integer(
        value: crate::schema::sql_types::NonNegativeInteger,
    ) -> diesel::sql_types::Nullable<crate::schema::sql_types::NonNegativeInteger>;
}

diesel::define_sql_function! {
    #[aggregate]
    #[sql_name = "sum"]
    fn sum_non_negative_bigint(
        value: crate::schema::sql_types::NonNegativeBigint,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Numeric>;
}

diesel::define_sql_function! {
    #[aggregate]
    #[sql_name = "sum"]
    fn sum_nullable_non_negative_bigint(
        value: diesel::sql_types::Nullable<crate::schema::sql_types::NonNegativeBigint>,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Numeric>;
}

#[must_use]
pub fn pg_numeric_to_u64_saturating(value: diesel::pg::data_types::PgNumeric) -> u64 {
    const BASE: u64 = 10_000;
    match value {
        diesel::pg::data_types::PgNumeric::Positive { weight, scale, digits } => {
            assert_eq!(scale, 0, "SUM(non_negative_bigint) has zero fractional scale");
            if digits.is_empty() {
                return 0;
            }
            let Ok(weight_usize) = usize::try_from(weight) else {
                unreachable!("integer SUM(non_negative_bigint) has non-negative weight: {weight}");
            };
            let group_count = weight_usize.checked_add(1).unwrap_or_else(|| unreachable!());
            assert!(
                digits.len() <= group_count,
                "integer SUM(non_negative_bigint) has no fractional groups"
            );
            let mut total = 0_u64;
            for digit in &digits {
                let group = u64::try_from(*digit)
                    .unwrap_or_else(|_| unreachable!("PgNumeric digit is non-negative: {digit}"));
                assert!(group < BASE, "PgNumeric digit is base 10000: {group}");
                total = total.saturating_mul(BASE).saturating_add(group);
            }
            for _ in 0..(group_count - digits.len()) {
                if total == 0 || total == u64::MAX {
                    break;
                }
                total = total.saturating_mul(BASE);
            }
            total
        },
        diesel::pg::data_types::PgNumeric::Negative { .. }
        | diesel::pg::data_types::PgNumeric::NaN => {
            unreachable!("SUM(non_negative_bigint) is never negative or NaN")
        },
    }
}

diesel::define_sql_function! {
    #[sql_name = "concat_ws"]
    fn concat_github_repo_full_name(
        separator: diesel::sql_types::Text,
        owner: crate::schema::sql_types::GithubLogin,
        repo: crate::schema::sql_types::GithubRepoName,
    ) -> diesel::sql_types::Text;
}

diesel::define_sql_function! {
    #[sql_name = "concat"]
    fn branch_ref_name(
        prefix: diesel::sql_types::Text,
        branch: crate::schema::sql_types::NonEmptyText,
    ) -> crate::schema::sql_types::GitRefName;
}

diesel::define_sql_function! {
    #[sql_name = "jsonb_extract_path_text"]
    fn jsonb_extract_path_text(
        target: diesel::sql_types::Jsonb,
        path: diesel::sql_types::Text,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Text>;
}

diesel::define_sql_function! {
    #[sql_name = "regexp_like"]
    fn regexp_like_nullable(
        value: diesel::sql_types::Nullable<diesel::sql_types::Text>,
        pattern: diesel::sql_types::Text,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Bool>;
}

diesel::define_sql_function! {
    #[sql_name = "greatest"]
    fn greatest_with_optional_timestamp(
        left: diesel::sql_types::Timestamptz,
        right: diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>,
    ) -> diesel::sql_types::Timestamptz;
}

diesel::define_sql_function! {
    #[sql_name = "greatest"]
    fn greatest_timestamptz(
        left: diesel::sql_types::Timestamptz,
        right: diesel::sql_types::Timestamptz,
    ) -> diesel::sql_types::Timestamptz;
}

diesel::define_sql_function! {
    #[sql_name = "starts_with"]
    fn insight_fingerprint_starts_with(
        fingerprint: diesel::sql_types::Nullable<
            crate::schema::sql_types::InsightFingerprint,
        >,
        prefix: diesel::sql_types::Text,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Bool>;
}

diesel::define_sql_function! {
    #[sql_name = "is_valid_iana_time_zone"]
    fn is_valid_iana_time_zone(
        tz: diesel::sql_types::Text,
    ) -> diesel::sql_types::Bool;
}

diesel::define_sql_function! {
    #[sql_name = "local_date_in_time_zone"]
    fn local_date_in_time_zone(
        at: diesel::sql_types::Timestamptz,
        time_zone: crate::schema::sql_types::IanaTimeZone,
    ) -> diesel::sql_types::Date;
}

diesel::define_sql_function! {
    #[sql_name = "local_timestamp_in_time_zone"]
    fn local_timestamp_in_time_zone(
        at: diesel::sql_types::Timestamptz,
        time_zone: crate::schema::sql_types::IanaTimeZone,
    ) -> diesel::sql_types::Timestamp;
}

diesel::define_sql_function! {
    #[sql_name = "schedule_starts_for_dates"]
    fn schedule_starts_for_dates(
        dates: diesel::sql_types::Array<diesel::sql_types::Date>,
        start_minute: crate::schema::sql_types::MinuteOfDay,
        time_zone: crate::schema::sql_types::IanaTimeZone,
    ) -> diesel::sql_types::Array<diesel::sql_types::Timestamptz>;
}

diesel::define_sql_function! {
    #[sql_name = "recent_schedule_shards"]
    fn recent_schedule_shards(
        target_schedule_id: diesel::sql_types::BigInt,
        target_shard_count: diesel::sql_types::Nullable<
            crate::schema::sql_types::MutationShardCount,
        >,
    ) -> diesel::sql_types::Array<diesel::sql_types::SmallInt>;
}

diesel::define_sql_function! {
    #[sql_name = "expected_job_sizes_batch"]
    fn expected_job_sizes_batch(
        target_project_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
        target_job_names: diesel::sql_types::Array<crate::schema::sql_types::JobName>,
        target_required_arches: diesel::sql_types::Array<crate::schema::sql_types::WorkerArch>,
        cutoff: diesel::sql_types::Timestamptz,
        window_limit: diesel::sql_types::Integer,
    ) -> diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Integer>>;
}

#[derive(diesel::sql_types::SqlType, diesel::query_builder::QueryId)]
#[diesel(postgres_type(name = "recent_job_duration"))]
pub struct RecentJobDurationSql;

#[derive(Debug, Clone, Copy, PartialEq, Eq, diesel::deserialize::FromSqlRow)]
pub struct RecentJobDurationRow {
    pub key_ordinal: crate::types::PositiveBigint,
    pub wall_time_ms: crate::types::PositiveBigint,
}

impl diesel::deserialize::FromSql<RecentJobDurationSql, diesel::pg::Pg> for RecentJobDurationRow {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let (key_ordinal, wall_time_ms): (
            crate::types::PositiveBigint,
            crate::types::PositiveBigint,
        ) = diesel::deserialize::FromSql::<
            diesel::sql_types::Record<(
                crate::schema::sql_types::PositiveBigint,
                crate::schema::sql_types::PositiveBigint,
            )>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        Ok(Self { key_ordinal, wall_time_ms })
    }
}

diesel::define_sql_function! {
    #[sql_name = "recent_job_durations_batch"]
    fn recent_job_durations_batch(
        target_project_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
        target_job_names: diesel::sql_types::Array<crate::schema::sql_types::JobName>,
        target_required_arches: diesel::sql_types::Array<crate::schema::sql_types::WorkerArch>,
        cutoff: diesel::sql_types::Timestamptz,
        sample_limit: crate::schema::sql_types::PositiveInteger,
    ) -> RecentJobDurationSql;
}

diesel::define_sql_function! {
    fn jobs_too_large_for_nix_daemon(
        room_mib: diesel::sql_types::Nullable<crate::schema::sql_types::PositiveInteger>,
        only_job_id: diesel::sql_types::Nullable<diesel::sql_types::BigInt>,
        cutoff: diesel::sql_types::Timestamptz,
        window_limit: diesel::sql_types::Integer,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Array<diesel::sql_types::BigInt>>;
}

diesel::define_sql_function! {
    fn runs_by_work_left(
        cutoff: diesel::sql_types::Timestamptz,
        window_limit: diesel::sql_types::Integer,
        average_window: diesel::sql_types::Integer,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Array<diesel::sql_types::BigInt>>;
}

diesel::define_sql_function! {
    #[sql_name = "array_position"]
    fn position_in_bigints(
        values: diesel::sql_types::Nullable<
            diesel::sql_types::Array<diesel::sql_types::BigInt>,
        >,
        value: diesel::sql_types::BigInt,
    ) -> diesel::sql_types::Nullable<diesel::sql_types::Integer>;
}

diesel::define_sql_function! {
    #[sql_name = "cardinality"]
    fn timestamp_array_cardinality(
        values: diesel::sql_types::Array<
            diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>,
        >,
    ) -> diesel::sql_types::Integer;
}

diesel::define_sql_function! {
    #[sql_name = "ANY"]
    fn any_timestamp(
        values: diesel::sql_types::Array<
            diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>,
        >,
    ) -> diesel::sql_types::Timestamptz;
}

diesel::define_sql_function! {
    #[sql_name = "record_job_offers"]
    fn record_job_offers(
        job_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
        worker_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
        offered_at: diesel::sql_types::Timestamptz,
    ) -> diesel::sql_types::Integer;
}

#[derive(diesel::sql_types::SqlType, diesel::query_builder::QueryId)]
#[diesel(postgres_type(name = "pull_request_author_count"))]
pub struct PullRequestAuthorCountSql;

#[derive(Debug, Clone, PartialEq, Eq, diesel::deserialize::FromSqlRow)]
pub struct PullRequestAuthorCountRow {
    pub project_slug: crate::types::ProjectSlug,
    pub author: Option<crate::types::PullRequestAuthor>,
    pub state: crate::types::PullRequestState,
    pub pull_requests: crate::types::PositiveBigint,
}

impl diesel::deserialize::FromSql<PullRequestAuthorCountSql, diesel::pg::Pg>
    for PullRequestAuthorCountRow
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let (project_slug, author, state, pull_requests): (
            crate::types::ProjectSlug,
            Option<crate::types::PullRequestAuthor>,
            crate::types::PullRequestState,
            crate::types::PositiveBigint,
        ) = diesel::deserialize::FromSql::<
            diesel::sql_types::Record<(
                crate::schema::sql_types::CiSlug,
                diesel::sql_types::Nullable<crate::schema::sql_types::PullRequestAuthor>,
                crate::schema::sql_types::PullRequestState,
                crate::schema::sql_types::PositiveBigint,
            )>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        Ok(Self { project_slug, author, state, pull_requests })
    }
}

diesel::define_sql_function! {
    #[sql_name = "count_pull_requests_by_author_batch"]
    fn count_pull_requests_by_author_batch(
        projects_max: crate::schema::sql_types::PositiveInteger,
        top_authors_max: crate::schema::sql_types::PositiveInteger,
        other_author: crate::schema::sql_types::PullRequestAuthor,
    ) -> PullRequestAuthorCountSql;
}

#[derive(diesel::sql_types::SqlType, diesel::query_builder::QueryId)]
#[diesel(postgres_type(name = "due_project_finding"))]
pub struct DueProjectFindingSql;

#[derive(Debug, Clone, PartialEq, Eq, diesel::deserialize::FromSqlRow)]
pub struct DueProjectFindingRow {
    pub project_id: crate::types::ProjectId,
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub first_seen: time::OffsetDateTime,
    pub severity: crate::types::sentinel::SentinelSeverity,
}

impl diesel::deserialize::FromSql<DueProjectFindingSql, diesel::pg::Pg> for DueProjectFindingRow {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let (project_id, fingerprint, first_seen, severity): (
            crate::types::ProjectId,
            crate::types::sentinel::SentinelFingerprint,
            time::OffsetDateTime,
            crate::types::sentinel::SentinelSeverity,
        ) = diesel::deserialize::FromSql::<
            diesel::sql_types::Record<(
                diesel::sql_types::BigInt,
                crate::schema::sql_types::SentinelFingerprint,
                diesel::sql_types::Timestamptz,
                crate::schema::sql_types::SentinelSeverity,
            )>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        Ok(Self { project_id, fingerprint, first_seen, severity })
    }
}

diesel::define_sql_function! {
    #[sql_name = "list_findings_never_analyzed_for_projects"]
    fn list_findings_never_analyzed_for_projects(
        target_project_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
        target_project_slugs: diesel::sql_types::Array<crate::schema::sql_types::CiSlug>,
        target_cutoffs: diesel::sql_types::Array<diesel::sql_types::Timestamptz>,
        per_project_limit: crate::schema::sql_types::PositiveInteger,
    ) -> DueProjectFindingSql;
}

diesel::define_sql_function! {
    fn latest_mutation_shards(
        project: diesel::sql_types::BigInt,
        target: diesel::sql_types::Nullable<diesel::sql_types::BigInt>,
        max_jobs: diesel::sql_types::Integer,
    ) -> diesel::sql_types::BigInt;
}

#[cfg(test)]
mod tests {
    #[test]
    fn pg_numeric_to_u64_saturating_decodes_zero_multi_group_trailing_zeros_and_overflow() {
        let positive = |weight, digits| diesel::pg::data_types::PgNumeric::Positive {
            weight,
            scale: 0,
            digits,
        };
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(0, vec![])), 0);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(0, vec![42])), 42);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(1, vec![1])), 10_000);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(2, vec![1])), 100_000_000);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(1, vec![1, 23])), 10_023);
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1844, 6744, 737, 955, 1614])),
            u64::MAX - 1
        );
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1844, 6744, 737, 955, 1615])),
            u64::MAX
        );
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1844, 6744, 737, 955, 1616])),
            u64::MAX
        );
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1])),
            10_000_000_000_000_000
        );
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(5, vec![1])), u64::MAX);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(100, vec![1])), u64::MAX);
    }

    #[test]
    #[should_panic = "SUM(non_negative_bigint) is never negative or NaN"]
    fn pg_numeric_to_u64_saturating_rejects_negative() {
        let value =
            super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Negative {
                weight: 0,
                scale: 0,
                digits: vec![1],
            });
        unreachable!("unexpected value {value}");
    }

    #[test]
    #[should_panic = "SUM(non_negative_bigint) is never negative or NaN"]
    fn pg_numeric_to_u64_saturating_rejects_nan() {
        let value = super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::NaN);
        unreachable!("unexpected value {value}");
    }

    #[test]
    #[should_panic = "SUM(non_negative_bigint) has zero fractional scale"]
    fn pg_numeric_to_u64_saturating_rejects_fractional_scale() {
        let value =
            super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
                weight: 0,
                scale: 1,
                digits: vec![1],
            });
        unreachable!("unexpected value {value}");
    }

    #[test]
    #[should_panic = "integer SUM(non_negative_bigint) has non-negative weight"]
    fn pg_numeric_to_u64_saturating_rejects_negative_weight() {
        let value =
            super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
                weight: -1,
                scale: 0,
                digits: vec![1],
            });
        unreachable!("unexpected value {value}");
    }

    #[test]
    #[should_panic = "integer SUM(non_negative_bigint) has no fractional groups"]
    fn pg_numeric_to_u64_saturating_rejects_fractional_groups() {
        let value =
            super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
                weight: 0,
                scale: 0,
                digits: vec![1, 2],
            });
        unreachable!("unexpected value {value}");
    }

    #[test]
    #[should_panic = "PgNumeric digit is base 10000"]
    fn pg_numeric_to_u64_saturating_rejects_out_of_range_digit() {
        let value =
            super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
                weight: 0,
                scale: 0,
                digits: vec![10_000],
            });
        unreachable!("unexpected value {value}");
    }
}
