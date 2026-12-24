use hmac::KeyInit as _;
use hmac::Mac as _;
use http_body_util::BodyExt as _;
use rustls_pki_types::pem::PemObject as _;

pub const DEFAULT_TELEGRAM_API_BASE_URL: &str = "https://api.telegram.org";
pub const DELIVERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const RESPONSE_BODY_MAX_BYTES: usize = 65_536;
const ERROR_SNIPPET_MAX_BYTES: usize = 200;
const CA_CERT_PEM_BYTES_MAX: usize = 4 * 1024 * 1024;
const CA_BUNDLE_CANDIDATES: &[&str] = &[
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/ssl/certs/ca-bundle.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/cert.pem",
];
const USER_AGENT: &str = "garimpo";

const TELEGRAM_TEXT_CHARS_MAX: usize = 4_096;
const TELEGRAM_JOBS_CHARS_MAX: usize = 1_000;
const TELEGRAM_FRAME_CHARS_MAX: usize = 2_000;

const _: () = assert!(
    DELIVERY_TIMEOUT.as_millis() * 2 <= database::queries::outbox::HANDLING_MAX.as_millis(),
    "recording a delivery that timed out still fits in the outbox's handling time"
);
const _: () =
    assert!(TELEGRAM_FRAME_CHARS_MAX + 2 * TELEGRAM_JOBS_CHARS_MAX <= TELEGRAM_TEXT_CHARS_MAX);
const _: () = assert!(RESPONSE_BODY_MAX_BYTES > 0);
const _: () = assert!(ERROR_SNIPPET_MAX_BYTES > 0);

pub struct Client {
    tls: std::sync::Arc<rustls::ClientConfig>,
    telegram_api_base: crate::github::ApiBaseUrl,
    details_base_url: Option<String>,
    #[cfg(test)]
    allow_insecure_http_for_tests: bool,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NotificationClient")
            .field("telegram_api_base", &self.telegram_api_base)
            .field("has_details_base_url", &self.details_base_url.is_some())
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn from_system_roots(
        ca_cert_file: Option<&std::path::Path>,
        details_base_url: Option<String>,
    ) -> Result<Self, String> {
        let tls = std::sync::Arc::new(load_tls_config(ca_cert_file)?);
        let telegram_api_base: crate::github::ApiBaseUrl = DEFAULT_TELEGRAM_API_BASE_URL
            .parse()
            .unwrap_or_else(|error| unreachable!("default Telegram API URL is valid: {error}"));
        Ok(Self {
            tls,
            telegram_api_base,
            details_base_url,
            #[cfg(test)]
            allow_insecure_http_for_tests: false,
        })
    }

    #[cfg(test)]
    fn for_tests(
        telegram_api_base: crate::github::ApiBaseUrl,
        details_base_url: Option<String>,
    ) -> Self {
        #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
        let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let tls = std::sync::Arc::new(
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(rustls::RootCertStore::empty())
                .with_no_client_auth(),
        );
        Self { tls, telegram_api_base, details_base_url, allow_insecure_http_for_tests: true }
    }

    async fn webhook_destination(&self, url: &str) -> Result<Destination, DestinationError> {
        #[cfg(test)]
        if self.allow_insecure_http_for_tests
            && let Some(rest) = url.strip_prefix("http://")
        {
            let (authority, path) = rest.split_once('/').unwrap();
            return Ok(Destination {
                addr: authority.parse().unwrap(),
                tls_name: None,
                host_header: authority.to_owned(),
                path_and_query: format!("/{path}"),
            });
        }
        let parsed =
            features::notifications::parse_webhook_url(url).map_err(DestinationError::Invalid)?;
        let tls_name =
            rustls_pki_types::ServerName::try_from(parsed.host.clone()).map_err(|_| {
                DestinationError::Invalid(
                    features::notifications::NotificationValidationError::InvalidUrl(
                        "invalid hostname",
                    ),
                )
            })?;
        if http::Uri::try_from(parsed.path_and_query.as_str()).is_err() {
            return Err(DestinationError::Invalid(
                features::notifications::NotificationValidationError::InvalidUrl(
                    "invalid path or query",
                ),
            ));
        }
        let addrs = tokio::net::lookup_host((parsed.host.as_str(), parsed.port))
            .await
            .map_err(|_| DestinationError::Unresolved("DNS resolution failed"))?;
        let mut selected = None;
        for addr in addrs {
            if features::notifications::is_forbidden_ip(addr.ip()) {
                return Err(DestinationError::Invalid(
                    features::notifications::NotificationValidationError::ForbiddenAddress(
                        "resolved IP address is in a blocked private, loopback, or metadata range",
                    ),
                ));
            }
            selected = selected.or(Some(addr));
        }
        let Some(addr) = selected else {
            return Err(DestinationError::Unresolved("hostname did not resolve to any IP address"));
        };
        Ok(Destination {
            addr,
            tls_name: Some(tls_name),
            host_header: parsed.host_header,
            path_and_query: parsed.path_and_query,
        })
    }

