//! Video tracks: codec configurations, geometry, frame rate and dynamic range.

use std::fmt::Write as _;

use crate::{CodecString, FourCc};

/// Chroma subsampling of a video stream.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Chroma {
    /// Luma only (4:0:0).
    Monochrome,
    /// 4:2:0 — what practically all distribution video uses.
    Yuv420,
    /// 4:2:2.
    Yuv422,
    /// 4:4:4.
    Yuv444,
}

impl Chroma {
    /// Maps the `chroma_format_idc` value used by AVC and HEVC (0–3) to a subsampling.
    #[must_use]
    pub const fn from_format_idc(idc: u8) -> Option<Self> {
        match idc {
            0 => Some(Self::Monochrome),
            1 => Some(Self::Yuv420),
            2 => Some(Self::Yuv422),
            3 => Some(Self::Yuv444),
            _ => None,
        }
    }
}

/// The `avcC` configuration of an H.264/AVC stream.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct AvcConfig {
    /// `AVCProfileIndication` (66 Baseline, 77 Main, 100 High, 110 High 10, …).
    pub profile: u8,
    /// `profile_compatibility`: the constraint-set flags byte.
    pub constraints: u8,
    /// `AVCLevelIndication`, ten times the level (e.g. 51 for level 5.1).
    pub level: u8,
    /// Luma bit depth, present in the high-profile extension of `avcC`.
    pub bit_depth: Option<u8>,
    /// Chroma subsampling, present in the high-profile extension of `avcC`.
    pub chroma: Option<Chroma>,
}

impl AvcConfig {
    /// Formats the RFC 6381 codec string, e.g. `avc1.640033`.
    ///
    /// `entry` is the sample-entry code (`avc1` or `avc3`), which becomes the prefix.
    #[must_use]
    pub fn codec_string(&self, entry: FourCc) -> CodecString {
        CodecString::new(format!(
            "{entry}.{:02X}{:02X}{:02X}",
            self.profile, self.constraints, self.level
        ))
    }
}

/// The `hvcC` configuration of an H.265/HEVC stream.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HevcConfig {
    /// `general_profile_space` (0–3); almost always 0.
    pub profile_space: u8,
    /// `general_tier_flag`: `true` for the High tier.
    pub high_tier: bool,
    /// `general_profile_idc` (1 Main, 2 Main 10, 4 range extensions, …).
    pub profile_idc: u8,
    /// `general_profile_compatibility_flags`, as stored (bit 31 = flag 0).
    pub compatibility_flags: u32,
    /// The six bytes of `general_constraint_indicator_flags`.
    pub constraint_flags: [u8; 6],
    /// `general_level_idc`, thirty times the level (e.g. 153 for level 5.1).
    pub level_idc: u8,
    /// Chroma subsampling from `chromaFormat`.
    pub chroma: Option<Chroma>,
    /// Luma bit depth (`bitDepthLumaMinus8 + 8`).
    pub bit_depth: u8,
}

impl HevcConfig {
    /// Formats the codec string defined by ISO/IEC 14496-15 Annex E, e.g. `hvc1.2.4.L153.B0`.
    ///
    /// Layout: profile space letter (none, `A`, `B`, `C`) and profile number; the
    /// compatibility flags in reversed bit order as hex without leading zeros; tier letter
    /// (`L`/`H`) and level; then each constraint byte as hex, with trailing zero bytes left
    /// out. `entry` (`hvc1` or `hev1`) becomes the prefix.
    #[must_use]
    pub fn codec_string(&self, entry: FourCc) -> CodecString {
        let space = match self.profile_space {
            1 => "A",
            2 => "B",
            3 => "C",
            _ => "",
        };
        let tier = if self.high_tier { 'H' } else { 'L' };
        let mut text = format!(
            "{entry}.{space}{}.{:X}.{tier}{}",
            self.profile_idc,
            self.compatibility_flags.reverse_bits(),
            self.level_idc
        );
        let used = self
            .constraint_flags
            .iter()
            .rposition(|&b| b != 0)
            .map_or(0, |i| i + 1);
        for byte in &self.constraint_flags[..used] {
            // Writing to a String cannot fail.
            let _ = write!(text, ".{byte:X}");
        }
        CodecString::new(text)
    }
}

/// The `av1C` configuration of an AV1 stream.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Av1Config {
    /// `seq_profile` (0 Main, 1 High, 2 Professional).
    pub profile: u8,
    /// `seq_level_idx_0` (e.g. 16 for level 6.0, as used by 8K).
    pub level: u8,
    /// `seq_tier_0`: `true` for the High tier.
    pub high_tier: bool,
    /// Bit depth: 8, 10 or 12, from `high_bitdepth` and `twelve_bit`.
    pub bit_depth: u8,
    /// Chroma subsampling, from `mono_chrome` and `chroma_subsampling_x/y`.
    pub chroma: Chroma,
}

