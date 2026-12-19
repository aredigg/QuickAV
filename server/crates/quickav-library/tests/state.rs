//! Profiles, per-profile item state, continue watching, up next, favourites and the codec
//! set.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::sync::Arc;
use std::time::Duration;

use quickav_library::{
    Access, ItemId, Library, LibraryError, MemoryFileSystem, ProfileId, StateUpdate,
};
use support::{Tag, TestClock, library, mp4};

/// A library with a three-episode show (one minute each) and a movie.
fn setup() -> (Library, Arc<TestClock>) {
    let fs = Arc::new(MemoryFileSystem::new());
    let clock = TestClock::at(1_000);
    for episode in 1..=3_u32 {
        let title = format!("Episode {episode}");
        let tags = [
            Tag::Byte(*b"stik", 10),
            Tag::Text(*b"tvsh", "Show"),
            Tag::Int(*b"tvsn", 1),
            Tag::Int(*b"tves", episode),
            Tag::Text(*b"\xA9nam", &title),
        ];
        fs.add_file(
            format!("/media/e{episode}.mp4"),
            mp4(&tags, false, episode),
            1,
        );
    }
    fs.add_file(
        "/media/movie.mp4",
        mp4(
            &[Tag::Byte(*b"stik", 9), Tag::Text(*b"\xA9nam", "Movie")],
            false,
            99,
        ),
        1,
    );
    let library = library(&fs, &clock);
    library.scan_all().unwrap();
    (library, clock)
}

/// Finds an item ID by title.
fn id(library: &Library, title: &str) -> ItemId {
    library.search(title, 1, Access::Full).unwrap()[0].id
}

/// Profiles: create, list, rename, conflicts (case-insensitive), invalid names, delete.
#[test]
fn profile_lifecycle() {
    let (library, _) = setup();
    let kids = library.create_profile("  Kids ").unwrap();
    assert_eq!(kids.name, "Kids");
    library.create_profile("Are").unwrap();
    let names: Vec<_> = library
        .profiles()
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["Are", "Kids"]);
    assert!(matches!(
        library.create_profile("kids"),
        Err(LibraryError::ProfileExists(_))
    ));
    assert!(matches!(
        library.create_profile("   "),
        Err(LibraryError::InvalidProfileName)
    ));
    assert!(matches!(
        library.create_profile(&"x".repeat(65)),
        Err(LibraryError::InvalidProfileName)
    ));
    assert!(library.rename_profile(kids.id, "Children").unwrap());
    assert!(matches!(
        library.rename_profile(kids.id, "ARE"),
        Err(LibraryError::ProfileExists(_))
    ));
    assert!(!library.rename_profile(ProfileId(999), "Ghost").unwrap());
    assert!(library.delete_profile(kids.id).unwrap());
    assert!(!library.delete_profile(kids.id).unwrap());
    assert_eq!(library.profile(kids.id).unwrap(), None);
}

/// Profile emoji (decision Q-STATE-3): a random one from the default set when none is
/// given, a chosen one kept, invalid ones refused, and changes saved.
#[test]
fn profile_emoji() {
    let (library, _) = setup();
    let kids = library.create_profile("Kids").unwrap();
    assert!(
        quickav_library::DEFAULT_PROFILE_EMOJI.contains(&kids.emoji.as_str()),
        "{}",
        kids.emoji
    );
    let fox = library
        .create_profile_with_emoji("Are", Some("🦊"))
        .unwrap();
    assert_eq!(fox.emoji, "🦊");
    let family = "👨‍👩‍👧‍👦";
    assert_eq!(
        library
            .create_profile_with_emoji("Family", Some(family))
            .unwrap()
            .emoji,
        family
    );
    for good in ["❤️", "🏳️‍🌈", "🇳🇴", "👍🏽", "🧑🏽‍🚀"] {
        let name = format!("Good {good}");
        assert_eq!(
            library
                .create_profile_with_emoji(&name, Some(good))
                .unwrap()
                .emoji,
            good
        );
    }
    for bad in [
        "",
        "A",
        "🦊 ",
        "ab🦊",
        "\u{7}",
        "🦊🦊",
        "🇳🇴🇸🇪",
        "\u{200D}",
        "\u{FE0F}",
    ] {
        assert!(
            matches!(
                library.create_profile_with_emoji("Bad", Some(bad)),
                Err(LibraryError::InvalidProfileEmoji)
            ),
            "{bad:?}"
        );
    }
    assert!(library.set_profile_emoji(kids.id, "🐼").unwrap());
    assert!(!library.set_profile_emoji(ProfileId(999), "🐼").unwrap());
    assert!(matches!(
        library.set_profile_emoji(kids.id, "x"),
        Err(LibraryError::InvalidProfileEmoji)
    ));
    assert_eq!(library.profile(kids.id).unwrap().unwrap().emoji, "🐼");
    // Both at once, or nothing: a taken name leaves the emoji alone too.
    assert!(matches!(
        library.update_profile(kids.id, Some("are"), Some("🐯")),
        Err(LibraryError::ProfileExists(_))
    ));
    assert_eq!(library.profile(kids.id).unwrap().unwrap().emoji, "🐼");
    assert!(library.update_profile(kids.id, Some("Kids"), None).unwrap());
    assert!(
        !library
            .update_profile(ProfileId(999), None, Some("🐯"))
            .unwrap()
    );
    let listed: Vec<_> = library
        .profiles()
        .unwrap()
        .into_iter()
        .filter(|p| !p.name.starts_with("Good"))
        .map(|p| (p.name, p.emoji))
        .collect();
    assert_eq!(
        listed,
        [
            ("Are".to_owned(), "🦊".to_owned()),
            ("Family".to_owned(), family.to_owned()),
            ("Kids".to_owned(), "🐼".to_owned())
        ]
    );
}

