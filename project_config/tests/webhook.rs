use hmac::Mac as _;

const ELO_CONFIG: &str = include_str!("../../examples/elo-garimpo.toml");
const SAMPLE_SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const ZERO_SHA: &str = "0000000000000000000000000000000000000000";
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

const fn nonzero(value: u64) -> std::num::NonZeroU64 {
    match std::num::NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

fn sign_payload(secret: &[u8], payload: &[u8]) -> String {
    let mut mac = <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC takes a key of any length"));
    mac.update(payload);
    let digest = mac.finalize().into_bytes();
    let mut header = String::from("sha256=");
    for byte in digest {
        header.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
        header.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
    }
    header
}

fn config_with_triggers(
    repo_url: &str,
    default_branch: &str,
    on_push: bool,
    on_pull_request: bool,
    branches: &[&str],
) -> Result<project_config::ProjectConfig, project_config::ParseError> {
    let branch_items: Vec<String> = branches.iter().map(|branch| format!("{branch:?}")).collect();
    let input = format!(
        "[project]\n\
         slug = \"sample\"\n\
         repo_url = {repo_url:?}\n\
         default_branch = {default_branch:?}\n\
         \n\
         [triggers]\n\
         on_push = {on_push}\n\
         on_pull_request = {on_pull_request}\n\
         branches = [{}]\n\
         \n\
         [[fuzz_targets]]\n\
         name = \"parser\"\n\
         image = \"ghcr.io/lorenzolfm/sample:main\"\n\
         binary = \"/targets/parser\"\n\
         default_duration_seconds = 300\n\
         cpu_millicores = 1000\n\
         memory_mib = 512\n",
        branch_items.join(", "),
    );
    project_config::parse(&input)
}

fn push_json(
    git_ref: &str,
    after: &str,
    deleted: bool,
    html_url: &str,
    clone_url: &str,
) -> Vec<u8> {
    format!(
        "{{\
         \"ref\":{git_ref:?},\
         \"after\":{after:?},\
         \"deleted\":{deleted},\
         \"pusher\":{{\"name\":\"octocat\"}},\
         \"repository\":{{\"html_url\":{html_url:?},\"clone_url\":{clone_url:?}}}\
         }}"
    )
    .into_bytes()
}

fn pull_request_json(
    action: &str,
    number: u64,
    draft: bool,
    base_ref: &str,
    head_sha: &str,
    html_url: &str,
) -> Vec<u8> {
    format!(
        "{{\
         \"action\":{action:?},\
         \"number\":{number},\
         \"pull_request\":{{\
           \"number\":{number},\
           \"draft\":{draft},\
           \"head\":{{\"sha\":{head_sha:?},\"ref\":\"feature\"}},\
           \"base\":{{\"ref\":{base_ref:?}}}\
         }},\
         \"repository\":{{\"html_url\":{html_url:?}}}\
         }}"
    )
    .into_bytes()
}

#[test]
fn verifies_official_github_hmac_sha256_test_vector() {
    let secret = b"It's a Secret to Everybody";
    let payload = b"Hello, World!";
    let expected = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";

    assert_eq!(sign_payload(secret, payload), expected);
    assert_eq!(
        project_config::verify_github_signature(secret, payload, expected),
        project_config::SignatureCheck::Valid,
    );
}

#[test]
fn rejects_empty_secret_malformed_headers_and_tampered_payloads() {
    let secret =
        b"webhook-secret-with-more-than-sixty-four-bytes-to-exercise-hmac-key-hashing-path";
    let payload = br#"{"zen":"Design for failure."}"#;
    let valid_header = sign_payload(secret, payload);

    assert_eq!(
        project_config::verify_github_signature(secret, payload, &valid_header),
        project_config::SignatureCheck::Valid,
    );
    assert_eq!(
        project_config::verify_github_signature(secret, b"", &sign_payload(secret, b"")),
        project_config::SignatureCheck::Valid,
    );

    assert_eq!(
        project_config::verify_github_signature(b"", payload, &valid_header),
        project_config::SignatureCheck::EmptySecret,
    );
    assert_eq!(
        project_config::verify_github_signature(b"", payload, ""),
        project_config::SignatureCheck::EmptySecret,
    );

    let mut tampered_payload = payload.to_vec();
    tampered_payload[0] ^= 0x01;
    assert_eq!(
        project_config::verify_github_signature(secret, &tampered_payload, &valid_header),
        project_config::SignatureCheck::InvalidSignature,
    );
    assert_eq!(
        project_config::verify_github_signature(b"wrong-secret", payload, &valid_header),
        project_config::SignatureCheck::InvalidSignature,
    );

    let mut flipped_header = valid_header.clone().into_bytes();
    let last_index = flipped_header.len() - 1;
    flipped_header[last_index] = if flipped_header[last_index] == b'0' { b'1' } else { b'0' };
    let flipped_header = String::from_utf8(flipped_header).unwrap();
    assert_eq!(
        project_config::verify_github_signature(secret, payload, &flipped_header),
        project_config::SignatureCheck::InvalidSignature,
    );

    let uppercase_header =
        format!("sha256={}", valid_header["sha256=".len()..].to_ascii_uppercase());
    let short_header = &valid_header[..valid_header.len() - 1];
    let long_header = format!("{valid_header}0");
    let non_hex_low = format!("sha256={}g", "a".repeat(63));
    let non_hex_high = format!("sha256=g{}", "a".repeat(63));
    let nibble_slash = format!("sha256={}/", "0".repeat(63));
    let nibble_colon = format!("sha256={}:", "9".repeat(63));
    let nibble_backtick = format!("sha256={}`", "a".repeat(63));
    let padded_header = format!(" {valid_header}");

    for malformed in [
        "",
        "sha1=757107ea0eb2509fc211221cce984b8a37570b6d",
        "SHA256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17",
        &valid_header["sha256=".len()..],
        &uppercase_header,
        short_header,
        &long_header,
        &non_hex_low,
        &non_hex_high,
        &nibble_slash,
        &nibble_colon,
        &nibble_backtick,
        &padded_header,
    ] {
        assert_eq!(
            project_config::verify_github_signature(secret, payload, malformed),
            project_config::SignatureCheck::MalformedHeader,
            "expected malformed header {malformed:?}",
        );
    }
}

#[test]
fn enforces_webhook_payload_size_cap_and_event_header_validation() {
    let exact_max = vec![b' '; project_config::WEBHOOK_PAYLOAD_BYTES_MAX];
    assert_eq!(
        project_config::parse_github_webhook("ping", &exact_max),
        Ok(project_config::ParsedWebhookEvent::Ignored(project_config::IgnoreReason::Ping)),
    );

    let over_max = vec![b' '; project_config::WEBHOOK_PAYLOAD_BYTES_MAX + 1];
    assert_eq!(
        project_config::parse_github_webhook("ping", &over_max),
        Err(project_config::WebhookParseError::PayloadTooLarge {
            bytes: project_config::WEBHOOK_PAYLOAD_BYTES_MAX + 1,
            max: project_config::WEBHOOK_PAYLOAD_BYTES_MAX,
        }),
    );

    let max_event = "a".repeat(project_config::WEBHOOK_EVENT_NAME_MAX_LEN);
    let over_event = "a".repeat(project_config::WEBHOOK_EVENT_NAME_MAX_LEN + 1);
    assert_eq!(
        project_config::parse_github_webhook(&max_event, b"{}"),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::UnsupportedEvent,
        )),
    );

    for bad_event in ["", " ", "push\n", "pull request", "push\0", "push\x7f", &over_event] {
        assert_eq!(
            project_config::parse_github_webhook(bad_event, b"{}"),
            Err(project_config::WebhookParseError::InvalidEventName),
            "expected invalid event name {bad_event:?}",
        );
    }

    for ignored_event in ["issues", "star", "release", "workflow_run"] {
        assert_eq!(
            project_config::parse_github_webhook(ignored_event, b"{}"),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::UnsupportedEvent,
            )),
        );
    }
}

#[test]
fn parses_branches_and_tags_and_ignores_deletions_and_unsupported_refs() {
    let payload = push_json(
        "refs/heads/release/v1",
        SAMPLE_SHA,
        false,
        "https://GITHUB.COM/lorenzolfm/elo",
        "https://github.com:443/lorenzolfm/elo.git",
    );
    let parsed = project_config::parse_github_webhook("push", &payload).unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::Push(push)) =
        parsed
    else {
        panic!("expected parsed push event, got {parsed:?}");
    };
    assert_eq!(push.repo_url(), "https://github.com/lorenzolfm/elo");
    assert_eq!(push.branch(), Some("release/v1"));
    assert_eq!(push.tag(), None);
    assert_eq!(push.commit_sha(), SAMPLE_SHA);

    let clone_only = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"clone_url\":\"https://GitHub.com/lorenzolfm/elo.git\"}}}}"
    );
    let parsed_clone = project_config::parse_github_webhook("push", clone_only.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(event) = parsed_clone else {
        panic!("expected push event from clone_url");
    };
    assert_eq!(event.repo_url(), "https://github.com/lorenzolfm/elo");
    assert_eq!(event.target_branch(), Some("main"));
    assert_eq!(event.commit_sha(), Some(SAMPLE_SHA));

    let tag_push = push_json(
        "refs/tags/v0.1.0",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    let parsed_tag = project_config::parse_github_webhook("push", &tag_push).unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::Push(tag_event)) =
        parsed_tag
    else {
        panic!("expected parsed tag push event, got {parsed_tag:?}");
    };
    assert_eq!(tag_event.ref_kind(), project_config::PushRefKind::Tag);
    assert!(tag_event.is_tag());
    assert_eq!(tag_event.tag(), Some("v0.1.0"));
    assert_eq!(tag_event.branch(), None);
    assert_eq!(tag_event.ref_name(), "refs/tags/v0.1.0");
    assert_eq!(tag_event.commit_sha(), SAMPLE_SHA);

    let notes_push = push_json(
        "refs/notes/commits",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &notes_push),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::UnsupportedRef,
        )),
    );

    let deleted_flag = push_json(
        "refs/heads/old-branch",
        SAMPLE_SHA,
        true,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &deleted_flag),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::BranchDeleted,
        )),
    );

    let zero_after = push_json(
        "refs/heads/old-branch",
        ZERO_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &zero_after),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::BranchDeleted,
        )),
    );
}

