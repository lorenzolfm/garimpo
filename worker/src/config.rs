pub const CONFIG_FILE_NAME: &str = "ci.toml";
pub const FLAKE_FILE_NAME: &str = "flake.nix";
pub const MAX_CONFIG_BYTES: usize = 256 * 1024;
pub const DEFAULT_STEP_TIMEOUT_SECS: u32 = 1_800;
pub const DEFAULT_CHECK_TIMEOUT_SECS: u32 = 2_700;
pub const DEFAULT_BUILD_TIMEOUT_SECS: u32 = 2_700;
pub const MAX_JOB_TIMEOUT_SECS: u32 = 14_400;
pub const DEFAULT_STEP_MAX_ATTEMPTS: u32 = 1;
pub const MAX_STEP_MAX_ATTEMPTS: u32 = 100;
pub const MAX_STEPS: usize = 256;
pub const MAX_NIX_TIMEOUTS: usize = 256;
pub const MAX_NIX_CONDITIONS: usize = 256;
const MAX_MATRIX_COMBINATIONS: usize = 4_096;
const MAX_MATRIX_DIMENSIONS: usize = 16;
const MATRIX_PLACEHOLDER_PREFIX: &str = "{matrix.";
pub const MAX_IDENTIFIER_LEN: usize = 128;
pub const MAX_LABEL_LEN: usize = 64;
pub const MAX_ATTR_LEN: usize = 256;
pub const MAX_JUNIT_REPORT_PATTERNS: usize = 16;
pub const MAX_JUNIT_PATTERN_LEN: usize = 256;
pub const MAX_STEP_ARTIFACTS: usize = 64;
pub const MAX_ARTIFACT_PATHS: usize = 64;
pub const MAX_STEP_ARTIFACT_DOWNLOADS: usize = 64;
pub const MAX_ARTIFACT_PATH_LEN: usize = 255;
pub const MAX_WHEN_PATHS: usize = 64;
pub const MAX_TEMPLATE_DEPTH: usize = 8;
pub const MAX_EXEMPT_REASON_LEN: usize = 256;

const _: () = assert!(MAX_CONFIG_BYTES > 0);
const _: () = assert!(DEFAULT_STEP_TIMEOUT_SECS > 0);
const _: () = assert!(DEFAULT_STEP_TIMEOUT_SECS <= MAX_JOB_TIMEOUT_SECS);
const _: () = assert!(DEFAULT_CHECK_TIMEOUT_SECS > 0);
const _: () = assert!(DEFAULT_CHECK_TIMEOUT_SECS <= MAX_JOB_TIMEOUT_SECS);
const _: () = assert!(DEFAULT_BUILD_TIMEOUT_SECS > 0);
const _: () = assert!(DEFAULT_BUILD_TIMEOUT_SECS <= MAX_JOB_TIMEOUT_SECS);
const _: () = assert!(DEFAULT_STEP_MAX_ATTEMPTS > 0);
const _: () = assert!(DEFAULT_STEP_MAX_ATTEMPTS <= MAX_STEP_MAX_ATTEMPTS);
const _: () = assert!(MAX_STEPS > 0);
const _: () = assert!(MAX_NIX_TIMEOUTS > 0);
const _: () = assert!(MAX_NIX_CONDITIONS > 0);
const _: () = assert!(MAX_WHEN_PATHS > 0);
const _: () = assert!(MAX_TEMPLATE_DEPTH > 0);
const _: () = assert!(MAX_EXEMPT_REASON_LEN > 0);
const _: () = assert!(MAX_STEPS <= MAX_MATRIX_COMBINATIONS);
const _: () = assert!(MAX_MATRIX_DIMENSIONS > 0);
const _: () = assert!(MAX_IDENTIFIER_LEN > 0);
const _: () = assert!(MAX_LABEL_LEN > 0);
const _: () = assert!(MAX_ATTR_LEN > 0);
const _: () = assert!(MAX_STEP_ARTIFACTS > 0);
const _: () = assert!(MAX_ARTIFACT_PATHS > 0);
const _: () = assert!(MAX_STEP_ARTIFACT_DOWNLOADS > 0);
const _: () = assert!(MAX_ARTIFACT_PATH_LEN > 0);

