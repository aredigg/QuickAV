//! Change detection: OS file notifications where available, periodic rescans otherwise
//! (decision Q-LIB-3), plus a daily safety-net rescan (decision Q-LIB-6).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use crate::error::Result;

/// A set of changes to apply to the library.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ChangeBatch {
    /// Paths that changed (created, modified, removed, renamed from or to), deduplicated.
    pub paths: Vec<PathBuf>,
    /// Whether the whole library should be rescanned (the OS dropped events, or a periodic
    /// or safety-net rescan is due).
    pub rescan_all: bool,
}

/// Timing of change detection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WatchOptions {
    /// Quiet time after the last event before a batch is delivered (lets copies finish and
    /// pairs renames). Default: 2 s.
    pub debounce: Duration,
    /// Longest a batch is held back while events keep arriving. Default: 30 s.
    pub max_delay: Duration,
    /// Interval of full rescans when OS notifications are unavailable. Default: 15 min.
    pub rescan_interval: Duration,
    /// Interval of the safety-net full rescan while OS notifications work. Default: 24 h.
    pub safety_interval: Duration,
}

impl Default for WatchOptions {
    /// 2 s debounce, 30 s maximum delay, 15 min fallback rescans, daily safety net.
    fn default() -> Self {
        Self {
            debounce: Duration::from_secs(2),
            max_delay: Duration::from_secs(30),
            rescan_interval: Duration::from_secs(15 * 60),
            safety_interval: Duration::from_secs(24 * 3600),
        }
    }
}

/// How changes are detected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WatchMode {
    /// OS notifications (inotify, kqueue or FSEvents) with a periodic safety-net rescan.
    Notifications,
    /// Periodic full rescans only (notifications unavailable, e.g. network filesystems or
    /// exhausted watch limits).
    Periodic,
}

/// Delivers [`ChangeBatch`]es for the media roots.
///
/// [`Watch::start`] tries OS notifications first and falls back to periodic rescans when
/// they cannot be set up; [`mode`](Self::mode) tells which one is active.
pub struct Watch {
    /// The OS watcher, kept alive while watching; `None` in periodic mode.
    watcher: Option<RecommendedWatcher>,
    /// Events from the OS watcher.
    events: Option<Receiver<notify::Result<Event>>>,
    /// Timing options.
    options: WatchOptions,
    /// When the next full rescan is due.
    next_full_scan: Instant,
}

impl Watch {
    /// Starts watching `roots`, falling back to periodic rescans when OS notifications are
    /// unavailable for any root.
    #[must_use]
    pub fn start(roots: &[PathBuf], options: WatchOptions) -> Self {
        match Self::notifications(roots, options) {
            Ok(watch) => watch,
            Err(_) => Self::periodic(options),
        }
    }

    /// Starts OS notifications for all roots.
    ///
    /// # Errors
    ///
    /// Fails when the watcher cannot be created or a root cannot be watched.
    pub fn notifications(roots: &[PathBuf], options: WatchOptions) -> Result<Self> {
        let (sender, receiver) = channel();
        let mut watcher = RecommendedWatcher::new(sender, notify::Config::default())?;
        for root in roots {
            watcher.watch(root, RecursiveMode::Recursive)?;
        }
        Ok(Self {
            watcher: Some(watcher),
            events: Some(receiver),
            options,
            next_full_scan: Instant::now() + options.safety_interval,
        })
    }

    /// Uses periodic full rescans only.
    #[must_use]
    pub fn periodic(options: WatchOptions) -> Self {
        Self {
            watcher: None,
            events: None,
            options,
            next_full_scan: Instant::now() + options.rescan_interval,
        }
    }

    /// Returns how changes are detected.
    #[must_use]
    pub const fn mode(&self) -> WatchMode {
        if self.watcher.is_some() {
            WatchMode::Notifications
        } else {
            WatchMode::Periodic
        }
    }

