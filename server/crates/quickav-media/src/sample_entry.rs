//! Sample entries (`stsd` children): which codec a track uses and its parameters.

use quickav_core::{
    AudioCodec, AudioTrack, FourCc, SubtitleFormat, SubtitleTrack, TrackKind, VideoCodec,
    VideoTrack,
};

use crate::atom::{Atom, find};
use crate::codec_config::{
    parse_alac, parse_av1c, parse_avcc, parse_btrt, parse_clli, parse_colr, parse_dac3, parse_dec3,
    parse_dfla, parse_dops, parse_dovi, parse_esds, parse_hvcc, parse_mdcv, parse_pasp,
};
use crate::error::Result;

/// Size of the fixed fields of a visual sample entry before its child boxes.
pub(crate) const VISUAL_ENTRY_LEN: usize = 78;
/// Size of the fixed fields of a version-0 audio sample entry before its child boxes.
pub(crate) const AUDIO_ENTRY_LEN: usize = 28;

/// The media type of a track, from its `hdlr` handler type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Handler {
    /// `vide`: video.
    Video,
    /// `soun`: audio.
    Audio,
    /// `sbtl`, `subt`, `text`, `clcp`: subtitles, captions, or QuickTime text (which may
    /// turn out to be a chapter track).
    Text,
    /// Anything else (timecode, hint, metadata).
    Other,
}

impl Handler {
    /// Maps a handler type code to its media type.
    pub(crate) const fn from_code(code: FourCc) -> Self {
        match &code.0 {
            b"vide" => Self::Video,
            b"soun" => Self::Audio,
            b"sbtl" | b"subt" | b"text" | b"clcp" => Self::Text,
            _ => Self::Other,
        }
    }
}

/// Decodes the first sample entry of a track for the given handler.
///
/// Returns `None` for handlers QuickAV does not list. Broken optional child boxes are
/// ignored; a broken codec configuration degrades the codec to "other".
///
/// # Errors
///
/// Fails when the fixed fields of the entry itself are truncated.
pub(crate) fn parse_entry(entry: &Atom<'_>, handler: Handler) -> Result<Option<TrackKind>> {
    Ok(match handler {
        Handler::Video => Some(TrackKind::Video(parse_visual(entry)?)),
        Handler::Audio => Some(TrackKind::Audio(parse_audio(entry)?)),
        Handler::Text => Some(TrackKind::Subtitle(parse_text(entry)?)),
        Handler::Other => None,
    })
}

/// Decodes a visual sample entry and its configuration children.
fn parse_visual(entry: &Atom<'_>) -> Result<VideoTrack> {
    let mut reader = entry.reader("visual sample entry");
    reader.skip(24)?;
    let width = u32::from(reader.u16()?);
    let height = u32::from(reader.u16()?);
    reader.skip(VISUAL_ENTRY_LEN - 28)?;

    let mut track = VideoTrack {
        entry: entry.kind,
        codec: VideoCodec::Other(entry.kind),
        dolby_vision: None,
        width,
        height,
        pixel_aspect: None,
        frame_rate: None,
        color: None,
        mastering_display: None,
        content_light: None,
        average_bitrate: None,
    };
    for child in entry.children_after(VISUAL_ENTRY_LEN).map_while(Result::ok) {
        let body = child.body;
        match &child.kind.0 {
            b"avcC" => {
                if let Ok(config) = parse_avcc(body) {
                    track.codec = VideoCodec::Avc(config);
                }
            }
            b"hvcC" => {
                if let Ok(config) = parse_hvcc(body) {
                    track.codec = VideoCodec::Hevc(config);
                }
            }
            b"av1C" => {
                if let Ok(config) = parse_av1c(body) {
                    track.codec = VideoCodec::Av1(config);
                }
            }
            b"dvcC" | b"dvvC" | b"dvwC" => track.dolby_vision = parse_dovi(body).ok(),
            b"colr" => {
                // Several colr boxes may exist (nclx plus an ICC profile); keep the first nclx.
                if track.color.is_none() {
                    track.color = parse_colr(body).ok().flatten();
                }
            }
            b"mdcv" => track.mastering_display = parse_mdcv(body).ok(),
            b"clli" => track.content_light = parse_clli(body).ok(),
            b"pasp" => track.pixel_aspect = parse_pasp(body).ok().flatten(),
            b"btrt" => track.average_bitrate = parse_btrt(body).ok().flatten(),
            _ => {}
        }
    }
    Ok(track)
}

