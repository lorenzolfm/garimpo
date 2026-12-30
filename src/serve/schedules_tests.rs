use seal::Open as _;

type AdminClient =
    crate::proto::admin::admin_service_client::AdminServiceClient<tonic::transport::Channel>;
type ProjectsClient =
    crate::proto::projects_service_client::ProjectsServiceClient<tonic::transport::Channel>;
type RunsClient = crate::proto::runs_service_client::RunsServiceClient<tonic::transport::Channel>;
type SchedulesClient =
    crate::proto::schedules_service_client::SchedulesServiceClient<tonic::transport::Channel>;

const ADMIN_EMAIL: &str = "schedules-admin@example.com";
const ADMIN_NEW_PASSWORD: &str = "correct horse battery staple schedules";

const PROJECT_TOML: &str = r#"
[project]
slug = "sched-e2e"
repo_url = "https://github.com/lorenzolfm/sched-e2e"
default_branch = "main"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/lorenzolfm/sched-e2e:latest"
binary = "/usr/local/bin/fuzz_parser"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024

[[fuzz_targets]]
name = "decoder"
image = "ghcr.io/lorenzolfm/sched-e2e:latest"
binary = "/usr/local/bin/fuzz_decoder"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024

[[mutation_targets]]
name = "mut-core"
image = "ghcr.io/lorenzolfm/sched-e2e:latest"
tool = "cargo_mutants"
package = "core"
scope = ["--jobs", "2"]
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 2000
memory_mib = 4096
"#;

pub(super) fn with_bearer<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    let header = format!("{}{token}", handlers::grpc::admin::BEARER).parse().unwrap();
    request.metadata_mut().insert("authorization", header);
    request
}

fn ts(seconds: i64) -> prost_types::Timestamp {
    prost_types::Timestamp { seconds, nanos: 0 }
}

fn fuzz_choice() -> crate::proto::BatchKindChoice {
    crate::proto::BatchKindChoice { kind: Some(crate::proto::batch_kind_choice::Kind::Fuzz(())) }
}

fn mutation_choice() -> crate::proto::BatchKindChoice {
    crate::proto::BatchKindChoice {
        kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
    }
}

fn every_day() -> crate::proto::DaysOfWeek {
    crate::proto::DaysOfWeek {
        monday: true,
        tuesday: true,
        wednesday: true,
        thursday: true,
        friday: true,
        saturday: true,
        sunday: true,
    }
}

