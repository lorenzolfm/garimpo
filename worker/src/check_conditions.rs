pub type Skips = std::collections::BTreeMap<String, crate::config::OutputSkip>;

#[must_use]
pub fn need_changed_files(
    nix: &crate::config::NixConfig,
    context: &crate::config::RunContext,
    default_branch: &str,
) -> bool {
    let matching = crate::changed_files::ChangedFiles::Unknown;
    !context.is_push_to(default_branch)
        && nix.when.values().any(|condition| {
            condition.paths.is_some() && condition.skip(context, &matching).is_none()
        })
}

pub fn check_names(
    nix: &crate::config::NixConfig,
    discovered: &[crate::nix::DiscoveredNixJob],
    system: crate::NixSystem,
) -> Result<(), crate::config::ConfigError> {
    if !nix.should_evaluate_system(system) {
        assert!(discovered.is_empty(), "only an evaluated system has outputs");
        return Ok(());
    }
    let outputs: Vec<String> = nix
        .when
        .keys()
        .filter(|output| !output.names_other_system(system))
        .filter(|output| !discovered.iter().any(|job| output.names_output(&job.flake_attr, system)))
        .map(|output| format!("{:?}", output.as_str()))
        .collect();
    if outputs.is_empty() {
        Ok(())
    } else {
        Err(crate::config::ConfigError::UnknownWhenOutputs { outputs, system })
    }
}

