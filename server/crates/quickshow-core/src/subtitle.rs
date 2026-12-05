//! Subtitle tracks embedded in MP4 files.

use crate::{CodecString, FourCc};

/// The format of an embedded subtitle track.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SubtitleFormat {
    /// 3GPP timed text (`tx3g`, also called `mov_text`) — what ffmpeg and ViDL write.
    Tx3g,
    /// WebVTT in MP4 (`wvtt`).
    WebVtt,
    /// TTML / IMSC in MP4 (`stpp`).
    Ttml,
    /// A format QuickShow does not interpret; the sample-entry code is kept for display.
    Other(FourCc),
}

/// Everything QuickShow knows about one subtitle track.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct SubtitleTrack {
    /// The sample-entry code (`tx3g`, `wvtt`, `stpp`, …).
    pub entry: FourCc,
    /// The subtitle format.
    pub format: SubtitleFormat,
    /// Whether the track is marked as forced (only shows foreign-language passages).
    pub forced: bool,
}

impl SubtitleTrack {
    /// Returns the codec string: `tx3g`, `wvtt`, `stpp`, or the entry code.
    #[must_use]
    pub fn codec_string(&self) -> CodecString {
        CodecString::new(match self.format {
            SubtitleFormat::Tx3g => "tx3g".to_owned(),
            SubtitleFormat::WebVtt => "wvtt".to_owned(),
            SubtitleFormat::Ttml => "stpp".to_owned(),
            SubtitleFormat::Other(code) => code.to_string(),
        })
    }
}

/// Unit tests for [`SubtitleTrack`].
#[cfg(test)]
mod tests {
    use super::{SubtitleFormat, SubtitleTrack};
    use crate::FourCc;

    /// Each format has its codec string; unknown ones show the entry code.
    #[test]
    fn codec_strings() {
        let track = |entry: &[u8; 4], format| SubtitleTrack {
            entry: FourCc::new(*entry),
            format,
            forced: false,
        };
        assert_eq!(
            track(b"tx3g", SubtitleFormat::Tx3g).codec_string().as_str(),
            "tx3g"
        );
        assert_eq!(
            track(b"wvtt", SubtitleFormat::WebVtt)
                .codec_string()
                .as_str(),
            "wvtt"
        );
        assert_eq!(
            track(b"stpp", SubtitleFormat::Ttml).codec_string().as_str(),
            "stpp"
        );
        let other = SubtitleFormat::Other(FourCc::new(*b"c608"));
        assert_eq!(track(b"c608", other).codec_string().as_str(), "c608");
    }
}
