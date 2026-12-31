//! The HTTP/1.1 server: listening sockets, connections, keep-alive and response writing.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use socket2::{Domain, Protocol, Socket, Type};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::date;
use crate::request::{ParseError, Request, RequestHead, Version, parse_head, split_target};
use crate::response::{Body, Response, Source, Status};

/// Produces a response for each request.
///
/// Implemented by the server's router; closures `Fn(Request) -> impl Future<Output =
/// Response>` implement it too, which keeps tests short.
pub trait Handler: Send + Sync + 'static {
    /// Handles one request.
    fn handle(&self, request: Request) -> impl Future<Output = Response> + Send;
}

impl<F, Fut> Handler for F
where
    F: Fn(Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Response> + Send,
{
    /// Calls the closure.
    fn handle(&self, request: Request) -> impl Future<Output = Response> + Send {
        self(request)
    }
}

/// Decides whether a connection from a peer address is accepted.
pub type PeerFilter = Arc<dyn Fn(&SocketAddr) -> bool + Send + Sync>;

/// Server limits and identity.
#[derive(Clone)]
pub struct ServerConfig {
    /// Largest request header section (431 above). Default: 64 KiB.
    pub max_header_bytes: usize,
    /// Largest request body (413 above). Default: 1 MiB.
    pub max_body_bytes: usize,
    /// Time allowed to receive a request's head (and to idle on a kept-alive connection)
    /// and body. Default: 30 s.
    pub request_timeout: Duration,
    /// Most connections served at once; further clients wait in the listen backlog.
    /// Default: 512.
    pub max_connections: usize,
    /// The `Server` header value added to every response.
    pub server_name: String,
    /// Which peers may connect; rejected connections are closed without a response.
    pub accept_peer: PeerFilter,
}

impl Default for ServerConfig {
    /// 64 KiB headers, 1 MiB bodies, 30 s timeouts, 512 connections, everyone accepted.
    fn default() -> Self {
        Self {
            max_header_bytes: 64 * 1024,
            max_body_bytes: 1024 * 1024,
            request_timeout: Duration::from_secs(30),
            max_connections: 512,
            server_name: "QuickAV".to_owned(),
            accept_peer: Arc::new(|_| true),
        }
    }
}

/// Size of the buffer used to stream files.
const FILE_CHUNK: usize = 256 * 1024;

/// Creates a listening socket with address reuse; IPv6 sockets are IPv6-only so the IPv4
/// and IPv6 listeners behave the same on Linux, FreeBSD and macOS.
fn bind_listener(address: SocketAddr) -> io::Result<TcpListener> {
    let domain = if address.is_ipv6() {
        Domain::IPV6
    } else {
        Domain::IPV4
    };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    if address.is_ipv6() {
        socket.set_only_v6(true)?;
    }
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    socket.listen(1024)?;
    TcpListener::from_std(socket.into())
}

/// A started server; dropping it without [`stop`](Self::stop) leaves the tasks running
/// until the runtime ends.
pub struct RunningServer {
    /// The bound addresses (with the real port when 0 was requested).
    local_addrs: Vec<SocketAddr>,
    /// Signals the accept loops to stop.
    shutdown: watch::Sender<bool>,
    /// The accept-loop tasks.
    tasks: Vec<JoinHandle<()>>,
}

impl RunningServer {
    /// Returns the addresses the server listens on.
    #[must_use]
    pub fn local_addrs(&self) -> &[SocketAddr] {
        &self.local_addrs
    }

    /// Stops accepting, aborts every open connection (including long-lived streams) and
    /// releases the listening sockets. Returns when everything has ended.
    pub async fn stop(self) {
        let _ = self.shutdown.send(true);
        for task in self.tasks {
            let _ = task.await;
        }
    }
}

/// Binds every address and starts serving with `handler`.
///
/// # Errors
///
/// Fails when any address cannot be bound (e.g. the port is in use) — startup fails hard.
pub fn start<H: Handler>(
    config: ServerConfig,
    addresses: &[SocketAddr],
    handler: &Arc<H>,
) -> io::Result<RunningServer> {
    let listeners = addresses
        .iter()
        .map(|&address| bind_listener(address))
        .collect::<io::Result<Vec<_>>>()?;
    let local_addrs = listeners
        .iter()
        .map(TcpListener::local_addr)
        .collect::<io::Result<Vec<_>>>()?;
    let (shutdown, _) = watch::channel(false);
    let config = Arc::new(config);
    let permits = Arc::new(Semaphore::new(config.max_connections.max(1)));
    let tasks = listeners
        .into_iter()
        .map(|listener| {
            tokio::spawn(accept_loop(
                listener,
                Arc::clone(&config),
                Arc::clone(handler),
                Arc::clone(&permits),
                shutdown.subscribe(),
            ))
        })
        .collect();
    Ok(RunningServer {
        local_addrs,
        shutdown,
        tasks,
    })
}

/// Accepts connections until shutdown, then aborts the remaining ones.
async fn accept_loop<H: Handler>(
    listener: TcpListener,
    config: Arc<ServerConfig>,
    handler: Arc<H>,
    permits: Arc<Semaphore>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut connections = JoinSet::new();
    loop {
        let permit = tokio::select! {
            _ = shutdown.changed() => break,
            permit = Arc::clone(&permits).acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => break,
            },
        };
        let accepted = tokio::select! {
            _ = shutdown.changed() => break,
            accepted = listener.accept() => accepted,
        };
        let Ok((stream, peer)) = accepted else {
            // Out of file descriptors or a transient error: back off briefly.
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        if !(config.accept_peer)(&peer) {
            continue; // dropping the stream closes it
        }
        let (config, handler) = (Arc::clone(&config), Arc::clone(&handler));
        connections.spawn(async move {
            let _permit = permit;
            let _ = serve_connection(stream, peer, &config, handler.as_ref()).await;
        });
        while connections.try_join_next().is_some() {}
    }
    connections.shutdown().await;
}

/// What to do after a request head has been read.
enum Next {
    /// A complete request is ready.
    Request(Box<Request>),
    /// The client closed the connection between requests.
    Closed,
}

/// Serves one connection: requests are handled one after another until either side
/// closes it.
async fn serve_connection<H: Handler>(
    mut stream: TcpStream,
    peer: SocketAddr,
    config: &ServerConfig,
    handler: &H,
) -> io::Result<()> {
    let _ = stream.set_nodelay(true);
    let local = stream.local_addr()?;
    let mut buffer: Vec<u8> = Vec::with_capacity(4096);
    loop {
        let request = match read_request(&mut stream, &mut buffer, peer, local, config).await {
            Ok(Next::Request(request)) => request,
            Ok(Next::Closed) => return Ok(()),
            Err(status) => {
                let mut response = Response::error(status);
                response.close = true;
                write_response(&mut stream, response, false, false, config).await?;
                return stream.shutdown().await;
            }
        };
        let head_only = request.method == crate::Method::Head;
        let version = request.version;
        let keep_alive = request.wants_keep_alive();
        let response = handler.handle(*request).await;
        let keep_alive = keep_alive
            && !response.close
            && (version == Version::Http11 || response.body.known_length().is_some());
        write_response(&mut stream, response, head_only, keep_alive, config).await?;
        if !keep_alive {
            return stream.shutdown().await;
        }
    }
}

/// Reads one request (head and body) from the connection.
///
/// Errors carry the status to answer with before closing.
async fn read_request(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    peer: SocketAddr,
    local: SocketAddr,
    config: &ServerConfig,
) -> Result<Next, Status> {
    let deadline = tokio::time::Instant::now() + config.request_timeout;
    let (head, used) = loop {
        match parse_head(buffer, config.max_header_bytes) {
            Ok(Some(parsed)) => break parsed,
            Ok(None) => {}
            Err(ParseError::Malformed) => return Err(Status::BAD_REQUEST),
            Err(ParseError::HeadersTooLarge) => return Err(Status::HEADERS_TOO_LARGE),
            Err(ParseError::UnsupportedVersion) => return Err(Status::VERSION_NOT_SUPPORTED),
        }
        match read_more(stream, buffer, deadline).await {
            Ok(0) if buffer.iter().all(u8::is_ascii_whitespace) => return Ok(Next::Closed),
            Ok(0) | Err(_) => return Ok(Next::Closed),
            Ok(_) => {}
        }
    };
    buffer.drain(..used);
    let length = body_length(&head, config)?;
    if length > 0 && head.headers.has_token("expect", "100-continue") {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
    }
    while buffer.len() < length {
        match read_more(stream, buffer, deadline).await {
            Ok(0) | Err(_) => return Ok(Next::Closed),
            Ok(_) => {}
        }
    }
    let body: Vec<u8> = buffer.drain(..length).collect();
    let (path, query) = split_target(&head.target);
    Ok(Next::Request(Box::new(Request {
        method: head.method,
        target: head.target,
        path,
        query,
        version: head.version,
        headers: head.headers,
        body,
        peer,
        local,
    })))
}

/// Determines the request body length from the headers.
///
/// Chunked request bodies are refused (501): no QuickAV client sends them, and refusing
/// `Transfer-Encoding` closes the door on request-smuggling ambiguities.
fn body_length(head: &RequestHead, config: &ServerConfig) -> Result<usize, Status> {
    if head.headers.contains("transfer-encoding") {
        return Err(Status::NOT_IMPLEMENTED);
    }
    let lengths: Vec<&str> = head
        .headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.trim())
        .collect();
    let Some(first) = lengths.first() else {
        return Ok(0);
    };
    if lengths.iter().any(|other| other != first)
        || !first.bytes().all(|b| b.is_ascii_digit())
        || first.is_empty()
    {
        return Err(Status::BAD_REQUEST);
    }
    let length: usize = first.parse().map_err(|_| Status::CONTENT_TOO_LARGE)?;
    if length > config.max_body_bytes {
        return Err(Status::CONTENT_TOO_LARGE);
    }
    Ok(length)
}

