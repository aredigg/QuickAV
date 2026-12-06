//! What a client can play, and whether a file is playable for it (decision Q-CAP-1).
//!
//! The protocol is two-step: the server publishes the distinct codec strings found in the
//! library; the client asks its own platform about each exact string (on Apple platforms
//! `AVURLAsset.isPlayableExtendedMIMEType`) and registers the set it can decode plus its
//! display limits. Matching is then exact set membership, not a guess from codec families.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{MediaInfo, Track, TrackKind, VideoTrack};

/// The largest picture a client can show (or decode), and its highest frame rate.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoLimits {
    /// Maximum width in pixels.
    pub max_width: u32,
    /// Maximum height in pixels.
    pub max_height: u32,
    /// Maximum frames per second, when the client has a limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_frame_rate: Option<f64>,
}

/// What a client announced it can play.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientCapabilities {
    /// Codec strings (RFC 6381) the client's platform reported as decodable — for video,
    /// audio and subtitles alike. Dolby Vision strings (`dvh1.08.06`) are included when the
    /// client decodes Dolby Vision.
    pub codecs: BTreeSet<String>,
    /// Picture size and frame-rate limits; `None` means no limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_limits: Option<VideoLimits>,
}

/// Why a file or track is not playable.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "camelCase")]
pub enum Unplayable {
    /// The client cannot decode this codec.
    #[serde(rename_all = "camelCase")]
    Codec {
        /// The codec string.
        codec: String,
    },
    /// The picture is larger than the client's limit.
    #[serde(rename_all = "camelCase")]
    Resolution {
        /// The picture width.
        width: u32,
        /// The picture height.
        height: u32,
    },
    /// The frame rate is higher than the client's limit.
    #[serde(rename_all = "camelCase")]
    FrameRate {
        /// Frames per second.
        fps: f64,
    },
}

/// The playability of one track.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackPlayability {
    /// The track ID.
    pub track_id: u32,
    /// Whether the client can play the track.
    pub playable: bool,
    /// Whether it plays as Dolby Vision (`false`: base layer only, or no Dolby Vision).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dolby_vision: bool,
    /// Why not, when not playable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<Unplayable>,
}

/// The playability of a whole file for one client.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playability {
    /// Whether the file can be played: at least one playable video track (when it has
    /// video) and at least one playable audio track (when it has audio). Subtitles never
    /// block playback.
    pub playable: bool,
    /// Per-track details, in track order.
    pub tracks: Vec<TrackPlayability>,
}

impl ClientCapabilities {
    /// Whether the client decodes this codec string.
    #[must_use]
    pub fn decodes(&self, codec: &str) -> bool {
        self.codecs.contains(codec)
    }

    /// Evaluates one video track: Dolby Vision is preferred when decodable; otherwise the
    /// base layer must be decodable — and, for Dolby Vision, backward compatible.
    fn video(&self, video: &VideoTrack, reasons: &mut Vec<Unplayable>) -> (bool, bool) {
        let base = video.codec_string();
        let dolby_vision = video
            .dolby_vision_codec_string()
            .filter(|dv| self.decodes(dv.as_str()));
        let base_usable = video
            .dolby_vision
            .is_none_or(|config| config.base_layer_range().is_some());
        let decodable = dolby_vision.is_some() || (base_usable && self.decodes(base.as_str()));
        if !decodable {
            let codec = video
                .dolby_vision_codec_string()
                .filter(|_| !base_usable)
                .unwrap_or(base);
            reasons.push(Unplayable::Codec {
                codec: codec.as_str().to_owned(),
            });
        }
        let mut fits = true;
        if let Some(limits) = self.video_limits {
            if video.width > limits.max_width || video.height > limits.max_height {
                reasons.push(Unplayable::Resolution {
                    width: video.width,
                    height: video.height,
                });
                fits = false;
            }
            if let (Some(max), Some(rate)) = (limits.max_frame_rate, video.frame_rate)
                && rate.fps() > max + 0.01
            {
                reasons.push(Unplayable::FrameRate { fps: rate.fps() });
                fits = false;
            }
        }
        (decodable && fits, dolby_vision.is_some())
    }

    /// Evaluates one track.
    #[must_use]
    pub fn track(&self, track: &Track) -> TrackPlayability {
        let mut reasons = Vec::new();
        let (playable, dolby_vision) = match &track.kind {
            TrackKind::Video(video) => self.video(video, &mut reasons),
            TrackKind::Audio(_) | TrackKind::Subtitle(_) => {
                let codec = track.codec_string();
                let decodable = self.decodes(codec.as_str());
                if !decodable {
                    reasons.push(Unplayable::Codec {
                        codec: codec.as_str().to_owned(),
                    });
                }
                (decodable, false)
            }
        };
        TrackPlayability {
            track_id: track.id,
            playable,
            dolby_vision,
            reasons,
        }
    }

