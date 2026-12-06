//! Errors reported by the probe.

use std::io;

/// Why a file could not be probed.
///
/// Only structural problems are errors. A damaged or unknown *optional* box (a colour box, a
/// codec configuration, a tag) is skipped and the field it would have filled stays empty,
/// because real-world files are often slightly off and a playable file must not be rejected
/// for a cosmetic defect.
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    /// Reading the file failed.
    #[error("reading the file failed: {0}")]
    Io(#[from] io::Error),
    /// The file does not start like an ISO-BMFF / MP4 file.
    #[error("not an MP4 file")]
    NotMp4,
    /// The file has no `moov` box, so there is no track information.
    #[error("the file has no movie box (moov)")]
    MissingMoov,
    /// The `moov` box is larger than the configured limit.
    #[error("the movie box is {size} bytes, more than the limit of {limit}")]
    MoovTooLarge {
        /// The size the file claims.
        size: u64,
        /// The configured limit.
        limit: u64,
    },
    /// A box ends before its declared size, or a field runs past the end of its box.
    #[error("truncated data in {0}")]
    Truncated(&'static str),
    /// A box has an impossible header or content.
    #[error("malformed {0}")]
    Malformed(&'static str),
    /// A configured safety limit (nesting depth, box or track count) was exceeded.
    #[error("limit exceeded: {0}")]
    LimitExceeded(&'static str),
}

/// Shorthand for results of probe operations.
pub type Result<T> = std::result::Result<T, ProbeError>;
