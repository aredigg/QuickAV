//! The probe: reads an MP4 file's structure and metadata into a [`MediaInfo`].

use std::fs::File;
use std::path::Path;

use quickshow_core::{Fingerprint, FourCc, MediaInfo, TrackKind};
use sha2::{Digest, Sha256};

use crate::atom::{Atom, BoxHeader};
use crate::chapters::{parse_chpl, read_chapter_track};
use crate::error::{ProbeError, Result};
use crate::fragments::FragmentTiming;
use crate::ilst::{find_ilst, parse_ilst};
use crate::sample_table::reduced_rate;
use crate::source::ReadAt;
use crate::track::{ParsedTrack, parse_trak, to_duration};

/// Box types a file may start with. Anything else at offset 0 is not an MP4 file.
const FIRST_BOX_TYPES: [&[u8; 4]; 9] = [
    b"ftyp", b"styp", b"moov", b"mdat", b"free", b"skip", b"wide", b"pnot", b"uuid",
];

/// Largest movie fragment header (`moof`) read while timing a fragmented file.
const MAX_MOOF_SIZE: u64 = 16 * 1024 * 1024;

/// The result of probing a file: its description and its content fingerprint.
#[derive(Clone, PartialEq, Debug)]
pub struct Probed {
    /// Tracks, metadata and chapters.
    pub info: MediaInfo,
    /// The content fingerprint (see [`Probe::probe_full`]): stable across renames, moves
    /// and retagging, different for different media data.
    pub fingerprint: Fingerprint,
}

/// Size of each sample of the media data hashed into a fingerprint.
const FINGERPRINT_SAMPLE: u64 = 1024 * 1024;
/// Media data up to this size is hashed completely instead of sampled.
const FINGERPRINT_FULL_LIMIT: u64 = 3 * FINGERPRINT_SAMPLE;
/// Domain tag of media-data fingerprints (version 1).
const FINGERPRINT_MEDIA_TAG: &[u8] = b"quickshow-fingerprint-media-v1";
/// Domain tag of the fallback fingerprint for files without media data.
const FINGERPRINT_MOOV_TAG: &[u8] = b"quickshow-fingerprint-moov-v1";

/// The media data of a file: the bodies of its `mdat` boxes, in file order, seen as one
/// logical byte sequence.
#[derive(Clone, Default, Debug)]
struct MediaData {
    /// `(file offset, length)` of each `mdat` body.
    extents: Vec<(u64, u64)>,
}

impl MediaData {
    /// Total length of the media data in bytes.
    fn len(&self) -> u64 {
        self.extents.iter().map(|&(_, length)| length).sum()
    }

    /// Reads `length` bytes at logical position `start` of the media data, crossing `mdat`
    /// boundaries as needed, and feeds them to the hasher.
    fn hash_range<S: ReadAt + ?Sized>(
        &self,
        source: &S,
        start: u64,
        length: u64,
        hasher: &mut Sha256,
    ) -> Result<()> {
        let mut position = start;
        let end = start.saturating_add(length);
        let mut base = 0_u64;
        for &(offset, extent) in &self.extents {
            let extent_end = base + extent;
            if position < extent_end && position < end {
                let take = (extent_end.min(end)) - position;
                let chunk = source.read_vec_at(offset + (position - base), take)?;
                hasher.update(&chunk);
                position += take;
            }
            base = extent_end;
        }
        Ok(())
    }

    /// Computes the media-data fingerprint: SHA-256 over a domain tag, the total length,
    /// and either all media bytes (small files) or three samples at the start, middle and
    /// end. Returns `None` when the file has no media data.
    fn fingerprint<S: ReadAt + ?Sized>(&self, source: &S) -> Result<Option<Fingerprint>> {
        let total = self.len();
        if total == 0 {
            return Ok(None);
        }
        let mut hasher = Sha256::new();
        hasher.update(FINGERPRINT_MEDIA_TAG);
        hasher.update(total.to_be_bytes());
        if total <= FINGERPRINT_FULL_LIMIT {
            self.hash_range(source, 0, total, &mut hasher)?;
        } else {
            let middle = total / 2 - FINGERPRINT_SAMPLE / 2;
            for start in [0, middle, total - FINGERPRINT_SAMPLE] {
                self.hash_range(source, start, FINGERPRINT_SAMPLE, &mut hasher)?;
            }
        }
        Ok(Some(Fingerprint(hasher.finalize().into())))
    }
}

