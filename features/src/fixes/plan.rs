const TRAFFIC_WINDOW_MINUTES: u32 = 24 * 60;
const GUARD_WINDOW_MINUTES: u32 = 60;
const NOT_READY_WINDOW_MINUTES: u32 = 10;
const PROPOSAL_WINDOW_MINUTES: u32 = 60;
const ERROR_LINES_MAX: f64 = 20.0;
const RESTARTS_MAX: f64 = 2.0;
const LOG_LINES_LEFT_SHARE: f64 = 0.1;
const CITED_BETTER_SHARE: f64 = 0.2;
const CITED_CHECKS_MAX: usize = 5;

const ERROR_LINES: &str = r#"|~ "(?i)\\b(error|fatal|panic|panicked|exception)\\b""#;
const NORMAL_LINES: &str = r#"!~ "(?i)\\b(error|warn|warning|fatal|panic|panicked|exception)\\b""#;

const EPHEMERAL_LABELS: [&str; 11] = [
    "pod",
    "pod_name",
    "instance",
    "uid",
    "container_id",
    "image",
    "image_id",
    "sha",
    "endpoint",
    "state",
    "reason",
];

const AFTER_THE_FACT: &str = "The plan was made after the fix, so the values before it for \
     traffic, errors and restarts are missing or too late.";
const LOWER_IS_BETTER: &str = "garimpo took a lower value as better for each cited signal. \
     Change the limit if that is wrong.";
const NO_CLUSTER: &str = "garimpo has no metrics source for the cluster, so it can't see the \
     deploy. Press Check now once the fix runs.";
const NO_MAPPING: &str = "The project has no observability mapping, so its logs are not checked.";

pub(crate) struct Ground {
    repository: Option<String>,
    mapping: Option<database::queries::observability::ProjectObservabilityRow>,
    cluster: Option<String>,
}

#[must_use]
pub(crate) fn scope_text(
    mapping: Option<&database::queries::observability::ProjectObservabilityRow>,
) -> Option<String> {
    let mapping = mapping.filter(|mapping| mapping.enabled)?;
    let services: Vec<String> =
        mapping.service_names_list().iter().map(|service| service.as_str().to_owned()).collect();
    let mut scope =
        format!("namespace {}; services {}", mapping.namespace.as_str(), services.join(", "));
    if let Some(selector) = &mapping.loki_selector {
        scope.push_str("; logs ");
        scope.push_str(selector.as_str());
    }
    if let Some(service) = &mapping.tempo_service {
        scope.push_str("; traces ");
        scope.push_str(service.as_str());
    }
    Some(scope)
}

impl Ground {
    pub(crate) async fn load(
        connection: &mut database::ReadConnection<'_>,
        config: Option<&sentinel::config::Config>,
        project_id: Option<database::types::ProjectId>,
        repository: Option<String>,
    ) -> Result<Self, database::Error> {
        let mapping = match project_id {
            Some(id) => {
                database::queries::observability::get_project_observability(connection, id).await?
            },
            None => None,
        };
        Ok(Self {
            repository,
            mapping: mapping.filter(|mapping| mapping.enabled),
            cluster: config
                .and_then(sentinel::config::Config::cluster_datasource)
                .map(|uid| uid.as_str().to_owned()),
        })
    }

