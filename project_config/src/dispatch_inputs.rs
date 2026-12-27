pub const DISPATCH_INPUTS_MAX: usize = 32;
pub const DISPATCH_INPUTS_PAYLOAD_BYTES_MAX: usize = 16 * 1024;
pub const DISPATCH_INPUT_NAME_MAX_LEN: usize = 64;
pub const DISPATCH_INPUT_DESCRIPTION_MAX_LEN: usize = 512;
pub const DISPATCH_INPUT_OPTIONS_MAX: usize = 64;
pub const DISPATCH_INPUT_ENV_PREFIX: &str = "GARIMPO_INPUT_";

const _: () = assert!(DISPATCH_INPUTS_MAX > 0);
const _: () = assert!(DISPATCH_INPUTS_PAYLOAD_BYTES_MAX > 0);
const _: () = assert!(DISPATCH_INPUT_NAME_MAX_LEN > 0);
const _: () = assert!(DISPATCH_INPUT_OPTIONS_MAX > 0);

const RESERVED_ENV_KEYS: [&str; 40] = [
    "GARIMPO_WORKER_TOKEN",
    "GARIMPO_PAIRING_TOKEN",
    "GARIMPO_SANDBOX",
    "GARIMPO_BASE_SHA",
    "GARIMPO_SHA",
    "GARIMPO_REF",
    "GARIMPO_REF_NAME",
    "GARIMPO_EVENT",
    "GARIMPO_SCHEDULE",
    "GARIMPO_PR_NUMBER",
    "GARIMPO_RUN_ID",
    "GARIMPO_JOB_ID",
    "GARIMPO_JOB_NAME",
    "GARIMPO_JOB_ATTEMPT",
    "GARIMPO_ACTOR",
    "GARIMPO_REPOSITORY",
    "GARIMPO_PROJECT_SLUG",
    "GARIMPO_DEFAULT_BRANCH",
    "GARIMPO_REPLACES_WORKER",
    "ACTIONS_RUNNER_INPUT_JITCONFIG",
    "PATH",
    "HOME",
    "TMPDIR",
    "NIX_REMOTE",
    "NIX_CONFIG",
    "NIX_USER_CONF_FILES",
    "NIX_CONF_DIR",
    "NIX_SSL_CERT_FILE",
    "SSL_CERT_FILE",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "LD_DYNAMIC_WEAK",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "DYLD_FRAMEWORK_PATH",
    "XDG_CONFIG_HOME",
    "XDG_RUNTIME_DIR",
    "CONTAINERS_CONF",
    "CONTAINERS_STORAGE_CONF",
];

#[must_use]
pub fn is_reserved_env_key(key: &str) -> bool {
    RESERVED_ENV_KEYS.contains(&key)
}

#[must_use]
pub fn dispatch_input_env_key(name: &str) -> String {
    format!("{DISPATCH_INPUT_ENV_PREFIX}{}", name.to_ascii_uppercase())
}

#[must_use]
pub fn is_valid_dispatch_input_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > DISPATCH_INPUT_NAME_MAX_LEN {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    if !bytes[1..]
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
    {
        return false;
    }
    let upper = name.to_ascii_uppercase();
    if is_reserved_env_key(&upper) {
        return false;
    }
    let env_key = format!("{DISPATCH_INPUT_ENV_PREFIX}{upper}");
    !is_reserved_env_key(&env_key)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispatchInputType {
    #[default]
    String,
    Boolean,
    Choice,
    Number,
}

impl DispatchInputType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Boolean => "boolean",
            Self::Choice => "choice",
            Self::Number => "number",
        }
    }
}

