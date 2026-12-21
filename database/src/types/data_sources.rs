pub const DATA_SOURCE_NAME_BYTES_MAX: usize = 64;
pub const DATA_SOURCE_BASE_URL_BYTES_MAX: usize = 512;
pub const DATA_SOURCE_FEED_UID_BYTES_MAX: usize = 40;
pub const DATA_SOURCE_FEED_NAME_BYTES_MAX: usize = 256;

const _: () = assert!(DATA_SOURCE_NAME_BYTES_MAX == 64);
const _: () = assert!(DATA_SOURCE_BASE_URL_BYTES_MAX == 512);
const _: () = assert!(DATA_SOURCE_FEED_UID_BYTES_MAX == 40);
const _: () = assert!(DATA_SOURCE_FEED_NAME_BYTES_MAX == 256);

crate::types::diesel_macros::sql_enum! {
    pub DataSourceKind as crate::schema::sql_types::DataSourceKind, "data_source_kind" {
        Grafana => "grafana",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub DataSourceFeedType
        as crate::schema::sql_types::DataSourceFeedType, "data_source_feed_type"
    {
        Prometheus => "prometheus",
        Loki => "loki",
        Tempo => "tempo",
    }
}

impl std::str::FromStr for DataSourceFeedType {
    type Err = crate::types::DomainTextError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL.iter().copied().find(|known| known.label() == text).ok_or_else(|| {
            crate::types::DomainTextError::new(
                "data_source_feed_type",
                "must be 'prometheus', 'loki', or 'tempo'",
            )
        })
    }
}

crate::types::diesel_macros::sql_enum! {
    pub DataSourceCheckOutcome
        as crate::schema::sql_types::DataSourceCheckOutcome, "data_source_check_outcome"
    {
        Healthy => "healthy",
        Unreachable => "unreachable",
        Redirected => "redirected",
        NotGrafana => "not_grafana",
        TokenRefused => "token_refused",
        NoUsableFeed => "no_usable_feed",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub DataSourceTokenAccess
        as crate::schema::sql_types::DataSourceTokenAccess, "data_source_token_access"
    {
        Viewer => "viewer",
        Elevated => "elevated",
        Unknown => "unknown",
    }
}

const fn is_lower_word(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

fn check_name(value: &str) -> Result<(), &'static str> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > DATA_SOURCE_NAME_BYTES_MAX {
        return Err("must be 1..=64 characters");
    }
    if !is_lower_word(bytes[0]) || !is_lower_word(bytes[bytes.len() - 1]) {
        return Err("must start and end with a lowercase ASCII letter or digit");
    }
    if !bytes.iter().all(|byte| is_lower_word(*byte) || *byte == b'-') {
        return Err("holds only lowercase ASCII letters, digits, and '-'");
    }
    Ok(())
}

fn check_base_url(value: &str) -> Result<(), &'static str> {
    if value.len() > DATA_SOURCE_BASE_URL_BYTES_MAX {
        return Err("must be at most 512 characters");
    }
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .ok_or("must start with https:// or http://")?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let in_authority =
        |byte: u8| is_lower_word(byte) || matches!(byte, b'.' | b':' | b'[' | b']' | b'-');
    if authority.is_empty() || !authority.bytes().all(in_authority) {
        return Err("must name a host, with no user, query, or fragment");
    }
    let in_path =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-');
    let segments_are_valid =
        path.split('/').skip(1).all(|segment| !segment.is_empty() && segment.bytes().all(in_path));
    if !segments_are_valid {
        return Err("has a path that is not plain '/'-separated segments");
    }
    Ok(())
}

fn check_feed_uid(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > DATA_SOURCE_FEED_UID_BYTES_MAX {
        return Err("must be 1..=40 characters");
    }
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) {
        return Err("holds only ASCII letters, digits, '-', and '_'");
    }
    Ok(())
}

fn check_feed_name(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > DATA_SOURCE_FEED_NAME_BYTES_MAX {
        return Err("must be 1..=256 bytes");
    }
    if value.trim() != value {
        return Err("must not have leading or trailing whitespace");
    }
    if value.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
        return Err("must not contain control characters");
    }
    Ok(())
}

crate::types::diesel_macros::validated_text_domain!(
    DataSourceName as "data_source_name" over DataSourceName, check: check_name
);
crate::types::diesel_macros::validated_text_domain!(
    DataSourceBaseUrl as "data_source_base_url" over DataSourceBaseUrl, check: check_base_url
);
crate::types::diesel_macros::validated_text_domain!(
    DataSourceFeedUid as "data_source_feed_uid" over DataSourceFeedUid, check: check_feed_uid
);
crate::types::diesel_macros::validated_text_domain!(
    DataSourceFeedName as "data_source_feed_name" over DataSourceFeedName, check: check_feed_name
);

impl DataSourceBaseUrl {
    #[must_use]
    pub fn is_https(&self) -> bool {
        self.as_str().starts_with("https://")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_base_url_is_a_scheme_a_host_and_a_plain_path() {
        for good in [
            "https://grafana.example.com",
            "https://grafana.example.com:3000",
            "http://grafana.monitoring.svc.cluster.local",
            "http://10.0.0.7:3000/grafana",
            "http://[fd00::1]:3000",
        ] {
            assert!(good.parse::<super::DataSourceBaseUrl>().is_ok(), "{good}");
        }
        let long = format!("https://{}", "a".repeat(super::DATA_SOURCE_BASE_URL_BYTES_MAX));
        for bad in [
            "",
            "grafana.example.com",
            "ftp://grafana.example.com",
            "https://",
            "https://user:pass@grafana.example.com",
            "https://Grafana.example.com",
            "https://grafana.example.com/",
            "https://grafana.example.com/a//b",
            "https://grafana.example.com/a/",
            "https://grafana.example.com/a?b=c",
            "https://grafana.example.com#a",
            "https://grafana.example.com\\@evil.example.com",
            "https://grafana example.com",
            &long,
        ] {
            assert!(bad.parse::<super::DataSourceBaseUrl>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn names_and_uids_keep_to_their_characters() {
        for good in ["homelab", "a", "grafana-2", &"a".repeat(64)] {
            assert!(good.parse::<super::DataSourceName>().is_ok(), "{good}");
        }
        for bad in ["", "-a", "a-", "Home", "a b", "a_b", &"a".repeat(65)] {
            assert!(bad.parse::<super::DataSourceName>().is_err(), "{bad:?}");
        }
        for good in ["loki", "P8E80F9AEF21F6940", "a_b-c", &"a".repeat(40)] {
            assert!(good.parse::<super::DataSourceFeedUid>().is_ok(), "{good}");
        }
        for bad in ["", "a/b", "a b", "../x", &"a".repeat(41)] {
            assert!(bad.parse::<super::DataSourceFeedUid>().is_err(), "{bad:?}");
        }
        for good in ["Loki", "Prometheus (prod)", "é"] {
            assert!(good.parse::<super::DataSourceFeedName>().is_ok(), "{good}");
        }
        for bad in ["", " a", "a ", "a\nb", "a\x7f", &"a".repeat(257)] {
            assert!(bad.parse::<super::DataSourceFeedName>().is_err(), "{bad:?}");
        }
    }
}
