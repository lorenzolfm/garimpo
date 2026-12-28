use ctutils::CtEq as _;
use hmac::Mac as _;

pub const WEBHOOK_PAYLOAD_BYTES_MAX: usize = 1_048_576;
pub const WEBHOOK_EVENT_NAME_MAX_LEN: usize = 64;
pub const WEBHOOK_DELIVERY_ID_MAX_LEN: usize = 128;
pub const GITHUB_SENDER_LOGIN_MAX_LEN: usize = 44;
pub const DELIVERY_DEDUP_CAPACITY_MAX: usize = 65_536;
pub const TRUSTED_SENDERS_MAX: usize = 64;
pub const COMMENT_COMMAND_LINE_MAX_LEN: usize = 256;

const COMMENT_BODY_SCAN_BYTES_MAX: usize = 1_024;
const ISSUE_COMMENT_CREATED_ACTION: &str = "created";
const ISSUE_STATE_OPEN: &str = "open";

const GITHUB_LOGIN_BASE_MAX_LEN: usize = 39;
const GITHUB_BOT_SUFFIX: &str = "[bot]";
const SHA256_BYTES: usize = 32;
const SHA256_HEX_LEN: usize = 64;
const COMMIT_SHA_HEX_LEN: usize = 40;
const HTTPS_SCHEME: &str = "https://";
const HTTPS_DEFAULT_PORT: &str = "443";
const SIGNATURE_PREFIX: &str = "sha256=";
const HEADS_REF_PREFIX: &str = "refs/heads/";
const TAGS_REF_PREFIX: &str = "refs/tags/";
const RUN_COMMENT_EVENT: &str = "issue_comment";
const RUN_COMMENT_ACTION: &str = "created";
const CHECK_RERUN_ACTION: &str = "rerequested";
const ZERO_COMMIT_SHA: &str = "0000000000000000000000000000000000000000";

const _: () = assert!(WEBHOOK_PAYLOAD_BYTES_MAX > 0);
const _: () = assert!(WEBHOOK_EVENT_NAME_MAX_LEN > 0);
const _: () = assert!(WEBHOOK_DELIVERY_ID_MAX_LEN > 0);
const _: () =
    assert!(GITHUB_LOGIN_BASE_MAX_LEN + GITHUB_BOT_SUFFIX.len() == GITHUB_SENDER_LOGIN_MAX_LEN);
const _: () = assert!(DELIVERY_DEDUP_CAPACITY_MAX > 0);
const _: () = assert!(SHA256_BYTES > 0);
const _: () = assert!(SHA256_BYTES * 2 == SHA256_HEX_LEN);
const _: () = assert!(ZERO_COMMIT_SHA.len() == COMMIT_SHA_HEX_LEN);
const _: () = assert!(HTTPS_SCHEME.len() == 8);
const _: () = assert!(SIGNATURE_PREFIX.len() == 7);

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureCheck {
    Valid,
    EmptySecret,
    PayloadTooLarge { bytes: usize, max: usize },
    MalformedHeader,
    InvalidSignature,
}

impl std::fmt::Display for SignatureCheck {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Valid => formatter.write_str("valid signature"),
            Self::EmptySecret => formatter.write_str("webhook secret must not be empty"),
            Self::PayloadTooLarge { bytes, max } => {
                write!(formatter, "webhook payload is {bytes} bytes, exceeding maximum {max}")
            },
            Self::MalformedHeader => {
                formatter.write_str("signature header must be sha256=<64 lowercase hex chars>")
            },
            Self::InvalidSignature => formatter.write_str("HMAC-SHA256 signature mismatch"),
        }
    }
}

pub fn verify_github_signature(
    secret: &[u8],
    payload: &[u8],
    signature_header: &str,
) -> SignatureCheck {
    if secret.is_empty() {
        return SignatureCheck::EmptySecret;
    }
    if payload.len() > WEBHOOK_PAYLOAD_BYTES_MAX {
        return SignatureCheck::PayloadTooLarge {
            bytes: payload.len(),
            max: WEBHOOK_PAYLOAD_BYTES_MAX,
        };
    }
    let Some(expected) = decode_sha256_header(signature_header) else {
        return SignatureCheck::MalformedHeader;
    };
    assert_ne!(secret.len(), 0);
    let mut mac = <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC takes a key of any length"));
    mac.update(payload);
    let actual = <[u8; SHA256_BYTES]>::from(mac.finalize().into_bytes());
    assert_eq!(actual.len(), expected.len());
    if bool::from(actual.ct_eq(&expected)) {
        SignatureCheck::Valid
    } else {
        SignatureCheck::InvalidSignature
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeliveryId(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryIdError {
    Empty,
    TooLong { bytes: usize, max: usize },
    InvalidCharacters,
}

impl std::fmt::Display for DeliveryIdError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("X-GitHub-Delivery header must not be empty"),
            Self::TooLong { bytes, max } => {
                write!(formatter, "X-GitHub-Delivery is {bytes} bytes, exceeding maximum {max}")
            },
            Self::InvalidCharacters => {
                formatter.write_str("X-GitHub-Delivery must contain only printable ASCII tokens")
            },
        }
    }
}

impl std::error::Error for DeliveryIdError {}

impl DeliveryId {
    pub fn parse(raw: &str) -> Result<Self, DeliveryIdError> {
        if raw.is_empty() {
            return Err(DeliveryIdError::Empty);
        }
        if raw.len() > WEBHOOK_DELIVERY_ID_MAX_LEN {
            return Err(DeliveryIdError::TooLong {
                bytes: raw.len(),
                max: WEBHOOK_DELIVERY_ID_MAX_LEN,
            });
        }
        if !raw.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(DeliveryIdError::InvalidCharacters);
        }
        assert_ne!(raw, "");
        assert!(raw.len() <= WEBHOOK_DELIVERY_ID_MAX_LEN);
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DeliveryId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryStatus {
    Fresh,
    Duplicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryDedupError {
    CapacityExceeded { requested: usize, max: usize },
}

impl std::fmt::Display for DeliveryDedupError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CapacityExceeded { requested, max } => {
                write!(formatter, "delivery dedup capacity {requested} exceeds maximum {max}")
            },
        }
    }
}

impl std::error::Error for DeliveryDedupError {}

#[derive(Debug, Clone)]
pub struct DeliveryDeduplicator {
    capacity: std::num::NonZeroUsize,
    seen: std::collections::BTreeSet<DeliveryId>,
    order: std::collections::VecDeque<DeliveryId>,
}

impl DeliveryDeduplicator {
    pub fn new(capacity: std::num::NonZeroUsize) -> Result<Self, DeliveryDedupError> {
        if capacity.get() > DELIVERY_DEDUP_CAPACITY_MAX {
            return Err(DeliveryDedupError::CapacityExceeded {
                requested: capacity.get(),
                max: DELIVERY_DEDUP_CAPACITY_MAX,
            });
        }
        Ok(Self {
            capacity,
            seen: std::collections::BTreeSet::new(),
            order: std::collections::VecDeque::with_capacity(capacity.get()),
        })
    }

