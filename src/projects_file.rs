use std::io::Read as _;

const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
const UNRESOLVED_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
const _: () = assert!(features::ci_projects::PROJECTS_FILE_BYTES_MAX < usize::MAX);
const _: () = assert!(POLL_INTERVAL.as_secs() > 0);
const _: () = assert!(UNRESOLVED_RETRY_INTERVAL.as_secs() >= POLL_INTERVAL.as_secs());

pub(crate) struct InitialProjects {
    contents: String,
    auto_resolve_installations: std::collections::BTreeSet<(String, String)>,
    auto_resolve_repo_ids: std::collections::BTreeSet<(String, String)>,
}

impl InitialProjects {
    pub(crate) fn into_watch_state(self) -> WatchState {
        WatchState {
            last_applied: self.contents,
            last_failed: None,
            auto_resolve_installations: self.auto_resolve_installations,
            auto_resolve_repo_ids: self.auto_resolve_repo_ids,
            last_unresolved_retry: tokio::time::Instant::now(),
        }
    }
}

struct ResolutionSummary {
    resolved_installations: usize,
    resolved_repo_ids: usize,
    app_not_installed: usize,
    installation_errors: usize,
    repo_not_visible: usize,
    repo_id_errors: usize,
    auto_resolve_installations: std::collections::BTreeSet<(String, String)>,
    auto_resolve_repo_ids: std::collections::BTreeSet<(String, String)>,
}

fn repo_key(
    owner: &database::types::ci::GithubLogin,
    repo: &database::types::ci::GithubRepoName,
) -> (String, String) {
    (owner.as_str().to_ascii_lowercase(), repo.as_str().to_ascii_lowercase())
}

