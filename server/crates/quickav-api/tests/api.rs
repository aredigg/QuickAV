//! End-to-end tests of the native API over real sockets, with the media fixtures.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a panic is the test failure"
)]

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use quickav_api::{Api, ApiConfig, Event, EventHub, HostPolicy};
use quickav_http::{Request, RunningServer, ServerConfig, start};
use quickav_library::{Library, LibraryOptions, OsFileSystem, SystemClock};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// A running API over a temporary library.
struct Fixture {
    /// The HTTP server.
    server: RunningServer,
    /// The library (to trigger scans).
    library: Arc<Library>,
    /// The event hub (to publish scan results like the server does).
    events: Arc<EventHub>,
    /// The media folder.
    media: PathBuf,
    /// Keeps the temporary directory alive.
    dir: tempfile::TempDir,
}

/// Copies a media fixture into the test library.
fn copy_fixture(media: &Path, name: &str) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quickav-media/tests/fixtures")
        .join(name);
    std::fs::copy(source, media.join(name)).unwrap();
}

impl Fixture {
    /// Starts the API with the movie, the 8K HDR file and the music fixture.
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let media = std::fs::canonicalize(dir.path()).unwrap().join("media");
        std::fs::create_dir(&media).unwrap();
        for name in [
            "movie_h264_aac.mp4",
            "hdr10_8k_hevc_eac3.mp4",
            "music_alac.m4a",
        ] {
            copy_fixture(&media, name);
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
        let events = Arc::new(EventHub::default());
        let config = ApiConfig {
            name: "Test Server".into(),
            server_id: "test-id".into(),
            hosts: HostPolicy::new(["media.home.arpa".to_owned()]),
            session_expiry: Duration::from_secs(3600),
        };
        let api = Arc::new(Api::new(Arc::clone(&library), Arc::clone(&events), config));
        let handler = Arc::new(move |request: Request| {
            let api = Arc::clone(&api);
            async move { api.handle(request).await }
        });
        let server = start(
            ServerConfig::default(),
            &["127.0.0.1:0".parse().unwrap()],
            &handler,
        )
        .unwrap();
        Self {
            server,
            library,
            events,
            media,
            dir,
        }
    }

    /// The server address.
    fn addr(&self) -> SocketAddr {
        self.server.local_addrs()[0]
    }
}

/// A response as seen by the test client.
struct Reply {
    /// Status code.
    status: u16,
    /// Header section text.
    head: String,
    /// Body bytes.
    body: Vec<u8>,
}

impl Reply {
    /// Parses the body as JSON.
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&self.body)))
    }

    /// Returns a header value.
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    }
}

/// Sends one request (closing the connection) and reads the whole response.
async fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Reply {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let body = body
        .map(|value| serde_json::to_vec(value).unwrap())
        .unwrap_or_default();
    let mut raw = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    if !body.is_empty() {
        let _ = write!(
            raw,
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        );
    }
    for (name, value) in headers {
        let _ = write!(raw, "{name}: {value}\r\n");
    }
    raw.push_str("\r\n");
    stream.write_all(raw.as_bytes()).await.unwrap();
    stream.write_all(&body).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8(response[..split].to_vec()).unwrap();
    let status = head[9..12].parse().unwrap();
    Reply {
        status,
        head,
        body: response[split..].to_vec(),
    }
}

/// Shorthand for a GET.
async fn get(addr: SocketAddr, path: &str, headers: &[(&str, &str)]) -> Reply {
    request(addr, "GET", path, headers, None).await
}

/// Capabilities of a 1080p client with H.264 and AAC only.
fn hd_capabilities() -> Value {
    json!({
        "client": {"name": "Test TV", "platform": "test", "appVersion": "1"},
        "capabilities": {
            "codecs": ["avc1.64000D", "mp4a.40.2", "alac", "tx3g"],
            "videoLimits": {"maxWidth": 1920, "maxHeight": 1080, "maxFrameRate": 60.0}
        }
    })
}

/// Registers the HD client and returns its session token.
async fn register(addr: SocketAddr) -> String {
    let reply = request(
        addr,
        "POST",
        "/api/v1/sessions",
        &[],
        Some(&hd_capabilities()),
    )
    .await;
    assert_eq!(reply.status, 201);
    reply.json()["session"].as_str().unwrap().to_owned()
}

/// Server info and the codec list.
#[tokio::test]
async fn server_info_and_codecs() {
    let fixture = Fixture::start();
    let info = get(fixture.addr(), "/api/v1/server", &[]).await.json();
    assert_eq!(info["name"], "Test Server");
    assert_eq!(info["apiVersion"], 1);
    assert_eq!(info["updateId"], 3);
    let codecs = get(fixture.addr(), "/api/v1/codecs", &[]).await.json();
    let codecs: Vec<&str> = codecs["codecs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert_eq!(
        codecs,
        [
            "alac",
            "avc1.64000D",
            "ec-3",
            "hvc1.2.4.H180.B0",
            "mp4a.40.2"
        ]
    );
    fixture.server.stop().await;
}

