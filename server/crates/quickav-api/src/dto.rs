//! The JSON shapes of the API (documented in `protocol/openapi.yaml`). Field names are
//! camelCase; times are seconds (fractional for positions and durations).

use std::collections::BTreeMap;

use quickav_core::tags::{self, AudioTags, HdrKind, Shape, Special, VideoTags};
use quickav_core::{
    Advisory, AudioCodec, ClientCapabilities, DynamicRange, Job, MediaInfo, Playability, TrackKind,
};
use quickav_library::{Album, Change, Group, ItemState, ItemSummary, LibraryItem, Profile};
use serde::{Deserialize, Serialize};

use crate::session::ClientInfo;

/// `GET /api/v1/server`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    /// The configured server name.
    pub name: String,
    /// A stable identifier of this server installation.
    pub id: String,
    /// The server version.
    pub version: String,
    /// The API version (the `v1` in the paths).
    pub api_version: u32,
    /// The library's update ID; it grows with every change.
    pub update_id: u64,
    /// Whether a PIN protects some media (`POST /unlock` shows it).
    pub pin_required: bool,
    /// Whether this request carried a valid unlock token.
    pub unlocked: bool,
}

/// `POST /api/v1/unlock` request body.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinEntry {
    /// The PIN.
    pub pin: String,
}

/// `POST /api/v1/unlock` response body.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unlocked {
    /// The token to send as `X-QuickAV-Unlock`.
    pub token: String,
    /// Seconds until the token expires (then the PIN is needed again).
    pub expires_in_seconds: u64,
}

/// `GET /api/v1/codecs`.
#[derive(Clone, Debug, Serialize)]
pub struct CodecList {
    /// Every codec string a client should check with its platform.
    pub codecs: Vec<String>,
}

/// `POST /api/v1/sessions` request body.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionRequest {
    /// Who is registering.
    #[serde(default)]
    pub client: ClientInfo,
    /// What the client can play.
    pub capabilities: ClientCapabilities,
}

/// `POST /api/v1/sessions` response body.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCreated {
    /// The token to send as `X-QuickAV-Session`.
    pub session: String,
    /// Seconds without requests after which the session is forgotten.
    pub idle_expiry_seconds: u64,
    /// From where on this device gets videos in segments.
    pub segments_from: SegmentsFrom,
}

/// From which length or bitrate on a device gets videos in segments.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct SegmentsFrom {
    /// Length in seconds.
    pub seconds: u64,
    /// Bits per second of the picture.
    pub bitrate: u64,
}

/// `POST /api/v1/items/{id}/playback` request body: how the item played.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlaybackReport {
    /// Seconds played.
    pub seconds: u32,
    /// How often it stopped to wait for data.
    pub stalls: u32,
    /// Whether it was played in segments.
    pub segments: bool,
}

/// A category with its item count.
#[derive(Clone, Debug, Serialize)]
pub struct CategoryEntry {
    /// The identifier used in paths (`movies`, `shows`, …).
    pub id: String,
    /// The display name.
    pub title: String,
    /// Number of visible items.
    pub count: u32,
}

/// A profile's state for an item.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateEntry {
    /// Resume position in seconds.
    pub position_seconds: f64,
    /// Watched to the end.
    pub watched: bool,
    /// Favourite.
    pub favorite: bool,
    /// Last change, seconds since the Unix epoch (0: never).
    pub updated_at: i64,
}

impl From<ItemState> for StateEntry {
    /// Converts the library state.
    fn from(state: ItemState) -> Self {
        Self {
            position_seconds: state.position.as_secs_f64(),
            watched: state.watched,
            favorite: state.favorite,
            updated_at: state.updated_at,
        }
    }
}

/// `PUT …/state` request body; absent fields are left unchanged.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StateChange {
    /// New resume position in seconds.
    pub position_seconds: Option<f64>,
    /// New watched flag.
    pub watched: Option<bool>,
    /// New favourite flag.
    pub favorite: Option<bool>,
}

