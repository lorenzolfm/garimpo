#![expect(clippy::panic, reason = "a broken fixture fails the test")]

fn started() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn finding(
    probe: &str,
    kind: sentinel::finding::ProbeKind,
    severity: sentinel::finding::Severity,
    evidence: &serde_json::Value,
) -> sentinel::finding::Finding {
    sentinel::finding::Finding::from_parts(
        sentinel::fingerprint::Fingerprint::parse("00000000000000aa")
            .unwrap_or_else(|error| panic!("{error}")),
        sentinel::config::ProbeName::parse(probe).unwrap_or_else(|error| panic!("{error}")),
        kind,
        sentinel::finding::Subject::from_label(Some("web")),
        severity,
        "a title",
        None,
        serde_json::from_value(evidence.clone()).unwrap_or_else(|error| panic!("{error}")),
    )
}

fn metric(
    probe: &str,
    severity: sentinel::finding::Severity,
    query: &str,
    value: f64,
    labels: &[(&str, &str)],
) -> sentinel::finding::Finding {
    let evidence = serde_json::json!({
        "kind": "metric", "datasource_uid": "mimir", "query": query, "value": value,
        "comparison": ">", "threshold": 0.0, "labels": labels,
    });
    finding(probe, sentinel::finding::ProbeKind::Metric, severity, &evidence)
}

fn alert(
    name: &str,
    severity: sentinel::finding::Severity,
    ends_at: Option<&str>,
) -> sentinel::finding::Finding {
    let evidence = serde_json::json!({
        "kind": "alert", "alertname": name, "labels": [], "summary": "backup crash loop down",
        "description": null, "generator_url": null, "starts_at": "2026-12-12T18:00:00Z",
        "ends_at": ends_at,
    });
    finding("grafana-alerts", sentinel::finding::ProbeKind::Alert, severity, &evidence)
}

fn test(
    kind: sentinel::finding::ProbeKind,
    signal: &serde_json::Value,
) -> sentinel::finding::Finding {
    let evidence = serde_json::json!({
        "kind": "test", "repo": {"owner": "acme", "name": "web"}, "signal": signal,
    });
    finding("tests", kind, sentinel::finding::Severity::Warning, &evidence)
}

const NOW: sentinel::grade::Course = sentinel::grade::Course { now: true, came_back: false };
const STOPPED: sentinel::grade::Course = sentinel::grade::Course { now: false, came_back: false };
const BACK: sentinel::grade::Course = sentinel::grade::Course { now: true, came_back: true };

#[track_caller]
fn check(
    finding: &sentinel::finding::Finding,
    now: sentinel::grade::Grade,
    stopped: sentinel::grade::Grade,
) {
    for (course, wanted) in [(NOW, now), (STOPPED, stopped)] {
        let graded = sentinel::grade::finding(finding, course);
        assert_eq!(graded.grade, wanted, "{course:?}: {}", graded.reason);
        assert!(graded.reason.ends_with('.'), "{}", graded.reason);
    }
}

#[test]
fn test_signals_have_one_grade_whether_they_go_on_or_not() {
    let crash = serde_json::json!({
        "type": "crash", "target": "parse", "crash_kind": "panic", "commit": "abc",
        "signature": "s", "reproducer": "r", "regression_test": "t",
    });
    let failures = serde_json::json!({"type": "failures", "target": "clippy", "runs": []});
    let mutants = serde_json::json!({
        "type": "mutants", "file": "a.rs", "function": "f", "survivors": [],
    });
    let high = sentinel::grade::Grade::High;
    let medium = sentinel::grade::Grade::Medium;
    let low = sentinel::grade::Grade::Low;
    check(&test(sentinel::finding::ProbeKind::Crash, &crash), high, high);
    check(&test(sentinel::finding::ProbeKind::Failures, &failures), medium, medium);
    check(&test(sentinel::finding::ProbeKind::Mutants, &mutants), low, low);
}

#[test]
fn users_affected_or_data_at_risk_now_is_critical_and_only_high_after_it_stops() {
    let warning = sentinel::finding::Severity::Warning;
    let critical = sentinel::finding::Severity::Critical;
    let restarts = "increase(kube_pod_container_status_restarts_total[1h])";
    let waiting = "kube_pod_container_status_waiting_reason";
    let cases = [
        alert("Postgres backup has not succeeded", warning, None),
        alert("No recent off-node etcd backup", warning, None),
        metric("stuck", warning, waiting, 1.0, &[("reason", "CrashLoopBackOff")]),
        alert("KubePodCrashLooping", warning, None),
        metric("container-restarts", warning, restarts, 5.009, &[("namespace", "garimpo")]),
        metric("blackbox", warning, "probe_success == 0", 0.0, &[]),
        alert("PublicSiteDown", warning, None),
        alert("Cloudflare tunnel is down", warning, None),
        alert("Node is close to disk eviction", critical, None),
        metric("error-rate", critical, "errors", 0.5, &[]),
    ];
    for finding in &cases {
        check(finding, sentinel::grade::Grade::Critical, sentinel::grade::Grade::High);
    }
}

