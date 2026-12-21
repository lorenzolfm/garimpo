#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiScheduleReadiness {
    Ready,
    ProjectDisabled,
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

async fn resolve_next_run_at(
    connection: &mut database::ReadConnection<'_>,
    cron_expression: &str,
    time_zone: &database::types::IanaTimeZone,
    current_minute: time::OffsetDateTime,
    local_by_tz: &mut std::collections::BTreeMap<String, time::PrimitiveDateTime>,
) -> Result<Option<time::OffsetDateTime>, database::Error> {
    const DST_FALLBACK_ATTEMPTS_MAX: usize = 3;
    let Ok(parsed) = project_config::CronExpression::parse(cron_expression) else {
        return Ok(None);
    };
    let local_now = if time_zone.as_str() == "UTC" {
        time::PrimitiveDateTime::new(current_minute.date(), current_minute.time())
    } else if let Some(&cached) = local_by_tz.get(time_zone.as_str()) {
        cached
    } else {
        let resolved = database::queries::ci_schedules::local_timestamp_in_time_zone(
            connection,
            current_minute,
            time_zone,
        )
        .await?;
        local_by_tz.insert(time_zone.as_str().to_owned(), resolved);
        resolved
    };

    let mut cursor = project_config::CronDateTime {
        year: local_now.year(),
        month: u8::from(local_now.month()),
        day: local_now.day(),
        hour: local_now.hour(),
        minute: local_now.minute(),
    };

    for _ in 0..DST_FALLBACK_ATTEMPTS_MAX {
        let Some(next_local) = parsed.next_after(cursor) else {
            return Ok(None);
        };
        let Ok(month) = time::Month::try_from(next_local.month) else {
            return Ok(None);
        };
        let Ok(date) = time::Date::from_calendar_date(next_local.year, month, next_local.day)
        else {
            return Ok(None);
        };
        if time_zone.as_str() == "UTC" {
            let Ok(clock) = time::Time::from_hms(next_local.hour, next_local.minute, 0) else {
                return Ok(None);
            };
            return Ok(Some(time::PrimitiveDateTime::new(date, clock).assume_utc()));
        }
        let minute_of_day = i16::from(next_local.hour) * 60 + i16::from(next_local.minute);
        let start_minute = database::types::MinuteOfDay::new(minute_of_day)
            .unwrap_or_else(|_| unreachable!("hour 0..=23 and minute 0..=59 fit in MinuteOfDay"));
        let mut resolved = database::queries::schedules::schedule_starts_for_dates(
            connection,
            &[date],
            start_minute,
            time_zone,
        )
        .await?;
        let Some(candidate) = resolved.pop() else {
            return Ok(None);
        };
        if candidate > current_minute {
            return Ok(Some(candidate));
        }
        cursor = next_local;
    }

    Ok(None)
}