impl Av1Config {
    /// Formats the short AV1 codec string from the AV1-ISOBMFF binding, e.g. `av01.0.16M.10`:
    /// profile, two-digit level with tier letter (`M` Main, `H` High), two-digit bit depth.
    ///
    /// The optional colour fields of the long form are not emitted; platforms accept the
    /// short form and the colour information is carried separately in [`ColorInfo`].
    #[must_use]
    pub fn codec_string(&self) -> CodecString {
        let tier = if self.high_tier { 'H' } else { 'M' };
        CodecString::new(format!(
            "av01.{}.{:02}{tier}.{:02}",
            self.profile, self.level, self.bit_depth
        ))
    }
}

/// The Dolby Vision configuration (`dvcC`, `dvvC` or `dvwC` box).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DolbyVisionConfig {
    /// `dv_profile` (5, 7, 8, 10, …).
    pub profile: u8,
    /// `dv_level` (1–13).
    pub level: u8,
    /// Whether the RPU (dynamic metadata) is present.
    pub rpu_present: bool,
    /// Whether an enhancement layer is present (profile 7 dual-layer).
    pub el_present: bool,
    /// Whether a base layer is present.
    pub bl_present: bool,
    /// `dv_bl_signal_compatibility_id`: what a non-Dolby-Vision decoder sees in the base
    /// layer (0 none, 1 HDR10, 2 SDR, 4 HLG, 6 BT.2020 SDR).
    pub bl_compatibility_id: u8,
}

impl DolbyVisionConfig {
    /// Formats the Dolby Vision codec string, e.g. `dvh1.08.06`.
    ///
    /// `entry` is the track's sample-entry code. Dolby Vision entries (`dvh1`, `dvhe`,
    /// `dva1`, `dvav`, `dav1`) are used directly; for a backward-compatible stream stored
    /// under its base codec the matching Dolby Vision code is derived (`hvc1` → `dvh1`,
    /// `hev1` → `dvhe`, `avc1` → `dva1`, `avc3` → `dvav`, `av01` → `dav1`).
    #[must_use]
    pub fn codec_string(&self, entry: FourCc) -> CodecString {
        let prefix = match &entry.0 {
            b"hvc1" => FourCc::new(*b"dvh1"),
            b"hev1" => FourCc::new(*b"dvhe"),
            b"avc1" => FourCc::new(*b"dva1"),
            b"avc3" => FourCc::new(*b"dvav"),
            b"av01" => FourCc::new(*b"dav1"),
            _ => entry,
        };
        CodecString::new(format!("{prefix}.{:02}.{:02}", self.profile, self.level))
    }

    /// The base-layer dynamic range a decoder without Dolby Vision support gets, from
    /// [`bl_compatibility_id`](Self::bl_compatibility_id).
    #[must_use]
    pub const fn base_layer_range(&self) -> Option<DynamicRange> {
        match self.bl_compatibility_id {
            1 => Some(DynamicRange::Hdr10),
            2 | 6 => Some(DynamicRange::Sdr),
            4 => Some(DynamicRange::Hlg),
            _ => None,
        }
    }
}

/// The video codec of a track, with its parsed configuration.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VideoCodec {
    /// H.264/AVC.
    Avc(AvcConfig),
    /// H.265/HEVC.
    Hevc(HevcConfig),
    /// AV1.
    Av1(Av1Config),
    /// A codec QuickShow does not interpret; the sample-entry code is kept for display.
    Other(FourCc),
}

/// The `colr` (`nclx`) colour description of a video track.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ColorInfo {
    /// Colour primaries (ITU-T H.273): 1 BT.709, 9 BT.2020, 12 P3-D65, …
    pub primaries: u16,
    /// Transfer characteristics (H.273): 1 BT.709, 16 PQ (SMPTE ST 2084), 18 HLG, …
    pub transfer: u16,
    /// Matrix coefficients (H.273): 1 BT.709, 9 BT.2020 non-constant, …
    pub matrix: u16,
    /// Whether the full sample range is used (instead of limited/video range).
    pub full_range: bool,
}

impl ColorInfo {
    /// H.273 transfer characteristic of SMPTE ST 2084 (PQ), used by HDR10 and HDR10+.
    pub const TRANSFER_PQ: u16 = 16;
    /// H.273 transfer characteristic of ARIB STD-B67 (HLG).
    pub const TRANSFER_HLG: u16 = 18;
}