/// The fallback fingerprint for files without media data: SHA-256 over a domain tag, the
/// `moov` body and the file size.
fn moov_fingerprint(moov: &[u8], file_size: u64) -> Fingerprint {
    let mut hasher = Sha256::new();
    hasher.update(FINGERPRINT_MOOV_TAG);
    hasher.update(moov);
    hasher.update(file_size.to_be_bytes());
    Fingerprint(hasher.finalize().into())
}

/// A parsed `moov` box waiting for the rest of the top-level scan.
struct ParsedMovie {
    /// What the `moov` box described.
    info: MediaInfo,
    /// Media timescale per track ID.
    timescales: Vec<(u32, u32)>,
    /// Fragment timing to collect, for fragmented files that need it.
    timing: Option<FragmentTiming>,
    /// The `moov` body, for the fallback fingerprint.
    moov: Vec<u8>,
}

/// Safety limits applied while probing untrusted files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ProbeLimits {
    /// Largest `moov` box read into memory. Long 8K files have large sample tables
    /// (tens of MB); the default of 256 MiB leaves ample room.
    pub max_moov_size: u64,
    /// Most top-level boxes scanned while looking for `moov` (and, in fragmented files,
    /// while timing the fragments).
    pub max_top_level_boxes: usize,
    /// Most tracks parsed from one file.
    pub max_tracks: usize,
    /// Most chapters read from one file.
    pub max_chapters: usize,
}

impl Default for ProbeLimits {
    /// Limits suitable for any real media file: 256 MiB `moov`, 100 000 top-level boxes,
    /// 512 tracks, 10 000 chapters.
    fn default() -> Self {
        Self {
            max_moov_size: 256 * 1024 * 1024,
            max_top_level_boxes: 100_000,
            max_tracks: 512,
            max_chapters: 10_000,
        }
    }
}

/// Reads MP4 files into [`MediaInfo`] values.
///
/// Only box headers, the `ftyp` box and the `moov` box are read (plus the tiny samples of a
/// chapter track, and the `moof` headers of a fragmented file), never the media data, so
/// probing a 100 GB 8K file costs about the same as a small one. `moov` may come before or
/// after the media data.
///
/// ```no_run
/// use quickshow_media::Probe;
///
/// let info = Probe::default().probe_path("movie.mp4".as_ref())?;
/// for track in &info.tracks {
///     println!("{}", track.codec_string());
/// }
/// # Ok::<(), quickshow_media::ProbeError>(())
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Probe {
    /// The safety limits.
    limits: ProbeLimits,
}

impl Probe {
    /// Creates a probe with the given limits.
    #[must_use]
    pub const fn new(limits: ProbeLimits) -> Self {
        Self { limits }
    }

    /// Returns the limits this probe applies.
    #[must_use]
    pub const fn limits(&self) -> ProbeLimits {
        self.limits
    }

    /// Opens and probes the file at `path`, returning only its description.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be opened or read, or for the reasons listed on
    /// [`probe_full`](Self::probe_full).
    pub fn probe_path(&self, path: &Path) -> Result<MediaInfo> {
        self.probe(&File::open(path)?)
    }

    /// Probes an MP4 file and returns only its description (see
    /// [`probe_full`](Self::probe_full)).
    ///
    /// # Errors
    ///
    /// The same as [`probe_full`](Self::probe_full).
    pub fn probe<S: ReadAt + ?Sized>(&self, source: &S) -> Result<MediaInfo> {
        self.probe_full(source).map(|probed| probed.info)
    }

