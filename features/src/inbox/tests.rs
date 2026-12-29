const NOW: time::OffsetDateTime = time::macros::datetime!(2026-12-24 12:00 UTC);

fn ago(minutes: i64) -> time::OffsetDateTime {
    NOW - time::Duration::minutes(minutes)
}

fn plain(
    id: crate::inbox::item::ItemId,
    grade: sentinel::grade::Grade,
    state: crate::inbox::item::State,
) -> crate::inbox::item::Item {
    let goal = match id {
        crate::inbox::item::ItemId::Finding(_) => crate::inbox::item::Goal::Reliability,
        crate::inbox::item::ItemId::Insight(_) => crate::inbox::item::Goal::Delivery,
        crate::inbox::item::ItemId::Suggestion(_) => crate::inbox::item::Goal::Loop {
            name: "Tests".to_owned(),
            public_id: "0198b2f0-0000-7000-8000-000000000001".parse().unwrap(),
        },
    };
    crate::inbox::item::Item {
        id,
        title: "a title".to_owned(),
        subject: None,
        probe: None,
        project: None,
        goal,
        state,
        note: None,
        grade,
        reason: "why.".to_owned(),
        ruled: sentinel::grade::Graded::new(grade, "why."),
        choice: None,
        weight: 0.0,
        started_at: ago(60),
        raised_at: ago(60),
        changed_at: ago(60),
        stopped_at: None,
        comebacks: 0,
        issue_url: None,
        pull_request_url: None,
        signal: None,
        repeats: None,
        fix: None,
    }
}

fn fingerprint(number: u8) -> database::types::sentinel::SentinelFingerprint {
    format!("{number:016x}").parse().unwrap()
}

fn finding(
    number: u8,
    grade: sentinel::grade::Grade,
    state: crate::inbox::item::State,
) -> crate::inbox::item::Item {
    plain(crate::inbox::item::ItemId::Finding(fingerprint(number)), grade, state)
}

fn insight(
    number: i64,
    grade: sentinel::grade::Grade,
    state: crate::inbox::item::State,
) -> crate::inbox::item::Item {
    plain(crate::inbox::item::ItemId::Insight(number.try_into().unwrap()), grade, state)
}

fn suggestion(
    number: u8,
    grade: sentinel::grade::Grade,
    state: crate::inbox::item::State,
) -> crate::inbox::item::Item {
    let id = format!("0198b2f0-0000-7000-8000-{number:012}").parse().unwrap();
    plain(crate::inbox::item::ItemId::Suggestion(id), grade, state)
}

fn restarting(number: u8, subject: &str, minutes: i64) -> crate::inbox::item::Item {
    let evidence = serde_json::json!({
        "kind": "metric", "datasource_uid": "mimir", "query": "restarts", "value": 3.0,
        "comparison": ">", "threshold": 1.0, "labels": [],
    });
    let signal = crate::inbox::item::Signal {
        finding: sentinel::finding::Finding::from_parts(
            sentinel::fingerprint::Fingerprint::parse(&format!("{number:016x}")).unwrap(),
            sentinel::config::ProbeName::parse("container-restarts").unwrap(),
            sentinel::finding::ProbeKind::Metric,
            sentinel::finding::Subject::from_label(Some(subject)),
            sentinel::finding::Severity::Warning,
            "restarted 3 times",
            None,
            serde_json::from_value(evidence).unwrap(),
        ),
        started_at: ago(minutes),
        active_since: ago(minutes),
        is_now: true,
        filed_in: None,
    };
    crate::inbox::item::Item {
        title: format!("{subject} restarted 3 times"),
        subject: Some(subject.to_owned()),
        started_at: ago(minutes),
        signal: Some(signal),
        ..finding(number, sentinel::grade::Grade::High, crate::inbox::item::State::Suggested)
    }
}

fn query(tray: crate::inbox::item::Tray) -> crate::inbox::view::Query {
    crate::inbox::view::Query {
        tray,
        filter: crate::inbox::view::Filter::default(),
        grouping: crate::inbox::view::Grouping::Goal,
        group: None,
        skip: 0,
    }
}

fn ids(rows: &[crate::inbox::view::Row]) -> Vec<crate::inbox::item::ItemId> {
    rows.iter().map(|row| row.head().id.clone()).collect()
}

#[test]
fn the_three_kinds_are_ranked_together() {
    let critical = sentinel::grade::Grade::Critical;
    let high = sentinel::grade::Grade::High;
    let medium = sentinel::grade::Grade::Medium;
    let suggested = crate::inbox::item::State::Suggested;
    let wanted = vec![
        insight(1, critical, crate::inbox::item::State::Held),
        suggestion(1, high, crate::inbox::item::State::ReadyForReview),
        crate::inbox::item::Item { started_at: ago(90), ..finding(1, high, suggested) },
        finding(2, high, suggested),
        finding(3, high, suggested),
        crate::inbox::item::Item { weight: 9.0, ..insight(2, high, suggested) },
        crate::inbox::item::Item {
            weight: 1.0,
            started_at: ago(900),
            ..insight(3, high, suggested)
        },
        crate::inbox::item::Item { weight: 9.0, ..suggestion(2, high, suggested) },
        finding(4, high, crate::inbox::item::State::Held),
        suggestion(3, high, crate::inbox::item::State::Reflect),
        finding(5, medium, suggested),
    ];
    let ordered: Vec<_> = wanted.iter().map(|item| item.id.clone()).collect();
    for turn in 0..wanted.len() {
        let mut items = wanted.clone();
        items.rotate_left(turn);
        assert_eq!(ids(&crate::inbox::view::rows(items)), ordered, "{turn}");
    }
}

#[test]
fn what_is_done_shows_the_latest_first() {
    let critical = sentinel::grade::Grade::Critical;
    let low = sentinel::grade::Grade::Low;
    let rows = crate::inbox::view::rows(vec![
        crate::inbox::item::Item {
            changed_at: ago(9),
            ..finding(1, critical, crate::inbox::item::State::Closed)
        },
        crate::inbox::item::Item {
            changed_at: ago(1),
            ..insight(1, low, crate::inbox::item::State::Dismissed)
        },
        crate::inbox::item::Item {
            changed_at: ago(5),
            ..suggestion(1, low, crate::inbox::item::State::Resolved)
        },
    ]);
    let kinds: Vec<_> = rows.iter().map(|row| row.head().id.kind()).collect();
    assert_eq!(
        kinds,
        [
            crate::inbox::item::Kind::Insight,
            crate::inbox::item::Kind::Suggestion,
            crate::inbox::item::Kind::Finding
        ]
    );
    assert_eq!(crate::inbox::view::act_now(&rows), Vec::<&crate::inbox::view::Row>::new());
}

#[test]
fn what_is_done_comes_last_when_its_grades_and_times_disagree() {
    let items: Vec<_> = (1..=60_u8)
        .map(|number| {
            let (grade, state) = match number % 3 {
                0 => (sentinel::grade::Grade::Critical, crate::inbox::item::State::Closed),
                1 => (sentinel::grade::Grade::Medium, crate::inbox::item::State::Suggested),
                _ => (sentinel::grade::Grade::Low, crate::inbox::item::State::Dismissed),
            };
            crate::inbox::item::Item {
                changed_at: ago(i64::from(number) * 37 % 61),
                ..finding(number, grade, state)
            }
        })
        .collect();
    let (open, mut done): (Vec<_>, Vec<_>) =
        items.iter().partition(|item| item.state == crate::inbox::item::State::Suggested);
    done.sort_by_key(|item| std::cmp::Reverse(item.changed_at));
    let wanted: Vec<_> = open.into_iter().chain(done).map(|item| item.id.clone()).collect();
    assert_eq!(ids(&crate::inbox::view::rows(items.clone())), wanted);
}

#[test]
fn what_stopped_on_its_own_in_the_last_day_is_listed_beside_what_needs_you() {
    let high = sentinel::grade::Grade::High;
    let stopped = |number, minutes| crate::inbox::item::Item {
        title: format!("finding {number}"),
        stopped_at: Some(ago(minutes)),
        ..finding(number, high, crate::inbox::item::State::Stopped)
    };
    let day = 24 * 60;
    let rows = crate::inbox::view::rows(vec![
        stopped(1, 300),
        stopped(2, 90),
        stopped(3, day),
        stopped(4, day - 1),
        insight(1, high, crate::inbox::item::State::Stopped),
        crate::inbox::item::Item {
            stopped_at: Some(ago(90)),
            ..finding(5, high, crate::inbox::item::State::Filed)
        },
        finding(6, high, crate::inbox::item::State::Suggested),
    ]);
    let mut asked = query(crate::inbox::item::Tray::NeedsYou);
    let listed = |asked: &crate::inbox::view::Query| {
        let shown = crate::inbox::view::view(&rows, asked, NOW);
        assert_eq!(usize::try_from(shown.stopped_total).unwrap(), shown.stopped.len());
        shown.stopped.into_iter().map(|row| row.title).collect::<Vec<_>>()
    };
    assert_eq!(listed(&asked), ["finding 2", "finding 1", "finding 4"]);
    asked.filter.search = "finding 1".to_owned();
    assert_eq!(listed(&asked), ["finding 1"]);
    asked.group = Some("reliability".to_owned());
    assert_eq!(listed(&asked), [""; 0], "one group shows only its own rows");
    assert_eq!(listed(&query(crate::inbox::item::Tray::Done)), [""; 0], "Done has them already");
}

