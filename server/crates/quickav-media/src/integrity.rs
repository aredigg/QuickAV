//! Integrity check for files arriving through the import folder (decision Q-IMP-3).
//!
//! The probe is lenient on purpose: it describes whatever a file contains so it can be
//! served, cuts boxes at the end of the file, and ignores codec configurations it cannot
//! read. Before a file is moved into the library, [`Probe::verify`] is strict instead. A
//! file is **damaged** when
//!
//! 1. the probe fails on it (structure, `moov` content);
//! 2. a top-level box claims to extend past the end of the file (an incomplete copy);
//! 3. a track's codec configuration is missing or unreadable (`avcC`, `hvcC`, `av1C`,
//!    `esds`, ALAC cookie);
//! 4. the sample table does not account for every sample, or a sample lies (partly) past
//!    the end of the file;
//! 5. a video sample's internal framing does not add up: the length-prefixed NAL units of
//!    AVC/HEVC, or the size-prefixed OBUs of AV1, must fill the sample exactly, with their
//!    forbidden bits clear.
//!
//! Nothing is decoded (QuickAV has no decoders): AAC and ALAC samples have no internal
//! framing to check, so for audio the check ends at 4. Only the few length bytes of each
//! NAL unit / OBU are read, so the check costs about one pass over the sample index.

use std::io;
use std::ops::ControlFlow;

use quickav_core::FourCc;

use crate::atom::{Atom, BoxHeader, find};
use crate::codec_config::{parse_alac, parse_av1c, parse_avcc, parse_esds, parse_hvcc};
use crate::error::ProbeError;
use crate::probe::{Probe, Probed};
use crate::sample_entry::{AUDIO_ENTRY_LEN, VISUAL_ENTRY_LEN};
use crate::sample_table::SampleTable;
use crate::source::ReadAt;

/// Why a file failed [`Probe::verify`].
#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    /// The file is not an MP4 (ISO base media) file at all.
    #[error("not an MP4 file")]
    NotMp4,
    /// The file is an MP4 file but damaged; the text says how.
    #[error("damaged: {0}")]
    Damaged(String),
    /// Reading the file failed; it may be fine (try again later).
    #[error("reading the file failed: {0}")]
    Io(#[from] io::Error),
}

impl VerifyError {
    /// Classifies a probe error: not an MP4, unreadable, or damaged.
    fn from_probe(error: ProbeError) -> Self {
        match error {
            ProbeError::NotMp4 => Self::NotMp4,
            ProbeError::Io(error) => Self::Io(error),
            ProbeError::MissingMoov => {
                Self::Damaged("no movie box (moov): the file is incomplete".to_owned())
            }
            other => Self::Damaged(other.to_string()),
        }
    }
}

/// Shorthand for a damaged-file error.
fn damaged(reason: impl Into<String>) -> VerifyError {
    VerifyError::Damaged(reason.into())
}

/// How the samples of a track are framed internally.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Framing {
    /// NAL units, each preceded by a big-endian length of this many bytes (AVC, HEVC).
    NalLength(u8),
    /// AV1 open bitstream units with size fields.
    Obu,
    /// No framing that can be checked without decoding (audio, text).
    Opaque,
}

/// Most top-level boxes walked (the probe's own limit is similar).
const MAX_TOP_LEVEL_BOXES: usize = 1_000_000;

impl Probe {
    /// Probes a file and checks that it is complete and intact (see the module
    /// documentation for what that covers).
    ///
    /// # Errors
    ///
    /// [`VerifyError::NotMp4`] for files that are not MP4, [`VerifyError::Damaged`] with
    /// a reason for damaged MP4 files, and [`VerifyError::Io`] when reading fails.
    pub fn verify<S: ReadAt + ?Sized>(&self, source: &S) -> Result<Probed, VerifyError> {
        let probed = self.probe_full(source).map_err(VerifyError::from_probe)?;
        let length = source.len()?;
        if let Some((offset, size)) = check_top_level(source, length)? {
            let body = source.read_vec_at(offset, size)?;
            let moov = Atom {
                kind: FourCc::new(*b"moov"),
                body: &body,
                offset,
            };
            for trak in moov.children().map_while(Result::ok) {
                if trak.kind.0 == *b"trak" {
                    check_track(source, length, &trak)?;
                }
            }
        }
        Ok(probed)
    }
}

