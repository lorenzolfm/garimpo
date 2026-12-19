const OWN: &str = "sentinel-bot";

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn config(
    max_opened_per_day: u32,
    max_comments_per_sweep: u32,
) -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(&format!(
        r#"
[sentinel]
default_repo = "acme/ops"
max_opened_per_sweep = 5
max_opened_per_day = {max_opened_per_day}
max_comments_per_sweep = {max_comments_per_sweep}
recurrence_after_hours = 24

[[alert_probe]]
name = "alerts"
"#
    ))
}

fn alert(
    config: &sentinel::config::Config,
    name: &str,
) -> Result<sentinel::finding::Finding, String> {
    let body = serde_json::json!([{
        "labels": {"alertname": name},
        "startsAt": "2026-12-12T00:00:00Z",
        "status": {"state": "active"},
    }])
    .to_string();
    let alerts =
        sentinel::sources::parse_alerts(body.as_bytes()).map_err(|error| error.to_string())?;
    let probe = config.alert_probes().first().ok_or("no alert probe")?;
    sentinel::detect::alerts(probe, &alerts, now())
        .into_iter()
        .next()
        .ok_or_else(|| format!("{name} was not taken"))
}

struct Issue {
    state: &'static str,
    reason: Option<&'static str>,
    created: time::OffsetDateTime,
    updated: time::OffsetDateTime,
}

impl Issue {
    fn open(created: time::OffsetDateTime, updated: time::OffsetDateTime) -> Self {
        Self { state: "open", reason: None, created, updated }
    }

    fn entry(
        &self,
        finding: &sentinel::finding::Finding,
        number: u64,
    ) -> Result<sentinel::ledger::LedgerEntry, String> {
        let repo = sentinel::config::Repo::parse("acme/ops")?;
        let body = format!(
            "words\n\n{}\n",
            sentinel::ledger::marker(finding.fingerprint(), finding.probe())
        );
        let url = format!("https://github.com/acme/ops/issues/{number}");
        sentinel::ledger::entry(
            &sentinel::ledger::IssueSnapshot {
                repo: &repo,
                number,
                url: &url,
                author: OWN,
                body: &body,
                has_label: true,
                is_pull_request: false,
                state: self.state,
                state_reason: self.reason,
                created_at: self.created,
                updated_at: self.updated,
            },
            OWN,
        )
        .map_err(|skipped| format!("{skipped:?}"))
    }
}

#[test]
fn holds_explain_themselves_in_one_line() {
    let cases = [
        (
            sentinel::triage::Hold::Muted { reason: "noisy".to_owned() },
            "muted in sentinel.toml: noisy",
        ),
        (
            sentinel::triage::Hold::MutedByHuman { repo: "acme/ops".to_owned(), number: 7 },
            "muted: acme/ops#7 was closed as not planned",
        ),
        (sentinel::triage::Hold::BelowSeverity, "below min_severity"),
        (sentinel::triage::Hold::SweepBudget, "max_opened_per_sweep reached"),
        (sentinel::triage::Hold::DayBudget, "max_opened_per_day reached"),
        (sentinel::triage::Hold::CommentBudget, "max_comments_per_sweep reached"),
        (sentinel::triage::Hold::NoGithub, "no SENTINEL_CONFIG, so no GitHub to file it on"),
    ];
    for (hold, text) in cases {
        assert_eq!(hold.to_string(), text);
    }
}

#[test]
fn each_decision_names_its_verb_and_only_opening_commenting_and_reopening_write() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let route = config.route_for(finding.subject());
    let entry = Issue::open(now(), now()).entry(&finding, 1).unwrap();
    let cases = [
        (sentinel::triage::Decision::Open { route }, "open", true),
        (sentinel::triage::Decision::Comment { entry: &entry, route }, "comment", true),
        (sentinel::triage::Decision::Reopen { entry: &entry, route }, "reopen", true),
        (sentinel::triage::Decision::Keep { entry: &entry }, "keep", false),
        (sentinel::triage::Decision::Held(sentinel::triage::Hold::DayBudget), "hold", false),
    ];
    for (decision, verb, writes) in cases {
        assert_eq!(decision.verb(), verb);
        assert_eq!(decision.writes(), writes, "{verb}");
    }
}

