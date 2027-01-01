//! Subtitles as WebVTT: from 3GPP timed text (`tx3g`) and from WebVTT in MP4 (`wvtt`).

use std::fmt::Write as _;

use quickav_core::SubtitleFormat;

use crate::atom::{Atoms, find};
use crate::bytes::ByteReader;

/// One subtitle and when it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cue {
    /// Offset of its sample in the file.
    pub(super) offset: u64,
    /// Length of its sample.
    pub(super) size: u32,
    /// When it appears, in milliseconds.
    pub(super) start: u64,
    /// When it goes away, in milliseconds.
    pub(super) end: u64,
}

/// The `tx3g` style flags and the WebVTT tags for them.
const STYLES: [(u8, char); 3] = [(1, 'b'), (2, 'i'), (4, 'u')];

/// The start of every WebVTT segment: its times count from the start of the video.
pub(super) const HEADER: &str = "WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:0,LOCAL:00:00:00.000\n\n";

/// A time as WebVTT writes it: `01:02:03.456`, with as many hours as it takes.
fn clock(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        milliseconds % 1000
    )
}

/// Adds the cues of one sample to a WebVTT segment; nothing for a pause between subtitles.
pub(super) fn write_cues(out: &mut String, cue: &Cue, format: SubtitleFormat, sample: &[u8]) {
    let cues = match format {
        SubtitleFormat::Tx3g => vec![(String::new(), timed_text(sample))],
        SubtitleFormat::WebVtt => embedded_cues(sample),
        _ => return,
    };
    for (settings, text) in cues {
        // A blank line would end the cue.
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let space = if settings.is_empty() { "" } else { " " };
        let _ = write!(
            out,
            "{} --> {}{space}{settings}\n{}\n\n",
            clock(cue.start),
            clock(cue.end),
            lines.join("\n")
        );
    }
}

/// The cues of a `wvtt` sample: (settings, text), already written as WebVTT.
fn embedded_cues(sample: &[u8]) -> Vec<(String, String)> {
    Atoms::new(sample, 0)
        .map_while(Result::ok)
        .filter(|atom| atom.kind.0 == *b"vttc")
        .map(|cue| {
            let text = |kind| {
                find(cue.children(), kind)
                    .map(|atom| String::from_utf8_lossy(atom.body).replace('\r', "\n"))
                    .unwrap_or_default()
            };
            (text(*b"sttg").replace('\n', " "), text(*b"payl"))
        })
        .collect()
}

/// The text of a `tx3g` sample, with bold, italic and underlined parts as WebVTT tags.
fn timed_text(sample: &[u8]) -> String {
    let mut reader = ByteReader::new(sample, "tx3g");
    let Ok(length) = reader.u16() else {
        return String::new();
    };
    let length = usize::from(length).min(reader.remaining());
    let Ok(bytes) = reader.bytes(length) else {
        return String::new();
    };
    let wide = |units: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = units
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| read(pair))
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes {
        [0xFE, 0xFF, units @ ..] => wide(units, u16::from_be_bytes),
        [0xFF, 0xFE, units @ ..] => wide(units, u16::from_le_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    };
    let styles = styles(reader.rest());

    let (mut out, mut open) = (String::with_capacity(text.len()), 0);
    let change = |out: &mut String, open: &mut u8, wanted: u8| {
        if *open == wanted {
            return;
        }
        // Tags nest: all are closed in reverse, then the wanted ones opened.
        for (flag, tag) in STYLES.iter().rev().filter(|style| *open & style.0 != 0) {
            let _ = (flag, write!(out, "</{tag}>"));
        }
        for (_, tag) in STYLES.iter().filter(|style| wanted & style.0 != 0) {
            let _ = write!(out, "<{tag}>");
        }
        *open = wanted;
    };
    for (index, character) in text.chars().enumerate() {
        let wanted = styles
            .iter()
            .find(|(start, end, _)| (*start..*end).contains(&index))
            .map_or(0, |style| style.2);
        change(&mut out, &mut open, wanted);
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            other => out.push(other),
        }
    }
    change(&mut out, &mut open, 0);
    out
}

