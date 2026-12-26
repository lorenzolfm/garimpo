use base64::Engine as _;
use tokio::io::AsyncBufReadExt as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const HEIGHT_MAX: u32 = 3_000;
const MESSAGE_BYTES_MAX: usize = 64 * 1024 * 1024;
const IMAGE_BYTES_MAX: usize = 384 * 1024;
const QUALITIES: [u32; 3] = [80, 50, 25];
const LOAD_MAX: std::time::Duration = std::time::Duration::from_secs(30);
const RENDER_MAX: std::time::Duration = std::time::Duration::from_secs(90);
const DRAW_WAIT: std::time::Duration = std::time::Duration::from_millis(300);
const CLOSE_MAX: std::time::Duration = std::time::Duration::from_secs(5);
const SLOWEST_SHOWN: usize = 6;
const BROKEN_MAX: usize = 10;
const REQUESTS_MAX: usize = 2_000;
const AXE_BYTES_MAX: u64 = 4 * 1024 * 1024;
const OUTLINE_BYTES_MAX: usize = 16_384;

const SPEAK_OVER_PIPES: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;
const FLAGS: [&str; 17] = [
    "--headless=new",
    "--remote-debugging-pipe",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-background-networking",
    "--disable-breakpad",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-sync",
    "--force-color-profile=srgb",
    "--hide-scrollbars",
    "--metrics-recording-only",
    "--mute-audio",
    "--password-store=basic",
    "--webrtc-ip-handling-policy=disable_non_proxied_udp",
    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
];

const BLANK: &str = "about:blank";
const RESOLVE_NOTHING: &str = "--host-resolver-rules=MAP * ~NOTFOUND";
const RESOLVE_PROXY_ONLY: &str = "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1";
const PROXY_BYPASS_NONE: &str = "--proxy-bypass-list=<-loopback>";

const COMMON: &str = include_str!("browser/common.js");
const AUDIT: &str = include_str!("browser/audit.js");
const FACTS: &str = include_str!("browser/facts.js");
const SETTLE: &str = include_str!("browser/settle.js");
const VITALS: &str = include_str!("browser/vitals.js");
const TOUR: &str = include_str!("browser/tour.js");
const AXE: &str = include_str!("browser/axe.js");
const HEIGHT: &str = "return document.documentElement.scrollHeight;";

const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

struct Size {
    viewport: crate::proto::DesignViewport,
    label: &'static str,
    width: u32,
    height: u32,
}

const SIZES: [Size; 2] = [
    Size {
        viewport: crate::proto::DesignViewport::Desktop,
        label: "desktop",
        width: 1_280,
        height: 800,
    },
    Size {
        viewport: crate::proto::DesignViewport::Mobile,
        label: "mobile",
        width: 390,
        height: 844,
    },
];

#[derive(Debug, Clone, PartialEq)]
pub struct Captured {
    pub page: crate::proto::RenderedPage,
    pub outline: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub area: String,
    pub rule: String,
    pub element: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    pub viewport: &'static str,
    pub name: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub items: Vec<Item>,
    pub measures: Vec<Measure>,
    pub about: String,
    pub screens: Vec<crate::proto::RenderedScreen>,
}

#[derive(Debug, Default)]
struct Request {
    kind: String,
    address: String,
    started: f64,
    seconds: Option<f64>,
    bytes: f64,
    problem: Option<String>,
}

#[derive(Debug, Default)]
struct Traffic {
    requests: std::collections::BTreeMap<String, Request>,
    headers: serde_json::Value,
}

