pub(crate) struct Observability {
    pub(crate) state: crate::state::AppState,
}

pub(super) fn proto_probe_kind(kind: database::types::observability::ProjectProbeKind) -> i32 {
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

pub(super) fn proto_comparator(
    comparator: database::types::observability::ProbeThresholdComparator,
) -> i32 {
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

pub(super) fn proto_severity(
    severity: database::types::observability::ProjectProbeSeverity,
) -> i32 {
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
    saved: &database::queries::observability::ProjectProbeWithFeed,
) -> crate::proto::ProjectProbe {
    let row = &saved.probe;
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
        query: row.query.as_str().to_owned(),
        threshold,
        window_seconds,
        severity: proto_severity(row.severity),
        enabled: row.enabled,
        created_at: Some(crate::grpc::timestamp(row.created_at)),
        updated_at: Some(crate::grpc::timestamp(row.updated_at)),
        feed: Some(proto_probe_feed(&saved.feed)),
    }
}

fn proto_probe_feed(found: &database::queries::data_sources::FeedRef) -> crate::proto::ProbeFeed {
    crate::proto::ProbeFeed {
        public_id: found.feed.public_id.to_string(),
        uid: found.feed.uid.as_str().to_owned(),
        name: found.feed.name.as_str().to_owned(),
        r#type: crate::grpc::data_sources::proto_feed_type(found.feed.feed_type).into(),
        data_source_name: found.source.name.as_str().to_owned(),
        data_source_enabled: found.source.enabled,
        missing_since: found.feed.missing_since.map(crate::grpc::timestamp),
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

pub(super) fn parse_severity(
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

pub(super) fn threshold_audit(
    raw: Option<&crate::grpc::whole::public::ProbeThreshold>,
) -> Option<serde_json::Value> {
    raw.map(
        |raw| serde_json::json!({ "comparator": raw.comparator.as_str_name(), "value": raw.value }),
    )
}

pub(super) fn parse_threshold(
    raw: Option<crate::grpc::whole::public::ProbeThreshold>,
) -> Result<Option<database::types::observability::ProbeThreshold>, tonic::Status> {
    raw.map(|raw| {
        let comparator = parse_comparator(raw.comparator)?;
        database::types::observability::ProbeThreshold::try_new(comparator, raw.value)
            .map_err(|error| tonic::Status::invalid_argument(format!("threshold: {error}")))
    })
    .transpose()
}

pub(super) fn parse_window_seconds(
    raw: u32,
) -> Result<database::types::observability::ObservabilityWindowSeconds, tonic::Status> {
    let narrow = i32::try_from(raw).map_err(|_| {
        tonic::Status::invalid_argument("window_seconds: must be within 60..=86400")
    })?;
    database::types::observability::ObservabilityWindowSeconds::new(narrow)
        .map_err(|error| tonic::Status::invalid_argument(format!("window_seconds: {error}")))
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
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::OBSERVABILITY_SERVICE,
            "SetObservability",
            &audit_body,
            || async {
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
                    .map_err(|error| {
                        tonic::Status::invalid_argument(format!("namespace: {error}"))
                    })?;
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
                        raw.trim()
                            .parse::<database::types::observability::ObservabilityServiceName>()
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
            },
        )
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
            "feed_public_id": req.feed_public_id,
            "query": req.query,
            "threshold": threshold_audit(req.threshold.as_ref()),
            "window_seconds": req.window_seconds,
            "severity": req.severity.as_str_name(),
            "enabled": req.enabled,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::OBSERVABILITY_SERVICE,
            "UpsertProbe",
            &audit_body,
            || async {
                let lookup = match req.lookup {
                    crate::grpc::whole::public::upsert_probe_request::Lookup::ProjectPublicId(
                        raw,
                    ) => features::observability::ProjectLookup::PublicId(
                        crate::grpc::domain::parse_uuid("project_public_id", &raw)?,
                    ),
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
                let feed = features::observability::FeedChoice::PublicId(
                    crate::grpc::domain::parse_uuid("feed_public_id", req.feed_public_id.trim())?,
                );
                let query = database::types::observability::ObservabilityProbeQuery::parse_trimmed(
                    &req.query,
                )
                .map_err(|error| tonic::Status::invalid_argument(format!("query: {error}")))?;
                let threshold = parse_threshold(req.threshold)?;
                let window_seconds = parse_window_seconds(req.window_seconds)?;
                let severity = parse_severity(req.severity)?;
                let outcome = features::observability::upsert_project_probe(
                    &self.state.database,
                    lookup,
                    features::observability::UpsertProjectProbeRequest {
                        probe_public_id,
                        name,
                        feed,
                        draft: features::observability::ProbeDraft {
                            kind,
                            query,
                            threshold,
                            window_seconds,
                            severity,
                        },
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
                    features::observability::UpsertProjectProbeOutcome::UnusableFeed(unusable) => {
                        Err(match unusable {
                            features::observability::UnusableFeed::NotFound => {
                                tonic::Status::not_found(unusable.to_string())
                            },
                            _ => tonic::Status::invalid_argument(unusable.to_string()),
                        })
                    },
                    features::observability::UpsertProjectProbeOutcome::TooManyProbes => {
                        Err(tonic::Status::resource_exhausted(format!(
                            "project reached maximum of {} observability probes",
                            database::types::observability::PROJECT_PROBES_MAX
                        )))
                    },
                }
            },
        )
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
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::OBSERVABILITY_SERVICE,
            "SetProbeEnabled",
            &audit_body,
            || async {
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
            },
        )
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
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::OBSERVABILITY_SERVICE,
            "DeleteProbe",
            &audit_body,
            || async {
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
            },
        )
        .await
    }
}
