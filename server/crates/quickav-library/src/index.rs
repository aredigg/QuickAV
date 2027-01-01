//! The SQLite index: schema management and the row-level operations the library builds on.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use quickav_core::{Category, Fingerprint, MediaInfo, MediaKind};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};

use crate::error::{LibraryError, Result};
use crate::model::{ChangeKind, ItemId, ItemSummary};

/// Oldest SQLite accepted (`RETURNING`, window functions, UPSERT).
const MIN_SQLITE_NUMBER: i32 = 3_035_000;
/// [`MIN_SQLITE_NUMBER`] as text, for the error message.
const MIN_SQLITE_TEXT: &str = "3.35.0";
/// The schema version this build creates and understands.
const SCHEMA_VERSION: i64 = 9;
/// The version-1 schema.
const SCHEMA_V1: &str = include_str!("schema.sql");
/// The changes from version 1 to version 2.
const SCHEMA_V2: &str = include_str!("schema_v2.sql");
/// The changes from version 2 to version 3.
const SCHEMA_V3: &str = include_str!("schema_v3.sql");
/// The changes from version 3 to version 4.
const SCHEMA_V4: &str = include_str!("schema_v4.sql");
/// The changes from version 4 to version 5.
const SCHEMA_V5: &str = include_str!("schema_v5.sql");
/// The changes from version 5 to version 6.
const SCHEMA_V6: &str = include_str!("schema_v6.sql");
/// Schema version 7: genre, video size, HDR and people, for filtering.
const SCHEMA_V7: &str = include_str!("schema_v7.sql");
/// The changes from version 7 to version 8.
const SCHEMA_V8: &str = include_str!("schema_v8.sql");
/// The changes from version 8 to version 9.
const SCHEMA_V9: &str = include_str!("schema_v9.sql");

/// Fallback album artist for music without artist tags.
pub(crate) const UNKNOWN_ARTIST: &str = "Unknown Artist";
/// Fallback album for music without an album tag.
pub(crate) const UNKNOWN_ALBUM: &str = "Unknown Album";
/// Fallback show name for TV episodes without a show tag.
pub(crate) const UNKNOWN_SHOW: &str = "Unknown Show";
/// Fallback channel name for ViDL files without show or artist tags.
pub(crate) const UNKNOWN_CHANNEL: &str = "Unknown Channel";

/// Checks the runtime SQLite version against [`MIN_SQLITE_NUMBER`].
///
/// # Errors
///
/// [`LibraryError::SqliteTooOld`] when the linked SQLite is older.
pub(crate) fn check_sqlite_version() -> Result<()> {
    if rusqlite::version_number() < MIN_SQLITE_NUMBER {
        return Err(LibraryError::SqliteTooOld {
            found: rusqlite::version().to_owned(),
            required: MIN_SQLITE_TEXT,
        });
    }
    Ok(())
}

/// Opens (or creates) the index database and brings its schema up to date. `None` opens a
/// private in-memory database (tests).
///
/// # Errors
///
/// Fails when SQLite is too old, the file cannot be opened, or the schema is newer than
/// this build.
pub(crate) fn open(path: Option<&Path>) -> Result<Connection> {
    check_sqlite_version()?;
    let conn = match path {
        Some(path) => Connection::open(path)?,
        None => Connection::open_in_memory()?,
    };
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(Duration::from_secs(5))?;
    migrate(&conn)?;
    Ok(conn)
}

/// Opens another connection to an index [`open`] has prepared, for reading only.
///
/// # Errors
///
/// Fails when the file cannot be opened.
pub(crate) fn open_reader(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(Duration::from_secs(5))?;
    Ok(conn)
}

