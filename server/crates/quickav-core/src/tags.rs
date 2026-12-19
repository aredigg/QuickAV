//! The facts behind the stream tags of the detail and music screens (Design.md §5.5.3,
//! decision Q-API-9): worked out here by fixed rules, so every app shows the same tags and
//! only maps these values to its texts.

use crate::{AudioCodec, AudioTrack, DynamicRange, FrameRate, Language, VideoCodec, VideoTrack};

/// The shape of a picture (the AR tag), from its display aspect ratio, width ÷ height.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    /// Taller than wide.
    Vertical,
    /// Exactly 1:1.
    Square,
    /// 1.7 up to 1.8 (16:9 is 1.78).
    Widescreen,
    /// 1.8 up to 2.0 (1.85).
    Cinema,
    /// 2.0 and wider (2.39).
    WideCinema,
}

/// The kind of HDR (the HDR tag). HDR10+ cannot be told from HDR10 without reading the
/// stream, so it is reported as HDR10.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "camelCase")]
pub enum HdrKind {
    /// PQ transfer.
    Hdr10,
    /// Hybrid Log-Gamma.
    Hlg,
    /// Dolby Vision (whatever its base layer).
    DolbyVision,
}

/// A special audio encoding (the Spec tag).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Special {
    /// E-AC-3 with Joint Object Coding.
    DolbyAtmos,
}

/// The shape of a picture of `width` × `height` coded pixels with the given pixel aspect
/// (horizontal and vertical spacing). Shapes between square and widescreen (such as 4:3)
/// have no tag. Each range includes its lower bound.
#[must_use]
pub fn shape(width: u32, height: u32, pixel_aspect: Option<(u32, u32)>) -> Option<Shape> {
    let (h_spacing, v_spacing) = pixel_aspect
        .filter(|(h, v)| *h > 0 && *v > 0)
        .unwrap_or((1, 1));
    // Display width and height, compared as whole numbers: w / h >= a / b ⇔ w·b >= h·a.
    let display_width = u64::from(width) * u64::from(h_spacing);
    let display_height = u64::from(height) * u64::from(v_spacing);
    if display_width == 0 || display_height == 0 {
        return None;
    }
    let at_least = |numerator: u64, denominator: u64| {
        display_width * denominator >= display_height * numerator
    };
    Some(if display_height > display_width {
        Shape::Vertical
    } else if display_width == display_height {
        Shape::Square
    } else if at_least(2, 1) {
        Shape::WideCinema
    } else if at_least(18, 10) {
        Shape::Cinema
    } else if at_least(17, 10) {
        Shape::Widescreen
    } else {
        return None;
    })
}

/// The resolution class (the Res tag) by width, or by height when the picture is vertical:
/// 7500–9000 `8K`, 6000–7500 `6K`, 4500–6000 `5K`, 3500–4500 `4K`, 2000–3500 `2K`,
/// 1500–2000 `HD`, 500–1500 `SD` (each range includes its lower bound); outside these
/// there is no tag.
#[must_use]
pub fn resolution(width: u32, height: u32) -> Option<&'static str> {
    let side = if height > width { height } else { width };
    Some(match side {
        7500..9000 => "8K",
        6000..7500 => "6K",
        4500..6000 => "5K",
        3500..4500 => "4K",
        2000..3500 => "2K",
        1500..2000 => "HD",
        500..1500 => "SD",
        _ => return None,
    })
}

/// The frame rate rounded to a whole number (the FR tag): 23.976 → 24.
#[must_use]
pub fn whole_frame_rate(rate: FrameRate) -> u32 {
    let (numerator, denominator) = (u64::from(rate.numerator), u64::from(rate.denominator));
    let rounded = (2 * numerator + denominator) / (2 * denominator);
    u32::try_from(rounded).unwrap_or(u32::MAX)
}

/// The HDR kind of a track with Dolby Vision or not, and the given transfer.
#[must_use]
pub const fn hdr_kind(dolby_vision: bool, range: DynamicRange) -> Option<HdrKind> {
    if dolby_vision {
        return Some(HdrKind::DolbyVision);
    }
    match range {
        DynamicRange::Sdr => None,
        DynamicRange::Hdr10 => Some(HdrKind::Hdr10),
        DynamicRange::Hlg => Some(HdrKind::Hlg),
    }
}

