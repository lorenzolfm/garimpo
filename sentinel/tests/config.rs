const GARIMPO: &str = include_str!("../../examples/sentinel-garimpo.toml");
const HOMELAB: &str = include_str!("../../examples/sentinel-homelab.toml");

const MINIMAL: &str = r#"
[sentinel]
default_repo = "lorenzolfm/homelab"

[[alert_probe]]
name = "alerts"
"#;

fn errors(input: &str) -> Vec<sentinel::config::ValidationError> {
    sentinel::config::parse(input).err().map_or_else(Vec::new, |error| error.errors().to_vec())
}

fn invalid_paths(input: &str) -> Vec<String> {
    errors(input)
        .into_iter()
        .filter_map(|error| match error {
            sentinel::config::ValidationError::Invalid { path, .. }
            | sentinel::config::ValidationError::OutOfBounds { path, .. }
            | sentinel::config::ValidationError::Duplicate { path, .. }
            | sentinel::config::ValidationError::TooMany { path, .. } => Some(path),
            _ => None,
        })
        .collect()
}

#[test]
fn the_garimpo_example_scopes_probes_to_garimpo_and_templates_only() {
    let config = sentinel::config::parse(GARIMPO).unwrap();
    assert_eq!(config.policy().default_repo().to_string(), "lorenzolfm/garimpo");
    assert_eq!(config.policy().default_evidence(), sentinel::config::EvidencePolicy::Templates);
    assert_eq!(config.routes().len(), 1);
    let repos: Vec<String> = config.repos().iter().map(ToString::to_string).collect();
    assert_eq!(repos, ["lorenzolfm/garimpo"]);
    assert_eq!(config.alert_probes().len(), 1);
    let alert = &config.alert_probes()[0];
    assert_eq!(alert.name().as_str(), "garimpo-alerts");
    assert_eq!(alert.matchers().len(), 1);
    assert_eq!(alert.matchers()[0].0.as_str(), "component");
    assert_eq!(alert.matchers()[0].1, "garimpo");
    assert_eq!(config.log_probes().len(), 1);
    assert_eq!(config.log_probes()[0].name().as_str(), "garimpo-error-logs");
    assert_eq!(config.metric_probes().len(), 8);

    let find = |name: &str| {
        config.metric_probes().iter().find(|probe| probe.name().as_str() == name).unwrap()
    };
    assert!(find("garimpo-outbox-failed").query().as_str().contains("dead|expired|unhandled"));
    let stuck_queued = find("garimpo-jobs-stuck-queued").query().as_str();
    assert!(stuck_queued.contains("job_state=\"queued\""));
    assert!(stuck_queued.contains("[15m:1m]"));
    assert!(stuck_queued.contains("offset 15m"));
    let no_workers = find("garimpo-no-online-workers").query().as_str();
    assert!(no_workers.contains("worker_status=\"online\""));
    assert!(no_workers.contains("[15m:1m]"));
    assert!(find("garimpo-job-failures").query().as_str().contains("garimpo_jobs_completed_total"));
    for name in [
        "garimpo-outbox-failed",
        "garimpo-jobs-stuck-queued",
        "garimpo-no-online-workers",
        "garimpo-job-failures",
    ] {
        assert_eq!(find(name).subject_label().as_str(), "service");
    }
}

#[test]
fn the_homelab_example_parses_with_its_routes_probes_and_mutes() {
    let garimpo = sentinel::config::parse(GARIMPO).unwrap();
    let config = sentinel::config::parse(HOMELAB).unwrap();
    assert_eq!(config.policy().default_repo().to_string(), "lorenzolfm/homelab");
    assert_eq!(config.policy().default_evidence(), sentinel::config::EvidencePolicy::Templates);
    assert_eq!(
        config.policy().console_url().map(sentinel::config::ConsoleUrl::as_str),
        Some("https://garimpo.tail174781.ts.net")
    );
    assert_eq!(config.policy().limits().per_hour, 5);
    assert_eq!(config.policy().limits().per_day, 20);
    assert_eq!(config.policy().max_model_calls_per_day(), 20);
    assert_eq!(config.routes().len(), 7);
    assert_eq!(config.metric_probes().len(), 31);
    assert_eq!(config.log_probes().len(), 1);
    assert_eq!(config.alert_probes().len(), 1);
    assert_eq!(config.mutes().len(), 2);
    let repos: Vec<String> = config.repos().iter().map(ToString::to_string).collect();
    assert_eq!(
        repos,
        [
            "lorenzolfm/despesas",
            "lorenzolfm/elo",
            "lorenzolfm/garimpo",
            "lorenzolfm/hohoyou",
            "lorenzolfm/homelab",
            "lorenzolfm/lune",
            "lorenzolfm/palheiro",
            "lorenzolfm/serialmint",
        ]
    );
    for repo in config.repos() {
        assert_eq!(
            config.evidence_for_repo(repo),
            sentinel::config::EvidencePolicy::Templates,
            "{repo} must use templates evidence by default"
        );
    }
    for name in [
        "garimpo-outbox-failed",
        "garimpo-jobs-stuck-queued",
        "garimpo-no-online-workers",
        "garimpo-job-failures",
        "garimpo-out-of-memory",
    ] {
        let garimpo_probe =
            garimpo.metric_probes().iter().find(|probe| probe.name().as_str() == name).unwrap();
        let homelab_probe =
            config.metric_probes().iter().find(|probe| probe.name().as_str() == name).unwrap();
        assert_eq!(homelab_probe, garimpo_probe, "{name} drifted between garimpo and homelab");
    }
}

#[test]
fn defaults_fill_in_what_a_minimal_file_leaves_out() {
    let config = sentinel::config::parse(MINIMAL).unwrap();
    let policy = config.policy();
    assert_eq!(policy.min_severity(), sentinel::finding::Severity::Warning);
    assert_eq!(
        policy.limits(),
        sentinel::budget::Limits {
            per_hour: 5,
            per_day: 20,
            per_repo_per_hour: 3,
            per_repo_per_day: 10,
        }
    );
    assert_eq!(policy.recurrence_after(), time::Duration::hours(24));
    assert_eq!(policy.withdraw_after(), time::Duration::hours(1));
    assert_eq!(policy.quiet_after(), time::Duration::hours(24));
    assert_eq!(policy.default_evidence(), sentinel::config::EvidencePolicy::Templates);
    assert!(policy.grafana_url().is_none());
    let probe = &config.alert_probes()[0];
    assert_eq!(probe.min_active_minutes(), 0);
    let identity: Vec<&str> =
        probe.identity_labels().iter().map(sentinel::config::LabelName::as_str).collect();
    assert_eq!(identity, ["alertname"]);
}

