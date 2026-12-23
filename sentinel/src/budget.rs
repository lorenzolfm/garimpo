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

#[derive(Debug, Clone)]
pub struct Budget {
    limits: Limits,
    total: Used,
    by_repo: std::collections::BTreeMap<String, Used>,
}

impl Budget {
    #[must_use]
    pub fn new(limits: Limits, suggested: &[Suggested], now: time::OffsetDateTime) -> Self {
        let mut budget =
            Self { limits, total: Used::default(), by_repo: std::collections::BTreeMap::new() };
        for made in suggested {
            if made.at <= now - time::Duration::DAY {
                continue;
            }
            let within_hour = made.at > now - time::Duration::HOUR;
            budget.total.add(within_hour);
            budget.by_repo.entry(made.repo.key()).or_default().add(within_hour);
        }
        assert!(budget.total.hour <= budget.total.day);
        budget
    }

    #[must_use]
    pub const fn hour_used(&self) -> u32 {
        self.total.hour
    }

    #[must_use]
    pub const fn day_used(&self) -> u32 {
        self.total.day
    }

    pub fn try_spend(&mut self, repo: &crate::config::Repo) -> Result<(), crate::triage::Hold> {
        let in_repo = self.by_repo.entry(repo.key()).or_default();
        if self.total.day >= self.limits.per_day {
            return Err(crate::triage::Hold::DayBudget);
        }
        if in_repo.day >= self.limits.per_repo_per_day {
            return Err(crate::triage::Hold::RepoDayBudget { repo: repo.to_string() });
        }
        if self.total.hour >= self.limits.per_hour {
            return Err(crate::triage::Hold::HourBudget);
        }
        if in_repo.hour >= self.limits.per_repo_per_hour {
            return Err(crate::triage::Hold::RepoHourBudget { repo: repo.to_string() });
        }
        in_repo.add(true);
        self.total.add(true);
        assert!(self.total.day <= self.limits.per_day);
        assert!(self.total.hour <= self.limits.per_hour);
        Ok(())
    }
}
