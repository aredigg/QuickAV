//! Track boxes (`trak`): header, media header, handler and sample description.

use std::time::Duration;

use quickshow_core::{FourCc, Language, Track, TrackKind};

use crate::atom::Atom;
use crate::error::{ProbeError, Result};
use crate::sample_entry::{Handler, parse_entry};
use crate::sample_table::SampleTable;

/// `hdlr` names muxers write by default; these are not real track titles.
const DEFAULT_HANDLER_NAMES: [&str; 12] = [
    "",
    "VideoHandler",
    "SoundHandler",
    "SubtitleHandler",
    "TextHandler",
    "Core Media Video",
    "Core Media Audio",
    "Core Media Text",
    "Core Media Closed Caption",
    "GPAC ISO Video Handler",
    "GPAC ISO Audio Handler",
    "ETI ISO Video Media Handler",
];

/// One parsed `trak` box, with the extra information the probe needs to finish the file:
/// chapter references and, for text tracks, the sample table.
#[derive(Clone, Debug)]
pub(crate) struct ParsedTrack {
    /// The listed track, or `None` for handler types QuickShow does not list.
    pub(crate) track: Option<Track>,
    /// Track IDs this track references as its chapter list (`tref`/`chap`).
    pub(crate) chapter_refs: Vec<u32>,
    /// The media timescale (units per second) of the track.
    pub(crate) timescale: u32,
    /// The sample table, kept only for text tracks (possible chapter tracks).
    pub(crate) text_samples: Option<SampleTable>,
}

/// The fields of a `tkhd` box the probe uses.
struct TrackHeader {
    /// The track ID.
    id: u32,
    /// Whether the enabled flag is set.
    enabled: bool,
    /// The alternate group.
    alternate_group: u16,
}

/// Parses a `tkhd` box.
fn parse_tkhd(tkhd: &Atom<'_>) -> Result<TrackHeader> {
    let mut reader = tkhd.reader("tkhd");
    let (version, flags) = reader.full_box_header()?;
    reader.versioned_u64(version)?; // creation time
    reader.versioned_u64(version)?; // modification time
    let id = reader.u32()?;
    reader.skip(4)?; // reserved
    reader.versioned_u64(version)?; // duration (movie timescale)
    reader.skip(8 + 2)?; // reserved, layer
    let alternate_group = reader.u16()?;
    Ok(TrackHeader {
        id,
        enabled: flags & 1 != 0,
        alternate_group,
    })
}

/// The fields of an `mdhd` box the probe uses.
struct MediaHeader {
    /// Units per second of the media's time values.
    timescale: u32,
    /// The media duration in `timescale` units, when known.
    duration: Option<u64>,
    /// The ISO 639-2/T language.
    language: Option<Language>,
}

/// Parses an `mdhd` box.
fn parse_mdhd(mdhd: &Atom<'_>) -> Result<MediaHeader> {
    let mut reader = mdhd.reader("mdhd");
    let (version, _) = reader.full_box_header()?;
    reader.versioned_u64(version)?; // creation time
    reader.versioned_u64(version)?; // modification time
    let timescale = reader.u32()?;
    let duration = reader.versioned_u64(version)?;
    let language = Language::from_packed_iso639(reader.u16()?);
    let unknown =
        duration == 0 || duration == u64::MAX || (version == 0 && duration == u64::from(u32::MAX));
    Ok(MediaHeader {
        timescale,
        duration: (!unknown).then_some(duration),
        language,
    })
}

/// Converts a duration in timescale units to a [`Duration`]; `None` for a zero timescale.
pub(crate) fn to_duration(units: u64, timescale: u32) -> Option<Duration> {
    (timescale != 0).then(|| {
        let scale = u64::from(timescale);
        let seconds = units / scale;
        // The remainder is below the timescale, so the nanosecond value fits in u32.
        let nanos = u32::try_from((units % scale) * 1_000_000_000 / scale).unwrap_or(0);
        Duration::new(seconds, nanos)
    })
}

