//! Shared helpers for the library integration tests: a minimal MP4 builder, a settable
//! clock and an in-memory library.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers: not every test uses every helper, and a panic is the test failure"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use quickav_library::{Clock, Library, LibraryOptions, MemoryFileSystem};

/// A clock tests can set and advance.
#[derive(Debug, Default)]
pub(crate) struct TestClock(AtomicI64);

impl TestClock {
    /// Creates a clock at the given time (seconds since the epoch).
    pub(crate) fn at(seconds: i64) -> Arc<Self> {
        Arc::new(Self(AtomicI64::new(seconds)))
    }

    /// Moves the clock forward.
    pub(crate) fn advance(&self, seconds: i64) {
        self.0.fetch_add(seconds, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    /// Returns the current test time.
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// One iTunes tag for [`mp4`].
#[derive(Clone, Copy)]
pub(crate) enum Tag<'a> {
    /// UTF-8 text tag, e.g. `Tag::Text(*b"tvsh", "Show")`.
    Text([u8; 4], &'a str),
    /// One-byte integer tag (`stik`, `hdvd`, `rtng`).
    Byte([u8; 4], u8),
    /// Four-byte integer tag (`tvsn`, `tves`).
    Int([u8; 4], u32),
    /// Number/total pair (`trkn`, `disk`).
    Pair([u8; 4], u16, u16),
    /// Freeform `----` tag in the `com.apple.iTunes` namespace.
    Freeform(&'a str, &'a str),
}

/// Builds a box with a 32-bit size.
fn bx(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(body.len() + 8)
        .unwrap()
        .to_be_bytes()
        .to_vec();
    out.extend_from_slice(&kind);
    out.extend_from_slice(body);
    out
}

/// Builds a full box (version 0, no flags).
fn full(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut inner = vec![0, 0, 0, 0];
    inner.extend_from_slice(body);
    bx(kind, &inner)
}

/// Builds a `data` atom.
fn data(type_code: u32, value: &[u8]) -> Vec<u8> {
    let mut body = type_code.to_be_bytes().to_vec();
    body.extend_from_slice(&[0; 4]);
    body.extend_from_slice(value);
    bx(*b"data", &body)
}

/// Encodes one tag as an `ilst` item.
fn tag(tag: &Tag<'_>) -> Vec<u8> {
    match tag {
        Tag::Text(key, text) => bx(*key, &data(1, text.as_bytes())),
        Tag::Byte(key, value) => bx(*key, &data(21, &[*value])),
        Tag::Int(key, value) => bx(*key, &data(21, &value.to_be_bytes())),
        Tag::Pair(key, number, total) => {
            let mut value = vec![0, 0];
            value.extend_from_slice(&number.to_be_bytes());
            value.extend_from_slice(&total.to_be_bytes());
            value.extend_from_slice(&[0, 0]);
            bx(*key, &data(0, &value))
        }
        Tag::Freeform(name, value) => {
            let mut body = full(*b"mean", b"com.apple.iTunes");
            body.extend(full(*b"name", name.as_bytes()));
            body.extend(data(1, value.as_bytes()));
            bx(*b"----", &body)
        }
    }
}

/// Builds a `trak` with one sample entry under the given handler.
fn trak(id: u32, handler: [u8; 4], entry: Vec<u8>) -> Vec<u8> {
    let mut tkhd = vec![0; 8];
    tkhd.extend_from_slice(&id.to_be_bytes());
    tkhd.extend_from_slice(&[0; 4 + 4 + 8 + 2 + 2 + 2 + 2 + 36 + 8]);
    let mut mdhd = vec![0; 8];
    mdhd.extend_from_slice(&1000_u32.to_be_bytes());
    mdhd.extend_from_slice(&60_000_u32.to_be_bytes());
    mdhd.extend_from_slice(&[0; 4]);
    let mut hdlr = vec![0; 4];
    hdlr.extend_from_slice(&handler);
    hdlr.extend_from_slice(&[0; 13]);
    let mut stsd = 1_u32.to_be_bytes().to_vec();
    stsd.extend(entry);
    let stbl = bx(*b"stbl", &full(*b"stsd", &stsd));
    let mut mdia = full(*b"mdhd", &mdhd);
    mdia.extend(full(*b"hdlr", &hdlr));
    mdia.extend(bx(*b"minf", &stbl));
    let mut body = full(*b"tkhd", &tkhd);
    // Enabled flag lives in the full-box flags; patch it in.
    body[11] = 1;
    body.extend(bx(*b"mdia", &mdia));
    bx(*b"trak", &body)
}

/// Builds a minimal but valid MP4: an AVC video track (unless `audio_only`), an AAC-less
/// audio track, a one-minute duration and the given tags. Probing reads only `moov`, so no
/// media data is needed. `salt` makes otherwise identical files differ (distinct
/// fingerprints).
pub(crate) fn mp4(tags: &[Tag<'_>], audio_only: bool, salt: u32) -> Vec<u8> {
    let video = (!audio_only).then_some(Video {
        width: 1920,
        height: 1080,
        hdr: false,
    });
    mp4_video(tags, video, salt)
}

/// The video track of [`mp4_video`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Video {
    /// Width in pixels.
    pub(crate) width: u16,
    /// Height in pixels.
    pub(crate) height: u16,
    /// HDR10 (PQ transfer in a `colr` box).
    pub(crate) hdr: bool,
}

/// Like [`mp4`], with a video track of the given size and dynamic range (or none).
pub(crate) fn mp4_video(tags: &[Tag<'_>], video: Option<Video>, salt: u32) -> Vec<u8> {
    let mut mvhd = vec![0; 8];
    mvhd.extend_from_slice(&1000_u32.to_be_bytes());
    mvhd.extend_from_slice(&60_000_u32.to_be_bytes());
    mvhd.extend_from_slice(&[0; 80]);
    let mut moov = full(*b"mvhd", &mvhd);
    if let Some(video) = video {
        let mut visual = vec![0; 24];
        visual.extend_from_slice(&video.width.to_be_bytes());
        visual.extend_from_slice(&video.height.to_be_bytes());
        visual.extend_from_slice(&[0; 50]);
        visual.extend(bx(*b"avcC", &[1, 100, 0, 40, 0xFF, 0xE0, 0]));
        if video.hdr {
            // nclx: BT.2020 primaries (9), PQ transfer (16), BT.2020 matrix (9), limited range.
            let mut colr = b"nclx".to_vec();
            for value in [9_u16, 16, 9] {
                colr.extend_from_slice(&value.to_be_bytes());
            }
            colr.push(0);
            visual.extend(bx(*b"colr", &colr));
        }
        moov.extend(trak(1, *b"vide", bx(*b"avc1", &visual)));
    }
    let mut sound = vec![0; 16];
    sound.extend_from_slice(&2_u16.to_be_bytes());
    sound.extend_from_slice(&16_u16.to_be_bytes());
    sound.extend_from_slice(&[0; 4]);
    sound.extend_from_slice(&(48_000_u32 << 16).to_be_bytes());
    moov.extend(trak(2, *b"soun", bx(*b"ac-3", &sound)));
    let ilst: Vec<u8> = tags.iter().flat_map(tag).collect();
    moov.extend(bx(*b"udta", &full(*b"meta", &bx(*b"ilst", &ilst))));
    moov.extend(bx(*b"free", &salt.to_be_bytes()));
    let mut file = bx(*b"ftyp", b"isom\0\0\0\0");
    file.extend(bx(*b"moov", &moov));
    file
}

/// Like [`mp4`], followed by an `mdat` box holding `media` — the media data the
/// fingerprint is computed from.
pub(crate) fn mp4_with_media(tags: &[Tag<'_>], media: &[u8]) -> Vec<u8> {
    let mut file = mp4(tags, false, 0);
    file.extend(bx(*b"mdat", media));
    file
}

/// Reads a committed media fixture.
pub(crate) fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quickav-media/tests/fixtures")
        .join(name);
    std::fs::read(path).unwrap()
}

/// Creates an in-memory library over `/media` with the given filesystem and clock.
pub(crate) fn library(fs: &Arc<MemoryFileSystem>, clock: &Arc<TestClock>) -> Library {
    Library::open_in_memory(
        vec![PathBuf::from("/media")],
        Arc::clone(fs) as _,
        Arc::clone(clock) as _,
        LibraryOptions::default(),
    )
    .unwrap()
}
