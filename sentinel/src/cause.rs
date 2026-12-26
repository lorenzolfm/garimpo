pub const NODE_WINDOW: time::Duration = time::Duration::minutes(30);
pub const KIND_WINDOW: time::Duration = time::Duration::minutes(15);
pub const DEPLOY_WINDOW: time::Duration = time::Duration::minutes(30);
pub const RUNNER_JOBS_WINDOW: time::Duration = time::Duration::days(1);
pub const NODE_FINDINGS_MIN: usize = 2;
pub const KIND_SUBJECTS_MIN: usize = 3;
pub const DEPLOY_FINDINGS_MIN: usize = 2;
pub const RUNNER_JOBS_MIN: usize = 2;
pub const LINE_PROJECTS_MIN: usize = 2;
pub const REPEATS_MIN: usize = 2;
pub const ROW_MEMBERS_MIN: usize = 2;
pub const NAMES_IN_TITLE_MAX: usize = 4;
pub const NAMED_TITLE_MAX_CHARS: usize = 72;

#[derive(Debug, Clone, Copy)]
pub struct Candidate<'f> {
    pub finding: &'f crate::finding::Finding,
    pub started_at: time::OffsetDateTime,
    pub is_now: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shared {
    Kind(crate::problem::Kind),
    Probe { probe: crate::learn::ProbeKey, alertname: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    RunnerJobs { kind: crate::problem::Kind },
    DeployLine,
    Restarts,
    Node { node: String },
    Services { shared: Shared },
    Deploy { namespace: String, workload: String },
    Repeats { who: String, namespace: Option<String>, kind: crate::problem::Kind },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    pub cause: Cause,
    pub title: String,
    pub fix: Option<String>,
    pub note: Option<String>,
    pub started_at: time::OffsetDateTime,
    pub members: Vec<usize>,
}

struct Case<'f> {
    finding: &'f crate::finding::Finding,
    started_at: time::OffsetDateTime,
    is_now: bool,
    kind: crate::problem::Kind,
    who: String,
    title: String,
    fix: Option<String>,
    runbook: Option<String>,
}

impl<'f> Case<'f> {
    fn of(candidate: &Candidate<'f>) -> Self {
        let problem = crate::problem::of(candidate.finding);
        Self {
            finding: candidate.finding,
            started_at: candidate.started_at,
            is_now: candidate.is_now,
            kind: problem.kind,
            fix: crate::solution::recommended(candidate.finding),
            runbook: crate::problem::runbook(candidate.finding)
                .filter(|_| crate::problem::leads_with_its_runbook(candidate.finding)),
            who: problem.who,
            title: problem.title,
        }
    }

    fn label(&self, name: &str) -> Option<String> {
        crate::grade::label(self.finding, name).map(str::to_owned)
    }

    fn is_runner_job(&self) -> bool {
        crate::problem::is_runner_job(&self.who)
            || crate::problem::is_runner_job(self.finding.subject().as_str())
    }
}

#[derive(Debug, Clone, Copy)]
enum Rule {
    RunnerJobs,
    DeployLine,
    Restarts,
    Node,
    Services,
    Deploy,
    Repeats,
}

impl Rule {
    const ORDER: [Self; 7] = [
        Self::RunnerJobs,
        Self::DeployLine,
        Self::Restarts,
        Self::Node,
        Self::Services,
        Self::Deploy,
        Self::Repeats,
    ];

    const fn window(self) -> Option<time::Duration> {
        match self {
            Self::RunnerJobs => Some(RUNNER_JOBS_WINDOW),
            Self::Node => Some(NODE_WINDOW),
            Self::Restarts | Self::Services => Some(KIND_WINDOW),
            Self::Deploy => Some(DEPLOY_WINDOW),
            Self::DeployLine | Self::Repeats => None,
        }
    }

    const fn takes_what_ended(self) -> bool {
        match self {
            Self::RunnerJobs | Self::DeployLine | Self::Restarts | Self::Repeats => true,
            Self::Node | Self::Services | Self::Deploy => false,
        }
    }

    fn cause(self, case: &Case<'_>) -> Option<Cause> {
        if !case.is_now && !self.takes_what_ended() {
            return None;
        }
        match self {
            Self::RunnerJobs => {
                case.is_runner_job().then_some(Cause::RunnerJobs { kind: case.kind })
            },
            Self::DeployLine => {
                (case.kind == crate::problem::Kind::DeployWaiting).then_some(Cause::DeployLine)
            },
            Self::Restarts => {
                crate::restarts::is_restarting(case.finding).then_some(Cause::Restarts)
            },
            Self::Node => case.label("node").map(|node| Cause::Node { node }),
            Self::Services => {
                let shared = if case.kind == crate::problem::Kind::Other {
                    Shared::Probe {
                        probe: crate::learn::ProbeKey {
                            probe: case.finding.probe().clone(),
                            project: case.finding.project_slug().map(str::to_owned),
                        },
                        alertname: case.finding.alert().map(|alert| alert.alertname().to_owned()),
                    }
                } else {
                    Shared::Kind(case.kind)
                };
                Some(Cause::Services { shared })
            },
            Self::Deploy => Some(Cause::Deploy {
                namespace: case.label("namespace")?,
                workload: case.label("workload").or_else(|| case.label("deployment"))?,
            }),
            Self::Repeats => {
                let is_known = case.kind != crate::problem::Kind::Other;
                is_known.then(|| Cause::Repeats {
                    who: case.who.clone(),
                    namespace: case.label("namespace"),
                    kind: case.kind,
                })
            },
        }
    }

