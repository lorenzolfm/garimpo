use sha2::Digest as _;

const SENDERS_MAX: usize = 8;
const BRANCHES_MAX: usize = 4;
const HMAC_BLOCK_BYTES: usize = 64;
const DEDUP_CAPACITY: std::num::NonZeroUsize = match std::num::NonZeroUsize::new(2) {
    Some(value) => value,
    None => unreachable!(),
};

const _: () = assert!(SENDERS_MAX <= features::github::TRUSTED_SENDERS_MAX);
const _: () = assert!(BRANCHES_MAX <= project_config::TRIGGER_BRANCHES_MAX);
const _: () = assert!(HMAC_BLOCK_BYTES == 64);

#[derive(Debug, arbitrary::Arbitrary)]
struct RoutingFlags {
    on_push: bool,
    on_pull_request: bool,
    allow_forks: bool,
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Input<'bytes> {
    secret: &'bytes [u8],
    signature_header: &'bytes str,
    event_name: &'bytes str,
    delivery_id: &'bytes str,
    other_delivery_id: &'bytes str,
    repo_url: &'bytes str,
    trusted_senders_csv: &'bytes str,
    trusted_senders: Vec<&'bytes str>,
    flags: RoutingFlags,
    match_repo: bool,
    branches: Vec<&'bytes str>,
    payload: &'bytes [u8],
}

fn hmac_sha256_header(secret: &[u8], payload: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    let mut key_block = [0_u8; HMAC_BLOCK_BYTES];
    if secret.len() > HMAC_BLOCK_BYTES {
        let hashed: [u8; 32] = sha2::Sha256::digest(secret).into();
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..secret.len()].copy_from_slice(secret);
    }

    let mut ipad = [0x36_u8; HMAC_BLOCK_BYTES];
    let mut opad = [0x5c_u8; HMAC_BLOCK_BYTES];
    for index in 0..HMAC_BLOCK_BYTES {
        ipad[index] ^= key_block[index];
        opad[index] ^= key_block[index];
    }

    let mut inner = sha2::Sha256::new();
    inner.update(ipad);
    inner.update(payload);
    let inner_digest: [u8; 32] = inner.finalize().into();

    let mut outer = sha2::Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let digest: [u8; 32] = outer.finalize().into();

    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256=");
    for byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    assert!(out.starts_with("sha256="));
    assert_eq!(out.len(), 7 + 64);
    out
}

fn flip_last_hex_char(header: &str) -> String {
    assert_ne!(header, "");
    let mut bytes = header.as_bytes().to_vec();
    if let Some(last) = bytes.last_mut() {
        *last = if *last == b'0' { b'1' } else { b'0' };
    }
    let flipped = String::from_utf8(bytes)
        .unwrap_or_else(|error| unreachable!("flipped ASCII hex stays UTF-8: {error}"));
    assert_eq!(flipped.len(), header.len());
    assert_ne!(flipped, header);
    flipped
}

fn build_config(
    repo_url: &str,
    on_push: bool,
    on_pull_request: bool,
    branches: &[&str],
) -> Option<project_config::ProjectConfig> {
    let mut valid_branches = Vec::new();
    for branch in branches.iter().take(BRANCHES_MAX) {
        if !branch.is_empty()
            && branch.len() <= 64
            && branch
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'/'))
            && !branch.starts_with('-')
            && !branch.starts_with('/')
            && !branch.ends_with('/')
            && !branch.contains("//")
            && !valid_branches.contains(branch)
        {
            valid_branches.push(*branch);
        }
    }
    assert!(valid_branches.len() <= BRANCHES_MAX);
    let branches_toml = serde_json::to_string(&valid_branches).ok()?;
    let repo_toml = serde_json::to_string(repo_url).ok()?;
    let manifest = format!(
        "[project]\nslug = \"garimpo\"\nrepo_url = {repo_toml}\ndefault_branch = \"main\"\n\n\
         [triggers]\non_push = {on_push}\non_pull_request = {on_pull_request}\n\
         branches = {branches_toml}\n\n\
         [[fuzz_targets]]\nname = \"target\"\nimage = \"ghcr.io/lorenzolfm/garimpo-fuzz:main\"\n\
         binary = \"/targets/target\"\ndefault_duration_seconds = 60\ncpu_millicores = 500\n\
         memory_mib = 256\n"
    );
    project_config::parse(&manifest).ok()
}

