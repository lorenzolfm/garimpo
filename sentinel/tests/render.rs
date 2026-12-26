const NOTICE: &str = "\n\n_(evidence truncated)_\n\n";
const COMMENT_KEPT_MAX: usize = sentinel::render::BODY_MAX_CHARS - NOTICE.len() - 2;

const DISK: &str = r#"
[sentinel]
default_repo = "acme/ops"
grafana_url = "https://grafana.example/"

[[metric_probe]]
name = "disk-full"
datasource_uid = "mimir"
promql = "max by (host, mount) (disk_used_ratio)"
op = ">="
threshold = 0.9
identity_labels = ["host", "mount"]
subject_label = "host"
severity = "critical"
title = "disk {mount} at {value}"
runbook = "df -h"

[[metric_probe]]
name = "host-first"
datasource_uid = "mimir"
promql = "max by (host) (disk_used_ratio)"
op = ">="
threshold = 0.9
subject_label = "host"
title = "{host} is out of disk"

[[metric_probe]]
name = "shouting"
datasource_uid = "mimir"
promql = "max by (host) (disk_used_ratio)"
op = ">="
threshold = 0.9
subject_label = "host"
title = "DB-1"

[[alert_probe]]
name = "grafana-alerts"
subject_labels = ["app", "alertname"]
"#;

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn sample(pairs: &[(&str, &str)], value: f64) -> sentinel::sources::Sample {
    sentinel::sources::Sample::new(
        pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect(),
        value,
    )
}

fn metric_finding(
    config: &sentinel::config::Config,
    probe: usize,
    pairs: &[(&str, &str)],
) -> Result<sentinel::finding::Finding, String> {
    let probe = config.metric_probes().get(probe).ok_or("no such metric probe")?;
    sentinel::detect::metric(probe, &[sample(pairs, 0.95)])
        .into_iter()
        .next()
        .ok_or_else(|| "the sample did not breach".to_owned())
}

fn alert_finding(
    config: &sentinel::config::Config,
    alert: &serde_json::Value,
) -> Result<sentinel::finding::Finding, String> {
    let body = serde_json::Value::Array(vec![alert.clone()]).to_string();
    let alerts =
        sentinel::sources::parse_alerts(body.as_bytes()).map_err(|error| error.to_string())?;
    let probe = config.alert_probes().first().ok_or("no alert probe")?;
    sentinel::detect::alerts(probe, &alerts, now())
        .into_iter()
        .next()
        .ok_or_else(|| "the alert was not taken".to_owned())
}

fn disk_alert(generator_url: &str) -> serde_json::Value {
    serde_json::json!({
        "labels": {"alertname": "DiskFull", "app": "elo", "severity": "critical"},
        "annotations": {"summary": "disk #3 is *full*", "description": "line one\nline two"},
        "startsAt": "2026-12-12T20:00:00Z",
        "generatorURL": generator_url,
        "status": {"state": "active"},
    })
}

fn bare() -> sentinel::render::Context<'static> {
    sentinel::render::Context {
        grafana_url: None,
        garimpo_url: None,
        audience: sentinel::render::Audience::Private,
        evidence: sentinel::config::EvidencePolicy::Templates,
        now: now(),
    }
}

fn linked(config: &sentinel::config::Config) -> sentinel::render::Context<'_> {
    sentinel::render::Context {
        grafana_url: config.policy().grafana_url(),
        garimpo_url: None,
        audience: sentinel::render::Audience::Private,
        evidence: sentinel::config::EvidencePolicy::Templates,
        now: now(),
    }
}

fn rule_link_shown(config: &sentinel::config::Config, generator_url: &str) -> Result<bool, String> {
    let finding = alert_finding(config, &disk_alert(generator_url))?;
    let comment = sentinel::render::recurrence_comment_with_explanation(&finding, bare(), None);
    let line = format!("- [Open the alert rule in Grafana]({generator_url})\n");
    if comment.contains(&line) {
        return Ok(true);
    }
    if comment.contains("[Open the alert rule") {
        return Err(format!("a mangled rule link: {comment}"));
    }
    Ok(false)
}

fn wide_config() -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(&format!(
        r#"
[sentinel]
default_repo = "acme/ops"
grafana_url = "https://grafana.example"

[[metric_probe]]
name = "wide"
datasource_uid = "mimir"
promql = "{}"
op = ">"
threshold = 0
subject_label = "host"
title = "wide"
runbook = "look closer"
"#,
        "`".repeat(3860)
    ))
}

