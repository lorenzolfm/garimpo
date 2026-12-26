use std::io::Read as _;
use std::io::Write as _;
use tower::ServiceExt as _;

type Seen = garimpo_analyst::browser::Seen;
type Outcome = garimpo_analyst::harness::Outcome;

const RECORDINGS: [(&str, &str); features::loops::templates::ALL.len()] = [
    ("ux-review", include_str!("../../examples/loops/recordings/ux-review.json")),
    ("accessibility", include_str!("../../examples/loops/recordings/accessibility.json")),
    ("web-performance", include_str!("../../examples/loops/recordings/web-performance.json")),
    ("competitor-parity", include_str!("../../examples/loops/recordings/competitor-parity.json")),
    ("marketing-growth", include_str!("../../examples/loops/recordings/marketing-growth.json")),
    ("product-analytics", include_str!("../../examples/loops/recordings/product-analytics.json")),
    ("content-copy", include_str!("../../examples/loops/recordings/content-copy.json")),
    ("better-page", include_str!("../../examples/loops/recordings/better-page.json")),
    ("trustworthy-tests", include_str!("../../examples/loops/recordings/trustworthy-tests.json")),
    ("reliability", include_str!("../../examples/loops/recordings/reliability.json")),
    ("security", include_str!("../../examples/loops/recordings/security.json")),
    ("code-health", include_str!("../../examples/loops/recordings/code-health.json")),
    ("ci-speed", include_str!("../../examples/loops/recordings/ci-speed.json")),
    ("alert-quality", include_str!("../../examples/loops/recordings/alert-quality.json")),
];

const PLANTED: [(&str, &[&str]); features::loops::templates::ALL.len()] = [
    ("ux-review", &["account", "guest"]),
    ("accessibility", &["contrast", "label"]),
    ("web-performance", &["app.js", "script", "search"]),
    ("competitor-parity", &["guest", "account", "returns"]),
    ("marketing-growth", &["headline", "title", "description"]),
    ("product-analytics", &["account"]),
    ("content-copy", &["portug", "synergy", "sinergia"]),
    ("better-page", &["account", "guest", "form"]),
    ("trustworthy-tests", &["an_idle_cart_expires"]),
    ("reliability", &["database", "connection", "pool"]),
    ("security", &["rustsec-2099-0001", "sign-in", "panparser"]),
    ("code-health", &["coupon"]),
    ("ci-speed", &["image", "cache"]),
    ("alert-quality", &["cpu"]),
];

const LOOPS: &str = include_str!("../../examples/loops/panfold.toml");
const CI: &str = include_str!("../../examples/loops/ci.sql");
const SHOP: &str = "https://shop.example";
const RIVAL: &str = "https://rival.example";
const REPLAY_MAX: std::time::Duration = std::time::Duration::from_secs(60);
const RECORD_MAX: std::time::Duration = std::time::Duration::from_mins(30);

struct Bench {
    loops: crate::serve::loops_tests::Bench,
    loop_id: String,
}

