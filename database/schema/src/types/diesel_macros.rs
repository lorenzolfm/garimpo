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
    (@parse parse, $text:expr) => {
        Self::parse($text)
    };
    (@parse parse_str, $text:expr) => {
        Self::parse(&$text)
    };
    (@parse try_from, $text:expr) => {
        Self::try_from($text)
    };
    ($name:ident as $sql:ty, parse: $parse:ident) => {
        $crate::types::diesel_macros::impl_text_sql!(
            @impl $name as $sql,
            parse: $parse,
            refused: Into::into
        );
    };
    ($name:ident as $sql:ty, parse: $parse:ident, domain: $domain:literal) => {
        $crate::types::diesel_macros::impl_text_sql!(
            $name as $sql,
            parse: $parse,
            article: "a",
            domain: $domain
        );
    };
    (
        $name:ident as $sql:ty,
        parse: $parse:ident,
        article: $article:literal,
        domain: $domain:literal
    ) => {
        $crate::types::diesel_macros::impl_text_sql!(
            @impl $name as $sql,
            parse: $parse,
            refused: |error| format!(concat!($article, " ", $domain, " that {}"), error).into()
        );
    };
    ($name:ident as $sql:ty, parse: $parse:ident, prefix: $prefix:literal) => {
        $crate::types::diesel_macros::impl_text_sql!(
            @impl $name as $sql,
            parse: $parse,
            refused: |error| format!(concat!($prefix, ": {}"), error).into()
        );
    };
    (@impl $name:ident as $sql:ty, parse: $parse:ident, refused: $refused:expr) => {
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

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                $crate::types::diesel_macros::impl_text_sql!(@parse $parse, text)
                    .map_err($refused)
            }
        }
    };
}

macro_rules! impl_text_deref {
    ($name:ident) => {
        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }
    };
}

macro_rules! impl_text_try_from_str {
    ($name:ident, error: $err:ty) => {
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

        $crate::types::diesel_macros::impl_text_deref!($name);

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
        $crate::types::diesel_macros::impl_text_deref!($name);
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

macro_rules! int_newtype {
    ($name:ident($raw:ty) as $sql:ty) => {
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
        pub struct $name($raw);

        impl $name {
            #[must_use]
            pub const fn get(self) -> $raw {
                self.0
            }
        }
    };
}

macro_rules! impl_int_sql {
    ($name:ident as $sql:ty, i16) => {
        $crate::types::diesel_macros::impl_int_sql!(
            @impl $name as $sql,
            raw: i16,
            pg_sql: diesel::sql_types::SmallInt
        );
    };
    ($name:ident as $sql:ty, i32) => {
        $crate::types::diesel_macros::impl_int_sql!(
            @impl $name as $sql,
            raw: i32,
            pg_sql: diesel::sql_types::Integer
        );
    };
    (@impl $name:ident as $sql:ty, raw: $raw:ty, pg_sql: $pg_sql:ty) => {
        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                diesel::serialize::ToSql::<$pg_sql, diesel::pg::Pg>::to_sql(
                    &self.0,
                    &mut out.reborrow(),
                )
            }
        }

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let raw: $raw =
                    diesel::deserialize::FromSql::<$pg_sql, diesel::pg::Pg>::from_sql(bytes)?;
                Self::try_from(raw).map_err(Into::into)
            }
        }
    };
}

pub(crate) use impl_int_sql;
pub(crate) use impl_sql_enum;
pub(crate) use impl_text_deref;
pub(crate) use impl_text_sql;
pub(crate) use impl_text_try_from_str;
pub(crate) use int_newtype;
pub(crate) use parsed_text_domain;
pub(crate) use sql_enum;
pub(crate) use text_newtype;
pub(crate) use validated_text_domain;