#[must_use]
pub(crate) fn is_reserved_env_key(key: &str) -> bool {
    project_config::is_reserved_env_key(key)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Io(String),
    UnsafeConfigPath { path: String, reason: &'static str },
    TooLarge { bytes: usize, max_bytes: usize },
    InvalidToml(String),
    InvalidEvalLimit { field: &'static str, value: u32, reason: &'static str },
    TooManySteps { count: usize, max: usize },
    TooManyNixTimeouts { count: usize, max: usize },
    TooManyNixConditions { count: usize, max: usize },
    InvalidStepName { value: String, reason: &'static str },
    DuplicateStepName(String),
    InvalidLabel { value: String, reason: &'static str },
    DuplicateLabel { step: String, label: String },
    InvalidEnvKey { key: String, reason: &'static str },
    InvalidSecretName { name: String, reason: &'static str },
    DuplicateSecret { step: String, secret: String },
    SecretCollidesWithEnv { step: String, name: String },
    InvalidPrepare { step: String, reason: &'static str },
    InvalidFlakeAttr { value: String, reason: &'static str },
    InvalidInstallable { value: String, reason: &'static str },
    InvalidBranchPattern { value: String, reason: &'static str },
    InvalidWhenPaths { job: String, reason: &'static str },
    InvalidWhenPath { job: String, value: String, reason: &'static str },
    UnknownWhenOutputs { outputs: Vec<String>, system: crate::NixSystem },
    InvalidWhenSchedule { step: String, reason: &'static str },
    DuplicateWhenSchedule { step: String, schedule: String },
    UnknownWhenSchedule { step: String, schedule: String, declared: Vec<String> },
    UnreachableWhenSchedule { step: String, schedule: String, branch: String },
    InvalidProjectConfig(String),
    InvalidArch(String),
    InvalidTimeout { step: String, secs: u32, max_secs: u32 },
    InvalidNixTimeout { output: String, secs: u32, max_secs: u32 },
    InvalidExemptReason { job: String, reason: &'static str },
    InvalidRetries { step: String, retries: u32 },
    ConflictingRetries { step: String },
    ConflictingSafeToRetry { step: String, safe: bool },
    InvalidMaxAttempts { step: String, attempts: u32, max_attempts: u32 },
    InvalidAction { step: String, reason: &'static str },
    InvalidSandbox { step: String, reason: &'static str },
    InvalidMatrix { step: String, reason: &'static str },
    UnknownMatrixPlaceholder { step: String, placeholder: String },
    InvalidJunitReport { step: String, value: String, reason: &'static str },
    TooManyJunitReports { step: String, count: usize, max: usize },
    DuplicateJunitReport { step: String, pattern: String },
    InvalidArtifact { step: String, reason: &'static str },
    InvalidWorkingDirectory { step: String, value: String, reason: &'static str },
    InvalidShell { step: String, value: String, reason: &'static str },
    UnknownTemplate { owner: String, template: String },
    TemplateCycle(Vec<String>),
    TemplateDepthExceeded { owner: String, max_depth: usize },
    SelfDependency(String),
    DuplicateDependency { step: String, dependency: String },
    UnknownDependency { step: String, dependency: String },
    DependencyCycle(Vec<String>),
    InvalidDispatchInput(project_config::DispatchInputError),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(f, "failed to read config: {message}"),
            Self::UnsafeConfigPath { path, reason } => {
                write!(f, "refusing to read config path {path:?}: {reason}")
            },
            Self::TooLarge { bytes, max_bytes } => {
                write!(f, "ci.toml size {bytes} bytes exceeds maximum {max_bytes} bytes")
            },
            Self::InvalidToml(message) => write!(f, "invalid ci.toml: {message}"),
            Self::InvalidEvalLimit { field, value, reason } => {
                write!(f, "invalid nix.{field}={value}: {reason}")
            },
            Self::TooManySteps { count, max } => {
                write!(f, "ci.toml defines {count} steps, exceeding maximum {max}")
            },
            Self::TooManyNixTimeouts { count, max } => {
                write!(f, "nix.timeout_secs sets {count} limits, exceeding maximum {max}")
            },
            Self::TooManyNixConditions { count, max } => {
                write!(f, "nix.when sets {count} conditions, exceeding maximum {max}")
            },
            Self::InvalidStepName { value, reason } => {
                write!(f, "invalid step name {value:?}: {reason}")
            },
            Self::DuplicateStepName(name) => write!(f, "duplicate step name: {name}"),
            Self::InvalidLabel { value, reason } => {
                write!(f, "invalid label {value:?}: {reason}")
            },
            Self::DuplicateLabel { step, label } => {
                write!(f, "step {step:?} repeats label {label:?}")
            },
            Self::InvalidEnvKey { key, reason } => {
                write!(f, "invalid environment variable name {key:?}: {reason}")
            },
            Self::InvalidSecretName { name, reason } => {
                write!(f, "invalid secret name {name:?}: {reason}")
            },
            Self::DuplicateSecret { step, secret } => {
                write!(f, "step {step:?} repeats secret {secret:?}")
            },
            Self::SecretCollidesWithEnv { step, name } => {
                write!(f, "step {step:?} declares {name:?} in both env and secrets")
            },
            Self::InvalidPrepare { step, reason } => {
                write!(f, "step {step:?} has an invalid {PREPARE_ENV_KEY}: {reason}")
            },
            Self::InvalidFlakeAttr { value, reason } => {
                write!(f, "invalid flake attribute {value:?}: {reason}")
            },
            Self::InvalidInstallable { value, reason } => {
                write!(f, "invalid nix installable {value:?}: {reason}")
            },
            Self::InvalidBranchPattern { value, reason } => {
                write!(f, "invalid branch pattern {value:?}: {reason}")
            },
            Self::InvalidWhenPaths { job, reason } => {
                write!(f, "{job} has invalid when.paths: {reason}")
            },
            Self::InvalidWhenPath { job, value, reason } => {
                write!(f, "{job} has invalid when.paths pattern {value:?}: {reason}")
            },
            Self::UnknownWhenOutputs { outputs, system } => write!(
                f,
                "nix.when names {}, but the flake has no such check or extra output for {system}",
                outputs.join(", ")
            ),
            Self::InvalidWhenSchedule { step, reason } => {
                write!(f, "step {step:?} has invalid when.schedule: {reason}")
            },
            Self::DuplicateWhenSchedule { step, schedule } => {
                write!(f, "step {step:?} repeats {schedule:?} in when.schedule")
            },
            Self::UnknownWhenSchedule { step, schedule, declared } => {
                write!(
                    f,
                    "step {step:?} names the schedule {schedule:?} in when.schedule, but \
                     garimpo.toml has no [[triggers.schedules]] entry with that name"
                )?;
                if declared.is_empty() {
                    return Ok(());
                }
                write!(f, ", only {}", declared.join(", "))
            },
            Self::UnreachableWhenSchedule { step, schedule, branch } => write!(
                f,
                "step {step:?} can never run on the schedule {schedule:?}, because when.branch \
                 doesn't match its branch {branch:?}"
            ),
            Self::InvalidProjectConfig(message) => {
                write!(f, "when.schedule needs a valid garimpo.toml: {message}")
            },
            Self::InvalidArch(value) => write!(f, "unsupported arch or system: {value:?}"),
            Self::InvalidTimeout { step, secs, max_secs } => {
                write!(f, "step {step:?} timeout_secs={secs} must be within 1..={max_secs}")
            },
            Self::InvalidNixTimeout { output, secs, max_secs } => {
                write!(f, "nix.timeout_secs.{output:?}={secs} must be within 1..={max_secs}")
            },
            Self::InvalidExemptReason { job, reason } => {
                write!(f, "deploy_gate_exempt of {job:?} {reason}")
            },
            Self::InvalidRetries { step, retries } => {
                write!(f, "step {step:?} retries={retries} must be within 0..=3")
            },
            Self::ConflictingRetries { step } => {
                write!(f, "step {step:?} cannot set both retries and max_attempts")
            },
            Self::ConflictingSafeToRetry { step, safe: true } => {
                write!(f, "step {step:?} cannot set both safe_to_retry = true and retries = 0")
            },
            Self::ConflictingSafeToRetry { step, safe: false } => {
                write!(f, "step {step:?} asks for more attempts but sets safe_to_retry = false")
            },
            Self::InvalidMaxAttempts { step, attempts, max_attempts } => {
                write!(f, "step {step:?} max_attempts={attempts} must be within 1..={max_attempts}")
            },
            Self::InvalidAction { step, reason } => {
                write!(f, "step {step:?} has invalid action: {reason}")
            },
            Self::InvalidSandbox { step, reason } => {
                write!(f, "step {step:?} has invalid sandbox: {reason}")
            },
            Self::InvalidMatrix { step, reason } => {
                write!(f, "step {step:?} has invalid matrix: {reason}")
            },
            Self::UnknownMatrixPlaceholder { step, placeholder } => {
                write!(f, "step {step:?} references unknown matrix placeholder {placeholder:?}")
            },
            Self::InvalidJunitReport { step, value, reason } => {
                write!(f, "step {step:?} has invalid junit_reports pattern {value:?}: {reason}")
            },
            Self::TooManyJunitReports { step, count, max } => {
                write!(
                    f,
                    "step {step:?} declares {count} junit_reports patterns, exceeding maximum {max}"
                )
            },
            Self::DuplicateJunitReport { step, pattern } => {
                write!(f, "step {step:?} repeats junit_reports pattern {pattern:?}")
            },
            Self::InvalidArtifact { step, reason } => {
                write!(f, "step {step:?} has invalid artifact configuration: {reason}")
            },
            Self::InvalidWorkingDirectory { step, value, reason } => {
                write!(f, "step {step:?} has invalid working_directory {value:?}: {reason}")
            },
            Self::InvalidShell { step, value, reason } => {
                write!(f, "step {step:?} has invalid shell {value:?}: {reason}")
            },
            Self::UnknownTemplate { owner, template } => {
                write!(f, "{owner} extends unknown template {template:?}")
            },
            Self::TemplateCycle(nodes) => {
                write!(f, "template inheritance cycle detected: {}", nodes.join(" -> "))
            },
            Self::TemplateDepthExceeded { owner, max_depth } => {
                write!(f, "{owner} exceeds maximum template inheritance depth of {max_depth}")
            },
            Self::SelfDependency(step) => write!(f, "step {step:?} cannot depend on itself"),
            Self::DuplicateDependency { step, dependency } => {
                write!(f, "step {step:?} lists dependency {dependency:?} more than once")
            },
            Self::UnknownDependency { step, dependency } => {
                write!(f, "step {step:?} depends on unknown target {dependency:?}")
            },
            Self::DependencyCycle(nodes) => {
                write!(f, "dependency cycle detected among steps: {}", nodes.join(" -> "))
            },
            Self::InvalidDispatchInput(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ConfigError {}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct StepName(String);

impl StepName {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        if raw.is_empty() || raw.len() > MAX_IDENTIFIER_LEN {
            return Err(ConfigError::InvalidStepName {
                value: raw.to_owned(),
                reason: "must be 1..=128 characters",
            });
        }
        if raw.starts_with('-') || raw.starts_with('.') {
            return Err(ConfigError::InvalidStepName {
                value: raw.to_owned(),
                reason: "must not start with '-' or '.'",
            });
        }
        if !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'/'))
        {
            return Err(ConfigError::InvalidStepName {
                value: raw.to_owned(),
                reason: "must contain only ASCII alphanumeric or ._-:/ characters",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for StepName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct Label(String);

impl Label {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        if raw.is_empty() || raw.len() > MAX_LABEL_LEN {
            return Err(ConfigError::InvalidLabel {
                value: raw.to_owned(),
                reason: "must be 1..=64 characters",
            });
        }
        if !raw.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        }) {
            return Err(ConfigError::InvalidLabel {
                value: raw.to_owned(),
                reason: "must contain only lowercase ASCII alphanumeric or -_. characters",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct EnvKey(String);

impl EnvKey {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        validate_posix_env_name(raw)
            .map_err(|reason| ConfigError::InvalidEnvKey { key: raw.to_owned(), reason })?;
        if is_reserved_env_key(raw) {
            return Err(ConfigError::InvalidEnvKey {
                key: raw.to_owned(),
                reason: "reserved worker environment variable cannot be overridden",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EnvKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct SecretName(String);

impl SecretName {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        validate_posix_env_name(raw)
            .map_err(|reason| ConfigError::InvalidSecretName { name: raw.to_owned(), reason })?;
        if is_reserved_env_key(raw) {
            return Err(ConfigError::InvalidSecretName {
                name: raw.to_owned(),
                reason: "reserved worker environment variable cannot be used as a secret name",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SecretName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for SecretName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

fn validate_posix_env_name(raw: &str) -> Result<(), &'static str> {
    if raw.is_empty() || raw.len() > MAX_IDENTIFIER_LEN {
        return Err("must be 1..=128 characters");
    }
    let mut bytes = raw.bytes();
    let Some(first) = bytes.next() else {
        return Err("must not be empty");
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return Err("must start with an ASCII letter or '_'");
    }
    if !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err("must contain only ASCII alphanumeric or '_' characters");
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FlakeAttr(String);

impl FlakeAttr {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        if raw.is_empty() || raw.len() > MAX_ATTR_LEN {
            return Err(ConfigError::InvalidFlakeAttr {
                value: raw.to_owned(),
                reason: "must be 1..=256 characters",
            });
        }
        if raw.starts_with('#') || raw.starts_with('.') || raw.ends_with('.') {
            return Err(ConfigError::InvalidFlakeAttr {
                value: raw.to_owned(),
                reason: "must be a bare flake attribute path without leading '#' or '.'",
            });
        }
        if raw.starts_with('-') {
            return Err(ConfigError::InvalidFlakeAttr {
                value: raw.to_owned(),
                reason: "must not start with '-'",
            });
        }
        if raw.contains("..") {
            return Err(ConfigError::InvalidFlakeAttr {
                value: raw.to_owned(),
                reason: "must not contain empty path segments",
            });
        }
        let without_system = raw.replace("{system}", "");
        if without_system.contains('{') || without_system.contains('}') {
            return Err(ConfigError::InvalidFlakeAttr {
                value: raw.to_owned(),
                reason: "only the {system} placeholder is permitted",
            });
        }
        if !raw.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'{' | b'}' | b'/')
        }) {
            return Err(ConfigError::InvalidFlakeAttr {
                value: raw.to_owned(),
                reason: "contains disallowed characters",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn expand_for_system(&self, system: crate::NixSystem) -> String {
        self.0.replace("{system}", system.as_str())
    }

    #[must_use]
    pub fn names_other_system(&self, system: crate::NixSystem) -> bool {
        self.0.split('.').filter_map(crate::NixSystem::from_nix_str).any(|named| named != system)
    }

    #[must_use]
    pub fn names_output(&self, attr: &str, system: crate::NixSystem) -> bool {
        let expanded = self.expand_for_system(system);
        expanded == attr
            || ["checks", "packages"].iter().any(|root| {
                attr.strip_prefix(&format!("{root}.{}.", system.as_str()))
                    .is_some_and(|short| short == expanded)
            })
    }
}

impl std::fmt::Display for FlakeAttr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct FlakeInstallable(String);

impl FlakeInstallable {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        if raw.is_empty() || raw.len() > MAX_ATTR_LEN {
            return Err(ConfigError::InvalidInstallable {
                value: raw.to_owned(),
                reason: "must be 1..=256 characters",
            });
        }
        if raw.starts_with('-') {
            return Err(ConfigError::InvalidInstallable {
                value: raw.to_owned(),
                reason: "must not start with '-'",
            });
        }
        if raw.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) {
            return Err(ConfigError::InvalidInstallable {
                value: raw.to_owned(),
                reason: "must not contain whitespace or control characters",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for FlakeInstallable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct BranchPattern(String);

impl BranchPattern {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        if raw.is_empty() || raw.len() > MAX_ATTR_LEN {
            return Err(ConfigError::InvalidBranchPattern {
                value: raw.to_owned(),
                reason: "must be 1..=256 characters",
            });
        }
        if raw.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) {
            return Err(ConfigError::InvalidBranchPattern {
                value: raw.to_owned(),
                reason: "must not contain whitespace or control characters",
            });
        }
        if raw.starts_with("refs/pull/") || raw == "refs/pull/*" {
            return Err(ConfigError::InvalidBranchPattern {
                value: raw.to_owned(),
                reason: "pull request refs are not valid branch patterns",
            });
        }
        if matches!(raw, "refs/" | "refs/heads/" | "refs/tags/") {
            return Err(ConfigError::InvalidBranchPattern {
                value: raw.to_owned(),
                reason: "ref prefix must include a pattern",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn matches(&self, ref_name: &str) -> bool {
        if ref_name.is_empty() || ref_name.starts_with("refs/pull/") {
            return false;
        }
        if self.0.starts_with("refs/") {
            return project_config::glob_matches(&self.0, ref_name);
        }
        if let Some(branch) = ref_name.strip_prefix("refs/heads/") {
            return !branch.is_empty() && project_config::glob_matches(&self.0, branch);
        }
        if ref_name.starts_with("refs/") {
            return false;
        }
        project_config::glob_matches(&self.0, ref_name)
    }
}

impl std::fmt::Display for BranchPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PathFilter {
    include: Vec<String>,
    exclude: Vec<String>,
}

impl PathFilter {
    pub fn parse(job: &str, raw: &[String]) -> Result<Self, ConfigError> {
        let invalid = |reason| ConfigError::InvalidWhenPaths { job: job.to_owned(), reason };
        if raw.is_empty() || raw.len() > MAX_WHEN_PATHS {
            return Err(invalid("must list 1..=64 patterns"));
        }
        let mut include = Vec::new();
        let mut exclude = Vec::new();
        for entry in raw {
            let (pattern, patterns) = match entry.strip_prefix('!') {
                Some(pattern) => (pattern, &mut exclude),
                None => (entry.as_str(), &mut include),
            };
            let invalid_pattern = |reason| ConfigError::InvalidWhenPath {
                job: job.to_owned(),
                value: entry.clone(),
                reason,
            };
            if pattern.trim() != pattern {
                return Err(invalid_pattern("must not start or end with whitespace"));
            }
            if pattern.ends_with('/') {
                return Err(invalid_pattern("must match files, so end a directory with '/**'"));
            }
            if pattern.contains(['{', '}']) {
                return Err(invalid_pattern("must not contain braces, so list each alternative"));
            }
            if pattern.split('/').any(|segment| segment.contains("**") && segment != "**") {
                return Err(invalid_pattern("must use '**' only as a whole path segment"));
            }
            crate::step_artifacts::check_relative_path(pattern).map_err(invalid_pattern)?;
            patterns.push(pattern.to_owned());
        }
        if include.is_empty() {
            return Err(invalid("must list at least one pattern without '!'"));
        }
        assert_eq!(include.len() + exclude.len(), raw.len());
        Ok(Self { include, exclude })
    }

    #[must_use]
    pub fn matches_any(&self, files: &[String]) -> bool {
        let any = |patterns: &[String], file: &str| {
            patterns.iter().any(|pattern| crate::path_glob::matches(pattern, file))
        };
        files.iter().any(|file| any(&self.include, file) && !any(&self.exclude, file))
    }
}

pub use project_config::glob_matches;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TriggerEvent {
    Push,
    PullRequest,
    Tag,
    WorkflowDispatch,
    Schedule,
}

impl TriggerEvent {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::PullRequest => "pull_request",
            Self::Tag => "tag",
            Self::WorkflowDispatch => "workflow_dispatch",
            Self::Schedule => "schedule",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "push" => Some(Self::Push),
            "pull_request" => Some(Self::PullRequest),
            "tag" => Some(Self::Tag),
            "workflow_dispatch" => Some(Self::WorkflowDispatch),
            "schedule" => Some(Self::Schedule),
            _ => None,
        }
    }
}

impl std::fmt::Display for TriggerEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunContext {
    pub event: TriggerEvent,
    pub ref_name: String,
    pub inputs: std::collections::BTreeMap<String, String>,
    pub schedule: Option<String>,
}

impl RunContext {
    #[must_use]
    pub fn push(ref_name: impl Into<String>) -> Self {
        let ref_name = ref_name.into();
        let event =
            if ref_name.starts_with("refs/tags/") { TriggerEvent::Tag } else { TriggerEvent::Push };
        Self { event, ref_name, inputs: std::collections::BTreeMap::new(), schedule: None }
    }

    #[must_use]
    pub fn pull_request(ref_name: impl Into<String>) -> Self {
        Self {
            event: TriggerEvent::PullRequest,
            ref_name: ref_name.into(),
            inputs: std::collections::BTreeMap::new(),
            schedule: None,
        }
    }

    #[must_use]
    pub fn workflow_dispatch(
        ref_name: impl Into<String>,
        inputs: std::collections::BTreeMap<String, String>,
    ) -> Self {
        Self {
            event: TriggerEvent::WorkflowDispatch,
            ref_name: ref_name.into(),
            inputs,
            schedule: None,
        }
    }

    #[must_use]
    pub fn branch_name(&self) -> Option<&str> {
        if self.ref_name.is_empty() {
            return None;
        }
        if let Some(branch) = self.ref_name.strip_prefix("refs/heads/") {
            return if branch.is_empty() { None } else { Some(branch) };
        }
        if self.ref_name.starts_with("refs/") {
            return None;
        }
        Some(&self.ref_name)
    }

    #[must_use]
    pub fn is_push_to(&self, branch: &str) -> bool {
        self.event == TriggerEvent::Push && self.branch_name() == Some(branch)
    }

    #[must_use]
    pub(crate) fn short_ref_name(&self) -> Option<&str> {
        let stripped = self
            .ref_name
            .strip_prefix("refs/heads/")
            .or_else(|| self.ref_name.strip_prefix("refs/tags/"))
            .unwrap_or(&self.ref_name);
        if stripped.is_empty() { None } else { Some(stripped) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum StepArch {
    X86_64,
    Aarch64,
    I686,
    System(crate::NixSystem),
}

impl StepArch {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        match raw {
            "x86_64" | "amd64" => Ok(Self::X86_64),
            "aarch64" | "arm64" => Ok(Self::Aarch64),
            "i686" | "x86" => Ok(Self::I686),
            other => crate::NixSystem::from_nix_str(other)
                .map(Self::System)
                .ok_or_else(|| ConfigError::InvalidArch(other.to_owned())),
        }
    }

    #[must_use]
    pub const fn matches(self, system: crate::NixSystem) -> bool {
        match self {
            Self::X86_64 => {
                matches!(system, crate::NixSystem::X86_64Linux | crate::NixSystem::X86_64Darwin)
            },
            Self::Aarch64 => {
                matches!(system, crate::NixSystem::Aarch64Linux | crate::NixSystem::Aarch64Darwin)
            },
            Self::I686 => matches!(system, crate::NixSystem::I686Linux),
            Self::System(expected) => matches!(
                (expected, system),
                (crate::NixSystem::X86_64Linux, crate::NixSystem::X86_64Linux)
                    | (crate::NixSystem::Aarch64Linux, crate::NixSystem::Aarch64Linux)
                    | (crate::NixSystem::I686Linux, crate::NixSystem::I686Linux)
                    | (crate::NixSystem::X86_64Darwin, crate::NixSystem::X86_64Darwin)
                    | (crate::NixSystem::Aarch64Darwin, crate::NixSystem::Aarch64Darwin)
            ),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
            Self::I686 => "i686",
            Self::System(system) => system.as_str(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct JobTimeout(u32);

impl JobTimeout {
    pub const DEFAULT_STEP: Self = Self(DEFAULT_STEP_TIMEOUT_SECS);
    pub const DEFAULT_CHECK: Self = Self(DEFAULT_CHECK_TIMEOUT_SECS);
    pub const DEFAULT_BUILD: Self = Self(DEFAULT_BUILD_TIMEOUT_SECS);

    #[must_use]
    pub fn as_duration(self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobTimeoutOutOfRange(u32);

impl std::fmt::Display for JobTimeoutOutOfRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "timeout_secs={} must be within 1..={MAX_JOB_TIMEOUT_SECS}", self.0)
    }
}

impl std::error::Error for JobTimeoutOutOfRange {}

impl TryFrom<u32> for JobTimeout {
    type Error = JobTimeoutOutOfRange;

    fn try_from(secs: u32) -> Result<Self, Self::Error> {
        if (1..=MAX_JOB_TIMEOUT_SECS).contains(&secs) {
            Ok(Self(secs))
        } else {
            Err(JobTimeoutOutOfRange(secs))
        }
    }
}

impl From<JobTimeout> for u32 {
    fn from(timeout: JobTimeout) -> Self {
        timeout.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct StepMaxAttempts {
    total: u32,
    delayed: bool,
}

impl StepMaxAttempts {
    pub fn from_u32(step: &str, attempts: u32) -> Result<Self, ConfigError> {
        if attempts == 0 || attempts > MAX_STEP_MAX_ATTEMPTS {
            return Err(ConfigError::InvalidMaxAttempts {
                step: step.to_owned(),
                attempts,
                max_attempts: MAX_STEP_MAX_ATTEMPTS,
            });
        }
        Ok(Self { total: attempts, delayed: false })
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.total
    }

    pub(crate) fn delayed_retries(self) -> Option<u32> {
        self.delayed.then_some(self.total - 1)
    }
}

impl Default for StepMaxAttempts {
    fn default() -> Self {
        Self { total: DEFAULT_STEP_MAX_ATTEMPTS, delayed: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepWhenStatus {
    #[default]
    OnSuccess,
    OnFailure,
    Always,
}

impl StepWhenStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OnSuccess => "on_success",
            Self::OnFailure => "on_failure",
            Self::Always => "always",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct StepCondition {
    pub branch: Vec<BranchPattern>,
    pub event: Vec<TriggerEvent>,
    pub status: StepWhenStatus,
    pub paths: Option<PathFilter>,
    pub schedule: Vec<String>,
}

fn event_matches(events: &[TriggerEvent], context: &RunContext) -> bool {
    events.is_empty() || events.contains(&context.event)
}

fn branch_matches(branches: &[BranchPattern], context: &RunContext) -> bool {
    branches.is_empty() || branches.iter().any(|pattern| pattern.matches(&context.ref_name))
}

impl StepCondition {
    #[must_use]
    pub fn matches(&self, context: &RunContext) -> bool {
        event_matches(&self.event, context)
            && branch_matches(&self.branch, context)
            && self.matches_schedule(context)
    }

    fn matches_schedule(&self, context: &RunContext) -> bool {
        if context.event != TriggerEvent::Schedule || self.schedule.is_empty() {
            return true;
        }
        context.schedule.as_ref().is_some_and(|name| self.schedule.contains(name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputSkip {
    Event,
    Branch,
    Paths,
}

impl OutputSkip {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Branch => "branch",
            Self::Paths => "paths",
        }
    }
}

impl std::fmt::Display for OutputSkip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Event => "the run's event does not match when.event",
            Self::Branch => "the run's branch does not match when.branch",
            Self::Paths => "no changed file matches when.paths",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputCondition {
    pub branch: Vec<BranchPattern>,
    pub event: Vec<TriggerEvent>,
    pub paths: Option<PathFilter>,
}

impl OutputCondition {
    #[must_use]
    pub fn skip(
        &self,
        context: &RunContext,
        changed_files: &crate::changed_files::ChangedFiles,
    ) -> Option<OutputSkip> {
        if !event_matches(&self.event, context) {
            Some(OutputSkip::Event)
        } else if !branch_matches(&self.branch, context) {
            Some(OutputSkip::Branch)
        } else if self.paths.as_ref().is_some_and(|filter| !changed_files.select(filter)) {
            Some(OutputSkip::Paths)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum CommandSpec {
    Shell(String),
    Argv { program: String, args: Vec<String> },
}

pub const PREPARE_ENV_KEY: &str = "GARIMPO_PREPARE";
const NOT_IN_A_PREPARE_COMMAND: [char; 10] = ['"', '\'', '\\', '$', '`', '|', '&', ';', '<', '>'];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PrepareCommand {
    program: String,
    args: Vec<String>,
}

impl std::fmt::Display for PrepareCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.program)?;
        self.args.iter().try_for_each(|arg| write!(f, " {arg}"))
    }
}

impl PrepareCommand {
    fn parse(step: &StepName, raw: &str, secrets: &[SecretName]) -> Result<Self, ConfigError> {
        let invalid =
            |reason| ConfigError::InvalidPrepare { step: step.as_str().to_owned(), reason };
        if secrets.is_empty() {
            return Err(invalid("only a step with secrets runs on a worker that can prepare it"));
        }
        if raw.contains(NOT_IN_A_PREPARE_COMMAND) {
            return Err(invalid(
                "it is split at spaces and runs without a shell, so it can't have quotes, \\, $, \
                 `, |, &, ;, < or >",
            ));
        }
        let mut words = raw.split_ascii_whitespace().map(str::to_owned);
        let Some(program) = words.next() else {
            return Err(invalid("it must name a program"));
        };
        let args: Vec<String> = words.collect();
        if args.len() >= crate::options::COMMAND_ARGS_MAX {
            return Err(invalid("it must have at most 64 words"));
        }
        if program.contains(char::is_control)
            || args.iter().any(|arg| arg.contains(char::is_control))
        {
            return Err(invalid("it must not contain control characters"));
        }
        Ok(Self { program, args })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NixRunSpec {
    pub installable: FlakeInstallable,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum NixShellEnvironment {
    DefaultDevShell,
    DevShell(FlakeInstallable),
    Packages { first: FlakeInstallable, rest: Vec<FlakeInstallable> },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NixShellSpec {
    pub environment: NixShellEnvironment,
    pub command: CommandSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum StepAction {
    Command(CommandSpec),
    NixRun(NixRunSpec),
    NixShell(NixShellSpec),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerNetwork {
    #[default]
    None,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ContainerSandbox {
    pub image: String,
    pub network: ContainerNetwork,
    pub read_only_workspace: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub enum SandboxMode {
    #[default]
    Default,
    NetworkNone,
    ReadOnly,
    Container(ContainerSandbox),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ExemptReason(String);

impl ExemptReason {
    pub fn parse(job: &str, raw: &str) -> Result<Self, ConfigError> {
        let invalid = |reason| ConfigError::InvalidExemptReason { job: job.to_owned(), reason };
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_EXEMPT_REASON_LEN {
            return Err(invalid("must give a reason of 1..=256 bytes"));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(invalid("must be one line without control characters"));
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixConfig {
    pub enabled: bool,
    pub systems: Vec<crate::NixSystem>,
    pub extra_outputs: Vec<FlakeAttr>,
    pub rebuild_outputs: Vec<FlakeAttr>,
    pub timeout_secs: std::collections::BTreeMap<FlakeAttr, JobTimeout>,
    pub deploy_gate_exempt: std::collections::BTreeMap<FlakeAttr, ExemptReason>,
    pub when: std::collections::BTreeMap<FlakeAttr, OutputCondition>,
    pub eval_workers: Option<std::num::NonZeroU16>,
    pub max_memory_size_mib: Option<std::num::NonZeroU32>,
}

impl Default for NixConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            systems: Vec::new(),
            extra_outputs: Vec::new(),
            rebuild_outputs: Vec::new(),
            timeout_secs: std::collections::BTreeMap::new(),
            deploy_gate_exempt: std::collections::BTreeMap::new(),
            when: std::collections::BTreeMap::new(),
            eval_workers: None,
            max_memory_size_mib: None,
        }
    }
}

impl NixConfig {
    #[must_use]
    pub fn should_evaluate_system(&self, system: crate::NixSystem) -> bool {
        self.enabled && (self.systems.is_empty() || self.systems.contains(&system))
    }

    #[must_use]
    pub fn should_rebuild(&self, attr: &str, system: crate::NixSystem) -> bool {
        self.rebuild_outputs.iter().any(|configured| configured.names_output(attr, system))
    }

    #[must_use]
    pub fn timeout_secs_for(&self, attr: &str, system: crate::NixSystem) -> Option<JobTimeout> {
        most_specific(&self.timeout_secs, attr, system).copied()
    }

    #[must_use]
    pub fn deploy_gate_exemption(
        &self,
        attr: &str,
        system: crate::NixSystem,
    ) -> Option<&ExemptReason> {
        most_specific(&self.deploy_gate_exempt, attr, system)
    }

    #[must_use]
    pub fn condition_for(&self, attr: &str, system: crate::NixSystem) -> Option<&OutputCondition> {
        most_specific(&self.when, attr, system)
    }
}

fn most_specific<'a, T>(
    outputs: &'a std::collections::BTreeMap<FlakeAttr, T>,
    attr: &str,
    system: crate::NixSystem,
) -> Option<&'a T> {
    outputs
        .iter()
        .filter(|(configured, _)| configured.names_output(attr, system))
        .max_by_key(|(configured, _)| {
            (configured.expand_for_system(system) == attr, configured.as_str() == attr)
        })
        .map(|(_, value)| value)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct JunitReportPattern(String);

impl JunitReportPattern {
    pub fn parse(step: &str, raw: &str) -> Result<Self, ConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_JUNIT_PATTERN_LEN {
            return Err(ConfigError::InvalidJunitReport {
                step: step.to_owned(),
                value: raw.to_owned(),
                reason: "must be 1..=256 characters",
            });
        }
        if trimmed.starts_with('/') || trimmed.contains('\\') {
            return Err(ConfigError::InvalidJunitReport {
                step: step.to_owned(),
                value: raw.to_owned(),
                reason: "must be a relative POSIX path inside the workspace",
            });
        }
        if trimmed.bytes().any(|b| b == 0 || b.is_ascii_control()) {
            return Err(ConfigError::InvalidJunitReport {
                step: step.to_owned(),
                value: raw.to_owned(),
                reason: "must not contain NUL or control characters",
            });
        }
        for segment in trimmed.split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                return Err(ConfigError::InvalidJunitReport {
                    step: step.to_owned(),
                    value: raw.to_owned(),
                    reason: "must not contain empty, '.', or '..' path segments",
                });
            }
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for JunitReportPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct ArtifactName(String);

impl ArtifactName {
    pub fn parse(step: &str, raw: &str) -> Result<Self, ConfigError> {
        if raw.is_empty() || raw.len() > MAX_IDENTIFIER_LEN {
            return Err(ConfigError::InvalidArtifact {
                step: step.to_owned(),
                reason: "artifact name must be 1..=128 characters",
            });
        }
        if raw.starts_with('.') || raw.starts_with('-') {
            return Err(ConfigError::InvalidArtifact {
                step: step.to_owned(),
                reason: "artifact name must not start with '.' or '-'",
            });
        }
        if !raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
            return Err(ConfigError::InvalidArtifact {
                step: step.to_owned(),
                reason: "artifact name must contain only ASCII alphanumeric or ._- characters",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ArtifactName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct ArtifactPathPattern(String);

impl ArtifactPathPattern {
    pub fn parse(step: &str, raw: &str) -> Result<Self, ConfigError> {
        let normalized = validate_relative_workspace_path(step, raw, true)?;
        Ok(Self(normalized))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct ArtifactTargetPath(String);

impl ArtifactTargetPath {
    pub fn parse(step: &str, raw: &str) -> Result<Self, ConfigError> {
        let normalized = validate_relative_workspace_path(step, raw, false)?;
        Ok(Self(normalized))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArtifactUploadSpec {
    pub name: Option<ArtifactName>,
    pub paths: Vec<ArtifactPathPattern>,
    pub when: StepWhenStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArtifactDownloadSpec {
    pub from: StepName,
    pub name: Option<ArtifactName>,
    pub path: Option<ArtifactTargetPath>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct WorkingDirectory(String);

impl WorkingDirectory {
    pub fn parse(step: &str, raw: &str) -> Result<Self, ConfigError> {
        let trimmed = raw.trim_end_matches('/');
        crate::step_artifacts::check_relative_path(trimmed).map_err(|reason| {
            ConfigError::InvalidWorkingDirectory {
                step: step.to_owned(),
                value: raw.to_owned(),
                reason,
            }
        })?;
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for WorkingDirectory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum StepShell {
    Sh,
    Bash,
    Dash,
    Zsh,
}

impl StepShell {
    pub fn parse(step: &str, raw: &str) -> Result<Self, ConfigError> {
        match raw {
            "sh" => Ok(Self::Sh),
            "bash" => Ok(Self::Bash),
            "dash" => Ok(Self::Dash),
            "zsh" => Ok(Self::Zsh),
            _ => Err(ConfigError::InvalidShell {
                step: step.to_owned(),
                value: raw.to_owned(),
                reason: "expected one of sh, bash, dash, or zsh",
            }),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sh => "sh",
            Self::Bash => "bash",
            Self::Dash => "dash",
            Self::Zsh => "zsh",
        }
    }

    #[must_use]
    pub const fn flags(self) -> &'static [&'static str] {
        match self {
            Self::Sh | Self::Dash => &["-eu", "-c", "--"],
            Self::Bash | Self::Zsh => &["-euo", "pipefail", "-c", "--"],
        }
    }
}

impl std::fmt::Display for StepShell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct StepConfig {
    pub name: StepName,
    pub group: Option<StepName>,
    pub needs: Vec<StepName>,
    pub when: StepCondition,
    pub arch: Option<StepArch>,
    pub labels: Vec<Label>,
    pub timeout: JobTimeout,
    pub max_attempts: StepMaxAttempts,
    pub safe_to_retry: Option<bool>,
    pub allow_failure: bool,
    pub deploy_gate_exempt: Option<ExemptReason>,
    pub env: std::collections::BTreeMap<EnvKey, String>,
    pub secrets: Vec<SecretName>,
    pub prepare: Option<PrepareCommand>,
    pub action: StepAction,
    pub sandbox: SandboxMode,
    pub working_directory: Option<WorkingDirectory>,
    pub shell: Option<StepShell>,
    pub junit_reports: Vec<JunitReportPattern>,
    pub artifacts: Vec<ArtifactUploadSpec>,
    pub download_artifacts: Vec<ArtifactDownloadSpec>,
}

impl StepConfig {
    #[must_use]
    pub(crate) fn preparing(&self) -> Option<Self> {
        let PrepareCommand { program, args } = self.prepare.clone()?;
        Some(Self {
            action: StepAction::Command(CommandSpec::Argv { program, args }),
            secrets: Vec::new(),
            prepare: None,
            shell: None,
            junit_reports: Vec::new(),
            artifacts: Vec::new(),
            download_artifacts: Vec::new(),
            ..self.clone()
        })
    }

    pub(crate) fn matches_context(&self, context: &RunContext) -> bool {
        self.when.matches(context)
            && (self.when.status != StepWhenStatus::OnFailure || !self.needs.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiConfig {
    pub nix: NixConfig,
    pub inputs: project_config::DispatchInputSpecs,
    pub steps: Vec<StepConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigLoadOutcome {
    FromFile(CiConfig),
    ZeroConfigFlake(CiConfig),
    NoConfig,
}

impl CiConfig {
    #[must_use]
    pub fn zero_config_flake(host_system: crate::NixSystem) -> Self {
        Self {
            nix: NixConfig { enabled: true, systems: vec![host_system], ..NixConfig::default() },
            inputs: project_config::DispatchInputSpecs::default(),
            steps: Vec::new(),
        }
    }

    pub fn parse_toml(input: &str) -> Result<Self, ConfigError> {
        if input.len() > MAX_CONFIG_BYTES {
            return Err(ConfigError::TooLarge { bytes: input.len(), max_bytes: MAX_CONFIG_BYTES });
        }
        let raw: RawCiConfig =
            toml::from_str(input).map_err(|error| ConfigError::InvalidToml(error.to_string()))?;
        Self::from_raw(raw)
    }

    pub fn load_from_file(
        path: &std::path::Path,
        reject_symlink: bool,
    ) -> Result<Self, ConfigError> {
        use std::io::Read as _;

        let sym_meta =
            std::fs::symlink_metadata(path).map_err(|error| ConfigError::Io(error.to_string()))?;
        if reject_symlink && sym_meta.file_type().is_symlink() {
            return Err(ConfigError::UnsafeConfigPath {
                path: path.display().to_string(),
                reason: "ci.toml inside a repository must not be a symbolic link",
            });
        }
        let target_meta = if reject_symlink {
            sym_meta.clone()
        } else {
            std::fs::metadata(path).map_err(|error| ConfigError::Io(error.to_string()))?
        };
        if !target_meta.file_type().is_file() {
            return Err(ConfigError::UnsafeConfigPath {
                path: path.display().to_string(),
                reason: "config path must be a regular file",
            });
        }
        let meta_bytes = usize::try_from(target_meta.len()).unwrap_or(usize::MAX);
        if meta_bytes > MAX_CONFIG_BYTES {
            return Err(ConfigError::TooLarge { bytes: meta_bytes, max_bytes: MAX_CONFIG_BYTES });
        }

        let file = std::fs::File::open(path).map_err(|error| ConfigError::Io(error.to_string()))?;
        let opened_meta = file.metadata().map_err(|error| ConfigError::Io(error.to_string()))?;
        if !opened_meta.file_type().is_file() {
            return Err(ConfigError::UnsafeConfigPath {
                path: path.display().to_string(),
                reason: "config path must be a regular file",
            });
        }
        #[cfg(unix)]
        if reject_symlink {
            use std::os::unix::fs::MetadataExt as _;

            if (sym_meta.dev(), sym_meta.ino()) != (opened_meta.dev(), opened_meta.ino()) {
                return Err(ConfigError::UnsafeConfigPath {
                    path: path.display().to_string(),
                    reason: "config file changed concurrently while opening",
                });
            }
        }

        let cap = u64::try_from(MAX_CONFIG_BYTES + 1).unwrap_or(u64::MAX);
        let mut raw_bytes = Vec::with_capacity(meta_bytes.min(MAX_CONFIG_BYTES));
        file.take(cap)
            .read_to_end(&mut raw_bytes)
            .map_err(|error| ConfigError::Io(error.to_string()))?;
        if raw_bytes.len() > MAX_CONFIG_BYTES {
            return Err(ConfigError::TooLarge {
                bytes: raw_bytes.len(),
                max_bytes: MAX_CONFIG_BYTES,
            });
        }
        let content =
            String::from_utf8(raw_bytes).map_err(|error| ConfigError::Io(error.to_string()))?;
        Self::parse_toml(&content)
    }

    pub fn load_from_repo(
        repo_dir: &std::path::Path,
        host_system: crate::NixSystem,
    ) -> Result<ConfigLoadOutcome, ConfigError> {
        let config_path = repo_dir.join(CONFIG_FILE_NAME);
        match std::fs::symlink_metadata(&config_path) {
            Ok(_) => {
                let config = Self::load_from_file(&config_path, true)?;
                return Ok(ConfigLoadOutcome::FromFile(config));
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(ConfigError::Io(error.to_string())),
        }

        if repo_dir.join(FLAKE_FILE_NAME).is_file() {
            return Ok(ConfigLoadOutcome::ZeroConfigFlake(Self::zero_config_flake(host_system)));
        }

        Ok(ConfigLoadOutcome::NoConfig)
    }

    pub(crate) fn check_schedules(&self, repo_dir: &std::path::Path) -> Result<(), ConfigError> {
        if self.steps.iter().all(|step| step.when.schedule.is_empty()) {
            return Ok(());
        }
        let project = crate::mutation_diff::load_project_config(repo_dir)
            .map_err(ConfigError::InvalidProjectConfig)?;
        self.check_schedules_against(project.as_ref())
    }

    fn check_schedules_against(
        &self,
        project: Option<&project_config::ProjectConfig>,
    ) -> Result<(), ConfigError> {
        let schedules: std::collections::BTreeMap<&str, &str> = project
            .iter()
            .flat_map(|config| {
                let default_branch = config.project().default_branch();
                config.triggers().schedules().iter().filter_map(move |schedule| {
                    Some((schedule.name()?, schedule.branch().unwrap_or(default_branch)))
                })
            })
            .collect();
        for step in &self.steps {
            for name in &step.when.schedule {
                let Some(&branch) = schedules.get(name.as_str()) else {
                    return Err(ConfigError::UnknownWhenSchedule {
                        step: step.name.as_str().to_owned(),
                        schedule: name.clone(),
                        declared: schedules
                            .keys()
                            .map(|declared| format!("{declared:?}"))
                            .collect(),
                    });
                };
                let context = RunContext {
                    event: TriggerEvent::Schedule,
                    ref_name: format!("refs/heads/{branch}"),
                    inputs: std::collections::BTreeMap::new(),
                    schedule: Some(name.clone()),
                };
                if !step.when.matches(&context) {
                    return Err(ConfigError::UnreachableWhenSchedule {
                        step: step.name.as_str().to_owned(),
                        schedule: name.clone(),
                        branch: branch.to_owned(),
                    });
                }
            }
        }
        Ok(())
    }

    pub fn topological_order(&self) -> Result<Vec<usize>, ConfigError> {
        let mut name_to_index = std::collections::BTreeMap::new();
        for (index, step) in self.steps.iter().enumerate() {
            name_to_index.insert(step.name.as_str(), index);
        }
        assert_eq!(name_to_index.len(), self.steps.len());

        let mut in_degree = vec![0usize; self.steps.len()];
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); self.steps.len()];

        for (index, step) in self.steps.iter().enumerate() {
            for dep in &step.needs {
                if let Some(&dep_index) = name_to_index.get(dep.as_str()) {
                    in_degree[index] += 1;
                    dependents[dep_index].push(index);
                }
            }
        }

        let mut ready = std::collections::BTreeSet::new();
        for (index, &degree) in in_degree.iter().enumerate() {
            if degree == 0 {
                ready.insert((self.steps[index].name.as_str(), index));
            }
        }

        let mut ordered = Vec::with_capacity(self.steps.len());
        while let Some((_, index)) = ready.pop_first() {
            ordered.push(index);
            for &dependent in &dependents[index] {
                assert!(in_degree[dependent] > 0);
                in_degree[dependent] -= 1;
                if in_degree[dependent] == 0 {
                    ready.insert((self.steps[dependent].name.as_str(), dependent));
                }
            }
        }

        if ordered.len() != self.steps.len() {
            let cyclic = in_degree
                .iter()
                .enumerate()
                .filter_map(|(idx, &deg)| {
                    if deg > 0 { Some(self.steps[idx].name.as_str().to_owned()) } else { None }
                })
                .collect();
            return Err(ConfigError::DependencyCycle(cyclic));
        }

        assert_eq!(ordered.len(), self.steps.len());
        Ok(ordered)
    }

    pub fn validate_dependencies_against(
        &self,
        external_targets: &std::collections::BTreeSet<String>,
    ) -> Result<(), ConfigError> {
        let step_names: std::collections::BTreeSet<&str> =
            self.steps.iter().map(|step| step.name.as_str()).collect();
        for step in &self.steps {
            for dep in &step.needs {
                if !step_names.contains(dep.as_str()) && !external_targets.contains(dep.as_str()) {
                    return Err(ConfigError::UnknownDependency {
                        step: step.name.as_str().to_owned(),
                        dependency: dep.as_str().to_owned(),
                    });
                }
            }
        }
        drop(self.topological_order()?);
        Ok(())
    }

    fn validate_artifact_downloads(&self) -> Result<(), ConfigError> {
        for step in &self.steps {
            for download in &step.download_artifacts {
                if !step.needs.contains(&download.from) {
                    return Err(ConfigError::InvalidArtifact {
                        step: step.name.as_str().to_owned(),
                        reason: "download_artifacts.from must reference a step listed in needs",
                    });
                }
                let uploads = self
                    .steps
                    .iter()
                    .find(|candidate| candidate.name == download.from)
                    .map_or(&[][..], |source| source.artifacts.as_slice());
                let reason = if uploads.is_empty() {
                    "download_artifacts.from must reference a ci.toml step that declares artifacts"
                } else if download.name.is_some()
                    && !uploads.iter().any(|upload| upload.name == download.name)
                {
                    "download_artifacts.name must match an artifact name on the source step"
                } else {
                    continue;
                };
                return Err(ConfigError::InvalidArtifact {
                    step: step.name.as_str().to_owned(),
                    reason,
                });
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn matching_steps(&self, context: &RunContext) -> Vec<&StepConfig> {
        let order = self.topological_order().unwrap_or_else(|_| (0..self.steps.len()).collect());
        order
            .into_iter()
            .filter_map(|index| {
                let step = &self.steps[index];
                if step.when.matches(context) { Some(step) } else { None }
            })
            .collect()
    }

    fn from_raw(raw: RawCiConfig) -> Result<Self, ConfigError> {
        if raw.steps.len() > MAX_STEPS {
            return Err(ConfigError::TooManySteps { count: raw.steps.len(), max: MAX_STEPS });
        }

        let nix = match raw.nix {
            Some(raw_nix) => parse_nix_config(raw_nix)?,
            None => NixConfig::default(),
        };
        let inputs = project_config::validate_dispatch_inputs(raw.inputs)
            .map_err(ConfigError::InvalidDispatchInput)?;

        let defaults = raw.defaults.map(RawStepLayer::from_defaults);
        if let Some(layer) = &defaults {
            check_layer_retry_conflict("defaults", layer)?;
        }
        let resolved_templates = resolve_all_templates(&raw.templates)?;

        let mut seen_steps = std::collections::BTreeSet::new();
        let mut group_members: std::collections::BTreeMap<StepName, Vec<StepName>> =
            std::collections::BTreeMap::new();
        let mut steps = Vec::with_capacity(raw.steps.len());

        for raw_step in raw.steps {
            let resolved_step = resolve_raw_step(raw_step, defaults.as_ref(), &resolved_templates)?;
            let expanded = expand_raw_step(resolved_step, steps.len())?;
            if let Some(group) = expanded.group {
                if group_members.contains_key(&group) {
                    return Err(ConfigError::DuplicateStepName(group.as_str().to_owned()));
                }
                let mut members = Vec::with_capacity(expanded.steps.len());
                for step in expanded.steps {
                    if !seen_steps.insert(step.name.clone()) {
                        return Err(ConfigError::DuplicateStepName(step.name.as_str().to_owned()));
                    }
                    members.push(step.name.clone());
                    steps.push(step);
                }
                group_members.insert(group, members);
            } else {
                for step in expanded.steps {
                    if !seen_steps.insert(step.name.clone()) {
                        return Err(ConfigError::DuplicateStepName(step.name.as_str().to_owned()));
                    }
                    steps.push(step);
                }
            }
            if steps.len() > MAX_STEPS {
                return Err(ConfigError::TooManySteps { count: steps.len(), max: MAX_STEPS });
            }
        }

        for group in group_members.keys() {
            if seen_steps.contains(group) {
                return Err(ConfigError::DuplicateStepName(group.as_str().to_owned()));
            }
        }

        for step in &mut steps {
            let raw_needs = std::mem::take(&mut step.needs);
            let mut resolved_needs = Vec::with_capacity(raw_needs.len());
            let mut seen_resolved = std::collections::BTreeSet::new();
            for dep in raw_needs {
                if let Some(members) = group_members.get(&dep) {
                    for member in members {
                        if *member == step.name {
                            return Err(ConfigError::SelfDependency(step.name.as_str().to_owned()));
                        }
                        if seen_resolved.insert(member.clone()) {
                            resolved_needs.push(member.clone());
                        }
                    }
                } else {
                    assert_ne!(dep, step.name, "parse_step_config rejects self dependencies");
                    if seen_resolved.insert(dep.clone()) {
                        resolved_needs.push(dep);
                    }
                }
            }
            step.needs = resolved_needs;
        }

        let config = Self { nix, inputs, steps };
        config.validate_artifact_downloads()?;
        if config.nix.enabled {
            drop(config.topological_order()?);
        } else {
            config.validate_dependencies_against(&std::collections::BTreeSet::new())?;
        }
        Ok(config)
    }
}

fn parse_branches(raw: &[String]) -> Result<Vec<BranchPattern>, ConfigError> {
    raw.iter().map(|pattern| BranchPattern::parse(pattern)).collect()
}

fn parse_nix_config(raw: RawNixConfig) -> Result<NixConfig, ConfigError> {
    if let Some(workers) = raw.eval_workers
        && workers.get() > crate::nix::MAX_EVAL_WORKERS
    {
        return Err(ConfigError::InvalidEvalLimit {
            field: "eval_workers",
            value: u32::from(workers.get()),
            reason: "exceeds maximum allowed eval workers",
        });
    }
    if let Some(mem_mib) = raw.max_memory_size_mib
        && mem_mib.get() < crate::nix::MIN_WORKER_MEMORY_MIB
    {
        return Err(ConfigError::InvalidEvalLimit {
            field: "max_memory_size_mib",
            value: mem_mib.get(),
            reason: "below minimum per-worker memory size",
        });
    }

    let mut systems = Vec::with_capacity(raw.systems.len());
    for system_str in raw.systems {
        let system = crate::NixSystem::from_nix_str(&system_str)
            .ok_or(ConfigError::InvalidArch(system_str))?;
        if !systems.contains(&system) {
            systems.push(system);
        }
    }

    let mut extra_outputs = Vec::with_capacity(raw.extra_outputs.len());
    for attr in raw.extra_outputs {
        extra_outputs.push(FlakeAttr::parse(&attr)?);
    }

    let mut rebuild_outputs = Vec::with_capacity(raw.rebuild_outputs.len());
    for attr in raw.rebuild_outputs {
        rebuild_outputs.push(FlakeAttr::parse(&attr)?);
    }

    if raw.timeout_secs.len() > MAX_NIX_TIMEOUTS {
        return Err(ConfigError::TooManyNixTimeouts {
            count: raw.timeout_secs.len(),
            max: MAX_NIX_TIMEOUTS,
        });
    }
    let mut timeout_secs = std::collections::BTreeMap::new();
    for (attr, secs) in raw.timeout_secs {
        let output = FlakeAttr::parse(&attr)?;
        let timeout = JobTimeout::try_from(secs).map_err(|_| ConfigError::InvalidNixTimeout {
            output: attr,
            secs,
            max_secs: MAX_JOB_TIMEOUT_SECS,
        })?;
        timeout_secs.insert(output, timeout);
    }

    let mut deploy_gate_exempt = std::collections::BTreeMap::new();
    for (attr, reason) in raw.deploy_gate_exempt {
        let reason = ExemptReason::parse(&attr, &reason)?;
        deploy_gate_exempt.insert(FlakeAttr::parse(&attr)?, reason);
    }

    if raw.when.len() > MAX_NIX_CONDITIONS {
        return Err(ConfigError::TooManyNixConditions {
            count: raw.when.len(),
            max: MAX_NIX_CONDITIONS,
        });
    }
    let mut when = std::collections::BTreeMap::new();
    for (attr, condition) in raw.when {
        let RawOutputCondition { branch, event, paths } = condition;
        let output = FlakeAttr::parse(&attr)?;
        let paths = match paths {
            Some(paths) => Some(PathFilter::parse(&format!("nix output {attr:?}"), &paths)?),
            None => None,
        };
        let condition = OutputCondition { branch: parse_branches(&branch)?, event, paths };
        when.insert(output, condition);
    }

    Ok(NixConfig {
        enabled: raw.enabled,
        systems,
        extra_outputs,
        rebuild_outputs,
        timeout_secs,
        deploy_gate_exempt,
        when,
        eval_workers: raw.eval_workers,
        max_memory_size_mib: raw.max_memory_size_mib,
    })
}

struct ExpandedRawStep {
    group: Option<StepName>,
    steps: Vec<StepConfig>,
}

type MatrixCombination<'a> = std::collections::BTreeMap<&'a str, &'a str>;

fn invalid_matrix(step: &str, reason: &'static str) -> ConfigError {
    ConfigError::InvalidMatrix { step: step.to_owned(), reason }
}

fn validate_matrix_key(step: &str, key: &str) -> Result<(), ConfigError> {
    if key.is_empty() || key.len() > MAX_IDENTIFIER_LEN {
        return Err(invalid_matrix(step, "matrix key must be 1..=128 characters"));
    }
    if matches!(key, "include" | "exclude") {
        return Err(invalid_matrix(
            step,
            "matrix key must not be reserved name 'include' or 'exclude'",
        ));
    }
    if !key.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_') {
        return Err(invalid_matrix(step, "matrix key must start with an ASCII letter or '_'"));
    }
    if !key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        return Err(invalid_matrix(
            step,
            "matrix key must contain only ASCII alphanumeric, '_', or '-' characters",
        ));
    }
    Ok(())
}

fn validate_matrix(step: &str, matrix: &RawStepMatrix) -> Result<(), ConfigError> {
    if matrix.dimensions.is_empty() && matrix.include.is_empty() {
        return Err(invalid_matrix(
            step,
            "matrix must define at least one dimension or include entry",
        ));
    }
    if matrix.dimensions.len() > MAX_MATRIX_DIMENSIONS {
        return Err(invalid_matrix(step, "matrix must define at most 16 dimensions"));
    }
    if matrix.include.len() > MAX_STEPS || matrix.exclude.len() > MAX_STEPS {
        return Err(invalid_matrix(
            step,
            "matrix include and exclude must each have at most 256 entries",
        ));
    }

    let mut combination_count: usize = 1;
    for (key, values) in &matrix.dimensions {
        validate_matrix_key(step, key)?;
        if values.is_empty() {
            return Err(invalid_matrix(step, "matrix dimension array must not be empty"));
        }
        combination_count = combination_count.saturating_mul(values.len());
    }
    if combination_count > MAX_MATRIX_COMBINATIONS {
        return Err(invalid_matrix(
            step,
            "matrix must have at most 4096 combinations before exclude is applied",
        ));
    }

    for rule in &matrix.exclude {
        if rule.is_empty() {
            return Err(invalid_matrix(step, "matrix exclude entry must not be empty"));
        }
        for (key, value) in rule {
            let Some(values) = matrix.dimensions.get(key) else {
                return Err(invalid_matrix(
                    step,
                    "matrix exclude key must reference a declared dimension",
                ));
            };
            if !values.contains(value) {
                return Err(invalid_matrix(
                    step,
                    "matrix exclude value must be listed in its dimension",
                ));
            }
        }
    }
    for entry in &matrix.include {
        if entry.is_empty() {
            return Err(invalid_matrix(step, "matrix include entry must not be empty"));
        }
        for key in entry.keys() {
            validate_matrix_key(step, key)?;
        }
    }
    Ok(())
}

fn expand_matrix_combinations<'a>(
    step: &str,
    matrix: &'a RawStepMatrix,
    existing_steps: usize,
) -> Result<Vec<MatrixCombination<'a>>, ConfigError> {
    assert!(existing_steps <= MAX_STEPS);
    validate_matrix(step, matrix)?;

    let mut combinations = Vec::new();
    if !matrix.dimensions.is_empty() {
        combinations.push(MatrixCombination::new());
    }
    for (key, values) in &matrix.dimensions {
        let mut next = Vec::with_capacity(combinations.len() * values.len());
        for combination in &combinations {
            for value in values {
                let mut candidate = combination.clone();
                candidate.insert(key.as_str(), value.as_str());
                next.push(candidate);
            }
        }
        combinations = next;
    }
    assert!(combinations.len() <= MAX_MATRIX_COMBINATIONS);

    combinations.retain(|combination| {
        !matrix.exclude.iter().any(|rule| {
            rule.iter().all(|(key, value)| combination.get(key.as_str()) == Some(&value.as_str()))
        })
    });
    let check_step_count = |combination_count: usize| {
        let count = existing_steps + combination_count;
        if count > MAX_STEPS {
            return Err(ConfigError::TooManySteps { count, max: MAX_STEPS });
        }
        Ok(())
    };
    check_step_count(combinations.len())?;

    let base_len = combinations.len();
    for entry in &matrix.include {
        let mut matched_any = false;
        for combination in &mut combinations[..base_len] {
            let matches_dimensions = entry
                .iter()
                .filter(|(key, _)| matrix.dimensions.contains_key(*key))
                .all(|(key, value)| combination.get(key.as_str()) == Some(&value.as_str()));
            if matches_dimensions {
                matched_any = true;
                combination.extend(entry.iter().map(|(key, value)| (key.as_str(), value.as_str())));
            }
        }
        if !matched_any {
            combinations
                .push(entry.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect());
            check_step_count(combinations.len())?;
        }
    }

    if combinations.is_empty() {
        return Err(invalid_matrix(step, "matrix expansion produced zero combinations"));
    }
    Ok(combinations)
}

fn interpolate_matrix_str(
    step: &str,
    input: &str,
    values: &MatrixCombination<'_>,
    bytes_remaining: &mut usize,
) -> Result<String, ConfigError> {
    let mut out = String::with_capacity(input.len());
    let mut append = |text: &str| {
        *bytes_remaining = bytes_remaining
            .checked_sub(text.len())
            .ok_or_else(|| invalid_matrix(step, "expanded step must be at most 256 KiB"))?;
        out.push_str(text);
        Ok::<(), ConfigError>(())
    };
    let mut rest = input;
    while let Some((literal, after_prefix)) = rest.split_once(MATRIX_PLACEHOLDER_PREFIX) {
        append(literal)?;
        let Some((key, after_placeholder)) = after_prefix.split_once('}') else {
            return Err(invalid_matrix(step, "unterminated {matrix.<key>} placeholder"));
        };
        let Some(value) = values.get(key) else {
            return Err(ConfigError::UnknownMatrixPlaceholder {
                step: step.to_owned(),
                placeholder: key.to_owned(),
            });
        };
        append(value)?;
        rest = after_placeholder;
    }
    append(rest)?;
    Ok(out)
}

fn matrix_step_name(
    group: &StepName,
    matrix: &RawStepMatrix,
    combination: &MatrixCombination<'_>,
) -> String {
    let mut segments = vec![group.as_str()];
    segments
        .extend(matrix.dimensions.keys().filter_map(|key| combination.get(key.as_str()).copied()));
    if segments.len() == 1 {
        segments.extend(combination.values().copied());
    }
    assert!(segments.len() > 1, "a matrix combination always has a value");
    segments.join("/")
}

fn expand_raw_step(
    mut raw: RawStepConfig,
    existing_steps: usize,
) -> Result<ExpandedRawStep, ConfigError> {
    let Some(matrix) = raw.matrix.take() else {
        let step = parse_step_config(raw, None)?;
        return Ok(ExpandedRawStep { group: None, steps: vec![step] });
    };

    let group = if raw.name.contains(MATRIX_PLACEHOLDER_PREFIX) {
        None
    } else {
        Some(StepName::parse(&raw.name)?)
    };
    let combinations = expand_matrix_combinations(&raw.name, &matrix, existing_steps)?;
    let mut steps = Vec::with_capacity(combinations.len());
    for combination in &combinations {
        let mut bytes_remaining = MAX_CONFIG_BYTES;
        let name = match &group {
            Some(group) => matrix_step_name(group, &matrix, combination),
            None => {
                interpolate_matrix_str(&raw.name, &raw.name, combination, &mut bytes_remaining)?
            },
        };
        let mut step = raw.clone();
        for template in step.templates_mut() {
            *template = interpolate_matrix_str(&name, template, combination, &mut bytes_remaining)?;
        }
        step.name = name;
        steps.push(parse_step_config(step, group.clone())?);
    }
    assert_eq!(steps.len(), combinations.len());

    Ok(ExpandedRawStep { group, steps })
}

fn parse_when_schedule(
    step: &str,
    event: Vec<TriggerEvent>,
    schedule: Option<Vec<String>>,
) -> Result<(Vec<TriggerEvent>, Vec<String>), ConfigError> {
    let Some(schedule) = schedule else {
        return Ok((event, Vec::new()));
    };
    let invalid = |reason| ConfigError::InvalidWhenSchedule { step: step.to_owned(), reason };
    if schedule.is_empty() || schedule.len() > project_config::TRIGGER_SCHEDULES_MAX {
        return Err(invalid("must list 1..=16 schedule names"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for name in &schedule {
        if !seen.insert(name.as_str()) {
            return Err(ConfigError::DuplicateWhenSchedule {
                step: step.to_owned(),
                schedule: name.clone(),
            });
        }
    }
    if event.is_empty() {
        return Ok((vec![TriggerEvent::Schedule], schedule));
    }
    if !event.contains(&TriggerEvent::Schedule) {
        return Err(invalid("needs \"schedule\" in when.event, or no when.event"));
    }
    Ok((event, schedule))
}

fn parse_step_config(
    raw: RawStepConfig,
    group: Option<StepName>,
) -> Result<StepConfig, ConfigError> {
    let name = StepName::parse(&raw.name)?;

    let raw_needs = raw.needs.unwrap_or_default();
    let mut needs = Vec::with_capacity(raw_needs.len());
    let mut seen_needs = std::collections::BTreeSet::new();
    for raw_need in raw_needs {
        let need = StepName::parse(&raw_need)?;
        if need == name {
            return Err(ConfigError::SelfDependency(name.as_str().to_owned()));
        }
        if !seen_needs.insert(need.clone()) {
            return Err(ConfigError::DuplicateDependency {
                step: name.as_str().to_owned(),
                dependency: need.as_str().to_owned(),
            });
        }
        needs.push(need);
    }

    let when = match raw.when {
        Some(raw_when) => {
            let branch = parse_branches(raw_when.branch.as_deref().unwrap_or_default())?;
            let paths = match raw_when.paths {
                Some(paths) => {
                    Some(PathFilter::parse(&format!("step {:?}", name.as_str()), &paths)?)
                },
                None => None,
            };
            let (event, schedule) = parse_when_schedule(
                name.as_str(),
                raw_when.event.unwrap_or_default(),
                raw_when.schedule,
            )?;
            StepCondition {
                branch,
                event,
                status: raw_when.status.unwrap_or_default(),
                paths,
                schedule,
            }
        },
        None => StepCondition::default(),
    };

    let arch = match raw.arch {
        Some(raw_arch) => Some(StepArch::parse(&raw_arch)?),
        None => None,
    };

    let raw_labels = raw.labels.unwrap_or_default();
    let mut labels = Vec::with_capacity(raw_labels.len());
    let mut seen_labels = std::collections::BTreeSet::new();
    for raw_label in raw_labels {
        let label = Label::parse(&raw_label)?;
        if !seen_labels.insert(label.clone()) {
            return Err(ConfigError::DuplicateLabel {
                step: name.as_str().to_owned(),
                label: label.as_str().to_owned(),
            });
        }
        labels.push(label);
    }

    let timeout = match raw.timeout_secs {
        Some(secs) => JobTimeout::try_from(secs).map_err(|_| ConfigError::InvalidTimeout {
            step: name.as_str().to_owned(),
            secs,
            max_secs: MAX_JOB_TIMEOUT_SECS,
        })?,
        None => JobTimeout::DEFAULT_STEP,
    };

    let max_attempts = match (raw.max_attempts, raw.retries) {
        (Some(_), Some(_)) => {
            return Err(ConfigError::ConflictingRetries { step: name.as_str().to_owned() });
        },
        (Some(attempts), None) => StepMaxAttempts::from_u32(name.as_str(), attempts)?,
        (None, Some(retries @ 1..=3)) => StepMaxAttempts { total: retries + 1, delayed: true },
        (None, Some(retries @ 4..)) => {
            return Err(ConfigError::InvalidRetries { step: name.as_str().to_owned(), retries });
        },
        (None, None | Some(0)) => StepMaxAttempts::default(),
    };
    let implied_safe = match raw.retries {
        Some(retries) => Some(retries > 0),
        None => (max_attempts.get() > 1).then_some(true),
    };
    if let (Some(safe), Some(implied)) = (raw.safe_to_retry, implied_safe)
        && safe != implied
    {
        return Err(ConfigError::ConflictingSafeToRetry { step: name.as_str().to_owned(), safe });
    }
    let safe_to_retry = raw.safe_to_retry.or(implied_safe);

    let mut env = std::collections::BTreeMap::new();
    for (k, v) in raw.env {
        let key = EnvKey::parse(&k)?;
        env.insert(key, v);
    }

    let raw_secrets = raw.secrets.unwrap_or_default();
    let mut secrets = Vec::with_capacity(raw_secrets.len());
    let mut seen_secrets = std::collections::BTreeSet::new();
    for raw_secret in raw_secrets {
        let secret = SecretName::parse(&raw_secret)?;
        if !seen_secrets.insert(secret.clone()) {
            return Err(ConfigError::DuplicateSecret {
                step: name.as_str().to_owned(),
                secret: secret.as_str().to_owned(),
            });
        }
        if env.keys().any(|env_key| env_key.as_str() == secret.as_str()) {
            return Err(ConfigError::SecretCollidesWithEnv {
                step: name.as_str().to_owned(),
                name: secret.as_str().to_owned(),
            });
        }
        secrets.push(secret);
    }

    let prepare = env
        .iter()
        .find(|(key, _)| key.as_str() == PREPARE_ENV_KEY)
        .map(|(_, command)| PrepareCommand::parse(&name, command, &secrets))
        .transpose()?;

    let deploy_gate_exempt = match raw.deploy_gate_exempt {
        Some(reason) => Some(ExemptReason::parse(name.as_str(), &reason)?),
        None => None,
    };

    let action = parse_step_action(name.as_str(), raw.command, raw.nix_run, raw.nix_shell)?;
    let sandbox = parse_sandbox(name.as_str(), raw.sandbox)?;
    let working_directory = match raw.working_directory {
        Some(raw_dir) => Some(WorkingDirectory::parse(name.as_str(), &raw_dir)?),
        None => None,
    };
    let shell = match raw.shell {
        Some(raw_shell) => {
            let parsed = StepShell::parse(name.as_str(), &raw_shell)?;
            let supports_shell = matches!(
                &action,
                StepAction::Command(CommandSpec::Shell(_))
                    | StepAction::NixShell(NixShellSpec { command: CommandSpec::Shell(_), .. })
            );
            if supports_shell {
                Some(parsed)
            } else if raw.shell_from_defaults_only {
                None
            } else {
                return Err(ConfigError::InvalidShell {
                    step: name.as_str().to_owned(),
                    value: raw_shell,
                    reason: "shell can only be used with string shell commands",
                });
            }
        },
        None => None,
    };
    let raw_junit = match raw.junit_reports {
        Some(RawJunitReports::Single(single)) => vec![single],
        Some(RawJunitReports::Multiple(multiple)) => multiple,
        None => Vec::new(),
    };
    if raw_junit.len() > MAX_JUNIT_REPORT_PATTERNS {
        return Err(ConfigError::TooManyJunitReports {
            step: name.as_str().to_owned(),
            count: raw_junit.len(),
            max: MAX_JUNIT_REPORT_PATTERNS,
        });
    }
    let mut junit_reports = Vec::with_capacity(raw_junit.len());
    let mut seen_junit = std::collections::BTreeSet::new();
    for raw_pattern in raw_junit {
        let pattern = JunitReportPattern::parse(name.as_str(), &raw_pattern)?;
        if !seen_junit.insert(pattern.clone()) {
            return Err(ConfigError::DuplicateJunitReport {
                step: name.as_str().to_owned(),
                pattern: pattern.as_str().to_owned(),
            });
        }
        junit_reports.push(pattern);
    }
    let artifacts = parse_step_artifacts(name.as_str(), raw.artifacts)?;
    let download_artifacts = parse_step_download_artifacts(name.as_str(), raw.download_artifacts)?;

    Ok(StepConfig {
        name,
        group,
        needs,
        when,
        arch,
        labels,
        timeout,
        max_attempts,
        safe_to_retry,
        allow_failure: raw.allow_failure.unwrap_or(false),
        deploy_gate_exempt,
        env,
        secrets,
        prepare,
        action,
        sandbox,
        working_directory,
        shell,
        junit_reports,
        artifacts,
        download_artifacts,
    })
}

fn validate_relative_workspace_path(
    step: &str,
    raw: &str,
    allow_glob: bool,
) -> Result<String, ConfigError> {
    if !allow_glob && raw.contains(['*', '?']) {
        return Err(ConfigError::InvalidArtifact {
            step: step.to_owned(),
            reason: "target extraction path must not contain glob wildcards",
        });
    }
    let trimmed = raw.trim_end_matches('/');
    crate::step_artifacts::check_relative_path(trimmed)
        .map_err(|reason| ConfigError::InvalidArtifact { step: step.to_owned(), reason })?;
    Ok(trimmed.to_owned())
}

fn parse_step_artifacts(
    step: &str,
    raw: Option<RawStepArtifacts>,
) -> Result<Vec<ArtifactUploadSpec>, ConfigError> {
    let items = match raw {
        None => return Ok(Vec::new()),
        Some(RawStepArtifacts::Paths(paths)) => {
            vec![RawArtifactUpload { name: None, paths, when: StepWhenStatus::OnSuccess }]
        },
        Some(RawStepArtifacts::Single(item)) => vec![item],
        Some(RawStepArtifacts::Multiple(items)) => items,
    };
    if items.len() > MAX_STEP_ARTIFACTS {
        return Err(ConfigError::InvalidArtifact {
            step: step.to_owned(),
            reason: "too many artifact upload definitions on step (maximum 64)",
        });
    }
    let mut parsed = Vec::with_capacity(items.len());
    let mut seen_names = std::collections::BTreeSet::new();
    for item in items {
        if item.paths.is_empty() || item.paths.len() > MAX_ARTIFACT_PATHS {
            return Err(ConfigError::InvalidArtifact {
                step: step.to_owned(),
                reason: "artifact upload must declare 1..=64 paths",
            });
        }
        let name = match item.name {
            Some(raw_name) => {
                let parsed_name = ArtifactName::parse(step, &raw_name)?;
                if !seen_names.insert(parsed_name.clone()) {
                    return Err(ConfigError::InvalidArtifact {
                        step: step.to_owned(),
                        reason: "duplicate artifact name on step",
                    });
                }
                Some(parsed_name)
            },
            None => None,
        };
        let mut paths = Vec::with_capacity(item.paths.len());
        for raw_path in item.paths {
            paths.push(ArtifactPathPattern::parse(step, &raw_path)?);
        }
        parsed.push(ArtifactUploadSpec { name, paths, when: item.when });
    }
    Ok(parsed)
}

fn parse_step_download_artifacts(
    step: &str,
    raw: Vec<RawArtifactDownload>,
) -> Result<Vec<ArtifactDownloadSpec>, ConfigError> {
    if raw.len() > MAX_STEP_ARTIFACT_DOWNLOADS {
        return Err(ConfigError::InvalidArtifact {
            step: step.to_owned(),
            reason: "too many download_artifacts entries on step (maximum 64)",
        });
    }
    let mut parsed = Vec::with_capacity(raw.len());
    for item in raw {
        let from = StepName::parse(&item.from)?;
        let name = match item.name {
            Some(raw_name) => Some(ArtifactName::parse(step, &raw_name)?),
            None => None,
        };
        let path = match item.path {
            Some(raw_path) => Some(ArtifactTargetPath::parse(step, &raw_path)?),
            None => None,
        };
        parsed.push(ArtifactDownloadSpec { from, name, path });
    }
    Ok(parsed)
}

fn parse_step_action(
    step: &str,
    command: Option<RawCommand>,
    nix_run: Option<RawNixRun>,
    nix_shell: Option<RawNixShell>,
) -> Result<StepAction, ConfigError> {
    match (command, nix_run, nix_shell) {
        (Some(raw_cmd), None, None) => Ok(StepAction::Command(parse_command_spec(step, raw_cmd)?)),
        (None, Some(raw_run), None) => Ok(StepAction::NixRun(parse_nix_run_spec(step, raw_run)?)),
        (None, None, Some(raw_shell)) => {
            Ok(StepAction::NixShell(parse_nix_shell_spec(step, raw_shell)?))
        },
        (None, None, None) => Err(ConfigError::InvalidAction {
            step: step.to_owned(),
            reason: "must specify exactly one of command, nix_run, or nix_shell",
        }),
        _ => Err(ConfigError::InvalidAction {
            step: step.to_owned(),
            reason: "command, nix_run, and nix_shell are mutually exclusive",
        }),
    }
}

fn parse_command_spec(step: &str, raw: RawCommand) -> Result<CommandSpec, ConfigError> {
    match raw {
        RawCommand::Shell(script) => {
            if script.trim().is_empty() {
                return Err(ConfigError::InvalidAction {
                    step: step.to_owned(),
                    reason: "command string must not be empty",
                });
            }
            Ok(CommandSpec::Shell(script))
        },
        RawCommand::Argv(argv) => {
            let mut iter = argv.into_iter();
            let Some(program) = iter.next() else {
                return Err(ConfigError::InvalidAction {
                    step: step.to_owned(),
                    reason: "command argv must start with a non-empty executable",
                });
            };
            if program.trim().is_empty() {
                return Err(ConfigError::InvalidAction {
                    step: step.to_owned(),
                    reason: "command argv must start with a non-empty executable",
                });
            }
            Ok(CommandSpec::Argv { program, args: iter.collect() })
        },
    }
}

fn parse_nix_run_spec(step: &str, raw: RawNixRun) -> Result<NixRunSpec, ConfigError> {
    match raw {
        RawNixRun::Inline(inline) => {
            let trimmed = inline.trim();
            if trimmed.is_empty() {
                return Err(ConfigError::InvalidAction {
                    step: step.to_owned(),
                    reason: "nix_run string must not be empty",
                });
            }
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let Some((&first, rest)) = parts.split_first() else {
                return Err(ConfigError::InvalidAction {
                    step: step.to_owned(),
                    reason: "nix_run string must contain an installable",
                });
            };
            let installable = FlakeInstallable::parse(first)?;
            let args = match rest.split_first() {
                Some((&"--", tail)) => tail.iter().map(|s| (*s).to_owned()).collect(),
                Some(_) => rest.iter().map(|s| (*s).to_owned()).collect(),
                None => Vec::new(),
            };
            Ok(NixRunSpec { installable, args })
        },
        RawNixRun::Structured(table) => {
            let installable = FlakeInstallable::parse(&table.installable)?;
            Ok(NixRunSpec { installable, args: table.args })
        },
    }
}

fn parse_nix_shell_spec(step: &str, raw: RawNixShell) -> Result<NixShellSpec, ConfigError> {
    match raw {
        RawNixShell::Command(script) => Ok(NixShellSpec {
            environment: NixShellEnvironment::DefaultDevShell,
            command: parse_command_spec(step, RawCommand::Shell(script))?,
        }),
        RawNixShell::Structured(table) => {
            if !table.packages.is_empty() && table.dev_shell.is_some() {
                return Err(ConfigError::InvalidAction {
                    step: step.to_owned(),
                    reason: "nix_shell cannot set both packages and dev_shell",
                });
            }
            let environment = if !table.packages.is_empty() {
                let mut iter = table.packages.into_iter();
                let Some(first_raw) = iter.next() else {
                    return Err(ConfigError::InvalidAction {
                        step: step.to_owned(),
                        reason: "nix_shell packages must not be empty",
                    });
                };
                let first = FlakeInstallable::parse(&first_raw)?;
                let mut rest = Vec::with_capacity(iter.len());
                for package in iter {
                    rest.push(FlakeInstallable::parse(&package)?);
                }
                NixShellEnvironment::Packages { first, rest }
            } else if let Some(dev_shell) = table.dev_shell {
                NixShellEnvironment::DevShell(FlakeInstallable::parse(&dev_shell)?)
            } else {
                NixShellEnvironment::DefaultDevShell
            };
            let command = parse_command_spec(step, table.command)?;
            Ok(NixShellSpec { environment, command })
        },
    }
}

fn parse_sandbox(step: &str, raw: Option<RawSandbox>) -> Result<SandboxMode, ConfigError> {
    let Some(raw) = raw else {
        return Ok(SandboxMode::Default);
    };
    match raw {
        RawSandbox::Mode(mode) => match mode.as_str() {
            "default" => Ok(SandboxMode::Default),
            "network_none" | "offline" => Ok(SandboxMode::NetworkNone),
            "read_only" => Ok(SandboxMode::ReadOnly),
            _ => Err(ConfigError::InvalidSandbox {
                step: step.to_owned(),
                reason: "expected one of default, network_none, offline, or read_only",
            }),
        },
        RawSandbox::Container(container) => {
            if container.mode != "container" {
                return Err(ConfigError::InvalidSandbox {
                    step: step.to_owned(),
                    reason: "structured sandbox table requires mode = \"container\"",
                });
            }
            let image = container.image.trim();
            if image.is_empty()
                || image.starts_with('-')
                || image.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
            {
                return Err(ConfigError::InvalidSandbox {
                    step: step.to_owned(),
                    reason: "container sandbox requires a valid non-empty image reference",
                });
            }
            Ok(SandboxMode::Container(ContainerSandbox {
                image: image.to_owned(),
                network: container.network,
                read_only_workspace: container.read_only_workspace,
            }))
        },
    }
}

const fn default_true() -> bool {
    true
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCiConfig {
    nix: Option<RawNixConfig>,
    #[serde(default)]
    inputs: std::collections::BTreeMap<String, project_config::RawDispatchInput>,
    defaults: Option<RawDefaultsConfig>,
    #[serde(default)]
    templates: std::collections::BTreeMap<String, RawTemplateConfig>,
    #[serde(default)]
    steps: Vec<RawStepConfig>,
}

#[derive(Clone, serde::Deserialize)]
#[serde(untagged)]
enum RawExtends {
    Single(String),
    Multiple(Vec<String>),
}

impl RawExtends {
    fn as_slice(&self) -> &[String] {
        match self {
            Self::Single(name) => std::slice::from_ref(name),
            Self::Multiple(names) => names,
        }
    }
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDefaultsConfig {
    needs: Option<Vec<String>>,
    when: Option<RawStepCondition>,
    arch: Option<String>,
    labels: Option<Vec<String>>,
    timeout_secs: Option<u32>,
    max_attempts: Option<u32>,
    retries: Option<u32>,
    safe_to_retry: Option<bool>,
    allow_failure: Option<bool>,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
    secrets: Option<Vec<String>>,
    sandbox: Option<RawSandbox>,
    working_directory: Option<String>,
    shell: Option<String>,
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTemplateConfig {
    extends: Option<RawExtends>,
    needs: Option<Vec<String>>,
    when: Option<RawStepCondition>,
    arch: Option<String>,
    labels: Option<Vec<String>>,
    timeout_secs: Option<u32>,
    max_attempts: Option<u32>,
    retries: Option<u32>,
    safe_to_retry: Option<bool>,
    allow_failure: Option<bool>,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
    secrets: Option<Vec<String>>,
    sandbox: Option<RawSandbox>,
    working_directory: Option<String>,
    shell: Option<String>,
}

#[derive(Clone, Default)]
struct RawStepLayer {
    needs: Option<Vec<String>>,
    when: Option<RawStepCondition>,
    arch: Option<String>,
    labels: Option<Vec<String>>,
    timeout_secs: Option<u32>,
    max_attempts: Option<u32>,
    retries: Option<u32>,
    safe_to_retry: Option<bool>,
    allow_failure: Option<bool>,
    env: std::collections::BTreeMap<String, String>,
    secrets: Option<Vec<String>>,
    sandbox: Option<RawSandbox>,
    working_directory: Option<String>,
    shell: Option<String>,
}

impl RawStepLayer {
    fn from_defaults(raw: RawDefaultsConfig) -> Self {
        Self {
            needs: raw.needs,
            when: raw.when,
            arch: raw.arch,
            labels: raw.labels,
            timeout_secs: raw.timeout_secs,
            max_attempts: raw.max_attempts,
            retries: raw.retries,
            safe_to_retry: raw.safe_to_retry,
            allow_failure: raw.allow_failure,
            env: raw.env,
            secrets: raw.secrets,
            sandbox: raw.sandbox,
            working_directory: raw.working_directory,
            shell: raw.shell,
        }
    }

    fn from_template(raw: &RawTemplateConfig) -> Self {
        Self {
            needs: raw.needs.clone(),
            when: raw.when.clone(),
            arch: raw.arch.clone(),
            labels: raw.labels.clone(),
            timeout_secs: raw.timeout_secs,
            max_attempts: raw.max_attempts,
            retries: raw.retries,
            safe_to_retry: raw.safe_to_retry,
            allow_failure: raw.allow_failure,
            env: raw.env.clone(),
            secrets: raw.secrets.clone(),
            sandbox: raw.sandbox.clone(),
            working_directory: raw.working_directory.clone(),
            shell: raw.shell.clone(),
        }
    }

    fn apply_layer(&mut self, layer: &Self) {
        merge_optional_list(&mut self.needs, layer.needs.as_deref());
        merge_when(&mut self.when, layer.when.as_ref());
        if let Some(arch) = &layer.arch {
            self.arch = Some(arch.clone());
        }
        merge_optional_list(&mut self.labels, layer.labels.as_deref());
        if let Some(timeout_secs) = layer.timeout_secs {
            self.timeout_secs = Some(timeout_secs);
        }
        merge_retries(&mut self.max_attempts, &mut self.retries, layer.max_attempts, layer.retries);
        if let Some(safe_to_retry) = layer.safe_to_retry {
            self.safe_to_retry = Some(safe_to_retry);
        }
        if let Some(allow_failure) = layer.allow_failure {
            self.allow_failure = Some(allow_failure);
        }
        for (key, value) in &layer.env {
            self.env.insert(key.clone(), value.clone());
        }
        merge_optional_list(&mut self.secrets, layer.secrets.as_deref());
        if let Some(sandbox) = &layer.sandbox {
            self.sandbox = Some(sandbox.clone());
        }
        if let Some(working_directory) = &layer.working_directory {
            self.working_directory = Some(working_directory.clone());
        }
        if let Some(shell) = &layer.shell {
            self.shell = Some(shell.clone());
        }
    }
}

fn check_layer_retry_conflict(owner: &str, layer: &RawStepLayer) -> Result<(), ConfigError> {
    if layer.max_attempts.is_some() && layer.retries.is_some() {
        return Err(ConfigError::ConflictingRetries { step: owner.to_owned() });
    }
    Ok(())
}

fn merge_optional_list(target: &mut Option<Vec<String>>, layer: Option<&[String]>) {
    let Some(items) = layer else {
        return;
    };
    if items.is_empty() {
        *target = Some(Vec::new());
        return;
    }
    let out = target.get_or_insert_with(Vec::new);
    let existing: std::collections::BTreeSet<String> = out.iter().cloned().collect();
    for item in items {
        if !existing.contains(item) {
            out.push(item.clone());
        }
    }
}

fn merge_when(target: &mut Option<RawStepCondition>, layer: Option<&RawStepCondition>) {
    let Some(incoming) = layer else {
        return;
    };
    let current = target.get_or_insert_with(RawStepCondition::default);
    if let Some(branch) = &incoming.branch {
        current.branch = Some(branch.clone());
    }
    if let Some(event) = &incoming.event {
        current.event = Some(event.clone());
    }
    if let Some(status) = incoming.status {
        current.status = Some(status);
    }
    if let Some(paths) = &incoming.paths {
        current.paths = Some(paths.clone());
    }
    if let Some(schedule) = &incoming.schedule {
        current.schedule = Some(schedule.clone());
    }
}

fn merge_retries(
    target_max_attempts: &mut Option<u32>,
    target_retries: &mut Option<u32>,
    layer_max_attempts: Option<u32>,
    layer_retries: Option<u32>,
) {
    match (layer_max_attempts, layer_retries) {
        (Some(attempts), Some(retries)) => {
            *target_max_attempts = Some(attempts);
            *target_retries = Some(retries);
        },
        (Some(attempts), None) => {
            *target_max_attempts = Some(attempts);
            *target_retries = None;
        },
        (None, Some(retries)) => {
            *target_retries = Some(retries);
            *target_max_attempts = None;
        },
        (None, None) => {},
    }
}

struct ResolvedTemplate {
    layer: RawStepLayer,
    max_depth: usize,
}

fn resolve_all_templates(
    templates: &std::collections::BTreeMap<String, RawTemplateConfig>,
) -> Result<std::collections::BTreeMap<String, ResolvedTemplate>, ConfigError> {
    let mut resolved = std::collections::BTreeMap::new();
    for name in templates.keys() {
        if !resolved.contains_key(name) {
            let mut stack = Vec::new();
            let depth = resolve_template_recursive(name, templates, &mut resolved, &mut stack)?;
            assert!(depth <= MAX_TEMPLATE_DEPTH);
        }
    }
    Ok(resolved)
}

fn resolve_template_recursive<'a>(
    name: &'a str,
    templates: &'a std::collections::BTreeMap<String, RawTemplateConfig>,
    resolved: &mut std::collections::BTreeMap<String, ResolvedTemplate>,
    stack: &mut Vec<&'a str>,
) -> Result<usize, ConfigError> {
    if let Some(pos) = stack.iter().position(|active| *active == name) {
        let mut cycle: Vec<String> = stack[pos..].iter().map(|s| (*s).to_owned()).collect();
        cycle.push(name.to_owned());
        return Err(ConfigError::TemplateCycle(cycle));
    }
    if let Some(cached) = resolved.get(name) {
        if stack.len() + cached.max_depth > MAX_TEMPLATE_DEPTH {
            let owner = format!("template {:?}", stack.first().copied().unwrap_or(name));
            return Err(ConfigError::TemplateDepthExceeded {
                owner,
                max_depth: MAX_TEMPLATE_DEPTH,
            });
        }
        return Ok(cached.max_depth);
    }
    if stack.len() >= MAX_TEMPLATE_DEPTH {
        let owner = format!("template {:?}", stack.first().copied().unwrap_or(name));
        return Err(ConfigError::TemplateDepthExceeded { owner, max_depth: MAX_TEMPLATE_DEPTH });
    }

    let Some(raw_template) = templates.get(name) else {
        let owner = format!("template {:?}", stack.last().copied().unwrap_or(name));
        return Err(ConfigError::UnknownTemplate { owner, template: name.to_owned() });
    };

    let own_layer = RawStepLayer::from_template(raw_template);
    check_layer_retry_conflict(&format!("template {name:?}"), &own_layer)?;

    stack.push(name);
    let mut merged = RawStepLayer::default();
    let mut deepest_parent = 0usize;
    if let Some(extends) = &raw_template.extends {
        for parent in extends.as_slice() {
            let Some((parent_key, _)) = templates.get_key_value(parent.as_str()) else {
                return Err(ConfigError::UnknownTemplate {
                    owner: format!("template {name:?}"),
                    template: parent.clone(),
                });
            };
            let parent_depth =
                resolve_template_recursive(parent_key.as_str(), templates, resolved, stack)?;
            deepest_parent = deepest_parent.max(parent_depth);
            if let Some(parent_resolved) = resolved.get(parent_key.as_str()) {
                merged.apply_layer(&parent_resolved.layer);
            }
        }
    }
    assert_eq!(stack.pop(), Some(name));

    let total_depth = deepest_parent + 1;
    if total_depth > MAX_TEMPLATE_DEPTH {
        return Err(ConfigError::TemplateDepthExceeded {
            owner: format!("template {name:?}"),
            max_depth: MAX_TEMPLATE_DEPTH,
        });
    }
    merged.apply_layer(&own_layer);
    resolved.insert(name.to_owned(), ResolvedTemplate { layer: merged, max_depth: total_depth });
    Ok(total_depth)
}

fn resolve_raw_step(
    mut step: RawStepConfig,
    defaults: Option<&RawStepLayer>,
    templates: &std::collections::BTreeMap<String, ResolvedTemplate>,
) -> Result<RawStepConfig, ConfigError> {
    let mut merged = RawStepLayer::default();
    let mut shell_from_defaults_only = false;
    if let Some(defaults_layer) = defaults {
        merged.apply_layer(defaults_layer);
        if defaults_layer.shell.is_some() {
            shell_from_defaults_only = true;
        }
    }

    if let Some(extends) = step.extends.take() {
        for template_name in extends.as_slice() {
            let Some(template) = templates.get(template_name.as_str()) else {
                return Err(ConfigError::UnknownTemplate {
                    owner: format!("step {:?}", step.name),
                    template: template_name.clone(),
                });
            };
            if template.max_depth > MAX_TEMPLATE_DEPTH {
                return Err(ConfigError::TemplateDepthExceeded {
                    owner: format!("step {:?}", step.name),
                    max_depth: MAX_TEMPLATE_DEPTH,
                });
            }
            if template.layer.shell.is_some() {
                shell_from_defaults_only = false;
            }
            merged.apply_layer(&template.layer);
        }
    }

    if step.shell.is_some() {
        shell_from_defaults_only = false;
    }

    let step_layer = RawStepLayer {
        needs: step.needs.take(),
        when: step.when.take(),
        arch: step.arch.take(),
        labels: step.labels.take(),
        timeout_secs: step.timeout_secs.take(),
        max_attempts: step.max_attempts.take(),
        retries: step.retries.take(),
        safe_to_retry: step.safe_to_retry.take(),
        allow_failure: step.allow_failure.take(),
        env: std::mem::take(&mut step.env),
        secrets: step.secrets.take(),
        sandbox: step.sandbox.take(),
        working_directory: step.working_directory.take(),
        shell: step.shell.take(),
    };
    merged.apply_layer(&step_layer);

    step.needs = merged.needs;
    step.when = merged.when;
    step.arch = merged.arch;
    step.labels = merged.labels;
    step.timeout_secs = merged.timeout_secs;
    step.max_attempts = merged.max_attempts;
    step.retries = merged.retries;
    step.safe_to_retry = merged.safe_to_retry;
    step.allow_failure = merged.allow_failure;
    step.env = merged.env;
    step.secrets = merged.secrets;
    step.sandbox = merged.sandbox;
    step.working_directory = merged.working_directory;
    step.shell = merged.shell;
    step.shell_from_defaults_only = shell_from_defaults_only;
    Ok(step)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNixConfig {
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    systems: Vec<String>,
    #[serde(default)]
    extra_outputs: Vec<String>,
    #[serde(default)]
    rebuild_outputs: Vec<String>,
    #[serde(default)]
    timeout_secs: std::collections::BTreeMap<String, u32>,
    #[serde(default)]
    deploy_gate_exempt: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    when: std::collections::BTreeMap<String, RawOutputCondition>,
    eval_workers: Option<std::num::NonZeroU16>,
    max_memory_size_mib: Option<std::num::NonZeroU32>,
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStepConfig {
    name: String,
    extends: Option<RawExtends>,
    needs: Option<Vec<String>>,
    when: Option<RawStepCondition>,
    arch: Option<String>,
    labels: Option<Vec<String>>,
    timeout_secs: Option<u32>,
    max_attempts: Option<u32>,
    retries: Option<u32>,
    safe_to_retry: Option<bool>,
    allow_failure: Option<bool>,
    deploy_gate_exempt: Option<String>,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
    secrets: Option<Vec<String>>,
    command: Option<RawCommand>,
    nix_run: Option<RawNixRun>,
    nix_shell: Option<RawNixShell>,
    sandbox: Option<RawSandbox>,
    working_directory: Option<String>,
    shell: Option<String>,
    matrix: Option<RawStepMatrix>,
    junit_reports: Option<RawJunitReports>,
    artifacts: Option<RawStepArtifacts>,
    #[serde(default)]
    download_artifacts: Vec<RawArtifactDownload>,
    #[serde(skip)]
    shell_from_defaults_only: bool,
}

impl RawStepConfig {
    fn templates_mut(&mut self) -> Vec<&mut String> {
        let Self {
            name: _,
            extends: _,
            needs,
            when,
            arch,
            labels,
            timeout_secs: _,
            max_attempts: _,
            retries: _,
            safe_to_retry: _,
            allow_failure: _,
            deploy_gate_exempt: _,
            env,
            secrets: _,
            command,
            nix_run,
            nix_shell,
            sandbox,
            working_directory,
            shell,
            matrix: _,
            junit_reports,
            artifacts,
            download_artifacts,
            shell_from_defaults_only: _,
        } = self;

        let mut templates = Vec::new();
        templates.extend(needs.iter_mut().flatten());
        if let Some(RawStepCondition { branch, event: _, status: _, paths, schedule }) = when {
            templates.extend(branch.iter_mut().flatten());
            templates.extend(paths.iter_mut().flatten());
            templates.extend(schedule.iter_mut().flatten());
        }
        templates.extend(arch);
        templates.extend(labels.iter_mut().flatten());
        templates.extend(env.values_mut());
        if let Some(command) = command {
            templates.extend(command.templates_mut());
        }
        match nix_run {
            Some(RawNixRun::Inline(inline)) => templates.push(inline),
            Some(RawNixRun::Structured(RawNixRunTable { installable, args })) => {
                templates.push(installable);
                templates.extend(args);
            },
            None => {},
        }
        match nix_shell {
            Some(RawNixShell::Command(script)) => templates.push(script),
            Some(RawNixShell::Structured(RawNixShellTable { packages, dev_shell, command })) => {
                templates.extend(packages);
                templates.extend(dev_shell);
                templates.extend(command.templates_mut());
            },
            None => {},
        }
        if let Some(RawSandbox::Container(RawContainerSandbox {
            mode: _,
            image,
            network: _,
            read_only_workspace: _,
        })) = sandbox
        {
            templates.push(image);
        }
        templates.extend(working_directory);
        templates.extend(shell);
        match junit_reports {
            Some(RawJunitReports::Single(pattern)) => templates.push(pattern),
            Some(RawJunitReports::Multiple(patterns)) => templates.extend(patterns),
            None => {},
        }
        let uploads = match artifacts {
            Some(RawStepArtifacts::Paths(paths)) => {
                templates.extend(paths);
                &mut []
            },
            Some(RawStepArtifacts::Single(upload)) => std::slice::from_mut(upload),
            Some(RawStepArtifacts::Multiple(uploads)) => uploads.as_mut_slice(),
            None => &mut [],
        };
        for RawArtifactUpload { name, paths, when: _ } in uploads {
            templates.extend(name);
            templates.extend(paths);
        }
        for RawArtifactDownload { from, name, path } in download_artifacts {
            templates.push(from);
            templates.extend(name);
            templates.extend(path);
        }
        templates
    }
}

impl RawCommand {
    fn templates_mut(&mut self) -> &mut [String] {
        match self {
            Self::Shell(script) => std::slice::from_mut(script),
            Self::Argv(argv) => argv,
        }
    }
}

#[derive(Clone, serde::Deserialize)]
#[serde(untagged)]
enum RawJunitReports {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Clone, serde::Deserialize)]
#[serde(untagged)]
enum RawStepArtifacts {
    Paths(Vec<String>),
    Single(RawArtifactUpload),
    Multiple(Vec<RawArtifactUpload>),
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawArtifactUpload {
    name: Option<String>,
    paths: Vec<String>,
    #[serde(default)]
    when: StepWhenStatus,
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawArtifactDownload {
    from: String,
    name: Option<String>,
    path: Option<String>,
}

#[derive(Clone)]
struct RawStepMatrix {
    dimensions: std::collections::BTreeMap<String, Vec<String>>,
    include: Vec<std::collections::BTreeMap<String, String>>,
    exclude: Vec<std::collections::BTreeMap<String, String>>,
}

impl<'de> serde::Deserialize<'de> for RawStepMatrix {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct MatrixVisitor;

        impl<'de> serde::de::Visitor<'de> for MatrixVisitor {
            type Value = RawStepMatrix;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a matrix table of dimension arrays, include, and exclude")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut dimensions = std::collections::BTreeMap::new();
                let mut include: Option<Vec<std::collections::BTreeMap<String, String>>> = None;
                let mut exclude: Option<Vec<std::collections::BTreeMap<String, String>>> = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "include" => {
                            if include.is_some() {
                                return Err(serde::de::Error::duplicate_field("include"));
                            }
                            include = Some(map.next_value()?);
                        },
                        "exclude" => {
                            if exclude.is_some() {
                                return Err(serde::de::Error::duplicate_field("exclude"));
                            }
                            exclude = Some(map.next_value()?);
                        },
                        _ => {
                            if dimensions.contains_key(&key) {
                                return Err(serde::de::Error::custom(format!(
                                    "duplicate matrix dimension `{key}`"
                                )));
                            }
                            let values: Vec<String> = map.next_value()?;
                            dimensions.insert(key, values);
                        },
                    }
                }

                Ok(RawStepMatrix {
                    dimensions,
                    include: include.unwrap_or_default(),
                    exclude: exclude.unwrap_or_default(),
                })
            }
        }

        deserializer.deserialize_map(MatrixVisitor)
    }
}

#[derive(Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStepCondition {
    branch: Option<Vec<String>>,
    event: Option<Vec<TriggerEvent>>,
    status: Option<StepWhenStatus>,
    paths: Option<Vec<String>>,
    schedule: Option<Vec<String>>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOutputCondition {
    #[serde(default)]
    branch: Vec<String>,
    #[serde(default)]
    event: Vec<TriggerEvent>,
    paths: Option<Vec<String>>,
}

#[derive(Clone, serde::Deserialize)]
#[serde(untagged)]
enum RawCommand {
    Shell(String),
    Argv(Vec<String>),
}

#[derive(Clone, serde::Deserialize)]
#[serde(untagged)]
enum RawNixRun {
    Inline(String),
    Structured(RawNixRunTable),
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNixRunTable {
    installable: String,
    #[serde(default)]
    args: Vec<String>,
}

#[derive(Clone, serde::Deserialize)]
#[serde(untagged)]
enum RawNixShell {
    Command(String),
    Structured(RawNixShellTable),
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNixShellTable {
    #[serde(default)]
    packages: Vec<String>,
    dev_shell: Option<String>,
    command: RawCommand,
}

#[derive(Clone, serde::Deserialize)]
#[serde(untagged)]
enum RawSandbox {
    Mode(String),
    Container(RawContainerSandbox),
}

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContainerSandbox {
    mode: String,
    image: String,
    #[serde(default)]
    network: ContainerNetwork,
    #[serde(default)]
    read_only_workspace: bool,
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_full_nix_and_impure_steps_config() {
        let toml = r#"
[nix]
enabled = true
systems = ["x86_64-linux", "aarch64-linux"]
extra_outputs = ["packages.{system}.default", "packages.{system}.image"]
rebuild_outputs = ["elo", "elo.cargoArtifacts"]
eval_workers = 2
max_memory_size_mib = 2048

[[steps]]
name = "deny"
nix_run = ".#dev -- deny"
timeout_secs = 300
labels = ["homelab-2"]

[[steps]]
name = "lint-history"
nix_run = { installable = ".#dev", args = ["lint", "--against", "HEAD^1"] }
when = { event = ["push", "pull_request"] }

[[steps]]
name = "publish-ghcr"
needs = ["deny", "lint-history"]
when = { branch = ["main"], event = ["push"] }
arch = "x86_64-linux"
labels = ["homelab-2"]
timeout_secs = 600
env = { IMAGE_REPO = "ghcr.io/lorenzolfm/serialmint" }
secrets = ["GHCR_TOKEN"]
sandbox = "default"
[steps.nix_shell]
packages = ["nixpkgs#skopeo"]
command = "skopeo copy docker-archive:result docker://$IMAGE_REPO:latest"

[[steps]]
name = "generic-container-test"
needs = ["deny"]
command = ["pytest", "-q"]
[steps.sandbox]
mode = "container"
image = "python:3.13-slim"
network = "none"
read_only_workspace = true
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        assert!(config.nix.enabled);
        assert_eq!(
            config.nix.systems,
            vec![crate::NixSystem::X86_64Linux, crate::NixSystem::Aarch64Linux]
        );
        assert_eq!(
            config.nix.extra_outputs[0].expand_for_system(crate::NixSystem::X86_64Linux),
            "packages.x86_64-linux.default"
        );
        assert_eq!(config.steps.len(), 4);
        assert!(config.nix.should_rebuild("elo", crate::NixSystem::X86_64Linux));
        assert!(
            config.nix.should_rebuild("checks.x86_64-linux.elo", crate::NixSystem::X86_64Linux)
        );

        let order = config.topological_order().unwrap();
        let names: Vec<&str> = order.iter().map(|&i| config.steps[i].name.as_str()).collect();
        let deny_pos = names.iter().position(|&n| n == "deny").unwrap();
        let lint_pos = names.iter().position(|&n| n == "lint-history").unwrap();
        let publish_pos = names.iter().position(|&n| n == "publish-ghcr").unwrap();
        let container_pos = names.iter().position(|&n| n == "generic-container-test").unwrap();
        assert!(deny_pos < publish_pos);
        assert!(lint_pos < publish_pos);
        assert!(deny_pos < container_pos);

        let pr_ctx = crate::config::RunContext::pull_request("refs/heads/main");
        let pr_steps: Vec<&str> =
            config.matching_steps(&pr_ctx).iter().map(|s| s.name.as_str()).collect();
        assert!(!pr_steps.contains(&"publish-ghcr"));
        assert!(pr_steps.contains(&"lint-history"));

        let push_main = crate::config::RunContext::push("refs/heads/main");
        let push_steps: Vec<&str> =
            config.matching_steps(&push_main).iter().map(|s| s.name.as_str()).collect();
        assert!(push_steps.contains(&"publish-ghcr"));
    }

    #[test]
    fn a_deploy_gate_exemption_needs_a_short_reason() {
        let step = |reason: &str| {
            format!("[[steps]]\nname = 'a'\ncommand = 'true'\ndeploy_gate_exempt = {reason}\n")
        };
        let output = |reason: &str| format!("[nix.deploy_gate_exempt]\nimage = {reason}\n");
        let long = format!("'{}'", "x".repeat(crate::config::MAX_EXEMPT_REASON_LEN + 1));
        let raws: [&dyn Fn(&str) -> String; 2] = [&step, &output];
        for raw in raws {
            assert!(crate::config::CiConfig::parse_toml(&raw("'only advice'")).is_ok());
            for reason in ["''", "'  '", r#""two\nlines""#, long.as_str()] {
                assert!(
                    matches!(
                        crate::config::CiConfig::parse_toml(&raw(reason)),
                        Err(crate::config::ConfigError::InvalidExemptReason { .. })
                    ),
                    "{reason}"
                );
            }
            assert!(crate::config::CiConfig::parse_toml(&raw("true")).is_err());
        }
    }

    #[test]
    fn the_exemption_of_the_full_attribute_wins() {
        let config = crate::config::CiConfig::parse_toml(
            "[nix.deploy_gate_exempt]\nimage = 'short'\n'packages.{system}.image' = 'full'\n",
        )
        .unwrap();
        let reason = |attr: &str| {
            let system = crate::NixSystem::X86_64Linux;
            config.nix.deploy_gate_exemption(attr, system).map(crate::config::ExemptReason::as_str)
        };
        assert_eq!(reason("packages.x86_64-linux.image"), Some("full"));
        assert_eq!(reason("checks.x86_64-linux.image"), Some("short"));
        assert_eq!(reason("checks.x86_64-linux.test"), None);
    }

    #[test]
    fn sets_a_time_limit_per_flake_output() {
        let system = crate::NixSystem::X86_64Linux;
        let config = crate::config::CiConfig::parse_toml(
            r#"
                [nix.timeout_secs]
                boot = 600
                "packages.{system}.boot" = 5400
                "packages.x86_64-linux.image" = 900
                "packages.{system}.image" = 1200
            "#,
        )
        .unwrap();
        let limit = |attr: &str| {
            crate::nix::build_time_limit(attr, config.nix.timeout_secs_for(attr, system)).as_secs()
        };
        assert_eq!(limit("checks.x86_64-linux.boot"), 600);
        assert_eq!(limit("packages.x86_64-linux.boot"), 5_400);
        assert_eq!(limit("packages.x86_64-linux.image"), 900);
        assert_eq!(
            limit("checks.x86_64-linux.other"),
            u64::from(crate::config::DEFAULT_CHECK_TIMEOUT_SECS)
        );
        assert_eq!(
            limit("packages.x86_64-linux.other"),
            u64::from(crate::config::DEFAULT_BUILD_TIMEOUT_SECS)
        );
        for secs in [0, crate::config::MAX_JOB_TIMEOUT_SECS + 1] {
            let raw = format!("[nix.timeout_secs]\nboot = {secs}\n");
            assert!(matches!(
                crate::config::CiConfig::parse_toml(&raw),
                Err(crate::config::ConfigError::InvalidNixTimeout { .. })
            ));
        }
        let max = crate::config::MAX_NIX_TIMEOUTS;
        for (count, accepted) in [(max, true), (max + 1, false)] {
            let limits: Vec<String> =
                (0..count).map(|index| format!("output-{index} = 60")).collect();
            let raw = format!("[nix.timeout_secs]\n{}\n", limits.join("\n"));
            assert_eq!(crate::config::CiConfig::parse_toml(&raw).is_ok(), accepted, "{count}");
        }
    }

    #[test]
    fn rejects_unknown_fields_at_every_level() {
        let cases = [
            "mystery = true\n",
            "[nix]\nunknown_nix_key = 1\n",
            "[[steps]]\nname = 'a'\ncommand = 'echo hi'\nextra_step_key = 42\n",
            "[[steps]]\nname = 'a'\ncommand = 'echo hi'\nwhen = { tag_prefix = 'v' }\n",
            "[[steps]]\nname = 'a'\nnix_run = { installable = '.#dev', bad = 1 }\n",
            "[[steps]]\nname = 'a'\nnix_shell = { command = 'true', bad = 1 }\n",
            "[[steps]]\nname = 'a'\ncommand = 'true'\n\
             sandbox = { mode = 'container', image = 'alpine', bogus = true }\n",
        ];
        for raw in cases {
            let err = crate::config::CiConfig::parse_toml(raw).unwrap_err();
            assert!(
                matches!(err, crate::config::ConfigError::InvalidToml(_)),
                "expected InvalidToml for {raw:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn rejects_dag_cycles_and_self_dependencies() {
        let self_cycle = r#"
[[steps]]
name = "a"
needs = ["a"]
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(self_cycle),
            Err(crate::config::ConfigError::SelfDependency(_))
        ));

        let two_cycle = r#"
[[steps]]
name = "a"
needs = ["b"]
command = "true"

[[steps]]
name = "b"
needs = ["a"]
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(two_cycle),
            Err(crate::config::ConfigError::DependencyCycle(nodes)) if nodes.len() == 2
        ));

        let three_cycle = r#"
[[steps]]
name = "a"
needs = ["c"]
command = "true"

[[steps]]
name = "b"
needs = ["a"]
command = "true"

[[steps]]
name = "c"
needs = ["b"]
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(three_cycle),
            Err(crate::config::ConfigError::DependencyCycle(nodes)) if nodes.len() == 3
        ));
    }

    #[test]
    fn validates_external_dependencies_against_discovered_nix_jobs() {
        let toml = r#"
[[steps]]
name = "publish"
needs = ["image"]
command = "skopeo --version"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let empty = std::collections::BTreeSet::new();
        assert!(matches!(
            config.validate_dependencies_against(&empty),
            Err(crate::config::ConfigError::UnknownDependency { .. })
        ));
        let mut nix_jobs = std::collections::BTreeSet::new();
        nix_jobs.insert("image".to_owned());
        assert!(config.validate_dependencies_against(&nix_jobs).is_ok());
    }

    #[test]
    fn rejects_mutually_exclusive_or_missing_step_actions() {
        let missing = "[[steps]]\nname = 'a'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(missing),
            Err(crate::config::ConfigError::InvalidAction { .. })
        ));

        let both = "[[steps]]\nname = 'a'\ncommand = 'true'\nnix_run = '.#dev'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(both),
            Err(crate::config::ConfigError::InvalidAction { .. })
        ));

        let shell_conflict = r#"
[[steps]]
name = "a"
nix_shell = { packages = ["nixpkgs#skopeo"], dev_shell = ".#default", command = "true" }
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(shell_conflict),
            Err(crate::config::ConfigError::InvalidAction { .. })
        ));
    }

    #[test]
    fn rejects_secret_env_collisions_and_pr_branch_patterns() {
        let collide = r#"
[[steps]]
name = "a"
command = "true"
env = { TOKEN = "plain" }
secrets = ["TOKEN"]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(collide),
            Err(crate::config::ConfigError::SecretCollidesWithEnv { .. })
        ));

        assert!(matches!(
            crate::config::BranchPattern::parse("refs/pull/*"),
            Err(crate::config::ConfigError::InvalidBranchPattern { .. })
        ));

        let reserved = r#"
[[steps]]
name = "a"
command = "true"
env = { GARIMPO_WORKER_TOKEN = "evil" }
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(reserved),
            Err(crate::config::ConfigError::InvalidEnvKey { .. })
        ));
    }

    #[test]
    fn a_step_with_secrets_can_name_a_prepare_command_that_runs_without_a_shell() {
        let parse = |secrets: &str, prepare: &str| {
            crate::config::CiConfig::parse_toml(&format!(
                r#"
[[steps]]
name = "deploy"
command = ["nix", "run", ".#deploy"]
secrets = {secrets}
artifacts = ["report.txt"]
junit_reports = ["junit.xml"]
sandbox = {{ mode = 'container', image = 'alpine:3' }}
timeout_secs = 90
env = {{ TARGET = "homelab", GARIMPO_PREPARE = {prepare} }}
"#
            ))
        };
        let config = parse(r#"["TOKEN"]"#, "'  nix build   --no-link .#deploy '").unwrap();
        let step = &config.steps[0];
        let preparing = step.preparing().unwrap();
        assert_eq!(
            preparing.action,
            crate::config::StepAction::Command(crate::config::CommandSpec::Argv {
                program: "nix".to_owned(),
                args: ["build", "--no-link", ".#deploy"].map(str::to_owned).to_vec(),
            })
        );
        assert_eq!(step.prepare.as_ref().unwrap().to_string(), "nix build --no-link .#deploy");
        assert_eq!(preparing.secrets, Vec::new());
        assert_eq!(preparing.artifacts, Vec::new());
        assert_eq!(preparing.junit_reports, Vec::new());
        assert_eq!(
            (&preparing.env, &preparing.sandbox, preparing.timeout),
            (&step.env, &step.sandbox, step.timeout)
        );

        let long = format!("'nix{}'", " build".repeat(crate::options::COMMAND_ARGS_MAX));
        for (secrets, prepare, reason) in [
            ("[]", "'nix build'", "only a step with secrets"),
            (r#"["TOKEN"]"#, "'  '", "must name a program"),
            (r#"["TOKEN"]"#, "'nix build && nix run'", "without a shell"),
            (r#"["TOKEN"]"#, "'nix build $TARGET'", "without a shell"),
            (r#"["TOKEN"]"#, r#""nix build '.#a b'""#, "without a shell"),
            (r#"["TOKEN"]"#, r#""nix \u0007build""#, "control characters"),
            (r#"["TOKEN"]"#, &long, "at most 64 words"),
        ] {
            let error = parse(secrets, prepare).unwrap_err();
            assert!(
                matches!(error, crate::config::ConfigError::InvalidPrepare { .. }),
                "{prepare}: {error}"
            );
            assert!(error.to_string().contains(reason), "{prepare}: {error}");
        }
    }

    #[test]
    fn filters_branches_and_events_accurately() {
        let main = crate::config::BranchPattern::parse("main").unwrap();
        assert!(main.matches("main"));
        assert!(main.matches("refs/heads/main"));
        assert!(!main.matches("refs/tags/main"));
        assert!(!main.matches("refs/pull/42/merge"));
        assert!(!main.matches("main-2"));

        let release = crate::config::BranchPattern::parse("release/*").unwrap();
        assert!(release.matches("refs/heads/release/1.2"));
        assert!(release.matches("release/2026"));
        assert!(!release.matches("refs/heads/feature/release"));

        let tag_ref = crate::config::BranchPattern::parse("refs/tags/v*").unwrap();
        assert!(tag_ref.matches("refs/tags/v1.0.0"));
        assert!(!tag_ref.matches("refs/heads/v1.0.0"));
    }

    #[test]
    fn loads_zero_config_when_only_flake_exists() {
        let base =
            std::env::temp_dir().join(format!("garimpo-worker-cfg-test-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&base));
        std::fs::create_dir_all(&base).unwrap();

        let empty =
            crate::config::CiConfig::load_from_repo(&base, crate::NixSystem::X86_64Linux).unwrap();
        assert_eq!(empty, crate::config::ConfigLoadOutcome::NoConfig);

        std::fs::write(base.join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        let flake_only =
            crate::config::CiConfig::load_from_repo(&base, crate::NixSystem::X86_64Linux).unwrap();
        assert!(matches!(
            flake_only,
            crate::config::ConfigLoadOutcome::ZeroConfigFlake(cfg) if cfg.nix.enabled
        ));

        std::fs::write(base.join("ci.toml"), "[nix]\nenabled = false\n").unwrap();
        let explicit =
            crate::config::CiConfig::load_from_repo(&base, crate::NixSystem::X86_64Linux).unwrap();
        assert!(
            matches!(explicit, crate::config::ConfigLoadOutcome::FromFile(cfg) if !cfg.nix.enabled)
        );

        drop(std::fs::remove_dir_all(&base));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_ci_toml_and_protected_env_or_eval_limits() {
        let base = crate::nix::TempDirGuard::create("garimpo-cfg-sec").unwrap();
        let secret_file = base.path().join("host-secret.txt");
        std::fs::write(&secret_file, "TOP_SECRET_WORKER_TOKEN_XYZ\n").unwrap();
        std::os::unix::fs::symlink(&secret_file, base.path().join("ci.toml")).unwrap();

        let err =
            crate::config::CiConfig::load_from_repo(base.path(), crate::NixSystem::X86_64Linux)
                .unwrap_err();
        assert!(matches!(err, crate::config::ConfigError::UnsafeConfigPath { .. }));
        assert!(!err.to_string().contains("TOP_SECRET_WORKER_TOKEN_XYZ"));

        for key in
            ["PATH", "HOME", "TMPDIR", "DYLD_INSERT_LIBRARIES", "NIX_CONFIG", "XDG_CONFIG_HOME"]
        {
            let toml =
                format!("[[steps]]\nname = 'a'\ncommand = 'true'\nenv = {{ {key} = 'evil' }}\n");
            assert!(
                matches!(
                    crate::config::CiConfig::parse_toml(&toml),
                    Err(crate::config::ConfigError::InvalidEnvKey { .. })
                ),
                "expected reserved env key rejection for {key}"
            );
        }

        assert!(matches!(
            crate::config::CiConfig::parse_toml("[nix]\neval_workers = 100\n"),
            Err(crate::config::ConfigError::InvalidEvalLimit { field: "eval_workers", .. })
        ));
        assert!(matches!(
            crate::config::CiConfig::parse_toml("[nix]\nmax_memory_size_mib = 64\n"),
            Err(crate::config::ConfigError::InvalidEvalLimit { field: "max_memory_size_mib", .. })
        ));
        let missing_dep =
            "[nix]\nenabled = false\n[[steps]]\nname = 'a'\nneeds = ['typo']\ncommand = 'true'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(missing_dep),
            Err(crate::config::ConfigError::UnknownDependency { .. })
        ));
        assert!(crate::config::FlakeAttr::parse("packages.{bogus}.default").is_err());
        assert!(crate::config::FlakeAttr::parse("-bad").is_err());
        assert!(!crate::config::BranchPattern::parse("*").unwrap().matches(""));
        assert_eq!(crate::config::RunContext::push("").branch_name(), None);
        assert_eq!(crate::config::RunContext::push("refs/notes/commits").branch_name(), None);
    }

    #[test]
    fn retries_count_extra_attempts_and_exclude_max_attempts() {
        let parse = |settings: &str| {
            crate::config::CiConfig::parse_toml(&format!(
                "[[steps]]\nname = 'test'\ncommand = 'true'\n{settings}"
            ))
        };
        for retries in 0..=3 {
            let config = parse(&format!("retries = {retries}")).unwrap();
            let attempts = config.steps[0].max_attempts;
            assert_eq!(attempts.get(), retries + 1);
            assert_eq!(attempts.delayed_retries(), (retries > 0).then_some(retries));
        }
        for invalid in ["retries = -1", "retries = 4", "retries = 0\nmax_attempts = 2"] {
            assert!(parse(invalid).is_err());
        }
    }

    #[test]
    fn a_step_that_asks_for_more_attempts_is_safe_to_retry() {
        let parse = |settings: &str| {
            crate::config::CiConfig::parse_toml(&format!(
                "[[steps]]\nname = 'test'\ncommand = 'true'\n{settings}"
            ))
        };
        for (settings, safe) in [
            ("", None),
            ("max_attempts = 1", None),
            ("max_attempts = 2", Some(true)),
            ("retries = 0", Some(false)),
            ("retries = 1", Some(true)),
            ("safe_to_retry = true", Some(true)),
            ("safe_to_retry = false", Some(false)),
            ("safe_to_retry = true\nretries = 1", Some(true)),
            ("safe_to_retry = false\nretries = 0", Some(false)),
            ("safe_to_retry = false\nmax_attempts = 1", Some(false)),
        ] {
            assert_eq!(parse(settings).unwrap().steps[0].safe_to_retry, safe, "{settings}");
        }
        for (conflict, declared) in [
            ("safe_to_retry = true\nretries = 0", true),
            ("safe_to_retry = false\nretries = 1", false),
            ("safe_to_retry = false\nmax_attempts = 2", false),
        ] {
            assert!(
                matches!(
                    parse(conflict),
                    Err(crate::config::ConfigError::ConflictingSafeToRetry { safe, .. })
                        if safe == declared
                ),
                "{conflict}"
            );
        }
    }

    #[test]
    fn parses_step_retry_allow_failure_and_when_status_options() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "default-step"
command = "echo ok"

[[steps]]
name = "flaky"
max_attempts = 3
allow_failure = true
command = "echo flaky"

[[steps]]
name = "max-bound"
max_attempts = 100
command = "echo max"

[[steps]]
name = "on-fail"
needs = ["flaky"]
when = { status = "on_failure", branch = ["main"], event = ["push"] }
command = "echo fail-hook"

[[steps]]
name = "cleanup"
needs = ["flaky"]
when = { status = "always" }
command = "echo cleanup"
"#;
        let cfg = crate::config::CiConfig::parse_toml(toml).unwrap();
        assert_eq!(cfg.steps.len(), 5);
        assert_eq!(cfg.steps[0].max_attempts.get(), 1);
        assert!(!cfg.steps[0].allow_failure);
        assert_eq!(cfg.steps[0].when.status, crate::config::StepWhenStatus::OnSuccess);

        assert_eq!(cfg.steps[1].max_attempts.get(), 3);
        assert!(cfg.steps[1].allow_failure);
        assert_eq!(cfg.steps[1].when.status, crate::config::StepWhenStatus::OnSuccess);

        assert_eq!(cfg.steps[2].max_attempts.get(), 100);

        assert_eq!(cfg.steps[3].when.status, crate::config::StepWhenStatus::OnFailure);
        assert_eq!(cfg.steps[3].when.event, vec![crate::config::TriggerEvent::Push]);
        assert!(cfg.steps[3].when.matches(&crate::config::RunContext::push("refs/heads/main")));
        assert!(!cfg.steps[3].when.matches(&crate::config::RunContext::push("refs/heads/dev")));

        assert_eq!(cfg.steps[4].when.status, crate::config::StepWhenStatus::Always);

        let zero_attempts = "[[steps]]\nname = 'a'\nmax_attempts = 0\ncommand = 'true'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(zero_attempts),
            Err(crate::config::ConfigError::InvalidMaxAttempts {
                attempts: 0,
                max_attempts: 100,
                ..
            })
        ));

        let over_attempts = "[[steps]]\nname = 'a'\nmax_attempts = 101\ncommand = 'true'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(over_attempts),
            Err(crate::config::ConfigError::InvalidMaxAttempts {
                attempts: 101,
                max_attempts: 100,
                ..
            })
        ));

        let bad_status = "[[steps]]\nname = 'a'\nwhen = { status = 'never' }\ncommand = 'true'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(bad_status),
            Err(crate::config::ConfigError::InvalidToml(_))
        ));

        let unknown_when =
            "[[steps]]\nname = 'a'\nwhen = { status = 'always', bogus = true }\ncommand = 'true'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unknown_when),
            Err(crate::config::ConfigError::InvalidToml(_))
        ));
    }

    #[test]
    fn parses_typed_dispatch_inputs_and_rejects_invalid_definitions() {
        let valid = r#"
[nix]
enabled = false

[inputs.environment]
type = "choice"
description = "Target deployment environment"
options = ["staging", "production"]
default = "staging"
required = true

[inputs.benchmark_filter]
type = "string"
default = "parser_bench"

[inputs.concurrency]
type = "number"
default = 4

[inputs.dry_run]
type = "boolean"
default = true

[[steps]]
name = "run"
command = "echo ok"
"#;
        let parsed = crate::config::CiConfig::parse_toml(valid).unwrap();
        assert_eq!(parsed.inputs.len(), 4);
        assert_eq!(parsed.inputs.get("environment").unwrap().default_value(), Some("staging"));

        let unknown_field = "[inputs.env]\ntype = 'string'\nunknown_key = 1\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unknown_field),
            Err(crate::config::ConfigError::InvalidToml(_))
        ));

        let bad_default = "[inputs.env]\ntype = 'choice'\noptions = ['a', 'b']\ndefault = 'c'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(bad_default),
            Err(crate::config::ConfigError::InvalidDispatchInput(_))
        ));
    }

    #[test]
    fn parses_step_artifact_uploads_and_downloads() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "build"
command = "cargo build"
artifacts = [
  { name = "dist", paths = ["target/release/app", "assets/**"], when = "on_success" },
  { paths = ["logs/*.log"], when = "on_failure" },
]

[[steps]]
name = "test"
needs = ["build"]
command = "cargo test"
download_artifacts = [
  { from = "build", name = "dist", path = "imported" },
]
artifacts = ["reports/junit.xml"]

[[steps]]
name = "report"
needs = ["test"]
command = "echo done"
artifacts = { name = "summary", paths = ["summary.html"], when = "always" }
"#;
        let cfg = crate::config::CiConfig::parse_toml(toml).unwrap();
        assert_eq!(cfg.steps.len(), 3);
        assert_eq!(cfg.steps[0].artifacts.len(), 2);
        assert_eq!(
            cfg.steps[0].artifacts[0].name.as_ref().map(crate::config::ArtifactName::as_str),
            Some("dist")
        );
        assert_eq!(cfg.steps[0].artifacts[0].when, crate::config::StepWhenStatus::OnSuccess);
        assert_eq!(cfg.steps[0].artifacts[1].when, crate::config::StepWhenStatus::OnFailure);

        assert_eq!(cfg.steps[1].download_artifacts.len(), 1);
        assert_eq!(cfg.steps[1].download_artifacts[0].from.as_str(), "build");
        assert_eq!(
            cfg.steps[1].download_artifacts[0]
                .name
                .as_ref()
                .map(crate::config::ArtifactName::as_str),
            Some("dist")
        );
        assert_eq!(
            cfg.steps[1].download_artifacts[0]
                .path
                .as_ref()
                .map(crate::config::ArtifactTargetPath::as_str),
            Some("imported")
        );
        assert_eq!(cfg.steps[1].artifacts.len(), 1);
        assert_eq!(cfg.steps[1].artifacts[0].paths[0].as_str(), "reports/junit.xml");

        assert_eq!(cfg.steps[2].artifacts.len(), 1);
        assert_eq!(cfg.steps[2].artifacts[0].when, crate::config::StepWhenStatus::Always);
    }

    #[test]
    fn rejects_invalid_step_artifact_configs() {
        let traversal = "[[steps]]\nname = 'a'\ncommand = 'true'\nartifacts = ['../secret']\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(traversal),
            Err(crate::config::ConfigError::InvalidArtifact { .. })
        ));

        let absolute = "[[steps]]\nname = 'a'\ncommand = 'true'\nartifacts = ['/etc/passwd']\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(absolute),
            Err(crate::config::ConfigError::InvalidArtifact { .. })
        ));

        let missing_need = r#"
[nix]
enabled = false

[[steps]]
name = "build"
command = "true"

[[steps]]
name = "test"
command = "true"
download_artifacts = [{ from = "build" }]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(missing_need),
            Err(crate::config::ConfigError::InvalidArtifact { .. })
        ));

        for (upload, download) in [
            ("", "{ from = 'build' }"),
            ("artifacts = ['dist']", "{ from = 'build', name = 'dist' }"),
            (
                "artifacts = { name = 'dist', paths = ['dist'] }",
                "{ from = 'build', name = 'typo' }",
            ),
        ] {
            let unmatched = format!(
                "[[steps]]\nname = 'build'\ncommand = 'true'\n{upload}\n[[steps]]\nname = \
                 'test'\nneeds = ['build']\ncommand = 'true'\ndownload_artifacts = [{download}]\n"
            );
            assert!(
                matches!(
                    crate::config::CiConfig::parse_toml(&unmatched),
                    Err(crate::config::ConfigError::InvalidArtifact { .. })
                ),
                "{unmatched}"
            );
        }

        let unknown_key =
            "[[steps]]\nname = 'a'\ncommand = 'true'\nartifacts = { paths = ['a'], bogus = 1 }\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unknown_key),
            Err(crate::config::ConfigError::InvalidToml(_))
        ));
    }

    #[test]
    fn parses_and_validates_junit_reports() {
        let single = r#"
[[steps]]
name = "unit"
command = "cargo nextest run"
junit_reports = "target/nextest/default/junit.xml"
"#;
        let cfg = crate::config::CiConfig::parse_toml(single).unwrap();
        assert_eq!(cfg.steps[0].junit_reports.len(), 1);
        assert_eq!(cfg.steps[0].junit_reports[0].as_str(), "target/nextest/default/junit.xml");

        let multiple = r#"
[[steps]]
name = "all"
command = "pytest"
junit_reports = ["reports/junit-*.xml", "packages/**/junit.xml"]
"#;
        let cfg = crate::config::CiConfig::parse_toml(multiple).unwrap();
        assert_eq!(cfg.steps[0].junit_reports.len(), 2);

        let traversal = "[[steps]]\nname = 'a'\ncommand = 'true'\njunit_reports = '../out.xml'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(traversal),
            Err(crate::config::ConfigError::InvalidJunitReport { .. })
        ));

        let absolute = "[[steps]]\nname = 'a'\ncommand = 'true'\njunit_reports = '/tmp/out.xml'\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(absolute),
            Err(crate::config::ConfigError::InvalidJunitReport { .. })
        ));

        let duplicate =
            "[[steps]]\nname = 'a'\ncommand = 'true'\njunit_reports = ['a.xml', 'a.xml']\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(duplicate),
            Err(crate::config::ConfigError::DuplicateJunitReport { .. })
        ));
    }

    #[test]
    fn interpolates_matrix_junit_reports() {
        let toml = r#"
[[steps]]
name = "unit"
command = "cargo nextest run"
junit_reports = ["reports/{matrix.arch}/junit.xml", "reports/common.xml"]
[steps.matrix]
arch = ["x86_64", "aarch64"]
"#;
        let cfg = crate::config::CiConfig::parse_toml(toml).unwrap();
        assert_eq!(cfg.steps.len(), 2);
        assert_eq!(cfg.steps[0].name.as_str(), "unit/x86_64");
        assert_eq!(
            cfg.steps[0]
                .junit_reports
                .iter()
                .map(crate::config::JunitReportPattern::as_str)
                .collect::<Vec<_>>(),
            vec!["reports/x86_64/junit.xml", "reports/common.xml"]
        );
        assert_eq!(cfg.steps[1].name.as_str(), "unit/aarch64");
        assert_eq!(
            cfg.steps[1]
                .junit_reports
                .iter()
                .map(crate::config::JunitReportPattern::as_str)
                .collect::<Vec<_>>(),
            vec!["reports/aarch64/junit.xml", "reports/common.xml"]
        );
    }

    #[test]
    fn downloads_from_one_combination_of_a_needed_matrix() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "build"
command = "true"
artifacts = { name = "dist-{matrix.arch}", paths = ["target/{matrix.arch}/app"] }
[steps.matrix]
arch = ["x86_64", "aarch64"]

[[steps]]
name = "smoke"
needs = ["build/{matrix.arch}"]
command = "true"
download_artifacts = [
  { from = "build/{matrix.arch}", name = "dist-{matrix.arch}", path = "in/{matrix.arch}" },
]
[steps.matrix]
arch = ["x86_64", "aarch64"]

[[steps]]
name = "bundle"
needs = ["build"]
command = "true"
download_artifacts = [
  { from = "build/x86_64", name = "dist-x86_64", path = "bundle/x86_64" },
]
"#;
        let cfg = crate::config::CiConfig::parse_toml(toml).unwrap();
        assert_eq!(cfg.steps.len(), 5);
        assert_eq!(
            cfg.steps[0].artifacts[0].name.as_ref().map(crate::config::ArtifactName::as_str),
            Some("dist-x86_64")
        );
        assert_eq!(cfg.steps[0].artifacts[0].paths[0].as_str(), "target/x86_64/app");
        assert_eq!(cfg.steps[2].download_artifacts[0].from.as_str(), "build/x86_64");
        assert_eq!(
            cfg.steps[2].download_artifacts[0]
                .name
                .as_ref()
                .map(crate::config::ArtifactName::as_str),
            Some("dist-x86_64")
        );
        assert_eq!(
            cfg.steps[2].download_artifacts[0]
                .path
                .as_ref()
                .map(crate::config::ArtifactTargetPath::as_str),
            Some("in/x86_64")
        );
        assert_eq!(cfg.steps[4].download_artifacts[0].from.as_str(), "build/x86_64");
    }

    #[test]
    fn interpolates_matrix_artifact_uploads_and_downloads() {
        let toml = r#"
[[steps]]
name = "build"
command = "true"
artifacts = [{ name = "dist-{matrix.arch}", paths = ["out/{matrix.arch}/app"] }]
[steps.matrix]
arch = ["x86_64", "aarch64"]

[[steps]]
name = "smoke"
needs = ["build/{matrix.arch}"]
command = "true"
artifacts = ["logs/{matrix.arch}.log"]
[[steps.download_artifacts]]
from = "build/{matrix.arch}"
name = "dist-{matrix.arch}"
path = "in/{matrix.arch}"
[steps.matrix]
arch = ["x86_64", "aarch64"]

[[steps]]
name = "report"
needs = ["smoke/x86_64"]
command = "true"
artifacts = { paths = ["{matrix.kind}.html"] }
[steps.matrix]
kind = ["summary"]
"#;
        let cfg = crate::config::CiConfig::parse_toml(toml).unwrap();
        let step = |name: &str| cfg.steps.iter().find(|s| s.name.as_str() == name).unwrap();
        for arch in ["x86_64", "aarch64"] {
            let source = format!("build/{arch}");
            let artifact = format!("dist-{arch}");
            let upload = &step(&source).artifacts[0];
            assert_eq!(upload.name.as_ref().unwrap().as_str(), artifact);
            assert_eq!(upload.paths[0].as_str(), format!("out/{arch}/app"));

            let smoke = step(&format!("smoke/{arch}"));
            assert_eq!(smoke.artifacts[0].paths[0].as_str(), format!("logs/{arch}.log"));
            let download = &smoke.download_artifacts[0];
            assert_eq!(download.from.as_str(), source);
            assert_eq!(download.name.as_ref().unwrap().as_str(), artifact);
            assert_eq!(download.path.as_ref().unwrap().as_str(), format!("in/{arch}"));
        }
        assert_eq!(step("report/summary").artifacts[0].paths[0].as_str(), "summary.html");
    }

    #[test]
    fn expands_matrix_cartesian_product_with_exclude_include_and_interpolation() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "prepare"
command = "echo prepare"

[[steps]]
name = "test"
needs = ["prepare"]
arch = "{matrix.arch}"
labels = ["runner-{matrix.profile}"]
env = { TARGET_ARCH = "{matrix.arch}", PROFILE = "{matrix.profile}", EXTRA = "{matrix.extra}" }
command = ["cargo", "test", "--profile", "{matrix.profile}", "{matrix.extra}"]

[steps.matrix]
profile = ["debug", "release"]
arch = ["x86_64-linux", "aarch64-linux", "aarch64-darwin"]
exclude = [
  { arch = "aarch64-darwin", profile = "release" },
]
include = [
  { extra = "--locked" },
  { arch = "x86_64-linux", profile = "bench", extra = "--benches" },
]

[[steps]]
name = "publish"
needs = ["test"]
command = "echo publish"

[[steps]]
name = "smoke"
needs = ["test/x86_64-linux/debug"]
command = "echo smoke"
"#;
        let cfg = crate::config::CiConfig::parse_toml(toml).unwrap();
        let names: Vec<&str> = cfg.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "prepare",
                "test/x86_64-linux/debug",
                "test/x86_64-linux/release",
                "test/aarch64-linux/debug",
                "test/aarch64-linux/release",
                "test/aarch64-darwin/debug",
                "test/x86_64-linux/bench",
                "publish",
                "smoke",
            ]
        );

        let darwin_debug =
            cfg.steps.iter().find(|s| s.name.as_str() == "test/aarch64-darwin/debug").unwrap();
        assert_eq!(darwin_debug.group.as_ref().map(crate::config::StepName::as_str), Some("test"));
        assert_eq!(
            darwin_debug.arch,
            Some(crate::config::StepArch::System(crate::NixSystem::Aarch64Darwin))
        );
        assert_eq!(
            darwin_debug.labels.iter().map(crate::config::Label::as_str).collect::<Vec<_>>(),
            vec!["runner-debug"]
        );
        assert_eq!(
            darwin_debug
                .env
                .get(&crate::config::EnvKey::parse("EXTRA").unwrap())
                .map(String::as_str),
            Some("--locked")
        );
        assert_eq!(
            darwin_debug.action,
            crate::config::StepAction::Command(crate::config::CommandSpec::Argv {
                program: "cargo".to_owned(),
                args: vec![
                    "test".to_owned(),
                    "--profile".to_owned(),
                    "debug".to_owned(),
                    "--locked".to_owned(),
                ],
            })
        );

        let bench =
            cfg.steps.iter().find(|s| s.name.as_str() == "test/x86_64-linux/bench").unwrap();
        assert_eq!(
            bench.env.get(&crate::config::EnvKey::parse("EXTRA").unwrap()).map(String::as_str),
            Some("--benches")
        );

        let publish = cfg.steps.iter().find(|s| s.name.as_str() == "publish").unwrap();
        let publish_needs: Vec<&str> =
            publish.needs.iter().map(crate::config::StepName::as_str).collect();
        assert_eq!(
            publish_needs,
            vec![
                "test/x86_64-linux/debug",
                "test/x86_64-linux/release",
                "test/aarch64-linux/debug",
                "test/aarch64-linux/release",
                "test/aarch64-darwin/debug",
                "test/x86_64-linux/bench",
            ]
        );

        let smoke = cfg.steps.iter().find(|s| s.name.as_str() == "smoke").unwrap();
        let smoke_needs: Vec<&str> =
            smoke.needs.iter().map(crate::config::StepName::as_str).collect();
        assert_eq!(smoke_needs, vec!["test/x86_64-linux/debug"]);
    }

    #[test]
    fn interpolates_matrix_placeholders_across_all_action_and_sandbox_fields() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "run-{matrix.tool}"
nix_run = { installable = ".#{matrix.tool}", args = ["--target", "{matrix.target}"] }
[steps.matrix]
tool = ["clippy"]
target = ["x86_64"]

[[steps]]
name = "shell-inline"
nix_shell = "echo {matrix.msg}"
[steps.matrix]
msg = ["hello"]

[[steps]]
name = "shell-structured"
[steps.nix_shell]
packages = ["nixpkgs#{matrix.pkg}"]
command = ["{matrix.pkg}", "--version"]
[steps.matrix]
pkg = ["jq"]

[[steps]]
name = "container-step"
command = "python --version"
[steps.sandbox]
mode = "container"
image = "python:{matrix.py}-slim"
[steps.matrix]
py = ["3.12", "3.13"]

[[steps]]
name = "include-only"
command = "echo {matrix.variant}"
[steps.matrix]
include = [
  { variant = "alpha" },
  { variant = "beta" },
]
"#;
        let cfg = crate::config::CiConfig::parse_toml(toml).unwrap();
        let run_step = cfg.steps.iter().find(|s| s.name.as_str() == "run-clippy").unwrap();
        assert_eq!(run_step.group, None);
        assert_eq!(
            run_step.action,
            crate::config::StepAction::NixRun(crate::config::NixRunSpec {
                installable: crate::config::FlakeInstallable::parse(".#clippy").unwrap(),
                args: vec!["--target".to_owned(), "x86_64".to_owned()],
            })
        );

        let shell_step =
            cfg.steps.iter().find(|s| s.name.as_str() == "shell-structured/jq").unwrap();
        assert_eq!(
            shell_step.action,
            crate::config::StepAction::NixShell(crate::config::NixShellSpec {
                environment: crate::config::NixShellEnvironment::Packages {
                    first: crate::config::FlakeInstallable::parse("nixpkgs#jq").unwrap(),
                    rest: Vec::new(),
                },
                command: crate::config::CommandSpec::Argv {
                    program: "jq".to_owned(),
                    args: vec!["--version".to_owned()],
                },
            })
        );

        let container_step =
            cfg.steps.iter().find(|s| s.name.as_str() == "container-step/3.13").unwrap();
        assert_eq!(
            container_step.sandbox,
            crate::config::SandboxMode::Container(crate::config::ContainerSandbox {
                image: "python:3.13-slim".to_owned(),
                network: crate::config::ContainerNetwork::None,
                read_only_workspace: false,
            })
        );

        let include_names: Vec<&str> = cfg
            .steps
            .iter()
            .filter(|s| {
                s.group.as_ref().map(crate::config::StepName::as_str) == Some("include-only")
            })
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(include_names, vec!["include-only/alpha", "include-only/beta"]);
    }

    #[test]
    fn rejects_malformed_matrices_cycles_reserved_env_and_max_steps_overflow() {
        let empty_matrix = "[[steps]]\nname = 'a'\ncommand = 'true'\n[steps.matrix]\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(empty_matrix),
            Err(crate::config::ConfigError::InvalidMatrix { .. })
        ));

        let empty_dim = "[[steps]]\nname = 'a'\ncommand = 'true'\n[steps.matrix]\narch = []\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(empty_dim),
            Err(crate::config::ConfigError::InvalidMatrix { .. })
        ));

        let unknown_matrix_field = concat!(
            "[[steps]]\nname = 'a'\ncommand = 'true'\n",
            "[steps.matrix]\narch = ['x86_64-linux']\nfail_fast = true\n",
        );
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unknown_matrix_field),
            Err(crate::config::ConfigError::InvalidToml(_))
        ));

        let bad_exclude_key = r#"
[[steps]]
name = "a"
command = "true"
[steps.matrix]
arch = ["x86_64-linux"]
exclude = [{ typo = "x86_64-linux" }]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(bad_exclude_key),
            Err(crate::config::ConfigError::InvalidMatrix { .. })
        ));

        let empty_post_exclude = r#"
[[steps]]
name = "a"
command = "true"
[steps.matrix]
arch = ["x86_64-linux"]
exclude = [{ arch = "x86_64-linux" }]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(empty_post_exclude),
            Err(crate::config::ConfigError::InvalidMatrix { .. })
        ));

        let unknown_placeholder = r#"
[[steps]]
name = "a"
command = "echo {matrix.missing}"
[steps.matrix]
arch = ["x86_64-linux"]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unknown_placeholder),
            Err(crate::config::ConfigError::UnknownMatrixPlaceholder { placeholder, .. })
                if placeholder == "missing"
        ));

        let unterminated_placeholder = r#"
[[steps]]
name = "a"
command = "echo {matrix.arch"
[steps.matrix]
arch = ["x86_64-linux"]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unterminated_placeholder),
            Err(crate::config::ConfigError::InvalidMatrix { .. })
        ));

        let reserved_env = r#"
[[steps]]
name = "a"
command = "true"
env = { PATH = "{matrix.arch}" }
[steps.matrix]
arch = ["x86_64-linux"]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(reserved_env),
            Err(crate::config::ConfigError::InvalidEnvKey { .. })
        ));

        let dup_expanded = r#"
[[steps]]
name = "same-{matrix.a}"
command = "true"
[steps.matrix]
a = ["x", "x"]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(dup_expanded),
            Err(crate::config::ConfigError::DuplicateStepName(name)) if name == "same-x"
        ));

        let group_collision = r#"
[[steps]]
name = "test"
command = "true"
[steps.matrix]
arch = ["x86_64-linux"]

[[steps]]
name = "test"
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(group_collision),
            Err(crate::config::ConfigError::DuplicateStepName(name)) if name == "test"
        ));

        let matrix_cycle = r#"
[nix]
enabled = false

[[steps]]
name = "build"
needs = ["verify"]
command = "true"
[steps.matrix]
arch = ["x86_64-linux", "aarch64-linux"]

[[steps]]
name = "verify"
needs = ["build"]
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(matrix_cycle),
            Err(crate::config::ConfigError::DependencyCycle(_))
        ));

        let too_many = r#"
[[steps]]
name = "big"
command = "true"
[steps.matrix]
a = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f", "g"]
b = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f"]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(too_many),
            Err(crate::config::ConfigError::TooManySteps { max, .. })
                if max == crate::config::MAX_STEPS
        ));
    }

    #[test]
    fn bounds_matrix_expansion_work_and_output() {
        fn quoted(count: usize) -> String {
            (0..count).map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(", ")
        }
        fn matrix_error(step: &str, matrix: &str) -> String {
            let toml = format!("[[steps]]\n{step}\n[steps.matrix]\n{matrix}\n");
            assert!(toml.len() <= crate::config::MAX_CONFIG_BYTES);
            match crate::config::CiConfig::parse_toml(&toml) {
                Err(crate::config::ConfigError::InvalidMatrix { reason, .. }) => reason.to_owned(),
                other => panic!("expected InvalidMatrix, got {other:?}"),
            }
        }

        let step = "name = \"a\"\ncommand = \"true\"";
        let wide = format!(
            "a = [{0}]\nb = [{0}]\nc = [\"x\", \"y\"]\nexclude = [{{ c = \"x\" }}]",
            quoted(64)
        );
        assert!(matrix_error(step, &wide).contains("at most 4096 combinations"));

        let dimensions = (0..=crate::config::MAX_MATRIX_DIMENSIONS)
            .map(|i| format!("d{i} = [\"x\"]"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(matrix_error(step, &dimensions).contains("at most 16 dimensions"));

        let rules = vec!["{ a = \"x\" }"; crate::config::MAX_STEPS + 1].join(", ");
        for field in ["include", "exclude"] {
            let matrix = format!("a = [\"x\"]\n{field} = [{rules}]");
            assert!(matrix_error(step, &matrix).contains("at most 256 entries"));
        }

        let amplified =
            format!("name = \"a-{{matrix.i}}\"\ncommand = \"{}\"", "{matrix.v}".repeat(1_000));
        let matrix = format!("i = [\"0\", \"1\"]\nv = [\"{}\"]", "x".repeat(1_000));
        assert!(matrix_error(&amplified, &matrix).contains("at most 256 KiB"));

        let at_limit =
            format!("[[steps]]\n{step}\n[steps.matrix]\na = [{0}]\nb = [{0}]\n", quoted(16));
        let config = crate::config::CiConfig::parse_toml(&at_limit).unwrap();
        assert_eq!(config.steps.len(), crate::config::MAX_STEPS);
    }

    #[test]
    fn rejects_matrix_exclude_value_missing_from_its_dimension() {
        let toml = r#"
[[steps]]
name = "a"
command = "true"
[steps.matrix]
arch = ["x86_64-linux", "aarch64-darwin"]
exclude = [{ arch = "aarch64-darwim" }]
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(toml),
            Err(crate::config::ConfigError::InvalidMatrix { reason, .. })
                if reason.contains("must be listed in its dimension")
        ));
    }

    #[test]
    fn interpolates_matrix_when_branch() {
        let toml = r#"
[[steps]]
name = "release"
command = "true"
when.branch = ["release/{matrix.channel}"]
[steps.matrix]
channel = ["stable", "beta"]
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let context = crate::config::RunContext::push("release/beta");
        let matching: Vec<&str> =
            config.matching_steps(&context).iter().map(|step| step.name.as_str()).collect();
        assert_eq!(matching, vec!["release/beta"]);
    }

    #[test]
    fn parses_when_paths_and_rejects_invalid_ones() {
        let parse = |paths: &str| {
            crate::config::CiConfig::parse_toml(&format!(
                "[[steps]]\nname = \"ios\"\ncommand = \"true\"\nwhen.paths = {paths}\n"
            ))
        };
        let config = parse(r#"["ios/**", "flake.*", "!**/*.md"]"#).unwrap();
        let filter = config.steps[0].when.paths.as_ref().unwrap();
        let matches = |path: &str| filter.matches_any(&[path.to_owned()]);
        assert!(matches("ios/App/View.swift"));
        assert!(matches("flake.lock"));
        assert!(!matches("ios/README.md"));
        assert!(!matches("core/flake.nix"));

        for paths in ["[]", r#"["!docs/**"]"#] {
            assert!(
                matches!(parse(paths), Err(crate::config::ConfigError::InvalidWhenPaths { .. })),
                "{paths}"
            );
        }
        let too_many = vec!["\"a\""; crate::config::MAX_WHEN_PATHS + 1].join(", ");
        assert!(matches!(
            parse(&format!("[{too_many}]")),
            Err(crate::config::ConfigError::InvalidWhenPaths { .. })
        ));
        for path in [
            "",
            "!",
            "/ios/**",
            "../ios/**",
            "ios//x",
            "./ios",
            "ios/",
            "! docs/**",
            "**.rs",
            "!ios**",
            "ios/*.{swift,h}",
        ] {
            assert!(
                matches!(
                    parse(&format!("[\"ios/**\", \"{path}\"]")),
                    Err(crate::config::ConfigError::InvalidWhenPath { .. })
                ),
                "{path}"
            );
        }
        assert!(matches!(parse("\"ios/**\""), Err(crate::config::ConfigError::InvalidToml(_))));
    }

    #[test]
    fn parses_nix_when_and_rejects_what_a_check_cannot_use() {
        let parse = |condition: &str| {
            crate::config::CiConfig::parse_toml(&format!(
                "[nix.when.\"checks.{{system}}.boot\"]\n{condition}\n"
            ))
        };
        let config =
            parse("event = [\"push\"]\nbranch = [\"main\"]\npaths = [\"nix/**\"]").unwrap();
        let system = crate::NixSystem::X86_64Linux;
        let condition = config.nix.condition_for("checks.x86_64-linux.boot", system).unwrap();
        assert_eq!(condition.event, [crate::config::TriggerEvent::Push]);
        assert_eq!(condition.branch, [crate::config::BranchPattern::parse("main").unwrap()]);
        assert!(condition.paths.as_ref().unwrap().matches_any(&["nix/a.nix".to_owned()]));
        assert_eq!(config.nix.condition_for("checks.x86_64-linux.lint", system), None);

        for (condition, message) in [
            ("status = \"always\"", "unknown field `status`"),
            ("schedule = [\"weekly\"]", "unknown field `schedule`"),
            ("event = [\"merge\"]", "unknown variant `merge`"),
            ("branch = [\"refs/pull/1/head\"]", "invalid branch pattern"),
            (
                "paths = []",
                "nix output \"checks.{system}.boot\" has invalid when.paths: must list 1..=64",
            ),
            ("paths = [\"nix/\"]", "has invalid when.paths pattern \"nix/\""),
        ] {
            let error = parse(condition).unwrap_err().to_string();
            assert!(error.contains(message), "{condition}: {error}");
        }
        let max = crate::config::MAX_NIX_CONDITIONS;
        for (count, accepted) in [(max, true), (max + 1, false)] {
            let conditions: Vec<String> = (0..count)
                .map(|index| format!("[nix.when.output-{index}]\nevent = [\"push\"]\n"))
                .collect();
            let parsed = crate::config::CiConfig::parse_toml(&conditions.concat());
            assert_eq!(parsed.is_ok(), accepted, "{count}");
        }
    }

    fn scheduled(name: Option<&str>) -> crate::config::RunContext {
        crate::config::RunContext {
            event: crate::config::TriggerEvent::Schedule,
            ref_name: "refs/heads/main".to_owned(),
            inputs: std::collections::BTreeMap::new(),
            schedule: name.map(str::to_owned),
        }
    }

    fn step_when(when: &str) -> Result<crate::config::CiConfig, crate::config::ConfigError> {
        crate::config::CiConfig::parse_toml(&format!(
            "[[steps]]\nname = \"checks\"\ncommand = \"true\"\n{when}\n"
        ))
    }

    #[test]
    fn a_step_runs_only_for_the_schedules_it_names() {
        let config = crate::config::CiConfig::parse_toml(
            r#"
[[steps]]
name = "weekly"
command = "true"
when.schedule = ["weekly-checks"]

[[steps]]
name = "nightly"
command = "true"
when.schedule = ["batch-images"]

[[steps]]
name = "nightly-and-push"
command = "true"
when.event = ["push", "schedule"]
when.schedule = ["batch-images"]

[[steps]]
name = "every-schedule"
command = "true"
when.event = ["schedule"]

[[steps]]
name = "always"
command = "true"
"#,
        )
        .unwrap();
        for (context, expected) in [
            (scheduled(Some("weekly-checks")), vec!["always", "every-schedule", "weekly"]),
            (
                scheduled(Some("batch-images")),
                vec!["always", "every-schedule", "nightly", "nightly-and-push"],
            ),
            (scheduled(Some("another")), vec!["always", "every-schedule"]),
            (scheduled(None), vec!["always", "every-schedule"]),
            (
                crate::config::RunContext::push("refs/heads/main"),
                vec!["always", "nightly-and-push"],
            ),
            (crate::config::RunContext::pull_request("refs/pull/7/head"), vec!["always"]),
        ] {
            let matching: Vec<&str> =
                config.matching_steps(&context).iter().map(|step| step.name.as_str()).collect();
            assert_eq!(matching, expected, "{context:?}");
        }
    }

    #[test]
    fn rejects_a_schedule_filter_that_can_never_match() {
        for when in
            ["when.schedule = []", "when = { event = [\"push\"], schedule = [\"nightly\"] }"]
        {
            assert!(
                matches!(
                    step_when(when),
                    Err(crate::config::ConfigError::InvalidWhenSchedule { .. })
                ),
                "{when}"
            );
        }
        assert!(matches!(
            step_when("when.schedule = [\"nightly\", \"nightly\"]"),
            Err(crate::config::ConfigError::DuplicateWhenSchedule { .. })
        ));
        let names: Vec<String> = (0..=project_config::TRIGGER_SCHEDULES_MAX)
            .map(|index| format!("\"schedule-{index}\""))
            .collect();
        assert!(matches!(
            step_when(&format!("when.schedule = [{}]", names.join(", "))),
            Err(crate::config::ConfigError::InvalidWhenSchedule { .. })
        ));
    }

    #[test]
    fn a_schedule_filter_needs_the_schedule_in_garimpo_toml() {
        let repo = crate::nix::TempDirGuard::create("garimpo-when-schedule").unwrap();
        let check = |when: &str| step_when(when).unwrap().check_schedules(repo.path());

        let error = check("when.schedule = [\"nightly\"]").unwrap_err();
        assert!(error.to_string().contains("garimpo.toml has no"), "{error}");
        assert_eq!(check("when.event = [\"schedule\"]"), Ok(()));

        std::fs::write(repo.path().join("garimpo.toml"), "not a manifest").unwrap();
        assert!(matches!(
            check("when.schedule = [\"nightly\"]"),
            Err(crate::config::ConfigError::InvalidProjectConfig(_))
        ));
        assert_eq!(check("when.event = [\"schedule\"]"), Ok(()));

        std::fs::write(
            repo.path().join("garimpo.toml"),
            r#"
[project]
slug = "demo"
repo_url = "https://github.com/example/demo"
default_branch = "main"

[[triggers.schedules]]
name = "nightly"
cron = "0 1 * * *"

[[triggers.schedules]]
name = "release-audit"
cron = "0 6 * * 1"
branch = "release/1.0"

[[triggers.schedules]]
cron = "0 12 * * *"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/example/demo-fuzz:main"
binary = "/targets/parser"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256
"#,
        )
        .unwrap();
        for when in [
            "when.schedule = [\"nightly\", \"release-audit\"]",
            "when = { schedule = [\"release-audit\"], branch = [\"release/*\"] }",
        ] {
            assert_eq!(check(when), Ok(()), "{when}");
        }
        assert_eq!(
            check("when.schedule = [\"nigthly\"]"),
            Err(crate::config::ConfigError::UnknownWhenSchedule {
                step: "checks".to_owned(),
                schedule: "nigthly".to_owned(),
                declared: vec!["\"nightly\"".to_owned(), "\"release-audit\"".to_owned()],
            })
        );
        assert_eq!(
            check("when = { schedule = [\"release-audit\"], branch = [\"main\"] }"),
            Err(crate::config::ConfigError::UnreachableWhenSchedule {
                step: "checks".to_owned(),
                schedule: "release-audit".to_owned(),
                branch: "release/1.0".to_owned(),
            })
        );
    }

    #[test]
    fn interpolates_matrix_when_schedule() {
        let config = crate::config::CiConfig::parse_toml(
            r#"
[[steps]]
name = "audit"
command = "true"
when.schedule = ["{matrix.pace}"]
[steps.matrix]
pace = ["nightly", "weekly"]
"#,
        )
        .unwrap();
        let context = scheduled(Some("weekly"));
        let matching: Vec<&str> =
            config.matching_steps(&context).iter().map(|step| step.name.as_str()).collect();
        assert_eq!(matching, ["audit/weekly"]);
    }

    #[test]
    fn interpolates_matrix_when_paths() {
        let config = crate::config::CiConfig::parse_toml(
            r#"
[[steps]]
name = "app"
command = "true"
when.paths = ["apps/{matrix.app}/**"]
[steps.matrix]
app = ["ios", "web"]
"#,
        )
        .unwrap();
        let changed = ["apps/web/index.ts".to_owned()];
        let selected: Vec<&str> = config
            .steps
            .iter()
            .filter(|step| step.when.paths.as_ref().unwrap().matches_any(&changed))
            .map(|step| step.name.as_str())
            .collect();
        assert_eq!(selected, ["app/web"]);
    }

    #[test]
    fn applies_defaults_and_allows_step_overrides() {
        let toml = r#"
[nix]
enabled = false

[defaults]
arch = "x86_64-linux"
timeout_secs = 900
allow_failure = true
labels = ["linux"]
env = { SHARED = "default", OVERRIDE = "default" }
secrets = ["BASE_SECRET"]
working_directory = "packages/app/"
shell = "bash"
when.branch = ["main"]

[[steps]]
name = "inherited"
command = "echo hi"

[[steps]]
name = "overridden"
arch = "aarch64-linux"
timeout_secs = 300
allow_failure = false
labels = ["gpu"]
env = { OVERRIDE = "step", EXTRA = "1" }
secrets = ["EXTRA_SECRET"]
working_directory = "worker"
shell = "dash"
when.event = ["push"]
command = "echo custom"

[[steps]]
name = "argv-step"
secrets = []
command = ["cargo", "test"]
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        assert_eq!(config.steps.len(), 3);

        let inherited = &config.steps[0];
        assert_eq!(
            inherited.arch,
            Some(crate::config::StepArch::System(crate::NixSystem::X86_64Linux))
        );
        assert_eq!(inherited.timeout.as_duration(), std::time::Duration::from_mins(15));
        assert!(inherited.allow_failure);
        assert_eq!(
            inherited.labels.iter().map(crate::config::Label::as_str).collect::<Vec<_>>(),
            ["linux"]
        );
        assert_eq!(
            inherited.env.get(&crate::config::EnvKey::parse("SHARED").unwrap()).map(String::as_str),
            Some("default")
        );
        assert_eq!(
            inherited.secrets.iter().map(crate::config::SecretName::as_str).collect::<Vec<_>>(),
            ["BASE_SECRET"]
        );
        assert_eq!(
            inherited.working_directory.as_ref().map(crate::config::WorkingDirectory::as_str),
            Some("packages/app")
        );
        assert_eq!(inherited.shell, Some(crate::config::StepShell::Bash));
        assert_eq!(inherited.when.branch.len(), 1);
        assert_eq!(inherited.when.event, Vec::<crate::config::TriggerEvent>::new());

        let overridden = &config.steps[1];
        assert_eq!(
            overridden.arch,
            Some(crate::config::StepArch::System(crate::NixSystem::Aarch64Linux))
        );
        assert_eq!(overridden.timeout.as_duration(), std::time::Duration::from_mins(5));
        assert!(!overridden.allow_failure);
        assert_eq!(
            overridden.labels.iter().map(crate::config::Label::as_str).collect::<Vec<_>>(),
            ["linux", "gpu"]
        );
        assert_eq!(
            overridden
                .env
                .get(&crate::config::EnvKey::parse("OVERRIDE").unwrap())
                .map(String::as_str),
            Some("step")
        );
        assert_eq!(
            overridden.env.get(&crate::config::EnvKey::parse("EXTRA").unwrap()).map(String::as_str),
            Some("1")
        );
        assert_eq!(
            overridden.secrets.iter().map(crate::config::SecretName::as_str).collect::<Vec<_>>(),
            ["BASE_SECRET", "EXTRA_SECRET"]
        );
        assert_eq!(
            overridden.working_directory.as_ref().map(crate::config::WorkingDirectory::as_str),
            Some("worker")
        );
        assert_eq!(overridden.shell, Some(crate::config::StepShell::Dash));
        assert_eq!(overridden.when.branch.len(), 1);
        assert_eq!(overridden.when.event, vec![crate::config::TriggerEvent::Push]);

        let argv_step = &config.steps[2];
        assert_eq!(argv_step.secrets, Vec::<crate::config::SecretName>::new());
        assert_eq!(argv_step.shell, None);
    }

    #[test]
    fn resolves_templates_single_multiple_chained_and_retries_override() {
        let toml = r#"
[nix]
enabled = false

[defaults]
retries = 2
env = { A = "defaults", B = "defaults", C = "defaults" }

[templates.base]
needs = ["setup"]
labels = ["linux"]
secrets = ["GHCR_USERNAME", "GHCR_TOKEN"]
when.branch = ["main"]
env = { A = "base", B = "base" }

[templates.chained]
extends = "base"
needs = ["setup", "lint"]
max_attempts = 4
env = { B = "chained" }

[templates.extra]
needs = ["lint", "test"]
labels = ["linux", "deploy"]
retries = 3
working_directory = "deploy"

[[steps]]
name = "setup"
command = "true"

[[steps]]
name = "lint"
command = "true"

[[steps]]
name = "test"
command = "true"

[[steps]]
name = "release"
extends = ["chained", "extra"]
needs = ["test"]
when.event = ["push"]
secrets = ["GHCR_TOKEN", "HOMELAB_REPO_TOKEN"]
env = { C = "step" }
command = "echo release"

[[steps]]
name = "reset-needs"
extends = "chained"
needs = []
command = "echo isolated"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let release = config.steps.iter().find(|s| s.name.as_str() == "release").unwrap();
        assert_eq!(
            release.needs.iter().map(crate::config::StepName::as_str).collect::<Vec<_>>(),
            ["setup", "lint", "test"]
        );
        assert_eq!(
            release.labels.iter().map(crate::config::Label::as_str).collect::<Vec<_>>(),
            ["linux", "deploy"]
        );
        assert_eq!(
            release.secrets.iter().map(crate::config::SecretName::as_str).collect::<Vec<_>>(),
            ["GHCR_USERNAME", "GHCR_TOKEN", "HOMELAB_REPO_TOKEN"]
        );
        assert_eq!(release.max_attempts.get(), 4);
        assert_eq!(release.max_attempts.delayed_retries(), Some(3));
        assert_eq!(
            release.working_directory.as_ref().map(crate::config::WorkingDirectory::as_str),
            Some("deploy")
        );
        assert_eq!(release.when.branch.len(), 1);
        assert_eq!(release.when.event, vec![crate::config::TriggerEvent::Push]);
        assert_eq!(
            release.env.get(&crate::config::EnvKey::parse("A").unwrap()).map(String::as_str),
            Some("base")
        );
        assert_eq!(
            release.env.get(&crate::config::EnvKey::parse("B").unwrap()).map(String::as_str),
            Some("chained")
        );
        assert_eq!(
            release.env.get(&crate::config::EnvKey::parse("C").unwrap()).map(String::as_str),
            Some("step")
        );

        let reset = config.steps.iter().find(|s| s.name.as_str() == "reset-needs").unwrap();
        assert_eq!(reset.needs, Vec::<crate::config::StepName>::new());
        assert_eq!(reset.max_attempts.get(), 4);
        assert_eq!(reset.max_attempts.delayed_retries(), None);
    }

    #[test]
    fn rejects_unknown_templates_cycles_depth_and_unknown_fields() {
        let missing_from_step = r#"
[[steps]]
name = "deploy"
extends = "nope"
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(missing_from_step),
            Err(crate::config::ConfigError::UnknownTemplate { owner, template })
                if owner.contains("deploy") && template == "nope"
        ));

        let missing_from_template = r#"
[templates.a]
extends = "missing"
[[steps]]
name = "run"
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(missing_from_template),
            Err(crate::config::ConfigError::UnknownTemplate { owner, template })
                if owner.contains('a') && template == "missing"
        ));

        let cycle = r#"
[templates.a]
extends = "b"
[templates.b]
extends = "a"
[[steps]]
name = "run"
extends = "a"
command = "true"
"#;
        assert!(matches!(
            crate::config::CiConfig::parse_toml(cycle),
            Err(crate::config::ConfigError::TemplateCycle(nodes)) if nodes.len() >= 3
        ));

        let mut deep_ok =
            String::from("[nix]\nenabled = false\n[templates.t1]\narch = \"x86_64\"\n");
        for i in 2..=crate::config::MAX_TEMPLATE_DEPTH {
            std::fmt::Write::write_fmt(
                &mut deep_ok,
                format_args!("[templates.t{i}]\nextends = \"t{}\"\n", i - 1),
            )
            .unwrap();
        }
        std::fmt::Write::write_fmt(
            &mut deep_ok,
            format_args!(
                "[[steps]]\nname = \"ok\"\nextends = \"t{}\"\ncommand = \"true\"\n",
                crate::config::MAX_TEMPLATE_DEPTH
            ),
        )
        .unwrap();
        assert!(crate::config::CiConfig::parse_toml(&deep_ok).is_ok());

        let mut too_deep = deep_ok;
        std::fmt::Write::write_fmt(
            &mut too_deep,
            format_args!(
                "[templates.t{}]\nextends = \"t{}\"\n",
                crate::config::MAX_TEMPLATE_DEPTH + 1,
                crate::config::MAX_TEMPLATE_DEPTH
            ),
        )
        .unwrap();
        assert!(matches!(
            crate::config::CiConfig::parse_toml(&too_deep),
            Err(crate::config::ConfigError::TemplateDepthExceeded { max_depth, .. })
                if max_depth == crate::config::MAX_TEMPLATE_DEPTH
        ));

        let unknown_in_defaults = "[defaults]\nnot_a_field = true\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unknown_in_defaults),
            Err(crate::config::ConfigError::InvalidToml(_))
        ));

        let unknown_in_template = "[templates.a]\ncommand = \"true\"\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(unknown_in_template),
            Err(crate::config::ConfigError::InvalidToml(_))
        ));
    }

    #[test]
    fn interpolates_matrix_placeholders_in_inherited_template_fields() {
        let toml = r#"
[nix]
enabled = false

[templates.pkg]
needs = ["prep-{matrix.pkg}"]
working_directory = "packages/{matrix.pkg}"
shell = "{matrix.shell}"
env = { PKG = "{matrix.pkg}" }

[[steps]]
name = "prep-web"
command = "true"

[[steps]]
name = "prep-api"
command = "true"

[[steps]]
name = "test"
extends = "pkg"
command = "echo {matrix.pkg}"
[steps.matrix]
pkg = ["web", "api"]
shell = ["bash"]
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let web = config.steps.iter().find(|s| s.name.as_str() == "test/web/bash").unwrap();
        assert_eq!(
            web.needs.iter().map(crate::config::StepName::as_str).collect::<Vec<_>>(),
            ["prep-web"]
        );
        assert_eq!(
            web.working_directory.as_ref().map(crate::config::WorkingDirectory::as_str),
            Some("packages/web")
        );
        assert_eq!(web.shell, Some(crate::config::StepShell::Bash));
        assert_eq!(
            web.env.get(&crate::config::EnvKey::parse("PKG").unwrap()).map(String::as_str),
            Some("web")
        );
        assert_eq!(
            web.action,
            crate::config::StepAction::Command(crate::config::CommandSpec::Shell(
                "echo web".to_owned()
            ))
        );
    }

    #[test]
    fn validates_working_directory_and_shell_presets() {
        for bad_dir in ["/etc", "../escape", "sub/../escape", ".git", "sub/.git", "a\\b", "a\nb"] {
            let toml = format!(
                "[[steps]]\nname = \"s\"\nworking_directory = {bad_dir:?}\ncommand = \"true\"\n"
            );
            assert!(
                matches!(
                    crate::config::CiConfig::parse_toml(&toml),
                    Err(crate::config::ConfigError::InvalidWorkingDirectory { .. })
                ),
                "{bad_dir:?}"
            );
        }

        for (raw, expected) in [
            ("sh", crate::config::StepShell::Sh),
            ("bash", crate::config::StepShell::Bash),
            ("dash", crate::config::StepShell::Dash),
            ("zsh", crate::config::StepShell::Zsh),
        ] {
            let toml = format!("[[steps]]\nname = \"s\"\nshell = \"{raw}\"\ncommand = \"true\"\n");
            let config = crate::config::CiConfig::parse_toml(&toml).unwrap();
            assert_eq!(config.steps[0].shell, Some(expected));
        }

        let bad_shell = "[[steps]]\nname = \"s\"\nshell = \"fish\"\ncommand = \"true\"\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(bad_shell),
            Err(crate::config::ConfigError::InvalidShell { .. })
        ));

        let shell_with_argv =
            "[[steps]]\nname = \"s\"\nshell = \"bash\"\ncommand = [\"echo\", \"hi\"]\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(shell_with_argv),
            Err(crate::config::ConfigError::InvalidShell { .. })
        ));

        let shell_with_nix_run = "[[steps]]\nname = \"s\"\nshell = \"bash\"\nnix_run = \".#dev\"\n";
        assert!(matches!(
            crate::config::CiConfig::parse_toml(shell_with_nix_run),
            Err(crate::config::ConfigError::InvalidShell { .. })
        ));
    }

    #[test]
    fn rejects_builtin_garimpo_context_env_keys_and_secret_names() {
        let builtin_keys = [
            "GARIMPO_SHA",
            "GARIMPO_REF",
            "GARIMPO_REF_NAME",
            "GARIMPO_SCHEDULE",
            "GARIMPO_EVENT",
            "GARIMPO_PR_NUMBER",
            "GARIMPO_RUN_ID",
            "GARIMPO_JOB_ID",
            "GARIMPO_JOB_NAME",
            "GARIMPO_JOB_ATTEMPT",
            "GARIMPO_ACTOR",
            "GARIMPO_REPOSITORY",
            "GARIMPO_PROJECT_SLUG",
            "GARIMPO_DEFAULT_BRANCH",
            crate::step_summary::GARIMPO_REPLACES_WORKER_ENV,
        ];
        for key in builtin_keys {
            assert!(crate::config::is_reserved_env_key(key), "{key}");
            assert!(
                matches!(
                    crate::config::EnvKey::parse(key),
                    Err(crate::config::ConfigError::InvalidEnvKey { .. })
                ),
                "EnvKey::parse should reject {key}"
            );
            assert!(
                matches!(
                    crate::config::SecretName::parse(key),
                    Err(crate::config::ConfigError::InvalidSecretName { .. })
                ),
                "SecretName::parse should reject {key}"
            );
        }
    }

    #[test]
    fn strips_heads_and_tags_prefixes_for_short_ref_name() {
        for (ref_name, expected) in [
            ("refs/heads/main", Some("main")),
            ("refs/heads/feat/ci-vars", Some("feat/ci-vars")),
            ("refs/tags/v1.2.3", Some("v1.2.3")),
            ("refs/pull/42/head", Some("refs/pull/42/head")),
            ("main", Some("main")),
            ("refs/heads/", None),
            ("refs/tags/", None),
            ("", None),
        ] {
            let context = crate::config::RunContext::push(ref_name);
            assert_eq!(context.short_ref_name(), expected, "{ref_name:?}");
        }
    }
}
