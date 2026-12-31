use axum::response::IntoResponse as _;

const BASE_SHA: &str = "9999999999999999999999999999999999999999";

#[derive(Clone)]
pub(super) struct MockDelivery {
    id: u64,
    guid: String,
    event: &'static str,
    delivered_at: time::OffsetDateTime,
    status_code: serde_json::Value,
    payload: serde_json::Value,
}

#[derive(Default)]
pub(super) struct MockHook {
    newest_first: std::sync::Mutex<Vec<MockDelivery>>,
    page_max: std::sync::atomic::AtomicUsize,
    payload_failure: std::sync::Mutex<Option<http::StatusCode>>,
    fail_next_pages: std::sync::atomic::AtomicBool,
}

impl MockHook {
    fn deliveries(&self) -> std::sync::MutexGuard<'_, Vec<MockDelivery>> {
        self.newest_first.lock().unwrap()
    }

    pub(super) fn respond(&self, rest: &str, query: &str) -> axum::response::Response {
        let deliveries = self.deliveries().clone();
        if let Some(raw_id) = rest.strip_prefix('/') {
            if let Some(status) = *self.payload_failure.lock().unwrap() {
                return status.into_response();
            }
            let id: u64 = raw_id.parse().unwrap();
            let found = deliveries.iter().find(|delivery| delivery.id == id).unwrap();
            let mut detail = listed(found);
            detail["request"] = serde_json::json!({
                "headers": { "X-GitHub-Delivery": found.guid },
                "payload": found.payload,
            });
            detail["response"] = serde_json::json!({ "headers": {}, "payload": null });
            return axum::Json(detail).into_response();
        }
        let parameter = |name: &str| {
            query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
        };
        let per_page: usize = parameter("per_page").unwrap().parse().unwrap();
        let per_page = match self.page_max.load(std::sync::atomic::Ordering::SeqCst) {
            0 => per_page,
            page_max => per_page.min(page_max),
        };
        let from: usize = match parameter("cursor") {
            None => 0,
            Some(raw) => match raw.strip_prefix("v1_").and_then(|rest| rest.parse().ok()) {
                Some(index) => index,
                None => return http::StatusCode::UNPROCESSABLE_ENTITY.into_response(),
            },
        };
        if from > 0 && self.fail_next_pages.load(std::sync::atomic::Ordering::SeqCst) {
            return http::StatusCode::BAD_GATEWAY.into_response();
        }
        let page: Vec<_> = deliveries.iter().skip(from).take(per_page).map(listed).collect();
        let next = from + page.len();
        let mut response = axum::Json(page).into_response();
        if next < deliveries.len() {
            let link = format!(
                "<https://api.github.com/app/hook/deliveries?per_page={per_page}&cursor=v1_{next}>\
                 ; rel=\"next\""
            );
            response.headers_mut().insert(http::header::LINK, link.parse().unwrap());
        }
        response
    }
}

fn listed(delivery: &MockDelivery) -> serde_json::Value {
    let at = delivery.delivered_at.replace_nanosecond(0).unwrap();
    serde_json::json!({
        "id": delivery.id,
        "guid": delivery.guid,
        "delivered_at": at.format(&time::format_description::well_known::Rfc3339).unwrap(),
        "redelivery": false,
        "duration": 0.27,
        "status": "OK or not, garimpo reads the code",
        "status_code": delivery.status_code,
        "event": delivery.event,
        "action": delivery.payload.get("action"),
        "installation_id": crate::serve::github_tests::INSTALLATION_ID,
        "repository_id": crate::serve::github_tests::REPO_ID,
        "throttled_at": null,
    })
}

struct Recovery {
    harness: crate::serve::github_tests::WalkingHarness,
    control: crate::serve::github_tests::ControlClient,
    project: i64,
    sweeper: features::webhook_recovery::Sweeper,
    client: tokio_postgres::Client,
    next_id: u64,
}

impl Recovery {
    async fn start() -> Self {
        let harness = crate::serve::github_tests::WalkingHarness::start(false).await;
        let mut control =
            crate::serve::github_tests::ControlClient::connect(harness.grpc_url.clone())
                .await
                .unwrap();
        let project = harness.register_garimpo_project(&mut control).await;
        let github = std::sync::Arc::clone(&harness.github_client);
        let sweeper = features::webhook_recovery::Sweeper::new(
            harness.public_db.pool(),
            github,
            std::sync::Arc::new(features::github::TrustedSenders::default_owner()),
        );
        let (client, connection) =
            tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls)
                .await
                .unwrap();
        tokio::spawn(connection);
        Self { harness, control, project, sweeper, client, next_id: 1 }
    }

    fn github_lists(
        &mut self,
        guid: &str,
        event: &'static str,
        payload: &serde_json::Value,
        ago: time::Duration,
        status_code: impl Into<serde_json::Value>,
    ) {
        let delivered_at = self.harness.public_db.now().get() - ago;
        let delivery = MockDelivery {
            id: self.next_id,
            guid: guid.to_owned(),
            event,
            delivered_at,
            status_code: status_code.into(),
            payload: payload.clone(),
        };
        self.next_id += 1;
        let mut deliveries = self.harness.mock_state.hook.deliveries();
        deliveries.push(delivery);
        deliveries.sort_by_key(|delivery| std::cmp::Reverse(delivery.delivered_at));
    }

    async fn sweep(&mut self) -> features::webhook_recovery::SweepSummary {
        let budget = database::Budget::of(features::webhook_recovery::SWEEP_TRANSACTIONS_MAX);
        database::within(budget, self.sweeper.sweep()).await.unwrap()
    }

    async fn runs(&mut self) -> Vec<crate::proto::Run> {
        let mut runs = self
            .control
            .list_runs(crate::proto::ListRunsRequest {
                project_id: Some(self.project),
                limit: Some(50),
                before_id: None,
                ..Default::default()
            })
            .await
            .unwrap()
            .into_inner()
            .runs;
        runs.sort_by_key(|run| run.id);
        runs
    }

    async fn heads(&mut self) -> Vec<String> {
        self.runs().await.into_iter().map(|run| run.head_sha).collect()
    }

    async fn machine_minutes_checks(&self) -> usize {
        let name = crate::serve::github_tests::machine_minutes::CHECK_NAME;
        let recorded = self.harness.mock_state.recorded().await;
        recorded.iter().filter(|request| request.body["name"] == name).count()
    }

    async fn recorded(&self, guid: &str) -> (String, String) {
        let row = self
            .client
            .query_one(
                "SELECT status::text, coalesce(reason, '')
                 FROM github_webhook_deliveries WHERE delivery_id = $1",
                &[&guid],
            )
            .await
            .unwrap();
        (row.get(0), row.get(1))
    }

    async fn post(&self, guid: &str, event: &str, payload: &serde_json::Value) -> http::StatusCode {
        let body = serde_json::to_vec(payload).unwrap();
        let signature = crate::serve::github_tests::sign_webhook(
            crate::serve::github_tests::WEBHOOK_SECRET,
            &body,
        );
        let headers = [
            ("x-github-delivery", guid),
            ("x-github-event", event),
            ("x-hub-signature-256", signature.as_str()),
        ];
        let (status, _) = crate::serve::github_tests::send_http(
            self.harness.webhook_addr,
            http::Method::POST,
            "/webhooks/github",
            &headers,
            body,
        )
        .await;
        status
    }

    fn requests_of(requests: &[crate::serve::github_tests::RecordedRequest], path: &str) -> usize {
        requests.iter().filter(|request| request.path.starts_with(path)).count()
    }
}