/// Applies schema migrations up to [`SCHEMA_VERSION`].
fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(LibraryError::SchemaTooNew {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version < 1 {
        conn.execute_batch(&format!(
            "BEGIN; {SCHEMA_V1} PRAGMA user_version = 1; COMMIT;"
        ))?;
    }
    if version < 2 {
        conn.execute_batch("BEGIN;")?;
        let migrated = migrate_to_v2(conn);
        conn.execute_batch(if migrated.is_ok() {
            "COMMIT;"
        } else {
            "ROLLBACK;"
        })?;
        migrated?;
    }
    if version < 3 {
        conn.execute_batch("BEGIN;")?;
        let migrated = migrate_to_v3(conn);
        conn.execute_batch(if migrated.is_ok() {
            "COMMIT;"
        } else {
            "ROLLBACK;"
        })?;
        migrated?;
    }
    if version < 4 {
        conn.execute_batch(&format!(
            "BEGIN; {SCHEMA_V4} PRAGMA user_version = 4; COMMIT;"
        ))?;
    }
    if version < 5 {
        conn.execute_batch("BEGIN;")?;
        let migrated = migrate_to_v5(conn);
        conn.execute_batch(if migrated.is_ok() {
            "COMMIT;"
        } else {
            "ROLLBACK;"
        })?;
        migrated?;
    }
    if version < 6 {
        conn.execute_batch("BEGIN;")?;
        let migrated = migrate_to_v6(conn);
        conn.execute_batch(if migrated.is_ok() {
            "COMMIT;"
        } else {
            "ROLLBACK;"
        })?;
        migrated?;
    }
    if version < 7 {
        conn.execute_batch("BEGIN;")?;
        let migrated = migrate_to_v7(conn);
        conn.execute_batch(if migrated.is_ok() {
            "COMMIT;"
        } else {
            "ROLLBACK;"
        })?;
        migrated?;
    }
    if version < 8 {
        conn.execute_batch("BEGIN;")?;
        let migrated = migrate_to_v8(conn);
        conn.execute_batch(if migrated.is_ok() {
            "COMMIT;"
        } else {
            "ROLLBACK;"
        })?;
        migrated?;
    }
    if version < 9 {
        conn.execute_batch(&format!(
            "BEGIN; {SCHEMA_V9} PRAGMA user_version = 9; COMMIT;"
        ))?;
    }
    Ok(())
}

/// Applies schema version 3 inside the caller's transaction and fills the new `explicit`
/// column of existing items from their stored descriptions.
fn migrate_to_v3(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA_V3)?;
    let rows: Vec<(i64, String)> = {
        let mut statement = conn.prepare("SELECT id, info FROM items")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, info) in rows {
        let info: MediaInfo = serde_json::from_str(&info)?;
        conn.execute(
            "UPDATE items SET explicit = ?2 WHERE id = ?1",
            params![id, is_explicit(&info)],
        )?;
    }
    conn.execute_batch("PRAGMA user_version = 3;")?;
    Ok(())
}

/// Applies schema version 5 inside the caller's transaction and gives every existing
/// profile a random emoji.
fn migrate_to_v5(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA_V5)?;
    let ids: Vec<i64> = {
        let mut statement = conn.prepare("SELECT id FROM profiles")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for id in ids {
        conn.execute(
            "UPDATE profiles SET emoji = ?2 WHERE id = ?1",
            params![id, crate::state::random_emoji()],
        )?;
    }
    conn.execute_batch("PRAGMA user_version = 5;")?;
    Ok(())
}

/// Applies schema version 6 inside the caller's transaction and fills the new `released`
/// column of existing items from their stored descriptions.
fn migrate_to_v6(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA_V6)?;
    let rows: Vec<(i64, String)> = {
        let mut statement = conn.prepare("SELECT id, info FROM items")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, info) in rows {
        // A description that no longer decodes is re-read from its file by the next scan.
        let released = serde_json::from_str::<MediaInfo>(&info)
            .ok()
            .and_then(|info| info.metadata.release_date());
        conn.execute(
            "UPDATE items SET released = ?2 WHERE id = ?1",
            params![id, released],
        )?;
    }
    conn.execute_batch("PRAGMA user_version = 6;")?;
    Ok(())
}

/// Applies schema version 7 inside the caller's transaction and fills the new filter
/// columns and the people of existing items from their stored descriptions.
fn migrate_to_v7(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA_V7)?;
    let rows: Vec<(i64, String)> = {
        let mut statement = conn.prepare("SELECT id, info FROM items")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, info) in rows {
        // A description that no longer decodes is re-read from its file by the next scan.
        let Ok(info) = serde_json::from_str::<MediaInfo>(&info) else {
            continue;
        };
        let video = VideoFacts::of(&info);
        conn.execute(
            "UPDATE items SET genre = ?2, width = ?3, height = ?4, hdr = ?5 WHERE id = ?1",
            params![
                id,
                info.metadata.genre,
                video.width,
                video.height,
                video.hdr
            ],
        )?;
        write_people(conn, ItemId(id), &info)?;
    }
    conn.execute_batch("PRAGMA user_version = 7;")?;
    Ok(())
}

/// Applies schema version 8 inside the caller's transaction and fills the new music
/// columns of existing items from their stored descriptions.
fn migrate_to_v8(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA_V8)?;
    let rows: Vec<(i64, String)> = {
        let mut statement = conn.prepare("SELECT id, info FROM items")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, info) in rows {
        // A description that no longer decodes is re-read from its file by the next scan.
        let Ok(info) = serde_json::from_str::<MediaInfo>(&info) else {
            continue;
        };
        write_music(conn, ItemId(id), &info)?;
    }
    conn.execute_batch("PRAGMA user_version = 8;")?;
    Ok(())
}

/// Rewrites an item's music columns (work, movement, composer) from its description.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn write_music(conn: &Connection, id: ItemId, info: &MediaInfo) -> Result<()> {
    let metadata = &info.metadata;
    let movement = metadata.movement_number.as_ref();
    conn.prepare_cached(
        "UPDATE items SET work = ?2, movement = ?3, movement_number = ?4, movement_count = ?5,
             show_movement = ?6, composer = ?7
         WHERE id = ?1",
    )?
    .execute(params![
        id.0,
        metadata.work,
        metadata.movement,
        movement.map(|number| number.number),
        movement.and_then(|number| number.total),
        metadata.show_movement,
        metadata.composer,
    ])?;
    Ok(())
}