#[test]
fn the_day_budget_counts_issues_created_after_a_day_ago_and_up_to_now() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let second = time::Duration::SECOND;
    let created = [
        now() - time::Duration::DAY * 2,
        now() - time::Duration::DAY,
        now() - time::Duration::DAY + second,
        now(),
        now() + second,
    ];
    let ledger: Vec<sentinel::ledger::LedgerEntry> = created
        .iter()
        .zip(1..)
        .map(|(at, number)| Issue::open(*at, now()).entry(&finding, number).unwrap())
        .collect();
    let plan = sentinel::triage::plan(&[], &ledger, &config, now());
    assert_eq!(plan.opened_last_day(), 2);
}

#[test]
fn an_open_issue_is_commented_on_once_exactly_recurrence_after_has_passed() {
    let config = config(10, 5).unwrap();
    let found = [alert(&config, "disk-full").unwrap()];
    let decide = |updated: time::OffsetDateTime| {
        let ledger =
            [Issue::open(now() - time::Duration::DAY * 3, updated).entry(&found[0], 1).unwrap()];
        sentinel::triage::plan(&found, &ledger, &config, now()).items()[0].decision.verb()
    };
    assert_eq!(decide(now() - time::Duration::DAY), "comment");
    assert_eq!(decide(now() - time::Duration::DAY + time::Duration::SECOND), "keep");
}

#[test]
fn comments_past_the_sweep_budget_are_held() {
    let config = config(10, 2).unwrap();
    let found: Vec<sentinel::finding::Finding> =
        ["a", "b", "c"].iter().map(|name| alert(&config, name).unwrap()).collect();
    let stale = Issue::open(now() - time::Duration::DAY * 3, now() - time::Duration::DAY * 2);
    let ledger: Vec<sentinel::ledger::LedgerEntry> = found
        .iter()
        .zip(1..)
        .map(|(finding, number)| stale.entry(finding, number).unwrap())
        .collect();
    let plan = sentinel::triage::plan(&found, &ledger, &config, now());
    let verbs: Vec<&str> = plan.items().iter().map(|item| item.decision.verb()).collect();
    assert_eq!(verbs, ["comment", "comment", "hold"]);
    assert_eq!(
        plan.items()[2].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::CommentBudget)
    );
    assert_eq!(plan.tally().commented, 2);
}

#[test]
fn an_opening_that_would_reach_past_the_day_budget_is_held() {
    let config = config(3, 5).unwrap();
    let opened_today: Vec<sentinel::ledger::LedgerEntry> = ["old-a", "old-b"]
        .iter()
        .zip(1..)
        .map(|(name, number)| {
            let finding = alert(&config, name).unwrap();
            Issue::open(now() - time::Duration::HOUR, now()).entry(&finding, number).unwrap()
        })
        .collect();
    let found = [alert(&config, "new-a").unwrap(), alert(&config, "new-b").unwrap()];
    let plan = sentinel::triage::plan(&found, &opened_today, &config, now());
    let verbs: Vec<&str> = plan.items().iter().map(|item| item.decision.verb()).collect();
    assert_eq!(verbs, ["open", "hold"]);
    assert_eq!(
        plan.items()[1].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::DayBudget)
    );
}

#[test]
fn a_ledger_entry_keeps_the_issue_url_number_state_and_times() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let created = now() - time::Duration::DAY;
    let issue = Issue { state: "closed", reason: Some("completed"), created, updated: now() };
    let entry = issue.entry(&finding, 42).unwrap();
    assert_eq!(entry.url(), "https://github.com/acme/ops/issues/42");
    assert_eq!(entry.number(), 42);
    assert_eq!(entry.repo().to_string(), "acme/ops");
    assert_eq!(entry.state(), sentinel::ledger::IssueState::ClosedCompleted);
    assert_eq!(entry.fingerprint(), finding.fingerprint());
    assert_eq!(entry.probe(), finding.probe());
    assert_eq!(entry.created_at(), created);
    assert_eq!(entry.updated_at(), now());
}

#[test]
fn the_longest_marker_a_probe_name_allows_round_trips() {
    let fingerprint = sentinel::fingerprint::Fingerprint::parse("0123456789abcdef").unwrap();
    let name = "p".repeat(sentinel::config::PROBE_NAME_MAX_LEN);
    let probe = sentinel::config::ProbeName::parse(&name).unwrap();
    let marker = sentinel::ledger::marker(fingerprint, &probe);
    assert_eq!(
        marker,
        format!("<!-- garimpo-sentinel:v1 fingerprint=0123456789abcdef probe={name} -->")
    );
    assert_eq!(
        sentinel::ledger::parse_marker(&format!("body\n\n{marker}\n")),
        Some((fingerprint, probe))
    );
}

