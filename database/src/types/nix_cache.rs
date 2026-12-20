use std::io::Write as _;

pub const NIX_CACHE_NAME_SIZE_MAX: usize = 64;
pub const NIX_STORE_DIR: &str = "/nix/store";
pub const NIX_STORE_PREFIX: &str = "/nix/store/";
pub const NIX_STORE_HASH_LEN: usize = 32;
pub const NIX_BASE32_SHA256_LEN: usize = 52;
pub const NIX_HEX_SHA256_LEN: usize = 64;
pub const NIX_STORE_PATH_SIZE_MAX: usize = 512;
pub const NIX_STORE_BASENAME_SIZE_MAX: usize = NIX_STORE_PATH_SIZE_MAX - NIX_STORE_PREFIX.len();
pub const NIX_DERIVER_NAME_SIZE_MAX: usize = NIX_STORE_BASENAME_SIZE_MAX;
pub const NIX_REFERENCES_COUNT_MAX: usize = 4_096;
pub const NIX_SIGNATURES_COUNT_MAX: usize = 64;
pub const NIX_SIGNATURE_SIZE_MAX: usize = 512;
pub const NIX_CA_SIZE_MAX: usize = 256;
pub const NIX_UPSTREAM_KEYS_COUNT_MAX: usize = 8;
pub const NIX_PUBLIC_KEY_NAME_SIZE_MAX: usize = 128;
pub const NIXOS_PUBLIC_KEY: &str = "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY=";
pub const NIX_PUBLIC_KEY_BASE64_LEN: usize = 44;
pub const ED25519_PUBLIC_KEY_BYTES: usize = 32;
pub const NIX_CACHE_PRIORITY_DEFAULT: i32 = 40;

const NIX_BASE32_ALPHABET: &[u8; 32] = b"0123456789abcdfghijklmnpqrsvwxyz";

const _: () = assert!(NIX_STORE_PREFIX.len() == 11);
const _: () = assert!(NIX_STORE_BASENAME_SIZE_MAX == 501);
const _: () = assert!(NIX_DERIVER_NAME_SIZE_MAX == NIX_STORE_BASENAME_SIZE_MAX);
const _: () = assert!(NIX_BASE32_SHA256_LEN == 52);
const _: () = assert!(NIX_HEX_SHA256_LEN == 64);
const _: () = assert!(ED25519_PUBLIC_KEY_BYTES == 32);
const _: () = assert!(NIX_CACHE_PRIORITY_DEFAULT > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NixCacheValueError(&'static str);

impl NixCacheValueError {
    #[must_use]
    pub const fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl std::fmt::Display for NixCacheValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for NixCacheValueError {}

#[must_use]
pub const fn decode_nixbase32_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'd' => Some(byte - b'a' + 10),
        b'f'..=b'n' => Some(byte - b'f' + 14),
        b'p'..=b's' => Some(byte - b'p' + 23),
        b'v'..=b'z' => Some(byte - b'v' + 27),
        _ => None,
    }
}

#[must_use]
pub const fn is_nixbase32_byte(byte: u8) -> bool {
    decode_nixbase32_digit(byte).is_some()
}

#[must_use]
pub fn encode_nixbase32_sha256(digest: &crate::types::Sha256Digest) -> String {
    let bytes = digest.as_bytes();
    let mut encoded = String::with_capacity(NIX_BASE32_SHA256_LEN);
    let mut n = NIX_BASE32_SHA256_LEN;
    while n > 0 {
        n -= 1;
        let bit = n * 5;
        let i = bit / 8;
        let j = bit % 8;
        let lo = bytes[i] >> j;
        let hi = if j > 0 && i + 1 < bytes.len() { bytes[i + 1] << (8 - j) } else { 0 };
        let digit = usize::from((lo | hi) & 0x1f);
        encoded.push(char::from(NIX_BASE32_ALPHABET[digit]));
    }
    assert_eq!(encoded.len(), NIX_BASE32_SHA256_LEN);
    encoded
}

pub fn decode_nixbase32_sha256(
    text: &str,
) -> Result<crate::types::Sha256Digest, NixCacheValueError> {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_BASE32_SHA256_LEN {
        return Err(NixCacheValueError("nix base32 sha256 must be 52 characters"));
    }
    let mut out = [0_u8; crate::types::SHA256_BYTES];
    for (position, &byte) in bytes.iter().enumerate() {
        let digit = decode_nixbase32_digit(byte)
            .ok_or(NixCacheValueError("nix base32 sha256 contains an invalid character"))?;
        let n = NIX_BASE32_SHA256_LEN - 1 - position;
        let bit = n * 5;
        let i = bit / 8;
        let j = bit % 8;
        out[i] |= digit << j;
        let high = if j > 3 { digit >> (8 - j) } else { 0 };
        if high != 0 {
            let Some(next) = out.get_mut(i + 1) else {
                return Err(NixCacheValueError("nix base32 sha256 has non-zero padding bits"));
            };
            *next |= high;
        }
    }
    Ok(crate::types::Sha256Digest::from(out))
}

#[must_use]
pub fn encode_hex_sha256(digest: &crate::types::Sha256Digest) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(NIX_HEX_SHA256_LEN);
    for &byte in digest.as_bytes() {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    assert_eq!(encoded.len(), NIX_HEX_SHA256_LEN);
    encoded
}

pub fn decode_hex_sha256(text: &str) -> Result<crate::types::Sha256Digest, NixCacheValueError> {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_HEX_SHA256_LEN {
        return Err(NixCacheValueError("hex sha256 must be 64 characters"));
    }
    let hex_nibble = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out = [0_u8; crate::types::SHA256_BYTES];
    for (index, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[index * 2])
            .ok_or(NixCacheValueError("hex sha256 contains a non-hex character"))?;
        let lo = hex_nibble(bytes[index * 2 + 1])
            .ok_or(NixCacheValueError("hex sha256 contains a non-hex character"))?;
        *slot = (hi << 4) | lo;
    }
    Ok(crate::types::Sha256Digest::from(out))
}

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
#[diesel(sql_type = crate::schema::sql_types::NixNarCompression)]
pub enum NixNarCompression {
    Zstd,
}

