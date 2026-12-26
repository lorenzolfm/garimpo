macro_rules! diesel_ids {
    ($($id:ident($integer:ty) as $sql:ident),+ $(,)?) => {
        $(
            diesel_ids!(@id $id($integer), diesel::sql_types::$sql, $sql, |value| Ok(Self(value)));
        )+
    };
    ($($id:ident(i64) as $sql:ty => $domain:literal),+ $(,)?) => {
        $(
            diesel_ids!(@id $id(i64), $sql, BigInt, |value| {
                Self::try_from(value)
                    .map_err(|error| format!(concat!("a ", $domain, " that {}"), error).into())
            });
        )+
    };
    (@id $id:ident($integer:ty), $sql:ty, $wire:ident, |$value:ident| $decode:expr) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[derive(diesel::expression::AsExpression, diesel::deserialize::FromSqlRow)]
        #[diesel(sql_type = $sql)]
        pub struct $id($integer);

        impl std::ops::Deref for $id {
            type Target = $integer;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $id {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let $value: $integer = diesel::deserialize::FromSql::<
                    diesel::sql_types::$wire,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                $decode
            }
        }

        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $id {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                diesel::serialize::ToSql::<diesel::sql_types::$wire, diesel::pg::Pg>::to_sql(
                    &self.0,
                    &mut out.reborrow(),
                )
            }
        }
    };
}

macro_rules! positive_ids {
    ($($id:ident),+ $(,)?) => {
        $(
            impl TryFrom<i64> for $id {
                type Error = crate::types::integer::NotPositive;

                fn try_from(value: i64) -> Result<Self, Self::Error> {
                    if value < 1 {
                        return Err(crate::types::integer::NotPositive);
                    }
                    Ok(Self(value))
                }
            }
        )+
    };
}

diesel_ids!(
    AdminUserId(i32) as Integer,
    AdminSessionId(i64) as BigInt,
    AdminAuthAttemptId(i64) as BigInt,
    AdminTotpEnrolmentId(i64) as BigInt,
    AdminTotpId(i32) as Integer,
    AdminLogId(i64) as BigInt,
    AdminPermissionId(i64) as BigInt,
    AdminPasskeyId(i32) as Integer,
    PairingTokenId(i64) as BigInt,
    WorkerId(i64) as BigInt,
    ProjectId(i64) as BigInt,
    ProjectSecretId(i64) as BigInt,
    NotificationChannelId(i64) as BigInt,
    TargetId(i64) as BigInt,
    RunId(i64) as BigInt,
    JobId(i64) as BigInt,
    JobArtifactId(i64) as BigInt,
    RunAnnotationId(i64) as BigInt,
    McpTokenId(i64) as BigInt,
    InsightId(i64) as BigInt,
    IntegrationReadId(i64) as BigInt,
    NixCacheId(i64) as BigInt,
    NixCacheNarId(i64) as BigInt,
    NixCacheNarinfoId(i64) as BigInt,
    NixCacheMachineId(i64) as BigInt,
    NixCacheMachinePathId(i64) as BigInt,
    SentinelSightingId(i64) as BigInt,
    SentinelActionId(i64) as BigInt,
    SentinelChangeId(i64) as BigInt,
    ScheduleId(i64) as BigInt,
    CiScheduleId(i64) as BigInt,
    SlotId(i64) as BigInt,
    ProjectProbeId(i64) as BigInt,
    DataSourceId(i64) as BigInt,
    DataSourceFeedId(i64) as BigInt,
    AnalystId(i64) as BigInt,
    AnalysisId(i64) as BigInt,
    AnalystInsightId(i64) as BigInt,
    ProbeProposalId(i64) as BigInt,
    ContextItemId(i64) as BigInt,
    LoopId(i64) as BigInt,
    SuggestionId(i64) as BigInt,
    DesignVersionId(i64) as BigInt,
    TourScreenId(i64) as BigInt,
    FixWatchId(i64) as BigInt,
    MergeQueueEntryId(i64) as BigInt,
    MergeQueueBatchId(i64) as BigInt,
);

diesel_ids!(
    LeaseId(i64) as crate::schema::sql_types::NonNegativeBigint => "lease_id",
);

positive_ids!(
    PairingTokenId,
    WorkerId,
    ProjectId,
    ProjectSecretId,
    NotificationChannelId,
    RunId,
    JobId,
    JobArtifactId,
    RunAnnotationId,
    McpTokenId,
    InsightId,
    IntegrationReadId,
    NixCacheId,
    NixCacheNarId,
    NixCacheNarinfoId,
    NixCacheMachineId,
    NixCacheMachinePathId,
    SentinelSightingId,
    SentinelActionId,
    SentinelChangeId,
    ScheduleId,
    CiScheduleId,
    SlotId,
    ProjectProbeId,
    DataSourceId,
    DataSourceFeedId,
    AnalystId,
    AnalysisId,
    AnalystInsightId,
    ProbeProposalId,
    ContextItemId,
    LoopId,
    SuggestionId,
    DesignVersionId,
    TourScreenId,
    FixWatchId,
    MergeQueueEntryId,
    MergeQueueBatchId,
    LeaseId,
);

impl LeaseId {
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }

    pub fn next(self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lease_id_from_sql_preserves_error_message() {
        let lookup = || std::num::NonZeroU32::MIN;
        let read = |id: i64| {
            let bytes = id.to_be_bytes();
            let value = diesel::pg::PgValue::new(&bytes, &lookup);
            <crate::types::ids::LeaseId as diesel::deserialize::FromSql<
                crate::schema::sql_types::NonNegativeBigint,
                diesel::pg::Pg,
            >>::from_sql(value)
        };
        assert_eq!(read(1).unwrap().get(), 1);
        assert_eq!(*read(42).unwrap(), 42);
        for invalid in [0, -1, i64::MIN] {
            let error = read(invalid).unwrap_err().to_string();
            assert_eq!(error, "a lease_id that is not positive", "{invalid}");
        }
    }
}
