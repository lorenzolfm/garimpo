#![expect(clippy::panic, reason = "a broken fixture fails the test")]

const DAY: time::Duration = time::Duration::DAY;

const CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
default_visibility = "private"
garimpo_url = "https://garimpo.example"

[[metric_probe]]
name = "restarts"
datasource_uid = "prom"
promql = "restarts"
op = ">"
subject_label = "app"
threshold = 3
title = "{subject} restarts"

[[log_probe]]
name = "errors"
datasource_uid = "loki"
selector = '{app="web"}'
min_count = 20

[[alert_probe]]
name = "alerts"
"#;

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn config() -> sentinel::config::Config {
    sentinel::config::parse(CONFIG).unwrap_or_else(|error| panic!("{error}"))
}

fn key(name: &str) -> sentinel::learn::ProbeKey {
    let probe = sentinel::config::ProbeName::parse(name).unwrap_or_else(|error| panic!("{error}"));
    sentinel::learn::ProbeKey { probe, project: None }
}

fn fingerprint(number: u32) -> sentinel::fingerprint::Fingerprint {
    sentinel::fingerprint::Fingerprint::parse(&format!("{number:016x}"))
        .unwrap_or_else(|error| panic!("{error}"))
}

fn record(
    number: u32,
    place: sentinel::learn::Place,
    observed: Option<f64>,
) -> sentinel::learn::Record {
    sentinel::learn::Record {
        fingerprint: fingerprint(number),
        probe: key("restarts"),
        kind: sentinel::finding::ProbeKind::Metric,
        subject: sentinel::finding::Subject::from_label(Some("web")),
        severity: sentinel::finding::Severity::Warning,
        title: format!("finding {number}"),
        observed,
        raised_at: now() - DAY * 8,
        acted_at: None,
        place,
    }
}

fn past(number: u32) -> sentinel::learn::Past {
    sentinel::learn::Past {
        fingerprint: fingerprint(number),
        severity: sentinel::finding::Severity::Warning,
        title: format!("finding {number}"),
        not_planned: 0,
        completed_at: None,
        last_seen: now(),
        present: true,
        seen_before_fix: 0,
        seen_after_fix: 0,
        checked: None,
    }
}

fn lessons(records: Vec<sentinel::learn::Record>) -> sentinel::learn::Lessons {
    let settings = ["restarts", "errors", "alerts"]
        .into_iter()
        .map(|name| {
            (
                key(name),
                config().dial(&key(name).probe).unwrap_or_else(|| panic!("{name} has a dial")),
            )
        })
        .collect();
    sentinel::learn::Lessons { records, settings, ..sentinel::learn::Lessons::default() }
}

fn changes(lessons: &sentinel::learn::Lessons) -> Vec<sentinel::learn::Change> {
    sentinel::learn::propose(lessons, now()).into_iter().map(|proposal| proposal.change).collect()
}

const REFUSED: sentinel::learn::Place = sentinel::learn::Place::Refused;
const FILED: sentinel::learn::Place = sentinel::learn::Place::Filed;
const WAITING: sentinel::learn::Place = sentinel::learn::Place::Waiting;

#[test]
fn a_finding_that_stopped_soon_after_its_suggestion_was_not_ignored_yet() {
    let left = |ago| {
        let raised_at = now() - ago;
        let record = record(1, sentinel::learn::Place::Left, None);
        sentinel::learn::Record { raised_at, ..record }.standing(now())
    };
    assert_eq!(left(DAY - time::Duration::SECOND), sentinel::learn::Standing::Undecided);
    assert_eq!(left(DAY), sentinel::learn::Standing::Ignored);
}

#[test]
fn a_finding_closed_as_not_planned_twice_is_offered_a_mute() {
    let once = sentinel::learn::Past { not_planned: 1, ..past(1) };
    let twice = sentinel::learn::Past { not_planned: 2, ..past(2) };
    let lessons =
        sentinel::learn::Lessons { past: vec![once, twice], ..sentinel::learn::Lessons::default() };
    let proposals = sentinel::learn::propose(&lessons, now());
    assert_eq!(proposals.len(), 1);
    assert_eq!(
        proposals[0].change,
        sentinel::learn::Change::MuteFinding { fingerprint: fingerprint(2) }
    );
    let text = proposals[0].file_text.as_deref().expect("text for the file");
    let written = sentinel::config::parse(&format!("{CONFIG}\n{text}")).expect("a valid file");
    assert_eq!(written.mutes().len(), 1);
}

