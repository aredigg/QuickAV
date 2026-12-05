//! Single source of truth for the product name and version.
//!
//! The version is read from the workspace `Cargo.toml` at compile time, so there is exactly one
//! place to change it. Everything that shows a name or version (the ready line, the HTTP
//! `Server` header, the DLNA device description, the API's server info) reads it from here.

/// The product name, as shown to users and in protocol headers.
pub const NAME: &str = "QuickShow";

/// The name of the daemon executable.
pub const DAEMON_NAME: &str = "quickshowd";

/// The server version (`MAJOR.MINOR.PATCH`), taken from the workspace `Cargo.toml` at compile
/// time.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Returns the product name followed by the version, e.g. `"QuickShow 0.1.0"`.
///
/// Used wherever a human-readable product identifier is needed, such as `--version` output.
#[must_use]
pub fn product_string() -> String {
    format!("{NAME} {VERSION}")
}

/// Unit tests for [`super`].
#[cfg(test)]
mod tests {
    use super::{NAME, VERSION, product_string};

    /// The version is a plain `MAJOR.MINOR.PATCH` triple of numbers.
    #[test]
    fn version_is_semantic_triple() {
        let parts: Vec<&str> = VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "version {VERSION} must have three parts");
        for part in parts {
            assert!(
                part.parse::<u32>().is_ok(),
                "version part {part:?} is not a number"
            );
        }
    }

    /// The product string is the name, one space, then the version.
    #[test]
    fn product_string_joins_name_and_version() {
        assert_eq!(product_string(), format!("{NAME} {VERSION}"));
    }
}
