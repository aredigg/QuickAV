//! Tests of segments against the files they are made from, sample by sample.

use std::path::Path;

use quickav_core::{AudioCodec, DolbyVisionConfig, FourCc, MediaInfo, TrackKind};

use super::{SegmentLimits, Segmented, TEXT_SEGMENT};
use crate::atom::{Atom, Atoms, find};
use crate::probe::{Probe, ProbeLimits};
use crate::sample_table::SampleTable;

/// Every fixture that suits, with the number of its sound and subtitle tracks.
const SUITABLE: [(&str, usize, usize); 10] = [
    ("hls_h264.m4v", 3, 2),
    ("hls_hevc_hlg.mp4", 1, 0),
    ("hls_hevc_hdr10.mp4", 1, 0),
    ("playback_12s.mp4", 1, 0),
    ("movie_h264_aac.mp4", 1, 0),
    ("movie_two_audio.mp4", 2, 1),
    ("vidl_episode.m4v", 1, 2),
    ("show_episode_hevc.mp4", 1, 0),
    ("av1_aac.mp4", 1, 0),
    ("hdr10_8k_hevc_eac3.mp4", 1, 0),
];

/// One sample as a player sees it.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Seen {
    /// Its bytes.
    bytes: Vec<u8>,
    /// Decode time.
    decode: i64,
    /// Presentation time.
    show: i64,
    /// Whether it can be decoded on its own.
    sync: bool,
}

/// Reads a fixture.
fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read(path.join(name)).unwrap()
}

/// Describes and cuts a file.
fn cut(data: &[u8]) -> (MediaInfo, Option<Segmented>) {
    let info = Probe::default().probe(data).unwrap();
    let plan = Segmented::plan(data, &info, ProbeLimits::default()).unwrap();
    (info, plan)
}

/// The box at a path of names.
fn dig<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<Atom<'a>> {
    let mut atom = find(Atoms::new(data, 0), *path[0])?;
    for kind in &path[1..] {
        atom = atom.child(**kind)?;
    }
    Some(atom)
}

/// The 32-bit numbers of a box.
fn numbers(atom: &Atom<'_>) -> Vec<u32> {
    let words = atom.body.as_chunks::<4>().0;
    words.iter().map(|&word| u32::from_be_bytes(word)).collect()
}

/// The samples of a track in the file, and the time in it that is shown first.
fn original(data: &[u8], track: u32) -> (Vec<Seen>, i64) {
    let moov = dig(data, &[b"moov"]).unwrap();
    let trak = moov
        .children()
        .map(Result::unwrap)
        .filter(|atom| atom.kind.0 == *b"trak")
        .find(|trak| numbers(&trak.child(*b"tkhd").unwrap())[3] == track)
        .unwrap();
    let minf = trak.child(*b"mdia").unwrap().child(*b"minf").unwrap();
    let stbl = minf.child(*b"stbl").unwrap();
    let shifts: Vec<i64> = stbl.child(*b"ctts").map_or_else(Vec::new, |ctts| {
        numbers(&ctts)[2..]
            .chunks(2)
            .flat_map(|run| std::iter::repeat_n(i64::from(run[1].cast_signed()), run[0] as usize))
            .collect()
    });
    let keys = stbl
        .child(*b"stss")
        .map(|stss| numbers(&stss)[2..].to_vec());
    let samples = SampleTable::parse(&stbl)
        .unwrap()
        .locations(usize::MAX)
        .iter()
        .zip(0_u32..)
        .map(|(&(offset, size, time), index)| {
            let start = usize::try_from(offset).unwrap();
            let decode = i64::try_from(time).unwrap();
            Seen {
                bytes: data[start..start + size as usize].to_vec(),
                decode,
                show: decode + shifts.get(index as usize).copied().unwrap_or(0),
                sync: keys.as_ref().is_none_or(|keys| keys.contains(&(index + 1))),
            }
        })
        .collect();
    let first = trak.child(*b"edts").map_or(0, |edts| {
        i64::from(numbers(&edts.child(*b"elst").unwrap())[3])
    });
    (samples, first)
}