async fn resolve_declared_github_metadata(
    declared: &mut database::queries::ci_projects::DeclaredProjects,
    github: Option<&garimpo::github::Client>,
) -> ResolutionSummary {
    let mut resolved_installations: usize = 0;
    let mut resolved_repo_ids: usize = 0;
    let mut app_not_installed: usize = 0;
    let mut installation_errors: usize = 0;
    let mut repo_not_visible: usize = 0;
    let mut repo_id_errors: usize = 0;
    let mut auto_resolve_installations = std::collections::BTreeSet::new();
    let mut auto_resolve_repo_ids = std::collections::BTreeSet::new();
    let count = declared.len();
    assert!(count <= usize::from(database::queries::ci_projects::DECLARED_PROJECTS_MAX));
    for index in 0..count {
        let (slug, owner, repo, explicit_installation_id, explicit_repo_id) = {
            let entry = &declared.as_slice()[index];
            (
                entry.slug.clone(),
                entry.github_owner.clone(),
                entry.github_repo.clone(),
                entry.installation.explicit_id(),
                entry.github_repo_id.explicit_id(),
            )
        };
        let repo_full_name = format!("{}/{}", owner.as_str(), repo.as_str());
        let key = repo_key(&owner, &repo);
        let mut installation_was_not_installed = false;
        let effective_installation_id = if let Some(explicit_id) = explicit_installation_id {
            if let Some(client) = github {
                client.evict_cached_installation(&owner, &repo).await;
            }
            Some(explicit_id)
        } else {
            auto_resolve_installations.insert(key.clone());
            match github {
                None => {
                    declared.set_installation(
                        index,
                        database::queries::ci_projects::DeclaredInstallation::NotInstalled,
                    );
                    installation_was_not_installed = true;
                    app_not_installed += 1;
                    tracing::error!(
                        slug = slug.as_str(),
                        repo = repo_full_name.as_str(),
                        "GitHub App is not configured; cannot resolve installation ID for \
                         declared repository, marking project as App not installed"
                    );
                    None
                },
                Some(client) => match client.resolve_repo_installation(&owner, &repo).await {
                    Ok(garimpo::github::RepoInstallation::Installed(installation_id)) => {
                        declared.set_installation(
                            index,
                            database::queries::ci_projects::DeclaredInstallation::Resolved(
                                installation_id,
                            ),
                        );
                        resolved_installations += 1;
                        tracing::info!(
                            slug = slug.as_str(),
                            repo = repo_full_name.as_str(),
                            installation_id = *installation_id,
                            "resolved GitHub App installation ID for project"
                        );
                        Some(installation_id)
                    },
                    Ok(garimpo::github::RepoInstallation::NotInstalled) => {
                        declared.set_installation(
                            index,
                            database::queries::ci_projects::DeclaredInstallation::NotInstalled,
                        );
                        installation_was_not_installed = true;
                        app_not_installed += 1;
                        tracing::error!(
                            slug = slug.as_str(),
                            repo = repo_full_name.as_str(),
                            "GitHub App is not installed on declared repository; marking project \
                             as App not installed"
                        );
                        None
                    },
                    Err(error) => {
                        declared.set_installation(
                            index,
                            database::queries::ci_projects::DeclaredInstallation::Unresolved,
                        );
                        installation_errors += 1;
                        tracing::error!(
                            slug = slug.as_str(),
                            repo = repo_full_name.as_str(),
                            %error,
                            "failed to resolve GitHub App installation ID for declared \
                             repository; preserving existing installation ID if known and \
                             retrying later"
                        );
                        None
                    },
                },
            }
        };

        if explicit_repo_id.is_some() {
            if let Some(client) = github {
                client.evict_cached_repo_id(&owner, &repo).await;
            }
            continue;
        }
        auto_resolve_repo_ids.insert(key);
        let Some(client) = github else {
            declared.set_github_repo_id(
                index,
                database::queries::ci_projects::DeclaredGithubRepoId::NotVisible,
            );
            repo_not_visible += 1;
            tracing::error!(
                slug = slug.as_str(),
                repo = repo_full_name.as_str(),
                "GitHub App is not configured; cannot resolve github_repo_id for declared \
                 repository"
            );
            continue;
        };
        let Some(mut installation_id) = effective_installation_id else {
            if installation_was_not_installed {
                declared.set_github_repo_id(
                    index,
                    database::queries::ci_projects::DeclaredGithubRepoId::NotVisible,
                );
                repo_not_visible += 1;
            } else {
                declared.set_github_repo_id(
                    index,
                    database::queries::ci_projects::DeclaredGithubRepoId::Unresolved,
                );
                repo_id_errors += 1;
            }
            continue;
        };
        let mut lookup = client.resolve_repo_id(&owner, &repo, installation_id).await;
        if matches!(lookup, Ok(garimpo::github::RepoIdLookup::NotVisible))
            && explicit_installation_id.is_none()
        {
            match client.refresh_repo_installation(&owner, &repo).await {
                Ok(garimpo::github::RepoInstallation::Installed(fresh_id))
                    if fresh_id != installation_id =>
                {
                    installation_id = fresh_id;
                    declared.set_installation(
                        index,
                        database::queries::ci_projects::DeclaredInstallation::Resolved(fresh_id),
                    );
                    tracing::info!(
                        slug = slug.as_str(),
                        repo = repo_full_name.as_str(),
                        installation_id = *fresh_id,
                        "refreshed stale GitHub App installation ID while resolving github_repo_id"
                    );
                    lookup = client.refresh_repo_id(&owner, &repo, fresh_id).await;
                },
                Ok(garimpo::github::RepoInstallation::NotInstalled) => {
                    assert!(resolved_installations > 0);
                    resolved_installations -= 1;
                    app_not_installed += 1;
                    declared.set_installation(
                        index,
                        database::queries::ci_projects::DeclaredInstallation::NotInstalled,
                    );
                    tracing::error!(
                        slug = slug.as_str(),
                        repo = repo_full_name.as_str(),
                        "GitHub App is no longer installed on declared repository; marking \
                         project as App not installed"
                    );
                },
                Ok(garimpo::github::RepoInstallation::Installed(_)) => {},
                Err(error) => {
                    lookup = Err(error);
                },
            }
        }
        match lookup {
            Ok(garimpo::github::RepoIdLookup::Found(github_repo_id)) => {
                declared.set_github_repo_id(
                    index,
                    database::queries::ci_projects::DeclaredGithubRepoId::Resolved(github_repo_id),
                );
                resolved_repo_ids += 1;
                tracing::info!(
                    slug = slug.as_str(),
                    repo = repo_full_name.as_str(),
                    github_repo_id = *github_repo_id,
                    installation_id = *installation_id,
                    "resolved GitHub repository ID for project"
                );
            },
            Ok(garimpo::github::RepoIdLookup::NotVisible) => {
                declared.set_github_repo_id(
                    index,
                    database::queries::ci_projects::DeclaredGithubRepoId::NotVisible,
                );
                repo_not_visible += 1;
                tracing::error!(
                    slug = slug.as_str(),
                    repo = repo_full_name.as_str(),
                    installation_id = *installation_id,
                    "GitHub App cannot see declared repository; cannot resolve github_repo_id"
                );
            },
            Err(error) => {
                declared.set_github_repo_id(
                    index,
                    database::queries::ci_projects::DeclaredGithubRepoId::Unresolved,
                );
                repo_id_errors += 1;
                tracing::error!(
                    slug = slug.as_str(),
                    repo = repo_full_name.as_str(),
                    %error,
                    "failed to resolve GitHub repository ID for declared repository; preserving \
                     existing github_repo_id if known and retrying later"
                );
            },
        }
    }
    assert!(resolved_installations + app_not_installed + installation_errors <= count);
    assert!(resolved_repo_ids + repo_not_visible + repo_id_errors <= count);
    ResolutionSummary {
        resolved_installations,
        resolved_repo_ids,
        app_not_installed,
        installation_errors,
        repo_not_visible,
        repo_id_errors,
        auto_resolve_installations,
        auto_resolve_repo_ids,
    }
}

