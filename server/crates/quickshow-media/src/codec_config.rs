//! Parsers for codec configuration and colour boxes inside sample entries.
//!
//! Each function takes the body of one box and returns the domain value from
//! `quickshow-core`. They are pure and individually tested with hand-built bytes, which is
//! also how AV1 and Dolby Vision are covered (no encoder for them on the dev machine).

use quickshow_core::{
    AudioCodec, Av1Config, AvcConfig, Chroma, ColorInfo, ContentLightLevel, DolbyVisionConfig,
    FourCc, HevcConfig, MasteringDisplay,
};

use crate::bytes::{BitReader, ByteReader};
use crate::error::{ProbeError, Result};

/// AVC profiles whose `avcC` may carry the chroma/bit-depth extension.
const AVC_HIGH_PROFILES: [u8; 4] = [100, 110, 122, 144];

/// Parses an `avcC` box (ISO/IEC 14496-15 §5.3.3).
///
/// Profiles without the high-profile extension are 8-bit 4:2:0 by definition; high profiles
/// report the extension's values when present.
///
/// # Errors
///
/// [`ProbeError::Truncated`] when the record ends early.
pub(crate) fn parse_avcc(body: &[u8]) -> Result<AvcConfig> {
    let mut reader = ByteReader::new(body, "avcC");
    let _version = reader.u8()?;
    let profile = reader.u8()?;
    let constraints = reader.u8()?;
    let level = reader.u8()?;
    let mut config = AvcConfig {
        profile,
        constraints,
        level,
        bit_depth: None,
        chroma: None,
    };
    if !AVC_HIGH_PROFILES.contains(&profile) {
        config.bit_depth = Some(8);
        config.chroma = Some(Chroma::Yuv420);
        return Ok(config);
    }
    // The parameter sets precede the extension; skip them, tolerating a record without it.
    let extension = (|| -> Result<(u8, u8)> {
        let _length_size = reader.u8()?;
        let sps_count = reader.u8()? & 0x1F;
        for _ in 0..sps_count {
            let length = reader.u16()?;
            reader.skip(usize::from(length))?;
        }
        let pps_count = reader.u8()?;
        for _ in 0..pps_count {
            let length = reader.u16()?;
            reader.skip(usize::from(length))?;
        }
        let chroma = reader.u8()? & 0x03;
        let depth = (reader.u8()? & 0x07) + 8;
        Ok((chroma, depth))
    })();
    if let Ok((chroma, depth)) = extension {
        config.chroma = Chroma::from_format_idc(chroma);
        config.bit_depth = Some(depth);
    }
    Ok(config)
}

/// Parses an `hvcC` box (ISO/IEC 14496-15 §8.3.3).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when the fixed part of the record is incomplete.
pub(crate) fn parse_hvcc(body: &[u8]) -> Result<HevcConfig> {
    let mut reader = ByteReader::new(body, "hvcC");
    let _version = reader.u8()?;
    let mut bits = BitReader::new(reader.bytes(1)?, "hvcC");
    let profile_space = bits.bits_u8(2)?;
    let high_tier = bits.flag()?;
    let profile_idc = bits.bits_u8(5)?;
    let compatibility_flags = reader.u32()?;
    let constraint_flags = reader.array::<6>()?;
    let level_idc = reader.u8()?;
    let _min_spatial_segmentation = reader.u16()?;
    let _parallelism = reader.u8()?;
    let chroma = Chroma::from_format_idc(reader.u8()? & 0x03);
    let bit_depth = (reader.u8()? & 0x07) + 8;
    Ok(HevcConfig {
        profile_space,
        high_tier,
        profile_idc,
        compatibility_flags,
        constraint_flags,
        level_idc,
        chroma,
        bit_depth,
    })
}