/// Walks the top-level boxes: none may extend past the end of the file. Returns the body
/// offset and length of the `moov` box.
fn check_top_level<S: ReadAt + ?Sized>(
    source: &S,
    length: u64,
) -> Result<Option<(u64, u64)>, VerifyError> {
    let mut offset = 0_u64;
    let mut moov = None;
    let mut boxes = 0_usize;
    let mut header_buf = [0_u8; BoxHeader::MAX_LEN];
    while offset + 8 <= length {
        boxes += 1;
        if boxes > MAX_TOP_LEVEL_BOXES {
            return Err(damaged("too many top-level boxes"));
        }
        let available = usize::try_from((length - offset).min(BoxHeader::MAX_LEN as u64))
            .unwrap_or(BoxHeader::MAX_LEN);
        let header_bytes = &mut header_buf[..available];
        source.read_exact_at(header_bytes, offset)?;
        let Ok(header) = BoxHeader::parse(header_bytes) else {
            // Trailing bytes after a complete movie are tolerated, as by the probe.
            break;
        };
        let size = header.size.unwrap_or(length - offset);
        if size > length - offset {
            return Err(damaged(format!(
                "the file ends inside its {} box (incomplete copy)",
                header.kind
            )));
        }
        if header.kind.0 == *b"moov" && moov.is_none() {
            moov = Some((offset + header.header_len, size - header.header_len));
        }
        offset += size;
    }
    Ok(moov)
}

/// Checks one track: codec configuration, sample locations and video framing.
fn check_track<S: ReadAt + ?Sized>(
    source: &S,
    length: u64,
    trak: &Atom<'_>,
) -> Result<(), VerifyError> {
    let Some(stbl) = trak
        .child(*b"mdia")
        .and_then(|mdia| mdia.child(*b"minf"))
        .and_then(|minf| minf.child(*b"stbl"))
    else {
        return Ok(());
    };
    let framing = match stbl
        .child(*b"stsd")
        .and_then(|stsd| stsd.children_after(8).map_while(Result::ok).next())
    {
        Some(entry) => check_entry(&entry)?,
        None => Framing::Opaque,
    };
    let table = SampleTable::parse(&stbl).map_err(|error| damaged(error.to_string()))?;
    if table.sample_count == 0 {
        // Fragmented files keep their samples in movie fragments; their boxes were checked
        // by the top-level walk.
        return Ok(());
    }
    let visited = table.visit_locations(|offset, size| {
        match check_sample(source, length, offset, size, framing) {
            Ok(()) => ControlFlow::Continue(()),
            Err(error) => ControlFlow::Break(error),
        }
    });
    match visited {
        ControlFlow::Break(error) => Err(error),
        ControlFlow::Continue(located) if located < table.sample_count => {
            Err(damaged("the sample table does not locate every sample"))
        }
        ControlFlow::Continue(_) => Ok(()),
    }
}

