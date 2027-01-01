use axum::response::IntoResponse as _;

const ROUTE: &str = "/badges/{slug}";
const FUZZ_ROUTE: &str = "/badges/{slug}/fuzz.svg";
const SVG_CONTENT_TYPE: &str = "image/svg+xml; charset=utf-8";
const CACHE_CONTROL: &str = "no-store, no-cache, max-age=0, must-revalidate";
const NOSNIFF: &str = "nosniff";
const BADGE_LABEL: &str = "garimpo";
const FUZZ_BADGE_LABEL: &str = "garimpo fuzz";
const LABEL_MAX_CHARS: usize = 32;
const BADGE_HEIGHT: usize = 20;
const CHAR_WIDTH_PX: usize = 7;
const HORIZONTAL_PADDING_PX: usize = 12;
const LABEL_COLOR: &str = "#555555";

const COLOR_PASSING: &str = "#2da44e";
const COLOR_FAILING: &str = "#cf222e";
const COLOR_RUNNING: &str = "#0969da";
const COLOR_PENDING: &str = "#bf8700";
const COLOR_NEUTRAL: &str = "#6e7781";

#[derive(serde::Deserialize)]
struct BadgeQuery {
    branch: Option<String>,
    token: Option<String>,
    label: Option<String>,
}

#[derive(serde::Deserialize)]
struct PublicBadgeQuery {
    label: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BadgeStatus {
    text: &'static str,
    color: &'static str,
}

#[derive(Clone, Copy)]
enum BadgeLookup {
    NotFound,
    Status(BadgeStatus),
}

pub(super) fn is_badge_path(path: &str) -> bool {
    path.starts_with("/badges/")
}

pub(super) async fn prevent_caching(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let is_badge = is_badge_path(request.uri().path());
    let mut response = next.run(request).await;
    if is_badge {
        response.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static(CACHE_CONTROL),
        );
    }
    response
}

pub(super) fn routes() -> crate::rest::budgeted::BudgetedRouter<crate::state::AppState> {
    crate::rest::budgeted::BudgetedRouter::new(
        database::Budget::of(1),
        axum::Router::new().route(ROUTE, axum::routing::get(handle_badge)),
    )
}

