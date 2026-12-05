//! Real-socket tests of the HTTP server.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a panic is the test failure"
)]

use std::io::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use quickshow_http::{Body, Request, Response, RunningServer, ServerConfig, Status, range, start};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// A test handler: echoes the method and path, serves a file for `/file` (with ranges),
/// streams chunks for `/stream`, and echoes the body for POST.
fn handler(request: &Request, file_path: &std::path::Path) -> Response {
    match request.path.as_str() {
        "/file" => {
            let file = std::fs::File::open(file_path).unwrap();
            let size = file.metadata().unwrap().len();
            match range::evaluate(request.headers.get("range"), size) {
                range::RangeOutcome::Full => {
                    let mut response =
                        Response::new(Status::OK).header("Content-Type", "video/mp4");
                    response.body = Body::File {
                        file,
                        offset: 0,
                        length: size,
                    };
                    response
                }
                range::RangeOutcome::Partial { start, end } => {
                    let mut response = Response::new(Status::PARTIAL_CONTENT)
                        .header("Content-Range", format!("bytes {start}-{end}/{size}"));
                    response.body = Body::File {
                        file,
                        offset: start,
                        length: end - start + 1,
                    };
                    response
                }
                range::RangeOutcome::Unsatisfiable => Response::new(Status::RANGE_NOT_SATISFIABLE)
                    .header("Content-Range", format!("bytes */{size}")),
            }
        }
        "/stream" => {
            let (sender, receiver) = tokio::sync::mpsc::channel(1);
            tokio::spawn(async move {
                for index in 0..3 {
                    if sender
                        .send(format!("event {index}\n").into_bytes())
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
            let mut response =
                Response::new(Status::OK).header("Content-Type", "text/event-stream");
            response.body = Body::Stream {
                chunks: receiver,
                length: None,
            };
            response
        }
        "/close" => {
            let mut response = Response::new(Status::OK).text("bye");
            response.close = true;
            response
        }
        _ if !request.body.is_empty() => {
            Response::new(Status::OK).bytes("application/octet-stream", request.body.clone())
        }
        path => Response::new(Status::OK).text(format!("{} {path}", request.method.as_str())),
    }
}

/// A started test server and the media file it serves.
struct Fixture {
    /// The running server.
    server: RunningServer,
    /// Keeps the temporary directory alive.
    _dir: tempfile::TempDir,
}

impl Fixture {
    /// Starts a server on an ephemeral loopback port with a 1000-byte file and small limits.
    fn start(config: ServerConfig) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("media.mp4");
        let mut file = std::fs::File::create(&path).unwrap();
        let content: Vec<u8> = (0..1000_u32)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        file.write_all(&content).unwrap();
        let path = Arc::new(path);
        let server = start(
            config,
            &["127.0.0.1:0".parse().unwrap()],
            &Arc::new(move |request: Request| {
                let response = handler(&request, &path);
                async move { response }
            }),
        )
        .unwrap();
        Self { server, _dir: dir }
    }

    /// The server's address.
    fn addr(&self) -> SocketAddr {
        self.server.local_addrs()[0]
    }
}

/// Small limits so the limit tests stay fast.
fn small_config() -> ServerConfig {
    ServerConfig {
        max_header_bytes: 1024,
        max_body_bytes: 64,
        request_timeout: Duration::from_secs(2),
        ..ServerConfig::default()
    }
}

/// A test client connection that keeps bytes read past the end of a response, so
/// pipelined responses arriving in one read are not lost.
struct Client {
    /// The connection.
    stream: TcpStream,
    /// Bytes received but not yet consumed.
    pending: Vec<u8>,
}

impl Client {
    /// Connects to the server.
    async fn connect(addr: SocketAddr) -> Self {
        Self {
            stream: TcpStream::connect(addr).await.unwrap(),
            pending: Vec::new(),
        }
    }

    /// Sends raw bytes.
    async fn send(&mut self, raw: &[u8]) {
        self.stream.write_all(raw).await.unwrap();
    }

    /// Reads more bytes into `pending`; returns how many arrived (0 at end of stream).
    async fn fill(&mut self) -> usize {
        let mut chunk = [0_u8; 4096];
        let read = self.stream.read(&mut chunk).await.unwrap_or(0);
        self.pending.extend_from_slice(&chunk[..read]);
        read
    }

    /// Reads one response: the head text and exactly the body announced by
    /// `Content-Length`, or (no length) everything until the connection closes.
    async fn response(&mut self) -> (String, Vec<u8>) {
        let head_end = loop {
            if let Some(index) = self.pending.windows(4).position(|w| w == b"\r\n\r\n") {
                break index + 4;
            }
            assert!(
                self.fill().await > 0,
                "connection closed before the response head"
            );
        };
        let head = String::from_utf8(self.pending.drain(..head_end).collect()).unwrap();
        let length = head.lines().find_map(|line| {
            line.strip_prefix("Content-Length: ")
                .map(|v| v.trim().parse::<usize>().unwrap())
        });
        let body = match length {
            Some(length) => {
                while self.pending.len() < length {
                    assert!(self.fill().await > 0, "connection closed inside the body");
                }
                self.pending.drain(..length).collect()
            }
            // 1xx, 204 and 304 never have a body.
            None if head.starts_with("HTTP/1.1 1")
                || head.starts_with("HTTP/1.1 204")
                || head.starts_with("HTTP/1.1 304") =>
            {
                Vec::new()
            }
            None => {
                while self.fill().await > 0 {}
                std::mem::take(&mut self.pending)
            }
        };
        (head, body)
    }

    /// Asserts that the server has closed the connection.
    async fn assert_closed(&mut self) {
        let mut byte = [0_u8; 1];
        let read = tokio::time::timeout(Duration::from_secs(2), self.stream.read(&mut byte))
            .await
            .unwrap();
        assert!(matches!(read, Ok(0) | Err(_)), "connection still open");
    }
}

/// Sends raw bytes on a new connection and reads one response.
async fn exchange(addr: SocketAddr, raw: &[u8]) -> (String, Vec<u8>) {
    let mut client = Client::connect(addr).await;
    client.send(raw).await;
    client.response().await
}

/// A GET gets status, standard headers and the body.
#[tokio::test]
async fn simple_get() {
    let fixture = Fixture::start(small_config());
    let (head, body) = exchange(
        fixture.addr(),
        b"GET /hello?x=1 HTTP/1.1\r\nHost: a\r\n\r\n",
    )
    .await;
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.contains("\r\nDate: ") && head.contains("\r\nServer: QuickShow\r\n"));
    assert!(head.contains("\r\nConnection: keep-alive\r\n"));
    assert_eq!(body, b"GET /hello");
    fixture.server.stop().await;
}

/// Several requests share one kept-alive connection, including pipelined ones.
#[tokio::test]
async fn keep_alive_and_pipelining() {
    let fixture = Fixture::start(small_config());
    let mut client = Client::connect(fixture.addr()).await;
    client
        .send(b"GET /one HTTP/1.1\r\nHost: a\r\n\r\nGET /two HTTP/1.1\r\nHost: a\r\n\r\n")
        .await;
    assert_eq!(client.response().await.1, b"GET /one");
    assert_eq!(client.response().await.1, b"GET /two");
    client.send(b"GET /three HTTP/1.1\r\nHost: a\r\n\r\n").await;
    assert_eq!(client.response().await.1, b"GET /three");
    fixture.server.stop().await;
}

/// `Connection: close`, HTTP/1.0 and a handler's close request all end the connection.
#[tokio::test]
async fn connection_close_is_honoured() {
    let fixture = Fixture::start(small_config());
    for raw in [
        &b"GET / HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n"[..],
        b"GET / HTTP/1.0\r\n\r\n",
        b"GET /close HTTP/1.1\r\nHost: a\r\n\r\n",
    ] {
        let mut client = Client::connect(fixture.addr()).await;
        client.send(raw).await;
        let (head, _) = client.response().await;
        assert!(head.contains("\r\nConnection: close\r\n"), "{head}");
        client.assert_closed().await;
    }
    fixture.server.stop().await;
}

/// HEAD announces the length but sends no body.
#[tokio::test]
async fn head_has_no_body() {
    let fixture = Fixture::start(small_config());
    let mut client = Client::connect(fixture.addr()).await;
    client
        .send(b"HEAD /file HTTP/1.1\r\nHost: a\r\n\r\nGET /after HTTP/1.1\r\nHost: a\r\n\r\n")
        .await;
    while !String::from_utf8_lossy(&client.pending).contains("GET /after") {
        assert!(client.fill().await > 0);
    }
    let received = std::mem::take(&mut client.pending);
    let text = String::from_utf8_lossy(&received);
    let first = text.split("HTTP/1.1 200 OK").nth(1).unwrap();
    assert!(first.contains("Content-Length: 1000"));
    assert!(
        first.ends_with("\r\n\r\n"),
        "no body bytes after the HEAD response head"
    );
    fixture.server.stop().await;
}

/// Whole files, byte ranges and unsatisfiable ranges.
#[tokio::test]
async fn file_ranges() {
    let fixture = Fixture::start(small_config());
    let (head, body) = exchange(fixture.addr(), b"GET /file HTTP/1.1\r\nHost: a\r\n\r\n").await;
    assert!(head.contains("Content-Length: 1000"));
    assert_eq!(body.len(), 1000);
    assert_eq!(body[255], 4);

    let (head, body) = exchange(
        fixture.addr(),
        b"GET /file HTTP/1.1\r\nHost: a\r\nRange: bytes=990-\r\n\r\n",
    )
    .await;
    assert!(head.starts_with("HTTP/1.1 206 Partial Content"));
    assert!(head.contains("Content-Range: bytes 990-999/1000"));
    assert_eq!(
        body,
        (990..1000_u32)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect::<Vec<_>>()
    );

    let (head, body) = exchange(
        fixture.addr(),
        b"GET /file HTTP/1.1\r\nHost: a\r\nRange: bytes=1000-\r\n\r\n",
    )
    .await;
    assert!(head.starts_with("HTTP/1.1 416"));
    assert!(head.contains("Content-Range: bytes */1000"));
    assert_eq!(body, b"");
    fixture.server.stop().await;
}

/// Malformed requests and broken limits get their status, then the connection closes.
#[tokio::test]
async fn bad_requests_and_limits() {
    let fixture = Fixture::start(small_config());
    let long_header = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(2000));
    let cases: [(&[u8], &str); 6] = [
        (b"NONSENSE\r\n\r\n", "400"),
        (b"GET / HTTP/2.0\r\n\r\n", "505"),
        (long_header.as_bytes(), "431"),
        (b"POST / HTTP/1.1\r\nContent-Length: 999\r\n\r\n", "413"),
        (
            b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            "501",
        ),
        (
            b"POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab",
            "400",
        ),
    ];
    for (raw, status) in cases {
        let mut client = Client::connect(fixture.addr()).await;
        client.send(raw).await;
        let (head, _) = client.response().await;
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status} ")),
            "expected {status}: {head}"
        );
        client.assert_closed().await;
    }
    fixture.server.stop().await;
}

