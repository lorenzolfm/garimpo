const START: time::OffsetDateTime = time::OffsetDateTime::UNIX_EPOCH;

fn attempt(
    hour: i64,
    branch: &str,
    commit: &str,
    outcome: sentinel::flaky::Outcome,
) -> sentinel::flaky::Attempt {
    sentinel::flaky::Attempt {
        check: "test".to_owned(),
        commit: commit.to_owned(),
        setting: "push".to_owned(),
        branch: branch.to_owned(),
        run: format!("Run {hour}"),
        at: START + time::Duration::hours(hour),
        outcome,
    }
}

fn failed(tests: &[&str]) -> sentinel::flaky::Outcome {
    let tests = tests.iter().map(|test| (*test).to_owned()).collect();
    sentinel::flaky::Outcome::Failed { tests }
}

const PASSED: sentinel::flaky::Outcome = sentinel::flaky::Outcome::Passed;

fn detect(attempts: &[sentinel::flaky::Attempt]) -> Vec<sentinel::flaky::Flake> {
    sentinel::flaky::detect(attempts, |_| sentinel::flaky::Past::default())
}

fn history(
    failure: &sentinel::flaky::Outcome,
    (failures, attempts, passes_since): (usize, usize, usize),
) -> Vec<sentinel::flaky::Attempt> {
    let quiet = attempts + 1 - 2 * failures;
    let mut outcomes = Vec::new();
    for index in 1..failures {
        let commit = format!("failed-{index}");
        outcomes.extend([(commit.clone(), failure.clone()), (commit, PASSED)]);
    }
    outcomes.extend((0..quiet).map(|index| (format!("quiet-{index}"), PASSED)));
    outcomes.push(("last".to_owned(), failure.clone()));
    outcomes.extend((0..passes_since).map(|_| ("last".to_owned(), PASSED)));
    assert_eq!(outcomes.len(), attempts + passes_since);
    (0_i64..)
        .zip(outcomes)
        .map(|(hour, (commit, outcome))| attempt(hour, "main", &commit, outcome))
        .collect()
}

#[test]
fn a_test_that_passes_on_a_rerun_of_the_same_commit_is_flaky() {
    let flakes = detect(&[
        attempt(1, "a", "c1", failed(&["serve shutdown"])),
        attempt(2, "a", "c1", PASSED),
        attempt(3, "b", "c2", PASSED),
        attempt(4, "b", "c3", PASSED),
    ]);
    assert_eq!(
        flakes,
        [sentinel::flaky::Flake {
            name: sentinel::flaky::Name::Test("serve shutdown".to_owned()),
            check: "test".to_owned(),
            proof: sentinel::flaky::Proof::SameCommit,
            failures: 1,
            attempts: 4,
            commits: 1,
            streak: sentinel::flaky::Streak {
                last_failed_at: START + time::Duration::HOUR,
                passes: 3,
            },
            runs: vec!["Run 1: failed, then passed at the same commit".to_owned()],
        }]
    );
}

#[test]
fn a_flake_leaves_when_its_clean_streak_is_unlikely_to_be_luck() {
    let test = failed(&["serve shutdown"]);
    let check = failed(&[]);
    for (name, failure, counts, stays) in [
        ("elo heilman_eclipse", &test, (4, 194, 204), false),
        ("garimpo check test", &check, (5, 57, 82), false),
        ("garimpo check nixosWorkstationSteps", &check, (7, 67, 25), true),
        ("elo metrics_scrape", &test, (3, 244, 153), true),
        ("garimpo check deploy", &check, (17, 93, 3), true),
        ("nixosWorkstationSteps, at 5.1%", &check, (7, 67, 27), true),
        ("nixosWorkstationSteps, at 4.5%", &check, (7, 67, 28), false),
        ("a rate of 1, after one pass", &test, (1, 1, 1), true),
        ("a rate of 1, after four passes", &test, (1, 1, 4), true),
        ("a rate of 1, after five passes", &test, (1, 1, 5), false),
    ] {
        let flakes = detect(&history(failure, counts));
        assert_eq!(flakes.len(), usize::from(stays), "{name}: {flakes:?}");
    }
}

