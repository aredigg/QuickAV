//! Tracks: the properties every track shares, plus its type-specific details.

use std::time::Duration;

use crate::{AudioTrack, CodecString, Language, SubtitleTrack, VideoTrack};

/// The type-specific part of a [`Track`].
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub enum TrackKind {
    /// A video track.
    Video(VideoTrack),
    /// An audio track.
    Audio(AudioTrack),
    /// A subtitle track.
    Subtitle(SubtitleTrack),
}

/// One track of a media file.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct Track {
    /// The track ID from the `tkhd` box; unique within the file.
    pub id: u32,
    /// The track language, when one is set.
    pub language: Option<Language>,
    /// A human-readable track name (from the `udta`/`name` box or a non-default `hdlr` name).
    pub title: Option<String>,
    /// Whether the track is enabled (`tkhd` flag); disabled tracks are alternatives.
    pub enabled: bool,
    /// The alternate group (`tkhd`); tracks in the same non-zero group are alternatives.
    pub alternate_group: u16,
    /// The track duration, when known.
    pub duration: Option<Duration>,
    /// Type-specific details.
    pub kind: TrackKind,
}

impl Track {
    /// Returns the codec string of the track, whatever its type.
    #[must_use]
    pub fn codec_string(&self) -> CodecString {
        match &self.kind {
            TrackKind::Video(video) => video.codec_string(),
            TrackKind::Audio(audio) => audio.codec_string(),
            TrackKind::Subtitle(subtitle) => subtitle.codec_string(),
        }
    }

    /// Returns the video details, when this is a video track.
    #[must_use]
    pub const fn as_video(&self) -> Option<&VideoTrack> {
        match &self.kind {
            TrackKind::Video(video) => Some(video),
            _ => None,
        }
    }

    /// Returns the audio details, when this is an audio track.
    #[must_use]
    pub const fn as_audio(&self) -> Option<&AudioTrack> {
        match &self.kind {
            TrackKind::Audio(audio) => Some(audio),
            _ => None,
        }
    }

    /// Returns the subtitle details, when this is a subtitle track.
    #[must_use]
    pub const fn as_subtitle(&self) -> Option<&SubtitleTrack> {
        match &self.kind {
            TrackKind::Subtitle(subtitle) => Some(subtitle),
            _ => None,
        }
    }
}