fn wide_finding(
    config: &sentinel::config::Config,
    pad: usize,
) -> Result<sentinel::finding::Finding, String> {
    let mut labels: std::collections::BTreeMap<String, String> =
        (0..31).map(|index| (format!("{}{index:03}", "`".repeat(125)), "`".repeat(256))).collect();
    labels.insert("pad".to_owned(), "p".repeat(pad));
    let probe = config.metric_probes().first().ok_or("no metric probe")?;
    sentinel::detect::metric(probe, &[sentinel::sources::Sample::new(labels, 1.0)])
        .into_iter()
        .next()
        .ok_or_else(|| "the sample did not breach".to_owned())
}

fn pad_to_fill_a_comment(config: &sentinel::config::Config) -> Result<usize, String> {
    let shortest = sentinel::render::recurrence_comment_with_explanation(
        &wide_finding(config, 1)?,
        linked(config),
        None,
    );
    let length = shortest.chars().count();
    let pad = COMMENT_KEPT_MAX
        .checked_sub(length)
        .map(|missing| missing + 1)
        .ok_or_else(|| format!("the shortest wide comment is already {length} characters"))?;
    if pad > sentinel::render::LABEL_VALUE_SHOWN_MAX_CHARS {
        return Err(format!("the wide comment is {length} characters, too short to fill"));
    }
    Ok(pad)
}

#[test]
fn a_query_in_logql_is_shown_as_logql() {
    let config = sentinel::config::parse(&DISK.replace("promql = ", "logql = ")).unwrap();
    let finding = metric_finding(&config, 0, &[("host", "db-1"), ("mount", "/var")]).unwrap();
    let draft = sentinel::render::issue(&finding, config.route_for(finding.subject()), bare());
    let query = "```logql\nmax by (host, mount) (disk_used_ratio)\n```";
    assert!(draft.body.contains(query), "{}", draft.body);
}

#[test]
fn a_metric_issue_reads_facts_evidence_labels_runbook_and_teaching_before_its_marker() {
    let config = sentinel::config::parse(DISK).unwrap();
    let finding = metric_finding(&config, 0, &[("host", "db-1"), ("mount", "/var")]).unwrap();
    let draft = sentinel::render::issue(&finding, config.route_for(finding.subject()), bare());
    let footer =
        format!("<sub>Filed by garimpo sentinel. Fingerprint `{}`.</sub>", finding.fingerprint());
    let marker = sentinel::ledger::marker(finding.fingerprint(), finding.probe());
    let expected = [
        "| | |",
        "| --- | --- |",
        "| **Subject** | `db-1` |",
        "| **Priority** | Critical |",
        "| **Seen** | 2026-12-13 00:40 UTC |",
        "",
        "#### What happened",
        "",
        "The disk of db-1 has little space left. The last value was 0.95, and garimpo reports 0.9 \
         or more. Seen at 2026-12-13 00:40 UTC.",
        "",
        "#### Why it matters",
        "",
        "When it is full, nothing more can be written to it.",
        "",
        "#### Likely cause",
        "",
        "Images, build results, logs or backups pile up on it.",
        "",
        "#### What to do",
        "",
        "1. **Delete old images and build results on db-1** (recommended). They are the usual \
         cause, and both can be downloaded or built again. It frees the most space for the least \
         work. Impact high, scope low, risk low.",
        "2. **Limit how much the directory that grew may keep**. Set a shorter retention or a size \
         limit for it. That stops the disk from filling up again. Impact high, scope medium, \
         risk low.",
        "3. **Move data to a larger disk**. It helps if everything on the disk is needed. Whatever \
         uses the data stops while it moves. Impact medium, scope high, risk medium.",
        "",
        "#### Evidence",
        "",
        "The value `0.95` breached >= `0.9` for this query:",
        "",
        "```promql",
        "max by (host, mount) (disk_used_ratio)",
        "```",
        "",
        "Labels:",
        "",
        "- `host` = `db-1`",
        "- `mount` = `/var`",
        "",
        "#### Runbook",
        "",
        "```text",
        "df -h",
        "```",
        "",
        "#### Teaching Sentinel",
        "",
        "- Fixed it? Close this issue as **completed**. If it comes back, Sentinel suggests \
         reopening it as a regression.",
        "- Not worth tracking? Close it as **not planned**. Sentinel mutes this finding until \
         someone reopens the issue.",
        "",
        footer.as_str(),
        "",
        marker.as_str(),
        "",
    ]
    .join("\n");
    assert_eq!(draft.body, expected);
    assert_eq!(draft.title, "[sentinel] The disk of db-1 is almost full");
    assert_eq!(draft.labels, ["sentinel", "sentinel:critical", "sentinel:metric"]);
}

