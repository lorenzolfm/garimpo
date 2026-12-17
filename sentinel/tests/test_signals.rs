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
    assert_eq!(config.test_probes()[0].consecutive_failures.get(), 3);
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
        sentinel::render::Context { grafana_url: None, evidence: route.evidence, now },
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
                survivors: survivors.iter().map(|s| (*s).to_owned()).collect(),
            },
        )
    };
    let finding = mutants("add", &["2:3 *", "4:5 -"]);
    assert_eq!(finding.fingerprint(), mutants("add", &["1:1 /"]).fingerprint());
    assert_ne!(finding.fingerprint(), mutants("sub", &["2:3 *"]).fingerprint());
    let route = config.route_finding(&finding);
    let issue = sentinel::render::issue(
        &finding,
        route,
        sentinel::render::Context {
            grafana_url: None,
            evidence: route.evidence,
            now: time::OffsetDateTime::UNIX_EPOCH,
        },
    );
    assert!(issue.body.contains("2:3 *\n4:5 -"));
    assert!(issue.body.contains("cargo mutants --file='src/lib.rs'"));
    let stored = serde_json::to_value(finding.evidence()).unwrap();
    let decoded: sentinel::finding::Evidence = serde_json::from_value(stored).unwrap();
    assert_eq!(&decoded, finding.evidence());
}
