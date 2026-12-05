//! Property tests: the probe must never panic, whatever bytes it is given.
//!
//! Complements the `cargo-fuzz` targets with checks that run in every `cargo test`, on
//! stable Rust and in the test VMs.

use proptest::prelude::*;

use crate::Probe;
use crate::testutil::{be16, be32, bx, cat, full};

/// A small but complete MP4 file whose bytes the mutation test corrupts.
fn valid_file() -> Vec<u8> {
    let mvhd = full(
        *b"mvhd",
        0,
        0,
        &cat(&[vec![0; 8], be32(600), be32(6000), vec![0; 80]]),
    );
    let tkhd = full(*b"tkhd", 0, 1, &cat(&[vec![0; 8], be32(1), vec![0; 64]]));
    let mdhd = full(
        *b"mdhd",
        0,
        0,
        &cat(&[vec![0; 8], be32(1000), be32(10_000), be16(0x15C7), be16(0)]),
    );
    let hdlr = full(
        *b"hdlr",
        0,
        0,
        &cat(&[vec![0; 4], b"vide".to_vec(), vec![0; 13]]),
    );
    let mut visual = vec![0; 24];
    visual.extend(be16(3840));
    visual.extend(be16(2160));
    visual.extend(vec![0; 50]);
    let entry = bx(
        *b"hvc1",
        &cat(&[
            visual,
            bx(
                *b"hvcC",
                &[
                    1, 2, 0x20, 0, 0, 0, 0xB0, 0, 0, 0, 0, 0, 153, 0xF0, 0, 0xFC, 0xFD, 0xFA, 0xFA,
                ],
            ),
        ]),
    );
    let stbl = bx(
        *b"stbl",
        &cat(&[
            full(*b"stsd", 0, 0, &cat(&[be32(1), entry])),
            full(*b"stts", 0, 0, &cat(&[be32(1), be32(240), be32(42)])),
            full(*b"stsz", 0, 0, &cat(&[be32(100), be32(240)])),
        ]),
    );
    let mdia = bx(*b"mdia", &cat(&[mdhd, hdlr, bx(*b"minf", &stbl)]));
    let trak = bx(*b"trak", &cat(&[tkhd, mdia]));
    let tag = bx(
        *b"\xA9nam",
        &bx(*b"data", &cat(&[be32(1), be32(0), b"Title".to_vec()])),
    );
    let udta = bx(*b"udta", &full(*b"meta", 0, 0, &bx(*b"ilst", &tag)));
    cat(&[
        bx(*b"ftyp", b"isom\0\0\0\0"),
        bx(*b"moov", &cat(&[mvhd, trak, udta])),
    ])
}

proptest! {
    /// Arbitrary bytes produce a result or an error — never a panic.
    #[test]
    fn arbitrary_bytes_never_panic(data in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = Probe::default().probe(&data);
    }

    /// Corrupting bytes of a valid file never panics either; these inputs get past the
    /// first checks and exercise the inner parsers.
    #[test]
    fn corrupted_files_never_panic(
        edits in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..16),
        cut in any::<prop::sample::Index>(),
    ) {
        let mut data = valid_file();
        for (index, value) in edits {
            let position = index.index(data.len());
            data[position] = value;
        }
        let keep = cut.index(data.len() + 1);
        data.truncate(keep.max(data.len() / 2));
        let _ = Probe::default().probe(&data);
    }
}

/// The unmodified mutation base parses, so the mutation test starts from a valid file.
#[test]
fn mutation_base_is_valid() {
    let info = Probe::default().probe(&valid_file()).unwrap();
    assert_eq!(info.tracks.len(), 1);
    assert_eq!(info.metadata.title.as_deref(), Some("Title"));
    assert_eq!(info.tracks[0].codec_string().as_str(), "hvc1.2.4.L153.B0");
}
