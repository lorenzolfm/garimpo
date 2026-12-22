#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exemption {
    pub deploy: String,
    pub job: String,
    pub reason: String,
}

fn applies_to(context: &crate::config::RunContext, default_branch: &str) -> bool {
    match context.event {
        crate::config::TriggerEvent::PullRequest => true,
        crate::config::TriggerEvent::Push => context.branch_name() == Some(default_branch),
        crate::config::TriggerEvent::Tag
        | crate::config::TriggerEvent::WorkflowDispatch
        | crate::config::TriggerEvent::Schedule
        | crate::config::TriggerEvent::Comment => false,
    }
}

fn steps_of_push<'a>(
    config: &'a crate::config::CiConfig,
    default_branch: &str,
) -> Result<Vec<&'a crate::config::StepConfig>, String> {
    let push = crate::config::RunContext::push(format!("refs/heads/{default_branch}"));
    let order = config
        .topological_order()
        .map_err(|error| format!("invalid ci.toml step ordering: {error}"))?;
    let mut left_out = std::collections::BTreeSet::new();
    let mut steps = Vec::with_capacity(order.len());
    for index in order {
        let step = &config.steps[index];
        if step.matches_context(&push) && !step.needs.iter().any(|need| left_out.contains(need)) {
            steps.push(step);
        } else {
            left_out.insert(&step.name);
        }
    }
    assert_eq!(steps.len() + left_out.len(), config.steps.len());
    Ok(steps)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Gate<'a> {
    Step(&'a str),
    Output(&'a str),
}

fn waits_for<'a>(
    deploy: &'a crate::config::StepConfig,
    steps: &std::collections::BTreeMap<&'a str, &'a crate::config::StepConfig>,
    aliases: &std::collections::BTreeMap<&'a str, &'a str>,
) -> std::collections::BTreeSet<Gate<'a>> {
    let mut waited = std::collections::BTreeSet::new();
    let mut pending = vec![deploy];
    while let Some(step) = pending.pop() {
        for need in &step.needs {
            let Some(&needed) = steps.get(need.as_str()) else {
                if let Some(&output) = aliases.get(need.as_str()) {
                    waited.insert(Gate::Output(output));
                }
                continue;
            };
            if waited.insert(Gate::Step(needed.name.as_str()))
                && needed.when.status == crate::config::StepWhenStatus::OnSuccess
                && !needed.allow_failure
            {
                pending.push(needed);
            }
        }
    }
    assert!(
        !waited.contains(&Gate::Step(deploy.name.as_str())),
        "ci.toml steps have no dependency cycle"
    );
    waited
}

fn run_after<'a>(
    deploy: &'a crate::config::StepConfig,
    ordered: &[&'a crate::config::StepConfig],
) -> std::collections::BTreeSet<&'a str> {
    let mut after = std::collections::BTreeSet::from([deploy.name.as_str()]);
    for step in ordered {
        if step.needs.iter().any(|need| after.contains(need.as_str())) {
            after.insert(step.name.as_str());
        }
    }
    after
}

pub fn check(
    config: &crate::config::CiConfig,
    discovered: &[crate::nix::DiscoveredNixJob],
    context: &crate::config::RunContext,
    default_branch: &str,
) -> Result<Vec<Exemption>, String> {
    if !applies_to(context, default_branch) {
        return Ok(Vec::new());
    }
    let ordered = steps_of_push(config, default_branch)?;
    let steps: std::collections::BTreeMap<&str, &crate::config::StepConfig> =
        ordered.iter().map(|&step| (step.name.as_str(), step)).collect();
    let aliases = crate::nix::job_aliases(discovered);
    let runs_after_success = |step: &&&crate::config::StepConfig| {
        step.when.status != crate::config::StepWhenStatus::OnFailure
    };

    let mut exemptions = Vec::new();
    let mut problems = Vec::new();
    for deploy in ordered.iter().filter(runs_after_success).filter(|step| !step.secrets.is_empty())
    {
        let waited = waits_for(deploy, &steps, &aliases);
        let after = run_after(deploy, &ordered);
        let mut missing = Vec::new();
        let mut judge = |job: &str, exempt: Option<&crate::config::ExemptReason>| match exempt {
            Some(reason) => exemptions.push(Exemption {
                deploy: deploy.name.as_str().to_owned(),
                job: job.to_owned(),
                reason: reason.as_str().to_owned(),
            }),
            None => missing.push(format!("`{job}`")),
        };
        for job in discovered {
            let name = job.job_name.as_str();
            if !waited.contains(&Gate::Output(name)) {
                judge(name, config.nix.deploy_gate_exemption(&job.flake_attr, job.system));
            }
        }
        for step in ordered.iter().filter(runs_after_success) {
            let name = step.name.as_str();
            if !waited.contains(&Gate::Step(name)) && !after.contains(name) {
                judge(name, step.deploy_gate_exempt.as_ref());
            }
        }
        if !missing.is_empty() {
            problems.push(format!(
                "ci.toml step `{}` has secrets and runs on a push to `{default_branch}`, but it \
                 does not need {}.",
                deploy.name,
                missing.join(", ")
            ));
        }
    }
    if problems.is_empty() {
        return Ok(exemptions);
    }
    problems.push(
        "Add each job to the step's `needs`. If a job must not hold back a deploy, give the reason \
         in its `deploy_gate_exempt`, or under `[nix.deploy_gate_exempt]` for a flake output."
            .to_owned(),
    );
    Err(problems.join(" "))
}