#[test]
fn a_recurrence_comment_shows_the_alert_its_age_summary_description_labels_and_rule_link() {
    let config = sentinel::config::parse(DISK).unwrap();
    let url = "https://grafana.example/alerting/abc/view";
    let finding = alert_finding(&config, &disk_alert(url)).unwrap();
    let footer =
        format!("<sub>Filed by garimpo sentinel. Fingerprint `{}`.</sub>", finding.fingerprint());
    let details = [
        "The disk of elo has little space left. Seen at 2026-12-13 00:40 UTC.",
        "",
        "#### Why it matters",
        "",
        "When it is full, nothing more can be written to it.",
        "",
        "#### Likely cause",
        "",
        "Images, build results, logs or backups pile up on it.",
        "",
        "#### What to do",
        "",
        "1. **Delete old images and build results on elo** (recommended). They are the usual \
         cause, and both can be downloaded or built again. It frees the most space for the least \
         work. Impact high, scope low, risk low.",
        "2. **Limit how much the directory that grew may keep**. Set a shorter retention or a size \
         limit for it. That stops the disk from filling up again. Impact high, scope medium, \
         risk low.",
        "3. **Move data to a larger disk**. It helps if everything on the disk is needed. Whatever \
         uses the data stops while it moves. Impact medium, scope high, risk medium.",
        "",
        "#### Evidence",
        "",
        "Grafana alert `DiskFull` has been firing since 2026-12-12 20:00 UTC (4 h 40 min).",
        "",
        "> disk \\#3 is \\*full\\*",
        "",
        "```text",
        "line one",
        "line two",
        "```",
        "",
        "Labels:",
        "",
        "- `alertname` = `DiskFull`",
        "- `app` = `elo`",
        "- `severity` = `critical`",
        "",
        "#### Look closer",
        "",
        "- [Open the alert rule in Grafana](https://grafana.example/alerting/abc/view)",
        "",
        footer.as_str(),
        "",
    ]
    .join("\n");
    assert_eq!(
        sentinel::render::recurrence_comment_with_explanation(&finding, linked(&config), None),
        format!("**Still happening.** {details}")
    );
    assert_eq!(
        sentinel::render::regression_comment(&finding, bare()),
        format!(
            "**Regressed.** This was closed as completed, and Sentinel saw it again. {details}"
        )
    );
}

#[test]
fn titles_name_the_subject_only_when_the_finding_title_does_not_already() {
    let config = sentinel::config::parse(DISK).unwrap();
    let title = |probe: usize, pairs: &[(&str, &str)]| {
        sentinel::render::title(&metric_finding(&config, probe, pairs).unwrap())
    };
    let full = "[sentinel] The disk of db-1 is almost full";
    assert_eq!(title(0, &[("host", "db-1"), ("mount", "/")]), full);
    assert_eq!(title(1, &[("host", "db-1")]), "[sentinel] db-1 is out of disk");
    assert_eq!(title(2, &[("host", "db-1")]), "[sentinel] DB-1");
    assert_eq!(title(2, &[("host", "db-2")]), "[sentinel] db-2: DB-1");
}

#[test]
fn a_metric_issue_links_grafana_explore_over_the_last_six_hours() {
    let config = sentinel::config::parse(DISK).unwrap();
    let finding = metric_finding(&config, 0, &[("host", "db-1"), ("mount", "/var")]).unwrap();
    let draft =
        sentinel::render::issue(&finding, config.route_for(finding.subject()), linked(&config));
    let explore = sentinel::render::explore_url(
        config.policy().grafana_url().unwrap(),
        "mimir",
        "max by (host, mount) (disk_used_ratio)",
        now() - time::Duration::hours(6),
        now(),
    );
    assert!(
        draft.body.contains(&format!(
            "\n#### Look closer\n\n- [Open the query in Grafana Explore]({explore})\n"
        )),
        "{}",
        draft.body
    );
}

#[test]
fn explore_links_carry_their_range_in_unix_milliseconds() {
    let grafana = sentinel::config::GrafanaUrl::parse("https://grafana.example").unwrap();
    let url =
        sentinel::render::explore_url(&grafana, "mimir", "up", now() - time::Duration::HOUR, now());
    assert!(url.contains("%22from%22%3A%221797118800000%22"), "{url}");
    assert!(url.contains("%22to%22%3A%221797122400000%22"), "{url}");
}

