//! iTunes-style metadata (`meta`/`ilst`), in the vocabulary ViDL writes.

use quickav_core::{
    Advisory, ArtworkRef, ImageFormat, MediaKind, Metadata, NumberOfTotal, ResolutionClass,
};

use crate::atom::Atom;
use crate::bytes::ByteReader;
use crate::credits;
use crate::genres::id3_genre;

/// `data` atom type: UTF-16 (big-endian) text.
const TYPE_UTF16: u32 = 2;
/// `data` atom type: JPEG image.
const TYPE_JPEG: u32 = 13;
/// `data` atom type: PNG image.
const TYPE_PNG: u32 = 14;
/// `data` atom type: big-endian signed integer.
const TYPE_SIGNED: u32 = 21;
/// `data` atom type: BMP image.
const TYPE_BMP: u32 = 27;

/// The payload of one `data` atom.
#[derive(Clone, Copy, Debug)]
struct DataAtom<'a> {
    /// The well-known type indicator.
    type_code: u32,
    /// The value bytes.
    value: &'a [u8],
    /// Absolute file offset of `value`.
    offset: u64,
}

impl DataAtom<'_> {
    /// Decodes the value as text — UTF-16BE for type 2, UTF-8 (type 1) otherwise — trimming
    /// trailing NULs.
    fn text(&self) -> Option<String> {
        let text = match self.type_code {
            TYPE_UTF16 => {
                let units: Vec<u16> = self
                    .value
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| u16::from_be_bytes(pair))
                    .collect();
                String::from_utf16_lossy(&units)
            }
            _ => String::from_utf8_lossy(self.value).into_owned(),
        };
        let text = text.trim_end_matches('\0').to_owned();
        (!text.is_empty()).then_some(text)
    }

    /// Decodes the value as a big-endian integer of 1–8 bytes: sign-extended for type 21,
    /// unsigned for every other type (22, or the implicit type 0 of `gnre`).
    fn integer(&self) -> Option<i64> {
        if self.value.is_empty() || self.value.len() > 8 {
            return None;
        }
        let mut raw = 0_u64;
        for &byte in self.value {
            raw = (raw << 8) | u64::from(byte);
        }
        if self.type_code == TYPE_SIGNED && self.value.len() < 8 {
            let bits = self.value.len() * 8;
            let shift = 64 - bits;
            // Sign-extend from the value's width.
            #[expect(
                clippy::cast_possible_wrap,
                reason = "deliberate two's complement reinterpretation"
            )]
            return Some(((raw << shift) as i64) >> shift);
        }
        i64::try_from(raw).ok()
    }

    /// Decodes a binary "number of total" pair (`trkn`, `disk`): pad, number, total.
    fn number_of_total(&self) -> Option<NumberOfTotal> {
        let mut reader = ByteReader::new(self.value, "number of total");
        reader.skip(2).ok()?;
        let number = u32::from(reader.u16().ok()?);
        let total = reader.u16().ok().map(u32::from).filter(|&total| total > 0);
        (number > 0).then_some(NumberOfTotal { number, total })
    }

    /// Interprets the value as an image, sniffing the format when the type is generic.
    fn artwork(&self) -> Option<ArtworkRef> {
        let format = match self.type_code {
            TYPE_JPEG => ImageFormat::Jpeg,
            TYPE_PNG => ImageFormat::Png,
            TYPE_BMP => ImageFormat::Bmp,
            _ if self.value.starts_with(&[0xFF, 0xD8]) => ImageFormat::Jpeg,
            _ if self.value.starts_with(b"\x89PNG") => ImageFormat::Png,
            _ => return None,
        };
        Some(ArtworkRef {
            format,
            offset: self.offset,
            length: self.value.len() as u64,
        })
    }
}

/// Decodes a `data` atom.
fn parse_data<'a>(atom: &Atom<'a>) -> Option<DataAtom<'a>> {
    let mut reader = atom.reader("data");
    let type_code = reader.u32().ok()? & 0x00FF_FFFF;
    reader.skip(4).ok()?; // locale
    let start = reader.position();
    Some(DataAtom {
        type_code,
        value: reader.rest(),
        offset: atom.offset + start as u64,
    })
}