#[test]
fn a_problem_that_returns_after_its_fix_is_offered_a_higher_severity() {
    let fixed = |ago| sentinel::learn::Past { completed_at: Some(now() - ago), ..past(1) };
    let change = |past| {
        let past = vec![past];
        changes(&sentinel::learn::Lessons { past, ..sentinel::learn::Lessons::default() })
    };
    let raise = sentinel::learn::Change::RaiseSeverity {
        fingerprint: fingerprint(1),
        from: sentinel::finding::Severity::Warning,
        to: sentinel::finding::Severity::Critical,
    };
    assert_eq!(change(fixed(DAY)), [raise]);
    assert_eq!(change(fixed(time::Duration::minutes(30))), [], "a deploy takes a while");
    assert_eq!(change(sentinel::learn::Past { present: false, ..fixed(DAY) }), []);
    let critical = sentinel::finding::Severity::Critical;
    assert_eq!(change(sentinel::learn::Past { severity: critical, ..fixed(DAY) }), []);
}

#[test]
fn a_noisy_probe_is_offered_the_threshold_that_keeps_what_people_acted_on() {
    let mut records = vec![
        record(4, REFUSED, Some(4.0)),
        record(5, REFUSED, Some(5.0)),
        record(6, REFUSED, Some(6.5)),
        record(7, sentinel::learn::Place::Left, Some(7.0)),
        record(9, FILED, Some(9.0)),
    ];
    let proposals = sentinel::learn::propose(&lessons(records.clone()), now());
    let to = 7.1;
    let change = sentinel::learn::Change::Threshold {
        probe: key("restarts").probe,
        project: None,
        dial: sentinel::learn::Dial::Threshold,
        from: 3.0,
        to,
    };
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].change, change);
    assert_eq!(proposals[0].affected, 4);
    assert!(proposals[0].evidence[1].contains("4 of the 4"), "{:?}", proposals[0].evidence);
    assert_eq!(
        proposals[0].file_text.as_deref(),
        Some("[[metric_probe]]\nname = \"restarts\"\nthreshold = 7.1\n")
    );

    let tuned = config().with_changes(std::slice::from_ref(&change));
    assert_eq!(tuned.metric_probes()[0].threshold().total_cmp(&to), std::cmp::Ordering::Equal);
    let edited = sentinel::config::parse(&CONFIG.replace("threshold = 3", "threshold = 5"))
        .expect("a valid config");
    assert_eq!(edited.with_changes(&[change]), edited, "a person changed it since");

    records.push(record(10, FILED, Some(9.5)));
    assert_eq!(changes(&lessons(records)), [], "a third of the findings are worth it");
}

#[test]
fn a_threshold_that_would_hide_real_problems_is_not_offered() {
    let records = vec![
        record(4, REFUSED, Some(4.0)),
        record(5, REFUSED, Some(8.0)),
        record(6, REFUSED, Some(9.0)),
        record(7, REFUSED, Some(10.0)),
        record(9, FILED, Some(5.0)),
    ];
    let cap = |from, to| sentinel::learn::Change::CapSeverity { probe: key("restarts"), from, to };
    let (info, warning) = (sentinel::finding::Severity::Info, sentinel::finding::Severity::Warning);
    assert_eq!(changes(&lessons(records.clone())), [cap(warning, info)]);

    let lowest: Vec<_> = records
        .into_iter()
        .map(|record| sentinel::learn::Record { severity: info, ..record })
        .collect();
    assert_eq!(
        changes(&lessons(lowest)),
        [sentinel::learn::Change::MuteProbe { probe: key("restarts").probe, subject: None }]
    );
}

#[test]
fn whole_number_settings_get_whole_numbers() {
    let of = |name: &str, kind, value: f64| {
        let records = (1..=3)
            .map(|number| sentinel::learn::Record {
                probe: key(name),
                kind,
                ..record(number, REFUSED, Some(value))
            })
            .collect();
        changes(&lessons(records))
    };
    let threshold = |name: &str, dial, from, to| sentinel::learn::Change::Threshold {
        probe: key(name).probe,
        project: None,
        dial,
        from,
        to,
    };
    let count = threshold("errors", sentinel::learn::Dial::MinCount, 20.0, 56.0);
    assert_eq!(
        of("errors", sentinel::finding::ProbeKind::Logs, 55.0),
        std::slice::from_ref(&count)
    );
    assert_eq!(config().with_changes(&[count]).log_probes()[0].min_count(), 56);
    let from = f64::from(config().alert_probes()[0].min_active_minutes());
    let minutes = threshold("alerts", sentinel::learn::Dial::MinActiveMinutes, from, 91.0);
    assert_eq!(
        of("alerts", sentinel::finding::ProbeKind::Alert, 90.0),
        std::slice::from_ref(&minutes)
    );
    assert_eq!(config().with_changes(&[minutes]).alert_probes()[0].min_active_minutes(), 91);
}

