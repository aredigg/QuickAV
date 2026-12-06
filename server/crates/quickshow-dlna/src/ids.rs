//! ContentDirectory object IDs: the browse tree over the library's categories.
//!
//! IDs are short paths; names are percent-encoded so a `/` inside a show or album name
//! stays part of the name:
//!
//! | ID | Object |
//! |---|---|
//! | `0` | root |
//! | `movies`, `shows`, `channels`, `standalone`, `music` | category containers |
//! | `s/<show>` | a show (its seasons) |
//! | `s/<show>/<season>` | a season (its episodes) |
//! | `c/<channel>` | a channel (its episodes) |
//! | `albums`, `artists` | music containers |
//! | `al/<artist>/<album>` | an album (its tracks) |
//! | `ar/<artist>` | an artist (albums and music videos) |
//! | `i/<item>` | a media item |

use std::fmt::Write as _;

use quickshow_core::Category;
use quickshow_http::percent_decode;
use quickshow_library::ItemId;

/// A decoded object ID.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ObjectId {
    /// The root container (`0`).
    Root,
    /// A category container.
    Category(Category),
    /// A show.
    Show(String),
    /// A season of a show.
    Season(String, u32),
    /// A channel.
    Channel(String),
    /// All albums.
    Albums,
    /// All music artists.
    Artists,
    /// An album of an artist.
    Album(String, String),
    /// An artist.
    Artist(String),
    /// A media item.
    Item(ItemId),
}

/// Percent-encodes a name for use inside an ID: `%`, `/`, the characters XML and URLs
/// treat specially, and control characters. Everything else (including non-ASCII text)
/// stays as it is.
fn encode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '%'
            | '/'
            | '&'
            | '<'
            | '>'
            | '"'
            | '\''
            | '#'
            | '?'
            | '\u{0}'..='\u{1F}'
            | '\u{7F}' => {
                let _ = write!(out, "%{:02X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

impl ObjectId {
    /// Parses an ID; `None` for anything unknown.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        let parts: Vec<String> = id
            .split('/')
            .map(|part| percent_decode(part, false))
            .collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        Some(match parts.as_slice() {
            ["0"] => Self::Root,
            ["albums"] => Self::Albums,
            ["artists"] => Self::Artists,
            [category] => Self::Category(Category::from_id(category)?),
            ["s", show] => Self::Show((*show).to_owned()),
            ["s", show, season] => Self::Season((*show).to_owned(), season.parse().ok()?),
            ["c", channel] => Self::Channel((*channel).to_owned()),
            ["al", artist, album] => Self::Album((*artist).to_owned(), (*album).to_owned()),
            ["ar", artist] => Self::Artist((*artist).to_owned()),
            ["i", item] => Self::Item(ItemId(item.parse().ok()?)),
            _ => return None,
        })
    }

    /// Formats the ID.
    #[must_use]
    pub fn format(&self) -> String {
        match self {
            Self::Root => "0".to_owned(),
            Self::Category(category) => category.id().to_owned(),
            Self::Show(show) => format!("s/{}", encode(show)),
            Self::Season(show, season) => format!("s/{}/{season}", encode(show)),
            Self::Channel(channel) => format!("c/{}", encode(channel)),
            Self::Albums => "albums".to_owned(),
            Self::Artists => "artists".to_owned(),
            Self::Album(artist, album) => format!("al/{}/{}", encode(artist), encode(album)),
            Self::Artist(artist) => format!("ar/{}", encode(artist)),
            Self::Item(id) => format!("i/{}", id.0),
        }
    }

    /// The parent's ID string (`-1` for the root). Items do not know their container (they
    /// can appear in several), so the caller passes it when listing children.
    #[must_use]
    pub fn parent(&self) -> String {
        match self {
            Self::Root => "-1".to_owned(),
            Self::Category(_) | Self::Item(_) => "0".to_owned(),
            Self::Show(_) => Self::Category(Category::Shows).format(),
            Self::Season(show, _) => Self::Show(show.clone()).format(),
            Self::Channel(_) => Self::Category(Category::Channels).format(),
            Self::Albums | Self::Artists => Self::Category(Category::Music).format(),
            Self::Album(..) => Self::Albums.format(),
            Self::Artist(_) => Self::Artists.format(),
        }
    }
}

/// Unit tests for the ID scheme.
#[cfg(test)]
mod tests {
    use super::ObjectId;
    use quickshow_core::Category;
    use quickshow_library::ItemId;

    /// Every kind of ID round-trips, including names with slashes, percent signs and
    /// non-ASCII characters.
    #[test]
    fn round_trips() {
        let ids = [
            ObjectId::Root,
            ObjectId::Category(Category::Movies),
            ObjectId::Show("AC/DC & Friends 100%".into()),
            ObjectId::Season("Show".into(), 2),
            ObjectId::Channel("Kanal Ø".into()),
            ObjectId::Albums,
            ObjectId::Artists,
            ObjectId::Album("Bjørk".into(), "Debut/Live".into()),
            ObjectId::Artist("Band".into()),
            ObjectId::Item(ItemId(42)),
        ];
        for id in ids {
            assert_eq!(
                ObjectId::parse(&id.format()),
                Some(id.clone()),
                "{}",
                id.format()
            );
        }
        assert_eq!(ObjectId::Show("AC/DC".into()).format(), "s/AC%2FDC");
    }

    /// Unknown IDs are rejected; parents follow the tree.
    #[test]
    fn unknown_and_parents() {
        for bad in ["", "x", "s", "s/a/b/c", "i/x", "s/a/x"] {
            assert_eq!(ObjectId::parse(bad), None, "{bad}");
        }
        assert_eq!(ObjectId::Season("S".into(), 1).parent(), "s/S");
        assert_eq!(ObjectId::Root.parent(), "-1");
        assert_eq!(ObjectId::Album("A".into(), "B".into()).parent(), "albums");
    }
}
