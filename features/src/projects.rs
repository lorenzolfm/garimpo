pub const CONFIG_BYTES_MAX: usize = project_config::CONFIG_BYTES_MAX;

const _: () = assert!(CONFIG_BYTES_MAX == database::types::CONFIG_TOML_BYTES_MAX);
#[expect(clippy::as_conversions, reason = "a u16 to a usize, which widens, as `From` isn't const")]
const _: () = assert!(
    project_config::TARGETS_MAX == database::queries::projects::TARGETS_PER_PROJECT_MAX as usize
);
#[expect(clippy::as_conversions, reason = "a u16 to a usize, which widens, as `From` isn't const")]
const _: () = assert!(
    project_config::TRIGGER_SCHEDULES_MAX
        == database::queries::ci_schedules::CI_SCHEDULES_PER_PROJECT_MAX as usize
);

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetProjectOutcome {
    Found {
        project: Box<database::queries::projects::ProjectRow>,
        targets: Vec<database::queries::projects::TargetRow>,
        admissibility: std::collections::BTreeMap<
            database::types::TargetId,
            crate::batch::BatchTargetAdmissibility,
        >,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpsertProjectOutcome {
    Upserted(Box<database::queries::projects::ProjectRow>),
    ManagedInGit,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetProjectEnabledOutcome {
    Updated(Box<database::queries::projects::ProjectRow>),
    NotFound,
    ManagedInGit,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetTargetEnabledOutcome {
    Updated {
        project_public_id: database::types::Uuidv7,
        target: database::queries::projects::TargetRow,
    },
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListProjectsPage {
    pub projects: Vec<ProjectWithTargets>,
    pub next_after: Option<i64>,
}

#[must_use]
#[derive(Debug)]
pub enum SyncProjectConfigOutcome {
    Synced {
        project: Box<database::queries::projects::ProjectRow>,
        targets: Vec<database::queries::projects::TargetRow>,
    },
    NotFound,
    InvalidConfig(String),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncRepoConfigOutcome {
    Synced { targets: usize, installation_updated: bool },
    NotFound { installation_updated: bool },
    ProjectNotFound,
    ProjectDisabled { installation_updated: bool },
    InvalidConfig { reason: String, installation_updated: bool },
}

#[must_use]
#[derive(Debug)]
pub enum ApplyPreparedConfigOutcome {
    Applied {
        project: Box<database::queries::projects::ProjectRow>,
        targets: Vec<database::queries::projects::TargetRow>,
    },
    InvalidConfig(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedTarget {
    name: database::types::TargetName,
    kind: database::types::BatchKind,
    image: Option<database::types::NonEmptyText>,
    cpu_millicores: database::types::PositiveInteger,
    memory_mib: database::types::PositiveInteger,
    default_duration_seconds: database::types::PositiveInteger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedCiSchedule {
    name: Option<database::types::NonEmptyText>,
    cron_expression: database::types::NonEmptyText,
    ref_name: database::types::GitRefName,
    time_zone: database::types::IanaTimeZone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedProjectConfig {
    slug: String,
    config_toml: database::types::ConfigToml,
    targets: Vec<PreparedTarget>,
    ci_schedules: Vec<PreparedCiSchedule>,
}

impl PreparedProjectConfig {
    #[must_use]
    pub const fn config_toml(&self) -> &database::types::ConfigToml {
        &self.config_toml
    }
}

fn prepare_config_sync(raw_toml: &str) -> Result<PreparedProjectConfig, String> {
    let parsed = project_config::parse(raw_toml).map_err(|error| error.to_string())?;
    let config_toml = database::types::ConfigToml::try_from(raw_toml.to_owned())
        .map_err(|error| error.to_string())?;
    let total_targets = parsed.fuzz_targets().len() + parsed.mutation_targets().len();
    assert!(total_targets >= 1 || !parsed.triggers().schedules().is_empty());
    assert!(total_targets <= usize::from(database::queries::projects::TARGETS_PER_PROJECT_MAX));

    let mut targets = Vec::with_capacity(total_targets);
    for fuzz in parsed.fuzz_targets() {
        let name = database::types::TargetName::try_from(fuzz.name().to_owned())
            .map_err(|error| error.to_string())?;
        let image = Some(
            database::types::NonEmptyText::try_from(fuzz.image().to_owned())
                .map_err(|error| error.to_string())?,
        );
        let cpu = i32::try_from(fuzz.cpu_millicores())
            .ok()
            .and_then(|value| database::types::PositiveInteger::try_from(value).ok());
        let mem = i32::try_from(fuzz.memory_mib())
            .ok()
            .and_then(|value| database::types::PositiveInteger::try_from(value).ok());
        let duration = i32::try_from(fuzz.default_duration_seconds())
            .ok()
            .and_then(|value| database::types::PositiveInteger::try_from(value).ok());
        let (Some(cpu_millicores), Some(memory_mib), Some(default_duration_seconds)) =
            (cpu, mem, duration)
        else {
            return Err("fuzz target resource limits out of integer range".to_owned());
        };
        targets.push(PreparedTarget {
            name,
            kind: database::types::BatchKind::Fuzz,
            image,
            cpu_millicores,
            memory_mib,
            default_duration_seconds,
        });
    }

    for mutation in parsed.mutation_targets() {
        let name = database::types::TargetName::try_from(mutation.name().to_owned())
            .map_err(|error| error.to_string())?;
        let image = Some(
            database::types::NonEmptyText::try_from(mutation.image().to_owned())
                .map_err(|error| error.to_string())?,
        );
        let cpu = i32::try_from(mutation.cpu_millicores())
            .ok()
            .and_then(|value| database::types::PositiveInteger::try_from(value).ok());
        let mem = i32::try_from(mutation.memory_mib())
            .ok()
            .and_then(|value| database::types::PositiveInteger::try_from(value).ok());
        let duration = i32::try_from(mutation.default_duration_seconds())
            .ok()
            .and_then(|value| database::types::PositiveInteger::try_from(value).ok());
        let (Some(cpu_millicores), Some(memory_mib), Some(default_duration_seconds)) =
            (cpu, mem, duration)
        else {
            return Err("mutation target resource limits out of integer range".to_owned());
        };
        targets.push(PreparedTarget {
            name,
            kind: database::types::BatchKind::Mutation,
            image,
            cpu_millicores,
            memory_mib,
            default_duration_seconds,
        });
    }

    let mut ci_schedules = Vec::with_capacity(parsed.triggers().schedules().len());
    for (index, schedule) in parsed.triggers().schedules().iter().enumerate() {
        let name = match schedule.name() {
            Some(raw_name) => Some(
                database::types::NonEmptyText::try_from(raw_name.to_owned())
                    .map_err(|error| error.to_string())?,
            ),
            None => None,
        };
        let cron_expression = database::types::NonEmptyText::try_from(schedule.cron().to_owned())
            .map_err(|error| error.to_string())?;
        let resolved_branch =
            schedule.branch().unwrap_or_else(|| parsed.project().default_branch());
        let ref_name =
            database::types::GitRefName::try_from(format!("refs/heads/{resolved_branch}"))
                .map_err(|error| {
                    format!("triggers.schedules[{index}].branch {resolved_branch:?}: {error}")
                })?;
        let time_zone = database::types::IanaTimeZone::try_from(schedule.time_zone().to_owned())
            .map_err(|error| error.to_string())?;
        ci_schedules.push(PreparedCiSchedule { name, cron_expression, ref_name, time_zone });
    }

    assert_eq!(targets.len(), total_targets);
    assert_eq!(ci_schedules.len(), parsed.triggers().schedules().len());
    Ok(PreparedProjectConfig {
        slug: parsed.project().slug().to_owned(),
        config_toml,
        targets,
        ci_schedules,
    })
}

pub fn prepare_config_for_slug(
    slug: &database::types::ProjectSlug,
    raw_toml: &str,
) -> Result<PreparedProjectConfig, String> {
    let prepared = prepare_config_sync(raw_toml)?;
    if prepared.slug != **slug {
        return Err(format!(
            "config project.slug '{}' does not match target project slug '{}'",
            prepared.slug, &**slug,
        ));
    }
    Ok(prepared)
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ValidatePreparedConfigOutcome {
    Valid,
    Invalid(String),
}

pub async fn validate_prepared_config_in_tx(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    prepared: &PreparedProjectConfig,
) -> Result<ValidatePreparedConfigOutcome, database::Error> {
    if let Some(reason) = validate_schedule_time_zones(connection, &prepared.ci_schedules).await? {
        return Ok(ValidatePreparedConfigOutcome::Invalid(reason));
    }
    let targets: Vec<crate::batch::BatchTargetResources<'_>> = prepared
        .targets
        .iter()
        .map(|target| crate::batch::BatchTargetResources {
            name: target.name.as_str(),
            kind: target.kind,
            resources: crate::batch::BatchResourceRequest {
                cpu_millicores: target.cpu_millicores,
                memory_mib: target.memory_mib,
            },
        })
        .collect();
    match crate::batch::check_config_targets_fit_batch_lanes(connection, project_id, &targets)
        .await?
    {
        Some(reason) => Ok(ValidatePreparedConfigOutcome::Invalid(reason)),
        None => Ok(ValidatePreparedConfigOutcome::Valid),
    }
}

pub async fn apply_prepared_config_in_tx(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    prepared: &PreparedProjectConfig,
) -> Result<ApplyPreparedConfigOutcome, database::Error> {
    if let ValidatePreparedConfigOutcome::Invalid(reason) =
        validate_prepared_config_in_tx(connection, project_id, prepared).await?
    {
        return Ok(ApplyPreparedConfigOutcome::InvalidConfig(reason));
    }
    let (project, targets) = write_synced_config(connection, project_id, prepared).await?;
    Ok(ApplyPreparedConfigOutcome::Applied { project: Box::new(project), targets })
}

async fn validate_schedule_time_zones(
    connection: &mut database::ReadConnection<'_>,
    schedules: &[PreparedCiSchedule],
) -> Result<Option<String>, database::Error> {
    for (index, schedule) in schedules.iter().enumerate() {
        if !database::queries::schedules::is_valid_time_zone(connection, &schedule.time_zone)
            .await?
        {
            return Ok(Some(format!(
                "triggers.schedules[{index}].time_zone {:?} is not a recognized IANA time zone",
                schedule.time_zone.as_str(),
            )));
        }
    }
    Ok(None)
}

pub async fn enqueue_unsynced_config_syncs(
    pool: &database::Pool,
) -> Result<usize, database::Error> {
    pool.write(async move |connection| {
        let page =
            database::queries::projects::list_projects_needing_config_sync(connection).await?;
        let scanned = page.rows().len();
        if page.more_after().is_some() {
            tracing::warn!(
                limit = database::queries::projects::CONFIG_SYNC_SCAN_MAX.get(),
                "more projects need a config sync than one scan batch; deferring remaining projects"
            );
        }
        let mut enqueued: usize = 0;
        for &project_id in page.rows() {
            if crate::github::enqueue_project_config_sync_if_absent(connection, project_id).await? {
                enqueued += 1;
            }
        }
        assert!(enqueued <= scanned);
        Ok(enqueued)
    })
    .await
}

async fn write_synced_config(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    prepared: &PreparedProjectConfig,
) -> Result<
    (database::queries::projects::ProjectRow, Vec<database::queries::projects::TargetRow>),
    database::Error,
> {
    assert!(!prepared.targets.is_empty() || !prepared.ci_schedules.is_empty());
    let project = database::queries::projects::save_synced_config(
        connection,
        project_id,
        &prepared.config_toml,
    )
    .await?;
    assert_eq!(project.id, project_id);
    let mut kept_names = Vec::with_capacity(prepared.targets.len());
    for target in &prepared.targets {
        kept_names.push(target.name.clone());
        let upsert_target = database::queries::projects::UpsertTarget {
            project_id: project.id,
            name: target.name.clone(),
            kind: target.kind.into_job_kind(),
            image: target.image.clone(),
            cpu_millicores: target.cpu_millicores,
            memory_mib: target.memory_mib,
            default_duration_seconds: target.default_duration_seconds,
            enabled: true,
        };
        let upserted =
            database::queries::projects::upsert_target(connection, &upsert_target).await?;
        assert_eq!(upserted.project_id, project.id);
    }
    let disabled =
        database::queries::projects::disable_removed_targets(connection, project.id, &kept_names)
            .await?;
    assert!(disabled <= usize::from(database::queries::projects::TARGETS_PER_PROJECT_MAX));
    let mut kept_schedule_ids = Vec::with_capacity(prepared.ci_schedules.len());
    for schedule in &prepared.ci_schedules {
        let upsert_schedule = database::queries::ci_schedules::UpsertCiSchedule {
            project_id: project.id,
            name: schedule.name.clone(),
            cron_expression: schedule.cron_expression.clone(),
            ref_name: schedule.ref_name.clone(),
            time_zone: schedule.time_zone.clone(),
        };
        let upserted =
            database::queries::ci_schedules::upsert_ci_schedule(connection, &upsert_schedule)
                .await?;
        assert_eq!(upserted.project_id, project.id);
        kept_schedule_ids.push(upserted.id);
    }
    let removed_schedules = database::queries::ci_schedules::delete_removed_ci_schedules(
        connection,
        project.id,
        &kept_schedule_ids,
    )
    .await?;
    assert!(
        removed_schedules
            <= usize::from(database::queries::ci_schedules::CI_SCHEDULES_PER_PROJECT_MAX)
    );
    let targets =
        database::queries::projects::list_targets_for_project(connection, project.id).await?;
    Ok((project, targets))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectWithTargets {
    pub project: database::queries::projects::ProjectRow,
    pub targets: Vec<database::queries::projects::TargetRow>,
    pub admissibility: std::collections::BTreeMap<
        database::types::TargetId,
        crate::batch::BatchTargetAdmissibility,
    >,
}

pub fn validate_config_toml(raw_toml: &str) -> Result<database::types::ConfigToml, String> {
    if let Err(error) = project_config::parse(raw_toml) {
        return Err(error.to_string());
    }
    database::types::ConfigToml::try_from(raw_toml.to_owned()).map_err(|error| error.to_string())
}

pub async fn upsert(
    pool: &database::Pool,
    input: database::queries::projects::UpsertProject,
) -> Result<UpsertProjectOutcome, database::Error> {
    pool.write(async move |connection| {
        match database::queries::projects::upsert_project(connection, &input).await? {
            database::queries::projects::UpsertProjectOutcome::Upserted(project) => {
                if project.enabled
                    && project.installation_id.is_some()
                    && (project.synced_config_toml.is_none() || project.config_sync_error.is_some())
                {
                    crate::github::enqueue_project_config_sync_if_unclaimed(connection, project.id)
                        .await?;
                }
                Ok(UpsertProjectOutcome::Upserted(project))
            },
            database::queries::projects::UpsertProjectOutcome::ManagedInGit => {
                Ok(UpsertProjectOutcome::ManagedInGit)
            },
        }
    })
    .await
}

pub async fn sync_config(
    pool: &database::Pool,
    slug: database::types::ProjectSlug,
    raw_toml: &str,
) -> Result<SyncProjectConfigOutcome, database::Error> {
    let prepared = match prepare_config_sync(raw_toml) {
        Ok(prepared) => prepared,
        Err(error) => return Ok(SyncProjectConfigOutcome::InvalidConfig(error)),
    };
    if prepared.slug != *slug {
        return Ok(SyncProjectConfigOutcome::InvalidConfig(format!(
            "config project.slug '{}' does not match target project slug '{}'",
            prepared.slug, &*slug,
        )));
    }
    let prepared = std::sync::Arc::new(prepared);
    pool.write(async move |connection| {
        let Some(existing) = database::queries::projects::get_by_slug(connection, &slug).await?
        else {
            return Ok(SyncProjectConfigOutcome::NotFound);
        };
        if let ValidatePreparedConfigOutcome::Invalid(reason) =
            validate_prepared_config_in_tx(connection, existing.id, &prepared).await?
        {
            return Ok(SyncProjectConfigOutcome::InvalidConfig(reason));
        }
        let (project, targets) = write_synced_config(connection, existing.id, &prepared).await?;
        Ok(SyncProjectConfigOutcome::Synced { project: Box::new(project), targets })
    })
    .await
}

pub async fn sync_repo_config_by_id(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    expected_installation_id: Option<database::types::PositiveBigint>,
    refreshed_installation_id: Option<database::types::PositiveBigint>,
    raw_toml: Option<&str>,
) -> Result<SyncRepoConfigOutcome, database::Error> {
    let next_installation_id =
        refreshed_installation_id.filter(|&fresh_id| Some(fresh_id) != expected_installation_id);
    let prepared = std::sync::Arc::new(raw_toml.map(prepare_config_sync));
    pool.write(async move |connection| {
        let installation_updated = if let Some(fresh_id) = next_installation_id {
            let outcome = database::queries::ci_projects::update_project_installation_id(
                connection,
                project_id,
                expected_installation_id,
                Some(fresh_id),
            )
            .await?;
            outcome == database::queries::ci_projects::UpdateInstallationIdOutcome::Updated
        } else {
            false
        };
        let Some(existing) = database::queries::projects::get_by_id(connection, project_id).await?
        else {
            return Ok(SyncRepoConfigOutcome::ProjectNotFound);
        };
        assert_eq!(existing.id, project_id);
        if !existing.enabled {
            return Ok(SyncRepoConfigOutcome::ProjectDisabled { installation_updated });
        }
        match prepared.as_ref() {
            None => {
                database::queries::projects::clear_config_sync_error(connection, existing.id)
                    .await?;
                Ok(SyncRepoConfigOutcome::NotFound { installation_updated })
            },
            Some(Err(reason)) => {
                database::queries::projects::record_config_sync_error(
                    connection,
                    existing.id,
                    reason,
                )
                .await?;
                Ok(SyncRepoConfigOutcome::InvalidConfig {
                    reason: reason.clone(),
                    installation_updated,
                })
            },
            Some(Ok(prepared_config)) => {
                if prepared_config.slug != *existing.slug {
                    let reason = format!(
                        "config project.slug '{}' does not match target project slug '{}'",
                        prepared_config.slug, &*existing.slug,
                    );
                    database::queries::projects::record_config_sync_error(
                        connection,
                        existing.id,
                        &reason,
                    )
                    .await?;
                    return Ok(SyncRepoConfigOutcome::InvalidConfig {
                        reason,
                        installation_updated,
                    });
                }
                if let ValidatePreparedConfigOutcome::Invalid(reason) =
                    validate_prepared_config_in_tx(connection, existing.id, prepared_config).await?
                {
                    database::queries::projects::record_config_sync_error(
                        connection,
                        existing.id,
                        &reason,
                    )
                    .await?;
                    return Ok(SyncRepoConfigOutcome::InvalidConfig {
                        reason,
                        installation_updated,
                    });
                }
                let (_, targets) =
                    write_synced_config(connection, existing.id, prepared_config).await?;
                Ok(SyncRepoConfigOutcome::Synced { targets: targets.len(), installation_updated })
            },
        }
    })
    .await
}

pub async fn get_by_public_id(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<GetProjectOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(project) =
            database::queries::projects::get_by_public_id(connection, public_id).await?
        else {
            return Ok(GetProjectOutcome::NotFound);
        };
        let targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        let admissibility =
            crate::batch::evaluate_targets_admissibility_for_projects(connection, targets.iter())
                .await?;
        Ok(GetProjectOutcome::Found { project: Box::new(project), targets, admissibility })
    })
    .await
}

pub async fn get_by_slug(
    pool: &database::Pool,
    slug: database::types::ProjectSlug,
) -> Result<GetProjectOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(project) = database::queries::projects::get_by_slug(connection, &slug).await?
        else {
            return Ok(GetProjectOutcome::NotFound);
        };
        let targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        let admissibility =
            crate::batch::evaluate_targets_admissibility_for_projects(connection, targets.iter())
                .await?;
        Ok(GetProjectOutcome::Found { project: Box::new(project), targets, admissibility })
    })
    .await
}

pub async fn list(
    pool: &database::Pool,
    include_disabled: bool,
    after: Option<i64>,
    limit: std::num::NonZeroU16,
) -> Result<ListProjectsPage, database::Error> {
    pool.read(async move |connection| {
        let page =
            database::queries::projects::list_projects(connection, include_disabled, after, limit)
                .await?;
        let next_after = page.more_after().map(|project| *project.id);
        let projects = page.into_rows();
        let project_ids: Vec<database::types::ProjectId> =
            projects.iter().map(|project| project.id).collect();
        let all_targets =
            database::queries::projects::list_targets_for_projects(connection, &project_ids)
                .await?;
        let mut admissibility_all = crate::batch::evaluate_targets_admissibility_for_projects(
            connection,
            all_targets.iter(),
        )
        .await?;
        let mut targets_by_project: std::collections::BTreeMap<
            database::types::ProjectId,
            Vec<database::queries::projects::TargetRow>,
        > = std::collections::BTreeMap::new();
        for target in all_targets {
            targets_by_project.entry(target.project_id).or_default().push(target);
        }
        let result = projects
            .into_iter()
            .map(|project| {
                let targets = targets_by_project.remove(&project.id).unwrap_or_default();
                let mut admissibility = std::collections::BTreeMap::new();
                for target in &targets {
                    if let Some(entry) = admissibility_all.remove(&target.id) {
                        admissibility.insert(target.id, entry);
                    }
                }
                ProjectWithTargets { project, targets, admissibility }
            })
            .collect();
        Ok(ListProjectsPage { projects: result, next_after })
    })
    .await
}

pub async fn set_project_enabled(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    enabled: bool,
) -> Result<SetProjectEnabledOutcome, database::Error> {
    pool.write(async move |connection| {
        match database::queries::projects::set_project_enabled(connection, public_id, enabled)
            .await?
        {
            database::queries::projects::SetProjectEnabledOutcome::Updated(project) => {
                Ok(SetProjectEnabledOutcome::Updated(project))
            },
            database::queries::projects::SetProjectEnabledOutcome::NotFound => {
                Ok(SetProjectEnabledOutcome::NotFound)
            },
            database::queries::projects::SetProjectEnabledOutcome::ManagedInGit => {
                Ok(SetProjectEnabledOutcome::ManagedInGit)
            },
        }
    })
    .await
}

pub async fn set_target_enabled(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    enabled: bool,
) -> Result<SetTargetEnabledOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(target) =
            database::queries::projects::set_target_enabled(connection, public_id, enabled).await?
        else {
            return Ok(SetTargetEnabledOutcome::NotFound);
        };
        let project_public_id =
            database::queries::projects::get_public_id_by_id(connection, target.project_id).await?;
        Ok(SetTargetEnabledOutcome::Updated { project_public_id, target })
    })
    .await
}

#[cfg(test)]
mod tests {
    #[test]
    fn prepare_config_sync_accepts_schedule_only_manifest_and_rejects_empty() {
        let schedule_only = r#"
[project]
slug = "sched-only"
repo_url = "https://github.com/lorenzolfm/sched-only"
default_branch = "main"

[[triggers.schedules]]
name = "nightly"
cron = "0 4 * * *"
"#;
        let prepared = super::prepare_config_sync(schedule_only).unwrap();
        assert_eq!(prepared.slug, "sched-only");
        assert_eq!(prepared.config_toml.as_str(), schedule_only);
        assert_eq!(prepared.targets, []);
        assert_eq!(prepared.ci_schedules.len(), 1);
        assert_eq!(prepared.ci_schedules[0].name.as_deref(), Some("nightly"));
        assert_eq!(&*prepared.ci_schedules[0].cron_expression, "0 4 * * *");
        assert_eq!(prepared.ci_schedules[0].ref_name.as_str(), "refs/heads/main");
        assert_eq!(prepared.ci_schedules[0].time_zone.as_str(), "UTC");

        let empty = r#"
[project]
slug = "empty"
repo_url = "https://github.com/lorenzolfm/empty"
default_branch = "main"
"#;
        let error = super::prepare_config_sync(empty).unwrap_err();
        assert!(error.contains("triggers.schedules"), "unexpected error: {error}");
    }
}
