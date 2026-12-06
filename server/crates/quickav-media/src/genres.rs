//! The ID3v1 genre list, used by the binary `gnre` tag.

/// The 80 standard ID3v1 genres; the `gnre` tag stores the index plus one.
const ID3_GENRES: [&str; 80] = [
    "Blues",
    "Classic Rock",
    "Country",
    "Dance",
    "Disco",
    "Funk",
    "Grunge",
    "Hip-Hop",
    "Jazz",
    "Metal",
    "New Age",
    "Oldies",
    "Other",
    "Pop",
    "R&B",
    "Rap",
    "Reggae",
    "Rock",
    "Techno",
    "Industrial",
    "Alternative",
    "Ska",
    "Death Metal",
    "Pranks",
    "Soundtrack",
    "Euro-Techno",
    "Ambient",
    "Trip-Hop",
    "Vocal",
    "Jazz+Funk",
    "Fusion",
    "Trance",
    "Classical",
    "Instrumental",
    "Acid",
    "House",
    "Game",
    "Sound Clip",
    "Gospel",
    "Noise",
    "AlternRock",
    "Bass",
    "Soul",
    "Punk",
    "Space",
    "Meditative",
    "Instrumental Pop",
    "Instrumental Rock",
    "Ethnic",
    "Gothic",
    "Darkwave",
    "Techno-Industrial",
    "Electronic",
    "Pop-Folk",
    "Eurodance",
    "Dream",
    "Southern Rock",
    "Comedy",
    "Cult",
    "Gangsta",
    "Top 40",
    "Christian Rap",
    "Pop/Funk",
    "Jungle",
    "Native American",
    "Cabaret",
    "New Wave",
    "Psychadelic",
    "Rave",
    "Showtunes",
    "Trailer",
    "Lo-Fi",
    "Tribal",
    "Acid Punk",
    "Acid Jazz",
    "Polka",
    "Retro",
    "Musical",
    "Rock & Roll",
    "Hard Rock",
];

/// Returns the genre name for a `gnre` value (1-based ID3v1 index), or `None` when out of
/// range.
pub(crate) fn id3_genre(value: u16) -> Option<&'static str> {
    ID3_GENRES.get(usize::from(value.checked_sub(1)?)).copied()
}

/// Unit tests for [`id3_genre`].
#[cfg(test)]
mod tests {
    use super::id3_genre;

    /// The value is the index plus one; zero and values past the list give nothing.
    #[test]
    fn one_based_lookup() {
        assert_eq!(id3_genre(1), Some("Blues"));
        assert_eq!(id3_genre(18), Some("Rock"));
        assert_eq!(id3_genre(80), Some("Hard Rock"));
        assert_eq!(id3_genre(0), None);
        assert_eq!(id3_genre(81), None);
    }
}