/// `POST …/profiles/{id}/state` request body: the items to mark, and how.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchedChange {
    /// The item IDs.
    pub items: Vec<i64>,
    /// Watched (`true`) or unwatched (`false`).
    pub watched: bool,
}

/// An item in a list.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemEntry {
    /// The stable item ID.
    pub id: i64,
    /// Category identifier.
    pub category: String,
    /// Display title.
    pub title: String,
    /// Release year.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    /// Duration in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    /// Show or channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<String>,
    /// Season number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season: Option<u32>,
    /// Episode number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode: Option<u32>,
    /// Grouping (channels).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grouping: Option<String>,
    /// Track artist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// Album artist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<String>,
    /// Album.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Disc number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc: Option<u32>,
    /// Track number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<u32>,
    /// When added, seconds since the Unix epoch.
    pub added_at: i64,
    /// Hidden as a duplicate (only shown in the duplicates list).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// The genre, when tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// Whether the item is tagged explicit (left out when not).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
    /// The work (`©wrk`), when tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<String>,
    /// The movement name (`©mvn`), when tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement: Option<String>,
    /// The movement number (`©mvi`), when tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement_number: Option<u32>,
    /// The number of movements (`©mvc`), when tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement_count: Option<u32>,
    /// Show the work and movement instead of the title (`shwm`; left out when not).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub show_movement: bool,
    /// The composer (`©wrt`), when tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    /// Whether the session's client can play it (only with a session).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playable: Option<bool>,
    /// The requested profile's state (only with `?profile=`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<StateEntry>,
}

impl From<&ItemSummary> for ItemEntry {
    /// Converts a library summary (without playability or state).
    fn from(item: &ItemSummary) -> Self {
        Self {
            id: item.id.0,
            category: item.category.id().to_owned(),
            title: item.title.clone(),
            year: item.year,
            duration_seconds: item.duration.map(|d| d.as_secs_f64()),
            show: item.show.clone(),
            season: item.season,
            episode: item.episode,
            grouping: item.grouping.clone(),
            artist: item.artist.clone(),
            album_artist: item.album_artist.clone(),
            album: item.album.clone(),
            disc: item.disc,
            track: item.track,
            added_at: item.added_at,
            hidden: item.hidden,
            genre: item.genre.clone(),
            explicit: item.explicit,
            work: item.work.clone(),
            movement: item.movement.clone(),
            movement_number: item.movement_number,
            movement_count: item.movement_count,
            show_movement: item.show_movement,
            composer: item.composer.clone(),
            playable: None,
            state: None,
        }
    }
}

/// What a category can be filtered by (`GET /categories/{id}/filters`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterChoicesEntry {
    /// The genres, alphabetically.
    pub genres: Vec<String>,
    /// The decades by their first year, oldest first.
    pub decades: Vec<u16>,
    /// The people credited, alphabetically.
    pub people: Vec<String>,
    /// Whether any item is 4K or larger.
    pub uhd: bool,
    /// Whether any item is HDR (HDR10, HLG or Dolby Vision).
    pub hdr: bool,
}

impl From<quickav_library::FilterChoices> for FilterChoicesEntry {
    /// Converts the library's choices.
    fn from(choices: quickav_library::FilterChoices) -> Self {
        Self {
            genres: choices.genres,
            decades: choices.decades,
            people: choices.people,
            uhd: choices.uhd,
            hdr: choices.hdr,
        }
    }
}

/// A group (show, season, channel, grouping, artist).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupEntry {
    /// The key to use in follow-up paths.
    pub key: String,
    /// Display title.
    pub title: String,
    /// Number of items.
    pub count: u32,
    /// Newest year.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    /// An item whose artwork represents the group.
    pub representative: i64,
    /// The genre (shows and channels), when tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
}

