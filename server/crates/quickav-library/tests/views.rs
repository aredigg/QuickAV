//! The browse views of the five categories, built from generated files with chosen tags.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::sync::Arc;

use quickav_core::Category;
use quickav_library::{Access, Library, MemoryFileSystem, Page};
use support::{Tag, TestClock, library, mp4};

/// Builds a library with a varied set of items, each added at a distinct time.
#[expect(clippy::too_many_lines, reason = "one table of test items")]
fn populated() -> Library {
    let fs = Arc::new(MemoryFileSystem::new());
    let clock = TestClock::at(1_000);
    let mut salt = 0;
    let mut add = |path: &str, tags: &[Tag<'_>], audio_only: bool| {
        salt += 1;
        fs.add_file(path, mp4(tags, audio_only, salt), 1);
    };
    // Shows: two seasons of one show, one episode of another; one tv episode without season.
    for (season, episode) in [(2, 1), (1, 2), (1, 1)] {
        add(
            &format!("/media/tv/s{season}e{episode}.mp4"),
            &[
                Tag::Byte(*b"stik", 10),
                Tag::Text(*b"tvsh", "Zeta Show"),
                Tag::Int(*b"tvsn", season),
                Tag::Int(*b"tves", episode),
                Tag::Text(*b"\xA9nam", &format!("Z{season}x{episode}")),
            ],
            false,
        );
    }
    add(
        "/media/tv/alpha.mp4",
        &[
            Tag::Byte(*b"stik", 10),
            Tag::Text(*b"tvsh", "Alpha Show"),
            Tag::Int(*b"tvsn", 1),
            Tag::Int(*b"tves", 1),
        ],
        false,
    );
    add(
        "/media/tv/special.mp4",
        &[
            Tag::Byte(*b"stik", 10),
            Tag::Text(*b"tvsh", "Zeta Show"),
            Tag::Text(*b"\xA9nam", "Special"),
        ],
        false,
    );
    // Channels: ViDL episodes in two groupings.
    for (episode, grouping) in [(3, "Videos"), (1, "Videos"), (2, "Shorts")] {
        add(
            &format!("/media/yt/{episode}.mp4"),
            &[
                Tag::Byte(*b"stik", 10),
                Tag::Text(*b"tvsh", "Some Channel"),
                Tag::Int(*b"tvsn", 1),
                Tag::Int(*b"tves", episode),
                Tag::Text(*b"\xA9grp", grouping),
                Tag::Text(*b"keyw", "#rust"),
                Tag::Freeform("VIDEO_URL", "https://example.invalid"),
            ],
            false,
        );
    }
    // Movies and standalone.
    add(
        "/media/movies/b.mp4",
        &[
            Tag::Byte(*b"stik", 9),
            Tag::Text(*b"\xA9nam", "Bravo"),
            Tag::Text(*b"\xA9day", "2001"),
        ],
        false,
    );
    add(
        "/media/movies/a.mp4",
        &[
            Tag::Byte(*b"stik", 9),
            Tag::Text(*b"\xA9nam", "alpha movie"),
        ],
        false,
    );
    add("/media/home/birthday.mp4", &[], false);
    // Music: two albums, a track without tags, and a music video.
    for (track, title) in [(2, "Second"), (1, "First")] {
        add(
            &format!("/media/music/{track}.m4a"),
            &[
                Tag::Text(*b"\xA9nam", title),
                Tag::Text(*b"\xA9ART", "Band"),
                Tag::Text(*b"\xA9alb", "Debut"),
                Tag::Pair(*b"trkn", track, 2),
                Tag::Text(*b"\xA9day", "1999"),
                Tag::Text(*b"\xA9gen", "Rock"),
                // One explicit track makes the album explicit.
                Tag::Byte(*b"rtng", u8::from(track == 2)),
            ],
            true,
        );
    }
    add(
        "/media/music/x.m4a",
        &[
            Tag::Text(*b"\xA9ART", "Band"),
            Tag::Text(*b"aART", "Band"),
            Tag::Text(*b"\xA9alb", "Live"),
        ],
        true,
    );
    add("/media/music/untagged.m4a", &[], true);
    add(
        "/media/music/video.mp4",
        &[
            Tag::Byte(*b"stik", 6),
            Tag::Text(*b"\xA9ART", "Band"),
            Tag::Text(*b"\xA9nam", "The Video"),
        ],
        false,
    );

    let library = library(&fs, &clock);
    library.scan_all().unwrap();
    library
}

