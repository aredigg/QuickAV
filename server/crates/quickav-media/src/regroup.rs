//! Regrouping of finely interleaved files while they are streamed.
//!
//! Many MP4 files switch between picture and sound for every frame. Apple's player loses the
//! sound of such files over `AirPlay`: it reads the sound minutes ahead once and never again.
//! With the same samples in groups of half a second it keeps reading. [`Regrouped`] presents a
//! file in that order without touching or copying it: the length, every box and every sample
//! stay the same; only the order of the chunks inside `mdat` and their offsets in
//! `stco`/`co64` differ.

use std::io;

use crate::atom::{Atom, BoxHeader};
use crate::error::{ProbeError, Result};
use crate::probe::ProbeLimits;
use crate::sample_table::SampleTable;
use crate::source::ReadAt;

/// Groups per second of media (groups of half a second).
const GROUPS_PER_SECOND: u64 = 2;

/// Files whose picture and sound alternate more often than this per second are regrouped.
const MAX_SWITCHES_PER_SECOND: u64 = 5;

/// Largest part of the source read at once to fill a buffer from scattered chunks.
const MAX_SPAN: u64 = 4 * 1024 * 1024;

/// One chunk of a track.
#[derive(Clone, Copy, Debug)]
struct Chunk {
    /// The half-second group its first sample belongs to.
    group: u64,
    /// Picture (0), sound (1) or other data (2): the order within a group.
    kind: u8,
    /// Offset in the source.
    offset: u64,
    /// Length in bytes.
    length: u64,
    /// Where its entry of `stco`/`co64` is, from the start of the `moov` body.
    entry: usize,
    /// Whether the entry has 64 bits.
    wide: bool,
}

/// A run of bytes that is contiguous in the source and in the regrouped file. It ends where
/// the next one starts.
#[derive(Clone, Copy, Debug)]
struct Run {
    /// Offset in the regrouped file.
    at: u64,
    /// Offset in the source.
    from: u64,
}

/// The regrouped order of one file (see the module documentation).
#[derive(Clone, Debug)]
pub struct Regrouped {
    /// Length of the file, in bytes.
    length: u64,
    /// Offset of the `moov` body.
    moov_at: u64,
    /// The `moov` body with the new chunk offsets.
    moov: Vec<u8>,
    /// All bytes of the file in their new order, without gaps from offset 0.
    runs: Vec<Run>,
}

impl Regrouped {
    /// Works out the regrouped order of a file, or `None` when the file is fine as it is or
    /// cannot be regrouped safely: no picture or no sound, long groups already, fragmented,
    /// media in several `mdat` boxes, or tables that do not add up.
    ///
    /// # Errors
    ///
    /// I/O errors of the source, and errors for damaged boxes.
    pub fn plan<S: ReadAt + ?Sized>(source: &S, limits: ProbeLimits) -> Result<Option<Self>> {
        let length = source.len()?;
        let Some((moov_at, moov, media)) = locate(source, length, limits)? else {
            return Ok(None);
        };
        let Some(mut chunks) = chunks(moov_at, &moov, limits)? else {
            return Ok(None);
        };
        chunks.sort_unstable_by_key(|chunk| chunk.offset);
        if !alternates_often(&chunks) {
            return Ok(None);
        }
        // Everything in the media box that is no chunk, so no byte is lost.
        let mut unused = Vec::new();
        let mut end = media.0;
        for chunk in &chunks {
            if chunk.offset < end {
                return Ok(None); // Shared or misplaced data.
            }
            if chunk.offset > end {
                unused.push((end, chunk.offset - end));
            }
            let Some(next) = chunk.offset.checked_add(chunk.length) else {
                return Ok(None);
            };
            end = next;
        }
        if end > media.1 {
            return Ok(None);
        }
        // The rest of the media box stays where it is, after the last chunk.
        let rest = end;

        chunks.sort_by_key(|chunk| (chunk.group, chunk.kind, chunk.offset));
        let mut moov = moov;
        let mut runs = vec![Run { at: 0, from: 0 }];
        let mut at = media.0;
        for chunk in &chunks {
            push(&mut runs, at, chunk.offset);
            if chunk.wide {
                moov[chunk.entry..chunk.entry + 8].copy_from_slice(&at.to_be_bytes());
            } else {
                let Ok(narrow) = u32::try_from(at) else {
                    return Ok(None);
                };
                moov[chunk.entry..chunk.entry + 4].copy_from_slice(&narrow.to_be_bytes());
            }
            at += chunk.length;
        }
        for (from, size) in unused {
            push(&mut runs, at, from);
            at += size;
        }
        push(&mut runs, rest, rest);
        Ok(Some(Self {
            length,
            moov_at,
            moov,
            runs,
        }))
    }

