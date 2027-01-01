//! The QuickAV media library.
//!
//! [`Library`] scans the configured media roots ([`Scanner`]), keeps the persistent SQLite
//! index with stable object IDs and per-file fingerprints, carries IDs across renames and
//! moves, detects changes ([`Watch`]: OS notifications or periodic rescans) and serves the
//! metadata-driven views of the five categories: Movies, Shows, Channels, Standalone and
//! Music.
//!
//! The filesystem ([`FileSystem`]) and the clock ([`Clock`]) are injected, so every
//! behaviour can be tested with [`MemoryFileSystem`] and a fixed clock.

mod access;
mod background;
#[cfg(test)]
mod concurrency_tests;
mod error;
mod fs;
mod import;
mod index;
mod library;
mod lists;
mod model;
mod pin;
mod playback;
mod readers;
mod scan;
mod state;
mod watch;

pub use access::Access;
pub use background::{Background, BackgroundFormat, BackgroundScope};
pub use error::{LibraryError, Result};
pub use fs::{DirEntry, EntryKind, FileMeta, FileSystem, MemoryFileSystem, OsFileSystem};
pub use import::{ImportOptions, ImportOutcome, Importer};
pub use library::{Clock, Library, LibraryOptions, SystemClock};
pub use lists::{FilterChoices, ListOptions, Sort, UHD_MIN_SIDE};
pub use model::{
    Album, Change, ChangeKind, Group, ItemId, ItemSummary, LibraryItem, LibraryStats, Page,
    ScanReport,
};
pub use playback::{Place, Playback};
pub use scan::{IMPORT_FOLDER, MEDIA_EXTENSIONS, ScanResult, ScannedFile, Scanner};
pub use state::{DEFAULT_PROFILE_EMOJI, ItemState, Profile, ProfileId, StateUpdate};
pub use watch::{ChangeBatch, Watch, WatchMode, WatchOptions, collect_batch};
