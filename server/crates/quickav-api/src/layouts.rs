//! Regrouped orders of the files streamed last (see [`quickav_media::Regrouped`]).

use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use quickav_media::{Probe, Regrouped};

/// How many files are remembered. A long film takes some tens of megabytes at most.
const REMEMBERED: usize = 8;

/// The order worked out for one version of a file.
#[derive(Debug)]
struct Entry {
    /// The file.
    path: PathBuf,
    /// Its size and modification time: a changed file is worked out again.
    version: (u64, Option<SystemTime>),
    /// The order, or `None` when the file is sent as it is.
    layout: Option<Arc<Regrouped>>,
}

/// Remembers the orders, because players ask for many small ranges of one file.
#[derive(Debug, Default)]
pub(crate) struct Layouts {
    /// The files, the last used one first.
    recent: Mutex<VecDeque<Entry>>,
}

impl Layouts {
    /// Returns the regrouped order of an open file, or `None` when it is sent as it is
    /// (also when its tables cannot be read). Blocks while the tables are read.
    pub(crate) fn of(&self, path: &Path, file: &File) -> Option<Arc<Regrouped>> {
        let metadata = file.metadata().ok()?;
        let version = (metadata.len(), metadata.modified().ok());
        // Held while working: a player's first requests come together and want the same.
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        let known = recent
            .iter()
            .position(|entry| entry.path == path && entry.version == version)
            .and_then(|index| recent.remove(index));
        let entry = known.unwrap_or_else(|| Entry {
            path: path.to_owned(),
            version,
            layout: Regrouped::plan(file, Probe::default().limits())
                .ok()
                .flatten()
                .map(Arc::new),
        });
        let layout = entry.layout.clone();
        recent.retain(|other| other.path != path);
        recent.push_front(entry);
        recent.truncate(REMEMBERED);
        layout
    }
}
