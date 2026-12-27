pub const TOGETHER_MIN: usize = 3;
pub const LOOK_BACK: time::Duration = time::Duration::hours(2);
pub const STEP_SECONDS: std::num::NonZeroU32 = std::num::NonZeroU32::new(60).unwrap();
pub const SETTLED_AFTER: time::Duration = time::Duration::minutes(30);

const CAUSED_WITHIN: time::Duration = time::Duration::minutes(30);
const CLOCK_SLACK: time::Duration = time::Duration::minutes(2);
const NEW_AFTER: time::Duration = time::Duration::minutes(5);
const GONE_AFTER: time::Duration = time::Duration::minutes(5);
pub(crate) const NAMED_MAX: usize = 4;
const POD_HASH: &[u8] = b"bcdfghjklmnpqrstvwxz2456789";

const _: () = assert!(CAUSED_WITHIN.whole_minutes() <= LOOK_BACK.whole_minutes());
const _: () = assert!(SETTLED_AFTER.whole_minutes() < LOOK_BACK.whole_minutes());

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Moment {
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Restarts {
    #[serde(with = "time::serde::rfc3339")]
    pub first_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub last_at: time::OffsetDateTime,
    pub is_healthy: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub machines: Vec<Moment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<Moment>,
}

impl Restarts {
    fn origin(&self) -> time::OffsetDateTime {
        self.machines.iter().map(|machine| machine.at).max().unwrap_or(self.first_at)
    }

    #[must_use]
    pub fn goes_on(&self) -> bool {
        goes_on(self.last_at, self.origin())
    }

    #[must_use]
    pub fn is_from_machines(&self) -> bool {
        !self.machines.is_empty() && !self.goes_on()
    }

    fn is_over(&self, now: time::OffsetDateTime) -> bool {
        self.is_from_machines() && self.is_healthy && now - self.last_at >= SETTLED_AFTER
    }

    fn since(self, before: &Self) -> Self {
        let first_at = self.first_at.min(before.first_at);
        assert!(first_at <= self.last_at);
        let newest = self.machines.iter().map(|machine| machine.at).max();
        let is_one_event =
            |machine: &&Moment| newest.is_none_or(|newest| newest - machine.at <= CAUSED_WITHIN);
        let earlier = before.machines.iter().filter(is_one_event).cloned();
        let machines = one_of_each(self.machines.into_iter().chain(earlier), |known, _| known);
        let shared = self.shared.into_iter().chain(before.shared.iter().cloned());
        let shared = one_of_each(shared, time::OffsetDateTime::min);
        Self { first_at, machines, shared, ..self }
    }
}

fn one_of_each(
    moments: impl IntoIterator<Item = Moment>,
    which: impl Fn(time::OffsetDateTime, time::OffsetDateTime) -> time::OffsetDateTime,
) -> Vec<Moment> {
    let mut found: std::collections::BTreeMap<String, time::OffsetDateTime> =
        std::collections::BTreeMap::new();
    for Moment { name, at } in moments {
        found.entry(name).and_modify(|known| *known = which(*known, at)).or_insert(at);
    }
    found.into_iter().map(|(name, at)| Moment { name, at }).collect()
}

fn goes_on(last_at: time::OffsetDateTime, origin: time::OffsetDateTime) -> bool {
    last_at - origin >= SETTLED_AFTER
}

#[must_use]
pub fn is_restarting(finding: &crate::finding::Finding) -> bool {
    let is_measured = |metric: &crate::finding::MetricEvidence| {
        metric.language.is_promql() && metric.project_slug.is_none()
    };
    matches!(&finding.evidence, crate::finding::Evidence::Metric(metric) if is_measured(metric))
        && crate::problem::of(finding).kind == crate::problem::Kind::Restarting
}

#[must_use]
pub const fn of(finding: &crate::finding::Finding) -> Option<&Restarts> {
    match &finding.evidence {
        crate::finding::Evidence::Metric(metric) => metric.restarts.as_ref(),
        _ => None,
    }
}

fn attach(finding: &mut crate::finding::Finding, restarts: Option<Restarts>) {
    if let crate::finding::Evidence::Metric(metric) = &mut finding.evidence {
        metric.restarts = restarts;
    }
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|found| found.is_ascii_alphanumeric() || matches!(found, '-' | '_'))
}