impl Traffic {
    fn note(&mut self, message: &serde_json::Value) {
        let event = &message["params"];
        let Some(id) = event["requestId"].as_str() else {
            return;
        };
        let at = event["timestamp"].as_f64().unwrap_or_default();
        if message["method"] == "Network.requestWillBeSent" {
            let address = event["request"]["url"].as_str().unwrap_or_default();
            if self.requests.len() < REQUESTS_MAX && address.starts_with("http") {
                let request = Request {
                    kind: event["type"].as_str().unwrap_or_default().to_owned(),
                    address: address.to_owned(),
                    started: at,
                    ..Request::default()
                };
                self.requests.insert(id.to_owned(), request);
            }
            return;
        }
        let Some(request) = self.requests.get_mut(id) else {
            return;
        };
        match message["method"].as_str() {
            Some("Network.responseReceived") => {
                let response = &event["response"];
                let status = response["status"].as_u64().unwrap_or_default();
                if status >= 400 {
                    request.problem = Some(format!("answered {status}"));
                }
                if request.kind == "Document" && self.headers.is_null() {
                    self.headers = response["headers"].clone();
                }
            },
            Some("Network.loadingFinished") => {
                request.bytes = event["encodedDataLength"].as_f64().unwrap_or_default();
                request.seconds = Some(at - request.started);
            },
            Some("Network.loadingFailed") if event["canceled"] != true => {
                let why = event["errorText"].as_str().unwrap_or("no reason");
                request.problem.get_or_insert_with(|| format!("failed: {why}"));
            },
            _ => {},
        }
    }

