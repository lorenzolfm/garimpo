const AT: time::OffsetDateTime = time::macros::datetime!(2026-12-24 12:00 UTC);
const BASE: Option<&str> = Some("https://garimpo.test/");

fn item(number: i64, title: &str) -> features::inbox::item::Item {
    let grade = sentinel::grade::Grade::High;
    features::inbox::item::Item {
        id: features::inbox::item::ItemId::Insight(number.try_into().unwrap()),
        title: title.to_owned(),
        subject: None,
        probe: None,
        project: Some("elo".to_owned()),
        goal: features::inbox::item::Goal::Tests,
        state: features::inbox::item::State::Held,
        note: Some("today's suggestions are used up".to_owned()),
        grade,
        reason: "why.".to_owned(),
        ruled: sentinel::grade::Graded::new(grade, "why."),
        choice: None,
        weight: 0.0,
        started_at: AT,
        raised_at: AT,
        changed_at: AT,
        stopped_at: None,
        comebacks: 0,
        issue_url: None,
        pull_request_url: None,
        signal: None,
        repeats: None,
        fix: None,
    }
}

fn offer(option: usize, body: String) -> features::inbox::detail::Offer {
    let unrated = || features::inbox::detail::Rating { level: None, note: None };
    features::inbox::detail::Offer {
        option,
        title: format!("Way {option}"),
        summary: "It helps.".to_owned(),
        impact: unrated(),
        scope: unrated(),
        risk: unrated(),
        is_runbook: false,
        draft: features::brief::Draft { title: "Do it".to_owned(), body },
        checks: Vec::new(),
    }
}

fn detail() -> features::inbox::detail::Detail {
    features::inbox::detail::Detail {
        item: item(1, "Slow clippy"),
        goal: "Tests".to_owned(),
        wrong: "Clippy takes 9 minutes.".to_owned(),
        matters: Some("Each pull request waits for it.".to_owned()),
        no_recommendation: None,
        claims: Vec::new(),
        sources: Vec::new(),
        offers: vec![offer(0, "Look here.".to_owned())],
        recommended: 0,
        chosen: None,
        origin: features::inbox::detail::Origin::Model,
        start: features::inbox::detail::Start::Queued,
        plan: None,
        fix: None,
        chart: None,
        activity: String::new(),
        events: Vec::new(),
        is_hearted: false,
        can_unmute: false,
        same_problem: Vec::new(),
        covered_by: None,
    }
}

fn event(minute: i64) -> features::inbox::detail::Event {
    features::inbox::detail::Event {
        at: AT + time::Duration::minutes(minute),
        title: format!("Event {minute}"),
        text: None,
        points: Vec::new(),
        url: Some("/runs/12".to_owned()),
        actor: features::inbox::detail::Actor::Person(None),
    }
}

fn cut(
    part: &str,
    unit: &'static str,
    kept: usize,
    total: usize,
) -> crate::mcp::inbox::InboxCutOutput {
    crate::mcp::inbox::InboxCutOutput { part: part.to_owned(), unit, kept, total }
}

#[test]
fn every_state_of_the_page_can_be_asked_for_by_its_own_name() {
    let mut states = Vec::new();
    for raw in (1..=i32::MAX).filter(|raw| !matches!(raw, 1 | 4 | 7)) {
        let Ok(state) = crate::proto::InboxState::try_from(raw) else { break };
        states.push(state.as_str_name().trim_start_matches("INBOX_STATE_").to_lowercase());
    }
    let mut names = features::inbox::item::State::ALL.map(crate::mcp::inbox::state_name);
    names.sort_unstable();
    states.sort_unstable();
    assert_eq!(names[..], states[..]);
}