fn scope(namespaces: &std::collections::BTreeSet<&str>) -> String {
    if namespaces.is_empty() || !namespaces.iter().all(|name| is_name(name)) {
        return String::new();
    }
    let names: Vec<&str> = namespaces.iter().copied().collect();
    format!("namespace=~\"{}\"", names.join("|"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Questions {
    pub restarts: String,
    pub ready: String,
    pub machines: String,
}

impl Questions {
    #[must_use]
    pub fn about<'f>(
        findings: impl IntoIterator<Item = &'f crate::finding::Finding>,
        services: &'f [crate::config::SharedService],
    ) -> Option<Self> {
        let programs: Vec<Program<'f>> = findings
            .into_iter()
            .filter(|found| is_restarting(found))
            .filter_map(Program::of)
            .collect();
        if programs.is_empty() {
            return None;
        }
        let mut namespaces: std::collections::BTreeSet<&str> =
            services.iter().map(crate::config::SharedService::namespace).collect();
        namespaces.extend(programs.iter().filter_map(|program| program.namespace));
        let is_everywhere = programs.iter().any(|program| program.namespace.is_none());
        let scope = if is_everywhere { String::new() } else { scope(&namespaces) };
        let minutes = SETTLED_AFTER.whole_minutes();
        Some(Self {
            restarts: format!(
                "max by (namespace, pod, container) \
                 (kube_pod_container_status_restarts_total{{{scope}}})"
            ),
            ready: format!(
                "min by (namespace, pod) (min_over_time(\
                 kube_pod_status_ready{{condition=\"true\",{scope}}}[{minutes}m])) \
                 unless on (namespace, pod) \
                 (kube_pod_status_phase{{phase=~\"Failed|Succeeded\",{scope}}} == 1)"
            ),
            machines: "max by (node, instance) (node_boot_time_seconds)".to_owned(),
        })
    }
}

fn at(seconds: i64) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::from_unix_timestamp(seconds).ok()
}

fn boot(sample: &crate::sources::Sample) -> Option<Moment> {
    let labels = sample.labels();
    let named = |label: &str| labels.get(label).filter(|name| !name.is_empty());
    let name = match named("node") {
        Some(node) => node.as_str(),
        None => named("instance")?.split(':').next().unwrap_or_default(),
    };
    let seconds = std::time::Duration::try_from_secs_f64(sample.value()).ok()?.as_secs();
    let at = at(i64::try_from(seconds).ok()?)?;
    Some(Moment { name: crate::problem::words::short(name), at })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Container {
    namespace: String,
    pod: String,
    name: String,
    born_at: Option<time::OffsetDateTime>,
    last_seen: time::OffsetDateTime,
    restarted_at: Vec<time::OffsetDateTime>,
}

impl Container {
    fn of(series: &crate::sources::Series, from: time::OffsetDateTime) -> Option<Self> {
        let label = |name: &str| series.labels.get(name).cloned().unwrap_or_default();
        let (first, _) = series.points.first()?;
        let (last, _) = series.points.last()?;
        let born_at = at(*first).filter(|first| *first > from + NEW_AFTER);
        let mut restarted_at = Vec::new();
        let mut before = if born_at.is_some() { Some(0.0) } else { None };
        for (seconds, count) in &series.points {
            if before.is_some_and(|before| *count > before) {
                restarted_at.extend(at(*seconds));
            }
            before = Some(*count);
        }
        Some(Self {
            namespace: label("namespace"),
            pod: label("pod"),
            name: label("container"),
            born_at,
            last_seen: at(*last)?,
            restarted_at,
        })
    }
}

fn is_pod_of(pod: &str, workload: &str) -> bool {
    if pod == workload {
        return true;
    }
    let Some(rest) = pod.strip_prefix(workload).and_then(|rest| rest.strip_prefix('-')) else {
        return false;
    };
    let is_hash =
        |part: &str| !part.is_empty() && part.bytes().all(|byte| POD_HASH.contains(&byte));
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    match rest.split('-').collect::<Vec<_>>()[..] {
        [only] => is_number(only) || (only.len() == 5 && is_hash(only)),
        [set, pod] => {
            let is_set = (6..=10).contains(&set.len()) && (is_hash(set) || is_number(set));
            is_set && pod.len() == 5 && is_hash(pod)
        },
        _ => false,
    }
}

#[derive(Debug, Clone, Copy)]
struct Program<'f> {
    namespace: Option<&'f str>,
    container: Option<&'f str>,
    pod: Option<&'f str>,
    workload: Option<&'f str>,
    subject: &'f str,
}

impl<'f> Program<'f> {
    fn of(finding: &'f crate::finding::Finding) -> Option<Self> {
        let label = |name: &str| crate::grade::label(finding, name);
        let program = Self {
            namespace: label("namespace"),
            container: label("container"),
            pod: label("pod"),
            workload: label("workload").or_else(|| label("deployment")),
            subject: finding.subject.as_str(),
        };
        (program.pod.is_some() || program.workload.is_some()).then_some(program)
    }

    fn has(&self, container: &Container) -> bool {
        self.namespace.is_none_or(|name| name == container.namespace)
            && self.container.is_none_or(|name| name == container.name)
            && self.pod.is_none_or(|name| name == container.pod)
            && self.workload.is_none_or(|name| is_pod_of(&container.pod, name))
    }

    fn is(&self, service: &crate::config::SharedService) -> bool {
        self.namespace == Some(service.namespace()) && self.workload == Some(service.workload())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    now: time::OffsetDateTime,
    containers: Vec<Container>,
    ready: std::collections::BTreeMap<(String, String), bool>,
    machines: Vec<Moment>,
}

impl Facts {
    #[must_use]
    pub fn new(
        restarts: &[crate::sources::Series],
        ready: &[crate::sources::Sample],
        machines: &[crate::sources::Sample],
        now: time::OffsetDateTime,
    ) -> Self {
        let from = now - LOOK_BACK;
        let label = |sample: &crate::sources::Sample, name: &str| {
            sample.labels().get(name).cloned().unwrap_or_default()
        };
        let mut machines: Vec<Moment> = machines.iter().filter_map(boot).collect();
        machines.sort_by(|left, right| (&left.name, left.at).cmp(&(&right.name, right.at)));
        Self {
            now,
            containers: restarts.iter().filter_map(|series| Container::of(series, from)).collect(),
            ready: ready
                .iter()
                .map(|sample| {
                    let pod = (label(sample, "namespace"), label(sample, "pod"));
                    (pod, sample.value() >= 1.0)
                })
                .collect(),
            machines,
        }
    }

    fn containers_of(&self, program: &Program<'_>) -> Vec<&Container> {
        self.containers.iter().filter(|container| program.has(container)).collect()
    }

    fn is_healthy(&self, finding: &crate::finding::Finding) -> Option<bool> {
        self.are_healthy(&self.containers_of(&Program::of(finding)?))
    }

    fn are_healthy(&self, containers: &[&Container]) -> Option<bool> {
        let settled = self.now - SETTLED_AFTER;
        let mut running = containers
            .iter()
            .filter(|container| self.now - container.last_seen <= GONE_AFTER)
            .filter_map(|container| {
                let pod = (container.namespace.clone(), container.pod.clone());
                Some((*container, *self.ready.get(&pod)?))
            })
            .peekable();
        running.peek()?;
        Some(running.all(|(container, is_ready)| {
            is_ready
                && container.born_at.is_none_or(|at| at <= settled)
                && container.restarted_at.iter().all(|at| *at <= settled)
        }))
    }

    fn just_before(&self, first_at: time::OffsetDateTime) -> Vec<Moment> {
        let mut found: Vec<Moment> = Vec::new();
        for machine in &self.machines {
            let is_near =
                first_at + CLOCK_SLACK >= machine.at && first_at - machine.at <= CAUSED_WITHIN;
            if is_near && !found.iter().any(|known| known.name == machine.name) {
                found.push(machine.clone());
            }
        }
        found
    }

    fn shared(
        &self,
        program: &Program<'_>,
        services: &[crate::config::SharedService],
        first_at: time::OffsetDateTime,
    ) -> Vec<Moment> {
        services
            .iter()
            .filter_map(|service| {
                let name = service.name().to_owned();
                if program.is(service) {
                    return Some(Moment { name, at: first_at });
                }
                if !service.is_used_by(program.subject) {
                    return None;
                }
                let own = Program {
                    namespace: Some(service.namespace()),
                    container: None,
                    pod: None,
                    workload: Some(service.workload()),
                    subject: service.workload(),
                };
                let at = self
                    .containers
                    .iter()
                    .filter(|container| own.has(container))
                    .flat_map(|container| container.restarted_at.iter().chain(&container.born_at))
                    .copied()
                    .filter(|at| *at < first_at && first_at - *at <= CAUSED_WITHIN)
                    .min()?;
                Some(Moment { name, at })
            })
            .collect()
    }

    fn about(
        &self,
        finding: &crate::finding::Finding,
        services: &[crate::config::SharedService],
    ) -> Option<Restarts> {
        let program = Program::of(finding)?;
        let containers = self.containers_of(&program);
        let times = || containers.iter().flat_map(|container| &container.restarted_at).copied();
        let (first_at, last_at) = (times().min()?, times().max()?);
        Some(Restarts {
            first_at,
            last_at,
            is_healthy: self.are_healthy(&containers).unwrap_or(false),
            machines: self.just_before(first_at),
            shared: self.shared(&program, services, first_at),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub finding: crate::finding::Finding,
    pub active_since: time::OffsetDateTime,
    pub last_seen: time::OffsetDateTime,
    pub is_stopped: bool,
    pub needs_someone: bool,
}

impl Known {
    fn is_same_time(&self, fresh: Option<&Restarts>) -> bool {
        !self.is_stopped || fresh.is_none_or(|fresh| fresh.last_at <= self.last_seen)
    }
}

fn latest(
    finding: &crate::finding::Finding,
    fresh: Option<Restarts>,
    stored: Option<&Restarts>,
    facts: Option<&Facts>,
) -> Option<Restarts> {
    let Some(stored) = stored else {
        return fresh;
    };
    if let Some(fresh) = fresh {
        return Some(fresh.since(stored));
    }
    let is_healthy = facts.and_then(|facts| facts.is_healthy(finding));
    Some(Restarts { is_healthy: is_healthy.unwrap_or(stored.is_healthy), ..stored.clone() })
}

#[must_use]
pub fn settle(
    findings: &mut Vec<crate::finding::Finding>,
    known: Vec<Known>,
    facts: Option<&Facts>,
    services: &[crate::config::SharedService],
    now: time::OffsetDateTime,
) -> Vec<crate::finding::Finding> {
    let ask =
        |finding: &crate::finding::Finding| facts.and_then(|facts| facts.about(finding, services));
    let mut known: std::collections::BTreeMap<_, _> =
        known.into_iter().map(|known| (known.finding.fingerprint, known)).collect();
    let mut settled = Vec::new();
    let mut watched = Vec::new();
    findings.retain_mut(|finding| {
        if !is_restarting(finding) {
            return true;
        }
        let before = known.remove(&finding.fingerprint);
        let needs_someone = before.as_ref().is_none_or(|before| before.needs_someone);
        let fresh = ask(finding);
        let before = before.filter(|before| before.is_same_time(fresh.as_ref()));
        let stored = before.as_ref().and_then(|before| of(&before.finding));
        let has_ended = before.as_ref().is_some_and(|before| before.is_stopped)
            && stored.is_some_and(|stored| stored.is_over(now));
        let restarts = latest(finding, fresh, stored, facts);
        attach(finding, restarts);
        if !needs_someone {
            return true;
        }
        if has_ended {
            settled.push(finding.clone());
        } else {
            watched.push((finding.clone(), before.map_or(now, |before| before.active_since)));
        }
        false
    });
    let missed = known.into_values().filter(|known| known.needs_someone && !known.is_stopped);
    let mut absent = std::collections::BTreeSet::new();
    for mut known in missed {
        let finding = &known.finding;
        let restarts = latest(finding, ask(finding), of(finding), facts);
        attach(&mut known.finding, restarts);
        absent.insert(known.finding.fingerprint);
        watched.push((known.finding, known.active_since));
    }
    let candidates: Vec<crate::cause::Candidate<'_>> = watched
        .iter()
        .map(|(finding, started_at)| crate::cause::Candidate {
            finding,
            started_at: *started_at,
            is_now: true,
        })
        .collect();
    let over = over(&candidates, now);
    for (index, (finding, _)) in watched.into_iter().enumerate() {
        if over.contains(&index) {
            settled.push(finding);
        } else if !absent.contains(&finding.fingerprint) {
            findings.push(finding);
        }
    }
    settled
}

fn over(
    candidates: &[crate::cause::Candidate<'_>],
    now: time::OffsetDateTime,
) -> std::collections::BTreeSet<usize> {
    let is_over = |index: &usize| {
        of(candidates[*index].finding).is_some_and(|restarts| restarts.is_over(now))
    };
    let mut alone: std::collections::BTreeSet<usize> = (0..candidates.len()).collect();
    let mut found = std::collections::BTreeSet::new();
    for cluster in crate::cause::clusters(candidates) {
        if cluster.cause != crate::cause::Cause::Restarts {
            continue;
        }
        for member in &cluster.members {
            alone.remove(member);
        }
        if cluster.members.iter().all(is_over) {
            found.extend(cluster.members);
        }
    }
    found.extend(alone.into_iter().filter(is_over));
    found
}

pub(crate) fn together(members: &[Option<&Restarts>]) -> Vec<bool> {
    let from_machines =
        members.iter().flatten().filter(|restarts| !restarts.machines.is_empty()).count();
    let is_about_machines = from_machines >= TOGETHER_MIN;
    let boots = members.iter().flatten().flat_map(|restarts| &restarts.machines);
    let origin = boots
        .map(|machine| machine.at)
        .max()
        .or_else(|| members.iter().flatten().map(|restarts| restarts.first_at).max());
    let belongs = |restarts: &Restarts| {
        let has_cause = !is_about_machines || !restarts.machines.is_empty();
        has_cause && !origin.is_some_and(|origin| goes_on(restarts.last_at, origin))
    };
    let kept: Vec<bool> = members.iter().map(|restarts| restarts.is_none_or(belongs)).collect();
    if kept.contains(&true) { kept } else { vec![true; members.len()] }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Origin {
    Machines(Vec<Moment>),
    Shared(Moment),
    Unknown,
}

pub(crate) fn origin(members: &[Option<&Restarts>]) -> Origin {
    let Some(known) = members.iter().copied().collect::<Option<Vec<&Restarts>>>() else {
        return Origin::Unknown;
    };
    if known.iter().all(|restarts| !restarts.machines.is_empty()) {
        let mut machines: Vec<Moment> = Vec::new();
        for machine in known.iter().flat_map(|restarts| &restarts.machines) {
            if !machines.iter().any(|other| other.name == machine.name) {
                machines.push(machine.clone());
            }
        }
        machines.sort_by(|left, right| left.name.cmp(&right.name));
        return Origin::Machines(machines);
    }
    let first = known.first().map_or(&[][..], |restarts| &restarts.shared);
    let shared = first.iter().find_map(|service| {
        let uses = |restarts: &&Restarts| {
            restarts.shared.iter().find(|other| other.name == service.name).map(|other| other.at)
        };
        let times = known.iter().map(uses).collect::<Option<Vec<_>>>()?;
        Some(Moment { name: service.name.clone(), at: times.into_iter().min()? })
    });
    shared.map_or(Origin::Unknown, Origin::Shared)
}

pub(crate) fn note(members: &[Option<&Restarts>]) -> String {
    assert!(!members.is_empty(), "a row has members");
    let minutes = SETTLED_AFTER.whole_minutes();
    match origin(members) {
        Origin::Machines(machines) => {
            let restarted = restarted(&machines, "machines");
            if members.iter().flatten().any(|restarts| restarts.goes_on()) {
                return format!(
                    "{restarted}, and these programs keep restarting since then. Look first at \
                     the last lines that one of them logged before it stopped."
                );
            }
            format!(
                "{restarted}, just before these programs did. There is nothing to fix if they \
                 stay up: this leaves the list once all of them have been healthy for {minutes} \
                 minutes."
            )
        },
        Origin::Shared(service) => format!(
            "{} restarted first, at {}, and all of these use it. Look first at why it restarted.",
            service.name,
            crate::problem::words::moment(service.at),
        ),
        Origin::Unknown => {
            let first = members.iter().flatten().map(|restarts| restarts.first_at).min();
            let when = first.map_or_else(String::new, |at| {
                format!(" at {}", crate::problem::words::moment(at))
            });
            format!(
                "They restarted together{when}, and the cause isn't known. Look first at what \
                 they share: a machine, a database, a setting or a deploy."
            )
        },
    }
}

pub(crate) fn names(moments: &[Moment], many: &str) -> String {
    if moments.len() > NAMED_MAX {
        return format!("{} {many}", moments.len());
    }
    let names: Vec<String> = moments.iter().map(|moment| moment.name.clone()).collect();
    crate::problem::words::list(&names)
}

pub(crate) fn restarted(moments: &[Moment], many: &str) -> String {
    let times = || moments.iter().map(|moment| moment.at);
    let (Some(first), Some(last)) = (times().min(), times().max()) else {
        unreachable!("a cause has a time");
    };
    let clock = crate::problem::words::clock;
    let when = if clock(first) == clock(last) {
        format!("at {}", crate::problem::words::moment(first))
    } else {
        format!("between {} and {}", clock(first), crate::problem::words::moment(last))
    };
    format!("{} restarted {when}", names(moments, many))
}
