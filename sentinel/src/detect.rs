pub const FINDINGS_PER_PROBE_MAX: usize = 100;

const NO_LABEL: &str = "";

#[derive(Debug, Clone, PartialEq)]
pub struct LogFlag {
    pub(crate) subject: crate::finding::Subject,
    pub(crate) label_value: String,
    pub(crate) current: f64,
    pub(crate) baseline: f64,
    pub(crate) verdict: crate::finding::LogVerdict,
}

impl LogFlag {
    #[must_use]
    pub const fn subject(&self) -> &crate::finding::Subject {
        &self.subject
    }

    #[must_use]
    pub fn label_value(&self) -> &str {
        &self.label_value
    }

    #[must_use]
    pub const fn current(&self) -> f64 {
        self.current
    }

    #[must_use]
    pub const fn baseline(&self) -> f64 {
        self.baseline
    }

    #[must_use]
    pub const fn verdict(&self) -> crate::finding::LogVerdict {
        self.verdict
    }
}

fn identity(
    labels: &std::collections::BTreeMap<String, String>,
    names: &[crate::config::LabelName],
) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| {
            let value = labels.get(name.as_str()).map_or(NO_LABEL, String::as_str);
            (name.as_str().to_owned(), value.to_owned())
        })
        .collect()
}

fn evidence_labels(labels: &std::collections::BTreeMap<String, String>) -> Vec<(String, String)> {
    labels
        .iter()
        .filter(|(key, _)| !key.starts_with("__"))
        .take(crate::finding::EVIDENCE_LABELS_MAX)
        .map(|(key, value)| {
            (
                crate::finding::one_line(key, crate::finding::SUBJECT_MAX_CHARS),
                crate::finding::one_line(value, crate::finding::EVIDENCE_TEXT_MAX_CHARS),
            )
        })
        .collect()
}

fn keep_unique(findings: &mut Vec<crate::finding::Finding>) {
    let mut seen: std::collections::BTreeSet<crate::fingerprint::Fingerprint> =
        std::collections::BTreeSet::new();
    findings.retain(|finding| seen.insert(finding.fingerprint));
    findings.truncate(FINDINGS_PER_PROBE_MAX);
}

#[must_use]
pub fn metric(
    probe: &crate::config::MetricProbe,
    samples: &[crate::sources::Sample],
) -> Vec<crate::finding::Finding> {
    let mut findings = Vec::new();
    for sample in samples {
        if !probe.comparison.breaches(sample.value, probe.threshold) {
            continue;
        }
        let subject =
            crate::finding::Subject::from_label(sample.label(probe.subject_label.as_str()));
        let identity = identity(&sample.labels, &probe.identity_labels);
        let fingerprint = crate::fingerprint::Fingerprint::of(
            crate::finding::ProbeKind::Metric,
            &probe.name,
            &subject,
            &identity,
        );
        let title = probe.title.render(sample.value, &subject, &sample.labels);
        findings.push(crate::finding::Finding {
            fingerprint,
            probe: probe.name.clone(),
            kind: crate::finding::ProbeKind::Metric,
            subject,
            severity: probe.severity,
            title,
            runbook: probe.runbook.clone(),
            evidence: crate::finding::Evidence::Metric(crate::finding::MetricEvidence {
                datasource_uid: probe.datasource_uid.as_str().to_owned(),
                language: probe.language,
                query: probe.query.as_str().to_owned(),
                value: sample.value,
                comparison: probe.comparison,
                threshold: probe.threshold,
                labels: evidence_labels(&sample.labels),
                project_slug: None,
                project_repo: None,
            }),
        });
        if findings.len() >= FINDINGS_PER_PROBE_MAX * 2 {
            break;
        }
    }
    keep_unique(&mut findings);
    assert!(findings.len() <= FINDINGS_PER_PROBE_MAX);
    findings
}

fn line_filter(probe: &crate::config::LogProbe) -> String {
    let mut filter = String::new();
    for line in &probe.exclude {
        filter.push_str("!= \"");
        filter.push_str(&crate::config::escape_logql(line.as_str()));
        filter.push_str("\" ");
    }
    let levels: Vec<&str> = probe.levels.iter().map(crate::config::LogLevel::as_str).collect();
    filter.push_str("| detected_level=~\"");
    filter.push_str(&levels.join("|"));
    filter.push('"');
    filter
}

#[must_use]
pub fn log_volume_query(probe: &crate::config::LogProbe, baseline: bool) -> String {
    let offset =
        if baseline { format!(" offset {}h", probe.baseline_offset_hours) } else { String::new() };
    format!(
        "sum by ({}) (count_over_time({} {} [{}m]{offset}))",
        probe.subject_label.as_str(),
        probe.selector.as_str(),
        line_filter(probe),
        probe.window_minutes,
    )
}

#[must_use]
pub fn log_lines_query(probe: &crate::config::LogProbe, label_value: &str) -> String {
    format!(
        "{} {}",
        probe.selector.with_label(&probe.subject_label, label_value),
        line_filter(probe)
    )
}

