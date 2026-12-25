const PAGE: &str = "https://shop.example/pans";

pub(super) struct FakeBrowser {
    pub(super) is_offline: bool,
    contrast_fails: bool,
    visited: std::sync::Mutex<Vec<String>>,
}

impl FakeBrowser {
    pub(super) fn new() -> Self {
        Self {
            is_offline: false,
            contrast_fails: false,
            visited: std::sync::Mutex::new(Vec::new()),
        }
    }
}

pub(super) fn webp(mark: u8) -> Vec<u8> {
    [b"RIFF\x05\0\0\0WEBP".as_slice(), &[mark]].concat()
}

pub(super) fn screens(mark: u8) -> Vec<garimpo_analyst::proto::RenderedScreen> {
    [
        (garimpo_analyst::proto::DesignViewport::Desktop, 1_280, 800),
        (garimpo_analyst::proto::DesignViewport::Mobile, 390, 844),
    ]
    .into_iter()
    .map(|(viewport, width, height)| garimpo_analyst::proto::RenderedScreen {
        viewport: viewport.into(),
        width,
        height,
        image_webp: webp(mark),
    })
    .collect()
}

impl garimpo_analyst::browser::Browser for FakeBrowser {
    fn capture<'a>(
        &'a self,
        url: &'a str,
    ) -> garimpo_analyst::browser::Rendering<'a, garimpo_analyst::browser::Captured> {
        Box::pin(async move {
            self.visited.lock().unwrap().push(url.to_owned());
            if self.is_offline {
                return Err(garimpo_analyst::browser::Error::PageStatus(503));
            }
            let facts = serde_json::json!({
                "colors": [{ "value": "#0050c8", "uses": 9 }],
                "fonts": [{ "value": "Inter", "uses": 12 }],
                "type_sizes": [], "spacing": [], "radii": [],
                "components": [{ "value": "button: radius 6px", "uses": 2 }],
                "inconsistencies": ["The page draws a button in 4 ways."],
            });
            Ok(garimpo_analyst::browser::Captured {
                page: garimpo_analyst::proto::RenderedPage {
                    facts_json: facts.to_string(),
                    screens: screens(1),
                },
                outline: "h1: Pans".to_owned(),
            })
        })
    }

    fn visit<'a>(
        &'a self,
        url: &'a str,
    ) -> garimpo_analyst::browser::Rendering<'a, garimpo_analyst::browser::Seen> {
        Box::pin(async move {
            self.visited.lock().unwrap().push(url.to_owned());
            if self.is_offline {
                return Err(garimpo_analyst::browser::Error::PageStatus(503));
            }
            let item = |area: &str, rule: &str, element: &str, detail: &str| {
                garimpo_analyst::browser::Item {
                    area: area.to_owned(),
                    rule: rule.to_owned(),
                    element: element.to_owned(),
                    detail: detail.to_owned(),
                }
            };
            let measure = |viewport, name: &str, value| {
                let name = name.to_owned();
                garimpo_analyst::browser::Measure { viewport, name, value }
            };
            Ok(garimpo_analyst::browser::Seen {
                items: vec![
                    item("element", "button", "<button.buy> \"Buy\"", "at 10,20"),
                    item("accessibility", "color-contrast", "<p.hint>", "has 2:1, needs 4.5:1"),
                ],
                measures: vec![
                    measure("desktop", "lcp_ms", 900.0),
                    measure("mobile", "lcp_ms", 4_200.0),
                ],
                about: "title: Pans".to_owned(),
                screens: screens(3),
            })
        })
    }

    fn render<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
    ) -> garimpo_analyst::browser::Rendering<'a, garimpo_analyst::proto::RenderedVariant> {
        Box::pin(async move {
            let finding = serde_json::json!({
                "check": "contrast", "blocks": true, "viewport": "mobile",
                "element": "<p.price> \"R$ 90\"", "detail": "has a contrast of 2:1",
            });
            let findings = if self.contrast_fails { vec![finding] } else { Vec::new() };
            Ok(garimpo_analyst::proto::RenderedVariant {
                findings_json: serde_json::Value::from(findings).to_string(),
                screens: screens(2),
            })
        })
    }
}

