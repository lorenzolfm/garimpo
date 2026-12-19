#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitTemplate {
    Nix,
    Rust,
    Node,
    Minimal,
}

impl InitTemplate {
    pub const ALL: [Self; 4] = [Self::Nix, Self::Rust, Self::Node, Self::Minimal];

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "nix" => Some(Self::Nix),
            "rust" => Some(Self::Rust),
            "node" => Some(Self::Node),
            "minimal" => Some(Self::Minimal),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nix => "nix",
            Self::Rust => "rust",
            Self::Node => "node",
            Self::Minimal => "minimal",
        }
    }
}

impl std::fmt::Display for InitTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitArgs {
    pub dir: std::path::PathBuf,
    pub template: Option<InitTemplate>,
    pub project_config: bool,
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectionResult {
    pub template: InitTemplate,
    pub nix_preferred_over_cargo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitOutcome {
    pub template: InitTemplate,
    pub detected_from_repo: bool,
    pub nix_preferred_over_cargo: bool,
    pub written_paths: Vec<std::path::PathBuf>,
}

#[derive(Debug)]
pub enum InitError {
    DirectoryNotFound(std::path::PathBuf),
    NotADirectory(std::path::PathBuf),
    AlreadyExists(std::path::PathBuf),
    InvalidGeneratedCiConfig(crate::config::ConfigError),
    InvalidGeneratedProjectConfig(project_config::ParseError),
    Io { path: std::path::PathBuf, source: std::io::Error },
}

impl std::fmt::Display for InitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DirectoryNotFound(path) => {
                write!(f, "target directory does not exist: {}", path.display())
            },
            Self::NotADirectory(path) => {
                write!(f, "target path is not a directory: {}", path.display())
            },
            Self::AlreadyExists(path) => {
                write!(
                    f,
                    "refusing to overwrite existing path (pass --force to overwrite): {}",
                    path.display()
                )
            },
            Self::InvalidGeneratedCiConfig(error) => {
                write!(f, "generated ci.toml failed validation: {error}")
            },
            Self::InvalidGeneratedProjectConfig(error) => {
                write!(f, "generated garimpo.toml failed validation: {error}")
            },
            Self::Io { path, source } => {
                write!(f, "I/O error for {}: {source}", path.display())
            },
        }
    }
}

impl std::error::Error for InitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidGeneratedCiConfig(error) => Some(error),
            Self::InvalidGeneratedProjectConfig(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            Self::DirectoryNotFound(_) | Self::NotADirectory(_) | Self::AlreadyExists(_) => None,
        }
    }
}