#[test]
fn noise_from_one_subject_is_offered_a_mute_for_that_subject() {
    let noisy = |number| sentinel::learn::Record {
        subject: sentinel::finding::Subject::from_label(Some("batch")),
        ..record(number, REFUSED, Some(4.0))
    };
    let records = vec![noisy(1), noisy(2), noisy(3), noisy(4), record(5, FILED, Some(4.0))];
    let change = sentinel::learn::Change::MuteProbe {
        probe: key("restarts").probe,
        subject: Some("batch".to_owned()),
    };
    assert_eq!(changes(&lessons(records)), std::slice::from_ref(&change));
    let tuned = config().with_changes(&[change]);
    let matches = |subject| {
        let subject = sentinel::finding::Subject::from_label(Some(subject));
        tuned.mutes()[0].matches_parts(fingerprint(9), &key("restarts").probe, &subject)
    };
    assert!(matches("batch"));
    assert!(!matches("web"));
}

fn project_finding(app: &str) -> sentinel::finding::Finding {
    let repo = sentinel::config::Repo::parse("acme/shop").unwrap_or_else(|error| panic!("{error}"));
    let uid = sentinel::config::DatasourceUid::parse("prom");
    let context = sentinel::detect::ProjectProbeContext {
        project_slug: "shop".to_owned(),
        project_repo: repo,
        probe_name: key("restarts").probe,
        datasource_uid: uid.unwrap_or_else(|error| panic!("{error}")),
        query: "restarts".to_owned(),
        comparison: sentinel::config::Comparison::Above,
        threshold: 3.0,
        window_seconds: 300,
        severity: sentinel::finding::Severity::Warning,
        default_subject: app.to_owned(),
    };
    let sample = sentinel::sources::Sample::new(std::collections::BTreeMap::new(), 4.0);
    sentinel::detect::project_metric(&context, &[sample]).remove(0)
}

#[test]
fn one_projects_noise_never_mutes_another_projects_probe() {
    let shop = sentinel::learn::ProbeKey { project: Some("shop".to_owned()), ..key("restarts") };
    let noisy = |number, subject| sentinel::learn::Record {
        probe: shop.clone(),
        subject: sentinel::finding::Subject::from_label(Some(subject)),
        ..record(number, REFUSED, None)
    };
    let records = vec![noisy(1, "batch"), noisy(2, "batch"), noisy(3, "batch"), noisy(4, "web")];
    let (info, warning) = (sentinel::finding::Severity::Info, sentinel::finding::Severity::Warning);
    let cap = sentinel::learn::Change::CapSeverity { probe: shop, from: warning, to: info };
    assert_eq!(changes(&lessons(records)), [cap]);

    let finding = project_finding("batch");
    let probe = key("restarts").probe;
    let mute = sentinel::learn::Change::MuteProbe { probe, subject: Some("batch".to_owned()) };
    let tuned = config().with_changes(&[mute]);
    assert!(!tuned.mutes()[0].matches(&finding), "the change was about the probe of the file");
    let text = "[[mute]]\nprobe = \"restarts\"\nsubject = \"batch\"\nreason = \"noise\"\n";
    let written = sentinel::config::parse(&format!("{CONFIG}\n{text}")).expect("a valid file");
    assert!(written.mutes()[0].matches(&finding), "a mute in the file covers each probe so named");
}

#[test]
fn a_rejected_change_does_not_stop_the_summary_of_old_suggestions() {
    let old: Vec<_> = (1..=5)
        .map(|number| sentinel::learn::Record {
            raised_at: now() - sentinel::learn::SUMMARISED_AFTER,
            ..record(number, WAITING, Some(4.0))
        })
        .collect();
    let mut lessons = lessons(old);
    let offered = changes(&lessons);
    assert!(matches!(offered[..], [sentinel::learn::Change::Threshold { .. }]), "{offered:?}");
    lessons.settled.insert(offered[0].key());
    let offered = changes(&lessons);
    assert!(matches!(offered[..], [sentinel::learn::Change::Snooze { .. }]), "{offered:?}");
}