/// Parses an `av1C` box (AV1 Codec ISO Media File Format Binding §2.3).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than the three fixed bytes, and
/// [`ProbeError::Malformed`] when the marker bit is not set.
pub(crate) fn parse_av1c(body: &[u8]) -> Result<Av1Config> {
    let mut bits = BitReader::new(body, "av1C");
    if !bits.flag()? {
        return Err(ProbeError::Malformed("av1C marker"));
    }
    bits.skip(7)?; // version
    let profile = bits.bits_u8(3)?;
    let level = bits.bits_u8(5)?;
    let high_tier = bits.flag()?;
    let high_bitdepth = bits.flag()?;
    let twelve_bit = bits.flag()?;
    let monochrome = bits.flag()?;
    let subsampling_x = bits.flag()?;
    let subsampling_y = bits.flag()?;
    let bit_depth = match (high_bitdepth, twelve_bit) {
        (true, true) => 12,
        (true, false) => 10,
        _ => 8,
    };
    let chroma = match (monochrome, subsampling_x, subsampling_y) {
        (true, _, _) => Chroma::Monochrome,
        (false, true, true) => Chroma::Yuv420,
        (false, true, false) => Chroma::Yuv422,
        (false, false, _) => Chroma::Yuv444,
    };
    Ok(Av1Config {
        profile,
        level,
        high_tier,
        bit_depth,
        chroma,
    })
}

/// Parses a Dolby Vision configuration box: `dvcC`, `dvvC` or `dvwC` (identical layouts).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than the five fixed bytes.
pub(crate) fn parse_dovi(body: &[u8]) -> Result<DolbyVisionConfig> {
    let mut bits = BitReader::new(body, "dvcC");
    bits.skip(16)?; // dv_version_major, dv_version_minor
    let profile = bits.bits_u8(7)?;
    let level = bits.bits_u8(6)?;
    let rpu_present = bits.flag()?;
    let el_present = bits.flag()?;
    let bl_present = bits.flag()?;
    let bl_compatibility_id = bits.bits_u8(4)?;
    Ok(DolbyVisionConfig {
        profile,
        level,
        rpu_present,
        el_present,
        bl_present,
        bl_compatibility_id,
    })
}

/// Parses a `colr` box. Returns `None` for ICC-profile colour types (`prof`, `rICC`),
/// which carry no H.273 code points.
///
/// Handles `nclx` (ISO, with the full-range flag) and QuickTime's `nclc` (without it).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when the code points are incomplete.
pub(crate) fn parse_colr(body: &[u8]) -> Result<Option<ColorInfo>> {
    let mut reader = ByteReader::new(body, "colr");
    let colour_type = reader.fourcc()?;
    let has_range = match &colour_type.0 {
        b"nclx" => true,
        b"nclc" => false,
        _ => return Ok(None),
    };
    let primaries = reader.u16()?;
    let transfer = reader.u16()?;
    let matrix = reader.u16()?;
    let full_range = has_range && reader.u8()? & 0x80 != 0;
    Ok(Some(ColorInfo {
        primaries,
        transfer,
        matrix,
        full_range,
    }))
}

/// Parses an `mdcv` box (mastering display colour volume).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than 24 bytes.
pub(crate) fn parse_mdcv(body: &[u8]) -> Result<MasteringDisplay> {
    let mut reader = ByteReader::new(body, "mdcv");
    reader.skip(16)?; // three primaries and the white point, x/y as u16
    let max_luminance = reader.u32()?;
    let min_luminance = reader.u32()?;
    Ok(MasteringDisplay {
        max_luminance,
        min_luminance,
    })
}

/// Parses a `clli` box (content light level).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than 4 bytes.
pub(crate) fn parse_clli(body: &[u8]) -> Result<ContentLightLevel> {
    let mut reader = ByteReader::new(body, "clli");
    Ok(ContentLightLevel {
        max_content: reader.u16()?,
        max_frame_average: reader.u16()?,
    })
}

/// Parses a `pasp` box. Returns `None` for square pixels (equal or zero spacing).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than 8 bytes.
pub(crate) fn parse_pasp(body: &[u8]) -> Result<Option<(u32, u32)>> {
    let mut reader = ByteReader::new(body, "pasp");
    let horizontal = reader.u32()?;
    let vertical = reader.u32()?;
    Ok((horizontal != vertical && horizontal != 0 && vertical != 0)
        .then_some((horizontal, vertical)))
}

/// Parses a `btrt` box and returns the average bitrate, `None` when it is zero (unknown).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than 12 bytes.
pub(crate) fn parse_btrt(body: &[u8]) -> Result<Option<u32>> {
    let mut reader = ByteReader::new(body, "btrt");
    reader.skip(8)?; // bufferSizeDB, maxBitrate
    let average = reader.u32()?;
    Ok((average != 0).then_some(average))
}

