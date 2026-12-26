use tracing::Instrument as _;

#[derive(Clone)]
pub struct WebhookState {
    pub badges: database::Pool,
    pub database: database::Pool,
    pub secret: std::sync::Arc<features::github::WebhookSecret>,
    pub trusted_senders: std::sync::Arc<features::github::TrustedSenders>,
}

fn webhook_routes(badges: database::Pool) -> crate::rest::budgeted::BudgetedRouter<WebhookState> {
    crate::rest::budgeted::BudgetedRouter::new(
        database::Budget::of(1),
        axum::Router::new().route("/webhooks/github", axum::routing::post(handle_github_webhook)),
    )
    .merge(crate::rest::badges::public_routes(badges))
}

async fn reject_badge_body(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    use axum::body::HttpBody as _;
    if crate::rest::matched_route(request.extensions()) == Some(crate::rest::badges::ROUTE)
        && !request.body().is_end_stream()
    {
        return Err(crate::rest::Refusal::new(
            axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            "badges take no request body",
        ));
    }
    Ok(next.run(request).await)
}

pub fn router(state: WebhookState) -> axum::Router {
    let routes = crate::rest::with_fallbacks(webhook_routes(state.badges.clone()))
        .layer(axum::middleware::from_fn(crate::rest::read_body))
        .layer(axum::middleware::from_fn(reject_badge_body))
        .layer(axum::middleware::from_fn(crate::rest::badges::prevent_caching));
    crate::rest::outer_layers_with_limit(routes, features::github::WEBHOOK_PAYLOAD_BYTES_MAX)
        .with_state(state)
}

pub fn router_with<C: crate::rest::InService + Clone>(
    state: WebhookState,
) -> crate::rest::Served<C> {
    let mut served = crate::rest::served_with_limit::<_, C>(
        webhook_routes(state.badges.clone()),
        features::github::WEBHOOK_PAYLOAD_BYTES_MAX,
    )
    .with_state(state);
    served.router = served
        .router
        .layer(axum::middleware::from_fn(reject_badge_body))
        .layer(axum::middleware::from_fn(crate::rest::badges::prevent_caching));
    served
}

enum HeaderLookup<'a> {
    Missing,
    Present(&'a str),
    Duplicate,
    NotAscii,
}

fn single_header_str<'a>(headers: &'a axum::http::HeaderMap, name: &str) -> HeaderLookup<'a> {
    let mut values = headers.get_all(name).iter();
    let Some(first) = values.next() else {
        return HeaderLookup::Missing;
    };
    if values.next().is_some() {
        return HeaderLookup::Duplicate;
    }
    match first.to_str() {
        Ok(value) => HeaderLookup::Present(value),
        Err(_) => HeaderLookup::NotAscii,
    }
}

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum WebhookStatusBody {
    Duplicate { delivery_id: String },
    Deduplicated { delivery_id: String, run_id: i64 },
    Ignored { delivery_id: String, reason: String },
    Rejected { delivery_id: String, reason: String },
    Queued { delivery_id: String },
    Accepted { delivery_id: String, run_id: i64, job_id: i64 },
}

async fn refuse_webhook(
    database: &database::Pool,
    event_header: Option<String>,
    rejection: features::github::UnverifiedRejection,
    message: &'static str,
) -> crate::rest::Refusal {
    let (status, result) = match rejection {
        features::github::UnverifiedRejection::InvalidSignature => (
            axum::http::StatusCode::UNAUTHORIZED,
            features::metrics::WebhookResult::InvalidSignature,
        ),
        features::github::UnverifiedRejection::BadRequest => {
            (axum::http::StatusCode::BAD_REQUEST, features::metrics::WebhookResult::BadRequest)
        },
    };
    features::github::record_unverified_webhook_rejection(
        database,
        event_header.as_deref(),
        rejection,
        message,
    )
    .await;
    features::metrics::record_webhook_delivery(result, None);
    crate::rest::Refusal::new(status, message)
}

async fn handle_github_webhook(
    axum::extract::State(state): axum::extract::State<WebhookState>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    let span = tracing::info_span!(
        "github_webhook",
        delivery_id = tracing::field::Empty,
        event = tracing::field::Empty,
        project = tracing::field::Empty,
        run_id = tracing::field::Empty,
        job_id = tracing::field::Empty,
    );
    handle_github_webhook_in_span(state, headers, body).instrument(span).await
}