    fn guards(&self) -> Vec<sentinel::check::Check> {
        let mut guards = Vec::new();
        if self.mapping.as_ref().is_some_and(|mapping| !mapping.service_names.is_empty()) {
            guards.push(sentinel::check::Check {
                title: "Error lines in the project's logs in an hour".to_owned(),
                role: sentinel::check::Role::Guard,
                place: sentinel::check::Place::Project { source: sentinel::check::Source::Logs },
                query: ERROR_LINES.to_owned(),
                labels: Vec::new(),
                window_minutes: GUARD_WINDOW_MINUTES,
                comparison: sentinel::config::Comparison::Above,
                threshold: ERROR_LINES_MAX,
                before: None,
            });
            guards.push(sentinel::check::Check {
                title: format!(
                    "Normal log lines in a day, at most {} from each hour, as a sign of use",
                    sentinel::check::USE_LINES_PER_HOUR_MAX
                ),
                role: sentinel::check::Role::Traffic,
                place: sentinel::check::Place::Project { source: sentinel::check::Source::Logs },
                query: NORMAL_LINES.to_owned(),
                labels: Vec::new(),
                window_minutes: TRAFFIC_WINDOW_MINUTES,
                comparison: sentinel::config::Comparison::AtMost,
                threshold: 0.0,
                before: None,
            });
        }
        if let (Some(uid), Some(repository)) = (&self.cluster, &self.repository)
            && let Some((_, name)) = repository.split_once('/')
        {
            let cluster =
                |title: &str, query: String, minutes: u32, threshold: f64| sentinel::check::Check {
                    title: title.to_owned(),
                    role: sentinel::check::Role::Guard,
                    place: sentinel::check::Place::Sentinel {
                        datasource_uid: uid.clone(),
                        language: sentinel::check::Language::Promql,
                    },
                    query,
                    labels: Vec::new(),
                    window_minutes: minutes,
                    comparison: sentinel::config::Comparison::Above,
                    threshold,
                    before: None,
                };
            let queries = crate::fixes::rollout::Queries::of(name);
            guards.extend([
                cluster(
                    "Restarts of its pods in an hour",
                    queries.restarts,
                    GUARD_WINDOW_MINUTES,
                    RESTARTS_MAX,
                ),
                cluster(
                    "Its pods that weren't ready for 10 minutes",
                    queries.not_ready,
                    NOT_READY_WINDOW_MINUTES,
                    0.0,
                ),
                cluster(
                    "Unhealthy Argo CD apps of its namespaces",
                    queries.unhealthy,
                    GUARD_WINDOW_MINUTES,
                    0.0,
                ),
            ]);
        }
        guards
    }

    fn plan(
        &self,
        problem: Vec<sentinel::check::Check>,
        deploy: sentinel::check::Deploy,
    ) -> sentinel::check::Plan {
        let is_cluster = matches!(deploy, sentinel::check::Deploy::Cluster { .. });
        let mut checks = problem;
        if is_cluster {
            checks.extend(self.guards());
        }
        checks.truncate(sentinel::check::CHECKS_MAX);
        let mut plan = sentinel::check::Plan::new(checks, deploy);
        plan.scope = scope_text(self.mapping.as_ref());
        if is_cluster && self.cluster.is_none() {
            plan.notes.push(NO_CLUSTER.to_owned());
        }
        if is_cluster && self.mapping.is_none() {
            plan.notes.push(NO_MAPPING.to_owned());
        }
        plan
    }
}

fn minutes(lookback: std::time::Duration, range: std::ops::RangeInclusive<u32>) -> u32 {
    let minutes = u32::try_from(lookback.as_secs().div_ceil(60)).unwrap_or(u32::MAX);
    minutes.clamp(*range.start(), *range.end())
}

fn stable(labels: &[(String, String)]) -> Vec<(String, String)> {
    labels.iter().filter(|(name, _)| !EPHEMERAL_LABELS.contains(&name.as_str())).cloned().collect()
}

fn ledger(window_minutes: u32) -> sentinel::check::Check {
    sentinel::check::Check {
        title: "Sentinel still reports it (1 is yes)".to_owned(),
        role: sentinel::check::Role::Problem,
        place: sentinel::check::Place::Ledger,
        query: String::new(),
        labels: Vec::new(),
        window_minutes,
        comparison: sentinel::config::Comparison::Above,
        threshold: 0.0,
        before: None,
    }
}

struct Asked<'a> {
    uid: &'a str,
    language: sentinel::check::Language,
    query: &'a str,
}