/// The size of a file's largest video track and whether any video track is HDR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct VideoFacts {
    /// Width of the largest video track.
    pub(crate) width: Option<u32>,
    /// Height of the largest video track.
    pub(crate) height: Option<u32>,
    /// Whether any video track is HDR10, HLG or Dolby Vision.
    pub(crate) hdr: bool,
}

impl VideoFacts {
    /// Reads the facts of a description.
    pub(crate) fn of(info: &MediaInfo) -> Self {
        let largest = info
            .video_tracks()
            .max_by_key(|track| u64::from(track.width) * u64::from(track.height));
        Self {
            width: largest.map(|track| track.width),
            height: largest.map(|track| track.height),
            hdr: info.video_tracks().any(|track| {
                track.dolby_vision.is_some()
                    || track.dynamic_range() != quickav_core::DynamicRange::Sdr
            }),
        }
    }
}

/// Rewrites the people of an item from its description, in tag order.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn write_people(conn: &Connection, id: ItemId, info: &MediaInfo) -> Result<()> {
    conn.execute("DELETE FROM people WHERE item_id = ?1", [id.0])?;
    let mut statement = conn.prepare_cached(
        "INSERT INTO people (item_id, position, job, name, character) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (position, person) in info.metadata.people.iter().enumerate() {
        let job = serde_json::to_value(person.job)?;
        statement.execute(params![
            id.0,
            i64::try_from(position).unwrap_or(i64::MAX),
            job.as_str().unwrap_or_default(),
            person.name,
            person.character,
        ])?;
    }
    Ok(())
}

/// The order of episodes within a show's season or a channel: episode number, then release
/// date (when the number is missing or equal), then title. `alias` prefixes the columns
/// (`"i2."`, or `""`).
pub(crate) fn episode_order(alias: &str) -> String {
    format!(
        "{alias}episode IS NULL, {alias}episode, {alias}released IS NULL, {alias}released, \
         {alias}sort_key, {alias}id"
    )
}

/// Whether a file is tagged explicit (`rtng`).
pub(crate) fn is_explicit(info: &MediaInfo) -> bool {
    info.metadata.advisory == Some(quickav_core::Advisory::Explicit)
}

/// SQL expression deciding whether the row in `items` is locked: a PIN is set, and the item
/// lies at or below a locked folder or is explicit while explicit items are locked.
pub(crate) const LOCKED_EXPRESSION: &str = "EXISTS (SELECT 1 FROM settings WHERE key = 'pin_hash') AND ((items.path IS NOT NULL AND EXISTS (SELECT 1 FROM locks
         WHERE items.path = locks.path
            OR (substr(items.path, 1, length(locks.path)) = locks.path
                AND substr(items.path, length(locks.path) + 1, 1) = x'2f')))
     OR (items.explicit = 1 AND coalesce((SELECT value FROM settings WHERE key = 'lock_explicit'), '0') = '1'))";

/// Recomputes the `locked` flag of one item (after it was inserted or its path changed).
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn refresh_lock(conn: &Connection, id: ItemId) -> Result<()> {
    conn.execute(
        &format!("UPDATE items SET locked = ({LOCKED_EXPRESSION}) WHERE id = ?1"),
        params![id.0],
    )?;
    Ok(())
}

/// Applies schema version 2 inside the caller's transaction and fills the new `codecs`
/// column of existing items from their stored descriptions.
fn migrate_to_v2(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA_V2)?;
    let rows: Vec<(i64, String)> = {
        let mut statement = conn.prepare("SELECT id, info FROM items")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, info) in rows {
        let info: MediaInfo = serde_json::from_str(&info)?;
        conn.execute(
            "UPDATE items SET codecs = ?2 WHERE id = ?1",
            params![id, codec_column(&info)],
        )?;
    }
    conn.execute_batch("PRAGMA user_version = 2;")?;
    Ok(())
}

/// Formats the `codecs` column: the file's codec strings, space separated.
pub(crate) fn codec_column(info: &MediaInfo) -> String {
    quickav_core::codec_strings(info)
        .into_iter()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Converts a path to the raw bytes stored in the database.
pub(crate) fn path_bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_bytes()
}

/// Converts stored bytes back to a path.
pub(crate) fn bytes_path(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

/// Returns the byte prefix that selects everything below a directory: the path plus `/`.
fn prefix_of(scope: &Path) -> Vec<u8> {
    let mut prefix = path_bytes(scope).to_vec();
    if prefix.last() != Some(&b'/') {
        prefix.push(b'/');
    }
    prefix
}

/// SQL condition selecting rows whose `path` is `?1` or lies below it (prefix `?2`).
const UNDER_SCOPE: &str = "(path = ?1 OR substr(path, 1, length(?2)) = ?2)";

/// A present item as the scan reconciliation sees it.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    /// The item ID.
    pub(crate) id: ItemId,
    /// The stored path.
    pub(crate) path: PathBuf,
    /// The stored file size.
    pub(crate) size: u64,
    /// The stored modification time.
    pub(crate) modified_ns: i64,
    /// The stored fingerprint.
    pub(crate) fingerprint: Fingerprint,
}

