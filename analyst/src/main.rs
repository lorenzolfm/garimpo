use std::io::Write as _;
use tracing_subscriber::util::SubscriberInitExt as _;

fn main() -> std::process::ExitCode {
    let command = match garimpo_analyst::options::Command::parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            drop(writeln!(std::io::stderr().lock(), "{error}"));
            return std::process::ExitCode::from(2);
        },
    };
    let options = match command {
        garimpo_analyst::options::Command::Help => {
            drop(writeln!(std::io::stdout().lock(), "{}", garimpo_analyst::options::USAGE));
            return std::process::ExitCode::SUCCESS;
        },
        garimpo_analyst::options::Command::Version => {
            let version = env!("CARGO_PKG_VERSION");
            drop(writeln!(std::io::stdout().lock(), "garimpo-analyst {version}"));
            return std::process::ExitCode::SUCCESS;
        },
        garimpo_analyst::options::Command::Run(options) => options,
    };
    let filter = tracing_subscriber::EnvFilter::builder()
        .with_default_directive(tracing::level_filters::LevelFilter::INFO.into())
        .from_env_lossy();
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).finish().init();
    if let Err(error) = garimpo_analyst::run(*options) {
        drop(writeln!(std::io::stderr().lock(), "garimpo-analyst: {error}"));
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