fn read_bounded(path: &std::path::Path) -> Result<String, String> {
    let handle =
        std::fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let max = features::ci_projects::PROJECTS_FILE_BYTES_MAX;
    let limit = u64::try_from(max + 1)
        .unwrap_or_else(|_| unreachable!("PROJECTS_FILE_BYTES_MAX + 1 fits in u64"));
    let mut bytes = Vec::new();
    handle
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() > max {
        return Err(format!("{}: exceeds {max} bytes", path.display()));
    }
    String::from_utf8(bytes).map_err(|_| format!("{}: not valid UTF-8", path.display()))
}

pub(crate) async fn sync_boot(
    database: &database_runtime::Database,
    path: &std::path::Path,
    github: Option<&garimpo::github::Client>,
) -> Result<InitialProjects, String> {
    let path_owned = path.to_path_buf();
    let contents = tokio::task::spawn_blocking(move || read_bounded(&path_owned))
        .await
        .map_err(|error| format!("PROJECTS_FILE={}: reader task failed: {error}", path.display()))?
        .map_err(|error| format!("PROJECTS_FILE: {error}"))?;
    let mut declared = features::ci_projects::parse_projects_toml(&contents)
        .map_err(|error| format!("PROJECTS_FILE={}: {error}", path.display()))?;
    let resolution = resolve_declared_github_metadata(&mut declared, github).await;
    let pool = database.pool();
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_declared_projects(&pool, declared),
    )
    .await
    .map_err(|error| format!("PROJECTS_FILE={}: {error}", path.display()))?;
    match outcome {
        features::ci_projects::ReconcileDeclaredOutcome::Reconciled(summary) => {
            tracing::info!(
                path = %path.display(),
                upserted = summary.upserted,
                disabled = summary.disabled,
                resolved_installations = resolution.resolved_installations,
                resolved_repo_ids = resolution.resolved_repo_ids,
                app_not_installed = resolution.app_not_installed,
                installation_errors = resolution.installation_errors,
                repo_not_visible = resolution.repo_not_visible,
                repo_id_errors = resolution.repo_id_errors,
                "reconciled projects from projects.toml"
            );
            Ok(InitialProjects {
                contents,
                auto_resolve_installations: resolution.auto_resolve_installations,
                auto_resolve_repo_ids: resolution.auto_resolve_repo_ids,
            })
        },
        features::ci_projects::ReconcileDeclaredOutcome::Conflict { slug } => Err(format!(
            "PROJECTS_FILE={}: project '{}' conflicts with existing project records",
            path.display(),
            slug.as_str()
        )),
    }
}

