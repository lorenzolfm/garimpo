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
#[test]
fn summary_of_matches_full_view_across_trays() {
    let mut items = Vec::new();
    for (number, state) in crate::inbox::item::State::ALL.into_iter().enumerate() {
        let grade = crate::grade::Grade::ALL[number % 4];
        let number = i64::try_from(number).unwrap();
        items.push(insight(100 + number, grade, state));
    }
    let full_rows = crate::inbox::view::rows(items.clone());
    assert_eq!(crate::inbox::view::summary_of(items), crate::inbox::view::summary(&full_rows));
}

#[cfg(test)]
mod database_tests {
    async fn seed_shop(pool: &database::Pool) {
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
        seed_shop(&pool).await;

        let watch_plan = r#"{"checks":[]}"#;

        client
            .batch_execute(&format!(
                "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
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
             SELECT '0198b2f0-0020-7000-8000-000000000003'::uuid, id, 'ci',
                 'metrics:slowest-check:build', 'job_duration_p95', 'check', 'build', 'Slow build',
                 'Speed up', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '10 days', now() - interval '1 day', 10, 0.1, 7, 50, 208,
                 'open', NULL, now() - interval '2 hours', now() - interval '1 minute'
               FROM projects WHERE slug = 'shop';
             INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence,
                 rank_score, baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 github_issue_number, state, expiry_reason, created_at, updated_at)
             SELECT '0198b2f0-0020-7000-8000-000000000004'::uuid, id, 'ci',
                 'metrics:slowest-check:snoozed', 'job_duration_p95', 'check', 'snoozed',
                 'Snoozed check', 'Speed up', '{{}}'::jsonb, '[]'::jsonb, 0.9, 1.0, 10.0,
                 now() - interval '10 days', now() - interval '1 day', 10, 0.1, 7, 50, NULL,
                 'open', NULL, now() - interval '2 hours', now() - interval '1 minute'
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
               FROM insights WHERE public_id = '0198b2f0-0020-7000-8000-000000000002'::uuid;"
            ))
            .await
            .unwrap();

        let snoozed_id: i64 = client
            .query_one(
                "SELECT id FROM insights
                  WHERE public_id = '0198b2f0-0020-7000-8000-000000000004'::uuid",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        let snoozed_id = database::types::InsightId::try_from(snoozed_id).unwrap();
        let hours = database::queries::inbox::SnoozeHours::new(24).unwrap();
        pool.write(async move |connection| {
            database::queries::inbox::insert_deed(
                connection,
                &database::queries::inbox::Item::Insight(snoozed_id),
                &database::queries::inbox::Deed::Snooze(hours),
                None,
                None,
            )
            .await
        })
        .await
        .unwrap();

        let full = crate::inbox::load(&pool).await.unwrap();
        let expected_summary = crate::inbox::view::summary(&crate::inbox::view::rows(full.items));
        let actual = crate::inbox::summary(&pool).await.unwrap();
        assert_eq!(
            actual,
            crate::inbox::InboxSummary {
                summary: expected_summary,
                missing: Vec::new(),
                is_cut: full.is_cut,
            }
        );
        assert!(actual.summary.act_now > 0);
        assert!(actual.summary.needs_you > 0);
        assert!(actual.summary.in_flight > 0);
        assert!(actual.summary.snoozed > 0);
        assert!(actual.summary.done > 0);
        assert!(actual.summary.insights > 0);
    }

    #[tokio::test]
    async fn summary_skips_projects_and_closing_prs() {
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
        seed_shop(&pool).await;

        client
            .batch_execute(
                "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind,
                 scope_value, title, action, evidence_json, options_json, confidence, rank_score,
                 baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count,
                 threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number,
                 state, created_at, updated_at)
             SELECT ('0198b2f0-0040-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, p.id, 'ci',
                 'job_duration_p95', 'check', 'clippy-' || n, 'Slow clippy ' || n, 'Speed up',
                 '{}'::jsonb, '[]'::jsonb, 0.8, 1.0, 10.0, now() - interval '10 days',
                 now() - interval '1 day', 10, 0.1, 7, 50, CASE WHEN n <= 2 THEN n ELSE NULL END,
                 CASE WHEN n <= 2 THEN 'open'::insight_state ELSE 'dismissed'::insight_state END,
                 now() - interval '2 hours', now() - interval '1 minute'
               FROM projects AS p, generate_series(1, 1052) AS n WHERE p.slug = 'shop';

             INSERT INTO issue_pull_requests (project_id, issue_number, number, state,
                 first_seen_at, changed_at)
             SELECT id, 1, 9001, 'open', now(), now() FROM projects WHERE slug = 'shop';",
            )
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

        for skipped_table in ["projects", "issue_pull_requests"] {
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
                missing: Vec::new(),
                is_cut: full.is_cut,
            }
        );
        assert!(
            summary_queries < full_queries,
            "expected fewer SQL queries ({summary_queries} < {full_queries})",
        );
    }
}
