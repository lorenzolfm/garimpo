pub const TITLE_MAX_CHARS: usize = 256;
pub const BODY_MAX_CHARS: usize = 60_000;
pub const LABEL_VALUE_SHOWN_MAX_CHARS: usize = 256;
pub const TITLE_PREFIX: &str = "[sentinel]";

const DIGEST_PROBES_SHOWN: usize = 20;
const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
const TRUNCATED: &str = "\n\n_(evidence truncated)_\n\n";

const _: () = assert!(BODY_MAX_CHARS < 65_536);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct IssueDraft {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Context<'c> {
    pub grafana_url: Option<&'c crate::config::GrafanaUrl>,
    pub garimpo_url: Option<&'c crate::config::GarimpoUrl>,
    pub evidence: crate::config::EvidencePolicy,
    pub audience: Audience,
    pub now: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    Private,
    Public,
    PublicUnclaimed,
}

impl Audience {
    #[must_use]
    pub const fn explained(self) -> bool {
        match self {
            Self::Private | Self::Public => true,
            Self::PublicUnclaimed => false,
        }
    }

    #[must_use]
    pub fn clean(self, text: &str) -> String {
        let without_secrets = crate::redact::redact_lines(text);
        match self {
            Self::Private => without_secrets,
            Self::Public | Self::PublicUnclaimed => crate::redact::mask_personal(&without_secrets),
        }
    }
}

#[must_use]
pub fn issue(
    finding: &crate::finding::Finding,
    route: crate::config::ResolvedRoute<'_>,
    context: Context<'_>,
) -> IssueDraft {
    issue_with_explanation(finding, route, context, None)
}

#[must_use]
pub fn issue_with_explanation(
    finding: &crate::finding::Finding,
    route: crate::config::ResolvedRoute<'_>,
    context: Context<'_>,
    explanation: Option<&crate::explain::Explanation>,
) -> IssueDraft {
    let marker = crate::ledger::marker(finding.fingerprint, &finding.probe);
    if let crate::finding::Evidence::Digest(digest) = &finding.evidence {
        let mut body = digest_body(digest, context);
        body.push_str(&footer(finding));
        return IssueDraft {
            title: title(finding),
            body: finish(body, &marker),
            labels: labels(finding, route),
        };
    }
    let mut body = facts(finding, context);
    body.push_str("\n#### What happened\n\n");
    body.push_str(&what_happened(finding, context));
    body.push_str(&details(finding, context, explanation));
    if let Some(runbook) = &finding.runbook
        && context.audience != Audience::PublicUnclaimed
    {
        body.push_str("\n#### Runbook\n\n");
        body.push_str(&fenced(&context.audience.clean(runbook), "text"));
    }
    body.push_str(
        "\n#### Teaching Sentinel\n\n- Fixed it? Close this issue as **completed**. If it comes \
         back, Sentinel suggests reopening it as a regression.\n- Not worth tracking? Close it as \
         **not planned**. Sentinel mutes this finding until someone reopens the issue.\n",
    );
    body.push_str(&footer(finding));
    IssueDraft {
        title: public_title(finding, context.audience),
        body: finish(body, &marker),
        labels: labels(finding, route),
    }
}

#[must_use]
pub fn recurrence_comment(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    recurrence_comment_with_explanation(finding, context, None)
}

#[must_use]
pub fn recurrence_comment_with_explanation(
    finding: &crate::finding::Finding,
    context: Context<'_>,
    explanation: Option<&crate::explain::Explanation>,
) -> String {
    let mut body = format!("**Still happening.** {}", what_happened(finding, context));
    body.push_str(&details(finding, context, explanation));
    body.push_str(&footer(finding));
    finish(body, "")
}

#[must_use]
pub fn regression_comment(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    regression_comment_with_explanation(finding, context, None)
}

#[must_use]
pub fn regression_comment_with_explanation(
    finding: &crate::finding::Finding,
    context: Context<'_>,
    explanation: Option<&crate::explain::Explanation>,
) -> String {
    let mut body = format!(
        "**Regressed.** This was closed as completed, and Sentinel saw it again. {}",
        what_happened(finding, context)
    );
    body.push_str(&details(finding, context, explanation));
    body.push_str(&footer(finding));
    finish(body, "")
}

