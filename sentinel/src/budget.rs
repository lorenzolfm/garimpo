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
    pub const fn day_used(&self) -> u32 {
        self.all.total.day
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

#[cfg(test)]
mod tests {
    fn now() -> time::OffsetDateTime {
        time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
    }

    fn suggested(repo: &str, at: time::OffsetDateTime) -> super::Suggested {
        let repo = crate::config::Repo::parse(repo).unwrap();
        super::Suggested { repo, at, urgency: super::Urgency::Normal, withdrawn: false }
    }

    fn withdrawn(repo: &str, at: time::OffsetDateTime) -> super::Suggested {
        super::Suggested { withdrawn: true, ..suggested(repo, at) }
    }

    fn critical(repo: &str, at: time::OffsetDateTime) -> super::Suggested {
        super::Suggested { urgency: super::Urgency::Critical, ..suggested(repo, at) }
    }

    #[test]
    fn counters_track_hour_day_and_critical_usage() {
        let second = time::Duration::SECOND;
        let limits =
            super::Limits { per_hour: 3, per_day: 5, per_repo_per_hour: 2, per_repo_per_day: 3 };
        let made = [
            suggested("acme/ops", now() - time::Duration::DAY),
            suggested("Acme/Ops", now() - time::Duration::DAY + second),
            suggested("acme/ops", now() - time::Duration::HOUR),
            suggested("acme/web", now() - time::Duration::HOUR + second),
        ];
        let budget = super::Budget::new(limits, &made, now());
        assert_eq!(budget.all.total.hour, 1);
        assert_eq!(budget.all.total.day, 3);

        let critical_limits =
            super::Limits { per_hour: 2, per_day: 3, per_repo_per_hour: 2, per_repo_per_day: 3 };
        let ops = crate::config::Repo::parse("acme/ops").unwrap();
        let spent = [suggested("acme/ops", now()), suggested("acme/ops", now())];
        let mut budget = super::Budget::new(critical_limits, &spent, now());
        let hour_full = Err(crate::triage::Hold::HourBudget);
        assert_eq!(budget.try_spend(&ops, super::Urgency::Normal), hour_full);
        assert_eq!(budget.try_spend(&ops, super::Urgency::Critical), Ok(()));
        assert_eq!(budget.try_spend(&ops, super::Urgency::Critical), Ok(()));
        assert_eq!(budget.try_spend(&ops, super::Urgency::Critical), hour_full);
        assert_eq!(budget.all.total.hour, 4);
        assert_eq!(budget.critical.total.hour, 2);

        let hour_ago = now() - time::Duration::HOUR;
        let spent = [
            critical("acme/ops", hour_ago),
            critical("acme/ops", hour_ago),
            critical("acme/ops", now() - time::Duration::DAY),
        ];
        let budget = super::Budget::new(critical_limits, &spent, now());
        assert_eq!(budget.all.total.day, 2);
        assert_eq!(budget.critical.total.day, 2);
    }

    #[test]
    fn withdrawn_suggestions_count_toward_hour_but_not_day() {
        let limits =
            super::Limits { per_hour: 2, per_day: 2, per_repo_per_hour: 1, per_repo_per_day: 1 };
        let earlier = now() - time::Duration::hours(2);

        let spent = [withdrawn("acme/ops", earlier), suggested("acme/web", earlier)];
        let budget = super::Budget::new(limits, &spent, now());
        assert_eq!(budget.all.total.hour, 0);
        assert_eq!(budget.all.total.day, 1);

        let comes_and_goes = [withdrawn("acme/ops", now())];
        let budget = super::Budget::new(limits, &comes_and_goes, now());
        assert_eq!(budget.all.total.hour, 1);
        assert_eq!(budget.all.total.day, 0);
    }
}
