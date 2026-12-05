//! RFC 6381 codec strings — the shared vocabulary between server and clients.

use std::fmt;

/// An RFC 6381 codec string such as `avc1.640028`, `hvc1.2.4.L153.B0` or `mp4a.40.2`.
///
/// These are the strings a client hands to its platform ("can you decode
/// `video/mp4; codecs=\"…\"`?") and the strings the server compares against a client's
/// announced capabilities. The server produces them from the parsed codec configuration, so
/// they are exact rather than guessed from the sample-entry code alone.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug,
)]
#[serde(transparent)]
pub struct CodecString(String);

impl CodecString {
    /// Wraps an already formatted codec string.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the full codec string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the codec family: the part before the first `.`, e.g. `hvc1` for
    /// `hvc1.2.4.L153.B0`.
    #[must_use]
    pub fn family(&self) -> &str {
        self.0.split('.').next().unwrap_or_default()
    }
}

impl fmt::Display for CodecString {
    /// Writes the codec string unchanged.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Unit tests for [`CodecString`].
#[cfg(test)]
mod tests {
    use super::CodecString;

    /// The family is everything before the first dot, or the whole string without dots.
    #[test]
    fn family_is_prefix_before_first_dot() {
        assert_eq!(CodecString::new("hvc1.2.4.L153.B0").family(), "hvc1");
        assert_eq!(CodecString::new("ec-3").family(), "ec-3");
        assert_eq!(CodecString::new("").family(), "");
    }
}