#[test]
fn rejects_malformed_push_payloads() {
    assert!(matches!(
        project_config::parse_github_webhook("push", b"{not-json"),
        Err(project_config::WebhookParseError::InvalidJson { .. }),
    ));

    let missing_repo = format!("{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?}}}");
    assert_eq!(
        project_config::parse_github_webhook("push", missing_repo.as_bytes()),
        Err(project_config::WebhookParseError::MissingRepositoryUrl),
    );

    let empty_repo =
        format!("{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\"repository\":{{}}}}");
    assert_eq!(
        project_config::parse_github_webhook("push", empty_repo.as_bytes()),
        Err(project_config::WebhookParseError::MissingRepositoryUrl),
    );

    let missing_after = br#"{
        "ref":"refs/heads/main",
        "repository":{"html_url":"https://github.com/lorenzolfm/elo"}
    }"#;
    assert_eq!(
        project_config::parse_github_webhook("push", missing_after),
        Err(project_config::WebhookParseError::MissingCommitSha),
    );

    let bad_html_only = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"html_url\":\"http://github.com/lorenzolfm/elo\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("push", bad_html_only.as_bytes()),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo".to_owned(),
        }),
    );

    let bad_clone_only = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"clone_url\":\"http://github.com/lorenzolfm/elo.git\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("push", bad_clone_only.as_bytes()),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo.git".to_owned(),
        }),
    );

    let bad_html_with_clone = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "http://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_html_with_clone),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo".to_owned(),
        }),
    );

    let bad_clone_with_html = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "http://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_clone_with_html),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo.git".to_owned(),
        }),
    );

    let short_sha = push_json(
        "refs/heads/main",
        "0123456789abcdef",
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &short_sha),
        Err(project_config::WebhookParseError::InvalidCommitSha {
            value: "0123456789abcdef".to_owned(),
        }),
    );

    let mismatched_urls = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/other/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &mismatched_urls),
        Err(project_config::WebhookParseError::MismatchedRepositoryUrls {
            html_url: "https://github.com/lorenzolfm/elo".to_owned(),
            clone_url: "https://github.com/other/elo".to_owned(),
        }),
    );

    let bad_branch = push_json(
        "refs/heads/bad..branch",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_branch),
        Err(project_config::WebhookParseError::InvalidBranch { value: "bad..branch".to_owned() }),
    );

    let uppercase_sha = SAMPLE_SHA.to_ascii_uppercase();
    let bad_sha = push_json(
        "refs/heads/main",
        &uppercase_sha,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_sha),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: uppercase_sha }),
    );
}

#[test]
fn parses_pull_request_events_and_filters_actions_and_drafts() {
    for (action_name, expected_action) in [
        ("opened", project_config::PullRequestAction::Opened),
        ("synchronize", project_config::PullRequestAction::Synchronize),
        ("reopened", project_config::PullRequestAction::Reopened),
        ("ready_for_review", project_config::PullRequestAction::ReadyForReview),
    ] {
        let payload = pull_request_json(
            action_name,
            42,
            false,
            "main",
            SAMPLE_SHA,
            "https://github.com/lorenzolfm/elo.git",
        );
        let parsed = project_config::parse_github_webhook("pull_request", &payload).unwrap();
        let project_config::ParsedWebhookEvent::Event(event) = parsed else {
            panic!("expected pull request event for {action_name}");
        };
        assert_eq!(event.repo_url(), "https://github.com/lorenzolfm/elo");
        assert_eq!(event.target_branch(), Some("main"));
        assert_eq!(event.commit_sha(), Some(SAMPLE_SHA));
        let project_config::WebhookEvent::PullRequest(pull_request) = event else {
            panic!("expected pull request variant for {action_name}");
        };
        assert_eq!(pull_request.repo_url(), "https://github.com/lorenzolfm/elo");
        assert_eq!(pull_request.base_branch(), "main");
        assert_eq!(pull_request.number(), nonzero(42));
        assert!(!pull_request.is_draft());
        assert_eq!(pull_request.commit_sha(), SAMPLE_SHA);
        assert_eq!(pull_request.action(), expected_action);
    }

    for (action_name, expected_action) in [
        ("opened", project_config::PullRequestAction::Opened),
        ("synchronize", project_config::PullRequestAction::Synchronize),
        ("reopened", project_config::PullRequestAction::Reopened),
        ("ready_for_review", project_config::PullRequestAction::ReadyForReview),
    ] {
        let draft_payload = pull_request_json(
            action_name,
            7,
            true,
            "main",
            SAMPLE_SHA,
            "https://github.com/lorenzolfm/elo",
        );
        let parsed = project_config::parse_github_webhook("pull_request", &draft_payload).unwrap();
        let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::PullRequest(
            draft_pr,
        )) = parsed
        else {
            panic!("expected draft pull request event for {action_name}");
        };
        assert_eq!(draft_pr.number(), nonzero(7));
        assert!(draft_pr.is_draft());
        assert_eq!(draft_pr.action(), expected_action);
    }

    for ignored_action in ["closed", "labeled", "edited", "assigned", "converted_to_draft"] {
        let payload = pull_request_json(
            ignored_action,
            9,
            false,
            "main",
            SAMPLE_SHA,
            "https://github.com/lorenzolfm/elo",
        );
        assert_eq!(
            project_config::parse_github_webhook("pull_request", &payload),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::PullRequestActionIgnored,
            )),
            "expected ignored action {ignored_action:?}",
        );
    }

    let nested_only_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"pull_request\":{{\
           \"number\":99,\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    let parsed =
        project_config::parse_github_webhook("pull_request", nested_only_number.as_bytes())
            .unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::PullRequest(pr)) =
        parsed
    else {
        panic!("expected pull request event with nested number");
    };
    assert_eq!(pr.number(), nonzero(99));

    let top_level_only_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"number\":88,\
         \"pull_request\":{{\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    let parsed_top =
        project_config::parse_github_webhook("pull_request", top_level_only_number.as_bytes())
            .unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::PullRequest(
        top_pr,
    )) = parsed_top
    else {
        panic!("expected pull request event with top-level number");
    };
    assert_eq!(top_pr.number(), nonzero(88));
}

#[test]
fn rejects_malformed_pull_request_payloads() {
    let mismatched_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"number\":10,\
         \"pull_request\":{{\
           \"number\":11,\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", mismatched_number.as_bytes()),
        Err(project_config::WebhookParseError::MismatchedPullRequestNumber {
            top_level: 10,
            nested: 11,
        }),
    );

    let zero_number = pull_request_json(
        "opened",
        0,
        false,
        "main",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/elo",
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", &zero_number),
        Err(project_config::WebhookParseError::InvalidPullRequestNumber { value: 0 }),
    );

    let zero_sha = pull_request_json(
        "opened",
        5,
        false,
        "main",
        ZERO_SHA,
        "https://github.com/lorenzolfm/elo",
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", &zero_sha),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: ZERO_SHA.to_owned() }),
    );

    let missing_pr = b"{\"action\":\"opened\",\"number\":1}";
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_pr),
        Err(project_config::WebhookParseError::MissingPullRequest),
    );

    assert!(matches!(
        project_config::parse_github_webhook("pull_request", b"{not-json"),
        Err(project_config::WebhookParseError::InvalidJson { .. }),
    ));

    let missing_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"pull_request\":{{\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_number.as_bytes()),
        Err(project_config::WebhookParseError::MissingPullRequestNumber),
    );

    let missing_head = br#"{
        "action":"opened",
        "number":1,
        "pull_request":{"base":{"ref":"main"}},
        "repository":{"html_url":"https://github.com/lorenzolfm/elo"}
    }"#;
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_head),
        Err(project_config::WebhookParseError::MissingPullRequestHead),
    );

    let missing_base = format!(
        "{{\
         \"action\":\"opened\",\
         \"number\":1,\
         \"pull_request\":{{\"head\":{{\"sha\":{SAMPLE_SHA:?}}}}},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_base.as_bytes()),
        Err(project_config::WebhookParseError::MissingPullRequestBase),
    );

    let bad_base_branch = pull_request_json(
        "opened",
        5,
        false,
        "bad..branch",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/elo",
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", &bad_base_branch),
        Err(project_config::WebhookParseError::InvalidBranch { value: "bad..branch".to_owned() }),
    );
}