#[must_use]
pub fn log_flags(
    probe: &crate::config::LogProbe,
    current: &[crate::sources::Sample],
    baseline: &[crate::sources::Sample],
) -> Vec<LogFlag> {
    let label = probe.subject_label.as_str();
    let mut before: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for sample in baseline {
        if !sample.value.is_finite() || sample.value < 0.0 {
            continue;
        }
        let key = sample.label(label).unwrap_or(NO_LABEL);
        *before.entry(key).or_insert(0.0) += sample.value;
    }
    let mut now: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for sample in current {
        if !sample.value.is_finite() || sample.value < 0.0 {
            continue;
        }
        let key = sample.label(label).unwrap_or(NO_LABEL);
        *now.entry(key).or_insert(0.0) += sample.value;
    }
    let min_count = f64::from(probe.min_count);
    let mut seen_subjects: std::collections::BTreeSet<crate::finding::Subject> =
        std::collections::BTreeSet::new();
    let mut flags = Vec::new();
    for (label_value, count) in now {
        if !count.is_finite() || count < min_count {
            continue;
        }
        let earlier = before.get(label_value).copied().unwrap_or(0.0);
        let verdict = if earlier <= 0.0 {
            crate::finding::LogVerdict::New
        } else if count >= probe.spike_ratio * earlier {
            crate::finding::LogVerdict::Spike
        } else {
            continue;
        };
        let subject = crate::finding::Subject::from_label(Some(label_value));
        if !seen_subjects.insert(subject.clone()) {
            continue;
        }
        flags.push(LogFlag {
            subject,
            label_value: label_value.to_owned(),
            current: count,
            baseline: earlier,
            verdict,
        });
        if flags.len() >= FINDINGS_PER_PROBE_MAX {
            break;
        }
    }
    assert!(flags.len() <= FINDINGS_PER_PROBE_MAX);
    flags
}

#[must_use]
pub fn log_finding(
    probe: &crate::config::LogProbe,
    flag: &LogFlag,
    lines: &[crate::sources::LogLine],
) -> crate::finding::Finding {
    let sample_lines = usize::try_from(probe.sample_lines).unwrap_or(usize::MAX);
    let top = usize::try_from(probe.templates).unwrap_or(usize::MAX);
    let sampled: Vec<&str> =
        lines.iter().take(sample_lines).map(crate::sources::LogLine::line).collect();
    let templates = crate::template::cluster(sampled.iter().copied(), top);
    let fingerprint = crate::fingerprint::Fingerprint::of(
        crate::finding::ProbeKind::Logs,
        &probe.name,
        &flag.subject,
        &[],
    );
    let what = match flag.verdict {
        crate::finding::LogVerdict::New => "started logging errors".to_owned(),
        crate::finding::LogVerdict::Spike => {
            assert!(flag.baseline.is_finite());
            assert!(flag.baseline > 0.0);
            let ratio = (flag.current / flag.baseline).floor();
            if ratio.is_finite() {
                format!("error logs up {}x", crate::config::format_value(ratio))
            } else {
                "error logs spiked".to_owned()
            }
        },
    };
    let title = match templates.first() {
        Some(first) => format!("{what}: {}", first.template),
        None => what,
    };
    crate::finding::Finding {
        fingerprint,
        probe: probe.name.clone(),
        kind: crate::finding::ProbeKind::Logs,
        subject: flag.subject.clone(),
        severity: probe.severity,
        title: crate::finding::one_line(&title, crate::finding::TITLE_MAX_CHARS),
        runbook: probe.runbook.clone(),
        evidence: crate::finding::Evidence::Logs(crate::finding::LogEvidence {
            datasource_uid: probe.datasource_uid.as_str().to_owned(),
            volume_query: log_volume_query(probe, false),
            lines_query: log_lines_query(probe, &flag.label_value),
            window_minutes: probe.window_minutes,
            baseline_offset_hours: probe.baseline_offset_hours,
            current: flag.current,
            baseline: flag.baseline,
            verdict: flag.verdict,
            sampled: sampled.len(),
            templates,
            project_slug: None,
            project_repo: None,
        }),
    }
}

#[must_use]
pub fn alerts(
    probe: &crate::config::AlertProbe,
    alerts: &[crate::sources::Alert],
    now: time::OffsetDateTime,
) -> Vec<crate::finding::Finding> {
    let mut findings = Vec::new();
    for alert in alerts {
        if alert.state != crate::sources::AlertState::Active {
            continue;
        }
        if let Some(finding) = alert_finding(probe, alert, now, None, |_| true) {
            findings.push(finding);
        }
        if findings.len() >= FINDINGS_PER_PROBE_MAX * 2 {
            break;
        }
    }
    findings.sort_by_key(|finding| std::cmp::Reverse(finding.severity));
    let mut sources = std::collections::BTreeMap::new();
    for finding in &findings {
        let instances = finding.alert().unwrap_or_else(|| unreachable!("alert probe")).instances;
        let previous = sources.entry(finding.fingerprint).or_insert(instances);
        if *previous != instances {
            *previous = crate::finding::AlertInstances::Shared;
        }
    }
    keep_unique(&mut findings);
    for finding in &mut findings {
        if sources[&finding.fingerprint] == crate::finding::AlertInstances::Shared {
            finding.mark_shared_alert();
        }
    }
    assert!(findings.len() <= FINDINGS_PER_PROBE_MAX);
    findings
}

