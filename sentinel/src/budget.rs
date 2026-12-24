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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Critical,
    Normal,
}

impl Urgency {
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
    const fn add(&mut self, within_hour: bool) {
        self.day = self.day.saturating_add(1);
        if within_hour {
            self.hour = self.hour.saturating_add(1);
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Count {
    total: Used,
    by_repo: std::collections::BTreeMap<String, Used>,
}

impl Count {
    fn add(&mut self, repo: &crate::config::Repo, within_hour: bool) {
        self.total.add(within_hour);
        self.by_repo.entry(repo.key()).or_default().add(within_hour);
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
    critical: Count,
}

impl Budget {
    #[must_use]
    pub fn new(limits: Limits, suggested: &[Suggested], now: time::OffsetDateTime) -> Self {
        let mut budget = Self { limits, all: Count::default(), critical: Count::default() };
        for made in suggested {
            if made.at <= now - time::Duration::DAY {
                continue;
            }
            budget.add(&made.repo, made.urgency, made.at > now - time::Duration::HOUR);
        }
        assert!(budget.all.total.hour <= budget.all.total.day);
        budget
    }

    fn add(&mut self, repo: &crate::config::Repo, urgency: Urgency, within_hour: bool) {
        self.all.add(repo, within_hour);
        match urgency {
            Urgency::Critical => self.critical.add(repo, within_hour),
            Urgency::Normal => {},
        }
        assert!(self.critical.total.day <= self.all.total.day);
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
            Urgency::Normal => &self.all,
        };
        counted.check(self.limits, repo)?;
        self.add(repo, urgency, true);
        assert!(self.critical.total.day <= self.limits.per_day);
        assert!(self.critical.total.hour <= self.limits.per_hour);
        Ok(())
    }
}
