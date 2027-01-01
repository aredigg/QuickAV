//! The media library: scanning, reconciliation with the index, and the browse views.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use quickav_core::{Category, Fingerprint};
use quickav_media::{Probe, Probed};
use rusqlite::{Connection, OptionalExtension, params};

use crate::access::{Access, restrict};
use crate::background::{self, Background, BackgroundScope};
use crate::error::{LibraryError, Result};
use crate::fs::FileSystem;
use crate::index::{
    self, Fields, FileState, Known, SUMMARY_COLUMN_COUNT, SUMMARY_COLUMNS, summary_from_row,
};
use crate::lists::ListOptions;
use crate::model::{
    Album, Change, ChangeKind, Group, ItemId, ItemSummary, LibraryItem, Page, ScanReport,
};
use crate::readers::{Reader, Readers};
use crate::scan::{ScanResult, ScannedFile, Scanner};

/// A source of the current time, injectable so tests control retention and timestamps.
pub trait Clock: Send + Sync {
    /// Returns the current time in seconds since the Unix epoch.
    fn now(&self) -> i64;
}

/// The system clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    /// Reads `SystemTime::now()`; a clock before 1970 counts as 0.
    fn now(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            })
    }
}

/// Tunable library behaviour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LibraryOptions {
    /// How long a missing item is kept (so a returning file keeps its ID and state), in
    /// seconds. Default: 30 days.
    pub missing_retention_secs: i64,
    /// Number of files probed in parallel during a scan. Default: 4.
    pub probe_threads: usize,
    /// Number of change-log entries kept for clients catching up. Default: 10 000.
    pub change_log_length: u64,
}

impl Default for LibraryOptions {
    /// 30-day retention, 4 probe threads, 10 000 change-log entries.
    fn default() -> Self {
        Self {
            missing_retention_secs: 30 * 24 * 3600,
            probe_threads: 4,
            change_log_length: 10_000,
        }
    }
}

/// The outcome of probing one file during a scan.
enum ProbeOutcome {
    /// The file is media with a category.
    Media(Box<Probed>, Category),
    /// The file could not be used; the reason is recorded.
    Failed(String),
}

/// The QuickAV media library.
///
/// Owns the SQLite index and knows the media roots. Scans reconcile the files on disk with
/// the index: unchanged files (same size and modification time) are not probed again;
/// changed files keep their ID; new files that match a vanished or missing item by
/// fingerprint take over that item's ID (rename/move); vanished files are kept as missing
/// for [`LibraryOptions::missing_retention_secs`]. Every change is logged with a sequence
/// number for push notifications.
///
/// All methods take `&self`, so a `Library` can be shared between threads (the server wraps
/// it in an `Arc`). Writes go one after the other over one connection; reads have
/// connections of their own and wait neither for writes nor for each other.
pub struct Library {
    /// The index connection that writes.
    pub(crate) conn: Mutex<Connection>,
    /// The connections that read; `None` for an index in memory, which has only `conn`.
    readers: Option<Readers>,
    /// The filesystem the media lives on.
    pub(crate) fs: Arc<dyn FileSystem>,
    /// The configured media roots (as given).
    pub(crate) roots: Vec<PathBuf>,
    /// The probe used for new and changed files.
    pub(crate) probe: Probe,
    /// The time source.
    pub(crate) clock: Arc<dyn Clock>,
    /// Behaviour options.
    pub(crate) options: LibraryOptions,
    /// Set when no scan should go on (the server is stopping).
    stop_scanning: AtomicBool,
}

/// The paths that a scan did not find.
fn missing_from<'a>(
    seen: &HashSet<&Path>,
    paths: impl Iterator<Item = &'a PathBuf>,
) -> Vec<PathBuf> {
    paths
        .filter(|path| !seen.contains(path.as_path()))
        .cloned()
        .collect()
}

