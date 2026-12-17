pub(crate) struct Observability {
    pub(crate) state: crate::state::AppState,
}

fn proto_probe_kind(kind: database::types::observability::ProjectProbeKind) -> i32 {
    match kind {
        database::types::observability::ProjectProbeKind::Metrics => {
            crate::proto::ProjectProbeKind::Metrics.into()
        },
        database::types::observability::ProjectProbeKind::Logs => {
            crate::proto::ProjectProbeKind::Logs.into()
        },
        database::types::observability::ProjectProbeKind::Traces => {
            crate::proto::ProjectProbeKind::Traces.into()
        },
    }
}

fn proto_datasource_uid(uid: database::types::observability::ObservabilityDatasourceUid) -> i32 {
    match uid {
        database::types::observability::ObservabilityDatasourceUid::Mimir => {
            crate::proto::ObservabilityDatasourceUid::Mimir.into()
        },
        database::types::observability::ObservabilityDatasourceUid::Loki => {
            crate::proto::ObservabilityDatasourceUid::Loki.into()
        },
        database::types::observability::ObservabilityDatasourceUid::Tempo => {
            crate::proto::ObservabilityDatasourceUid::Tempo.into()
        },
    }
}

fn proto_comparator(comparator: database::types::observability::ProbeThresholdComparator) -> i32 {
    match comparator {
        database::types::observability::ProbeThresholdComparator::Gt => {
            crate::proto::ProbeThresholdComparator::Gt.into()
        },
        database::types::observability::ProbeThresholdComparator::Gte => {
            crate::proto::ProbeThresholdComparator::Gte.into()
        },
        database::types::observability::ProbeThresholdComparator::Lt => {
            crate::proto::ProbeThresholdComparator::Lt.into()
        },
        database::types::observability::ProbeThresholdComparator::Lte => {
            crate::proto::ProbeThresholdComparator::Lte.into()
        },
    }
}

fn proto_severity(severity: database::types::observability::ProjectProbeSeverity) -> i32 {
    match severity {
        database::types::observability::ProjectProbeSeverity::Info => {
            crate::proto::ProjectProbeSeverity::Info.into()
        },
        database::types::observability::ProjectProbeSeverity::Warning => {
            crate::proto::ProjectProbeSeverity::Warning.into()
        },
        database::types::observability::ProjectProbeSeverity::High => {
            crate::proto::ProjectProbeSeverity::High.into()
        },
        database::types::observability::ProjectProbeSeverity::Critical => {
            crate::proto::ProjectProbeSeverity::Critical.into()
        },
    }
}

fn proto_observability(
    project_public_id: database::types::Uuidv7,
    project_slug: &database::types::ProjectSlug,
    row: &database::queries::observability::ProjectObservabilityRow,
    effective_loki_selector: String,
) -> crate::proto::ProjectObservability {
    crate::proto::ProjectObservability {
        project_public_id: project_public_id.to_string(),
        project_slug: project_slug.as_str().to_owned(),
        namespace: row.namespace.as_str().to_owned(),
        service_names: row
            .service_names_list()
            .into_iter()
            .map(database::types::observability::ObservabilityServiceName::into_string)
            .collect(),
        loki_selector: row.loki_selector.as_ref().map(|selector| selector.as_str().to_owned()),
        effective_loki_selector,
        tempo_service: row.tempo_service.as_ref().map(|service| service.as_str().to_owned()),
        enabled: row.enabled,
        created_at: Some(crate::grpc::timestamp(row.created_at)),
        updated_at: Some(crate::grpc::timestamp(row.updated_at)),
    }
}