/// The Host and JSON guards, unknown endpoints and wrong methods.
#[tokio::test]
async fn guards_and_errors() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(
            b"GET /api/v1/server HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    assert!(
        raw.starts_with("HTTP/1.1 403") && raw.contains("host_not_allowed"),
        "{raw}"
    );

    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"POST /api/v1/profiles HTTP/1.1\r\nHost: media.home.arpa\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
        .await
        .unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    assert!(raw.starts_with("HTTP/1.1 415"), "{raw}");

    assert_eq!(
        get(addr, "/api/v1/nothing", &[]).await.json()["error"],
        "not_found"
    );
    assert_eq!(
        request(addr, "DELETE", "/api/v1/server", &[], None)
            .await
            .status,
        405
    );
    assert_eq!(get(addr, "/api/v1/items/abc", &[]).await.status, 404);
    fixture.server.stop().await;
}

/// Sessions add playability; `playable=only` filters; unknown sessions get 404.
#[tokio::test]
async fn sessions_and_playability() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let token = register(addr).await;
    let session = [("X-QuickAV-Session", token.as_str())];

    let movies = get(addr, "/api/v1/categories/movies/items", &session)
        .await
        .json();
    assert_eq!(movies[0]["title"], "Test Movie");
    assert_eq!(movies[0]["playable"], true);
    let standalone = get(addr, "/api/v1/categories/standalone/items", &session)
        .await
        .json();
    assert_eq!(standalone[0]["playable"], false);
    let filtered = get(
        addr,
        "/api/v1/categories/standalone/items?playable=only",
        &session,
    )
    .await
    .json();
    assert_eq!(filtered, json!([]));
    // Unplayable items are dropped before paging, so pages stay full.
    for limit in [1, 2] {
        let recent = get(
            addr,
            &format!("/api/v1/recent?playable=only&limit={limit}"),
            &session,
        )
        .await
        .json();
        let recent = recent.as_array().unwrap();
        assert_eq!(recent.len(), limit, "limit {limit}");
        assert!(recent.iter().all(|item| item["playable"] == true));
    }
    let second = get(addr, "/api/v1/search?q=t&playable=only&limit=5", &session)
        .await
        .json();
    assert!(
        second
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["playable"] == true)
    );
    let without = get(addr, "/api/v1/categories/standalone/items", &[])
        .await
        .json();
    assert!(without[0].get("playable").is_none());

    let unknown = get(
        addr,
        "/api/v1/categories/movies/items",
        &[("X-QuickAV-Session", "deadbeef")],
    )
    .await;
    assert_eq!(
        (unknown.status, unknown.json()["error"].as_str()),
        (404, Some("unknown_session"))
    );
    assert_eq!(
        request(
            addr,
            "DELETE",
            &format!("/api/v1/sessions/{token}"),
            &[],
            None
        )
        .await
        .status,
        204
    );
    fixture.server.stop().await;
}

/// Item details: tracks, chapters, artwork and per-track reasons.
#[tokio::test]
async fn item_details() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let token = register(addr).await;
    let session = [("X-QuickAV-Session", token.as_str())];
    let hdr = get(addr, "/api/v1/categories/standalone/items", &[])
        .await
        .json()[0]["id"]
        .as_i64()
        .unwrap();
    let detail = get(addr, &format!("/api/v1/items/{hdr}"), &session)
        .await
        .json();
    assert_eq!(detail["tracks"][0]["width"], 7680);
    assert_eq!(detail["tracks"][0]["dynamicRange"], "hdr10");
    assert_eq!(detail["tracks"][1]["language"], "eng");
    // Ready-made tag values (Q-API-9).
    assert_eq!(
        detail["tracks"][0]["tags"],
        json!({"shape": "widescreen", "resolution": "8K", "frameRate": 24, "hdr": "hdr10", "codec": "HEVC"})
    );
    assert_eq!(
        detail["tracks"][1]["tags"],
        json!({"language": "eng", "channels": 6, "sampleRate": "48", "codec": "EAC3"})
    );
    let reasons = &detail["playability"]["tracks"][0]["reasons"];
    assert_eq!(
        reasons[0],
        json!({"reason": "codec", "codec": "hvc1.2.4.H180.B0"})
    );
    assert_eq!(
        reasons[1],
        json!({"reason": "resolution", "width": 7680, "height": 4320})
    );

    let movie = get(addr, "/api/v1/search?q=test%20movie", &[]).await.json()[0]["id"]
        .as_i64()
        .unwrap();
    let detail = get(addr, &format!("/api/v1/items/{movie}"), &[])
        .await
        .json();
    assert_eq!(detail["chapters"][1]["title"], "Ending");
    assert_eq!(detail["artwork"][0]["mimeType"], "image/png");
    assert_eq!(detail["metadata"]["genre"], "Drama");
    // A tiny picture: no resolution tag.
    assert_eq!(
        detail["tracks"][0]["tags"],
        json!({"shape": "widescreen", "frameRate": 24, "codec": "AVC"})
    );
    assert_eq!(
        detail["tracks"][1]["tags"],
        json!({"channels": 2, "sampleRate": "48", "codec": "AAC"})
    );
    assert_eq!(detail["tags"], json!({}));
    fixture.server.stop().await;
}