    fn measures(&self) -> [(&'static str, f64); 6] {
        let kilobytes = |kind: Option<&str>| {
            let wanted = self
                .requests
                .values()
                .filter(|request| kind.is_none_or(|kind| request.kind == kind));
            (wanted.map(|request| request.bytes).sum::<f64>() / 1_024.0).round()
        };
        let count = u32::try_from(self.requests.len()).unwrap_or(u32::MAX);
        [
            ("requests", count.into()),
            ("transfer_kb", kilobytes(None)),
            ("script_kb", kilobytes(Some("Script"))),
            ("style_kb", kilobytes(Some("Stylesheet"))),
            ("image_kb", kilobytes(Some("Image"))),
            ("font_kb", kilobytes(Some("Font"))),
        ]
    }

    fn slowest(&self) -> String {
        let mut finished: Vec<(&Request, f64)> = self
            .requests
            .values()
            .filter_map(|request| Some((request, request.seconds?)))
            .collect();
        finished.sort_by(|(_, one), (_, other)| other.total_cmp(one));
        let lines: Vec<String> = finished
            .iter()
            .take(SLOWEST_SHOWN)
            .map(|(request, seconds)| {
                let (address, kind) = (without_query(&request.address), &request.kind);
                let (took, size) = (seconds * 1_000.0, request.bytes / 1_024.0);
                format!("- {address}: {kind}, {took:.0} ms, {size:.0} KB")
            })
            .collect();
        lines.join("\n")
    }

    fn items(&self) -> Vec<Item> {
        let broken = self.requests.values().filter_map(|request| {
            let detail = request.problem.clone()?;
            let element = without_query(&request.address).to_owned();
            Some(Item { area: "broken".to_owned(), rule: "request".to_owned(), element, detail })
        });
        let mut items: Vec<Item> = broken.take(BROKEN_MAX).collect();
        let Some(headers) = self.headers.as_object() else {
            return items;
        };
        let find = |name: &str| {
            let found = headers.iter().find(|(header, _)| header.eq_ignore_ascii_case(name));
            found.and_then(|(_, value)| value.as_str()).unwrap_or_default()
        };
        let policy = find("content-security-policy");
        for (header, is_missing) in [
            ("Content-Security-Policy", policy.is_empty()),
            ("Strict-Transport-Security", find("strict-transport-security").is_empty()),
            ("X-Content-Type-Options", find("x-content-type-options").is_empty()),
            ("Referrer-Policy", find("referrer-policy").is_empty()),
            (
                "frame-ancestors or X-Frame-Options",
                !policy.contains("frame-ancestors") && find("x-frame-options").is_empty(),
            ),
        ] {
            if is_missing {
                items.push(Item {
                    area: "security".to_owned(),
                    rule: "header".to_owned(),
                    element: header.to_owned(),
                    detail: "is missing from the answer of the page".to_owned(),
                });
            }
        }
        items
    }
}

fn without_query(address: &str) -> &str {
    address.split(['?', '#']).next().unwrap_or_default()
}

fn items(found: &serde_json::Value) -> Result<Vec<Item>, Error> {
    let items = found.as_array().ok_or(Error::Answer("items"))?;
    Ok(items
        .iter()
        .map(|item| {
            let text = |name: &str| item[name].as_str().unwrap_or_default().to_owned();
            Item {
                area: text("area"),
                rule: text("rule"),
                element: text("element"),
                detail: text("detail"),
            }
        })
        .collect())
}

#[derive(Debug)]
pub enum Error {
    WorkDir(std::io::Error),
    NotStarted(std::io::Error),
    Pipe(std::io::Error),
    Closed,
    TooSlow,
    Refused(String),
    Answer(&'static str),
    PageStatus(u64),
    AxeScript(std::io::Error),
    BlockedUrl(&'static str),
    Proxy(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WorkDir(error) => write!(formatter, "failed to make a work folder: {error}"),
            Self::NotStarted(error) => write!(formatter, "the browser didn't start: {error}"),
            Self::Pipe(error) => write!(formatter, "lost touch with the browser: {error}"),
            Self::Closed => formatter.write_str("the browser closed its pipe"),
            Self::TooSlow => formatter.write_str("the browser took too long"),
            Self::Refused(message) => write!(formatter, "the browser refused: {message}"),
            Self::Answer(what) => write!(formatter, "the browser gave no {what}"),
            Self::AxeScript(error) => write!(formatter, "failed to read axe-core: {error}"),
            Self::PageStatus(status) => write!(formatter, "the page answered {status}"),
            Self::BlockedUrl(reason) => write!(formatter, "the address can't be opened: {reason}"),
            Self::Proxy(error) => write!(formatter, "the browser's proxy didn't start: {error}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Rendering<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

pub trait Browser: Send + Sync {
    fn capture<'a>(&'a self, url: &'a str) -> Rendering<'a, Captured>;

    fn visit<'a>(&'a self, url: &'a str) -> Rendering<'a, Seen>;

    fn render<'a>(
        &'a self,
        html: &'a str,
        css: &'a str,
    ) -> Rendering<'a, crate::proto::RenderedVariant>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Network {
    Open,
    Cut,
}

#[derive(Clone)]
pub struct Chrome {
    binary: String,
    environment: crate::harness::Environment,
    work_root: std::sync::Arc<crate::work_dir::WorkRoot>,
    axe: Option<String>,
    policy: crate::proxy::Policy,
}

struct Session {
    stdin: tokio::process::ChildStdin,
    stdout: tokio::io::BufReader<tokio::process::ChildStdout>,
    child: tokio::process::Child,
    _group: crate::process::Group,
    _profile: crate::work_dir::WorkDir,
    _proxy: Option<crate::proxy::EgressProxy>,
    last_id: u64,
    tab: Option<String>,
    has_loaded: bool,
    traffic: Option<Traffic>,
    received: Vec<u8>,
}

impl Session {
    async fn send(&mut self, method: &str, parameters: serde_json::Value) -> Result<u64, Error> {
        self.last_id += 1;
        let mut message =
            serde_json::json!({ "id": self.last_id, "method": method, "params": parameters });
        if let Some(tab) = &self.tab {
            message["sessionId"] = tab.as_str().into();
        }
        let mut bytes = message.to_string().into_bytes();
        bytes.push(0);
        self.stdin.write_all(&bytes).await.map_err(Error::Pipe)?;
        self.stdin.flush().await.map_err(Error::Pipe)?;
        Ok(self.last_id)
    }

    async fn receive(&mut self) -> Result<serde_json::Value, Error> {
        let room = MESSAGE_BYTES_MAX.saturating_sub(self.received.len());
        let mut limited = (&mut self.stdout).take(u64::try_from(room).unwrap_or(u64::MAX));
        limited.read_until(0, &mut self.received).await.map_err(Error::Pipe)?;
        let mut bytes = std::mem::take(&mut self.received);
        if bytes.pop() != Some(0) {
            return Err(Error::Closed);
        }
        let message: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| Error::Answer("JSON"))?;
        if let Some(traffic) = &mut self.traffic {
            traffic.note(&message);
        }
        if message["method"] == "Page.loadEventFired" {
            self.has_loaded = true;
        }
        if message["method"] == "Page.javascriptDialogOpening" {
            let no = serde_json::json!({ "accept": false });
            self.send("Page.handleJavaScriptDialog", no).await?;
        }
        Ok(message)
    }

    async fn call(
        &mut self,
        method: &str,
        parameters: serde_json::Value,
    ) -> Result<serde_json::Value, Error> {
        let id = self.send(method, parameters).await?;
        loop {
            let mut message = self.receive().await?;
            if message["id"] != id {
                continue;
            }
            if let Some(error) = message.get("error") {
                let why = error["message"].as_str().unwrap_or("no reason");
                return Err(Error::Refused(format!("{method}: {why}")));
            }
            return Ok(message["result"].take());
        }
    }

    async fn open_tab(&mut self) -> Result<String, Error> {
        let denied = serde_json::json!({ "behavior": "deny" });
        self.call("Browser.setDownloadBehavior", denied).await?;
        let blank = serde_json::json!({ "url": BLANK });
        let target = self.call("Target.createTarget", blank).await?;
        let target = target["targetId"].as_str().ok_or(Error::Answer("tab"))?.to_owned();
        let attach = serde_json::json!({ "targetId": target, "flatten": true });
        let attached = self.call("Target.attachToTarget", attach).await?;
        self.tab = Some(attached["sessionId"].as_str().ok_or(Error::Answer("session"))?.to_owned());
        self.call("Page.enable", serde_json::json!({})).await?;
        let tree = self.call("Page.getFrameTree", serde_json::json!({})).await?;
        let frame = tree["frameTree"]["frame"]["id"].as_str().ok_or(Error::Answer("frame"))?;
        Ok(frame.to_owned())
    }

    async fn resize(&mut self, size: &Size) -> Result<(), Error> {
        let metrics = serde_json::json!({
            "width": size.width,
            "height": size.height,
            "deviceScaleFactor": 1,
            "mobile": size.viewport == crate::proto::DesignViewport::Mobile,
        });
        self.call("Emulation.setDeviceMetricsOverride", metrics).await?;
        Ok(())
    }

    async fn visit(&mut self, page: crate::proxy::PageUrl<'_>) -> Result<(), Error> {
        self.navigate(page.as_str()).await
    }

    async fn visit_blank(&mut self) -> Result<(), Error> {
        self.navigate(BLANK).await
    }

    async fn navigate(&mut self, url: &str) -> Result<(), Error> {
        self.has_loaded = false;
        let visited = self.call("Page.navigate", serde_json::json!({ "url": url })).await?;
        if let Some(why) = visited["errorText"].as_str().filter(|why| !why.is_empty()) {
            return Err(Error::Refused(format!("the page didn't open: {why}")));
        }
        if visited["loaderId"].is_null() {
            return Ok(());
        }
        let loaded = async {
            while !self.has_loaded {
                self.receive().await?;
            }
            Ok(())
        };
        if let Ok(loaded) = tokio::time::timeout(LOAD_MAX, loaded).await {
            return loaded;
        }
        tracing::warn!("a page is still loading, so it is captured as it is");
        Ok(())
    }

    async fn evaluate(&mut self, frame: &str, body: &str) -> Result<serde_json::Value, Error> {
        let world = serde_json::json!({ "frameId": frame, "worldName": "garimpo" });
        let world = self.call("Page.createIsolatedWorld", world).await?;
        let expression =
            format!("(async () => {{\nconst HEIGHT_MAX = {HEIGHT_MAX};\n{body}\n}})()");
        let evaluate = serde_json::json!({
            "expression": expression,
            "contextId": world["executionContextId"],
            "awaitPromise": true,
            "returnByValue": true,
        });
        let mut evaluated = self.call("Runtime.evaluate", evaluate).await?;
        if let Some(thrown) = evaluated.get("exceptionDetails") {
            let why = &thrown["exception"]["description"];
            return Err(Error::Refused(why.as_str().unwrap_or("a script failed").to_owned()));
        }
        Ok(evaluated["result"]["value"].take())
    }

    async fn screenshot(
        &mut self,
        size: &Size,
        page_height: u64,
    ) -> Result<crate::proto::RenderedScreen, Error> {
        let full = u32::try_from(page_height).unwrap_or(HEIGHT_MAX).clamp(size.height, HEIGHT_MAX);
        for height in [full, size.height] {
            for quality in QUALITIES {
                let request = serde_json::json!({
                    "format": "webp",
                    "quality": quality,
                    "captureBeyondViewport": true,
                    "clip": {
                        "x": 0, "y": 0, "width": size.width, "height": height, "scale": 1
                    },
                });
                let shot = self.call("Page.captureScreenshot", request).await?;
                let data = shot["data"].as_str().ok_or(Error::Answer("screenshot"))?;
                let image_webp = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|_| Error::Answer("screenshot in base64"))?;
                if image_webp.len() <= IMAGE_BYTES_MAX {
                    return Ok(crate::proto::RenderedScreen {
                        viewport: size.viewport.into(),
                        width: size.width,
                        height,
                        image_webp,
                    });
                }
            }
        }
        Err(Error::Answer("screenshot of a bounded size"))
    }

    async fn close(mut self) {
        self.tab = None;
        let closing = async {
            if self.send("Browser.close", serde_json::json!({})).await.is_ok() {
                while self.receive().await.is_ok() {}
                drop(self.child.wait().await);
            }
        };
        if tokio::time::timeout(CLOSE_MAX, closing).await.is_err() {
            tracing::warn!("the browser didn't close in time, so it is killed");
        }
    }
}

struct Checked {
    items: Vec<Item>,
    about: String,
}

fn document(html: &str, css: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <style>{css}</style></head><body>{html}</body></html>"
    )
}

async fn bounded<T>(work: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
    tokio::time::timeout(RENDER_MAX, work).await.unwrap_or(Err(Error::TooSlow))
}

impl Chrome {
    pub fn new(
        binary: String,
        environment: crate::harness::Environment,
        work_root: impl Into<std::sync::Arc<crate::work_dir::WorkRoot>>,
    ) -> Self {
        Self {
            binary,
            environment,
            work_root: work_root.into(),
            axe: None,
            policy: crate::proxy::Policy::default(),
        }
    }

