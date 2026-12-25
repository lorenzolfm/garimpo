use sha2::Digest as _;

pub const LABEL_SIZE_MAX: usize = 64;
pub const LABELS_COUNT_MAX: usize = 32;
pub const CODE_PROJECTS_COUNT_MAX: usize = 64;
pub const TRUSTED_AUTHORS_COUNT_MAX: usize = 64;
pub const JOB_DEPENDENCIES_COUNT_MAX: usize = 64;
pub const WORKER_MAX_CONCURRENCY_MAX: i16 = 256;
pub const JOB_MAX_ATTEMPTS_MAX: i16 = 100;
pub const LOST_LEASE_REQUEUES_MAX: usize = 2;
pub const LOST_WORKERS_MAX: usize = LOST_LEASE_REQUEUES_MAX + 1;

const _: () = assert!(LOST_LEASE_REQUEUES_MAX > 0);
const _: () = assert!(LOST_WORKERS_MAX == LOST_LEASE_REQUEUES_MAX + 1);
const _: () = assert!(JOB_MAX_ATTEMPTS_MAX == 100 && LOST_WORKERS_MAX <= 100);
pub const JOB_LOG_CHUNK_BYTES_MAX: usize = 65_536;
pub const JOB_LOG_TOTAL_BYTES_MAX: i32 = 16_777_216;
pub const JOB_SPEC_JSON_BYTES_MAX: usize = 65_536;
pub const RUN_INPUTS_COUNT_MAX: usize = 32;
pub const RUN_INPUTS_JSON_BYTES_MAX: usize = 16_384;
pub const RUN_INPUT_NAME_LEN_MAX: usize = 64;

const _: () = assert!(RUN_INPUTS_COUNT_MAX > 0);
const _: () = assert!(RUN_INPUTS_JSON_BYTES_MAX > 0);
const _: () = assert!(RUN_INPUT_NAME_LEN_MAX > 0);
pub const PROJECT_SECRET_PLAINTEXT_BYTES_MAX: usize = 65_536;
pub const CI_TOKEN_TEXT_BYTES_MAX: usize = 256;
pub const WORKER_GATE_REASON_BYTES_MAX: usize = 256;
pub const CI_TOKEN_BYTES: usize = 32;
pub const CI_TOKEN_DIGEST_BYTES: usize = 32;

const _: () = assert!(WORKER_GATE_REASON_BYTES_MAX > 0);
const _: () = assert!(size_of::<sha2::digest::Output<sha2::Sha256>>() == CI_TOKEN_DIGEST_BYTES);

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
pub struct GateReason(String);

impl GateReason {
    pub fn parse(raw: &str) -> Result<Self, InvalidValue> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(InvalidValue::new("gate reason must not be empty"));
        }
        if trimmed.len() > WORKER_GATE_REASON_BYTES_MAX {
            return Err(InvalidValue::new("gate reason must be at most 256 bytes"));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(InvalidValue::new("gate reason must not contain control characters"));
        }
        Ok(Self(trimmed.to_owned()))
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

impl std::fmt::Display for GateReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg> for GateReason {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        <str as diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg>>::to_sql(
            &self.0, out,
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::Text, diesel::pg::Pg> for GateReason {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw = <String as diesel::deserialize::FromSql<
            diesel::sql_types::Text,
            diesel::pg::Pg,
        >>::from_sql(bytes)?;
        Self::parse(&raw).map_err(Into::into)
    }
}

macro_rules! sql_enum {
    (
        $vis:vis $name:ident as $sql:ty, $pg_name:literal {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        $crate::types::ci::sql_enum! {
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
            $vis const fn label(self) -> &'static str {
                match self {
                    $(Self::$variant => $label),+
                }
            }
        }

        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                std::io::Write::write_all(out, self.label().as_bytes())?;
                Ok(diesel::serialize::IsNull::No)
            }
        }

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|variant| variant.label().as_bytes() == bytes.as_bytes())
                    .ok_or_else(|| {
                        let text = String::from_utf8_lossy(bytes.as_bytes());
                        format!(concat!($article, " ", $pg_name, " of {:?}"), text).into()
                    })
            }
        }
    };
}

