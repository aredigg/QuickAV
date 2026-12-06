//! Track languages.

use std::fmt;

/// A track language tag: an ISO 639-2/T code (`eng`, `nob`) from the `mdhd` box, or a BCP 47
/// tag (`en-US`, `nb-NO`) from the `elng` box when one is present.
///
/// The undetermined code `und` is never stored; a missing language is `None` on the track.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug,
)]
#[serde(transparent)]
pub struct Language(String);

impl Language {
    /// Creates a language from a textual tag. Returns `None` for an empty tag or `und`.
    #[must_use]
    pub fn new(tag: &str) -> Option<Self> {
        let tag = tag.trim();
        (!tag.is_empty() && !tag.eq_ignore_ascii_case("und")).then(|| Self(tag.to_owned()))
    }

    /// Decodes the packed ISO 639-2/T code of an `mdhd` box: three 5-bit letters, each stored
    /// as `letter - 0x60`, below one padding bit.
    ///
    /// Returns `None` for `und`, for the all-zero value some muxers write, and for values
    /// that do not decode to three lowercase letters.
    #[must_use]
    pub fn from_packed_iso639(packed: u16) -> Option<Self> {
        let letters: Option<String> = [10_u16, 5, 0]
            .iter()
            .map(|shift| {
                // Each letter is 5 bits; the mask makes the narrowing cast lossless.
                let code = u8::try_from((packed >> shift) & 0x1F).ok()? + 0x60;
                code.is_ascii_lowercase().then_some(char::from(code))
            })
            .collect();
        Self::new(&letters?)
    }

    /// Returns the tag as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Language {
    /// Writes the tag unchanged.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Unit tests for [`Language`].
#[cfg(test)]
mod tests {
    use super::Language;

    /// Packs three lowercase letters the way `mdhd` stores them.
    fn pack(code: [u8; 3]) -> u16 {
        code.iter()
            .fold(0, |acc, &c| (acc << 5) | u16::from(c - 0x60))
    }

    /// Real codes decode; `und`, zero and garbage do not.
    #[test]
    fn packed_codes_decode() {
        assert_eq!(
            Language::from_packed_iso639(pack(*b"eng"))
                .unwrap()
                .as_str(),
            "eng"
        );
        assert_eq!(
            Language::from_packed_iso639(pack(*b"nob"))
                .unwrap()
                .as_str(),
            "nob"
        );
        assert_eq!(Language::from_packed_iso639(pack(*b"und")), None);
        assert_eq!(Language::from_packed_iso639(0), None);
        assert_eq!(Language::from_packed_iso639(0x7FFF), None);
    }

    /// Textual tags are trimmed, and empty or undetermined tags are rejected.
    #[test]
    fn textual_tags() {
        assert_eq!(Language::new(" en-US ").unwrap().as_str(), "en-US");
        assert_eq!(Language::new(""), None);
        assert_eq!(Language::new("UND"), None);
    }
}
