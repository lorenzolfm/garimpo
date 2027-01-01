const HEAD_SHA: &str = "1111111111111111111111111111111111111111";
const BOT_TOKEN: &str = "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw";

struct Harness {
    test_database: database::testing::TestDatabase,
    pool: database::Pool,
    cipher: std::sync::Arc<seal::Cipher>,
    client: tokio_postgres::Client,
    project_id: database::types::ProjectId,
    worker_id: database::types::WorkerId,
}

impl Harness {
    async fn start() -> Self {
        let test_database = database::testing::test_database().await;
        let pool = database::testing::pool(
            test_database.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap(),
        )
        .unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);

        let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
            features::ci_projects::upsert_project(
                &pool,
                &database::queries::ci_projects::UpsertProjectInput {
                    slug: database::types::ProjectSlug::try_from("elo").unwrap(),
                    github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                    github_repo: database::types::GithubRepoName::try_from("elo").unwrap(),
                    github_repo_id: database::types::PositiveBigint::try_from(386).unwrap(),
                    installation_id: database::types::PositiveBigint::try_from(387).unwrap(),
                    create_only: false,
                    default_branch: None,
                    visibility: database::types::ProjectVisibility::Public,
                    mode: None,
                    trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                    default_labels: database::types::ci::Labels::empty(),
                    config_override_toml: None,
                    cache_name: None,
                    enabled: true,
                },
            )
            .await
            .unwrap()
        else {
            panic!("the project upserts");
        };

        let issued = features::ci_workers::create_pairing_token(
            &pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_secs(600),
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let features::ci_workers::PairOutcome::Paired { worker, .. } =
            features::ci_workers::pair_worker(
                &pool,
                issued.token.as_str(),
                database::types::WorkerName::try_from("worker-alpha").unwrap(),
                database::types::ci::WorkerTarget::X86_64Linux,
                database::queries::ci_workers::WorkerHardware {
                    cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                    memory_mib: database::types::PositiveInteger::try_from(8_192).unwrap(),
                    disk_free_mib: database::types::NonNegativeBigint::try_from(20_000).unwrap(),
                },
                database::types::ci::WorkerCapabilities::new(
                    database::types::ci::NixCapability::Available { eval_jobs: false },
                    false,
                    false,
                ),
                database::types::ci::Labels::empty(),
                database::types::ci::MaxConcurrency::try_new(4).unwrap(),
                true,
            )
            .await
            .unwrap()
        else {
            panic!("the worker pairs");
        };

        Self {
            test_database,
            pool,
            cipher: std::sync::Arc::new(seal::testing::cipher()),
            client,
            project_id: project.id,
            worker_id: worker.id,
        }
    }

    async fn telegram_channel(&self) -> database::types::NotificationChannelId {
        let outcome = features::notifications::create_project_notification_channel(
            &self.pool,
            &self.cipher,
            None,
            features::notifications::CreateChannelRequest {
                project_id: self.project_id,
                name: database::types::notifications::NotificationChannelName::parse("alerts")
                    .unwrap(),
                target: features::notifications::CreateChannelTarget::Telegram {
                    bot_token: zeroize::Zeroizing::new(BOT_TOKEN.to_owned()),
                    chat_id: database::types::notifications::TelegramChatId::parse("-1001")
                        .unwrap(),
                },
                enabled: true,
                notify_on_failure: true,
                notify_on_recovery: true,
                notify_on_fuzz_crash: true,
                branch_pattern: None,
                trigger_events: Vec::new(),
            },
        )
        .await
        .unwrap();
        let database::queries::notifications::CreateNotificationChannelOutcome::Created(channel) =
            outcome
        else {
            panic!("the channel is created: {outcome:?}");
        };
        channel.id
    }

    async fn trigger_run(&self) -> database::types::RunId {
        let name = database::types::JobName::try_from("unit").unwrap();
        let depends_on = database::types::ci::JobDependencies::parse(Vec::new(), &name).unwrap();
        let created = features::ci_runs::trigger_run(
            &self.pool,
            &database::queries::ci_runs::CreateRunInput {
                project_id: self.project_id,
                trigger: database::queries::ci_runs::RunTrigger::Manual {
                    base_sha: None,
                    inputs: database::types::ci::RunInputs::empty(),
                },
                ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                head_sha: database::types::Commit::try_from(HEAD_SHA).unwrap(),
                actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                jobs: vec![database::queries::ci_runs::NewJobSpec {
                    name,
                    kind: database::types::JobKind::Step,
                    depends_on,
                    required_arch: database::types::WorkerArch::X86_64,
                    required_labels: database::types::ci::Labels::empty(),
                    spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
                    max_attempts: database::types::ci::MaxAttempts::try_new(1).unwrap(),
                    matrix: None,
                    reuse_key: None,
                }],
            },
        )
        .await
        .unwrap();
        let database::queries::ci_runs::CreateRunOutcome::Created(created) = created else {
            panic!("the run is created");
        };
        created.run.id
    }

