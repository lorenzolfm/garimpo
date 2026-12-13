const OPERATOR_EMAIL: &str = "operator@example.com";
const NEW_PASSWORD: &str = "correct horse battery staple";

type AdminClient =
    crate::proto::admin::admin_service_client::AdminServiceClient<tonic::transport::Channel>;
type CiClient =
    crate::proto::garimpo_service_client::GarimpoServiceClient<tonic::transport::Channel>;

fn with_bearer<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    let value = format!("Bearer {token}").parse().unwrap();
    request.metadata_mut().insert("authorization", value);
    request
}

async fn signed_in_operator_token(served: &crate::testing::Served) -> String {
    let (database, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );
    let hasher = password::Hasher::new(std::num::NonZeroU8::MIN);
    let (cipher, indexes) = (seal::testing::cipher(), blind_index::testing::indexes());
    let email = features::admins::Email::try_from(OPERATOR_EMAIL.to_owned()).unwrap();
    let pool = database.pool();
    let prepared = features::admins::prepare(&pool, &hasher, &cipher, &indexes, &email);
    let features::admins::PrepareOutcome::Prepared(prepared) = prepared.await.unwrap() else {
        panic!("operator email already exists");
    };
    let password = prepared.password().expose().to_owned();
    let host =
        database::queries::admin_users::Host::try_from("garimpo-ci-test".to_owned()).unwrap();
    let created = features::admins::create(&pool, prepared, &host).await.unwrap();
    assert!(matches!(created, features::admins::CreateOutcome::Created(_)));

    let mut admin = AdminClient::connect(served.admin_url.clone()).await.unwrap();
    let signed_in = admin
        .sign_in(crate::proto::admin::SignInRequest {
            email: OPERATOR_EMAIL.to_owned(),
            password: password.clone(),
            second_factor: Some(crate::proto::admin::sign_in_request::SecondFactor::None(())),
        })
        .await
        .unwrap()
        .into_inner();
    let initial_token = signed_in.session_token;

    admin
        .change_password(with_bearer(
            crate::proto::admin::ChangePasswordRequest {
                current_password: password,
                new_password: NEW_PASSWORD.to_owned(),
                second_factor: Some(
                    crate::proto::admin::change_password_request::SecondFactor::None(()),
                ),
            },
            &initial_token,
        ))
        .await
        .unwrap();

    let fresh = admin
        .sign_in(crate::proto::admin::SignInRequest {
            email: OPERATOR_EMAIL.to_owned(),
            password: NEW_PASSWORD.to_owned(),
            second_factor: Some(crate::proto::admin::sign_in_request::SecondFactor::None(())),
        })
        .await
        .unwrap()
        .into_inner();
    fresh.session_token
}

#[tokio::test]
async fn unauthenticated_operator_rpcs_are_rejected() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut ci = CiClient::connect(served.grpc_url.clone()).await.unwrap();

    let pair_err = ci
        .create_pairing_token(crate::proto::CreateFleetPairingTokenRequest {
            label: "builder-01".to_owned(),
        })
        .await
        .err()
        .expect("unauthenticated create_pairing_token must fail");
    assert_eq!(pair_err.code(), tonic::Code::Unauthenticated);

    let project_err = ci
        .register_project(crate::proto::RegisterProjectRequest {
            name: "garimpo".to_owned(),
            repo_url: "https://example.com/garimpo.git".to_owned(),
            default_branch: "main".to_owned(),
            target_nix_system: "x86_64-linux".to_owned(),
        })
        .await
        .unwrap_err();
    assert_eq!(project_err.code(), tonic::Code::Unauthenticated);

    let run_err = ci
        .dispatch_run(crate::proto::DispatchRunRequest {
            project_id: uuid::Uuid::nil().to_string(),
            git_ref: "main".to_owned(),
            job_type: "nix_build".to_owned(),
        })
        .await
        .unwrap_err();
    assert_eq!(run_err.code(), tonic::Code::Unauthenticated);
}