#[test]
fn an_accepted_alert_limit_also_holds_for_alerts_that_grafana_pushes() {
    let finding = alert("first");
    let starts_at = finding.alert().map(sentinel::finding::AlertEvidence::starts_at);
    let after = |minutes| starts_at.expect("an alert") + time::Duration::minutes(minutes);
    let from = f64::from(config().alert_probes()[0].min_active_minutes());
    let tuned = config().with_changes(&[sentinel::learn::Change::Threshold {
        probe: key("alerts").probe,
        project: None,
        dial: sentinel::learn::Dial::MinActiveMinutes,
        from,
        to: 91.0,
    }]);
    assert!(config().alert_is_old_enough(&finding, after(90)));
    assert!(!tuned.alert_is_old_enough(&finding, after(90)));
    assert!(tuned.alert_is_old_enough(&finding, after(91)));
    assert!(tuned.alert_is_old_enough(&project_finding("batch"), after(0)), "not an alert");
}

#[test]
fn ignored_suggestions_are_summarised_in_one_change() {
    let old = |number| sentinel::learn::Record {
        raised_at: now() - sentinel::learn::SUMMARISED_AFTER,
        ..record(number, WAITING, None)
    };
    let recent = sentinel::learn::Record { raised_at: now() - DAY, ..record(3, WAITING, None) };
    let proposals = sentinel::learn::propose(&lessons(vec![old(1), old(2), recent]), now());
    assert_eq!(proposals.len(), 1);
    assert_eq!(
        proposals[0].change,
        sentinel::learn::Change::Snooze {
            probe: key("restarts"),
            fingerprints: vec![fingerprint(1), fingerprint(2)],
            days: sentinel::learn::SNOOZE_DAYS,
        }
    );
    assert!(proposals[0].evidence.contains(&"Waiting: web: finding 2".to_owned()));
}

#[test]
fn a_project_whose_tests_keep_failing_is_offered_a_probe() {
    let mut lessons = lessons(Vec::new());
    lessons.uncovered.push(sentinel::learn::Uncovered {
        project: "demo".to_owned(),
        target: "fuzz:reader".to_owned(),
        runs: vec!["Run 3".to_owned(), "Run 2".to_owned(), "Run 1".to_owned()],
    });
    let proposals = sentinel::learn::propose(&lessons, now());
    assert_eq!(proposals.len(), 1);
    let text = proposals[0].file_text.as_deref().expect("text for the file");
    let written = sentinel::config::parse(&format!("{CONFIG}\n{text}")).expect("a valid file");
    let tuned = config().with_changes(&[proposals[0].change.clone()]);
    assert_eq!(written.test_probes(), tuned.test_probes());
    assert_eq!(written.with_changes(&[proposals[0].change.clone()]), written);
}

#[test]
fn a_suggestion_that_waited_longer_than_the_window_is_still_summarised() {
    let raised_at = now() - sentinel::learn::WINDOW - DAY;
    let forgotten: Vec<_> = (1..=5)
        .map(|number| sentinel::learn::Record { raised_at, ..record(number, WAITING, Some(4.0)) })
        .collect();
    let card = sentinel::learn::Scorecard::measure(&forgotten, &[], now());
    assert_eq!(card.total, sentinel::learn::Tallies::default());
    assert_eq!((card.first_raised, card.probes), (None, Vec::new()));
    let offered = changes(&lessons(forgotten));
    let [sentinel::learn::Change::Snooze { fingerprints, .. }] = &offered[..] else {
        panic!("{offered:?}")
    };
    assert_eq!(fingerprints.len(), 5);
}

#[test]
fn a_settled_change_is_not_offered_and_an_accepted_one_starts_a_new_count() {
    let records: Vec<_> = (1..=5).map(|number| record(number, REFUSED, Some(4.0))).collect();
    let mut lessons = lessons(records);
    let offered = changes(&lessons);
    assert_eq!(offered.len(), 1);
    lessons.settled.insert(offered[0].key());
    assert_eq!(changes(&lessons), []);
    lessons.settled.clear();
    lessons.changed_at.insert(key("restarts"), now() - DAY);
    assert_eq!(changes(&lessons), []);
}