/// Reads more bytes into the buffer, failing at the deadline.
async fn read_more(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    deadline: tokio::time::Instant,
) -> io::Result<usize> {
    let mut chunk = [0_u8; 8192];
    let read = tokio::time::timeout_at(deadline, stream.read(&mut chunk))
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    buffer.extend_from_slice(&chunk[..read]);
    Ok(read)
}

/// Writes a response. `head_only` omits the body (HEAD); `keep_alive` decides the
/// `Connection` header.
async fn write_response(
    stream: &mut TcpStream,
    mut response: Response,
    head_only: bool,
    keep_alive: bool,
    config: &ServerConfig,
) -> io::Result<()> {
    let headers = &mut response.headers;
    if !headers.contains("date") {
        headers.set("Date", date::format(SystemTime::now()));
    }
    if !headers.contains("server") {
        headers.set("Server", config.server_name.clone());
    }
    let forbids_body = response.status.forbids_body();
    let chunked = !forbids_body && response.body.known_length().is_none() && keep_alive;
    if !forbids_body {
        match response.body.known_length() {
            Some(length) => headers.set("Content-Length", length.to_string()),
            None if chunked => headers.set("Transfer-Encoding", "chunked"),
            None => {}
        }
    }
    headers.set(
        "Connection",
        if keep_alive { "keep-alive" } else { "close" },
    );

    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status.0,
        response.status.reason()
    );
    for (name, value) in response.headers.iter() {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if head_only || forbids_body {
        return stream.flush().await;
    }
    match response.body {
        Body::Empty => {}
        Body::Bytes(bytes) => stream.write_all(&bytes).await?,
        Body::File {
            file,
            offset,
            length,
        } => write_file(stream, file, offset, length).await?,
        Body::Source {
            source,
            offset,
            length,
        } => write_source(stream, source, offset, length).await?,
        Body::Stream { mut chunks, .. } => {
            while let Some(chunk) = chunks.recv().await {
                if chunk.is_empty() {
                    continue;
                }
                if chunked {
                    stream
                        .write_all(format!("{:X}\r\n", chunk.len()).as_bytes())
                        .await?;
                    stream.write_all(&chunk).await?;
                    stream.write_all(b"\r\n").await?;
                } else {
                    stream.write_all(&chunk).await?;
                }
                stream.flush().await?;
            }
            if chunked {
                stream.write_all(b"0\r\n\r\n").await?;
            }
        }
    }
    stream.flush().await
}

