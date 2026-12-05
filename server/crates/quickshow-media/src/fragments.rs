//! Timing of fragmented MP4 files, read from the movie fragments (`moof`).
//!
//! A fragmented file's `moov` holds no sample tables, so duration and frame rate have to be
//! reconstructed from the fragments: `tfdt` gives each fragment's start time and `trun`
//! (with defaults from `tfhd` and `trex`) the duration of every sample.

use std::collections::HashMap;

use crate::atom::Atom;
use crate::bytes::ByteReader;
use crate::error::Result;

/// `tfhd` flag: a base data offset is present.
const TFHD_BASE_DATA_OFFSET: u32 = 0x01;
/// `tfhd` flag: a sample description index is present.
const TFHD_SAMPLE_DESCRIPTION: u32 = 0x02;
/// `tfhd` flag: a default sample duration is present.
const TFHD_DEFAULT_DURATION: u32 = 0x08;
/// `trun` flag: a data offset is present.
const TRUN_DATA_OFFSET: u32 = 0x01;
/// `trun` flag: first-sample flags are present.
const TRUN_FIRST_SAMPLE_FLAGS: u32 = 0x04;
/// `trun` flag: each sample has a duration.
const TRUN_SAMPLE_DURATION: u32 = 0x100;
/// `trun` flag: each sample has a size.
const TRUN_SAMPLE_SIZE: u32 = 0x200;
/// `trun` flag: each sample has flags.
const TRUN_SAMPLE_FLAGS: u32 = 0x400;
/// `trun` flag: each sample has a composition time offset.
const TRUN_COMPOSITION_OFFSET: u32 = 0x800;

/// Accumulated timing of one track across fragments.
#[derive(Clone, Default, Debug)]
struct TrackTiming {
    /// End of the last sample seen, in media timescale units.
    end: u64,
    /// Sample count per sample duration, to find the dominant duration (frame rate).
    durations: HashMap<u32, u64>,
}

/// Collects sample timing from the fragments of a fragmented file.
#[derive(Clone, Default, Debug)]
pub(crate) struct FragmentTiming {
    /// Default sample duration per track ID, from `mvex`/`trex`.
    defaults: HashMap<u32, u32>,
    /// Timing per track ID.
    tracks: HashMap<u32, TrackTiming>,
}

impl FragmentTiming {
    /// Starts collecting with the `trex` defaults of the file's `mvex` box.
    pub(crate) fn new(mvex: Option<&Atom<'_>>) -> Self {
        let mut timing = Self::default();
        for trex in mvex
            .into_iter()
            .flat_map(Atom::children)
            .map_while(Result::ok)
        {
            if trex.kind.0 != *b"trex" {
                continue;
            }
            let mut reader = trex.reader("trex");
            let parsed = (|| -> Result<(u32, u32)> {
                reader.full_box_header()?;
                let track_id = reader.u32()?;
                reader.skip(4)?; // default_sample_description_index
                Ok((track_id, reader.u32()?))
            })();
            if let Ok((track_id, duration)) = parsed {
                timing.defaults.insert(track_id, duration);
            }
        }
        timing
    }

    /// Adds the samples of one `moof` box. Malformed track fragments are skipped.
    pub(crate) fn add_moof(&mut self, moof: &Atom<'_>) {
        for traf in moof
            .children()
            .map_while(Result::ok)
            .filter(|atom| atom.kind.0 == *b"traf")
        {
            let _ = self.add_traf(&traf);
        }
    }

    /// Adds the samples of one `traf` box.
    fn add_traf(&mut self, traf: &Atom<'_>) -> Result<()> {
        let Some(tfhd) = traf.child(*b"tfhd") else {
            return Ok(());
        };
        let mut reader = tfhd.reader("tfhd");
        let (_, flags) = reader.full_box_header()?;
        let track_id = reader.u32()?;
        if flags & TFHD_BASE_DATA_OFFSET != 0 {
            reader.skip(8)?;
        }
        if flags & TFHD_SAMPLE_DESCRIPTION != 0 {
            reader.skip(4)?;
        }
        let default_duration = if flags & TFHD_DEFAULT_DURATION != 0 {
            reader.u32()?
        } else {
            self.defaults.get(&track_id).copied().unwrap_or(0)
        };

        let timing = self.tracks.entry(track_id).or_default();
        if let Some(tfdt) = traf.child(*b"tfdt") {
            let mut reader = tfdt.reader("tfdt");
            let (version, _) = reader.full_box_header()?;
            timing.end = reader.versioned_u64(version)?;
        }
        for trun in traf
            .children()
            .map_while(Result::ok)
            .filter(|atom| atom.kind.0 == *b"trun")
        {
            Self::add_trun(&mut trun.reader("trun"), default_duration, timing)?;
        }
        Ok(())
    }