    /// The length of the file, the same as the source's.
    #[must_use]
    pub const fn len(&self) -> u64 {
        self.length
    }

    /// Whether the file is empty (it never is).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Fills `buf` with the bytes of the regrouped file from `offset`; `source` is the file
    /// the order was worked out for.
    ///
    /// # Errors
    ///
    /// Fails at the end of the file, and with the I/O errors of the source.
    pub fn read_exact_at<S: ReadAt + ?Sized>(
        &self,
        source: &S,
        buf: &mut [u8],
        offset: u64,
    ) -> io::Result<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&end| end <= self.length)
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        if buf.is_empty() {
            return Ok(());
        }
        // The parts of the source that make up the buffer, in order: (from, length).
        let first = self.runs.partition_point(|run| run.at <= offset) - 1;
        let mut parts = Vec::new();
        for (index, run) in self.runs.iter().enumerate().skip(first) {
            if run.at >= end {
                break;
            }
            let run_end = self.runs.get(index + 1).map_or(self.length, |next| next.at);
            let start = run.at.max(offset);
            parts.push((run.from + (start - run.at), run_end.min(end) - start));
        }
        read_parts(source, buf, &parts)?;

        // The offsets in `moov` are the new ones.
        let moov_end = self.moov_at + self.moov.len() as u64;
        let (from, to) = (offset.max(self.moov_at), end.min(moov_end));
        if from < to {
            let target = index(from - offset)?..index(to - offset)?;
            let patched = index(from - self.moov_at)?..index(to - self.moov_at)?;
            buf[target].copy_from_slice(&self.moov[patched]);
        }
        Ok(())
    }
}

/// Reads parts of the source one after another into `buf`. Regrouped chunks are close
/// together in the source, so the area around them is read once when it is small.
fn read_parts<S: ReadAt + ?Sized>(
    source: &S,
    buf: &mut [u8],
    parts: &[(u64, u64)],
) -> io::Result<()> {
    let low = parts.iter().map(|part| part.0).min().unwrap_or(0);
    let high = parts.iter().map(|part| part.0 + part.1).max().unwrap_or(0);
    let span = high - low;
    let area = if parts.len() > 1 && span <= MAX_SPAN.min(4 * buf.len() as u64) {
        let mut area = vec![0; index(span)?];
        source.read_exact_at(&mut area, low)?;
        Some(area)
    } else {
        None
    };
    let mut rest = buf;
    for &(from, length) in parts {
        let (part, after) = rest.split_at_mut(index(length)?);
        match &area {
            Some(area) => {
                let start = index(from - low)?;
                part.copy_from_slice(&area[start..start + part.len()]);
            }
            None => source.read_exact_at(part, from)?,
        }
        rest = after;
    }
    Ok(())
}