fn push(before: Option<&str>, after: &str) -> serde_json::Value {
    let repo = crate::serve::github_tests::REPO_ID;
    let body = crate::serve::github_tests::push_payload(repo, "lorenzolfm", "main", after);
    let mut payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    if let Some(before) = before {
        payload["before"] = before.into();
    }
    payload
}

fn pull_request(author: &str, head_repo: i64, number: u64, head: &str) -> serde_json::Value {
    let head_repo = serde_json::json!({ "id": head_repo, "owner": { "login": "lorenzolfm" } });
    let body = crate::serve::github_tests::pr_payload(
        crate::serve::github_tests::REPO_ID,
        &head_repo,
        "lorenzolfm",
        author,
        number,
        head,
        BASE_SHA,
    );
    serde_json::from_slice(&body).unwrap()
}

fn own_pull_request(number: u64, head: &str) -> serde_json::Value {
    pull_request("lorenzolfm", crate::serve::github_tests::REPO_ID, number, head)
}

fn synchronize(number: u64, before: &str, head: &str) -> serde_json::Value {
    let mut payload = own_pull_request(number, head);
    payload["action"] = "synchronize".into();
    payload["before"] = before.into();
    payload
}

fn seconds(count: i64) -> time::Duration {
    time::Duration::seconds(count)
}