/// Parses a `trak` box.
///
/// # Errors
///
/// Fails when the track header, media header or handler is missing or truncated. Problems
/// in optional parts (sample description, sample table, names) leave fields empty instead.
pub(crate) fn parse_trak(trak: &Atom<'_>) -> Result<ParsedTrack> {
    let header = parse_tkhd(
        &trak
            .child(*b"tkhd")
            .ok_or(ProbeError::Malformed("trak without tkhd"))?,
    )?;
    let mdia = trak
        .child(*b"mdia")
        .ok_or(ProbeError::Malformed("trak without mdia"))?;
    let media_header = parse_mdhd(
        &mdia
            .child(*b"mdhd")
            .ok_or(ProbeError::Malformed("mdia without mdhd"))?,
    )?;
    let hdlr = mdia
        .child(*b"hdlr")
        .ok_or(ProbeError::Malformed("mdia without hdlr"))?;
    let mut reader = hdlr.reader("hdlr");
    reader.full_box_header()?;
    reader.skip(4)?; // pre_defined (QuickTime: component type)
    let handler_code: FourCc = reader.fourcc()?;
    reader.skip(12)?;
    let handler = Handler::from_code(handler_code);
    let mut handler_name = reader.c_string();
    // QuickTime writes a Pascal string: a length byte, then the name.
    if let Some(first) = handler_name.bytes().next()
        && usize::from(first) == handler_name.len() - 1
    {
        handler_name.remove(0);
    }

    let stbl = mdia.child(*b"minf").and_then(|minf| minf.child(*b"stbl"));
    let samples = stbl
        .map(|stbl| SampleTable::parse(&stbl))
        .transpose()
        .unwrap_or_default();
    let entry = stbl
        .and_then(|stbl| stbl.child(*b"stsd"))
        .and_then(|stsd| stsd.children_after(8).map_while(Result::ok).next());
    let kind = match entry {
        Some(entry) => parse_entry(&entry, handler).unwrap_or(None),
        None => None,
    };

    let duration = media_header
        .duration
        .and_then(|units| to_duration(units, media_header.timescale));
    let kind =
        kind.map(|kind| finish_kind(kind, samples.as_ref(), media_header.timescale, duration));

    let language = mdia
        .child(*b"elng")
        .and_then(|elng| {
            let mut reader = elng.reader("elng");
            reader.full_box_header().ok()?;
            Language::new(&reader.c_string())
        })
        .or(media_header.language);

    let title = trak
        .child(*b"udta")
        .and_then(|udta| udta.child(*b"name"))
        .map(|name| {
            String::from_utf8_lossy(name.body)
                .trim_end_matches('\0')
                .to_owned()
        })
        .filter(|name| !name.is_empty())
        .or_else(|| {
            (!DEFAULT_HANDLER_NAMES.contains(&handler_name.trim()))
                .then(|| handler_name.trim().to_owned())
        });

    let chapter_refs = trak
        .child(*b"tref")
        .and_then(|tref| tref.child(*b"chap"))
        .map(|chap| {
            chap.body
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&id| u32::from_be_bytes(id))
                .collect()
        })
        .unwrap_or_default();

    let is_text = handler == Handler::Text;
    Ok(ParsedTrack {
        track: kind.map(|kind| Track {
            id: header.id,
            language,
            title,
            enabled: header.enabled,
            alternate_group: header.alternate_group,
            duration,
            kind,
        }),
        chapter_refs,
        timescale: media_header.timescale,
        text_samples: if is_text { samples } else { None },
    })
}

/// Fills in what the sample table adds to a track: frame rate for video and a derived
/// average bitrate when the file states none.
fn finish_kind(
    mut kind: TrackKind,
    samples: Option<&SampleTable>,
    timescale: u32,
    duration: Option<Duration>,
) -> TrackKind {
    let Some(samples) = samples else { return kind };
    let derived = duration.filter(|d| !d.is_zero()).and_then(|d| {
        let bits = u128::from(samples.total_size()) * 8 * 1000;
        u32::try_from(bits / d.as_millis().max(1)).ok()
    });
    match &mut kind {
        TrackKind::Video(video) => {
            video.frame_rate = samples.frame_rate(timescale);
            video.average_bitrate = video.average_bitrate.or(derived);
        }
        TrackKind::Audio(audio) => audio.average_bitrate = audio.average_bitrate.or(derived),
        TrackKind::Subtitle(_) => {}
    }
    kind
}

