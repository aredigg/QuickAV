//! `MediaServer`: composition and lifecycle of the whole server.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use quickav_api::{Api, ApiConfig, Event, EventHub, HostPolicy, session::random_token};
use quickav_core::build_info;
use quickav_dlna::{Dlna, DlnaConfig, Ssdp, SsdpConfig, uuid_from_hex};
use quickav_http::{Request, Response, RunningServer, ServerConfig, Status};
use quickav_library::{
    Access, ChangeBatch, ImportOptions, Importer, Library, LibraryError, LibraryOptions,
    OsFileSystem, SystemClock, Watch, WatchMode, WatchOptions,
};
use quickav_mdns::{Responder, ResponderOptions, ServiceInfo};

use crate::config::{LogLevel, Settings};
use crate::import::{ImportThread, ImportWaker};
use crate::log::Logger;
use crate::network::{is_private_peer, primary_ipv4};

/// Why the server could not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// No media folder exists.
    #[error("none of the media folders exist: {0:?}")]
    NoMediaFolder(Vec<PathBuf>),
    /// The database folder could not be created or the identity file written.
    #[error("cannot prepare {path}: {source}")]
    Storage {
        /// The path.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The library database could not be opened.
    #[error("library: {0}")]
    Library(#[from] LibraryError),
    /// The HTTP port could not be bound (e.g. in use).
    #[error("cannot listen on port {port}: {source}")]
    Bind {
        /// The port.
        port: u16,
        /// The cause.
        source: io::Error,
    },
}

/// Routes requests to the API (and, when enabled, DLNA), and logs them.
struct Router {
    /// The native API.
    api: Api,
    /// DLNA, when enabled.
    dlna: Option<Arc<Dlna>>,
    /// Receives the request log.
    logger: Arc<dyn Logger>,
}

impl Router {
    /// Handles one request and logs it: every request at debug level, server errors (5xx)
    /// at info level. The line has the method, the target as sent, the status, the client
    /// and the time until the response started; headers (with the unlock token) and
    /// bodies are never logged.
    async fn handle(&self, request: Request) -> Response {
        let started = Instant::now();
        let summary = (self.logger.enabled(LogLevel::Info)).then(|| {
            (
                format!("{} {}", request.method.as_str(), request.target),
                request.peer.ip(),
            )
        });
        let response = self.route(request).await;
        if let Some((line, peer)) = summary {
            let status = response.status.0;
            let level = if status >= 500 {
                LogLevel::Info
            } else {
                LogLevel::Debug
            };
            if self.logger.enabled(level) {
                let millis = started.elapsed().as_millis();
                self.logger.log(
                    level,
                    &format!("{line} → {status} from {peer} in {millis} ms"),
                );
            }
        }
        response
    }

    /// Sends a request to the API or DLNA.
    async fn route(&self, request: Request) -> Response {
        if Api::handles(&request.path) {
            return self.api.handle(request).await;
        }
        match &self.dlna {
            Some(dlna) if Dlna::handles(&request.path) => dlna.handle(request).await,
            _ => Response::error(Status::NOT_FOUND),
        }
    }
}

/// The background change-detection thread.
struct Watcher {
    /// Set to stop the thread.
    stop: Arc<AtomicBool>,
    /// The thread.
    thread: JoinHandle<()>,
}

/// Runs scans and tells the clients and the log what they changed.
struct Scans {
    /// The library.
    library: Arc<Library>,
    /// Receives the changes.
    events: Arc<EventHub>,
    /// Receives the results.
    logger: Arc<dyn Logger>,
    /// The codecs in the library, as last published.
    codecs: BTreeSet<String>,
    /// The library's update ID, as last published.
    published: u64,
}

impl Scans {
    /// Starts from the library as it is.
    fn new(library: Arc<Library>, events: Arc<EventHub>, logger: Arc<dyn Logger>) -> Self {
        let codecs = library.codecs(Access::Full).unwrap_or_default();
        let published = library.update_id().unwrap_or(0);
        Self {
            library,
            events,
            logger,
            codecs,
            published,
        }
    }

    /// The scan at startup: finds what changed while the server was not running.
    fn first(&mut self) {
        match self.library.scan_all() {
            Ok(report) => {
                self.logger.log(
                    LogLevel::Info,
                    &format!(
                        "initial scan: {} added, {} updated, {} moved, {} removed, {} unchanged, {} failed",
                        report.added,
                        report.updated,
                        report.moved,
                        report.removed,
                        report.unchanged,
                        report.failed.len()
                    ),
                );
                for (path, error) in &report.failed {
                    self.logger.log(
                        LogLevel::Debug,
                        &format!("cannot use {}: {error}", path.display()),
                    );
                }
                if report.changed() {
                    self.publish();
                }
            }
            Err(error) => self.failed(&error),
        }
    }

    /// Scans what a batch of changes names.
    fn run(&mut self, batch: &ChangeBatch) {
        let result = if batch.rescan_all {
            self.library.scan_all()
        } else {
            self.library.scan_paths(&batch.paths)
        };
        match result {
            Ok(report) if report.changed() => {
                self.logger.log(
                    LogLevel::Info,
                    &format!(
                        "library changed: {} added, {} updated, {} moved, {} removed",
                        report.added, report.updated, report.moved, report.removed
                    ),
                );
                self.publish();
            }
            Ok(_) => self.logger.log(
                LogLevel::Debug,
                &format!("{} paths checked, no change", batch.paths.len()),
            ),
            Err(error) => self.failed(&error),
        }
    }

    /// Logs why a scan failed (not when the server ended it).
    fn failed(&self, error: &LibraryError) {
        if !matches!(error, LibraryError::Stopped) {
            self.logger
                .log(LogLevel::Info, &format!("scan failed: {error}"));
        }
    }

    /// Tells the clients about a changed library.
    fn publish(&mut self) {
        if let Ok(update_id) = self.library.update_id() {
            self.published = update_id;
            self.events.publish(Event::Library(update_id));
        }
        let now = self.library.codecs(Access::Full).unwrap_or_default();
        if now != self.codecs {
            self.codecs = now;
            self.events.publish(Event::Codecs);
        }
    }

    /// Tells the clients about changes made by another process (quickav-admin: locks, PIN,
    /// hiding), which show up as a newer update ID.
    fn publish_foreign_changes(&mut self) {
        if let Ok(update_id) = self.library.update_id()
            && update_id > self.published
        {
            self.published = update_id;
            self.events.publish(Event::Library(update_id));
        }
    }
}

/// The running QuickAV server.
///
/// Lifecycle: [`start`](Self::start) opens the library, binds the port, starts change
/// detection, and returns; the caller then prints [`ready_line`](Self::ready_line). The
/// server answers from the library as it was known right away, while the change-detection
/// thread scans the media folders for what changed meanwhile. [`stop`](Self::stop)
/// reverses everything, without waiting for a scan to finish. Startup
/// fails hard — a missing media folder, an unusable database or a taken port is an error,
/// not a degraded server.
pub struct MediaServer {
    /// The HTTP server.
    http: RunningServer,
    /// The library, for ending a running scan.
    library: Arc<Library>,
    /// Change detection.
    watcher: Watcher,
    /// The address shown in the ready line.
    announce: SocketAddr,
    /// How changes are detected.
    watch_mode: WatchMode,
    /// The Bonjour responder, when announcing.
    bonjour: Option<Responder>,
    /// SSDP discovery, when DLNA is enabled.
    ssdp: Option<Ssdp>,
    /// The import thread, when the import folder could be prepared.
    import: Option<ImportThread>,
}

/// Reads the installation's stable ID from `server.id` next to the database, creating it
/// on first start.
fn server_id(database: &Path) -> Result<String, StartError> {
    let path = database.with_file_name("server.id");
    if let Ok(id) = fs::read_to_string(&path)
        && !id.trim().is_empty()
    {
        return Ok(id.trim().to_owned());
    }
    let id = random_token().map_err(|source| StartError::Storage {
        path: path.clone(),
        source,
    })?;
    fs::write(&path, &id).map_err(|source| StartError::Storage { path, source })?;
    Ok(id)
}

/// Returns the machine's host name (`hostname` command; "QuickAV" when unavailable).
#[must_use]
pub fn host_name() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "QuickAV".to_owned())
}

