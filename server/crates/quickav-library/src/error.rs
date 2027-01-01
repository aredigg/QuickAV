//! Errors reported by the library.

use std::io;

/// Why a library operation failed.
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    /// The SQLite database reported an error.
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    /// The system SQLite is older than the minimum QuickAV needs.
    #[error("SQLite {found} is too old; QuickAV needs {required} or newer")]
    SqliteTooOld {
        /// The version found at runtime.
        found: String,
        /// The minimum supported version.
        required: &'static str,
    },
    /// The database was written by a newer QuickAV (unknown schema version).
    #[error("database schema version {found} is newer than this QuickAV supports ({supported})")]
    SchemaTooNew {
        /// The schema version stored in the database.
        found: i64,
        /// The newest schema version this build knows.
        supported: i64,
    },
    /// A stored media description could not be decoded.
    #[error("stored media description is invalid: {0}")]
    Corrupt(#[from] serde_json::Error),
    /// A filesystem operation failed.
    #[error("filesystem error: {0}")]
    Io(#[from] io::Error),
    /// The OS file-change notification service could not be started.
    #[error("file watching is unavailable: {0}")]
    Watch(#[from] notify::Error),
    /// A path is not inside any configured media root.
    #[error("path is outside the media roots: {0}")]
    OutsideRoots(std::path::PathBuf),
    /// A profile with this name already exists (names are compared case-insensitively).
    #[error("a profile named {0:?} already exists")]
    ProfileExists(String),
    /// A profile name is empty or too long.
    #[error("profile names must be 1 to 64 characters")]
    InvalidProfileName,
    /// A profile emoji is empty, too long, or contains letters, digits, spaces or control
    /// characters.
    #[error("a profile emoji must be one emoji")]
    InvalidProfileEmoji,
    /// The unwatched and favourites filters need a profile.
    #[error("the unwatched and favourites filters need a profile")]
    ProfileRequired,
    /// A PIN must be 4 to 8 digits.
    #[error("a PIN must be 4 to 8 digits")]
    InvalidPin,
    /// The scan was ended by [`Library::stop_scanning`](crate::Library::stop_scanning);
    /// nothing of it was kept.
    #[error("the scan was stopped")]
    Stopped,
    /// The database lock was poisoned by a panic in another thread.
    #[error("the library is unusable after a panic in another thread")]
    Poisoned,
}

/// Shorthand for results of library operations.
pub type Result<T> = std::result::Result<T, LibraryError>;