    /// Probes an MP4 file from any random-access source, returning its description and
    /// its content [`Fingerprint`].
    ///
    /// The fingerprint is SHA-256 over the media data (`mdat` payloads): all of it when it
    /// is at most 3 MiB, otherwise three 1 MiB samples at its start, middle and end, plus its
    /// total length. Tags live in `moov`, so retagging, renaming or moving a file keeps the
    /// fingerprint (decision Q-LIB-12). A file without media data falls back to hashing its
    /// `moov` box and size.
    ///
    /// # Errors
    ///
    /// [`ProbeError::NotMp4`] when the source does not start with an ISO-BMFF box,
    /// [`ProbeError::MissingMoov`] when no `moov` box exists, [`ProbeError::MoovTooLarge`]
    /// or [`ProbeError::LimitExceeded`] when a limit is hit, structural errors from the
    /// `moov` content, and I/O errors from the source.
    pub fn probe_full<S: ReadAt + ?Sized>(&self, source: &S) -> Result<Probed> {
        let length = source.len()?;
        let mut offset = 0_u64;
        let mut major_brand = None;
        let mut boxes = 0_usize;
        let mut header_buf = [0_u8; BoxHeader::MAX_LEN];
        let mut movie: Option<ParsedMovie> = None;
        let mut media = MediaData::default();

        while offset + 8 <= length {
            boxes += 1;
            if boxes > self.limits.max_top_level_boxes {
                return Err(ProbeError::LimitExceeded("top-level boxes"));
            }
            let available = usize::try_from((length - offset).min(BoxHeader::MAX_LEN as u64))
                .unwrap_or(BoxHeader::MAX_LEN);
            let header_bytes = &mut header_buf[..available];
            source.read_exact_at(header_bytes, offset)?;
            let header = match BoxHeader::parse(header_bytes) {
                Ok(header) => header,
                Err(_) if offset == 0 => return Err(ProbeError::NotMp4),
                // Trailing garbage after the movie is tolerated; the movie is complete.
                Err(_) if movie.is_some() => break,
                Err(error) => return Err(error),
            };
            if offset == 0
                && (!FIRST_BOX_TYPES.contains(&&header.kind.0)
                    || header.size.is_some_and(|size| size > length))
            {
                return Err(ProbeError::NotMp4);
            }
            let size = header.size.unwrap_or(length - offset);
            let body_offset = offset + header.header_len;
            // A box claiming to extend past the file is cut at the end of the file.
            let body_length = (size - header.header_len).min(length.saturating_sub(body_offset));
            match &header.kind.0 {
                b"ftyp" if body_length >= 4 => {
                    let mut brand = [0_u8; 4];
                    source.read_exact_at(&mut brand, body_offset)?;
                    major_brand = Some(FourCc::new(brand));
                }
                b"moov" if movie.is_none() => {
                    let declared = size - header.header_len;
                    movie = Some(self.read_movie(source, body_offset, declared, length)?);
                }
                b"mdat" => media.extents.push((body_offset, body_length)),
                b"moof" if body_length <= MAX_MOOF_SIZE => {
                    if let Some(ParsedMovie {
                        timing: Some(timing),
                        ..
                    }) = &mut movie
                    {
                        let body = source.read_vec_at(body_offset, body_length)?;
                        timing.add_moof(&Atom {
                            kind: header.kind,
                            body: &body,
                            offset: body_offset,
                        });
                    }
                }
                _ => {}
            }
            match offset.checked_add(size) {
                Some(next) => offset = next,
                None if movie.is_some() => break,
                None => return Err(ProbeError::Malformed("box size")),
            }
        }

        let Some(movie) = movie else {
            return Err(if boxes == 0 {
                ProbeError::NotMp4
            } else {
                ProbeError::MissingMoov
            });
        };
        let fingerprint = match media.fingerprint(source)? {
            Some(fingerprint) => fingerprint,
            None => moov_fingerprint(&movie.moov, length),
        };
        let mut info = movie.info;
        info.major_brand = major_brand;
        if let Some(timing) = movie.timing {
            Self::finish_fragmented(&mut info, &movie.timescales, &timing);
        }
        Ok(Probed { info, fingerprint })
    }

