use std::fmt;
use std::io;
use std::num::NonZeroUsize;
use std::thread;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
usage: ci-worker <command>

commands:
  info       show detected machine capabilities and nix system
  --version  print ci-worker version
  --help     show this help message";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Info,
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError {
    message: String,
}

impl UsageError {
    fn new(message: impl Into<String>) -> Self {
        Self { message: message.into() }
    }
}

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\n\n{USAGE}", self.message)
    }
}

impl std::error::Error for UsageError {}

impl Command {
    pub fn parse<I, S>(args: I) -> Result<Self, UsageError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut iter = args.into_iter();
        let Some(first) = iter.next() else {
            return Err(UsageError::new("missing command"));
        };
        let command = match first.as_ref() {
            "info" => Self::Info,
            "--version" | "-V" | "version" => Self::Version,
            "--help" | "-h" | "help" => Self::Help,
            other => return Err(UsageError::new(format!("unknown command: {other}"))),
        };
        if let Some(extra) = iter.next() {
            return Err(UsageError::new(format!("unexpected argument: {}", extra.as_ref())));
        }
        Ok(command)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostInfo {
    pub os: &'static str,
    pub arch: &'static str,
    pub nix_system: String,
    pub cpu_cores: NonZeroUsize,
}

impl HostInfo {
    #[must_use]
    pub fn detect() -> Self {
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        let cpu_cores = thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
        let nix_system = nix_system_tuple(arch, os);
        Self { os, arch, nix_system, cpu_cores }
    }
}

#[must_use]
pub fn nix_system_tuple(rust_arch: &str, rust_os: &str) -> String {
    let nix_arch = match rust_arch {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i686",
        other => other,
    };
    let nix_os = match rust_os {
        "macos" => "darwin",
        other => other,
    };
    format!("{nix_arch}-{nix_os}")
}

pub fn run(command: &Command, out: &mut impl io::Write) -> io::Result<()> {
    match command {
        Command::Info => {
            let host = HostInfo::detect();
            writeln!(out, "version: {VERSION}")?;
            writeln!(out, "os: {}", host.os)?;
            writeln!(out, "arch: {}", host.arch)?;
            writeln!(out, "nix_system: {}", host.nix_system)?;
            writeln!(out, "cpu_cores: {}", host.cpu_cores)?;
        },
        Command::Version => {
            writeln!(out, "ci-worker {VERSION}")?;
        },
        Command::Help => {
            writeln!(out, "{USAGE}")?;
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Command, HostInfo, VERSION, nix_system_tuple, run};

    #[test]
    fn parses_known_commands() {
        assert_eq!(Command::parse(["info"]), Ok(Command::Info));
        assert_eq!(Command::parse(["--version"]), Ok(Command::Version));
        assert_eq!(Command::parse(["-V"]), Ok(Command::Version));
        assert_eq!(Command::parse(["version"]), Ok(Command::Version));
        assert_eq!(Command::parse(["--help"]), Ok(Command::Help));
        assert_eq!(Command::parse(["-h"]), Ok(Command::Help));
        assert_eq!(Command::parse(["help"]), Ok(Command::Help));
    }

    #[test]
    fn rejects_missing_unknown_or_extra_arguments() {
        assert!(Command::parse::<[&str; 0], &str>([]).is_err());
        assert!(Command::parse(["bogus"]).is_err());
        assert!(Command::parse(["info", "extra"]).is_err());
    }

    #[test]
    fn formats_nix_system_tuples() {
        assert_eq!(nix_system_tuple("x86_64", "linux"), "x86_64-linux");
        assert_eq!(nix_system_tuple("aarch64", "linux"), "aarch64-linux");
        assert_eq!(nix_system_tuple("aarch64", "macos"), "aarch64-darwin");
        assert_eq!(nix_system_tuple("x86", "linux"), "i686-linux");
    }

    #[test]
    fn writes_expected_command_output() {
        let mut buf = Vec::new();
        assert!(run(&Command::Version, &mut buf).is_ok());
        assert_eq!(String::from_utf8_lossy(&buf), format!("ci-worker {VERSION}\n"));

        buf.clear();
        assert!(run(&Command::Info, &mut buf).is_ok());
        let info = String::from_utf8_lossy(&buf);
        let host = HostInfo::detect();
        assert!(info.contains(&format!("nix_system: {}\n", host.nix_system)));
        assert!(info.contains(&format!("cpu_cores: {}\n", host.cpu_cores)));
    }
}