#[test]
fn normalizes_repo_urls_consistently_and_rejects_invalid_ones() {
    let max_path = "a".repeat(project_config::REPO_URL_MAX_LEN - "https://example.com/".len());
    let max_url = format!("https://example.com/{max_path}");
    let over_url = format!("{max_url}a");
    for (input, expected) in [
        ("https://github.com/lorenzolfm/elo", "https://github.com/lorenzolfm/elo"),
        ("https://GITHUB.COM/lorenzolfm/elo.git", "https://github.com/lorenzolfm/elo"),
        ("HTTPS://GitHub.Com:443/lorenzolfm/elo.git", "https://github.com/lorenzolfm/elo"),
        ("https://Git.Example.Com:8443/Team/Repo.git", "https://git.example.com:8443/Team/Repo"),
        (max_url.as_str(), max_url.as_str()),
    ] {
        assert_eq!(
            project_config::normalize_repo_url(input),
            Some(expected.to_owned()),
            "expected normalized URL for {input:?}",
        );
    }

    for invalid in [
        "",
        "https:/",
        "https://",
        "http://github.com/lorenzolfm/elo",
        "git@github.com:lorenzolfm/elo.git",
        "https://github.com",
        "https://github.com/",
        "https://github.com:0/lorenzolfm/elo",
        "https://github.com:0443/lorenzolfm/elo",
        "https://github.com:65536/lorenzolfm/elo",
        "https://-bad.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo/",
        "https://github.com/lorenzolfm/.git",
        "https://github.com/lorenzolfm/elo.git.git",
        "https://github.com/lorenzolfm/..git",
        "https://github.com/lorenzolfm/...git",
        "https://github.com/lorenzolfm/elo?token=1",
        "https://github.com/lorenzolfm/elo#readme",
        "https://github.com/lorenzolfm/../elo",
        "https://user:pass@github.com/lorenzolfm/elo",
        over_url.as_str(),
    ] {
        assert_eq!(
            project_config::normalize_repo_url(invalid),
            None,
            "expected None for invalid repo URL {invalid:?}",
        );
    }
}

#[test]
fn evaluates_trigger_policy_with_empty_branches_fallback_and_allowlist() {
    let push_main_bytes = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://GITHUB.COM/lorenzolfm/sample.git",
        "https://github.com/lorenzolfm/sample.git",
    );
    let project_config::ParsedWebhookEvent::Event(push_main) =
        project_config::parse_github_webhook("push", &push_main_bytes).unwrap()
    else {
        panic!("expected push event");
    };

    let push_release_bytes = push_json(
        "refs/heads/release",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/sample",
        "https://github.com/lorenzolfm/sample.git",
    );
    let project_config::ParsedWebhookEvent::Event(push_release) =
        project_config::parse_github_webhook("push", &push_release_bytes).unwrap()
    else {
        panic!("expected push event");
    };

    let pr_main_bytes = pull_request_json(
        "synchronize",
        42,
        false,
        "main",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/sample",
    );
    let project_config::ParsedWebhookEvent::Event(pr_main) =
        project_config::parse_github_webhook("pull_request", &pr_main_bytes).unwrap()
    else {
        panic!("expected PR event");
    };

    let pr_release_bytes = pull_request_json(
        "opened",
        43,
        false,
        "release",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/sample",
    );
    let project_config::ParsedWebhookEvent::Event(pr_release) =
        project_config::parse_github_webhook("pull_request", &pr_release_bytes).unwrap()
    else {
        panic!("expected PR event");
    };

    let default_fallback_cfg =
        config_with_triggers("https://GitHub.com/lorenzolfm/sample.git", "main", true, true, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &push_main),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/heads/main".to_owned(),
            reason: project_config::TriggerReason::Push { branch: "main".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &push_release),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &pr_main),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/pull/42/head".to_owned(),
            reason: project_config::TriggerReason::PullRequest {
                number: nonzero(42),
                base_branch: "main".to_owned(),
                action: project_config::PullRequestAction::Synchronize,
            },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &pr_release),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );

    let allowlist_cfg = config_with_triggers(
        "https://github.com/lorenzolfm/sample",
        "main",
        true,
        true,
        &["release", "staging"],
    )
    .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &push_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &push_release),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/heads/release".to_owned(),
            reason: project_config::TriggerReason::Push { branch: "release".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &pr_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &pr_release),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/pull/43/head".to_owned(),
            reason: project_config::TriggerReason::PullRequest {
                number: nonzero(43),
                base_branch: "release".to_owned(),
                action: project_config::PullRequestAction::Opened,
            },
        },
    );

    let different_repo_cfg =
        config_with_triggers("https://github.com/lorenzolfm/other", "main", true, true, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&different_repo_cfg, &push_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::RepositoryMismatch),
    );

    let bare_host_cfg =
        config_with_triggers("https://github.com", "main", true, true, &[]).unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&bare_host_cfg, &push_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::RepositoryMismatch),
    );
}

#[test]
fn evaluates_draft_pull_request_triggers_with_default_skip_and_opt_in() {
    let draft_pr_bytes = pull_request_json(
        "opened",
        51,
        true,
        "main",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/sample",
    );
    let project_config::ParsedWebhookEvent::Event(draft_pr) =
        project_config::parse_github_webhook("pull_request", &draft_pr_bytes).unwrap()
    else {
        panic!("expected draft PR event");
    };

    let default_pr_cfg =
        config_with_triggers("https://github.com/lorenzolfm/sample", "main", false, true, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&default_pr_cfg, &draft_pr),
        project_config::TriggerDecision::Skip(project_config::SkipReason::PullRequestDraft),
    );

    let disabled_pr_cfg = project_config::parse(
        "[project]\n\
         slug = \"sample\"\n\
         repo_url = \"https://github.com/lorenzolfm/sample\"\n\
         default_branch = \"main\"\n\
         \n\
         [triggers]\n\
         on_pull_request = false\n\
         on_draft_pull_request = true\n\
         \n\
         [[fuzz_targets]]\n\
         name = \"parser\"\n\
         image = \"ghcr.io/lorenzolfm/sample:main\"\n\
         binary = \"/targets/parser\"\n\
         default_duration_seconds = 300\n\
         cpu_millicores = 1000\n\
         memory_mib = 512\n",
    )
    .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&disabled_pr_cfg, &draft_pr),
        project_config::TriggerDecision::Skip(
            project_config::SkipReason::PullRequestTriggersDisabled,
        ),
    );

    let draft_opt_in_cfg = project_config::parse(
        "[project]\n\
         slug = \"sample\"\n\
         repo_url = \"https://github.com/lorenzolfm/sample\"\n\
         default_branch = \"main\"\n\
         \n\
         [triggers]\n\
         on_pull_request = true\n\
         on_draft_pull_request = true\n\
         \n\
         [[fuzz_targets]]\n\
         name = \"parser\"\n\
         image = \"ghcr.io/lorenzolfm/sample:main\"\n\
         binary = \"/targets/parser\"\n\
         default_duration_seconds = 300\n\
         cpu_millicores = 1000\n\
         memory_mib = 512\n",
    )
    .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&draft_opt_in_cfg, &draft_pr),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/pull/51/head".to_owned(),
            reason: project_config::TriggerReason::PullRequest {
                number: nonzero(51),
                base_branch: "main".to_owned(),
                action: project_config::PullRequestAction::Opened,
            },
        },
    );
}

