const NEXT_RUN_STEPS_MAX: u8 = 16;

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
    Created {
        project_id: database::types::ProjectId,
        project_slug: database::types::ProjectSlug,
        run_id: database::types::RunId,
        ref_name: database::types::GitRefName,
        head_sha: database::types::Commit,
    },
    DisabledProject {
        project_id: database::types::ProjectId,
        project_slug: database::types::ProjectSlug,
    },
    NoHeadSha {
        project_id: database::types::ProjectId,
        project_slug: database::types::ProjectSlug,
    },
    AlreadyClaimed,
    ProjectCannotAccept {
        project_id: database::types::ProjectId,
        project_slug: database::types::ProjectSlug,
        outcome: database::queries::ci_runs::CreateRunOutcome,
    },
    InvalidRunInput {
        project_id: database::types::ProjectId,
        project_slug: database::types::ProjectSlug,
        outcome: database::queries::ci_runs::CreateRunOutcome,
    },
}

pub async fn tick_ci_schedules(
    pool: &database::Pool,
) -> Result<CiScheduleTickSummary, database::Error> {
    tick_ci_schedules_inner(pool, None).await
}

#[cfg(test)]
pub(crate) async fn tick_ci_schedules_at(
    pool: &database::Pool,
    at: time::OffsetDateTime,
) -> Result<CiScheduleTickSummary, database::Error> {
    tick_ci_schedules_inner(pool, Some(at)).await
}

fn truncate_to_utc_minute(at: time::OffsetDateTime) -> time::OffsetDateTime {
    let utc = at.to_offset(time::UtcOffset::UTC);
    utc.replace_second(0)
        .and_then(|value| value.replace_nanosecond(0))
        .unwrap_or_else(|_| unreachable!("0 seconds and 0 nanoseconds are always valid"))
}

async fn tick_ci_schedules_inner(
    pool: &database::Pool,
    explicit_at: Option<time::OffsetDateTime>,
) -> Result<CiScheduleTickSummary, database::Error> {
    let (current_minute, candidates) = pool
        .read(async move |connection| {
            let at = explicit_at.unwrap_or_else(|| connection.now().get());
            let current_minute = truncate_to_utc_minute(at);
            let candidates =
                database::queries::ci_schedules::list_due_candidates(connection, current_minute)
                    .await?;
            Ok((current_minute, candidates))
        })
        .await?;

    let mut summary = CiScheduleTickSummary::default();
    let mut due_schedules = Vec::new();
    for candidate in candidates {
        summary.checked += 1;
        let Ok(parsed_cron) =
            project_config::CronExpression::parse(&candidate.schedule.cron_expression)
        else {
            tracing::warn!(
                schedule_id = *candidate.schedule.id,
                project_id = *candidate.schedule.project_id,
                cron = &*candidate.schedule.cron_expression,
                "skipping CI schedule with invalid stored cron expression"
            );
            summary.skipped_invalid += 1;
            continue;
        };

        let local_now = candidate.local_now;
        let due = parsed_cron.matches(
            local_now.minute(),
            local_now.hour(),
            local_now.day(),
            u8::from(local_now.month()),
            local_now.weekday().number_days_from_sunday(),
        );
        if due {
            due_schedules.push(candidate.schedule);
        }
    }

    if due_schedules.is_empty() {
        return Ok(summary);
    }

    let actor = crate::schedules::SCHEDULED_ACTOR
        .parse::<database::types::GithubActor>()
        .unwrap_or_else(|_| unreachable!("SCHEDULED_ACTOR is a valid GithubActor"));

    for schedule in due_schedules {
        let outcome =
            Box::pin(dispatch_due_schedule(pool, &schedule, current_minute, &actor)).await?;
        record_dispatch_outcome(&mut summary, &schedule, outcome);
    }

    Ok(summary)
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
            return Ok(DispatchOutcome::DisabledProject {
                project_id: project.id,
                project_slug: project.slug,
            });
        }

        let Some(head_sha) =
            database::queries::ci_schedules::find_branch_head(connection, project.id, &ref_name)
                .await?
        else {
            return Ok(DispatchOutcome::NoHeadSha {
                project_id: project.id,
                project_slug: project.slug,
            });
        };

        let claimed =
            database::queries::ci_schedules::mark_fired(connection, schedule_id, current_minute)
                .await?;
        if !claimed {
            return Ok(DispatchOutcome::AlreadyClaimed);
        }

        let input = crate::github::ci_input(
            &project,
            database::queries::ci_runs::RunTrigger::Schedule { base_sha: None },
            ref_name.clone(),
            head_sha,
            actor.clone(),
        );
        let outcome = database::queries::ci_runs::create_run(connection, &input).await?;
        match outcome {
            database::queries::ci_runs::CreateRunOutcome::Created(created) => {
                Ok(DispatchOutcome::Created {
                    project_id: project.id,
                    project_slug: project.slug,
                    run_id: created.run.id,
                    ref_name: created.run.ref_name,
                    head_sha: created.run.head_sha,
                })
            },
            database::queries::ci_runs::CreateRunOutcome::ProjectNotFound
            | database::queries::ci_runs::CreateRunOutcome::ProjectDisabled
            | database::queries::ci_runs::CreateRunOutcome::AppNotInstalled => {
                Ok(DispatchOutcome::ProjectCannotAccept {
                    project_id: project.id,
                    project_slug: project.slug,
                    outcome,
                })
            },
            database::queries::ci_runs::CreateRunOutcome::InvalidTriggerRef
            | database::queries::ci_runs::CreateRunOutcome::InvalidDag => {
                Ok(DispatchOutcome::InvalidRunInput {
                    project_id: project.id,
                    project_slug: project.slug,
                    outcome,
                })
            },
        }
    })
    .await
}