#[test]
fn routes_match_in_order_with_wildcards_and_fall_back_to_the_default_repo() {
    let config = sentinel::config::parse(HOMELAB).unwrap();
    let repo = |subject: &str| {
        let subject = sentinel::finding::Subject::from_label(Some(subject));
        config.route_for(&subject).repo.to_string()
    };
    assert_eq!(repo("garimpo"), "lorenzolfm/garimpo");
    assert_eq!(repo("garimpo-web"), "lorenzolfm/garimpo");
    assert_eq!(repo("garimpo-worker"), "lorenzolfm/garimpo");
    assert_eq!(repo("elo-signet"), "lorenzolfm/elo");
    assert_eq!(repo("elo"), "lorenzolfm/elo");
    assert_eq!(repo("serialmint"), "lorenzolfm/serialmint");
    assert_eq!(repo("serialmint-site"), "lorenzolfm/serialmint");
    assert_eq!(repo("lune"), "lorenzolfm/lune");
    assert_eq!(repo("lune-site"), "lorenzolfm/lune");
    assert_eq!(repo("hohoyou-backend"), "lorenzolfm/hohoyou");
    assert_eq!(repo("despesas-backend"), "lorenzolfm/despesas");
    assert_eq!(repo("palheiro"), "lorenzolfm/palheiro");
    assert_eq!(repo("eloquent"), "lorenzolfm/homelab");
    assert_eq!(repo("atlas"), "lorenzolfm/homelab");
    let subject = sentinel::finding::Subject::from_label(Some("elo-testnet4"));
    let route = config.route_for(&subject);
    assert_eq!(route.evidence, sentinel::config::EvidencePolicy::Templates);
    assert_eq!(route.labels[0].as_str(), "ops");
}

#[test]
fn the_sentinel_table_is_required() {
    let found = errors("[[alert_probe]]\nname = \"alerts\"\n");
    assert!(found.iter().any(|error| matches!(
        error,
        sentinel::config::ValidationError::Invalid { path, .. } if path == "sentinel"
    )));
}

#[test]
fn a_file_without_probes_is_refused() {
    let found = errors("[sentinel]\ndefault_repo = \"a/b\"\n");
    assert!(found.contains(&sentinel::config::ValidationError::NoProbes));
}

#[test]
fn unknown_fields_are_refused_so_typos_surface() {
    let found = errors(&format!("{MINIMAL}\nmax_suggestions_per_huor = 3\n"));
    assert!(matches!(found[0], sentinel::config::ValidationError::Syntax { .. }));
}

#[test]
fn every_error_is_collected_in_one_pass() {
    let input = r#"
[sentinel]
default_repo = "not a repo"
grafana_url = "ftp://grafana"
max_suggestions_per_hour = 51
recurrence_after_hours = 0

[[route]]
subjects = []
repo = "a/b"
labels = ["has,comma"]

[[metric_probe]]
name = "Bad Name"
datasource_uid = "mimir"
promql = ""
op = ">"
threshold = 1
identity_labels = ["ok", "ok"]
subject_label = "1abc"
title = "{nope"

[[log_probe]]
name = "logs"
datasource_uid = "loki"
selector = 'namespace="default"'
window_minutes = 120
baseline_offset_hours = 1
spike_ratio = 0.5

[[mute]]
reason = "no target"

[[mute]]
probe = "missing"
reason = "unknown probe"
"#;
    let paths = invalid_paths(input);
    for expected in [
        "sentinel.default_repo",
        "sentinel.grafana_url",
        "sentinel.max_suggestions_per_hour",
        "sentinel.recurrence_after_hours",
        "route[0].subjects",
        "route[0].labels[0]",
        "metric_probe[0].name",
        "metric_probe[0].promql",
        "metric_probe[0].identity_labels[1]",
        "metric_probe[0].subject_label",
        "metric_probe[0].title",
        "log_probe[0].selector",
        "log_probe[0].baseline_offset_hours",
        "log_probe[0].spike_ratio",
        "mute[0]",
        "mute[1].probe",
    ] {
        assert!(paths.iter().any(|path| path == expected), "{expected} missing from {paths:?}");
    }
}

#[test]
fn probe_names_are_unique_across_kinds() {
    let input = r#"
[sentinel]
default_repo = "a/b"

[[alert_probe]]
name = "same"

[[log_probe]]
name = "same"
datasource_uid = "loki"
selector = '{namespace="default"}'
"#;
    assert!(errors(input).iter().any(|error| matches!(
        error,
        sentinel::config::ValidationError::Duplicate { value, .. } if value == "same"
    )));
}

#[test]
fn a_file_over_the_byte_cap_is_refused_before_parsing() {
    let input = "#".repeat(sentinel::config::CONFIG_BYTES_MAX + 1);
    assert!(matches!(errors(&input)[0], sentinel::config::ValidationError::TooLarge { .. }));
}

#[test]
fn repositories_follow_github_naming_rules() {
    for good in ["lorenzolfm/garimpo", "a-b/c.d_e", "x/.github"] {
        assert!(sentinel::config::Repo::parse(good).is_ok(), "{good}");
    }
    for bad in ["garimpo", "/x", "a/", "-a/b", "a-/b", "a/..", "a b/c", "a/b/c", &"a".repeat(40)] {
        let bad = if bad.contains('/') { bad.to_owned() } else { format!("{bad}/x") };
        let bad = if bad.starts_with("garimpo") { "garimpo".to_owned() } else { bad };
        assert!(sentinel::config::Repo::parse(&bad).is_err(), "{bad}");
    }
}