fn markup(html: &str) -> serde_json::Value {
    serde_json::json!({
        "rationale": "The price comes first.",
        "improves": ["clarity", "conversion"],
        "html": html,
        "css": "h1 { color: #0050c8 }",
    })
}

fn designed(htmls: &[&str]) -> crate::serve::analyses_tests::Outcome {
    let variants: Vec<serde_json::Value> = htmls
        .iter()
        .map(|html| {
            serde_json::json!({
                "option": {
                    "title": format!("Layout {}", html.len()),
                    "summary": "Put the price on top.",
                    "impact": "More sales.",
                    "scope": "One page.",
                    "risk": "Little.",
                    "risk_level": "low",
                    "brief": "Move the price.",
                },
                "design": markup(html),
            })
        })
        .collect();
    crate::serve::analyses_tests::answered(&serde_json::json!({
        "summary": "The price is hard to find.",
        "title": "The price hides below the fold",
        "problem": "People leave before they see it.",
        "impact": "high",
        "recommended": 0,
        "variants": variants,
    }))
}

pub(super) struct Bench {
    pub(super) loops: crate::serve::loops_tests::Bench,
    loop_id: String,
}

const TWO: [&str; 2] = ["<h1>R$ 90</h1>", "<main><h1>Pan, R$ 90</h1></main>"];

impl Bench {
    pub(super) async fn start() -> Self {
        let loops = Box::pin(crate::serve::loops_tests::Bench::start()).await;
        let settings = crate::proto::LoopSettings {
            reads: Vec::new(),
            page_url: Some(PAGE.to_owned()),
            runs_per_week_max: 10,
            ..crate::serve::loops_tests::settings("Pans page")
        };
        let request = crate::proto::CreateLoopRequest {
            project_public_id: loops.analyses.project(),
            settings: Some(settings),
        };
        let request = loops.analyses.with_session(request);
        let created = loops.loops.clone().create_loop(request).await.unwrap().into_inner();
        Self { loops, loop_id: created.loop_public_id }
    }

    async fn design(
        &self,
        browser: &FakeBrowser,
        answer: impl Fn() -> crate::serve::analyses_tests::Outcome + Send + Sync + 'static,
    ) -> (crate::serve::analyses_tests::Watched, crate::proto::GetLoopResponse) {
        self.loops.run(&self.loop_id).await.unwrap();
        let (watched, harness) =
            crate::serve::analyses_tests::fake("claude", move |_, _| std::future::ready(answer()));
        let ended = async || self.loops.get(&self.loop_id).await.runs[0].finished_at.is_some();
        self.loops.analyses.work_with_until(&[harness], Some(browser), ended).await;
        (watched, self.loops.get(&self.loop_id).await)
    }

    pub(super) async fn suggestion(&self) -> String {
        let (_, found) = self.design(&FakeBrowser::new(), || designed(&TWO)).await;
        assert_eq!(found.runs[0].state(), crate::proto::AnalysisState::Completed, "{found:?}");
        found.suggestions[0].public_id.clone()
    }

    pub(super) async fn canvas(&self, id: &str) -> crate::proto::Design {
        self.loops.detail(id).await.design.unwrap()
    }

    pub(super) async fn comment(
        &self,
        id: &str,
        version: Option<&str>,
        region: Option<[u32; 4]>,
    ) -> Result<(), tonic::Status> {
        let request = crate::proto::CommentOnDesignRequest {
            suggestion_public_id: id.to_owned(),
            version_public_id: version.map(str::to_owned),
            viewport: crate::proto::DesignViewport::Mobile.into(),
            region: region.map(|[left, top, width, height]| crate::proto::PermilleRegion {
                left,
                top,
                width,
                height,
            }),
            body: "Make the price bigger, @alice.".to_owned(),
        };
        let request = self.loops.analyses.with_session(request);
        self.loops.loops.clone().comment_on_design(request).await.map(|_| ())
    }

