//! The OS file watcher on the real filesystem (FSEvents on macOS, inotify on Linux, kqueue
//! or inotify on FreeBSD), feeding scoped rescans.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::sync::Arc;
use std::time::Duration;

use quickav_library::{
    Library, LibraryOptions, OsFileSystem, SystemClock, Watch, WatchMode, WatchOptions,
};
use support::fixture;

/// A file copied into a watched root shows up as a batch and is added by a scoped scan;
/// deleting it is noticed the same way.
#[test]
fn notices_new_and_deleted_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let options = WatchOptions {
        debounce: Duration::from_millis(300),
        ..WatchOptions::default()
    };
    let mut watch = Watch::notifications(std::slice::from_ref(&root), options).unwrap();
    assert_eq!(watch.mode(), WatchMode::Notifications);
    let library = Library::open_in_memory(
        vec![root.clone()],
        Arc::new(OsFileSystem),
        Arc::new(SystemClock),
        LibraryOptions::default(),
    )
    .unwrap();
    library.scan_all().unwrap();

    // Give the watcher a moment to arm (FSEvents starts asynchronously).
    std::thread::sleep(Duration::from_millis(500));
    let file = root.join("new.mp4");
    std::fs::write(&file, fixture("movie_h264_aac.mp4")).unwrap();
    let batch = watch
        .next_batch(Duration::from_secs(15))
        .expect("a batch for the new file");
    assert!(
        batch.paths.iter().any(|path| path.ends_with("new.mp4")),
        "{batch:?}"
    );
    assert_eq!(library.scan_paths(&batch.paths).unwrap().added, 1);

    std::fs::remove_file(&file).unwrap();
    let batch = watch
        .next_batch(Duration::from_secs(15))
        .expect("a batch for the deletion");
    assert_eq!(library.scan_paths(&batch.paths).unwrap().removed, 1);
}

/// Reading files in a watched root (as clients streaming and the server's own checks do)
/// produces no batch; otherwise every read would trigger a recheck, which reads again.
#[test]
fn reading_is_not_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let file = root.join("movie.mp4");
    std::fs::write(&file, fixture("movie_h264_aac.mp4")).unwrap();
    let options = WatchOptions {
        debounce: Duration::from_millis(300),
        ..WatchOptions::default()
    };
    let mut watch = Watch::notifications(std::slice::from_ref(&root), options).unwrap();
    let library = Library::open_in_memory(
        vec![root.clone()],
        Arc::new(OsFileSystem),
        Arc::new(SystemClock),
        LibraryOptions::default(),
    )
    .unwrap();
    library.scan_all().unwrap();
    // Let the watcher arm and drain anything left from the setup.
    std::thread::sleep(Duration::from_millis(500));
    while watch.next_batch(Duration::from_millis(800)).is_some() {}

    let _ = std::fs::read(&file).unwrap();
    library.scan_paths(std::slice::from_ref(&file)).unwrap();
    let batch = watch.next_batch(Duration::from_secs(3));
    assert!(batch.is_none(), "reads reported as changes: {batch:?}");
}