/// Category counts cover every category.
#[test]
fn counts() {
    let counts = populated().category_counts(Access::Full).unwrap();
    assert_eq!(
        counts,
        [
            (Category::Movies, 2),
            (Category::Shows, 4),
            (Category::Channels, 3),
            (Category::Standalone, 2),
            (Category::Music, 5)
        ]
    );
}

/// Movies are a flat, title-sorted, pageable grid; Standalone takes home videos and shows
/// without a season.
#[test]
fn movies_and_standalone() {
    let library = populated();
    let titles = |category, page| -> Vec<String> {
        library
            .items(category, page, Access::Full)
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect()
    };
    assert_eq!(
        titles(Category::Movies, Page::ALL),
        ["alpha movie", "Bravo"]
    );
    assert_eq!(titles(Category::Movies, Page::new(1, 1)), ["Bravo"]);
    assert_eq!(
        titles(Category::Standalone, Page::ALL),
        ["birthday", "Special"]
    );
}

/// Show → Season → Episode, in numeric order.
#[test]
fn shows_seasons_episodes() {
    let library = populated();
    let shows: Vec<_> = library
        .shows(Access::Full)
        .unwrap()
        .into_iter()
        .map(|g| (g.title, g.count))
        .collect();
    assert_eq!(
        shows,
        [("Alpha Show".to_owned(), 1), ("Zeta Show".to_owned(), 3)]
    );
    let seasons: Vec<_> = library
        .seasons("Zeta Show", Access::Full)
        .unwrap()
        .into_iter()
        .map(|g| (g.key, g.title, g.count))
        .collect();
    assert_eq!(
        seasons,
        [
            ("1".to_owned(), "Season 1".to_owned(), 2),
            ("2".to_owned(), "Season 2".to_owned(), 1)
        ]
    );
    let episodes: Vec<_> = library
        .episodes("Zeta Show", 1, Access::Full)
        .unwrap()
        .into_iter()
        .map(|e| e.title)
        .collect();
    assert_eq!(episodes, ["Z1x1", "Z1x2"]);
}

/// Channel → episodes in episode order, optionally filtered by grouping.
#[test]
fn channels_and_groupings() {
    let library = populated();
    let channels = library.channels(Access::Full).unwrap();
    assert_eq!(channels.len(), 1);
    assert_eq!(
        (channels[0].title.as_str(), channels[0].count),
        ("Some Channel", 3)
    );
    let groupings: Vec<_> = library
        .channel_groupings("Some Channel", Access::Full)
        .unwrap()
        .into_iter()
        .map(|g| (g.key, g.count))
        .collect();
    assert_eq!(
        groupings,
        [("Shorts".to_owned(), 1), ("Videos".to_owned(), 2)]
    );
    let all: Vec<_> = library
        .channel_episodes("Some Channel", None, Page::ALL, Access::Full)
        .unwrap()
        .into_iter()
        .map(|e| e.episode)
        .collect();
    assert_eq!(all, [Some(1), Some(2), Some(3)]);
    let videos: Vec<_> = library
        .channel_episodes("Some Channel", Some("Videos"), Page::ALL, Access::Full)
        .unwrap()
        .into_iter()
        .map(|e| e.episode)
        .collect();
    assert_eq!(videos, [Some(1), Some(3)]);
}

/// Albums group by album artist (falling back to the artist), tracks follow track numbers,
/// untagged music lands in Unknown Artist / Unknown Album, music videos hang off the artist.
#[test]
fn music_albums_artists_and_videos() {
    let library = populated();
    let albums: Vec<_> = library
        .albums(Page::ALL, Access::Full)
        .unwrap()
        .into_iter()
        .map(|a| (a.artist, a.title, a.tracks))
        .collect();
    assert_eq!(
        albums,
        [
            ("Band".to_owned(), "Debut".to_owned(), 2),
            ("Band".to_owned(), "Live".to_owned(), 1),
            ("Unknown Artist".to_owned(), "Unknown Album".to_owned(), 1),
        ]
    );
    let all = library.albums(Page::ALL, Access::Full).unwrap();
    let (debut, live) = (&all[0], &all[1]);
    assert!(debut.explicit && !live.explicit);
    assert_eq!(
        (debut.genre.as_deref(), live.genre.as_deref()),
        (Some("Rock"), None)
    );
    let length: std::time::Duration = library
        .album_tracks("Band", "Debut", Access::Full)
        .unwrap()
        .iter()
        .filter_map(|track| track.duration)
        .sum();
    assert!(length > std::time::Duration::ZERO);
    assert_eq!(debut.duration, Some(length));
    let tracks: Vec<_> = library
        .album_tracks("Band", "Debut", Access::Full)
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(tracks, ["First", "Second"]);
    let artists: Vec<_> = library
        .artists(Access::Full)
        .unwrap()
        .into_iter()
        .map(|a| (a.title, a.count))
        .collect();
    assert_eq!(
        artists,
        [("Band".to_owned(), 4), ("Unknown Artist".to_owned(), 1)]
    );
    let videos: Vec<_> = library
        .music_videos("Band", Access::Full)
        .unwrap()
        .into_iter()
        .map(|v| v.title)
        .collect();
    assert_eq!(videos, ["The Video"]);
}

