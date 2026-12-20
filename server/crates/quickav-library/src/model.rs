//! Values the library hands out: item IDs, summaries, groups, changes and scan reports.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use quickav_core::{Category, Fingerprint, MediaInfo};

/// The stable object ID of a library item.
///
/// IDs are never reused and survive restarts, rescans, renames and moves (decision
/// Q-LIB-5), so clients can keep resume positions and favourites against them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ItemId(pub i64);

impl fmt::Display for ItemId {
    /// Writes the numeric ID.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The listing view of an item: everything needed to show it in a grid or list, without
/// decoding its full media description.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ItemSummary {
    /// The stable item ID.
    pub id: ItemId,
    /// The library category.
    pub category: Category,
    /// Display title (the `©nam` tag, or the file name without extension).
    pub title: String,
    /// The release year, when tagged.
    pub year: Option<u16>,
    /// The duration, when known.
    pub duration: Option<Duration>,
    /// Show (Shows) or channel (Channels) name.
    pub show: Option<String>,
    /// Season number (Shows, Channels).
    pub season: Option<u32>,
    /// Episode number (Shows, Channels).
    pub episode: Option<u32>,
    /// Grouping (Channels: Videos, Shorts, Live, playlist).
    pub grouping: Option<String>,
    /// Track artist (Music).
    pub artist: Option<String>,
    /// Album artist (Music; falls back to the artist).
    pub album_artist: Option<String>,
    /// Album (Music).
    pub album: Option<String>,
    /// Disc number (Music).
    pub disc: Option<u32>,
    /// Track number (Music).
    pub track: Option<u32>,
    /// When the item was first added, in seconds since the Unix epoch.
    pub added_at: i64,
    /// Whether the item is hidden as a duplicate.
    pub hidden: bool,
    /// The genre (`©gen`), when tagged.
    pub genre: Option<String>,
    /// Whether the item is tagged explicit (`rtng`).
    pub explicit: bool,
    /// The work (`©wrk`), when tagged.
    pub work: Option<String>,
    /// The movement name (`©mvn`), when tagged.
    pub movement: Option<String>,
    /// The movement number (`©mvi`), when tagged.
    pub movement_number: Option<u32>,
    /// The number of movements (`©mvc`), when tagged.
    pub movement_count: Option<u32>,
    /// Whether to show the work and movement instead of the title (`shwm`).
    pub show_movement: bool,
    /// The composer (`©wrt`), when tagged.
    pub composer: Option<String>,
}

/// The full view of an item: summary, location, fingerprint and media description.
#[derive(Clone, PartialEq, Debug)]
pub struct LibraryItem {
    /// The listing view.
    pub summary: ItemSummary,
    /// The current file path.
    pub path: PathBuf,
    /// File size in bytes.
    pub size: u64,
    /// The content fingerprint.
    pub fingerprint: Fingerprint,
    /// Tracks, metadata and chapters.
    pub info: MediaInfo,
}

/// A browsable group: a show, season, channel, grouping, album or artist.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Group {
    /// The value that identifies the group in follow-up queries (e.g. the show name, or the
    /// season number as text).
    pub key: String,
    /// Display title.
    pub title: String,
    /// Number of items in the group.
    pub count: u32,
    /// The newest year among the items, when any are tagged.
    pub year: Option<u16>,
    /// A representative item (e.g. for artwork): the first item in the group's order.
    pub representative: ItemId,
    /// The genre of shows and channels (the first in alphabetical order among their
    /// episodes); `None` for other groups.
    pub genre: Option<String>,
}

/// An album in the music view.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Album {
    /// Album artist (or artist when no album artist is tagged).
    pub artist: String,
    /// Album title.
    pub title: String,
    /// Number of tracks.
    pub tracks: u32,
    /// The newest year among the tracks, when tagged.
    pub year: Option<u16>,
    /// A representative track (for artwork).
    pub representative: ItemId,
    /// Whether any track is explicit (Design.md Q-UX-45).
    pub explicit: bool,
    /// The total length of the tracks with a known length.
    pub duration: Option<Duration>,
    /// The genre (the first in sort order when the tracks differ).
    pub genre: Option<String>,
}

/// A window into a long list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Page {
    /// Number of entries to skip.
    pub offset: u32,
    /// Maximum number of entries to return.
    pub limit: u32,
}

impl Page {
    /// Everything (no paging).
    pub const ALL: Self = Self {
        offset: 0,
        limit: u32::MAX,
    };

    /// Creates a page.
    #[must_use]
    pub const fn new(offset: u32, limit: u32) -> Self {
        Self { offset, limit }
    }
}

/// What happened to an item.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ChangeKind {
    /// The item appeared.
    Added,
    /// The file changed in place, or the item's flags changed.
    Updated,
    /// The file was renamed or moved (or reappeared); same ID, new path.
    Moved,
    /// The file disappeared; the item is kept for a while in case it comes back.
    Removed,
    /// A removed item was forgotten after the retention period.
    Purged,
}

impl ChangeKind {
    /// Returns the identifier stored in the database and sent to clients.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Updated => "updated",
            Self::Moved => "moved",
            Self::Removed => "removed",
            Self::Purged => "purged",
        }
    }

    /// Parses an identifier produced by [`id`](Self::id).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        [
            Self::Added,
            Self::Updated,
            Self::Moved,
            Self::Removed,
            Self::Purged,
        ]
        .into_iter()
        .find(|kind| kind.id() == id)
    }
}

/// One entry of the change log, the source of the server's push notifications.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Change {
    /// Monotonic sequence number; the newest one is the library's update ID.
    pub seq: u64,
    /// The affected item.
    pub item: ItemId,
    /// What happened.
    pub kind: ChangeKind,
    /// When, in seconds since the Unix epoch.
    pub at: i64,
}

/// Library-wide numbers for the admin tool.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LibraryStats {
    /// Present items.
    pub items: u64,
    /// Items whose file is missing (kept for the retention period).
    pub missing: u64,
    /// Present items hidden as duplicates.
    pub hidden: u64,
    /// Present items locked behind the PIN.
    pub locked: u64,
    /// Files that could not be used.
    pub failures: u64,
    /// Profiles.
    pub profiles: u64,
}

/// What a scan did.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct ScanReport {
    /// Items added.
    pub added: usize,
    /// Items whose file changed in place.
    pub updated: usize,
    /// Items found again under a new path (renamed, moved or restored).
    pub moved: usize,
    /// Items whose file disappeared.
    pub removed: usize,
    /// Removed items forgotten after the retention period.
    pub purged: usize,
    /// Files unchanged since the last scan (not probed again).
    pub unchanged: usize,
    /// Files that could not be probed, with the reason.
    pub failed: Vec<(PathBuf, String)>,
    /// Directories that could not be read.
    pub unreadable: Vec<PathBuf>,
    /// Symlinks skipped by the symlink policy.
    pub skipped_links: Vec<PathBuf>,
    /// Number of groups of present items sharing a fingerprint.
    pub duplicate_groups: usize,
}

impl ScanReport {
    /// Whether the scan changed anything clients can see.
    #[must_use]
    pub const fn changed(&self) -> bool {
        self.added + self.updated + self.moved + self.removed + self.purged > 0
    }
}