#[tokio::test]
async fn a_pull_request_and_a_push_sent_while_garimpo_is_down_get_their_runs_once_it_is_back() {
    let mut recovery = Recovery::start().await;
    let (on_main, on_branch) = ("1".repeat(40), "2".repeat(40));
    recovery.github_lists("push-down", "push", &push(None, &on_main), seconds(40), 502);
    recovery.github_lists(
        "pr-down",
        "pull_request",
        &own_pull_request(7, &on_branch),
        seconds(30),
        0,
    );

    let mut tasks = stop::Tasks::new();
    let source = garimpo::webhook_recovery::Source {
        github: std::sync::Arc::clone(&recovery.harness.github_client),
        trusted_senders: std::sync::Arc::new(features::github::TrustedSenders::default_owner()),
    };
    let database = recovery.harness.public_db.clone();
    tasks.spawn("webhook recovery", |stop| async move {
        garimpo::webhook_recovery::run(database, source, stop).await;
        Ok(())
    });
    let both = tokio::time::timeout(crate::serve::github_tests::WAIT_MAX, async {
        while recovery.runs().await.len() < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
    both.await.unwrap();
    let deadline = tokio::time::Instant::now() + crate::serve::github_tests::WAIT_MAX;
    tasks.stop().wait(deadline).await.unwrap();

    let runs = recovery.runs().await;
    let mut found: Vec<_> =
        runs.iter().map(|run| (run.head_sha.as_str(), run.ref_name.as_str())).collect();
    found.sort_unstable();
    let expected =
        [(on_main.as_str(), "refs/heads/main"), (on_branch.as_str(), "refs/pull/7/head")];
    assert_eq!(found, expected);
    for guid in ["push-down", "pr-down"] {
        assert_eq!(recovery.recorded(guid).await.0, "accepted");
    }

    let again = recovery.sweep().await;
    assert_eq!((again.scanned, again.missed), (2, 0));
    assert_eq!(recovery.runs().await.len(), 2);
}

#[tokio::test]
async fn a_delivery_answered_503_after_serialization_conflicts_gets_one_run() {
    let mut recovery = Recovery::start().await;
    recovery
        .client
        .batch_execute(
            "CREATE FUNCTION conflict() RETURNS trigger LANGUAGE plpgsql AS $body$
             BEGIN
               RAISE EXCEPTION 'conflicted on purpose' USING ERRCODE = '40001';
             END $body$;
             CREATE TRIGGER conflict BEFORE INSERT ON github_webhook_deliveries
               FOR EACH ROW EXECUTE FUNCTION conflict();",
        )
        .await
        .unwrap();
    let head = "3".repeat(40);
    let payload = push(None, &head);
    let status = recovery.post("conflicted", "push", &payload).await;
    assert_eq!(status, http::StatusCode::SERVICE_UNAVAILABLE);
    recovery.github_lists("conflicted", "push", &payload, seconds(5), status.as_u16());

    let blocked = recovery.sweep().await;
    assert_eq!((blocked.missed, blocked.recovered, blocked.failed), (1, 0, 1));
    assert_eq!(recovery.heads().await, [""; 0]);

    let drop_conflict = "DROP TRIGGER conflict ON github_webhook_deliveries";
    recovery.client.batch_execute(drop_conflict).await.unwrap();
    let swept = recovery.sweep().await;
    assert_eq!((swept.missed, swept.recovered, swept.failed), (1, 1, 0));
    assert_eq!(recovery.heads().await, std::slice::from_ref(&head));
    assert_eq!(recovery.sweep().await.missed, 0);
    assert_eq!(recovery.heads().await, [head]);
}

#[tokio::test]
async fn a_delivery_whose_commit_hit_a_lock_timeout_gets_one_run_saved_or_not() {
    let mut recovery = Recovery::start().await;
    recovery
        .client
        .batch_execute(
            "CREATE FUNCTION time_out() RETURNS trigger LANGUAGE plpgsql AS $body$
             BEGIN
               RAISE EXCEPTION 'canceling statement due to lock timeout' USING ERRCODE = '55P03';
             END $body$;
             CREATE CONSTRAINT TRIGGER time_out AFTER INSERT ON github_webhook_deliveries
               DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION time_out();",
        )
        .await
        .unwrap();
    let (unsaved, saved) = ("4".repeat(40), "5".repeat(40));
    let payload = own_pull_request(8, &unsaved);
    let status = recovery.post("unsaved", "pull_request", &payload).await;
    assert_eq!(status, http::StatusCode::INTERNAL_SERVER_ERROR);
    recovery.github_lists("unsaved", "pull_request", &payload, seconds(5), status.as_u16());
    let drop_time_out = "DROP TRIGGER time_out ON github_webhook_deliveries";
    recovery.client.batch_execute(drop_time_out).await.unwrap();

    let payload = own_pull_request(9, &saved);
    let committed = recovery.post("saved", "pull_request", &payload).await;
    assert_eq!(committed, http::StatusCode::ACCEPTED);
    recovery.github_lists("saved", "pull_request", &payload, seconds(4), 500);
    assert_eq!(recovery.heads().await, std::slice::from_ref(&saved));

    let swept = recovery.sweep().await;
    assert_eq!((swept.missed, swept.recovered), (1, 1));
    assert_eq!(recovery.heads().await, [saved, unsaved]);
    assert_eq!(recovery.sweep().await.missed, 0);
    assert_eq!(recovery.runs().await.len(), 2);
}

#[tokio::test]
async fn a_missed_delivery_for_a_commit_with_a_run_gets_no_second_one() {
    let mut recovery = Recovery::start().await;
    let head = "6".repeat(40);
    let pull_request = own_pull_request(10, &head);
    let status = recovery.post("handled", "pull_request", &pull_request).await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    recovery.github_lists("missed", "push", &push(None, &head), seconds(5), 502);
    let mut ready = pull_request;
    ready["action"] = "ready_for_review".into();
    recovery.github_lists("missed-too", "pull_request", &ready, seconds(4), ());

    let swept = recovery.sweep().await;
    assert_eq!((swept.missed, swept.recovered), (2, 2));
    assert_eq!(recovery.heads().await, [head]);
    for guid in ["missed", "missed-too"] {
        assert_eq!(recovery.recorded(guid).await.0, "deduplicated");
    }
}

#[tokio::test]
async fn a_missed_pull_request_from_an_untrusted_author_or_a_fork_gets_no_run() {
    let mut recovery = Recovery::start().await;
    let repo = crate::serve::github_tests::REPO_ID;
    let untrusted = pull_request("mallory", repo, 11, &"7".repeat(40));
    let fork = pull_request("lorenzolfm", repo + 1, 12, &"8".repeat(40));
    let mut sent_by_another = push(None, &"a".repeat(40));
    sent_by_another["sender"]["login"] = "mallory".into();
    recovery.github_lists("untrusted", "pull_request", &untrusted, seconds(5), 502);
    recovery.github_lists("fork", "pull_request", &fork, seconds(4), 502);
    recovery.github_lists("sender", "push", &sent_by_another, seconds(3), 502);

    assert_eq!(recovery.sweep().await.recovered, 3);
    assert_eq!(recovery.runs().await.len(), 0);
    for guid in ["untrusted", "fork", "sender"] {
        assert_eq!(recovery.recorded(guid).await.0, "rejected");
    }
    assert_eq!(recovery.sweep().await.missed, 0);
}

#[tokio::test]
async fn a_missed_push_older_than_the_refs_tip_leaves_the_newer_run_alone() {
    let mut recovery = Recovery::start().await;
    let heads = ["1", "2", "3", "4"].map(|digit| digit.repeat(40));
    let newest = push(Some(&heads[1]), &heads[2]);
    assert_eq!(recovery.post("live", "push", &newest).await, http::StatusCode::ACCEPTED);
    let older = push(Some(&heads[3]), &heads[0]);
    recovery.github_lists("older", "push", &older, seconds(60), 503);
    assert_eq!(recovery.sweep().await.recovered, 1);
    assert_eq!(recovery.recorded("older").await.0, "ignored");
    assert_eq!(recovery.heads().await, std::slice::from_ref(&heads[2]));

    let first = synchronize(13, &heads[0], &heads[1]);
    let last = synchronize(13, &heads[1], &heads[3]);
    recovery.github_lists("first", "pull_request", &first, seconds(50), 502);
    recovery.github_lists("last", "pull_request", &last, seconds(40), 502);
    assert_eq!(recovery.sweep().await.recovered, 2);
    assert_eq!(recovery.recorded("last").await.0, "accepted");
    assert_eq!(recovery.recorded("first").await.0, "ignored");
    let runs = recovery.runs().await;
    let found: Vec<_> = runs.iter().map(|run| run.head_sha.as_str()).collect();
    assert_eq!(found, [&heads[2], &heads[3]]);
    for run in runs {
        crate::serve::github_tests::assert_run_queued(&mut recovery.control, run.id).await;
    }
}

#[tokio::test]
async fn a_delivery_recovered_by_a_later_sweep_is_not_older_than_one_recovered_before_it() {
    let mut recovery = Recovery::start().await;
    let heads = ["1", "2", "3"].map(|digit| digit.repeat(40));
    let early = synchronize(16, &heads[0], &heads[1]);
    recovery.github_lists("early", "pull_request", &early, seconds(600), 502);
    assert_eq!(recovery.sweep().await.recovered, 1);
    let late = synchronize(16, &heads[0], &heads[2]);
    recovery.github_lists("late", "pull_request", &late, seconds(300), 502);
    assert_eq!(recovery.sweep().await.recovered, 1);
    assert_eq!(recovery.recorded("late").await.0, "accepted");
    assert_eq!(recovery.heads().await, [heads[1].clone(), heads[2].clone()]);
}

#[tokio::test]
async fn a_missed_push_that_follows_a_delivery_recorded_late_still_gets_its_run() {
    let mut recovery = Recovery::start().await;
    let (opened, pushed) = ("b".repeat(40), "c".repeat(40));
    let status = recovery.post("opened", "pull_request", &own_pull_request(14, &opened)).await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let missed = synchronize(14, &opened, &pushed);
    recovery.github_lists("pushed", "pull_request", &missed, seconds(2), 503);

    assert_eq!(recovery.sweep().await.recovered, 1);
    assert_eq!(recovery.recorded("pushed").await.0, "accepted");
    let runs = recovery.runs().await;
    assert_eq!(runs.len(), 2);
    crate::serve::github_tests::assert_run_superseded(&mut recovery.control, runs[0].id).await;
    crate::serve::github_tests::assert_run_queued(&mut recovery.control, runs[1].id).await;
}

#[tokio::test]
async fn a_missed_label_reports_the_machine_minutes_of_the_finished_run_again() {
    let mut recovery = Recovery::start().await;
    crate::serve::github_tests::machine_minutes::configure(
        &mut recovery.control,
        crate::proto::ProjectMode::Gate,
    )
    .await;
    let head = "b".repeat(40);
    let opened = own_pull_request(14, &head);
    let status = recovery.post("opened", "pull_request", &opened).await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let run_id = recovery.runs().await[0].id;
    for change in [
        "state = 'running', started_at = updated_at",
        "state = 'succeeded', finished_at = updated_at",
    ] {
        let step = format!("UPDATE runs SET version = version + 1, {change} WHERE id = $1");
        assert_eq!(recovery.client.execute(&step, &[&run_id]).await.unwrap(), 1);
    }
    assert_eq!(recovery.machine_minutes_checks().await, 0);
    let mut labeled = opened;
    labeled["action"] = "labeled".into();
    labeled["pull_request"]["state"] = "open".into();
    labeled["pull_request"]["updated_at"] = "2026-12-26T00:00:00Z".into();
    recovery.github_lists("labeled", "pull_request", &labeled, seconds(2), 502);

    assert_eq!(recovery.sweep().await.recovered, 1);
    let reported = async {
        while recovery.machine_minutes_checks().await == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    };
    tokio::time::timeout(crate::serve::github_tests::WAIT_MAX, reported).await.unwrap();
    assert_eq!(recovery.runs().await.len(), 1);
}

#[tokio::test]
async fn a_sweep_recovers_a_bounded_number_and_the_next_one_continues() {
    let mut recovery = Recovery::start().await;
    recovery.harness.mock_state.hook.page_max.store(25, std::sync::atomic::Ordering::SeqCst);
    let per_sweep = u32::from(features::webhook_recovery::RECOVERIES_PER_SWEEP_MAX);
    let total = per_sweep + 5;
    for index in 0..total {
        let mut payload = push(None, &"d".repeat(40));
        payload["ref"] = format!("refs/heads/topic-{index}").into();
        let guid = format!("bulk-{index}");
        recovery.github_lists(&guid, "push", &payload, seconds(i64::from(index) + 10), 502);
    }
    let answered = push(None, &"e".repeat(40));
    recovery.github_lists("answered", "push", &answered, seconds(5), 202);
    recovery.github_lists("refused", "push", &answered, seconds(5), 403);
    let mut assigned = own_pull_request(15, &"f".repeat(40));
    assigned["action"] = "assigned".into();
    recovery.github_lists("assigned", "pull_request", &assigned, seconds(5), 502);

    let first = recovery.sweep().await;
    let found = (first.scanned, first.missed, first.recovered, first.left);
    assert_eq!(found, (total + 3, total, per_sweep, 5));
    let second = recovery.sweep().await;
    assert_eq!((second.missed, second.recovered, second.left), (5, 5, 0));
    assert_eq!(recovery.sweep().await.missed, 0);
    assert_eq!(recovery.runs().await.len(), 0);
}

#[tokio::test]
async fn a_complete_sweep_is_not_repeated_past_its_overlap() {
    let mut recovery = Recovery::start().await;
    recovery.harness.mock_state.hook.page_max.store(1, std::sync::atomic::Ordering::SeqCst);
    let ignored = push(None, &"d".repeat(40));
    recovery.github_lists("recent", "push", &ignored, seconds(5), 202);
    for hours in [2, 24, 71, 73] {
        let ago = time::Duration::hours(hours);
        recovery.github_lists(&format!("{hours}-hours"), "push", &ignored, ago, 202);
    }
    assert_eq!(recovery.sweep().await.scanned, 4);
    assert_eq!(recovery.sweep().await.scanned, 1);
    let requests = recovery.harness.mock_state.recorded().await;
    assert_eq!(Recovery::requests_of(&requests, "/app/hook/deliveries"), 5 + 2);

    let hook = &recovery.harness.mock_state.hook;
    *hook.payload_failure.lock().unwrap() = Some(http::StatusCode::BAD_GATEWAY);
    let head = "e".repeat(40);
    recovery.github_lists("held", "push", &push(None, &head), seconds(5), 502);
    let failed = recovery.sweep().await;
    assert_eq!((failed.missed, failed.failed), (1, 1));
    let hook = &recovery.harness.mock_state.hook;
    *hook.payload_failure.lock().unwrap() = None;
    assert_eq!(recovery.sweep().await.recovered, 1);
    assert_eq!(recovery.heads().await, [head]);
}

#[tokio::test]
async fn a_missed_delivery_with_no_usable_payload_is_recorded_and_not_asked_for_again() {
    let mut recovery = Recovery::start().await;
    let too_big = features::github::WEBHOOK_PAYLOAD_BYTES_MAX;
    recovery.github_lists("empty", "push", &serde_json::Value::Null, seconds(5), 502);
    let mut padded = push(None, &"d".repeat(40));
    padded["padding"] = "x".repeat(too_big).into();
    recovery.github_lists("big", "push", &padded, seconds(4), 502);
    let mut malformed = push(None, &"d".repeat(40));
    malformed["after"] = "not-a-commit".into();
    recovery.github_lists("malformed", "push", &malformed, seconds(3), 502);

    let swept = recovery.sweep().await;
    assert_eq!((swept.missed, swept.unrecoverable, swept.recovered), (3, 2, 1));
    for (guid, reason) in [("empty", "no payload"), ("big", "bytes"), ("malformed", "commit")] {
        let (status, recorded) = recovery.recorded(guid).await;
        assert_eq!(status, "bad_request", "{guid}");
        assert!(recorded.contains(reason), "{guid}: {recorded}");
    }
    assert_eq!(recovery.sweep().await.missed, 0);
    assert_eq!(recovery.runs().await.len(), 0);
}

#[tokio::test]
async fn a_listing_that_fails_midway_still_recovers_what_it_found_and_later_the_rest() {
    let mut recovery = Recovery::start().await;
    let (newer, older) = ("1".repeat(40), "2".repeat(40));
    let (newer_pull, older_pull) = (own_pull_request(17, &newer), own_pull_request(18, &older));
    recovery.github_lists("newer", "pull_request", &newer_pull, seconds(5), 502);
    let two_days = time::Duration::days(2);
    recovery.github_lists("older", "pull_request", &older_pull, two_days, 502);
    let hook = &recovery.harness.mock_state.hook;
    hook.page_max.store(1, std::sync::atomic::Ordering::SeqCst);
    hook.fail_next_pages.store(true, std::sync::atomic::Ordering::SeqCst);

    let cut_short = recovery.sweep().await;
    assert_eq!((cut_short.scanned, cut_short.recovered), (1, 1));
    assert_eq!(recovery.heads().await, std::slice::from_ref(&newer));

    let hook = &recovery.harness.mock_state.hook;
    hook.fail_next_pages.store(false, std::sync::atomic::Ordering::SeqCst);
    let resumed = recovery.sweep().await;
    assert_eq!((resumed.scanned, resumed.missed, resumed.recovered), (2, 1, 1));
    assert_eq!(recovery.heads().await, [newer, older]);
}

#[tokio::test]
async fn a_delivery_that_keeps_failing_does_not_make_each_sweep_scan_all_three_days() {
    let mut recovery = Recovery::start().await;
    let head = "1".repeat(40);
    recovery.github_lists("held", "push", &push(None, &head), time::Duration::hours(3), 502);
    let answered = push(None, &"2".repeat(40));
    for hours in [1, 24, 48] {
        let ago = time::Duration::hours(hours);
        recovery.github_lists(&format!("{hours}-hours"), "push", &answered, ago, 202);
    }
    let hook = &recovery.harness.mock_state.hook;
    *hook.payload_failure.lock().unwrap() = Some(http::StatusCode::BAD_GATEWAY);
    let first = recovery.sweep().await;
    assert_eq!((first.scanned, first.failed), (4, 1));
    let second = recovery.sweep().await;
    assert_eq!((second.scanned, second.failed), (2, 1));

    let hook = &recovery.harness.mock_state.hook;
    *hook.payload_failure.lock().unwrap() = None;
    assert_eq!(recovery.sweep().await.recovered, 1);
    assert_eq!(recovery.heads().await, [head]);
}

struct RecordedMeanwhile {
    client: tokio_postgres::Client,
    delivered_at: time::OffsetDateTime,
}

impl features::webhook_recovery::HookDeliveries for RecordedMeanwhile {
    fn list_hook_deliveries<'a>(
        &'a self,
        _cursor: Option<&'a database::queries::github_webhook_deliveries::WebhookRecoveryCursor>,
    ) -> features::webhook_recovery::HookAnswer<'a, features::webhook_recovery::HookDeliveryPage>
    {
        let guid =
            database::queries::github_webhook_deliveries::WebhookDeliveryId::parse("meanwhile")
                .unwrap();
        let event =
            database::queries::github_webhook_deliveries::WebhookEventName::parse("push").unwrap();
        let delivery = features::webhook_recovery::HookDelivery {
            repository_id: None,
            id: 1,
            guid,
            event,
            action: None,
            delivered_at: self.delivered_at,
            status_code: None,
        };
        Box::pin(async move {
            Ok(features::webhook_recovery::HookDeliveryPage {
                deliveries: vec![delivery],
                next_cursor: None,
            })
        })
    }

    fn fetch_hook_payload(&self, _id: u64) -> features::webhook_recovery::HookAnswer<'_, Vec<u8>> {
        Box::pin(async move {
            self.client
                .batch_execute(
                    "INSERT INTO github_webhook_deliveries (delivery_id, event_name, received_at)
                     VALUES ('meanwhile', 'push', now())",
                )
                .await
                .unwrap();
            let gone = "no payload".to_owned();
            Err(features::webhook_recovery::HookDeliveryError::Unusable(gone))
        })
    }
}