pub fn run(data: &[u8]) {
    if let Ok(body) = std::str::from_utf8(data)
        && let Some(items) = features::before_merge::unchecked(body)
    {
        assert!(items.len() <= 16384);
        assert!(!items.contains('\0'));
    }
    for event_name in ["push", "pull_request", "check_run", "check_suite", "issue_comment"] {
        if let Ok(project_config::ParsedWebhookEvent::Event(event)) =
            project_config::parse_github_webhook(event_name, data)
        {
            assert!(event.repo_url().starts_with("https://"));
            match event_name {
                "issue_comment" => {
                    assert_eq!(event.commit_sha(), None);
                    assert_eq!(event.target_branch(), None);
                    assert!(matches!(event, project_config::WebhookEvent::IssueComment(_)));
                },
                "check_run" => {
                    assert!(event.commit_sha().is_some_and(|sha| sha.len() == 40));
                    assert_eq!(event.target_branch(), None);
                    assert!(matches!(
                        event,
                        project_config::WebhookEvent::CheckRerun(ref rerun)
                            if matches!(
                                rerun.target(),
                                project_config::CheckRerunTarget::CheckRun { .. }
                            )
                    ));
                },
                "check_suite" => {
                    assert!(event.commit_sha().is_some_and(|sha| sha.len() == 40));
                    assert_eq!(event.target_branch(), None);
                    assert!(matches!(
                        event,
                        project_config::WebhookEvent::CheckRerun(ref rerun)
                            if rerun.target() == project_config::CheckRerunTarget::CheckSuite
                    ));
                },
                "push" if matches!(&event, project_config::WebhookEvent::Push(p) if p.is_tag()) => {
                    assert!(event.commit_sha().is_some_and(|sha| sha.len() == 40));
                    assert_eq!(event.target_branch(), None);
                },
                _ => {
                    assert!(event.commit_sha().is_some_and(|sha| sha.len() == 40));
                    assert!(event.target_branch().is_some_and(|branch| !branch.is_empty()));
                },
            }
            let trust = project_config::evaluate_webhook_trust(&event, &["lorenzolfm"], false);
            if event.sender_login().is_none() {
                assert_eq!(trust, project_config::TrustCheck::MissingSender);
            }
        }
    }

    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };

    let check = project_config::verify_github_signature(
        input.secret,
        input.payload,
        input.signature_header,
    );
    assert_eq!(check == project_config::SignatureCheck::EmptySecret, input.secret.is_empty());
    if !input.secret.is_empty() && input.payload.len() <= project_config::WEBHOOK_PAYLOAD_BYTES_MAX
    {
        let valid_header = hmac_sha256_header(input.secret, input.payload);
        assert_eq!(
            project_config::verify_github_signature(input.secret, input.payload, &valid_header),
            project_config::SignatureCheck::Valid
        );
        let tampered = flip_last_hex_char(&valid_header);
        assert_eq!(
            project_config::verify_github_signature(input.secret, input.payload, &tampered),
            project_config::SignatureCheck::InvalidSignature
        );
    }

    let secret_parsed = features::github::WebhookSecret::try_new(input.secret.to_vec());
    assert_eq!(
        secret_parsed.is_ok(),
        !input.secret.is_empty()
            && input.secret.len() <= features::github::WEBHOOK_SECRET_BYTES_MAX
    );

    if let Ok(parsed_senders) =
        input.trusted_senders_csv.parse::<features::github::TrustedSenders>()
    {
        assert_ne!(parsed_senders.as_slice(), []);
        assert!(parsed_senders.as_slice().len() <= features::github::TRUSTED_SENDERS_MAX);
        assert!(parsed_senders.contains_login(parsed_senders.as_slice()[0].as_str()));
    }

    if let Some(normalized) = project_config::normalize_repo_url(input.repo_url) {
        assert!(normalized.starts_with("https://"));
        assert!(normalized.len() <= input.repo_url.len());
        assert_eq!(
            project_config::normalize_repo_url(&normalized).as_deref(),
            Some(normalized.as_str())
        );
    }

    if let Ok(mut dedup) = project_config::DeliveryDeduplicator::new(DEDUP_CAPACITY)
        && let Ok(first) = project_config::DeliveryId::parse(input.delivery_id)
    {
        assert_eq!(first.as_str(), input.delivery_id);
        assert!(first.as_str().len() <= project_config::WEBHOOK_DELIVERY_ID_MAX_LEN);
        assert_eq!(dedup.check_and_record(first.clone()), project_config::DeliveryStatus::Fresh);
        assert_eq!(dedup.check_and_record(first), project_config::DeliveryStatus::Duplicate);
        if let Ok(second) = project_config::DeliveryId::parse(input.other_delivery_id) {
            let matches_first = second.as_str() == input.delivery_id;
            let status = dedup.check_and_record(second);
            assert_eq!(status == project_config::DeliveryStatus::Duplicate, matches_first);
        }
        assert!(dedup.len() <= DEDUP_CAPACITY.get());
    }

    let parsed = project_config::parse_github_webhook(input.event_name, input.payload);
    if let Ok(project_config::ParsedWebhookEvent::Event(event)) = parsed {
        assert!(event.repo_url().starts_with("https://"));
        assert_eq!(
            project_config::normalize_repo_url(event.repo_url()).as_deref(),
            Some(event.repo_url())
        );
        if let Some(commit_sha) = event.commit_sha() {
            assert_eq!(commit_sha.len(), 40);
            assert!(
                commit_sha.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
            );
        }

        let senders: Vec<&str> = input.trusted_senders.iter().copied().take(SENDERS_MAX).collect();
        let trust =
            project_config::evaluate_webhook_trust(&event, &senders, input.flags.allow_forks);
        if senders.is_empty() && event.sender_login().is_some() {
            assert!(matches!(trust, project_config::TrustCheck::UntrustedSender { .. }));
        }

        let config_repo =
            if input.match_repo { event.repo_url() } else { "https://github.com/other/repo" };
        if let Some(config) = build_config(
            config_repo,
            input.flags.on_push,
            input.flags.on_pull_request,
            &input.branches,
        ) {
            let decision = project_config::evaluate_trigger(&config, &event);
            if !input.match_repo && config_repo != event.repo_url() {
                assert_eq!(
                    decision,
                    project_config::TriggerDecision::Skip(
                        project_config::SkipReason::RepositoryMismatch
                    )
                );
            } else if input.match_repo {
                match (&event, &decision) {
                    (
                        project_config::WebhookEvent::Push(push),
                        project_config::TriggerDecision::Trigger { .. },
                    ) => {
                        assert!(input.flags.on_push);
                        assert!(!push.skips_ci());
                    },
                    (
                        project_config::WebhookEvent::PullRequest(pull_request),
                        project_config::TriggerDecision::Trigger { .. },
                    ) => {
                        assert!(input.flags.on_pull_request);
                        assert!(!config.triggers().on_draft_pull_request());
                        assert!(!pull_request.is_draft());
                    },
                    (project_config::WebhookEvent::CheckRerun(_), _) => {
                        assert_eq!(
                            decision,
                            project_config::TriggerDecision::Skip(
                                project_config::SkipReason::CheckRerun
                            )
                        );
                    },
                    _ => {},
                }
            }
        }
    }
}
