pub const PAUSE_REASON_CHARS_MAX: usize = sentinel::config::REASON_MAX_CHARS;
pub const SNOOZE_MAX: time::Duration = time::Duration::days(90);
pub const SLOW_SWEEP_EVERY: time::Duration = time::Duration::minutes(57);

const _: () = assert!(SLOW_SWEEP_EVERY.whole_minutes() < 60);
const _: () = assert!(SNOOZE_MAX.is_positive());
#[expect(clippy::as_conversions, reason = "u16 and u32 widen to a usize, as `From` isn't const")]
const _: () = assert!(
    database::queries::sentinel::SUGGESTIONS_COUNTED_MAX as usize
        >= sentinel::budget::Urgency::ALL.len()
            * 24
            * sentinel::config::SUGGESTIONS_PER_HOUR_MAX as usize
);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SentinelWrite {
    #[serde(default = "legacy_audience")]
    pub audience: sentinel::render::Audience,
    #[serde(flatten)]
    pub write: crate::sentinel::SentinelWritePayload,
}

const fn legacy_audience() -> sentinel::render::Audience {
    sentinel::render::Audience::Public
}

impl SentinelWrite {
    #[must_use]
    pub fn target(&self) -> (&str, Option<u64>) {
        match &self.write {
            crate::sentinel::SentinelWritePayload::Open { repo, .. } => (repo, None),
            crate::sentinel::SentinelWritePayload::Comment { repo, number, .. }
            | crate::sentinel::SentinelWritePayload::Reopen { repo, number, .. }
            | crate::sentinel::SentinelWritePayload::Quiet { repo, number, .. } => {
                (repo, Some(*number))
            },
        }
    }

    pub(crate) fn repo(&self) -> sentinel::config::Repo {
        sentinel::config::Repo::parse(self.target().0)
            .unwrap_or_else(|error| unreachable!("a planned write names a repository: {error}"))
    }

