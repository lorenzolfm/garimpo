pub const SETTLES_FOR: time::Duration = time::Duration::hours(1);
pub const MEASURED_EVERY: time::Duration = time::Duration::days(7);
pub const MEASURED_FOR: time::Duration = time::Duration::days(28);
pub const TRIED_AGAIN_AFTER: time::Duration = time::Duration::hours(1);

const FILED_PAGES_MAX: u16 = 4;
const TRANSACTIONS_PER_PAGE: u16 = 2;
const TRANSACTIONS_PER_MEASURE: u16 = 5;
const ABSOLUTE_CHANGE_MIN: f64 = 1e-9;

pub const TRANSACTIONS_MAX: u16 = FILED_PAGES_MAX * TRANSACTIONS_PER_PAGE
    + 1
    + database::queries::reviews::MEASURED_AT_ONCE_MAX * TRANSACTIONS_PER_MEASURE;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reflected {
    pub closed: u32,
    pub measured: u32,
    pub postponed: u32,
    pub errors: u32,
}

#[must_use]
pub fn outcome(
    before: f64,
    after: Option<f64>,
    after_is_capped: bool,
    better: database::types::analyses::BetterDirection,
) -> database::types::analyses::AnalystInsightOutcome {
    let Some(after) = after.filter(|after| after.is_finite() && before.is_finite()) else {
        return database::types::analyses::AnalystInsightOutcome::Unclear;
    };
    if after_is_capped && after <= before {
        return database::types::analyses::AnalystInsightOutcome::Unclear;
    }
    let threshold = database::types::insights::ThresholdRatio::DEFAULT.get();
    let least = (before.abs() * threshold).max(ABSOLUTE_CHANGE_MIN);
    let gained = match better {
        database::types::analyses::BetterDirection::Lower => before - after,
        database::types::analyses::BetterDirection::Higher => after - before,
    };
    if gained >= least {
        database::types::analyses::AnalystInsightOutcome::Improved
    } else if gained <= -least {
        database::types::analyses::AnalystInsightOutcome::Worse
    } else {
        database::types::analyses::AnalystInsightOutcome::NoChange
    }
}

async fn follow(
    pool: &database::Pool,
    fetcher: &dyn crate::insights::IssueStatusFetcher,
    reflected: &mut Reflected,
) -> Result<(), database::Error> {
    let mut after = None;
    for _ in 0..FILED_PAGES_MAX {
        let page = pool
            .read(async move |connection| {
                database::queries::reviews::list_filed(connection, after).await
            })
            .await?;
        let mut closed = Vec::new();
        for few in page.rows().chunks(crate::fixes::tracking::TRACKED_TOGETHER_MAX) {
            let asked = few
                .iter()
                .map(|followed| {
                    let number = followed.insight.issue_number.unwrap_or_else(|| {
                        unreachable!("only an insight with an issue is followed")
                    });
                    fetcher.fetch_issue_state(
                        &followed.repository.github_owner,
                        &followed.repository.github_repo,
                        followed.repository.installation_id,
                        number,
                    )
                })
                .collect();
            for (followed, answer) in few.iter().zip(crate::fixes::tracking::together(asked).await)
            {
                match answer {
                    Ok(crate::insights::IssueState::Open) => {},
                    Ok(crate::insights::IssueState::Closed { closed_at }) => {
                        closed.push((followed.insight.clone(), closed_at));
                    },
                    Err(error) => {
                        reflected.errors += 1;
                        tracing::warn!(
                            insight = %*followed.insight.public_id,
                            %error,
                            "couldn't read the issue of an insight"
                        );
                    },
                }
            }
        }
        after = page.rows().last().map(|followed| followed.insight.id);
        if !closed.is_empty() {
            reflected.closed += pool
                .write(async move |connection| {
                    let mut recorded = 0;
                    for (insight, closed_at) in &closed {
                        let tracked =
                            database::queries::reviews::tracked_evidence(connection, insight)
                                .await?;
                        let measure_after = tracked.map(|tracked| {
                            let evidence = &tracked.evidence;
                            let window = evidence.window_end - evidence.window_start;
                            *closed_at + window + SETTLES_FOR
                        });
                        let is_new = database::queries::reviews::record_closed(
                            connection,
                            insight.id,
                            *closed_at,
                            measure_after,
                        )
                        .await?;
                        recorded += u32::from(is_new);
                    }
                    Ok(recorded)
                })
                .await?;
        }
        if page.more_after().is_none() {
            return Ok(());
        }
    }
    tracing::warn!("more insights have an open issue than one pass follows");
    Ok(())
}

struct Due {
    insight: database::queries::analyses::Insight,
    tracked: database::queries::reviews::TrackedEvidence,
    feed: Option<database::types::Uuidv7>,
    now: time::OffsetDateTime,
}

async fn due(
    pool: &database::Pool,
    insight: database::queries::analyses::Insight,
) -> Result<Due, database::Error> {
    pool.read(async move |connection| {
        let tracked = database::queries::reviews::tracked_evidence(connection, &insight)
            .await?
            .unwrap_or_else(|| unreachable!("analyst_insights_state_machine: it tracks evidence"));
        let feeds: Vec<database::types::DataSourceFeedId> =
            tracked.evidence.feed_id.into_iter().collect();
        let links = database::queries::reviews::feed_links(connection, &feeds).await?;
        Ok(Due {
            insight: insight.clone(),
            tracked,
            feed: links.first().map(|link| link.feed.public_id),
            now: connection.now().get(),
        })
    })
    .await
}

