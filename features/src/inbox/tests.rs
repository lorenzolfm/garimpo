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
