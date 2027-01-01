//! Videos as HTTP Live Streaming: the same samples, a few seconds at a time.
//!
//! A player keeps the whole index (`moov`) of an MP4 file in memory, and it lists every
//! sample: 77 MB for a 65-hour video, which Apple's player never starts. HLS has no such
//! index. A playlist names segments of a few seconds, and each segment describes only its own
//! samples. [`Segmented`] makes playlists and segments from a file while it is streamed:
//! nothing is transcoded, and picture, sound and subtitles keep their exact times.
//!
//! Each track is a stream of its own, so players offer sound and subtitle languages. Only the
//! position of each segment in the file's tables is remembered, a few megabytes for the
//! longest videos; the entries of a segment are read when it is asked for.

mod boxes;
#[cfg(test)]
mod tests;
mod text;
mod walk;

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;
use std::io;

use quickav_core::{
    AudioCodec, AudioTrack, DynamicRange, MediaInfo, SubtitleFormat, Track, TrackKind, VideoCodec,
    VideoTrack, tags,
};

use crate::atom::{Atom, BoxHeader};
use crate::error::{ProbeError, Result};
use crate::probe::ProbeLimits;
use crate::regroup::read_parts;
use crate::source::ReadAt;
use boxes::{Entry, initialization, segment_header};
use text::{Cue, HEADER, write_cues};
use walk::{Cursor, Tables};

/// The longest a segment gets, in seconds, where the picture has key frames often enough.
const SEGMENT_SECONDS: i64 = 6;

/// The length of a subtitle segment, in milliseconds.
const TEXT_SEGMENT: u64 = 60_000;

/// How long and heavy a video is, or from where on videos are streamed in segments.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SegmentLimits {
    /// Length in seconds.
    pub seconds: u64,
    /// Bits per second of the picture.
    pub bitrate: u64,
}

impl Default for SegmentLimits {
    /// Where Apple's players struggle with the file itself, also on the best network: from
    /// three hours the index gets too large for them, and from 25 Mbit/s they fetch the file
    /// in pieces too small to keep up.
    fn default() -> Self {
        Self {
            seconds: 3 * 60 * 60,
            bitrate: 25_000_000,
        }
    }
}

impl SegmentLimits {
    /// The length and bitrate of a video; zero where unknown.
    #[must_use]
    pub fn of(info: &MediaInfo) -> Self {
        Self {
            seconds: info.duration.map_or(0, |duration| duration.as_secs()),
            bitrate: info
                .video_tracks()
                .filter_map(|video| video.average_bitrate)
                .map(u64::from)
                .sum(),
        }
    }

    /// Whether a video is as long or as heavy as these limits.
    #[must_use]
    pub fn reached_by(&self, info: &MediaInfo) -> bool {
        let size = Self::of(info);
        size.seconds >= self.seconds || size.bitrate >= self.bitrate
    }
}

/// Most subtitles read from one track.
const MAX_CUES: u32 = 1_000_000;

/// The picture or one sound track.
#[derive(Clone, Debug)]
struct Stream {
    /// The track ID.
    id: u32,
    /// Its sample tables.
    tables: Tables,
    /// Added to presentation times.
    shift: i32,
    /// Added to decode times.
    delay: i64,
    /// Samples that can be decoded on their own; `None` when all can.
    keys: Option<Vec<u32>>,
    /// Where each segment starts in the tables, and where the last one ends.
    cursors: Vec<Cursor>,
    /// The highest bitrate of a segment, in bits per second.
    peak: u64,
    /// The initialization segment.
    initialization: Vec<u8>,
}

/// One subtitle track.
#[derive(Clone, Debug)]
struct Text {
    /// The track ID.
    id: u32,
    /// Its format.
    format: SubtitleFormat,
    /// Its subtitles in order.
    cues: Vec<Cue>,
}

/// A video cut into segments (see the module documentation).
#[derive(Clone, Debug)]
pub struct Segmented {
    /// When each segment starts, and when the last one ends, in seconds.
    cuts: Vec<f64>,
    /// The picture.
    video: Stream,
    /// The sound tracks.
    audio: Vec<Stream>,
    /// The subtitle tracks.
    text: Vec<Text>,
    /// The description of the file.
    info: MediaInfo,
}