#[test]
fn the_scorecard_counts_only_decided_findings_in_its_precision() {
    let acted = |number, hours| sentinel::learn::Record {
        acted_at: Some(now() - DAY * 8 + time::Duration::hours(hours)),
        ..record(number, FILED, None)
    };
    let recent = sentinel::learn::Record { raised_at: now() - DAY, ..record(5, WAITING, None) };
    let records = [
        acted(1, 1),
        acted(2, 3),
        record(3, REFUSED, None),
        record(4, WAITING, None),
        recent,
        record(6, sentinel::learn::Place::Snoozed, None),
    ];
    let card = sentinel::learn::Scorecard::measure(&records, &[], now());
    assert_eq!(
        card.total,
        sentinel::learn::Tallies { raised: 6, acted: 2, dismissed: 1, ignored: 1, undecided: 2 }
    );
    assert_eq!(card.total.precision(), Some(0.5));
    assert_eq!(card.minutes_to_action, Some(120));
    assert_eq!(card.probes.len(), 1);
    let nothing = sentinel::learn::Scorecard::measure(&[], &[], now());
    assert_eq!((nothing.total.precision(), nothing.minutes_to_action), (None, None));
}

#[test]
fn what_people_say_counts_for_its_probe_and_backs_a_suggested_change() {
    let said = |name: &str, view, ago| sentinel::learn::Opinion {
        probe: key(name),
        kind: sentinel::finding::ProbeKind::Metric,
        view,
        at: now() - ago,
    };
    let opinions = vec![
        said("restarts", sentinel::learn::View::Expected, DAY * 2),
        said("restarts", sentinel::learn::View::Wrong, DAY * 2),
        said("restarts", sentinel::learn::View::Wrong, DAY),
        said("errors", sentinel::learn::View::Useful, DAY),
    ];
    let card = sentinel::learn::Scorecard::measure(&[record(1, FILED, None)], &[], now())
        .with_opinions(&opinions);
    let of = |name| card.probes.iter().find(|score| score.probe == key(name)).unwrap().opinions;
    let none = sentinel::learn::Opinions::default();
    assert_eq!(
        card.opinions,
        sentinel::learn::Opinions { useful: 1, expected: 1, wrong: 2, ..none }
    );
    assert_eq!(of("restarts"), sentinel::learn::Opinions { expected: 1, wrong: 2, ..none });
    assert_eq!(of("errors"), sentinel::learn::Opinions { useful: 1, ..none });

    let refused = |number| record(number, REFUSED, Some(3.0 + f64::from(number)));
    let mut lessons = lessons((1..=8).map(refused).collect());
    lessons.opinions = opinions;
    let evidence = |lessons: &sentinel::learn::Lessons| {
        let proposals = sentinel::learn::propose(lessons, now());
        proposals.into_iter().flat_map(|proposal| proposal.evidence).collect::<Vec<_>>().join("\n")
    };
    let backed = evidence(&lessons);
    assert!(backed.contains("People called them: 1 expected, 2 wrong."), "{backed}");
    lessons.changed_at.insert(key("restarts"), now() - DAY * 9);
    assert!(evidence(&lessons).contains("2 wrong"));
    lessons.changed_at.insert(key("restarts"), now() - DAY * 3 / 2);
    assert!(!evidence(&lessons).contains("People called"), "that was before the last change");
}

#[test]
fn a_fix_is_judged_by_the_signal_before_and_after_it() {
    let fix = |days, before, after| {
        sentinel::learn::Past {
            completed_at: Some(now() - DAY * days),
            seen_before_fix: before,
            seen_after_fix: after,
            ..past(1)
        }
        .fix(now())
    };
    assert_eq!(fix(10, 8, 0), Some(sentinel::learn::FixVerdict::Gone));
    assert_eq!(fix(10, 8, 4), Some(sentinel::learn::FixVerdict::Reduced));
    assert_eq!(fix(10, 8, 5), Some(sentinel::learn::FixVerdict::Unchanged));
    assert_eq!(fix(2, 8, 8), Some(sentinel::learn::FixVerdict::Unchanged));
    assert_eq!(fix(2, 8, 0), Some(sentinel::learn::FixVerdict::TooEarly));
    assert_eq!(fix(10, 0, 0), Some(sentinel::learn::FixVerdict::Unknown));
    assert_eq!(fix(29, 8, 0), None);
    assert_eq!(past(1).fix(now()), None);
}