/// Background images beside the media: the item's own, none for its group, and a clear
/// error for an unknown scope (decision Q-MEDIA-2c).
#[tokio::test]
async fn backgrounds() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let movie = get(addr, "/api/v1/search?q=test%20movie", &[]).await.json()[0]["id"]
        .as_i64()
        .unwrap();
    let path = format!("/api/v1/items/{movie}/background");
    assert_eq!(get(addr, &path, &[]).await.status, 404);

    let image = b"\xFF\xD8\xFF\xE0 not really a jpeg".to_vec();
    std::fs::write(fixture.media.join("movie_h264_aac.background.jpg"), &image).unwrap();
    let found = get(addr, &path, &[]).await;
    assert_eq!(found.status, 200);
    assert_eq!(found.header("content-type").as_deref(), Some("image/jpeg"));
    assert_eq!(found.body, image);
    assert_eq!(
        get(addr, &format!("{path}?for=item"), &[]).await.body,
        image
    );
    assert_eq!(
        get(addr, &format!("{path}?for=show"), &[]).await.status,
        404
    );
    assert_eq!(
        get(addr, &format!("{path}?for=nonsense"), &[]).await.status,
        400
    );
    assert_eq!(
        get(addr, "/api/v1/items/999999/background", &[])
            .await
            .status,
        404
    );
    fixture.server.stop().await;
}

/// Lists carrying state keep each item's own state when unplayable items are dropped.
#[tokio::test]
async fn state_follows_items_when_filtered() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let token = register(addr).await;
    let session = [("X-QuickAV-Session", token.as_str())];
    let profile = request(
        addr,
        "POST",
        "/api/v1/profiles",
        &[],
        Some(&json!({"name": "S"})),
    )
    .await
    .json()["id"]
        .as_i64()
        .unwrap();
    let movie = get(addr, "/api/v1/categories/movies/items", &[])
        .await
        .json()[0]["id"]
        .as_i64()
        .unwrap();
    let hdr = get(addr, "/api/v1/categories/standalone/items", &[])
        .await
        .json()[0]["id"]
        .as_i64()
        .unwrap();
    // The unplayable 8K file is saved last, so it comes first in Continue Watching.
    for (item, seconds) in [(movie, 1.0), (hdr, 0.05)] {
        let path = format!("/api/v1/profiles/{profile}/items/{item}/state");
        let body = json!({"positionSeconds": seconds});
        request(addr, "PUT", &path, &[], Some(&body)).await;
        tokio::time::sleep(Duration::from_millis(1100)).await;
    }
    let path = format!("/api/v1/profiles/{profile}/continue?playable=only");
    let list = get(addr, &path, &session).await.json();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["id"], movie);
    assert_eq!(list[0]["state"]["positionSeconds"], 1.0);
    fixture.server.stop().await;
}

/// The show page (Design.md §5.4.2): a show's episodes across seasons with the profile's
/// state, and marking many items watched at once (the watched toggle, Q-UX-29).
#[tokio::test]
async fn show_page() {
    let fixture = Fixture::start();
    copy_fixture(&fixture.media, "show_episode_hevc.mp4");
    fixture.library.scan_all().unwrap();
    let addr = fixture.addr();
    let profile = request(
        addr,
        "POST",
        "/api/v1/profiles",
        &[],
        Some(&json!({"name": "P"})),
    )
    .await
    .json()["id"]
        .as_i64()
        .unwrap();

    let path = format!("/api/v1/shows/Test%20Show/episodes?profile={profile}");
    let episodes = get(addr, &path, &[]).await.json();
    assert_eq!(episodes.as_array().unwrap().len(), 1, "{episodes}");
    assert_eq!(episodes[0]["title"], "Pilot, part 2");
    assert_eq!(episodes[0]["state"]["watched"], false);
    let episode = episodes[0]["id"].as_i64().unwrap();
    let none = get(addr, "/api/v1/shows/Nothing/episodes", &[]).await;
    assert_eq!(none.status, 200);
    assert_eq!(none.json(), json!([]));

    let mark = format!("/api/v1/profiles/{profile}/state");
    let reply = request(
        addr,
        "POST",
        &mark,
        &[],
        Some(&json!({"items": [episode, 99_999], "watched": true})),
    )
    .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json(), json!({"marked": 1}));
    let unwatched = get(addr, &format!("{path}&unwatched=1"), &[]).await.json();
    assert_eq!(unwatched, json!([]));

    let missing = request(
        addr,
        "POST",
        "/api/v1/profiles/999/state",
        &[],
        Some(&json!({"items": [episode], "watched": true})),
    )
    .await;
    assert_eq!(missing.status, 404);
    let bad = request(addr, "POST", &mark, &[], Some(&json!({"items": [episode]}))).await;
    assert_eq!(bad.status, 400);
    fixture.server.stop().await;
}

