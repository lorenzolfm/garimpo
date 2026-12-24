const HOMELAB: &str = include_str!("../../examples/sentinel-homelab.toml");
const CASES: &str = include_str!("probes.toml");

#[derive(serde::Deserialize)]
struct Cases {
    case: Vec<Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    probe: String,
    name: String,
    #[serde(default)]
    answers: Vec<Answer>,
}

#[derive(serde::Deserialize)]
struct Answer {
    labels: std::collections::BTreeMap<String, String>,
    value: f64,
    subject: Option<String>,
    title: Option<String>,
}

impl Case {
    fn response(&self) -> Vec<u8> {
        let result: Vec<serde_json::Value> = self
            .answers
            .iter()
            .map(|answer| {
                serde_json::json!({"metric": answer.labels,
                    "value": [1_797_984_000, answer.value.to_string()]})
            })
            .collect();
        serde_json::json!({"status": "success",
            "data": {"resultType": "vector", "result": result}})
        .to_string()
        .into_bytes()
    }

    fn findings(&self) -> Vec<(&str, &str)> {
        self.answers
            .iter()
            .filter_map(|answer| Some((answer.subject.as_deref()?, answer.title.as_deref()?)))
            .collect()
    }
}

fn homelab() -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(HOMELAB)
}

fn sample(service: &str, value: f64) -> sentinel::sources::Sample {
    let labels = [("service_name".to_owned(), service.to_owned())];
    sentinel::sources::Sample::new(std::collections::BTreeMap::from(labels), value)
}

fn at(text: &str) -> Result<time::OffsetDateTime, time::error::Parse> {
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
}

#[test]
fn every_metric_probe_reports_its_recorded_problem_and_stays_quiet_otherwise() {
    let config = homelab().unwrap();
    let cases: Cases = toml::from_str(CASES).unwrap();
    for case in &cases.case {
        let probe = config
            .metric_probes()
            .iter()
            .find(|probe| probe.name().as_str() == case.probe)
            .unwrap_or_else(|| panic!("no probe is called {}", case.probe));
        let samples = sentinel::sources::parse_vector(&case.response()).unwrap();
        let found = sentinel::detect::metric(probe, &samples);
        let found: Vec<(&str, &str)> =
            found.iter().map(|finding| (finding.subject().as_str(), finding.title())).collect();
        assert_eq!(found, case.findings(), "{}: {}", case.probe, case.name);
    }
    for probe in config.metric_probes() {
        let (firing, quiet): (Vec<&Case>, Vec<&Case>) = cases
            .case
            .iter()
            .filter(|case| case.probe == probe.name().as_str())
            .partition(|case| !case.findings().is_empty());
        assert!(!firing.is_empty(), "{} has no case that fires", probe.name().as_str());
        assert!(!quiet.is_empty(), "{} has no case that stays quiet", probe.name().as_str());
    }
}

#[test]
fn the_log_probe_reports_a_new_error_and_a_spike_but_no_steady_or_rare_errors() {
    let config = homelab().unwrap();
    let probe = &config.log_probes()[0];
    let current = [
        sample("serialmint", 25.0),
        sample("elo", 90.0),
        sample("lune", 60.0),
        sample("atlas", 19.0),
    ];
    let day_before = [sample("elo", 20.0), sample("lune", 50.0)];
    let flags = sentinel::detect::log_flags(probe, &current, &day_before);
    let mut subjects: Vec<&str> = flags.iter().map(|flag| flag.subject().as_str()).collect();
    subjects.sort_unstable();
    assert_eq!(subjects, ["elo", "serialmint"]);
}

#[test]
fn the_log_probe_never_reads_the_exporter_noise() {
    let config = homelab().unwrap();
    let probe = &config.log_probes()[0];
    let filter = r#"{namespace="default"} != "opentelemetry_sdk" | detected_level=~""#;
    for baseline in [false, true] {
        assert!(sentinel::detect::log_volume_query(probe, baseline).contains(filter));
    }
    assert!(
        sentinel::detect::log_lines_query(probe, "elo")
            .contains(r#"service_name="elo"} != "opentelemetry_sdk" | detected_level=~""#)
    );
}

#[test]
fn the_alert_probe_waits_fifteen_minutes_and_leaves_out_what_a_probe_covers() {
    let config = homelab().unwrap();
    let probe = &config.alert_probes()[0];
    let alert = |name: &str, starts_at: &str| {
        serde_json::json!({"labels": {"alertname": name, "severity": "warning"},
            "annotations": {}, "startsAt": starts_at, "status": {"state": "active"}})
    };
    let body = serde_json::Value::Array(vec![
        alert("Scheduled backup failed", "2026-12-23T01:15:00Z"),
        alert("Loki ingestion is lagging", "2026-12-23T01:16:00Z"),
        alert("Node root filesystem is nearly full", "2026-12-22T22:00:00Z"),
    ]);
    let found = sentinel::sources::parse_alerts(body.to_string().as_bytes()).unwrap();
    let findings = sentinel::detect::alerts(probe, &found, at("2026-12-23T01:30:00Z").unwrap());
    let titles: Vec<&str> = findings.iter().map(sentinel::finding::Finding::title).collect();
    assert_eq!(titles, ["Scheduled backup failed"]);
}
