use std::io::Write as _;

const EXIT_USAGE: u8 = 2;
const EXIT_INTERRUPTED: u8 = 130;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let mut stderr = Output::new(std::io::stderr());
    let command = match garimpo_cli::args::Command::parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            drop(writeln!(stderr, "{error}"));
            return std::process::ExitCode::from(EXIT_USAGE);
        },
    };

    let env = garimpo_cli::config::EnvVars::from_process();
    let mut stdout = Output::new(std::io::stdout());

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

struct Output<W> {
    writer: W,
    terminal: bool,
}

impl<W: std::io::IsTerminal> Output<W> {
    fn new(writer: W) -> Self {
        Self { terminal: writer.is_terminal(), writer }
    }
}

impl<W: std::io::Write> std::io::Write for Output<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if !self.terminal {
            return self.writer.write(bytes);
        }
        let mut start = 0;
        for (index, &byte) in bytes.iter().enumerate() {
            if byte.is_ascii_control() && !matches!(byte, b'\n' | b'\t') {
                self.writer.write_all(&bytes[start..index])?;
                write!(self.writer, "\\x{byte:02x}")?;
                start = index + 1;
            }
        }
        self.writer.write_all(&bytes[start..])?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    #[test]
    fn escapes_terminal_controls_only_on_terminals() {
        let data = b"run\x1b]0;title\x07\rtest\n";
        let mut terminal = super::Output { writer: Vec::new(), terminal: true };
        terminal.write_all(data).unwrap();
        assert_eq!(terminal.writer, b"run\\x1b]0;title\\x07\\x0dtest\n");
        let mut pipe = super::Output { writer: Vec::new(), terminal: false };
        pipe.write_all(data).unwrap();
        assert_eq!(pipe.writer, data);
    }
}