pub(crate) fn alert_finding(
    probe: &crate::config::AlertProbe,
    alert: &crate::sources::Alert,
    now: time::OffsetDateTime,
    ends_at: Option<time::OffsetDateTime>,
    include: impl FnOnce(crate::fingerprint::Fingerprint) -> bool,
) -> Option<crate::finding::Finding> {
    let min_active = time::Duration::minutes(i64::from(probe.min_active_minutes));
    if !probe.watches(&alert.labels)
        || ends_at.unwrap_or(now).min(now) - alert.starts_at < min_active
    {
        return None;
    }
    let subject_value = probe
        .subject_labels
        .iter()
        .find_map(|name| alert.labels.get(name.as_str()).filter(|value| !value.is_empty()));
    let subject = crate::finding::Subject::from_label(subject_value.map(String::as_str));
    let alertname = alert.labels.get("alertname").map_or("unnamed alert", String::as_str);
    let severity = alert
        .labels
        .get("severity")
        .and_then(|value| crate::finding::Severity::from_label(value))
        .unwrap_or(probe.default_severity);
    let identity = identity(&alert.labels, &probe.identity_labels);
    let fingerprint = crate::fingerprint::Fingerprint::of(
        crate::finding::ProbeKind::Alert,
        &probe.name,
        &subject,
        &identity,
    );
    if !include(fingerprint) {
        return None;
    }
    let runbook = alert
        .annotations
        .get("runbook")
        .or_else(|| alert.annotations.get("runbook_url"))
        .map(|text| crate::finding::bounded_text(text, crate::config::RUNBOOK_MAX_CHARS));
    Some(crate::finding::Finding {
        fingerprint,
        probe: probe.name.clone(),
        kind: crate::finding::ProbeKind::Alert,
        subject,
        severity,
        title: crate::finding::one_line(alertname, crate::finding::TITLE_MAX_CHARS),
        runbook,
        evidence: crate::finding::Evidence::Alert(crate::finding::AlertEvidence {
            instances: crate::finding::AlertInstances::Single(alert.instance),
            alertname: crate::finding::one_line(alertname, crate::finding::TITLE_MAX_CHARS),
            labels: evidence_labels(&alert.labels),
            summary: alert.annotations.get("summary").cloned(),
            description: alert.annotations.get("description").cloned(),
            generator_url: alert.generator_url.clone(),
            starts_at: alert.starts_at,
            ends_at,
        }),
    })
}

#[must_use]
pub fn active_alerts_for(
    config: &crate::config::Config,
    alerts: &[crate::sources::Alert],
    requested: &std::collections::BTreeSet<crate::fingerprint::Fingerprint>,
    now: time::OffsetDateTime,
) -> std::collections::BTreeMap<crate::fingerprint::Fingerprint, crate::finding::Finding> {
    let mut active = std::collections::BTreeMap::new();
    for probe in config.alert_probes() {
        for alert in alerts.iter().filter(|alert| alert.state == crate::sources::AlertState::Active)
        {
            let Some(finding) =
                alert_finding(probe, alert, now, None, |fp| requested.contains(&fp))
            else {
                continue;
            };
            match active.entry(finding.fingerprint) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(finding);
                },
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let shared = entry
                        .get()
                        .alert()
                        .zip(finding.alert())
                        .is_some_and(|(old, next)| !old.same_instance(next));
                    if finding.severity > entry.get().severity {
                        entry.insert(finding);
                    }
                    if shared {
                        entry.get_mut().mark_shared_alert();
                    }
                },
            }
        }
    }
    assert!(active.len() <= requested.len());
    active
}

#[must_use]
pub fn test_signal(
    probe: &crate::config::TestProbe,
    repo: &crate::config::Repo,
    signal: crate::finding::TestSignal,
) -> crate::finding::Finding {
    project_signal(&probe.name, &probe.project, repo, signal)
}

#[must_use]
pub fn flaky(
    project: &str,
    repo: &crate::config::Repo,
    flake: crate::flaky::Flake,
) -> crate::finding::Finding {
    let test = match flake.name {
        crate::flaky::Name::Test(test) => Some(test),
        crate::flaky::Name::Check(_) => None,
    };
    let signal = crate::finding::TestSignal::Flaky {
        test,
        check: flake.check,
        proof: flake.proof,
        failures: flake.failures,
        attempts: flake.attempts,
        commits: flake.commits,
        streak: Some(flake.streak),
        runs: flake.runs,
    };
    project_signal(&crate::config::ProbeName::flaky_tests(), project, repo, signal)
}

#[must_use]
pub fn flaky_fingerprint(
    project: &str,
    repo: &crate::config::Repo,
    name: &crate::flaky::Name,
) -> crate::fingerprint::Fingerprint {
    crate::fingerprint::Fingerprint::of(
        crate::finding::ProbeKind::Flaky,
        &crate::config::ProbeName::flaky_tests(),
        &crate::finding::Subject::from_label(Some(project)),
        &[("repo".to_owned(), repo.key()), name.identity()],
    )
}

