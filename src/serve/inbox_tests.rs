type InboxClient =
    crate::proto::loops_service_client::LoopsServiceClient<tonic::transport::Channel>;

pub(super) struct Bench {
    _served: crate::testing::Served,
    session: String,
    pool: database::Pool,
    pub(super) closer: database_runtime::Closer,
    client: tokio_postgres::Client,
    pub(super) inbox: InboxClient,
}

impl Bench {
    fn with_session<T>(&self, message: T) -> tonic::Request<T> {
        crate::serve::schedules_tests::with_bearer(message, &self.session)
    }

    pub(super) async fn start() -> Self {
        let served = crate::testing::Served::start().await.unwrap();
        let (pool, closer, client) = crate::serve::mcp_tests::pool_of(&served.test_database).await;
        crate::serve::mcp_tests::upsert_test_project(&pool, "elo", 1, true).await;
        let (_, session) = crate::serve::schedules_tests::create_admin_session(&served).await;
        let inbox = InboxClient::connect(served.grpc_url.clone()).await.unwrap();
        client
            .batch_execute(
                "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
                     installation_id, default_branch, visibility, trusted_authors_only,
                     trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
                 VALUES (uuidv7(), 'elsewhere', 'acme', 'elsewhere', 987654, 1, 'main', 'private',
                     false, '{}', false, '{}', true, now(), now())",
            )
            .await
            .unwrap();
        Self { _served: served, session, pool, closer, client, inbox }
    }

    pub(super) fn pool(&self) -> &database::Pool {
        &self.pool
    }

    pub(super) fn client(&self) -> &tokio_postgres::Client {
        &self.client
    }

    pub(super) async fn track(&self, tracker: &FakeTracker) -> features::fixes::tracking::Tracked {
        let tracking = features::fixes::tracking::follow(self.pool(), tracker);
        let budget = database::Budget::of(features::fixes::tracking::TRANSACTIONS_MAX);
        database::within(budget, tracking).await.unwrap()
    }
}

pub(super) struct FakeTracker(pub(super) features::fixes::tracking::TrackedIssue);

impl features::fixes::tracking::IssueTracker for FakeTracker {
    fn track_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> features::fixes::tracking::Tracking<'a> {
        assert_eq!(*issue_number, 7);
        Box::pin(std::future::ready(Ok(self.0.clone())))
    }
}

pub(super) async fn add_insight(bench: &Bench, title: &str, fingerprint: &str) -> String {
    let row = bench
        .client()
        .query_one(
            "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, title, action, evidence_json, options_json, confidence, rank_score,
                 baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 state, created_at, updated_at)
             SELECT uuidv7(), id, 'metrics', $2::text, 'run_duration_p95', 'project', $1::text,
                 'Warm the cache', '{}', '[]', 0.5, 7.0, 240.0, now() - INTERVAL '30 days',
                 now() - INTERVAL '1 day', 60, 0.1, 7, 50, 'open', now(), now()
               FROM projects WHERE slug = 'elo'
             RETURNING id",
            &[&title, &fingerprint],
        )
        .await
        .unwrap();
    row.get::<_, i64>(0).to_string()
}

pub(super) fn asks(tray: crate::proto::InboxTray) -> crate::proto::ListInboxRequest {
    crate::proto::ListInboxRequest { tray: tray.into(), ..Default::default() }
}

pub(super) async fn list(
    bench: &Bench,
    request: crate::proto::ListInboxRequest,
) -> Result<crate::proto::ListInboxResponse, tonic::Status> {
    let request = bench.with_session(request);
    Ok(bench.inbox.clone().list_inbox(request).await?.into_inner())
}

async fn count(bench: &Bench) -> (u32, bool) {
    let request = bench.with_session(crate::proto::CountActNowRequest {});
    let found = bench.inbox.clone().count_act_now(request).await.unwrap().into_inner();
    (found.problems, found.is_partial)
}

async fn set_grade(
    bench: &Bench,
    kind: crate::proto::InboxKind,
    id: &str,
    grade: crate::proto::InboxGrade,
) -> Result<crate::proto::SetInboxGradeResponse, tonic::Status> {
    let item = crate::proto::InboxRef { kind: kind.into(), id: id.to_owned() };
    let request = crate::proto::SetInboxGradeRequest { item: Some(item), grade: grade.into() };
    let request = bench.with_session(request);
    Ok(bench.inbox.clone().set_inbox_grade(request).await?.into_inner())
}