impl From<&Group> for GroupEntry {
    /// Converts a library group.
    fn from(group: &Group) -> Self {
        Self {
            key: group.key.clone(),
            title: group.title.clone(),
            count: group.count,
            year: group.year,
            representative: group.representative.0,
            genre: group.genre.clone(),
        }
    }
}

/// An album.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumEntry {
    /// Album artist.
    pub artist: String,
    /// Album title.
    pub title: String,
    /// Number of tracks.
    pub tracks: u32,
    /// Newest year.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    /// A track whose artwork represents the album.
    pub representative: i64,
    /// Whether any track is explicit.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
    /// The total length in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    /// Genre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
}

impl From<&Album> for AlbumEntry {
    /// Converts a library album.
    fn from(album: &Album) -> Self {
        Self {
            artist: album.artist.clone(),
            title: album.title.clone(),
            tracks: album.tracks,
            year: album.year,
            representative: album.representative.0,
            explicit: album.explicit,
            duration_seconds: album.duration.map(|d| d.as_secs_f64()),
            genre: album.genre.clone(),
        }
    }
}

/// A profile.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileEntry {
    /// The profile ID.
    pub id: i64,
    /// The name.
    pub name: String,
    /// The profile's picture: one emoji.
    pub emoji: String,
    /// Creation time, seconds since the Unix epoch.
    pub created_at: i64,
}

impl From<&Profile> for ProfileEntry {
    /// Converts a library profile.
    fn from(profile: &Profile) -> Self {
        Self {
            id: profile.id.0,
            name: profile.name.clone(),
            emoji: profile.emoji.clone(),
            created_at: profile.created_at,
        }
    }
}

/// Body of `POST /api/v1/profiles`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewProfile {
    /// The name.
    pub name: String,
    /// The emoji; a random one when absent.
    pub emoji: Option<String>,
}

/// Body of `PATCH /api/v1/profiles/{id}`: the name, the emoji, or both.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileChange {
    /// A new name.
    pub name: Option<String>,
    /// A new emoji.
    pub emoji: Option<String>,
}

/// Body of `PUT /api/v1/items/{id}/hidden`.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HiddenChange {
    /// Hide (true) or show (false).
    pub hidden: bool,
}

/// One track of an item.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackEntry {
    /// Track ID.
    pub id: u32,
    /// `video`, `audio` or `subtitle`.
    pub kind: &'static str,
    /// RFC 6381 codec string.
    pub codec: String,
    /// Dolby Vision codec string, for Dolby Vision video.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dolby_vision_codec: Option<String>,
    /// Language tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Track name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Enabled by default.
    pub enabled: bool,
    /// Alternate group (alternatives share a non-zero group).
    pub alternate_group: u16,
    /// Video width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Video height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Frames per second.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<f64>,
    /// Bit depth (video luma or lossless audio).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<u8>,
    /// `sdr`, `hdr10` or `hlg` (video).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamic_range: Option<&'static str>,
    /// Audio channels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<u16>,
    /// Audio sample rate in Hz.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// Dolby Atmos (E-AC-3 JOC).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub atmos: bool,
    /// Forced subtitles.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub forced: bool,
    /// Average bitrate in bits per second.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<u32>,
    /// The values of the stream's tags (Design.md §5.5.3).
    pub tags: TrackTags,
}

