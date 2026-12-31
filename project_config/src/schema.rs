#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectConfig {
    pub(crate) project: ProjectMetadata,
    pub(crate) triggers: TriggerPolicy,
    pub(crate) fuzz_targets: Vec<FuzzTarget>,
    pub(crate) mutation_targets: Vec<MutationTarget>,
    pub(crate) mutation_diff: Option<MutationDiffConfig>,
    pub(crate) mutation_triage: MutationTriageConfig,
    pub(crate) machine_minutes: Option<MachineMinutesConfig>,
}

impl ProjectConfig {
    #[must_use]
    pub const fn project(&self) -> &ProjectMetadata {
        &self.project
    }

    #[must_use]
    pub const fn triggers(&self) -> &TriggerPolicy {
        &self.triggers
    }

    #[must_use]
    pub fn fuzz_targets(&self) -> &[FuzzTarget] {
        &self.fuzz_targets
    }

    #[must_use]
    pub fn mutation_targets(&self) -> &[MutationTarget] {
        &self.mutation_targets
    }

    #[must_use]
    pub const fn mutation_diff(&self) -> Option<&MutationDiffConfig> {
        self.mutation_diff.as_ref()
    }

    #[must_use]
    pub const fn mutation_triage(&self) -> &MutationTriageConfig {
        &self.mutation_triage
    }

    #[must_use]
    pub const fn machine_minutes(&self) -> Option<&MachineMinutesConfig> {
        self.machine_minutes.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectMetadata {
    pub(crate) slug: String,
    pub(crate) repo_url: String,
    pub(crate) default_branch: String,
    pub(crate) description: Option<String>,
}

impl ProjectMetadata {
    #[must_use]
    pub fn slug(&self) -> &str {
        &self.slug
    }

    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub fn matches_github_project(&self, slug: &str, repo_url: &str) -> bool {
        self.slug == slug
            && crate::normalize_repo_url(&self.repo_url)
                .is_some_and(|url| url.eq_ignore_ascii_case(repo_url))
    }

    #[must_use]
    pub fn default_branch(&self) -> &str {
        &self.default_branch
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TriggerPolicy {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) on_push: Option<bool>,
    pub(crate) on_pull_request: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) on_draft_pull_request: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) on_tag: Option<bool>,
    pub(crate) branches: Vec<String>,
    pub(crate) tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) schedules: Vec<TriggerSchedule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) comments: Option<CommentTriggerConfig>,
}

impl TriggerPolicy {
    #[must_use]
    pub const fn on_push(&self) -> bool {
        matches!(self.on_push, Some(true))
    }

    #[must_use]
    pub const fn on_pull_request(&self) -> bool {
        self.on_pull_request
    }

    #[must_use]
    pub const fn on_draft_pull_request(&self) -> bool {
        self.on_draft_pull_request
    }

    #[must_use]
    pub const fn on_tag(&self) -> bool {
        matches!(self.on_tag, Some(true))
    }

    #[must_use]
    pub fn branches(&self) -> &[String] {
        &self.branches
    }

    #[must_use]
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    #[must_use]
    pub fn schedules(&self) -> &[TriggerSchedule] {
        &self.schedules
    }

