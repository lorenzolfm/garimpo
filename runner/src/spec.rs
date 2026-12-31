pub const DEFAULT_DATA_MOUNT_PATH: &str = "/data";
pub const LOG_READ_MAX_BYTES: usize = 4 * 1024 * 1024;
const START_BLOCK_TEXT_BYTES_MAX: usize = 1_024;
pub const DEFAULT_MAX_CONCURRENT_JOBS: std::num::NonZeroU32 = nonzero_u32(2);
pub const DEFAULT_MAX_CPU_MILLICORES: std::num::NonZeroU32 = nonzero_u32(6_000);
pub const DEFAULT_MAX_MEMORY_MIB: std::num::NonZeroU32 = nonzero_u32(8_192);
pub const DEFAULT_MAX_DEADLINE_SECONDS: std::num::NonZeroU32 = nonzero_u32(86_400);

pub const COMMAND_PARTS_MAX: usize = 256;
pub const COMMAND_PART_BYTES_MAX: usize = 16 * 1024;
pub const ARGS_MAX: usize = 1_024;
pub const ARG_BYTES_MAX: usize = 16 * 1024;
pub const ENV_VARS_MAX: usize = 256;
pub const METADATA_VALUE_BYTES_MAX: usize = 256;
pub const IMAGE_BYTES_MAX: usize = 512;
pub const DATA_MOUNT_PATH_BYTES_MAX: usize = 256;
pub const SEED_CORPUS_DIR_BYTES_MAX: usize = 512;
pub const ENV_KEY_BYTES_MAX: usize = 128;
pub const ENV_VALUE_BYTES_MAX: usize = 16 * 1024;

const DNS_LABEL_MAX_LEN: usize = 63;
const DNS_SUBDOMAIN_MAX_LEN: usize = 253;
const JOB_HANDLE_PREFIX: &str = "garimpo-";
const UUID_SIMPLE_HEX_LEN: usize = 32;

const ENV_KEY_RUN_ID: &str = "GARIMPO_RUN_ID";
const ENV_KEY_PROJECT: &str = "GARIMPO_PROJECT";
const ENV_KEY_TARGET: &str = "GARIMPO_TARGET";
const ENV_KEY_KIND: &str = "GARIMPO_KIND";
const ENV_KEY_COMMIT_REF: &str = "GARIMPO_COMMIT_REF";
const ENV_KEY_COMMIT_SHA: &str = "GARIMPO_COMMIT_SHA";
const ENV_KEY_TIME_BUDGET_SECONDS: &str = "GARIMPO_TIME_BUDGET_SECONDS";
const ENV_KEY_SEED_CORPUS_DIR: &str = "GARIMPO_SEED_CORPUS_DIR";
const ENV_KEY_DICT_PATH: &str = "GARIMPO_DICT_PATH";
const ENV_KEY_DATA_DIR: &str = "GARIMPO_DATA_DIR";
const ENV_KEY_TMPDIR: &str = "TMPDIR";
const ENV_KEY_HOME: &str = "HOME";

pub(crate) const ENV_KEY_WORKER_UID: &str = "GARIMPO_WORKER_UID";

const RESERVED_ENV_KEYS: [&str; 13] = [
    ENV_KEY_WORKER_UID,
    ENV_KEY_RUN_ID,
    ENV_KEY_PROJECT,
    ENV_KEY_TARGET,
    ENV_KEY_KIND,
    ENV_KEY_COMMIT_REF,
    ENV_KEY_COMMIT_SHA,
    ENV_KEY_TIME_BUDGET_SECONDS,
    ENV_KEY_SEED_CORPUS_DIR,
    ENV_KEY_DICT_PATH,
    ENV_KEY_DATA_DIR,
    ENV_KEY_TMPDIR,
    ENV_KEY_HOME,
];

const RUNTIME_ENV_KEY_COUNT: usize = 9;

const fn str_eq_const(left: &str, right: &str) -> bool {
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    if left_bytes.len() != right_bytes.len() {
        return false;
    }
    let mut index = 0;
    while index < left_bytes.len() {
        if left_bytes[index] != right_bytes[index] {
            return false;
        }
        index += 1;
    }
    true
}

pub(crate) const fn all_non_empty_and_distinct(keys: &[&str]) -> bool {
    let mut outer = 0;
    while outer < keys.len() {
        if keys[outer].is_empty() {
            return false;
        }
        let mut inner = outer + 1;
        while inner < keys.len() {
            if str_eq_const(keys[outer], keys[inner]) {
                return false;
            }
            inner += 1;
        }
        outer += 1;
    }
    true
}

const FORBIDDEN_MOUNT_PREFIXES: [&str; 12] = [
    "/bin", "/sbin", "/usr", "/etc", "/lib", "/lib64", "/proc", "/sys", "/dev", "/nix", "/run",
    "/var/run",
];

const _: () = assert!(LOG_READ_MAX_BYTES > 0);
const _: () = assert!(usize::BITS <= u64::BITS);
const _: () = assert!(DNS_LABEL_MAX_LEN == 63);
const _: () = assert!(DNS_SUBDOMAIN_MAX_LEN == 253);
const _: () = assert!(JOB_HANDLE_PREFIX.len() + UUID_SIMPLE_HEX_LEN <= DNS_LABEL_MAX_LEN);
const _: () = assert!(COMMAND_PARTS_MAX > 0);
const _: () = assert!(SEED_CORPUS_DIR_BYTES_MAX >= DATA_MOUNT_PATH_BYTES_MAX);
const _: () = assert!(ARGS_MAX > 0);
const _: () = assert!(ENV_VARS_MAX > 0);
const _: () = assert!(all_non_empty_and_distinct(&RESERVED_ENV_KEYS));
const _: () = assert!(RUNTIME_ENV_KEY_COUNT <= RESERVED_ENV_KEYS.len());