/// Sorting and filtering lists, and a category's filter choices (decision Q-API-8).
#[tokio::test]
async fn list_options() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let titles = |reply: Value| -> Vec<String> {
        reply
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["title"].as_str().unwrap().to_owned())
            .collect()
    };
    // The movie is HD and SDR; the standalone file is 8K HDR10.
    let all = titles(
        get(addr, "/api/v1/categories/movies/items", &[])
            .await
            .json(),
    );
    assert_eq!(all, ["Test Movie"]);
    for filter in [
        "hdr=1",
        "uhd=true",
        "decade=1900",
        "genre=none",
        "person=nobody",
    ] {
        let path = format!("/api/v1/categories/movies/items?{filter}&sort=date&reverse=1");
        assert_eq!(get(addr, &path, &[]).await.json(), json!([]), "{filter}");
    }
    for filter in ["hdr=1", "uhd=1&hdr=true"] {
        let path = format!("/api/v1/categories/standalone/items?{filter}");
        assert_eq!(
            titles(get(addr, &path, &[]).await.json()).len(),
            1,
            "{filter}"
        );
    }

    let movies = get(addr, "/api/v1/categories/movies/filters", &[]).await;
    assert_eq!(movies.status, 200);
    let movies = movies.json();
    assert_eq!(
        (&movies["uhd"], &movies["hdr"]),
        (&json!(false), &json!(false))
    );
    for key in ["genres", "decades", "people"] {
        assert!(movies[key].is_array(), "{key}");
    }
    let standalone = get(addr, "/api/v1/categories/standalone/filters", &[])
        .await
        .json();
    assert_eq!(
        (&standalone["uhd"], &standalone["hdr"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        get(addr, "/api/v1/categories/nonsense/filters", &[])
            .await
            .status,
        404
    );

    for bad in ["sort=size", "reverse=maybe", "decade=1985", "decade=x"] {
        let reply = get(addr, &format!("/api/v1/categories/movies/items?{bad}"), &[]).await;
        assert_eq!(reply.status, 400, "{bad}");
    }
    let reply = get(addr, "/api/v1/categories/movies/items?unwatched=1", &[]).await;
    assert_eq!(
        (reply.status, reply.json()["error"].clone()),
        (400, json!("profile_required"))
    );
    let profile = request(
        addr,
        "POST",
        "/api/v1/profiles",
        &[],
        Some(&json!({"name": "Are"})),
    )
    .await
    .json()["id"]
        .as_i64()
        .unwrap();
    let unwatched = get(
        addr,
        &format!("/api/v1/categories/movies/items?unwatched=1&profile={profile}"),
        &[],
    )
    .await;
    assert_eq!(titles(unwatched.json()), all);
    assert_eq!(
        get(addr, "/api/v1/shows?genre=none", &[]).await.json(),
        json!([])
    );
    assert_eq!(
        get(addr, "/api/v1/channels?sort=date", &[]).await.status,
        200
    );
    fixture.server.stop().await;
}

/// Streaming whole files and ranges, and serving artwork. The movie switches between picture
/// and sound for every frame, so it is sent regrouped; the music is sent as it is.
#[tokio::test]
async fn streams_and_artwork() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let movie = get(addr, "/api/v1/search?q=test%20movie", &[]).await.json()[0]["id"]
        .as_i64()
        .unwrap();
    let original = std::fs::read(fixture.media.join("movie_h264_aac.mp4")).unwrap();

    let full = get(addr, &format!("/api/v1/items/{movie}/stream"), &[]).await;
    assert_eq!(full.status, 200);
    assert_eq!(full.header("content-type").as_deref(), Some("video/mp4"));
    assert_eq!(full.header("accept-ranges").as_deref(), Some("bytes"));
    assert_eq!(full.body.len(), original.len());
    assert_ne!(full.body, original, "sent in longer groups");
    let sent = full.body.as_slice();
    let plan = |data: &[u8]| {
        quickav_media::Regrouped::plan(data, quickav_media::ProbeLimits::default()).unwrap()
    };
    let mut expected = vec![0; original.len()];
    plan(&original)
        .unwrap()
        .read_exact_at(original.as_slice(), &mut expected, 0)
        .unwrap();
    assert!(sent == expected, "exactly the regrouped file");
    assert!(plan(sent).is_none(), "nothing left to regroup");

    let part = get(
        addr,
        &format!("/api/v1/items/{movie}/stream"),
        &[("Range", "bytes=100-199")],
    )
    .await;
    assert_eq!(part.status, 206);
    assert_eq!(part.body, full.body[100..200]);

    let music = get(addr, "/api/v1/categories/music/items", &[])
        .await
        .json()[0]["id"]
        .as_i64()
        .unwrap();
    let audio = request(
        addr,
        "HEAD",
        &format!("/api/v1/items/{music}/stream"),
        &[],
        None,
    )
    .await;
    assert_eq!(audio.header("content-type").as_deref(), Some("audio/mp4"));

    let art = get(addr, &format!("/api/v1/items/{movie}/artwork"), &[]).await;
    assert_eq!(art.header("content-type").as_deref(), Some("image/png"));
    assert!(art.body.starts_with(b"\x89PNG"));
    assert_eq!(
        get(addr, &format!("/api/v1/items/{movie}/artwork?index=5"), &[])
            .await
            .status,
        404
    );
    fixture.server.stop().await;
}