/// Checks the codec configuration of a sample entry and returns the sample framing.
fn check_entry(entry: &Atom<'_>) -> Result<Framing, VerifyError> {
    let visual = || entry.children_after(VISUAL_ENTRY_LEN);
    let config = |kind: [u8; 4], name: &str| {
        find(visual(), kind)
            .ok_or_else(|| damaged(format!("{name} track without {}", FourCc::new(kind))))
    };
    match &entry.kind.0 {
        b"avc1" | b"avc3" | b"dva1" | b"dvav" => {
            let avcc = config(*b"avcC", "H.264")?;
            parse_avcc(avcc.body).map_err(|error| damaged(format!("avcC: {error}")))?;
            nal_framing(avcc.body.get(4).map(|byte| (byte & 3) + 1), "avcC")
        }
        b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => {
            let hvcc = config(*b"hvcC", "HEVC")?;
            parse_hvcc(hvcc.body).map_err(|error| damaged(format!("hvcC: {error}")))?;
            nal_framing(hvcc.body.get(21).map(|byte| (byte & 3) + 1), "hvcC")
        }
        b"av01" | b"dav1" => {
            let av1c = config(*b"av1C", "AV1")?;
            parse_av1c(av1c.body).map_err(|error| damaged(format!("av1C: {error}")))?;
            Ok(Framing::Obu)
        }
        b"mp4a" => {
            let esds =
                audio_child(entry, *b"esds").ok_or_else(|| damaged("AAC track without esds"))?;
            parse_esds(&esds).map_err(|error| damaged(format!("esds: {error}")))?;
            Ok(Framing::Opaque)
        }
        b"alac" => {
            let cookie = audio_child(entry, *b"alac")
                .ok_or_else(|| damaged("ALAC track without its configuration"))?;
            parse_alac(&cookie).map_err(|error| damaged(format!("alac: {error}")))?;
            Ok(Framing::Opaque)
        }
        _ => Ok(Framing::Opaque),
    }
}

/// Turns a NAL length size from a configuration record into a framing; only 1, 2 and 4
/// bytes are valid.
fn nal_framing(size: Option<u8>, record: &str) -> Result<Framing, VerifyError> {
    match size {
        Some(size @ (1 | 2 | 4)) => Ok(Framing::NalLength(size)),
        _ => Err(damaged(format!("{record}: invalid NAL length size"))),
    }
}

/// Returns the body of a child box of an audio sample entry, looking inside a QuickTime
/// `wave` box too.
fn audio_child(entry: &Atom<'_>, kind: [u8; 4]) -> Option<Vec<u8>> {
    let version = entry
        .body
        .get(8..10)
        .map_or(0, |bytes| u16::from_be_bytes([bytes[0], bytes[1]]));
    let children_at = match version {
        1 => AUDIO_ENTRY_LEN + 16,
        2 => AUDIO_ENTRY_LEN + 36,
        _ => AUDIO_ENTRY_LEN,
    };
    let children = entry.children_after(children_at);
    if let Some(child) = find(children.clone(), kind) {
        return Some(child.body.to_vec());
    }
    find(children, *b"wave")
        .and_then(|wave| find(wave.children(), kind))
        .map(|child| child.body.to_vec())
}

/// Checks that one sample lies inside the file and, for video, that its framing adds up.
fn check_sample<S: ReadAt + ?Sized>(
    source: &S,
    length: u64,
    offset: u64,
    size: u32,
    framing: Framing,
) -> Result<(), VerifyError> {
    let end = offset.saturating_add(u64::from(size));
    if end > length {
        return Err(damaged(
            "sample data runs past the end of the file (incomplete copy)",
        ));
    }
    match framing {
        Framing::Opaque => Ok(()),
        Framing::NalLength(prefix) => check_nal_units(source, offset, end, prefix),
        Framing::Obu => check_obus(source, offset, end),
    }
}

/// Walks the length-prefixed NAL units of one sample.
fn check_nal_units<S: ReadAt + ?Sized>(
    source: &S,
    start: u64,
    end: u64,
    prefix: u8,
) -> Result<(), VerifyError> {
    let prefix = u64::from(prefix);
    let mut position = start;
    let mut header = [0_u8; 5];
    while position < end {
        if position + prefix + 1 > end {
            return Err(damaged("a video sample ends inside a NAL unit header"));
        }
        let bytes = &mut header[..=usize::try_from(prefix).unwrap_or(4)];
        source.read_exact_at(bytes, position)?;
        let unit_length = bytes[..bytes.len() - 1]
            .iter()
            .fold(0_u64, |value, &byte| (value << 8) | u64::from(byte));
        if unit_length == 0 {
            return Err(damaged("a video sample contains an empty NAL unit"));
        }
        if bytes[bytes.len() - 1] & 0x80 != 0 {
            return Err(damaged("a NAL unit has its forbidden bit set"));
        }
        position += prefix + unit_length;
        if position > end {
            return Err(damaged("a NAL unit runs past the end of its sample"));
        }
    }
    Ok(())
}