/// One segment, read from the file as it is sent.
#[derive(Clone, Debug)]
pub struct Segment {
    /// The boxes before the media.
    header: Vec<u8>,
    /// The media: (offset in the segment, offset in the file, length), in order.
    parts: Vec<(u64, u64, u64)>,
    /// Length in bytes.
    length: u64,
}

impl Segment {
    /// The length in bytes.
    #[must_use]
    pub const fn len(&self) -> u64 {
        self.length
    }

    /// Whether the segment is empty (it never is: it has a header).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Fills `buf` with the bytes of the segment from `offset`; `source` is the file it was
    /// made from.
    ///
    /// # Errors
    ///
    /// Fails at the end of the segment, and with the I/O errors of the source.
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
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.header.len());
        let known = (self.header.len() - start).min(buf.len());
        let (head, rest) = buf.split_at_mut(known);
        head.copy_from_slice(&self.header[start..start + known]);
        let offset = offset + known as u64;
        if rest.is_empty() {
            return Ok(());
        }
        let first = self.parts.partition_point(|part| part.0 + part.2 <= offset);
        let parts: Vec<(u64, u64)> = self.parts[first..]
            .iter()
            .take_while(|part| part.0 < end)
            .map(|&(at, from, length)| {
                let skip = offset.saturating_sub(at);
                (from + skip, (at + length).min(end) - at.max(offset))
            })
            .collect();
        read_parts(source, rest, &parts)
    }
}

/// Whether Apple's players take this picture in HLS: H.264, HEVC and AV1, with the codec
/// configuration outside the samples.
fn video_suits(video: &VideoTrack) -> bool {
    match video.codec {
        VideoCodec::Avc(_) => video.entry.0 == *b"avc1",
        VideoCodec::Hevc(_) => matches!(&video.entry.0, b"hvc1" | b"dvh1"),
        VideoCodec::Av1(_) => video.entry.0 == *b"av01",
        VideoCodec::Other(_) => false,
    }
}

/// Whether Apple's players take this sound in HLS.
const fn audio_suits(audio: &AudioTrack) -> bool {
    matches!(
        audio.codec,
        AudioCodec::Aac { .. }
            | AudioCodec::Ac3
            | AudioCodec::Eac3 { .. }
            | AudioCodec::Alac
            | AudioCodec::Flac
    )
}

impl Segmented {
    /// Whether a file can be streamed this way with all its tracks: one picture, and only
    /// formats known to work. Everything else is played from the file.
    #[must_use]
    pub fn suits(info: &MediaInfo) -> bool {
        !info.fragmented
            && info.video_tracks().count() == 1
            && info.tracks.iter().all(|track| match &track.kind {
                TrackKind::Video(video) => video_suits(video),
                TrackKind::Audio(audio) => audio_suits(audio),
                TrackKind::Subtitle(subtitle) => matches!(
                    subtitle.format,
                    SubtitleFormat::Tx3g | SubtitleFormat::WebVtt
                ),
            })
    }

