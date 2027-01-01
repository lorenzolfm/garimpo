const AFTER_THE_FACT: &str =
    "The plan was made after the fix, so the baseline may already reflect it.";

fn of_insight(insight: &database::queries::insights::Insight) -> crate::check::Plan {
    let baseline = insight.baseline_value.get();
    let days = u32::try_from(insight.reflect_window_days.days()).unwrap_or(1);
    let hours =
        days.saturating_mul(24).clamp(crate::check::WATCH_HOURS_MIN, crate::check::WATCH_HOURS_MAX);
    let check = crate::check::Check {
        title: format!(
            "{} of {}, measured by garimpo",
            insight.target.metric(),
            insight.target.scope()
        )
        .chars()
        .take(crate::check::TITLE_MAX_CHARS)
        .collect(),
        role: crate::check::Role::Problem,
        place: crate::check::Place::Insight,
        window_minutes: (hours * 60).min(crate::check::WINDOW_MINUTES_MAX),
        comparison: crate::check::Comparison::Above,
        threshold: baseline * (1.0 - insight.threshold_ratio.get()),
        before: Some(baseline),
    };
    let mut plan = crate::check::Plan::new(vec![check], crate::check::Deploy::Merge);
    plan.watch_hours = hours;
    plan
}

pub(crate) async fn default_plan(
    connection: &mut database::ReadConnection<'_>,
    item: &database::queries::inbox::Item,
) -> Result<Option<crate::check::Plan>, database::Error> {
    match item {
        database::queries::inbox::Item::Insight(id) => {
            let found =
                database::queries::insights::get_insight_with_project(connection, *id).await?;
            let Some(found) = found else { return Ok(None) };
            Ok(Some(of_insight(&found.insight)))
        },
    }
}

#[must_use]
pub const fn starts(plan: &crate::check::Plan) -> &'static str {
    match &plan.deploy {
        crate::check::Deploy::Merge => "It takes effect when the pull request is merged.",
    }
}

#[must_use]
pub fn digest(plan: &crate::check::Plan) -> String {
    let mut shape = String::new();
    for check in &plan.checks {
        shape.push_str(&check.title);
        shape.push_str("\0\0");
    }
    let digest = <sha2::Sha256 as sha2::Digest>::digest(shape.as_bytes());
    let mut head = [0; 8];
    head.copy_from_slice(&digest[..8]);
    format!("{:016x}", u64::from_be_bytes(head))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub position: usize,
    pub comparison: crate::check::Comparison,
    pub threshold: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    pub digest: String,
    pub watch_hours: Option<u32>,
    pub checks: Vec<Kept>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadPlan {
    Changed,
    NoProblemCheck,
    TooManyChecks,
    BadHours,
    BadCheck(String),
}

impl std::fmt::Display for BadPlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Changed => {
                formatter.write_str("the checks changed since you opened the page: reload it")
            },
            Self::NoProblemCheck => {
                formatter.write_str("keep at least one check that says if the problem is gone")
            },
            Self::TooManyChecks => {
                write!(formatter, "at most {} checks", crate::check::CHECKS_MAX)
            },
            Self::BadHours => write!(
                formatter,
                "watch for {} to {} hours",
                crate::check::WATCH_HOURS_MIN,
                crate::check::WATCH_HOURS_MAX
            ),
            Self::BadCheck(why) => formatter.write_str(why),
        }
    }
}

impl std::error::Error for BadPlan {}

pub(crate) fn edit(
    mut plan: crate::check::Plan,
    edited: &Edited,
) -> Result<crate::check::Plan, BadPlan> {
    if digest(&plan) != edited.digest {
        return Err(BadPlan::Changed);
    }
    if edited.checks.len() > crate::check::CHECKS_MAX {
        return Err(BadPlan::TooManyChecks);
    }
    let mut checks: Vec<crate::check::Check> = Vec::with_capacity(edited.checks.len());
    let mut kept = std::collections::BTreeSet::new();
    for wanted in &edited.checks {
        let Kept { position, comparison, threshold } = wanted;
        let mut check = plan.checks.get(*position).cloned().ok_or(BadPlan::Changed)?;
        if !kept.insert(*position) {
            return Err(BadPlan::Changed);
        }
        if !threshold.is_finite() {
            return Err(BadPlan::BadCheck("the threshold must be finite".into()));
        }
        (check.comparison, check.threshold) = (*comparison, *threshold);
        checks.push(check);
    }
    plan.checks = checks;
    if !plan.has_a_problem_check() {
        return Err(BadPlan::NoProblemCheck);
    }
    let hours = edited.watch_hours.unwrap_or(plan.watch_hours);
    let range = crate::check::WATCH_HOURS_MIN..=crate::check::WATCH_HOURS_MAX;
    if !range.contains(&hours) {
        return Err(BadPlan::BadHours);
    }
    plan.watch_hours = hours.max(plan.watch_hours_least());
    Ok(plan)
}

pub(crate) fn made_late(mut plan: crate::check::Plan) -> crate::check::Plan {
    plan.notes.push(AFTER_THE_FACT.to_owned());
    plan
}
