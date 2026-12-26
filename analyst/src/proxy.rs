use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const HEAD_BYTES_MAX: usize = 16 * 1024;
const CHUNK_BYTES: usize = 2 * 1024;
const URL_BYTES_MAX: usize = 8_192;
const CONNECTIONS_MAX: usize = 256;
const DIALS_MAX: u32 = 8;
const REFUSALS_TOLD_MAX: u32 = 8;
const READ_HEAD_MAX: std::time::Duration = std::time::Duration::from_secs(15);
const RESOLVE_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const CONNECT_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const DIAL_EVERY: std::time::Duration = std::time::Duration::from_millis(250);
const ACCEPT_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(500);

const _: () = assert!(CHUNK_BYTES < HEAD_BYTES_MAX);
const _: () = assert!(CONNECTIONS_MAX > 0);
const _: () = assert!(DIALS_MAX > 0);
const _: () = assert!(
    DIAL_EVERY.saturating_mul(DIALS_MAX).as_millis() < CONNECT_MAX.as_millis(),
    "every address is dialed before the time to connect is over"
);

#[derive(Clone, Debug, Default)]
pub(crate) struct Policy {
    test_targets: std::sync::Arc<[std::net::SocketAddr]>,
}

impl Policy {
    #[cfg(feature = "testing")]
    pub(crate) fn with_test_targets(targets: &[std::net::SocketAddr]) -> Self {
        Self { test_targets: targets.into() }
    }

    fn test_target(&self, host: &str, port: u16) -> Option<std::net::SocketAddr> {
        let target = std::net::SocketAddr::new(host.parse().ok()?, port);
        self.test_targets.contains(&target).then_some(target)
    }
}

