#![expect(clippy::unwrap_used, reason = "a broken fixture fails the test")]

const HOMELAB: &str = include_str!("../../examples/sentinel-homelab.toml");
const CASES: &str = include_str!("probes.toml");

const SETTINGS: [&str; 14] = [
    "max_suggestions_per_day",
    "max_suggestions_per_hour",
    "max_suggestions_per_repo_per_day",
    "max_suggestions_per_repo_per_hour",
    "min_severity",
    "recurrence_after_hours",
    "default_repo",
    "DATABASE_URL",
    "SENTINEL_CONFIG",
    "GARIMPO_COMMIT",
    "GARIMPO_DEV",
    "MODEL_API_KEY",
    "sentinel.toml",
    "probe marks it",
];

const FIX_WORDS_MAX: usize = 13;

const VERBS: [&str; 52] = [
    "Add",
    "Ask",
    "Bring",
    "Build",
    "Cancel",
    "Close",
    "Correct",
    "Create",
    "Decide",
    "Delete",
    "Drop",
    "Find",
    "Fix",
    "Free",
    "Give",
    "Keep",
    "Leave",
    "Let",
    "Limit",
    "Log",
    "Lower",
    "Make",
    "Move",
    "Open",
    "Publish",
    "Put",
    "Raise",
    "Refuse",
    "Release",
    "Remove",
    "Renew",
    "Repeat",
    "Reproduce",
    "Reserve",
    "Restart",
    "Restore",
    "Retry",
    "Revert",
    "Roll",
    "Run",
    "Send",
    "Serve",
    "Set",
    "Shorten",
    "Skip",
    "Speed",
    "Split",
    "Start",
    "Stop",
    "Update",
    "Wait",
    "Write",
];

#[derive(serde::Deserialize)]
struct Cases {
    case: Vec<Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    probe: String,
    #[serde(default)]
    answers: Vec<Answer>,
}

#[derive(serde::Deserialize)]
struct Answer {
    labels: std::collections::BTreeMap<String, String>,
    value: f64,
}

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp(1_798_113_600).unwrap()
}

fn homelab() -> sentinel::config::Config {
    sentinel::config::parse(HOMELAB).unwrap()
}

fn stored(
    probe: &str,
    kind: sentinel::finding::ProbeKind,
    subject: &str,
    evidence: serde_json::Value,
) -> sentinel::finding::Finding {
    sentinel::finding::Finding::from_parts(
        sentinel::fingerprint::Fingerprint::parse("00000000000000d1").unwrap(),
        sentinel::config::ProbeName::parse(probe).unwrap(),
        kind,
        sentinel::finding::Subject::from_label(Some(subject)),
        sentinel::finding::Severity::Warning,
        "error-logs matched 221 log events in 60m",
        None,
        serde_json::from_value(evidence).unwrap(),
    )
}

fn metrics() -> Vec<sentinel::finding::Finding> {
    let config = homelab();
    let cases: Cases = toml::from_str(CASES).unwrap();
    let mut found = Vec::new();
    for case in &cases.case {
        let probe = config
            .metric_probes()
            .iter()
            .find(|probe| probe.name().as_str() == case.probe)
            .unwrap();
        let samples: Vec<_> = case
            .answers
            .iter()
            .map(|answer| sentinel::sources::Sample::new(answer.labels.clone(), answer.value))
            .collect();
        found.extend(sentinel::detect::metric(probe, &samples));
    }
    found
}

fn logged(subject: &str, lines: &[&str], before: f64) -> sentinel::finding::Finding {
    let config = homelab();
    let probe = &config.log_probes()[0];
    let sample = |value: f64| {
        let labels = [("service_name".to_owned(), subject.to_owned())];
        sentinel::sources::Sample::new(labels.into_iter().collect(), value)
    };
    let flags = sentinel::detect::log_flags(probe, &[sample(630.0)], &[sample(before)]);
    let values: Vec<_> =
        lines.iter().enumerate().map(|(at, line)| [at.to_string(), (*line).to_owned()]).collect();
    let body = serde_json::json!({"status": "success", "data": {"resultType": "streams",
        "result": [{"stream": {}, "values": values}]}});
    let lines = sentinel::sources::parse_streams(body.to_string().as_bytes()).unwrap();
    sentinel::detect::log_finding(probe, &flags[0], &lines)
}

