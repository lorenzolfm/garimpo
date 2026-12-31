#[derive(Default)]
struct Opener(std::sync::Mutex<Vec<(String, String)>>);

impl features::insights::IssueOpener for Opener {
    fn details_base_url(&self) -> Option<&str> {
        Some("https://garimpo.test/")
    }

    fn answer_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
        answer: features::insights::IssueAnswer<'a>,
    ) -> features::insights::Answering<'a> {
        assert_eq!(*issue_number, 7);
        let said = match answer {
            features::insights::IssueAnswer::Comment(text) => {
                ("comment".to_owned(), text.to_owned())
            },
            features::insights::IssueAnswer::Reopen => ("reopen".to_owned(), String::new()),
        };
        self.0.lock().unwrap().push(said);
        Box::pin(std::future::ready(Ok(())))
    }

    fn open_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        title: &'a str,
        body: &'a str,
        labels: &'a [String],
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::insights::OpenedIssue,
                        features::insights::IssueOpenError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        assert_eq!(labels, ["garimpo-insight", "signal:metrics"]);
        self.0.lock().unwrap().push((title.to_owned(), body.to_owned()));
        let url = "https://github.com/lorenzolfm/elo/issues/7".to_owned();
        let number = 7.try_into().unwrap();
        Box::pin(std::future::ready(Ok(features::insights::OpenedIssue { number, url })))
    }
}

async fn read(
    bench: &crate::serve::inbox_tests::Bench,
    id: features::inbox::item::ItemId,
) -> features::inbox::detail::Detail {
    let cipher = seal::testing::cipher();
    let indexes = blind_index::testing::indexes();
    let keys = features::inbox::detail::Keys { cipher: &cipher, indexes: &indexes };
    let around =
        features::inbox::detail::Around { base_url: Some("https://garimpo.test/"), can_file: true };
    let getting = features::inbox::detail::get(bench.pool(), keys, around, id);
    match Box::pin(database::within(database::Budget::of(4), getting)).await.unwrap() {
        features::inbox::detail::GetOutcome::Found(page) => page.detail,
        features::inbox::detail::GetOutcome::NotFound => panic!("the item exists"),
    }
}

#[tokio::test]
async fn a_retired_project_check_keeps_its_position_beside_the_insight() {
    let bench = Box::pin(crate::serve::inbox_tests::Bench::start()).await;
    let raw = crate::serve::inbox_tests::add_insight(&bench, "Slow", "metrics:slowest-check").await;
    let insight = raw.parse::<i64>().unwrap();
    let plan = serde_json::json!({
        "deploy": {"on": "merge"}, "watch_hours": 24,
        "checks": [
            {"role": "problem", "title": "Errors", "place": {"at":"project", "source":"logs"},
             "query": "errors", "window_minutes": 60, "comparison": ">", "threshold": 0},
            {"role": "problem", "title": "Build", "place": {"at":"insight"},
             "window_minutes": 60, "comparison": ">", "threshold": 216, "before": 240}
        ]
    });
    bench
        .client()
        .execute(
            "INSERT INTO fix_watches
            (public_id, insight_id, plan_json, started_at, state, next_look_at, round)
         VALUES (uuidv7(), $1, $2::text::jsonb, now(), 'waiting', now(), 0)",
            &[&insight, &plan.to_string()],
        )
        .await
        .unwrap();
    let sources = features::fixes::Sources { pool: bench.pool(), github: None };
    let look = features::fixes::watch::look_at_due(sources, || false);
    let budget = database::Budget::of(features::fixes::watch::LOOK_TRANSACTIONS_MAX);
    let looked = Box::pin(database::within(budget, look)).await.unwrap();
    assert_eq!(looked.looked_at, 1);
    assert_eq!(looked.errors, 0);
    assert_eq!(looked.judged, 0);
    let id = features::inbox::item::ItemId::Insight(insight.try_into().unwrap());
    let fix = read(&bench, id).await.fix.unwrap();
    assert_eq!(fix.rows.len(), 2);
    let first = &fix.rows[0].at_start.as_ref().unwrap().reading;
    assert!(matches!(first, features::check::Reading::Unreadable(_)));
    let second = &fix.rows[1].at_start.as_ref().unwrap().reading;
    assert_eq!(*second, features::check::Reading::Found(240.0));
    bench.closer.close();
}