/// Converts a length that fits in memory.
fn index(value: u64) -> io::Result<usize> {
    usize::try_from(value).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// Adds a run, joining it to the last one when they are contiguous.
fn push(runs: &mut Vec<Run>, at: u64, from: u64) {
    if let Some(last) = runs.last_mut() {
        if last.at == at {
            last.from = from;
            return;
        }
        if last.from + (at - last.at) == from {
            return;
        }
    }
    runs.push(Run { at, from });
}

/// The offset and content of the `moov` body, and the start and end of the media.
type Located = (u64, Vec<u8>, (u64, u64));

/// Finds the `moov` body and the only `mdat` body with any content.
fn locate<S: ReadAt + ?Sized>(
    source: &S,
    length: u64,
    limits: ProbeLimits,
) -> Result<Option<Located>> {
    let (mut moov, mut media) = (None, None);
    let mut offset = 0;
    for _ in 0..limits.max_top_level_boxes {
        if length - offset < 8 {
            break;
        }
        let mut buf = [0; BoxHeader::MAX_LEN];
        let available = index((length - offset).min(BoxHeader::MAX_LEN as u64))?;
        source.read_exact_at(&mut buf[..available], offset)?;
        let header = BoxHeader::parse(&buf[..available])?;
        let size = header.size.unwrap_or(length - offset);
        if size > length - offset {
            return Ok(None);
        }
        let (start, end) = (offset + header.header_len, offset + size);
        match &header.kind.0 {
            b"moof" => return Ok(None),
            b"mdat" if end > start => {
                if media.replace((start, end)).is_some() {
                    return Ok(None);
                }
            }
            b"moov" => {
                if end - start > limits.max_moov_size {
                    return Err(ProbeError::MoovTooLarge {
                        size: end - start,
                        limit: limits.max_moov_size,
                    });
                }
                let mut body = vec![0; index(end - start)?];
                source.read_exact_at(&mut body, start)?;
                if moov.replace((start, body)).is_some() {
                    return Ok(None);
                }
            }
            _ => {}
        }
        offset = end;
    }
    Ok(moov
        .zip(media)
        .map(|((start, body), media)| (start, body, media)))
}

/// Lists the chunks of all tracks, or `None` when the tables do not add up or the file is
/// fragmented.
fn chunks(moov_at: u64, moov: &[u8], limits: ProbeLimits) -> Result<Option<Vec<Chunk>>> {
    let movie = Atom {
        kind: quickav_core::FourCc::new(*b"moov"),
        body: moov,
        offset: moov_at,
    };
    let mut chunks = Vec::new();
    let mut tracks = 0;
    for atom in movie.children() {
        let atom = atom?;
        if atom.kind.0 == *b"mvex" {
            return Ok(None);
        }
        if atom.kind.0 != *b"trak" {
            continue;
        }
        tracks += 1;
        if tracks > limits.max_tracks || track_chunks(&atom, moov_at, &mut chunks)?.is_none() {
            return Ok(None);
        }
    }
    Ok(Some(chunks))
}

/// Adds the chunks of one track; `None` when its tables do not add up.
fn track_chunks(trak: &Atom<'_>, moov_at: u64, chunks: &mut Vec<Chunk>) -> Result<Option<()>> {
    let Some(mdia) = trak.child(*b"mdia") else {
        return Ok(None);
    };
    let (Some(mdhd), Some(hdlr), Some(stbl)) = (
        mdia.child(*b"mdhd"),
        mdia.child(*b"hdlr"),
        mdia.child(*b"minf").and_then(|minf| minf.child(*b"stbl")),
    ) else {
        return Ok(None);
    };
    // Encrypted media has offsets of its own.
    if stbl.child(*b"saio").is_some() {
        return Ok(None);
    }
    let mut reader = mdhd.reader("mdhd");
    let (version, _) = reader.full_box_header()?;
    reader.versioned_u64(version)?;
    reader.versioned_u64(version)?;
    let timescale = u64::from(reader.u32()?);
    let mut reader = hdlr.reader("hdlr");
    reader.skip(8)?;
    let kind = match &reader.fourcc()?.0 {
        b"vide" => 0,
        b"soun" => 1,
        _ => 2,
    };
    let (Some((offsets, wide)), true) = (
        stbl.child(*b"co64")
            .map(|atom| (atom, true))
            .or_else(|| stbl.child(*b"stco").map(|atom| (atom, false))),
        timescale > 0,
    ) else {
        return Ok(None);
    };
    let entries = index(offsets.offset - moov_at)? + 8;
    let table = SampleTable::parse(&stbl)?;

    let mut sizes = table.sizes.iter();
    let mut times = table.time_to_sample.iter();
    let (mut left, mut delta) = (0_u32, 0_u32); // of the current `stts` run
    let (mut time, mut samples, mut run) = (0_u64, 0_u64, 0_usize);
    for (number, &offset) in table.chunk_offsets.iter().enumerate() {
        while table
            .sample_to_chunk
            .get(run + 1)
            .is_some_and(|next| u64::from(next.0) <= number as u64 + 1)
        {
            run += 1;
        }
        let Some(&(_, count)) = table.sample_to_chunk.get(run) else {
            return Ok(None);
        };
        samples += u64::from(count);
        if count == 0 || samples > u64::from(table.sample_count) {
            return Ok(None);
        }
        let group = time.saturating_mul(GROUPS_PER_SECOND) / timescale;
        let length = if let Some(size) = table.constant_size {
            u64::from(size) * u64::from(count)
        } else {
            sizes
                .by_ref()
                .take(count as usize)
                .map(|&size| u64::from(size))
                .sum()
        };
        let mut remaining = count;
        while remaining > 0 {
            if left == 0 {
                let Some(&(next_left, next_delta)) = times.next() else {
                    return Ok(None);
                };
                (left, delta) = (next_left, next_delta);
                continue;
            }
            let step = left.min(remaining);
            time = time.saturating_add(u64::from(step) * u64::from(delta));
            left -= step;
            remaining -= step;
        }
        let width = if wide { 8 } else { 4 };
        chunks.push(Chunk {
            group,
            kind,
            offset,
            length,
            entry: entries + number * width,
            wide,
        });
    }
    Ok((samples == u64::from(table.sample_count)).then_some(()))
}

/// Whether picture and sound alternate more often than [`MAX_SWITCHES_PER_SECOND`], for
/// chunks in file order. `false` without picture or without sound.
fn alternates_often(chunks: &[Chunk]) -> bool {
    let mut switches = 0_u64;
    let mut last = None;
    for chunk in chunks.iter().filter(|chunk| chunk.kind < 2) {
        if last.is_some_and(|kind| kind != chunk.kind) {
            switches += 1;
        }
        last = Some(chunk.kind);
    }
    let groups = chunks.iter().map(|chunk| chunk.group).max().unwrap_or(0) + 1;
    switches * GROUPS_PER_SECOND > groups * MAX_SWITCHES_PER_SECOND
}

/// Unit tests on the generated fixtures.
#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Regrouped, alternates_often, chunks, locate};
    use crate::probe::{Probe, ProbeLimits};

    /// Reads a fixture.
    fn fixture(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        std::fs::read(path.join(name)).unwrap()
    }

    /// The whole regrouped file, or `None` when the file is left alone.
    fn regroup(data: &[u8]) -> Option<Vec<u8>> {
        let plan = Regrouped::plan(data, ProbeLimits::default()).unwrap()?;
        let mut out = vec![0; data.len()];
        plan.read_exact_at(data, &mut out, 0).unwrap();
        Some(out)
    }

    /// The media bytes of every chunk, track by track in table order.
    fn media(data: &[u8]) -> Vec<Vec<u8>> {
        let limits = ProbeLimits::default();
        let (at, moov, _) = locate(data, data.len() as u64, limits).unwrap().unwrap();
        chunks(at, &moov, limits)
            .unwrap()
            .unwrap()
            .iter()
            .map(|chunk| {
                let start = usize::try_from(chunk.offset).unwrap();
                data[start..start + usize::try_from(chunk.length).unwrap()].to_vec()
            })
            .collect()
    }

    /// Every chunk keeps its bytes, the description stays the same, and the result needs no
    /// regrouping any more.
    #[test]
    fn same_media_in_longer_groups() {
        for name in [
            "playback_12s.mp4",
            "movie_h264_aac.mp4",
            "movie_two_audio.mp4",
        ] {
            let data = fixture(name);
            let out = regroup(&data).unwrap_or_else(|| panic!("{name} is finely interleaved"));
            assert_eq!(out.len(), data.len(), "{name}");
            assert_ne!(out, data, "{name}");
            assert_eq!(media(&out), media(&data), "{name}");
            let probe = Probe::default();
            assert_eq!(
                probe.probe(out.as_slice()).unwrap(),
                probe.probe(data.as_slice()).unwrap(),
                "{name}"
            );
            assert!(regroup(&out).is_none(), "{name} is regrouped once");
        }
    }

    /// Any part of the file equals that part of the whole.
    #[test]
    fn parts_equal_the_whole() {
        let data = fixture("playback_12s.mp4");
        let plan = Regrouped::plan(data.as_slice(), ProbeLimits::default())
            .unwrap()
            .unwrap();
        let whole = regroup(&data).unwrap();
        for size in [1, 2, 7, 300, 4096, 65_536, 262_144] {
            let step = (data.len() / 97).max(1);
            for start in (0..data.len()).step_by(step).chain([data.len() - 1]) {
                let end = (start + size).min(data.len());
                let mut part = vec![0; end - start];
                plan.read_exact_at(data.as_slice(), &mut part, start as u64)
                    .unwrap();
                assert!(part == whole[start..end], "{size} bytes at {start}");
            }
        }
        let mut beyond = [0; 2];
        assert!(
            plan.read_exact_at(data.as_slice(), &mut beyond, data.len() as u64 - 1)
                .is_err()
        );
    }

    /// Files without picture or in fragments are left alone.
    #[test]
    fn others_are_left_alone() {
        for name in ["music_alac.m4a", "audio_opus.mp4", "fragmented.mp4"] {
            assert!(regroup(&fixture(name)).is_none(), "{name}");
        }
        assert!(!alternates_often(&[]));
    }

    /// Damaged files give an error or are left alone, or keep their length; they never panic.
    #[test]
    fn damage_does_not_panic() {
        let data = fixture("movie_h264_aac.mp4");
        let (at, moov, _) = locate(data.as_slice(), data.len() as u64, ProbeLimits::default())
            .unwrap()
            .unwrap();
        let start = usize::try_from(at).unwrap() - 8;
        for position in start..start + moov.len() + 8 {
            for value in [0, 0x7F, 0xFF] {
                let mut damaged = data.clone();
                damaged[position] = value;
                if let Ok(Some(plan)) = Regrouped::plan(damaged.as_slice(), ProbeLimits::default())
                {
                    let mut out = vec![0; damaged.len()];
                    plan.read_exact_at(damaged.as_slice(), &mut out, 0).unwrap();
                }
            }
        }
        for length in (0..data.len()).step_by(97) {
            let _ = Regrouped::plan(&data[..length], ProbeLimits::default());
        }
    }
}