pub(crate) fn what_happened(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    let at = when(context.now);
    if context.audience == Audience::PublicUnclaimed {
        return format!(
            "At {at}, a probe found a {} problem. This repository is public and no Sentinel route \
             claims the finding for it, so its subject, values and text stay in garimpo.\n",
            finding.severity
        );
    }
    let subject = code(&context.audience.clean(finding.subject.as_str()));
    let text = match &finding.evidence {
        crate::finding::Evidence::Metric(metric) => format!(
            "At {at}, {subject} measured {}. The probe reports each value {} {}.",
            code(&crate::config::format_value(metric.value)),
            metric.comparison.as_str(),
            code(&crate::config::format_value(metric.threshold)),
        ),
        crate::finding::Evidence::Logs(logs) => format!(
            "At {at}, {subject} had logged {} error lines in {} minutes, against {} in the same \
             window {} hours earlier.",
            crate::config::format_value(logs.current),
            logs.window_minutes,
            crate::config::format_value(logs.baseline),
            logs.baseline_offset_hours,
        ),
        crate::finding::Evidence::Traces(traces) => format!(
            "At {at}, the traces of {subject} measured {}. The probe reports each value {} {}.",
            code(&crate::config::format_value(traces.value)),
            traces.comparison.as_str(),
            code(&crate::config::format_value(traces.threshold)),
        ),
        crate::finding::Evidence::Alert(alert) => format!(
            "At {at}, a Grafana alert about {subject} had been firing for {}.",
            span(context.now - alert.starts_at),
        ),
        crate::finding::Evidence::Test { signal, .. } => match signal {
            crate::finding::TestSignal::Crash { .. } => {
                format!("At {at}, a fuzz target of {subject} crashed.")
            },
            crate::finding::TestSignal::Mutants { .. } => {
                format!("At {at}, no test of {subject} failed when this function was changed.")
            },
            crate::finding::TestSignal::Failures { runs, .. } => {
                format!("At {at}, the last {} runs of {subject} had all failed.", runs.len())
            },
            crate::finding::TestSignal::Flaky { failures, attempts, streak, .. } => format!(
                "At {at}, a test or check of {subject} had failed {failures} of {attempts} times \
                 in {} days without a reason in the code.{}",
                crate::flaky::WINDOW.whole_days(),
                since_last_failure(*streak),
            ),
        },
        crate::finding::Evidence::Digest(digest) => {
            format!("At {at}, Sentinel measured itself for {}.", digest.week)
        },
    };
    format!("{text}\n")
}

pub(crate) fn since_last_failure(streak: Option<crate::flaky::Streak>) -> String {
    let Some(crate::flaky::Streak { last_failed_at, passes }) = streak else {
        return String::new();
    };
    let since = match passes {
        0 => "hasn't passed since".to_owned(),
        1 => "has passed once since".to_owned(),
        _ => format!("has passed {passes} times since"),
    };
    format!(" It last failed at {}, and {since}.", when(last_failed_at))
}

fn details(
    finding: &crate::finding::Finding,
    context: Context<'_>,
    explanation: Option<&crate::explain::Explanation>,
) -> String {
    let mut out = String::new();
    if context.audience != Audience::PublicUnclaimed {
        out.push_str("\n#### Evidence\n\n");
        out.push_str(&evidence(finding, context));
        out.push_str("\n#### Likely cause\n\n");
        out.push_str(likely_cause(finding));
        out.push_str("\n\n#### Suggested fix\n\n");
        out.push_str(suggested_fix(finding));
        out.push('\n');
        if let Some(explanation) = explanation {
            out.push_str(&context.audience.clean(&triage_section(explanation)));
        }
    }
    out.push_str(&links(finding, context));
    out
}

pub(crate) const fn likely_cause(finding: &crate::finding::Finding) -> &'static str {
    match &finding.evidence {
        crate::finding::Evidence::Metric(_) => {
            "Something changed at about the time the value crossed the threshold: a deploy, a \
             setting, or the load."
        },
        crate::finding::Evidence::Logs(logs) => match logs.verdict {
            crate::finding::LogVerdict::New => {
                "The same window earlier had none of these errors, so a change since then is the \
                 first suspect: a deploy, a setting, or a dependency."
            },
            crate::finding::LogVerdict::Spike => {
                "These errors aren't new, but there are many more of them. A failing dependency or \
                 more load usually does that."
            },
        },
        crate::finding::Evidence::Traces(_) => {
            "The spans above got slower or fail more often, usually because of a deploy or a slow \
             dependency that they call."
        },
        crate::finding::Evidence::Alert(_) => {
            "The condition of the alert rule holds. Its summary and labels above say where."
        },
        crate::finding::Evidence::Test { signal, .. } => match signal {
            crate::finding::TestSignal::Crash { .. } => {
                "The code doesn't handle the input that the reproducer runs."
            },
            crate::finding::TestSignal::Mutants { .. } => {
                "The tests run this function without checking what it returns or does."
            },
            crate::finding::TestSignal::Failures { .. } => {
                "Each recent run failed, so this is a broken target and not a flaky one."
            },
            crate::finding::TestSignal::Flaky { proof, .. } => match proof {
                crate::flaky::Proof::SameCommit => {
                    "The same commit failed and then passed, so the result depends on something \
                     other than the code: timing, order, load or the network."
                },
                crate::flaky::Proof::UnrelatedChanges => {
                    "It fails on branches that have nothing in common while others pass, so the \
                     changes on those branches are probably not the cause."
                },
            },
        },
        crate::finding::Evidence::Digest(_) => {
            "The numbers come from what people did with the findings."
        },
    }
}