impl Asked<'_> {
    fn check(
        &self,
        is_connected: bool,
        window_minutes: u32,
        limit: (sentinel::config::Comparison, f64),
        before: f64,
    ) -> sentinel::check::Check {
        let (datasource_uid, language) = (self.uid.to_owned(), self.language);
        let place = if is_connected {
            sentinel::check::Place::Connected { datasource_uid, language }
        } else {
            sentinel::check::Place::Sentinel { datasource_uid, language }
        };
        sentinel::check::Check {
            title: "The value that raised it".to_owned(),
            role: sentinel::check::Role::Problem,
            place,
            query: self.query.to_owned(),
            labels: Vec::new(),
            window_minutes,
            comparison: limit.0,
            threshold: limit.1,
            before: Some(before),
        }
    }
}

fn problem_of(finding: &sentinel::finding::Finding) -> Option<Vec<sentinel::check::Check>> {
    let is_connected = finding.evidence().is_from_project_probe();
    let sweep_minutes = 15;
    Some(match finding.evidence() {
        sentinel::finding::Evidence::Metric(metric) => {
            let lookback = match metric.language() {
                sentinel::config::QueryLanguage::Promql => {
                    sentinel::scope::promql_lookback(metric.query()).unwrap_or_default()
                },
                sentinel::config::QueryLanguage::Logql => {
                    sentinel::scope::logql_lookback(metric.query())
                },
            };
            let window = minutes(lookback, sweep_minutes..=sentinel::check::WATCH_HOURS_MAX * 60);
            let asked = Asked {
                uid: metric.datasource_uid(),
                language: metric.language().into(),
                query: metric.query(),
            };
            let limit = (metric.comparison(), metric.threshold());
            let mut check = asked.check(is_connected, window, limit, metric.value());
            check.labels = stable(metric.labels());
            vec![check, ledger(window)]
        },
        sentinel::finding::Evidence::Traces(traces) => {
            let window = minutes(
                std::time::Duration::from_secs(traces.window_seconds().into()),
                sweep_minutes..=sentinel::check::WINDOW_MINUTES_MAX,
            );
            let is_traceql = traces.query().trim_start().starts_with('{');
            let asked = Asked {
                uid: traces.datasource_uid(),
                language: if is_traceql {
                    sentinel::check::Language::Traceql
                } else {
                    sentinel::check::Language::Promql
                },
                query: traces.query(),
            };
            let limit = (traces.comparison(), traces.threshold());
            let mut check = asked.check(is_connected, window, limit, traces.value());
            if !is_traceql {
                check.labels = stable(traces.labels());
            }
            vec![check, ledger(window)]
        },
        sentinel::finding::Evidence::Logs(logs) => {
            let window =
                logs.window_minutes().clamp(sweep_minutes, sentinel::check::WINDOW_MINUTES_MAX);
            let asked = Asked {
                uid: logs.datasource_uid(),
                language: sentinel::check::Language::Logql,
                query: logs.volume_query(),
            };
            let left = (logs.current() * LOG_LINES_LEFT_SHARE).floor();
            let limit = (sentinel::config::Comparison::Above, logs.baseline().max(left));
            let mut check = asked.check(is_connected, window, limit, logs.current());
            "Log lines like the ones that raised it".clone_into(&mut check.title);
            vec![check, ledger(window)]
        },
        sentinel::finding::Evidence::Alert(_) => vec![ledger(sweep_minutes)],
        sentinel::finding::Evidence::Test { .. } => {
            let runs = sentinel::check::Check {
                title: "Finished runs of the project".to_owned(),
                role: sentinel::check::Role::Traffic,
                place: sentinel::check::Place::Runs,
                query: String::new(),
                labels: Vec::new(),
                window_minutes: sweep_minutes,
                comparison: sentinel::config::Comparison::AtMost,
                threshold: 0.0,
                before: None,
            };
            vec![ledger(sweep_minutes), runs]
        },
        sentinel::finding::Evidence::Digest(_) => return None,
    })
}

pub(crate) fn of_finding(
    finding: &sentinel::finding::Finding,
    ground: &Ground,
) -> Option<sentinel::check::Plan> {
    let problem = problem_of(finding)?;
    let is_test = matches!(finding.evidence(), sentinel::finding::Evidence::Test { .. });
    let deploy = if is_test {
        sentinel::check::Deploy::Merge
    } else {
        let service = match finding.evidence() {
            sentinel::finding::Evidence::Metric(metric) => metric
                .labels()
                .iter()
                .find(|(name, _)| name == "deployment")
                .map(|(_, value)| value.clone()),
            _ => None,
        };
        sentinel::check::Deploy::Cluster { service }
    };
    Some(ground.plan(problem, deploy))
}