/// Static HDR mastering display metadata (`mdcv` box, SMPTE ST 2086).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MasteringDisplay {
    /// Maximum display luminance in units of 0.0001 cd/m².
    pub max_luminance: u32,
    /// Minimum display luminance in units of 0.0001 cd/m².
    pub min_luminance: u32,
}

/// Content light level information (`clli` box, CTA-861.3).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ContentLightLevel {
    /// Maximum content light level (MaxCLL) in cd/m².
    pub max_content: u16,
    /// Maximum frame-average light level (MaxFALL) in cd/m².
    pub max_frame_average: u16,
}

/// The dynamic range of the base video signal.
///
/// Dolby Vision is not a variant here: it is carried as [`VideoTrack::dolby_vision`] on top
/// of whatever the base signal is, because a profile 8.1 stream *is* HDR10 to a player
/// without Dolby Vision.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DynamicRange {
    /// Standard dynamic range.
    Sdr,
    /// HDR10: PQ transfer (HDR10+ cannot be told apart without reading the stream).
    Hdr10,
    /// Hybrid Log-Gamma.
    Hlg,
}

/// A frame rate as an exact fraction, e.g. 24000/1001.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FrameRate {
    /// Frames per `denominator` seconds.
    pub numerator: u32,
    /// Seconds per `numerator` frames; never zero.
    pub denominator: u32,
}

impl FrameRate {
    /// Creates a frame rate; returns `None` when either part is zero.
    #[must_use]
    pub const fn new(numerator: u32, denominator: u32) -> Option<Self> {
        if numerator == 0 || denominator == 0 {
            None
        } else {
            Some(Self {
                numerator,
                denominator,
            })
        }
    }

    /// Returns the frames per second as a float, for display and comparisons.
    #[must_use]
    pub fn fps(self) -> f64 {
        f64::from(self.numerator) / f64::from(self.denominator)
    }
}

/// Everything QuickShow knows about one video track.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct VideoTrack {
    /// The sample-entry code (`avc1`, `hvc1`, `hev1`, `av01`, `dvh1`, …).
    pub entry: FourCc,
    /// The codec and its configuration.
    pub codec: VideoCodec,
    /// Dolby Vision configuration, when the track carries Dolby Vision.
    pub dolby_vision: Option<DolbyVisionConfig>,
    /// Coded width in pixels.
    pub width: u32,
    /// Coded height in pixels.
    pub height: u32,
    /// Pixel aspect ratio (`pasp`) as horizontal and vertical spacing, when not square.
    pub pixel_aspect: Option<(u32, u32)>,
    /// The nominal frame rate, when it can be derived from the sample timing.
    pub frame_rate: Option<FrameRate>,
    /// Colour description, when a `colr` box is present.
    pub color: Option<ColorInfo>,
    /// Mastering display metadata, when an `mdcv` box is present.
    pub mastering_display: Option<MasteringDisplay>,
    /// Content light level, when a `clli` box is present.
    pub content_light: Option<ContentLightLevel>,
    /// Average bitrate in bits per second (`btrt`, or derived from size and duration).
    pub average_bitrate: Option<u32>,
}

impl VideoTrack {
    /// Returns the sample-entry code of the base codec: Dolby Vision entries map to the
    /// code of the codec they are built on (`dvh1` → `hvc1`, `dvhe` → `hev1`, `dva1` →
    /// `avc1`, `dvav` → `avc3`, `dav1` → `av01`); all other entries are returned unchanged.
    #[must_use]
    pub const fn base_entry(&self) -> FourCc {
        match &self.entry.0 {
            b"dvh1" => FourCc::new(*b"hvc1"),
            b"dvhe" => FourCc::new(*b"hev1"),
            b"dva1" => FourCc::new(*b"avc1"),
            b"dvav" => FourCc::new(*b"avc3"),
            b"dav1" => FourCc::new(*b"av01"),
            _ => self.entry,
        }
    }

    /// Returns the codec string of the base codec, e.g. `hvc1.2.4.L153.B0`, using the base
    /// sample-entry code (see [`base_entry`](Self::base_entry)).
    ///
    /// For an unknown codec this is the bare sample-entry code.
    #[must_use]
    pub fn codec_string(&self) -> CodecString {
        match &self.codec {
            VideoCodec::Avc(config) => config.codec_string(self.base_entry()),
            VideoCodec::Hevc(config) => config.codec_string(self.base_entry()),
            VideoCodec::Av1(config) => config.codec_string(),
            VideoCodec::Other(code) => CodecString::new(code.to_string()),
        }
    }

