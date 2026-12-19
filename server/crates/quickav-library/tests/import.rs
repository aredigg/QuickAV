//! The import folder (decisions Q-IMP-1…5) on the real filesystem.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use quickav_library::{
    ImportOptions, ImportOutcome, Importer, Library, LibraryOptions, OsFileSystem, SystemClock,
};
use support::fixture;

/// A media folder with its import folder, a library and an importer.
struct Setup {
    /// Keeps the temporary directory alive.
    _dir: tempfile::TempDir,
    /// The media folder.
    media: PathBuf,
    /// The import folder.
    import: PathBuf,
    /// The library over the media folder.
    library: Library,
    /// The importer.
    importer: Importer,
}

/// The default timing: 10 s quiet before importing, 10 min before damaged files go.
const OPTIONS: ImportOptions = ImportOptions {
    settle: Duration::from_secs(10),
    damaged_grace: Duration::from_secs(600),
};

impl Setup {
    /// Creates an empty media folder; the importer creates `Import` in it.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let media = fs::canonicalize(dir.path()).unwrap().join("media");
        fs::create_dir(&media).unwrap();
        let library = Library::open_in_memory(
            vec![media.clone()],
            Arc::new(OsFileSystem),
            Arc::new(SystemClock),
            LibraryOptions::default(),
        )
        .unwrap();
        let import = library.import_folder().unwrap();
        let importer = Importer::new(import.clone(), media.clone(), OPTIONS);
        importer.ensure_folder().unwrap();
        Self {
            _dir: dir,
            media,
            import,
            library,
            importer,
        }
    }

    /// Writes a file into the import folder (or a subfolder) with the given age.
    fn drop_in(&self, name: &str, bytes: &[u8], age: Duration) -> PathBuf {
        let path = self.import.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        set_age(&path, age);
        path
    }

    /// Runs the importer at the current time.
    fn run(&self) -> Vec<ImportOutcome> {
        self.importer
            .run(&self.library, SystemTime::now())
            .unwrap()
            .0
    }

    /// The files below the media folder (outside `Import`), relative, sorted.
    fn library_files(&self) -> Vec<String> {
        let mut files = Vec::new();
        collect(&self.media, &self.media, &self.import, &mut files);
        files.sort();
        files
    }
}

/// Sets a file's modification time to `age` ago.
fn set_age(path: &Path, age: Duration) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - age).unwrap();
}

/// Lists files below `dir` relative to `base`, skipping `skip`.
fn collect(base: &Path, dir: &Path, skip: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path == skip {
            continue;
        }
        if path.is_dir() {
            collect(base, &path, skip, out);
        } else {
            out.push(path.strip_prefix(base).unwrap().display().to_string());
        }
    }
}

/// Old enough to import.
const SETTLED: Duration = Duration::from_secs(60);

/// Each category goes to its own place, named from the tags.
#[test]
fn sorts_by_tags() {
    let setup = Setup::new();
    setup.drop_in("a.mp4", &fixture("movie_h264_aac.mp4"), SETTLED);
    setup.drop_in("b.mp4", &fixture("show_episode_hevc.mp4"), SETTLED);
    setup.drop_in("c.m4v", &fixture("vidl_episode.m4v"), SETTLED);
    setup.drop_in("d.m4a", &fixture("music_alac.m4a"), SETTLED);
    setup.drop_in("e.mp4", &fixture("av1_aac.mp4"), SETTLED);
    let outcomes = setup.run();
    assert_eq!(
        outcomes
            .iter()
            .filter(|o| matches!(o, ImportOutcome::Imported { .. }))
            .count(),
        5,
        "{outcomes:?}"
    );
    assert_eq!(
        setup.library_files(),
        [
            "Channels/Test Channel/2025-03-14 Episode title.m4v",
            "Movies/Test Movie (2024).mp4",
            "Music/Test Artist/Test Album/1-03 Track Three.m4a",
            "Shows/Test Show/Season 02/Test Show S02E05 Pilot, part 2.mp4",
            "Standalone/AV1 Clip.mp4",
        ]
    );
    // The import folder stays, empty; the library finds the new files.
    assert!(setup.import.is_dir());
    assert_eq!(fs::read_dir(&setup.import).unwrap().count(), 0);
    assert_eq!(setup.library.scan_all().unwrap().added, 5);
}

/// A file still being copied (recently written) waits; the next run time is reported.
#[test]
fn waits_for_copies_to_finish() {
    let setup = Setup::new();
    let path = setup.drop_in("a.mp4", &fixture("movie_h264_aac.mp4"), Duration::ZERO);
    let (outcomes, next) = setup
        .importer
        .run(&setup.library, SystemTime::now())
        .unwrap();
    assert!(
        matches!(&outcomes[..], [ImportOutcome::Waiting { .. }]),
        "{outcomes:?}"
    );
    assert!(path.exists());
    let next = next.unwrap();
    assert!(next > SystemTime::now() && next <= SystemTime::now() + OPTIONS.settle);
}

