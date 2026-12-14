pub const SAMPLED_SUBJECTS_MAX: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub act: bool,
    pub bodies: bool,
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Ledger(crate::sentinel::github::Error),
    Login(crate::sentinel::github::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "writing the report: {error}"),
            Self::Ledger(error) => write!(
                formatter,
                "the ledger could not be read, so nothing can be deduplicated: {error}"
            ),
            Self::Login(error) => write!(
                formatter,
                "the GitHub token's login could not be read (set SENTINEL_GITHUB_LOGIN for an app \
                 token): {error}"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    pub findings: usize,
    pub probe_failures: usize,
    pub action_failures: usize,
    pub model_calls: usize,
    pub model_failures: usize,
    pub model_cap_skips: usize,
    pub tally: sentinel::triage::Tally,
}

impl Outcome {
    #[must_use]
    pub const fn clean(&self) -> bool {
        self.probe_failures == 0 && self.action_failures == 0
    }
}

pub struct Clients<'c> {
    pub grafana: &'c crate::sentinel::grafana::Grafana,
    pub github: &'c crate::sentinel::github::GitHub,
    pub login: Option<&'c str>,
    pub mcp: Option<&'c crate::sentinel::mcp::Mcp>,
    pub model: Option<&'c crate::sentinel::model::Model>,
}

struct Observed {
    findings: Vec<sentinel::finding::Finding>,
    failures: Vec<(String, String)>,
}

async fn observe(
    config: &sentinel::config::Config,
    grafana: &crate::sentinel::grafana::Grafana,
    now: time::OffsetDateTime,
) -> Observed {
    let mut observed = Observed { findings: Vec::new(), failures: Vec::new() };
    for probe in config.metric_probes() {
        match grafana.prometheus_instant(probe.datasource_uid(), probe.promql().as_str(), now).await
        {
            Ok(samples) => observed.findings.extend(sentinel::detect::metric(probe, &samples)),
            Err(error) => observed.failures.push((probe.name().to_string(), error.to_string())),
        }
    }
    for probe in config.log_probes() {
        match observe_logs(probe, grafana, now).await {
            Ok(found) => observed.findings.extend(found),
            Err(error) => observed.failures.push((probe.name().to_string(), error.to_string())),
        }
    }
    if !config.alert_probes().is_empty() {
        match grafana.alerts().await {
            Ok(alerts) => {
                for probe in config.alert_probes() {
                    observed.findings.extend(sentinel::detect::alerts(probe, &alerts, now));
                }
            },
            Err(error) => {
                for probe in config.alert_probes() {
                    observed.failures.push((probe.name().to_string(), error.to_string()));
                }
            },
        }
    }
    observed
}

