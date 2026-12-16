use ctutils::CtEq as _;
use hmac::Mac as _;

pub const WEBHOOK_PAYLOAD_BYTES_MAX: usize = 1_048_576;
pub const WEBHOOK_EVENT_NAME_MAX_LEN: usize = 64;
pub const WEBHOOK_DELIVERY_ID_MAX_LEN: usize = 128;
pub const GITHUB_SENDER_LOGIN_MAX_LEN: usize = 44;
pub const DELIVERY_DEDUP_CAPACITY_MAX: usize = 65_536;
pub const TRUSTED_SENDERS_MAX: usize = 64;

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

struct PullRequestTrustFields<'a> {
    sender_login: Option<&'a str>,
    author_login: Option<&'a str>,
    repository_id: Option<std::num::NonZeroU64>,
    head_repo_id: Option<std::num::NonZeroU64>,
    head_repo_owner: Option<&'a str>,
}

fn evaluate_pull_request_trust(
    fields: &PullRequestTrustFields<'_>,
    trusted_senders: &[&str],
    allow_forks: bool,
) -> TrustCheck {
    assert!(trusted_senders.len() <= TRUSTED_SENDERS_MAX);
    let Some(sender) = fields.sender_login else {
        return TrustCheck::MissingSender;
    };
    if !trusted_senders.iter().any(|allowed| allowed.eq_ignore_ascii_case(sender)) {
        return TrustCheck::UntrustedSender { sender: sender.to_owned() };
    }
    let Some(author) = fields.author_login else {
        return TrustCheck::MissingAuthor;
    };
    if !trusted_senders.iter().any(|allowed| allowed.eq_ignore_ascii_case(author)) {
        return TrustCheck::UntrustedAuthor { author: author.to_owned() };
    }
    if !allow_forks {
        let Some(base_repo_id) = fields.repository_id else {
            return TrustCheck::MissingRepositoryId;
        };
        let Some(head_repo_id) = fields.head_repo_id else {
            return TrustCheck::MissingHeadRepositoryId;
        };
        if head_repo_id != base_repo_id {
            return TrustCheck::ForkPullRequest { base_repo_id, head_repo_id };
        }
    } else if let Some(head_owner) = fields.head_repo_owner
        && !trusted_senders.iter().any(|allowed| allowed.eq_ignore_ascii_case(head_owner))
    {
        return TrustCheck::UntrustedHeadOwner { owner: head_owner.to_owned() };
    }
    TrustCheck::Trusted
}

pub fn evaluate_webhook_trust(
    event: &WebhookEvent,
    trusted_senders: &[&str],
    allow_forks: bool,
) -> TrustCheck {
    assert!(trusted_senders.len() <= TRUSTED_SENDERS_MAX);
    match event {
        WebhookEvent::Push(push) => {
            let Some(sender) = push.sender_login() else {
                return TrustCheck::MissingSender;
            };
            if !trusted_senders.iter().any(|allowed| allowed.eq_ignore_ascii_case(sender)) {
                return TrustCheck::UntrustedSender { sender: sender.to_owned() };
            }
            TrustCheck::Trusted
        },
        WebhookEvent::PullRequest(pull_request) => evaluate_pull_request_trust(
            &PullRequestTrustFields {
                sender_login: pull_request.sender_login(),
                author_login: pull_request.author_login(),
                repository_id: pull_request.repository_id(),
                head_repo_id: pull_request.head_repo_id(),
                head_repo_owner: pull_request.head_repo_owner(),
            },
            trusted_senders,
            allow_forks,
        ),
    }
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
}

