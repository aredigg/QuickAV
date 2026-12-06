//! Four-character codes, the type tags of ISO-BMFF boxes and sample entries.

use std::fmt;
use std::str::FromStr;

/// A four-character code such as `moov`, `hvc1` or `©nam`.
///
/// ISO-BMFF identifies every box type and every codec sample entry by four bytes. They are
/// usually printable ASCII, but iTunes metadata keys start with the byte `0xA9` (`©`), so the
/// value is kept as raw bytes and only rendered for display.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FourCc(pub [u8; 4]);

impl FourCc {
    /// Creates a code from its four bytes, e.g. `FourCc::new(*b"moov")`.
    #[must_use]
    pub const fn new(bytes: [u8; 4]) -> Self {
        Self(bytes)
    }

    /// Returns the four raw bytes.
    #[must_use]
    pub const fn bytes(self) -> [u8; 4] {
        self.0
    }

    /// Returns the code as a big-endian `u32`, the way it is stored in a file.
    #[must_use]
    pub const fn to_u32(self) -> u32 {
        u32::from_be_bytes(self.0)
    }
}

impl From<[u8; 4]> for FourCc {
    /// Wraps four raw bytes as a code.
    fn from(bytes: [u8; 4]) -> Self {
        Self(bytes)
    }
}

impl fmt::Display for FourCc {
    /// Renders printable ASCII as-is, `0xA9` as `©`, and any other byte — including the
    /// backslash itself, so the output can be parsed back unambiguously — as `\xNN`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for &byte in &self.0 {
            match byte {
                b'\\' => f.write_str("\\x5C")?,
                0x20..=0x7E => write!(f, "{}", char::from(byte))?,
                0xA9 => f.write_str("©")?,
                other => write!(f, "\\x{other:02X}")?,
            }
        }
        Ok(())
    }
}

impl fmt::Debug for FourCc {
    /// Renders the code like [`Display`](fmt::Display), quoted, e.g. `'moov'`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "'{self}'")
    }
}

/// Why a string could not be parsed as a [`FourCc`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ParseFourCcError;

impl fmt::Display for ParseFourCcError {
    /// Describes the expected format.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected four characters (printable ASCII, `©`, or `\\xNN` escapes)")
    }
}

impl std::error::Error for ParseFourCcError {}

impl FromStr for FourCc {
    type Err = ParseFourCcError;

    /// Parses the [`Display`](fmt::Display) form back: printable ASCII, `©` for `0xA9`, and
    /// `\xNN` escapes, exactly four bytes in total.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut bytes = Vec::with_capacity(4);
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            let byte = match c {
                '©' => 0xA9,
                '\\' => {
                    if chars.next() != Some('x') {
                        return Err(ParseFourCcError);
                    }
                    let hex: String = chars.by_ref().take(2).collect();
                    u8::from_str_radix(&hex, 16).map_err(|_| ParseFourCcError)?
                }
                ' '..='~' => u8::try_from(c).map_err(|_| ParseFourCcError)?,
                _ => return Err(ParseFourCcError),
            };
            bytes.push(byte);
        }
        bytes.try_into().map(Self).map_err(|_| ParseFourCcError)
    }
}

impl serde::Serialize for FourCc {
    /// Serializes as the display string, e.g. `"hvc1"` or `"©nam"`.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for FourCc {
    /// Deserializes from the display string produced by [`serde::Serialize`].
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// Unit tests for [`FourCc`].
#[cfg(test)]
mod tests {
    use super::FourCc;

    /// Printable codes render unchanged, iTunes keys with `©`, and other bytes escaped.
    #[test]
    fn display_renders_printable_copyright_and_escapes() {
        assert_eq!(FourCc::new(*b"moov").to_string(), "moov");
        assert_eq!(FourCc::new([0xA9, b'n', b'a', b'm']).to_string(), "©nam");
        assert_eq!(FourCc::new([0, 1, b'a', b'b']).to_string(), "\\x00\\x01ab");
        assert_eq!(format!("{:?}", FourCc::new(*b"hvc1")), "'hvc1'");
    }

    /// Every byte value survives display → parse, which is what serialization relies on.
    #[test]
    fn display_round_trips_through_from_str() {
        for byte in 0..=u8::MAX {
            let code = FourCc::new([byte, b'a', 0xA9, b'\\']);
            assert_eq!(code.to_string().parse::<FourCc>(), Ok(code));
        }
        assert!("abc".parse::<FourCc>().is_err());
        assert!("abcde".parse::<FourCc>().is_err());
        assert!("ab\\yz".parse::<FourCc>().is_err());
        assert!("abcé".parse::<FourCc>().is_err());
    }

    /// Serde uses the display string.
    #[test]
    fn serde_uses_display_string() {
        let json = serde_json::to_string(&FourCc::new([0xA9, b'n', b'a', b'm'])).unwrap();
        assert_eq!(json, "\"©nam\"");
        assert_eq!(
            serde_json::from_str::<FourCc>(&json).unwrap(),
            FourCc::new([0xA9, b'n', b'a', b'm'])
        );
    }

    /// The numeric form is the big-endian interpretation of the bytes.
    #[test]
    fn to_u32_is_big_endian() {
        assert_eq!(FourCc::new(*b"ftyp").to_u32(), 0x6674_7970);
    }
}
