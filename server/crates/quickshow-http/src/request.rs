//! HTTP requests and their incremental parsing.

use std::net::SocketAddr;

use crate::headers::Headers;

/// The request method. UPnP adds `SUBSCRIBE`, `UNSUBSCRIBE` and `NOTIFY` to the usual ones.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Method {
    /// `GET`.
    Get,
    /// `HEAD`.
    Head,
    /// `POST`.
    Post,
    /// `PUT`.
    Put,
    /// `PATCH`.
    Patch,
    /// `DELETE`.
    Delete,
    /// `OPTIONS`.
    Options,
    /// `SUBSCRIBE` (UPnP eventing).
    Subscribe,
    /// `UNSUBSCRIBE` (UPnP eventing).
    Unsubscribe,
    /// Any other method token.
    Other(String),
}

impl Method {
    /// Parses a method token (case-sensitive, as HTTP defines).
    #[must_use]
    pub fn parse(token: &str) -> Self {
        match token {
            "GET" => Self::Get,
            "HEAD" => Self::Head,
            "POST" => Self::Post,
            "PUT" => Self::Put,
            "PATCH" => Self::Patch,
            "DELETE" => Self::Delete,
            "OPTIONS" => Self::Options,
            "SUBSCRIBE" => Self::Subscribe,
            "UNSUBSCRIBE" => Self::Unsubscribe,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Returns the method token.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
            Self::Subscribe => "SUBSCRIBE",
            Self::Unsubscribe => "UNSUBSCRIBE",
            Self::Other(token) => token,
        }
    }
}

/// The protocol version of a request.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Version {
    /// HTTP/1.0: connections close after each response unless keep-alive is requested.
    Http10,
    /// HTTP/1.1: connections stay open unless `Connection: close` is sent.
    Http11,
}

/// A parsed request.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Request {
    /// The method.
    pub method: Method,
    /// The request target exactly as sent (path and query).
    pub target: String,
    /// The path part of the target, percent-decoded.
    pub path: String,
    /// The query parameters, percent-decoded (`+` is a space), in order.
    pub query: Vec<(String, String)>,
    /// The protocol version.
    pub version: Version,
    /// The header fields.
    pub headers: Headers,
    /// The body (empty unless `Content-Length` was sent).
    pub body: Vec<u8>,
    /// The client's address.
    pub peer: SocketAddr,
    /// The server address the request arrived on (used to build absolute URLs).
    pub local: SocketAddr,
}

impl Request {
    /// Returns the first query parameter with this name.
    #[must_use]
    pub fn query_param(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// Returns whether the client wants the connection kept open after the response.
    #[must_use]
    pub fn wants_keep_alive(&self) -> bool {
        match self.version {
            Version::Http11 => !self.headers.has_token("connection", "close"),
            Version::Http10 => self.headers.has_token("connection", "keep-alive"),
        }
    }
}

/// The request line and headers, before the body is read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RequestHead {
    /// The method.
    pub method: Method,
    /// The raw request target.
    pub target: String,
    /// The protocol version.
    pub version: Version,
    /// The header fields.
    pub headers: Headers,
}

/// Why a request could not be parsed. Each maps to the status code sent before closing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum ParseError {
    /// The request line or a header is malformed (400).
    #[error("malformed request")]
    Malformed,
    /// The header section exceeds the limit (431).
    #[error("request header too large")]
    HeadersTooLarge,
    /// Not HTTP/1.0 or HTTP/1.1 (505).
    #[error("unsupported HTTP version")]
    UnsupportedVersion,
}

/// Finds the end of the header section: the index just past the first empty line
/// (`\r\n\r\n`, or a bare `\n\n` from lenient clients).
fn header_end(buffer: &[u8]) -> Option<usize> {
    let crlf = buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|i| i + 4);
    let lf = buffer
        .windows(2)
        .position(|window| window == b"\n\n")
        .map(|i| i + 2);
    match (crlf, lf) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Parses the request line and headers from the start of `buffer`.
///
/// Returns `Ok(None)` when the header section is not complete yet, or the head and the
/// number of bytes it occupied.
///
/// # Errors
///
/// [`ParseError::HeadersTooLarge`] when no complete header section fits in `limit` bytes,
/// [`ParseError::Malformed`] for syntax errors (including obsolete line folding and
/// non-UTF-8 headers), [`ParseError::UnsupportedVersion`] for other protocol versions.
pub fn parse_head(buffer: &[u8], limit: usize) -> Result<Option<(RequestHead, usize)>, ParseError> {
    let Some(end) = header_end(&buffer[..buffer.len().min(limit)]) else {
        return if buffer.len() >= limit {
            Err(ParseError::HeadersTooLarge)
        } else {
            Ok(None)
        };
    };
    let text = std::str::from_utf8(&buffer[..end]).map_err(|_| ParseError::Malformed)?;
    // Tolerate empty lines before the request line (RFC 9112 §2.2).
    let mut lines = text.lines().skip_while(|line| line.is_empty());
    let request_line = lines.next().ok_or(ParseError::Malformed)?;
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(ParseError::Malformed);
    };
    if method.is_empty()
        || target.is_empty()
        || !method.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
    {
        return Err(ParseError::Malformed);
    }
    let version = match version {
        "HTTP/1.1" => Version::Http11,
        "HTTP/1.0" => Version::Http10,
        v if v.starts_with("HTTP/") => return Err(ParseError::UnsupportedVersion),
        _ => return Err(ParseError::Malformed),
    };
    let mut headers = Headers::new();
    for line in lines.take_while(|line| !line.is_empty()) {
        if line.starts_with([' ', '\t']) {
            return Err(ParseError::Malformed); // obsolete line folding
        }
        let (name, value) = line.split_once(':').ok_or(ParseError::Malformed)?;
        if name.is_empty() || name.ends_with([' ', '\t']) {
            return Err(ParseError::Malformed);
        }
        headers.append(name, value.trim());
    }
    Ok(Some((
        RequestHead {
            method: Method::parse(method),
            target: target.to_owned(),
            version,
            headers,
        },
        end,
    )))
}