#[test]
fn verifies_end_to_end_webhook_flow_against_elo_example_config() {
    let elo_config = project_config::parse(ELO_CONFIG).unwrap();
    let secret = b"homelab-elo-webhook-secret";

    let elo_push_bytes = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    let push_sig = sign_payload(secret, &elo_push_bytes);
    assert_eq!(
        project_config::verify_github_signature(secret, &elo_push_bytes, &push_sig),
        project_config::SignatureCheck::Valid,
    );
    let project_config::ParsedWebhookEvent::Event(elo_push) =
        project_config::parse_github_webhook("push", &elo_push_bytes).unwrap()
    else {
        panic!("expected elo push event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_config, &elo_push),
        project_config::TriggerDecision::Skip(project_config::SkipReason::PushTriggersDisabled),
    );

    let elo_pr_bytes = pull_request_json(
        "opened",
        17,
        false,
        "main",
        SAMPLE_SHA,
        "https://GITHUB.COM/lorenzolfm/elo.git",
    );
    let project_config::ParsedWebhookEvent::Event(elo_pr) =
        project_config::parse_github_webhook("pull_request", &elo_pr_bytes).unwrap()
    else {
        panic!("expected elo PR event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_config, &elo_pr),
        project_config::TriggerDecision::Skip(
            project_config::SkipReason::PullRequestTriggersDisabled,
        ),
    );

    let foreign_push_bytes = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/other/elo",
        "https://github.com/other/elo.git",
    );
    let project_config::ParsedWebhookEvent::Event(foreign_push) =
        project_config::parse_github_webhook("push", &foreign_push_bytes).unwrap()
    else {
        panic!("expected foreign push event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_config, &foreign_push),
        project_config::TriggerDecision::Skip(project_config::SkipReason::RepositoryMismatch),
    );

    let elo_opted_in = project_config::parse(
        &ELO_CONFIG
            .replace("on_push = false", "on_push = true")
            .replace("on_pull_request = false", "on_pull_request = true"),
    )
    .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&elo_opted_in, &elo_push),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/heads/main".to_owned(),
            reason: project_config::TriggerReason::Push { branch: "main".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&elo_opted_in, &elo_pr),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/pull/17/head".to_owned(),
            reason: project_config::TriggerReason::PullRequest {
                number: nonzero(17),
                base_branch: "main".to_owned(),
                action: project_config::PullRequestAction::Opened,
            },
        },
    );

    let elo_feature_push_bytes = push_json(
        "refs/heads/feature",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    let project_config::ParsedWebhookEvent::Event(elo_feature_push) =
        project_config::parse_github_webhook("push", &elo_feature_push_bytes).unwrap()
    else {
        panic!("expected elo feature push event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_opted_in, &elo_feature_push),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
}

#[test]
fn formats_webhook_enums_and_errors_for_display() {
    assert_eq!(project_config::SignatureCheck::Valid.to_string(), "valid signature");
    assert_eq!(
        project_config::SignatureCheck::EmptySecret.to_string(),
        "webhook secret must not be empty",
    );
    assert!(project_config::SignatureCheck::MalformedHeader.to_string().contains("sha256="));
    assert!(project_config::SignatureCheck::InvalidSignature.to_string().contains("HMAC-SHA256"));

    assert_eq!(project_config::PullRequestAction::Opened.to_string(), "opened");
    assert_eq!(project_config::PullRequestAction::Synchronize.to_string(), "synchronize");
    assert_eq!(project_config::PullRequestAction::Reopened.to_string(), "reopened");
    assert_eq!(project_config::PullRequestAction::ReadyForReview.to_string(), "ready_for_review",);

    for reason in [
        project_config::IgnoreReason::Ping,
        project_config::IgnoreReason::UnsupportedEvent,
        project_config::IgnoreReason::UnsupportedRef,
        project_config::IgnoreReason::BranchDeleted,
        project_config::IgnoreReason::TagDeleted,
        project_config::IgnoreReason::PullRequestActionIgnored,
    ] {
        assert_ne!(reason.to_string(), "");
    }

    for skip in [
        project_config::SkipReason::RepositoryMismatch,
        project_config::SkipReason::PushTriggersDisabled,
        project_config::SkipReason::TagTriggersDisabled,
        project_config::SkipReason::PullRequestTriggersDisabled,
        project_config::SkipReason::PullRequestDraft,
        project_config::SkipReason::SkipCiDirective,
        project_config::SkipReason::BranchNotAllowed,
        project_config::SkipReason::TagNotAllowed,
    ] {
        assert_ne!(skip.to_string(), "");
    }

    assert_eq!(
        project_config::TriggerReason::Push { branch: "main".to_owned() }.to_string(),
        "push to main",
    );
    assert_eq!(
        project_config::TriggerReason::Tag { tag: "v1.0.0".to_owned() }.to_string(),
        "tag v1.0.0",
    );
    assert_eq!(
        project_config::TriggerReason::PullRequest {
            number: nonzero(7),
            base_branch: "main".to_owned(),
            action: project_config::PullRequestAction::Reopened,
        }
        .to_string(),
        "pull request #7 (reopened) targeting main",
    );

    for error in [
        project_config::WebhookParseError::PayloadTooLarge { bytes: 2, max: 1 },
        project_config::WebhookParseError::InvalidEventName,
        project_config::WebhookParseError::InvalidJson { message: "eof".to_owned() },
        project_config::WebhookParseError::MissingRepositoryUrl,
        project_config::WebhookParseError::InvalidRepositoryUrl { value: "http://x".to_owned() },
        project_config::WebhookParseError::MismatchedRepositoryUrls {
            html_url: "https://a/b".to_owned(),
            clone_url: "https://a/c".to_owned(),
        },
        project_config::WebhookParseError::InvalidBranch { value: "bad..".to_owned() },
        project_config::WebhookParseError::MissingCommitSha,
        project_config::WebhookParseError::InvalidCommitSha { value: "abc".to_owned() },
        project_config::WebhookParseError::MissingPullRequest,
        project_config::WebhookParseError::MissingPullRequestHead,
        project_config::WebhookParseError::MissingPullRequestBase,
        project_config::WebhookParseError::MissingPullRequestNumber,
        project_config::WebhookParseError::InvalidRepositoryId,
        project_config::WebhookParseError::InvalidHeadRepoId,
        project_config::WebhookParseError::InvalidSenderLogin { value: "bad--user".to_owned() },
        project_config::WebhookParseError::InvalidPullRequestNumber { value: 0 },
        project_config::WebhookParseError::MismatchedPullRequestNumber { top_level: 1, nested: 2 },
    ] {
        assert_ne!(error.to_string(), "");
    }
}

#[test]
fn parses_sender_login_and_repo_ids_and_enforces_fail_closed_trust() {
    let trusted_push = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"sender\":{{\"login\":\"lorenzolfm\"}},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let project_config::ParsedWebhookEvent::Event(push_event) =
        project_config::parse_github_webhook("push", trusted_push.as_bytes()).unwrap()
    else {
        panic!("expected push event");
    };
    assert_eq!(push_event.sender_login(), Some("lorenzolfm"));
    assert_eq!(push_event.repository_id(), Some(nonzero(42)));
    assert_eq!(
        project_config::evaluate_webhook_trust(&push_event, &["LorenzoLFM"], false),
        project_config::TrustCheck::Trusted,
    );
    assert_eq!(
        project_config::evaluate_webhook_trust(&push_event, &["other"], false),
        project_config::TrustCheck::UntrustedSender { sender: "lorenzolfm".to_owned() },
    );

    let same_repo_pr = format!(
        "{{\"action\":\"opened\",\"number\":7,\
         \"sender\":{{\"login\":\"lorenzolfm\"}},\
         \"pull_request\":{{\"number\":7,\"draft\":false,\
           \"user\":{{\"login\":\"lorenzolfm\"}},\
           \"head\":{{\"sha\":{SAMPLE_SHA:?},\
             \"repo\":{{\"id\":42,\"owner\":{{\"login\":\"lorenzolfm\"}}}}}},\
           \"base\":{{\"ref\":\"main\"}}}},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let project_config::ParsedWebhookEvent::Event(pr_event) =
        project_config::parse_github_webhook("pull_request", same_repo_pr.as_bytes()).unwrap()
    else {
        panic!("expected pull_request event");
    };
    let project_config::WebhookEvent::PullRequest(ref pr) = pr_event else {
        panic!("expected PullRequest variant");
    };
    assert_eq!(pr.head_repo_id(), Some(nonzero(42)));
    assert!(pr.is_same_repository());
    assert_eq!(
        project_config::evaluate_webhook_trust(&pr_event, &["lorenzolfm"], false),
        project_config::TrustCheck::Trusted,
    );

    let fork_pr = format!(
        "{{\"action\":\"opened\",\"number\":8,\
         \"sender\":{{\"login\":\"lorenzolfm\"}},\
         \"pull_request\":{{\"number\":8,\"draft\":false,\
           \"user\":{{\"login\":\"lorenzolfm\"}},\
           \"head\":{{\"sha\":{SAMPLE_SHA:?},\
             \"repo\":{{\"id\":99,\"owner\":{{\"login\":\"lorenzolfm\"}}}}}},\
           \"base\":{{\"ref\":\"main\"}}}},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let project_config::ParsedWebhookEvent::Event(fork_event) =
        project_config::parse_github_webhook("pull_request", fork_pr.as_bytes()).unwrap()
    else {
        panic!("expected fork pull_request event");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&fork_event, &["lorenzolfm"], false),
        project_config::TrustCheck::ForkPullRequest {
            base_repo_id: nonzero(42),
            head_repo_id: nonzero(99),
        },
    );
    assert_eq!(
        project_config::evaluate_webhook_trust(&fork_event, &["lorenzolfm"], true),
        project_config::TrustCheck::Trusted,
    );

    let spoofed_reopen_fork_pr = format!(
        "{{\"action\":\"reopened\",\"number\":10,\
         \"sender\":{{\"login\":\"lorenzolfm\"}},\
         \"pull_request\":{{\"number\":10,\"draft\":false,\
           \"user\":{{\"login\":\"mallory\"}},\
           \"head\":{{\"sha\":{SAMPLE_SHA:?},\
             \"repo\":{{\"id\":99,\"owner\":{{\"login\":\"mallory\"}}}}}},\
           \"base\":{{\"ref\":\"main\"}}}},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let project_config::ParsedWebhookEvent::Event(spoofed_event) =
        project_config::parse_github_webhook("pull_request", spoofed_reopen_fork_pr.as_bytes())
            .unwrap()
    else {
        panic!("expected reopened fork pull_request event");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&spoofed_event, &["lorenzolfm"], true),
        project_config::TrustCheck::UntrustedAuthor { author: "mallory".to_owned() },
    );

    let deleted_fork_pr = format!(
        "{{\"action\":\"opened\",\"number\":9,\
         \"sender\":{{\"login\":\"lorenzolfm\"}},\
         \"pull_request\":{{\"number\":9,\"draft\":false,\
           \"user\":{{\"login\":\"lorenzolfm\"}},\
           \"head\":{{\"sha\":{SAMPLE_SHA:?},\"repo\":null}},\
           \"base\":{{\"ref\":\"main\"}}}},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let project_config::ParsedWebhookEvent::Event(deleted_fork_event) =
        project_config::parse_github_webhook("pull_request", deleted_fork_pr.as_bytes()).unwrap()
    else {
        panic!("expected deleted-fork pull_request event");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&deleted_fork_event, &["lorenzolfm"], false),
        project_config::TrustCheck::MissingHeadRepositoryId,
    );

    let missing_sender = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let project_config::ParsedWebhookEvent::Event(no_sender_event) =
        project_config::parse_github_webhook("push", missing_sender.as_bytes()).unwrap()
    else {
        panic!("expected push event without sender");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&no_sender_event, &["lorenzolfm"], false),
        project_config::TrustCheck::MissingSender,
    );

    let bad_sender = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"sender\":{{\"login\":\"bad--login\"}},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("push", bad_sender.as_bytes()),
        Err(project_config::WebhookParseError::InvalidSenderLogin {
            value: "bad--login".to_owned(),
        }),
    );

    let zero_repo = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"id\":0,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("push", zero_repo.as_bytes()),
        Err(project_config::WebhookParseError::InvalidRepositoryId),
    );

    let zero_head_repo = format!(
        "{{\"action\":\"opened\",\"number\":10,\
         \"pull_request\":{{\"number\":10,\"draft\":false,\
           \"head\":{{\"sha\":{SAMPLE_SHA:?},\"repo\":{{\"id\":0}}}},\
           \"base\":{{\"ref\":\"main\"}}}},\
         \"repository\":{{\"id\":42,\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", zero_head_repo.as_bytes()),
        Err(project_config::WebhookParseError::InvalidHeadRepoId),
    );
}

