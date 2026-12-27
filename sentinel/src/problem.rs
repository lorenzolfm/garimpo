mod alert;
mod cluster;
mod code;
mod delivery;
pub(crate) mod logs;
mod service;
pub mod words;

mod rated {
    const HIGH: crate::solution::Level = crate::solution::Level::High;
    const MEDIUM: crate::solution::Level = crate::solution::Level::Medium;
    const LOW: crate::solution::Level = crate::solution::Level::Low;

    const fn rated(
        impact: crate::solution::Level,
        scope: crate::solution::Level,
        risk: crate::solution::Level,
    ) -> crate::solution::Ratings {
        crate::solution::Ratings { impact, scope, risk }
    }

    pub(super) const QUICK: crate::solution::Ratings = rated(HIGH, LOW, LOW);
    pub(super) const BOLD: crate::solution::Ratings = rated(HIGH, LOW, MEDIUM);
    pub(super) const LASTING: crate::solution::Ratings = rated(HIGH, MEDIUM, LOW);
    pub(super) const THOROUGH: crate::solution::Ratings = rated(HIGH, MEDIUM, MEDIUM);
    pub(super) const PARTIAL: crate::solution::Ratings = rated(MEDIUM, LOW, LOW);
    pub(super) const NARROW: crate::solution::Ratings = rated(MEDIUM, LOW, MEDIUM);
    pub(super) const LARGE: crate::solution::Ratings = rated(MEDIUM, HIGH, MEDIUM);
    pub(super) const STEADY: crate::solution::Ratings = rated(MEDIUM, MEDIUM, LOW);
    pub(super) const EVEN: crate::solution::Ratings = rated(MEDIUM, MEDIUM, MEDIUM);
    pub(super) const RISKY: crate::solution::Ratings = rated(MEDIUM, MEDIUM, HIGH);
}

pub const TITLE_WORDS_MAX: usize = 12;
pub const FIXES_MAX: usize = crate::solution::SOLUTIONS_MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Restarting,
    ImagePull,
    MissingSetting,
    StuckCreating,
    OutOfMemory,
    NoRoom,
    DiskFull,
    NodePressure,
    NodeMemory,
    OutOfSync,
    Unhealthy,
    DatabaseConnections,
    DatabaseGrowth,
    DatabaseConflicts,
    RequestErrors,
    SiteDown,
    MessagesLost,
    JobsStuck,
    NoWorker,
    JobsLost,
    JobOverrunning,
    QueueWait,
    DeployWaiting,
    DeploySlow,
    DeployFailed,
    NetworkFailures,
    ScheduleFailing,
    WorkerOffline,
    WorkerHeldBack,
    WorkerBehind,
    LogErrors,
    SlowRequests,
    Backup,
    Down,
    Tests,
    Digest,
    Other,
}

impl Kind {
    #[must_use]
    pub const fn plural(self) -> Option<[&'static str; 2]> {
        Some(match self {
            Self::Restarting => ["services", "restarting"],
            Self::ImagePull => ["services", "unable to download their image"],
            Self::MissingSetting => ["services", "missing a secret or setting"],
            Self::StuckCreating => ["services", "stuck before they start"],
            Self::OutOfMemory => ["services", "running out of memory"],
            Self::NoRoom => ["services", "waiting for a node with room"],
            Self::DiskFull => ["machines", "short of disk space"],
            Self::NodePressure => ["machines", "short of space and stopping pods"],
            Self::NodeMemory => ["machines", "short of memory"],
            Self::OutOfSync => ["services", "different from what their repository says"],
            Self::Unhealthy => ["services", "not healthy"],
            Self::DatabaseConnections => ["databases", "short of connections"],
            Self::DatabaseGrowth => ["databases", "growing fast"],
            Self::DatabaseConflicts => ["services", "losing requests to database conflicts"],
            Self::RequestErrors => ["services", "answering with errors"],
            Self::SiteDown => ["sites", "down"],
            Self::JobsStuck => ["projects", "with jobs that no worker takes"],
            Self::JobsLost => ["projects", "with jobs that ended without a result"],
            Self::JobOverrunning => ["projects", "with checks much slower than usual"],
            Self::QueueWait => ["projects", "waiting for a worker"],
            Self::DeployWaiting => ["projects", "waiting in line to deploy"],
            Self::DeploySlow => ["projects", "with slow deploys"],
            Self::DeployFailed => ["projects", "with a failed deploy"],
            Self::ScheduleFailing => ["projects", "with failing scheduled runs"],
            Self::WorkerOffline => ["workers", "offline"],
            Self::WorkerHeldBack => ["workers", "that take no jobs"],
            Self::WorkerBehind => ["workers", "on an old version"],
            Self::LogErrors => ["services", "logging errors"],
            Self::SlowRequests => ["services", "answering slowly"],
            Self::Backup => ["backups", "failed or late"],
            Self::Down => ["services", "down"],
            Self::MessagesLost
            | Self::NoWorker
            | Self::NetworkFailures
            | Self::Tests
            | Self::Digest
            | Self::Other => return None,
        })
    }

