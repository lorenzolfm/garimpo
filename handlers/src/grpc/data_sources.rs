pub(crate) struct DataSources {
    pub(crate) state: crate::state::AppState,
}

pub(super) const fn proto_feed_type(
    feed_type: database::types::data_sources::DataSourceFeedType,
) -> crate::proto::DataSourceFeedType {
    match feed_type {
        database::types::data_sources::DataSourceFeedType::Prometheus => {
            crate::proto::DataSourceFeedType::Prometheus
        },
        database::types::data_sources::DataSourceFeedType::Loki => {
            crate::proto::DataSourceFeedType::Loki
        },
        database::types::data_sources::DataSourceFeedType::Tempo => {
            crate::proto::DataSourceFeedType::Tempo
        },
    }
}

const fn proto_outcome(
    outcome: database::types::data_sources::DataSourceCheckOutcome,
) -> crate::proto::DataSourceCheckOutcome {
    match outcome {
        database::types::data_sources::DataSourceCheckOutcome::Healthy => {
            crate::proto::DataSourceCheckOutcome::Healthy
        },
        database::types::data_sources::DataSourceCheckOutcome::Unreachable => {
            crate::proto::DataSourceCheckOutcome::Unreachable
        },
        database::types::data_sources::DataSourceCheckOutcome::Redirected => {
            crate::proto::DataSourceCheckOutcome::Redirected
        },
        database::types::data_sources::DataSourceCheckOutcome::NotGrafana => {
            crate::proto::DataSourceCheckOutcome::NotGrafana
        },
        database::types::data_sources::DataSourceCheckOutcome::TokenRefused => {
            crate::proto::DataSourceCheckOutcome::TokenRefused
        },
        database::types::data_sources::DataSourceCheckOutcome::NoUsableFeed => {
            crate::proto::DataSourceCheckOutcome::NoUsableFeed
        },
    }
}

const fn proto_access(
    access: database::types::data_sources::DataSourceTokenAccess,
) -> crate::proto::DataSourceTokenAccess {
    match access {
        database::types::data_sources::DataSourceTokenAccess::Viewer => {
            crate::proto::DataSourceTokenAccess::Viewer
        },
        database::types::data_sources::DataSourceTokenAccess::Elevated => {
            crate::proto::DataSourceTokenAccess::Elevated
        },
        database::types::data_sources::DataSourceTokenAccess::Unknown => {
            crate::proto::DataSourceTokenAccess::Unknown
        },
    }
}

const fn proto_kind(
    kind: database::types::data_sources::DataSourceKind,
) -> crate::proto::DataSourceKind {
    match kind {
        database::types::data_sources::DataSourceKind::Grafana => {
            crate::proto::DataSourceKind::Grafana
        },
    }
}

fn proto_data_source(view: features::data_sources::DataSourceView) -> crate::proto::DataSource {
    let features::data_sources::DataSourceView { source, feeds } = view;
    crate::proto::DataSource {
        public_id: source.public_id.to_string(),
        name: source.name.into_string(),
        kind: proto_kind(source.kind).into(),
        base_url: source.base_url.into_string(),
        enabled: source.enabled,
        token_access: proto_access(source.token_access).into(),
        last_checked_at: Some(crate::grpc::timestamp(source.last_checked_at)),
        last_check_outcome: proto_outcome(source.last_check_outcome).into(),
        feeds: feeds
            .into_iter()
            .map(|feed| crate::proto::DataSourceFeed {
                public_id: feed.public_id.to_string(),
                uid: feed.uid.into_string(),
                name: feed.name.into_string(),
                r#type: proto_feed_type(feed.feed_type).into(),
                missing_since: feed.missing_since.map(crate::grpc::timestamp),
            })
            .collect(),
        created_at: Some(crate::grpc::timestamp(source.created_at)),
        updated_at: Some(crate::grpc::timestamp(source.updated_at)),
    }
}

fn error_status(error: &features::data_sources::Error) -> tonic::Status {
    match error {
        features::data_sources::Error::Database(error) => crate::grpc::database_status(error),
        features::data_sources::Error::Seal(_) => {
            tracing::error!(%error, "a data source request failed");
            tonic::Status::internal("the request failed")
        },
        features::data_sources::Error::Open(_) => {
            tracing::error!(%error, "a data source's token is unreadable");
            tonic::Status::failed_precondition(
                "garimpo can't open the saved token with its current key: replace the token",
            )
        },
    }
}

fn failure_status(failure: &features::data_sources::Failure) -> tonic::Status {
    tonic::Status::failed_precondition(failure.to_string())
}

fn name_taken() -> tonic::Status {
    tonic::Status::already_exists("a data source with that name already exists")
}

fn not_found() -> tonic::Status {
    tonic::Status::not_found("data source not found")
}

