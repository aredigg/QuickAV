//! A reader for the small XML property lists found in `iTunMOVI` tags.
//!
//! Only what those lists use is understood: `dict`, `array` and `string`, with keys. Other
//! values (numbers, dates, data) are skipped. Malformed input gives `None`; the reader
//! never panics, and nesting deeper than [`MAX_DEPTH`] is refused.

use quickav_core::xml::unescape;

/// The deepest nesting of dictionaries and arrays accepted.
const MAX_DEPTH: usize = 8;

/// A property-list value.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Value {
    /// A dictionary: keys and values in document order.
    Dict(Vec<(String, Value)>),
    /// An array.
    Array(Vec<Value>),
    /// A string, unescaped.
    String(String),
    /// Any other value (number, date, data, boolean), not kept.
    Other,
}

impl Value {
    /// Returns the value of `key` when this is a dictionary.
    pub(crate) fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Dict(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Returns the text when this is a non-empty string (trimmed).
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text.trim()).filter(|text| !text.is_empty()),
            _ => None,
        }
    }

    /// Returns the items when this is an array.
    pub(crate) fn items(&self) -> &[Self] {
        match self {
            Self::Array(items) => items,
            _ => &[],
        }
    }
}

/// A piece of the document.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Token<'a> {
    /// `<name …>`.
    Open(&'a str),
    /// `</name>`.
    Close(&'a str),
    /// `<name …/>`.
    Empty(&'a str),
    /// Character data between tags (not yet unescaped).
    Text(&'a str),
}

/// Splits a document into tags and text, dropping the XML declaration, the doctype and
/// comments. `None` when a tag is not closed.
fn tokens(text: &str) -> Option<Vec<Token<'_>>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        if open > 0 {
            out.push(Token::Text(&rest[..open]));
        }
        rest = &rest[open..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = &after[after.find("-->")? + 3..];
            continue;
        }
        let close = rest.find('>')?;
        let tag = &rest[1..close];
        rest = &rest[close + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name_part) = tag.strip_prefix('/') {
            out.push(Token::Close(name(name_part)));
        } else if let Some(body) = tag.strip_suffix('/') {
            out.push(Token::Empty(name(body)));
        } else {
            out.push(Token::Open(name(tag)));
        }
    }
    if !rest.is_empty() {
        out.push(Token::Text(rest));
    }
    Some(out)
}

/// The name of a tag: its first word (attributes are ignored).
fn name(tag: &str) -> &str {
    tag.split_whitespace().next().unwrap_or("")
}

/// Walks the tokens.
struct Parser<'a> {
    /// The document's tokens.
    tokens: Vec<Token<'a>>,
    /// The next token's index.
    next: usize,
}

impl<'a> Parser<'a> {
    /// The next token that is not whitespace-only text.
    fn advance(&mut self) -> Option<Token<'a>> {
        while let Some(token) = self.tokens.get(self.next).copied() {
            self.next += 1;
            match token {
                Token::Text(text) if text.trim().is_empty() => {}
                token => return Some(token),
            }
        }
        None
    }

    /// Reads character data up to the closing tag `name` (empty when there is none).
    fn text_until(&mut self, name: &str) -> Option<String> {
        let mut out = String::new();
        loop {
            let token = self.tokens.get(self.next).copied()?;
            self.next += 1;
            match token {
                Token::Text(text) => out.push_str(text),
                Token::Close(closing) if closing == name => return Some(unescape(&out)),
                _ => return None,
            }
        }
    }

    /// Skips everything up to the closing tag that matches an already opened `name`.
    fn skip(&mut self, name: &str) -> Option<()> {
        let mut depth = 1_usize;
        while depth > 0 {
            match self.advance()? {
                Token::Open(open) if open == name => depth += 1,
                Token::Close(closing) if closing == name => depth -= 1,
                _ => {}
            }
        }
        Some(())
    }

    /// Reads the value starting with `token`.
    fn value(&mut self, token: Token<'a>, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        match token {
            Token::Open("dict") => {
                let mut entries = Vec::new();
                loop {
                    match self.advance()? {
                        Token::Close("dict") => return Some(Value::Dict(entries)),
                        Token::Open("key") => {
                            let key = self.text_until("key")?;
                            let next = self.advance()?;
                            entries.push((key, self.value(next, depth + 1)?));
                        }
                        _ => return None,
                    }
                }
            }
            Token::Open("array") => {
                let mut items = Vec::new();
                loop {
                    match self.advance()? {
                        Token::Close("array") => return Some(Value::Array(items)),
                        next => items.push(self.value(next, depth + 1)?),
                    }
                }
            }
            Token::Open("string") => self.text_until("string").map(Value::String),
            Token::Empty("string") => Some(Value::String(String::new())),
            Token::Empty("dict") => Some(Value::Dict(Vec::new())),
            Token::Empty("array") => Some(Value::Array(Vec::new())),
            Token::Empty(_) => Some(Value::Other),
            Token::Open(name) => {
                self.skip(name)?;
                Some(Value::Other)
            }
            Token::Close(_) | Token::Text(_) => None,
        }
    }
}

/// Parses a property list; `None` when it is malformed.
pub(crate) fn parse(text: &str) -> Option<Value> {
    let mut parser = Parser {
        tokens: tokens(text)?,
        next: 0,
    };
    let mut first = parser.advance()?;
    let wrapped = first == Token::Open("plist");
    if wrapped {
        first = parser.advance()?;
    }
    let value = parser.value(first, 0)?;
    if wrapped && parser.advance()? != Token::Close("plist") {
        return None;
    }
    Some(value)
}

/// Unit tests for the property-list reader.
#[cfg(test)]
mod tests {
    use super::{Value, parse};
    use proptest::prelude::*;

    /// Nested dictionaries and arrays, escaped text, skipped values and empty strings.
    #[test]
    fn reads_nested_values() {
        let value = parse(
            "<?xml version=\"1.0\"?><!-- c --><plist version=\"1.0\"><dict>\
             <key>a</key><array><string>Tom &amp; Jerry</string><string/></array>\
             <key>n</key><integer>3</integer><key>t</key><true/>\
             <key>d</key><dict><key>x</key><string> y </string></dict></dict></plist>",
        )
        .unwrap();
        assert_eq!(
            value.get("a").unwrap().items(),
            [
                Value::String("Tom & Jerry".into()),
                Value::String(String::new())
            ]
        );
        assert_eq!(value.get("n"), Some(&Value::Other));
        assert_eq!(value.get("t"), Some(&Value::Other));
        assert_eq!(value.get("d").unwrap().get("x").unwrap().text(), Some("y"));
    }

    /// Malformed documents and too deep nesting are refused.
    #[test]
    fn refuses_malformed() {
        for text in [
            "",
            "<plist><dict><key>a</key></dict></plist>",
            "<dict><key>a</key><string>x</dict>",
            "<plist><dict></dict>",
            "<dict",
            "<!-- open",
            &"<array>".repeat(20),
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    proptest! {
        /// Any text: no panic.
        #[test]
        fn never_panics(text in "\\PC{0,200}") {
            let _ = parse(&text);
        }

        /// Any mix of plist tags: no panic.
        #[test]
        fn never_panics_on_tags(parts in proptest::collection::vec(
            prop_oneof![
                Just("<dict>"), Just("</dict>"), Just("<array>"), Just("</array>"),
                Just("<key>"), Just("</key>"), Just("<string>"), Just("</string>"),
                Just("<string/>"), Just("x"), Just("&amp;"), Just("<plist>"), Just("</plist>"),
            ],
            0..40,
        )) {
            let _ = parse(&parts.concat());
        }
    }
}