#[tokio::test]
async fn a_delivery_recorded_while_its_payload_is_fetched_is_not_reported_lost() {
    let mut recovery = Recovery::start().await;
    let (client, connection) =
        tokio_postgres::connect(recovery.harness.test_database.url(), tokio_postgres::NoTls)
            .await
            .unwrap();
    tokio::spawn(connection);
    let delivered_at = recovery.harness.public_db.now().get() - seconds(5);
    recovery.sweeper = features::webhook_recovery::Sweeper::new(
        recovery.harness.public_db.pool(),
        std::sync::Arc::new(RecordedMeanwhile { client, delivered_at }),
        std::sync::Arc::new(features::github::TrustedSenders::default_owner()),
    );
    let swept = recovery.sweep().await;
    assert_eq!((swept.missed, swept.unrecoverable, swept.failed), (1, 0, 0));
    assert_eq!(recovery.sweep().await.missed, 0);
}

fn checklist(number: u64, head: &str, action: &str, second: u8, body: &str) -> serde_json::Value {
    let mut payload = own_pull_request(number, head);
    payload["action"] = action.into();
    let pr = &mut payload["pull_request"];
    pr["state"] = if action == "closed" { "closed" } else { "open" }.into();
    pr["updated_at"] = format!("2026-12-28T00:00:{second:02}Z").into();
    pr["body"] = body.into();
    pr["draft"] = true.into();
    payload
}

