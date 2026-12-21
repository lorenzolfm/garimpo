macro_rules! text_newtype {
    ($name:ident as $sql:ty) => {
        #[derive(
            Debug,
            Clone,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            diesel::expression::AsExpression,
            diesel::deserialize::FromSqlRow,
        )]
        #[diesel(sql_type = $sql)]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[must_use]
            pub fn into_string(self) -> String {
                self.0
            }
        }
    };
}

macro_rules! impl_text_sql {
    (@to_sql $name:ident as $sql:ty) => {
        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
                    self.as_str(),
                    &mut out.reborrow(),
                )
            }
        }
    };
    (@parse parse, $text:expr) => {
        Self::parse($text)
    };
    (@parse try_from, $text:expr) => {
        Self::try_from($text)
    };
    ($name:ident as $sql:ty, parse: $parse:ident) => {
        $crate::types::diesel_macros::impl_text_sql!(@to_sql $name as $sql);

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                $crate::types::diesel_macros::impl_text_sql!(@parse $parse, text)
                    .map_err(Into::into)
            }
        }
    };
    ($name:ident as $sql:ty, parse: $parse:ident, domain: $domain:literal) => {
        $crate::types::diesel_macros::impl_text_sql!(@to_sql $name as $sql);

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                $crate::types::diesel_macros::impl_text_sql!(@parse $parse, text)
                    .map_err(|error| format!(concat!("a ", $domain, " that {}"), error).into())
            }
        }
    };
}

macro_rules! impl_text_try_from_str {
    ($name:ident, error: $err:ty) => {
        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl TryFrom<&str> for $name {
            type Error = $err;

            fn try_from(text: &str) -> Result<Self, Self::Error> {
                Self::try_from(text.to_owned())
            }
        }

        impl std::str::FromStr for $name {
            type Err = $err;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::try_from(text.to_owned())
            }
        }
    };
}

macro_rules! parsed_text_domain {
    ($name:ident as $sql:ty, error: $err:ty, validate: $validate:path) => {
        $crate::types::diesel_macros::text_newtype!($name as $sql);

        impl $name {
            pub fn parse(raw: String) -> Result<Self, $err> {
                $validate(&raw)?;
                Ok(Self(raw))
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl std::str::FromStr for $name {
            type Err = $err;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::parse(text.to_owned())
            }
        }

        $crate::types::diesel_macros::impl_text_sql!($name as $sql, parse: parse);
    };
    (
        $name:ident as $sql:ty,
        domain: $domain:literal,
        error: $err:ty,
        predicate: $validate:path,
        reason: $reason:literal
    ) => {
        $crate::types::diesel_macros::text_newtype!($name as $sql);

        impl $name {
            pub fn parse(text: impl Into<String>) -> Result<Self, $err> {
                let text = text.into();
                if !$validate(&text) {
                    return Err(<$err>::new($reason));
                }
                Ok(Self(text))
            }
        }

        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = $err;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::parse(text)
            }
        }

        $crate::types::diesel_macros::impl_text_sql!(
            $name as $sql,
            parse: parse,
            domain: $domain
        );
    };
}

macro_rules! validated_text_domain {
    ($name:ident as $domain:literal over $sql:ident, check: $check:path) => {
        $crate::types::diesel_macros::text_newtype!($name as $crate::schema::sql_types::$sql);
        $crate::types::diesel_macros::impl_text_try_from_str!(
            $name,
            error: $crate::types::DomainTextError
        );

        impl TryFrom<String> for $name {
            type Error = $crate::types::DomainTextError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                if let Err(reason) = $check(&text) {
                    return Err($crate::types::DomainTextError::new($domain, reason));
                }
                Ok(Self(text))
            }
        }

        $crate::types::diesel_macros::impl_text_sql!(
            $name as $crate::schema::sql_types::$sql,
            parse: try_from
        );
    };
}