fn proto_probe(
    project_public_id: database::types::Uuidv7,
    row: &database::queries::observability::ProjectProbeRow,
) -> crate::proto::ProjectProbe {
    let threshold = row.threshold().map(|t| crate::proto::ProbeThreshold {
        comparator: proto_comparator(t.comparator()),
        value: t.value(),
    });
    let window_seconds = u32::try_from(row.window_seconds.get())
        .unwrap_or_else(|_| unreachable!("ObservabilityWindowSeconds is positive"));
    crate::proto::ProjectProbe {
        public_id: row.public_id.to_string(),
        project_public_id: project_public_id.to_string(),
        name: row.name.as_str().to_owned(),
        kind: proto_probe_kind(row.kind),
        datasource_uid: proto_datasource_uid(row.datasource_uid),
        query: row.query.as_str().to_owned(),
        threshold,
        window_seconds,
        severity: proto_severity(row.severity),
        enabled: row.enabled,
        created_at: Some(crate::grpc::timestamp(row.created_at)),
        updated_at: Some(crate::grpc::timestamp(row.updated_at)),
    }
}

fn parse_probe_kind(
    raw: crate::proto::ProjectProbeKind,
) -> Result<database::types::observability::ProjectProbeKind, tonic::Status> {
    match raw {
        crate::proto::ProjectProbeKind::Metrics => {
            Ok(database::types::observability::ProjectProbeKind::Metrics)
        },
        crate::proto::ProjectProbeKind::Logs => {
            Ok(database::types::observability::ProjectProbeKind::Logs)
        },
        crate::proto::ProjectProbeKind::Traces => {
            Ok(database::types::observability::ProjectProbeKind::Traces)
        },
        crate::proto::ProjectProbeKind::Unspecified => {
            Err(tonic::Status::invalid_argument("kind: must be metrics, logs, or traces"))
        },
    }
}

fn parse_datasource_uid(
    raw: crate::proto::ObservabilityDatasourceUid,
) -> Result<database::types::observability::ObservabilityDatasourceUid, tonic::Status> {
    match raw {
        crate::proto::ObservabilityDatasourceUid::Mimir => {
            Ok(database::types::observability::ObservabilityDatasourceUid::Mimir)
        },
        crate::proto::ObservabilityDatasourceUid::Loki => {
            Ok(database::types::observability::ObservabilityDatasourceUid::Loki)
        },
        crate::proto::ObservabilityDatasourceUid::Tempo => {
            Ok(database::types::observability::ObservabilityDatasourceUid::Tempo)
        },
        crate::proto::ObservabilityDatasourceUid::Unspecified => {
            Err(tonic::Status::invalid_argument("datasource_uid: must be mimir, loki, or tempo"))
        },
    }
}

fn parse_comparator(
    raw: crate::proto::ProbeThresholdComparator,
) -> Result<database::types::observability::ProbeThresholdComparator, tonic::Status> {
    match raw {
        crate::proto::ProbeThresholdComparator::Gt => {
            Ok(database::types::observability::ProbeThresholdComparator::Gt)
        },
        crate::proto::ProbeThresholdComparator::Gte => {
            Ok(database::types::observability::ProbeThresholdComparator::Gte)
        },
        crate::proto::ProbeThresholdComparator::Lt => {
            Ok(database::types::observability::ProbeThresholdComparator::Lt)
        },
        crate::proto::ProbeThresholdComparator::Lte => {
            Ok(database::types::observability::ProbeThresholdComparator::Lte)
        },
        crate::proto::ProbeThresholdComparator::Unspecified => Err(
            tonic::Status::invalid_argument("threshold.comparator: must be gt, gte, lt, or lte"),
        ),
    }
}

fn parse_severity(
    raw: crate::proto::ProjectProbeSeverity,
) -> Result<database::types::observability::ProjectProbeSeverity, tonic::Status> {
    match raw {
        crate::proto::ProjectProbeSeverity::Info => {
            Ok(database::types::observability::ProjectProbeSeverity::Info)
        },
        crate::proto::ProjectProbeSeverity::Warning => {
            Ok(database::types::observability::ProjectProbeSeverity::Warning)
        },
        crate::proto::ProjectProbeSeverity::High => {
            Ok(database::types::observability::ProjectProbeSeverity::High)
        },
        crate::proto::ProjectProbeSeverity::Critical => {
            Ok(database::types::observability::ProjectProbeSeverity::Critical)
        },
        crate::proto::ProjectProbeSeverity::Unspecified => Err(tonic::Status::invalid_argument(
            "severity: must be info, warning, high, or critical",
        )),
    }
}