pub(crate) async fn watch(
    database: database_runtime::Database,
    path: std::path::PathBuf,
    github: Option<std::sync::Arc<garimpo::github::Client>>,
    initial: InitialProjects,
    stop: stop::Stop,
) -> Result<(), stop::Error> {
    let mut state = initial.into_watch_state();
    loop {
        tokio::select! {
            biased;
            () = stop.closed() => return Ok(()),
            () = tokio::time::sleep(POLL_INTERVAL) => {},
        }
        tokio::select! {
            biased;
            () = stop.closed() => return Ok(()),
            () = watch_tick(&database, &path, github.as_deref(), &mut state) => {},
        }
    }
}

pub(crate) struct WatchState {
    last_applied: String,
    last_failed: Option<String>,
    auto_resolve_installations: std::collections::BTreeSet<(String, String)>,
    auto_resolve_repo_ids: std::collections::BTreeSet<(String, String)>,
    last_unresolved_retry: tokio::time::Instant,
}

#[cfg(test)]
impl WatchState {
    pub(crate) fn force_unresolved_retry_due(&mut self) {
        self.last_unresolved_retry = tokio::time::Instant::now()
            .checked_sub(UNRESOLVED_RETRY_INTERVAL)
            .unwrap_or_else(tokio::time::Instant::now);
    }
}