/// Profile emoji: random when not given, chosen when given, changed with PATCH (alone or
/// with the name), invalid ones refused (decision Q-STATE-3).
#[tokio::test]
async fn profile_emoji() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let post = |body: Value| async move {
        request(addr, "POST", "/api/v1/profiles", &[], Some(&body)).await
    };
    let random = post(json!({"name": "Kids"})).await.json();
    assert_ne!(random["emoji"].as_str().unwrap(), "");
    let fox = post(json!({"name": "Are", "emoji": "🦊"})).await;
    assert_eq!(
        (fox.status, fox.json()["emoji"].as_str()),
        (201, Some("🦊"))
    );
    let bad = post(json!({"name": "Bad", "emoji": "no"})).await;
    assert_eq!(
        (bad.status, bad.json()["error"].as_str()),
        (422, Some("invalid_emoji"))
    );

    let id = fox.json()["id"].as_i64().unwrap();
    let path = format!("/api/v1/profiles/{id}");
    let patch = |body: Value| {
        let path = path.clone();
        async move { request(addr, "PATCH", &path, &[], Some(&body)).await }
    };
    assert_eq!(patch(json!({"emoji": "🐼"})).await.status, 204);
    assert_eq!(
        patch(json!({"name": "Are D", "emoji": "🐯"})).await.status,
        204
    );
    assert_eq!(patch(json!({})).await.status, 400);
    assert_eq!(patch(json!({"emoji": "x"})).await.status, 422);
    let listed = get(addr, "/api/v1/profiles", &[]).await.json();
    let are = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .unwrap();
    assert_eq!(
        (are["name"].as_str(), are["emoji"].as_str()),
        (Some("Are D"), Some("🐯"))
    );
    fixture.server.stop().await;
}

/// Profiles, state and the continue-watching list.
#[tokio::test]
async fn profiles_and_state() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let created = request(
        addr,
        "POST",
        "/api/v1/profiles",
        &[],
        Some(&json!({"name": "Are"})),
    )
    .await;
    assert_eq!(created.status, 201);
    let profile = created.json()["id"].as_i64().unwrap();
    let conflict = request(
        addr,
        "POST",
        "/api/v1/profiles",
        &[],
        Some(&json!({"name": "are"})),
    )
    .await;
    assert_eq!(
        (conflict.status, conflict.json()["error"].as_str()),
        (409, Some("profile_exists"))
    );

    let movie = get(addr, "/api/v1/search?q=test%20movie", &[]).await.json()[0]["id"]
        .as_i64()
        .unwrap();
    let state_path = format!("/api/v1/profiles/{profile}/items/{movie}/state");
    let state = request(
        addr,
        "PUT",
        &state_path,
        &[],
        Some(&json!({"positionSeconds": 1.0, "favorite": true})),
    )
    .await;
    assert_eq!(state.json()["positionSeconds"], 1.0);
    let listed = get(addr, &format!("/api/v1/profiles/{profile}/continue"), &[])
        .await
        .json();
    assert_eq!(listed[0]["id"], movie);
    assert_eq!(listed[0]["state"]["favorite"], true);
    let with_state = get(
        addr,
        &format!("/api/v1/categories/movies/items?profile={profile}"),
        &[],
    )
    .await
    .json();
    assert_eq!(with_state[0]["state"]["positionSeconds"], 1.0);

    let bad = request(
        addr,
        "PUT",
        &state_path,
        &[],
        Some(&json!({"positionSeconds": -1})),
    )
    .await;
    assert_eq!(bad.status, 400);
    assert_eq!(
        request(
            addr,
            "DELETE",
            &format!("/api/v1/profiles/{profile}"),
            &[],
            None
        )
        .await
        .status,
        204
    );
    assert_eq!(get(addr, &state_path, &[]).await.status, 404);
    fixture.server.stop().await;
}

/// Reads from an event stream until `needle` has arrived.
async fn read_until(stream: &mut TcpStream, received: &mut String, needle: &str) {
    let mut chunk = [0_u8; 4096];
    while !received.contains(needle) {
        let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk))
            .await
            .expect("event in time")
            .unwrap();
        assert!(read > 0, "stream closed; got: {received}");
        received.push_str(&String::from_utf8_lossy(&chunk[..read]));
    }
}

/// The event stream: hello, live library and state events, and replay with
/// `Last-Event-ID`.
#[tokio::test]
async fn event_stream() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"GET /api/v1/events HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut received = String::new();
    read_until(&mut stream, &mut received, "updateId\":3").await;
    assert!(received.contains("text/event-stream"));

    // A new file is scanned and published, as the server's watcher loop does.
    copy_fixture(&fixture.media, "show_episode_hevc.mp4");
    fixture.library.scan_all().unwrap();
    fixture
        .events
        .publish(Event::Library(fixture.library.update_id().unwrap()));
    read_until(&mut stream, &mut received, "\"kind\":\"added\"").await;
    assert!(received.contains("id: 4\nevent: item\n"), "{received}");

    let profile = request(
        addr,
        "POST",
        "/api/v1/profiles",
        &[],
        Some(&json!({"name": "P"})),
    )
    .await
    .json()["id"]
        .as_i64()
        .unwrap();
    read_until(&mut stream, &mut received, "event: profiles").await;
    request(
        addr,
        "PUT",
        &format!("/api/v1/profiles/{profile}/items/1/state"),
        &[],
        Some(&json!({"watched": true})),
    )
    .await;
    read_until(&mut stream, &mut received, "event: state").await;

    // Reconnecting after event 2 replays 3 and 4.
    let mut replay = TcpStream::connect(addr).await.unwrap();
    replay
        .write_all(b"GET /api/v1/events HTTP/1.1\r\nHost: 127.0.0.1\r\nLast-Event-ID: 2\r\n\r\n")
        .await
        .unwrap();
    let mut replayed = String::new();
    read_until(&mut replay, &mut replayed, "id: 4\n").await;
    assert!(replayed.contains("id: 3\n"));
    assert!(!replayed.contains("id: 2\n"));
    fixture.server.stop().await;
}