/// Request bodies are read by length; `Expect: 100-continue` gets the interim response.
#[tokio::test]
async fn bodies_and_continue() {
    let fixture = Fixture::start(small_config());
    let (_, body) = exchange(
        fixture.addr(),
        b"POST /echo HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello",
    )
    .await;
    assert_eq!(body, b"hello");

    let mut client = Client::connect(fixture.addr()).await;
    client
        .send(b"POST /echo HTTP/1.1\r\nContent-Length: 3\r\nExpect: 100-continue\r\n\r\n")
        .await;
    let (interim, _) = client.response().await;
    assert!(interim.starts_with("HTTP/1.1 100 Continue"));
    client.send(b"abc").await;
    assert_eq!(client.response().await.1, b"abc");
    fixture.server.stop().await;
}

/// Streams without a known length use chunked coding on a kept-alive HTTP/1.1
/// connection, and are sent raw (ended by closing) when the connection closes anyway.
#[tokio::test]
async fn streams_chunked_or_raw() {
    let fixture = Fixture::start(small_config());
    let mut client = Client::connect(fixture.addr()).await;
    client
        .send(b"GET /stream HTTP/1.1\r\nHost: a\r\n\r\n")
        .await;
    while !client.pending.ends_with(b"0\r\n\r\n") {
        assert!(client.fill().await > 0);
    }
    let raw = std::mem::take(&mut client.pending);
    let text = String::from_utf8(raw).unwrap();
    assert!(text.contains("Transfer-Encoding: chunked\r\n"), "{text}");
    assert!(
        text.ends_with("8\r\nevent 0\n\r\n8\r\nevent 1\n\r\n8\r\nevent 2\n\r\n0\r\n\r\n"),
        "{text}"
    );
    // The connection is still usable afterwards.
    client.send(b"GET /next HTTP/1.1\r\nHost: a\r\n\r\n").await;
    assert_eq!(client.response().await.1, b"GET /next");

    let (head, body) = exchange(fixture.addr(), b"GET /stream HTTP/1.0\r\n\r\n").await;
    assert!(
        !head.contains("Transfer-Encoding") && head.contains("Connection: close"),
        "{head}"
    );
    assert_eq!(body, b"event 0\nevent 1\nevent 2\n");
    fixture.server.stop().await;
}

