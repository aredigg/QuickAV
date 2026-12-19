//! Embedded MP4 metadata, following the iTunes-style tag vocabulary that ViDL writes.
//!
//! See `Implementation.md` §3.4 for the tag table. Only embedded tags are used — there are no
//! sidecar files and no online lookups (decision Q-MEDIA-2).

use std::collections::BTreeMap;

/// The media kind from the `stik` tag.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MediaKind {
    /// `stik` 0: Home Video (historically also "Movie").
    HomeVideo,
    /// `stik` 1: Music.
    Music,
    /// `stik` 2: Audiobook.
    Audiobook,
    /// `stik` 6: Music Video.
    MusicVideo,
    /// `stik` 9: Movie.
    Movie,
    /// `stik` 10: TV Show (ViDL writes this for YouTube videos).
    TvShow,
    /// `stik` 11: Booklet.
    Booklet,
    /// `stik` 14: Ringtone.
    Ringtone,
    /// `stik` 21: Podcast.
    Podcast,
    /// `stik` 23: iTunes U.
    ITunesU,
    /// Any other value, kept as found.
    Unknown(u8),
}

impl MediaKind {
    /// Decodes a `stik` value.
    #[must_use]
    pub const fn from_stik(value: u8) -> Self {
        match value {
            0 => Self::HomeVideo,
            1 => Self::Music,
            2 => Self::Audiobook,
            6 => Self::MusicVideo,
            9 => Self::Movie,
            10 => Self::TvShow,
            11 => Self::Booklet,
            14 => Self::Ringtone,
            21 => Self::Podcast,
            23 => Self::ITunesU,
            other => Self::Unknown(other),
        }
    }

    /// Returns the `stik` value this kind is stored as.
    #[must_use]
    pub const fn stik(self) -> u8 {
        match self {
            Self::HomeVideo => 0,
            Self::Music => 1,
            Self::Audiobook => 2,
            Self::MusicVideo => 6,
            Self::Movie => 9,
            Self::TvShow => 10,
            Self::Booklet => 11,
            Self::Ringtone => 14,
            Self::Podcast => 21,
            Self::ITunesU => 23,
            Self::Unknown(value) => value,
        }
    }
}

/// The resolution class from the `hdvd` tag. Display only — the real resolution comes from
/// the video track.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ResolutionClass {
    /// `hdvd` 0: below 720 lines.
    Sd,
    /// `hdvd` 1: 720p.
    Hd720,
    /// `hdvd` 2: 1080p.
    Hd1080,
    /// `hdvd` 3: 2160p and up.
    Uhd,
    /// Any other value, kept as found.
    Unknown(u8),
}

impl ResolutionClass {
    /// Decodes an `hdvd` value.
    #[must_use]
    pub const fn from_hdvd(value: u8) -> Self {
        match value {
            0 => Self::Sd,
            1 => Self::Hd720,
            2 => Self::Hd1080,
            3 => Self::Uhd,
            other => Self::Unknown(other),
        }
    }
}

/// The content advisory from the `rtng` tag.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Advisory {
    /// `rtng` 0: no advisory.
    None,
    /// `rtng` 1 or 4: explicit content (ViDL: age limit 18).
    Explicit,
    /// `rtng` 2: clean version.
    Clean,
    /// Any other value, kept as found.
    Unknown(u8),
}

impl Advisory {
    /// Decodes an `rtng` value.
    #[must_use]
    pub const fn from_rtng(value: u8) -> Self {
        match value {
            0 => Self::None,
            1 | 4 => Self::Explicit,
            2 => Self::Clean,
            other => Self::Unknown(other),
        }
    }
}

/// A "number of total" pair, as used by the track (`trkn`) and disc (`disk`) tags.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NumberOfTotal {
    /// The number of this track or disc, starting at 1.
    pub number: u32,
    /// The total count, when given.
    pub total: Option<u32>,
}

/// The image format of embedded cover art.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ImageFormat {
    /// JPEG (`data` type 13).
    Jpeg,
    /// PNG (`data` type 14).
    Png,
    /// BMP (`data` type 27).
    Bmp,
}

impl ImageFormat {
    /// Returns the MIME type used when serving the image.
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Bmp => "image/bmp",
        }
    }
}

/// The location of an embedded cover image inside the media file.
///
/// The bytes are not kept in memory; the artwork endpoint reads them from the file on demand.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ArtworkRef {
    /// The image format.
    pub format: ImageFormat,
    /// Byte offset of the image data from the start of the file.
    pub offset: u64,
    /// Length of the image data in bytes.
    pub length: u64,
}

/// A job in the credits of a film or episode, as listed in the `iTunMOVI` tag.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Job {
    /// An actor (`cast`).
    Cast,
    /// A director (`directors`).
    Director,
    /// A co-director (`codirectors`).
    Codirector,
    /// A producer (`producers`).
    Producer,
    /// A screenwriter (`screenwriters`).
    Screenwriter,
}