#[must_use]
pub fn skips(
    nix: &crate::config::NixConfig,
    discovered: &[crate::nix::DiscoveredNixJob],
    system: crate::NixSystem,
    context: &crate::config::RunContext,
    default_branch: &str,
    changed_files: &crate::changed_files::ChangedFiles,
) -> Skips {
    if context.is_push_to(default_branch) {
        return Skips::new();
    }
    discovered
        .iter()
        .filter_map(|job| {
            let condition = nix.condition_for(&job.flake_attr, system)?;
            Some((job.job_name.clone(), condition.skip(context, changed_files)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    const SYSTEM: crate::NixSystem = crate::NixSystem::X86_64Linux;

    fn nix(toml: &str) -> crate::config::NixConfig {
        crate::config::CiConfig::parse_toml(toml).unwrap().nix
    }

    fn output(root: &str, name: &str) -> crate::nix::DiscoveredNixJob {
        let flake_attr = format!("{root}.{SYSTEM}.{name}");
        let is_check = root == "checks";
        crate::nix::DiscoveredNixJob {
            job_name: if is_check { name.to_owned() } else { flake_attr.clone() },
            short_name: name.to_owned(),
            flake_attr,
            drv_path: format!("/nix/store/{}-{name}.drv", "a".repeat(32)),
            derivation_name: name.to_owned(),
            system: SYSTEM,
            outputs: std::collections::BTreeMap::new(),
            cache_status: crate::nix::EvalCacheStatus::NotBuilt,
            rebuild: false,
            timeout_secs: None,
            required_system_features: Vec::new(),
            eval_stats: None,
        }
    }

    fn known(files: &[&str]) -> crate::changed_files::ChangedFiles {
        crate::changed_files::ChangedFiles::Known(files.iter().map(|&file| file.into()).collect())
    }

    fn schedule(ref_name: &str) -> crate::config::RunContext {
        crate::config::RunContext {
            event: crate::config::TriggerEvent::Schedule,
            ..crate::config::RunContext::push(ref_name)
        }
    }

    const CONDITIONS: &str = r#"
[nix.when."checks.{system}.quickstart"]
event = ["push", "schedule"]
branch = ["main"]
[nix.when.worker]
paths = ["worker/**", "!**/*.md"]
[nix.when."packages.{system}.image"]
event = ["push"]
paths = ["image/**"]
"#;

    #[test]
    fn a_check_is_skipped_for_the_first_condition_that_the_run_does_not_meet() {
        let nix = nix(CONDITIONS);
        let discovered = [
            output("checks", "lint"),
            output("checks", "quickstart"),
            output("checks", "worker"),
            output("packages", "image"),
        ];
        let image = "packages.x86_64-linux.image";
        let pull = crate::config::RunContext::pull_request("refs/pull/7/head");
        let push = crate::config::RunContext::push;
        let unknown = crate::changed_files::ChangedFiles::Unknown;
        for (context, changed, expected) in [
            (&pull, known(&["docs/a.md"]), "image=event quickstart=event worker=paths"),
            (&pull, known(&["worker/a.md"]), "image=event quickstart=event worker=paths"),
            (&pull, known(&["worker/a.rs"]), "image=event quickstart=event"),
            (&pull, unknown.clone(), "image=event quickstart=event"),
            (
                &push("refs/heads/dev"),
                known(&["docs/a.md"]),
                "image=paths quickstart=branch worker=paths",
            ),
            (&push("refs/heads/dev"), unknown.clone(), "quickstart=branch"),
            (&push("refs/heads/main"), known(&["docs/a.md"]), ""),
            (&schedule("refs/heads/main"), unknown.clone(), "image=event"),
            (&schedule("refs/heads/dev"), unknown, "image=event quickstart=branch"),
        ] {
            let skips = crate::check_conditions::skips(
                &nix,
                &discovered,
                SYSTEM,
                context,
                "main",
                &changed,
            );
            let shown: Vec<String> = skips
                .iter()
                .map(|(name, skip)| {
                    format!("{}={}", if name == image { "image" } else { name }, skip.as_str())
                })
                .collect();
            assert_eq!(shown.join(" "), expected, "{context:?} {changed:?}");
        }
    }

    #[test]
    fn changed_files_are_needed_only_when_they_can_decide() {
        let nix = nix(CONDITIONS);
        let needed = |nix: &crate::config::NixConfig, context: &crate::config::RunContext| {
            crate::check_conditions::need_changed_files(nix, context, "main")
        };
        let pull = crate::config::RunContext::pull_request("refs/pull/7/head");
        assert!(needed(&nix, &pull));
        assert!(needed(&nix, &crate::config::RunContext::push("refs/heads/dev")));
        assert!(!needed(&nix, &crate::config::RunContext::push("refs/heads/main")));
        let main_only = self::nix("[nix.when.image]\nevent = [\"push\"]\npaths = [\"a\"]\n");
        assert!(!needed(&main_only, &pull));
    }

    #[test]
    fn a_condition_must_name_a_check_or_extra_output_of_the_evaluated_system() {
        let discovered = [output("checks", "lint"), output("packages", "image")];
        let check = |name: &str| {
            let nix = nix(&format!("[nix.when.{name:?}]\nevent = [\"push\"]\n"));
            crate::check_conditions::check_names(&nix, &discovered, SYSTEM)
        };
        for name in [
            "lint",
            "checks.{system}.lint",
            "checks.x86_64-linux.lint",
            "packages.{system}.image",
            "checks.aarch64-darwin.ios",
        ] {
            assert_eq!(check(name), Ok(()), "{name}");
        }
        for name in ["lnt", "checks.{system}.image", "checks.x86_64-linux.ios"] {
            assert_eq!(
                check(name).unwrap_err().to_string(),
                format!(
                    "nix.when names {name:?}, but the flake has no such check or extra output for \
                     x86_64-linux"
                )
            );
        }
    }

    #[test]
    fn a_system_that_is_not_evaluated_has_no_unknown_names() {
        let nix =
            nix("[nix]\nsystems = [\"aarch64-linux\"]\n[nix.when.lint]\nevent = [\"push\"]\n");
        let check = |system| crate::check_conditions::check_names(&nix, &[], system);
        assert_eq!(check(SYSTEM), Ok(()));
        assert!(check(crate::NixSystem::Aarch64Linux).is_err());
    }
}
