pub const WINDOW: time::Duration = time::Duration::days(28);
pub const IGNORED_AFTER: time::Duration = time::Duration::days(7);
pub const LEFT_AFTER: time::Duration = time::Duration::days(1);
pub const SUMMARISED_AFTER: time::Duration = time::Duration::days(14);
pub const SNOOZE_DAYS: u16 = 30;
pub const ASK_AGAIN_AFTER: time::Duration = time::Duration::days(90);
pub const FIX_DAYS: i64 = 7;
pub const PRECISION_LOW: f64 = 0.3;
pub const DECIDED_MIN: u32 = 5;
pub const DISMISSED_MIN: u32 = 3;
pub const NOT_PLANNED_MIN: u32 = 2;
pub const REGRESSION_GRACE: time::Duration = time::Duration::HOUR;
pub const DIGEST_SUBJECT: &str = "garimpo";
pub const DIGEST_IMPROVEMENTS: usize = 3;
pub const CONSECUTIVE_FAILURES: std::num::NonZeroU16 = std::num::NonZeroU16::new(3).unwrap();

const EXAMPLES_SHOWN: usize = 3;
const SNOOZED_AT_ONCE_MAX: usize = 100;

const _: () = assert!(LEFT_AFTER.whole_days() < IGNORED_AFTER.whole_days());
const _: () = assert!(IGNORED_AFTER.whole_days() < SUMMARISED_AFTER.whole_days());
const _: () = assert!(SUMMARISED_AFTER.whole_days() < WINDOW.whole_days());
const _: () = assert!(DISMISSED_MIN <= DECIDED_MIN);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dial {
    Threshold,
    MinCount,
    MinActiveMinutes,
}

impl Dial {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Threshold => "threshold",
            Self::MinCount => "min_count",
            Self::MinActiveMinutes => "min_active_minutes",
        }
    }

    const fn spoken(self) -> &'static str {
        match self {
            Self::Threshold | Self::MinCount => "limit",
            Self::MinActiveMinutes => "waiting time",
        }
    }

    fn amount(self, value: f64) -> String {
        match self {
            Self::Threshold => crate::config::format_value(value),
            Self::MinCount => crate::problem::words::count(value, "log line", "log lines"),
            Self::MinActiveMinutes => crate::problem::words::count(value, "minute", "minutes"),
        }
    }

    const fn table(self) -> &'static str {
        match self {
            Self::Threshold => "metric_probe",
            Self::MinCount => "log_probe",
            Self::MinActiveMinutes => "alert_probe",
        }
    }

    const fn max(self) -> Option<u32> {
        match self {
            Self::Threshold => None,
            Self::MinCount => Some(crate::config::MIN_COUNT_MAX),
            Self::MinActiveMinutes => Some(crate::config::ACTIVE_MINUTES_MAX),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub dial: Dial,
    pub comparison: crate::config::Comparison,
    pub value: f64,
}

impl Setting {
    #[must_use]
    pub fn moves(&self, change: &Change) -> bool {
        matches!(change, Change::Threshold { dial, from, .. }
            if *dial == self.dial && from.total_cmp(&self.value).is_eq())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ProbeKey {
    pub probe: crate::config::ProbeName,
    pub project: Option<String>,
}

fn spoken(probe: &crate::config::ProbeName) -> String {
    crate::problem::words::capital(&crate::problem::words::spoken(&probe.to_string()))
}

impl ProbeKey {
    #[must_use]
    pub fn spoken(&self) -> String {
        let check = spoken(&self.probe);
        match &self.project {
            Some(project) => format!("“{check}” in {project}"),
            None => format!("“{check}”"),
        }
    }
}

impl std::fmt::Display for ProbeKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.project {
            Some(project) => write!(formatter, "{project}/{}", self.probe),
            None => std::fmt::Display::fmt(&self.probe, formatter),
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    MuteFinding {
        fingerprint: crate::fingerprint::Fingerprint,
    },
    MuteProbe {
        probe: crate::config::ProbeName,
        subject: Option<String>,
    },
    CapSeverity {
        #[serde(flatten)]
        probe: ProbeKey,
        from: crate::finding::Severity,
        to: crate::finding::Severity,
    },
    RaiseSeverity {
        fingerprint: crate::fingerprint::Fingerprint,
        from: crate::finding::Severity,
        to: crate::finding::Severity,
    },
    Threshold {
        probe: crate::config::ProbeName,
        project: Option<String>,
        dial: Dial,
        from: f64,
        to: f64,
    },
    Snooze {
        #[serde(flatten)]
        probe: ProbeKey,
        fingerprints: Vec<crate::fingerprint::Fingerprint>,
        days: u16,
    },
    AddTestProbe {
        name: crate::config::ProbeName,
        project: String,
        consecutive_failures: std::num::NonZeroU16,
    },
}

impl Change {
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::MuteFinding { fingerprint } => format!("mute:{fingerprint}"),
            Self::MuteProbe { probe, subject: None } => format!("mute:{probe}"),
            Self::MuteProbe { probe, subject: Some(subject) } => format!("mute:{probe}:{subject}"),
            Self::CapSeverity { probe, to, .. } => format!("cap:{probe}:{to}"),
            Self::RaiseSeverity { fingerprint, to, .. } => format!("raise:{fingerprint}:{to}"),
            Self::Threshold { probe, project, dial, from, .. } => {
                let probe = ProbeKey { probe: probe.clone(), project: project.clone() };
                format!("{}:{probe}:{from}", dial.as_str())
            },
            Self::Snooze { probe, .. } => format!("snooze:{probe}"),
            Self::AddTestProbe { project, .. } => format!("test-probe:{project}"),
        }
    }

    #[must_use]
    pub fn probe(&self) -> Option<ProbeKey> {
        match self {
            Self::MuteProbe { probe, .. } => Some(ProbeKey { probe: probe.clone(), project: None }),
            Self::CapSeverity { probe, .. } => Some(probe.clone()),
            Self::Threshold { probe, project, .. } => {
                Some(ProbeKey { probe: probe.clone(), project: project.clone() })
            },
            Self::MuteFinding { .. }
            | Self::RaiseSeverity { .. }
            | Self::Snooze { .. }
            | Self::AddTestProbe { .. } => None,
        }
    }

    #[must_use]
    pub const fn lasts(&self) -> bool {
        !matches!(self, Self::Snooze { .. })
    }

    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::MuteFinding { .. } => "Mute a problem that people keep closing as not planned",
            Self::MuteProbe { .. } => "Mute a check that nobody acts on",
            Self::CapSeverity { .. } => "Lower the priority of a check that few people act on",
            Self::RaiseSeverity { .. } => "Raise the priority of a problem that came back",
            Self::Threshold { .. } => "Change the limit of a check that few people act on",
            Self::Snooze { .. } => "Snooze suggestions that nobody acted on",
            Self::AddTestProbe { .. } => "Watch the tests of a project that keep failing",
        }
    }
}

