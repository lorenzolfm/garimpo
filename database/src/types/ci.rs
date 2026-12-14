use sha2::Digest as _;

pub const LABEL_SIZE_MAX: usize = 64;
pub const LABELS_COUNT_MAX: usize = 32;
pub const TRUSTED_AUTHORS_COUNT_MAX: usize = 64;
pub const JOB_DEPENDENCIES_COUNT_MAX: usize = 64;
pub const WORKER_MAX_CONCURRENCY_MAX: i16 = 256;
pub const JOB_MAX_ATTEMPTS_MAX: i16 = 100;
pub const JOB_LOG_CHUNK_BYTES_MAX: usize = 65_536;
pub const JOB_LOG_TOTAL_BYTES_MAX: i32 = 16_777_216;
pub const JOB_SPEC_JSON_BYTES_MAX: usize = 65_536;
pub const PROJECT_SECRET_PLAINTEXT_BYTES_MAX: usize = 65_536;
pub const CI_TOKEN_TEXT_BYTES_MAX: usize = 256;
pub const CI_TOKEN_BYTES: usize = 32;
pub const CI_TOKEN_DIGEST_BYTES: usize = 32;

const _: () = assert!(size_of::<sha2::digest::Output<sha2::Sha256>>() == CI_TOKEN_DIGEST_BYTES);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkerTarget {
    X86_64Linux,
    Aarch64Linux,
    I686Linux,
    X86_64Darwin,
    Aarch64Darwin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedWorkerTarget {
    pub os: crate::types::WorkerOs,
    pub arch: crate::types::WorkerArch,
}

impl std::fmt::Display for UnsupportedWorkerTarget {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "unsupported worker target: {}-{}", self.arch.as_str(), self.os.as_str())
    }
}

impl std::error::Error for UnsupportedWorkerTarget {}

impl WorkerTarget {
    #[must_use]
    pub const fn os(self) -> crate::types::WorkerOs {
        match self {
            Self::X86_64Linux | Self::Aarch64Linux | Self::I686Linux => {
                crate::types::WorkerOs::Linux
            },
            Self::X86_64Darwin | Self::Aarch64Darwin => crate::types::WorkerOs::Darwin,
        }
    }

    #[must_use]
    pub const fn arch(self) -> crate::types::WorkerArch {
        match self {
            Self::X86_64Linux | Self::X86_64Darwin => crate::types::WorkerArch::X86_64,
            Self::Aarch64Linux | Self::Aarch64Darwin => crate::types::WorkerArch::Aarch64,
            Self::I686Linux => crate::types::WorkerArch::I686,
        }
    }

