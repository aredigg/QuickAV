//! Regrouping of finely interleaved files while they are streamed.
//!
//! Many MP4 files switch between picture and sound for every frame. Apple's player loses the
//! sound of such files over `AirPlay`: it reads the sound minutes ahead once and never again.
//! With the same samples in groups of half a second it keeps reading. [`Regrouped`] presents a
//! file in that order without touching or copying it: the length and every sample stay the
//! same; only the order of the chunks inside `mdat` and the tables that locate them differ.
//!
//! Each group becomes one chunk per track, so the index (`moov`) no longer lists every frame
//! on its own. Apple's player keeps the index in memory: with the 47 MB of a nine-hour video
//! it had no room left for the media and never started. The room this leaves in the file is
//! a `free` box, so everything else stays where it was.

use std::io;

use crate::atom::{Atom, Atoms, BoxHeader};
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
    /// The track, counted from 0.
    track: u32,
    /// Its place in the track, counted from 0.
    number: u32,
    /// How many samples it has.
    samples: u32,
    /// Offset in the source.
    offset: u64,
    /// Length in bytes.
    length: u64,
}

/// How the chunks of one track are listed.
#[derive(Clone, Copy, Debug)]
struct Listing {
    /// Whether offsets have 64 bits (`co64`).
    wide: bool,
    /// The sample description all chunks use, or `None` when they differ (such chunks are
    /// never joined).
    description: Option<u32>,
    /// Size of the contents of `stsc`.
    runs_size: usize,
}

/// The new tables of one track.
#[derive(Debug)]
struct Tables {
    /// The contents of `stsc`, or `None` when it stays as it is.
    runs: Option<Vec<u8>>,
    /// The contents of `stco`/`co64`.
    offsets: Vec<u8>,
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
    /// Where the index is: the start and end of the `moov` box in the source.
    place: (u64, u64),
    /// The new `moov` box and the header of the `free` box that fills its place; the rest
    /// of the place reads as zeros.
    index: Vec<u8>,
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
        let Some((place, moov, media)) = locate(source, length, limits)? else {
            return Ok(None);
        };
        let Some((mut chunks, listings)) = chunks(&moov, limits)? else {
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

        chunks.sort_unstable_by_key(|chunk| (chunk.group, chunk.kind, chunk.track, chunk.number));
        let mut runs = vec![Run { at: 0, from: 0 }];
        let mut at = media.0;
        for chunk in &mut chunks {
            push(&mut runs, at, chunk.offset);
            chunk.offset = at;
            at += chunk.length;
        }
        let Some(index) = new_index(&moov, &chunks, &listings)? else {
            return Ok(None);
        };
        for (from, size) in unused {
            push(&mut runs, at, from);
            at += size;
        }
        push(&mut runs, rest, rest);
        Ok(Some(Self {
            length,
            place,
            index,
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

        // The index is the new one, and zeros after it up to the end of its place.
        let (from, to) = (offset.max(self.place.0), end.min(self.place.1));
        if from < to {
            let target = &mut buf[index(from - offset)?..index(to - offset)?];
            let start = index(from - self.place.0)?.min(self.index.len());
            let known = target.len().min(self.index.len() - start);
            target[..known].copy_from_slice(&self.index[start..start + known]);
            target[known..].fill(0);
        }
        Ok(())
    }
}

/// Reads parts of the source one after another into `buf`. Regrouped chunks are close
/// together in the source, so the area around them is read once when it is small.
pub(crate) fn read_parts<S: ReadAt + ?Sized>(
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

/// The start and end of the `moov` box, that whole box, and the start and end of the media.
type Located = ((u64, u64), Vec<u8>, (u64, u64));

/// Finds the `moov` box and the only `mdat` body with any content.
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
                let mut whole = vec![0; index(size)?];
                source.read_exact_at(&mut whole, offset)?;
                if moov.replace(((offset, end), whole)).is_some() {
                    return Ok(None);
                }
            }
            _ => {}
        }
        offset = end;
    }
    Ok(moov
        .zip(media)
        .map(|((place, whole), media)| (place, whole, media)))
}

