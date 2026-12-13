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
pub enum SetProjectEnabledOutcome {
    Updated(Box<database::queries::projects::ProjectRow>),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetTargetEnabledOutcome {
    Updated(database::queries::projects::TargetRow),
    NotFound,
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

pub async fn upsert(
    pool: &database::Pool,
    input: database::queries::projects::UpsertProject,
) -> Result<database::queries::projects::ProjectRow, database::Error> {
    pool.write(async move |connection| {
        database::queries::projects::upsert_project(connection, &input).await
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
        let Some(existing) =
            database::queries::projects::get_by_slug_for_write(connection, &slug).await?
        else {
            return Ok(SyncProjectConfigOutcome::NotFound);
        };
        let project =
            database::queries::projects::save_synced_config(connection, existing.id, &config_toml)
                .await?;
        for (name, kind, image, cpu_millicores, memory_mib, default_duration_seconds) in
            &target_inputs
        {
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
        let targets =
            database::queries::projects::list_targets_for_project_write(connection, project.id)
                .await?;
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
    limit: u16,
) -> Result<Vec<ProjectWithTargets>, database::Error> {
    pool.read(async move |connection| {
        let projects =
            database::queries::projects::list_projects(connection, include_disabled, after, limit)
                .await?;
        let mut result = Vec::with_capacity(projects.len());
        for project in projects {
            let targets =
                database::queries::projects::list_targets_for_project(connection, project.id)
                    .await?;
            result.push(ProjectWithTargets { project, targets });
        }
        Ok(result)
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
            Some(project) => Ok(SetProjectEnabledOutcome::Updated(Box::new(project))),
            None => Ok(SetProjectEnabledOutcome::NotFound),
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
        match database::queries::projects::set_target_enabled(connection, public_id, enabled)
            .await?
        {
            Some(target) => Ok(SetTargetEnabledOutcome::Updated(target)),
            None => Ok(SetTargetEnabledOutcome::NotFound),
        }
    })
    .await
}
