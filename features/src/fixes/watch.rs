pub const LOOKED_AT_MAX: u16 = 20;

const LOOK_EVERY: time::Duration = time::Duration::minutes(5);
const LOOK_EVERY_LATER: time::Duration = time::Duration::hours(1);
const LATER: time::Duration = time::Duration::days(3);
const SOON: time::Duration = time::Duration::minutes(10);
const HOUR: time::Duration = time::Duration::hours(1);
const DEPLOY_LATE_AFTER: time::Duration = time::Duration::hours(6);
const WAIT_MAX: time::Duration = time::Duration::days(30);
const MERGE_WAIT_MAX: time::Duration = time::Duration::days(90);
const INSIGHT_EXTRA_MAX: time::Duration = time::Duration::days(15);
const ISSUE_LATE_AFTER: time::Duration = time::Duration::days(1);
const TRANSACTIONS_PER_WATCH: u16 = 80;

pub const LOOK_TRANSACTIONS_MAX: u16 = 1 + LOOKED_AT_MAX * TRANSACTIONS_PER_WATCH;
pub const LOOK_TIME_MAX: std::time::Duration = std::time::Duration::from_mins(5);

const _: () = assert!(crate::fixes::read::READ_ALL_TIME_MAX.as_secs() < LOOK_TIME_MAX.as_secs());

const NO_ISSUE: &str = "garimpo found no issue for this item, so it can't follow the fix.";
const NO_GITHUB: &str = "garimpo has no GitHub App here, so it can't follow the fix.";
const CLOSED_WITHOUT_MERGE: &str =
    "The issue was closed without a merged pull request that closes it.";
const NO_CLUSTER: &str = "garimpo has no metrics source for the cluster.";
const NO_COMMIT: &str = "GitHub doesn't say which commit the merge made.";
const ROLLED_BACK: &str = "The fix was rolled back: no running version has it any more.";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Looked {
    pub looked_at: u32,
    pub judged: u32,
    pub errors: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    At(time::OffsetDateTime),
    Judged,
}

struct Step<'a> {
    sources: crate::fixes::Sources<'a>,
    watch: database::queries::fixes::Watch,
    plan: sentinel::check::Plan,
    target: Option<crate::fixes::Target>,
    now: time::OffsetDateTime,
}

fn reads(readings: &[sentinel::check::Reading]) -> Vec<database::queries::fixes::Read> {
    readings
        .iter()
        .map(|reading| match reading {
            sentinel::check::Reading::Found(value) => database::queries::fixes::Read::Found(*value),
            sentinel::check::Reading::Quiet => database::queries::fixes::Read::Quiet,
            sentinel::check::Reading::Unreadable(why) => {
                database::queries::fixes::Read::Unreadable(crate::fixes::text(why))
            },
        })
        .collect()
}

pub(crate) fn reading_of(stored: &database::queries::fixes::Reading) -> sentinel::check::Reading {
    match (stored.outcome, stored.value, &stored.note) {
        (database::types::fixes::FixReadOutcome::Found, Some(value), _) => {
            sentinel::check::Reading::Found(value)
        },
        (database::types::fixes::FixReadOutcome::Quiet, None, _) => sentinel::check::Reading::Quiet,
        (database::types::fixes::FixReadOutcome::Unreadable, None, Some(note)) => {
            sentinel::check::Reading::Unreadable((**note).to_owned())
        },
        _ => unreachable!("fix_readings_only_found_has_a_value"),
    }
}

pub(crate) fn stage_of(
    stored: &[database::queries::fixes::Reading],
    round: i16,
    stage: database::types::fixes::FixStage,
    checks: usize,
) -> Vec<Option<sentinel::check::Reading>> {
    let mut readings = vec![None; checks];
    for reading in stored.iter().filter(|found| *found.round == round && found.stage == stage) {
        let position = usize::try_from(*reading.position)
            .unwrap_or_else(|_| unreachable!("a position isn't negative"));
        if let Some(slot) = readings.get_mut(position) {
            *slot = Some(reading_of(reading));
        }
    }
    readings
}