    /// Reads and parses the `moov` body of `declared` bytes at `body_offset`.
    ///
    /// # Errors
    ///
    /// [`ProbeError::MoovTooLarge`] above the limit, [`ProbeError::Truncated`] when the box
    /// runs past the end of the file, and errors from parsing its content.
    fn read_movie<S: ReadAt + ?Sized>(
        &self,
        source: &S,
        body_offset: u64,
        declared: u64,
        length: u64,
    ) -> Result<ParsedMovie> {
        if declared > self.limits.max_moov_size {
            return Err(ProbeError::MoovTooLarge {
                size: declared,
                limit: self.limits.max_moov_size,
            });
        }
        if body_offset.saturating_add(declared) > length {
            return Err(ProbeError::Truncated("moov"));
        }
        let body = source.read_vec_at(body_offset, declared)?;
        let moov = Atom {
            kind: FourCc::new(*b"moov"),
            body: &body,
            offset: body_offset,
        };
        let (info, timescales, timing) = self.parse_moov(source, &moov)?;
        Ok(ParsedMovie {
            info,
            timescales,
            timing,
            moov: body,
        })
    }

    /// Completes a fragmented file: track durations from the fragment timing, the file
    /// duration from the latest track end, and video frame rates from the dominant sample
    /// duration.
    fn finish_fragmented(info: &mut MediaInfo, timescales: &[(u32, u32)], timing: &FragmentTiming) {
        let timescale_of = |id: u32| {
            timescales
                .iter()
                .find(|&&(track, _)| track == id)
                .map(|&(_, scale)| scale)
        };
        for track in &mut info.tracks {
            let Some(timescale) = timescale_of(track.id) else {
                continue;
            };
            if track.duration.is_none() {
                track.duration = timing
                    .end(track.id)
                    .and_then(|end| to_duration(end, timescale));
            }
            if let TrackKind::Video(video) = &mut track.kind
                && video.frame_rate.is_none()
            {
                video.frame_rate = timing
                    .dominant_duration(track.id)
                    .and_then(|delta| reduced_rate(timescale, delta));
            }
        }
        if info.duration.is_none() {
            info.duration = info.tracks.iter().filter_map(|track| track.duration).max();
        }
    }