fn record_dispatch_outcome(
    summary: &mut CiScheduleTickSummary,
    schedule: &database::queries::ci_schedules::CiScheduleRow,
    outcome: DispatchOutcome,
) {
    match outcome {
        DispatchOutcome::Created { project_id, project_slug, run_id, ref_name, head_sha } => {
            summary.triggered += 1;
            tracing::info!(
                schedule_id = *schedule.id,
                schedule_name = schedule.name.as_deref().unwrap_or(""),
                project_id = *project_id,
                project = project_slug.as_str(),
                run_id = *run_id,
                ref_name = ref_name.as_str(),
                head_sha = head_sha.as_str(),
                "dispatched scheduled CI run"
            );
        },
        DispatchOutcome::DisabledProject { project_id, project_slug } => {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *project_id,
                project = project_slug.as_str(),
                "skipping due CI schedule for disabled project"
            );
            summary.skipped_disabled += 1;
        },
        DispatchOutcome::NoHeadSha { project_id, project_slug } => {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *project_id,
                project = project_slug.as_str(),
                ref_name = schedule.ref_name.as_str(),
                "skipping due CI schedule without a resolved commit SHA"
            );
            summary.skipped_no_head_sha += 1;
        },
        DispatchOutcome::AlreadyClaimed => {},
        DispatchOutcome::ProjectCannotAccept { project_id, project_slug, outcome } => {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *project_id,
                project = project_slug.as_str(),
                ?outcome,
                "skipping due CI schedule because project cannot accept runs"
            );
            summary.skipped_disabled += 1;
        },
        DispatchOutcome::InvalidRunInput { project_id, project_slug, outcome } => {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *project_id,
                project = project_slug.as_str(),
                ?outcome,
                "skipping due CI schedule due to invalid run input"
            );
            summary.skipped_invalid += 1;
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

    #[derive(Default)]
    struct TxSpanState {
        next_id: u64,
        open: std::collections::BTreeMap<u64, (&'static str, std::time::Instant)>,
        read_txs: usize,
        write_txs: usize,
        max_tx_duration: std::time::Duration,
    }

    struct TxModeVisitor {
        mode: Option<&'static str>,
    }

    impl tracing::field::Visit for TxModeVisitor {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "db.transaction.mode" {
                self.mode = match value {
                    "read" => Some("read"),
                    "write" => Some("write"),
                    _ => None,
                };
            }
        }

        fn record_debug(&mut self, _field: &tracing::field::Field, _value: &dyn std::fmt::Debug) {}
    }

    struct TxSpanSubscriber {
        state: std::sync::Arc<std::sync::Mutex<TxSpanState>>,
    }

    impl tracing::Subscriber for TxSpanSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            let mut state = self.state.lock().unwrap();
            state.next_id += 1;
            let id = state.next_id;
            if span.metadata().name() == "transaction" {
                let mut visitor = TxModeVisitor { mode: None };
                span.record(&mut visitor);
                if let Some(mode) = visitor.mode {
                    state.open.insert(id, (mode, std::time::Instant::now()));
                }
            }
            tracing::span::Id::from_u64(id)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, _event: &tracing::Event<'_>) {}

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}

        fn try_close(&self, id: tracing::span::Id) -> bool {
            let mut state = self.state.lock().unwrap();
            if let Some((mode, started)) = state.open.remove(&id.into_u64()) {
                let elapsed = started.elapsed();
                match mode {
                    "read" => state.read_txs += 1,
                    "write" => state.write_txs += 1,
                    _ => {},
                }
                if elapsed > state.max_tx_duration {
                    state.max_tx_duration = elapsed;
                }
            }
            true
        }
    }

    struct SharedMeter {
        metrics: opentelemetry_sdk::metrics::InMemoryMetricExporter,
        meters: opentelemetry_sdk::metrics::SdkMeterProvider,
    }

    fn shared_meter() -> &'static SharedMeter {
        static METER: std::sync::OnceLock<SharedMeter> = std::sync::OnceLock::new();
        METER.get_or_init(|| {
            let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
            let meters = opentelemetry_sdk::metrics::SdkMeterProvider::builder()
                .with_reader(
                    opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build(),
                )
                .build();
            opentelemetry::global::set_meter_provider(meters.clone());
            SharedMeter { metrics, meters }
        })
    }

    fn snapshot_statement_counts() -> std::collections::BTreeMap<(String, i64), u64> {
        let meter = shared_meter();
        meter.meters.force_flush().unwrap();
        let exported = meter.metrics.get_finished_metrics().unwrap();
        let mut counts = std::collections::BTreeMap::new();
        let Some(last) = exported.last() else {
            return counts;
        };
        let metric = last
            .scope_metrics()
            .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
            .find(|metric| metric.name() == "db.client.operation.duration");
        let Some(metric) = metric else {
            return counts;
        };
        let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
            opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
        ) = metric.data()
        else {
            return counts;
        };
        for point in histogram.data_points() {
            let file = point
                .attributes()
                .find(|kv| kv.key.as_str() == "code.file.path")
                .map(|kv| kv.value.as_str().into_owned());
            let line = point
                .attributes()
                .find(|kv| kv.key.as_str() == "code.line.number")
                .and_then(|kv| match kv.value {
                    opentelemetry::Value::I64(value) => Some(value),
                    _ => None,
                });
            if let (Some(file), Some(line)) = (file, line) {
                *counts.entry((file, line)).or_insert(0) += point.count();
            }
        }
        counts
    }

    struct SpanRecorder {
        state: std::sync::Arc<std::sync::Mutex<TxSpanState>>,
        baseline_counts: std::sync::Mutex<std::collections::BTreeMap<(String, i64), u64>>,
        _guard: tracing::subscriber::DefaultGuard,
    }

    #[derive(Debug, Default)]
    struct TickTelemetry {
        read_txs: usize,
        write_txs: usize,
        total_queries: u64,
        tz_round_trip_queries: u64,
        max_tx_duration: std::time::Duration,
    }

    impl SpanRecorder {
        fn start() -> Self {
            let _ = shared_meter();
            let state = std::sync::Arc::new(std::sync::Mutex::new(TxSpanState::default()));
            let subscriber = TxSpanSubscriber { state: std::sync::Arc::clone(&state) };
            let guard = tracing::subscriber::set_default(subscriber);
            let baseline_counts = std::sync::Mutex::new(snapshot_statement_counts());
            Self { state, baseline_counts, _guard: guard }
        }

        fn reset(&self) {
            let mut state = self.state.lock().unwrap();
            state.read_txs = 0;
            state.write_txs = 0;
            state.max_tx_duration = std::time::Duration::ZERO;
            drop(state);
            *self.baseline_counts.lock().unwrap() = snapshot_statement_counts();
        }

        fn first_changed_site(&self) -> (String, i64) {
            let before = self.baseline_counts.lock().unwrap();
            let after = snapshot_statement_counts();
            for (site, after_count) in after {
                let before_count = before.get(&site).copied().unwrap_or(0);
                if after_count > before_count {
                    return site;
                }
            }
            panic!("expected at least one recorded SQL statement metric");
        }

        fn collect(&self, tz_site: Option<&(String, i64)>) -> TickTelemetry {
            let before = self.baseline_counts.lock().unwrap();
            let after = snapshot_statement_counts();
            let mut total_queries = 0_u64;
            let mut tz_round_trip_queries = 0_u64;
            for (site, after_count) in after {
                let before_count = before.get(&site).copied().unwrap_or(0);
                let delta = after_count.saturating_sub(before_count);
                total_queries += delta;
                if tz_site.is_some_and(|target| target == &site) {
                    tz_round_trip_queries += delta;
                }
            }
            let state = self.state.lock().unwrap();
            TickTelemetry {
                read_txs: state.read_txs,
                write_txs: state.write_txs,
                total_queries,
                tz_round_trip_queries,
                max_tx_duration: state.max_tx_duration,
            }
        }
    }

    async fn probe_tz_query_site(
        pool: &database::Pool,
        recorder: &SpanRecorder,
        at: time::OffsetDateTime,
    ) -> (String, i64) {
        let tz = "America/New_York".parse::<database::types::IanaTimeZone>().unwrap();
        recorder.reset();
        let _ = pool
            .read(async move |connection| {
                database::queries::ci_schedules::local_timestamp_in_time_zone(connection, at, &tz)
                    .await
            })
            .await
            .unwrap();
        let site = recorder.first_changed_site();
        recorder.reset();
        site
    }

    #[tokio::test]
    async fn idle_tick_runs_one_read_only_query_and_zero_write_transactions() {
        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        let recorder = SpanRecorder::start();

        let idle_at = time::OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
            time::Time::from_hms(6, 15, 0).unwrap(),
        );
        let tz_site = database::within(database::Budget::of(16), async {
            let project = insert_project(&pool, "cron-idle", 9201, true).await;
            let cfg = sample_config(
                "cron-idle",
                r#"
[[triggers.schedules]]
name = "ny-midnight"
cron = "0 0 * * *"
time_zone = "America/New_York"

[[triggers.schedules]]
name = "tokyo-noon"
cron = "0 12 * * *"
time_zone = "Asia/Tokyo"

[[triggers.schedules]]
name = "berlin-dawn"
cron = "0 5 * * *"
time_zone = "Europe/Berlin"
"#,
            );
            assert!(matches!(
                crate::projects::sync_config(&pool, project.slug.clone(), &cfg).await.unwrap(),
                crate::projects::SyncProjectConfigOutcome::Synced { .. }
            ));
            probe_tz_query_site(&pool, &recorder, idle_at).await
        })
        .await;

        let summary = database::within(database::Budget::of(1), async {
            crate::ci_schedules::tick_ci_schedules_at(&pool, idle_at).await.unwrap()
        })
        .await;
        let telemetry = recorder.collect(Some(&tz_site));

        assert_eq!(summary.checked, 3);
        assert_eq!(summary.triggered, 0);
        assert_eq!(summary.skipped_disabled, 0);
        assert_eq!(summary.skipped_no_head_sha, 0);
        assert_eq!(summary.skipped_invalid, 0);
        assert_eq!(telemetry.read_txs, 1);
        assert_eq!(telemetry.write_txs, 0);
        assert_eq!(telemetry.total_queries, 1);
        assert_eq!(telemetry.tz_round_trip_queries, 0);
    }

    #[tokio::test]
    async fn concurrent_conflict_or_error_on_one_schedule_does_not_roll_back_other_schedules() {
        let test_db = database::testing::test_database().await;
        let pool = test_pool(&test_db);
        let recorder = SpanRecorder::start();

        let (client, connection) =
            tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);

        Box::pin(database::within(database::Budget::of(64), async {
            let proj_a = insert_project(&pool, "iso-alpha", 9301, true).await;
            let proj_b = insert_project(&pool, "iso-beta", 9302, true).await;
            let proj_c = insert_project(&pool, "iso-gamma", 9303, true).await;

            let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
            for project in [&proj_a, &proj_b, &proj_c] {
                seed_branch_head(&pool, &client, project.id, "refs/heads/main", sha).await;
                let cfg = sample_config(
                    project.slug.as_str(),
                    r#"
[[triggers.schedules]]
name = "hourly"
cron = "0 * * * *"
time_zone = "America/Chicago"
"#,
                );
                assert!(matches!(
                    crate::projects::sync_config(&pool, project.slug.clone(), &cfg).await.unwrap(),
                    crate::projects::SyncProjectConfigOutcome::Synced { .. }
                ));
            }

            client
                .batch_execute(&format!(
                    "CREATE SEQUENCE test_iso_b_attempts START 1;
                     CREATE FUNCTION test_fail_iso_b_once() RETURNS TRIGGER LANGUAGE plpgsql AS $$
                     BEGIN
                       IF NEW.project_id = {} AND NEW.trigger_event = 'schedule' THEN
                         IF nextval('test_iso_b_attempts') = 1 THEN
                           RAISE EXCEPTION 'simulated serialization conflict'
                             USING ERRCODE = '40001';
                         END IF;
                       END IF;
                       RETURN NEW;
                     END
                     $$;
                     CREATE TRIGGER test_fail_iso_b_once_trg
                       BEFORE INSERT ON runs
                       FOR EACH ROW EXECUTE FUNCTION test_fail_iso_b_once();",
                    *proj_b.id,
                ))
                .await
                .unwrap();

            let first_minute = time::OffsetDateTime::new_utc(
                time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
                time::Time::from_hms(7, 0, 0).unwrap(),
            );
            recorder.reset();
            let first_summary =
                crate::ci_schedules::tick_ci_schedules_at(&pool, first_minute).await.unwrap();
            let first_telemetry = recorder.collect(None);

            assert_eq!(first_summary.checked, 3);
            assert_eq!(first_summary.triggered, 3);
            assert_eq!(first_telemetry.read_txs, 1);
            assert_eq!(first_telemetry.write_txs, 4);

            for project in [&proj_a, &proj_b, &proj_c] {
                let page = crate::ci_runs::list_runs(
                    &pool,
                    database::queries::ci_runs::RunListFilters {
                        project_id: Some(project.id),
                        trigger_event: Some(database::types::RunTriggerEvent::Schedule),
                        ..database::queries::ci_runs::RunListFilters::default()
                    },
                    None,
                    std::num::NonZeroU16::new(10).unwrap(),
                )
                .await
                .unwrap();
                assert_eq!(page.rows().len(), 1);
            }

            client
                .batch_execute(&format!(
                    "CREATE OR REPLACE FUNCTION test_fail_iso_b_once()
                     RETURNS TRIGGER LANGUAGE plpgsql AS $$
                     BEGIN
                       IF NEW.project_id = {} AND NEW.trigger_event = 'schedule' THEN
                         RAISE EXCEPTION 'hard error on project b' USING ERRCODE = 'P0001';
                       END IF;
                       RETURN NEW;
                     END
                     $$;",
                    *proj_b.id,
                ))
                .await
                .unwrap();

            let second_minute = time::OffsetDateTime::new_utc(
                time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
                time::Time::from_hms(8, 0, 0).unwrap(),
            );
            let err = crate::ci_schedules::tick_ci_schedules_at(&pool, second_minute).await;
            assert!(err.is_err());

            let alpha_runs = crate::ci_runs::list_runs(
                &pool,
                database::queries::ci_runs::RunListFilters {
                    project_id: Some(proj_a.id),
                    trigger_event: Some(database::types::RunTriggerEvent::Schedule),
                    ..database::queries::ci_runs::RunListFilters::default()
                },
                None,
                std::num::NonZeroU16::new(10).unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(alpha_runs.rows().len(), 2);

            let beta_runs = crate::ci_runs::list_runs(
                &pool,
                database::queries::ci_runs::RunListFilters {
                    project_id: Some(proj_b.id),
                    trigger_event: Some(database::types::RunTriggerEvent::Schedule),
                    ..database::queries::ci_runs::RunListFilters::default()
                },
                None,
                std::num::NonZeroU16::new(10).unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(beta_runs.rows().len(), 1);
        }))
        .await;
    }

    async fn baseline_single_tx_tick_at(
        pool: &database::Pool,
        at: time::OffsetDateTime,
    ) -> Result<crate::ci_schedules::CiScheduleTickSummary, database::Error> {
        let current_minute = crate::ci_schedules::truncate_to_utc_minute(at);
        pool.write(async move |connection| {
            let candidates =
                database::queries::ci_schedules::list_due_candidates(connection, current_minute)
                    .await?;
            let mut summary = crate::ci_schedules::CiScheduleTickSummary::default();
            let actor =
                crate::schedules::SCHEDULED_ACTOR.parse::<database::types::GithubActor>().unwrap();
            let mut local_by_tz: std::collections::BTreeMap<String, time::PrimitiveDateTime> =
                std::collections::BTreeMap::new();

            for candidate in candidates {
                let schedule = candidate.schedule;
                summary.checked += 1;
                let parsed_cron =
                    project_config::CronExpression::parse(&schedule.cron_expression).unwrap();
                let local_now = if let Some(&cached) = local_by_tz.get(schedule.time_zone.as_str())
                {
                    cached
                } else {
                    let resolved = database::queries::ci_schedules::local_timestamp_in_time_zone(
                        connection,
                        current_minute,
                        &schedule.time_zone,
                    )
                    .await?;
                    local_by_tz.insert(schedule.time_zone.as_str().to_owned(), resolved);
                    resolved
                };
                let due = parsed_cron.matches(
                    local_now.minute(),
                    local_now.hour(),
                    local_now.day(),
                    u8::from(local_now.month()),
                    local_now.weekday().number_days_from_sunday(),
                );
                if !due {
                    continue;
                }
                let project =
                    database::queries::ci_projects::get_project(connection, schedule.project_id)
                        .await?;
                if !project.enabled {
                    summary.skipped_disabled += 1;
                    continue;
                }
                let Some(head_sha) = database::queries::ci_schedules::find_branch_head(
                    connection,
                    project.id,
                    &schedule.ref_name,
                )
                .await?
                else {
                    summary.skipped_no_head_sha += 1;
                    continue;
                };
                let claimed = database::queries::ci_schedules::mark_fired(
                    connection,
                    schedule.id,
                    current_minute,
                )
                .await?;
                if !claimed {
                    continue;
                }
                let input = crate::github::ci_input(
                    &project,
                    database::queries::ci_runs::RunTrigger::Schedule { base_sha: None },
                    schedule.ref_name,
                    head_sha,
                    actor.clone(),
                );
                let outcome = database::queries::ci_runs::create_run(connection, &input).await?;
                if matches!(outcome, database::queries::ci_runs::CreateRunOutcome::Created(_)) {
                    summary.triggered += 1;
                }
            }
            Ok(summary)
        })
        .await
    }

    async fn seed_50_schedules_across_10_time_zones(
        pool: &database::Pool,
        client: &tokio_postgres::Client,
    ) {
        let time_zones = [
            "America/New_York",
            "America/Chicago",
            "America/Denver",
            "America/Los_Angeles",
            "Europe/London",
            "Europe/Berlin",
            "Europe/Paris",
            "Asia/Tokyo",
            "Asia/Singapore",
            "Australia/Sydney",
        ];
        let sha = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        for (tz_idx, time_zone) in time_zones.iter().enumerate() {
            let slug = format!("bench-tz-{tz_idx}");
            let repo_id = 9400 + i64::try_from(tz_idx).unwrap();
            let project = insert_project(pool, &slug, repo_id, true).await;
            let mut schedules_toml = String::new();
            for sched_idx in 0..5_usize {
                let branch = format!("branch-{sched_idx}");
                let ref_name = format!("refs/heads/{branch}");
                seed_branch_head(pool, client, project.id, &ref_name, sha).await;
                std::fmt::Write::write_fmt(
                    &mut schedules_toml,
                    format_args!(
                        "\n[[triggers.schedules]]\nname = \"sched-{sched_idx}\"\n\
                         cron = \"0 * * * *\"\nbranch = \"{branch}\"\n\
                         time_zone = \"{time_zone}\"\n"
                    ),
                )
                .unwrap();
            }
            let cfg = sample_config(&slug, &schedules_toml);
            assert!(matches!(
                crate::projects::sync_config(pool, project.slug.clone(), &cfg).await.unwrap(),
                crate::projects::SyncProjectConfigOutcome::Synced { .. }
            ));
        }
    }

    #[tokio::test]
    async fn benchmark_50_due_schedules_across_10_time_zones() {
        let recorder = SpanRecorder::start();
        let tick_at = time::OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
            time::Time::from_hms(12, 0, 0).unwrap(),
        );

        let baseline_db = database::testing::test_database().await;
        let baseline_pool = test_pool(&baseline_db);
        let (baseline_client, baseline_conn) =
            tokio_postgres::connect(baseline_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(baseline_conn);

        let (baseline_summary, baseline_telemetry, baseline_wall) =
            Box::pin(database::within(database::Budget::of(512), async {
                seed_50_schedules_across_10_time_zones(&baseline_pool, &baseline_client).await;
                let tz_site = probe_tz_query_site(&baseline_pool, &recorder, tick_at).await;
                let started = std::time::Instant::now();
                let summary = baseline_single_tx_tick_at(&baseline_pool, tick_at).await.unwrap();
                let wall = started.elapsed();
                let telemetry = recorder.collect(Some(&tz_site));
                (summary, telemetry, wall)
            }))
            .await;

        let post_db = database::testing::test_database().await;
        let post_pool = test_pool(&post_db);
        let (post_client, post_conn) =
            tokio_postgres::connect(post_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(post_conn);

        let (post_summary, post_telemetry, post_wall) =
            Box::pin(database::within(database::Budget::of(512), async {
                seed_50_schedules_across_10_time_zones(&post_pool, &post_client).await;
                let tz_site = probe_tz_query_site(&post_pool, &recorder, tick_at).await;
                let started = std::time::Instant::now();
                let summary =
                    crate::ci_schedules::tick_ci_schedules_at(&post_pool, tick_at).await.unwrap();
                let wall = started.elapsed();
                let telemetry = recorder.collect(Some(&tz_site));
                (summary, telemetry, wall)
            }))
            .await;

        let queries_per_write_tx =
            (post_telemetry.total_queries - 1) / u64::try_from(post_telemetry.write_txs).unwrap();
        tracing::info!(
            baseline_read_txs = baseline_telemetry.read_txs,
            baseline_write_txs = baseline_telemetry.write_txs,
            baseline_total_queries = baseline_telemetry.total_queries,
            baseline_tz_queries = baseline_telemetry.tz_round_trip_queries,
            baseline_max_tx_ms = baseline_telemetry.max_tx_duration.as_secs_f64() * 1000.0,
            baseline_wall_ms = baseline_wall.as_secs_f64() * 1000.0,
            post_read_txs = post_telemetry.read_txs,
            post_write_txs = post_telemetry.write_txs,
            post_total_queries = post_telemetry.total_queries,
            post_tz_queries = post_telemetry.tz_round_trip_queries,
            queries_per_write_tx,
            post_max_tx_ms = post_telemetry.max_tx_duration.as_secs_f64() * 1000.0,
            post_wall_ms = post_wall.as_secs_f64() * 1000.0,
            "ci_schedules 50x10tz benchmark"
        );

        assert_eq!(baseline_summary.checked, 50);
        assert_eq!(baseline_summary.triggered, 50);
        assert_eq!(post_summary.checked, 50);
        assert_eq!(post_summary.triggered, 50);

        assert_eq!(baseline_telemetry.write_txs, 1);
        assert_eq!(baseline_telemetry.tz_round_trip_queries, 10);

        assert_eq!(post_telemetry.read_txs, 1);
        assert_eq!(post_telemetry.write_txs, 50);
        assert_eq!(post_telemetry.tz_round_trip_queries, 0);
        assert_eq!(post_telemetry.total_queries, baseline_telemetry.total_queries - 10);
        assert!(queries_per_write_tx < baseline_telemetry.total_queries);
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
}
