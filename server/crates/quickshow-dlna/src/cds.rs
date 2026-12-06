//! ContentDirectory browsing over the library (always the restricted view: DLNA renderers
//! cannot enter a PIN).

use quickshow_core::Category;
use quickshow_library::{Access, Library, LibraryError, Page};

use crate::didl::Didl;
use crate::ids::ObjectId;

/// Access level of every DLNA request (decision Q-PIN-2).
const ACCESS: Access = Access::Restricted;
/// Container class of plain folders.
const FOLDER: &str = "object.container.storageFolder";

/// Why a Browse failed, as a UPnP error.
#[derive(Debug, PartialEq, Eq)]
pub enum BrowseError {
    /// 701: the object does not exist (or is locked).
    NoSuchObject,
    /// 402: an argument is invalid.
    InvalidArgs,
    /// 720: the library failed.
    CannotProcess(String),
}

impl BrowseError {
    /// Returns the UPnP error code and description.
    #[must_use]
    pub fn code(&self) -> (u16, String) {
        match self {
            Self::NoSuchObject => (701, "No such object".to_owned()),
            Self::InvalidArgs => (402, "Invalid args".to_owned()),
            Self::CannotProcess(message) => (720, format!("Cannot process the request: {message}")),
        }
    }
}

impl From<LibraryError> for BrowseError {
    /// Library errors cannot be processed further.
    fn from(error: LibraryError) -> Self {
        Self::CannotProcess(error.to_string())
    }
}

/// A Browse result.
#[derive(Debug, PartialEq, Eq)]
pub struct BrowseResult {
    /// The DIDL-Lite document.
    pub result: String,
    /// Objects in this page.
    pub returned: u32,
    /// Objects in total.
    pub total: u32,
}

/// One child in a listing, before rendering.
enum Entry {
    /// A container.
    Container {
        /// Its ID.
        id: ObjectId,
        /// Display title.
        title: String,
        /// UPnP class.
        class: &'static str,
        /// Number of children, when cheap to know.
        count: Option<u32>,
        /// Artist (albums).
        artist: Option<String>,
    },
    /// A media item.
    Item(quickshow_library::ItemId),
}

/// A plain folder entry.
fn folder(id: ObjectId, title: impl Into<String>, count: Option<u32>) -> Entry {
    Entry::Container {
        id,
        title: title.into(),
        class: FOLDER,
        count,
        artist: None,
    }
}

/// Lists the children of an object.
fn children(library: &Library, object: &ObjectId) -> Result<Vec<Entry>, BrowseError> {
    let items = |list: Vec<quickshow_library::ItemSummary>| {
        list.into_iter().map(|item| Entry::Item(item.id)).collect()
    };
    Ok(match object {
        ObjectId::Root => library
            .category_counts(ACCESS)?
            .into_iter()
            .map(|(category, count)| {
                folder(ObjectId::Category(category), category.label(), Some(count))
            })
            .collect(),
        ObjectId::Category(Category::Shows) => library
            .shows(ACCESS)?
            .into_iter()
            .map(|group| folder(ObjectId::Show(group.key), group.title, None))
            .collect(),
        ObjectId::Category(Category::Channels) => library
            .channels(ACCESS)?
            .into_iter()
            .map(|group| folder(ObjectId::Channel(group.key), group.title, Some(group.count)))
            .collect(),
        ObjectId::Category(Category::Music) => {
            vec![
                folder(ObjectId::Albums, "Albums", None),
                folder(ObjectId::Artists, "Artists", None),
            ]
        }
        ObjectId::Category(category) => items(library.items(*category, Page::ALL, ACCESS)?),
        ObjectId::Show(show) => library
            .seasons(show, ACCESS)?
            .into_iter()
            .filter_map(|group| {
                let season = group.key.parse().ok()?;
                Some(folder(
                    ObjectId::Season(show.clone(), season),
                    group.title,
                    Some(group.count),
                ))
            })
            .collect(),
        ObjectId::Season(show, season) => items(library.episodes(show, *season, ACCESS)?),
        ObjectId::Channel(channel) => {
            items(library.channel_episodes(channel, None, Page::ALL, ACCESS)?)
        }
        ObjectId::Albums => library
            .albums(Page::ALL, ACCESS)?
            .into_iter()
            .map(|album| Entry::Container {
                id: ObjectId::Album(album.artist.clone(), album.title.clone()),
                title: album.title,
                class: "object.container.album.musicAlbum",
                count: Some(album.tracks),
                artist: Some(album.artist),
            })
            .collect(),
        ObjectId::Artists => library
            .artists(ACCESS)?
            .into_iter()
            .map(|group| Entry::Container {
                id: ObjectId::Artist(group.key),
                title: group.title,
                class: "object.container.person.musicArtist",
                count: None,
                artist: None,
            })
            .collect(),
        ObjectId::Album(artist, album) => items(library.album_tracks(artist, album, ACCESS)?),
        ObjectId::Artist(artist) => {
            let mut entries: Vec<Entry> = library
                .albums(Page::ALL, ACCESS)?
                .into_iter()
                .filter(|album| album.artist == *artist)
                .map(|album| Entry::Container {
                    id: ObjectId::Album(album.artist.clone(), album.title.clone()),
                    title: album.title,
                    class: "object.container.album.musicAlbum",
                    count: Some(album.tracks),
                    artist: Some(album.artist),
                })
                .collect();
            entries.extend(items(library.music_videos(artist, ACCESS)?));
            entries
        }
        ObjectId::Item(_) => Vec::new(),
    })
}