/// Decodes an audio sample entry (ISO version 0, or QuickTime sound description version 1
/// or 2) and its configuration children.
fn parse_audio(entry: &Atom<'_>) -> Result<AudioTrack> {
    let mut reader = entry.reader("audio sample entry");
    reader.skip(8)?;
    let version = reader.u16()?;
    reader.skip(6)?; // revision, vendor
    let mut channels = Some(reader.u16()?).filter(|&count| count > 0);
    let sample_size = reader.u16()?;
    reader.skip(4)?; // compression ID, packet size
    let mut sample_rate = Some(reader.u32()? >> 16).filter(|&rate| rate > 0);
    let children_at = match version {
        1 => AUDIO_ENTRY_LEN + 16,
        2 => {
            // QuickTime v2: the real rate (f64) and channel count follow.
            reader.skip(4)?; // sizeOfStructOnly
            let rate = f64::from_bits(reader.u64()?);
            if rate.is_finite() && rate >= 1.0 && rate <= f64::from(u32::MAX) {
                // Checked to be in range just above.
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "range checked"
                )]
                let rate = rate as u32;
                sample_rate = Some(rate);
            }
            channels = u16::try_from(reader.u32()?).ok().filter(|&count| count > 0);
            AUDIO_ENTRY_LEN + 36
        }
        _ => AUDIO_ENTRY_LEN,
    };

    let mut track = AudioTrack {
        entry: entry.kind,
        codec: AudioCodec::Other(entry.kind),
        channels,
        sample_rate,
        bit_depth: None,
        average_bitrate: None,
    };
    track.codec = match &entry.kind.0 {
        b"ac-3" => AudioCodec::Ac3,
        b"ec-3" => AudioCodec::Eac3 { atmos: false },
        b"ac-4" => AudioCodec::Ac4,
        b"alac" => AudioCodec::Alac,
        b"fLaC" => AudioCodec::Flac,
        b"Opus" => AudioCodec::Opus,
        b".mp3" => AudioCodec::Mp3 {
            object_type_indication: 0x6B,
        },
        _ => track.codec,
    };

    let children = entry.children_after(children_at);
    // QuickTime may wrap the codec configuration in a `wave` box.
    let wave = find(children.clone(), *b"wave");
    let nested = wave.map(|wave| wave.children());
    for child in children
        .chain(nested.into_iter().flatten())
        .map_while(Result::ok)
    {
        let body = child.body;
        match &child.kind.0 {
            b"esds" => {
                if let Ok(info) = parse_esds(body) {
                    track.codec = info.codec;
                    track.channels = info.channels.or(track.channels);
                    track.sample_rate = info.sample_rate.or(track.sample_rate);
                    track.average_bitrate = info.average_bitrate.or(track.average_bitrate);
                }
            }
            b"dac3" => track.channels = parse_dac3(body).ok().or(track.channels),
            b"dec3" => {
                if let Ok(info) = parse_dec3(body) {
                    track.codec = AudioCodec::Eac3 { atmos: info.atmos };
                    track.channels = Some(info.channels).filter(|&n| n > 0).or(track.channels);
                }
            }
            b"dOps" => track.channels = parse_dops(body).ok().or(track.channels),
            b"dfLa" | b"alac" => {
                let info = if child.kind.0 == *b"dfLa" {
                    parse_dfla(body)
                } else {
                    parse_alac(body)
                };
                if let Ok(info) = info {
                    track.sample_rate = Some(info.sample_rate);
                    track.channels = Some(info.channels);
                    track.bit_depth = Some(info.bit_depth);
                }
            }
            b"btrt" => {
                track.average_bitrate = parse_btrt(body).ok().flatten().or(track.average_bitrate);
            }
            _ => {}
        }
    }
    if track.bit_depth.is_none() && matches!(track.codec, AudioCodec::Alac | AudioCodec::Flac) {
        track.bit_depth = u8::try_from(sample_size).ok().filter(|&depth| depth > 0);
    }
    Ok(track)
}