async fn handle_github_webhook_in_span(
    state: WebhookState,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    use axum::response::IntoResponse as _;

    let raw_event_hint = match single_header_str(&headers, "x-github-event") {
        HeaderLookup::Present(value) => Some(value.to_owned()),
        HeaderLookup::Missing | HeaderLookup::Duplicate | HeaderLookup::NotAscii => None,
    };
    let signature = match single_header_str(&headers, "x-hub-signature-256") {
        HeaderLookup::Present(value) => Some(value.to_owned()),
        HeaderLookup::Missing => None,
        HeaderLookup::Duplicate | HeaderLookup::NotAscii => {
            return Err(refuse_webhook(
                &state.database,
                raw_event_hint,
                features::github::UnverifiedRejection::InvalidSignature,
                "invalid webhook signature",
            )
            .await);
        },
    };
    let delivery = match single_header_str(&headers, "x-github-delivery") {
        HeaderLookup::Present(value) => {
            tracing::Span::current().record("delivery_id", value);
            Some(value.to_owned())
        },
        HeaderLookup::Missing => None,
        HeaderLookup::Duplicate => {
            return Err(refuse_webhook(
                &state.database,
                raw_event_hint,
                features::github::UnverifiedRejection::BadRequest,
                "duplicate X-GitHub-Delivery header",
            )
            .await);
        },
        HeaderLookup::NotAscii => {
            return Err(refuse_webhook(
                &state.database,
                raw_event_hint,
                features::github::UnverifiedRejection::BadRequest,
                "X-GitHub-Delivery: must be valid ASCII",
            )
            .await);
        },
    };
    let event = match single_header_str(&headers, "x-github-event") {
        HeaderLookup::Present(value) => {
            tracing::Span::current().record("event", value);
            Some(value.to_owned())
        },
        HeaderLookup::Missing => None,
        HeaderLookup::Duplicate => {
            return Err(refuse_webhook(
                &state.database,
                None,
                features::github::UnverifiedRejection::BadRequest,
                "duplicate X-GitHub-Event header",
            )
            .await);
        },
        HeaderLookup::NotAscii => {
            return Err(refuse_webhook(
                &state.database,
                None,
                features::github::UnverifiedRejection::BadRequest,
                "X-GitHub-Event: must be valid ASCII",
            )
            .await);
        },
    };

    let outcome = features::github::ingest_github_webhook(
        &state.database,
        &state.secret,
        &state.trusted_senders,
        delivery.as_deref(),
        event.as_deref(),
        signature.as_deref(),
        &body,
    )
    .await
    .map_err(|error| crate::rest::database_refusal(&error))?;

    match outcome {
        features::github::IngestWebhookOutcome::InvalidSignature(_) => {
            Err(crate::rest::Refusal::new(
                axum::http::StatusCode::UNAUTHORIZED,
                "invalid webhook signature",
            ))
        },
        features::github::IngestWebhookOutcome::BadRequest(message) => {
            Err(crate::rest::Refusal::new(axum::http::StatusCode::BAD_REQUEST, message))
        },
        features::github::IngestWebhookOutcome::Duplicate { delivery_id } => Ok((
            axum::http::StatusCode::OK,
            axum::Json(WebhookStatusBody::Duplicate { delivery_id }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Deduplicated { delivery_id, run_id } => Ok((
            axum::http::StatusCode::OK,
            axum::Json(WebhookStatusBody::Deduplicated { delivery_id, run_id: *run_id }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Ignored { delivery_id, reason } => Ok((
            axum::http::StatusCode::OK,
            axum::Json(WebhookStatusBody::Ignored { delivery_id, reason }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Rejected { delivery_id, reason } => Ok((
            axum::http::StatusCode::FORBIDDEN,
            axum::Json(WebhookStatusBody::Rejected { delivery_id, reason }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Queued { delivery_id } => Ok((
            axum::http::StatusCode::ACCEPTED,
            axum::Json(WebhookStatusBody::Queued { delivery_id }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Accepted(features::github::AcceptedWebhook {
            delivery_id,
            run_id,
            job_id,
        }) => Ok((
            axum::http::StatusCode::ACCEPTED,
            axum::Json(WebhookStatusBody::Accepted {
                delivery_id,
                run_id: *run_id,
                job_id: *job_id,
            }),
        )
            .into_response()),
    }
}
