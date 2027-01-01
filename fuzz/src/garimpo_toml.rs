pub fn run(data: &[u8]) {
    let Ok(raw) = std::str::from_utf8(data) else {
        return;
    };
    match project_config::parse(raw) {
        Ok(config) => {
            let fuzz_count = config.fuzz_targets().len();
            let mutation_count = config.mutation_targets().len();
            let total = fuzz_count.saturating_add(mutation_count);
            assert!(total >= 1 || !config.triggers().schedules().is_empty());
            assert!(total <= project_config::TARGETS_MAX);

            let project = config.project();
            assert_ne!(project.slug(), "");
            assert!(project.slug().len() <= project_config::SLUG_MAX_LEN);
            assert!(project.repo_url().starts_with("https://"));
            assert!(project.repo_url().len() <= project_config::REPO_URL_MAX_LEN);
            assert_ne!(project.default_branch(), "");
            assert!(project.default_branch().len() <= project_config::BRANCH_MAX_LEN);
            if let Some(description) = project.description() {
                assert!(description.len() <= project_config::DESCRIPTION_MAX_LEN);
                assert_ne!(description.trim(), "");
            }
            if let Some(normalized) = project_config::normalize_repo_url(project.repo_url()) {
                assert_eq!(
                    project_config::normalize_repo_url(&normalized).as_deref(),
                    Some(normalized.as_str())
                );
            }

            let triggers = config.triggers();
            for patterns in [triggers.branches(), triggers.tags()] {
                assert!(patterns.len() <= project_config::TRIGGER_BRANCHES_MAX);
                let mut seen = std::collections::BTreeSet::new();
                for pattern in patterns {
                    assert!(pattern.len() <= project_config::BRANCH_MAX_LEN);
                    assert!(seen.insert(pattern.as_str()));
                }
            }

            let schedules = triggers.schedules();
            assert!(schedules.len() <= project_config::TRIGGER_SCHEDULES_MAX);
            let mut seen_schedules = std::collections::BTreeSet::new();
            for schedule in schedules {
                let cron = project_config::CronExpression::parse(schedule.cron())
                    .unwrap_or_else(|error| unreachable!("a parsed config's cron: {error}"));
                assert!(cron.has_min_interval(project_config::CRON_MIN_INTERVAL_MINUTES));
                let branch = schedule.branch().unwrap_or_else(|| project.default_branch());
                assert!(branch.len() <= project_config::BRANCH_MAX_LEN);
                assert!(seen_schedules.insert((schedule.cron(), branch, schedule.time_zone())));
            }

            let mut seen_names = std::collections::BTreeSet::new();
            for target in config.fuzz_targets() {
                assert_ne!(target.name(), "");
                assert!(target.name().len() <= project_config::TARGET_NAME_MAX_LEN);
                assert!(seen_names.insert(target.name()));
                assert_ne!(target.image(), "");
                assert!(target.image().len() <= project_config::IMAGE_MAX_LEN);
                assert!(target.binary().starts_with('/'));
                assert!(target.binary().len() <= project_config::CONTAINER_PATH_MAX_LEN);
                if let Some(attr) = target.nix_flake_attr() {
                    assert!(attr.len() <= project_config::NIX_FLAKE_ATTR_MAX_LEN);
                }
                if let Some(dir) = target.seed_corpus_dir() {
                    assert!(dir.starts_with('/'));
                    assert!(dir.len() <= project_config::CONTAINER_PATH_MAX_LEN);
                }
                if let Some(dict) = target.dictionary() {
                    assert!(dict.starts_with('/'));
                    assert!(dict.len() <= project_config::CONTAINER_PATH_MAX_LEN);
                }
                if let Some(max_len) = target.max_len() {
                    assert!(max_len >= project_config::MAX_LEN_MIN);
                    assert!(max_len <= project_config::MAX_LEN_MAX);
                }
                if let Some(timeout) = target.timeout_seconds() {
                    assert!(timeout >= project_config::TIMEOUT_SECONDS_MIN);
                    assert!(timeout <= project_config::TIMEOUT_SECONDS_MAX);
                    assert!(timeout <= target.default_duration_seconds());
                }
                assert!(target.default_duration_seconds() >= project_config::DURATION_SECONDS_MIN);
                assert!(target.default_duration_seconds() <= project_config::DURATION_SECONDS_MAX);
                assert!(target.cpu_millicores() >= project_config::CPU_MILLICORES_MIN);
                assert!(target.cpu_millicores() <= project_config::CPU_MILLICORES_MAX);
                assert!(target.memory_mib() >= project_config::MEMORY_MIB_MIN);
                assert!(target.memory_mib() <= project_config::MEMORY_MIB_MAX);
            }

            for target in config.mutation_targets() {
                assert_ne!(target.name(), "");
                assert!(target.name().len() <= project_config::TARGET_NAME_MAX_LEN);
                assert!(seen_names.insert(target.name()));
                assert_ne!(target.image(), "");
                assert!(target.image().len() <= project_config::IMAGE_MAX_LEN);
                if let Some(attr) = target.nix_flake_attr() {
                    assert!(attr.len() <= project_config::NIX_FLAKE_ATTR_MAX_LEN);
                }
                if let Some(package) = target.package() {
                    assert_ne!(package, "");
                    assert!(package.len() <= project_config::PACKAGE_NAME_MAX_LEN);
                }
                assert!(target.scope().len() <= project_config::SCOPE_ARGS_MAX);
                for arg in target.scope() {
                    assert!(arg.len() <= project_config::SCOPE_ARG_MAX_LEN);
                    assert_ne!(arg.trim(), "");
                }
                assert!(target.default_duration_seconds() >= project_config::DURATION_SECONDS_MIN);
                assert!(target.default_duration_seconds() <= project_config::DURATION_SECONDS_MAX);
                assert!(target.cpu_millicores() >= project_config::CPU_MILLICORES_MIN);
                assert!(target.cpu_millicores() <= project_config::CPU_MILLICORES_MAX);
                assert!(target.memory_mib() >= project_config::MEMORY_MIB_MIN);
                assert!(target.memory_mib() <= project_config::MEMORY_MIB_MAX);
            }

            if let Some(diff) = config.mutation_diff() {
                assert!(
                    config.mutation_targets().iter().any(|target| target.name() == diff.target())
                );
                assert!(
                    diff.timeout_seconds() >= project_config::MUTATION_DIFF_TIMEOUT_SECONDS_MIN
                );
                assert!(
                    diff.timeout_seconds() <= project_config::MUTATION_DIFF_TIMEOUT_SECONDS_MAX
                );
            }

            let prefixes = config.mutation_triage().priority_path_prefixes();
            assert!(prefixes.len() <= project_config::PRIORITY_PATH_PREFIXES_MAX);
            let mut seen_prefixes = std::collections::BTreeSet::new();
            for prefix in prefixes {
                assert_ne!(prefix, "");
                assert!(prefix.len() <= project_config::PRIORITY_PATH_PREFIX_MAX_LEN);
                assert!(!prefix.starts_with('/'));
                assert!(!prefix.ends_with('/'));
                assert!(seen_prefixes.insert(prefix.as_str()));
            }

            assert_eq!(seen_names.len(), total);
            let encoded = serde_json::to_string(&config)
                .unwrap_or_else(|error| unreachable!("ProjectConfig always serializes: {error}"));
            assert_ne!(encoded, "");
        },
        Err(error) => {
            assert!(!error.is_empty());
            assert_ne!(error.to_string(), "");
        },
    }
}
