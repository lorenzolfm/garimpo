const OWN: &str = "sentinel-bot";

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn config(
    per_day: u32,
    per_hour: u32,
) -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(&format!(
        r#"
[sentinel]
default_repo = "acme/ops"
max_suggestions_per_day = {per_day}
max_suggestions_per_hour = {per_hour}
max_suggestions_per_repo_per_day = 200
max_suggestions_per_repo_per_hour = 50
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
            "muted in Sentinel's settings: noisy",
        ),
        (
            sentinel::triage::Hold::MutedByHuman { repo: "acme/ops".to_owned(), number: 7 },
            "muted: acme/ops#7 was closed as not planned",
        ),
        (
            sentinel::triage::Hold::BelowSeverity,
            "its severity is below the lowest that Sentinel suggests",
        ),
        (sentinel::triage::Hold::WrongRepository, "its issue is outside the project's repository"),
        (sentinel::triage::Hold::Snoozed { until: now() }, "snoozed until 2026-12-13 00:40 UTC"),
        (sentinel::triage::Hold::HourBudget, "this hour's suggestions are used up"),
        (sentinel::triage::Hold::DayBudget, "today's suggestions are used up"),
        (
            sentinel::triage::Hold::RepoHourBudget { repo: "acme/ops".to_owned() },
            "this hour's suggestions for acme/ops are used up",
        ),
        (
            sentinel::triage::Hold::RepoDayBudget { repo: "acme/ops".to_owned() },
            "today's suggestions for acme/ops are used up",
        ),
        (sentinel::triage::Hold::NoGithub, "Sentinel isn't set up here, so it can't file issues"),
        (
            sentinel::triage::Hold::MutedByChange { change: "mute web".to_owned() },
            "muted by a change someone accepted: mute web",
        ),
        (sentinel::triage::Hold::MutedInLedger { reason: "known".to_owned() }, "muted: known"),
    ];
    for (hold, text) in cases {
        assert_eq!(hold.to_string(), text);
        let muted = match hold {
            sentinel::triage::Hold::Muted { .. }
            | sentinel::triage::Hold::MutedByChange { .. }
            | sentinel::triage::Hold::MutedInLedger { .. }
            | sentinel::triage::Hold::MutedByHuman { .. } => true,
            sentinel::triage::Hold::Snoozed { .. }
            | sentinel::triage::Hold::WrongRepository
            | sentinel::triage::Hold::BelowSeverity
            | sentinel::triage::Hold::HourBudget
            | sentinel::triage::Hold::DayBudget
            | sentinel::triage::Hold::RepoHourBudget { .. }
            | sentinel::triage::Hold::RepoDayBudget { .. }
            | sentinel::triage::Hold::NoGithub => false,
        };
        assert_eq!(sentinel::triage::Hold::says_muted(text), muted, "{text}");
    }
}

#[test]
fn each_decision_names_its_verb_and_only_open_comment_and_reopen_are_suggestions() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let route = config.route_for(finding.subject());
    let entry = Issue::open(now(), now()).entry(&finding, 1).unwrap();
    let cases = [
        (
            sentinel::triage::Decision::Open { route },
            "open",
            Some(sentinel::triage::SuggestionKind::Open),
        ),
        (
            sentinel::triage::Decision::Comment { entry: &entry, route },
            "comment",
            Some(sentinel::triage::SuggestionKind::Comment),
        ),
        (
            sentinel::triage::Decision::Reopen { entry: &entry, route },
            "reopen",
            Some(sentinel::triage::SuggestionKind::Reopen),
        ),
        (sentinel::triage::Decision::Keep { entry: &entry }, "keep", None),
        (sentinel::triage::Decision::Held(sentinel::triage::Hold::DayBudget), "hold", None),
    ];
    for (decision, verb, suggestion) in cases {
        assert_eq!(decision.verb(), verb);
        assert_eq!(decision.suggestion(), suggestion, "{verb}");
    }
}