#[must_use]
pub(crate) fn badge_token(
    indexes: &blind_index::Indexes,
    project_public_id: database::types::Uuidv7,
) -> String {
    let token = blind_index::ProjectBadgeToken::generate(indexes, project_public_id.as_bytes());
    encode_hex(token.as_bytes())
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_token(raw: &str) -> Option<[u8; blind_index::ProjectBadgeToken::BYTES]> {
    let raw = raw.as_bytes();
    if raw.len() != blind_index::ProjectBadgeToken::BYTES * 2 {
        return None;
    }
    let mut bytes = [0_u8; blind_index::ProjectBadgeToken::BYTES];
    for (index, slot) in bytes.iter_mut().enumerate() {
        let high = hex_nibble(raw[index * 2])?;
        let low = hex_nibble(raw[index * 2 + 1])?;
        *slot = (high << 4) | low;
    }
    Some(bytes)
}

fn run_status(state: Option<database::types::RunState>) -> BadgeStatus {
    let (text, color) = match state {
        Some(database::types::RunState::Succeeded) => ("passing", COLOR_PASSING),
        Some(database::types::RunState::Failed) => ("failing", COLOR_FAILING),
        Some(database::types::RunState::Running) => ("running", COLOR_RUNNING),
        Some(database::types::RunState::Waiting) => ("waiting", COLOR_PENDING),
        Some(database::types::RunState::Pending) => ("pending", COLOR_PENDING),
        Some(database::types::RunState::Held) => ("held", COLOR_NEUTRAL),
        Some(database::types::RunState::Cancelled) => ("cancelled", COLOR_NEUTRAL),
        None => ("unknown", COLOR_NEUTRAL),
    };
    BadgeStatus { text, color }
}

fn fuzz_status(state: Option<database::types::JobState>) -> BadgeStatus {
    let (text, color) = match state {
        Some(database::types::JobState::Succeeded) => ("passing", COLOR_PASSING),
        Some(database::types::JobState::Crashed) => ("crashed", COLOR_FAILING),
        Some(database::types::JobState::Failed) => ("failing", COLOR_FAILING),
        Some(database::types::JobState::TimedOut) => ("timed out", COLOR_FAILING),
        Some(database::types::JobState::Running) => ("running", COLOR_RUNNING),
        Some(
            database::types::JobState::Queued
            | database::types::JobState::Leased
            | database::types::JobState::Stopping,
        ) => ("pending", COLOR_PENDING),
        Some(database::types::JobState::Cancelled) => ("cancelled", COLOR_NEUTRAL),
        Some(
            database::types::JobState::Incomplete
            | database::types::JobState::Preempted
            | database::types::JobState::WorkerLost,
        ) => ("incomplete", COLOR_NEUTRAL),
        None => ("unknown", COLOR_NEUTRAL),
    };
    BadgeStatus { text, color }
}

fn fuzz_state_priority(state: database::types::JobState) -> u8 {
    match state {
        database::types::JobState::Crashed => 7,
        database::types::JobState::Failed => 6,
        database::types::JobState::TimedOut => 5,
        database::types::JobState::Running => 4,
        database::types::JobState::Queued
        | database::types::JobState::Leased
        | database::types::JobState::Stopping => 3,
        database::types::JobState::Incomplete
        | database::types::JobState::Preempted
        | database::types::JobState::WorkerLost => 2,
        database::types::JobState::Cancelled => 1,
        database::types::JobState::Succeeded => 0,
    }
}

fn worst_latest_fuzz_state<Target: Ord>(
    jobs_newest_first: impl IntoIterator<Item = (Target, database::types::JobState)>,
) -> Option<database::types::JobState> {
    let mut seen = std::collections::BTreeSet::new();
    jobs_newest_first
        .into_iter()
        .filter_map(|(target, state)| seen.insert(target).then_some(state))
        .max_by_key(|&state| fuzz_state_priority(state))
}

fn allowed_in_label(ch: char) -> bool {
    !ch.is_control() && !matches!(ch, '\u{FFFE}' | '\u{FFFF}')
}

fn resolve_label(raw: Option<&str>, default: &str) -> String {
    let Some(raw) = raw else {
        return default.to_owned();
    };
    let cleaned: String =
        raw.trim().chars().filter(|&ch| allowed_in_label(ch)).take(LABEL_MAX_CHARS).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() { default.to_owned() } else { trimmed.to_owned() }
}

fn escape_xml(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn segment_width(text: &str) -> usize {
    text.chars().count().saturating_mul(CHAR_WIDTH_PX).saturating_add(HORIZONTAL_PADDING_PX)
}

fn render_svg(label: &str, status: BadgeStatus) -> String {
    let label_width = segment_width(label);
    let status_width = segment_width(status.text);
    let total_width = label_width + status_width;
    let label_x = label_width * 5;
    let status_x = (label_width * 10) + (status_width * 5);
    let label_text_len = label_width.saturating_sub(HORIZONTAL_PADDING_PX) * 10;
    let status_text_len = status_width.saturating_sub(HORIZONTAL_PADDING_PX) * 10;
    let escaped_label = escape_xml(label);
    let escaped_status = escape_xml(status.text);
    let escaped_color = escape_xml(status.color);
    let title = format!("{escaped_label}: {escaped_status}");

    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{total_width}" "#,
            r#"height="{height}" role="img" aria-label="{title}">"#,
            r#"<title>{title}</title>"#,
            r#"<clipPath id="r"><rect width="{total_width}" height="{height}" "#,
            r##"rx="3" fill="#fff"/></clipPath>"##,
            r#"<g clip-path="url(#r)">"#,
            r#"<rect width="{label_width}" height="{height}" fill="{label_color}"/>"#,
            r#"<rect x="{label_width}" width="{status_width}" height="{height}" "#,
            r#"fill="{escaped_color}"/>"#,
            r#"</g>"#,
            r##"<g fill="#fff" text-anchor="middle" "##,
            r#"font-family="Verdana,Geneva,DejaVu Sans,sans-serif" "#,
            r#"text-rendering="geometricPrecision" font-size="110">"#,
            r#"<text x="{label_x}" y="140" transform="scale(.1)" "#,
            r#"textLength="{label_text_len}">{escaped_label}</text>"#,
            r#"<text x="{status_x}" y="140" transform="scale(.1)" "#,
            r#"textLength="{status_text_len}">{escaped_status}</text>"#,
            r#"</g></svg>"#,
        ),
        total_width = total_width,
        height = BADGE_HEIGHT,
        title = title,
        label_width = label_width,
        label_color = LABEL_COLOR,
        status_width = status_width,
        escaped_color = escaped_color,
        label_x = label_x,
        label_text_len = label_text_len,
        escaped_label = escaped_label,
        status_x = status_x,
        status_text_len = status_text_len,
        escaped_status = escaped_status,
    )
}