/// Unit tests with a synthetic track.
#[cfg(test)]
mod tests {
    use super::{parse_trak, to_duration};
    use crate::atom::Atom;
    use crate::testutil::{be16, be32, bx, cat, full};
    use quickshow_core::{FourCc, TrackKind};
    use std::time::Duration;

    /// Builds a `tkhd` body (version 0) with the given ID and flags.
    fn tkhd(id: u32, flags: u32) -> Vec<u8> {
        let body = cat(&[
            vec![0; 8],
            be32(id),
            vec![0; 4],
            be32(0),
            vec![0; 10],
            be16(1),
            vec![0; 2 + 2 + 36 + 8],
        ]);
        full(*b"tkhd", 0, flags, &body)
    }

    /// Builds an `mdhd` body (version 0) with timescale, duration and packed language.
    fn mdhd(timescale: u32, duration: u32, language: u16) -> Vec<u8> {
        full(
            *b"mdhd",
            0,
            0,
            &cat(&[
                vec![0; 8],
                be32(timescale),
                be32(duration),
                be16(language),
                be16(0),
            ]),
        )
    }

    /// Builds an `hdlr` box with handler type and name.
    fn hdlr(handler: [u8; 4], name: &str) -> Vec<u8> {
        let mut body = cat(&[
            vec![0; 4],
            handler.to_vec(),
            vec![0; 12],
            name.as_bytes().to_vec(),
        ]);
        body.push(0);
        full(*b"hdlr", 0, 0, &body)
    }

    /// A subtitle track: language, custom handler name as title, chapter references kept.
    #[test]
    fn subtitle_track_fields() {
        let entry = bx(*b"tx3g", &[0; 38]);
        let stsd = full(*b"stsd", 0, 0, &cat(&[be32(1), entry]));
        let stts = full(*b"stts", 0, 0, &cat(&[be32(1), be32(2), be32(500)]));
        let stbl = bx(*b"stbl", &cat(&[stsd, stts]));
        let eng = (5 << 10) | (14 << 5) | 7; // "eng"
        let mdia = bx(
            *b"mdia",
            &cat(&[
                mdhd(1000, 1000, eng),
                hdlr(*b"sbtl", "English SDH"),
                bx(*b"minf", &stbl),
            ]),
        );
        let trak_body = cat(&[tkhd(3, 1), bx(*b"tref", &bx(*b"chap", &be32(9))), mdia]);
        let parsed = parse_trak(&Atom {
            kind: FourCc::new(*b"trak"),
            body: &trak_body,
            offset: 0,
        })
        .unwrap();
        let track = parsed.track.unwrap();
        assert_eq!(track.id, 3);
        assert!(track.enabled);
        assert_eq!(track.language.unwrap().as_str(), "eng");
        assert_eq!(track.title.as_deref(), Some("English SDH"));
        assert_eq!(track.duration, Some(Duration::from_secs(1)));
        assert!(matches!(track.kind, TrackKind::Subtitle(_)));
        assert_eq!(parsed.chapter_refs, vec![9]);
        assert!(parsed.text_samples.is_some());
    }

    /// Default handler names are not titles; unlisted handlers give no track.
    #[test]
    fn default_names_and_unlisted_handlers() {
        let mdia = bx(
            *b"mdia",
            &cat(&[mdhd(600, 0, 0), hdlr(*b"tmcd", "TimeCodeHandler")]),
        );
        let trak_body = cat(&[tkhd(4, 0), mdia]);
        let parsed = parse_trak(&Atom {
            kind: FourCc::new(*b"trak"),
            body: &trak_body,
            offset: 0,
        })
        .unwrap();
        assert!(parsed.track.is_none());

        let missing = tkhd(5, 0);
        assert!(
            parse_trak(&Atom {
                kind: FourCc::new(*b"trak"),
                body: &missing,
                offset: 0
            })
            .is_err()
        );
    }

    /// Timescale conversion keeps sub-second precision and rejects a zero timescale.
    #[test]
    fn timescale_conversion() {
        assert_eq!(
            to_duration(90_000 * 3 + 45_000, 90_000),
            Some(Duration::from_millis(3500))
        );
        assert_eq!(to_duration(1, 0), None);
    }
}