/// What an `esds` box tells about an `mp4a` track.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct EsdsInfo {
    /// The codec, derived from the object type indication and the `AudioSpecificConfig`.
    pub(crate) codec: AudioCodec,
    /// Channel count from the `AudioSpecificConfig`, when it states one.
    pub(crate) channels: Option<u16>,
    /// Sample rate from the `AudioSpecificConfig`.
    pub(crate) sample_rate: Option<u32>,
    /// Average bitrate from the `DecoderConfigDescriptor`, when non-zero.
    pub(crate) average_bitrate: Option<u32>,
}

/// The AAC sampling frequencies indexed by `samplingFrequencyIndex`.
const AAC_SAMPLE_RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

/// Reads one MPEG-4 descriptor header (tag and variable-length size) and returns the tag and
/// the descriptor body.
fn descriptor<'a>(reader: &mut ByteReader<'a>) -> Result<(u8, &'a [u8])> {
    let tag = reader.u8()?;
    let mut size = 0_usize;
    for _ in 0..4 {
        let byte = reader.u8()?;
        size = (size << 7) | usize::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            break;
        }
    }
    let body = reader.bytes(size.min(reader.remaining()))?;
    Ok((tag, body))
}

/// Parses an `esds` box (ISO/IEC 14496-1 `ES_Descriptor` with its decoder configuration).
///
/// OTI 0x40 is MPEG-4 audio (AAC family; the Audio Object Type comes from the
/// `AudioSpecificConfig`), 0x69/0x6B is MP3; anything else is reported as an unknown `mp4a`.
///
/// # Errors
///
/// [`ProbeError::Truncated`] or [`ProbeError::Malformed`] when the descriptors are broken.
pub(crate) fn parse_esds(body: &[u8]) -> Result<EsdsInfo> {
    let mut reader = ByteReader::new(body, "esds");
    reader.full_box_header()?;
    let (tag, es) = descriptor(&mut reader)?;
    if tag != 0x03 {
        return Err(ProbeError::Malformed("esds ES_Descriptor"));
    }
    let mut es = ByteReader::new(es, "esds");
    es.skip(2)?; // ES_ID
    let flags = es.u8()?;
    if flags & 0x80 != 0 {
        es.skip(2)?; // dependsOn_ES_ID
    }
    if flags & 0x40 != 0 {
        let length = es.u8()?;
        es.skip(usize::from(length))?; // URL
    }
    if flags & 0x20 != 0 {
        es.skip(2)?; // OCR_ES_ID
    }
    let (tag, config) = descriptor(&mut es)?;
    if tag != 0x04 {
        return Err(ProbeError::Malformed("esds DecoderConfigDescriptor"));
    }
    let mut config = ByteReader::new(config, "esds");
    let object_type_indication = config.u8()?;
    config.skip(4)?; // streamType, upStream, reserved, bufferSizeDB
    let _max_bitrate = config.u32()?;
    let average = config.u32()?;
    let mut info = EsdsInfo {
        codec: AudioCodec::Other(FourCc::new(*b"mp4a")),
        channels: None,
        sample_rate: None,
        average_bitrate: (average != 0).then_some(average),
    };
    match object_type_indication {
        0x40 => {
            let specific = match descriptor(&mut config) {
                Ok((0x05, specific)) => specific,
                _ => &[],
            };
            let (object_type, sample_rate, channels) = parse_audio_specific_config(specific)?;
            info.codec = AudioCodec::Aac { object_type };
            info.sample_rate = sample_rate;
            info.channels = channels;
        }
        0x69 | 0x6B => {
            info.codec = AudioCodec::Mp3 {
                object_type_indication,
            }
        }
        _ => {}
    }
    Ok(info)
}

/// Audio Object Types whose `AudioSpecificConfig` continues with a `GASpecificConfig`.
const GA_OBJECT_TYPES: [u8; 12] = [1, 2, 3, 4, 6, 7, 17, 19, 20, 21, 22, 23];
/// `syncExtensionType` announcing backward-compatible SBR signalling.
const SYNC_EXTENSION_SBR: u32 = 0x2B7;
/// `syncExtensionType` announcing backward-compatible PS signalling.
const SYNC_EXTENSION_PS: u32 = 0x548;