    /// Interprets a `moov` box: movie header, tracks, metadata and chapters.
    ///
    /// Also returns the media timescale per track ID and, for a fragmented file whose
    /// duration or frame rate is not known from `moov`, an empty [`FragmentTiming`] to fill
    /// from the fragments that follow.
    #[expect(
        clippy::type_complexity,
        reason = "private helper returning its three results"
    )]
    fn parse_moov<S: ReadAt + ?Sized>(
        &self,
        source: &S,
        moov: &Atom<'_>,
    ) -> Result<(MediaInfo, Vec<(u32, u32)>, Option<FragmentTiming>)> {
        let mut info = MediaInfo::default();
        let mut timescale = 0_u32;
        let mut movie_duration = None;
        let mut fragment_duration = None;
        let mut parsed: Vec<ParsedTrack> = Vec::new();
        let mut udta = None;
        let mut moov_meta = None;
        let mut mvex = None;

        for atom in moov.children() {
            let atom = atom?;
            match &atom.kind.0 {
                b"mvhd" => {
                    let mut reader = atom.reader("mvhd");
                    let (version, _) = reader.full_box_header()?;
                    reader.versioned_u64(version)?; // creation time
                    reader.versioned_u64(version)?; // modification time
                    timescale = reader.u32()?;
                    let duration = reader.versioned_u64(version)?;
                    let unknown = duration == 0
                        || duration == u64::MAX
                        || (version == 0 && duration == u64::from(u32::MAX));
                    movie_duration = (!unknown).then_some(duration);
                }
                b"mvex" => {
                    info.fragmented = true;
                    mvex = Some(atom);
                    fragment_duration = atom.child(*b"mehd").and_then(|mehd| {
                        let mut reader = mehd.reader("mehd");
                        let (version, _) = reader.full_box_header().ok()?;
                        reader.versioned_u64(version).ok().filter(|&d| d > 0)
                    });
                }
                b"trak" => {
                    if parsed.len() >= self.limits.max_tracks {
                        return Err(ProbeError::LimitExceeded("tracks"));
                    }
                    parsed.push(parse_trak(&atom)?);
                }
                b"udta" => udta = Some(atom),
                b"meta" => moov_meta = Some(atom),
                _ => {}
            }
        }

        info.duration = movie_duration
            .or(fragment_duration)
            .and_then(|units| to_duration(units, timescale))
            .or_else(|| {
                parsed
                    .iter()
                    .filter_map(|p| p.track.as_ref()?.duration)
                    .max()
            });

        let meta = udta.and_then(|udta| udta.child(*b"meta")).or(moov_meta);
        if let Some(ilst) = meta.and_then(|meta| find_ilst(&meta)) {
            info.metadata = parse_ilst(&ilst);
        }

        // Chapter tracks are referenced from another track's tref/chap; they are read for
        // their titles and not listed as subtitle tracks.
        let chapter_ids: Vec<u32> = parsed
            .iter()
            .flat_map(|p| p.chapter_refs.iter().copied())
            .collect();
        let is_chapter_track = |p: &ParsedTrack| {
            p.track
                .as_ref()
                .is_some_and(|track| chapter_ids.contains(&track.id))
        };
        info.chapters = parsed
            .iter()
            .find(|p| is_chapter_track(p))
            .map(|p| read_chapter_track(source, p, self.limits.max_chapters))
            .unwrap_or_default();
        if info.chapters.is_empty()
            && let Some(chpl) = udta.and_then(|udta| udta.child(*b"chpl"))
        {
            info.chapters = parse_chpl(&chpl, self.limits.max_chapters);
        }
        info.chapters.sort_by_key(|chapter| chapter.start);

        let timescales: Vec<(u32, u32)> = parsed
            .iter()
            .filter_map(|p| Some((p.track.as_ref()?.id, p.timescale)))
            .collect();
        info.tracks = parsed
            .into_iter()
            .filter(|p| !is_chapter_track(p))
            .filter_map(|p| p.track)
            .collect();
        let needs_fragments = info.fragmented
            && (info.duration.is_none()
                || info.video_tracks().any(|video| video.frame_rate.is_none()));
        let timing = needs_fragments.then(|| FragmentTiming::new(mvex.as_ref()));
        Ok((info, timescales, timing))
    }
}

/// Unit tests with a complete synthetic file.
#[cfg(test)]
mod tests {
    use super::{Probe, ProbeLimits};
    use crate::error::ProbeError;
    use crate::testutil::{be16, be32, bx, cat, full};
    use quickshow_core::{Category, FourCc};
    use std::time::Duration;

    /// Builds a `trak` with the given ID, handler and sample entry.
    fn trak(id: u32, handler: [u8; 4], entry: Vec<u8>, extra: Vec<u8>) -> Vec<u8> {
        let tkhd = full(
            *b"tkhd",
            0,
            1,
            &cat(&[
                vec![0; 8],
                be32(id),
                vec![0; 4],
                be32(0),
                vec![0; 12],
                vec![0; 2 + 2 + 36 + 8],
            ]),
        );
        let mdhd = full(
            *b"mdhd",
            0,
            0,
            &cat(&[vec![0; 8], be32(1000), be32(5000), be16(0), be16(0)]),
        );
        let hdlr = full(
            *b"hdlr",
            0,
            0,
            &cat(&[vec![0; 4], handler.to_vec(), vec![0; 12], vec![0]]),
        );
        let stbl = bx(*b"stbl", &full(*b"stsd", 0, 0, &cat(&[be32(1), entry])));
        let mdia = bx(*b"mdia", &cat(&[mdhd, hdlr, bx(*b"minf", &stbl)]));
        bx(*b"trak", &cat(&[tkhd, extra, mdia]))
    }