pub(super) async fn create_admin_session(served: &crate::testing::Served) -> (String, String) {
    let (database, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );
    let hasher = password::Hasher::new(std::num::NonZeroU8::MIN);
    let (cipher, indexes) = (seal::testing::cipher(), blind_index::testing::indexes());
    let email = features::admins::Email::try_from(ADMIN_EMAIL.to_owned()).unwrap();
    let pool = database.pool();
    let features::admins::PrepareOutcome::Prepared(prepared) =
        features::admins::prepare(&pool, &hasher, &cipher, &indexes, &email).await.unwrap()
    else {
        panic!("expected admin prepared");
    };
    let issued_password = prepared.password().expose().to_owned();
    let host =
        database::queries::admin_users::Host::try_from("garimpo-e2e-sched".to_owned()).unwrap();
    let created = features::admins::create(&pool, prepared, &host).await.unwrap();
    assert!(matches!(created, features::admins::CreateOutcome::Created(_)));

    let mut admin = AdminClient::connect(served.admin_url.clone()).await.unwrap();
    let initial = admin
        .sign_in(crate::proto::admin::SignInRequest {
            email: ADMIN_EMAIL.to_owned(),
            password: issued_password.clone(),
            second_factor: Some(crate::proto::admin::sign_in_request::SecondFactor::None(())),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(initial.password_must_change);
    let must_change_token = initial.session_token;

    admin
        .change_password(with_bearer(
            crate::proto::admin::ChangePasswordRequest {
                current_password: issued_password,
                new_password: ADMIN_NEW_PASSWORD.to_owned(),
                second_factor: Some(
                    crate::proto::admin::change_password_request::SecondFactor::None(()),
                ),
            },
            &must_change_token,
        ))
        .await
        .unwrap();

    let full = admin
        .sign_in(crate::proto::admin::SignInRequest {
            email: ADMIN_EMAIL.to_owned(),
            password: ADMIN_NEW_PASSWORD.to_owned(),
            second_factor: Some(crate::proto::admin::sign_in_request::SecondFactor::None(())),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(!full.password_must_change);
    (must_change_token, full.session_token)
}

async fn setup_project(grpc_url: &str) -> crate::proto::DomainProject {
    let mut projects = ProjectsClient::connect(grpc_url.to_owned()).await.unwrap();
    let upserted = projects
        .upsert_domain_project(crate::proto::UpsertDomainProjectRequest {
            slug: "sched-e2e".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "sched-e2e".to_owned(),
            github_repo_id: 90_254,
            installation_id: 42,
            default_branch: "main".to_owned(),
            visibility: Some(crate::proto::ProjectVisibilityChoice {
                visibility: Some(crate::proto::project_visibility_choice::Visibility::Public(())),
            }),
            trust_policy: Some(crate::proto::TrustPolicyChoice {
                policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
            }),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: upserted.slug.clone(),
            config_toml: PROJECT_TOML.to_owned(),
        })
        .await
        .unwrap();
    upserted
}

#[tokio::test]
async fn schedules_grpc_end_to_end_lifecycle_auth_and_audit_log() {
    let served = crate::testing::Served::start().await.unwrap();
    let project = setup_project(&served.grpc_url).await;
    let (ended_token, admin_token) = create_admin_session(&served).await;
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();

    let create_req = crate::proto::CreateScheduleRequest {
        project_public_id: project.public_id.clone(),
        kind: Some(fuzz_choice()),
        capacity_unit: "worker-nightly".to_owned(),
        days_of_week: Some(every_day()),
        start_minute_of_day: 60,
        time_zone: "America/Sao_Paulo".to_owned(),
        duration_seconds: 14_400,
        enabled: true,
        shard_count: None,
    };

    let unauth = schedules.create_schedule(create_req.clone()).await.unwrap_err();
    assert_eq!(unauth.code(), tonic::Code::Unauthenticated);

    let revoked = schedules.create_schedule(with_bearer(create_req.clone(), &ended_token)).await;
    assert_eq!(revoked.unwrap_err().code(), tonic::Code::Unauthenticated);

    let created = schedules
        .create_schedule(with_bearer(create_req, &admin_token))
        .await
        .unwrap()
        .into_inner();
    let schedule = created.schedule.unwrap();
    assert_eq!(schedule.time_zone, "America/Sao_Paulo");
    assert_eq!(schedule.start_minute_of_day, 60);
    assert_eq!(schedule.duration_seconds, 14_400);
    assert!(schedule.enabled);
    assert!(created.materialized_slots.len() >= 3);

    let listed_schedules = schedules
        .list_schedules(crate::proto::ListSchedulesRequest {
            project_public_id: Some(project.public_id.clone()),
            include_disabled: false,
            limit: Some(10),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed_schedules.schedules.len(), 1);

    let first_start = created.materialized_slots[0].starts_at.unwrap().seconds;
    let range_end = first_start + 5 * 86_400;
    let listed_slots = schedules
        .list_slots(crate::proto::ListSlotsRequest {
            range_start: Some(ts(first_start - 3600)),
            range_end: Some(ts(range_end)),
            project_public_id: Some(project.public_id.clone()),
            capacity_unit: Some("worker-nightly".to_owned()),
            exclude_cancelled: false,
            limit: Some(20),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(listed_slots.slots.len() >= 3);

    let night_to_cancel = listed_slots.slots[1].public_id.clone();
    let cancelled = schedules
        .cancel_slot(with_bearer(
            crate::proto::CancelSlotRequest { public_id: night_to_cancel.clone() },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .slot
        .unwrap();
    assert_eq!(cancelled.status, i32::from(crate::proto::SlotStatus::Cancelled));

    let after_cancel = schedules
        .list_slots(crate::proto::ListSlotsRequest {
            range_start: Some(ts(first_start - 3600)),
            range_end: Some(ts(range_end)),
            project_public_id: Some(project.public_id.clone()),
            capacity_unit: Some("worker-nightly".to_owned()),
            exclude_cancelled: false,
            limit: Some(20),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(after_cancel.slots[0].status, i32::from(crate::proto::SlotStatus::Scheduled));
    assert_eq!(after_cancel.slots[1].status, i32::from(crate::proto::SlotStatus::Cancelled));
    assert_eq!(after_cancel.slots[2].status, i32::from(crate::proto::SlotStatus::Scheduled));

    let night_to_start = after_cancel.slots[0].public_id.clone();
    let started = schedules
        .start_slot_now(with_bearer(
            crate::proto::StartSlotNowRequest { public_id: night_to_start.clone() },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let active_slot = started.slot.unwrap();
    let run = started.run.unwrap();
    assert_eq!(active_slot.status, i32::from(crate::proto::SlotStatus::Active));
    assert_eq!(active_slot.run_public_id.as_deref(), Some(run.public_id.as_str()));
    assert_eq!(active_slot.run_id, Some(run.id));
    assert!(run.id > 0);
    assert_eq!(started.jobs.len(), 2);
    assert!(started.jobs.iter().all(|job| job.id > 0));

    let slot_detail = schedules
        .get_slot(crate::proto::GetSlotRequest { public_id: night_to_start })
        .await
        .unwrap()
        .into_inner();
    let detail_slot = slot_detail.slot.as_ref().unwrap();
    let detail_run = slot_detail.run.as_ref().unwrap();
    assert_eq!(detail_slot.run_id, Some(run.id));
    assert_eq!(detail_run.public_id, run.public_id);
    assert_eq!(detail_run.id, run.id);
    assert_eq!(slot_detail.jobs.len(), 2);
    assert!(slot_detail.jobs.iter().all(|job| job.id > 0));
    assert_eq!(slot_detail.schedule.as_ref().unwrap().public_id, schedule.public_id);

    let run_detail = runs
        .get_run(crate::proto::RunsServiceGetRunRequest { public_id: run.public_id.clone() })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(run_detail.jobs.len(), 2);

    let paused = schedules
        .set_schedule_enabled(with_bearer(
            crate::proto::SetScheduleEnabledRequest {
                public_id: schedule.public_id.clone(),
                switch: Some(crate::proto::set_schedule_enabled_request::Switch::Off(())),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();
    assert!(!paused.enabled);

    let look = served.look().await.unwrap();
    let audit_rows = look
        .query(
            "SELECT l.method::text, l.admin_session_id IS NOT NULL, a.code, l.body, l.commit::text
             FROM admin_logs l
             JOIN admin_log_answers a ON a.admin_log_id = l.id
             WHERE l.method::text LIKE '/garimpo.v1.SchedulesService/%'
             ORDER BY l.id",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(audit_rows.len(), 6);
    for row in &audit_rows {
        assert_eq!(row.get::<_, Option<&str>>(4), Some(crate::testing::COMMIT));
    }
    assert_eq!(audit_rows[0].get::<_, String>(0), "/garimpo.v1.SchedulesService/CreateSchedule");
    assert!(!audit_rows[0].get::<_, bool>(1));
    assert_eq!(audit_rows[0].get::<_, i16>(2), 16);

    assert_eq!(audit_rows[2].get::<_, String>(0), "/garimpo.v1.SchedulesService/CreateSchedule");
    assert!(audit_rows[2].get::<_, bool>(1));
    assert_eq!(audit_rows[2].get::<_, i16>(2), 0);
    let sealed_body: Vec<u8> = audit_rows[2].get(3);
    let opened_body =
        seal::testing::cipher().open::<seal::AdminLog, Vec<u8>, _>(sealed_body.as_slice()).unwrap();
    let audit_json: serde_json::Value = serde_json::from_slice(&opened_body).unwrap();
    assert_eq!(audit_json["project_public_id"], project.public_id);
    assert_eq!(audit_json["time_zone"], "America/Sao_Paulo");
    assert_eq!(audit_json["days_of_week"]["monday"], true);
    assert_eq!(audit_json["days_of_week"]["sunday"], true);
}

#[tokio::test]
async fn concurrent_overlapping_book_slot_rpcs_refuse_the_loser() {
    let served = crate::testing::Served::start().await.unwrap();
    let project = setup_project(&served.grpc_url).await;
    let (_ended, admin_token) = create_admin_session(&served).await;

    let mut client_a = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut client_b = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();

    let look = served.look().await.unwrap();
    let now_secs: i64 =
        look.query_one("SELECT extract(epoch FROM now())::bigint", &[]).await.unwrap().get(0);
    let starts_at = ts(now_secs + 7200);
    let ends_at = ts(now_secs + 14_400);

    let first_booking = with_bearer(
        crate::proto::BookSlotRequest {
            project_public_id: project.public_id.clone(),
            kind: Some(fuzz_choice()),
            capacity_unit: "worker-race".to_owned(),
            starts_at: Some(starts_at),
            ends_at: Some(ends_at),
        },
        &admin_token,
    );
    let second_booking = with_bearer(
        crate::proto::BookSlotRequest {
            project_public_id: project.public_id.clone(),
            kind: Some(fuzz_choice()),
            capacity_unit: "worker-race".to_owned(),
            starts_at: Some(ts(now_secs + 10_800)),
            ends_at: Some(ts(now_secs + 18_000)),
        },
        &admin_token,
    );

    let (first_outcome, second_outcome) =
        tokio::join!(client_a.book_slot(first_booking), client_b.book_slot(second_booking));
    let outcomes = [first_outcome.map(|_| ()), second_outcome.map(|_| ())];
    let ok_count = outcomes.iter().filter(|res| res.is_ok()).count();
    let conflict_count = outcomes
        .iter()
        .filter(|res| {
            res.as_ref().err().is_some_and(|status| status.code() == tonic::Code::AlreadyExists)
        })
        .count();
    assert_eq!((ok_count, conflict_count), (1, 1), "unexpected race outcomes: {outcomes:?}");
}

#[tokio::test]
async fn sub_microsecond_window_and_out_of_range_timestamps_return_invalid_argument() {
    let served = crate::testing::Served::start().await.unwrap();
    let project = setup_project(&served.grpc_url).await;
    let (_ended, admin_token) = create_admin_session(&served).await;
    let mut client = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();

    let look = served.look().await.unwrap();
    let now_secs: i64 =
        look.query_one("SELECT extract(epoch FROM now())::bigint", &[]).await.unwrap().get(0);

    let sub_micro = client
        .book_slot(with_bearer(
            crate::proto::BookSlotRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-submicro".to_owned(),
                starts_at: Some(prost_types::Timestamp { seconds: now_secs + 3600, nanos: 0 }),
                ends_at: Some(prost_types::Timestamp { seconds: now_secs + 3600, nanos: 100 }),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(sub_micro.code(), tonic::Code::InvalidArgument);

    let out_of_range = client
        .list_slots(crate::proto::ListSlotsRequest {
            range_start: Some(prost_types::Timestamp { seconds: -200_000_000_000, nanos: 0 }),
            range_end: Some(prost_types::Timestamp { seconds: -199_999_996_400, nanos: 0 }),
            project_public_id: None,
            capacity_unit: None,
            exclude_cancelled: false,
            limit: None,
        })
        .await
        .unwrap_err();
    assert_eq!(out_of_range.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn mutation_schedule_grpc_validates_shard_count_and_rotates_slots_with_coverage() {
    let served = crate::testing::Served::start().await.unwrap();
    let project = setup_project(&served.grpc_url).await;
    let (_ended, admin_token) = create_admin_session(&served).await;
    let worker_token =
        pair_batch_worker(&served.grpc_url, "worker-shard-grpc-0", Some((4_000, 4_096))).await;
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut worker = WorkerClient::connect(served.grpc_url.clone()).await.unwrap();

    let mutation_choice = || crate::proto::BatchKindChoice {
        kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
    };

    for (kind, shard_count) in
        [(fuzz_choice(), Some(4)), (mutation_choice(), Some(0)), (mutation_choice(), Some(32))]
    {
        let err = schedules
            .create_schedule(with_bearer(
                crate::proto::CreateScheduleRequest {
                    project_public_id: project.public_id.clone(),
                    kind: Some(kind),
                    capacity_unit: "worker-shard-err".to_owned(),
                    days_of_week: Some(every_day()),
                    start_minute_of_day: 120,
                    time_zone: "UTC".to_owned(),
                    duration_seconds: 3600,
                    enabled: true,
                    shard_count,
                },
                &admin_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
    }

    let created = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(mutation_choice()),
                capacity_unit: "worker-shard-grpc-0".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 120,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3600,
                enabled: true,
                shard_count: Some(3),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let schedule = created.schedule.unwrap();
    assert_eq!(schedule.shard_count, Some(3));
    assert_eq!(schedule.next_shard, Some(0));
    let coverage = schedule.shard_coverage.unwrap();
    assert_eq!(coverage.shard_count, 3);
    assert_eq!(coverage.next_shard, 0);
    assert_eq!(coverage.recent_slots_count, 0);
    assert_eq!(coverage.covered_shards, Vec::<u32>::new());

    let mut next_slot_id = created.materialized_slots[0].public_id.clone();
    for expected in 0_u32..3_u32 {
        let started = schedules
            .start_slot_now(with_bearer(
                crate::proto::StartSlotNowRequest { public_id: next_slot_id.clone() },
                &admin_token,
            ))
            .await
            .unwrap()
            .into_inner();
        let active_slot = started.slot.unwrap();
        assert_eq!(active_slot.shard_index, Some(expected));
        assert_eq!(active_slot.shard_count, Some(3));
        assert_eq!(started.jobs.len(), 1);
        let spec: serde_json::Value = serde_json::from_str(&started.jobs[0].spec_json).unwrap();
        assert_eq!(spec["shard_index"], expected);
        assert_eq!(spec["shard_count"], 3);

        let leased = worker
            .lease_job(with_worker_bearer(
                crate::proto::LeaseJobRequest {
                    lease_ttl: Some(prost_types::Duration { seconds: 120, nanos: 0 }),
                    lane: None,
                },
                &worker_token,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap();
        let leased_job_id = leased.job.unwrap().id;
        worker
            .renew_lease(with_worker_bearer(
                crate::proto::RenewLeaseRequest {
                    job_id: leased_job_id,
                    lease_id: leased.lease_id,
                    lease_ttl: None,
                    mark_running: true,
                },
                &worker_token,
            ))
            .await
            .unwrap();
        worker
            .complete_job(with_worker_bearer(
                crate::proto::CompleteJobRequest {
                    job_id: leased_job_id,
                    lease_id: leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: None },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &worker_token,
            ))
            .await
            .unwrap();
        let completed = schedules
            .cancel_slot(with_bearer(
                crate::proto::CancelSlotRequest { public_id: active_slot.public_id.clone() },
                &admin_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(completed.code(), tonic::Code::FailedPrecondition, "{completed:?}");

        if expected < 2 {
            let updated = schedules
                .update_schedule(with_bearer(
                    crate::proto::UpdateScheduleRequest {
                        public_id: schedule.public_id.clone(),
                        kind: Some(mutation_choice()),
                        capacity_unit: format!("worker-shard-grpc-{}", expected + 1),
                        days_of_week: Some(every_day()),
                        start_minute_of_day: 120,
                        time_zone: "UTC".to_owned(),
                        duration_seconds: 3600,
                        enabled: true,
                        shard_count: Some(3),
                    },
                    &admin_token,
                ))
                .await
                .unwrap()
                .into_inner();
            assert_eq!(updated.schedule.unwrap().next_shard, Some(expected + 1));
            next_slot_id = updated.materialized_slots[0].public_id.clone();
        }
    }

    let final_schedule = schedules
        .get_schedule(crate::proto::GetScheduleRequest { public_id: schedule.public_id.clone() })
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();
    assert_eq!(final_schedule.next_shard, Some(0));
    let final_coverage = final_schedule.shard_coverage.unwrap();
    assert_eq!(final_coverage.recent_slots_count, 3);
    assert_eq!(final_coverage.covered_shards, vec![0, 1, 2]);

    let look = served.look().await.unwrap();
    let update_audit_rows = look
        .query(
            "SELECT l.admin_session_id IS NOT NULL, a.code, l.body
             FROM admin_logs l
             JOIN admin_log_answers a ON a.admin_log_id = l.id
             WHERE l.method::text = '/garimpo.v1.SchedulesService/UpdateSchedule'
             ORDER BY l.id",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(update_audit_rows.len(), 2);
    for row in &update_audit_rows {
        assert!(row.get::<_, bool>(0));
        assert_eq!(row.get::<_, i16>(1), 0);
        let sealed_body: Vec<u8> = row.get(2);
        let opened_body = seal::testing::cipher()
            .open::<seal::AdminLog, Vec<u8>, _>(sealed_body.as_slice())
            .unwrap();
        let audit_json: serde_json::Value = serde_json::from_slice(&opened_body).unwrap();
        assert_eq!(audit_json["public_id"], schedule.public_id);
        assert_eq!(audit_json["days_of_week"]["monday"], true);
        assert_eq!(audit_json["days_of_week"]["sunday"], true);
        assert_eq!(audit_json["shard_count"], 3);
    }
}

type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>;
type WorkerClient =
    crate::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;

async fn pair_batch_worker(grpc_url: &str, name: &str, batch_lane: Option<(u32, u32)>) -> String {
    let mut control = ControlClient::connect(grpc_url.to_owned()).await.unwrap();
    let token = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec![name.to_owned()],
            ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
            machine_name: Some(name.to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner()
        .token;
    let mut worker = WorkerClient::connect(grpc_url.to_owned()).await.unwrap();
    worker
        .pair(crate::proto::PairRequest {
            pairing_token: token,
            name: name.to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 50_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                fuzz: true,
                batch_lane: batch_lane.map(|(cpu, mem)| crate::proto::BatchLaneCapacity {
                    max_cpu_millicores: cpu,
                    max_memory_mib: mem,
                }),
            }),
            labels: vec![name.to_owned()],
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner()
        .bearer_token
}

fn with_worker_bearer<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    let header = format!("Bearer {token}").parse().unwrap();
    request.metadata_mut().insert("authorization", header);
    request
}

#[tokio::test]
async fn scheduled_run_failure_shows_on_schedule_and_clears_after_recovery() {
    let served = crate::testing::Served::start().await.unwrap();
    let project = setup_project(&served.grpc_url).await;
    let (_, admin_token) = create_admin_session(&served).await;
    let worker_token = pair_batch_worker(&served.grpc_url, "homelab-2", Some((4_000, 4_096))).await;
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut worker = WorkerClient::connect(served.grpc_url.clone()).await.unwrap();

    let created = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(mutation_choice()),
                capacity_unit: "homelab-2".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: Some(1),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let schedule = created.schedule.unwrap();
    assert!(schedule.last_run.is_none());

    let started_first = schedules
        .start_slot_now(with_bearer(
            crate::proto::StartSlotNowRequest {
                public_id: created.materialized_slots[0].public_id.clone(),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let first_run = started_first.run.unwrap();

    let leased = worker
        .lease_job(with_worker_bearer(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 120, nanos: 0 }),
                lane: None,
            },
            &worker_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let refusal = concat!(
        "Mutation target `mut-core` batch Job was refused by the cluster (HTTP 422 Invalid): ",
        "Batch requests must equal limits and fit the garimpo-batch CPU and memory quota.",
    );
    worker
        .complete_job(with_worker_bearer(
            crate::proto::CompleteJobRequest {
                job_id: leased.job.unwrap().id,
                lease_id: leased.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                    crate::proto::JobFailedInput {
                        exit_code: None,
                        summary_markdown: Some(refusal.to_owned()),
                    },
                )),
                stats: None,
                summary_json: None,
            },
            &worker_token,
        ))
        .await
        .unwrap();

    let listed = schedules
        .list_schedules(crate::proto::ListSchedulesRequest {
            project_public_id: Some(project.public_id.clone()),
            include_disabled: false,
            limit: Some(10),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.schedules.len(), 1);
    let last_run = listed.schedules[0].last_run.as_ref().expect("schedule reports failed last_run");
    assert_eq!(last_run.run_id, first_run.id);
    assert_eq!(last_run.run_public_id, first_run.public_id);
    assert_eq!(last_run.state, i32::from(crate::proto::RunState::Failed));
    assert_eq!(last_run.failure_reason.as_deref(), Some(refusal));

    let (look, look_conn) =
        tokio_postgres::connect(served.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(look_conn);
    look.execute(
        "UPDATE slots
         SET status = 'cancelled',
             updated_at = now()
         WHERE public_id = $1::text::uuid",
        &[&created.materialized_slots[0].public_id],
    )
    .await
    .unwrap();

    let started_second = schedules
        .start_slot_now(with_bearer(
            crate::proto::StartSlotNowRequest {
                public_id: created.materialized_slots[1].public_id.clone(),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let second_run = started_second.run.unwrap();
    let leased_second = worker
        .lease_job(with_worker_bearer(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 120, nanos: 0 }),
                lane: None,
            },
            &worker_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let second_job_id = leased_second.job.unwrap().id;
    worker
        .renew_lease(with_worker_bearer(
            crate::proto::RenewLeaseRequest {
                job_id: second_job_id,
                lease_id: leased_second.lease_id,
                lease_ttl: Some(prost_types::Duration { seconds: 120, nanos: 0 }),
                mark_running: true,
            },
            &worker_token,
        ))
        .await
        .unwrap();
    worker
        .complete_job(with_worker_bearer(
            crate::proto::CompleteJobRequest {
                job_id: second_job_id,
                lease_id: leased_second.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: Some("clean".to_owned()) },
                )),
                stats: None,
                summary_json: None,
            },
            &worker_token,
        ))
        .await
        .unwrap();

    let recovered = schedules
        .get_schedule(crate::proto::GetScheduleRequest { public_id: schedule.public_id })
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();
    let recovered_last = recovered.last_run.expect("schedule reports succeeded last_run");
    assert_eq!(recovered_last.run_id, second_run.id);
    assert_eq!(recovered_last.state, i32::from(crate::proto::RunState::Succeeded));
    assert_eq!(recovered_last.failure_reason, None);

    let historical_slot = schedules
        .get_slot(crate::proto::GetSlotRequest {
            public_id: created.materialized_slots[0].public_id.clone(),
        })
        .await
        .unwrap()
        .into_inner()
        .slot
        .unwrap();
    assert_eq!(historical_slot.failure_reason.as_deref(), Some(refusal));

    let succeeded_slot = schedules
        .get_slot(crate::proto::GetSlotRequest {
            public_id: created.materialized_slots[1].public_id.clone(),
        })
        .await
        .unwrap()
        .into_inner()
        .slot
        .unwrap();
    assert_eq!(succeeded_slot.failure_reason, None);

    let listed_slots = schedules
        .list_slots(crate::proto::ListSlotsRequest {
            range_start: historical_slot.starts_at,
            range_end: succeeded_slot.ends_at,
            project_public_id: Some(project.public_id.clone()),
            capacity_unit: None,
            exclude_cancelled: false,
            limit: Some(10),
        })
        .await
        .unwrap()
        .into_inner()
        .slots;
    assert_eq!(listed_slots, [historical_slot, succeeded_slot]);
}

#[tokio::test]
async fn batch_lane_capacity_rejects_oversized_targets_on_config_sync_and_schedule_save() {
    let served = crate::testing::Served::start().await.unwrap();
    let (_, admin_token) = create_admin_session(&served).await;
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut control = ControlClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut worker = WorkerClient::connect(served.grpc_url.clone()).await.unwrap();

    let invalid_token = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: Vec::new(),
            ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
            machine_name: Some("no-fuzz-worker".to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner()
        .token;
    let Err(invalid_pair) = worker
        .pair(crate::proto::PairRequest {
            pairing_token: invalid_token,
            name: "no-fuzz-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 10_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: Some(crate::proto::BatchLaneCapacity {
                    max_cpu_millicores: 2_000,
                    max_memory_mib: 2_048,
                }),
            }),
            labels: Vec::new(),
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
    else {
        panic!("expected pair with batch_lane and fuzz=false to fail");
    };
    assert_eq!(invalid_pair.code(), tonic::Code::InvalidArgument);

    let worker_token = pair_batch_worker(&served.grpc_url, "homelab-2", Some((2_000, 2_048))).await;
    let listed_workers = control
        .list_workers(crate::proto::ListWorkersRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner();
    let homelab = listed_workers.workers.iter().find(|item| item.name == "homelab-2").unwrap();
    let lane = homelab.capabilities.as_ref().unwrap().batch_lane.unwrap();
    assert_eq!(lane.max_cpu_millicores, 2_000);
    assert_eq!(lane.max_memory_mib, 2_048);

    let project = projects
        .upsert_domain_project(crate::proto::UpsertDomainProjectRequest {
            slug: "elo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "elo".to_owned(),
            github_repo_id: 90_999,
            installation_id: 42,
            default_branch: "main".to_owned(),
            visibility: Some(crate::proto::ProjectVisibilityChoice {
                visibility: Some(crate::proto::project_visibility_choice::Visibility::Public(())),
            }),
            trust_policy: Some(crate::proto::TrustPolicyChoice {
                policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
            }),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let oversized_toml = r#"
[project]
slug = "elo"
repo_url = "https://github.com/lorenzolfm/elo"
default_branch = "main"

[[mutation_targets]]
name = "elo-mutants"
image = "ghcr.io/lorenzolfm/elo-mutants:latest"
tool = "cargo_mutants"
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 4000
memory_mib = 4096
"#;
    let sync_err = projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: "elo".to_owned(),
            config_toml: oversized_toml.to_owned(),
        })
        .await
        .unwrap_err();
    assert_eq!(sync_err.code(), tonic::Code::InvalidArgument);
    let sync_msg = sync_err.message();
    assert!(sync_msg.contains("elo-mutants"), "{sync_msg}");
    assert!(sync_msg.contains("4000m"), "{sync_msg}");
    assert!(sync_msg.contains("4096 MiB"), "{sync_msg}");
    assert!(sync_msg.contains("2000m"), "{sync_msg}");
    assert!(sync_msg.contains("2048 MiB"), "{sync_msg}");

    let (database, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );
    let pool = database.pool();
    let repo_sync = features::projects::sync_repo_config_by_id(
        &pool,
        database::types::ProjectId::try_from(project.id).unwrap(),
        Some(database::types::PositiveBigint::try_from(42_i64).unwrap()),
        None,
        Some(oversized_toml),
    )
    .await
    .unwrap();
    match repo_sync {
        features::projects::SyncRepoConfigOutcome::InvalidConfig { reason, .. } => {
            assert!(reason.contains("elo-mutants"), "{reason}");
            assert!(reason.contains("4096 MiB"), "{reason}");
            assert!(reason.contains("2048 MiB"), "{reason}");
        },
        other => panic!("expected InvalidConfig, got {other:?}"),
    }

    let fitting_toml = r#"
[project]
slug = "elo"
repo_url = "https://github.com/lorenzolfm/elo"
default_branch = "main"

[[mutation_targets]]
name = "garimpo-mutants"
image = "ghcr.io/lorenzolfm/garimpo-mutants:latest"
tool = "cargo_mutants"
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 2000
memory_mib = 1536
"#;
    projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: "elo".to_owned(),
            config_toml: fitting_toml.to_owned(),
        })
        .await
        .unwrap();

    let disabled = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(mutation_choice()),
                capacity_unit: "homelab-2".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 120,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: false,
                shard_count: Some(1),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();

    worker
        .heartbeat(with_worker_bearer(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 8,
                    memory_mib: 16_384,
                    disk_free_mib: 50_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: true,
                    batch_lane: Some(crate::proto::BatchLaneCapacity {
                        max_cpu_millicores: 1_000,
                        max_memory_mib: 1_024,
                    }),
                }),
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: false,
            },
            &worker_token,
        ))
        .await
        .unwrap();

    let sched_err = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(mutation_choice()),
                capacity_unit: "homelab-2".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 120,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: Some(1),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(sched_err.code(), tonic::Code::FailedPrecondition);
    let sched_msg = sched_err.message();
    assert!(sched_msg.contains("garimpo-mutants"), "{sched_msg}");
    assert!(sched_msg.contains("2000m"), "{sched_msg}");
    assert!(sched_msg.contains("1536 MiB"), "{sched_msg}");
    assert!(sched_msg.contains("1000m"), "{sched_msg}");
    assert!(sched_msg.contains("1024 MiB"), "{sched_msg}");

    let now_secs = database::within(
        database::Budget::of(1),
        pool.read(async |connection| Ok(connection.now().get().unix_timestamp())),
    )
    .await
    .unwrap();
    let book_err = schedules
        .book_slot(with_bearer(
            crate::proto::BookSlotRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(mutation_choice()),
                capacity_unit: "homelab-2".to_owned(),
                starts_at: Some(ts(now_secs + 3_600)),
                ends_at: Some(ts(now_secs + 7_200)),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(book_err.code(), tonic::Code::FailedPrecondition);
    assert!(book_err.message().contains("garimpo-mutants"), "{}", book_err.message());
    assert!(book_err.message().contains("1536 MiB"), "{}", book_err.message());
    assert!(book_err.message().contains("1024 MiB"), "{}", book_err.message());

    let enable_err = schedules
        .set_schedule_enabled(with_bearer(
            crate::proto::SetScheduleEnabledRequest {
                public_id: disabled.public_id.clone(),
                switch: Some(crate::proto::set_schedule_enabled_request::Switch::On(())),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(enable_err.code(), tonic::Code::FailedPrecondition);
    assert!(enable_err.message().contains("garimpo-mutants"), "{}", enable_err.message());
    assert!(enable_err.message().contains("1024 MiB"), "{}", enable_err.message());

    let update_err = schedules
        .update_schedule(with_bearer(
            crate::proto::UpdateScheduleRequest {
                public_id: disabled.public_id.clone(),
                kind: Some(mutation_choice()),
                capacity_unit: "homelab-2".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 180,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: Some(1),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(update_err.code(), tonic::Code::FailedPrecondition);
    assert!(update_err.message().contains("garimpo-mutants"), "{}", update_err.message());
    assert!(update_err.message().contains("1536 MiB"), "{}", update_err.message());

    let paused_update = schedules
        .update_schedule(with_bearer(
            crate::proto::UpdateScheduleRequest {
                public_id: disabled.public_id,
                kind: Some(mutation_choice()),
                capacity_unit: "homelab-2".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 180,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: false,
                shard_count: Some(1),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();
    assert!(!paused_update.enabled);

    let (pg, pg_conn) =
        tokio_postgres::connect(served.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);
    let null_fuzz_err = pg
        .execute("UPDATE workers SET cap_fuzz = NULL WHERE name = 'homelab-2'", &[])
        .await
        .unwrap_err();
    assert_eq!(
        null_fuzz_err.as_db_error().and_then(|db| db.constraint()),
        Some("workers_batch_lane_requires_fuzz"),
    );

    let legacy_token = pair_batch_worker(&served.grpc_url, "homelab-legacy", None).await;
    assert_ne!(legacy_token, "");
    let mixed_err = projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: "elo".to_owned(),
            config_toml: oversized_toml.to_owned(),
        })
        .await
        .unwrap_err();
    assert_eq!(mixed_err.code(), tonic::Code::InvalidArgument);
    assert!(mixed_err.message().contains("homelab-2"), "{}", mixed_err.message());

    let current = projects
        .get_project(crate::proto::GetProjectRequest {
            lookup: Some(crate::proto::get_project_request::Lookup::Slug("elo".to_owned())),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(current.targets.len(), 1);
    assert_eq!(current.targets[0].name, "garimpo-mutants");
    let decision = current.targets[0].admissibility.as_ref().unwrap();
    assert_eq!(decision.status(), crate::proto::TargetAdmissibilityStatus::Inadmissible);
    assert!(decision.reason.as_deref().unwrap().contains("1024 MiB"));

    let tiny_toml = r#"
[project]
slug = "elo"
repo_url = "https://github.com/lorenzolfm/elo"
default_branch = "main"

[[mutation_targets]]
name = "elo-mutants"
image = "ghcr.io/lorenzolfm/elo-mutants:latest"
tool = "cargo_mutants"
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 500
memory_mib = 512
"#;
    projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: "elo".to_owned(),
            config_toml: tiny_toml.to_owned(),
        })
        .await
        .unwrap();
    schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(mutation_choice()),
                capacity_unit: "homelab-2".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 240,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: Some(1),
            },
            &admin_token,
        ))
        .await
        .unwrap();
    pair_batch_worker(&served.grpc_url, "large-worker", Some((4_000, 4_096))).await;
    let pinned_sync_err = projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: "elo".to_owned(),
            config_toml: oversized_toml.to_owned(),
        })
        .await
        .unwrap_err();
    assert_eq!(pinned_sync_err.code(), tonic::Code::InvalidArgument);
    assert!(pinned_sync_err.message().contains("homelab-2"), "{}", pinned_sync_err.message());
}

#[tokio::test]
async fn list_ci_schedules_returns_synced_entries_with_readiness_and_next_run() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();

    let project = projects
        .upsert_domain_project(crate::proto::UpsertDomainProjectRequest {
            slug: "ci-sched-e2e".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "ci-sched-e2e".to_owned(),
            github_repo_id: 94_001,
            installation_id: 77_001,
            default_branch: "main".to_owned(),
            visibility: Some(crate::proto::ProjectVisibilityChoice {
                visibility: Some(crate::proto::project_visibility_choice::Visibility::Public(())),
            }),
            trust_policy: Some(crate::proto::TrustPolicyChoice {
                policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
            }),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let config_toml = r#"
[project]
slug = "ci-sched-e2e"
repo_url = "https://github.com/lorenzolfm/ci-sched-e2e"
default_branch = "main"

[triggers]
on_push = true

[[triggers.schedules]]
name = "weekly-audit"
cron = "0 6 * * 1"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/lorenzolfm/ci-sched-e2e:latest"
binary = "/usr/local/bin/fuzz_parser"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024
"#;
    projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: "ci-sched-e2e".to_owned(),
            config_toml: config_toml.to_owned(),
        })
        .await
        .unwrap();

    let listed = schedules
        .list_ci_schedules(crate::proto::ListCiSchedulesRequest { project_public_id: None })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.schedules.len(), 1);
    let entry = &listed.schedules[0];
    assert_eq!(entry.project_slug, "ci-sched-e2e");
    assert_eq!(entry.project_public_id, project.public_id);
    assert_eq!(entry.name.as_deref(), Some("weekly-audit"));
    assert_eq!(entry.cron_expression, "0 6 * * 1");
    assert_eq!(entry.ref_name, "refs/heads/main");
    assert_eq!(entry.time_zone, "UTC");
    assert!(entry.next_run_at.is_some());
    assert!(entry.last_fired_at.is_none());
    assert_eq!(entry.readiness, i32::from(crate::proto::CiScheduleReadiness::MissingBranchHead));

    let filtered = schedules
        .list_ci_schedules(crate::proto::ListCiSchedulesRequest {
            project_public_id: Some(project.public_id.clone()),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(filtered.schedules.len(), 1);

    let err = schedules
        .list_ci_schedules(crate::proto::ListCiSchedulesRequest {
            project_public_id: Some("01950000-0000-7000-8000-000000000999".to_owned()),
        })
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn list_ci_schedule_runs_covers_the_range_and_refuses_bad_ones() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let project = projects
        .upsert_domain_project(crate::proto::UpsertDomainProjectRequest {
            slug: "ci-calendar".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "ci-calendar".to_owned(),
            github_repo_id: 94_002,
            installation_id: 77_001,
            default_branch: "main".to_owned(),
            visibility: Some(crate::proto::ProjectVisibilityChoice {
                visibility: Some(crate::proto::project_visibility_choice::Visibility::Public(())),
            }),
            trust_policy: Some(crate::proto::TrustPolicyChoice {
                policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
            }),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: "ci-calendar".to_owned(),
            config_toml: r#"
[project]
slug = "ci-calendar"
repo_url = "https://github.com/lorenzolfm/ci-calendar"
default_branch = "main"

[[triggers.schedules]]
name = "nightly"
cron = "0 4 * * *"

[[triggers.schedules]]
name = "poll"
cron = "*/5 * * * *"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/lorenzolfm/ci-calendar:latest"
binary = "/usr/local/bin/fuzz_parser"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024
"#
            .to_owned(),
        })
        .await
        .unwrap();

    let midnight = time::Date::from_calendar_date(2040, time::Month::January, 1)
        .unwrap()
        .midnight()
        .assume_utc()
        .unix_timestamp();
    let request = |days: i64, project_public_id: Option<&str>| {
        let at = |seconds: i64| Some(prost_types::Timestamp { seconds, nanos: 0 });
        crate::proto::ListCiScheduleRunsRequest {
            range_start: at(midnight),
            range_end: at(midnight + days * 86_400),
            project_public_id: project_public_id.map(ToOwned::to_owned),
        }
    };
    let listed = schedules
        .list_ci_schedule_runs(request(7, Some(&project.public_id)))
        .await
        .unwrap()
        .into_inner()
        .schedules;
    let find = |name: &str| {
        listed.iter().find(|schedule| schedule.name.as_deref() == Some(name)).unwrap().clone()
    };
    assert_eq!(listed.len(), 2);
    let nightly = find("nightly");
    assert_eq!(nightly.project_slug, "ci-calendar");
    assert!(nightly.ci_schedule_public_id.is_some());
    let Some(crate::proto::ci_schedule_runs::Occurrences::Each(each)) = nightly.occurrences else {
        panic!("a nightly schedule is listed run by run");
    };
    let expected: Vec<i64> = (0..7).map(|day| midnight + day * 86_400 + 4 * 3_600).collect();
    let times: Vec<i64> = each
        .occurrences
        .iter()
        .map(|occurrence| occurrence.scheduled_at.as_ref().unwrap().seconds)
        .collect();
    assert_eq!(times, expected);
    assert!(each.occurrences.iter().all(|occurrence| matches!(
        occurrence.outcome,
        Some(crate::proto::ci_schedule_occurrence::Outcome::Upcoming(()))
    )));
    let Some(crate::proto::ci_schedule_runs::Occurrences::Hourly(hourly)) =
        find("poll").occurrences
    else {
        panic!("a schedule that fires every five minutes is counted per hour");
    };
    assert_eq!(hourly.hours.len(), 7 * 24);
    assert!(hourly.hours.iter().all(|hour| hour.upcoming == 12 && hour.missed == 0));

    let unknown = "01950000-0000-7000-8000-000000000999";
    for (refused, code) in [
        (request(0, None), tonic::Code::InvalidArgument),
        (request(15, None), tonic::Code::InvalidArgument),
        (
            crate::proto::ListCiScheduleRunsRequest { range_end: None, ..request(7, None) },
            tonic::Code::InvalidArgument,
        ),
        (request(7, Some("nonsense")), tonic::Code::InvalidArgument),
        (request(7, Some(unknown)), tonic::Code::NotFound),
    ] {
        let error = schedules.list_ci_schedule_runs(refused.clone()).await.unwrap_err();
        assert_eq!(error.code(), code, "{refused:?}: {}", error.message());
    }
}

#[tokio::test]
async fn create_and_update_schedule_map_shared_errors_validation_order_and_audit_methods() {
    let served = crate::testing::Served::start().await.unwrap();
    let project = setup_project(&served.grpc_url).await;
    let (_, admin_token) = create_admin_session(&served).await;
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();

    let bad_create_uuid = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: "not-a-uuid".to_owned(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(crate::proto::DaysOfWeek::default()),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: Some(2),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_create_uuid.code(), tonic::Code::InvalidArgument);
    assert!(bad_create_uuid.message().contains("project_public_id"), "{}", bad_create_uuid);

    let bad_update_uuid = schedules
        .update_schedule(with_bearer(
            crate::proto::UpdateScheduleRequest {
                public_id: "not-a-uuid".to_owned(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(crate::proto::DaysOfWeek::default()),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: Some(2),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_update_uuid.code(), tonic::Code::InvalidArgument);
    assert!(bad_update_uuid.message().contains("public_id"), "{}", bad_update_uuid);

    let unknown = "01950000-0000-7000-8000-000000000999";
    let missing_project = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: unknown.to_owned(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(missing_project.code(), tonic::Code::NotFound);
    assert_eq!(missing_project.message(), "project not found");

    let missing_schedule = schedules
        .update_schedule(with_bearer(
            crate::proto::UpdateScheduleRequest {
                public_id: unknown.to_owned(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(missing_schedule.code(), tonic::Code::NotFound);
    assert_eq!(missing_schedule.message(), "schedule not found");

    let first = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();

    let second = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 240,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();

    let bad_tz_create = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 420,
                time_zone: "Mars/Olympus_Mons".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_tz_create.code(), tonic::Code::InvalidArgument);
    assert_eq!(bad_tz_create.message(), "time_zone: unknown IANA time zone");

    let bad_tz_update = schedules
        .update_schedule(with_bearer(
            crate::proto::UpdateScheduleRequest {
                public_id: first.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 60,
                time_zone: "Mars/Olympus_Mons".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_tz_update.code(), tonic::Code::InvalidArgument);
    assert_eq!(bad_tz_update.message(), "time_zone: unknown IANA time zone");

    let conflict_create = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 90,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(conflict_create.code(), tonic::Code::AlreadyExists);

    let conflict_update = schedules
        .update_schedule(with_bearer(
            crate::proto::UpdateScheduleRequest {
                public_id: second.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 90,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(conflict_update.code(), tonic::Code::AlreadyExists);

    projects
        .upsert_domain_project(crate::proto::UpsertDomainProjectRequest {
            slug: "sched-e2e".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "sched-e2e".to_owned(),
            github_repo_id: 90_254,
            installation_id: 42,
            default_branch: "main".to_owned(),
            visibility: Some(crate::proto::ProjectVisibilityChoice {
                visibility: Some(crate::proto::project_visibility_choice::Visibility::Public(())),
            }),
            trust_policy: Some(crate::proto::TrustPolicyChoice {
                policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
            }),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: false,
        })
        .await
        .unwrap();

    let disabled_create = schedules
        .create_schedule(with_bearer(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 480,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(disabled_create.code(), tonic::Code::FailedPrecondition);
    assert_eq!(disabled_create.message(), "project is disabled");

    let disabled_update = schedules
        .update_schedule(with_bearer(
            crate::proto::UpdateScheduleRequest {
                public_id: second.public_id,
                kind: Some(fuzz_choice()),
                capacity_unit: "worker-shared".to_owned(),
                days_of_week: Some(every_day()),
                start_minute_of_day: 480,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3_600,
                enabled: true,
                shard_count: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(disabled_update.code(), tonic::Code::FailedPrecondition);
    assert_eq!(disabled_update.message(), "project is disabled");

    let look = served.look().await.unwrap();
    let audit_rows = look
        .query(
            "SELECT l.method::text, a.code
             FROM admin_logs l
             JOIN admin_log_answers a ON a.admin_log_id = l.id
             WHERE l.method::text IN (
                 '/garimpo.v1.SchedulesService/CreateSchedule',
                 '/garimpo.v1.SchedulesService/UpdateSchedule'
             )
             ORDER BY l.id",
            &[],
        )
        .await
        .unwrap();
    let methods: Vec<(String, i16)> =
        audit_rows.iter().map(|row| (row.get(0), row.get(1))).collect();
    assert_eq!(
        methods,
        vec![
            ("/garimpo.v1.SchedulesService/CreateSchedule".to_owned(), 3),
            ("/garimpo.v1.SchedulesService/UpdateSchedule".to_owned(), 3),
            ("/garimpo.v1.SchedulesService/CreateSchedule".to_owned(), 5),
            ("/garimpo.v1.SchedulesService/UpdateSchedule".to_owned(), 5),
            ("/garimpo.v1.SchedulesService/CreateSchedule".to_owned(), 0),
            ("/garimpo.v1.SchedulesService/CreateSchedule".to_owned(), 0),
            ("/garimpo.v1.SchedulesService/CreateSchedule".to_owned(), 3),
            ("/garimpo.v1.SchedulesService/UpdateSchedule".to_owned(), 3),
            ("/garimpo.v1.SchedulesService/CreateSchedule".to_owned(), 6),
            ("/garimpo.v1.SchedulesService/UpdateSchedule".to_owned(), 6),
            ("/garimpo.v1.SchedulesService/CreateSchedule".to_owned(), 9),
            ("/garimpo.v1.SchedulesService/UpdateSchedule".to_owned(), 9),
        ],
    );
}