#[tokio::test]
async fn a_public_alias_of_a_private_project_masks_the_issue_draft() {
    let bench = Box::pin(crate::serve::inbox_tests::Bench::start()).await;
    let raw = crate::serve::inbox_tests::add_insight(&bench, "Slow", "metrics:slowest-check").await;
    let id =
        features::inbox::item::ItemId::Insight(raw.parse::<i64>().unwrap().try_into().unwrap());
    bench.client().batch_execute("UPDATE insights SET action = 'Check 10.1.2.3'").await.unwrap();
    let private = read(&bench, id.clone()).await;
    assert!(private.offers[0].draft.body.contains("10.1.2.3"));
    bench
        .client()
        .batch_execute(
            "UPDATE projects SET github_owner = 'LORENZOLFM', github_repo = 'ELO',
             visibility = 'public' WHERE slug = 'elsewhere'",
        )
        .await
        .unwrap();
    let public = read(&bench, id).await;
    assert!(!public.offers[0].draft.body.contains("10.1.2.3"));
    bench.closer.close();
}

#[tokio::test]
async fn an_insight_is_started_with_the_text_on_screen_and_follows_its_pull_request() {
    let bench = Box::pin(crate::serve::inbox_tests::Bench::start()).await;
    let title = "Slow clippy";
    let fingerprint = "metrics:slowest-check:clippy";
    let raw = crate::serve::inbox_tests::add_insight(&bench, title, fingerprint).await;
    let insight: database::types::InsightId = raw.parse::<i64>().unwrap().try_into().unwrap();
    let id = features::inbox::item::ItemId::Insight(insight);

    let shown = read(&bench, id.clone()).await;
    assert_eq!(shown.offers.len(), 1);
    assert!(shown.offers[0].draft.body.contains("Warm the cache"), "{:?}", shown.offers[0]);
    let features::inbox::detail::Start::Ready(ready) = &shown.start else {
        panic!("{:?}", shown.start);
    };
    assert_eq!(ready.repository, "lorenzolfm/elo");
    let plan = shown.plan.as_ref().unwrap();
    let problems: Vec<_> = plan
        .checks
        .iter()
        .filter(|check| check.role == features::check::Role::Problem)
        .map(|check| (&check.place, check.before.is_some()))
        .collect();
    assert_eq!(problems, [(&features::check::Place::Insight, true)]);
    assert_eq!(plan.deploy, features::check::Deploy::Merge, "a CI change needs no deploy");

    let opener = Opener::default();
    let draft = features::brief::Draft::parse("Mine", "My own words.").unwrap();
    let starting = features::insights::handoff(
        bench.pool(),
        Some(&opener),
        insight,
        Some(0),
        Some(&draft),
        None,
    );
    let started = database::within(database::Budget::of(2), starting).await.unwrap();
    assert!(
        matches!(started, features::insights::HandoffInsightOutcome::Filed { .. }),
        "{started:?}"
    );
    let filed = opener.0.lock().unwrap().clone();
    assert_eq!(filed, [("Mine".to_owned(), "My own words.".to_owned())]);

    let number = 8.try_into().unwrap();
    let open = features::fixes::tracking::ClosingPullRequest::Open(number);
    let merged =
        features::fixes::tracking::ClosingPullRequest::Merged(database::queries::fixes::Merge {
            pull_request: number,
            at: time::OffsetDateTime::UNIX_EPOCH,
            commit: None,
        });
    for (pull, is_open, moved) in [(open.clone(), true, 1), (open, true, 0), (merged, false, 1)] {
        let tracker =
            crate::serve::inbox_tests::FakeTracker(features::fixes::tracking::TrackedIssue {
                is_open,
                closed_by: vec![pull],
            });
        assert_eq!(bench.track(&tracker).await.moved, moved);
    }
    let shown = read(&bench, id).await;
    let titles: Vec<_> = shown.events.iter().map(|event| event.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "garimpo found it",
            "Started",
            "Pull request #8 closes the issue",
            "Pull request #8 was merged",
        ]
    );
    assert!(matches!(shown.start, features::inbox::detail::Start::Blocked(_)));
    bench.closer.close();
}

