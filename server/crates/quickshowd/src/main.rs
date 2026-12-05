//! `quickshowd` — the QuickShow media server daemon.
//!
//! The thin composition root: parses the command line, loads the configuration, starts
//! `quickshow_server::MediaServer`, prints the single ready line and waits for a shutdown
//! signal. All behavior lives in the library crates so it can be tested there.
//!
//! Phase 0 skeleton: only `--version` is implemented.

use std::process::ExitCode;

use quickshow_core::build_info;

/// What the daemon was asked to do, decoded from the command-line arguments.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Print the product name and version, then exit successfully.
    Version,
    /// An argument the daemon does not understand; carries the offending argument.
    Unknown(String),
    /// No arguments: run the server (not implemented in the Phase 0 skeleton).
    Run,
}

impl Command {
    /// Decodes the command from the arguments that follow the program name.
    ///
    /// Only the first argument is considered; `--version` and `-V` select [`Command::Version`],
    /// no argument selects [`Command::Run`], anything else is [`Command::Unknown`].
    fn parse<I>(mut args: I) -> Self
    where
        I: Iterator<Item = String>,
    {
        match args.next().as_deref() {
            None => Self::Run,
            Some("--version" | "-V") => Self::Version,
            Some(other) => Self::Unknown(other.to_owned()),
        }
    }
}

/// Entry point: decodes the command line and runs the requested command.
///
/// Exit status: 0 on success, 2 for unknown arguments, 1 when the server cannot run.
#[expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the daemon is the only place allowed to write to the terminal"
)]
fn main() -> ExitCode {
    match Command::parse(std::env::args().skip(1)) {
        Command::Version => {
            println!("{}", build_info::product_string());
            ExitCode::SUCCESS
        }
        Command::Unknown(argument) => {
            eprintln!("{}: unknown argument {argument:?}", build_info::DAEMON_NAME);
            ExitCode::from(2)
        }
        Command::Run => {
            eprintln!("{}: server not implemented yet", build_info::DAEMON_NAME);
            ExitCode::FAILURE
        }
    }
}

/// Unit tests for the command-line decoding.
#[cfg(test)]
mod tests {
    use super::Command;

    /// Builds the argument iterator `Command::parse` expects from string literals.
    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(|&argument| argument.to_owned())
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Both the long and the short version flags select the version command.
    #[test]
    fn version_flags() {
        assert_eq!(Command::parse(args(&["--version"])), Command::Version);
        assert_eq!(Command::parse(args(&["-V"])), Command::Version);
    }

    /// Without arguments the daemon runs the server.
    #[test]
    fn no_arguments_runs() {
        assert_eq!(Command::parse(args(&[])), Command::Run);
    }

    /// Anything else is reported back verbatim as unknown.
    #[test]
    fn unknown_argument_is_reported() {
        assert_eq!(
            Command::parse(args(&["--bogus"])),
            Command::Unknown("--bogus".to_owned())
        );
    }
}
