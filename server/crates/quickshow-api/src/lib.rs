//! The native QuickShow API.
//!
//! JSON over HTTP, described by `protocol/openapi.yaml`: server info, capability registration,
//! browsing by category, item detail with playability, artwork, media streams and the
//! Server-Sent Events change feed.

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