    pub fn check_and_record(&mut self, delivery_id: DeliveryId) -> DeliveryStatus {
        assert_eq!(self.seen.len(), self.order.len());
        assert!(self.seen.len() <= self.capacity.get());
        if self.seen.contains(&delivery_id) {
            return DeliveryStatus::Duplicate;
        }
        if self.order.len() == self.capacity.get() {
            let Some(oldest) = self.order.pop_front() else {
                unreachable!("non-zero capacity queue is non-empty when at capacity");
            };
            let removed = self.seen.remove(&oldest);
            assert!(removed);
        }
        let inserted = self.seen.insert(delivery_id.clone());
        assert!(inserted);
        self.order.push_back(delivery_id);
        assert_eq!(self.seen.len(), self.order.len());
        assert!(self.seen.len() <= self.capacity.get());
        DeliveryStatus::Fresh
    }

    #[must_use]
    pub fn len(&self) -> usize {
        assert_eq!(self.seen.len(), self.order.len());
        self.seen.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[must_use]
    pub const fn capacity(&self) -> std::num::NonZeroUsize {
        self.capacity
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustCheck {
    Trusted,
    MissingSender,
    UntrustedSender { sender: String },
    MissingAuthor,
    UntrustedAuthor { author: String },
    UntrustedHeadOwner { owner: String },
    MissingRepositoryId,
    MissingHeadRepositoryId,
    ForkPullRequest { base_repo_id: std::num::NonZeroU64, head_repo_id: std::num::NonZeroU64 },
}

impl std::fmt::Display for TrustCheck {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Trusted => formatter.write_str("trusted webhook event"),
            Self::MissingSender => formatter.write_str("webhook payload is missing sender.login"),
            Self::UntrustedSender { sender } => {
                write!(formatter, "webhook sender {sender:?} is not in trusted allowlist")
            },
            Self::MissingAuthor => {
                formatter.write_str("pull_request payload is missing pull_request.user.login")
            },
            Self::UntrustedAuthor { author } => {
                write!(formatter, "pull_request author {author:?} is not in trusted allowlist")
            },
            Self::UntrustedHeadOwner { owner } => write!(
                formatter,
                "pull_request head repository owner {owner:?} is not in trusted allowlist",
            ),
            Self::MissingRepositoryId => {
                formatter.write_str("webhook payload is missing repository.id")
            },
            Self::MissingHeadRepositoryId => {
                formatter.write_str("pull_request payload is missing pull_request.head.repo.id")
            },
            Self::ForkPullRequest { base_repo_id, head_repo_id } => write!(
                formatter,
                "pull_request head repo {head_repo_id} does not match base repo {base_repo_id}",
            ),
        }
    }
}

pub fn evaluate_webhook_trust(
    event: &WebhookEvent,
    trusted_senders: &[&str],
    allow_forks: bool,
) -> TrustCheck {
    assert!(trusted_senders.len() <= TRUSTED_SENDERS_MAX);
    let Some(sender) = event.sender_login() else {
        return TrustCheck::MissingSender;
    };
    if !trusted_senders.iter().any(|allowed| allowed.eq_ignore_ascii_case(sender)) {
        return TrustCheck::UntrustedSender { sender: sender.to_owned() };
    }
    if let WebhookEvent::PullRequest(pull_request) = event {
        let Some(author) = pull_request.author_login() else {
            return TrustCheck::MissingAuthor;
        };
        if !trusted_senders.iter().any(|allowed| allowed.eq_ignore_ascii_case(author)) {
            return TrustCheck::UntrustedAuthor { author: author.to_owned() };
        }
        if !allow_forks {
            let Some(base_repo_id) = pull_request.repository_id() else {
                return TrustCheck::MissingRepositoryId;
            };
            let Some(head_repo_id) = pull_request.head_repo_id() else {
                return TrustCheck::MissingHeadRepositoryId;
            };
            if head_repo_id != base_repo_id {
                return TrustCheck::ForkPullRequest { base_repo_id, head_repo_id };
            }
        } else if let Some(head_owner) = pull_request.head_repo_owner()
            && !trusted_senders.iter().any(|allowed| allowed.eq_ignore_ascii_case(head_owner))
        {
            return TrustCheck::UntrustedHeadOwner { owner: head_owner.to_owned() };
        }
    }
    TrustCheck::Trusted
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedWebhookEvent {
    Event(WebhookEvent),
    Ignored(IgnoreReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookEvent {
    Push(PushEvent),
    PullRequest(Box<PullRequestEvent>),
    CheckRerun(CheckRerunEvent),
    IssueComment(Box<IssueCommentEvent>),
}

impl WebhookEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        match self {
            Self::Push(push) => push.repo_url(),
            Self::PullRequest(pull_request) => pull_request.repo_url(),
            Self::CheckRerun(check_rerun) => check_rerun.repo_url(),
            Self::IssueComment(comment) => comment.repo_url(),
        }
    }

    #[must_use]
    pub fn commit_sha(&self) -> Option<&str> {
        match self {
            Self::Push(push) => Some(push.commit_sha()),
            Self::PullRequest(pull_request) => Some(pull_request.commit_sha()),
            Self::CheckRerun(check_rerun) => Some(check_rerun.commit_sha()),
            Self::IssueComment(_) => None,
        }
    }

    #[must_use]
    pub fn target_branch(&self) -> Option<&str> {
        match self {
            Self::Push(push) => push.branch(),
            Self::PullRequest(pull_request) => Some(pull_request.base_branch()),
            Self::CheckRerun(_) | Self::IssueComment(_) => None,
        }
    }

    #[must_use]
    pub fn sender_login(&self) -> Option<&str> {
        match self {
            Self::Push(push) => push.sender_login(),
            Self::PullRequest(pull_request) => pull_request.sender_login(),
            Self::CheckRerun(check_rerun) => check_rerun.sender_login(),
            Self::IssueComment(comment) => comment.sender_login(),
        }
    }

    #[must_use]
    pub const fn repository_id(&self) -> Option<std::num::NonZeroU64> {
        match self {
            Self::Push(push) => push.repository_id(),
            Self::PullRequest(pull_request) => pull_request.repository_id(),
            Self::CheckRerun(check_rerun) => check_rerun.repository_id(),
            Self::IssueComment(comment) => comment.repository_id(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueCommentEvent {
    repo_url: String,
    repository_id: Option<std::num::NonZeroU64>,
    pull_request_number: std::num::NonZeroU64,
    comment_id: Option<std::num::NonZeroU64>,
    command_line: Option<String>,
    sender_login: Option<String>,
    sender_is_bot: Option<bool>,
}

impl IssueCommentEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub const fn repository_id(&self) -> Option<std::num::NonZeroU64> {
        self.repository_id
    }

    #[must_use]
    pub const fn pull_request_number(&self) -> std::num::NonZeroU64 {
        self.pull_request_number
    }

    #[must_use]
    pub const fn comment_id(&self) -> Option<std::num::NonZeroU64> {
        self.comment_id
    }

    #[must_use]
    pub fn command_line(&self) -> Option<&str> {
        self.command_line.as_deref()
    }

    #[must_use]
    pub fn sender_login(&self) -> Option<&str> {
        self.sender_login.as_deref()
    }

    #[must_use]
    pub const fn sender_is_bot(&self) -> Option<bool> {
        self.sender_is_bot
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushRefKind {
    Branch,
    Tag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRerunTarget {
    CheckRun { check_run_id: std::num::NonZeroU64 },
    CheckSuite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRerunEvent {
    repo_url: String,
    repository_id: Option<std::num::NonZeroU64>,
    commit_sha: String,
    target: CheckRerunTarget,
    sender_login: Option<String>,
}

impl CheckRerunEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub const fn repository_id(&self) -> Option<std::num::NonZeroU64> {
        self.repository_id
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        &self.commit_sha
    }

    #[must_use]
    pub const fn target(&self) -> CheckRerunTarget {
        self.target
    }

    #[must_use]
    pub fn sender_login(&self) -> Option<&str> {
        self.sender_login.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushEvent {
    repo_url: String,
    repository_id: Option<std::num::NonZeroU64>,
    ref_kind: PushRefKind,
    short_name: String,
    commit_sha: String,
    before_sha: Option<String>,
    skips_ci: bool,
    sender_login: Option<String>,
    sender_is_bot: Option<bool>,
}

impl PushEvent {
    #[must_use]
    pub const fn skips_ci(&self) -> bool {
        self.skips_ci
    }

    #[must_use]
    pub const fn sender_is_bot(&self) -> Option<bool> {
        self.sender_is_bot
    }

    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub const fn repository_id(&self) -> Option<std::num::NonZeroU64> {
        self.repository_id
    }

    #[must_use]
    pub const fn ref_kind(&self) -> PushRefKind {
        self.ref_kind
    }

    #[must_use]
    pub const fn is_tag(&self) -> bool {
        matches!(self.ref_kind, PushRefKind::Tag)
    }

    #[must_use]
    pub fn branch(&self) -> Option<&str> {
        match self.ref_kind {
            PushRefKind::Branch => Some(&self.short_name),
            PushRefKind::Tag => None,
        }
    }

    #[must_use]
    pub fn tag(&self) -> Option<&str> {
        match self.ref_kind {
            PushRefKind::Tag => Some(&self.short_name),
            PushRefKind::Branch => None,
        }
    }

    #[must_use]
    pub fn ref_name(&self) -> String {
        match self.ref_kind {
            PushRefKind::Branch => format!("{HEADS_REF_PREFIX}{}", self.short_name),
            PushRefKind::Tag => format!("{TAGS_REF_PREFIX}{}", self.short_name),
        }
    }

    #[must_use]
    pub fn matches_ci_triggers(&self, policy: &crate::schema::TriggerPolicy) -> bool {
        let (enabled, patterns) = match self.ref_kind {
            PushRefKind::Branch => (policy.on_push, policy.branches()),
            PushRefKind::Tag => (policy.on_tag, policy.tags()),
        };
        if enabled == Some(false) {
            return false;
        }
        if patterns.is_empty() {
            return self.is_tag();
        }
        matches_ref_pattern(patterns, &self.short_name)
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        &self.commit_sha
    }

    #[must_use]
    pub fn before_sha(&self) -> Option<&str> {
        self.before_sha.as_deref()
    }

    #[must_use]
    pub fn sender_login(&self) -> Option<&str> {
        self.sender_login.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestAction {
    Opened,
    Synchronize,
    Reopened,
    ReadyForReview,
}

impl std::fmt::Display for PullRequestAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opened => formatter.write_str("opened"),
            Self::Synchronize => formatter.write_str("synchronize"),
            Self::Reopened => formatter.write_str("reopened"),
            Self::ReadyForReview => formatter.write_str("ready_for_review"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestEvent {
    repo_url: String,
    repository_id: Option<std::num::NonZeroU64>,
    head_repo_id: Option<std::num::NonZeroU64>,
    head_repo_owner: Option<String>,
    head_branch: Option<String>,
    base_branch: String,
    before_sha: Option<String>,
    base_sha: Option<String>,
    number: std::num::NonZeroU64,
    draft: bool,
    commit_sha: String,
    action: PullRequestAction,
    sender_login: Option<String>,
    sender_is_bot: Option<bool>,
    author_login: Option<String>,
}

impl PullRequestEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub const fn repository_id(&self) -> Option<std::num::NonZeroU64> {
        self.repository_id
    }

    #[must_use]
    pub const fn head_repo_id(&self) -> Option<std::num::NonZeroU64> {
        self.head_repo_id
    }

    #[must_use]
    pub fn head_repo_owner(&self) -> Option<&str> {
        self.head_repo_owner.as_deref()
    }

    #[must_use]
    pub fn head_branch(&self) -> Option<&str> {
        self.head_branch.as_deref()
    }

    #[must_use]
    pub const fn is_same_repository(&self) -> bool {
        match (self.repository_id, self.head_repo_id) {
            (Some(base_id), Some(head_id)) => base_id.get() == head_id.get(),
            (None, _) | (_, None) => false,
        }
    }

    #[must_use]
    pub fn base_branch(&self) -> &str {
        &self.base_branch
    }

    #[must_use]
    pub fn before_sha(&self) -> Option<&str> {
        self.before_sha.as_deref()
    }

    #[must_use]
    pub fn base_sha(&self) -> Option<&str> {
        self.base_sha.as_deref()
    }

    #[must_use]
    pub const fn number(&self) -> std::num::NonZeroU64 {
        self.number
    }

    #[must_use]
    pub const fn is_draft(&self) -> bool {
        self.draft
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        &self.commit_sha
    }

    #[must_use]
    pub const fn action(&self) -> PullRequestAction {
        self.action
    }

    #[must_use]
    pub fn sender_login(&self) -> Option<&str> {
        self.sender_login.as_deref()
    }

    #[must_use]
    pub const fn sender_is_bot(&self) -> Option<bool> {
        self.sender_is_bot
    }

    #[must_use]
    pub fn author_login(&self) -> Option<&str> {
        self.author_login.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    Ping,
    UnsupportedEvent,
    UnsupportedRef,
    BranchDeleted,
    TagDeleted,
    PullRequestActionIgnored,
    CheckActionIgnored,
    IssueCommentActionIgnored,
    IssueCommentNotPullRequest,
    IssueCommentPullRequestClosed,
}

impl std::fmt::Display for IgnoreReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ping => formatter.write_str("ping event"),
            Self::UnsupportedEvent => formatter.write_str("unsupported GitHub event"),
            Self::UnsupportedRef => formatter.write_str("unsupported git ref"),
            Self::BranchDeleted => formatter.write_str("branch deletion push"),
            Self::TagDeleted => formatter.write_str("tag deletion push"),
            Self::PullRequestActionIgnored => formatter.write_str("ignored pull request action"),
            Self::CheckActionIgnored => formatter.write_str("ignored check action"),
            Self::IssueCommentActionIgnored => formatter.write_str("ignored issue comment action"),
            Self::IssueCommentNotPullRequest => {
                formatter.write_str("issue comment is not on a pull request")
            },
            Self::IssueCommentPullRequestClosed => {
                formatter.write_str("issue comment is on a closed pull request")
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookParseError {
    PayloadTooLarge { bytes: usize, max: usize },
    InvalidEventName,
    InvalidJson { message: String },
    MissingRepositoryUrl,
    InvalidRepositoryUrl { value: String },
    MismatchedRepositoryUrls { html_url: String, clone_url: String },
    InvalidRepositoryId,
    InvalidHeadRepoId,
    InvalidSenderLogin { value: String },
    InvalidBranch { value: String },
    InvalidTag { value: String },
    MissingCommitSha,
    InvalidCommitSha { value: String },
    MissingPullRequest,
    MissingPullRequestHead,
    MissingPullRequestBase,
    MissingPullRequestNumber,
    InvalidPullRequestNumber { value: u64 },
    MismatchedPullRequestNumber { top_level: u64, nested: u64 },
    MissingCheckRun,
    MissingCheckRunId,
    InvalidCheckRunId { value: u64 },
    MissingCheckSuite,
    MissingCheckHeadSha,
    MissingIssue,
    MissingIssueNumber,
    InvalidIssueNumber { value: u64 },
    MissingComment,
    InvalidCommentId { value: u64 },
}

impl std::fmt::Display for WebhookParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PayloadTooLarge { bytes, max } => {
                write!(formatter, "webhook payload is {bytes} bytes, exceeding maximum {max}")
            },
            Self::InvalidEventName => {
                formatter.write_str("X-GitHub-Event header must be a non-empty ASCII token")
            },
            Self::InvalidJson { message } => {
                write!(formatter, "invalid GitHub webhook JSON payload: {message}")
            },
            Self::MissingRepositoryUrl => {
                formatter.write_str("webhook payload is missing repository html_url/clone_url")
            },
            Self::InvalidRepositoryUrl { value } => {
                write!(formatter, "webhook repository URL {value:?} is not a valid https:// repo")
            },
            Self::MismatchedRepositoryUrls { html_url, clone_url } => write!(
                formatter,
                "webhook repository html_url {html_url:?} and clone_url {clone_url:?} disagree",
            ),
            Self::InvalidRepositoryId => {
                formatter.write_str("webhook repository.id must be at least 1")
            },
            Self::InvalidHeadRepoId => {
                formatter.write_str("webhook pull_request.head.repo.id must be at least 1")
            },
            Self::InvalidSenderLogin { value } => {
                write!(formatter, "webhook sender.login {value:?} is not a valid GitHub login")
            },
            Self::InvalidBranch { value } => {
                write!(formatter, "webhook branch {value:?} is not a valid git branch name")
            },
            Self::InvalidTag { value } => {
                write!(formatter, "webhook tag {value:?} is not a valid git tag name")
            },
            Self::MissingCommitSha => {
                formatter.write_str("push payload is missing after commit SHA")
            },
            Self::InvalidCommitSha { value } => {
                write!(formatter, "webhook commit SHA {value:?} must be 40 lowercase hex chars")
            },
            Self::MissingPullRequest => {
                formatter.write_str("pull_request payload is missing pull_request object")
            },
            Self::MissingPullRequestHead => {
                formatter.write_str("pull_request payload is missing pull_request.head")
            },
            Self::MissingPullRequestBase => {
                formatter.write_str("pull_request payload is missing pull_request.base")
            },
            Self::MissingPullRequestNumber => {
                formatter.write_str("pull_request payload is missing pull request number")
            },
            Self::InvalidPullRequestNumber { value } => {
                write!(formatter, "pull_request number {value} must be at least 1")
            },
            Self::MismatchedPullRequestNumber { top_level, nested } => write!(
                formatter,
                "pull_request top-level number {top_level} does not match nested number {nested}",
            ),
            Self::MissingCheckRun => {
                formatter.write_str("check_run payload is missing check_run object")
            },
            Self::MissingCheckRunId => {
                formatter.write_str("check_run payload is missing check_run.id")
            },
            Self::InvalidCheckRunId { value } => {
                write!(formatter, "check_run.id {value} must be at least 1")
            },
            Self::MissingCheckSuite => {
                formatter.write_str("check_suite payload is missing check_suite object")
            },
            Self::MissingCheckHeadSha => formatter.write_str("check payload is missing head_sha"),
            Self::MissingIssue => {
                formatter.write_str("issue_comment payload is missing issue object")
            },
            Self::MissingIssueNumber => {
                formatter.write_str("issue_comment payload is missing issue.number")
            },
            Self::InvalidIssueNumber { value } => {
                write!(formatter, "issue_comment issue.number {value} must be at least 1")
            },
            Self::MissingComment => {
                formatter.write_str("issue_comment payload is missing comment object")
            },
            Self::InvalidCommentId { value } => {
                write!(formatter, "issue_comment comment.id {value} must be at least 1")
            },
        }
    }
}

impl std::error::Error for WebhookParseError {}

pub fn parse_github_webhook(
    event_name: &str,
    payload: &[u8],
) -> Result<ParsedWebhookEvent, WebhookParseError> {
    if payload.len() > WEBHOOK_PAYLOAD_BYTES_MAX {
        return Err(WebhookParseError::PayloadTooLarge {
            bytes: payload.len(),
            max: WEBHOOK_PAYLOAD_BYTES_MAX,
        });
    }
    if event_name.is_empty() || event_name.len() > WEBHOOK_EVENT_NAME_MAX_LEN {
        return Err(WebhookParseError::InvalidEventName);
    }
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    assert!(event_name.len() <= WEBHOOK_EVENT_NAME_MAX_LEN);
    if !event_name.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(WebhookParseError::InvalidEventName);
    }
    match event_name {
        "ping" => Ok(ParsedWebhookEvent::Ignored(IgnoreReason::Ping)),
        "push" => parse_push_payload(payload),
        "pull_request" => parse_pull_request_payload(payload),
        "check_run" => parse_check_run_payload(payload),
        "check_suite" => parse_check_suite_payload(payload),
        "issue_comment" => parse_issue_comment_payload(payload),
        _ => Ok(ParsedWebhookEvent::Ignored(IgnoreReason::UnsupportedEvent)),
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerDecision {
    Trigger { commit_sha: String, ref_name: String, reason: TriggerReason },
    Skip(SkipReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerReason {
    Push { branch: String },
    Tag { tag: String },
    PullRequest { number: std::num::NonZeroU64, base_branch: String, action: PullRequestAction },
}

impl std::fmt::Display for TriggerReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Push { branch } => write!(formatter, "push to {branch}"),
            Self::Tag { tag } => write!(formatter, "tag {tag}"),
            Self::PullRequest { number, base_branch, action } => {
                write!(formatter, "pull request #{number} ({action}) targeting {base_branch}")
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    RepositoryMismatch,
    PushTriggersDisabled,
    TagTriggersDisabled,
    PullRequestTriggersDisabled,
    PullRequestDraft,
    SkipCiDirective,
    BranchNotAllowed,
    TagNotAllowed,
    CheckRerun,
    IssueComment,
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RepositoryMismatch => formatter.write_str("repository URL mismatch"),
            Self::PushTriggersDisabled => formatter.write_str("push triggers disabled"),
            Self::TagTriggersDisabled => formatter.write_str("tag triggers disabled"),
            Self::PullRequestTriggersDisabled => {
                formatter.write_str("pull request triggers disabled")
            },
            Self::PullRequestDraft => formatter.write_str("draft pull request"),
            Self::SkipCiDirective => formatter.write_str("commit message skip-ci directive"),
            Self::BranchNotAllowed => formatter.write_str("branch not in trigger allowlist"),
            Self::TagNotAllowed => formatter.write_str("tag not in trigger allowlist"),
            Self::CheckRerun => formatter.write_str("check rerun does not trigger a new run"),
            Self::IssueComment => {
                formatter.write_str("issue comment is resolved asynchronously via outbox")
            },
        }
    }
}

pub fn evaluate_trigger(
    config: &crate::schema::ProjectConfig,
    event: &WebhookEvent,
) -> TriggerDecision {
    assert!(event.repo_url().starts_with(HTTPS_SCHEME));
    if let Some(commit_sha) = event.commit_sha() {
        assert_eq!(commit_sha.len(), COMMIT_SHA_HEX_LEN);
        assert_ne!(commit_sha, ZERO_COMMIT_SHA);
    }
    let Some(config_repo) = normalize_repo_url(config.project().repo_url()) else {
        return TriggerDecision::Skip(SkipReason::RepositoryMismatch);
    };
    assert!(config_repo.starts_with(HTTPS_SCHEME));
    if config_repo != event.repo_url() {
        return TriggerDecision::Skip(SkipReason::RepositoryMismatch);
    }
    match event {
        WebhookEvent::Push(push) if push.skips_ci() => {
            TriggerDecision::Skip(SkipReason::SkipCiDirective)
        },
        WebhookEvent::Push(push) => match push.ref_kind() {
            PushRefKind::Branch => {
                if !config.triggers().on_push() {
                    return TriggerDecision::Skip(SkipReason::PushTriggersDisabled);
                }
                if !branch_matches_policy(config, &push.short_name) {
                    return TriggerDecision::Skip(SkipReason::BranchNotAllowed);
                }
                TriggerDecision::Trigger {
                    commit_sha: push.commit_sha.clone(),
                    ref_name: push.ref_name(),
                    reason: TriggerReason::Push { branch: push.short_name.clone() },
                }
            },
            PushRefKind::Tag => {
                if !config.triggers().on_tag() {
                    return TriggerDecision::Skip(SkipReason::TagTriggersDisabled);
                }
                if !tag_matches_policy(config, &push.short_name) {
                    return TriggerDecision::Skip(SkipReason::TagNotAllowed);
                }
                TriggerDecision::Trigger {
                    commit_sha: push.commit_sha.clone(),
                    ref_name: push.ref_name(),
                    reason: TriggerReason::Tag { tag: push.short_name.clone() },
                }
            },
        },
        WebhookEvent::PullRequest(pull_request) => {
            if !config.triggers().on_pull_request() {
                return TriggerDecision::Skip(SkipReason::PullRequestTriggersDisabled);
            }
            if pull_request.is_draft() && !config.triggers().on_draft_pull_request() {
                return TriggerDecision::Skip(SkipReason::PullRequestDraft);
            }
            if !branch_matches_policy(config, pull_request.base_branch()) {
                return TriggerDecision::Skip(SkipReason::BranchNotAllowed);
            }
            TriggerDecision::Trigger {
                commit_sha: pull_request.commit_sha.clone(),
                ref_name: format!("refs/pull/{}/head", pull_request.number),
                reason: TriggerReason::PullRequest {
                    number: pull_request.number,
                    base_branch: pull_request.base_branch.clone(),
                    action: pull_request.action,
                },
            }
        },
        WebhookEvent::CheckRerun(_) => TriggerDecision::Skip(SkipReason::CheckRerun),
        WebhookEvent::IssueComment(_) => TriggerDecision::Skip(SkipReason::IssueComment),
    }
}

#[must_use]
pub fn normalize_repo_url(url: &str) -> Option<String> {
    if url.len() > crate::validate::REPO_URL_MAX_LEN {
        return None;
    }
    let scheme_bytes = url.as_bytes().get(..HTTPS_SCHEME.len())?;
    if !scheme_bytes.eq_ignore_ascii_case(HTTPS_SCHEME.as_bytes()) {
        return None;
    }
    assert!(url.is_char_boundary(HTTPS_SCHEME.len()));
    let rest = &url[HTTPS_SCHEME.len()..];
    let (authority, raw_path) = rest.split_once('/')?;
    let normalized_authority = normalize_authority(authority)?;
    let normalized_path = normalize_repo_path(raw_path)?;
    let normalized = format!("{HTTPS_SCHEME}{normalized_authority}/{normalized_path}");
    assert!(normalized.starts_with(HTTPS_SCHEME));
    assert!(normalized.len() <= url.len());
    assert!(normalized.len() <= crate::validate::REPO_URL_MAX_LEN);
    Some(normalized)
}

#[derive(serde::Deserialize)]
struct RawRepository {
    id: Option<u64>,
    html_url: Option<String>,
    clone_url: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawSender {
    #[serde(rename = "type")]
    account_type: Option<String>,
    login: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawHeadRepo {
    id: Option<u64>,
    owner: Option<RawSender>,
}

#[derive(serde::Deserialize)]
struct RawHeadCommit {
    message: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawPushPayload {
    #[serde(rename = "ref")]
    git_ref: String,
    before: Option<String>,
    after: Option<String>,
    #[serde(default)]
    deleted: bool,
    repository: Option<RawRepository>,
    sender: Option<RawSender>,
    head_commit: Option<RawHeadCommit>,
}

#[derive(serde::Deserialize)]
struct RawPullRequestPayload {
    before: Option<String>,
    action: String,
    number: Option<u64>,
    pull_request: Option<RawPullRequest>,
    repository: Option<RawRepository>,
    sender: Option<RawSender>,
}

#[derive(serde::Deserialize)]
struct RawPullRequest {
    number: Option<u64>,
    #[serde(default)]
    draft: bool,
    user: Option<RawSender>,
    head: Option<RawPullRequestHead>,
    base: Option<RawPullRequestBase>,
}

#[derive(serde::Deserialize)]
struct RawPullRequestHead {
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    sha: String,
    repo: Option<RawHeadRepo>,
}

#[derive(serde::Deserialize)]
struct RawPullRequestBase {
    #[serde(rename = "ref")]
    git_ref: String,
    sha: Option<String>,
    repo: Option<RawHeadRepo>,
}

#[derive(serde::Deserialize)]
struct RawCheckRunPayload {
    action: String,
    check_run: Option<RawCheckRun>,
    repository: Option<RawRepository>,
    sender: Option<RawSender>,
}

#[derive(serde::Deserialize)]
struct RawCheckRun {
    id: Option<u64>,
    head_sha: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawCheckSuitePayload {
    action: String,
    check_suite: Option<RawCheckSuite>,
    repository: Option<RawRepository>,
    sender: Option<RawSender>,
}

#[derive(serde::Deserialize)]
struct RawCheckSuite {
    head_sha: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawIssueCommentPayload {
    action: String,
    issue: Option<RawIssue>,
    comment: Option<RawIssueComment>,
    repository: Option<RawRepository>,
    sender: Option<RawSender>,
}

#[derive(serde::Deserialize)]
struct RawIssue {
    number: Option<u64>,
    state: Option<String>,
    pull_request: Option<serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct RawIssueComment {
    id: Option<u64>,
    body: Option<String>,
}

fn has_skip_ci_directive(message: &str) -> bool {
    const MARKERS: [&str; 5] =
        ["[skip ci]", "[ci skip]", "[no ci]", "[skip actions]", "[actions skip]"];
    let lower = message.to_ascii_lowercase();
    if MARKERS.iter().any(|marker| lower.contains(marker)) {
        return true;
    }
    let last_line = lower.trim_end().lines().next_back();
    let Some((key, value)) = last_line.and_then(|line| line.split_once(':')) else {
        return false;
    };
    key.trim() == "skip-checks" && value.trim() == "true"
}

fn parse_before_sha(before: Option<String>) -> Result<Option<String>, WebhookParseError> {
    match before {
        None => Ok(None),
        Some(sha) if sha == ZERO_COMMIT_SHA => Ok(None),
        Some(sha) if is_valid_commit_sha(&sha) => Ok(Some(sha)),
        Some(value) => Err(WebhookParseError::InvalidCommitSha { value }),
    }
}

fn parse_push_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPushPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    let (ref_kind, short_name) = if let Some(branch) = raw.git_ref.strip_prefix(HEADS_REF_PREFIX) {
        (PushRefKind::Branch, branch)
    } else if let Some(tag) = raw.git_ref.strip_prefix(TAGS_REF_PREFIX) {
        (PushRefKind::Tag, tag)
    } else {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::UnsupportedRef));
    };
    if raw.deleted || raw.after.as_deref() == Some(ZERO_COMMIT_SHA) {
        return Ok(ParsedWebhookEvent::Ignored(match ref_kind {
            PushRefKind::Branch => IgnoreReason::BranchDeleted,
            PushRefKind::Tag => IgnoreReason::TagDeleted,
        }));
    }
    if !crate::validate::is_valid_branch(short_name) {
        let value = short_name.to_owned();
        return Err(match ref_kind {
            PushRefKind::Branch => WebhookParseError::InvalidBranch { value },
            PushRefKind::Tag => WebhookParseError::InvalidTag { value },
        });
    }
    let repo_url = extract_repo_url(raw.repository.as_ref())?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )?;
    let sender_login = extract_optional_sender_login(raw.sender.as_ref())?;
    let commit_sha = raw.after.ok_or(WebhookParseError::MissingCommitSha)?;
    if !is_valid_commit_sha(&commit_sha) {
        return Err(WebhookParseError::InvalidCommitSha { value: commit_sha });
    }
    let before_sha = parse_before_sha(raw.before)?;
    let skips_ci = raw
        .head_commit
        .and_then(|commit| commit.message)
        .is_some_and(|message| has_skip_ci_directive(&message));
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert_ne!(short_name, "");
    assert!(short_name.len() <= crate::validate::BRANCH_MAX_LEN);
    assert_eq!(commit_sha.len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(commit_sha, ZERO_COMMIT_SHA);
    if let Some(ref before) = before_sha {
        assert_eq!(before.len(), COMMIT_SHA_HEX_LEN);
        assert_ne!(before, ZERO_COMMIT_SHA);
    }
    Ok(ParsedWebhookEvent::Event(WebhookEvent::Push(PushEvent {
        repo_url,
        repository_id,
        ref_kind,
        short_name: short_name.to_owned(),
        commit_sha,
        before_sha,
        skips_ci,
        sender_login,
        sender_is_bot: sender_is_bot(raw.sender.as_ref()),
    })))
}

fn parse_pull_request_action(action: &str) -> Option<PullRequestAction> {
    match action {
        "opened" => Some(PullRequestAction::Opened),
        "synchronize" => Some(PullRequestAction::Synchronize),
        "reopened" => Some(PullRequestAction::Reopened),
        "ready_for_review" => Some(PullRequestAction::ReadyForReview),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestPriorityReset {
    pub repository_id: std::num::NonZeroU64,
    pub repo_url: String,
    pub number: std::num::NonZeroU64,
}

#[must_use]
pub fn parse_pull_request_priority_reset(
    event_name: &str,
    payload: &[u8],
) -> Option<PullRequestPriorityReset> {
    if event_name != "pull_request" || payload.len() > WEBHOOK_PAYLOAD_BYTES_MAX {
        return None;
    }
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPullRequestPayload = serde_json::from_slice(payload).ok()?;
    let pull_request = raw.pull_request?;
    if raw.action != "closed" {
        return None;
    }
    let number = match (raw.number, pull_request.number) {
        (Some(top_level), Some(nested)) if top_level != nested => return None,
        (Some(value), _) | (_, Some(value)) => std::num::NonZeroU64::new(value)?,
        (None, None) => return None,
    };
    let repo_url = extract_repo_url(raw.repository.as_ref()).ok()?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )
    .ok()??;
    if let Some(base) = pull_request.base.as_ref()
        && let Some(base_repo_id) = extract_optional_repo_id(
            base.repo.as_ref().and_then(|repo| repo.id),
            WebhookParseError::InvalidRepositoryId,
        )
        .ok()?
        && base_repo_id != repository_id
    {
        return None;
    }
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert!(repo_url.len() <= crate::validate::REPO_URL_MAX_LEN);
    Some(PullRequestPriorityReset { repository_id, repo_url, number })
}

pub const RUN_COMMENT: &str = "/garimpo run";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunComment {
    pub created_at: time::OffsetDateTime,
    pub repository_id: std::num::NonZeroU64,
    pub repo_url: String,
    pub number: std::num::NonZeroU64,
    pub sender_login: String,
}

#[derive(serde::Deserialize)]
struct RawRunCommentPayload {
    action: String,
    issue: Option<RawRunCommentIssue>,
    comment: Option<RawRunComment>,
    repository: Option<RawRepository>,
    sender: Option<RawSender>,
}

#[derive(serde::Deserialize)]
struct RawRunCommentIssue {
    number: Option<u64>,
    state: Option<String>,
    pull_request: Option<serde::de::IgnoredAny>,
}

#[derive(serde::Deserialize)]
struct RawRunComment {
    created_at: String,
    body: Option<String>,
    author_association: Option<String>,
    user: Option<RawSender>,
}

#[must_use]
pub fn parse_run_comment(event_name: &str, payload: &[u8]) -> Option<RunComment> {
    if event_name != RUN_COMMENT_EVENT || payload.len() > WEBHOOK_PAYLOAD_BYTES_MAX {
        return None;
    }
    let raw: RawRunCommentPayload = serde_json::from_slice(payload).ok()?;
    let issue = raw.issue?;
    let comment = raw.comment?;
    if raw.action != RUN_COMMENT_ACTION
        || issue.pull_request.is_none()
        || issue.state.as_deref() != Some("open")
        || comment.body?.trim() != RUN_COMMENT
        || !matches!(
            comment.author_association.as_deref(),
            Some("OWNER" | "MEMBER" | "COLLABORATOR")
        )
        || sender_is_bot(raw.sender.as_ref()) != Some(false)
    {
        return None;
    }
    let sender_login = extract_optional_sender_login(raw.sender.as_ref()).ok()??;
    let author_login = extract_optional_sender_login(comment.user.as_ref()).ok()??;
    if !author_login.eq_ignore_ascii_case(&sender_login) {
        return None;
    }
    let number = std::num::NonZeroU64::new(issue.number?)?;
    let repo_url = extract_repo_url(raw.repository.as_ref()).ok()?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )
    .ok()??;
    let created_at = time::OffsetDateTime::parse(
        &comment.created_at,
        &time::format_description::well_known::Rfc3339,
    )
    .ok()?;
    Some(RunComment { created_at, repository_id, repo_url, number, sender_login })
}

#[must_use]
pub fn github_event_may_start_ci(event_name: &str, action: Option<&str>) -> bool {
    match event_name {
        "push" => true,
        "pull_request" => action.and_then(parse_pull_request_action).is_some(),
        "check_run" | "check_suite" => action == Some(CHECK_RERUN_ACTION),
        RUN_COMMENT_EVENT => action == Some(RUN_COMMENT_ACTION),
        _ => false,
    }
}

fn parse_pull_request_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPullRequestPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    let Some(action) = parse_pull_request_action(raw.action.as_str()) else {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::PullRequestActionIgnored));
    };
    let pull_request = raw.pull_request.ok_or(WebhookParseError::MissingPullRequest)?;
    let number = match (raw.number, pull_request.number) {
        (Some(top_level), Some(nested)) if top_level != nested => {
            return Err(WebhookParseError::MismatchedPullRequestNumber { top_level, nested });
        },
        (Some(value), _) | (_, Some(value)) => std::num::NonZeroU64::new(value)
            .ok_or(WebhookParseError::InvalidPullRequestNumber { value })?,
        (None, None) => return Err(WebhookParseError::MissingPullRequestNumber),
    };
    let repo_url = extract_repo_url(raw.repository.as_ref())?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )?;
    let sender_login = extract_optional_sender_login(raw.sender.as_ref())?;
    let author_login = extract_optional_sender_login(pull_request.user.as_ref())?;
    let head = pull_request.head.ok_or(WebhookParseError::MissingPullRequestHead)?;
    let head_repo_id = extract_optional_repo_id(
        head.repo.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidHeadRepoId,
    )?;
    let head_repo_owner =
        extract_optional_sender_login(head.repo.as_ref().and_then(|repo| repo.owner.as_ref()))?;
    let base = pull_request.base.ok_or(WebhookParseError::MissingPullRequestBase)?;
    if let Some(base_repo_id) = extract_optional_repo_id(
        base.repo.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )? && let Some(top_repo_id) = repository_id
        && base_repo_id != top_repo_id
    {
        return Err(WebhookParseError::InvalidRepositoryId);
    }
    let base_sha = match base.sha {
        Some(sha) => {
            if !is_valid_commit_sha(&sha) {
                return Err(WebhookParseError::InvalidCommitSha { value: sha });
            }
            Some(sha)
        },
        None => None,
    };
    if !crate::validate::is_valid_branch(&base.git_ref) {
        return Err(WebhookParseError::InvalidBranch { value: base.git_ref });
    }
    let before_sha = match action {
        PullRequestAction::Synchronize => parse_before_sha(raw.before)?,
        PullRequestAction::Opened
        | PullRequestAction::Reopened
        | PullRequestAction::ReadyForReview => None,
    };
    let head_branch = head.git_ref.filter(|branch| crate::validate::is_valid_branch(branch));
    if !is_valid_commit_sha(&head.sha) {
        return Err(WebhookParseError::InvalidCommitSha { value: head.sha });
    }
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert_ne!(base.git_ref, "");
    assert!(base.git_ref.len() <= crate::validate::BRANCH_MAX_LEN);
    assert_eq!(head.sha.len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(head.sha, ZERO_COMMIT_SHA);
    Ok(ParsedWebhookEvent::Event(WebhookEvent::PullRequest(Box::new(PullRequestEvent {
        repo_url,
        repository_id,
        head_repo_id,
        head_repo_owner,
        head_branch,
        base_branch: base.git_ref,
        before_sha,
        base_sha,
        number,
        draft: pull_request.draft,
        commit_sha: head.sha,
        action,
        sender_login,
        sender_is_bot: sender_is_bot(raw.sender.as_ref()),
        author_login,
    }))))
}

fn build_check_rerun_event(
    head_sha: Option<String>,
    repository: Option<&RawRepository>,
    sender: Option<&RawSender>,
    target: CheckRerunTarget,
) -> Result<ParsedWebhookEvent, WebhookParseError> {
    let commit_sha = head_sha.ok_or(WebhookParseError::MissingCheckHeadSha)?;
    if !is_valid_commit_sha(&commit_sha) {
        return Err(WebhookParseError::InvalidCommitSha { value: commit_sha });
    }
    let repo_url = extract_repo_url(repository)?;
    let repository_id = extract_optional_repo_id(
        repository.and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )?;
    let sender_login = extract_optional_sender_login(sender)?;
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert_eq!(commit_sha.len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(commit_sha, ZERO_COMMIT_SHA);
    Ok(ParsedWebhookEvent::Event(WebhookEvent::CheckRerun(CheckRerunEvent {
        repo_url,
        repository_id,
        commit_sha,
        target,
        sender_login,
    })))
}

fn parse_check_run_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawCheckRunPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    if raw.action.as_str() != CHECK_RERUN_ACTION {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::CheckActionIgnored));
    }
    let check_run = raw.check_run.ok_or(WebhookParseError::MissingCheckRun)?;
    let raw_check_run_id = check_run.id.ok_or(WebhookParseError::MissingCheckRunId)?;
    let check_run_id = std::num::NonZeroU64::new(raw_check_run_id)
        .ok_or(WebhookParseError::InvalidCheckRunId { value: raw_check_run_id })?;
    build_check_rerun_event(
        check_run.head_sha,
        raw.repository.as_ref(),
        raw.sender.as_ref(),
        CheckRerunTarget::CheckRun { check_run_id },
    )
}

fn parse_check_suite_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawCheckSuitePayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    if raw.action.as_str() != CHECK_RERUN_ACTION {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::CheckActionIgnored));
    }
    let check_suite = raw.check_suite.ok_or(WebhookParseError::MissingCheckSuite)?;
    build_check_rerun_event(
        check_suite.head_sha,
        raw.repository.as_ref(),
        raw.sender.as_ref(),
        CheckRerunTarget::CheckSuite,
    )
}

fn extract_bounded_command_line(body: Option<&str>) -> Option<String> {
    let body = body?;
    let mut scan_end = body.len().min(COMMENT_BODY_SCAN_BYTES_MAX);
    while scan_end > 0 && !body.is_char_boundary(scan_end) {
        scan_end -= 1;
    }
    let window = &body[..scan_end];
    let mut skipped_bytes = 0_usize;
    for raw_line in window.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            skipped_bytes = skipped_bytes.saturating_add(raw_line.len().saturating_add(1));
            continue;
        }
        let line_truncated = scan_end < body.len()
            && skipped_bytes.saturating_add(raw_line.len()) >= scan_end
            && !body[scan_end..].starts_with('\n');
        if line_truncated || trimmed.len() > COMMENT_COMMAND_LINE_MAX_LEN {
            return None;
        }
        return Some(trimmed.to_owned());
    }
    None
}

fn parse_issue_comment_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawIssueCommentPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    if raw.action.as_str() != ISSUE_COMMENT_CREATED_ACTION {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::IssueCommentActionIgnored));
    }
    let issue = raw.issue.ok_or(WebhookParseError::MissingIssue)?;
    if !issue.pull_request.as_ref().is_some_and(serde_json::Value::is_object) {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::IssueCommentNotPullRequest));
    }
    if issue.state.as_deref() != Some(ISSUE_STATE_OPEN) {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::IssueCommentPullRequestClosed));
    }
    let raw_number = issue.number.ok_or(WebhookParseError::MissingIssueNumber)?;
    let pull_request_number = std::num::NonZeroU64::new(raw_number)
        .ok_or(WebhookParseError::InvalidIssueNumber { value: raw_number })?;
    let comment = raw.comment.ok_or(WebhookParseError::MissingComment)?;
    let comment_id = match comment.id {
        None => None,
        Some(value) => Some(
            std::num::NonZeroU64::new(value)
                .ok_or(WebhookParseError::InvalidCommentId { value })?,
        ),
    };
    let repo_url = extract_repo_url(raw.repository.as_ref())?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )?;
    let sender_login = extract_optional_sender_login(raw.sender.as_ref())?;
    let sender_is_bot = match raw.sender.and_then(|sender| sender.account_type).as_deref() {
        Some("Bot") => Some(true),
        Some("User") => Some(false),
        _ => None,
    };
    let command_line = extract_bounded_command_line(comment.body.as_deref());
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    Ok(ParsedWebhookEvent::Event(WebhookEvent::IssueComment(Box::new(IssueCommentEvent {
        repo_url,
        repository_id,
        pull_request_number,
        comment_id,
        command_line,
        sender_login,
        sender_is_bot,
    }))))
}

