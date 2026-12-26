#![cfg(test)]

use garimpo_analyst::browser::Browser as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>Shop</title>
<style>
  body { margin: 0; font: 16px sans-serif; color: #222222; background: #ffffff }
  .hint { color: #bbbbbb }
  .near { color: #232323 }
  button { padding: 7px 13px; border-radius: 6px; background: #0050c8; color: #ffffff }
  .tall { height: 9000px }
</style></head><body><main><h1>Buy a pan</h1><p class="hint">Ships today</p>
<p class="near">Made in Brazil</p><button>Buy now</button>
<img src="/none.png" width="40" height="40">
<div class="tall"></div></main><script>
  document.querySelector("h1").textContent += " of gold"; alert("hello");
</script></body></html>"#;

struct Chrome {
    root: std::path::PathBuf,
    chrome: garimpo_analyst::browser::Chrome,
}

impl Chrome {
    fn new(name: &str) -> Self {
        #[expect(clippy::disallowed_methods, reason = "the test runs the host's browser")]
        let lookup = |name: &'static str| std::env::var_os(name);
        let binary = lookup("GARIMPO_TEST_BROWSER").expect("GARIMPO_TEST_BROWSER names a Chrome");
        let root = std::env::temp_dir().join(format!("analyst-{name}-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&root));
        let chrome = garimpo_analyst::browser::Chrome::new(
            binary.into_string().unwrap(),
            garimpo_analyst::harness::Environment::from_lookup(lookup).unwrap(),
            garimpo_analyst::work_dir::WorkRoot::open(root.join("work")).unwrap(),
        );
        Self { root, chrome }
    }
}

impl Drop for Chrome {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.root));
    }
}

async fn site() -> (String, std::net::SocketAddr) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut asked = [0; 4_096];
            let read = stream.read(&mut asked).await.unwrap_or(0);
            let status = if asked[..read].starts_with(b"GET /shop ") { "200 OK" } else { "404 No" };
            let length = PAGE.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\ncontent-type: text/html\r\ncontent-length: {length}\r\n\
                 connection: close\r\n\r\n{PAGE}"
            );
            drop(stream.write_all(answer.as_bytes()).await);
        }
    });
    (format!("http://{address}"), address)
}

fn sizes(screens: &[garimpo_analyst::proto::RenderedScreen]) -> Vec<(u32, u32)> {
    for screen in screens {
        assert_eq!(&screen.image_webp[8..12], b"WEBP");
        assert!(screen.image_webp.len() <= 384 * 1024);
    }
    screens.iter().map(|screen| (screen.width, screen.height)).collect()
}

fn findings(variant: &garimpo_analyst::proto::RenderedVariant) -> Vec<(String, bool, String)> {
    let findings: Vec<serde_json::Value> = serde_json::from_str(&variant.findings_json).unwrap();
    findings
        .iter()
        .filter(|finding| finding["viewport"] == "desktop")
        .map(|finding| {
            let text = |name: &str| finding[name].as_str().unwrap().to_owned();
            let said = format!("{} {}", text("element"), text("detail"));
            (text("check"), finding["blocks"].as_bool().unwrap(), said)
        })
        .collect()
}

#[tokio::test]
#[ignore = "needs a Chrome: set GARIMPO_TEST_BROWSER to its path"]
async fn a_page_gives_its_screens_and_its_design_system() {
    let mut chrome = Chrome::new("capture");
    assert!(chrome.chrome.check().await.unwrap().contains("Chrome"));
    let (site, address) = site().await;
    chrome.chrome = chrome.chrome.clone().with_test_targets(&[address]);
    let started = std::time::Instant::now();
    let captured = chrome.chrome.capture(&format!("{site}/shop#buy")).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
    assert_eq!(sizes(&captured.page.screens), [(1_280, 3_000), (390, 3_000)]);
    assert!(captured.outline.contains("h1: Buy a pan of gold"), "{}", captured.outline);

    let facts: serde_json::Value = serde_json::from_str(&captured.page.facts_json).unwrap();
    let values = |name: &str| -> Vec<&str> {
        let list = facts[name].as_array().unwrap();
        list.iter().map(|token| token["value"].as_str().unwrap()).collect()
    };
    assert!(values("colors").contains(&"#0050c8"), "{facts}");
    assert!(values("spacing").contains(&"7px"), "{facts}");
    assert!(values("components")[0].starts_with("button: text #ffffff"), "{facts}");
    let flaws = facts["inconsistencies"].to_string();
    for flaw in ["almost the same color", "too little contrast", "have no name"] {
        assert!(flaws.contains(flaw), "{flaws}");
    }

    let gone = chrome.chrome.capture(&format!("{site}/gone")).await.unwrap_err();
    assert_eq!(gone.to_string(), "the page answered 404");
    assert!(chrome.chrome.capture("http://127.0.0.1:1/").await.is_err());
}

