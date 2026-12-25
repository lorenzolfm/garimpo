#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    pub query: database::types::observability::ObservabilityProbeQuery,
    pub threshold: Option<database::types::observability::ProbeThreshold>,
    pub window_seconds: database::types::observability::ObservabilityWindowSeconds,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum TryOutcome {
    Tried(crate::signals::Tried),
    NotFound,
    Decided(database::queries::analyses::ProposalState),
    Invalid(database::types::observability::ObservabilityValueError),
    Refused(crate::signals::Refusal),
}

pub async fn try_probe(
    garimpo: crate::signals::Garimpo<'_>,
    public_id: database::types::Uuidv7,
    edited: Edited,
) -> Result<TryOutcome, database::Error> {
    let found = garimpo
        .pool
        .read(async move |connection| {
            let proposal = database::queries::reviews::get_proposal(connection, public_id).await?;
            let Some(proposal) = proposal else {
                return Ok(None);
            };
            let feed =
                database::queries::data_sources::get_feed_by_id(connection, proposal.feed_id)
                    .await?
                    .unwrap_or_else(|| unreachable!("probe_proposals refers to its feed"));
            Ok(Some((proposal, feed.feed, connection.now().get())))
        })
        .await?;
    let Some((proposal, feed, now)) = found else {
        return Ok(TryOutcome::NotFound);
    };
    if proposal.state() != database::queries::analyses::ProposalState::Open {
        return Ok(TryOutcome::Decided(proposal.state()));
    }
    let query = edited.query.as_str().to_owned();
    let spec = database::types::observability::ValidatedProbeSpec::try_new(
        proposal.kind,
        feed.feed_type,
        edited.query,
        edited.threshold,
        edited.window_seconds,
        proposal.severity,
    );
    if let Err(error) = spec {
        return Ok(TryOutcome::Invalid(error));
    }
    let trial = crate::signals::Trial {
        kind: crate::signals::SignalKind::of(proposal.kind),
        feed: crate::observability::FeedChoice::PublicId(feed.public_id),
        query: query
            .try_into()
            .unwrap_or_else(|error| unreachable!("a probe's query is a signal query: {error}")),
        threshold: edited.threshold,
        window_seconds: edited.window_seconds,
    };
    Ok(match crate::signals::backtest(garimpo, proposal.project_id, &trial, now).await? {
        crate::signals::Outcome::Read(tried) => TryOutcome::Tried(tried),
        crate::signals::Outcome::Refused(refusal) => TryOutcome::Refused(refusal),
    })
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum AcceptOutcome {
    Accepted(Box<database::queries::observability::ProjectProbeWithFeed>),
    NotFound,
    Decided(database::queries::analyses::ProposalState),
    NameTaken,
    TooManyProbes,
    UnusableFeed(crate::observability::UnusableFeed),
    Invalid(database::types::observability::ObservabilityValueError),
    Refused(crate::signals::Refusal),
}

pub async fn accept_probe(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    name: database::types::sentinel::SentinelProbeName,
    severity: database::types::observability::ProjectProbeSeverity,
    edited: Edited,
) -> Result<AcceptOutcome, database::Error> {
    pool.write(async move |connection| {
        let found = database::queries::reviews::lock_proposal(connection, public_id).await?;
        let Some(proposal) = found else {
            return Ok(AcceptOutcome::NotFound);
        };
        if proposal.state() != database::queries::analyses::ProposalState::Open {
            return Ok(AcceptOutcome::Decided(proposal.state()));
        }
        let project_id = proposal.project_id;
        let taken = database::queries::observability::get_project_probe_by_name(
            connection, project_id, &name,
        )
        .await?;
        if taken.is_some() {
            return Ok(AcceptOutcome::NameTaken);
        }
        let query = if edited.query == proposal.query {
            proposal.query.clone()
        } else {
            let scope = match crate::signals::ProjectScope::of(connection, project_id).await? {
                Ok(scope) => scope,
                Err(refusal) => return Ok(AcceptOutcome::Refused(refusal)),
            };
            let kind = crate::signals::SignalKind::of(proposal.kind);
            let scoped = match scope.probe(kind, edited.query.as_str()) {
                Ok(scoped) => scoped,
                Err(refused) => return Ok(AcceptOutcome::Refused(refused.into())),
            };
            let query = scoped.as_str().to_owned();
            match database::types::observability::ObservabilityProbeQuery::parse(query) {
                Ok(query) => query,
                Err(error) => return Ok(AcceptOutcome::Invalid(error)),
            }
        };
        let feed = database::queries::data_sources::get_feed_by_id(connection, proposal.feed_id)
            .await?
            .unwrap_or_else(|| unreachable!("probe_proposals refers to its feed"));
        let request = crate::observability::UpsertProjectProbeRequest {
            probe_public_id: None,
            name: name.clone(),
            feed: crate::observability::FeedChoice::PublicId(feed.feed.public_id),
            draft: crate::observability::ProbeDraft {
                kind: proposal.kind,
                query,
                threshold: edited.threshold,
                window_seconds: edited.window_seconds,
                severity,
            },
            enabled: true,
        };
        let saved =
            crate::observability::upsert_project_probe_in_tx(connection, project_id, &request)
                .await?;
        let probe = match saved {
            crate::observability::UpsertProbeTxOutcome::Saved { probe, created } => {
                assert!(created, "no probe of the project had this name");
                probe
            },
            crate::observability::UpsertProbeTxOutcome::ProbeNotFound
            | crate::observability::UpsertProbeTxOutcome::NameConflict => {
                return Ok(AcceptOutcome::NameTaken);
            },
            crate::observability::UpsertProbeTxOutcome::TooManyProbes => {
                return Ok(AcceptOutcome::TooManyProbes);
            },
            crate::observability::UpsertProbeTxOutcome::UnusableFeed(unusable) => {
                return Ok(AcceptOutcome::UnusableFeed(unusable));
            },
        };
        let decision = database::queries::reviews::Decision::Accepted(probe.probe.id);
        database::queries::reviews::decide_proposal(connection, &proposal, decision).await?;
        Ok(AcceptOutcome::Accepted(probe))
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectOutcome {
    Rejected,
    NotFound,
    Decided(database::queries::analyses::ProposalState),
}

pub async fn reject_probe(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    reason: database::types::analyses::AnalystProse,
) -> Result<RejectOutcome, database::Error> {
    pool.write(async move |connection| {
        let found = database::queries::reviews::lock_proposal(connection, public_id).await?;
        let Some(proposal) = found else {
            return Ok(RejectOutcome::NotFound);
        };
        if proposal.state() != database::queries::analyses::ProposalState::Open {
            return Ok(RejectOutcome::Decided(proposal.state()));
        }
        let decision = database::queries::reviews::Decision::Rejected(&reason);
        database::queries::reviews::decide_proposal(connection, &proposal, decision).await?;
        Ok(RejectOutcome::Rejected)
    })
    .await
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    pub cited: database::queries::analyses::CitedInsight,
    pub similar_dismissed: u32,
}

const SCORE_SCALE: u32 = 1_000;

const fn severity_weight(severity: database::types::observability::ProjectProbeSeverity) -> u32 {
    match severity {
        database::types::observability::ProjectProbeSeverity::Info => 1,
        database::types::observability::ProjectProbeSeverity::Warning => 2,
        database::types::observability::ProjectProbeSeverity::High => 3,
        database::types::observability::ProjectProbeSeverity::Critical => 4,
    }
}

const fn confidence_weight(confidence: Option<database::types::loops::SuggestionLevel>) -> u32 {
    match confidence {
        Some(database::types::loops::SuggestionLevel::Low) => 1,
        Some(database::types::loops::SuggestionLevel::Medium) | None => 2,
        Some(database::types::loops::SuggestionLevel::High) => 3,
    }
}

impl Ranked {
    const fn score(&self) -> u32 {
        let insight = &self.cited.insight;
        let weight = severity_weight(insight.severity) * confidence_weight(insight.confidence);
        weight * SCORE_SCALE / (1 + self.similar_dismissed)
    }

    const fn turn(&self) -> u8 {
        match self.cited.insight.state() {
            database::queries::analyses::InsightState::Open => 0,
            database::queries::analyses::InsightState::Filed
            | database::queries::analyses::InsightState::Measuring => 1,
            database::queries::analyses::InsightState::Closed
            | database::queries::analyses::InsightState::Measured(_)
            | database::queries::analyses::InsightState::Dismissed => 2,
        }
    }
}

fn similar(
    cited: &database::queries::analyses::CitedInsight,
    unwanted: &[database::queries::reviews::Citation],
) -> u32 {
    let alike: std::collections::BTreeSet<i64> = unwanted
        .iter()
        .filter(|dismissed| {
            let same = |evidence: &database::queries::analyses::Evidence| {
                evidence.kind == dismissed.kind && evidence.query == dismissed.query
            };
            dismissed.insight_id != cited.insight.id && cited.evidence.iter().any(same)
        })
        .map(|dismissed| *dismissed.insight_id)
        .collect();
    u32::try_from(alike.len()).unwrap_or_else(|_| unreachable!("at most a few hundred citations"))
}

#[must_use]
pub fn ranked(
    insights: Vec<database::queries::analyses::CitedInsight>,
    unwanted: &[database::queries::reviews::Citation],
) -> Vec<Ranked> {
    let mut ranked: Vec<Ranked> = insights
        .into_iter()
        .map(|cited| Ranked { similar_dismissed: similar(&cited, unwanted), cited })
        .collect();
    ranked.sort_by_key(|ranked| {
        let turn = ranked.turn();
        let score = if turn == 0 { ranked.score() } else { 0 };
        (turn, std::cmp::Reverse(score), std::cmp::Reverse(ranked.cited.insight.id))
    });
    ranked
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum InsightOutcome {
    Found {
        detail: Box<database::queries::reviews::Detail>,
        similar_dismissed: u32,
        links: Vec<database::queries::reviews::FeedLink>,
        at: time::OffsetDateTime,
    },
    NotFound,
}

pub async fn insight(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<InsightOutcome, database::Error> {
    pool.read(async move |connection| {
        let found = database::queries::reviews::get_insight(connection, public_id).await?;
        let Some(detail) = found else {
            return Ok(InsightOutcome::NotFound);
        };
        let project_id = detail.insight().project_id;
        let unwanted =
            database::queries::reviews::unwanted_citations(connection, project_id).await?;
        let feeds = feeds_of(std::iter::once(&detail.cited));
        let links = database::queries::reviews::feed_links(connection, &feeds).await?;
        Ok(InsightOutcome::Found {
            similar_dismissed: similar(&detail.cited, &unwanted),
            detail: Box::new(detail),
            links,
            at: connection.now().get(),
        })
    })
    .await
}

pub(super) fn feeds_of<'a>(
    insights: impl Iterator<Item = &'a database::queries::analyses::CitedInsight>,
) -> Vec<database::types::DataSourceFeedId> {
    let mut feeds: Vec<database::types::DataSourceFeedId> =
        insights.flat_map(|cited| &cited.evidence).filter_map(|cited| cited.feed_id).collect();
    feeds.sort_unstable();
    feeds.dedup();
    feeds
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOutcome {
    Filed { issue_number: database::types::PositiveInteger, issue_url: String },
    FiledButNotRecorded { issue_url: String },
    NotFound,
    NoSuchOption,
    NotOpen(database::queries::analyses::InsightState),
    BeingFiled,
    GithubNotConfigured,
    GithubRefused(String),
    GithubUnconfirmed(String),
}

pub async fn file(
    pool: &database::Pool,
    opener: Option<&dyn crate::insights::IssueOpener>,
    public_id: database::types::Uuidv7,
    option: Option<usize>,
    draft: &crate::loops::brief::Draft,
) -> Result<FileOutcome, database::Error> {
    let Some(opener) = opener else {
        return Ok(FileOutcome::GithubNotConfigured);
    };
    let reserved = pool
        .write(async move |connection| {
            database::queries::reviews::reserve(connection, public_id, option).await
        })
        .await?;
    let (detail, until) = match reserved {
        database::queries::reviews::ReserveOutcome::Reserved { detail, until } => (detail, until),
        database::queries::reviews::ReserveOutcome::NotFound => return Ok(FileOutcome::NotFound),
        database::queries::reviews::ReserveOutcome::NoSuchOption => {
            return Ok(FileOutcome::NoSuchOption);
        },
        database::queries::reviews::ReserveOutcome::NotOpen(state) => {
            return Ok(FileOutcome::NotOpen(state));
        },
        database::queries::reviews::ReserveOutcome::BeingFiled { .. } => {
            return Ok(FileOutcome::BeingFiled);
        },
    };
    let id = detail.insight().id;
    let repository = &detail.repository;
    let base = opener.details_base_url().map(|base| base.trim_end_matches('/').to_owned());
    let footer = crate::analyses::issue::footer(public_id, &repository.slug, base.as_deref());
    let answer = opener
        .open_issue(
            &repository.github_owner,
            &repository.github_repo,
            repository.installation_id,
            &draft.title,
            &format!("{}\n\n{footer}\n", draft.body),
            &[crate::analyses::issue::LABEL.to_owned()],
        )
        .await;
    let issue = match answer {
        Ok(issue) => issue,
        Err(error) => {
            let (why, outcome) = match error {
                crate::insights::IssueOpenError::Refused(message) => (
                    database::queries::suggestions::Unfiled::Refused,
                    FileOutcome::GithubRefused(message),
                ),
                crate::insights::IssueOpenError::Unconfirmed(message) => (
                    database::queries::suggestions::Unfiled::Unconfirmed,
                    FileOutcome::GithubUnconfirmed(message),
                ),
            };
            let released = pool
                .write(async move |connection| {
                    database::queries::reviews::release(connection, id, until, why).await
                })
                .await?;
            if !released {
                tracing::warn!(insight = %*public_id, "filing an issue outlived its reservation");
            }
            return Ok(outcome);
        },
    };
    let filed = match issue.url.as_str().try_into() {
        Ok(issue_url) => {
            let filed =
                database::queries::reviews::Filed { option, issue_number: issue.number, issue_url };
            pool.write(async move |connection| {
                database::queries::reviews::file(connection, id, until, &filed).await
            })
            .await
        },
        Err(error) => {
            tracing::error!(%error, "GitHub gave an issue an address that garimpo can't store");
            Ok(false)
        },
    };
    match filed {
        Ok(true) => Ok(FileOutcome::Filed { issue_number: issue.number, issue_url: issue.url }),
        Ok(false) => Ok(FileOutcome::FiledButNotRecorded { issue_url: issue.url }),
        Err(error) => {
            tracing::error!(
                %error, insight = %*public_id, issue = issue.url, "filed an issue unrecorded"
            );
            Ok(FileOutcome::FiledButNotRecorded { issue_url: issue.url })
        },
    }
}

pub async fn dismiss(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    dismissal: database::types::analyses::InsightDismissal,
    note: Option<database::types::analyses::AnalystProse>,
) -> Result<database::queries::reviews::DismissOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::reviews::dismiss(connection, public_id, dismissal, note.as_ref()).await
    })
    .await
}

#[must_use]
pub fn explore_url(
    links: &[database::queries::reviews::FeedLink],
    feed_id: Option<database::types::DataSourceFeedId>,
    query: &str,
    window: std::ops::Range<time::OffsetDateTime>,
) -> Option<String> {
    let link = links.iter().find(|link| Some(link.feed.id) == feed_id)?;
    let grafana = sentinel::config::GrafanaUrl::parse(link.base_url.as_str()).ok()?;
    let uid = link.feed.uid.as_str();
    let explore = match link.feed.feed_type {
        database::types::data_sources::DataSourceFeedType::Prometheus
        | database::types::data_sources::DataSourceFeedType::Loki => sentinel::render::explore_url,
        database::types::data_sources::DataSourceFeedType::Tempo => {
            sentinel::render::explore_traces_url
        },
    };
    Some(explore(&grafana, uid, query, window.start, window.end))
}
