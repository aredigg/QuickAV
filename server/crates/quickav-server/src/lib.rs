//! Composition and lifecycle of the QuickAV media server.
//!
//! [`MediaServer`] wires the library, the HTTP server, the native API (and, later, DLNA and
//! Bonjour) together and owns their lifecycle: start (scan → bind → watch → ready) and
//! stop. Startup fails hard rather than degrading silently, as in ApusDLNA. Settings come
//! from the JSON configuration ([`config`]); logging goes through an injected [`Logger`] so
//! that only the daemon writes to the terminal.

pub mod config;
mod import;
mod log;
pub mod network;
mod server;

pub use config::{ConfigError, ConfigFile, Defaults, LogLevel, Settings};
pub use log::{Logger, NoLogger, format_line};
pub use server::{MediaServer, StartError, host_name};
