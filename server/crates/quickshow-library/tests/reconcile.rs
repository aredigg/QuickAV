//! Scan reconciliation: adding, unchanged files, in-place changes, renames, moves, removal,
//! restoration, retention, duplicates, failures and persistence.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quickshow_core::Category;
use quickshow_library::{
    Access, ChangeKind, Library, LibraryOptions, MemoryFileSystem, OsFileSystem, SystemClock,
};
use support::{Tag, TestClock, fixture, library, mp4, mp4_with_media};

/// A movie file with a title, distinct per `salt`.
fn movie(title: &str, salt: u32) -> Vec<u8> {
    mp4(
        &[Tag::Text(*b"\xA9nam", title), Tag::Byte(*b"stik", 9)],
        false,
        salt,
    )
}

/// Finds the ID of the only item with the given title.
fn id_of(library: &Library, title: &str) -> quickshow_library::ItemId {
    let found = library.search(title, 10, Access::Full).unwrap();
    assert_eq!(found.len(), 1, "exactly one item titled {title}: {found:?}");
    found[0].id
}

/// The first scan adds everything; a second scan finds nothing to do.
#[test]
fn first_scan_then_unchanged() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.add_file("/media/movies/a.mp4", movie("Alpha", 1), 100);
    fs.add_file("/media/movies/b.mp4", movie("Beta", 2), 100);
    let library = library(&fs, &TestClock::at(1_000));

    let first = library.scan_all().unwrap();
    assert_eq!((first.added, first.unchanged), (2, 0));
    let update_id = library.update_id().unwrap();
    assert_eq!(update_id, 2);

    let second = library.scan_all().unwrap();
    assert_eq!((second.added, second.unchanged), (0, 2));
    assert!(!second.changed());
    assert_eq!(library.update_id().unwrap(), update_id);
}

/// A changed file keeps its ID and is probed again.
#[test]
fn in_place_change_keeps_id() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.add_file("/media/a.mp4", movie("Alpha", 1), 100);
    let library = library(&fs, &TestClock::at(1_000));
    library.scan_all().unwrap();
    let id = id_of(&library, "alpha");

    fs.add_file("/media/a.mp4", movie("Alpha Retagged", 1), 200);
    let report = library.scan_all().unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(id_of(&library, "retagged"), id);
}

/// A rename within one scan keeps the ID; a move reported as two paths does too.
#[test]
fn rename_and_move_keep_id() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.add_file("/media/old/a.mp4", movie("Alpha", 1), 100);
    let library = library(&fs, &TestClock::at(1_000));
    library.scan_all().unwrap();
    let id = id_of(&library, "alpha");

    fs.rename("/media/old/a.mp4", "/media/old/renamed.mp4");
    let report = library.scan_all().unwrap();
    assert_eq!((report.moved, report.added, report.removed), (1, 0, 0));
    let item = library.item(id, Access::Full).unwrap().unwrap();
    assert_eq!(item.path, PathBuf::from("/media/old/renamed.mp4"));

    fs.rename("/media/old", "/media/new");
    let report = library
        .scan_paths(&[PathBuf::from("/media/old"), PathBuf::from("/media/new")])
        .unwrap();
    assert_eq!(report.moved, 1);
    assert_eq!(
        library.item(id, Access::Full).unwrap().unwrap().path,
        PathBuf::from("/media/new/renamed.mp4")
    );

    let kinds: Vec<ChangeKind> = library
        .changes_since(0, 100)
        .unwrap()
        .iter()
        .map(|c| c.kind)
        .collect();
    assert_eq!(
        kinds,
        [ChangeKind::Added, ChangeKind::Moved, ChangeKind::Moved]
    );
}

/// Retagging and moving a file in one step (ViDL's retag, then reorganising folders) keeps
/// its ID, because the fingerprint follows the media data, not the tags.
#[test]
fn retag_and_move_keep_id() {
    let fs = Arc::new(MemoryFileSystem::new());
    let media = vec![42_u8; 10_000];
    fs.add_file(
        "/media/in/video.mp4",
        mp4_with_media(&[Tag::Text(*b"\xA9nam", "Old Title")], &media),
        100,
    );
    let library = library(&fs, &TestClock::at(1_000));
    library.scan_all().unwrap();
    let id = id_of(&library, "old title");

    fs.remove("/media/in/video.mp4");
    fs.add_file(
        "/media/sorted/video.mp4",
        mp4_with_media(&[Tag::Text(*b"\xA9nam", "New Title")], &media),
        200,
    );
    let report = library.scan_all().unwrap();
    assert_eq!((report.moved, report.added, report.removed), (1, 0, 0));
    assert_eq!(id_of(&library, "new title"), id);
}

