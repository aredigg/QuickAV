//! The assembled server: startup checks, the ready line, the API, live change detection
//! and shutdown.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a panic is the test failure"
)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use quickav_server::{LogLevel, MediaServer, NoLogger, Settings, StartError};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Settings for a temporary installation on a free port.
fn settings(dir: &Path, media: Vec<PathBuf>) -> Settings {
    Settings {
        name: "Test".into(),
        media,
        port: 0,
        database: dir.join("state/library.db"),
        dlna: false,
        hostnames: vec![],
        log: LogLevel::Off,
        announce: false,
    }
}

/// Copies a media fixture into a folder.
fn copy_fixture(folder: &Path, name: &str) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quickav-media/tests/fixtures")
        .join(name);
    std::fs::copy(source, folder.join(name)).unwrap();
}

/// GETs a path on the loopback interface and returns the body.
async fn get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .unwrap();
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
        .split("\r\n\r\n")
        .nth(1)
        .unwrap_or_default()
        .to_owned()
}

/// A missing media folder fails startup instead of serving an empty library.
#[tokio::test]
async fn missing_media_fails_hard() {
    let dir = tempfile::tempdir().unwrap();
    let result = MediaServer::start(
        settings(dir.path(), vec![dir.path().join("nope")]),
        Arc::new(NoLogger),
    )
    .await;
    assert!(matches!(result, Err(StartError::NoMediaFolder(_))));
}

/// The server starts, scans, serves, notices new files, and stops cleanly.
#[tokio::test]
async fn serves_and_follows_changes() {
    let dir = tempfile::tempdir().unwrap();
    let media = std::fs::canonicalize(dir.path()).unwrap().join("media");
    std::fs::create_dir(&media).unwrap();
    copy_fixture(&media, "movie_h264_aac.mp4");

    let server = MediaServer::start(
        settings(dir.path(), vec![media.clone()]),
        Arc::new(NoLogger),
    )
    .await
    .unwrap();
    let port = server.address().port();
    let ready = server.ready_line();
    assert!(
        ready.starts_with("QuickAV ")
            && ready.contains(" ready — serving ")
            && ready.ends_with(&format!(":{port}")),
        "{ready}"
    );
    assert!(dir.path().join("state/server.id").exists());

    let info = get(port, "/api/v1/server").await;
    assert!(
        info.contains("\"name\":\"Test\"") && info.contains("\"updateId\":1"),
        "{info}"
    );
    assert!(get(port, "/elsewhere").await.contains("Not Found"));

    // A new file is picked up by change detection.
    std::thread::sleep(Duration::from_millis(500));
    copy_fixture(&media, "music_alac.m4a");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if get(port, "/api/v1/server").await.contains("\"updateId\":2") {
            break;
        }
        assert!(Instant::now() < deadline, "the new file was not noticed");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    server.stop().await;
    assert!(
        TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port)))
            .await
            .is_err()
    );
}

/// Keeps every message, for checking what the server logs.
#[derive(Default)]
struct CapturingLogger {
    /// The messages with their levels.
    lines: std::sync::Mutex<Vec<(LogLevel, String)>>,
}

impl quickav_server::Logger for CapturingLogger {
    /// Stores the message.
    fn log(&self, level: LogLevel, message: &str) {
        self.lines.lock().unwrap().push((level, message.to_owned()));
    }
}

/// Requests are logged at debug level with method, path, status and client; headers (with
/// the unlock token) are not.
#[tokio::test]
async fn logs_requests_at_debug() {
    let dir = tempfile::tempdir().unwrap();
    let media = std::fs::canonicalize(dir.path()).unwrap().join("media");
    std::fs::create_dir(&media).unwrap();
    copy_fixture(&media, "movie_h264_aac.mp4");
    let logger = Arc::new(CapturingLogger::default());
    let server = MediaServer::start(settings(dir.path(), vec![media]), logger.clone())
        .await
        .unwrap();
    let port = server.address().port();
    let _ = get(port, "/api/v1/server").await;
    let _ = get(port, "/api/v1/nope").await;
    let lines = logger.lines.lock().unwrap().clone();
    let requests: Vec<_> = lines
        .iter()
        .filter(|(level, line)| *level == LogLevel::Debug && line.starts_with("GET "))
        .map(|(_, line)| line.clone())
        .collect();
    assert!(
        requests
            .iter()
            .any(|line| line.starts_with("GET /api/v1/server → 200 from 127.0.0.1")),
        "{requests:?}"
    );
    assert!(
        requests
            .iter()
            .any(|line| line.starts_with("GET /api/v1/nope → 404")),
        "{requests:?}"
    );
    server.stop().await;
}

/// A movie copied into the import folder is moved to its place and appears in the API.
#[tokio::test]
async fn imports_files_from_the_import_folder() {
    let dir = tempfile::tempdir().unwrap();
    let media = std::fs::canonicalize(dir.path()).unwrap().join("media");
    std::fs::create_dir(&media).unwrap();
    let server = MediaServer::start(
        settings(dir.path(), vec![media.clone()]),
        Arc::new(NoLogger),
    )
    .await
    .unwrap();
    let port = server.address().port();
    let import = media.join("Import");
    assert!(import.is_dir(), "the import folder is created at start");

    let dropped = import.join("download.mp4");
    copy_fixture(&import, "movie_h264_aac.mp4");
    std::fs::rename(import.join("movie_h264_aac.mp4"), &dropped).unwrap();
    // Pretend the copy finished a while ago, so it is imported without waiting.
    std::fs::File::options()
        .write(true)
        .open(&dropped)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();

    let placed = media.join("Movies/Test Movie (2024).mp4");
    let mut listed = String::new();
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        listed = get(port, "/api/v1/categories/movies/items").await;
        if placed.exists() && listed.contains("Test Movie") {
            break;
        }
    }
    assert!(placed.exists() && !dropped.exists());
    assert!(listed.contains("\"title\":\"Test Movie\""), "{listed}");
    server.stop().await;
}