#[tokio::test]
async fn pairing_token_is_single_use_and_respects_expiry() {
    let served = crate::testing::Served::start().await.unwrap();
    let operator_token = signed_in_operator_token(&served).await;
    let mut ci = CiClient::connect(served.grpc_url.clone()).await.unwrap();

    let created = ci
        .create_pairing_token(with_bearer(
            crate::proto::CreateFleetPairingTokenRequest { label: "linux-box".to_owned() },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_ne!(created.token, "");

    let registered = ci
        .register_machine(crate::proto::RegisterMachineRequest {
            pairing_token: created.token.clone(),
            name: "linux-box".to_owned(),
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            nix_system: "x86_64-linux".to_owned(),
            cpu_cores: 8,
        })
        .await
        .unwrap()
        .into_inner();
    assert_ne!(registered.worker_credential, "");
    assert_eq!(registered.machine.as_ref().unwrap().name, "linux-box");

    // Second redemption of the same token must fail.
    let reused = ci
        .register_machine(crate::proto::RegisterMachineRequest {
            pairing_token: created.token,
            name: "linux-box-2".to_owned(),
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            nix_system: "x86_64-linux".to_owned(),
            cpu_cores: 8,
        })
        .await
        .err()
        .expect("reused pairing token must fail");
    assert!(
        matches!(reused.code(), tonic::Code::Unauthenticated | tonic::Code::FailedPrecondition),
        "unexpected error code for reused pairing token: {reused:?}"
    );

    // Expired pairing token must be rejected.
    let expired_token = ci
        .create_pairing_token(with_bearer(
            crate::proto::CreateFleetPairingTokenRequest { label: "expired-box".to_owned() },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner();

    let db = served.look().await.unwrap();
    db.execute(
        "UPDATE ci_pairing_tokens
         SET created_at = created_at - interval '20 minutes',
             expires_at = expires_at - interval '20 minutes'
         WHERE used_at IS NULL",
        &[],
    )
    .await
    .unwrap();

    let expired_err = ci
        .register_machine(crate::proto::RegisterMachineRequest {
            pairing_token: expired_token.token,
            name: "expired-box".to_owned(),
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            nix_system: "x86_64-linux".to_owned(),
            cpu_cores: 4,
        })
        .await
        .err()
        .expect("expired pairing token must fail");
    assert!(
        matches!(
            expired_err.code(),
            tonic::Code::Unauthenticated | tonic::Code::FailedPrecondition
        ),
        "unexpected error code for expired pairing token: {expired_err:?}"
    );
}

#[tokio::test]
async fn worker_heartbeat_claim_matches_nix_system_and_reports_outcome() {
    let served = crate::testing::Served::start().await.unwrap();
    let operator_token = signed_in_operator_token(&served).await;
    let mut ci = CiClient::connect(served.grpc_url.clone()).await.unwrap();

    // Pair an x86_64-linux worker.
    let pairing = ci
        .create_pairing_token(with_bearer(
            crate::proto::CreateFleetPairingTokenRequest { label: "builder-x86-01".to_owned() },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let registered = ci
        .register_machine(crate::proto::RegisterMachineRequest {
            pairing_token: pairing.token,
            name: "builder-x86-01".to_owned(),
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            nix_system: "x86_64-linux".to_owned(),
            cpu_cores: 16,
        })
        .await
        .unwrap()
        .into_inner();
    let worker_cred = registered.worker_credential;
    let machine_id = registered.machine.unwrap().id;

    // Invalid credential fails heartbeat.
    let bad_hb = ci
        .heartbeat(with_bearer(
            crate::proto::MachineHeartbeatRequest {
                os: "linux".to_owned(),
                arch: "x86_64".to_owned(),
                nix_system: "x86_64-linux".to_owned(),
                cpu_cores: 16,
            },
            "not-a-valid-credential",
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_hb.code(), tonic::Code::Unauthenticated);

    // Valid credential succeeds heartbeat.
    ci.heartbeat(with_bearer(
        crate::proto::MachineHeartbeatRequest {
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            nix_system: "x86_64-linux".to_owned(),
            cpu_cores: 16,
        },
        &worker_cred,
    ))
    .await
    .unwrap();

    // Register two projects: one aarch64-linux, one x86_64-linux.
    let arm_project = ci
        .register_project(with_bearer(
            crate::proto::RegisterProjectRequest {
                name: "arm-service".to_owned(),
                repo_url: "https://example.com/arm-service.git".to_owned(),
                default_branch: "main".to_owned(),
                target_nix_system: "aarch64-linux".to_owned(),
            },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let x86_project = ci
        .register_project(with_bearer(
            crate::proto::RegisterProjectRequest {
                name: "x86-service".to_owned(),
                repo_url: "https://example.com/x86-service.git".to_owned(),
                default_branch: "main".to_owned(),
                target_nix_system: "x86_64-linux".to_owned(),
            },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    // Dispatch one run for each project.
    let _arm_run = ci
        .dispatch_run(with_bearer(
            crate::proto::DispatchRunRequest {
                project_id: arm_project.id.clone(),
                git_ref: "main".to_owned(),
                job_type: "nix_build".to_owned(),
            },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    let x86_run = ci
        .dispatch_run(with_bearer(
            crate::proto::DispatchRunRequest {
                project_id: x86_project.id.clone(),
                git_ref: "main".to_owned(),
                job_type: "cargo_test".to_owned(),
            },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    let x86_run_second = ci
        .dispatch_run(with_bearer(
            crate::proto::DispatchRunRequest {
                project_id: x86_project.id.clone(),
                git_ref: "release".to_owned(),
                job_type: "nix_build".to_owned(),
            },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    // x86_64-linux worker claims the oldest matching x86_64-linux run first (FIFO).
    let claimed = ci
        .claim_run(with_bearer(crate::proto::ClaimRunRequest {}, &worker_cred))
        .await
        .unwrap()
        .into_inner();
    let job = claimed.claimed.expect("expected matching x86_64-linux job");
    let claimed_run = job.run.expect("expected run payload");
    assert_eq!(claimed_run.id, x86_run.id);
    assert_eq!(claimed_run.project_name, "x86-service");
    assert_eq!(claimed_run.job_type, "cargo_test");
    assert_eq!(job.repo_url, "https://example.com/x86-service.git");

    // Second claim picks up the second queued x86_64-linux run.
    let second_claim = ci
        .claim_run(with_bearer(crate::proto::ClaimRunRequest {}, &worker_cred))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(second_claim.claimed.unwrap().run.unwrap().id, x86_run_second.id);

    // Third claim returns None (arm run is skipped due to NixSystem mismatch).
    let third_claim = ci
        .claim_run(with_bearer(crate::proto::ClaimRunRequest {}, &worker_cred))
        .await
        .unwrap()
        .into_inner();
    assert!(third_claim.claimed.is_none());

    // Report succeeded outcome + log tail.
    let reported = ci
        .report_run_outcome(with_bearer(
            crate::proto::ReportRunOutcomeRequest {
                run_id: x86_run.id.clone(),
                status: "succeeded".to_owned(),
                exit_code: Some(0),
                log_tail: "running 12 tests\ntest result: ok. 12 passed".to_owned(),
            },
            &worker_cred,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();
    assert_eq!(reported.status, "succeeded");
    assert_eq!(reported.exit_code, Some(0));
    assert_eq!(reported.machine_id, machine_id);
    assert!(reported.log_tail.contains("12 passed"));

    // Overview reflects live fleet, projects, and runs.
    let overview = ci.get_overview(crate::proto::GetOverviewRequest {}).await.unwrap().into_inner();
    assert_eq!(overview.machines.len(), 1);
    assert!(overview.machines[0].online);
    assert_eq!(overview.projects.len(), 2);
    assert_eq!(overview.runs.len(), 3);
    let finished = overview.runs.iter().find(|r| r.id == x86_run.id).unwrap();
    assert_eq!(finished.status, "succeeded");
    assert_eq!(finished.machine_name, "builder-x86-01");
}