#[must_use]
pub(crate) fn judge(
    plan: &sentinel::check::Plan,
    before: &[Option<sentinel::check::Reading>],
    after: &[Option<sentinel::check::Reading>],
    elapsed: time::Duration,
) -> sentinel::check::Judged {
    let too_early = sentinel::check::Reading::Unreadable(
        "its window still reaches back before the deploy".to_owned(),
    );
    let measured: Vec<sentinel::check::Measured<'_>> = plan
        .checks
        .iter()
        .zip(before.iter().zip(after))
        .map(|(check, (before, after))| {
            let is_after = elapsed >= time::Duration::minutes(i64::from(check.window_minutes));
            sentinel::check::Measured {
                check,
                before: before.as_ref(),
                after: if is_after { after.as_ref() } else { Some(&too_early) },
            }
        })
        .collect();
    sentinel::check::judge(&measured)
}

fn stages(watch_hours: u32) -> [(database::types::fixes::FixStage, time::Duration); 3] {
    [
        (database::types::fixes::FixStage::Last, time::Duration::hours(i64::from(watch_hours))),
        (database::types::fixes::FixStage::Hour, HOUR),
        (database::types::fixes::FixStage::Soon, SOON),
    ]
}

impl Step<'_> {
    const fn pool(&self) -> &database::Pool {
        self.sources.pool
    }

    async fn stored(&self) -> Result<Vec<database::queries::fixes::Reading>, database::Error> {
        let id = self.watch.id;
        self.pool()
            .read(async move |connection| database::queries::fixes::readings(connection, id).await)
            .await
    }

    async fn read(
        &self,
        since: Option<time::OffsetDateTime>,
        stage: database::types::fixes::FixStage,
        is_repeated: bool,
    ) -> Result<Vec<sentinel::check::Reading>, database::Error> {
        let reader = crate::fixes::read::Reader {
            sources: self.sources,
            watch: &self.watch,
            plan: &self.plan,
            project_id: self.target.as_ref().and_then(|target| target.project_id),
            since,
            now: self.now,
        };
        let readings = reader.read_all().await?;
        let (id, round) = (self.watch.id, self.watch.round);
        let rows = reads(&readings);
        self.pool()
            .write(async move |connection| {
                database::queries::fixes::save_readings(connection, id, round, stage, &rows)
                    .await?;
                if is_repeated || stage == database::types::fixes::FixStage::Before {
                    return Ok(());
                }
                let title = match stage {
                    database::types::fixes::FixStage::Before
                    | database::types::fixes::FixStage::Soon => "soon after the deploy",
                    database::types::fixes::FixStage::Hour => "an hour after the deploy",
                    database::types::fixes::FixStage::Last => "at the end of the watch",
                    database::types::fixes::FixStage::Asked => "because someone asked",
                };
                let kind = database::types::fixes::FixEventKind::Checked;
                crate::fixes::note(connection, id, kind, Some(title)).await
            })
            .await?;
        Ok(readings)
    }

    async fn not_stuck(&self) -> Result<(), database::Error> {
        let free = database::queries::fixes::Phase::Waiting { stuck: None };
        if self.watch.phase == free {
            return Ok(());
        }
        let id = self.watch.id;
        self.pool()
            .write(async move |connection| {
                database::queries::fixes::stuck(connection, id, None).await.map(drop)
            })
            .await
    }

    async fn stuck(&self, reason: &str) -> Result<(), database::Error> {
        let (id, reason) = (self.watch.id, crate::fixes::text(reason));
        self.pool()
            .write(async move |connection| {
                if database::queries::fixes::stuck(connection, id, Some(&reason)).await? {
                    let kind = database::types::fixes::FixEventKind::Stuck;
                    crate::fixes::note(connection, id, kind, Some(&reason)).await?;
                }
                Ok(())
            })
            .await
    }

    async fn judged(
        &self,
        verdict: sentinel::check::Verdict,
        reason: &str,
    ) -> Result<Next, database::Error> {
        let (id, reason) = (self.watch.id, crate::fixes::text(reason));
        let verdict = crate::fixes::verdict_to_db(verdict);
        self.pool()
            .write(async move |connection| {
                if database::queries::fixes::judge(connection, id, verdict, &reason).await? {
                    let event = database::queries::fixes::Event {
                        kind: database::types::fixes::FixEventKind::Judged,
                        at: connection.now().get(),
                        note: Some(reason.clone()),
                        version: None,
                        verdict: Some(verdict),
                        admin_user_id: None,
                    };
                    database::queries::fixes::insert_event(connection, id, &event).await?;
                }
                Ok(())
            })
            .await?;
        Ok(Next::Judged)
    }

    async fn deployed(
        &mut self,
        deployed: database::queries::fixes::Deployed,
        say: Option<&'static str>,
    ) -> Result<bool, database::Error> {
        let (id, round) = (self.watch.id, self.watch.round);
        let say = say.map(crate::fixes::text);
        let moved = self
            .pool()
            .write(async move |connection| {
                let moved =
                    database::queries::fixes::deployed(connection, id, round, &deployed).await?;
                if moved {
                    let event = database::queries::fixes::Event {
                        kind: database::types::fixes::FixEventKind::Deployed,
                        at: deployed.at,
                        note: say.clone(),
                        version: deployed.version.clone(),
                        verdict: None,
                        admin_user_id: None,
                    };
                    database::queries::fixes::insert_event(connection, id, &event).await?;
                }
                Ok(moved)
            })
            .await?;
        if moved {
            let found = self
                .pool()
                .read(async move |connection| database::queries::fixes::watch(connection, id).await)
                .await?;
            self.watch = found.unwrap_or_else(|| unreachable!("a watch isn't deleted alone"));
        }
        Ok(moved)
    }

    async fn find_merge(
        &mut self,
    ) -> Result<Result<Option<database::queries::fixes::Merge>, String>, database::Error> {
        if let Some(merge) = &self.watch.merge {
            return Ok(Ok(Some(merge.clone())));
        }
        let numbered = self.target.as_ref().and_then(|target| Some((target, target.issue_number?)));
        let Some((target, number)) = numbered else {
            let is_late = self.now - self.watch.started_at >= ISSUE_LATE_AFTER;
            return Ok(if is_late { Err(NO_ISSUE.to_owned()) } else { Ok(None) });
        };
        let Some(github) = self.sources.github else {
            return Ok(Err(NO_GITHUB.to_owned()));
        };
        let tracked =
            github.track_issue(&target.owner, &target.repo, target.installation_id, number).await;
        let issue = match tracked {
            Ok(issue) => issue,
            Err(error) => {
                tracing::warn!(%error, "couldn't follow the issue of a fix");
                return Ok(Ok(None));
            },
        };
        let is_asked = self.watch.asked_at.is_some();
        let merged = issue
            .closed_by
            .iter()
            .filter_map(|pull| pull.merge.as_ref().map(|merge| (pull.number, merge)))
            .filter(|(_, merge)| is_asked || merge.at >= self.watch.started_at)
            .max_by_key(|(_, merge)| merge.at);
        let Some((pull_request, merge)) = merged else {
            return Ok(if issue.is_open { Ok(None) } else { Err(CLOSED_WITHOUT_MERGE.to_owned()) });
        };
        let merge =
            database::queries::fixes::Merge { pull_request, commit: merge.commit, at: merge.at };
        let (id, stored) = (self.watch.id, merge.clone());
        self.pool()
            .write(async move |connection| {
                if database::queries::fixes::merged(connection, id, &stored).await? {
                    let event = database::queries::fixes::Event {
                        kind: database::types::fixes::FixEventKind::Merged,
                        at: stored.at,
                        note: Some(crate::fixes::text(&format!("#{}", *stored.pull_request))),
                        version: stored.commit.map(database::types::fixes::RunningVersion::from),
                        verdict: None,
                        admin_user_id: None,
                    };
                    database::queries::fixes::insert_event(connection, id, &event).await?;
                }
                Ok(())
            })
            .await?;
        self.watch.merge = Some(merge.clone());
        Ok(Ok(Some(merge)))
    }

    async fn rollout(
        &self,
        merge: &database::queries::fixes::Merge,
        service: Option<&str>,
        known: Option<&database::types::fixes::RunningVersion>,
    ) -> crate::fixes::rollout::Rollout {
        let unknown = |why: &str| crate::fixes::rollout::Rollout::Unknown(why.to_owned());
        let cluster = self.sources.config.and_then(sentinel::config::Config::cluster_datasource);
        let (Some(eyes), Some(uid)) = (self.sources.eyes, cluster) else {
            return unknown(NO_CLUSTER);
        };
        let (Some(github), Some(target)) = (self.sources.github, &self.target) else {
            return unknown(NO_GITHUB);
        };
        let Some(commit) = &merge.commit else { return unknown(NO_COMMIT) };
        let query = crate::fixes::rollout::Queries::of(target.repo.as_str()).running;
        let question = crate::fixes::Question {
            datasource_uid: uid.as_str(),
            language: sentinel::check::Language::Promql,
            query: &query,
            window_minutes: 5,
            at: self.now,
        };
        let samples = match eyes.look(crate::fixes::Grafana::Sentinel, question).await {
            Ok(samples) => samples,
            Err(error) => {
                tracing::warn!(%error, "couldn't read which versions run");
                return unknown("the cluster's metrics can't be read");
            },
        };
        let running = crate::fixes::rollout::running(&samples);
        let versions: std::collections::BTreeSet<_> =
            running.iter().filter_map(|found| found.version.clone()).collect();
        let mut compared = crate::fixes::rollout::Compared::new();
        for version in versions.into_iter().take(crate::fixes::rollout::VERSIONS_COMPARED_MAX) {
            let holds = github
                .contains_commit(
                    &target.owner,
                    &target.repo,
                    target.installation_id,
                    commit,
                    &version,
                )
                .await;
            match holds {
                Ok(holds) => {
                    compared.insert(version, holds);
                },
                Err(error) => {
                    tracing::warn!(%error, "couldn't compare a running version with the fix");
                    return unknown("GitHub can't compare the running version with the fix");
                },
            }
        }
        crate::fixes::rollout::rollout(&running, &compared, service, known)
    }

    fn pace(&self) -> time::OffsetDateTime {
        let is_later = self.now - self.watch.started_at >= LATER;
        self.now + if is_later { LOOK_EVERY_LATER } else { LOOK_EVERY }
    }

    async fn wait_for_merge(&self) -> Result<Next, database::Error> {
        if self.now - self.watch.started_at >= MERGE_WAIT_MAX {
            let reason = "No pull request that closes the issue was merged in 90 days.";
            return self.judged(sentinel::check::Verdict::CantTell, reason).await;
        }
        Ok(Next::At(self.pace()))
    }

    async fn wait(&mut self) -> Result<Next, database::Error> {
        if self.watch.asked_at.is_some() {
            if let Err(reason) = self.find_merge().await? {
                tracing::debug!(%reason, "a person asked for a check without a known merge");
            }
            let deployed = database::queries::fixes::Deployed { at: self.now, version: None };
            let say = Some("Someone pressed Check now, so garimpo took this moment.");
            if self.deployed(deployed, say).await? {
                return self.watching().await;
            }
            return Ok(Next::At(self.pace()));
        }
        let was_rolled_back = *self.watch.round > 0;
        let merge = match self.find_merge().await? {
            Ok(Some(merge)) => merge,
            Ok(None) => {
                self.not_stuck().await?;
                return self.wait_for_merge().await;
            },
            Err(reason) => {
                if self.now - self.watch.started_at >= MERGE_WAIT_MAX {
                    return self.wait_for_merge().await;
                }
                self.stuck(&reason).await?;
                return Ok(Next::At(self.pace()));
            },
        };
        let service = match &self.plan.deploy {
            sentinel::check::Deploy::Merge => {
                let deployed = database::queries::fixes::Deployed {
                    at: merge.at,
                    version: merge.commit.map(Into::into),
                };
                let say = Some("It takes effect with the merge.");
                if self.deployed(deployed, say).await? {
                    return self.watching().await;
                }
                return Ok(Next::At(self.pace()));
            },
            sentinel::check::Deploy::Cluster { service } => service.clone(),
        };
        match self.rollout(&merge, service.as_deref(), None).await {
            crate::fixes::rollout::Rollout::Runs(version)
                if *self.watch.round < database::queries::fixes::ROUNDS_MAX =>
            {
                let deployed =
                    database::queries::fixes::Deployed { at: self.now, version: Some(version) };
                if self.deployed(deployed, None).await? {
                    return self.watching().await;
                }
            },
            crate::fixes::rollout::Rollout::Runs(_) => {
                let reason = "The fix was deployed and rolled back too many times.";
                return self.judged(sentinel::check::Verdict::CantTell, reason).await;
            },
            _ if self.now - merge.at >= WAIT_MAX => {
                let reason = if was_rolled_back {
                    "The fix was rolled back and didn't come back in 30 days."
                } else {
                    "garimpo saw no deploy of the fix in the 30 days after its merge."
                };
                return self.judged(sentinel::check::Verdict::CantTell, reason).await;
            },
            crate::fixes::rollout::Rollout::NotYet => {
                if !was_rolled_back && self.now - merge.at >= DEPLOY_LATE_AFTER {
                    let reason = "It was merged over 6 hours ago, and no running version has it.";
                    self.stuck(reason).await?;
                } else if !was_rolled_back {
                    self.not_stuck().await?;
                }
            },
            crate::fixes::rollout::Rollout::Unknown(why) => {
                if !was_rolled_back {
                    self.stuck(&format!("garimpo can't tell which version runs: {why}.")).await?;
                }
            },
        }
        Ok(Next::At(self.pace()))
    }

    async fn is_rolled_back(
        &self,
        deployed: &database::queries::fixes::Deployed,
    ) -> Result<bool, database::Error> {
        let sentinel::check::Deploy::Cluster { service } = &self.plan.deploy else {
            return Ok(false);
        };
        let (Some(merge), Some(known)) = (&self.watch.merge, &deployed.version) else {
            return Ok(false);
        };
        let id = self.watch.id;
        match self.rollout(merge, service.as_deref(), Some(known)).await {
            crate::fixes::rollout::Rollout::Unknown(_) => Ok(false),
            crate::fixes::rollout::Rollout::Runs(version) if version == *known => Ok(false),
            crate::fixes::rollout::Rollout::Runs(version) => {
                self.pool()
                    .write(async move |connection| {
                        if database::queries::fixes::runs_now(connection, id, &version).await? {
                            let event = database::queries::fixes::Event {
                                kind: database::types::fixes::FixEventKind::DeployedAgain,
                                at: connection.now().get(),
                                note: None,
                                version: Some(version.clone()),
                                verdict: None,
                                admin_user_id: None,
                            };
                            database::queries::fixes::insert_event(connection, id, &event).await?;
                        }
                        Ok(())
                    })
                    .await?;
                Ok(false)
            },
            crate::fixes::rollout::Rollout::NotYet => {
                let reason = crate::fixes::text(ROLLED_BACK);
                self.pool()
                    .write(async move |connection| {
                        if database::queries::fixes::rolled_back(connection, id, &reason).await? {
                            let kind = database::types::fixes::FixEventKind::RolledBack;
                            crate::fixes::note(connection, id, kind, Some(&reason)).await?;
                        }
                        Ok(())
                    })
                    .await?;
                Ok(true)
            },
        }
    }

    fn is_measuring_still(&self, readings: &[sentinel::check::Reading]) -> bool {
        self.plan.checks.iter().zip(readings).any(|(check, reading)| {
            check.place == sentinel::check::Place::Insight
                && matches!(reading, sentinel::check::Reading::Unreadable(_))
        })
    }

    async fn insight_got_worse(&self) -> Result<bool, database::Error> {
        let database::queries::inbox::Item::Insight(id) = self.watch.item else {
            return Ok(false);
        };
        let found = self
            .pool()
            .read(async move |connection| {
                database::queries::insights::get_insight_with_project(connection, id).await
            })
            .await?;
        Ok(found.is_some_and(|found| {
            matches!(
                found.insight.lifecycle,
                database::types::insights::InsightLifecycle::Worse { .. }
            )
        }))
    }

    async fn watching(&mut self) -> Result<Next, database::Error> {
        let database::queries::fixes::Phase::Watching(deployed) = self.watch.phase.clone() else {
            unreachable!("only a deployed fix is watched")
        };
        if self.is_rolled_back(&deployed).await? {
            return Ok(Next::At(self.pace()));
        }
        let stored = self.stored().await?;
        let count = self.plan.checks.len();
        let (round, elapsed) = (*self.watch.round, self.now - deployed.at);
        let before = stage_of(&stored, 0, database::types::fixes::FixStage::Before, count);
        let is_read = |stage| stored.iter().any(|read| *read.round == round && read.stage == stage);
        let due = stages(self.plan.watch_hours)
            .into_iter()
            .find(|(_, after)| elapsed >= *after)
            .map(|(stage, _)| stage);
        let is_last = due == Some(database::types::fixes::FixStage::Last);
        let is_asked = self.watch.asked_at.is_some();
        let stage = match due {
            Some(stage) if !is_read(stage) || is_last => Some(stage),
            _ if is_asked => Some(database::types::fixes::FixStage::Asked),
            _ => None,
        };
        if let Some(stage) = stage {
            let readings = self.read(Some(deployed.at), stage, is_last && is_read(stage)).await?;
            let is_late = elapsed
                >= time::Duration::hours(i64::from(self.plan.watch_hours)) + INSIGHT_EXTRA_MAX;
            if is_last && !is_late && self.is_measuring_still(&readings) {
                return Ok(Next::At(self.now + LOOK_EVERY_LATER * 6));
            }
            let after: Vec<_> = readings.into_iter().map(Some).collect();
            let mut judged = judge(&self.plan, &before, &after, elapsed);
            if is_last
                && judged.verdict == sentinel::check::Verdict::NotFixed
                && self.insight_got_worse().await?
            {
                judged.verdict = sentinel::check::Verdict::Worse;
            }
            if is_last || judged.verdict == sentinel::check::Verdict::Worse {
                return self.judged(judged.verdict, &judged.reason).await;
            }
        }
        let next_stage = stages(self.plan.watch_hours)
            .into_iter()
            .map(|(_, after)| deployed.at + after)
            .filter(|at| *at > self.now)
            .min();
        Ok(Next::At(next_stage.map_or_else(|| self.pace(), |at| at.min(self.pace()))))
    }

    async fn step(&mut self) -> Result<Next, database::Error> {
        if *self.watch.round == 0 && self.stored().await?.is_empty() {
            self.read(None, database::types::fixes::FixStage::Before, false).await?;
        }
        match &self.watch.phase {
            database::queries::fixes::Phase::Waiting { .. } => self.wait().await,
            database::queries::fixes::Phase::Watching(_) => self.watching().await,
            database::queries::fixes::Phase::Judged { .. } => Ok(Next::Judged),
        }
    }
}