async fn set_before_merge(harness: &crate::serve::github_tests::WalkingHarness, enabled: bool) {
    configure_checklist(harness, enabled, "gate").await;
}

async fn configure_checklist(
    harness: &crate::serve::github_tests::WalkingHarness,
    enabled: bool,
    mode: &str,
) {
    let repo = crate::serve::github_tests::REPO_ID;
    let installation = crate::serve::github_tests::INSTALLATION_ID;
    let projects = format!(
        r#"
[[projects]]
repo = "lorenzolfm/garimpo"
github_repo_id = {repo}
installation_id = {installation}
trusted_authors = ["lorenzolfm", "example-bot[bot]"]
default_labels = ["homelab-2"]
mode = "{mode}"
hold_bot_pull_requests = true
before_merge_check = {enabled}
"#
    );
    let result = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&harness.public_db.pool(), &projects),
    )
    .await
    .unwrap();
    assert!(
        matches!(result, features::ci_projects::ReconcileProjectsOutcome::Reconciled(_)),
        "{result:?}"
    );
}

async fn reports(
    harness: &crate::serve::github_tests::WalkingHarness,
    project: i64,
) -> Vec<crate::serve::github_tests::RecordedRequest> {
    crate::serve::github_tests::wait_until_handled::<features::before_merge::Update>(
        &harness.public_db.pool(),
        "project_id",
        &project.to_string(),
    )
    .await;
    harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|request| request.body["name"] == features::before_merge::CHECK_NAME)
        .collect()
}