    #[must_use]
    pub const fn noun(self) -> Option<&'static str> {
        Some(match self {
            Self::Restarting => "restarts",
            Self::ImagePull => "an image that can't be downloaded",
            Self::MissingSetting => "a missing setting",
            Self::StuckCreating => "stuck pods",
            Self::OutOfMemory | Self::NodeMemory => "memory",
            Self::NoRoom => "pods without room",
            Self::DiskFull | Self::NodePressure => "disk space",
            Self::OutOfSync => "a wrong version",
            Self::Unhealthy => "failing health checks",
            Self::DatabaseConnections => "database connections",
            Self::DatabaseGrowth => "a growing database",
            Self::DatabaseConflicts => "database conflicts",
            Self::RequestErrors => "failing requests",
            Self::SiteDown | Self::Down => "an outage",
            Self::JobsStuck | Self::JobsLost | Self::JobOverrunning | Self::QueueWait => "CI jobs",
            Self::DeployWaiting | Self::DeploySlow | Self::DeployFailed => "deploys",
            Self::WorkerOffline | Self::WorkerHeldBack | Self::WorkerBehind | Self::NoWorker => {
                "the CI worker"
            },
            Self::LogErrors => "errors in the log",
            Self::SlowRequests => "slow requests",
            Self::Backup => "backups",
            Self::MessagesLost
            | Self::NetworkFailures
            | Self::ScheduleFailing
            | Self::Tests
            | Self::Digest
            | Self::Other => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub title: String,
    pub summary: String,
    pub ratings: crate::solution::Ratings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: Kind,
    pub who: String,
    pub title: String,
    pub wrong: String,
    pub said: Option<String>,
    pub matters: Option<String>,
    pub cause: Option<String>,
    pub look: String,
    pub worked: String,
    pub is_passing: bool,
    pub fixes: Vec<Fix>,
}

const MEASURED_AGAIN: &str = "Sentinel measures it again after the deploy and stops reporting it.";

impl Problem {
    fn new(
        kind: Kind,
        who: &str,
        title: impl Into<String>,
        wrong: impl Into<String>,
        matters: impl Into<String>,
    ) -> Self {
        let bare = Self::bare(kind, who, title, wrong);
        Self { matters: Some(matters.into()), ..bare }
    }

    fn bare(kind: Kind, who: &str, title: impl Into<String>, wrong: impl Into<String>) -> Self {
        Self {
            kind,
            who: who.to_owned(),
            title: title.into(),
            wrong: wrong.into(),
            said: None,
            matters: None,
            cause: None,
            look: String::new(),
            worked: MEASURED_AGAIN.to_owned(),
            is_passing: false,
            fixes: Vec::new(),
        }
    }

    fn said(mut self, said: impl Into<String>) -> Self {
        self.said = Some(said.into());
        self
    }

    fn cause(mut self, cause: impl Into<String>) -> Self {
        self.cause = Some(cause.into());
        self
    }

    fn look(mut self, look: impl Into<String>) -> Self {
        self.look = look.into();
        self
    }

    fn passing(mut self, look: impl Into<String>) -> Self {
        self.is_passing = true;
        self.fixes.clear();
        self.look(look)
    }

    fn worked(mut self, worked: impl Into<String>) -> Self {
        self.worked = worked.into();
        self
    }

    fn fix(
        mut self,
        title: impl Into<String>,
        summary: impl Into<String>,
        ratings: crate::solution::Ratings,
    ) -> Self {
        assert!(!self.is_passing, "nothing has to be fixed");
        assert!(self.fixes.len() < FIXES_MAX);
        self.fixes.push(Fix { title: title.into(), summary: summary.into(), ratings });
        self
    }

    #[must_use]
    pub fn what_is_wrong(&self) -> String {
        match &self.said {
            Some(said) => format!("{} {said}", self.wrong),
            None => self.wrong.clone(),
        }
    }

    #[must_use]
    pub fn recommended(&self) -> Option<&Fix> {
        self.fixes.first()
    }

    #[must_use]
    pub fn no_recommendation(&self) -> Option<String> {
        self.fixes.is_empty().then(|| {
            if self.is_passing {
                return format!(
                    "There is nothing to fix in {} if it stays up. Look first at {}",
                    self.who, self.look
                );
            }
            format!("garimpo has no fix for this one. Look first at {}", self.look)
        })
    }
}

struct Facts<'f> {
    finding: &'f crate::finding::Finding,
    query: &'f str,
    labels: &'f [(String, String)],
    value: f64,
    limit: f64,
    restarts: Option<&'f crate::restarts::Restarts>,
}

impl<'f> Facts<'f> {
    const fn of(
        finding: &'f crate::finding::Finding,
        metric: &'f crate::finding::MetricEvidence,
    ) -> Self {
        Self {
            finding,
            query: metric.query.as_str(),
            labels: metric.labels.as_slice(),
            value: metric.value,
            limit: metric.threshold,
            restarts: metric.restarts.as_ref(),
        }
    }