    /// Cuts a file into segments, or `None` when that cannot be done exactly: it does not
    /// [suit](Self::suits), its tables do not add up, or it is edited (more than a delay and
    /// a later start).
    ///
    /// # Errors
    ///
    /// I/O errors of the source, and errors for damaged boxes.
    pub fn plan<S: ReadAt + ?Sized>(
        source: &S,
        info: &MediaInfo,
        limits: ProbeLimits,
    ) -> Result<Option<Self>> {
        if !Self::suits(info) {
            return Ok(None);
        }
        let Some((moov_at, moov)) = locate(source, limits)? else {
            return Ok(None);
        };
        let movie = Atom {
            kind: quickav_core::FourCc::new(*b"moov"),
            body: &moov,
            offset: moov_at,
        };
        let Some(mvhd) = movie.child(*b"mvhd") else {
            return Ok(None);
        };
        let movie_scale = timescale(&mvhd)?;
        let (mut video, mut audio, mut text) = (None, Vec::new(), Vec::new());
        let mut cuts = Vec::new();
        // The picture decides where segments start, so it comes first.
        for track in picture_first(info) {
            let Some(trak) = trak(&movie, track.id) else {
                return Ok(None);
            };
            let Some(source_track) = SourceTrack::read(&trak, movie_scale)? else {
                return Ok(None);
            };
            match &track.kind {
                TrackKind::Subtitle(subtitle) => {
                    let Some(cues) = source_track.cues(&moov, moov_at) else {
                        return Ok(None);
                    };
                    text.push(Text {
                        id: track.id,
                        format: subtitle.format,
                        cues,
                    });
                }
                TrackKind::Video(_) => {
                    let Some((mut stream, times)) = source_track.picture(track.id, &moov, moov_at)
                    else {
                        return Ok(None);
                    };
                    stream.initialization = initialization(&mvhd, &trak, track.id, None)?;
                    cuts = times;
                    stream.measure(&moov, moov_at, &cuts);
                    video = Some(stream);
                }
                TrackKind::Audio(_) => {
                    let first = source_track.first;
                    let Some(mut stream) = source_track.sound(track.id, &moov, moov_at, &cuts)
                    else {
                        return Ok(None);
                    };
                    stream.initialization = initialization(&mvhd, &trak, track.id, first)?;
                    stream.measure(&moov, moov_at, &cuts);
                    audio.push(stream);
                }
            }
        }
        let Some(video) = video else {
            return Ok(None);
        };
        Ok(Some(Self {
            cuts,
            video,
            audio,
            text,
            info: MediaInfo {
                metadata: quickav_core::Metadata::default(),
                ..info.clone()
            },
        }))
    }

    /// The main playlist: the picture, the sound and subtitle tracks to choose from, and the
    /// chapters.
    #[must_use]
    pub fn main_playlist(&self) -> String {
        let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n");
        if !self.info.chapters.is_empty() {
            out.push_str(
                "#EXT-X-SESSION-DATA:DATA-ID=\"com.apple.hls.chapters\",URI=\"chapters.json\"\n",
            );
        }
        let mut names = HashSet::new();
        let mut codecs = BTreeSet::new();
        // The sound that plays unless another is chosen: the first enabled one.
        let chosen = self
            .tracks(&self.audio, |stream| stream.id)
            .find(|track| track.enabled)
            .or_else(|| self.tracks(&self.audio, |stream| stream.id).next())
            .map(|track| track.id);
        for track in self.tracks(&self.audio, |stream| stream.id) {
            let TrackKind::Audio(audio) = &track.kind else {
                continue;
            };
            codecs.insert(audio.codec_string().as_str().to_owned());
            let _ = write!(out, "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"sound\"");
            describe(&mut out, track, &mut names);
            if audio.codec.is_immersive() {
                out.push_str(",CHANNELS=\"16/JOC\"");
            } else if let Some(channels) = audio.channels {
                let _ = write!(out, ",CHANNELS=\"{channels}\"");
            }
            let default = if chosen == Some(track.id) {
                "YES"
            } else {
                "NO"
            };
            let _ = writeln!(
                out,
                ",DEFAULT={default},AUTOSELECT=YES,URI=\"{}/index.m3u8\"",
                track.id
            );
        }
        names.clear();
        for track in self.tracks(&self.text, |text| text.id) {
            let forced = track.as_subtitle().is_some_and(|subtitle| subtitle.forced);
            let _ = write!(out, "#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subtitles\"");
            describe(&mut out, track, &mut names);
            let _ = writeln!(
                out,
                ",DEFAULT=NO,AUTOSELECT=YES,FORCED={},URI=\"{}/index.m3u8\"",
                if forced { "YES" } else { "NO" },
                track.id
            );
        }
        if let Some(video) = self.info.video_tracks().next() {
            self.describe_picture(&mut out, video, codecs);
        }
        out
    }

