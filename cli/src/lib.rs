#[expect(
    clippy::pedantic,
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "generated from proto/garimpo/v1 by tonic-prost-build"
)]
#[cfg_attr(
    feature = "testing",
    expect(clippy::as_conversions, reason = "tonic server codegen casts tonic::Code to i32")
)]
pub mod proto {
    tonic::include_proto!("garimpo.v1");
}

pub mod args;
pub mod client;
pub mod commands;
pub mod config;
pub mod output;

pub async fn run_with_shutdown<F>(
    command: &crate::args::Command,
    env: &crate::config::EnvVars,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    shutdown: F,
) -> Result<crate::commands::RunOutcome, crate::commands::CliError>
where
    F: std::future::Future<Output = ()>,
{
    match command {
        crate::args::Command::Version => {
            writeln!(stdout, "garimpo-cli {}", crate::args::VERSION)?;
            stdout.flush()?;
            Ok(crate::commands::RunOutcome::Success)
        },
        crate::args::Command::Help => {
            writeln!(stdout, "{}", crate::args::USAGE)?;
            stdout.flush()?;
            Ok(crate::commands::RunOutcome::Success)
        },
        crate::args::Command::Run { global, command } => {
            crate::commands::execute_with_shutdown(global, command, env, stdout, stderr, shutdown)
                .await
        },
    }
}