pub(crate) const fn suggested_fix(finding: &crate::finding::Finding) -> &'static str {
    match &finding.evidence {
        crate::finding::Evidence::Metric(_) => {
            "Find when the value crossed the threshold and undo or fix what changed then. If the \
             value is normal, change the threshold of the probe."
        },
        crate::finding::Evidence::Logs(_) => {
            "Start with the most frequent pattern above: find the code that logs it and fix what \
             makes it fail. If the line isn't an error, log it at a lower level."
        },
        crate::finding::Evidence::Traces(_) => {
            "Open a trace from the query above, find the span that takes the time or fails, and \
             fix that call."
        },
        crate::finding::Evidence::Alert(_) => {
            "Open the alert rule, find when it started to fire, and undo or fix what changed then."
        },
        crate::finding::Evidence::Test { signal, .. } => match signal {
            crate::finding::TestSignal::Crash { .. } => {
                "Run the reproducer, fix the crash, and add the regression test."
            },
            crate::finding::TestSignal::Mutants { .. } => {
                "Add a test that fails for each replacement listed above."
            },
            crate::finding::TestSignal::Failures { .. } => {
                "Read the log of the newest run above and fix its first error."
            },
            crate::finding::TestSignal::Flaky { .. } => {
                "Compare the log of a failed run above with one that passed. Wait for the event \
                 instead of a fixed time, and don't share ports, files or rows with other tests. A \
                 retry only hides it."
            },
        },
        crate::finding::Evidence::Digest(_) => "Decide the suggested changes in garimpo.",
    }
}

#[must_use]
pub fn public_title(finding: &crate::finding::Finding, audience: Audience) -> String {
    match audience {
        Audience::Private | Audience::Public => {
            crate::finding::one_line(&audience.clean(&title(finding)), TITLE_MAX_CHARS)
        },
        Audience::PublicUnclaimed => {
            format!("{TITLE_PREFIX} {} finding for another project", finding.severity)
        },
    }
}

#[must_use]
pub fn quiet_comment(
    fingerprint: crate::fingerprint::Fingerprint,
    last_seen: time::OffsetDateTime,
    close: bool,
    now: time::OffsetDateTime,
) -> String {
    let hours = (now - last_seen).whole_hours().max(0);
    let unit = if hours == 1 { "hour" } else { "hours" };
    let closing = if close {
        "Closing as completed; if it comes back, Sentinel suggests reopening it as a regression."
    } else {
        "Close this issue as completed if the problem is resolved."
    };
    let body = format!(
        "**Quiet.** Not seen for {hours} {unit} (last seen {}). {closing}\n\n\
         <sub>Filed by garimpo sentinel. Fingerprint {}.</sub>\n",
        when(last_seen),
        code(&fingerprint.to_string()),
    );
    finish(body, "")
}

#[must_use]
pub fn explore_links(
    evidence: &crate::finding::Evidence,
    grafana_url: Option<&crate::config::GrafanaUrl>,
    now: time::OffsetDateTime,
) -> Vec<Link> {
    let from = now - time::Duration::HOUR * 6;
    let mut links: Vec<Link> = Vec::new();
    if let Some(grafana) = grafana_url.filter(|_| !evidence.is_from_project_probe()) {
        match evidence {
            crate::finding::Evidence::Metric(metric) => links.push(Link {
                label: "Open the query in Grafana Explore".to_owned(),
                url: explore_url(grafana, &metric.datasource_uid, &metric.query, from, now),
            }),
            crate::finding::Evidence::Logs(logs) => {
                links.push(Link {
                    label: "Open the error lines in Grafana Explore".to_owned(),
                    url: explore_url(grafana, &logs.datasource_uid, &logs.lines_query, from, now),
                });
                links.push(Link {
                    label: "Open the error volume in Grafana Explore".to_owned(),
                    url: explore_url(grafana, &logs.datasource_uid, &logs.volume_query, from, now),
                });
            },
            crate::finding::Evidence::Traces(traces) => links.push(Link {
                label: "Open the trace query in Grafana Explore".to_owned(),
                url: explore_url(grafana, &traces.datasource_uid, &traces.query, from, now),
            }),
            crate::finding::Evidence::Alert(_)
            | crate::finding::Evidence::Test { .. }
            | crate::finding::Evidence::Digest(_) => {},
        }
    }
    if let crate::finding::Evidence::Alert(alert) = evidence
        && let Some(url) = &alert.generator_url
        && is_safe_url(url)
    {
        links.push(Link { label: "Open the alert rule in Grafana".to_owned(), url: url.clone() });
    }
    links
}

