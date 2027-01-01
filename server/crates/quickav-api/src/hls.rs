//! Videos in segments (HTTP Live Streaming): what each address below `/items/{id}/hls` holds.

use std::fs::File;
use std::sync::Arc;

use quickav_http::Source;
use quickav_media::{Result, Segmented};
use serde::Serialize;

/// The type of playlists.
const PLAYLIST: &str = "application/vnd.apple.mpegurl";

/// One chapter in the list Apple's players read.
#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct ChapterEntry<'a> {
    /// Its number, counted from 1.
    chapter: usize,
    /// When it starts, in seconds.
    start_time: f64,
    /// How long it is, in seconds.
    duration: f64,
    /// Its title.
    titles: [ChapterTitle<'a>; 1],
}

/// The title of a chapter.
#[derive(Serialize)]
struct ChapterTitle<'a> {
    /// The language; files do not say.
    language: &'static str,
    /// The title.
    title: &'a str,
}

/// A file to send: its type, content and length.
pub(crate) struct Part {
    /// The content type.
    pub(crate) content_type: &'static str,
    /// The content.
    pub(crate) source: Source,
    /// Its length in bytes.
    pub(crate) length: u64,
}

impl Part {
    /// A part that is in memory.
    fn bytes(content_type: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            content_type,
            length: bytes.len() as u64,
            source: Source::new(move |buf, at| {
                let range = usize::try_from(at)
                    .ok()
                    .and_then(|start| bytes.get(start..start.checked_add(buf.len())?))
                    .ok_or(std::io::ErrorKind::UnexpectedEof)?;
                buf.copy_from_slice(range);
                Ok(())
            }),
        }
    }
}

/// Finds what an address holds: `main.m3u8`, `chapters.json`, and per track `index.m3u8`,
/// `init.mp4`, `{n}.m4s` or `{n}.vtt`. `None` when there is no such thing.
///
/// # Errors
///
/// When the file cannot be read.
pub(crate) fn part(video: &Segmented, file: File, address: &[&str]) -> Result<Option<Part>> {
    let playlist = |text: String| Part::bytes(PLAYLIST, text.into_bytes());
    let (track, name) = match address {
        ["main.m3u8"] => return Ok(Some(playlist(video.main_playlist()))),
        ["chapters.json"] => return Ok(video.chapters().and_then(|list| chapters(&list))),
        [track, name] => match track.parse::<u32>() {
            Ok(track) => (track, *name),
            Err(_) => return Ok(None),
        },
        _ => return Ok(None),
    };
    if name == "index.m3u8" {
        return Ok(video.playlist(track).map(playlist));
    }
    if name == "init.mp4" {
        return Ok(video
            .initialization(track)
            .map(|bytes| Part::bytes("video/mp4", bytes.to_vec())));
    }
    let Some((Ok(number), suffix)) = name
        .split_once('.')
        .map(|(number, suffix)| (number.parse::<u32>(), suffix))
    else {
        return Ok(None);
    };
    Ok(match suffix {
        "m4s" => video.segment(&file, track, number)?.map(|segment| {
            let (length, segment) = (segment.len(), Arc::new(segment));
            Part {
                content_type: "video/mp4",
                length,
                source: Source::new(move |buf, at| segment.read_exact_at(&file, buf, at)),
            }
        }),
        "vtt" => video
            .subtitles(&file, track, number)?
            .map(|text| Part::bytes("text/vtt", text.into_bytes())),
        _ => None,
    })
}

/// The chapters as JSON.
fn chapters(list: &[(f64, f64, &str)]) -> Option<Part> {
    let entries: Vec<ChapterEntry<'_>> = (1..)
        .zip(list)
        .map(|(chapter, &(start_time, duration, title))| ChapterEntry {
            chapter,
            start_time,
            duration,
            titles: [ChapterTitle {
                language: "und",
                title,
            }],
        })
        .collect();
    let bytes = serde_json::to_vec(&entries).ok()?;
    Some(Part::bytes("application/json", bytes))
}
