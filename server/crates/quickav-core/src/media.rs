//! The complete description of one media file.

use std::time::Duration;

use crate::{AudioTrack, Category, Chapter, FourCc, Metadata, SubtitleTrack, Track, VideoTrack};

/// Everything the probe learned about one MP4 file: tracks, metadata and chapters.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug, Default)]
pub struct MediaInfo {
    /// The `ftyp` major brand (`isom`, `mp42`, `M4V `, `M4A `, …), when present.
    pub major_brand: Option<FourCc>,
    /// The presentation duration, when known.
    pub duration: Option<Duration>,
    /// Whether the file is fragmented (has an `mvex` box).
    pub fragmented: bool,
    /// All video, audio and subtitle tracks, in file order. Other track types (chapter
    /// text, timecode, hint) are not listed.
    pub tracks: Vec<Track>,
    /// Embedded metadata.
    pub metadata: Metadata,
    /// Chapter markers, sorted by start time.
    pub chapters: Vec<Chapter>,
}

impl MediaInfo {
    /// Iterates over the video tracks.
    pub fn video_tracks(&self) -> impl Iterator<Item = &VideoTrack> {
        self.tracks.iter().filter_map(Track::as_video)
    }

    /// Iterates over the audio tracks.
    pub fn audio_tracks(&self) -> impl Iterator<Item = &AudioTrack> {
        self.tracks.iter().filter_map(Track::as_audio)
    }

    /// Iterates over the subtitle tracks.
    pub fn subtitle_tracks(&self) -> impl Iterator<Item = &SubtitleTrack> {
        self.tracks.iter().filter_map(Track::as_subtitle)
    }

    /// Whether the file has at least one video track.
    #[must_use]
    pub fn has_video(&self) -> bool {
        self.video_tracks().next().is_some()
    }

    /// Whether the file has at least one audio track.
    #[must_use]
    pub fn has_audio(&self) -> bool {
        self.audio_tracks().next().is_some()
    }

    /// Returns the library category of the file (see [`Category::classify`]).
    #[must_use]
    pub fn category(&self) -> Option<Category> {
        Category::classify(self)
    }
}
