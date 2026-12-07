//! Sample tables (`stbl` children): timing, sizes and locations of samples.

use quickav_core::FrameRate;

use crate::atom::Atom;
use crate::bytes::ByteReader;
use crate::error::{ProbeError, Result};

/// Upper bound on table entries read from one box, to bound memory on hostile files.
/// 64 Mi entries covers a 24-hour 8K stream at 120 fps (≈ 10 Mi samples) with room to spare.
const MAX_ENTRIES: u32 = 64 * 1024 * 1024;

/// The parts of a sample table the probe uses.
#[derive(Clone, Default, Debug)]
pub(crate) struct SampleTable {
    /// `stts`: runs of (sample count, sample duration in media timescale units).
    pub(crate) time_to_sample: Vec<(u32, u32)>,
    /// `stsz`: the constant sample size, when all samples have the same size.
    pub(crate) constant_size: Option<u32>,
    /// `stsz`: per-sample sizes, when sizes vary.
    pub(crate) sizes: Vec<u32>,
    /// `stsz`: the number of samples.
    pub(crate) sample_count: u32,
    /// `stsc`: runs of (first chunk, 1-based; samples per chunk).
    pub(crate) sample_to_chunk: Vec<(u32, u32)>,
    /// `stco`/`co64`: absolute file offsets of the chunks.
    pub(crate) chunk_offsets: Vec<u64>,
}

/// Checks an entry count against the bytes available and the global limit.
fn checked_count(reader: &ByteReader<'_>, count: u32, entry_size: usize) -> Result<usize> {
    if count > MAX_ENTRIES {
        return Err(ProbeError::LimitExceeded("sample table entries"));
    }
    let count = count as usize;
    if count.saturating_mul(entry_size) > reader.remaining() {
        return Err(ProbeError::Truncated("sample table"));
    }
    Ok(count)
}

impl SampleTable {
    /// Reads the timing, size and location boxes from an `stbl` box. Missing boxes leave
    /// their part empty.
    ///
    /// # Errors
    ///
    /// Fails when a present table is truncated or exceeds [`MAX_ENTRIES`].
    pub(crate) fn parse(stbl: &Atom<'_>) -> Result<Self> {
        let mut table = Self::default();
        for atom in stbl.children().map_while(Result::ok) {
            match &atom.kind.0 {
                b"stts" => table.time_to_sample = Self::parse_pairs(&atom, "stts")?,
                b"stsc" => {
                    let mut reader = atom.reader("stsc");
                    reader.full_box_header()?;
                    let count = reader.u32()?;
                    let count = checked_count(&reader, count, 12)?;
                    table.sample_to_chunk = (0..count)
                        .map(|_| {
                            let first = reader.u32()?;
                            let per_chunk = reader.u32()?;
                            reader.skip(4)?; // sample description index
                            Ok((first, per_chunk))
                        })
                        .collect::<Result<_>>()?;
                }
                b"stsz" => {
                    let mut reader = atom.reader("stsz");
                    reader.full_box_header()?;
                    let size = reader.u32()?;
                    table.sample_count = reader.u32()?;
                    if size == 0 {
                        let count = checked_count(&reader, table.sample_count, 4)?;
                        table.sizes = (0..count).map(|_| reader.u32()).collect::<Result<_>>()?;
                    } else {
                        table.constant_size = Some(size);
                    }
                }
                b"stco" | b"co64" => {
                    let wide = atom.kind.0 == *b"co64";
                    let mut reader = atom.reader("stco");
                    reader.full_box_header()?;
                    let count = reader.u32()?;
                    let count = checked_count(&reader, count, if wide { 8 } else { 4 })?;
                    table.chunk_offsets = (0..count)
                        .map(|_| {
                            if wide {
                                reader.u64()
                            } else {
                                reader.u32().map(u64::from)
                            }
                        })
                        .collect::<Result<_>>()?;
                }
                _ => {}
            }
        }
        Ok(table)
    }