fn alert(name: &str) -> sentinel::finding::Finding {
    let body = serde_json::json!([{
        "labels": {"alertname": name, "severity": "warning"},
        "startsAt": "2026-12-12T00:00:00Z",
        "status": {"state": "active"},
    }]);
    let alerts = sentinel::sources::parse_alerts(body.to_string().as_bytes())
        .unwrap_or_else(|error| panic!("{error}"));
    sentinel::detect::alerts(&config().alert_probes()[0], &alerts, now()).remove(0)
}

#[test]
fn accepted_severities_apply_to_the_probe_or_to_one_finding() {
    let mut findings = [alert("first"), alert("second")];
    let raised = findings[1].fingerprint();
    let (info, warning, critical) = (
        sentinel::finding::Severity::Info,
        sentinel::finding::Severity::Warning,
        sentinel::finding::Severity::Critical,
    );
    let raise =
        sentinel::learn::Change::RaiseSeverity { fingerprint: raised, from: warning, to: critical };
    let cap =
        sentinel::learn::Change::CapSeverity { probe: key("alerts"), from: warning, to: info };
    let other =
        sentinel::learn::Change::CapSeverity { probe: key("errors"), from: warning, to: info };
    sentinel::learn::adjust(&mut findings, &[other]);
    assert_eq!(findings.each_ref().map(sentinel::finding::Finding::severity), [warning; 2]);
    sentinel::learn::adjust(&mut findings, &[raise, cap]);
    assert_eq!(findings.each_ref().map(sentinel::finding::Finding::severity), [info, critical]);
}

#[test]
fn an_accepted_mute_says_that_a_person_accepted_it() {
    let finding = [alert("first")];
    let change = sentinel::learn::Change::MuteFinding { fingerprint: finding[0].fingerprint() };
    let tuned = config().with_changes(&[change]);
    let plan = sentinel::triage::plan(&finding, &[], &tuned, now());
    let sentinel::triage::Decision::Held(hold) = &plan.items()[0].decision else {
        panic!("the finding is muted")
    };
    assert_eq!(
        hold.to_string(),
        "muted by a change someone accepted: Mute a problem that people keep closing as not planned"
    );
}

fn digest(audience: sentinel::render::Audience) -> (String, sentinel::finding::Finding) {
    let records: Vec<_> = (1..=5).map(|number| record(number, REFUSED, Some(4.0))).collect();
    let card = sentinel::learn::Scorecard::measure(&records, &[], now());
    let proposals = sentinel::learn::propose(&lessons(records), now());
    let finding = sentinel::learn::digest(&card, &proposals, 2, now())
        .unwrap_or_else(|| panic!("something happened"));
    let config = config();
    let context = sentinel::render::Context {
        grafana_url: None,
        garimpo_url: config.policy().garimpo_url(),
        evidence: sentinel::config::EvidencePolicy::Templates,
        audience,
        now: now(),
    };
    (sentinel::render::issue(&finding, config.route_finding(&finding), context).body, finding)
}

#[test]
fn the_digest_keeps_probe_names_out_of_a_public_repository() {
    let (private, finding) = digest(sentinel::render::Audience::Private);
    assert_eq!(finding.title(), "Sentinel digest for 2026-W49");
    assert!(!finding.can_be_explained(), "its text has no room for an explanation");
    assert!(alert("first").can_be_explained());
    for part in
        ["0% (0 acted on, of 5 decided)", "1. Change the limit of “Restarts”", "| `restarts`"]
    {
        assert!(private.contains(part), "{part} in {private}");
    }
    for audience in
        [sentinel::render::Audience::Public, sentinel::render::Audience::PublicUnclaimed]
    {
        let (public, _) = digest(audience);
        assert!(!public.contains("restarts"), "{public}");
        assert!(
            public.contains("1. Change the limit of a check that few people act on"),
            "{public}"
        );
        assert!(public.contains("https://garimpo.example/inbox/checks#learning"));
    }
    let nothing = sentinel::learn::Scorecard::measure(&[], &[], now());
    assert_eq!(sentinel::learn::digest(&nothing, &[], 0, now()), None);
}