const LATE: &str = "level=error ts=2026-12-24T11:58:03.123456Z caller=manager.go:49 \
    component=distributor path=write msg=\"write operation failed\" details=\"entry with \
    timestamp 2026-12-24 01:10:00 ignored, reason: 'entry too far behind'\"";
const LEFT: &str = "2026-12-24T11:58:03Z ERR error=\"Incoming request ended abruptly: context \
    canceled\" connIndex=2 event=1 ingressRule=3 originService=http://web.default:3000";
const POOL: &str = "2026-12-24T11:58:03Z ERROR shop_server::error: Database error: Connection \
    pool timed out while waiting for an open connection";
const STRANGE: &str = "level=error ts=2026-12-24T11:58:03Z caller=worker.go:112 \
    component=scheduler shard=17 attempt=4 latency=171521 rc=0x7f3a";
const CLAUSE: &str = "2026-12-24T11:58:03Z ERROR shop_server::cart: failed to price the cart \
    of a guest id=8812";
const JSON: &str = r#"{"level":"error","ts":1798113483.12,"caller":"sync/loop.go:88",
    "msg":"reconcile of the certificate failed","error":"order is invalid"}"#;

fn logs() -> Vec<sentinel::finding::Finding> {
    let many = [LATE, LATE, STRANGE, LATE];
    let mut found = vec![
        logged("log-store", &many, 0.0),
        logged("tunnel", &[LEFT, LEFT], 10.0),
        logged("shop", &[POOL], 0.0),
        logged("shop", &[STRANGE], 0.0),
        logged("shop", &[STRANGE], 10.0),
        logged("shop", &[CLAUSE], 0.0),
        logged("certs", &[JSON], 10.0),
    ];
    found.push(stored(
        "error-logs",
        sentinel::finding::ProbeKind::Logs,
        "shop",
        serde_json::json!({
            "kind": "logs", "datasource_uid": "loki", "volume_query": "sum(count_over_time(x))",
            "lines_query": "sum(count_over_time(x))", "window_minutes": 60,
            "baseline_offset_hours": 24, "current": 221.0, "baseline": 0.0, "verdict": "new",
            "templates": [], "sampled": 0, "project_slug": "shop",
        }),
    ));
    found
}

fn alerts() -> Vec<sentinel::finding::Finding> {
    let config = homelab();
    let alert = |name: &str, labels: &[(&str, &str)], summary: Option<&str>| {
        let mut labels: std::collections::BTreeMap<_, _> = labels.iter().copied().collect();
        labels.insert("alertname", name);
        serde_json::json!({
            "labels": labels, "annotations": summary.map_or_else(
                || serde_json::json!({}), |text| serde_json::json!({ "summary": text })),
            "startsAt": "2026-12-24T02:00:00Z", "status": {"state": "active"},
        })
    };
    let body = serde_json::json!([
        alert("KubePodCrashLooping", &[("namespace", "default"), ("pod", "shop-7d9f")], None),
        alert("DiskFull", &[("instance", "node-1")], Some("The disk of node-1 is 95% full")),
        alert("BackupMissing", &[("app", "shop-db")], None),
        alert("SiteDown", &[("app", "shop")], Some("shop doesn't answer")),
        alert("PoolEmpty", &[("app", "shop")], Some("The pool of shop is empty")),
        alert("IngesterFlushQueueLagging", &[], None),
    ]);
    let alerts = sentinel::sources::parse_alerts(body.to_string().as_bytes()).unwrap();
    let probe = config.alert_probes().first().unwrap();
    let found = sentinel::detect::alerts(probe, &alerts, now());
    assert_eq!(found.len(), 6);
    found
}

fn tests() -> Vec<sentinel::finding::Finding> {
    let signal = |kind: sentinel::finding::ProbeKind, subject: &str, signal: serde_json::Value| {
        let evidence = serde_json::json!({"kind": "test",
            "repo": {"owner": "acme", "name": "shop"}, "signal": signal});
        stored("tests-shop", kind, subject, evidence)
    };
    vec![
        signal(
            sentinel::finding::ProbeKind::Crash,
            "shop",
            serde_json::json!({"type": "crash", "target": "parse_order", "crash_kind": "panic",
                "commit": "0123456789abcdef0123456789abcdef01234567", "signature": "index out of \
                bounds", "reproducer": "crash-1", "regression_test": "order_1"}),
        ),
        signal(
            sentinel::finding::ProbeKind::Mutants,
            "shop",
            serde_json::json!({"type": "mutants", "file": "src/cart/price.rs",
                "function": "cart::price::total", "survivors": ["replace + with -"]}),
        ),
        signal(
            sentinel::finding::ProbeKind::Failures,
            "shop",
            serde_json::json!({"type": "failures", "target": "fuzz/parse_order",
                "runs": ["https://garimpo.test/runs/1", "https://garimpo.test/runs/2"]}),
        ),
        signal(
            sentinel::finding::ProbeKind::Flaky,
            "shop",
            serde_json::json!({"type": "flaky", "test": "cart::tests::the_total_is_rounded",
                "check": "test", "proof": "same_commit", "failures": 3, "attempts": 40,
                "commits": 2,
                "runs": ["https://garimpo.test/runs/3"]}),
        ),
    ]
}

