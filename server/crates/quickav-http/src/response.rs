//! HTTP responses and their bodies.

use std::fmt;
use std::fs::File;
use std::io;
use std::sync::Arc;

use tokio::sync::mpsc;

use crate::headers::Headers;

/// An HTTP status code.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Status(pub u16);

impl Status {
    /// 100 Continue.
    pub const CONTINUE: Self = Self(100);
    /// 200 OK.
    pub const OK: Self = Self(200);
    /// 201 Created.
    pub const CREATED: Self = Self(201);
    /// 204 No Content.
    pub const NO_CONTENT: Self = Self(204);
    /// 206 Partial Content.
    pub const PARTIAL_CONTENT: Self = Self(206);
    /// 302 Found: the content is at another address.
    pub const FOUND: Self = Self(302);
    /// 304 Not Modified.
    pub const NOT_MODIFIED: Self = Self(304);
    /// 400 Bad Request.
    pub const BAD_REQUEST: Self = Self(400);
    /// 403 Forbidden.
    pub const FORBIDDEN: Self = Self(403);
    /// 404 Not Found.
    pub const NOT_FOUND: Self = Self(404);
    /// 405 Method Not Allowed.
    pub const METHOD_NOT_ALLOWED: Self = Self(405);
    /// 409 Conflict.
    pub const CONFLICT: Self = Self(409);
    /// 411 Length Required.
    pub const LENGTH_REQUIRED: Self = Self(411);
    /// 412 Precondition Failed.
    pub const PRECONDITION_FAILED: Self = Self(412);
    /// 413 Content Too Large.
    pub const CONTENT_TOO_LARGE: Self = Self(413);
    /// 415 Unsupported Media Type.
    pub const UNSUPPORTED_MEDIA_TYPE: Self = Self(415);
    /// 416 Range Not Satisfiable.
    pub const RANGE_NOT_SATISFIABLE: Self = Self(416);
    /// 422 Unprocessable Content.
    pub const UNPROCESSABLE: Self = Self(422);
    /// 429 Too Many Requests.
    pub const TOO_MANY_REQUESTS: Self = Self(429);
    /// 431 Request Header Fields Too Large.
    pub const HEADERS_TOO_LARGE: Self = Self(431);
    /// 500 Internal Server Error.
    pub const INTERNAL_ERROR: Self = Self(500);
    /// 501 Not Implemented.
    pub const NOT_IMPLEMENTED: Self = Self(501);
    /// 503 Service Unavailable.
    pub const SERVICE_UNAVAILABLE: Self = Self(503);
    /// 505 HTTP Version Not Supported.
    pub const VERSION_NOT_SUPPORTED: Self = Self(505);

    /// Returns the standard reason phrase.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self.0 {
            100 => "Continue",
            200 => "OK",
            201 => "Created",
            204 => "No Content",
            206 => "Partial Content",
            302 => "Found",
            304 => "Not Modified",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            411 => "Length Required",
            412 => "Precondition Failed",
            413 => "Content Too Large",
            415 => "Unsupported Media Type",
            416 => "Range Not Satisfiable",
            422 => "Unprocessable Content",
            429 => "Too Many Requests",
            431 => "Request Header Fields Too Large",
            500 => "Internal Server Error",
            501 => "Not Implemented",
            503 => "Service Unavailable",
            505 => "HTTP Version Not Supported",
            _ => "Unknown",
        }
    }

    /// Whether responses with this status never carry a body (1xx, 204, 304).
    #[must_use]
    pub const fn forbids_body(self) -> bool {
        self.0 < 200 || self.0 == 204 || self.0 == 304
    }
}

/// Reads the bytes at an offset into the whole buffer.
type ReadExactAt = dyn Fn(&mut [u8], u64) -> io::Result<()> + Send + Sync;

/// Random-access content that is no plain file, read on the blocking thread pool.
#[derive(Clone)]
pub struct Source(Arc<ReadExactAt>);

impl Source {
    /// Creates a source from a function that fills the buffer with the bytes at an offset.
    pub fn new(read: impl Fn(&mut [u8], u64) -> io::Result<()> + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    /// Fills `buf` with the bytes at `offset`.
    pub(crate) fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> io::Result<()> {
        (self.0)(buf, offset)
    }
}

impl fmt::Debug for Source {
    /// Names the type; a function has nothing to show.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Source")
    }
}

