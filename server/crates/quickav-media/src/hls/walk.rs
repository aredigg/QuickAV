//! Walking a track's sample tables, from any sample on, without keeping them in memory.

use std::borrow::Cow;
use std::io;

use crate::atom::Atom;
use crate::error::Result;
use crate::source::ReadAt;

/// Where the entries of one table are in the file.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    /// Offset of the first entry in the file.
    at: u64,
    /// Number of entries.
    count: u32,
    /// Length of an entry in bytes.
    width: u32,
}

/// Some consecutive entries of one table.
#[derive(Debug)]
struct Column<'a> {
    /// The entries.
    bytes: Cow<'a, [u8]>,
    /// Length of an entry in bytes.
    width: u32,
    /// The number of the first one.
    first: u32,
}

impl Column<'_> {
    /// The 32-bit field `field` of entry `number`; `None` outside these entries.
    fn field(&self, number: u32, field: usize) -> Option<u32> {
        let index = usize::try_from(number.checked_sub(self.first)?).ok()?;
        let at = index.checked_mul(self.width as usize)? + field * 4;
        let bytes = self.bytes.get(at..at + 4)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    }
}

/// Where a track's tables are in the file, and what is short enough to keep.
#[derive(Clone, Debug)]
pub(super) struct Tables {
    /// Number of samples.
    pub(super) samples: u32,
    /// The size of every sample, when they are all the same.
    constant: Option<u32>,
    /// `stsz`.
    sizes: Place,
    /// `stco` or `co64`.
    chunks: Place,
    /// `stsc`.
    runs: Place,
    /// `stts`.
    times: Place,
    /// `ctts`, when there is one.
    shifts: Option<Place>,
}

/// A position in a track: everything needed to go on from there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cursor {
    /// The next sample, counted from 0.
    pub(super) sample: u32,
    /// Its decode time in the track's units.
    pub(super) time: u64,
    /// Its chunk.
    chunk: u32,
    /// How many samples of the chunk come before it.
    in_chunk: u32,
    /// How many bytes of the chunk come before it.
    chunk_bytes: u64,
    /// The `stsc` entry of the chunk.
    run: u32,
    /// The `stts` entry of the sample, and how many of its samples come before.
    times: (u32, u32),
    /// The `ctts` entry of the sample, and how many of its samples come before.
    shifts: (u32, u32),
}

/// One sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sample {
    /// Its number, counted from 0.
    pub(super) number: u32,
    /// Offset in the file.
    pub(super) offset: u64,
    /// Length in bytes.
    pub(super) size: u32,
    /// Decode time in the track's units.
    pub(super) time: u64,
    /// Duration in the track's units.
    pub(super) duration: u32,
    /// Presentation time minus decode time.
    pub(super) shift: i32,
}

/// The samples of a track from a position on.
#[derive(Debug)]
pub(super) struct Walk<'a> {
    /// The position.
    pub(super) at: Cursor,
    /// Number of samples in the track.
    samples: u32,
    /// The size of every sample, when they are all the same.
    constant: Option<u32>,
    /// `stsz`.
    sizes: Column<'a>,
    /// `stco` or `co64`.
    chunks: Column<'a>,
    /// `stsc`.
    runs: Column<'a>,
    /// `stts`.
    times: Column<'a>,
    /// `ctts`.
    shifts: Option<Column<'a>>,
}

impl Tables {
    /// Finds the tables of an `stbl` box; `None` when one is missing, there twice, or longer
    /// than its box.
    pub(super) fn find(stbl: &Atom<'_>) -> Result<Option<Self>> {
        let mut places = [None; 5];
        let (mut constant, mut samples) = (None, 0);
        for atom in stbl.children() {
            let atom = atom?;
            let (slot, width) = match &atom.kind.0 {
                b"stsz" => (0, 4),
                b"stco" => (1, 4),
                b"co64" => (1, 8),
                b"stsc" => (2, 12),
                b"stts" => (3, 8),
                b"ctts" => (4, 8),
                _ => continue,
            };
            let mut reader = atom.reader("sample table");
            reader.full_box_header()?;
            if slot == 0 {
                let size = reader.u32()?;
                constant = (size != 0).then_some(size);
            }
            let mut count = reader.u32()?;
            if slot == 0 {
                samples = count;
                if constant.is_some() {
                    count = 0;
                }
            }
            if u64::from(count) * u64::from(width) > reader.remaining() as u64 {
                return Ok(None);
            }
            let place = Place {
                at: atom.offset + reader.position() as u64,
                count,
                width,
            };
            if places[slot].replace(place).is_some() {
                return Ok(None);
            }
        }
        let [Some(sizes), Some(chunks), Some(runs), Some(times), shifts] = places else {
            return Ok(None);
        };
        Ok(Some(Self {
            samples,
            constant,
            sizes,
            chunks,
            runs,
            times,
            shifts,
        }))
    }