/// Reads the string of a `mean` or `name` atom inside a freeform tag (a full box).
fn freeform_string(atom: &Atom<'_>) -> Option<String> {
    let body = atom.body.get(4..)?;
    Some(
        String::from_utf8_lossy(body)
            .trim_end_matches('\0')
            .to_owned(),
    )
}

/// Finds the `ilst` box under a `meta` box. `meta` is a full box in MP4 files but a plain
/// box in some QuickTime files, so both layouts are recognised by where `hdlr` sits.
pub(crate) fn find_ilst<'a>(meta: &Atom<'a>) -> Option<Atom<'a>> {
    let skip = if meta.body.get(4..8) == Some(b"hdlr") {
        0
    } else {
        4
    };
    meta.children_after(skip)
        .map_while(Result::ok)
        .find(|atom| atom.kind.0 == *b"ilst")
}

/// Reads every tag of an `ilst` box into a [`Metadata`]. Unknown and malformed tags are
/// skipped.
pub(crate) fn parse_ilst(ilst: &Atom<'_>) -> Metadata {
    let mut metadata = Metadata::default();
    // Movement number and count are separate tags, in any order.
    let (mut movement, mut movements) = (None, None);
    for item in ilst.children().map_while(Result::ok) {
        if item.kind.0 == *b"----" {
            parse_freeform(&item, &mut metadata);
            continue;
        }
        let values: Vec<DataAtom<'_>> = item
            .children()
            .map_while(Result::ok)
            .filter(|child| child.kind.0 == *b"data")
            .filter_map(|child| parse_data(&child))
            .collect();
        let Some(first) = values.first() else {
            continue;
        };
        match &item.kind.0 {
            b"\xA9mvi" => movement = first.integer().and_then(|v| u32::try_from(v).ok()),
            b"\xA9mvc" => movements = first.integer().and_then(|v| u32::try_from(v).ok()),
            key => apply(&mut metadata, *key, first, &values),
        }
    }
    metadata.movement_number = movement
        .filter(|&number| number > 0)
        .map(|number| NumberOfTotal {
            number,
            total: movements.filter(|&total| total > 0),
        });
    credits::derive(&mut metadata);
    metadata
}

/// Stores one decoded tag in the metadata.
fn apply(metadata: &mut Metadata, key: [u8; 4], first: &DataAtom<'_>, all: &[DataAtom<'_>]) {
    let small = |data: &DataAtom<'_>| data.integer().and_then(|v| u8::try_from(v).ok());
    let whole = |data: &DataAtom<'_>| data.integer().and_then(|v| u32::try_from(v).ok());
    match &key {
        b"\xA9nam" => metadata.title = first.text(),
        b"sonm" => metadata.sort_title = first.text(),
        b"\xA9ART" => metadata.artist = first.text(),
        b"soar" => metadata.sort_artist = first.text(),
        b"aART" => metadata.album_artist = first.text(),
        b"\xA9alb" => metadata.album = first.text(),
        b"soal" => metadata.sort_album = first.text(),
        b"\xA9wrt" => metadata.composer = first.text(),
        b"tvsh" => metadata.show = first.text(),
        b"sosn" => metadata.sort_show = first.text(),
        b"tvsn" => metadata.season = whole(first),
        b"tves" => metadata.episode = whole(first),
        b"tven" => metadata.episode_id = first.text(),
        b"tvnn" => metadata.network = first.text(),
        b"stik" => metadata.kind = small(first).map(MediaKind::from_stik),
        b"hdvd" => metadata.resolution_class = small(first).map(ResolutionClass::from_hdvd),
        b"rtng" => metadata.advisory = small(first).map(Advisory::from_rtng),
        b"\xA9day" => metadata.date = first.text(),
        b"\xA9gen" => metadata.genre = first.text(),
        b"gnre" => {
            if metadata.genre.is_none() {
                let index = first.integer().and_then(|v| u16::try_from(v).ok());
                metadata.genre = index.and_then(id3_genre).map(str::to_owned);
            }
        }
        b"desc" => metadata.description = first.text(),
        b"ldes" => metadata.long_description = first.text(),
        b"sdes" => metadata.show_description = first.text(),
        b"keyw" => metadata.keywords = first.text(),
        b"\xA9grp" => metadata.grouping = first.text(),
        b"\xA9cmt" => metadata.comment = first.text(),
        b"cprt" => metadata.copyright = first.text(),
        b"trkn" => metadata.track_number = first.number_of_total(),
        b"disk" => metadata.disc_number = first.number_of_total(),
        b"covr" => metadata.artwork = all.iter().filter_map(DataAtom::artwork).collect(),
        b"\xA9wrk" => metadata.work = first.text(),
        b"\xA9mvn" => metadata.movement = first.text(),
        b"shwm" => metadata.show_movement = small(first) == Some(1),
        _ => {}
    }
}