fn traces() -> sentinel::finding::Finding {
    let evidence = serde_json::json!({
        "kind": "traces", "datasource_uid": "tempo", "query": "{ span:duration > 2s }",
        "value": 14.0, "comparison": ">", "threshold": 5.0, "window_seconds": 900,
        "project_slug": "shop", "span_name": "POST /pay",
        "project_repo": {"owner": "acme", "name": "shop"},
        "labels": [["span_name", "POST /pay"]], "p95_ms": 2310.0,
    });
    stored("span-latency", sentinel::finding::ProbeKind::Traces, "shop", evidence)
}

fn everything() -> Vec<sentinel::finding::Finding> {
    let mut found = metrics();
    found.extend(logs());
    found.extend(alerts());
    found.extend(tests());
    found.push(traces());
    found
}

fn context(config: &sentinel::config::Config) -> sentinel::render::Context<'_> {
    sentinel::render::Context {
        grafana_url: config.policy().grafana_url(),
        garimpo_url: config.policy().garimpo_url(),
        evidence: sentinel::config::EvidencePolicy::Templates,
        audience: sentinel::render::Audience::Private,
        now: now(),
    }
}

fn is_plain(text: &str) -> Result<(), String> {
    if let Some(setting) = SETTINGS.iter().find(|setting| text.contains(*setting)) {
        return Err(format!("names the setting {setting}"));
    }
    let marks = ["<num>", "<str>", "<hex>", "level=", "caller=", "component=", "ts=", "`", "  "];
    if let Some(mark) = marks.iter().find(|mark| text.contains(*mark)) {
        return Err(format!("contains {mark:?}"));
    }
    Ok(())
}

fn sentences(text: &str) -> usize {
    let ends = |text: &str| text.ends_with(['.', '!', '?', '”']);
    text.split(' ').filter(|word| ends(word)).count()
}

#[test]
fn every_title_names_its_subject_and_the_problem_in_a_few_plain_words() {
    let config = homelab();
    let rules: Vec<String> = config
        .metric_probes()
        .iter()
        .map(|probe| probe.name().as_str().to_owned())
        .filter(|name| name.contains('-'))
        .chain(["error-logs", "span-latency", "tests-shop"].map(str::to_owned))
        .collect();
    let found = everything();
    assert!(found.len() > 40, "only {} findings", found.len());
    for finding in &found {
        let problem = sentinel::problem::of(finding);
        let title = finding.title();
        assert_eq!(title, problem.title, "each finding gets its title from the one function");
        assert_eq!(is_plain(title), Ok(()), "{title}");
        assert!(!title.contains(['…', '=', '<', '>', '{', '"']), "{title}");
        assert!(!title.ends_with(['.', ',', ':', ';']), "{title}");
        let words = title.split(' ').count();
        assert!((3..=sentinel::problem::TITLE_WORDS_MAX).contains(&words), "{words}: {title}");
        assert!(!rules.iter().any(|rule| title.contains(rule.as_str())), "{title}");
        let named = [finding.subject().as_str(), problem.who.as_str()];
        let is_named = named.iter().any(|name| title.contains(name));
        let has_none = matches!(
            problem.kind,
            sentinel::problem::Kind::NoWorker
                | sentinel::problem::Kind::NetworkFailures
                | sentinel::problem::Kind::DatabaseConnections
                | sentinel::problem::Kind::RequestErrors
        ) || finding.alert().is_some_and(|alert| alert.labels().len() == 1);
        assert!(is_named || has_none, "{title} doesn't name {named:?}");
    }
}