/// Decodes a fingerprint column.
fn fingerprint_from(bytes: &[u8]) -> Fingerprint {
    let mut digest = [0_u8; 32];
    let length = bytes.len().min(32);
    digest[..length].copy_from_slice(&bytes[..length]);
    Fingerprint(digest)
}

/// Converts a stored integer to `u64`, treating negative values as zero.
fn to_u64(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// Converts a `u64` to the integer SQLite stores, saturating at `i64::MAX`.
pub(crate) fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Lists the present items at or below any of the scopes.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn known_under(conn: &Connection, scopes: &[PathBuf]) -> Result<Vec<Known>> {
    let mut statement = conn.prepare(&format!(
        "SELECT id, path, size, modified_ns, fingerprint FROM items
         WHERE path IS NOT NULL AND {UNDER_SCOPE}"
    ))?;
    let mut known = Vec::new();
    for scope in scopes {
        let rows = statement.query_map(params![path_bytes(scope), prefix_of(scope)], |row| {
            Ok(Known {
                id: ItemId(row.get(0)?),
                path: bytes_path(&row.get::<_, Vec<u8>>(1)?),
                size: to_u64(row.get(2)?),
                modified_ns: row.get(3)?,
                fingerprint: fingerprint_from(&row.get::<_, Vec<u8>>(4)?),
            })
        })?;
        for row in rows {
            known.push(row?);
        }
    }
    Ok(known)
}

/// Lists the recorded probe failures at or below any of the scopes, with the size and
/// modification time at which they failed.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn failures_under(
    conn: &Connection,
    scopes: &[PathBuf],
) -> Result<HashMap<PathBuf, (u64, i64)>> {
    let mut statement = conn.prepare(&format!(
        "SELECT path, size, modified_ns FROM failures WHERE {UNDER_SCOPE}"
    ))?;
    let mut failures = HashMap::new();
    for scope in scopes {
        let rows = statement.query_map(params![path_bytes(scope), prefix_of(scope)], |row| {
            Ok((
                bytes_path(&row.get::<_, Vec<u8>>(0)?),
                (to_u64(row.get(1)?), row.get(2)?),
            ))
        })?;
        for row in rows {
            let (path, stamp) = row?;
            failures.insert(path, stamp);
        }
    }
    Ok(failures)
}

/// Removes failure records at or below the scopes whose files are gone.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn forget_failures(conn: &Connection, paths: &[PathBuf]) -> Result<()> {
    let mut statement = conn.prepare("DELETE FROM failures WHERE path = ?1")?;
    for path in paths {
        statement.execute(params![path_bytes(path)])?;
    }
    Ok(())
}

/// Records (or refreshes) a probe failure.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn record_failure(
    conn: &Connection,
    path: &Path,
    size: u64,
    modified_ns: i64,
    error: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO failures (path, size, modified_ns, error, at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (path) DO UPDATE SET size = ?2, modified_ns = ?3, error = ?4, at = ?5",
        params![path_bytes(path), to_i64(size), modified_ns, error, now],
    )?;
    Ok(())
}

/// The indexed (queryable) columns derived from a media description.
#[derive(Clone, Debug)]
pub(crate) struct Fields {
    /// The category.
    pub(crate) category: Category,
    /// Display title.
    pub(crate) title: String,
    /// Lower-cased sort key.
    pub(crate) sort_key: String,
    /// Show or channel name.
    pub(crate) show: Option<String>,
    /// Season number.
    pub(crate) season: Option<u32>,
    /// Episode number.
    pub(crate) episode: Option<u32>,
    /// Grouping.
    pub(crate) grouping: Option<String>,
    /// Track artist.
    pub(crate) artist: Option<String>,
    /// Album artist with fallbacks (music).
    pub(crate) album_artist: Option<String>,
    /// Album with fallback (music, not music videos).
    pub(crate) album: Option<String>,
    /// Disc number.
    pub(crate) disc: Option<u32>,
    /// Track number.
    pub(crate) track: Option<u32>,
    /// Year.
    pub(crate) year: Option<u16>,
    /// Release date (`YYYY`, `YYYY-MM` or `YYYY-MM-DD`).
    pub(crate) released: Option<String>,
    /// Duration in milliseconds.
    pub(crate) duration_ms: Option<i64>,
    /// Genre.
    pub(crate) genre: Option<String>,
    /// The largest video track's size and whether any is HDR.
    pub(crate) video: VideoFacts,
    /// Lower-cased text searched by [`crate::Library::search`].
    pub(crate) search_text: String,
}