    async fn telegram_destination(&self, bot_token: &str) -> Result<Destination, DestinationError> {
        let connect_authority = self.telegram_api_base.connect_authority();
        let addr = tokio::net::lookup_host(connect_authority.as_str())
            .await
            .map_err(|_| DestinationError::Unresolved("Telegram API DNS lookup failed"))?
            .next()
            .ok_or(DestinationError::Unresolved("Telegram API DNS returned no addresses"))?;
        let tls_name = self.telegram_api_base.is_https().then(|| {
            let host = connect_authority
                .rsplit_once(':')
                .map_or(connect_authority.as_str(), |(host, _)| host)
                .trim_start_matches('[')
                .trim_end_matches(']');
            rustls_pki_types::ServerName::try_from(host.to_owned())
                .unwrap_or_else(|error| unreachable!("an ApiBaseUrl has a TLS name: {error}"))
        });
        Ok(Destination {
            addr,
            tls_name,
            host_header: self.telegram_api_base.host_header().to_owned(),
            path_and_query: format!("/bot{bot_token}/sendMessage"),
        })
    }

    async fn send_telegram_text(
        &self,
        bot_token: &str,
        chat_id: &database::types::notifications::TelegramChatId,
        text: String,
        deadline: tokio::time::Instant,
    ) -> features::notifications::DeliveryResult {
        let body = serde_json::json!({
            "chat_id": chat_id.as_str(),
            "text": text,
            "parse_mode": "HTML",
            "disable_web_page_preview": true,
        });
        let destination = self.telegram_destination(bot_token);
        let (http_status, response) =
            match self.post_json(destination, &[], body.to_string().into_bytes(), deadline).await {
                Ok(answered) => answered,
                Err(failed) => return failed,
            };
        if !http_status.is_success() {
            return classify_http_failure(http_status, &response);
        }
        let parsed: serde_json::Value = serde_json::from_slice(&response).unwrap_or_default();
        if parsed.get("ok").and_then(serde_json::Value::as_bool) == Some(false) {
            let description = parsed
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Telegram API returned ok=false");
            return features::notifications::DeliveryResult::PermanentFailure {
                http_status: Some(http_status),
                message: format!("Telegram rejected message: {description}"),
            };
        }
        features::notifications::DeliveryResult::Succeeded { http_status }
    }

    async fn send_telegram(
        &self,
        bot_token: &str,
        chat_id: &database::types::notifications::TelegramChatId,
        payload: &features::notifications::DeliveryPayload,
        deadline: tokio::time::Instant,
    ) -> features::notifications::DeliveryResult {
        let text = format_telegram_html(payload, self.details_base_url.as_deref());
        self.send_telegram_text(bot_token, chat_id, text, deadline).await
    }

    async fn send_webhook_payload(
        &self,
        url: &str,
        signing_secret: Option<&[u8]>,
        event_name: &str,
        body: Vec<u8>,
        deadline: tokio::time::Instant,
    ) -> features::notifications::DeliveryResult {
        let mut extra_headers = vec![("x-garimpo-event", event_name.to_owned())];
        if let Some(secret) = signing_secret {
            let signature = sign_hmac_sha256_hex(secret, &body);
            extra_headers.push(("x-garimpo-signature-256", format!("sha256={signature}")));
        }
        let destination = self.webhook_destination(url);
        match self.post_json(destination, &extra_headers, body, deadline).await {
            Ok((http_status, _)) if http_status.is_success() => {
                features::notifications::DeliveryResult::Succeeded { http_status }
            },
            Ok((http_status, response)) => classify_http_failure(http_status, &response),
            Err(failed) => failed,
        }
    }

    async fn send_webhook(
        &self,
        url: &str,
        signing_secret: Option<&[u8]>,
        payload: &features::notifications::DeliveryPayload,
        deadline: tokio::time::Instant,
    ) -> features::notifications::DeliveryResult {
        let body = encode_webhook_json(payload, self.details_base_url.as_deref());
        self.send_webhook_payload(url, signing_secret, payload.event.as_str(), body, deadline).await
    }

    pub async fn deliver_worker_gate_alert(
        &self,
        target: &features::notifications::DeliveryTarget,
        alert: &features::notifications::DeliverWorkerGateAlert,
    ) -> features::notifications::DeliveryResult {
        let deadline = tokio::time::Instant::now() + DELIVERY_TIMEOUT;
        match target {
            features::notifications::DeliveryTarget::Telegram { bot_token, chat_id } => {
                let text =
                    format_worker_gate_telegram_html(alert, self.details_base_url.as_deref());
                self.send_telegram_text(bot_token, chat_id, text, deadline).await
            },
            features::notifications::DeliveryTarget::Webhook { url, signing_secret } => {
                let body = encode_worker_gate_webhook_json(alert, self.details_base_url.as_deref());
                let signing_secret = signing_secret.as_deref().map(Vec::as_slice);
                self.send_webhook_payload(url, signing_secret, "worker_disk_gated", body, deadline)
                    .await
            },
        }
    }