/// The values behind a stream's tags, worked out by the server's fixed rules (decision
/// Q-API-9, Design.md §5.5.3). A tag the file does not support is left out. The apps map
/// the codes to their texts.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackTags {
    /// AR (video): `vertical`, `square`, `widescreen`, `cinema` or `wideCinema`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    /// Res (video): `8K`, `6K`, `5K`, `4K`, `2K`, `HD` or `SD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<&'static str>,
    /// FR (video): whole frames per second.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<u32>,
    /// HDR (video): `hdr10`, `hlg` or `dolbyVision`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr: Option<HdrKind>,
    /// Lang (audio, subtitles): the language code (`en`, `eng`), spelled out by the app.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// The country of the language (`US`), shown as a flag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// Ch (audio): the number of channels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<u16>,
    /// SR (audio): kHz as shown (`44.1`, `48`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<String>,
    /// BIT (audio): bits per sample (12, 16, 20, 24 or 32).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<u8>,
    /// Spec (audio): `dolbyAtmos`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special: Option<Special>,
    /// Codec: `AVC`, `HEVC`, `AV1`, `AAC`, `ALAC`, `AC3` or `EAC3`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<&'static str>,
}

/// The item's own tags on the video line (Design.md §5.5.3): grp and Rt.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemTags {
    /// grp: the grouping tag (`©grp`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grouping: Option<String>,
    /// Rt: the content rating (`PG-13`) when the file gives one, otherwise `Explicit` when
    /// the item is explicit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<String>,
}

/// A person in the cast and crew (`iTunMOVI`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonEntry {
    /// `cast`, `director`, `codirector`, `producer` or `screenwriter`.
    pub job: Job,
    /// The name.
    pub name: String,
    /// The character played, when given; the app shows it as the role, otherwise the job.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
}

/// A music credit (`involvedpeople`, `performer`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditEntry {
    /// The role or instrument, when given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The name.
    pub name: String,
}

/// A chapter.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterEntry {
    /// Start in seconds.
    pub start_seconds: f64,
    /// Title.
    pub title: String,
}

/// Descriptive metadata of an item.
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MetadataEntry {
    /// Short description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Long description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_description: Option<String>,
    /// Show or channel description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_description: Option<String>,
    /// Genre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// Release date as tagged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// Network (ViDL: extractor).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    /// Episode ID (ViDL: video ID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_id: Option<String>,
    /// Keywords.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    /// `explicit` or `clean`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advisory: Option<&'static str>,
    /// Composer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    /// Copyright.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    /// Freeform tags (e.g. ViDL's `VIDEO_URL`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
    /// Content rating (`iTunEXTC`), such as `PG-13`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<String>,
    /// Work (`©wrk`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<String>,
    /// Movement name (`©mvn`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement: Option<String>,
    /// Movement number (`©mvi`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement_number: Option<u32>,
    /// Number of movements (`©mvc`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement_count: Option<u32>,
    /// Show work and movement instead of the title (`shwm`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub show_movement: bool,
    /// Cast and crew, in the tag's order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<PersonEntry>,
    /// Music credits, in the tags' order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub credits: Vec<CreditEntry>,
}

/// An embedded cover image.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkEntry {
    /// Index for `GET …/artwork?index=`.
    pub index: usize,
    /// The image type.
    pub mime_type: &'static str,
}

/// `GET /api/v1/items/{id}`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDetail {
    /// The list fields.
    #[serde(flatten)]
    pub item: ItemEntry,
    /// File size in bytes.
    pub size: u64,
    /// Tracks.
    pub tracks: Vec<TrackEntry>,
    /// Chapters.
    pub chapters: Vec<ChapterEntry>,
    /// Descriptive metadata.
    pub metadata: MetadataEntry,
    /// Cover images.
    pub artwork: Vec<ArtworkEntry>,
    /// The item's own tags (grp, Rt).
    pub tags: ItemTags,
    /// Per-track playability for the session's client (only with a session).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playability: Option<Playability>,
    /// Play it in segments (`hls/main.m3u8`) instead of from the file (left out when not).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hls: bool,
    /// It can be played in segments, should the file not play smoothly (left out when not).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hls_possible: bool,
}