#[tokio::test]
async fn the_option_that_was_started_stays_on_the_page_of_an_insight() {
    let bench = Box::pin(crate::serve::inbox_tests::Bench::start()).await;
    let fingerprint = "metrics:slowest-check:clippy";
    let raw = crate::serve::inbox_tests::add_insight(&bench, "Slow clippy", fingerprint).await;
    let insight = raw.parse::<i64>().unwrap();
    let options: Vec<_> = (0..5)
        .map(|way| {
            serde_json::json!({
                "title": format!("Way {way}"),
                "tradeoffs": "It costs an afternoon.",
                "effort": "low",
                "recommended": way == 1,
            })
        })
        .collect();
    let start = "UPDATE insights SET options_json = $2::text::jsonb, github_issue_number = 7,
        chosen_option = 'Way 4' WHERE id = $1";
    let options = serde_json::Value::from(options).to_string();
    bench.client().execute(start, &[&insight, &options]).await.unwrap();
    let id = features::inbox::item::ItemId::Insight(insight.try_into().unwrap());
    let shown = read(&bench, id).await;
    let titles: Vec<_> = shown.offers.iter().map(|offer| offer.title.as_str()).collect();
    assert_eq!(titles, ["Way 1", "Way 4", "Way 0"]);
    assert_eq!(shown.chosen, Some(4));
    bench.closer.close();
}

#[tokio::test]
async fn an_option_that_nobody_saw_is_not_recorded_as_the_one_that_was_started() {
    let bench = Box::pin(crate::serve::inbox_tests::Bench::start()).await;
    let fingerprint = "metrics:slowest-check:clippy";
    let raw = crate::serve::inbox_tests::add_insight(&bench, "Slow clippy", fingerprint).await;
    let insight: database::types::InsightId = raw.parse::<i64>().unwrap().try_into().unwrap();
    let empty = "Investigate and fix the root cause of the slowness";
    let options = serde_json::json!([{
        "title": empty,
        "tradeoffs": "It costs an afternoon.",
        "effort": "low",
        "recommended": true,
    }]);
    let store = "UPDATE insights SET options_json = $2::text::jsonb WHERE id = $1";
    bench.client().execute(store, &[&*insight, &options.to_string()]).await.unwrap();
    let id = features::inbox::item::ItemId::Insight(insight);
    let shown = read(&bench, id.clone()).await;
    assert!(shown.no_recommendation.is_some());
    let [offer] = &shown.offers[..] else { panic!("{:?}", shown.offers) };
    assert_ne!(offer.title, empty);

    let opener = Opener::default();
    let draft = Some(&offer.draft);
    let option = Some(offer.option);
    let starting =
        features::insights::handoff(bench.pool(), Some(&opener), insight, option, draft, None);
    let started = database::within(database::Budget::of(2), starting).await.unwrap();
    assert!(
        matches!(started, features::insights::HandoffInsightOutcome::Filed { .. }),
        "{started:?}"
    );
    let shown = read(&bench, id).await;
    assert_eq!(shown.chosen, None);
    assert!(shown.offers.iter().all(|offer| offer.title != empty), "{:?}", shown.offers);
    bench.closer.close();
}

#[tokio::test]
async fn github_takes_a_comment_or_a_reopen() {
    use axum::response::IntoResponse as _;

    let written = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&written);
    let app = axum::Router::new().fallback(
        async move |method: axum::http::Method, uri: axum::http::Uri, body: axum::body::Bytes| {
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let path = uri.path();
            if path == "/app/installations/202/access_tokens" {
                let created = axum::http::StatusCode::CREATED;
                seen.lock().unwrap().push(body["permissions"].to_string());
                return (created, axum::Json(serde_json::json!({ "token": "ghs_x" })))
                    .into_response();
            }
            if path == "/repos/acme/shop/installation" {
                return axum::Json(serde_json::json!({ "id": 202 })).into_response();
            }
            seen.lock().unwrap().push(format!("{method} {path} {body}"));
            axum::Json(serde_json::json!({ "id": 1 })).into_response()
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let github = crate::serve::github_tests::mock_client(address);
    let owner = "acme".to_owned().try_into().unwrap();
    let repo = "shop".to_owned().try_into().unwrap();
    let installation = Some(202.try_into().unwrap());
    let number = 7.try_into().unwrap();
    for answer in [
        features::insights::IssueAnswer::Comment("It **works**."),
        features::insights::IssueAnswer::Reopen,
    ] {
        features::insights::IssueOpener::answer_issue(
            &*github,
            &owner,
            &repo,
            installation,
            number,
            answer,
        )
        .await
        .unwrap();
    }
    let written = written.lock().unwrap().clone();
    let expected = [
        r#"{"issues":"write"}"#,
        r#"POST /repos/acme/shop/issues/7/comments {"body":"It **works**."}"#,
        r#"PATCH /repos/acme/shop/issues/7 {"state":"open"}"#,
    ];
    assert_eq!(written, expected);
    serving.abort();
}