    /// Adds the picture to the main playlist: bitrates, formats, size, frame rate and range.
    fn describe_picture(&self, out: &mut String, video: &VideoTrack, sound: BTreeSet<String>) {
        let peak = self.video.peak + self.audio.iter().map(|audio| audio.peak).max().unwrap_or(0);
        let average: u64 = self
            .info
            .tracks
            .iter()
            .filter_map(|track| match &track.kind {
                TrackKind::Video(video) => video.average_bitrate,
                _ => None,
            })
            .map(u64::from)
            .sum();
        let _ = write!(out, "#EXT-X-STREAM-INF:BANDWIDTH={}", peak.max(1));
        if average > 0 {
            let _ = write!(out, ",AVERAGE-BANDWIDTH={}", average.min(peak.max(1)));
        }
        // A picture stored as Dolby Vision is named so; one that other players can show too
        // is named as what those see, with Dolby Vision as a supplement.
        let dolby = video.dolby_vision_codec_string();
        let base = video.codec_string();
        let (main, supplement) = match (&dolby, video.entry == video.base_entry()) {
            (Some(dolby), false) => (dolby, None),
            (Some(dolby), true) => (&base, Some(dolby)),
            (None, _) => (&base, None),
        };
        let codecs: Vec<String> = std::iter::once(main.as_str().to_owned())
            .chain(sound)
            .collect();
        let _ = write!(out, ",CODECS=\"{}\"", codecs.join(","));
        let brand = match video.dolby_vision.map(|dolby| dolby.bl_compatibility_id) {
            Some(1) => Some("db1p"),
            Some(2) => Some("db2g"),
            Some(4) => Some("db4h"),
            _ => None,
        };
        if let Some((dolby, brand)) = supplement.zip(brand) {
            let _ = write!(out, ",SUPPLEMENTAL-CODECS=\"{}/{brand}\"", dolby.as_str());
        }
        let _ = write!(out, ",RESOLUTION={}x{}", video.width, video.height);
        if let Some(rate) = video.frame_rate {
            let _ = write!(out, ",FRAME-RATE={:.3}", rate.fps());
        }
        let range = match video.dynamic_range() {
            DynamicRange::Hdr10 => "PQ",
            DynamicRange::Hlg => "HLG",
            // Dolby Vision without a picture for other players is always PQ.
            DynamicRange::Sdr if dolby.is_some() && supplement.is_none() => "PQ",
            DynamicRange::Sdr => "SDR",
        };
        let _ = write!(out, ",VIDEO-RANGE={range}");
        if !self.audio.is_empty() {
            out.push_str(",AUDIO=\"sound\"");
        }
        if !self.text.is_empty() {
            out.push_str(",SUBTITLES=\"subtitles\"");
        }
        let _ = writeln!(out, ",CLOSED-CAPTIONS=NONE\n{}/index.m3u8", self.video.id);
    }