#[test]
fn non_adjacent_duplicate_fingerprints_keep_only_the_highest_severity() {
    let config = config(10, 5).unwrap();
    let probe = config.alert_probes().first().unwrap();
    let make = |name: &str, severity: &str| {
        let body = serde_json::json!([{
            "labels": {"alertname": name, "severity": severity},
            "startsAt": "2026-12-12T00:00:00Z",
            "status": {"state": "active"},
        }])
        .to_string();
        let parsed = sentinel::sources::parse_alerts(body.as_bytes()).unwrap();
        sentinel::detect::alerts(probe, &parsed, now()).remove(0)
    };
    let critical = make("disk-full", "critical");
    let warning = make("disk-full", "warning");
    let other = make("cpu-hot", "critical");
    assert_eq!(critical.fingerprint(), warning.fingerprint());
    let findings = [warning, other, critical];
    let plan = sentinel::triage::plan(&findings, &[], &config, now());
    assert_eq!(plan.items().len(), 2);
    assert_eq!(plan.tally().opened, 2);
    let disk = plan.items().iter().find(|item| item.finding.title() == "disk-full").unwrap();
    assert_eq!(disk.finding.severity(), sentinel::finding::Severity::Critical);
}

#[test]
fn comments_and_reopens_respect_the_existing_issues_repo_evidence_policy() {
    let config = sentinel::config::parse(
        r#"
[sentinel]
default_repo = "acme/private"
default_evidence = "raw"

[[route]]
subjects = ["other-*"]
repo = "acme/public"
evidence = "templates"

[[alert_probe]]
name = "alerts"
"#,
    )
    .unwrap();
    let finding = alert(&config, "moved-service").unwrap();
    assert_eq!(config.route_for(finding.subject()).evidence, sentinel::config::EvidencePolicy::Raw);
    let public_repo = sentinel::config::Repo::parse("acme/public").unwrap();
    let body =
        format!("words\n\n{}\n", sentinel::ledger::marker(finding.fingerprint(), finding.probe()));
    let make_entry = |state: &str, reason: Option<&str>| {
        sentinel::ledger::entry(
            &sentinel::ledger::IssueSnapshot {
                repo: &public_repo,
                number: 12,
                url: "https://github.com/acme/public/issues/12",
                author: OWN,
                body: &body,
                has_label: true,
                is_pull_request: false,
                state,
                state_reason: reason,
                created_at: now() - time::Duration::days(3),
                updated_at: now() - time::Duration::days(2),
            },
            OWN,
        )
        .unwrap()
    };
    let findings = [finding];
    let open_ledger = [make_entry("open", None)];
    let comment_plan = sentinel::triage::plan(&findings, &open_ledger, &config, now());
    let sentinel::triage::Decision::Comment { route, .. } = comment_plan.items()[0].decision else {
        panic!("expected comment");
    };
    assert_eq!(route.evidence, sentinel::config::EvidencePolicy::Templates);

    let closed_ledger = [make_entry("closed", Some("completed"))];
    let reopen_plan = sentinel::triage::plan(&findings, &closed_ledger, &config, now());
    let sentinel::triage::Decision::Reopen { route, .. } = reopen_plan.items()[0].decision else {
        panic!("expected reopen");
    };
    assert_eq!(route.evidence, sentinel::config::EvidencePolicy::Templates);
}

#[test]
fn empty_own_login_never_matches_a_deleted_user_issue() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let repo = sentinel::config::Repo::parse("acme/ops").unwrap();
    let body =
        format!("words\n\n{}\n", sentinel::ledger::marker(finding.fingerprint(), finding.probe()));
    let skipped = sentinel::ledger::entry(
        &sentinel::ledger::IssueSnapshot {
            repo: &repo,
            number: 1,
            url: "https://github.com/acme/ops/issues/1",
            author: "",
            body: &body,
            has_label: true,
            is_pull_request: false,
            state: "open",
            state_reason: None,
            created_at: now(),
            updated_at: now(),
        },
        "",
    );
    assert_eq!(skipped, Err(sentinel::ledger::Skipped::OtherAuthor));
}