/// Reads a freeform (`----`) tag: `mean`, `name` and `data` children (several values are
/// joined by newlines).
fn parse_freeform(item: &Atom<'_>, metadata: &mut Metadata) {
    let mut name = None;
    let mut values = Vec::new();
    for child in item.children().map_while(Result::ok) {
        match &child.kind.0 {
            b"name" => name = freeform_string(&child),
            b"data" => values.extend(parse_data(&child).and_then(|data| data.text())),
            _ => {}
        }
    }
    if let Some(name) = name
        && !values.is_empty()
    {
        metadata.freeform.insert(name, values.join("\n"));
    }
}

/// Unit tests with a synthetic `ilst` in ViDL's layout.
#[cfg(test)]
mod tests {
    use super::{find_ilst, parse_ilst};
    use crate::atom::Atom;
    use crate::testutil::{be16, be32, bx, cat, full};
    use quickav_core::FourCc;
    use quickav_core::{Advisory, ImageFormat, Job, MediaKind, ResolutionClass};

    /// Builds a tag atom holding one `data` atom of the given type.
    fn tag(key: [u8; 4], type_code: u32, value: &[u8]) -> Vec<u8> {
        bx(
            key,
            &bx(*b"data", &cat(&[be32(type_code), be32(0), value.to_vec()])),
        )
    }

    /// Builds a freeform tag in the `com.apple.iTunes` namespace.
    fn freeform(name: &str, value: &str) -> Vec<u8> {
        bx(
            *b"----",
            &cat(&[
                full(*b"mean", 0, 0, b"com.apple.iTunes"),
                full(*b"name", 0, 0, name.as_bytes()),
                bx(
                    *b"data",
                    &cat(&[be32(1), be32(0), value.as_bytes().to_vec()]),
                ),
            ]),
        )
    }

    /// Parses an `ilst` body placed at file offset 1000.
    fn parse(body: &[u8]) -> quickav_core::Metadata {
        parse_ilst(&Atom {
            kind: FourCc::new(*b"ilst"),
            body,
            offset: 1000,
        })
    }

    /// Every ViDL tag lands in its field, including whole-number seasons and episodes.
    #[test]
    fn vidl_tags() {
        let body = cat(&[
            tag(*b"\xA9nam", 1, "Episode title".as_bytes()),
            tag(*b"\xA9ART", 1, b"Channel"),
            tag(*b"aART", 1, b"Channel"),
            tag(*b"\xA9alb", 1, b"Channel"),
            tag(*b"tvsh", 1, b"Channel"),
            tag(*b"stik", 21, &[10]),
            tag(*b"hdvd", 21, &[3]),
            tag(*b"\xA9day", 1, b"2025-03-14"),
            tag(*b"tves", 21, &be32(268)),
            tag(*b"tvsn", 21, &be32(1)),
            tag(*b"tven", 1, b"abc123"),
            tag(*b"tvnn", 1, b"youtube"),
            tag(*b"desc", 1, b"short"),
            tag(*b"ldes", 1, b"long"),
            tag(*b"sdes", 1, b"channel description"),
            tag(*b"keyw", 1, b"#tag"),
            tag(*b"rtng", 21, &[1]),
            tag(*b"\xA9grp", 1, b"Shorts"),
            freeform("VIDEO_URL", "https://example.invalid/v"),
            freeform("EPISODE_ORDER", "channel"),
        ]);
        let metadata = parse(&body);
        assert_eq!(metadata.title.as_deref(), Some("Episode title"));
        assert_eq!(metadata.show.as_deref(), Some("Channel"));
        assert_eq!(metadata.kind, Some(MediaKind::TvShow));
        assert_eq!(metadata.resolution_class, Some(ResolutionClass::Uhd));
        assert_eq!(metadata.episode, Some(268));
        assert_eq!(metadata.season, Some(1));
        assert_eq!(metadata.advisory, Some(Advisory::Explicit));
        assert_eq!(metadata.grouping.as_deref(), Some("Shorts"));
        assert_eq!(metadata.year(), Some(2025));
        assert!(metadata.is_vidl());
        assert_eq!(metadata.freeform["EPISODE_ORDER"], "channel");
    }