    /// The listed tracks of some streams, in order.
    fn tracks<'a, T>(
        &'a self,
        streams: &'a [T],
        id: impl Fn(&T) -> u32 + 'a,
    ) -> impl Iterator<Item = &'a Track> {
        streams
            .iter()
            .filter_map(move |stream| self.info.tracks.iter().find(|track| track.id == id(stream)))
    }

    /// The chapters: start and length in seconds, and title. `None` without any.
    #[must_use]
    pub fn chapters(&self) -> Option<Vec<(f64, f64, &str)>> {
        let chapters = &self.info.chapters;
        let end = self.cuts.last().copied().unwrap_or(0.0);
        let starts = chapters.iter().map(|chapter| chapter.start.as_secs_f64());
        let ends = starts.clone().skip(1).chain(std::iter::once(end));
        (!chapters.is_empty()).then(|| {
            starts
                .zip(ends)
                .zip(chapters)
                .map(|((start, end), chapter)| {
                    (start, (end - start).max(0.0), chapter.title.as_str())
                })
                .collect()
        })
    }

    /// The picture or a sound track by ID.
    fn stream(&self, track: u32) -> Option<&Stream> {
        std::iter::once(&self.video)
            .chain(&self.audio)
            .find(|stream| stream.id == track)
    }

    /// The playlist of one track; `None` when there is no such track.
    #[must_use]
    pub fn playlist(&self, track: u32) -> Option<String> {
        let mut lengths = Vec::new();
        let suffix = if let Some(stream) = self.stream(track) {
            // A sound track may end before the picture.
            let last = stream
                .cursors
                .windows(2)
                .rposition(|pair| pair[0] != pair[1])?;
            lengths.extend(self.cuts[..last + 2].windows(2).map(|cut| cut[1] - cut[0]));
            "m4s"
        } else if self.text.iter().any(|text| text.id == track) {
            let end = self.cuts.last().copied().unwrap_or(0.0);
            let step = f64::from(u32::try_from(TEXT_SEGMENT / 1000).unwrap_or(60));
            let mut start = 0.0;
            while start < end {
                lengths.push((end - start).min(step));
                start += step;
            }
            "vtt"
        } else {
            return None;
        };
        let target = lengths.iter().copied().fold(1.0, f64::max).round();
        let mut out = format!(
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{target:.0}\n\
             #EXT-X-PLAYLIST-TYPE:VOD\n"
        );
        if suffix == "m4s" {
            out.push_str("#EXT-X-MAP:URI=\"init.mp4\"\n");
        }
        for (number, length) in lengths.iter().enumerate() {
            let _ = write!(out, "#EXTINF:{length:.5},\n{number}.{suffix}\n");
        }
        out.push_str("#EXT-X-ENDLIST\n");
        Some(out)
    }

    /// The initialization segment of a picture or sound track.
    #[must_use]
    pub fn initialization(&self, track: u32) -> Option<&[u8]> {
        Some(&self.stream(track)?.initialization)
    }

    /// Segment `number` of a picture or sound track, or `None` when there is none.
    ///
    /// # Errors
    ///
    /// I/O errors of the source, and an error when the file changed since it was cut.
    pub fn segment<S: ReadAt + ?Sized>(
        &self,
        source: &S,
        track: u32,
        number: u32,
    ) -> Result<Option<Segment>> {
        let index = number as usize;
        let Some(stream) = self.stream(track) else {
            return Ok(None);
        };
        let Some(&[from, to]) = stream
            .cursors
            .get(index..index + 2)
            .and_then(<[_]>::first_chunk)
        else {
            return Ok(None);
        };
        let wanted = (to.sample - from.sample) as usize;
        let mut entries = Vec::with_capacity(wanted);
        let mut parts: Vec<(u64, u64, u64)> = Vec::new();
        let mut at = 0;
        for sample in stream.tables.load(source, &from, &to)?.take(wanted) {
            entries.push(Entry {
                duration: sample.duration,
                size: sample.size,
                sync: stream.is_key(sample.number),
                shift: sample.shift.saturating_add(stream.shift),
            });
            let size = u64::from(sample.size);
            match parts.last_mut() {
                Some(last) if last.1 + last.2 == sample.offset => last.2 += size,
                _ => parts.push((at, sample.offset, size)),
            }
            at += size;
        }
        if entries.len() != wanted {
            return Err(ProbeError::Malformed("sample tables"));
        }
        let start = from.time.saturating_add_signed(stream.delay);
        let header = segment_header(stream.id, number, start, &entries)?;
        let before = header.len() as u64;
        for part in &mut parts {
            part.0 += before;
        }
        Ok(Some(Segment {
            length: before + at,
            header,
            parts,
        }))
    }

    /// Segment `number` of a subtitle track as WebVTT, or `None` when there is none.
    ///
    /// # Errors
    ///
    /// I/O errors of the source.
    pub fn subtitles<S: ReadAt + ?Sized>(
        &self,
        source: &S,
        track: u32,
        number: u32,
    ) -> Result<Option<String>> {
        let Some(text) = self.text.iter().find(|text| text.id == track) else {
            return Ok(None);
        };
        let start = u64::from(number) * TEXT_SEGMENT;
        let end = self.cuts.last().copied().unwrap_or(0.0) * 1000.0;
        if std::time::Duration::from_millis(start).as_secs_f64() * 1000.0 >= end {
            return Ok(None);
        }
        let mut out = HEADER.to_owned();
        // A subtitle on screen across the border is in both segments.
        for cue in &text.cues {
            if cue.start < start + TEXT_SEGMENT && cue.end > start {
                let sample = source.read_vec_at(cue.offset, u64::from(cue.size))?;
                write_cues(&mut out, cue, text.format, &sample);
            }
        }
        Ok(Some(out))
    }
}