#[test]
fn critical_rows_are_pinned_oldest_first_and_no_filter_hides_them() {
    let critical = sentinel::grade::Grade::Critical;
    let high = sentinel::grade::Grade::High;
    let rows = crate::inbox::view::rows(vec![
        finding(1, critical, crate::inbox::item::State::Suggested),
        crate::inbox::item::Item {
            started_at: ago(500),
            ..finding(2, critical, crate::inbox::item::State::Filed)
        },
        finding(3, critical, crate::inbox::item::State::Snoozed),
        finding(4, high, crate::inbox::item::State::Suggested),
    ]);
    let mut asked = query(crate::inbox::item::Tray::NeedsYou);
    let shown = crate::inbox::view::view(&rows, &asked, NOW);
    assert_eq!((shown.act_now.len(), shown.act_now_total), (2, 2));
    assert_eq!(shown.act_now[0].started_at, ago(500));
    assert_eq!(shown.counts.map(|(_, count)| count), [2, 1, 1, 0]);
    assert_eq!(shown.cards.len(), 1);
    assert_eq!(shown.cards[0].rows_total, 1, "a pinned row isn't repeated");
    asked.filter.search = "nothing has this".to_owned();
    let filtered = crate::inbox::view::view(&rows, &asked, NOW);
    assert_eq!((filtered.act_now.len(), filtered.cards.len()), (2, 0));
    assert_eq!(filtered.counts.map(|(_, count)| count), [0; 4]);
}

#[test]
fn findings_with_one_cause_are_one_row_that_takes_the_highest_grade() {
    let mut items =
        vec![restarting(1, "api", 20), restarting(2, "web", 15), restarting(3, "db", 10)];
    items[1].grade = sentinel::grade::Grade::Critical;
    let rows = crate::inbox::view::rows(items.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "3 programs restarted at the same time: api, web and db");
    assert_eq!(rows[0].fix, None);
    assert!(rows[0].is_event);
    assert!(rows[0].note.as_ref().unwrap().contains("Look first at what they share"));
    assert!(rows[0].shares_cause);
    assert_eq!(rows[0].grade, sentinel::grade::Grade::Critical);
    assert_eq!(rows[0].started_at, ago(20));
    assert_eq!(rows[0].members.len(), 3);
    items[2].state = crate::inbox::item::State::Snoozed;
    assert_eq!(crate::inbox::view::rows(items.clone()).len(), 3, "another tray isn't merged");
    items[2].state = crate::inbox::item::State::Suggested;
    items[2].signal.as_mut().unwrap().is_now = false;
    assert_eq!(crate::inbox::view::rows(items).len(), 1, "they still restarted together");
}

fn runner_job(
    number: u8,
    state: crate::inbox::item::State,
    minutes: i64,
) -> crate::inbox::item::Item {
    let subject = format!("gh-jit-{number}");
    let mut job = restarting(number, &subject, minutes);
    let signal = job.signal.as_mut().unwrap();
    signal.is_now = state != crate::inbox::item::State::Stopped;
    let stopped_at = (!signal.is_now).then(|| ago(minutes - 30));
    crate::inbox::item::Item { state, stopped_at, ..job }
}

#[test]
fn runner_jobs_that_stopped_are_one_row_with_the_time_of_the_last_one() {
    let stopped = crate::inbox::item::State::Stopped;
    let jobs: Vec<_> =
        (1..=5).map(|number| runner_job(number, stopped, i64::from(number) * 100)).collect();
    let rows = crate::inbox::view::rows(jobs.clone());
    assert_eq!((rows.len(), rows[0].problems), (1, 5));
    assert_eq!(rows[0].title, "5 runner jobs restarting");
    let shown = crate::inbox::view::view(&rows, &query(crate::inbox::item::Tray::NeedsYou), NOW);
    assert_eq!((shown.stopped.len(), shown.stopped_total), (1, 5));
    let old: Vec<_> = jobs
        .into_iter()
        .map(|job| crate::inbox::item::Item {
            state: crate::inbox::item::State::Closed,
            stopped_at: None,
            ..job
        })
        .collect();
    assert_eq!(crate::inbox::view::rows(old).len(), 5, "what a person closed stays apart");
}

#[test]
fn a_problem_that_repeats_on_one_service_is_one_row_that_counts_its_repeats() {
    let held = |number: u8, subject: &str, minutes: i64| {
        let mut item = restarting(number, subject, minutes);
        item.signal.as_mut().unwrap().is_now = false;
        crate::inbox::item::Item { state: crate::inbox::item::State::Held, ..item }
    };
    let rows = crate::inbox::view::rows(vec![
        restarting(1, "api", 20),
        held(2, "api", 3_000),
        held(3, "api", 9_000),
        held(4, "web", 3_000),
    ]);
    assert_eq!(rows.len(), 2);
    let api = rows.iter().find(|row| row.problems == 3).unwrap();
    assert!(api.shares_cause);
    assert_eq!(api.title, "api restarted again and again");
    assert_eq!(api.started_at, ago(9_000));
    assert_eq!(api.fix.as_deref(), Some("Correct the setting or the code that stops api"));
}

#[test]
fn a_row_takes_the_fix_of_its_finding_and_a_better_one_replaces_it() {
    let waiting = crate::inbox::item::Item {
        fix: Some("Roll back api".to_owned()),
        ..restarting(1, "api", 20)
    };
    let started = crate::inbox::item::Item {
        fix: Some("Look at the insight".to_owned()),
        ..copy(1, 1, crate::inbox::item::State::Filed)
    };
    let mut rows = crate::inbox::view::rows(vec![waiting.clone(), started.clone()]);
    assert_eq!(rows[0].head().id, started.id);
    assert_eq!(rows[0].fix.as_deref(), Some("Roll back api"));
    let better = [(waiting.id, "Raise the limit of api".to_owned())].into_iter().collect();
    rows[0].recommend(&better);
    assert_eq!(rows[0].fix.as_deref(), Some("Raise the limit of api"));
}

fn copy(number: i64, finding: u8, state: crate::inbox::item::State) -> crate::inbox::item::Item {
    let is_filed = !matches!(
        state,
        crate::inbox::item::State::Suggested | crate::inbox::item::State::Dismissed
    );
    crate::inbox::item::Item {
        title: "Resolve metric regression: a title".to_owned(),
        repeats: Some(fingerprint(finding)),
        issue_url: is_filed.then(|| "https://github.com/acme/web/issues/1".to_owned()),
        pull_request_url: is_filed.then(|| "https://github.com/acme/web/pull/2".to_owned()),
        ..insight(number, sentinel::grade::Grade::Low, state)
    }
}

#[test]
fn a_finding_and_its_started_copy_are_one_problem_in_flight() {
    let high = sentinel::grade::Grade::High;
    let choice =
        sentinel::grade::Choice { grade: sentinel::grade::Grade::Medium, ruled_then: high };
    let waiting = crate::inbox::item::Item {
        choice: Some(choice),
        ..finding(1, high, crate::inbox::item::State::Suggested)
    };
    let started = copy(1, 1, crate::inbox::item::State::Filed);
    for items in [vec![waiting.clone(), started.clone()], vec![started.clone(), waiting.clone()]] {
        let rows = crate::inbox::view::rows(items);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].problems, rows[0].members.len()), (1, 2));
        assert_eq!(rows[0].tray(), crate::inbox::item::Tray::InFlight);
        assert_eq!((rows[0].title.as_str(), rows[0].grade), ("a title", choice.grade));
        assert_eq!(rows[0].head().id, started.id, "the started item leads");
        assert!(rows[0].members.iter().all(|item| item.choice == Some(choice)));
        assert_eq!(rows[0].members[1].issue_url, started.issue_url);
        assert_eq!(rows[0].members[1].pull_request_url, started.pull_request_url);
        let shown =
            crate::inbox::view::view(&rows, &query(crate::inbox::item::Tray::InFlight), NOW);
        assert_eq!(shown.counts.map(|(_, count)| count), [0, 1, 0, 0]);
    }
}

#[test]
fn a_finished_copy_stays_in_done_while_its_finding_waits_again() {
    let high = sentinel::grade::Grade::High;
    for ended in [crate::inbox::item::State::Resolved, crate::inbox::item::State::Dismissed] {
        let rows = crate::inbox::view::rows(vec![
            finding(1, high, crate::inbox::item::State::Suggested),
            copy(1, 1, ended),
            copy(2, 1, ended),
        ]);
        let trays: Vec<_> = rows.iter().map(|row| (row.tray(), row.problems)).collect();
        assert_eq!(
            trays,
            [(crate::inbox::item::Tray::NeedsYou, 1), (crate::inbox::item::Tray::Done, 1)]
        );
        assert_eq!(rows[1].members.len(), 2, "two old copies are one problem");
        assert!(rows.iter().all(|row| row.grade == high));
    }
    let muted = crate::inbox::view::rows(vec![
        finding(1, high, crate::inbox::item::State::Muted),
        copy(1, 1, crate::inbox::item::State::Resolved),
    ]);
    assert_eq!((muted.len(), muted[0].problems), (1, 1));
}

#[test]
fn a_copy_whose_fix_failed_keeps_its_problem_in_needs_you_and_raises_it() {
    let rows = crate::inbox::view::rows(vec![
        finding(1, sentinel::grade::Grade::Medium, crate::inbox::item::State::Suggested),
        copy(1, 1, crate::inbox::item::State::NotFixed),
    ]);
    assert_eq!((rows.len(), rows[0].problems), (1, 1));
    assert_eq!(rows[0].tray(), crate::inbox::item::Tray::NeedsYou);
    assert_eq!(rows[0].grade, sentinel::grade::Grade::High);
    assert!(rows[0].reason.starts_with("A fix was tried and didn't work."));
}

#[test]
fn two_copies_whose_fixes_failed_hold_the_finding_but_not_each_other() {
    let waiting = finding(1, sentinel::grade::Grade::High, crate::inbox::item::State::Suggested);
    let failed = [1, 2].map(|number| copy(number, 1, crate::inbox::item::State::NotFixed));
    let blocks = crate::inbox::problem::is_under_way;
    assert!(blocks(&failed[0], Some(&waiting)));
    assert!(!blocks(&failed[0], Some(&failed[1])));
    assert!(!blocks(&failed[1], Some(&failed[0])));
    assert!(!blocks(&waiting, Some(&failed[0])));
    let in_flight = copy(2, 1, crate::inbox::item::State::Filed);
    assert!(blocks(&in_flight, Some(&failed[0])));
    assert!(blocks(&in_flight, Some(&waiting)));
}