    fn asks(&self, parts: &[&str]) -> bool {
        parts.iter().all(|part| self.query.contains(part))
    }

    fn label(&self, name: &str) -> Option<String> {
        let found = self.labels.iter().find(|(label, _)| label == name)?;
        Some(words::short(&found.1)).filter(|value| !value.is_empty())
    }

    fn subject(&self) -> String {
        words::short(self.finding.subject().as_str())
    }

    fn workload(&self) -> String {
        ["workload", "deployment", "container"]
            .into_iter()
            .find_map(|name| self.label(name))
            .unwrap_or_else(|| self.subject())
    }

    fn window(&self) -> Option<String> {
        words::window(self.query)
    }
}

pub(crate) fn mentions(text: &str, name: &str) -> bool {
    let text = text.to_lowercase();
    text.match_indices(&name.to_lowercase()).any(|(at, found)| {
        let before = text[..at].chars().next_back();
        let after = text[at + found.len()..].chars().next();
        !before.into_iter().chain(after).any(char::is_alphanumeric)
    })
}

fn with_subject(finding: &crate::finding::Finding, title: &str) -> String {
    let subject = words::short(finding.subject().as_str());
    if subject == crate::finding::UNKNOWN_SUBJECT || mentions(title, &subject) {
        words::capital(title)
    } else {
        format!("{subject}: {title}")
    }
}

fn unknown_metric(facts: &Facts<'_>, metric: &crate::finding::MetricEvidence) -> Problem {
    let is_project_probe = metric.project_slug.is_some();
    let what = words::spoken(facts.finding.probe().as_str());
    let title = if is_project_probe || facts.finding.title().is_empty() {
        with_subject(facts.finding, &format!("{what} is past its limit"))
    } else {
        with_subject(facts.finding, facts.finding.title())
    };
    let value = words::number(facts.value);
    let reported = words::reported(metric.comparison, facts.limit);
    if let Some(symptom) = crate::grade::symptom(facts.finding) {
        let mut problem = alert::by_symptom(&facts.workload(), symptom);
        problem.wrong = format!("{} The last value was {value}, and {reported}.", problem.wrong);
        return problem;
    }
    let wrong = format!("The last value of “{what}” was {value}, and {reported}.");
    Problem::bare(Kind::Other, &facts.subject(), title, wrong).look(format!(
        "what changed when it passed {}: a deploy, a setting or the load. The query and the \
         runbook are under Evidence.",
        words::number(facts.limit)
    ))
}

fn digest(finding: &crate::finding::Finding) -> Problem {
    Problem::new(
        Kind::Digest,
        finding.subject().as_str(),
        finding.title(),
        "This is Sentinel's own weekly summary, with the changes that it suggests for itself.",
        "Rules that nobody acts on hide the ones that matter.",
    )
    .look("the suggested changes in the summary.")
    .fix(
        "Decide the changes that Sentinel suggests",
        "Each one names what it saw and what it would change. Accept or refuse them one by one.",
        rated::PARTIAL,
    )
}

#[must_use]
pub fn of(finding: &crate::finding::Finding) -> Problem {
    let mut problem = match finding.evidence() {
        crate::finding::Evidence::Metric(metric) => {
            let facts = Facts::of(finding, metric);
            cluster::of(&facts)
                .or_else(|| delivery::of(&facts))
                .or_else(|| service::of(&facts))
                .unwrap_or_else(|| unknown_metric(&facts, metric))
        },
        crate::finding::Evidence::Logs(logs) => logs::of(finding, logs),
        crate::finding::Evidence::Traces(traces) => service::traces(finding, traces),
        crate::finding::Evidence::Alert(alert) => alert::of(finding, alert),
        crate::finding::Evidence::Test { signal, .. } => code::of(finding, signal),
        crate::finding::Evidence::Digest(_) => digest(finding),
    };
    problem.title = words::fitting(&problem.title, crate::finding::TITLE_MAX_CHARS);
    assert_ne!(problem.title, "");
    assert!(!problem.look.is_empty() || !problem.fixes.is_empty());
    problem
}

#[must_use]
pub fn title(finding: &crate::finding::Finding) -> String {
    of(finding).title
}

pub(crate) fn log_volume(logs: &crate::finding::LogEvidence) -> String {
    logs::volume(logs)
}

pub(crate) fn log_groups(logs: &crate::finding::LogEvidence) -> Vec<logs::Group> {
    logs::groups(logs)
}

#[must_use]
pub fn is_runner_job(name: &str) -> bool {
    name.strip_prefix("gh-jit-").is_some_and(|rest| !rest.is_empty())
}

const fn is_shell_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '/' | ':')
}

