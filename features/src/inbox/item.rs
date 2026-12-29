#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Finding,
    Insight,
    Suggestion,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Finding, Self::Insight, Self::Suggestion];
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemId {
    Finding(database::types::sentinel::SentinelFingerprint),
    Insight(database::types::InsightId),
    Suggestion(database::types::Uuidv7),
}

impl ItemId {
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Finding(_) => Kind::Finding,
            Self::Insight(_) => Kind::Insight,
            Self::Suggestion(_) => Kind::Suggestion,
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Finding(fingerprint) => fingerprint.as_str().to_owned(),
            Self::Insight(id) => (**id).to_string(),
            Self::Suggestion(public_id) => public_id.to_string(),
        }
    }

    #[must_use]
    pub fn path(&self) -> String {
        let kind = match self.kind() {
            Kind::Finding => "finding",
            Kind::Insight => "insight",
            Kind::Suggestion => "suggestion",
        };
        format!("/inbox/{kind}/{}", self.text())
    }

    #[must_use]
    pub fn parse(kind: Kind, raw: &str) -> Option<Self> {
        match kind {
            Kind::Finding => raw.parse().ok().map(Self::Finding),
            Kind::Insight => raw.parse::<i64>().ok()?.try_into().ok().map(Self::Insight),
            Kind::Suggestion => raw.parse().ok().map(Self::Suggestion),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tray {
    NeedsYou,
    InFlight,
    Snoozed,
    Done,
}

impl Tray {
    pub const ALL: [Self; 4] = [Self::NeedsYou, Self::InFlight, Self::Snoozed, Self::Done];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    GotWorse,
    NotFixed,
    CheckNow,
    CantTell,
    ReadyForReview,
    Suggested,
    Held,
    Reflect,
    Filing,
    Filed,
    InProgress,
    Measuring,
    Verifying,
    Fixed,
    Snoozed,
    Muted,
    Closed,
    Stopped,
    Resolved,
    Dismissed,
}

impl State {
    pub const ALL: [Self; 20] = [
        Self::GotWorse,
        Self::NotFixed,
        Self::CheckNow,
        Self::CantTell,
        Self::ReadyForReview,
        Self::Suggested,
        Self::Held,
        Self::Reflect,
        Self::Filing,
        Self::Filed,
        Self::InProgress,
        Self::Measuring,
        Self::Verifying,
        Self::Fixed,
        Self::Snoozed,
        Self::Muted,
        Self::Closed,
        Self::Stopped,
        Self::Resolved,
        Self::Dismissed,
    ];

    #[must_use]
    pub const fn tray(self) -> Tray {
        match self {
            Self::GotWorse
            | Self::NotFixed
            | Self::CheckNow
            | Self::CantTell
            | Self::ReadyForReview
            | Self::Suggested
            | Self::Held
            | Self::Reflect => Tray::NeedsYou,
            Self::Filing | Self::Filed | Self::InProgress | Self::Measuring | Self::Verifying => {
                Tray::InFlight
            },
            Self::Snoozed => Tray::Snoozed,
            Self::Fixed
            | Self::Muted
            | Self::Closed
            | Self::Stopped
            | Self::Resolved
            | Self::Dismissed => Tray::Done,
        }
    }

    pub(super) const fn order(self) -> u8 {
        match self {
            Self::GotWorse => 0,
            Self::NotFixed => 1,
            Self::ReadyForReview => 2,
            Self::CheckNow => 3,
            Self::CantTell => 4,
            Self::Suggested => 5,
            Self::Held => 6,
            Self::Reflect => 7,
            Self::Filing
            | Self::Filed
            | Self::InProgress
            | Self::Measuring
            | Self::Verifying
            | Self::Fixed
            | Self::Snoozed
            | Self::Muted
            | Self::Closed
            | Self::Stopped
            | Self::Resolved
            | Self::Dismissed => 8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Goal {
    Reliability,
    Delivery,
    Tests,
    Performance,
    Loop { name: String, public_id: database::types::Uuidv7 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub finding: sentinel::finding::Finding,
    pub started_at: time::OffsetDateTime,
    pub active_since: time::OffsetDateTime,
    pub is_now: bool,
    pub filed_in: Option<sentinel::config::Repo>,
}

#[must_use]
pub(super) fn choice_of(
    regrade: &database::queries::inbox::Regrade,
) -> Option<sentinel::grade::Choice> {
    Some(sentinel::grade::Choice {
        grade: from_db(regrade.chosen?),
        ruled_then: from_db(regrade.ruled),
    })
}

pub(super) fn choices_by_item(
    regrades: Vec<database::queries::inbox::Regrade>,
) -> std::collections::BTreeMap<database::queries::inbox::Item, sentinel::grade::Choice> {
    let mut seen = std::collections::BTreeSet::new();
    let mut choices = std::collections::BTreeMap::new();
    for regrade in regrades {
        if seen.insert(regrade.item.clone())
            && let Some(choice) = choice_of(&regrade)
        {
            choices.insert(regrade.item, choice);
        }
    }
    choices
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: ItemId,
    pub title: String,
    pub subject: Option<String>,
    pub probe: Option<String>,
    pub project: Option<String>,
    pub goal: Goal,
    pub state: State,
    pub note: Option<String>,
    pub grade: sentinel::grade::Grade,
    pub reason: String,
    pub ruled: sentinel::grade::Graded,
    pub choice: Option<sentinel::grade::Choice>,
    pub weight: f64,
    pub started_at: time::OffsetDateTime,
    pub raised_at: time::OffsetDateTime,
    pub changed_at: time::OffsetDateTime,
    pub stopped_at: Option<time::OffsetDateTime>,
    pub comebacks: u32,
    pub issue_url: Option<String>,
    pub pull_request_url: Option<String>,
    pub signal: Option<Signal>,
    pub repeats: Option<database::types::sentinel::SentinelFingerprint>,
    pub fix: Option<String>,
}

impl Item {
    #[must_use]
    pub fn problem(&self) -> ItemId {
        let finding = self.repeats.clone().map(ItemId::Finding);
        finding.unwrap_or_else(|| self.id.clone())
    }

    #[must_use]
    pub fn is_started_copy(&self) -> bool {
        self.repeats.is_some() && self.issue_url.is_some() && self.state.tray() != Tray::Done
    }

    pub(crate) fn grade_by(&mut self, ruled: sentinel::grade::Graded) {
        let graded = self.choice.map_or_else(|| ruled.clone(), |choice| choice.apply(&ruled));
        self.grade = graded.grade;
        self.reason = graded.reason;
        self.ruled = ruled;
    }
}

#[must_use]
pub const fn from_db(grade: database::types::inbox::InboxGrade) -> sentinel::grade::Grade {
    match grade {
        database::types::inbox::InboxGrade::Low => sentinel::grade::Grade::Low,
        database::types::inbox::InboxGrade::Medium => sentinel::grade::Grade::Medium,
        database::types::inbox::InboxGrade::High => sentinel::grade::Grade::High,
        database::types::inbox::InboxGrade::Critical => sentinel::grade::Grade::Critical,
    }
}

pub(crate) const fn to_db(grade: sentinel::grade::Grade) -> database::types::inbox::InboxGrade {
    match grade {
        sentinel::grade::Grade::Low => database::types::inbox::InboxGrade::Low,
        sentinel::grade::Grade::Medium => database::types::inbox::InboxGrade::Medium,
        sentinel::grade::Grade::High => database::types::inbox::InboxGrade::High,
        sentinel::grade::Grade::Critical => database::types::inbox::InboxGrade::Critical,
    }
}