#[tokio::test]
async fn before_merge_backfills_and_recovers_edits_without_running_ci() {
    let mut recovery = Recovery::start().await;
    let head = "a".repeat(40);
    let open = checklist(7, &head, "opened", 1, "## Before merge\r\n- [ ] create @dir");
    let edit = checklist(7, &head, "edited", 2, "## Before merge\n- [x] done");
    recovery.post("draft", "pull_request", &open).await;
    recovery.github_lists("missed", "pull_request", &edit, seconds(3), 502);
    assert_eq!(recovery.sweep().await.missed, 0);
    assert!(reports(&recovery.harness, recovery.project).await.is_empty());
    recovery.harness.mock_state.open_pulls.lock().await.push(open["pull_request"].clone());
    set_before_merge(&recovery.harness, true).await;
    let checks = reports(&recovery.harness, recovery.project).await;
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].body["head_sha"], head);
    assert_eq!(checks[0].body["conclusion"], "failure");
    assert_eq!(checks[0].body["output"]["summary"], "- #7 — create &#64;dir");
    assert_eq!(recovery.sweep().await.recovered, 1);
    let checks = reports(&recovery.harness, recovery.project).await;
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[1].method, "PATCH");
    assert_eq!(checks[1].body["conclusion"], "success");
    recovery.post("late", "pull_request", &open).await;
    recovery.post("repeat", "pull_request", &edit).await;
    recovery.post("repeat", "pull_request", &edit).await;
    assert_eq!(reports(&recovery.harness, recovery.project).await.len(), 2);
    let clear = checklist(7, &head, "edited", 3, "# Before merging\n* [ ] again");
    recovery.post("clear", "pull_request", &clear).await;
    let checks = reports(&recovery.harness, recovery.project).await;
    assert_eq!(checks[2].path, checks[1].path);
    assert_eq!(checks[2].body["conclusion"], "failure");
    assert_eq!(recovery.runs().await, Vec::<crate::proto::Run>::new());
}

#[tokio::test]
async fn before_merge_tracks_both_heads_when_a_shared_commit_splits() {
    let recovery = Recovery::start().await;
    set_before_merge(&recovery.harness, true).await;
    let head = "a".repeat(40);
    let next = "b".repeat(40);
    let tasks = "# Before merge\n+ [ ] add secret";
    let post = async |id: &str, body: serde_json::Value| {
        assert!(recovery.post(id, "pull_request", &body).await.is_success());
        reports(&recovery.harness, recovery.project).await
    };
    let checks = post("first", checklist(7, &head, "opened", 1, "no section")).await;
    assert_eq!(checks[0].body["conclusion"], "success");
    let checks = post("second", checklist(8, &head, "opened", 2, tasks)).await;
    assert_eq!(checks[1].body["conclusion"], "failure");
    let checks = post("edit", checklist(7, &head, "edited", 3, "")).await;
    assert_eq!(checks[2].body["conclusion"], "failure");
    let checks = post("push", checklist(8, &next, "synchronize", 4, tasks)).await;
    assert_eq!(checks[3].method, "PATCH");
    assert_eq!(checks[3].path, checks[1].path);
    assert_eq!(checks[3].body["conclusion"], "success");
    assert_eq!(checks[4].body["head_sha"], next);
    assert_eq!(checks[4].body["conclusion"], "failure");
    let checks = post("reopen", checklist(7, &next, "reopened", 5, "")).await;
    assert_eq!(checks.last().unwrap().body["conclusion"], "failure");
    let checks = post("close", checklist(8, &next, "closed", 6, tasks)).await;
    assert_eq!(checks.last().unwrap().body["conclusion"], "success");
}