impl Fields {
    /// Derives the indexed columns of a file in `category`; the file name stands in for a
    /// missing title.
    pub(crate) fn derive(info: &MediaInfo, category: Category, path: &Path) -> Self {
        let metadata = &info.metadata;
        let title = metadata.title.clone().unwrap_or_else(|| {
            path.file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
        });
        let sort_key = metadata
            .sort_title
            .as_deref()
            .unwrap_or(&title)
            .to_lowercase();
        let tagged_artist = metadata
            .album_artist
            .clone()
            .or_else(|| metadata.artist.clone());
        let show = match category {
            Category::Shows => Some(
                metadata
                    .show
                    .clone()
                    .unwrap_or_else(|| UNKNOWN_SHOW.to_owned()),
            ),
            Category::Channels => Some(
                metadata
                    .show
                    .clone()
                    .or_else(|| tagged_artist.clone())
                    .unwrap_or_else(|| UNKNOWN_CHANNEL.to_owned()),
            ),
            _ => metadata.show.clone(),
        };
        let (album_artist, album) = if category == Category::Music {
            let artist = tagged_artist.unwrap_or_else(|| UNKNOWN_ARTIST.to_owned());
            let album = if metadata.kind == Some(MediaKind::MusicVideo) {
                None // music videos hang off the artist, not an album
            } else {
                Some(
                    metadata
                        .album
                        .clone()
                        .unwrap_or_else(|| UNKNOWN_ALBUM.to_owned()),
                )
            };
            (Some(artist), album)
        } else {
            (tagged_artist, metadata.album.clone())
        };
        let search_text = [
            Some(&title),
            show.as_ref(),
            metadata.artist.as_ref(),
            album_artist.as_ref(),
            album.as_ref(),
            metadata.grouping.as_ref(),
            metadata.keywords.as_ref(),
            metadata.genre.as_ref(),
            metadata.episode_id.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|text| text.to_lowercase())
        .collect::<Vec<_>>()
        .join("\n");
        Self {
            category,
            title,
            sort_key,
            show,
            season: metadata.season,
            episode: metadata.episode,
            grouping: metadata.grouping.clone(),
            artist: metadata.artist.clone(),
            album_artist,
            album,
            disc: metadata.disc_number.map(|n| n.number),
            track: metadata.track_number.map(|n| n.number),
            year: metadata.year(),
            released: metadata.release_date(),
            duration_ms: info
                .duration
                .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX)),
            genre: metadata.genre.clone(),
            video: VideoFacts::of(info),
            search_text,
        }
    }
}

/// A file's stored state: location, size, time and fingerprint.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FileState<'a> {
    /// The current path.
    pub(crate) path: &'a Path,
    /// Size in bytes.
    pub(crate) size: u64,
    /// Modification time in nanoseconds.
    pub(crate) modified_ns: i64,
    /// The fingerprint.
    pub(crate) fingerprint: Fingerprint,
}

/// Inserts a new item and returns its ID.
///
/// # Errors
///
/// Fails on database or serialization errors.
pub(crate) fn insert_item(
    conn: &Connection,
    file: FileState<'_>,
    info: &MediaInfo,
    fields: &Fields,
    now: i64,
) -> Result<ItemId> {
    conn.execute(
        "INSERT INTO items (path, size, modified_ns, fingerprint, category, info, title, sort_key,
             show, season, episode, grouping, artist, album_artist, album, disc, track, year,
             duration_ms, search_text, added_at, changed_at, codecs, explicit, released, genre, width,
             height, hdr)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
             ?19, ?20, ?21, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28)",
        params![
            path_bytes(file.path),
            to_i64(file.size),
            file.modified_ns,
            file.fingerprint.bytes().as_slice(),
            fields.category.id(),
            serde_json::to_string(info)?,
            fields.title,
            fields.sort_key,
            fields.show,
            fields.season,
            fields.episode,
            fields.grouping,
            fields.artist,
            fields.album_artist,
            fields.album,
            fields.disc,
            fields.track,
            fields.year,
            fields.duration_ms,
            fields.search_text,
            now,
            codec_column(info),
            is_explicit(info),
            fields.released,
            fields.genre,
            fields.video.width,
            fields.video.height,
            fields.video.hdr,
        ],
    )?;
    let id = ItemId(conn.last_insert_rowid());
    write_people(conn, id, info)?;
    write_music(conn, id, info)?;
    refresh_lock(conn, id)?;
    Ok(id)
}

/// Rewrites an item's file state, description and indexed columns, and marks it present.
///
/// # Errors
///
/// Fails on database or serialization errors.
pub(crate) fn update_item(
    conn: &Connection,
    id: ItemId,
    file: FileState<'_>,
    info: &MediaInfo,
    fields: &Fields,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE items SET path = ?2, size = ?3, modified_ns = ?4, fingerprint = ?5, category = ?6,
             info = ?7, title = ?8, sort_key = ?9, show = ?10, season = ?11, episode = ?12,
             grouping = ?13, artist = ?14, album_artist = ?15, album = ?16, disc = ?17,
             track = ?18, year = ?19, duration_ms = ?20, search_text = ?21, changed_at = ?22,
             codecs = ?23, explicit = ?24, released = ?25, genre = ?26, width = ?27,
             height = ?28, hdr = ?29, missing_since = NULL
         WHERE id = ?1",
        params![
            id.0,
            path_bytes(file.path),
            to_i64(file.size),
            file.modified_ns,
            file.fingerprint.bytes().as_slice(),
            fields.category.id(),
            serde_json::to_string(info)?,
            fields.title,
            fields.sort_key,
            fields.show,
            fields.season,
            fields.episode,
            fields.grouping,
            fields.artist,
            fields.album_artist,
            fields.album,
            fields.disc,
            fields.track,
            fields.year,
            fields.duration_ms,
            fields.search_text,
            now,
            codec_column(info),
            is_explicit(info),
            fields.released,
            fields.genre,
            fields.video.width,
            fields.video.height,
            fields.video.hdr,
        ],
    )?;
    write_people(conn, id, info)?;
    write_music(conn, id, info)?;
    refresh_lock(conn, id)
}