pub(crate) use sql_enum;

sql_enum! {
    pub RunPriority as crate::schema::sql_types::RunPriority, "run_priority" {
        High => "high",
        Normal => "normal",
        Low => "low",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunPriorityReason {
    Push,
    ProjectSetting,
    HumanSender,
    EarlierHumanPush,
    BotSender,
    StartedByPerson,
    SenderTypeUnavailable,
    BotActor,
    Default,
}

impl RunPriorityReason {
    #[must_use]
    pub const fn for_run(
        trigger_event: crate::types::RunTriggerEvent,
        priority: RunPriority,
        pr_sender_is_bot: Option<bool>,
        pr_prior_human_push: bool,
    ) -> Self {
        match trigger_event {
            crate::types::RunTriggerEvent::Push => {
                assert!(pr_sender_is_bot.is_none());
                assert!(!pr_prior_human_push);
                match priority {
                    RunPriority::High => Self::Push,
                    RunPriority::Low => Self::BotActor,
                    RunPriority::Normal => Self::Default,
                }
            },
            crate::types::RunTriggerEvent::PullRequest => {
                if pr_prior_human_push {
                    assert!(!matches!(pr_sender_is_bot, Some(false)));
                }
                match (pr_sender_is_bot, pr_prior_human_push, priority) {
                    (None, false, _) => Self::SenderTypeUnavailable,
                    (Some(_), _, RunPriority::High) | (None, true, RunPriority::High) => {
                        Self::ProjectSetting
                    },
                    (_, true, RunPriority::Normal) => Self::EarlierHumanPush,
                    (Some(false), false, RunPriority::Normal) => Self::HumanSender,
                    (Some(true), false, RunPriority::Normal) => Self::StartedByPerson,
                    (Some(true), false, RunPriority::Low) => Self::BotSender,
                    (Some(false), false, RunPriority::Low) | (_, true, RunPriority::Low) => {
                        unreachable!()
                    },
                }
            },
            crate::types::RunTriggerEvent::Manual
            | crate::types::RunTriggerEvent::Schedule
            | crate::types::RunTriggerEvent::Idle => {
                assert!(pr_sender_is_bot.is_none());
                assert!(!pr_prior_human_push);
                match priority {
                    RunPriority::Low => Self::BotActor,
                    RunPriority::Normal | RunPriority::High => Self::Default,
                }
            },
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::ProjectSetting => "project_setting",
            Self::HumanSender => "human_sender",
            Self::EarlierHumanPush => "earlier_human_push",
            Self::BotSender => "bot_sender",
            Self::StartedByPerson => "started_by_person",
            Self::SenderTypeUnavailable => "sender_type_unavailable",
            Self::BotActor => "bot_actor",
            Self::Default => "default",
        }
    }
}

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
pub struct BatchLaneCapacity {
    pub max_cpu_millicores: crate::types::PositiveInteger,
    pub max_memory_mib: crate::types::PositiveInteger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchCapability {
    Absent,
    Available { lane: Option<BatchLaneCapacity> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchLaneRequiresFuzz;

impl std::fmt::Display for BatchLaneRequiresFuzz {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("batch_lane requires fuzz capability")
    }
}

impl std::error::Error for BatchLaneRequiresFuzz {}

impl BatchCapability {
    pub const fn from_parts(
        fuzz: bool,
        lane: Option<BatchLaneCapacity>,
    ) -> Result<Self, BatchLaneRequiresFuzz> {
        if lane.is_some() && !fuzz {
            return Err(BatchLaneRequiresFuzz);
        }
        if fuzz { Ok(Self::Available { lane }) } else { Ok(Self::Absent) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerCapabilities {
    nix: NixCapability,
    podman: bool,
    docker: bool,
    batch: BatchCapability,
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
    pub const fn new(nix: NixCapability, podman: bool, docker: bool) -> Self {
        Self { nix, podman, docker, batch: BatchCapability::Absent }
    }

    #[must_use]
    pub const fn with_fuzz(mut self, fuzz: bool) -> Self {
        self.batch = if fuzz {
            match self.batch {
                BatchCapability::Available { lane } => BatchCapability::Available { lane },
                BatchCapability::Absent => BatchCapability::Available { lane: None },
            }
        } else {
            BatchCapability::Absent
        };
        self
    }

    #[must_use]
    pub const fn with_batch(mut self, batch: BatchCapability) -> Self {
        self.batch = batch;
        self
    }

    #[must_use]
    pub const fn with_batch_lane(mut self, lane: BatchLaneCapacity) -> Self {
        self.batch = BatchCapability::Available { lane: Some(lane) };
        self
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
    pub const fn fuzz(self) -> bool {
        matches!(self.batch, BatchCapability::Available { .. })
    }

    #[must_use]
    pub const fn batch_lane(self) -> Option<BatchLaneCapacity> {
        match self.batch {
            BatchCapability::Absent => None,
            BatchCapability::Available { lane } => lane,
        }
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
    pub fn matches_ref(&self, ref_name: &crate::types::GitRefName) -> bool {
        glob_matches(self.as_str().as_bytes(), ref_name.as_str().as_bytes())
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

fn parse_unique_items<T: Ord + Clone>(
    items: Vec<String>,
    max_len: usize,
    too_many: &'static str,
    duplicate: &'static str,
    mut parse_item: impl FnMut(String) -> Result<T, InvalidValue>,
) -> Result<Vec<T>, InvalidValue> {
    if items.len() > max_len {
        return Err(InvalidValue(too_many));
    }
    let mut parsed = Vec::with_capacity(items.len());
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        let value = parse_item(item)?;
        if !seen.insert(value.clone()) {
            return Err(InvalidValue(duplicate));
        }
        parsed.push(value);
    }
    Ok(parsed)
}

macro_rules! text_array_sql {
    ($name:ident, $column:literal, $parse:expr) => {
        impl
            diesel::serialize::ToSql<
                diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
                diesel::pg::Pg,
            > for $name
        {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                let items: Vec<Option<&str>> =
                    self.0.iter().map(|item| Some(item.as_str())).collect();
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
            > for $name
        {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let raw: Vec<Option<String>> = diesel::deserialize::FromSql::<
                    diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                let mut strings = Vec::with_capacity(raw.len());
                for item in raw {
                    let Some(item) = item else {
                        return Err(concat!("a ", $column, " array containing NULL").into());
                    };
                    strings.push(item);
                }
                ($parse)(strings)
                    .map_err(|error| format!(concat!("invalid ", $column, ": {}"), error).into())
            }
        }
    };
}

macro_rules! binary_to_sql {
    ($name:ident as $sql:ty) => {
        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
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
    };
}

macro_rules! bounded_positive_smallint {
    ($name:ident, $max:expr, $domain:literal, $reason:literal) => {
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
        pub struct $name(i16);

        impl $name {
            pub const fn try_new(value: i16) -> Result<Self, InvalidValue> {
                if value < 1 || value > $max {
                    return Err(InvalidValue($reason));
                }
                Ok(Self(value))
            }

            #[must_use]
            pub const fn get(self) -> i16 {
                self.0
            }
        }

        impl diesel::serialize::ToSql<crate::schema::sql_types::PositiveSmallint, diesel::pg::Pg>
            for $name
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

        impl
            diesel::deserialize::FromSql<crate::schema::sql_types::PositiveSmallint, diesel::pg::Pg>
            for $name
        {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let value: i16 = diesel::deserialize::FromSql::<
                    diesel::sql_types::SmallInt,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                Self::try_new(value)
                    .map_err(|error| format!(concat!("a ", $domain, " that {}"), error).into())
            }
        }
    };
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct Labels(Vec<Label>);

pub const DEPLOY_LABEL: &str = "deploy";

impl Labels {
    #[must_use]
    pub fn reserve_for_deploys(&self) -> bool {
        self.0.iter().any(|label| label.as_str() == DEPLOY_LABEL)
    }

    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn parse(items: Vec<String>) -> Result<Self, InvalidValue> {
        parse_unique_items(
            items,
            LABELS_COUNT_MAX,
            "at most 32 labels are allowed",
            "duplicate label",
            Label::parse,
        )
        .map(Self)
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

text_array_sql!(Labels, "labels", Labels::parse);

#[derive(
    Debug,
    Default,
    Clone,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct CodeProjects(Vec<crate::types::ProjectSlug>);

impl CodeProjects {
    pub fn parse(items: Vec<String>) -> Result<Self, InvalidValue> {
        parse_unique_items(
            items,
            CODE_PROJECTS_COUNT_MAX,
            "at most 64 accepted projects are allowed",
            "duplicate accepted project",
            |item| {
                crate::types::ProjectSlug::try_from(item)
                    .map_err(|_| InvalidValue("an accepted project is not a valid project slug"))
            },
        )
        .map(Self)
    }

    #[must_use]
    pub fn as_slice(&self) -> &[crate::types::ProjectSlug] {
        &self.0
    }

    #[must_use]
    pub fn to_strings(&self) -> Vec<String> {
        self.0.iter().map(|slug| slug.as_str().to_owned()).collect()
    }
}

text_array_sql!(CodeProjects, "code_projects", CodeProjects::parse);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeRule {
    AnyRun,
    PersonPushed,
    NamedProjects(CodeProjects),
}

impl Default for CodeRule {
    fn default() -> Self {
        Self::NamedProjects(CodeProjects::default())
    }
}

impl CodeRule {
    #[must_use]
    pub const fn kind(&self) -> crate::types::WorkerCodeRule {
        match self {
            Self::AnyRun => crate::types::WorkerCodeRule::AnyRun,
            Self::PersonPushed => crate::types::WorkerCodeRule::PersonPushed,
            Self::NamedProjects(_) => crate::types::WorkerCodeRule::NamedProjects,
        }
    }

    #[must_use]
    pub const fn projects(&self) -> Option<&CodeProjects> {
        match self {
            Self::AnyRun | Self::PersonPushed => None,
            Self::NamedProjects(projects) => Some(projects),
        }
    }

    pub fn from_columns(
        kind: crate::types::WorkerCodeRule,
        projects: Option<CodeProjects>,
    ) -> Result<Self, InvalidValue> {
        match (kind, projects) {
            (crate::types::WorkerCodeRule::AnyRun, None) => Ok(Self::AnyRun),
            (crate::types::WorkerCodeRule::PersonPushed, None) => Ok(Self::PersonPushed),
            (crate::types::WorkerCodeRule::NamedProjects, Some(projects)) => {
                Ok(Self::NamedProjects(projects))
            },
            (
                crate::types::WorkerCodeRule::AnyRun | crate::types::WorkerCodeRule::PersonPushed,
                Some(_),
            )
            | (crate::types::WorkerCodeRule::NamedProjects, None) => {
                Err(InvalidValue("only the named_projects code rule carries a project list"))
            },
        }
    }

    #[must_use]
    pub fn accepts(
        &self,
        project: &crate::types::ProjectSlug,
        pusher: crate::types::CommitPusher,
    ) -> bool {
        match self {
            Self::AnyRun => true,
            Self::PersonPushed => pusher == crate::types::CommitPusher::Person,
            Self::NamedProjects(projects) => projects.0.contains(project),
        }
    }
}

impl std::fmt::Display for CodeRule {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AnyRun => formatter.write_str("any run"),
            Self::PersonPushed => formatter.write_str("commits a person pushed"),
            Self::NamedProjects(projects) if projects.0.is_empty() => {
                formatter.write_str("nothing")
            },
            Self::NamedProjects(projects) => {
                write!(formatter, "projects {}", projects.to_strings().join(", "))
            },
        }
    }
}

#[derive(
    Debug,
    Default,
    Clone,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct CachePushBranches(Vec<String>);

impl CachePushBranches {
    pub fn parse(branches: Vec<String>) -> Result<Self, InvalidValue> {
        if branches.len() > 64 {
            return Err(InvalidValue("at most 64 cache push branches are allowed"));
        }
        for branch in &branches {
            crate::types::GitRefName::try_from(format!("refs/heads/{branch}"))
                .map_err(|error| InvalidValue(error.reason()))?;
            if branch.starts_with('-')
                || branch.split('/').any(|component| {
                    component.starts_with('.')
                        || component.ends_with('.')
                        || component.strip_suffix(".lock").is_some()
                })
            {
                return Err(InvalidValue("expected an exact Git branch name"));
            }
        }
        Ok(Self(branches))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

text_array_sql!(CachePushBranches, "cache_push_branches", CachePushBranches::parse);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedAuthors(Vec<crate::types::GithubActor>);

impl TrustedAuthors {
    pub fn parse(items: Vec<String>) -> Result<Self, InvalidValue> {
        if items.is_empty() {
            return Err(InvalidValue("trusted_authors must contain at least one login"));
        }
        parse_unique_items(
            items,
            TRUSTED_AUTHORS_COUNT_MAX,
            "at most 64 trusted authors are allowed",
            "duplicate trusted author",
            |item| {
                crate::types::GithubActor::try_from(item)
                    .map_err(|error| InvalidValue(error.reason()))
            },
        )
        .map(Self)
    }

    #[must_use]
    pub fn as_slice(&self) -> &[crate::types::GithubActor] {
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
        parse_unique_items(
            items,
            JOB_DEPENDENCIES_COUNT_MAX,
            "at most 64 job dependencies are allowed",
            "duplicate job dependency",
            |item| {
                let dep = crate::types::JobName::try_from(item)
                    .map_err(|error| InvalidValue(error.reason()))?;
                if &dep == self_name {
                    return Err(InvalidValue("a job cannot depend on itself"));
                }
                Ok(dep)
            },
        )
        .map(Self)
    }

    fn parse_stored(items: Vec<String>) -> Result<Self, InvalidValue> {
        parse_unique_items(
            items,
            JOB_DEPENDENCIES_COUNT_MAX,
            "at most 64 job dependencies are allowed",
            "duplicate job dependency",
            |item| {
                crate::types::JobName::try_from(item).map_err(|error| InvalidValue(error.reason()))
            },
        )
        .map(Self)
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

text_array_sql!(JobDependencies, "depends_on", JobDependencies::parse_stored);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>)]
pub struct LostWorkers(Vec<crate::types::WorkerName>);

impl LostWorkers {
    pub fn parse(items: Vec<String>) -> Result<Self, InvalidValue> {
        if items.is_empty() || items.len() > LOST_WORKERS_MAX {
            return Err(InvalidValue("lost_on_workers must contain 1..=3 worker names"));
        }
        let mut parsed = Vec::with_capacity(items.len());
        for item in items {
            let name = crate::types::WorkerName::try_from(item)
                .map_err(|_| InvalidValue("lost_on_workers contains an invalid worker name"))?;
            parsed.push(name);
        }
        assert_ne!(parsed.len(), 0);
        assert!(parsed.len() <= LOST_WORKERS_MAX);
        Ok(Self(parsed))
    }

    #[must_use]
    pub fn with_lost(existing: Option<Self>, worker: crate::types::WorkerName) -> Self {
        let mut workers = existing.map_or_else(|| Vec::with_capacity(1), |lost| lost.0);
        assert!(
            workers.len() < LOST_WORKERS_MAX,
            "lost_on_workers already has {} entries",
            workers.len(),
        );
        workers.push(worker);
        assert_ne!(workers.len(), 0);
        assert!(workers.len() <= LOST_WORKERS_MAX);
        Self(workers)
    }

    #[must_use]
    pub fn as_slice(&self) -> &[crate::types::WorkerName] {
        &self.0
    }

    #[expect(
        clippy::len_without_is_empty,
        reason = "LostWorkers always contains at least one worker name"
    )]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }
}

text_array_sql!(LostWorkers, "lost_on_workers", LostWorkers::parse);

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

binary_to_sql!(JobLogChunkData as crate::schema::sql_types::JobLogChunkData);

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

bounded_positive_smallint!(
    MaxConcurrency,
    WORKER_MAX_CONCURRENCY_MAX,
    "max_concurrency",
    "max_concurrency must be in 1..=256"
);

bounded_positive_smallint!(
    MaxAttempts,
    JOB_MAX_ATTEMPTS_MAX,
    "max_attempts",
    "max_attempts must be in 1..=100"
);

impl MaxAttempts {
    pub const DEFAULT: Self = Self(3);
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

#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Jsonb)]
pub struct RunInputs(std::collections::BTreeMap<String, String>);

impl RunInputs {
    #[must_use]
    pub fn empty() -> Self {
        Self(std::collections::BTreeMap::new())
    }

    pub fn try_new(
        entries: std::collections::BTreeMap<String, String>,
    ) -> Result<Self, InvalidValue> {
        if entries.len() > RUN_INPUTS_COUNT_MAX {
            return Err(InvalidValue("run inputs must have at most 32 entries"));
        }
        let mut raw_bytes: usize = 0;
        for (key, value) in &entries {
            let bytes = key.as_bytes();
            if bytes.is_empty()
                || bytes.len() > RUN_INPUT_NAME_LEN_MAX
                || !bytes[0].is_ascii_lowercase()
                || !bytes[1..]
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
            {
                return Err(InvalidValue(
                    "run input names must be lowercase snake_case ASCII identifiers",
                ));
            }
            if value.contains('\0') {
                return Err(InvalidValue("run input values must not contain NUL characters"));
            }
            raw_bytes = raw_bytes.saturating_add(key.len()).saturating_add(value.len());
            if raw_bytes > RUN_INPUTS_JSON_BYTES_MAX {
                return Err(InvalidValue("run inputs must be at most 16384 bytes"));
            }
        }
        let serialized = serde_json::to_vec(&entries)
            .map_err(|_| InvalidValue("run inputs must serialize as JSON"))?;
        if serialized.len() > RUN_INPUTS_JSON_BYTES_MAX {
            return Err(InvalidValue("run inputs must be at most 16384 bytes"));
        }
        assert!(entries.len() <= RUN_INPUTS_COUNT_MAX);
        assert!(serialized.len() <= RUN_INPUTS_JSON_BYTES_MAX);
        Ok(Self(entries))
    }

    #[must_use]
    pub fn as_map(&self) -> &std::collections::BTreeMap<String, String> {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::Jsonb, diesel::pg::Pg> for RunInputs {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        let value = serde_json::Value::Object(
            self.0.iter().map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone()))).collect(),
        );
        diesel::serialize::ToSql::<diesel::sql_types::Jsonb, diesel::pg::Pg>::to_sql(
            &value,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::Jsonb, diesel::pg::Pg> for RunInputs {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let value: serde_json::Value = diesel::deserialize::FromSql::<
            diesel::sql_types::Jsonb,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        let Some(object) = value.as_object() else {
            return Err("an inputs_json that is not a JSON object".into());
        };
        if object.len() > RUN_INPUTS_COUNT_MAX {
            return Err("an inputs_json with more than 32 entries".into());
        }
        let mut entries = std::collections::BTreeMap::new();
        let mut raw_bytes: usize = 0;
        for (key, val) in object {
            let Some(text) = val.as_str() else {
                return Err("an inputs_json with a non-string value".into());
            };
            raw_bytes = raw_bytes.saturating_add(key.len()).saturating_add(text.len());
            if raw_bytes > RUN_INPUTS_JSON_BYTES_MAX {
                return Err("an inputs_json that exceeds 16384 bytes".into());
            }
            entries.insert(key.clone(), text.to_owned());
        }
        Self::try_new(entries).map_err(|error| format!("an inputs_json that {error}").into())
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

binary_to_sql!(CiTokenDigest as crate::schema::sql_types::Sha256);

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

    #[test]
    fn max_concurrency_and_max_attempts_from_sql_preserve_error_messages() {
        let lookup = || std::num::NonZeroU32::MIN;
        let read_concurrency = |value: i16| {
            let bytes = value.to_be_bytes();
            let pg_value = diesel::pg::PgValue::new(&bytes, &lookup);
            <crate::types::ci::MaxConcurrency as diesel::deserialize::FromSql<
                crate::schema::sql_types::PositiveSmallint,
                diesel::pg::Pg,
            >>::from_sql(pg_value)
        };
        let read_attempts = |value: i16| {
            let bytes = value.to_be_bytes();
            let pg_value = diesel::pg::PgValue::new(&bytes, &lookup);
            <crate::types::ci::MaxAttempts as diesel::deserialize::FromSql<
                crate::schema::sql_types::PositiveSmallint,
                diesel::pg::Pg,
            >>::from_sql(pg_value)
        };

        assert_eq!(read_concurrency(1).unwrap().get(), 1);
        assert_eq!(read_concurrency(256).unwrap().get(), 256);
        for invalid in [0, -1, 257] {
            let error = read_concurrency(invalid).unwrap_err().to_string();
            assert_eq!(error, "a max_concurrency that max_concurrency must be in 1..=256");
        }

        assert_eq!(crate::types::ci::MaxAttempts::DEFAULT.get(), 3);
        assert_eq!(read_attempts(1).unwrap().get(), 1);
        assert_eq!(read_attempts(100).unwrap().get(), 100);
        for invalid in [0, -1, 101] {
            let error = read_attempts(invalid).unwrap_err().to_string();
            assert_eq!(error, "a max_attempts that max_attempts must be in 1..=100");
        }
    }

    #[test]
    fn labels_and_job_dependencies_from_sql_preserve_error_messages() {
        let encode_array = |items: &[Option<&str>]| {
            let mut buffer = Vec::new();
            buffer.extend_from_slice(&1_i32.to_be_bytes());
            let has_null = i32::from(items.iter().any(Option::is_none));
            buffer.extend_from_slice(&has_null.to_be_bytes());
            buffer.extend_from_slice(&25_i32.to_be_bytes());
            buffer.extend_from_slice(&i32::try_from(items.len()).unwrap().to_be_bytes());
            buffer.extend_from_slice(&1_i32.to_be_bytes());
            for item in items {
                match item {
                    Some(text) => {
                        buffer.extend_from_slice(&i32::try_from(text.len()).unwrap().to_be_bytes());
                        buffer.extend_from_slice(text.as_bytes());
                    },
                    None => buffer.extend_from_slice(&(-1_i32).to_be_bytes()),
                }
            }
            buffer
        };
        let lookup = || std::num::NonZeroU32::MIN;
        let read_labels = |items: &[Option<&str>]| {
            let bytes = encode_array(items);
            let pg_value = diesel::pg::PgValue::new(&bytes, &lookup);
            <crate::types::ci::Labels as diesel::deserialize::FromSql<
                diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
                diesel::pg::Pg,
            >>::from_sql(pg_value)
        };
        let read_deps = |items: &[Option<&str>]| {
            let bytes = encode_array(items);
            let pg_value = diesel::pg::PgValue::new(&bytes, &lookup);
            <crate::types::ci::JobDependencies as diesel::deserialize::FromSql<
                diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
                diesel::pg::Pg,
            >>::from_sql(pg_value)
        };

        assert_eq!(
            read_labels(&[Some("x86_64"), Some("linux")]).unwrap().to_strings(),
            vec!["x86_64".to_owned(), "linux".to_owned()],
        );
        assert_eq!(
            read_labels(&[Some("linux"), None]).unwrap_err().to_string(),
            "a labels array containing NULL",
        );
        assert_eq!(
            read_labels(&[Some("linux"), Some("linux")]).unwrap_err().to_string(),
            "invalid labels: duplicate label",
        );

        assert_eq!(
            read_deps(&[Some("test"), Some("build")]).unwrap().to_strings(),
            vec!["test".to_owned(), "build".to_owned()],
        );
        assert_eq!(
            read_deps(&[Some("build"), None]).unwrap_err().to_string(),
            "a depends_on array containing NULL",
        );
        assert_eq!(
            read_deps(&[Some("build"), Some("build")]).unwrap_err().to_string(),
            "invalid depends_on: duplicate job dependency",
        );

        let self_name = crate::types::JobName::try_from("build").unwrap();
        let self_dep_error = crate::types::ci::JobDependencies::parse(
            vec!["build".to_owned(), "build".to_owned()],
            &self_name,
        )
        .unwrap_err();
        assert_eq!(self_dep_error.to_string(), "a job cannot depend on itself");
    }

    #[test]
    fn run_priority_reason_classifies_valid_combinations() {
        assert_eq!(
            crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::Push,
                crate::types::ci::RunPriority::High,
                None,
                false,
            ),
            crate::types::ci::RunPriorityReason::Push,
        );
        assert_eq!(
            crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::PullRequest,
                crate::types::ci::RunPriority::Normal,
                Some(false),
                false,
            ),
            crate::types::ci::RunPriorityReason::HumanSender,
        );
        assert_eq!(
            crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::PullRequest,
                crate::types::ci::RunPriority::Normal,
                Some(true),
                true,
            ),
            crate::types::ci::RunPriorityReason::EarlierHumanPush,
        );
        assert_eq!(
            crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::PullRequest,
                crate::types::ci::RunPriority::Normal,
                None,
                true,
            ),
            crate::types::ci::RunPriorityReason::EarlierHumanPush,
        );
        assert_eq!(
            crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::PullRequest,
                crate::types::ci::RunPriority::Low,
                Some(true),
                false,
            ),
            crate::types::ci::RunPriorityReason::BotSender,
        );
        assert_eq!(
            crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::PullRequest,
                crate::types::ci::RunPriority::Normal,
                Some(true),
                false,
            ),
            crate::types::ci::RunPriorityReason::StartedByPerson,
        );
        assert_eq!(
            crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::PullRequest,
                crate::types::ci::RunPriority::Low,
                None,
                false,
            ),
            crate::types::ci::RunPriorityReason::SenderTypeUnavailable,
        );
    }

    #[test]
    fn a_high_priority_pull_request_of_a_known_person_was_raised_by_its_project() {
        for (sender_is_bot, prior_human_push, expected) in [
            (Some(false), false, crate::types::ci::RunPriorityReason::ProjectSetting),
            (Some(true), true, crate::types::ci::RunPriorityReason::ProjectSetting),
            (None, true, crate::types::ci::RunPriorityReason::ProjectSetting),
            (Some(true), false, crate::types::ci::RunPriorityReason::ProjectSetting),
            (None, false, crate::types::ci::RunPriorityReason::SenderTypeUnavailable),
        ] {
            let reason = crate::types::ci::RunPriorityReason::for_run(
                crate::types::RunTriggerEvent::PullRequest,
                crate::types::ci::RunPriority::High,
                sender_is_bot,
                prior_human_push,
            );
            assert_eq!(reason, expected, "{sender_is_bot:?} {prior_human_push}");
        }
    }

    #[test]
    #[should_panic(expected = "assertion failed")]
    fn run_priority_reason_rejects_human_pr_with_prior_human_push() {
        let _ = crate::types::ci::RunPriorityReason::for_run(
            crate::types::RunTriggerEvent::PullRequest,
            crate::types::ci::RunPriority::Normal,
            Some(false),
            true,
        );
    }

    #[test]
    #[should_panic(expected = "assertion failed")]
    fn run_priority_reason_rejects_push_with_prior_human_push() {
        let _ = crate::types::ci::RunPriorityReason::for_run(
            crate::types::RunTriggerEvent::Push,
            crate::types::ci::RunPriority::High,
            None,
            true,
        );
    }
}