/// Describes an object itself (`BrowseMetadata`).
fn metadata(library: &Library, object: &ObjectId) -> Result<Entry, BrowseError> {
    let title = match object {
        ObjectId::Root => "QuickShow".to_owned(),
        ObjectId::Category(category) => category.label().to_owned(),
        ObjectId::Show(show) | ObjectId::Channel(show) | ObjectId::Artist(show) => show.clone(),
        ObjectId::Season(_, season) => format!("Season {season}"),
        ObjectId::Albums => "Albums".to_owned(),
        ObjectId::Artists => "Artists".to_owned(),
        ObjectId::Album(_, album) => album.clone(),
        ObjectId::Item(id) => {
            return library
                .item(*id, ACCESS)?
                .map(|_| Entry::Item(*id))
                .ok_or(BrowseError::NoSuchObject);
        }
    };
    Ok(folder(object.clone(), title, None))
}

/// Answers a Browse action.
///
/// `flag` is `BrowseMetadata` or `BrowseDirectChildren`; `count` 0 means everything from
/// `start`. `base` is the server's base URL for resource links.
///
/// # Errors
///
/// [`BrowseError`] for unknown objects, bad arguments or library failures.
pub fn browse(
    library: &Library,
    id: &str,
    flag: &str,
    start: u32,
    count: u32,
    base: &str,
) -> Result<BrowseResult, BrowseError> {
    let object = ObjectId::parse(id).ok_or(BrowseError::NoSuchObject)?;
    let (entries, parent_of_entries, total) = match flag {
        "BrowseMetadata" => (vec![metadata(library, &object)?], object.parent(), 1),
        "BrowseDirectChildren" => {
            let all = children(library, &object)?;
            let total = u32::try_from(all.len()).unwrap_or(u32::MAX);
            let start = usize::try_from(start).unwrap_or(usize::MAX);
            let take = if count == 0 {
                usize::MAX
            } else {
                usize::try_from(count).unwrap_or(usize::MAX)
            };
            (
                all.into_iter().skip(start).take(take).collect(),
                id.to_owned(),
                total,
            )
        }
        _ => return Err(BrowseError::InvalidArgs),
    };
    let mut didl = Didl::default();
    for entry in entries {
        match entry {
            Entry::Container {
                id: child,
                title,
                class,
                count,
                artist,
            } => {
                let parent = if flag == "BrowseMetadata" {
                    child.parent()
                } else {
                    parent_of_entries.clone()
                };
                didl.container(
                    &child.format(),
                    &parent,
                    &title,
                    class,
                    count,
                    artist.as_deref(),
                );
            }
            Entry::Item(item_id) => {
                if let Some(item) = library.item(item_id, ACCESS)? {
                    didl.item(
                        &ObjectId::Item(item_id).format(),
                        &parent_of_entries,
                        &item,
                        base,
                    );
                }
            }
        }
    }
    let returned = didl.count();
    Ok(BrowseResult {
        result: didl.finish(),
        returned,
        total,
    })
}