#[test]
fn a_digest_waits_until_the_week_of_the_first_finding_is_over() {
    let monday: time::OffsetDateTime = now().replace_time(time::Time::MIDNIGHT) - DAY * 6;
    assert_eq!(monday.weekday(), time::Weekday::Monday);
    let raised = sentinel::learn::Record {
        raised_at: monday,
        ..record(1, sentinel::learn::Place::Waiting, None)
    };
    let digest = |now| {
        let card = sentinel::learn::Scorecard::measure(std::slice::from_ref(&raised), &[], now);
        sentinel::learn::digest(&card, &[], 0, now).map(|finding| finding.title().to_owned())
    };
    assert_eq!(digest(now()), None);
    let next_monday = monday + DAY * 7;
    assert_eq!(digest(next_monday).as_deref(), Some("Sentinel digest for 2026-W50"));
    assert_eq!(digest(next_monday + DAY * 6).as_deref(), Some("Sentinel digest for 2026-W50"));
}

#[test]
fn a_digest_is_suggested_once_a_week_whatever_the_lowest_severity() {
    let config = sentinel::config::parse(
        &CONFIG.replace("default_repo", "min_severity = \"critical\"\ndefault_repo"),
    )
    .expect("a valid config");
    let findings = [digest(sentinel::render::Audience::Private).1];
    let open = sentinel::triage::plan(&findings, &[], &config, now());
    assert_eq!(open.items()[0].decision.verb(), "open");
    let marker = sentinel::ledger::marker(findings[0].fingerprint(), findings[0].probe());
    let repo = sentinel::config::Repo::parse("acme/ops").expect("a repository");
    let long_ago = now() - DAY * 5;
    for (state, state_reason) in [("open", None), ("closed", Some("completed"))] {
        let issue = sentinel::ledger::IssueSnapshot {
            repo: &repo,
            number: 1,
            url: "https://github.com/acme/ops/issues/1",
            author: "bot",
            body: &marker,
            has_label: true,
            is_pull_request: false,
            state,
            state_reason,
            created_at: long_ago,
            updated_at: long_ago,
        };
        let ledger = [sentinel::ledger::entry(&issue, "bot").expect("an entry")];
        let plan = sentinel::triage::plan(&findings, &ledger, &config, now());
        assert_eq!(plan.items()[0].decision.verb(), "keep", "{state}");
    }
}

#[test]
fn a_change_and_a_proposal_survive_json() {
    let records: Vec<_> = (1..=5).map(|number| record(number, REFUSED, Some(4.0))).collect();
    let mut proposals = sentinel::learn::propose(&lessons(records), now());
    let mut more = lessons(vec![sentinel::learn::Record {
        raised_at: now() - DAY * 20,
        ..record(1, WAITING, None)
    }]);
    more.past.push(sentinel::learn::Past { not_planned: 2, ..past(3) });
    proposals.extend(sentinel::learn::propose(&more, now()));
    assert_eq!(proposals.len(), 3);
    for proposal in proposals {
        let text = serde_json::to_string(&proposal).expect("JSON");
        let read: sentinel::learn::Proposal = serde_json::from_str(&text).expect("a proposal");
        assert_eq!(read, proposal);
    }
}

#[test]
fn a_stored_limit_reads_back_as_the_same_number() {
    let measured = 0.985_690_694_632_869_5;
    let change = sentinel::learn::Change::Threshold {
        probe: key("restarts").probe,
        project: None,
        dial: sentinel::learn::Dial::Threshold,
        from: measured,
        to: measured,
    };
    let stored = serde_json::to_value(&change).expect("JSON").to_string();
    let read: sentinel::learn::Change = serde_json::from_str(&stored).expect("a change");
    assert_eq!(read, change);
}

#[test]
fn a_scorecard_counts_the_grades_that_people_changed() {
    let regrade = |name: &str, is_up| sentinel::learn::Regrade {
        probe: key(name),
        kind: sentinel::finding::ProbeKind::Metric,
        is_up,
    };
    let records = [record(1, sentinel::learn::Place::Waiting, None)];
    let card = sentinel::learn::Scorecard::measure(&records, &[], now()).with_regrades(&[
        regrade("restarts", true),
        regrade("quiet", false),
        regrade("restarts", true),
    ]);
    assert_eq!(card.regrades, sentinel::learn::Regrades { up: 2, down: 1 });
    let by_probe: Vec<_> = card
        .probes
        .iter()
        .map(|score| (score.probe.to_string(), score.regrades.up, score.regrades.down))
        .collect();
    assert_eq!(by_probe, [("restarts".to_owned(), 2, 0), ("quiet".to_owned(), 0, 1)]);
    assert_eq!(card.probes[1].tallies, sentinel::learn::Tallies::default());
}