async fn observe_logs(
    probe: &sentinel::config::LogProbe,
    grafana: &crate::sentinel::grafana::Grafana,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, crate::sentinel::grafana::Error> {
    let uid = probe.datasource_uid();
    let current =
        grafana.loki_instant(uid, &sentinel::detect::log_volume_query(probe, false), now).await?;
    let baseline =
        grafana.loki_instant(uid, &sentinel::detect::log_volume_query(probe, true), now).await?;
    let flags = sentinel::detect::log_flags(probe, &current, &baseline);
    let start = now - time::Duration::minutes(i64::from(probe.window_minutes()));
    let mut findings = Vec::with_capacity(flags.len());
    for (index, flag) in flags.iter().enumerate() {
        let lines = if index < SAMPLED_SUBJECTS_MAX {
            let query = sentinel::detect::log_lines_query(probe, flag.label_value());
            grafana.loki_lines(uid, &query, start, now, probe.sample_lines()).await?
        } else {
            Vec::new()
        };
        findings.push(sentinel::detect::log_finding(probe, flag, &lines));
    }
    Ok(findings)
}

pub async fn sweep(
    config: &sentinel::config::Config,
    clients: &Clients<'_>,
    budget: &mut sentinel::explain::CallBudget,
    now: time::OffsetDateTime,
    options: Options,
    out: &mut impl std::io::Write,
) -> Result<Outcome, Error> {
    budget.clamp_limit(config.policy().max_model_calls_per_day());
    assert!(budget.limit() <= config.policy().max_model_calls_per_day());
    let observed = observe(config, clients.grafana, now).await;
    writeln!(
        out,
        "sentinel: {} probes, {} findings, {} probes failed",
        config.probe_count(),
        observed.findings.len(),
        observed.failures.len()
    )?;
    for (probe, error) in &observed.failures {
        writeln!(out, "  ! probe {probe}: {error}")?;
    }
    let login = match clients.login {
        Some(login) => login.to_owned(),
        None => clients.github.login().await.map_err(Error::Login)?,
    };
    let mut ledger = Vec::new();
    for repo in config.repos() {
        let (entries, skips) = clients.github.ledger(repo, &login).await.map_err(Error::Ledger)?;
        writeln!(
            out,
            "ledger: {repo}: {} sentinel issues by {login} ({} by others and {} unmarked ignored)",
            entries.len(),
            skips.foreign,
            skips.unmarked
        )?;
        ledger.extend(entries);
    }
    let plan = sentinel::triage::plan(&observed.findings, &ledger, config, now);
    let mode = if options.act { "acting" } else { "dry run: pass --act to carry it out" };
    writeln!(
        out,
        "plan ({mode}; {} opened in the last 24 hours of {} allowed):",
        plan.opened_last_day(),
        config.policy().max_opened_per_day()
    )?;
    if clients.model.is_some() {
        writeln!(out, "triage model: {} of {} daily calls used", budget.used(now), budget.limit())?;
    }

    let has_planned_writes = plan.items().iter().any(|item| item.decision.writes());
    let mcp_context = if clients.model.is_some() && has_planned_writes && budget.can_call(now) {
        if let Some(mcp) = clients.mcp {
            let (gathered, warnings) = mcp.gather_context().await;
            for warning in warnings {
                writeln!(out, "  ! mcp: {warning}")?;
            }
            gathered
        } else {
            sentinel::explain::McpContext::default()
        }
    } else {
        sentinel::explain::McpContext::default()
    };

    let allowed_hosts = sentinel::explain::AllowedHosts::from_policy(config.policy());
    let show_bodies = !options.act || options.bodies;
    let mut action_failures = 0_usize;
    let mut model_calls = 0_usize;
    let mut model_failures = 0_usize;
    let mut model_cap_skips = 0_usize;

    for item in plan.items() {
        let planned_write = match classify_decision(&item.decision) {
            ClassifiedDecision::Write(write) => write,
            ClassifiedDecision::NonWrite(non_write) => {
                describe_non_write(item.finding, non_write, out)?;
                continue;
            },
        };

        let mut note: Option<String> = None;
        let explanation = if let Some(model) = clients.model {
            if budget.try_reserve(now) {
                model_calls += 1;
                let packet = sentinel::explain::EvidencePacket::build(
                    item.finding,
                    planned_write.kind(),
                    config.policy().grafana_url(),
                    config.policy().garimpo_url(),
                    now,
                    &mcp_context,
                );
                match model.explain(&packet, &allowed_hosts).await {
                    Ok(explanation) => Some(explanation),
                    Err(error) => {
                        model_failures += 1;
                        note = Some(format!("AI triage unavailable ({error}); using plain body"));
                        None
                    },
                }
            } else {
                model_cap_skips += 1;
                note = Some("model daily cap reached; using plain body".to_owned());
                None
            }
        } else {
            None
        };

        let rendered = render_write(config, item.finding, planned_write, now, explanation.as_ref());
        describe_write(item.finding, &rendered, note.as_deref(), show_bodies, out)?;

        if options.act {
            match carry_out(clients.github, &rendered).await {
                Ok(url) => writeln!(out, "    -> {url}")?,
                Err(error) => {
                    action_failures += 1;
                    writeln!(out, "    ! {error}")?;
                },
            }
        }
    }

    let tally = plan.tally();
    assert!(model_failures <= model_calls);
    let failed_suffix =
        if action_failures > 0 { format!(", {action_failures} failed") } else { String::new() };
    writeln!(
        out,
        "done: {} to open, {} to comment, {} to reopen, {} kept, {} held{failed_suffix}",
        tally.opened, tally.commented, tally.reopened, tally.kept, tally.held,
    )?;
    Ok(Outcome {
        findings: observed.findings.len(),
        probe_failures: observed.failures.len(),
        action_failures,
        model_calls,
        model_failures,
        model_cap_skips,
        tally,
    })
}

fn context(
    config: &sentinel::config::Config,
    evidence: sentinel::config::EvidencePolicy,
    now: time::OffsetDateTime,
) -> sentinel::render::Context<'_> {
    sentinel::render::Context { grafana_url: config.policy().grafana_url(), evidence, now }
}