fn project_signal(
    probe: &crate::config::ProbeName,
    project: &str,
    repo: &crate::config::Repo,
    signal: crate::finding::TestSignal,
) -> crate::finding::Finding {
    let subject = crate::finding::Subject::from_label(Some(project));
    let mut identity = vec![("repo".to_owned(), repo.key())];
    let (kind, severity, title) = match &signal {
        crate::finding::TestSignal::Crash { signature, target, crash_kind, .. } => {
            identity.push(("signature".to_owned(), signature.clone()));
            (
                crate::finding::ProbeKind::Crash,
                crate::finding::Severity::Critical,
                format!("Fuzz {crash_kind} in {target}"),
            )
        },
        crate::finding::TestSignal::Mutants { file, function, .. } => {
            identity.push(("file".to_owned(), file.clone()));
            identity.push(("function".to_owned(), function.clone()));
            (
                crate::finding::ProbeKind::Mutants,
                crate::finding::Severity::Warning,
                format!("Surviving mutants in {function} ({file})"),
            )
        },
        crate::finding::TestSignal::Failures { target, runs } => {
            identity.push(("target".to_owned(), target.clone()));
            (
                crate::finding::ProbeKind::Failures,
                crate::finding::Severity::Warning,
                format!("{} consecutive failures in {target}", runs.len()),
            )
        },
        crate::finding::TestSignal::Flaky { test, check, .. } => {
            let name = test
                .clone()
                .map_or_else(|| crate::flaky::Name::Check(check.clone()), crate::flaky::Name::Test);
            identity.push(name.identity());
            (
                crate::finding::ProbeKind::Flaky,
                crate::finding::Severity::Warning,
                format!("Flaky {name}"),
            )
        },
    };
    let fingerprint = crate::fingerprint::Fingerprint::of(kind, probe, &subject, &identity);
    crate::finding::Finding::from_parts(
        fingerprint,
        probe.clone(),
        kind,
        subject,
        severity,
        &title,
        None,
        crate::finding::Evidence::Test { repo: repo.clone(), signal },
    )
}

#[derive(Debug, Clone)]
pub struct ProjectProbeContext {
    pub project_slug: String,
    pub project_repo: crate::config::Repo,
    pub probe_name: crate::config::ProbeName,
    pub datasource_uid: crate::config::DatasourceUid,
    pub query: String,
    pub comparison: crate::config::Comparison,
    pub threshold: f64,
    pub window_seconds: u32,
    pub severity: crate::finding::Severity,
    pub default_subject: String,
}

fn sample_subject(sample: &crate::sources::Sample, fallback: &str) -> crate::finding::Subject {
    for key in ["service_name", "service", "container", "app", "job", "span_name"] {
        if let Some(value) = sample.label(key)
            && !value.trim().is_empty()
        {
            return crate::finding::Subject::from_label(Some(value));
        }
    }
    crate::finding::Subject::from_label(Some(fallback))
}

fn project_sample_identity(
    project_slug: &str,
    sample: &crate::sources::Sample,
) -> Vec<(String, String)> {
    let mut pairs = vec![("project".to_owned(), project_slug.to_owned())];
    for (key, value) in sample.labels().iter().filter(|(key, _)| !key.starts_with("__")).take(8) {
        pairs.push((key.clone(), value.clone()));
    }
    pairs
}

fn project_sample_findings(
    spec: &ProjectProbeContext,
    samples: &[crate::sources::Sample],
    kind: crate::finding::ProbeKind,
    build: impl Fn(&crate::sources::Sample) -> (String, crate::finding::Evidence),
) -> Vec<crate::finding::Finding> {
    assert!(spec.threshold.is_finite());
    let mut findings = Vec::new();
    for sample in samples {
        if !spec.comparison.breaches(sample.value, spec.threshold) {
            continue;
        }
        let subject = sample_subject(sample, &spec.default_subject);
        let identity = project_sample_identity(&spec.project_slug, sample);
        let fingerprint =
            crate::fingerprint::Fingerprint::of(kind, &spec.probe_name, &subject, &identity);
        let (title, evidence) = build(sample);
        findings.push(crate::finding::Finding::from_parts(
            fingerprint,
            spec.probe_name.clone(),
            kind,
            subject,
            spec.severity,
            &title,
            None,
            evidence,
        ));
        if findings.len() >= FINDINGS_PER_PROBE_MAX * 2 {
            break;
        }
    }
    keep_unique(&mut findings);
    assert!(findings.len() <= FINDINGS_PER_PROBE_MAX);
    findings
}

#[must_use]
pub fn project_metric(
    spec: &ProjectProbeContext,
    samples: &[crate::sources::Sample],
) -> Vec<crate::finding::Finding> {
    project_sample_findings(spec, samples, crate::finding::ProbeKind::Metric, |sample| {
        let title = format!(
            "{} breached {} {} (observed {})",
            spec.probe_name,
            spec.comparison.as_str(),
            crate::config::format_value(spec.threshold),
            crate::config::rounded(sample.value, false),
        );
        let evidence = crate::finding::Evidence::Metric(crate::finding::MetricEvidence {
            datasource_uid: spec.datasource_uid.as_str().to_owned(),
            language: crate::config::QueryLanguage::Promql,
            query: spec.query.clone(),
            value: sample.value,
            comparison: spec.comparison,
            threshold: spec.threshold,
            labels: evidence_labels(&sample.labels),
            project_slug: Some(spec.project_slug.clone()),
            project_repo: Some(spec.project_repo.clone()),
        });
        (title, evidence)
    })
}