impl Library {
    /// Opens the library with its index at `database` (created if missing).
    ///
    /// # Errors
    ///
    /// Fails when the system SQLite is too old, the database cannot be opened, or its
    /// schema is newer than this build.
    pub fn open(
        database: &Path,
        roots: Vec<PathBuf>,
        fs: Arc<dyn FileSystem>,
        clock: Arc<dyn Clock>,
        options: LibraryOptions,
    ) -> Result<Self> {
        let conn = index::open(Some(database))?;
        let readers = Some(Readers::new(database));
        Self::with_connection(conn, readers, roots, fs, clock, options)
    }

    /// Opens a library with a private in-memory index (tests, throw-away use).
    ///
    /// # Errors
    ///
    /// Fails when the system SQLite is too old.
    pub fn open_in_memory(
        roots: Vec<PathBuf>,
        fs: Arc<dyn FileSystem>,
        clock: Arc<dyn Clock>,
        options: LibraryOptions,
    ) -> Result<Self> {
        Self::with_connection(index::open(None)?, None, roots, fs, clock, options)
    }

    /// Builds the library around an opened connection.
    #[expect(clippy::unnecessary_wraps, reason = "keeps the constructors uniform")]
    fn with_connection(
        conn: Connection,
        readers: Option<Readers>,
        roots: Vec<PathBuf>,
        fs: Arc<dyn FileSystem>,
        clock: Arc<dyn Clock>,
        options: LibraryOptions,
    ) -> Result<Self> {
        Ok(Self {
            conn: Mutex::new(conn),
            readers,
            fs,
            roots,
            probe: Probe::default(),
            clock,
            options,
            stop_scanning: AtomicBool::new(false),
        })
    }