/// Adds the language and a name of its own to a track in the main playlist.
fn describe(out: &mut String, track: &Track, names: &mut HashSet<String>) {
    if let Some(language) = &track.language {
        let (code, country) = tags::language_and_country(language);
        let country = country
            .map(|country| format!("-{country}"))
            .unwrap_or_default();
        let _ = write!(out, ",LANGUAGE=\"{code}{country}\"");
    }
    let clean = |text: &str| text.replace(['"', '\n', '\r'], " ").trim().to_owned();
    let base = track
        .title
        .as_deref()
        .map(clean)
        .filter(|title| !title.is_empty())
        .or_else(|| {
            track
                .language
                .as_ref()
                .map(|language| clean(language.as_str()))
        })
        .unwrap_or_else(|| format!("Track {}", track.id));
    let mut name = base.clone();
    let mut number = 2;
    while !names.insert(name.clone()) {
        name = format!("{base} ({number})");
        number += 1;
    }
    let _ = write!(out, ",NAME=\"{name}\"");
}

/// Finds the `moov` body and its offset; `None` in fragmented files and without one.
fn locate<S: ReadAt + ?Sized>(source: &S, limits: ProbeLimits) -> Result<Option<(u64, Vec<u8>)>> {
    let length = source.len()?;
    let mut offset = 0;
    for _ in 0..limits.max_top_level_boxes {
        if length - offset < 8 {
            break;
        }
        let available = (length - offset).min(BoxHeader::MAX_LEN as u64);
        let header = BoxHeader::parse(&source.read_vec_at(offset, available)?)?;
        let size = header.size.unwrap_or(length - offset);
        if size > length - offset || header.kind.0 == *b"moof" {
            return Ok(None);
        }
        if header.kind.0 == *b"moov" {
            let body = size - header.header_len;
            if body > limits.max_moov_size {
                return Err(ProbeError::MoovTooLarge {
                    size: body,
                    limit: limits.max_moov_size,
                });
            }
            let at = offset + header.header_len;
            return Ok(Some((at, source.read_vec_at(at, body)?)));
        }
        offset += size;
    }
    Ok(None)
}

/// The `trak` box of a track.
fn trak<'a>(movie: &Atom<'a>, id: u32) -> Option<Atom<'a>> {
    movie
        .children()
        .map_while(Result::ok)
        .filter(|atom| atom.kind.0 == *b"trak")
        .find(|trak| {
            trak.child(*b"tkhd").is_some_and(|tkhd| {
                let mut reader = tkhd.reader("tkhd");
                let read = (|| {
                    let (version, _) = reader.full_box_header()?;
                    reader.versioned_u64(version)?;
                    reader.versioned_u64(version)?;
                    reader.u32()
                })();
                read.is_ok_and(|found| found == id)
            })
        })
}

/// The time units per second of an `mvhd` or `mdhd` box.
fn timescale(header: &Atom<'_>) -> Result<u32> {
    let mut reader = header.reader("timescale");
    let (version, _) = reader.full_box_header()?;
    reader.versioned_u64(version)?;
    reader.versioned_u64(version)?;
    reader.u32()
}

/// A track as the file describes it.
struct SourceTrack {
    /// Units per second of its times.
    timescale: u32,
    /// Its tables.
    tables: Tables,
    /// Samples that can be decoded on their own; `None` when all can.
    keys: Option<Vec<u32>>,
    /// How long after the start of the video the track starts, in its units.
    delay: i64,
    /// The time in the track that is shown first, in its units, when the file states it.
    first: Option<u32>,
}

impl SourceTrack {
    /// The time in the track that is shown first.
    fn start(&self) -> i64 {
        self.first.map_or(0, i64::from)
    }

    /// Reads a `trak` box; `None` when something is missing, encrypted or edited.
    fn read(trak: &Atom<'_>, movie_scale: u32) -> Result<Option<Self>> {
        let Some(mdia) = trak.child(*b"mdia") else {
            return Ok(None);
        };
        let (Some(mdhd), Some(stbl)) = (
            mdia.child(*b"mdhd"),
            mdia.child(*b"minf").and_then(|minf| minf.child(*b"stbl")),
        ) else {
            return Ok(None);
        };
        let timescale = timescale(&mdhd)?;
        if timescale == 0 || movie_scale == 0 || stbl.child(*b"saio").is_some() {
            return Ok(None);
        }
        let Some(tables) = Tables::find(&stbl)? else {
            return Ok(None);
        };
        let keys = match stbl.child(*b"stss") {
            Some(stss) => {
                let mut reader = stss.reader("stss");
                reader.full_box_header()?;
                let count = reader.u32()? as usize;
                if count > reader.remaining() / 4 {
                    return Ok(None);
                }
                let keys: Vec<u32> = (0..count)
                    .map(|_| Ok(reader.u32()?.saturating_sub(1)))
                    .collect::<Result<_>>()?;
                if !keys.is_sorted() {
                    return Ok(None);
                }
                Some(keys)
            }
            None => None,
        };
        let Some((delay, first)) = edits(trak)? else {
            return Ok(None);
        };
        let Ok(delay) =
            i64::try_from(u128::from(delay) * u128::from(timescale) / u128::from(movie_scale))
        else {
            return Ok(None);
        };
        Ok(Some(Self {
            timescale,
            tables,
            keys,
            delay,
            first,
        }))
    }

