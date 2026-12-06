//! Content fingerprints that identify a media file across renames and moves.

use std::fmt;
use std::str::FromStr;

/// A SHA-256 digest of a file's `moov` box and its size.
///
/// Two files with the same fingerprint describe the same media: renaming or moving a file
/// keeps its fingerprint, so the library can carry the object ID and per-device state over
/// (decision Q-LIB-5). Two *present* files with equal fingerprints are duplicates.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    /// Returns the raw digest bytes.
    #[must_use]
    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Fingerprint {
    /// Writes the digest as 64 lowercase hex digits.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Fingerprint {
    /// Writes `Fingerprint(<hex>)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({self})")
    }
}

/// Why a string could not be parsed as a [`Fingerprint`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ParseFingerprintError;

impl fmt::Display for ParseFingerprintError {
    /// Describes the expected format.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected 64 hexadecimal digits")
    }
}

impl std::error::Error for ParseFingerprintError {}

impl FromStr for Fingerprint {
    type Err = ParseFingerprintError;

    /// Parses 64 hex digits (either case).
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.len() != 64 || !text.is_ascii() {
            return Err(ParseFingerprintError);
        }
        let mut bytes = [0_u8; 32];
        for (byte, pair) in bytes.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
            let pair = std::str::from_utf8(pair).map_err(|_| ParseFingerprintError)?;
            *byte = u8::from_str_radix(pair, 16).map_err(|_| ParseFingerprintError)?;
        }
        Ok(Self(bytes))
    }
}

/// Unit tests for [`Fingerprint`].
#[cfg(test)]
mod tests {
    use super::Fingerprint;

    /// Hex display and parsing round-trip; malformed text is rejected.
    #[test]
    fn hex_round_trip() {
        let mut bytes = [0_u8; 32];
        bytes[0] = 0xAB;
        bytes[31] = 0x01;
        let fingerprint = Fingerprint(bytes);
        let text = fingerprint.to_string();
        assert_eq!(text.len(), 64);
        assert!(text.starts_with("ab") && text.ends_with("01"));
        assert_eq!(text.to_uppercase().parse::<Fingerprint>(), Ok(fingerprint));
        assert!("ab".parse::<Fingerprint>().is_err());
        assert!("zz".repeat(32).parse::<Fingerprint>().is_err());
    }
}