    async fn finish_run(&self, completion: &database::queries::ci_runs::JobCompletion) -> i64 {
        let run_id = self.trigger_run().await;
        let lease_ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                .unwrap();
        let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased, .. } =
            features::ci_runs::lease_job(
                &self.pool,
                std::sync::Arc::clone(&self.cipher),
                self.worker_id,
                lease_ttl,
            )
            .await
            .unwrap()
        else {
            panic!("the job is leased");
        };
        assert_eq!(leased.run.id, run_id);
        let renewed = features::ci_runs::renew_lease(
            &self.pool,
            self.worker_id,
            leased.job.id,
            leased.lease_id,
            lease_ttl,
            true,
        )
        .await
        .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        let completed = features::ci_runs::complete_job(
            &self.pool,
            self.worker_id,
            leased.job.id,
            leased.lease_id,
            completion,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(matches!(
            completed,
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
        ));
        *run_id
    }

    async fn insert_fuzz_run(&self, states: &[&str]) -> database::types::RunId {
        let row = self
            .client
            .query_one(
                "INSERT INTO runs (
                   public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
                   version, created_at, started_at, updated_at
                 ) VALUES (
                   uuidv7(), $1, 'schedule', 'refs/heads/main', $2::text, 'lorenzolfm', 'running',
                   1, now() - interval '9 minutes', now() - interval '9 minutes', now()
                 ) RETURNING id::bigint",
                &[&*self.project_id, &HEAD_SHA],
            )
            .await
            .unwrap();
        let run_id: i64 = row.get(0);
        for (index, state) in states.iter().enumerate() {
            let columns = match *state {
                "crashed" => "now() - interval '8 minutes', NULL, now(), NULL",
                "stopping" => {
                    "now() - interval '8 minutes', now() - interval '2 minutes', NULL,
                     now() - interval '1 minute'"
                },
                other => panic!("a fuzz job in state {other}"),
            };
            self.client
                .batch_execute(&format!(
                    "INSERT INTO jobs (
                       public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                       spec_json, state, attempt, max_attempts, worker_id, lease_id,
                       summary_json, created_at, updated_at,
                       started_at, stopping_at, finished_at, lease_expires_at
                     ) VALUES (
                       uuidv7(), {run_id}, 'fuzz:t{index}', 'fuzz', '{{}}', 'x86_64', '{{}}',
                       '{{}}', '{state}', 1, 1, {worker_id}, 1,
                       '{{}}', now() - interval '9 minutes', now(), {columns}
                     );",
                    worker_id = *self.worker_id,
                ))
                .await
                .unwrap();
        }
        database::types::RunId::try_from(run_id).unwrap()
    }

    async fn queued(&self) -> Vec<(i64, String)> {
        self.client
            .query(
                "SELECT (payload->>'run_id')::bigint, payload->>'event' FROM outbox
                 WHERE address::text = 'deliver-notification' ORDER BY id",
                &[],
            )
            .await
            .unwrap()
            .iter()
            .map(|row| (row.get(0), row.get(1)))
            .collect()
    }
}

fn succeeded() -> database::queries::ci_runs::JobCompletion {
    database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None }
}

fn failed() -> database::queries::ci_runs::JobCompletion {
    database::queries::ci_runs::JobCompletion::Failed {
        exit_code: std::num::NonZeroI32::new(1),
        summary_markdown: None,
    }
}

async fn cancel_run(harness: &Harness, run_id: database::types::RunId) {
    let cancelled = features::ci_runs::cancel_run(
        &harness.pool,
        run_id,
        database::types::RunCancelReason::UserRequested,
    )
    .await
    .unwrap();
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
}

#[tokio::test]
async fn a_success_recovers_only_from_the_last_run_that_concluded() {
    let harness = Harness::start().await;
    harness.telegram_channel().await;

    let first_failed = harness.finish_run(&failed()).await;
    let recovered = harness.finish_run(&succeeded()).await;
    harness.finish_run(&succeeded()).await;
    harness.finish_run(&succeeded()).await;
    let failed_again = harness.finish_run(&failed()).await;
    let superseded = harness.trigger_run().await;
    cancel_run(&harness, superseded).await;
    let recovered_past_a_cancel = harness.finish_run(&succeeded()).await;

    assert_eq!(
        harness.queued().await,
        [
            (first_failed, "run_failed".to_owned()),
            (recovered, "run_recovered".to_owned()),
            (failed_again, "run_failed".to_owned()),
            (recovered_past_a_cancel, "run_recovered".to_owned()),
        ]
    );
}