/// Players send the unlock token as a cookie, among others that may be there.
async fn unlocks_by_cookie(addr: SocketAddr, movie: i64, token: &str) {
    for address in ["stream", "hls/main.m3u8", "hls/1/index.m3u8", "hls/1/0.m4s"] {
        let stream = format!("/api/v1/items/{movie}/{address}");
        assert_eq!(
            get(addr, &stream, &[]).await.status,
            404,
            "{address} is locked"
        );
        for (cookie, status) in [
            (format!("QuickAV-Unlock={token}"), 200),
            (format!("theme=dark; QuickAV-Unlock={token}; a=b"), 200),
            ("QuickAV-Unlock=wrong".to_owned(), 404),
            (format!("Other-QuickAV-Unlock={token}"), 404),
        ] {
            let response = get(addr, &stream, &[("Cookie", cookie.as_str())]).await;
            assert_eq!(response.status, status, "{address} {cookie}");
        }
    }
}

/// PIN locks: hidden until unlocked; wrong PINs are refused and then throttled.
#[tokio::test]
async fn pin_unlock_flow() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let private = fixture.media.join("private");
    std::fs::create_dir(&private).unwrap();
    std::fs::rename(
        fixture.media.join("movie_h264_aac.mp4"),
        private.join("movie_h264_aac.mp4"),
    )
    .unwrap();
    fixture.library.scan_all().unwrap();
    fixture.library.set_pin(Some("2468")).unwrap();
    fixture.library.add_lock(&private).unwrap();

    let info = get(addr, "/api/v1/server", &[]).await.json();
    assert_eq!(
        (info["pinRequired"].as_bool(), info["unlocked"].as_bool()),
        (Some(true), Some(false))
    );
    assert_eq!(
        get(addr, "/api/v1/categories/movies/items", &[])
            .await
            .json(),
        json!([])
    );
    let movie = fixture
        .library
        .search("test movie", 1, quickav_library::Access::Full)
        .unwrap()[0]
        .id
        .0;
    assert_eq!(
        get(addr, &format!("/api/v1/items/{movie}/stream"), &[])
            .await
            .status,
        404
    );

    let wrong = request(
        addr,
        "POST",
        "/api/v1/unlock",
        &[],
        Some(&json!({"pin": "0000"})),
    )
    .await;
    assert_eq!(
        (wrong.status, wrong.json()["error"].as_str()),
        (403, Some("wrong_pin"))
    );
    let right = request(
        addr,
        "POST",
        "/api/v1/unlock",
        &[],
        Some(&json!({"pin": "2468"})),
    )
    .await;
    assert_eq!(right.status, 200);
    let token = right.json()["token"].as_str().unwrap().to_owned();
    let unlocked = [("X-QuickAV-Unlock", token.as_str())];
    assert_eq!(
        get(addr, "/api/v1/categories/movies/items", &unlocked)
            .await
            .json()[0]["title"],
        "Test Movie"
    );
    assert_eq!(
        get(addr, "/api/v1/server", &unlocked).await.json()["unlocked"],
        true
    );
    assert_eq!(
        get(addr, &format!("/api/v1/items/{movie}/stream"), &unlocked)
            .await
            .status,
        200
    );
    unlocks_by_cookie(addr, movie, &token).await;

    for _ in 0..5 {
        request(
            addr,
            "POST",
            "/api/v1/unlock",
            &[],
            Some(&json!({"pin": "1111"})),
        )
        .await;
    }
    let throttled = request(
        addr,
        "POST",
        "/api/v1/unlock",
        &[],
        Some(&json!({"pin": "2468"})),
    )
    .await;
    assert_eq!(
        (throttled.status, throttled.json()["error"].as_str()),
        (429, Some("too_many_attempts"))
    );
    fixture.server.stop().await;
}

/// Replaces volatile values (tokens, timestamps, server ID) with placeholders so golden
/// files are stable.
fn normalize(value: &mut Value) {
    match value {
        Value::Object(map) => {
            // Only the server's own ID (in the object that also has `apiVersion`) varies.
            let is_server = map.contains_key("apiVersion");
            for (key, child) in map.iter_mut() {
                match key.as_str() {
                    "addedAt" | "createdAt" | "updatedAt" if child.is_number() => {
                        *child = json!(1_700_000_000);
                    }
                    "id" if is_server => *child = json!("server-id"),
                    "session" | "token" => *child = json!("token"),
                    _ => normalize(child),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalize),
        _ => {}
    }
}

/// Compares a response with its golden file in `protocol/fixtures/` (or writes it when
/// `QUICKAV_UPDATE_GOLDEN=1`).
fn golden(name: &str, mut value: Value) {
    normalize(&mut value);
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../protocol/fixtures")
        .join(format!("{name}.json"));
    let text = format!("{}\n", serde_json::to_string_pretty(&value).unwrap());
    if std::env::var_os("QUICKAV_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing {}; run with QUICKAV_UPDATE_GOLDEN=1",
            path.display()
        )
    });
    assert_eq!(
        text, expected,
        "{name} differs from protocol/fixtures (QUICKAV_UPDATE_GOLDEN=1 updates it)"
    );
}

