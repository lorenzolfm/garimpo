#[cfg(test)]
fn fuzz_directory() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

#[cfg(test)]
fn names_in(directory: &std::path::Path) -> std::collections::BTreeSet<String> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[cfg(test)]
fn targets() -> std::collections::BTreeSet<String> {
    fuzz::TARGETS.iter().map(|(name, _)| (*name).to_owned()).collect()
}

#[test]
fn each_input_of_each_corpus_runs_through_its_target_without_a_panic() {
    for (name, run) in fuzz::TARGETS {
        let corpus = fuzz_directory().join("corpus").join(name);
        let inputs = names_in(&corpus);
        assert!(!inputs.is_empty(), "{}: a target's corpus holds an input", corpus.display());
        for input in inputs {
            let path = corpus.join(&input);
            assert!(path.is_file(), "{}: a corpus holds files only", path.display());
            let bytes =
                std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let ran = std::panic::catch_unwind(|| run(&bytes));
            assert!(ran.is_ok(), "{}: the input panicked {name}", path.display());
        }
    }
}

#[test]
fn each_target_has_a_corpus_and_a_libfuzzer_binary_and_nothing_else_does() {
    let names = targets();
    assert_eq!(names.len(), fuzz::TARGETS.len(), "each target name in TARGETS is distinct");
    assert!(!names.contains("all"), "all is reserved by dev fuzz");

    let corpora = names_in(&fuzz_directory().join("corpus"));
    assert_eq!(corpora, names);

    let binaries: std::collections::BTreeSet<String> =
        names_in(&fuzz_directory().join("fuzz_targets"))
            .into_iter()
            .map(|file| {
                file.strip_suffix(".rs")
                    .unwrap_or_else(|| panic!("{file}: a target is Rust"))
                    .to_owned()
            })
            .collect();
    assert_eq!(binaries, names);

    for name in &names {
        let path = fuzz_directory().join("fuzz_targets").join(format!("{name}.rs"));
        let body = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let expected = format!(
            "#![no_main]\n\nlibfuzzer_sys::fuzz_target!(|data: &[u8]| fuzz::{name}::run(data));\n"
        );
        assert_eq!(body, expected, "{}: binary calls its own target", path.display());
    }

    let manifest = std::fs::read_to_string(fuzz_directory().join("Cargo.toml"))
        .unwrap_or_else(|error| panic!("fuzz/Cargo.toml: {error}"));
    let listed: std::collections::BTreeSet<String> = manifest
        .split("[[bin]]")
        .skip(1)
        .map(|section| {
            let name = section
                .lines()
                .find_map(|line| line.strip_prefix("name = \""))
                .and_then(|name| name.strip_suffix('"'))
                .unwrap_or_else(|| panic!("a [[bin]] without a name:{section}"));
            let path = format!("path = \"fuzz_targets/{name}.rs\"");
            assert!(section.lines().any(|line| line == path), "{name}: {path}");
            for setting in [
                "test = false",
                "doc = false",
                "bench = false",
                "required-features = [\"libfuzzer\"]",
            ] {
                assert!(section.lines().any(|line| line == setting), "{name}: missing {setting}");
            }
            name.to_owned()
        })
        .collect();
    assert_eq!(listed, names);
}

#[test]
fn full_manifest_seed_exercises_dictionary_and_triage() {
    let path = fuzz_directory().join("corpus/garimpo_toml/full_valid_with_triage");
    let raw = std::fs::read_to_string(path).unwrap();
    let config = project_config::parse(&raw).unwrap();
    assert_eq!(config.fuzz_targets()[0].dictionary(), Some("/dict/parser.dict"));
    assert_eq!(config.mutation_triage().priority_path_prefixes(), ["src/auth", "src/parser"]);
}

#[test]
fn garimpo_manifest_lists_every_fuzz_target_and_matches_image_layout() {
    let manifest_path = fuzz_directory().join("..").join("garimpo.toml");
    let raw = std::fs::read_to_string(&manifest_path)
        .unwrap_or_else(|error| panic!("{}: {error}", manifest_path.display()));
    let config = project_config::parse(&raw)
        .unwrap_or_else(|error| panic!("{}: {error}", manifest_path.display()));

    assert_eq!(config.project().slug(), "garimpo");
    assert_eq!(config.project().repo_url(), "https://github.com/lorenzolfm/garimpo");
    assert_eq!(config.project().default_branch(), "main");

    let expected_names = targets();
    let configured_names: std::collections::BTreeSet<String> =
        config.fuzz_targets().iter().map(|target| target.name().to_owned()).collect();
    assert_eq!(configured_names, expected_names);

    for target in config.fuzz_targets() {
        assert_eq!(target.image(), "ghcr.io/lorenzolfm/garimpo-fuzz:main");
        assert_eq!(target.binary(), format!("/targets/{}", target.name()));
        assert_eq!(target.nix_flake_attr(), Some("fuzzImage"));
        assert_eq!(target.seed_corpus_dir(), Some(format!("/corpus/{}", target.name())).as_deref());
    }

    let dict_dir = fuzz_directory().join("dict");
    let disk_dicts = names_in(&dict_dir);
    assert!(!disk_dicts.is_empty(), "{}: fuzz/dict/ must contain dictionaries", dict_dir.display());
    for file_name in &disk_dicts {
        let target_name = file_name
            .strip_suffix(".dict")
            .unwrap_or_else(|| panic!("{file_name}: dictionary files must end with .dict"));
        assert!(
            expected_names.contains(target_name),
            "{file_name}: dictionary must correspond to a fuzz target"
        );
        let disk_path = dict_dir.join(file_name);
        assert!(disk_path.is_file(), "{}: dictionary must be a regular file", disk_path.display());
        let contents = std::fs::read_to_string(&disk_path)
            .unwrap_or_else(|error| panic!("{}: {error}", disk_path.display()));
        assert!(
            !contents.trim().is_empty(),
            "{}: dictionary file must not be empty",
            disk_path.display()
        );
    }
    for target in config.fuzz_targets() {
        if let Some(dict_path) = target.dictionary() {
            let expected_path = format!("/dict/{}.dict", target.name());
            assert_eq!(
                dict_path,
                expected_path,
                "{}: dictionary path must match /dict/<target>.dict",
                target.name()
            );
            let file_name = format!("{}.dict", target.name());
            assert!(
                disk_dicts.contains(&file_name),
                "{}: configured dictionary must exist in fuzz/dict/",
                dict_dir.join(&file_name).display()
            );
        }
    }

    assert_eq!(config.mutation_targets().len(), 1);
    let mutation = &config.mutation_targets()[0];
    assert_eq!(mutation.name(), "garimpo-mutants");
    assert_eq!(mutation.tool(), project_config::MutationTool::CargoMutants);
    assert_eq!(mutation.image(), "ghcr.io/lorenzolfm/garimpo-mutants:main");
    assert_eq!(mutation.nix_flake_attr(), Some("mutantsImage"));
    assert_eq!(mutation.default_overrun_policy(), project_config::OverrunPolicy::AllowOverrun);
}
