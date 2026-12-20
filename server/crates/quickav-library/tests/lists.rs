//! Sorting and filtering lists (decision Q-API-8, Design.md Q-UX-28): by title or release
//! date, reversed; by genre, 4K, HDR (Dolby Vision included), person, decade, unwatched and
//! favourites. Filters apply before paging, so pages stay full.

#![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

mod support;

use std::sync::Arc;

use quickav_core::Category;
use quickav_library::{
    Access, Library, ListOptions, MemoryFileSystem, Page, ProfileId, Sort, StateUpdate,
};
use support::{Tag, TestClock, Video, library, mp4_video};

/// The cast list of an `iTunMOVI` tag.
fn cast(names: &[&str]) -> String {
    let entries: String = names
        .iter()
        .flat_map(|name| ["<dict><key>name</key><string>", name, "</string></dict>"])
        .collect();
    format!("<plist><dict><key>cast</key><array>{entries}</array></dict></plist>")
}

/// Five movies (titles, dates, genres, sizes, HDR and cast differ), and a show with two
/// seasons of episodes.
fn setup() -> (Library, ProfileId) {
    let fs = Arc::new(MemoryFileSystem::new());
    let hd = Video {
        width: 1920,
        height: 1080,
        hdr: false,
    };
    let uhd = Video {
        width: 3840,
        height: 2160,
        hdr: false,
    };
    let uhd_hdr = Video {
        width: 3840,
        height: 2160,
        hdr: true,
    };
    let vertical = Video {
        width: 2160,
        height: 3840,
        hdr: false,
    };
    let movies = [
        (
            "Alien",
            "1979-05-25",
            "Horror",
            hd,
            cast(&["Sigourney Weaver"]),
        ),
        (
            "Blade Runner",
            "1982-06-25",
            "Science Fiction",
            uhd_hdr,
            cast(&["Harrison Ford"]),
        ),
        (
            "Casablanca",
            "1942-11-26",
            "drama",
            hd,
            cast(&["Humphrey Bogart"]),
        ),
        (
            "Dune",
            "2021-10-22",
            "Science Fiction",
            uhd,
            cast(&["Timothée Chalamet"]),
        ),
        ("Encore", "2023-01-01", "Music", vertical, cast(&[])),
    ];
    for (index, (title, date, genre, video, people)) in movies.iter().enumerate() {
        let salt = u32::try_from(index).unwrap();
        let tags = [
            Tag::Byte(*b"stik", 9),
            Tag::Text(*b"\xA9nam", title),
            Tag::Text(*b"\xA9day", date),
            Tag::Text(*b"\xA9gen", genre),
            Tag::Freeform("iTunMOVI", people),
        ];
        // Added in reverse, so database order is not title order.
        fs.add_file(
            format!("/media/m/{}.mp4", 9 - index),
            mp4_video(&tags, Some(*video), salt),
            1,
        );
    }
    for (season, episode, title, date) in [
        (1, 1, "Pilot", "2010-01-01"),
        (1, 2, "Second", "2010-01-08"),
        (2, 1, "Return", "2011-01-01"),
    ] {
        let tags = [
            Tag::Byte(*b"stik", 10),
            Tag::Text(*b"tvsh", "Show"),
            Tag::Int(*b"tvsn", season),
            Tag::Int(*b"tves", episode),
            Tag::Text(*b"\xA9nam", title),
            Tag::Text(*b"\xA9day", date),
            Tag::Text(*b"\xA9gen", "Comedy"),
        ];
        fs.add_file(
            format!("/media/s/{season}-{episode}.mp4"),
            mp4_video(&tags, Some(hd), 100 + season * 10 + episode),
            1,
        );
    }
    let library = library(&fs, &TestClock::at(1_000));
    library.scan_all().unwrap();
    let profile = library.create_profile("Are").unwrap().id;
    (library, profile)
}

/// The titles of a category's items with the given options.
fn titles(library: &Library, category: Category, options: &ListOptions) -> Vec<String> {
    library
        .list_items(category, options, Page::ALL, Access::Full)
        .unwrap()
        .into_iter()
        .map(|item| item.title)
        .collect()
}