    #[must_use]
    pub const fn comments(&self) -> Option<&CommentTriggerConfig> {
        self.comments.as_ref()
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize, serde::Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CommentCommandKind {
    Retest,
    Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedCommentCommand {
    Retest,
    TestAll,
    TestStep { step: String },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CommentTriggerConfig {
    pub(crate) enabled: bool,
    pub(crate) prefixes: Vec<String>,
    pub(crate) commands: Vec<CommentCommandKind>,
    pub(crate) allow_steps: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) allowed_steps: Vec<String>,
}

impl CommentTriggerConfig {
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn prefixes(&self) -> &[String] {
        &self.prefixes
    }

    #[must_use]
    pub fn commands(&self) -> &[CommentCommandKind] {
        &self.commands
    }

    #[must_use]
    pub const fn allow_steps(&self) -> bool {
        self.allow_steps
    }

    #[must_use]
    pub fn allowed_steps(&self) -> &[String] {
        &self.allowed_steps
    }

    #[must_use]
    pub fn parse_command(&self, line: &str) -> Option<ParsedCommentCommand> {
        if !self.enabled {
            return None;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.len() > crate::webhook::COMMENT_COMMAND_LINE_MAX_LEN {
            return None;
        }
        let remainder = self.strip_configured_prefix(trimmed)?;
        let mut tokens = remainder.split_ascii_whitespace();
        let command = tokens.next()?;
        let argument = tokens.next();
        if tokens.next().is_some() {
            return None;
        }
        match (command, argument) {
            ("retest", None) if self.commands.contains(&CommentCommandKind::Retest) => {
                Some(ParsedCommentCommand::Retest)
            },
            ("test", None | Some("all")) if self.commands.contains(&CommentCommandKind::Test) => {
                Some(ParsedCommentCommand::TestAll)
            },
            ("test", Some(step))
                if self.commands.contains(&CommentCommandKind::Test)
                    && self.allow_steps
                    && crate::validate::is_valid_comment_step_name(step)
                    && (self.allowed_steps.is_empty()
                        || self.allowed_steps.iter().any(|allowed| allowed == step)) =>
            {
                Some(ParsedCommentCommand::TestStep { step: step.to_owned() })
            },
            _ => None,
        }
    }

    fn strip_configured_prefix<'a>(&self, trimmed: &'a str) -> Option<&'a str> {
        for prefix in &self.prefixes {
            let Some(rest) = trimmed.strip_prefix(prefix.as_str()) else {
                continue;
            };
            if prefix.ends_with('/') {
                if !rest.is_empty() && !rest.as_bytes()[0].is_ascii_whitespace() {
                    return Some(rest);
                }
            } else if let Some(first) = rest.as_bytes().first()
                && first.is_ascii_whitespace()
            {
                return Some(rest.trim_start());
            }
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TriggerSchedule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    pub(crate) cron: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) branch: Option<String>,
    pub(crate) time_zone: String,
}

impl TriggerSchedule {
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    #[must_use]
    pub fn cron(&self) -> &str {
        &self.cron
    }

    #[must_use]
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    #[must_use]
    pub fn time_zone(&self) -> &str {
        &self.time_zone
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FuzzTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) binary: String,
    pub(crate) nix_flake_attr: Option<String>,
    pub(crate) seed_corpus_dir: Option<String>,
    pub(crate) max_len: Option<u32>,
    pub(crate) timeout_seconds: Option<u32>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ci_slot_weight: Option<u32>,
    pub(crate) idle_eligible: bool,
    pub(crate) stop_on_crash: bool,
}

impl FuzzTarget {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    #[must_use]
    pub fn binary(&self) -> &str {
        &self.binary
    }

    #[must_use]
    pub fn nix_flake_attr(&self) -> Option<&str> {
        self.nix_flake_attr.as_deref()
    }

    #[must_use]
    pub fn seed_corpus_dir(&self) -> Option<&str> {
        self.seed_corpus_dir.as_deref()
    }

    #[must_use]
    pub const fn max_len(&self) -> Option<u32> {
        self.max_len
    }

    #[must_use]
    pub const fn timeout_seconds(&self) -> Option<u32> {
        self.timeout_seconds
    }

    #[must_use]
    pub const fn default_duration_seconds(&self) -> u32 {
        self.default_duration_seconds
    }

    #[must_use]
    pub const fn cpu_millicores(&self) -> u32 {
        self.cpu_millicores
    }

    #[must_use]
    pub const fn memory_mib(&self) -> u32 {
        self.memory_mib
    }

    #[must_use]
    pub const fn ci_slot_weight(&self) -> Option<u32> {
        self.ci_slot_weight
    }

    #[must_use]
    pub const fn idle_eligible(&self) -> bool {
        self.idle_eligible
    }

    #[must_use]
    pub const fn stop_on_crash(&self) -> bool {
        self.stop_on_crash
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub(crate) enum MutationTargetTool {
    CargoMutants {
        package: Option<String>,
    },
    Stryker {
        #[serde(skip_serializing_if = "Option::is_none")]
        directory: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MutationTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) nix_flake_attr: Option<String>,
    #[serde(flatten)]
    pub(crate) tool_config: MutationTargetTool,
    pub(crate) scope: Vec<String>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) default_overrun_policy: OverrunPolicy,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ci_slot_weight: Option<u32>,
}

impl MutationTarget {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    #[must_use]
    pub fn nix_flake_attr(&self) -> Option<&str> {
        self.nix_flake_attr.as_deref()
    }

    #[must_use]
    pub const fn tool(&self) -> MutationTool {
        match self.tool_config {
            MutationTargetTool::CargoMutants { .. } => MutationTool::CargoMutants,
            MutationTargetTool::Stryker { .. } => MutationTool::Stryker,
        }
    }

    #[must_use]
    pub fn package(&self) -> Option<&str> {
        match &self.tool_config {
            MutationTargetTool::CargoMutants { package } => package.as_deref(),
            MutationTargetTool::Stryker { .. } => None,
        }
    }

    #[must_use]
    pub fn directory(&self) -> Option<&str> {
        match &self.tool_config {
            MutationTargetTool::CargoMutants { .. } => None,
            MutationTargetTool::Stryker { directory } => directory.as_deref(),
        }
    }

    #[must_use]
    pub fn scope(&self) -> &[String] {
        &self.scope
    }

    #[must_use]
    pub const fn default_duration_seconds(&self) -> u32 {
        self.default_duration_seconds
    }

    #[must_use]
    pub const fn default_overrun_policy(&self) -> OverrunPolicy {
        self.default_overrun_policy
    }

    #[must_use]
    pub const fn cpu_millicores(&self) -> u32 {
        self.cpu_millicores
    }

    #[must_use]
    pub const fn memory_mib(&self) -> u32 {
        self.memory_mib
    }

    #[must_use]
    pub const fn ci_slot_weight(&self) -> Option<u32> {
        self.ci_slot_weight
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MutationDiffConfig {
    pub(crate) enabled: bool,
    pub(crate) target: String,
    pub(crate) timeout_seconds: u32,
    pub(crate) fail_on_survivor: bool,
}

impl MutationDiffConfig {
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    #[must_use]
    pub const fn timeout_seconds(&self) -> u32 {
        self.timeout_seconds
    }

    #[must_use]
    pub const fn fail_on_survivor(&self) -> bool {
        self.fail_on_survivor
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct MutationTriageConfig {
    pub(crate) priority_path_prefixes: Vec<String>,
}

impl MutationTriageConfig {
    #[must_use]
    pub fn priority_path_prefixes(&self) -> &[String] {
        &self.priority_path_prefixes
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MachineMinutesConfig {
    pub(crate) max_increase: u32,
    pub(crate) accept_label: String,
}

impl MachineMinutesConfig {
    #[must_use]
    pub const fn max_increase(&self) -> u32 {
        self.max_increase
    }

    #[must_use]
    pub fn accept_label(&self) -> &str {
        &self.accept_label
    }

    #[must_use]
    pub fn accepts<'label>(&self, labels: impl IntoIterator<Item = &'label str>) -> bool {
        let accept_label = self.accept_label.to_lowercase();
        labels.into_iter().any(|label| label.to_lowercase() == accept_label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MutationTool {
    CargoMutants,
    Stryker,
}

impl MutationTool {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CargoMutants => "cargo_mutants",
            Self::Stryker => "stryker",
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::CargoMutants => "cargo-mutants",
            Self::Stryker => "stryker",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "cargo_mutants" => Some(Self::CargoMutants),
            "stryker" => Some(Self::Stryker),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrunPolicy {
    KillAtEnd,
    AllowOverrun,
    PushNext,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawProjectConfig {
    pub(crate) project: RawProjectMetadata,
    #[serde(default)]
    pub(crate) triggers: RawTriggerPolicy,
    #[serde(default)]
    pub(crate) fuzz_targets: Vec<RawFuzzTarget>,
    #[serde(default)]
    pub(crate) mutation_targets: Vec<RawMutationTarget>,
    #[serde(default)]
    pub(crate) mutation_diff: Option<RawMutationDiffConfig>,
    #[serde(default)]
    pub(crate) mutation_triage: RawMutationTriageConfig,
    #[serde(default)]
    pub(crate) machine_minutes: Option<RawMachineMinutesConfig>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawProjectMetadata {
    pub(crate) slug: String,
    pub(crate) repo_url: String,
    pub(crate) default_branch: String,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawTriggerPolicy {
    #[serde(default)]
    pub(crate) on_push: Option<bool>,
    #[serde(default)]
    pub(crate) on_pull_request: bool,
    #[serde(default)]
    pub(crate) on_draft_pull_request: bool,
    #[serde(default)]
    pub(crate) on_tag: Option<bool>,
    #[serde(default)]
    pub(crate) branches: Vec<String>,
    #[serde(default)]
    pub(crate) tags: Vec<String>,
    #[serde(default)]
    pub(crate) schedules: Vec<RawTriggerSchedule>,
    #[serde(default)]
    pub(crate) comments: Option<RawCommentTriggerConfig>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawCommentTriggerConfig {
    #[serde(default = "default_comment_trigger_enabled")]
    pub(crate) enabled: bool,
    #[serde(default = "default_comment_prefixes")]
    pub(crate) prefixes: Vec<String>,
    #[serde(default = "default_comment_commands")]
    pub(crate) commands: Vec<CommentCommandKind>,
    #[serde(default = "default_comment_allow_steps")]
    pub(crate) allow_steps: bool,
    #[serde(default)]
    pub(crate) allowed_steps: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawTriggerSchedule {
    #[serde(default)]
    pub(crate) name: Option<String>,
    pub(crate) cron: String,
    #[serde(default)]
    pub(crate) branch: Option<String>,
    #[serde(default = "default_schedule_time_zone")]
    pub(crate) time_zone: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawFuzzTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) binary: String,
    pub(crate) nix_flake_attr: Option<String>,
    pub(crate) seed_corpus_dir: Option<String>,
    pub(crate) max_len: Option<u32>,
    pub(crate) timeout_seconds: Option<u32>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
    #[serde(default)]
    pub(crate) ci_slot_weight: Option<u32>,
    #[serde(default)]
    pub(crate) idle_eligible: bool,
    #[serde(default = "default_stop_on_crash")]
    pub(crate) stop_on_crash: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawMutationTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) nix_flake_attr: Option<String>,
    pub(crate) tool: MutationTool,
    pub(crate) package: Option<String>,
    pub(crate) directory: Option<String>,
    #[serde(default)]
    pub(crate) scope: Vec<String>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) default_overrun_policy: OverrunPolicy,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
    #[serde(default)]
    pub(crate) ci_slot_weight: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawMutationDiffConfig {
    #[serde(default)]
    pub(crate) enabled: bool,
    pub(crate) target: String,
    #[serde(default = "default_mutation_diff_timeout_seconds")]
    pub(crate) timeout_seconds: u32,
    #[serde(default)]
    pub(crate) fail_on_survivor: bool,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawMutationTriageConfig {
    #[serde(default)]
    pub(crate) priority_path_prefixes: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawMachineMinutesConfig {
    #[serde(default = "default_machine_minutes_max_increase")]
    pub(crate) max_increase: u32,
    #[serde(default = "default_machine_minutes_accept_label")]
    pub(crate) accept_label: String,
}

const fn default_stop_on_crash() -> bool {
    true
}

const fn default_mutation_diff_timeout_seconds() -> u32 {
    crate::validate::MUTATION_DIFF_TIMEOUT_SECONDS_DEFAULT
}

const fn default_machine_minutes_max_increase() -> u32 {
    crate::validate::MACHINE_MINUTES_MAX_INCREASE_DEFAULT
}

fn default_machine_minutes_accept_label() -> String {
    crate::validate::MACHINE_MINUTES_ACCEPT_LABEL_DEFAULT.to_owned()
}

fn default_schedule_time_zone() -> String {
    crate::validate::TRIGGER_SCHEDULE_TIME_ZONE_DEFAULT.to_owned()
}

const fn default_comment_trigger_enabled() -> bool {
    true
}

fn default_comment_prefixes() -> Vec<String> {
    vec![crate::validate::TRIGGER_COMMENT_PREFIX_DEFAULT.to_owned()]
}

fn default_comment_commands() -> Vec<CommentCommandKind> {
    vec![CommentCommandKind::Retest, CommentCommandKind::Test]
}

const fn default_comment_allow_steps() -> bool {
    true
}