enum Read {
    Answered(Option<crate::signals::Measurement>),
    Later,
}

async fn read_again(
    garimpo: crate::signals::Garimpo<'_>,
    due: &Due,
    window: &(time::OffsetDateTime, time::OffsetDateTime),
) -> Result<Read, database::Error> {
    let Some(feed) = due.feed else {
        return Ok(Read::Answered(None));
    };
    let evidence = &due.tracked.evidence;
    let labels: crate::signals::Labels = due
        .tracked
        .labels_json
        .clone()
        .and_then(|labels| serde_json::from_value(labels).ok())
        .unwrap_or_default();
    let result = database::queries::signal_queries::Recorded {
        public_id: evidence.result_id,
        feed,
        kind: evidence.kind,
        query: evidence.query.clone(),
        window_start: window.0,
        window_end: window.1,
        step_seconds: evidence.step_seconds,
    };
    let citation =
        crate::signals::Citation { result: &result, measure: evidence.measure, series: &labels };
    let measured = crate::signals::measure_again(garimpo, due.insight.project_id, citation).await?;
    Ok(match measured {
        crate::signals::Outcome::Read(measurement) => Read::Answered(Some(measurement)),
        crate::signals::Outcome::Refused(refusal) => {
            tracing::info!(
                insight = %*due.insight.public_id, %refusal, "an insight can't be measured"
            );
            if refusal.may_pass() { Read::Later } else { Read::Answered(None) }
        },
    })
}

async fn measure(
    garimpo: crate::signals::Garimpo<'_>,
    insight: database::queries::analyses::Insight,
    reflected: &mut Reflected,
) -> Result<(), database::Error> {
    let due = due(garimpo.pool, insight).await?;
    let (Some(closed_at), Some(better)) = (due.insight.issue_closed_at, due.insight.tracked_better)
    else {
        unreachable!("analyst_insights_state_machine: a closed issue and a direction")
    };
    let evidence = &due.tracked.evidence;
    let window = (due.now - (evidence.window_end - evidence.window_start), due.now);
    let last_at = closed_at + (evidence.window_end - evidence.window_start) + MEASURED_FOR;
    let measurement = match read_again(garimpo, &due, &window).await? {
        Read::Answered(measurement) => measurement,
        Read::Later if due.now < last_at => {
            let again = due.now + TRIED_AGAIN_AFTER;
            let insight = due.insight;
            let postponed = garimpo
                .pool
                .write(async move |connection| {
                    database::queries::reviews::postpone_measuring(connection, &insight, again)
                        .await
                })
                .await?;
            reflected.postponed += u32::from(postponed);
            return Ok(());
        },
        Read::Later => None,
    };
    let value = measurement.as_ref().and_then(|measurement| measurement.value);
    let is_capped = measurement.as_ref().is_some_and(|measurement| measurement.is_capped);
    let measured = database::queries::reviews::Measured {
        outcome: outcome(evidence.observed_value, value, is_capped, better),
        value: value.filter(|value| value.is_finite()),
        window_start: window.0,
        window_end: window.1,
        points_json: serde_json::json!(
            measurement.map_or_default(|measurement| measurement.points)
        ),
    };
    let next = due.now + MEASURED_EVERY;
    let next = (due.feed.is_some() && next <= last_at).then_some(next);
    let insight = due.insight;
    let recorded = garimpo
        .pool
        .write(async move |connection| {
            database::queries::reviews::record_measured(connection, &insight, &measured, next).await
        })
        .await?;
    reflected.measured += u32::from(recorded);
    Ok(())
}

pub async fn reflect_once(
    garimpo: crate::signals::Garimpo<'_>,
    fetcher: Option<&dyn crate::insights::IssueStatusFetcher>,
) -> Result<Reflected, database::Error> {
    let mut reflected = Reflected::default();
    if let Some(fetcher) = fetcher {
        follow(garimpo.pool, fetcher, &mut reflected).await?;
    }
    let insights = garimpo
        .pool
        .read(async move |connection| database::queries::reviews::list_to_measure(connection).await)
        .await?;
    for insight in insights {
        measure(garimpo, insight, &mut reflected).await?;
    }
    Ok(reflected)
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_outcome_compares_what_was_tracked_before_and_after() {
        let (lower, higher) = (
            database::types::analyses::BetterDirection::Lower,
            database::types::analyses::BetterDirection::Higher,
        );
        let (improved, no_change, worse, unclear) = (
            database::types::analyses::AnalystInsightOutcome::Improved,
            database::types::analyses::AnalystInsightOutcome::NoChange,
            database::types::analyses::AnalystInsightOutcome::Worse,
            database::types::analyses::AnalystInsightOutcome::Unclear,
        );
        for (before, after, is_capped, better, expected) in [
            (10.0, Some(5.0), false, lower, improved),
            (10.0, Some(5.0), false, higher, worse),
            (10.0, Some(9.5), false, lower, no_change),
            (10.0, Some(20.0), false, lower, worse),
            (0.0, Some(0.0), false, lower, no_change),
            (0.0, Some(0.2), false, higher, improved),
            (-10.0, Some(-20.0), false, lower, improved),
            (200.0, Some(200.0), true, lower, unclear),
            (120.0, Some(200.0), true, lower, worse),
            (10.0, None, false, lower, unclear),
        ] {
            let found = super::outcome(before, after, is_capped, better);
            assert_eq!(found, expected, "{before} {after:?} {better:?}");
        }
    }
}
