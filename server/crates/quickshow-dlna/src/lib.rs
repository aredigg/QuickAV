//! Best-effort UPnP/DLNA MediaServer support.
//!
//! SSDP discovery, the device description, the ContentDirectory and ConnectionManager SOAP
//! services, GENA eventing and DIDL-Lite. A port of ApusDLNA's behavior without transcoding.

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
