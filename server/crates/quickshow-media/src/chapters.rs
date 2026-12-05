//! Chapter markers: Nero `chpl` lists and QuickTime chapter text tracks.

use std::time::Duration;

use quickshow_core::Chapter;

use crate::atom::Atom;
use crate::source::ReadAt;
use crate::track::{ParsedTrack, to_duration};

/// Largest chapter title sample read from a chapter track.
const MAX_TITLE_SAMPLE: u32 = 4096;

/// `chpl` start times are in units of 100 nanoseconds: ten million per second.
const CHPL_UNITS_PER_SECOND_U32: u32 = 10_000_000;

/// Reads a Nero chapter list (`udta`/`chpl`), as written by ffmpeg for MP4 files.
///
/// Layout: full box header; for version 1 four reserved bytes; a count byte; then per
/// chapter a 64-bit start time in 100 ns units, a length byte and the UTF-8 title.
/// Reading stops at the first incomplete entry; at most `limit` chapters are returned.
pub(crate) fn parse_chpl(chpl: &Atom<'_>, limit: usize) -> Vec<Chapter> {
    let mut reader = chpl.reader("chpl");
    let Ok((version, _)) = reader.full_box_header() else {
        return Vec::new();
    };
    if version == 1 && reader.skip(4).is_err() {
        return Vec::new();
    }
    let Ok(count) = reader.u8() else {
        return Vec::new();
    };
    let mut chapters = Vec::new();
    for _ in 0..count {
        if chapters.len() >= limit {
            break;
        }
        let Ok(start) = reader.u64() else { break };
        let Ok(length) = reader.u8() else { break };
        let Ok(title) = reader.bytes(usize::from(length)) else {
            break;
        };
        chapters.push(Chapter {
            start: to_duration(start, CHPL_UNITS_PER_SECOND_U32).unwrap_or(Duration::ZERO),
            title: String::from_utf8_lossy(title).into_owned(),
        });
    }
    chapters
}

/// Decodes one QuickTime text sample: a 16-bit length, then the text — UTF-16 when it
/// starts with a byte-order mark, UTF-8 otherwise.
fn decode_text_sample(sample: &[u8]) -> String {
    let Some((length, rest)) = sample.split_first_chunk::<2>() else {
        return String::new();
    };
    let length = usize::from(u16::from_be_bytes(*length)).min(rest.len());
    let text = &rest[..length];
    match text {
        [0xFE, 0xFF, units @ ..] => String::from_utf16_lossy(
            &units
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_be_bytes(pair))
                .collect::<Vec<_>>(),
        ),
        [0xFF, 0xFE, units @ ..] => String::from_utf16_lossy(
            &units
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .collect::<Vec<_>>(),
        ),
        _ => String::from_utf8_lossy(text).into_owned(),
    }
}

/// Reads the chapter titles of a QuickTime chapter track from the file.
///
/// Each sample of the track is one chapter; its start time is the sample's decode time.
/// Samples larger than [`MAX_TITLE_SAMPLE`] or unreadable are skipped. At most `limit`
/// chapters are returned.
pub(crate) fn read_chapter_track<S: ReadAt + ?Sized>(
    source: &S,
    track: &ParsedTrack,
    limit: usize,
) -> Vec<Chapter> {
    let Some(samples) = &track.text_samples else {
        return Vec::new();
    };
    samples
        .locations(limit)
        .into_iter()
        .filter(|&(_, size, _)| size <= MAX_TITLE_SAMPLE)
        .filter_map(|(offset, size, time)| {
            let data = source.read_vec_at(offset, u64::from(size)).ok()?;
            Some(Chapter {
                start: to_duration(time, track.timescale).unwrap_or(Duration::ZERO),
                title: decode_text_sample(&data),
            })
        })
        .collect()
}

/// Unit tests for both chapter formats.
#[cfg(test)]
mod tests {
    use super::{decode_text_sample, parse_chpl, read_chapter_track};
    use crate::atom::Atom;
    use crate::sample_table::SampleTable;
    use crate::testutil::{be32, be64, cat, full};
    use crate::track::ParsedTrack;
    use quickshow_core::FourCc;
    use std::time::Duration;

    /// A version-1 `chpl` as ffmpeg writes it: two chapters, 100 ns units.
    #[test]
    fn nero_chapters() {
        let body = cat(&[
            vec![1, 0, 0, 0],
            be32(0),
            vec![2],
            be64(0),
            vec![5],
            b"Intro".to_vec(),
            be64(905_000_000),
            vec![4],
            b"Main".to_vec(),
        ]);
        let chapters = parse_chpl(
            &Atom {
                kind: FourCc::new(*b"chpl"),
                body: &body,
                offset: 0,
            },
            10,
        );
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "Intro");
        assert_eq!(chapters[1].start, Duration::from_millis(90_500));
        let limited = parse_chpl(
            &Atom {
                kind: FourCc::new(*b"chpl"),
                body: &body,
                offset: 0,
            },
            1,
        );
        assert_eq!(limited.len(), 1);
    }

    /// A truncated `chpl` keeps the complete entries.
    #[test]
    fn truncated_nero_chapters() {
        let body = cat(&[
            vec![0, 0, 0, 0],
            vec![3],
            be64(0),
            vec![1],
            b"A".to_vec(),
            be64(1),
        ]);
        let chapters = parse_chpl(
            &Atom {
                kind: FourCc::new(*b"chpl"),
                body: &body,
                offset: 0,
            },
            10,
        );
        assert_eq!(chapters.len(), 1);
    }

    /// Text samples decode as UTF-8 or UTF-16 by byte-order mark, clamped to the data.
    #[test]
    fn text_samples() {
        assert_eq!(decode_text_sample(&[0, 3, b'a', b'b', b'c', 0, 0]), "abc");
        assert_eq!(
            decode_text_sample(&[0, 6, 0xFE, 0xFF, 0, b'h', 0, b'i']),
            "hi"
        );
        assert_eq!(decode_text_sample(&[0, 99, b'x']), "x");
        assert_eq!(decode_text_sample(&[1]), "");
    }

    /// A chapter track's samples are read from the source with their start times.
    #[test]
    fn chapter_track_from_source() {
        let mut file = vec![0_u8; 20];
        file.extend_from_slice(&[0, 3, b'O', b'n', b'e', 0, 3, b'T', b'w', b'o']);
        let stbl = cat(&[
            full(*b"stts", 0, 0, &cat(&[be32(1), be32(2), be32(600)])),
            full(*b"stsz", 0, 0, &cat(&[be32(5), be32(2)])),
            full(*b"stsc", 0, 0, &cat(&[be32(1), be32(1), be32(2), be32(1)])),
            full(*b"stco", 0, 0, &cat(&[be32(1), be32(20)])),
        ]);
        let wrapped = crate::testutil::bx(*b"stbl", &stbl);
        let samples = SampleTable::parse(&Atom {
            kind: FourCc::new(*b"stbl"),
            body: &wrapped[8..],
            offset: 8,
        })
        .unwrap();
        let track = ParsedTrack {
            track: None,
            chapter_refs: vec![],
            timescale: 600,
            text_samples: Some(samples),
        };
        let chapters = read_chapter_track(&file, &track, 10);
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[1].title, "Two");
        assert_eq!(chapters[1].start, Duration::from_secs(1));
    }
}