#[test]
fn a_stream_selector_gains_the_subject_label_escaped() {
    let input = r#"
[sentinel]
default_repo = "a/b"

[[log_probe]]
name = "logs"
datasource_uid = "loki"
selector = '{namespace="default", }'
"#;
    let config = sentinel::config::parse(input).unwrap();
    let probe = &config.log_probes()[0];
    assert_eq!(
        probe.selector().with_label(probe.subject_label(), "we\"ird\\name"),
        r#"{namespace="default", service_name="we\"ird\\name"}"#
    );
}

#[test]
fn comparisons_never_breach_on_nan() {
    let above = sentinel::config::Comparison::Above;
    assert!(above.breaches(2.0, 1.0));
    assert!(!above.breaches(1.0, 1.0));
    assert!(sentinel::config::Comparison::AtLeast.breaches(1.0, 1.0));
    assert!(sentinel::config::Comparison::Below.breaches(0.5, 1.0));
    assert!(sentinel::config::Comparison::AtMost.breaches(1.0, 1.0));
    for comparison in [
        sentinel::config::Comparison::Above,
        sentinel::config::Comparison::AtLeast,
        sentinel::config::Comparison::Below,
        sentinel::config::Comparison::AtMost,
    ] {
        assert!(!comparison.breaches(f64::NAN, 0.0));
        assert!(!comparison.breaches(f64::INFINITY, 0.0));
    }
}

#[test]
fn values_print_without_noise() {
    assert_eq!(sentinel::config::format_value(4.0), "4");
    assert_eq!(sentinel::config::format_value(1.071_428_571), "1.071");
    assert_eq!(sentinel::config::format_value(0.5), "0.5");
    assert_eq!(sentinel::config::format_value(f64::NAN), "NaN");
}

proptest::proptest! {
    #[test]
    fn a_pattern_without_wildcards_matches_only_itself(
        pattern in "[a-z0-9-]{1,20}",
        other in "[a-z0-9-]{1,20}",
    ) {
        let input = format!(
            "[sentinel]\ndefault_repo = \"a/b\"\n[[route]]\nsubjects = [\"{pattern}\"]\n\
             repo = \"c/d\"\n[[alert_probe]]\nname = \"alerts\"\n"
        );
        let config = sentinel::config::parse(&input).unwrap();
        let subject = sentinel::finding::Subject::from_label(Some(&other));
        let routed = config.route_for(&subject).repo.to_string() == "c/d";
        proptest::prop_assert_eq!(routed, pattern == other);
    }

    #[test]
    fn a_trailing_wildcard_matches_every_extension(
        prefix in "[a-z]{1,10}",
        suffix in "[a-z0-9-]{0,10}",
    ) {
        let input = format!(
            "[sentinel]\ndefault_repo = \"a/b\"\n[[route]]\nsubjects = [\"{prefix}*\"]\n\
             repo = \"c/d\"\n[[alert_probe]]\nname = \"alerts\"\n"
        );
        let config = sentinel::config::parse(&input).unwrap();
        let subject = sentinel::finding::Subject::from_label(Some(&format!("{prefix}{suffix}")));
        proptest::prop_assert_eq!(config.route_for(&subject).repo.to_string(), "c/d");
    }
}