/// Walks the OBUs of one AV1 sample.
fn check_obus<S: ReadAt + ?Sized>(source: &S, start: u64, end: u64) -> Result<(), VerifyError> {
    let mut position = start;
    while position < end {
        // Header (1), extension (1) and a size field of at most 8 bytes.
        let available = usize::try_from((end - position).min(10)).unwrap_or(10);
        let mut bytes = [0_u8; 10];
        source.read_exact_at(&mut bytes[..available], position)?;
        let header = bytes[0];
        if header & 0x80 != 0 {
            return Err(damaged("an AV1 OBU has its forbidden bit set"));
        }
        let header_len = if header & 0x04 != 0 { 2 } else { 1 };
        if header & 0x02 == 0 {
            // No size field: the OBU fills the rest of the sample.
            return Ok(());
        }
        let (size, size_len) = leb128(&bytes[header_len.min(available)..available])
            .ok_or_else(|| damaged("an AV1 OBU has an unreadable size"))?;
        position = position
            .saturating_add((header_len + size_len) as u64)
            .saturating_add(size);
        if position > end {
            return Err(damaged("an AV1 OBU runs past the end of its sample"));
        }
    }
    Ok(())
}

/// Decodes an unsigned LEB128 number (at most 8 bytes, as AV1 allows); returns the value
/// and the number of bytes used.
fn leb128(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0_u64;
    for (index, &byte) in bytes.iter().take(8).enumerate() {
        value |= u64::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, index + 1));
        }
    }
    None
}