#[test]
fn a_flake_that_fails_again_is_back_at_once_with_its_history() {
    let mut attempts = history(&failed(&["serve shutdown"]), (4, 194, 204));
    assert_eq!(detect(&attempts), []);
    attempts.push(attempt(1_000, "b", "c1", failed(&["serve shutdown"])));
    let flakes = detect(&attempts);
    assert_eq!(flakes.len(), 1);
    assert_eq!((flakes[0].failures, flakes[0].attempts), (5, 399));
    let streak =
        sentinel::flaky::Streak { last_failed_at: START + time::Duration::hours(1_000), passes: 0 };
    assert_eq!(flakes[0].streak, streak);
}

#[test]
fn a_flake_that_left_needs_a_new_failure_and_not_a_shorter_history() {
    let attempts = history(&failed(&["serve shutdown"]), (2, 100, 10));
    let last_failed = 99;
    let left = |hour| {
        let left_after = Some(START + time::Duration::hours(hour));
        let past = sentinel::flaky::Past { left_after, ..Default::default() };
        sentinel::flaky::detect(&attempts, |_| past).len()
    };
    assert_eq!(detect(&attempts).len(), 1);
    assert_eq!(left(last_failed), 0);
    assert_eq!(left(last_failed - 1), 1);
}

#[test]
fn a_fix_in_a_later_commit_is_not_a_flake() {
    assert_eq!(
        detect(&[
            attempt(1, "a", "c1", failed(&["lib adds"])),
            attempt(2, "a", "c2", PASSED),
            attempt(3, "b", "c1", failed(&["lib adds"])),
        ]),
        []
    );
}

#[test]
fn the_same_commit_in_another_setting_is_not_a_rerun() {
    let mut other = attempt(2, "a", "c1", PASSED);
    other.setting = "pull_request at another base".to_owned();
    assert_eq!(detect(&[attempt(1, "a", "c1", failed(&["lib adds"])), other]), []);
}

#[test]
fn a_test_that_fails_on_unrelated_branches_while_others_pass_is_flaky() {
    let failing = |hour, branch| attempt(hour, branch, branch, failed(&["serve shutdown"]));
    let attempts = [
        failing(1, "a"),
        attempt(2, "m1", "m1", PASSED),
        failing(3, "b"),
        attempt(4, "m2", "m2", PASSED),
        attempt(5, "m3", "m3", PASSED),
        failing(6, "c"),
    ];
    let flakes = detect(&attempts);
    assert_eq!(flakes.len(), 1);
    assert_eq!(flakes[0].proof, sentinel::flaky::Proof::UnrelatedChanges);
    assert_eq!((flakes[0].failures, flakes[0].attempts, flakes[0].commits), (3, 6, 3));

    assert_eq!(detect(&attempts[..5]), [], "two branches can share a cause");
    let broken: Vec<_> = attempts.iter().filter(|item| item.outcome != PASSED).cloned().collect();
    assert_eq!(detect(&broken), [], "a test that never passes is broken");
}

#[test]
fn a_check_without_test_names_needs_two_commits() {
    let mut attempts = vec![attempt(1, "a", "c1", failed(&[])), attempt(2, "a", "c1", PASSED)];
    assert_eq!(detect(&attempts), []);
    attempts.extend([attempt(3, "b", "c2", failed(&[])), attempt(4, "b", "c2", PASSED)]);
    let flakes = detect(&attempts);
    assert_eq!(flakes.len(), 1);
    assert_eq!(flakes[0].name, sentinel::flaky::Name::Check("test".to_owned()));
    assert_eq!((flakes[0].failures, flakes[0].attempts), (2, 4));
}