#[tokio::test]
async fn the_inbox_names_the_source_whose_sweep_fails_until_it_works_again() {
    let bench = Box::pin(Bench::start()).await;
    let sweep = async || {
        let days = features::insights::BaselineDays::DEFAULT;
        let sweeping = features::insights::suggest::sweep_all_projects(bench.pool(), days);
        let most = features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX;
        Box::pin(database::within(database::Budget::of(most), sweeping)).await
    };
    let checks = async || {
        let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
        inbox.checks.into_iter().next()
    };
    let rename = async |from: &str, to: &str| {
        let sql = format!("ALTER TABLE {from} RENAME TO {to}");
        bench.client().batch_execute(&sql).await.unwrap();
    };
    assert_eq!(checks().await, None, "nothing was checked yet");
    sweep().await.unwrap();
    let worked = checks().await.unwrap();
    assert_eq!(worked.source(), crate::proto::InboxCheckSource::Insights);
    assert_eq!(worked.failure, None);

    rename("workers", "workers_gone").await;
    assert!(sweep().await.is_err());
    let failing = checks().await.unwrap();
    assert_eq!(failing.checked_at, worked.checked_at);
    assert_ne!(failing.failure.unwrap().error, "");
    rename("workers_gone", "workers").await;
    sweep().await.unwrap();
    let again = checks().await.unwrap();
    assert_eq!(again.failure, None);
    assert_ne!(again.checked_at, worked.checked_at);
    bench.closer.close();
}

#[tokio::test]
async fn list_source_checks_requires_auth_and_reads_only_source_checks() {
    let bench = Box::pin(Bench::start()).await;
    let anonymous =
        bench.inbox.clone().list_source_checks(crate::proto::ListSourceChecksRequest {}).await;
    assert_eq!(anonymous.unwrap_err().code(), tonic::Code::Unauthenticated);

    let list_checks = async || {
        let request = bench.with_session(crate::proto::ListSourceChecksRequest {});
        bench.inbox.clone().list_source_checks(request).await.unwrap().into_inner().checks
    };
    assert_eq!(list_checks().await, []);

    let worked = features::checks::worked(bench.pool(), features::checks::Success::Insights);
    database::within(database::Budget::of(1), worked).await;

    bench.client().batch_execute("ALTER TABLE insights RENAME TO insights_gone").await.unwrap();

    let checks = list_checks().await;
    assert_eq!(checks.len(), 1);
    let insights = checks
        .iter()
        .find(|check| check.source() == crate::proto::InboxCheckSource::Insights)
        .expect("insights check is returned");
    assert!(insights.checked_at.is_some());
    assert_eq!(insights.failure, None);
    bench.closer.close();
}

#[tokio::test]
async fn expired_suggestions_show_when_they_stopped() {
    let bench = Box::pin(Bench::start()).await;
    add_insight(&bench, "Slow build", "metrics:slowest-check:build").await;
    bench
        .client()
        .batch_execute(
            "UPDATE insights SET state = 'dismissed', expiry_reason = 'Build is fast again',
         updated_at = now()",
        )
        .await
        .unwrap();
    let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
    assert_eq!(inbox.stopped_total, 1);
    let member = &inbox.stopped[0].members[0];
    assert_eq!(member.state(), crate::proto::InboxState::Stopped);
    assert!(member.stopped_at.is_some());
    assert_eq!(member.stopped_at, member.changed_at);
    bench.closer.close();
}

#[tokio::test]
async fn grading_snoozing_and_archiving_an_insight_update_act_now() {
    let bench = Box::pin(Bench::start()).await;
    let id = add_insight(&bench, "Slow build", "metrics:slowest-check:build").await;
    let kind = crate::proto::InboxKind::Insight;
    let grade = crate::proto::InboxGrade::Critical;
    assert_eq!(set_grade(&bench, kind, &id, grade).await.unwrap().grade(), grade);
    assert_eq!(count(&bench).await, (1, false));
    let item = Some(crate::proto::InboxRef { kind: kind.into(), id });
    let snooze = async |hours| {
        let request =
            bench.with_session(crate::proto::SnoozeInboxItemRequest { item: item.clone(), hours });
        bench.inbox.clone().snooze_inbox_item(request).await
    };
    for hours in [0, 2161] {
        assert_eq!(snooze(hours).await.unwrap_err().code(), tonic::Code::InvalidArgument);
    }
    snooze(2160).await.unwrap();
    snooze(24).await.unwrap();
    assert_eq!(count(&bench).await, (0, false));
    let waiting = list(&bench, asks(crate::proto::InboxTray::Snoozed)).await.unwrap();
    assert_eq!(waiting.snoozed, 1);
    bench.client().batch_execute("UPDATE inbox_deeds SET at=at-interval '25 hours'").await.unwrap();
    assert_eq!(count(&bench).await, (1, false));
    let request = bench.with_session(crate::proto::ArchiveInboxItemRequest {
        item,
        reason: crate::proto::InboxArchiveReason::Expected.into(),
        ..Default::default()
    });
    bench.inbox.clone().archive_inbox_item(request).await.unwrap();
    assert_eq!(count(&bench).await, (0, false));
    bench.closer.close();
}