/// Tests with the committed fixtures and damaged copies made from them.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a panic is the test failure")]

    use super::{Framing, VerifyError, check_entry, leb128};
    use crate::atom::Atom;
    use crate::probe::Probe;
    use crate::sample_table::SampleTable;
    use quickav_core::FourCc;
    use std::ops::ControlFlow;
    use std::path::PathBuf;

    /// Reads a fixture.
    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name),
        )
        .unwrap()
    }

    /// The verdict for a byte buffer.
    fn verify(bytes: &[u8]) -> Result<(), VerifyError> {
        Probe::default().verify(bytes).map(|_| ())
    }

    /// Asserts that a buffer is reported as damaged.
    fn assert_damaged(bytes: &[u8], what: &str) {
        match verify(bytes) {
            Err(VerifyError::Damaged(_)) => {}
            other => panic!("{what}: expected damaged, got {other:?}"),
        }
    }

    /// The offset of the first sample of the first track with the given framing.
    fn first_sample(bytes: &[u8], wanted: fn(Framing) -> bool) -> usize {
        let mut offset = 0_usize;
        while offset + 8 <= bytes.len() {
            let size = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
            if &bytes[offset + 4..offset + 8] == b"moov" {
                let moov = Atom {
                    kind: FourCc::new(*b"moov"),
                    body: &bytes[offset + 8..offset + size],
                    offset: (offset + 8) as u64,
                };
                for trak in moov
                    .children()
                    .map_while(Result::ok)
                    .filter(|atom| atom.kind.0 == *b"trak")
                {
                    let stbl = trak
                        .child(*b"mdia")
                        .and_then(|a| a.child(*b"minf"))
                        .and_then(|a| a.child(*b"stbl"))
                        .unwrap();
                    let entry = stbl
                        .child(*b"stsd")
                        .and_then(|stsd| stsd.children_after(8).map_while(Result::ok).next())
                        .unwrap();
                    if wanted(check_entry(&entry).unwrap()) {
                        let table = SampleTable::parse(&stbl).unwrap();
                        let mut first = None;
                        let _ = table.visit_locations(|offset, _| {
                            first = Some(usize::try_from(offset).unwrap());
                            ControlFlow::Break(())
                        });
                        return first.unwrap();
                    }
                }
            }
            offset += size;
        }
        panic!("no such track");
    }

    /// Every committed MP4 fixture is intact.
    #[test]
    fn intact_fixtures_pass() {
        for name in [
            "movie_h264_aac.mp4",
            "show_episode_hevc.mp4",
            "av1_aac.mp4",
            "music_alac.m4a",
            "movie_two_audio.mp4",
            "vidl_episode.m4v",
            "hdr10_8k_hevc_eac3.mp4",
            "fragmented.mp4",
            "audio_ac3.mp4",
            "audio_flac.mp4",
            "audio_opus.mp4",
        ] {
            assert!(
                verify(&fixture(name)).is_ok(),
                "{name}: {:?}",
                verify(&fixture(name))
            );
        }
    }

    /// Files that are not MP4 at all are told apart from damaged ones.
    #[test]
    fn not_mp4() {
        for bytes in [
            fixture("not_mp4.txt"),
            Vec::new(),
            vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1],
        ] {
            assert!(matches!(verify(&bytes), Err(VerifyError::NotMp4)));
        }
    }

    /// An incomplete copy is damaged for every codec: cut in the middle, or just short of
    /// the end.
    #[test]
    fn truncated_files_are_damaged() {
        for name in [
            "movie_h264_aac.mp4",
            "show_episode_hevc.mp4",
            "av1_aac.mp4",
            "music_alac.m4a",
            "fragmented.mp4",
        ] {
            let bytes = fixture(name);
            assert_damaged(&bytes[..bytes.len() * 6 / 10], &format!("{name} at 60 %"));
            assert_damaged(
                &bytes[..bytes.len() - 64],
                &format!("{name} minus 64 bytes"),
            );
        }
    }

    /// A missing codec configuration is damage (AVC, HEVC, AV1, AAC, ALAC).
    #[test]
    fn missing_codec_configuration_is_damage() {
        for (name, record) in [
            ("movie_h264_aac.mp4", b"avcC"),
            ("show_episode_hevc.mp4", b"hvcC"),
            ("av1_aac.mp4", b"av1C"),
            ("movie_h264_aac.mp4", b"esds"),
            ("music_alac.m4a", b"alac"),
        ] {
            let mut bytes = fixture(name);
            // The configuration box is the last occurrence of its type (`alac` is also the
            // sample entry's type, which comes first).
            let at = bytes
                .windows(4)
                .rposition(|window| window == record)
                .unwrap();
            bytes[at..at + 4].copy_from_slice(b"xxxx");
            assert_damaged(
                &bytes,
                &format!("{name} without {}", String::from_utf8_lossy(record)),
            );
        }
    }

    /// Corrupted framing of the first video sample is damage (AVC, HEVC, AV1).
    #[test]
    fn broken_video_framing_is_damage() {
        for name in ["movie_h264_aac.mp4", "show_episode_hevc.mp4"] {
            let bytes = fixture(name);
            let at = first_sample(&bytes, |framing| matches!(framing, Framing::NalLength(4)));
            let mut huge = bytes.clone();
            huge[at..at + 4].copy_from_slice(&0x7FFF_FFFF_u32.to_be_bytes());
            assert_damaged(&huge, &format!("{name} with an oversized NAL unit"));
            let mut forbidden = bytes;
            forbidden[at + 4] |= 0x80;
            assert_damaged(&forbidden, &format!("{name} with the forbidden bit"));
        }
        let bytes = fixture("av1_aac.mp4");
        let at = first_sample(&bytes, |framing| framing == Framing::Obu);
        let mut forbidden = bytes.clone();
        forbidden[at] |= 0x80;
        assert_damaged(&forbidden, "AV1 with the forbidden bit");
        let mut oversized = bytes;
        // The first OBU (temporal delimiter) has a one-byte size; make it far too large.
        oversized[at + 1] = 0x7F;
        assert_damaged(&oversized, "AV1 with an oversized OBU");
    }

    /// LEB128 sizes as used by AV1.
    #[test]
    fn leb128_values() {
        assert_eq!(leb128(&[0x00]), Some((0, 1)));
        assert_eq!(leb128(&[0x7F]), Some((127, 1)));
        assert_eq!(leb128(&[0x80, 0x01]), Some((128, 2)));
        assert_eq!(leb128(&[0x80; 8]), None);
    }
}
