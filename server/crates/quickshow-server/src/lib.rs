//! Composition and lifecycle of the QuickShow media server.
//!
//! `MediaServer` wires the library, HTTP server, native API, DLNA and Bonjour together and
//! owns their lifecycle: start (scan → bind → announce → ready) and stop (byebye → close →
//! release). Startup fails hard rather than degrading silently, as in ApusDLNA.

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
