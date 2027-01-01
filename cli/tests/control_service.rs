#[derive(Clone, Default)]
struct MockState {
    auth_header: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    list_request: std::sync::Arc<std::sync::Mutex<Option<garimpo_cli::proto::ListRunsRequest>>>,
    trigger_request:
        std::sync::Arc<std::sync::Mutex<Option<garimpo_cli::proto::TriggerRunRequest>>>,
    cancel_request: std::sync::Arc<std::sync::Mutex<Option<garimpo_cli::proto::CancelRunRequest>>>,
    rerun_request: std::sync::Arc<std::sync::Mutex<Option<garimpo_cli::proto::RerunRunRequest>>>,
    rerun_job_request:
        std::sync::Arc<std::sync::Mutex<Option<garimpo_cli::proto::RerunJobRequest>>>,
    logs_request:
        std::sync::Arc<std::sync::Mutex<Option<garimpo_cli::proto::StreamJobLogsRequest>>>,
}

impl MockState {
    fn record_auth<T>(&self, request: &tonic::Request<T>) {
        let header = request
            .metadata()
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if let Ok(mut guard) = self.auth_header.lock() {
            *guard = header;
        }
    }
}

fn ts(seconds: i64) -> prost_types::Timestamp {
    prost_types::Timestamp { seconds, nanos: 0 }
}

fn sample_run(id: i64, state: garimpo_cli::proto::RunState) -> garimpo_cli::proto::Run {
    garimpo_cli::proto::Run {
        ci_schedule: None,
        failure_cause: 0,
        id,
        project_id: 7,
        trigger_event: i32::from(garimpo_cli::proto::RunTriggerEvent::Push),
        ref_name: "refs/heads/main".to_owned(),
        head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        base_sha: Some("fedcba9876543210fedcba9876543210fedcba98".to_owned()),
        pr_number: None,
        actor: "alice".to_owned(),
        state: i32::from(state),
        cancel_reason: (state == garimpo_cli::proto::RunState::Cancelled)
            .then(|| i32::from(garimpo_cli::proto::RunCancelReason::UserRequested)),
        version: 1,
        annotations_version: 0,
        created_at: Some(ts(1_766_000_000)),
        started_at: Some(ts(1_766_000_010)),
        finished_at: matches!(
            state,
            garimpo_cli::proto::RunState::Succeeded
                | garimpo_cli::proto::RunState::Failed
                | garimpo_cli::proto::RunState::Cancelled
        )
        .then(|| ts(1_766_000_100)),
        updated_at: Some(ts(1_766_000_100)),
        root_flake_has_x86_64_linux_checks: Some(true),
        pr_sender_is_bot: None,
        pr_prior_human_push: None,
        activity: None,
        priority: i32::from(garimpo_cli::proto::RunPriority::Normal),
        priority_reason: i32::from(garimpo_cli::proto::RunPriorityReason::Default),
        superseded_by_run_id: None,
        public_id: None,
        inputs: std::collections::HashMap::new(),
    }
}

fn sample_job(
    id: i64,
    run_id: i64,
    state: garimpo_cli::proto::JobState,
    exit_code: Option<i32>,
) -> garimpo_cli::proto::Job {
    garimpo_cli::proto::Job {
        earlier_attempts: Vec::new(),
        failure_cause: 0,
        failure_line: None,
        id,
        run_id,
        name: "checks.x86_64-linux.test".to_owned(),
        kind: i32::from(garimpo_cli::proto::JobKind::NixBuild),
        depends_on: vec!["eval".to_owned()],
        required_arch: i32::from(garimpo_cli::proto::WorkerArch::X8664),
        required_labels: vec!["linux".to_owned()],
        spec_json: "{}".to_owned(),
        state: i32::from(state),
        attempt: 1,
        max_attempts: 2,
        worker_id: Some(3),
        lease_id: 11,
        lease_expires_at: None,
        github_check_run_id: None,
        summary_markdown: None,
        exit_code,
        created_at: Some(ts(1_766_000_000)),
        started_at: Some(ts(1_766_000_010)),
        finished_at: exit_code.map(|_| ts(1_766_000_090)),
        updated_at: Some(ts(1_766_000_090)),
        replaced_by_run_id: None,
        reused_from_run_id: None,
        public_id: Some("job_public_1".to_owned()),
        wait_reason: None,
        placement: None,
        network_failure: false,
        measured_size: None,
        expected_size: None,
        retry_at: None,
        lost_on_workers: Vec::new(),
        lost_lease_terminal: false,
    }
}