impl NixNarCompression {
    pub const ALL: &[Self] = &[Self::Zstd];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zstd => "zstd",
        }
    }

    #[must_use]
    pub const fn file_extension(self) -> &'static str {
        match self {
            Self::Zstd => "nar.zst",
        }
    }
}

impl std::fmt::Display for NixNarCompression {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::NixNarCompression, diesel::pg::Pg>
    for NixNarCompression
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::NixNarCompression, diesel::pg::Pg>
    for NixNarCompression
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        match text {
            "zstd" => Ok(Self::Zstd),
            other => Err(format!("unknown nix_nar_compression {other:?}").into()),
        }
    }
}

const fn is_cache_name(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > NIX_CACHE_NAME_SIZE_MAX {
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
    !word_starts
}

const fn is_store_hash(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_STORE_HASH_LEN {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() {
        if !is_nixbase32_byte(bytes[index]) {
            return false;
        }
        index += 1;
    }
    true
}

const fn is_store_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'_' | b'?' | b'=' | b'-')
}

fn is_store_basename(text: &str) -> bool {
    if text.len() <= NIX_STORE_HASH_LEN + 1
        || NIX_STORE_PREFIX.len() + text.len() > NIX_STORE_PATH_SIZE_MAX
    {
        return false;
    }
    let Some((hash, rest)) = text.split_at_checked(NIX_STORE_HASH_LEN) else {
        return false;
    };
    if !is_store_hash(hash) {
        return false;
    }
    let Some(name) = rest.strip_prefix('-') else {
        return false;
    };
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    name.bytes().all(is_store_name_byte)
}

fn is_store_path(text: &str) -> bool {
    if text.len() > NIX_STORE_PATH_SIZE_MAX {
        return false;
    }
    let Some(basename) = text.strip_prefix(NIX_STORE_PREFIX) else {
        return false;
    };
    is_store_basename(basename)
}

fn is_deriver_name(text: &str) -> bool {
    if text.len() > NIX_DERIVER_NAME_SIZE_MAX {
        return false;
    }
    let Some(stem) = text.strip_suffix(".drv") else {
        return false;
    };
    if stem.len() <= NIX_STORE_HASH_LEN + 1 {
        return false;
    }
    is_store_basename(text)
}

fn is_signature_text(text: &str) -> bool {
    if text.is_empty() || text.len() > NIX_SIGNATURE_SIZE_MAX {
        return false;
    }
    let Some((name, sig)) = text.split_once(':') else {
        return false;
    };
    if name.is_empty() || sig.is_empty() {
        return false;
    }
    text.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
}