macro_rules! impl_sql_enum {
    (@to_sql $name:ident as $sql:ty, accessor: $accessor:ident) => {
        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                std::io::Write::write_all(out, self.$accessor().as_bytes())?;
                Ok(diesel::serialize::IsNull::No)
            }
        }
    };
    (
        @lossy $name:ident as $sql:ty,
        accessor: $accessor:ident,
        article: $article:literal,
        pg_name: $pg_name:literal
    ) => {
        $crate::types::diesel_macros::impl_sql_enum!(@to_sql $name as $sql, accessor: $accessor);

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|variant| variant.$accessor().as_bytes() == bytes.as_bytes())
                    .ok_or_else(|| {
                        let text = String::from_utf8_lossy(bytes.as_bytes());
                        format!(concat!($article, " ", $pg_name, " of {:?}"), text).into()
                    })
            }
        }
    };
    ($name:ident as $pg_name:literal over $sql:ident) => {
        $crate::types::diesel_macros::impl_sql_enum!(
            $name as $crate::schema::sql_types::$sql,
            error: $crate::types::enums::UnknownEnumValue,
            unknown: |text| $crate::types::enums::unknown_enum_value($pg_name, text)
        );
    };
    ($name:ident as $sql:ty, error: $err:ty, unknown: $unknown:expr) => {
        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = $err;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                let unknown = $unknown;
                Self::ALL
                    .iter()
                    .copied()
                    .find(|variant| variant.as_str() == text)
                    .ok_or_else(|| unknown(text))
            }
        }

        $crate::types::diesel_macros::impl_sql_enum!(@to_sql $name as $sql, accessor: as_str);

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text = std::str::from_utf8(bytes.as_bytes())?;
                text.parse::<Self>().map_err(Into::into)
            }
        }
    };
}

