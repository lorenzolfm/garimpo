const PAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
pub(super) const AUDIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(110);
const ACCEPT_PAGE: &str = "text/html,application/xhtml+xml,text/plain;q=0.8,*/*;q=0.1";
const USER_AGENT: &str = "garimpo-integrations";
const HEADER_CHARS_MAX: usize = 1_024;

const HEADERS: [&str; 7] = [
    "cache-control",
    "content-security-policy",
    "content-type",
    "referrer-policy",
    "strict-transport-security",
    "x-content-type-options",
    "x-frame-options",
];

fn transport_failed(
    error: &crate::github::client::TransportError,
) -> features::integrations::Unread {
    match error {
        crate::github::client::TransportError::TooLarge { bytes_max } => {
            super::refused(format!("the page is over {bytes_max} bytes"))
        },
        crate::github::client::TransportError::Timeout { after } => {
            super::failed(format!("the site didn't answer within {} s", after.as_secs()))
        },
        error => {
            tracing::warn!(%error, "an integration's page read failed");
            super::failed("the site can't be reached")
        },
    }
}

fn header(headers: &http::HeaderMap, name: &str) -> Option<String> {
    let value = headers.get(name)?.to_str().ok()?;
    let clean = sentinel::redact::redact(value).text;
    Some(integrations::answer::clipped(&clean, HEADER_CHARS_MAX))
}

fn page_of(content_type: Option<&str>, body: &[u8]) -> Option<integrations::page::Page> {
    if body.is_empty() {
        return None;
    }
    let media = content_type.unwrap_or("text/html").split(';').next().unwrap_or("").trim();
    let text = String::from_utf8_lossy(body);
    match media {
        "text/html" | "application/xhtml+xml" => Some(integrations::page::read(&text)),
        "application/json" | "application/xml" => Some(integrations::page::read_plain(&text)),
        media if media.starts_with("text/") => Some(integrations::page::read_plain(&text)),
        _ => None,
    }
}

impl super::Connector {
    fn transport(
        &self,
        url: &str,
        timeout: std::time::Duration,
        bytes_max: usize,
    ) -> Result<crate::github::client::HttpTransport, features::integrations::Unread> {
        let endpoint = crate::sentinel::http::parse_endpoint(url)
            .map_err(|error| super::failed(error.to_string()))?;
        let mut tls = self.tls.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::github::client::HttpTransport::new_with_tls(endpoint, &mut tls, timeout, bytes_max)
            .map_err(|error| super::failed(error.to_string()))
    }

    pub(super) async fn read_page(
        &self,
        site: &integrations::config::Site,
        path: &str,
    ) -> Result<features::integrations::PageAnswer, features::integrations::Unread> {
        let bytes_max = integrations::page::HTML_BYTES_MAX;
        let transport = self.transport(site.url(), PAGE_TIMEOUT, bytes_max)?;
        let began = tokio::time::Instant::now();
        let response = transport
            .send_for_response(crate::github::client::TransportRequest {
                method: http::Method::GET,
                path_and_query: path,
                auth_header: None,
                accept: ACCEPT_PAGE,
                user_agent: USER_AGENT,
                extra_headers: &[],
                json_body: None,
            })
            .await
            .map_err(|error| transport_failed(&error))?;
        let elapsed_ms = u32::try_from(began.elapsed().as_millis()).unwrap_or(u32::MAX);
        let headers: std::collections::BTreeMap<String, String> = HEADERS
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), header(&response.headers, name)?)))
            .collect();
        let content_type = headers.get("content-type").map(String::as_str);
        let page = page_of(content_type, &response.body);
        Ok(features::integrations::PageAnswer {
            url: format!("{}{path}", site.url()),
            status: response.status.as_u16(),
            location: header(&response.headers, "location"),
            headers,
            elapsed_ms,
            body_bytes: response.body.len(),
            page,
        })
    }

    pub(super) async fn read_audit(
        &self,
        site: &integrations::config::Site,
        audit: &integrations::config::Audit,
        path: &str,
        device: features::integrations::Device,
    ) -> Result<integrations::audit::Report, features::integrations::Unread> {
        let key =
            crate::sentinel::http::Token::read(audit.api_key_file().as_ref()).map_err(|error| {
                tracing::warn!(%error, "the PageSpeed Insights key can't be read");
                super::failed("the PageSpeed Insights key file can't be read")
            })?;
        let endpoint = crate::sentinel::http::parse_endpoint(&self.pagespeed_url)
            .map_err(|error| super::failed(error.to_string()))?;
        let limits = crate::sentinel::http::Limits {
            timeout: AUDIT_TIMEOUT,
            response_bytes_max: integrations::audit::REPORT_BYTES_MAX,
        };
        let client = {
            let mut tls = self.tls.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::sentinel::http::Client::bounded(
                endpoint,
                &mut tls,
                key,
                "application/json",
                limits,
            )
            .map_err(|error| super::failed(error.to_string()))?
        };
        let url = format!("{}{path}", site.url());
        let strategy = match device {
            features::integrations::Device::Mobile => "MOBILE",
            features::integrations::Device::Desktop => "DESKTOP",
        };
        let query = crate::sentinel::http::query(&[
            ("url", &url),
            ("strategy", strategy),
            ("category", "PERFORMANCE"),
            ("category", "ACCESSIBILITY"),
            ("category", "BEST_PRACTICES"),
            ("category", "SEO"),
        ]);
        let asked = format!("/pagespeedonline/v5/runPagespeed?{query}");
        let client = client.with_auth_header("x-goog-api-key");
        let response = client.get(&asked).await.map_err(|error| audit_failed(&error))?;
        integrations::audit::parse(&response.body).map_err(|error| super::failed(error.to_string()))
    }
}

fn audit_failed(error: &crate::sentinel::http::Error) -> features::integrations::Unread {
    tracing::warn!(%error, "a website audit failed");
    match error {
        crate::sentinel::http::Error::Status { status, .. } => match status.as_u16() {
            429 => super::failed("the PageSpeed Insights quota is spent"),
            400 | 401 | 403 => {
                super::failed(format!("PageSpeed Insights answered {status}: check its key"))
            },
            _ => super::failed(format!("PageSpeed Insights answered {status}")),
        },
        _ => super::failed("PageSpeed Insights can't be reached"),
    }
}
