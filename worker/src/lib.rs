pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
usage: garimpo-worker <command>

commands:
  info       show detected machine capabilities and nix system
  --version  print garimpo-worker version
  --help     show this help message";

const _: () = assert!(matches!(VERSION.as_bytes(), [_, ..]));
const _: () = assert!(matches!(USAGE.as_bytes(), [_, ..]));
const _: () =
    assert!(NixSystem::from_rust_target(std::env::consts::ARCH, std::env::consts::OS).is_some());

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Info,
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    MissingCommand,
    NonUtf8Argument,
    UnknownCommand(String),
    UnexpectedArgument(String),
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingCommand => write!(f, "missing command\n\n{USAGE}"),
            Self::NonUtf8Argument => write!(f, "argument is not valid UTF-8\n\n{USAGE}"),
            Self::UnknownCommand(command) => write!(f, "unknown command: {command}\n\n{USAGE}"),
            Self::UnexpectedArgument(argument) => {
                write!(f, "unexpected argument: {argument}\n\n{USAGE}")
            },
        }
    }
}

impl std::error::Error for UsageError {}

impl Command {
    pub fn parse<I, S>(args: I) -> Result<Self, UsageError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let mut iter = args.into_iter();
        let Some(first) = iter.next() else {
            return Err(UsageError::MissingCommand);
        };
        let Some(first) = first.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        let command = match first {
            "info" => Self::Info,
            "--version" | "-V" | "version" => Self::Version,
            "--help" | "-h" | "help" => Self::Help,
            other => return Err(UsageError::UnknownCommand(other.to_owned())),
        };
        if let Some(extra) = iter.next() {
            let Some(extra) = extra.as_ref().to_str() else {
                return Err(UsageError::NonUtf8Argument);
            };
            return Err(UsageError::UnexpectedArgument(extra.to_owned()));
        }
        Ok(command)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixSystem {
    X86_64Linux,
    Aarch64Linux,
    I686Linux,
    X86_64Darwin,
    Aarch64Darwin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedTarget {
    arch: String,
    os: String,
}

impl std::fmt::Display for UnsupportedTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unsupported target: arch={}, os={}", self.arch, self.os)
    }
}

impl std::error::Error for UnsupportedTarget {}

impl NixSystem {
    #[must_use]
    pub const fn from_rust_target(rust_arch: &str, rust_os: &str) -> Option<Self> {
        match (rust_arch.as_bytes(), rust_os.as_bytes()) {
            (b"x86_64", b"linux") => Some(Self::X86_64Linux),
            (b"aarch64", b"linux") => Some(Self::Aarch64Linux),
            (b"x86", b"linux") => Some(Self::I686Linux),
            (b"x86_64", b"macos") => Some(Self::X86_64Darwin),
            (b"aarch64", b"macos") => Some(Self::Aarch64Darwin),
            _ => None,
        }
    }

    pub fn parse_rust_target(rust_arch: &str, rust_os: &str) -> Result<Self, UnsupportedTarget> {
        Self::from_rust_target(rust_arch, rust_os)
            .ok_or_else(|| UnsupportedTarget { arch: rust_arch.to_owned(), os: rust_os.to_owned() })
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X86_64Linux => "x86_64-linux",
            Self::Aarch64Linux => "aarch64-linux",
            Self::I686Linux => "i686-linux",
            Self::X86_64Darwin => "x86_64-darwin",
            Self::Aarch64Darwin => "aarch64-darwin",
        }
    }

    #[must_use]
    pub const fn rust_arch(self) -> &'static str {
        match self {
            Self::X86_64Linux | Self::X86_64Darwin => "x86_64",
            Self::Aarch64Linux | Self::Aarch64Darwin => "aarch64",
            Self::I686Linux => "x86",
        }
    }

    #[must_use]
    pub const fn rust_os(self) -> &'static str {
        match self {
            Self::X86_64Linux | Self::Aarch64Linux | Self::I686Linux => "linux",
            Self::X86_64Darwin | Self::Aarch64Darwin => "macos",
        }
    }
}

impl std::fmt::Display for NixSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug)]
pub enum DetectError {
    UnsupportedTarget(UnsupportedTarget),
    Parallelism(std::io::Error),
    CoreCountOverflow(usize),
}

impl std::fmt::Display for DetectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedTarget(error) => std::fmt::Display::fmt(error, f),
            Self::Parallelism(error) => write!(f, "failed to detect CPU cores: {error}"),
            Self::CoreCountOverflow(count) => write!(f, "CPU core count exceeds u32::MAX: {count}"),
        }
    }
}

impl std::error::Error for DetectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnsupportedTarget(error) => Some(error),
            Self::Parallelism(error) => Some(error),
            Self::CoreCountOverflow(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostInfo {
    nix_system: NixSystem,
    cpu_cores: std::num::NonZeroU32,
}

impl HostInfo {
    pub fn detect() -> Result<Self, DetectError> {
        let nix_system = NixSystem::parse_rust_target(std::env::consts::ARCH, std::env::consts::OS)
            .map_err(DetectError::UnsupportedTarget)?;
        let parallelism = std::thread::available_parallelism().map_err(DetectError::Parallelism)?;
        let cpu_cores = std::num::NonZeroU32::try_from(parallelism)
            .map_err(|_| DetectError::CoreCountOverflow(parallelism.get()))?;
        Ok(Self { nix_system, cpu_cores })
    }

    #[must_use]
    pub const fn os(self) -> &'static str {
        self.nix_system.rust_os()
    }

    #[must_use]
    pub const fn arch(self) -> &'static str {
        self.nix_system.rust_arch()
    }

    #[must_use]
    pub const fn nix_system(self) -> NixSystem {
        self.nix_system
    }

    #[must_use]
    pub const fn cpu_cores(self) -> std::num::NonZeroU32 {
        self.cpu_cores
    }
}