#[tokio::test]
#[ignore = "needs a Chrome: set GARIMPO_TEST_BROWSER to its path"]
async fn a_variant_is_drawn_without_scripts_and_audited() {
    let chrome = Chrome::new("render");
    let good = "<h1>Buy a pan</h1><label>Mail <input type=\"email\"></label><button>Go</button>\
                <p style=\"color:#fff;background:linear-gradient(#003,#036)\">Deal</p>\
                <div style=\"display:flex\"><div><p>One</p><a href=\"/1\">More</a></div>\
                <div><a href=\"/2\">Two</a></div></div>";
    let drawn = chrome.chrome.render(good, "body { color: #222 }").await.unwrap();
    assert_eq!(sizes(&drawn.screens), [(1_280, 800), (390, 844)]);
    assert_eq!(findings(&drawn), []);

    let bad = "<h1 style=\"color:oklch(0.8 0 0)\">Pale</h1><button><svg></svg></button>\
               <input placeholder=\"Mail\"><img src=\"data:,\" width=\"40\" height=\"40\">\
               <div style=\"display:flex;flex-direction:column-reverse\">\
               <a href=\"/1\">First</a><a href=\"/2\">Second</a></div>\
               <a href=\"/3\" tabindex=\"4\">Jump</a>\
               <p style=\"background:url(data:,x)\">Over a picture</p>\
               <script>document.body.innerHTML = ''</script>";
    let css = "button { width: 30px; height: 30px } @import url(http://127.0.0.1:1/x.css);";
    let found = findings(&chrome.chrome.render(bad, css).await.unwrap());
    let has = |check: &str, blocks: bool, part: &str| {
        found
            .iter()
            .any(|(is, blocking, said)| is == check && *blocking == blocks && said.contains(part))
    };
    assert!(has("contrast", true, "needs 3:1"), "{found:?}");
    assert!(has("contrast", false, "over an image"), "{found:?}");
    assert!(has("labels", true, "<button> has no name"), "{found:?}");
    assert!(has("labels", true, "placeholder \"Mail\""), "{found:?}");
    assert!(has("labels", true, "without a text alternative"), "{found:?}");
    assert!(has("focus_order", true, "takes the focus after it"), "{found:?}");
    assert!(has("focus_order", true, "tabindex 4"), "{found:?}");
}

#[tokio::test]
#[ignore = "needs a Chrome: set GARIMPO_TEST_BROWSER to its path"]
async fn a_variant_never_reaches_the_network() {
    let chrome = Chrome::new("offline");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    for host in ["127.0.0.1", "localhost"] {
        let leak = format!("http://{host}:{port}/?secret=1");
        for html in [
            format!("<h1>Pan</h1><meta http-equiv=\"refresh\" content=\"0;url={leak}\">"),
            format!("<h1>Pan</h1><link rel=\"preconnect\" href=\"{leak}\"><img src=\"{leak}\">"),
        ] {
            drop(chrome.chrome.render(&html, "").await);
            let soon = std::time::Duration::from_millis(200);
            let reached = tokio::time::timeout(soon, listener.accept()).await;
            assert!(reached.is_err(), "{html}");
        }
    }
}