#[derive(Clone, Copy)]
enum PlannedWrite<'p> {
    Open { route: sentinel::config::ResolvedRoute<'p> },
    Comment { entry: &'p sentinel::ledger::LedgerEntry },
    Reopen { entry: &'p sentinel::ledger::LedgerEntry },
}

impl PlannedWrite<'_> {
    const fn kind(self) -> sentinel::explain::PlannedAction {
        match self {
            Self::Open { .. } => sentinel::explain::PlannedAction::Open,
            Self::Comment { .. } => sentinel::explain::PlannedAction::Comment,
            Self::Reopen { .. } => sentinel::explain::PlannedAction::Reopen,
        }
    }
}

#[derive(Clone, Copy)]
enum NonWrite<'p> {
    Keep { entry: &'p sentinel::ledger::LedgerEntry },
    Held(&'p sentinel::triage::Hold),
}

#[derive(Clone, Copy)]
enum ClassifiedDecision<'p> {
    Write(PlannedWrite<'p>),
    NonWrite(NonWrite<'p>),
}

fn classify_decision<'p>(decision: &'p sentinel::triage::Decision<'p>) -> ClassifiedDecision<'p> {
    match decision {
        sentinel::triage::Decision::Open { route } => {
            ClassifiedDecision::Write(PlannedWrite::Open { route: *route })
        },
        sentinel::triage::Decision::Comment { entry, .. } => {
            ClassifiedDecision::Write(PlannedWrite::Comment { entry })
        },
        sentinel::triage::Decision::Reopen { entry, .. } => {
            ClassifiedDecision::Write(PlannedWrite::Reopen { entry })
        },
        sentinel::triage::Decision::Keep { entry } => {
            ClassifiedDecision::NonWrite(NonWrite::Keep { entry })
        },
        sentinel::triage::Decision::Held(hold) => {
            ClassifiedDecision::NonWrite(NonWrite::Held(hold))
        },
    }
}

enum RenderedWrite<'p> {
    Open { repo: &'p sentinel::config::Repo, draft: sentinel::render::IssueDraft },
    Comment { entry: &'p sentinel::ledger::LedgerEntry, body: String },
    Reopen { entry: &'p sentinel::ledger::LedgerEntry, body: String },
}

fn render_write<'p>(
    config: &sentinel::config::Config,
    finding: &sentinel::finding::Finding,
    action: PlannedWrite<'p>,
    now: time::OffsetDateTime,
    explanation: Option<&sentinel::explain::Explanation>,
) -> RenderedWrite<'p> {
    match action {
        PlannedWrite::Open { route } => {
            let evidence = config.evidence_for_repo(route.repo);
            let draft = sentinel::render::issue_with_explanation(
                finding,
                route,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Open { repo: route.repo, draft }
        },
        PlannedWrite::Comment { entry } => {
            let evidence = config.evidence_for_repo(entry.repo());
            let body = sentinel::render::recurrence_comment_with_explanation(
                finding,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Comment { entry, body }
        },
        PlannedWrite::Reopen { entry } => {
            let evidence = config.evidence_for_repo(entry.repo());
            let body = sentinel::render::regression_comment_with_explanation(
                finding,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Reopen { entry, body }
        },
    }
}

fn describe_non_write(
    finding: &sentinel::finding::Finding,
    non_write: NonWrite<'_>,
    out: &mut impl std::io::Write,
) -> std::io::Result<()> {
    let title = sentinel::render::title(finding);
    let fingerprint = finding.fingerprint();
    let severity = finding.severity();
    match non_write {
        NonWrite::Keep { entry } => {
            writeln!(out, "  keep     {}#{} {title}", entry.repo(), entry.number())
        },
        NonWrite::Held(hold) => {
            writeln!(out, "  hold     [{severity}] {title} ({fingerprint}): {hold}")
        },
    }
}

fn describe_write(
    finding: &sentinel::finding::Finding,
    rendered: &RenderedWrite<'_>,
    note: Option<&str>,
    show_bodies: bool,
    out: &mut impl std::io::Write,
) -> std::io::Result<()> {
    let title = sentinel::render::title(finding);
    let fingerprint = finding.fingerprint();
    let severity = finding.severity();
    match rendered {
        RenderedWrite::Open { repo, draft } => {
            writeln!(out, "  open     {repo} [{severity}] {title} ({fingerprint})")?;
            if let Some(note) = note {
                writeln!(out, "    note: {note}")?;
            }
            if show_bodies {
                writeln!(out, "    labels: {}", draft.labels.join(", "))?;
                for line in draft.body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
        RenderedWrite::Comment { entry, body } => {
            writeln!(out, "  comment  {}#{} [{severity}] {title}", entry.repo(), entry.number())?;
            if let Some(note) = note {
                writeln!(out, "    note: {note}")?;
            }
            if show_bodies {
                for line in body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
        RenderedWrite::Reopen { entry, body } => {
            writeln!(out, "  reopen   {}#{} [{severity}] {title}", entry.repo(), entry.number())?;
            if let Some(note) = note {
                writeln!(out, "    note: {note}")?;
            }
            if show_bodies {
                for line in body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
    }
    Ok(())
}

async fn carry_out(
    github: &crate::sentinel::github::GitHub,
    rendered: &RenderedWrite<'_>,
) -> Result<String, crate::sentinel::github::Error> {
    match rendered {
        RenderedWrite::Open { repo, draft } => Ok(github.open(repo, draft).await?.url),
        RenderedWrite::Comment { entry, body } => {
            Ok(github.comment(entry.repo(), entry.number(), body).await?.url)
        },
        RenderedWrite::Reopen { entry, body } => {
            github.reopen(entry.repo(), entry.number()).await?;
            Ok(github.comment(entry.repo(), entry.number(), body).await?.url)
        },
    }
}