/// All bytes of a segment, read in pieces of `step`.
fn bytes(plan: &Segmented, data: &[u8], track: u32, number: u32, step: usize) -> Option<Vec<u8>> {
    let segment = plan.segment(data, track, number).unwrap()?;
    let mut out = vec![0; usize::try_from(segment.len()).unwrap()];
    for (index, piece) in out.chunks_mut(step).enumerate() {
        segment
            .read_exact_at(data, piece, (index * step) as u64)
            .unwrap();
    }
    Some(out)
}

/// The samples of a segment, found the way a player does.
fn parse(segment: &[u8], track: u32) -> Vec<Seen> {
    let kinds: Vec<_> = Atoms::new(segment, 0)
        .map(|atom| atom.unwrap().kind.0)
        .collect();
    assert_eq!(kinds, [*b"moof", *b"mdat"]);
    let traf = dig(segment, &[b"moof", b"traf"]).unwrap();
    assert_eq!(numbers(&traf.child(*b"tfhd").unwrap()), [0x02_0000, track]);
    let tfdt = numbers(&traf.child(*b"tfdt").unwrap());
    let mut decode = i64::from(tfdt[1]) << 32 | i64::from(tfdt[2]);
    let trun = numbers(&traf.child(*b"trun").unwrap());
    assert_eq!(trun[0], 0x0100_0F01);
    let mut at = trun[2] as usize;
    let samples: Vec<Seen> = trun[3..]
        .chunks(4)
        .map(|entry| {
            let seen = Seen {
                bytes: segment[at..at + entry[1] as usize].to_vec(),
                decode,
                show: decode + i64::from(entry[3].cast_signed()),
                sync: entry[2] == 0x0200_0000,
            };
            at += entry[1] as usize;
            decode += i64::from(entry[0]);
            seen
        })
        .collect();
    assert_eq!(samples.len(), trun[1] as usize);
    assert_eq!(at, segment.len(), "nothing but samples in the media");
    samples
}

/// The lengths a playlist gives its segments, and their names.
fn listed(playlist: &str) -> Vec<(f64, &str)> {
    let lines: Vec<&str> = playlist.lines().collect();
    lines
        .windows(2)
        .filter_map(|pair| {
            let length = pair[0].strip_prefix("#EXTINF:")?.strip_suffix(',')?;
            Some((length.parse().unwrap(), pair[1]))
        })
        .collect()
}

/// For every format: the segments have all samples of every track, with the same bytes, order
/// and times, and the picture's start with a key frame.
#[test]
fn segments_have_every_sample() {
    for (name, sounds, texts) in SUITABLE {
        let data = fixture(name);
        let (info, plan) = cut(&data);
        let plan = plan.unwrap_or_else(|| panic!("{name} suits"));
        assert_eq!(
            (plan.audio.len(), plan.text.len()),
            (sounds, texts),
            "{name}"
        );
        for track in &info.tracks {
            if track.as_subtitle().is_some() {
                continue;
            }
            let (expected, first) = original(&data, track.id);
            let playlist = plan.playlist(track.id).unwrap();
            let mut seen = Vec::new();
            for (number, (_, file)) in (0..).zip(listed(&playlist)) {
                assert_eq!(file, format!("{number}.m4s"));
                let whole = bytes(&plan, &data, track.id, number, usize::MAX).unwrap();
                for step in [1000, 4096] {
                    assert!(bytes(&plan, &data, track.id, number, step).unwrap() == whole);
                }
                let samples = parse(&whole, track.id);
                if track.as_video().is_some() {
                    assert!(
                        samples[0].sync,
                        "{name}: segment {number} starts with a key frame"
                    );
                }
                seen.extend(samples);
            }
            // The picture starts at zero. The sound keeps its times, and says where to begin.
            assert_eq!(seen.len(), expected.len(), "{name}");
            let setup = plan.initialization(track.id).unwrap();
            let edit = dig(setup, &[b"moov", b"trak", b"edts", b"elst"]);
            let moved = if track.as_video().is_some() {
                assert!(edit.is_none(), "{name}");
                assert_eq!(
                    seen.iter().map(|sample| sample.show).min(),
                    Some(0),
                    "{name}"
                );
                first
            } else {
                assert_eq!(i64::from(numbers(&edit.unwrap())[3]), first, "{name}");
                0
            };
            for (before, after) in expected.iter().zip(&seen) {
                assert!(before.bytes == after.bytes, "{name}");
                assert_eq!(before.sync, after.sync, "{name}");
                assert_eq!(before.show - moved, after.show, "{name}");
            }
            assert!(
                plan.segment(data.as_slice(), track.id, 1000)
                    .unwrap()
                    .is_none()
            );
        }
    }
}

