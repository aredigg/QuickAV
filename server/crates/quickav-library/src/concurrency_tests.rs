//! Reading goes on while the library writes, and while other reads take long.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use quickav_core::Category;
use quickav_media::ReadAt;

use crate::fs::{DirEntry, FileMeta, FileSystem};
use crate::{
    Access, ItemId, Library, LibraryError, LibraryOptions, ListOptions, MemoryFileSystem, Page,
    ProfileId, StateUpdate, SystemClock,
};

/// How long a read may wait before it counts as blocked.
const PATIENCE: Duration = Duration::from_secs(10);

/// A library with its index in a file.
struct OnDisk {
    /// The library.
    library: Arc<Library>,
    /// The folder of the index, removed when dropped.
    _folder: tempfile::TempDir,
}

impl OnDisk {
    /// Opens an empty library in a new temporary folder.
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::open(
            &folder.path().join("library.db"),
            vec![PathBuf::from("/media")],
            Arc::new(MemoryFileSystem::new()),
            Arc::new(SystemClock),
            LibraryOptions::default(),
        )
        .unwrap();
        Self {
            library: Arc::new(library),
            _folder: folder,
        }
    }

    /// Runs `read` on another thread; fails when it does not finish in time.
    fn answers<F>(&self, name: &str, read: F)
    where
        F: FnOnce(&Library) + Send + 'static,
    {
        let library = Arc::clone(&self.library);
        let (done, finished) = channel();
        std::thread::spawn(move || {
            read(&library);
            let _ = done.send(());
        });
        assert!(finished.recv_timeout(PATIENCE).is_ok(), "{name} waited");
    }
}

/// Every kind of read answers while a write transaction is open (a scan adding files).
#[test]
fn reads_answer_during_a_write() {
    let disk = OnDisk::new();
    let profile = disk.library.create_profile("Reader").unwrap().id;
    let mut writer = disk.library.conn().unwrap();
    let transaction = writer.transaction().unwrap();
    transaction
        .execute("UPDATE profiles SET name = 'Changed'", [])
        .unwrap();

    let all = ListOptions::default();
    let options = all.clone();
    disk.answers("channels", move |l| {
        l.list_channels(&options, Access::Restricted).unwrap();
    });
    disk.answers("items", move |l| {
        l.list_items(Category::Movies, &all, Page::ALL, Access::Full)
            .unwrap();
    });
    disk.answers("item", |l| {
        l.item(ItemId(1), Access::Full).unwrap();
    });
    disk.answers("infos", |l| {
        l.media_infos(&[ItemId(1)]).unwrap();
    });
    disk.answers("albums", |l| {
        l.albums(Page::ALL, Access::Full).unwrap();
    });
    disk.answers("counts", |l| {
        l.category_counts(Access::Full).unwrap();
    });
    disk.answers("filters", |l| {
        l.filter_choices(Category::Movies, Access::Full).unwrap();
    });
    disk.answers("duplicates", |l| {
        l.duplicates(Access::Full).unwrap();
    });
    disk.answers("search", |l| {
        l.search("x", 10, Access::Full).unwrap();
    });
    disk.answers("codecs", |l| {
        l.codecs(Access::Full).unwrap();
    });
    disk.answers("changes", |l| {
        l.changes_since(0, 10).unwrap();
        l.update_id().unwrap();
        l.stats().unwrap();
    });
    disk.answers("PIN", |l| {
        l.has_pin().unwrap();
        l.verify_pin("1234").unwrap();
        l.locks().unwrap();
        l.lock_explicit().unwrap();
    });
    disk.answers("state", move |l| {
        l.item_state(profile, ItemId(1)).unwrap();
        l.continue_watching(profile, 10, Access::Full).unwrap();
        l.up_next(profile, 10, Access::Full).unwrap();
        l.favorites(profile, Access::Full).unwrap();
        l.profile(profile).unwrap();
        // The old name: what is not committed yet is not seen.
        assert_eq!(l.profiles().unwrap()[0].name, "Reader");
    });
    transaction.commit().unwrap();
    drop(writer);
    assert_eq!(disk.library.profiles().unwrap()[0].name, "Changed");
}