/// Search covers titles, show/channel names, artists and keywords.
#[test]
fn search() {
    let library = populated();
    let count = |query: &str| library.search(query, 100, Access::Full).unwrap().len();
    assert_eq!(count("ZETA"), 4);
    assert_eq!(count("#rust"), 3);
    assert_eq!(count("band"), 4);
    assert_eq!(count("bravo"), 1);
    assert_eq!(count("   "), 0);
    assert_eq!(count("nothing like this"), 0);
}

/// Recently added lists newest first and can be restricted to a category.
#[test]
fn recently_added() {
    let library = populated();
    assert_eq!(
        library.recently_added(None, 5, Access::Full).unwrap().len(),
        5
    );
    let music = library
        .recently_added(Some(Category::Music), 100, Access::Full)
        .unwrap();
    assert_eq!(music.len(), 5);
    assert!(music.iter().all(|item| item.category == Category::Music));
}

/// Album tracks carry what the music screen shows for each track (Design.md §5.9): explicit,
/// work, movement name and number, "show work and movement", and composer.
#[test]
fn music_facts_in_track_lists() {
    let fs = Arc::new(MemoryFileSystem::new());
    let clock = TestClock::at(1_000);
    let album = [
        Tag::Byte(*b"stik", 1),
        Tag::Text(*b"\xA9ART", "Orchestra"),
        Tag::Text(*b"\xA9alb", "Symphonies"),
    ];
    let first: Vec<Tag<'_>> = album
        .iter()
        .copied()
        .chain([
            Tag::Text(*b"\xA9nam", "Allegro"),
            Tag::Pair(*b"trkn", 1, 2),
            Tag::Text(*b"\xA9wrk", "Symphony No. 5"),
            Tag::Text(*b"\xA9mvn", "Allegro con brio"),
            Tag::Int(*b"\xA9mvi", 1),
            Tag::Int(*b"\xA9mvc", 4),
            Tag::Byte(*b"shwm", 1),
            Tag::Text(*b"\xA9wrt", "Beethoven"),
        ])
        .collect();
    let second: Vec<Tag<'_>> = album
        .iter()
        .copied()
        .chain([
            Tag::Text(*b"\xA9nam", "Encore"),
            Tag::Pair(*b"trkn", 2, 2),
            Tag::Byte(*b"rtng", 1),
        ])
        .collect();
    fs.add_file("/media/music/1.m4a", mp4(&first, true, 1), 1);
    fs.add_file("/media/music/2.m4a", mp4(&second, true, 2), 1);
    let library = library(&fs, &clock);
    library.scan_all().unwrap();

    let tracks = library
        .album_tracks("Orchestra", "Symphonies", Access::Full)
        .unwrap();
    let (allegro, encore) = (&tracks[0], &tracks[1]);
    assert_eq!(allegro.work.as_deref(), Some("Symphony No. 5"));
    assert_eq!(allegro.movement.as_deref(), Some("Allegro con brio"));
    assert_eq!(
        (allegro.movement_number, allegro.movement_count),
        (Some(1), Some(4))
    );
    assert!(allegro.show_movement);
    assert_eq!(allegro.composer.as_deref(), Some("Beethoven"));
    assert!(!allegro.explicit);
    assert!(encore.explicit);
    assert_eq!(
        (encore.work.as_deref(), encore.composer.as_deref()),
        (None, None)
    );
    assert!(!encore.show_movement);
}
