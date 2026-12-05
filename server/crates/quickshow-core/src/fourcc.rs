//! Four-character codes, the type tags of ISO-BMFF boxes and sample entries.

use std::fmt;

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
    /// Renders printable ASCII as-is, `0xA9` as `©`, and any other byte as `\xNN`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for &byte in &self.0 {
            match byte {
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

    /// The numeric form is the big-endian interpretation of the bytes.
    #[test]
    fn to_u32_is_big_endian() {
        assert_eq!(FourCc::new(*b"ftyp").to_u32(), 0x6674_7970);
    }
}