async fn look(
    sources: crate::fixes::Sources<'_>,
    id: database::types::FixWatchId,
) -> Result<bool, database::Error> {
    let loaded = sources
        .pool
        .read(async move |connection| {
            let Some(watch) = database::queries::fixes::watch(connection, id).await? else {
                return Ok(None);
            };
            let target = crate::fixes::target(connection, &watch.item).await?;
            Ok(Some((watch, target)))
        })
        .await?;
    let Some((watch, target)) = loaded else { return Ok(false) };
    if !watch.is_open() {
        return Ok(false);
    }
    let asked_at = watch.asked_at;
    let plan = match crate::fixes::plan_of(&watch) {
        Ok(plan) => plan,
        Err(error) => {
            tracing::error!(%error, "the stored plan of a fix is invalid");
            let plan = sentinel::check::Plan::new(Vec::new(), sentinel::check::Deploy::Merge);
            let now = sources.pool.now().get();
            let step = Step { sources, watch, plan, target, now };
            let reason = "garimpo can't read what it had to check.";
            step.judged(sentinel::check::Verdict::CantTell, reason).await?;
            return Ok(true);
        },
    };
    let now = sources.pool.now().get();
    let mut step = Step { sources, watch, plan, target, now };
    match step.step().await? {
        Next::Judged => Ok(true),
        Next::At(next) => {
            sources
                .pool
                .write(async move |connection| {
                    database::queries::fixes::look_again_at(connection, id, asked_at, next).await
                })
                .await?;
            Ok(false)
        },
    }
}

pub async fn look_at_due(
    sources: crate::fixes::Sources<'_>,
    stop: impl Fn() -> bool,
) -> Result<Looked, database::Error> {
    let limit = const { std::num::NonZeroU16::new(LOOKED_AT_MAX).unwrap() };
    let deadline = tokio::time::Instant::now() + LOOK_TIME_MAX
        - crate::fixes::read::READ_ALL_TIME_MAX
        - std::time::Duration::from_secs(60);
    let due = sources
        .pool
        .read(async move |connection| {
            let now = connection.now().get();
            database::queries::fixes::due(connection, now, limit).await
        })
        .await?;
    let mut looked = Looked::default();
    for id in due {
        if stop() || tokio::time::Instant::now() >= deadline {
            break;
        }
        looked.looked_at += 1;
        match look(sources, id).await {
            Ok(true) => looked.judged += 1,
            Ok(false) => {},
            Err(error) => {
                tracing::error!(%error, id = *id, "couldn't check a fix");
                looked.errors += 1;
            },
        }
    }
    Ok(looked)
}
