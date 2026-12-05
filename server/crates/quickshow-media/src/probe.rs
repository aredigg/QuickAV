//! The probe: reads an MP4 file's structure and metadata into a [`MediaInfo`].

use std::fs::File;
use std::path::Path;

use quickshow_core::{FourCc, MediaInfo};

use crate::atom::{Atom, BoxHeader};
use crate::chapters::{parse_chpl, read_chapter_track};
use crate::error::{ProbeError, Result};
use crate::ilst::{find_ilst, parse_ilst};
use crate::source::ReadAt;
use crate::track::{ParsedTrack, parse_trak, to_duration};

/// Safety limits applied while probing untrusted files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ProbeLimits {
    /// Largest `moov` box read into memory. Long 8K files have large sample tables
    /// (tens of MB); the default of 256 MiB leaves ample room.
    pub max_moov_size: u64,
    /// Most top-level boxes scanned while looking for `moov`.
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
/// chapter track), never the media data, so probing a 100 GB 8K file costs the same as a
/// small one. `moov` may come before or after the media data.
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

    /// Opens and probes the file at `path`.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be opened or read, or for the reasons listed on
    /// [`probe`](Self::probe).
    pub fn probe_path(&self, path: &Path) -> Result<MediaInfo> {
        self.probe(&File::open(path)?)
    }

    /// Probes an MP4 file from any random-access source.
    ///
    /// # Errors
    ///
    /// [`ProbeError::NotMp4`] when the source does not start with an ISO-BMFF box,
    /// [`ProbeError::MissingMoov`] when no `moov` box exists, [`ProbeError::MoovTooLarge`]
    /// or [`ProbeError::LimitExceeded`] when a limit is hit, structural errors from the
    /// `moov` content, and I/O errors from the source.
    pub fn probe<S: ReadAt + ?Sized>(&self, source: &S) -> Result<MediaInfo> {
        let length = source.len()?;
        let mut offset = 0_u64;
        let mut major_brand = None;
        let mut boxes = 0_usize;
        let mut header_buf = [0_u8; BoxHeader::MAX_LEN];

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
                Err(error) => return Err(error),
            };
            if offset == 0 && !header.kind.0.iter().all(|b| (0x20..=0x7E).contains(b)) {
                return Err(ProbeError::NotMp4);
            }
            let size = header.size.unwrap_or(length - offset);
            let body_offset = offset + header.header_len;
            let body_length = size - header.header_len;
            match &header.kind.0 {
                b"ftyp" if body_length >= 4 => {
                    let mut brand = [0_u8; 4];
                    source.read_exact_at(&mut brand, body_offset)?;
                    major_brand = Some(FourCc::new(brand));
                }
                b"moov" => {
                    if body_length > self.limits.max_moov_size {
                        return Err(ProbeError::MoovTooLarge {
                            size: body_length,
                            limit: self.limits.max_moov_size,
                        });
                    }
                    if body_offset + body_length > length {
                        return Err(ProbeError::Truncated("moov"));
                    }
                    let body = source.read_vec_at(body_offset, body_length)?;
                    let moov = Atom {
                        kind: header.kind,
                        body: &body,
                        offset: body_offset,
                    };
                    let mut info = self.parse_moov(source, &moov)?;
                    info.major_brand = major_brand;
                    return Ok(info);
                }
                _ => {}
            }
            offset = offset
                .checked_add(size)
                .ok_or(ProbeError::Malformed("box size"))?;
        }
        if boxes == 0 {
            Err(ProbeError::NotMp4)
        } else {
            Err(ProbeError::MissingMoov)
        }
    }

    /// Interprets a `moov` box: movie header, tracks, metadata and chapters.
    fn parse_moov<S: ReadAt + ?Sized>(&self, source: &S, moov: &Atom<'_>) -> Result<MediaInfo> {
        let mut info = MediaInfo::default();
        let mut timescale = 0_u32;
        let mut movie_duration = None;
        let mut fragment_duration = None;
        let mut parsed: Vec<ParsedTrack> = Vec::new();
        let mut udta = None;
        let mut moov_meta = None;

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

        info.tracks = parsed
            .into_iter()
            .filter(|p| !is_chapter_track(p))
            .filter_map(|p| p.track)
            .collect();
        Ok(info)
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