fn extract_repo_url(repository: Option<&RawRepository>) -> Result<String, WebhookParseError> {
    let repo = repository.ok_or(WebhookParseError::MissingRepositoryUrl)?;
    let normalized = match (repo.html_url.as_deref(), repo.clone_url.as_deref()) {
        (Some(html), Some(clone)) => {
            let normalized_html = normalize_repo_url(html).ok_or_else(|| {
                WebhookParseError::InvalidRepositoryUrl { value: html.to_owned() }
            })?;
            let normalized_clone = normalize_repo_url(clone).ok_or_else(|| {
                WebhookParseError::InvalidRepositoryUrl { value: clone.to_owned() }
            })?;
            if normalized_html != normalized_clone {
                return Err(WebhookParseError::MismatchedRepositoryUrls {
                    html_url: normalized_html,
                    clone_url: normalized_clone,
                });
            }
            normalized_html
        },
        (Some(html), None) => normalize_repo_url(html)
            .ok_or_else(|| WebhookParseError::InvalidRepositoryUrl { value: html.to_owned() })?,
        (None, Some(clone)) => normalize_repo_url(clone)
            .ok_or_else(|| WebhookParseError::InvalidRepositoryUrl { value: clone.to_owned() })?,
        (None, None) => return Err(WebhookParseError::MissingRepositoryUrl),
    };
    assert!(normalized.starts_with(HTTPS_SCHEME));
    assert!(normalized.len() <= crate::validate::REPO_URL_MAX_LEN);
    Ok(normalized)
}