/// A removed file disappears from views but returns with its old ID; after the retention
/// period it is purged and a returning file gets a new ID.
#[test]
fn removal_restore_and_purge() {
    let fs = Arc::new(MemoryFileSystem::new());
    let clock = TestClock::at(1_000);
    fs.add_file("/media/a.mp4", movie("Alpha", 1), 100);
    let library = library(&fs, &clock);
    library.scan_all().unwrap();
    let id = id_of(&library, "alpha");

    fs.remove("/media/a.mp4");
    assert_eq!(library.scan_all().unwrap().removed, 1);
    assert!(library.item(id, Access::Full).unwrap().is_none());
    assert_eq!(library.search("alpha", 10, Access::Full).unwrap(), []);

    // Comes back (e.g. a disk re-mounted) under another name in a later scan.
    fs.add_file("/media/back.mp4", movie("Alpha", 1), 100);
    assert_eq!(library.scan_all().unwrap().moved, 1);
    assert_eq!(id_of(&library, "alpha"), id);

    fs.remove("/media/back.mp4");
    library.scan_all().unwrap();
    clock.advance(LibraryOptions::default().missing_retention_secs + 1);
    assert_eq!(library.scan_all().unwrap().purged, 1);
    fs.add_file("/media/again.mp4", movie("Alpha", 1), 100);
    assert_eq!(library.scan_all().unwrap().added, 1);
    assert_ne!(id_of(&library, "alpha"), id);
}

/// Identical files are duplicates: both listed, reported, and one can be hidden.
#[test]
fn duplicates_and_hiding() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.add_file("/media/a.mp4", movie("Alpha", 1), 100);
    fs.add_file("/media/copy/a.mp4", movie("Alpha", 1), 100);
    let library = library(&fs, &TestClock::at(1_000));
    let report = library.scan_all().unwrap();
    assert_eq!((report.added, report.duplicate_groups), (2, 1));

    let groups = library.duplicates(Access::Full).unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].len(), 2);
    let hidden = groups[0][1].id;
    assert!(library.set_hidden(hidden, true).unwrap());
    assert_eq!(
        library
            .items(Category::Movies, quickshow_library::Page::ALL, Access::Full)
            .unwrap()
            .len(),
        1
    );
    assert!(
        library.duplicates(Access::Full).unwrap()[0]
            .iter()
            .any(|item| item.hidden)
    );
    assert!(
        !library
            .set_hidden(quickshow_library::ItemId(9_999), true)
            .unwrap()
    );
}

/// Unreadable files are recorded once and only re-probed when they change.
#[test]
fn failures_are_remembered() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.add_file("/media/broken.mp4", b"not an mp4".to_vec(), 100);
    let library = library(&fs, &TestClock::at(1_000));
    let first = library.scan_all().unwrap();
    assert_eq!(first.failed.len(), 1);
    assert!(first.failed[0].1.contains("not an MP4"));
    assert_eq!(library.scan_all().unwrap().failed, []);

    fs.add_file("/media/broken.mp4", movie("Fixed", 1), 200);
    assert_eq!(library.scan_all().unwrap().added, 1);
}

/// Real fixtures land in the expected categories.
#[test]
fn fixtures_are_categorized() {
    let fs = Arc::new(MemoryFileSystem::new());
    for name in [
        "movie_h264_aac.mp4",
        "show_episode_hevc.mp4",
        "vidl_episode.m4v",
        "music_alac.m4a",
        "hdr10_8k_hevc_eac3.mp4",
    ] {
        fs.add_file(format!("/media/{name}"), fixture(name), 1);
    }
    let library = library(&fs, &TestClock::at(1_000));
    assert_eq!(library.scan_all().unwrap().added, 5);
    let counts = library.category_counts(Access::Full).unwrap();
    assert_eq!(
        counts,
        [
            (Category::Movies, 1),
            (Category::Shows, 1),
            (Category::Channels, 1),
            (Category::Standalone, 1),
            (Category::Music, 1)
        ]
    );
    let channel = &library.channels(Access::Full).unwrap()[0];
    let episode = library
        .item(channel.representative, Access::Full)
        .unwrap()
        .unwrap();
    assert_eq!(episode.summary.episode, Some(268));
    assert!(episode.info.metadata.is_vidl());
}

/// The index persists on disk: reopening keeps IDs and does not probe again.
#[test]
fn index_persists_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir(&media).unwrap();
    std::fs::write(media.join("movie.mp4"), fixture("movie_h264_aac.mp4")).unwrap();
    let database = dir.path().join("library.db");
    let open = || {
        Library::open(
            &database,
            vec![media.clone()],
            Arc::new(OsFileSystem),
            Arc::new(SystemClock),
            LibraryOptions::default(),
        )
        .unwrap()
    };

    let first = open();
    assert_eq!(first.scan_all().unwrap().added, 1);
    let id = first.search("test movie", 1, Access::Full).unwrap()[0].id;
    drop(first);

    let second = open();
    let report = second.scan_all().unwrap();
    assert_eq!((report.added, report.unchanged), (0, 1));
    let item = second.item(id, Access::Full).unwrap().unwrap();
    assert!(item.path.ends_with(Path::new("media/movie.mp4")));
    assert_eq!(item.info.metadata.title.as_deref(), Some("Test Movie"));
}

/// Paths outside the roots and hidden paths are ignored by scoped scans.
#[test]
fn scoped_scans_ignore_outside_and_hidden() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.add_file("/media/.partial/a.mp4", movie("Partial", 1), 100);
    fs.add_file("/other/b.mp4", movie("Other", 2), 100);
    let library = library(&fs, &TestClock::at(1_000));
    let report = library
        .scan_paths(&[
            PathBuf::from("/media/.partial/a.mp4"),
            PathBuf::from("/other/b.mp4"),
        ])
        .unwrap();
    assert_eq!(report.added, 0);
}