impl MediaServer {
    /// Starts the server. Called on a tokio runtime, which then runs it.
    ///
    /// # Errors
    ///
    /// See [`StartError`].
    pub fn start(settings: &Settings, logger: Arc<dyn Logger>) -> Result<Self, StartError> {
        let roots: Vec<PathBuf> = settings
            .media
            .iter()
            .filter(|root| root.is_dir())
            .cloned()
            .collect();
        if roots.is_empty() {
            return Err(StartError::NoMediaFolder(settings.media.clone()));
        }
        let (library, id) = Self::open_library(settings, &roots)?;
        let events = Arc::new(EventHub::default());
        let mut names = vec![host_name()];
        names.extend(settings.hostnames.iter().cloned());
        let api = Api::new(
            Arc::clone(&library),
            Arc::clone(&events),
            ApiConfig {
                name: settings.name.clone(),
                server_id: id.clone(),
                hosts: HostPolicy::new(names),
                session_expiry: Duration::from_secs(24 * 3600),
            },
        );
        let dlna = settings.dlna.then(|| {
            let dlna = Arc::new(Dlna::new(
                Arc::clone(&library),
                DlnaConfig {
                    name: settings.name.clone(),
                    udn: uuid_from_hex(&id),
                    version: build_info::VERSION.to_owned(),
                },
            ));
            Self::forward_to_dlna(&events, Arc::clone(&dlna));
            dlna
        });
        let router = Arc::new(Router {
            api,
            dlna,
            logger: Arc::clone(&logger),
        });
        let handler = Arc::new(move |request: Request| {
            let router = Arc::clone(&router);
            async move { router.handle(request).await }
        });
        let server_name = format!(
            "{} UPnP/1.0 {}/{}",
            std::env::consts::OS,
            build_info::NAME,
            build_info::VERSION
        );
        let config = ServerConfig {
            server_name: server_name.clone(),
            accept_peer: Arc::new(is_private_peer),
            ..ServerConfig::default()
        };
        let both: [SocketAddr; 2] = [
            (Ipv4Addr::UNSPECIFIED, settings.port).into(),
            (std::net::Ipv6Addr::UNSPECIFIED, settings.port).into(),
        ];
        let http = match quickav_http::start(config.clone(), &both, &handler) {
            Ok(http) => http,
            // No IPv6 on this host: serve IPv4 only.
            Err(_) => quickav_http::start(config, &both[..1], &handler).map_err(|source| {
                StartError::Bind {
                    port: settings.port,
                    source,
                }
            })?,
        };
        let port = http.local_addrs()[0].port();
        let announce = SocketAddr::from((primary_ipv4().unwrap_or(Ipv4Addr::LOCALHOST), port));

        let ssdp = if settings.announce && settings.dlna {
            Self::start_ssdp(&id, announce, server_name, logger.as_ref())
        } else {
            None
        };
        let bonjour = if settings.announce {
            Self::announce(settings, &id, announce, logger.as_ref())
        } else {
            None
        };
        let (watcher, watch_mode, import) =
            Self::start_change_detection(&roots, Arc::clone(&library), events, logger);
        Ok(Self {
            http,
            library,
            watcher,
            announce,
            watch_mode,
            bonjour,
            ssdp,
            import,
        })
    }

