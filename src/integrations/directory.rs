const FILES_MAX: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    pub path: std::path::PathBuf,
    pub reason: String,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.path.display(), self.reason)
    }
}

impl std::error::Error for LoadError {}

#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub path: std::path::PathBuf,
    pub config: integrations::config::Config,
}

fn at(path: &std::path::Path, reason: impl std::fmt::Display) -> LoadError {
    LoadError { path: path.to_path_buf(), reason: reason.to_string() }
}

fn config_files(directory: &std::path::Path) -> Result<Vec<std::path::PathBuf>, LoadError> {
    let listed = std::fs::read_dir(directory).map_err(|error| at(directory, error))?;
    let mut files = Vec::new();
    for entry in listed {
        let path = entry.map_err(|error| at(directory, error))?.path();
        let hidden = path.file_name().is_none_or(|name| name.to_string_lossy().starts_with('.'));
        if hidden || path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        files.push(path);
        if files.len() > FILES_MAX {
            return Err(at(directory, format!("more than {FILES_MAX} files")));
        }
    }
    files.sort();
    Ok(files)
}

pub fn load(directory: &std::path::Path) -> Result<Vec<Loaded>, Vec<LoadError>> {
    let files = config_files(directory).map_err(|error| vec![error])?;
    let mut errors = Vec::new();
    let mut loaded: Vec<Loaded> = Vec::new();
    for path in files {
        let bytes_max = integrations::config::CONFIG_BYTES_MAX;
        let text = match crate::files::read_bounded(&path, bytes_max) {
            Ok(text) => text,
            Err(error) => {
                errors.push(at(&path, error));
                continue;
            },
        };
        let config = match integrations::config::parse(&text) {
            Ok(config) => config,
            Err(error) => {
                errors.extend(error.errors().iter().map(|error| at(&path, error)));
                continue;
            },
        };
        let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned());
        if stem.as_deref() != Some(config.project()) {
            errors.push(at(&path, format!("must be named {}.toml", config.project())));
            continue;
        }
        loaded.push(Loaded { path, config });
    }
    if errors.is_empty() { Ok(loaded) } else { Err(errors) }
}