#[test]
fn validates_delivery_ids_and_deduplicates_with_bounded_fifo_eviction() {
    assert_eq!(project_config::DeliveryId::parse(""), Err(project_config::DeliveryIdError::Empty),);
    assert_eq!(
        project_config::DeliveryId::parse("has space"),
        Err(project_config::DeliveryIdError::InvalidCharacters),
    );
    let too_long = "a".repeat(project_config::WEBHOOK_DELIVERY_ID_MAX_LEN + 1);
    assert_eq!(
        project_config::DeliveryId::parse(&too_long),
        Err(project_config::DeliveryIdError::TooLong {
            bytes: project_config::WEBHOOK_DELIVERY_ID_MAX_LEN + 1,
            max: project_config::WEBHOOK_DELIVERY_ID_MAX_LEN,
        }),
    );

    let too_large =
        std::num::NonZeroUsize::new(project_config::DELIVERY_DEDUP_CAPACITY_MAX + 1).unwrap();
    assert_eq!(
        project_config::DeliveryDeduplicator::new(too_large).unwrap_err(),
        project_config::DeliveryDedupError::CapacityExceeded {
            requested: project_config::DELIVERY_DEDUP_CAPACITY_MAX + 1,
            max: project_config::DELIVERY_DEDUP_CAPACITY_MAX,
        },
    );

    let mut dedup =
        project_config::DeliveryDeduplicator::new(std::num::NonZeroUsize::new(2).unwrap()).unwrap();
    assert!(dedup.is_empty());
    let first = project_config::DeliveryId::parse("deliv-1").unwrap();
    let second = project_config::DeliveryId::parse("deliv-2").unwrap();
    let third = project_config::DeliveryId::parse("deliv-3").unwrap();

    assert_eq!(dedup.check_and_record(first.clone()), project_config::DeliveryStatus::Fresh);
    assert_eq!(dedup.check_and_record(first.clone()), project_config::DeliveryStatus::Duplicate);
    assert_eq!(dedup.check_and_record(second.clone()), project_config::DeliveryStatus::Fresh);
    assert_eq!(dedup.len(), 2);
    assert_eq!(dedup.check_and_record(third), project_config::DeliveryStatus::Fresh);
    assert_eq!(dedup.len(), 2);
    assert_eq!(dedup.check_and_record(second), project_config::DeliveryStatus::Duplicate);
    assert_eq!(dedup.check_and_record(first), project_config::DeliveryStatus::Fresh);
}

#[test]
fn parses_pull_request_head_branch_and_drops_invalid_names() {
    for (raw_head, expected) in [
        (serde_json::json!({ "ref": "feat/x", "sha": SAMPLE_SHA }), Some("feat/x")),
        (serde_json::json!({ "ref": "feat x", "sha": SAMPLE_SHA }), None),
        (serde_json::json!({ "sha": SAMPLE_SHA }), None),
    ] {
        let payload = serde_json::json!({
            "action": "synchronize",
            "number": 7,
            "pull_request": { "number": 7, "head": raw_head, "base": { "ref": "main" } },
            "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
        })
        .to_string();
        let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::PullRequest(
            pull_request,
        )) = project_config::parse_github_webhook("pull_request", payload.as_bytes()).unwrap()
        else {
            panic!("expected a pull_request event");
        };
        assert_eq!(pull_request.head_branch(), expected);
    }
}