#[tokio::test]
async fn a_fuzz_crash_alerts_when_the_scheduler_or_a_cancel_ends_its_run() {
    let harness = Harness::start().await;
    harness.telegram_channel().await;

    let preempted = harness.insert_fuzz_run(&["crashed", "crashed", "stopping"]).await;
    let tick = features::batch::tick_batch_scheduler(&harness.pool).await.unwrap();
    assert_eq!(tick.preempted, 1);

    let cancelled = harness.insert_fuzz_run(&["crashed", "crashed", "stopping"]).await;
    cancel_run(&harness, cancelled).await;

    assert_eq!(
        harness.queued().await,
        [(*preempted, "fuzz_crash".to_owned()), (*cancelled, "fuzz_crash".to_owned())]
    );
}

async fn stored_target(
    harness: &Harness,
    channel_id: database::types::NotificationChannelId,
) -> features::notifications::DeliveryTarget {
    let project_id = harness.project_id;
    let stored = harness
        .pool
        .read(async move |connection| {
            database::queries::notifications::get_stored_notification_channel(
                connection, project_id, channel_id,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::notifications::GetStoredNotificationChannelOutcome::Found(stored) =
        stored
    else {
        panic!("the channel is stored");
    };
    features::notifications::decrypt_delivery_target(&harness.cipher, &stored.target).unwrap()
}

async fn update(
    harness: &Harness,
    channel_id: database::types::NotificationChannelId,
    rotate_target: Option<&str>,
    telegram_chat_id: Option<&str>,
    signing_secret: features::notifications::SigningSecretChange,
) -> Result<
    database::queries::notifications::UpdateNotificationChannelOutcome,
    features::notifications::NotificationError,
> {
    features::notifications::update_project_notification_channel(
        &harness.pool,
        &harness.cipher,
        None,
        features::notifications::UpdateChannelRequest {
            project_id: harness.project_id,
            channel_id,
            name: database::types::notifications::NotificationChannelName::parse("renamed")
                .unwrap(),
            rotate_target: rotate_target.map(|raw| zeroize::Zeroizing::new(raw.to_owned())),
            telegram_chat_id: telegram_chat_id
                .map(|raw| database::types::notifications::TelegramChatId::parse(raw).unwrap()),
            signing_secret,
            enabled: true,
            notify_on_failure: true,
            notify_on_recovery: false,
            notify_on_fuzz_crash: false,
            branch_pattern: None,
            trigger_events: vec![database::types::RunTriggerEvent::Idle],
        },
    )
    .await
}

#[tokio::test]
async fn a_telegram_update_keeps_what_it_omits_and_refuses_a_signing_secret() {
    let harness = Harness::start().await;
    let channel_id = harness.telegram_channel().await;

    let moved = update(
        &harness,
        channel_id,
        None,
        Some("@garimpo_alerts"),
        features::notifications::SigningSecretChange::Keep,
    )
    .await
    .unwrap();
    let database::queries::notifications::UpdateNotificationChannelOutcome::Updated(moved) = moved
    else {
        panic!("the channel is updated: {moved:?}");
    };
    assert_eq!(moved.target_preview.as_str(), "api.telegram.org · chat @garimpo_alerts");
    assert_eq!(moved.trigger_events, [database::types::RunTriggerEvent::Idle]);

    let features::notifications::DeliveryTarget::Telegram { bot_token, chat_id } =
        stored_target(&harness, channel_id).await
    else {
        panic!("the channel stays on Telegram");
    };
    assert_eq!(*bot_token, BOT_TOKEN);
    assert_eq!(chat_id.as_str(), "@garimpo_alerts");

    let refused = update(
        &harness,
        channel_id,
        None,
        None,
        features::notifications::SigningSecretChange::Clear,
    )
    .await;
    assert!(matches!(refused, Err(features::notifications::NotificationError::Validation(_))));
}

#[tokio::test]
async fn a_webhook_rotates_its_url_and_secret_and_records_each_delivery() {
    let harness = Harness::start().await;
    let created = features::notifications::create_project_notification_channel(
        &harness.pool,
        &harness.cipher,
        None,
        features::notifications::CreateChannelRequest {
            project_id: harness.project_id,
            name: database::types::notifications::NotificationChannelName::parse("hook").unwrap(),
            target: features::notifications::CreateChannelTarget::Webhook {
                url: zeroize::Zeroizing::new("https://hooks.example.com/a".to_owned()),
                signing_secret: Some(zeroize::Zeroizing::new(b"first".to_vec())),
            },
            enabled: true,
            notify_on_failure: true,
            notify_on_recovery: false,
            notify_on_fuzz_crash: false,
            branch_pattern: None,
            trigger_events: Vec::new(),
        },
    )
    .await
    .unwrap();
    let database::queries::notifications::CreateNotificationChannelOutcome::Created(created) =
        created
    else {
        panic!("the channel is created: {created:?}");
    };
    assert_eq!(created.last_delivery, None);

    for (rotated, change, url, secret) in [
        (
            Some("https://hooks.example.com/b"),
            features::notifications::SigningSecretChange::Keep,
            "https://hooks.example.com/b",
            Some(&b"first"[..]),
        ),
        (
            None,
            features::notifications::SigningSecretChange::Replace(zeroize::Zeroizing::new(
                b"second".to_vec(),
            )),
            "https://hooks.example.com/b",
            Some(&b"second"[..]),
        ),
        (
            None,
            features::notifications::SigningSecretChange::Clear,
            "https://hooks.example.com/b",
            None,
        ),
    ] {
        let updated = update(&harness, created.id, rotated, None, change).await.unwrap();
        let database::queries::notifications::UpdateNotificationChannelOutcome::Updated(updated) =
            updated
        else {
            panic!("the channel is updated: {updated:?}");
        };
        assert_eq!(
            updated.target,
            database::queries::notifications::ChannelTargetMeta::Webhook {
                has_signing_secret: secret.is_some(),
            }
        );
        let features::notifications::DeliveryTarget::Webhook { url: stored, signing_secret } =
            stored_target(&harness, created.id).await
        else {
            panic!("the channel stays a webhook");
        };
        assert_eq!(*stored, url);
        assert_eq!(signing_secret.as_deref().map(Vec::as_slice), secret);
    }

    let status =
        |code: u16| database::types::notifications::DeliveryHttpStatus::try_from(code).unwrap();
    for outcome in [
        database::queries::notifications::DeliveryOutcome::Failed {
            http_status: None,
            error: "DNS resolution failed".to_owned(),
        },
        database::queries::notifications::DeliveryOutcome::Failed {
            http_status: Some(status(999)),
            error: "HTTP 999".to_owned(),
        },
        database::queries::notifications::DeliveryOutcome::Succeeded { http_status: status(204) },
    ] {
        let (channel_id, delivered) = (created.id, outcome.clone());
        let recorded = harness
            .pool
            .write(async move |connection| {
                database::queries::notifications::record_notification_delivery(
                    connection, channel_id, &delivered,
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(
            recorded,
            database::queries::notifications::RecordNotificationDeliveryOutcome::Recorded
        );
        let listed = features::notifications::list_project_notification_channels(
            &harness.pool,
            harness.project_id,
        )
        .await
        .unwrap();
        let database::queries::notifications::ListNotificationChannelsOutcome::Listed(listed) =
            listed
        else {
            panic!("the project is found");
        };
        assert_eq!(listed[0].last_delivery.as_ref().map(|last| &last.outcome), Some(&outcome));
    }
}

#[derive(Debug)]
struct RecordedQuery {
    operation: String,
    file: String,
}

async fn capture_queries<F, T>(future: F) -> (T, Vec<RecordedQuery>)
where
    F: std::future::Future<Output = T>,
{
    use opentelemetry::trace::TracerProvider as _;
    use tracing::Instrument as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let exporter = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_max_events_per_span(u32::MAX)
        .with_simple_exporter(exporter.clone())
        .build();
    let tracer = provider.tracer("notifications-test");
    let subscriber =
        tracing_subscriber::registry().with(tracing_opentelemetry::layer().with_tracer(tracer));
    let dispatch = tracing::Dispatch::new(subscriber);

    let output = tracing::instrument::WithSubscriber::with_subscriber(
        async move {
            let span = tracing::info_span!("capture_queries");
            future.instrument(span).await
        },
        dispatch,
    )
    .await;
    provider.force_flush().unwrap();

    let spans = exporter.get_finished_spans().unwrap();
    let mut queries = Vec::new();
    for span in spans {
        for event in span.events.events {
            let file = event
                .attributes
                .iter()
                .find(|kv| kv.key.as_str() == "code.file.path")
                .map(|kv| kv.value.as_str().into_owned());
            if let Some(file) = file {
                queries.push(RecordedQuery { operation: event.name.into_owned(), file });
            }
        }
    }
    (output, queries)
}

fn notification_queries(queries: &[RecordedQuery]) -> Vec<&RecordedQuery> {
    queries.iter().filter(|query| query.file.ends_with("queries/notifications.rs")).collect()
}

fn outbox_inserts(queries: &[RecordedQuery]) -> Vec<&RecordedQuery> {
    queries
        .iter()
        .filter(|query| query.file.ends_with("queries/outbox.rs") && query.operation == "INSERT")
        .collect()
}

impl Harness {
    async fn create_channel(
        &self,
        name: &str,
        notify_on_failure: bool,
        notify_on_recovery: bool,
        notify_on_fuzz_crash: bool,
        branch_pattern: Option<&str>,
        trigger_events: Vec<database::types::RunTriggerEvent>,
    ) -> database::types::NotificationChannelId {
        let outcome = features::notifications::create_project_notification_channel(
            &self.pool,
            &self.cipher,
            None,
            features::notifications::CreateChannelRequest {
                project_id: self.project_id,
                name: database::types::notifications::NotificationChannelName::parse(name).unwrap(),
                target: features::notifications::CreateChannelTarget::Telegram {
                    bot_token: zeroize::Zeroizing::new(BOT_TOKEN.to_owned()),
                    chat_id: database::types::notifications::TelegramChatId::parse("-1001")
                        .unwrap(),
                },
                enabled: true,
                notify_on_failure,
                notify_on_recovery,
                notify_on_fuzz_crash,
                branch_pattern: branch_pattern
                    .map(|raw| database::types::ci::BranchPattern::parse(raw).unwrap()),
                trigger_events,
            },
        )
        .await
        .unwrap();
        let database::queries::notifications::CreateNotificationChannelOutcome::Created(channel) =
            outcome
        else {
            panic!("the channel is created: {outcome:?}");
        };
        channel.id
    }

    async fn lease_one_job(&self) -> database::queries::ci_runs::LeasedJob {
        let lease_ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                .unwrap();
        let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased, .. } =
            features::ci_runs::lease_job(
                &self.pool,
                std::sync::Arc::clone(&self.cipher),
                self.worker_id,
                lease_ttl,
            )
            .await
            .unwrap()
        else {
            panic!("the job is leased");
        };
        let renewed = features::ci_runs::renew_lease(
            &self.pool,
            self.worker_id,
            leased.job.id,
            leased.lease_id,
            lease_ttl,
            true,
        )
        .await
        .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        *leased
    }

    async fn insert_expired_running_run(&self, index: usize) -> database::types::RunId {
        let row = self
            .client
            .query_one(
                "INSERT INTO runs (
                   public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
                   version, created_at, started_at, updated_at
                 ) VALUES (
                   uuidv7(), $1, 'manual', 'refs/heads/main', $2::text, 'lorenzolfm', 'running',
                   1, now() - interval '10 minutes', now() - interval '10 minutes', now()
                 ) RETURNING id::bigint",
                &[&*self.project_id, &HEAD_SHA],
            )
            .await
            .unwrap();
        let run_id: i64 = row.get(0);
        self.client
            .batch_execute(&format!(
                "INSERT INTO jobs (
                   public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                   spec_json, state, attempt, max_attempts, worker_id, lease_id,
                   summary_json, created_at, updated_at,
                   started_at, lease_expires_at
                 ) VALUES (
                   uuidv7(), {run_id}, 'step-{index}', 'step', '{{}}', 'x86_64', '{{}}',
                   '{{}}', 'running', 100, 100, {worker_id}, 100,
                   '{{}}', now() - interval '10 minutes', now(),
                   now() - interval '9 minutes', now() - interval '5 minutes'
                 );",
                worker_id = *self.worker_id,
            ))
            .await
            .unwrap();
        database::types::RunId::try_from(run_id).unwrap()
    }

    async fn insert_concluded_run(
        &self,
        ref_name: &str,
        trigger_event: &str,
        state: &str,
    ) -> database::types::RunId {
        let row = self
            .client
            .query_one(
                "INSERT INTO runs (
                   public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
                   version, created_at, started_at, finished_at, updated_at
                 ) VALUES (
                   uuidv7(), $1, $2::text::run_trigger_event, $3::text, $4::text, 'lorenzolfm',
                   $5::text::run_state, 1, now() - interval '5 minutes',
                   now() - interval '4 minutes', now(), now()
                 ) RETURNING id::bigint",
                &[&*self.project_id, &trigger_event, &ref_name, &HEAD_SHA, &state],
            )
            .await
            .unwrap();
        let run_id: i64 = row.get(0);
        database::types::RunId::try_from(run_id).unwrap()
    }
}

#[tokio::test]
async fn single_run_with_no_enabled_channels_executes_one_notification_query() {
    let harness = Harness::start().await;
    harness.trigger_run().await;
    let leased = harness.lease_one_job().await;

    let (completed, queries) = capture_queries(Box::pin(features::ci_runs::complete_job(
        &harness.pool,
        harness.worker_id,
        leased.job.id,
        leased.lease_id,
        &failed(),
        None,
        None,
    )))
    .await;
    assert!(matches!(
        completed.unwrap(),
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));

    let notif = notification_queries(&queries);
    assert_eq!(notif.len(), 1, "expected 1 notification query, got {notif:?}");
    assert_eq!(outbox_inserts(&queries).len(), 0);
    assert_eq!(harness.queued().await, []);
}

#[tokio::test]
async fn single_run_skips_crash_and_recovery_queries_when_matching_channels_do_not_need_them() {
    let harness = Harness::start().await;
    harness.create_channel("failure-only", true, false, false, None, Vec::new()).await;

    harness.trigger_run().await;
    let leased = harness.lease_one_job().await;
    let (completed, queries) = capture_queries(Box::pin(features::ci_runs::complete_job(
        &harness.pool,
        harness.worker_id,
        leased.job.id,
        leased.lease_id,
        &failed(),
        None,
        None,
    )))
    .await;
    assert!(matches!(
        completed.unwrap(),
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));
    let notif = notification_queries(&queries);
    assert_eq!(notif.len(), 2, "expected channel + run meta queries only, got {notif:?}");
    assert_eq!(outbox_inserts(&queries).len(), 1);

    harness.trigger_run().await;
    let leased_ok = harness.lease_one_job().await;
    let (completed_ok, queries_ok) = capture_queries(Box::pin(features::ci_runs::complete_job(
        &harness.pool,
        harness.worker_id,
        leased_ok.job.id,
        leased_ok.lease_id,
        &succeeded(),
        None,
        None,
    )))
    .await;
    assert!(matches!(
        completed_ok.unwrap(),
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));
    let notif_ok = notification_queries(&queries_ok);
    assert_eq!(notif_ok.len(), 2, "succeeded run without recovery channel skips prior-run query");
    assert_eq!(outbox_inserts(&queries_ok).len(), 0);
}

#[tokio::test]
async fn startup_marks_silent_workers_offline_without_ending_leases_or_notifying() {
    let harness = Harness::start().await;
    harness.telegram_channel().await;
    let run_id = harness.insert_expired_running_run(0).await;
    let now = harness.pool.read(async |connection| Ok(connection.now().get())).await.unwrap();
    let later = database::testing::pool_with_clock(
        harness.test_database.url(),
        std::num::NonZeroU16::MIN,
        database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap(),
        std::sync::Arc::new(move || now + time::Duration::MINUTE),
    )
    .unwrap();

    let startup = features::ci_runs::reap_stale_workers(&later).await.unwrap();
    assert_eq!(startup.offline_workers, 1);
    assert_eq!(startup.expired_leases, 0);
    assert_eq!(harness.queued().await, []);

    let reaped = features::ci_runs::reap_stale(&later).await.unwrap();
    assert_eq!(reaped.offline_workers, 0);
    assert_eq!(reaped.expired_leases, 1);
    assert_eq!(harness.queued().await, [(*run_id, "run_failed".to_owned())]);
}

#[tokio::test]
async fn bulk_reap_of_32_runs_executes_constant_notification_queries() {
    let harness_zero = Harness::start().await;
    for index in 0..32 {
        harness_zero.insert_expired_running_run(index).await;
    }
    let (reaped_zero, queries_zero) =
        capture_queries(features::ci_runs::reap_stale(&harness_zero.pool)).await;
    let reaped_zero = reaped_zero.unwrap();
    assert_eq!(reaped_zero.expired_leases, 32);
    let notif_zero = notification_queries(&queries_zero);
    assert_eq!(notif_zero.len(), 2, "32-run zero-channel batch must run 2 queries: {notif_zero:?}");
    assert_eq!(outbox_inserts(&queries_zero).len(), 0);

    let harness_active = Harness::start().await;
    harness_active.telegram_channel().await;
    let mut expected_run_ids = Vec::with_capacity(32);
    for index in 0..32 {
        expected_run_ids.push(*harness_active.insert_expired_running_run(index).await);
    }
    let (reaped_active, queries_active) =
        capture_queries(features::ci_runs::reap_stale(&harness_active.pool)).await;
    let reaped_active = reaped_active.unwrap();
    assert_eq!(reaped_active.expired_leases, 32);
    let notif_active = notification_queries(&queries_active);
    assert!(
        notif_active.len() <= 4,
        "32-run active batch must run at most 4 notification reads, got {}: {notif_active:?}",
        notif_active.len()
    );
    assert_eq!(outbox_inserts(&queries_active).len(), 1);
    let queued = harness_active.queued().await;
    assert_eq!(queued.len(), 32);
    assert!(queued.iter().all(|(_, event)| event == "run_failed"));
    let mut queued_ids: Vec<i64> = queued.iter().map(|(id, _)| *id).collect();
    queued_ids.sort_unstable();
    expected_run_ids.sort_unstable();
    assert_eq!(queued_ids, expected_run_ids);
}

#[tokio::test]
async fn bulk_tick_batch_scheduler_and_revoke_worker_use_constant_notification_queries() {
    let harness = Harness::start().await;
    harness.telegram_channel().await;

    let mut fuzz_ids = Vec::new();
    for _ in 0..6 {
        fuzz_ids.push(*harness.insert_fuzz_run(&["crashed", "stopping"]).await);
    }
    let (tick, tick_queries) =
        capture_queries(features::batch::tick_batch_scheduler(&harness.pool)).await;
    let tick = tick.unwrap();
    assert_eq!(tick.preempted, 6);
    let tick_notif = notification_queries(&tick_queries);
    assert!(
        (2..=4).contains(&tick_notif.len()),
        "batch tick must run O(1) notification queries, got {}: {tick_notif:?}",
        tick_notif.len()
    );
    assert_eq!(outbox_inserts(&tick_queries).len(), 1);

    let mut revoke_ids = Vec::new();
    for index in 0..6 {
        revoke_ids.push(*harness.insert_expired_running_run(index).await);
    }
    let (revoked, revoke_queries) =
        capture_queries(features::ci_workers::revoke_worker(&harness.pool, harness.worker_id))
            .await;
    assert!(matches!(
        revoked.unwrap(),
        database::queries::ci_workers::RevokeWorkerOutcome::Revoked(_)
    ));
    let revoke_notif = notification_queries(&revoke_queries);
    assert!(
        (2..=4).contains(&revoke_notif.len()),
        "worker revoke must run O(1) notification queries, got {}: {revoke_notif:?}",
        revoke_notif.len()
    );
    assert_eq!(outbox_inserts(&revoke_queries).len(), 1);

    let queued = harness.queued().await;
    assert_eq!(queued.len(), 12);
    assert_eq!(queued.iter().filter(|(_, event)| event == "fuzz_crash").count(), 6);
    assert_eq!(queued.iter().filter(|(_, event)| event == "run_failed").count(), 6);
}

#[tokio::test]
async fn regression_filtering_branch_trigger_cancelled_and_batch_recovery_precedence() {
    let harness = Harness::start().await;
    harness
        .create_channel(
            "release-push-only",
            true,
            true,
            true,
            Some("refs/heads/release/*"),
            vec![database::types::RunTriggerEvent::Push],
        )
        .await;
    harness
        .create_channel(
            "main-manual-only",
            true,
            true,
            false,
            Some("refs/heads/main"),
            vec![database::types::RunTriggerEvent::Manual],
        )
        .await;

    let failed_main = harness.finish_run(&failed()).await;
    let cancelled_main = harness.trigger_run().await;
    cancel_run(&harness, cancelled_main).await;
    let recovered_main = harness.finish_run(&succeeded()).await;

    assert_eq!(
        harness.queued().await,
        [(failed_main, "run_failed".to_owned()), (recovered_main, "run_recovered".to_owned())]
    );

    let prior_failed =
        harness.insert_concluded_run("refs/heads/release/v1", "push", "failed").await;
    let first_ok = harness.insert_concluded_run("refs/heads/release/v1", "push", "succeeded").await;
    let second_ok =
        harness.insert_concluded_run("refs/heads/release/v1", "push", "succeeded").await;
    assert!(*prior_failed < *first_ok && *first_ok < *second_ok);

    let states = harness
        .pool
        .write(async move |connection| {
            database::queries::notifications::load_previous_concluded_states(
                connection,
                &[first_ok, second_ok],
            )
            .await
        })
        .await
        .unwrap();
    let by_id: std::collections::HashMap<_, _> =
        states.into_iter().map(|entry| (entry.run_id, entry.previous_state)).collect();
    assert_eq!(
        by_id.get(&first_ok),
        Some(&database::queries::notifications::ConcludedRunState::Failed)
    );
    assert_eq!(
        by_id.get(&second_ok),
        Some(&database::queries::notifications::ConcludedRunState::Succeeded)
    );
}

#[tokio::test]
async fn release_unstarted_lease_with_no_channels_executes_one_notification_query() {
    let harness = Harness::start().await;
    let run_row = harness
        .client
        .query_one(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
               version, created_at, started_at, updated_at
             ) VALUES (
               uuidv7(), $1, 'manual', 'refs/heads/main', $2::text, 'lorenzolfm', 'running',
               1, now() - interval '2 minutes', now() - interval '2 minutes', now()
             ) RETURNING id::bigint",
            &[&*harness.project_id, &HEAD_SHA],
        )
        .await
        .unwrap();
    let run_id: i64 = run_row.get(0);
    let job_row = harness
        .client
        .query_one(
            "INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, worker_id, lease_id,
               summary_json, created_at, updated_at, lease_expires_at
             ) VALUES (
               uuidv7(), $1, 'unit', 'step', '{}', 'x86_64', '{}',
               '{}', 'leased', 100, 100, $2, 1,
               '{}', now() - interval '2 minutes', now(), now() + interval '5 minutes'
             ) RETURNING id::bigint",
            &[&run_id, &*harness.worker_id],
        )
        .await
        .unwrap();
    let job_id = database::types::JobId::try_from(job_row.get::<_, i64>(0)).unwrap();
    let lease_id = database::types::LeaseId::try_from(1_i64).unwrap();

    let (released, queries) = capture_queries(features::ci_runs::release_unstarted_lease(
        &harness.pool,
        harness.worker_id,
        job_id,
        lease_id,
    ))
    .await;
    assert!(matches!(
        released.unwrap(),
        database::queries::ci_runs::ReleaseUnstartedLeaseOutcome::WorkerLost { .. }
    ));
    let notif = notification_queries(&queries);
    assert_eq!(notif.len(), 1, "expected 1 notification query, got {notif:?}");
    assert_eq!(outbox_inserts(&queries).len(), 0);
}

