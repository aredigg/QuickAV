//! The media library.
//!
//! Scans the configured media roots, keeps the persistent SQLite index (stable object IDs,
//! per-device state), detects changes through OS file notifications or periodic rescans, and
//! derives the metadata-driven categories: Movies, Shows, Channels, Standalone and Music.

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