    fn is_enough(self, members: &[&Case<'_>]) -> bool {
        match self {
            Self::RunnerJobs => members.len() >= RUNNER_JOBS_MIN,
            Self::DeployLine => names(members).len() >= LINE_PROJECTS_MIN,
            Self::Restarts => programs(members) >= crate::restarts::TOGETHER_MIN,
            Self::Node => members.len() >= NODE_FINDINGS_MIN,
            Self::Services => names(members).len() >= KIND_SUBJECTS_MIN,
            Self::Deploy => members.len() >= DEPLOY_FINDINGS_MIN,
            Self::Repeats => members.len() >= REPEATS_MIN,
        }
    }

    fn belongs(self, members: &[&Case<'_>]) -> Vec<bool> {
        match self {
            Self::Restarts => crate::restarts::together(&restarts(members)),
            Self::RunnerJobs
            | Self::DeployLine
            | Self::Node
            | Self::Services
            | Self::Deploy
            | Self::Repeats => vec![true; members.len()],
        }
    }
}

const fn can_share_a_cause(kind: crate::finding::ProbeKind) -> bool {
    match kind {
        crate::finding::ProbeKind::Metric
        | crate::finding::ProbeKind::Logs
        | crate::finding::ProbeKind::Alert
        | crate::finding::ProbeKind::Traces => true,
        crate::finding::ProbeKind::Failures
        | crate::finding::ProbeKind::Mutants
        | crate::finding::ProbeKind::Crash
        | crate::finding::ProbeKind::Flaky
        | crate::finding::ProbeKind::Digest => false,
    }
}

fn names(members: &[&Case<'_>]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for member in members {
        if !names.contains(&member.who) {
            names.push(member.who.clone());
        }
    }
    names
}

fn programs(members: &[&Case<'_>]) -> usize {
    let programs: std::collections::BTreeSet<_> =
        members.iter().map(|member| (member.label("namespace"), &member.who)).collect();
    programs.len()
}

fn restarts<'f>(members: &[&Case<'f>]) -> Vec<Option<&'f crate::restarts::Restarts>> {
    members.iter().map(|member| crate::restarts::of(member.finding)).collect()
}

fn naming(title: String, names: &[String]) -> String {
    let full = format!("{title}: {}", crate::problem::words::list(names));
    let is_short = full.chars().count() <= NAMED_TITLE_MAX_CHARS;
    if names.len() <= NAMES_IN_TITLE_MAX && is_short { full } else { title }
}

fn several(kind: crate::problem::Kind, names: &[String]) -> Option<String> {
    let [noun, what] = kind.plural()?;
    Some(naming(format!("{} {noun} {what}", names.len()), names))
}

fn runner_jobs(kind: crate::problem::Kind, count: usize) -> String {
    match kind {
        crate::problem::Kind::StuckCreating => {
            format!("{count} runner jobs stuck in ContainerCreating")
        },
        _ => match kind.plural() {
            Some([_, what]) => format!("{count} runner jobs {what}"),
            None => format!("{count} runner jobs with the same problem"),
        },
    }
}

fn same_place(place: &str, members: &[&Case<'_>]) -> String {
    let short = |case: &Case<'_>| {
        case.kind.noun().map_or_else(
            || crate::problem::words::spoken(case.finding.probe().as_str()),
            str::to_owned,
        )
    };
    let first = members[0].kind;
    let names = names(members);
    if names.len() > 1
        && members.iter().all(|member| member.kind == first)
        && let Some([noun, what]) = first.plural()
    {
        return format!("{} {noun} {place} {what}", names.len());
    }
    let mut nouns: Vec<String> = Vec::new();
    for noun in members.iter().map(|member| short(member)) {
        if !nouns.contains(&noun) {
            nouns.push(noun);
        }
    }
    naming(format!("{} problems {place}", members.len()), &nouns)
}

fn current<'c>(members: &[&'c Case<'c>]) -> &'c Case<'c> {
    members.iter().find(|member| member.is_now).unwrap_or(&members[0])
}