    /// A minimal AVC video sample entry.
    fn avc_entry() -> Vec<u8> {
        let mut fields = vec![0; 24];
        fields.extend(be16(1920));
        fields.extend(be16(1080));
        fields.extend(vec![0; 50]);
        bx(
            *b"avc1",
            &cat(&[fields, bx(*b"avcC", &[1, 100, 0, 40, 0xFF, 0xE0, 0])]),
        )
    }

    /// A minimal AAC-less audio sample entry (unknown codec is fine here).
    fn audio_entry() -> Vec<u8> {
        let mut fields = vec![0; 16];
        fields.extend(be16(2));
        fields.extend(be16(16));
        fields.extend(vec![0; 4]);
        fields.extend(be32(48_000 << 16));
        bx(*b"ac-3", &cat(&[fields, bx(*b"dac3", &[0x10, 0x3C, 0x00])]))
    }

    /// Builds a complete file: ftyp, mdat, then moov (moov-at-end layout).
    fn file(moov_children: &[Vec<u8>]) -> Vec<u8> {
        let mvhd = full(
            *b"mvhd",
            0,
            0,
            &cat(&[vec![0; 8], be32(600), be32(600 * 90), vec![0; 80]]),
        );
        let mut children = vec![mvhd];
        children.extend_from_slice(moov_children);
        cat(&[
            bx(
                *b"ftyp",
                &cat(&[b"M4V ".to_vec(), be32(0), b"isom".to_vec()]),
            ),
            bx(*b"mdat", &[0; 64]),
            bx(*b"moov", &cat(&children)),
        ])
    }

    /// The whole pipeline: tracks, duration, brand, metadata and category.
    #[test]
    fn probes_complete_file() {
        let ilst = bx(
            *b"ilst",
            &bx(*b"stik", &bx(*b"data", &cat(&[be32(21), be32(0), vec![9]]))),
        );
        let meta = full(*b"meta", 0, 0, &ilst);
        let data = file(&[
            trak(1, *b"vide", avc_entry(), vec![]),
            trak(2, *b"soun", audio_entry(), vec![]),
            bx(*b"udta", &meta),
        ]);
        let info = Probe::default().probe(&data).unwrap();
        assert_eq!(info.major_brand, Some(FourCc::new(*b"M4V ")));
        assert_eq!(info.duration, Some(Duration::from_secs(90)));
        assert_eq!(info.tracks.len(), 2);
        assert_eq!(info.tracks[0].codec_string().as_str(), "avc1.640028");
        assert_eq!(info.tracks[1].as_audio().unwrap().channels, Some(6));
        assert_eq!(info.category(), Some(Category::Movies));
    }

    /// Builds a file with the given track ID (changes `moov`, like a retag) and media data.
    fn file_with_media(track_id: u32, media: &[u8]) -> Vec<u8> {
        let mut data = file(&[trak(track_id, *b"vide", avc_entry(), vec![])]);
        data.extend_from_slice(&bx(*b"mdat", media));
        data
    }

    /// The fingerprint follows the media data: a retag (different `moov`) or moving the
    /// data keeps it; different media data changes it.
    #[test]
    fn fingerprint_follows_media_data() {
        let probe = Probe::default();
        let media = vec![7_u8; 4096];
        let first = probe
            .probe_full(&file_with_media(1, &media))
            .unwrap()
            .fingerprint;
        assert_eq!(
            probe
                .probe_full(&file_with_media(2, &media))
                .unwrap()
                .fingerprint,
            first
        );

        let mut other = media.clone();
        other[100] = 8;
        assert_ne!(
            probe
                .probe_full(&file_with_media(1, &other))
                .unwrap()
                .fingerprint,
            first
        );
    }

