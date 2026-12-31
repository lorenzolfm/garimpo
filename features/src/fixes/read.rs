const SWEEP_MARGIN: time::Duration = time::Duration::minutes(10);

#[expect(clippy::as_conversions, reason = "a u32 to an i64, which widens, as `From` isn't const")]
const _: () = assert!(
    SWEEP_MARGIN.whole_minutes() + crate::sentinel::suggestions::SLOW_SWEEP_EVERY.whole_minutes()
        < sentinel::check::LEDGER_LAG_MINUTES as i64
);

const NOTHING_ARRIVES: &str = "its data no longer arrives, so silence proves nothing";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moment {
    Start(time::OffsetDateTime),
    BeforeDeploy(time::OffsetDateTime),
    AfterDeploy { deployed_at: time::OffsetDateTime, now: time::OffsetDateTime },
}

impl Moment {
    pub(crate) const fn at(self) -> time::OffsetDateTime {
        match self {
            Self::Start(at) | Self::BeforeDeploy(at) | Self::AfterDeploy { now: at, .. } => at,
        }
    }
}

pub(crate) struct Reader<'a> {
    pub(crate) sources: crate::fixes::Sources<'a>,
    pub(crate) watch: &'a database::queries::fixes::Watch,
    pub(crate) plan: &'a sentinel::check::Plan,
    pub(crate) project_id: Option<database::types::ProjectId>,
    pub(crate) moment: Moment,
}

fn unreadable(why: impl std::fmt::Display) -> sentinel::check::Reading {
    let why = sentinel::redact::redact(&why.to_string()).text;
    let why = sentinel::finding::one_line(&why, 300);
    let why = if why.is_empty() { "it can't be read".to_owned() } else { why };
    sentinel::check::Reading::Unreadable(why)
}

fn found(value: f64) -> sentinel::check::Reading {
    if value.is_finite() {
        sentinel::check::Reading::Found(value)
    } else {
        unreadable("the answer isn't a number")
    }
}

fn fits(sample: &crate::fixes::Sample, labels: &[(String, String)]) -> bool {
    labels.iter().all(|(name, value)| sample.labels.get(name).is_none_or(|found| found == value))
}

fn worst(check: &sentinel::check::Check, samples: &[crate::fixes::Sample]) -> Option<f64> {
    let values =
        samples.iter().filter(|sample| fits(sample, &check.labels)).map(|sample| sample.value);
    sentinel::check::worst(check.comparison, values)
}

fn from_checked(
    check: &sentinel::check::Check,
    outcome: crate::signals::Outcome<crate::signals::Checked>,
) -> sentinel::check::Reading {
    match outcome {
        crate::signals::Outcome::Read(crate::signals::Checked::Values(values)) => {
            sentinel::check::worst(check.comparison, values)
                .map_or(sentinel::check::Reading::Quiet, found)
        },
        crate::signals::Outcome::Read(crate::signals::Checked::Quiet) => {
            sentinel::check::Reading::Quiet
        },
        crate::signals::Outcome::Read(crate::signals::Checked::Silent) => {
            unreadable(NOTHING_ARRIVES)
        },
        crate::signals::Outcome::Refused(refusal) => unreadable(refusal),
    }
}

