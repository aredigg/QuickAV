//! Posters and episode order (decision Q-LIB-13, Design.md Q-UX-30, Q-UX-35): a show's,
//! season's and channel's representative is its first episode — by episode number, then by
//! release date when the number is missing or equal — and episode lists use that order.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::sync::Arc;

use quickav_library::{Access, Library, MemoryFileSystem, Page};
use support::{Tag, TestClock, library, mp4};

/// Files are added in an order unlike the episode order, so IDs do not give it away.
fn setup() -> Library {
    let fs = Arc::new(MemoryFileSystem::new());
    let mut salt = 0;
    let mut add = |path: &str, tags: &[Tag<'_>]| {
        salt += 1;
        fs.add_file(path, mp4(tags, false, salt), 1);
    };
    let episode = |season: u32, episode: Option<u32>, title: &'static str, date: &'static str| {
        let mut tags = vec![
            Tag::Byte(*b"stik", 10),
            Tag::Text(*b"tvsh", "Show"),
            Tag::Int(*b"tvsn", season),
            Tag::Text(*b"\xA9nam", title),
            Tag::Text(*b"\xA9day", date),
        ];
        if let Some(episode) = episode {
            tags.push(Tag::Int(*b"tves", episode));
        }
        tags
    };
    add(
        "/media/s/2-2.mp4",
        &episode(2, Some(2), "S2E2", "2021-02-08"),
    );
    add(
        "/media/s/1-2.mp4",
        &episode(1, Some(2), "S1E2", "2020-01-08"),
    );
    add(
        "/media/s/0-1.mp4",
        &episode(0, Some(1), "Special", "2019-12-24"),
    );
    add(
        "/media/s/2-1.mp4",
        &episode(2, Some(1), "S2E1", "2021-02-01"),
    );
    add(
        "/media/s/1-1.mp4",
        &episode(1, Some(1), "S1E1", "2020-01-01"),
    );

    let video = |episode: Option<u32>, title: &'static str, date: &'static str| {
        let mut tags = vec![
            Tag::Byte(*b"stik", 10),
            Tag::Text(*b"tvsh", "Channel"),
            Tag::Text(*b"\xA9nam", title),
            Tag::Text(*b"\xA9day", date),
            Tag::Freeform("VIDEO_URL", "https://example.invalid/v"),
        ];
        if let Some(episode) = episode {
            tags.push(Tag::Int(*b"tves", episode));
        }
        tags
    };
    add("/media/c/late.mp4", &video(None, "Late", "2024-06-30"));
    add(
        "/media/c/second.mp4",
        &video(Some(2), "Second", "2024-01-02"),
    );
    add("/media/c/early.mp4", &video(None, "Early", "2024-06-01"));
    add("/media/c/first.mp4", &video(Some(1), "First", "2024-01-01"));
    add("/media/c/tie-b.mp4", &video(Some(3), "Tie B", "2024-03-02"));
    add("/media/c/tie-a.mp4", &video(Some(3), "Tie A", "2024-03-01"));

    let library = library(&fs, &TestClock::at(1_000));
    library.scan_all().unwrap();
    library
}

/// The title of an item by ID.
fn title(library: &Library, id: quickav_library::ItemId) -> String {
    library
        .item(id, Access::Full)
        .unwrap()
        .unwrap()
        .summary
        .title
}

/// The show's poster is its first regular episode (specials, season 0, come last); each
/// season's is its first episode.
#[test]
fn show_and_season_posters() {
    let library = setup();
    let show = &library.shows(Access::Full).unwrap()[0];
    assert_eq!(title(&library, show.representative), "S1E1");
    let seasons: Vec<_> = library
        .seasons("Show", Access::Full)
        .unwrap()
        .into_iter()
        .map(|season| (season.key, title(&library, season.representative)))
        .collect();
    assert_eq!(
        seasons,
        [
            ("0".to_owned(), "Special".to_owned()),
            ("1".to_owned(), "S1E1".to_owned()),
            ("2".to_owned(), "S2E1".to_owned()),
        ]
    );
}

/// A channel's poster is its first episode; its list goes by episode number, then release
/// date (for equal numbers, and for episodes without a number, which come after).
#[test]
fn channel_poster_and_order() {
    let library = setup();
    let channel = &library.channels(Access::Full).unwrap()[0];
    assert_eq!(title(&library, channel.representative), "First");
    let order: Vec<_> = library
        .channel_episodes("Channel", None, Page::ALL, Access::Full)
        .unwrap()
        .into_iter()
        .map(|item| item.title)
        .collect();
    assert_eq!(
        order,
        ["First", "Second", "Tie A", "Tie B", "Early", "Late"]
    );
}
