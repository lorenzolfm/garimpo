use std::io::Write as _;

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1);
    let command = match ci_worker::Command::parse(args) {
        Ok(command) => command,
        Err(error) => {
            drop(writeln!(std::io::stderr().lock(), "{error}"));
            return std::process::ExitCode::from(2);
        },
    };

    if let Err(error) = ci_worker::run(&command, &mut std::io::stdout().lock()) {
        drop(writeln!(std::io::stderr().lock(), "ci-worker: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