    #[cfg(feature = "testing")]
    #[must_use]
    pub fn with_test_targets(mut self, targets: &[std::net::SocketAddr]) -> Self {
        self.policy = crate::proxy::Policy::with_test_targets(targets);
        self
    }

    pub fn with_axe(mut self, script: &std::path::Path) -> Result<Self, Error> {
        let too_big = || std::io::Error::other("it is over 4 MiB");
        let bytes = std::fs::metadata(script).map_err(Error::AxeScript)?.len();
        if bytes > AXE_BYTES_MAX {
            return Err(Error::AxeScript(too_big()));
        }
        self.axe = Some(std::fs::read_to_string(script).map_err(Error::AxeScript)?);
        Ok(self)
    }

    async fn start(&self, network: Network) -> Result<Session, Error> {
        let profile = crate::work_dir::WorkDir::new(&self.work_root).map_err(Error::WorkDir)?;
        let proxy = match network {
            Network::Open => Some(
                crate::proxy::EgressProxy::start(self.policy.clone())
                    .await
                    .map_err(Error::Proxy)?,
            ),
            Network::Cut => None,
        };
        let mut command = tokio::process::Command::new("/bin/sh");
        self.environment.apply_away_from_home(&mut command, profile.path());
        command.args(["-c", SPEAK_OVER_PIPES, &self.binary]).args(FLAGS);
        match &proxy {
            Some(egress) => {
                command
                    .arg(format!("--proxy-server=http://127.0.0.1:{}", egress.port()))
                    .arg(PROXY_BYPASS_NONE)
                    .arg(RESOLVE_PROXY_ONLY);
            },
            None => {
                command.arg(RESOLVE_NOTHING);
            },
        }
        command
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .current_dir(profile.path());
        let (mut child, group) = crate::process::spawn(&mut command).map_err(Error::NotStarted)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            unreachable!("both pipes are asked for at the spawn");
        };
        Ok(Session {
            stdin,
            stdout: tokio::io::BufReader::new(stdout),
            child,
            _group: group,
            _profile: profile,
            _proxy: proxy,
            last_id: 0,
            tab: None,
            has_loaded: false,
            traffic: None,
            received: Vec::new(),
        })
    }