#[test]
fn what_can_become_an_outage_is_high() {
    let warning = sentinel::finding::Severity::Warning;
    let restarts = "increase(kube_pod_container_status_restarts_total[1h])";
    let cases = [
        metric("container-restarts", warning, restarts, 4.4, &[]),
        metric("container-restarts", warning, restarts, 40.0, &[("namespace", "web-staging")]),
        metric("stuck", warning, "x", 1.0, &[("reason", "CrashLoopBackOff"), ("namespace", "dev")]),
        metric("container-oom", warning, "container_oom_events_total", 1.0, &[]),
        metric(
            "stuck",
            warning,
            "kube_pod_container_status_waiting_reason",
            1.0,
            &[("reason", "ImagePullBackOff")],
        ),
        alert("Node disk is low on space", warning, None),
        alert("ArgoAppDegraded", warning, None),
        alert("Database is down", warning, None),
        alert("NodeNotReady", warning, None),
    ];
    for finding in &cases {
        check(finding, sentinel::grade::Grade::High, sentinel::grade::Grade::Medium);
    }
}

#[test]
fn the_rest_follows_its_severity() {
    let warning = sentinel::finding::Severity::Warning;
    let info = sentinel::finding::Severity::Info;
    let medium = sentinel::grade::Grade::Medium;
    let low = sentinel::grade::Grade::Low;
    check(&alert("Slow requests", warning, None), medium, medium);
    check(&metric("countdown", warning, "latency", 9.0, &[]), medium, medium);
    let staging = [("namespace", "test")];
    check(&metric("backup-age", warning, "age", 9.0, &staging), medium, medium);
    check(&alert("Postgres backup has not succeeded", info, None), low, low);
}

#[test]
fn a_regression_is_high_and_doesnt_hide_a_critical_one() {
    let warning = sentinel::finding::Severity::Warning;
    let regressed = sentinel::grade::finding(&alert("Slow requests", warning, None), BACK);
    assert_eq!(regressed.grade, sentinel::grade::Grade::High);
    assert_eq!(regressed.reason, "It came back after its issue was closed as completed.");
    let down = sentinel::grade::finding(&alert("PublicSiteDown", warning, None), BACK);
    assert_eq!(down.grade, sentinel::grade::Grade::Critical);
}

#[test]
fn a_log_line_never_decides_a_grade() {
    let evidence = serde_json::json!({
        "kind": "logs", "datasource_uid": "loki", "volume_query": "backup crash loop",
        "lines_query": "probe_success", "window_minutes": 60, "baseline_offset_hours": 24,
        "current": 90.0, "baseline": 0.0, "verdict": "new", "sampled": 1,
        "templates": [],
    });
    let warning = sentinel::finding::Severity::Warning;
    let logs = finding("error-logs", sentinel::finding::ProbeKind::Logs, warning, &evidence);
    let medium = sentinel::grade::Grade::Medium;
    check(&logs, medium, medium);
}

#[test]
fn a_finding_is_current_for_three_sweeps_and_an_alert_until_it_ends() {
    let warning = sentinel::finding::Severity::Warning;
    let firing = alert("Slow requests", warning, None);
    let ended = alert("Slow requests", warning, Some("2026-12-12T19:00:00Z"));
    for (finding, absent, wanted) in [
        (&firing, 0, true),
        (&firing, 2, true),
        (&firing, 3, false),
        (&ended, 0, true),
        (&ended, 1, false),
    ] {
        let now = sentinel::grade::is_now(finding.evidence(), absent);
        assert_eq!(now, wanted, "{absent} {finding:?}");
    }
}

struct Seen {
    is_now: bool,
    number: u8,
    probe: &'static str,
    subject: String,
    labels: Vec<(&'static str, String)>,
    query: &'static str,
    minute: i64,
    value: f64,
}

fn seen(number: u8, probe: &'static str, subject: &str, minute: i64) -> Seen {
    let (subject, labels) = (subject.to_owned(), Vec::new());
    Seen { is_now: true, number, probe, subject, labels, query: "up", minute, value: 3.0 }
}

impl Seen {
    const fn asks(mut self, query: &'static str) -> Self {
        self.query = query;
        self
    }

