#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetProjectOutcome {
    Found {
        project: Box<database::queries::projects::ProjectRow>,
        targets: Vec<database::queries::projects::TargetRow>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectWithTargets {
    pub project: database::queries::projects::ProjectRow,
    pub targets: Vec<database::queries::projects::TargetRow>,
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
    let parsed = match project_config::parse(raw_toml) {
        Ok(config) => config,
        Err(error) => return Ok(SyncProjectConfigOutcome::InvalidConfig(error.to_string())),
    };
    if parsed.project().slug() != &*slug {
        return Ok(SyncProjectConfigOutcome::InvalidConfig(format!(
            "config project.slug '{}' does not match target project slug '{}'",
            parsed.project().slug(),
            &*slug,
        )));
    }
    let config_toml = match database::types::ConfigToml::try_from(raw_toml.to_owned()) {
        Ok(value) => value,
        Err(error) => return Ok(SyncProjectConfigOutcome::InvalidConfig(error.to_string())),
    };

    let mut target_inputs = Vec::new();
    for fuzz in parsed.fuzz_targets() {
        let name = match database::types::TargetName::try_from(fuzz.name().to_owned()) {
            Ok(name) => name,
            Err(error) => return Ok(SyncProjectConfigOutcome::InvalidConfig(error.to_string())),
        };
        let image = match database::types::NonEmptyText::try_from(fuzz.image().to_owned()) {
            Ok(image) => Some(image),
            Err(error) => return Ok(SyncProjectConfigOutcome::InvalidConfig(error.to_string())),
        };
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
            return Ok(SyncProjectConfigOutcome::InvalidConfig(
                "fuzz target resource limits out of integer range".to_owned(),
            ));
        };
        target_inputs.push((
            name,
            database::types::JobKind::Fuzz,
            image,
            cpu_millicores,
            memory_mib,
            default_duration_seconds,
        ));
    }

    for mutation in parsed.mutation_targets() {
        let name = match database::types::TargetName::try_from(mutation.name().to_owned()) {
            Ok(name) => name,
            Err(error) => return Ok(SyncProjectConfigOutcome::InvalidConfig(error.to_string())),
        };
        let image = match database::types::NonEmptyText::try_from(mutation.image().to_owned()) {
            Ok(image) => Some(image),
            Err(error) => return Ok(SyncProjectConfigOutcome::InvalidConfig(error.to_string())),
        };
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
            return Ok(SyncProjectConfigOutcome::InvalidConfig(
                "mutation target resource limits out of integer range".to_owned(),
            ));
        };
        target_inputs.push((
            name,
            database::types::JobKind::Mutation,
            image,
            cpu_millicores,
            memory_mib,
            default_duration_seconds,
        ));
    }

    pool.write(async move |connection| {
        let Some(existing) = database::queries::projects::get_by_slug(connection, &slug).await?
        else {
            return Ok(SyncProjectConfigOutcome::NotFound);
        };
        let project =
            database::queries::projects::save_synced_config(connection, existing.id, &config_toml)
                .await?;
        let mut kept_names = Vec::with_capacity(target_inputs.len());
        for (name, kind, image, cpu_millicores, memory_mib, default_duration_seconds) in
            &target_inputs
        {
            kept_names.push(name.clone());
            let upsert_target = database::queries::projects::UpsertTarget {
                project_id: project.id,
                name: name.clone(),
                kind: *kind,
                image: image.clone(),
                cpu_millicores: *cpu_millicores,
                memory_mib: *memory_mib,
                default_duration_seconds: *default_duration_seconds,
                enabled: true,
            };
            let upserted =
                database::queries::projects::upsert_target(connection, &upsert_target).await?;
            assert_eq!(upserted.project_id, project.id);
        }
        let disabled = database::queries::projects::disable_removed_targets(
            connection,
            project.id,
            &kept_names,
        )
        .await?;
        assert!(disabled <= usize::from(database::queries::projects::TARGETS_PER_PROJECT_MAX));
        let targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        Ok(SyncProjectConfigOutcome::Synced { project: Box::new(project), targets })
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
        Ok(GetProjectOutcome::Found { project: Box::new(project), targets })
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
        Ok(GetProjectOutcome::Found { project: Box::new(project), targets })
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
                ProjectWithTargets { project, targets }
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