    async fn post_json(
        &self,
        destination: impl Future<Output = Result<Destination, DestinationError>>,
        extra_headers: &[(&'static str, String)],
        body: Vec<u8>,
        deadline: tokio::time::Instant,
    ) -> Result<
        (database::types::notifications::DeliveryHttpStatus, Vec<u8>),
        features::notifications::DeliveryResult,
    > {
        let transient = |message| features::notifications::DeliveryResult::TransientFailure {
            http_status: None,
            message,
        };
        let answered = tokio::time::timeout_at(deadline, async {
            let destination = destination.await.map_err(DestinationError::into_result)?;
            send_request(&self.tls, destination, extra_headers, body).await.map_err(transient)
        })
        .await
        .map_err(|_| {
            transient(format!("delivery timed out after {}s", DELIVERY_TIMEOUT.as_secs()))
        })??;
        let http_status = database::types::notifications::DeliveryHttpStatus::try_from(
            answered.status().as_u16(),
        )
        .unwrap_or_else(|error| unreachable!("an http::StatusCode is 100..=999: {error}"));
        let mut collected = Vec::new();
        let read = read_body(answered.into_body(), &mut collected);
        if tokio::time::timeout_at(deadline, read).await.is_err() {
            tracing::debug!(%http_status, "notification response body outlasted the delivery");
        }
        assert!(collected.len() <= RESPONSE_BODY_MAX_BYTES);
        Ok((http_status, collected))
    }
}

struct Destination {
    addr: std::net::SocketAddr,
    tls_name: Option<rustls_pki_types::ServerName<'static>>,
    host_header: String,
    path_and_query: String,
}

#[derive(Debug, PartialEq, Eq)]
enum DestinationError {
    Invalid(features::notifications::NotificationValidationError),
    Unresolved(&'static str),
}

impl DestinationError {
    fn into_result(self) -> features::notifications::DeliveryResult {
        match self {
            Self::Invalid(error) => features::notifications::DeliveryResult::PermanentFailure {
                http_status: None,
                message: error.to_string(),
            },
            Self::Unresolved(reason) => features::notifications::DeliveryResult::TransientFailure {
                http_status: None,
                message: reason.to_owned(),
            },
        }
    }
}

impl features::notifications::NotificationSender for Client {
    fn validate_webhook_target<'a>(
        &'a self,
        url: &'a str,
    ) -> features::notifications::BoxFuture<
        'a,
        Result<(), features::notifications::NotificationValidationError>,
    > {
        Box::pin(async move {
            let resolved =
                tokio::time::timeout(DELIVERY_TIMEOUT, self.webhook_destination(url)).await;
            match resolved.unwrap_or(Err(DestinationError::Unresolved("DNS resolution timed out")))
            {
                Ok(_) => Ok(()),
                Err(DestinationError::Invalid(error)) => Err(error),
                Err(DestinationError::Unresolved(reason)) => {
                    Err(features::notifications::NotificationValidationError::InvalidUrl(reason))
                },
            }
        })
    }

    fn deliver<'a>(
        &'a self,
        target: &'a features::notifications::DeliveryTarget,
        payload: &'a features::notifications::DeliveryPayload,
    ) -> features::notifications::BoxFuture<'a, features::notifications::DeliveryResult> {
        Box::pin(async move {
            let deadline = tokio::time::Instant::now() + DELIVERY_TIMEOUT;
            match target {
                features::notifications::DeliveryTarget::Telegram { bot_token, chat_id } => {
                    self.send_telegram(bot_token, chat_id, payload, deadline).await
                },
                features::notifications::DeliveryTarget::Webhook { url, signing_secret } => {
                    let signing_secret = signing_secret.as_deref().map(Vec::as_slice);
                    self.send_webhook(url, signing_secret, payload, deadline).await
                },
            }
        })
    }
}

#[derive(Clone)]
pub struct Delivery {
    pub client: std::sync::Arc<Client>,
    pub cipher: std::sync::Arc<seal::Cipher>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeliveryKind {
    RunNotification,
    WorkerGateAlert,
}

impl DeliveryKind {
    const fn invalid_channel_message(self) -> &'static str {
        match self {
            Self::RunNotification => "dropping notification with invalid channel_id",
            Self::WorkerGateAlert => "dropping worker gate alert with invalid channel_id",
        }
    }

    const fn channel_deleted_message(self) -> &'static str {
        match self {
            Self::RunNotification => "channel deleted before delivery status could be recorded",
            Self::WorkerGateAlert => {
                "channel deleted before worker gate alert delivery status could be recorded"
            },
        }
    }
}

enum OutboxDelivery {
    RunNotification(features::notifications::DeliverNotification),
    WorkerGateAlert(features::notifications::DeliverWorkerGateAlert),
}

impl OutboxDelivery {
    const fn kind(&self) -> DeliveryKind {
        match self {
            Self::RunNotification(_) => DeliveryKind::RunNotification,
            Self::WorkerGateAlert(_) => DeliveryKind::WorkerGateAlert,
        }
    }

    const fn channel_id(&self) -> i64 {
        match self {
            Self::RunNotification(message) => message.channel_id,
            Self::WorkerGateAlert(message) => message.channel_id,
        }
    }

    fn log_unconfigured(&self, id: database::queries::outbox::MessageId) {
        match self {
            Self::RunNotification(message) => {
                let text =
                    "skipping notification delivery because notifications client is not configured";
                tracing::warn!(
                    outbox_id = *id,
                    channel_id = message.channel_id,
                    run_id = message.run_id,
                    "{text}"
                );
            },
            Self::WorkerGateAlert(message) => {
                let text = concat!(
                    "skipping worker gate alert delivery ",
                    "because notifications client is not configured",
                );
                tracing::warn!(
                    outbox_id = *id,
                    channel_id = message.channel_id,
                    worker_id = message.worker_id,
                    "{text}"
                );
            },
        }
    }
}

fn run_notification_payload(
    event: features::notifications::NotificationEvent,
    run_ctx: database::queries::notifications::RunNotificationContext,
) -> features::notifications::DeliveryPayload {
    features::notifications::DeliveryPayload {
        event,
        project_slug: run_ctx.project_slug.as_str().to_owned(),
        repository: format!("{}/{}", run_ctx.github_owner.as_str(), run_ctx.github_repo.as_str()),
        run_id: Some(run_ctx.run_id),
        ref_name: run_ctx.ref_name.as_str().to_owned(),
        head_sha: run_ctx.head_sha.as_str().to_owned(),
        trigger_event: run_ctx.trigger_event.as_str().to_owned(),
        actor: run_ctx.actor.as_str().to_owned(),
        failed_jobs: run_ctx.failed_jobs,
        crashed_jobs: run_ctx.crashed_jobs,
    }
}