fn suggested(repo: &str, at: time::OffsetDateTime) -> sentinel::budget::Suggested {
    let repo = sentinel::config::Repo::parse(repo).unwrap_or_else(|error| unreachable!("{error}"));
    let urgency = sentinel::budget::Urgency::Normal;
    sentinel::budget::Suggested { repo, at, urgency, withdrawn: false }
}

fn withdrawn(repo: &str, at: time::OffsetDateTime) -> sentinel::budget::Suggested {
    sentinel::budget::Suggested { withdrawn: true, ..suggested(repo, at) }
}

fn closing_note(repo: &str, at: time::OffsetDateTime) -> sentinel::budget::Suggested {
    let urgency = sentinel::budget::Urgency::Stopped;
    sentinel::budget::Suggested { urgency, ..suggested(repo, at) }
}

fn critical(repo: &str, at: time::OffsetDateTime) -> sentinel::budget::Suggested {
    let urgency = sentinel::budget::Urgency::Critical;
    sentinel::budget::Suggested { urgency, ..suggested(repo, at) }
}

#[test]
fn the_budget_counts_suggestions_of_the_last_hour_and_day_and_of_each_repository() {
    let second = time::Duration::SECOND;
    let limits = sentinel::budget::Limits {
        per_hour: 3,
        per_day: 5,
        per_repo_per_hour: 2,
        per_repo_per_day: 3,
    };
    let spend = |budget: &mut sentinel::budget::Budget, repo: &sentinel::config::Repo| {
        budget.try_spend(repo, sentinel::budget::Urgency::Normal)
    };
    let made = [
        suggested("acme/ops", now() - time::Duration::DAY),
        suggested("Acme/Ops", now() - time::Duration::DAY + second),
        suggested("acme/ops", now() - time::Duration::HOUR),
        suggested("acme/web", now() - time::Duration::HOUR + second),
    ];
    let mut budget = sentinel::budget::Budget::new(limits, &made, now());
    assert_eq!((budget.hour_used(), budget.day_used()), (1, 3));
    let ops = sentinel::config::Repo::parse("acme/ops").unwrap();
    let web = sentinel::config::Repo::parse("acme/web").unwrap();
    let docs = sentinel::config::Repo::parse("acme/docs").unwrap();
    assert_eq!(spend(&mut budget, &web), Ok(()));
    assert_eq!(
        spend(&mut budget, &web),
        Err(sentinel::triage::Hold::RepoHourBudget { repo: "acme/web".to_owned() })
    );
    assert_eq!(spend(&mut budget, &ops), Ok(()));
    assert_eq!(spend(&mut budget, &docs), Err(sentinel::triage::Hold::DayBudget));

    let roomy = sentinel::budget::Limits { per_day: 50, ..limits };
    let mut budget = sentinel::budget::Budget::new(roomy, &made, now());
    assert_eq!(spend(&mut budget, &ops), Ok(()));
    assert_eq!(
        spend(&mut budget, &ops),
        Err(sentinel::triage::Hold::RepoDayBudget { repo: "acme/ops".to_owned() })
    );
    assert_eq!(spend(&mut budget, &docs), Ok(()));
    assert_eq!(spend(&mut budget, &docs), Err(sentinel::triage::Hold::HourBudget));
}

#[test]
fn a_critical_suggestion_is_checked_only_against_critical_ones_with_the_same_limits() {
    let limits = sentinel::budget::Limits {
        per_hour: 2,
        per_day: 3,
        per_repo_per_hour: 2,
        per_repo_per_day: 3,
    };
    let (urgent, normal) = (sentinel::budget::Urgency::Critical, sentinel::budget::Urgency::Normal);
    let ops = sentinel::config::Repo::parse("acme/ops").unwrap();
    let hour_ago = now() - time::Duration::HOUR;

    let spent = [suggested("acme/ops", now()), suggested("acme/ops", now())];
    let mut budget = sentinel::budget::Budget::new(limits, &spent, now());
    let full = Err(sentinel::triage::Hold::HourBudget);
    assert_eq!(budget.try_spend(&ops, normal), full);
    assert_eq!(budget.try_spend(&ops, urgent), Ok(()));
    assert_eq!(budget.try_spend(&ops, urgent), Ok(()));
    assert_eq!(budget.try_spend(&ops, urgent), full);
    assert_eq!((budget.hour_used(), budget.critical_hour_used()), (4, 2));

    let spent = [
        critical("acme/ops", hour_ago),
        critical("acme/ops", hour_ago),
        critical("acme/ops", now() - time::Duration::DAY),
    ];
    let mut budget = sentinel::budget::Budget::new(limits, &spent, now());
    assert_eq!((budget.day_used(), budget.critical_day_used()), (2, 2));
    assert_eq!(budget.try_spend(&ops, normal), Ok(()));
    let full = Err(sentinel::triage::Hold::DayBudget);
    assert_eq!(budget.try_spend(&ops, normal), full);
    assert_eq!(budget.try_spend(&ops, urgent), Ok(()));
    assert_eq!(budget.try_spend(&ops, urgent), full);
}