/// The video codec name (the Codec tag): `AVC`, `HEVC` or `AV1`; others have no tag.
#[must_use]
pub const fn video_codec_name(codec: &VideoCodec) -> Option<&'static str> {
    match codec {
        VideoCodec::Avc(_) => Some("AVC"),
        VideoCodec::Hevc(_) => Some("HEVC"),
        VideoCodec::Av1(_) => Some("AV1"),
        VideoCodec::Other(_) => None,
    }
}

/// The audio codec name (the Codec tag): `AAC`, `ALAC`, `AC3` or `EAC3`; others have no
/// tag.
#[must_use]
pub const fn audio_codec_name(codec: &AudioCodec) -> Option<&'static str> {
    match codec {
        AudioCodec::Aac { .. } => Some("AAC"),
        AudioCodec::Alac => Some("ALAC"),
        AudioCodec::Ac3 => Some("AC3"),
        AudioCodec::Eac3 { .. } => Some("EAC3"),
        _ => None,
    }
}

/// The sample rate in kHz as shown (the SR tag): `32`, `44.1`, `48`, `88.2`, `96`, `192`;
/// any other rate as a whole number of kHz.
#[must_use]
pub fn sample_rate(hz: u32) -> String {
    match hz {
        44_100 => "44.1".to_owned(),
        88_200 => "88.2".to_owned(),
        176_400 => "176.4".to_owned(),
        _ => ((hz + 500) / 1000).to_string(),
    }
}

/// The bits per sample (the BIT tag): only 12, 16, 20, 24 and 32 are shown.
#[must_use]
pub const fn bit_depth(bits: u8) -> Option<u8> {
    match bits {
        12 | 16 | 20 | 24 | 32 => Some(bits),
        _ => None,
    }
}

/// The language of a tag and its country, when the tag gives one (`en-US` → `en`, `US`;
/// `zh-Hant-TW` → `zh`, `TW`; `eng` → `eng`, none). The apps spell the language out in the
/// device's language and show the country as a flag.
#[must_use]
pub fn language_and_country(language: &Language) -> (String, Option<String>) {
    let mut parts = language.as_str().split(['-', '_']);
    let primary = parts.next().unwrap_or_default().to_ascii_lowercase();
    let country = parts
        .take_while(|part| part.len() != 1) // a singleton starts an extension
        .find(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase);
    (primary, country)
}

/// The tags of a video track.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct VideoTags {
    /// AR.
    pub shape: Option<Shape>,
    /// Res.
    pub resolution: Option<&'static str>,
    /// FR.
    pub frame_rate: Option<u32>,
    /// HDR.
    pub hdr: Option<HdrKind>,
    /// Codec.
    pub codec: Option<&'static str>,
}

impl VideoTags {
    /// Works out the tags of a track.
    #[must_use]
    pub fn of(track: &VideoTrack) -> Self {
        Self {
            shape: shape(track.width, track.height, track.pixel_aspect),
            resolution: resolution(track.width, track.height),
            frame_rate: track.frame_rate.map(whole_frame_rate),
            hdr: hdr_kind(track.dolby_vision.is_some(), track.dynamic_range()),
            codec: video_codec_name(&track.codec),
        }
    }
}

/// The tags of an audio track (the language comes from the track itself).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct AudioTags {
    /// Ch.
    pub channels: Option<u16>,
    /// SR.
    pub sample_rate: Option<String>,
    /// BIT.
    pub bit_depth: Option<u8>,
    /// Spec.
    pub special: Option<Special>,
    /// Codec.
    pub codec: Option<&'static str>,
}

impl AudioTags {
    /// Works out the tags of a track.
    #[must_use]
    pub fn of(track: &AudioTrack) -> Self {
        Self {
            channels: track.channels.filter(|channels| *channels > 0),
            sample_rate: track.sample_rate.filter(|hz| *hz > 0).map(sample_rate),
            bit_depth: track.bit_depth.and_then(bit_depth),
            special: track.codec.is_immersive().then_some(Special::DolbyAtmos),
            codec: audio_codec_name(&track.codec),
        }
    }
}

/// Unit tests for the tag rules.
#[cfg(test)]
mod tests {
    use super::*;

