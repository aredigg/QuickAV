//! The metadata-driven library categories (decision Q-LIB-7).

use crate::{MediaInfo, MediaKind};

/// The top-level library categories shown by every client.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug,
)]
pub enum Category {
    /// Movies (`stik` 9): a flat grid, straight to the item.
    Movies,
    /// TV shows (`stik` 10 with a season): Show → Season → Episode.
    Shows,
    /// ViDL downloads (YouTube channels): Channel → episodes, optionally split by grouping.
    Channels,
    /// Everything else that is video — home videos, shows without a season, untagged
    /// files: a flat grid, straight to the item.
    Standalone,
    /// Audio-only files, music (`stik` 1) and music videos (`stik` 6): Album → Track.
    Music,
}

impl Category {
    /// All categories, in the order clients show them.
    pub const ALL: [Self; 5] = [
        Self::Movies,
        Self::Shows,
        Self::Channels,
        Self::Standalone,
        Self::Music,
    ];

    /// Returns the display name of the category.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Movies => "Movies",
            Self::Shows => "Shows",
            Self::Channels => "Channels",
            Self::Standalone => "Standalone",
            Self::Music => "Music",
        }
    }

    /// Returns the stable lower-case identifier used in the API and the database.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Movies => "movies",
            Self::Shows => "shows",
            Self::Channels => "channels",
            Self::Standalone => "standalone",
            Self::Music => "music",
        }
    }

    /// Parses an identifier produced by [`id`](Self::id).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|category| category.id() == id)
    }

    /// Decides the category of a file. The rules are checked top to bottom; the first match
    /// wins:
    ///
    /// 1. **Music** — no video track but audio, or `stik` 1 (Music) or 6 (Music Video).
    /// 2. **Channels** — ViDL's freeform tags are present.
    /// 3. **Shows** — `stik` 10 (TV Show) and a season number.
    /// 4. **Movies** — `stik` 9.
    /// 5. **Standalone** — any other file with video.
    ///
    /// Returns `None` for a file with neither video nor audio.
    #[must_use]
    pub fn classify(info: &MediaInfo) -> Option<Self> {
        let metadata = &info.metadata;
        let has_video = info.has_video();
        let category = match metadata.kind {
            _ if !has_video && !info.has_audio() => return None,
            Some(MediaKind::Music | MediaKind::MusicVideo) => Self::Music,
            _ if !has_video => Self::Music,
            _ if metadata.is_vidl() => Self::Channels,
            Some(MediaKind::TvShow) if metadata.season.is_some() => Self::Shows,
            Some(MediaKind::Movie) => Self::Movies,
            _ => Self::Standalone,
        };
        Some(category)
    }
}

/// Table-driven tests for [`Category::classify`].
#[cfg(test)]
mod tests {
    use super::Category;
    use crate::metadata::freeform;
    use crate::{
        AudioCodec, AudioTrack, AvcConfig, FourCc, MediaInfo, MediaKind, Metadata, Track,
        TrackKind, VideoCodec, VideoTrack,
    };

    /// A minimal enabled video track.
    fn video() -> Track {
        Track {
            id: 1,
            language: None,
            title: None,
            enabled: true,
            alternate_group: 0,
            duration: None,
            kind: TrackKind::Video(VideoTrack {
                entry: FourCc::new(*b"avc1"),
                codec: VideoCodec::Avc(AvcConfig {
                    profile: 100,
                    constraints: 0,
                    level: 40,
                    bit_depth: None,
                    chroma: None,
                }),
                dolby_vision: None,
                width: 1920,
                height: 1080,
                pixel_aspect: None,
                frame_rate: None,
                color: None,
                mastering_display: None,
                content_light: None,
                average_bitrate: None,
            }),
        }
    }

    /// A minimal enabled AAC track.
    fn audio() -> Track {
        Track {
            id: 2,
            language: None,
            title: None,
            enabled: true,
            alternate_group: 0,
            duration: None,
            kind: TrackKind::Audio(AudioTrack {
                entry: FourCc::new(*b"mp4a"),
                codec: AudioCodec::Aac { object_type: 2 },
                channels: Some(2),
                sample_rate: Some(48_000),
                bit_depth: None,
                average_bitrate: None,
            }),
        }
    }

    /// Builds a file description from its tracks and a few metadata fields.
    fn info(tracks: Vec<Track>, stik: Option<u8>, season: Option<u32>, vidl: bool) -> MediaInfo {
        let mut metadata = Metadata {
            kind: stik.map(MediaKind::from_stik),
            season,
            ..Metadata::default()
        };
        if vidl {
            metadata
                .freeform
                .insert(freeform::VIDEO_URL.to_owned(), "https://…".to_owned());
        }
        MediaInfo {
            tracks,
            metadata,
            ..MediaInfo::default()
        }
    }

    /// Every rule of the decided category table, including precedence between rules.
    #[test]
    fn classification_table() {
        use Category::{Channels, Movies, Music, Shows, Standalone};
        let av = || vec![video(), audio()];
        let cases: Vec<(&str, MediaInfo, Option<Category>)> = vec![
            ("no tracks", info(vec![], Some(9), None, false), None),
            (
                "audio only, untagged",
                info(vec![audio()], None, None, false),
                Some(Music),
            ),
            (
                "audio only, tagged movie",
                info(vec![audio()], Some(9), None, false),
                Some(Music),
            ),
            (
                "audio only ViDL",
                info(vec![audio()], Some(10), Some(1), true),
                Some(Music),
            ),
            (
                "stik 1 with video",
                info(av(), Some(1), None, false),
                Some(Music),
            ),
            ("music video", info(av(), Some(6), None, false), Some(Music)),
            (
                "ViDL tv show",
                info(av(), Some(10), Some(1), true),
                Some(Channels),
            ),
            (
                "ViDL untagged kind",
                info(av(), None, None, true),
                Some(Channels),
            ),
            (
                "tv show with season",
                info(av(), Some(10), Some(2), false),
                Some(Shows),
            ),
            (
                "tv show season 1",
                info(av(), Some(10), Some(1), false),
                Some(Shows),
            ),
            (
                "tv show no season",
                info(av(), Some(10), None, false),
                Some(Standalone),
            ),
            ("movie", info(av(), Some(9), None, false), Some(Movies)),
            (
                "home video",
                info(av(), Some(0), None, false),
                Some(Standalone),
            ),
            (
                "untagged video",
                info(av(), None, None, false),
                Some(Standalone),
            ),
            (
                "video without audio",
                info(vec![video()], Some(9), None, false),
                Some(Movies),
            ),
            (
                "podcast video",
                info(av(), Some(21), None, false),
                Some(Standalone),
            ),
        ];
        for (name, file, expected) in cases {
            assert_eq!(file.category(), expected, "case: {name}");
        }
    }

    /// Identifiers round-trip and are unique.
    #[test]
    fn ids_round_trip() {
        for category in Category::ALL {
            assert_eq!(Category::from_id(category.id()), Some(category));
        }
        assert_eq!(Category::from_id("tv"), None);
    }
}