/// Segments of the picture are six seconds where key frames allow, all tracks are cut at the
/// same times, and the playlist's times are those in the segments.
#[test]
fn tracks_are_cut_together() {
    let data = fixture("hls_h264.m4v");
    let (info, plan) = cut(&data);
    let plan = plan.unwrap();
    let scales = [30_000.0, 48_000.0, 48_000.0, 48_000.0];
    for (track, scale) in info.tracks.iter().zip(scales) {
        let playlist = plan.playlist(track.id).unwrap();
        let segments = listed(&playlist);
        assert!(segments.len() >= 4, "{}", segments.len());
        assert!(playlist.contains("#EXT-X-TARGETDURATION:6\n"), "{playlist}");
        let mut start = 0.0;
        for (number, (length, _)) in (0..).zip(&segments) {
            assert!(*length <= 6.0, "{length}");
            let samples = parse(
                &bytes(&plan, &data, track.id, number, usize::MAX).unwrap(),
                track.id,
            );
            let first = samples.iter().map(|sample| sample.show).min().unwrap();
            let first = f64::from(i32::try_from(first).unwrap()) / scale;
            assert!(
                (first - start).abs() < 0.04,
                "track {}: {first}, {start}",
                track.id
            );
            start += length;
        }
        assert!((start - 20.02).abs() < 0.01, "{start}");
    }
}

/// The initialization segment alone describes the track as the file does.
#[test]
fn initialization_describes_the_track() {
    for (name, ..) in SUITABLE {
        let data = fixture(name);
        let (info, plan) = cut(&data);
        let plan = plan.unwrap();
        for track in info
            .tracks
            .iter()
            .filter(|track| track.as_subtitle().is_none())
        {
            let setup = plan.initialization(track.id).unwrap();
            // No samples yet, so no duration: players add the segments' to it.
            for (path, at) in [
                (&[b"moov", b"mvhd"][..], 4),
                (&[b"moov", b"trak", b"tkhd"], 5),
                (&[b"moov", b"trak", b"mdia", b"mdhd"], 4),
            ] {
                assert_eq!(numbers(&dig(setup, path).unwrap())[at], 0, "{name}");
            }
            // Apple's players ignore where AAC begins without these.
            let table = [b"moov", b"trak", b"mdia", b"minf", b"stbl"];
            let aac = track
                .as_audio()
                .is_some_and(|sound| matches!(sound.codec, AudioCodec::Aac { .. }));
            for kind in [b"sgpd", b"sbgp"] {
                let path: Vec<_> = table.into_iter().chain([kind]).collect();
                assert_eq!(dig(setup, &path).is_some(), aac, "{name}");
            }
            let mut file = setup.to_vec();
            file.extend(bytes(&plan, &data, track.id, 0, usize::MAX).unwrap());
            let described = Probe::default().probe(file.as_slice()).unwrap();
            assert!(described.fragmented);
            let [found] = described.tracks.as_slice() else {
                panic!("{name}: one track");
            };
            assert_eq!(
                (found.id, &found.language),
                (track.id, &track.language),
                "{name}"
            );
            match (&found.kind, &track.kind) {
                (TrackKind::Video(found), TrackKind::Video(track)) => {
                    assert_eq!(found.codec, track.codec, "{name}");
                    assert_eq!((found.width, found.height), (track.width, track.height));
                    assert_eq!(found.color, track.color, "{name}");
                    assert_eq!(found.mastering_display, track.mastering_display);
                    assert_eq!(found.frame_rate, track.frame_rate, "{name}");
                }
                (TrackKind::Audio(found), TrackKind::Audio(track)) => {
                    assert_eq!(found.codec, track.codec, "{name}");
                    assert_eq!(found.channels, track.channels);
                    assert_eq!(found.sample_rate, track.sample_rate);
                }
                _ => panic!("{name}: another kind"),
            }
        }
    }
}