#[derive(Debug)]
pub enum RunError {
    Detect(DetectError),
    Write(std::io::Error),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Detect(error) => std::fmt::Display::fmt(error, f),
            Self::Write(error) => std::fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for RunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Detect(error) => Some(error),
            Self::Write(error) => Some(error),
        }
    }
}

pub fn run(command: &Command, out: &mut impl std::io::Write) -> Result<(), RunError> {
    match command {
        Command::Info => {
            let host = HostInfo::detect().map_err(RunError::Detect)?;
            writeln!(out, "version: {VERSION}").map_err(RunError::Write)?;
            writeln!(out, "os: {}", host.os()).map_err(RunError::Write)?;
            writeln!(out, "arch: {}", host.arch()).map_err(RunError::Write)?;
            writeln!(out, "nix_system: {}", host.nix_system()).map_err(RunError::Write)?;
            writeln!(out, "cpu_cores: {}", host.cpu_cores()).map_err(RunError::Write)?;
        },
        Command::Version => {
            writeln!(out, "garimpo-worker {VERSION}").map_err(RunError::Write)?;
        },
        Command::Help => {
            writeln!(out, "{USAGE}").map_err(RunError::Write)?;
        },
    }
    out.flush().map_err(RunError::Write)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_known_commands() {
        assert_eq!(crate::Command::parse(["info"]), Ok(crate::Command::Info));
        assert_eq!(crate::Command::parse(["--version"]), Ok(crate::Command::Version));
        assert_eq!(crate::Command::parse(["-V"]), Ok(crate::Command::Version));
        assert_eq!(crate::Command::parse(["version"]), Ok(crate::Command::Version));
        assert_eq!(crate::Command::parse(["--help"]), Ok(crate::Command::Help));
        assert_eq!(crate::Command::parse(["-h"]), Ok(crate::Command::Help));
        assert_eq!(crate::Command::parse(["help"]), Ok(crate::Command::Help));
    }

    #[test]
    fn rejects_missing_unknown_empty_or_extra_arguments() {
        assert_eq!(
            crate::Command::parse::<[&str; 0], &str>([]),
            Err(crate::UsageError::MissingCommand)
        );
        assert_eq!(
            crate::Command::parse([""]),
            Err(crate::UsageError::UnknownCommand(String::new()))
        );
        assert_eq!(
            crate::Command::parse(["bogus"]),
            Err(crate::UsageError::UnknownCommand("bogus".to_owned()))
        );
        assert_eq!(
            crate::Command::parse(["info", "extra"]),
            Err(crate::UsageError::UnexpectedArgument("extra".to_owned()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_utf8_arguments_without_panicking() {
        use std::os::unix::ffi::OsStrExt as _;

        let invalid = std::ffi::OsStr::from_bytes(&[0xff]);
        assert_eq!(crate::Command::parse([invalid]), Err(crate::UsageError::NonUtf8Argument));
        assert_eq!(
            crate::Command::parse([std::ffi::OsStr::new("info"), invalid]),
            Err(crate::UsageError::NonUtf8Argument)
        );
    }

    #[test]
    fn parses_supported_nix_systems_and_rejects_unknown_targets() {
        let cases = [
            ("x86_64", "linux", crate::NixSystem::X86_64Linux, "x86_64-linux"),
            ("aarch64", "linux", crate::NixSystem::Aarch64Linux, "aarch64-linux"),
            ("x86", "linux", crate::NixSystem::I686Linux, "i686-linux"),
            ("x86_64", "macos", crate::NixSystem::X86_64Darwin, "x86_64-darwin"),
            ("aarch64", "macos", crate::NixSystem::Aarch64Darwin, "aarch64-darwin"),
        ];
        for (arch, os, expected, text) in cases {
            let parsed = crate::NixSystem::parse_rust_target(arch, os).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), text);
            assert_eq!(parsed.rust_arch(), arch);
            assert_eq!(parsed.rust_os(), os);
        }

        for (arch, os) in [("", ""), ("x86_64", ""), ("", "linux"), ("x86_64", "windows")] {
            assert!(
                crate::NixSystem::parse_rust_target(arch, os).is_err(),
                "expected rejection for ({arch:?}, {os:?})"
            );
        }
    }

    #[test]
    fn writes_expected_command_output() {
        let mut buf = Vec::new();
        assert!(crate::run(&crate::Command::Version, &mut buf).is_ok());
        assert_eq!(String::from_utf8_lossy(&buf), format!("garimpo-worker {}\n", crate::VERSION));

        buf.clear();
        assert!(crate::run(&crate::Command::Info, &mut buf).is_ok());
        let info = String::from_utf8_lossy(&buf);
        let host = crate::HostInfo::detect().unwrap();
        assert!(info.contains(&format!("os: {}\n", host.os())));
        assert!(info.contains(&format!("arch: {}\n", host.arch())));
        assert!(info.contains(&format!("nix_system: {}\n", host.nix_system())));
        assert!(info.contains(&format!("cpu_cores: {}\n", host.cpu_cores())));
    }
}