fn title(cause: &Cause, members: &[&Case<'_>]) -> String {
    let title = match cause {
        Cause::RunnerJobs { kind } => runner_jobs(*kind, members.len()),
        Cause::DeployLine => {
            let names = names(members);
            naming(format!("{} projects waiting in line to deploy", names.len()), &names)
        },
        Cause::Restarts => {
            let (names, programs) = (names(members), programs(members));
            let title = format!("{programs} programs restarted at the same time");
            match programs {
                1 => current(members).title.clone(),
                _ if names.len() == programs => naming(title, &names),
                _ => title,
            }
        },
        Cause::Node { node } => {
            same_place(&format!("on {}", crate::problem::words::short(node)), members)
        },
        Cause::Deploy { workload, .. } => {
            same_place(&format!("in {}", crate::problem::words::short(workload)), members)
        },
        Cause::Services { shared } => {
            let names = names(members);
            let by_kind = match shared {
                Shared::Kind(kind) => several(*kind, &names),
                Shared::Probe { .. } => None,
            };
            by_kind.unwrap_or_else(|| {
                let probe = members[0].finding.probe().as_str();
                let what = crate::problem::words::spoken(probe);
                naming(format!("{} services past the limit of “{what}”", names.len()), &names)
            })
        },
        Cause::Repeats { .. } => current(members).title.clone(),
    };
    crate::problem::words::fitting(&title, crate::finding::TITLE_MAX_CHARS)
}

fn fix(cause: &Cause, members: &[&Case<'_>]) -> Option<String> {
    let Case { fix: first, runbook, .. } = members[0];
    let is_same = members.iter().all(|member| member.fix == *first && member.runbook == *runbook);
    match cause {
        Cause::Restarts => None,
        Cause::RunnerJobs { .. } | Cause::DeployLine => first.clone(),
        Cause::Repeats { .. } => current(members).fix.clone(),
        Cause::Node { .. } | Cause::Services { .. } | Cause::Deploy { .. } => {
            first.clone().filter(|_| is_same)
        },
    }
}

fn note(cause: &Cause, members: &[&Case<'_>]) -> Option<String> {
    match cause {
        Cause::Restarts => Some(crate::restarts::note(&restarts(members))),
        Cause::RunnerJobs { .. } | Cause::DeployLine | Cause::Repeats { .. } => None,
        Cause::Node { node } => {
            let node = crate::problem::words::short(node);
            Some(format!("Look first at {node}, because all of them are on it."))
        },
        Cause::Services { .. } => Some(
            "Look first at what they share: a machine, a database, a setting or a deploy."
                .to_owned(),
        ),
        Cause::Deploy { workload, .. } => {
            let workload = crate::problem::words::short(workload);
            Some(format!("Look first at the last deploy of {workload}."))
        },
    }
}

#[must_use]
pub fn clusters(candidates: &[Candidate<'_>]) -> Vec<Cluster> {
    let cases: Vec<Case<'_>> = candidates.iter().map(Case::of).collect();
    let mut order: Vec<usize> =
        (0..cases.len()).filter(|index| can_share_a_cause(cases[*index].finding.kind())).collect();
    order.sort_by_key(|index| (cases[*index].started_at, cases[*index].finding.fingerprint()));
    let mut taken = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for rule in Rule::ORDER {
        let mut groups: std::collections::BTreeMap<Cause, Vec<usize>> =
            std::collections::BTreeMap::new();
        for index in order.iter().filter(|index| !taken.contains(*index)) {
            if let Some(cause) = rule.cause(&cases[*index]) {
                groups.entry(cause).or_default().push(*index);
            }
        }
        for (cause, members) in groups {
            let mut rest = members.as_slice();
            while let Some(first) = rest.first() {
                let started_at = cases[*first].started_at;
                let near = rule.window().map_or(rest.len(), |window| {
                    rest.partition_point(|member| cases[*member].started_at - started_at <= window)
                });
                let (together, later) = rest.split_at(near);
                let shown: Vec<&Case<'_>> = together.iter().map(|index| &cases[*index]).collect();
                if !rule.is_enough(&shown) {
                    rest = &rest[1..];
                    continue;
                }
                let belongs = rule.belongs(&shown);
                assert_eq!(belongs.len(), together.len());
                let members: Vec<usize> = together
                    .iter()
                    .zip(belongs)
                    .filter_map(|(member, belongs)| belongs.then_some(*member))
                    .collect();
                taken.extend(members.iter().copied());
                rest = later;
                let shown: Vec<&Case<'_>> = members.iter().map(|index| &cases[*index]).collect();
                if shown.len() < ROW_MEMBERS_MIN {
                    continue;
                }
                let fix = fix(&cause, &shown);
                found.push(Cluster {
                    title: title(&cause, &shown),
                    note: if fix.is_some() { None } else { note(&cause, &shown) },
                    fix,
                    cause: cause.clone(),
                    started_at: shown[0].started_at,
                    members,
                });
            }
        }
    }
    found
}
