//! DLNA over real sockets with the media fixtures.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a panic is the test failure"
)]

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use quickshow_dlna::xml::parse_soap;
use quickshow_dlna::{Dlna, DlnaConfig, Ssdp, SsdpConfig};
use quickshow_http::{Request, RunningServer, ServerConfig, start};
use quickshow_library::{Library, LibraryOptions, OsFileSystem, SystemClock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

/// A running DLNA server over a temporary library.
struct Fixture {
    /// The HTTP server.
    server: RunningServer,
    /// The DLNA endpoints (to trigger events).
    dlna: Arc<Dlna>,
    /// The library.
    library: Arc<Library>,
    /// The media folder.
    media: std::path::PathBuf,
    /// Keeps the directory alive.
    _dir: tempfile::TempDir,
}

impl Fixture {
    /// Starts DLNA with a movie, a show episode and an album track.
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let media = std::fs::canonicalize(dir.path()).unwrap().join("media");
        std::fs::create_dir(&media).unwrap();
        for name in [
            "movie_h264_aac.mp4",
            "show_episode_hevc.mp4",
            "music_alac.m4a",
        ] {
            let source = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../quickshow-media/tests/fixtures")
                .join(name);
            std::fs::copy(source, media.join(name)).unwrap();
        }
        let library = Arc::new(
            Library::open(
                &dir.path().join("library.db"),
                vec![media.clone()],
                Arc::new(OsFileSystem),
                Arc::new(SystemClock),
                LibraryOptions::default(),
            )
            .unwrap(),
        );
        library.scan_all().unwrap();
        let dlna = Arc::new(Dlna::new(
            Arc::clone(&library),
            DlnaConfig {
                name: "Test DLNA".into(),
                udn: "01234567-89ab-cdef-0123-456789abcdef".into(),
                version: "0.1.0".into(),
            },
        ));
        let handler_dlna = Arc::clone(&dlna);
        let handler = Arc::new(move |request: Request| {
            let dlna = Arc::clone(&handler_dlna);
            async move { dlna.handle(request).await }
        });
        let server = start(
            ServerConfig::default(),
            &["127.0.0.1:0".parse().unwrap()],
            &handler,
        )
        .unwrap();
        Self {
            server,
            dlna,
            library,
            media,
            _dir: dir,
        }
    }

    /// The server address.
    fn addr(&self) -> SocketAddr {
        self.server.local_addrs()[0]
    }
}

/// Sends a raw request and returns (head, body).
async fn raw(addr: SocketAddr, request: &str) -> (String, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let text = String::from_utf8_lossy(&response).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head.to_owned(), body.to_owned())
}

/// Calls a SOAP action and returns (status line, parsed response arguments).
async fn soap(
    addr: SocketAddr,
    service: &str,
    action: &str,
    arguments: &[(&str, &str)],
) -> (String, Vec<(String, String)>) {
    let mut body = String::new();
    for (name, value) in arguments {
        let _ = write!(body, "<{name}>{value}</{name}>");
    }
    let envelope = format!(
        r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:{action} xmlns:u="urn:schemas-upnp-org:service:{service}:1">{body}</u:{action}></s:Body></s:Envelope>"#
    );
    let path = if service == "ContentDirectory" {
        "/dlna/cds/control"
    } else {
        "/dlna/cms/control"
    };
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPACTION: \"urn:schemas-upnp-org:service:{service}:1#{action}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{envelope}",
        envelope.len()
    );
    let (head, body) = raw(addr, &request).await;
    let parsed = parse_soap(&body)
        .map(|call| call.arguments)
        .unwrap_or_default();
    (head.lines().next().unwrap_or_default().to_owned(), parsed)
}

/// Browses and returns the DIDL result, `NumberReturned` and `TotalMatches`.
async fn browse(addr: SocketAddr, id: &str, flag: &str) -> (String, u32, u32) {
    let (status, values) = soap(
        addr,
        "ContentDirectory",
        "Browse",
        &[
            ("ObjectID", id),
            ("BrowseFlag", flag),
            ("Filter", "*"),
            ("StartingIndex", "0"),
            ("RequestedCount", "0"),
            ("SortCriteria", ""),
        ],
    )
    .await;
    assert!(status.contains("200"), "{status} for {id}");
    let value = |name: &str| {
        values
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .unwrap()
    };
    (
        value("Result"),
        value("NumberReturned").parse().unwrap(),
        value("TotalMatches").parse().unwrap(),
    )
}

/// Finds the first `id="…"` of an element kind in a DIDL document.
fn first_id(didl: &str, element: &str) -> String {
    let start = didl.find(&format!("<{element} id=\"")).unwrap() + element.len() + 6;
    let end = didl[start..].find('"').unwrap();
    quickshow_dlna::xml::unescape(&didl[start..start + end])
}