#[must_use]
pub fn project_log_finding(
    probe: &crate::config::LogProbe,
    flag: &LogFlag,
    lines: &[crate::sources::LogLine],
    project_slug: &str,
    project_repo: &crate::config::Repo,
) -> crate::finding::Finding {
    let mut finding = log_finding(probe, flag, lines);
    let identity = vec![("project".to_owned(), project_slug.to_owned())];
    finding.fingerprint = crate::fingerprint::Fingerprint::of(
        crate::finding::ProbeKind::Logs,
        &probe.name,
        &flag.subject,
        &identity,
    );
    if let crate::finding::Evidence::Logs(ref mut logs) = finding.evidence {
        logs.project_slug = Some(project_slug.to_owned());
        logs.project_repo = Some(project_repo.clone());
    }
    finding
}

#[must_use]
pub fn project_log_metric(
    spec: &ProjectProbeContext,
    samples: &[crate::sources::Sample],
) -> Vec<crate::finding::Finding> {
    assert!(spec.window_seconds >= 60);
    let window_minutes = spec.window_seconds / 60;
    project_sample_findings(spec, samples, crate::finding::ProbeKind::Logs, |sample| {
        let title = format!(
            "{} matched {} log events in {}m",
            spec.probe_name,
            crate::config::rounded(sample.value, true),
            window_minutes,
        );
        let evidence = crate::finding::Evidence::Logs(crate::finding::LogEvidence {
            datasource_uid: spec.datasource_uid.as_str().to_owned(),
            volume_query: spec.query.clone(),
            lines_query: spec.query.clone(),
            window_minutes,
            baseline_offset_hours: 24,
            current: sample.value,
            baseline: 0.0,
            verdict: crate::finding::LogVerdict::New,
            sampled: 0,
            templates: Vec::new(),
            project_slug: Some(spec.project_slug.clone()),
            project_repo: Some(spec.project_repo.clone()),
        });
        (title, evidence)
    })
}

#[must_use]
pub fn project_tempo_traces(
    spec: &ProjectProbeContext,
    traces: &[crate::sources::TraceSummary],
) -> Vec<crate::finding::Finding> {
    assert!(spec.threshold.is_finite());
    assert!(traces.len() <= crate::sources::TRACES_MAX);
    let count = u32::try_from(traces.len()).unwrap_or(u32::MAX);
    let value = f64::from(count);
    if !spec.comparison.breaches(value, spec.threshold) {
        return Vec::new();
    }
    let mut durations: Vec<u64> =
        traces.iter().filter_map(crate::sources::TraceSummary::duration_ms).collect();
    durations.sort_unstable();
    let p95_ms = if durations.is_empty() {
        None
    } else {
        let index = ((durations.len().saturating_mul(95)).saturating_sub(1)) / 100;
        durations.get(index).map(|&ms| f64::from(u32::try_from(ms).unwrap_or(u32::MAX)))
    };
    let first = traces.first();
    let service = first
        .and_then(crate::sources::TraceSummary::root_service_name)
        .unwrap_or(&spec.default_subject);
    let span_name = first.and_then(crate::sources::TraceSummary::root_trace_name);
    let trace_id = first.map(crate::sources::TraceSummary::trace_id);
    let subject = crate::finding::Subject::from_label(Some(service));
    let identity = vec![
        ("project".to_owned(), spec.project_slug.clone()),
        ("service".to_owned(), service.to_owned()),
    ];
    let fingerprint = crate::fingerprint::Fingerprint::of(
        crate::finding::ProbeKind::Traces,
        &spec.probe_name,
        &subject,
        &identity,
    );
    let title = match (span_name, p95_ms) {
        (Some(span), Some(ms)) => format!("{count} trace(s) matched {span} (p95 {ms:.0}ms)"),
        (Some(span), None) => format!("{count} trace(s) matched {span}"),
        (None, Some(ms)) => format!("{count} matching trace(s) (p95 {ms:.0}ms)"),
        (None, None) => format!("{count} matching trace(s) for {}", spec.probe_name),
    };
    vec![crate::finding::Finding::from_parts(
        fingerprint,
        spec.probe_name.clone(),
        crate::finding::ProbeKind::Traces,
        subject,
        spec.severity,
        &title,
        None,
        crate::finding::Evidence::Traces(crate::finding::TraceEvidence {
            datasource_uid: spec.datasource_uid.as_str().to_owned(),
            query: spec.query.clone(),
            service: Some(service.to_owned()),
            span_name: span_name.map(str::to_owned),
            trace_id: trace_id.map(str::to_owned),
            value,
            comparison: spec.comparison,
            threshold: spec.threshold,
            window_seconds: spec.window_seconds,
            p95_ms,
            sample_count: Some(count),
            labels: Vec::new(),
            project_slug: Some(spec.project_slug.clone()),
            project_repo: Some(spec.project_repo.clone()),
        }),
    )]
}

