//! The admin commands against a real temporary library.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use quickshow_admin::{Command, execute};
use quickshow_library::{Access, Library, LibraryOptions, OsFileSystem, SystemClock};

/// Runs a command and returns its output (or the error message).
fn run(library: &Library, command: &Command, input: &str) -> Result<String, String> {
    let mut out = Vec::new();
    execute(
        library,
        command,
        &mut Cursor::new(input.as_bytes().to_vec()),
        &mut out,
    )?;
    Ok(String::from_utf8(out).unwrap())
}

/// Status, PIN, locks, duplicates (hide and remove) and a rescan.
#[test]
fn admin_commands() {
    let dir = tempfile::tempdir().unwrap();
    let media = std::fs::canonicalize(dir.path()).unwrap().join("media");
    std::fs::create_dir_all(media.join("private")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quickshow-media/tests/fixtures/movie_h264_aac.mp4");
    std::fs::copy(&fixture, media.join("movie.mp4")).unwrap();
    std::fs::copy(&fixture, media.join("private/copy.mp4")).unwrap();
    let library = Library::open(
        &dir.path().join("library.db"),
        vec![media.clone()],
        Arc::new(OsFileSystem),
        Arc::new(SystemClock),
        LibraryOptions::default(),
    )
    .unwrap();
    library.scan_all().unwrap();

    let status = run(&library, &Command::Status, "").unwrap();
    assert!(
        status.contains("items:      2") && status.contains("pin:        not set"),
        "{status}"
    );

    // Locks without a PIN are noted; with a PIN they take effect.
    run(&library, &Command::LockAdd(media.join("private")), "").unwrap();
    assert!(
        run(&library, &Command::LockList, "")
            .unwrap()
            .contains("no PIN is set")
    );
    assert!(
        run(&library, &Command::PinSet, "12\n")
            .unwrap_err()
            .contains("4 to 8 digits")
    );
    run(&library, &Command::PinSet, "2468\n").unwrap();
    assert!(library.verify_pin("2468").unwrap());
    assert!(
        run(&library, &Command::Status, "")
            .unwrap()
            .contains("locked:     1")
    );
    assert!(
        run(&library, &Command::LockExplicit(true), "")
            .unwrap()
            .contains("locked")
    );

    // The two copies are duplicates; hide one, then delete it.
    let listing = run(&library, &Command::DuplicatesList, "").unwrap();
    assert_eq!(
        listing
            .lines()
            .filter(|line| line.contains("Test Movie"))
            .count(),
        2,
        "{listing}"
    );
    let copy = library
        .search("test movie", 10, Access::Full)
        .unwrap()
        .into_iter()
        .map(|item| item.id)
        .max()
        .unwrap();
    assert!(
        run(&library, &Command::DuplicatesHide(copy, true), "")
            .unwrap()
            .contains("hidden")
    );
    assert!(
        run(&library, &Command::DuplicatesList, "")
            .unwrap()
            .contains("(hidden)")
    );
    run(&library, &Command::DuplicatesRemove(copy), "").unwrap();
    assert!(!media.join("private/copy.mp4").exists());
    assert_eq!(
        run(&library, &Command::DuplicatesList, "").unwrap(),
        "no duplicates\n"
    );

    assert!(
        run(&library, &Command::Scan, "")
            .unwrap()
            .contains("1 unchanged")
    );
    run(&library, &Command::LockRemove(media.join("private")), "").unwrap();
    assert!(
        run(&library, &Command::LockRemove(media.join("private")), "")
            .unwrap_err()
            .contains("was not locked")
    );
    run(&library, &Command::PinRemove, "").unwrap();
    assert!(!library.has_pin().unwrap());
}
