//! `quickshow-admin` binary: parses the command line and runs the command on the library
//! named by the server configuration. See the library crate for the commands.

use std::process::ExitCode;

use quickshow_admin::{Command, USAGE, execute, load_settings, open_library, parse};

/// Entry point. Exit status: 0 on success, 1 when the command fails, 2 for invalid
/// arguments.
#[expect(
    clippy::print_stderr,
    reason = "the binary reports errors on the terminal"
)]
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let invocation = match parse(&args) {
        Ok(invocation) => invocation,
        Err(message) => {
            eprintln!("quickshow-admin: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut out = std::io::stdout().lock();
    let result = match invocation.command {
        Command::Help | Command::Version => {
            // No library needed; run against nothing by handling these directly.
            let text = if invocation.command == Command::Help {
                USAGE.to_owned()
            } else {
                format!("quickshow-admin {}", quickshow_core::build_info::VERSION)
            };
            std::io::Write::write_all(&mut out, format!("{text}\n").as_bytes())
                .map_err(|error| error.to_string())
        }
        ref command => load_settings(invocation.config.as_deref())
            .and_then(|settings| open_library(&settings))
            .and_then(|library| execute(&library, command, &mut input, &mut out)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("quickshow-admin: {message}");
            ExitCode::FAILURE
        }
    }
}
