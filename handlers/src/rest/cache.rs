use axum::response::IntoResponse as _;

const CACHE_REQUEST_BODY_BYTES_MAX: usize = 4 * 1024;
const CONTENT_TYPE_CACHE_INFO: &str = "text/x-nix-cache-info";
const CONTENT_TYPE_NARINFO: &str = "text/x-nix-narinfo";
const CONTENT_TYPE_NAR: &str = "application/x-nix-nar";
const CONTENT_TYPE_TEXT: &str = "text/plain; charset=utf-8";
const NOT_FOUND_BODY: &str = "not found\n";

#[derive(Clone)]
pub struct CacheState {
    pub database: database::Pool,
    pub cipher: std::sync::Arc<seal::Cipher>,
    pub nar_reader: std::sync::Arc<dyn features::nix_cache::NarReader>,
}

fn cache_routes() -> crate::rest::budgeted::BudgetedRouter<CacheState> {
    crate::rest::budgeted::BudgetedRouter::new(
        database::Budget::of(1),
        axum::Router::new()
            .route("/cache/{name}/nix-cache-info", axum::routing::get(handle_cache_info))
            .route("/cache/{name}/nar/{file}", axum::routing::get(handle_nar))
            .route("/cache/{name}/{narinfo}", axum::routing::get(handle_narinfo)),
    )
}

pub fn router(state: CacheState) -> axum::Router {
    let routes = crate::rest::with_fallbacks(cache_routes())
        .layer(axum::middleware::from_fn(crate::rest::read_body));
    crate::rest::outer_layers_with_limit(routes, CACHE_REQUEST_BODY_BYTES_MAX).with_state(state)
}

pub fn router_with<C: crate::rest::InService + Clone>(state: CacheState) -> crate::rest::Served<C> {
    crate::rest::served_with_limit::<_, C>(cache_routes(), CACHE_REQUEST_BODY_BYTES_MAX)
        .with_state(state)
}

fn not_found_response() -> axum::response::Response {
    (
        axum::http::StatusCode::NOT_FOUND,
        [(axum::http::header::CONTENT_TYPE, CONTENT_TYPE_TEXT)],
        NOT_FOUND_BODY,
    )
        .into_response()
}

fn cache_error_response(error: &features::nix_cache::Error) -> axum::response::Response {
    match error {
        features::nix_cache::Error::Database(db_error) => {
            crate::rest::database_refusal(db_error).into_response()
        },
        features::nix_cache::Error::Seal(_)
        | features::nix_cache::Error::Open(_)
        | features::nix_cache::Error::Random(_)
        | features::nix_cache::Error::CorruptSigningKey(_)
        | features::nix_cache::Error::ResponseTooLarge { .. }
        | features::nix_cache::Error::Store(_) => {
            tracing::error!(%error, "nix binary cache request failed");
            crate::rest::Refusal::internal().into_response()
        },
    }
}

fn timeout_response() -> axum::response::Response {
    tracing::warn!("nix binary cache handler timed out");
    crate::rest::Refusal::new(axum::http::StatusCode::GATEWAY_TIMEOUT, "cache request timed out")
        .into_response()
}

fn text_response(
    content_type: &'static str,
    cache_control: &'static str,
    body: String,
) -> axum::response::Response {
    let length = axum::http::HeaderValue::from(body.len());
    let mut response = (axum::http::StatusCode::OK, body).into_response();
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static(content_type),
    );
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static(cache_control),
    );
    headers.insert(axum::http::header::CONTENT_LENGTH, length);
    response
}

async fn handle_cache_info(
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path(raw_name): axum::extract::Path<String>,
) -> axum::response::Response {
    let Ok(cache_name) = database::types::nix_cache::NixCacheName::parse(raw_name) else {
        return not_found_response();
    };
    let timed = tokio::time::timeout(
        features::nix_cache::CACHE_HANDLER_TIMEOUT,
        features::nix_cache::get_cache_info(&state.database, &cache_name),
    )
    .await;
    match timed {
        Err(_) => timeout_response(),
        Ok(Err(error)) => cache_error_response(&error),
        Ok(Ok(features::nix_cache::CacheInfoOutcome::NotFound)) => not_found_response(),
        Ok(Ok(features::nix_cache::CacheInfoOutcome::Found(body))) => {
            text_response(CONTENT_TYPE_CACHE_INFO, "public, max-age=60", body)
        },
    }
}

