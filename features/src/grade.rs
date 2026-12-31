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
    const fn above(self) -> Self {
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
            Self::Worse => Graded::new(Grade::Critical, "It got worse after its fix was merged."),
        }
    }
}
