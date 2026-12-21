const HEAD_SHA: &str = "1111111111111111111111111111111111111111";
const BOT_TOKEN: &str = "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw";

struct Harness {
    _test_database: database::testing::TestDatabase,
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
            _test_database: test_database,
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
