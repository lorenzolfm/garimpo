use std::io::Write as _;

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1);
    let command = match garimpo_worker::Command::parse(args) {
        Ok(command) => command,
        Err(error) => {
            drop(writeln!(std::io::stderr().lock(), "{error}"));
            return std::process::ExitCode::from(2);
        },
    };

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::builder()
                .with_default_directive(tracing::level_filters::LevelFilter::INFO.into())
                .from_env_lossy(),
        )
        .init();

    if let Err(error) = garimpo_worker::run(&command, &mut std::io::stdout().lock()) {
        drop(writeln!(std::io::stderr().lock(), "garimpo-worker: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