#[test]
fn a_selector_may_hold_pipes_inside_quotes_but_not_a_pipeline() {
    let with = |selector: &str| {
        format!(
            "[sentinel]\ndefault_repo = \"a/b\"\n[[log_probe]]\nname = \"logs\"\n\
             datasource_uid = \"loki\"\nselector = '{selector}'\n"
        )
    };
    assert!(sentinel::config::parse(&with(r#"{namespace=~"a|b"}"#)).is_ok());
    assert!(sentinel::config::parse(&with(r#"{app="x\"|y"}"#)).is_ok());
    assert!(sentinel::config::parse(&with(r#"{app="x"} |= "boom""#)).is_err());
    assert!(sentinel::config::parse(&with(r#"{app="x}"#)).is_err());
}

fn with_policy(fields: &str) -> String {
    format!("[sentinel]\ndefault_repo = \"a/b\"\n{fields}\n[[alert_probe]]\nname = \"alerts\"\n")
}

fn with_metric_probe(fields: &str) -> String {
    format!(
        "[sentinel]\ndefault_repo = \"a/b\"\n[[metric_probe]]\nname = \"up\"\n\
         op = \">\"\nthreshold = 0\nsubject_label = \"job\"\n{fields}\n"
    )
}

fn metric_probe_fields(datasource_uid: &str, promql: &str, title: &str) -> String {
    format!("datasource_uid = \"{datasource_uid}\"\npromql = \"{promql}\"\ntitle = \"{title}\"")
}

fn with_log_probe(fields: &str) -> String {
    format!(
        "[sentinel]\ndefault_repo = \"a/b\"\n[[log_probe]]\nname = \"logs\"\n\
         datasource_uid = \"loki\"\n{fields}\n"
    )
}

fn with_alert_probe(fields: &str) -> String {
    format!("[sentinel]\ndefault_repo = \"a/b\"\n[[alert_probe]]\nname = \"alerts\"\n{fields}\n")
}

fn with_route(fields: &str) -> String {
    format!(
        "[sentinel]\ndefault_repo = \"a/b\"\n[[route]]\nrepo = \"c/d\"\n{fields}\n\
         [[alert_probe]]\nname = \"alerts\"\n"
    )
}

fn out_of_bounds(input: &str, path: &str, value: &str, min: &str, max: &str) -> bool {
    errors(input).contains(&sentinel::config::ValidationError::OutOfBounds {
        path: path.to_owned(),
        value: value.to_owned(),
        min: min.to_owned(),
        max: max.to_owned(),
    })
}

fn rejects_only(input: &str, path: &str) -> bool {
    invalid_paths(input) == [path]
}

#[test]
fn policy_limits_accept_their_maximum_and_refuse_one_more() {
    for (field, max) in [
        ("max_suggestions_per_hour", 50),
        ("max_suggestions_per_day", 200),
        ("max_suggestions_per_repo_per_hour", 50),
        ("max_suggestions_per_repo_per_day", 200),
        ("recurrence_after_hours", 720),
    ] {
        let config = sentinel::config::parse(&with_policy(&format!("{field} = {max}"))).unwrap();
        let policy = config.policy();
        let chosen = match field {
            "max_suggestions_per_hour" => policy.limits().per_hour,
            "max_suggestions_per_day" => policy.limits().per_day,
            "max_suggestions_per_repo_per_hour" => policy.limits().per_repo_per_hour,
            "max_suggestions_per_repo_per_day" => policy.limits().per_repo_per_day,
            _ => u32::try_from(policy.recurrence_after().whole_hours()).unwrap(),
        };
        assert_eq!(chosen, max, "{field}");
        let over = max + 1;
        let input = with_policy(&format!("{field} = {over}"));
        let min = if field == "recurrence_after_hours" { "1" } else { "0" };
        let path = format!("sentinel.{field}");
        assert!(out_of_bounds(&input, &path, &over.to_string(), min, &max.to_string()), "{field}");
    }
}

#[test]
fn recurrence_accepts_one_hour_and_refuses_zero() {
    let config = sentinel::config::parse(&with_policy("recurrence_after_hours = 1")).unwrap();
    assert_eq!(config.policy().recurrence_after(), time::Duration::hours(1));
    let input = with_policy("recurrence_after_hours = 0");
    assert!(out_of_bounds(&input, "sentinel.recurrence_after_hours", "0", "1", "720"));
}

#[test]
fn a_suggestion_is_withdrawn_one_to_twenty_four_hours_after_its_finding_stops() {
    for hours in [1, 24] {
        let input = with_policy(&format!("withdraw_after_hours = {hours}"));
        let config = sentinel::config::parse(&input).unwrap();
        assert_eq!(config.policy().withdraw_after(), time::Duration::hours(hours));
        assert_eq!(config.policy().quiet_after(), time::Duration::hours(24));
    }
    for hours in ["0", "25"] {
        let input = with_policy(&format!("withdraw_after_hours = {hours}"));
        assert!(out_of_bounds(&input, "sentinel.withdraw_after_hours", hours, "1", "24"));
    }
}

#[test]
fn every_severity_name_maps_to_its_level_and_others_are_refused() {
    for (name, severity) in [
        ("info", sentinel::finding::Severity::Info),
        ("warning", sentinel::finding::Severity::Warning),
        ("critical", sentinel::finding::Severity::Critical),
    ] {
        let input = with_policy(&format!("min_severity = \"{name}\""));
        assert_eq!(sentinel::config::parse(&input).unwrap().policy().min_severity(), severity);
    }
    assert!(rejects_only(&with_policy("min_severity = \"fatal\""), "sentinel.min_severity"));
}

#[test]
fn a_file_of_exactly_the_byte_cap_is_parsed() {
    let padding = "#".repeat(sentinel::config::CONFIG_BYTES_MAX - MINIMAL.len());
    let input = format!("{MINIMAL}{padding}");
    assert_eq!(input.len(), sentinel::config::CONFIG_BYTES_MAX);
    assert!(sentinel::config::parse(&input).is_ok());
}

#[test]
fn the_homelab_example_exposes_every_parsed_field() {
    let config = sentinel::config::parse(HOMELAB).unwrap();
    assert_eq!(config.probe_count(), 33);
    let route = &config.routes()[0];
    let subjects: Vec<&str> =
        route.subjects().iter().map(sentinel::config::SubjectPattern::as_str).collect();
    assert_eq!(subjects, ["garimpo", "garimpo-*"]);
    let labels: Vec<&str> =
        route.labels().iter().map(sentinel::config::GithubLabel::as_str).collect();
    assert_eq!(labels, ["ops"]);
    assert_eq!(route.repo().owner(), "lorenzolfm");
    assert_eq!(route.repo().name(), "garimpo");
    let metric = &config.metric_probes()[1];
    assert_eq!(metric.name().as_str(), "container-restarts");
    assert_eq!(metric.datasource_uid().as_str(), "mimir");
    assert!(metric.query().as_str().starts_with("sum by (namespace, workload, container) ("));
    assert!(metric.query().as_str().contains("kube_pod_container_status_restarts_total[1h]"));
    assert_eq!(metric.language(), sentinel::config::QueryLanguage::Promql);
    assert_eq!(metric.comparison(), sentinel::config::Comparison::AtLeast);
    assert!((metric.threshold() - 3.0).abs() < f64::EPSILON);
    let identity: Vec<&str> =
        metric.identity_labels().iter().map(sentinel::config::LabelName::as_str).collect();
    assert_eq!(identity, ["namespace", "workload", "container"]);
    assert_eq!(metric.subject_label().as_str(), "workload");
    assert_eq!(
        metric.runbook(),
        Some(
            "kubectl -n <namespace> logs <pod> -c <container> --previous\n\
             kubectl -n <namespace> describe pod <pod>   \
             # Last State: OOMKilled? Error? exit code?"
        )
    );
    let log = &config.log_probes()[0];
    let excluded: Vec<&str> =
        log.exclude().iter().map(sentinel::config::ExcludedLine::as_str).collect();
    assert_eq!(excluded, ["opentelemetry_sdk"]);
    assert_eq!(
        log.runbook().map(|runbook| runbook.starts_with("Open the error lines")),
        Some(true)
    );
    let alert = &config.alert_probes()[0];
    assert_eq!(alert.min_active_minutes(), 15);
    assert_eq!(alert.exclude().len(), 1);
    assert_eq!(alert.exclude()[0].0.as_str(), "alertname");
    assert!(alert.exclude()[0].1.contains(&"Public site is unreachable".to_owned()));
    let subject_labels: Vec<&str> =
        alert.subject_labels().iter().map(sentinel::config::LabelName::as_str).collect();
    assert_eq!(subject_labels, ["service_name", "app", "container", "component", "alertname"]);
}

#[test]
fn comparisons_print_as_their_operators() {
    for (comparison, text) in [
        (sentinel::config::Comparison::Above, ">"),
        (sentinel::config::Comparison::AtLeast, ">="),
        (sentinel::config::Comparison::Below, "<"),
        (sentinel::config::Comparison::AtMost, "<="),
    ] {
        assert_eq!(comparison.as_str(), text);
        let input = with_metric_probe(&format!(
            "{}\nop = \"{text}\"",
            metric_probe_fields("mimir", "up", "down")
        ));
        let input = input.replacen("op = \">\"\n", "", 1);
        let config = sentinel::config::parse(&input).unwrap();
        assert_eq!(config.metric_probes()[0].comparison(), comparison);
    }
    assert!(!sentinel::config::Comparison::Below.breaches(1.0, 1.0));
    assert!(!sentinel::config::Comparison::AtMost.breaches(1.5, 1.0));
}

#[test]
fn log_probe_limits_accept_their_maximum_and_expose_it() {
    let input = with_log_probe(
        "selector = '{app=\"x\"}'\nlevels = [\"warn\", \"error\"]\nwindow_minutes = 1440\n\
         baseline_offset_hours = 168\nmin_count = 1000000000\nspike_ratio = 1000.0\n\
         sample_lines = 1000\ntemplates = 20\nrunbook = \"  look at the logs  \"",
    );
    let config = sentinel::config::parse(&input).unwrap();
    let probe = &config.log_probes()[0];
    let levels: Vec<&str> = probe.levels().iter().map(sentinel::config::LogLevel::as_str).collect();
    assert_eq!(levels, ["warn", "error"]);
    assert_eq!(probe.window_minutes(), 1440);
    assert_eq!(probe.baseline_offset_hours(), 168);
    assert_eq!(probe.min_count(), 1_000_000_000);
    assert!((probe.spike_ratio() - 1000.0).abs() < f64::EPSILON);
    assert_eq!(probe.sample_lines(), 1000);
    assert_eq!(probe.templates(), 20);
    assert_eq!(probe.runbook(), Some("look at the logs"));
}

#[test]
fn log_probe_limits_refuse_one_more_than_their_maximum() {
    for (field, over, min, max) in [
        ("window_minutes", "1441", "1", "1440"),
        ("baseline_offset_hours", "169", "1", "168"),
        ("min_count", "1000000001", "1", "1000000000"),
        ("sample_lines", "1001", "1", "1000"),
        ("templates", "21", "1", "20"),
    ] {
        let input = with_log_probe(&format!("selector = '{{app=\"x\"}}'\n{field} = {over}"));
        let path = format!("log_probe[0].{field}");
        assert!(out_of_bounds(&input, &path, over, min, max), "{field}: {:?}", errors(&input));
    }
    let input = with_log_probe("selector = '{app=\"x\"}'\nspike_ratio = 1000.5");
    assert!(out_of_bounds(&input, "log_probe[0].spike_ratio", "1000.5", "1", "1000"));
}

#[test]
fn a_baseline_may_end_exactly_where_the_current_window_starts() {
    let at =
        with_log_probe("selector = '{app=\"x\"}'\nwindow_minutes = 60\nbaseline_offset_hours = 1");
    assert!(sentinel::config::parse(&at).is_ok());
    let over =
        with_log_probe("selector = '{app=\"x\"}'\nwindow_minutes = 61\nbaseline_offset_hours = 1");
    assert!(rejects_only(&over, "log_probe[0].baseline_offset_hours"));
}

#[test]
fn log_levels_are_one_to_sixteen_characters() {
    let input = |level: &str| {
        with_log_probe(&format!("selector = '{{app=\"x\"}}'\nlevels = [\"{level}\"]"))
    };
    assert!(sentinel::config::parse(&input(&"a".repeat(16))).is_ok());
    assert!(rejects_only(&input(&"a".repeat(17)), "log_probe[0].levels[0]"));
    assert!(rejects_only(&input(""), "log_probe[0].levels[0]"));
}

#[test]
fn stream_selectors_are_bounded_braced_and_free_of_pipelines() {
    let input = |selector: &str| with_log_probe(&format!("selector = '{selector}'"));
    let at_max = format!("{{a=\"{}\"}}", "x".repeat(4090));
    assert_eq!(at_max.len(), 4096);
    assert!(sentinel::config::parse(&input(&at_max)).is_ok());
    let over = format!("{{a=\"{}\"}}", "x".repeat(4091));
    assert!(rejects_only(&input(&over), "log_probe[0].selector"));
    assert!(sentinel::config::parse(&input("{=}")).is_ok());
    assert_eq!(
        errors(&input("{}")),
        [sentinel::config::ValidationError::Invalid {
            path: "log_probe[0].selector".to_owned(),
            reason: "a stream selector is 3..=4096 bytes",
        }]
    );
    for bad in ["app=\"x\"}", "{app=\"x\"", "{app=\"x\" | b=\"y\"}", "{app=\"x\", {b=\"y\"}"] {
        assert!(rejects_only(&input(bad), "log_probe[0].selector"), "{bad}");
    }
}

#[test]
fn logql_escaping_drops_control_characters_it_cannot_spell() {
    assert_eq!(sentinel::config::escape_logql("a\u{7}b\u{0}c\td\re\nf"), "abc\\td\\re\\nf");
}

#[test]
fn alert_probe_limits_accept_their_maximum_and_refuse_one_more() {
    let input = with_alert_probe(
        "min_active_minutes = 10080\nsubject_labels = [\"app\"]\n\
         matchers = { severity = \"page\" }",
    );
    let config = sentinel::config::parse(&input).unwrap();
    let probe = &config.alert_probes()[0];
    assert_eq!(probe.min_active_minutes(), 10_080);
    let matchers: Vec<(&str, &str)> =
        probe.matchers().iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    assert_eq!(matchers, [("severity", "page")]);
    let over = with_alert_probe("min_active_minutes = 10081");
    assert!(out_of_bounds(&over, "alert_probe[0].min_active_minutes", "10081", "0", "10080"));
}

#[test]
fn matcher_values_are_bounded_and_free_of_control_characters() {
    let input = |value: &str| with_alert_probe(&format!("matchers = {{ team = \"{value}\" }}"));
    let config = sentinel::config::parse(&input(&"v".repeat(256))).unwrap();
    assert_eq!(config.alert_probes()[0].matchers()[0].1.len(), 256);
    assert!(rejects_only(&input(&"v".repeat(257)), "alert_probe[0].matchers.team"));
    assert!(rejects_only(&input("a\\u0007b"), "alert_probe[0].matchers.team"));
}

#[test]
fn probe_names_are_one_to_sixty_four_characters() {
    assert!(sentinel::config::ProbeName::parse(&"a".repeat(64)).is_ok());
    assert!(sentinel::config::ProbeName::parse(&"a".repeat(65)).is_err());
    assert!(sentinel::config::ProbeName::parse("").is_err());
}

#[test]
fn datasource_uids_are_one_to_forty_letters_digits_dashes_or_underscores() {
    let input = |uid: &str| with_metric_probe(&metric_probe_fields(uid, "up", "down"));
    for good in ["a-b_C9", &"u".repeat(40)] {
        let config = sentinel::config::parse(&input(good)).unwrap();
        assert_eq!(config.metric_probes()[0].datasource_uid().as_str(), good);
    }
    for bad in ["", &"u".repeat(41), "a.b"] {
        assert!(rejects_only(&input(bad), "metric_probe[0].datasource_uid"), "{bad}");
    }
}

#[test]
fn label_names_are_one_to_one_hundred_twenty_eight_characters() {
    let input = |label: &str| {
        let probe = with_metric_probe(&metric_probe_fields("mimir", "up", "down"));
        probe.replacen("subject_label = \"job\"", &format!("subject_label = \"{label}\""), 1)
    };
    let at_max = format!("_{}", "a".repeat(127));
    let config = sentinel::config::parse(&input(&at_max)).unwrap();
    assert_eq!(config.metric_probes()[0].subject_label().as_str(), at_max);
    assert!(rejects_only(&input(&"a".repeat(129)), "metric_probe[0].subject_label"));
    assert!(rejects_only(&input(""), "metric_probe[0].subject_label"));
}

#[test]
fn queries_are_trimmed_and_at_most_four_kibibytes() {
    let input = |promql: &str| with_metric_probe(&metric_probe_fields("mimir", promql, "down"));
    let at_max = "q".repeat(4096);
    let config = sentinel::config::parse(&input(&format!("  {at_max}  "))).unwrap();
    assert_eq!(config.metric_probes()[0].query().as_str(), at_max);
    assert!(rejects_only(&input(&"q".repeat(4097)), "metric_probe[0].promql"));
    assert!(rejects_only(&input(&"q".repeat(5000)), "metric_probe[0].promql"));
}

#[test]
fn a_metric_probe_has_exactly_one_query_in_promql_or_logql() {
    let promql = with_metric_probe(&metric_probe_fields("loki", "up", "down"));
    let logql = promql.replacen("promql = ", "logql = ", 1);
    let config = sentinel::config::parse(&logql).unwrap();
    assert_eq!(config.metric_probes()[0].language(), sentinel::config::QueryLanguage::Logql);
    assert_eq!(config.metric_probes()[0].query().as_str(), "up");
    assert!(rejects_only(&format!("{promql}\nlogql = \"up\"\n"), "metric_probe[0].promql"));
    let neither = promql.replacen("promql = \"up\"\n", "", 1);
    assert_ne!(neither, promql);
    assert!(rejects_only(&neither, "metric_probe[0].promql"));
    let blank = with_metric_probe(&metric_probe_fields("loki", " ", "down"));
    assert!(rejects_only(&blank.replacen("promql = ", "logql = ", 1), "metric_probe[0].logql"));
}

#[test]
fn excluded_log_texts_are_unique_and_three_to_two_hundred_fifty_six_bytes() {
    let probe = |exclude: &[String]| {
        with_log_probe(&format!("selector = '{{app=\"x\"}}'\nexclude = {exclude:?}"))
    };
    let texts =
        |count: usize| -> Vec<String> { (0..count).map(|index| format!("text {index}")).collect() };
    let limit = sentinel::config::EXCLUDED_LINES_MAX;
    let config = sentinel::config::parse(&probe(&texts(limit))).unwrap();
    assert_eq!(config.log_probes()[0].exclude().len(), limit);
    assert!(rejects_only(&probe(&texts(limit + 1)), "log_probe[0].exclude"));
    for text in ["abc".to_owned(), "a".repeat(sentinel::config::EXCLUDED_LINE_MAX_LEN)] {
        assert!(sentinel::config::parse(&probe(&[text])).is_ok());
    }
    for text in ["ab", " abc", "abc ", "a\nb", &"a".repeat(257)] {
        assert!(rejects_only(&probe(&[text.to_owned()]), "log_probe[0].exclude[0]"), "{text:?}");
    }
    let twice = ["abc".to_owned(), "abc".to_owned()];
    assert!(rejects_only(&probe(&twice), "log_probe[0].exclude[1]"));
}

#[test]
fn excluded_alert_labels_list_one_to_sixty_four_distinct_values() {
    let probe = |values: &[String]| with_alert_probe(&format!("exclude.alertname = {values:?}"));
    let names = |count: usize| -> Vec<String> {
        (0..count).map(|index| format!("alert {index}")).collect()
    };
    let limit = sentinel::config::EXCLUDED_VALUES_MAX;
    let config = sentinel::config::parse(&probe(&names(limit))).unwrap();
    assert_eq!(config.alert_probes()[0].exclude()[0].1.len(), limit);
    let path = "alert_probe[0].exclude.alertname";
    assert!(rejects_only(&probe(&names(limit + 1)), path));
    assert!(rejects_only(&probe(&[]), path));
    for value in [" ", "a\nb", &"a".repeat(257)] {
        assert!(rejects_only(&probe(&[value.to_owned()]), &format!("{path}[0]")), "{value:?}");
    }
    let twice = ["disk".to_owned(), "disk".to_owned()];
    assert!(rejects_only(&probe(&twice), &format!("{path}[1]")));
    let unknown = with_alert_probe("exclude.\"not a label\" = [\"x\"]");
    assert!(rejects_only(&unknown, "alert_probe[0].exclude.not a label"));
}

#[test]
fn titles_are_bounded_and_name_only_known_placeholders() {
    let input = |title: &str| with_metric_probe(&metric_probe_fields("mimir", "up", title));
    for good in [&"t".repeat(120), "{value} on {subject} at {instance}"] {
        assert!(sentinel::config::parse(&input(good)).is_ok(), "{good}");
    }
    for bad in [&"t".repeat(121), "   ", "{1bad}", "{value} {}", "closed}", "bad} {value}"] {
        assert!(rejects_only(&input(bad), "metric_probe[0].title"), "{bad}");
    }
}

#[test]
fn runbooks_are_non_blank_and_at_most_a_kibichar() {
    let input = |runbook: &str| {
        with_metric_probe(&format!(
            "{}\nrunbook = \"{runbook}\"",
            metric_probe_fields("mimir", "up", "down")
        ))
    };
    let at_max = "r".repeat(1024);
    let config = sentinel::config::parse(&input(&at_max)).unwrap();
    assert_eq!(config.metric_probes()[0].runbook(), Some(at_max.as_str()));
    assert!(rejects_only(&input(&"r".repeat(1025)), "metric_probe[0].runbook"));
    assert!(rejects_only(&input("  "), "metric_probe[0].runbook"));
    assert!(rejects_only(&input("a\\u0007b"), "metric_probe[0].runbook"));
}

#[test]
fn github_labels_are_one_to_fifty_characters_without_blank_edges() {
    assert!(sentinel::config::GithubLabel::parse(&"l".repeat(50)).is_ok());
    for bad in [&"l".repeat(51), "", "   ", " ops", "a\u{200b}b"] {
        assert!(sentinel::config::GithubLabel::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn subject_patterns_are_one_to_one_hundred_twenty_eight_characters_without_spaces() {
    let input = |pattern: &str| with_route(&format!("subjects = [\"{pattern}\"]"));
    let at_max = "s".repeat(128);
    let config = sentinel::config::parse(&input(&at_max)).unwrap();
    assert_eq!(config.routes()[0].subjects()[0].as_str(), at_max);
    for bad in [&"s".repeat(129), "", "a b", "a**"] {
        assert!(rejects_only(&input(bad), "route[0].subjects[0]"), "{bad}");
    }
}

#[test]
fn routes_hold_at_most_eight_labels() {
    let labels = |count: usize| {
        let names: Vec<String> = (0..count).map(|index| format!("\"l{index}\"")).collect();
        with_route(&format!("subjects = [\"x\"]\nlabels = [{}]", names.join(", ")))
    };
    let config = sentinel::config::parse(&labels(8)).unwrap();
    assert_eq!(config.routes()[0].labels().len(), 8);
    assert_eq!(
        errors(&labels(9)),
        [sentinel::config::ValidationError::TooMany {
            path: "route[0].labels".to_owned(),
            count: 9,
            max: 8,
        }]
    );
}

#[test]
fn a_file_holds_at_most_sixty_four_routes() {
    let routes = |count: usize| {
        let route = "[[route]]\nsubjects = [\"x\"]\nrepo = \"c/d\"\n";
        with_policy(&route.repeat(count)).replacen("[[route]]", "\n[[route]]", 1)
    };
    assert_eq!(sentinel::config::parse(&routes(64)).unwrap().routes().len(), 64);
    assert_eq!(
        errors(&routes(65)),
        [sentinel::config::ValidationError::TooMany {
            path: "route".to_owned(),
            count: 65,
            max: 64
        }]
    );
}

#[test]
fn grafana_urls_are_bounded_and_carry_no_query_or_control_characters() {
    let at_max = format!("https://{}", "g".repeat(504));
    assert_eq!(at_max.len(), 512);
    let parsed = sentinel::config::GrafanaUrl::parse(&format!("{at_max}/")).unwrap();
    assert_eq!(parsed.as_str(), at_max);
    let over = format!("https://{}", "g".repeat(505));
    assert!(sentinel::config::GrafanaUrl::parse(&over).is_err());
    let way_over = format!("https://{}", "g".repeat(600));
    assert!(sentinel::config::GrafanaUrl::parse(&way_over).is_err());
    for bad in [
        "https://g/x?y",
        "https://g/#x",
        "https://u@g",
        "https://g/a b",
        "https://g/\u{7}",
        "https://g/a)b",
        "https://g/a(b",
        "https://g/a'b",
        "https://g/a\u{a0}b",
        "https://g/a\u{200b}b",
    ] {
        assert!(sentinel::config::GrafanaUrl::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn wildcards_match_anywhere_in_a_subject() {
    let config =
        sentinel::config::parse(&with_route("subjects = [\"*-web\", \"a*c\", \"x*y*z\"]")).unwrap();
    let routed = |subject: &str| {
        let subject = sentinel::finding::Subject::from_label(Some(subject));
        config.route_for(&subject).repo.to_string() == "c/d"
    };
    for hit in ["garimpo-web", "-web", "ac", "abc", "abbbc", "xyz", "x1y2z", "xyyz", "xyzyz"] {
        assert!(routed(hit), "{hit}");
    }
    for miss in ["garimpo", "garimpo-webs", "ab", "acb", "xz", "xy", "xzy"] {
        assert!(!routed(miss), "{miss}");
    }
}

#[test]
fn a_mute_by_fingerprint_matches_only_that_finding() {
    let probe = with_metric_probe(&metric_probe_fields("mimir", "up", "down"));
    let config = sentinel::config::parse(&probe).unwrap();
    let labels = std::collections::BTreeMap::from([("job".to_owned(), "api".to_owned())]);
    let sample = sentinel::sources::Sample::new(labels, 1.0);
    let finding = sentinel::detect::metric(&config.metric_probes()[0], &[sample]).remove(0);
    let muted = |fingerprint: &str| {
        let input =
            format!("{probe}[[mute]]\nfingerprint = \"{fingerprint}\"\nreason = \"known\"\n");
        sentinel::config::parse(&input).map(|config| config.mutes()[0].matches(&finding))
    };
    assert_eq!(muted(&finding.fingerprint().to_string()), Ok(true));
    assert_eq!(muted("0000000000000000"), Ok(false));
}

#[test]
fn values_keep_the_zeros_of_their_integer_part() {
    assert_eq!(sentinel::config::format_value(100.0), "100");
    assert_eq!(sentinel::config::format_value(-30.0), "-30");
    assert_eq!(sentinel::config::format_value(0.0), "0");
    assert_eq!(sentinel::config::format_value(-0.0), "0");
    assert_eq!(sentinel::config::format_value(-0.0001), "0");
    assert_eq!(sentinel::config::format_value(1e15), "1000000000000000");
    assert_eq!(sentinel::config::format_value(2.500), "2.5");
    assert_eq!(sentinel::config::format_value(f64::INFINITY), "inf");
}

#[test]
fn conflicting_evidence_policies_for_one_repo_are_refused() {
    let input = r#"
[sentinel]
default_repo = "a/b"
default_evidence = "raw"

[[route]]
subjects = ["x"]
repo = "a/b"
evidence = "templates"

[[alert_probe]]
name = "alerts"
"#;
    assert!(rejects_only(input, "route[0].evidence"));
}

#[test]
fn mutes_collect_all_field_errors_and_see_probes_whose_other_fields_failed() {
    let input = r#"
[sentinel]
default_repo = "a/b"

[[metric_probe]]
name = "broken-probe"
datasource_uid = "mimir"
promql = ""
op = ">"
threshold = 0
subject_label = "job"
title = "down"

[[mute]]
fingerprint = "not-hex"
probe = "broken-probe"
reason = "   "
"#;
    let paths = invalid_paths(input);
    assert!(paths.iter().any(|path| path == "metric_probe[0].promql"), "{paths:?}");
    assert!(paths.iter().any(|path| path == "mute[0].fingerprint"), "{paths:?}");
    assert!(paths.iter().any(|path| path == "mute[0].reason"), "{paths:?}");
    assert!(!paths.iter().any(|path| path == "mute[0].probe"), "{paths:?}");
}

#[test]
fn console_url_and_daily_model_call_cap_validate_bounds_and_defaults() {
    let minimal = r#"
[sentinel]
default_repo = "a/b"

[[alert_probe]]
name = "alerts"
"#;
    let parsed = sentinel::config::parse(minimal).unwrap();
    assert_eq!(parsed.policy().console_url(), None);
    assert_eq!(parsed.policy().max_model_calls_per_day(), 20);

    let full = format!(
        r#"
[sentinel]
default_repo = "a/b"
console_url = "https://garimpo.lorenzo.sh/"
max_model_calls_per_day = {}

[[alert_probe]]
name = "alerts"
"#,
        sentinel::config::MODEL_CALLS_PER_DAY_MAX
    );
    let parsed = sentinel::config::parse(&full).unwrap();
    assert_eq!(
        parsed.policy().console_url().map(sentinel::config::ConsoleUrl::as_str),
        Some("https://garimpo.lorenzo.sh")
    );
    assert_eq!(
        parsed.policy().console_url().map(sentinel::config::ConsoleUrl::authority),
        Some("garimpo.lorenzo.sh")
    );
    assert_eq!(
        parsed.policy().max_model_calls_per_day(),
        sentinel::config::MODEL_CALLS_PER_DAY_MAX
    );

    let zero = r#"
[sentinel]
default_repo = "a/b"
max_model_calls_per_day = 0

[[alert_probe]]
name = "alerts"
"#;
    assert_eq!(sentinel::config::parse(zero).unwrap().policy().max_model_calls_per_day(), 0);

    let over = format!(
        r#"
[sentinel]
default_repo = "a/b"
max_model_calls_per_day = {}

[[alert_probe]]
name = "alerts"
"#,
        sentinel::config::MODEL_CALLS_PER_DAY_MAX + 1
    );
    assert!(rejects_only(&over, "sentinel.max_model_calls_per_day"));

    let bad_url = r#"
[sentinel]
default_repo = "a/b"
console_url = "https://garimpo.lorenzo.sh?x=1"

[[alert_probe]]
name = "alerts"
"#;
    assert!(rejects_only(bad_url, "sentinel.console_url"));

    let port_only_url = r#"
[sentinel]
default_repo = "a/b"
console_url = "https://:443"

[[alert_probe]]
name = "alerts"
"#;
    assert!(rejects_only(port_only_url, "sentinel.console_url"));

    let legacy_key = r#"
[sentinel]
default_repo = "a/b"
garimpo_url = "https://garimpo.tail174781.ts.net/"

[[alert_probe]]
name = "alerts"
"#;
    let parsed_legacy = sentinel::config::parse(legacy_key).unwrap();
    assert_eq!(
        parsed_legacy.policy().console_url().map(sentinel::config::ConsoleUrl::as_str),
        Some("https://garimpo.tail174781.ts.net")
    );

    let duplicate_keys = r#"
[sentinel]
default_repo = "a/b"
console_url = "https://a.example"
garimpo_url = "https://b.example"

[[alert_probe]]
name = "alerts"
"#;
    assert!(sentinel::config::parse(duplicate_keys).is_err());
}

#[test]
fn a_shared_service_names_where_it_runs_and_who_uses_it() {
    let service = |fields: &str| format!("{MINIMAL}\n[[shared_service]]\n{fields}\n");
    let good = "name = \"Postgres\"\nnamespace = \"data\"\nworkload = \"postgres-1\"\n\
                used_by = [\"shop\", \"blog-*\"]";
    let config = sentinel::config::parse(&service(good)).unwrap();
    let [postgres] = config.shared_services() else { panic!("one shared service") };
    let place = [postgres.name(), postgres.namespace(), postgres.workload()];
    assert_eq!(place, ["Postgres", "data", "postgres-1"]);
    let used = ["shop", "blog-web", "wiki"].map(|app| postgres.is_used_by(app));
    assert_eq!(used, [true, true, false]);
    for (from, to, path) in [
        ("\"Postgres\"", "\" \"", "shared_service[0].name"),
        ("\"data\"", "\"data\\\"}\"", "shared_service[0].namespace"),
        ("\"postgres-1\"", "\"\"", "shared_service[0].workload"),
        ("[\"shop\", \"blog-*\"]", "[]", "shared_service[0].used_by"),
        ("\"blog-*\"", "\"\"", "shared_service[0].used_by[1]"),
    ] {
        assert!(rejects_only(&service(&good.replacen(from, to, 1)), path), "{path}");
    }
    let twice = format!("{}\n[[shared_service]]\n{good}\n", service(good));
    assert!(rejects_only(&twice, "shared_service[1].name"));
}