/// Title order by default; release date on request; both reversed.
#[test]
fn sorting() {
    let (library, _) = setup();
    let all = ListOptions::default();
    assert_eq!(
        titles(&library, Category::Movies, &all),
        ["Alien", "Blade Runner", "Casablanca", "Dune", "Encore"]
    );
    let by_date = ListOptions {
        sort: Sort::Date,
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &by_date),
        ["Casablanca", "Alien", "Blade Runner", "Dune", "Encore"]
    );
    let newest = ListOptions {
        sort: Sort::Date,
        reverse: true,
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &newest),
        ["Encore", "Dune", "Blade Runner", "Alien", "Casablanca"]
    );
    let z_to_a = ListOptions {
        reverse: true,
        ..ListOptions::default()
    };
    assert_eq!(titles(&library, Category::Movies, &z_to_a)[0], "Encore");
}

/// Genre (any case), 4K (by width, or height when vertical), HDR, person, decade; and
/// several at once.
#[test]
fn filters() {
    let (library, _) = setup();
    let genre = |name: &str| ListOptions {
        genre: Some(name.to_owned()),
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &genre("science fiction")),
        ["Blade Runner", "Dune"]
    );
    assert_eq!(
        titles(&library, Category::Movies, &genre("Drama")),
        ["Casablanca"]
    );
    let uhd = ListOptions {
        uhd: true,
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &uhd),
        ["Blade Runner", "Dune", "Encore"]
    );
    let hdr = ListOptions {
        hdr: true,
        ..ListOptions::default()
    };
    assert_eq!(titles(&library, Category::Movies, &hdr), ["Blade Runner"]);
    let person = ListOptions {
        person: Some("harrison ford".to_owned()),
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &person),
        ["Blade Runner"]
    );
    let decade = ListOptions {
        decade: Some(1980),
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &decade),
        ["Blade Runner"]
    );
    let both = ListOptions {
        uhd: true,
        genre: Some("Science Fiction".to_owned()),
        sort: Sort::Date,
        reverse: true,
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &both),
        ["Dune", "Blade Runner"]
    );
    // Paging happens after filtering: pages are full.
    let page = library
        .list_items(
            Category::Movies,
            &uhd,
            Page {
                offset: 1,
                limit: 1,
            },
            Access::Full,
        )
        .unwrap();
    assert_eq!(page[0].title, "Dune");
}

/// Unwatched and favourites follow a profile's state.
#[test]
fn state_filters() {
    let (library, profile) = setup();
    let id = |title: &str| library.search(title, 1, Access::Full).unwrap()[0].id;
    library
        .update_item_state(
            profile,
            id("Alien"),
            StateUpdate {
                watched: Some(true),
                ..StateUpdate::default()
            },
        )
        .unwrap();
    library
        .update_item_state(
            profile,
            id("Dune"),
            StateUpdate {
                favorite: Some(true),
                ..StateUpdate::default()
            },
        )
        .unwrap();
    let unwatched = ListOptions {
        unwatched: true,
        profile: Some(profile),
        ..ListOptions::default()
    };
    assert_eq!(
        titles(&library, Category::Movies, &unwatched),
        ["Blade Runner", "Casablanca", "Dune", "Encore"]
    );
    let favorites = ListOptions {
        favorites: true,
        profile: Some(profile),
        ..ListOptions::default()
    };
    assert_eq!(titles(&library, Category::Movies, &favorites), ["Dune"]);
    // Without a profile these filters are refused.
    assert!(
        library
            .list_items(
                Category::Movies,
                &ListOptions {
                    unwatched: true,
                    ..ListOptions::default()
                },
                Page::ALL,
                Access::Full
            )
            .is_err()
    );
}

/// Shows and channels as groups: a show is listed when any episode matches; date order is
/// the first release; episodes of a season sort and filter too.
#[test]
fn groups_and_episodes() {
    let (library, _) = setup();
    let comedy = ListOptions {
        genre: Some("Comedy".to_owned()),
        ..ListOptions::default()
    };
    let shows = library.list_shows(&comedy, Access::Full).unwrap();
    assert_eq!((shows[0].title.as_str(), shows[0].count), ("Show", 3));
    let horror = ListOptions {
        genre: Some("Horror".to_owned()),
        ..ListOptions::default()
    };
    assert_eq!(library.list_shows(&horror, Access::Full).unwrap(), []);
    let by_title = ListOptions {
        sort: Sort::Title,
        reverse: true,
        ..ListOptions::default()
    };
    let episodes: Vec<_> = library
        .list_episodes("Show", 1, &by_title, Access::Full)
        .unwrap()
        .into_iter()
        .map(|item| item.title)
        .collect();
    assert_eq!(episodes, ["Second", "Pilot"]);
    let default: Vec<_> = library
        .list_episodes("Show", 1, &ListOptions::default(), Access::Full)
        .unwrap()
        .into_iter()
        .map(|item| item.title)
        .collect();
    assert_eq!(default, ["Pilot", "Second"], "episode order by default");
}