/// Builds the track list of an item.
fn tracks(info: &MediaInfo) -> Vec<TrackEntry> {
    info.tracks
        .iter()
        .map(|track| {
            let mut entry = TrackEntry {
                id: track.id,
                kind: "video",
                codec: track.codec_string().as_str().to_owned(),
                dolby_vision_codec: None,
                language: track.language.as_ref().map(|l| l.as_str().to_owned()),
                title: track.title.clone(),
                enabled: track.enabled,
                alternate_group: track.alternate_group,
                width: None,
                height: None,
                frame_rate: None,
                bit_depth: None,
                dynamic_range: None,
                channels: None,
                sample_rate: None,
                atmos: false,
                forced: false,
                bitrate: None,
                tags: TrackTags::default(),
            };
            if let Some(language) = &track.language {
                let (code, country) = tags::language_and_country(language);
                entry.tags.language = Some(code);
                entry.tags.country = country;
            }
            match &track.kind {
                TrackKind::Video(video) => {
                    entry.dolby_vision_codec = video
                        .dolby_vision_codec_string()
                        .map(|c| c.as_str().to_owned());
                    entry.width = Some(video.width);
                    entry.height = Some(video.height);
                    entry.frame_rate = video.frame_rate.map(quickav_core::FrameRate::fps);
                    entry.bit_depth = video.bit_depth();
                    entry.dynamic_range = Some(match video.dynamic_range() {
                        DynamicRange::Sdr => "sdr",
                        DynamicRange::Hdr10 => "hdr10",
                        DynamicRange::Hlg => "hlg",
                    });
                    entry.bitrate = video.average_bitrate;
                    let found = VideoTags::of(video);
                    // Video lines carry no language tag.
                    entry.tags = TrackTags {
                        shape: found.shape,
                        resolution: found.resolution,
                        frame_rate: found.frame_rate,
                        hdr: found.hdr,
                        codec: found.codec,
                        ..TrackTags::default()
                    };
                }
                TrackKind::Audio(audio) => {
                    entry.kind = "audio";
                    entry.channels = audio.channels;
                    entry.sample_rate = audio.sample_rate;
                    entry.bit_depth = audio.bit_depth;
                    entry.atmos = matches!(audio.codec, AudioCodec::Eac3 { atmos: true });
                    entry.bitrate = audio.average_bitrate;
                    let found = AudioTags::of(audio);
                    entry.tags.channels = found.channels;
                    entry.tags.sample_rate = found.sample_rate;
                    entry.tags.bit_depth = found.bit_depth;
                    entry.tags.special = found.special;
                    entry.tags.codec = found.codec;
                }
                TrackKind::Subtitle(subtitle) => {
                    entry.kind = "subtitle";
                    entry.forced = subtitle.forced;
                }
            }
            entry
        })
        .collect()
}

impl ItemDetail {
    /// Builds the detail view of a library item (playability and state are added by the
    /// caller).
    #[must_use]
    pub fn new(item: &LibraryItem) -> Self {
        let info = &item.info;
        let metadata = &info.metadata;
        Self {
            item: ItemEntry::from(&item.summary),
            size: item.size,
            tracks: tracks(info),
            chapters: info
                .chapters
                .iter()
                .map(|chapter| ChapterEntry {
                    start_seconds: chapter.start.as_secs_f64(),
                    title: chapter.title.clone(),
                })
                .collect(),
            metadata: MetadataEntry {
                description: metadata.description.clone(),
                long_description: metadata.long_description.clone(),
                show_description: metadata.show_description.clone(),
                genre: metadata.genre.clone(),
                date: metadata.date.clone(),
                network: metadata.network.clone(),
                episode_id: metadata.episode_id.clone(),
                keywords: metadata.keywords.clone(),
                advisory: match metadata.advisory {
                    Some(Advisory::Explicit) => Some("explicit"),
                    Some(Advisory::Clean) => Some("clean"),
                    _ => None,
                },
                composer: metadata.composer.clone(),
                copyright: metadata.copyright.clone(),
                extra: metadata.freeform.clone(),
                rating: metadata.rating.clone(),
                work: metadata.work.clone(),
                movement: metadata.movement.clone(),
                movement_number: metadata.movement_number.map(|n| n.number),
                movement_count: metadata.movement_number.and_then(|n| n.total),
                show_movement: metadata.show_movement,
                people: metadata
                    .people
                    .iter()
                    .map(|person| PersonEntry {
                        job: person.job,
                        name: person.name.clone(),
                        character: person.character.clone(),
                    })
                    .collect(),
                credits: metadata
                    .credits
                    .iter()
                    .map(|credit| CreditEntry {
                        role: credit.role.clone(),
                        name: credit.name.clone(),
                    })
                    .collect(),
            },
            tags: ItemTags {
                grouping: metadata.grouping.clone().filter(|text| !text.is_empty()),
                rating: metadata.rating.clone().or_else(|| {
                    (metadata.advisory == Some(Advisory::Explicit)).then(|| "Explicit".to_owned())
                }),
            },
            artwork: metadata
                .artwork
                .iter()
                .enumerate()
                .map(|(index, art)| ArtworkEntry {
                    index,
                    mime_type: art.format.mime_type(),
                })
                .collect(),
            playability: None,
            hls: false,
            hls_possible: quickav_media::Segmented::suits(info),
        }
    }
}