    pub async fn check(&self) -> Result<String, Error> {
        bounded(async {
            let mut session = self.start(Network::Cut).await?;
            let version = session.call("Browser.getVersion", serde_json::json!({})).await?;
            session.close().await;
            Ok(version["product"].as_str().ok_or(Error::Answer("version"))?.to_owned())
        })
        .await
    }

    async fn capture_page(&self, url: &str) -> Result<Captured, Error> {
        let page = crate::proxy::PageUrl::parse(url, &self.policy).map_err(Error::BlockedUrl)?;
        let mut session = self.start(Network::Open).await?;
        let frame = session.open_tab().await?;
        let mut screens = Vec::with_capacity(SIZES.len());
        let mut facts = None;
        for size in &SIZES {
            session.resize(size).await?;
            session.visit(page).await?;
            let settled = session.evaluate(&frame, SETTLE).await?;
            let status = settled["status"].as_u64().unwrap_or(0);
            if status >= 400 {
                return Err(Error::PageStatus(status));
            }
            if facts.is_none() {
                let script = format!("{COMMON}\n{AUDIT}\n{FACTS}");
                facts = Some(session.evaluate(&frame, &script).await?);
            }
            let height = settled["height"].as_u64().ok_or(Error::Answer("height"))?;
            screens.push(session.screenshot(size, height).await?);
        }
        session.close().await;
        let facts = facts.ok_or(Error::Answer("facts"))?;
        let mut outline = facts["outline"].as_str().unwrap_or_default().to_owned();
        outline.truncate(outline.floor_char_boundary(OUTLINE_BYTES_MAX));
        let facts_json = facts["system"].to_string();
        Ok(Captured { page: crate::proto::RenderedPage { facts_json, screens }, outline })
    }