/// What a category can be filtered by: its genres, decades, people, and whether it has
/// 4K and HDR items.
#[test]
fn filter_choices() {
    let (library, _) = setup();
    let choices = library
        .filter_choices(Category::Movies, Access::Full)
        .unwrap();
    assert_eq!(
        choices.genres,
        ["drama", "Horror", "Music", "Science Fiction"]
    );
    assert_eq!(choices.decades, [1940, 1970, 1980, 2020]);
    assert_eq!(
        choices.people,
        [
            "Harrison Ford",
            "Humphrey Bogart",
            "Sigourney Weaver",
            "Timothée Chalamet"
        ]
    );
    assert!(choices.uhd && choices.hdr);
    let shows = library
        .filter_choices(Category::Shows, Access::Full)
        .unwrap();
    assert_eq!(shows.genres, ["Comedy"]);
    assert!(!shows.uhd && !shows.hdr);
}

/// Items and shows carry their genre, for the lines below the cards (Design.md §5.4.1,
/// §5.4.2).
#[test]
fn genres_in_lists() {
    let (library, _) = setup();
    let movies = library
        .list_items(
            Category::Movies,
            &ListOptions::default(),
            Page::ALL,
            Access::Full,
        )
        .unwrap();
    assert_eq!(movies[0].genre.as_deref(), Some("Horror"));
    let shows = library
        .list_shows(&ListOptions::default(), Access::Full)
        .unwrap();
    assert_eq!(shows[0].genre.as_deref(), Some("Comedy"));
}

/// A show's episodes across its seasons, in episode order (for the show page's next
/// episode and its row of episodes not yet played), filtered like other lists.
#[test]
fn show_episodes_across_seasons() {
    let (library, profile) = setup();
    let all = library
        .list_show_episodes("Show", &ListOptions::default(), Access::Full)
        .unwrap();
    let titles: Vec<_> = all.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Pilot", "Second", "Return"]);
    let none = library
        .list_show_episodes("No Such Show", &ListOptions::default(), Access::Full)
        .unwrap();
    assert_eq!(none.len(), 0, "{none:?}");

    library
        .update_item_state(
            profile,
            all[0].id,
            StateUpdate {
                watched: Some(true),
                ..StateUpdate::default()
            },
        )
        .unwrap();
    let unwatched = ListOptions {
        unwatched: true,
        profile: Some(profile),
        ..ListOptions::default()
    };
    let titles: Vec<_> = library
        .list_show_episodes("Show", &unwatched, Access::Full)
        .unwrap()
        .into_iter()
        .map(|e| e.title)
        .collect();
    assert_eq!(titles, ["Second", "Return"]);
}

/// Marking many items at once (the watched toggle of show, season and channel pages,
/// Q-UX-29): watched resets positions; unknown items are skipped; an unknown profile
/// changes nothing.
#[test]
fn mark_many_watched() {
    let (library, profile) = setup();
    let episodes = library
        .list_show_episodes("Show", &ListOptions::default(), Access::Full)
        .unwrap();
    let ids: Vec<_> = episodes.iter().map(|e| e.id).collect();
    library
        .update_item_state(
            profile,
            ids[1],
            StateUpdate {
                position: Some(std::time::Duration::from_secs(1)),
                ..StateUpdate::default()
            },
        )
        .unwrap();

    let mut with_unknown = ids.clone();
    with_unknown.push(quickav_library::ItemId(99_999));
    assert_eq!(
        library.set_watched(profile, &with_unknown, true).unwrap(),
        Some(3)
    );
    for id in &ids {
        let state = library.item_state(profile, *id).unwrap();
        assert!(state.watched);
        assert!(state.position.is_zero());
    }
    assert_eq!(
        library.set_watched(profile, &ids[..2], false).unwrap(),
        Some(2)
    );
    assert!(!library.item_state(profile, ids[0]).unwrap().watched);
    assert!(library.item_state(profile, ids[2]).unwrap().watched);
    assert_eq!(
        library.set_watched(ProfileId(999), &ids, true).unwrap(),
        None
    );
}