/// Files that are not MP4 are deleted without a warning.
#[test]
fn deletes_files_that_are_not_mp4() {
    let setup = Setup::new();
    let path = setup.drop_in("notes.txt", b"not a movie", SETTLED);
    let outcomes = setup.run();
    assert!(
        matches!(&outcomes[..], [ImportOutcome::NotMp4 { .. }]),
        "{outcomes:?}"
    );
    assert!(!path.exists());
}

/// A damaged file waits while it may still be arriving, then is deleted with a reason.
#[test]
fn deletes_damaged_files_after_the_grace_time() {
    let setup = Setup::new();
    let movie = fixture("movie_h264_aac.mp4");
    let cut = &movie[..movie.len() / 2];
    let young = setup.drop_in("young.mp4", cut, SETTLED);
    let old = setup.drop_in("old.mp4", cut, Duration::from_secs(3600));
    let outcomes = setup.run();
    assert!(young.exists());
    assert!(!old.exists());
    assert!(
        outcomes
            .iter()
            .any(|o| matches!(o, ImportOutcome::Waiting { path, .. } if path == &young))
    );
    assert!(outcomes.iter().any(
        |o| matches!(o, ImportOutcome::Damaged { path, reason } if path == &old && !reason.is_empty())
    ));
}

/// The same media data as an item in the library is deleted without a warning.
#[test]
fn deletes_duplicates() {
    let setup = Setup::new();
    fs::create_dir_all(setup.media.join("Old")).unwrap();
    fs::write(
        setup.media.join("Old/movie.mp4"),
        fixture("movie_h264_aac.mp4"),
    )
    .unwrap();
    setup.library.scan_all().unwrap();
    let path = setup.drop_in("copy.mp4", &fixture("movie_h264_aac.mp4"), SETTLED);
    let outcomes = setup.run();
    assert!(
        matches!(&outcomes[..], [ImportOutcome::Duplicate { .. }]),
        "{outcomes:?}"
    );
    assert!(!path.exists());
    assert_eq!(setup.library_files(), ["Old/movie.mp4"]);
}

/// A name clash with different content: every clashing file is numbered by date (metadata
/// date first, then file date), not by arrival.
#[test]
fn numbers_clashing_names_by_date() {
    let setup = Setup::new();
    // An untagged file already sits where the movie belongs; its only date is the file date
    // (now), later than the movie's release date (2024-05-01).
    let taken = setup.media.join("Movies/Test Movie (2024).mp4");
    fs::create_dir_all(taken.parent().unwrap()).unwrap();
    fs::write(&taken, fixture("av1_aac.mp4")).unwrap();
    setup.library.scan_all().unwrap();
    setup.drop_in("movie.mp4", &fixture("movie_h264_aac.mp4"), SETTLED);
    let outcomes = setup.run();
    assert_eq!(
        setup.library_files(),
        [
            "Movies/Test Movie (2024) (1).mp4",
            "Movies/Test Movie (2024) (2).mp4"
        ]
    );
    // (1) is the 2024 movie, (2) the file that was there.
    let first = fs::read(setup.media.join("Movies/Test Movie (2024) (1).mp4")).unwrap();
    assert_eq!(first, fixture("movie_h264_aac.mp4"));
    assert!(
        outcomes
            .iter()
            .any(|o| matches!(o, ImportOutcome::Renamed { .. })),
        "{outcomes:?}"
    );
    // The library follows the rename without losing the item.
    let report = setup.library.scan_all().unwrap();
    assert_eq!((report.added, report.moved), (1, 1), "{report:?}");
}

/// MP4 content with another extension gets the right one; dotfiles are never touched;
/// emptied subfolders are removed.
#[test]
fn extensions_dotfiles_and_folders() {
    let setup = Setup::new();
    setup.drop_in("Holiday/clip.bin", &fixture("av1_aac.mp4"), SETTLED);
    setup.drop_in("Holiday/song", &fixture("music_alac.m4a"), SETTLED);
    let hidden = setup.drop_in(".partial.mp4.x1y2", b"in progress", SETTLED);
    setup.run();
    assert_eq!(
        setup.library_files(),
        [
            "Music/Test Artist/Test Album/1-03 Track Three.m4a",
            "Standalone/AV1 Clip.mp4",
        ]
    );
    assert!(hidden.exists());
    assert!(!setup.import.join("Holiday").exists());
}

/// Files waiting in the import folder are not part of the library.
#[test]
fn import_folder_is_not_scanned() {
    let setup = Setup::new();
    setup.drop_in("a.mp4", &fixture("movie_h264_aac.mp4"), Duration::ZERO);
    assert_eq!(setup.library.scan_all().unwrap().added, 0);
}