    pub(super) fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self)
            .unwrap_or_else(|error| unreachable!("SentinelWrite always serializes: {error}"))
    }

    #[must_use]
    pub fn digest(&self) -> TextDigest {
        TextDigest::of(&self.to_json())
    }

    pub(super) fn replaces(&self, stored: &Self) -> bool {
        let changed_shape = match (&self.write, &stored.write) {
            (
                crate::sentinel::SentinelWritePayload::Open { labels, .. },
                crate::sentinel::SentinelWritePayload::Open { labels: stored, .. },
            ) => labels != stored,
            (
                crate::sentinel::SentinelWritePayload::Quiet { close, .. },
                crate::sentinel::SentinelWritePayload::Quiet { close: stored, .. },
            ) => close != stored,
            _ => false,
        };
        changed_shape || self.audience != stored.audience || self.target() != stored.target()
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Explained {
    audience: sentinel::render::Audience,
    explanation: sentinel::explain::Explanation,
}

impl Explained {
    pub(super) const fn new(
        audience: sentinel::render::Audience,
        explanation: sentinel::explain::Explanation,
    ) -> Self {
        assert!(audience.explained(), "the model never sees a finding of someone else");
        Self { audience, explanation }
    }

    pub(super) fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self)
            .unwrap_or_else(|error| unreachable!("Explained always serializes: {error}"))
    }

    pub(crate) fn for_audience(
        stored: &serde_json::Value,
        audience: sentinel::render::Audience,
    ) -> Option<sentinel::explain::Explanation> {
        match <Self as serde::Deserialize>::deserialize(stored) {
            Ok(explained) => (audience.explained() && explained.audience == audience)
                .then(|| explained.explanation.telling()),
            Err(error) => {
                tracing::error!(%error, "a stored explanation of a finding is invalid");
                None
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDigest(String);

impl TextDigest {
    pub(super) fn of(json: &serde_json::Value) -> Self {
        let hash = <sha2::Sha256 as sha2::Digest>::digest(json.to_string());
        Self(crate::fuzz::format_sha256_hex(&hash))
    }
}

impl From<String> for TextDigest {
    fn from(shown: String) -> Self {
        Self(shown)
    }
}

impl std::fmt::Display for TextDigest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilingRequest {
    WhateverWaits,
    Shown(Option<TextDigest>),
    Written(Box<crate::sentinel::filing::Written>),
}

impl FilingRequest {
    pub(super) fn accepts(&self, waiting: Option<&Suggestion>) -> bool {
        match self {
            Self::WhateverWaits | Self::Written(_) => true,
            Self::Shown(shown) => *shown == waiting.map(|found| found.write.digest()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub action: database::queries::sentinel::SentinelAction,
    pub write: SentinelWrite,
}

impl Suggestion {
    #[must_use]
    pub fn from_action(action: database::queries::sentinel::SentinelAction) -> Option<Self> {
        if action.status != database::types::sentinel::SentinelActionStatus::Suggested {
            return None;
        }
        match serde_json::from_value(action.payload_json.clone()?) {
            Ok(write) => Some(Self { action, write }),
            Err(error) => {
                tracing::error!(action_id = *action.id, %error, "a stored suggestion is invalid");
                None
            },
        }
    }
}

pub(crate) async fn waiting_for(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
) -> Result<Option<database::queries::sentinel::SentinelAction>, database::Error> {
    let mut waiting = database::queries::sentinel::waiting_suggestions_for(
        connection,
        std::slice::from_ref(fingerprint),
    )
    .await?;
    assert!(waiting.len() <= 1, "a finding has one waiting suggestion at most");
    Ok(waiting.pop())
}

pub(crate) async fn waiting_for_many(
    connection: &mut database::ReadConnection<'_>,
    fingerprints: &[database::types::sentinel::SentinelFingerprint],
) -> Result<
    std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::sentinel::SentinelAction,
    >,
    database::Error,
> {
    assert!(
        fingerprints.len() <= database::queries::sentinel::BATCH_ITEMS_MAX,
        "waiting_for_many batch size {} exceeds {}",
        fingerprints.len(),
        database::queries::sentinel::BATCH_ITEMS_MAX
    );
    if fingerprints.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let unique: Vec<_> = fingerprints
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut by_fingerprint = std::collections::BTreeMap::new();
    for chunk in unique.chunks(usize::from(database::queries::sentinel::LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(database::queries::sentinel::LIST_LIMIT_MAX));
        for action in
            database::queries::sentinel::waiting_suggestions_for(connection, chunk).await?
        {
            let previous = by_fingerprint.insert(action.fingerprint.clone(), action);
            assert!(previous.is_none(), "a finding has one waiting suggestion at most");
        }
    }
    assert!(by_fingerprint.len() <= unique.len());
    Ok(by_fingerprint)
}

pub(super) async fn withdraw(
    connection: &mut database::WriteConnection<'_>,
    id: database::types::SentinelActionId,
    reason: &str,
) -> Result<(), database::Error> {
    let reason = crate::sentinel::non_empty(reason)
        .unwrap_or_else(|| unreachable!("each caller gives a reason"));
    let withdrawn =
        database::queries::sentinel::withdraw_suggestion(connection, id, &reason).await?;
    assert!(withdrawn.is_some(), "a waiting suggestion is withdrawn once");
    Ok(())
}

pub(super) fn misfit(
    kind: database::types::sentinel::SentinelActionKind,
    finding: &database::queries::sentinel::SentinelFinding,
    now: time::OffsetDateTime,
    quiet_after: time::Duration,
) -> Option<&'static str> {
    if finding.snoozed_until.is_some_and(|until| until > now) {
        return Some("the finding was snoozed");
    }
    let wanted = match kind {
        database::types::sentinel::SentinelActionKind::Open => {
            database::types::sentinel::SentinelFindingState::Held
        },
        database::types::sentinel::SentinelActionKind::Reopen => {
            database::types::sentinel::SentinelFindingState::ClosedCompleted
        },
        database::types::sentinel::SentinelActionKind::Comment => {
            database::types::sentinel::SentinelFindingState::Open
        },
        database::types::sentinel::SentinelActionKind::Quiet => {
            if *finding.absent_sweeps == 0 || now - finding.last_seen < quiet_after {
                return Some("the finding was seen again");
            }
            database::types::sentinel::SentinelFindingState::Open
        },
        _ => unreachable!("the state machine lets only these kinds be suggested"),
    };
    if finding.state != wanted {
        return Some("the finding or its issue changed state");
    }
    let is_quiet = kind == database::types::sentinel::SentinelActionKind::Quiet;
    (!is_quiet && finding.stopped).then_some("the finding stopped before anyone acted")
}

pub(super) async fn withdraw_misfits(
    connection: &mut database::WriteConnection<'_>,
    now: time::OffsetDateTime,
    quiet_after: time::Duration,
) -> Result<(), database::Error> {
    let waiting = database::queries::sentinel::list_waiting_kinds(connection).await?;
    if waiting.is_empty() {
        return Ok(());
    }
    let fingerprints: Vec<_> = waiting.iter().map(|item| item.fingerprint.clone()).collect();
    let findings = crate::sentinel::index_by_fingerprint(
        database::queries::sentinel::get_findings_for_update(connection, &fingerprints).await?,
        |row| row.fingerprint.clone(),
    );
    assert!(findings.len() <= waiting.len());
    let mut by_reason: std::collections::BTreeMap<
        &'static str,
        Vec<database::types::SentinelActionId>,
    > = std::collections::BTreeMap::new();
    for item in waiting {
        let finding = findings
            .get(&item.fingerprint)
            .unwrap_or_else(|| unreachable!("an action references its finding"));
        if let Some(reason) = misfit(item.kind, finding, now, quiet_after) {
            by_reason.entry(reason).or_default().push(item.id);
        }
    }
    for (reason, ids) in by_reason {
        let reason = crate::sentinel::non_empty(reason)
            .unwrap_or_else(|| unreachable!("each caller gives a reason"));
        let withdrawn =
            database::queries::sentinel::withdraw_suggestions(connection, &ids, &reason).await?;
        assert_eq!(withdrawn.len(), ids.len(), "a waiting suggestion is withdrawn once");
    }
    Ok(())
}

pub(super) fn urgency(
    kind: database::types::sentinel::SentinelActionKind,
    grade: Option<sentinel::grade::Grade>,
) -> sentinel::budget::Urgency {
    if kind == database::types::sentinel::SentinelActionKind::Quiet {
        assert_eq!(grade, None, "a note that a finding stopped has no grade");
        sentinel::budget::Urgency::Stopped
    } else {
        sentinel::budget::Urgency::of(grade)
    }
}

pub(super) async fn suggested_since_yesterday(
    connection: &mut database::ReadConnection<'_>,
    now: time::OffsetDateTime,
) -> Result<(Vec<sentinel::budget::Suggested>, Vec<time::OffsetDateTime>), database::Error> {
    let made =
        database::queries::sentinel::suggestions_since(connection, now - time::Duration::DAY)
            .await?;
    let explained = made.iter().filter_map(|row| row.explained_at).collect();
    let suggested = made
        .into_iter()
        .filter_map(|row| {
            let repo = sentinel::config::Repo::parse(row.target_repo?.as_str()).ok()?;
            let urgency = urgency(row.kind, row.grade.map(crate::inbox::item::from_db));
            let withdrawn =
                row.status == database::types::sentinel::SentinelActionStatus::Withdrawn;
            Some(sentinel::budget::Suggested { repo, at: row.created_at, urgency, withdrawn })
        })
        .collect();
    Ok((suggested, explained))
}

pub(super) fn repo_visibility(
    visibility: database::types::ProjectVisibility,
) -> sentinel::config::RepoVisibility {
    match visibility {
        database::types::ProjectVisibility::Public => sentinel::config::RepoVisibility::Public,
        database::types::ProjectVisibility::Private => sentinel::config::RepoVisibility::Private,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Visibilities(std::collections::BTreeMap<String, sentinel::config::RepoVisibility>);

impl Visibilities {
    #[cfg(test)]
    pub(crate) const fn empty() -> Self {
        Self(std::collections::BTreeMap::new())
    }

    pub async fn load(
        connection: &mut database::ReadConnection<'_>,
    ) -> Result<Self, database::Error> {
        let mut known = std::collections::BTreeMap::new();
        for row in database::queries::sentinel::project_visibilities(connection).await? {
            let name = format!("{}/{}", &*row.github_owner, &*row.github_repo);
            let visibility = repo_visibility(row.visibility);
            known
                .entry(name.to_ascii_lowercase())
                .and_modify(|seen| {
                    if visibility == sentinel::config::RepoVisibility::Public {
                        *seen = visibility;
                    }
                })
                .or_insert(visibility);
        }
        Ok(Self(known))
    }

    #[must_use]
    pub fn of(&self, repo: &sentinel::config::Repo) -> Option<sentinel::config::RepoVisibility> {
        self.0.get(&repo.key()).copied()
    }
}

#[must_use]
pub fn render_context<'c>(
    config: &'c sentinel::config::Config,
    finding: &sentinel::finding::Finding,
    repo: &sentinel::config::Repo,
    visibilities: &Visibilities,
    now: time::OffsetDateTime,
) -> sentinel::render::Context<'c> {
    sentinel::render::Context {
        grafana_url: config.policy().grafana_url(),
        console_url: config.policy().console_url(),
        evidence: config.evidence_for_repo(repo),
        audience: config.audience(finding, repo, visibilities.of(repo)),
        now,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub control: database::queries::sentinel::SentinelControl,
    pub waiting: u32,
    pub suggested_last_hour: Used,
    pub suggested_last_day: Used,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Used {
    pub all: u32,
    pub critical: u32,
}

impl Used {
    fn of<'s>(made: impl Iterator<Item = &'s sentinel::budget::Suggested>) -> Self {
        let mut used = Self::default();
        for suggested in made {
            used.all = used.all.saturating_add(1);
            if suggested.urgency == sentinel::budget::Urgency::Critical {
                used.critical = used.critical.saturating_add(1);
            }
        }
        used
    }
}

pub async fn load_status(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Status, database::Error> {
    let now = connection.now().get();
    let control = database::queries::sentinel::control(connection).await?;
    let waiting = database::queries::sentinel::list_waiting_kinds(connection).await?;
    let (suggested, _) = suggested_since_yesterday(connection, now).await?;
    Ok(Status {
        control,
        waiting: u32::try_from(waiting.len()).unwrap_or(u32::MAX),
        suggested_last_hour: Used::of(suggested.iter().filter(|made| made.counts_for_hour(now))),
        suggested_last_day: Used::of(suggested.iter().filter(|made| made.counts_for_day(now))),
    })
}

pub async fn status(pool: &database::Pool) -> Result<Status, database::Error> {
    pool.read(async move |connection| load_status(connection).await).await
}

pub async fn status_and_last_sweep(
    pool: &database::Pool,
) -> Result<(Status, Option<crate::checks::LastSweep>), database::Error> {
    pool.read(async move |connection| {
        let status = load_status(connection).await?;
        Ok((status, crate::checks::last_sweep(connection).await?))
    })
    .await
}

pub async fn pause(
    pool: &database::Pool,
    reason: database::types::NonEmptyText,
) -> Result<database::queries::sentinel::SentinelControl, database::Error> {
    pool.write(async move |connection| {
        let current = database::queries::sentinel::lock_control(connection).await?;
        if current.paused() {
            return Ok(current);
        }
        database::queries::sentinel::set_pause(connection, Some(&reason)).await
    })
    .await
}

pub async fn resume(
    pool: &database::Pool,
) -> Result<database::queries::sentinel::SentinelControl, database::Error> {
    pool.write(async move |connection| {
        database::queries::sentinel::set_pause(connection, None).await
    })
    .await
}

pub async fn list_waiting(pool: &database::Pool) -> Result<Vec<Suggestion>, database::Error> {
    let waiting = pool
        .read(async move |connection| {
            database::queries::sentinel::list_waiting_suggestions(connection).await
        })
        .await?;
    Ok(waiting.into_iter().filter_map(Suggestion::from_action).collect())
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnoozeOutcome {
    Snoozed {
        finding: Box<database::queries::sentinel::SentinelFinding>,
        action: Box<database::queries::sentinel::SentinelAction>,
    },
    NotFound,
}

pub(crate) async fn snooze(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    until: time::OffsetDateTime,
) -> Result<SnoozeOutcome, database::Error> {
    let now = connection.now().get();
    let Some(finding) =
        database::queries::sentinel::snooze_finding(connection, fingerprint, until).await?
    else {
        return Ok(SnoozeOutcome::NotFound);
    };
    if let Some(waiting) = waiting_for(connection, fingerprint).await? {
        withdraw(connection, waiting.id, "the finding was snoozed").await?;
    }
    let reason = crate::sentinel::non_empty(&sentinel::triage::Hold::Snoozed { until }.to_string());
    let action = crate::sentinel::record_action(
        connection,
        fingerprint,
        database::types::sentinel::SentinelActionKind::Snooze,
        reason,
        finding.issue_ref(),
        now,
    )
    .await?;
    Ok(SnoozeOutcome::Snoozed { finding: Box::new(finding), action: Box::new(action) })
}

pub async fn snooze_finding(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    length: time::Duration,
) -> Result<SnoozeOutcome, database::Error> {
    assert!(length.is_positive() && length <= SNOOZE_MAX);
    pool.write(async move |connection| {
        let until = connection.now().get() + length;
        snooze(connection, &fingerprint, until).await
    })
    .await
}
