//! The import thread: runs the library's importer when something changes in the import
//! folder (decisions Q-IMP-1…5) and logs what happened.
//!
//! The watcher thread wakes it whenever a change batch touches the import folder. It runs
//! again when a waiting file is due (still being copied, or damaged and maybe still
//! arriving), and is otherwise idle: no polling while OS notifications work. With periodic
//! change detection (no notifications) it looks every minute. Files it moves are handed to
//! the watcher thread for scanning, so events are published in one place.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use quickav_library::{ImportOutcome, Importer, Library};

use crate::config::LogLevel;
use crate::log::Logger;

/// A message to the import thread.
enum Message {
    /// Something changed in the import folder.
    Wake,
    /// The server is stopping.
    Stop,
}

/// How long the thread sleeps with nothing to do and OS notifications working (a safety
/// net only).
const IDLE_WAIT: Duration = Duration::from_secs(3600);
/// How often the import folder is looked at without OS notifications.
const PERIODIC_WAIT: Duration = Duration::from_secs(60);

/// The running import thread.
pub(crate) struct ImportThread {
    /// The import folder.
    folder: PathBuf,
    /// Wakes or stops the thread.
    sender: Sender<Message>,
    /// The thread.
    thread: JoinHandle<()>,
}

/// Wakes the import thread from the watcher thread.
#[derive(Clone)]
pub(crate) struct ImportWaker {
    /// The import folder.
    folder: PathBuf,
    /// The thread's channel.
    sender: Sender<Message>,
}

impl ImportWaker {
    /// Wakes the thread.
    pub(crate) fn wake(&self) {
        let _ = self.sender.send(Message::Wake);
    }

    /// Wakes the thread when any path lies in the import folder (or a full rescan ran).
    pub(crate) fn changed(&self, paths: &[PathBuf], rescan_all: bool) {
        if rescan_all || paths.iter().any(|path| path.starts_with(&self.folder)) {
            self.wake();
        }
    }
}

impl ImportThread {
    /// Starts the thread. It imports nothing before it is woken for the first time, after
    /// the startup scan: until then, a file the library has already could look new. Moved
    /// files are sent to
    /// `scan` for the watcher thread to scan.
    pub(crate) fn spawn(
        importer: Importer,
        library: Arc<Library>,
        scan: Sender<Vec<PathBuf>>,
        logger: Arc<dyn Logger>,
        periodic: bool,
    ) -> Self {
        let folder = importer.folder().to_path_buf();
        let (sender, receiver) = channel();
        let thread = std::thread::spawn(move || {
            run(
                &importer,
                &library,
                &receiver,
                &scan,
                logger.as_ref(),
                periodic,
            );
        });
        Self {
            folder,
            sender,
            thread,
        }
    }

    /// A handle for the watcher thread.
    pub(crate) fn waker(&self) -> ImportWaker {
        ImportWaker {
            folder: self.folder.clone(),
            sender: self.sender.clone(),
        }
    }

    /// Stops the thread and waits for it.
    pub(crate) fn stop(self) {
        let _ = self.sender.send(Message::Stop);
        let _ = self.thread.join();
    }
}

/// The thread's loop.
fn run(
    importer: &Importer,
    library: &Library,
    receiver: &Receiver<Message>,
    scan: &Sender<Vec<PathBuf>>,
    logger: &dyn Logger,
    periodic: bool,
) {
    let root = importer
        .folder()
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    // The first wake-up, after the startup scan.
    if !matches!(receiver.recv(), Ok(Message::Wake)) {
        return;
    }
    let mut due = Some(SystemTime::now());
    loop {
        let wait = match due {
            Some(time) => time
                .duration_since(SystemTime::now())
                .unwrap_or(Duration::ZERO),
            None if periodic => PERIODIC_WAIT,
            None => IDLE_WAIT,
        };
        match receiver.recv_timeout(wait) {
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Message::Wake) | Err(RecvTimeoutError::Timeout) => {}
        }
        // Several wake-ups may have queued; one run handles them all.
        while let Ok(message) = receiver.try_recv() {
            if matches!(message, Message::Stop) {
                return;
            }
        }
        match importer.run(library, SystemTime::now()) {
            Ok((outcomes, next)) => {
                let moved = report(&outcomes, &root, logger);
                if !moved.is_empty() {
                    let _ = scan.send(moved);
                }
                due = next;
            }
            Err(error) => {
                logger.log(LogLevel::Info, &format!("import failed: {error}"));
                due = None;
            }
        }
    }
}

/// Logs the outcomes and returns the paths to scan (both ends of every move).
fn report(outcomes: &[ImportOutcome], root: &Path, logger: &dyn Logger) -> Vec<PathBuf> {
    let show = |path: &Path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    let mut moved = Vec::new();
    for outcome in outcomes {
        match outcome {
            ImportOutcome::Imported { from, to } => {
                logger.log(
                    LogLevel::Info,
                    &format!("imported {} → {}", show(from), show(to)),
                );
                moved.extend([from.clone(), to.clone()]);
            }
            ImportOutcome::Renamed { from, to } => {
                logger.log(
                    LogLevel::Info,
                    &format!(
                        "renamed {} → {} (same name as an import)",
                        show(from),
                        show(to)
                    ),
                );
                moved.extend([from.clone(), to.clone()]);
            }
            ImportOutcome::Damaged { path, reason } => logger.log(
                LogLevel::Info,
                &format!("warning: deleted damaged file {}: {reason}", show(path)),
            ),
            ImportOutcome::NotMp4 { path } => logger.log(
                LogLevel::Debug,
                &format!("deleted {}: not an MP4 file", show(path)),
            ),
            ImportOutcome::Duplicate { path } => logger.log(
                LogLevel::Debug,
                &format!("deleted {}: already in the library", show(path)),
            ),
            ImportOutcome::Waiting { path, .. } => logger.log(
                LogLevel::Debug,
                &format!("waiting for {} (still arriving?)", show(path)),
            ),
            ImportOutcome::Failed { path, error } => logger.log(
                LogLevel::Info,
                &format!("could not import {}: {error}", show(path)),
            ),
        }
    }
    moved
}
