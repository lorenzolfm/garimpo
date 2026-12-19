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

const _: () =
    assert!(DELIVERY_TIMEOUT.as_millis() < database::queries::outbox::HANDLING_MAX.as_millis());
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

    async fn resolve_and_validate_webhook(
        &self,
        url: &str,
    ) -> Result<
        (features::notifications::ParsedWebhookUrl, std::net::SocketAddr),
        features::notifications::NotificationValidationError,
    > {
        let parsed = features::notifications::parse_webhook_url(url)?;
        let addrs = tokio::time::timeout(
            DELIVERY_TIMEOUT,
            tokio::net::lookup_host((parsed.host.as_str(), parsed.port)),
        )
        .await
        .map_err(|_| {
            features::notifications::NotificationValidationError::InvalidUrl(
                "DNS resolution timed out",
            )
        })?
        .map_err(|_| {
            features::notifications::NotificationValidationError::InvalidUrl(
                "DNS resolution failed",
            )
        })?;
        let mut first = None;
        for addr in addrs {
            if features::notifications::is_forbidden_ip(addr.ip()) {
                return Err(
                    features::notifications::NotificationValidationError::ForbiddenAddress(
                        "resolved IP address is in a blocked private, loopback, or metadata range",
                    ),
                );
            }
            if first.is_none() {
                first = Some(addr);
            }
        }
        let Some(selected) = first else {
            return Err(features::notifications::NotificationValidationError::InvalidUrl(
                "hostname did not resolve to any IP address",
            ));
        };
        Ok((parsed, selected))
    }

    async fn send_telegram(
        &self,
        bot_token: &str,
        chat_id: &database::types::notifications::TelegramChatId,
        payload: &features::notifications::DeliveryPayload,
    ) -> features::notifications::DeliveryResult {
        let text = format_telegram_html(payload, self.details_base_url.as_deref());
        let body = match serde_json::to_vec(&serde_json::json!({
            "chat_id": chat_id.as_str(),
            "text": text,
            "parse_mode": "HTML",
            "disable_web_page_preview": true,
        })) {
            Ok(bytes) => bytes,
            Err(error) => {
                return features::notifications::DeliveryResult::PermanentFailure {
                    http_status: None,
                    message: format!("failed to encode Telegram payload: {error}"),
                };
            },
        };
        let path = format!("/bot{bot_token}/sendMessage");
        let full_path = path;
        let connect_authority = self.telegram_api_base.connect_authority();
        let host_header = self.telegram_api_base.host_header().to_owned();
        let is_https = self.telegram_api_base.is_https();
        let resolved = match tokio::time::timeout(
            DELIVERY_TIMEOUT,
            tokio::net::lookup_host(connect_authority.as_str()),
        )
        .await
        {
            Ok(Ok(mut addrs)) => match addrs.next() {
                Some(addr) => addr,
                None => {
                    return features::notifications::DeliveryResult::TransientFailure {
                        http_status: None,
                        message: "Telegram API DNS returned no addresses".to_owned(),
                    };
                },
            },
            Ok(Err(error)) => {
                return features::notifications::DeliveryResult::TransientFailure {
                    http_status: None,
                    message: format!("Telegram API DNS lookup failed: {error}"),
                };
            },
            Err(_) => {
                return features::notifications::DeliveryResult::TransientFailure {
                    http_status: None,
                    message: "Telegram API DNS lookup timed out".to_owned(),
                };
            },
        };
        let server_host = connect_authority
            .rsplit_once(':')
            .map_or(connect_authority.as_str(), |(host, _)| host)
            .trim_start_matches('[')
            .trim_end_matches(']');
        let response = post_json(
            &self.tls,
            resolved,
            is_https,
            server_host,
            &host_header,
            &full_path,
            &[],
            body,
        )
        .await;
        match response {
            Ok((status, response_bytes)) => {
                if (200..300).contains(&status) {
                    if let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&response_bytes)
                        && parsed.get("ok").and_then(serde_json::Value::as_bool) == Some(false)
                    {
                        let description = parsed
                            .get("description")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Telegram API returned ok=false");
                        return features::notifications::DeliveryResult::PermanentFailure {
                            http_status: Some(status),
                            message: format!("Telegram rejected message: {description}"),
                        };
                    }
                    features::notifications::DeliveryResult::Succeeded { http_status: status }
                } else {
                    classify_http_failure(status, &response_bytes)
                }
            },
            Err(message) => features::notifications::DeliveryResult::TransientFailure {
                http_status: None,
                message,
            },
        }
    }

    async fn send_webhook(
        &self,
        url: &str,
        signing_secret: Option<&[u8]>,
        payload: &features::notifications::DeliveryPayload,
    ) -> features::notifications::DeliveryResult {
        let body = match encode_webhook_json(payload, self.details_base_url.as_deref()) {
            Ok(bytes) => bytes,
            Err(error) => {
                return features::notifications::DeliveryResult::PermanentFailure {
                    http_status: None,
                    message: format!("failed to encode webhook payload: {error}"),
                };
            },
        };
        let mut extra_headers =
            vec![("x-garimpo-event".to_owned(), payload.event.as_str().to_owned())];
        if let Some(secret) = signing_secret {
            let signature = sign_hmac_sha256_hex(secret, &body);
            extra_headers
                .push(("x-garimpo-signature-256".to_owned(), format!("sha256={signature}")));
        }

        #[cfg(test)]
        if self.allow_insecure_http_for_tests
            && let Some(rest) = url.strip_prefix("http://")
        {
            let (authority, path) = match rest.find(['/', '?']) {
                Some(idx) => {
                    let (auth, tail) = rest.split_at(idx);
                    (auth, if tail.starts_with('/') { tail.to_owned() } else { format!("/{tail}") })
                },
                None => (rest, "/".to_owned()),
            };
            let addr: std::net::SocketAddr = match authority.parse() {
                Ok(addr) => addr,
                Err(error) => {
                    return features::notifications::DeliveryResult::PermanentFailure {
                        http_status: None,
                        message: format!("invalid test webhook authority: {error}"),
                    };
                },
            };
            return match post_json(
                &self.tls,
                addr,
                false,
                authority,
                authority,
                &path,
                &extra_headers,
                body,
            )
            .await
            {
                Ok((status, _bytes)) if (200..300).contains(&status) => {
                    features::notifications::DeliveryResult::Succeeded { http_status: status }
                },
                Ok((status, bytes)) => classify_http_failure(status, &bytes),
                Err(message) => features::notifications::DeliveryResult::TransientFailure {
                    http_status: None,
                    message,
                },
            };
        }

        let (parsed, addr) = match self.resolve_and_validate_webhook(url).await {
            Ok(resolved) => resolved,
            Err(error) => {
                return features::notifications::DeliveryResult::PermanentFailure {
                    http_status: None,
                    message: error.to_string(),
                };
            },
        };
        match post_json(
            &self.tls,
            addr,
            true,
            &parsed.host,
            &parsed.host_header,
            &parsed.path_and_query,
            &extra_headers,
            body,
        )
        .await
        {
            Ok((status, _bytes)) if (200..300).contains(&status) => {
                features::notifications::DeliveryResult::Succeeded { http_status: status }
            },
            Ok((status, bytes)) => classify_http_failure(status, &bytes),
            Err(message) => features::notifications::DeliveryResult::TransientFailure {
                http_status: None,
                message,
            },
        }
    }
}