/// Golden responses shared with the client tests (`protocol/fixtures/`).
#[tokio::test]
async fn golden_fixtures() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let token = register(addr).await;
    let session = [("X-QuickAV-Session", token.as_str())];
    golden("server", get(addr, "/api/v1/server", &[]).await.json());
    golden("codecs", get(addr, "/api/v1/codecs", &[]).await.json());
    golden(
        "session",
        request(
            addr,
            "POST",
            "/api/v1/sessions",
            &[],
            Some(&hd_capabilities()),
        )
        .await
        .json(),
    );
    golden(
        "categories",
        get(addr, "/api/v1/categories", &[]).await.json(),
    );
    golden(
        "movies",
        get(addr, "/api/v1/categories/movies/items", &session)
            .await
            .json(),
    );
    golden(
        "filters",
        get(addr, "/api/v1/categories/standalone/filters", &[])
            .await
            .json(),
    );
    golden("albums", get(addr, "/api/v1/albums", &[]).await.json());
    golden("artists", get(addr, "/api/v1/artists", &[]).await.json());
    let movie = get(addr, "/api/v1/search?q=test%20movie", &[]).await.json()[0]["id"]
        .as_i64()
        .unwrap();
    golden(
        "item-movie",
        get(addr, &format!("/api/v1/items/{movie}"), &session)
            .await
            .json(),
    );
    let hdr = get(addr, "/api/v1/categories/standalone/items", &[])
        .await
        .json()[0]["id"]
        .as_i64()
        .unwrap();
    golden(
        "item-unplayable",
        get(addr, &format!("/api/v1/items/{hdr}"), &session)
            .await
            .json(),
    );
    let profile = request(
        addr,
        "POST",
        "/api/v1/profiles",
        &[],
        Some(&json!({"name": "Are", "emoji": "🦊"})),
    )
    .await
    .json();
    golden("profile", profile.clone());
    let profile = profile["id"].as_i64().unwrap();
    let state_path = format!("/api/v1/profiles/{profile}/items/{movie}/state");
    golden(
        "state",
        request(
            addr,
            "PUT",
            &state_path,
            &[],
            Some(&json!({"positionSeconds": 1.5, "favorite": true})),
        )
        .await
        .json(),
    );
    golden(
        "continue",
        get(addr, &format!("/api/v1/profiles/{profile}/continue"), &[])
            .await
            .json(),
    );
    golden(
        "error-not-found",
        get(addr, "/api/v1/items/999", &[]).await.json(),
    );
    fixture.server.stop().await;
}

/// The address of an item found by its title.
async fn item_path(addr: SocketAddr, title: &str) -> String {
    let found = get(addr, &format!("/api/v1/search?q={title}"), &[]).await;
    format!("/api/v1/items/{}", found.json()[0]["id"])
}