#[test]
fn a_state_chooses_its_tray_and_a_wrong_tray_is_refused() {
    let asked = |raw: serde_json::Value| {
        let arguments =
            crate::mcp::inbox::arguments(raw).unwrap_or_else(|_| panic!("the arguments parse"));
        crate::mcp::inbox::parse_list(&arguments)
    };
    let tray = |raw| asked(raw).map(|asked| asked.tray).ok();
    assert_eq!(tray(serde_json::json!({})), Some(features::inbox::item::Tray::NeedsYou));
    for state in features::inbox::item::State::ALL {
        let name = crate::mcp::inbox::state_name(state);
        assert_eq!(tray(serde_json::json!({ "state": name })), Some(state.tray()));
    }
    let both = serde_json::json!({ "state": "filed", "tray": "in_flight" });
    assert_eq!(tray(both), Some(features::inbox::item::Tray::InFlight));
    for (raw, message) in [
        (
            serde_json::json!({ "state": "filed", "tray": "done" }),
            "state filed is in the tray in_flight, not in done",
        ),
        (
            serde_json::json!({ "grade": "High" }),
            "grade must be one of: low, medium, high, critical",
        ),
        (serde_json::json!({ "limit": 51 }), "limit must be in 1..=50"),
    ] {
        let Err(crate::mcp::tools::ToolCallError::InvalidArguments(found)) = asked(raw) else {
            panic!("{message}");
        };
        assert_eq!(found, message);
    }
}

#[test]
fn both_results_start_with_the_notice() {
    let listed = features::inbox::Inbox {
        view: features::inbox::view::list(
            &features::inbox::view::rows(vec![item(1, "Slow clippy")]),
            &features::inbox::view::Listing {
                tray: features::inbox::item::Tray::NeedsYou,
                filter: features::inbox::view::Filter::default(),
                skip: 0,
                take: std::num::NonZeroUsize::MIN,
            },
        ),
        missing: Vec::new(),
        is_cut: false,
        paused: false,
        checks: Vec::new(),
    };
    let listed = crate::mcp::inbox::map_inbox(listed, features::inbox::item::Tray::NeedsYou, BASE);
    let found = crate::mcp::inbox::map_detail(detail(), BASE);
    for text in [
        crate::mcp::integrations::Output::of(&listed).text,
        crate::mcp::integrations::Output::of(&found).text,
    ] {
        let start = format!("{{\"notice\":\"{}\",", crate::mcp::inbox::NOTICE);
        assert!(text.starts_with(&start), "{text}");
    }
    assert!(crate::mcp::inbox::NOTICE.contains("each prompt too"));
    assert!(crate::mcp::inbox::NOTICE.contains("until a person approves it"));
}

#[test]
fn a_row_shows_the_problems_it_groups_up_to_a_limit() {
    let members: Vec<_> = (1..=30).map(|number| item(number, &"é".repeat(2_000))).collect();
    let row = features::inbox::view::Row {
        title: "30 services restarting".to_owned(),
        problems: 30,
        shares_cause: true,
        grade: sentinel::grade::Grade::Critical,
        reason: "why.".to_owned(),
        started_at: AT,
        members,
        fix: Some("Roll back the last deploy".to_owned()),
        note: None,
        is_event: false,
    };
    let shown = crate::mcp::inbox::map_row(row.clone(), BASE);
    assert_eq!((shown.item.title.as_str(), shown.item.grade), (row.title.as_str(), "critical"));
    assert_eq!(shown.item.url, "https://garimpo.test/inbox/insight/1");
    assert_eq!(
        (shown.problems_total, shown.problems.len()),
        (30, crate::mcp::inbox::MEMBERS_PER_ROW_MAX)
    );
    let title = &shown.problems[0].title;
    assert_eq!(*title, format!("{}…", "é".repeat(crate::mcp::inbox::SHORT_TEXT_BYTES_MAX / 2)));
    let copied = features::inbox::view::Row {
        problems: 1,
        members: row.members[..2].to_vec(),
        ..row.clone()
    };
    let shown = crate::mcp::inbox::map_row(copied, BASE);
    assert_eq!((shown.problems_total, shown.problems.len()), (1, 2), "a finding and its copy");
    let alone = features::inbox::view::Row {
        problems: 1,
        members: row.members[..1].to_vec(),
        title: "a".repeat(2_000),
        ..row
    };
    let shown = crate::mcp::inbox::map_row(alone, None);
    assert_eq!((shown.problems_total, shown.problems.len()), (1, 0));
    assert_eq!(
        shown.item.title,
        format!("{}…", "a".repeat(crate::mcp::inbox::SHORT_TEXT_BYTES_MAX))
    );
    assert_eq!(shown.item.url, "/inbox/insight/1");
}