impl features::notifications::NotificationSender for Client {
    fn validate_webhook_target<'a>(
        &'a self,
        url: &'a str,
    ) -> std::pin::Pin<
        Box<
            dyn Future<Output = Result<(), features::notifications::NotificationValidationError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let resolved = self.resolve_and_validate_webhook(url).await?;
            drop(resolved);
            Ok(())
        })
    }

    fn deliver<'a>(
        &'a self,
        target: &'a features::notifications::DeliveryTarget,
        payload: &'a features::notifications::DeliveryPayload,
    ) -> features::notifications::BoxFuture<'a, features::notifications::DeliveryResult> {
        Box::pin(async move {
            match target {
                features::notifications::DeliveryTarget::Telegram { bot_token, chat_id } => {
                    self.send_telegram(bot_token, chat_id, payload).await
                },
                features::notifications::DeliveryTarget::Webhook { url, signing_secret } => {
                    self.send_webhook(url, signing_secret.as_deref().map(Vec::as_slice), payload)
                        .await
                },
            }
        })
    }
}

impl crate::outbox::Outside for features::notifications::DeliverNotification {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        tracing::Span::current().record("run_id", message.run_id);
        let (Some(cipher), Some(client)) = (context.cipher, context.notifications) else {
            tracing::warn!(
                outbox_id = *id,
                channel_id = message.channel_id,
                run_id = message.run_id,
                "skipping notification delivery because notifications client is not configured"
            );
            return Ok(());
        };
        let Ok(channel_id) = database::types::NotificationChannelId::try_from(message.channel_id)
        else {
            return Ok(());
        };
        let Ok(run_id) = database::types::RunId::try_from(message.run_id) else {
            return Ok(());
        };
        let pool = context.database.pool();
        let loaded = pool
            .read(async move |connection| {
                let channel =
                    database::queries::notifications::get_stored_notification_channel_by_id(
                        connection, channel_id,
                    )
                    .await?;
                let database::queries::notifications::GetStoredNotificationChannelOutcome::Found(
                    channel,
                ) = channel
                else {
                    return Ok(None);
                };
                if !channel.meta.enabled {
                    return Ok(None);
                }
                let run_ctx = database::queries::notifications::load_run_notification_context(
                    connection, run_id,
                )
                .await?;
                match run_ctx {
                    database::queries::notifications::RunNotificationContextOutcome::Found(ctx) => {
                        Ok(Some((channel, ctx)))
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
        let target = features::notifications::decrypt_delivery_target(&cipher, &channel)?;
        let payload = features::notifications::DeliveryPayload {
            event: message.event,
            is_test: false,
            project_slug: run_ctx.project_slug.as_str().to_owned(),
            repository: format!(
                "{}/{}",
                run_ctx.github_owner.as_str(),
                run_ctx.github_repo.as_str()
            ),
            run_id: Some(*run_ctx.run_id),
            ref_name: run_ctx.ref_name.as_str().to_owned(),
            head_sha: run_ctx.head_sha.as_str().to_owned(),
            trigger_event: run_ctx.trigger_event.as_str().to_owned(),
            actor: run_ctx.actor.as_str().to_owned(),
            failed_jobs: run_ctx.failed_jobs,
            crashed_jobs: run_ctx.crashed_jobs,
        };
        let result =
            features::notifications::NotificationSender::deliver(&*client, &target, &payload).await;
        let (status, http_status, error_message, retry_error) = match result {
            features::notifications::DeliveryResult::Succeeded { http_status } => (
                database::types::notifications::NotificationDeliveryStatus::Succeeded,
                i16::try_from(http_status).ok(),
                None,
                None,
            ),
            features::notifications::DeliveryResult::PermanentFailure { http_status, message } => (
                database::types::notifications::NotificationDeliveryStatus::Failed,
                http_status.and_then(|code| i16::try_from(code).ok()),
                Some(message),
                None,
            ),
            features::notifications::DeliveryResult::TransientFailure { http_status, message } => (
                database::types::notifications::NotificationDeliveryStatus::Failed,
                http_status.and_then(|code| i16::try_from(code).ok()),
                Some(message.clone()),
                Some(message),
            ),
        };
        let recorded = pool
            .write(async move |connection| {
                database::queries::notifications::record_notification_delivery(
                    connection,
                    channel_id,
                    status,
                    http_status,
                    error_message.as_deref(),
                )
                .await
            })
            .await?;
        match recorded {
            database::queries::notifications::RecordNotificationDeliveryOutcome::Recorded => {},
            database::queries::notifications::RecordNotificationDeliveryOutcome::NotFound => {
                tracing::debug!(
                    channel_id = *channel_id,
                    "channel deleted before delivery status could be recorded"
                );
            },
        }
        if let Some(error) = retry_error {
            return Err(error.into());
        }
        Ok(())
    }
}

fn classify_http_failure(status: u16, body: &[u8]) -> features::notifications::DeliveryResult {
    let snippet = sanitize_snippet(body);
    let message = if snippet.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {snippet}")
    };
    if status == 429 || status >= 500 {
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

fn run_url_for(details_base_url: Option<&str>, run_id: Option<i64>) -> Option<String> {
    let base = details_base_url?.trim_end_matches('/');
    let id = run_id?;
    Some(format!("{base}/runs/{id}"))
}

#[must_use]
pub fn format_telegram_html(
    payload: &features::notifications::DeliveryPayload,
    details_base_url: Option<&str>,
) -> String {
    let title = if payload.is_test {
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
    if !payload.crashed_jobs.is_empty() {
        let joined = payload.crashed_jobs.join(", ");
        lines.push(format!("Crashed jobs: <code>{}</code>", escape_html(&joined)));
    }
    if !payload.failed_jobs.is_empty() {
        let joined = payload.failed_jobs.join(", ");
        lines.push(format!("Failed jobs: <code>{}</code>", escape_html(&joined)));
    }
    if let Some(url) = run_url_for(details_base_url, payload.run_id) {
        lines.push(format!(
            "<a href=\"{}\">View run #{}</a>",
            escape_html(&url),
            payload.run_id.unwrap_or(0)
        ));
    }
    lines.join("\n")
}

pub fn encode_webhook_json(
    payload: &features::notifications::DeliveryPayload,
    details_base_url: Option<&str>,
) -> Result<Vec<u8>, serde_json::Error> {
    let run_url = run_url_for(details_base_url, payload.run_id);
    serde_json::to_vec(&serde_json::json!({
        "event": payload.event.as_str(),
        "test": payload.is_test,
        "project_slug": payload.project_slug,
        "repository": payload.repository,
        "run_id": payload.run_id,
        "run_url": run_url,
        "ref_name": payload.ref_name,
        "head_sha": payload.head_sha,
        "trigger_event": payload.trigger_event,
        "actor": payload.actor,
        "failed_jobs": payload.failed_jobs,
        "crashed_jobs": payload.crashed_jobs,
    }))
}

async fn post_json(
    tls: &std::sync::Arc<rustls::ClientConfig>,
    addr: std::net::SocketAddr,
    use_tls: bool,
    server_host: &str,
    host_header: &str,
    path_and_query: &str,
    extra_headers: &[(String, String)],
    body: Vec<u8>,
) -> Result<(u16, Vec<u8>), String> {
    tokio::time::timeout(DELIVERY_TIMEOUT, async move {
        let tcp = tokio::net::TcpStream::connect(addr)
            .await
            .map_err(|error| format!("connection failed: {error}"))?;
        let mut builder = http::Request::builder()
            .method(http::Method::POST)
            .uri(path_and_query)
            .header(http::header::HOST, host_header)
            .header(http::header::USER_AGENT, USER_AGENT)
            .header(http::header::CONTENT_TYPE, "application/json");
        for (name, value) in extra_headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let request = builder
            .body(http_body_util::Full::new(bytes::Bytes::from(body)))
            .map_err(|error| format!("failed to build HTTP request: {error}"))?;

        let response = if use_tls {
            let server_name = rustls_pki_types::ServerName::try_from(server_host.to_owned())
                .map_err(|_| "invalid TLS server name".to_owned())?;
            let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(tls));
            let tls_stream = connector
                .connect(server_name, tcp)
                .await
                .map_err(|error| format!("TLS handshake failed: {error}"))?;
            let io = hyper_util::rt::TokioIo::new(tls_stream);
            let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|error| format!("HTTP handshake failed: {error}"))?;
            tokio::spawn(async move {
                if let Err(error) = connection.await {
                    tracing::debug!(%error, "notification TLS connection ended");
                }
            });
            sender
                .send_request(request)
                .await
                .map_err(|error| format!("HTTP request failed: {error}"))?
        } else {
            let io = hyper_util::rt::TokioIo::new(tcp);
            let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|error| format!("HTTP handshake failed: {error}"))?;
            tokio::spawn(async move {
                if let Err(error) = connection.await {
                    tracing::debug!(%error, "notification HTTP connection ended");
                }
            });
            sender
                .send_request(request)
                .await
                .map_err(|error| format!("HTTP request failed: {error}"))?
        };
        let status = response.status().as_u16();
        let mut body_stream = response.into_body();
        let mut collected = Vec::new();
        while let Some(frame_result) = body_stream.frame().await {
            let frame =
                frame_result.map_err(|error| format!("reading response failed: {error}"))?;
            if let Some(chunk) = frame.data_ref() {
                let remaining = RESPONSE_BODY_MAX_BYTES.saturating_sub(collected.len());
                if remaining == 0 {
                    break;
                }
                let take = remaining.min(chunk.len());
                collected.extend_from_slice(&chunk[..take]);
            }
        }
        Ok((status, collected))
    })
    .await
    .map_err(|_| format!("delivery timed out after {}s", DELIVERY_TIMEOUT.as_secs()))?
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
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("TLS protocol setup: {error}"))?
        .with_root_certificates(roots)
        .with_no_client_auth()
        .pipe(Ok)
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

trait Pipe: Sized {
    fn pipe<T>(self, transform: impl FnOnce(Self) -> T) -> T {
        transform(self)
    }
}

impl<T> Pipe for T {}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    fn sample_payload() -> features::notifications::DeliveryPayload {
        features::notifications::DeliveryPayload {
            event: features::notifications::NotificationEvent::RunFailed,
            is_test: false,
            project_slug: "garimpo".to_owned(),
            repository: "lorenzolfm/garimpo".to_owned(),
            run_id: Some(42),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "abcdef0123456789abcdef0123456789abcdef01".to_owned(),
            trigger_event: "push".to_owned(),
            actor: "lorenzo".to_owned(),
            failed_jobs: vec!["clippy".to_owned(), "webCheck".to_owned()],
            crashed_jobs: Vec::new(),
        }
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
        assert_eq!(result, features::notifications::DeliveryResult::Succeeded { http_status: 200 });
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
        let expected_body = crate::notifications::encode_webhook_json(&payload, None).unwrap();
        let expected_sig = crate::notifications::sign_hmac_sha256_hex(secret, &expected_body);
        let target = features::notifications::DeliveryTarget::Webhook {
            url: zeroize::Zeroizing::new(format!("http://{addr}/alerts")),
            signing_secret: Some(zeroize::Zeroizing::new(secret.to_vec())),
        };
        let result =
            features::notifications::NotificationSender::deliver(&client, &target, &payload).await;
        assert!(matches!(
            result,
            features::notifications::DeliveryResult::TransientFailure {
                http_status: Some(503),
                ..
            }
        ));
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
}
