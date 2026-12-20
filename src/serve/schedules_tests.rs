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

async fn setup_project(
    served: &crate::testing::Served,
    control_token: &str,
) -> crate::proto::DomainProject {
    let mut projects = ProjectsClient::connect(served.admin_url.clone()).await.unwrap();
    let upserted = projects
        .upsert_domain_project(with_bearer(
            crate::proto::UpsertDomainProjectRequest {
                slug: "sched-e2e".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "sched-e2e".to_owned(),
                github_repo_id: 90_254,
                installation_id: 42,
                default_branch: "main".to_owned(),
                visibility: Some(crate::proto::ProjectVisibilityChoice {
                    visibility: Some(crate::proto::project_visibility_choice::Visibility::Public(
                        (),
                    )),
                }),
                trust_policy: Some(crate::proto::TrustPolicyChoice {
                    policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
                }),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
            },
            control_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    projects
        .sync_project_config(with_bearer(
            crate::proto::SyncProjectConfigRequest {
                slug: upserted.slug.clone(),
                config_toml: PROJECT_TOML.to_owned(),
            },
            control_token,
        ))
        .await
        .unwrap();
    upserted
}

#[tokio::test]
async fn schedules_grpc_end_to_end_lifecycle_auth_and_audit_log() {
    let served = crate::testing::Served::start().await.unwrap();
    let control_token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let project = setup_project(&served, &control_token).await;
    let (ended_token, admin_token) = create_admin_session(&served).await;
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.admin_url.clone()).await.unwrap();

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
        .get_run(with_bearer(
            crate::proto::RunsServiceGetRunRequest { public_id: run.public_id.clone() },
            &control_token,
        ))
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
    assert_eq!(audit_json["time_zone"], "America/Sao_Paulo");
    assert_eq!(audit_json["days_of_week"]["monday"], true);
    assert_eq!(audit_json["days_of_week"]["sunday"], true);
}

#[tokio::test]
async fn concurrent_overlapping_book_slot_rpcs_refuse_the_loser() {
    let served = crate::testing::Served::start().await.unwrap();
    let control_token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let project = setup_project(&served, &control_token).await;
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
    let control_token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let project = setup_project(&served, &control_token).await;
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
    let control_token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let project = setup_project(&served, &control_token).await;
    let (_ended, admin_token) = create_admin_session(&served).await;
    let mut schedules = SchedulesClient::connect(served.grpc_url.clone()).await.unwrap();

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
        .get_schedule(crate::proto::GetScheduleRequest { public_id: schedule.public_id })
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();
    assert_eq!(final_schedule.next_shard, Some(0));
    let final_coverage = final_schedule.shard_coverage.unwrap();
    assert_eq!(final_coverage.recent_slots_count, 3);
    assert_eq!(final_coverage.covered_shards, vec![0, 1, 2]);
}
