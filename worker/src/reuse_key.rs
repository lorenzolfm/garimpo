use sha2::Digest as _;

const VERSION: &str = "garimpo-reuse-key-v1";
const CACHE_STATUS_FIELD: &str = "cache_status";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Context<'a> {
    pub(crate) base_sha: Option<&'a str>,
    pub(crate) publishes_builds: bool,
}

impl<'a> Context<'a> {
    pub(crate) fn new(run: &'a crate::proto::Run, project: &crate::proto::Project) -> Self {
        Self { base_sha: run.base_sha.as_deref(), publishes_builds: project.cache_name.is_some() }
    }
}

#[derive(serde::Serialize)]
struct KeyedBuild<'a> {
    version: &'static str,
    build: &'a serde_json::Map<String, serde_json::Value>,
    required_labels: &'a [String],
}

#[derive(serde::Serialize)]
struct KeyedStep<'a> {
    version: &'static str,
    step: &'a crate::config::StepConfig,
    required_labels: &'a [String],
    base_sha: Option<&'a str>,
}

fn digest(definition: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(definition)
        .map_err(|error| format!("could not hash the job definition: {error}"))?;
    assert_ne!(bytes.len(), 0);
    Ok(sha2::Sha256::digest(bytes).to_vec())
}

pub(crate) fn of_build(spec_json: &str, required_labels: &[String]) -> Result<Vec<u8>, String> {
    let mut build: serde_json::Map<String, serde_json::Value> = serde_json::from_str(spec_json)
        .map_err(|error| format!("could not read the build definition: {error}"))?;
    let removed = build.remove(CACHE_STATUS_FIELD);
    assert!(removed.is_some(), "a Nix build says where its outputs are");
    digest(&KeyedBuild { version: VERSION, build: &build, required_labels })
}

fn publishes(step: &crate::config::StepConfig, context: Context<'_>) -> bool {
    let crate::config::StepAction::Command(command) = &step.action else {
        return false;
    };
    let argv = match command {
        crate::config::CommandSpec::Shell(_) => return false,
        crate::config::CommandSpec::Argv { program, args } => {
            std::iter::once(program).chain(args).cloned().collect::<Vec<String>>()
        },
    };
    context.publishes_builds
        && match crate::cache_push::extract_nix_invocation(&argv).kind {
            crate::cache_push::NixCommandKind::FlakeCheck { .. }
            | crate::cache_push::NixCommandKind::Build { .. } => true,
            crate::cache_push::NixCommandKind::Other => false,
        }
}

pub(crate) fn of_step(
    step: &crate::config::StepConfig,
    required_labels: &[String],
    context: Context<'_>,
) -> Result<Option<Vec<u8>>, String> {
    let must_run = !step.secrets.is_empty()
        || !step.artifacts.is_empty()
        || step.when.status != crate::config::StepWhenStatus::OnSuccess
        || publishes(step, context);
    if must_run {
        return Ok(None);
    }
    digest(&KeyedStep { version: VERSION, step, required_labels, base_sha: context.base_sha })
        .map(Some)
}

#[cfg(test)]
mod tests {
    const PLAIN: crate::reuse_key::Context<'static> =
        crate::reuse_key::Context { base_sha: Some("base"), publishes_builds: false };

    fn step_key(toml: &str, context: crate::reuse_key::Context<'_>) -> Option<Vec<u8>> {
        let config = crate::config::CiConfig::parse_toml(&format!(
            "[[steps]]\nname = \"needed\"\ncommand = \"true\"\n[[steps]]\nname = \"lint\"\n{toml}\n"
        ))
        .unwrap();
        crate::reuse_key::of_step(&config.steps[1], &["nix".to_owned()], context).unwrap()
    }

    #[test]
    fn the_key_of_a_step_covers_its_whole_definition() {
        let base = "command = \"cargo clippy\"";
        let key = step_key(base, PLAIN).unwrap();
        assert_eq!(key.len(), 32);
        assert_eq!(step_key(base, PLAIN), Some(key.clone()));
        let mut seen = std::collections::BTreeSet::from([key.clone()]);
        for changed in [
            "command = \"cargo clippy --all\"",
            "command = [\"cargo\", \"clippy\"]",
            "command = \"cargo clippy\"\nenv = { RUST_LOG = \"debug\" }",
            "command = \"cargo clippy\"\ntimeout_secs = 60",
            "command = \"cargo clippy\"\nallow_failure = true",
            "command = \"cargo clippy\"\nlabels = [\"macbook\"]",
            "command = \"cargo clippy\"\nneeds = [\"needed\"]",
            "command = \"cargo clippy\"\nsandbox = \"read_only\"",
            "command = \"cargo clippy\"\nwhen.paths = [\"src/**\"]",
        ] {
            assert!(seen.insert(step_key(changed, PLAIN).unwrap()), "{changed}");
        }
        let other_base = crate::reuse_key::Context { base_sha: Some("other"), ..PLAIN };
        assert!(seen.insert(step_key(base, other_base).unwrap()));
        let config =
            crate::config::CiConfig::parse_toml(&format!("[[steps]]\nname = \"lint\"\n{base}\n"))
                .unwrap();
        let other_labels =
            crate::reuse_key::of_step(&config.steps[0], &["deploy".to_owned()], PLAIN).unwrap();
        assert!(seen.insert(other_labels.unwrap()));
    }

    #[test]
    fn a_step_that_others_need_to_see_run_gets_no_key() {
        for toml in [
            "command = \"deploy\"\nsecrets = [\"TOKEN\"]",
            "command = \"build\"\nartifacts = [\"out/*\"]",
            "command = \"notify\"\nneeds = [\"needed\"]\nwhen.status = \"always\"",
            "command = \"notify\"\nneeds = [\"needed\"]\nwhen.status = \"on_failure\"",
        ] {
            assert_eq!(step_key(toml, PLAIN), None, "{toml}");
        }

        let publishing = crate::reuse_key::Context { publishes_builds: true, ..PLAIN };
        for (toml, published) in [
            ("command = [\"nix\", \"build\", \".#web\"]", true),
            ("command = [\"nix\", \"flake\", \"check\"]", true),
            ("command = [\"nix\", \"fmt\"]", false),
            ("command = \"nix build .#web\"", false),
            ("nix_run = \".#lint\"", false),
        ] {
            assert!(step_key(toml, PLAIN).is_some(), "{toml}");
            assert_eq!(step_key(toml, publishing).is_none(), published, "{toml}");
        }
    }

    #[test]
    fn the_key_of_a_build_ignores_only_where_its_outputs_are() {
        let build = |drv: &str, cache_status: &str| {
            let spec = serde_json::json!({ "drv_path": drv, "cache_status": cache_status });
            crate::reuse_key::of_build(&spec.to_string(), &["nix".to_owned()]).unwrap()
        };
        let key = build("/nix/store/a.drv", "not_built");
        assert_eq!(key.len(), 32);
        assert_eq!(build("/nix/store/a.drv", "local"), key);
        assert_ne!(build("/nix/store/b.drv", "not_built"), key);
        let spec = r#"{"drv_path":"/nix/store/a.drv","cache_status":"local"}"#;
        assert_ne!(crate::reuse_key::of_build(spec, &["deploy".to_owned()]).unwrap(), key);
    }
}