#[test]
fn only_plain_http_rule_links_within_the_length_bound_are_shown() {
    let config = sentinel::config::parse(DISK).unwrap();
    let base = "https://grafana.example/";
    let longest = format!("{base}{}", "a".repeat(2_048 - base.len()));
    let too_long = format!("{longest}a");
    for url in ["https://grafana.example/alerting/abc/view", "http://grafana.example/x", &longest] {
        assert!(rule_link_shown(&config, url).unwrap(), "{url}");
    }
    let mut unsafe_urls = vec![
        too_long,
        "httpx://grafana.example/x".to_owned(),
        "https://".to_owned(),
        "https:///path".to_owned(),
        "https://grafana.example/a b".to_owned(),
        "https://grafana.example/a\u{7}b".to_owned(),
        "https://grafana.example/a\u{a0}b".to_owned(),
        "https://grafana.example/a\u{200b}b".to_owned(),
    ];
    unsafe_urls.extend("()<>\"'`\\".chars().map(|bad| format!("https://grafana.example/a{bad}b")));
    for url in &unsafe_urls {
        assert!(!rule_link_shown(&config, url).unwrap(), "{url}");
    }
}

#[test]
fn code_spans_pad_only_text_that_touches_a_backtick_or_is_empty() {
    assert_eq!(sentinel::render::code("plain"), "`plain`");
    assert_eq!(sentinel::render::code("`a"), "`` `a ``");
    assert_eq!(sentinel::render::code("a`"), "`` a` ``");
    assert_eq!(sentinel::render::code(""), "`  `");
}

#[test]
fn fenced_blocks_keep_sixteen_thousand_characters_and_cut_the_rest() {
    let limit = sentinel::finding::EVIDENCE_TEXT_MAX_CHARS * 8;
    let expected = format!("```text\n{}\n```\n", "a".repeat(limit));
    assert_eq!(sentinel::render::fenced(&"a".repeat(limit), "text"), expected);
    assert_eq!(sentinel::render::fenced(&"a".repeat(limit + 1), "text"), expected);
}

#[test]
fn spans_show_minutes_then_hours_then_days() {
    let span = |minutes: i64| sentinel::render::span(time::Duration::minutes(minutes));
    assert_eq!(span(-5), "0 min");
    assert_eq!(span(0), "0 min");
    assert_eq!(span(59), "59 min");
    assert_eq!(span(60), "1 h 0 min");
    assert_eq!(span(100), "1 h 40 min");
    assert_eq!(span(1_439), "23 h 59 min");
    assert_eq!(span(1_440), "1 d 0 h");
    assert_eq!(span(1_440 + 2 * 60 + 3), "1 d 2 h");
    assert_eq!(span(9 * 1_440 + 23 * 60 + 59), "9 d 23 h");
}

#[test]
fn a_comment_at_its_budget_is_kept_whole_and_one_character_more_is_truncated() {
    let config = wide_config().unwrap();
    let pad = pad_to_fill_a_comment(&config).unwrap();
    let fits = sentinel::render::recurrence_comment_with_explanation(
        &wide_finding(&config, pad).unwrap(),
        linked(&config),
        None,
    );
    assert_eq!(fits.chars().count(), COMMENT_KEPT_MAX);
    assert!(!fits.contains(NOTICE));
    let over = sentinel::render::recurrence_comment_with_explanation(
        &wide_finding(&config, pad + 1).unwrap(),
        linked(&config),
        None,
    );
    assert_eq!(over.chars().count(), COMMENT_KEPT_MAX + NOTICE.len());
    assert!(over.ends_with(NOTICE));
}

#[test]
fn an_oversized_issue_is_cut_to_exactly_the_body_limit_and_keeps_its_marker_last() {
    let config = wide_config().unwrap();
    let finding = wide_finding(&config, sentinel::render::LABEL_VALUE_SHOWN_MAX_CHARS).unwrap();
    let draft =
        sentinel::render::issue(&finding, config.route_for(finding.subject()), linked(&config));
    let marker = sentinel::ledger::marker(finding.fingerprint(), finding.probe());
    assert_eq!(draft.body.chars().count(), sentinel::render::BODY_MAX_CHARS);
    assert!(draft.body.ends_with(&format!("{NOTICE}\n{marker}\n")));
    assert_eq!(
        sentinel::ledger::parse_marker(&draft.body),
        Some((finding.fingerprint(), finding.probe().clone()))
    );
}

#[test]
fn pipe_characters_in_a_subject_stay_escaped_inside_the_facts_table() {
    let config = sentinel::config::parse(DISK).unwrap();
    let finding = metric_finding(
        &config,
        0,
        &[("host", "@everyone [phish](https://evil.example) | x"), ("mount", "/var")],
    )
    .unwrap();
    let draft = sentinel::render::issue(&finding, config.route_for(finding.subject()), bare());
    let row = draft.body.lines().find(|line| line.starts_with("| **Subject** |")).unwrap();
    assert_eq!(row, "| **Subject** | `@everyone [phish](https://evil.example) \\| x` |");
}

