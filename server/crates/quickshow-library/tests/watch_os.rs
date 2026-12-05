//! The OS file watcher on the real filesystem (FSEvents on macOS, inotify on Linux, kqueue
//! or inotify on FreeBSD), feeding scoped rescans.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::sync::Arc;
use std::time::Duration;

use quickshow_library::{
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
