//! Domain model shared by every QuickAV server crate.
//!
//! This crate holds the value types the rest of the server speaks in — media files
//! ([`MediaInfo`]), their tracks with exact RFC 6381 codec strings ([`CodecString`]), dynamic
//! range, embedded metadata in ViDL's tag vocabulary ([`Metadata`]) and the library
//! categories ([`Category`]) — plus [`build_info`], the single source of the product name and
//! version. It performs no I/O, so everything in it is deterministic and unit-testable.

pub mod audio;
pub mod build_info;
pub mod capabilities;
pub mod category;
pub mod chapter;
pub mod codec_string;
pub mod fingerprint;
pub mod fourcc;
pub mod language;
pub mod media;
pub mod metadata;
pub mod subtitle;
pub mod tags;
pub mod track;
pub mod video;
pub mod xml;

pub use audio::{AudioCodec, AudioTrack};
pub use capabilities::{
    ClientCapabilities, Playability, TrackPlayability, Unplayable, VideoLimits, codec_strings,
};
pub use category::Category;
pub use chapter::Chapter;
pub use codec_string::CodecString;
pub use fingerprint::Fingerprint;
pub use fourcc::FourCc;
pub use language::Language;
pub use media::MediaInfo;
pub use metadata::{
    Advisory, ArtworkRef, Credit, ImageFormat, Job, MediaKind, Metadata, NumberOfTotal, Person,
    ResolutionClass,
};
pub use subtitle::{SubtitleFormat, SubtitleTrack};
pub use track::{Track, TrackKind};
pub use video::{
    Av1Config, AvcConfig, Chroma, ColorInfo, ContentLightLevel, DolbyVisionConfig, DynamicRange,
    FrameRate, HevcConfig, MasteringDisplay, VideoCodec, VideoTrack,
};