#[test]
fn triage_index_matches_ledger_best_across_duplicates_and_ties() {
    let config = config(50, 50).unwrap();
    let open_beats_closed = alert(&config, "open-beats-closed").unwrap();
    let newer_wins = alert(&config, "newer-wins").unwrap();
    let higher_number_wins = alert(&config, "higher-number-wins").unwrap();
    let exact_tie = alert(&config, "exact-tie").unwrap();
    let noise = alert(&config, "unmatched-noise").unwrap();

    let old = now() - time::Duration::days(10);
    let mid = now() - time::Duration::days(5);
    let fresh = now() - time::Duration::hours(1);

    let mut ledger = vec![
        Issue { state: "closed", reason: Some("not_planned"), created: fresh, updated: fresh }
            .entry(&open_beats_closed, 99)
            .unwrap(),
        Issue::open(old, fresh).entry(&open_beats_closed, 10).unwrap(),
        Issue { state: "closed", reason: Some("completed"), created: old, updated: old }
            .entry(&newer_wins, 50)
            .unwrap(),
        Issue { state: "closed", reason: Some("not_planned"), created: mid, updated: mid }
            .entry(&newer_wins, 5)
            .unwrap(),
        Issue { state: "closed", reason: Some("completed"), created: mid, updated: mid }
            .entry(&higher_number_wins, 7)
            .unwrap(),
        Issue { state: "closed", reason: Some("not_planned"), created: mid, updated: mid }
            .entry(&higher_number_wins, 12)
            .unwrap(),
        Issue::open(old, fresh).entry(&exact_tie, 20).unwrap(),
        Issue::open(old, old).entry(&exact_tie, 20).unwrap(),
    ];
    for number in 100..600_u64 {
        ledger.push(Issue::open(old, fresh).entry(&noise, number).unwrap());
    }

    let findings = [open_beats_closed, newer_wins, higher_number_wins, exact_tie];
    let plan = sentinel::triage::plan(&findings, &ledger, &config, now());
    assert_eq!(plan.items().len(), findings.len());

    for item in plan.items() {
        let expected = sentinel::ledger::best(&ledger, item.finding.fingerprint()).unwrap();
        match item.finding.title() {
            "open-beats-closed" => {
                assert_eq!(expected.number(), 10);
                assert!(matches!(
                    item.decision,
                    sentinel::triage::Decision::Keep { entry } if entry.number() == 10
                ));
            },
            "newer-wins" => {
                assert_eq!(expected.number(), 5);
                assert_eq!(
                    item.decision,
                    sentinel::triage::Decision::Held(sentinel::triage::Hold::MutedByHuman {
                        repo: "acme/ops".to_owned(),
                        number: 5,
                    })
                );
            },
            "higher-number-wins" => {
                assert_eq!(expected.number(), 12);
                assert_eq!(
                    item.decision,
                    sentinel::triage::Decision::Held(sentinel::triage::Hold::MutedByHuman {
                        repo: "acme/ops".to_owned(),
                        number: 12,
                    })
                );
            },
            "exact-tie" => {
                assert_eq!(expected.updated_at(), old);
                assert!(matches!(
                    item.decision,
                    sentinel::triage::Decision::Comment { entry, .. }
                        if entry.number() == 20 && entry.updated_at() == old
                ));
            },
            other => panic!("unexpected finding {other}"),
        }
    }
}