    /// Reads a full box holding a count followed by that many `(u32, u32)` pairs.
    fn parse_pairs(atom: &Atom<'_>, context: &'static str) -> Result<Vec<(u32, u32)>> {
        let mut reader = atom.reader(context);
        reader.full_box_header()?;
        let count = reader.u32()?;
        let count = checked_count(&reader, count, 8)?;
        (0..count)
            .map(|_| Ok((reader.u32()?, reader.u32()?)))
            .collect()
    }

    /// Returns the nominal frame rate: the media timescale over the sample duration that
    /// covers the most samples, reduced to lowest terms (e.g. 24000/1001).
    #[must_use]
    pub(crate) fn frame_rate(&self, timescale: u32) -> Option<FrameRate> {
        let mut totals: Vec<(u32, u64)> = Vec::new();
        for &(count, delta) in &self.time_to_sample {
            if delta == 0 || count == 0 {
                continue;
            }
            match totals.iter_mut().find(|(d, _)| *d == delta) {
                Some((_, total)) => *total += u64::from(count),
                None => totals.push((delta, u64::from(count))),
            }
        }
        let (delta, _) = totals.into_iter().max_by_key(|&(_, total)| total)?;
        reduced_rate(timescale, delta)
    }

    /// Returns the sum of all sample sizes in bytes.
    #[must_use]
    pub(crate) fn total_size(&self) -> u64 {
        match self.constant_size {
            Some(size) => u64::from(size) * u64::from(self.sample_count),
            None => self.sizes.iter().map(|&size| u64::from(size)).sum(),
        }
    }

    /// Returns `(file offset, size, start time in timescale units)` for every sample, up to
    /// `limit` samples. Used for the small text samples of chapter tracks.
    #[must_use]
    pub(crate) fn locations(&self, limit: usize) -> Vec<(u64, u32, u64)> {
        let mut out = Vec::new();
        let _ = self.visit_locations(|offset, size| {
            if out.len() >= limit {
                return std::ops::ControlFlow::Break(());
            }
            out.push((offset, size, 0));
            std::ops::ControlFlow::Continue(())
        });
        self.with_times(out)
    }

    /// Calls `visit` with `(file offset, size)` of each sample in order, without building a
    /// list (a long film has millions of samples). Stops early when `visit` breaks. Returns
    /// how many samples were located; fewer than `sample_count` means the chunk tables do
    /// not cover all samples.
    pub(crate) fn visit_locations<B>(
        &self,
        mut visit: impl FnMut(u64, u32) -> std::ops::ControlFlow<B>,
    ) -> std::ops::ControlFlow<B, u32> {
        let mut sample = 0_u32;
        for (chunk_index, &chunk_offset) in self.chunk_offsets.iter().enumerate() {
            let chunk_number = u32::try_from(chunk_index + 1).unwrap_or(u32::MAX);
            let per_chunk = self
                .sample_to_chunk
                .iter()
                .rev()
                .find(|&&(first, _)| first <= chunk_number)
                .map_or(0, |&(_, per_chunk)| per_chunk);
            let mut offset = chunk_offset;
            for _ in 0..per_chunk {
                if sample >= self.sample_count {
                    return std::ops::ControlFlow::Continue(sample);
                }
                let size = self
                    .constant_size
                    .or_else(|| self.sizes.get(sample as usize).copied());
                let Some(size) = size else {
                    return std::ops::ControlFlow::Continue(sample);
                };
                visit(offset, size)?;
                offset = offset.saturating_add(u64::from(size));
                sample += 1;
            }
        }
        std::ops::ControlFlow::Continue(sample)
    }

    /// Fills in the start time of each located sample from the time-to-sample table.
    fn with_times(&self, mut samples: Vec<(u64, u32, u64)>) -> Vec<(u64, u32, u64)> {
        let mut deltas = self
            .time_to_sample
            .iter()
            .flat_map(|&(count, delta)| std::iter::repeat_n(delta, count as usize));
        let mut time = 0_u64;
        for sample in &mut samples {
            sample.2 = time;
            time = time.saturating_add(u64::from(deltas.next().unwrap_or(0)));
        }
        samples
    }
}