#[cfg(test)]
mod tests {
    const SYSTEM: crate::NixSystem = crate::NixSystem::X86_64Linux;

    fn output(job_name: &str, flake_attr: &str) -> crate::nix::DiscoveredNixJob {
        let short_name = flake_attr.rsplit('.').next().unwrap();
        crate::nix::DiscoveredNixJob {
            job_name: job_name.to_owned(),
            short_name: short_name.to_owned(),
            flake_attr: flake_attr.to_owned(),
            drv_path: format!("/nix/store/{}-{short_name}.drv", "a".repeat(32)),
            derivation_name: short_name.to_owned(),
            system: SYSTEM,
            outputs: std::collections::BTreeMap::new(),
            cache_status: crate::nix::EvalCacheStatus::NotBuilt,
            rebuild: false,
            timeout_secs: None,
            required_system_features: Vec::new(),
            eval_stats: None,
        }
    }

    fn discovered() -> Vec<crate::nix::DiscoveredNixJob> {
        vec![
            output("clippy", "checks.x86_64-linux.clippy"),
            output("test", "checks.x86_64-linux.test"),
            output("packages.x86_64-linux.image", "packages.x86_64-linux.image"),
        ]
    }

    fn check_in(
        context: &crate::config::RunContext,
        toml: &str,
    ) -> Result<Vec<crate::deploy_gates::Exemption>, String> {
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        crate::deploy_gates::check(&config, &discovered(), context, "main")
    }

    fn check(toml: &str) -> Result<Vec<crate::deploy_gates::Exemption>, String> {
        check_in(&crate::config::RunContext::push("refs/heads/main"), toml)
    }

    fn deploy(needs: &str, rest: &str) -> String {
        format!(
            "{rest}\n[[steps]]\nname = \"deploy\"\ncommand = \"true\"\nsecrets = [\"TOKEN\"]\n\
             when = {{ event = [\"push\"], branch = [\"main\"] }}\nneeds = [{needs}]\n"
        )
    }

    const LINT: &str = "[[steps]]\nname = \"lint\"\ncommand = \"true\"\n";
    const ALL: &str = r#""clippy", "test", "image", "lint""#;