    /// Returns the Dolby Vision codec string, e.g. `dvh1.08.06`, when the track has Dolby
    /// Vision.
    #[must_use]
    pub fn dolby_vision_codec_string(&self) -> Option<CodecString> {
        self.dolby_vision
            .map(|config| config.codec_string(self.entry))
    }

    /// Returns the luma bit depth, when the codec configuration states it.
    #[must_use]
    pub const fn bit_depth(&self) -> Option<u8> {
        match &self.codec {
            VideoCodec::Avc(config) => config.bit_depth,
            VideoCodec::Hevc(config) => Some(config.bit_depth),
            VideoCodec::Av1(config) => Some(config.bit_depth),
            VideoCodec::Other(_) => None,
        }
    }

    /// Returns the dynamic range of the base signal.
    ///
    /// Decided by the `colr` transfer characteristic (PQ → HDR10, HLG → HLG); without a
    /// colour box, a Dolby Vision base-layer compatibility ID is used; otherwise SDR.
    #[must_use]
    pub fn dynamic_range(&self) -> DynamicRange {
        match self.color.map(|color| color.transfer) {
            Some(ColorInfo::TRANSFER_PQ) => DynamicRange::Hdr10,
            Some(ColorInfo::TRANSFER_HLG) => DynamicRange::Hlg,
            Some(_) => DynamicRange::Sdr,
            None => self
                .dolby_vision
                .and_then(|config| config.base_layer_range())
                .unwrap_or(DynamicRange::Sdr),
        }
    }
}

/// Unit tests for the codec strings and dynamic-range rules.
#[cfg(test)]
mod tests {
    use super::{
        Av1Config, AvcConfig, Chroma, ColorInfo, DolbyVisionConfig, DynamicRange, FrameRate,
        HevcConfig, VideoCodec, VideoTrack,
    };
    use crate::FourCc;

    /// A Main 10 HEVC configuration as written by common encoders (level 5.1, `B0` flags).
    fn main10() -> HevcConfig {
        HevcConfig {
            profile_space: 0,
            high_tier: false,
            profile_idc: 2,
            compatibility_flags: 0x2000_0000,
            constraint_flags: [0xB0, 0, 0, 0, 0, 0],
            level_idc: 153,
            chroma: Some(Chroma::Yuv420),
            bit_depth: 10,
        }
    }

    /// A video track with the given codec and no optional information.
    fn track(entry: [u8; 4], codec: VideoCodec) -> VideoTrack {
        VideoTrack {
            entry: FourCc::new(entry),
            codec,
            dolby_vision: None,
            width: 3840,
            height: 2160,
            pixel_aspect: None,
            frame_rate: None,
            color: None,
            mastering_display: None,
            content_light: None,
            average_bitrate: None,
        }
    }

    /// AVC strings are the three configuration bytes in uppercase hex.
    #[test]
    fn avc_codec_strings() {
        let high = AvcConfig {
            profile: 100,
            constraints: 0,
            level: 51,
            bit_depth: None,
            chroma: None,
        };
        assert_eq!(
            high.codec_string(FourCc::new(*b"avc1")).as_str(),
            "avc1.640033"
        );
        let baseline = AvcConfig {
            profile: 66,
            constraints: 0xE0,
            level: 30,
            bit_depth: None,
            chroma: None,
        };
        assert_eq!(
            baseline.codec_string(FourCc::new(*b"avc3")).as_str(),
            "avc3.42E01E"
        );
    }

    /// HEVC strings follow ISO/IEC 14496-15 Annex E, checked against published examples.
    #[test]
    fn hevc_codec_strings() {
        let entry = FourCc::new(*b"hvc1");
        assert_eq!(main10().codec_string(entry).as_str(), "hvc1.2.4.L153.B0");

        let main = HevcConfig {
            profile_idc: 1,
            compatibility_flags: 0x6000_0000,
            level_idc: 93,
            bit_depth: 8,
            ..main10()
        };
        assert_eq!(main.codec_string(entry).as_str(), "hvc1.1.6.L93.B0");

        let high_tier_8k = HevcConfig {
            high_tier: true,
            level_idc: 183,
            ..main10()
        };
        assert_eq!(
            high_tier_8k.codec_string(FourCc::new(*b"hev1")).as_str(),
            "hev1.2.4.H183.B0"
        );

        let odd = HevcConfig {
            profile_space: 1,
            constraint_flags: [0x90, 0, 0x01, 0, 0, 0],
            ..main10()
        };
        assert_eq!(odd.codec_string(entry).as_str(), "hvc1.A2.4.L153.90.0.1");

        let no_constraints = HevcConfig {
            constraint_flags: [0; 6],
            ..main10()
        };
        assert_eq!(no_constraints.codec_string(entry).as_str(), "hvc1.2.4.L153");
    }

