use std::io::Read as _;

const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
const _: () = assert!(features::ci_projects::PROJECTS_FILE_BYTES_MAX < usize::MAX);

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
) -> Result<String, String> {
    let path_owned = path.to_path_buf();
    let contents = tokio::task::spawn_blocking(move || read_bounded(&path_owned))
        .await
        .map_err(|error| format!("PROJECTS_FILE={}: reader task failed: {error}", path.display()))?
        .map_err(|error| format!("PROJECTS_FILE: {error}"))?;
    let pool = database.pool();
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&pool, &contents),
    )
    .await
    .map_err(|error| format!("PROJECTS_FILE={}: {error}", path.display()))?;
    match outcome {
        features::ci_projects::ReconcileProjectsOutcome::Reconciled(summary) => {
            tracing::info!(
                path = %path.display(),
                upserted = summary.upserted,
                disabled = summary.disabled,
                "reconciled projects from projects.toml"
            );
            Ok(contents)
        },
        features::ci_projects::ReconcileProjectsOutcome::InvalidFile(error) => {
            Err(format!("PROJECTS_FILE={}: {error}", path.display()))
        },
        features::ci_projects::ReconcileProjectsOutcome::Conflict { slug } => Err(format!(
            "PROJECTS_FILE={}: project '{}' conflicts with existing project records",
            path.display(),
            slug.as_str()
        )),
    }
}

pub(crate) async fn watch(
    database: database_runtime::Database,
    path: std::path::PathBuf,
    initial_contents: String,
    stop: stop::Stop,
) -> Result<(), stop::Error> {
    let mut state = WatchState { last_applied: initial_contents, last_failed: None };
    loop {
        tokio::select! {
            biased;
            () = stop.closed() => return Ok(()),
            () = tokio::time::sleep(POLL_INTERVAL) => {},
        }
        watch_tick(&database, &path, &mut state).await;
    }
}

struct WatchState {
    last_applied: String,
    last_failed: Option<String>,
}

async fn watch_tick(
    database: &database_runtime::Database,
    path: &std::path::Path,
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
        return;
    }
    if state.last_failed.as_deref() == Some(read.as_str()) {
        return;
    }
    let pool = database.pool();
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&pool, &read),
    )
    .await;
    match outcome {
        Ok(features::ci_projects::ReconcileProjectsOutcome::Reconciled(summary)) => {
            state.last_applied = read;
            state.last_failed = None;
            tracing::info!(
                path = %path.display(),
                upserted = summary.upserted,
                disabled = summary.disabled,
                "reloaded projects from projects.toml"
            );
        },
        Ok(features::ci_projects::ReconcileProjectsOutcome::InvalidFile(error)) => {
            state.last_failed = Some(read);
            tracing::error!(
                path = %path.display(),
                %error,
                "ignored invalid projects.toml reload; keeping previous projects"
            );
        },
        Ok(features::ci_projects::ReconcileProjectsOutcome::Conflict { slug }) => {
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
";
        std::fs::write(&path, first).unwrap();

        let initial = crate::projects_file::sync_boot(&database, &path).await.unwrap();
        let pool = database.pool();
        let limit = std::num::NonZeroU16::new(20).unwrap();
        let projects = database::within(
            database::Budget::of(1),
            features::ci_projects::list_projects(&pool, limit),
        )
        .await
        .unwrap();
        assert_eq!(projects.len(), 2);
        assert!(projects.iter().all(|project| project.managed_in_git && project.enabled));
        let ci = projects.iter().find(|project| project.slug.as_str() == "ci").unwrap();
        assert_eq!(ci.default_labels.to_strings(), ["nix"]);
        let elo = projects.iter().find(|project| project.slug.as_str() == "elo").unwrap();
        assert_eq!(elo.visibility, database::types::ci::ProjectVisibility::Private);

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

        let mut state =
            crate::projects_file::WatchState { last_applied: initial, last_failed: None };
        let broken = "not = [valid toml";
        std::fs::write(&path, broken).unwrap();
        crate::projects_file::watch_tick(&database, &path, &mut state).await;
        assert_eq!(state.last_failed.as_deref(), Some(broken));
        let after_broken = database::within(
            database::Budget::of(1),
            features::ci_projects::list_projects(&pool, limit),
        )
        .await
        .unwrap();
        assert!(after_broken.iter().all(|project| project.enabled));

        let second = "\
[defaults]
installation_id = 42
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"ci\"
repo = \"lorenzolfm/ci\"
github_repo_id = 1001
visibility = \"public\"
default_labels = [\"nix\", \"homelab-2\"]
";
        std::fs::write(&path, second).unwrap();
        crate::projects_file::watch_tick(&database, &path, &mut state).await;
        assert!(state.last_failed.is_none());

        let after_remove = database::within(
            database::Budget::of(1),
            features::ci_projects::list_projects(&pool, limit),
        )
        .await
        .unwrap();
        assert_eq!(after_remove.len(), 2);
        let ci_after = after_remove.iter().find(|project| project.slug.as_str() == "ci").unwrap();
        assert!(ci_after.enabled);
        assert!(ci_after.managed_in_git);
        assert_eq!(ci_after.default_labels.to_strings(), ["nix", "homelab-2"]);
        let elo_after = after_remove.iter().find(|project| project.slug.as_str() == "elo").unwrap();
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
