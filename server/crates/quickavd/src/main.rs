//! `quickavd` — the QuickAV media server daemon.
//!
//! The thin composition root: parses the command line, loads the configuration, starts
//! `quickav_server::MediaServer`, prints the single ready line and waits for SIGINT or
//! SIGTERM. All behaviour lives in the library crates so it can be tested there; this is
//! the only place that writes to the terminal.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::SystemTime;

use quickav_core::build_info;

use quickav_server::{ConfigFile, Defaults, LogLevel, Logger, MediaServer, format_line, host_name};

/// What the daemon was asked to do, decoded from the command-line arguments.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Print the product name and version, then exit successfully.
    Version,
    /// Print usage, then exit successfully.
    Help,
    /// Run the server; `config` is an explicit configuration file (`--config`).
    Run {
        /// The configuration file given on the command line, if any.
        config: Option<PathBuf>,
    },
    /// The arguments are not understood; carries a description for the user.
    Invalid(String),
}

impl Command {
    /// Decodes the command from the arguments that follow the program name.
    fn parse<I>(mut args: I) -> Self
    where
        I: Iterator<Item = String>,
    {
        let mut config = None;
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "--version" | "-V" => return Self::Version,
                "--help" | "-h" => return Self::Help,
                "--config" | "-c" => match args.next() {
                    Some(path) => config = Some(PathBuf::from(path)),
                    None => return Self::Invalid("--config needs a file path".to_owned()),
                },
                other => return Self::Invalid(format!("unknown argument {other:?}")),
            }
        }
        Self::Run { config }
    }
}

/// Usage text for `--help`.
const USAGE: &str = "usage: quickavd [--config FILE]

  -c, --config FILE   configuration file (default: the platform location,
                      see docs/configuration.md)
  -V, --version       print the version
  -h, --help          print this help";

/// Writes log messages to standard error when they are within the configured level.
struct StderrLogger {
    /// The most detailed level written.
    level: LogLevel,
}

impl Logger for StderrLogger {
    /// Writes `<UTC time> <level> quickavd: <message>` for messages at or below the
    /// configured level.
    #[expect(
        clippy::print_stderr,
        reason = "the daemon is the only place allowed to write to the terminal"
    )]
    fn log(&self, level: LogLevel, message: &str) {
        if self.enabled(level) {
            eprintln!(
                "{}",
                format_line(SystemTime::now(), level, build_info::DAEMON_NAME, message)
            );
        }
    }

    /// Whether `level` is within the configured level.
    fn enabled(&self, level: LogLevel) -> bool {
        self.level != LogLevel::Off && level <= self.level
    }
}

/// Waits for SIGINT or SIGTERM.
async fn shutdown_signal() {
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = terminate => {}
    }
}

/// Loads the configuration and runs the server until a shutdown signal.
///
/// Exit status: 0 after a clean shutdown, 1 when the configuration is invalid or the
/// server cannot start.
#[expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the daemon is the only place allowed to write to the terminal"
)]
async fn run(config: Option<PathBuf>) -> ExitCode {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let defaults = Defaults::for_platform(home.as_deref());
    let (path, optional) = match config {
        Some(path) => (path, false),
        None => (defaults.config.clone(), true),
    };
    let settings = match ConfigFile::load(&path, optional)
        .and_then(|file| file.resolve(&defaults, &host_name()))
    {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("{}: {error}", build_info::DAEMON_NAME);
            return ExitCode::FAILURE;
        }
    };
    let logger = Arc::new(StderrLogger {
        level: settings.log,
    });
    let server = match MediaServer::start(settings, logger).await {
        Ok(server) => server,
        Err(error) => {
            eprintln!("{}: {error}", build_info::DAEMON_NAME);
            return ExitCode::FAILURE;
        }
    };
    println!("{}", server.ready_line());
    shutdown_signal().await;
    server.stop().await;
    ExitCode::SUCCESS
}

/// Entry point: decodes the command line and runs the requested command.
///
/// Exit status: 0 on success, 1 when the server cannot run, 2 for invalid arguments.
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
        Command::Help => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Command::Invalid(message) => {
            eprintln!("{}: {message}\n{USAGE}", build_info::DAEMON_NAME);
            ExitCode::from(2)
        }
        Command::Run { config } => match tokio::runtime::Runtime::new() {
            Ok(runtime) => runtime.block_on(run(config)),
            Err(error) => {
                eprintln!(
                    "{}: cannot start the async runtime: {error}",
                    build_info::DAEMON_NAME
                );
                ExitCode::FAILURE
            }
        },
    }
}

/// Unit tests for the command-line decoding.
#[cfg(test)]
mod tests {
    use super::Command;
    use std::path::PathBuf;

    /// Builds the argument iterator `Command::parse` expects from string literals.
    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(|&argument| argument.to_owned())
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Version and help flags, long and short.
    #[test]
    fn flags() {
        assert_eq!(Command::parse(args(&["--version"])), Command::Version);
        assert_eq!(Command::parse(args(&["-V"])), Command::Version);
        assert_eq!(Command::parse(args(&["-h"])), Command::Help);
    }

    /// Running with and without an explicit configuration file.
    #[test]
    fn run_with_config() {
        assert_eq!(Command::parse(args(&[])), Command::Run { config: None });
        assert_eq!(
            Command::parse(args(&["--config", "/etc/x.json"])),
            Command::Run {
                config: Some(PathBuf::from("/etc/x.json"))
            }
        );
    }

    /// Missing values and unknown arguments are reported.
    #[test]
    fn invalid_arguments() {
        assert!(matches!(
            Command::parse(args(&["--config"])),
            Command::Invalid(_)
        ));
        assert!(matches!(
            Command::parse(args(&["--bogus"])),
            Command::Invalid(_)
        ));
    }
}
