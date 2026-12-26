pub(crate) const VERSIONS_COMPARED_MAX: usize = 8;

pub(crate) struct Queries {
    pub(crate) running: String,
    pub(crate) restarts: String,
    pub(crate) not_ready: String,
    pub(crate) unhealthy: String,
}

impl Queries {
    pub(crate) fn of(repository_name: &str) -> Self {
        let quoted = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
        let name = quoted(repository_name);
        let image = quoted(&sentinel::scope::escape_regex(repository_name));
        let containers = format!(
            "(kube_pod_container_info{{repo=\"{name}\"}} or \
             kube_pod_container_info{{image=~\"(.*/)?{image}(-[a-z0-9-]+)?[:@].*\"}})"
        );
        let pods = format!("max by (namespace, pod) ({containers})");
        let not_ready = "kube_pod_status_ready{condition=\"false\"}";
        let evicted = "(kube_pod_status_phase{phase=\"Failed\"} == 1)";
        let finished = "(kube_pod_status_phase{phase=~\"Succeeded|Failed\"} == 1)";
        Self {
            restarts: format!(
                "sum(increase(kube_pod_container_status_restarts_total[1h]) \
                 * on (namespace, pod) group_left () {pods})"
            ),
            not_ready: format!(
                "sum((min_over_time({not_ready}[10m]) \
                 and on (namespace, pod) {not_ready} offset 10m == 1 \
                 unless on (namespace, pod) {finished}) \
                 * on (namespace, pod) group_left () {pods})"
            ),
            unhealthy: format!(
                "count(argocd_app_info{{health_status=~\"Degraded|Missing\"}} \
                 * on (dest_namespace) group_left () label_replace(max by (namespace) ({pods}), \
                 \"dest_namespace\", \"$1\", \"namespace\", \"(.*)\"))"
            ),
            running: format!("{containers} unless on (namespace, pod) {evicted}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub deployment: String,
    pub version: Option<database::types::fixes::RunningVersion>,
}

fn deployment_of(pod: &str) -> &str {
    let is_random = |part: &str, lengths: std::ops::RangeInclusive<usize>| {
        lengths.contains(&part.len())
            && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    let Some((rest, last)) = pod.rsplit_once('-') else { return pod };
    if last.bytes().all(|byte| byte.is_ascii_digit()) && !last.is_empty() {
        return rest;
    }
    if !is_random(last, 5..=5) {
        return pod;
    }
    match rest.rsplit_once('-') {
        Some((name, set)) if is_random(set, 6..=10) => name,
        _ => rest,
    }
}

fn version_of(labels: &crate::fixes::Labels) -> Option<database::types::fixes::RunningVersion> {
    if let Some(sha) = labels.get("sha") {
        return sha.as_str().try_into().ok();
    }
    let image = labels.get("image")?;
    let named = image.split_once('@').map_or(image.as_str(), |(named, _)| named);
    let (_, tag) = named.rsplit_once(':')?;
    tag.strip_prefix("sha-").unwrap_or(tag).try_into().ok()
}

#[must_use]
pub fn running(samples: &[crate::fixes::Sample]) -> Vec<Running> {
    let mut found: Vec<Running> = samples
        .iter()
        .filter(|sample| sample.value > 0.0)
        .filter_map(|sample| {
            let pod = sample.labels.get("pod").map(String::as_str);
            let named = sample.labels.get("deployment").map(String::as_str);
            let deployment = named.or_else(|| pod.map(deployment_of))?;
            Some(Running { deployment: deployment.to_owned(), version: version_of(&sample.labels) })
        })
        .collect();
    found.sort_by(|left, right| {
        (&left.deployment, &left.version).cmp(&(&right.deployment, &right.version))
    });
    found.dedup();
    found
}

pub type Compared =
    std::collections::BTreeMap<database::types::fixes::RunningVersion, crate::fixes::Holds>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rollout {
    Runs(database::types::fixes::RunningVersion),
    Partly,
    NotYet,
    Unknown(String),
}

#[must_use]
pub fn rollout(
    running: &[Running],
    compared: &Compared,
    service: Option<&str>,
    known: Option<&database::types::fixes::RunningVersion>,
) -> Rollout {
    let is_named = running.iter().any(|found| Some(found.deployment.as_str()) == service);
    let watched: Vec<&Running> = running
        .iter()
        .filter(|found| !is_named || Some(found.deployment.as_str()) == service)
        .collect();
    if watched.is_empty() {
        return Rollout::Unknown("the cluster's metrics show no pod of this repository".to_owned());
    }
    let mut deployments: std::collections::BTreeMap<&str, Vec<crate::fixes::Holds>> =
        std::collections::BTreeMap::new();
    for found in &watched {
        let holds = found
            .version
            .as_ref()
            .and_then(|version| compared.get(version).copied())
            .unwrap_or(crate::fixes::Holds::UnknownVersion);
        deployments.entry(found.deployment.as_str()).or_default().push(holds);
    }
    let moved: Vec<&database::types::fixes::RunningVersion> = watched
        .iter()
        .filter(|found| {
            deployments[found.deployment.as_str()]
                .iter()
                .all(|holds| *holds == crate::fixes::Holds::Yes)
        })
        .filter_map(|found| found.version.as_ref())
        .collect();
    if let Some(version) = known.filter(|known| moved.contains(known)) {
        return Rollout::Runs(version.clone());
    }
    if let Some(version) = moved.first() {
        return Rollout::Runs((*version).clone());
    }
    let is_unknown = |holds: &Vec<crate::fixes::Holds>| {
        holds.iter().all(|holds| *holds == crate::fixes::Holds::UnknownVersion)
    };
    if deployments.values().all(is_unknown) {
        return Rollout::Unknown(
            "the running images don't say which commit they come from".to_owned(),
        );
    }
    if watched.iter().any(|found| is_left_out(found, compared)) {
        return Rollout::Unknown("too many versions of this repository run at once".to_owned());
    }
    if deployments.values().flatten().any(|holds| *holds == crate::fixes::Holds::Yes) {
        return Rollout::Partly;
    }
    Rollout::NotYet
}

fn is_left_out(found: &Running, compared: &Compared) -> bool {
    found.version.as_ref().is_some_and(|version| !compared.contains_key(version))
}

#[cfg(test)]
mod tests {
    const FIXED: &str = "aaaaaaa";
    const OLD: &str = "bbbbbbb";
    const FOREIGN: &str = "ccccccc";

    fn labels(pairs: &[(&str, &str)]) -> crate::fixes::Sample {
        crate::fixes::Sample {
            labels: pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            value: 1.0,
        }
    }

    fn pod(deployment: &str, version: Option<&str>) -> super::Running {
        super::Running {
            deployment: deployment.to_owned(),
            version: version.map(|version| version.try_into().unwrap()),
        }
    }

    fn decide(running: &[super::Running], service: Option<&str>) -> super::Rollout {
        let compared = [
            (FIXED, crate::fixes::Holds::Yes),
            (OLD, crate::fixes::Holds::No),
            (FOREIGN, crate::fixes::Holds::UnknownVersion),
        ]
        .into_iter()
        .map(|(version, holds)| (version.try_into().unwrap(), holds))
        .collect();
        super::rollout(running, &compared, service, None)
    }

    #[test]
    fn versions_come_from_the_label_or_the_tag_of_the_image() {
        let found = super::running(&[
            labels(&[("deployment", "shop"), ("sha", FIXED), ("pod", "shop-1")]),
            labels(&[
                ("pod", "shop-web-7d9f8c6b5d-x2x4z"),
                ("image", "registry.example/acme/shop-web:sha-bbbbbbb@sha256:00"),
            ]),
            labels(&[("pod", "shop-db-0"), ("image", "registry.example/acme/shop:latest")]),
        ]);
        assert_eq!(
            found,
            [pod("shop", Some(FIXED)), pod("shop-db", None), pod("shop-web", Some(OLD))]
        );
    }

    #[test]
    fn a_deploy_counts_once_every_pod_of_a_deployment_has_the_fix() {
        let runs = |version: &str| super::Rollout::Runs(version.try_into().unwrap());
        let (new, old) = (pod("shop", Some(FIXED)), pod("shop", Some(OLD)));
        assert_eq!(decide(std::slice::from_ref(&new), None), runs(FIXED));
        assert_eq!(decide(&[new.clone(), old.clone()], None), super::Rollout::Partly);
        assert_eq!(decide(std::slice::from_ref(&old), None), super::Rollout::NotYet);
        let web = pod("shop-web", Some(OLD));
        assert_eq!(decide(&[new.clone(), web.clone()], None), runs(FIXED));
        assert_eq!(decide(&[new.clone(), web], Some("shop-web")), super::Rollout::NotYet);
        let foreign = pod("other", Some(FOREIGN));
        assert_eq!(decide(&[new, foreign.clone()], Some("gone")), runs(FIXED));
        let uncompared = pod("shop", Some("ddddddd"));
        for blind in [vec![], vec![pod("shop", None)], vec![foreign], vec![old, uncompared]] {
            assert!(matches!(decide(&blind, None), super::Rollout::Unknown(_)), "{blind:?}");
        }
    }

    #[test]
    fn each_cluster_query_has_a_control_that_proves_its_data_arrives() {
        let queries = super::Queries::of("shop.web");
        for query in [&queries.running, &queries.restarts, &queries.not_ready, &queries.unhealthy] {
            let control = sentinel::scope::promql_reports(query);
            assert!(matches!(control, Ok(Some(_))), "{query}: {control:?}");
        }
    }
}