    /// Blocks until the next batch is due, or `timeout` passes (then `None`).
    ///
    /// In notification mode a batch is delivered once events have been quiet for the
    /// debounce time; a full rescan is requested when the OS reports lost events and when
    /// the safety-net interval has passed. In periodic mode a full rescan is requested every
    /// rescan interval.
    pub fn next_batch(&mut self, timeout: Duration) -> Option<ChangeBatch> {
        let deadline = Instant::now() + timeout;
        let interval = match self.mode() {
            WatchMode::Notifications => self.options.safety_interval,
            WatchMode::Periodic => self.options.rescan_interval,
        };
        let full_scan_due = |now: Instant, next: Instant| now >= next;
        let wait_limit = self.next_full_scan.min(deadline);
        let batch = if let Some(events) = &self.events {
            collect_batch(
                events,
                wait_limit,
                self.options.debounce,
                self.options.max_delay,
            )
        } else {
            std::thread::sleep(wait_limit.saturating_duration_since(Instant::now()));
            None
        };
        let now = Instant::now();
        if full_scan_due(now, self.next_full_scan) {
            self.next_full_scan = now + interval;
            let mut batch = batch.unwrap_or_default();
            batch.rescan_all = true;
            return Some(batch);
        }
        batch
    }
}

/// Collects one batch from a stream of watcher events.
///
/// Waits until `wait_until` for a first change; then keeps collecting until no change has
/// arrived for `debounce`, or `max_delay` has passed since the first one. Returns `None`
/// when nothing changed in time. Reads (see [`is_change`]) are skipped and do not extend
/// the waiting. Paths are deduplicated and sorted; an event flagged as needing a rescan (or
/// a watcher error) sets [`ChangeBatch::rescan_all`].
#[must_use]
pub fn collect_batch(
    events: &Receiver<notify::Result<Event>>,
    wait_until: Instant,
    debounce: Duration,
    max_delay: Duration,
) -> Option<ChangeBatch> {
    let first = next_change(events, wait_until)?;
    let started = Instant::now();
    let mut paths = BTreeSet::new();
    let mut rescan_all = false;
    let mut absorb = |event: notify::Result<Event>| match event {
        Ok(event) => {
            rescan_all |= event.need_rescan();
            paths.extend(event.paths);
        }
        Err(_) => rescan_all = true,
    };
    absorb(first);
    loop {
        // Quiet for `debounce` after the last change, but never past `max_delay`.
        let quiet_until = (Instant::now() + debounce).min(started + max_delay);
        match next_change(events, quiet_until) {
            Some(event) => absorb(event),
            None => break,
        }
    }
    Some(ChangeBatch {
        paths: paths.into_iter().collect(),
        rescan_all,
    })
}

/// Waits until `until` for the next event that may be a change, skipping reads.
fn next_change(
    events: &Receiver<notify::Result<Event>>,
    until: Instant,
) -> Option<notify::Result<Event>> {
    loop {
        match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Ok(event)) if !is_change(&event) => {}
            Ok(event) => return Some(event),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// Whether an event may mean that a file changed.
///
/// Reads cannot: opening, reading and closing without writing (inotify reports these, and
/// so do FreeBSD's watchers) are skipped. Otherwise every client stream and every check by
/// the server itself, which reads the file, would trigger another check. Closing a file
/// after writing it counts (a copy has finished), as do events asking for a rescan.
#[must_use]
fn is_change(event: &Event) -> bool {
    use notify::event::{AccessKind, AccessMode, EventKind};
    if event.need_rescan() {
        return true;
    }
    match event.kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    }
}

/// Unit tests for batching (the OS watcher itself is covered by an integration test).
#[cfg(test)]
mod tests {
    use super::{Watch, WatchMode, WatchOptions, collect_batch};
    use notify::event::{Event, EventKind, Flag};
    use std::path::PathBuf;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    /// Builds a modify event for the given paths.
    fn event(paths: &[&str]) -> Event {
        let mut event = Event::new(EventKind::Any);
        for path in paths {
            event = event.add_path(PathBuf::from(path));
        }
        event
    }