/// Reads a sampling frequency: a 4-bit table index, or the escape 0xF followed by 24 bits.
fn sampling_frequency(bits: &mut BitReader<'_>) -> Result<Option<u32>> {
    let index = bits.bits_u8(4)?;
    Ok(if index == 0x0F {
        Some(bits.bits(24)?)
    } else {
        AAC_SAMPLE_RATES.get(usize::from(index)).copied()
    })
}

/// Decodes an AAC `AudioSpecificConfig` (ISO/IEC 14496-3 §1.6.2.1): Audio Object Type,
/// output sample rate and channel count.
///
/// HE-AAC (SBR) and HE-AACv2 (PS) are recognised in both signalling forms:
/// * explicit — the object type is 5 or 29 and an extension sampling rate follows;
/// * implicit, backward-compatible — an AAC-LC config followed by a `0x2B7` sync extension
///   (what AudioToolbox writes). The reported object type is then 5 or 29 and the sample
///   rate is the SBR output rate, matching what decoders and `ffprobe` report.
fn parse_audio_specific_config(data: &[u8]) -> Result<(u8, Option<u32>, Option<u16>)> {
    let mut bits = BitReader::new(data, "AudioSpecificConfig");
    let read_object_type = |bits: &mut BitReader<'_>| -> Result<u8> {
        let object_type = bits.bits_u8(5)?;
        Ok(if object_type == 31 {
            32 + bits.bits_u8(6)?
        } else {
            object_type
        })
    };
    let mut object_type = read_object_type(&mut bits)?;
    let mut sample_rate = sampling_frequency(&mut bits)?;
    let channel_config = bits.bits_u8(4)?;
    let channels = match channel_config {
        7 | 12 | 14 => Some(8),
        11 => Some(7),
        13 => Some(24),
        count @ 1..=6 => Some(u16::from(count)),
        // 0: defined by a program config element; others reserved.
        _ => None,
    };
    if matches!(object_type, 5 | 29) {
        // Explicit SBR/PS: the extension rate is the output rate; the core type follows.
        sample_rate = sampling_frequency(&mut bits)?.or(sample_rate);
        return Ok((object_type, sample_rate, channels));
    }
    if GA_OBJECT_TYPES.contains(&object_type)
        && channel_config != 0
        && let Ok(Some((extended, rate))) = implicit_sbr(&mut bits)
    {
        object_type = extended;
        sample_rate = rate.or(sample_rate);
    }
    Ok((object_type, sample_rate, channels))
}

/// Skips a `GASpecificConfig` and looks for backward-compatible SBR/PS signalling after
/// it. Returns the effective object type (5 or 29) and the SBR output rate when found.
fn implicit_sbr(bits: &mut BitReader<'_>) -> Result<Option<(u8, Option<u32>)>> {
    bits.skip(1)?; // frameLengthFlag
    if bits.flag()? {
        bits.skip(14)?; // coreCoderDelay
    }
    bits.skip(1)?; // extensionFlag
    if bits.remaining_bits() < 16 || bits.bits(11)? != SYNC_EXTENSION_SBR {
        return Ok(None);
    }
    if bits.bits_u8(5)? != 5 || !bits.flag()? {
        return Ok(None);
    }
    let rate = sampling_frequency(bits)?;
    let parametric_stereo =
        bits.remaining_bits() >= 12 && bits.bits(11)? == SYNC_EXTENSION_PS && bits.flag()?;
    Ok(Some((if parametric_stereo { 29 } else { 5 }, rate)))
}

/// Full-bandwidth channels for each AC-3 / E-AC-3 `acmod` value.
const ACMOD_CHANNELS: [u16; 8] = [2, 1, 2, 3, 3, 4, 4, 5];

/// Parses a `dac3` box and returns the channel count (including LFE).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than 3 bytes.
pub(crate) fn parse_dac3(body: &[u8]) -> Result<u16> {
    let mut bits = BitReader::new(body, "dac3");
    bits.skip(2 + 5 + 3)?; // fscod, bsid, bsmod
    let acmod = bits.bits(3)?;
    let lfe = bits.flag()?;
    Ok(ACMOD_CHANNELS[acmod as usize] + u16::from(lfe))
}