fn parse_window_seconds(
    raw: u32,
) -> Result<database::types::observability::ObservabilityWindowSeconds, tonic::Status> {
    let narrow = i32::try_from(raw).map_err(|_| {
        tonic::Status::invalid_argument("window_seconds: must be within 60..=86400")
    })?;
    database::types::observability::ObservabilityWindowSeconds::new(narrow)
        .map_err(|error| tonic::Status::invalid_argument(format!("window_seconds: {error}")))
}

fn extract_bearer_token(
    metadata: &tonic::metadata::MetadataMap,
) -> Option<features::admin_sessions::Token> {
    metadata
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.strip_prefix(crate::grpc::admin::BEARER))
        .and_then(|token| features::admin_sessions::Token::from_text(token).ok())
}

fn observability_method(rpc_name: &'static str) -> database::queries::admin_logs::Method {
    database::queries::admin_logs::Method::new(
        database::queries::admin_logs::OBSERVABILITY_SERVICE,
        rpc_name,
    )
    .unwrap_or_else(|error| unreachable!("static ObservabilityService method is valid: {error}"))
}

fn serialize_audit_body(value: &serde_json::Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(value)
        .unwrap_or_else(|error| unreachable!("serde_json::Value serialization failed: {error}"));
    if bytes.len() <= features::admin_logs::BODY_BYTES_MAX {
        return bytes;
    }
    let summary = serde_json::json!({
        "truncated": true,
        "original_bytes": bytes.len(),
    });
    let summary_bytes = serde_json::to_vec(&summary)
        .unwrap_or_else(|error| unreachable!("truncated summary JSON failed: {error}"));
    assert!(summary_bytes.len() <= features::admin_logs::BODY_BYTES_MAX);
    summary_bytes
}

impl Observability {
    async fn run_admin_write<R, F, Fut>(
        &self,
        metadata: &tonic::metadata::MetadataMap,
        rpc_name: &'static str,
        audit_body: &serde_json::Value,
        action: F,
    ) -> Result<tonic::Response<R>, tonic::Status>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<R, tonic::Status>>,
    {
        let token = extract_bearer_token(metadata);
        let body = serialize_audit_body(audit_body);
        let trace_id = telemetry::trace_id().and_then(database::queries::admin_logs::TraceId::new);
        let call = features::admin_logs::Call {
            token: token.as_ref(),
            method: observability_method(rpc_name),
            body: &body,
            trace_id,
        };
        let (opened, auth) = features::admin_logs::open_authenticated(
            &self.state.database,
            &*self.state.cipher,
            call,
        )
        .await
        .map_err(crate::grpc::admin::log_error)?;

        let result = match auth {
            features::admin_sessions::AuthenticateOutcome::NoSession => {
                Err(tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))
            },
            features::admin_sessions::AuthenticateOutcome::MustChangePassword => {
                Err(tonic::Status::permission_denied(crate::grpc::admin::MUST_CHANGE))
            },
            features::admin_sessions::AuthenticateOutcome::Full(_) => {
                action().await.map(tonic::Response::new)
            },
        };

