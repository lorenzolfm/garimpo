use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const HEAD_BYTES_MAX: usize = 16 * 1024;
const READ_HEAD_MAX: std::time::Duration = std::time::Duration::from_secs(15);
const RESOLVE_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const CONNECT_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const URL_BYTES_MAX: usize = 8_192;

#[derive(Clone, Debug, Default)]
pub enum Policy {
    #[default]
    Strict,
    AllowTestTargets(std::sync::Arc<Vec<std::net::SocketAddr>>),
}

impl Policy {
    fn is_test_allowed(&self, addr: std::net::SocketAddr) -> bool {
        match self {
            Self::Strict => false,
            Self::AllowTestTargets(allowed) => allowed.contains(&addr),
        }
    }

    fn is_test_allowed_host(&self, host: &str, port: u16) -> bool {
        let Ok(ip) = host.parse::<std::net::IpAddr>() else {
            return false;
        };
        self.is_test_allowed(std::net::SocketAddr::new(ip, port))
    }
}

#[must_use]
pub fn is_forbidden_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_ipv4(mapped);
            }
            let [first, second, ..] = v6.segments();
            let global_unicast = (first & 0xe000) == 0x2000;
            let protocol_assignment = first == 0x2001 && second < 0x0200;
            let documentation =
                (first == 0x2001 && second == 0x0db8) || (first == 0x3fff && second < 0x1000);
            let embeds_ipv4 = first == 0x2002;
            !global_unicast || protocol_assignment || documentation || embeds_ipv4
        },
    }
}

#[must_use]
const fn is_forbidden_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let [a, b, c, _d] = v4.octets();
    a == 0
        || a == 10
        || a == 127
        || (a == 100 && (b & 0xc0) == 64)
        || (a == 169 && b == 254)
        || (a == 172 && (b & 0xf0) == 16)
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 168)
        || (a == 198 && (b & 0xfe) == 18)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224
}

#[must_use]
pub fn is_forbidden_hostname(host: &str) -> bool {
    let bare = host.trim_end_matches('.');
    if bare.is_empty() || bare.contains('%') {
        return true;
    }
    if bare.eq_ignore_ascii_case("localhost")
        || bare.rsplit('.').next().is_some_and(|label| {
            label.eq_ignore_ascii_case("localhost")
                || label.eq_ignore_ascii_case("local")
                || label.eq_ignore_ascii_case("internal")
        })
    {
        return true;
    }
    bare.parse::<std::net::IpAddr>().is_ok_and(is_forbidden_ip)
}

fn parse_authority(
    authority: &str,
    default_port: Option<u16>,
) -> Result<(&str, u16), &'static str> {
    if authority.is_empty() {
        return Err("missing host");
    }
    if authority.contains('@') {
        return Err("userinfo is not allowed");
    }
    let (host, port_text) = if let Some(rest) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = rest.split_once(']') else {
            return Err("malformed IPv6 host");
        };
        if tail.is_empty() {
            (ipv6, None)
        } else if let Some(port) = tail.strip_prefix(':') {
            (ipv6, Some(port))
        } else {
            return Err("malformed IPv6 authority");
        }
    } else if authority.contains('[') || authority.contains(']') {
        return Err("malformed host brackets");
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return Err("unbracketed IPv6 host");
        }
        (host, Some(port))
    } else {
        (authority, None)
    };
    if host.is_empty() {
        return Err("missing host");
    }
    let port = match (port_text, default_port) {
        (Some(raw), _) => raw.parse::<u16>().map_err(|_| "invalid port")?,
        (None, Some(default)) => default,
        (None, None) => return Err("missing port"),
    };
    if port == 0 {
        return Err("port 0 is not allowed");
    }
    Ok((host, port))
}

pub fn validate_url(raw: &str, policy: &Policy) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL must not be empty".to_owned());
    }
    if trimmed.len() > URL_BYTES_MAX {
        return Err("URL exceeds maximum length".to_owned());
    }
    if !trimmed.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("URL must contain printable ASCII only".to_owned());
    }
    if trimmed.contains('\\') {
        return Err("URL must not contain backslashes".to_owned());
    }
    let (is_https, rest) = if let Some(rest) = trimmed.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err("only https:// URLs are allowed".to_owned());
    };
    let authority = match rest.find(['/', '?', '#']) {
        Some(index) => &rest[..index],
        None => rest,
    };
    let default_port = if is_https { 443 } else { 80 };
    let (host, port) = parse_authority(authority, Some(default_port)).map_err(str::to_owned)?;
    if policy.is_test_allowed_host(host, port) {
        return Ok(());
    }
    if !is_https {
        return Err("only https:// URLs are allowed".to_owned());
    }
    if is_forbidden_hostname(host) {
        return Err("host is in a forbidden private, loopback, or local range".to_owned());
    }
    Ok(())
}

