pub const NODE_WINDOW: time::Duration = time::Duration::minutes(30);
pub const PROBE_WINDOW: time::Duration = time::Duration::minutes(15);
pub const DEPLOY_WINDOW: time::Duration = time::Duration::minutes(30);
pub const NODE_FINDINGS_MIN: usize = 2;
pub const PROBE_SUBJECTS_MIN: usize = 3;
pub const DEPLOY_FINDINGS_MIN: usize = 2;

#[derive(Debug, Clone, Copy)]
pub struct Candidate<'f> {
    pub finding: &'f crate::finding::Finding,
    pub started_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    Node { node: String },
    Probe { probe: crate::learn::ProbeKey, alertname: Option<String> },
    Deploy { namespace: String, workload: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    pub cause: Cause,
    pub title: String,
    pub started_at: time::OffsetDateTime,
    pub members: Vec<usize>,
}

#[derive(Debug, Clone, Copy)]
enum Rule {
    Node,
    Probe,
    Deploy,
}

impl Rule {
    const ORDER: [Self; 3] = [Self::Node, Self::Probe, Self::Deploy];

    const fn window(self) -> time::Duration {
        match self {
            Self::Node => NODE_WINDOW,
            Self::Probe => PROBE_WINDOW,
            Self::Deploy => DEPLOY_WINDOW,
        }
    }

    fn cause(self, finding: &crate::finding::Finding) -> Option<Cause> {
        let label = |name: &str| crate::grade::label(finding, name).map(str::to_owned);
        match self {
            Self::Node => label("node").map(|node| Cause::Node { node }),
            Self::Probe => Some(Cause::Probe {
                probe: crate::learn::ProbeKey {
                    probe: finding.probe().clone(),
                    project: finding.project_slug().map(str::to_owned),
                },
                alertname: finding.alert().map(|alert| alert.alertname().to_owned()),
            }),
            Self::Deploy => Some(Cause::Deploy {
                namespace: label("namespace")?,
                workload: label("workload").or_else(|| label("deployment"))?,
            }),
        }
    }

    fn is_enough(self, members: &[usize], candidates: &[Candidate<'_>]) -> bool {
        match self {
            Self::Node => members.len() >= NODE_FINDINGS_MIN,
            Self::Probe => subjects(members, candidates) >= PROBE_SUBJECTS_MIN,
            Self::Deploy => members.len() >= DEPLOY_FINDINGS_MIN,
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

fn subjects(members: &[usize], candidates: &[Candidate<'_>]) -> usize {
    let distinct: std::collections::BTreeSet<&str> =
        members.iter().map(|member| candidates[*member].finding.subject().as_str()).collect();
    distinct.len()
}

fn shared<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

fn title(cause: &Cause, members: &[usize], candidates: &[Candidate<'_>]) -> String {
    let count = members.len();
    let probe = match cause {
        Cause::Node { node } => return format!("{count} problems on node {node}"),
        Cause::Deploy { workload, .. } => return format!("{count} problems in {workload}"),
        Cause::Probe { probe, .. } => probe,
    };
    let findings = || members.iter().map(|member| candidates[*member].finding);
    let services = subjects(members, candidates);
    let what = match shared(findings().map(crate::grade::symptom)).flatten() {
        Some(crate::grade::Symptom::CrashLoop) => "in a crash loop",
        Some(crate::grade::Symptom::Restarts) => "restarting",
        Some(crate::grade::Symptom::OutOfMemory) => "running out of memory",
        Some(crate::grade::Symptom::CannotStart) => "unable to start",
        Some(crate::grade::Symptom::PublicSiteDown | crate::grade::Symptom::Down) => "down",
        Some(
            crate::grade::Symptom::Backup
            | crate::grade::Symptom::Storage
            | crate::grade::Symptom::Unhealthy,
        )
        | None => {
            let words = probe.probe.as_str().replace(['-', '_'], " ");
            let same = shared(findings().map(crate::finding::Finding::title));
            return format!("{services} services: {}", same.unwrap_or(&words));
        },
    };
    format!("{services} services {what}")
}

#[must_use]
pub fn clusters(candidates: &[Candidate<'_>]) -> Vec<Cluster> {
    let mut order: Vec<usize> = (0..candidates.len())
        .filter(|index| can_share_a_cause(candidates[*index].finding.kind()))
        .collect();
    order.sort_by_key(|index| {
        (candidates[*index].started_at, candidates[*index].finding.fingerprint())
    });
    let mut taken = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for rule in Rule::ORDER {
        let mut groups: std::collections::BTreeMap<Cause, Vec<usize>> =
            std::collections::BTreeMap::new();
        for index in order.iter().filter(|index| !taken.contains(*index)) {
            if let Some(cause) = rule.cause(candidates[*index].finding) {
                groups.entry(cause).or_default().push(*index);
            }
        }
        for (cause, members) in groups {
            let mut rest = members.as_slice();
            while let Some(first) = rest.first() {
                let started_at = candidates[*first].started_at;
                let near = rest.partition_point(|member| {
                    candidates[*member].started_at - started_at <= rule.window()
                });
                let (together, later) = rest.split_at(near);
                if !rule.is_enough(together, candidates) {
                    rest = &rest[1..];
                    continue;
                }
                taken.extend(together.iter().copied());
                found.push(Cluster {
                    title: title(&cause, together, candidates),
                    cause: cause.clone(),
                    started_at,
                    members: together.to_vec(),
                });
                rest = later;
            }
        }
    }
    found
}
