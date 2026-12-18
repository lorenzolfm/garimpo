use std::io::Write as _;

const EXIT_USAGE: u8 = 2;
const EXIT_INTERRUPTED: u8 = 130;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let command = match garimpo_cli::args::Command::parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            drop(writeln!(std::io::stderr().lock(), "{error}"));
            return std::process::ExitCode::from(EXIT_USAGE);
        },
    };

    let env = garimpo_cli::config::EnvVars::from_process();
    let mut stdout = std::io::stdout();
    let mut stderr = std::io::stderr();

    match garimpo_cli::run_with_shutdown(
        &command,
        &env,
        &mut stdout,
        &mut stderr,
        garimpo_cli::commands::shutdown_signal(),
    )
    .await
    {
        Ok(garimpo_cli::commands::RunOutcome::Success) => std::process::ExitCode::SUCCESS,
        Ok(garimpo_cli::commands::RunOutcome::RunFailed) => std::process::ExitCode::FAILURE,
        Ok(garimpo_cli::commands::RunOutcome::Interrupted) => {
            std::process::ExitCode::from(EXIT_INTERRUPTED)
        },
        Err(error) => {
            drop(writeln!(stderr, "garimpo-cli: {error}"));
            std::process::ExitCode::FAILURE
        },
    }
}