pub(crate) const fn nonzero_u32(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    Fuzz,
    Mutation,
}

pub(crate) const fn mutation_tmp_limit() -> std::num::NonZeroU32 {
    nonzero_u32(2048)
}

impl RunKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fuzz => "fuzz",
            Self::Mutation => "mutation",
        }
    }
}

impl std::fmt::Display for RunKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ResourceBudget {
    pub max_concurrent_jobs: std::num::NonZeroU32,
    pub max_cpu_millicores: std::num::NonZeroU32,
    pub max_memory_mib: std::num::NonZeroU32,
    pub max_deadline_seconds: std::num::NonZeroU32,
}

impl Default for ResourceBudget {
    fn default() -> Self {
        Self {
            max_concurrent_jobs: DEFAULT_MAX_CONCURRENT_JOBS,
            max_cpu_millicores: DEFAULT_MAX_CPU_MILLICORES,
            max_memory_mib: DEFAULT_MAX_MEMORY_MIB,
            max_deadline_seconds: DEFAULT_MAX_DEADLINE_SECONDS,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct RunSpec {
    pub run_id: uuid::Uuid,
    pub project_slug: String,
    pub target_name: String,
    pub kind: RunKind,
    pub image: String,
    pub command: Vec<String>,
    pub args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
    pub commit_ref: String,
    pub cpu_millicores: std::num::NonZeroU32,
    pub memory_mib: std::num::NonZeroU32,
    pub deadline_seconds: std::num::NonZeroU32,
    pub data_mount_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_corpus_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<String>,
}

impl RunSpec {
    pub fn validate_common(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        validate_path_segment_metadata("project_slug", &self.project_slug)?;
        validate_path_segment_metadata("target_name", &self.target_name)?;
        validate_metadata_field("commit_ref", &self.commit_ref, true)?;

        if self.cpu_millicores > budget.max_cpu_millicores {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "cpu_millicores",
                reason: format!(
                    "must be at most {} (got {})",
                    budget.max_cpu_millicores, self.cpu_millicores,
                ),
            });
        }
        if self.memory_mib > budget.max_memory_mib {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "memory_mib",
                reason: format!(
                    "must be at most {} (got {})",
                    budget.max_memory_mib, self.memory_mib,
                ),
            });
        }
        if self.deadline_seconds > budget.max_deadline_seconds {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "deadline_seconds",
                reason: format!(
                    "must be at most {} (got {})",
                    budget.max_deadline_seconds, self.deadline_seconds,
                ),
            });
        }

        validate_data_mount_path(&self.data_mount_path)?;
        if let Some(seed_dir) = self.seed_corpus_dir.as_deref() {
            validate_container_path("seed_corpus_dir", seed_dir)?;
        }
        if let Some(dictionary) = self.dictionary.as_deref() {
            if self.kind != RunKind::Fuzz {
                return Err(crate::error::RunnerError::InvalidSpec {
                    field: "dictionary",
                    reason: "only supported for fuzz jobs".to_owned(),
                });
            }
            validate_container_path("dictionary", dictionary)?;
        }
        validate_command_and_args(&self.command, &self.args)?;
        validate_env_map(&self.env)?;

        assert!(self.cpu_millicores <= budget.max_cpu_millicores);
        assert!(self.memory_mib <= budget.max_memory_mib);
        assert!(self.deadline_seconds <= budget.max_deadline_seconds);
        Ok(())
    }

    pub fn validate_for_k8s(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        self.validate_common(budget)?;
        if self.image.len() > IMAGE_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "image",
                reason: format!("must be at most {IMAGE_BYTES_MAX} bytes"),
            });
        }
        if self.image.trim().is_empty()
            || self.image.starts_with('-')
            || self.image.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "image",
                reason: "must be a non-empty container image reference not starting with '-' and \
                         without whitespace or control characters"
                    .to_owned(),
            });
        }
        Ok(())
    }

    pub fn validate_for_local(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        self.validate_common(budget)?;
        let Some(program) = self.command.first() else {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "command",
                reason: "local runner requires a non-empty command".to_owned(),
            });
        };
        if program.trim().is_empty() {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "command",
                reason: "program name must not be empty".to_owned(),
            });
        }
        Ok(())
    }
}

fn validate_path_segment_metadata(
    field: &'static str,
    value: &str,
) -> Result<(), crate::error::RunnerError> {
    validate_metadata_field(field, value, false)?;
    if value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.chars().any(char::is_whitespace)
    {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must be a single path segment without '/', '\\', '..', or whitespace"
                .to_owned(),
        });
    }
    Ok(())
}