    /// Starts change detection (OS notifications or periodic rescans) and the import
    /// thread, which the watcher thread wakes and whose moves it scans.
    fn start_change_detection(
        roots: &[PathBuf],
        library: Arc<Library>,
        events: Arc<EventHub>,
        logger: Arc<dyn Logger>,
    ) -> (Watcher, WatchMode, Option<ImportThread>) {
        let watch = Watch::start(roots, WatchOptions::default());
        let watch_mode = watch.mode();
        logger.log(LogLevel::Info, &format!("change detection: {watch_mode:?}"));
        let (scan_requests, scan_receiver) = channel();
        let import = Self::start_import(
            &library,
            scan_requests,
            &logger,
            watch_mode == WatchMode::Periodic,
        );
        let waker = import.as_ref().map(ImportThread::waker);
        let watcher = Self::spawn_watcher(watch, library, events, logger, scan_receiver, waker);
        (watcher, watch_mode, import)
    }

    /// Prepares the database folder and identity, and opens the library.
    fn open_library(
        settings: &Settings,
        roots: &[PathBuf],
    ) -> Result<(Arc<Library>, String), StartError> {
        if let Some(folder) = settings
            .database
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
        {
            fs::create_dir_all(folder).map_err(|source| StartError::Storage {
                path: folder.to_path_buf(),
                source,
            })?;
        }
        let id = server_id(&settings.database)?;
        let library = Arc::new(Library::open(
            &settings.database,
            roots.to_vec(),
            Arc::new(OsFileSystem),
            Arc::new(SystemClock),
            LibraryOptions::default(),
        )?);
        Ok((library, id))
    }

