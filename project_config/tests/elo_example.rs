const ELO_CONFIG: &str = include_str!("../../examples/elo-garimpo.toml");

#[test]
fn elo_example_parses_all_seven_fuzz_targets_and_mutation_config() {
    let config = project_config::parse(ELO_CONFIG).unwrap();

    assert_eq!(config.project().slug(), "elo");
    assert_eq!(config.project().repo_url(), "https://github.com/lorenzolfm/elo");
    assert_eq!(config.project().default_branch(), "main");
    assert_eq!(config.project().description(), Some("A Bitcoin node daemon"));

    assert!(!config.triggers().on_push());
    assert!(!config.triggers().on_pull_request());
    assert_eq!(config.triggers().branches(), ["main"]);

    let fuzz_names: Vec<&str> =
        config.fuzz_targets().iter().map(project_config::FuzzTarget::name).collect();
    assert_eq!(
        fuzz_names,
        vec!["machines", "compact_size", "frame", "headers", "version", "block", "utxo"],
    );

    let expected_durations = [3600, 300, 1800, 1800, 1800, 3600, 3600];
    for (target, expected_duration) in config.fuzz_targets().iter().zip(expected_durations) {
        assert_eq!(target.image(), "ghcr.io/lorenzolfm/elo-fuzz:main");
        assert_eq!(target.binary(), format!("/targets/{}", target.name()));
        assert_eq!(target.nix_flake_attr(), Some("elo-fuzz-image"));
        assert_eq!(target.seed_corpus_dir(), Some(format!("/corpus/{}", target.name())).as_deref());
        assert_eq!(target.max_len(), Some(4096));
        assert_eq!(target.timeout_seconds(), Some(30));
        assert_eq!(target.default_duration_seconds(), expected_duration);
        assert_eq!(target.cpu_millicores(), 1000);
        assert_eq!(target.memory_mib(), 1024);
        assert!(target.idle_eligible());
        assert!(target.stop_on_crash());
    }

    assert_eq!(config.mutation_targets().len(), 1);
    let mutation = &config.mutation_targets()[0];
    assert_eq!(mutation.name(), "elo-mutants");
    assert_eq!(mutation.image(), "ghcr.io/lorenzolfm/elo-mutants:main");
    assert_eq!(mutation.nix_flake_attr(), None);
    assert_eq!(mutation.tool(), project_config::MutationTool::CargoMutants);
    assert_eq!(mutation.package(), Some("elo"));
    assert_eq!(mutation.scope(), ["--jobs", "1", "--", "--test-threads=2"]);
    assert_eq!(mutation.default_duration_seconds(), 7200);
    assert_eq!(mutation.default_overrun_policy(), project_config::OverrunPolicy::AllowOverrun);
    assert_eq!(mutation.cpu_millicores(), 2000);
    assert_eq!(mutation.memory_mib(), 2560);
}

const GARIMPO_CONFIG: &str = include_str!("../../garimpo.toml");

#[test]
fn garimpo_manifest_parses_expanded_mutation_targets_and_advisory_diff() {
    let config = project_config::parse(GARIMPO_CONFIG).unwrap();
    assert_eq!(config.project().slug(), "garimpo");
    assert_eq!(config.mutation_targets().len(), 1);
    let mutation = &config.mutation_targets()[0];
    assert_eq!(mutation.name(), "garimpo-mutants");
    assert_eq!(mutation.memory_mib(), 4096);
    assert!(mutation.scope().windows(2).any(|pair| pair == ["--package", "garimpo-cli"]));
    assert!(mutation.scope().windows(2).any(|pair| pair == ["--package", "garimpo-worker"]));
    assert!(mutation.scope().windows(2).any(|pair| pair == ["--jobs", "2"]));
    let diff = config.mutation_diff().expect("advisory mutation_diff configured");
    assert!(diff.enabled());
    assert_eq!(diff.target(), "garimpo-mutants");
    assert!(!diff.fail_on_survivor());
}