#[test]
fn a_withdrawn_suggestion_gives_its_place_in_the_day_back_and_keeps_the_one_in_the_hour() {
    let limits = sentinel::budget::Limits {
        per_hour: 2,
        per_day: 2,
        per_repo_per_hour: 1,
        per_repo_per_day: 1,
    };
    let normal = sentinel::budget::Urgency::Normal;
    let ops = sentinel::config::Repo::parse("acme/ops").unwrap();
    let web = sentinel::config::Repo::parse("acme/web").unwrap();
    let earlier = now() - time::Duration::hours(2);

    let spent = [suggested("acme/ops", earlier), suggested("acme/web", earlier)];
    let mut budget = sentinel::budget::Budget::new(limits, &spent, now());
    assert_eq!(budget.try_spend(&ops, normal), Err(sentinel::triage::Hold::DayBudget));

    let spent = [withdrawn("acme/ops", earlier), suggested("acme/web", earlier)];
    let mut budget = sentinel::budget::Budget::new(limits, &spent, now());
    assert_eq!((budget.hour_used(), budget.day_used()), (0, 1));
    assert_eq!(
        budget.try_spend(&web, normal),
        Err(sentinel::triage::Hold::RepoDayBudget { repo: "acme/web".to_owned() })
    );
    assert_eq!(budget.try_spend(&ops, normal), Ok(()));

    let comes_and_goes = [withdrawn("acme/ops", now())];
    let mut budget = sentinel::budget::Budget::new(limits, &comes_and_goes, now());
    assert_eq!((budget.hour_used(), budget.day_used()), (1, 0));
    assert_eq!(
        budget.try_spend(&ops, normal),
        Err(sentinel::triage::Hold::RepoHourBudget { repo: "acme/ops".to_owned() })
    );
    assert_eq!(budget.try_spend(&web, normal), Ok(()));
    let docs = sentinel::config::Repo::parse("acme/docs").unwrap();
    assert_eq!(budget.try_spend(&docs, normal), Err(sentinel::triage::Hold::HourBudget));
}

#[test]
fn a_note_that_a_finding_stopped_never_takes_a_place_from_one_that_is_happening() {
    let limits = sentinel::budget::Limits {
        per_hour: 2,
        per_day: 2,
        per_repo_per_hour: 2,
        per_repo_per_day: 2,
    };
    let (normal, stopped) = (sentinel::budget::Urgency::Normal, sentinel::budget::Urgency::Stopped);
    let ops = sentinel::config::Repo::parse("acme/ops").unwrap();
    let notes = [closing_note("acme/ops", now()), closing_note("acme/ops", now())];
    let mut budget = sentinel::budget::Budget::new(limits, &notes, now());
    let full = Err(sentinel::triage::Hold::DayBudget);
    assert_eq!(budget.try_spend(&ops, stopped), full);
    assert_eq!(budget.try_spend(&ops, normal), Ok(()));
    assert_eq!(budget.try_spend(&ops, normal), Ok(()));
    assert_eq!(budget.try_spend(&ops, normal), full);

    let spent = [suggested("acme/ops", now()), suggested("acme/ops", now())];
    let mut budget = sentinel::budget::Budget::new(limits, &spent, now());
    assert_eq!(budget.try_spend(&ops, stopped), full);
}