impl Reader<'_> {
    fn window(&self, minutes: u32) -> crate::signals::Window {
        let seconds = minutes
            .saturating_mul(60)
            .clamp(crate::signals::WINDOW_SECONDS_MIN, crate::signals::WINDOW_SECONDS_MAX);
        crate::signals::Window::ending(self.moment.at(), seconds)
    }

    async fn look(
        &self,
        grafana: crate::fixes::Grafana<'_>,
        uid: &str,
        language: sentinel::check::Language,
        check: &sentinel::check::Check,
    ) -> sentinel::check::Reading {
        let Some(eyes) = self.sources.eyes else {
            return unreadable("garimpo has no Grafana here");
        };
        let ask = |query: &str| {
            let query = query.to_owned();
            async move {
                let question = crate::fixes::Question {
                    datasource_uid: uid,
                    language,
                    query: &query,
                    window_minutes: check.window_minutes,
                    threshold: check.threshold,
                    at: self.moment.at(),
                };
                eyes.look(grafana, question).await
            }
        };
        let samples = match ask(&check.query).await {
            Ok(samples) => samples,
            Err(error) => return unreadable(error),
        };
        let counts_items = language != sentinel::check::Language::Promql;
        let is_silent_at =
            |value: f64| language == sentinel::check::Language::Traceql && value <= 0.0;
        if let Some(value) = worst(check, &samples).filter(|value| !is_silent_at(*value)) {
            return found(value);
        }
        let control = match language {
            sentinel::check::Language::Promql => sentinel::scope::promql_reports(&check.query),
            sentinel::check::Language::Logql => sentinel::scope::logql_reports(&check.query),
            sentinel::check::Language::Traceql => {
                Ok(sentinel::scope::traceql_reports(&check.query))
            },
        };
        let Ok(Some(control)) = control else {
            return unreadable("garimpo can't tell silence from missing data for this query");
        };
        let is_alive = |sample: &crate::fixes::Sample| {
            fits(sample, &check.labels) && (!counts_items || sample.value > 0.0)
        };
        match ask(&control).await {
            Ok(reported) if reported.iter().any(is_alive) => sentinel::check::Reading::Quiet,
            Ok(_) => unreadable(NOTHING_ARRIVES),
            Err(error) => unreadable(error),
        }
    }

    async fn connected(
        &self,
        uid: &str,
        language: sentinel::check::Language,
        check: &sentinel::check::Check,
    ) -> Result<sentinel::check::Reading, database::Error> {
        let wanted = uid.to_owned();
        let connection = self
            .sources
            .pool
            .read(async move |connection| {
                let feeds = database::queries::data_sources::list_feeds(connection).await?;
                let usable = |found: &database::queries::data_sources::FeedRef| {
                    found.feed.uid.as_str() == wanted
                        && found.source.enabled
                        && found.feed.missing_since.is_none()
                };
                let mut feeds = feeds.into_iter().filter(usable);
                let (Some(feed), None) = (feeds.next(), feeds.next()) else {
                    return Ok(None);
                };
                database::queries::data_sources::get_sealed_connection(
                    connection,
                    feed.source.public_id,
                )
                .await
            })
            .await?;
        Ok(match connection {
            Some(connection) => {
                self.look(crate::fixes::Grafana::Connected(&connection), uid, language, check).await
            },
            None => unreadable("its data source was removed, disabled or changed"),
        })
    }

    async fn is_scope_unchanged(&self) -> Result<bool, database::Error> {
        let Some(project_id) = self.project_id else { return Ok(self.plan.scope.is_none()) };
        let mapping = self
            .sources
            .pool
            .read(async move |connection| {
                database::queries::observability::get_project_observability(connection, project_id)
                    .await
            })
            .await?;
        Ok(crate::fixes::plan::scope_text(mapping.as_ref()) == self.plan.scope)
    }

    async fn project(
        &self,
        source: sentinel::check::Source,
        check: &sentinel::check::Check,
    ) -> Result<sentinel::check::Reading, database::Error> {
        let Some(project_id) = self.project_id else {
            return Ok(unreadable("garimpo has no project for this repository"));
        };
        if source == sentinel::check::Source::Database {
            return Ok(unreadable("database checks are no longer supported"));
        }
        if !self.is_scope_unchanged().await? {
            return Ok(unreadable("the project's scope changed after the start"));
        }
        let Some(signals) = self.sources.signals else {
            return Ok(unreadable("garimpo has no Grafana here"));
        };
        let window = self.window(check.window_minutes);
        let read = if source == sentinel::check::Source::Metrics {
            crate::signals::check_metrics(signals, project_id, &check.query, window).await?
        } else if check.is_use_of_logs() {
            crate::signals::check_use_of_logs(signals, project_id, &check.query, window).await?
        } else {
            crate::signals::check_logs(signals, project_id, &check.query, window).await?
        };
        Ok(from_checked(check, read))
    }

    async fn ledger(
        &self,
        check: &sentinel::check::Check,
    ) -> Result<sentinel::check::Reading, database::Error> {
        let database::queries::inbox::Item::Finding(fingerprint) = self.watch.item.clone() else {
            return Ok(unreadable("Sentinel doesn't watch this item"));
        };
        let deployed_at = match self.moment {
            Moment::Start(_) => None,
            Moment::BeforeDeploy(_) => {
                return Ok(unreadable("Sentinel doesn't keep what it saw before"));
            },
            Moment::AfterDeploy { deployed_at, .. } => Some(deployed_at),
        };
        let config = self.sources.config.cloned();
        let window = time::Duration::minutes(i64::from(check.window_minutes));
        self.sources
            .pool
            .read(async move |connection| {
                let row =
                    database::queries::sentinel::get_finding(connection, &fingerprint).await?;
                let Some(row) = row else {
                    return Ok(unreadable("Sentinel no longer has this finding"));
                };
                let Some(deployed_at) = deployed_at else {
                    let absent = *row.absent_sweeps > 0;
                    return Ok(found(if absent { 0.0 } else { 1.0 }));
                };
                if !is_probe_kept(connection, config.as_ref(), &row).await? {
                    return Ok(unreadable("the check that found it was removed"));
                }
                let from = deployed_at + window + SWEEP_MARGIN;
                if row.last_seen >= from {
                    return Ok(found(1.0));
                }
                let control = database::queries::sentinel::control(connection).await?;
                let is_slow = row.kind != database::types::sentinel::SentinelProbeKind::Alert;
                let swept = if is_slow { control.slow_swept_at } else { control.swept_at };
                let is_covered = !row.state.counts_missed_sweeps() || *row.absent_sweeps > 0;
                Ok(if swept.is_some_and(|swept| swept >= from) && is_covered {
                    found(0.0)
                } else {
                    unreadable("Sentinel hasn't looked for it since the deploy")
                })
            })
            .await
    }

    async fn runs(&self) -> Result<sentinel::check::Reading, database::Error> {
        let Some(project_id) = self.project_id else {
            return Ok(unreadable("garimpo has no project for this repository"));
        };
        let until = self.moment.at();
        let since = match self.moment {
            Moment::Start(_) | Moment::BeforeDeploy(_) => {
                until - time::Duration::hours(i64::from(self.plan.watch_hours))
            },
            Moment::AfterDeploy { deployed_at, .. } => deployed_at,
        };
        let count = self
            .sources
            .pool
            .read(async move |connection| {
                database::queries::fixes::count_finished_runs(connection, project_id, since, until)
                    .await
            })
            .await?;
        Ok(found(f64::from(count)))
    }

    async fn insight(
        &self,
        check: &sentinel::check::Check,
    ) -> Result<sentinel::check::Reading, database::Error> {
        let database::queries::inbox::Item::Insight(id) = self.watch.item else {
            return Ok(unreadable("this item has no insight"));
        };
        let before_deploy = match self.moment {
            Moment::Start(_) => {
                return Ok(check.before.map_or(sentinel::check::Reading::Quiet, found));
            },
            Moment::BeforeDeploy(at) => Some(at),
            Moment::AfterDeploy { .. } => None,
        };
        self.sources
            .pool
            .read(async move |connection| {
                let read =
                    database::queries::insights::get_insight_with_project(connection, id).await?;
                let Some(read) = read else {
                    return Ok(unreadable("the insight was removed"));
                };
                if let Some(at) = before_deploy {
                    let measured = crate::insights::measure_until(connection, &read.insight, at);
                    return Ok(measured.await?.map_or_else(
                        || unreadable("too little was measured in the days before the deploy"),
                        |value| found(value.get()),
                    ));
                }
                Ok(evaluation(&read.insight.lifecycle).map_or_else(
                    || unreadable("garimpo still measures it"),
                    |evaluation| found(evaluation.result_value().get()),
                ))
            })
            .await
    }

    async fn read(
        &self,
        check: &sentinel::check::Check,
    ) -> Result<sentinel::check::Reading, database::Error> {
        match &check.place {
            sentinel::check::Place::Sentinel { datasource_uid, language } => {
                let grafana = crate::fixes::Grafana::Sentinel;
                Ok(self.look(grafana, datasource_uid, *language, check).await)
            },
            sentinel::check::Place::Connected { datasource_uid, language } => {
                self.connected(datasource_uid, *language, check).await
            },
            sentinel::check::Place::Project { source } => self.project(*source, check).await,
            sentinel::check::Place::Cited(_) => {
                Ok(unreadable("the cited query is no longer available"))
            },
            sentinel::check::Place::Ledger => self.ledger(check).await,
            sentinel::check::Place::Runs => self.runs().await,
            sentinel::check::Place::Insight => self.insight(check).await,
        }
    }

    pub(crate) async fn read_each(&self) -> Result<Vec<sentinel::check::Reading>, database::Error> {
        let mut readings = Vec::with_capacity(self.plan.checks.len());
        for check in &self.plan.checks {
            let reading = self.read(check);
            readings.push(match tokio::time::timeout(CHECK_TIME_MAX, reading).await {
                Ok(reading) => reading?,
                Err(_) => unreadable("its source took too long to answer"),
            });
        }
        Ok(readings)
    }
}