/// The peer filter drops connections without a response.
#[tokio::test]
async fn peer_filter_rejects() {
    let config = ServerConfig {
        accept_peer: Arc::new(|_| false),
        ..small_config()
    };
    let fixture = Fixture::start(config);
    let mut client = Client::connect(fixture.addr()).await;
    let _ = client.stream.write_all(b"GET / HTTP/1.1\r\n\r\n").await;
    client.assert_closed().await;
    fixture.server.stop().await;
}

/// Stopping closes open connections and releases the port for an immediate restart.
#[tokio::test]
async fn stop_releases_everything() {
    let fixture = Fixture::start(small_config());
    let addr = fixture.addr();
    let mut idle = Client::connect(addr).await;
    idle.send(b"GET / HTTP/1.1\r\nHost: a\r\n\r\n").await;
    idle.response().await;
    fixture.server.stop().await;
    idle.assert_closed().await;

    let restarted = start(
        small_config(),
        &[addr],
        &Arc::new(|_request: Request| async { Response::new(Status::NO_CONTENT) }),
    )
    .unwrap();
    let (head, _) = exchange(addr, b"GET / HTTP/1.1\r\nHost: a\r\n\r\n").await;
    assert!(head.starts_with("HTTP/1.1 204"));
    restarted.stop().await;
}

/// Many clients at once are all served.
#[tokio::test]
async fn concurrent_clients() {
    let fixture = Fixture::start(small_config());
    let addr = fixture.addr();
    let clients: Vec<_> = (0..32)
        .map(|index| {
            tokio::spawn(async move {
                let raw = format!("GET /client{index} HTTP/1.1\r\nHost: a\r\n\r\n");
                exchange(addr, raw.as_bytes()).await.1
            })
        })
        .collect();
    for (index, client) in clients.into_iter().enumerate() {
        assert_eq!(
            client.await.unwrap(),
            format!("GET /client{index}").into_bytes()
        );
    }
    fixture.server.stop().await;
}
