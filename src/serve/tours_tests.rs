type Reason = crate::proto::AnalysisRejectionReason;

const HOME: &str = "https://shop.example/";
const RIVAL: &str = "https://rival.example/";

fn page(url: &str, label: &str, is_competitor: bool) -> crate::proto::TourPage {
    crate::proto::TourPage { url: url.to_owned(), label: label.to_owned(), is_competitor }
}

fn settings(template: &str) -> crate::proto::LoopSettings {
    crate::proto::LoopSettings {
        reads: Vec::new(),
        template: Some(template.to_owned()),
        tour: vec![page(HOME, "Home", false), page(RIVAL, "Rival", true)],
        ..crate::serve::loops_tests::settings("Tour")
    }
}

fn cited(page: u32, item: Option<&str>, lcp_ms: Option<f64>) -> serde_json::Value {
    serde_json::json!({
        "page": page,
        "viewport": "mobile",
        "note": "The button is far down.",
        "item": item,
        "measure": lcp_ms.map(|value| serde_json::json!({ "name": "lcp_ms", "value": value })),
    })
}

fn suggestion(
    title: &str,
    pages: &[serde_json::Value],
    comparison: &serde_json::Value,
) -> serde_json::Value {
    let option = |title: &str| {
        serde_json::json!({
            "title": title, "summary": "Do it.", "impact": "More sales.", "scope": "One page.",
            "risk": "Little.", "risk_level": "low", "brief": "Move the button.",
        })
    };
    serde_json::json!({
        "title": title,
        "problem": "People don't find the button.",
        "impact": "high",
        "options": [option("Move it up"), option("Repeat it")],
        "recommended": 0,
        "signals": [],
        "runs": [],
        "pages": pages,
        "comparison": comparison,
    })
}

struct Bench {
    loops: crate::serve::loops_tests::Bench,
    loop_id: String,
}

impl Bench {
    async fn start(template: &str) -> Self {
        let loops = Box::pin(crate::serve::loops_tests::Bench::start()).await;
        let request = crate::proto::CreateLoopRequest {
            project_public_id: loops.analyses.project(),
            settings: Some(settings(template)),
        };
        let request = loops.analyses.with_session(request);
        let created = loops.loops.clone().create_loop(request).await.unwrap().into_inner();
        Self { loops, loop_id: created.loop_public_id }
    }

    async fn visit(
        &self,
        browser: &crate::serve::designs_tests::FakeBrowser,
        suggestions: serde_json::Value,
    ) -> (crate::serve::analyses_tests::Watched, crate::proto::GetLoopResponse) {
        self.loops.run(&self.loop_id).await.unwrap();
        let answer = serde_json::json!({ "summary": "One.", "suggestions": suggestions });
        let (watched, harness) = crate::serve::analyses_tests::fake("claude", move |_, _| {
            std::future::ready(crate::serve::analyses_tests::answered(&answer))
        });
        let ended = async || self.loops.get(&self.loop_id).await.runs[0].finished_at.is_some();
        self.loops.analyses.work_with_until(&[harness], Some(browser), ended).await;
        (watched, self.loops.get(&self.loop_id).await)
    }
}

fn rejections(found: &crate::proto::GetLoopResponse) -> Vec<(&str, Reason)> {
    let rejections = found.runs[0].rejections.iter();
    rejections.map(|rejection| (rejection.title.as_str(), rejection.reason())).collect()
}