async fn add_worker(pool: &database::Pool) {
    let pairing = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            pool,
            &database::types::ci::Labels::parse(Vec::new()).unwrap(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_mins(10),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    let paired = database::within(
        database::Budget::of(1),
        features::ci_workers::pair_worker(
            pool,
            pairing.token.as_str(),
            database::types::WorkerName::try_from("builder").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: 8.try_into().unwrap(),
                memory_mib: 16_384.try_into().unwrap(),
                disk_free_mib: 100_000.try_into().unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                true,
                false,
            ),
            database::types::ci::Labels::parse(Vec::new()).unwrap(),
            database::types::ci::MaxConcurrency::try_new(2).unwrap(),
            true,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(paired, features::ci_workers::PairOutcome::Paired { .. }));
}

impl Bench {
    async fn start(template: &str) -> Self {
        let loops = Box::pin(crate::serve::loops_tests::Bench::start()).await;
        let client = &loops.analyses.signals.client;
        client
            .batch_execute(
                "DELETE FROM runs WHERE project_id = (SELECT id FROM projects WHERE slug = 'elo');
                 UPDATE projects SET slug = 'panfold' WHERE slug = 'elo';
                 UPDATE project_observability SET service_names = ARRAY['panfold']
                  WHERE project_id = (SELECT id FROM projects WHERE slug = 'panfold')",
            )
            .await
            .unwrap();
        add_worker(loops.pool()).await;
        client.batch_execute(CI).await.unwrap();
        for project in features::loops::setup::parse(LOOPS).unwrap() {
            let applying = features::loops::setup::apply(loops.pool(), &project);
            let applied = database::within(database::Budget::of(1), applying).await.unwrap();
            assert!(matches!(applied, features::loops::setup::ApplyOutcome::Applied(_)));
        }
        let request = crate::proto::GetProjectLoopsRequest { project_slug: "panfold".to_owned() };
        let request = loops.analyses.with_session(request);
        let found = loops.loops.clone().get_project_loops(request).await.unwrap().into_inner();
        assert_eq!(found.loops.len(), features::loops::templates::ALL.len());
        let is_wanted = |found: &&crate::proto::Loop| {
            found.settings.as_ref().unwrap().template.as_deref() == Some(template)
        };
        let loop_id = found.loops.iter().find(is_wanted).unwrap().public_id.clone();
        Self { loops, loop_id }
    }

    async fn run(
        &self,
        harness: Box<dyn garimpo_analyst::harness::Harness>,
        browser: &dyn garimpo_analyst::browser::Browser,
        mcp_url: String,
        lasts_max: std::time::Duration,
    ) -> crate::proto::GetLoopResponse {
        self.loops.run(&self.loop_id).await.unwrap();
        let settings = garimpo_analyst::agent::Settings {
            mcp_url,
            poll_every: std::time::Duration::from_millis(20),
            retry_after: std::time::Duration::from_millis(20),
        };
        let stop = tokio_util::sync::CancellationToken::new();
        let watch = async {
            loop {
                let found = self.loops.get(&self.loop_id).await;
                if found.runs[0].finished_at.is_some() {
                    stop.cancel();
                    return found;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        };
        let harnesses = [harness];
        let analyst = &self.loops.analyses.analyst;
        let work =
            garimpo_analyst::agent::work(analyst, &harnesses, Some(browser), &settings, &stop);
        let both = async { tokio::join!(work, watch) };
        let (worked, found) = tokio::time::timeout(lasts_max, Box::pin(both)).await.unwrap();
        worked.unwrap();
        found
    }
}

fn kept(found: &crate::proto::GetLoopResponse) -> serde_json::Value {
    let titles: Vec<&str> =
        found.suggestions.iter().map(|suggestion| suggestion.title.as_str()).collect();
    let rejections: Vec<String> = found.runs[0]
        .rejections
        .iter()
        .map(|rejection| format!("{}: {}", rejection.reason().as_str_name(), rejection.title))
        .collect();
    serde_json::json!({ "suggestions": titles, "rejections": rejections })
}

fn texts(list: &serde_json::Value) -> Vec<String> {
    let texts = list.as_array().unwrap().iter();
    let mut texts: Vec<String> = texts.map(|text| text.as_str().unwrap().to_owned()).collect();
    texts.sort();
    texts
}

#[derive(Debug, Clone, PartialEq)]
struct Upstream {
    key: String,
    end: i64,
    body: String,
}

fn seconds(text: &str) -> i64 {
    let format = &time::format_description::well_known::Rfc3339;
    time::OffsetDateTime::parse(text, format)
        .map_or_else(|_| text.parse().unwrap(), time::OffsetDateTime::unix_timestamp)
}

fn key_of(target: &str) -> (String, i64) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut pairs: std::collections::BTreeMap<String, String> = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (name.to_owned(), crate::serve::signals_tests::decoded(value)))
        .collect();
    let end = pairs.remove("end").or_else(|| pairs.remove("time"));
    let end = end.map_or(0, |end| seconds(&end));
    let window = pairs.remove("start").map_or(0, |start| end - seconds(&start));
    (format!("{path} {window} {}", serde_json::json!(pairs)), end)
}

struct Replayed {
    recording: serde_json::Value,
    router: axum::Router,
}

impl garimpo_analyst::harness::Harness for Replayed {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn run<'a>(
        &'a self,
        ask: &'a garimpo_analyst::harness::Ask<'a>,
        _: tokio_util::sync::CancellationToken,
    ) -> garimpo_analyst::harness::Running<'a> {
        Box::pin(async move {
            let mut answer = self.recording["answer"].to_string();
            for call in self.recording["calls"].as_array().unwrap() {
                let (tool, arguments) = (call["tool"].as_str().unwrap(), call["arguments"].clone());
                let called = crate::serve::mcp_tests::call_tool(
                    &self.router,
                    ask.mcp_token,
                    tool,
                    arguments,
                );
                let read = crate::serve::mcp_tests::tool_json(&called.await);
                if let Some(old) = call["result_id"].as_str() {
                    answer = answer.replace(old, read["result_id"].as_str().unwrap());
                }
            }
            let usage = garimpo_analyst::harness::Usage {
                model: self.recording["model"].as_str().map(str::to_owned),
                input_tokens: self.recording["input_tokens"].as_u64().unwrap(),
                output_tokens: self.recording["output_tokens"].as_u64().unwrap(),
                cost_microusd: None,
            };
            Outcome::Answered { result_json: answer, usage, pause: None }
        })
    }
}