fn of_insight(
    insight: &database::queries::insights::Insight,
    ground: &Ground,
) -> sentinel::check::Plan {
    let baseline = insight.baseline_value.get();
    let days = u32::try_from(insight.reflect_window_days.days()).unwrap_or(1);
    let hours = days
        .saturating_mul(24)
        .clamp(sentinel::check::WATCH_HOURS_MIN, sentinel::check::WATCH_HOURS_MAX);
    let check = sentinel::check::Check {
        title: format!(
            "{} of {}, measured by garimpo",
            insight.target.metric(),
            insight.target.scope()
        )
        .chars()
        .take(sentinel::check::TITLE_MAX_CHARS)
        .collect(),
        role: sentinel::check::Role::Problem,
        place: sentinel::check::Place::Insight,
        query: String::new(),
        labels: Vec::new(),
        window_minutes: (hours * 60).min(sentinel::check::WINDOW_MINUTES_MAX),
        comparison: sentinel::config::Comparison::Above,
        threshold: baseline * (1.0 - insight.threshold_ratio.get()),
        before: Some(baseline),
    };
    let mut plan = ground.plan(vec![check], sentinel::check::Deploy::Merge);
    plan.watch_hours = hours;
    plan
}

fn cited_check(
    signal: &database::queries::suggestions::SignalEvidence,
    recorded: Option<&database::queries::signal_queries::Recorded>,
) -> sentinel::check::Check {
    let goal = signal.goal.unwrap_or(database::types::fixes::MetricGoal::Lower);
    let observed = signal.observed_value;
    let step = observed.abs() * CITED_BETTER_SHARE;
    let (comparison, threshold) = match goal {
        database::types::fixes::MetricGoal::Lower => {
            (sentinel::config::Comparison::Above, observed - step)
        },
        database::types::fixes::MetricGoal::Higher => {
            (sentinel::config::Comparison::Below, observed + step)
        },
    };
    let window = signal.window_end - signal.window_start;
    let window = std::time::Duration::from_secs(window.whole_seconds().unsigned_abs());
    sentinel::check::Check {
        title: sentinel::finding::one_line(signal.note.as_str(), sentinel::check::TITLE_MAX_CHARS),
        role: sentinel::check::Role::Problem,
        place: sentinel::check::Place::Cited(sentinel::check::Cited {
            feed_public_id: recorded.map(|recorded| recorded.feed.to_string()),
            kind: signal.kind.label().to_owned(),
            measure: signal.measure.label().to_owned(),
            series: signal.series.as_ref().map(|series| series.as_str().to_owned()),
            step_seconds: recorded
                .and_then(|recorded| recorded.step_seconds)
                .and_then(|step| u32::try_from(*step).ok()),
        }),
        query: signal.query.as_str().to_owned(),
        labels: Vec::new(),
        window_minutes: minutes(window, 1..=sentinel::check::WINDOW_MINUTES_MAX),
        comparison,
        threshold,
        before: Some(observed),
    }
}

fn of_suggestion(
    detail: &database::queries::suggestions::Detail,
    recorded: &[database::queries::signal_queries::Recorded],
    ground: &Ground,
) -> Option<sentinel::check::Plan> {
    if detail.signals.is_empty() {
        return None;
    }
    let checks = detail
        .signals
        .iter()
        .take(CITED_CHECKS_MAX)
        .map(|signal| {
            let found = recorded.iter().find(|found| found.public_id == signal.result_id);
            cited_check(signal, found)
        })
        .collect();
    let mut plan = ground.plan(checks, sentinel::check::Deploy::Cluster { service: None });
    if detail.signals.iter().any(|signal| signal.goal.is_none()) {
        plan.notes.push(LOWER_IS_BETTER.to_owned());
    }
    Some(plan)
}

