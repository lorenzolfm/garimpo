const CONFIG: &str = r#"
[sentinel]
default_repo = "ops/default"

[[route]]
subjects = ["*"]
repo = "ops/other"

[[test_probe]]
name = "tests"
project = "demo"
"#;

#[test]
fn test_probes_validate_project_threshold_and_unique_names() {
    let config = sentinel::config::parse(CONFIG).unwrap();
    assert_eq!(config.probe_count(), 1);
    assert_eq!(config.test_probes()[0].consecutive_failures().get(), 3);
    for limit in [1, 100] {
        let explicit =
            sentinel::config::parse(&format!("{CONFIG}consecutive_failures = {limit}")).unwrap();
        assert_eq!(explicit.test_probes()[0].consecutive_failures().get(), limit);
    }
    for invalid in [
        "consecutive_failures = 0",
        "consecutive_failures = 101",
        "[[test_probe]]\nname = 'another'\nproject = 'demo'",
        "[[alert_probe]]\nname = 'tests'",
    ] {
        assert!(sentinel::config::parse(&format!("{CONFIG}{invalid}")).is_err());
    }
    assert!(sentinel::config::parse(&CONFIG.replace("demo", "owner/repo")).is_err());
}

#[test]
fn crash_identity_ignores_the_reproducer_and_preserves_the_project_route() {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let repo = sentinel::config::Repo::parse("dev/project").unwrap();
    let crash = |signature: &str, commit: &str| {
        sentinel::detect::test_signal(
            &config.test_probes()[0],
            &repo,
            sentinel::finding::TestSignal::Crash {
                target: "reader".to_owned(),
                crash_kind: "panic".to_owned(),
                commit: commit.to_owned(),
                signature: signature.to_owned(),
                reproducer: format!("cargo fuzz run reader input-{commit}"),
                regression_test: "#[test]\nfn regression() {}".to_owned(),
            },
        )
    };
    let first = crash("stack-a", "one");
    assert_eq!(first.fingerprint(), crash("stack-a", "two").fingerprint());
    assert_ne!(first.fingerprint(), crash("stack-b", "one").fingerprint());
    assert_eq!(first.kind(), sentinel::finding::ProbeKind::Crash);
    assert_eq!(first.severity(), sentinel::finding::Severity::Critical);
    assert_eq!(first.subject().as_str(), "demo");
    let findings = [first];
    let now = time::OffsetDateTime::UNIX_EPOCH;
    let plan = sentinel::triage::plan(&findings, &[], &config, now);
    let sentinel::triage::Decision::Open { route } = plan.items()[0].decision else {
        panic!("expected an opening")
    };
    assert_eq!(route.repo, &repo);
    let issue = sentinel::render::issue(
        &findings[0],
        route,
        sentinel::render::Context {
            grafana_url: None,
            garimpo_url: None,
            evidence: route.evidence,
            audience: sentinel::render::Audience::Private,
            now,
        },
    );
    assert!(issue.body.contains("cargo fuzz run reader input-one"));
    assert!(issue.body.contains("#[test]\nfn regression()"));
    assert_eq!(sentinel::ledger::parse_marker(&issue.body).unwrap().0, findings[0].fingerprint());
}

#[test]
fn changing_survivors_updates_one_function_and_lists_the_reproduction_command() {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let repo = sentinel::config::Repo::parse("dev/project").unwrap();
    let mutants = |function: &str, survivors: &[&str]| {
        sentinel::detect::test_signal(
            &config.test_probes()[0],
            &repo,
            sentinel::finding::TestSignal::Mutants {
                file: "src/lib.rs".to_owned(),
                function: function.to_owned(),
                omitted: 0,
                survivors: survivors.iter().map(|s| (*s).to_owned()).collect(),
            },
        )
    };
    let finding = mutants("add", &["2:3 *", "4:5 -"]);
    assert_eq!(finding.fingerprint(), mutants("add", &["1:1 /"]).fingerprint());
    assert_ne!(finding.fingerprint(), mutants("sub", &["2:3 *"]).fingerprint());
    assert_eq!(finding.kind(), sentinel::finding::ProbeKind::Mutants);
    assert_eq!(finding.severity(), sentinel::finding::Severity::Warning);
    let route = config.route_finding(&finding);
    assert_eq!(route.repo, &repo);
    let issue = sentinel::render::issue(
        &finding,
        route,
        sentinel::render::Context {
            grafana_url: None,
            garimpo_url: None,
            audience: sentinel::render::Audience::Private,
            evidence: route.evidence,
            now: time::OffsetDateTime::UNIX_EPOCH,
        },
    );
    assert!(issue.body.contains("2:3 *\n4:5 -"));
    assert!(issue.body.contains("cargo mutants --file='src/lib.rs'"));
    let stored = serde_json::to_value(finding.evidence()).unwrap();
    let decoded: sentinel::finding::Evidence = serde_json::from_value(stored).unwrap();
    assert_eq!(&decoded, finding.evidence());
    let mut invalid = serde_json::to_value(&decoded).unwrap();
    invalid["repo"]["name"] = serde_json::json!("..");
    assert!(serde_json::from_value::<sentinel::finding::Evidence>(invalid).is_err());
}

#[test]
fn project_identity_ignores_case_and_a_foreign_marker_cannot_redirect_evidence() {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let make = |repo: &str| {
        sentinel::detect::test_signal(
            &config.test_probes()[0],
            &sentinel::config::Repo::parse(repo).unwrap(),
            sentinel::finding::TestSignal::Failures {
                target: "fuzz:reader".to_owned(),
                runs: vec!["Run 1".to_owned()],
            },
        )
    };
    let finding = make("Dev/Project");
    assert_eq!(finding.fingerprint(), make("dev/project").fingerprint());
    assert_ne!(finding.fingerprint(), make("ops/other").fingerprint());
    assert_eq!(finding.kind(), sentinel::finding::ProbeKind::Failures);
    assert_eq!(finding.severity(), sentinel::finding::Severity::Warning);
    let body = sentinel::ledger::marker(finding.fingerprint(), finding.probe());
    let then = time::OffsetDateTime::UNIX_EPOCH;
    let now = then + time::Duration::days(30);
    let findings = [finding];
    for state in ["open", "closed"] {
        let issue = sentinel::ledger::IssueSnapshot {
            repo: &sentinel::config::Repo::parse("ops/other").unwrap(),
            number: 1,
            url: "https://github.com/ops/other/issues/1",
            author: "bot",
            body: &body,
            has_label: true,
            is_pull_request: false,
            state,
            state_reason: None,
            created_at: then,
            updated_at: then,
        };
        let ledger = [sentinel::ledger::entry(&issue, "bot").unwrap()];
        let plan = sentinel::triage::plan(&findings, &ledger, &config, now);
        assert_eq!(
            plan.items()[0].decision,
            sentinel::triage::Decision::Held(sentinel::triage::Hold::WrongRepository)
        );
        assert_eq!(plan.items()[0].decision.suggestion(), None);
        let project_issue = sentinel::ledger::IssueSnapshot {
            repo: &sentinel::config::Repo::parse("dev/project").unwrap(),
            url: "https://github.com/dev/project/issues/1",
            ..issue
        };
        let ledger = [sentinel::ledger::entry(&project_issue, "bot").unwrap()];
        let plan = sentinel::triage::plan(&findings, &ledger, &config, now);
        assert_eq!(plan.tally().commented, u32::from(state == "open"));
        assert_eq!(plan.tally().reopened, u32::from(state == "closed"));
    }
}