    /// Evaluates a whole file.
    #[must_use]
    pub fn evaluate(&self, info: &MediaInfo) -> Playability {
        let tracks: Vec<TrackPlayability> =
            info.tracks.iter().map(|track| self.track(track)).collect();
        let kind_ok = |wanted: fn(&Track) -> bool| {
            let mut of_kind = info
                .tracks
                .iter()
                .zip(&tracks)
                .filter(|(track, _)| wanted(track))
                .peekable();
            of_kind.peek().is_none() || of_kind.any(|(_, result)| result.playable)
        };
        let playable = !info.tracks.is_empty()
            && kind_ok(|track| track.as_video().is_some())
            && kind_ok(|track| track.as_audio().is_some());
        Playability { playable, tracks }
    }
}

/// Returns every codec string a client might need to check for a file: each track's codec
/// string, plus the Dolby Vision string of Dolby Vision tracks.
#[must_use]
pub fn codec_strings(info: &MediaInfo) -> BTreeSet<String> {
    let mut codecs = BTreeSet::new();
    for track in &info.tracks {
        codecs.insert(track.codec_string().as_str().to_owned());
        if let Some(dv) = track
            .as_video()
            .and_then(VideoTrack::dolby_vision_codec_string)
        {
            codecs.insert(dv.as_str().to_owned());
        }
    }
    codecs
}

/// Table-driven tests of the playability rules.
#[cfg(test)]
mod tests {
    use super::{ClientCapabilities, Unplayable, VideoLimits, codec_strings};
    use crate::{
        AudioCodec, AudioTrack, Chroma, DolbyVisionConfig, FourCc, FrameRate, HevcConfig,
        MediaInfo, SubtitleFormat, SubtitleTrack, Track, TrackKind, VideoCodec, VideoTrack,
    };

    /// An 8K HEVC Main 10 track at 60 fps, optionally with Dolby Vision of the given
    /// base-layer compatibility.
    fn hevc_8k(dolby_vision: Option<u8>) -> Track {
        Track {
            id: 1,
            language: None,
            title: None,
            enabled: true,
            alternate_group: 0,
            duration: None,
            kind: TrackKind::Video(VideoTrack {
                entry: FourCc::new(*b"hvc1"),
                codec: VideoCodec::Hevc(HevcConfig {
                    profile_space: 0,
                    high_tier: false,
                    profile_idc: 2,
                    compatibility_flags: 0x2000_0000,
                    constraint_flags: [0xB0, 0, 0, 0, 0, 0],
                    level_idc: 183,
                    chroma: Some(Chroma::Yuv420),
                    bit_depth: 10,
                }),
                dolby_vision: dolby_vision.map(|compatibility| DolbyVisionConfig {
                    profile: if compatibility == 0 { 5 } else { 8 },
                    level: 9,
                    rpu_present: true,
                    el_present: false,
                    bl_present: true,
                    bl_compatibility_id: compatibility,
                }),
                width: 7680,
                height: 4320,
                pixel_aspect: None,
                frame_rate: FrameRate::new(60, 1),
                color: None,
                mastering_display: None,
                content_light: None,
                average_bitrate: None,
            }),
        }
    }

    /// An audio track with the given codec and ID.
    fn audio(id: u32, codec: AudioCodec) -> Track {
        Track {
            id,
            language: None,
            title: None,
            enabled: id == 2,
            alternate_group: 1,
            duration: None,
            kind: TrackKind::Audio(AudioTrack {
                entry: FourCc::new(*b"mp4a"),
                codec,
                channels: Some(2),
                sample_rate: Some(48_000),
                bit_depth: None,
                average_bitrate: None,
            }),
        }
    }

    /// A `tx3g` subtitle track.
    fn subtitle() -> Track {
        Track {
            id: 9,
            language: None,
            title: None,
            enabled: false,
            alternate_group: 2,
            duration: None,
            kind: TrackKind::Subtitle(SubtitleTrack {
                entry: FourCc::new(*b"tx3g"),
                format: SubtitleFormat::Tx3g,
                forced: false,
            }),
        }
    }

    /// Capabilities from a list of codec strings and optional limits.
    fn caps(codecs: &[&str], limits: Option<(u32, u32, f64)>) -> ClientCapabilities {
        ClientCapabilities {
            codecs: codecs.iter().map(|codec| (*codec).to_owned()).collect(),
            video_limits: limits.map(|(max_width, max_height, fps)| VideoLimits {
                max_width,
                max_height,
                max_frame_rate: Some(fps),
            }),
        }
    }