const INVESTIGATION: &str = "\n#### Investigation\n\nAn agent with read-only tools looked into \
                             this. garimpo measured each piece of evidence again. The conclusions \
                             are the agent's.\n\n";
const FOOTER: &str = "\n<sub>Filed by garimpo sentinel.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cause {
    pub title: String,
    pub summary: String,
    pub action: String,
    pub evidence: Vec<String>,
    pub database_evidence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub title: String,
    pub brief: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Investigation {
    pub summary: String,
    pub causes: Vec<Cause>,
    pub fix: Option<Fix>,
}

fn investigation_section(investigation: &Investigation, audience: Audience) -> String {
    let quoted = |text: &str| fenced(&audience.clean(text), "text");
    let mut section = format!("{INVESTIGATION}{}", quoted(&investigation.summary));
    for cause in &investigation.causes {
        section.push_str("\n**Possible cause**\n\n");
        section.push_str(&quoted(&format!(
            "{}\n\n{}\n\nWhat to do: {}",
            cause.title, cause.summary, cause.action
        )));
        let from_database = match audience {
            Audience::Private => &cause.database_evidence[..],
            Audience::Public | Audience::PublicUnclaimed => &[],
        };
        if !cause.evidence.is_empty() || !from_database.is_empty() {
            section.push_str("\nEvidence:\n\n");
        }
        for evidence in cause.evidence.iter().chain(from_database) {
            section.push_str("- ");
            section.push_str(&code(&audience.clean(evidence)));
            section.push('\n');
        }
        if from_database.len() < cause.database_evidence.len() {
            section.push_str(
                "\nThis repository is public, so the numbers from the project's database stay in \
                 garimpo.\n",
            );
        }
    }
    if let Some(fix) = &investigation.fix {
        section.push_str("\n**Small fix, ready for an agent to build**\n\n");
        section.push_str(&quoted(&format!("{}\n\n{}", fix.title, fix.brief)));
    }
    section
}

#[must_use]
pub fn with_investigation(body: &str, investigation: &Investigation, audience: Audience) -> String {
    if !audience.explained() {
        return body.to_owned();
    }
    let Some(end) = body.rfind(FOOTER) else {
        return body.to_owned();
    };
    let (before, footer) = body.split_at(end);
    let before = before.find(INVESTIGATION).map_or(before, |start| &before[..start]);
    let section = investigation_section(investigation, audience);
    let full = format!("{before}{section}{footer}");
    if full.chars().count() > BODY_MAX_CHARS {
        return body.to_owned();
    }
    full
}

fn triage_section(explanation: &crate::explain::Explanation) -> String {
    format!(
        "\n#### AI triage\n\n\
         **What we think is happening**\n\n{}\n\n\
         **Suspected component**\n\n{}\n\n\
         **Next diagnostic step**\n\n{}\n",
        explanation.what_is_happening(),
        explanation.suspected_component(),
        explanation.next_diagnostic_step(),
    )
}

#[must_use]
pub fn title(finding: &crate::finding::Finding) -> String {
    let subject = finding.subject.as_str();
    let text = if subject == crate::finding::UNKNOWN_SUBJECT
        || finding.title.starts_with(subject)
        || finding.title.eq_ignore_ascii_case(subject)
    {
        format!("{TITLE_PREFIX} {}", finding.title)
    } else {
        format!("{TITLE_PREFIX} {subject}: {}", finding.title)
    };
    crate::finding::one_line(&text, TITLE_MAX_CHARS)
}