#[tokio::test]
async fn before_merge_reports_for_a_held_bot_and_rerequest_leaves_it_held() {
    let bot = crate::serve::github_tests::HELD_BOT;
    let senders = format!("{bot},lorenzolfm").parse().unwrap();
    let harness =
        crate::serve::github_tests::WalkingHarness::start_with_senders(false, senders).await;
    let mut control =
        crate::serve::github_tests::ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    set_before_merge(&harness, true).await;
    let head = "d".repeat(40);
    let mut payload = checklist(8, &head, "synchronize", 1, "# Before merge\n- [ ] add secret");
    payload["pull_request"]["draft"] = false.into();
    payload["pull_request"]["user"]["login"] = bot.into();
    payload["sender"] = serde_json::json!({"login":bot, "type":"Bot"});
    let response = crate::serve::github_tests::deliver_webhook(
        &harness,
        "pull_request",
        serde_json::to_vec(&payload).unwrap(),
    )
    .await;
    let run = crate::serve::github_tests::accepted_run_id(&response);
    crate::serve::github_tests::assert_run_held(&mut control, run).await;
    let project = crate::serve::github_tests::read_run(&mut control, run).await.project_id;
    let checks = reports(&harness, project).await;
    assert_eq!(checks[0].body["conclusion"], "failure");
    let edit = checklist(8, &head, "edited", 2, "");
    crate::serve::github_tests::deliver_webhook(
        &harness,
        "pull_request",
        serde_json::to_vec(&edit).unwrap(),
    )
    .await;
    let checks = reports(&harness, project).await;
    assert_eq!(checks[1].body["conclusion"], "success");
    let id: i64 = checks[1].path.rsplit('/').next().unwrap().parse().unwrap();
    let rerun = serde_json::json!({
        "action":"rerequested", "check_run":{"id":id, "head_sha":head},
        "repository":edit["repository"], "sender":edit["sender"],
    });
    let answer = crate::serve::github_tests::deliver_webhook(
        &harness,
        "check_run",
        serde_json::to_vec(&rerun).unwrap(),
    )
    .await;
    assert_eq!(answer["status"], "ignored");
    crate::serve::github_tests::assert_run_held(&mut control, run).await;
}

#[tokio::test]
async fn before_merge_finds_a_blocker_on_the_second_page_and_forgets_it_when_disabled() {
    let recovery = Recovery::start().await;
    let head = "c".repeat(40);
    let harness = &recovery.harness;
    let pulls: Vec<_> = (1..=22)
        .map(|number| {
            let body = if number == 22 { "# Before merge\n- [ ] do this" } else { "" };
            checklist(number, &head, "opened", 1, body)["pull_request"].clone()
        })
        .collect();
    *harness.mock_state.open_pulls.lock().await = pulls;
    set_before_merge(harness, true).await;
    let checks = reports(harness, recovery.project).await;
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].body["output"]["summary"], "- #22 — do this");
    set_before_merge(harness, true).await;
    assert_eq!(reports(harness, recovery.project).await.len(), checks.len());
    set_before_merge(harness, false).await;
    harness.mock_state.open_pulls.lock().await.truncate(1);
    set_before_merge(harness, true).await;
    let checks = reports(harness, recovery.project).await;
    let latest = checks.last().unwrap();
    assert_eq!(latest.method, "PATCH");
    assert_eq!(latest.body["conclusion"], "success");
}

#[tokio::test]
async fn before_merge_refreshes_existing_checks_when_the_mode_changes() {
    let recovery = Recovery::start().await;
    let harness = &recovery.harness;
    let open = checklist(7, &"a".repeat(40), "opened", 1, "# Before merge\n- [ ] deploy");
    harness.mock_state.open_pulls.lock().await.push(open["pull_request"].clone());
    for (index, (mode, expected)) in
        [("shadow", "neutral"), ("gate", "failure"), ("shadow", "neutral")].iter().enumerate()
    {
        configure_checklist(harness, true, mode).await;
        let checks = reports(harness, recovery.project).await;
        assert_eq!(checks.len(), index + 1);
        assert_eq!(checks[index].body["conclusion"], *expected);
        if index > 0 {
            assert_eq!(checks[index].method, "PATCH");
        }
    }
}

#[tokio::test]
async fn before_merge_backfills_multiple_pages_of_distinct_heads() {
    let recovery = Recovery::start().await;
    let harness = &recovery.harness;
    let count = u64::from(database::queries::before_merge::HEADS_PER_PAGE.get()) + 1;
    *harness.mock_state.open_pulls.lock().await = (1..=count)
        .map(|number| {
            checklist(number, &format!("{number:040x}"), "opened", 1, "")["pull_request"].clone()
        })
        .collect();
    set_before_merge(harness, true).await;
    let checks = reports(harness, recovery.project).await;
    assert_eq!(checks.len(), usize::try_from(count).unwrap());
    assert_eq!(checks.last().unwrap().body["head_sha"], format!("{count:040x}"));
}

#[tokio::test]
async fn a_restarted_sweeper_uses_persisted_settled_until_instead_of_three_day_window() {
    let mut recovery = Recovery::start().await;
    recovery.harness.mock_state.hook.page_max.store(1, std::sync::atomic::Ordering::SeqCst);
    let ignored = push(None, &"d".repeat(40));
    recovery.github_lists("recent", "push", &ignored, seconds(5), 202);
    for hours in [2, 24, 71] {
        let ago = time::Duration::hours(hours);
        recovery.github_lists(&format!("{hours}-hours"), "push", &ignored, ago, 202);
    }

    assert_eq!(recovery.sweep().await.scanned, 4);

    let github = std::sync::Arc::clone(&recovery.harness.github_client);
    recovery.sweeper = features::webhook_recovery::Sweeper::new(
        recovery.harness.public_db.pool(),
        github,
        std::sync::Arc::new(features::github::TrustedSenders::default_owner()),
    );
    assert_eq!(recovery.sweep().await.scanned, 1);
    let requests = recovery.harness.mock_state.recorded().await;
    assert_eq!(Recovery::requests_of(&requests, "/app/hook/deliveries"), 4 + 2);
}