#[must_use]
pub fn project_mimir_traces(
    spec: &ProjectProbeContext,
    samples: &[crate::sources::Sample],
) -> Vec<crate::finding::Finding> {
    project_sample_findings(spec, samples, crate::finding::ProbeKind::Traces, |sample| {
        let span_name = sample.label("span_name").map(str::to_owned);
        let service = sample
            .label("service_name")
            .or_else(|| sample.label("service"))
            .unwrap_or(&spec.default_subject)
            .to_owned();
        let title = match span_name.as_deref() {
            Some(span) => format!(
                "trace metric {} on {span} breached {} {} (observed {})",
                spec.probe_name,
                spec.comparison.as_str(),
                crate::config::format_value(spec.threshold),
                crate::config::rounded(sample.value, false),
            ),
            None => format!(
                "trace metric {} breached {} {} (observed {})",
                spec.probe_name,
                spec.comparison.as_str(),
                crate::config::format_value(spec.threshold),
                crate::config::rounded(sample.value, false),
            ),
        };
        let evidence = crate::finding::Evidence::Traces(crate::finding::TraceEvidence {
            datasource_uid: spec.datasource_uid.as_str().to_owned(),
            query: spec.query.clone(),
            service: Some(service),
            span_name,
            trace_id: None,
            value: sample.value,
            comparison: spec.comparison,
            threshold: spec.threshold,
            window_seconds: spec.window_seconds,
            p95_ms: None,
            sample_count: None,
            labels: evidence_labels(&sample.labels),
            project_slug: Some(spec.project_slug.clone()),
            project_repo: Some(spec.project_repo.clone()),
        });
        (title, evidence)
    })
}

#[cfg(test)]
mod project_probe_tests {
    #[test]
    fn project_probes_route_strictly_to_owning_repo_and_isolate_fingerprints() {
        let config = crate::config::parse(
            r#"
[sentinel]
default_repo = "acme/default"

[[metric_probe]]
name = "static-probe"
datasource_uid = "mimir"
promql = "up"
op = "<"
threshold = 1
identity_labels = ["job"]
subject_label = "job"
severity = "warning"
title = "down"
"#,
        )
        .unwrap();
        let repo_a = crate::config::Repo::parse("acme/alpha").unwrap();
        let repo_b = crate::config::Repo::parse("acme/beta").unwrap();

        let make_ctx = |slug: &str, repo: &crate::config::Repo| super::ProjectProbeContext {
            project_slug: slug.to_owned(),
            project_repo: repo.clone(),
            probe_name: crate::config::ProbeName::parse("error-rate").unwrap(),
            datasource_uid: crate::config::DatasourceUid::parse("mimir").unwrap(),
            query: "sum(rate(errors[5m]))".to_owned(),
            comparison: crate::config::Comparison::Above,
            threshold: 0.05,
            window_seconds: 900,
            severity: crate::finding::Severity::Critical,
            default_subject: "api".to_owned(),
        };

        let sample = crate::sources::Sample::new(
            std::collections::BTreeMap::from([("service_name".to_owned(), "api".to_owned())]),
            0.25,
        );
        let findings_a =
            super::project_metric(&make_ctx("alpha", &repo_a), std::slice::from_ref(&sample));
        let findings_b =
            super::project_metric(&make_ctx("beta", &repo_b), std::slice::from_ref(&sample));
        assert_eq!(findings_a.len(), 1);
        assert_eq!(findings_b.len(), 1);
        assert_ne!(findings_a[0].fingerprint(), findings_b[0].fingerprint());
        assert_eq!(config.route_finding(&findings_a[0]).repo, &repo_a);
        assert_eq!(config.route_finding(&findings_b[0]).repo, &repo_b);
        assert!(findings_a[0].accepts_repo(&repo_a));
        assert!(!findings_a[0].accepts_repo(&repo_b));

        let trace_ctx = super::ProjectProbeContext {
            project_slug: "alpha".to_owned(),
            project_repo: repo_a.clone(),
            probe_name: crate::config::ProbeName::parse("slow-traces").unwrap(),
            datasource_uid: crate::config::DatasourceUid::parse("tempo").unwrap(),
            query: "{ status = error }".to_owned(),
            comparison: crate::config::Comparison::AtLeast,
            threshold: 2.0,
            window_seconds: 1800,
            severity: crate::finding::Severity::Critical,
            default_subject: "alpha-api".to_owned(),
        };
        let traces = vec![
            crate::sources::TraceSummary::new(
                "t1".to_owned(),
                Some("alpha-api".to_owned()),
                Some("POST /jobs".to_owned()),
                Some(250),
            ),
            crate::sources::TraceSummary::new(
                "t2".to_owned(),
                Some("alpha-api".to_owned()),
                Some("POST /jobs".to_owned()),
                Some(900),
            ),
        ];
        let trace_findings = super::project_tempo_traces(&trace_ctx, &traces);
        assert_eq!(trace_findings.len(), 1);
        assert_eq!(trace_findings[0].kind(), crate::finding::ProbeKind::Traces);
        assert_eq!(config.route_finding(&trace_findings[0]).repo, &repo_a);
        assert!(!trace_findings[0].accepts_repo(&repo_b));
    }

    fn sample_context(
        probe_name: &str,
        datasource_uid: &str,
        query: &str,
        threshold: f64,
        window_seconds: u32,
    ) -> super::ProjectProbeContext {
        super::ProjectProbeContext {
            project_slug: "alpha".to_owned(),
            project_repo: crate::config::Repo::parse("acme/alpha").unwrap(),
            probe_name: crate::config::ProbeName::parse(probe_name).unwrap(),
            datasource_uid: crate::config::DatasourceUid::parse(datasource_uid).unwrap(),
            query: query.to_owned(),
            comparison: crate::config::Comparison::Above,
            threshold,
            window_seconds,
            severity: crate::finding::Severity::Warning,
            default_subject: "fallback-svc".to_owned(),
        }
    }