#[tonic::async_trait]
impl garimpo_cli::proto::control_service_server::ControlService for MockState {
    type WatchRunStream = tokio_stream::wrappers::ReceiverStream<
        Result<garimpo_cli::proto::WatchRunResponse, tonic::Status>,
    >;
    type StreamJobLogsStream = tokio_stream::wrappers::ReceiverStream<
        Result<garimpo_cli::proto::StreamJobLogsResponse, tonic::Status>,
    >;

    async fn create_pairing_token(
        &self,
        _request: tonic::Request<garimpo_cli::proto::CreatePairingTokenRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::CreatePairingTokenResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn get_dispatch_inputs(
        &self,
        _request: tonic::Request<garimpo_cli::proto::GetDispatchInputsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::GetDispatchInputsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_workers(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListWorkersRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListWorkersResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_cache_machines(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListCacheMachinesRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListCacheMachinesResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn update_worker(
        &self,
        _request: tonic::Request<garimpo_cli::proto::UpdateWorkerRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::UpdateWorkerResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn revoke_worker(
        &self,
        _request: tonic::Request<garimpo_cli::proto::RevokeWorkerRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::RevokeWorkerResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_projects(
        &self,
        request: tonic::Request<garimpo_cli::proto::ListProjectsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListProjectsResponse>, tonic::Status> {
        self.record_auth(&request);
        assert_eq!(request.get_ref().limit, Some(500));
        Ok(tonic::Response::new(garimpo_cli::proto::ListProjectsResponse {
            projects: vec![garimpo_cli::proto::Project {
                id: 7,
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: Some(1234),
                installation_id: Some(5678),
                visibility: i32::from(garimpo_cli::proto::ProjectVisibility::Public),
                trust_policy: None,
                default_labels: vec!["fast".to_owned()],
                config_override_toml: None,
                enabled: true,
                created_at: Some(ts(1_766_000_000)),
                updated_at: Some(ts(1_766_000_000)),
                managed_in_git: true,
                last_run_has_x86_64_linux_checks: Some(true),
                mode: i32::from(garimpo_cli::proto::ProjectMode::Gate),
                cache_name: None,
                default_branch: "main".to_owned(),
                config_sync_error: None,
                config_sync_error_at: None,
                hold_bot_pull_requests: false,
            }],
        }))
    }

    async fn list_undeclared_repos(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListUndeclaredReposRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListUndeclaredReposResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn upsert_project(
        &self,
        _request: tonic::Request<garimpo_cli::proto::UpsertProjectRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::UpsertProjectResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn upsert_project_secret(
        &self,
        _request: tonic::Request<garimpo_cli::proto::UpsertProjectSecretRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::UpsertProjectSecretResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn save_project_secret(
        &self,
        _request: tonic::Request<garimpo_cli::proto::SaveProjectSecretRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::SaveProjectSecretResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_project_secrets(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListProjectSecretsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListProjectSecretsResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn delete_project_secret(
        &self,
        _request: tonic::Request<garimpo_cli::proto::DeleteProjectSecretRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::DeleteProjectSecretResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_notify_channels(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListNotifyChannelsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListNotifyChannelsResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn create_notify_channel(
        &self,
        _request: tonic::Request<garimpo_cli::proto::CreateNotifyChannelRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::CreateNotifyChannelResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn update_notify_channel(
        &self,
        _request: tonic::Request<garimpo_cli::proto::UpdateNotifyChannelRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::UpdateNotifyChannelResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn delete_notify_channel(
        &self,
        _request: tonic::Request<garimpo_cli::proto::DeleteNotifyChannelRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::DeleteNotifyChannelResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn test_notify_channel(
        &self,
        _request: tonic::Request<garimpo_cli::proto::TestNotifyChannelRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::TestNotifyChannelResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_runs(
        &self,
        request: tonic::Request<garimpo_cli::proto::ListRunsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListRunsResponse>, tonic::Status> {
        self.record_auth(&request);
        if let Ok(mut guard) = self.list_request.lock() {
            *guard = Some(request.into_inner());
        }
        Ok(tonic::Response::new(garimpo_cli::proto::ListRunsResponse {
            runs: vec![
                sample_run(42, garimpo_cli::proto::RunState::Succeeded),
                sample_run(41, garimpo_cli::proto::RunState::Failed),
            ],
            next_before_id: Some(41),
        }))
    }

    async fn get_run(
        &self,
        request: tonic::Request<garimpo_cli::proto::GetRunRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::GetRunResponse>, tonic::Status> {
        self.record_auth(&request);
        let run_id = request.into_inner().run_id;
        if run_id == 401 {
            return Err(tonic::Status::unauthenticated("no session"));
        }
        if run_id == 404 {
            return Err(tonic::Status::not_found("run not found"));
        }
        Ok(tonic::Response::new(garimpo_cli::proto::GetRunResponse {
            run: Some(sample_run(run_id, garimpo_cli::proto::RunState::Succeeded)),
            jobs: vec![sample_job(101, run_id, garimpo_cli::proto::JobState::Succeeded, Some(0))],
            mcp_actions: vec![garimpo_cli::proto::McpRunAction {
                tool: "rerun_job".to_owned(),
                token_name: "agent".to_owned(),
                at: Some(ts(1_766_000_050)),
            }],
            job_ids_waiting_for_deploy_worker: Vec::new(),
            annotations: Vec::new(),
        }))
    }

    async fn list_run_annotations(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListRunAnnotationsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListRunAnnotationsResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn trigger_run(
        &self,
        request: tonic::Request<garimpo_cli::proto::TriggerRunRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::TriggerRunResponse>, tonic::Status> {
        self.record_auth(&request);
        let inner = request.into_inner();
        if let Ok(mut guard) = self.trigger_request.lock() {
            *guard = Some(inner);
        }
        Ok(tonic::Response::new(garimpo_cli::proto::TriggerRunResponse {
            run: Some(sample_run(55, garimpo_cli::proto::RunState::Pending)),
            jobs: vec![sample_job(201, 55, garimpo_cli::proto::JobState::Queued, None)],
        }))
    }

    async fn cancel_run(
        &self,
        request: tonic::Request<garimpo_cli::proto::CancelRunRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::CancelRunResponse>, tonic::Status> {
        self.record_auth(&request);
        let inner = request.into_inner();
        let run_id = inner.run_id;
        if let Ok(mut guard) = self.cancel_request.lock() {
            *guard = Some(inner);
        }
        Ok(tonic::Response::new(garimpo_cli::proto::CancelRunResponse {
            run: Some(sample_run(run_id, garimpo_cli::proto::RunState::Cancelled)),
            jobs: vec![sample_job(202, run_id, garimpo_cli::proto::JobState::Cancelled, None)],
        }))
    }

    async fn rerun_run(
        &self,
        request: tonic::Request<garimpo_cli::proto::RerunRunRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::RerunRunResponse>, tonic::Status> {
        self.record_auth(&request);
        let inner = request.into_inner();
        let run_id = inner.run_id;
        if let Ok(mut guard) = self.rerun_request.lock() {
            *guard = Some(inner);
        }
        Ok(tonic::Response::new(garimpo_cli::proto::RerunRunResponse {
            run: Some(sample_run(run_id, garimpo_cli::proto::RunState::Pending)),
            jobs: vec![sample_job(203, run_id, garimpo_cli::proto::JobState::Queued, None)],
        }))
    }

    async fn rerun_job(
        &self,
        request: tonic::Request<garimpo_cli::proto::RerunJobRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::RerunJobResponse>, tonic::Status> {
        self.record_auth(&request);
        let inner = request.into_inner();
        let job_id = inner.job_id;
        if let Ok(mut guard) = self.rerun_job_request.lock() {
            *guard = Some(inner);
        }
        Ok(tonic::Response::new(garimpo_cli::proto::RerunJobResponse {
            job: Some(sample_job(job_id, 42, garimpo_cli::proto::JobState::Queued, None)),
            run: Some(sample_run(42, garimpo_cli::proto::RunState::Running)),
            requeued_dependents: Vec::new(),
        }))
    }

    async fn watch_run(
        &self,
        request: tonic::Request<garimpo_cli::proto::WatchRunRequest>,
    ) -> Result<tonic::Response<Self::WatchRunStream>, tonic::Status> {
        self.record_auth(&request);
        let run_id = request.into_inner().run_id;
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            match run_id {
                100 => {
                    drop(
                        tx.send(Ok(garimpo_cli::proto::WatchRunResponse {
                            run: Some(sample_run(100, garimpo_cli::proto::RunState::Running)),
                            jobs: vec![sample_job(
                                1,
                                100,
                                garimpo_cli::proto::JobState::Running,
                                None,
                            )],
                            job_ids_waiting_for_deploy_worker: Vec::new(),
                        }))
                        .await,
                    );
                    drop(
                        tx.send(Ok(garimpo_cli::proto::WatchRunResponse {
                            run: Some(sample_run(100, garimpo_cli::proto::RunState::Succeeded)),
                            jobs: vec![sample_job(
                                1,
                                100,
                                garimpo_cli::proto::JobState::Succeeded,
                                Some(0),
                            )],
                            job_ids_waiting_for_deploy_worker: Vec::new(),
                        }))
                        .await,
                    );
                },
                101 => {
                    drop(
                        tx.send(Ok(garimpo_cli::proto::WatchRunResponse {
                            run: Some(sample_run(101, garimpo_cli::proto::RunState::Failed)),
                            jobs: vec![sample_job(
                                2,
                                101,
                                garimpo_cli::proto::JobState::Failed,
                                Some(1),
                            )],
                            job_ids_waiting_for_deploy_worker: Vec::new(),
                        }))
                        .await,
                    );
                },
                102 => {
                    drop(
                        tx.send(Ok(garimpo_cli::proto::WatchRunResponse {
                            run: Some(sample_run(102, garimpo_cli::proto::RunState::Cancelled)),
                            jobs: vec![sample_job(
                                3,
                                102,
                                garimpo_cli::proto::JobState::Cancelled,
                                None,
                            )],
                            job_ids_waiting_for_deploy_worker: Vec::new(),
                        }))
                        .await,
                    );
                },
                _ => {
                    drop(
                        tx.send(Ok(garimpo_cli::proto::WatchRunResponse {
                            run: Some(sample_run(run_id, garimpo_cli::proto::RunState::Running)),
                            jobs: vec![sample_job(
                                4,
                                run_id,
                                garimpo_cli::proto::JobState::Running,
                                None,
                            )],
                            job_ids_waiting_for_deploy_worker: Vec::new(),
                        }))
                        .await,
                    );
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                },
            }
        });
        Ok(tonic::Response::new(tokio_stream::wrappers::ReceiverStream::new(rx)))
    }

    async fn get_job_test_timings(
        &self,
        _request: tonic::Request<garimpo_cli::proto::GetJobTestTimingsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::GetJobTestTimingsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn stream_job_logs(
        &self,
        request: tonic::Request<garimpo_cli::proto::StreamJobLogsRequest>,
    ) -> Result<tonic::Response<Self::StreamJobLogsStream>, tonic::Status> {
        self.record_auth(&request);
        let inner = request.into_inner();
        let job_id = inner.job_id;
        if let Ok(mut guard) = self.logs_request.lock() {
            *guard = Some(inner);
        }
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        tokio::spawn(async move {
            if job_id == 999 {
                let block = vec![b'A'; 32 * 1024];
                for index in 0..3_u32 {
                    let offset = index * 32 * 1024;
                    let seq = i64::from(index) + 1;
                    drop(
                        tx.send(Ok(garimpo_cli::proto::StreamJobLogsResponse {
                            chunk: Some(garimpo_cli::proto::JobLogChunk {
                                job_id,
                                seq,
                                stream: i32::from(garimpo_cli::proto::JobLogStream::Stdout),
                                data: block.clone(),
                                byte_offset: offset,
                                created_at: Some(ts(1_766_000_020 + i64::from(index))),
                                received_at: None,
                            }),
                        }))
                        .await,
                    );
                }
                return;
            }

            if job_id == 888 {
                drop(
                    tx.send(Ok(garimpo_cli::proto::StreamJobLogsResponse {
                        chunk: Some(garimpo_cli::proto::JobLogChunk {
                            job_id,
                            seq: 1,
                            stream: i32::from(garimpo_cli::proto::JobLogStream::Stdout),
                            data: b"waiting...\n".to_vec(),
                            byte_offset: 0,
                            created_at: Some(ts(1_766_000_020)),
                            received_at: None,
                        }),
                    }))
                    .await,
                );
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                return;
            }

            let chunks = [
                (1, garimpo_cli::proto::JobLogStream::Stdout, b"hello stdout\n".as_slice()),
                (2, garimpo_cli::proto::JobLogStream::Stderr, b"warn stderr\n".as_slice()),
                (3, garimpo_cli::proto::JobLogStream::System, b"job finished".as_slice()),
            ];
            for (seq, stream, data) in chunks {
                drop(
                    tx.send(Ok(garimpo_cli::proto::StreamJobLogsResponse {
                        chunk: Some(garimpo_cli::proto::JobLogChunk {
                            job_id,
                            seq,
                            stream: i32::from(stream),
                            data: data.to_vec(),
                            byte_offset: 0,
                            created_at: Some(ts(1_766_000_020 + seq)),
                            received_at: (seq != 3).then_some(ts(seq)),
                        }),
                    }))
                    .await,
                );
            }
        });
        Ok(tonic::Response::new(tokio_stream::wrappers::ReceiverStream::new(rx)))
    }

    async fn get_project_performance(
        &self,
        _request: tonic::Request<garimpo_cli::proto::GetProjectPerformanceRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::GetProjectPerformanceResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn get_failure_trend(
        &self,
        _request: tonic::Request<garimpo_cli::proto::GetFailureTrendRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::GetFailureTrendResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_insights(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListInsightsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListInsightsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn create_insight(
        &self,
        _request: tonic::Request<garimpo_cli::proto::CreateInsightRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::CreateInsightResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn sweep_insights(
        &self,
        _request: tonic::Request<garimpo_cli::proto::SweepInsightsRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::SweepInsightsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn handoff_insight(
        &self,
        _request: tonic::Request<garimpo_cli::proto::HandoffInsightRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::HandoffInsightResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn dismiss_insight(
        &self,
        _request: tonic::Request<garimpo_cli::proto::DismissInsightRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::DismissInsightResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn list_webhook_deliveries(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ListWebhookDeliveriesRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ListWebhookDeliveriesResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn get_webhook_delivery(
        &self,
        _request: tonic::Request<garimpo_cli::proto::GetWebhookDeliveryRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::GetWebhookDeliveryResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }

    async fn replay_webhook_delivery(
        &self,
        _request: tonic::Request<garimpo_cli::proto::ReplayWebhookDeliveryRequest>,
    ) -> Result<tonic::Response<garimpo_cli::proto::ReplayWebhookDeliveryResponse>, tonic::Status>
    {
        Err(tonic::Status::unimplemented("unused"))
    }
}

async fn start_mock_server() -> std::io::Result<(String, MockState, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
    let state = MockState::default();
    let service =
        garimpo_cli::proto::control_service_server::ControlServiceServer::new(state.clone());
    let handle = tokio::spawn(async move {
        drop(
            tonic::transport::Server::builder()
                .add_service(service)
                .serve_with_incoming(incoming)
                .await,
        );
    });
    Ok((format!("http://{addr}"), state, handle))
}

fn signed_in() -> garimpo_cli::config::EnvVars {
    garimpo_cli::config::EnvVars {
        token: Some("secret-token-123".to_owned()),
        ..garimpo_cli::config::EnvVars::default()
    }
}

#[tokio::test]
async fn run_list_resolves_project_slug_forwards_filters_and_attaches_bearer_token() {
    let (server, state, handle) = start_mock_server().await.unwrap();
    let command = garimpo_cli::args::Command::parse([
        "--server",
        &server,
        "--json",
        "run",
        "list",
        "--project",
        "garimpo",
        "--state",
        "failed",
        "--ref",
        "refs/heads/main",
        "--event",
        "push",
        "--actor",
        "alice",
        "--sha",
        "0123456789abcdef0123456789abcdef01234567",
        "--limit",
        "10",
        "--before-id",
        "99",
    ])
    .unwrap();
    let env = signed_in();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let outcome = garimpo_cli::run_with_shutdown(
        &command,
        &env,
        &mut stdout,
        &mut stderr,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(outcome, garimpo_cli::commands::RunOutcome::Success);
    assert_eq!(stderr, Vec::<u8>::new());

    assert_eq!(state.auth_header.lock().unwrap().as_deref(), Some("Bearer secret-token-123"));
    let req = state.list_request.lock().unwrap().clone().unwrap();
    assert_eq!(req.project_id, Some(7));
    assert_eq!(req.state, Some(i32::from(garimpo_cli::proto::RunState::Failed)));
    assert_eq!(req.ref_name.as_deref(), Some("refs/heads/main"));
    assert_eq!(req.trigger_event, Some(i32::from(garimpo_cli::proto::RunTriggerEvent::Push)));
    assert_eq!(req.actor.as_deref(), Some("alice"));
    assert_eq!(req.head_sha.as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
    assert_eq!(req.limit, Some(10));
    assert_eq!(req.before_id, Some(99));

    let json: serde_json::Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(json["runs"].as_array().unwrap().len(), 2);
    assert_eq!(json["next_before_id"], 41);
    handle.abort();
}

#[tokio::test]
async fn run_view_outputs_metadata_jobs_and_json() {
    let (server, _state, handle) = start_mock_server().await.unwrap();
    let command =
        garimpo_cli::args::Command::parse(["run", "view", "42", "--server", &server]).unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let outcome = garimpo_cli::run_with_shutdown(
        &command,
        &signed_in(),
        &mut stdout,
        &mut stderr,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(outcome, garimpo_cli::commands::RunOutcome::Success);
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("run:           #42"));
    assert!(text.contains("checks.x86_64-linux.test"));
    assert!(text.contains("rerun_job"));

    let json_cmd =
        garimpo_cli::args::Command::parse(["run", "view", "42", "--server", &server, "--json"])
            .unwrap();
    let mut json_out = Vec::new();
    garimpo_cli::run_with_shutdown(
        &json_cmd,
        &signed_in(),
        &mut json_out,
        &mut stderr,
        std::future::pending(),
    )
    .await
    .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&json_out).unwrap();
    assert_eq!(parsed["run"]["id"], 42);
    assert_eq!(parsed["jobs"][0]["worker_id"], 3);
    handle.abort();
}

#[tokio::test]
async fn run_watch_streams_updates_and_maps_terminal_states_and_shutdown() {
    let (server, _state, handle) = start_mock_server().await.unwrap();
    let env = signed_in();

    let ok_cmd =
        garimpo_cli::args::Command::parse(["run", "watch", "100", "--server", &server, "--json"])
            .unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let outcome =
        garimpo_cli::run_with_shutdown(&ok_cmd, &env, &mut out, &mut err, std::future::pending())
            .await
            .unwrap();
    assert_eq!(outcome, garimpo_cli::commands::RunOutcome::Success);
    let lines: Vec<&str> = std::str::from_utf8(&out).unwrap().lines().collect();
    assert_eq!(lines.len(), 2);
    let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    let second: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(first["run"]["state"], "running");
    assert_eq!(second["run"]["state"], "succeeded");

    let fail_cmd =
        garimpo_cli::args::Command::parse(["run", "watch", "101", "--server", &server]).unwrap();
    let mut fail_out = Vec::new();
    let fail_outcome = garimpo_cli::run_with_shutdown(
        &fail_cmd,
        &env,
        &mut fail_out,
        &mut err,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(fail_outcome, garimpo_cli::commands::RunOutcome::RunFailed);

    let cancel_cmd =
        garimpo_cli::args::Command::parse(["run", "watch", "102", "--server", &server]).unwrap();
    let mut cancel_out = Vec::new();
    let cancel_outcome = garimpo_cli::run_with_shutdown(
        &cancel_cmd,
        &env,
        &mut cancel_out,
        &mut err,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(cancel_outcome, garimpo_cli::commands::RunOutcome::RunFailed);

    let interrupt_cmd =
        garimpo_cli::args::Command::parse(["run", "watch", "103", "--server", &server]).unwrap();
    let mut interrupt_out = Vec::new();
    let interrupted =
        garimpo_cli::run_with_shutdown(&interrupt_cmd, &env, &mut interrupt_out, &mut err, async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        })
        .await
        .unwrap();
    assert_eq!(interrupted, garimpo_cli::commands::RunOutcome::Interrupted);
    handle.abort();
}

#[tokio::test]
async fn run_logs_json_timestamps_leave_legacy_chunks_and_text_alone() {
    let (server, _, handle) = start_mock_server().await.unwrap();
    let cmd = garimpo_cli::args::Command::parse([
        "run",
        "logs",
        "10",
        "--server",
        &server,
        "--timestamps",
        "--json",
    ])
    .unwrap();
    let mut stdout = Vec::new();
    let outcome = garimpo_cli::run_with_shutdown(
        &cmd,
        &signed_in(),
        &mut stdout,
        &mut Vec::new(),
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(outcome, garimpo_cli::commands::RunOutcome::Success);
    let lines: Vec<serde_json::Value> = String::from_utf8(stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["data"], "hello stdout\n");
    assert_eq!(lines[0]["received_at"], "1970-01-01T00:00:01Z");
    assert_eq!(lines[1]["received_at"], "1970-01-01T00:00:02Z");
    assert!(lines[2].get("received_at").is_none());
    handle.abort();
}

#[tokio::test]
async fn run_logs_streams_stdout_stderr_system_and_exceeds_64kib_without_truncation() {
    let (server, state, handle) = start_mock_server().await.unwrap();
    let env = signed_in();

    let cmd = garimpo_cli::args::Command::parse([
        "run",
        "logs",
        "10",
        "--server",
        &server,
        "--follow",
        "--after-seq",
        "5",
    ])
    .unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let outcome = garimpo_cli::run_with_shutdown(
        &cmd,
        &env,
        &mut stdout,
        &mut stderr,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(outcome, garimpo_cli::commands::RunOutcome::Success);
    assert_eq!(String::from_utf8(stdout).unwrap(), "hello stdout\n");
    assert_eq!(String::from_utf8(stderr).unwrap(), "warn stderr\n[system] job finished\n");

    let req = (*state.logs_request.lock().unwrap()).unwrap();
    assert_eq!(req.job_id, 10);
    assert!(req.follow);
    assert_eq!(req.after_seq, Some(5));

    let large_cmd =
        garimpo_cli::args::Command::parse(["run", "logs", "999", "--server", &server, "--follow"])
            .unwrap();
    let mut large_stdout = Vec::new();
    let mut large_stderr = Vec::new();
    let large_outcome = garimpo_cli::run_with_shutdown(
        &large_cmd,
        &env,
        &mut large_stdout,
        &mut large_stderr,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(large_outcome, garimpo_cli::commands::RunOutcome::Success);
    assert_eq!(large_stdout.len(), 96 * 1024);
    assert_eq!(large_stderr, Vec::<u8>::new());

    let interrupt_cmd =
        garimpo_cli::args::Command::parse(["run", "logs", "888", "--server", &server, "--follow"])
            .unwrap();
    let mut int_stdout = Vec::new();
    let mut int_stderr = Vec::new();
    let interrupted = garimpo_cli::run_with_shutdown(
        &interrupt_cmd,
        &env,
        &mut int_stdout,
        &mut int_stderr,
        async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        },
    )
    .await
    .unwrap();
    assert_eq!(interrupted, garimpo_cli::commands::RunOutcome::Interrupted);
    handle.abort();
}

#[tokio::test]
async fn mutations_trigger_cancel_rerun_and_rerun_job_work_with_json() {
    let (server, state, handle) = start_mock_server().await.unwrap();
    let env = signed_in();

    let trigger_cmd = garimpo_cli::args::Command::parse([
        "run",
        "trigger",
        "--server",
        &server,
        "--project-id",
        "7",
        "--ref",
        "refs/heads/main",
        "--sha",
        "0123456789abcdef0123456789abcdef01234567",
        "--actor",
        "bob",
        "--json",
    ])
    .unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    garimpo_cli::run_with_shutdown(&trigger_cmd, &env, &mut out, &mut err, std::future::pending())
        .await
        .unwrap();
    let trig_req = state.trigger_request.lock().unwrap().clone().unwrap();
    assert_eq!(trig_req.project_id, 7);
    assert_eq!(trig_req.actor, "bob");
    assert_eq!(trig_req.jobs.len(), 1);
    assert_eq!(trig_req.jobs[0].required_labels, vec!["fast".to_owned()]);
    let trig_json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(trig_json["run"]["id"], 55);

    let cancel_cmd = garimpo_cli::args::Command::parse([
        "run",
        "cancel",
        "55",
        "--server",
        &server,
        "--reason",
        "superseded",
        "--json",
    ])
    .unwrap();
    out.clear();
    garimpo_cli::run_with_shutdown(&cancel_cmd, &env, &mut out, &mut err, std::future::pending())
        .await
        .unwrap();
    let cancel_req = (*state.cancel_request.lock().unwrap()).unwrap();
    assert_eq!(cancel_req.run_id, 55);
    assert_eq!(
        cancel_req.reason,
        Some(garimpo_cli::proto::cancel_run_request::Reason::Superseded(()))
    );

    let rerun_failed_cmd = garimpo_cli::args::Command::parse([
        "run",
        "rerun",
        "55",
        "--server",
        &server,
        "--failed-only",
        "--json",
    ])
    .unwrap();
    out.clear();
    garimpo_cli::run_with_shutdown(
        &rerun_failed_cmd,
        &env,
        &mut out,
        &mut err,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(
        state.rerun_request.lock().unwrap().as_ref().unwrap().mode,
        i32::from(garimpo_cli::proto::RerunRunMode::FailedOnly)
    );

    let rerun_all_cmd = garimpo_cli::args::Command::parse([
        "run", "rerun", "55", "--server", &server, "--all", "--json",
    ])
    .unwrap();
    out.clear();
    garimpo_cli::run_with_shutdown(
        &rerun_all_cmd,
        &env,
        &mut out,
        &mut err,
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(
        state.rerun_request.lock().unwrap().as_ref().unwrap().mode,
        i32::from(garimpo_cli::proto::RerunRunMode::All)
    );

    let rerun_job_cmd = garimpo_cli::args::Command::parse([
        "run",
        "rerun-job",
        "203",
        "--server",
        &server,
        "--json",
    ])
    .unwrap();
    out.clear();
    garimpo_cli::run_with_shutdown(
        &rerun_job_cmd,
        &env,
        &mut out,
        &mut err,
        std::future::pending(),
    )
    .await
    .unwrap();
    let rerun_job_req = state.rerun_job_request.lock().unwrap();
    let rerun_job_req = rerun_job_req.as_ref().unwrap();
    assert_eq!(rerun_job_req.job_id, 203);
    assert_eq!(rerun_job_req.include_downstream, Some(true));
    let rj_json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(rj_json["job"]["id"], 203);
    handle.abort();
}

#[tokio::test]
async fn binary_exit_codes_for_watch_errors_and_invalid_arguments() {
    let (server, _state, handle) = start_mock_server().await.unwrap();
    let bin = env!("CARGO_BIN_EXE_garimpo-cli");

    for (token, message) in [(None, "missing admin session"), (Some("stale"), "expired")] {
        let mut command = tokio::process::Command::new(bin);
        command.env_clear().args(["run", "view", "401", "--server", &server]);
        if let Some(token) = token {
            command.env("GARIMPO_TOKEN", token);
        }
        let output = command.output().await.unwrap();
        assert_eq!(output.status.code(), Some(1));
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(message), "{error}");
        assert!(error.contains("--token-file"), "{error}");
        assert!(error.contains("GARIMPO_TOKEN"), "{error}");
        assert!(!error.contains("stale"));
    }

    let ok_watch = tokio::process::Command::new(bin)
        .env_clear()
        .env("GARIMPO_TOKEN", "test-session")
        .args(["run", "watch", "100", "--server", &server])
        .output()
        .await
        .unwrap();
    assert_eq!(ok_watch.status.code(), Some(0));

    let failed_watch = tokio::process::Command::new(bin)
        .env_clear()
        .env("GARIMPO_TOKEN", "test-session")
        .args(["run", "watch", "101", "--server", &server])
        .output()
        .await
        .unwrap();
    assert_eq!(failed_watch.status.code(), Some(1));

    let not_found = tokio::process::Command::new(bin)
        .env_clear()
        .env("GARIMPO_TOKEN", "test-session")
        .args(["run", "view", "404", "--server", &server])
        .output()
        .await
        .unwrap();
    assert_eq!(not_found.status.code(), Some(1));
    let stderr_text = String::from_utf8(not_found.stderr).unwrap();
    assert!(stderr_text.contains("GetRun failed"));

    let bad_args = tokio::process::Command::new(bin)
        .env_clear()
        .env("GARIMPO_TOKEN", "test-session")
        .args(["run", "unknown"])
        .output()
        .await
        .unwrap();
    assert_eq!(bad_args.status.code(), Some(2));

    let unreachable = tokio::process::Command::new(bin)
        .env_clear()
        .env("GARIMPO_TOKEN", "test-session")
        .args(["run", "list", "--server", "http://127.0.0.1:1"])
        .output()
        .await
        .unwrap();
    assert_eq!(unreachable.status.code(), Some(1));
    let unreachable_err = String::from_utf8(unreachable.stderr).unwrap();
    assert!(unreachable_err.contains("failed to connect to ControlService"));

    handle.abort();
}

#[tokio::test]
async fn shutdown_preempts_stream_setup() {
    for command in ["watch", "logs"] {
        let args = garimpo_cli::args::Command::parse([
            "--server",
            "http://127.0.0.1:1",
            "run",
            command,
            "1",
        ])
        .unwrap();
        let outcome = garimpo_cli::run_with_shutdown(
            &args,
            &signed_in(),
            &mut Vec::new(),
            &mut Vec::new(),
            std::future::ready(()),
        )
        .await
        .unwrap();
        assert_eq!(outcome, garimpo_cli::commands::RunOutcome::Interrupted);
    }
}