    /// The picture, cut at key frames, and when each segment starts and the last one ends.
    fn picture(self, id: u32, moov: &[u8], moov_at: u64) -> Option<(Stream, Vec<f64>)> {
        let scale = i64::from(self.timescale);
        let shift = i32::try_from(-self.start()).ok()?;
        // Key frames at least half a second apart (in some codecs every frame is one).
        let mut keys: Vec<(Cursor, i64)> = Vec::new();
        let mut end = i64::MIN;
        let mut walk = self.tables.walk(moov, moov_at)?;
        let mut next_key = 0;
        loop {
            let at = walk.at;
            let Some(sample) = walk.next() else { break };
            let time = i64::try_from(sample.time).ok()? + self.delay;
            let shown = time + i64::from(sample.shift) - self.start();
            end = end.max(shown + i64::from(sample.duration));
            let key = match &self.keys {
                Some(list) => {
                    let found = list.get(next_key) == Some(&sample.number);
                    next_key += usize::from(found);
                    found
                }
                None => true,
            };
            if sample.number == 0
                || key && keys.last().is_some_and(|last| shown - last.1 >= scale / 2)
            {
                keys.push((at, shown));
            }
        }
        if walk.at.sample != self.tables.samples || keys.is_empty() {
            return None;
        }
        // Each segment goes to the last key frame within reach, or to the next one.
        let mut cuts: Vec<(Cursor, i64)> = vec![keys[0]];
        for pair in keys[1..]
            .windows(2)
            .map(|pair| (pair[0], Some(pair[1])))
            .chain(
                keys.last()
                    .filter(|_| keys.len() > 1)
                    .map(|&last| (last, None)),
            )
        {
            let (key, next) = pair;
            let start = cuts.last()?.1;
            let after = next.map_or(end, |next| next.1);
            if after - start > SEGMENT_SECONDS * scale {
                cuts.push(key);
            }
        }
        // Seconds from units: exact enough for any length of video.
        #[expect(
            clippy::cast_precision_loss,
            reason = "times stay far below 2^52 units"
        )]
        let seconds = |units: i64| units as f64 / f64::from(self.timescale);
        let mut times: Vec<f64> = cuts.iter().map(|cut| seconds(cut.1)).collect();
        times[0] = 0.0;
        times.push(seconds(end));
        if !times.is_sorted() {
            return None;
        }
        let cursors = cuts.iter().map(|cut| cut.0).chain([walk.at]).collect();
        let delay = self.delay;
        Some((self.stream(id, shift, delay, cursors), times))
    }

    /// A sound track, cut at the times of the picture's segments. All its samples stay, with
    /// the times they have in the file; the initialization segment says where to begin.
    fn sound(self, id: u32, moov: &[u8], moov_at: u64, cuts: &[f64]) -> Option<Stream> {
        let mut cursors = vec![Cursor::default()];
        let mut walk = self.tables.walk(moov, moov_at)?;
        let scale = f64::from(self.timescale);
        loop {
            let at = walk.at;
            let Some(sample) = walk.next() else { break };
            if sample.shift != 0 {
                return None;
            }
            let time = i64::try_from(sample.time).ok()? + self.delay - self.start();
            #[expect(
                clippy::cast_precision_loss,
                reason = "times stay far below 2^52 units"
            )]
            let seconds = time as f64 / scale;
            // `cuts` has the end too, so the last segment takes the rest.
            while cursors.len() + 1 < cuts.len() && seconds >= cuts[cursors.len()] {
                cursors.push(at);
            }
        }
        if walk.at.sample != self.tables.samples || self.tables.samples == 0 {
            return None;
        }
        cursors.resize(cuts.len(), walk.at);
        let delay = self.delay;
        Some(self.stream(id, 0, delay, cursors))
    }

    /// The subtitles of a text track, in milliseconds.
    fn cues(&self, moov: &[u8], moov_at: u64) -> Option<Vec<Cue>> {
        if self.tables.samples > MAX_CUES {
            return None;
        }
        let mut walk = self.tables.walk(moov, moov_at)?;
        let milliseconds = |units: i64| {
            u64::try_from(i128::from(units.max(0)) * 1000 / i128::from(self.timescale)).ok()
        };
        let mut cues = Vec::new();
        for sample in &mut walk {
            let start = i64::try_from(sample.time).ok()? + self.delay - self.start();
            let (start, end) = (
                milliseconds(start)?,
                milliseconds(start + i64::from(sample.duration))?,
            );
            // Two bytes are an empty text: a pause.
            if sample.size > 2 && end > start {
                cues.push(Cue {
                    offset: sample.offset,
                    size: sample.size,
                    start,
                    end,
                });
            }
        }
        (walk.at.sample == self.tables.samples).then_some(cues)
    }

    /// The stream with its segments.
    fn stream(self, id: u32, shift: i32, delay: i64, cursors: Vec<Cursor>) -> Stream {
        Stream {
            id,
            tables: self.tables,
            shift,
            delay,
            keys: self.keys,
            cursors,
            peak: 0,
            initialization: Vec::new(),
        }
    }
}