fn badge_slug(raw: &str) -> Result<database::types::ProjectSlug, crate::rest::Refusal> {
    raw.strip_suffix(".svg").and_then(|slug| slug.parse().ok()).ok_or_else(crate::rest::no_route)
}

fn fuzz_badge_slug(raw: &str) -> Result<database::types::ProjectSlug, crate::rest::Refusal> {
    raw.parse().map_err(|_| crate::rest::no_route())
}

#[derive(Clone)]
struct PublicBadges {
    database: database::Pool,
    slots: std::sync::Arc<tokio::sync::Semaphore>,
}

pub(super) fn public_routes(
    database: database::Pool,
) -> crate::rest::budgeted::BudgetedRouter<crate::rest::webhook::WebhookState> {
    const IN_FLIGHT_MAX: usize = 4;
    crate::rest::budgeted::BudgetedRouter::new(
        database::Budget::of(1),
        axum::Router::new()
            .route(ROUTE, axum::routing::get(public_badge))
            .route(FUZZ_ROUTE, axum::routing::get(public_fuzz_badge))
            .with_state(PublicBadges {
                database,
                slots: std::sync::Arc::new(tokio::sync::Semaphore::new(IN_FLIGHT_MAX)),
            }),
    )
}

async fn public_badge(
    axum::extract::State(state): axum::extract::State<PublicBadges>,
    path: Result<axum::extract::Path<String>, axum::extract::rejection::PathRejection>,
    query: Result<axum::extract::Query<PublicBadgeQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    let slug = badge_slug(&path.map_err(|_| crate::rest::no_route())?.0)?;
    let query_label = query.ok().and_then(|extracted| extracted.0.label);
    let label = resolve_label(query_label.as_deref(), BADGE_LABEL);
    let permit = state.slots.try_acquire().map_err(|_| {
        crate::rest::Refusal::new(axum::http::StatusCode::SERVICE_UNAVAILABLE, "badge service busy")
    })?;
    let outcome = state
        .database
        .read(async move |connection| {
            let Some(project) = database::queries::projects::get_by_slug(connection, &slug).await?
            else {
                return Ok(BadgeLookup::NotFound);
            };
            if project.visibility != database::types::ProjectVisibility::Public {
                return Ok(BadgeLookup::NotFound);
            }
            branch_status(connection, project.id, &project.default_branch).await
        })
        .await
        .map_err(|error| crate::rest::database_refusal(&error))?;
    drop(permit);
    badge_response(outcome, &label)
}

async fn public_fuzz_badge(
    axum::extract::State(state): axum::extract::State<PublicBadges>,
    path: Result<axum::extract::Path<String>, axum::extract::rejection::PathRejection>,
    query: Result<axum::extract::Query<PublicBadgeQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    let slug = fuzz_badge_slug(&path.map_err(|_| crate::rest::no_route())?.0)?;
    let query_label = query.ok().and_then(|extracted| extracted.0.label);
    let label = resolve_label(query_label.as_deref(), FUZZ_BADGE_LABEL);
    let permit = state.slots.try_acquire().map_err(|_| {
        crate::rest::Refusal::new(axum::http::StatusCode::SERVICE_UNAVAILABLE, "badge service busy")
    })?;
    let outcome = state
        .database
        .read(async move |connection| {
            let Some(project) = database::queries::projects::get_by_slug(connection, &slug).await?
            else {
                return Ok(BadgeLookup::NotFound);
            };
            if project.visibility != database::types::ProjectVisibility::Public {
                return Ok(BadgeLookup::NotFound);
            }
            let jobs = database::queries::fuzz::list_enabled_target_fuzz_job_states(
                connection,
                project.id,
                &features::schedules::resolve_ref_name(&project),
            )
            .await?;
            let worst = worst_latest_fuzz_state(jobs.iter().map(|job| (job.target_id, job.state)));
            Ok(BadgeLookup::Status(fuzz_status(worst)))
        })
        .await
        .map_err(|error| crate::rest::database_refusal(&error))?;
    drop(permit);
    badge_response(outcome, &label)
}