/// The style records after a sample's text: (first character, end, style flags).
fn styles(boxes: &[u8]) -> Vec<(usize, usize, u8)> {
    let Some(styl) = find(Atoms::new(boxes, 0), *b"styl") else {
        return Vec::new();
    };
    let Some((_, records)) = styl.body.split_first_chunk::<2>() else {
        return Vec::new();
    };
    records
        .as_chunks::<12>()
        .0
        .iter()
        .map(|record| {
            let number = |at: usize| usize::from(u16::from_be_bytes([record[at], record[at + 1]]));
            (number(0), number(2), record[6] & 7)
        })
        .collect()
}

/// Unit tests for the conversion to WebVTT.
#[cfg(test)]
mod tests {
    use quickav_core::SubtitleFormat;

    use super::{Cue, clock, write_cues};
    use crate::testutil::{be16, bx, cat};

    /// The WebVTT of one sample shown from 1 to 2.5 seconds.
    fn cue(format: SubtitleFormat, sample: &[u8]) -> String {
        let (mut out, mut cue) = (String::new(), None);
        write_cues(
            &mut out,
            cue.insert(Cue {
                offset: 0,
                size: 0,
                start: 1000,
                end: 2500,
            }),
            format,
            sample,
        );
        out
    }

    /// A `tx3g` sample: the text with its length, then style records.
    fn sample(text: &[u8], styles: &[[u16; 3]]) -> Vec<u8> {
        let records = styles.iter().flat_map(|&[start, end, face]| {
            let face = u8::try_from(face).unwrap();
            cat(&[
                be16(start),
                be16(end),
                be16(1),
                vec![face, 18, 255, 255, 255, 255],
            ])
        });
        let count = be16(u16::try_from(styles.len()).unwrap());
        cat(&[
            be16(u16::try_from(text.len()).unwrap()),
            text.to_vec(),
            bx(*b"styl", &cat(&[count, records.collect()])),
        ])
    }

    /// Times go past a day of hours.
    #[test]
    fn clocks() {
        assert_eq!(clock(0), "00:00:00.000");
        assert_eq!(clock(3_723_456), "01:02:03.456");
        assert_eq!(clock(254_744_009), "70:45:44.009");
    }

    /// Letters of any alphabet, markup characters, styles, and pauses.
    #[test]
    fn timed_text() {
        let text = |sample: &[u8]| cue(SubtitleFormat::Tx3g, sample);
        let line = |text: &str| format!("00:00:01.000 --> 00:00:02.500\n{text}\n\n");
        assert_eq!(text(&[0, 0]), "", "a pause");
        assert_eq!(text(&[]), "", "damaged");
        assert_eq!(text(&[0, 9, b'H', b'i']), line("Hi"), "cut short");
        assert_eq!(
            text(&sample("Blåbær & <is>\r\n\r\n日本".as_bytes(), &[])),
            line("Blåbær &amp; &lt;is&gt;\n日本")
        );
        assert_eq!(text(&sample(b"\xFE\xFF\0H\0e\0i", &[])), line("Hei"));
        assert_eq!(
            text(&sample("Så fint!".as_bytes(), &[[0, 2, 2], [3, 7, 3]])),
            line("<i>Så</i> <b><i>fint</i></b>!")
        );
    }

    /// WebVTT in MP4 keeps its text and settings; empty cues are pauses.
    #[test]
    fn webvtt() {
        let text = |sample: &[u8]| cue(SubtitleFormat::WebVtt, sample);
        assert_eq!(text(&bx(*b"vtte", b"")), "");
        let first = bx(
            *b"vttc",
            &cat(&[bx(*b"sttg", b"line:10%"), bx(*b"payl", b"<i>Hi</i>\nyou")]),
        );
        let second = bx(*b"vttc", &bx(*b"payl", b"Both"));
        assert_eq!(
            text(&cat(&[first, second])),
            "00:00:01.000 --> 00:00:02.500 line:10%\n<i>Hi</i>\nyou\n\n\
             00:00:01.000 --> 00:00:02.500\nBoth\n\n"
        );
    }
}
