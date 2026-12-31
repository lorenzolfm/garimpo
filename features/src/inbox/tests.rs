const NOW: time::OffsetDateTime = time::macros::datetime!(2026-12-24 12:00 UTC);

fn ago(minutes: i64) -> time::OffsetDateTime {
    NOW - time::Duration::minutes(minutes)
}

fn plain(
    id: crate::inbox::item::ItemId,
    grade: crate::grade::Grade,
    state: crate::inbox::item::State,
) -> crate::inbox::item::Item {
    let goal = match id {
        crate::inbox::item::ItemId::Insight(_) => crate::inbox::item::Goal::Delivery,
    };
    crate::inbox::item::Item {
        id,
        title: "a title".to_owned(),
        project: None,
        goal,
        state,
        note: None,
        grade,
        reason: "why.".to_owned(),
        ruled: crate::grade::Graded::new(grade, "why."),
        choice: None,
        weight: 0.0,
        started_at: ago(60),
        raised_at: ago(60),
        changed_at: ago(60),
        issue_url: None,
        pull_request_url: None,
        fix: None,
    }
}

fn insight(
    number: i64,
    grade: crate::grade::Grade,
    state: crate::inbox::item::State,
) -> crate::inbox::item::Item {
    plain(crate::inbox::item::ItemId::Insight(number.try_into().unwrap()), grade, state)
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
fn what_is_done_shows_the_latest_first() {
    let critical = crate::grade::Grade::Critical;
    let low = crate::grade::Grade::Low;
    let rows = crate::inbox::view::rows(vec![
        crate::inbox::item::Item {
            changed_at: ago(9),
            ..insight(1, critical, crate::inbox::item::State::Resolved)
        },
        crate::inbox::item::Item {
            changed_at: ago(1),
            ..insight(2, low, crate::inbox::item::State::Dismissed)
        },
    ]);
    let states: Vec<_> = rows.iter().map(|row| row.head().state).collect();
    assert_eq!(states, [crate::inbox::item::State::Dismissed, crate::inbox::item::State::Resolved]);
    assert_eq!(crate::inbox::view::act_now(&rows), Vec::<&crate::inbox::view::Row>::new());
}

#[test]
fn what_is_done_comes_last_when_its_grades_and_times_disagree() {
    let items: Vec<_> = (1..=60_u8)
        .map(|number| {
            let (grade, state) = match number % 3 {
                0 => (crate::grade::Grade::Critical, crate::inbox::item::State::Resolved),
                1 => (crate::grade::Grade::Medium, crate::inbox::item::State::Suggested),
                _ => (crate::grade::Grade::Low, crate::inbox::item::State::Dismissed),
            };
            crate::inbox::item::Item {
                changed_at: ago(i64::from(number) * 37 % 61),
                ..insight(i64::from(number), grade, state)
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
    let high = crate::grade::Grade::High;
    let stopped = |number, minutes| crate::inbox::item::Item {
        title: format!("insight {number}"),
        changed_at: ago(minutes),
        ..insight(number, high, crate::inbox::item::State::Stopped)
    };
    let day = 24 * 60;
    let rows = crate::inbox::view::rows(vec![
        stopped(1, 300),
        stopped(2, 90),
        stopped(3, day),
        stopped(4, day - 1),
        insight(5, high, crate::inbox::item::State::Filed),
        insight(6, high, crate::inbox::item::State::Suggested),
    ]);
    let mut asked = query(crate::inbox::item::Tray::NeedsYou);
    let listed = |asked: &crate::inbox::view::Query| {
        let shown = crate::inbox::view::view(&rows, asked, NOW);
        assert_eq!(usize::try_from(shown.stopped_total).unwrap(), shown.stopped.len());
        shown.stopped.into_iter().map(|row| row.title).collect::<Vec<_>>()
    };
    assert_eq!(listed(&asked), ["insight 2", "insight 1", "insight 4"]);
    asked.filter.search = "insight 1".to_owned();
    assert_eq!(listed(&asked), ["insight 1"]);
    asked.group = Some("reliability".to_owned());
    assert_eq!(listed(&asked), [""; 0], "one group shows only its own rows");
    assert_eq!(listed(&query(crate::inbox::item::Tray::Done)), [""; 0], "Done has them already");
}

#[test]
fn critical_rows_are_pinned_oldest_first_and_no_filter_hides_them() {
    let critical = crate::grade::Grade::Critical;
    let high = crate::grade::Grade::High;
    let rows = crate::inbox::view::rows(vec![
        insight(1, critical, crate::inbox::item::State::Suggested),
        crate::inbox::item::Item {
            started_at: ago(500),
            ..insight(2, critical, crate::inbox::item::State::Filed)
        },
        insight(3, critical, crate::inbox::item::State::Snoozed),
        insight(4, high, crate::inbox::item::State::Suggested),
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
fn a_persons_grade_wins_until_the_item_gets_worse() {
    let low = crate::grade::Grade::Low;
    let medium = crate::grade::Grade::Medium;
    let high = crate::grade::Grade::High;
    let critical = crate::grade::Grade::Critical;
    for (chosen, then, now, wanted, reason) in [
        (low, high, high, low, "Someone graded it Low. By the rules it's High."),
        (low, high, medium, low, "Someone graded it Low. By the rules it's Medium."),
        (low, high, critical, critical, "why. It got worse after someone graded it Low."),
        (critical, medium, high, critical, "Someone graded it Critical. By the rules it's High."),
        (high, high, high, high, "why."),
    ] {
        let choice = crate::grade::Choice { grade: chosen, ruled_then: then };
        let graded = choice.apply(&crate::grade::Graded::new(now, "why."));
        assert_eq!((graded.grade, graded.reason.as_str()), (wanted, reason));
    }
}

#[test]
fn a_card_shows_three_rows_and_an_open_group_shows_every_page() {
    let low = crate::grade::Grade::Low;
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

fn mixed() -> Vec<crate::inbox::view::Row> {
    let mut items = vec![
        insight(30, crate::grade::Grade::Critical, crate::inbox::item::State::Suggested),
        insight(31, crate::grade::Grade::Critical, crate::inbox::item::State::Snoozed),
        insight(32, crate::grade::Grade::Medium, crate::inbox::item::State::Suggested),
    ];
    for (number, state) in crate::inbox::item::State::ALL.into_iter().enumerate() {
        let grade = crate::grade::Grade::ALL[number % 3];
        let number = u8::try_from(number).unwrap();
        let project = ["elo", "lune"][usize::from(number % 2)].to_owned();
        let item = insight(i64::from(100 + number), grade, state);
        items.push(crate::inbox::item::Item { project: Some(project), ..item });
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
            grade: Some(crate::grade::Grade::Low),
            ..all()
        },
        crate::inbox::view::Filter { project: Some("nothing".to_owned()), ..all() },
    ];
    filters.extend(
        crate::inbox::item::Kind::ALL
            .map(|kind| crate::inbox::view::Filter { kind: Some(kind), ..all() }),
    );
    filters.extend(
        crate::grade::Grade::ALL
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
fn project_row(
    id: i64,
    slug: &str,
    owner: &str,
    repo: &str,
) -> database::queries::inbox::ProjectName {
    database::queries::inbox::ProjectName {
        id: id.try_into().unwrap(),
        slug: slug.try_into().unwrap(),
        github_owner: owner.try_into().unwrap(),
        github_repo: repo.try_into().unwrap(),
    }
}

fn insight_row(
    id: i64,
    project_id: i64,
    previous_insight_id: Option<i64>,
    issue_number: Option<i32>,
) -> database::queries::insights::Insight {
    let metric = database::types::insights::InsightMetric::JobDurationP95;
    let check = database::types::JobName::try_from("test").unwrap();
    database::queries::insights::Insight {
        id: id.try_into().unwrap(),
        project_id: project_id.try_into().unwrap(),
        signal_kind: database::types::insights::InsightSignalKind::Ci,
        fingerprint: Some(
            database::types::insights::InsightFingerprint::parse(format!(
                "metrics:slowest-check:c{id}"
            ))
            .unwrap(),
        ),
        target: database::types::insights::InsightTarget::try_new(
            metric,
            database::types::insights::InsightScope::Check(check),
        )
        .unwrap(),
        title: database::types::insights::InsightTitle::parse(format!("Slow check {id}")).unwrap(),
        summary: None,
        action: database::types::insights::InsightAction::parse("Speed up".to_owned()).unwrap(),
        evidence: database::types::insights::InsightEvidence::try_new(
            database::types::insights::InsightEvidenceInput {
                summary: "Slow.".to_owned(),
                metric_name: None,
                query: None,
                link: None,
                link_label: None,
                sample_count: 10,
                details: Vec::new(),
            },
        )
        .unwrap(),
        options: database::types::insights::InsightOptions::try_new(Vec::new()).unwrap(),
        expected_impact: None,
        confidence: database::types::insights::InsightConfidence::try_new(0.9).unwrap(),
        rank_score: database::types::insights::InsightRankScore::try_new(1.0).unwrap(),
        chosen_option: None,
        expiry_reason: None,
        previous_insight_id: previous_insight_id.map(|prev| prev.try_into().unwrap()),
        recheck_note: None,
        baseline_value: database::types::insights::MetricValue::try_new(metric, 10.0).unwrap(),
        baseline_window_start: ago(60 * 24 * 10),
        baseline_window_end: ago(60 * 24),
        baseline_sample_count: 10.try_into().unwrap(),
        threshold_ratio: database::types::insights::ThresholdRatio::try_new(0.1).unwrap(),
        reflect_window_days: database::types::insights::ReflectWindowDays::try_new(7).unwrap(),
        reflect_min_runs: database::types::insights::ReflectMinRuns::try_new(50).unwrap(),
        lifecycle: database::types::insights::InsightLifecycle::Open {
            github_issue_number: issue_number.map(|n| n.try_into().unwrap()),
        },
        resolution: None,
        created_at: ago(60),
        updated_at: ago(30),
    }
}

#[test]
fn projects_index_keeps_first_match_by_id() {
    let projects = crate::inbox::sources::Projects::from_rows(vec![
        project_row(1, "elo", "Acme", "Elo-App"),
        project_row(1, "elo-dup-id", "other", "other"),
        project_row(3, "lune", "Beta", "Lune"),
    ]);

    assert_eq!(projects.of_id(1.try_into().unwrap()).as_deref(), Some("elo"));
    assert_eq!(projects.repo_of_id(1.try_into().unwrap()).as_deref(), Some("Acme/Elo-App"));
    assert_eq!(projects.of_id(3.try_into().unwrap()).as_deref(), Some("lune"));
    assert_eq!(projects.repo_of_id(3.try_into().unwrap()).as_deref(), Some("Beta/Lune"));
    assert_eq!(projects.of_id(99.try_into().unwrap()), None);
    assert_eq!(projects.repo_of_id(99.try_into().unwrap()), None);
}

#[test]
fn item_of_insight_uses_indexed_improved_regrades_and_projects() {
    let projects =
        crate::inbox::sources::Projects::from_rows(vec![project_row(1, "elo", "Acme", "Elo")]);
    let closing = crate::inbox::sources::Closing::empty();
    let checked = crate::fixes::view::Checked::empty();
    let mode = crate::inbox::sources::InsightMode::Full { projects: &projects, closing: &closing };

    let improved: std::collections::BTreeSet<_> =
        [100_i64.try_into().unwrap()].into_iter().collect();
    let regrades = crate::inbox::item::choices_by_item(vec![
        database::queries::inbox::Regrade {
            item: database::queries::inbox::Item::Insight(2.try_into().unwrap()),
            ruled: database::types::inbox::InboxGrade::Low,
            chosen: Some(database::types::inbox::InboxGrade::Critical),
            chosen_at: NOW,
            admin: None,
        },
        database::queries::inbox::Regrade {
            item: database::queries::inbox::Item::Insight(2.try_into().unwrap()),
            ruled: database::types::inbox::InboxGrade::Low,
            chosen: Some(database::types::inbox::InboxGrade::Medium),
            chosen_at: ago(10),
            admin: None,
        },
        database::queries::inbox::Regrade {
            item: database::queries::inbox::Item::Insight(3.try_into().unwrap()),
            ruled: database::types::inbox::InboxGrade::Low,
            chosen: None,
            chosen_at: NOW,
            admin: None,
        },
        database::queries::inbox::Regrade {
            item: database::queries::inbox::Item::Insight(3.try_into().unwrap()),
            ruled: database::types::inbox::InboxGrade::Low,
            chosen: Some(database::types::inbox::InboxGrade::Critical),
            chosen_at: ago(10),
            admin: None,
        },
    ]);

    let came_back = crate::inbox::sources::item_of_insight(
        &insight_row(1, 1, Some(100), Some(42)),
        &improved,
        &regrades,
        &checked,
        mode,
    );
    assert_eq!(came_back.grade, crate::grade::Grade::High);
    assert_eq!(came_back.reason, "It was fixed once and came back.");
    assert_eq!(came_back.project.as_deref(), Some("elo"));
    assert_eq!(came_back.issue_url.as_deref(), Some("https://github.com/Acme/Elo/issues/42"));

    let chosen_item = crate::inbox::sources::item_of_insight(
        &insight_row(2, 1, Some(999), None),
        &improved,
        &regrades,
        &checked,
        mode,
    );
    assert_eq!(chosen_item.grade, crate::grade::Grade::Critical);
    assert_eq!(
        chosen_item.choice,
        Some(crate::grade::Choice {
            grade: crate::grade::Grade::Critical,
            ruled_then: crate::grade::Grade::Low,
        })
    );

    let cleared = crate::inbox::sources::item_of_insight(
        &insight_row(3, 1, None, None),
        &improved,
        &regrades,
        &checked,
        mode,
    );
    assert_eq!(cleared.choice, None);
    assert_eq!(cleared.grade, crate::grade::Grade::Low);
}
