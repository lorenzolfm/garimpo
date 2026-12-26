use axum::response::IntoResponse as _;

const CACHE_REQUEST_BODY_BYTES_MAX: usize = 4 * 1024;
const CONTENT_TYPE_CACHE_INFO: &str = "text/x-nix-cache-info";
const CONTENT_TYPE_NARINFO: &str = "text/x-nix-narinfo";
const CONTENT_TYPE_NAR: &str = "application/x-nix-nar";
const CONTENT_TYPE_TEXT: &str = "text/plain; charset=utf-8";
const NOT_FOUND_BODY: &str = "not found\n";
const RANGE_NOT_SATISFIABLE_BODY: &str = "range not satisfiable\n";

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
            .route("/cache/{name}/{narinfo}", axum::routing::get(handle_narinfo))
            .route(
                "/cache/{name}/machines/{machine}/nix-cache-info",
                axum::routing::get(handle_machine_cache_info),
            )
            .route(
                "/cache/{name}/machines/{machine}/nar/{file}",
                axum::routing::get(handle_machine_nar),
            )
            .route(
                "/cache/{name}/machines/{machine}/{narinfo}",
                axum::routing::get(handle_machine_narinfo),
            ),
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

async fn in_time<T>(
    outcome: impl Future<Output = Result<T, features::nix_cache::Error>>,
) -> Result<T, axum::response::Response> {
    match tokio::time::timeout(features::nix_cache::CACHE_HANDLER_TIMEOUT, outcome).await {
        Err(_) => Err(timeout_response()),
        Ok(Err(error)) => Err(cache_error_response(&error)),
        Ok(Ok(outcome)) => Ok(outcome),
    }
}

fn parse_machine(
    cache: String,
    machine: String,
) -> Option<(database::types::nix_cache::NixCacheName, database::types::WorkerName)> {
    let cache = database::types::nix_cache::NixCacheName::parse(cache).ok()?;
    let machine = database::types::WorkerName::try_from(machine).ok()?;
    Some((cache, machine))
}

fn parse_narinfo_file(file: &str) -> Option<database::types::nix_cache::NixStoreHash> {
    database::types::nix_cache::NixStoreHash::parse(file.strip_suffix(".narinfo")?).ok()
}

fn parse_nar_file(file: &str) -> Option<database::types::Sha256Digest> {
    database::types::nix_cache::decode_nixbase32_sha256(file.strip_suffix(".nar.zst")?).ok()
}

fn resume_offset(headers: &axum::http::HeaderMap) -> Option<u64> {
    if headers.contains_key(axum::http::header::IF_RANGE) {
        return None;
    }
    let range = headers.get(axum::http::header::RANGE)?.to_str().ok()?;
    let first = range.strip_prefix("bytes=")?.strip_suffix('-')?;
    if !first.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    first.parse().ok()
}

fn read_mode(
    method: &axum::http::Method,
    headers: &axum::http::HeaderMap,
) -> features::nix_cache::NarReadMode {
    if method == axum::http::Method::HEAD {
        features::nix_cache::NarReadMode::Head
    } else {
        features::nix_cache::NarReadMode::Get { offset: resume_offset(headers).unwrap_or(0) }
    }
}

fn cache_info_response(outcome: features::nix_cache::CacheInfoOutcome) -> axum::response::Response {
    match outcome {
        features::nix_cache::CacheInfoOutcome::NotFound => not_found_response(),
        features::nix_cache::CacheInfoOutcome::Found(body) => {
            text_response(CONTENT_TYPE_CACHE_INFO, "public, max-age=60", body)
        },
    }
}

fn narinfo_response(outcome: features::nix_cache::NarinfoOutcome) -> axum::response::Response {
    match outcome {
        features::nix_cache::NarinfoOutcome::NotFound => not_found_response(),
        features::nix_cache::NarinfoOutcome::Found(body) => {
            text_response(CONTENT_TYPE_NARINFO, "no-cache", body)
        },
    }
}