async fn retry_missing_github_metadata(
    database: &database_runtime::Database,
    path: &std::path::Path,
    client: &garimpo::github::Client,
    auto_resolve_installations: &std::collections::BTreeSet<(String, String)>,
    auto_resolve_repo_ids: &std::collections::BTreeSet<(String, String)>,
) {
    let pool = database.pool();
    let missing = match database::within(
        database::Budget::of(1),
        features::ci_projects::list_git_projects_needing_github_resolution(&pool),
    )
    .await
    {
        Ok(projects) => projects,
        Err(error) => {
            tracing::warn!(
                path = %path.display(),
                %error,
                "failed to query projects missing GitHub App installation or repository ID"
            );
            return;
        },
    };
    assert!(missing.len() <= usize::from(database::queries::ci_projects::DECLARED_PROJECTS_MAX));
    if missing.is_empty() {
        return;
    }
    let missing_count = missing.len();
    let mut updates = Vec::with_capacity(missing_count);
    for project in missing {
        let key = repo_key(&project.github_owner, &project.github_repo);
        let repo_full_name =
            format!("{}/{}", project.github_owner.as_str(), project.github_repo.as_str());
        let mut new_installation_id = None;
        if project.installation_id.is_none() && auto_resolve_installations.contains(&key) {
            match client
                .refresh_repo_installation(&project.github_owner, &project.github_repo)
                .await
            {
                Ok(garimpo::github::RepoInstallation::Installed(installation_id)) => {
                    tracing::info!(
                        slug = project.slug.as_str(),
                        repo = repo_full_name.as_str(),
                        installation_id = *installation_id,
                        "resolved previously uninstalled GitHub App installation ID"
                    );
                    new_installation_id = Some(installation_id);
                },
                Ok(garimpo::github::RepoInstallation::NotInstalled) => {},
                Err(error) => {
                    tracing::debug!(
                        slug = project.slug.as_str(),
                        repo = repo_full_name.as_str(),
                        %error,
                        "retry of GitHub App installation lookup failed"
                    );
                },
            }
        }
        let effective_installation_id = new_installation_id.or(project.installation_id);
        let mut new_github_repo_id = None;
        if project.github_repo_id.is_none()
            && auto_resolve_repo_ids.contains(&key)
            && let Some(mut installation_id) = effective_installation_id
        {
            let mut lookup = client
                .refresh_repo_id(&project.github_owner, &project.github_repo, installation_id)
                .await;
            if matches!(lookup, Ok(garimpo::github::RepoIdLookup::NotVisible))
                && new_installation_id.is_none()
                && auto_resolve_installations.contains(&key)
            {
                match client
                    .refresh_repo_installation(&project.github_owner, &project.github_repo)
                    .await
                {
                    Ok(garimpo::github::RepoInstallation::Installed(fresh_id))
                        if fresh_id != installation_id =>
                    {
                        tracing::info!(
                            slug = project.slug.as_str(),
                            repo = repo_full_name.as_str(),
                            installation_id = *fresh_id,
                            "refreshed stale GitHub App installation ID during retry"
                        );
                        installation_id = fresh_id;
                        new_installation_id = Some(fresh_id);
                        lookup = client
                            .refresh_repo_id(&project.github_owner, &project.github_repo, fresh_id)
                            .await;
                    },
                    Ok(_) => {},
                    Err(error) => {
                        lookup = Err(error);
                    },
                }
            }
            match lookup {
                Ok(garimpo::github::RepoIdLookup::Found(github_repo_id)) => {
                    tracing::info!(
                        slug = project.slug.as_str(),
                        repo = repo_full_name.as_str(),
                        github_repo_id = *github_repo_id,
                        installation_id = *installation_id,
                        "resolved previously missing GitHub repository ID"
                    );
                    new_github_repo_id = Some(github_repo_id);
                },
                Ok(garimpo::github::RepoIdLookup::NotVisible) => {},
                Err(error) => {
                    tracing::debug!(
                        slug = project.slug.as_str(),
                        repo = repo_full_name.as_str(),
                        %error,
                        "retry of GitHub repository ID lookup failed"
                    );
                },
            }
        }
        let change = match (new_installation_id, new_github_repo_id) {
            (Some(next_installation), Some(github_repo_id)) => {
                Some(features::ci_projects::ResolvedGithubIdsChange::Both {
                    expected_installation: project.installation_id,
                    next_installation,
                    github_repo_id,
                })
            },
            (Some(next), None) => {
                Some(features::ci_projects::ResolvedGithubIdsChange::Installation {
                    expected: project.installation_id,
                    next,
                })
            },
            (None, Some(github_repo_id)) => {
                Some(features::ci_projects::ResolvedGithubIdsChange::GithubRepoId(github_repo_id))
            },
            (None, None) => None,
        };
        if let Some(change) = change {
            updates.push(features::ci_projects::ResolvedGithubIdsUpdate {
                project_id: project.id,
                change,
            });
        }
    }
    assert!(updates.len() <= missing_count);
    if updates.is_empty() {
        return;
    }
    match database::within(
        database::Budget::of(1),
        features::ci_projects::persist_resolved_github_ids(&pool, updates),
    )
    .await
    {
        Ok(persisted_count) => {
            if persisted_count > 0 {
                client.clear_accessible_repos_cache().await;
                tracing::info!(
                    path = %path.display(),
                    resolved_projects = persisted_count,
                    "persisted newly resolved GitHub metadata"
                );
            }
        },
        Err(error) => {
            tracing::warn!(
                path = %path.display(),
                %error,
                "failed to persist newly resolved GitHub metadata"
            );
        },
    }
}