macro_rules! sql_enum {
    (
        @define
        $vis:vis $name:ident as $sql:ty,
        accessor: $accessor:ident {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            diesel::expression::AsExpression,
            diesel::deserialize::FromSqlRow,
        )]
        #[diesel(sql_type = $sql)]
        $vis enum $name {
            $($variant),+
        }

        impl $name {
            $vis const ALL: &[Self] = &[$(Self::$variant),+];

            #[must_use]
            $vis const fn $accessor(self) -> &'static str {
                match self {
                    $(Self::$variant => $label),+
                }
            }
        }
    };
    (
        $vis:vis $name:ident as $sql:ty, $pg_name:literal {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        $crate::types::diesel_macros::sql_enum! {
            $vis $name as $sql, "a", $pg_name {
                $($variant => $label),+
            }
        }
    };
    (
        $vis:vis $name:ident as $sql:ty, $article:literal, $pg_name:literal {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        $crate::types::diesel_macros::sql_enum! {
            @define
            $vis $name as $sql,
            accessor: label {
                $($variant => $label),+
            }
        }
        $crate::types::diesel_macros::impl_sql_enum!(
            @lossy $name as $sql,
            accessor: label,
            article: $article,
            pg_name: $pg_name
        );
    };
    (
        $vis:vis $name:ident as $sql:ty, $pg_name:literal, error: $err:ty {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        $crate::types::diesel_macros::sql_enum! {
            @define
            $vis $name as $sql,
            accessor: as_str {
                $($variant => $label),+
            }
        }
        $crate::types::diesel_macros::impl_sql_enum!(
            $name as $sql,
            error: $err,
            unknown: |_| <$err>::new(concat!("unknown ", $pg_name, " value"))
        );
    };
}

pub(crate) use impl_sql_enum;
pub(crate) use impl_text_sql;
pub(crate) use impl_text_try_from_str;
pub(crate) use parsed_text_domain;
pub(crate) use sql_enum;
pub(crate) use text_newtype;
pub(crate) use validated_text_domain;

#[cfg(test)]
mod tests {
    fn decode<Sql, T>(raw: &[u8]) -> diesel::deserialize::Result<T>
    where
        T: diesel::deserialize::FromSql<Sql, diesel::pg::Pg>,
    {
        let lookup = || std::num::NonZeroU32::MIN;
        let pg_value = diesel::pg::PgValue::new(raw, &lookup);
        T::from_sql(pg_value)
    }

    #[test]
    fn text_domain_from_sql_preserves_round_trip_and_error_formats() {
        let ns: crate::types::observability::KubernetesNamespace =
            decode::<crate::schema::sql_types::KubernetesNamespace, _>(b"prod-1").unwrap();
        assert_eq!(ns.as_str(), "prod-1");
        let err = decode::<
            crate::schema::sql_types::KubernetesNamespace,
            crate::types::observability::KubernetesNamespace,
        >(b"BAD")
        .unwrap_err()
        .to_string();
        assert_eq!(err, "namespace must start and end with a lowercase ASCII letter or digit");

        let fp: crate::types::sentinel::SentinelFingerprint =
            decode::<crate::schema::sql_types::SentinelFingerprint, _>(b"0123456789abcdef")
                .unwrap();
        assert_eq!(fp.as_str(), "0123456789abcdef");
        let err = decode::<
            crate::schema::sql_types::SentinelFingerprint,
            crate::types::sentinel::SentinelFingerprint,
        >(b"bad")
        .unwrap_err()
        .to_string();
        assert_eq!(err, "fingerprint must be 16 lowercase hex characters");

        let login: crate::types::GithubLogin =
            decode::<crate::schema::sql_types::GithubLogin, _>(b"octocat").unwrap();
        assert_eq!(login.as_str(), "octocat");
        let err =
            decode::<crate::schema::sql_types::GithubLogin, crate::types::GithubLogin>(b"-bad")
                .unwrap_err()
                .to_string();
        assert_eq!(err, "github_login: must start and end with an ASCII alphanumeric");

        let secret: crate::types::ci::SecretName =
            decode::<crate::schema::sql_types::SecretName, _>(b"API_KEY").unwrap();
        assert_eq!(secret.as_str(), "API_KEY");
        let err =
            decode::<crate::schema::sql_types::SecretName, crate::types::ci::SecretName>(b"bad")
                .unwrap_err()
                .to_string();
        assert_eq!(err, "a secret_name that must match ^[A-Z][A-Z0-9_]{0,63}$");

        let slug: crate::types::ProjectSlug =
            decode::<crate::schema::sql_types::CiSlug, _>(b"garimpo-1").unwrap();
        assert_eq!(slug.as_str(), "garimpo-1");
        let err = decode::<crate::schema::sql_types::CiSlug, crate::types::ProjectSlug>(b"")
            .unwrap_err()
            .to_string();
        assert_eq!(err, "a project_slug that is empty");

        let err = decode::<diesel::sql_types::Text, crate::types::nix_cache::NixSignature>(b"bad")
            .unwrap_err()
            .to_string();
        assert!(err.contains("signature"), "{err}");
    }

    #[test]
    fn sql_enum_from_sql_preserves_utf8_modes_and_error_formats() {
        let priority: crate::types::ci::RunPriority =
            decode::<crate::schema::sql_types::RunPriority, _>(b"high").unwrap();
        assert_eq!(priority, crate::types::ci::RunPriority::High);
        let err =
            decode::<crate::schema::sql_types::RunPriority, crate::types::ci::RunPriority>(b"\xff")
                .unwrap_err()
                .to_string();
        assert_eq!(err, "a run_priority of \"\u{fffd}\"");

        let kind: crate::types::analyses::AnalysisKind =
            decode::<crate::schema::sql_types::AnalysisKind, _>(b"observe").unwrap();
        assert_eq!(kind, crate::types::analyses::AnalysisKind::Observe);
        let err = decode::<
            crate::schema::sql_types::AnalysisKind,
            crate::types::analyses::AnalysisKind,
        >(b"other")
        .unwrap_err()
        .to_string();
        assert_eq!(err, "an analysis_kind of \"other\"");

        let metric: crate::types::insights::InsightMetric =
            decode::<crate::schema::sql_types::InsightMetric, _>(b"failure_rate").unwrap();
        assert_eq!(metric, crate::types::insights::InsightMetric::FailureRate);
        let err = decode::<
            crate::schema::sql_types::InsightMetric,
            crate::types::insights::InsightMetric,
        >(b"nope")
        .unwrap_err()
        .to_string();
        assert_eq!(err, "unknown insight_metric value");
        assert!(
            decode::<
                crate::schema::sql_types::InsightMetric,
                crate::types::insights::InsightMetric,
            >(b"\xff")
            .is_err()
        );

        let status: crate::types::WorkerStatus =
            decode::<crate::schema::sql_types::WorkerStatus, _>(b"online").unwrap();
        assert_eq!(status, crate::types::WorkerStatus::Online);
        let err =
            decode::<crate::schema::sql_types::WorkerStatus, crate::types::WorkerStatus>(b"nope")
                .unwrap_err()
                .to_string();
        assert_eq!(err, "unknown worker_status value \"nope\"");
        assert!(
            decode::<crate::schema::sql_types::WorkerStatus, crate::types::WorkerStatus>(b"\xff")
                .is_err()
        );
    }
}
