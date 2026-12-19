//! Background images beside the media (decisions Q-MEDIA-2c, Design.md Q-UX-34): which file
//! belongs to an item, a show/channel/album, or an artist.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quickav_library::{
    Access, BackgroundFormat, BackgroundScope, ItemId, Library, MemoryFileSystem,
};
use support::{Tag, TestClock, library, mp4};

/// A library with a movie, a show episode, an album track and a loose file, plus images.
fn setup() -> (Library, Arc<MemoryFileSystem>) {
    let fs = Arc::new(MemoryFileSystem::new());
    let file = |title: &str, stik: u8, salt| {
        mp4(
            &[Tag::Byte(*b"stik", stik), Tag::Text(*b"\xA9nam", title)],
            stik == 1,
            salt,
        )
    };
    let image = |bytes: &[u8]| bytes.to_vec();
    fs.add_file("/media/Movies/Heat (1995).mp4", file("Heat", 9, 1), 1);
    fs.add_file(
        "/media/Movies/Heat (1995).background.jpg",
        image(b"heat"),
        1,
    );
    fs.add_file("/media/Movies/Ronin (1998).mp4", file("Ronin", 9, 2), 1);
    fs.add_file(
        "/media/Shows/Show/Season 01/Show S01E01.mp4",
        file("Pilot", 10, 3),
        1,
    );
    fs.add_file("/media/Shows/Show/background.webp", image(b"show"), 1);
    fs.add_file(
        "/media/Music/Artist/Album/01 Song.m4a",
        file("Song", 1, 4),
        1,
    );
    fs.add_file(
        "/media/Music/Artist/Album/background.jpg",
        image(b"album"),
        1,
    );
    fs.add_file("/media/Music/Artist/background.webp", image(b"artist"), 1);
    fs.add_file("/media/Loose.mp4", file("Loose", 9, 5), 1);
    fs.add_file("/media/background.jpg", image(b"root"), 1);
    let library = library(&fs, &TestClock::at(1_000));
    library.scan_all().unwrap();
    (library, fs)
}

/// The ID of the item with this title.
fn id(library: &Library, title: &str) -> ItemId {
    library.search(title, 10, Access::Full).unwrap()[0].id
}

/// The background found for an item and scope: its path and format.
fn found(
    library: &Library,
    title: &str,
    scope: BackgroundScope,
) -> Option<(PathBuf, BackgroundFormat)> {
    library
        .background(id(library, title), scope, Access::Full)
        .unwrap()
        .map(|background| (background.path, background.format))
}

/// A movie's own image wins; without one, there is none (a `background.jpg` in the root
/// itself never counts).
#[test]
fn movie_backgrounds() {
    let (library, _) = setup();
    assert_eq!(
        found(&library, "Heat", BackgroundScope::Item),
        Some((
            PathBuf::from("/media/Movies/Heat (1995).background.jpg"),
            BackgroundFormat::Jpeg
        ))
    );
    assert_eq!(found(&library, "Ronin", BackgroundScope::Item), None);
    assert_eq!(found(&library, "Loose", BackgroundScope::Item), None);
}

/// A file directly in the media root may have its own image there.
#[test]
fn own_image_in_the_root() {
    let (library, fs) = setup();
    fs.add_file("/media/Loose.background.webp", b"loose".to_vec(), 1);
    assert_eq!(
        found(&library, "Loose", BackgroundScope::Item),
        Some((
            PathBuf::from("/media/Loose.background.webp"),
            BackgroundFormat::Webp
        ))
    );
}

/// An episode uses the show folder's image (one folder up from the season), for the item
/// and for the show page.
#[test]
fn show_backgrounds() {
    let (library, _) = setup();
    let show = Some((
        PathBuf::from("/media/Shows/Show/background.webp"),
        BackgroundFormat::Webp,
    ));
    assert_eq!(found(&library, "Pilot", BackgroundScope::Item), show);
    assert_eq!(found(&library, "Pilot", BackgroundScope::Group), show);
}

/// Album pages use the album folder; artist pages only the folder above it.
#[test]
fn music_backgrounds() {
    let (library, _) = setup();
    let album = PathBuf::from("/media/Music/Artist/Album/background.jpg");
    assert_eq!(
        found(&library, "Song", BackgroundScope::Group).unwrap().0,
        album
    );
    assert_eq!(
        found(&library, "Song", BackgroundScope::Item).unwrap().0,
        album
    );
    assert_eq!(
        found(&library, "Song", BackgroundScope::Artist).unwrap().0,
        Path::new("/media/Music/Artist/background.webp")
    );
}

/// A file's own image does not count for its show or album page.
#[test]
fn own_image_is_not_the_groups() {
    let (library, fs) = setup();
    fs.add_file(
        "/media/Shows/Show/Season 01/Show S01E01.background.jpg",
        b"episode".to_vec(),
        1,
    );
    assert_eq!(
        found(&library, "Pilot", BackgroundScope::Item).unwrap().0,
        Path::new("/media/Shows/Show/Season 01/Show S01E01.background.jpg")
    );
    assert_eq!(
        found(&library, "Pilot", BackgroundScope::Group).unwrap().0,
        Path::new("/media/Shows/Show/background.webp")
    );
}

/// Symlinks count only when they stay inside the media root; folders named like an image
/// and other image types are ignored; JPEG is preferred over WebP in one folder.
#[test]
fn only_real_images_inside_the_root() {
    let (library, fs) = setup();
    fs.add_file("/elsewhere/secret.jpg", b"outside".to_vec(), 1);
    fs.add_symlink(
        "/media/Movies/Ronin (1998).background.jpg",
        "/elsewhere/secret.jpg",
    );
    assert_eq!(found(&library, "Ronin", BackgroundScope::Item), None);

    fs.add_symlink(
        "/media/Movies/Ronin (1998).background.jpg",
        "/media/Movies/Heat (1995).background.jpg",
    );
    assert!(found(&library, "Ronin", BackgroundScope::Item).is_some());

    fs.add_dir("/media/Shows/Show/Season 01/background.jpg");
    fs.add_file(
        "/media/Shows/Show/Season 01/background.png",
        b"png".to_vec(),
        1,
    );
    assert_eq!(
        found(&library, "Pilot", BackgroundScope::Group).unwrap().0,
        Path::new("/media/Shows/Show/background.webp")
    );

    fs.add_file("/media/Shows/Show/background.jpg", b"jpeg".to_vec(), 1);
    assert_eq!(
        found(&library, "Pilot", BackgroundScope::Group).unwrap().1,
        BackgroundFormat::Jpeg
    );
}

/// Locked items have no background for a client without the unlock.
#[test]
fn locked_items_have_none() {
    let (library, _) = setup();
    library.add_lock(Path::new("/media/Movies")).unwrap();
    library.set_pin(Some("2468")).unwrap();
    let heat = id(&library, "Heat");
    assert!(
        library
            .background(heat, BackgroundScope::Item, Access::Restricted)
            .unwrap()
            .is_none()
    );
    assert!(
        library
            .background(heat, BackgroundScope::Item, Access::Full)
            .unwrap()
            .is_some()
    );
}