#[tokio::test]
async fn succeeded_run_skips_crash_query_even_when_channel_watches_fuzz_crashes() {
    let harness = Harness::start().await;
    harness.create_channel("failure-and-fuzz", true, false, true, None, Vec::new()).await;

    harness.trigger_run().await;
    let leased = harness.lease_one_job().await;
    let (completed, queries) = capture_queries(Box::pin(features::ci_runs::complete_job(
        &harness.pool,
        harness.worker_id,
        leased.job.id,
        leased.lease_id,
        &succeeded(),
        None,
        None,
    )))
    .await;
    assert!(matches!(
        completed.unwrap(),
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));
    let notif = notification_queries(&queries);
    assert_eq!(notif.len(), 2, "succeeded run must skip crash and recovery queries, got {notif:?}");
    assert_eq!(outbox_inserts(&queries).len(), 0);
}

#[tokio::test]
async fn batch_queries_deduplicate_inputs_and_use_bounded_subquery_for_previous_state() {
    let harness = Harness::start().await;
    harness.telegram_channel().await;

    let first_failed = harness.insert_concluded_run("refs/heads/main", "push", "failed").await;
    let first_ok = harness.insert_concluded_run("refs/heads/main", "push", "succeeded").await;
    let second_ok = harness.insert_concluded_run("refs/heads/main", "push", "succeeded").await;
    let no_prior = harness.insert_concluded_run("refs/heads/other", "push", "succeeded").await;
    assert!(*first_failed < *first_ok && *first_ok < *second_ok);

    let (channels, runs, states) = harness
        .pool
        .write(async move |connection| {
            let channels =
                database::queries::notifications::list_enabled_notification_channels_for_projects(
                    connection,
                    &[harness.project_id, harness.project_id],
                )
                .await?;
            let runs = database::queries::notifications::load_runs_notification_meta(
                connection,
                &[first_ok, first_ok, second_ok],
            )
            .await?;
            let states = database::queries::notifications::load_previous_concluded_states(
                connection,
                &[first_ok, first_ok, second_ok, no_prior],
            )
            .await?;
            Ok((channels, runs, states))
        })
        .await
        .unwrap();

    assert_eq!(channels.len(), 1);
    assert_eq!(runs.len(), 2);
    assert_eq!(
        states,
        vec![
            database::queries::notifications::PreviousConcludedState {
                run_id: first_ok,
                previous_state: database::queries::notifications::ConcludedRunState::Failed,
            },
            database::queries::notifications::PreviousConcludedState {
                run_id: second_ok,
                previous_state: database::queries::notifications::ConcludedRunState::Succeeded,
            },
        ]
    );
}
