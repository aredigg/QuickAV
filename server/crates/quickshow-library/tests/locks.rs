//! PIN-locked folders and explicit items, in every view (decisions Q-PIN-1, Q-PIN-2).

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quickshow_core::Category;
use quickshow_library::{Access, ChangeKind, Library, LibraryError, MemoryFileSystem, Page};
use support::{Tag, TestClock, library, mp4};

/// A library with a public movie, a private movie and an explicit public video.
fn setup() -> (Library, Arc<MemoryFileSystem>) {
    let fs = Arc::new(MemoryFileSystem::new());
    let movie = |title: &str, salt| {
        mp4(
            &[Tag::Byte(*b"stik", 9), Tag::Text(*b"\xA9nam", title)],
            false,
            salt,
        )
    };
    fs.add_file("/media/public/open.mp4", movie("Open", 1), 1);
    fs.add_file("/media/private/secret.mp4", movie("Secret", 2), 1);
    fs.add_file(
        "/media/public/rated.mp4",
        mp4(
            &[
                Tag::Byte(*b"stik", 9),
                Tag::Text(*b"\xA9nam", "Rated"),
                Tag::Byte(*b"rtng", 1),
            ],
            false,
            3,
        ),
        1,
    );
    let library = library(&fs, &TestClock::at(1_000));
    library.scan_all().unwrap();
    (library, fs)
}

/// Titles of the Movies grid at an access level.
fn movies(library: &Library, access: Access) -> Vec<String> {
    library
        .items(Category::Movies, Page::ALL, access)
        .unwrap()
        .into_iter()
        .map(|item| item.title)
        .collect()
}

/// Locks need a PIN; with one, locked items vanish from every restricted view.
#[test]
fn folder_lock_hides_everywhere() {
    let (library, _) = setup();
    assert!(library.add_lock(Path::new("/media/private")).unwrap());
    assert!(!library.add_lock(Path::new("/media/private")).unwrap());
    assert_eq!(
        movies(&library, Access::Restricted),
        ["Open", "Rated", "Secret"],
        "no PIN, no effect"
    );

    library.set_pin(Some("2468")).unwrap();
    assert_eq!(movies(&library, Access::Restricted), ["Open", "Rated"]);
    assert_eq!(movies(&library, Access::Full), ["Open", "Rated", "Secret"]);
    assert_eq!(
        library.category_counts(Access::Restricted).unwrap()[0],
        (Category::Movies, 2)
    );
    assert_eq!(
        library.search("secret", 10, Access::Restricted).unwrap(),
        []
    );
    let secret = library.search("secret", 10, Access::Full).unwrap()[0].id;
    assert!(library.item(secret, Access::Restricted).unwrap().is_none());
    assert!(library.item(secret, Access::Full).unwrap().is_some());
    assert_eq!(
        library
            .recently_added(None, 10, Access::Restricted)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(library.locks().unwrap(), [PathBuf::from("/media/private")]);

    // Locking flipped one item: it is reported as updated so clients refresh.
    let kinds: Vec<ChangeKind> = library
        .changes_since(3, 10)
        .unwrap()
        .into_iter()
        .map(|c| c.kind)
        .collect();
    assert_eq!(kinds, [ChangeKind::Updated]);

    assert!(library.remove_lock(Path::new("/media/private")).unwrap());
    assert_eq!(movies(&library, Access::Restricted).len(), 3);
}

/// The explicit switch locks items tagged explicit.
#[test]
fn explicit_switch() {
    let (library, _) = setup();
    library.set_pin(Some("2468")).unwrap();
    assert!(!library.lock_explicit().unwrap());
    library.set_lock_explicit(true).unwrap();
    assert!(library.lock_explicit().unwrap());
    assert_eq!(movies(&library, Access::Restricted), ["Open", "Secret"]);
    library.set_lock_explicit(false).unwrap();
    assert_eq!(movies(&library, Access::Restricted).len(), 3);
}

/// New files under a locked folder are locked; files moved out are not.
#[test]
fn new_and_moved_files() {
    let (library, fs) = setup();
    library.set_pin(Some("2468")).unwrap();
    library.add_lock(Path::new("/media/private")).unwrap();
    fs.add_file(
        "/media/private/new.mp4",
        mp4(
            &[Tag::Byte(*b"stik", 9), Tag::Text(*b"\xA9nam", "New")],
            false,
            9,
        ),
        1,
    );
    library.scan_all().unwrap();
    assert!(!movies(&library, Access::Restricted).contains(&"New".to_owned()));

    fs.rename("/media/private/secret.mp4", "/media/public/secret.mp4");
    library.scan_all().unwrap();
    assert!(movies(&library, Access::Restricted).contains(&"Secret".to_owned()));
}

/// PIN rules: format, verification, removal unlocks everything.
#[test]
fn pin_rules() {
    let (library, _) = setup();
    assert!(!library.has_pin().unwrap());
    assert!(!library.verify_pin("1234").unwrap());
    assert!(matches!(
        library.set_pin(Some("12")),
        Err(LibraryError::InvalidPin)
    ));
    library.set_pin(Some("1234")).unwrap();
    assert!(library.has_pin().unwrap());
    assert!(library.verify_pin("1234").unwrap());
    assert!(!library.verify_pin("4321").unwrap());
    library.add_lock(Path::new("/media/private")).unwrap();
    library.set_pin(None).unwrap();
    assert_eq!(movies(&library, Access::Restricted).len(), 3);
}

/// Only existing folders inside the media roots can be locked.
#[test]
fn lock_paths_are_checked() {
    let (library, fs) = setup();
    fs.add_dir("/elsewhere");
    assert!(matches!(
        library.add_lock(Path::new("/elsewhere")),
        Err(LibraryError::OutsideRoots(_))
    ));
    assert!(matches!(
        library.add_lock(Path::new("/media/missing")),
        Err(LibraryError::Io(_))
    ));
    assert!(!library.remove_lock(Path::new("/media/missing")).unwrap());
}