        let code = crate::grpc::admin::logged_code(
            result.as_ref().map_or_else(tonic::Status::code, |_| tonic::Code::Ok),
        );
        if let Err(error) = features::admin_logs::answer(&self.state.database, opened, code).await {
            tracing::error!(
                %error,
                rpc = rpc_name,
                "observability write ran and its audit log has no code"
            );
        }
        result
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::ObservabilityService for Observability {
    const GET_OBSERVABILITY_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SET_OBSERVABILITY_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UPSERT_PROBE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SET_PROBE_ENABLED_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const DELETE_PROBE_TRANSACTIONS: database::Budget = database::Budget::of(3);

    async fn get_observability(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetObservabilityRequest>,
    ) -> Result<tonic::Response<crate::proto::GetObservabilityResponse>, tonic::Status> {
        let req = request.into_inner();
        let lookup = match req.lookup {
            crate::grpc::whole::public::get_observability_request::Lookup::ProjectPublicId(raw) => {
                features::observability::ProjectLookup::PublicId(crate::grpc::domain::parse_uuid(
                    "project_public_id",
                    &raw,
                )?)
            },
            crate::grpc::whole::public::get_observability_request::Lookup::ProjectSlug(raw) => {
                features::observability::ProjectLookup::Slug(
                    raw.parse::<database::types::ProjectSlug>().map_err(|error| {
                        tonic::Status::invalid_argument(format!("project_slug: {error}"))
                    })?,
                )
            },
        };
        let outcome =
            features::observability::get_project_observability(&self.state.database, lookup)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::observability::GetProjectObservabilityOutcome::Found(view) => {
                let observability = view.observability.as_ref().map(|configured| {
                    proto_observability(
                        view.project_public_id,
                        &view.project_slug,
                        &configured.row,
                        configured.effective_loki_selector.clone(),
                    )
                });
                let probes = view
                    .probes
                    .iter()
                    .map(|probe| proto_probe(view.project_public_id, probe))
                    .collect();
                Ok(tonic::Response::new(crate::proto::GetObservabilityResponse {
                    project_public_id: view.project_public_id.to_string(),
                    project_slug: view.project_slug.into_string(),
                    observability,
                    probes,
                }))
            },
            features::observability::GetProjectObservabilityOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn set_observability(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetObservabilityRequest>,
    ) -> Result<tonic::Response<crate::proto::SetObservabilityResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let lookup_label = match &req.lookup {
            crate::grpc::whole::public::set_observability_request::Lookup::ProjectPublicId(id) => {
                serde_json::json!({ "project_public_id": id })
            },
            crate::grpc::whole::public::set_observability_request::Lookup::ProjectSlug(slug) => {
                serde_json::json!({ "project_slug": slug })
            },
        };
        let audit_body = serde_json::json!({
            "lookup": lookup_label,
            "namespace": req.namespace,
            "service_names": req.service_names,
            "loki_selector": req.loki_selector,
            "tempo_service": req.tempo_service,
            "enabled": req.enabled,
        });
        self.run_admin_write(&metadata, "SetObservability", &audit_body, || async {
            let lookup = match req.lookup {
                crate::grpc::whole::public::set_observability_request::Lookup::ProjectPublicId(
                    raw,
                ) => features::observability::ProjectLookup::PublicId(
                    crate::grpc::domain::parse_uuid("project_public_id", &raw)?,
                ),
                crate::grpc::whole::public::set_observability_request::Lookup::ProjectSlug(raw) => {
                    features::observability::ProjectLookup::Slug(
                        raw.parse::<database::types::ProjectSlug>().map_err(|error| {
                            tonic::Status::invalid_argument(format!("project_slug: {error}"))
                        })?,
                    )
                },
            };
            let namespace = req
                .namespace
                .trim()
                .parse::<database::types::observability::KubernetesNamespace>()
                .map_err(|error| tonic::Status::invalid_argument(format!("namespace: {error}")))?;
            let service_names =
                database::types::observability::ObservabilityServiceNames::parse_list(
                    &req.service_names,
                )
                .map_err(|error| {
                    tonic::Status::invalid_argument(format!("service_names: {error}"))
                })?;
            let loki_selector = req
                .loki_selector
                .as_deref()
                .map(database::types::observability::ObservabilityLokiSelector::parse_trimmed)
                .transpose()
                .map_err(|error| {
                    tonic::Status::invalid_argument(format!("loki_selector: {error}"))
                })?;
            let tempo_service = req
                .tempo_service
                .as_deref()
                .map(|raw| {
                    raw.trim().parse::<database::types::observability::ObservabilityServiceName>()
                })
                .transpose()
                .map_err(|error| {
                    tonic::Status::invalid_argument(format!("tempo_service: {error}"))
                })?;

            let outcome = features::observability::set_project_observability(
                &self.state.database,
                lookup,
                features::observability::SetProjectObservabilityRequest {
                    namespace,
                    service_names,
                    loki_selector,
                    tempo_service,
                    enabled: req.enabled,
                },
            )
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;

            match outcome {
                features::observability::SetProjectObservabilityOutcome::Saved {
                    project_public_id,
                    project_slug,
                    observability,
                    effective_loki_selector,
                } => Ok(crate::proto::SetObservabilityResponse {
                    observability: Some(proto_observability(
                        project_public_id,
                        &project_slug,
                        &observability,
                        effective_loki_selector,
                    )),
                }),
                features::observability::SetProjectObservabilityOutcome::ProjectNotFound => {
                    Err(tonic::Status::not_found("project not found"))
                },
            }
        })
        .await
    }

    async fn upsert_probe(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpsertProbeRequest>,
    ) -> Result<tonic::Response<crate::proto::UpsertProbeResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let lookup_label = match &req.lookup {
            crate::grpc::whole::public::upsert_probe_request::Lookup::ProjectPublicId(id) => {
                serde_json::json!({ "project_public_id": id })
            },
            crate::grpc::whole::public::upsert_probe_request::Lookup::ProjectSlug(slug) => {
                serde_json::json!({ "project_slug": slug })
            },
        };
        let audit_body = serde_json::json!({
            "lookup": lookup_label,
            "probe_public_id": req.probe_public_id,
            "name": req.name,
            "kind": req.kind.as_str_name(),
            "datasource_uid": req.datasource_uid.as_str_name(),
            "query": req.query,
            "threshold": req.threshold.as_ref().map(|t| serde_json::json!({
                "comparator": t.comparator.as_str_name(),
                "value": t.value,
            })),
            "window_seconds": req.window_seconds,
            "severity": req.severity.as_str_name(),
            "enabled": req.enabled,
        });
        self.run_admin_write(&metadata, "UpsertProbe", &audit_body, || async {
            let lookup = match req.lookup {
                crate::grpc::whole::public::upsert_probe_request::Lookup::ProjectPublicId(raw) => {
                    features::observability::ProjectLookup::PublicId(
                        crate::grpc::domain::parse_uuid("project_public_id", &raw)?,
                    )
                },
                crate::grpc::whole::public::upsert_probe_request::Lookup::ProjectSlug(raw) => {
                    features::observability::ProjectLookup::Slug(
                        raw.parse::<database::types::ProjectSlug>().map_err(|error| {
                            tonic::Status::invalid_argument(format!("project_slug: {error}"))
                        })?,
                    )
                },
            };
            let probe_public_id = req
                .probe_public_id
                .as_deref()
                .map(|raw| crate::grpc::domain::parse_uuid("probe_public_id", raw.trim()))
                .transpose()?;
            let name = req
                .name
                .trim()
                .parse::<database::types::sentinel::SentinelProbeName>()
                .map_err(|error| tonic::Status::invalid_argument(format!("name: {error}")))?;
            let kind = parse_probe_kind(req.kind)?;
            let datasource_uid = parse_datasource_uid(req.datasource_uid)?;
            let query =
                database::types::observability::ObservabilityProbeQuery::parse_trimmed(&req.query)
                    .map_err(|error| tonic::Status::invalid_argument(format!("query: {error}")))?;
            let threshold = req
                .threshold
                .map(|raw| {
                    let comparator = parse_comparator(raw.comparator)?;
                    database::types::observability::ProbeThreshold::try_new(comparator, raw.value)
                        .map_err(|error| {
                            tonic::Status::invalid_argument(format!("threshold: {error}"))
                        })
                })
                .transpose()?;
            let window_seconds = parse_window_seconds(req.window_seconds)?;
            let severity = parse_severity(req.severity)?;
            let spec = database::types::observability::ValidatedProbeSpec::try_new(
                kind,
                datasource_uid,
                query,
                threshold,
                window_seconds,
                severity,
            )
            .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?;

            let outcome = features::observability::upsert_project_probe(
                &self.state.database,
                lookup,
                features::observability::UpsertProjectProbeRequest {
                    probe_public_id,
                    name,
                    spec,
                    enabled: req.enabled,
                },
            )
            .await
            .map_err(|error| {
                if database::queries::observability::is_probe_name_conflict(&error) {
                    tonic::Status::already_exists("a probe with that name already exists")
                } else if database::queries::observability::is_probe_limit_exceeded(&error) {
                    tonic::Status::resource_exhausted(format!(
                        "project reached maximum of {} observability probes",
                        database::types::observability::PROJECT_PROBES_MAX
                    ))
                } else {
                    crate::grpc::database_status(&error)
                }
            })?;

            match outcome {
                features::observability::UpsertProjectProbeOutcome::Saved {
                    project_public_id,
                    probe,
                    created,
                    ..
                } => Ok(crate::proto::UpsertProbeResponse {
                    probe: Some(proto_probe(project_public_id, &probe)),
                    created,
                }),
                features::observability::UpsertProjectProbeOutcome::ProjectNotFound => {
                    Err(tonic::Status::not_found("project not found"))
                },
                features::observability::UpsertProjectProbeOutcome::ProbeNotFound => {
                    Err(tonic::Status::not_found("probe not found"))
                },
                features::observability::UpsertProjectProbeOutcome::NameConflict => {
                    Err(tonic::Status::already_exists("a probe with that name already exists"))
                },
                features::observability::UpsertProjectProbeOutcome::TooManyProbes => {
                    Err(tonic::Status::resource_exhausted(format!(
                        "project reached maximum of {} observability probes",
                        database::types::observability::PROJECT_PROBES_MAX
                    )))
                },
            }
        })
        .await
    }