/// What a `dec3` box tells about an E-AC-3 track.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Dec3Info {
    /// Channel count of the first independent substream including its dependent channels.
    pub(crate) channels: u16,
    /// Whether Joint Object Coding (Dolby Atmos) is signalled.
    pub(crate) atmos: bool,
}

/// Channels added by each `chan_loc` bit of a dependent substream, most significant first:
/// Lc/Rc, Lrs/Rrs, Cs, Ts, Lsd/Rsd, Lw/Rw, Lvh/Rvh, Cvh, LFE2 (ETSI TS 102 366 Annex F).
const CHAN_LOC_CHANNELS: [u16; 9] = [2, 2, 1, 1, 2, 2, 2, 1, 1];

/// Parses a `dec3` box (ETSI TS 102 366 Annex F.6).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when the substream description is incomplete.
pub(crate) fn parse_dec3(body: &[u8]) -> Result<Dec3Info> {
    let mut bits = BitReader::new(body, "dec3");
    bits.skip(13)?; // data_rate
    let independent = bits.bits(3)? + 1;
    let mut channels = None;
    for _ in 0..independent {
        bits.skip(2 + 5 + 1 + 1 + 3)?; // fscod, bsid, reserved, asvc, bsmod
        let acmod = bits.bits(3)?;
        let lfe = bits.flag()?;
        bits.skip(3)?; // reserved
        let dependent = bits.bits(4)?;
        let mut extra = 0;
        if dependent > 0 {
            let chan_loc = bits.bits(9)?;
            for (index, count) in CHAN_LOC_CHANNELS.iter().enumerate() {
                if chan_loc & (1 << (8 - index)) != 0 {
                    extra += count;
                }
            }
        } else {
            bits.skip(1)?;
        }
        channels.get_or_insert(ACMOD_CHANNELS[acmod as usize] + u16::from(lfe) + extra);
    }
    // Optional extension: reserved(7), flag_ec3_extension_type_a(1), complexity_index(8).
    let atmos = bits.skip(7).and_then(|()| bits.flag()).unwrap_or(false);
    Ok(Dec3Info {
        channels: channels.unwrap_or(0),
        atmos,
    })
}

/// Parses a `dOps` box (Opus in ISO-BMFF) and returns the output channel count.
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than 2 bytes.
pub(crate) fn parse_dops(body: &[u8]) -> Result<u16> {
    let mut reader = ByteReader::new(body, "dOps");
    let _version = reader.u8()?;
    Ok(u16::from(reader.u8()?))
}

/// Stream parameters of a lossless codec (FLAC or ALAC).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct LosslessInfo {
    /// Sample rate in Hz.
    pub(crate) sample_rate: u32,
    /// Channel count.
    pub(crate) channels: u16,
    /// Bits per sample.
    pub(crate) bit_depth: u8,
}

/// Parses a `dfLa` box (FLAC in ISO-BMFF) and returns the `STREAMINFO` parameters.
///
/// # Errors
///
/// [`ProbeError::Malformed`] when the first metadata block is not `STREAMINFO`, or
/// [`ProbeError::Truncated`] when it is incomplete.
pub(crate) fn parse_dfla(body: &[u8]) -> Result<LosslessInfo> {
    let mut reader = ByteReader::new(body, "dfLa");
    reader.full_box_header()?;
    let block_type = reader.u8()? & 0x7F;
    let _length = reader.u24()?;
    if block_type != 0 {
        return Err(ProbeError::Malformed("dfLa STREAMINFO"));
    }
    reader.skip(2 + 2 + 3 + 3)?; // block and frame size bounds
    let mut bits = BitReader::new(reader.bytes(4)?, "dfLa");
    let sample_rate = bits.bits(20)?;
    let channels = u16::from(bits.bits_u8(3)?) + 1;
    let bit_depth = bits.bits_u8(5)? + 1;
    Ok(LosslessInfo {
        sample_rate,
        channels,
        bit_depth,
    })
}