/// A video in segments: everything the playlists name is there, with its type, and can be
/// fetched in parts. What is not named is not there.
#[tokio::test]
async fn streams_in_segments() {
    let fixture = Fixture::start();
    copy_fixture(&fixture.media, "hls_h264.m4v");
    fixture.library.scan_all().unwrap();
    let addr = fixture.addr();
    let item = item_path(addr, "segments%20h").await;
    let base = format!("{item}/hls");
    let main = get(addr, &format!("{base}/main.m3u8"), &[]).await;
    assert_eq!(main.status, 200);
    let playlist_type = Some("application/vnd.apple.mpegurl");
    assert_eq!(main.header("content-type").as_deref(), playlist_type);
    let main = String::from_utf8(main.body).unwrap();

    let chapters = get(addr, &format!("{base}/chapters.json"), &[]).await;
    assert_eq!(chapters.json()[1]["start-time"], 7.0);
    assert_eq!(chapters.json()[1]["titles"][0]["title"], "Part 2");

    let mut tracks = 0;
    for list in main
        .split(['"', '\n'])
        .filter(|name| name.ends_with("/index.m3u8"))
    {
        tracks += 1;
        let answer = get(addr, &format!("{base}/{list}"), &[]).await;
        assert_eq!(answer.header("content-type").as_deref(), playlist_type);
        let text = String::from_utf8(answer.body).unwrap();
        let folder = list.trim_end_matches("index.m3u8");
        let names = text.split(['"', '\n']).filter(|name| {
            [".mp4", ".m4s", ".vtt"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
        });
        let mut segments = 0;
        for name in names {
            segments += 1;
            let path = format!("{base}/{folder}{name}");
            let whole = get(addr, &path, &[]).await;
            assert_eq!(whole.status, 200, "{path}");
            let wanted = if name.ends_with("vtt") {
                "text/vtt"
            } else {
                "video/mp4"
            };
            assert_eq!(whole.header("content-type").as_deref(), Some(wanted));
            let part = get(addr, &path, &[("Range", "bytes=10-40")]).await;
            assert_eq!(part.status, 206);
            assert_eq!(part.body, whole.body[10..=40], "{path}");
        }
        assert!(segments > 0, "{list}");
        for missing in ["999.m4s", "999.vtt", "x.m4s", "other"] {
            let answer = get(addr, &format!("{base}/{folder}{missing}"), &[]).await;
            assert_eq!(answer.status, 404, "{missing}");
        }
    }
    assert_eq!(tracks, 6, "the picture, three sounds and two subtitles");
    for missing in ["", "/x.m3u8", "/99/index.m3u8", "/x/index.m3u8", "/1/2/3"] {
        let answer = get(addr, &format!("{base}{missing}"), &[]).await;
        assert_eq!(answer.status, 404, "{missing}");
    }
    fixture.server.stop().await;
}

/// A device that reports trouble with a video on two days, or with several, gets segments
/// from then on; another network of the same device, and other devices, do not.
#[tokio::test]
async fn devices_learn_from_trouble() {
    /// Registers a device on a network; returns its session and its limits.
    async fn join(addr: SocketAddr, device: &str, network: &str) -> (String, Value) {
        let mut client = hd_capabilities();
        client["client"]["device"] = device.into();
        client["client"]["network"] = network.into();
        let reply = request(addr, "POST", "/api/v1/sessions", &[], Some(&client)).await;
        assert_eq!(reply.status, 201);
        let answer = reply.json();
        let session = answer["session"].as_str().unwrap().to_owned();
        (session, answer["segmentsFrom"].clone())
    }
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let usual = json!({"seconds": 10_800, "bitrate": 25_000_000});
    let (tv, limits) = join(addr, "tv", "wired").await;
    assert_eq!(limits, usual);
    let movie = item_path(addr, "test%20movie").await;
    let session = [("x-quickav-session", tv.as_str())];
    let detail = get(addr, &movie, &session).await.json();
    assert!(detail.get("hls").is_none());
    assert_eq!(detail["hlsPossible"], true);

    let path = format!("{movie}/playback");
    let report = json!({"seconds": 90, "stalls": 2, "segments": false});
    let answer = request(addr, "POST", &path, &session, Some(&report)).await;
    assert_eq!(answer.status, 204);
    // One bad day says too little.
    assert!(
        get(addr, &movie, &session)
            .await
            .json()
            .get("hls")
            .is_none()
    );
    let library = rusqlite::Connection::open(fixture.dir.path().join("library.db")).unwrap();
    library
        .execute("UPDATE playbacks SET at = at - 86400", [])
        .unwrap();
    request(addr, "POST", &path, &session, Some(&report)).await;
    assert_eq!(get(addr, &movie, &session).await.json()["hls"], true);
    for (device, network) in [("tv", "wifi"), ("phone", "wired"), ("", "wired")] {
        let (other, limits) = join(addr, device, network).await;
        assert_eq!(limits, usual);
        let other = [("x-quickav-session", other.as_str())];
        let detail = get(addr, &movie, &other).await.json();
        assert!(detail.get("hls").is_none(), "{device} on {network}");
    }

    // Two more videos stall: the handshake tells the device its new limits.
    library
        .execute(
            "INSERT INTO playbacks SELECT device, network, item + 1000 * n.value, at, 600,
             4000000, 0, 1 FROM playbacks, (SELECT 1 AS value UNION SELECT 2) n",
            [],
        )
        .unwrap();
    let (_, limits) = join(addr, "tv", "wired").await;
    assert!(limits["bitrate"].as_u64().unwrap() <= 4_000_000, "{limits}");

    // Nonsense and unknown items are refused; an unknown kind of network is not.
    let nonsense = json!({"seconds": -1, "stalls": 0, "segments": false});
    let answer = request(addr, "POST", &path, &session, Some(&nonsense)).await;
    assert_eq!(answer.status, 400);
    let missing = "/api/v1/items/999999/playback";
    let answer = request(addr, "POST", missing, &session, Some(&report)).await;
    assert_eq!(answer.status, 404);
    join(addr, "tv", "satellite").await;
    fixture.server.stop().await;
}

/// Short, light videos are played from the file, and the item says so. A file that cannot be
/// cut into segments leads to the file itself.
#[tokio::test]
async fn segments_only_where_they_help() {
    let fixture = Fixture::start();
    let addr = fixture.addr();
    let movie = item_path(addr, "test%20movie").await;
    assert!(get(addr, &movie, &[]).await.json().get("hls").is_none());
    let music = get(addr, "/api/v1/categories/music/items", &[])
        .await
        .json()[0]["id"]
        .clone();
    let path = format!("/api/v1/items/{music}/hls/main.m3u8");
    let answer = get(addr, &path, &[]).await;
    assert_eq!(answer.status, 302);
    assert_eq!(answer.header("location").as_deref(), Some("../stream"));
    fixture.server.stop().await;
}