/// Streams `length` bytes of `source` from `offset`, one chunk at a time like
/// [`write_file`].
async fn write_source(
    stream: &mut TcpStream,
    source: Source,
    mut offset: u64,
    length: u64,
) -> io::Result<()> {
    let end = offset + length;
    let mut chunk = vec![0_u8; FILE_CHUNK];
    while offset < end {
        let size = usize::try_from(end - offset)
            .unwrap_or(FILE_CHUNK)
            .min(FILE_CHUNK);
        chunk.truncate(size);
        let source = source.clone();
        chunk = tokio::task::spawn_blocking(move || {
            source.read_exact_at(&mut chunk, offset)?;
            Ok::<_, io::Error>(chunk)
        })
        .await
        .map_err(io::Error::other)??;
        stream.write_all(&chunk).await?;
        offset += size as u64;
    }
    Ok(())
}

/// Streams `length` bytes of `file` from `offset`. Reads and writes alternate, so a slow
/// client throttles the disk reads and memory stays at one chunk.
async fn write_file(
    stream: &mut TcpStream,
    file: std::fs::File,
    offset: u64,
    length: u64,
) -> io::Result<()> {
    let mut file = tokio::fs::File::from_std(file);
    file.seek(io::SeekFrom::Start(offset)).await?;
    let mut remaining = length;
    let mut chunk = vec![0_u8; FILE_CHUNK];
    while remaining > 0 {
        let want = usize::try_from(remaining)
            .unwrap_or(FILE_CHUNK)
            .min(FILE_CHUNK);
        let read = file.read(&mut chunk[..want]).await?;
        if read == 0 {
            // The file shrank while being served; the response cannot be completed.
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        stream.write_all(&chunk[..read]).await?;
        remaining -= read as u64;
    }
    Ok(())
}
