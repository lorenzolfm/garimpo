fn response() -> serde_json::Value {
    let node = |at: usize| {
        serde_json::json!({"node": {
            "selector": format!("div > a:nth-child({at})"), "snippet": "<a href=\"/\">", "x": 1,
        }})
    };
    let nodes: Vec<serde_json::Value> = (0..7).map(node).collect();
    serde_json::json!({"id": "https://shop.example.com/", "lighthouseResult": {
        "lighthouseVersion": "13.9.1",
        "requestedUrl": "https://shop.example.com/",
        "finalDisplayedUrl": "https://shop.example.com/home",
        "runWarnings": ["The page redirected."],
        "categories": {
            "accessibility": {"score": 0.75, "auditRefs": [
                {"id": "color-contrast"}, {"id": "image-alt"}, {"id": "manual-check"},
            ]},
            "performance": {"score": null, "auditRefs": [
                {"id": "largest-contentful-paint"}, {"id": "missing"}, {"id": "color-contrast"},
            ]},
        },
        "audits": {
            "color-contrast": {"title": "Contrast is too low", "score": 0,
                "scoreDisplayMode": "binary", "details": {"items": nodes}},
            "image-alt": {"title": "Images have alt", "score": 1, "scoreDisplayMode": "binary"},
            "manual-check": {"title": "Check it", "score": null, "scoreDisplayMode": "manual"},
            "largest-contentful-paint": {"title": "LCP", "score": 0.4,
                "scoreDisplayMode": "numeric", "numericValue": 4200.5,
                "numericUnit": "millisecond", "displayValue": "4.2 s"},
            "final-screenshot": {"title": "Final", "score": null,
                "scoreDisplayMode": "informative",
                "details": {"data": "data:image/jpeg;base64,/9j/4AAQ"}},
        },
    }})
}

fn parse(
    response: &serde_json::Value,
) -> Result<integrations::audit::Report, integrations::audit::AuditError> {
    integrations::audit::parse(response.to_string().as_bytes())
}

#[test]
fn a_report_keeps_what_fails_worst_first_with_a_few_places() {
    let report = parse(&response()).unwrap();
    assert_eq!(report.url, "https://shop.example.com/home");
    let failed: Vec<(&str, usize, usize)> = report
        .failed
        .iter()
        .map(|failed| (failed.id.as_str(), failed.nodes.len(), failed.nodes_total))
        .collect();
    let places = integrations::audit::NODES_PER_FAILED_MAX;
    assert_eq!(failed, [("color-contrast", places, 7), ("largest-contentful-paint", 0, 0)]);
    assert_eq!(report.failed_total, 2);
    assert_eq!(report.metrics.len(), 1);
    assert!((report.metrics[0].value - 4_200.5).abs() < f64::EPSILON);
    let scores: Vec<Option<f64>> = report.scores.iter().map(|score| score.score).collect();
    assert_eq!(scores, [Some(0.75), None]);
    assert_eq!(report.screenshot.as_deref(), Some("/9j/4AAQ"));
    let shown = serde_json::to_string(&report).unwrap();
    assert!(!shown.contains("/9j/4AAQ"), "{shown}");
}

#[test]
fn only_a_small_jpeg_is_a_screenshot() {
    let large = "A".repeat(integrations::audit::SCREENSHOT_BASE64_BYTES_MAX + 1);
    for data in [
        "https://evil.example.com/a.jpg".to_owned(),
        "data:image/svg+xml;base64,AAAA".to_owned(),
        "data:image/jpeg;base64,".to_owned(),
        "data:image/jpeg;base64,<svg>".to_owned(),
        format!("data:image/jpeg;base64,{large}"),
    ] {
        let mut response = response();
        response["lighthouseResult"]["audits"]["final-screenshot"]["details"]["data"] = data.into();
        assert_eq!(parse(&response).unwrap().screenshot, None);
    }
}

#[test]
fn a_page_that_failed_to_load_is_not_a_report() {
    let mut failed = response();
    let error = serde_json::json!({"code": "NO_FCP", "message": "The page painted nothing."});
    failed["lighthouseResult"]["runtimeError"] = error;
    let reason = "NO_FCP The page painted nothing.".to_owned();
    assert_eq!(parse(&failed), Err(integrations::audit::AuditError::PageFailed(reason)));
    let mut fine = response();
    fine["lighthouseResult"]["runtimeError"] =
        serde_json::json!({"code": "NO_ERROR", "message": ""});
    assert!(parse(&fine).is_ok());
    for body in ["", "{}", "[]", r#"{"error": {"code": 429}}"#] {
        let found = integrations::audit::parse(body.as_bytes());
        assert_eq!(found, Err(integrations::audit::AuditError::Unreadable), "{body}");
    }
}
