const NEXT_RUN_STEPS_MAX: u8 = 16;
pub const TICK_TRANSACTIONS_MAX: u16 = 1 + database::queries::ci_schedules::CI_SCHEDULES_SCAN_MAX;

type LocalTimes = std::collections::BTreeMap<
    (database::types::IanaTimeZone, time::OffsetDateTime),
    time::PrimitiveDateTime,
>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiScheduleReadiness {
    Ready,
    ProjectDisabled,
    AppNotInstalled,
    MissingBranchHead,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiScheduleView {
    pub schedule: database::queries::ci_schedules::CiScheduleRow,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub next_run_at: Option<time::OffsetDateTime>,
    pub readiness: CiScheduleReadiness,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListCiSchedulesOutcome {
    Listed(Vec<CiScheduleView>),
    ProjectNotFound,
}

pub async fn list_ci_schedules(
    pool: &database::Pool,
    project_public_id: Option<database::types::Uuidv7>,
) -> Result<ListCiSchedulesOutcome, database::Error> {
    pool.read(async move |connection| {
        let now = connection.now().get();
        list_ci_schedules_at_in_tx(connection, project_public_id, now).await
    })
    .await
}

async fn local_time(
    connection: &mut database::ReadConnection<'_>,
    time_zone: &database::types::IanaTimeZone,
    at: time::OffsetDateTime,
    local_times: &mut LocalTimes,
) -> Result<time::PrimitiveDateTime, database::Error> {
    assert!(at.offset().is_utc());
    if time_zone.as_str() == "UTC" {
        return Ok(time::PrimitiveDateTime::new(at.date(), at.time()));
    }
    let key = (time_zone.clone(), at);
    if let Some(&known) = local_times.get(&key) {
        return Ok(known);
    }
    let local =
        database::queries::ci_schedules::local_timestamp_in_time_zone(connection, at, time_zone)
            .await?;
    local_times.insert(key, local);
    Ok(local)
}

async fn first_minute_after_clock_change(
    connection: &mut database::ReadConnection<'_>,
    time_zone: &database::types::IanaTimeZone,
    from: time::OffsetDateTime,
    within: time::Duration,
    local_times: &mut LocalTimes,
) -> Result<time::OffsetDateTime, database::Error> {
    assert!(within >= time::Duration::MINUTE);
    assert!(within <= time::Duration::DAY);
    let local_from = local_time(connection, time_zone, from, local_times).await?;
    let mut before_minutes = 0;
    let mut after_minutes = within.whole_minutes();
    while after_minutes - before_minutes > 1 {
        let middle_minutes = i64::midpoint(before_minutes, after_minutes);
        let elapsed = time::Duration::minutes(middle_minutes);
        let local = local_time(connection, time_zone, from + elapsed, local_times).await?;
        if local == local_from + elapsed {
            before_minutes = middle_minutes;
        } else {
            after_minutes = middle_minutes;
        }
    }
    Ok(from + time::Duration::minutes(after_minutes))
}

async fn next_run_after(
    connection: &mut database::ReadConnection<'_>,
    cron: &project_config::CronExpression,
    time_zone: &database::types::IanaTimeZone,
    now: time::OffsetDateTime,
    local_times: &mut LocalTimes,
) -> Result<Option<time::OffsetDateTime>, database::Error> {
    let mut at = now;
    let mut local = local_time(connection, time_zone, at, local_times).await?;
    for _ in 0..NEXT_RUN_STEPS_MAX {
        let Some(next_local) = cron.next_after(local) else {
            return Ok(None);
        };
        let wait = next_local - local;
        assert!(wait.is_positive());
        let step = wait.min(time::Duration::DAY);
        let stepped = local_time(connection, time_zone, at + step, local_times).await?;
        if stepped != local + step {
            let changed =
                first_minute_after_clock_change(connection, time_zone, at, step, local_times)
                    .await?;
            at = changed - time::Duration::MINUTE;
            local = local_time(connection, time_zone, changed, local_times).await?
                - time::Duration::MINUTE;
        } else if step == wait {
            let next_run = at + step;
            assert!(next_run > now);
            return Ok(Some(next_run));
        } else {
            at += (wait - time::Duration::DAY).max(time::Duration::DAY);
            local = local_time(connection, time_zone, at, local_times).await?;
        }
    }
    Ok(None)
}

pub(crate) async fn list_ci_schedules_at_in_tx(
    connection: &mut database::ReadConnection<'_>,
    project_public_id: Option<database::types::Uuidv7>,
    at: time::OffsetDateTime,
) -> Result<ListCiSchedulesOutcome, database::Error> {
    let project_id = match project_public_id {
        None => None,
        Some(public_id) => {
            let Some(project) =
                database::queries::projects::get_by_public_id(connection, public_id).await?
            else {
                return Ok(ListCiSchedulesOutcome::ProjectNotFound);
            };
            Some(project.id)
        },
    };
    let rows = database::queries::ci_schedules::list_with_projects(connection, project_id).await?;

    let current_minute = truncate_to_utc_minute(at);
    let mut local_times = LocalTimes::new();
    let mut branch_heads: std::collections::BTreeMap<
        (database::types::ProjectId, database::types::GitRefName),
        bool,
    > = std::collections::BTreeMap::new();

    let mut views = Vec::with_capacity(rows.len());
    for database::queries::ci_schedules::CiScheduleWithProjectRow { schedule, project } in rows {
        let readiness = if !project.enabled {
            CiScheduleReadiness::ProjectDisabled
        } else if project.github_repo_id.is_none() || project.installation_id.is_none() {
            CiScheduleReadiness::AppNotInstalled
        } else {
            let key = (schedule.project_id, schedule.ref_name.clone());
            let has_head = if let Some(&known) = branch_heads.get(&key) {
                known
            } else {
                let found = database::queries::ci_schedules::find_branch_head(
                    connection,
                    schedule.project_id,
                    &schedule.ref_name,
                )
                .await?
                .is_some();
                branch_heads.insert(key, found);
                found
            };
            if has_head {
                CiScheduleReadiness::Ready
            } else {
                CiScheduleReadiness::MissingBranchHead
            }
        };
        let next_run_at = match project_config::CronExpression::parse(&schedule.cron_expression) {
            Ok(cron) => {
                next_run_after(
                    connection,
                    &cron,
                    &schedule.time_zone,
                    current_minute,
                    &mut local_times,
                )
                .await?
            },
            Err(_) => None,
        };
        views.push(CiScheduleView {
            schedule,
            project_public_id: project.public_id,
            project_slug: project.slug,
            next_run_at,
            readiness,
        });
    }

    views.sort_by(|left, right| {
        left.project_slug
            .as_str()
            .cmp(right.project_slug.as_str())
            .then_with(|| left.schedule.id.cmp(&right.schedule.id))
    });

    Ok(ListCiSchedulesOutcome::Listed(views))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CiScheduleTickSummary {
    pub checked: usize,
    pub triggered: usize,
    pub skipped_disabled: usize,
    pub skipped_no_head_sha: usize,
    pub skipped_invalid: usize,
}

enum DispatchOutcome {
    NotClaimed,
    ProjectDisabled {
        project_slug: database::types::ProjectSlug,
    },
    NoHeadSha {
        project_slug: database::types::ProjectSlug,
    },
    Answered {
        project_slug: database::types::ProjectSlug,
        answer: database::queries::ci_runs::CreateRunOutcome,
    },
}

pub async fn tick_ci_schedules(
    pool: &database::Pool,
) -> Result<CiScheduleTickSummary, database::Error> {
    tick_ci_schedules_at(pool, pool.now().get()).await
}

fn truncate_to_utc_minute(at: time::OffsetDateTime) -> time::OffsetDateTime {
    let utc = at.to_offset(time::UtcOffset::UTC);
    utc.replace_second(0)
        .and_then(|value| value.replace_nanosecond(0))
        .unwrap_or_else(|_| unreachable!("0 seconds and 0 nanoseconds are always valid"))
}

async fn tick_ci_schedules_at(
    pool: &database::Pool,
    at: time::OffsetDateTime,
) -> Result<CiScheduleTickSummary, database::Error> {
    let current_minute = truncate_to_utc_minute(at);
    let candidates = pool
        .read(async move |connection| {
            database::queries::ci_schedules::list_due_candidates(connection, current_minute).await
        })
        .await?;

    let mut summary = CiScheduleTickSummary::default();
    let mut due_schedules = Vec::new();
    for database::queries::ci_schedules::DueCiScheduleCandidate { schedule, local_now } in
        candidates
    {
        summary.checked += 1;
        let Ok(parsed_cron) = project_config::CronExpression::parse(&schedule.cron_expression)
        else {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *schedule.project_id,
                cron = &*schedule.cron_expression,
                "skipping CI schedule with invalid stored cron expression"
            );
            summary.skipped_invalid += 1;
            continue;
        };

        let due = parsed_cron.matches(
            local_now.minute(),
            local_now.hour(),
            local_now.day(),
            u8::from(local_now.month()),
            local_now.weekday().number_days_from_sunday(),
        );
        if due {
            due_schedules.push(schedule);
        }
    }
    assert!(due_schedules.len() < usize::from(TICK_TRANSACTIONS_MAX));

    let actor = crate::schedules::SCHEDULED_ACTOR
        .parse::<database::types::GithubActor>()
        .unwrap_or_else(|_| unreachable!("SCHEDULED_ACTOR is a valid GithubActor"));

    let mut first_error = None;
    for schedule in due_schedules {
        match Box::pin(dispatch_due_schedule(pool, &schedule, current_minute, &actor)).await {
            Ok(outcome) => record_dispatch_outcome(&mut summary, &schedule, &outcome),
            Err(error) => {
                tracing::warn!(
                    schedule_id = *schedule.id,
                    project_id = *schedule.project_id,
                    %error,
                    "failed to dispatch due CI schedule"
                );
                first_error.get_or_insert(error);
            },
        }
    }

    match first_error {
        Some(error) => Err(error),
        None => Ok(summary),
    }
}

async fn dispatch_due_schedule(
    pool: &database::Pool,
    schedule: &database::queries::ci_schedules::CiScheduleRow,
    current_minute: time::OffsetDateTime,
    actor: &database::types::GithubActor,
) -> Result<DispatchOutcome, database::Error> {
    let schedule_id = schedule.id;
    let project_id = schedule.project_id;
    let ref_name = schedule.ref_name.clone();
    let actor = actor.clone();
    pool.write(async move |connection| {
        let project = database::queries::ci_projects::get_project(connection, project_id).await?;
        if !project.enabled {
            return Ok(DispatchOutcome::ProjectDisabled { project_slug: project.slug });
        }

        let Some(head_sha) =
            database::queries::ci_schedules::find_branch_head(connection, project.id, &ref_name)
                .await?
        else {
            return Ok(DispatchOutcome::NoHeadSha { project_slug: project.slug });
        };

        let claimed =
            database::queries::ci_schedules::mark_fired(connection, schedule_id, current_minute)
                .await?;
        if !claimed {
            return Ok(DispatchOutcome::NotClaimed);
        }

        let input = crate::github::ci_input(
            &project,
            database::queries::ci_runs::RunTrigger::Schedule { base_sha: None },
            ref_name.clone(),
            head_sha,
            actor.clone(),
        );
        let answer = database::queries::ci_runs::create_run(connection, &input).await?;
        Ok(DispatchOutcome::Answered { project_slug: project.slug, answer })
    })
    .await
}

fn record_dispatch_outcome(
    summary: &mut CiScheduleTickSummary,
    schedule: &database::queries::ci_schedules::CiScheduleRow,
    outcome: &DispatchOutcome,
) {
    match outcome {
        DispatchOutcome::NotClaimed => {},
        DispatchOutcome::ProjectDisabled { project_slug } => {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *schedule.project_id,
                project = project_slug.as_str(),
                "skipping due CI schedule for disabled project"
            );
            summary.skipped_disabled += 1;
        },
        DispatchOutcome::NoHeadSha { project_slug } => {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *schedule.project_id,
                project = project_slug.as_str(),
                ref_name = schedule.ref_name.as_str(),
                "skipping due CI schedule without a resolved commit SHA"
            );
            summary.skipped_no_head_sha += 1;
        },
        DispatchOutcome::Answered { project_slug, answer } => match answer {
            database::queries::ci_runs::CreateRunOutcome::Created(created) => {
                tracing::info!(
                    schedule_id = *schedule.id,
                    schedule_name = schedule.name.as_deref().unwrap_or(""),
                    project_id = *schedule.project_id,
                    project = project_slug.as_str(),
                    run_id = *created.run.id,
                    ref_name = created.run.ref_name.as_str(),
                    head_sha = created.run.head_sha.as_str(),
                    "dispatched scheduled CI run"
                );
                summary.triggered += 1;
            },
            database::queries::ci_runs::CreateRunOutcome::ProjectNotFound
            | database::queries::ci_runs::CreateRunOutcome::ProjectDisabled
            | database::queries::ci_runs::CreateRunOutcome::AppNotInstalled => {
                tracing::warn!(
                    schedule_id = *schedule.id,
                    project_id = *schedule.project_id,
                    project = project_slug.as_str(),
                    outcome = ?answer,
                    "skipping due CI schedule because project cannot accept runs"
                );
                summary.skipped_disabled += 1;
            },
            database::queries::ci_runs::CreateRunOutcome::InvalidTriggerRef
            | database::queries::ci_runs::CreateRunOutcome::InvalidDag => {
                tracing::warn!(
                    schedule_id = *schedule.id,
                    project_id = *schedule.project_id,
                    project = project_slug.as_str(),
                    outcome = ?answer,
                    "skipping due CI schedule due to invalid run input"
                );
                summary.skipped_invalid += 1;
            },
        },
    }
}