struct Pictures {
    recording: serde_json::Value,
    drawn: std::sync::atomic::AtomicUsize,
}

impl Pictures {
    fn page(&self, url: &str) -> serde_json::Value {
        let pages = self.recording["pages"].as_array().unwrap();
        pages.iter().find(|page| page["url"] == url).unwrap().clone()
    }
}

fn seen(page: &serde_json::Value) -> Seen {
    let text = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
    let items = page["items"].as_array().unwrap().iter();
    let measures = page["measures"].as_array().unwrap().iter();
    Seen {
        items: items
            .map(|item| garimpo_analyst::browser::Item {
                area: text(&item[0]),
                rule: text(&item[1]),
                element: text(&item[2]),
                detail: text(&item[3]),
            })
            .collect(),
        measures: measures
            .map(|measure| garimpo_analyst::browser::Measure {
                viewport: if measure[0] == "mobile" { "mobile" } else { "desktop" },
                name: text(&measure[1]),
                value: measure[2].as_f64().unwrap(),
            })
            .collect(),
        about: text(&page["about"]),
        screens: crate::serve::designs_tests::screens(1),
    }
}

impl garimpo_analyst::browser::Browser for Pictures {
    fn capture<'a>(
        &'a self,
        url: &'a str,
    ) -> garimpo_analyst::browser::Rendering<'a, garimpo_analyst::browser::Captured> {
        let page = self.page(url);
        Box::pin(std::future::ready(Ok(garimpo_analyst::browser::Captured {
            page: garimpo_analyst::proto::RenderedPage {
                facts_json: page["facts_json"].as_str().unwrap().to_owned(),
                screens: crate::serve::designs_tests::screens(1),
            },
            outline: page["outline"].as_str().unwrap().to_owned(),
        })))
    }

    fn visit<'a>(&'a self, url: &'a str) -> garimpo_analyst::browser::Rendering<'a, Seen> {
        Box::pin(std::future::ready(Ok(seen(&self.page(url)))))
    }

    fn render<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
    ) -> garimpo_analyst::browser::Rendering<'a, garimpo_analyst::proto::RenderedVariant> {
        let index = self.drawn.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Box::pin(std::future::ready(Ok(garimpo_analyst::proto::RenderedVariant {
            findings_json: self.recording["drawn"][index].as_str().unwrap().to_owned(),
            screens: crate::serve::designs_tests::screens(2),
        })))
    }
}