/// Lists the chunks of all tracks and how each track lists them, or `None` when the tables do
/// not add up or the file is fragmented.
fn chunks(moov: &[u8], limits: ProbeLimits) -> Result<Option<(Vec<Chunk>, Vec<Listing>)>> {
    let Some(movie) = Atoms::new(moov, 0).next().transpose()? else {
        return Ok(None);
    };
    let (mut chunks, mut listings) = (Vec::new(), Vec::new());
    for atom in movie.children() {
        let atom = atom?;
        if atom.kind.0 == *b"mvex" {
            return Ok(None);
        }
        if atom.kind.0 != *b"trak" {
            continue;
        }
        if listings.len() >= limits.max_tracks {
            return Ok(None);
        }
        let Ok(track) = u32::try_from(listings.len()) else {
            return Ok(None);
        };
        let Some(listing) = track_chunks(&atom, track, &mut chunks)? else {
            return Ok(None);
        };
        listings.push(listing);
    }
    Ok(Some((chunks, listings)))
}

/// Adds the chunks of one track; `None` when its tables do not add up.
fn track_chunks(trak: &Atom<'_>, track: u32, chunks: &mut Vec<Chunk>) -> Result<Option<Listing>> {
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
    let (Some(listing), true) = (listing(&stbl)?, timescale > 0) else {
        return Ok(None);
    };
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
        let Ok(number) = u32::try_from(number) else {
            return Ok(None);
        };
        chunks.push(Chunk {
            group,
            kind,
            track,
            number,
            samples: count,
            offset,
            length,
        });
    }
    Ok((samples == u64::from(table.sample_count)).then_some(listing))
}

/// How a track lists its chunks; `None` unless it has exactly one table of each sort (or it
/// is not clear which one counts).
fn listing(stbl: &Atom<'_>) -> Result<Option<Listing>> {
    let (mut runs, mut wide) = (None, None);
    for atom in stbl.children() {
        let atom = atom?;
        let twice = match &atom.kind.0 {
            b"stsc" => runs.replace(atom).is_some(),
            b"stco" => wide.replace(false).is_some(),
            b"co64" => wide.replace(true).is_some(),
            _ => false,
        };
        if twice {
            return Ok(None);
        }
    }
    let Some((runs, wide)) = runs.zip(wide) else {
        return Ok(None);
    };
    Ok(Some(Listing {
        wide,
        description: only_description(&runs)?,
        runs_size: runs.body.len(),
    }))
}

/// The sample description all entries of an `stsc` box name, or `None` when they differ.
fn only_description(runs: &Atom<'_>) -> Result<Option<u32>> {
    let mut reader = runs.reader("stsc");
    reader.full_box_header()?;
    let count = reader.u32()?;
    let mut only = None;
    for _ in 0..count {
        reader.skip(8)?;
        let description = reader.u32()?;
        if only.is_some_and(|only| only != description) {
            return Ok(None);
        }
        only = Some(description);
    }
    Ok(only)
}

/// The `moov` box with the tables for chunks in their new order, and the header of the `free`
/// box after it when it became smaller. `None` when an offset does not fit in its table.
fn new_index(moov: &[u8], chunks: &[Chunk], listings: &[Listing]) -> Result<Option<Vec<u8>>> {
    for join in [true, false] {
        let mut tables = Vec::with_capacity(listings.len());
        for (track, listing) in listings.iter().enumerate() {
            let of_track = chunks.iter().filter(|chunk| chunk.track as usize == track);
            let Some(new) = track_tables(of_track, *listing, join) else {
                return Ok(None);
            };
            tables.push(new);
        }
        let mut index = Vec::new();
        rebuild(moov, &mut tables.iter(), None, &mut index)?;
        match moov.len().checked_sub(index.len()) {
            Some(0) => return Ok(Some(index)),
            Some(left @ 8..) => {
                let Ok(left) = u32::try_from(left) else {
                    return Ok(None);
                };
                index.extend_from_slice(&left.to_be_bytes());
                index.extend_from_slice(b"free");
                return Ok(Some(index));
            }
            // No room for a box: list every chunk on its own, which keeps the size.
            _ => {}
        }
    }
    Ok(None)
}