/// Returns the frame rate `timescale / delta` reduced to lowest terms, e.g. 24000/1001.
pub(crate) fn reduced_rate(timescale: u32, delta: u32) -> Option<FrameRate> {
    let divisor = gcd(timescale, delta).max(1);
    FrameRate::new(timescale / divisor, delta / divisor)
}

/// Greatest common divisor (Euclid).
const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

/// Unit tests for sample-table parsing and derived values.
#[cfg(test)]
mod tests {
    use super::SampleTable;
    use crate::atom::Atom;
    use crate::testutil::{be32, be64, cat, full};
    use quickav_core::FourCc;

    /// Parses a synthetic `stbl` body.
    fn table(body: &[u8]) -> SampleTable {
        SampleTable::parse(&Atom {
            kind: FourCc::new(*b"stbl"),
            body,
            offset: 0,
        })
        .unwrap()
    }

    /// The dominant sample duration gives the frame rate, reduced to lowest terms.
    #[test]
    fn frame_rate_from_dominant_delta() {
        let stts = full(
            *b"stts",
            0,
            0,
            &cat(&[be32(2), be32(1000), be32(1001), be32(1), be32(500)]),
        );
        let parsed = table(&stts);
        let rate = parsed.frame_rate(24_000).unwrap();
        assert_eq!((rate.numerator, rate.denominator), (24_000, 1001));

        let even = table(&full(*b"stts", 0, 0, &cat(&[be32(1), be32(10), be32(512)])));
        let rate = even.frame_rate(12_800).unwrap();
        assert_eq!((rate.numerator, rate.denominator), (25, 1));
        assert!(SampleTable::default().frame_rate(1000).is_none());
    }

    /// Sample locations walk chunks with the sample-to-chunk runs, with start times.
    #[test]
    fn locations_follow_chunks() {
        let body = cat(&[
            full(*b"stts", 0, 0, &cat(&[be32(1), be32(3), be32(100)])),
            full(
                *b"stsz",
                0,
                0,
                &cat(&[be32(0), be32(3), be32(10), be32(20), be32(30)]),
            ),
            full(
                *b"stsc",
                0,
                0,
                &cat(&[
                    be32(2),
                    be32(1),
                    be32(2),
                    be32(1),
                    be32(2),
                    be32(1),
                    be32(1),
                ]),
            ),
            full(*b"co64", 0, 0, &cat(&[be32(2), be64(1000), be64(5000)])),
        ]);
        let parsed = table(&body);
        assert_eq!(parsed.total_size(), 60);
        assert_eq!(
            parsed.locations(10),
            vec![(1000, 10, 0), (1010, 20, 100), (5000, 30, 200)]
        );
        assert_eq!(parsed.locations(1).len(), 1);
    }

    /// Counts larger than the box are rejected instead of allocating.
    #[test]
    fn oversized_counts_are_rejected() {
        let stts = full(*b"stts", 0, 0, &cat(&[be32(1_000_000), be32(1), be32(1)]));
        let atom = Atom {
            kind: FourCc::new(*b"stbl"),
            body: &stts,
            offset: 0,
        };
        assert!(SampleTable::parse(&atom).is_err());
        let huge = full(*b"stsz", 0, 0, &cat(&[be32(0), be32(u32::MAX)]));
        let atom = Atom {
            kind: FourCc::new(*b"stbl"),
            body: &huge,
            offset: 0,
        };
        assert!(SampleTable::parse(&atom).is_err());
    }

    /// A constant sample size multiplies by the count.
    #[test]
    fn constant_size_total() {
        let parsed = table(&full(*b"stsz", 0, 0, &cat(&[be32(4), be32(25)])));
        assert_eq!(parsed.total_size(), 100);
    }
}