#[test]
fn a_long_part_is_cut_at_its_limit_and_the_answer_says_so() {
    let whole = crate::mcp::inbox::map_detail(
        features::inbox::detail::Detail {
            offers: vec![offer(0, "é".repeat(crate::mcp::inbox::PROMPT_BYTES_MAX / 2))],
            events: (0..50).map(event).collect(),
            ..detail()
        },
        BASE,
    );
    assert_eq!(whole.cut, [], "what fits is never cut");
    assert_eq!(whole.solutions[0].prompt.text.len(), crate::mcp::inbox::PROMPT_BYTES_MAX);

    let source = |number: usize| features::inbox::detail::Source {
        id: format!("e{number}"),
        label: "Log".to_owned(),
        text: if number == 1 { "l".repeat(5_000) } else { "line".to_owned() },
        detail: (number == 1).then(|| "level=error".to_owned()),
        url: Some("/runs/12".to_owned()),
        at: None,
    };
    let long = features::inbox::detail::Detail {
        offers: vec![
            offer(0, "short".to_owned()),
            offer(1, format!("a{}", "é".repeat(crate::mcp::inbox::PROMPT_BYTES_MAX))),
        ],
        sources: (0..31).map(source).collect(),
        events: (0..60).map(event).collect(),
        recommended: 1,
        ..detail()
    };
    let shown = crate::mcp::inbox::map_detail(long, BASE);
    assert_eq!(
        shown.cut,
        [
            cut("solutions[1].prompt.text", "bytes", 32_767, 65_537),
            cut("evidence", "entries", 30, 31),
            cut("evidence[1].text", "bytes", 4_096, 5_000),
            cut("activity.events", "entries", 50, 60),
        ]
    );
    let recommended: Vec<_> = shown.solutions.iter().map(|found| found.recommended).collect();
    assert_eq!(recommended, [false, true]);
    assert!(shown.solutions[1].prompt.text.ends_with("é…"));
    assert_eq!(shown.evidence[0].url.as_deref(), Some("https://garimpo.test/runs/12"));
    assert_eq!(shown.activity.events[0].title, "Event 10", "the newest are kept");
    assert_eq!(shown.activity.events[49].title, "Event 59");
    assert!(shown.activity.events[0].by_person);
}

#[test]
fn each_cut_text_of_a_fix_is_named() {
    let long = || "w".repeat(5_000);
    let check = sentinel::check::Check {
        title: long(),
        role: sentinel::check::Role::Problem,
        place: sentinel::check::Place::Ledger,
        query: "findings".to_owned(),
        labels: Vec::new(),
        window_minutes: 60,
        comparison: sentinel::config::Comparison::Above,
        threshold: 0.0,
        before: None,
    };
    let unreadable = || features::fixes::view::Cell {
        reading: sentinel::check::Reading::Unreadable(long()),
        at: AT,
    };
    let fix = features::fixes::view::Fix {
        stage: features::fixes::view::Stage::Judged,
        plan: sentinel::check::Plan {
            checks: Vec::new(),
            watch_hours: 24,
            deploy: sentinel::check::Deploy::Merge,
            scope: None,
            notes: Vec::new(),
        },
        solution: None,
        started_at: AT,
        repository: None,
        issue_number: None,
        tried: vec![features::fixes::view::Tried {
            solution: Some(long()),
            verdict: sentinel::check::Verdict::NotFixed,
            reason: long(),
            at: AT,
        }],
        pull_request: None,
        pull_request_number: None,
        merged_at: None,
        deployed_at: None,
        version: None,
        next_look_at: None,
        is_asked: false,
        stuck: None,
        decided: None,
        rows: vec![features::fixes::view::Row {
            check,
            at_start: Some(unreadable()),
            before_deploy: Some(unreadable()),
            readings: vec![("After 1 hour", unreadable())],
            verdict: None,
        }],
        roll_back: None,
        comment: None,
        can_reopen: false,
    };
    let fixed = features::inbox::detail::Detail { fix: Some(fix), ..detail() };
    let shown = crate::mcp::inbox::map_detail(fixed, BASE);
    assert_eq!(
        shown.cut,
        [
            cut("fix.results[0].title", "bytes", 1_024, 5_000),
            cut("fix.results[0].at_start.problem", "bytes", 1_024, 5_000),
            cut("fix.results[0].before_deploy.problem", "bytes", 1_024, 5_000),
            cut("fix.results[0].readings[0].problem", "bytes", 1_024, 5_000),
            cut("fix.tried_before[0].solution", "bytes", 1_024, 5_000),
            cut("fix.tried_before[0].reason", "bytes", 4_096, 5_000),
        ]
    );
}