#[tokio::test]
#[ignore = "needs a Chrome: set GARIMPO_TEST_BROWSER to its path"]
async fn a_visit_measures_a_page_and_lists_what_is_wrong() {
    let mut chrome = Chrome::new("visit");
    #[expect(clippy::disallowed_methods, reason = "the test runs the host's axe-core")]
    let axe = std::env::var_os("GARIMPO_TEST_AXE");
    if let Some(script) = &axe {
        chrome.chrome = chrome.chrome.clone().with_axe(std::path::Path::new(script)).unwrap();
    }
    let (site, address) = site().await;
    chrome.chrome = chrome.chrome.clone().with_test_targets(&[address]);
    let seen = chrome.chrome.visit(&format!("{site}/shop#buy")).await.unwrap();
    assert_eq!(sizes(&seen.screens), [(1_280, 3_000), (390, 3_000)]);
    assert!(seen.about.contains("Shop"), "{}", seen.about);

    let measure = |viewport: &str, name: &str| {
        let found = seen.measures.iter().find(|it| it.viewport == viewport && it.name == name);
        found.unwrap_or_else(|| panic!("{viewport} {name}: {:?}", seen.measures)).value
    };
    for viewport in ["desktop", "mobile"] {
        assert!(measure(viewport, "lcp_ms") > 0.0);
        assert!(measure(viewport, "load_ms") >= measure(viewport, "ttfb_ms"));
        assert!(measure(viewport, "transfer_kb") >= 1.0);
        assert!(measure(viewport, "requests") >= 2.0);
        assert!(measure(viewport, "dom_elements") > 5.0);
    }

    let has = |area: &str, part: &str| {
        let said = |item: &garimpo_analyst::browser::Item| {
            format!("{} {} {}", item.rule, item.element, item.detail).contains(part)
        };
        seen.items.iter().any(|item| item.area == area && said(item))
    };
    for text in ["Buy now", "Ships today", "Made in Brazil"] {
        assert!(has("element", text), "{text}: {:#?}", seen.items);
    }
    assert!(has("accessibility", "contrast"), "{:#?}", seen.items);
    assert!(has("broken", "/none.png"), "{:#?}", seen.items);
    assert!(has("security", "Content-Security-Policy"), "{:#?}", seen.items);
    assert!(has("seo", "description"), "{:#?}", seen.items);
    assert_eq!(has("accessibility", "html-has-lang"), axe.is_some(), "{:#?}", seen.items);

    let gone = chrome.chrome.visit(&format!("{site}/gone")).await.unwrap_err();
    assert_eq!(gone.to_string(), "the page answered 404");
}

async fn start_internal_server(
    hits: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut buf = [0_u8; 4_096];
            drop(stream.read(&mut buf).await);
            let body = "<html><body><h1>INTERNAL-CANARY-SECRET</h1></body></html>";
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n{body}",
                body.len(),
            );
            drop(stream.write_all(response.as_bytes()).await);
        }
    });
    addr
}

async fn start_redirector_server(internal_url: String) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let mut buf = [0_u8; 4_096];
            let read = stream.read(&mut buf).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..read]);
            let response = if head.starts_with("GET /pricing ") {
                format!(
                    "HTTP/1.1 302 Found\r\nlocation: {internal_url}\r\ncontent-length: 0\r\n\
                     connection: close\r\n\r\n"
                )
            } else if head.starts_with("GET /subresources ") {
                let body = format!(
                    "<!doctype html><html><head><title>Sub</title></head><body>\
                     <main><h1>Sub</h1>\
                     <iframe src=\"{internal_url}\"></iframe>\
                     <img src=\"{internal_url}\" width=\"10\" height=\"10\">\
                     </main><script>fetch(\"{internal_url}\").catch(() => {{}});</script>\
                     </body></html>"
                );
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\n\
                     connection: close\r\n\r\n{body}",
                    body.len(),
                )
            } else {
                "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                    .to_owned()
            };
            drop(stream.write_all(response.as_bytes()).await);
        }
    });
    addr
}