fn classify_delivery_result(
    result: features::notifications::DeliveryResult,
) -> (database::queries::notifications::DeliveryOutcome, Option<String>) {
    let retry_error = match &result {
        features::notifications::DeliveryResult::TransientFailure { message, .. } => {
            Some(message.clone())
        },
        features::notifications::DeliveryResult::Succeeded { .. }
        | features::notifications::DeliveryResult::PermanentFailure { .. } => None,
    };
    (result.into_outcome(), retry_error)
}

async fn deliver_outbox(
    context: crate::outbox::Context,
    id: database::queries::outbox::MessageId,
    delivery: OutboxDelivery,
) -> Result<(), crate::outbox::Error> {
    let Some(Delivery { client, cipher }) = context.notifications else {
        delivery.log_unconfigured(id);
        return Ok(());
    };
    let kind = delivery.kind();
    let raw_channel_id = delivery.channel_id();
    let Ok(channel_id) = database::types::NotificationChannelId::try_from(raw_channel_id) else {
        let message = kind.invalid_channel_message();
        tracing::warn!(outbox_id = *id, channel_id = raw_channel_id, "{message}");
        return Ok(());
    };
    let run_id = match &delivery {
        OutboxDelivery::RunNotification(message) => {
            let Ok(run_id) = database::types::RunId::try_from(message.run_id) else {
                return Ok(());
            };
            Some(run_id)
        },
        OutboxDelivery::WorkerGateAlert(_) => None,
    };
    let pool = context.database.pool();
    let loaded = pool
        .read(async move |connection| {
            let found = database::queries::notifications::get_stored_notification_channel_by_id(
                connection, channel_id,
            )
            .await?;
            let database::queries::notifications::GetStoredNotificationChannelOutcome::Found(
                channel,
            ) = found
            else {
                return Ok(None);
            };
            if !channel.enabled {
                return Ok(None);
            }
            let Some(run_id) = run_id else {
                return Ok(Some((channel, None)));
            };
            let run_ctx =
                database::queries::notifications::load_run_notification_context(connection, run_id)
                    .await?;
            match run_ctx {
                database::queries::notifications::RunNotificationContextOutcome::Found(ctx) => {
                    Ok(Some((channel, Some(ctx))))
                },
                database::queries::notifications::RunNotificationContextOutcome::NotFound => {
                    Ok(None)
                },
            }
        })
        .await?;
    let Some((channel, run_ctx)) = loaded else {
        return Ok(());
    };
    let target = features::notifications::decrypt_delivery_target(&cipher, &channel.target)?;
    let result = match (delivery, run_ctx) {
        (OutboxDelivery::RunNotification(message), Some(run_ctx)) => {
            let payload = run_notification_payload(message.event, *run_ctx);
            features::notifications::NotificationSender::deliver(&*client, &target, &payload).await
        },
        (OutboxDelivery::WorkerGateAlert(message), None) => {
            client.deliver_worker_gate_alert(&target, &message).await
        },
        (OutboxDelivery::RunNotification(_), None)
        | (OutboxDelivery::WorkerGateAlert(_), Some(_)) => {
            unreachable!("run notification context presence matches delivery kind")
        },
    };
    let (outcome, retry_error) = classify_delivery_result(result);
    let recorded = pool
        .write(async move |connection| {
            database::queries::notifications::record_notification_delivery(
                connection, channel_id, &outcome,
            )
            .await
        })
        .await?;
    match recorded {
        database::queries::notifications::RecordNotificationDeliveryOutcome::Recorded => {},
        database::queries::notifications::RecordNotificationDeliveryOutcome::NotFound => {
            let message = kind.channel_deleted_message();
            tracing::debug!(channel_id = *channel_id, "{message}");
        },
    }
    if let Some(error) = retry_error {
        return Err(error.into());
    }
    Ok(())
}

impl crate::outbox::Outside for features::notifications::DeliverNotification {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        tracing::Span::current().record("run_id", message.run_id);
        deliver_outbox(context, id, OutboxDelivery::RunNotification(message)).await
    }
}

impl crate::outbox::Outside for features::notifications::DeliverWorkerGateAlert {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        deliver_outbox(context, id, OutboxDelivery::WorkerGateAlert(message)).await
    }
}

fn classify_http_failure(
    status: database::types::notifications::DeliveryHttpStatus,
    body: &[u8],
) -> features::notifications::DeliveryResult {
    assert!(!status.is_success());
    let snippet = sanitize_snippet(body);
    let message = if snippet.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {snippet}")
    };
    if status.is_transient() {
        features::notifications::DeliveryResult::TransientFailure {
            http_status: Some(status),
            message,
        }
    } else {
        features::notifications::DeliveryResult::PermanentFailure {
            http_status: Some(status),
            message,
        }
    }
}

fn sanitize_snippet(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let collapsed: String = text.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
    let trimmed = collapsed.trim();
    if trimmed.len() <= ERROR_SNIPPET_MAX_BYTES {
        return trimmed.to_owned();
    }
    let mut end = ERROR_SNIPPET_MAX_BYTES;
    while !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].to_owned()
}