fn is_forbidden_ip(ip: std::net::IpAddr) -> bool {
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

fn is_forbidden_hostname(host: &str) -> bool {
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

#[derive(Clone, Copy, Debug)]
pub(crate) struct PageUrl<'a>(&'a str);

impl<'a> PageUrl<'a> {
    pub(crate) fn parse(raw: &'a str, policy: &Policy) -> Result<Self, &'static str> {
        if raw.len() > URL_BYTES_MAX {
            return Err("it is too long");
        }
        if raw.chars().any(|found| found.is_whitespace() || found.is_control() || found == '\\') {
            return Err("it has a space, a control character or a backslash");
        }
        let (rest, default_port) = match (raw.strip_prefix("https://"), raw.strip_prefix("http://"))
        {
            (Some(rest), _) => (rest, 443),
            (None, Some(rest)) => (rest, 80),
            (None, None) => return Err("it isn't an https:// address"),
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let (host, port) = parse_authority(authority, Some(default_port))?;
        if policy.test_target(host, port).is_some() {
            return Ok(Self(raw));
        }
        if !raw.starts_with("https://") {
            return Err("it isn't an https:// address");
        }
        if is_forbidden_hostname(host) {
            return Err("its host is private or local");
        }
        Ok(Self(raw))
    }

    pub(crate) const fn as_str(self) -> &'a str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reject {
    Malformed,
    Forbidden,
    BadGateway,
}

impl Reject {
    const fn status(self) -> &'static str {
        match self {
            Self::Malformed => "400 Bad Request",
            Self::Forbidden => "403 Forbidden",
            Self::BadGateway => "502 Bad Gateway",
        }
    }
}

#[derive(Debug)]
struct Vetted(Vec<std::net::SocketAddr>);

impl Vetted {
    fn all_of(addresses: impl Iterator<Item = std::net::SocketAddr>) -> Result<Self, Reject> {
        let addresses: Vec<_> = addresses.collect();
        if addresses.is_empty() {
            return Err(Reject::BadGateway);
        }
        if addresses.iter().any(|address| is_forbidden_ip(address.ip())) {
            return Err(Reject::Forbidden);
        }
        Ok(Self(addresses))
    }

    async fn resolve(host: &str, port: u16, policy: &Policy) -> Result<Self, Reject> {
        if let Some(target) = policy.test_target(host, port) {
            return Ok(Self(vec![target]));
        }
        if is_forbidden_hostname(host) {
            return Err(Reject::Forbidden);
        }
        match tokio::time::timeout(RESOLVE_MAX, tokio::net::lookup_host((host, port))).await {
            Ok(Ok(addresses)) => Self::all_of(addresses),
            Ok(Err(_)) | Err(_) => Err(Reject::BadGateway),
        }
    }

    async fn dial(self) -> Result<tokio::net::TcpStream, Reject> {
        let mut dials = tokio::task::JoinSet::new();
        for (nth, address) in (0..DIALS_MAX).zip(self.0) {
            dials.spawn(async move {
                tokio::time::sleep(DIAL_EVERY.saturating_mul(nth)).await;
                let stream = tokio::net::TcpStream::connect(address).await?;
                stream.set_nodelay(true)?;
                Ok::<_, std::io::Error>(stream)
            });
        }
        let first = async {
            while let Some(dialed) = dials.join_next().await {
                if let Ok(Ok(stream)) = dialed {
                    return Ok(stream);
                }
            }
            Err(Reject::BadGateway)
        };
        tokio::time::timeout(CONNECT_MAX, first).await.unwrap_or(Err(Reject::BadGateway))
    }
}

pub(crate) struct EgressProxy {
    port: u16,
    accepting: tokio::task::JoinHandle<()>,
}

impl EgressProxy {
    pub(crate) async fn start(policy: Policy) -> Result<Self, std::io::Error> {
        let loopback = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
        let listener = tokio::net::TcpListener::bind(loopback).await?;
        let port = listener.local_addr()?.port();
        let accepting = tokio::spawn(accept_connections(listener, policy));
        Ok(Self { port, accepting })
    }

    #[must_use]
    pub(crate) const fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for EgressProxy {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

async fn accept_connections(listener: tokio::net::TcpListener, policy: Policy) {
    let mut connections = tokio::task::JoinSet::new();
    let mut refusals_told = 0;
    loop {
        tokio::select! {
            accepted = listener.accept(), if connections.len() < CONNECTIONS_MAX => match accepted {
                Ok((client, _)) => {
                    connections.spawn(handle_connection(client, policy.clone()));
                },
                Err(error) => {
                    tracing::warn!(%error, "the browser's proxy failed to accept a connection");
                    tokio::time::sleep(ACCEPT_AGAIN_AFTER).await;
                },
            },
            Some(handled) = connections.join_next() => match handled {
                Ok(Some(Refused { authority })) if refusals_told < REFUSALS_TOLD_MAX => {
                    refusals_told += 1;
                    tracing::warn!(?authority, "the browser was refused a private address");
                },
                Ok(_) => {},
                Err(error) => tracing::warn!(%error, "a connection of the browser's proxy broke"),
            },
        }
    }
}

struct Head {
    bytes: Vec<u8>,
    end: usize,
}

async fn read_head(client: &mut tokio::net::TcpStream) -> Option<Head> {
    let mut bytes = Vec::with_capacity(CHUNK_BYTES);
    let mut chunk = [0_u8; CHUNK_BYTES];
    let reading = async {
        while bytes.len() < HEAD_BYTES_MAX {
            let read = client.read(&mut chunk).await.ok().filter(|read| *read > 0)?;
            bytes.extend_from_slice(&chunk[..read]);
            if let Some(start) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                return Some(start + 4);
            }
        }
        None
    };
    let end = tokio::time::timeout(READ_HEAD_MAX, reading).await.ok().flatten()?;
    assert!(end <= bytes.len());
    Some(Head { bytes, end })
}

fn parse_request_line(head: &[u8]) -> Option<(&str, &str)> {
    let mut words = std::str::from_utf8(head).ok()?.split("\r\n").next()?.split(' ');
    match (words.next(), words.next(), words.next(), words.next()) {
        (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) => Some((method, target)),
        _ => None,
    }
}

struct Refused {
    authority: String,
}

async fn reject(client: &mut tokio::net::TcpStream, reject: Reject) {
    let status = reject.status();
    let response = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    if client.write_all(response.as_bytes()).await.is_ok() {
        drop(client.shutdown().await);
    }
}

async fn handle_connection(mut client: tokio::net::TcpStream, policy: Policy) -> Option<Refused> {
    client.set_nodelay(true).ok()?;
    let Some(Head { bytes, end }) = read_head(&mut client).await else {
        reject(&mut client, Reject::Malformed).await;
        return None;
    };
    let (head, body) = bytes.split_at(end);
    let Some((method, target)) = parse_request_line(head) else {
        reject(&mut client, Reject::Malformed).await;
        return None;
    };
    #[cfg(feature = "testing")]
    if let Some((address, head)) = head_for_test_target(head, &policy) {
        let mut upstream = tokio::net::TcpStream::connect(address).await.ok()?;
        upstream.write_all(&[head.as_bytes(), body].concat()).await.ok()?;
        drop(tokio::io::copy_bidirectional(&mut client, &mut upstream).await);
        return None;
    }
    let tunnel = if method == "CONNECT" {
        open_tunnel(target, &policy).await
    } else {
        Err(Reject::Forbidden)
    };
    match tunnel {
        Ok(mut upstream) => {
            client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.ok()?;
            upstream.write_all(body).await.ok()?;
            drop(tokio::io::copy_bidirectional(&mut client, &mut upstream).await);
            None
        },
        Err(why) => {
            reject(&mut client, why).await;
            let is_private = method == "CONNECT" && why == Reject::Forbidden;
            is_private.then(|| Refused { authority: target.to_owned() })
        },
    }
}

#[cfg(feature = "testing")]
fn head_for_test_target(head: &[u8], policy: &Policy) -> Option<(std::net::SocketAddr, String)> {
    let (method, target) = parse_request_line(head)?;
    let (authority, path) = target.strip_prefix("http://")?.split_once('/')?;
    let (host, port) = parse_authority(authority, Some(80)).ok()?;
    let address = policy.test_target(host, port)?;
    let request_line = format!("{method} /{path} HTTP/1.1");
    let headers = std::str::from_utf8(head).ok()?.split("\r\n").skip(1).filter(|line| {
        let name = line.split(':').next().unwrap_or_default().to_ascii_lowercase();
        !matches!(name.as_str(), "" | "connection" | "proxy-connection")
    });
    let lines: Vec<&str> = std::iter::once(request_line.as_str())
        .chain(headers)
        .chain(["Connection: close", "", ""])
        .collect();
    Some((address, lines.join("\r\n")))
}

async fn open_tunnel(target: &str, policy: &Policy) -> Result<tokio::net::TcpStream, Reject> {
    let (host, port) = parse_authority(target, None).map_err(|_| Reject::Malformed)?;
    Vetted::resolve(host, port, policy).await?.dial().await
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
    fn a_page_url_is_https_and_has_no_forbidden_host() {
        let strict = super::Policy::default();
        for ok in [
            "https://example.com",
            "https://example.com/pricing?plan=pro#top",
            "https://sub.example.com:8443/path",
            "https://93.184.216.34/",
            "https://[2606:4700:4700::1111]/",
            "https://loja.example/coleção?cor=açaí",
            "https://münchen.example/",
        ] {
            assert!(super::PageUrl::parse(ok, &strict).is_ok(), "{ok} should pass");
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
            " https://example.com/",
            "https://example.com/a b",
        ] {
            assert!(super::PageUrl::parse(bad, &strict).is_err(), "{bad} should fail");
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

        let proxy = super::EgressProxy::start(super::Policy::default()).await.unwrap();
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
        assert!(unknown_method.starts_with("HTTP/1.1 403"), "{unknown_method}");

        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);

        drop(proxy);
        tokio::task::yield_now().await;
        let after_drop =
            tokio::net::TcpStream::connect(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                .await;
        assert!(after_drop.is_err());

        server.abort();
    }

    #[tokio::test]
    async fn a_malformed_request_is_refused_and_the_proxy_goes_on() {
        let proxy = super::EgressProxy::start(super::Policy::default()).await.unwrap();
        let too_long = format!("CONNECT a.example:443 HTTP/1.1\r\n{}", "a: b\r\n".repeat(4_000));
        for bad in [
            "CONNECT a.example:443\r\n\r\n",
            "CONNECT a.example:443 HTTP/2\r\n\r\n",
            "CONNECT a.example HTTP/1.1\r\n\r\n",
            "CONNECT a.example:0 HTTP/1.1\r\n\r\n",
            "CONNECT me@a.example:443 HTTP/1.1\r\n\r\n",
            &too_long[..super::HEAD_BYTES_MAX],
        ] {
            let answer = send_proxy_request(proxy.port(), bad).await;
            assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
        }
    }

    #[test]
    fn one_forbidden_address_refuses_the_whole_host() {
        let addresses = |all: &[&str]| -> Vec<std::net::SocketAddr> {
            all.iter().map(|address| address.parse().unwrap()).collect()
        };
        let vetted = |all: &[&str]| super::Vetted::all_of(addresses(all).into_iter());
        assert_eq!(vetted(&["1.1.1.1:443"]).unwrap().0, addresses(&["1.1.1.1:443"]));
        let mixed = vetted(&["1.1.1.1:443", "10.0.0.1:443"]);
        assert_eq!(mixed.unwrap_err(), super::Reject::Forbidden);
        assert_eq!(vetted(&[]).unwrap_err(), super::Reject::BadGateway);
    }

    #[tokio::test]
    async fn an_address_that_refuses_does_not_stop_the_next_one() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap();
        let gone = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed = gone.local_addr().unwrap();
        drop(gone);
        let stream = super::Vetted(vec![closed, open]).dial().await.unwrap();
        assert_eq!(stream.peer_addr().unwrap(), open);
        assert!(stream.nodelay().unwrap());
        let failed = super::Vetted(vec![closed]).dial().await;
        assert_eq!(failed.unwrap_err(), super::Reject::BadGateway);
    }
}
