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

pub(crate) const fn bytes_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

struct PositiveBound<const BYTES_MAX: usize>;

impl<const BYTES_MAX: usize> PositiveBound<BYTES_MAX> {
    const OK: () = assert!(BYTES_MAX > 0);
}

pub(crate) const fn is_lowercase_word_identifier<const BYTES_MAX: usize>(text: &str) -> bool {
    let () = PositiveBound::<BYTES_MAX>::OK;
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > BYTES_MAX {
        return false;
    }
    let mut word_starts = true;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'a'..=b'z' | b'0'..=b'9' => word_starts = false,
            b'.' | b'_' | b'-' if !word_starts => word_starts = true,
            _ => return false,
        }
        index += 1;
    }
    assert!(index == bytes.len());
    !word_starts
}

macro_rules! impl_sql_enum {
    (@to_sql $name:ident as $sql:ty, accessor: $accessor:ident) => {
        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                const {
                    assert!(!Self::ALL.is_empty());
                    let mut left_index = 0;
                    while left_index < Self::ALL.len() {
                        let left = Self::ALL[left_index].$accessor().as_bytes();
                        assert!(!left.is_empty());
                        let mut right_index = left_index + 1;
                        while right_index < Self::ALL.len() {
                            let right = Self::ALL[right_index].$accessor().as_bytes();
                            assert!(!$crate::types::diesel_macros::bytes_equal(left, right));
                            right_index += 1;
                        }
                        left_index += 1;
                    }
                }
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
        $vis:vis $name:ident as $pg_name:literal over $sql:ident {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        $crate::types::diesel_macros::sql_enum! {
            @define
            $vis $name as $crate::schema::sql_types::$sql,
            accessor: as_str {
                $($variant => $label),+
            }
        }
        $crate::types::diesel_macros::impl_sql_enum!($name as $pg_name over $sql);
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
    (
        $vis:vis $name:ident as $sql:ty,
        error: $err:ty,
        message: $message:literal {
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
            unknown: |_| <$err>::new($message)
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
                assert!(Self::try_from(self.0).is_ok());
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

macro_rules! binary_to_sql {
    ($name:ident as $sql:ty, bytes: $len:expr) => {
        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                const {
                    assert!($len > 0);
                    assert!(size_of::<$name>() == $len);
                }
                let bytes: &[u8] = self.0.as_slice();
                assert_eq!(bytes.len(), $len);
                diesel::serialize::ToSql::<diesel::sql_types::Binary, diesel::pg::Pg>::to_sql(
                    bytes,
                    &mut out.reborrow(),
                )
            }
        }
    };
    ($name:ident as $sql:ty, bytes_min: $min:expr, bytes_max: $max:expr) => {
        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                const {
                    assert!($min > 0);
                    assert!($min <= $max);
                }
                let bytes: &[u8] = self.0.as_slice();
                assert!(bytes.len() >= $min);
                assert!(bytes.len() <= $max);
                diesel::serialize::ToSql::<diesel::sql_types::Binary, diesel::pg::Pg>::to_sql(
                    bytes,
                    &mut out.reborrow(),
                )
            }
        }
    };
}

pub(crate) use binary_to_sql;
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
    struct DummyMetadataLookup;

    impl diesel::pg::PgMetadataLookup for DummyMetadataLookup {
        fn lookup_type(
            &mut self,
            _type_name: &str,
            _schema: Option<&str>,
        ) -> diesel::pg::PgTypeMetadata {
            diesel::pg::PgTypeMetadata::new(0, 0)
        }
    }

    fn encode<Sql, T>(value: &T) -> Vec<u8>
    where
        diesel::pg::Pg: diesel::sql_types::HasSqlType<Sql>,
        T: diesel::serialize::ToSql<Sql, diesel::pg::Pg>,
    {
        use diesel::query_builder::BindCollector as _;

        let mut collector =
            diesel::query_builder::bind_collector::RawBytesBindCollector::<diesel::pg::Pg>::new();
        let mut lookup = DummyMetadataLookup;
        collector.push_bound_value::<Sql, T>(value, &mut lookup).unwrap();
        assert_eq!(collector.binds.len(), 1);
        collector.binds.pop().unwrap().unwrap()
    }

    fn assert_encodes<Sql, T>(value: &T)
    where
        diesel::pg::Pg: diesel::sql_types::HasSqlType<Sql>,
        T: diesel::serialize::ToSql<Sql, diesel::pg::Pg>,
    {
        let _ = encode::<Sql, T>(value);
    }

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

        let token_name = decode::<TokenNameSql, TokenName>(b"claude-desktop").unwrap();
        assert_eq!(token_name.as_str(), "claude-desktop");
        assert_encodes::<TokenNameSql, TokenName>(&token_name);
        assert_eq!(
            refused::<TokenNameSql, TokenName>(b"BAD"),
            "an mcp_token_name that name must be lowercase alphanumeric words joined by \
             '.', '_' or '-', at most 64 bytes"
        );

        let channel_name = decode::<TextSql, ChannelName>(b"alerts").unwrap();
        assert_eq!(channel_name.as_str(), "alerts");
        assert_encodes::<TextSql, ChannelName>(&channel_name);
        assert_eq!(
            refused::<TextSql, ChannelName>(b"   "),
            "notification channel name: must not be empty"
        );

        let preview = decode::<TextSql, Preview>(b"https://hooks.example/a").unwrap();
        assert_eq!(preview.as_str(), "https://hooks.example/a");
        assert_encodes::<TextSql, Preview>(&preview);
        assert_eq!(
            refused::<TextSql, Preview>(b""),
            "notification target preview: must not be empty"
        );

        let chat_id = decode::<TextSql, ChatId>(b"@garimpo_alerts").unwrap();
        assert_eq!(chat_id.as_str(), "@garimpo_alerts");
        assert_encodes::<TextSql, ChatId>(&chat_id);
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

        let status = decode::<SmallIntSql, HttpStatus>(&200_i16.to_be_bytes()).unwrap();
        assert_eq!(status.get(), 200);
        assert_encodes::<SmallIntSql, HttpStatus>(&status);
        assert_eq!(
            refused::<SmallIntSql, HttpStatus>(&99_i16.to_be_bytes()),
            "HTTP status 99 is not in 100..=999"
        );
        assert!(decode::<SmallIntSql, HttpStatus>(&[0_u8]).is_err());

        let mask = decode::<DaysMaskSql, DaysMask>(&127_i16.to_be_bytes()).unwrap();
        assert_eq!(mask.get(), 127);
        assert_encodes::<DaysMaskSql, DaysMask>(&mask);
        assert_eq!(
            refused::<DaysMaskSql, DaysMask>(&0_i16.to_be_bytes()),
            "days_of_week must select at least one day"
        );

        let duration = decode::<DurationSql, Duration>(&3_600_i32.to_be_bytes()).unwrap();
        assert_eq!(duration.get(), 3_600);
        assert_encodes::<DurationSql, Duration>(&duration);
        assert_eq!(
            refused::<DurationSql, Duration>(&0_i32.to_be_bytes()),
            "duration_seconds must be at least 1"
        );
        assert!(decode::<DurationSql, Duration>(&[0_u8; 2]).is_err());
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
        type Scope = crate::types::mcp::McpTokenScope;
        type ScopeSql = crate::schema::sql_types::McpTokenScope;
        type ScheduleTool = crate::types::mcp::McpScheduleTool;
        type ScheduleToolSql = crate::schema::sql_types::McpScheduleTool;
        type ObservabilityTool = crate::types::mcp::McpObservabilityTool;
        type ObservabilityToolSql = crate::schema::sql_types::McpObservabilityTool;
        type BatchKind = crate::types::schedules::BatchKind;
        type BatchKindSql = crate::schema::sql_types::BatchKind;
        type SlotStatus = crate::types::schedules::SlotStatus;
        type SlotStatusSql = crate::schema::sql_types::SlotStatus;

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

        assert_eq!(decode::<ScopeSql, Scope>(b"analyst"), Ok(Scope::Analyst));
        assert_encodes::<ScopeSql, Scope>(&Scope::Analyst);
        assert_eq!(
            refused::<ScopeSql, Scope>(b"admin"),
            "scope must be 'read', 'write' or 'analyst'"
        );

        assert_eq!(
            decode::<ScheduleToolSql, ScheduleTool>(b"book_slot"),
            Ok(ScheduleTool::BookSlot)
        );
        assert_encodes::<ScheduleToolSql, ScheduleTool>(&ScheduleTool::BookSlot);
        assert_eq!(
            refused::<ScheduleToolSql, ScheduleTool>(b"bad"),
            "schedule tool must be 'create_schedule', 'book_slot', 'cancel_slot', or \
             'set_schedule_enabled'"
        );

        assert_eq!(
            decode::<ObservabilityToolSql, ObservabilityTool>(b"upsert_project_probe"),
            Ok(ObservabilityTool::UpsertProjectProbe)
        );
        assert_encodes::<ObservabilityToolSql, ObservabilityTool>(
            &ObservabilityTool::UpsertProjectProbe,
        );
        assert_eq!(
            refused::<ObservabilityToolSql, ObservabilityTool>(b"bad"),
            "observability tool must be 'set_project_observability', \
             'upsert_project_probe', or 'delete_project_probe'"
        );

        assert_eq!(decode::<BatchKindSql, BatchKind>(b"mutation"), Ok(BatchKind::Mutation));
        assert_encodes::<BatchKindSql, BatchKind>(&BatchKind::Mutation);
        assert_eq!(
            refused::<BatchKindSql, BatchKind>(b"other"),
            "unknown batch_kind value \"other\""
        );

        assert_eq!(decode::<SlotStatusSql, SlotStatus>(b"active"), Ok(SlotStatus::Active));
        assert_encodes::<SlotStatusSql, SlotStatus>(&SlotStatus::Active);
        assert_eq!(
            refused::<SlotStatusSql, SlotStatus>(b"other"),
            "unknown slot_status value \"other\""
        );
    }

    #[test]
    fn lowercase_word_identifier_accepts_words_and_rejects_boundaries() {
        for good in ["a", "0", "abc123", "a.b_c-d", "linux-x86_64.v1"] {
            assert!(
                crate::types::diesel_macros::is_lowercase_word_identifier::<64>(good),
                "{good:?}"
            );
        }
        let max_len = "a".repeat(64);
        assert!(crate::types::diesel_macros::is_lowercase_word_identifier::<64>(&max_len));
        assert!(!crate::types::diesel_macros::is_lowercase_word_identifier::<64>(&"a".repeat(65)));
        assert!(crate::types::diesel_macros::is_lowercase_word_identifier::<1>("a"));
        assert!(!crate::types::diesel_macros::is_lowercase_word_identifier::<1>("ab"));

        for bad in [
            "", ".a", "_a", "-a", "a.", "a_", "a-", "a..b", "a__b", "a--b", "a.-b", "a_-b", "A",
            "aB", "a b", "a/b", "café", "α",
        ] {
            assert!(
                !crate::types::diesel_macros::is_lowercase_word_identifier::<64>(bad),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn binary_wrappers_encode_to_sql() {
        use sha2::Digest as _;

        type Chunk = crate::types::ci::JobLogChunkData;
        type ChunkSql = crate::schema::sql_types::JobLogChunkData;
        type CiDigest = crate::types::ci::CiTokenDigest;
        type McpDigest = crate::types::mcp::McpTokenDigest;
        type Sha256Sql = crate::schema::sql_types::Sha256;
        type PublicKey = crate::types::nix_cache::Ed25519PublicKey;
        type PublicKeySql = crate::schema::sql_types::Ed25519PublicKey;

        let chunk = Chunk::try_new(b"build output\n".to_vec()).unwrap();
        let encoded_chunk = encode::<ChunkSql, Chunk>(&chunk);
        assert_eq!(encoded_chunk, b"build output\n");
        assert_eq!(decode::<ChunkSql, Chunk>(&encoded_chunk), Ok(chunk));
        assert_eq!(
            refused::<ChunkSql, Chunk>(b""),
            "a job_log_chunk_data that log chunk must be 1..=65536 bytes"
        );
        assert_eq!(
            refused::<ChunkSql, Chunk>(&vec![b'x'; crate::types::ci::JOB_LOG_CHUNK_BYTES_MAX + 1]),
            "a job_log_chunk_data that log chunk must be 1..=65536 bytes"
        );

        let ci_digest = CiDigest::from_token_bytes(b"gci_secret");
        assert_eq!(
            encode::<Sha256Sql, CiDigest>(&ci_digest),
            sha2::Sha256::digest(b"gci_secret").as_slice()
        );

        let mcp_digest = McpDigest::from_token_bytes(b"gmcp_secret");
        assert_eq!(
            encode::<Sha256Sql, McpDigest>(&mcp_digest),
            sha2::Sha256::digest(b"gmcp_secret").as_slice()
        );

        let key_bytes = [7_u8; crate::types::nix_cache::ED25519_PUBLIC_KEY_BYTES];
        let public_key = PublicKey::from_bytes(key_bytes);
        let encoded_key = encode::<PublicKeySql, PublicKey>(&public_key);
        assert_eq!(encoded_key, key_bytes);
        assert_eq!(decode::<PublicKeySql, PublicKey>(&encoded_key), Ok(public_key));
        assert_eq!(
            refused::<PublicKeySql, PublicKey>(&[7_u8; 31]),
            "an ed25519_public_key that Ed25519 public key must be 32 bytes"
        );
        assert_eq!(
            refused::<PublicKeySql, PublicKey>(&[7_u8; 33]),
            "an ed25519_public_key that Ed25519 public key must be 32 bytes"
        );
    }
}
