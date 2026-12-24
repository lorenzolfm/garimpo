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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub grade: sentinel::grade::Grade,
    pub ruled_then: sentinel::grade::Grade,
}

impl Choice {
    pub(super) fn of(
        regrades: &[database::queries::inbox::Regrade],
        item: &database::queries::inbox::Item,
    ) -> Option<Self> {
        let regrade = regrades.iter().find(|regrade| regrade.item == *item)?;
        Some(Self { grade: from_db(regrade.chosen?), ruled_then: from_db(regrade.ruled) })
    }

    #[must_use]
    pub fn apply(self, ruled: &sentinel::grade::Graded) -> sentinel::grade::Graded {
        let Self { grade, ruled_then } = self;
        if ruled.grade > ruled_then && ruled.grade > grade {
            let reason = format!("{} It got worse after someone graded it {grade}.", ruled.reason);
            sentinel::grade::Graded::new(ruled.grade, reason)
        } else if grade == ruled.grade {
            ruled.clone()
        } else {
            let reason = format!("Someone graded it {grade}. By the rules it's {}.", ruled.grade);
            sentinel::grade::Graded::new(grade, reason)
        }
    }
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
    pub choice: Option<Choice>,
    pub weight: f64,
    pub started_at: time::OffsetDateTime,
    pub raised_at: time::OffsetDateTime,
    pub changed_at: time::OffsetDateTime,
    pub issue_url: Option<String>,
    pub signal: Option<Signal>,
    pub repeats: Option<database::types::sentinel::SentinelFingerprint>,
}

impl Item {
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

pub(super) const fn to_db(grade: sentinel::grade::Grade) -> database::types::inbox::InboxGrade {
    match grade {
        sentinel::grade::Grade::Low => database::types::inbox::InboxGrade::Low,
        sentinel::grade::Grade::Medium => database::types::inbox::InboxGrade::Medium,
        sentinel::grade::Grade::High => database::types::inbox::InboxGrade::High,
        sentinel::grade::Grade::Critical => database::types::inbox::InboxGrade::Critical,
    }
}