/// A person in the credits of a film or episode (`iTunMOVI`).
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Person {
    /// The job.
    pub job: Job,
    /// The person's name.
    pub name: String,
    /// The character played, when the tag gives one (actors only).
    pub character: Option<String>,
}

/// A credit of a music recording, from the `involvedpeople` and `performer` tags.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Credit {
    /// The role or instrument (`Producer`, `piano`), when given.
    pub role: Option<String>,
    /// The person's or group's name.
    pub name: String,
}

/// Names of ViDL's freeform (`----`) tags.
pub mod freeform {
    /// The video's web address.
    pub const VIDEO_URL: &str = "VIDEO_URL";
    /// The channel's web address.
    pub const CHANNEL_URL: &str = "CHANNEL_URL";
    /// The channel's ID.
    pub const CHANNEL_ID: &str = "CHANNEL_ID";
    /// The upload time as an ISO 8601 timestamp.
    pub const UPLOAD_TIMESTAMP: &str = "UPLOAD_TIMESTAMP";
    /// How the episode number was counted.
    pub const EPISODE_ORDER: &str = "EPISODE_ORDER";
}

/// All embedded metadata QuickAV reads from a file. Every field is optional.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Default, Debug)]
pub struct Metadata {
    /// Title (`©nam`).
    pub title: Option<String>,
    /// Sort title (`sonm`).
    pub sort_title: Option<String>,
    /// Artist (`©ART`; ViDL: the channel).
    pub artist: Option<String>,
    /// Sort artist (`soar`).
    pub sort_artist: Option<String>,
    /// Album artist (`aART`; ViDL: the channel).
    pub album_artist: Option<String>,
    /// Album (`©alb`; ViDL: the channel).
    pub album: Option<String>,
    /// Sort album (`soal`).
    pub sort_album: Option<String>,
    /// Composer (`©wrt`).
    pub composer: Option<String>,
    /// Show name (`tvsh`).
    pub show: Option<String>,
    /// Sort show name (`sosn`).
    pub sort_show: Option<String>,
    /// Season number (`tvsn`), as the whole number (not ffmpeg's one-byte form).
    pub season: Option<u32>,
    /// Episode number (`tves`), as the whole number.
    pub episode: Option<u32>,
    /// Episode ID (`tven`; ViDL: the video ID).
    pub episode_id: Option<String>,
    /// Network (`tvnn`; ViDL: the extractor).
    pub network: Option<String>,
    /// Media kind (`stik`).
    pub kind: Option<MediaKind>,
    /// Resolution class (`hdvd`).
    pub resolution_class: Option<ResolutionClass>,
    /// Release date as written (`©day`; ViDL: `YYYY-MM-DD`).
    pub date: Option<String>,
    /// Genre (`©gen`, or the ID3 genre number in `gnre` mapped to its name).
    pub genre: Option<String>,
    /// Short description (`desc`; ViDL: cut to 255 characters).
    pub description: Option<String>,
    /// Long description (`ldes`).
    pub long_description: Option<String>,
    /// Show description (`sdes`; ViDL: the channel description).
    pub show_description: Option<String>,
    /// Keywords (`keyw`; ViDL: hashtags).
    pub keywords: Option<String>,
    /// Content advisory (`rtng`).
    pub advisory: Option<Advisory>,
    /// Grouping (`©grp`; ViDL: playlist or channel tab such as Shorts or Live).
    pub grouping: Option<String>,
    /// Comment (`©cmt`).
    pub comment: Option<String>,
    /// Copyright (`cprt`).
    pub copyright: Option<String>,
    /// Track number (`trkn`).
    pub track_number: Option<NumberOfTotal>,
    /// Disc number (`disk`).
    pub disc_number: Option<NumberOfTotal>,
    /// Embedded cover images (`covr`), in file order.
    pub artwork: Vec<ArtworkRef>,
    /// Freeform tags (`----`), keyed by their name (the `mean` namespace is not part of the
    /// key; for duplicate names the last one wins). A tag with several values has them
    /// joined by newlines. See [`freeform`] for ViDL's names.
    pub freeform: BTreeMap<String, String>,
    /// Work (`©wrk`), for classical music.
    pub work: Option<String>,
    /// Movement name (`©mvn`).
    pub movement: Option<String>,
    /// Movement number and count (`©mvi`, `©mvc`).
    pub movement_number: Option<NumberOfTotal>,
    /// Whether players show work and movement instead of the title (`shwm`).
    #[serde(default)]
    pub show_movement: bool,
    /// Content rating, such as `PG-13` or `TV-MA` (the second field of `iTunEXTC`).
    pub rating: Option<String>,
    /// Cast and crew from the `iTunMOVI` property list, in the tag's order (cast first).
    #[serde(default)]
    pub people: Vec<Person>,
    /// Music credits from the `involvedpeople` tag, then the `performer` tag.
    #[serde(default)]
    pub credits: Vec<Credit>,
}