    #[test]
    fn rejects_a_deploy_that_misses_a_check_or_a_step_and_names_it() {
        assert_eq!(check(&deploy(ALL, LINT)), Ok(Vec::new()));
        let full_names = r#""checks.x86_64-linux.clippy", "test", "packages.x86_64-linux.image""#;
        assert_eq!(check(&deploy(&format!("{full_names}, \"lint\""), LINT)), Ok(Vec::new()));

        let error = check(&deploy(r#""clippy", "image", "lint""#, LINT)).unwrap_err();
        assert!(
            error.starts_with(
                "ci.toml step `deploy` has secrets and runs on a push to `main`, but it does not \
                 need `test`. Add"
            ),
            "{error}"
        );
        let error = check(&deploy(r#""clippy", "test""#, LINT)).unwrap_err();
        assert!(error.contains("need `packages.x86_64-linux.image`, `lint`."), "{error}");
    }

    #[test]
    fn accepts_an_exempt_job_and_reports_its_reason() {
        let exempt = format!(
            "[nix.deploy_gate_exempt]\n\"packages.{{system}}.image\" = \"only for fuzzing\"\n\
             {LINT}deploy_gate_exempt = \"advice only\"\n"
        );
        let exemptions = check(&deploy(r#""clippy", "test""#, &exempt)).unwrap();
        let found: Vec<(&str, &str, &str)> = exemptions
            .iter()
            .map(|found| (found.deploy.as_str(), found.job.as_str(), found.reason.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("deploy", "packages.x86_64-linux.image", "only for fuzzing"),
                ("deploy", "lint", "advice only"),
            ]
        );
        let error = check(&deploy(r#""clippy""#, &exempt)).unwrap_err();
        assert!(error.contains("does not need `test`."), "{error}");
        assert_eq!(check(&deploy(ALL, &exempt)), Ok(Vec::new()));
    }

    #[test]
    fn counts_only_the_steps_of_a_push_to_the_default_branch() {
        let others = format!(
            "{LINT}\n[[steps]]\nname = \"pr-only\"\ncommand = \"true\"\n\
             when.event = [\"pull_request\"]\n\
             [[steps]]\nname = \"after-pr-only\"\ncommand = \"true\"\nneeds = [\"pr-only\"]\n\
             [[steps]]\nname = \"nightly\"\ncommand = \"true\"\nsecrets = [\"TOKEN\"]\n\
             when.event = [\"schedule\"]\n\
             [[steps]]\nname = \"announce\"\ncommand = \"true\"\nneeds = [\"deploy\"]\n"
        );
        assert_eq!(check(&deploy(ALL, &others)), Ok(Vec::new()));

        let by_path = format!(
            "{LINT}[[steps]]\nname = \"ios\"\ncommand = \"true\"\nwhen.paths = [\"ios/**\"]\n"
        );
        let error = check(&deploy(ALL, &by_path)).unwrap_err();
        assert!(error.contains("does not need `ios`."), "{error}");
    }

    #[test]
    fn waits_through_a_step_only_if_a_failure_stops_that_step() {
        let gate = |extra: &str| {
            let step = "[[steps]]\nname = \"gate\"\ncommand = \"true\"\n";
            deploy(r#""gate""#, &format!("{LINT}{step}needs = [{ALL}]\n{extra}\n"))
        };
        assert_eq!(check(&gate("")), Ok(Vec::new()));
        for extra in ["when.status = \"always\"", "allow_failure = true"] {
            let error = check(&gate(extra)).unwrap_err();
            assert!(error.contains("need `clippy`, `test`,"), "{extra}: {error}");
        }
    }

    #[test]
    fn two_deploys_must_be_ordered_or_exempt() {
        let publish = |rest: &str| {
            format!(
                "{LINT}[[steps]]\nname = \"publish\"\ncommand = \"true\"\nsecrets = [\"TOKEN\"]\n\
                 {rest}\n"
            )
        };
        let after = publish(&format!("needs = [{ALL}, \"deploy\"]"));
        assert_eq!(check(&deploy(ALL, &after)), Ok(Vec::new()));
        let error = check(&deploy(ALL, &publish(&format!("needs = [{ALL}]")))).unwrap_err();
        assert!(error.contains("step `deploy` has secrets"), "{error}");
        assert!(error.contains("step `publish` has secrets"), "{error}");
    }

    #[test]
    fn fails_the_pull_request_that_breaks_the_rule_but_no_unrelated_run() {
        let broken = deploy(r#""clippy""#, LINT);
        let inputs = std::collections::BTreeMap::new();
        for (context, rejected) in [
            (crate::config::RunContext::push("refs/heads/main"), true),
            (crate::config::RunContext::pull_request("refs/pull/7/head"), true),
            (crate::config::RunContext::push("refs/heads/feature"), false),
            (crate::config::RunContext::push("refs/tags/main"), false),
            (crate::config::RunContext::workflow_dispatch("refs/heads/main", inputs), false),
        ] {
            assert_eq!(check_in(&context, &broken).is_err(), rejected, "{context:?}");
        }
    }

    #[test]
    fn a_need_names_the_step_before_the_output_with_the_same_last_name() {
        let image = "[[steps]]\nname = \"image\"\ncommand = \"true\"\n";
        let error = check(&deploy(r#""clippy", "test", "image""#, image)).unwrap_err();
        assert!(error.contains("does not need `packages.x86_64-linux.image`."), "{error}");
        let both = r#""clippy", "test", "image", "packages.x86_64-linux.image""#;
        assert_eq!(check(&deploy(both, image)), Ok(Vec::new()));
    }

    #[test]
    fn leaves_out_steps_that_run_only_after_a_failure() {
        let report = |secrets: &str| {
            format!(
                "{LINT}[[steps]]\nname = \"report\"\ncommand = \"true\"\nneeds = [\"test\"]\n\
                 when.status = \"on_failure\"\n{secrets}\n"
            )
        };
        assert_eq!(check(&deploy(ALL, &report(""))), Ok(Vec::new()));
        assert_eq!(check(&deploy(ALL, &report("secrets = [\"TOKEN\"]"))), Ok(Vec::new()));
        assert!(check(&deploy(r#""clippy", "image", "lint""#, &report(""))).is_err());
    }
}