pub(crate) async fn watch_tick(
    database: &database_runtime::Database,
    path: &std::path::Path,
    github: Option<&garimpo::github::Client>,
    state: &mut WatchState,
) {
    let path_owned = path.to_path_buf();
    let read = match tokio::task::spawn_blocking(move || read_bounded(&path_owned)).await {
        Ok(Ok(contents)) => contents,
        Ok(Err(error)) => {
            tracing::warn!(path = %path.display(), %error, "failed to read projects.toml");
            return;
        },
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "projects.toml reader task failed");
            return;
        },
    };
    if read == state.last_applied {
        state.last_failed = None;
        if (!state.auto_resolve_installations.is_empty() || !state.auto_resolve_repo_ids.is_empty())
            && let Some(client) = github
            && state.last_unresolved_retry.elapsed() >= UNRESOLVED_RETRY_INTERVAL
        {
            state.last_unresolved_retry = tokio::time::Instant::now();
            retry_missing_github_metadata(
                database,
                path,
                client,
                &state.auto_resolve_installations,
                &state.auto_resolve_repo_ids,
            )
            .await;
        }
        return;
    }
    if state.last_failed.as_deref() == Some(read.as_str()) {
        return;
    }
    let mut declared = match features::ci_projects::parse_projects_toml(&read) {
        Ok(declared) => declared,
        Err(error) => {
            state.last_failed = Some(read);
            tracing::error!(
                path = %path.display(),
                %error,
                "ignored invalid projects.toml reload; keeping previous projects"
            );
            return;
        },
    };
    let resolution = resolve_declared_github_metadata(&mut declared, github).await;
    let pool = database.pool();
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_declared_projects(&pool, declared),
    )
    .await;
    match outcome {
        Ok(features::ci_projects::ReconcileDeclaredOutcome::Reconciled(summary)) => {
            state.last_applied = read;
            state.last_failed = None;
            state.auto_resolve_installations = resolution.auto_resolve_installations;
            state.auto_resolve_repo_ids = resolution.auto_resolve_repo_ids;
            state.last_unresolved_retry = tokio::time::Instant::now();
            tracing::info!(
                path = %path.display(),
                upserted = summary.upserted,
                disabled = summary.disabled,
                resolved_installations = resolution.resolved_installations,
                resolved_repo_ids = resolution.resolved_repo_ids,
                app_not_installed = resolution.app_not_installed,
                installation_errors = resolution.installation_errors,
                repo_not_visible = resolution.repo_not_visible,
                repo_id_errors = resolution.repo_id_errors,
                "reloaded projects from projects.toml"
            );
        },
        Ok(features::ci_projects::ReconcileDeclaredOutcome::Conflict { slug }) => {
            state.last_failed = Some(read);
            tracing::error!(
                path = %path.display(),
                slug = slug.as_str(),
                "ignored conflicting projects.toml reload; keeping previous projects"
            );
        },
        Err(error) => {
            tracing::warn!(
                path = %path.display(),
                %error,
                "failed to reconcile projects.toml; will retry"
            );
        },
    }
}

