pub(super) fn routes() -> crate::rest::budgeted::BudgetedRouter<crate::state::AppState> {
    crate::rest::budgeted::BudgetedRouter::new(
        database::Budget::of(1),
        axum::Router::new().route("/webhooks/grafana", axum::routing::post(receive)),
    )
}

const _: () = assert!(crate::rest::BODY_MAX == sentinel::webhook::PAYLOAD_BYTES_MAX);

async fn receive(
    axum::extract::State(state): axum::extract::State<crate::state::AppState>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<axum::http::StatusCode, crate::rest::Refusal> {
    let (Some(secret), Some(config)) = (&state.grafana_webhook_secret, &state.sentinel_config)
    else {
        return Err(crate::rest::no_route());
    };
    let mut signatures = headers.get_all("x-grafana-alerting-signature").iter();
    let signature = signatures.next().and_then(|header| header.to_str().ok()).unwrap_or_default();
    if signatures.next().is_some()
        || sentinel::webhook::verify_grafana_signature(secret.expose(), &body, signature)
            != sentinel::webhook::SignatureCheck::Valid
    {
        return Err(crate::rest::Refusal::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "invalid webhook signature",
        ));
    }
    let observations = sentinel::webhook::parse(&body, config, state.database.now().get())
        .map_err(|error| {
            crate::rest::Refusal::new(axum::http::StatusCode::BAD_REQUEST, error.to_string())
        })?;
    features::sentinel::webhook::record(&state.database, observations)
        .await
        .map_err(|error| crate::rest::database_refusal(&error))?;
    Ok(axum::http::StatusCode::ACCEPTED)
}