#[test]
fn truncating_inside_a_fenced_code_block_closes_the_fence_before_the_marker() {
    let config = sentinel::config::parse(&format!(
        r#"
[sentinel]
default_repo = "acme/ops"
grafana_url = "https://grafana.example"

[[metric_probe]]
name = "disk-full"
datasource_uid = "mimir"
promql = "{}"
op = ">"
threshold = 0
subject_label = "host"
title = "wide"
runbook = "{}"
"#,
        "`".repeat(3700),
        "r".repeat(1_024),
    ))
    .unwrap();
    let finding = wide_finding(&config, 1).unwrap();
    let draft =
        sentinel::render::issue(&finding, config.route_for(finding.subject()), linked(&config));
    assert!(draft.body.chars().count() <= sentinel::render::BODY_MAX_CHARS);
    assert!(draft.body.contains("#### Runbook\n\n```text\n"), "{}", draft.body);
    assert!(draft.body.contains("\n```\n\n_(evidence truncated)_\n\n"), "{}", draft.body);
    assert_eq!(
        sentinel::ledger::parse_marker(&draft.body),
        Some((finding.fingerprint(), finding.probe().clone()))
    );
}

#[test]
fn an_alert_summary_is_redacted_before_it_is_escaped() {
    let config = sentinel::config::parse(DISK).unwrap();
    let mut alert = disk_alert("");
    alert["annotations"] = serde_json::json!({
        "summary": "ghp_0123456789abcdefghijABCDEFGHIJ012345 of ana@example.com on 10.1.2.3",
        "description": "api_key: hunter2hunter2 of ana@example.com",
    });
    alert["labels"]["owner"] = "ana@example.com".into();
    let finding = alert_finding(&config, &alert).unwrap();
    let comment = |audience| {
        let context = sentinel::render::Context { audience, ..bare() };
        sentinel::render::recurrence_comment_with_explanation(&finding, context, None)
    };
    let private = comment(sentinel::render::Audience::Private);
    assert!(
        private.contains("> \\[REDACTED\\] of ana\\@example\\.com on 10\\.1\\.2\\.3"),
        "{private}"
    );
    assert!(!private.contains("0123456789abc") && !private.contains("hunter2"), "{private}");
    let public = comment(sentinel::render::Audience::Public);
    assert!(public.contains("> \\[REDACTED\\] of \\<email\\> on \\<ip\\>"), "{public}");
    assert!(!public.contains("ana@") && !public.contains("hunter2"), "{public}");
}

fn investigation() -> sentinel::render::Investigation {
    sentinel::render::Investigation {
        summary: "The disk filled up.".to_owned(),
        causes: vec![sentinel::render::Cause {
            title: "Old quotes stay".to_owned(),
            summary: "Nothing deletes them.".to_owned(),
            action: "Delete them.".to_owned(),
            evidence: vec!["max is 0.95 in disk_used_ratio".to_owned()],
            database_evidence: vec!["stuck is 41 in SELECT count(*) FROM quotes".to_owned()],
        }],
        fix: None,
    }
}

#[test]
fn an_investigation_keeps_database_numbers_out_of_a_public_repository() {
    let body = "Disk full.\n\n<sub>Filed by garimpo sentinel. Fingerprint 0.</sub>\n";
    let shown = |audience| sentinel::render::with_investigation(body, &investigation(), audience);
    let private = shown(sentinel::render::Audience::Private);
    assert!(private.contains("disk_used_ratio") && private.contains("stuck is 41"), "{private}");
    let public = shown(sentinel::render::Audience::Public);
    assert!(public.contains("Old quotes stay") && public.contains("disk_used_ratio"), "{public}");
    assert!(!public.contains("SELECT"), "{public}");
    assert!(!public.contains("41"), "{public}");
    assert!(public.contains("numbers from the project's database"), "{public}");
    assert_eq!(shown(sentinel::render::Audience::PublicUnclaimed), body);
}

#[test]
fn a_runbook_with_its_own_investigation_heading_stays_whole() {
    let runbook = "Start here.\n#### Investigation\nRun df -h.\n";
    let body =
        format!("```text\n{runbook}```\n\n<sub>Filed by garimpo sentinel. Fingerprint 0.</sub>\n");
    let audience = sentinel::render::Audience::Private;
    let once = sentinel::render::with_investigation(&body, &investigation(), audience);
    assert!(once.contains(runbook), "{once}");
    let twice = sentinel::render::with_investigation(&once, &investigation(), audience);
    assert_eq!(once, twice, "a new investigation replaces the old one");
}
