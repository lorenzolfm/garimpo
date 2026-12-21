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
}
