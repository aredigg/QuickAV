//! The boxes of fragmented MP4: a track's initialization segment and the header of a segment.

use crate::atom::{Atom, Atoms};
use crate::error::{ProbeError, Result};

/// `tfhd` flag: offsets count from the start of the `moof` box.
const DEFAULT_BASE_IS_MOOF: u32 = 0x02_0000;
/// `trun` flags: a data offset, and duration, size, flags and composition offset per sample.
const TRUN_FLAGS: u32 = 0x1 | 0x100 | 0x200 | 0x400 | 0x800;
/// Sample flags of a sample that can be decoded on its own.
const SYNC: u32 = 0x0200_0000;
/// Sample flags of a sample that needs others.
const NOT_SYNC: u32 = 0x0101_0000;

/// What the header of a segment says about a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// Duration in the track's units.
    pub(super) duration: u32,
    /// Length in bytes.
    pub(super) size: u32,
    /// Whether it can be decoded on its own.
    pub(super) sync: bool,
    /// Presentation time minus decode time.
    pub(super) shift: i32,
}

/// Adds a box whose content `fill` writes.
fn put(
    out: &mut Vec<u8>,
    kind: [u8; 4],
    fill: impl FnOnce(&mut Vec<u8>) -> Result<()>,
) -> Result<()> {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&kind);
    fill(out)?;
    let size = u32::try_from(out.len() - start).map_err(|_| ProbeError::Malformed("box size"))?;
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
    Ok(())
}

/// Adds a box of 32-bit numbers.
fn put_numbers(out: &mut Vec<u8>, kind: [u8; 4], numbers: &[u32]) -> Result<()> {
    put(out, kind, |out| {
        out.extend(numbers.iter().flat_map(|number| number.to_be_bytes()));
        Ok(())
    })
}

/// The initialization segment of one track: how to decode it, without any samples. The codec
/// configuration, size, colour and language are copied from the file. `first` is the time in
/// the track that is heard first, when the segments' times do not have it applied: encoders
/// put some silence before the sound. Apple's players otherwise assume that of their own
/// encoder, which put the sound 44 ms off. For AAC they believe the mark only when the track
/// also says how many packets a jump must decode before the sound is right (`roll`).
pub(super) fn initialization(
    mvhd: &Atom<'_>,
    trak: &Atom<'_>,
    track: u32,
    first: Option<u32>,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    put(&mut out, *b"ftyp", |out| {
        out.extend_from_slice(b"iso6\0\0\0\x01iso6mp41");
        Ok(())
    })?;
    put(&mut out, *b"moov", |out| {
        put(out, *b"mvhd", |out| {
            put_header(out, mvhd.body, 16);
            Ok(())
        })?;
        put(out, *b"trak", |out| copy_track(trak, first, out))?;
        put(out, *b"mvex", |out| {
            put_numbers(out, *b"trex", &[0, track, 1, 0, 0, 0])
        })
    })?;
    Ok(out)
}

/// Adds the content of a header box with a duration of zero: there are no samples yet, and
/// players add what the segments have. `at` is where the duration is when times have 32 bits.
fn put_header(out: &mut Vec<u8>, body: &[u8], at: usize) {
    let long = body.first() == Some(&1);
    let duration = if long { at + 8..at + 16 } else { at..at + 4 };
    let start = out.len();
    out.extend_from_slice(body);
    if let Some(duration) = out[start..].get_mut(duration) {
        duration.fill(0);
    }
}