enum Reject {
    Forbidden,
    BadGateway,
}

async fn resolve_and_check(
    host: &str,
    port: u16,
    policy: &Policy,
) -> Result<Vec<std::net::SocketAddr>, Reject> {
    if host.is_empty() || port == 0 {
        return Err(Reject::Forbidden);
    }
    if policy.is_test_allowed_host(host, port)
        && let Ok(ip) = host.parse::<std::net::IpAddr>()
    {
        return Ok(vec![std::net::SocketAddr::new(ip, port)]);
    }
    if is_forbidden_hostname(host) {
        return Err(Reject::Forbidden);
    }
    let resolved = tokio::time::timeout(RESOLVE_MAX, tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| Reject::BadGateway)?
        .map_err(|_| Reject::BadGateway)?;
    let mut addrs = Vec::new();
    for addr in resolved {
        if is_forbidden_ip(addr.ip()) {
            return Err(Reject::Forbidden);
        }
        addrs.push(addr);
    }
    if addrs.is_empty() {
        return Err(Reject::BadGateway);
    }
    Ok(addrs)
}

async fn dial_validated(addrs: &[std::net::SocketAddr]) -> Result<tokio::net::TcpStream, Reject> {
    for &addr in addrs {
        if let Ok(Ok(stream)) =
            tokio::time::timeout(CONNECT_MAX, tokio::net::TcpStream::connect(addr)).await
        {
            return Ok(stream);
        }
    }
    Err(Reject::BadGateway)
}

pub struct EgressProxy {
    port: u16,
    cancel: tokio_util::sync::CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl EgressProxy {
    pub async fn start(policy: Policy) -> Result<Self, std::io::Error> {
        let loopback = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
        let listener = tokio::net::TcpListener::bind(loopback).await?;
        let port = listener.local_addr()?.port();
        let cancel = tokio_util::sync::CancellationToken::new();
        let task_cancel = cancel.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = task_cancel.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else {
                            break;
                        };
                        let conn_policy = policy.clone();
                        let conn_cancel = task_cancel.clone();
                        tokio::spawn(async move {
                            tokio::select! {
                                () = conn_cancel.cancelled() => {},
                                () = handle_connection(stream, conn_policy) => {},
                            }
                        });
                    },
                }
            }
        });
        Ok(Self { port, cancel, task })
    }

    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for EgressProxy {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n").map(|pos| pos + 4)
}

async fn read_head(stream: &mut tokio::net::TcpStream) -> Result<(Vec<u8>, usize), &'static str> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 2048];
    let head_end = tokio::time::timeout(READ_HEAD_MAX, async {
        loop {
            let read = stream.read(&mut chunk).await.map_err(|_| "read failed")?;
            if read == 0 {
                return Err("closed before headers");
            }
            if buf.len().saturating_add(read) > HEAD_BYTES_MAX {
                return Err("headers too large");
            }
            buf.extend_from_slice(&chunk[..read]);
            if let Some(end) = find_header_end(&buf) {
                return Ok(end);
            }
        }
    })
    .await
    .map_err(|_| "timed out reading headers")??;
    Ok((buf, head_end))
}

async fn write_error(stream: &mut tokio::net::TcpStream, status: &str) {
    let response = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    drop(stream.write_all(response.as_bytes()).await);
    drop(stream.shutdown().await);
}

fn is_standard_http_method(method: &str) -> bool {
    matches!(method, "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "OPTIONS" | "PATCH")
}

async fn handle_connection(mut client: tokio::net::TcpStream, policy: Policy) {
    let Ok((buf, head_end)) = read_head(&mut client).await else {
        write_error(&mut client, "400 Bad Request").await;
        return;
    };
    let Ok(head_text) = std::str::from_utf8(&buf[..head_end]) else {
        write_error(&mut client, "400 Bad Request").await;
        return;
    };
    let mut lines = head_text.split("\r\n");
    let Some(request_line) = lines.next() else {
        write_error(&mut client, "400 Bad Request").await;
        return;
    };
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        write_error(&mut client, "400 Bad Request").await;
        return;
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        write_error(&mut client, "505 HTTP Version Not Supported").await;
        return;
    }
    let leftover = &buf[head_end..];
    if method == "CONNECT" {
        handle_connect(&mut client, target, leftover, &policy).await;
    } else if is_standard_http_method(method) {
        let headers: Vec<&str> = lines.take_while(|line| !line.is_empty()).collect();
        handle_http(&mut client, method, target, version, &headers, leftover, &policy).await;
    } else {
        write_error(&mut client, "405 Method Not Allowed").await;
    }
}