/// The tables of one track for its chunks in order. With `join`, its chunks of one group,
/// which lie one after another, become one, unless that makes the tables larger.
fn track_tables<'a>(
    chunks: impl Iterator<Item = &'a Chunk> + Clone,
    listing: Listing,
    join: bool,
) -> Option<Tables> {
    let offsets = |offsets: &mut dyn Iterator<Item = u64>| {
        let mut body = vec![0; 8];
        let mut count = 0_u32;
        for offset in offsets {
            if listing.wide {
                body.extend_from_slice(&offset.to_be_bytes());
            } else {
                body.extend_from_slice(&u32::try_from(offset).ok()?.to_be_bytes());
            }
            count += 1;
        }
        body[4..8].copy_from_slice(&count.to_be_bytes());
        Some(body)
    };
    let separate = offsets(&mut chunks.clone().map(|chunk| chunk.offset))?;
    if let (true, Some(description)) = (join, listing.description) {
        // (group, offset, samples)
        let mut joined: Vec<(u64, u64, u32)> = Vec::new();
        for chunk in chunks {
            match joined.last_mut() {
                Some(last) if last.0 == chunk.group => {
                    last.2 = last.2.checked_add(chunk.samples)?;
                }
                _ => joined.push((chunk.group, chunk.offset, chunk.samples)),
            }
        }
        let mut runs = vec![0; 8];
        let (mut count, mut last) = (0_u32, None);
        for (number, &(_, _, samples)) in (1_u32..).zip(&joined) {
            if last != Some(samples) {
                for value in [number, samples, description] {
                    runs.extend_from_slice(&value.to_be_bytes());
                }
                count += 1;
                last = Some(samples);
            }
        }
        runs[4..8].copy_from_slice(&count.to_be_bytes());
        let fewer = offsets(&mut joined.iter().map(|chunk| chunk.1))?;
        if runs.len() + fewer.len() < listing.runs_size + separate.len() {
            return Some(Tables {
                runs: Some(runs),
                offsets: fewer,
            });
        }
    }
    Some(Tables {
        runs: None,
        offsets: separate,
    })
}