/// A read sees every write made before it, whichever connection it gets.
#[test]
fn reads_see_earlier_writes() {
    let disk = OnDisk::new();
    for index in 0..50 {
        let id = disk
            .library
            .create_profile(&format!("P{index}"))
            .unwrap()
            .id;
        assert!(
            disk.library.profile(id).unwrap().is_some(),
            "profile {index}"
        );
    }
    assert!(
        disk.library
            .update_item_state(ProfileId(1), ItemId(99), StateUpdate::default())
            .unwrap()
            .is_none()
    );
}

/// The restricted channel list searches each channel's own episodes. (It went through every
/// item once per channel, by the index on `locked`: minutes with 60 000 items.)
#[test]
fn restricted_lists_use_the_right_index() {
    let disk = OnDisk::new();
    let sql = crate::access::restrict(
        "SELECT show, (SELECT id FROM items i2 WHERE i2.category = items.category
           AND i2.show = items.show AND i2.path IS NOT NULL AND i2.hidden = 0
           ORDER BY i2.episode LIMIT 1)
         FROM items WHERE path IS NOT NULL AND hidden = 0 AND category = 'channels' GROUP BY show",
        Access::Restricted,
    )
    .into_owned();
    let conn = disk.library.conn().unwrap();
    let plan: Vec<String> = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap()
        .query_map([], |row| row.get(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(
        plan.iter().all(|step| !step.contains("items_locked")),
        "{plan:?}"
    );
    assert!(
        plan.iter()
            .any(|step| step.contains("i2 USING INDEX items_show (category=? AND show=?)")),
        "{plan:?}"
    );
}

/// More reads at once than there are connections: each gets one in turn.
#[test]
fn many_reads_share_the_connections() {
    let disk = OnDisk::new();
    std::thread::scope(|scope| {
        for _ in 0..64 {
            scope.spawn(|| {
                for _ in 0..20 {
                    disk.library.update_id().unwrap();
                }
            });
        }
    });
    let held: Vec<_> = (0..4).map(|_| disk.library.read().unwrap()).collect();
    disk.answers("a read beside four others", |l| {
        l.update_id().unwrap();
    });
    drop(held);
}

/// A filesystem in memory that stops the library's scan at the first folder it lists, once
/// it knows the library.
struct StoppingFileSystem {
    /// The files.
    files: MemoryFileSystem,
    /// The library to stop.
    library: OnceLock<Weak<Library>>,
}

impl FileSystem for StoppingFileSystem {
    fn read_dir(&self, dir: &Path) -> io::Result<Vec<DirEntry>> {
        if let Some(library) = self.library.get().and_then(Weak::upgrade) {
            library.stop_scanning();
        }
        self.files.read_dir(dir)
    }

    fn metadata(&self, path: &Path) -> io::Result<FileMeta> {
        self.files.metadata(path)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.files.canonicalize(path)
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadAt + Send>> {
        self.files.open(path)
    }
}

/// A stopped scan keeps nothing: above all, the files it did not get to are not gone.
#[test]
fn a_stopped_scan_changes_nothing() {
    let files = MemoryFileSystem::new();
    let movie = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../quickav-media/tests/fixtures/movie_h264_aac.mp4"
    );
    files.add_file("/media/a/movie.mp4", std::fs::read(movie).unwrap(), 1);
    let fs = Arc::new(StoppingFileSystem {
        files,
        library: OnceLock::new(),
    });
    let library = Arc::new(
        Library::open_in_memory(
            vec![PathBuf::from("/media")],
            Arc::clone(&fs) as Arc<dyn FileSystem>,
            Arc::new(SystemClock),
            LibraryOptions::default(),
        )
        .unwrap(),
    );
    assert_eq!(library.scan_all().unwrap().added, 1);
    let known = library.update_id().unwrap();

    fs.library.set(Arc::downgrade(&library)).unwrap();
    assert!(matches!(library.scan_all(), Err(LibraryError::Stopped)));
    assert!(library.item(ItemId(1), Access::Full).unwrap().is_some());
    assert_eq!(library.update_id().unwrap(), known);
}