    pub(super) async fn ask_revision(
        &self,
        id: &str,
        version: &str,
    ) -> Result<crate::proto::ReviseDesignResponse, tonic::Status> {
        let request = crate::proto::ReviseDesignRequest {
            suggestion_public_id: id.to_owned(),
            version_public_id: version.to_owned(),
        };
        let request = self.loops.analyses.with_session(request);
        let revised = self.loops.loops.clone().revise_design(request).await?;
        Ok(revised.into_inner())
    }

    pub(super) async fn revise(
        &self,
        id: &str,
        browser: &FakeBrowser,
    ) -> crate::serve::analyses_tests::Watched {
        let (watched, harness) = crate::serve::analyses_tests::fake("claude", |_, _| {
            std::future::ready(crate::serve::analyses_tests::answered(&serde_json::json!({
                "summary": "The price is bigger.",
                "design": markup("<h1><big>R$ 90</big></h1>"),
            })))
        });
        let ended = async || self.canvas(id).await.revision.unwrap().finished_at.is_some();
        self.loops.analyses.work_with_until(&[harness], Some(browser), ended).await;
        watched
    }

    pub(super) async fn pick(
        &self,
        opener: &crate::serve::loops_tests::FakeOpener,
        id: &str,
        option: usize,
        version: Option<&str>,
    ) -> features::loops::StartOutcome {
        let canvas = self.canvas(id).await;
        let picked = canvas.versions.iter().find(|found| Some(found.public_id.as_str()) == version);
        let body = picked.map_or("Text.", |picked| picked.issue_body.as_str());
        let draft = features::loops::brief::Draft::parse("Price first", body).unwrap();
        let (id, version) = (id.parse().unwrap(), version.map(|id| id.parse().unwrap()));
        let starting = features::loops::start(
            self.loops.pool(),
            Some(opener),
            id,
            option,
            version,
            &draft,
            None,
        );
        database::within(database::Budget::of(2), starting).await.unwrap()
    }
}

