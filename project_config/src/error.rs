#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    errors: Vec<ValidationError>,
}

impl ParseError {
    pub(crate) fn new(errors: Vec<ValidationError>) -> Self {
        assert!(!errors.is_empty(), "parse error must contain at least one validation error");
        Self { errors }
    }

    pub(crate) fn single(error: ValidationError) -> Self {
        Self::new(vec![error])
    }

    #[must_use]
    pub fn into_vec(self) -> Vec<ValidationError> {
        self.errors
    }
}

impl From<ValidationError> for ParseError {
    fn from(error: ValidationError) -> Self {
        Self::single(error)
    }
}

impl std::ops::Deref for ParseError {
    type Target = [ValidationError];

    fn deref(&self) -> &Self::Target {
        &self.errors
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        assert!(!self.errors.is_empty(), "parse error must contain at least one validation error");
        for (index, error) in self.errors.iter().enumerate() {
            if index > 0 {
                formatter.write_str("; ")?;
            }
            std::fmt::Display::fmt(error, formatter)?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    ConfigTooLarge { bytes: usize, max: usize },
    Syntax { message: String },
    InvalidSlug { value: String },
    InvalidRepoUrl { value: String },
    InvalidDefaultBranch { value: String },
    InvalidDescription,
    InvalidTriggerBranch { path: String, value: String },
    DuplicateTriggerBranch { path: String, branch: String },
    TooManyTriggerBranches { count: usize, max: usize },
    InvalidTriggerTag { path: String, value: String },
    DuplicateTriggerTag { path: String, tag: String },
    TooManyTriggerTags { count: usize, max: usize },
    TooManyTriggerSchedules { count: usize, max: usize },
    InvalidTriggerScheduleName { path: String, value: String },
    DuplicateTriggerScheduleName { path: String, name: String },
    InvalidTriggerScheduleCron { path: String, value: String, reason: String },
    TriggerScheduleIntervalTooShort { path: String, value: String, min_minutes: u8 },
    InvalidTriggerScheduleBranch { path: String, value: String },
    InvalidTriggerScheduleTimeZone { path: String, value: String },
    DuplicateTriggerSchedule { path: String },
    EmptyTriggerCommentPrefixes,
    TooManyTriggerCommentPrefixes { count: usize, max: usize },
    InvalidTriggerCommentPrefix { path: String, value: String },
    DuplicateTriggerCommentPrefix { path: String, prefix: String },
    EmptyTriggerCommentCommands,
    DuplicateTriggerCommentCommand { path: String, command: &'static str },
    TooManyTriggerCommentAllowedSteps { count: usize, max: usize },
    InvalidTriggerCommentAllowedStep { path: String, value: String },
    DuplicateTriggerCommentAllowedStep { path: String, step: String },
    TriggerCommentAllowedStepsDisabled,
    NoTargetsOrSchedules,
    TooManyTargets { count: usize, max: usize },
    DuplicateTargetName { path: String, name: String },
    InvalidTargetName { path: String, value: String },
    InvalidImage { path: String, value: String },
    InvalidBinaryPath { path: String, value: String },
    InvalidSeedCorpusDir { path: String, value: String },
    InvalidNixFlakeAttr { path: String, value: String },
    InvalidPackageName { path: String, value: String },
    InvalidMutationDirectory { path: String, value: String },
    MutationFieldNotAllowed { path: String, field: &'static str, tool: &'static str },
    InvalidScopeArg { path: String, value: String },
    TooManyScopeArgs { path: String, count: usize, max: usize },
    OutOfBounds { path: String, value: u32, min: u32, max: u32 },
    UnknownMutationDiffTarget { path: String, value: String },
    TooManyPriorityPathPrefixes { count: usize, max: usize },
    InvalidPriorityPathPrefix { path: String, value: String },
    DuplicatePriorityPathPrefix { path: String, prefix: String },
    InvalidLabel { path: String, value: String },
}

const ERROR_VALUE_PREVIEW_BYTES_MAX: usize = 64;

fn preview_value(value: &str) -> &str {
    if value.len() <= ERROR_VALUE_PREVIEW_BYTES_MAX {
        return value;
    }
    let mut end = ERROR_VALUE_PREVIEW_BYTES_MAX;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConfigTooLarge { bytes, max } => {
                write!(formatter, "garimpo.toml is {bytes} bytes, exceeding maximum {max}")
            },
            Self::Syntax { message } => write!(formatter, "invalid garimpo.toml: {message}"),
            Self::InvalidSlug { value } => write!(
                formatter,
                "project.slug {:?} must be 1..={} kebab-case ASCII characters",
                preview_value(value),
                crate::validate::SLUG_MAX_LEN,
            ),
            Self::InvalidRepoUrl { value } => write!(
                formatter,
                "project.repo_url {:?} must be a valid https:// URL",
                preview_value(value),
            ),
            Self::InvalidDefaultBranch { value } => write!(
                formatter,
                "project.default_branch {:?} must be a valid branch name",
                preview_value(value),
            ),
            Self::InvalidDescription => write!(
                formatter,
                "project.description must be non-blank and at most {} bytes",
                crate::validate::DESCRIPTION_MAX_LEN,
            ),
            Self::InvalidTriggerBranch { path, value } => {
                write!(
                    formatter,
                    "{path} {:?} must be a valid branch pattern",
                    preview_value(value)
                )
            },
            Self::DuplicateTriggerBranch { path, branch } => {
                write!(formatter, "{path} duplicates trigger branch {:?}", preview_value(branch))
            },
            Self::TooManyTriggerBranches { count, max } => {
                write!(formatter, "triggers.branches has {count} entries, exceeding maximum {max}")
            },
            Self::InvalidTriggerTag { path, value } => {
                write!(formatter, "{path} {:?} must be a valid tag pattern", preview_value(value))
            },
            Self::DuplicateTriggerTag { path, tag } => {
                write!(formatter, "{path} duplicates trigger tag {:?}", preview_value(tag))
            },
            Self::TooManyTriggerTags { count, max } => {
                write!(formatter, "triggers.tags has {count} entries, exceeding maximum {max}")
            },
            Self::TooManyTriggerSchedules { count, max } => {
                write!(formatter, "triggers.schedules has {count} entries, exceeding maximum {max}")
            },
            Self::InvalidTriggerScheduleName { path, value } => write!(
                formatter,
                "{path} {:?} must be non-blank, free of control characters, and at most {} bytes",
                preview_value(value),
                crate::validate::TRIGGER_SCHEDULE_NAME_MAX_LEN,
            ),
            Self::DuplicateTriggerScheduleName { path, name } => {
                write!(
                    formatter,
                    "{path} duplicates trigger schedule name {:?}",
                    preview_value(name)
                )
            },
            Self::InvalidTriggerScheduleCron { path, value, reason } => write!(
                formatter,
                "{path} {:?} is not a valid 5-field POSIX cron expression: {reason}",
                preview_value(value),
            ),
            Self::TriggerScheduleIntervalTooShort { path, value, min_minutes } => write!(
                formatter,
                "{path} {:?} fires more frequently than the minimum {min_minutes}-minute interval",
                preview_value(value),
            ),
            Self::InvalidTriggerScheduleBranch { path, value } => {
                write!(formatter, "{path} {:?} must be a valid branch name", preview_value(value))
            },
            Self::InvalidTriggerScheduleTimeZone { path, value } => write!(
                formatter,
                "{path} {:?} must be a valid IANA time zone name",
                preview_value(value),
            ),
            Self::DuplicateTriggerSchedule { path } => write!(
                formatter,
                "{path} duplicates an earlier schedule with the same cron, branch, and time_zone",
            ),
            Self::EmptyTriggerCommentPrefixes => formatter
                .write_str("triggers.comments.prefixes must list at least one command prefix"),
            Self::TooManyTriggerCommentPrefixes { count, max } => write!(
                formatter,
                "triggers.comments.prefixes has {count} entries, exceeding maximum {max}",
            ),
            Self::InvalidTriggerCommentPrefix { path, value } => write!(
                formatter,
                "{path} {:?} must be 1..={} printable ASCII chars starting with '/'",
                preview_value(value),
                crate::validate::TRIGGER_COMMENT_PREFIX_MAX_LEN,
            ),
            Self::DuplicateTriggerCommentPrefix { path, prefix } => write!(
                formatter,
                "{path} duplicates comment command prefix {:?}",
                preview_value(prefix),
            ),
            Self::EmptyTriggerCommentCommands => formatter.write_str(
                "triggers.comments.commands must list at least one command when enabled",
            ),
            Self::DuplicateTriggerCommentCommand { path, command } => {
                write!(formatter, "{path} duplicates comment command {command:?}")
            },
            Self::TooManyTriggerCommentAllowedSteps { count, max } => write!(
                formatter,
                "triggers.comments.allowed_steps has {count} entries, exceeding maximum {max}",
            ),
            Self::InvalidTriggerCommentAllowedStep { path, value } => write!(
                formatter,
                "{path} {:?} must be a valid ci.toml step name",
                preview_value(value),
            ),
            Self::DuplicateTriggerCommentAllowedStep { path, step } => write!(
                formatter,
                "{path} duplicates comment allowed step {:?}",
                preview_value(step),
            ),
            Self::TriggerCommentAllowedStepsDisabled => formatter.write_str(
                "triggers.comments.allowed_steps cannot be set when allow_steps is false",
            ),
            Self::NoTargetsOrSchedules => formatter.write_str(
                "config must declare at least one fuzz_targets, mutation_targets or \
                 triggers.schedules entry",
            ),
            Self::TooManyTargets { count, max } => {
                write!(formatter, "config declares {count} targets, exceeding maximum {max}")
            },
            Self::DuplicateTargetName { path, name } => {
                write!(formatter, "{path} duplicates target name {:?}", preview_value(name))
            },
            Self::InvalidTargetName { path, value } => write!(
                formatter,
                "{path} {:?} must be 1..={} lowercase ASCII identifier/kebab/snake chars",
                preview_value(value),
                crate::validate::TARGET_NAME_MAX_LEN,
            ),
            Self::InvalidImage { path, value } => write!(
                formatter,
                "{path} {:?} must be a valid OCI image reference",
                preview_value(value),
            ),
            Self::InvalidBinaryPath { path, value } => write!(
                formatter,
                "{path} {:?} must be an absolute container file path",
                preview_value(value),
            ),
            Self::InvalidSeedCorpusDir { path, value } => write!(
                formatter,
                "{path} {:?} must be an absolute container directory path",
                preview_value(value),
            ),
            Self::InvalidNixFlakeAttr { path, value } => write!(
                formatter,
                "{path} {:?} must be a valid Nix flake attribute",
                preview_value(value),
            ),
            Self::InvalidPackageName { path, value } => write!(
                formatter,
                "{path} {:?} must be a valid Cargo package name",
                preview_value(value),
            ),
            Self::InvalidMutationDirectory { path, value } => write!(
                formatter,
                "{path} {:?} must be a valid relative directory path of at most {} bytes",
                preview_value(value),
                crate::validate::PRIORITY_PATH_PREFIX_MAX_LEN,
            ),
            Self::MutationFieldNotAllowed { path, field, tool } => {
                write!(formatter, "{path} ({field}) is not allowed when tool is {tool:?}")
            },
            Self::InvalidScopeArg { path, value } => write!(
                formatter,
                "{path} {:?} must be a non-blank allowed scope argument",
                preview_value(value),
            ),
            Self::TooManyScopeArgs { path, count, max } => {
                write!(formatter, "{path} has {count} entries, exceeding maximum {max}")
            },
            Self::OutOfBounds { path, value, min, max } => {
                write!(formatter, "{path} value {value} is outside allowed range {min}..={max}")
            },
            Self::UnknownMutationDiffTarget { path, value } => write!(
                formatter,
                "{path} {:?} must reference a declared mutation_targets entry",
                preview_value(value),
            ),
            Self::TooManyPriorityPathPrefixes { count, max } => write!(
                formatter,
                "mutation_triage.priority_path_prefixes has {count} entries, exceeding maximum \
                 {max}",
            ),
            Self::InvalidPriorityPathPrefix { path, value } => write!(
                formatter,
                "{path} {:?} must be a valid relative path prefix of at most {} bytes",
                preview_value(value),
                crate::validate::PRIORITY_PATH_PREFIX_MAX_LEN,
            ),
            Self::DuplicatePriorityPathPrefix { path, prefix } => write!(
                formatter,
                "{path} duplicates priority path prefix {:?}",
                preview_value(prefix),
            ),
            Self::InvalidLabel { path, value } => write!(
                formatter,
                "{path} {:?} must be a GitHub label name of 1..={} characters, without control \
                 characters or spaces at the ends",
                preview_value(value),
                crate::validate::LABEL_MAX_CHARS,
            ),
        }
    }
}

impl std::error::Error for ValidationError {}
