#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Grade {
    Low,
    Medium,
    High,
    Critical,
}

impl Grade {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Critical];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Critical => "Critical",
        }
    }

    #[must_use]
    pub const fn of_severity(severity: crate::finding::Severity) -> Self {
        match severity {
            crate::finding::Severity::Info => Self::Low,
            crate::finding::Severity::Warning => Self::Medium,
            crate::finding::Severity::Critical => Self::Critical,
        }
    }

    #[must_use]
    pub const fn above(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High | Self::Critical => Self::Critical,
        }
    }
}

impl std::fmt::Display for Grade {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name())
    }
}

pub const SWEEPS_MISSED_MAX: u32 = 2;
pub const SWEEPS_MISSED_TO_STOP: std::num::NonZeroU16 = std::num::NonZeroU16::new(2).unwrap();
pub const RESTARTS_CRITICAL: f64 = 5.0;
pub const CAME_BACK_AFTER: time::Duration = time::Duration::days(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graded {
    pub grade: Grade,
    pub reason: String,
}

impl Graded {
    #[must_use]
    pub fn new(grade: Grade, reason: impl Into<String>) -> Self {
        Self { grade, reason: reason.into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Course {
    pub now: bool,
    pub came_back: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub grade: Grade,
    pub ruled_then: Grade,
}

impl Choice {
    #[must_use]
    pub fn apply(self, ruled: &Graded) -> Graded {
        let Self { grade, ruled_then } = self;
        if ruled.grade > ruled_then && ruled.grade > grade {
            let reason = format!("{} It got worse after someone graded it {grade}.", ruled.reason);
            Graded::new(ruled.grade, reason)
        } else if grade == ruled.grade {
            ruled.clone()
        } else {
            let reason = format!("Someone graded it {grade}. By the rules it's {}.", ruled.grade);
            Graded::new(grade, reason)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedFix {
    NotFixed,
    Worse,
}

impl FailedFix {
    #[must_use]
    pub fn apply(self, ruled: &Graded) -> Graded {
        match self {
            Self::NotFixed => {
                let reason = format!("A fix was tried and didn't work. {}", ruled.reason);
                Graded::new(ruled.grade.above(), reason)
            },
            Self::Worse => Graded::new(Grade::Critical, "It got worse after its fix was deployed."),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Past {
    pub completed_at: Option<time::OffsetDateTime>,
    pub failed_fix: Option<FailedFix>,
    pub choice: Option<Choice>,
}

impl Past {
    #[must_use]
    pub fn came_back(&self, seen_at: time::OffsetDateTime) -> bool {
        self.completed_at.is_some_and(|at| seen_at - at >= CAME_BACK_AFTER)
    }

    #[must_use]
    pub fn grade_now(
        &self,
        seen: &crate::finding::Finding,
        seen_at: time::OffsetDateTime,
    ) -> Grade {
        let course = Course { now: true, came_back: self.came_back(seen_at) };
        let ruled = finding(seen, course);
        let ruled = self.failed_fix.map_or_else(|| ruled.clone(), |failed| failed.apply(&ruled));
        self.choice.map_or(ruled.grade, |choice| choice.apply(&ruled).grade)
    }
}

#[must_use]
pub fn is_now(evidence: &crate::finding::Evidence, absent_sweeps: u32) -> bool {
    let ended = match evidence {
        crate::finding::Evidence::Alert(alert) => alert.ends_at.is_some() && absent_sweeps > 0,
        crate::finding::Evidence::Metric(_)
        | crate::finding::Evidence::Logs(_)
        | crate::finding::Evidence::Traces(_)
        | crate::finding::Evidence::Test { .. }
        | crate::finding::Evidence::Digest(_) => false,
    };
    !ended && absent_sweeps <= SWEEPS_MISSED_MAX
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Symptom {
    Backup,
    CrashLoop,
    Restarts,
    PublicSiteDown,
    OutOfMemory,
    ImagePull,
    CannotStart,
    Storage,
    Down,
    Unhealthy,
}

struct Words(Vec<String>);

impl Words {
    fn of(text: &str) -> Self {
        let characters: Vec<char> = text.chars().collect();
        let mut words = vec![String::new()];
        for (index, found) in characters.iter().enumerate() {
            let previous = index.checked_sub(1).map(|before| characters[before]);
            let next = characters.get(index + 1);
            let starts_word = found.is_uppercase()
                && previous.is_some_and(|before| {
                    before.is_lowercase()
                        || (before.is_uppercase() && next.is_some_and(|after| after.is_lowercase()))
                });
            if starts_word || !found.is_alphanumeric() {
                words.push(String::new());
            }
            if found.is_alphanumeric() {
                let word = words.last_mut().unwrap_or_else(|| unreachable!("never empty"));
                word.extend(found.to_lowercase());
            }
        }
        words.retain(|word| !word.is_empty());
        Self(words)
    }

    fn has(&self, wanted: &[&str]) -> bool {
        self.0.iter().any(|word| wanted.contains(&word.as_str()))
    }

    fn has_phrase(&self, phrase: &[&str]) -> bool {
        assert_ne!(phrase, [""; 0]);
        self.0.windows(phrase.len()).any(|window| window == phrase)
    }
}

struct Traits<'f> {
    names: Words,
    query: &'f str,
    labels: &'f [(String, String)],
    value: Option<f64>,
}

impl<'f> Traits<'f> {
    fn of(finding: &'f crate::finding::Finding) -> Option<Self> {
        let probe = finding.probe().as_str();
        let (names, query, labels, value) = match finding.evidence() {
            crate::finding::Evidence::Metric(metric) => (
                Words::of(probe),
                metric.query.as_str(),
                metric.labels.as_slice(),
                metric.value.is_finite().then_some(metric.value),
            ),
            crate::finding::Evidence::Alert(alert) => {
                (Words::of(&alert.alertname), "", alert.labels.as_slice(), None)
            },
            crate::finding::Evidence::Logs(_) => (Words::of(probe), "", [].as_slice(), None),
            crate::finding::Evidence::Traces(traces) => {
                (Words::of(probe), "", traces.labels.as_slice(), None)
            },
            crate::finding::Evidence::Test { .. } | crate::finding::Evidence::Digest(_) => {
                return None;
            },
        };
        Some(Self { names, query, labels, value })
    }

    fn label(&self, name: &str) -> Option<&'f str> {
        label_in(self.labels, name)
    }

    fn is_production(&self) -> bool {
        let others = ["dev", "test", "staging", "preview", "sandbox"];
        self.label("namespace").is_none_or(|namespace| !Words::of(namespace).has(&others))
    }

    fn symptom(&self) -> Option<Symptom> {
        let names = &self.names;
        let queries = |metric: &str| self.query.contains(metric);
        let is_crash_loop = self.label("reason") == Some("CrashLoopBackOff")
            || names.has(&["crashloop", "crashlooping", "crashloopbackoff"])
            || names.has_phrase(&["crash", "loop"])
            || names.has_phrase(&["crash", "looping"]);
        let is_down = names.has(&["down", "unreachable", "offline", "unavailable", "outage"]);
        let public = ["public", "site", "website", "webpage", "tunnel", "ingress", "https"];
        if names.has(&["backup", "backups"]) {
            Some(Symptom::Backup)
        } else if is_crash_loop {
            Some(Symptom::CrashLoop)
        } else if queries("probe_success") || (is_down && names.has(&public)) {
            Some(Symptom::PublicSiteDown)
        } else if queries("container_oom_events_total") || names.has(&["oom", "oomkilled"]) {
            Some(Symptom::OutOfMemory)
        } else if queries("kube_pod_container_status_restarts_total")
            || names.has(&["restart", "restarts", "restarted", "restarting"])
        {
            Some(Symptom::Restarts)
        } else if names.has_phrase(&["image", "pull"]) {
            Some(Symptom::ImagePull)
        } else if queries("kube_pod_container_status_waiting_reason") {
            Some(Symptom::CannotStart)
        } else if names.has(&["disk", "disks", "storage", "filesystem", "pvc", "eviction"])
            || names.has_phrase(&["persistent", "volume"])
            || names.has_phrase(&["low", "on", "space"])
            || queries("kubelet_volume_stats_")
            || queries("node_filesystem_")
        {
            Some(Symptom::Storage)
        } else if is_down {
            Some(Symptom::Down)
        } else if names.has(&["unhealthy", "degraded", "notready"])
            || names.has_phrase(&["not", "ready"])
            || names.has_phrase(&["not", "healthy"])
        {
            Some(Symptom::Unhealthy)
        } else {
            None
        }
    }
}

fn label_in<'l>(labels: &'l [(String, String)], name: &str) -> Option<&'l str> {
    labels
        .iter()
        .find(|(label, value)| label == name && !value.is_empty())
        .map(|(_, value)| value.as_str())
}

#[must_use]
pub fn label<'f>(finding: &'f crate::finding::Finding, name: &str) -> Option<&'f str> {
    label_in(Traits::of(finding)?.labels, name)
}

#[must_use]
pub fn symptom(finding: &crate::finding::Finding) -> Option<Symptom> {
    Traits::of(finding)?.symptom()
}

#[must_use]
pub fn is_about(finding: &crate::finding::Finding, words: &[&str]) -> bool {
    Traits::of(finding).is_some_and(|traits| traits.names.has(words))
}

fn at_its_worst(course: Course, reason: &str) -> Graded {
    if course.now {
        Graded::new(Grade::Critical, format!("{reason}."))
    } else {
        Graded::new(Grade::High, format!("{reason}. It stopped, but it can start again."))
    }
}

fn serious(course: Course, reason: &str) -> Graded {
    if course.now {
        Graded::new(Grade::High, format!("{reason}, which can become an outage."))
    } else {
        Graded::new(Grade::Medium, format!("{reason}. It stopped."))
    }
}

#[must_use]
pub fn finding(finding: &crate::finding::Finding, course: Course) -> Graded {
    let traits = Traits::of(finding);
    let matters =
        |other: &str| crate::problem::of(finding).matters.unwrap_or_else(|| other.to_owned());
    match finding.kind() {
        crate::finding::ProbeKind::Crash => {
            return Graded::new(Grade::High, "Fuzzing found an input that crashes the code.");
        },
        crate::finding::ProbeKind::Flaky => {
            return Graded::new(Grade::Medium, "A test passes and fails on the same code.");
        },
        crate::finding::ProbeKind::Failures => {
            return Graded::new(Grade::Medium, "The same target keeps failing.");
        },
        crate::finding::ProbeKind::Mutants => {
            return Graded::new(Grade::Low, "Tests miss some changes to this code.");
        },
        crate::finding::ProbeKind::Digest => {
            return Graded::new(Grade::Low, "It's the weekly summary.");
        },
        crate::finding::ProbeKind::Metric
        | crate::finding::ProbeKind::Logs
        | crate::finding::ProbeKind::Alert
        | crate::finding::ProbeKind::Traces => {},
    }
    if finding.severity() == crate::finding::Severity::Info {
        return Graded::new(Grade::Low, "It's for information, and nothing is broken.");
    }
    let found = traits.as_ref().and_then(Traits::symptom);
    let restarts = traits.as_ref().and_then(|traits| traits.value).unwrap_or(0.0).round();
    if traits.as_ref().is_some_and(Traits::is_production) {
        match found {
            Some(Symptom::Backup) => {
                return at_its_worst(course, "A backup failed or is late, so data is at risk");
            },
            Some(Symptom::CrashLoop) => {
                return at_its_worst(course, "A production container is in a crash loop");
            },
            Some(Symptom::Restarts) if restarts >= RESTARTS_CRITICAL => {
                let reason = format!("A production container restarted {restarts:.0} times");
                return at_its_worst(course, &reason);
            },
            Some(Symptom::PublicSiteDown) => {
                return at_its_worst(course, "A public site is down");
            },
            Some(
                Symptom::Restarts
                | Symptom::OutOfMemory
                | Symptom::ImagePull
                | Symptom::CannotStart
                | Symptom::Storage
                | Symptom::Down
                | Symptom::Unhealthy,
            )
            | None => {},
        }
    }
    if finding.severity() == crate::finding::Severity::Critical {
        let reason = matters("It was set up as critical");
        return at_its_worst(course, reason.trim_end_matches('.'));
    }
    if course.came_back {
        return Graded::new(Grade::High, "It came back after its issue was closed as completed.");
    }
    match found {
        Some(Symptom::CrashLoop) => serious(course, "A container is in a crash loop"),
        Some(Symptom::Restarts) => serious(course, "A container is restarting"),
        Some(Symptom::OutOfMemory) => serious(course, "A container ran out of memory"),
        Some(Symptom::ImagePull | Symptom::CannotStart) => {
            serious(course, "A container can't start")
        },
        Some(Symptom::Storage) => serious(course, "A disk is running low"),
        Some(Symptom::PublicSiteDown | Symptom::Down) => serious(course, "Something is down"),
        Some(Symptom::Unhealthy) => serious(course, "Something isn't ready or healthy"),
        Some(Symptom::Backup) | None => {
            Graded::new(Grade::Medium, matters("Nothing says that it is urgent."))
        },
    }
}