/// The line of the main playlist that describes the picture.
fn picture_line(plan: &Segmented) -> String {
    let playlist = plan.main_playlist();
    let line = playlist
        .lines()
        .find(|line| line.starts_with("#EXT-X-STREAM-INF:"));
    line.unwrap().to_owned()
}

/// The main playlist names formats, size, frame rate and range, for every kind of picture.
#[test]
fn main_playlist_describes_the_picture() {
    for (name, wanted) in [
        (
            "hls_h264.m4v",
            vec![
                "CODECS=\"avc1.64",
                ",ac-3,mp4a.40.2\"",
                "FRAME-RATE=29.970",
                "VIDEO-RANGE=SDR",
                "AUDIO=\"sound\",SUBTITLES=\"subtitles\"",
            ],
        ),
        (
            "hls_hevc_hlg.mp4",
            vec![
                "CODECS=\"hvc1.2.",
                ",ec-3\"",
                "FRAME-RATE=60.000",
                "VIDEO-RANGE=HLG",
            ],
        ),
        (
            "hls_hevc_hdr10.mp4",
            vec![
                ",alac\"",
                "RESOLUTION=320x180",
                "FRAME-RATE=23.976",
                "VIDEO-RANGE=PQ",
            ],
        ),
        ("av1_aac.mp4", vec!["CODECS=\"av01.0.", "VIDEO-RANGE=SDR"]),
        (
            "hdr10_8k_hevc_eac3.mp4",
            vec!["RESOLUTION=7680x4320", "VIDEO-RANGE=PQ"],
        ),
    ] {
        let line = picture_line(&cut(&fixture(name)).1.unwrap());
        for part in wanted {
            assert!(line.contains(part), "{name}: {part} in {line}");
        }
    }
}

/// Dolby Vision: a profile other players can show is a supplement to what they see (HDR10 or
/// HLG); profile 5, which they cannot, is named itself.
#[test]
fn main_playlist_describes_dolby_vision() {
    let data = fixture("hls_hevc_hdr10.mp4");
    let line = |entry: &[u8; 4], profile, compatible| {
        let mut plan = cut(&data).1.unwrap();
        for track in &mut plan.info.tracks {
            if let TrackKind::Video(video) = &mut track.kind {
                video.entry = FourCc::new(*entry);
                video.dolby_vision = Some(DolbyVisionConfig {
                    profile,
                    level: 6,
                    rpu_present: true,
                    el_present: false,
                    bl_present: true,
                    bl_compatibility_id: compatible,
                });
                if compatible == 0 {
                    video.color = None;
                }
            }
        }
        picture_line(&plan)
    };
    let hdr10 = line(b"hvc1", 8, 1);
    assert!(hdr10.contains("CODECS=\"hvc1."), "{hdr10}");
    assert!(
        hdr10.contains("SUPPLEMENTAL-CODECS=\"dvh1.08.06/db1p\""),
        "{hdr10}"
    );
    assert!(line(b"hvc1", 8, 4).contains("dvh1.08.06/db4h"));
    let only = line(b"dvh1", 5, 0);
    assert!(only.contains("CODECS=\"dvh1.05.06,alac\""), "{only}");
    assert!(
        only.contains("VIDEO-RANGE=PQ") && !only.contains("SUPPLEMENTAL"),
        "{only}"
    );
}