#[test]
fn parses_push_before_sha_and_treats_zero_before_as_none() {
    let before_sha = "1111111111111111111111111111111111111111";
    let with_before = format!(
        "{{\"ref\":\"refs/heads/main\",\"before\":{before_sha:?},\"after\":{SAMPLE_SHA:?},\
         \"deleted\":false,\"repository\":{{\
         \"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let parsed = project_config::parse_github_webhook("push", with_before.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::Push(push)) =
        parsed
    else {
        panic!("expected push event");
    };
    assert_eq!(push.before_sha(), Some(before_sha));

    let new_branch = format!(
        "{{\"ref\":\"refs/heads/feat\",\"before\":{ZERO_SHA:?},\"after\":{SAMPLE_SHA:?},\
         \"deleted\":false,\"repository\":{{\
         \"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let parsed_new = project_config::parse_github_webhook("push", new_branch.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::Push(push_new)) =
        parsed_new
    else {
        panic!("expected push event");
    };
    assert_eq!(push_new.before_sha(), None);

    let bad_before = format!(
        "{{\"ref\":\"refs/heads/main\",\"before\":\"not-a-sha\",\"after\":{SAMPLE_SHA:?},\
         \"deleted\":false,\"repository\":{{\
         \"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("push", bad_before.as_bytes()),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: "not-a-sha".to_owned() }),
    );
}

#[test]
fn parses_tag_creation_ignores_tag_deletions_and_enforces_tag_sender_trust() {
    let tag_create = format!(
        "{{\"ref\":\"refs/tags/v1.2.3\",\"before\":{ZERO_SHA:?},\"after\":{SAMPLE_SHA:?},\
         \"deleted\":false,\"sender\":{{\"login\":\"outsider\"}},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
    );
    let parsed = project_config::parse_github_webhook("push", tag_create.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(event) = parsed else {
        panic!("expected tag push event");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&event, &["lorenzolfm"], false),
        project_config::TrustCheck::UntrustedSender { sender: "outsider".to_owned() },
    );
    assert_eq!(
        project_config::evaluate_webhook_trust(&event, &["outsider"], false),
        project_config::TrustCheck::Trusted,
    );

    assert_eq!(event.target_branch(), None);
    let invalid = tag_create.replace("v1.2.3", "v*");
    assert_eq!(
        project_config::parse_github_webhook("push", invalid.as_bytes()),
        Err(project_config::WebhookParseError::InvalidTag { value: "v*".to_owned() }),
    );

    let deleted_tag_flag = push_json(
        "refs/tags/v1.2.3",
        SAMPLE_SHA,
        true,
        "https://github.com/lorenzolfm/garimpo",
        "https://github.com/lorenzolfm/garimpo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &deleted_tag_flag),
        Ok(project_config::ParsedWebhookEvent::Ignored(project_config::IgnoreReason::TagDeleted)),
    );

    let deleted_tag_zero = push_json(
        "refs/tags/v1.2.3",
        ZERO_SHA,
        false,
        "https://github.com/lorenzolfm/garimpo",
        "https://github.com/lorenzolfm/garimpo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &deleted_tag_zero),
        Ok(project_config::ParsedWebhookEvent::Ignored(project_config::IgnoreReason::TagDeleted)),
    );
}

#[test]
fn globs_match_whole_refs_with_ordered_nonoverlapping_literals() {
    assert!(project_config::glob_matches("release/*", "release/a/b"));
    assert!(project_config::glob_matches("v**.*", "v1.2"));
    assert!(project_config::glob_matches("*ab*ab*", "abab"));
    assert!(project_config::glob_matches("v*", "v"));
    assert!(!project_config::glob_matches("ab*bc", "abc"));
    assert!(!project_config::glob_matches("v*rc*1", "v1rc"));
    assert!(!project_config::glob_matches("release/*", "test/release/1"));
    assert!(!project_config::glob_matches("release", "release/1"));
}

#[test]
fn evaluates_branch_glob_and_tag_trigger_policies() {
    let manifest = "\
[project]
slug = \"sample\"
repo_url = \"https://github.com/lorenzolfm/sample\"
default_branch = \"main\"

[triggers]
on_push = true
on_tag = true
branches = [\"main\", \"release/*\"]
tags = [\"v*\"]

[[fuzz_targets]]
name = \"parser\"
image = \"ghcr.io/lorenzolfm/sample:main\"
binary = \"/targets/parser\"
default_duration_seconds = 300
cpu_millicores = 1000
memory_mib = 512
";
    let config = project_config::parse(manifest).unwrap();

    let parse_push = |git_ref: &str| {
        let bytes = push_json(
            git_ref,
            SAMPLE_SHA,
            false,
            "https://github.com/lorenzolfm/sample",
            "https://github.com/lorenzolfm/sample.git",
        );
        let project_config::ParsedWebhookEvent::Event(event) =
            project_config::parse_github_webhook("push", &bytes).unwrap()
        else {
            panic!("expected push event for {git_ref}");
        };
        event
    };

    assert_eq!(
        project_config::evaluate_trigger(&config, &parse_push("refs/heads/release/2.0")),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/heads/release/2.0".to_owned(),
            reason: project_config::TriggerReason::Push { branch: "release/2.0".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&config, &parse_push("refs/heads/feat/unmatched")),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
    assert_eq!(
        project_config::evaluate_trigger(&config, &parse_push("refs/tags/v2.0.0")),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/tags/v2.0.0".to_owned(),
            reason: project_config::TriggerReason::Tag { tag: "v2.0.0".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&config, &parse_push("refs/tags/nightly-1")),
        project_config::TriggerDecision::Skip(project_config::SkipReason::TagNotAllowed),
    );

    let implicit = manifest.replace("on_tag = true", "").replace("on_push = true", "");
    let policy = project_config::parse(&implicit).unwrap();
    for (git_ref, allowed) in [
        ("refs/tags/v1", true),
        ("refs/tags/nightly", false),
        ("refs/heads/release/1", true),
        ("refs/heads/feature", false),
    ] {
        let project_config::WebhookEvent::Push(push) = parse_push(git_ref) else {
            panic!("expected a push");
        };
        assert_eq!(push.matches_ci_triggers(policy.triggers()), allowed);
    }

    let tags_disabled =
        config_with_triggers("https://github.com/lorenzolfm/sample", "main", true, false, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&tags_disabled, &parse_push("refs/tags/v2.0.0")),
        project_config::TriggerDecision::Skip(project_config::SkipReason::TagTriggersDisabled),
    );
}

#[test]
fn parses_check_run_and_check_suite_rerequested_events_and_ignores_other_actions() {
    let check_run_payload = serde_json::json!({
        "action": "rerequested",
        "check_run": {
            "id": 987654,
            "head_sha": SAMPLE_SHA,
        },
        "repository": {
            "id": 42,
            "html_url": "https://GITHUB.COM/lorenzolfm/garimpo",
            "clone_url": "https://github.com:443/lorenzolfm/garimpo.git",
        },
        "sender": {
            "login": "lorenzolfm",
        },
    })
    .to_string();

    let parsed =
        project_config::parse_github_webhook("check_run", check_run_payload.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(event) = parsed else {
        panic!("expected check_run rerequested event, got {parsed:?}");
    };
    assert_eq!(event.repo_url(), "https://github.com/lorenzolfm/garimpo");
    assert_eq!(event.repository_id(), Some(nonzero(42)));
    assert_eq!(event.commit_sha(), Some(SAMPLE_SHA));
    assert_eq!(event.sender_login(), Some("lorenzolfm"));
    assert_eq!(event.target_branch(), None);
    let project_config::WebhookEvent::CheckRerun(ref rerun) = event else {
        panic!("expected CheckRerun variant");
    };
    assert_eq!(
        rerun.target(),
        project_config::CheckRerunTarget::CheckRun { check_run_id: nonzero(987654) }
    );

    let check_suite_payload = serde_json::json!({
        "action": "rerequested",
        "check_suite": {
            "id": 112233,
            "head_sha": SAMPLE_SHA,
        },
        "repository": {
            "id": 42,
            "html_url": "https://github.com/lorenzolfm/garimpo",
        },
        "sender": {
            "login": "lorenzolfm",
        },
    })
    .to_string();

    let parsed_suite =
        project_config::parse_github_webhook("check_suite", check_suite_payload.as_bytes())
            .unwrap();
    let project_config::ParsedWebhookEvent::Event(suite_event) = parsed_suite else {
        panic!("expected check_suite rerequested event, got {parsed_suite:?}");
    };
    assert_eq!(suite_event.repo_url(), "https://github.com/lorenzolfm/garimpo");
    assert_eq!(suite_event.repository_id(), Some(nonzero(42)));
    assert_eq!(suite_event.commit_sha(), Some(SAMPLE_SHA));
    assert_eq!(suite_event.sender_login(), Some("lorenzolfm"));
    assert_eq!(suite_event.target_branch(), None);
    let project_config::WebhookEvent::CheckRerun(ref suite_rerun) = suite_event else {
        panic!("expected CheckRerun variant");
    };
    assert_eq!(suite_rerun.target(), project_config::CheckRerunTarget::CheckSuite);

    for action in ["created", "completed", "requested_action"] {
        let ignored = serde_json::json!({
            "action": action,
            "check_run": { "id": 1, "head_sha": SAMPLE_SHA },
            "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
        })
        .to_string();
        assert_eq!(
            project_config::parse_github_webhook("check_run", ignored.as_bytes()),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::CheckActionIgnored,
            )),
            "expected check_run action {action:?} to be ignored",
        );
    }

    for action in ["completed", "requested"] {
        let ignored = serde_json::json!({
            "action": action,
            "check_suite": { "head_sha": SAMPLE_SHA },
            "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
        })
        .to_string();
        assert_eq!(
            project_config::parse_github_webhook("check_suite", ignored.as_bytes()),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::CheckActionIgnored,
            )),
            "expected check_suite action {action:?} to be ignored",
        );
    }

    let cfg =
        config_with_triggers("https://github.com/lorenzolfm/garimpo", "main", true, true, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&cfg, &event),
        project_config::TriggerDecision::Skip(project_config::SkipReason::CheckRerun),
    );
    let other_cfg =
        config_with_triggers("https://github.com/lorenzolfm/other", "main", true, true, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&other_cfg, &suite_event),
        project_config::TriggerDecision::Skip(project_config::SkipReason::RepositoryMismatch),
    );
}

