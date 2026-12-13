#[derive(Clone)]
pub struct WebhookState {
    pub database: database::Pool,
    pub secret: std::sync::Arc<features::github::WebhookSecret>,
    pub trusted_senders: std::sync::Arc<features::github::TrustedSenders>,
}

fn webhook_routes() -> crate::rest::budgeted::BudgetedRouter<WebhookState> {
    crate::rest::budgeted::BudgetedRouter::new(
        database::Budget::of(1),
        axum::Router::new().route("/webhooks/github", axum::routing::post(handle_github_webhook)),
    )
}

pub fn router(state: WebhookState) -> axum::Router {
    let routes = crate::rest::with_fallbacks(webhook_routes())
        .layer(axum::middleware::from_fn(crate::rest::read_body));
    crate::rest::outer_layers_with_limit(routes, features::github::WEBHOOK_PAYLOAD_BYTES_MAX)
        .with_state(state)
}

pub fn router_with<C: crate::rest::InService + Clone>(
    state: WebhookState,
) -> crate::rest::Served<C> {
    crate::rest::served_with_limit::<_, C>(
        webhook_routes(),
        features::github::WEBHOOK_PAYLOAD_BYTES_MAX,
    )
    .with_state(state)
}

fn header_str<'a>(headers: &'a axum::http::HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

#[derive(serde::Serialize)]
struct WebhookStatusBody {
    status: &'static str,
    delivery_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    run_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    job_id: Option<i64>,
}

async fn handle_github_webhook(
    axum::extract::State(state): axum::extract::State<WebhookState>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    use axum::response::IntoResponse as _;

    let delivery = header_str(&headers, "x-github-delivery");
    let event = header_str(&headers, "x-github-event");
    let signature = header_str(&headers, "x-hub-signature-256");

    let outcome = features::github::ingest_github_webhook(
        &state.database,
        &state.secret,
        &state.trusted_senders,
        delivery,
        event,
        signature,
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
            axum::Json(WebhookStatusBody {
                status: "duplicate",
                delivery_id,
                reason: None,
                run_id: None,
                job_id: None,
            }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Ignored { delivery_id, reason } => Ok((
            axum::http::StatusCode::OK,
            axum::Json(WebhookStatusBody {
                status: "ignored",
                delivery_id,
                reason: Some(reason),
                run_id: None,
                job_id: None,
            }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Rejected { delivery_id, reason } => Ok((
            axum::http::StatusCode::FORBIDDEN,
            axum::Json(WebhookStatusBody {
                status: "rejected",
                delivery_id,
                reason: Some(reason),
                run_id: None,
                job_id: None,
            }),
        )
            .into_response()),
        features::github::IngestWebhookOutcome::Accepted(features::github::AcceptedWebhook {
            delivery_id,
            run_id,
            job_id,
        }) => Ok((
            axum::http::StatusCode::ACCEPTED,
            axum::Json(WebhookStatusBody {
                status: "accepted",
                delivery_id,
                reason: None,
                run_id: Some(*run_id),
                job_id: Some(*job_id),
            }),
        )
            .into_response()),
    }
}