#[test]
fn a_held_finding_gets_the_place_of_a_suggestion_that_was_withdrawn() {
    let config = config(1, 5).unwrap();
    let held = [alert(&config, "disk-full").unwrap()];
    let decide = |suggested: &[sentinel::budget::Suggested]| {
        let history = sentinel::triage::History { suggested, ..Default::default() };
        let plan = sentinel::triage::plan_with_history(&held, history, &[], &config, now());
        plan.items()[0].decision.verb()
    };
    let earlier = now() - time::Duration::hours(2);
    assert_eq!(decide(&[suggested("acme/ops", earlier)]), "hold");
    assert_eq!(decide(&[withdrawn("acme/ops", earlier)]), "open");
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
fn comments_past_the_hour_budget_are_held() {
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
        sentinel::triage::Decision::Held(sentinel::triage::Hold::HourBudget)
    );
    assert_eq!(plan.tally().commented, 2);
}

fn tracked(
    finding: &sentinel::finding::Finding,
    last_seen: time::OffsetDateTime,
) -> sentinel::triage::TrackedFinding {
    sentinel::triage::TrackedFinding {
        fingerprint: finding.fingerprint(),
        probe: finding.probe().clone(),
        subject: finding.subject().clone(),
        severity: finding.severity(),
        title: finding.title().to_owned(),
        last_seen,
        absent_sweeps: 3,
        quiet_notified_at: None,
        mute_reason: None,
        snoozed_until: None,
        waiting: None,
        past: sentinel::grade::Past::default(),
    }
}

fn chosen(grade: sentinel::grade::Grade) -> sentinel::grade::Past {
    let choice = sentinel::grade::Choice { grade, ruled_then: sentinel::grade::Grade::Critical };
    sentinel::grade::Past { choice: Some(choice), ..Default::default() }
}

#[test]
fn the_highest_grade_gets_the_budget_first_and_critical_passes_a_spent_day() {
    let config = config(1, 1).unwrap();
    let grades = [
        ("low", sentinel::grade::Grade::Low),
        ("high", sentinel::grade::Grade::High),
        ("critical", sentinel::grade::Grade::Critical),
        ("medium", sentinel::grade::Grade::Medium),
    ];
    let found = grades.map(|(name, _)| alert(&config, name).unwrap());
    let history: Vec<_> = found
        .iter()
        .zip(grades)
        .map(|(finding, (_, grade))| sentinel::triage::TrackedFinding {
            past: chosen(grade),
            ..tracked(finding, now())
        })
        .collect();
    let decide = |made: &[sentinel::budget::Suggested]| {
        let history =
            sentinel::triage::History { tracked: &history, suggested: made, unswept_probes: &[] };
        sentinel::triage::plan_with_history(&found, history, &[], &config, now())
            .items()
            .iter()
            .map(|item| {
                (item.finding.alert().unwrap().alertname().to_owned(), item.decision.verb())
            })
            .collect::<Vec<_>>()
    };
    let order = |verbs: [&'static str; 4]| {
        ["critical", "high", "medium", "low"].map(str::to_owned).into_iter().zip(verbs).collect()
    };
    let nothing_made: Vec<_> = order(["open", "hold", "hold", "hold"]);
    assert_eq!(decide(&[]), nothing_made);
    let day_spent: Vec<_> = order(["open", "hold", "hold", "hold"]);
    assert_eq!(decide(&[suggested("acme/ops", now())]), day_spent);
    let critical_spent: Vec<_> = order(["hold", "hold", "hold", "hold"]);
    assert_eq!(decide(&[critical("acme/ops", now())]), critical_spent);
}