fn extract_optional_repo_id(
    raw_id: Option<u64>,
    error: WebhookParseError,
) -> Result<Option<std::num::NonZeroU64>, WebhookParseError> {
    match raw_id {
        None => Ok(None),
        Some(value) => std::num::NonZeroU64::new(value).map(Some).ok_or(error),
    }
}

fn sender_is_bot(sender: Option<&RawSender>) -> Option<bool> {
    match sender?.account_type.as_deref() {
        Some("Bot") => Some(true),
        Some("User") => Some(false),
        _ => None,
    }
}

fn extract_optional_sender_login(
    sender: Option<&RawSender>,
) -> Result<Option<String>, WebhookParseError> {
    let Some(login) = sender.and_then(|item| item.login.as_deref()) else {
        return Ok(None);
    };
    if !is_valid_github_sender_login(login) {
        return Err(WebhookParseError::InvalidSenderLogin { value: login.to_owned() });
    }
    assert_ne!(login, "");
    assert!(login.len() <= GITHUB_SENDER_LOGIN_MAX_LEN);
    Ok(Some(login.to_owned()))
}

fn is_valid_github_sender_login(value: &str) -> bool {
    let base = value.strip_suffix(GITHUB_BOT_SUFFIX).unwrap_or(value);
    if base.is_empty() || base.len() > GITHUB_LOGIN_BASE_MAX_LEN {
        return false;
    }
    if base.contains("--") {
        return false;
    }
    let bytes = base.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
}