/// The body of a response.
#[derive(Debug, Default)]
pub enum Body {
    /// No body.
    #[default]
    Empty,
    /// An in-memory body.
    Bytes(Vec<u8>),
    /// `length` bytes of an open file starting at `offset`, streamed from disk.
    File {
        /// The open file.
        file: File,
        /// First byte to send.
        offset: u64,
        /// Number of bytes to send.
        length: u64,
    },
    /// `length` bytes of a source starting at `offset`, read as they are sent.
    Source {
        /// The source.
        source: Source,
        /// First byte to send.
        offset: u64,
        /// Number of bytes to send.
        length: u64,
    },
    /// Chunks from a producer, for live streams such as Server-Sent Events. The channel is
    /// bounded, so a slow client slows the producer instead of growing memory. With a
    /// known `length` the chunks are sent as-is; otherwise chunked transfer coding is used
    /// (or, for HTTP/1.0, the connection is closed at the end).
    Stream {
        /// The chunks; the stream ends when every sender is dropped.
        chunks: mpsc::Receiver<Vec<u8>>,
        /// The total length, when known in advance.
        length: Option<u64>,
    },
}

impl Body {
    /// Returns the body length when it is known in advance.
    #[must_use]
    pub const fn known_length(&self) -> Option<u64> {
        match self {
            Self::Empty => Some(0),
            Self::Bytes(bytes) => Some(bytes.len() as u64),
            Self::File { length, .. } | Self::Source { length, .. } => Some(*length),
            Self::Stream { length, .. } => *length,
        }
    }
}

/// A response: status, headers and body.
#[derive(Debug)]
pub struct Response {
    /// The status.
    pub status: Status,
    /// The header fields, written exactly as given. `Content-Length`, `Transfer-Encoding`,
    /// `Date`, `Server` and `Connection` are added by the server when absent.
    pub headers: Headers,
    /// The body.
    pub body: Body,
    /// Close the connection after this response even if the client wants keep-alive.
    pub close: bool,
}

impl Response {
    /// Creates an empty response with the given status.
    #[must_use]
    pub fn new(status: Status) -> Self {
        Self {
            status,
            headers: Headers::new(),
            body: Body::Empty,
            close: false,
        }
    }

    /// Adds (or replaces) a header field and returns the response.
    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.set(name, value);
        self
    }

    /// Sets an in-memory body with its content type and returns the response.
    #[must_use]
    pub fn bytes(mut self, content_type: &str, body: Vec<u8>) -> Self {
        self.headers.set("Content-Type", content_type);
        self.body = Body::Bytes(body);
        self
    }

    /// Sets a plain-text body and returns the response.
    #[must_use]
    pub fn text(self, text: impl Into<String>) -> Self {
        self.bytes("text/plain; charset=utf-8", text.into().into_bytes())
    }

    /// A plain-text error response with the status's reason phrase as body.
    #[must_use]
    pub fn error(status: Status) -> Self {
        Self::new(status).text(format!("{}\n", status.reason()))
    }
}

/// Unit tests for statuses and bodies.
#[cfg(test)]
mod tests {
    use super::{Body, Response, Status};

    /// Reason phrases and body rules.
    #[test]
    fn statuses() {
        assert_eq!(Status::PARTIAL_CONTENT.reason(), "Partial Content");
        assert_eq!(Status(299).reason(), "Unknown");
        assert!(Status::NO_CONTENT.forbids_body());
        assert!(Status::CONTINUE.forbids_body());
        assert!(!Status::OK.forbids_body());
    }

    /// Builders set headers and bodies; lengths are known where possible.
    #[test]
    fn builders() {
        let response = Response::new(Status::OK).header("X-A", "1").text("hi");
        assert_eq!(
            response.headers.get("content-type"),
            Some("text/plain; charset=utf-8")
        );
        assert_eq!(response.body.known_length(), Some(2));
        assert_eq!(Body::Empty.known_length(), Some(0));
        let (_, receiver) = tokio::sync::mpsc::channel(1);
        assert_eq!(
            Body::Stream {
                chunks: receiver,
                length: None
            }
            .known_length(),
            None
        );
    }
}