#[must_use]
pub fn labels(
    finding: &crate::finding::Finding,
    route: crate::config::ResolvedRoute<'_>,
) -> Vec<String> {
    let mut labels = vec![
        crate::ledger::LABEL.to_owned(),
        format!("{}:{}", crate::ledger::LABEL, finding.severity),
        format!("{}:{}", crate::ledger::LABEL, finding.kind),
    ];
    for label in route.labels {
        if !labels.iter().any(|existing| existing == label.as_str()) {
            labels.push(label.as_str().to_owned());
        }
    }
    labels
}

fn facts(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    let subject = match context.audience {
        Audience::PublicUnclaimed => String::new(),
        Audience::Private | Audience::Public => {
            let shown = context.audience.clean(finding.subject.as_str());
            format!("| **Subject** | {} |\n", table_code(&shown))
        },
    };
    format!(
        "| | |\n| --- | --- |\n{subject}| **Severity** | {} |\n| **Probe** | {} ({}) |\n| \
         **Seen** | {} |\n",
        finding.severity,
        table_code(finding.probe.as_str()),
        finding.kind,
        when(context.now),
    )
}

fn table_code(text: &str) -> String {
    let flat = crate::finding::one_line(text, crate::finding::EVIDENCE_TEXT_MAX_CHARS);
    let escaped = flat.replace('|', "\\|");
    let fence = "`".repeat(longest_backtick_run(&escaped) + 1);
    let pad = if escaped.starts_with('`') || escaped.ends_with('`') || escaped.is_empty() {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{escaped}{pad}{fence}")
}

#[must_use]
pub fn ending(
    finding: &crate::finding::Finding,
    garimpo_url: Option<&crate::config::GarimpoUrl>,
    has_marker: bool,
) -> String {
    let link = link_to(finding, garimpo_url)
        .map_or_else(String::new, |link| format!("[{}]({}).", link.label, link.url));
    let marker = if has_marker {
        format!("\n{}\n", crate::ledger::marker(finding.fingerprint, &finding.probe))
    } else {
        String::new()
    };
    let link = if link.is_empty() { link } else { format!("\n{link}\n") };
    format!("{link}{}{marker}", footer(finding))
}

fn footer(finding: &crate::finding::Finding) -> String {
    format!("{FOOTER} Fingerprint {}.</sub>\n", code(&finding.fingerprint.to_string()))
}

fn finish(body: String, marker: &str) -> String {
    let reserved = marker.chars().count() + TRUNCATED.chars().count() + 2;
    let limit = BODY_MAX_CHARS - reserved;
    let mut out = if body.chars().count() > limit {
        let mut cut: String = body.chars().take(limit).collect();
        if let Some(fence_len) = open_fence(&cut) {
            let shortened_limit = limit.saturating_sub(fence_len + 1);
            cut = body.chars().take(shortened_limit).collect();
            if let Some(still_open) = open_fence(&cut)
                && still_open <= fence_len
            {
                cut.push('\n');
                for _ in 0..still_open {
                    cut.push('`');
                }
            }
        }
        cut.push_str(TRUNCATED);
        cut
    } else {
        body
    };
    if !marker.is_empty() {
        out.push('\n');
        out.push_str(marker);
        out.push('\n');
    }
    assert!(out.chars().count() <= BODY_MAX_CHARS);
    out
}

fn open_fence(text: &str) -> Option<usize> {
    let mut open: Option<usize> = None;
    for line in text.split('\n') {
        let ticks = line.bytes().take_while(|byte| *byte == b'`').count();
        if ticks < 3 {
            continue;
        }
        let rest = &line[ticks..];
        match open {
            None if !rest.contains('`') => open = Some(ticks),
            Some(need) if ticks >= need && rest.trim().is_empty() => open = None,
            _ => {},
        }
    }
    open
}

fn evidence(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    let shown = match &finding.evidence {
        crate::finding::Evidence::Test { signal, .. } => test_evidence(signal),
        crate::finding::Evidence::Metric(metric) => metric_evidence(metric),
        crate::finding::Evidence::Logs(logs) => log_evidence(logs, context),
        crate::finding::Evidence::Traces(traces) => trace_evidence(traces),
        crate::finding::Evidence::Alert(alert) => return alert_evidence(alert, context),
        crate::finding::Evidence::Digest(digest) => return digest_body(digest, context),
    };
    context.audience.clean(&shown)
}

fn metric_evidence(metric: &crate::finding::MetricEvidence) -> String {
    let mut out = format!(
        "The value {} breached {} {} for this query:\n\n",
        code(&crate::config::format_value(metric.value)),
        metric.comparison.as_str(),
        code(&crate::config::format_value(metric.threshold)),
    );
    out.push_str(&fenced(&metric.query, metric.language.as_str()));
    out.push_str(&label_list(&metric.labels));
    out
}

fn trace_evidence(traces: &crate::finding::TraceEvidence) -> String {
    let mut out = format!(
        "Trace probe observed {} (threshold {} {}) over {}s:\n\n",
        code(&crate::config::format_value(traces.value)),
        traces.comparison.as_str(),
        code(&crate::config::format_value(traces.threshold)),
        traces.window_seconds,
    );
    if let Some(service) = traces.service.as_deref() {
        out.push_str("- Service: ");
        out.push_str(&code(service));
        out.push('\n');
    }
    if let Some(span_name) = traces.span_name.as_deref() {
        out.push_str("- Span: ");
        out.push_str(&code(span_name));
        out.push('\n');
    }
    if let Some(p95_ms) = traces.p95_ms {
        out.push_str("- p95 duration: ");
        out.push_str(&code(&format!("{p95_ms:.0}ms")));
        out.push('\n');
    }
    if let Some(trace_id) = traces.trace_id.as_deref() {
        out.push_str("- Sample trace ID: ");
        out.push_str(&code(trace_id));
        out.push('\n');
    }
    out.push('\n');
    let lang = if traces.datasource_uid == "tempo" { "traceql" } else { "promql" };
    out.push_str(&fenced(&traces.query, lang));
    out.push_str(&label_list(&traces.labels));
    out
}

fn log_evidence(logs: &crate::finding::LogEvidence, context: Context<'_>) -> String {
    let verdict = match logs.verdict {
        crate::finding::LogVerdict::New => "none in".to_owned(),
        crate::finding::LogVerdict::Spike => {
            format!("{} in", crate::config::format_value(logs.baseline))
        },
    };
    let mut out = format!(
        "{} error lines in the last {} minutes ({verdict} the same window {} hours earlier).\n\n",
        crate::config::format_value(logs.current),
        logs.window_minutes,
        logs.baseline_offset_hours,
    );
    if logs.templates.is_empty() {
        out.push_str("No lines could be sampled.\n");
        return out;
    }
    out.push_str("Top error patterns, from the ");
    out.push_str(&logs.sampled.to_string());
    out.push_str(" most recent lines (numbers, IDs and hashes masked):\n\n");
    let width = logs.templates.iter().map(|entry| entry.count.to_string().len()).max().unwrap_or(1);
    let table: Vec<String> = logs
        .templates
        .iter()
        .map(|entry| format!("{:>width$}x  {}", entry.count, entry.template))
        .collect();
    out.push_str(&fenced(&table.join("\n"), "text"));
    if context.evidence == crate::config::EvidencePolicy::Raw
        && context.audience == Audience::Private
    {
        let examples: Vec<&str> = logs
            .templates
            .iter()
            .map(crate::template::TemplateCount::example)
            .filter(|example| !example.is_empty())
            .collect();
        if !examples.is_empty() {
            out.push_str("\nOne line of each pattern, as logged:\n\n");
            out.push_str(&fenced(&examples.join("\n"), "text"));
        }
    }
    out.push_str("\nLines query:\n\n");
    out.push_str(&fenced(&logs.lines_query, "logql"));
    out
}

fn alert_evidence(alert: &crate::finding::AlertEvidence, context: Context<'_>) -> String {
    let clean = |text: &str| context.audience.clean(text);
    let mut out = format!(
        "Grafana alert {} has been firing since {} ({}).\n\n",
        code(&clean(&alert.alertname)),
        when(alert.starts_at),
        span(context.now - alert.starts_at),
    );
    if let Some(summary) = &alert.summary {
        out.push_str("> ");
        out.push_str(&escape(&clean(&crate::finding::one_line(summary, 1_024))));
        out.push_str("\n\n");
    }
    if let Some(description) = &alert.description {
        out.push_str(&clean(&fenced(description, "text")));
    }
    out.push_str(&clean(&label_list(&alert.labels)));
    out
}

fn label_list(labels: &[(String, String)]) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = labels
        .iter()
        .map(|(key, value)| {
            let shown = crate::finding::one_line(value, LABEL_VALUE_SHOWN_MAX_CHARS);
            format!("- {} = {}", code(key), code(&shown))
        })
        .collect();
    format!("\nLabels:\n\n{}\n", lines.join("\n"))
}