/// Parses the `alac` configuration box inside an `alac` sample entry
/// (`ALACSpecificConfig`).
///
/// # Errors
///
/// [`ProbeError::Truncated`] when shorter than the 24-byte configuration.
pub(crate) fn parse_alac(body: &[u8]) -> Result<LosslessInfo> {
    let mut reader = ByteReader::new(body, "alac");
    reader.full_box_header()?;
    reader.skip(4 + 1)?; // frameLength, compatibleVersion
    let bit_depth = reader.u8()?;
    reader.skip(3)?; // pb, mb, kb
    let channels = u16::from(reader.u8()?);
    reader.skip(2 + 4 + 4)?; // maxRun, maxFrameBytes, avgBitRate
    let sample_rate = reader.u32()?;
    Ok(LosslessInfo {
        sample_rate,
        channels,
        bit_depth,
    })
}

/// Unit tests with hand-built configuration records.
#[cfg(test)]
mod tests {
    use super::{
        parse_alac, parse_av1c, parse_avcc, parse_btrt, parse_clli, parse_colr, parse_dac3,
        parse_dec3, parse_dfla, parse_dops, parse_dovi, parse_esds, parse_hvcc, parse_mdcv,
        parse_pasp,
    };
    use quickshow_core::{AudioCodec, Chroma, FourCc};

    /// Main-profile AVC has no extension and is 8-bit 4:2:0 by definition.
    #[test]
    fn avcc_main_profile() {
        let config = parse_avcc(&[1, 77, 0x40, 31, 0xFF, 0xE0, 0]).unwrap();
        assert_eq!((config.profile, config.level), (77, 31));
        assert_eq!(config.bit_depth, Some(8));
        assert_eq!(
            config.codec_string(FourCc::new(*b"avc1")).as_str(),
            "avc1.4D401F"
        );
    }

    /// High 10 reads the extension after skipping the parameter sets.
    #[test]
    fn avcc_high10_extension() {
        let mut body = vec![1, 110, 0, 51, 0xFF, 0xE1, 0, 2, 0xAA, 0xBB, 1, 0, 1, 0xCC];
        body.extend_from_slice(&[0xFC | 1, 0xF8 | 2, 0xF8 | 2, 0]);
        let config = parse_avcc(&body).unwrap();
        assert_eq!(config.bit_depth, Some(10));
        assert_eq!(config.chroma, Some(Chroma::Yuv420));
    }

    /// A high-profile record without the extension still parses, with unknown depth.
    #[test]
    fn avcc_high_without_extension() {
        let config = parse_avcc(&[1, 100, 0, 40, 0xFF, 0xE0, 0]).unwrap();
        assert_eq!(config.bit_depth, None);
        assert!(parse_avcc(&[1, 100]).is_err());
    }

    /// The fixed part of `hvcC` decodes into the Annex E codec string.
    #[test]
    fn hvcc_main10() {
        let mut body = vec![1, 0x02];
        body.extend_from_slice(&0x2000_0000_u32.to_be_bytes());
        body.extend_from_slice(&[0xB0, 0, 0, 0, 0, 0, 153, 0xF0, 0, 0xFC, 0xFD, 0xFA, 0xFA]);
        let config = parse_hvcc(&body).unwrap();
        assert_eq!(config.bit_depth, 10);
        assert_eq!(config.chroma, Some(Chroma::Yuv420));
        assert_eq!(
            config.codec_string(FourCc::new(*b"hvc1")).as_str(),
            "hvc1.2.4.L153.B0"
        );
        assert!(parse_hvcc(&body[..10]).is_err());
    }

    /// `av1C` bit fields: 8K main profile, 10-bit 4:2:0.
    #[test]
    fn av1c_fields() {
        // marker+version, profile 0 level 16, tier 0 high_bitdepth 1, subsampling 1/1.
        let config = parse_av1c(&[0x81, 16, 0b0100_1100, 0]).unwrap();
        assert_eq!(config.codec_string().as_str(), "av01.0.16M.10");
        assert_eq!(config.chroma, Chroma::Yuv420);
        let mono12 = parse_av1c(&[0x81, (2 << 5) | 8, 0b1111_0000, 0]).unwrap();
        assert_eq!((mono12.bit_depth, mono12.chroma), (12, Chroma::Monochrome));
        assert!(parse_av1c(&[0x01, 0, 0, 0]).is_err());
    }

