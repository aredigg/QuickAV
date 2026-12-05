//! ISO-BMFF / MP4 parsing and probing.
//!
//! Reads only the metadata of an MP4 file (the `moov` box and the iTunes-style tags inside it),
//! never the media data, and turns it into `quickshow-core` domain values: tracks with exact
//! RFC 6381 codec strings, HDR information, subtitles, chapters and ViDL-style metadata.
//! The parser treats every file as untrusted input.

/// Unit tests for the crate skeleton.
#[cfg(test)]
mod tests {
    /// The crate is versioned by the workspace, so its version must equal the single version
    /// reported by `quickshow_core::build_info`.
    #[test]
    fn crate_version_matches_workspace_version() {
        assert_eq!(
            env!("CARGO_PKG_VERSION"),
            quickshow_core::build_info::VERSION
        );
    }
}