const NIX_CI_TOML: &str = "\
[nix]
enabled = true
systems = [\"x86_64-linux\"]
";

const RUST_CI_TOML: &str = "\
[nix]
enabled = false

[[steps]]
name = \"check\"
command = [\"cargo\", \"check\", \"--workspace\", \"--all-targets\"]

[[steps]]
name = \"test\"
needs = [\"check\"]
command = [\"cargo\", \"test\", \"--workspace\"]
";

const NODE_CI_TOML: &str = "\
[nix]
enabled = false

[[steps]]
name = \"install\"
command = [\"npm\", \"ci\"]

[[steps]]
name = \"test\"
needs = [\"install\"]
command = [\"npm\", \"test\"]
";

const MINIMAL_CI_TOML: &str = "\
[nix]
enabled = false

[[steps]]
name = \"check\"
command = [\"echo\", \"replace with your CI check command\"]
";

#[must_use]
pub const fn render_ci_toml(template: InitTemplate) -> &'static str {
    match template {
        InitTemplate::Nix => NIX_CI_TOML,
        InitTemplate::Rust => RUST_CI_TOML,
        InitTemplate::Node => NODE_CI_TOML,
        InitTemplate::Minimal => MINIMAL_CI_TOML,
    }
}

#[must_use]
pub fn detect_template(dir: &std::path::Path) -> DetectionResult {
    let has_flake = dir.join("flake.nix").is_file();
    let has_cargo = dir.join("Cargo.toml").is_file();
    if has_flake {
        return DetectionResult {
            template: InitTemplate::Nix,
            nix_preferred_over_cargo: has_cargo,
        };
    }
    if has_cargo {
        return DetectionResult { template: InitTemplate::Rust, nix_preferred_over_cargo: false };
    }
    if dir.join("package.json").is_file() {
        return DetectionResult { template: InitTemplate::Node, nix_preferred_over_cargo: false };
    }
    DetectionResult { template: InitTemplate::Minimal, nix_preferred_over_cargo: false }
}

fn sanitize_slug(dir: &std::path::Path) -> String {
    let raw = dir.file_name().and_then(std::ffi::OsStr::to_str).unwrap_or("my-project");
    let mut slug = String::new();
    let mut previous_hyphen = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            if slug.len() >= project_config::SLUG_MAX_LEN {
                break;
            }
            slug.push(lower);
            previous_hyphen = false;
        } else if !slug.is_empty() && !previous_hyphen {
            if slug.len() >= project_config::SLUG_MAX_LEN {
                break;
            }
            slug.push('-');
            previous_hyphen = true;
        }
    }
    let trimmed = slug.trim_end_matches('-');
    if trimmed.is_empty() {
        return "my-project".to_owned();
    }
    trimmed.to_owned()
}

#[must_use]
pub fn render_project_config_toml(dir: &std::path::Path) -> String {
    let slug = sanitize_slug(dir);
    format!(
        "\
[project]
slug = \"{slug}\"
repo_url = \"https://github.com/org/{slug}\"
default_branch = \"main\"

[[fuzz_targets]]
name = \"starter\"
image = \"ghcr.io/org/{slug}-fuzz:main\"
binary = \"/targets/starter\"
default_duration_seconds = 300
cpu_millicores = 1000
memory_mib = 512
"
    )
}

fn check_target_path(path: &std::path::Path, force: bool) -> Result<(), InitError> {
    match std::fs::symlink_metadata(path) {
        Ok(_) if !force => Err(InitError::AlreadyExists(path.to_path_buf())),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(InitError::Io { path: path.to_path_buf(), source }),
    }
}

fn write_target_file(path: &std::path::Path, content: &str, force: bool) -> Result<(), InitError> {
    if force
        && let Ok(meta) = std::fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        std::fs::remove_file(path)
            .map_err(|source| InitError::Io { path: path.to_path_buf(), source })?;
    }
    std::fs::write(path, content)
        .map_err(|source| InitError::Io { path: path.to_path_buf(), source })
}

pub fn run_init(args: &InitArgs) -> Result<InitOutcome, InitError> {
    let dir_meta = match std::fs::metadata(&args.dir) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(InitError::DirectoryNotFound(args.dir.clone()));
        },
        Err(source) => return Err(InitError::Io { path: args.dir.clone(), source }),
    };
    if !dir_meta.is_dir() {
        return Err(InitError::NotADirectory(args.dir.clone()));
    }

    let (template, detected_from_repo, nix_preferred_over_cargo) =
        if let Some(explicit) = args.template {
            (explicit, false, false)
        } else {
            let detected = detect_template(&args.dir);
            (detected.template, true, detected.nix_preferred_over_cargo)
        };

    let ci_content = render_ci_toml(template);
    let validated_ci = crate::config::CiConfig::parse_toml(ci_content)
        .map_err(InitError::InvalidGeneratedCiConfig)?;
    assert_eq!(validated_ci.nix.enabled, template == InitTemplate::Nix);

    let project_content = if args.project_config {
        let rendered = render_project_config_toml(&args.dir);
        let validated_project =
            project_config::parse(&rendered).map_err(InitError::InvalidGeneratedProjectConfig)?;
        assert_ne!(validated_project.fuzz_targets(), []);
        Some(rendered)
    } else {
        None
    };

    let ci_path = args.dir.join(crate::config::CONFIG_FILE_NAME);
    check_target_path(&ci_path, args.force)?;

    let project_path = if project_content.is_some() {
        let path = args.dir.join(crate::mutation_diff::PROJECT_CONFIG_FILE_NAME);
        check_target_path(&path, args.force)?;
        Some(path)
    } else {
        None
    };

    write_target_file(&ci_path, ci_content, args.force)?;
    let mut written_paths = vec![ci_path];

    if let (Some(path), Some(content)) = (project_path, project_content) {
        write_target_file(&path, &content, args.force)?;
        written_paths.push(path);
    }

    Ok(InitOutcome { template, detected_from_repo, nix_preferred_over_cargo, written_paths })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_preset_validates_against_ci_config_schema() {
        for template in crate::init::InitTemplate::ALL {
            let rendered = crate::init::render_ci_toml(template);
            let parsed = crate::config::CiConfig::parse_toml(rendered).unwrap();
            let order = parsed.topological_order().unwrap();
            assert_eq!(order.len(), parsed.steps.len());
            if template == crate::init::InitTemplate::Nix {
                assert!(parsed.nix.enabled);
            } else {
                assert!(!parsed.nix.enabled);
                assert_ne!(parsed.steps.len(), 0);
            }
        }
    }

    #[test]
    fn generated_project_config_validates_against_schema() {
        let cases = [
            std::path::Path::new("/tmp/my-app"),
            std::path::Path::new("/tmp/My_App 123!"),
            std::path::Path::new("/tmp/---"),
            std::path::Path::new("/"),
        ];
        for path in cases {
            let rendered = crate::init::render_project_config_toml(path);
            let parsed = project_config::parse(&rendered).unwrap();
            assert_ne!(parsed.fuzz_targets(), []);
        }
    }

    #[test]
    fn detects_flake_cargo_package_json_and_minimal_presets() {
        let flake_dir = crate::nix::TempDirGuard::create("garimpo-init-flake").unwrap();
        std::fs::write(flake_dir.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        let flake_detected = crate::init::detect_template(flake_dir.path());
        assert_eq!(flake_detected.template, crate::init::InitTemplate::Nix);
        assert!(!flake_detected.nix_preferred_over_cargo);

        let both_dir = crate::nix::TempDirGuard::create("garimpo-init-both").unwrap();
        std::fs::write(both_dir.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        std::fs::write(both_dir.path().join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
        let both_detected = crate::init::detect_template(both_dir.path());
        assert_eq!(both_detected.template, crate::init::InitTemplate::Nix);
        assert!(both_detected.nix_preferred_over_cargo);

        let rust_dir = crate::nix::TempDirGuard::create("garimpo-init-rust").unwrap();
        std::fs::write(rust_dir.path().join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
        let rust_detected = crate::init::detect_template(rust_dir.path());
        assert_eq!(rust_detected.template, crate::init::InitTemplate::Rust);
        assert!(!rust_detected.nix_preferred_over_cargo);

        let node_dir = crate::nix::TempDirGuard::create("garimpo-init-node").unwrap();
        std::fs::write(node_dir.path().join("package.json"), "{}\n").unwrap();
        let node_detected = crate::init::detect_template(node_dir.path());
        assert_eq!(node_detected.template, crate::init::InitTemplate::Node);
        assert!(!node_detected.nix_preferred_over_cargo);

        let empty_dir = crate::nix::TempDirGuard::create("garimpo-init-empty").unwrap();
        let empty_detected = crate::init::detect_template(empty_dir.path());
        assert_eq!(empty_detected.template, crate::init::InitTemplate::Minimal);
        assert!(!empty_detected.nix_preferred_over_cargo);
    }

    #[test]
    fn refuses_to_overwrite_existing_file_or_symlink_without_force() {
        let dir = crate::nix::TempDirGuard::create("garimpo-init-overwrite").unwrap();
        let ci_path = dir.path().join("ci.toml");
        std::fs::write(&ci_path, "[nix]\nenabled = true\n").unwrap();

        let args = crate::init::InitArgs {
            dir: dir.path().to_path_buf(),
            template: Some(crate::init::InitTemplate::Minimal),
            project_config: false,
            force: false,
        };
        let err = crate::init::run_init(&args).unwrap_err();
        assert!(matches!(err, crate::init::InitError::AlreadyExists(_)));

        let force_args = crate::init::InitArgs { force: true, ..args };
        let outcome = crate::init::run_init(&force_args).unwrap();
        assert_eq!(outcome.written_paths, vec![ci_path.clone()]);
        let updated = std::fs::read_to_string(&ci_path).unwrap();
        assert!(updated.contains("enabled = false"));

        let link_dir = crate::nix::TempDirGuard::create("garimpo-init-symlink").unwrap();
        let external = link_dir.path().join("external.toml");
        std::fs::write(&external, "original").unwrap();
        let symlink_path = link_dir.path().join("ci.toml");
        std::os::unix::fs::symlink(&external, &symlink_path).unwrap();

        let link_args = crate::init::InitArgs {
            dir: link_dir.path().to_path_buf(),
            template: Some(crate::init::InitTemplate::Rust),
            project_config: false,
            force: false,
        };
        let link_err = crate::init::run_init(&link_args).unwrap_err();
        assert!(matches!(link_err, crate::init::InitError::AlreadyExists(_)));

        let link_force = crate::init::InitArgs { force: true, ..link_args };
        let link_outcome = crate::init::run_init(&link_force).unwrap();
        assert_eq!(link_outcome.written_paths, vec![symlink_path.clone()]);
        assert!(!std::fs::symlink_metadata(&symlink_path).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&external).unwrap(), "original");
    }

    #[test]
    fn writes_ci_and_project_config_atomically_on_conflict() {
        let dir = crate::nix::TempDirGuard::create("garimpo-init-project-cfg").unwrap();
        let project_path = dir.path().join("garimpo.toml");
        std::fs::write(&project_path, "existing").unwrap();

        let args = crate::init::InitArgs {
            dir: dir.path().to_path_buf(),
            template: Some(crate::init::InitTemplate::Rust),
            project_config: true,
            force: false,
        };
        let err = crate::init::run_init(&args).unwrap_err();
        assert!(matches!(err, crate::init::InitError::AlreadyExists(_)));
        assert!(!dir.path().join("ci.toml").exists());

        let force_args = crate::init::InitArgs { force: true, ..args };
        let outcome = crate::init::run_init(&force_args).unwrap();
        assert_eq!(outcome.written_paths.len(), 2);
        let ci_text = std::fs::read_to_string(dir.path().join("ci.toml")).unwrap();
        let project_text = std::fs::read_to_string(&project_path).unwrap();
        let parsed_ci = crate::config::CiConfig::parse_toml(&ci_text).unwrap();
        assert_ne!(parsed_ci.steps.len(), 0);
        let parsed_project = project_config::parse(&project_text).unwrap();
        assert_ne!(parsed_project.fuzz_targets(), []);
    }
}