impl WebhookEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        match self {
            Self::Push(push) => push.repo_url(),
            Self::PullRequest(pull_request) => pull_request.repo_url(),
        }
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        match self {
            Self::Push(push) => push.commit_sha(),
            Self::PullRequest(pull_request) => pull_request.commit_sha(),
        }
    }

    #[must_use]
    pub fn target_branch(&self) -> &str {
        match self {
            Self::Push(push) => push.branch(),
            Self::PullRequest(pull_request) => pull_request.base_branch(),
        }
    }

    #[must_use]
    pub fn sender_login(&self) -> Option<&str> {
        match self {
            Self::Push(push) => push.sender_login(),
            Self::PullRequest(pull_request) => pull_request.sender_login(),
        }
    }

    #[must_use]
    pub const fn repository_id(&self) -> Option<std::num::NonZeroU64> {
        match self {
            Self::Push(push) => push.repository_id(),
            Self::PullRequest(pull_request) => pull_request.repository_id(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushEvent {
    repo_url: String,
    repository_id: Option<std::num::NonZeroU64>,
    branch: String,
    commit_sha: String,
    before_sha: Option<String>,
    sender_login: Option<String>,
}

impl PushEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub const fn repository_id(&self) -> Option<std::num::NonZeroU64> {
        self.repository_id
    }

    #[must_use]
    pub fn branch(&self) -> &str {
        &self.branch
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
}

impl std::fmt::Display for PullRequestAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opened => formatter.write_str("opened"),
            Self::Synchronize => formatter.write_str("synchronize"),
            Self::Reopened => formatter.write_str("reopened"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyForReviewPullRequest {
    repository_id: std::num::NonZeroU64,
    repo_url: String,
    pr_number: std::num::NonZeroU64,
    head_repo_id: Option<std::num::NonZeroU64>,
    head_repo_owner: Option<String>,
    head_branch: Option<String>,
    sender_login: Option<String>,
    author_login: Option<String>,
}

impl ReadyForReviewPullRequest {
    #[must_use]
    pub const fn repository_id(&self) -> std::num::NonZeroU64 {
        self.repository_id
    }

    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub const fn number(&self) -> std::num::NonZeroU64 {
        self.pr_number
    }

    #[must_use]
    pub fn head_branch(&self) -> Option<&str> {
        self.head_branch.as_deref()
    }

    #[must_use]
    pub const fn is_same_repository(&self) -> bool {
        match self.head_repo_id {
            Some(head_id) => head_id.get() == self.repository_id.get(),
            None => false,
        }
    }

    pub fn evaluate_trust(&self, trusted_senders: &[&str], allow_forks: bool) -> TrustCheck {
        evaluate_pull_request_trust(
            &PullRequestTrustFields {
                sender_login: self.sender_login.as_deref(),
                author_login: self.author_login.as_deref(),
                repository_id: Some(self.repository_id),
                head_repo_id: self.head_repo_id,
                head_repo_owner: self.head_repo_owner.as_deref(),
            },
            trusted_senders,
            allow_forks,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullRequestStateChange {
    ClosedOrDraft {
        repository_id: std::num::NonZeroU64,
        repo_url: String,
        pr_number: std::num::NonZeroU64,
    },
    ReadyForReview(Box<ReadyForReviewPullRequest>),
    BranchDeleted {
        repository_id: std::num::NonZeroU64,
        repo_url: String,
        branch: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestEvent {
    repo_url: String,
    repository_id: Option<std::num::NonZeroU64>,
    head_repo_id: Option<std::num::NonZeroU64>,
    head_repo_owner: Option<String>,
    head_branch: Option<String>,
    base_branch: String,
    base_sha: Option<String>,
    number: std::num::NonZeroU64,
    commit_sha: String,
    action: PullRequestAction,
    sender_login: Option<String>,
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
    pub fn base_sha(&self) -> Option<&str> {
        self.base_sha.as_deref()
    }

    #[must_use]
    pub const fn number(&self) -> std::num::NonZeroU64 {
        self.number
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
    pub fn author_login(&self) -> Option<&str> {
        self.author_login.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    Ping,
    UnsupportedEvent,
    TagPush,
    UnsupportedRef,
    BranchDeleted,
    PullRequestDraft,
    PullRequestActionIgnored,
}

impl std::fmt::Display for IgnoreReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ping => formatter.write_str("ping event"),
            Self::UnsupportedEvent => formatter.write_str("unsupported GitHub event"),
            Self::TagPush => formatter.write_str("tag push ref"),
            Self::UnsupportedRef => formatter.write_str("non-branch git ref"),
            Self::BranchDeleted => formatter.write_str("branch deletion push"),
            Self::PullRequestDraft => formatter.write_str("draft pull request"),
            Self::PullRequestActionIgnored => formatter.write_str("ignored pull request action"),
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
    MissingCommitSha,
    InvalidCommitSha { value: String },
    MissingPullRequest,
    MissingPullRequestHead,
    MissingPullRequestBase,
    MissingPullRequestNumber,
    InvalidPullRequestNumber { value: u64 },
    MismatchedPullRequestNumber { top_level: u64, nested: u64 },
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
        _ => Ok(ParsedWebhookEvent::Ignored(IgnoreReason::UnsupportedEvent)),
    }
}

#[must_use]
pub fn parse_github_webhook_state_change(
    event_name: &str,
    payload: &[u8],
) -> Option<PullRequestStateChange> {
    if payload.len() > WEBHOOK_PAYLOAD_BYTES_MAX {
        return None;
    }
    match event_name {
        "push" => parse_push_branch_deleted(payload),
        "pull_request" => parse_pull_request_state_change(payload),
        _ => None,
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
    PullRequest { number: std::num::NonZeroU64, base_branch: String, action: PullRequestAction },
}

impl std::fmt::Display for TriggerReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Push { branch } => write!(formatter, "push to {branch}"),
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
    PullRequestTriggersDisabled,
    BranchNotAllowed,
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RepositoryMismatch => formatter.write_str("repository URL mismatch"),
            Self::PushTriggersDisabled => formatter.write_str("push triggers disabled"),
            Self::PullRequestTriggersDisabled => {
                formatter.write_str("pull request triggers disabled")
            },
            Self::BranchNotAllowed => formatter.write_str("branch not in trigger allowlist"),
        }
    }
}

pub fn evaluate_trigger(
    config: &crate::schema::ProjectConfig,
    event: &WebhookEvent,
) -> TriggerDecision {
    assert!(event.repo_url().starts_with(HTTPS_SCHEME));
    assert_eq!(event.commit_sha().len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(event.commit_sha(), ZERO_COMMIT_SHA);
    let Some(config_repo) = normalize_repo_url(config.project().repo_url()) else {
        return TriggerDecision::Skip(SkipReason::RepositoryMismatch);
    };
    assert!(config_repo.starts_with(HTTPS_SCHEME));
    if config_repo != event.repo_url() {
        return TriggerDecision::Skip(SkipReason::RepositoryMismatch);
    }
    match event {
        WebhookEvent::Push(push) => {
            if !config.triggers().on_push() {
                return TriggerDecision::Skip(SkipReason::PushTriggersDisabled);
            }
            if !branch_matches_policy(config, push.branch()) {
                return TriggerDecision::Skip(SkipReason::BranchNotAllowed);
            }
            TriggerDecision::Trigger {
                commit_sha: push.commit_sha.clone(),
                ref_name: format!("{HEADS_REF_PREFIX}{}", push.branch),
                reason: TriggerReason::Push { branch: push.branch.clone() },
            }
        },
        WebhookEvent::PullRequest(pull_request) => {
            if !config.triggers().on_pull_request() {
                return TriggerDecision::Skip(SkipReason::PullRequestTriggersDisabled);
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
    login: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawHeadRepo {
    id: Option<u64>,
    owner: Option<RawSender>,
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
}

#[derive(serde::Deserialize)]
struct RawPullRequestPayload {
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

fn parse_push_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPushPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    if raw.git_ref.starts_with(TAGS_REF_PREFIX) {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::TagPush));
    }
    let Some(branch) = raw.git_ref.strip_prefix(HEADS_REF_PREFIX) else {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::UnsupportedRef));
    };
    if raw.deleted || raw.after.as_deref() == Some(ZERO_COMMIT_SHA) {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::BranchDeleted));
    }
    if !crate::validate::is_valid_branch(branch) {
        return Err(WebhookParseError::InvalidBranch { value: branch.to_owned() });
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
    let before_sha = match raw.before {
        None => None,
        Some(ref sha) if sha == ZERO_COMMIT_SHA => None,
        Some(sha) => {
            if !is_valid_commit_sha(&sha) {
                return Err(WebhookParseError::InvalidCommitSha { value: sha });
            }
            Some(sha)
        },
    };
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert_ne!(branch, "");
    assert!(branch.len() <= crate::validate::BRANCH_MAX_LEN);
    assert_eq!(commit_sha.len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(commit_sha, ZERO_COMMIT_SHA);
    if let Some(ref before) = before_sha {
        assert_eq!(before.len(), COMMIT_SHA_HEX_LEN);
        assert_ne!(before, ZERO_COMMIT_SHA);
    }
    Ok(ParsedWebhookEvent::Event(WebhookEvent::Push(PushEvent {
        repo_url,
        repository_id,
        branch: branch.to_owned(),
        commit_sha,
        before_sha,
        sender_login,
    })))
}

fn parse_push_branch_deleted(payload: &[u8]) -> Option<PullRequestStateChange> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPushPayload = serde_json::from_slice(payload).ok()?;
    let branch = raw.git_ref.strip_prefix(HEADS_REF_PREFIX)?;
    if !(raw.deleted || raw.after.as_deref() == Some(ZERO_COMMIT_SHA)) {
        return None;
    }
    if !crate::validate::is_valid_branch(branch) {
        return None;
    }
    let repo_url = extract_repo_url(raw.repository.as_ref()).ok()?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )
    .ok()??;
    Some(PullRequestStateChange::BranchDeleted {
        repository_id,
        repo_url,
        branch: branch.to_owned(),
    })
}

fn parse_pull_request_state_change(payload: &[u8]) -> Option<PullRequestStateChange> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPullRequestPayload = serde_json::from_slice(payload).ok()?;
    let pull_request = raw.pull_request?;
    let pr_number = extract_pull_request_number(raw.number, pull_request.number).ok()?;
    let repo_url = extract_repo_url(raw.repository.as_ref()).ok()?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )
    .ok()??;
    match (raw.action.as_str(), pull_request.draft) {
        ("closed" | "converted_to_draft", _) | ("opened" | "synchronize" | "reopened", true) => {
            Some(PullRequestStateChange::ClosedOrDraft { repository_id, repo_url, pr_number })
        },
        ("ready_for_review", false) => {
            let sender_login = extract_optional_sender_login(raw.sender.as_ref()).ok()?;
            let author_login = extract_optional_sender_login(pull_request.user.as_ref()).ok()?;
            let head = pull_request.head?;
            let head_repo_id = extract_optional_repo_id(
                head.repo.as_ref().and_then(|repo| repo.id),
                WebhookParseError::InvalidHeadRepoId,
            )
            .ok()?;
            let head_repo_owner = extract_optional_sender_login(
                head.repo.as_ref().and_then(|repo| repo.owner.as_ref()),
            )
            .ok()?;
            if let Some(base) = pull_request.base
                && let Some(base_repo_id) = extract_optional_repo_id(
                    base.repo.as_ref().and_then(|repo| repo.id),
                    WebhookParseError::InvalidRepositoryId,
                )
                .ok()?
                && base_repo_id != repository_id
            {
                return None;
            }
            let head_branch =
                head.git_ref.filter(|branch| crate::validate::is_valid_branch(branch));
            assert!(repo_url.starts_with(HTTPS_SCHEME));
            Some(PullRequestStateChange::ReadyForReview(Box::new(ReadyForReviewPullRequest {
                repository_id,
                repo_url,
                pr_number,
                head_repo_id,
                head_repo_owner,
                head_branch,
                sender_login,
                author_login,
            })))
        },
        _ => None,
    }
}

fn extract_pull_request_number(
    top_level: Option<u64>,
    nested: Option<u64>,
) -> Result<std::num::NonZeroU64, WebhookParseError> {
    match (top_level, nested) {
        (Some(top), Some(inner)) if top != inner => {
            Err(WebhookParseError::MismatchedPullRequestNumber { top_level: top, nested: inner })
        },
        (Some(value), _) | (_, Some(value)) => std::num::NonZeroU64::new(value)
            .ok_or(WebhookParseError::InvalidPullRequestNumber { value }),
        (None, None) => Err(WebhookParseError::MissingPullRequestNumber),
    }
}

fn build_pull_request_event(
    action: PullRequestAction,
    number: std::num::NonZeroU64,
    repo_url: String,
    repository_id: Option<std::num::NonZeroU64>,
    sender: Option<&RawSender>,
    pull_request: RawPullRequest,
) -> Result<PullRequestEvent, WebhookParseError> {
    let sender_login = extract_optional_sender_login(sender)?;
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
    let head_branch = head.git_ref.filter(|branch| crate::validate::is_valid_branch(branch));
    if !is_valid_commit_sha(&head.sha) {
        return Err(WebhookParseError::InvalidCommitSha { value: head.sha });
    }
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert_ne!(base.git_ref, "");
    assert!(base.git_ref.len() <= crate::validate::BRANCH_MAX_LEN);
    assert_eq!(head.sha.len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(head.sha, ZERO_COMMIT_SHA);
    Ok(PullRequestEvent {
        repo_url,
        repository_id,
        head_repo_id,
        head_repo_owner,
        head_branch,
        base_branch: base.git_ref,
        base_sha,
        number,
        commit_sha: head.sha,
        action,
        sender_login,
        author_login,
    })
}

fn parse_pull_request_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPullRequestPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    let action = match raw.action.as_str() {
        "opened" => PullRequestAction::Opened,
        "synchronize" => PullRequestAction::Synchronize,
        "reopened" => PullRequestAction::Reopened,
        _ => return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::PullRequestActionIgnored)),
    };
    let pull_request = raw.pull_request.ok_or(WebhookParseError::MissingPullRequest)?;
    if pull_request.draft {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::PullRequestDraft));
    }
    let number = extract_pull_request_number(raw.number, pull_request.number)?;
    let repo_url = extract_repo_url(raw.repository.as_ref())?;
    let repository_id = extract_optional_repo_id(
        raw.repository.as_ref().and_then(|repo| repo.id),
        WebhookParseError::InvalidRepositoryId,
    )?;
    let event = build_pull_request_event(
        action,
        number,
        repo_url,
        repository_id,
        raw.sender.as_ref(),
        pull_request,
    )?;
    Ok(ParsedWebhookEvent::Event(WebhookEvent::PullRequest(Box::new(event))))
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

fn branch_matches_policy(config: &crate::schema::ProjectConfig, branch: &str) -> bool {
    assert_ne!(branch, "");
    let allowlist = config.triggers().branches();
    assert!(allowlist.len() <= crate::validate::TRIGGER_BRANCHES_MAX);
    if allowlist.is_empty() {
        branch == config.project().default_branch()
    } else {
        allowlist.iter().any(|allowed| allowed == branch)
    }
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
    assert!(path.len() < crate::validate::REPO_URL_MAX_LEN);
    let stripped = path.strip_suffix(".git").unwrap_or(path);
    if !crate::validate::is_valid_url_path(stripped) {
        return None;
    }
    assert_ne!(stripped, "");
    assert!(stripped.len() <= path.len());
    Some(stripped)
}
