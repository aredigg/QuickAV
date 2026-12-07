//! Integration tests against the committed ffmpeg-generated fixtures.
//!
//! The files are made by `scripts/fixtures/make.sh`; expected values were cross-checked with
//! `ffprobe` (codec profiles, sample rates, channel counts, durations, frame rates).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers outside #[test] functions: a panic is the test failure"
)]

use std::fs::File;
use std::path::PathBuf;
use std::time::Duration;

use quickav_core::{
    Advisory, AudioCodec, Category, DynamicRange, FrameRate, ImageFormat, MediaInfo, MediaKind,
    ResolutionClass, SubtitleFormat,
};
use quickav_media::{Probe, ProbeError, ReadAt};

/// Returns the path of a fixture file.
fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Probes a fixture, failing the test with the probe error if it cannot be read.
fn probe(name: &str) -> MediaInfo {
    Probe::default()
        .probe_path(&fixture(name))
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// Asserts that a reported artwork location really holds an image of the given format.
fn assert_artwork(name: &str, info: &MediaInfo, format: ImageFormat) {
    let artwork = info.metadata.artwork.first().expect("artwork present");
    assert_eq!(artwork.format, format);
    let file = File::open(fixture(name)).unwrap();
    let bytes = file.read_vec_at(artwork.offset, artwork.length).unwrap();
    let magic: &[u8] = match format {
        ImageFormat::Jpeg => &[0xFF, 0xD8],
        ImageFormat::Png => b"\x89PNG",
        ImageFormat::Bmp => b"BM",
    };
    assert!(
        bytes.starts_with(magic),
        "{name}: artwork bytes do not start with the image magic"
    );
}

/// H.264 High + AAC-LC movie with QuickTime chapters, movie tags and a PNG cover.
#[test]
fn movie_h264_aac() {
    let info = probe("movie_h264_aac.mp4");
    assert_eq!(info.category(), Some(Category::Movies));
    assert_eq!(info.duration, Some(Duration::from_millis(2002)));

    let video = info.video_tracks().next().unwrap();
    assert_eq!(video.codec_string().as_str(), "avc1.64000D");
    assert_eq!((video.width, video.height), (320, 180));
    assert_eq!(video.frame_rate, FrameRate::new(24_000, 1001));
    assert_eq!(video.bit_depth(), Some(8));
    assert_eq!(video.dynamic_range(), DynamicRange::Sdr);

    let audio = info.audio_tracks().next().unwrap();
    assert_eq!(audio.codec_string().as_str(), "mp4a.40.2");
    assert_eq!((audio.channels, audio.sample_rate), (Some(2), Some(48_000)));

    let titles: Vec<_> = info
        .chapters
        .iter()
        .map(|chapter| chapter.title.as_str())
        .collect();
    assert_eq!(titles, ["Opening", "Ending"]);
    assert_eq!(info.chapters[1].start, Duration::from_secs(1));
    // The chapter text track is not listed as a subtitle.
    assert_eq!(info.subtitle_tracks().count(), 0);

    let metadata = &info.metadata;
    assert_eq!(metadata.title.as_deref(), Some("Test Movie"));
    assert_eq!(metadata.kind, Some(MediaKind::Movie));
    assert_eq!(metadata.year(), Some(2024));
    assert_eq!(metadata.genre.as_deref(), Some("Drama"));
    assert_eq!(metadata.resolution_class, Some(ResolutionClass::Sd));
    assert!(
        metadata
            .long_description
            .as_deref()
            .unwrap()
            .contains("QuickAV")
    );
    assert_artwork("movie_h264_aac.mp4", &info, ImageFormat::Png);
}

/// Untagged 8K HEVC Main 10 HDR10 with E-AC-3 5.1 in English: Standalone.
#[test]
fn hdr10_8k_hevc_eac3() {
    let info = probe("hdr10_8k_hevc_eac3.mp4");
    assert_eq!(info.category(), Some(Category::Standalone));

    let video = info.video_tracks().next().unwrap();
    assert_eq!((video.width, video.height), (7680, 4320));
    assert_eq!(video.codec_string().as_str(), "hvc1.2.4.H180.B0");
    assert_eq!(video.bit_depth(), Some(10));
    assert_eq!(video.dynamic_range(), DynamicRange::Hdr10);
    let color = video.color.unwrap();
    assert_eq!((color.primaries, color.transfer, color.matrix), (9, 16, 9));
    assert_eq!(video.frame_rate, FrameRate::new(24, 1));

    let audio_track = info
        .tracks
        .iter()
        .find(|track| track.as_audio().is_some())
        .unwrap();
    assert_eq!(audio_track.language.as_ref().unwrap().as_str(), "eng");
    let audio = audio_track.as_audio().unwrap();
    assert_eq!(audio.codec, AudioCodec::Eac3 { atmos: false });
    assert_eq!(audio.channels, Some(6));
}

/// A ViDL download: Channels, whole-number episode 268, freeform tags, two subtitles.
#[test]
fn vidl_episode() {
    let info = probe("vidl_episode.m4v");
    assert_eq!(info.category(), Some(Category::Channels));
    assert_eq!(
        info.video_tracks().next().unwrap().codec_string().as_str(),
        "avc1.4D001E"
    );

    let metadata = &info.metadata;
    assert!(metadata.is_vidl());
    assert_eq!(metadata.show.as_deref(), Some("Test Channel"));
    assert_eq!(metadata.kind, Some(MediaKind::TvShow));
    assert_eq!((metadata.season, metadata.episode), (Some(1), Some(268)));
    assert_eq!(metadata.episode_id.as_deref(), Some("abc123XYZ_0"));
    assert_eq!(metadata.network.as_deref(), Some("youtube"));
    assert_eq!(metadata.grouping.as_deref(), Some("Shorts"));
    assert_eq!(metadata.keywords.as_deref(), Some("#tag"));
    assert_eq!(metadata.advisory, Some(Advisory::Explicit));
    assert_eq!(
        metadata.show_description.as_deref(),
        Some("Channel description")
    );
    assert_eq!(metadata.freeform["CHANNEL_ID"], "UC0000000000000000000000");
    assert_eq!(metadata.freeform["EPISODE_ORDER"], "channel");
    assert_eq!(metadata.freeform.len(), 5);
    assert_artwork("vidl_episode.m4v", &info, ImageFormat::Jpeg);

    let subtitles: Vec<_> = info
        .tracks
        .iter()
        .filter(|track| track.as_subtitle().is_some())
        .map(|track| {
            let language = track.language.as_ref().map(|l| l.as_str().to_owned());
            (
                language,
                track.title.clone(),
                track.as_subtitle().unwrap().format,
            )
        })
        .collect();
    assert_eq!(
        subtitles,
        [
            (
                Some("eng".to_owned()),
                Some("English".to_owned()),
                SubtitleFormat::Tx3g
            ),
            (
                Some("nob".to_owned()),
                Some("Norsk".to_owned()),
                SubtitleFormat::Tx3g
            ),
        ]
    );
    assert_eq!(info.chapters.len(), 2);
}

/// A TV episode with a season: Shows, HEVC Main 8-bit.
#[test]
fn show_episode_hevc() {
    let info = probe("show_episode_hevc.mp4");
    assert_eq!(info.category(), Some(Category::Shows));
    let video = info.video_tracks().next().unwrap();
    assert_eq!(video.codec_string().as_str(), "hvc1.1.6.L63.B0");
    assert_eq!(video.frame_rate, FrameRate::new(25, 1));
    let metadata = &info.metadata;
    assert_eq!(metadata.show.as_deref(), Some("Test Show"));
    assert_eq!((metadata.season, metadata.episode), (Some(2), Some(5)));
}

/// ALAC 24-bit music with album tags, ID3 genre and cover.
#[test]
fn music_alac() {
    let info = probe("music_alac.m4a");
    assert_eq!(info.category(), Some(Category::Music));
    assert_eq!(info.duration, Some(Duration::from_millis(500)));
    let audio = info.audio_tracks().next().unwrap();
    assert_eq!(audio.codec, AudioCodec::Alac);
    assert_eq!(
        (audio.channels, audio.sample_rate, audio.bit_depth),
        (Some(2), Some(48_000), Some(24))
    );

    let metadata = &info.metadata;
    assert_eq!(metadata.album.as_deref(), Some("Test Album"));
    assert_eq!(metadata.album_artist.as_deref(), Some("Test Artist"));
    let track = metadata.track_number.unwrap();
    assert_eq!((track.number, track.total), (3, Some(12)));
    let disc = metadata.disc_number.unwrap();
    assert_eq!((disc.number, disc.total), (1, Some(2)));
    assert_eq!(metadata.genre.as_deref(), Some("Rock"));
    assert_eq!(metadata.year(), Some(1999));
    assert_artwork("music_alac.m4a", &info, ImageFormat::Png);
}

/// Untagged audio-only files are Music, with each codec identified exactly.
/// Two audio languages and a subtitle track: what players need for audio and subtitle
/// switching. Both audio tracks share an alternate group, so players offer them as
/// alternatives; the English one is the default.
#[test]
fn movie_two_audio() {
    let info = probe("movie_two_audio.mp4");
    assert_eq!(info.metadata.title.as_deref(), Some("Two Languages"));
    let audio: Vec<_> = info
        .tracks
        .iter()
        .filter_map(|track| {
            track.as_audio().map(|audio| {
                (
                    track.language.as_ref().map(|l| l.as_str().to_owned()),
                    track.title.clone(),
                    audio.codec,
                    track.alternate_group,
                )
            })
        })
        .collect();
    assert_eq!(audio.len(), 2);
    assert_eq!(audio[0].0.as_deref(), Some("eng"));
    assert_eq!(audio[0].1.as_deref(), Some("English"));
    assert_eq!(audio[1].0.as_deref(), Some("nob"));
    assert_eq!(audio[1].1.as_deref(), Some("Norsk"));
    assert!(
        audio
            .iter()
            .all(|a| a.2 == AudioCodec::Aac { object_type: 2 })
    );
    assert_ne!(audio[0].3, 0, "audio tracks are alternatives");
    assert_eq!(audio[0].3, audio[1].3);

    let subtitles: Vec<_> = info
        .tracks
        .iter()
        .filter(|track| track.as_subtitle().is_some())
        .map(|track| track.language.as_ref().map(|l| l.as_str().to_owned()))
        .collect();
    assert_eq!(subtitles, [Some("eng".to_owned())]);
}

/// AV1 video (made with SVT-AV1 on the Alpine VM) with AAC: an untagged standalone clip.
#[test]
fn av1_aac() {
    let info = probe("av1_aac.mp4");
    assert_eq!(info.metadata.title.as_deref(), Some("AV1 Clip"));
    assert_eq!(info.category(), Some(Category::Standalone));
    let video = info.video_tracks().next().unwrap();
    assert!(
        video.codec_string().as_str().starts_with("av01.0."),
        "{}",
        video.codec_string().as_str()
    );
    assert_eq!((video.width, video.height), (320, 180));
    assert_eq!(video.frame_rate, FrameRate::new(24, 1));
    let audio = info.audio_tracks().next().unwrap();
    assert_eq!(audio.codec_string().as_str(), "mp4a.40.2");
}

#[test]
fn audio_only_codecs() {
    let cases = [
        ("audio_he_aac.m4a", "mp4a.40.5", Some(2), Some(48_000)),
        ("audio_flac.mp4", "fLaC", Some(2), Some(44_100)),
        ("audio_opus.mp4", "Opus", Some(2), Some(48_000)),
        ("audio_ac3.mp4", "ac-3", Some(6), Some(48_000)),
    ];
    for (name, codec, channels, sample_rate) in cases {
        let info = probe(name);
        assert_eq!(info.category(), Some(Category::Music), "{name}");
        let audio = info.audio_tracks().next().unwrap();
        assert_eq!(audio.codec_string().as_str(), codec, "{name}");
        assert_eq!(
            (audio.channels, audio.sample_rate),
            (channels, sample_rate),
            "{name}"
        );
    }
}

/// A fragmented file gets its duration and frame rate from the fragments (matches ffprobe).
#[test]
fn fragmented() {
    let info = probe("fragmented.mp4");
    assert!(info.fragmented);
    assert_eq!(info.duration, Some(Duration::from_nanos(2_021_354_166)));
    let video = info.video_tracks().next().unwrap();
    assert_eq!(video.frame_rate, FrameRate::new(30, 1));
}

/// A text file is rejected as not being MP4.
#[test]
fn not_mp4() {
    let result = Probe::default().probe_path(&fixture("not_mp4.txt"));
    assert!(matches!(result, Err(ProbeError::NotMp4)));
}

/// A missing file reports the I/O error.
#[test]
fn missing_file() {
    let result = Probe::default().probe_path(&fixture("does-not-exist.mp4"));
    assert!(matches!(result, Err(ProbeError::Io(_))));
}