    #[test]
    fn project_metric_builds_findings_and_deduplicates() {
        let ctx = sample_context(
            "error-rate",
            "mimir",
            "sum by (service_name) (rate(errors_total[5m]))",
            0.05,
            300,
        );
        let sample = |value| {
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([
                    ("__name__".to_owned(), "errors_total".to_owned()),
                    ("service_name".to_owned(), "api".to_owned()),
                ]),
                value,
            )
        };

        let findings = super::project_metric(&ctx, &[sample(0.05), sample(0.25), sample(0.75)]);
        assert_eq!(findings.len(), 1);
        let finding = &findings[0];
        assert_eq!(finding.kind(), crate::finding::ProbeKind::Metric);
        assert_eq!(finding.subject().as_str(), "api");
        assert_eq!(finding.title(), "error-rate breached > 0.05 (observed 0.25)");
        match finding.evidence() {
            crate::finding::Evidence::Metric(metric) => {
                assert_eq!(metric.datasource_uid, "mimir");
                assert_eq!(metric.language, crate::config::QueryLanguage::Promql);
                assert_eq!(metric.query, ctx.query);
                assert_eq!(metric.value.to_bits(), 0.25_f64.to_bits());
                assert_eq!(metric.comparison, crate::config::Comparison::Above);
                assert_eq!(metric.threshold.to_bits(), 0.05_f64.to_bits());
                assert_eq!(metric.labels, vec![("service_name".to_owned(), "api".to_owned())]);
                assert_eq!(metric.project_slug.as_deref(), Some("alpha"));
                assert_eq!(metric.project_repo.as_ref(), Some(&ctx.project_repo));
            },
            other => panic!("expected metric evidence, got {other:?}"),
        }
    }

    #[test]
    fn a_project_probe_scans_twice_its_cap_before_it_stops() {
        let ctx = sample_context("error-rate", "mimir", "up", 0.0, 300);
        let sample = |service: &str| {
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([("service_name".to_owned(), service.to_owned())]),
                1.0,
            )
        };
        let cap = super::FINDINGS_PER_PROBE_MAX;
        let mut within = vec![sample("web"); cap * 2 - 1];
        within.push(sample("db"));
        assert_eq!(super::project_metric(&ctx, &within).len(), 2);
        let mut beyond = vec![sample("web"); cap * 2];
        beyond.push(sample("db"));
        assert_eq!(super::project_metric(&ctx, &beyond).len(), 1);
    }

    #[test]
    fn project_log_metric_builds_findings_deduplicates_and_caps() {
        let ctx = sample_context(
            "error-logs",
            "loki",
            "sum by (service_name) (count_over_time({app=\"api\"}[15m]))",
            0.0,
            900,
        );
        let samples = vec![
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([("service_name".to_owned(), "api".to_owned())]),
                0.0,
            ),
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([("service_name".to_owned(), "api".to_owned())]),
                12.4,
            ),
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([("service_name".to_owned(), "api".to_owned())]),
                99.0,
            ),
        ];

        let findings = super::project_log_metric(&ctx, &samples);
        assert_eq!(findings.len(), 1);
        let finding = &findings[0];
        assert_eq!(finding.kind(), crate::finding::ProbeKind::Logs);
        assert_eq!(finding.subject().as_str(), "api");
        assert_eq!(finding.title(), "error-logs matched 12 log events in 15m");
        match finding.evidence() {
            crate::finding::Evidence::Logs(logs) => {
                assert_eq!(logs.datasource_uid, "loki");
                assert_eq!(logs.volume_query, ctx.query);
                assert_eq!(logs.lines_query, ctx.query);
                assert_eq!(logs.window_minutes, 15);
                assert_eq!(logs.baseline_offset_hours, 24);
                assert_eq!(logs.current.to_bits(), 12.4_f64.to_bits());
                assert_eq!(logs.baseline.to_bits(), 0.0_f64.to_bits());
                assert_eq!(logs.verdict, crate::finding::LogVerdict::New);
                assert_eq!(logs.sampled, 0);
                assert_eq!(logs.templates, Vec::new());
                assert_eq!(logs.project_slug.as_deref(), Some("alpha"));
                assert_eq!(logs.project_repo.as_ref(), Some(&ctx.project_repo));
            },
            other => panic!("expected log evidence, got {other:?}"),
        }

        let many: Vec<_> = (0..(super::FINDINGS_PER_PROBE_MAX * 2 + 10))
            .map(|index| {
                crate::sources::Sample::new(
                    std::collections::BTreeMap::from([(
                        "service_name".to_owned(),
                        format!("svc-{index}"),
                    )]),
                    5.0,
                )
            })
            .collect();
        let capped = super::project_log_metric(&ctx, &many);
        assert_eq!(capped.len(), super::FINDINGS_PER_PROBE_MAX);
        assert_eq!(capped[0].subject().as_str(), "svc-0");
        assert_eq!(
            capped[super::FINDINGS_PER_PROBE_MAX - 1].subject().as_str(),
            format!("svc-{}", super::FINDINGS_PER_PROBE_MAX - 1),
        );
    }

    #[test]
    fn project_mimir_traces_builds_findings_deduplicates_and_caps() {
        let ctx = sample_context(
            "span-latency",
            "mimir",
            "histogram_quantile(0.95, sum by (le, service_name) (rate(span_latency[5m])))",
            0.5,
            600,
        );
        let samples = vec![
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([
                    ("service_name".to_owned(), "checkout".to_owned()),
                    ("span_name".to_owned(), "POST /pay".to_owned()),
                ]),
                0.25,
            ),
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([
                    ("service_name".to_owned(), "checkout".to_owned()),
                    ("span_name".to_owned(), "POST /pay".to_owned()),
                    ("__name__".to_owned(), "traces_spanmetrics_latency".to_owned()),
                ]),
                1.25,
            ),
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([
                    ("service_name".to_owned(), "checkout".to_owned()),
                    ("span_name".to_owned(), "POST /pay".to_owned()),
                ]),
                9.5,
            ),
            crate::sources::Sample::new(
                std::collections::BTreeMap::from([("env".to_owned(), "prod".to_owned())]),
                2.5,
            ),
        ];

        let findings = super::project_mimir_traces(&ctx, &samples);
        assert_eq!(findings.len(), 2);

        let with_span = &findings[0];
        assert_eq!(with_span.kind(), crate::finding::ProbeKind::Traces);
        assert_eq!(with_span.subject().as_str(), "checkout");
        assert_eq!(
            with_span.title(),
            "trace metric span-latency on POST /pay breached > 0.5 (observed 1.2)",
        );
        match with_span.evidence() {
            crate::finding::Evidence::Traces(trace) => {
                assert_eq!(trace.datasource_uid, "mimir");
                assert_eq!(trace.query, ctx.query);
                assert_eq!(trace.service.as_deref(), Some("checkout"));
                assert_eq!(trace.span_name.as_deref(), Some("POST /pay"));
                assert_eq!(trace.trace_id, None);
                assert_eq!(trace.value.to_bits(), 1.25_f64.to_bits());
                assert_eq!(trace.comparison, crate::config::Comparison::Above);
                assert_eq!(trace.threshold.to_bits(), 0.5_f64.to_bits());
                assert_eq!(trace.window_seconds, 600);
                assert_eq!(trace.p95_ms, None);
                assert_eq!(trace.sample_count, None);
                assert_eq!(
                    trace.labels,
                    vec![
                        ("service_name".to_owned(), "checkout".to_owned()),
                        ("span_name".to_owned(), "POST /pay".to_owned()),
                    ],
                );
                assert_eq!(trace.project_slug.as_deref(), Some("alpha"));
                assert_eq!(trace.project_repo.as_ref(), Some(&ctx.project_repo));
            },
            other => panic!("expected trace evidence, got {other:?}"),
        }

        let without_span = &findings[1];
        assert_eq!(without_span.kind(), crate::finding::ProbeKind::Traces);
        assert_eq!(without_span.subject().as_str(), "fallback-svc");
        assert_eq!(without_span.title(), "trace metric span-latency breached > 0.5 (observed 2.5)");
        match without_span.evidence() {
            crate::finding::Evidence::Traces(trace) => {
                assert_eq!(trace.service.as_deref(), Some("fallback-svc"));
                assert_eq!(trace.span_name, None);
                assert_eq!(trace.value.to_bits(), 2.5_f64.to_bits());
            },
            other => panic!("expected trace evidence, got {other:?}"),
        }

        let many: Vec<_> = (0..(super::FINDINGS_PER_PROBE_MAX * 2 + 10))
            .map(|index| {
                crate::sources::Sample::new(
                    std::collections::BTreeMap::from([(
                        "service".to_owned(),
                        format!("svc-{index}"),
                    )]),
                    3.0,
                )
            })
            .collect();
        let capped = super::project_mimir_traces(&ctx, &many);
        assert_eq!(capped.len(), super::FINDINGS_PER_PROBE_MAX);
        assert_eq!(capped[0].subject().as_str(), "svc-0");
    }

    #[test]
    #[should_panic(expected = "spec.threshold.is_finite()")]
    fn project_metric_panics_on_non_finite_threshold() {
        let ctx = sample_context("error-rate", "mimir", "up", f64::NAN, 300);
        let _ = super::project_metric(&ctx, &[]);
    }

    #[test]
    #[should_panic(expected = "spec.threshold.is_finite()")]
    fn project_log_metric_panics_on_non_finite_threshold() {
        let ctx = sample_context(
            "error-logs",
            "loki",
            "count_over_time({app=\"a\"}[5m])",
            f64::INFINITY,
            300,
        );
        let _ = super::project_log_metric(&ctx, &[]);
    }

    #[test]
    #[should_panic(expected = "spec.window_seconds >= 60")]
    fn project_log_metric_panics_when_window_is_under_one_minute() {
        let ctx = sample_context("error-logs", "loki", "count_over_time({app=\"a\"}[5m])", 0.0, 59);
        let _ = super::project_log_metric(&ctx, &[]);
    }

    #[test]
    #[should_panic(expected = "spec.threshold.is_finite()")]
    fn project_mimir_traces_panics_on_non_finite_threshold() {
        let ctx = sample_context("span-latency", "mimir", "up", f64::NEG_INFINITY, 300);
        let _ = super::project_mimir_traces(&ctx, &[]);
    }
}