fn parse_name(raw: &str) -> Result<database::types::data_sources::DataSourceName, tonic::Status> {
    raw.trim().parse().map_err(|error| tonic::Status::invalid_argument(format!("name: {error}")))
}

fn parse_token(raw: &str) -> Result<features::data_sources::Token, tonic::Status> {
    features::data_sources::Token::parse(raw)
        .map_err(|error| tonic::Status::invalid_argument(format!("token: {error}")))
}

fn used_by(users: &[database::queries::data_sources::FeedUser]) -> tonic::Status {
    let listed: Vec<String> = users
        .iter()
        .map(|user| format!("{}/{}", user.project_slug.as_str(), user.probe_name.as_str()))
        .collect();
    let max = usize::from(database::queries::data_sources::FEED_USERS_LISTED_MAX);
    let more = if listed.len() == max { ", and maybe more" } else { "" };
    tonic::Status::failed_precondition(format!(
        "probes use this data source: {}{more}. Delete them or move them to another feed first",
        listed.join(", ")
    ))
}

impl DataSources {
    async fn write<R, F, Fut>(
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
        let method = crate::grpc::audited::method(
            database::queries::admin_logs::DATA_SOURCES_SERVICE,
            rpc_name,
        );
        crate::grpc::audited::write(&self.state, metadata, method, audit_body, action).await
    }