fn nar_response(outcome: features::nix_cache::NarDownloadOutcome) -> axum::response::Response {
    let opened = match outcome {
        features::nix_cache::NarDownloadOutcome::Found(opened) => opened,
        features::nix_cache::NarDownloadOutcome::RangeNotSatisfiable { size_bytes } => {
            return range_not_satisfiable_response(size_bytes);
        },
        features::nix_cache::NarDownloadOutcome::NotFound => return not_found_response(),
    };
    let size_bytes = opened.size_bytes;
    let (offset, body) = match opened.body {
        features::nix_cache::NarBody::Empty => (0, axum::body::Body::empty()),
        features::nix_cache::NarBody::Stream { offset, chunks, guard } => {
            (offset, axum::body::Body::from_stream(NarChunkStream { chunks, _guard: guard }))
        },
    };
    assert!(offset < size_bytes);
    let headers = [
        (axum::http::header::CONTENT_TYPE, CONTENT_TYPE_NAR.to_owned()),
        (axum::http::header::CACHE_CONTROL, "no-cache".to_owned()),
        (axum::http::header::ACCEPT_RANGES, "bytes".to_owned()),
        (axum::http::header::CONTENT_LENGTH, (size_bytes - offset).to_string()),
    ];
    if offset == 0 {
        return (axum::http::StatusCode::OK, headers, body).into_response();
    }
    let range = format!("bytes {offset}-{}/{size_bytes}", size_bytes - 1);
    (
        axum::http::StatusCode::PARTIAL_CONTENT,
        headers,
        [(axum::http::header::CONTENT_RANGE, range)],
        body,
    )
        .into_response()
}

fn range_not_satisfiable_response(size_bytes: u64) -> axum::response::Response {
    (
        axum::http::StatusCode::RANGE_NOT_SATISFIABLE,
        [
            (axum::http::header::CONTENT_TYPE, CONTENT_TYPE_TEXT.to_owned()),
            (axum::http::header::CONTENT_RANGE, format!("bytes */{size_bytes}")),
        ],
        RANGE_NOT_SATISFIABLE_BODY,
    )
        .into_response()
}

async fn handle_machine_cache_info(
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path((cache, machine)): axum::extract::Path<(String, String)>,
) -> axum::response::Response {
    let Some((cache, machine)) = parse_machine(cache, machine) else {
        return not_found_response();
    };
    in_time(features::nix_cache_machines::get_cache_info(&state.database, &cache, &machine))
        .await
        .map_or_else(std::convert::identity, cache_info_response)
}

async fn handle_machine_narinfo(
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path((cache, machine, file)): axum::extract::Path<(String, String, String)>,
) -> axum::response::Response {
    let (Some((cache, machine)), Some(store_hash)) =
        (parse_machine(cache, machine), parse_narinfo_file(&file))
    else {
        return not_found_response();
    };
    in_time(features::nix_cache_machines::get_narinfo(
        &state.database,
        &cache,
        &machine,
        &store_hash,
    ))
    .await
    .map_or_else(std::convert::identity, narinfo_response)
}

async fn handle_machine_nar(
    method: axum::http::Method,
    headers: axum::http::HeaderMap,
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path((cache, machine, file)): axum::extract::Path<(String, String, String)>,
) -> axum::response::Response {
    let (Some((cache, machine)), Some(nar_sha256)) =
        (parse_machine(cache, machine), parse_nar_file(&file))
    else {
        return not_found_response();
    };
    in_time(features::nix_cache_machines::open_nar(
        &state.database,
        state.nar_reader.as_ref(),
        &cache,
        &machine,
        &nar_sha256,
        read_mode(&method, &headers),
    ))
    .await
    .map_or_else(std::convert::identity, nar_response)
}

async fn handle_cache_info(
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path(raw_name): axum::extract::Path<String>,
) -> axum::response::Response {
    let Ok(cache_name) = database::types::nix_cache::NixCacheName::parse(raw_name) else {
        return not_found_response();
    };
    in_time(features::nix_cache::get_cache_info(&state.database, &cache_name))
        .await
        .map_or_else(std::convert::identity, cache_info_response)
}

async fn handle_narinfo(
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path((raw_name, raw_narinfo)): axum::extract::Path<(String, String)>,
) -> axum::response::Response {
    let Ok(cache_name) = database::types::nix_cache::NixCacheName::parse(raw_name) else {
        return not_found_response();
    };
    let Some(store_hash) = parse_narinfo_file(&raw_narinfo) else {
        return not_found_response();
    };
    in_time(features::nix_cache::get_signed_narinfo(
        &state.database,
        state.cipher.as_ref(),
        &cache_name,
        &store_hash,
    ))
    .await
    .map_or_else(std::convert::identity, narinfo_response)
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
    headers: axum::http::HeaderMap,
    axum::extract::State(state): axum::extract::State<CacheState>,
    axum::extract::Path((raw_name, raw_file)): axum::extract::Path<(String, String)>,
) -> axum::response::Response {
    let Ok(cache_name) = database::types::nix_cache::NixCacheName::parse(raw_name) else {
        return not_found_response();
    };
    let Some(nar_sha256) = parse_nar_file(&raw_file) else {
        return not_found_response();
    };
    in_time(features::nix_cache::open_cached_nar(
        &state.database,
        state.nar_reader.as_ref(),
        &cache_name,
        &nar_sha256,
        read_mode(&method, &headers),
    ))
    .await
    .map_or_else(std::convert::identity, nar_response)
}