/// `tx3g` display flag: every sample of the track is forced.
const TX3G_ALL_SAMPLES_FORCED: u32 = 0x8000_0000;

/// Decodes a text/subtitle sample entry.
fn parse_text(entry: &Atom<'_>) -> Result<SubtitleTrack> {
    let format = match &entry.kind.0 {
        b"tx3g" => SubtitleFormat::Tx3g,
        b"wvtt" => SubtitleFormat::WebVtt,
        b"stpp" => SubtitleFormat::Ttml,
        _ => SubtitleFormat::Other(entry.kind),
    };
    let mut forced = false;
    if format == SubtitleFormat::Tx3g {
        let mut reader = entry.reader("tx3g sample entry");
        reader.skip(8)?;
        forced = reader.u32()? & TX3G_ALL_SAMPLES_FORCED != 0;
    }
    Ok(SubtitleTrack {
        entry: entry.kind,
        format,
        forced,
    })
}

/// Unit tests with synthetic sample entries.
#[cfg(test)]
mod tests {
    use super::{Handler, parse_entry};
    use crate::atom::Atom;
    use crate::testutil::{be16, be32, bx, cat, full};
    use quickav_core::{AudioCodec, DynamicRange, FourCc, SubtitleFormat, TrackKind, VideoCodec};

    /// Builds the fixed part of a visual sample entry with the given size.
    fn visual_fields(width: u16, height: u16) -> Vec<u8> {
        let mut fields = vec![0; 24];
        fields.extend(be16(width));
        fields.extend(be16(height));
        fields.extend(vec![0; 78 - 28]);
        fields
    }

    /// Builds the fixed part of a version-0 audio sample entry.
    fn audio_fields(channels: u16, sample_size: u16, rate: u32) -> Vec<u8> {
        let mut fields = vec![0; 16];
        fields.extend(be16(channels));
        fields.extend(be16(sample_size));
        fields.extend(vec![0; 4]);
        fields.extend(be32(rate << 16));
        fields
    }