async fn handle_badge(
    axum::extract::State(state): axum::extract::State<crate::state::AppState>,
    axum::extract::Path(raw_slug): axum::extract::Path<String>,
    axum::extract::Query(query): axum::extract::Query<BadgeQuery>,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    let slug = badge_slug(&raw_slug)?;
    let indexes = std::sync::Arc::clone(&state.indexes);
    let query_branch = query.branch;
    let query_token = query.token;
    let label = resolve_label(query.label.as_deref(), BADGE_LABEL);

    let outcome = state
        .database
        .read(async move |connection| {
            let Some(project) = database::queries::projects::get_by_slug(connection, &slug).await?
            else {
                return Ok(BadgeLookup::NotFound);
            };
            if project.visibility == database::types::ProjectVisibility::Private {
                let verified = query_token.as_deref().and_then(decode_token).is_some_and(|bytes| {
                    blind_index::ProjectBadgeToken::verifies(
                        &indexes,
                        project.public_id.as_bytes(),
                        &bytes,
                    )
                });
                if !verified {
                    return Ok(BadgeLookup::NotFound);
                }
            }
            let target_branch = query_branch
                .as_deref()
                .map(str::trim)
                .filter(|branch| !branch.is_empty())
                .map_or(&*project.default_branch, |name| {
                    name.strip_prefix("refs/heads/").unwrap_or(name)
                });
            branch_status(connection, project.id, target_branch).await
        })
        .await
        .map_err(|error| crate::rest::database_refusal(&error))?;

    badge_response(outcome, &label)
}

async fn branch_status(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    target_branch: &str,
) -> Result<BadgeLookup, database::Error> {
    let normalized = format!("refs/heads/{target_branch}");
    let Ok(ref_name) = database::types::GitRefName::try_from(normalized) else {
        return Ok(BadgeLookup::Status(run_status(None)));
    };
    let filters = database::queries::ci_runs::RunListFilters {
        project_id: Some(project_id),
        ref_name: Some(ref_name),
        trigger_event: Some(database::types::RunTriggerEvent::Push),
        ..database::queries::ci_runs::RunListFilters::default()
    };
    let page = database::queries::ci_runs::list_runs(
        connection,
        &filters,
        None,
        std::num::NonZeroU16::MIN,
    )
    .await?;
    let state = page.rows().first().map(|run| run.lifecycle.state());
    Ok(BadgeLookup::Status(run_status(state)))
}

