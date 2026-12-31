#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moment {
    Start(time::OffsetDateTime),
    BeforeDeploy(time::OffsetDateTime),
    AfterMerge(time::OffsetDateTime),
}

impl Moment {
    pub(crate) const fn at(self) -> time::OffsetDateTime {
        match self {
            Self::Start(at) | Self::BeforeDeploy(at) | Self::AfterMerge(at) => at,
        }
    }
}

pub(crate) struct Reader<'a> {
    pub(crate) sources: crate::fixes::Sources<'a>,
    pub(crate) watch: &'a database::queries::fixes::Watch,
    pub(crate) plan: &'a crate::check::Plan,
    pub(crate) moment: Moment,
}

fn unreadable(why: impl std::fmt::Display) -> crate::check::Reading {
    let why = crate::redact::redact(&why.to_string()).text;
    let why = crate::text::one_line(&why, 300);
    let why = if why.is_empty() { "it can't be read".to_owned() } else { why };
    crate::check::Reading::Unreadable(why)
}

fn found(value: f64) -> crate::check::Reading {
    if value.is_finite() {
        crate::check::Reading::Found(value)
    } else {
        unreadable("the answer isn't a number")
    }
}

impl Reader<'_> {
    async fn insight(
        &self,
        check: &crate::check::Check,
    ) -> Result<crate::check::Reading, database::Error> {
        let database::queries::inbox::Item::Insight(id) = self.watch.item;
        let before_deploy = match self.moment {
            Moment::Start(_) => {
                return Ok(check.before.map_or(crate::check::Reading::Quiet, found));
            },
            Moment::BeforeDeploy(at) => Some(at),
            Moment::AfterMerge(_) => None,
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
                        || unreadable("too little was measured in the days before the merge"),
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

    pub(crate) async fn read_each(&self) -> Result<Vec<crate::check::Reading>, database::Error> {
        let mut readings = Vec::with_capacity(self.plan.checks.len());
        for check in &self.plan.checks {
            if check.place == crate::check::Place::RetiredProject {
                readings.push(unreadable("the project data source was retired"));
                continue;
            }
            let reading = self.insight(check);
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
    while check < crate::check::CHECKS_MAX {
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