impl std::fmt::Display for Change {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let grade = crate::grade::Grade::of_severity;
        match self {
            Self::MuteFinding { .. } => formatter.write_str(self.label()),
            Self::MuteProbe { probe, subject: None } => {
                write!(formatter, "Mute “{}”", spoken(probe))
            },
            Self::MuteProbe { probe, subject: Some(subject) } => {
                write!(formatter, "Mute “{}” for {subject}", spoken(probe))
            },
            Self::CapSeverity { probe, from, to } => {
                let (from, to) = (grade(*from), grade(*to));
                write!(formatter, "Lower the priority of {} from {from} to {to}", probe.spoken())
            },
            Self::RaiseSeverity { from, to, .. } => {
                let (from, to) = (grade(*from), grade(*to));
                write!(formatter, "{} from {from} to {to}", self.label())
            },
            Self::Threshold { probe, project, dial, from, to } => {
                let probe = ProbeKey { probe: probe.clone(), project: project.clone() };
                let limit = dial.spoken();
                let (from, to) = (dial.amount(*from), dial.amount(*to));
                write!(formatter, "Change the {limit} of {} from {from} to {to}", probe.spoken())
            },
            Self::Snooze { probe, fingerprints, days } => {
                let count = plural(fingerprints.len(), "suggestion", "suggestions");
                write!(formatter, "Snooze {count} from {} for {days} days", probe.spoken())
            },
            Self::AddTestProbe { project, .. } => {
                write!(formatter, "Watch the fuzz and mutation tests of {project}")
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Proposal {
    pub change: Change,
    pub evidence: Vec<String>,
    pub affected: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

impl Proposal {
    #[must_use]
    pub fn title(&self) -> String {
        match (&self.change, &self.about) {
            (Change::MuteFinding { .. }, Some(about)) => format!("Mute “{about}”"),
            (Change::RaiseSeverity { from, to, .. }, Some(about)) => {
                let grade = crate::grade::Grade::of_severity;
                let (from, to) = (grade(*from), grade(*to));
                format!("Raise the priority of “{about}” from {from} to {to}")
            },
            (change, _) => change.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Acted,
    Dismissed,
    Ignored,
    Undecided,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Refused,
    Filed,
    Snoozed,
    Waiting,
    Left,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub fingerprint: crate::fingerprint::Fingerprint,
    pub probe: ProbeKey,
    pub kind: crate::finding::ProbeKind,
    pub subject: crate::finding::Subject,
    pub severity: crate::finding::Severity,
    pub title: String,
    pub observed: Option<f64>,
    pub raised_at: time::OffsetDateTime,
    pub acted_at: Option<time::OffsetDateTime>,
    pub place: Place,
}

impl Record {
    #[must_use]
    pub fn standing(&self, now: time::OffsetDateTime) -> Standing {
        match self.place {
            Place::Refused => Standing::Dismissed,
            Place::Filed => Standing::Acted,
            Place::Snoozed => Standing::Undecided,
            Place::Waiting if now - self.raised_at < IGNORED_AFTER => Standing::Undecided,
            Place::Left if now - self.raised_at < LEFT_AFTER => Standing::Undecided,
            Place::Waiting | Place::Left => Standing::Ignored,
        }
    }

    fn in_window(&self, now: time::OffsetDateTime) -> bool {
        self.raised_at >= now - WINDOW
    }

    fn dropped(&self, now: time::OffsetDateTime) -> bool {
        matches!(self.standing(now), Standing::Dismissed | Standing::Ignored)
    }

    fn minutes_to_action(&self) -> Option<u32> {
        let minutes = (self.acted_at? - self.raised_at).whole_minutes().max(0);
        Some(u32::try_from(minutes).unwrap_or(u32::MAX))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Past {
    pub fingerprint: crate::fingerprint::Fingerprint,
    pub severity: crate::finding::Severity,
    pub title: String,
    pub not_planned: u32,
    pub completed_at: Option<time::OffsetDateTime>,
    pub last_seen: time::OffsetDateTime,
    pub present: bool,
    pub seen_before_fix: u32,
    pub seen_after_fix: u32,
    pub checked: Option<crate::check::Verdict>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixVerdict {
    Gone,
    Reduced,
    Unchanged,
    TooEarly,
    Unknown,
}

impl Past {
    #[must_use]
    pub fn regressed(&self) -> bool {
        self.present
            && self.completed_at.is_some_and(|fixed| self.last_seen > fixed + REGRESSION_GRACE)
    }

    #[must_use]
    pub fn fix(&self, now: time::OffsetDateTime) -> Option<FixVerdict> {
        let fixed = self.completed_at?;
        if now - fixed > WINDOW {
            return None;
        }
        match self.checked {
            Some(crate::check::Verdict::Fixed) => return Some(FixVerdict::Gone),
            Some(crate::check::Verdict::NotFixed | crate::check::Verdict::Worse) => {
                return Some(FixVerdict::Unchanged);
            },
            Some(crate::check::Verdict::CantTell) | None => {},
        }
        let (before, after) = (self.seen_before_fix, self.seen_after_fix);
        Some(if before == 0 {
            FixVerdict::Unknown
        } else if after >= before {
            FixVerdict::Unchanged
        } else if now - fixed < time::Duration::days(FIX_DAYS + 1) {
            FixVerdict::TooEarly
        } else if after == 0 {
            FixVerdict::Gone
        } else if after <= before / 2 {
            FixVerdict::Reduced
        } else {
            FixVerdict::Unchanged
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tallies {
    pub raised: u32,
    pub acted: u32,
    pub dismissed: u32,
    pub ignored: u32,
    pub undecided: u32,
}

impl Tallies {
    fn of<'r>(records: impl Iterator<Item = &'r Record>, now: time::OffsetDateTime) -> Self {
        let mut tallies = Self::default();
        for record in records {
            tallies.raised += 1;
            *match record.standing(now) {
                Standing::Acted => &mut tallies.acted,
                Standing::Dismissed => &mut tallies.dismissed,
                Standing::Ignored => &mut tallies.ignored,
                Standing::Undecided => &mut tallies.undecided,
            } += 1;
        }
        assert_eq!(tallies.raised, tallies.decided() + tallies.undecided);
        tallies
    }

    #[must_use]
    pub const fn decided(&self) -> u32 {
        self.acted + self.dismissed + self.ignored
    }

    #[must_use]
    pub fn precision(&self) -> Option<f64> {
        let decided = self.decided();
        (decided > 0).then(|| f64::from(self.acted) / f64::from(decided))
    }

    #[must_use]
    pub fn noisy(&self) -> bool {
        let imprecise = self.decided() >= DECIDED_MIN
            && self.precision().is_some_and(|precision| precision < PRECISION_LOW);
        imprecise || (self.acted == 0 && self.dismissed >= DISMISSED_MIN)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fixes {
    pub gone: u32,
    pub reduced: u32,
    pub unchanged: u32,
    pub too_early: u32,
    pub unknown: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Regrades {
    pub up: u32,
    pub down: u32,
}

impl Regrades {
    const fn count(&mut self, is_up: bool) {
        if is_up {
            self.up += 1;
        } else {
            self.down += 1;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regrade {
    pub probe: ProbeKey,
    pub kind: crate::finding::ProbeKind,
    pub is_up: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Opinions {
    pub useful: u32,
    pub not_worth_it: u32,
    pub expected: u32,
    pub wrong: u32,
}

impl Opinions {
    fn of<'o>(opinions: impl IntoIterator<Item = &'o Opinion>) -> Self {
        let mut found = Self::default();
        for opinion in opinions {
            *match opinion.view {
                View::Useful => &mut found.useful,
                View::NotWorthIt => &mut found.not_worth_it,
                View::Expected => &mut found.expected,
                View::Wrong => &mut found.wrong,
            } += 1;
        }
        found
    }

    fn told(self) -> Option<String> {
        let told: Vec<_> = [
            (self.not_worth_it, "not worth it"),
            (self.expected, "expected"),
            (self.wrong, "wrong"),
            (self.useful, "useful"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, view)| format!("{count} {view}"))
        .collect();
        (!told.is_empty()).then(|| format!("People called them: {}.", told.join(", ")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Useful,
    NotWorthIt,
    Expected,
    Wrong,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opinion {
    pub probe: ProbeKey,
    pub kind: crate::finding::ProbeKind,
    pub view: View,
    pub at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProbeScore {
    #[serde(flatten)]
    pub probe: ProbeKey,
    pub kind: crate::finding::ProbeKind,
    #[serde(flatten)]
    pub tallies: Tallies,
    pub minutes_to_action: Option<u32>,
    #[serde(default)]
    pub regrades: Regrades,
    #[serde(default)]
    pub opinions: Opinions,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Scorecard {
    #[serde(with = "time::serde::rfc3339")]
    pub since: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub until: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option", default)]
    pub first_raised: Option<time::OffsetDateTime>,
    pub total: Tallies,
    pub minutes_to_action: Option<u32>,
    pub fixes: Fixes,
    pub probes: Vec<ProbeScore>,
    #[serde(default)]
    pub regrades: Regrades,
    #[serde(default)]
    pub opinions: Opinions,
}

fn median(records: &[&Record]) -> Option<u32> {
    let mut minutes: Vec<u32> =
        records.iter().filter_map(|record| record.minutes_to_action()).collect();
    minutes.sort_unstable();
    let middle = minutes.len() / 2;
    let upper = *minutes.get(middle)?;
    let lower = minutes[(minutes.len() - 1) / 2];
    Some(u32::midpoint(lower, upper))
}

fn by_probe<'r>(
    records: impl IntoIterator<Item = &'r Record>,
) -> std::collections::BTreeMap<&'r ProbeKey, Vec<&'r Record>> {
    let mut groups: std::collections::BTreeMap<&ProbeKey, Vec<&Record>> =
        std::collections::BTreeMap::new();
    for record in records {
        groups.entry(&record.probe).or_default().push(record);
    }
    groups
}

impl Scorecard {
    #[must_use]
    pub fn measure(records: &[Record], past: &[Past], now: time::OffsetDateTime) -> Self {
        let mut fixes = Fixes::default();
        for verdict in past.iter().filter_map(|item| item.fix(now)) {
            *match verdict {
                FixVerdict::Gone => &mut fixes.gone,
                FixVerdict::Reduced => &mut fixes.reduced,
                FixVerdict::Unchanged => &mut fixes.unchanged,
                FixVerdict::TooEarly => &mut fixes.too_early,
                FixVerdict::Unknown => &mut fixes.unknown,
            } += 1;
        }
        let records: Vec<&Record> = records.iter().filter(|record| record.in_window(now)).collect();
        let mut probes: Vec<ProbeScore> = by_probe(records.iter().copied())
            .into_iter()
            .map(|(probe, group)| ProbeScore {
                probe: probe.clone(),
                kind: group[0].kind,
                tallies: Tallies::of(group.iter().copied(), now),
                minutes_to_action: median(&group),
                regrades: Regrades::default(),
                opinions: Opinions::default(),
            })
            .collect();
        probes.sort_by(|left, right| {
            (right.tallies.raised.cmp(&left.tallies.raised))
                .then_with(|| left.probe.cmp(&right.probe))
        });
        Self {
            since: now - WINDOW,
            until: now,
            first_raised: records.iter().map(|record| record.raised_at).min(),
            total: Tallies::of(records.iter().copied(), now),
            minutes_to_action: median(&records),
            fixes,
            probes,
            regrades: Regrades::default(),
            opinions: Opinions::default(),
        }
    }

    #[must_use]
    pub fn with_regrades(mut self, regrades: &[Regrade]) -> Self {
        for regrade in regrades {
            self.regrades.count(regrade.is_up);
            self.score_of(&regrade.probe, regrade.kind).regrades.count(regrade.is_up);
        }
        self
    }

    #[must_use]
    pub fn with_opinions(mut self, opinions: &[Opinion]) -> Self {
        self.opinions = Opinions::of(opinions);
        let mut groups: std::collections::BTreeMap<&ProbeKey, Vec<&Opinion>> =
            std::collections::BTreeMap::new();
        for opinion in opinions {
            groups.entry(&opinion.probe).or_default().push(opinion);
        }
        for (probe, group) in groups {
            let kind = group[0].kind;
            self.score_of(probe, kind).opinions = Opinions::of(group);
        }
        self
    }

    fn score_of(&mut self, probe: &ProbeKey, kind: crate::finding::ProbeKind) -> &mut ProbeScore {
        let known = self.probes.iter().position(|score| score.probe == *probe);
        let index = known.unwrap_or_else(|| {
            self.probes.push(ProbeScore {
                probe: probe.clone(),
                kind,
                tallies: Tallies::default(),
                minutes_to_action: None,
                regrades: Regrades::default(),
                opinions: Opinions::default(),
            });
            self.probes.len() - 1
        });
        &mut self.probes[index]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncovered {
    pub project: String,
    pub target: String,
    pub runs: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Lessons {
    pub records: Vec<Record>,
    pub past: Vec<Past>,
    pub settings: std::collections::BTreeMap<ProbeKey, Setting>,
    pub uncovered: Vec<Uncovered>,
    pub changed_at: std::collections::BTreeMap<ProbeKey, time::OffsetDateTime>,
    pub settled: std::collections::BTreeSet<String>,
    pub opinions: Vec<Opinion>,
}

#[must_use]
pub fn propose(lessons: &Lessons, now: time::OffsetDateTime) -> Vec<Proposal> {
    let mut proposals = Vec::new();
    for (probe, group) in by_probe(&lessons.records) {
        let changed_at = lessons.changed_at.get(probe);
        let recent: Vec<&Record> = group
            .iter()
            .copied()
            .filter(|record| record.in_window(now))
            .filter(|record| changed_at.is_none_or(|at| record.raised_at > *at))
            .collect();
        let opinions = Opinions::of(
            lessons
                .opinions
                .iter()
                .filter(|opinion| opinion.probe == *probe)
                .filter(|opinion| changed_at.is_none_or(|at| opinion.at > *at)),
        );
        let quieter = quieten(probe, &recent, opinions, lessons.settings.get(probe), now)
            .filter(|proposal| !lessons.settled.contains(&proposal.change.key()));
        match quieter {
            Some(proposal) => proposals.push(proposal),
            None => proposals.extend(summarise(probe, &group, now)),
        }
    }
    proposals.extend(lessons.past.iter().filter_map(mute_refused));
    proposals.extend(lessons.past.iter().filter_map(raise_regressed));
    proposals.extend(cover(&lessons.uncovered));
    proposals.retain(|proposal| !lessons.settled.contains(&proposal.change.key()));
    proposals.sort_by(|left, right| {
        (right.affected.cmp(&left.affected))
            .then_with(|| left.change.key().cmp(&right.change.key()))
    });
    proposals
}

fn quieten(
    probe: &ProbeKey,
    records: &[&Record],
    opinions: Opinions,
    setting: Option<&Setting>,
    now: time::OffsetDateTime,
) -> Option<Proposal> {
    let tallies = Tallies::of(records.iter().copied(), now);
    if !tallies.noisy() {
        return None;
    }
    let (dropped, others): (Vec<&Record>, Vec<&Record>) =
        records.iter().copied().partition(|record| record.dropped(now));
    let acted: Vec<&Record> =
        others.into_iter().filter(|record| record.standing(now) == Standing::Acted).collect();
    let worst = records.iter().map(|record| record.severity).max()?;
    let (change, reason) = mute_subject(probe, records, &dropped, &acted)
        .or_else(|| move_threshold(probe, setting?, &dropped, &acted))
        .or_else(|| lower_severity(probe, worst))
        .or_else(|| mute_whole_probe(probe))?;
    let mut evidence = vec![format!(
        "In the last {} days {} found {}: {} acted on, {} closed as not planned or muted, {} \
         ignored.",
        WINDOW.whole_days(),
        probe.spoken(),
        if tallies.raised == 1 {
            "1 problem".to_owned()
        } else {
            format!("{} problems", tallies.raised)
        },
        tallies.acted,
        tallies.dismissed,
        tallies.ignored,
    )];
    evidence.extend(opinions.told());
    evidence.push(reason);
    evidence.extend(examples("Nobody acted on", &dropped));
    evidence.extend(examples("Someone acted on", &acted));
    let file_text = file_text(&change, records[0].kind);
    let affected = tallies.dismissed + tallies.ignored;
    Some(Proposal { change, evidence, affected, file_text, about: None })
}

type Remedy = (Change, String);

fn mute_subject(
    probe: &ProbeKey,
    records: &[&Record],
    dropped: &[&Record],
    acted: &[&Record],
) -> Option<Remedy> {
    if probe.project.is_some() {
        return None;
    }
    let mut counts: std::collections::BTreeMap<&crate::finding::Subject, u32> =
        std::collections::BTreeMap::new();
    for record in dropped {
        *counts.entry(&record.subject).or_default() += 1;
    }
    let (subject, count) = counts.into_iter().max_by_key(|(_, count)| *count)?;
    let only_subject = records.iter().all(|record| record.subject == *subject);
    if count < DISMISSED_MIN
        || only_subject
        || acted.iter().any(|record| record.subject == *subject)
        || !crate::config::can_mute_subject(subject)
    {
        return None;
    }
    let change = Change::MuteProbe {
        probe: probe.probe.clone(),
        subject: Some(subject.as_str().to_owned()),
    };
    Some((change, format!("{count} of them were about {subject}, and nobody acted on those.")))
}

fn move_threshold(
    probe: &ProbeKey,
    setting: &Setting,
    dropped: &[&Record],
    acted: &[&Record],
) -> Option<Remedy> {
    let acted_values = acted.iter().map(|record| record.observed).collect::<Option<Vec<f64>>>()?;
    let mut noise: Vec<f64> = dropped.iter().filter_map(|record| record.observed).collect();
    let rises = matches!(
        setting.comparison,
        crate::config::Comparison::Above | crate::config::Comparison::AtLeast
    );
    noise.sort_by(|left, right| if rises { right.total_cmp(left) } else { left.total_cmp(right) });
    let breaches = |value: f64, limit: f64| setting.comparison.breaches(value, limit);
    let to = noise.iter().flat_map(|value| limits_past(*value, setting, rises)).find(|limit| {
        let stricter = if rises { *limit > setting.value } else { *limit < setting.value };
        let allowed = setting.dial.max().is_none_or(|max| *limit <= f64::from(max));
        stricter && allowed && acted_values.iter().all(|value| breaches(*value, *limit))
    })?;
    let silenced = noise.iter().filter(|value| !breaches(**value, to)).count();
    if silenced * 2 < dropped.len() {
        return None;
    }
    let change = Change::Threshold {
        probe: probe.probe.clone(),
        project: probe.project.clone(),
        dial: setting.dial,
        from: setting.value,
        to,
    };
    let kept = acted.len();
    let reason = format!(
        "At {}, {silenced} of the {} problems that nobody acted on go away{}.",
        setting.dial.amount(to),
        dropped.len(),
        if kept == 0 {
            String::new()
        } else {
            format!(", and {} that someone acted on still {}", kept, stays(kept))
        },
    );
    Some((change, reason))
}

const fn stays(count: usize) -> &'static str {
    if count == 1 { "shows" } else { "show" }
}

fn limits_past(value: f64, setting: &Setting, rises: bool) -> Vec<f64> {
    if setting.dial != Dial::Threshold {
        return vec![value.floor() + 1.0];
    }
    let mut limits = vec![round_past(value, rises)];
    if matches!(
        setting.comparison,
        crate::config::Comparison::Above | crate::config::Comparison::Below
    ) {
        limits.push(value);
    }
    limits
}

fn round_past(value: f64, up: bool) -> f64 {
    if value == 0.0 {
        return if up { 0.001 } else { -0.001 };
    }
    let step = 10_f64.powf(value.abs().log10().floor() - 1.0);
    let scaled = value / step;
    let rounded = if up { scaled.floor() + 1.0 } else { scaled.ceil() - 1.0 };
    let text = format!("{:.12}", rounded * step);
    text.parse().unwrap_or(value)
}

fn lower_severity(probe: &ProbeKey, from: crate::finding::Severity) -> Option<Remedy> {
    let to = match from {
        crate::finding::Severity::Critical => crate::finding::Severity::Warning,
        crate::finding::Severity::Warning => crate::finding::Severity::Info,
        crate::finding::Severity::Info => return None,
    };
    let reason = "No limit separates the problems that people acted on from the rest.".to_owned();
    Some((Change::CapSeverity { probe: probe.clone(), from, to }, reason))
}

fn mute_whole_probe(probe: &ProbeKey) -> Option<Remedy> {
    if probe.project.is_some() {
        return None;
    }
    let reason = "Its problems already have the lowest priority.".to_owned();
    Some((Change::MuteProbe { probe: probe.probe.clone(), subject: None }, reason))
}

fn summarise(probe: &ProbeKey, records: &[&Record], now: time::OffsetDateTime) -> Option<Proposal> {
    let mut old: Vec<&Record> = records
        .iter()
        .copied()
        .filter(|record| record.place == Place::Waiting)
        .filter(|record| now - record.raised_at >= SUMMARISED_AFTER)
        .collect();
    old.sort_by_key(|record| (record.raised_at, record.fingerprint));
    old.truncate(SNOOZED_AT_ONCE_MAX);
    let first = old.first()?;
    let mut evidence = vec![format!(
        "{} from {} waited {} days or more. The oldest is from {}.",
        plural(old.len(), "suggestion", "suggestions"),
        probe.spoken(),
        SUMMARISED_AFTER.whole_days(),
        crate::render::when(first.raised_at),
    )];
    evidence.extend(old.iter().map(|record| format!("Waiting: {}", described(record))));
    Some(Proposal {
        affected: u32::try_from(old.len()).unwrap_or(u32::MAX),
        change: Change::Snooze {
            probe: probe.clone(),
            fingerprints: old.iter().map(|record| record.fingerprint).collect(),
            days: SNOOZE_DAYS,
        },
        evidence,
        file_text: None,
        about: None,
    })
}

fn mute_refused(past: &Past) -> Option<Proposal> {
    if past.not_planned < NOT_PLANNED_MIN {
        return None;
    }
    let change = Change::MuteFinding { fingerprint: past.fingerprint };
    let evidence = vec![format!(
        "Its issue was closed as not planned {} times: {}",
        past.not_planned, past.title
    )];
    let file_text = file_text(&change, crate::finding::ProbeKind::Metric);
    let about = Some(past.title.clone());
    Some(Proposal { change, evidence, affected: past.not_planned, file_text, about })
}

fn raise_regressed(past: &Past) -> Option<Proposal> {
    let fixed = past.completed_at.filter(|_| past.regressed())?;
    let to = match past.severity {
        crate::finding::Severity::Info => crate::finding::Severity::Warning,
        crate::finding::Severity::Warning => crate::finding::Severity::Critical,
        crate::finding::Severity::Critical => return None,
    };
    let evidence = vec![
        format!("It came back after a fix: {}", past.title),
        format!(
            "Its issue was closed as completed at {}, and Sentinel saw it again at {}.",
            crate::render::when(fixed),
            crate::render::when(past.last_seen)
        ),
    ];
    let change = Change::RaiseSeverity { fingerprint: past.fingerprint, from: past.severity, to };
    let about = Some(past.title.clone());
    Some(Proposal { change, evidence, affected: 1, file_text: None, about })
}

fn cover(uncovered: &[Uncovered]) -> Vec<Proposal> {
    let mut projects: std::collections::BTreeMap<&str, Vec<&Uncovered>> =
        std::collections::BTreeMap::new();
    for item in uncovered {
        projects.entry(&item.project).or_default().push(item);
    }
    projects
        .into_iter()
        .filter_map(|(project, items)| {
            let full = format!("tests-{project}");
            let short: String = full.chars().take(crate::config::PROBE_NAME_MAX_LEN).collect();
            let change = Change::AddTestProbe {
                name: crate::config::ProbeName::parse(&short).ok()?,
                project: project.to_owned(),
                consecutive_failures: CONSECUTIVE_FAILURES,
            };
            let mut evidence =
                vec![format!("Nothing watches the fuzz and mutation tests of {project}.")];
            for item in &items {
                evidence.push(format!(
                    "{} failed {} times in a row: {}",
                    item.target,
                    item.runs.len(),
                    item.runs.join(", ")
                ));
            }
            let file_text = file_text(&change, crate::finding::ProbeKind::Failures);
            let affected = u32::try_from(items.len()).unwrap_or(u32::MAX);
            Some(Proposal { change, evidence, affected, file_text, about: None })
        })
        .collect()
}

fn file_text(change: &Change, kind: crate::finding::ProbeKind) -> Option<String> {
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    match change {
        Change::MuteFinding { fingerprint } => Some(format!(
            "[[mute]]\nfingerprint = \"{fingerprint}\"\nreason = \"closed as not planned\"\n"
        )),
        Change::MuteProbe { probe, subject } => {
            let subject = subject
                .as_ref()
                .map_or_else(String::new, |subject| format!("subject = {}\n", quoted(subject)));
            Some(format!(
                "[[mute]]\nprobe = \"{probe}\"\n{subject}reason = \"nobody acts on it\"\n"
            ))
        },
        Change::CapSeverity { probe, to, .. } if probe.project.is_none() => {
            let table = match kind {
                crate::finding::ProbeKind::Metric => "metric_probe",
                crate::finding::ProbeKind::Logs => "log_probe",
                _ => return None,
            };
            Some(format!("[[{table}]]\nname = \"{}\"\nseverity = \"{to}\"\n", probe.probe))
        },
        Change::Threshold { probe, project: None, dial, to, .. } => {
            Some(format!("[[{}]]\nname = \"{probe}\"\n{} = {to}\n", dial.table(), dial.as_str()))
        },
        Change::AddTestProbe { name, project, consecutive_failures } => Some(format!(
            "[[test_probe]]\nname = \"{name}\"\nproject = {}\nconsecutive_failures = \
             {consecutive_failures}\n",
            quoted(project)
        )),
        Change::CapSeverity { .. }
        | Change::Threshold { .. }
        | Change::RaiseSeverity { .. }
        | Change::Snooze { .. } => None,
    }
}

fn described(record: &Record) -> String {
    let title = &record.title;
    let subject = record.subject.as_str();
    let named = if crate::problem::mentions(title, subject) {
        title.clone()
    } else {
        format!("{subject}: {title}")
    };
    match record.observed {
        Some(value) => format!("{named} (measured {})", crate::problem::words::number(value)),
        None => named,
    }
}

fn examples(label: &str, records: &[&Record]) -> Vec<String> {
    records
        .iter()
        .take(EXAMPLES_SHOWN)
        .map(|record| format!("{label} {}", described(record)))
        .collect()
}

fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {many}") }
}

pub fn adjust(findings: &mut [crate::finding::Finding], changes: &[Change]) {
    for finding in findings {
        for change in changes {
            if let Change::CapSeverity { probe, to, .. } = change
                && probe.probe == finding.probe
                && probe.project.as_deref() == finding.project_slug()
            {
                finding.severity = finding.severity.min(*to);
            }
        }
        for change in changes {
            if let Change::RaiseSeverity { fingerprint, to, .. } = change
                && *fingerprint == finding.fingerprint
            {
                finding.severity = finding.severity.max(*to);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Improvement {
    pub title: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Digest {
    pub week: String,
    pub scorecard: Scorecard,
    pub flaky_tests: u32,
    pub improvements: Vec<Improvement>,
}

#[must_use]
pub fn digest(
    scorecard: &Scorecard,
    proposals: &[Proposal],
    flaky_tests: u32,
    now: time::OffsetDateTime,
) -> Option<crate::finding::Finding> {
    let today = now.to_offset(time::UtcOffset::UTC);
    let days_into_week = i64::from(today.weekday().number_days_from_monday());
    let this_week = today.replace_time(time::Time::MIDNIGHT) - time::Duration::days(days_into_week);
    if scorecard.first_raised? >= this_week {
        return None;
    }
    let (year, week, _) = (this_week - time::Duration::DAY).to_iso_week_date();
    let week = format!("{year}-W{week:02}");
    let probe = crate::config::ProbeName::weekly_digest();
    let subject = crate::finding::Subject::from_label(Some(DIGEST_SUBJECT));
    let kind = crate::finding::ProbeKind::Digest;
    let identity = [("week".to_owned(), week.clone())];
    let fingerprint = crate::fingerprint::Fingerprint::of(kind, &probe, &subject, &identity);
    let title = format!("Sentinel digest for {week}");
    let improvements = proposals
        .iter()
        .take(DIGEST_IMPROVEMENTS)
        .map(|proposal| Improvement {
            title: proposal.title(),
            label: proposal.change.label().to_owned(),
        })
        .collect();
    let digest = Digest { week, scorecard: scorecard.clone(), flaky_tests, improvements };
    Some(crate::finding::Finding::from_parts(
        fingerprint,
        probe,
        kind,
        subject,
        crate::finding::Severity::Info,
        &title,
        None,
        crate::finding::Evidence::Digest(Box::new(digest)),
    ))
}