pub(crate) async fn ground_of_finding(
    connection: &mut database::ReadConnection<'_>,
    config: Option<&sentinel::config::Config>,
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
) -> Result<Ground, database::Error> {
    let repository = row
        .issue_repo
        .as_ref()
        .map(|repo| repo.as_str().to_owned())
        .or_else(|| finding.project_repo().map(ToString::to_string))
        .or_else(|| config.map(|config| config.route_finding(finding).repo.to_string()));
    let projects = crate::inbox::sources::Projects::load(connection).await?;
    let project_id = repository.as_deref().and_then(|repo| projects.id_of_repo(repo));
    Ground::load(connection, config, project_id, repository).await
}

pub(crate) async fn default_plan(
    connection: &mut database::ReadConnection<'_>,
    config: Option<&sentinel::config::Config>,
    item: &database::queries::inbox::Item,
) -> Result<Option<sentinel::check::Plan>, database::Error> {
    match item {
        database::queries::inbox::Item::Finding(fingerprint) => {
            let Some(row) =
                database::queries::sentinel::get_finding(connection, fingerprint).await?
            else {
                return Ok(None);
            };
            let Ok(finding) = crate::sentinel::reconstruct_finding(&row) else {
                return Ok(None);
            };
            let ground = ground_of_finding(connection, config, &row, &finding).await?;
            Ok(of_finding(&finding, &ground))
        },
        database::queries::inbox::Item::Insight(id) => {
            let found =
                database::queries::insights::get_insight_with_project(connection, *id).await?;
            let Some(found) = found else { return Ok(None) };
            let repository =
                format!("{}/{}", found.github_owner.as_str(), found.github_repo.as_str());
            let project_id = Some(found.insight.project_id);
            let ground = Ground::load(connection, config, project_id, Some(repository)).await?;
            Ok(Some(of_insight(&found.insight, &ground)))
        },
        database::queries::inbox::Item::Suggestion(id) => {
            let Some(listed) =
                database::queries::suggestions::listed_by_id(connection, *id).await?
            else {
                return Ok(None);
            };
            let public_id = listed.suggestion.public_id;
            let Some(detail) = database::queries::suggestions::get(connection, public_id).await?
            else {
                return Ok(None);
            };
            let project_id = listed.suggestion.project_id;
            let cited: Vec<_> = detail.signals.iter().map(|signal| signal.result_id).collect();
            let recorded =
                database::queries::signal_queries::by_public_ids(connection, project_id, &cited)
                    .await?;
            let repository =
                format!("{}/{}", listed.github_owner.as_str(), listed.github_repo.as_str());
            let ground =
                Ground::load(connection, config, Some(project_id), Some(repository)).await?;
            Ok(of_suggestion(&detail, &recorded, &ground))
        },
    }
}

#[must_use]
pub const fn starts(plan: &sentinel::check::Plan) -> &'static str {
    match &plan.deploy {
        sentinel::check::Deploy::Merge => "It takes effect when the pull request is merged.",
        sentinel::check::Deploy::Cluster { .. } => {
            "The check starts when the version that contains the fix runs."
        },
    }
}

#[must_use]
pub fn digest(plan: &sentinel::check::Plan) -> String {
    let mut shape = String::new();
    for check in &plan.checks {
        for part in [&check.title, &check.query] {
            shape.push_str(part);
            shape.push('\0');
        }
    }
    let digest = <sha2::Sha256 as sha2::Digest>::digest(shape.as_bytes());
    let mut head = [0; 8];
    head.copy_from_slice(&digest[..8]);
    format!("{:016x}", u64::from_be_bytes(head))
}

#[derive(Debug, Clone, PartialEq)]
pub enum KeptOrNew {
    Kept { position: usize, comparison: sentinel::config::Comparison, threshold: f64 },
    New(sentinel::check::Proposal),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    pub digest: String,
    pub watch_hours: Option<u32>,
    pub checks: Vec<KeptOrNew>,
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
                write!(formatter, "at most {} checks", sentinel::check::CHECKS_MAX)
            },
            Self::BadHours => write!(
                formatter,
                "watch for {} to {} hours",
                sentinel::check::WATCH_HOURS_MIN,
                sentinel::check::WATCH_HOURS_MAX
            ),
            Self::BadCheck(why) => formatter.write_str(why),
        }
    }
}