/// Sound and subtitle tracks can be chosen: each has a language and a name of its own, one
/// sound plays by default, and no subtitles do.
#[test]
fn main_playlist_offers_tracks() {
    let playlist = cut(&fixture("hls_h264.m4v")).1.unwrap().main_playlist();
    let media: Vec<&str> = playlist
        .lines()
        .filter(|line| line.starts_with("#EXT-X-MEDIA:"))
        .collect();
    let wanted = [
        [
            "TYPE=AUDIO",
            "LANGUAGE=\"eng\",NAME=\"Stereo\"",
            "CHANNELS=\"2\",DEFAULT=YES",
        ],
        [
            "TYPE=AUDIO",
            "LANGUAGE=\"nob\",NAME=\"Norsk\"",
            "CHANNELS=\"2\",DEFAULT=NO",
        ],
        [
            "TYPE=AUDIO",
            "LANGUAGE=\"eng\",NAME=\"Surround\"",
            "CHANNELS=\"6\",DEFAULT=NO",
        ],
        [
            "TYPE=SUBTITLES",
            "LANGUAGE=\"eng\",NAME=\"English\"",
            "DEFAULT=NO",
        ],
        [
            "TYPE=SUBTITLES",
            "LANGUAGE=\"nob\",NAME=\"Norsk\"",
            "DEFAULT=NO",
        ],
    ];
    assert_eq!(media.len(), wanted.len(), "{playlist}");
    for (line, parts) in media.iter().zip(wanted) {
        for part in parts {
            assert!(line.contains(part), "{part} in {line}");
        }
    }
}

/// Two tracks with the same name get different ones, and a title cannot break the playlist.
#[test]
fn names_are_unique_and_safe() {
    let mut plan = cut(&fixture("hls_h264.m4v")).1.unwrap();
    for track in &mut plan.info.tracks {
        track.title = Some("My \"best\"\nsound".into());
    }
    let playlist = plan.main_playlist();
    assert!(playlist.contains("NAME=\"My  best  sound\""), "{playlist}");
    assert!(
        playlist.contains("NAME=\"My  best  sound (3)\""),
        "{playlist}"
    );
}

/// Subtitles come with styles, at their times, and in every segment they are on screen in.
#[test]
fn subtitles_are_webvtt() {
    let data = fixture("hls_h264.m4v");
    let plan = cut(&data).1.unwrap();
    let text = |track| plan.subtitles(data.as_slice(), track, 0).unwrap();
    let english = text(plan.text[0].id).unwrap();
    assert_eq!(
        english,
        "WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:0,LOCAL:00:00:00.000\n\n\
         00:00:01.000 --> 00:00:03.000\n<i>Hello</i> &amp; <b>welcome</b>\n\n\
         00:00:05.000 --> 00:00:08.500\nAcross the border\nof two segments\n\n\
         00:00:15.000 --> 00:00:16.000\nBye\n\n"
    );
    assert!(
        text(plan.text[1].id)
            .unwrap()
            .contains("Velkommen, kjære\n")
    );
    assert!(
        plan.subtitles(data.as_slice(), plan.text[0].id, 1)
            .unwrap()
            .is_none()
    );
    assert!(text(plan.video.id).is_none(), "no subtitles in the picture");

    // A long video: one subtitle across the border of two segments.
    let mut long = plan.clone();
    long.cuts.push(150.0);
    long.text[0].cues[1].start = TEXT_SEGMENT - 1000;
    long.text[0].cues[1].end = TEXT_SEGMENT + 1000;
    let track = long.text[0].id;
    assert_eq!(listed(&long.playlist(track).unwrap()).len(), 3);
    for (number, shown) in [(0, true), (1, true), (2, false)] {
        let text = long
            .subtitles(data.as_slice(), track, number)
            .unwrap()
            .unwrap();
        assert_eq!(
            text.contains("00:00:59.000 --> 00:01:01.000"),
            shown,
            "{number}"
        );
    }
}