fn validate_metadata_field(
    field: &'static str,
    value: &str,
    allow_empty: bool,
) -> Result<(), crate::error::RunnerError> {
    if !allow_empty && value.trim().is_empty() {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not be empty".to_owned(),
        });
    }
    if value.len() > METADATA_VALUE_BYTES_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: format!("must be at most {METADATA_VALUE_BYTES_MAX} bytes"),
        });
    }
    if value.chars().any(char::is_control) {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not contain control characters".to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn validate_data_mount_path(path: &str) -> Result<(), crate::error::RunnerError> {
    if !path.starts_with('/') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must be an absolute path starting with '/'".to_owned(),
        });
    }
    if path.len() > DATA_MOUNT_PATH_BYTES_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: format!("must be at most {DATA_MOUNT_PATH_BYTES_MAX} bytes"),
        });
    }
    if path
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, ':' | ',' | '\\'))
    {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must not contain control characters, whitespace, ':', ',', or '\\'".to_owned(),
        });
    }
    if path == "/" {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must not mount over root '/'".to_owned(),
        });
    }
    if path == "/tmp" || path.starts_with("/tmp/") {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must not collide with '/tmp' emptyDir mount".to_owned(),
        });
    }
    for prefix in FORBIDDEN_MOUNT_PREFIXES {
        if path == prefix || path.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/')) {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "data_mount_path",
                reason: format!("must not mount over system path '{prefix}'"),
            });
        }
    }
    let remainder = path.strip_prefix('/').unwrap_or("");
    for segment in remainder.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "data_mount_path",
                reason: "must be a normalized absolute path without '.', '..', or empty segments"
                    .to_owned(),
            });
        }
    }
    assert!(path.starts_with('/'));
    assert_ne!(path, "/");
    assert_ne!(path, "/tmp");
    assert!(!path.starts_with("/tmp/"));
    Ok(())
}

fn validate_container_path(
    field: &'static str,
    path: &str,
) -> Result<(), crate::error::RunnerError> {
    if !path.starts_with('/') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must be an absolute path starting with '/'".to_owned(),
        });
    }
    if path.len() > SEED_CORPUS_DIR_BYTES_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: format!("must be at most {SEED_CORPUS_DIR_BYTES_MAX} bytes"),
        });
    }
    if path.chars().any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not contain control characters, whitespace, or '\\'".to_owned(),
        });
    }
    let remainder = path.strip_prefix('/').unwrap_or("");
    if remainder.is_empty() {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not be root '/'".to_owned(),
        });
    }
    for segment in remainder.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(crate::error::RunnerError::InvalidSpec {
                field,
                reason: "must be a normalized absolute path without '.', '..', or empty segments"
                    .to_owned(),
            });
        }
    }
    Ok(())
}

fn validate_command_and_args(
    command: &[String],
    args: &[String],
) -> Result<(), crate::error::RunnerError> {
    if command.len() > COMMAND_PARTS_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "command",
            reason: format!("must have at most {COMMAND_PARTS_MAX} elements"),
        });
    }
    for part in command {
        if part.len() > COMMAND_PART_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "command",
                reason: format!("each command part must be at most {COMMAND_PART_BYTES_MAX} bytes"),
            });
        }
        if part.contains('\0') {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "command",
                reason: "must not contain NUL bytes".to_owned(),
            });
        }
    }
    if args.len() > ARGS_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "args",
            reason: format!("must have at most {ARGS_MAX} elements"),
        });
    }
    for arg in args {
        if arg.len() > ARG_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "args",
                reason: format!("each arg must be at most {ARG_BYTES_MAX} bytes"),
            });
        }
        if arg.contains('\0') {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "args",
                reason: "must not contain NUL bytes".to_owned(),
            });
        }
    }
    Ok(())
}

fn validate_env_map(
    env: &std::collections::BTreeMap<String, String>,
) -> Result<(), crate::error::RunnerError> {
    if env.len() > ENV_VARS_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "env",
            reason: format!("must have at most {ENV_VARS_MAX} entries"),
        });
    }
    for (key, value) in env {
        if key.is_empty()
            || key.len() > ENV_KEY_BYTES_MAX
            || key.contains('=')
            || key.chars().any(char::is_control)
        {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "env",
                reason: format!("invalid environment key '{key}'"),
            });
        }
        if is_reserved_env_key(key) {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "env",
                reason: format!("environment key '{key}' is reserved by the runner"),
            });
        }
        if value.len() > ENV_VALUE_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "env",
                reason: format!(
                    "environment value for '{key}' exceeds {ENV_VALUE_BYTES_MAX} bytes"
                ),
            });
        }
        if value.contains('\0') {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "env",
                reason: format!("environment value for '{key}' contains NUL byte"),
            });
        }
    }
    Ok(())
}

#[must_use]
pub(crate) fn is_reserved_env_key(key: &str) -> bool {
    RESERVED_ENV_KEYS.contains(&key)
}

pub(crate) struct RuntimeEnvPaths<V> {
    pub(crate) home: V,
    pub(crate) tmp_dir: V,
    pub(crate) data_dir: V,
}