    /// Events are merged and deduplicated until the stream is quiet.
    #[test]
    fn merges_until_quiet() {
        let (sender, receiver) = channel();
        sender.send(Ok(event(&["/m/b.mp4", "/m/a.mp4"]))).unwrap();
        sender.send(Ok(event(&["/m/a.mp4"]))).unwrap();
        let batch = collect_batch(
            &receiver,
            Instant::now(),
            Duration::from_millis(20),
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(
            batch.paths,
            [PathBuf::from("/m/a.mp4"), PathBuf::from("/m/b.mp4")]
        );
        assert!(!batch.rescan_all);
    }

    /// Nothing within the wait time gives no batch.
    #[test]
    fn times_out_without_events() {
        let (_sender, receiver) = channel::<notify::Result<Event>>();
        let deadline = Instant::now() + Duration::from_millis(20);
        assert!(
            collect_batch(
                &receiver,
                deadline,
                Duration::from_millis(10),
                Duration::from_secs(1)
            )
            .is_none()
        );
    }

    /// A lost-events flag or a watcher error asks for a full rescan.
    #[test]
    fn rescan_flag_and_errors() {
        let (sender, receiver) = channel();
        sender
            .send(Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)))
            .unwrap();
        let batch = collect_batch(
            &receiver,
            Instant::now(),
            Duration::from_millis(10),
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(batch.rescan_all);

        sender.send(Err(notify::Error::generic("lost"))).unwrap();
        let batch = collect_batch(
            &receiver,
            Instant::now(),
            Duration::from_millis(10),
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(batch.rescan_all);
    }

    /// A continuous stream is cut off at the maximum delay.
    #[test]
    fn max_delay_caps_batching() {
        let (sender, receiver) = channel();
        let feeder = std::thread::spawn(move || {
            for _ in 0..50 {
                if sender.send(Ok(event(&["/m/x.mp4"]))).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let started = Instant::now();
        let batch = collect_batch(
            &receiver,
            Instant::now() + Duration::from_secs(1),
            Duration::from_millis(50),
            Duration::from_millis(60),
        );
        assert!(batch.is_some());
        assert!(started.elapsed() < Duration::from_millis(200));
        drop(receiver);
        feeder.join().unwrap();
    }

    /// Reading a file (open, read, close without writing) is not a change: the server's
    /// own reads would otherwise trigger endless rechecks.
    #[test]
    fn ignores_reads() {
        use notify::event::{AccessKind, AccessMode};
        let (sender, receiver) = channel();
        for kind in [
            AccessKind::Open(AccessMode::Any),
            AccessKind::Read,
            AccessKind::Close(AccessMode::Read),
            AccessKind::Any,
        ] {
            let read = Event::new(EventKind::Access(kind)).add_path(PathBuf::from("/m/a.mp4"));
            sender.send(Ok(read)).unwrap();
        }
        let deadline = Instant::now() + Duration::from_millis(50);
        assert!(
            collect_batch(
                &receiver,
                deadline,
                Duration::from_millis(10),
                Duration::from_secs(1)
            )
            .is_none()
        );
    }

    /// Closing a file after writing it is a change (a copy has finished).
    #[test]
    fn close_after_write_is_a_change() {
        use notify::event::{AccessKind, AccessMode};
        let (sender, receiver) = channel();
        let written = Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write)))
            .add_path(PathBuf::from("/m/a.mp4"));
        sender.send(Ok(written)).unwrap();
        let batch = collect_batch(
            &receiver,
            Instant::now() + Duration::from_millis(50),
            Duration::from_millis(10),
            Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(batch.paths, [PathBuf::from("/m/a.mp4")]);
    }

    /// Periodic mode asks for a full rescan once the interval has passed.
    #[test]
    fn periodic_mode_rescans() {
        let options = WatchOptions {
            rescan_interval: Duration::from_millis(10),
            ..WatchOptions::default()
        };
        let mut watch = Watch::periodic(options);
        assert_eq!(watch.mode(), WatchMode::Periodic);
        let batch = watch.next_batch(Duration::from_secs(1)).unwrap();
        assert!(batch.rescan_all);
    }
}