#[must_use]
pub fn sign_hmac_sha256_hex(secret: &[u8], body: &[u8]) -> String {
    type HmacSha256 = hmac::Hmac<sha2::Sha256>;
    let mut mac = HmacSha256::new_from_slice(secret)
        .unwrap_or_else(|error| unreachable!("HMAC-SHA256 accepts any key length: {error}"));
    mac.update(body);
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let hi = HEX_DIGITS[usize::from(byte >> 4)];
        let lo = HEX_DIGITS[usize::from(byte & 0x0f)];
        hex.push(char::from(hi));
        hex.push(char::from(lo));
    }
    hex
}

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

fn run_url_for(
    details_base_url: Option<&str>,
    run_id: Option<database::types::RunId>,
) -> Option<String> {
    let base = details_base_url?.trim_end_matches('/');
    let id = *run_id?;
    Some(format!("{base}/runs/{id}"))
}

fn telegram_job_list(label: &str, names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let mut listed = String::new();
    let mut listed_chars: usize = 0;
    let mut listed_count: usize = 0;
    for name in names {
        let separator = if listed_count == 0 { "" } else { ", " };
        let added = separator.len() + name.chars().count();
        if listed_chars + added > TELEGRAM_JOBS_CHARS_MAX {
            break;
        }
        listed.push_str(separator);
        listed.push_str(name);
        listed_chars += added;
        listed_count += 1;
    }
    let unlisted = names.len() - listed_count;
    let more = if unlisted == 0 { String::new() } else { format!(" and {unlisted} more") };
    Some(format!("{label}: <code>{}</code>{more}", escape_html(&listed)))
}

#[must_use]
pub fn format_telegram_html(
    payload: &features::notifications::DeliveryPayload,
    details_base_url: Option<&str>,
) -> String {
    let title = if payload.is_test() {
        format!("Garimpo Test Alert · {}", payload.project_slug)
    } else {
        match payload.event {
            features::notifications::NotificationEvent::RunFailed => {
                format!("Run Failed · {}", payload.project_slug)
            },
            features::notifications::NotificationEvent::RunRecovered => {
                format!("Run Recovered · {}", payload.project_slug)
            },
            features::notifications::NotificationEvent::FuzzCrash => {
                format!("Fuzz Crash · {}", payload.project_slug)
            },
        }
    };
    let branch = payload.ref_name.strip_prefix("refs/heads/").unwrap_or(&payload.ref_name);
    let mut lines = vec![
        format!("<b>{}</b>", escape_html(&title)),
        format!(
            "Repo: <code>{}</code> · Branch: <code>{}</code>",
            escape_html(&payload.repository),
            escape_html(branch),
        ),
        format!(
            "Trigger: <code>{}</code> · Actor: <code>{}</code>",
            escape_html(&payload.trigger_event),
            escape_html(&payload.actor),
        ),
    ];
    lines.extend(telegram_job_list("Crashed jobs", &payload.crashed_jobs));
    lines.extend(telegram_job_list("Failed jobs", &payload.failed_jobs));
    if let Some(run_id) = payload.run_id
        && let Some(url) = run_url_for(details_base_url, payload.run_id)
    {
        lines.push(format!("<a href=\"{}\">View run #{}</a>", escape_html(&url), *run_id));
    }
    lines.join("\n")
}

#[must_use]
pub fn encode_webhook_json(
    payload: &features::notifications::DeliveryPayload,
    details_base_url: Option<&str>,
) -> Vec<u8> {
    let run_url = run_url_for(details_base_url, payload.run_id);
    serde_json::json!({
        "event": payload.event.as_str(),
        "test": payload.is_test(),
        "project_slug": payload.project_slug,
        "repository": payload.repository,
        "run_id": payload.run_id.map(|run_id| *run_id),
        "run_url": run_url,
        "ref_name": payload.ref_name,
        "head_sha": payload.head_sha,
        "trigger_event": payload.trigger_event,
        "actor": payload.actor,
        "failed_jobs": payload.failed_jobs,
        "crashed_jobs": payload.crashed_jobs,
    })
    .to_string()
    .into_bytes()
}

fn machines_url_for(details_base_url: Option<&str>) -> Option<String> {
    let base = details_base_url?.trim_end_matches('/');
    Some(format!("{base}/machines"))
}

fn format_free_disk_mib(mib: i64) -> String {
    assert!(mib >= 0, "disk_free_mib must be non-negative");
    if mib >= 1024 {
        let whole_gib = mib / 1024;
        let tenths = ((mib % 1024) * 10) / 1024;
        format!("{whole_gib}.{tenths} GiB")
    } else {
        format!("{mib} MiB")
    }
}

#[must_use]
pub fn format_worker_gate_telegram_html(
    alert: &features::notifications::DeliverWorkerGateAlert,
    details_base_url: Option<&str>,
) -> String {
    let mut lines = vec![
        format!("<b>Worker Gated (Disk) · {}</b>", escape_html(&alert.worker_name)),
        format!("Reason: <code>{}</code>", escape_html(&alert.gate_reason)),
        format!(
            "Gated since: <code>{}</code> · Free disk: <code>{}</code>",
            escape_html(&alert.gated_since_rfc3339),
            escape_html(&format_free_disk_mib(alert.disk_free_mib)),
        ),
    ];
    if let Some(url) = machines_url_for(details_base_url) {
        lines.push(format!("<a href=\"{}\">View machines</a>", escape_html(&url)));
    }
    lines.join("\n")
}

