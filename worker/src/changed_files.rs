#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangedFiles {
    Unknown,
    Known(Vec<String>),
}

impl ChangedFiles {
    #[must_use]
    pub fn select(&self, filter: &crate::config::PathFilter) -> bool {
        match self {
            Self::Unknown => true,
            Self::Known(files) => filter.matches_any(files),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison<'a> {
    MergeBase(&'a str),
    PreviousTip(&'a str),
}

impl<'a> Comparison<'a> {
    #[must_use]
    pub fn for_run(run: &'a crate::proto::Run) -> Option<Self> {
        let base =
            run.base_sha.as_deref().filter(|sha| crate::mutation_diff::is_nonzero_commit(sha))?;
        match crate::proto::RunTriggerEvent::try_from(run.trigger_event) {
            Ok(crate::proto::RunTriggerEvent::PullRequest) => Some(Self::MergeBase(base)),
            Ok(crate::proto::RunTriggerEvent::Push) => Some(Self::PreviousTip(base)),
            Ok(
                crate::proto::RunTriggerEvent::Unspecified
                | crate::proto::RunTriggerEvent::Manual
                | crate::proto::RunTriggerEvent::Schedule
                | crate::proto::RunTriggerEvent::Idle,
            )
            | Err(_) => None,
        }
    }

    #[must_use]
    pub const fn base_sha(self) -> &'a str {
        match self {
            Self::MergeBase(base) | Self::PreviousTip(base) => base,
        }
    }

    fn range(self, head_sha: &str) -> String {
        match self {
            Self::MergeBase(base) => format!("{base}...{head_sha}"),
            Self::PreviousTip(base) => format!("{base}..{head_sha}"),
        }
    }
}

pub(crate) async fn list(
    source: &std::path::Path,
    comparison: Comparison<'_>,
    head_sha: &str,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<Vec<String>, crate::mutation_diff::DiffCommandError> {
    assert!(crate::mutation_diff::is_nonzero_commit(comparison.base_sha()));
    assert!(crate::mutation_diff::is_nonzero_commit(head_sha));
    let raw = crate::mutation_diff::run_git_capture(
        source,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=none",
            "--name-only",
            "-z",
            &comparison.range(head_sha),
            "--",
        ],
        env,
        crate::mutation_diff::CHANGED_FILES_BYTES_MAX,
        stopper,
    )
    .await?;
    Ok(raw
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

#[cfg(test)]
mod tests {
    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(dir: &std::path::Path, message: &str) -> String {
        git(dir, &["add", "--all"]);
        git(dir, &["commit", "--quiet", "-m", message]);
        git(dir, &["rev-parse", "HEAD"])
    }

    fn repo() -> (crate::nix::TempDirGuard, std::path::PathBuf, String) {
        let guard = crate::nix::TempDirGuard::create("garimpo-changed-files").unwrap();
        let dir = guard.path().to_path_buf();
        git(&dir, &["init", "--quiet", "--initial-branch=main"]);
        for (path, text) in
            [("ios/App.swift", "let app = 1\n"), ("docs/guide.md", "guide\n"), ("core.rs", "x\n")]
        {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let base = commit(&dir, "base");
        (guard, dir, base)
    }

    async fn list(
        dir: &std::path::Path,
        comparison: crate::changed_files::Comparison<'_>,
        head: &str,
    ) -> Result<Vec<String>, crate::mutation_diff::DiffCommandError> {
        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_secs(30),
            tokio::spawn(std::future::pending()),
        );
        let env = [("PATH".to_owned(), runtime.path)];
        crate::changed_files::list(dir, comparison, head, &env, &mut stopper).await
    }

    fn filter(patterns: &[&str]) -> crate::config::PathFilter {
        let patterns: Vec<String> = patterns.iter().map(|&pattern| pattern.to_owned()).collect();
        crate::config::PathFilter::parse("ios", &patterns).unwrap()
    }

    #[tokio::test]
    async fn counts_both_paths_of_a_rename_and_deleted_files() {
        let (_guard, dir, base) = repo();
        git(&dir, &["mv", "ios/App.swift", "docs/App.swift"]);
        let renamed = commit(&dir, "move out of ios");
        let tip = crate::changed_files::Comparison::PreviousTip(&base);
        let files = list(&dir, tip, &renamed).await.unwrap();
        assert_eq!(files, ["docs/App.swift", "ios/App.swift"]);
        assert!(filter(&["ios/**"]).matches_any(&files));

        std::fs::remove_file(dir.join("core.rs")).unwrap();
        let deleted = commit(&dir, "delete");
        let tip = crate::changed_files::Comparison::PreviousTip(&renamed);
        let files = list(&dir, tip, &deleted).await.unwrap();
        assert_eq!(files, ["core.rs"]);
        assert!(filter(&["*.rs"]).matches_any(&files));
        assert!(!filter(&["ios/**"]).matches_any(&files));
    }

    #[tokio::test]
    async fn a_pull_request_behind_its_target_ignores_changes_on_the_target() {
        let (_guard, dir, _base) = repo();
        git(&dir, &["checkout", "--quiet", "-b", "pr"]);
        std::fs::write(dir.join("docs/guide.md"), "better\n").unwrap();
        let head = commit(&dir, "docs");
        git(&dir, &["checkout", "--quiet", "main"]);
        std::fs::write(dir.join("ios/App.swift"), "let app = 2\n").unwrap();
        let target = commit(&dir, "ios on main");

        let merge_base = crate::changed_files::Comparison::MergeBase(&target);
        assert_eq!(list(&dir, merge_base, &head).await.unwrap(), ["docs/guide.md"]);
        let tip = crate::changed_files::Comparison::PreviousTip(&target);
        assert_eq!(list(&dir, tip, &head).await.unwrap(), ["docs/guide.md", "ios/App.swift"]);
    }

    #[tokio::test]
    async fn counts_a_submodule_that_the_repository_hides_from_diffs() {
        let (_guard, dir, _base) = repo();
        let modules = "[submodule \"core\"]\n\tpath = vendor/core\n\turl = core\n\tignore = all\n";
        std::fs::write(dir.join(".gitmodules"), modules).unwrap();
        git(&dir, &["add", "."]);
        let [base, head] = ["1", "2"].map(|digit| {
            let entry = format!("160000,{},vendor/core", digit.repeat(40));
            git(&dir, &["update-index", "--add", "--cacheinfo", &entry]);
            git(&dir, &["commit", "--quiet", "-m", "pin the submodule"]);
            git(&dir, &["rev-parse", "HEAD"])
        });
        let tip = crate::changed_files::Comparison::PreviousTip(&base);
        let files = list(&dir, tip, &head).await.unwrap();
        assert_eq!(files, ["vendor/core"]);
        assert!(filter(&["vendor/core/**"]).matches_any(&files));
    }

    #[tokio::test]
    async fn fails_without_the_base_commit_or_a_merge_base() {
        let (_guard, dir, base) = repo();
        let missing = "1".repeat(40);
        let tip = crate::changed_files::Comparison::PreviousTip(&missing);
        assert!(list(&dir, tip, &base).await.is_err());

        git(&dir, &["checkout", "--quiet", "--orphan", "unrelated"]);
        let unrelated = commit(&dir, "unrelated");
        let merge_base = crate::changed_files::Comparison::MergeBase(&base);
        assert!(list(&dir, merge_base, &unrelated).await.is_err());
    }

    #[test]
    fn exclusions_apply_in_any_order_and_unknown_changes_select_every_step() {
        let files = |paths: &[&str]| {
            crate::changed_files::ChangedFiles::Known(
                paths.iter().map(|&path| path.to_owned()).collect(),
            )
        };
        for patterns in [["ios/**", "!**/*.md"], ["!**/*.md", "ios/**"]] {
            let filter = filter(&patterns);
            assert!(!files(&["ios/README.md", "core.rs"]).select(&filter));
            assert!(files(&["ios/README.md", "ios/App.swift"]).select(&filter));
            assert!(!files(&[]).select(&filter));
            assert!(crate::changed_files::ChangedFiles::Unknown.select(&filter));
        }
    }

    #[test]
    fn compares_only_pull_requests_and_pushes_that_have_a_base() {
        let base = "a".repeat(40);
        let run =
            |event: crate::proto::RunTriggerEvent, base_sha: Option<&str>| crate::proto::Run {
                failure_cause: 0,
                trigger_event: event.into(),
                base_sha: base_sha.map(str::to_owned),
                ..crate::proto::Run::default()
            };
        let pull_request = run(crate::proto::RunTriggerEvent::PullRequest, Some(&base));
        assert_eq!(
            crate::changed_files::Comparison::for_run(&pull_request),
            Some(crate::changed_files::Comparison::MergeBase(&base))
        );
        let push = run(crate::proto::RunTriggerEvent::Push, Some(&base));
        assert_eq!(
            crate::changed_files::Comparison::for_run(&push),
            Some(crate::changed_files::Comparison::PreviousTip(&base))
        );
        for (event, base_sha) in [
            (crate::proto::RunTriggerEvent::Push, None),
            (crate::proto::RunTriggerEvent::Push, Some("0".repeat(40))),
            (crate::proto::RunTriggerEvent::Manual, Some(base.clone())),
            (crate::proto::RunTriggerEvent::Schedule, Some(base.clone())),
            (crate::proto::RunTriggerEvent::Idle, Some(base.clone())),
        ] {
            let run = run(event, base_sha.as_deref());
            assert_eq!(crate::changed_files::Comparison::for_run(&run), None, "{event:?}");
        }
    }
}