async fn replay(template: &str) {
    let (_, recording) = RECORDINGS.iter().find(|(slug, _)| *slug == template).unwrap();
    let recording: serde_json::Value = serde_json::from_str(recording).unwrap();
    let bench = Bench::start(template).await;
    let upstream: Vec<Upstream> = recording["upstream"]
        .as_array()
        .unwrap()
        .iter()
        .map(|read| Upstream {
            key: read["key"].as_str().unwrap().to_owned(),
            end: read["end"].as_i64().unwrap(),
            body: read["body"].as_str().unwrap().to_owned(),
        })
        .collect();
    let signals = &bench.loops.analyses.signals;
    signals.grafana.relay_to(std::sync::Arc::new(move |target| {
        let (key, end) = key_of(&target);
        let mut same = upstream.iter().filter(|read| read.key == key);
        let first = same.clone().next();
        let read = same.find(|read| read.end == end).or(first);
        let answer = read.map_or((404, key), |read| (200, read.body.clone()));
        Box::pin(std::future::ready(answer))
    }));
    let harness = Replayed { recording: recording.clone(), router: signals.router.clone() };
    let pictures = Pictures { recording: recording.clone(), drawn: 0.into() };
    let mcp_url = "http://garimpo.test/mcp".to_owned();
    let found = bench.run(Box::new(harness), &pictures, mcp_url, REPLAY_MAX).await;

    assert_eq!(found.runs[0].state(), crate::proto::AnalysisState::Completed, "{found:?}");
    let (kept, recorded) = (kept(&found), &recording["kept"]);
    for list in ["suggestions", "rejections"] {
        assert_eq!(texts(&kept[list]), texts(&recorded[list]), "{template}");
    }
    let mut said = String::new();
    for suggestion in &found.suggestions {
        let detail = bench.loops.detail(&suggestion.public_id).await;
        assert!(detail.options.len() >= 2, "{template}: {}", suggestion.title);
        let cited = detail.signals.len() + detail.runs.len() + detail.pages.len();
        assert!(cited > 0 || detail.design.is_some(), "{template}: {}", suggestion.title);
        said.push_str(&format!("{}\n{}\n", suggestion.title, suggestion.problem).to_lowercase());
    }
    let (_, planted) = PLANTED.iter().find(|(slug, _)| *slug == template).unwrap();
    assert!(planted.iter().any(|word| said.contains(word)), "{template} misses it: {said}");
    bench.loops.analyses.signals.closer.close();
}

#[test]
fn each_template_has_a_recording() {
    for (index, template) in features::loops::templates::ALL.iter().enumerate() {
        assert_eq!(template.slug, RECORDINGS[index].0);
        assert_eq!(template.slug, PLANTED[index].0);
    }
}

macro_rules! replays {
    ($($name:ident: $slug:literal,)*) => {
        $(
            #[tokio::test]
            async fn $name() {
                Box::pin(replay($slug)).await;
            }
        )*
    };
}

replays! {
    a_ux_review_finds_the_planted_friction: "ux-review",
    an_accessibility_review_finds_the_planted_flaws: "accessibility",
    a_performance_review_finds_the_heavy_script: "web-performance",
    a_parity_review_finds_the_planted_gap: "competitor-parity",
    a_growth_review_finds_the_vague_landing_page: "marketing-growth",
    product_analytics_find_the_planted_drop: "product-analytics",
    a_copy_review_finds_the_stiff_texts: "content-copy",
    a_better_page_is_drawn: "better-page",
    a_test_review_finds_the_flaky_test: "trustworthy-tests",
    a_reliability_review_finds_the_full_pool: "reliability",
    a_security_review_finds_the_advisory: "security",
    a_health_review_finds_the_costly_file: "code-health",
    a_speed_review_finds_the_missed_cache: "ci-speed",
    an_alert_review_finds_the_noisy_alert: "alert-quality",
}

#[derive(Clone, Default)]
struct Notes(std::sync::Arc<std::sync::Mutex<Noted>>);

#[derive(Default)]
struct Noted {
    pages: Vec<serde_json::Value>,
    drawn: Vec<String>,
    calls: Vec<serde_json::Value>,
    upstream: Vec<Upstream>,
    answer: Option<(String, garimpo_analyst::harness::Usage)>,
}

struct RealClaude {
    claude: garimpo_analyst::claude::Claude,
    notes: Notes,
}

impl garimpo_analyst::harness::Harness for RealClaude {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn run<'a>(
        &'a self,
        ask: &'a garimpo_analyst::harness::Ask<'a>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> garimpo_analyst::harness::Running<'a> {
        Box::pin(async move {
            let outcome = self.claude.run(ask, cancel).await;
            match &outcome {
                Outcome::Answered { result_json, usage, .. } => {
                    let answer = (result_json.clone(), usage.clone());
                    self.notes.0.lock().unwrap().answer = Some(answer);
                },
                other => panic!("claude gave no answer: {other:?}"),
            }
            outcome
        })
    }
}

struct RealChrome {
    chrome: garimpo_analyst::browser::Chrome,
    shop: String,
    rival: String,
    notes: Notes,
}

impl RealChrome {
    fn local(&self, url: &str) -> String {
        url.replace(SHOP, &self.shop).replace(RIVAL, &self.rival)
    }