fn links(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    let mut items = match context.audience {
        Audience::Private | Audience::Public => {
            explore_links(&finding.evidence, context.grafana_url, context.now)
        },
        Audience::PublicUnclaimed => Vec::new(),
    };
    items.extend(link_to(finding, context.garimpo_url));
    if items.is_empty() {
        return String::new();
    }
    let lines: Vec<String> =
        items.into_iter().map(|link| format!("- [{}]({})", link.label, link.url)).collect();
    format!("\n#### Look closer\n\n{}\n", lines.join("\n"))
}

pub(crate) fn link_to(
    finding: &crate::finding::Finding,
    garimpo_url: Option<&crate::config::GarimpoUrl>,
) -> Option<Link> {
    let garimpo = garimpo_url?;
    Some(Link {
        label: "Open the finding in garimpo".to_owned(),
        url: format!("{}/inbox/finding/{}", garimpo.as_str(), finding.fingerprint),
    })
}

pub(crate) fn is_safe_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && url.len() <= crate::config::URL_MAX_LEN * 4
        && !url.chars().any(|character| {
            character.is_whitespace()
                || character.is_control()
                || crate::finding::is_invisible(character)
                || "()<>\"'`\\".contains(character)
        })
}

#[must_use]
pub fn explore_url(
    grafana: &crate::config::GrafanaUrl,
    datasource_uid: &str,
    expr: &str,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> String {
    let query = serde_json::json!({
        "refId": "A",
        "expr": expr,
        "datasource": { "uid": datasource_uid },
    });
    explore(grafana, datasource_uid, &query, from, to)
}

#[must_use]
pub fn explore_traces_url(
    grafana: &crate::config::GrafanaUrl,
    datasource_uid: &str,
    traceql: &str,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> String {
    let query = serde_json::json!({
        "refId": "A",
        "queryType": "traceql",
        "query": traceql,
        "datasource": { "type": "tempo", "uid": datasource_uid },
    });
    explore(grafana, datasource_uid, &query, from, to)
}

fn explore(
    grafana: &crate::config::GrafanaUrl,
    datasource_uid: &str,
    query: &serde_json::Value,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> String {
    let millis = |at: time::OffsetDateTime| (at.unix_timestamp_nanos() / 1_000_000).to_string();
    let panes = serde_json::json!({
        "sentinel": {
            "datasource": datasource_uid,
            "queries": [query],
            "range": { "from": millis(from), "to": millis(to) },
        }
    });
    format!(
        "{}/explore?schemaVersion=1&orgId=1&panes={}",
        grafana.as_str(),
        percent_encode(&panes.to_string())
    )
}

#[must_use]
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
            out.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
        }
    }
    out
}

