use std::io::{self, Write as _};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = std::env::args().skip(1);
    let command = match ci_worker::Command::parse(args) {
        Ok(command) => command,
        Err(error) => {
            let _ = writeln!(io::stderr(), "{error}");
            return ExitCode::from(2);
        },
    };

    if let Err(error) = ci_worker::run(&command, &mut io::stdout().lock()) {
        let _ = writeln!(io::stderr(), "ci-worker: {error}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