#[tokio::test]
async fn a_page_becomes_a_canvas_with_its_screens_and_variants() {
    let bench = Bench::start().await;
    let browser = FakeBrowser::new();
    let (watched, found) = bench.design(&browser, || designed(&TWO)).await;
    assert_eq!(found.runs[0].state(), crate::proto::AnalysisState::Completed, "{found:?}");
    assert_eq!(*browser.visited.lock().unwrap(), [PAGE]);
    let told = watched.last_told();
    for part in ["Keep the tests trustworthy.", "h1: Pans", "#0050c8", "4 ways", "at a mobile size"]
    {
        assert!(told.contains(part), "{part}: {told}");
    }

    let id = &found.suggestions[0].public_id;
    let detail = bench.loops.detail(id).await;
    assert_eq!((detail.options.len(), detail.runs.len(), detail.signals.len()), (2, 0, 0));
    let canvas = detail.design.unwrap();
    assert_eq!(canvas.page_url, PAGE);
    let system = canvas.system.unwrap();
    assert_eq!(system.colors[0].value, "#0050c8");
    assert_eq!(system.inconsistencies.len(), 1);
    assert_eq!((canvas.screens.len(), canvas.versions.len()), (2, 2));
    let first = &canvas.versions[0];
    assert_eq!((first.option, first.number, first.revises_number), (0, 1, None));
    assert_eq!((first.html.as_str(), first.accessible), (TWO[0], true));
    assert_eq!(first.improves.len(), 2);

    let screen = |id: &str, screen: &str| {
        let request = crate::proto::GetDesignScreenRequest {
            suggestion_public_id: id.to_owned(),
            screen_public_id: screen.to_owned(),
        };
        let request = bench.loops.analyses.with_session(request);
        let mut loops = bench.loops.loops.clone();
        async move { loops.get_design_screen(request).await.map(tonic::Response::into_inner) }
    };
    assert_eq!(screen(id, &canvas.screens[0].public_id).await.unwrap().image_webp, webp(1));
    let drawn = &first.screens[1].public_id;
    assert_eq!(screen(id, drawn).await.unwrap().image_webp, webp(2));
    let other = screen(&bench.loop_id, drawn).await.unwrap_err();
    assert_eq!(other.code(), tonic::Code::NotFound);

    let context = "SELECT count(*) FROM project_context_items WHERE kind = 'design_system'
                     AND url = 'https://shop.example/pans' AND body LIKE '%#0050c8 (9x)%'";
    assert_eq!(bench.loops.analyses.signals.count(context).await, 1);
    let (watched, again) = bench.design(&FakeBrowser::new(), || designed(&TWO)).await;
    assert_eq!(bench.loops.analyses.signals.count(context).await, 1);
    assert!(watched.last_told().contains("Design system that garimpo read from a page"));
    assert_eq!(again.suggestions.len(), 1);
    let reason = again.runs[0].rejections[0].reason();
    assert_eq!(reason, crate::proto::AnalysisRejectionReason::Duplicate);
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_comment_leads_to_a_revision_and_the_picked_version_to_an_issue() {
    let bench = Bench::start().await;
    let id = bench.suggestion().await;
    let first = bench.canvas(&id).await.versions[0].public_id.clone();
    let quiet = bench.ask_revision(&id, &first).await.unwrap_err();
    assert_eq!(quiet.code(), tonic::Code::FailedPrecondition);
    let outside = bench.comment(&id, Some(&first), Some([900, 0, 200, 10])).await.unwrap_err();
    assert_eq!(outside.code(), tonic::Code::InvalidArgument);
    bench.comment(&id, Some(&first), Some([100, 200, 300, 50])).await.unwrap();
    bench.comment(&id, None, Some([0, 500, 1_000, 250])).await.unwrap();

    assert!(!bench.ask_revision(&id, &first).await.unwrap().already_open);
    assert!(bench.ask_revision(&id, &first).await.unwrap().already_open);
    let watched = bench.revise(&id, &FakeBrowser::new()).await;
    let told = watched.last_told();
    for part in
        ["from 10% left and 20% down", "Make the price bigger", TWO[0], "The variant to revise"]
    {
        assert!(told.contains(part), "{part}: {told}");
    }
    let canvas = bench.canvas(&id).await;
    let revised = &canvas.versions[1];
    assert_eq!((revised.option, revised.number, revised.revises_number), (0, 2, Some(1)));
    assert_eq!(canvas.versions[0].comments[0].region.unwrap().left, 100);
    assert_eq!(canvas.comments.len(), 1);

    let opener = crate::serve::loops_tests::FakeOpener::default();
    let version = revised.public_id.as_str();
    for (option, version, refused) in [
        (0, None, features::loops::StartOutcome::NeedsVersion),
        (1, Some(version), features::loops::StartOutcome::NoSuchVersion),
        (0, Some(bench.loop_id.as_str()), features::loops::StartOutcome::NoSuchVersion),
    ] {
        assert_eq!(bench.pick(&opener, &id, option, version).await, refused);
    }
    let started = bench.pick(&opener, &id, 0, Some(version)).await;
    assert!(matches!(started, features::loops::StartOutcome::Started { .. }), "{started:?}");
    let (_, body) = opener.opened.lock().unwrap()[0].clone();
    for part in [
        "Version 2 of this design",
        "```html\n<h1><big>R$ 90</big></h1>\n```",
        "```css\nh1 { color: #0050c8 }\n```",
        "On the page today, mobile, from 0% left and 50% down, 100% wide and 25% high: Make the \
         price bigger, @\u{200b}alice.",
        "It improves: clarity, conversion",
        "Accessibility checks: passed",
        PAGE,
    ] {
        assert!(body.contains(part), "{part}: {body}");
    }
    let reading = features::loops::suggestion(bench.loops.pool(), id.parse().unwrap());
    let read = database::within(database::Budget::of(1), reading).await.unwrap();
    let features::loops::SuggestionOutcome::Found { detail, .. } = read else {
        panic!("{read:?}");
    };
    let design = detail.design.as_ref().unwrap();
    let base = Some("https://garimpo.test");
    let linked = features::loops::brief::draft_design(&detail, design, &design.versions[1], base);
    let link = format!("[mobile](https://garimpo.test/suggestions/{id}/screens/");
    assert_eq!(linked.body.matches(&link).count(), 2, "{}", linked.body);

    let canvas = bench.canvas(&id).await;
    assert_eq!(canvas.chosen_version_public_id.as_deref(), Some(version));
    let late = bench.comment(&id, None, None).await.unwrap_err();
    assert_eq!(late.code(), tonic::Code::FailedPrecondition);
    let late = bench.ask_revision(&id, version).await.unwrap_err();
    assert_eq!(late.code(), tonic::Code::FailedPrecondition);
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_version_that_fails_its_accessibility_checks_cannot_be_picked() {
    let bench = Bench::start().await;
    let failing = FakeBrowser { contrast_fails: true, ..FakeBrowser::new() };
    let (_, found) = bench.design(&failing, || designed(&TWO)).await;
    let id = found.suggestions[0].public_id.clone();
    let version = bench.canvas(&id).await.versions[0].clone();
    assert!(!version.accessible);
    assert_eq!(version.findings[0].check(), crate::proto::DesignCheck::Contrast);
    let opener = crate::serve::loops_tests::FakeOpener::default();
    let refused = bench.pick(&opener, &id, 0, Some(&version.public_id)).await;
    assert_eq!(refused, features::loops::StartOutcome::NotAccessible);
    assert!(opener.opened.lock().unwrap().is_empty());

    bench.ask_revision(&id, &version.public_id).await.unwrap();
    let watched = bench.revise(&id, &FakeBrowser::new()).await;
    assert!(watched.last_told().contains("must fix, contrast"), "{}", watched.last_told());
    let fixed = bench.canvas(&id).await.versions[1].clone();
    assert!(fixed.accessible);

    bench.comment(&id, Some(&fixed.public_id), None).await.unwrap();
    bench.ask_revision(&id, &fixed.public_id).await.unwrap();
    bench.loops.dismiss(&id, "We drop this page.").await.unwrap();
    let revision = bench.canvas(&id).await.revision.unwrap();
    assert_eq!(revision.state(), crate::proto::AnalysisState::Cancelled);
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_design_waits_for_a_runner_that_draws_and_takes_only_static_pages() {
    let bench = Bench::start().await;
    bench.loops.run(&bench.loop_id).await.unwrap();
    let request = garimpo_analyst::proto::AnalystServiceLeaseRequest::default();
    let leased = bench.loops.analyses.analyst.clone().lease(request).await.unwrap();
    assert!(leased.into_inner().assignment.is_none());
    assert_eq!(bench.loops.pause(&bench.loop_id, true).await, 1);
    bench.loops.pause(&bench.loop_id, false).await;

    let scripted = || designed(&["<h1 onclick=\"steal()\">R$ 90</h1>", TWO[1]]);
    let (_, found) = bench.design(&FakeBrowser::new(), scripted).await;
    assert_eq!(found.runs[0].last_failure(), crate::proto::AnalysisFailure::InvalidResult);
    assert_eq!(found.suggestions, []);

    let offline = FakeBrowser { is_offline: true, ..FakeBrowser::new() };
    let (watched, found) = bench.design(&offline, || designed(&TWO)).await;
    assert_eq!(found.runs[0].last_failure(), crate::proto::AnalysisFailure::PageUnreadable);
    assert_eq!((watched.runs(), found.runs[0].input_tokens), (0, 0));

    let (_, found) = bench.design(&FakeBrowser::new(), || designed(&[])).await;
    assert_eq!(found.runs[0].state(), crate::proto::AnalysisState::Completed);
    assert!(found.suggestions.is_empty() && found.runs[0].rejections.is_empty());
    bench.loops.analyses.signals.closer.close();
}