#[must_use]
pub fn code(text: &str) -> String {
    let flat = crate::finding::one_line(text, crate::finding::EVIDENCE_TEXT_MAX_CHARS);
    let fence = "`".repeat(longest_backtick_run(&flat) + 1);
    let pad =
        if flat.starts_with('`') || flat.ends_with('`') || flat.is_empty() { " " } else { "" };
    format!("{fence}{pad}{flat}{pad}{fence}")
}

#[must_use]
pub fn fenced(text: &str, language: &str) -> String {
    let body = crate::finding::bounded_text(text, crate::finding::EVIDENCE_TEXT_MAX_CHARS * 8);
    let fence = "`".repeat((longest_backtick_run(&body) + 1).max(3));
    format!("{fence}{language}\n{}\n{fence}\n", body.trim_end_matches('\n'))
}

fn longest_backtick_run(text: &str) -> usize {
    let mut longest = 0_usize;
    let mut current = 0_usize;
    for character in text.chars() {
        if character == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}

#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for character in text.chars() {
        if "\\`*_{}[]()<>#+-.!|@~&:".contains(character) {
            out.push('\\');
        }
        out.push(character);
    }
    out
}

#[must_use]
pub fn when(at: time::OffsetDateTime) -> String {
    let utc = at.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute()
    )
}

#[must_use]
pub fn span(duration: time::Duration) -> String {
    let minutes = duration.whole_minutes().max(0);
    let (days, hours, rest) = (minutes / (24 * 60), (minutes / 60) % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{rest} min"),
        (0, _) => format!("{hours} h {rest} min"),
        _ => format!("{days} d {hours} h"),
    }
}