#[test]
fn a_waiting_suggestion_spends_no_budget_and_new_ones_stop_at_the_day_budget() {
    let config = config(3, 5).unwrap();
    let found = [
        alert(&config, "new-a").unwrap(),
        alert(&config, "new-b").unwrap(),
        alert(&config, "waits").unwrap(),
    ];
    let history = [sentinel::triage::TrackedFinding {
        waiting: Some(sentinel::triage::SuggestionKind::Open),
        ..tracked(&found[2], now())
    }];
    let made = [suggested("acme/ops", now()), suggested("acme/ops", now())];
    let plan = sentinel::triage::plan_with_history(
        &found,
        sentinel::triage::History { tracked: &history, suggested: &made, unswept_probes: &[] },
        &[],
        &config,
        now(),
    );
    assert_eq!(plan.suggested_last_day(), 2);
    let tally = plan.tally();
    assert_eq!((tally.opened, tally.held, tally.waiting), (1, 1, 1));
    for item in plan.items() {
        let waits = item.finding.alert().unwrap().alertname() == "waits";
        assert_eq!(item.waiting, waits);
        if waits {
            assert_eq!(item.decision.verb(), "open");
        }
    }
}

#[test]
fn a_snooze_holds_a_finding_and_its_quiet_until_it_ends() {
    let config = config(10, 5).unwrap();
    let active = alert(&config, "active").unwrap();
    let absent = alert(&config, "absent").unwrap();
    let created = now() - time::Duration::days(3);
    let ledger = [Issue::open(created, now()).entry(&absent, 1).unwrap()];
    let decide = |until: time::OffsetDateTime| {
        let history = [&active, &absent].map(|finding| sentinel::triage::TrackedFinding {
            snoozed_until: Some(until),
            ..tracked(finding, now() - time::Duration::days(2))
        });
        let plan = sentinel::triage::plan_with_history(
            std::slice::from_ref(&active),
            sentinel::triage::History { tracked: &history, ..Default::default() },
            &ledger,
            &config,
            now(),
        );
        (plan.items()[0].decision.verb(), plan.quiet_items().len())
    };
    assert_eq!(decide(now() + time::Duration::SECOND), ("hold", 0));
    assert_eq!(decide(now()), ("open", 1));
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
    let disk = plan.items().iter().find(|item| item.finding.title() == "Disk full").unwrap();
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
        match item.finding.alert().unwrap().alertname() {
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
max_suggestions_per_hour = 1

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
            quiet_notified_at,
            mute_reason: mute_reason.map(str::to_owned),
            ..tracked(finding, last_seen)
        }
    };
    let old = now() - time::Duration::hours(13);
    let history = vec![
        make_tracked(&first, old, None, None),
        make_tracked(&second, old, None, None),
        make_tracked(&already_notified, old, Some(now() - time::Duration::hours(1)), None),
        make_tracked(&recent, now() - time::Duration::hours(11), None, None),
    ];

    let plan = sentinel::triage::plan_with_history(
        &[],
        sentinel::triage::History { tracked: &history, ..Default::default() },
        &ledger,
        &config,
        now(),
    );
    assert_eq!(plan.quiet_items().len(), 2);
    assert_eq!(plan.tally().quieted, 1);
    assert_eq!(plan.tally().held, 1);
    assert!(matches!(
        plan.quiet_items()[0].decision,
        sentinel::triage::QuietDecision::Quiet { close: true, .. }
    ));
    assert_eq!(
        plan.quiet_items()[1].decision,
        sentinel::triage::QuietDecision::Held(sentinel::triage::Hold::HourBudget)
    );

    let failed = [first.probe().clone()];
    let skipped = sentinel::triage::plan_with_history(
        &[],
        sentinel::triage::History { tracked: &history, unswept_probes: &failed, suggested: &[] },
        &ledger,
        &config,
        now(),
    );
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
    let seen = now() - time::Duration::hours(2);
    let history = vec![
        sentinel::triage::TrackedFinding {
            mute_reason: Some("known noise".to_owned()),
            ..tracked(&active, seen)
        },
        sentinel::triage::TrackedFinding {
            mute_reason: Some("silenced by operator".to_owned()),
            ..tracked(&absent, seen)
        },
    ];
    let plan = sentinel::triage::plan_with_history(
        std::slice::from_ref(&active),
        sentinel::triage::History { tracked: &history, ..Default::default() },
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