#[test]
fn four_services_with_old_copies_count_as_four_everywhere() {
    let mut items: Vec<_> = (1..=4)
        .flat_map(|number| {
            let subject = format!("service-{number}");
            let failing = crate::inbox::item::Item {
                grade: sentinel::grade::Grade::Critical,
                ruled: sentinel::grade::Graded::new(sentinel::grade::Grade::Critical, "why."),
                raised_at: NOW,
                ..restarting(number, &subject, 20)
            };
            let not_fixed = crate::inbox::item::Item {
                raised_at: ago(60 * 24),
                ..copy(number.into(), number, crate::inbox::item::State::NotFixed)
            };
            [failing, not_fixed]
        })
        .collect();
    let rows = crate::inbox::view::rows(items.clone());
    assert_eq!((rows.len(), rows[0].problems, rows[0].members.len()), (1, 4, 8));
    assert_eq!(rows[0].title, "4 programs restarted at the same time");
    let asked = query(crate::inbox::item::Tray::NeedsYou);
    let shown = crate::inbox::view::view(&rows, &asked, NOW);
    assert_eq!((shown.act_now.len(), shown.act_now_total), (1, 4));
    assert_eq!(shown.counts.map(|(_, count)| count), [4, 0, 0, 0]);
    assert_eq!(crate::inbox::view::count_problems(crate::inbox::view::act_now(&rows)), 4);

    for item in &mut items {
        item.grade = sentinel::grade::Grade::High;
        item.ruled = sentinel::grade::Graded::new(sentinel::grade::Grade::High, "why.");
        if item.repeats.is_some() {
            item.state = crate::inbox::item::State::Filed;
        }
    }
    let rows = crate::inbox::view::rows(items);
    let shown = crate::inbox::view::view(&rows, &query(crate::inbox::item::Tray::InFlight), NOW);
    assert_eq!((shown.cards.len(), shown.cards[0].rows_total), (1, 1));
    assert_eq!((shown.cards[0].suggested, shown.cards[0].in_progress), (0, 4));
    assert_eq!(shown.cards[0].new_by_day[crate::inbox::view::DAYS - 2..], [4, 0]);
}

#[test]
fn a_persons_grade_wins_until_the_item_gets_worse() {
    let low = sentinel::grade::Grade::Low;
    let medium = sentinel::grade::Grade::Medium;
    let high = sentinel::grade::Grade::High;
    let critical = sentinel::grade::Grade::Critical;
    for (chosen, then, now, wanted, reason) in [
        (low, high, high, low, "Someone graded it Low. By the rules it's High."),
        (low, high, medium, low, "Someone graded it Low. By the rules it's Medium."),
        (low, high, critical, critical, "why. It got worse after someone graded it Low."),
        (critical, medium, high, critical, "Someone graded it Critical. By the rules it's High."),
        (high, high, high, high, "why."),
    ] {
        let choice = sentinel::grade::Choice { grade: chosen, ruled_then: then };
        let graded = choice.apply(&sentinel::grade::Graded::new(now, "why."));
        assert_eq!((graded.grade, graded.reason.as_str()), (wanted, reason));
    }
}

#[test]
fn filters_look_at_every_member_and_every_word() {
    let mut items =
        vec![restarting(1, "api", 20), restarting(2, "web", 15), restarting(3, "db", 10)];
    items[0].project = Some("elo".to_owned());
    items[1].project = Some("lune".to_owned());
    items.push(suggestion(1, sentinel::grade::Grade::Low, crate::inbox::item::State::Suggested));
    let rows = crate::inbox::view::rows(items);
    let count = |change: &dyn Fn(&mut crate::inbox::view::Filter)| {
        let mut asked = query(crate::inbox::item::Tray::NeedsYou);
        change(&mut asked.filter);
        crate::inbox::view::view(&rows, &asked, NOW).counts[0].1
    };
    assert_eq!(count(&|_| {}), 4);
    assert_eq!(count(&|filter| filter.search = "WEB programs".to_owned()), 3);
    assert_eq!(count(&|filter| filter.search = "web missing".to_owned()), 0);
    assert_eq!(count(&|filter| filter.search = "tests".to_owned()), 1, "the loop's name");
    assert_eq!(count(&|filter| filter.project = Some("lune".to_owned())), 3);
    assert_eq!(count(&|filter| filter.kind = Some(crate::inbox::item::Kind::Suggestion)), 1);
    assert_eq!(count(&|filter| filter.kind = Some(crate::inbox::item::Kind::Insight)), 0);
    assert_eq!(count(&|filter| filter.grade = Some(sentinel::grade::Grade::High)), 3);
    assert_eq!(count(&|filter| filter.state = Some(crate::inbox::item::State::Held)), 0);
}