    /// AV1 strings use two-digit level and bit depth with the tier letter.
    #[test]
    fn av1_codec_strings() {
        let uhd8k = Av1Config {
            profile: 0,
            level: 16,
            high_tier: false,
            bit_depth: 10,
            chroma: Chroma::Yuv420,
        };
        assert_eq!(uhd8k.codec_string().as_str(), "av01.0.16M.10");
        let low = Av1Config {
            level: 4,
            bit_depth: 8,
            high_tier: true,
            ..uhd8k
        };
        assert_eq!(low.codec_string().as_str(), "av01.0.04H.08");
    }

    /// Dolby Vision prefixes come from the entry, derived for backward-compatible entries.
    #[test]
    fn dolby_vision_codec_strings() {
        let config = DolbyVisionConfig {
            profile: 8,
            level: 6,
            rpu_present: true,
            el_present: false,
            bl_present: true,
            bl_compatibility_id: 1,
        };
        for (entry, expected) in [
            (b"hvc1", "dvh1.08.06"),
            (b"hev1", "dvhe.08.06"),
            (b"dvh1", "dvh1.08.06"),
            (b"av01", "dav1.08.06"),
            (b"avc1", "dva1.08.06"),
        ] {
            assert_eq!(config.codec_string(FourCc::new(*entry)).as_str(), expected);
        }
    }

    /// Track-level strings dispatch to the codec, and unknown codecs show their entry code.
    #[test]
    fn track_codec_strings() {
        let hevc = track(*b"hvc1", VideoCodec::Hevc(main10()));
        assert_eq!(hevc.codec_string().as_str(), "hvc1.2.4.L153.B0");
        assert_eq!(hevc.bit_depth(), Some(10));
        let dv_only = track(*b"dvh1", VideoCodec::Hevc(main10()));
        assert_eq!(dv_only.codec_string().as_str(), "hvc1.2.4.L153.B0");
        let other = track(*b"mp4v", VideoCodec::Other(FourCc::new(*b"mp4v")));
        assert_eq!(other.codec_string().as_str(), "mp4v");
        assert_eq!(other.bit_depth(), None);
    }

    /// The transfer characteristic decides HDR; Dolby Vision's base layer is the fallback.
    #[test]
    fn dynamic_range_rules() {
        let color = |transfer| ColorInfo {
            primaries: 9,
            transfer,
            matrix: 9,
            full_range: false,
        };
        let mut hevc = track(*b"hvc1", VideoCodec::Hevc(main10()));
        assert_eq!(hevc.dynamic_range(), DynamicRange::Sdr);

        hevc.color = Some(color(ColorInfo::TRANSFER_PQ));
        assert_eq!(hevc.dynamic_range(), DynamicRange::Hdr10);
        hevc.color = Some(color(ColorInfo::TRANSFER_HLG));
        assert_eq!(hevc.dynamic_range(), DynamicRange::Hlg);
        hevc.color = Some(color(1));
        assert_eq!(hevc.dynamic_range(), DynamicRange::Sdr);

        hevc.color = None;
        hevc.dolby_vision = Some(DolbyVisionConfig {
            profile: 8,
            level: 6,
            rpu_present: true,
            el_present: false,
            bl_present: true,
            bl_compatibility_id: 4,
        });
        assert_eq!(hevc.dynamic_range(), DynamicRange::Hlg);
        assert_eq!(
            hevc.dolby_vision_codec_string().unwrap().as_str(),
            "dvh1.08.06"
        );
    }

    /// Frame rates reject zero parts and convert to floating-point frames per second.
    #[test]
    fn frame_rates() {
        assert_eq!(FrameRate::new(0, 1), None);
        assert_eq!(FrameRate::new(1, 0), None);
        let ntsc = FrameRate::new(24_000, 1001).unwrap();
        assert!((ntsc.fps() - 23.976).abs() < 0.001);
    }

    /// `chroma_format_idc` maps 0–3 and rejects everything else.
    #[test]
    fn chroma_from_idc() {
        assert_eq!(Chroma::from_format_idc(1), Some(Chroma::Yuv420));
        assert_eq!(Chroma::from_format_idc(3), Some(Chroma::Yuv444));
        assert_eq!(Chroma::from_format_idc(4), None);
    }
}