    pub const fn from_parts(
        os: crate::types::WorkerOs,
        arch: crate::types::WorkerArch,
    ) -> Result<Self, UnsupportedWorkerTarget> {
        match (os, arch) {
            (crate::types::WorkerOs::Linux, crate::types::WorkerArch::X86_64) => {
                Ok(Self::X86_64Linux)
            },
            (crate::types::WorkerOs::Linux, crate::types::WorkerArch::Aarch64) => {
                Ok(Self::Aarch64Linux)
            },
            (crate::types::WorkerOs::Linux, crate::types::WorkerArch::I686) => Ok(Self::I686Linux),
            (crate::types::WorkerOs::Darwin, crate::types::WorkerArch::X86_64) => {
                Ok(Self::X86_64Darwin)
            },
            (crate::types::WorkerOs::Darwin, crate::types::WorkerArch::Aarch64) => {
                Ok(Self::Aarch64Darwin)
            },
            (crate::types::WorkerOs::Darwin, crate::types::WorkerArch::I686) => {
                Err(UnsupportedWorkerTarget { os, arch })
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixCapability {
    Absent,
    Available { eval_jobs: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerCapabilities {
    nix: NixCapability,
    podman: bool,
    docker: bool,
    attic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NixEvalJobsRequiresNix;

impl std::fmt::Display for NixEvalJobsRequiresNix {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("nix_eval_jobs requires nix capability")
    }
}

impl std::error::Error for NixEvalJobsRequiresNix {}

impl NixCapability {
    pub const fn from_flags(nix: bool, eval_jobs: bool) -> Result<Self, NixEvalJobsRequiresNix> {
        if eval_jobs && !nix {
            return Err(NixEvalJobsRequiresNix);
        }
        if nix { Ok(Self::Available { eval_jobs }) } else { Ok(Self::Absent) }
    }
}

impl WorkerCapabilities {
    #[must_use]
    pub const fn new(nix: NixCapability, podman: bool, docker: bool, attic: bool) -> Self {
        Self { nix, podman, docker, attic }
    }

    #[must_use]
    pub const fn nix(self) -> bool {
        matches!(self.nix, NixCapability::Available { .. })
    }

    #[must_use]
    pub const fn nix_eval_jobs(self) -> bool {
        matches!(self.nix, NixCapability::Available { eval_jobs: true })
    }

    #[must_use]
    pub const fn podman(self) -> bool {
        self.podman
    }

    #[must_use]
    pub const fn docker(self) -> bool {
        self.docker
    }

    #[must_use]
    pub const fn attic(self) -> bool {
        self.attic
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidValue(&'static str);

impl InvalidValue {
    #[must_use]
    pub const fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl std::fmt::Display for InvalidValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for InvalidValue {}

macro_rules! validated_text {
    ($name:ident as $sql:ty, $domain:literal, $validate:ident, $reason:literal) => {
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
            pub fn parse(text: impl Into<String>) -> Result<Self, InvalidValue> {
                let text = text.into();
                if !$validate(&text) {
                    return Err(InvalidValue($reason));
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
        }

        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = InvalidValue;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::parse(text)
            }
        }

        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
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

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                Self::parse(text)
                    .map_err(|error| format!(concat!("a ", $domain, " that {}"), error).into())
            }
        }
    };
}

pub(crate) const fn is_label(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > LABEL_SIZE_MAX {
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

const fn has_double(bytes: &[u8], target: u8) -> bool {
    let mut index = 1;
    while index < bytes.len() {
        if bytes[index - 1] == target && bytes[index] == target {
            return true;
        }
        index += 1;
    }
    false
}

const fn is_secret_name(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_uppercase() {
        return false;
    }
    let mut index = 1;
    while index < bytes.len() {
        match bytes[index] {
            b'A'..=b'Z' | b'0'..=b'9' | b'_' => {},
            _ => return false,
        }
        index += 1;
    }
    true
}

fn is_branch_pattern(text: &str) -> bool {
    let bytes = text.as_bytes();
    let rest = if let Some(rest) = bytes.strip_prefix(b"refs/heads/") {
        rest
    } else if let Some(rest) = bytes.strip_prefix(b"refs/tags/") {
        rest
    } else {
        return false;
    };
    if rest.is_empty() || rest.len() > 240 {
        return false;
    }
    if rest[rest.len() - 1] == b'/' || has_double(rest, b'.') || has_double(bytes, b'/') {
        return false;
    }
    let mut index = 0;
    while index < rest.len() {
        match rest[index] {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'/' | b'*' | b'-' => {},
            _ => return false,
        }
        index += 1;
    }
    true
}

validated_text!(
    SecretName as crate::schema::sql_types::SecretName,
    "secret_name",
    is_secret_name,
    "must match ^[A-Z][A-Z0-9_]{0,63}$"
);

validated_text!(
    BranchPattern as crate::schema::sql_types::BranchPattern,
    "branch_pattern",
    is_branch_pattern,
    "must start with 'refs/heads/' or 'refs/tags/' and never 'refs/pull/'"
);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeployRef(crate::types::GitRefName);

impl DeployRef {
    #[must_use]
    pub fn from_git_ref(ref_name: &crate::types::GitRefName) -> Option<Self> {
        let text = ref_name.as_str();
        if text.starts_with("refs/heads/") || text.starts_with("refs/tags/") {
            Some(Self(ref_name.clone()))
        } else {
            None
        }
    }

    #[must_use]
    pub fn for_trigger_and_ref(
        trigger_event: crate::types::RunTriggerEvent,
        ref_name: &crate::types::GitRefName,
    ) -> Option<Self> {
        if trigger_event == crate::types::RunTriggerEvent::PullRequest {
            return None;
        }
        Self::from_git_ref(ref_name)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl BranchPattern {
    #[must_use]
    pub fn matches_deploy_ref(&self, deploy_ref: &DeployRef) -> bool {
        glob_matches(self.as_str().as_bytes(), deploy_ref.as_str().as_bytes())
    }

    #[must_use]
    pub fn specificity(&self) -> (bool, usize) {
        let bytes = self.as_str().as_bytes();
        let exact = !bytes.contains(&b'*');
        let literal_len = bytes.iter().filter(|&&byte| byte != b'*').count();
        (exact, literal_len)
    }
}

fn glob_matches(pattern: &[u8], text: &[u8]) -> bool {
    let mut pattern_index = 0;
    let mut text_index = 0;
    let mut star_pattern = None;
    let mut star_text = 0;
    while text_index < text.len() {
        if pattern_index < pattern.len() && pattern[pattern_index] == text[text_index] {
            pattern_index += 1;
            text_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == b'*' {
            star_pattern = Some(pattern_index);
            pattern_index += 1;
            star_text = text_index;
        } else if let Some(star) = star_pattern {
            pattern_index = star + 1;
            star_text += 1;
            text_index = star_text;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == b'*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Label(String);

impl Label {
    pub fn parse(text: impl Into<String>) -> Result<Self, InvalidValue> {
        let text = text.into();
        if !is_label(&text) {
            return Err(InvalidValue(
                "must be lowercase alphanumeric words joined by '.', '_' or '-', at most 64 bytes",
            ));
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for Label {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct Labels(Vec<Label>);

impl Labels {
    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn parse(items: Vec<String>) -> Result<Self, InvalidValue> {
        if items.len() > LABELS_COUNT_MAX {
            return Err(InvalidValue("at most 32 labels are allowed"));
        }
        let mut parsed = Vec::with_capacity(items.len());
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            let label = Label::parse(item)?;
            if !seen.insert(label.clone()) {
                return Err(InvalidValue("duplicate label"));
            }
            parsed.push(label);
        }
        Ok(Self(parsed))
    }

    pub fn merge_unique(&self, extra: &Self) -> Result<Self, InvalidValue> {
        let mut merged = self.0.clone();
        let mut seen: std::collections::BTreeSet<&str> = self.0.iter().map(Label::as_str).collect();
        for label in &extra.0 {
            if seen.insert(label.as_str()) {
                merged.push(label.clone());
            }
        }
        if merged.len() > LABELS_COUNT_MAX {
            return Err(InvalidValue("merged labels exceed 32"));
        }
        Ok(Self(merged))
    }

    #[must_use]
    pub fn contains_all(&self, required: &Self) -> bool {
        required.0.iter().all(|req| self.0.iter().any(|held| held == req))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Label] {
        &self.0
    }

    #[must_use]
    pub fn to_strings(&self) -> Vec<String> {
        self.0.iter().map(|label| label.0.clone()).collect()
    }
}

impl
    diesel::serialize::ToSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for Labels
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        let items: Vec<Option<&str>> = self.0.iter().map(|label| Some(label.as_str())).collect();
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
    > for Labels
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: Vec<Option<String>> = diesel::deserialize::FromSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        let mut strings = Vec::with_capacity(raw.len());
        for item in raw {
            let Some(item) = item else {
                return Err("a labels array containing NULL".into());
            };
            strings.push(item);
        }
        Self::parse(strings).map_err(|error| format!("invalid labels: {error}").into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedAuthors(Vec<crate::types::GithubLogin>);

impl TrustedAuthors {
    pub fn parse(items: Vec<String>) -> Result<Self, InvalidValue> {
        if items.is_empty() {
            return Err(InvalidValue("trusted_authors must contain at least one login"));
        }
        if items.len() > TRUSTED_AUTHORS_COUNT_MAX {
            return Err(InvalidValue("at most 64 trusted authors are allowed"));
        }
        let mut parsed = Vec::with_capacity(items.len());
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            let login = crate::types::GithubLogin::try_from(item)
                .map_err(|error| InvalidValue(error.reason()))?;
            if !seen.insert(login.clone()) {
                return Err(InvalidValue("duplicate trusted author"));
            }
            parsed.push(login);
        }
        Ok(Self(parsed))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[crate::types::GithubLogin] {
        &self.0
    }

    #[must_use]
    pub fn to_strings(&self) -> Vec<String> {
        self.0.iter().map(|login| login.as_str().to_owned()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustPolicy {
    TrustedAuthorsOnly { authors: TrustedAuthors, allow_forks: bool },
    AnyAuthor,
}

impl TrustPolicy {
    #[must_use]
    pub const fn trusted_only(authors: TrustedAuthors) -> Self {
        Self::TrustedAuthorsOnly { authors, allow_forks: false }
    }

    pub fn from_stored(
        trusted_authors_only: bool,
        trusted_authors: Vec<Option<String>>,
        allow_forks: bool,
    ) -> Result<Self, InvalidValue> {
        let mut strings = Vec::with_capacity(trusted_authors.len());
        for item in trusted_authors {
            let Some(item) = item else {
                return Err(InvalidValue("trusted_authors contains NULL"));
            };
            strings.push(item);
        }
        if trusted_authors_only {
            let authors = TrustedAuthors::parse(strings)?;
            Ok(Self::TrustedAuthorsOnly { authors, allow_forks })
        } else {
            if !strings.is_empty() {
                return Err(InvalidValue(
                    "trusted_authors must be empty when trusted_authors_only is false",
                ));
            }
            if allow_forks {
                return Err(InvalidValue("allow_forks requires trusted_authors_only"));
            }
            Ok(Self::AnyAuthor)
        }
    }

    #[must_use]
    pub const fn trusted_authors_only(&self) -> bool {
        matches!(self, Self::TrustedAuthorsOnly { .. })
    }

    #[must_use]
    pub const fn allow_forks(&self) -> bool {
        match self {
            Self::TrustedAuthorsOnly { allow_forks, .. } => *allow_forks,
            Self::AnyAuthor => false,
        }
    }

    #[must_use]
    pub fn stored_authors(&self) -> Vec<Option<String>> {
        match self {
            Self::TrustedAuthorsOnly { authors, .. } => {
                authors.as_slice().iter().map(|login| Some(login.as_str().to_owned())).collect()
            },
            Self::AnyAuthor => Vec::new(),
        }
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct JobDependencies(Vec<crate::types::JobName>);

impl JobDependencies {
    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn parse(
        items: Vec<String>,
        self_name: &crate::types::JobName,
    ) -> Result<Self, InvalidValue> {
        if items.len() > JOB_DEPENDENCIES_COUNT_MAX {
            return Err(InvalidValue("at most 64 job dependencies are allowed"));
        }
        let mut parsed = Vec::with_capacity(items.len());
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            let dep = crate::types::JobName::try_from(item)
                .map_err(|error| InvalidValue(error.reason()))?;
            if &dep == self_name {
                return Err(InvalidValue("a job cannot depend on itself"));
            }
            if !seen.insert(dep.clone()) {
                return Err(InvalidValue("duplicate job dependency"));
            }
            parsed.push(dep);
        }
        Ok(Self(parsed))
    }

    fn parse_stored(items: Vec<String>) -> Result<Self, InvalidValue> {
        if items.len() > JOB_DEPENDENCIES_COUNT_MAX {
            return Err(InvalidValue("at most 64 job dependencies are allowed"));
        }
        let mut parsed = Vec::with_capacity(items.len());
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            let dep = crate::types::JobName::try_from(item)
                .map_err(|error| InvalidValue(error.reason()))?;
            if !seen.insert(dep.clone()) {
                return Err(InvalidValue("duplicate job dependency"));
            }
            parsed.push(dep);
        }
        Ok(Self(parsed))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[crate::types::JobName] {
        &self.0
    }

    #[must_use]
    pub fn to_strings(&self) -> Vec<String> {
        self.0.iter().map(|name| name.as_str().to_owned()).collect()
    }
}

impl
    diesel::serialize::ToSql<
        diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
        diesel::pg::Pg,
    > for JobDependencies
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        let items: Vec<Option<&str>> = self.0.iter().map(|name| Some(name.as_str())).collect();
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
    > for JobDependencies
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: Vec<Option<String>> = diesel::deserialize::FromSql::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        let mut strings = Vec::with_capacity(raw.len());
        for item in raw {
            let Some(item) = item else {
                return Err("a depends_on array containing NULL".into());
            };
            strings.push(item);
        }
        Self::parse_stored(strings).map_err(|error| format!("invalid depends_on: {error}").into())
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::JobLogChunkData)]
pub struct JobLogChunkData(Vec<u8>);

impl JobLogChunkData {
    pub fn try_new(bytes: Vec<u8>) -> Result<Self, InvalidValue> {
        if bytes.is_empty() || bytes.len() > JOB_LOG_CHUNK_BYTES_MAX {
            return Err(InvalidValue("log chunk must be 1..=65536 bytes"));
        }
        Ok(Self(bytes))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    #[must_use]
    pub fn into_vec(self) -> Vec<u8> {
        self.0
    }
}

impl TryFrom<Vec<u8>> for JobLogChunkData {
    type Error = InvalidValue;

    fn try_from(bytes: Vec<u8>) -> Result<Self, Self::Error> {
        Self::try_new(bytes)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::JobLogChunkData, diesel::pg::Pg>
    for JobLogChunkData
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

impl diesel::deserialize::FromSql<crate::schema::sql_types::JobLogChunkData, diesel::pg::Pg>
    for JobLogChunkData
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let bytes: Vec<u8> = diesel::deserialize::FromSql::<
            diesel::sql_types::Binary,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        Self::try_new(bytes).map_err(|error| format!("a job_log_chunk_data that {error}").into())
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::PositiveSmallint)]
pub struct MaxConcurrency(i16);

impl MaxConcurrency {
    pub const fn try_new(value: i16) -> Result<Self, InvalidValue> {
        if value < 1 || value > WORKER_MAX_CONCURRENCY_MAX {
            return Err(InvalidValue("max_concurrency must be in 1..=256"));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::PositiveSmallint, diesel::pg::Pg>
    for MaxConcurrency
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::PositiveSmallint, diesel::pg::Pg>
    for MaxConcurrency
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let value: i16 =
            diesel::deserialize::FromSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_new(value).map_err(|error| format!("a max_concurrency that {error}").into())
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::PositiveSmallint)]
pub struct MaxAttempts(i16);

impl MaxAttempts {
    pub const DEFAULT: Self = Self(3);

    pub const fn try_new(value: i16) -> Result<Self, InvalidValue> {
        if value < 1 || value > JOB_MAX_ATTEMPTS_MAX {
            return Err(InvalidValue("max_attempts must be in 1..=100"));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::PositiveSmallint, diesel::pg::Pg>
    for MaxAttempts
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::PositiveSmallint, diesel::pg::Pg>
    for MaxAttempts
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let value: i16 =
            diesel::deserialize::FromSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_new(value).map_err(|error| format!("a max_attempts that {error}").into())
    }
}

const JOB_SPEC_JSON_NODES_MAX: usize = 65_536;

fn json_contains_nul(root: &serde_json::Value) -> Result<bool, InvalidValue> {
    let mut stack = vec![root];
    let mut visited = 0_usize;
    while let Some(node) = stack.pop() {
        visited += 1;
        if visited > JOB_SPEC_JSON_NODES_MAX {
            return Err(InvalidValue("spec_json exceeds maximum node count"));
        }
        match node {
            serde_json::Value::String(text) => {
                if text.contains('\0') {
                    return Ok(true);
                }
            },
            serde_json::Value::Array(items) => {
                for item in items {
                    stack.push(item);
                }
            },
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    if key.contains('\0') {
                        return Ok(true);
                    }
                    stack.push(value);
                }
            },
            serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            },
        }
    }
    Ok(false)
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Jsonb)]
pub struct JobSpecJson(serde_json::Value);

impl JobSpecJson {
    pub fn try_new(value: serde_json::Value) -> Result<Self, InvalidValue> {
        if !value.is_object() {
            return Err(InvalidValue("spec_json must be a JSON object"));
        }
        if json_contains_nul(&value)? {
            return Err(InvalidValue("spec_json must not contain NUL characters"));
        }
        Ok(Self(value))
    }

    pub fn parse_str(raw: &str) -> Result<Self, InvalidValue> {
        if raw.len() > JOB_SPEC_JSON_BYTES_MAX {
            return Err(InvalidValue("spec_json must be at most 65536 bytes"));
        }
        let value: serde_json::Value =
            serde_json::from_str(raw).map_err(|_| InvalidValue("spec_json must be valid JSON"))?;
        Self::try_new(value)
    }

    #[must_use]
    pub fn as_value(&self) -> &serde_json::Value {
        &self.0
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::Jsonb, diesel::pg::Pg> for JobSpecJson {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Jsonb, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::Jsonb, diesel::pg::Pg> for JobSpecJson {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let value: serde_json::Value = diesel::deserialize::FromSql::<
            diesel::sql_types::Jsonb,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        Self::try_new(value).map_err(|error| format!("a spec_json that {error}").into())
    }
}

#[derive(Clone, PartialEq, Eq, diesel::expression::AsExpression)]
#[diesel(sql_type = crate::schema::sql_types::Sha256)]
pub struct CiTokenDigest([u8; CI_TOKEN_DIGEST_BYTES]);

impl std::fmt::Debug for CiTokenDigest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CiTokenDigest(..)")
    }
}

impl CiTokenDigest {
    #[must_use]
    pub fn from_token_bytes(token: &[u8]) -> Self {
        Self(sha2::Sha256::digest(token).into())
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::Sha256, diesel::pg::Pg> for CiTokenDigest {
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

#[cfg(test)]
mod tests {
    #[test]
    fn branch_pattern_matches_exact_and_wildcards_only_on_deploy_refs() {
        let main = crate::types::ci::BranchPattern::parse("refs/heads/main").unwrap();
        let release = crate::types::ci::BranchPattern::parse("refs/tags/v*").unwrap();
        let main_ref = crate::types::ci::DeployRef::from_git_ref(
            &"refs/heads/main".parse::<crate::types::GitRefName>().unwrap(),
        )
        .unwrap();
        let tag_ref = crate::types::ci::DeployRef::from_git_ref(
            &"refs/tags/v1.2.3".parse::<crate::types::GitRefName>().unwrap(),
        )
        .unwrap();
        let pr_ref: crate::types::GitRefName = "refs/pull/42/head".parse().unwrap();

        assert!(main.matches_deploy_ref(&main_ref));
        assert!(!main.matches_deploy_ref(&tag_ref));
        assert!(release.matches_deploy_ref(&tag_ref));
        assert!(!release.matches_deploy_ref(&main_ref));
        assert!(crate::types::ci::DeployRef::from_git_ref(&pr_ref).is_none());
        assert!(
            crate::types::ci::DeployRef::for_trigger_and_ref(
                crate::types::RunTriggerEvent::PullRequest,
                &"refs/heads/main".parse::<crate::types::GitRefName>().unwrap(),
            )
            .is_none()
        );
        assert!(crate::types::ci::BranchPattern::parse("refs/pull/42/head").is_err());
        assert!("refs//main".parse::<crate::types::GitRefName>().is_err());
        assert!("refs/heads//main".parse::<crate::types::GitRefName>().is_err());
        assert!("refs/heads/a//b".parse::<crate::types::GitRefName>().is_err());
        assert!(crate::types::ci::BranchPattern::parse("refs/heads//main").is_err());
        assert!(crate::types::ci::BranchPattern::parse("refs/heads/a//b").is_err());
        assert!(crate::types::ci::BranchPattern::parse("refs/tags//v1").is_err());
    }

    #[test]
    fn trust_policy_and_worker_capabilities_reject_illegal_combinations() {
        assert!(crate::types::ci::NixCapability::from_flags(false, true).is_err());
        assert!(crate::types::ci::NixCapability::from_flags(true, true).is_ok());
        assert!(
            crate::types::ci::WorkerTarget::from_parts(
                crate::types::WorkerOs::Darwin,
                crate::types::WorkerArch::I686,
            )
            .is_err()
        );
        assert!(crate::types::ci::TrustPolicy::from_stored(true, Vec::new(), false).is_err());
        assert!(crate::types::ci::TrustPolicy::from_stored(false, Vec::new(), true).is_err());
        assert!(
            crate::types::ci::TrustPolicy::from_stored(
                false,
                vec![Some("lorenzolfm".to_owned())],
                false,
            )
            .is_err()
        );
    }

    #[test]
    fn job_spec_json_rejects_nul_in_keys_and_values() {
        assert!(crate::types::ci::JobSpecJson::parse_str(r#"{"cmd":"echo ok"}"#).is_ok());
        assert!(crate::types::ci::JobSpecJson::parse_str(r#"{"cmd":"hi\u0000"}"#).is_err());
        assert!(crate::types::ci::JobSpecJson::parse_str(r#"{"bad\u0000key":1}"#).is_err());
        assert!(
            crate::types::ci::JobSpecJson::parse_str(r#"{"nested":[{"x":"a\u0000b"}]}"#).is_err()
        );
        assert!(crate::types::ci::JobSpecJson::parse_str("[]").is_err());
    }
}