    const fn ended(mut self) -> Self {
        self.is_now = false;
        self
    }

    fn with(mut self, name: &'static str, value: &str) -> Self {
        self.labels.push((name, value.to_owned()));
        self
    }

    fn finding(&self) -> sentinel::finding::Finding {
        let evidence = serde_json::json!({
            "kind": "metric", "datasource_uid": "mimir", "query": self.query, "value": self.value,
            "comparison": ">", "threshold": 0.0, "labels": self.labels,
        });
        sentinel::finding::Finding::from_parts(
            sentinel::fingerprint::Fingerprint::parse(&format!("{:016x}", self.number))
                .unwrap_or_else(|error| panic!("{error}")),
            sentinel::config::ProbeName::parse(self.probe)
                .unwrap_or_else(|error| panic!("{error}")),
            sentinel::finding::ProbeKind::Metric,
            sentinel::finding::Subject::from_label(Some(&self.subject)),
            sentinel::finding::Severity::Warning,
            &format!("title {}", self.number),
            None,
            serde_json::from_value(evidence).unwrap_or_else(|error| panic!("{error}")),
        )
    }
}

fn clusters(seen: &[Seen]) -> Vec<(String, Vec<usize>, i64)> {
    let findings: Vec<_> = seen.iter().map(Seen::finding).collect();
    let candidates: Vec<_> = seen
        .iter()
        .zip(&findings)
        .map(|(seen, finding)| sentinel::cause::Candidate {
            finding,
            started_at: started() + time::Duration::minutes(seen.minute),
            is_now: seen.is_now,
        })
        .collect();
    sentinel::cause::clusters(&candidates)
        .into_iter()
        .map(|found| {
            let minute = (found.started_at - started()).whole_minutes();
            (found.title, found.members, minute)
        })
        .collect()
}

#[test]
fn one_probe_on_three_subjects_in_a_quarter_of_an_hour_is_one_cause() {
    let restarts = [
        seen(1, "container-restarts", "api", 9),
        seen(2, "container-restarts", "web", 0),
        seen(3, "container-restarts", "db", 15),
        seen(4, "container-restarts", "cron", 5),
    ];
    let title = "4 programs restarted at the same time: web, cron, api and db".to_owned();
    let together = [(title, vec![1, 3, 0, 2], 0)];
    assert_eq!(clusters(&restarts), together);
    let ended = restarts.map(Seen::ended);
    assert_eq!(clusters(&ended), together, "they still began together");
    let errors = [
        seen(1, "error-rate", "api", 0),
        seen(2, "error-rate", "web", 0),
        seen(3, "error-rate", "db", 0),
    ];
    let title = "3 services past the limit of “error rate”: api, web and db".to_owned();
    assert_eq!(clusters(&errors), [(title, vec![0, 1, 2], 0)]);
    let ended = errors.map(Seen::ended);
    assert_eq!(clusters(&ended), Vec::new(), "problems that ended share no cause");
}

#[test]
fn a_node_or_a_deploy_explains_two_findings_of_different_probes() {
    let node = [
        seen(1, "cpu", "api", 0).with("node", "homelab-2"),
        seen(2, "disk", "web", 30).with("node", "homelab-2"),
        seen(3, "disk", "db", 0).with("node", "homelab-1"),
    ];
    let title = "2 problems on homelab-2: cpu and disk space".to_owned();
    assert_eq!(clusters(&node), [(title, vec![0, 1], 0)]);
    let deploy = [
        seen(1, "errors", "api", 0).with("namespace", "elo").with("workload", "elo-web"),
        seen(2, "latency", "web", 4).with("namespace", "elo").with("deployment", "elo-web"),
        seen(3, "latency", "db", 4).with("namespace", "lune").with("workload", "elo-web"),
    ];
    let title = "2 problems in elo-web: errors and latency".to_owned();
    assert_eq!(clusters(&deploy), [(title, vec![0, 1], 0)]);
}

#[test]
fn unsure_causes_stay_apart() {
    let cases = [
        vec![seen(1, "restarts", "api", 0), seen(2, "restarts", "web", 0)],
        vec![
            seen(1, "restarts", "api", 0),
            seen(2, "restarts", "web", 10),
            seen(3, "restarts", "db", 20),
        ],
        vec![
            seen(1, "restarts", "api", 0),
            seen(2, "errors", "web", 0),
            seen(3, "latency", "db", 0),
        ],
        vec![
            seen(1, "cpu", "api", 0).with("node", "homelab-2"),
            seen(2, "disk", "web", 31).with("node", "homelab-2"),
        ],
        vec![seen(1, "cpu", "api", 0).with("node", ""), seen(2, "disk", "web", 0).with("node", "")],
        Vec::new(),
    ];
    for case in &cases {
        assert_eq!(clusters(case), Vec::new());
    }
}

#[test]
fn a_finding_joins_one_row_and_rows_dont_chain() {
    let found = clusters(&[
        seen(1, "cpu", "api", 0).with("node", "homelab-2"),
        seen(2, "disk", "web", 1)
            .with("node", "homelab-2")
            .with("namespace", "elo")
            .with("workload", "elo-web"),
        seen(3, "errors", "db", 2).with("namespace", "elo").with("workload", "elo-web"),
    ]);
    let title = "2 problems on homelab-2: cpu and disk space".to_owned();
    assert_eq!(found, [(title, vec![0, 1], 0)]);
    let late = clusters(&[
        seen(1, "restarts", "a", 0),
        seen(2, "restarts", "b", 14),
        seen(3, "restarts", "c", 20),
        seen(4, "restarts", "d", 25),
    ]);
    let title = "3 programs restarted at the same time: b, c and d".to_owned();
    assert_eq!(late, [(title, vec![1, 2, 3], 14)]);
}

const WAITING: &str = "kube_pod_container_status_waiting_reason > 0";
const OLDEST: &str = "garimpo_job_queued_oldest_seconds{job_lane=\"deploy\"} / 60";

#[test]
fn runner_jobs_with_one_cause_are_one_problem_for_a_day() {
    let job = |number: u8, minute: i64, reason: &str| {
        seen(number, "stuck-containers", &format!("gh-jit-{number}"), minute)
            .asks(WAITING)
            .with("reason", reason)
    };
    let mut jobs: Vec<Seen> =
        (1..=8).map(|number| job(number, i64::from(number) * 60, "ContainerCreating")).collect();
    jobs[2] = job(3, 180, "ContainerCreating").ended();
    jobs.push(job(9, 90, "ImagePullBackOff"));
    jobs.push(job(10, 60 * 48, "ContainerCreating"));
    let title = "8 runner jobs stuck in ContainerCreating".to_owned();
    assert_eq!(clusters(&jobs), [(title, (0..8).collect(), 60)]);
}

#[test]
fn deploys_that_wait_for_each_other_are_one_problem() {
    let wait = |number: u8, project: &str, minute: i64| {
        seen(number, "deploy-queue", project, minute).asks(OLDEST).with("project", project)
    };
    let line = [wait(1, "elo", 0), wait(2, "lune", 90), wait(3, "atlas", 200)];
    let title = "3 projects waiting in line to deploy: elo, lune and atlas".to_owned();
    assert_eq!(clusters(&line), [(title, vec![0, 1, 2], 0)]);
    assert_eq!(clusters(&line[..1]), Vec::new());
}

#[test]
fn a_problem_that_repeats_on_one_subject_is_one_item() {
    let twice = [
        seen(1, "restarts", "api", 0).ended(),
        seen(2, "crash-loop", "api", 700),
        seen(3, "restarts", "web", 100),
        seen(4, "restarts", "api", 200).with("namespace", "staging"),
        seen(5, "cpu", "api", 0),
        seen(6, "cpu", "api", 0),
    ];
    let title = "api is stuck restarting".to_owned();
    assert_eq!(clusters(&twice), [(title, vec![0, 1], 0)]);
}

#[test]
fn a_problem_that_happens_now_names_the_row_and_not_one_that_ended() {
    let query = "100 * node_filesystem_avail_bytes / node_filesystem_size_bytes";
    let disk = |number: u8, mountpoint: &str, minute: i64| {
        seen(number, "disk", "box", minute).asks(query).with("mountpoint", mountpoint)
    };
    let ended = "box has only 3% of its disk /backup free".to_owned();
    let now = "box has only 3% of its disk /data free".to_owned();
    let both = [disk(1, "/backup", 0).ended(), disk(2, "/data", 700)];
    assert_eq!(clusters(&both), [(now, vec![0, 1], 0)]);
    assert_eq!(clusters(&both.map(Seen::ended)), [(ended, vec![0, 1], 0)]);
}

#[test]
fn numbers_in_titles_are_rounded_for_people() {
    for (value, counts, wanted) in [
        (5.009, true, "5"),
        (0.4, true, "0.4"),
        (5.009, false, "5"),
        (12.345, false, "12.3"),
        (1234.56, false, "1235"),
        (0.0567, false, "0.057"),
        (0.256, false, "0.26"),
        (-0.0001, false, "0"),
        (0.0, false, "0"),
        (f64::NAN, false, "NaN"),
    ] {
        assert_eq!(sentinel::config::rounded(value, counts), wanted, "{value}");
    }
}