/// Copies what describes a track, with empty sample tables and its start mark.
fn copy_track(container: &Atom<'_>, first: Option<u32>, out: &mut Vec<u8>) -> Result<()> {
    for atom in Atoms::new(container.body, 0) {
        let atom = atom?;
        match &atom.kind.0 {
            b"mdia" | b"minf" => put(out, atom.kind.0, |out| copy_track(&atom, first, out))?,
            b"stbl" => put(out, *b"stbl", |out| {
                copy_track(&atom, first, out)?;
                put_numbers(out, *b"stts", &[0; 2])?;
                put_numbers(out, *b"stsc", &[0; 2])?;
                put_numbers(out, *b"stsz", &[0; 3])?;
                put_numbers(out, *b"stco", &[0; 2])?;
                if first.is_some() && is_aac(&atom) {
                    put(out, *b"sgpd", |out| {
                        // Version 1, entries of 2 bytes, one entry: -1.
                        out.extend_from_slice(b"\x01\0\0\0roll\0\0\0\x02\0\0\0\x01\xff\xff");
                        Ok(())
                    })?;
                    put(out, *b"sbgp", |out| {
                        out.extend_from_slice(b"\0\0\0\0roll\0\0\0\0");
                        Ok(())
                    })?;
                }
                Ok(())
            })?,
            b"tkhd" => {
                put(out, *b"tkhd", |out| {
                    put_header(out, atom.body, 20);
                    Ok(())
                })?;
                if let Some(first) = first {
                    put(out, *b"edts", |out| {
                        put_numbers(out, *b"elst", &[0, 1, 0, first, 0x1_0000])
                    })?;
                }
            }
            b"mdhd" => put(out, *b"mdhd", |out| {
                put_header(out, atom.body, 16);
                Ok(())
            })?,
            b"hdlr" | b"elng" | b"vmhd" | b"smhd" | b"nmhd" | b"dinf" | b"stsd" => {
                put(out, atom.kind.0, |out| {
                    out.extend_from_slice(atom.body);
                    Ok(())
                })?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether the samples a sample table describes are AAC.
fn is_aac(stbl: &Atom<'_>) -> bool {
    stbl.child(*b"stsd")
        .is_some_and(|stsd| stsd.body.get(12..16) == Some(b"mp4a"))
}

/// The header of a segment: `moof`, and the start of the `mdat` box its samples follow in.
pub(super) fn segment_header(
    track: u32,
    number: u32,
    start: u64,
    entries: &[Entry],
) -> Result<Vec<u8>> {
    let too_large = || ProbeError::Malformed("segment size");
    let media: u64 = entries.iter().map(|entry| u64::from(entry.size)).sum();
    let media = u32::try_from(media + 8).map_err(|_| too_large())?;
    let count = u32::try_from(entries.len()).map_err(|_| too_large())?;
    let mut out = Vec::with_capacity(entries.len() * 16 + 128);
    let mut offset_at = 0;
    put(&mut out, *b"moof", |out| {
        put_numbers(out, *b"mfhd", &[0, number.saturating_add(1)])?;
        put(out, *b"traf", |out| {
            put_numbers(out, *b"tfhd", &[DEFAULT_BASE_IS_MOOF, track])?;
            put(out, *b"tfdt", |out| {
                out.extend_from_slice(&[1, 0, 0, 0]);
                out.extend_from_slice(&start.to_be_bytes());
                Ok(())
            })?;
            put(out, *b"trun", |out| {
                // Version 1: composition offsets may be negative.
                out.extend_from_slice(&(1 << 24 | TRUN_FLAGS).to_be_bytes());
                out.extend_from_slice(&count.to_be_bytes());
                offset_at = out.len();
                out.extend_from_slice(&[0; 4]);
                for entry in entries {
                    let flags = if entry.sync { SYNC } else { NOT_SYNC };
                    for number in [
                        entry.duration,
                        entry.size,
                        flags,
                        entry.shift.cast_unsigned(),
                    ] {
                        out.extend_from_slice(&number.to_be_bytes());
                    }
                }
                Ok(())
            })
        })
    })?;
    let offset = u32::try_from(out.len() + 8).map_err(|_| too_large())?;
    out[offset_at..offset_at + 4].copy_from_slice(&offset.to_be_bytes());
    out.extend_from_slice(&media.to_be_bytes());
    out.extend_from_slice(b"mdat");
    Ok(out)
}