/// Background images travel with their media (decision Q-IMP-6): a file's own image takes
/// the file's new name; a folder's `background.*` goes to the show, channel or album
/// folder, or becomes the own image of a single movie or standalone file.
#[test]
fn backgrounds_follow_their_media() {
    let setup = Setup::new();
    setup.drop_in("a.mp4", &fixture("movie_h264_aac.mp4"), SETTLED);
    setup.drop_in("a.background.jpg", b"movie", SETTLED);
    setup.drop_in("Show/b.mp4", &fixture("show_episode_hevc.mp4"), SETTLED);
    setup.drop_in("Show/background.webp", b"show", SETTLED);
    setup.drop_in("Chan/c.m4v", &fixture("vidl_episode.m4v"), SETTLED);
    setup.drop_in("Chan/background.jpg", b"channel", SETTLED);
    setup.drop_in("Album/d.m4a", &fixture("music_alac.m4a"), SETTLED);
    setup.drop_in("Album/background.jpeg", b"album", SETTLED);
    setup.drop_in("Film/e.mp4", &fixture("av1_aac.mp4"), SETTLED);
    setup.drop_in("Film/background.webp", b"film", SETTLED);
    setup.run();
    assert_eq!(
        setup.library_files(),
        [
            "Channels/Test Channel/2025-03-14 Episode title.m4v",
            "Channels/Test Channel/background.jpg",
            "Movies/Test Movie (2024).background.jpg",
            "Movies/Test Movie (2024).mp4",
            "Music/Test Artist/Test Album/1-03 Track Three.m4a",
            "Music/Test Artist/Test Album/background.jpeg",
            "Shows/Test Show/Season 02/Test Show S02E05 Pilot, part 2.mp4",
            "Shows/Test Show/background.webp",
            "Standalone/AV1 Clip.background.webp",
            "Standalone/AV1 Clip.mp4",
        ]
    );
    assert_eq!(
        fs::read(setup.media.join("Shows/Test Show/background.webp")).unwrap(),
        b"show"
    );
    assert_eq!(fs::read_dir(&setup.import).unwrap().count(), 0);
}

/// An image waits while its media waits, and still finds it when it arrives (or settles)
/// after the media was imported.
#[test]
fn backgrounds_wait_for_their_media() {
    let setup = Setup::new();
    let movie = setup.drop_in("a.mp4", &fixture("movie_h264_aac.mp4"), Duration::ZERO);
    let image = setup.drop_in("a.background.jpg", b"movie", SETTLED);
    let outcomes = setup.run();
    assert!(
        outcomes
            .iter()
            .any(|o| matches!(o, ImportOutcome::Waiting { path, .. } if path == &image)),
        "{outcomes:?}"
    );
    assert!(image.exists());

    set_age(&movie, SETTLED);
    fs::write(&image, b"still copying").unwrap();
    setup.run();
    assert!(image.exists(), "a fresh image waits");
    set_age(&image, SETTLED);
    setup.run();
    assert_eq!(
        setup.library_files(),
        [
            "Movies/Test Movie (2024).background.jpg",
            "Movies/Test Movie (2024).mp4"
        ]
    );
}

/// Images without media are deleted like any other file that is not MP4; so is a
/// `background.*` directly in the import folder (it belongs to nothing).
#[test]
fn orphan_backgrounds_are_deleted() {
    let setup = Setup::new();
    let lone = setup.drop_in("x.background.jpg", b"lone", SETTLED);
    let top = setup.drop_in("background.jpg", b"top", SETTLED);
    setup.drop_in("a.mp4", &fixture("movie_h264_aac.mp4"), SETTLED);
    let outcomes = setup.run();
    assert!(!lone.exists() && !top.exists(), "{outcomes:?}");
    assert_eq!(setup.library_files(), ["Movies/Test Movie (2024).mp4"]);
}

/// When an imported file clashes with a library file, the library file's own image is
/// numbered with it.
#[test]
fn numbering_carries_own_images() {
    let setup = Setup::new();
    let taken = setup.media.join("Movies/Test Movie (2024).mp4");
    fs::create_dir_all(taken.parent().unwrap()).unwrap();
    fs::write(&taken, fixture("av1_aac.mp4")).unwrap();
    fs::write(
        setup.media.join("Movies/Test Movie (2024).background.jpg"),
        b"old",
    )
    .unwrap();
    setup.library.scan_all().unwrap();
    setup.drop_in("movie.mp4", &fixture("movie_h264_aac.mp4"), SETTLED);
    setup.run();
    assert_eq!(
        setup.library_files(),
        [
            "Movies/Test Movie (2024) (1).mp4",
            "Movies/Test Movie (2024) (2).background.jpg",
            "Movies/Test Movie (2024) (2).mp4",
        ]
    );
}