#[tokio::test]
#[ignore = "needs a Chrome: set GARIMPO_TEST_BROWSER to its path"]
async fn capture_and_visit_block_non_https_and_forbidden_urls() {
    let chrome = Chrome::new("ssrf-direct");
    let internal_hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let internal_addr = start_internal_server(std::sync::Arc::clone(&internal_hits)).await;
    let urls = [
        format!("http://{internal_addr}/internal-canary"),
        format!("https://{internal_addr}/internal-canary"),
        format!("https://[::1]:{}/internal-canary", internal_addr.port()),
        format!("https://localhost:{}/internal-canary", internal_addr.port()),
        "https://169.254.169.254/latest/meta-data/".to_owned(),
        "https://10.0.0.1/".to_owned(),
        "file:///etc/passwd".to_owned(),
        "chrome://version".to_owned(),
        "ftp://example.com/".to_owned(),
    ];
    for url in &urls {
        assert!(chrome.chrome.capture(url).await.is_err(), "capture should block {url}");
        assert!(chrome.chrome.visit(url).await.is_err(), "visit should block {url}");
    }
    assert_eq!(internal_hits.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
#[ignore = "needs a Chrome: set GARIMPO_TEST_BROWSER to its path"]
async fn capture_and_visit_block_redirects_and_subresources_to_loopback() {
    let strict = Chrome::new("ssrf-redirect-strict");
    let internal_hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let internal_addr = start_internal_server(std::sync::Arc::clone(&internal_hits)).await;
    let internal_url = format!("http://{internal_addr}/internal-canary");
    let redirector_addr = start_redirector_server(internal_url).await;
    let entry_url = format!("http://{redirector_addr}/pricing");

    assert!(strict.chrome.capture(&entry_url).await.is_err());
    assert!(strict.chrome.visit(&entry_url).await.is_err());
    assert_eq!(internal_hits.load(std::sync::atomic::Ordering::SeqCst), 0);

    let mut proxy_test = Chrome::new("ssrf-redirect-proxy");
    proxy_test.chrome = proxy_test.chrome.clone().with_test_targets(&[redirector_addr]);
    assert!(proxy_test.chrome.capture(&entry_url).await.is_err());
    assert!(proxy_test.chrome.visit(&entry_url).await.is_err());

    let sub_url = format!("http://{redirector_addr}/subresources");
    let captured = proxy_test.chrome.capture(&sub_url).await.unwrap();
    assert!(!captured.outline.contains("INTERNAL-CANARY-SECRET"));
    let seen = proxy_test.chrome.visit(&sub_url).await.unwrap();
    assert!(!seen.about.contains("INTERNAL-CANARY-SECRET"));
    assert_eq!(internal_hits.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
#[ignore = "needs a Chrome: set GARIMPO_TEST_BROWSER to its path"]
async fn a_page_never_reaches_the_network_around_the_proxy() {
    let internal = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = internal.local_addr().unwrap().port();
    let page = format!(
        "<!doctype html><html><body><h1>Waits</h1><script>(async () => {{
           const iceServers = [{{ urls: 'stun:127.0.0.1:{port}' }}];
           const [one, other] = [new RTCPeerConnection({{ iceServers }}), new RTCPeerConnection()];
           one.createDataChannel('leak');
           await one.setLocalDescription(await one.createOffer());
           await other.setRemoteDescription(one.localDescription);
           await other.setLocalDescription(await other.createAnswer());
           await one.setRemoteDescription(other.localDescription);
           const candidate = 'candidate:1 1 udp 2113937151 127.0.0.1 {port} typ host';
           await one.addIceCandidate({{ candidate, sdpMLineIndex: 0 }});
           document.querySelector('h1').textContent = 'Asked';
         }})();</script></body></html>"
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut asked = [0; 4_096];
            drop(stream.read(&mut asked).await);
            let length = page.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {length}\r\n\
                 connection: close\r\n\r\n{page}"
            );
            drop(stream.write_all(answer.as_bytes()).await);
        }
    });
    let mut chrome = Chrome::new("webrtc");
    chrome.chrome = chrome.chrome.clone().with_test_targets(&[address]);
    let captured = chrome.chrome.capture(&format!("http://{address}/")).await.unwrap();
    assert!(captured.outline.contains("h1: Asked"), "{}", captured.outline);
    let soon = std::time::Duration::from_millis(200);
    let mut packet = [0; 2_048];
    let reached = tokio::time::timeout(soon, internal.recv_from(&mut packet)).await;
    assert!(reached.is_err(), "{reached:?}");
}