/// One change-log entry, as sent in `item` events.
#[derive(Clone, Debug, Serialize)]
pub struct ChangeEntry {
    /// Sequence number (also the event ID).
    pub seq: u64,
    /// The item.
    pub item: i64,
    /// `added`, `updated`, `moved`, `removed` or `purged`.
    pub kind: &'static str,
}

impl From<&Change> for ChangeEntry {
    /// Converts a library change.
    fn from(change: &Change) -> Self {
        Self {
            seq: change.seq,
            item: change.item.0,
            kind: change.kind.id(),
        }
    }
}

/// An error body: a stable machine-readable code and a human-readable message.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorBody {
    /// Stable code, e.g. `not_found`, `unknown_session`, `profile_exists`.
    pub error: &'static str,
    /// Explanation for people.
    pub message: String,
}

/// Unit tests for the detail view.
#[cfg(test)]
mod tests {
    use super::ItemDetail;
    use quickav_core::{
        Advisory, Category, Credit, Fingerprint, Job, MediaInfo, NumberOfTotal, Person,
    };
    use quickav_library::{ItemId, ItemSummary, LibraryItem};

    /// A library item with the given metadata changes.
    fn item(change: impl FnOnce(&mut quickav_core::Metadata)) -> LibraryItem {
        let mut info = MediaInfo::default();
        change(&mut info.metadata);
        LibraryItem {
            summary: ItemSummary {
                id: ItemId(1),
                category: Category::Movies,
                title: "A".to_owned(),
                year: None,
                duration: None,
                show: None,
                season: None,
                episode: None,
                grouping: None,
                artist: None,
                album_artist: None,
                album: None,
                disc: None,
                track: None,
                added_at: 0,
                hidden: false,
                genre: Some("Drama".to_owned()),
                explicit: false,
                work: None,
                movement: None,
                movement_number: None,
                movement_count: None,
                show_movement: false,
                composer: None,
            },
            path: "/a.mp4".into(),
            size: 1,
            fingerprint: Fingerprint([0; 32]),
            info,
        }
    }

    /// The Rt tag is the rating when given, otherwise `Explicit` for explicit items; grp
    /// is the grouping.
    #[test]
    fn item_tags() {
        let tags = |change: fn(&mut quickav_core::Metadata)| {
            serde_json::to_value(ItemDetail::new(&item(change)).tags).unwrap()
        };
        assert_eq!(tags(|_| {}), serde_json::json!({}));
        assert_eq!(
            tags(|m| m.advisory = Some(Advisory::Explicit)),
            serde_json::json!({"rating": "Explicit"})
        );
        assert_eq!(
            tags(|m| {
                m.advisory = Some(Advisory::Explicit);
                m.rating = Some("R".to_owned());
                m.grouping = Some("Director's Cut".to_owned());
            }),
            serde_json::json!({"rating": "R", "grouping": "Director's Cut"})
        );
        assert_eq!(
            tags(|m| m.advisory = Some(Advisory::Clean)),
            serde_json::json!({})
        );
    }

