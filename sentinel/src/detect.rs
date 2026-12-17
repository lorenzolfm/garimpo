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
                query: probe.promql.as_str().to_owned(),
                value: sample.value,
                comparison: probe.comparison,
                threshold: probe.threshold,
                labels: evidence_labels(&sample.labels),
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

fn level_filter(probe: &crate::config::LogProbe) -> String {
    let levels: Vec<&str> = probe.levels.iter().map(crate::config::LogLevel::as_str).collect();
    format!("| detected_level=~\"{}\"", levels.join("|"))
}

#[must_use]
pub fn log_volume_query(probe: &crate::config::LogProbe, baseline: bool) -> String {
    let offset =
        if baseline { format!(" offset {}h", probe.baseline_offset_hours) } else { String::new() };
    format!(
        "sum by ({}) (count_over_time({} {} [{}m]{offset}))",
        probe.subject_label.as_str(),
        probe.selector.as_str(),
        level_filter(probe),
        probe.window_minutes,
    )
}

#[must_use]
pub fn log_lines_query(probe: &crate::config::LogProbe, label_value: &str) -> String {
    format!(
        "{} {}",
        probe.selector.with_label(&probe.subject_label, label_value),
        level_filter(probe)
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
    let matches =
        probe.matchers.iter().all(|(name, value)| alert.labels.get(name.as_str()) == Some(value));
    if !matches || ends_at.unwrap_or(now).min(now) - alert.starts_at < min_active {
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
    let subject = crate::finding::Subject::from_label(Some(&probe.project));
    let mut identity = vec![("repo".to_owned(), repo.to_string())];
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
    };
    let fingerprint = crate::fingerprint::Fingerprint::of(kind, &probe.name, &subject, &identity);
    crate::finding::Finding::from_parts(
        fingerprint,
        probe.name.clone(),
        kind,
        subject,
        severity,
        &title,
        None,
        crate::finding::Evidence::Test { repo: repo.clone(), signal },
    )
}