    /// Forwards library changes to DLNA eventing subscribers.
    fn forward_to_dlna(events: &EventHub, dlna: Arc<Dlna>) {
        let mut subscription = events.subscribe();
        tokio::spawn(async move {
            loop {
                match subscription.recv().await {
                    Ok(Event::Library(update_id)) => dlna.library_changed(update_id),
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    /// Starts SSDP discovery for DLNA renderers. Like Bonjour, a failure is logged and the
    /// server keeps running (the apps do not need DLNA).
    fn start_ssdp(
        id: &str,
        address: SocketAddr,
        server: String,
        logger: &dyn Logger,
    ) -> Option<Ssdp> {
        let std::net::IpAddr::V4(ipv4) = address.ip() else {
            return None;
        };
        if ipv4.is_loopback() {
            return None;
        }
        let config = SsdpConfig {
            uuid: uuid_from_hex(id),
            location: format!("http://{address}/dlna/description.xml"),
            server,
            interface: ipv4,
            port: quickav_dlna::ssdp::SSDP_PORT,
            multicast: true,
            accept: Arc::new(is_private_peer),
        };
        match Ssdp::start(config) {
            Ok(ssdp) => Some(ssdp),
            Err(error) => {
                logger.log(
                    LogLevel::Info,
                    &format!("DLNA discovery unavailable: {error}"),
                );
                None
            }
        }
    }

    /// Starts the Bonjour responder for `_quickav._tcp`. Discovery is a convenience (apps
    /// can also connect by address), so a failure is logged instead of stopping the server.
    fn announce(
        settings: &Settings,
        id: &str,
        address: SocketAddr,
        logger: &dyn Logger,
    ) -> Option<Responder> {
        let std::net::IpAddr::V4(ipv4) = address.ip() else {
            return None;
        };
        if ipv4.is_loopback() {
            logger.log(
                LogLevel::Info,
                "Bonjour: no network address found; not announcing",
            );
            return None;
        }
        let service = ServiceInfo {
            instance: settings.name.clone(),
            host: format!("quickav-{}", id.get(..8).unwrap_or(id)),
            port: address.port(),
            address: ipv4,
            txt: vec![
                "api=1".to_owned(),
                format!("id={id}"),
                format!("version={}", build_info::VERSION),
            ],
        };
        match Responder::start(&service, ResponderOptions::default()) {
            Ok(responder) => Some(responder),
            Err(error) => {
                logger.log(LogLevel::Info, &format!("Bonjour unavailable: {error}"));
                None
            }
        }
    }

    /// Prepares the import folder (`Import` in the first media folder) and starts the
    /// import thread. Without a writable folder the server runs without importing.
    fn start_import(
        library: &Arc<Library>,
        scan_requests: std::sync::mpsc::Sender<Vec<PathBuf>>,
        logger: &Arc<dyn Logger>,
        periodic: bool,
    ) -> Option<ImportThread> {
        let folder = library.import_folder()?;
        let target = folder.parent()?.to_path_buf();
        let importer = Importer::new(folder.clone(), target, ImportOptions::default());
        if let Err(error) = importer.ensure_folder() {
            logger.log(
                LogLevel::Info,
                &format!("import folder {} unavailable: {error}", folder.display()),
            );
            return None;
        }
        logger.log(
            LogLevel::Info,
            &format!("import folder: {}", folder.display()),
        );
        Some(ImportThread::spawn(
            importer,
            Arc::clone(library),
            scan_requests,
            Arc::clone(logger),
            periodic,
        ))
    }

    /// Starts the thread that scans the media folders once and then turns change batches
    /// into scans and events, wakes the import thread for changes in the import folder, and
    /// scans files it moved. Watching has begun before the first scan, so a change during
    /// it is not missed.
    fn spawn_watcher(
        mut watch: Watch,
        library: Arc<Library>,
        events: Arc<EventHub>,
        logger: Arc<dyn Logger>,
        scan_requests: Receiver<Vec<PathBuf>>,
        import: Option<ImportWaker>,
    ) -> Watcher {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut scans = Scans::new(library, events, logger);
            scans.first();
            if let Some(import) = &import {
                import.wake();
            }
            while !stopping.load(Ordering::Relaxed) {
                let mut batch = watch.next_batch(Duration::from_millis(500));
                // Files the importer moved are scanned right away (also without OS
                // notifications).
                let requested: Vec<PathBuf> = scan_requests.try_iter().flatten().collect();
                if !requested.is_empty() {
                    batch
                        .get_or_insert_with(ChangeBatch::default)
                        .paths
                        .extend(requested);
                }
                if let (Some(import), Some(batch)) = (&import, &batch) {
                    import.changed(&batch.paths, batch.rescan_all);
                }
                let Some(batch) = batch else {
                    scans.publish_foreign_changes();
                    continue;
                };
                scans.run(&batch);
            }
        });
        Watcher { stop, thread }
    }

    /// Returns the single line printed once startup is complete.
    #[must_use]
    pub fn ready_line(&self) -> String {
        format!(
            "{} ready — serving {}",
            build_info::product_string(),
            self.announce
        )
    }

    /// Returns the address and port the server announces.
    #[must_use]
    pub const fn address(&self) -> SocketAddr {
        self.announce
    }

    /// Returns how library changes are detected.
    #[must_use]
    pub const fn watch_mode(&self) -> WatchMode {
        self.watch_mode
    }

    /// Stops serving, ends all connections and change detection, and releases the port.
    pub async fn stop(self) {
        if let Some(bonjour) = self.bonjour {
            bonjour.stop().await;
        }
        if let Some(ssdp) = self.ssdp {
            ssdp.stop().await;
        }
        self.http.stop().await;
        self.library.stop_scanning();
        if let Some(import) = self.import {
            let _ = tokio::task::spawn_blocking(move || import.stop()).await;
        }
        self.watcher.stop.store(true, Ordering::Relaxed);
        let thread = self.watcher.thread;
        let _ = tokio::task::spawn_blocking(move || thread.join()).await;
    }
}
