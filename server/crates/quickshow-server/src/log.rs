//! Logging through an injected sink, so library code never prints (output discipline).

use crate::config::LogLevel;

/// Receives log messages; the daemon writes them to standard error.
pub trait Logger: Send + Sync {
    /// Records a message at a level (`Info` or `Debug`).
    fn log(&self, level: LogLevel, message: &str);
}

/// Discards everything (tests, embedded use).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLogger;

impl Logger for NoLogger {
    /// Does nothing.
    fn log(&self, _level: LogLevel, _message: &str) {}
}