/// Marks an item missing: its path is released and the time noted for later purging.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn mark_missing(conn: &Connection, id: ItemId, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE items SET path = NULL, missing_since = ?2, changed_at = ?2 WHERE id = ?1",
        params![id.0, now],
    )?;
    Ok(())
}

/// Returns whether a present item has the given fingerprint.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn present_with_fingerprint(
    conn: &Connection,
    fingerprint: &Fingerprint,
) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM items WHERE path IS NOT NULL AND fingerprint = ?1 LIMIT 1",
            params![fingerprint.bytes().as_slice()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Finds the most recently missing item with the given fingerprint.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn missing_with_fingerprint(
    conn: &Connection,
    fingerprint: &Fingerprint,
) -> Result<Option<ItemId>> {
    Ok(conn
        .query_row(
            "SELECT id FROM items WHERE path IS NULL AND fingerprint = ?1
             ORDER BY missing_since DESC LIMIT 1",
            params![fingerprint.bytes().as_slice()],
            |row| row.get(0).map(ItemId),
        )
        .optional()?)
}

/// Deletes items missing since before `cutoff` and returns their IDs.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn purge_missing(conn: &Connection, cutoff: i64) -> Result<Vec<ItemId>> {
    let mut statement =
        conn.prepare("DELETE FROM items WHERE path IS NULL AND missing_since < ?1 RETURNING id")?;
    let ids = statement.query_map(params![cutoff], |row| row.get(0).map(ItemId))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// Appends a change to the log.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn record_change(
    conn: &Connection,
    id: ItemId,
    kind: ChangeKind,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO changes (item_id, kind, at) VALUES (?1, ?2, ?3)",
        params![id.0, kind.id(), now],
    )?;
    Ok(())
}

/// Keeps only the newest `keep` changes.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn prune_changes(conn: &Connection, keep: u64) -> Result<()> {
    conn.execute(
        "DELETE FROM changes WHERE seq <= (SELECT MAX(seq) FROM changes) - ?1",
        params![to_i64(keep)],
    )?;
    Ok(())
}

/// Counts groups of present items that share a fingerprint.
///
/// # Errors
///
/// Fails on database errors.
pub(crate) fn duplicate_group_count(conn: &Connection) -> Result<usize> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM (SELECT fingerprint FROM items WHERE path IS NOT NULL
         GROUP BY fingerprint HAVING COUNT(*) > 1)",
        [],
        |row| row.get(0),
    )?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// The columns [`summary_from_row`] expects, in order.
pub(crate) const SUMMARY_COLUMNS: &str =
    "id, category, title, year, duration_ms, show, season, episode,
    grouping, artist, album_artist, album, disc, track, added_at, hidden, genre, explicit, work,
    movement, movement_number, movement_count, show_movement, composer";

/// The number of [`SUMMARY_COLUMNS`]: the index of the first column selected after them.
pub(crate) const SUMMARY_COLUMN_COUNT: usize = 24;

/// Builds an [`ItemSummary`] from a row selected with [`SUMMARY_COLUMNS`].
///
/// # Errors
///
/// Fails when a column has an unexpected type.
pub(crate) fn summary_from_row(row: &Row<'_>) -> rusqlite::Result<ItemSummary> {
    let category: String = row.get(1)?;
    Ok(ItemSummary {
        id: ItemId(row.get(0)?),
        category: Category::from_id(&category).unwrap_or(Category::Standalone),
        title: row.get(2)?,
        year: row.get(3)?,
        duration: row
            .get::<_, Option<i64>>(4)?
            .map(|ms| Duration::from_millis(to_u64(ms))),
        show: row.get(5)?,
        season: row.get(6)?,
        episode: row.get(7)?,
        grouping: row.get(8)?,
        artist: row.get(9)?,
        album_artist: row.get(10)?,
        album: row.get(11)?,
        disc: row.get(12)?,
        track: row.get(13)?,
        added_at: row.get(14)?,
        hidden: row.get(15)?,
        genre: row.get(16)?,
        explicit: row.get(17)?,
        work: row.get(18)?,
        movement: row.get(19)?,
        movement_number: row.get(20)?,
        movement_count: row.get(21)?,
        show_movement: row.get(22)?,
        composer: row.get(23)?,
    })
}