#[must_use]
pub(crate) fn build_runtime_env<V: From<String> + AsRef<std::ffi::OsStr>>(
    spec: &RunSpec,
    paths: RuntimeEnvPaths<V>,
) -> std::collections::BTreeMap<String, V> {
    assert!(spec.env.len() <= ENV_VARS_MAX);
    assert!(!paths.home.as_ref().is_empty());
    assert!(!paths.tmp_dir.as_ref().is_empty());
    assert!(!paths.data_dir.as_ref().is_empty());
    assert_ne!(
        paths.tmp_dir.as_ref(),
        paths.data_dir.as_ref(),
        "tmp_dir and data_dir must be distinct",
    );

    let mut env_map = std::collections::BTreeMap::new();
    for (key, value) in &spec.env {
        assert!(!is_reserved_env_key(key));
        let previous = env_map.insert(key.clone(), V::from(value.clone()));
        assert!(previous.is_none());
    }
    let runtime_entries: [(&'static str, V); RUNTIME_ENV_KEY_COUNT] = [
        (ENV_KEY_RUN_ID, V::from(spec.run_id.to_string())),
        (ENV_KEY_PROJECT, V::from(spec.project_slug.clone())),
        (ENV_KEY_TARGET, V::from(spec.target_name.clone())),
        (ENV_KEY_KIND, V::from(spec.kind.as_str().to_owned())),
        (ENV_KEY_COMMIT_REF, V::from(spec.commit_ref.clone())),
        (ENV_KEY_TIME_BUDGET_SECONDS, V::from(spec.deadline_seconds.get().to_string())),
        (ENV_KEY_DATA_DIR, paths.data_dir),
        (ENV_KEY_HOME, paths.home),
        (ENV_KEY_TMPDIR, paths.tmp_dir),
    ];
    for (key, value) in runtime_entries {
        assert!(is_reserved_env_key(key));
        let previous = env_map.insert(key.to_owned(), value);
        assert!(previous.is_none());
    }
    let mut expected_count = spec.env.len() + RUNTIME_ENV_KEY_COUNT;
    if let Some(seed_dir) = &spec.seed_corpus_dir {
        assert!(is_reserved_env_key(ENV_KEY_SEED_CORPUS_DIR));
        let previous =
            env_map.insert(ENV_KEY_SEED_CORPUS_DIR.to_owned(), V::from(seed_dir.clone()));
        assert!(previous.is_none());
        expected_count += 1;
    }
    if let Some(dictionary) = &spec.dictionary {
        assert!(is_reserved_env_key(ENV_KEY_DICT_PATH));
        let previous = env_map.insert(ENV_KEY_DICT_PATH.to_owned(), V::from(dictionary.clone()));
        assert!(previous.is_none());
        expected_count += 1;
    }
    assert_eq!(env_map.len(), expected_count);
    env_map
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(transparent)]
pub struct JobHandle(String);

impl JobHandle {
    #[must_use]
    pub fn for_run(run_id: uuid::Uuid) -> Self {
        let raw = format!("{JOB_HANDLE_PREFIX}{}", run_id.simple());
        assert_eq!(raw.len(), JOB_HANDLE_PREFIX.len() + UUID_SIMPLE_HEX_LEN);
        assert!(validate_dns_label(&raw).is_ok());
        Self(raw)
    }

    pub fn parse(raw: &str) -> Result<Self, crate::error::RunnerError> {
        validate_dns_label(raw).map_err(|reason| crate::error::RunnerError::InvalidHandle {
            raw: raw.to_owned(),
            reason,
        })?;
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Display for JobHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for JobHandle {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

pub(crate) fn validate_dns_label(raw: &str) -> Result<(), &'static str> {
    if raw.len() > DNS_LABEL_MAX_LEN {
        return Err("must be at most 63 characters");
    }
    validate_dns_label_syntax(raw)
}

fn validate_dns_label_syntax(raw: &str) -> Result<(), &'static str> {
    let bytes = raw.as_bytes();
    let Some(&first) = bytes.first() else {
        return Err("must not be empty");
    };
    let Some(&last) = bytes.last() else {
        return Err("must not be empty");
    };
    if !is_lower_alnum(first) || !is_lower_alnum(last) {
        return Err("must start and end with a lowercase ASCII letter or digit");
    }
    if !bytes.iter().all(|&byte| is_lower_alnum(byte) || byte == b'-') {
        return Err("must contain only lowercase ASCII letters, digits, or '-'");
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(try_from = "String")]
pub struct PriorityClassName(String);

impl TryFrom<String> for PriorityClassName {
    type Error = &'static str;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        validate_subdomain(&raw, validate_dns_label_syntax)?;
        Ok(Self(raw))
    }
}

pub(crate) fn validate_dns_subdomain(raw: &str) -> Result<(), &'static str> {
    validate_subdomain(raw, validate_dns_label)
}

fn validate_subdomain(
    raw: &str,
    validate_label: fn(&str) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    if raw.is_empty() {
        return Err("must not be empty");
    }
    if raw.len() > DNS_SUBDOMAIN_MAX_LEN {
        return Err("must be at most 253 characters");
    }
    for label in raw.split('.') {
        validate_label(label)?;
    }
    Ok(())
}

const fn is_lower_alnum(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct StartBlock {
    reason: String,
    message: Option<String>,
}

impl StartBlock {
    #[must_use]
    pub fn new(reason: &str, message: Option<&str>) -> Self {
        Self {
            reason: single_line(reason),
            message: message.map(single_line).filter(|text| !text.is_empty()),
        }
    }

    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl std::fmt::Display for StartBlock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.message {
            Some(message) => write!(formatter, "{}: {message}", self.reason),
            None => formatter.write_str(&self.reason),
        }
    }
}

fn single_line(raw: &str) -> String {
    let bounded = &raw[..raw.floor_char_boundary(START_BLOCK_TEXT_BYTES_MAX)];
    bounded
        .split(|ch: char| ch.is_whitespace() || ch.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum JobState {
    Pending,
    Blocked(StartBlock),
    Running,
    Succeeded,
    Failed { exit_code: Option<i32>, reason: String },
    TimedOut,
    Cancelled,
}

impl JobState {
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed { .. } | Self::TimedOut | Self::Cancelled)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LogChunk {
    pub bytes: Vec<u8>,
    pub next_offset: u64,
    pub complete: bool,
}

#[cfg(feature = "testing")]
impl LogChunk {
    #[must_use]
    pub fn text_lossy(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.bytes)
    }
}

#[must_use]
pub(crate) fn slice_log_buffer(
    buffer: &[u8],
    offset: u64,
    max_bytes: usize,
    is_terminal: bool,
) -> LogChunk {
    let Ok(total_len) = u64::try_from(buffer.len()) else {
        unreachable!();
    };
    let capped = max_bytes.min(LOG_READ_MAX_BYTES);

    if offset >= total_len {
        return LogChunk { bytes: Vec::new(), next_offset: offset, complete: is_terminal };
    }
    if capped == 0 {
        return LogChunk { bytes: Vec::new(), next_offset: offset, complete: false };
    }

    let Ok(start) = usize::try_from(offset) else {
        unreachable!();
    };
    let end = start.saturating_add(capped).min(buffer.len());
    assert!(start < end);
    assert!(end <= buffer.len());
    let bytes = buffer[start..end].to_vec();
    let Ok(next_offset) = u64::try_from(end) else {
        unreachable!();
    };
    let Ok(bytes_len) = u64::try_from(bytes.len()) else {
        unreachable!();
    };
    assert!(next_offset > offset);
    assert_eq!(next_offset - offset, bytes_len);
    assert!(bytes.len() <= capped);
    let complete = is_terminal && next_offset >= total_len;
    LogChunk { bytes, next_offset, complete }
}

#[async_trait::async_trait]
pub trait Runner: Send + Sync {
    async fn submit(&self, spec: &RunSpec) -> Result<JobHandle, crate::error::RunnerError>;

    fn can_repeat_submit(&self) -> bool {
        false
    }

    async fn poll(&self, handle: &JobHandle) -> Result<JobState, crate::error::RunnerError>;

    async fn cancel(&self, handle: &JobHandle) -> Result<(), crate::error::RunnerError>;

    async fn read_logs(
        &self,
        handle: &JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<LogChunk, crate::error::RunnerError>;
}

#[cfg(test)]
mod tests {
    #[test]
    fn job_handle_for_run_is_valid_rfc1123_dns_label() {
        let id = uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab);
        let handle = crate::spec::JobHandle::for_run(id);
        assert_eq!(handle.as_str(), "garimpo-0193a1b2c3d4700080000123456789ab");
        assert!(handle.as_str().len() <= 63);
        let parsed = crate::spec::JobHandle::parse(handle.as_str()).unwrap();
        assert_eq!(parsed, handle);
    }

    #[test]
    fn job_handle_rejects_invalid_dns_labels() {
        for bad in ["", "UpperCase", "-leading", "trailing-", "has_underscore", "has.dot"] {
            assert!(crate::spec::JobHandle::parse(bad).is_err(), "{bad}");
        }
        let too_long = "a".repeat(64);
        assert!(crate::spec::JobHandle::parse(&too_long).is_err());
        let max_len = "a".repeat(63);
        assert!(crate::spec::JobHandle::parse(&max_len).is_ok());
    }

    #[test]
    fn dns_subdomain_validation_accepts_nodes_and_pods_and_rejects_traversal() {
        for good in ["ci-server", "garimpo-abc123-xyz99", "node.cluster.local"] {
            assert!(crate::spec::validate_dns_subdomain(good).is_ok(), "{good}");
        }
        for bad in ["", "../secrets", "pod/log", "pod?x=1", "a..b", ".leading", "trailing.", "A.b"]
        {
            assert!(crate::spec::validate_dns_subdomain(bad).is_err(), "{bad}");
        }
        assert!(crate::spec::validate_dns_subdomain(&"a".repeat(63)).is_ok());
        assert!(crate::spec::validate_dns_subdomain(&"a".repeat(64)).is_err());
        let max_subdomain =
            format!("{}.{}.{}.{}", "a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(61));
        assert_eq!(max_subdomain.len(), 253);
        assert!(crate::spec::validate_dns_subdomain(&max_subdomain).is_ok());
        let too_long =
            format!("{}.{}.{}.{}", "a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(62));
        assert_eq!(too_long.len(), 254);
        assert!(crate::spec::validate_dns_subdomain(&too_long).is_err());
    }

    #[test]
    fn data_mount_path_rejects_root_tmp_and_unnormalized_paths() {
        for good in ["/data", "/var/lib/garimpo", "/mnt/corpus-1"] {
            assert!(crate::spec::validate_data_mount_path(good).is_ok(), "{good}");
        }
        let max_path = format!("/{}", "a".repeat(255));
        assert_eq!(max_path.len(), 256);
        assert!(crate::spec::validate_data_mount_path(&max_path).is_ok());
        let too_long_path = format!("/{}", "a".repeat(256));
        assert_eq!(too_long_path.len(), 257);
        assert!(crate::spec::validate_data_mount_path(&too_long_path).is_err());
        for bad in [
            "",
            "relative",
            "/",
            "/tmp",
            "/tmp/sub",
            "/data/",
            "//data",
            "/data/.",
            "/data/../etc",
            "/data\0evil",
            "/data with space",
        ] {
            assert!(crate::spec::validate_data_mount_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn display_formats_run_kind_and_job_handle() {
        assert_eq!(format!("{}", crate::spec::RunKind::Fuzz), "fuzz");
        assert_eq!(format!("{}", crate::spec::RunKind::Mutation), "mutation");
        let handle = crate::spec::JobHandle::for_run(uuid::Uuid::from_u128(1));
        assert_eq!(format!("{handle}"), handle.as_str());
    }

    #[test]
    fn run_spec_validation_enforces_exact_resource_metadata_command_and_env_bounds() {
        let budget = crate::spec::ResourceBudget::default();
        let base = crate::spec::RunSpec {
            run_id: uuid::Uuid::from_u128(1),
            project_slug: "elo".to_owned(),
            target_name: "cbor".to_owned(),
            kind: crate::spec::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/elo:main".to_owned(),
            command: vec!["/bin/true".to_owned()],
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            commit_ref: String::new(),
            cpu_millicores: budget.max_cpu_millicores,
            memory_mib: budget.max_memory_mib,
            deadline_seconds: budget.max_deadline_seconds,
            data_mount_path: "/data".to_owned(),
            seed_corpus_dir: None,
            dictionary: None,
        };
        assert!(base.validate_for_k8s(&budget).is_ok());
        assert!(base.validate_for_local(&budget).is_ok());

        let mut over_cpu = base.clone();
        over_cpu.cpu_millicores =
            std::num::NonZeroU32::new(budget.max_cpu_millicores.get() + 1).unwrap();
        assert!(over_cpu.validate_common(&budget).is_err());

        let mut over_mem = base.clone();
        over_mem.memory_mib = std::num::NonZeroU32::new(budget.max_memory_mib.get() + 1).unwrap();
        assert!(over_mem.validate_common(&budget).is_err());

        let mut over_deadline = base.clone();
        over_deadline.deadline_seconds =
            std::num::NonZeroU32::new(budget.max_deadline_seconds.get() + 1).unwrap();
        assert!(over_deadline.validate_common(&budget).is_err());

        let mut max_image = base.clone();
        max_image.image = "a".repeat(512);
        assert!(max_image.validate_for_k8s(&budget).is_ok());
        max_image.image.push('a');
        assert!(max_image.validate_for_k8s(&budget).is_err());

        let mut empty_slug = base.clone();
        empty_slug.project_slug = "   ".to_owned();
        assert!(empty_slug.validate_common(&budget).is_err());

        let mut max_meta = base.clone();
        max_meta.project_slug = "a".repeat(256);
        assert!(max_meta.validate_common(&budget).is_ok());
        max_meta.project_slug.push('a');
        assert!(max_meta.validate_common(&budget).is_err());

        let mut ctrl_meta = base.clone();
        ctrl_meta.target_name = "bad\nname".to_owned();
        assert!(ctrl_meta.validate_common(&budget).is_err());

        let mut max_cmd = base.clone();
        max_cmd.command = vec!["arg".to_owned(); 256];
        assert!(max_cmd.validate_common(&budget).is_ok());
        max_cmd.command.push("extra".to_owned());
        assert!(max_cmd.validate_common(&budget).is_err());

        let mut nul_cmd = base.clone();
        nul_cmd.command = vec!["bad\0cmd".to_owned()];
        assert!(nul_cmd.validate_common(&budget).is_err());

        let mut max_args = base.clone();
        max_args.args = vec!["a".to_owned(); 1_024];
        assert!(max_args.validate_common(&budget).is_ok());
        max_args.args.push("extra".to_owned());
        assert!(max_args.validate_common(&budget).is_err());

        let mut nul_args = base.clone();
        nul_args.args = vec!["bad\0arg".to_owned()];
        assert!(nul_args.validate_common(&budget).is_err());

        let mut max_env_count = base.clone();
        for index in 0..256 {
            max_env_count.env.insert(format!("KEY_{index}"), "v".to_owned());
        }
        assert!(max_env_count.validate_common(&budget).is_ok());
        max_env_count.env.insert("KEY_256".to_owned(), "v".to_owned());
        assert!(max_env_count.validate_common(&budget).is_err());

        let mut max_env_key = base.clone();
        max_env_key.env.insert("K".repeat(128), "v".to_owned());
        assert!(max_env_key.validate_common(&budget).is_ok());
        let mut over_env_key = base.clone();
        over_env_key.env.insert("K".repeat(129), "v".to_owned());
        assert!(over_env_key.validate_common(&budget).is_err());

        for bad_key in ["", "A=B", "A\nB"] {
            let mut bad_env = base.clone();
            bad_env.env.insert(bad_key.to_owned(), "v".to_owned());
            assert!(bad_env.validate_common(&budget).is_err(), "{bad_key:?}");
        }

        let mut max_env_val = base.clone();
        max_env_val.env.insert("BIG".to_owned(), "v".repeat(16 * 1024));
        assert!(max_env_val.validate_common(&budget).is_ok());
        let mut over_env_val = base.clone();
        over_env_val.env.insert("BIG".to_owned(), "v".repeat(16 * 1024 + 1));
        assert!(over_env_val.validate_common(&budget).is_err());

        let mut nul_env_val = base.clone();
        nul_env_val.env.insert("NUL".to_owned(), "bad\0val".to_owned());
        assert!(nul_env_val.validate_common(&budget).is_err());

        let mut valid_dict = base.clone();
        valid_dict.dictionary = Some("/dict/cbor.dict".to_owned());
        assert!(valid_dict.validate_common(&budget).is_ok());
        valid_dict.kind = super::RunKind::Mutation;
        assert!(valid_dict.validate_common(&budget).is_err());

        for bad_dict in ["dict/cbor.dict", "/", "/dict/../cbor.dict", "/dict/cbor .dict"] {
            let mut invalid_dict = base.clone();
            invalid_dict.dictionary = Some(bad_dict.to_owned());
            assert!(invalid_dict.validate_common(&budget).is_err(), "{bad_dict:?}");
        }

        let mut reserved_dict_env = base;
        reserved_dict_env.env.insert("GARIMPO_DICT_PATH".to_owned(), "/dict/cbor.dict".to_owned());
        assert!(reserved_dict_env.validate_common(&budget).is_err());
    }

    #[test]
    fn resource_budget_deserialization_rejects_zero_values() {
        let json = r#"{
            "max_concurrent_jobs": 0,
            "max_cpu_millicores": 6000,
            "max_memory_mib": 8192,
            "max_deadline_seconds": 86400
        }"#;
        assert!(serde_json::from_str::<crate::spec::ResourceBudget>(json).is_err());
    }

    #[test]
    fn job_state_terminal_classification_is_exact() {
        assert!(!crate::spec::JobState::Pending.is_terminal());
        assert!(!crate::spec::JobState::Running.is_terminal());
        let block = crate::spec::StartBlock::new("ImagePullBackOff", None);
        assert!(!crate::spec::JobState::Blocked(block).is_terminal());
        assert!(crate::spec::JobState::Succeeded.is_terminal());
        assert!(
            crate::spec::JobState::Failed { exit_code: Some(1), reason: "Error".to_owned() }
                .is_terminal()
        );
        assert!(crate::spec::JobState::TimedOut.is_terminal());
        assert!(crate::spec::JobState::Cancelled.is_terminal());
    }

    #[test]
    fn start_block_text_is_one_bounded_line() {
        let block = crate::spec::StartBlock::new("ErrImagePull", Some("denied:\r\n\x1b 401\n"));
        assert_eq!(block.to_string(), "ErrImagePull: denied: 401");
        assert_eq!(crate::spec::StartBlock::new("Unschedulable", Some(" \n")).message, None);

        let long = "é".repeat(crate::spec::START_BLOCK_TEXT_BYTES_MAX);
        let message = crate::spec::StartBlock::new("ErrImagePull", Some(&long)).message.unwrap();
        assert_eq!(message.len(), crate::spec::START_BLOCK_TEXT_BYTES_MAX);
    }

    fn helper_spec() -> crate::spec::RunSpec {
        let mut env = std::collections::BTreeMap::new();
        env.insert("RUST_BACKTRACE".to_owned(), "1".to_owned());
        crate::spec::RunSpec {
            run_id: uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab),
            project_slug: "elo".to_owned(),
            target_name: "cbor_reader".to_owned(),
            kind: crate::spec::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/elo:main".to_owned(),
            command: vec!["/bin/true".to_owned()],
            args: Vec::new(),
            env,
            commit_ref: "deadbeef".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(1_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(1_024).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(600).unwrap(),
            data_mount_path: "/data".to_owned(),
            seed_corpus_dir: None,
            dictionary: None,
        }
    }

    #[test]
    fn build_runtime_env_includes_dictionary_path_when_configured() {
        let mut spec = helper_spec();
        spec.dictionary = Some("/dict/cbor_reader.dict".to_owned());
        let env = crate::spec::build_runtime_env(
            &spec,
            crate::spec::RuntimeEnvPaths {
                home: "/tmp".to_owned(),
                tmp_dir: "/tmp".to_owned(),
                data_dir: spec.data_mount_path.clone(),
            },
        );
        assert_eq!(env.len(), 11);
        assert_eq!(
            env.get("GARIMPO_DICT_PATH").map(String::as_str),
            Some("/dict/cbor_reader.dict"),
        );
    }

    #[test]
    fn build_runtime_env_populates_user_and_runtime_variables() {
        let spec = helper_spec();
        let env = crate::spec::build_runtime_env(
            &spec,
            crate::spec::RuntimeEnvPaths {
                home: "/tmp".to_owned(),
                tmp_dir: "/tmp".to_owned(),
                data_dir: spec.data_mount_path.clone(),
            },
        );
        assert_eq!(env.len(), 10);
        assert_eq!(env.get("RUST_BACKTRACE").map(String::as_str), Some("1"));
        assert_eq!(
            env.get("GARIMPO_RUN_ID").map(String::as_str),
            Some("0193a1b2-c3d4-7000-8000-0123456789ab"),
        );
        assert_eq!(env.get("GARIMPO_PROJECT").map(String::as_str), Some("elo"));
        assert_eq!(env.get("GARIMPO_TARGET").map(String::as_str), Some("cbor_reader"));
        assert_eq!(env.get("GARIMPO_KIND").map(String::as_str), Some("fuzz"));
        assert_eq!(env.get("GARIMPO_COMMIT_REF").map(String::as_str), Some("deadbeef"));
        assert_eq!(env.get("GARIMPO_TIME_BUDGET_SECONDS").map(String::as_str), Some("600"));
        assert_eq!(env.get("GARIMPO_DATA_DIR").map(String::as_str), Some("/data"));
        assert_eq!(env.get("HOME").map(String::as_str), Some("/tmp"));
        assert_eq!(env.get("TMPDIR").map(String::as_str), Some("/tmp"));
    }

    #[test]
    fn build_runtime_env_supports_os_string_paths() {
        let spec = helper_spec();
        #[cfg(unix)]
        let (home, tmp_dir, data_dir) = (
            <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(
                b"/work/\xffhome".to_vec(),
            ),
            <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(
                b"/tmp/\xfejob".to_vec(),
            ),
            <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(
                b"/data/\xfdrun".to_vec(),
            ),
        );
        #[cfg(not(unix))]
        let (home, tmp_dir, data_dir) = (
            std::ffi::OsString::from("/work/home"),
            std::ffi::OsString::from("/tmp/job"),
            std::ffi::OsString::from("/data/run"),
        );

        let env = crate::spec::build_runtime_env(
            &spec,
            crate::spec::RuntimeEnvPaths {
                home: home.clone(),
                tmp_dir: tmp_dir.clone(),
                data_dir: data_dir.clone(),
            },
        );
        assert_eq!(env.get("HOME"), Some(&home));
        assert_eq!(env.get("TMPDIR"), Some(&tmp_dir));
        assert_eq!(env.get("GARIMPO_DATA_DIR"), Some(&data_dir));
        assert_eq!(env.get("RUST_BACKTRACE"), Some(&std::ffi::OsString::from("1")));
    }

    #[test]
    #[should_panic(expected = "is_reserved_env_key")]
    fn build_runtime_env_panics_on_reserved_key() {
        let mut spec = helper_spec();
        spec.env.insert("GARIMPO_RUN_ID".to_owned(), "override".to_owned());
        let _ = crate::spec::build_runtime_env(
            &spec,
            crate::spec::RuntimeEnvPaths {
                home: "/tmp".to_owned(),
                tmp_dir: "/tmp".to_owned(),
                data_dir: "/data".to_owned(),
            },
        );
    }

    #[test]
    #[should_panic(expected = "tmp_dir and data_dir must be distinct")]
    fn build_runtime_env_panics_on_colliding_tmp_and_data_dir() {
        let spec = helper_spec();
        let _ = crate::spec::build_runtime_env(
            &spec,
            crate::spec::RuntimeEnvPaths {
                home: "/tmp".to_owned(),
                tmp_dir: "/tmp".to_owned(),
                data_dir: "/tmp".to_owned(),
            },
        );
    }

    #[test]
    fn slice_log_buffer_handles_chunks_and_boundary_conditions() {
        let buf = b"abcdef";

        let zero_mid = crate::spec::slice_log_buffer(buf, 2, 0, true);
        assert_eq!(
            zero_mid,
            crate::spec::LogChunk { bytes: Vec::new(), next_offset: 2, complete: false },
        );

        let zero_end = crate::spec::slice_log_buffer(buf, 6, 0, true);
        assert_eq!(
            zero_end,
            crate::spec::LogChunk { bytes: Vec::new(), next_offset: 6, complete: true },
        );

        let first = crate::spec::slice_log_buffer(buf, 0, 4, true);
        assert_eq!(
            first,
            crate::spec::LogChunk { bytes: b"abcd".to_vec(), next_offset: 4, complete: false },
        );

        let second_running = crate::spec::slice_log_buffer(buf, 4, 4, false);
        assert_eq!(
            second_running,
            crate::spec::LogChunk { bytes: b"ef".to_vec(), next_offset: 6, complete: false },
        );

        let second_done = crate::spec::slice_log_buffer(buf, 4, 4, true);
        assert_eq!(
            second_done,
            crate::spec::LogChunk { bytes: b"ef".to_vec(), next_offset: 6, complete: true },
        );

        let past_end_running = crate::spec::slice_log_buffer(buf, 10, 4, false);
        assert_eq!(
            past_end_running,
            crate::spec::LogChunk { bytes: Vec::new(), next_offset: 10, complete: false },
        );

        let past_end_done = crate::spec::slice_log_buffer(buf, 10, 4, true);
        assert_eq!(
            past_end_done,
            crate::spec::LogChunk { bytes: Vec::new(), next_offset: 10, complete: true },
        );

        let max_cap = crate::spec::slice_log_buffer(buf, 0, usize::MAX, true);
        assert_eq!(
            max_cap,
            crate::spec::LogChunk { bytes: b"abcdef".to_vec(), next_offset: 6, complete: true },
        );

        let empty_zero = crate::spec::slice_log_buffer(b"", 0, 0, true);
        assert_eq!(
            empty_zero,
            crate::spec::LogChunk { bytes: Vec::new(), next_offset: 0, complete: true },
        );
    }

    #[test]
    fn slice_log_buffer_enforces_log_read_max_bytes_cap() {
        let cap = crate::spec::LOG_READ_MAX_BYTES;
        let large = vec![b'x'; cap + 1];

        let first = crate::spec::slice_log_buffer(&large, 0, usize::MAX, true);
        assert_eq!(first.bytes.len(), cap);
        assert_eq!(first.next_offset, u64::try_from(cap).unwrap());
        assert!(!first.complete);

        let second = crate::spec::slice_log_buffer(&large, first.next_offset, usize::MAX, true);
        assert_eq!(second.bytes, b"x");
        assert_eq!(second.next_offset, u64::try_from(cap + 1).unwrap());
        assert!(second.complete);
    }
}