    /// Walks the whole track; `part` has the bytes of the file from `offset` on, with all
    /// its tables.
    pub(super) fn walk<'a>(&self, part: &'a [u8], offset: u64) -> Option<Walk<'a>> {
        let column = |place: Place| {
            let start = usize::try_from(place.at.checked_sub(offset)?).ok()?;
            let length = place.count as usize * place.width as usize;
            Some(Column {
                bytes: Cow::Borrowed(part.get(start..start + length)?),
                width: place.width,
                first: 0,
            })
        };
        Some(Walk {
            at: Cursor::default(),
            samples: self.samples,
            constant: self.constant,
            sizes: column(self.sizes)?,
            chunks: column(self.chunks)?,
            runs: column(self.runs)?,
            times: column(self.times)?,
            shifts: match self.shifts {
                Some(place) => Some(column(place)?),
                None => None,
            },
        })
    }

    /// Reads just the entries needed to walk from one position to another.
    pub(super) fn load<S: ReadAt + ?Sized>(
        &self,
        source: &S,
        from: &Cursor,
        to: &Cursor,
    ) -> io::Result<Walk<'static>> {
        // `last` is the last entry needed: positions move on only when they have to.
        let column = |place: Place, first: u32, last: u32| {
            let first = first.min(place.count);
            let count = last
                .saturating_add(1)
                .min(place.count)
                .saturating_sub(first);
            let at = place.at + u64::from(first) * u64::from(place.width);
            let length = u64::from(count) * u64::from(place.width);
            Ok::<_, io::Error>(Column {
                bytes: Cow::Owned(source.read_vec_at(at, length)?),
                width: place.width,
                first,
            })
        };
        Ok(Walk {
            at: *from,
            samples: self.samples,
            constant: self.constant,
            sizes: column(self.sizes, from.sample, to.sample)?,
            chunks: column(self.chunks, from.chunk, to.chunk)?,
            runs: column(self.runs, from.run, to.run)?,
            times: column(self.times, from.times.0, to.times.0)?,
            shifts: match self.shifts {
                Some(place) => Some(column(place, from.shifts.0, to.shifts.0)?),
                None => None,
            },
        })
    }
}

/// Moves `(entry, used)` to the entry that covers the next sample and returns its value.
fn step(column: &Column<'_>, at: &mut (u32, u32)) -> Option<u32> {
    while at.1 >= column.field(at.0, 0)? {
        *at = (at.0.checked_add(1)?, 0);
    }
    let value = column.field(at.0, 1)?;
    at.1 += 1;
    Some(value)
}

impl Iterator for Walk<'_> {
    type Item = Sample;

    /// The next sample; `None` at the end, and where the tables do not add up.
    fn next(&mut self) -> Option<Sample> {
        let mut at = self.at;
        if at.sample >= self.samples {
            return None;
        }
        if at.in_chunk >= self.runs.field(at.run, 1)? {
            at.chunk = at.chunk.checked_add(1)?;
            (at.in_chunk, at.chunk_bytes) = (0, 0);
            while self
                .runs
                .field(at.run + 1, 0)
                .is_some_and(|first| first <= at.chunk.saturating_add(1))
            {
                at.run += 1;
            }
            if self.runs.field(at.run, 1)? == 0 {
                return None;
            }
        }
        let size = match self.constant {
            Some(size) => size,
            None => self.sizes.field(at.sample, 0)?,
        };
        let mut chunk = u64::from(self.chunks.field(at.chunk, 0)?);
        if self.chunks.width == 8 {
            chunk = chunk << 32 | u64::from(self.chunks.field(at.chunk, 1)?);
        }
        let duration = step(&self.times, &mut at.times)?;
        let shift = match &self.shifts {
            Some(shifts) => step(shifts, &mut at.shifts)?.cast_signed(),
            None => 0,
        };
        let sample = Sample {
            number: at.sample,
            offset: chunk.checked_add(at.chunk_bytes)?,
            size,
            time: at.time,
            duration,
            shift,
        };
        at.sample += 1;
        at.in_chunk += 1;
        at.chunk_bytes += u64::from(size);
        at.time = at.time.checked_add(u64::from(duration))?;
        self.at = at;
        Some(sample)
    }
}
