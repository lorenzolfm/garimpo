#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Comparison {
    #[serde(rename = ">")]
    Above,
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = "<")]
    Below,
    #[serde(rename = "<=")]
    AtMost,
}

impl Comparison {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Above => ">",
            Self::AtLeast => ">=",
            Self::Below => "<",
            Self::AtMost => "<=",
        }
    }

    #[must_use]
    pub fn breaches(self, value: f64, threshold: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match self {
            Self::Above => value > threshold,
            Self::AtLeast => value >= threshold,
            Self::Below => value < threshold,
            Self::AtMost => value <= threshold,
        }
    }
}
pub const CHECKS_MAX: usize = 12;
pub const TITLE_MAX_CHARS: usize = 120;
pub const WINDOW_MINUTES_MAX: u32 = 7 * 24 * 60;
pub const WATCH_HOURS_MIN: u32 = 24;
pub const WATCH_HOURS_MAX: u32 = 30 * 24;
const WORSE_SHARE: f64 = 0.25;
const REASON_MAX_CHARS: usize = 600;

const _: () = assert!(WATCH_HOURS_MIN * 60 <= WINDOW_MINUTES_MAX);
const _: () = assert!(WINDOW_MINUTES_MAX <= WATCH_HOURS_MAX * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Problem,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum Place {
    Insight,
    #[serde(rename = "project")]
    RetiredProject,
}

impl Place {
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Insight => "garimpo insights",
            Self::RetiredProject => "retired project check",
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Check {
    pub title: String,
    pub role: Role,
    pub place: Place,
    pub window_minutes: u32,
    pub comparison: Comparison,
    pub threshold: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<f64>,
}

impl Check {
    #[must_use]
    pub fn settles_after_minutes(&self) -> u32 {
        self.window_minutes
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum Deploy {
    Merge,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    #[serde(deserialize_with = "stored_checks")]
    pub checks: Vec<Check>,
    pub watch_hours: u32,
    pub deploy: Deploy,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

fn stored_checks<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<Check>, D::Error> {
    let checks = <Vec<Check> as serde::Deserialize>::deserialize(input)?;
    if !(1..=CHECKS_MAX).contains(&checks.len()) {
        return Err(serde::de::Error::custom("invalid number of fix checks"));
    }
    Ok(checks)
}

impl Plan {
    #[must_use]
    pub fn new(checks: Vec<Check>, deploy: Deploy) -> Self {
        let mut plan = Self { checks, watch_hours: WATCH_HOURS_MIN, deploy, notes: Vec::new() };
        plan.watch_hours = plan.watch_hours_least();
        plan
    }

    #[must_use]
    pub fn watch_hours_least(&self) -> u32 {
        let longest = self.checks.iter().map(Check::settles_after_minutes).max().unwrap_or(0);
        longest.div_ceil(60).clamp(WATCH_HOURS_MIN, WATCH_HOURS_MAX)
    }

    #[must_use]
    pub fn has_a_problem_check(&self) -> bool {
        self.checks.iter().any(|check| check.role == Role::Problem)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    Found(f64),
    Quiet,
    Unreadable(String),
}

impl Reading {
    #[must_use]
    pub const fn value(&self) -> Option<f64> {
        match self {
            Self::Found(value) => Some(*value),
            Self::Quiet | Self::Unreadable(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fixed,
    NotFixed,
    Worse,
    CantTell,
}

impl Verdict {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::NotFixed => "Not fixed",
            Self::Worse => "Worse",
            Self::CantTell => "Can't tell",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Measured<'a> {
    pub check: &'a Check,
    pub at_start: Option<&'a Reading>,
    pub before_deploy: Option<&'a Reading>,
    pub after: Option<&'a Reading>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub verdict: Verdict,
    pub reason: String,
}

const fn is_upward(comparison: Comparison) -> bool {
    match comparison {
        Comparison::Above | Comparison::AtLeast => true,
        Comparison::Below | Comparison::AtMost => false,
    }
}

fn is_further(check: &Check, before: f64, after: f64, share: f64) -> bool {
    let distance = if is_upward(check.comparison) { after - before } else { before - after };
    distance > share * before.abs().max(check.threshold.abs())
}

impl Measured<'_> {
    fn value_at_start(&self) -> Option<f64> {
        self.check.before.or_else(|| self.at_start.and_then(Reading::value))
    }

    #[must_use]
    pub fn verdict(&self) -> Verdict {
        let breaches = |value: f64| self.check.comparison.breaches(value, self.check.threshold);
        let after = match self.after {
            None | Some(Reading::Unreadable(_)) => return Verdict::CantTell,
            Some(Reading::Quiet) => None,
            Some(Reading::Found(value)) => Some(*value),
        };
        match self.check.role {
            Role::Problem => match after.filter(|value| breaches(*value)) {
                None => Verdict::Fixed,
                Some(after) => match self.before_deploy.and_then(Reading::value) {
                    Some(before) if is_further(self.check, before, after, WORSE_SHARE) => {
                        Verdict::Worse
                    },
                    Some(_) | None => Verdict::NotFixed,
                },
            },
        }
    }

    fn sentence(&self) -> String {
        let shown = crate::text::format_value;
        let title = &self.check.title;
        let after = match self.after {
            None => return format!("{title}: nothing was read."),
            Some(Reading::Unreadable(why)) => return format!("{title}: {why}."),
            Some(Reading::Quiet) => return format!("{title}: nothing is reported any more."),
            Some(Reading::Found(after)) => shown(*after),
        };
        match (self.before_deploy, self.value_at_start()) {
            (Some(Reading::Found(before)), _) => {
                format!("{title}: {} just before the merge, {after} now.", shown(*before))
            },
            (Some(Reading::Quiet), _) => {
                format!("{title}: nothing just before the merge, {after} now.")
            },
            (Some(Reading::Unreadable(_)) | None, Some(start)) => {
                format!("{title}: {} at the start, {after} now.", shown(start))
            },
            (Some(Reading::Unreadable(_)) | None, None) => format!("{title}: {after} now."),
        }
    }
}

fn judged(verdict: Verdict, said: &[String]) -> Judged {
    let reason: String = said.join(" ").chars().take(REASON_MAX_CHARS).collect();
    assert_ne!(reason, "");
    Judged { verdict, reason }
}

fn sentences(measured: &[Measured<'_>], verdict: Verdict) -> Vec<String> {
    measured
        .iter()
        .filter(|measured| measured.verdict() == verdict)
        .map(Measured::sentence)
        .collect()
}

#[must_use]
pub fn judge(measured: &[Measured<'_>]) -> Judged {
    let worse = sentences(measured, Verdict::Worse);
    if !worse.is_empty() {
        return judged(Verdict::Worse, &worse);
    }
    let not_fixed = sentences(measured, Verdict::NotFixed);
    if !not_fixed.is_empty() {
        return judged(Verdict::NotFixed, &not_fixed);
    }
    let unread = sentences(measured, Verdict::CantTell);
    if !unread.is_empty() {
        return judged(Verdict::CantTell, &unread);
    }
    let fixed = sentences(measured, Verdict::Fixed);
    if fixed.is_empty() {
        let nothing = "No check says whether the problem is gone.".to_owned();
        return judged(Verdict::CantTell, &[nothing]);
    }
    judged(Verdict::Fixed, &fixed)
}