    /// `dvcC` for profile 8 level 6 with RPU and an HDR10-compatible base layer.
    #[test]
    fn dovi_profile_8() {
        // profile(7)=8, level(6)=6, rpu=1, el=0, bl=1 → 0001000 000110 1 0 1
        let packed: u16 = (8 << 9) | (6 << 3) | 0b101;
        let mut body = vec![1, 0];
        body.extend_from_slice(&packed.to_be_bytes());
        body.push(1 << 4);
        let config = parse_dovi(&body).unwrap();
        assert_eq!((config.profile, config.level), (8, 6));
        assert!(config.rpu_present && config.bl_present && !config.el_present);
        assert_eq!(config.bl_compatibility_id, 1);
        assert_eq!(
            config.codec_string(FourCc::new(*b"hvc1")).as_str(),
            "dvh1.08.06"
        );
    }

    /// `nclx` carries the range flag, `nclc` does not, ICC profiles give nothing.
    #[test]
    fn colr_variants() {
        let pq = parse_colr(&[b'n', b'c', b'l', b'x', 0, 9, 0, 16, 0, 9, 0x80])
            .unwrap()
            .unwrap();
        assert_eq!(
            (pq.primaries, pq.transfer, pq.matrix, pq.full_range),
            (9, 16, 9, true)
        );
        let qt = parse_colr(&[b'n', b'c', b'l', b'c', 0, 1, 0, 1, 0, 1])
            .unwrap()
            .unwrap();
        assert!(!qt.full_range);
        assert_eq!(parse_colr(b"prof....").unwrap(), None);
        assert!(parse_colr(b"nclx\0\x09").is_err());
    }