#[must_use]
pub fn encode_worker_gate_webhook_json(
    alert: &features::notifications::DeliverWorkerGateAlert,
    details_base_url: Option<&str>,
) -> Vec<u8> {
    serde_json::json!({
        "event": "worker_disk_gated",
        "worker_id": alert.worker_id,
        "worker_name": alert.worker_name,
        "gate_kind": "disk",
        "gate_reason": alert.gate_reason,
        "gated_since": alert.gated_since_rfc3339,
        "disk_free_mib": alert.disk_free_mib,
        "machines_url": machines_url_for(details_base_url),
    })
    .to_string()
    .into_bytes()
}

async fn send_request(
    tls: &std::sync::Arc<rustls::ClientConfig>,
    destination: Destination,
    extra_headers: &[(&'static str, String)],
    body: Vec<u8>,
) -> Result<http::Response<hyper::body::Incoming>, String> {
    let mut builder = http::Request::builder()
        .method(http::Method::POST)
        .uri(destination.path_and_query)
        .header(http::header::HOST, destination.host_header)
        .header(http::header::USER_AGENT, USER_AGENT)
        .header(http::header::CONTENT_TYPE, "application/json");
    for (name, value) in extra_headers {
        builder = builder.header(*name, value);
    }
    let request = builder
        .body(http_body_util::Full::new(bytes::Bytes::from(body)))
        .map_err(|error| format!("failed to build HTTP request: {error}"))?;
    let tcp = tokio::net::TcpStream::connect(destination.addr)
        .await
        .map_err(|error| format!("connection failed: {error}"))?;
    let Some(tls_name) = destination.tls_name else {
        return exchange(hyper_util::rt::TokioIo::new(tcp), request).await;
    };
    let tls_stream = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(tls))
        .connect(tls_name, tcp)
        .await
        .map_err(|error| format!("TLS handshake failed: {error}"))?;
    exchange(hyper_util::rt::TokioIo::new(tls_stream), request).await
}

async fn exchange(
    io: impl hyper::rt::Read + hyper::rt::Write + Send + Unpin + 'static,
    request: http::Request<http_body_util::Full<bytes::Bytes>>,
) -> Result<http::Response<hyper::body::Incoming>, String> {
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .map_err(|error| format!("HTTP handshake failed: {error}"))?;
    tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "notification connection ended");
        }
    });
    sender.send_request(request).await.map_err(|error| format!("HTTP request failed: {error}"))
}

async fn read_body(mut body: hyper::body::Incoming, collected: &mut Vec<u8>) {
    while collected.len() < RESPONSE_BODY_MAX_BYTES {
        let frame = match body.frame().await {
            Some(Ok(frame)) => frame,
            Some(Err(error)) => {
                tracing::debug!(%error, "notification response body ended early");
                return;
            },
            None => return,
        };
        if let Some(chunk) = frame.data_ref() {
            let remaining = RESPONSE_BODY_MAX_BYTES - collected.len();
            collected.extend_from_slice(&chunk[..remaining.min(chunk.len())]);
        }
    }
}