    /// Wraps an entry body in an atom of the given type.
    fn atom(kind: [u8; 4], body: &[u8]) -> Atom<'_> {
        Atom {
            kind: FourCc::new(kind),
            body,
            offset: 0,
        }
    }

    /// An 8K HEVC entry with Dolby Vision and PQ colour yields all fields.
    #[test]
    fn hevc_dolby_vision_entry() {
        let mut hvcc = vec![1, 0x02];
        hvcc.extend(be32(0x2000_0000));
        hvcc.extend([0xB0, 0, 0, 0, 0, 0, 183, 0xF0, 0, 0xFC, 0xFD, 0xFA, 0xFA]);
        let dovi_packed: u16 = (8 << 9) | (9 << 3) | 0b101;
        let mut dvcc = vec![1, 0];
        dvcc.extend(be16(dovi_packed));
        dvcc.push(1 << 4);
        let body = cat(&[
            visual_fields(7680, 4320),
            bx(*b"hvcC", &hvcc),
            bx(*b"dvcC", &dvcc),
            bx(
                *b"colr",
                &cat(&[b"nclx".to_vec(), be16(9), be16(16), be16(9), vec![0]]),
            ),
            bx(*b"pasp", &cat(&[be32(1), be32(1)])),
        ]);
        let Some(TrackKind::Video(video)) =
            parse_entry(&atom(*b"hvc1", &body), Handler::Video).unwrap()
        else {
            panic!("expected a video track")
        };
        assert_eq!((video.width, video.height), (7680, 4320));
        assert!(matches!(video.codec, VideoCodec::Hevc(_)));
        assert_eq!(video.codec_string().as_str(), "hvc1.2.4.L183.B0");
        assert_eq!(
            video.dolby_vision_codec_string().unwrap().as_str(),
            "dvh1.08.09"
        );
        assert_eq!(video.dynamic_range(), DynamicRange::Hdr10);
        assert_eq!(video.pixel_aspect, None);
    }

    /// A video entry without a usable configuration keeps its entry code as "other".
    #[test]
    fn unknown_video_entry() {
        let body = visual_fields(640, 480);
        let Some(TrackKind::Video(video)) =
            parse_entry(&atom(*b"mp4v", &body), Handler::Video).unwrap()
        else {
            panic!("expected a video track")
        };
        assert_eq!(video.codec_string().as_str(), "mp4v");
        assert!(parse_entry(&atom(*b"avc1", &[0; 10]), Handler::Video).is_err());
    }

    /// E-AC-3 with Atmos via `dec3`.
    #[test]
    fn eac3_atmos_entry() {
        let body = cat(&[
            audio_fields(2, 16, 48_000),
            bx(*b"dec3", &[0, 0, 0x20, 0x0F, 0, 0x01, 0x10]),
        ]);
        let Some(TrackKind::Audio(audio)) =
            parse_entry(&atom(*b"ec-3", &body), Handler::Audio).unwrap()
        else {
            panic!("expected an audio track")
        };
        assert_eq!(audio.codec, AudioCodec::Eac3 { atmos: true });
        assert_eq!((audio.channels, audio.sample_rate), (Some(6), Some(48_000)));
    }

    /// AAC inside a QuickTime `wave` box is still found.
    #[test]
    fn aac_in_wave_entry() {
        let mut es = vec![
            0, 1, 0, 0x04, 17, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        es.extend([0x05, 2, 0x11, 0x90]);
        let mut esds_body = vec![0, 0, 0, 0, 0x03, u8::try_from(es.len()).unwrap()];
        esds_body.extend(es);
        let mut fields = audio_fields(2, 16, 44_100);
        fields[8..10].copy_from_slice(&be16(1)); // QuickTime sound description version 1
        let body = cat(&[fields, vec![0; 16], bx(*b"wave", &bx(*b"esds", &esds_body))]);
        let Some(TrackKind::Audio(audio)) =
            parse_entry(&atom(*b"mp4a", &body), Handler::Audio).unwrap()
        else {
            panic!("expected an audio track")
        };
        assert_eq!(audio.codec_string().as_str(), "mp4a.40.2");
        assert_eq!(audio.sample_rate, Some(48_000));
    }

    /// ALAC takes its parameters from the nested configuration box.
    #[test]
    fn alac_entry() {
        let mut config = vec![0, 0, 0x10, 0, 0, 24, 40, 10, 14, 6, 0, 255];
        config.extend(vec![0; 8]);
        config.extend(be32(48_000));
        let body = cat(&[audio_fields(2, 16, 48_000), full(*b"alac", 0, 0, &config)]);
        let Some(TrackKind::Audio(audio)) =
            parse_entry(&atom(*b"alac", &body), Handler::Audio).unwrap()
        else {
            panic!("expected an audio track")
        };
        assert_eq!(audio.codec, AudioCodec::Alac);
        assert_eq!((audio.channels, audio.bit_depth), (Some(6), Some(24)));
    }

    /// `tx3g` reads the forced flag; other text entries map by code.
    #[test]
    fn text_entries() {
        let mut body = vec![0; 8];
        body.extend(be32(0x8000_0000));
        body.extend(vec![0; 26]);
        let Some(TrackKind::Subtitle(subtitle)) =
            parse_entry(&atom(*b"tx3g", &body), Handler::Text).unwrap()
        else {
            panic!("expected a subtitle track")
        };
        assert!(subtitle.forced);
        assert_eq!(subtitle.format, SubtitleFormat::Tx3g);

        let Some(TrackKind::Subtitle(vtt)) =
            parse_entry(&atom(*b"wvtt", &[0; 8]), Handler::Text).unwrap()
        else {
            panic!("expected a subtitle track")
        };
        assert_eq!(vtt.format, SubtitleFormat::WebVtt);
        assert!(
            parse_entry(&atom(*b"tmcd", &[0; 8]), Handler::Other)
                .unwrap()
                .is_none()
        );
    }
}
