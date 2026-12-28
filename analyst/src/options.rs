pub const USAGE: &str = "\
usage: garimpo-analyst <command> [options]

commands:
  run [options]           pair with garimpo, then lease and run analyses until SIGTERM
  save-token [options]    save the pairing token on stdin to a file, 0600
  --version               print garimpo-analyst version
  --help                  show this help message

options (run):
  --server <url>          garimpo's gRPC endpoint, as http://garimpo:50051 (required)
  --mcp-url <url>         garimpo's MCP endpoint, as https://garimpo.example/mcp (required)
  --state-dir <dir>       holds this analyst's garimpo credential, 0600, and a work
                          folder for each run; one runner at a time (required)
  --token-file <file>     a pairing token, exchanged once for the credential; while the
                          file is missing, garimpo-analyst waits for it
  --claude-binary <path>      path or name of the claude binary (default: claude)
  --claude-model <model>      the model claude runs (default: claude's own)
  --model-provider <name>     harness provider: claude, anthropic, or openai
                              (env: MODEL_PROVIDER; default: anthropic with key file,
                              else claude)
  --model-name <model>        model name for anthropic or openai (env: MODEL_NAME)
  --model-api-url <url>       optional API base URL (env: MODEL_API_URL)
  --model-api-key-file <file> file holding the provider API key (env: MODEL_API_KEY_FILE)
  --browser-binary <path>     path or name of a Chrome or Chromium that captures pages and
                              draws designs; without it, design loops wait for a runner
                              that has one
  --axe-script <file>         axe-core's axe.min.js, which then checks the accessibility of
                              the pages that a loop visits; without it, only the runner's
                              own checks do

options (save-token):
  --token-file <file>         where to save the token, as for run (required)";

const ARGUMENTS_MAX: usize = 48;
const CLAUDE_BINARY_DEFAULT: &str = "claude";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Run(Box<RunOptions>),
    SaveToken { token_file: std::path::PathBuf },
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiOptions {
    pub provider: crate::api::Provider,
    pub model: crate::harness::ModelName,
    pub api_url: crate::api::Endpoint,
    pub api_key_file: std::path::PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarnessOptions {
    Claude { binary: String, model: Option<crate::harness::ModelName> },
    Api(ApiOptions),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    pub server: String,
    pub mcp_url: crate::api::Endpoint,
    pub state_dir: std::path::PathBuf,
    pub token_file: Option<std::path::PathBuf>,
    pub harness: HarnessOptions,
    pub browser_binary: Option<String>,
    pub axe_script: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    MissingCommand,
    UnknownCommand(String),
    NonUtf8Argument,
    TooManyArguments,
    UnknownOption(String),
    MissingValue(&'static str),
    Repeated(&'static str),
    Missing(&'static str),
    Invalid { flag: &'static str, reason: &'static str },
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingCommand => formatter.write_str("missing command")?,
            Self::UnknownCommand(command) => write!(formatter, "unknown command: {command}")?,
            Self::NonUtf8Argument => formatter.write_str("argument is not valid UTF-8")?,
            Self::TooManyArguments => formatter.write_str("too many arguments")?,
            Self::UnknownOption(flag) => write!(formatter, "unknown option: {flag}")?,
            Self::MissingValue(flag) => write!(formatter, "{flag} needs a value")?,
            Self::Repeated(flag) => write!(formatter, "{flag} given more than once")?,
            Self::Missing(flag) => write!(formatter, "missing {flag}")?,
            Self::Invalid { flag, reason } => write!(formatter, "{flag}: {reason}")?,
        }
        write!(formatter, "\n\n{USAGE}")
    }
}

impl std::error::Error for UsageError {}

impl Command {
    pub fn parse(arguments: impl Iterator<Item = std::ffi::OsString>) -> Result<Self, UsageError> {
        #[expect(
            clippy::disallowed_methods,
            reason = "garimpo-analyst reads shared MODEL_* provider settings once at startup"
        )]
        Self::parse_with_env(arguments, std::env::var_os)
    }

    pub fn parse_with_env(
        arguments: impl Iterator<Item = std::ffi::OsString>,
        lookup: impl Fn(&'static str) -> Option<std::ffi::OsString>,
    ) -> Result<Self, UsageError> {
        let mut words = Vec::new();
        for argument in arguments {
            if words.len() == ARGUMENTS_MAX {
                return Err(UsageError::TooManyArguments);
            }
            words.push(argument.into_string().map_err(|_| UsageError::NonUtf8Argument)?);
        }
        let mut words = words.into_iter();
        match words.next().as_deref() {
            None => Err(UsageError::MissingCommand),
            Some("--version") => Ok(Self::Version),
            Some("--help") => Ok(Self::Help),
            Some("run") => Ok(Self::Run(Box::new(RunOptions::parse(words, lookup)?))),
            Some("save-token") => save_token(words),
            Some(other) => Err(UsageError::UnknownCommand(other.to_owned())),
        }
    }
}

fn read_env(
    lookup: &impl Fn(&'static str) -> Option<std::ffi::OsString>,
    name: &'static str,
    flag: &'static str,
) -> Result<Option<String>, UsageError> {
    let Some(raw) = lookup(name) else {
        return Ok(None);
    };
    let text = raw.into_string().map_err(|_| UsageError::Invalid {
        flag,
        reason: "environment value is not valid UTF-8",
    })?;
    let trimmed = text.trim();
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

fn set_once(
    slot: &mut Option<String>,
    flag: &'static str,
    value: Option<String>,
) -> Result<(), UsageError> {
    let value = value.ok_or(UsageError::MissingValue(flag))?;
    if slot.replace(value).is_some() {
        return Err(UsageError::Repeated(flag));
    }
    Ok(())
}

fn absolute(flag: &'static str, raw: String) -> Result<std::path::PathBuf, UsageError> {
    let path = std::path::PathBuf::from(raw);
    if !path.is_absolute() {
        return Err(UsageError::Invalid { flag, reason: "must be an absolute path" });
    }
    Ok(path)
}

fn save_token(mut words: impl Iterator<Item = String>) -> Result<Command, UsageError> {
    let mut token_file = None;
    while let Some(flag) = words.next() {
        match flag.as_str() {
            "--token-file" => set_once(&mut token_file, "--token-file", words.next())?,
            _ => return Err(UsageError::UnknownOption(flag)),
        }
    }
    let token_file = token_file.ok_or(UsageError::Missing("--token-file"))?;
    Ok(Command::SaveToken { token_file: absolute("--token-file", token_file)? })
}

fn is_url(raw: &str, schemes: &[&str]) -> bool {
    let printable = raw.bytes().all(|byte| byte.is_ascii_graphic() && byte != b'"');
    printable
        && schemes
            .iter()
            .any(|scheme| raw.strip_prefix(scheme).is_some_and(|rest| !rest.is_empty()))
}

fn validate_binary(flag: &'static str, binary: &str) -> Result<(), UsageError> {
    if binary.trim().is_empty() || binary.contains('\0') {
        return Err(UsageError::Invalid { flag, reason: "must not be empty or contain NUL" });
    }
    Ok(())
}

impl RunOptions {
    fn parse(
        mut words: impl Iterator<Item = String>,
        lookup: impl Fn(&'static str) -> Option<std::ffi::OsString>,
    ) -> Result<Self, UsageError> {
        let mut server = None;
        let mut mcp_url = None;
        let mut state_dir = None;
        let mut token_file = None;
        let mut claude_binary = None;
        let mut claude_model = None;
        let mut model_provider = None;
        let mut model_name = None;
        let mut model_api_url = None;
        let mut model_api_key_file = None;
        let mut browser_binary = None;
        let mut axe_script = None;
        while let Some(flag) = words.next() {
            match flag.as_str() {
                "--server" => set_once(&mut server, "--server", words.next())?,
                "--mcp-url" => set_once(&mut mcp_url, "--mcp-url", words.next())?,
                "--state-dir" => set_once(&mut state_dir, "--state-dir", words.next())?,
                "--token-file" => set_once(&mut token_file, "--token-file", words.next())?,
                "--claude-binary" => {
                    set_once(&mut claude_binary, "--claude-binary", words.next())?;
                },
                "--claude-model" => set_once(&mut claude_model, "--claude-model", words.next())?,
                "--model-provider" => {
                    set_once(&mut model_provider, "--model-provider", words.next())?;
                },
                "--model-name" => set_once(&mut model_name, "--model-name", words.next())?,
                "--model-api-url" => {
                    set_once(&mut model_api_url, "--model-api-url", words.next())?;
                },
                "--model-api-key-file" => {
                    set_once(&mut model_api_key_file, "--model-api-key-file", words.next())?;
                },
                "--browser-binary" => {
                    set_once(&mut browser_binary, "--browser-binary", words.next())?;
                },
                "--axe-script" => set_once(&mut axe_script, "--axe-script", words.next())?,
                _ => return Err(UsageError::UnknownOption(flag)),
            }
        }
        let server = server.ok_or(UsageError::Missing("--server"))?;
        if !is_url(&server, &["http://"]) {
            return Err(UsageError::Invalid {
                flag: "--server",
                reason: "must be an http:// URL, as http://garimpo:50051; garimpo-analyst has no \
                         TLS built in, so reach the gRPC port inside the cluster or the tailnet",
            });
        }
        let mcp_url_raw = mcp_url.ok_or(UsageError::Missing("--mcp-url"))?;
        let mcp_url =
            crate::api::Endpoint::parse(&mcp_url_raw).map_err(|_| UsageError::Invalid {
                flag: "--mcp-url",
                reason: "must be an http:// or https:// URL, as https://garimpo.example/mcp",
            })?;
        let state_dir =
            absolute("--state-dir", state_dir.ok_or(UsageError::Missing("--state-dir"))?)?;
        let token_file = token_file.map(|raw| absolute("--token-file", raw)).transpose()?;
        if let Some(binary) = &browser_binary {
            validate_binary("--browser-binary", binary)?;
        }
        let axe_script = axe_script.map(|raw| absolute("--axe-script", raw)).transpose()?;
        if axe_script.is_some() && browser_binary.is_none() {
            return Err(UsageError::Invalid {
                flag: "--axe-script",
                reason: "needs --browser-binary, which opens the pages to check",
            });
        }
        let provider_raw = match model_provider {
            Some(value) => Some(value),
            None => read_env(&lookup, "MODEL_PROVIDER", "--model-provider")?,
        };
        let name_raw = match model_name {
            Some(value) => Some(value),
            None => read_env(&lookup, "MODEL_NAME", "--model-name")?,
        };
        let api_url_raw = match model_api_url {
            Some(value) => Some(value),
            None => read_env(&lookup, "MODEL_API_URL", "--model-api-url")?,
        };
        let api_key_file_raw = match model_api_key_file {
            Some(value) => Some(value),
            None => read_env(&lookup, "MODEL_API_KEY_FILE", "--model-api-key-file")?,
        };
        let harness = parse_harness_options(
            claude_binary,
            claude_model,
            provider_raw.as_deref(),
            name_raw,
            api_url_raw,
            api_key_file_raw,
        )?;
        Ok(Self { server, mcp_url, state_dir, token_file, harness, browser_binary, axe_script })
    }
}

fn parse_harness_options(
    claude_binary: Option<String>,
    claude_model: Option<String>,
    provider_raw: Option<&str>,
    name_raw: Option<String>,
    api_url_raw: Option<String>,
    api_key_file_raw: Option<String>,
) -> Result<HarnessOptions, UsageError> {
    let api_provider = match provider_raw.map(|raw| raw.trim().to_ascii_lowercase()) {
        None => {
            if api_key_file_raw.is_none() {
                if name_raw.is_some() {
                    return Err(UsageError::Invalid {
                        flag: "--model-name",
                        reason: "requires --model-api-key-file (or MODEL_API_KEY_FILE)",
                    });
                }
                if api_url_raw.is_some() {
                    return Err(UsageError::Invalid {
                        flag: "--model-api-url",
                        reason: "requires --model-api-key-file (or MODEL_API_KEY_FILE)",
                    });
                }
                None
            } else {
                Some(crate::api::Provider::Anthropic)
            }
        },
        Some(ref name) if name == crate::claude::NAME => {
            if api_key_file_raw.is_some() {
                return Err(UsageError::Invalid {
                    flag: "--model-api-key-file",
                    reason: "cannot be used when --model-provider is 'claude'",
                });
            }
            if name_raw.is_some() {
                return Err(UsageError::Invalid {
                    flag: "--model-name",
                    reason: "cannot be used when --model-provider is 'claude'; use --claude-model",
                });
            }
            if api_url_raw.is_some() {
                return Err(UsageError::Invalid {
                    flag: "--model-api-url",
                    reason: "cannot be used when --model-provider is 'claude'",
                });
            }
            None
        },
        Some(ref name) => {
            Some(crate::api::Provider::parse(name).map_err(|_| UsageError::Invalid {
                flag: "--model-provider",
                reason: "must be 'claude', 'anthropic', or 'openai'",
            })?)
        },
    };
    let Some(provider) = api_provider else {
        let binary = claude_binary.unwrap_or_else(|| CLAUDE_BINARY_DEFAULT.to_owned());
        validate_binary("--claude-binary", &binary)?;
        let model = claude_model
            .map(|raw| {
                crate::harness::ModelName::parse(&raw).map_err(|_| UsageError::Invalid {
                    flag: "--claude-model",
                    reason: "must be a model's name, as sonnet",
                })
            })
            .transpose()?;
        return Ok(HarnessOptions::Claude { binary, model });
    };
    if claude_binary.is_some() {
        return Err(UsageError::Invalid {
            flag: "--claude-binary",
            reason: "cannot be used with an API model provider",
        });
    }
    if claude_model.is_some() {
        return Err(UsageError::Invalid {
            flag: "--claude-model",
            reason: "cannot be used with an API model provider; use --model-name",
        });
    }
    let api_key_file = absolute(
        "--model-api-key-file",
        api_key_file_raw.ok_or(UsageError::Missing("--model-api-key-file"))?,
    )?;
    let raw_model = name_raw.ok_or(UsageError::Missing("--model-name"))?;
    let model = crate::harness::ModelName::parse(&raw_model).map_err(|_| UsageError::Invalid {
        flag: "--model-name",
        reason: "must be a model's name, as claude-sonnet-4-20250514 or gpt-4.1",
    })?;
    let api_url = match api_url_raw {
        Some(url) => crate::api::Endpoint::parse(&url).map_err(|_| UsageError::Invalid {
            flag: "--model-api-url",
            reason: "must be an http:// or https:// URL without query, fragment or userinfo",
        })?,
        None => provider.default_endpoint(),
    };
    Ok(HarnessOptions::Api(ApiOptions { provider, model, api_url, api_key_file }))
}

#[cfg(test)]
mod tests {
    const REQUIRED: [&str; 6] = [
        "--server",
        "http://garimpo:50051",
        "--mcp-url",
        "https://garimpo.example/mcp",
        "--state-dir",
        "/var/lib/garimpo-analyst",
    ];

    fn parse(words: &[&str]) -> Result<crate::options::Command, crate::options::UsageError> {
        crate::options::Command::parse_with_env(words.iter().map(std::ffi::OsString::from), |_| {
            None
        })
    }

    fn run(more: &[&str]) -> Result<crate::options::RunOptions, crate::options::UsageError> {
        run_with_env(more, &[])
    }

    fn run_with_env(
        more: &[&str],
        env: &[(&str, &str)],
    ) -> Result<crate::options::RunOptions, crate::options::UsageError> {
        let words = [&["run"][..], &REQUIRED, more].concat();
        crate::options::Command::parse_with_env(
            words.iter().map(std::ffi::OsString::from),
            |name| {
                env.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| std::ffi::OsString::from(value))
            },
        )
        .map(|command| match command {
            crate::options::Command::Run(options) => *options,
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn run_needs_both_endpoints_and_a_state_dir() {
        let options = run(&[]).unwrap();
        assert_eq!(
            options.harness,
            crate::options::HarnessOptions::Claude { binary: "claude".to_owned(), model: None }
        );
        assert_eq!(options.token_file, None);
        for missing in [0, 2, 4] {
            let mut words = vec!["run"];
            words.extend(REQUIRED.iter().enumerate().filter_map(|(index, word)| {
                (index != missing && index != missing + 1).then_some(*word)
            }));
            let error = parse(&words).unwrap_err();
            assert_eq!(error, crate::options::UsageError::Missing(REQUIRED[missing]));
        }
        assert_eq!(options.browser_binary, None);
        let browser = run(&["--browser-binary", "google-chrome"]).unwrap();
        assert_eq!(browser.browser_binary.as_deref(), Some("google-chrome"));
        let axe = ["--axe-script", "/axe.min.js"];
        assert!(run(&axe).is_err());
        let both = run(&[&["--browser-binary", "google-chrome"][..], &axe].concat()).unwrap();
        assert_eq!(both.axe_script.unwrap(), std::path::Path::new("/axe.min.js"));
        let model = run(&["--claude-model", "sonnet", "--token-file", "/run/pair"]).unwrap();
        assert_eq!(
            model.harness,
            crate::options::HarnessOptions::Claude {
                binary: "claude".to_owned(),
                model: Some(crate::harness::ModelName::parse("sonnet").unwrap()),
            }
        );
        assert_eq!(model.token_file.as_deref(), Some(std::path::Path::new("/run/pair")));
    }

    #[test]
    fn unified_model_env_and_cli_flags_configure_api_harness() {
        let from_env = run_with_env(
            &[],
            &[
                ("MODEL_PROVIDER", "openai"),
                ("MODEL_NAME", "gpt-4.1"),
                ("MODEL_API_KEY_FILE", "/run/secrets/openai-key"),
            ],
        )
        .unwrap();
        assert_eq!(
            from_env.harness,
            crate::options::HarnessOptions::Api(crate::options::ApiOptions {
                provider: crate::api::Provider::OpenAi,
                model: crate::harness::ModelName::parse("gpt-4.1").unwrap(),
                api_url: crate::api::Provider::OpenAi.default_endpoint(),
                api_key_file: std::path::PathBuf::from("/run/secrets/openai-key"),
            })
        );

        let default_anthropic = run_with_env(
            &[],
            &[
                ("MODEL_NAME", "claude-sonnet-4-20250514"),
                ("MODEL_API_KEY_FILE", "/run/secrets/anthropic-key"),
            ],
        )
        .unwrap();
        assert_eq!(
            default_anthropic.harness,
            crate::options::HarnessOptions::Api(crate::options::ApiOptions {
                provider: crate::api::Provider::Anthropic,
                model: crate::harness::ModelName::parse("claude-sonnet-4-20250514").unwrap(),
                api_url: crate::api::Provider::Anthropic.default_endpoint(),
                api_key_file: std::path::PathBuf::from("/run/secrets/anthropic-key"),
            })
        );

        let cli_overrides_env = run_with_env(
            &[
                "--model-provider",
                "anthropic",
                "--model-name",
                "claude-opus-4-20250514",
                "--model-api-url",
                "https://proxy.example/anthropic",
                "--model-api-key-file",
                "/run/secrets/cli-key",
            ],
            &[
                ("MODEL_PROVIDER", "openai"),
                ("MODEL_NAME", "gpt-4.1"),
                ("MODEL_API_URL", "https://ignored.example"),
                ("MODEL_API_KEY_FILE", "/run/secrets/env-key"),
            ],
        )
        .unwrap();
        assert_eq!(
            cli_overrides_env.harness,
            crate::options::HarnessOptions::Api(crate::options::ApiOptions {
                provider: crate::api::Provider::Anthropic,
                model: crate::harness::ModelName::parse("claude-opus-4-20250514").unwrap(),
                api_url: crate::api::Endpoint::parse("https://proxy.example/anthropic").unwrap(),
                api_key_file: std::path::PathBuf::from("/run/secrets/cli-key"),
            })
        );

        let explicit_claude =
            run_with_env(&["--claude-model", "sonnet"], &[("MODEL_PROVIDER", "claude")]).unwrap();
        assert_eq!(
            explicit_claude.harness,
            crate::options::HarnessOptions::Claude {
                binary: "claude".to_owned(),
                model: Some(crate::harness::ModelName::parse("sonnet").unwrap()),
            }
        );
    }

    #[test]
    fn refuses_invalid_api_provider_configurations() {
        assert!(run_with_env(&[], &[("MODEL_PROVIDER", "gemini")]).is_err());
        assert!(run_with_env(&[], &[("MODEL_NAME", "gpt-4.1")]).is_err());
        assert!(run_with_env(&[], &[("MODEL_API_URL", "https://api.openai.com")]).is_err());
        assert!(run_with_env(&[], &[("MODEL_PROVIDER", "openai")]).is_err());
        assert!(
            run_with_env(&[], &[("MODEL_PROVIDER", "openai"), ("MODEL_API_KEY_FILE", "/run/key")])
                .is_err()
        );
        assert!(
            run_with_env(
                &[],
                &[
                    ("MODEL_PROVIDER", "openai"),
                    ("MODEL_NAME", "gpt-4.1"),
                    ("MODEL_API_KEY_FILE", "relative/key"),
                ]
            )
            .is_err()
        );
        assert!(
            run_with_env(
                &[],
                &[
                    ("MODEL_PROVIDER", "openai"),
                    ("MODEL_NAME", "gpt-4.1"),
                    ("MODEL_API_KEY_FILE", "/run/key"),
                    ("MODEL_API_URL", "ftp://bad.example"),
                ]
            )
            .is_err()
        );
        assert!(
            run_with_env(
                &[],
                &[
                    ("MODEL_PROVIDER", "openai"),
                    ("MODEL_NAME", "gpt-4.1"),
                    ("MODEL_API_KEY_FILE", "/run/key"),
                    ("MODEL_API_URL", "https://api.openai.com/v1?bad=1"),
                ]
            )
            .is_err()
        );
        assert!(
            run_with_env(&[], &[("MODEL_PROVIDER", "claude"), ("MODEL_API_KEY_FILE", "/run/key")])
                .is_err()
        );
        assert!(
            run_with_env(&[], &[("MODEL_PROVIDER", "claude"), ("MODEL_NAME", "sonnet")]).is_err()
        );
        assert!(
            run_with_env(
                &[],
                &[("MODEL_PROVIDER", "claude"), ("MODEL_API_URL", "https://proxy.example")]
            )
            .is_err()
        );
        assert!(
            run_with_env(
                &["--claude-model", "sonnet"],
                &[
                    ("MODEL_PROVIDER", "openai"),
                    ("MODEL_NAME", "gpt-4.1"),
                    ("MODEL_API_KEY_FILE", "/run/key"),
                ]
            )
            .is_err()
        );
        assert!(
            run_with_env(
                &["--claude-binary", "/bin/claude"],
                &[
                    ("MODEL_PROVIDER", "openai"),
                    ("MODEL_NAME", "gpt-4.1"),
                    ("MODEL_API_KEY_FILE", "/run/key"),
                ]
            )
            .is_err()
        );
    }

    #[test]
    fn save_token_needs_an_absolute_file() {
        let token_file = std::path::PathBuf::from("/s/token");
        assert_eq!(
            parse(&["save-token", "--token-file", "/s/token"]),
            Ok(crate::options::Command::SaveToken { token_file })
        );
        assert_eq!(
            parse(&["save-token"]),
            Err(crate::options::UsageError::Missing("--token-file"))
        );
        for refused in [&["--token-file", "relative"][..], &["--server", "http://g"]] {
            assert!(parse(&[&["save-token"], refused].concat()).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn refuses_what_it_cannot_use() {
        for refused in [
            &["--bare", "x"][..],
            &["--server", "http://again:1"],
            &["--token-file"],
            &["--token-file", "relative"],
            &["--claude-binary", " "],
            &["--browser-binary", ""],
            &["--claude-model", "--bare"],
            &["--claude-model", "a b"],
        ] {
            assert!(run(refused).is_err(), "{refused:?}");
        }
        let tls = ["run", "--server", "https://g:1", "--mcp-url", "http://g", "--state-dir", "/s"];
        assert!(parse(&tls).unwrap_err().to_string().contains("no TLS built in"));
        let quote = ["run", "--server", "http://g", "--mcp-url", "http://\"", "--state-dir", "/s"];
        assert!(parse(&quote).is_err());
        assert_eq!(parse(&[]), Err(crate::options::UsageError::MissingCommand));
        assert_eq!(parse(&["--help"]), Ok(crate::options::Command::Help));
        assert_eq!(parse(&["--version"]), Ok(crate::options::Command::Version));
    }
}
