#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Limits {
    pub per_hour: u32,
    pub per_day: u32,
    pub per_repo_per_hour: u32,
    pub per_repo_per_day: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggested {
    pub repo: crate::config::Repo,
    pub at: time::OffsetDateTime,
    pub urgency: Urgency,
    pub withdrawn: bool,
}

impl Suggested {
    #[must_use]
    pub fn counts_for_hour(&self, now: time::OffsetDateTime) -> bool {
        self.at > now - time::Duration::HOUR
    }

    #[must_use]
    pub fn counts_for_day(&self, now: time::OffsetDateTime) -> bool {
        !self.withdrawn && self.at > now - time::Duration::DAY
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Critical,
    Normal,
    Stopped,
}

impl Urgency {
    pub const ALL: [Self; 3] = [Self::Critical, Self::Normal, Self::Stopped];

    #[must_use]
    pub const fn of(grade: Option<crate::grade::Grade>) -> Self {
        match grade {
            Some(crate::grade::Grade::Critical) => Self::Critical,
            Some(
                crate::grade::Grade::Low | crate::grade::Grade::Medium | crate::grade::Grade::High,
            )
            | None => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Used {
    hour: u32,
    day: u32,
}

impl Used {
    const fn add(&mut self, taken: Self) {
        self.hour = self.hour.saturating_add(taken.hour);
        self.day = self.day.saturating_add(taken.day);
    }
}

#[derive(Debug, Clone, Default)]
struct Count {
    total: Used,
    by_repo: std::collections::BTreeMap<String, Used>,
}

impl Count {
    fn add(&mut self, repo: &crate::config::Repo, taken: Used) {
        self.total.add(taken);
        self.by_repo.entry(repo.key()).or_default().add(taken);
    }

    fn check(&self, limits: Limits, repo: &crate::config::Repo) -> Result<(), crate::triage::Hold> {
        let in_repo = self.by_repo.get(&repo.key()).copied().unwrap_or_default();
        if self.total.day >= limits.per_day {
            return Err(crate::triage::Hold::DayBudget);
        }
        if in_repo.day >= limits.per_repo_per_day {
            return Err(crate::triage::Hold::RepoDayBudget { repo: repo.to_string() });
        }
        if self.total.hour >= limits.per_hour {
            return Err(crate::triage::Hold::HourBudget);
        }
        if in_repo.hour >= limits.per_repo_per_hour {
            return Err(crate::triage::Hold::RepoHourBudget { repo: repo.to_string() });
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Budget {
    limits: Limits,
    all: Count,
    happening: Count,
    critical: Count,
}

impl Budget {
    #[must_use]
    pub fn new(limits: Limits, suggested: &[Suggested], now: time::OffsetDateTime) -> Self {
        let mut budget = Self {
            limits,
            all: Count::default(),
            happening: Count::default(),
            critical: Count::default(),
        };
        for made in suggested {
            let taken = Used {
                hour: u32::from(made.counts_for_hour(now)),
                day: u32::from(made.counts_for_day(now)),
            };
            budget.add(&made.repo, made.urgency, taken);
        }
        budget
    }

    fn add(&mut self, repo: &crate::config::Repo, urgency: Urgency, taken: Used) {
        self.all.add(repo, taken);
        match urgency {
            Urgency::Critical => {
                self.happening.add(repo, taken);
                self.critical.add(repo, taken);
            },
            Urgency::Normal => self.happening.add(repo, taken),
            Urgency::Stopped => {},
        }
        assert!(self.critical.total.day <= self.happening.total.day);
        assert!(self.happening.total.day <= self.all.total.day);
    }

    #[must_use]
    pub const fn hour_used(&self) -> u32 {
        self.all.total.hour
    }

    #[must_use]
    pub const fn day_used(&self) -> u32 {
        self.all.total.day
    }

    #[must_use]
    pub const fn critical_hour_used(&self) -> u32 {
        self.critical.total.hour
    }

    #[must_use]
    pub const fn critical_day_used(&self) -> u32 {
        self.critical.total.day
    }

    pub fn try_spend(
        &mut self,
        repo: &crate::config::Repo,
        urgency: Urgency,
    ) -> Result<(), crate::triage::Hold> {
        let counted = match urgency {
            Urgency::Critical => &self.critical,
            Urgency::Normal => &self.happening,
            Urgency::Stopped => &self.all,
        };
        counted.check(self.limits, repo)?;
        self.add(repo, urgency, Used { hour: 1, day: 1 });
        assert!(self.critical.total.day <= self.limits.per_day);
        assert!(self.critical.total.hour <= self.limits.per_hour);
        Ok(())
    }
}