/// Decodes `%XX` escapes (and, for query strings, `+` as space). Invalid escapes are kept
/// literally; invalid UTF-8 is replaced.
#[must_use]
pub fn percent_decode(text: &str, plus_is_space: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        let hex = |offset: usize| {
            bytes
                .get(index + offset)
                .and_then(|b| char::from(*b).to_digit(16))
        };
        match byte {
            b'%' => {
                if let (Some(high), Some(low)) = (hex(1), hex(2)) {
                    // Two hex digits always fit in a byte.
                    out.push(u8::try_from(high * 16 + low).unwrap_or(b'?'));
                    index += 3;
                    continue;
                }
                out.push(byte);
            }
            b'+' if plus_is_space => out.push(b' '),
            _ => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Splits a request target into its decoded path and query parameters. An absolute-form
/// target (`http://host/path`) is reduced to its path.
#[must_use]
pub fn split_target(target: &str) -> (String, Vec<(String, String)>) {
    let target = match target.find("://") {
        Some(scheme_end) => target[scheme_end + 3..]
            .find('/')
            .map_or("/", |i| &target[scheme_end + 3 + i..]),
        None => target,
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(key, true), percent_decode(value, true))
        })
        .collect();
    (percent_decode(path, false), query)
}

/// Unit tests for request parsing.
#[cfg(test)]
mod tests {
    use super::{Method, ParseError, Version, parse_head, percent_decode, split_target};

    /// A complete request parses with its headers and consumed length.
    #[test]
    fn parses_complete_head() {
        let raw = b"GET /media/1?x=1 HTTP/1.1\r\nHost: a\r\nRange: bytes=0-\r\n\r\nBODY";
        let (head, used) = parse_head(raw, 1024).unwrap().unwrap();
        assert_eq!(head.method, Method::Get);
        assert_eq!(head.target, "/media/1?x=1");
        assert_eq!(head.version, Version::Http11);
        assert_eq!(head.headers.get("range"), Some("bytes=0-"));
        assert_eq!(&raw[used..], b"BODY");
    }

    /// Incomplete input asks for more; over the limit is an error.
    #[test]
    fn incomplete_and_too_large() {
        assert_eq!(parse_head(b"GET / HTTP/1.1\r\nHost: a\r\n", 1024), Ok(None));
        let long = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(100));
        assert_eq!(
            parse_head(long.as_bytes(), 64),
            Err(ParseError::HeadersTooLarge)
        );
    }

    /// Table of malformed and unsupported requests.
    #[test]
    fn rejects_bad_requests() {
        let cases: [(&[u8], ParseError); 7] = [
            (b"GET /\r\n\r\n", ParseError::Malformed),
            (b"GET / HTTP/1.1 extra\r\n\r\n", ParseError::Malformed),
            (b"GET / HTTP/2.0\r\n\r\n", ParseError::UnsupportedVersion),
            (b"GET / FTP/1.0\r\n\r\n", ParseError::Malformed),
            (b"GET / HTTP/1.1\r\nNoColon\r\n\r\n", ParseError::Malformed),
            (
                b"GET / HTTP/1.1\r\nA: b\r\n folded\r\n\r\n",
                ParseError::Malformed,
            ),
            (b"GET / HTTP/1.1\r\nBad : x\r\n\r\n", ParseError::Malformed),
        ];
        for (raw, expected) in cases {
            assert_eq!(
                parse_head(raw, 1024),
                Err(expected),
                "{}",
                String::from_utf8_lossy(raw)
            );
        }
    }

    /// Lenient line endings and UPnP methods are accepted.
    #[test]
    fn lenient_and_upnp() {
        let (head, _) = parse_head(b"\r\nSUBSCRIBE /evt HTTP/1.0\nNT: upnp:event\n\n", 1024)
            .unwrap()
            .unwrap();
        assert_eq!(head.method, Method::Subscribe);
        assert_eq!(head.version, Version::Http10);
        assert_eq!(head.headers.get("nt"), Some("upnp:event"));
    }

    /// Paths and queries are split and decoded; absolute-form targets reduce to the path.
    #[test]
    fn targets() {
        let (path, query) = split_target("/a%20b/c?q=x+y&flag&e=%C3%A6");
        assert_eq!(path, "/a b/c");
        assert_eq!(
            query,
            [
                ("q".into(), "x y".into()),
                ("flag".into(), String::new()),
                ("e".into(), "æ".into())
            ]
        );
        assert_eq!(split_target("http://host:9393/x?y=1").0, "/x");
        assert_eq!(split_target("http://host").0, "/");
        assert_eq!(percent_decode("100%", false), "100%");
        assert_eq!(percent_decode("a+b", false), "a+b");
    }
}
