use std::io::Write as _;
use tracing_subscriber::util::SubscriberInitExt as _;

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1);
    let command = match garimpo_worker::Command::parse(args) {
        Ok(command) => command,
        Err(error) => {
            drop(writeln!(std::io::stderr().lock(), "{error}"));
            return std::process::ExitCode::from(2);
        },
    };
    let log_format = match garimpo_worker::logging::log_format_from_env() {
        Ok(format) => format,
        Err(error) => {
            drop(writeln!(std::io::stderr().lock(), "{error}"));
            return std::process::ExitCode::from(2);
        },
    };

    let filter = tracing_subscriber::EnvFilter::builder()
        .with_default_directive(tracing::level_filters::LevelFilter::INFO.into())
        .from_env_lossy();
    garimpo_worker::logging::subscriber(log_format, filter, std::io::stderr).init();

    if let Err(error) = garimpo_worker::run(&command, &mut std::io::stdout().lock()) {
        drop(writeln!(std::io::stderr().lock(), "garimpo-worker: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
