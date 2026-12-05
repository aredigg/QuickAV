//! Audio tracks and their codecs.

use crate::{CodecString, FourCc};

/// The audio codec of a track, with what QuickShow needs from its configuration.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AudioCodec {
    /// MPEG-4 AAC; `object_type` is the Audio Object Type (2 LC, 5 HE-AAC, 29 HE-AACv2, 42
    /// xHE-AAC, …) from the `AudioSpecificConfig`.
    Aac {
        /// The MPEG-4 Audio Object Type.
        object_type: u8,
    },
    /// MPEG-1/2 Layer III in MP4; `object_type_indication` is the `esds` OTI (0x6B or 0x69).
    Mp3 {
        /// The `esds` object type indication.
        object_type_indication: u8,
    },
    /// Dolby Digital (AC-3).
    Ac3,
    /// Dolby Digital Plus (E-AC-3); `atmos` when the `dec3` box signals Joint Object Coding.
    Eac3 {
        /// Whether the stream carries Dolby Atmos (JOC).
        atmos: bool,
    },
    /// Dolby AC-4.
    Ac4,
    /// Apple Lossless.
    Alac,
    /// FLAC in MP4.
    Flac,
    /// Opus in MP4.
    Opus,
    /// A codec QuickShow does not interpret; the sample-entry code is kept for display.
    Other(FourCc),
}

impl AudioCodec {
    /// Returns the RFC 6381 codec string: `mp4a.40.<AOT>` for AAC, `mp4a.<OTI>` for MP3,
    /// `ac-3`, `ec-3`, `ac-4`, `alac`, `fLaC`, `Opus`, or the entry code for unknown codecs.
    #[must_use]
    pub fn codec_string(&self) -> CodecString {
        CodecString::new(match self {
            Self::Aac { object_type } => format!("mp4a.40.{object_type}"),
            Self::Mp3 {
                object_type_indication,
            } => format!("mp4a.{object_type_indication:02X}"),
            Self::Ac3 => "ac-3".to_owned(),
            Self::Eac3 { .. } => "ec-3".to_owned(),
            Self::Ac4 => "ac-4".to_owned(),
            Self::Alac => "alac".to_owned(),
            Self::Flac => "fLaC".to_owned(),
            Self::Opus => "Opus".to_owned(),
            Self::Other(code) => code.to_string(),
        })
    }

    /// Whether the stream is object-based immersive audio (Dolby Atmos in E-AC-3).
    #[must_use]
    pub const fn is_immersive(&self) -> bool {
        matches!(self, Self::Eac3 { atmos: true })
    }
}

/// Everything QuickShow knows about one audio track.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct AudioTrack {
    /// The sample-entry code (`mp4a`, `ac-3`, `ec-3`, `alac`, `fLaC`, `Opus`, …).
    pub entry: FourCc,
    /// The codec.
    pub codec: AudioCodec,
    /// Number of output channels, from the codec configuration when it states one,
    /// otherwise from the sample entry.
    pub channels: Option<u16>,
    /// Sample rate in Hz.
    pub sample_rate: Option<u32>,
    /// Bits per sample, for lossless codecs.
    pub bit_depth: Option<u8>,
    /// Average bitrate in bits per second (`btrt`/`esds`, or derived from size and duration).
    pub average_bitrate: Option<u32>,
}

impl AudioTrack {
    /// Returns the codec string of the track (see [`AudioCodec::codec_string`]).
    #[must_use]
    pub fn codec_string(&self) -> CodecString {
        self.codec.codec_string()
    }
}

/// Unit tests for [`AudioCodec`].
#[cfg(test)]
mod tests {
    use super::AudioCodec;
    use crate::FourCc;

    /// Every codec maps to its registered codec string.
    #[test]
    fn codec_strings() {
        let cases = [
            (AudioCodec::Aac { object_type: 2 }, "mp4a.40.2"),
            (AudioCodec::Aac { object_type: 42 }, "mp4a.40.42"),
            (
                AudioCodec::Mp3 {
                    object_type_indication: 0x6B,
                },
                "mp4a.6B",
            ),
            (AudioCodec::Ac3, "ac-3"),
            (AudioCodec::Eac3 { atmos: true }, "ec-3"),
            (AudioCodec::Ac4, "ac-4"),
            (AudioCodec::Alac, "alac"),
            (AudioCodec::Flac, "fLaC"),
            (AudioCodec::Opus, "Opus"),
            (AudioCodec::Other(FourCc::new(*b"samr")), "samr"),
        ];
        for (codec, expected) in cases {
            assert_eq!(codec.codec_string().as_str(), expected);
        }
    }

    /// Only E-AC-3 with JOC counts as immersive.
    #[test]
    fn immersive_only_for_atmos() {
        assert!(AudioCodec::Eac3 { atmos: true }.is_immersive());
        assert!(!AudioCodec::Eac3 { atmos: false }.is_immersive());
        assert!(!AudioCodec::Ac3.is_immersive());
    }
}