#[tokio::test]
async fn a_tour_keeps_only_what_the_pages_showed() {
    let bench = Bench::start("ux-review").await;
    let browser = crate::serve::designs_tests::FakeBrowser::new();
    let nothing = serde_json::json!([]);
    let suggestions = serde_json::json!([
        suggestion("Hidden button", &[cited(0, Some("f1"), Some(4_100.0))], &nothing),
        suggestion("Wrong item", &[cited(0, Some("f3"), None)], &nothing),
        suggestion("Wrong value", &[cited(0, None, Some(2_000.0))], &nothing),
        suggestion("Only the rival", &[cited(1, Some("f3"), None)], &nothing),
        suggestion("No page", &[], &nothing),
    ]);
    let (watched, found) = bench.visit(&browser, suggestions).await;
    assert_eq!(found.runs[0].state(), crate::proto::AnalysisState::Completed, "{found:?}");
    assert_eq!(
        rejections(&found),
        [
            ("Wrong item", Reason::UnknownResult),
            ("Wrong value", Reason::ValueNotReproduced),
            ("Only the rival", Reason::LacksTemplateEvidence),
            ("No page", Reason::CitesNothing),
        ]
    );
    let told = watched.last_told();
    for part in [
        "page 0: Home, this product's page",
        "page 1: Rival, a competitor's page",
        "f4 [accessibility, color-contrast]",
        "mobile: lcp_ms 4200",
        "Page 1, Rival, at a mobile size",
        "that doesn't cite a page of this product",
    ] {
        assert!(told.contains(part), "{part}: {told}");
    }

    assert_eq!(found.suggestions.len(), 1, "{found:?}");
    let id = found.suggestions[0].public_id.clone();
    let detail = bench.loops.detail(&id).await;
    let [page] = detail.pages.as_slice() else {
        panic!("one page is cited: {detail:?}");
    };
    assert_eq!((page.url.as_str(), page.label.as_str(), page.is_competitor), (HOME, "Home", false));
    assert_eq!(page.item.as_ref().unwrap().element, "<button.buy> \"Buy\"");
    let measure = page.measure.as_ref().unwrap();
    assert_eq!((measure.name.as_str(), measure.value), ("lcp_ms", 4_200.0));
    let screen = page.screen.clone().unwrap();
    assert_eq!(screen.viewport(), crate::proto::DesignViewport::Mobile);
    let request = crate::proto::GetDesignScreenRequest {
        suggestion_public_id: id,
        screen_public_id: screen.public_id,
    };
    let request = bench.loops.analyses.with_session(request);
    let screen = bench.loops.loops.clone().get_design_screen(request).await.unwrap().into_inner();
    assert_eq!(screen.image_webp, crate::serve::designs_tests::webp(3));
    let screens = bench.loops.analyses.signals.count("SELECT count(*) FROM tour_screens").await;
    assert_eq!(screens, 1, "only a cited screen is kept");
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_comparison_needs_both_sides_and_rows() {
    let bench = Bench::start("competitor-parity").await;
    let browser = crate::serve::designs_tests::FakeBrowser::new();
    let row = serde_json::json!([{ "aspect": "Guest", "ours": "No", "theirs": "Rival: yes" }]);
    let (ours, theirs) = (cited(0, None, None), cited(1, None, None));
    let both = [ours.clone(), theirs];
    let suggestions = serde_json::json!([
        suggestion("Guest checkout", &both, &row),
        suggestion("No table", &both, &serde_json::json!([])),
        suggestion("One side", &[ours], &row),
    ]);
    let (_, found) = bench.visit(&browser, suggestions).await;
    assert_eq!(
        rejections(&found),
        [("No table", Reason::LacksTemplateEvidence), ("One side", Reason::LacksTemplateEvidence),]
    );
    let detail = bench.loops.detail(&found.suggestions[0].public_id).await;
    assert_eq!(detail.pages.len(), 2);
    let row = &detail.comparison[0];
    assert_eq!((row.ours.as_str(), row.theirs.as_str()), ("No", "Rival: yes"));
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
async fn pages_that_nobody_can_open_fail_the_run() {
    let bench = Bench::start("ux-review").await;
    let mut browser = crate::serve::designs_tests::FakeBrowser::new();
    browser.is_offline = true;
    let (watched, found) = bench.visit(&browser, serde_json::json!([])).await;
    assert_eq!(watched.runs(), 0);
    assert_eq!(found.runs[0].state(), crate::proto::AnalysisState::Failed);
    let failure = found.runs[0].last_failure();
    assert_eq!(failure, crate::proto::AnalysisFailure::PageUnreadable);
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_runner_without_a_browser_gets_no_tour() {
    let bench = Bench::start("ux-review").await;
    bench.loops.run(&bench.loop_id).await.unwrap();
    let mut analyst = bench.loops.analyses.analyst.clone();
    let mut lease = async |tours_pages| {
        let request =
            garimpo_analyst::proto::AnalystServiceLeaseRequest { renders_pages: true, tours_pages };
        analyst.lease(request).await.unwrap().into_inner().assignment
    };
    assert!(lease(false).await.is_none());
    assert!(lease(true).await.is_some());
    bench.loops.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_loop_refuses_an_unknown_template_and_a_tour_that_makes_no_sense() {
    let bench = Bench::start("ux-review").await;
    let asked = settings("ux-review");
    let rival = page(RIVAL, "Rival", true);
    let nine = (0..9).map(|at| page(&format!("{HOME}{at}"), &format!("Page {at}"), false));
    for (wrong, field) in [
        (
            crate::proto::LoopSettings { template: Some("nope".to_owned()), ..asked.clone() },
            "template",
        ),
        (crate::proto::LoopSettings { tour: vec![rival], ..asked.clone() }, "tour"),
        (crate::proto::LoopSettings { tour: nine.collect(), ..asked.clone() }, "tour"),
        (crate::proto::LoopSettings { page_url: Some(HOME.to_owned()), ..asked.clone() }, "tour"),
        (
            crate::proto::LoopSettings {
                tour: vec![page(HOME, "Home", false)],
                ..settings("competitor-parity")
            },
            "tour",
        ),
        (settings("better-page"), "page_url"),
        (
            crate::proto::LoopSettings {
                tour: vec![page("http://shop.example/", "Home", false)],
                ..asked
            },
            "tour",
        ),
    ] {
        let request = crate::proto::CreateLoopRequest {
            project_public_id: bench.loops.analyses.project(),
            settings: Some(wrong),
        };
        let request = bench.loops.analyses.with_session(request);
        let refused = bench.loops.loops.clone().create_loop(request).await.unwrap_err();
        assert_eq!(refused.code(), tonic::Code::InvalidArgument, "{refused}");
        assert!(refused.message().contains(field), "{field}: {refused}");
    }
    let without_pages = crate::proto::LoopSettings {
        reads: vec![crate::proto::LoopRead::Runs.into()],
        template: None,
        tour: Vec::new(),
        ..settings("ux-review")
    };
    let request = crate::proto::UpdateLoopRequest {
        loop_public_id: bench.loop_id.clone(),
        settings: Some(without_pages),
    };
    let request = bench.loops.analyses.with_session(request);
    let refused = bench.loops.loops.clone().update_loop(request).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::InvalidArgument, "{refused}");
    assert!(refused.message().contains("tour"), "{refused}");
    bench.loops.analyses.signals.closer.close();
}