    /// Music tags: binary track/disc pairs, ID3 genre fallback, and artwork locations.
    #[test]
    fn music_tags_and_artwork() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0];
        let body = cat(&[
            tag(*b"trkn", 0, &cat(&[be16(0), be16(3), be16(12), be16(0)])),
            tag(*b"disk", 0, &cat(&[be16(0), be16(1), be16(0)])),
            tag(*b"gnre", 0, &be16(18)),
            tag(*b"covr", 0, &jpeg),
        ]);
        let metadata = parse(&body);
        let track = metadata.track_number.unwrap();
        assert_eq!((track.number, track.total), (3, Some(12)));
        assert_eq!(metadata.disc_number.unwrap().total, None);
        assert_eq!(metadata.genre.as_deref(), Some("Rock"));
        let art = metadata.artwork[0];
        assert_eq!(art.format, ImageFormat::Jpeg);
        assert_eq!(art.length, 4);
        // The offset points at the image bytes themselves (ilst body starts at 1000).
        let position = body.windows(4).position(|window| window == jpeg).unwrap();
        assert_eq!(art.offset, 1000 + position as u64);
    }

    /// Signed integers sign-extend; UTF-16 text decodes; empty and oversized values are
    /// ignored.
    #[test]
    fn value_decoding() {
        let utf16: Vec<u8> = "Tïtle".encode_utf16().flat_map(u16::to_be_bytes).collect();
        let body = cat(&[
            tag(*b"\xA9nam", 2, &utf16),
            tag(*b"tvsn", 21, &[0xFF]),
            tag(*b"tves", 21, &[0; 9]),
            tag(*b"\xA9alb", 1, b""),
        ]);
        let metadata = parse(&body);
        assert_eq!(metadata.title.as_deref(), Some("Tïtle"));
        assert_eq!(metadata.season, None); // -1 is not a valid season
        assert_eq!(metadata.episode, None);
        assert_eq!(metadata.album, None);
    }

    /// Classical music tags: work, movement name, movement number and count, and the
    /// "show work and movement" flag.
    #[test]
    fn work_and_movement() {
        let body = cat(&[
            tag(*b"\xA9mvc", 21, &be16(4)),
            tag(*b"\xA9wrk", 1, b"Symphony No. 5"),
            tag(*b"\xA9mvn", 1, b"Allegro con brio"),
            tag(*b"\xA9mvi", 21, &be16(1)),
            tag(*b"shwm", 21, &[1]),
        ]);
        let metadata = parse(&body);
        assert_eq!(metadata.work.as_deref(), Some("Symphony No. 5"));
        assert_eq!(metadata.movement.as_deref(), Some("Allegro con brio"));
        let number = metadata.movement_number.unwrap();
        assert_eq!((number.number, number.total), (1, Some(4)));
        assert!(metadata.show_movement);
        // A count without a number is no movement number.
        let metadata = parse(&tag(*b"\xA9mvc", 21, &be16(4)));
        assert_eq!(metadata.movement_number, None);
    }

    /// A freeform tag with several values keeps them all, joined by newlines.
    #[test]
    fn freeform_with_several_values() {
        let data = |text: &str| {
            bx(
                *b"data",
                &cat(&[be32(1), be32(0), text.as_bytes().to_vec()]),
            )
        };
        let body = bx(
            *b"----",
            &cat(&[
                full(*b"mean", 0, 0, b"com.apple.iTunes"),
                full(*b"name", 0, 0, b"PERFORMER"),
                data("Anne (violin)"),
                data("Bob (piano)"),
            ]),
        );
        let metadata = parse(&body);
        assert_eq!(metadata.freeform["PERFORMER"], "Anne (violin)\nBob (piano)");
        assert_eq!(metadata.credits.len(), 2);
    }

    /// The rating, cast and crew, and music credits come from their freeform tags,
    /// whatever the case of the tag names.
    #[test]
    fn rating_people_and_credits() {
        let movi = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>cast</key><array>
    <dict><key>name</key><string>Al Pacino</string><key>character</key><string>Vincent Hanna</string></dict>
    <dict><key>name</key><string>Robert De Niro</string></dict>
  </array>
  <key>directors</key><array><dict><key>name</key><string>Michael Mann</string></dict></array>
  <key>producers</key><array><dict><key>name</key><string>Art Linson</string></dict></array>
  <key>screenwriters</key><array><dict><key>name</key><string>Michael Mann</string></dict></array>
  <key>studio</key><string>Warner Bros.</string>
</dict></plist>"#;
        let body = cat(&[
            freeform("iTunEXTC", "mpaa|R|400|"),
            freeform("iTunMOVI", movi),
            freeform("INVOLVEDPEOPLE", "Producer:Jane Doe;Engineer: John Roe"),
            freeform("performer", "Anne (violin)\nThe Quartet"),
        ]);
        let metadata = parse(&body);
        assert_eq!(metadata.rating.as_deref(), Some("R"));
        let people: Vec<_> = metadata
            .people
            .iter()
            .map(|p| (p.job, p.name.as_str(), p.character.as_deref()))
            .collect();
        assert_eq!(
            people,
            [
                (Job::Cast, "Al Pacino", Some("Vincent Hanna")),
                (Job::Cast, "Robert De Niro", None),
                (Job::Director, "Michael Mann", None),
                (Job::Producer, "Art Linson", None),
                (Job::Screenwriter, "Michael Mann", None),
            ]
        );
        let credits: Vec<_> = metadata
            .credits
            .iter()
            .map(|c| (c.role.as_deref(), c.name.as_str()))
            .collect();
        assert_eq!(
            credits,
            [
                (Some("Producer"), "Jane Doe"),
                (Some("Engineer"), "John Roe"),
                (Some("violin"), "Anne"),
                (None, "The Quartet"),
            ]
        );
    }

    /// Damaged or unexpected values give nothing rather than garbage.
    #[test]
    fn damaged_freeform_values() {
        let body = cat(&[
            freeform("iTunEXTC", "no bars here"),
            freeform(
                "iTunMOVI",
                "<plist><dict><key>cast</key><array><dict><key>name",
            ),
            freeform("involvedpeople", " ; :Nobody; Role: ;"),
        ]);
        let metadata = parse(&body);
        assert_eq!(metadata.rating, None);
        assert_eq!(metadata.people, []);
        assert_eq!(metadata.credits, []);
        assert_eq!(parse(&freeform("iTunEXTC", "mpaa||0|")).rating, None);
    }

    /// `ilst` is found under both full-box and plain-box `meta` layouts.
    #[test]
    fn finds_ilst_in_both_meta_layouts() {
        let hdlr = full(
            *b"hdlr",
            0,
            0,
            &cat(&[vec![0; 4], b"mdir".to_vec(), vec![0; 13]]),
        );
        let ilst = bx(*b"ilst", &tag(*b"\xA9nam", 1, b"x"));
        let iso = cat(&[vec![0; 4], hdlr.clone(), ilst.clone()]);
        let quicktime = cat(&[hdlr, ilst]);
        for body in [iso, quicktime] {
            let meta = Atom {
                kind: FourCc::new(*b"meta"),
                body: &body,
                offset: 0,
            };
            assert!(find_ilst(&meta).is_some());
        }
    }
}