    fn public(&self, text: &str) -> String {
        text.replace(&self.shop, SHOP).replace(&self.rival, RIVAL)
    }
}

impl garimpo_analyst::browser::Browser for RealChrome {
    fn capture<'a>(
        &'a self,
        url: &'a str,
    ) -> garimpo_analyst::browser::Rendering<'a, garimpo_analyst::browser::Captured> {
        Box::pin(async move {
            let mut captured = self.chrome.capture(&self.local(url)).await?;
            captured.page.facts_json = self.public(&captured.page.facts_json);
            captured.outline = self.public(&captured.outline);
            self.notes.0.lock().unwrap().pages.push(serde_json::json!({
                "url": url, "facts_json": captured.page.facts_json, "outline": captured.outline,
            }));
            Ok(captured)
        })
    }

    fn visit<'a>(&'a self, url: &'a str) -> garimpo_analyst::browser::Rendering<'a, Seen> {
        Box::pin(async move {
            let mut seen = self.chrome.visit(&self.local(url)).await?;
            seen.about = self.public(&seen.about);
            for item in &mut seen.items {
                item.element = self.public(&item.element);
                item.detail = self.public(&item.detail);
            }
            let items: Vec<_> = seen
                .items
                .iter()
                .map(|item| serde_json::json!([item.area, item.rule, item.element, item.detail]))
                .collect();
            let measures: Vec<_> = seen
                .measures
                .iter()
                .map(|measure| serde_json::json!([measure.viewport, measure.name, measure.value]))
                .collect();
            self.notes.0.lock().unwrap().pages.push(serde_json::json!({
                "url": url, "items": items, "measures": measures, "about": seen.about,
            }));
            Ok(seen)
        })
    }

    fn render<'a>(
        &'a self,
        html: &'a str,
        css: &'a str,
    ) -> garimpo_analyst::browser::Rendering<'a, garimpo_analyst::proto::RenderedVariant> {
        Box::pin(async move {
            let drawn = self.chrome.render(html, css).await?;
            self.notes.0.lock().unwrap().drawn.push(drawn.findings_json.clone());
            Ok(drawn)
        })
    }
}

fn variable(name: &'static str) -> Option<String> {
    #[expect(clippy::disallowed_methods, reason = "a person gives these to the recorder")]
    let value = std::env::var(name);
    value.ok()
}

fn needed(name: &'static str) -> String {
    variable(name).unwrap_or_else(|| panic!("{name} is needed to record"))
}

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

async fn site(name: &'static str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/loops/site");
    let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
        let (path, root) = (request.uri().path().to_owned(), root.join(name));
        async move {
            let (kind, body) = match path.as_str() {
                "/app.js" => {
                    let filler = format!("window.unused = \"{}\";\n", "pan ".repeat(150_000));
                    let busy = "const end = performance.now() + 180;\n\
                                while (performance.now() < end) {}\n";
                    ("text/javascript", format!("{filler}{busy}"))
                },
                "/api/search" => {
                    tokio::time::sleep(std::time::Duration::from_millis(1_800)).await;
                    let pans = serde_json::json!([
                        { "name": "Folding pan 24 cm", "price": 49 },
                        { "name": "Folding pan 28 cm", "price": 59 },
                        { "name": "Travel pot", "price": 39 },
                    ]);
                    ("application/json", pans.to_string())
                },
                path if path.starts_with("/pan-") => {
                    let pan = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200\" \
                               height=\"140\"><rect width=\"200\" height=\"140\" fill=\"#eee\"/>\
                               <circle cx=\"90\" cy=\"70\" r=\"45\" fill=\"#444\"/>\
                               <rect x=\"130\" y=\"64\" width=\"60\" height=\"12\"/></svg>";
                    ("image/svg+xml", pan.to_owned())
                },
                path => {
                    let file = if path == "/" { "index.html" } else { &path[1..] };
                    let is_known = !file.contains("..");
                    let found = std::fs::read_to_string(root.join(file)).ok();
                    let Some(body) = found.filter(|_| is_known) else {
                        return (
                            axum::http::StatusCode::NOT_FOUND,
                            [("content-type", "text/html")],
                            "Not found".to_owned(),
                        );
                    };
                    let is_style = file.rsplit('.').next() == Some("css");
                    (if is_style { "text/css" } else { "text/html" }, body)
                },
            };
            (axum::http::StatusCode::OK, [("content-type", kind)], body)
        }
    });
    serve(app).await
}