impl Stream {
    /// Whether a sample can be decoded on its own.
    fn is_key(&self, number: u32) -> bool {
        self.keys
            .as_ref()
            .is_none_or(|keys| keys.binary_search(&number).is_ok())
    }

    /// Works out the highest bitrate of a segment.
    fn measure(&mut self, moov: &[u8], moov_at: u64, cuts: &[f64]) {
        let Some(mut walk) = self.tables.walk(moov, moov_at) else {
            return;
        };
        for (cursors, cut) in self.cursors.windows(2).zip(cuts.windows(2)) {
            walk.at = cursors[0];
            let count = (cursors[1].sample - cursors[0].sample) as usize;
            let bytes: u64 = walk
                .by_ref()
                .take(count)
                .map(|sample| u64::from(sample.size))
                .sum();
            let length = std::time::Duration::from_secs_f64((cut[1] - cut[0]).max(0.1));
            let rate = u128::from(bytes) * 8000 / length.as_millis();
            self.peak = self.peak.max(u64::try_from(rate).unwrap_or(u64::MAX));
        }
    }
}

/// The edit list of a track: how long it waits (in movie units) and where it begins (in its
/// own units). `None` when it is more than that.
fn edits(trak: &Atom<'_>) -> Result<Option<(u64, Option<u32>)>> {
    let Some(elst) = trak.child(*b"edts").and_then(|edts| edts.child(*b"elst")) else {
        return Ok(Some((0, None)));
    };
    let mut reader = elst.reader("elst");
    let (version, _) = reader.full_box_header()?;
    let count = reader.u32()?;
    let (mut delay, mut first) = (0_u64, None);
    for _ in 0..count {
        let duration = reader.versioned_u64(version)?;
        let time = reader.versioned_u64(version)?;
        let time = if version == 0 {
            // 32 bits, signed.
            u32::try_from(time).map_or(0, |time| i64::from(time.cast_signed()))
        } else {
            time.cast_signed()
        };
        let rate = reader.u32()?;
        match (time, first) {
            (-1, None) => delay = delay.saturating_add(duration),
            (0.., None) if rate == 0x1_0000 => match u32::try_from(time) {
                Ok(time) => first = Some(time),
                Err(_) => return Ok(None),
            },
            _ => return Ok(None),
        }
    }
    Ok(Some((delay, first)))
}

/// All listed tracks, the picture first.
fn picture_first(info: &MediaInfo) -> impl Iterator<Item = &Track> {
    let is_picture = |track: &&Track| track.as_video().is_some();
    info.tracks
        .iter()
        .filter(is_picture)
        .chain(info.tracks.iter().filter(move |track| !is_picture(track)))
}
