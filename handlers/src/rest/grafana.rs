#[derive(Clone)]
struct Receiver {
    database: database::Pool,
    config: std::sync::Arc<sentinel::config::Config>,
    secret: std::sync::Arc<features::github::WebhookSecret>,
}

pub(super) fn routes(
    database: database::Pool,
    config: std::sync::Arc<sentinel::config::Config>,
    secret: std::sync::Arc<features::github::WebhookSecret>,
) -> crate::rest::budgeted::BudgetedRouter<crate::state::AppState> {
    crate::rest::budgeted::BudgetedRouter::new(
        database::Budget::of(1),
        axum::Router::new()
            .route("/webhooks/grafana", axum::routing::post(receive))
            .with_state(Receiver { database, config, secret }),
    )
}

const _: () = assert!(crate::rest::BODY_MAX == sentinel::webhook::PAYLOAD_BYTES_MAX);

async fn receive(
    axum::extract::State(receiver): axum::extract::State<Receiver>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<axum::http::StatusCode, crate::rest::Refusal> {
    let mut signatures = headers.get_all("x-grafana-alerting-signature").iter();
    let signature = signatures.next().and_then(|header| header.to_str().ok()).unwrap_or_default();
    if signatures.next().is_some()
        || sentinel::webhook::verify_grafana_signature(receiver.secret.expose(), &body, signature)
            != sentinel::webhook::SignatureCheck::Valid
    {
        return Err(crate::rest::Refusal::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "invalid webhook signature",
        ));
    }
    let observations =
        sentinel::webhook::parse(&body, &receiver.config, receiver.database.now().get()).map_err(
            |error| {
                crate::rest::Refusal::new(axum::http::StatusCode::BAD_REQUEST, error.to_string())
            },
        )?;
    features::sentinel::webhook::record(&receiver.database, observations)
        .await
        .map_err(|error| crate::rest::database_refusal(&error))?;
    Ok(axum::http::StatusCode::ACCEPTED)
}