/// Chapters have starts and lengths up to the next one or the end.
#[test]
fn chapters() {
    let plan = cut(&fixture("hls_h264.m4v")).1.unwrap();
    assert!(plan.main_playlist().contains("com.apple.hls.chapters"));
    let chapters = plan.chapters().unwrap();
    assert_eq!(chapters.len(), 3);
    assert_eq!(
        (chapters[1].0, chapters[1].1, chapters[1].2),
        (7.0, 7.0, "Part 2")
    );
    assert!((chapters[2].1 - 6.02).abs() < 0.01);
    let without = cut(&fixture("playback_12s.mp4")).1.unwrap();
    assert!(without.chapters().is_none());
    assert!(!without.main_playlist().contains("SESSION-DATA"));
}

/// Music, fragmented files, and formats not known to work are played from the file.
#[test]
fn others_do_not_suit() {
    for name in ["music_alac.m4a", "audio_opus.mp4", "fragmented.mp4"] {
        let (info, plan) = cut(&fixture(name));
        assert!(!Segmented::suits(&info) && plan.is_none(), "{name}");
    }
    let info = cut(&fixture("hls_hevc_hdr10.mp4")).0;
    let with_entry = |entry: &[u8; 4]| {
        let mut info = info.clone();
        for track in &mut info.tracks {
            if let TrackKind::Video(video) = &mut track.kind {
                video.entry = FourCc::new(*entry);
            }
        }
        Segmented::suits(&info)
    };
    assert!(with_entry(b"hvc1") && with_entry(b"dvh1") && !with_entry(b"hev1"));
}

/// Only very long and very heavy videos need this.
#[test]
fn limits_are_long_and_heavy_videos() {
    let info = cut(&fixture("playback_12s.mp4")).0;
    let helps = |hours: u64, bitrate: u32| {
        let mut info = info.clone();
        info.duration = Some(std::time::Duration::from_secs(hours * 3600));
        for track in &mut info.tracks {
            if let TrackKind::Video(video) = &mut track.kind {
                video.average_bitrate = Some(bitrate);
            }
        }
        SegmentLimits::default().reached_by(&info)
    };
    assert!(!helps(2, 8_000_000));
    assert!(helps(3, 200_000), "a long course");
    assert!(helps(1, 49_000_000), "8K HDR");
}

/// Damaged files give an error, are left alone or give segments; they never panic.
#[test]
fn damage_does_not_panic() {
    let data = fixture("movie_two_audio.mp4");
    let info = cut(&data).0;
    let moov = dig(&data, &[b"moov"]).unwrap();
    let start = usize::try_from(moov.offset).unwrap() - 8;
    let end = start + moov.body.len() + 8;
    for position in start..end {
        for value in [0, 0x7F, 0xFF] {
            let mut damaged = data.clone();
            damaged[position] = value;
            let Ok(Some(plan)) = Segmented::plan(damaged.as_slice(), &info, ProbeLimits::default())
            else {
                continue;
            };
            for track in &info.tracks {
                let _ = plan.subtitles(damaged.as_slice(), track.id, 0);
                if let Ok(Some(segment)) = plan.segment(damaged.as_slice(), track.id, 0)
                    && segment.len() < 10_000_000
                {
                    let mut out = vec![0; usize::try_from(segment.len()).unwrap()];
                    let _ = segment.read_exact_at(damaged.as_slice(), &mut out, 0);
                }
            }
        }
    }
}