    /// Shapes by display aspect ratio, lower bounds included, pixel aspect applied.
    #[test]
    fn shapes() {
        assert_eq!(shape(1080, 1920, None), Some(Shape::Vertical));
        assert_eq!(shape(1080, 1080, None), Some(Shape::Square));
        assert_eq!(shape(1440, 1080, None), None, "4:3");
        assert_eq!(shape(1700, 1000, None), Some(Shape::Widescreen));
        assert_eq!(shape(1920, 1080, None), Some(Shape::Widescreen));
        assert_eq!(shape(1800, 1000, None), Some(Shape::Cinema));
        assert_eq!(shape(1998, 1080, None), Some(Shape::Cinema), "1.85");
        assert_eq!(shape(2000, 1000, None), Some(Shape::WideCinema));
        assert_eq!(shape(3840, 1608, None), Some(Shape::WideCinema), "2.39");
        // Anamorphic DVD: 720×576 coded, 64:45 pixels → 16:9.
        assert_eq!(shape(720, 576, Some((64, 45))), Some(Shape::Widescreen));
        assert_eq!(shape(0, 1080, None), None);
    }

    /// Resolutions by width, or height when vertical.
    #[test]
    fn resolutions() {
        assert_eq!(resolution(7680, 4320), Some("8K"));
        assert_eq!(resolution(9000, 5000), None);
        assert_eq!(resolution(6144, 3160), Some("6K"));
        assert_eq!(resolution(5120, 2880), Some("5K"));
        assert_eq!(resolution(3840, 2160), Some("4K"));
        assert_eq!(resolution(3500, 1500), Some("4K"));
        assert_eq!(resolution(2160, 3840), Some("4K"), "vertical");
        assert_eq!(resolution(2048, 858), Some("2K"));
        assert_eq!(resolution(1920, 1080), Some("HD"));
        assert_eq!(resolution(1280, 720), Some("SD"));
        assert_eq!(resolution(720, 576), Some("SD"));
        assert_eq!(resolution(320, 240), None);
    }

    /// Whole frame rates, sample rates and bit depths.
    #[test]
    fn numbers() {
        let rate = |n, d| FrameRate::new(n, d).unwrap();
        assert_eq!(whole_frame_rate(rate(24_000, 1001)), 24);
        assert_eq!(whole_frame_rate(rate(30_000, 1001)), 30);
        assert_eq!(whole_frame_rate(rate(25, 1)), 25);
        assert_eq!(whole_frame_rate(rate(60_000, 1001)), 60);
        for (hz, text) in [
            (32_000, "32"),
            (44_100, "44.1"),
            (48_000, "48"),
            (88_200, "88.2"),
            (96_000, "96"),
            (192_000, "192"),
            (22_050, "22"),
        ] {
            assert_eq!(sample_rate(hz), text);
        }
        assert_eq!(bit_depth(24), Some(24));
        assert_eq!(bit_depth(8), None);
    }

    /// HDR kinds and codec names.
    #[test]
    fn kinds_and_codecs() {
        assert_eq!(
            hdr_kind(true, DynamicRange::Sdr),
            Some(HdrKind::DolbyVision)
        );
        assert_eq!(hdr_kind(false, DynamicRange::Hdr10), Some(HdrKind::Hdr10));
        assert_eq!(hdr_kind(false, DynamicRange::Hlg), Some(HdrKind::Hlg));
        assert_eq!(hdr_kind(false, DynamicRange::Sdr), None);
        assert_eq!(
            audio_codec_name(&AudioCodec::Eac3 { atmos: true }),
            Some("EAC3")
        );
        assert_eq!(audio_codec_name(&AudioCodec::Ac3), Some("AC3"));
        assert_eq!(audio_codec_name(&AudioCodec::Opus), None);
        assert_eq!(
            serde_json::to_value(Shape::WideCinema).unwrap(),
            serde_json::json!("wideCinema")
        );
        assert_eq!(
            serde_json::to_value(HdrKind::DolbyVision).unwrap(),
            serde_json::json!("dolbyVision")
        );
    }

    /// Language and country from ISO 639-2 and BCP 47 tags.
    #[test]
    fn languages() {
        let split = |tag: &str| language_and_country(&Language::new(tag).unwrap());
        assert_eq!(split("en-US"), ("en".to_owned(), Some("US".to_owned())));
        assert_eq!(split("nb_no"), ("nb".to_owned(), Some("NO".to_owned())));
        assert_eq!(
            split("zh-Hant-TW"),
            ("zh".to_owned(), Some("TW".to_owned()))
        );
        assert_eq!(split("eng"), ("eng".to_owned(), None));
        assert_eq!(
            split("es-419"),
            ("es".to_owned(), None),
            "regions have no flag"
        );
        assert_eq!(split("en-x-us"), ("en".to_owned(), None), "private use");
    }
}