#[test]
fn rows_are_in_one_card_by_goal_or_by_project() {
    let low = sentinel::grade::Grade::Low;
    let of = |project: &str, mut item: crate::inbox::item::Item| {
        item.project = Some(project.to_owned());
        item
    };
    let mut items = vec![
        of("elo", restarting(1, "api", 20)),
        of("lune", restarting(2, "web", 15)),
        of("lune", restarting(3, "db", 10)),
        of("elo", suggestion(1, low, crate::inbox::item::State::Suggested)),
        of("elo", insight(1, low, crate::inbox::item::State::Measuring)),
        of("elo", insight(2, low, crate::inbox::item::State::Suggested)),
        finding(9, low, crate::inbox::item::State::Held),
    ];
    items[4].raised_at = ago(60 * 24 * 13);
    items[5].raised_at = ago(60 * 24 * 14);
    let rows = crate::inbox::view::rows(items);
    let mut asked = query(crate::inbox::item::Tray::NeedsYou);
    let keys = |asked: &crate::inbox::view::Query| {
        let cards = crate::inbox::view::view(&rows, asked, NOW).cards;
        cards.iter().map(|card| (card.group.key(), card.rows_total)).collect::<Vec<_>>()
    };
    let tests = "loop:0198b2f0-0000-7000-8000-000000000001".to_owned();
    let goals = [("reliability".to_owned(), 2), ("delivery".to_owned(), 1), (tests, 1)];
    assert_eq!(keys(&asked), goals);
    let delivery = &crate::inbox::view::view(&rows, &asked, NOW).cards[1];
    assert_eq!((delivery.suggested, delivery.in_progress, delivery.ready_for_review), (1, 1, 0));
    assert_eq!(delivery.new_by_day, [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    asked.grouping = crate::inbox::view::Grouping::Project;
    let several = (crate::inbox::view::SEVERAL_PROJECTS.to_owned(), 1);
    let none = (crate::inbox::view::NO_PROJECT.to_owned(), 1);
    assert_eq!(keys(&asked), [("project:elo".to_owned(), 2), several, none]);
    asked.tray = crate::inbox::item::Tray::Snoozed;
    assert_eq!(keys(&asked), []);
}

#[test]
fn a_card_shows_three_rows_and_an_open_group_shows_every_page() {
    let low = sentinel::grade::Grade::Low;
    let rows: Vec<_> = crate::inbox::view::rows(
        (1..=230).map(|id| insight(id, low, crate::inbox::item::State::Suggested)).collect(),
    );
    let mut asked = query(crate::inbox::item::Tray::NeedsYou);
    let card = &crate::inbox::view::view(&rows, &asked, NOW).cards[0];
    assert_eq!((card.rows.len(), card.rows_total), (crate::inbox::view::ROWS_PER_CARD, 230));
    asked.group = Some("delivery".to_owned());
    let mut seen = Vec::new();
    for skip in (0..230).step_by(crate::inbox::view::ROWS_PER_PAGE) {
        asked.skip = skip;
        seen.extend(ids(&crate::inbox::view::view(&rows, &asked, NOW).cards[0].rows));
    }
    assert_eq!(seen, ids(&rows));
    asked.skip = 1_000;
    assert_eq!(crate::inbox::view::view(&rows, &asked, NOW).cards[0].rows, []);
    asked.group = Some("gone".to_owned());
    assert_eq!(crate::inbox::view::view(&rows, &asked, NOW).cards, []);
}

#[test]
fn one_failed_source_is_named_and_three_are_an_error() {
    let found = database::Found::Exactly(0);
    let failed = || Err(database::Error::RowCount { expected: 1..=1, found });
    let earlier = NOW - time::Duration::seconds(1);
    let loaded =
        |items, is_cut, read_at| Ok(crate::inbox::sources::Loaded { items, is_cut, read_at });
    let items = vec![insight(1, sentinel::grade::Grade::Low, crate::inbox::item::State::Suggested)];
    let everything = crate::inbox::put_together([
        (crate::inbox::item::Kind::Finding, failed()),
        (crate::inbox::item::Kind::Insight, loaded(items, true, NOW)),
        (crate::inbox::item::Kind::Suggestion, loaded(vec![], false, earlier)),
    ])
    .unwrap();
    assert_eq!(everything.items.len(), 1);
    assert_eq!(everything.missing, [crate::inbox::item::Kind::Finding]);
    assert!(everything.is_cut);
    assert_eq!(everything.read_at, NOW);
    let nothing = crate::inbox::put_together([
        (crate::inbox::item::Kind::Finding, failed()),
        (crate::inbox::item::Kind::Insight, failed()),
        (crate::inbox::item::Kind::Suggestion, failed()),
    ]);
    assert!(nothing.is_err());
}

fn mixed() -> Vec<crate::inbox::view::Row> {
    let mut items = vec![
        restarting(1, "api", 20),
        restarting(2, "web", 15),
        restarting(3, "db", 10),
        finding(30, sentinel::grade::Grade::Critical, crate::inbox::item::State::Held),
        finding(31, sentinel::grade::Grade::Critical, crate::inbox::item::State::Snoozed),
        crate::inbox::item::Item {
            repeats: Some(fingerprint(32)),
            ..insight(32, sentinel::grade::Grade::Low, crate::inbox::item::State::Suggested)
        },
        finding(32, sentinel::grade::Grade::Medium, crate::inbox::item::State::Suggested),
    ];
    for (number, state) in crate::inbox::item::State::ALL.into_iter().enumerate() {
        let grade = sentinel::grade::Grade::ALL[number % 3];
        let number = u8::try_from(number).unwrap();
        let project = ["elo", "lune"][usize::from(number % 2)].to_owned();
        for item in [
            finding(100 + number, grade, state),
            insight(i64::from(100 + number), grade, state),
            suggestion(100 + number, grade, state),
        ] {
            items.push(crate::inbox::item::Item { project: Some(project.clone()), ..item });
        }
    }
    crate::inbox::view::rows(items)
}

fn filters() -> Vec<crate::inbox::view::Filter> {
    let all = crate::inbox::view::Filter::default;
    let mut filters = vec![
        all(),
        crate::inbox::view::Filter { project: Some("lune".to_owned()), ..all() },
        crate::inbox::view::Filter {
            project: Some("elo".to_owned()),
            kind: Some(crate::inbox::item::Kind::Finding),
            grade: Some(sentinel::grade::Grade::Low),
            ..all()
        },
        crate::inbox::view::Filter { project: Some("nothing".to_owned()), ..all() },
    ];
    filters.extend(
        crate::inbox::item::Kind::ALL
            .map(|kind| crate::inbox::view::Filter { kind: Some(kind), ..all() }),
    );
    filters.extend(
        sentinel::grade::Grade::ALL
            .map(|grade| crate::inbox::view::Filter { grade: Some(grade), ..all() }),
    );
    filters.extend(
        crate::inbox::item::State::ALL
            .map(|state| crate::inbox::view::Filter { state: Some(state), ..all() }),
    );
    filters
}

#[test]
fn a_listing_has_the_rows_the_order_the_groups_and_the_counts_of_the_page() {
    let rows = mixed();
    for (filter, tray) in filters()
        .into_iter()
        .flat_map(|filter| crate::inbox::item::Tray::ALL.map(|tray| (filter.clone(), tray)))
    {
        let asked = crate::inbox::view::Query { filter: filter.clone(), ..query(tray) };
        let page = crate::inbox::view::view(&rows, &asked, NOW);
        let mut wanted = Vec::new();
        for card in &page.cards {
            let key = Some(card.group.key());
            let mut open = crate::inbox::view::Query { group: key, ..asked.clone() };
            loop {
                let shown = crate::inbox::view::view(&rows, &open, NOW).cards.remove(0).rows;
                if shown.is_empty() {
                    break;
                }
                open.skip += shown.len();
                wanted.extend(shown.into_iter().map(|row| (card.group.clone(), row)));
            }
        }
        let mut listing = crate::inbox::view::Listing {
            tray,
            filter: filter.clone(),
            skip: 0,
            take: std::num::NonZeroUsize::new(4).unwrap(),
        };
        let mut found = Vec::new();
        loop {
            let listed = crate::inbox::view::list(&rows, &listing);
            assert_eq!(listed.counts, page.counts);
            assert_eq!(listed.act_now_total, page.act_now_total);
            let pinned = if listing.skip == 0 { &page.act_now[..] } else { &[] };
            assert_eq!(listed.act_now, pinned, "only the first page repeats them");
            let groups: Vec<_> = page
                .cards
                .iter()
                .map(|card| crate::inbox::view::ListedGroup {
                    group: card.group.clone(),
                    suggested: card.suggested,
                    in_progress: card.in_progress,
                    ready_for_review: card.ready_for_review,
                    held: card.held,
                    rows_total: card.rows_total,
                })
                .collect();
            assert_eq!(listed.groups, groups);
            assert!(listed.rows.len() <= 4);
            found.extend(listed.rows);
            let Some(next) = listed.next_skip else { break };
            assert_eq!(next, found.len());
            listing.skip = next;
        }
        assert_eq!(found, wanted, "{filter:?} in {tray:?}");
        listing.skip = usize::MAX;
        let after = crate::inbox::view::list(&rows, &listing);
        assert_eq!((after.rows.len(), after.next_skip), (0, None));
    }
}

#[test]
fn an_id_is_read_from_its_own_text_and_only_as_its_own_kind() {
    let suggested = crate::inbox::item::State::Suggested;
    let low = sentinel::grade::Grade::Low;
    let ids = [
        finding(1, low, suggested).id,
        insight(2, low, suggested).id,
        suggestion(3, low, suggested).id,
    ];
    let paths = [
        "/inbox/finding/0000000000000001",
        "/inbox/insight/2",
        "/inbox/suggestion/0198b2f0-0000-7000-8000-000000000003",
    ];
    for (id, path) in ids.iter().zip(paths) {
        assert_eq!(id.path(), path);
        assert_eq!(crate::inbox::item::ItemId::parse(id.kind(), &id.text()).as_ref(), Some(id));
    }
    for (kind, raw) in [
        (crate::inbox::item::Kind::Finding, "2"),
        (crate::inbox::item::Kind::Insight, "0"),
        (crate::inbox::item::Kind::Insight, "-2"),
        (crate::inbox::item::Kind::Insight, "0000000000000001x"),
        (crate::inbox::item::Kind::Suggestion, "0000000000000001"),
        (crate::inbox::item::Kind::Suggestion, ""),
    ] {
        assert_eq!(crate::inbox::item::ItemId::parse(kind, raw), None, "{raw}");
    }
}

#[test]
fn summary_counts_trays_act_now_and_pending_by_kind_including_held() {
    let items = vec![
        finding(1, sentinel::grade::Grade::Critical, crate::inbox::item::State::Suggested),
        finding(2, sentinel::grade::Grade::Medium, crate::inbox::item::State::Held),
        finding(3, sentinel::grade::Grade::Low, crate::inbox::item::State::Filed),
        insight(4, sentinel::grade::Grade::High, crate::inbox::item::State::Suggested),
        suggestion(5, sentinel::grade::Grade::Medium, crate::inbox::item::State::ReadyForReview),
        finding(6, sentinel::grade::Grade::Low, crate::inbox::item::State::Snoozed),
        finding(7, sentinel::grade::Grade::Low, crate::inbox::item::State::Resolved),
    ];
    let rows = crate::inbox::view::rows(items);
    let summary = crate::inbox::view::summary(&rows);
    assert_eq!(summary.act_now, 1);
    assert_eq!(summary.needs_you, 4);
    assert_eq!(summary.in_flight, 1);
    assert_eq!(summary.snoozed, 1);
    assert_eq!(summary.done, 1);
    assert_eq!(summary.findings, 2);
    assert_eq!(summary.insights, 1);
    assert_eq!(summary.suggestions, 1);

    let view = crate::inbox::view::view(
        &rows,
        &crate::inbox::view::Query {
            tray: crate::inbox::item::Tray::NeedsYou,
            filter: crate::inbox::view::Filter::default(),
            grouping: crate::inbox::view::Grouping::Goal,
            group: None,
            skip: 0,
        },
        NOW,
    );
    let reliability = view
        .cards
        .iter()
        .find(|card| {
            card.group == crate::inbox::view::Group::Goal(crate::inbox::item::Goal::Reliability)
        })
        .unwrap();
    assert_eq!(reliability.suggested, 1);
    assert_eq!(reliability.held, 1);
}

#[test]
fn count_act_now_matches_full_view_across_trays_and_clusters() {
    let critical = sentinel::grade::Grade::Critical;
    let high = sentinel::grade::Grade::High;

    let mut cluster_needs_you =
        vec![restarting(1, "api", 20), restarting(2, "web", 15), restarting(3, "db", 10)];
    cluster_needs_you[1].grade = critical;
    cluster_needs_you[1].ruled = sentinel::grade::Graded::new(critical, "why.");

    let mut cluster_in_flight = vec![
        crate::inbox::item::Item {
            state: crate::inbox::item::State::Filed,
            ..restarting(4, "auth", 25)
        },
        crate::inbox::item::Item {
            state: crate::inbox::item::State::Verifying,
            ..restarting(5, "jobs", 20)
        },
        crate::inbox::item::Item {
            state: crate::inbox::item::State::Filing,
            ..restarting(6, "mail", 15)
        },
    ];
    cluster_in_flight[0].grade = critical;
    cluster_in_flight[0].ruled = sentinel::grade::Graded::new(critical, "why.");

    let mut cluster_done = vec![
        runner_job(7, crate::inbox::item::State::Stopped, 100),
        runner_job(8, crate::inbox::item::State::Stopped, 200),
        runner_job(9, crate::inbox::item::State::Stopped, 300),
    ];
    cluster_done[0].grade = critical;
    cluster_done[0].ruled = sentinel::grade::Graded::new(critical, "why.");

    let mut items = Vec::new();
    items.extend(cluster_needs_you);
    items.extend(cluster_in_flight);
    items.extend(cluster_done);
    items.extend([
        finding(20, critical, crate::inbox::item::State::Snoozed),
        finding(21, critical, crate::inbox::item::State::Closed),
        finding(22, high, crate::inbox::item::State::Suggested),
        copy(22, 22, crate::inbox::item::State::NotFixed),
        finding(23, critical, crate::inbox::item::State::Muted),
        copy(23, 23, crate::inbox::item::State::Filed),
        insight(24, critical, crate::inbox::item::State::Suggested),
        insight(25, critical, crate::inbox::item::State::Dismissed),
        suggestion(26, critical, crate::inbox::item::State::InProgress),
        suggestion(27, critical, crate::inbox::item::State::Resolved),
    ]);

    let full_rows = crate::inbox::view::rows(items.clone());
    let expected = crate::inbox::view::count_problems(crate::inbox::view::act_now(&full_rows));
    let actual = crate::inbox::view::count_act_now(items);
    assert_eq!(actual, expected);
    assert_eq!(actual, 10);

    let mut mixed_items = Vec::new();
    for (number, state) in crate::inbox::item::State::ALL.into_iter().enumerate() {
        let grade = sentinel::grade::Grade::ALL[number % 4];
        let number = u8::try_from(number).unwrap();
        mixed_items.push(finding(100 + number, grade, state));
        mixed_items.push(insight(i64::from(100 + number), grade, state));
        mixed_items.push(suggestion(100 + number, grade, state));
    }
    let mixed_rows = crate::inbox::view::rows(mixed_items.clone());
    assert_eq!(
        crate::inbox::view::count_act_now(mixed_items),
        crate::inbox::view::count_problems(crate::inbox::view::act_now(&mixed_rows)),
    );
}

#[test]
fn summary_of_matches_full_view_across_trays_and_clusters() {
    let critical = sentinel::grade::Grade::Critical;
    let high = sentinel::grade::Grade::High;

    let mut cluster_needs_you =
        vec![restarting(1, "api", 20), restarting(2, "web", 15), restarting(3, "db", 10)];
    cluster_needs_you[1].grade = critical;
    cluster_needs_you[1].ruled = sentinel::grade::Graded::new(critical, "why.");

    let mut cluster_done = vec![
        runner_job(7, crate::inbox::item::State::Stopped, 100),
        runner_job(8, crate::inbox::item::State::Stopped, 200),
        runner_job(9, crate::inbox::item::State::Stopped, 300),
    ];
    cluster_done[0].grade = critical;
    cluster_done[0].ruled = sentinel::grade::Graded::new(critical, "why.");

    let mut items = Vec::new();
    items.extend(cluster_needs_you);
    items.extend(cluster_done);
    items.extend([
        finding(20, critical, crate::inbox::item::State::Snoozed),
        finding(21, critical, crate::inbox::item::State::Closed),
        finding(22, high, crate::inbox::item::State::Suggested),
        copy(22, 22, crate::inbox::item::State::NotFixed),
        finding(23, critical, crate::inbox::item::State::Muted),
        copy(23, 23, crate::inbox::item::State::Filed),
        insight(24, critical, crate::inbox::item::State::Suggested),
        suggestion(26, critical, crate::inbox::item::State::InProgress),
    ]);
    for (number, state) in crate::inbox::item::State::ALL.into_iter().enumerate() {
        let grade = sentinel::grade::Grade::ALL[number % 4];
        let number = u8::try_from(number).unwrap();
        items.push(finding(100 + number, grade, state));
        items.push(insight(i64::from(100 + number), grade, state));
        items.push(suggestion(100 + number, grade, state));
    }

    let full_rows = crate::inbox::view::rows(items.clone());
    assert_eq!(crate::inbox::view::summary_of(items), crate::inbox::view::summary(&full_rows));
}

#[cfg(test)]
mod database_tests {
    async fn seed_shop_and_loop(pool: &database::Pool, client: &tokio_postgres::Client) {
        let project = database::queries::ci_projects::UpsertProjectInput {
            slug: "shop".try_into().unwrap(),
            github_owner: "acme".try_into().unwrap(),
            github_repo: "shop".try_into().unwrap(),
            github_repo_id: 42.try_into().unwrap(),
            installation_id: 7.try_into().unwrap(),
            create_only: false,
            default_branch: None,
            visibility: database::types::ProjectVisibility::Private,
            mode: None,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            config_override_toml: None,
            cache_name: None,
            enabled: true,
        };
        let outcome = crate::ci_projects::upsert_project(pool, &project).await.unwrap();
        assert!(matches!(
            outcome,
            database::queries::ci_projects::UpsertProjectOutcome::Upserted(_)
        ));
        client
            .batch_execute(
                "INSERT INTO loops (public_id, project_id, name, objective, cadence, reads_runs,
                 reads_job_logs, reads_tests, reads_signals, reads_insights, runs_per_week_max,
                 tokens_per_week_max, tour_json, created_at, updated_at)
             SELECT '0198b2f0-0000-7000-8000-000000000001'::uuid, id, 'Reliability',
                 'Keep it green.', 'weekly', true, true, false, false, true, 5, 1000000, '[]',
                 now(), now()
               FROM projects WHERE slug = 'shop';
             INSERT INTO analyses (public_id, project_id, kind, trigger, loop_id, state, attempts,
                 input_tokens, output_tokens, requested_at, tour_json)
             SELECT '0198b2f0-0000-7000-8000-000000000002'::uuid, project_id, 'suggest', 'cadence',
                 id, 'queued', 0, 0, 0, now(), '[]'
               FROM loops WHERE name = 'Reliability';",
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn count_act_now_matches_full_inbox_load_on_database() {
        let test_database = database::testing::test_database().await;
        let connections = std::num::NonZeroU16::new(4).unwrap();
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        seed_shop_and_loop(&pool, &client).await;

        let restarts_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"restarts","#,
            r#""value":3.0,"comparison":">","threshold":1.0,"labels":[]}"#,
        );
        let critical_restarts_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"restarts","#,
            r#""value":6.0,"comparison":">","threshold":1.0,"labels":[]}"#,
        );
        let err_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"errors","#,
            r#""value":9.0,"comparison":">","threshold":5.0,"labels":[]}"#,
        );
        let watch_plan = r#"{"checks":[]}"#;

        client
            .batch_execute(&format!(
                "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity, title,
                 state, issue_repo, issue_number, issue_url, issue_created_at, issue_updated_at,
                 mute_reason, evidence_json, first_seen, last_seen, absent_sweeps, updated_at,
                 snoozed_until, active_since, stopped, came_back_at)
             VALUES
             ('0000000000000001', 'container-restarts', 'metric', 'api', 'critical',
              'api restarted', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{critical_restarts_json}'::jsonb, now() - interval '2 hours',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '20 minutes',
              false, ARRAY[]::timestamptz[]),
             ('0000000000000002', 'container-restarts', 'metric', 'web', 'warning',
              'web restarted', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{restarts_json}'::jsonb, now() - interval '2 hours',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '15 minutes',
              false, ARRAY[]::timestamptz[]),
             ('0000000000000003', 'container-restarts', 'metric', 'db', 'warning',
              'db restarted', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{restarts_json}'::jsonb, now() - interval '2 hours',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '10 minutes',
              false, ARRAY[]::timestamptz[]),
             ('0000000000000004', 'errors', 'metric', 'snoozed-svc', 'critical',
              'snoozed errors', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{err_json}'::jsonb, now() - interval '2 hours', now() - interval '5 minutes', 0,
              now(), now() + interval '2 hours', now() - interval '1 hour', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000005', 'errors', 'metric', 'comeback-svc', 'critical',
              'comeback errors', 'closed_completed', 'acme/shop', 105,
              'https://github.com/acme/shop/issues/105', now() - interval '5 days',
              now() - interval '4 days', NULL, '{err_json}'::jsonb, now() - interval '5 days',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '2 hours', true,
              ARRAY[now() - interval '2 days', now() - interval '1 day']),
             ('0000000000000006', 'errors', 'metric', 'done-svc', 'critical',
              'done errors', 'closed_completed', 'acme/shop', 106,
              'https://github.com/acme/shop/issues/106', now() - interval '5 days',
              now() - interval '4 days', NULL, '{err_json}'::jsonb, now() - interval '5 days',
              now() - interval '1 day', 0, now(), NULL, now() - interval '2 days', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000007', 'errors', 'metric', 'watched-svc', 'warning',
              'watched errors', 'closed_completed', 'acme/shop', 107,
              'https://github.com/acme/shop/issues/107', now() - interval '3 days',
              now() - interval '2 days', NULL, '{err_json}'::jsonb, now() - interval '3 days',
              now() - interval '1 hour', 0, now(), NULL, now() - interval '2 days', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000008', 'container-restarts', 'metric', 'muted-svc', 'critical',
              'muted restarts', 'muted', NULL, NULL, NULL, NULL, NULL, 'known noise',
              '{critical_restarts_json}'::jsonb, now() - interval '3 days',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '2 days', false,
              ARRAY[]::timestamptz[]);

             UPDATE sentinel_findings
                SET stopped = true, absent_sweeps = 3,
                    came_back_at = ARRAY[now() - interval '2 days', now() - interval '1 day']
              WHERE fingerprint = '0000000000000005';

             INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
             VALUES ('0000000000000005', 'completed', now() - interval '3 days');
             INSERT INTO inbox_regrades (finding_fingerprint, ruled, chosen, chosen_at)
             VALUES ('0000000000000005', 'high', 'critical', now());

             INSERT INTO fix_watches (public_id, finding_fingerprint, plan_json, started_at,
                 state, next_look_at, round, verdict, verdict_reason, judged_at)
             VALUES ('0198b2f0-0010-7000-8000-000000000001'::uuid, '0000000000000007',
                 '{watch_plan}'::jsonb, now() - interval '2 hours', 'judged', now(), 1, 'worse',
                 'Errors doubled.', now() - interval '10 minutes');

             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000001'::uuid, id, 'ci', NULL,
                 'job_duration_p95', 'check', 'clippy', 'Slow clippy', 'Speed up',
                 '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0, now() - interval '10 days',
                 now() - interval '1 day', 10, 0.1, 7, 50, NULL, 'open', NULL,
                 now() - interval '2 hours', now() - interval '1 minute'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000002'::uuid, id, 'ci',
                 'metrics:slowest-check:test', 'job_duration_p95', 'check', 'test', 'Slow test',
                 'Speed up', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '10 days', now() - interval '3 days', 10, 0.1, 7, 50, NULL,
                 'dismissed', 'expired', now() - interval '2 days', now() - interval '1 hour'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000003'::uuid, id, 'metrics',
                 'metrics:sentinel:0000000000000008', 'job_duration_p95', 'check', 'muted-svc',
                 'Copied muted finding', 'Fix it', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '10 days', now() - interval '1 day', 10, 0.1, 7, 50, 208,
                 'open', NULL, now() - interval '2 hours', now() - interval '1 minute'
               FROM projects WHERE slug = 'shop';

             INSERT INTO inbox_regrades (insight_id, ruled, chosen, chosen_at)
             SELECT id, 'medium', 'critical', now()
               FROM insights WHERE public_id = '0198b2f0-0020-7000-8000-000000000001'::uuid;
             INSERT INTO fix_watches (public_id, insight_id, plan_json, started_at, state,
                 next_look_at, round, verdict, verdict_reason, judged_at)
             SELECT '0198b2f0-0010-7000-8000-000000000002'::uuid, id, '{watch_plan}'::jsonb,
                 now() - interval '2 hours', 'judged', now(), 1, 'worse', 'Regressed.',
                 now() - interval '10 minutes'
               FROM insights WHERE public_id = '0198b2f0-0020-7000-8000-000000000002'::uuid;

             BEGIN;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, created_at, state_changed_at,
                 comparison_json)
             SELECT '0198b2f0-0030-7000-8000-000000000001'::uuid, a.loop_id, a.project_id, a.id,
                 'Regraded suggestion', 'Slow.', 'low', 0, 'new', now() - interval '2 hours',
                 now() - interval '1 minute', '[]'::jsonb
               FROM analyses AS a;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, created_at, state_changed_at,
                 comparison_json)
             SELECT '0198b2f0-0030-7000-8000-000000000002'::uuid, a.loop_id, a.project_id, a.id,
                 'Watched finished suggestion', 'Flaky.', 'low', 0, 'new',
                 now() - interval '3 days', now() - interval '2 days', '[]'::jsonb
               FROM analyses AS a;
             INSERT INTO suggestion_options (suggestion_id, position, title, summary, impact,
                 scope, risk, risk_level, brief)
             SELECT id, 0, 'Do it', 'So.', 'Much.', 'Small.', 'None.', 'low', 'Do it.'
               FROM suggestions;
             COMMIT;

             UPDATE suggestions
                SET state = 'started', chosen_position = 0, issue_number = 302,
                    issue_url = 'https://github.com/acme/shop/issues/302',
                    state_changed_at = now() - interval '2 days'
              WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;
             UPDATE suggestions
                SET state = 'closed', state_changed_at = now() - interval '1 day'
              WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;
             UPDATE suggestions
                SET state = 'reflected', outcome = 'worked',
                    state_changed_at = now() - interval '1 day'
              WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;

             INSERT INTO inbox_regrades (suggestion_id, ruled, chosen, chosen_at)
             SELECT id, 'low', 'critical', now()
               FROM suggestions WHERE public_id = '0198b2f0-0030-7000-8000-000000000001'::uuid;
             INSERT INTO fix_watches (public_id, suggestion_id, plan_json, started_at, state,
                 next_look_at, round, verdict, verdict_reason, judged_at)
             SELECT '0198b2f0-0010-7000-8000-000000000003'::uuid, id, '{watch_plan}'::jsonb,
                 now() - interval '2 hours', 'judged', now(), 1, 'worse', 'Worse.',
                 now() - interval '10 minutes'
               FROM suggestions WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;"
            ))
            .await
            .unwrap();

        let full = crate::inbox::load(&pool).await.unwrap();
        let expected = crate::inbox::view::count_problems(crate::inbox::view::act_now(
            &crate::inbox::view::rows(full.items),
        ));
        let actual = crate::inbox::count_act_now(&pool).await.unwrap();
        assert_eq!(actual, crate::inbox::ActNow { problems: expected, is_partial: false });
        assert_eq!(actual.problems, 10);
    }

    #[tokio::test]
    async fn count_act_now_skips_finished_scans_projects_and_closing_prs() {
        let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
        let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
        let meters =
            opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
        opentelemetry::global::set_meter_provider(meters.clone());

        let test_database = database::testing::test_database().await;
        let connections = std::num::NonZeroU16::new(4).unwrap();
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        seed_shop_and_loop(&pool, &client).await;

        let err_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"errors","#,
            r#""value":9.0,"comparison":">","threshold":5.0,"labels":[]}"#,
        );
        client
            .batch_execute(&format!(
                "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity, title,
                 state, issue_repo, issue_number, issue_url, issue_created_at, issue_updated_at,
                 evidence_json, first_seen, last_seen, absent_sweeps, updated_at, active_since,
                 stopped, came_back_at)
             SELECT lpad(to_hex(n), 16, '0'), 'errors', 'metric', 'svc-' || n,
                 CASE WHEN n = 1 THEN 'critical'::sentinel_severity
                      ELSE 'warning'::sentinel_severity END,
                 'svc-' || n || ' errors',
                 CASE WHEN n <= 2 THEN 'open'::sentinel_finding_state
                      ELSE 'closed_completed'::sentinel_finding_state END,
                 'acme/shop', n, 'https://github.com/acme/shop/issues/' || n,
                 now() - interval '2 hours', now() - interval '1 hour', '{err_json}'::jsonb,
                 now() - interval '2 hours', now() - interval '5 minutes', 0, now(),
                 now() - interval '1 hour', false, ARRAY[]::timestamptz[]
               FROM generate_series(1, 1052) AS n;

             INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind,
                 scope_value, title, action, evidence_json, options_json, confidence, rank_score,
                 baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count,
                 threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number,
                 state, created_at, updated_at)
             SELECT ('0198b2f0-0040-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, p.id, 'ci',
                 'job_duration_p95', 'check', 'clippy-' || n, 'Slow clippy ' || n, 'Speed up',
                 '{{}}'::jsonb, '[]'::jsonb, 0.8, 1.0, 10.0, now() - interval '10 days',
                 now() - interval '1 day', 10, 0.1, 7, 50, CASE WHEN n <= 2 THEN n ELSE NULL END,
                 CASE WHEN n <= 2 THEN 'open'::insight_state ELSE 'dismissed'::insight_state END,
                 now() - interval '2 hours', now() - interval '1 minute'
               FROM projects AS p, generate_series(1, 1052) AS n WHERE p.slug = 'shop';

             BEGIN;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, dismiss_reason, created_at, state_changed_at,
                 comparison_json)
             SELECT ('0198b2f0-0050-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, a.loop_id,
                 a.project_id, a.id, 'Suggestion ' || n, 'Problem ' || n, 'low', 0,
                 CASE WHEN n <= 2 THEN 'new'::suggestion_state
                      ELSE 'dismissed'::suggestion_state END,
                 CASE WHEN n <= 2 THEN NULL ELSE 'Not needed.' END, now() - interval '2 hours',
                 now() - interval '1 minute', '[]'::jsonb
               FROM analyses AS a, generate_series(1, 1052) AS n;
             INSERT INTO suggestion_options (suggestion_id, position, title, summary, impact,
                 scope, risk, risk_level, brief)
             SELECT id, 0, 'Do it', 'So.', 'Much.', 'Small.', 'None.', 'low', 'Do it.'
               FROM suggestions;
             COMMIT;

             INSERT INTO issue_pull_requests (project_id, issue_number, number, state,
                 first_seen_at, changed_at)
             SELECT id, 1, 9001, 'open', now(), now() FROM projects WHERE slug = 'shop';"
            ))
            .await
            .unwrap();

        let count_selects = || -> u64 {
            meters.force_flush().unwrap();
            let exported = metrics.get_finished_metrics().unwrap();
            let last = exported.last().unwrap();
            last.scope_metrics()
                .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
                .filter(|metric| metric.name() == "db.client.operation.duration")
                .flat_map(|metric| {
                    let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                        opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
                    ) = metric.data()
                    else {
                        panic!("db.client.operation.duration is a histogram");
                    };
                    histogram.data_points().cloned().collect::<Vec<_>>()
                })
                .filter(|point| {
                    point.attributes().any(|kv| {
                        kv.key.as_str() == "db.operation.name" && kv.value.as_str() == "SELECT"
                    })
                })
                .map(|point| point.count())
                .sum()
        };

        let full_before = count_selects();
        let full = crate::inbox::load(&pool).await.unwrap();
        let full_queries = count_selects() - full_before;
        let expected = crate::inbox::view::count_problems(crate::inbox::view::act_now(
            &crate::inbox::view::rows(full.items.clone()),
        ));
        assert!(full.items.len() > 3_000, "full load reads finished bulk pages");

        let candidates = crate::inbox::load_act_now(&pool).await.unwrap();
        assert_eq!(candidates.items.len(), 6, "active-candidate load skips finished bulk pages");

        for skipped_table in ["projects", "issue_pull_requests", "loops"] {
            let sql = format!("ALTER TABLE {skipped_table} RENAME TO {skipped_table}_gone");
            client.batch_execute(&sql).await.unwrap();
        }
        let act_now_before = count_selects();
        let actual = crate::inbox::count_act_now(&pool).await.unwrap();
        let act_now_queries = count_selects() - act_now_before;
        assert_eq!(actual, crate::inbox::ActNow { problems: expected, is_partial: false });
        assert_eq!(actual.problems, 1);
        assert!(
            act_now_queries < full_queries,
            "expected fewer SQL queries ({act_now_queries} < {full_queries})",
        );
    }

    #[tokio::test]
    async fn load_act_now_skips_stale_comebacks_and_done_copy_targets() {
        let test_database = database::testing::test_database().await;
        let connections = std::num::NonZeroU16::new(4).unwrap();
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        seed_shop_and_loop(&pool, &client).await;

        let err_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"errors","#,
            r#""value":9.0,"comparison":">","threshold":5.0,"labels":[]}"#,
        );
        let watch_plan = r#"{"checks":[]}"#;

        client
            .batch_execute(&format!(
                "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity, title,
                 state, issue_repo, issue_number, issue_url, issue_created_at, issue_updated_at,
                 mute_reason, evidence_json, first_seen, last_seen, absent_sweeps, updated_at,
                 snoozed_until, active_since, stopped, came_back_at)
             VALUES
             ('0000000000000091', 'errors', 'metric', 'stale-comeback-svc', 'critical',
              'stale comeback errors', 'closed_completed', 'acme/shop', 191,
              'https://github.com/acme/shop/issues/191', now() - interval '30 days',
              now() - interval '25 days', NULL, '{err_json}'::jsonb, now() - interval '30 days',
              now() - interval '20 days', 0, now(), NULL, now() - interval '20 days', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000092', 'errors', 'metric', 'done-copy-muted-svc', 'critical',
              'muted errors', 'muted', NULL, NULL, NULL, NULL, NULL, 'known noise',
              '{err_json}'::jsonb, now() - interval '3 days', now() - interval '5 minutes', 0,
              now(), NULL, now() - interval '2 days', false, ARRAY[]::timestamptz[]);

             UPDATE sentinel_findings
                SET stopped = true, absent_sweeps = 3,
                    came_back_at = ARRAY[now() - interval '22 days', now() - interval '20 days']
              WHERE fingerprint = '0000000000000091';

             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0060-7000-8000-000000000001'::uuid, id, 'metrics',
                 'metrics:sentinel:0000000000000092', 'job_duration_p95', 'check',
                 'done-copy-muted-svc', 'Fixed copied muted finding', 'Fix it', '{{}}'::jsonb,
                 '[]'::jsonb, 0.9, 1.0, 10.0, now() - interval '10 days',
                 now() - interval '1 day', 10, 0.1, 7, 50, 292, 'open', NULL,
                 now() - interval '2 hours', now() - interval '1 minute'
               FROM projects WHERE slug = 'shop';

             INSERT INTO fix_watches (public_id, insight_id, plan_json, started_at, state,
                 next_look_at, round, verdict, verdict_reason, judged_at)
             SELECT '0198b2f0-0061-7000-8000-000000000001'::uuid, id, '{watch_plan}'::jsonb,
                 now() - interval '2 hours', 'judged', now(), 1, 'fixed', 'Fixed.',
                 now() - interval '10 minutes'
               FROM insights WHERE public_id = '0198b2f0-0060-7000-8000-000000000001'::uuid;"
            ))
            .await
            .unwrap();

        let candidates = crate::inbox::load_act_now(&pool).await.unwrap();
        let loaded_findings: Vec<_> = candidates
            .items
            .iter()
            .filter(|item| item.id.kind() == crate::inbox::item::Kind::Finding)
            .collect();
        assert!(
            loaded_findings.is_empty(),
            "stale comeback and Done-copy target findings must not be loaded: {loaded_findings:?}",
        );

        let full = crate::inbox::load(&pool).await.unwrap();
        let expected = crate::inbox::view::count_problems(crate::inbox::view::act_now(
            &crate::inbox::view::rows(full.items),
        ));
        let actual = crate::inbox::count_act_now(&pool).await.unwrap();
        assert_eq!(actual, crate::inbox::ActNow { problems: expected, is_partial: false });
        assert_eq!(actual.problems, 0);
    }

    #[tokio::test]
    async fn summary_matches_full_inbox_load_on_database() {
        let test_database = database::testing::test_database().await;
        let connections = std::num::NonZeroU16::new(4).unwrap();
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        seed_shop_and_loop(&pool, &client).await;

        let restarts_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"restarts","#,
            r#""value":3.0,"comparison":">","threshold":1.0,"labels":[]}"#,
        );
        let critical_restarts_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"restarts","#,
            r#""value":6.0,"comparison":">","threshold":1.0,"labels":[]}"#,
        );
        let err_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"errors","#,
            r#""value":9.0,"comparison":">","threshold":5.0,"labels":[]}"#,
        );
        let watch_plan = r#"{"checks":[]}"#;

        client
            .batch_execute(&format!(
                "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity, title,
                 state, issue_repo, issue_number, issue_url, issue_created_at, issue_updated_at,
                 mute_reason, evidence_json, first_seen, last_seen, absent_sweeps, updated_at,
                 snoozed_until, active_since, stopped, came_back_at)
             VALUES
             ('0000000000000001', 'container-restarts', 'metric', 'api', 'critical',
              'api restarted', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{critical_restarts_json}'::jsonb, now() - interval '2 hours',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '20 minutes',
              false, ARRAY[]::timestamptz[]),
             ('0000000000000002', 'container-restarts', 'metric', 'web', 'warning',
              'web restarted', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{restarts_json}'::jsonb, now() - interval '2 hours',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '15 minutes',
              false, ARRAY[]::timestamptz[]),
             ('0000000000000003', 'container-restarts', 'metric', 'db', 'warning',
              'db restarted', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{restarts_json}'::jsonb, now() - interval '2 hours',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '10 minutes',
              false, ARRAY[]::timestamptz[]),
             ('0000000000000004', 'errors', 'metric', 'snoozed-svc', 'critical',
              'snoozed errors', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{err_json}'::jsonb, now() - interval '2 hours', now() - interval '5 minutes', 0,
              now(), now() + interval '2 hours', now() - interval '1 hour', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000005', 'errors', 'metric', 'comeback-svc', 'critical',
              'comeback errors', 'closed_completed', 'acme/shop', 105,
              'https://github.com/acme/shop/issues/105', now() - interval '5 days',
              now() - interval '4 days', NULL, '{err_json}'::jsonb, now() - interval '5 days',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '2 hours', true,
              ARRAY[now() - interval '2 days', now() - interval '1 day']),
             ('0000000000000006', 'errors', 'metric', 'done-svc', 'critical',
              'done errors', 'closed_not_planned', 'acme/shop', 106,
              'https://github.com/acme/shop/issues/106', now() - interval '5 days',
              now() - interval '4 days', NULL, '{err_json}'::jsonb, now() - interval '5 days',
              now() - interval '1 day', 0, now(), NULL, now() - interval '2 days', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000007', 'errors', 'metric', 'watched-svc', 'warning',
              'watched errors', 'closed_completed', 'acme/shop', 107,
              'https://github.com/acme/shop/issues/107', now() - interval '3 days',
              now() - interval '2 days', NULL, '{err_json}'::jsonb, now() - interval '3 days',
              now() - interval '1 hour', 0, now(), NULL, now() - interval '2 days', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000008', 'container-restarts', 'metric', 'muted-svc', 'critical',
              'muted restarts', 'muted', NULL, NULL, NULL, NULL, NULL, 'known noise',
              '{critical_restarts_json}'::jsonb, now() - interval '3 days',
              now() - interval '5 minutes', 0, now(), NULL, now() - interval '2 days', false,
              ARRAY[]::timestamptz[]),
             ('0000000000000009', 'errors', 'metric', 'copied-open-svc', 'warning',
              'copied open errors', 'held', NULL, NULL, NULL, NULL, NULL, NULL,
              '{err_json}'::jsonb, now() - interval '2 hours', now() - interval '5 minutes', 0,
              now(), NULL, now() - interval '1 hour', false, ARRAY[]::timestamptz[]);

             UPDATE sentinel_findings
                SET stopped = true, absent_sweeps = 3,
                    came_back_at = ARRAY[now() - interval '2 days', now() - interval '1 day']
              WHERE fingerprint = '0000000000000005';

             INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
             VALUES ('0000000000000005', 'completed', now() - interval '3 days');
             INSERT INTO inbox_regrades (finding_fingerprint, ruled, chosen, chosen_at)
             VALUES ('0000000000000005', 'high', 'critical', now());

             INSERT INTO fix_watches (public_id, finding_fingerprint, plan_json, started_at,
                 state, next_look_at, round, verdict, verdict_reason, judged_at)
             VALUES
             ('0198b2f0-0010-7000-8000-000000000001'::uuid, '0000000000000007',
              '{watch_plan}'::jsonb, now() - interval '2 hours', 'judged', now(), 1, 'worse',
              'Errors doubled.', now() - interval '10 minutes'),
             ('0198b2f0-0010-7000-8000-000000000004'::uuid, '0000000000000006',
              '{watch_plan}'::jsonb, now() - interval '2 hours', 'judged', now(), 1, 'worse',
              'Ignored because not planned.', now() - interval '10 minutes');

             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000001'::uuid, id, 'ci', NULL,
                 'job_duration_p95', 'check', 'clippy', 'Slow clippy', 'Speed up',
                 '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0, now() - interval '10 days',
                 now() - interval '1 day', 10, 0.1, 7, 50, NULL, 'open', NULL,
                 now() - interval '2 hours', now() - interval '1 minute'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000002'::uuid, id, 'ci',
                 'metrics:slowest-check:test', 'job_duration_p95', 'check', 'test', 'Slow test',
                 'Speed up', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '10 days', now() - interval '3 days', 10, 0.1, 7, 50, NULL,
                 'dismissed', 'expired', now() - interval '2 days', now() - interval '1 hour'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000003'::uuid, id, 'metrics',
                 'metrics:sentinel:0000000000000008', 'job_duration_p95', 'check', 'muted-svc',
                 'Copied muted finding', 'Fix it', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '10 days', now() - interval '1 day', 10, 0.1, 7, 50, 208,
                 'open', NULL, now() - interval '2 hours', now() - interval '1 minute'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000004'::uuid, id, 'metrics',
                 'metrics:sentinel:0000000000000009', 'job_duration_p95', 'check',
                 'copied-open-svc', 'Started copy of open finding', 'Fix it', '{{}}'::jsonb,
                 '[]'::jsonb, 0.9, 1.0, 10.0, now() - interval '10 days',
                 now() - interval '1 day', 10, 0.1, 7, 50, 209, 'open', NULL,
                 now() - interval '2 hours', now() - interval '1 minute'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, tracking_started_at, result_value,
                 result_window_start, result_window_end, result_sample_count, evaluated_at,
                 expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000005'::uuid, id, 'ci',
                 'metrics:slowest-check:fmt', 'job_duration_p95', 'check', 'fmt', 'Improved fmt',
                 'Speed up', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '20 days', now() - interval '15 days', 10, 0.1, 7, 50, 210,
                 'improved', now() - interval '14 days', 5.0, now() - interval '14 days',
                 now() - interval '10 days', 50, now() - interval '10 days', NULL,
                 now() - interval '15 days', now() - interval '10 days'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, previous_insight_id, created_at,
                 updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000006'::uuid, p.id, 'ci',
                 'metrics:slowest-check:fmt-2', 'job_duration_p95', 'check', 'fmt',
                 'Regressed fmt', 'Speed up', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '5 days', now() - interval '1 day', 10, 0.1, 7, 50, NULL,
                 'open', NULL, prev.id, now() - interval '2 hours', now() - interval '1 minute'
               FROM projects AS p, insights AS prev
              WHERE p.slug = 'shop'
                AND prev.public_id = '0198b2f0-0020-7000-8000-000000000005'::uuid;

             INSERT INTO inbox_regrades (insight_id, ruled, chosen, chosen_at)
             SELECT id, 'medium', 'critical', now()
               FROM insights WHERE public_id = '0198b2f0-0020-7000-8000-000000000001'::uuid;
             INSERT INTO fix_watches (public_id, insight_id, plan_json, started_at, state,
                 next_look_at, round, verdict, verdict_reason, judged_at)
             SELECT '0198b2f0-0010-7000-8000-000000000002'::uuid, id, '{watch_plan}'::jsonb,
                 now() - interval '2 hours', 'judged', now(), 1, 'worse', 'Regressed.',
                 now() - interval '10 minutes'
               FROM insights WHERE public_id = '0198b2f0-0020-7000-8000-000000000002'::uuid;

             BEGIN;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, created_at, state_changed_at,
                 comparison_json)
             SELECT '0198b2f0-0030-7000-8000-000000000001'::uuid, a.loop_id, a.project_id, a.id,
                 'Regraded suggestion', 'Slow.', 'low', 0, 'new', now() - interval '2 hours',
                 now() - interval '1 minute', '[]'::jsonb
               FROM analyses AS a;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, created_at, state_changed_at,
                 comparison_json)
             SELECT '0198b2f0-0030-7000-8000-000000000002'::uuid, a.loop_id, a.project_id, a.id,
                 'Watched finished suggestion', 'Flaky.', 'low', 0, 'new',
                 now() - interval '3 days', now() - interval '2 days', '[]'::jsonb
               FROM analyses AS a;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, created_at, state_changed_at,
                 comparison_json)
             SELECT '0198b2f0-0030-7000-8000-000000000003'::uuid, a.loop_id, a.project_id, a.id,
                 'High impact measured suggestion', 'Latency.', 'high', 0, 'new',
                 now() - interval '2 hours', now() - interval '1 minute', '[]'::jsonb
               FROM analyses AS a;
             INSERT INTO suggestion_options (suggestion_id, position, title, summary, impact,
                 scope, risk, risk_level, brief)
             SELECT id, 0, 'Do it', 'So.', 'Much.', 'Small.', 'None.', 'low', 'Do it.'
               FROM suggestions;
             COMMIT;

             INSERT INTO suggestion_signals (suggestion_id, position, note, result_id, kind, query,
                 window_start, window_end, measure, series, cited_value, observed_value,
                 points_json)
             SELECT id, 0, 'p95 is high', '0198b2f0-0031-7000-8000-000000000001'::uuid, 'metrics',
                 'latency_p95', now() - interval '2 hours', now() - interval '1 hour', 'max',
                 'get_inbox_summary', 71.9, 71.9, '[]'::jsonb
               FROM suggestions WHERE public_id = '0198b2f0-0030-7000-8000-000000000003'::uuid;

             UPDATE suggestions
                SET state = 'started', chosen_position = 0, issue_number = 302,
                    issue_url = 'https://github.com/acme/shop/issues/302',
                    state_changed_at = now() - interval '2 days'
              WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;
             UPDATE suggestions
                SET state = 'closed', state_changed_at = now() - interval '1 day'
              WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;
             UPDATE suggestions
                SET state = 'reflected', outcome = 'worked',
                    state_changed_at = now() - interval '1 day'
              WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;

             INSERT INTO inbox_regrades (suggestion_id, ruled, chosen, chosen_at)
             SELECT id, 'low', 'critical', now()
               FROM suggestions WHERE public_id = '0198b2f0-0030-7000-8000-000000000001'::uuid;
             INSERT INTO fix_watches (public_id, suggestion_id, plan_json, started_at, state,
                 next_look_at, round, verdict, verdict_reason, judged_at)
             SELECT '0198b2f0-0010-7000-8000-000000000003'::uuid, id, '{watch_plan}'::jsonb,
                 now() - interval '2 hours', 'judged', now(), 1, 'worse', 'Worse.',
                 now() - interval '10 minutes'
               FROM suggestions WHERE public_id = '0198b2f0-0030-7000-8000-000000000002'::uuid;"
            ))
            .await
            .unwrap();

        let full = crate::inbox::load(&pool).await.unwrap();
        let expected_summary = crate::inbox::view::summary(&crate::inbox::view::rows(full.items));
        let actual = crate::inbox::summary(&pool).await.unwrap();
        assert_eq!(
            actual,
            crate::inbox::InboxSummary {
                summary: expected_summary,
                missing: full.missing,
                is_cut: full.is_cut,
                paused: false,
            }
        );
        assert!(actual.summary.act_now > 0);
        assert!(actual.summary.needs_you > 0);
        assert!(actual.summary.in_flight > 0);
        assert!(actual.summary.snoozed > 0);
        assert!(actual.summary.done > 0);
        assert!(actual.summary.findings > 0);
        assert!(actual.summary.insights > 0);
        assert!(actual.summary.suggestions > 0);
    }

    #[tokio::test]
    async fn summary_skips_projects_closing_prs_and_suggestion_joins() {
        let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
        let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
        let meters =
            opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
        opentelemetry::global::set_meter_provider(meters.clone());

        let test_database = database::testing::test_database().await;
        let connections = std::num::NonZeroU16::new(4).unwrap();
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        seed_shop_and_loop(&pool, &client).await;

        let err_json = concat!(
            r#"{"kind":"metric","datasource_uid":"mimir","query":"errors","#,
            r#""value":9.0,"comparison":">","threshold":5.0,"labels":[]}"#,
        );
        client
            .batch_execute(&format!(
                "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity, title,
                 state, issue_repo, issue_number, issue_url, issue_created_at, issue_updated_at,
                 evidence_json, first_seen, last_seen, absent_sweeps, updated_at, active_since,
                 stopped, came_back_at)
             SELECT lpad(to_hex(n), 16, '0'), 'errors', 'metric', 'svc-' || n,
                 CASE WHEN n = 1 THEN 'critical'::sentinel_severity
                      ELSE 'warning'::sentinel_severity END,
                 'svc-' || n || ' errors',
                 CASE WHEN n <= 2 THEN 'open'::sentinel_finding_state
                      ELSE 'closed_completed'::sentinel_finding_state END,
                 'acme/shop', n, 'https://github.com/acme/shop/issues/' || n,
                 now() - interval '2 hours', now() - interval '1 hour', '{err_json}'::jsonb,
                 now() - interval '2 hours', now() - interval '5 minutes', 0, now(),
                 now() - interval '1 hour', false, ARRAY[]::timestamptz[]
               FROM generate_series(1, 1052) AS n;

             INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind,
                 scope_value, title, action, evidence_json, options_json, confidence, rank_score,
                 baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count,
                 threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number,
                 state, created_at, updated_at)
             SELECT ('0198b2f0-0040-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, p.id, 'ci',
                 'job_duration_p95', 'check', 'clippy-' || n, 'Slow clippy ' || n, 'Speed up',
                 '{{}}'::jsonb, '[]'::jsonb, 0.8, 1.0, 10.0, now() - interval '10 days',
                 now() - interval '1 day', 10, 0.1, 7, 50, CASE WHEN n <= 2 THEN n ELSE NULL END,
                 CASE WHEN n <= 2 THEN 'open'::insight_state ELSE 'dismissed'::insight_state END,
                 now() - interval '2 hours', now() - interval '1 minute'
               FROM projects AS p, generate_series(1, 1052) AS n WHERE p.slug = 'shop';

             BEGIN;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, dismiss_reason, created_at, state_changed_at,
                 comparison_json)
             SELECT ('0198b2f0-0050-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, a.loop_id,
                 a.project_id, a.id, 'Suggestion ' || n, 'Problem ' || n, 'low', 0,
                 CASE WHEN n <= 2 THEN 'new'::suggestion_state
                      ELSE 'dismissed'::suggestion_state END,
                 CASE WHEN n <= 2 THEN NULL ELSE 'Not needed.' END, now() - interval '2 hours',
                 now() - interval '1 minute', '[]'::jsonb
               FROM analyses AS a, generate_series(1, 1052) AS n;
             INSERT INTO suggestion_options (suggestion_id, position, title, summary, impact,
                 scope, risk, risk_level, brief)
             SELECT id, 0, 'Do it', 'So.', 'Much.', 'Small.', 'None.', 'low', 'Do it.'
               FROM suggestions;
             COMMIT;

             INSERT INTO issue_pull_requests (project_id, issue_number, number, state,
                 first_seen_at, changed_at)
             SELECT id, 1, 9001, 'open', now(), now() FROM projects WHERE slug = 'shop';"
            ))
            .await
            .unwrap();

        let count_selects = || -> u64 {
            meters.force_flush().unwrap();
            let exported = metrics.get_finished_metrics().unwrap();
            let last = exported.last().unwrap();
            last.scope_metrics()
                .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
                .filter(|metric| metric.name() == "db.client.operation.duration")
                .flat_map(|metric| {
                    let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                        opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
                    ) = metric.data()
                    else {
                        panic!("db.client.operation.duration is a histogram");
                    };
                    histogram.data_points().cloned().collect::<Vec<_>>()
                })
                .filter(|point| {
                    point.attributes().any(|kv| {
                        kv.key.as_str() == "db.operation.name" && kv.value.as_str() == "SELECT"
                    })
                })
                .map(|point| point.count())
                .sum()
        };

        let full_before = count_selects();
        let full = crate::inbox::load(&pool).await.unwrap();
        let full_queries = count_selects() - full_before;
        let expected_summary = crate::inbox::view::summary(&crate::inbox::view::rows(full.items));
        assert!(full.is_cut, "finished bulk pages trigger is_cut");

        for skipped_table in ["projects", "issue_pull_requests", "loops"] {
            let sql = format!("ALTER TABLE {skipped_table} RENAME TO {skipped_table}_gone");
            client.batch_execute(&sql).await.unwrap();
        }
        let summary_before = count_selects();
        let actual = crate::inbox::summary(&pool).await.unwrap();
        let summary_queries = count_selects() - summary_before;
        assert_eq!(
            actual,
            crate::inbox::InboxSummary {
                summary: expected_summary,
                missing: full.missing,
                is_cut: full.is_cut,
                paused: false,
            }
        );
        assert!(
            summary_queries < full_queries,
            "expected fewer SQL queries ({summary_queries} < {full_queries})",
        );
    }
}