/// Unit tests for schema management and path encoding.
#[cfg(test)]
mod tests {
    use super::{SCHEMA_VERSION, bytes_path, open, path_bytes, prefix_of};
    use crate::error::LibraryError;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    /// A fresh database gets the current schema; reopening is a no-op.
    #[test]
    fn creates_schema_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        drop(open(Some(&path)).unwrap());
        let conn = open(Some(&path)).unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    /// A database from a newer build is refused rather than misread.
    #[test]
    fn refuses_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let conn = open(Some(&path)).unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        drop(conn);
        assert!(matches!(
            open(Some(&path)),
            Err(LibraryError::SchemaTooNew { found: 99, .. })
        ));
    }

    /// A version-1 database with items is migrated: profiles exist and codecs are filled.
    #[test]
    fn migrates_v1_with_items() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(&format!("{} PRAGMA user_version = 1;", super::SCHEMA_V1))
            .unwrap();
        let info = r#"{"major_brand":null,"duration":null,"fragmented":false,"tracks":[{"id":1,"language":null,"title":null,"enabled":true,"alternate_group":0,"duration":null,"kind":{"Audio":{"entry":"ac-3","codec":"Ac3","channels":6,"sample_rate":48000,"bit_depth":null,"average_bitrate":null}}}],"metadata":{"title":null,"sort_title":null,"artist":null,"sort_artist":null,"album_artist":null,"album":null,"sort_album":null,"composer":null,"show":null,"sort_show":null,"season":null,"episode":null,"episode_id":null,"network":null,"kind":null,"resolution_class":null,"date":null,"genre":null,"description":null,"long_description":null,"show_description":null,"keywords":null,"advisory":null,"grouping":null,"comment":null,"copyright":null,"track_number":null,"disc_number":null,"artwork":[],"freeform":{}},"chapters":[]}"#;
        conn.execute(
            "INSERT INTO items (path, size, modified_ns, fingerprint, category, info, title, sort_key, search_text, added_at, changed_at)
             VALUES (x'2f612e6d7034', 1, 1, x'00', 'music', ?1, 'a', 'a', 'a', 1, 1)",
            [info],
        )
        .unwrap();
        drop(conn);

        let conn = open(Some(&path)).unwrap();
        let codecs: String = conn
            .query_row("SELECT codecs FROM items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(codecs, "ac-3");
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    /// Turns a current database back into an older schema version (undoing the later
    /// changes that a migration would otherwise apply twice).
    fn downgrade(conn: &rusqlite::Connection, version: i64) {
        if version < 9 {
            conn.execute_batch("DROP TABLE playbacks;").unwrap();
        }
        if version < 8 {
            conn.execute_batch(
                "ALTER TABLE items DROP COLUMN work; ALTER TABLE items DROP COLUMN movement;
                 ALTER TABLE items DROP COLUMN movement_number;
                 ALTER TABLE items DROP COLUMN movement_count;
                 ALTER TABLE items DROP COLUMN show_movement;
                 ALTER TABLE items DROP COLUMN composer;",
            )
            .unwrap();
        }
        if version < 7 {
            conn.execute_batch(
                "DROP TABLE people; DROP INDEX items_genre; ALTER TABLE items DROP COLUMN genre;
                 ALTER TABLE items DROP COLUMN width; ALTER TABLE items DROP COLUMN height;
                 ALTER TABLE items DROP COLUMN hdr;",
            )
            .unwrap();
        }
        if version < 6 {
            conn.execute_batch(
                "DROP INDEX items_released; ALTER TABLE items DROP COLUMN released;",
            )
            .unwrap();
        }
        if version < 5 {
            conn.execute_batch("ALTER TABLE profiles DROP COLUMN emoji;")
                .unwrap();
        }
        conn.pragma_update(None, "user_version", version).unwrap();
    }

    /// Version 6 fills in the release date of existing items from their descriptions.
    #[test]
    fn migration_to_v6_fills_release_dates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let conn = open(Some(&path)).unwrap();
        let mut info = serde_json::to_value(quickav_core::MediaInfo::default()).unwrap();
        info["metadata"]["date"] = serde_json::json!("2019-12-24T08:00:00Z");
        conn.execute(
            "INSERT INTO items (path, size, modified_ns, fingerprint, category, info, title, sort_key, search_text, added_at, changed_at)
             VALUES (x'2f612e6d7034', 1, 1, x'00', 'movies', ?1, 'a', 'a', 'a', 1, 1),
                    (x'2f622e6d7034', 1, 1, x'01', 'movies', 'not json', 'b', 'b', 'b', 1, 1)",
            [info.to_string()],
        )
        .unwrap();
        downgrade(&conn, 5);
        drop(conn);
        let conn = open(Some(&path)).unwrap();
        let released: Vec<Option<String>> = conn
            .prepare("SELECT released FROM items ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(released, [Some("2019-12-24".to_owned()), None]);
    }

    /// Version 8 fills in the work, movement and composer of existing items.
    #[test]
    fn migration_to_v8_fills_music_columns() {
        /// The music columns of one row.
        type Row = (
            Option<String>,
            Option<String>,
            Option<u32>,
            Option<u32>,
            bool,
            Option<String>,
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let conn = open(Some(&path)).unwrap();
        let mut info = serde_json::to_value(quickav_core::MediaInfo::default()).unwrap();
        info["metadata"]["work"] = serde_json::json!("Symphony No. 5");
        info["metadata"]["movement"] = serde_json::json!("Allegro con brio");
        info["metadata"]["movement_number"] = serde_json::json!({"number": 1, "total": 4});
        info["metadata"]["show_movement"] = serde_json::json!(true);
        info["metadata"]["composer"] = serde_json::json!("Beethoven");
        conn.execute(
            "INSERT INTO items (path, size, modified_ns, fingerprint, category, info, title, sort_key, search_text, added_at, changed_at)
             VALUES (x'2f612e6d3461', 1, 1, x'00', 'music', ?1, 'a', 'a', 'a', 1, 1),
                    (x'2f622e6d3461', 1, 1, x'01', 'music', 'not json', 'b', 'b', 'b', 1, 1)",
            [info.to_string()],
        )
        .unwrap();
        downgrade(&conn, 7);
        drop(conn);
        let conn = open(Some(&path)).unwrap();
        let rows: Vec<Row> = conn
            .prepare("SELECT work, movement, movement_number, movement_count, show_movement, composer FROM items ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                (
                    Some("Symphony No. 5".to_owned()),
                    Some("Allegro con brio".to_owned()),
                    Some(1),
                    Some(4),
                    true,
                    Some("Beethoven".to_owned())
                ),
                (None, None, None, None, false, None),
            ]
        );
    }

    /// Version 7 fills in the genre, video size, HDR and people of existing items.
    #[test]
    fn migration_to_v7_fills_filter_columns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let conn = open(Some(&path)).unwrap();
        let mut info = serde_json::to_value(quickav_core::MediaInfo::default()).unwrap();
        info["metadata"]["genre"] = serde_json::json!("Drama");
        info["metadata"]["people"] =
            serde_json::json!([{"job": "cast", "name": "Ingrid Bergman", "character": "Ilsa"}]);
        conn.execute(
            "INSERT INTO items (path, size, modified_ns, fingerprint, category, info, title, sort_key, search_text, added_at, changed_at)
             VALUES (x'2f612e6d7034', 1, 1, x'00', 'movies', ?1, 'a', 'a', 'a', 1, 1),
                    (x'2f622e6d7034', 1, 1, x'01', 'movies', 'not json', 'b', 'b', 'b', 1, 1)",
            [info.to_string()],
        )
        .unwrap();
        downgrade(&conn, 6);
        drop(conn);
        let conn = open(Some(&path)).unwrap();
        let genres: Vec<Option<String>> = conn
            .prepare("SELECT genre FROM items ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(genres, [Some("Drama".to_owned()), None]);
        let person: (String, String, Option<String>) = conn
            .query_row("SELECT job, name, character FROM people", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap();
        assert_eq!(
            person,
            (
                "cast".to_owned(),
                "Ingrid Bergman".to_owned(),
                Some("Ilsa".to_owned())
            )
        );
    }

    /// Version 4 makes the next scan read every file again (new tags are read since), and
    /// changes nothing else.
    #[test]
    fn migration_to_v4_rereads_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let conn = open(Some(&path)).unwrap();
        conn.execute(
            "INSERT INTO items (path, size, modified_ns, fingerprint, category, info, title, sort_key, search_text, added_at, changed_at)
             VALUES (x'2f612e6d7034', 1, 77, x'00', 'music', '{}', 'a', 'a', 'a', 1, 1)",
            [],
        )
        .unwrap();
        downgrade(&conn, 3);
        drop(conn);

        let conn = open(Some(&path)).unwrap();
        let (size, modified): (i64, i64) = conn
            .query_row("SELECT size, modified_ns FROM items", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!((size, modified), (1, -1));
        drop(conn);
        // Opening again does not repeat it.
        let conn = open(Some(&path)).unwrap();
        conn.execute("UPDATE items SET modified_ns = 5", [])
            .unwrap();
        drop(conn);
        let conn = open(Some(&path)).unwrap();
        let modified: i64 = conn
            .query_row("SELECT modified_ns FROM items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(modified, 5);
    }

    /// Version 5 gives existing profiles an emoji from the default set.
    #[test]
    fn migration_to_v5_gives_profiles_emoji() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let conn = open(Some(&path)).unwrap();
        conn.execute(
            "INSERT INTO profiles (name, created_at) VALUES ('Are', 1)",
            [],
        )
        .unwrap();
        downgrade(&conn, 4);
        drop(conn);
        let conn = open(Some(&path)).unwrap();
        let emoji: String = conn
            .query_row("SELECT emoji FROM profiles", [], |row| row.get(0))
            .unwrap();
        assert!(
            crate::state::DEFAULT_PROFILE_EMOJI.contains(&emoji.as_str()),
            "{emoji}"
        );
    }

    /// Paths round-trip as raw bytes, including non-UTF-8 names.
    #[test]
    fn non_utf8_paths_round_trip() {
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/media/\xFFfilm.mp4"));
        assert_eq!(bytes_path(path_bytes(&odd)), odd);
        assert_eq!(prefix_of(Path::new("/media")), b"/media/");
        assert_eq!(prefix_of(Path::new("/")), b"/");
    }
}