#[test]
fn a_run_where_many_tests_fail_counts_against_the_check() {
    let many = ["a", "b", "c", "d", "e", "f"];
    assert!(many.len() > sentinel::flaky::TESTS_PER_FAILURE_MAX);
    let flakes = detect(&[
        attempt(1, "a", "c1", failed(&many)),
        attempt(2, "a", "c1", PASSED),
        attempt(3, "b", "c2", failed(&many)),
        attempt(4, "b", "c2", PASSED),
    ]);
    assert_eq!(flakes.len(), 1);
    assert_eq!(flakes[0].name, sentinel::flaky::Name::Check("test".to_owned()));
}

#[test]
fn only_failures_after_a_fix_count_again() {
    let attempts = [
        attempt(1, "a", "c1", failed(&["serve shutdown"])),
        attempt(2, "a", "c1", PASSED),
        attempt(100, "b", "c2", failed(&["serve shutdown"])),
        attempt(101, "b", "c2", PASSED),
    ];
    let fixed = |hour| {
        let at = START + time::Duration::hours(hour);
        let past = sentinel::flaky::Past { fixed_at: Some(at), ..Default::default() };
        sentinel::flaky::detect(&attempts, |_| past)
    };
    assert_eq!(fixed(200), []);
    assert_eq!(fixed(90), [], "a day passes before old branches count");
    assert_eq!(fixed(10)[0].failures, 1);
}

#[test]
fn a_flake_becomes_one_finding_for_each_test_in_its_repository() {
    let repo = sentinel::config::Repo::parse("acme/ops").expect("a repository");
    let flakes = detect(&[
        attempt(1, "a", "c1", failed(&["serve shutdown", "serve startup"])),
        attempt(2, "a", "c1", PASSED),
    ]);
    let findings: Vec<_> = flakes
        .into_iter()
        .map(|flake| {
            let known = sentinel::detect::flaky_fingerprint("ops", &repo, &flake.name);
            let finding = sentinel::detect::flaky("ops", &repo, flake);
            assert_eq!(finding.fingerprint(), known);
            finding
        })
        .collect();
    assert_eq!(findings.len(), 2);
    assert_ne!(findings[0].fingerprint(), findings[1].fingerprint());
    assert_eq!(findings[0].title(), "Test serve shutdown of ops fails at random");
    assert_eq!(findings[0].kind(), sentinel::finding::ProbeKind::Flaky);
    assert_eq!(findings[0].project_repo(), Some(&repo));

    let config = sentinel::config::parse(
        "[sentinel]\ndefault_repo = \"acme/ops\"\ndefault_visibility = \"private\"\n\n\
         [[test_probe]]\nname = \"tests\"\nproject = \"ops\"\n",
    )
    .expect("a valid config");
    let context = sentinel::render::Context {
        grafana_url: None,
        garimpo_url: None,
        evidence: sentinel::config::EvidencePolicy::Templates,
        audience: sentinel::render::Audience::Private,
        now: START,
    };
    let draft = sentinel::render::issue(&findings[0], config.route_finding(&findings[0]), context);
    assert_eq!(draft.title, "[sentinel] Test serve shutdown of ops fails at random");
    assert!(draft.labels.contains(&"sentinel:flaky".to_owned()));
    let fresh = "It last failed at 1970-01-01 01:00 UTC, and has passed once since.";
    let run = "Run 1: failed, then passed at the same commit";
    for part in ["failed 1 of 2 times (50%)", fresh, run] {
        assert!(draft.body.contains(part), "{part} in {}", draft.body);
    }
    let sources = sentinel::solution::sources(&findings[0], context);
    assert!(sources[0].text.ends_with(fresh), "{}", sources[0].text);
}

#[test]
fn a_flake_stored_before_streaks_were_counted_still_reads() {
    let stored = serde_json::json!({
        "kind": "test",
        "repo": { "owner": "acme", "name": "ops" },
        "signal": {
            "type": "flaky", "test": "serve shutdown", "check": "test", "proof": "same_commit",
            "failures": 1, "attempts": 2, "commits": 1, "runs": ["Run 1: failed"],
        },
    });
    let evidence: sentinel::finding::Evidence =
        serde_json::from_value(stored.clone()).expect("evidence without a streak");
    assert_eq!(serde_json::to_value(&evidence).expect("evidence as JSON"), stored);
}