    /// A connection to read with: the last committed state, without waiting for writes.
    pub(crate) fn read(&self) -> Result<Reader<'_>> {
        match &self.readers {
            Some(readers) => readers.get(),
            None => self.conn().map(Reader::Writer),
        }
    }

    /// Locks the connection that writes. For writes only: reads use [`read`](Self::read).
    pub(crate) fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| LibraryError::Poisoned)
    }

    /// Returns the configured media roots.
    #[must_use]
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Returns the import folder: `Import` in the first media root (decision Q-IMP-2), or
    /// `None` when no root exists.
    #[must_use]
    pub fn import_folder(&self) -> Option<PathBuf> {
        let scanner = Scanner::new(self.fs.as_ref(), &self.roots).stopping(&self.stop_scanning);
        scanner
            .roots()
            .first()
            .map(|root| root.join(crate::scan::IMPORT_FOLDER))
    }

    /// Returns whether a present item has this fingerprint (the same media data is
    /// already in the library). Missing items do not count: a file that comes back is
    /// restored, not refused.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn has_present_fingerprint(&self, fingerprint: &Fingerprint) -> Result<bool> {
        let conn = self.read()?;
        index::present_with_fingerprint(&conn, fingerprint)
    }

    /// Ends the running scan, and every later one, with [`LibraryError::Stopped`]: for
    /// closing the library without waiting for a long scan. Nothing of a stopped scan is
    /// kept; the next time the library opens, a scan finds the same files again.
    pub fn stop_scanning(&self) {
        self.stop_scanning.store(true, Ordering::Relaxed);
    }

    /// Fails once scanning was stopped.
    fn check_scanning(&self) -> Result<()> {
        if self.stop_scanning.load(Ordering::Relaxed) {
            return Err(LibraryError::Stopped);
        }
        Ok(())
    }

    /// Scans all media roots.
    ///
    /// # Errors
    ///
    /// Fails on database errors and when [stopped](Self::stop_scanning); unreadable files
    /// and directories are reported in the [`ScanReport`] instead.
    pub fn scan_all(&self) -> Result<ScanReport> {
        let scanner = Scanner::new(self.fs.as_ref(), &self.roots).stopping(&self.stop_scanning);
        let scopes = scanner.roots().to_vec();
        self.reconcile(&scanner, &scopes)
    }

    /// Rescans only the given paths (files or directories, existing or deleted), as
    /// reported by file-change notifications. Paths outside the roots are ignored.
    ///
    /// # Errors
    ///
    /// Fails on database errors and when [stopped](Self::stop_scanning).
    pub fn scan_paths(&self, paths: &[PathBuf]) -> Result<ScanReport> {
        let scanner = Scanner::new(self.fs.as_ref(), &self.roots).stopping(&self.stop_scanning);
        let mut scopes: Vec<PathBuf> = paths
            .iter()
            .filter_map(|path| self.normalize(path))
            .filter(|path| {
                scanner.is_inside_roots(path)
                    && !scanner.is_in_import_folder(path)
                    && !is_hidden_below_root(path, scanner.roots())
            })
            .collect();
        scopes.sort();
        // Drop scopes contained in another scope.
        let mut minimal: Vec<PathBuf> = Vec::new();
        for scope in scopes {
            if !minimal.iter().any(|kept| scope.starts_with(kept)) {
                minimal.push(scope);
            }
        }
        if minimal.is_empty() {
            return Ok(ScanReport::default());
        }
        self.reconcile(&scanner, &minimal)
    }

    /// Canonicalizes a path that may no longer exist: the nearest existing ancestor is
    /// canonicalized and the remaining components are appended.
    fn normalize(&self, path: &Path) -> Option<PathBuf> {
        let mut missing: Vec<&std::ffi::OsStr> = Vec::new();
        let mut current = path;
        loop {
            if let Ok(canonical) = self.fs.canonicalize(current) {
                let mut result = canonical;
                for name in missing.iter().rev() {
                    result.push(name);
                }
                return Some(result);
            }
            missing.push(current.file_name()?);
            current = current.parent()?;
        }
    }

    /// Finds the files below `scopes`. Fails when scanning was stopped: a walk cut short
    /// must not count as files gone.
    fn walk(&self, scanner: &Scanner<'_>, scopes: &[PathBuf]) -> Result<ScanResult> {
        let found = scanner.scan(scopes);
        self.check_scanning()?;
        Ok(found)
    }

    /// Reconciles the files found below `scopes` with the index.
    fn reconcile(&self, scanner: &Scanner<'_>, scopes: &[PathBuf]) -> Result<ScanReport> {
        let found = self.walk(scanner, scopes)?;
        let mut report = ScanReport {
            unreadable: found.unreadable,
            skipped_links: found.skipped_links,
            ..ScanReport::default()
        };

        let (known, failures) = {
            let conn = self.read()?;
            (
                index::known_under(&conn, scopes)?,
                index::failures_under(&conn, scopes)?,
            )
        };
        let known_by_path: HashMap<&Path, &Known> =
            known.iter().map(|row| (row.path.as_path(), row)).collect();

        let mut to_probe: Vec<&ScannedFile> = Vec::new();
        for file in &found.files {
            let stamp = (file.size, file.modified_ns);
            match known_by_path.get(file.path.as_path()) {
                Some(row) if (row.size, row.modified_ns) == stamp => report.unchanged += 1,
                _ if failures.get(&file.path) == Some(&stamp) => {}
                _ => to_probe.push(file),
            }
        }

        // Probing reads files and can take a while; the database is not locked meanwhile.
        let outcomes = self.probe_files(&to_probe)?;

        let now = self.clock.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let seen: HashSet<&Path> = found.files.iter().map(|file| file.path.as_path()).collect();
        let mut vanished: HashMap<Fingerprint, Vec<ItemId>> = HashMap::new();
        for row in known
            .iter()
            .filter(|row| !seen.contains(row.path.as_path()))
        {
            vanished.entry(row.fingerprint).or_default().push(row.id);
        }

        let mut new_files = Vec::new();
        for (file, outcome) in to_probe.iter().zip(outcomes) {
            let (probed, category) = match outcome {
                ProbeOutcome::Media(probed, category) => (probed, category),
                ProbeOutcome::Failed(error) => {
                    index::record_failure(
                        &tx,
                        &file.path,
                        file.size,
                        file.modified_ns,
                        &error,
                        now,
                    )?;
                    report.failed.push((file.path.clone(), error));
                    continue;
                }
            };
            index::forget_failures(&tx, std::slice::from_ref(&file.path))?;
            let state = FileState {
                path: &file.path,
                size: file.size,
                modified_ns: file.modified_ns,
                fingerprint: probed.fingerprint,
            };
            let fields = Fields::derive(&probed.info, category, &file.path);
            if let Some(row) = known_by_path.get(file.path.as_path()) {
                index::update_item(&tx, row.id, state, &probed.info, &fields, now)?;
                index::record_change(&tx, row.id, ChangeKind::Updated, now)?;
                report.updated += 1;
            } else {
                new_files.push((state, probed, fields));
            }
        }

        // New paths second: the vanished set is complete, so a rename inside this scan
        // finds its old item, before items are marked missing.
        for (state, probed, fields) in new_files {
            self.check_scanning()?;
            let reused = vanished.get_mut(&state.fingerprint).and_then(Vec::pop);
            let reused = match reused {
                Some(id) => Some(id),
                None => index::missing_with_fingerprint(&tx, &state.fingerprint)?,
            };
            if let Some(id) = reused {
                // Release the old path first; it may still be held by this item.
                index::mark_missing(&tx, id, now)?;
                index::update_item(&tx, id, state, &probed.info, &fields, now)?;
                index::record_change(&tx, id, ChangeKind::Moved, now)?;
                report.moved += 1;
            } else {
                let id = index::insert_item(&tx, state, &probed.info, &fields, now)?;
                index::record_change(&tx, id, ChangeKind::Added, now)?;
                report.added += 1;
            }
        }
        let gone_failures = missing_from(&seen, failures.keys());
        self.finish_scan(
            &tx,
            vanished.into_values().flatten(),
            &gone_failures,
            &mut report,
            now,
        )?;
        tx.commit()?;
        Ok(report)
    }

    /// Final bookkeeping of a scan, inside its transaction: marks vanished items missing,
    /// forgets failures of deleted files, purges items missing past the retention period,
    /// bounds the change log and counts duplicate groups.
    fn finish_scan(
        &self,
        tx: &Connection,
        vanished: impl Iterator<Item = ItemId>,
        gone_failures: &[PathBuf],
        report: &mut ScanReport,
        now: i64,
    ) -> Result<()> {
        for id in vanished {
            index::mark_missing(tx, id, now)?;
            index::record_change(tx, id, ChangeKind::Removed, now)?;
            report.removed += 1;
        }
        index::forget_failures(tx, gone_failures)?;
        for id in index::purge_missing(tx, now - self.options.missing_retention_secs)? {
            index::record_change(tx, id, ChangeKind::Purged, now)?;
            report.purged += 1;
        }
        index::prune_changes(tx, self.options.change_log_length)?;
        report.duplicate_groups = index::duplicate_group_count(tx)?;
        Ok(())
    }

    /// Probes files on up to [`LibraryOptions::probe_threads`] threads, returning the
    /// outcomes in input order. Fails when scanning was stopped.
    fn probe_files(&self, files: &[&ScannedFile]) -> Result<Vec<ProbeOutcome>> {
        let threads = self
            .options
            .probe_threads
            .clamp(1, 64)
            .min(files.len().max(1));
        let next = Mutex::new(0_usize);
        let results: Mutex<Vec<Option<ProbeOutcome>>> =
            Mutex::new((0..files.len()).map(|_| None).collect());
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    while self.check_scanning().is_ok() {
                        let index = {
                            let mut next = next
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            let index = *next;
                            *next += 1;
                            index
                        };
                        let Some(file) = files.get(index) else { break };
                        let outcome = self.probe_one(&file.path);
                        results
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)[index] =
                            Some(outcome);
                    }
                });
            }
        });
        self.check_scanning()?;
        Ok(results
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .into_iter()
            .map(|outcome| outcome.unwrap_or_else(|| ProbeOutcome::Failed("not probed".to_owned())))
            .collect())
    }

    /// Opens and probes one file, deciding its category.
    fn probe_one(&self, path: &Path) -> ProbeOutcome {
        let probed = self
            .fs
            .open(path)
            .map_err(|error| error.to_string())
            .and_then(|source| {
                self.probe
                    .probe_full(source.as_ref())
                    .map_err(|error| error.to_string())
            });
        match probed {
            Ok(probed) => match probed.info.category() {
                Some(category) => ProbeOutcome::Media(Box::new(probed), category),
                None => ProbeOutcome::Failed("no audio or video tracks".to_owned()),
            },
            Err(error) => ProbeOutcome::Failed(error),
        }
    }

    // ----- Views ---------------------------------------------------------------------------

    /// Runs a summary query and collects the rows.
    fn summaries(
        &self,
        access: Access,
        sql: &str,
        params: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<ItemSummary>> {
        let conn = self.read()?;
        let mut statement = conn.prepare(&restrict(sql, access))?;
        let rows = statement.query_map(params, summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Runs a grouping query returning `(key, title, count, year, representative)` rows.
    fn groups(
        &self,
        access: Access,
        sql: &str,
        params: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<Group>> {
        let conn = self.read()?;
        let mut statement = conn.prepare(&restrict(sql, access))?;
        let rows = statement.query_map(params, |row| {
            Ok(Group {
                key: row.get(0)?,
                title: row.get(1)?,
                count: row.get(2)?,
                year: row.get(3)?,
                representative: ItemId(row.get(4)?),
                genre: None,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Returns the number of visible items in each category (categories without items are
    /// included with zero), in [`Category::ALL`] order.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn category_counts(&self, access: Access) -> Result<Vec<(Category, u32)>> {
        let conn = self.read()?;
        let mut statement = conn.prepare(&restrict(
            "SELECT category, COUNT(*) FROM items WHERE path IS NOT NULL AND hidden = 0 GROUP BY category",
            access,
        ))?;
        let counts: HashMap<String, u32> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Category::ALL
            .iter()
            .map(|c| (*c, counts.get(c.id()).copied().unwrap_or(0)))
            .collect())
    }

    /// Lists the items of a category in title order (the Movies and Standalone grids).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn items(
        &self,
        category: Category,
        page: Page,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        self.list_items(category, &ListOptions::default(), page, access)
    }

    /// Lists the shows (Shows category), by name.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn shows(&self, access: Access) -> Result<Vec<Group>> {
        self.list_shows(&ListOptions::default(), access)
    }

    /// Lists the channels (Channels category), by name.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn channels(&self, access: Access) -> Result<Vec<Group>> {
        self.list_channels(&ListOptions::default(), access)
    }

    /// Lists the seasons of a show (key: the season number as text).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn seasons(&self, show: &str, access: Access) -> Result<Vec<Group>> {
        self.groups(
            access,
            &format!(
                "SELECT CAST(season AS TEXT), 'Season ' || season, COUNT(*), MAX(year),
                     (SELECT id FROM items i2 WHERE i2.category = 'shows' AND i2.show = items.show
                      AND i2.season IS items.season AND i2.path IS NOT NULL AND i2.hidden = 0
                      ORDER BY {} LIMIT 1)
                 FROM items WHERE path IS NOT NULL AND hidden = 0 AND category = 'shows' AND show = ?1
                 GROUP BY season ORDER BY season",
                index::episode_order("i2.")
            ),
            &[&show],
        )
    }

    /// Lists the episodes of one season of a show, in episode order.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn episodes(&self, show: &str, season: u32, access: Access) -> Result<Vec<ItemSummary>> {
        self.list_episodes(show, season, &ListOptions::default(), access)
    }

    /// Lists the groupings of a channel (Videos, Shorts, Live, playlists). Items without a
    /// grouping are not listed here; [`channel_episodes`](Self::channel_episodes) with
    /// `None` returns everything.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn channel_groupings(&self, channel: &str, access: Access) -> Result<Vec<Group>> {
        self.groups(
            access,
            "SELECT grouping, grouping, COUNT(*), MAX(year), MIN(id)
             FROM items WHERE path IS NOT NULL AND hidden = 0 AND category = 'channels' AND show = ?1
             AND grouping IS NOT NULL GROUP BY grouping ORDER BY lower(grouping)",
            &[&channel],
        )
    }

    /// Lists a channel's episodes in episode order, optionally only one grouping.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn channel_episodes(
        &self,
        channel: &str,
        grouping: Option<&str>,
        page: Page,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        self.list_channel_episodes(channel, grouping, &ListOptions::default(), page, access)
    }

    /// Lists the albums (Music), by artist then title.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn albums(&self, page: Page, access: Access) -> Result<Vec<Album>> {
        let conn = self.read()?;
        let mut statement = conn.prepare(&restrict(
            "SELECT album_artist, album, COUNT(*), MAX(year), MIN(id), MAX(explicit),
                 SUM(duration_ms), MIN(genre) FROM items
             WHERE path IS NOT NULL AND hidden = 0 AND category = 'music' AND album IS NOT NULL
             GROUP BY album_artist, album ORDER BY lower(album_artist), lower(album)
             LIMIT ?1 OFFSET ?2",
            access,
        ))?;
        let rows = statement.query_map(params![page.limit, page.offset], |row| {
            Ok(Album {
                artist: row.get(0)?,
                title: row.get(1)?,
                tracks: row.get(2)?,
                year: row.get(3)?,
                representative: ItemId(row.get(4)?),
                explicit: row.get(5)?,
                duration: row
                    .get::<_, Option<i64>>(6)?
                    .map(|ms| std::time::Duration::from_millis(u64::try_from(ms).unwrap_or(0))),
                genre: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Lists the tracks of an album in disc and track order.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn album_tracks(
        &self,
        artist: &str,
        album: &str,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        self.summaries(
            access,
            &format!(
                "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
                 AND category = 'music' AND album_artist = ?1 AND album = ?2
                 ORDER BY disc IS NULL, disc, track IS NULL, track, sort_key, id"
            ),
            &[&artist, &album],
        )
    }

    /// Lists the music artists (by album artist), by name.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn artists(&self, access: Access) -> Result<Vec<Group>> {
        self.groups(
            access,
            "SELECT album_artist, album_artist, COUNT(*), MAX(year), MIN(id)
             FROM items WHERE path IS NOT NULL AND hidden = 0 AND category = 'music'
             GROUP BY album_artist ORDER BY lower(album_artist)",
            &[],
        )
    }

    /// Lists an artist's music videos (Music items without an album), by title.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn music_videos(&self, artist: &str, access: Access) -> Result<Vec<ItemSummary>> {
        self.summaries(
            access,
            &format!(
                "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
                 AND category = 'music' AND album_artist = ?1 AND album IS NULL ORDER BY sort_key, id"
            ),
            &[&artist],
        )
    }

    /// Lists the most recently added items, optionally of one category.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn recently_added(
        &self,
        category: Option<Category>,
        limit: u32,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        self.summaries(
            access,
            &format!(
                "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
                 AND (?1 IS NULL OR category = ?1) ORDER BY added_at DESC, id DESC LIMIT ?2"
            ),
            &[&category.map(Category::id), &limit],
        )
    }

    /// Finds items whose title, show/channel, artist, album, grouping, keywords, genre or
    /// episode ID contain `query` (case-insensitive).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn search(&self, query: &str, limit: u32, access: Access) -> Result<Vec<ItemSummary>> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        self.summaries(
            access,
            &format!(
                "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
                 AND instr(search_text, ?1) > 0 ORDER BY sort_key, id LIMIT ?2"
            ),
            &[&needle, &limit],
        )
    }

    /// Returns the background image for an item (or its show, channel, album or artist),
    /// when there is one. Locked items have none for a restricted client.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn background(
        &self,
        id: ItemId,
        scope: BackgroundScope,
        access: Access,
    ) -> Result<Option<Background>> {
        let Some(item) = self.item(id, access)? else {
            return Ok(None);
        };
        let Some(root) = self.roots.iter().find(|root| item.path.starts_with(root)) else {
            return Ok(None);
        };
        Ok(background::find(self.fs.as_ref(), root, &item.path, scope))
    }

    /// Returns the full description of an item, when it exists and is present.
    ///
    /// # Errors
    ///
    /// Fails on database errors or when the stored description cannot be decoded.
    pub fn item(&self, id: ItemId, access: Access) -> Result<Option<LibraryItem>> {
        let conn = self.read()?;
        let lock = if access == Access::Restricted {
            " AND +locked = 0"
        } else {
            ""
        };
        let row = conn
            .query_row(
                &format!(
                    "SELECT {SUMMARY_COLUMNS}, path, size, fingerprint, info FROM items
                     WHERE id = ?1 AND path IS NOT NULL{lock}"
                ),
                params![id.0],
                |row| {
                    Ok((
                        summary_from_row(row)?,
                        row.get::<_, Vec<u8>>(SUMMARY_COLUMN_COUNT)?,
                        row.get::<_, i64>(SUMMARY_COLUMN_COUNT + 1)?,
                        row.get::<_, Vec<u8>>(SUMMARY_COLUMN_COUNT + 2)?,
                        row.get::<_, String>(SUMMARY_COLUMN_COUNT + 3)?,
                    ))
                },
            )
            .optional()?;
        let Some((summary, path, size, fingerprint, info)) = row else {
            return Ok(None);
        };
        let mut digest = [0_u8; 32];
        let length = fingerprint.len().min(32);
        digest[..length].copy_from_slice(&fingerprint[..length]);
        Ok(Some(LibraryItem {
            summary,
            path: index::bytes_path(&path),
            size: u64::try_from(size).unwrap_or(0),
            fingerprint: Fingerprint(digest),
            info: serde_json::from_str(&info)?,
        }))
    }

    /// Loads the media descriptions of several items at once (for evaluating playability
    /// of a page of results). Unknown or missing items are left out.
    ///
    /// # Errors
    ///
    /// Fails on database errors or when a stored description cannot be decoded.
    pub fn media_infos(&self, ids: &[ItemId]) -> Result<HashMap<ItemId, quickav_core::MediaInfo>> {
        let conn = self.read()?;
        let mut statement =
            conn.prepare("SELECT info FROM items WHERE id = ?1 AND path IS NOT NULL")?;
        let mut infos = HashMap::with_capacity(ids.len());
        for &id in ids {
            let info: Option<String> = statement
                .query_row(params![id.0], |row| row.get(0))
                .optional()?;
            if let Some(info) = info {
                infos.insert(id, serde_json::from_str(&info)?);
            }
        }
        Ok(infos)
    }

    /// Lists groups of present items with the same fingerprint (duplicates), hidden ones
    /// included so they can be un-hidden.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn duplicates(&self, access: Access) -> Result<Vec<Vec<ItemSummary>>> {
        let conn = self.read()?;
        // Hidden items are included on purpose (so they can be un-hidden); locked ones are
        // not, in the restricted view.
        let lock = if access == Access::Restricted {
            " AND +locked = 0"
        } else {
            ""
        };
        let mut statement = conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS}, fingerprint FROM items WHERE path IS NOT NULL{lock} AND fingerprint IN
             (SELECT fingerprint FROM items WHERE path IS NOT NULL{lock} GROUP BY fingerprint HAVING COUNT(*) > 1)
             ORDER BY fingerprint, id"
        ))?;
        let rows = statement.query_map([], |row| {
            Ok((
                summary_from_row(row)?,
                row.get::<_, Vec<u8>>(SUMMARY_COLUMN_COUNT)?,
            ))
        })?;
        let mut groups: Vec<(Vec<u8>, Vec<ItemSummary>)> = Vec::new();
        for row in rows {
            let (summary, fingerprint) = row?;
            match groups.last_mut() {
                Some((last, group)) if *last == fingerprint => group.push(summary),
                _ => groups.push((fingerprint, vec![summary])),
            }
        }
        Ok(groups.into_iter().map(|(_, group)| group).collect())
    }

    /// Hides or shows an item (used for duplicates; needs no write access to the media).
    /// Returns whether the item exists.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn set_hidden(&self, id: ItemId, hidden: bool) -> Result<bool> {
        let now = self.clock.now();
        let conn = self.conn()?;
        let updated = conn.execute(
            "UPDATE items SET hidden = ?2, changed_at = ?3 WHERE id = ?1 AND hidden != ?2",
            params![id.0, hidden, now],
        )?;
        if updated > 0 {
            index::record_change(&conn, id, ChangeKind::Updated, now)?;
        }
        let exists: Option<i64> = conn
            .query_row("SELECT id FROM items WHERE id = ?1", params![id.0], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(exists.is_some())
    }

    /// Returns library-wide numbers (for the admin tool's status).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn stats(&self) -> Result<crate::model::LibraryStats> {
        let conn = self.read()?;
        let count = |sql: &str| -> Result<u64> {
            let value: i64 = conn.query_row(sql, [], |row| row.get(0))?;
            Ok(u64::try_from(value).unwrap_or(0))
        };
        Ok(crate::model::LibraryStats {
            items: count("SELECT COUNT(*) FROM items WHERE path IS NOT NULL")?,
            missing: count("SELECT COUNT(*) FROM items WHERE path IS NULL")?,
            hidden: count("SELECT COUNT(*) FROM items WHERE path IS NOT NULL AND hidden = 1")?,
            locked: count("SELECT COUNT(*) FROM items WHERE path IS NOT NULL AND locked = 1")?,
            failures: count("SELECT COUNT(*) FROM failures")?,
            profiles: count("SELECT COUNT(*) FROM profiles")?,
        })
    }

    /// Returns the library's update ID: the sequence number of the newest change (0 for an
    /// empty library). It increases with every visible change.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn update_id(&self) -> Result<u64> {
        let conn = self.read()?;
        let seq: Option<i64> =
            conn.query_row("SELECT MAX(seq) FROM changes", [], |row| row.get(0))?;
        Ok(seq.map_or(0, |seq| u64::try_from(seq).unwrap_or(0)))
    }

    /// Returns up to `limit` changes after sequence number `after`, oldest first. When
    /// `after` is older than the retained log, the result starts at the oldest retained
    /// change (the caller should then reload everything).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn changes_since(&self, after: u64, limit: u32) -> Result<Vec<Change>> {
        let conn = self.read()?;
        let mut statement = conn.prepare(
            "SELECT seq, item_id, kind, at FROM changes WHERE seq > ?1 ORDER BY seq LIMIT ?2",
        )?;
        let rows = statement.query_map(params![index::to_i64(after), limit], |row| {
            let kind: String = row.get(2)?;
            Ok(Change {
                seq: u64::try_from(row.get::<_, i64>(0)?).unwrap_or(0),
                item: ItemId(row.get(1)?),
                kind: ChangeKind::from_id(&kind).unwrap_or(ChangeKind::Updated),
                at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Whether a path has a hidden (dot) component below its media root.
fn is_hidden_below_root(path: &Path, roots: &[PathBuf]) -> bool {
    roots
        .iter()
        .find_map(|root| path.strip_prefix(root).ok())
        .is_some_and(|relative| {
            relative.components().any(|component| {
                matches!(component, Component::Normal(name) if name.to_string_lossy().starts_with('.'))
            })
        })
}