async fn handle_narinfo(
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path((raw_name, raw_narinfo)): axum::extract::Path<(String, String)>,
) -> axum::response::Response {
    let Ok(cache_name) = database::types::nix_cache::NixCacheName::parse(raw_name) else {
        return not_found_response();
    };
    let Some(raw_hash) = raw_narinfo.strip_suffix(".narinfo") else {
        return not_found_response();
    };
    let Ok(store_hash) = database::types::nix_cache::NixStoreHash::parse(raw_hash) else {
        return not_found_response();
    };
    let timed = tokio::time::timeout(
        features::nix_cache::CACHE_HANDLER_TIMEOUT,
        features::nix_cache::get_signed_narinfo(
            &state.database,
            state.cipher.as_ref(),
            &cache_name,
            &store_hash,
        ),
    )
    .await;
    match timed {
        Err(_) => timeout_response(),
        Ok(Err(error)) => cache_error_response(&error),
        Ok(Ok(features::nix_cache::NarinfoOutcome::NotFound)) => not_found_response(),
        Ok(Ok(features::nix_cache::NarinfoOutcome::Found(body))) => {
            text_response(CONTENT_TYPE_NARINFO, "no-cache", body)
        },
    }
}

struct NarChunkStream {
    chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, std::io::Error>>,
    _guard: features::nix_cache::StoreGuard,
}

impl tonic::codegen::tokio_stream::Stream for NarChunkStream {
    type Item = Result<Vec<u8>, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.chunks.poll_recv(context)
    }
}

async fn handle_nar(
    method: axum::http::Method,
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path((raw_name, raw_file)): axum::extract::Path<(String, String)>,
) -> axum::response::Response {
    let Ok(cache_name) = database::types::nix_cache::NixCacheName::parse(raw_name) else {
        return not_found_response();
    };
    let Some(raw_hash) = raw_file.strip_suffix(".nar.zst") else {
        return not_found_response();
    };
    let Ok(nar_sha256) = database::types::nix_cache::decode_nixbase32_sha256(raw_hash) else {
        return not_found_response();
    };
    let read_mode = if method == axum::http::Method::HEAD {
        features::nix_cache::NarReadMode::Head
    } else {
        features::nix_cache::NarReadMode::Get
    };
    let timed = tokio::time::timeout(
        features::nix_cache::CACHE_HANDLER_TIMEOUT,
        features::nix_cache::open_cached_nar(
            &state.database,
            state.nar_reader.as_ref(),
            &cache_name,
            &nar_sha256,
            read_mode,
        ),
    )
    .await;
    match timed {
        Err(_) => timeout_response(),
        Ok(Err(error)) => cache_error_response(&error),
        Ok(Ok(features::nix_cache::NarDownloadOutcome::NotFound)) => not_found_response(),
        Ok(Ok(features::nix_cache::NarDownloadOutcome::Found(opened))) => {
            let length = axum::http::HeaderValue::from(opened.size_bytes);
            let body = match opened.body {
                features::nix_cache::NarBody::Empty => axum::body::Body::empty(),
                features::nix_cache::NarBody::Stream { chunks, guard } => {
                    axum::body::Body::from_stream(NarChunkStream { chunks, _guard: guard })
                },
            };
            let mut response = (axum::http::StatusCode::OK, body).into_response();
            let headers = response.headers_mut();
            headers.insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static(CONTENT_TYPE_NAR),
            );
            headers.insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-cache"),
            );
            headers.insert(axum::http::header::CONTENT_LENGTH, length);
            response
        },
    }
}
