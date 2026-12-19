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

const RESERVED_ENV_KEYS: [&str; 25] = [
    "GARIMPO_WORKER_TOKEN",
    "GARIMPO_PAIRING_TOKEN",
    "GARIMPO_SANDBOX",
    "GARIMPO_BASE_SHA",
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
pub struct DispatchInputSpec {
    pub name: String,
    pub input_type: DispatchInputType,
    pub description: Option<String>,
    pub default_value: Option<String>,
    pub required: bool,
    pub options: Vec<String>,
}

impl DispatchInputSpec {
    #[must_use]
    pub fn env_key(&self) -> String {
        dispatch_input_env_key(&self.name)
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

fn validate_default_value(
    name: &str,
    input_type: DispatchInputType,
    default: toml::Value,
    options: &[String],
) -> Result<String, DispatchInputError> {
    match (input_type, default) {
        (DispatchInputType::String, toml::Value::String(value)) => {
            if value.contains('\0') {
                return Err(DispatchInputError::InvalidDefault {
                    name: name.to_owned(),
                    reason: "default value must not contain NUL bytes",
                });
            }
            Ok(value)
        },
        (DispatchInputType::String, _) => Err(DispatchInputError::InvalidDefault {
            name: name.to_owned(),
            reason: "string input default must be a TOML string",
        }),
        (DispatchInputType::Boolean, toml::Value::Boolean(value)) => {
            Ok(if value { "true".to_owned() } else { "false".to_owned() })
        },
        (DispatchInputType::Boolean, _) => Err(DispatchInputError::InvalidDefault {
            name: name.to_owned(),
            reason: "boolean input default must be a TOML boolean",
        }),
        (DispatchInputType::Choice, toml::Value::String(value)) => {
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
            Ok(value)
        },
        (DispatchInputType::Choice, _) => Err(DispatchInputError::InvalidDefault {
            name: name.to_owned(),
            reason: "choice input default must be a TOML string matching an option",
        }),
        (DispatchInputType::Number, toml::Value::Integer(value)) => Ok(value.to_string()),
        (DispatchInputType::Number, toml::Value::Float(value)) => {
            if !value.is_finite() {
                return Err(DispatchInputError::InvalidDefault {
                    name: name.to_owned(),
                    reason: "number input default must be a finite number",
                });
            }
            Ok(value.to_string())
        },
        (DispatchInputType::Number, _) => Err(DispatchInputError::InvalidDefault {
            name: name.to_owned(),
            reason: "number input default must be a TOML integer or float",
        }),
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
        let default_value = input
            .default
            .map(|value| validate_default_value(&name, input.input_type, value, &options))
            .transpose()?;
        specs.insert(
            name.clone(),
            DispatchInputSpec {
                name,
                input_type: input.input_type,
                description: input.description,
                default_value,
                required: input.required,
                options,
            },
        );
    }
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
    let bytes = serde_json::to_vec(inputs)
        .map_err(|error| DispatchInputError::InvalidToml(error.to_string()))?
        .len();
    if bytes > DISPATCH_INPUTS_PAYLOAD_BYTES_MAX {
        return Err(DispatchInputError::PayloadTooLarge {
            bytes,
            max: DISPATCH_INPUTS_PAYLOAD_BYTES_MAX,
        });
    }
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
    match spec.input_type {
        DispatchInputType::String => {
            if spec.required && value.is_empty() {
                return Err(DispatchInputError::MissingRequired { name: spec.name.clone() });
            }
            Ok(())
        },
        DispatchInputType::Boolean => {
            if matches!(value, "true" | "false") {
                Ok(())
            } else {
                Err(DispatchInputError::InvalidValue {
                    name: spec.name.clone(),
                    reason: format!("expected `true` or `false`, got `{value}`"),
                })
            }
        },
        DispatchInputType::Choice => {
            if spec.options.iter().any(|option| option == value) {
                Ok(())
            } else {
                Err(DispatchInputError::InvalidValue {
                    name: spec.name.clone(),
                    reason: format!("must be one of [{}], got `{value}`", spec.options.join(", ")),
                })
            }
        },
        DispatchInputType::Number => {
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
        match provided.get(&spec.name) {
            Some(value) => {
                validate_typed_value(spec, value)?;
                resolved.insert(spec.name.clone(), value.clone());
            },
            None => {
                if let Some(default_value) = &spec.default_value {
                    resolved.insert(spec.name.clone(), default_value.clone());
                } else if spec.required {
                    return Err(DispatchInputError::MissingRequired { name: spec.name.clone() });
                }
            },
        }
    }
    validate_serialized_payload_bounds(&resolved)?;
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let specs = parse_ci_toml_dispatch_inputs(toml).unwrap();
        assert_eq!(specs.len(), 4);
        assert_eq!(specs.get("environment").unwrap().input_type, DispatchInputType::Choice);
        assert_eq!(specs.get("environment").unwrap().default_value.as_deref(), Some("staging"));
        assert_eq!(specs.get("concurrency").unwrap().default_value.as_deref(), Some("4"));
        assert_eq!(specs.get("dry_run").unwrap().default_value.as_deref(), Some("true"));
        assert_eq!(specs.get("dry_run").unwrap().env_key(), "GARIMPO_INPUT_DRY_RUN");
    }

    #[test]
    fn rejects_unknown_input_field() {
        let toml = r#"
[inputs.env]
type = "string"
bogus = true
"#;
        let err = parse_ci_toml_dispatch_inputs(toml).unwrap_err();
        assert!(matches!(err, DispatchInputError::InvalidToml(_)));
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
            parse_ci_toml_dispatch_inputs(bad_choice_default),
            Err(DispatchInputError::InvalidDefault { .. })
        ));

        let bad_bool_default = r#"
[inputs.dry_run]
type = "boolean"
default = "yes"
"#;
        assert!(matches!(
            parse_ci_toml_dispatch_inputs(bad_bool_default),
            Err(DispatchInputError::InvalidDefault { .. })
        ));

        let options_on_string = r#"
[inputs.tag]
type = "string"
options = ["a", "b"]
"#;
        assert!(matches!(
            parse_ci_toml_dispatch_inputs(options_on_string),
            Err(DispatchInputError::InvalidOptions { .. })
        ));
    }

    #[test]
    fn rejects_invalid_names_and_reserved_env_keys() {
        assert!(!is_valid_dispatch_input_name("UpperCase"));
        assert!(!is_valid_dispatch_input_name("123_abc"));
        assert!(!is_valid_dispatch_input_name("has-dash"));
        assert!(!is_valid_dispatch_input_name("path"));
        assert!(!is_valid_dispatch_input_name("ld_preload"));
        assert!(is_valid_dispatch_input_name("environment"));
        assert!(is_valid_dispatch_input_name("dry_run_2"));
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
        let specs = parse_ci_toml_dispatch_inputs(toml).unwrap();

        let empty = std::collections::BTreeMap::new();
        assert!(matches!(
            resolve_dispatch_inputs(&specs, &empty),
            Err(DispatchInputError::MissingRequired { name }) if name == "environment"
        ));

        let mut bad_choice = std::collections::BTreeMap::new();
        bad_choice.insert("environment".to_owned(), "dev".to_owned());
        assert!(matches!(
            resolve_dispatch_inputs(&specs, &bad_choice),
            Err(DispatchInputError::InvalidValue { name, .. }) if name == "environment"
        ));

        let mut unknown = std::collections::BTreeMap::new();
        unknown.insert("environment".to_owned(), "staging".to_owned());
        unknown.insert("extra".to_owned(), "x".to_owned());
        assert!(matches!(
            resolve_dispatch_inputs(&specs, &unknown),
            Err(DispatchInputError::UnknownInput { name }) if name == "extra"
        ));

        let mut valid = std::collections::BTreeMap::new();
        valid.insert("environment".to_owned(), "production".to_owned());
        let resolved = resolve_dispatch_inputs(&specs, &valid).unwrap();
        assert_eq!(resolved.get("environment").map(String::as_str), Some("production"));
        assert_eq!(resolved.get("concurrency").map(String::as_str), Some("4"));
        assert_eq!(resolved.get("dry_run").map(String::as_str), Some("true"));
    }

    #[test]
    fn enforces_max_inputs_and_payload_size() {
        let mut too_many = std::collections::BTreeMap::new();
        for index in 0..=DISPATCH_INPUTS_MAX {
            too_many.insert(format!("input_{index}"), "v".to_owned());
        }
        assert!(matches!(
            validate_raw_dispatch_input_values(&too_many),
            Err(DispatchInputError::TooManyInputs { .. })
        ));

        let mut too_large = std::collections::BTreeMap::new();
        too_large.insert("big".to_owned(), "a".repeat(DISPATCH_INPUTS_PAYLOAD_BYTES_MAX));
        assert!(matches!(
            validate_raw_dispatch_input_values(&too_large),
            Err(DispatchInputError::PayloadTooLarge { .. })
        ));
    }
}