fn badge_response(
    outcome: BadgeLookup,
    label: &str,
) -> Result<axum::response::Response, crate::rest::Refusal> {
    let status = match outcome {
        BadgeLookup::NotFound => return Err(crate::rest::no_route()),
        BadgeLookup::Status(status) => status,
    };
    let mut response = (axum::http::StatusCode::OK, render_svg(label, status)).into_response();
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static(SVG_CONTENT_TYPE),
    );
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static(NOSNIFF),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    #[test]
    fn xml_escaping_neutralizes_special_characters() {
        let escaped = super::escape_xml(r#"<script>&"'</script>"#);
        assert_eq!(escaped, "&lt;script&gt;&amp;&quot;&#39;&lt;/script&gt;");
    }

    #[test]
    fn render_svg_escapes_dynamic_text_and_includes_status() {
        let svg = super::render_svg(
            "build & ci",
            super::BadgeStatus { text: "<failing>", color: "#cf222e" },
        );
        assert!(svg.starts_with("<svg "));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains("<title>build &amp; ci: &lt;failing&gt;</title>"));
        assert!(!svg.contains("<failing>"));
    }

    #[test]
    fn run_status_maps_every_run_state_and_missing_run() {
        for (state, text, color) in [
            (Some(database::types::RunState::Succeeded), "passing", super::COLOR_PASSING),
            (Some(database::types::RunState::Failed), "failing", super::COLOR_FAILING),
            (Some(database::types::RunState::Running), "running", super::COLOR_RUNNING),
            (Some(database::types::RunState::Waiting), "waiting", super::COLOR_PENDING),
            (Some(database::types::RunState::Pending), "pending", super::COLOR_PENDING),
            (Some(database::types::RunState::Held), "held", super::COLOR_NEUTRAL),
            (Some(database::types::RunState::Cancelled), "cancelled", super::COLOR_NEUTRAL),
            (None, "unknown", super::COLOR_NEUTRAL),
        ] {
            assert_eq!(super::run_status(state), super::BadgeStatus { text, color });
        }
    }

    #[test]
    fn token_hex_round_trips_and_rejects_invalid_inputs() {
        let indexes = blind_index::testing::indexes();
        let project_id: database::types::Uuidv7 =
            "018f0000-0000-7000-8000-000000000001".parse().unwrap();
        let encoded = super::badge_token(&indexes, project_id);
        assert_eq!(encoded.len(), blind_index::ProjectBadgeToken::BYTES * 2);
        let decoded = super::decode_token(&encoded).unwrap();
        assert!(blind_index::ProjectBadgeToken::verifies(
            &indexes,
            project_id.as_bytes(),
            &decoded,
        ));
        assert!(super::decode_token("").is_none());
        assert!(super::decode_token("zzzz").is_none());
        assert!(super::decode_token(&format!("{encoded}00")).is_none());
    }

    #[test]
    fn labels_fall_back_to_the_default_and_are_bounded_and_escaped() {
        assert_eq!(super::resolve_label(None, "default"), "default");
        assert_eq!(super::resolve_label(Some("   \n\t "), "default"), "default");
        assert_eq!(super::resolve_label(Some("\u{FFFE}\u{FFFF}"), "default"), "default");
        assert_eq!(super::resolve_label(Some("  garimpo ci  "), "default"), "garimpo ci");
        let long = "é".repeat(super::LABEL_MAX_CHARS + 1);
        let bounded = super::resolve_label(Some(&long), "default");
        assert_eq!(bounded.chars().count(), super::LABEL_MAX_CHARS);
        let custom = super::resolve_label(Some("<script>&\"'\n"), "default");
        let svg = super::render_svg(&custom, super::run_status(None));
        assert!(svg.contains("<title>&lt;script&gt;&amp;&quot;&#39;: unknown</title>"));
        assert!(!svg.contains("<script>"));
    }

    #[test]
    fn a_fuzz_badge_passes_only_when_every_latest_result_passed() {
        assert_eq!(super::fuzz_status(None).text, "unknown");
        for &state in database::types::JobState::ALL {
            let status = super::fuzz_status(super::worst_latest_fuzz_state([
                (1, database::types::JobState::Succeeded),
                (2, state),
            ]));
            let passed = state == database::types::JobState::Succeeded;
            assert_eq!(status.text == "passing", passed, "{state:?}");
            assert_eq!(status.color == super::COLOR_PASSING, passed, "{state:?}");
        }
    }

    #[test]
    fn a_fuzz_badge_takes_the_worst_of_the_latest_result_of_each_target() {
        assert_eq!(super::worst_latest_fuzz_state::<u8>([]), None);
        assert_eq!(
            super::worst_latest_fuzz_state([
                (1, database::types::JobState::Succeeded),
                (1, database::types::JobState::Crashed),
                (2, database::types::JobState::Running),
                (2, database::types::JobState::Failed),
            ]),
            Some(database::types::JobState::Running),
        );
        assert_eq!(
            super::worst_latest_fuzz_state([
                (1, database::types::JobState::Running),
                (2, database::types::JobState::Crashed),
                (3, database::types::JobState::Failed),
            ]),
            Some(database::types::JobState::Crashed),
        );
    }
}