const CHECK_TIME_MAX: std::time::Duration = std::time::Duration::from_secs(15);

pub(crate) const READ_ALL_TIME_MAX: std::time::Duration = {
    let (mut total, mut check) = (std::time::Duration::ZERO, 0);
    while check < sentinel::check::CHECKS_MAX {
        total = total.saturating_add(CHECK_TIME_MAX);
        check += 1;
    }
    total
};

pub(crate) const fn evaluation(
    lifecycle: &database::types::insights::InsightLifecycle,
) -> Option<&database::types::insights::InsightEvaluation> {
    match lifecycle {
        database::types::insights::InsightLifecycle::Improved { evaluation, .. }
        | database::types::insights::InsightLifecycle::NoChange { evaluation, .. }
        | database::types::insights::InsightLifecycle::Worse { evaluation, .. } => Some(evaluation),
        database::types::insights::InsightLifecycle::Open { .. }
        | database::types::insights::InsightLifecycle::Tracking { .. }
        | database::types::insights::InsightLifecycle::Dismissed { .. } => None,
    }
}

async fn is_probe_kept(
    connection: &mut database::ReadConnection<'_>,
    config: Option<&sentinel::config::Config>,
    row: &database::queries::sentinel::SentinelFinding,
) -> Result<bool, database::Error> {
    let Ok(finding) = crate::sentinel::reconstruct_finding(row) else { return Ok(false) };
    if finding.evidence().is_from_project_probe() {
        let probes = database::queries::observability::list_active_project_probes(connection);
        let slug = finding.project_slug().map(str::to_owned);
        return Ok(probes.await?.iter().any(|probe| {
            probe.probe.name.as_str() == row.probe.as_str()
                && slug.as_deref().is_none_or(|slug| probe.project_slug.as_str() == slug)
        }));
    }
    let Some(config) = config else { return Ok(false) };
    let name = finding.probe();
    Ok(match finding.evidence() {
        sentinel::finding::Evidence::Metric(_) | sentinel::finding::Evidence::Traces(_) => {
            config.metric_probes().iter().any(|probe| probe.name() == name)
        },
        sentinel::finding::Evidence::Logs(_) => {
            config.log_probes().iter().any(|probe| probe.name() == name)
        },
        sentinel::finding::Evidence::Alert(_) => {
            config.alert_probes().iter().any(|probe| probe.name() == name)
        },
        sentinel::finding::Evidence::Test { .. } | sentinel::finding::Evidence::Digest(_) => true,
    })
}