pub(crate) async fn list_ci_schedules_at_in_tx(
    connection: &mut database::ReadConnection<'_>,
    project_public_id: Option<database::types::Uuidv7>,
    at: time::OffsetDateTime,
) -> Result<ListCiSchedulesOutcome, database::Error> {
    let mut projects_by_id: std::collections::BTreeMap<
        database::types::ProjectId,
        database::queries::ci_schedules::CiScheduleProjectRow,
    > = std::collections::BTreeMap::new();

    let rows = if let Some(public_id) = project_public_id {
        let Some(project) =
            database::queries::projects::get_by_public_id(connection, public_id).await?
        else {
            return Ok(ListCiSchedulesOutcome::ProjectNotFound);
        };
        let project_id = project.id;
        projects_by_id.insert(
            project_id,
            database::queries::ci_schedules::CiScheduleProjectRow {
                id: project.id,
                public_id: project.public_id,
                slug: project.slug,
                enabled: project.enabled,
            },
        );
        database::queries::ci_schedules::list_for_project(connection, project_id).await?
    } else {
        let rows = database::queries::ci_schedules::list_all(connection).await?;
        let project_ids: Vec<database::types::ProjectId> = rows
            .iter()
            .map(|row| row.project_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for project in
            database::queries::ci_schedules::list_projects_by_ids(connection, &project_ids).await?
        {
            projects_by_id.insert(project.id, project);
        }
        rows
    };

    let current_minute = truncate_to_utc_minute(at);
    let mut local_by_tz: std::collections::BTreeMap<String, time::PrimitiveDateTime> =
        std::collections::BTreeMap::new();
    let mut head_cache: std::collections::BTreeMap<(database::types::ProjectId, String), bool> =
        std::collections::BTreeMap::new();

    let mut views = Vec::with_capacity(rows.len());
    for schedule in rows {
        let Some(project) = projects_by_id.get(&schedule.project_id) else {
            unreachable!("ci_schedules.project_id references an existing project");
        };
        let readiness = if project.enabled {
            let key = (project.id, schedule.ref_name.as_str().to_owned());
            let has_head = if let Some(&cached) = head_cache.get(&key) {
                cached
            } else {
                let found = database::queries::ci_schedules::find_branch_head(
                    connection,
                    project.id,
                    &schedule.ref_name,
                )
                .await?
                .is_some();
                head_cache.insert(key, found);
                found
            };
            if has_head {
                CiScheduleReadiness::Ready
            } else {
                CiScheduleReadiness::MissingBranchHead
            }
        } else {
            CiScheduleReadiness::ProjectDisabled
        };
        let next_run_at = resolve_next_run_at(
            connection,
            &schedule.cron_expression,
            &schedule.time_zone,
            current_minute,
            &mut local_by_tz,
        )
        .await?;
        views.push(CiScheduleView {
            schedule,
            project_public_id: project.public_id,
            project_slug: project.slug.clone(),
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

pub async fn tick_ci_schedules(
    pool: &database::Pool,
) -> Result<CiScheduleTickSummary, database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        tick_ci_schedules_at_in_tx(connection, now).await
    })
    .await
}

fn truncate_to_utc_minute(at: time::OffsetDateTime) -> time::OffsetDateTime {
    let utc = at.to_offset(time::UtcOffset::UTC);
    utc.replace_second(0)
        .and_then(|value| value.replace_nanosecond(0))
        .unwrap_or_else(|_| unreachable!("0 seconds and 0 nanoseconds are always valid"))
}

pub(crate) async fn tick_ci_schedules_at_in_tx(
    connection: &mut database::WriteConnection<'_>,
    at: time::OffsetDateTime,
) -> Result<CiScheduleTickSummary, database::Error> {
    let current_minute = truncate_to_utc_minute(at);
    let candidates =
        database::queries::ci_schedules::list_due_candidates(connection, current_minute).await?;
    let mut summary = CiScheduleTickSummary::default();
    let actor = crate::schedules::SCHEDULED_ACTOR
        .parse::<database::types::GithubActor>()
        .unwrap_or_else(|_| unreachable!("SCHEDULED_ACTOR is a valid GithubActor"));
    let utc_local = time::PrimitiveDateTime::new(current_minute.date(), current_minute.time());
    let mut local_by_tz: std::collections::BTreeMap<String, time::PrimitiveDateTime> =
        std::collections::BTreeMap::new();

    for schedule in candidates {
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

        let local_now = if schedule.time_zone.as_str() == "UTC" {
            utc_local
        } else if let Some(&cached) = local_by_tz.get(schedule.time_zone.as_str()) {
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
            database::queries::ci_projects::get_project(connection, schedule.project_id).await?;
        if !project.enabled {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *project.id,
                project = project.slug.as_str(),
                "skipping due CI schedule for disabled project"
            );
            summary.skipped_disabled += 1;
            continue;
        }

        let ref_name = schedule.ref_name;
        let Some(head_sha) =
            database::queries::ci_schedules::find_branch_head(connection, project.id, &ref_name)
                .await?
        else {
            tracing::warn!(
                schedule_id = *schedule.id,
                project_id = *project.id,
                project = project.slug.as_str(),
                ref_name = ref_name.as_str(),
                "skipping due CI schedule without a resolved commit SHA"
            );
            summary.skipped_no_head_sha += 1;
            continue;
        };

        let claimed =
            database::queries::ci_schedules::mark_fired(connection, schedule.id, current_minute)
                .await?;
        if !claimed {
            continue;
        }

        let input = crate::github::ci_input(
            &project,
            database::queries::ci_runs::RunTrigger::Schedule { base_sha: None },
            ref_name,
            head_sha,
            actor.clone(),
        );
        let outcome = database::queries::ci_runs::create_run(connection, &input).await?;
        match outcome {
            database::queries::ci_runs::CreateRunOutcome::Created(created) => {
                summary.triggered += 1;
                tracing::info!(
                    schedule_id = *schedule.id,
                    schedule_name = schedule.name.as_deref().unwrap_or(""),
                    project_id = *project.id,
                    project = project.slug.as_str(),
                    run_id = *created.run.id,
                    ref_name = created.run.ref_name.as_str(),
                    head_sha = created.run.head_sha.as_str(),
                    "dispatched scheduled CI run"
                );
            },
            database::queries::ci_runs::CreateRunOutcome::ProjectNotFound
            | database::queries::ci_runs::CreateRunOutcome::ProjectDisabled
            | database::queries::ci_runs::CreateRunOutcome::AppNotInstalled => {
                tracing::warn!(
                    schedule_id = *schedule.id,
                    project_id = *project.id,
                    project = project.slug.as_str(),
                    ?outcome,
                    "skipping due CI schedule because project cannot accept runs"
                );
                summary.skipped_disabled += 1;
            },
            database::queries::ci_runs::CreateRunOutcome::InvalidTriggerRef
            | database::queries::ci_runs::CreateRunOutcome::InvalidDag => {
                tracing::warn!(
                    schedule_id = *schedule.id,
                    project_id = *project.id,
                    project = project.slug.as_str(),
                    ?outcome,
                    "skipping due CI schedule due to invalid run input"
                );
                summary.skipped_invalid += 1;
            },
        }
    }

    Ok(summary)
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
            let first_tick = pool
                .write(async move |connection| {
                    crate::ci_schedules::tick_ci_schedules_at_in_tx(connection, monday_0600_utc)
                        .await
                })
                .await
                .unwrap();
            assert_eq!(first_tick.triggered, 2);
            assert_eq!(first_tick.skipped_disabled, 1);
            assert_eq!(first_tick.skipped_no_head_sha, 1);

            let same_minute_second_tick = time::OffsetDateTime::new_utc(
                time::Date::from_calendar_date(2026, time::Month::December, 21).unwrap(),
                time::Time::from_hms(6, 0, 49).unwrap(),
            );
            let second_tick = pool
                .write(async move |connection| {
                    crate::ci_schedules::tick_ci_schedules_at_in_tx(
                        connection,
                        same_minute_second_tick,
                    )
                    .await
                })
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

            let main_sha = "3333333333333333333333333333333333333333";
            let (client, connection) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);
            seed_branch_head(&pool, &client, active.id, "refs/heads/main", main_sha).await;
            seed_branch_head(&pool, &client, disabled.id, "refs/heads/main", main_sha).await;
            let disabled = insert_project(&pool, "cron-list-disabled", 9202, false).await;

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

            for (slug, cfg) in [
                (&active.slug, &active_cfg),
                (&disabled.slug, &disabled_cfg),
                (&headless.slug, &headless_cfg),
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
            assert_eq!(views.len(), 4);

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
}
