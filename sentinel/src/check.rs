pub const CHECKS_MAX: usize = 12;
pub const PROPOSALS_MAX: usize = 3;
pub const TITLE_MAX_CHARS: usize = 120;
pub const WINDOW_MINUTES_MAX: u32 = 7 * 24 * 60;
pub const WATCH_HOURS_MIN: u32 = 24;
pub const WATCH_HOURS_MAX: u32 = 30 * 24;
pub const LEDGER_LAG_MINUTES: u32 = 75;
pub const USE_LINES_PER_HOUR_MAX: u16 = 100;

const STALE_MINUTES: u32 = 5;

const WORSE_SHARE: f64 = 0.25;
const GUARD_WORSE_SHARE: f64 = 1.0;
const TRAFFIC_SHARE: f64 = 0.5;
const REASON_MAX_CHARS: usize = 600;

const _: () = assert!(PROPOSALS_MAX < CHECKS_MAX);
const _: () = assert!(WATCH_HOURS_MIN * 60 <= WINDOW_MINUTES_MAX);
const _: () = assert!(WINDOW_MINUTES_MAX <= WATCH_HOURS_MAX * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Promql,
    Logql,
    Traceql,
}

impl From<crate::config::QueryLanguage> for Language {
    fn from(language: crate::config::QueryLanguage) -> Self {
        match language {
            crate::config::QueryLanguage::Promql => Self::Promql,
            crate::config::QueryLanguage::Logql => Self::Logql,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Problem,
    Guard,
    Traffic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Metrics,
    Logs,
    Database,
}

impl Source {
    pub const ALL: [Self; 3] = [Self::Metrics, Self::Logs, Self::Database];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Metrics => "metrics",
            Self::Logs => "logs",
            Self::Database => "database",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cited {
    pub feed_public_id: Option<String>,
    pub kind: String,
    pub measure: String,
    pub series: Option<String>,
    pub step_seconds: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum Place {
    Sentinel { datasource_uid: String, language: Language },
    Connected { datasource_uid: String, language: Language },
    Project { source: Source },
    Cited(Cited),
    Ledger,
    Runs,
    Insight,
}

impl Place {
    #[must_use]
    pub fn label(&self) -> &str {
        let of = |language: &Language| match language {
            Language::Promql => "metrics",
            Language::Logql => "logs",
            Language::Traceql => "traces",
        };
        match self {
            Self::Sentinel { language, .. } | Self::Connected { language, .. } => of(language),
            Self::Project { source } => source.label(),
            Self::Cited(cited) => &cited.kind,
            Self::Ledger => "Sentinel",
            Self::Runs => "garimpo runs",
            Self::Insight => "garimpo insights",
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Check {
    pub title: String,
    pub role: Role,
    pub place: Place,
    pub query: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<(String, String)>,
    pub window_minutes: u32,
    pub comparison: crate::config::Comparison,
    pub threshold: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<f64>,
}

impl Check {
    #[must_use]
    pub fn settles_after_minutes(&self) -> u32 {
        let lag = match self.place {
            Place::Ledger => LEDGER_LAG_MINUTES,
            Place::Cited(_) => {
                let lookback = crate::scope::promql_lookback(&self.query).unwrap_or_default();
                let minutes = u32::try_from(lookback.as_secs().div_ceil(60)).unwrap_or(u32::MAX);
                minutes.saturating_add(STALE_MINUTES)
            },
            Place::Sentinel { .. }
            | Place::Connected { .. }
            | Place::Project { .. }
            | Place::Runs
            | Place::Insight => 0,
        };
        self.window_minutes.saturating_add(lag)
    }

    #[must_use]
    pub fn is_use_of_logs(&self) -> bool {
        self.role == Role::Traffic && self.place == Place::Project { source: Source::Logs }
    }

    fn use_max(&self) -> f64 {
        if self.is_use_of_logs() {
            f64::from(self.window_minutes.div_ceil(60)) * f64::from(USE_LINES_PER_HOUR_MAX)
        } else {
            f64::INFINITY
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Proposal {
    pub title: String,
    pub source: Source,
    pub query: String,
    pub comparison: crate::config::Comparison,
    pub threshold: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum Deploy {
    Cluster { service: Option<String> },
    Merge,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    pub checks: Vec<Check>,
    pub watch_hours: u32,
    pub deploy: Deploy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Plan {
    #[must_use]
    pub fn new(checks: Vec<Check>, deploy: Deploy) -> Self {
        let mut plan =
            Self { checks, watch_hours: WATCH_HOURS_MIN, deploy, scope: None, notes: Vec::new() };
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadCheck {
    NoTitle,
    LongTitle,
    NoQuery,
    LongQuery,
    BadThreshold,
}

impl std::fmt::Display for BadCheck {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoTitle => formatter.write_str("a check needs a title"),
            Self::LongTitle => {
                write!(formatter, "the title of a check has over {TITLE_MAX_CHARS} characters")
            },
            Self::NoQuery => formatter.write_str("a check needs a query"),
            Self::LongQuery => {
                write!(
                    formatter,
                    "the query of a check is over {} bytes",
                    crate::scope::QUERY_BYTES_MAX
                )
            },
            Self::BadThreshold => formatter.write_str("the limit of a check must be a number"),
        }
    }
}

impl std::error::Error for BadCheck {}

impl Proposal {
    pub fn checked(&self) -> Result<Self, BadCheck> {
        let title = crate::finding::one_line(&self.title, TITLE_MAX_CHARS + 1);
        if title.is_empty() {
            return Err(BadCheck::NoTitle);
        }
        if title.chars().count() > TITLE_MAX_CHARS {
            return Err(BadCheck::LongTitle);
        }
        let query = self.query.trim();
        if query.is_empty() && self.source != Source::Logs {
            return Err(BadCheck::NoQuery);
        }
        if query.len() > crate::scope::QUERY_BYTES_MAX {
            return Err(BadCheck::LongQuery);
        }
        if !self.threshold.is_finite() {
            return Err(BadCheck::BadThreshold);
        }
        Ok(Self { title, query: query.to_owned(), ..self.clone() })
    }

    #[must_use]
    pub fn into_check(self, window_minutes: u32) -> Check {
        Check {
            title: self.title,
            role: Role::Problem,
            place: Place::Project { source: self.source },
            query: self.query,
            labels: Vec::new(),
            window_minutes,
            comparison: self.comparison,
            threshold: self.threshold,
            before: None,
        }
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

const fn is_upward(comparison: crate::config::Comparison) -> bool {
    match comparison {
        crate::config::Comparison::Above | crate::config::Comparison::AtLeast => true,
        crate::config::Comparison::Below | crate::config::Comparison::AtMost => false,
    }
}

#[must_use]
pub fn worst(
    comparison: crate::config::Comparison,
    values: impl IntoIterator<Item = f64>,
) -> Option<f64> {
    let worse = |left: f64, right: f64| {
        if is_upward(comparison) { left.max(right) } else { left.min(right) }
    };
    values.into_iter().filter(|value| value.is_finite()).reduce(worse)
}

fn is_further(check: &Check, before: f64, after: f64, share: f64) -> bool {
    let distance = if is_upward(check.comparison) { after - before } else { before - after };
    distance > share * before.abs().max(check.threshold.abs())
}

impl Measured<'_> {
    fn value_at_start(&self) -> Option<f64> {
        self.check.before.or_else(|| self.at_start.and_then(Reading::value))
    }

    fn usual(&self) -> Option<f64> {
        let usual = match self.before_deploy {
            Some(Reading::Found(value)) => Some(*value),
            Some(Reading::Quiet) => Some(0.0),
            Some(Reading::Unreadable(_)) | None => self.value_at_start(),
        };
        usual.map(|usual| usual.min(self.check.use_max()))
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
            Role::Guard => match after.filter(|value| breaches(*value)) {
                None => Verdict::Fixed,
                Some(after) => match self.before_deploy {
                    Some(Reading::Found(before)) => {
                        let is_worse = !breaches(*before)
                            || is_further(self.check, *before, after, GUARD_WORSE_SHARE);
                        if is_worse { Verdict::Worse } else { Verdict::Fixed }
                    },
                    Some(Reading::Quiet) => Verdict::Worse,
                    Some(Reading::Unreadable(_)) | None => Verdict::CantTell,
                },
            },
            Role::Traffic => {
                let seen = after.unwrap_or(0.0);
                let is_enough = !breaches(seen)
                    && self.usual().is_none_or(|usual| seen >= usual * TRAFFIC_SHARE);
                if is_enough { Verdict::Fixed } else { Verdict::CantTell }
            },
        }
    }

    fn sentence(&self) -> String {
        let shown = crate::config::format_value;
        let title = &self.check.title;
        let after = match self.after {
            None => return format!("{title}: nothing was read."),
            Some(Reading::Unreadable(why)) => return format!("{title}: {why}."),
            Some(Reading::Quiet) => return format!("{title}: nothing is reported any more."),
            Some(Reading::Found(after)) => shown(*after),
        };
        match (self.before_deploy, self.value_at_start()) {
            (Some(Reading::Found(before)), _) => {
                format!("{title}: {} just before the deploy, {after} now.", shown(*before))
            },
            (Some(Reading::Quiet), _) => {
                format!("{title}: nothing just before the deploy, {after} now.")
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

fn sentences(
    measured: &[Measured<'_>],
    verdict: Verdict,
    is_wanted: impl Fn(Role) -> bool,
) -> Vec<String> {
    measured
        .iter()
        .filter(|measured| is_wanted(measured.check.role) && measured.verdict() == verdict)
        .map(Measured::sentence)
        .collect()
}

#[must_use]
pub fn judge_early(measured: &[Measured<'_>]) -> Option<Judged> {
    let broken = sentences(measured, Verdict::Worse, |role| role == Role::Guard);
    (!broken.is_empty()).then(|| judged(Verdict::Worse, &broken))
}

#[must_use]
pub fn judge(measured: &[Measured<'_>]) -> Judged {
    let worse = sentences(measured, Verdict::Worse, |_| true);
    if !worse.is_empty() {
        return judged(Verdict::Worse, &worse);
    }
    let not_fixed = sentences(measured, Verdict::NotFixed, |_| true);
    if !not_fixed.is_empty() {
        return judged(Verdict::NotFixed, &not_fixed);
    }
    let unread: Vec<String> = measured
        .iter()
        .filter(|measured| measured.verdict() == Verdict::CantTell)
        .map(|measured| {
            let is_quiet = measured.check.role == Role::Traffic
                && !matches!(measured.after, None | Some(Reading::Unreadable(_)));
            let sentence = measured.sentence();
            if is_quiet {
                format!("Too little happened to prove a fix. {sentence}")
            } else {
                sentence
            }
        })
        .collect();
    if !unread.is_empty() {
        return judged(Verdict::CantTell, &unread);
    }
    let fixed = sentences(measured, Verdict::Fixed, |role| role == Role::Problem);
    if fixed.is_empty() {
        let nothing = "No check says whether the problem is gone.".to_owned();
        return judged(Verdict::CantTell, &[nothing]);
    }
    judged(Verdict::Fixed, &fixed)
}

#[cfg(test)]
mod tests {
    fn check(role: super::Role, comparison: crate::config::Comparison) -> super::Check {
        super::Check {
            title: "Queue length".to_owned(),
            role,
            place: super::Place::Ledger,
            query: String::new(),
            labels: Vec::new(),
            window_minutes: 60,
            comparison,
            threshold: 10.0,
            before: None,
        }
    }

    fn verdict(
        role: super::Role,
        before_deploy: Option<&super::Reading>,
        after: Option<&super::Reading>,
    ) -> super::Verdict {
        let check = check(role, crate::config::Comparison::Above);
        super::Measured { check: &check, at_start: None, before_deploy, after }.verdict()
    }

    const fn found(value: f64) -> super::Reading {
        super::Reading::Found(value)
    }

    #[test]
    fn a_problem_is_fixed_not_fixed_or_worse_by_its_limit_and_its_value_before_the_deploy() {
        let problem = super::Role::Problem;
        let before = found(40.0);
        for (after, expected) in [
            (found(10.0), super::Verdict::Fixed),
            (super::Reading::Quiet, super::Verdict::Fixed),
            (found(11.0), super::Verdict::NotFixed),
            (found(50.0), super::Verdict::NotFixed),
            (found(50.1), super::Verdict::Worse),
        ] {
            assert_eq!(verdict(problem, Some(&before), Some(&after)), expected, "{after:?}");
        }
        assert_eq!(verdict(problem, None, Some(&found(1e9))), super::Verdict::NotFixed);

        let low = check(problem, crate::config::Comparison::Below);
        let read = |after: f64| {
            let (before, after) = (found(8.0), found(after));
            let before_deploy = Some(&before);
            super::Measured { check: &low, at_start: None, before_deploy, after: Some(&after) }
                .verdict()
        };
        assert_eq!(read(10.0), super::Verdict::Fixed);
        assert_eq!(read(6.0), super::Verdict::NotFixed);
        assert_eq!(read(5.0), super::Verdict::Worse);
    }

    #[test]
    fn only_a_value_from_just_before_the_deploy_can_make_a_change_worse() {
        let gone = super::Reading::Unreadable("no answer".to_owned());
        for (role, without) in [
            (super::Role::Problem, super::Verdict::NotFixed),
            (super::Role::Guard, super::Verdict::CantTell),
        ] {
            let mut cited = check(role, crate::config::Comparison::Above);
            cited.before = Some(0.0);
            let (start, after) = (found(0.0), found(99.0));
            let read = |before_deploy: Option<&super::Reading>| {
                let at_start = Some(&start);
                super::Measured { check: &cited, at_start, before_deploy, after: Some(&after) }
                    .verdict()
            };
            assert_eq!(read(None), without, "{role:?}");
            assert_eq!(read(Some(&gone)), without, "{role:?}");
            assert_eq!(read(Some(&found(11.0))), super::Verdict::Worse, "{role:?}");
        }
    }

    #[test]
    fn only_a_broken_guard_is_said_before_the_last_reading() {
        let above = crate::config::Comparison::Above;
        let (problem, guard) =
            (check(super::Role::Problem, above), check(super::Role::Guard, above));
        let (low, bad, worse) = (found(1.0), found(20.0), found(99.0));
        let read = |before_guard, after_guard| {
            let of = |check, before, after| super::Measured {
                check,
                at_start: None,
                before_deploy: Some(before),
                after: Some(after),
            };
            [of(&problem, &bad, &worse), of(&guard, before_guard, after_guard)]
        };
        assert_eq!(super::judge_early(&read(&low, &low)), None);
        assert_eq!(super::judge_early(&read(&bad, &bad)), None);
        let broken = super::judge_early(&read(&low, &bad)).unwrap();
        assert_eq!(broken.verdict, super::Verdict::Worse);
        assert_eq!(broken.reason, "Queue length: 1 just before the deploy, 20 now.");
        assert_eq!(super::judge(&read(&low, &low)).verdict, super::Verdict::Worse);
    }

    #[test]
    fn what_cannot_be_read_is_never_a_verdict() {
        let gone = super::Reading::Unreadable("the data source is gone".to_owned());
        for role in [super::Role::Problem, super::Role::Guard, super::Role::Traffic] {
            for after in [None, Some(&gone)] {
                assert_eq!(
                    verdict(role, Some(&found(40.0)), after),
                    super::Verdict::CantTell,
                    "{role:?} {after:?}"
                );
            }
        }
    }

    #[test]
    fn a_guard_blames_the_change_only_for_what_was_fine_before() {
        let guard = super::Role::Guard;
        let quiet = super::Reading::Quiet;
        for (before, after, expected) in [
            (Some(found(0.0)), found(10.0), super::Verdict::Fixed),
            (Some(found(0.0)), found(11.0), super::Verdict::Worse),
            (Some(quiet), found(11.0), super::Verdict::Worse),
            (Some(found(20.0)), found(39.0), super::Verdict::Fixed),
            (Some(found(20.0)), found(41.0), super::Verdict::Worse),
            (None, found(11.0), super::Verdict::CantTell),
            (None, found(1.0), super::Verdict::Fixed),
        ] {
            assert_eq!(verdict(guard, before.as_ref(), Some(&after)), expected, "{after:?}");
        }
    }

    #[test]
    fn little_traffic_is_no_proof() {
        let mut lines = check(super::Role::Traffic, crate::config::Comparison::Below);
        lines.threshold = 1.0;
        let read = |before: Option<f64>, after: super::Reading| {
            let before = before.map(super::Reading::Found);
            let before_deploy = before.as_ref();
            super::Measured { check: &lines, at_start: None, before_deploy, after: Some(&after) }
                .verdict()
        };
        assert_eq!(read(Some(100.0), found(50.0)), super::Verdict::Fixed);
        assert_eq!(read(Some(100.0), found(49.0)), super::Verdict::CantTell);
        assert_eq!(read(None, found(1.0)), super::Verdict::Fixed);
        assert_eq!(read(None, super::Reading::Quiet), super::Verdict::CantTell);
    }

    #[test]
    fn use_is_compared_with_the_day_before_the_deploy_or_else_with_the_start() {
        let mut lines = check(super::Role::Traffic, crate::config::Comparison::AtMost);
        lines.place = super::Place::Project { source: super::Source::Logs };
        (lines.window_minutes, lines.threshold) = (24 * 60, 0.0);
        let gone = super::Reading::Unreadable("no answer".to_owned());
        let read = |start: f64, before_deploy: &super::Reading, after: f64| {
            let (at_start, after) = (found(start), found(after));
            let (at_start, before_deploy) = (Some(&at_start), Some(before_deploy));
            super::Measured { check: &lines, at_start, before_deploy, after: Some(&after) }
                .verdict()
        };
        assert_eq!(read(10.0, &found(100.0), 49.0), super::Verdict::CantTell);
        assert_eq!(read(100.0, &found(10.0), 5.0), super::Verdict::Fixed);
        assert_eq!(read(100.0, &super::Reading::Quiet, 1.0), super::Verdict::Fixed);
        assert_eq!(read(100.0, &gone, 49.0), super::Verdict::CantTell);
        assert_eq!(read(1e6, &gone, 1_199.0), super::Verdict::CantTell);
        assert_eq!(read(1e6, &gone, 1_200.0), super::Verdict::Fixed, "counted without a limit");
    }

    #[test]
    fn the_worst_check_decides_and_the_reason_names_it() {
        let above = crate::config::Comparison::Above;
        let (problem, guard) =
            (check(super::Role::Problem, above), check(super::Role::Guard, above));
        let traffic = check(super::Role::Traffic, crate::config::Comparison::Below);
        let (low, high, worse) = (found(1.0), found(11.0), found(99.0));
        let gone = super::Reading::Unreadable("no answer".to_owned());
        let judge = |readings: [Option<&super::Reading>; 3]| {
            let measured: Vec<_> = [&problem, &guard, &traffic]
                .into_iter()
                .zip(readings)
                .map(|(check, after)| super::Measured {
                    check,
                    at_start: None,
                    before_deploy: Some(&low),
                    after,
                })
                .collect();
            super::judge(&measured)
        };
        let mut before = problem.clone();
        before.before = Some(11.0);
        assert_eq!(judge([Some(&low), Some(&low), Some(&high)]).verdict, super::Verdict::Fixed);
        assert_eq!(judge([Some(&low), Some(&gone), Some(&high)]).verdict, super::Verdict::CantTell);
        assert_eq!(judge([Some(&low), Some(&worse), None]).verdict, super::Verdict::Worse);
        let short = judge([Some(&low), Some(&low), Some(&low)]);
        assert_eq!(short.verdict, super::Verdict::CantTell);
        assert!(short.reason.contains("Too little happened"), "{}", short.reason);

        let read =
            |check, after| super::Measured { check, at_start: None, before_deploy: None, after };
        let (still, unread) = (read(&before, Some(&high)), read(&guard, None));
        let judged = super::judge(&[still, unread]);
        assert_eq!(judged.verdict, super::Verdict::NotFixed);
        assert_eq!(judged.reason, "Queue length: 11 at the start, 11 now.");
        assert_eq!(super::judge(&[]).verdict, super::Verdict::CantTell);
    }

    #[test]
    fn a_plan_watches_at_least_a_day_and_as_long_as_its_slowest_check() {
        let mut slow = check(super::Role::Problem, crate::config::Comparison::Above);
        let hours = |check: &super::Check| {
            super::Plan::new(vec![check.clone()], super::Deploy::Merge).watch_hours
        };
        assert_eq!(hours(&slow), 24);
        slow.place = super::Place::Insight;
        slow.window_minutes = super::WINDOW_MINUTES_MAX;
        assert_eq!(hours(&slow), 7 * 24);
        slow.place = super::Place::Ledger;
        assert_eq!(hours(&slow), 7 * 24 + 2, "Sentinel's next slow sweep comes later");
        slow.window_minutes = super::WATCH_HOURS_MAX * 60;
        assert_eq!(hours(&slow), super::WATCH_HOURS_MAX);
    }

    #[test]
    fn a_cited_range_settles_once_its_first_point_no_longer_sees_the_old_version() {
        let mut cited = check(super::Role::Problem, crate::config::Comparison::Above);
        cited.place = super::Place::Cited(super::Cited {
            feed_public_id: None,
            kind: "metrics".to_owned(),
            measure: "max".to_owned(),
            series: None,
            step_seconds: Some(60),
        });
        cited.query = "rate(errors_total[10m])".to_owned();
        assert_eq!(cited.settles_after_minutes(), 60 + 10 + 5);
        cited.query = r#"|= "timeout""#.to_owned();
        assert_eq!(cited.settles_after_minutes(), 60 + 5);
    }

    #[test]
    fn a_proposal_is_checked_before_anyone_sees_it() {
        let proposal = super::Proposal {
            title: "Orders\nper minute".to_owned(),
            source: super::Source::Metrics,
            query: " rate(orders_total[5m]) ".to_owned(),
            comparison: crate::config::Comparison::Below,
            threshold: 1.0,
        };
        let clean = proposal.checked().unwrap();
        assert_eq!(clean.title, "Orders per minute");
        assert_eq!(clean.query, "rate(orders_total[5m])");
        let refused = |change: fn(&mut super::Proposal)| {
            let mut changed = proposal.clone();
            change(&mut changed);
            changed.checked().unwrap_err()
        };
        assert_eq!(refused(|check| check.title.clear()), super::BadCheck::NoTitle);
        assert_eq!(refused(|check| check.title = "x".repeat(121)), super::BadCheck::LongTitle);
        assert_eq!(refused(|check| check.query.clear()), super::BadCheck::NoQuery);
        assert_eq!(refused(|check| check.query = "x".repeat(4_097)), super::BadCheck::LongQuery);
        assert_eq!(refused(|check| check.threshold = f64::NAN), super::BadCheck::BadThreshold);
    }
}