#[tokio::test]
async fn a_first_sweep_recovers_deliveries_missed_long_before_the_newest_recorded_one() {
    let mut recovery = Recovery::start().await;
    let head = "1".repeat(40);
    recovery.github_lists("missed", "push", &push(None, &head), time::Duration::hours(5), 502);
    recovery
        .client
        .batch_execute(
            "INSERT INTO github_webhook_deliveries (delivery_id, event_name, received_at)
             VALUES ('newest', 'push', now())",
        )
        .await
        .unwrap();

    assert_eq!(recovery.sweep().await.recovered, 1);
    assert_eq!(recovery.heads().await, [head]);
}

#[tokio::test]
async fn a_payload_that_github_refuses_for_now_is_asked_for_again() {
    let mut recovery = Recovery::start().await;
    let head = "1".repeat(40);
    recovery.github_lists("refused", "push", &push(None, &head), seconds(5), 502);
    for status in [http::StatusCode::BAD_REQUEST, http::StatusCode::UNPROCESSABLE_ENTITY] {
        *recovery.harness.mock_state.hook.payload_failure.lock().unwrap() = Some(status);
        let refused = recovery.sweep().await;
        assert_eq!((refused.failed, refused.unrecoverable), (1, 0), "{status}");
    }

    *recovery.harness.mock_state.hook.payload_failure.lock().unwrap() = None;
    assert_eq!(recovery.sweep().await.recovered, 1);
    assert_eq!(recovery.heads().await, [head]);
}

#[tokio::test]
async fn a_truncated_sweep_preserves_settled_until_and_resumes_after_restart() {
    let mut recovery = Recovery::start().await;
    recovery.harness.mock_state.hook.page_max.store(1, std::sync::atomic::Ordering::SeqCst);
    let pages_max = usize::from(features::webhook_recovery::DELIVERY_PAGES_MAX);
    let total = pages_max + 5;
    let ignored = push(None, &"d".repeat(40));
    let missed_head = "e".repeat(40);
    for index in 0..total {
        let ago =
            time::Duration::minutes(10) + time::Duration::seconds(i64::try_from(index).unwrap());
        if index == pages_max + 2 {
            recovery.github_lists("missed-deep", "push", &push(None, &missed_head), ago, 502);
        } else {
            recovery.github_lists(&format!("seen-{index}"), "push", &ignored, ago, 202);
        }
    }

    let first = recovery.sweep().await;
    assert_eq!(
        (first.scanned, first.missed, first.recovered),
        (u32::try_from(pages_max).unwrap(), 0, 0)
    );
    let row = recovery
        .client
        .query_one(
            "SELECT settled_until IS NULL, truncated_cursor IS NOT NULL
             FROM github_webhook_recovery_state",
            &[],
        )
        .await
        .unwrap();
    assert!(row.get::<_, bool>(0));
    assert!(row.get::<_, bool>(1));

    let github = std::sync::Arc::clone(&recovery.harness.github_client);
    recovery.sweeper = features::webhook_recovery::Sweeper::new(
        recovery.harness.public_db.pool(),
        github,
        std::sync::Arc::new(features::github::TrustedSenders::default_owner()),
    );
    let second = recovery.sweep().await;
    assert_eq!((second.scanned, second.missed, second.recovered), (5, 1, 1));
    assert_eq!(recovery.heads().await, [missed_head]);
    let row = recovery
        .client
        .query_one(
            "SELECT settled_until IS NOT NULL, truncated_cursor IS NULL
             FROM github_webhook_recovery_state",
            &[],
        )
        .await
        .unwrap();
    assert!(row.get::<_, bool>(0));
    assert!(row.get::<_, bool>(1));
}

#[tokio::test]
async fn expired_and_invalid_persisted_cursors_fall_back_to_timestamp_scan() {
    let mut recovery = Recovery::start().await;
    let first_head = "1".repeat(40);
    recovery.github_lists("missed-expired", "push", &push(None, &first_head), seconds(20), 502);
    recovery
        .client
        .batch_execute(
            "INSERT INTO github_webhook_recovery_state (
               id, settled_until, truncated_cursor,
               truncated_recorded_at, truncated_settled_until, updated_at
             ) VALUES (
               TRUE, NULL, 'v1_999',
               now() - INTERVAL '4 days', now() - INTERVAL '4 days', now()
             )",
        )
        .await
        .unwrap();

    let after_expired = recovery.sweep().await;
    assert_eq!(after_expired.recovered, 1);
    assert_eq!(recovery.heads().await, std::slice::from_ref(&first_head));

    let second_head = "2".repeat(40);
    recovery.github_lists("missed-invalid", "push", &push(None, &second_head), seconds(10), 502);
    recovery
        .client
        .batch_execute(
            "UPDATE github_webhook_recovery_state
             SET truncated_cursor = 'bad-cursor',
                 truncated_recorded_at = now() - INTERVAL '1 minute',
                 truncated_settled_until = now() - INTERVAL '1 minute'",
        )
        .await
        .unwrap();

    let after_invalid = recovery.sweep().await;
    assert_eq!(after_invalid.recovered, 1);
    assert_eq!(recovery.heads().await, [first_head, second_head]);
    let cleared: bool = recovery
        .client
        .query_one("SELECT truncated_cursor IS NULL FROM github_webhook_recovery_state", &[])
        .await
        .unwrap()
        .get(0);
    assert!(cleared);
}