    /// Large media data is sampled at start, middle and end; bytes between the samples do
    /// not affect the fingerprint, bytes inside them do.
    #[test]
    fn large_media_is_sampled() {
        let probe = Probe::default();
        let size = 8 * 1024 * 1024;
        let media = vec![1_u8; size];
        let base = probe
            .probe_full(&file_with_media(1, &media))
            .unwrap()
            .fingerprint;

        let mut outside = media.clone();
        outside[2 * 1024 * 1024] = 9; // between the first and middle samples
        assert_eq!(
            probe
                .probe_full(&file_with_media(1, &outside))
                .unwrap()
                .fingerprint,
            base
        );

        for position in [10, size / 2, size - 10] {
            let mut inside = media.clone();
            inside[position] = 9;
            assert_ne!(
                probe
                    .probe_full(&file_with_media(1, &inside))
                    .unwrap()
                    .fingerprint,
                base,
                "byte {position}"
            );
        }
    }

    /// Without media data the fingerprint falls back to `moov` and size.
    #[test]
    fn fingerprint_without_media_uses_moov() {
        let probe = Probe::default();
        let bare = |id| {
            let mut data = cat(&[bx(*b"ftyp", b"isom")]);
            let mvhd = full(
                *b"mvhd",
                0,
                0,
                &cat(&[vec![0; 8], be32(600), be32(600), vec![0; 80]]),
            );
            data.extend(bx(
                *b"moov",
                &cat(&[mvhd, trak(id, *b"vide", avc_entry(), vec![])]),
            ));
            data
        };
        let first = probe.probe_full(&bare(1)).unwrap().fingerprint;
        assert_eq!(probe.probe_full(&bare(1)).unwrap().fingerprint, first);
        assert_ne!(probe.probe_full(&bare(2)).unwrap().fingerprint, first);
    }

    /// A chapter track referenced by `tref`/`chap` is removed from the track list.
    #[test]
    fn chapter_tracks_are_not_listed() {
        let chap_ref = bx(*b"tref", &bx(*b"chap", &be32(3)));
        let text = bx(*b"text", &[0; 8]);
        let data = file(&[
            trak(1, *b"vide", avc_entry(), chap_ref),
            trak(3, *b"text", text, vec![]),
        ]);
        let info = Probe::default().probe(&data).unwrap();
        assert_eq!(info.tracks.len(), 1);
    }

    /// Non-MP4 data, a missing moov and an oversized moov are reported precisely.
    #[test]
    fn structural_errors() {
        let probe = Probe::default();
        assert!(matches!(
            probe.probe(&b"\x00\x00\x00\x08\x01\x02\x03\x04".to_vec()),
            Err(ProbeError::NotMp4)
        ));
        assert!(matches!(probe.probe(&Vec::new()), Err(ProbeError::NotMp4)));
        assert!(matches!(
            probe.probe(&bx(*b"ftyp", b"isom")),
            Err(ProbeError::MissingMoov)
        ));

        let small = Probe::new(ProbeLimits {
            max_moov_size: 16,
            ..ProbeLimits::default()
        });
        assert!(matches!(
            small.probe(&file(&[])),
            Err(ProbeError::MoovTooLarge { .. })
        ));

        let mut truncated = file(&[]);
        truncated.truncate(truncated.len() - 10);
        assert!(probe.probe(&truncated).is_err());
    }

    /// Too many tracks hit the track limit.
    #[test]
    fn track_limit() {
        let data = file(&[
            trak(1, *b"vide", avc_entry(), vec![]),
            trak(2, *b"vide", avc_entry(), vec![]),
        ]);
        let probe = Probe::new(ProbeLimits {
            max_tracks: 1,
            ..ProbeLimits::default()
        });
        assert!(matches!(
            probe.probe(&data),
            Err(ProbeError::LimitExceeded("tracks"))
        ));
    }
}