#[cfg(test)]
mod tests {
    fn decode<Sql, T>(raw: &[u8]) -> Result<T, String>
    where
        T: diesel::deserialize::FromSql<Sql, diesel::pg::Pg>,
    {
        let lookup = || std::num::NonZeroU32::MIN;
        T::from_sql(diesel::pg::PgValue::new(raw, &lookup)).map_err(|error| error.to_string())
    }

    fn refused<Sql, T>(raw: &[u8]) -> String
    where
        T: diesel::deserialize::FromSql<Sql, diesel::pg::Pg> + std::fmt::Debug,
    {
        decode::<Sql, T>(raw).unwrap_err()
    }

    #[test]
    fn stored_text_decodes_or_is_refused_with_the_error_of_its_type() {
        type Namespace = crate::types::observability::KubernetesNamespace;
        type NamespaceSql = crate::schema::sql_types::KubernetesNamespace;
        type Fingerprint = crate::types::sentinel::SentinelFingerprint;
        type FingerprintSql = crate::schema::sql_types::SentinelFingerprint;
        type Login = crate::types::GithubLogin;
        type LoginSql = crate::schema::sql_types::GithubLogin;
        type Secret = crate::types::ci::SecretName;
        type SecretSql = crate::schema::sql_types::SecretName;
        type Slug = crate::types::ProjectSlug;
        type SlugSql = crate::schema::sql_types::CiSlug;
        type Signature = crate::types::nix_cache::NixSignature;
        type SignatureSql = diesel::sql_types::Text;
        type TokenName = crate::types::mcp::McpTokenName;
        type TokenNameSql = crate::schema::sql_types::McpTokenName;
        type ChannelName = crate::types::notifications::NotificationChannelName;
        type Preview = crate::types::notifications::TargetPreview;
        type ChatId = crate::types::notifications::TelegramChatId;
        type TextSql = diesel::sql_types::Text;

        assert_eq!(decode::<NamespaceSql, Namespace>(b"prod-1").unwrap().as_str(), "prod-1");
        assert_eq!(
            refused::<NamespaceSql, Namespace>(b"BAD"),
            "namespace must start and end with a lowercase ASCII letter or digit"
        );

        let fingerprint = decode::<FingerprintSql, Fingerprint>(b"0123456789abcdef").unwrap();
        assert_eq!(fingerprint.as_str(), "0123456789abcdef");
        assert_eq!(
            refused::<FingerprintSql, Fingerprint>(b"bad"),
            "fingerprint must be 16 lowercase hex characters"
        );

        assert_eq!(decode::<LoginSql, Login>(b"octocat").unwrap().as_str(), "octocat");
        assert_eq!(
            refused::<LoginSql, Login>(b"-bad"),
            "github_login: must start and end with an ASCII alphanumeric"
        );

        assert_eq!(decode::<SecretSql, Secret>(b"API_KEY").unwrap().as_str(), "API_KEY");
        assert_eq!(
            refused::<SecretSql, Secret>(b"bad"),
            "a secret_name that must match ^[A-Z][A-Z0-9_]{0,63}$"
        );

        assert_eq!(decode::<SlugSql, Slug>(b"garimpo-1").unwrap().as_str(), "garimpo-1");
        assert_eq!(refused::<SlugSql, Slug>(b""), "a project_slug that is empty");

        assert_eq!(
            decode::<SignatureSql, Signature>(b"key-1:c2ln").unwrap().as_str(),
            "key-1:c2ln"
        );
        assert_eq!(
            refused::<SignatureSql, Signature>(b"bad"),
            "signature must be printable non-whitespace <key-name>:<signature>, at most 512 bytes"
        );

        assert_eq!(
            decode::<TokenNameSql, TokenName>(b"claude-desktop").unwrap().as_str(),
            "claude-desktop"
        );
        assert_eq!(
            refused::<TokenNameSql, TokenName>(b"BAD"),
            "an mcp_token_name that name must be lowercase alphanumeric words joined by \
             '.', '_' or '-', at most 64 bytes"
        );

        assert_eq!(decode::<TextSql, ChannelName>(b"alerts").unwrap().as_str(), "alerts");
        assert_eq!(
            refused::<TextSql, ChannelName>(b"   "),
            "notification channel name: must not be empty"
        );

        assert_eq!(
            decode::<TextSql, Preview>(b"https://hooks.example/a").unwrap().as_str(),
            "https://hooks.example/a"
        );
        assert_eq!(
            refused::<TextSql, Preview>(b""),
            "notification target preview: must not be empty"
        );

        assert_eq!(
            decode::<TextSql, ChatId>(b"@garimpo_alerts").unwrap().as_str(),
            "@garimpo_alerts"
        );
        assert_eq!(
            refused::<TextSql, ChatId>(b"bad"),
            "telegram chat id: must be a numeric Telegram chat ID or @username"
        );
    }