#[must_use]
pub fn is_runbook_first(finding: &crate::finding::Finding) -> bool {
    finding.alert().is_some() && finding.runbook().is_some()
}

#[must_use]
pub fn is_settled_by_rules(finding: &crate::finding::Finding) -> bool {
    is_runbook_first(finding) || of(finding).is_passing
}

#[must_use]
pub fn leads_with_its_runbook(finding: &crate::finding::Finding) -> bool {
    if is_runbook_first(finding) {
        return true;
    }
    let problem = of(finding);
    finding.runbook().is_some() && problem.fixes.is_empty() && !problem.is_passing
}

#[must_use]
pub fn runbook(finding: &crate::finding::Finding) -> Option<String> {
    let labels = match finding.evidence() {
        crate::finding::Evidence::Metric(metric) => metric.labels.as_slice(),
        crate::finding::Evidence::Traces(traces) => traces.labels.as_slice(),
        crate::finding::Evidence::Alert(alert) => alert.labels.as_slice(),
        crate::finding::Evidence::Logs(_)
        | crate::finding::Evidence::Test { .. }
        | crate::finding::Evidence::Digest(_) => &[],
    };
    let mut text = finding.runbook()?.to_owned();
    for (label, value) in labels {
        if !value.is_empty() && value.chars().all(is_shell_word) && !value.starts_with('-') {
            text = text.replace(&format!("<{label}>"), value);
        }
    }
    Some(text)
}