#[cfg(test)]
mod tests {
    fn sample_config(slug: &str, schedules_toml: &str) -> String {
        format!(
            r#"
[project]
slug = "{slug}"
repo_url = "https://github.com/lorenzolfm/{slug}"
default_branch = "main"

[triggers]
on_push = true
{schedules_toml}

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/lorenzolfm/{slug}-fuzz:main"
binary = "/targets/parser"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256
"#
        )
    }

    fn test_pool(test_db: &database::testing::TestDatabase) -> database::Pool {
        database::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap()
    }

    fn utc(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> time::OffsetDateTime {
        let month = time::Month::try_from(month).unwrap();
        time::OffsetDateTime::new_utc(
            time::Date::from_calendar_date(year, month, day).unwrap(),
            time::Time::from_hms(hour, minute, 0).unwrap(),
        )
    }

    async fn insert_project(
        pool: &database::Pool,
        slug: &str,
        repo_id: i64,
        enabled: bool,
    ) -> database::queries::projects::ProjectRow {
        let slug = slug.parse::<database::types::ProjectSlug>().unwrap();
        let owner = database::types::GithubLogin::try_from("lorenzolfm".to_owned()).unwrap();
        let repo = database::types::GithubRepoName::try_from(slug.as_str().to_owned()).unwrap();
        let input = database::queries::projects::UpsertProject {
            slug,
            github_owner: owner,
            github_repo: repo,
            github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
            installation_id: database::types::PositiveBigint::try_from(1001).unwrap(),
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            visibility: database::types::ProjectVisibility::Public,
            trust_policy: database::types::ci::TrustPolicy::from_stored(false, Vec::new(), false)
                .unwrap(),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled,
        };
        let outcome = crate::projects::upsert(pool, input).await.unwrap();
        match outcome {
            crate::projects::UpsertProjectOutcome::Upserted(row) => *row,
            crate::projects::UpsertProjectOutcome::ManagedInGit => unreachable!(),
        }
    }

    async fn seed_branch_head(
        pool: &database::Pool,
        client: &tokio_postgres::Client,
        project_id: database::types::ProjectId,
        ref_name: &str,
        head_sha: &str,
    ) {
        client
            .batch_execute(&format!(
                "INSERT INTO github_ref_heads (project_id, ref_name, source_ref, head_sha)
                 VALUES ({}, '{ref_name}', '{ref_name}', '{head_sha}')",
                *project_id,
            ))
            .await
            .unwrap();
        let ref_name = database::types::GitRefName::try_from(ref_name.to_owned()).unwrap();
        let head_sha = head_sha.parse::<database::types::Commit>().unwrap();
        let actor = database::types::GithubActor::try_from("lorenzolfm".to_owned()).unwrap();
        let job_name = database::types::JobName::try_from("nix-eval".to_owned()).unwrap();
        let depends_on =
            database::types::ci::JobDependencies::parse(Vec::new(), &job_name).unwrap();
        let spec_json = database::types::ci::JobSpecJson::parse_str("{}").unwrap();
        let input = database::queries::ci_runs::CreateRunInput {
            project_id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name,
            head_sha,
            actor,
            jobs: vec![database::queries::ci_runs::NewJobSpec {
                name: job_name,
                kind: database::types::JobKind::NixEval,
                depends_on,
                required_arch: database::types::WorkerArch::X86_64,
                required_labels: database::types::ci::Labels::empty(),
                spec_json,
                max_attempts: database::types::ci::MaxAttempts::DEFAULT,
                matrix: None,
            }],
        };
        let outcome = crate::ci_runs::trigger_run(pool, &input).await.unwrap();
        assert!(matches!(outcome, database::queries::ci_runs::CreateRunOutcome::Created(_)));
    }

    #[tokio::test]
    async fn sync_config_persists_updates_deletes_and_rejects_unusable_zones_and_branches() {
        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        database::within(database::Budget::of(32), async {
            let project = insert_project(&pool, "cron-sync", 9001, true).await;

            let initial = sample_config(
                "cron-sync",
                r#"
[[triggers.schedules]]
name = "weekly-audit"
cron = "0 6 * * 1"

[[triggers.schedules]]
name = "nightly-release"
cron = "0 2 * * *"
branch = "release/1.0"
time_zone = "America/New_York"
"#,
            );
            let outcome =
                crate::projects::sync_config(&pool, project.slug.clone(), &initial).await.unwrap();
            assert!(matches!(outcome, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

            let stored = pool
                .read(async move |connection| {
                    database::queries::ci_schedules::list_for_project(connection, project.id).await
                })
                .await
                .unwrap();
            assert_eq!(stored.len(), 2);
            assert_eq!(stored[0].name.as_deref(), Some("weekly-audit"));
            assert_eq!(&*stored[0].cron_expression, "0 6 * * 1");
            assert_eq!(stored[0].ref_name.as_str(), "refs/heads/main");
            assert_eq!(stored[0].time_zone.as_str(), "UTC");
            assert_eq!(stored[1].name.as_deref(), Some("nightly-release"));
            assert_eq!(stored[1].ref_name.as_str(), "refs/heads/release/1.0");
            assert_eq!(stored[1].time_zone.as_str(), "America/New_York");

            let bad_tz = sample_config(
                "cron-sync",
                r#"
[[triggers.schedules]]
cron = "0 6 * * 1"
time_zone = "Mars/Olympus_Mons"
"#,
            );
            let rejected =
                crate::projects::sync_config(&pool, project.slug.clone(), &bad_tz).await.unwrap();
            assert!(
                matches!(
                    rejected,
                    crate::projects::SyncProjectConfigOutcome::InvalidConfig(ref msg)
                        if msg.contains("Mars/Olympus_Mons")
                ),
                "{rejected:?}",
            );

            let bad_branch = sample_config(
                "cron-sync",
                r#"
[[triggers.schedules]]
cron = "0 6 * * 1"
branch = "fix+1"
"#,
            );
            let rejected = crate::projects::sync_config(&pool, project.slug.clone(), &bad_branch)
                .await
                .unwrap();
            assert!(
                matches!(
                    rejected,
                    crate::projects::SyncProjectConfigOutcome::InvalidConfig(ref msg)
                        if msg.contains("triggers.schedules[0].branch \"fix+1\"")
                ),
                "{rejected:?}",
            );

            let still_stored = pool
                .read(async move |connection| {
                    database::queries::ci_schedules::list_for_project(connection, project.id).await
                })
                .await
                .unwrap();
            assert_eq!(still_stored.len(), 2);

            let reduced = sample_config(
                "cron-sync",
                r#"
[[triggers.schedules]]
name = "weekly-audit-renamed"
cron = "0 6 * * 1"
"#,
            );
            let synced =
                crate::projects::sync_config(&pool, project.slug.clone(), &reduced).await.unwrap();
            assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

            let after_delete = pool
                .read(async move |connection| {
                    database::queries::ci_schedules::list_for_project(connection, project.id).await
                })
                .await
                .unwrap();
            assert_eq!(after_delete.len(), 1);
            assert_eq!(after_delete[0].id, stored[0].id);
            assert_eq!(after_delete[0].name.as_deref(), Some("weekly-audit-renamed"));

            let none_left = sample_config("cron-sync", "");
            let cleared = crate::projects::sync_config(&pool, project.slug.clone(), &none_left)
                .await
                .unwrap();
            assert!(matches!(cleared, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

            let empty = pool
                .read(async move |connection| {
                    database::queries::ci_schedules::list_for_project(connection, project.id).await
                })
                .await
                .unwrap();
            assert_eq!(empty, []);
        })
        .await;
    }

    #[tokio::test]
    async fn tick_dispatches_once_per_minute_respects_timezone_and_skips_disabled_or_headless() {
        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        Box::pin(database::within(database::Budget::of(32), async {
            let active = insert_project(&pool, "cron-active", 9101, true).await;
            let disabled = insert_project(&pool, "cron-disabled", 9102, true).await;
            let headless = insert_project(&pool, "cron-headless", 9103, true).await;

            let main_sha = "1111111111111111111111111111111111111111";
            let release_sha = "2222222222222222222222222222222222222222";
            let (client, connection) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);
            for (project_id, ref_name, head_sha) in [
                (active.id, "refs/heads/main", main_sha),
                (active.id, "refs/heads/release/1.0", release_sha),
                (disabled.id, "refs/heads/main", main_sha),
                (headless.id, "refs/heads/topic", release_sha),
            ] {
                seed_branch_head(&pool, &client, project_id, ref_name, head_sha).await;
            }
            let disabled = insert_project(&pool, "cron-disabled", 9102, false).await;

            let active_cfg = sample_config(
                "cron-active",
                r#"
[[triggers.schedules]]
name = "weekly-utc"
cron = "0 6 * * 1"

[[triggers.schedules]]
name = "ny-release"
cron = "0 1 * * 1"
branch = "release/1.0"
time_zone = "America/New_York"
"#,
            );
            let disabled_cfg = sample_config(
                "cron-disabled",
                r#"
[[triggers.schedules]]
cron = "0 6 * * 1"
"#,
            );
            let headless_cfg = sample_config(
                "cron-headless",
                r#"
[[triggers.schedules]]
cron = "0 6 * * 1"
"#,
            );

            assert!(matches!(
                crate::projects::sync_config(&pool, active.slug.clone(), &active_cfg)
                    .await
                    .unwrap(),
                crate::projects::SyncProjectConfigOutcome::Synced { .. }
            ));
            assert!(matches!(
                crate::projects::sync_config(&pool, disabled.slug.clone(), &disabled_cfg)
                    .await
                    .unwrap(),
                crate::projects::SyncProjectConfigOutcome::Synced { .. }
            ));
            assert!(matches!(
                crate::projects::sync_config(&pool, headless.slug.clone(), &headless_cfg)
                    .await
                    .unwrap(),
                crate::projects::SyncProjectConfigOutcome::Synced { .. }
            ));

            let monday_0600_utc = time::OffsetDateTime::new_utc(
                time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
                time::Time::from_hms(6, 0, 17).unwrap(),
            );
            let first_tick =
                crate::ci_schedules::tick_ci_schedules_at(&pool, monday_0600_utc).await.unwrap();
            assert_eq!(first_tick.triggered, 2);
            assert_eq!(first_tick.skipped_disabled, 1);
            assert_eq!(first_tick.skipped_no_head_sha, 1);

            let same_minute_second_tick = time::OffsetDateTime::new_utc(
                time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
                time::Time::from_hms(6, 0, 49).unwrap(),
            );
            let second_tick =
                crate::ci_schedules::tick_ci_schedules_at(&pool, same_minute_second_tick)
                    .await
                    .unwrap();
            assert_eq!(second_tick.triggered, 0);

            let filters = database::queries::ci_runs::RunListFilters {
                project_id: Some(active.id),
                trigger_event: Some(database::types::RunTriggerEvent::Schedule),
                ..database::queries::ci_runs::RunListFilters::default()
            };
            let page = crate::ci_runs::list_runs(
                &pool,
                filters,
                None,
                std::num::NonZeroU16::new(10).unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(page.rows().len(), 2);

            let mut refs_and_shas: Vec<(&str, &str)> = page
                .rows()
                .iter()
                .map(|run| (run.ref_name.as_str(), run.head_sha.as_str()))
                .collect();
            refs_and_shas.sort_unstable();
            assert_eq!(
                refs_and_shas,
                vec![("refs/heads/main", main_sha), ("refs/heads/release/1.0", release_sha)],
            );

            for run in page.rows() {
                assert_eq!(
                    run.trigger,
                    database::queries::ci_runs::RecordedRunTrigger::Schedule { base_sha: None }
                );
                let crate::ci_runs::GetRunOutcome::Found(detail) =
                    crate::ci_runs::get_run(&pool, run.id).await.unwrap()
                else {
                    panic!("scheduled run must be found");
                };
                assert_eq!(detail.jobs.len(), 1);
                assert_eq!(detail.jobs[0].kind, database::types::JobKind::NixEval);
            }
        }))
        .await;
    }

    #[tokio::test]
    async fn list_ci_schedules_derives_readiness_next_run_and_filters_by_project() {
        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        Box::pin(database::within(database::Budget::of(32), async {
            let active = insert_project(&pool, "cron-list-active", 9201, true).await;
            let disabled = insert_project(&pool, "cron-list-disabled", 9202, true).await;
            let headless = insert_project(&pool, "cron-list-headless", 9203, true).await;
            let uninstalled = insert_project(&pool, "cron-list-uninstalled", 9204, true).await;

            let main_sha = "3333333333333333333333333333333333333333";
            let (client, connection) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);
            seed_branch_head(&pool, &client, active.id, "refs/heads/main", main_sha).await;
            seed_branch_head(&pool, &client, disabled.id, "refs/heads/main", main_sha).await;
            seed_branch_head(&pool, &client, uninstalled.id, "refs/heads/main", main_sha).await;
            let disabled = insert_project(&pool, "cron-list-disabled", 9202, false).await;
            client
                .batch_execute(&format!(
                    "UPDATE projects SET installation_id = NULL WHERE id = {}",
                    *uninstalled.id,
                ))
                .await
                .unwrap();

            let active_cfg = sample_config(
                "cron-list-active",
                r#"
[[triggers.schedules]]
name = "weekly-utc"
cron = "0 6 * * 1"

[[triggers.schedules]]
name = "ny-nightly"
cron = "0 2 * * *"
time_zone = "America/New_York"
"#,
            );
            let disabled_cfg = sample_config(
                "cron-list-disabled",
                r#"
[[triggers.schedules]]
name = "paused-nightly"
cron = "0 3 * * *"
"#,
            );
            let headless_cfg = sample_config(
                "cron-list-headless",
                r#"
[[triggers.schedules]]
name = "missing-head"
cron = "30 4 * * 1-5"
branch = "staging"
"#,
            );
            let uninstalled_cfg = sample_config(
                "cron-list-uninstalled",
                r#"
[[triggers.schedules]]
cron = "0 5 * * *"
"#,
            );

            for (slug, cfg) in [
                (&active.slug, &active_cfg),
                (&disabled.slug, &disabled_cfg),
                (&headless.slug, &headless_cfg),
                (&uninstalled.slug, &uninstalled_cfg),
            ] {
                assert!(matches!(
                    crate::projects::sync_config(&pool, slug.clone(), cfg).await.unwrap(),
                    crate::projects::SyncProjectConfigOutcome::Synced { .. }
                ));
            }

            let sunday_utc = time::OffsetDateTime::new_utc(
                time::Date::from_calendar_date(2026, time::Month::December, 20).unwrap(),
                time::Time::from_hms(16, 0, 0).unwrap(),
            );
            let all = pool
                .read(async move |connection| {
                    crate::ci_schedules::list_ci_schedules_at_in_tx(connection, None, sunday_utc)
                        .await
                })
                .await
                .unwrap();
            let crate::ci_schedules::ListCiSchedulesOutcome::Listed(views) = all else {
                panic!("expected listed schedules");
            };
            assert_eq!(views.len(), 5);

            assert_eq!(views[0].project_slug.as_str(), "cron-list-active");
            assert_eq!(views[0].schedule.name.as_deref(), Some("weekly-utc"));
            assert_eq!(views[0].readiness, crate::ci_schedules::CiScheduleReadiness::Ready);
            assert_eq!(
                views[0].next_run_at,
                Some(time::OffsetDateTime::new_utc(
                    time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
                    time::Time::from_hms(6, 0, 0).unwrap(),
                ))
            );

            assert_eq!(views[1].project_slug.as_str(), "cron-list-active");
            assert_eq!(views[1].schedule.name.as_deref(), Some("ny-nightly"));
            assert_eq!(views[1].readiness, crate::ci_schedules::CiScheduleReadiness::Ready);
            assert_eq!(
                views[1].next_run_at,
                Some(time::OffsetDateTime::new_utc(
                    time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
                    time::Time::from_hms(7, 0, 0).unwrap(),
                ))
            );

            assert_eq!(views[2].project_slug.as_str(), "cron-list-disabled");
            assert_eq!(
                views[2].readiness,
                crate::ci_schedules::CiScheduleReadiness::ProjectDisabled
            );

            assert_eq!(views[3].project_slug.as_str(), "cron-list-headless");
            assert_eq!(
                views[3].readiness,
                crate::ci_schedules::CiScheduleReadiness::MissingBranchHead
            );

            assert_eq!(views[4].project_slug.as_str(), "cron-list-uninstalled");
            assert_eq!(
                views[4].readiness,
                crate::ci_schedules::CiScheduleReadiness::AppNotInstalled
            );

            let active_public_id = active.public_id;
            let filtered = pool
                .read(async move |connection| {
                    crate::ci_schedules::list_ci_schedules_at_in_tx(
                        connection,
                        Some(active_public_id),
                        sunday_utc,
                    )
                    .await
                })
                .await
                .unwrap();
            let crate::ci_schedules::ListCiSchedulesOutcome::Listed(filtered_views) = filtered
            else {
                panic!("expected filtered schedules");
            };
            assert_eq!(filtered_views.len(), 2);

            let unknown_id =
                "01950000-0000-7000-8000-000000000999".parse::<database::types::Uuidv7>().unwrap();
            let missing = pool
                .read(async move |connection| {
                    crate::ci_schedules::list_ci_schedules_at_in_tx(
                        connection,
                        Some(unknown_id),
                        sunday_utc,
                    )
                    .await
                })
                .await
                .unwrap();
            assert_eq!(missing, crate::ci_schedules::ListCiSchedulesOutcome::ProjectNotFound);
        }))
        .await;
    }

    #[tokio::test]
    async fn next_run_skips_times_a_clock_change_drops_and_lists_both_times_it_repeats() {
        const DAILY_IN_GAP: &str = "30 2 * * *";
        const WHOLE_GAP: &str = "*/5 2 * * *";
        const YEARLY_IN_GAP: &str = "30 2 8 3 *";
        const DAILY_REPEATED: &str = "30 1 * * *";
        const QUARTER_HOURS: &str = "*/15 * * * *";
        const NEXT_SUMMER: &str = "0 6 1 7 *";
        const DATE_REPEATED: &str = "30 23 * * *";
        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        Box::pin(database::within(database::Budget::of(32), async {
            let project = insert_project(&pool, "cron-dst", 9301, true).await;
            let schedules_toml = [
                (DAILY_IN_GAP, "America/New_York"),
                (WHOLE_GAP, "America/New_York"),
                (YEARLY_IN_GAP, "America/New_York"),
                (DAILY_REPEATED, "America/New_York"),
                (QUARTER_HOURS, "America/New_York"),
                (NEXT_SUMMER, "America/New_York"),
                (DATE_REPEATED, "Asia/Beirut"),
            ]
            .map(|(cron, time_zone)| {
                format!("[[triggers.schedules]]\ncron = \"{cron}\"\ntime_zone = \"{time_zone}\"\n")
            })
            .concat();
            let config = sample_config("cron-dst", &schedules_toml);
            assert!(matches!(
                crate::projects::sync_config(&pool, project.slug.clone(), &config).await.unwrap(),
                crate::projects::SyncProjectConfigOutcome::Synced { .. }
            ));

            for (cron, at, expected) in [
                (DAILY_IN_GAP, utc(2026, 3, 7, 12, 0), utc(2026, 3, 9, 6, 30)),
                (WHOLE_GAP, utc(2026, 3, 8, 6, 58), utc(2026, 3, 9, 6, 0)),
                (YEARLY_IN_GAP, utc(2026, 3, 1, 0, 0), utc(2027, 3, 8, 7, 30)),
                (DAILY_REPEATED, utc(2026, 11, 1, 4, 0), utc(2026, 11, 1, 5, 30)),
                (DAILY_REPEATED, utc(2026, 11, 1, 5, 30), utc(2026, 11, 1, 6, 30)),
                (DAILY_REPEATED, utc(2026, 11, 1, 6, 30), utc(2026, 11, 2, 6, 30)),
                (QUARTER_HOURS, utc(2026, 11, 1, 5, 50), utc(2026, 11, 1, 6, 0)),
                (NEXT_SUMMER, utc(2026, 12, 20, 16, 0), utc(2027, 7, 1, 10, 0)),
                (DATE_REPEATED, utc(2026, 10, 24, 20, 0), utc(2026, 10, 24, 20, 30)),
                (DATE_REPEATED, utc(2026, 10, 24, 20, 30), utc(2026, 10, 24, 21, 30)),
                (DATE_REPEATED, utc(2026, 10, 24, 21, 30), utc(2026, 10, 25, 21, 30)),
            ] {
                let outcome = pool
                    .read(async move |connection| {
                        crate::ci_schedules::list_ci_schedules_at_in_tx(connection, None, at).await
                    })
                    .await
                    .unwrap();
                let crate::ci_schedules::ListCiSchedulesOutcome::Listed(views) = outcome else {
                    panic!("expected listed schedules");
                };
                let view =
                    views.iter().find(|view| &*view.schedule.cron_expression == cron).unwrap();
                assert_eq!(view.next_run_at, Some(expected), "{cron} after {at}");
            }
        }))
        .await;
    }

    #[derive(Clone, Default)]
    struct TransactionCounts {
        read: std::sync::Arc<std::sync::atomic::AtomicU32>,
        write: std::sync::Arc<std::sync::atomic::AtomicU32>,
    }

    impl TransactionCounts {
        fn take(&self) -> (u32, u32) {
            let order = std::sync::atomic::Ordering::Relaxed;
            (self.read.swap(0, order), self.write.swap(0, order))
        }
    }

    impl tracing::field::Visit for TransactionCounts {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "db.transaction.mode" {
                let count = match value {
                    "read" => &self.read,
                    "write" => &self.write,
                    other => panic!("a transaction of mode {other}"),
                };
                count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }

        fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
    }

    impl tracing::Subscriber for TransactionCounts {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.name() == "transaction"
        }

        fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            span.record(&mut self.clone());
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, _: &tracing::Event<'_>) {}

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[tokio::test]
    async fn an_idle_tick_runs_one_statement_in_one_read_transaction() {
        let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
        let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
        let meters =
            opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
        opentelemetry::global::set_meter_provider(meters.clone());
        let count_statements = || -> u64 {
            meters.force_flush().unwrap();
            let exported = metrics.get_finished_metrics().unwrap();
            let last = exported.last().unwrap();
            last.scope_metrics()
                .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
                .filter(|metric| metric.name() == "db.client.operation.duration")
                .map(|metric| {
                    let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                        opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
                    ) = metric.data()
                    else {
                        panic!("db.client.operation.duration is a histogram");
                    };
                    histogram
                        .data_points()
                        .map(opentelemetry_sdk::metrics::data::HistogramDataPoint::count)
                        .sum::<u64>()
                })
                .sum()
        };

        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        Box::pin(database::within(database::Budget::of(8), async {
            let project = insert_project(&pool, "cron-idle", 9401, true).await;
            let config = sample_config(
                "cron-idle",
                r#"
[[triggers.schedules]]
cron = "0 0 * * *"
time_zone = "America/New_York"

[[triggers.schedules]]
cron = "0 12 * * *"
time_zone = "Asia/Tokyo"

[[triggers.schedules]]
cron = "0 5 * * *"
time_zone = "Europe/Berlin"
"#,
            );
            assert!(matches!(
                crate::projects::sync_config(&pool, project.slug.clone(), &config).await.unwrap(),
                crate::projects::SyncProjectConfigOutcome::Synced { .. }
            ));
        }))
        .await;

        let transactions = TransactionCounts::default();
        let _subscriber = tracing::subscriber::set_default(transactions.clone());
        let statements_before = count_statements();
        let summary = database::within(
            database::Budget::of(1),
            crate::ci_schedules::tick_ci_schedules_at(&pool, utc(2026, 12, 21, 6, 15)),
        )
        .await
        .unwrap();

        assert_eq!(count_statements() - statements_before, 1);
        assert_eq!(transactions.take(), (1, 0));
        assert_eq!(
            summary,
            crate::ci_schedules::CiScheduleTickSummary {
                checked: 3,
                ..crate::ci_schedules::CiScheduleTickSummary::default()
            }
        );
    }

    async fn scheduled_runs(
        pool: &database::Pool,
        project_id: database::types::ProjectId,
    ) -> usize {
        let filters = database::queries::ci_runs::RunListFilters {
            project_id: Some(project_id),
            trigger_event: Some(database::types::RunTriggerEvent::Schedule),
            ..database::queries::ci_runs::RunListFilters::default()
        };
        let rows_max = std::num::NonZeroU16::new(10).unwrap();
        crate::ci_runs::list_runs(pool, filters, None, rows_max).await.unwrap().rows().len()
    }

    #[tokio::test]
    async fn a_conflict_or_an_error_on_one_schedule_leaves_the_others_dispatched() {
        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        let (client, connection) =
            tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);

        Box::pin(database::within(database::Budget::of(64), async {
            let first = insert_project(&pool, "iso-first", 9501, true).await.id;
            let middle = insert_project(&pool, "iso-middle", 9502, true).await.id;
            let last = insert_project(&pool, "iso-last", 9503, true).await.id;
            let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
            for (project_id, slug) in
                [(first, "iso-first"), (middle, "iso-middle"), (last, "iso-last")]
            {
                seed_branch_head(&pool, &client, project_id, "refs/heads/main", sha).await;
                let config = sample_config(slug, "[[triggers.schedules]]\ncron = \"0 * * * *\"\n");
                assert!(matches!(
                    crate::projects::sync_config(&pool, slug.parse().unwrap(), &config)
                        .await
                        .unwrap(),
                    crate::projects::SyncProjectConfigOutcome::Synced { .. }
                ));
            }

            client
                .batch_execute(&format!(
                    "CREATE SEQUENCE middle_attempts;
                     CREATE FUNCTION refuse_middle() RETURNS TRIGGER LANGUAGE plpgsql AS $$
                     BEGIN
                       IF nextval('middle_attempts') = 1 THEN
                         RAISE EXCEPTION 'a conflict' USING ERRCODE = '40001';
                       END IF;
                       RETURN NEW;
                     END
                     $$;
                     CREATE TRIGGER refuse_middle BEFORE INSERT ON runs FOR EACH ROW
                       WHEN (NEW.project_id = {} AND NEW.trigger_event = 'schedule')
                       EXECUTE FUNCTION refuse_middle();",
                    *middle,
                ))
                .await
                .unwrap();

            let transactions = TransactionCounts::default();
            let subscriber = tracing::subscriber::set_default(transactions.clone());
            let conflicted =
                crate::ci_schedules::tick_ci_schedules_at(&pool, utc(2026, 12, 21, 7, 0))
                    .await
                    .unwrap();
            drop(subscriber);
            assert_eq!(conflicted.triggered, 3);
            assert_eq!(transactions.take(), (1, 4), "only the refused schedule runs again");
            for project_id in [first, middle, last] {
                assert_eq!(scheduled_runs(&pool, project_id).await, 1);
            }

            client
                .batch_execute(
                    "CREATE OR REPLACE FUNCTION refuse_middle() RETURNS TRIGGER
                     LANGUAGE plpgsql AS $$
                     BEGIN
                       RAISE EXCEPTION 'an error';
                     END
                     $$;",
                )
                .await
                .unwrap();

            let failed =
                crate::ci_schedules::tick_ci_schedules_at(&pool, utc(2026, 12, 21, 8, 0)).await;
            assert!(failed.is_err(), "{failed:?}");
            assert_eq!(scheduled_runs(&pool, first).await, 2);
            assert_eq!(scheduled_runs(&pool, middle).await, 1);
            assert_eq!(scheduled_runs(&pool, last).await, 2);
        }))
        .await;
    }
}
