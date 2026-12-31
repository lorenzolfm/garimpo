#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Insight,
}

impl Kind {
    pub const ALL: [Self; 1] = [Self::Insight];
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemId {
    Insight(database::types::InsightId),
}

impl ItemId {
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Insight(_) => Kind::Insight,
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Insight(id) => (**id).to_string(),
        }
    }

    #[must_use]
    pub fn path(&self) -> String {
        let kind = match self.kind() {
            Kind::Insight => "insight",
        };
        format!("/inbox/{kind}/{}", self.text())
    }

    #[must_use]
    pub fn parse(kind: Kind, raw: &str) -> Option<Self> {
        match kind {
            Kind::Insight => raw.parse::<i64>().ok()?.try_into().ok().map(Self::Insight),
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
    Suggested,
    Filed,
    Measuring,
    Verifying,
    Fixed,
    Snoozed,
    Stopped,
    Resolved,
    Dismissed,
}

impl State {
    pub const ALL: [Self; 13] = [
        Self::GotWorse,
        Self::NotFixed,
        Self::CheckNow,
        Self::CantTell,
        Self::Suggested,
        Self::Filed,
        Self::Measuring,
        Self::Verifying,
        Self::Fixed,
        Self::Snoozed,
        Self::Stopped,
        Self::Resolved,
        Self::Dismissed,
    ];

    #[must_use]
    pub const fn tray(self) -> Tray {
        match self {
            Self::GotWorse | Self::NotFixed | Self::CheckNow | Self::CantTell | Self::Suggested => {
                Tray::NeedsYou
            },
            Self::Filed | Self::Measuring | Self::Verifying => Tray::InFlight,
            Self::Snoozed => Tray::Snoozed,
            Self::Fixed | Self::Stopped | Self::Resolved | Self::Dismissed => Tray::Done,
        }
    }

    pub(super) const fn order(self) -> u8 {
        match self {
            Self::GotWorse => 0,
            Self::NotFixed => 1,
            Self::CheckNow => 3,
            Self::CantTell => 4,
            Self::Suggested => 5,
            Self::Filed
            | Self::Measuring
            | Self::Verifying
            | Self::Fixed
            | Self::Snoozed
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
}

#[must_use]
pub(super) fn choice_of(
    regrade: &database::queries::inbox::Regrade,
) -> Option<crate::grade::Choice> {
    Some(crate::grade::Choice {
        grade: from_db(regrade.chosen?),
        ruled_then: from_db(regrade.ruled),
    })
}

pub(super) fn choices_by_item(
    regrades: Vec<database::queries::inbox::Regrade>,
) -> std::collections::BTreeMap<database::queries::inbox::Item, crate::grade::Choice> {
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
    pub project: Option<String>,
    pub goal: Goal,
    pub state: State,
    pub note: Option<String>,
    pub grade: crate::grade::Grade,
    pub reason: String,
    pub ruled: crate::grade::Graded,
    pub choice: Option<crate::grade::Choice>,
    pub weight: f64,
    pub started_at: time::OffsetDateTime,
    pub raised_at: time::OffsetDateTime,
    pub changed_at: time::OffsetDateTime,
    pub issue_url: Option<String>,
    pub pull_request_url: Option<String>,
    pub fix: Option<String>,
}

impl Item {
    #[must_use]
    pub fn stopped_at(&self) -> Option<time::OffsetDateTime> {
        (self.state == State::Stopped).then_some(self.changed_at)
    }

    #[must_use]
    pub fn problem(&self) -> ItemId {
        self.id.clone()
    }

    pub(crate) fn grade_by(&mut self, ruled: crate::grade::Graded) {
        let graded = self.choice.map_or_else(|| ruled.clone(), |choice| choice.apply(&ruled));
        self.grade = graded.grade;
        self.reason = graded.reason;
        self.ruled = ruled;
    }
}

#[must_use]
pub const fn from_db(grade: database::types::inbox::InboxGrade) -> crate::grade::Grade {
    match grade {
        database::types::inbox::InboxGrade::Low => crate::grade::Grade::Low,
        database::types::inbox::InboxGrade::Medium => crate::grade::Grade::Medium,
        database::types::inbox::InboxGrade::High => crate::grade::Grade::High,
        database::types::inbox::InboxGrade::Critical => crate::grade::Grade::Critical,
    }
}

pub(crate) const fn to_db(grade: crate::grade::Grade) -> database::types::inbox::InboxGrade {
    match grade {
        crate::grade::Grade::Low => database::types::inbox::InboxGrade::Low,
        crate::grade::Grade::Medium => database::types::inbox::InboxGrade::Medium,
        crate::grade::Grade::High => database::types::inbox::InboxGrade::High,
        crate::grade::Grade::Critical => database::types::inbox::InboxGrade::Critical,
    }
}