#[cfg(test)]
mod tests {
    fn temp_projects_path(name: &str) -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir()
            .join(format!("garimpo-projects-file-{name}-{}-{seq}.toml", std::process::id()))
    }

    #[tokio::test]
    async fn sync_boot_and_watch_tick_upsert_update_and_disable_removed_projects() {
        let test_database = database::testing::test_database().await;
        let (database, close_pool) = database_runtime::Database::build(
            test_database.database_url(),
            crate::databases::COMMAND,
        );
        let path = temp_projects_path("reconcile");
        let first = "\
[defaults]
installation_id = 42
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"ci\"
repo = \"lorenzolfm/ci\"
github_repo_id = 1001
visibility = \"public\"
default_labels = [\"nix\"]

[[projects]]
repo = \"lorenzolfm/elo\"
github_repo_id = 1002
mode = \"shadow\"
";
        std::fs::write(&path, first).unwrap();

        let initial = crate::projects_file::sync_boot(&database, &path, None).await.unwrap();
        let pool = database.pool();
        let limit = std::num::NonZeroU16::new(20).unwrap();
        let projects = database::within(
            database::Budget::of(1),
            features::ci_projects::list_projects(&pool, limit),
        )
        .await
        .unwrap();
        assert_eq!(projects.len(), 2);
        assert!(projects.iter().all(|entry| entry.project.managed_in_git && entry.project.enabled));
        let ci =
            &projects.iter().find(|entry| entry.project.slug.as_str() == "ci").unwrap().project;
        assert_eq!(ci.default_labels.to_strings(), ["nix"]);
        assert_eq!(ci.mode, database::types::ProjectMode::Gate);
        let elo =
            &projects.iter().find(|entry| entry.project.slug.as_str() == "elo").unwrap().project;
        assert_eq!(elo.visibility, database::types::ci::ProjectVisibility::Private);
        assert_eq!(elo.mode, database::types::ProjectMode::Shadow);

        let run_input = database::queries::ci_runs::CreateRunInput {
            project_id: elo.id,
            trigger: database::queries::ci_runs::RunTrigger::Manual { base_sha: None },
            ref_name: database::types::ci::GitRefName::parse("refs/heads/main").unwrap(),
            head_sha: database::types::ci::GitCommit::parse("a".repeat(40)).unwrap(),
            actor: database::types::ci::GithubActor::parse("lorenzolfm").unwrap(),
            jobs: vec![database::queries::ci_runs::NewJobSpec {
                name: database::types::ci::JobName::parse("flake-check").unwrap(),
                kind: database::types::ci::JobKind::Step,
                depends_on: database::types::ci::JobDependencies::empty(),
                required_arch: database::types::ci::WorkerArch::X86_64,
                required_labels: database::types::ci::Labels::empty(),
                spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
                max_attempts: database::types::ci::MaxAttempts::DEFAULT,
            }],
        };
        let created = database::within(
            database::Budget::of(1),
            features::ci_runs::trigger_run(&pool, &run_input),
        )
        .await
        .unwrap();
        let run_id = match created {
            database::queries::ci_runs::CreateRunOutcome::Created(created) => created.run.id,
            other => panic!("expected created run, got {other:?}"),
        };

        let mut state = initial.into_watch_state();
        let broken = "not = [valid toml";
        std::fs::write(&path, broken).unwrap();
        crate::projects_file::watch_tick(&database, &path, None, &mut state).await;
        assert_eq!(state.last_failed.as_deref(), Some(broken));
        let after_broken = database::within(
            database::Budget::of(1),
            features::ci_projects::list_projects(&pool, limit),
        )
        .await
        .unwrap();
        assert!(after_broken.iter().all(|entry| entry.project.enabled));

        let second = "\
[defaults]
installation_id = 42
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"ci\"
repo = \"lorenzolfm/ci\"
github_repo_id = 1001
visibility = \"public\"
mode = \"shadow\"
default_labels = [\"nix\", \"homelab-2\"]
";
        std::fs::write(&path, second).unwrap();
        crate::projects_file::watch_tick(&database, &path, None, &mut state).await;
        assert!(state.last_failed.is_none());

        let after_remove = database::within(
            database::Budget::of(1),
            features::ci_projects::list_projects(&pool, limit),
        )
        .await
        .unwrap();
        assert_eq!(after_remove.len(), 2);
        let ci_after =
            &after_remove.iter().find(|entry| entry.project.slug.as_str() == "ci").unwrap().project;
        assert!(ci_after.enabled);
        assert!(ci_after.managed_in_git);
        assert_eq!(ci_after.mode, database::types::ProjectMode::Shadow);
        assert_eq!(ci_after.default_labels.to_strings(), ["nix", "homelab-2"]);
        let elo_after = &after_remove
            .iter()
            .find(|entry| entry.project.slug.as_str() == "elo")
            .unwrap()
            .project;
        assert!(!elo_after.enabled);
        assert!(elo_after.managed_in_git);

        let got_run =
            database::within(database::Budget::of(1), features::ci_runs::get_run(&pool, run_id))
                .await
                .unwrap();
        assert!(matches!(got_run, features::ci_runs::GetRunOutcome::Found(_)));

        let _ = std::fs::remove_file(&path);
        close_pool.close();
    }
}