fn load_tls_config(ca_cert_file: Option<&std::path::Path>) -> Result<rustls::ClientConfig, String> {
    let pem_bytes = if let Some(path) = ca_cert_file {
        read_ca_file(path)?
    } else {
        let mut loaded = None;
        for candidate in CA_BUNDLE_CANDIDATES {
            let path = std::path::Path::new(candidate);
            if path.is_file() {
                loaded = Some(read_ca_file(path)?);
                break;
            }
        }
        loaded.ok_or_else(|| "no CA certificate bundle found; set SSL_CERT_FILE".to_owned())?
    };
    let mut roots = rustls::RootCertStore::empty();
    let mut added: usize = 0;
    for parsed in rustls_pki_types::CertificateDer::pem_slice_iter(&pem_bytes) {
        let cert =
            parsed.map_err(|error| format!("failed to parse CA certificate PEM: {error}"))?;
        roots.add(cert).map_err(|error| format!("invalid CA certificate: {error}"))?;
        added += 1;
    }
    if added == 0 {
        return Err("CA certificate bundle contained zero certificates".to_owned());
    }
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("TLS protocol setup: {error}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(config)
}

fn read_ca_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("cannot read CA bundle {}: {error}", path.display()))?;
    if metadata.len() > u64::try_from(CA_CERT_PEM_BYTES_MAX).unwrap_or(u64::MAX) {
        return Err(format!("CA bundle {} exceeds size limit", path.display()));
    }
    std::fs::read(path)
        .map_err(|error| format!("cannot read CA bundle {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    fn sample_payload() -> features::notifications::DeliveryPayload {
        features::notifications::DeliveryPayload {
            event: features::notifications::NotificationEvent::RunFailed,
            project_slug: "garimpo".to_owned(),
            repository: "lorenzolfm/garimpo".to_owned(),
            run_id: Some(database::types::RunId::try_from(42_i64).unwrap()),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "abcdef0123456789abcdef0123456789abcdef01".to_owned(),
            trigger_event: "push".to_owned(),
            actor: "lorenzo".to_owned(),
            failed_jobs: vec!["clippy".to_owned(), "webCheck".to_owned()],
            crashed_jobs: Vec::new(),
        }
    }

    fn status(code: u16) -> database::types::notifications::DeliveryHttpStatus {
        database::types::notifications::DeliveryHttpStatus::try_from(code).unwrap()
    }

    async fn deliver_webhook_to(addr: &str) -> features::notifications::DeliveryResult {
        let base: crate::github::ApiBaseUrl = "http://127.0.0.1:9".parse().unwrap();
        let client = crate::notifications::Client::for_tests(base, None);
        let target = features::notifications::DeliveryTarget::Webhook {
            url: zeroize::Zeroizing::new(addr.to_owned()),
            signing_secret: None,
        };
        features::notifications::NotificationSender::deliver(&client, &target, &sample_payload())
            .await
    }

    async fn spawn_mock_server(
        response_status: &'static str,
        response_body: &'static str,
    ) -> (std::net::SocketAddr, tokio::sync::oneshot::Receiver<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0_u8; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
            let _ = tx.send(raw);
            let reply = format!(
                "HTTP/1.1 {response_status}\r\n\
                 Content-Type: application/json\r\n\
                 Content-Length: {}\r\n\
                 Connection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
        });
        (addr, rx)
    }

    #[tokio::test]
    async fn telegram_delivery_posts_html_message_to_send_message_endpoint() {
        let (addr, rx) =
            spawn_mock_server("200 OK", r#"{"ok":true,"result":{"message_id":7}}"#).await;
        let base: crate::github::ApiBaseUrl = format!("http://{addr}").parse().unwrap();
        let client = crate::notifications::Client::for_tests(
            base,
            Some("https://ci.example.com".to_owned()),
        );
        let target = features::notifications::DeliveryTarget::Telegram {
            bot_token: zeroize::Zeroizing::new(
                "123456:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw".to_owned(),
            ),
            chat_id: database::types::notifications::TelegramChatId::parse("-1001234567890")
                .unwrap(),
        };
        let result = features::notifications::NotificationSender::deliver(
            &client,
            &target,
            &sample_payload(),
        )
        .await;
        assert_eq!(
            result,
            features::notifications::DeliveryResult::Succeeded { http_status: status(200) }
        );
        let raw_request = rx.await.unwrap();
        assert!(
            raw_request.starts_with(
                "POST /bot123456:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw/sendMessage HTTP/1.1"
            ),
            "{raw_request}"
        );
        assert!(raw_request.contains(r#""chat_id":"-1001234567890""#), "{raw_request}");
        assert!(raw_request.contains("Run Failed"), "{raw_request}");
        assert!(raw_request.contains("https://ci.example.com/runs/42"), "{raw_request}");
    }

    #[tokio::test]
    async fn webhook_delivery_signs_json_body_with_hmac_sha256_and_classifies_5xx_transient() {
        let (addr, rx) = spawn_mock_server("503 Service Unavailable", "upstream busy").await;
        let base: crate::github::ApiBaseUrl = format!("http://{addr}").parse().unwrap();
        let client = crate::notifications::Client::for_tests(base, None);
        let secret = b"super-secret-signing-key";
        let payload = sample_payload();
        let expected_body = crate::notifications::encode_webhook_json(&payload, None);
        let expected_sig = crate::notifications::sign_hmac_sha256_hex(secret, &expected_body);
        let target = features::notifications::DeliveryTarget::Webhook {
            url: zeroize::Zeroizing::new(format!("http://{addr}/alerts")),
            signing_secret: Some(zeroize::Zeroizing::new(secret.to_vec())),
        };
        let result =
            features::notifications::NotificationSender::deliver(&client, &target, &payload).await;
        assert_eq!(
            result,
            features::notifications::DeliveryResult::TransientFailure {
                http_status: Some(status(503)),
                message: "HTTP 503: upstream busy".to_owned(),
            }
        );
        let raw_request = rx.await.unwrap();
        assert!(
            raw_request
                .to_ascii_lowercase()
                .contains(&format!("x-garimpo-signature-256: sha256={expected_sig}")),
            "{raw_request}"
        );
        assert!(
            raw_request.to_ascii_lowercase().contains("x-garimpo-event: run_failed"),
            "{raw_request}"
        );
    }
    #[tokio::test]
    async fn an_unresolved_host_is_retried_and_a_forbidden_or_invalid_one_is_not() {
        assert_eq!(
            deliver_webhook_to("https://garimpo.invalid/hook").await,
            features::notifications::DeliveryResult::TransientFailure {
                http_status: None,
                message: "DNS resolution failed".to_owned(),
            }
        );
        for refused in ["https://10.0.0.1/hook", "https://2130706433/hook", "https://a.b/<x>"] {
            let result = deliver_webhook_to(refused).await;
            assert!(
                matches!(
                    result,
                    features::notifications::DeliveryResult::PermanentFailure {
                        http_status: None,
                        ..
                    }
                ),
                "{refused}: {result:?}"
            );
        }
    }

    #[tokio::test]
    async fn an_accepted_delivery_succeeds_though_its_body_stalls() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0_u8; 8192];
            let read = socket.read(&mut buf).await.unwrap();
            assert!(read > 0);
            socket
                .write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 10\r\n\r\npart")
                .await
                .unwrap();
            let closed = socket.read(&mut buf).await.unwrap();
            assert_eq!(closed, 0);
        });
        assert_eq!(
            deliver_webhook_to(&format!("http://{addr}/hook")).await,
            features::notifications::DeliveryResult::Succeeded { http_status: status(202) }
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_status_past_599_is_a_failure_and_not_a_panic() {
        let (addr, _request) = spawn_mock_server("799 Odd", "").await;
        assert_eq!(
            deliver_webhook_to(&format!("http://{addr}/hook")).await,
            features::notifications::DeliveryResult::TransientFailure {
                http_status: Some(status(799)),
                message: "HTTP 799".to_owned(),
            }
        );
    }

    #[test]
    fn a_telegram_message_fits_its_limit_whatever_fails() {
        let names: Vec<String> = (0..512).map(|index| format!("{index:0>128}")).collect();
        let payload = features::notifications::DeliveryPayload {
            ref_name: format!("refs/heads/{}", "r".repeat(244)),
            failed_jobs: names.clone(),
            crashed_jobs: names,
            ..sample_payload()
        };
        let text =
            crate::notifications::format_telegram_html(&payload, Some("https://ci.example.com"));
        assert!(text.chars().count() <= crate::notifications::TELEGRAM_TEXT_CHARS_MAX);
        assert_eq!(text.matches(" and 505 more").count(), 2, "{text}");
        assert!(text.ends_with("View run #42</a>"), "{text}");
    }

    #[test]
    fn worker_gate_alert_formats_telegram_html_and_webhook_json() {
        let message = features::notifications::DeliverWorkerGateAlert {
            channel_id: 7,
            worker_id: 11,
            worker_name: "macbook-<pro>".to_owned(),
            gate_reason: "root disk at 85%, limit 85%".to_owned(),
            gated_since_rfc3339: "2026-12-21T14:00:00Z".to_owned(),
            disk_free_mib: 68_000,
        };
        let html = crate::notifications::format_worker_gate_telegram_html(
            &message,
            Some("https://ci.example.com"),
        );
        assert!(html.contains("macbook-&lt;pro&gt;"), "{html}");
        assert!(html.contains("root disk at 85%, limit 85%"), "{html}");
        assert!(html.contains("66.4 GiB"), "{html}");
        assert!(html.contains("https://ci.example.com/machines"), "{html}");

        let body = crate::notifications::encode_worker_gate_webhook_json(
            &message,
            Some("https://ci.example.com"),
        );
        let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(parsed["event"], serde_json::json!("worker_disk_gated"));
        assert_eq!(parsed["worker_name"], serde_json::json!("macbook-<pro>"));
        assert_eq!(parsed["gate_kind"], serde_json::json!("disk"));
        assert_eq!(parsed["gate_reason"], serde_json::json!("root disk at 85%, limit 85%"));
        assert_eq!(parsed["disk_free_mib"], serde_json::json!(68_000));
        assert_eq!(parsed["machines_url"], serde_json::json!("https://ci.example.com/machines"));
    }

    #[test]
    fn classify_delivery_result_extracts_retry_only_for_transient_failures() {
        let (succeeded_outcome, succeeded_retry) = crate::notifications::classify_delivery_result(
            features::notifications::DeliveryResult::Succeeded { http_status: status(204) },
        );
        assert_eq!(
            succeeded_outcome,
            database::queries::notifications::DeliveryOutcome::Succeeded {
                http_status: status(204),
            }
        );
        assert_eq!(succeeded_retry, None);

        let (permanent_outcome, permanent_retry) = crate::notifications::classify_delivery_result(
            features::notifications::DeliveryResult::PermanentFailure {
                http_status: Some(status(400)),
                message: "HTTP 400: bad payload".to_owned(),
            },
        );
        assert_eq!(
            permanent_outcome,
            database::queries::notifications::DeliveryOutcome::Failed {
                http_status: Some(status(400)),
                error: "HTTP 400: bad payload".to_owned(),
            }
        );
        assert_eq!(permanent_retry, None);

        let (transient_outcome, transient_retry) = crate::notifications::classify_delivery_result(
            features::notifications::DeliveryResult::TransientFailure {
                http_status: Some(status(503)),
                message: "HTTP 503: upstream busy".to_owned(),
            },
        );
        assert_eq!(
            transient_outcome,
            database::queries::notifications::DeliveryOutcome::Failed {
                http_status: Some(status(503)),
                error: "HTTP 503: upstream busy".to_owned(),
            }
        );
        assert_eq!(transient_retry.as_deref(), Some("HTTP 503: upstream busy"));

        let (timeout_outcome, timeout_retry) = crate::notifications::classify_delivery_result(
            features::notifications::DeliveryResult::TransientFailure {
                http_status: None,
                message: "delivery timed out after 5s".to_owned(),
            },
        );
        assert_eq!(
            timeout_outcome,
            database::queries::notifications::DeliveryOutcome::Failed {
                http_status: None,
                error: "delivery timed out after 5s".to_owned(),
            }
        );
        assert_eq!(timeout_retry.as_deref(), Some("delivery timed out after 5s"));
    }

    #[test]
    fn delivery_kind_log_messages_match_delivery_kind() {
        assert_eq!(
            crate::notifications::DeliveryKind::RunNotification.invalid_channel_message(),
            "dropping notification with invalid channel_id"
        );
        assert_eq!(
            crate::notifications::DeliveryKind::WorkerGateAlert.invalid_channel_message(),
            "dropping worker gate alert with invalid channel_id"
        );
        assert_eq!(
            crate::notifications::DeliveryKind::RunNotification.channel_deleted_message(),
            "channel deleted before delivery status could be recorded"
        );
        assert_eq!(
            crate::notifications::DeliveryKind::WorkerGateAlert.channel_deleted_message(),
            "channel deleted before worker gate alert delivery status could be recorded"
        );
    }
}