#[must_use]
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(prefix) = parts.next() else {
        unreachable!("split always yields at least one part");
    };
    let Some(suffix) = parts.next_back() else {
        return pattern == text;
    };
    let Some(mut rest) = text.strip_prefix(prefix).and_then(|s| s.strip_suffix(suffix)) else {
        return false;
    };
    for part in parts {
        let Some((_, after)) = rest.split_once(part) else {
            return false;
        };
        rest = after;
    }
    true
}

fn matches_ref_pattern(patterns: &[String], name: &str) -> bool {
    assert_ne!(name, "");
    assert!(name.len() <= crate::validate::BRANCH_MAX_LEN);
    assert!(patterns.len() <= crate::validate::TRIGGER_BRANCHES_MAX);
    patterns.iter().any(|pattern| glob_matches(pattern, name))
}

fn branch_matches_policy(config: &crate::schema::ProjectConfig, branch: &str) -> bool {
    assert_ne!(branch, "");
    let allowlist = config.triggers().branches();
    assert!(allowlist.len() <= crate::validate::TRIGGER_BRANCHES_MAX);
    if allowlist.is_empty() {
        branch == config.project().default_branch()
    } else {
        matches_ref_pattern(allowlist, branch)
    }
}

fn tag_matches_policy(config: &crate::schema::ProjectConfig, tag: &str) -> bool {
    assert_ne!(tag, "");
    let allowlist = config.triggers().tags();
    assert!(allowlist.len() <= crate::validate::TRIGGER_BRANCHES_MAX);
    allowlist.is_empty() || matches_ref_pattern(allowlist, tag)
}