impl std::fmt::Display for DispatchInputType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawDispatchInput {
    #[serde(default, rename = "type")]
    pub input_type: DispatchInputType,
    pub description: Option<String>,
    pub default: Option<toml::Value>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchInputKind {
    String { default: Option<String> },
    Boolean { default: Option<bool> },
    Choice { options: Vec<String>, default: Option<String> },
    Number { default: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchInputSpec {
    name: String,
    kind: DispatchInputKind,
    description: Option<String>,
    required: bool,
}

impl DispatchInputSpec {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn kind(&self) -> &DispatchInputKind {
        &self.kind
    }

    #[must_use]
    pub const fn input_type(&self) -> DispatchInputType {
        match &self.kind {
            DispatchInputKind::String { .. } => DispatchInputType::String,
            DispatchInputKind::Boolean { .. } => DispatchInputType::Boolean,
            DispatchInputKind::Choice { .. } => DispatchInputType::Choice,
            DispatchInputKind::Number { .. } => DispatchInputType::Number,
        }
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    #[must_use]
    pub fn default_value(&self) -> Option<&str> {
        match &self.kind {
            DispatchInputKind::String { default }
            | DispatchInputKind::Choice { default, .. }
            | DispatchInputKind::Number { default } => default.as_deref(),
            DispatchInputKind::Boolean { default } => {
                default.map(|value| if value { "true" } else { "false" })
            },
        }
    }

    #[must_use]
    pub const fn required(&self) -> bool {
        self.required
    }

    #[must_use]
    pub fn options(&self) -> &[String] {
        match &self.kind {
            DispatchInputKind::Choice { options, .. } => options.as_slice(),
            DispatchInputKind::String { .. }
            | DispatchInputKind::Boolean { .. }
            | DispatchInputKind::Number { .. } => &[],
        }
    }

    #[must_use]
    pub fn env_key(&self) -> String {
        let key = dispatch_input_env_key(&self.name);
        assert!(key.starts_with(DISPATCH_INPUT_ENV_PREFIX));
        assert!(!key.contains('\0'));
        key
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DispatchInputSpecs {
    specs: std::collections::BTreeMap<String, DispatchInputSpec>,
}

impl DispatchInputSpecs {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.specs.len()
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&DispatchInputSpec> {
        self.specs.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &DispatchInputSpec> {
        self.specs.values()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchInputError {
    InvalidToml(String),
    TooManyInputs { count: usize, max: usize },
    PayloadTooLarge { bytes: usize, max: usize },
    InvalidName { name: String, reason: &'static str },
    InvalidDescription { name: String, reason: &'static str },
    InvalidOptions { name: String, reason: &'static str },
    InvalidDefault { name: String, reason: &'static str },
    UnknownInput { name: String },
    MissingRequired { name: String },
    InvalidValue { name: String, reason: String },
}

impl std::fmt::Display for DispatchInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidToml(message) => write!(f, "invalid ci.toml [inputs]: {message}"),
            Self::TooManyInputs { count, max } => {
                write!(f, "{count} dispatch inputs exceed maximum {max}")
            },
            Self::PayloadTooLarge { bytes, max } => {
                write!(f, "dispatch inputs payload is {bytes} bytes, exceeding maximum {max}")
            },
            Self::InvalidName { name, reason } => {
                write!(f, "invalid dispatch input name `{name}`: {reason}")
            },
            Self::InvalidDescription { name, reason } => {
                write!(f, "invalid description for input `{name}`: {reason}")
            },
            Self::InvalidOptions { name, reason } => {
                write!(f, "invalid options for input `{name}`: {reason}")
            },
            Self::InvalidDefault { name, reason } => {
                write!(f, "invalid default for input `{name}`: {reason}")
            },
            Self::UnknownInput { name } => write!(f, "unknown dispatch input `{name}`"),
            Self::MissingRequired { name } => {
                write!(f, "missing required dispatch input `{name}`")
            },
            Self::InvalidValue { name, reason } => {
                write!(f, "invalid value for dispatch input `{name}`: {reason}")
            },
        }
    }
}

impl std::error::Error for DispatchInputError {}

fn validate_name(name: &str) -> Result<(), DispatchInputError> {
    if name.contains('\0') {
        return Err(DispatchInputError::InvalidName {
            name: name.to_owned(),
            reason: "input name must not contain NUL bytes",
        });
    }
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > DISPATCH_INPUT_NAME_MAX_LEN {
        return Err(DispatchInputError::InvalidName {
            name: name.to_owned(),
            reason: "input name must be 1..=64 ASCII characters",
        });
    }
    if !bytes[0].is_ascii_lowercase()
        || !bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
    {
        return Err(DispatchInputError::InvalidName {
            name: name.to_owned(),
            reason: "input name must match lowercase snake_case ASCII identifier",
        });
    }
    let upper = name.to_ascii_uppercase();
    let env_key = format!("{DISPATCH_INPUT_ENV_PREFIX}{upper}");
    if is_reserved_env_key(&upper) || is_reserved_env_key(&env_key) {
        return Err(DispatchInputError::InvalidName {
            name: name.to_owned(),
            reason: "input name collides with a reserved environment variable",
        });
    }
    Ok(())
}

fn validate_default_kind(
    name: &str,
    input_type: DispatchInputType,
    required: bool,
    default: Option<toml::Value>,
    options: Vec<String>,
) -> Result<DispatchInputKind, DispatchInputError> {
    match input_type {
        DispatchInputType::String => {
            assert_eq!(options.len(), 0);
            let default = match default {
                None => None,
                Some(toml::Value::String(value)) => {
                    if value.contains('\0') {
                        return Err(DispatchInputError::InvalidDefault {
                            name: name.to_owned(),
                            reason: "default value must not contain NUL bytes",
                        });
                    }
                    if required && value.is_empty() {
                        return Err(DispatchInputError::InvalidDefault {
                            name: name.to_owned(),
                            reason: "required string input default must not be empty",
                        });
                    }
                    Some(value)
                },
                Some(_) => {
                    return Err(DispatchInputError::InvalidDefault {
                        name: name.to_owned(),
                        reason: "string input default must be a TOML string",
                    });
                },
            };
            Ok(DispatchInputKind::String { default })
        },
        DispatchInputType::Boolean => {
            assert_eq!(options.len(), 0);
            let default = match default {
                None => None,
                Some(toml::Value::Boolean(value)) => Some(value),
                Some(_) => {
                    return Err(DispatchInputError::InvalidDefault {
                        name: name.to_owned(),
                        reason: "boolean input default must be a TOML boolean",
                    });
                },
            };
            Ok(DispatchInputKind::Boolean { default })
        },
        DispatchInputType::Choice => {
            assert_ne!(options.len(), 0);
            assert!(options.len() <= DISPATCH_INPUT_OPTIONS_MAX);
            let default = match default {
                None => None,
                Some(toml::Value::String(value)) => {
                    if value.contains('\0') {
                        return Err(DispatchInputError::InvalidDefault {
                            name: name.to_owned(),
                            reason: "default value must not contain NUL bytes",
                        });
                    }
                    if !options.contains(&value) {
                        return Err(DispatchInputError::InvalidDefault {
                            name: name.to_owned(),
                            reason: "choice input default must be one of the declared options",
                        });
                    }
                    Some(value)
                },
                Some(_) => {
                    return Err(DispatchInputError::InvalidDefault {
                        name: name.to_owned(),
                        reason: "choice input default must be a TOML string matching an option",
                    });
                },
            };
            Ok(DispatchInputKind::Choice { options, default })
        },
        DispatchInputType::Number => {
            assert_eq!(options.len(), 0);
            let default = match default {
                None => None,
                Some(toml::Value::Integer(value)) => Some(value.to_string()),
                Some(toml::Value::Float(value)) => {
                    if !value.is_finite() {
                        return Err(DispatchInputError::InvalidDefault {
                            name: name.to_owned(),
                            reason: "number input default must be a finite number",
                        });
                    }
                    Some(value.to_string())
                },
                Some(_) => {
                    return Err(DispatchInputError::InvalidDefault {
                        name: name.to_owned(),
                        reason: "number input default must be a TOML integer or float",
                    });
                },
            };
            Ok(DispatchInputKind::Number { default })
        },
    }
}

pub fn validate_dispatch_inputs(
    raw: std::collections::BTreeMap<String, RawDispatchInput>,
) -> Result<DispatchInputSpecs, DispatchInputError> {
    if raw.len() > DISPATCH_INPUTS_MAX {
        return Err(DispatchInputError::TooManyInputs {
            count: raw.len(),
            max: DISPATCH_INPUTS_MAX,
        });
    }
    let mut specs = std::collections::BTreeMap::new();
    let mut default_values = std::collections::BTreeMap::new();
    for (name, input) in raw {
        validate_name(&name)?;
        if let Some(desc) = &input.description
            && (desc.contains('\0') || desc.len() > DISPATCH_INPUT_DESCRIPTION_MAX_LEN)
        {
            return Err(DispatchInputError::InvalidDescription {
                name,
                reason: "description must be <= 512 bytes and contain no NUL bytes",
            });
        }
        let options = match input.input_type {
            DispatchInputType::Choice => {
                if input.options.is_empty() {
                    return Err(DispatchInputError::InvalidOptions {
                        name,
                        reason: "choice input must declare at least one option",
                    });
                }
                if input.options.len() > DISPATCH_INPUT_OPTIONS_MAX {
                    return Err(DispatchInputError::InvalidOptions {
                        name,
                        reason: "choice input exceeds maximum of 64 options",
                    });
                }
                let mut seen = std::collections::BTreeSet::new();
                for option in &input.options {
                    if option.is_empty() || option.contains('\0') {
                        return Err(DispatchInputError::InvalidOptions {
                            name,
                            reason: "choice options must be non-empty and contain no NUL bytes",
                        });
                    }
                    if option.len() > DISPATCH_INPUTS_PAYLOAD_BYTES_MAX {
                        return Err(DispatchInputError::InvalidOptions {
                            name,
                            reason: "choice option exceeds maximum payload size",
                        });
                    }
                    if !seen.insert(option.as_str()) {
                        return Err(DispatchInputError::InvalidOptions {
                            name,
                            reason: "choice options must not contain duplicates",
                        });
                    }
                }
                input.options
            },
            DispatchInputType::String | DispatchInputType::Boolean | DispatchInputType::Number => {
                if !input.options.is_empty() {
                    return Err(DispatchInputError::InvalidOptions {
                        name,
                        reason: "options are only allowed for choice inputs",
                    });
                }
                Vec::new()
            },
        };
        let kind =
            validate_default_kind(&name, input.input_type, input.required, input.default, options)?;
        let spec = DispatchInputSpec {
            name: name.clone(),
            kind,
            description: input.description,
            required: input.required,
        };
        if let Some(default_value) = spec.default_value() {
            default_values.insert(name.clone(), default_value.to_owned());
        }
        specs.insert(name, spec);
    }
    validate_serialized_payload_bounds(&default_values)?;
    assert!(specs.len() <= DISPATCH_INPUTS_MAX);
    Ok(DispatchInputSpecs { specs })
}

#[derive(serde::Deserialize)]
struct CiTomlInputsEnvelope {
    #[serde(default)]
    inputs: std::collections::BTreeMap<String, RawDispatchInput>,
}

pub fn parse_ci_toml_dispatch_inputs(
    toml_str: &str,
) -> Result<DispatchInputSpecs, DispatchInputError> {
    if toml_str.len() > crate::validate::CONFIG_BYTES_MAX {
        return Err(DispatchInputError::PayloadTooLarge {
            bytes: toml_str.len(),
            max: crate::validate::CONFIG_BYTES_MAX,
        });
    }
    let parsed: CiTomlInputsEnvelope = toml::from_str(toml_str)
        .map_err(|error| DispatchInputError::InvalidToml(error.to_string()))?;
    validate_dispatch_inputs(parsed.inputs)
}

pub fn validate_serialized_payload_bounds(
    inputs: &std::collections::BTreeMap<String, String>,
) -> Result<(), DispatchInputError> {
    if inputs.len() > DISPATCH_INPUTS_MAX {
        return Err(DispatchInputError::TooManyInputs {
            count: inputs.len(),
            max: DISPATCH_INPUTS_MAX,
        });
    }
    let mut raw_bytes: usize = 0;
    for (key, value) in inputs {
        raw_bytes = raw_bytes.saturating_add(key.len()).saturating_add(value.len());
        if raw_bytes > DISPATCH_INPUTS_PAYLOAD_BYTES_MAX {
            return Err(DispatchInputError::PayloadTooLarge {
                bytes: raw_bytes,
                max: DISPATCH_INPUTS_PAYLOAD_BYTES_MAX,
            });
        }
    }
    let bytes = serde_json::to_vec(inputs)
        .map_err(|error| DispatchInputError::InvalidToml(error.to_string()))?
        .len();
    if bytes > DISPATCH_INPUTS_PAYLOAD_BYTES_MAX {
        return Err(DispatchInputError::PayloadTooLarge {
            bytes,
            max: DISPATCH_INPUTS_PAYLOAD_BYTES_MAX,
        });
    }
    assert!(inputs.len() <= DISPATCH_INPUTS_MAX);
    assert!(bytes <= DISPATCH_INPUTS_PAYLOAD_BYTES_MAX);
    Ok(())
}

pub fn validate_raw_dispatch_input_values(
    provided: &std::collections::BTreeMap<String, String>,
) -> Result<(), DispatchInputError> {
    validate_serialized_payload_bounds(provided)?;
    for (name, value) in provided {
        validate_name(name)?;
        if value.contains('\0') {
            return Err(DispatchInputError::InvalidValue {
                name: name.clone(),
                reason: "value must not contain NUL bytes".to_owned(),
            });
        }
    }
    Ok(())
}

fn validate_typed_value(spec: &DispatchInputSpec, value: &str) -> Result<(), DispatchInputError> {
    if value.contains('\0') {
        return Err(DispatchInputError::InvalidValue {
            name: spec.name.clone(),
            reason: "value must not contain NUL bytes".to_owned(),
        });
    }
    match &spec.kind {
        DispatchInputKind::String { .. } => {
            if spec.required && value.is_empty() {
                return Err(DispatchInputError::MissingRequired { name: spec.name.clone() });
            }
            Ok(())
        },
        DispatchInputKind::Boolean { .. } => {
            if matches!(value, "true" | "false") {
                Ok(())
            } else {
                Err(DispatchInputError::InvalidValue {
                    name: spec.name.clone(),
                    reason: format!("expected `true` or `false`, got `{value}`"),
                })
            }
        },
        DispatchInputKind::Choice { options, .. } => {
            if options.iter().any(|option| option == value) {
                Ok(())
            } else {
                Err(DispatchInputError::InvalidValue {
                    name: spec.name.clone(),
                    reason: format!("must be one of [{}], got `{value}`", options.join(", ")),
                })
            }
        },
        DispatchInputKind::Number { .. } => {
            let trimmed = value.trim();
            if trimmed.is_empty() || trimmed != value {
                return Err(DispatchInputError::InvalidValue {
                    name: spec.name.clone(),
                    reason: format!("expected a finite number, got `{value}`"),
                });
            }
            match value.parse::<f64>() {
                Ok(parsed) if parsed.is_finite() => Ok(()),
                _ => Err(DispatchInputError::InvalidValue {
                    name: spec.name.clone(),
                    reason: format!("expected a finite number, got `{value}`"),
                }),
            }
        },
    }
}

pub fn resolve_dispatch_inputs(
    specs: &DispatchInputSpecs,
    provided: &std::collections::BTreeMap<String, String>,
) -> Result<std::collections::BTreeMap<String, String>, DispatchInputError> {
    validate_serialized_payload_bounds(provided)?;
    for name in provided.keys() {
        validate_name(name)?;
        if specs.get(name).is_none() {
            return Err(DispatchInputError::UnknownInput { name: name.clone() });
        }
    }
    let mut resolved = std::collections::BTreeMap::new();
    for spec in specs.iter() {
        match provided.get(spec.name()) {
            Some(value) => {
                validate_typed_value(spec, value)?;
                resolved.insert(spec.name().to_owned(), value.clone());
            },
            None => {
                if let Some(default_value) = spec.default_value() {
                    validate_typed_value(spec, default_value)?;
                    resolved.insert(spec.name().to_owned(), default_value.to_owned());
                } else if spec.required() {
                    return Err(DispatchInputError::MissingRequired {
                        name: spec.name().to_owned(),
                    });
                }
            },
        }
    }
    validate_serialized_payload_bounds(&resolved)?;
    assert!(resolved.len() <= specs.len());
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_all_four_input_types() {
        let toml = r#"
[nix]
enabled = false

[inputs.environment]
type = "choice"
description = "Target deployment environment"
options = ["staging", "production"]
default = "staging"
required = true

[inputs.benchmark_filter]
type = "string"
description = "Optional Cargo benchmark filter"
default = "parser_bench"

[inputs.concurrency]
type = "number"
description = "Parallel worker threads"
default = 4

[inputs.dry_run]
type = "boolean"
description = "Skip artifact upload"
default = true
"#;
        let specs = super::parse_ci_toml_dispatch_inputs(toml).unwrap();
        assert_eq!(specs.len(), 4);
        assert_eq!(
            specs.get("environment").unwrap().input_type(),
            super::DispatchInputType::Choice
        );
        assert_eq!(specs.get("environment").unwrap().default_value(), Some("staging"));
        assert_eq!(specs.get("concurrency").unwrap().default_value(), Some("4"));
        assert_eq!(specs.get("dry_run").unwrap().default_value(), Some("true"));
        assert_eq!(specs.get("dry_run").unwrap().env_key(), "GARIMPO_INPUT_DRY_RUN");
    }

    #[test]
    fn rejects_unknown_input_field() {
        let toml = r#"
[inputs.env]
type = "string"
bogus = true
"#;
        let err = super::parse_ci_toml_dispatch_inputs(toml).unwrap_err();
        assert!(matches!(err, super::DispatchInputError::InvalidToml(_)));
    }

    #[test]
    fn rejects_invalid_defaults_and_options() {
        let bad_choice_default = r#"
[inputs.env]
type = "choice"
options = ["staging", "production"]
default = "dev"
"#;
        assert!(matches!(
            super::parse_ci_toml_dispatch_inputs(bad_choice_default),
            Err(super::DispatchInputError::InvalidDefault { .. })
        ));

        let bad_bool_default = r#"
[inputs.dry_run]
type = "boolean"
default = "yes"
"#;
        assert!(matches!(
            super::parse_ci_toml_dispatch_inputs(bad_bool_default),
            Err(super::DispatchInputError::InvalidDefault { .. })
        ));

        let options_on_string = r#"
[inputs.tag]
type = "string"
options = ["a", "b"]
"#;
        assert!(matches!(
            super::parse_ci_toml_dispatch_inputs(options_on_string),
            Err(super::DispatchInputError::InvalidOptions { .. })
        ));

        let empty_required_string_default = r#"
[inputs.tag]
type = "string"
required = true
default = ""
"#;
        assert!(matches!(
            super::parse_ci_toml_dispatch_inputs(empty_required_string_default),
            Err(super::DispatchInputError::InvalidDefault { .. })
        ));

        let huge_default = format!(
            "[inputs.big]\ntype = \"string\"\ndefault = \"{}\"\n",
            "a".repeat(super::DISPATCH_INPUTS_PAYLOAD_BYTES_MAX)
        );
        assert!(matches!(
            super::parse_ci_toml_dispatch_inputs(&huge_default),
            Err(super::DispatchInputError::PayloadTooLarge { .. })
        ));

        let oversized_toml = " ".repeat(crate::validate::CONFIG_BYTES_MAX + 1);
        assert!(matches!(
            super::parse_ci_toml_dispatch_inputs(&oversized_toml),
            Err(super::DispatchInputError::PayloadTooLarge { .. })
        ));
    }

    #[test]
    fn rejects_invalid_names_and_reserved_env_keys() {
        assert!(!super::is_valid_dispatch_input_name("UpperCase"));
        assert!(!super::is_valid_dispatch_input_name("123_abc"));
        assert!(!super::is_valid_dispatch_input_name("has-dash"));
        assert!(!super::is_valid_dispatch_input_name("path"));
        assert!(!super::is_valid_dispatch_input_name("ld_preload"));
        assert!(super::is_valid_dispatch_input_name("environment"));
        assert!(super::is_valid_dispatch_input_name("dry_run_2"));
    }

    #[test]
    fn resolves_defaults_and_validates_submitted_inputs() {
        let toml = r#"
[inputs.environment]
type = "choice"
options = ["staging", "production"]
required = true

[inputs.concurrency]
type = "number"
default = 4

[inputs.dry_run]
type = "boolean"
default = true
"#;
        let specs = super::parse_ci_toml_dispatch_inputs(toml).unwrap();

        let empty = std::collections::BTreeMap::new();
        assert!(matches!(
            super::resolve_dispatch_inputs(&specs, &empty),
            Err(super::DispatchInputError::MissingRequired { name }) if name == "environment"
        ));

        let mut bad_choice = std::collections::BTreeMap::new();
        bad_choice.insert("environment".to_owned(), "dev".to_owned());
        assert!(matches!(
            super::resolve_dispatch_inputs(&specs, &bad_choice),
            Err(super::DispatchInputError::InvalidValue { name, .. }) if name == "environment"
        ));

        let mut unknown = std::collections::BTreeMap::new();
        unknown.insert("environment".to_owned(), "staging".to_owned());
        unknown.insert("extra".to_owned(), "x".to_owned());
        assert!(matches!(
            super::resolve_dispatch_inputs(&specs, &unknown),
            Err(super::DispatchInputError::UnknownInput { name }) if name == "extra"
        ));

        let mut valid = std::collections::BTreeMap::new();
        valid.insert("environment".to_owned(), "production".to_owned());
        let resolved = super::resolve_dispatch_inputs(&specs, &valid).unwrap();
        assert_eq!(resolved.get("environment").map(String::as_str), Some("production"));
        assert_eq!(resolved.get("concurrency").map(String::as_str), Some("4"));
        assert_eq!(resolved.get("dry_run").map(String::as_str), Some("true"));
    }

    #[test]
    fn enforces_max_inputs_and_payload_size() {
        let mut too_many = std::collections::BTreeMap::new();
        for index in 0..=super::DISPATCH_INPUTS_MAX {
            too_many.insert(format!("input_{index}"), "v".to_owned());
        }
        assert!(matches!(
            super::validate_raw_dispatch_input_values(&too_many),
            Err(super::DispatchInputError::TooManyInputs { .. })
        ));

        let mut too_large = std::collections::BTreeMap::new();
        too_large.insert("big".to_owned(), "a".repeat(super::DISPATCH_INPUTS_PAYLOAD_BYTES_MAX));
        assert!(matches!(
            super::validate_raw_dispatch_input_values(&too_large),
            Err(super::DispatchInputError::PayloadTooLarge { .. })
        ));
    }
}