    /// People, credits, work and movement are passed on.
    #[test]
    fn people_and_music() {
        let detail = ItemDetail::new(&item(|m| {
            m.people = vec![
                Person {
                    job: Job::Cast,
                    name: "Ingrid Bergman".to_owned(),
                    character: Some("Ilsa".to_owned()),
                },
                Person {
                    job: Job::Director,
                    name: "Michael Curtiz".to_owned(),
                    character: None,
                },
            ];
            m.credits = vec![Credit {
                role: Some("piano".to_owned()),
                name: "Glenn Gould".to_owned(),
            }];
            m.work = Some("Goldberg Variations".to_owned());
            m.movement = Some("Aria".to_owned());
            m.movement_number = Some(NumberOfTotal {
                number: 1,
                total: Some(32),
            });
            m.show_movement = true;
        }));
        let metadata = serde_json::to_value(detail.metadata).unwrap();
        assert_eq!(
            metadata["people"],
            serde_json::json!([
                {"job": "cast", "name": "Ingrid Bergman", "character": "Ilsa"},
                {"job": "director", "name": "Michael Curtiz"}
            ])
        );
        assert_eq!(
            metadata["credits"],
            serde_json::json!([{"role": "piano", "name": "Glenn Gould"}])
        );
        assert_eq!(
            (
                &metadata["work"],
                &metadata["movement"],
                &metadata["movementNumber"],
                &metadata["movementCount"],
                &metadata["showMovement"]
            ),
            (
                &serde_json::json!("Goldberg Variations"),
                &serde_json::json!("Aria"),
                &serde_json::json!(1),
                &serde_json::json!(32),
                &serde_json::json!(true)
            )
        );
    }

    /// List entries carry the genre (Design.md §5.4.1), and leave it out when untagged.
    #[test]
    fn genre_in_lists() {
        let mut summary = item(|_| {}).summary;
        let entry = serde_json::to_value(super::ItemEntry::from(&summary)).unwrap();
        assert_eq!(entry["genre"], "Drama");
        summary.genre = None;
        let entry = serde_json::to_value(super::ItemEntry::from(&summary)).unwrap();
        assert!(entry.get("genre").is_none());
    }

    /// List entries carry what the music screen shows for each track (Design.md §5.9),
    /// and leave out what is not tagged.
    #[test]
    fn music_facts_in_lists() {
        let mut summary = item(|_| {}).summary;
        let entry = serde_json::to_value(super::ItemEntry::from(&summary)).unwrap();
        for key in [
            "explicit",
            "work",
            "movement",
            "movementNumber",
            "movementCount",
            "showMovement",
            "composer",
        ] {
            assert!(entry.get(key).is_none(), "{key}");
        }
        summary.explicit = true;
        summary.work = Some("Symphony No. 5".to_owned());
        summary.movement = Some("Allegro con brio".to_owned());
        summary.movement_number = Some(1);
        summary.movement_count = Some(4);
        summary.show_movement = true;
        summary.composer = Some("Beethoven".to_owned());
        let entry = serde_json::to_value(super::ItemEntry::from(&summary)).unwrap();
        assert_eq!(entry["explicit"], true);
        assert_eq!(entry["work"], "Symphony No. 5");
        assert_eq!(entry["movement"], "Allegro con brio");
        assert_eq!(
            (
                entry["movementNumber"].clone(),
                entry["movementCount"].clone()
            ),
            (1.into(), 4.into())
        );
        assert_eq!(entry["showMovement"], true);
        assert_eq!(entry["composer"], "Beethoven");
    }
}