/// Description and service descriptions.
#[tokio::test]
async fn descriptions() {
    let fixture = Fixture::start();
    let (head, body) = raw(
        fixture.addr(),
        "GET /dlna/description.xml HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(head.contains("text/xml"));
    assert!(
        body.contains("<friendlyName>Test DLNA</friendlyName>") && body.contains("MediaServer:1")
    );
    let (_, scpd) = raw(
        fixture.addr(),
        "GET /dlna/cds.xml HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(scpd.contains("<name>Browse</name>"));
    fixture.server.stop().await;
}

/// Browsing the tree: root, categories, show → season → episode, music → album → track,
/// metadata, and errors.
#[tokio::test]
async fn browse_tree() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let (root, returned, total) = browse(addr, "0", "BrowseDirectChildren").await;
    assert_eq!((returned, total), (5, 5));
    assert!(
        root.contains(r#"<container id="movies" parentID="0""#)
            && root.contains("childCount=\"1\"")
    );

    let (movies, ..) = browse(addr, "movies", "BrowseDirectChildren").await;
    assert!(movies.contains("<dc:title>Test Movie</dc:title>"));
    assert!(movies.contains("object.item.videoItem.movie"));
    assert!(movies.contains(r#"protocolInfo="http-get:*:video/mp4:DLNA.ORG_OP=01;DLNA.ORG_CI=0"#));
    assert!(movies.contains(&format!("http://{addr}/dlna/media/")));
    assert!(movies.contains(r#"duration="0:00:02""#) && movies.contains(r#"resolution="320x180""#));
    let item = first_id(&movies, "item");
    let (metadata, returned, _) = browse(addr, &item, "BrowseMetadata").await;
    assert_eq!(returned, 1);
    assert!(metadata.contains("Test Movie"));

    let (shows, ..) = browse(addr, "shows", "BrowseDirectChildren").await;
    let show = first_id(&shows, "container");
    assert_eq!(show, "s/Test Show");
    let (seasons, ..) = browse(addr, &show, "BrowseDirectChildren").await;
    let season = first_id(&seasons, "container");
    let (episodes, ..) = browse(addr, &season, "BrowseDirectChildren").await;
    assert!(
        episodes.contains("Pilot, part 2")
            && episodes.contains("<upnp:episodeNumber>5</upnp:episodeNumber>")
    );

    let (music, ..) = browse(addr, "music", "BrowseDirectChildren").await;
    assert!(music.contains(r#"id="albums""#) && music.contains(r#"id="artists""#));
    let (albums, ..) = browse(addr, "albums", "BrowseDirectChildren").await;
    assert!(
        albums.contains("object.container.album.musicAlbum")
            && albums.contains("<upnp:artist>Test Artist</upnp:artist>")
    );
    let album = first_id(&albums, "container");
    let (tracks, ..) = browse(addr, &album, "BrowseDirectChildren").await;
    assert!(tracks.contains("object.item.audioItem.musicTrack") && tracks.contains("audio/mp4"));
    assert!(tracks.contains("<upnp:albumArtURI>"));

    let (status, values) = soap(
        addr,
        "ContentDirectory",
        "Browse",
        &[("ObjectID", "nope"), ("BrowseFlag", "BrowseMetadata")],
    )
    .await;
    assert!(status.contains("500"), "{status}");
    assert!(
        values
            .iter()
            .any(|(name, value)| name == "faultstring" && value == "UPnPError")
    );
    let (status, _) = soap(addr, "ContentDirectory", "Destroy", &[]).await;
    assert!(status.contains("500"));
    let (_, values) = soap(addr, "ContentDirectory", "GetSortCapabilities", &[]).await;
    assert_eq!(values, [("SortCaps".to_owned(), "dc:title".to_owned())]);
    let (_, values) = soap(addr, "ConnectionManager", "GetProtocolInfo", &[]).await;
    assert!(values[0].1.contains("video/mp4"));
    fixture.server.stop().await;
}

/// Media streams carry DLNA headers and honour ranges; locked items are invisible.
#[tokio::test]
async fn media_and_locks() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let (movies, ..) = browse(addr, "movies", "BrowseDirectChildren").await;
    let id = first_id(&movies, "item")
        .trim_start_matches("i/")
        .to_owned();
    let (head, body) = raw(addr, &format!("GET /dlna/media/{id} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=0-9\r\nConnection: close\r\n\r\n")).await;
    assert!(head.starts_with("HTTP/1.1 206"));
    assert!(
        head.contains("transferMode.dlna.org: Streaming")
            && head.contains("contentFeatures.dlna.org: DLNA.ORG_OP=01")
    );
    assert_eq!(body.len(), 10);

    fixture.library.set_pin(Some("2468")).unwrap();
    fixture.library.set_lock_explicit(false).unwrap();
    fixture.library.add_lock(&fixture.media).unwrap();
    let (_, returned, _) = browse(addr, "movies", "BrowseDirectChildren").await;
    assert_eq!(returned, 0);
    let (head, _) = raw(
        addr,
        &format!("GET /dlna/media/{id} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(head.starts_with("HTTP/1.1 404"));
    fixture.server.stop().await;
}

/// Reads one NOTIFY from a subscriber listener and returns its text.
async fn receive_notify(listener: &TcpListener) -> String {
    let (mut stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("notify in time")
        .unwrap();
    let mut buffer = vec![0_u8; 8192];
    let mut text = String::new();
    while !text.contains("</e:propertyset>") {
        let read = stream.read(&mut buffer).await.unwrap();
        assert!(read > 0);
        text.push_str(&String::from_utf8_lossy(&buffer[..read]));
    }
    stream
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
        .await
        .unwrap();
    text
}

/// GENA: subscribe with a callback on the subscriber's own address, initial and change
/// events with sequence numbers, renewal, unsubscribe, and refused foreign callbacks.
#[tokio::test]
async fn eventing() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let callback = format!(
        "<http://127.0.0.1:{}/events>",
        listener.local_addr().unwrap().port()
    );
    let (head, _) = raw(
        addr,
        &format!("SUBSCRIBE /dlna/cds/event HTTP/1.1\r\nHost: 127.0.0.1\r\nCALLBACK: {callback}\r\nNT: upnp:event\r\nTIMEOUT: Second-300\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(
        head.starts_with("HTTP/1.1 200") && head.contains("TIMEOUT: Second-300"),
        "{head}"
    );
    let sid = head
        .lines()
        .find_map(|line| line.strip_prefix("SID: "))
        .unwrap()
        .to_owned();

    let initial = receive_notify(&listener).await;
    assert!(
        initial.starts_with("NOTIFY /events HTTP/1.1")
            && initial.contains("SEQ: 0")
            && initial.contains("<SystemUpdateID>3</SystemUpdateID>")
    );
    fixture.dlna.library_changed(4);
    let change = receive_notify(&listener).await;
    assert!(change.contains("SEQ: 1") && change.contains("<SystemUpdateID>4</SystemUpdateID>"));

    let (renewed, _) = raw(addr, &format!("SUBSCRIBE /dlna/cds/event HTTP/1.1\r\nHost: 127.0.0.1\r\nSID: {sid}\r\nTIMEOUT: Second-10\r\nConnection: close\r\n\r\n")).await;
    assert!(renewed.contains("TIMEOUT: Second-60"), "clamped: {renewed}");
    let (gone, _) = raw(addr, &format!("UNSUBSCRIBE /dlna/cds/event HTTP/1.1\r\nHost: 127.0.0.1\r\nSID: {sid}\r\nConnection: close\r\n\r\n")).await;
    assert!(gone.starts_with("HTTP/1.1 200"));
    let (again, _) = raw(addr, &format!("UNSUBSCRIBE /dlna/cds/event HTTP/1.1\r\nHost: 127.0.0.1\r\nSID: {sid}\r\nConnection: close\r\n\r\n")).await;
    assert!(again.starts_with("HTTP/1.1 412"));

    let (foreign, _) = raw(
        addr,
        "SUBSCRIBE /dlna/cds/event HTTP/1.1\r\nHost: 127.0.0.1\r\nCALLBACK: <http://10.9.9.9:80/x>\r\nNT: upnp:event\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(foreign.starts_with("HTTP/1.1 412"));
    fixture.server.stop().await;
}

/// SSDP answers an `M-SEARCH` for every target.
#[tokio::test]
async fn ssdp_search() {
    let ssdp = Ssdp::start(SsdpConfig {
        uuid: "01234567-89ab-cdef-0123-456789abcdef".into(),
        location: "http://127.0.0.1:9393/dlna/description.xml".into(),
        server: "test UPnP/1.0 QuickShow/0.1.0".into(),
        interface: std::net::Ipv4Addr::LOCALHOST,
        port: 0,
        multicast: false,
        accept: Arc::new(|_| true),
    })
    .unwrap();
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let search = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n";
    client
        .send_to(search.as_bytes(), ssdp.local_addr())
        .await
        .unwrap();
    let mut answers = Vec::new();
    let mut buffer = [0_u8; 2048];
    while answers.len() < 5 {
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(3), client.recv_from(&mut buffer))
                .await
                .expect("answers")
                .unwrap();
        answers.push(String::from_utf8_lossy(&buffer[..length]).into_owned());
    }
    assert!(
        answers
            .iter()
            .all(|answer| answer.starts_with("HTTP/1.1 200 OK")
                && answer.contains("LOCATION: http://127.0.0.1:9393/dlna/description.xml"))
    );
    assert!(
        answers
            .iter()
            .any(|answer| answer.contains("ST: urn:schemas-upnp-org:device:MediaServer:1"))
    );
    ssdp.stop().await;
}