/// Position, watched and favourite rules.
#[test]
fn state_rules() {
    let (library, _) = setup();
    let profile = library.create_profile("Are").unwrap().id;
    let movie = id(&library, "movie");

    let state = library
        .update_item_state(
            profile,
            movie,
            StateUpdate {
                position: Some(Duration::from_secs(20)),
                ..StateUpdate::default()
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        (state.position, state.watched),
        (Duration::from_secs(20), false)
    );

    // Within the last 5 % of the 60 s duration: watched, position reset.
    let state = library
        .update_item_state(
            profile,
            movie,
            StateUpdate {
                position: Some(Duration::from_secs(58)),
                ..StateUpdate::default()
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!((state.position, state.watched), (Duration::ZERO, true));

    // Re-watching from the middle clears watched; favourite is independent.
    let state = library
        .update_item_state(
            profile,
            movie,
            StateUpdate {
                position: Some(Duration::from_secs(5)),
                favorite: Some(true),
                ..StateUpdate::default()
            },
        )
        .unwrap()
        .unwrap();
    assert!(!state.watched && state.favorite);
    assert_eq!(
        library.item_state(profile, movie).unwrap().position,
        Duration::from_secs(5)
    );

    // Unknown profile or item.
    assert_eq!(
        library
            .update_item_state(ProfileId(999), movie, StateUpdate::default())
            .unwrap(),
        None
    );
    assert_eq!(
        library
            .update_item_state(profile, ItemId(999), StateUpdate::default())
            .unwrap(),
        None
    );
}

/// Continue watching lists unfinished items, newest first; profiles are separate.
#[test]
fn continue_watching_per_profile() {
    let (library, clock) = setup();
    let are = library.create_profile("Are").unwrap().id;
    let kids = library.create_profile("Kids").unwrap().id;
    let position = |seconds| StateUpdate {
        position: Some(Duration::from_secs(seconds)),
        ..StateUpdate::default()
    };
    library
        .update_item_state(are, id(&library, "movie"), position(10))
        .unwrap();
    clock.advance(10);
    library
        .update_item_state(are, id(&library, "episode 2"), position(30))
        .unwrap();
    let titles: Vec<_> = library
        .continue_watching(are, 10, Access::Full)
        .unwrap()
        .into_iter()
        .map(|(item, _)| item.title)
        .collect();
    assert_eq!(titles, ["Episode 2", "Movie"]);
    assert_eq!(
        library.continue_watching(kids, 10, Access::Full).unwrap(),
        []
    );
}

/// Up next follows the most recently finished episode of each show.
#[test]
fn up_next_follows_episodes() {
    let (library, clock) = setup();
    let profile = library.create_profile("Are").unwrap().id;
    let watched = StateUpdate {
        watched: Some(true),
        ..StateUpdate::default()
    };
    library
        .update_item_state(profile, id(&library, "episode 1"), watched)
        .unwrap();
    let next: Vec<_> = library
        .up_next(profile, 10, Access::Full)
        .unwrap()
        .into_iter()
        .map(|item| item.title)
        .collect();
    assert_eq!(next, ["Episode 2"]);

    clock.advance(10);
    library
        .update_item_state(profile, id(&library, "episode 2"), watched)
        .unwrap();
    clock.advance(10);
    library
        .update_item_state(profile, id(&library, "episode 3"), watched)
        .unwrap();
    assert_eq!(library.up_next(profile, 10, Access::Full).unwrap(), []);
}

/// Favourites, and deleting a profile removes its state.
#[test]
fn favourites_and_cascade() {
    let (library, _) = setup();
    let profile = library.create_profile("Are").unwrap().id;
    let favourite = StateUpdate {
        favorite: Some(true),
        ..StateUpdate::default()
    };
    library
        .update_item_state(profile, id(&library, "movie"), favourite)
        .unwrap();
    assert_eq!(library.favorites(profile, Access::Full).unwrap().len(), 1);
    library.delete_profile(profile).unwrap();
    let again = library.create_profile("Are").unwrap().id;
    assert_eq!(library.favorites(again, Access::Full).unwrap(), []);
}

/// The codec set covers every visible item.
#[test]
fn codec_set() {
    let (library, _) = setup();
    let codecs: Vec<_> = library.codecs(Access::Full).unwrap().into_iter().collect();
    assert_eq!(codecs, ["ac-3", "avc1.640028"]);
}
