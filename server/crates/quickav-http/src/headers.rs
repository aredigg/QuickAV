//! Header lists that keep the exact case and order they were written in.

/// An ordered list of header fields.
///
/// Names are compared case-insensitively (as HTTP requires) but stored and written exactly
/// as given, because some DLNA renderers only understand particular spellings such as
/// `CONTENT-TYPE` or `transferMode.dlna.org`.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Headers {
    /// The fields in order: `(name, value)`.
    fields: Vec<(String, String)>,
}

impl Headers {
    /// Creates an empty list.
    #[must_use]
    pub const fn new() -> Self {
        Self { fields: Vec::new() }
    }

    /// Appends a field, keeping any existing fields with the same name.
    pub fn append(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.fields.push((name.into(), value.into()));
    }

    /// Replaces all fields with this name by one field (appended at the end when absent,
    /// otherwise at the position of the first existing one).
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let (name, value) = (name.into(), value.into());
        match self
            .fields
            .iter()
            .position(|(existing, _)| existing.eq_ignore_ascii_case(&name))
        {
            Some(index) => {
                self.fields[index] = (name.clone(), value);
                let mut seen = false;
                self.fields.retain(|(existing, _)| {
                    if !existing.eq_ignore_ascii_case(&name) {
                        return true;
                    }
                    let keep = !seen;
                    seen = true;
                    keep
                });
            }
            None => self.fields.push((name, value)),
        }
    }

    /// Returns the value of the first field with this name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Returns whether a field with this name exists.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Returns whether a comma-separated header (such as `Connection`) contains `token`,
    /// case-insensitively, across all fields with this name.
    #[must_use]
    pub fn has_token(&self, name: &str, token: &str) -> bool {
        self.fields
            .iter()
            .filter(|(existing, _)| existing.eq_ignore_ascii_case(name))
            .flat_map(|(_, value)| value.split(','))
            .any(|part| part.trim().eq_ignore_ascii_case(token))
    }

    /// Iterates over the fields in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fields
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// Returns the number of fields.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.fields.len()
    }

    /// Returns whether the list is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

/// Unit tests for [`Headers`].
#[cfg(test)]
mod tests {
    use super::Headers;

    /// Lookups ignore case; stored spelling and order are preserved.
    #[test]
    fn case_insensitive_lookup_preserves_spelling() {
        let mut headers = Headers::new();
        headers.append("transferMode.dlna.org", "Streaming");
        headers.append("CONTENT-TYPE", "video/mp4");
        assert_eq!(headers.get("content-type"), Some("video/mp4"));
        let names: Vec<_> = headers.iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["transferMode.dlna.org", "CONTENT-TYPE"]);
    }

    /// `set` replaces every field of that name with one, in the first one's place.
    #[test]
    fn set_replaces_all() {
        let mut headers = Headers::new();
        headers.append("A", "1");
        headers.append("X", "1");
        headers.append("a", "2");
        headers.set("a", "3");
        let fields: Vec<_> = headers.iter().collect();
        assert_eq!(fields, [("a", "3"), ("X", "1")]);
        headers.set("New", "v");
        assert_eq!(headers.len(), 3);
    }

    /// Token lists are split on commas across repeated fields.
    #[test]
    fn tokens() {
        let mut headers = Headers::new();
        headers.append("Connection", "keep-alive, Upgrade");
        headers.append("connection", "Close");
        assert!(headers.has_token("CONNECTION", "close"));
        assert!(headers.has_token("connection", "upgrade"));
        assert!(!headers.has_token("connection", "keep"));
    }
}