fn is_public_key_text(text: &str) -> bool {
    let Some((name, key)) = text.split_once(':') else {
        return false;
    };
    let Some((last, body)) = key.strip_suffix('=').and_then(|key| key.as_bytes().split_last())
    else {
        return false;
    };
    !name.is_empty()
        && name.len() <= NIX_PUBLIC_KEY_NAME_SIZE_MAX
        && name.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
        && key.len() == NIX_PUBLIC_KEY_BASE64_LEN
        && body.iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
        && b"AEIMQUYcgkosw048".contains(last)
}

fn is_ca_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= NIX_CA_SIZE_MAX
        && text.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
}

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
#[diesel(sql_type = crate::schema::sql_types::NixCacheName)]
pub struct NixCacheName(String);

impl NixCacheName {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_cache_name(&text) {
            return Err(NixCacheValueError(
                "cache name must be lowercase alphanumeric words joined by '.', '_' or '-', \
                 at most 64 bytes",
            ));
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for NixCacheName {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for NixCacheName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for NixCacheName {
    type Err = NixCacheValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::NixCacheName, diesel::pg::Pg>
    for NixCacheName
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::NixCacheName, diesel::pg::Pg>
    for NixCacheName
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(|error| format!("a nix_cache_name that {error}").into())
    }
}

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
#[diesel(sql_type = crate::schema::sql_types::NixStoreHash)]
pub struct NixStoreHash(String);

impl NixStoreHash {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_store_hash(&text) {
            return Err(NixCacheValueError("store hash must be 32 Nix base32 characters"));
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for NixStoreHash {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for NixStoreHash {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for NixStoreHash {
    type Err = NixCacheValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::NixStoreHash, diesel::pg::Pg>
    for NixStoreHash
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::NixStoreHash, diesel::pg::Pg>
    for NixStoreHash
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(|error| format!("a nix_store_hash that {error}").into())
    }
}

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
#[diesel(sql_type = crate::schema::sql_types::NixStorePath)]
pub struct NixStorePath(String);

impl NixStorePath {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_store_path(&text) {
            return Err(NixCacheValueError(
                "store path must be /nix/store/<32-char hash>-<name>, at most 512 bytes",
            ));
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }

    #[must_use]
    pub fn basename(&self) -> &str {
        self.0
            .strip_prefix(NIX_STORE_PREFIX)
            .unwrap_or_else(|| unreachable!("validated NixStorePath starts with /nix/store/"))
    }

    #[must_use]
    pub fn store_hash(&self) -> NixStoreHash {
        let hash = &self.basename()[..NIX_STORE_HASH_LEN];
        NixStoreHash::parse(hash)
            .unwrap_or_else(|_| unreachable!("validated NixStorePath starts with valid store hash"))
    }
}

impl std::ops::Deref for NixStorePath {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for NixStorePath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for NixStorePath {
    type Err = NixCacheValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::NixStorePath, diesel::pg::Pg>
    for NixStorePath
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::NixStorePath, diesel::pg::Pg>
    for NixStorePath
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(|error| format!("a nix_store_path that {error}").into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NixStoreBasename(String);

impl NixStoreBasename {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_store_basename(&text) {
            return Err(NixCacheValueError("store basename must be <32-char hash>-<name>"));
        }
        Ok(Self(text))
    }

    pub fn from_store_path_or_basename(text: &str) -> Result<Self, NixCacheValueError> {
        let stripped = text.strip_prefix(NIX_STORE_PREFIX).unwrap_or(text);
        Self::parse(stripped)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for NixStoreBasename {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for NixStoreBasename {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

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
#[diesel(sql_type = crate::schema::sql_types::NixDeriverName)]
pub struct NixDeriverName(String);

impl NixDeriverName {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_deriver_name(&text) {
            return Err(NixCacheValueError("deriver name must be <32-char hash>-<name>.drv"));
        }
        Ok(Self(text))
    }

    pub fn from_store_path_or_basename(text: &str) -> Result<Self, NixCacheValueError> {
        let stripped = text.strip_prefix(NIX_STORE_PREFIX).unwrap_or(text);
        Self::parse(stripped)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for NixDeriverName {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for NixDeriverName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::NixDeriverName, diesel::pg::Pg>
    for NixDeriverName
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::NixDeriverName, diesel::pg::Pg>
    for NixDeriverName
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(|error| format!("a nix_deriver_name that {error}").into())
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct NixReferences(Vec<NixStoreBasename>);

impl NixReferences {
    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn parse_and_sort(items: Vec<String>) -> Result<Self, NixCacheValueError> {
        if items.len() > NIX_REFERENCES_COUNT_MAX {
            return Err(NixCacheValueError("at most 4096 references are allowed"));
        }
        let mut unique = std::collections::BTreeSet::new();
        for item in items {
            let basename = NixStoreBasename::from_store_path_or_basename(&item)?;
            unique.insert(basename);
        }
        Ok(Self(unique.into_iter().collect()))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[NixStoreBasename] {
        &self.0
    }
}

impl
    diesel::serialize::ToSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for NixReferences
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        let items: Vec<Option<&str>> =
            self.0.iter().map(|reference| Some(reference.as_str())).collect();
        diesel::serialize::ToSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::to_sql(&items, &mut out.reborrow())
    }
}

impl
    diesel::deserialize::FromSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for NixReferences
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let items: Vec<Option<String>> = diesel::deserialize::FromSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        if items.len() > NIX_REFERENCES_COUNT_MAX {
            return Err("a references_basenames array exceeding 4096 entries".into());
        }
        let mut unique = std::collections::BTreeSet::new();
        for item in items {
            let value = item.ok_or("a references_basenames array containing NULL")?;
            let basename = NixStoreBasename::parse(value)
                .map_err(|error| format!("a references_basenames array entry that {error}"))?;
            if !unique.insert(basename) {
                return Err("a references_basenames array containing duplicate entries".into());
            }
        }
        Ok(Self(unique.into_iter().collect()))
    }
}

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
#[diesel(sql_type = diesel::sql_types::Text)]
pub struct NixSignature(String);

impl NixSignature {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_signature_text(&text) {
            return Err(NixCacheValueError(
                "signature must be printable non-whitespace <key-name>:<signature>, \
                 at most 512 bytes",
            ));
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for NixSignature {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct NixSignatures(Vec<NixSignature>);

impl NixSignatures {
    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn parse(items: Vec<String>) -> Result<Self, NixCacheValueError> {
        if items.len() > NIX_SIGNATURES_COUNT_MAX {
            return Err(NixCacheValueError("at most 64 signatures are allowed"));
        }
        let mut parsed = Vec::with_capacity(items.len());
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            let sig = NixSignature::parse(item)?;
            if seen.insert(sig.clone()) {
                parsed.push(sig);
            }
        }
        Ok(Self(parsed))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[NixSignature] {
        &self.0
    }
}

impl
    diesel::serialize::ToSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for NixSignatures
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        let items: Vec<Option<&str>> = self.0.iter().map(|sig| Some(sig.as_str())).collect();
        diesel::serialize::ToSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::to_sql(&items, &mut out.reborrow())
    }
}

impl
    diesel::deserialize::FromSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for NixSignatures
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let items: Vec<Option<String>> = diesel::deserialize::FromSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        if items.len() > NIX_SIGNATURES_COUNT_MAX {
            return Err("a signatures array exceeding 64 entries".into());
        }
        let mut parsed = Vec::with_capacity(items.len());
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            let value = item.ok_or("a signatures array containing NULL")?;
            let sig = NixSignature::parse(value)
                .map_err(|error| format!("a signatures array entry that {error}"))?;
            if !seen.insert(sig.clone()) {
                return Err("a signatures array containing duplicate entries".into());
            }
            parsed.push(sig);
        }
        Ok(Self(parsed))
    }
}

macro_rules! plain_text {
    ($type:ident) => {
        impl diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg> for $type {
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

        impl diesel::deserialize::FromSql<diesel::sql_types::Text, diesel::pg::Pg> for $type {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                Ok(Self::parse(text)?)
            }
        }
    };
}

plain_text!(NixSignature);
plain_text!(NixMachineKey);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Text)]
pub struct NixMachineKey(NixPublicKey);

impl NixMachineKey {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let key = NixPublicKey::parse(text)?;
        if !key
            .name()
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(NixCacheValueError(
                "the name of a machine's key holds only letters, digits, '.', '_' and '-'",
            ));
        }
        Ok(Self(key))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    #[must_use]
    pub fn name(&self) -> &str {
        self.0.name()
    }

    #[must_use]
    pub fn is_same_key(&self, other: &Self) -> bool {
        let material = |key: &Self| key.as_str()[key.name().len()..].to_owned();
        material(self) == material(other)
    }
}

impl std::fmt::Display for NixMachineKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, formatter)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixPublicKey(String);

impl NixPublicKey {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_public_key_text(&text) {
            return Err(NixCacheValueError(
                "public key must be <name>:<base64 Ed25519 key>, with a printable name of at \
                 most 128 bytes",
            ));
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn name(&self) -> &str {
        let Some((name, _)) = self.0.split_once(':') else {
            unreachable!("a parsed public key has a name")
        };
        name
    }
}

impl std::fmt::Display for NixPublicKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct NixUpstreamKeys(Vec<NixPublicKey>);

impl NixUpstreamKeys {
    #[must_use]
    pub fn nixos() -> Self {
        Self::parse([NIXOS_PUBLIC_KEY])
            .unwrap_or_else(|_| unreachable!("the key of cache.nixos.org is valid"))
    }

    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn parse<Item: Into<String>>(
        items: impl IntoIterator<Item = Item>,
    ) -> Result<Self, NixCacheValueError> {
        let mut parsed: Vec<NixPublicKey> = Vec::new();
        for item in items {
            if parsed.len() == NIX_UPSTREAM_KEYS_COUNT_MAX {
                return Err(NixCacheValueError("at most 8 upstream keys are allowed"));
            }
            let key = NixPublicKey::parse(item)?;
            if parsed.iter().any(|known| known.name() == key.name()) {
                return Err(NixCacheValueError("upstream keys must have distinct names"));
            }
            parsed.push(key);
        }
        assert!(parsed.len() <= NIX_UPSTREAM_KEYS_COUNT_MAX);
        Ok(Self(parsed))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[NixPublicKey] {
        &self.0
    }
}

impl
    diesel::serialize::ToSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for NixUpstreamKeys
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        let items: Vec<Option<&str>> = self.0.iter().map(|key| Some(key.as_str())).collect();
        diesel::serialize::ToSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::to_sql(&items, &mut out.reborrow())
    }
}

impl
    diesel::deserialize::FromSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for NixUpstreamKeys
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let items: Vec<Option<String>> = diesel::deserialize::FromSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        let items: Vec<String> = items
            .into_iter()
            .collect::<Option<_>>()
            .ok_or("an upstream_public_keys array containing NULL")?;
        Ok(Self::parse(items).map_err(|error| format!("an upstream_public_keys array: {error}"))?)
    }
}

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
#[diesel(sql_type = crate::schema::sql_types::NixCa)]
pub struct NixCa(String);

impl NixCa {
    pub fn parse(text: impl Into<String>) -> Result<Self, NixCacheValueError> {
        let text = text.into();
        if !is_ca_text(&text) {
            return Err(NixCacheValueError(
                "CA field must be 1..=256 printable non-whitespace ASCII bytes",
            ));
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for NixCa {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::NixCa, diesel::pg::Pg> for NixCa {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::NixCa, diesel::pg::Pg> for NixCa {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(|error| format!("a nix_ca field that {error}").into())
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::Ed25519PublicKey)]
pub struct Ed25519PublicKey([u8; ED25519_PUBLIC_KEY_BYTES]);

impl Ed25519PublicKey {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; ED25519_PUBLIC_KEY_BYTES]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; ED25519_PUBLIC_KEY_BYTES] {
        &self.0
    }
}

impl TryFrom<&[u8]> for Ed25519PublicKey {
    type Error = NixCacheValueError;

    fn try_from(bytes: &[u8]) -> Result<Self, Self::Error> {
        let array: [u8; ED25519_PUBLIC_KEY_BYTES] = bytes
            .try_into()
            .map_err(|_| NixCacheValueError("Ed25519 public key must be 32 bytes"))?;
        Ok(Self(array))
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::Ed25519PublicKey, diesel::pg::Pg>
    for Ed25519PublicKey
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Binary, diesel::pg::Pg>::to_sql(
            self.0.as_slice(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::Ed25519PublicKey, diesel::pg::Pg>
    for Ed25519PublicKey
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: Vec<u8> =
            diesel::deserialize::FromSql::<diesel::sql_types::Binary, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(raw.as_slice())
            .map_err(|error| format!("an ed25519_public_key that {error}").into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nixbase32_matches_real_nix_sha256_vectors_and_rejects_non_canonical_inputs() {
        let hex_zstd = "d988ce653bb5325ba87a65b6b0ccb41bae9c441cae112aba7058680705231d46";
        let nix32_zstd = "0ihx4c2hfs2qf2x2l4df3i29rbhvnk6b1dk5gal5ncmm7djwx26r";
        let digest = crate::types::nix_cache::decode_hex_sha256(hex_zstd).unwrap();
        assert_eq!(crate::types::nix_cache::encode_hex_sha256(&digest), hex_zstd);
        assert_eq!(crate::types::nix_cache::encode_nixbase32_sha256(&digest), nix32_zstd);
        assert_eq!(crate::types::nix_cache::decode_nixbase32_sha256(nix32_zstd).unwrap(), digest);

        let public_key_nar_b32 = "108fp22ypinlyjzm1mf14mv5ks2h82qbwr2aqnz0v6dbqh14bcfl";
        let decoded = crate::types::nix_cache::decode_nixbase32_sha256(public_key_nar_b32).unwrap();
        assert_eq!(crate::types::nix_cache::encode_nixbase32_sha256(&decoded), public_key_nar_b32);

        let all_zeros = crate::types::Sha256Digest::from([0_u8; 32]);
        let zeros_b32 = crate::types::nix_cache::encode_nixbase32_sha256(&all_zeros);
        assert_eq!(zeros_b32, "0".repeat(52));
        assert_eq!(
            crate::types::nix_cache::decode_nixbase32_sha256(&zeros_b32).unwrap(),
            all_zeros
        );

        let all_ones = crate::types::Sha256Digest::from([0xff_u8; 32]);
        let ones_b32 = crate::types::nix_cache::encode_nixbase32_sha256(&all_ones);
        assert!(ones_b32.starts_with('1'), "{ones_b32}");
        assert_eq!(crate::types::nix_cache::decode_nixbase32_sha256(&ones_b32).unwrap(), all_ones);

        let mut non_canonical = "2".to_owned();
        non_canonical.push_str(&"0".repeat(51));
        assert!(crate::types::nix_cache::decode_nixbase32_sha256(&non_canonical).is_err());

        for bad in [
            "",
            "short",
            &"e".repeat(52),
            &"o".repeat(52),
            &"t".repeat(52),
            &"u".repeat(52),
            &"0".repeat(53),
        ] {
            assert!(crate::types::nix_cache::decode_nixbase32_sha256(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn validates_cache_names_store_paths_derivers_references_and_signatures() {
        for good in ["main", "homelab-cache", "fleet_1.prod", "a"] {
            assert_eq!(
                good.parse::<crate::types::nix_cache::NixCacheName>().unwrap().as_str(),
                good
            );
        }
        for bad in ["", "Main", "-lead", "trail-", "a--b", "a/b", "a:b", &"a".repeat(65)] {
            assert!(bad.parse::<crate::types::nix_cache::NixCacheName>().is_err(), "{bad:?}");
        }

        let path = crate::types::nix_cache::NixStorePath::parse(
            "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key",
        )
        .unwrap();
        assert_eq!(path.store_hash().as_str(), "2al3w435kf5zd3b46yspkwg0vbkabcyb");
        assert_eq!(path.basename(), "2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key");

        for bad_path in [
            "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-.",
            "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-..",
            "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-",
            "/nix/store/eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee-bad",
            "/tmp/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key",
            "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-a/b",
        ] {
            assert!(
                crate::types::nix_cache::NixStorePath::parse(bad_path).is_err(),
                "{bad_path:?}"
            );
        }

        let deriver = crate::types::nix_cache::NixDeriverName::from_store_path_or_basename(
            "/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv",
        )
        .unwrap();
        assert_eq!(deriver.as_str(), "a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv");
        assert!(
            crate::types::nix_cache::NixDeriverName::parse(
                "a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-not-a-deriver"
            )
            .is_err()
        );

        let refs = crate::types::nix_cache::NixReferences::parse_and_sort(vec![
            "/nix/store/k9j95q6b9888dhfj4ymxxjh2m3ibdsyp-zstd-1.5.7".to_owned(),
            "754mnxiiif3q5jm5qvczm0a0d50bp9zf-glibc-2.44-57".to_owned(),
            "/nix/store/754mnxiiif3q5jm5qvczm0a0d50bp9zf-glibc-2.44-57".to_owned(),
        ])
        .unwrap();
        assert_eq!(
            refs.as_slice()
                .iter()
                .map(crate::types::nix_cache::NixStoreBasename::as_str)
                .collect::<Vec<_>>(),
            [
                "754mnxiiif3q5jm5qvczm0a0d50bp9zf-glibc-2.44-57",
                "k9j95q6b9888dhfj4ymxxjh2m3ibdsyp-zstd-1.5.7",
            ]
        );
    }
}