async fn mcp(router: axum::Router, notes: Notes) -> String {
    let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
        let (router, notes) = (router.clone(), notes.clone());
        async move {
            let (parts, body) = request.into_parts();
            let asked = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            let request =
                axum::http::Request::from_parts(parts, axum::body::Body::from(asked.clone()));
            let (parts, body) = router.oneshot(request).await.unwrap().into_parts();
            let answered = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            let asked: serde_json::Value = serde_json::from_slice(&asked).unwrap_or_default();
            if asked["method"] == "tools/call" {
                let answer: serde_json::Value = serde_json::from_slice(&answered).unwrap();
                if answer["result"]["isError"] == false {
                    let read = crate::serve::mcp_tests::tool_json(&answer);
                    notes.0.lock().unwrap().calls.push(serde_json::json!({
                        "tool": asked["params"]["name"],
                        "arguments": asked["params"]["arguments"],
                        "result_id": read["result_id"],
                    }));
                }
            }
            axum::http::Response::from_parts(parts, axum::body::Body::from(answered))
        }
    });
    format!("{}/mcp", serve(app).await)
}

fn ask_store(base: &str, request: &str, body: &str) -> (u16, String) {
    let host = base.strip_prefix("http://").unwrap();
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    let length = body.len();
    write!(
        stream,
        "{request} HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\n\
         Content-Length: {length}\r\n\r\n{body}"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
}

struct Story {
    metrics: String,
    logs: Vec<serde_json::Value>,
    totals: std::collections::BTreeMap<String, f64>,
}

impl Story {
    fn add(&mut self, at: i64, series: &str, more: f64) {
        let total = self.totals.entry(series.to_owned()).or_default();
        *total += more;
        let total = total.floor();
        self.gauge(at, series, total);
    }

    fn gauge(&mut self, at: i64, series: &str, value: f64) {
        let (name, labels) = series.split_once('{').unwrap_or((series, "}"));
        let comma = if labels == "}" { "" } else { "," };
        let labels = format!("{{job=\"default/panfold\"{comma}{labels}");
        self.metrics.extend([
            name,
            &labels,
            " ",
            &value.to_string(),
            " ",
            &at.to_string(),
            "000\n",
        ]);
    }

    fn log(&mut self, at: i64, line: &str) {
        self.logs.push(serde_json::json!([format!("{at}000000000"), line]));
    }

    fn of_eight_days(now: i64) -> Self {
        const STEP: i64 = 300;
        let mut story = Self {
            metrics: String::new(),
            logs: Vec::new(),
            totals: std::collections::BTreeMap::new(),
        };
        for index in 0..2_304_u32 {
            let ago = 2_303 - index;
            let (at, days) = (now - i64::from(ago) * STEP, f64::from(ago) / 288.0);
            let peak = ((f64::from(index % 288) / 288.0) * std::f64::consts::TAU).sin().max(-0.6);
            let noise = f64::from((index * 7_919) % 101) / 505.0 - 0.1;
            story.point(at, days, peak, 30.0 * (1.0 + 0.7 * peak) * (1.0 + noise), index);
        }
        story
    }

    fn point(&mut self, at: i64, days: f64, peak: f64, visits: f64, index: u32) {
        self.add(at, "panfold_visits_total{returning=\"false\"}", visits * 0.8);
        self.add(at, "panfold_visits_total{returning=\"true\"}", visits * 0.2);
        let basket = visits * 0.4;
        let account = basket * 0.9;
        let payment = account * if days < 3.0 { 0.31 } else { 0.74 };
        let refused = payment * if days < 2.0 { 0.22 * (1.0 + peak).max(0.2) } else { 0.002 };
        for (step, count) in [
            ("basket", basket),
            ("account", account),
            ("payment", payment),
            ("paid", (payment - refused) * 0.93),
        ] {
            self.add(at, &format!("panfold_checkout_steps_total{{step=\"{step}\"}}"), count);
        }
        let is_slow = days < 4.0;
        let search =
            if is_slow { [0.05, 0.2, 0.45, 0.88, 1.0] } else { [0.6, 0.93, 0.98, 1.0, 1.0] };
        for (route, status, count, shares) in [
            ("/", "200", visits, [0.9, 0.99, 1.0, 1.0, 1.0]),
            ("/api/search", "200", visits * 0.7, search),
            ("/api/checkout", "200", payment - refused, [0.5, 0.95, 0.99, 1.0, 1.0]),
            ("/api/checkout", "500", refused, [0.0, 0.0, 0.0, 0.0, 1.0]),
        ] {
            let labels = format!("route=\"{route}\",status=\"{status}\"");
            self.add(at, &format!("http_server_requests_total{{{labels}}}"), count);
            let name = "http_server_request_duration_seconds";
            for (limit, share) in ["0.1", "0.5", "1", "2.5", "5"].iter().zip(shares) {
                self.add(at, &format!("{name}_bucket{{{labels},le=\"{limit}\"}}"), count * share);
            }
            self.add(at, &format!("{name}_bucket{{{labels},le=\"+Inf\"}}"), count);
            self.add(at, &format!("{name}_count{{{labels}}}"), count);
        }
        let in_use = if days < 2.0 { 20.0_f64.min(17.0 + 6.0 * peak) } else { 8.0 + 3.0 * peak };
        self.gauge(at, "panfold_database_connections_in_use", in_use.floor());
        self.gauge(at, "panfold_database_connections_max", 20.0);
        let cpu = 0.45 + 0.29 * peak;
        self.gauge(at, "panfold_cpu_ratio", cpu);
        if cpu > 0.7 {
            let alert =
                "ALERTS{alertname=\"PanfoldCpuHigh\",alertstate=\"firing\",severity=\"page\"}";
            self.gauge(at, alert, 1.0);
        }
        let is_burst = (1.0..1.2).contains(&days);
        self.add(at, "panfold_sign_ins_total{outcome=\"accepted\"}", visits * 0.05);
        let bad = if is_burst { 190.0 } else { 0.2 };
        self.add(at, "panfold_sign_ins_total{outcome=\"refused\"}", bad);
        self.lines(at, days, peak, is_burst, index);
    }

    fn lines(&mut self, at: i64, days: f64, peak: f64, is_burst: bool, index: u32) {
        match index {
            1_151 => {
                self.log(at, "level=info msg=\"started\" version=1.42.0 change=\"new search\"");
            },
            1_439 => {
                let change = "checkout asks for an account first";
                self.log(
                    at,
                    &format!("level=info msg=\"started\" version=1.43.0 change=\"{change}\""),
                );
            },
            1_727 => {
                let change = "stock is checked while paying";
                self.log(
                    at,
                    &format!("level=info msg=\"started\" version=1.44.0 change=\"{change}\""),
                );
            },
            _ => {},
        }
        if index.is_multiple_of(12) {
            let (rows, took) = if days < 4.0 { (48_213, 2_310) } else { (40, 38) };
            let line = format!("level=info msg=\"search answered\" rows_read={rows} ms={took}");
            self.log(at + 1, &line);
        }
        if days < 2.0 && peak > 0.3 {
            let line = "level=error msg=\"checkout failed\" route=/api/checkout \
                        error=\"no free database connection after 5 s\" in_use=20 max=20";
            self.log(at + 2, line);
        }
        if peak > 0.86 {
            let line = "level=info msg=\"image resize finished\" note=\"expected at the peak\"";
            self.log(at + 3, line);
        }
        if is_burst {
            for one in 0..6 {
                let refused = "level=warn msg=\"sign-in refused\" reason=\"wrong password\"";
                let line = format!("{refused} client=203.0.113.{one}");
                self.log(at + 4 + one, &line);
            }
        }
    }
}

fn tell(metrics: &str, logs: &str) {
    let now = seconds(&needed("GARIMPO_RECORD_NOW"));
    let story = Story::of_eight_days(now);
    let (status, answer) = ask_store(metrics, "POST /api/v1/import/prometheus", &story.metrics);
    assert_eq!(status, 204, "{answer}");
    let stream = serde_json::json!({ "namespace": "default", "service_name": "panfold" });
    for values in story.logs.chunks(500) {
        let body = serde_json::json!({ "streams": [{ "stream": stream, "values": values }] });
        let (status, answer) = ask_store(logs, "POST /loki/api/v1/push", &body.to_string());
        assert_eq!(status, 204, "{answer}");
    }
}

async fn record(template: &'static str, stores: [String; 2]) {
    let bench = Bench::start(template).await;
    let notes = Notes::default();
    let signals = &bench.loops.analyses.signals;
    let upstream = notes.clone();
    signals.grafana.relay_to(std::sync::Arc::new(move |target| {
        let (stores, upstream) = (stores.clone(), upstream.clone());
        Box::pin(async move {
            let (source, path) = target.split_once('/').unwrap();
            let base = match source {
                "mimir" => &stores[0],
                "loki" => &stores[1],
                _ => return (200, "{\"traces\":[]}".to_owned()),
            };
            let (status, body) = ask_store(base, &format!("GET /{path}"), "");
            if status == 200 {
                let (key, end) = key_of(&target);
                let read = Upstream { key, end, body: body.clone() };
                let mut known = upstream.0.lock().unwrap();
                if !known.upstream.contains(&read) {
                    known.upstream.push(read);
                }
            }
            (status, body)
        })
    }));
    #[expect(clippy::disallowed_methods, reason = "a person runs the recorder")]
    let environment = garimpo_analyst::harness::Environment::from_lookup(std::env::var_os).unwrap();
    let root = std::env::temp_dir().join(format!("record-{template}-{}", std::process::id()));
    let work = garimpo_analyst::work_dir::WorkRoot::open(root).unwrap();
    let work = std::sync::Arc::new(work);
    let mut chrome = garimpo_analyst::browser::Chrome::new(
        needed("GARIMPO_TEST_BROWSER"),
        environment.clone(),
        std::sync::Arc::clone(&work),
    );
    if let Some(script) = variable("GARIMPO_TEST_AXE") {
        chrome = chrome.with_axe(std::path::Path::new(&script)).unwrap();
    }
    let (shop, rival) = (site("shop").await, site("rival").await);
    let targets = [&shop, &rival].map(|url| url.strip_prefix("http://").unwrap().parse().unwrap());
    let chrome = chrome.with_test_targets(&targets);
    let browser = RealChrome { chrome, shop, rival, notes: notes.clone() };
    let claude = garimpo_analyst::claude::Claude::new(
        needed("GARIMPO_RECORD_CLAUDE"),
        variable("GARIMPO_RECORD_MODEL"),
        environment,
        work,
    );
    let harness = RealClaude { claude, notes: notes.clone() };
    let mcp_url = mcp(signals.router.clone(), notes.clone()).await;
    let found = bench.run(Box::new(harness), &browser, mcp_url, RECORD_MAX).await;
    let found_out = std::mem::take(&mut *notes.0.lock().unwrap());
    let (answer, usage) = found_out.answer.unwrap();
    let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
    let upstream: Vec<_> = found_out
        .upstream
        .iter()
        .map(|read| serde_json::json!({ "key": read.key, "end": read.end, "body": read.body }))
        .collect();
    let recording = serde_json::json!({
        "template": template,
        "model": usage.model,
        "input_tokens": usage.input_tokens,
        "output_tokens": usage.output_tokens,
        "kept": kept(&found),
        "answer": answer,
        "calls": found_out.calls,
        "pages": found_out.pages,
        "drawn": found_out.drawn,
        "upstream": upstream,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("examples/loops/recordings/{template}.json"));
    std::fs::write(path, format!("{recording:#}\n")).unwrap();
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
#[ignore = "asks a real Claude: docs/design/011-loop-templates.md says how to record"]
async fn record_the_named_templates() {
    let stores = [needed("GARIMPO_RECORD_METRICS"), needed("GARIMPO_RECORD_LOGS")];
    if variable("GARIMPO_RECORD_SEED").is_some() {
        tell(&stores[0], &stores[1]);
    }
    let wanted = needed("GARIMPO_RECORD");
    let recordings = tokio::task::LocalSet::new();
    let mut started = Vec::new();
    for slug in wanted.split(',').filter(|slug| !slug.is_empty()) {
        let template = features::loops::templates::find(slug).unwrap();
        let recording = Box::pin(record(template.slug, stores.clone()));
        started.push(recordings.spawn_local(recording));
    }
    recordings.await;
    for recorded in started {
        recorded.await.unwrap();
    }
}