#[test]
fn quiet_comments_once_when_absent_past_quiet_after_and_respects_close_and_failed_probes() {
    let config = sentinel::config::parse(
        r#"
[sentinel]
default_repo = "acme/ops"
quiet_after_hours = 12
close_on_quiet = true
max_comments_per_sweep = 1

[[alert_probe]]
name = "alerts"
"#,
    )
    .unwrap();
    let first = alert(&config, "first").unwrap();
    let second = alert(&config, "second").unwrap();
    let already_notified = alert(&config, "already-notified").unwrap();
    let recent = alert(&config, "recent").unwrap();

    let created = now() - time::Duration::days(3);
    let ledger = vec![
        Issue::open(created, now() - time::Duration::hours(2)).entry(&first, 1).unwrap(),
        Issue::open(created, now() - time::Duration::hours(2)).entry(&second, 2).unwrap(),
        Issue::open(created, now() - time::Duration::hours(2)).entry(&already_notified, 3).unwrap(),
        Issue::open(created, now() - time::Duration::hours(2)).entry(&recent, 4).unwrap(),
    ];
    let make_tracked = |finding: &sentinel::finding::Finding,
                        last_seen: time::OffsetDateTime,
                        quiet_notified_at: Option<time::OffsetDateTime>,
                        mute_reason: Option<&str>| {
        sentinel::triage::TrackedFinding {
            fingerprint: finding.fingerprint(),
            probe: finding.probe().clone(),
            subject: finding.subject().clone(),
            severity: finding.severity(),
            title: finding.title().to_owned(),
            last_seen,
            absent_sweeps: 3,
            quiet_notified_at,
            mute_reason: mute_reason.map(str::to_owned),
        }
    };
    let old = now() - time::Duration::hours(13);
    let tracked = vec![
        make_tracked(&first, old, None, None),
        make_tracked(&second, old, None, None),
        make_tracked(&already_notified, old, Some(now() - time::Duration::hours(1)), None),
        make_tracked(&recent, now() - time::Duration::hours(11), None, None),
    ];

    let plan = sentinel::triage::plan_with_history(&[], &tracked, &[], &ledger, &config, now());
    assert_eq!(plan.quiet_items().len(), 2);
    assert_eq!(plan.tally().quieted, 1);
    assert_eq!(plan.tally().held, 1);
    assert!(matches!(
        plan.quiet_items()[0].decision,
        sentinel::triage::QuietDecision::Quiet { close: true, .. }
    ));
    assert_eq!(
        plan.quiet_items()[1].decision,
        sentinel::triage::QuietDecision::Held(sentinel::triage::Hold::CommentBudget)
    );

    let failed = [first.probe().clone()];
    let skipped =
        sentinel::triage::plan_with_history(&[], &tracked, &failed, &ledger, &config, now());
    assert_eq!(skipped.quiet_items(), []);

    let comment = sentinel::render::quiet_comment(first.fingerprint(), old, true, now());
    assert!(comment.contains("Not seen for 13 hours"));
    assert!(comment.contains("Closing as completed"));
    let open_comment = sentinel::render::quiet_comment(first.fingerprint(), old, false, now());
    assert!(open_comment.contains("Close this issue as completed"));
}

#[test]
fn ledger_mute_holds_active_findings_and_skips_quiet() {
    let config = sentinel::config::parse(
        r#"
[sentinel]
default_repo = "acme/ops"
quiet_after_hours = 1

[[alert_probe]]
name = "alerts"
"#,
    )
    .unwrap();
    let active = alert(&config, "muted-active").unwrap();
    let absent = alert(&config, "muted-absent").unwrap();
    let created = now() - time::Duration::days(2);
    let ledger = vec![Issue::open(created, created).entry(&absent, 9).unwrap()];
    let tracked = vec![
        sentinel::triage::TrackedFinding {
            fingerprint: active.fingerprint(),
            probe: active.probe().clone(),
            subject: active.subject().clone(),
            severity: active.severity(),
            title: active.title().to_owned(),
            last_seen: now() - time::Duration::hours(2),
            absent_sweeps: 0,
            quiet_notified_at: None,
            mute_reason: Some("known noise".to_owned()),
        },
        sentinel::triage::TrackedFinding {
            fingerprint: absent.fingerprint(),
            probe: absent.probe().clone(),
            subject: absent.subject().clone(),
            severity: absent.severity(),
            title: absent.title().to_owned(),
            last_seen: now() - time::Duration::hours(2),
            absent_sweeps: 2,
            quiet_notified_at: None,
            mute_reason: Some("silenced by operator".to_owned()),
        },
    ];
    let plan = sentinel::triage::plan_with_history(
        std::slice::from_ref(&active),
        &tracked,
        &[],
        &ledger,
        &config,
        now(),
    );
    assert_eq!(plan.items().len(), 1);
    assert_eq!(
        plan.items()[0].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::MutedInLedger {
            reason: "known noise".to_owned(),
        })
    );
    assert_eq!(plan.quiet_items(), []);

    let encoded = serde_json::to_value(active.evidence()).unwrap();
    let decoded: sentinel::finding::Evidence = serde_json::from_value(encoded).unwrap();
    assert_eq!(&decoded, active.evidence());
}