    /// A file from its tracks.
    fn file(tracks: Vec<Track>) -> MediaInfo {
        MediaInfo {
            tracks,
            ..MediaInfo::default()
        }
    }

    /// Codec support, limits, alternatives and subtitle independence.
    #[test]
    fn playability_table() {
        let hevc = "hvc1.2.4.L183.B0";
        let movie = file(vec![
            hevc_8k(None),
            audio(2, AudioCodec::Eac3 { atmos: true }),
            audio(3, AudioCodec::Aac { object_type: 2 }),
            subtitle(),
        ]);

        let everything = caps(&[hevc, "ec-3", "mp4a.40.2"], None);
        assert!(everything.evaluate(&movie).playable);

        // One playable audio alternative is enough; subtitles never block.
        let aac_only = caps(&[hevc, "mp4a.40.2"], None);
        let result = aac_only.evaluate(&movie);
        assert!(result.playable);
        assert!(!result.tracks[1].playable);
        assert_eq!(
            result.tracks[1].reasons,
            [Unplayable::Codec {
                codec: "ec-3".into()
            }]
        );
        assert!(!result.tracks[3].playable);

        // No audio codec at all.
        assert!(!caps(&[hevc], None).evaluate(&movie).playable);

        // A 4K, 60 fps client: the 8K picture is too large.
        let uhd = caps(&[hevc, "mp4a.40.2"], Some((3840, 2160, 60.0)));
        let result = uhd.evaluate(&movie);
        assert!(!result.playable);
        assert_eq!(
            result.tracks[0].reasons,
            [Unplayable::Resolution {
                width: 7680,
                height: 4320
            }]
        );

        // A 30 fps limit.
        let slow = caps(&[hevc, "mp4a.40.2"], Some((7680, 4320, 30.0)));
        assert_eq!(
            slow.evaluate(&movie).tracks[0].reasons,
            [Unplayable::FrameRate { fps: 60.0 }]
        );

        // Audio-only files only need audio; empty files are never playable.
        assert!(
            caps(&["mp4a.40.2"], None)
                .evaluate(&file(vec![audio(2, AudioCodec::Aac { object_type: 2 })]))
                .playable
        );
        assert!(!everything.evaluate(&file(vec![])).playable);
    }

    /// Dolby Vision: preferred when decodable, otherwise the compatible base layer plays;
    /// profile 5 (no compatible base layer) needs Dolby Vision.
    #[test]
    fn dolby_vision_rules() {
        let hevc = "hvc1.2.4.L183.B0";
        let profile8 = file(vec![hevc_8k(Some(1))]);
        let with_dv = caps(&[hevc, "dvh1.08.09"], None).evaluate(&profile8);
        assert!(with_dv.playable && with_dv.tracks[0].dolby_vision);
        let base_only = caps(&[hevc], None).evaluate(&profile8);
        assert!(base_only.playable && !base_only.tracks[0].dolby_vision);

        let profile5 = file(vec![hevc_8k(Some(0))]);
        let result = caps(&[hevc], None).evaluate(&profile5);
        assert!(!result.playable);
        assert_eq!(
            result.tracks[0].reasons,
            [Unplayable::Codec {
                codec: "dvh1.05.09".into()
            }]
        );
        assert!(caps(&["dvh1.05.09"], None).evaluate(&profile5).playable);
    }

    /// The codec list includes Dolby Vision strings next to the base strings.
    #[test]
    fn codec_list() {
        let codecs = codec_strings(&file(vec![
            hevc_8k(Some(1)),
            audio(2, AudioCodec::Ac3),
            subtitle(),
        ]));
        let codecs: Vec<_> = codecs.iter().map(String::as_str).collect();
        assert_eq!(codecs, ["ac-3", "dvh1.08.09", "hvc1.2.4.L183.B0", "tx3g"]);
    }

    /// The JSON form uses camelCase and tagged reasons.
    #[test]
    fn json_shape() {
        let json = serde_json::to_string(&Unplayable::Resolution {
            width: 1,
            height: 2,
        })
        .unwrap();
        assert_eq!(json, r#"{"reason":"resolution","width":1,"height":2}"#);
        let parsed: ClientCapabilities = serde_json::from_str(
            r#"{"codecs":["avc1.640028"],"videoLimits":{"maxWidth":3840,"maxHeight":2160}}"#,
        )
        .unwrap();
        assert!(parsed.decodes("avc1.640028"));
        assert_eq!(parsed.video_limits.unwrap().max_frame_rate, None);
    }
}