    async fn tour_page(&self, url: &str) -> Result<Seen, Error> {
        let page = crate::proxy::PageUrl::parse(url, &self.policy).map_err(Error::BlockedUrl)?;
        let mut session = self.start(Network::Open).await?;
        let frame = session.open_tab().await?;
        session.call("Network.enable", serde_json::json!({})).await?;
        let off = serde_json::json!({ "cacheDisabled": true });
        session.call("Network.setCacheDisabled", off).await?;
        let mut seen =
            Seen { items: Vec::new(), measures: Vec::new(), about: String::new(), screens: vec![] };
        for size in &SIZES {
            let is_first = seen.screens.is_empty();
            session.visit_blank().await?;
            session.resize(size).await?;
            session.traffic = Some(Traffic::default());
            session.visit(page).await?;
            let vitals = session.evaluate(&frame, VITALS).await?;
            let settled = session.evaluate(&frame, SETTLE).await?;
            let status = settled["status"].as_u64().unwrap_or(0);
            if status >= 400 {
                return Err(Error::PageStatus(status));
            }
            let traffic = session.traffic.take().unwrap_or_default();
            let mut found = self.check_page(&mut session, &frame, is_first).await?;
            let mut measure = |name: &str, value: f64| {
                let name = name.to_owned();
                seen.measures.push(Measure { viewport: size.label, name, value });
            };
            for (name, value) in vitals.as_object().ok_or(Error::Answer("vitals"))? {
                if let Some(value) = value.as_f64() {
                    measure(name, value);
                }
            }
            for (name, value) in traffic.measures() {
                measure(name, value);
            }
            if is_first {
                seen.about = format!("{}\nslowest requests:\n{}", found.about, traffic.slowest());
                found.items.extend(traffic.items());
            }
            for item in found.items {
                let is_known =
                    |known: &Item| (&known.rule, &known.element) == (&item.rule, &item.element);
                if item.area == "element" || !seen.items.iter().any(is_known) {
                    seen.items.push(item);
                }
            }
            let height = settled["height"].as_u64().ok_or(Error::Answer("height"))?;
            seen.screens.push(session.screenshot(size, height).await?);
        }
        session.close().await;
        Ok(seen)
    }