#[test]
fn an_item_that_stopped_gives_the_note_that_the_page_shows_in_place_of_its_prompts() {
    let starts = |fixed_text: Option<&str>| features::inbox::detail::Detail {
        start: features::inbox::detail::Start::Ready(Box::new(features::inbox::detail::Ready {
            verb: features::sentinel::filing::Verb::Quiet { closes: true },
            repository: "acme/elo".to_owned(),
            issue_number: Some(7),
            labels: Vec::new(),
            ending: String::new(),
            digest: None,
            fixed_text: fixed_text.map(str::to_owned),
            warning: None,
        })),
        ..detail()
    };
    let shown = crate::mcp::inbox::map_detail(starts(Some("It stopped.")), BASE);
    assert_eq!(shown.stopped_note.as_deref(), Some("It stopped."));
    let shown = crate::mcp::inbox::map_detail(starts(None), BASE);
    assert_eq!(shown.stopped_note, None);
    let shown = crate::mcp::inbox::map_detail(detail(), BASE);
    assert_eq!(shown.stopped_note, None);
}

#[test]
fn an_item_without_solutions_says_so_and_gives_the_evidence_prompt() {
    let evidence = features::inbox::detail::Detail {
        origin: features::inbox::detail::Origin::Evidence,
        no_recommendation: Some("Look first at the log.".to_owned()),
        ..detail()
    };
    let shown = crate::mcp::inbox::map_detail(evidence, BASE);
    assert_eq!((shown.solutions.len(), shown.solutions_from), (0, "evidence"));
    let why = shown.no_solutions.unwrap();
    assert!(why.starts_with("Look first at the log. evidence_prompt is its evidence"), "{why}");
    assert_eq!(shown.evidence_prompt.unwrap().text, "Look here.");
    let shown = crate::mcp::inbox::map_detail(detail(), BASE);
    assert_eq!((shown.solutions.len(), shown.no_solutions), (1, None));
    assert!(shown.evidence_prompt.is_none());
    assert_eq!(shown.what_is_wrong, "Clippy takes 9 minutes.");
    assert_eq!(shown.why_it_matters.as_deref(), Some("Each pull request waits for it."));
    let unexplained = features::inbox::detail::Detail { matters: None, ..detail() };
    assert_eq!(crate::mcp::inbox::map_detail(unexplained, BASE).why_it_matters, None);
}

#[test]
fn the_runbook_of_an_alert_is_a_solution_that_says_where_it_is_from() {
    let steps =
        features::inbox::detail::Offer { is_runbook: true, ..offer(0, "Restart it.".to_owned()) };
    let runbook = features::inbox::detail::Detail {
        origin: features::inbox::detail::Origin::Runbook,
        offers: vec![steps, offer(1, "Raise the limit.".to_owned())],
        ..detail()
    };
    let shown = crate::mcp::inbox::map_detail(runbook, BASE);
    assert_eq!((shown.solutions_from, shown.no_solutions), ("runbook", None));
    let marks: Vec<_> =
        shown.solutions.iter().map(|shown| (shown.recommended, shown.from_runbook)).collect();
    assert_eq!(marks, [(true, true), (false, false)]);
    assert!(shown.evidence_prompt.is_none());
}