impl Metadata {
    /// Whether the file was written by ViDL: it carries ViDL's `VIDEO_URL` or `CHANNEL_ID`
    /// freeform tag.
    #[must_use]
    pub fn is_vidl(&self) -> bool {
        self.freeform.contains_key(freeform::VIDEO_URL)
            || self.freeform.contains_key(freeform::CHANNEL_ID)
    }

    /// Returns the release date for sorting: [`date`](Self::date) reduced to `YYYY`,
    /// `YYYY-MM` or `YYYY-MM-DD` (as much as it gives, ignoring any time), or `None` when it
    /// does not start with a year. Such strings sort in date order.
    #[must_use]
    pub fn release_date(&self) -> Option<String> {
        let date = self.date.as_deref()?.trim();
        let digits = |part: &str, len: usize| {
            (part.len() == len && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.to_owned())
        };
        let mut out = digits(date.get(..4)?, 4)?;
        for start in [5, 8] {
            let separator = date.get(start - 1..start);
            match (
                separator,
                date.get(start..start + 2).and_then(|part| digits(part, 2)),
            ) {
                (Some("-"), Some(part)) if part != "00" => {
                    out.push('-');
                    out.push_str(&part);
                }
                _ => break,
            }
        }
        Some(out)
    }

    /// Returns the year: the first four characters of [`date`](Self::date), when they are
    /// digits.
    #[must_use]
    pub fn year(&self) -> Option<u16> {
        let date = self.date.as_deref()?;
        let year = date.get(..4)?;
        year.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| year.parse().ok())
            .flatten()
    }
}

/// Unit tests for the metadata value types.
#[cfg(test)]
mod tests {
    use super::{Advisory, MediaKind, Metadata, ResolutionClass, freeform};

    /// Release dates are normalised to as much of `YYYY-MM-DD` as the tag gives.
    #[test]
    fn release_dates() {
        let date = |text: &str| {
            Metadata {
                date: Some(text.to_owned()),
                ..Metadata::default()
            }
            .release_date()
        };
        assert_eq!(date("2019-12-24T08:00:00Z").as_deref(), Some("2019-12-24"));
        assert_eq!(date("2019-12-24").as_deref(), Some("2019-12-24"));
        assert_eq!(date("2019-12").as_deref(), Some("2019-12"));
        assert_eq!(date("2019").as_deref(), Some("2019"));
        assert_eq!(date(" 2019-1-5").as_deref(), Some("2019"));
        assert_eq!(date("2019-00-00").as_deref(), Some("2019"));
        assert_eq!(date("20191224").as_deref(), Some("2019"));
        assert_eq!(date("May 2019"), None);
        assert_eq!(date(""), None);
        assert_eq!(Metadata::default().release_date(), None);
    }

    /// Metadata stored by earlier versions (without the newer fields) still loads; the
    /// new fields are empty.
    #[test]
    fn older_json_loads() {
        let mut value = serde_json::to_value(Metadata::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        for key in [
            "work",
            "movement",
            "movement_number",
            "show_movement",
            "rating",
            "people",
            "credits",
        ] {
            assert!(object.remove(key).is_some(), "{key}");
        }
        let metadata: Metadata = serde_json::from_value(value).unwrap();
        assert_eq!(metadata, Metadata::default());
    }

    /// Every known `stik` value round-trips; unknown values are kept.
    #[test]
    fn stik_round_trips() {
        for value in 0..=u8::MAX {
            assert_eq!(MediaKind::from_stik(value).stik(), value);
        }
        assert_eq!(MediaKind::from_stik(10), MediaKind::TvShow);
        assert_eq!(MediaKind::from_stik(5), MediaKind::Unknown(5));
    }

    /// `hdvd` and `rtng` decode their documented values.
    #[test]
    fn hdvd_and_rtng_decode() {
        assert_eq!(ResolutionClass::from_hdvd(3), ResolutionClass::Uhd);
        assert_eq!(ResolutionClass::from_hdvd(9), ResolutionClass::Unknown(9));
        assert_eq!(Advisory::from_rtng(4), Advisory::Explicit);
        assert_eq!(Advisory::from_rtng(2), Advisory::Clean);
        assert_eq!(Advisory::from_rtng(0), Advisory::None);
    }

    /// A file is ViDL's when either identifying freeform tag is present.
    #[test]
    fn vidl_detection() {
        let mut metadata = Metadata::default();
        assert!(!metadata.is_vidl());
        metadata
            .freeform
            .insert(freeform::CHANNEL_ID.to_owned(), "UC123".to_owned());
        assert!(metadata.is_vidl());
    }

    /// The year comes from a leading four-digit date prefix only.
    #[test]
    fn year_from_date() {
        let with_date = |date: &str| Metadata {
            date: Some(date.to_owned()),
            ..Metadata::default()
        };
        assert_eq!(with_date("2024-05-01").year(), Some(2024));
        assert_eq!(with_date("1999").year(), Some(1999));
        assert_eq!(with_date("May 2024").year(), None);
        assert_eq!(with_date("20").year(), None);
        assert_eq!(Metadata::default().year(), None);
    }
}
