//! ISO-BMFF / MP4 parsing and probing.
//!
//! [`Probe`] reads only the metadata of an MP4 file — box headers, `ftyp` and `moov`, never
//! the media data — and turns it into a [`quickav_core::MediaInfo`]: tracks with exact
//! RFC 6381 codec strings, HDR and Dolby Vision information, embedded subtitles, chapters and
//! ViDL-style iTunes metadata with cover-art locations.
//!
//! The parser is QuickAV's own (decision Q-MEDIA-1) and treats every file as untrusted:
//! all reads are bounds-checked, allocation sizes are validated against the data actually
//! present and against [`ProbeLimits`], and damaged optional boxes are skipped rather than
//! failing the file.

mod atom;
mod bytes;
mod chapters;
mod codec_config;
mod credits;
mod error;
mod fragments;
mod genres;
mod hls;
mod ilst;
mod integrity;
mod plist;
mod probe;
mod regroup;
#[cfg(test)]
mod robustness;
mod sample_entry;
mod sample_table;
mod source;
#[cfg(test)]
mod testutil;
mod track;

pub use error::{ProbeError, Result};
pub use hls::{Segment, SegmentLimits, Segmented};
pub use integrity::VerifyError;
pub use probe::{Probe, ProbeLimits, Probed};
pub use regroup::Regrouped;
pub use source::ReadAt;