fn test_evidence(signal: &crate::finding::TestSignal) -> String {
    match signal {
        crate::finding::TestSignal::Crash {
            commit,
            signature,
            reproducer,
            regression_test,
            ..
        } => {
            format!(
                "Commit {}\n\nCrash signature {}\n\n#### Reproducer\n\n{}\n\
                 #### Regression test\n\n{}",
                code(commit),
                code(signature),
                fenced(reproducer, "sh"),
                fenced(regression_test, "rust")
            )
        },
        crate::finding::TestSignal::Mutants { file, function, survivors, omitted } => {
            let quoted = file.replace('\'', "'\\''");
            let count = survivors.len()
                + usize::try_from(*omitted).unwrap_or_else(|_| unreachable!("u32 fits in usize"));
            let notice = if *omitted == 0 {
                String::new()
            } else {
                format!("\n\n{omitted} replacements omitted from this sample.")
            };
            format!(
                "{count} surviving mutants in {} in {}{notice}\n\n{}\n#### Reproduce\n\n{}",
                code(function),
                code(file),
                fenced(&survivors.join("\n"), "text"),
                fenced(&format!("cargo mutants --file='{quoted}'"), "sh")
            )
        },
        crate::finding::TestSignal::Failures { target, runs } => format!(
            "The last {} runs of {} failed. Newest first\n\n{}",
            runs.len(),
            code(target),
            fenced(&runs.join("\n"), "text")
        ),
        crate::finding::TestSignal::Flaky {
            test,
            check,
            failures,
            attempts,
            commits,
            runs,
            ..
        } => {
            let name = match test {
                Some(test) => format!("Test {} in check {}", code(test), code(check)),
                None => format!("Check {}", code(check)),
            };
            format!(
                "{name} failed {failures} of {attempts} times ({}), on {commits} {}. Newest \
                 failures first:\n\n{}",
                percent(f64::from(*failures) / f64::from((*attempts).max(1))),
                if *commits == 1 { "commit" } else { "commits" },
                fenced(&runs.join("\n"), "text")
            )
        },
    }
}

#[must_use]
pub fn percent(ratio: f64) -> String {
    format!("{:.0}%", ratio * 100.0)
}

pub(crate) fn digest_body(digest: &crate::learn::Digest, context: Context<'_>) -> String {
    let card = &digest.scorecard;
    let total = &card.total;
    let precision = total.precision().map_or_else(
        || "not known yet, because nobody has decided a finding".to_owned(),
        |precision| {
            let (acted, decided) = (total.acted, total.decided());
            format!("{} ({acted} acted on, of {decided} decided)", percent(precision))
        },
    );
    let time_to_action = card.minutes_to_action.map_or_else(
        || "not known yet".to_owned(),
        |minutes| format!("{} (median)", span(time::Duration::minutes(i64::from(minutes)))),
    );
    let fixes = card.fixes;
    let days = crate::learn::WINDOW.whole_days();
    let mut out = format!(
        "What people did with Sentinel's findings in the {days} days up to {}.\n\n| | |\n| --- | \
         --- |\n| **Raised** | {} |\n| **Precision** | {precision} |\n| **Not planned or muted** \
         | {} |\n| **Ignored** | {} |\n| **Not decided yet** | {} |\n| **Time to action** | \
         {time_to_action} |\n| **Fixes** | {} stopped the signal, {} reduced it, {} didn't, {} \
         too early to tell |\n| **Flaky tests** | {} |\n",
        when(card.until),
        total.raised,
        total.dismissed,
        total.ignored,
        total.undecided,
        fixes.gone,
        fixes.reduced,
        fixes.unchanged,
        fixes.too_early,
        digest.flaky_tests,
    );
    let private = context.audience == Audience::Private;
    out.push_str("\n#### Top improvements\n\n");
    if digest.improvements.is_empty() {
        out.push_str("Sentinel has no change to suggest.\n");
    }
    for (index, improvement) in digest.improvements.iter().enumerate() {
        let text = if private {
            escape(&context.audience.clean(&improvement.title))
        } else {
            improvement.label.clone()
        };
        out.push_str(&(index + 1).to_string());
        out.push_str(". ");
        out.push_str(&text);
        out.push('\n');
    }
    if private && !card.probes.is_empty() {
        out.push_str(
            "\n#### By probe\n\n| Probe | Raised | Acted on | Not planned | Ignored | Precision \
             |\n| --- | --- | --- | --- | --- | --- |\n",
        );
        for score in card.probes.iter().take(DIGEST_PROBES_SHOWN) {
            let tallies = &score.tallies;
            let row = format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                table_code(&score.probe.to_string()),
                tallies.raised,
                tallies.acted,
                tallies.dismissed,
                tallies.ignored,
                tallies.precision().map_or_else(|| "-".to_owned(), percent),
            );
            out.push_str(&row);
        }
    }
    if let Some(garimpo) = context.garimpo_url {
        out.push_str("\nAccept or reject the changes in [garimpo](");
        out.push_str(garimpo.as_str());
        out.push_str("/inbox/checks#learning).\n");
    }
    out
}