#[test]
fn every_problem_is_explained_and_has_options_that_are_about_it() {
    let config = homelab();
    let mut unknown = Vec::new();
    let mut wrong = Vec::new();
    for finding in &everything() {
        let problem = sentinel::problem::of(finding);
        let title = finding.title();
        let plain = sentinel::solution::plain(
            finding,
            context(&config),
            sentinel::solution::Investigated::default(),
        );
        let mut shown = vec![problem.what_is_wrong()];
        assert_ne!(problem.matters.as_ref(), Some(&shown[0]), "{title}");
        shown.extend(problem.matters.clone());
        for text in &shown {
            assert!(sentences(text) >= 1, "{title}: {text}");
        }
        shown.extend(problem.cause.clone());
        shown.extend(plain.claims.iter().map(|claim| claim.text.clone()));
        shown.extend(
            plain.sources.iter().flat_map(|source| [source.label.clone(), source.text.clone()]),
        );
        for offer in &plain.offers {
            shown.extend([offer.title.clone(), offer.summary.clone()]);
            assert!(offer.prompt.contains("## What to change"), "{title}");
        }
        for text in &shown {
            assert_eq!(is_plain(text), Ok(()), "{title}: {text}");
        }
        let grade = sentinel::grade::finding(
            finding,
            sentinel::grade::Course { now: true, came_back: false },
        );
        assert_eq!(is_plain(&grade.reason), Ok(()), "{title}: {}", grade.reason);

        if let Some(why) = problem.no_recommendation() {
            unknown.push(title.to_owned());
            assert!(why.starts_with("garimpo has no fix for this one. Look first at "));
            assert!(plain.offers[0].ratings.is_none() && plain.offers.len() == 1, "{title}");
            continue;
        }
        assert_eq!(plain.offers.len(), problem.fixes.len());
        assert!((1..=sentinel::problem::FIXES_MAX).contains(&problem.fixes.len()), "{title}");
        let mut titles = std::collections::BTreeSet::new();
        for fix in &problem.fixes {
            let verb = fix.title.split(' ').next().unwrap();
            let is_good = VERBS.contains(&verb)
                && !sentinel::solution::vague::says_nothing(&fix.title)
                && fix.title.split(' ').count() <= FIX_WORDS_MAX
                && (2..=3).contains(&sentences(&fix.summary))
                && titles.insert(fix.title.clone());
            if !is_good {
                wrong.push(format!("{title}: {}. {}", fix.title, fix.summary));
            }
        }
        if problem.fixes.len() < 2 {
            wrong.push(format!("{title} has no alternative"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
    assert_eq!(
        unknown,
        [
            "The public sites answered 30 requests with an error",
            "shop logs errors that are new",
            "shop logs 63 times more errors than before",
            "shop logs “failed to price the cart of a guest”",
            "certs logs “order is invalid”",
            "shop logged 221 error lines in 60 minutes",
            "shop: Pool empty",
            "Ingester flush queue lagging"
        ],
        "only what nobody can know has no recommendation"
    );
}

#[test]
fn log_errors_are_named_by_what_failed() {
    let titles: Vec<_> = logs().iter().map(|finding| finding.title().to_owned()).collect();
    assert_eq!(
        titles,
        [
            "log-store rejects log lines that arrive too late",
            "tunnel logs visitors who leave early as errors",
            "shop gets no database connection",
            "shop logs errors that are new",
            "shop logs 63 times more errors than before",
            "shop logs “failed to price the cart of a guest”",
            "certs logs “order is invalid”",
            "shop logged 221 error lines in 60 minutes",
        ]
    );
}

#[test]
fn errors_that_differ_only_at_the_end_are_one_line_of_evidence() {
    let lines = ["write failed for shard 1 of tenant a: slow disk", LATE, LATE];
    let same: Vec<String> =
        ["a", "b", "c"].iter().map(|end| format!("{LATE} tenant={end}{end}{end}")).collect();
    let same: Vec<&str> = same.iter().map(String::as_str).chain(lines).collect();
    let finding = logged("log-store", &same, 0.0);
    let config = homelab();
    let sources = sentinel::solution::sources(&finding, context(&config));
    let messages: Vec<_> = sources.iter().filter(|source| source.label == "Message").collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages[0].text.starts_with("Logged 5 times: “write operation failed"));
    let detail = messages[0].detail.as_ref().unwrap();
    assert!(detail.contains("level=error"), "the raw pattern is still there: {detail}");
}

#[test]
fn evidence_stored_with_its_query_in_the_text_keeps_the_query_one_click_away() {
    let stored = |label: &str, text: &str| {
        sentinel::solution::Source {
            id: "e1".to_owned(),
            label: label.to_owned(),
            text: text.to_owned(),
            detail: None,
            url: None,
        }
        .folded()
    };
    let metric = "`3`, and the probe reports each value >= `3`, for `pod=shop-1`, from `sum(up)`";
    let pattern = "12 times `level=error msg=\"failed to price the cart\" id=<num>`";
    let alert = "`DiskFull` has been firing since Dec 23, for `host=box`";
    let crash = "Target `parse` has a `crash` at commit `abc`, with signature `def`";
    let shapes = [
        ("Metric", metric, "The last value was 3."),
        ("Traces", metric, "The last value was 3."),
        ("Log pattern", pattern, "Logged 12 times: “failed to price the cart”"),
        ("Alert", alert, "DiskFull has been firing since Dec 23."),
        ("Crash", crash, "Target parse has a crash."),
    ];
    for (label, text, plain) in shapes {
        let source = stored(label, text);
        assert_eq!(source.text, plain);
        assert_eq!(source.detail.as_deref(), Some(text), "nothing is lost");
        assert_eq!(source.clone().folded(), source);
    }
    let command = stored("Reproducer", "`dev fuzz parse artifact`");
    assert_eq!(command.detail.as_deref(), Some("dev fuzz parse artifact"));
    let runs = stored("Runs", "The last 3 runs of `parse` failed");
    assert_eq!((runs.text.as_str(), runs.detail), ("The last 3 runs of `parse` failed", None));
}

#[test]
fn a_runbook_shows_the_commands_with_the_names_of_the_finding() {
    let config = homelab();
    let probe = config
        .metric_probes()
        .iter()
        .find(|probe| probe.runbook().is_some_and(|runbook| runbook.contains("<namespace>")))
        .unwrap();
    let labels = |namespace: &str| {
        let labels = [
            ("namespace", namespace),
            ("workload", "shop"),
            ("container", "shop"),
            ("reason", "ImagePullBackOff"),
        ];
        labels.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect()
    };
    let filled = |namespace: &str| {
        let sample = sentinel::sources::Sample::new(labels(namespace), 30.0);
        let found = sentinel::detect::metric(probe, &[sample]);
        sentinel::problem::runbook(&found[0]).unwrap()
    };
    let good = filled("shops");
    assert!(good.contains("-n shops") && !good.contains("<namespace>"), "{good}");
    for bad in ["$(reboot)", "a; reboot", "-f", "a b"] {
        assert!(filled(bad).contains("<namespace>"), "{bad} never becomes part of a command");
    }
}

fn fired(labels: &[(&str, &str)]) -> sentinel::finding::Finding {
    let labels: std::collections::BTreeMap<_, _> = labels.iter().copied().collect();
    let body = serde_json::json!([{"labels": labels, "annotations": {},
        "startsAt": "2026-12-24T02:00:00Z", "status": {"state": "active"}}]);
    let alerts = sentinel::sources::parse_alerts(body.to_string().as_bytes()).unwrap();
    let config = homelab();
    sentinel::detect::alerts(&config.alert_probes()[0], &alerts, now()).remove(0)
}

#[test]
fn an_alert_without_a_name_in_words_still_has_a_title() {
    for name in ["", " ", "-", "___"] {
        assert_eq!(fired(&[("alertname", name)]).title(), "Unnamed alert", "{name:?}");
        let named = fired(&[("alertname", name), ("app", "shop")]);
        assert_eq!(named.title(), "shop: unnamed alert", "{name:?}");
    }
    assert_eq!(fired(&[]).title(), "Unnamed alert");
}

#[test]
fn a_name_that_is_only_part_of_a_word_does_not_name_the_subject() {
    for (name, title) in
        [("ReloadFails", "elo: Reload fails"), ("pool-of-elo-empty", "Pool of elo empty")]
    {
        assert_eq!(fired(&[("alertname", name), ("app", "elo")]).title(), title);
    }
}

#[test]
fn a_rare_line_with_a_known_cause_does_not_name_a_flood_of_other_errors() {
    let flood = [CLAUSE, CLAUSE, CLAUSE, POOL];
    assert_eq!(
        logged("shop", &flood, 0.0).title(),
        "shop logs “failed to price the cart of a guest”"
    );
    let unreadable = [STRANGE, STRANGE, STRANGE, POOL];
    assert_eq!(logged("shop", &unreadable, 0.0).title(), "shop gets no database connection");
}

#[test]
fn a_public_brief_masks_the_subject_before_it_escapes_markdown() {
    let config = homelab();
    let context = sentinel::render::Context {
        audience: sentinel::render::Audience::Public,
        ..context(&config)
    };
    let finding = logged("ana.dias@example.com", &[POOL], 0.0);
    let plain =
        sentinel::solution::plain(&finding, context, sentinel::solution::Investigated::default());
    for offer in &plain.offers {
        for text in [&offer.title, &offer.summary, &offer.prompt] {
            assert!(!text.contains("ana.dias@"), "{text}");
        }
    }
}

fn measured(
    title: &str,
    subject: &str,
    query: &str,
    labels: &[[&str; 2]],
) -> sentinel::finding::Finding {
    let evidence = serde_json::json!({
        "kind": "metric", "datasource_uid": "mimir", "query": query, "value": 3.0,
        "comparison": ">", "threshold": 0.0, "labels": labels,
    });
    sentinel::finding::Finding::from_parts(
        sentinel::fingerprint::Fingerprint::parse("00000000000000d2").unwrap(),
        sentinel::config::ProbeName::parse("queue-depth").unwrap(),
        sentinel::finding::ProbeKind::Metric,
        sentinel::finding::Subject::from_label(Some(subject)),
        sentinel::finding::Severity::Warning,
        title,
        None,
        serde_json::from_value(evidence).unwrap(),
    )
}

#[test]
fn a_rule_whose_title_has_no_label_to_show_is_named_by_the_rule() {
    assert_eq!(measured("", "", "up", &[]).title(), "Queue depth is past its limit");
    assert_eq!(measured("", "shop", "up", &[]).title(), "shop: queue depth is past its limit");
    assert_eq!(measured("Shop waits", "shop", "up", &[]).title(), "Shop waits");
}

#[test]
fn a_container_that_waits_for_an_unknown_reason_is_not_blamed_on_its_image() {
    let query = "kube_pod_container_status_waiting_reason > 0";
    let kind = |labels: &[[&str; 2]]| {
        let finding = measured("shop waits", "shop", query, labels);
        sentinel::problem::of(&finding).kind
    };
    let image = sentinel::problem::Kind::ImagePull;
    let stuck = sentinel::problem::Kind::StuckCreating;
    assert_eq!(kind(&[["reason", "ImagePullBackOff"]]), image);
    assert_eq!(kind(&[["reason", "InvalidImageName"]]), image);
    assert_eq!(kind(&[["reason", "RunContainerError"]]), stuck);
    assert_eq!(kind(&[]), stuck);
}

fn with_runbook(name: &str, summary: Option<&str>) -> sentinel::finding::Finding {
    let mut annotations = std::collections::BTreeMap::from([(
        "runbook",
        "Restart the exporter: kubectl rollout restart deployment/exporter -n <namespace>. Then \
         read its log.",
    )]);
    annotations.extend(summary.map(|text| ("summary", text)));
    let body = serde_json::json!([{
        "labels": {"alertname": name, "app": "shop", "namespace": "shops"},
        "annotations": annotations, "startsAt": "2026-12-24T02:00:00Z",
        "status": {"state": "active"},
    }]);
    let alerts = sentinel::sources::parse_alerts(body.to_string().as_bytes()).unwrap();
    let config = homelab();
    sentinel::detect::alerts(&config.alert_probes()[0], &alerts, now()).remove(0)
}

fn plain(
    finding: &sentinel::finding::Finding,
    investigated: sentinel::solution::Investigated<'_>,
) -> sentinel::solution::Plain {
    sentinel::solution::plain(finding, context(&homelab()), investigated)
}

fn model_solution(title: &str) -> sentinel::solution::Solution {
    serde_json::from_value(serde_json::json!({
        "title": title, "summary": "It ends the wait.", "impact": "high", "scope": "low",
        "risk": "low", "where_to_look": "The pool.", "what_to_change": "Its size.",
        "how_to_know_it_worked": "Nobody waits.", "what_not_to_touch": "The rest.",
        "evidence": ["e1"],
    }))
    .unwrap()
}

#[test]
fn the_runbook_of_an_alert_is_its_recommended_fix() {
    let finding = with_runbook("PoolEmpty", Some("Orders of shop fail"));
    let rules = plain(&finding, sentinel::solution::Investigated::default());
    assert_eq!(rules.author, sentinel::solution::Author::Runbook);
    assert_eq!(sentinel::solution::recommended(&finding).as_deref(), Some("Follow the runbook"));
    let [offer] = &rules.offers[..] else { panic!("{:?}", rules.offers) };
    assert!(offer.is_runbook && offer.ratings.is_none());
    assert_eq!(offer.title, "Follow the runbook");
    let (_, change) = offer.prompt.split_once("## What to change").unwrap();
    assert!(change.contains("kubectl rollout restart deployment/exporter -n shops"), "{change}");
    assert_eq!(offer.prompt.matches("kubectl rollout").count(), 1, "{}", offer.prompt);

    let known = with_runbook("DiskFull", None);
    let rules = plain(&known, sentinel::solution::Investigated::default());
    assert_eq!(rules.author, sentinel::solution::Author::Rules);
    assert_eq!(rules.offers.len(), sentinel::solution::SOLUTIONS_MAX);
    let marked: Vec<_> = rules.offers.iter().map(|offer| offer.is_runbook).collect();
    assert_eq!(marked, [true, false, false], "the runbook comes first");

    let solutions = ["Raise the pool", "Close idle connections", "Add a replica"];
    let solutions = solutions.map(model_solution);
    let investigated =
        sentinel::solution::Investigated { solutions: &solutions, ..Default::default() };
    let model = plain(&finding, investigated);
    assert_eq!(model.author, sentinel::solution::Author::Model);
    let titles: Vec<_> = model.offers.iter().map(|offer| offer.title.as_str()).collect();
    assert_eq!(titles, ["Follow the runbook", "Raise the pool", "Close idle connections"]);
}

#[test]
fn an_alert_says_what_stops_working_in_its_own_words_or_not_at_all() {
    let of = |summary| sentinel::problem::of(&with_runbook("PoolEmpty", summary));
    let told = of(Some("Orders of shop fail"));
    assert_eq!(told.matters.as_deref(), Some("Orders of shop fail."));
    assert_eq!(told.what_is_wrong(), "The alert “Pool empty” is firing.");
    let silent = of(None);
    assert_eq!(silent.matters, None);
    let grade = sentinel::grade::finding(
        &with_runbook("PoolEmpty", None),
        sentinel::grade::Course { now: true, came_back: false },
    );
    assert_ne!(grade.reason, "");
}

#[test]
fn a_model_adds_only_facts_that_the_rules_dont_have() {
    let finding = logged("shop", &[POOL], 0.0);
    let problem = sentinel::problem::of(&finding);
    let source = |id: &str, label: &str, text: &str| sentinel::solution::Source {
        id: id.to_owned(),
        label: label.to_owned(),
        text: text.to_owned(),
        detail: None,
        url: None,
    };
    let sources = [
        source("e1", "Error lines", "40 error lines in 60 minutes"),
        source("e2", "Message", "Logged 3 times: “too many clients already”"),
    ];
    let claim = |text: &str, cited: &str| sentinel::solution::Claim {
        text: text.to_owned(),
        sources: vec![cited.to_owned()],
    };
    let old = claim(
        "This failure is detected because the deployment failure metric is greater than zero.",
        "e2",
    );
    let measured = claim("The errors rose.", "e1");
    let fact = claim("A nightly import keeps 90 connections open.", "e2");
    let texts = |claims: &[sentinel::solution::Claim]| {
        let investigated =
            sentinel::solution::Investigated { claims, sources: &sources, ..Default::default() };
        let plain = plain(&finding, investigated);
        for claim in &plain.claims {
            for id in &claim.sources {
                assert!(plain.sources.iter().any(|source| source.id == *id), "{id}");
            }
        }
        plain.claims.into_iter().map(|claim| claim.text).collect::<Vec<_>>()
    };
    let rules = texts(&[]);
    assert_eq!(rules[..2], [problem.what_is_wrong(), problem.matters.unwrap()]);
    assert_eq!(texts(&[old.clone(), measured.clone()]), rules, "an old text adds nothing");
    let with_fact = texts(&[old, measured, fact.clone()]);
    assert_eq!(with_fact, [rules[0].clone(), rules[1].clone(), fact.text]);
}