impl std::error::Error for BadPlan {}

pub(crate) fn window_of(proposal: &sentinel::check::Proposal) -> u32 {
    match proposal.source {
        sentinel::check::Source::Metrics => {
            let lookback = sentinel::scope::promql_lookback(&proposal.query).unwrap_or_default();
            minutes(lookback, PROPOSAL_WINDOW_MINUTES..=sentinel::check::WINDOW_MINUTES_MAX)
        },
        sentinel::check::Source::Logs | sentinel::check::Source::Database => {
            PROPOSAL_WINDOW_MINUTES
        },
    }
}

fn accepted(proposal: &sentinel::check::Proposal) -> Result<sentinel::check::Check, String> {
    let proposal = proposal.checked().map_err(|error| error.to_string())?;
    let scoped = match proposal.source {
        sentinel::check::Source::Metrics => sentinel::scope::MetricsScope::new(&["any"], &["any"])
            .and_then(|scope| scope.scope(&proposal.query, 3_600))
            .map(drop),
        sentinel::check::Source::Logs => sentinel::scope::LogScope::new("any", &["any"])
            .and_then(|scope| scope.scope(&proposal.query))
            .map(drop),
        sentinel::check::Source::Database => Ok(()),
    };
    scoped.map_err(|refused| format!("{}: {refused}", proposal.title))?;
    let window = window_of(&proposal);
    Ok(proposal.into_check(window))
}

#[must_use]
pub(crate) fn valid_proposals(
    proposals: &[sentinel::check::Proposal],
) -> Vec<sentinel::check::Proposal> {
    proposals
        .iter()
        .filter(|proposal| accepted(proposal).is_ok())
        .take(sentinel::check::PROPOSALS_MAX)
        .cloned()
        .collect()
}

pub(crate) fn edit(
    mut plan: sentinel::check::Plan,
    edited: &Edited,
) -> Result<sentinel::check::Plan, BadPlan> {
    if digest(&plan) != edited.digest {
        return Err(BadPlan::Changed);
    }
    if edited.checks.len() > sentinel::check::CHECKS_MAX {
        return Err(BadPlan::TooManyChecks);
    }
    let mut checks: Vec<sentinel::check::Check> = Vec::with_capacity(edited.checks.len());
    let mut kept = std::collections::BTreeSet::new();
    for wanted in &edited.checks {
        checks.push(match wanted {
            KeptOrNew::Kept { position, comparison, threshold } => {
                let mut check = plan.checks.get(*position).cloned().ok_or(BadPlan::Changed)?;
                if !kept.insert(*position) {
                    return Err(BadPlan::Changed);
                }
                if !threshold.is_finite() {
                    let bad = sentinel::check::BadCheck::BadThreshold;
                    return Err(BadPlan::BadCheck(bad.to_string()));
                }
                (check.comparison, check.threshold) = (*comparison, *threshold);
                check
            },
            KeptOrNew::New(proposal) => accepted(proposal).map_err(BadPlan::BadCheck)?,
        });
    }
    plan.checks = checks;
    if !plan.has_a_problem_check() {
        return Err(BadPlan::NoProblemCheck);
    }
    let hours = edited.watch_hours.unwrap_or(plan.watch_hours);
    let range = sentinel::check::WATCH_HOURS_MIN..=sentinel::check::WATCH_HOURS_MAX;
    if !range.contains(&hours) {
        return Err(BadPlan::BadHours);
    }
    plan.watch_hours = hours.max(plan.watch_hours_least());
    Ok(plan)
}

pub(crate) fn made_late(mut plan: sentinel::check::Plan) -> sentinel::check::Plan {
    plan.notes.push(AFTER_THE_FACT.to_owned());
    plan
}