    async fn require_admin(
        &self,
        metadata: &tonic::metadata::MetadataMap,
    ) -> Result<(), tonic::Status> {
        let token = crate::grpc::audited::bearer_token(metadata)
            .ok_or_else(|| tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))?;
        crate::grpc::admin::full_session(&self.state.database, &token).await?;
        Ok(())
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::DataSourcesService for DataSources {
    const CONNECT_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const LIST_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const CHECK_TRANSACTIONS: database::Budget = database::Budget::of(4);
    const UPDATE_TRANSACTIONS: database::Budget = database::Budget::of(4);
    const DISCONNECT_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SUGGEST_MAPPING_TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn connect(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ConnectRequest>,
    ) -> Result<tonic::Response<crate::proto::ConnectResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "name": req.name,
            "base_url": req.base_url,
            "allow_plain_http": req.allow_plain_http,
        });
        self.write(&metadata, "Connect", &audit_body, || async {
            let token = zeroize::Zeroizing::new(req.token);
            let base_url = features::data_sources::parse_base_url(&req.base_url)
                .map_err(|error| tonic::Status::invalid_argument(format!("base_url: {error}")))?;
            let outcome = features::data_sources::connect(
                &self.state.database,
                &self.state.cipher,
                &*self.state.data_source_connector,
                features::data_sources::ConnectRequest {
                    name: parse_name(&req.name)?,
                    base_url,
                    token: parse_token(&token)?,
                    allow_plain_http: req.allow_plain_http,
                },
            )
            .await
            .map_err(|error| error_status(&error))?;
            match outcome {
                features::data_sources::ConnectOutcome::Connected(view) => {
                    Ok(crate::proto::ConnectResponse {
                        data_source: Some(proto_data_source(*view)),
                    })
                },
                features::data_sources::ConnectOutcome::Failed(failure) => {
                    Err(failure_status(&failure))
                },
                features::data_sources::ConnectOutcome::PlainHttpNotAllowed => {
                    Err(tonic::Status::invalid_argument(
                        "base_url: use https, or allow plain http for a private or in-cluster host",
                    ))
                },
                features::data_sources::ConnectOutcome::NameTaken => Err(name_taken()),
                features::data_sources::ConnectOutcome::TooManyDataSources => {
                    Err(tonic::Status::resource_exhausted(format!(
                        "reached the maximum of {} data sources",
                        database::queries::data_sources::DATA_SOURCES_MAX
                    )))
                },
            }
        })
        .await
    }

    async fn list(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DataSourcesServiceListRequest>,
    ) -> Result<tonic::Response<crate::proto::DataSourcesServiceListResponse>, tonic::Status> {
        self.require_admin(request.metadata()).await?;
        let listed = features::data_sources::list(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::DataSourcesServiceListResponse {
            data_sources: listed.into_iter().map(proto_data_source).collect(),
        }))
    }

    async fn check(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DataSourcesServiceCheckRequest>,
    ) -> Result<tonic::Response<crate::proto::DataSourcesServiceCheckResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "public_id": req.public_id });
        self.write(&metadata, "Check", &audit_body, || async {
            let outcome = features::data_sources::check(
                &self.state.database,
                &self.state.cipher,
                &*self.state.data_source_connector,
                crate::grpc::domain::parse_uuid("public_id", &req.public_id)?,
            )
            .await
            .map_err(|error| error_status(&error))?;
            match outcome {
                features::data_sources::CheckOutcome::Checked { view, failure } => {
                    Ok(crate::proto::DataSourcesServiceCheckResponse {
                        data_source: Some(proto_data_source(*view)),
                        failure: failure.map(|failure| failure.to_string()),
                    })
                },
                features::data_sources::CheckOutcome::NotFound => Err(not_found()),
            }
        })
        .await
    }

    async fn update(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DataSourcesServiceUpdateRequest>,
    ) -> Result<tonic::Response<crate::proto::DataSourcesServiceUpdateResponse>, tonic::Status>
    {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "public_id": req.public_id,
            "name": req.name,
            "enabled": req.enabled,
            "replaces_token": req.token.is_some(),
        });
        self.write(&metadata, "Update", &audit_body, || async {
            let token = req.token.map(zeroize::Zeroizing::new);
            let outcome = features::data_sources::update(
                &self.state.database,
                &self.state.cipher,
                &*self.state.data_source_connector,
                features::data_sources::UpdateRequest {
                    public_id: crate::grpc::domain::parse_uuid("public_id", &req.public_id)?,
                    name: parse_name(&req.name)?,
                    enabled: req.enabled,
                    token: token.as_deref().map(|raw| parse_token(raw)).transpose()?,
                },
            )
            .await
            .map_err(|error| error_status(&error))?;
            match outcome {
                features::data_sources::UpdateOutcome::Updated(view) => {
                    Ok(crate::proto::DataSourcesServiceUpdateResponse {
                        data_source: Some(proto_data_source(*view)),
                    })
                },
                features::data_sources::UpdateOutcome::Failed(failure) => {
                    Err(failure_status(&failure))
                },
                features::data_sources::UpdateOutcome::NameTaken => Err(name_taken()),
                features::data_sources::UpdateOutcome::NotFound => Err(not_found()),
            }
        })
        .await
    }

    async fn disconnect(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DisconnectRequest>,
    ) -> Result<tonic::Response<crate::proto::DisconnectResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "public_id": req.public_id });
        self.write(&metadata, "Disconnect", &audit_body, || async {
            let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
            let outcome = features::data_sources::disconnect(&self.state.database, public_id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::data_sources::DisconnectOutcome::Disconnected => {
                    Ok(crate::proto::DisconnectResponse {})
                },
                features::data_sources::DisconnectOutcome::UsedByProbes(users) => {
                    Err(used_by(&users))
                },
                features::data_sources::DisconnectOutcome::NotFound => Err(not_found()),
            }
        })
        .await
    }

    async fn suggest_mapping(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SuggestMappingRequest>,
    ) -> Result<tonic::Response<crate::proto::SuggestMappingResponse>, tonic::Status> {
        self.require_admin(request.metadata()).await?;
        let req = request.into_inner();
        let max = features::data_sources::SUGGESTION_FEEDS_MAX;
        if req.feed_public_ids.is_empty() || req.feed_public_ids.len() > max {
            return Err(tonic::Status::invalid_argument(format!(
                "feed_public_ids: choose 1..={max} feeds"
            )));
        }
        let project = features::observability::ProjectLookup::PublicId(
            crate::grpc::domain::parse_uuid("project_public_id", &req.project_public_id)?,
        );
        let feeds = req
            .feed_public_ids
            .iter()
            .map(|raw| crate::grpc::domain::parse_uuid("feed_public_ids", raw))
            .collect::<Result<Vec<_>, _>>()?;
        let outcome = features::data_sources::suggest_mapping(
            &self.state.database,
            &self.state.cipher,
            &*self.state.data_source_connector,
            &project,
            &feeds,
        )
        .await
        .map_err(|error| error_status(&error))?;
        match outcome {
            features::data_sources::SuggestOutcome::Suggested(suggested) => {
                Ok(tonic::Response::new(crate::proto::SuggestMappingResponse {
                    service_names: suggested
                        .service_names
                        .into_iter()
                        .map(database::types::observability::ObservabilityServiceName::into_string)
                        .collect(),
                    namespaces: suggested
                        .namespaces
                        .into_iter()
                        .map(database::types::observability::KubernetesNamespace::into_string)
                        .collect(),
                    tempo_services: suggested
                        .tempo_services
                        .into_iter()
                        .map(database::types::observability::ObservabilityServiceName::into_string)
                        .collect(),
                }))
            },
            features::data_sources::SuggestOutcome::Failed { data_source, feed, failure } => Err(
                tonic::Status::failed_precondition(format!("{data_source} / {feed}: {failure}")),
            ),
            features::data_sources::SuggestOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
            features::data_sources::SuggestOutcome::FeedNotFound(_) => {
                Err(tonic::Status::not_found("feed not found"))
            },
        }
    }
}
