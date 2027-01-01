//! Regrouped orders of the files streamed last (see [`quickav_media::Regrouped`]).

use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use quickav_media::{Probe, Regrouped};

/// How many files are remembered. A long film takes some tens of megabytes at most.
const REMEMBERED: usize = 8;

/// The order of a file, or `None` when it is sent as it is. Empty while it is worked out.
type Layout = Arc<OnceLock<Option<Arc<Regrouped>>>>;

/// The order worked out for one version of a file.
#[derive(Debug)]
struct Entry {
    /// The file.
    path: PathBuf,
    /// Its size and modification time: a changed file is worked out again.
    version: (u64, Option<SystemTime>),
    /// The order.
    layout: Layout,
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
        self.entry(path, version)
            .get_or_init(|| {
                Regrouped::plan(file, Probe::default().limits())
                    .ok()
                    .flatten()
                    .map(Arc::new)
            })
            .clone()
    }

    /// The place for the order of one version of a file. Working it out takes up to a second
    /// for a very long video, so it happens outside the lock: requests for the same file wait
    /// for it (a player's first requests come together), those for other files do not.
    fn entry(&self, path: &Path, version: (u64, Option<SystemTime>)) -> Layout {
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        let known = recent
            .iter()
            .position(|entry| entry.path == path && entry.version == version)
            .and_then(|index| recent.remove(index));
        let entry = known.unwrap_or_else(|| Entry {
            path: path.to_owned(),
            version,
            layout: Layout::default(),
        });
        let layout = Arc::clone(&entry.layout);
        recent.retain(|other| other.path != path);
        recent.push_front(entry);
        recent.truncate(REMEMBERED);
        layout
    }
}

/// Unit tests for what waits for what.
#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::Layouts;

    /// While the order of one file is worked out, other files are served; requests for the
    /// same file get the one answer.
    #[test]
    fn other_files_do_not_wait() {
        let layouts = Layouts::default();
        let long = Path::new("nine hours.m4v");
        std::thread::scope(|scope| {
            let (started, begun) = mpsc::channel();
            let (finish, wait) = mpsc::channel::<()>();
            let layouts = &layouts;
            scope.spawn(move || {
                layouts.entry(long, (1, None)).get_or_init(|| {
                    started.send(()).unwrap();
                    let _ = wait.recv();
                    None
                });
            });
            begun.recv().unwrap();
            let (answer, answered) = mpsc::channel();
            scope.spawn(move || {
                let other = layouts.entry(Path::new("short.m4v"), (1, None));
                answer.send(other.get_or_init(|| None).is_none()).unwrap();
            });
            let served = answered.recv_timeout(Duration::from_secs(5));
            assert!(layouts.entry(long, (1, None)).get().is_none(), "one answer");
            drop(finish);
            assert_eq!(served, Ok(true), "the other file waited");
        });
        assert!(layouts.entry(long, (1, None)).get().is_some(), "remembered");
        assert!(layouts.entry(long, (2, None)).get().is_none(), "changed");
    }
}