/// Copies boxes to `out` with the new tables in place of the old ones. `track` has the tables
/// of the track the boxes belong to, `tables` those of the tracks to come.
fn rebuild<'a>(
    data: &[u8],
    tables: &mut impl Iterator<Item = &'a Tables>,
    track: Option<&'a Tables>,
    out: &mut Vec<u8>,
) -> Result<()> {
    let mut end = 0;
    for atom in Atoms::new(data, 0) {
        let atom = atom?;
        let header = end;
        let body = index(atom.offset)?;
        end = body + atom.body.len();
        let start = out.len();
        out.extend_from_slice(&data[header..body]);
        match (&atom.kind.0, track) {
            (b"moov", None) => rebuild(atom.body, tables, None, out)?,
            (b"trak", None) => {
                let track = tables.next();
                rebuild(atom.body, tables, track, out)?;
            }
            (b"mdia" | b"minf" | b"stbl", Some(_)) => rebuild(atom.body, tables, track, out)?,
            (
                b"stsc",
                Some(Tables {
                    runs: Some(runs), ..
                }),
            ) => out.extend_from_slice(runs),
            (b"stco" | b"co64", Some(track)) => out.extend_from_slice(&track.offsets),
            _ => {
                out.extend_from_slice(atom.body);
                continue;
            }
        }
        // The size, in the form it had: 64 bits, or 32 (also for a box up to the end).
        let size = (out.len() - start) as u64;
        if data[header..header + 4] == 1_u32.to_be_bytes() {
            out[start + 8..start + 16].copy_from_slice(&size.to_be_bytes());
        } else {
            let size = u32::try_from(size).map_err(|_| ProbeError::Malformed("box size"))?;
            out[start..start + 4].copy_from_slice(&size.to_be_bytes());
        }
    }
    out.extend_from_slice(&data[end..]);
    Ok(())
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

    use super::{Regrouped, alternates_often, locate};
    use crate::atom::{Atoms, find};
    use crate::probe::{Probe, ProbeLimits};
    use crate::sample_table::SampleTable;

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

    /// The sample tables of every track, read as a player does.
    fn tables(data: &[u8]) -> Vec<SampleTable> {
        let moov = find(Atoms::new(data, 0), *b"moov").unwrap();
        moov.children()
            .map(Result::unwrap)
            .filter(|atom| atom.kind.0 == *b"trak")
            .map(|trak| {
                let minf = trak.child(*b"mdia").unwrap().child(*b"minf").unwrap();
                SampleTable::parse(&minf.child(*b"stbl").unwrap()).unwrap()
            })
            .collect()
    }

    /// The bytes and start time of every sample, track by track, found through the tables.
    fn media(data: &[u8]) -> Vec<Vec<(Vec<u8>, u64)>> {
        tables(data)
            .iter()
            .map(|table| {
                let samples = table.locations(usize::MAX);
                assert_eq!(samples.len(), table.sample_count as usize);
                samples
                    .iter()
                    .map(|&(offset, size, time)| {
                        let start = usize::try_from(offset).unwrap();
                        (data[start..start + size as usize].to_vec(), time)
                    })
                    .collect()
            })
            .collect()
    }

    /// The index lists each half-second group once per track instead of every frame: players
    /// keep the whole index in memory, and Apple's stops for good when it gets too large
    /// (films of many hours). The room it leaves is a `free` box, so nothing else moves.
    #[test]
    fn the_index_lists_groups() {
        for name in ["playback_12s.mp4", "movie_two_audio.mp4"] {
            let data = fixture(name);
            let out = regroup(&data).unwrap();
            for (before, after) in tables(&data).iter().zip(tables(&out)) {
                assert!(
                    after.chunk_offsets.len() <= before.chunk_offsets.len().div_ceil(4).max(8),
                    "{name}: {} chunks, before {}",
                    after.chunk_offsets.len(),
                    before.chunk_offsets.len()
                );
            }
            let boxes = |data: &[u8]| -> Vec<_> {
                Atoms::new(data, 0)
                    .map(Result::unwrap)
                    .map(|atom| (atom.kind.0, atom.offset, atom.body.len()))
                    .collect()
            };
            let (before, after) = (boxes(&data), boxes(&out));
            let moov = after.iter().position(|atom| atom.0 == *b"moov").unwrap();
            assert!(after[moov].2 < before[moov].2, "{name}: a smaller index");
            assert_eq!(after[moov + 1].0, *b"free", "{name}");
            let others = |mut boxes: Vec<_>, count| {
                boxes.drain(moov..moov + count);
                boxes
            };
            assert_eq!(others(before, 1), others(after, 2), "{name}");
        }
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
            // The artwork lies in the index, so it may have moved: its bytes count.
            let described = |data: &[u8]| {
                let mut info = Probe::default().probe(data).unwrap();
                let mut pictures = Vec::new();
                for art in &mut info.metadata.artwork {
                    let start = usize::try_from(art.offset).unwrap();
                    let length = usize::try_from(art.length).unwrap();
                    pictures.push(data[start..start + length].to_vec());
                    art.offset = 0;
                }
                (info, pictures)
            };
            assert_eq!(described(&out), described(&data), "{name}");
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
        let (place, _, _) = locate(data.as_slice(), data.len() as u64, ProbeLimits::default())
            .unwrap()
            .unwrap();
        let start = usize::try_from(place.0).unwrap();
        let end = usize::try_from(place.1).unwrap();
        for position in start..end {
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