fn decode_sha256_header(signature_header: &str) -> Option<[u8; SHA256_BYTES]> {
    let hex = signature_header.strip_prefix(SIGNATURE_PREFIX)?;
    let hex_bytes = hex.as_bytes();
    if hex_bytes.len() != SHA256_HEX_LEN {
        return None;
    }
    let (pairs, remainder) = hex_bytes.as_chunks::<2>();
    assert_eq!(pairs.len(), SHA256_BYTES);
    assert_eq!(remainder, b"");
    let mut decoded = [0_u8; SHA256_BYTES];
    for (slot, pair) in decoded.iter_mut().zip(pairs) {
        let high = decode_lower_hex_nibble(pair[0])?;
        let low = decode_lower_hex_nibble(pair[1])?;
        *slot = (high << 4) + low;
    }
    Some(decoded)
}

const fn decode_lower_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn is_valid_commit_sha(value: &str) -> bool {
    if value.len() != COMMIT_SHA_HEX_LEN {
        return false;
    }
    assert_eq!(value.len(), COMMIT_SHA_HEX_LEN);
    value != ZERO_COMMIT_SHA && value.bytes().all(crate::validate::is_lower_hex)
}

fn normalize_authority(authority: &str) -> Option<String> {
    assert!(authority.len() < crate::validate::REPO_URL_MAX_LEN);
    let (host, port) = match authority.split_once(':') {
        Some((left, right)) => (left, Some(right)),
        None => (authority, None),
    };
    if !host.split('.').all(crate::validate::is_valid_host_label) {
        return None;
    }
    if let Some(port_value) = port
        && !crate::validate::is_valid_port(port_value)
    {
        return None;
    }
    let lowered_host = host.to_ascii_lowercase();
    let normalized = match port {
        None | Some(HTTPS_DEFAULT_PORT) => lowered_host,
        Some(port_value) => format!("{lowered_host}:{port_value}"),
    };
    assert_ne!(normalized, "");
    assert!(normalized.len() <= authority.len());
    Some(normalized)
}

fn normalize_repo_path(path: &str) -> Option<&str> {
    const GIT_SUFFIX: &str = ".git";
    assert!(path.len() < crate::validate::REPO_URL_MAX_LEN);
    let stripped = path.strip_suffix(GIT_SUFFIX).unwrap_or(path);
    if stripped.ends_with(GIT_SUFFIX) || !crate::validate::is_valid_url_path(stripped) {
        return None;
    }
    assert_ne!(stripped, "");
    assert!(stripped.len() <= path.len());
    Some(stripped)
}