async fn handle_connect(
    client: &mut tokio::net::TcpStream,
    target: &str,
    leftover: &[u8],
    policy: &Policy,
) {
    let Ok((host, port)) = parse_authority(target, None) else {
        write_error(client, "400 Bad Request").await;
        return;
    };
    let addrs = match resolve_and_check(host, port, policy).await {
        Ok(addrs) => addrs,
        Err(Reject::Forbidden) => {
            write_error(client, "403 Forbidden").await;
            return;
        },
        Err(Reject::BadGateway) => {
            write_error(client, "502 Bad Gateway").await;
            return;
        },
    };
    let Ok(mut upstream) = dial_validated(&addrs).await else {
        write_error(client, "502 Bad Gateway").await;
        return;
    };
    if client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.is_err() {
        return;
    }
    if !leftover.is_empty() && upstream.write_all(leftover).await.is_err() {
        return;
    }
    drop(tokio::io::copy_bidirectional(client, &mut upstream).await);
}

async fn handle_http(
    client: &mut tokio::net::TcpStream,
    method: &str,
    target: &str,
    version: &str,
    headers: &[&str],
    leftover: &[u8],
    policy: &Policy,
) {
    let Some(rest) = target.strip_prefix("http://") else {
        write_error(client, "403 Forbidden").await;
        return;
    };
    let (authority, origin_target) = match rest.find(['/', '?']) {
        Some(index) => {
            let (auth, tail) = rest.split_at(index);
            if tail.starts_with('/') { (auth, tail) } else { (auth, "/") }
        },
        None => (rest, "/"),
    };
    let Ok((host, port)) = parse_authority(authority, Some(80)) else {
        write_error(client, "400 Bad Request").await;
        return;
    };
    if !policy.is_test_allowed_host(host, port) {
        write_error(client, "403 Forbidden").await;
        return;
    }
    let addrs = match resolve_and_check(host, port, policy).await {
        Ok(addrs) => addrs,
        Err(Reject::Forbidden) => {
            write_error(client, "403 Forbidden").await;
            return;
        },
        Err(Reject::BadGateway) => {
            write_error(client, "502 Bad Gateway").await;
            return;
        },
    };
    let Ok(mut upstream) = dial_validated(&addrs).await else {
        write_error(client, "502 Bad Gateway").await;
        return;
    };
    let mut forwarded = format!("{method} {origin_target} {version}\r\n");
    let mut has_host = false;
    for header in headers {
        let Some((name, _)) = header.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("proxy-connection")
            || name.eq_ignore_ascii_case("proxy-authorization")
            || name.eq_ignore_ascii_case("connection")
        {
            continue;
        }
        if name.eq_ignore_ascii_case("host") {
            has_host = true;
        }
        forwarded.push_str(header);
        forwarded.push_str("\r\n");
    }
    if !has_host {
        forwarded.push_str("Host: ");
        forwarded.push_str(authority);
        forwarded.push_str("\r\n");
    }
    forwarded.push_str("Connection: close\r\n\r\n");
    if upstream.write_all(forwarded.as_bytes()).await.is_err() {
        write_error(client, "502 Bad Gateway").await;
        return;
    }
    if !leftover.is_empty() && upstream.write_all(leftover).await.is_err() {
        return;
    }
    drop(tokio::io::copy_bidirectional(client, &mut upstream).await);
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    #[test]
    fn forbidden_ip_blocks_private_loopback_metadata_and_mapped_ipv6() {
        let blocked = [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "10.255.255.255",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "127.255.255.254",
            "169.254.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.254",
            "192.0.0.1",
            "192.0.2.1",
            "192.168.0.1",
            "192.168.255.254",
            "198.18.0.1",
            "198.19.255.254",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:100.64.0.1",
            "::ffff:169.254.169.254",
            "::ffff:172.16.0.1",
            "::ffff:192.168.1.1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "2001:10::1",
            "2002:7f00:0001::1",
            "3fff::1",
        ];
        for raw in blocked {
            let ip: std::net::IpAddr = raw.parse().unwrap();
            assert!(super::is_forbidden_ip(ip), "{raw} should be forbidden");
        }

        let allowed = [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "100.63.255.255",
            "100.128.0.1",
            "172.15.255.255",
            "172.32.0.1",
            "198.17.255.255",
            "198.20.0.1",
            "::ffff:1.1.1.1",
            "::ffff:93.184.216.34",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
        ];
        for raw in allowed {
            let ip: std::net::IpAddr = raw.parse().unwrap();
            assert!(!super::is_forbidden_ip(ip), "{raw} should be allowed");
        }
    }

    #[test]
    fn validate_url_enforces_https_and_rejects_forbidden_hosts() {
        let strict = super::Policy::Strict;
        for ok in [
            "https://example.com",
            "https://example.com/pricing?plan=pro#top",
            "https://sub.example.com:8443/path",
            "https://93.184.216.34/",
            "https://[2606:4700:4700::1111]/",
        ] {
            assert!(super::validate_url(ok, &strict).is_ok(), "{ok} should pass");
        }
        for bad in [
            "",
            "http://example.com",
            "http://127.0.0.1:8080/",
            "file:///etc/passwd",
            "chrome://version",
            "ftp://example.com/file",
            "data:text/html,<h1>hi</h1>",
            "javascript:alert(1)",
            "about:blank",
            "https://127.0.0.1/",
            "https://127.0.0.1:8443/secret",
            "https://[::1]/",
            "https://[::ffff:127.0.0.1]/",
            "https://localhost/",
            "https://localhost./",
            "https://api.localhost/",
            "https://service.local/",
            "https://metadata.internal/",
            "https://169.254.169.254/latest/meta-data/",
            "https://10.0.0.1/",
            "https://192.168.1.1/",
            "https://100.64.0.1/",
            "https://user:pass@example.com/",
            "https://example.com:0/",
            "https://example.com\\@127.0.0.1/",
        ] {
            assert!(super::validate_url(bad, &strict).is_err(), "{bad} should fail");
        }
    }

    async fn send_proxy_request(port: u16, request: &str) -> String {
        let mut stream =
            tokio::net::TcpStream::connect(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                .await
                .unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        String::from_utf8_lossy(&response).into_owned()
    }

    #[tokio::test]
    async fn proxy_rejects_loopback_private_plain_http_and_stops_on_drop() {
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = listener.local_addr().unwrap();
        let server_hits = std::sync::Arc::clone(&hits);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                server_hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await);
            }
        });

        let proxy = super::EgressProxy::start(super::Policy::Strict).await.unwrap();
        let port = proxy.port();

        let connect_loopback = send_proxy_request(
            port,
            &format!(
                "CONNECT 127.0.0.1:{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
                target.port(),
                target.port()
            ),
        )
        .await;
        assert!(connect_loopback.starts_with("HTTP/1.1 403"), "{connect_loopback}");

        let connect_ipv6 = send_proxy_request(
            port,
            &format!(
                "CONNECT [::1]:{} HTTP/1.1\r\nHost: [::1]:{}\r\n\r\n",
                target.port(),
                target.port()
            ),
        )
        .await;
        assert!(connect_ipv6.starts_with("HTTP/1.1 403"), "{connect_ipv6}");

        let connect_mapped = send_proxy_request(
            port,
            &format!(
                "CONNECT [::ffff:127.0.0.1]:{} HTTP/1.1\r\nHost: [::ffff:127.0.0.1]:{}\r\n\r\n",
                target.port(),
                target.port(),
            ),
        )
        .await;
        assert!(connect_mapped.starts_with("HTTP/1.1 403"), "{connect_mapped}");

        let connect_localhost = send_proxy_request(
            port,
            &format!(
                "CONNECT localhost:{} HTTP/1.1\r\nHost: localhost:{}\r\n\r\n",
                target.port(),
                target.port()
            ),
        )
        .await;
        assert!(connect_localhost.starts_with("HTTP/1.1 403"), "{connect_localhost}");

        let connect_metadata = send_proxy_request(
            port,
            "CONNECT 169.254.169.254:443 HTTP/1.1\r\nHost: 169.254.169.254:443\r\n\r\n",
        )
        .await;
        assert!(connect_metadata.starts_with("HTTP/1.1 403"), "{connect_metadata}");

        let plain_http = send_proxy_request(
            port,
            &format!(
                "GET http://127.0.0.1:{}/secret HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
                target.port(),
                target.port()
            ),
        )
        .await;
        assert!(plain_http.starts_with("HTTP/1.1 403"), "{plain_http}");

        let plain_public_http = send_proxy_request(
            port,
            "GET http://example.com/ HTTP/1.1\r\nHost: example.com\r\n\r\n",
        )
        .await;
        assert!(plain_public_http.starts_with("HTTP/1.1 403"), "{plain_public_http}");

        let unknown_method = send_proxy_request(
            port,
            "FOOBAR http://example.com/ HTTP/1.1\r\nHost: example.com\r\n\r\n",
        )
        .await;
        assert!(unknown_method.starts_with("HTTP/1.1 405"), "{unknown_method}");

        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);

        drop(proxy);
        tokio::task::yield_now().await;
        let after_drop =
            tokio::net::TcpStream::connect(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                .await;
        assert!(after_drop.is_err());

        server.abort();
    }
}