    /// Adds the sample durations of one `trun` box to a track's timing.
    fn add_trun(
        reader: &mut ByteReader<'_>,
        default_duration: u32,
        timing: &mut TrackTiming,
    ) -> Result<()> {
        let (_, flags) = reader.full_box_header()?;
        let count = reader.u32()?;
        if flags & TRUN_DATA_OFFSET != 0 {
            reader.skip(4)?;
        }
        if flags & TRUN_FIRST_SAMPLE_FLAGS != 0 {
            reader.skip(4)?;
        }
        let per_sample_extra = [TRUN_SAMPLE_SIZE, TRUN_SAMPLE_FLAGS, TRUN_COMPOSITION_OFFSET]
            .iter()
            .filter(|&&flag| flags & flag != 0)
            .count()
            * 4;
        if flags & TRUN_SAMPLE_DURATION == 0 {
            // All samples share the default duration; no need to walk them.
            let total = u64::from(default_duration) * u64::from(count);
            timing.end = timing.end.saturating_add(total);
            *timing.durations.entry(default_duration).or_default() += u64::from(count);
            return Ok(());
        }
        for _ in 0..count {
            let duration = reader.u32()?;
            reader.skip(per_sample_extra)?;
            timing.end = timing.end.saturating_add(u64::from(duration));
            *timing.durations.entry(duration).or_default() += 1;
        }
        Ok(())
    }

    /// Returns the end time of a track in its media timescale units, when samples were seen.
    pub(crate) fn end(&self, track_id: u32) -> Option<u64> {
        self.tracks
            .get(&track_id)
            .map(|timing| timing.end)
            .filter(|&end| end > 0)
    }

    /// Returns the sample duration covering the most samples of a track.
    pub(crate) fn dominant_duration(&self, track_id: u32) -> Option<u32> {
        let timing = self.tracks.get(&track_id)?;
        timing
            .durations
            .iter()
            .filter(|&(&duration, _)| duration > 0)
            .max_by_key(|&(&duration, &count)| (count, duration))
            .map(|(&duration, _)| duration)
    }
}

/// Unit tests with synthetic fragments.
#[cfg(test)]
mod tests {
    use super::FragmentTiming;
    use crate::atom::Atom;
    use crate::testutil::{be32, be64, bx, cat, full};
    use quickshow_core::FourCc;

    /// Wraps bytes as an atom for the tests.
    fn atom(kind: [u8; 4], body: &[u8]) -> Atom<'_> {
        Atom {
            kind: FourCc::new(kind),
            body,
            offset: 0,
        }
    }

    /// Defaults from `trex`, explicit durations in `trun`, and `tfdt` positioning.
    #[test]
    fn timing_across_fragments() {
        let mvex = full(
            *b"trex",
            0,
            0,
            &cat(&[be32(1), be32(1), be32(512), be32(0), be32(0)]),
        );
        let mut timing = FragmentTiming::new(Some(&atom(*b"mvex", &mvex)));

        // Fragment 1: track 1, defaults only, 30 samples starting at 0.
        let traf1 = bx(
            *b"traf",
            &cat(&[
                full(*b"tfhd", 0, 0, &be32(1)),
                full(*b"tfdt", 1, 0, &be64(0)),
                full(*b"trun", 0, 0x01, &cat(&[be32(30), be32(0)])),
            ]),
        );
        timing.add_moof(&atom(*b"moof", &traf1));

        // Fragment 2: track 1 at 15360 with per-sample durations and sizes.
        let traf2 = bx(
            *b"traf",
            &cat(&[
                full(*b"tfhd", 0, 0, &be32(1)),
                full(*b"tfdt", 0, 0, &be32(15_360)),
                full(
                    *b"trun",
                    0,
                    0x300,
                    &cat(&[be32(2), be32(512), be32(9), be32(1024), be32(9)]),
                ),
            ]),
        );
        timing.add_moof(&atom(*b"moof", &traf2));

        assert_eq!(timing.end(1), Some(15_360 + 1536));
        assert_eq!(timing.dominant_duration(1), Some(512));
        assert_eq!(timing.end(2), None);
    }

    /// A `tfhd` default duration overrides `trex`; truncated runs are skipped safely.
    #[test]
    fn tfhd_default_and_truncation() {
        let mut timing = FragmentTiming::new(None);
        let traf = bx(
            *b"traf",
            &cat(&[
                full(*b"tfhd", 0, 0x08, &cat(&[be32(2), be32(1001)])),
                full(*b"trun", 0, 0, &be32(24)),
            ]),
        );
        timing.add_moof(&atom(*b"moof", &traf));
        assert_eq!(timing.end(2), Some(24 * 1001));

        let broken = bx(
            *b"traf",
            &cat(&[
                full(*b"tfhd", 0, 0, &be32(3)),
                full(*b"trun", 0, 0x100, &cat(&[be32(1000), be32(1)])),
            ]),
        );
        timing.add_moof(&atom(*b"moof", &broken));
        assert_eq!(timing.end(3), Some(1));
    }
}