    /// HDR static metadata and pixel aspect boxes.
    #[test]
    fn mdcv_clli_pasp_btrt() {
        let mut mdcv = vec![0; 16];
        mdcv.extend_from_slice(&10_000_000_u32.to_be_bytes());
        mdcv.extend_from_slice(&50_u32.to_be_bytes());
        let display = parse_mdcv(&mdcv).unwrap();
        assert_eq!(
            (display.max_luminance, display.min_luminance),
            (10_000_000, 50)
        );

        let light = parse_clli(&[0x03, 0xE8, 0x01, 0x90]).unwrap();
        assert_eq!((light.max_content, light.max_frame_average), (1000, 400));

        assert_eq!(parse_pasp(&[0, 0, 0, 1, 0, 0, 0, 1]).unwrap(), None);
        assert_eq!(parse_pasp(&[0, 0, 0, 4, 0, 0, 0, 3]).unwrap(), Some((4, 3)));

        let btrt = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0F, 0x42, 0x40];
        assert_eq!(parse_btrt(&btrt).unwrap(), Some(1_000_000));
    }

    /// Builds an `esds` body with the given OTI and decoder-specific info.
    fn esds(oti: u8, specific: &[u8]) -> Vec<u8> {
        let mut config = vec![oti, 0x15, 0, 0, 0, 0, 0, 0, 0];
        config.extend_from_slice(&128_000_u32.to_be_bytes());
        if !specific.is_empty() {
            config.push(0x05);
            config.push(u8::try_from(specific.len()).unwrap());
            config.extend_from_slice(specific);
        }
        let mut es = vec![
            0,
            1,
            0,
            0x04,
            0x80,
            0x80,
            0x80,
            u8::try_from(config.len()).unwrap(),
        ];
        es.extend_from_slice(&config);
        let mut body = vec![0, 0, 0, 0, 0x03, u8::try_from(es.len()).unwrap()];
        body.extend_from_slice(&es);
        body
    }

    /// AAC-LC stereo at 48 kHz, HE-AAC, escaped object types and MP3.
    #[test]
    fn esds_variants() {
        // AOT 2, index 3 (48 kHz), 2 channels: 00010 0011 0010 000
        let lc = parse_esds(&esds(0x40, &[0x11, 0x90])).unwrap();
        assert_eq!(lc.codec, AudioCodec::Aac { object_type: 2 });
        assert_eq!((lc.sample_rate, lc.channels), (Some(48_000), Some(2)));
        assert_eq!(lc.average_bitrate, Some(128_000));

        // Explicit HE-AAC: AOT 5, core index 6 (24 kHz), channels 6, extension index 3
        // (48 kHz), core AOT 2: 00101 0110 0110 0011 00010 → 0x2B 0x31 0x88.
        let he = parse_esds(&esds(0x40, &[0x2B, 0x31, 0x88])).unwrap();
        assert_eq!(he.codec.codec_string().as_str(), "mp4a.40.5");
        assert_eq!((he.channels, he.sample_rate), (Some(6), Some(48_000)));

        // Implicit HE-AAC (AudioToolbox): AAC-LC at 24 kHz stereo, GA config 000, then sync
        // extension 0x2B7, ext AOT 5, sbr 1, ext index 3 (48 kHz):
        // 00010 0110 0010 000 | 01010110111 00101 1 0011 → 0x13 0x10 0x56 0xE5 0x98
        let implicit = parse_esds(&esds(0x40, &[0x13, 0x10, 0x56, 0xE5, 0x98])).unwrap();
        assert_eq!(implicit.codec, AudioCodec::Aac { object_type: 5 });
        assert_eq!(implicit.sample_rate, Some(48_000));

        // AOT 31 escape + 10 → 42 (xHE-AAC): 11111 001010 0011 0010
        let xhe = parse_esds(&esds(0x40, &[0xF9, 0x46, 0x40])).unwrap();
        assert_eq!(xhe.codec, AudioCodec::Aac { object_type: 42 });

        let mp3 = parse_esds(&esds(0x6B, &[])).unwrap();
        assert_eq!(mp3.codec.codec_string().as_str(), "mp4a.6B");
        assert!(parse_esds(&[0, 0, 0, 0, 0x04, 0]).is_err());
    }

    /// AC-3 5.1: acmod 7 with LFE.
    #[test]
    fn dac3_channels() {
        // fscod 00, bsid 01000, bsmod 000, acmod 111, lfe 1, rest 0.
        assert_eq!(parse_dac3(&[0x10, 0x3C, 0x00]).unwrap(), 6);
    }

    /// E-AC-3 5.1 with and without the Atmos extension, and 7.1 via a dependent substream.
    #[test]
    fn dec3_channels_and_atmos() {
        // data_rate(13) num_ind_sub(3)=0 | fscod bsid res asvc bsmod | acmod=7 lfe=1 res num_dep=0 res
        let base = [0x00, 0x00, 0x20, 0x0F, 0x00];
        let plain = parse_dec3(&base).unwrap();
        assert_eq!((plain.channels, plain.atmos), (6, false));

        let mut atmos = base.to_vec();
        atmos.extend_from_slice(&[0x01, 0x10]);
        assert!(parse_dec3(&atmos).unwrap().atmos);

        // num_dep_sub = 1, chan_loc with Lrs/Rrs (second bit) → 5.1 + 2 = 8 channels.
        let seven_one = [0x00, 0x00, 0x20, 0x0F, 0x02, 0x80];
        assert_eq!(parse_dec3(&seven_one).unwrap().channels, 8);
    }

    /// Opus, FLAC and ALAC configurations.
    #[test]
    fn lossless_and_opus() {
        assert_eq!(parse_dops(&[0, 6, 0, 0]).unwrap(), 6);

        // STREAMINFO: rate 44100 (20 bits), channels-1 = 1, bps-1 = 15.
        let mut dfla = vec![0, 0, 0, 0, 0x80, 0, 0, 34];
        dfla.extend_from_slice(&[0; 10]);
        let packed: u32 = (44_100 << 12) | (1 << 9) | (15 << 4);
        dfla.extend_from_slice(&packed.to_be_bytes());
        dfla.extend_from_slice(&[0; 20]);
        let flac = parse_dfla(&dfla).unwrap();
        assert_eq!(
            (flac.sample_rate, flac.channels, flac.bit_depth),
            (44_100, 2, 16)
        );

        let mut alac = vec![0, 0, 0, 0, 0, 0, 0x10, 0, 0, 24, 40, 10, 14, 2, 0, 255];
        alac.extend_from_slice(&[0; 8]);
        alac.extend_from_slice(&96_000_u32.to_be_bytes());
        let info = parse_alac(&alac).unwrap();
        assert_eq!(
            (info.sample_rate, info.channels, info.bit_depth),
            (96_000, 2, 24)
        );
    }
}
