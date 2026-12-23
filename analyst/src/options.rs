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
  --claude-binary <path>  path or name of the claude binary (default: claude)
  --claude-model <model>  the model claude runs (default: claude's own)
  --browser-binary <path>  path or name of a Chrome or Chromium that captures pages and
                          draws designs; without it, design loops wait for a runner
                          that has one
  --axe-script <file>     axe-core's axe.min.js, which then checks the accessibility of
                          the pages that a loop visits; without it, only the runner's
                          own checks do

options (save-token):
  --token-file <file>     where to save the token, as for run (required)";

const ARGUMENTS_MAX: usize = 32;
const CLAUDE_BINARY_DEFAULT: &str = "claude";
const MODEL_BYTES_MAX: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Run(Box<RunOptions>),
    SaveToken { token_file: std::path::PathBuf },
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    pub server: String,
    pub mcp_url: String,
    pub state_dir: std::path::PathBuf,
    pub token_file: Option<std::path::PathBuf>,
    pub claude_binary: String,
    pub claude_model: Option<String>,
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
            Some("run") => Ok(Self::Run(Box::new(RunOptions::parse(words)?))),
            Some("save-token") => save_token(words),
            Some(other) => Err(UsageError::UnknownCommand(other.to_owned())),
        }
    }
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

impl RunOptions {
    fn parse(mut words: impl Iterator<Item = String>) -> Result<Self, UsageError> {
        let mut server = None;
        let mut mcp_url = None;
        let mut state_dir = None;
        let mut token_file = None;
        let mut claude_binary = None;
        let mut claude_model = None;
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
        let mcp_url = mcp_url.ok_or(UsageError::Missing("--mcp-url"))?;
        if !is_url(&mcp_url, &["http://", "https://"]) {
            return Err(UsageError::Invalid {
                flag: "--mcp-url",
                reason: "must be an http:// or https:// URL, as https://garimpo.example/mcp",
            });
        }
        let state_dir =
            absolute("--state-dir", state_dir.ok_or(UsageError::Missing("--state-dir"))?)?;
        let token_file = token_file.map(|raw| absolute("--token-file", raw)).transpose()?;
        let claude_binary = claude_binary.unwrap_or_else(|| CLAUDE_BINARY_DEFAULT.to_owned());
        for (flag, binary) in [
            ("--claude-binary", Some(&claude_binary)),
            ("--browser-binary", browser_binary.as_ref()),
        ] {
            if binary.is_some_and(|binary| binary.trim().is_empty() || binary.contains('\0')) {
                return Err(UsageError::Invalid {
                    flag,
                    reason: "must not be empty or contain NUL",
                });
            }
        }
        let axe_script = axe_script.map(|raw| absolute("--axe-script", raw)).transpose()?;
        if axe_script.is_some() && browser_binary.is_none() {
            return Err(UsageError::Invalid {
                flag: "--axe-script",
                reason: "needs --browser-binary, which opens the pages to check",
            });
        }
        let is_model = |model: &String| {
            model.len() <= MODEL_BYTES_MAX
                && model.starts_with(|first: char| first.is_ascii_alphanumeric())
                && model
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"[]._:-".contains(&byte))
        };
        if claude_model.as_ref().is_some_and(|model| !is_model(model)) {
            return Err(UsageError::Invalid {
                flag: "--claude-model",
                reason: "must be a model's name, as sonnet",
            });
        }
        Ok(Self {
            server,
            mcp_url,
            state_dir,
            token_file,
            claude_binary,
            claude_model,
            browser_binary,
            axe_script,
        })
    }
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
        crate::options::Command::parse(words.iter().map(std::ffi::OsString::from))
    }

    fn run(more: &[&str]) -> Result<crate::options::RunOptions, crate::options::UsageError> {
        let words = [&["run"][..], &REQUIRED, more].concat();
        parse(&words).map(|command| match command {
            crate::options::Command::Run(options) => *options,
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn run_needs_both_endpoints_and_a_state_dir() {
        let options = run(&[]).unwrap();
        assert_eq!(options.claude_binary, "claude");
        assert_eq!((options.token_file, options.claude_model), (None, None));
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
        assert_eq!(model.claude_model.as_deref(), Some("sonnet"));
        assert_eq!(model.token_file.as_deref(), Some(std::path::Path::new("/run/pair")));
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