    async fn check_page(
        &self,
        session: &mut Session,
        frame: &str,
        is_first: bool,
    ) -> Result<Checked, Error> {
        let has_axe = self.axe.is_some();
        let script = format!(
            "const IS_FIRST = {is_first};\nconst HAS_AXE = {has_axe};\n{COMMON}\n{AUDIT}\n{TOUR}"
        );
        let checked = session.evaluate(frame, &script).await?;
        let mut found = Vec::new();
        if let Some(axe) = &self.axe {
            found.extend(items(&session.evaluate(frame, &format!("{axe}\n{AXE}")).await?)?);
        }
        found.extend(items(&checked["items"])?);
        let about = checked["about"].as_str().unwrap_or_default().to_owned();
        Ok(Checked { items: found, about })
    }

    async fn render_variant(
        &self,
        html: &str,
        css: &str,
    ) -> Result<crate::proto::RenderedVariant, Error> {
        let mut session = self.start(Network::Cut).await?;
        let frame = session.open_tab().await?;
        let off = serde_json::json!({ "value": true });
        session.call("Emulation.setScriptExecutionDisabled", off).await?;
        let mut screens = Vec::with_capacity(SIZES.len());
        let mut findings = Vec::new();
        for size in &SIZES {
            session.resize(size).await?;
            let content = serde_json::json!({ "frameId": frame, "html": document(html, css) });
            session.call("Page.setDocumentContent", content).await?;
            tokio::time::sleep(DRAW_WAIT).await;
            let height = session.evaluate(&frame, HEIGHT).await?;
            let script = format!("{COMMON}\n{AUDIT}\nreturn audit();");
            let mut found = session.evaluate(&frame, &script).await?;
            for finding in found.as_array_mut().ok_or(Error::Answer("findings"))? {
                finding["viewport"] = size.label.into();
                findings.push(finding.take());
            }
            let height = height.as_u64().ok_or(Error::Answer("height"))?;
            screens.push(session.screenshot(size, height).await?);
        }
        session.close().await;
        let findings_json = serde_json::Value::from(findings).to_string();
        Ok(crate::proto::RenderedVariant { findings_json, screens })
    }
}

impl Browser for Chrome {
    fn capture<'a>(&'a self, url: &'a str) -> Rendering<'a, Captured> {
        Box::pin(bounded(self.capture_page(url)))
    }

    fn visit<'a>(&'a self, url: &'a str) -> Rendering<'a, Seen> {
        Box::pin(bounded(self.tour_page(url)))
    }

    fn render<'a>(
        &'a self,
        html: &'a str,
        css: &'a str,
    ) -> Rendering<'a, crate::proto::RenderedVariant> {
        Box::pin(bounded(self.render_variant(html, css)))
    }
}