    async fn set_probe_enabled(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetProbeEnabledRequest>,
    ) -> Result<tonic::Response<crate::proto::SetProbeEnabledResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let enabled = match req.switch {
            crate::grpc::whole::public::set_probe_enabled_request::Switch::On(()) => true,
            crate::grpc::whole::public::set_probe_enabled_request::Switch::Off(()) => false,
        };
        let audit_body = serde_json::json!({
            "probe_public_id": req.probe_public_id,
            "enabled": enabled,
        });
        self.run_admin_write(&metadata, "SetProbeEnabled", &audit_body, || async {
            let public_id =
                crate::grpc::domain::parse_uuid("probe_public_id", &req.probe_public_id)?;
            let outcome = features::observability::set_project_probe_enabled(
                &self.state.database,
                public_id,
                enabled,
            )
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::observability::SetProjectProbeEnabledOutcome::Updated {
                    project_public_id,
                    probe,
                } => Ok(crate::proto::SetProbeEnabledResponse {
                    probe: Some(proto_probe(project_public_id, &probe)),
                }),
                features::observability::SetProjectProbeEnabledOutcome::NotFound => {
                    Err(tonic::Status::not_found("probe not found"))
                },
            }
        })
        .await
    }

    async fn delete_probe(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DeleteProbeRequest>,
    ) -> Result<tonic::Response<crate::proto::DeleteProbeResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "probe_public_id": req.probe_public_id,
        });
        self.run_admin_write(&metadata, "DeleteProbe", &audit_body, || async {
            let public_id =
                crate::grpc::domain::parse_uuid("probe_public_id", &req.probe_public_id)?;
            let outcome = features::observability::delete_project_probe_by_public_id(
                &self.state.database,
                public_id,
            )
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::observability::DeleteProbeByIdOutcome::Deleted {
                    project_public_id,
                    probe,
                } => Ok(crate::proto::DeleteProbeResponse {
                    probe: Some(proto_probe(project_public_id, &probe)),
                }),
                features::observability::DeleteProbeByIdOutcome::NotFound => {
                    Err(tonic::Status::not_found("probe not found"))
                },
            }
        })
        .await
    }
}