#[test]
fn rejects_malformed_check_rerun_payloads_and_enforces_sender_trust() {
    let missing_check_run = serde_json::json!({
        "action": "rerequested",
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_run", missing_check_run.as_bytes()),
        Err(project_config::WebhookParseError::MissingCheckRun),
    );

    let missing_check_run_id = serde_json::json!({
        "action": "rerequested",
        "check_run": { "head_sha": SAMPLE_SHA },
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_run", missing_check_run_id.as_bytes()),
        Err(project_config::WebhookParseError::MissingCheckRunId),
    );

    let zero_check_run_id = serde_json::json!({
        "action": "rerequested",
        "check_run": { "id": 0, "head_sha": SAMPLE_SHA },
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_run", zero_check_run_id.as_bytes()),
        Err(project_config::WebhookParseError::InvalidCheckRunId { value: 0 }),
    );

    let missing_check_run_sha = serde_json::json!({
        "action": "rerequested",
        "check_run": { "id": 7 },
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_run", missing_check_run_sha.as_bytes()),
        Err(project_config::WebhookParseError::MissingCheckHeadSha),
    );

    let bad_check_run_sha = serde_json::json!({
        "action": "rerequested",
        "check_run": { "id": 7, "head_sha": ZERO_SHA },
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_run", bad_check_run_sha.as_bytes()),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: ZERO_SHA.to_owned() }),
    );

    let missing_check_suite = serde_json::json!({
        "action": "rerequested",
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_suite", missing_check_suite.as_bytes()),
        Err(project_config::WebhookParseError::MissingCheckSuite),
    );

    let missing_check_suite_sha = serde_json::json!({
        "action": "rerequested",
        "check_suite": {},
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_suite", missing_check_suite_sha.as_bytes()),
        Err(project_config::WebhookParseError::MissingCheckHeadSha),
    );

    let bad_check_suite_sha = serde_json::json!({
        "action": "rerequested",
        "check_suite": { "head_sha": "not-a-sha" },
        "repository": { "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("check_suite", bad_check_suite_sha.as_bytes()),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: "not-a-sha".to_owned() }),
    );

    let untrusted_payload = serde_json::json!({
        "action": "rerequested",
        "check_run": { "id": 12, "head_sha": SAMPLE_SHA },
        "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
        "sender": { "login": "stranger" },
    })
    .to_string();
    let project_config::ParsedWebhookEvent::Event(untrusted_event) =
        project_config::parse_github_webhook("check_run", untrusted_payload.as_bytes()).unwrap()
    else {
        panic!("expected check_run event");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&untrusted_event, &["lorenzolfm"], false),
        project_config::TrustCheck::UntrustedSender { sender: "stranger".to_owned() },
    );

    let trusted_payload = serde_json::json!({
        "action": "rerequested",
        "check_suite": { "head_sha": SAMPLE_SHA },
        "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
        "sender": { "login": "LORENZOLFM" },
    })
    .to_string();
    let project_config::ParsedWebhookEvent::Event(trusted_event) =
        project_config::parse_github_webhook("check_suite", trusted_payload.as_bytes()).unwrap()
    else {
        panic!("expected check_suite event");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&trusted_event, &["lorenzolfm"], false),
        project_config::TrustCheck::Trusted,
    );

    let missing_sender_payload = serde_json::json!({
        "action": "rerequested",
        "check_suite": { "head_sha": SAMPLE_SHA },
        "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string();
    let project_config::ParsedWebhookEvent::Event(missing_sender_event) =
        project_config::parse_github_webhook("check_suite", missing_sender_payload.as_bytes())
            .unwrap()
    else {
        panic!("expected check_suite event");
    };
    assert_eq!(
        project_config::evaluate_webhook_trust(&missing_sender_event, &["lorenzolfm"], false),
        project_config::TrustCheck::MissingSender,
    );
}

#[test]
fn only_events_the_parser_acts_on_may_start_ci() {
    let events =
        ["push", "pull_request", "check_run", "check_suite", "issue_comment", "ping", "issues"];
    let actions = [
        "opened",
        "synchronize",
        "reopened",
        "ready_for_review",
        "closed",
        "labeled",
        "rerequested",
        "completed",
        "created",
        "edited",
        "deleted",
    ];
    for event in events {
        for action in actions {
            let payload = serde_json::json!({ "action": action }).to_string();
            let parsed = project_config::parse_github_webhook(event, payload.as_bytes());
            let ignored = matches!(parsed, Ok(project_config::ParsedWebhookEvent::Ignored(_)));
            assert_eq!(
                project_config::github_event_may_start_ci(event, Some(action)),
                !ignored,
                "{event} {action}: {parsed:?}"
            );
        }
    }
    assert!(project_config::github_event_may_start_ci("push", None));
    for event in ["pull_request", "check_run", "check_suite", "issue_comment"] {
        assert!(!project_config::github_event_may_start_ci(event, None), "{event}");
    }
}

#[test]
fn parse_issue_comment_handles_open_pr_and_ignores_non_pr_closed_and_edited() {
    let open_pr = serde_json::json!({
        "action": "created",
        "issue": {
            "number": 77,
            "state": "open",
            "pull_request": { "url": "https://api.github.com/repos/lorenzolfm/garimpo/pulls/77" }
        },
        "comment": {
            "id": 9001,
            "body": "\r\n  /garimpo retest  \r\nflaky test retry"
        },
        "repository": {
            "id": 42,
            "html_url": "https://github.com/lorenzolfm/garimpo"
        },
        "sender": {
            "login": "lorenzolfm",
            "type": "User"
        }
    })
    .to_string();
    let parsed = project_config::parse_github_webhook("issue_comment", open_pr.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(event) = parsed else {
        panic!("expected issue_comment event");
    };
    assert_eq!(event.repo_url(), "https://github.com/lorenzolfm/garimpo");
    assert_eq!(event.repository_id(), Some(nonzero(42)));
    assert_eq!(event.commit_sha(), None);
    assert_eq!(event.target_branch(), None);
    assert_eq!(event.sender_login(), Some("lorenzolfm"));
    let project_config::WebhookEvent::IssueComment(ref comment) = event else {
        panic!("expected IssueComment variant");
    };
    assert_eq!(comment.pull_request_number(), nonzero(77));
    assert_eq!(comment.comment_id(), Some(nonzero(9001)));
    assert_eq!(comment.command_line(), Some("/garimpo retest"));
    assert_eq!(comment.sender_is_bot(), Some(false));
    assert_eq!(
        project_config::evaluate_webhook_trust(&event, &["lorenzolfm"], false),
        project_config::TrustCheck::Trusted
    );
    assert_eq!(
        project_config::evaluate_webhook_trust(&event, &["other"], false),
        project_config::TrustCheck::UntrustedSender { sender: "lorenzolfm".to_owned() }
    );

    for action in ["edited", "deleted"] {
        let payload = serde_json::json!({
            "action": action,
            "issue": { "number": 77, "state": "open", "pull_request": {} },
            "comment": { "id": 1, "body": "/garimpo retest" },
            "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
            "sender": { "login": "lorenzolfm" }
        })
        .to_string();
        assert_eq!(
            project_config::parse_github_webhook("issue_comment", payload.as_bytes()),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::IssueCommentActionIgnored
            ))
        );
    }

    let plain_issue = serde_json::json!({
        "action": "created",
        "issue": { "number": 77, "state": "open" },
        "comment": { "id": 1, "body": "/garimpo retest" },
        "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
        "sender": { "login": "lorenzolfm" }
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("issue_comment", plain_issue.as_bytes()),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::IssueCommentNotPullRequest
        ))
    );

    let closed_pr = serde_json::json!({
        "action": "created",
        "issue": { "number": 77, "state": "closed", "pull_request": {} },
        "comment": { "id": 1, "body": "/garimpo retest" },
        "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
        "sender": { "login": "lorenzolfm" }
    })
    .to_string();
    assert_eq!(
        project_config::parse_github_webhook("issue_comment", closed_pr.as_bytes()),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::IssueCommentPullRequestClosed
        ))
    );
}

#[test]
fn comment_trigger_config_parses_and_validates_commands_and_bounded_lines() {
    let manifest = "\
[project]
slug = \"garimpo\"
repo_url = \"https://github.com/lorenzolfm/garimpo\"
default_branch = \"main\"

[triggers.comments]
prefixes = [\"/garimpo\", \"/\"]
commands = [\"retest\", \"test\"]
allow_steps = true
allowed_steps = [\"e2e\", \"bench/linux\"]

[[fuzz_targets]]
name = \"target\"
image = \"ghcr.io/lorenzolfm/garimpo-fuzz:main\"
binary = \"/targets/target\"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256
";
    let config = project_config::parse(manifest).unwrap();
    let comments = config.triggers().comments().expect("comments table present");
    assert!(comments.enabled());
    assert_eq!(
        comments.parse_command("/garimpo retest"),
        Some(project_config::ParsedCommentCommand::Retest)
    );
    assert_eq!(
        comments.parse_command("/retest"),
        Some(project_config::ParsedCommentCommand::Retest)
    );
    assert_eq!(
        comments.parse_command("/garimpo test"),
        Some(project_config::ParsedCommentCommand::TestAll)
    );
    assert_eq!(
        comments.parse_command("/garimpo test all"),
        Some(project_config::ParsedCommentCommand::TestAll)
    );
    assert_eq!(
        comments.parse_command("/test all"),
        Some(project_config::ParsedCommentCommand::TestAll)
    );
    assert_eq!(
        comments.parse_command("/garimpo test e2e"),
        Some(project_config::ParsedCommentCommand::TestStep { step: "e2e".to_owned() })
    );
    assert_eq!(
        comments.parse_command("/test bench/linux"),
        Some(project_config::ParsedCommentCommand::TestStep { step: "bench/linux".to_owned() })
    );
    assert_eq!(comments.parse_command("/garimpo test forbidden"), None);
    assert_eq!(comments.parse_command("> /garimpo retest"), None);
    assert_eq!(comments.parse_command("/garimpo2 retest"), None);
    assert_eq!(comments.parse_command("/garimpo test e2e extra"), None);

    let quoted_payload = serde_json::json!({
        "action": "created",
        "issue": { "number": 77, "state": "open", "pull_request": {} },
        "comment": { "id": 2, "body": "> quoted\n/garimpo retest" },
        "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
        "sender": { "login": "lorenzolfm" }
    })
    .to_string();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::IssueComment(
        quoted,
    )) = project_config::parse_github_webhook("issue_comment", quoted_payload.as_bytes()).unwrap()
    else {
        panic!("expected issue comment");
    };
    assert_eq!(quoted.command_line(), Some("> quoted"));
    assert_eq!(comments.parse_command(quoted.command_line().unwrap()), None);

    let long_line = format!("/garimpo {}", "a".repeat(500));
    let long_payload = serde_json::json!({
        "action": "created",
        "issue": { "number": 77, "state": "open", "pull_request": {} },
        "comment": { "id": 3, "body": long_line },
        "repository": { "id": 42, "html_url": "https://github.com/lorenzolfm/garimpo" },
        "sender": { "login": "lorenzolfm" }
    })
    .to_string();
    let parsed_long =
        project_config::parse_github_webhook("issue_comment", long_payload.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::IssueComment(c)) =
        parsed_long
    else {
        panic!("expected issue comment");
    };
    assert_eq!(c.command_line(), None);
}

#[test]
fn parses_pull_request_priority_reset_only_for_closed() {
    let payload = |action: &str, draft: bool, top: u64, nested: u64| {
        serde_json::json!({
            "action": action,
            "number": top,
            "pull_request": { "number": nested, "draft": draft },
            "repository": { "id": 77, "html_url": "https://github.com/lorenzolfm/garimpo" },
        })
        .to_string()
        .into_bytes()
    };

    let expected = project_config::PullRequestPriorityReset {
        repository_id: std::num::NonZeroU64::new(77).unwrap(),
        repo_url: "https://github.com/lorenzolfm/garimpo".to_owned(),
        number: std::num::NonZeroU64::new(37).unwrap(),
    };
    assert_eq!(
        project_config::parse_pull_request_priority_reset(
            "pull_request",
            &payload("closed", false, 37, 37),
        ),
        Some(expected.clone()),
    );
    assert_eq!(
        project_config::parse_pull_request_priority_reset(
            "pull_request",
            &payload("closed", true, 37, 37),
        ),
        Some(expected),
    );
    for (event, action, draft) in [
        ("pull_request", "reopened", false),
        ("pull_request", "reopened", true),
        ("pull_request", "opened", false),
        ("pull_request", "synchronize", false),
        ("pull_request", "labeled", false),
        ("push", "closed", false),
    ] {
        assert_eq!(
            project_config::parse_pull_request_priority_reset(
                event,
                &payload(action, draft, 37, 37),
            ),
            None,
            "{event} {action} draft={draft}",
        );
    }
    assert_eq!(
        project_config::parse_pull_request_priority_reset(
            "pull_request",
            &payload("closed", false, 37, 38),
        ),
        None,
    );
    let mismatched_base_repo = serde_json::json!({
        "action": "closed",
        "number": 37,
        "pull_request": {
            "number": 37,
            "draft": false,
            "base": { "ref": "main", "repo": { "id": 99 } },
        },
        "repository": { "id": 77, "html_url": "https://github.com/lorenzolfm/garimpo" },
    })
    .to_string()
    .into_bytes();
    assert_eq!(
        project_config::parse_pull_request_priority_reset("pull_request", &mismatched_base_repo),
        None,
    );
}

fn run_comment_json() -> serde_json::Value {
    serde_json::json!({
        "action": "created",
        "issue": { "number": 37, "state": "open", "pull_request": { "url": "x" } },
        "comment": {
            "body": " /garimpo run\r\n",
            "created_at": "1970-01-01T00:00:00Z",
            "author_association": "COLLABORATOR",
            "user": { "login": "lorenzolfm", "type": "User" },
        },
        "repository": { "id": 77, "html_url": "https://github.com/lorenzolfm/garimpo" },
        "sender": { "login": "lorenzolfm", "type": "User" },
    })
}

fn parse_comment(payload: &serde_json::Value) -> Option<project_config::RunComment> {
    project_config::parse_run_comment("issue_comment", payload.to_string().as_bytes())
}

#[test]
fn parses_a_run_comment_only_from_a_person_with_write_access_on_an_open_pull_request() {
    let expected = project_config::RunComment {
        created_at: time::OffsetDateTime::UNIX_EPOCH,
        repository_id: std::num::NonZeroU64::new(77).unwrap(),
        repo_url: "https://github.com/lorenzolfm/garimpo".to_owned(),
        number: std::num::NonZeroU64::new(37).unwrap(),
        sender_login: "lorenzolfm".to_owned(),
    };
    for association in ["OWNER", "MEMBER", "COLLABORATOR"] {
        let mut payload = run_comment_json();
        payload["comment"]["author_association"] = serde_json::json!(association);
        assert_eq!(parse_comment(&payload), Some(expected.clone()), "{association}");
    }
    for (pointer, value) in [
        ("/action", serde_json::json!("edited")),
        ("/issue/state", serde_json::json!("closed")),
        ("/issue/pull_request", serde_json::Value::Null),
        ("/issue/number", serde_json::json!(0)),
        ("/comment/created_at", serde_json::Value::Null),
        ("/comment/created_at", serde_json::json!("invalid")),
        ("/comment/body", serde_json::json!("/garimpo run now")),
        ("/comment/body", serde_json::json!("> /garimpo run")),
        ("/comment/author_association", serde_json::json!("CONTRIBUTOR")),
        ("/comment/author_association", serde_json::json!("NONE")),
        ("/comment/author_association", serde_json::Value::Null),
        ("/comment/user/login", serde_json::json!("someone-else")),
        ("/sender/type", serde_json::json!("Bot")),
        ("/sender/type", serde_json::Value::Null),
        ("/repository/id", serde_json::Value::Null),
    ] {
        let mut payload = run_comment_json();
        *payload.pointer_mut(pointer).unwrap() = value.clone();
        assert_eq!(parse_comment(&payload), None, "{pointer} = {value}");
    }
    let payload = run_comment_json().to_string();
    assert_eq!(project_config::parse_run_comment("issues", payload.as_bytes()), None);
    assert!(project_config::github_event_may_start_ci("issue_comment", Some("created")));
    assert!(!project_config::github_event_may_start_ci("issue_comment", Some("deleted")));
    assert!(!project_config::github_event_may_start_ci("issue_comment", None));
}

#[test]
fn marks_pushes_that_skip_ci_and_never_triggers_them() {
    let config =
        config_with_triggers("https://github.com/lorenzolfm/garimpo", "main", true, false, &[])
            .unwrap();
    let parse_push = |payload: &[u8]| {
        let parsed = project_config::parse_github_webhook("push", payload).unwrap();
        let project_config::ParsedWebhookEvent::Event(event) = parsed else {
            panic!("expected push event, got {parsed:?}");
        };
        let project_config::WebhookEvent::Push(push) = &event else {
            panic!("expected push event, got {event:?}");
        };
        let skips_ci = push.skips_ci();
        (skips_ci, project_config::evaluate_trigger(&config, &event))
    };
    let skipped =
        project_config::TriggerDecision::Skip(project_config::SkipReason::SkipCiDirective);
    let payload_with_head_commit = |git_ref: &str, head_commit: serde_json::Value| {
        serde_json::json!({
            "ref": git_ref,
            "after": SAMPLE_SHA,
            "deleted": false,
            "repository": {
                "html_url": "https://github.com/lorenzolfm/garimpo",
                "clone_url": "https://github.com/lorenzolfm/garimpo.git",
            },
            "head_commit": head_commit,
        })
        .to_string()
        .into_bytes()
    };

    for message in [
        "docs: update readme [skip ci]",
        "chore: release notes [ci skip]",
        "chore: formatting [no ci]",
        "docs: tweak workflow [skip actions]",
        "docs: tweak workflow [actions skip]",
        "docs: mixed case [Skip CI]",
        "docs: upper case [CI SKIP]",
        "docs: mixed case [No Ci]",
        "docs: upper case [SKIP ACTIONS]",
        "docs: mixed case [Actions Skip]",
        "docs: update\n\n[skip ci] in body",
        "docs: update\n\nskip-checks: true",
        "docs: update\r\n\r\n  Skip-Checks : TRUE  \r\n",
        "docs: update\nskip-checks:true",
    ] {
        let payload =
            payload_with_head_commit("refs/heads/main", serde_json::json!({ "message": message }));
        assert_eq!(parse_push(&payload), (true, skipped.clone()), "message {message:?}");
    }

    let tag_skip = payload_with_head_commit(
        "refs/tags/v1.0.0",
        serde_json::json!({ "message": "release v1.0.0 [skip ci]" }),
    );
    assert_eq!(parse_push(&tag_skip), (true, skipped));

    for head_commit in [
        serde_json::Value::Null,
        serde_json::json!({}),
        serde_json::json!({ "message": serde_json::Value::Null }),
        serde_json::json!({ "message": "" }),
        serde_json::json!({ "message": "feat: regular commit" }),
        serde_json::json!({ "message": "docs: update\n\nskip-checks: false" }),
        serde_json::json!({ "message": "docs: update\n\nskip-checks: true story" }),
        serde_json::json!({ "message": "docs: update\n\nnot-skip-checks: true" }),
        serde_json::json!({ "message": "docs: explain\n\nskip-checks: true\n\nskips a run" }),
        serde_json::json!({ "message": "docs: update\n\nskip-checks: true\nRefs: #1" }),
    ] {
        let payload = payload_with_head_commit("refs/heads/main", head_commit.clone());
        let (skips_ci, decision) = parse_push(&payload);
        assert!(!skips_ci, "head_commit {head_commit:?}");
        assert!(
            matches!(decision, project_config::TriggerDecision::Trigger { .. }),
            "head_commit {head_commit:?} gave {decision:?}",
        );
    }

    let absent_head_commit = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/garimpo",
        "https://github.com/lorenzolfm/garimpo.git",
    );
    assert!(!parse_push(&absent_head_commit).0);

    let malformed_with_skip = serde_json::json!({
        "ref": "refs/heads/main",
        "after": "not-a-sha",
        "deleted": false,
        "repository": {
            "html_url": "https://github.com/lorenzolfm/garimpo",
        },
        "head_commit": { "message": "docs: [skip ci]" },
    })
    .to_string()
    .into_bytes();
    assert_eq!(
        project_config::parse_github_webhook("push", &malformed_with_skip),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: "not-a-sha".to_owned() }),
    );
}