    #[test]
    fn stored_integers_decode_or_are_refused_with_the_error_of_their_type() {
        type HttpStatus = crate::types::notifications::DeliveryHttpStatus;
        type SmallIntSql = diesel::sql_types::SmallInt;
        type DaysMask = crate::types::schedules::DaysOfWeekMask;
        type DaysMaskSql = crate::schema::sql_types::DaysOfWeekMask;
        type Duration = crate::types::schedules::ScheduleDurationSeconds;
        type DurationSql = crate::schema::sql_types::ScheduleDurationSeconds;

        assert_eq!(decode::<SmallIntSql, HttpStatus>(&200_i16.to_be_bytes()).unwrap().get(), 200);
        assert_eq!(
            refused::<SmallIntSql, HttpStatus>(&99_i16.to_be_bytes()),
            "HTTP status 99 is not in 100..=999"
        );

        assert_eq!(decode::<DaysMaskSql, DaysMask>(&127_i16.to_be_bytes()).unwrap().get(), 127);
        assert_eq!(
            refused::<DaysMaskSql, DaysMask>(&0_i16.to_be_bytes()),
            "days_of_week must select at least one day"
        );

        assert_eq!(decode::<DurationSql, Duration>(&3_600_i32.to_be_bytes()).unwrap().get(), 3_600);
        assert_eq!(
            refused::<DurationSql, Duration>(&0_i32.to_be_bytes()),
            "duration_seconds must be at least 1"
        );
    }

    #[test]
    fn a_stored_label_decodes_or_is_refused_with_the_error_of_its_type() {
        type Priority = crate::types::ci::RunPriority;
        type PrioritySql = crate::schema::sql_types::RunPriority;
        type Analysis = crate::types::analyses::AnalysisKind;
        type AnalysisSql = crate::schema::sql_types::AnalysisKind;
        type Metric = crate::types::insights::InsightMetric;
        type MetricSql = crate::schema::sql_types::InsightMetric;
        type Status = crate::types::WorkerStatus;
        type StatusSql = crate::schema::sql_types::WorkerStatus;

        assert_eq!(decode::<PrioritySql, Priority>(b"high"), Ok(Priority::High));
        assert_eq!(refused::<PrioritySql, Priority>(b"\xff"), "a run_priority of \"\u{fffd}\"");

        assert_eq!(decode::<AnalysisSql, Analysis>(b"observe"), Ok(Analysis::Observe));
        assert_eq!(refused::<AnalysisSql, Analysis>(b"other"), "an analysis_kind of \"other\"");

        assert_eq!(decode::<MetricSql, Metric>(b"failure_rate"), Ok(Metric::FailureRate));
        assert_eq!(refused::<MetricSql, Metric>(b"nope"), "unknown insight_metric value");
        assert!(refused::<MetricSql, Metric>(b"\xff").contains("invalid utf-8"));

        assert_eq!(decode::<StatusSql, Status>(b"online"), Ok(Status::Online));
        assert_eq!(refused::<StatusSql, Status>(b"nope"), "unknown worker_status value \"nope\"");
        assert!(refused::<StatusSql, Status>(b"\xff").contains("invalid utf-8"));
    }
}
