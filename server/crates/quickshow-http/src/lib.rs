//! QuickShow's own HTTP/1.1 server.
//!
//! An incremental request parser, a response writer that preserves header case exactly (some
//! DLNA renderers depend on it), byte ranges, keep-alive and bounded, backpressured streaming
//! bodies. Structured after ApusDLNA's `Server` / `Request` / `Response`.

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
