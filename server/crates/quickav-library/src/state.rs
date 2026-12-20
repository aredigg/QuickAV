//! Profiles and per-profile item state: resume positions, watched and favourite flags
//! (decisions Q-STATE-1, Q-STATE-2), plus the library's codec set (decision Q-CAP-4).

use std::collections::BTreeSet;
use std::time::Duration;

use rusqlite::{OptionalExtension, params};

use crate::access::{Access, restrict};
use crate::error::{LibraryError, Result};
use crate::index::{SUMMARY_COLUMN_COUNT, SUMMARY_COLUMNS, summary_from_row, to_i64};
use crate::library::Library;
use crate::model::{ItemId, ItemSummary};

/// The ID of a profile.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ProfileId(pub i64);

/// A named profile. There are no passwords: any client may use, create, rename or delete
/// profiles.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Profile {
    /// The profile ID.
    pub id: ProfileId,
    /// The display name (unique, compared case-insensitively).
    pub name: String,
    /// The profile's picture: one emoji.
    pub emoji: String,
    /// When it was created, in seconds since the Unix epoch.
    pub created_at: i64,
}

/// A profile's state for one item.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ItemState {
    /// Where playback stopped; zero when not started or finished.
    pub position: Duration,
    /// Whether the item has been watched (or listened to) to the end.
    pub watched: bool,
    /// Whether the item is a favourite.
    pub favorite: bool,
    /// When the state last changed, in seconds since the Unix epoch (0: never).
    pub updated_at: i64,
}

/// A change to an item's state; `None` fields are left as they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct StateUpdate {
    /// New resume position.
    pub position: Option<Duration>,
    /// New watched flag.
    pub watched: Option<bool>,
    /// New favourite flag.
    pub favorite: Option<bool>,
}

/// Fraction of an item's duration after which a reported position counts as watched to
/// the end (the credits rarely get watched).
const WATCHED_FRACTION: f64 = 0.95;
/// Longest profile name, in characters.
const MAX_PROFILE_NAME: usize = 64;

/// The emoji a new profile gets at random when none is chosen: friendly animals and things,
/// distinct at a glance.
pub const DEFAULT_PROFILE_EMOJI: [&str; 32] = [
    "🦊", "🐼", "🐨", "🐯", "🦁", "🐸", "🐵", "🐧", "🦉", "🐢", "🐙", "🦋", "🐝", "🐳", "🦄", "🐶",
    "🐱", "🐰", "🐻", "🦒", "🦓", "🐘", "🦔", "🦜", "🌻", "🌵", "🍄", "🌈", "⭐", "🍉", "🚀", "🎈",
];

/// The longest emoji accepted, in bytes (a family with skin tones is about 40).
const MAX_EMOJI_BYTES: usize = 48;

/// Picks a random emoji from [`DEFAULT_PROFILE_EMOJI`].
pub(crate) fn random_emoji() -> &'static str {
    use std::hash::{BuildHasher, Hasher};
    // The standard library's hasher is seeded randomly per process; mixing in the time
    // varies it between calls.
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos()),
    );
    let index = usize::try_from(hasher.finish() % DEFAULT_PROFILE_EMOJI.len() as u64).unwrap_or(0);
    DEFAULT_PROFILE_EMOJI[index]
}

/// Checks that a profile emoji is exactly one emoji: no ASCII, spaces or control
/// characters, and either one base character per joined part (`👨‍👩‍👧` has three parts and
/// two joiners; skin tones, variation selectors, keycaps and tags do not count) or a flag of
/// two regional letters.
fn profile_emoji(emoji: &str) -> Result<String> {
    /// Characters that modify the one before them.
    fn modifier(c: char) -> bool {
        matches!(c, '\u{FE0E}' | '\u{FE0F}' | '\u{20E3}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}')
    }
    let plain = emoji
        .chars()
        .all(|c| !c.is_ascii() && !c.is_whitespace() && !c.is_control() && !c.is_alphanumeric());
    let joiners = emoji.chars().filter(|&c| c == '\u{200D}').count();
    let bases = emoji
        .chars()
        .filter(|&c| c != '\u{200D}' && !modifier(c))
        .count();
    let regional = emoji
        .chars()
        .filter(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c))
        .count();
    let one = if regional > 0 {
        regional == 2 && bases == 2 && joiners == 0
    } else {
        bases == joiners + 1
    };
    if plain && one && emoji.len() <= MAX_EMOJI_BYTES {
        Ok(emoji.to_owned())
    } else {
        Err(LibraryError::InvalidProfileEmoji)
    }
}

/// Validates and trims a profile name.
fn profile_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_PROFILE_NAME {
        return Err(LibraryError::InvalidProfileName);
    }
    Ok(name.to_owned())
}

/// Maps a unique-constraint violation on the profile name to [`LibraryError::ProfileExists`].
fn name_conflict(error: rusqlite::Error, name: &str) -> LibraryError {
    match error {
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            LibraryError::ProfileExists(name.to_owned())
        }
        other => LibraryError::Database(other),
    }
}

/// Builds a [`Profile`] from `id, name, emoji, created_at` columns.
fn profile_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Profile> {
    Ok(Profile {
        id: ProfileId(row.get(0)?),
        name: row.get(1)?,
        emoji: row.get(2)?,
        created_at: row.get(3)?,
    })
}

/// Builds an [`ItemState`] from `position_ms, watched, favorite, updated_at` columns
/// starting at `first`.
fn state_from_row(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<ItemState> {
    Ok(ItemState {
        position: Duration::from_millis(u64::try_from(row.get::<_, i64>(first)?).unwrap_or(0)),
        watched: row.get(first + 1)?,
        favorite: row.get(first + 2)?,
        updated_at: row.get(first + 3)?,
    })
}

impl Library {
    /// Lists the profiles by name.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(
            "SELECT id, name, emoji, created_at FROM profiles ORDER BY name COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], profile_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Creates a profile with a random emoji.
    ///
    /// # Errors
    ///
    /// The same as [`create_profile_with_emoji`](Self::create_profile_with_emoji).
    pub fn create_profile(&self, name: &str) -> Result<Profile> {
        self.create_profile_with_emoji(name, None)
    }

    /// Creates a profile with the given emoji, or a random one from
    /// [`DEFAULT_PROFILE_EMOJI`].
    ///
    /// # Errors
    ///
    /// [`LibraryError::InvalidProfileName`] for an empty or over-long name,
    /// [`LibraryError::InvalidProfileEmoji`] for an invalid emoji,
    /// [`LibraryError::ProfileExists`] when the name is taken, or database errors.
    pub fn create_profile_with_emoji(&self, name: &str, emoji: Option<&str>) -> Result<Profile> {
        let name = profile_name(name)?;
        let emoji = match emoji {
            Some(emoji) => profile_emoji(emoji)?,
            None => random_emoji().to_owned(),
        };
        let now = self.clock.now();
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO profiles (name, emoji, created_at) VALUES (?1, ?2, ?3)",
            params![name, emoji, now],
        )
        .map_err(|error| name_conflict(error, &name))?;
        Ok(Profile {
            id: ProfileId(conn.last_insert_rowid()),
            name,
            emoji,
            created_at: now,
        })
    }

    /// Changes a profile's emoji; returns whether the profile exists.
    ///
    /// # Errors
    ///
    /// [`LibraryError::InvalidProfileEmoji`] for an invalid emoji, or database errors.
    pub fn set_profile_emoji(&self, id: ProfileId, emoji: &str) -> Result<bool> {
        let emoji = profile_emoji(emoji)?;
        let conn = self.conn()?;
        Ok(conn.execute(
            "UPDATE profiles SET emoji = ?2 WHERE id = ?1",
            params![id.0, emoji],
        )? > 0)
    }

    /// Renames a profile; returns whether it exists.
    ///
    /// # Errors
    ///
    /// The same as [`create_profile`](Self::create_profile).
    pub fn rename_profile(&self, id: ProfileId, name: &str) -> Result<bool> {
        let name = profile_name(name)?;
        let conn = self.conn()?;
        let updated = conn
            .execute(
                "UPDATE profiles SET name = ?2 WHERE id = ?1",
                params![id.0, name],
            )
            .map_err(|error| name_conflict(error, &name))?;
        Ok(updated > 0)
    }

    /// Changes a profile's name, emoji or both at once (nothing changes when either is
    /// invalid or the name is taken); returns whether the profile exists.
    ///
    /// # Errors
    ///
    /// The same as [`create_profile_with_emoji`](Self::create_profile_with_emoji).
    pub fn update_profile(
        &self,
        id: ProfileId,
        name: Option<&str>,
        emoji: Option<&str>,
    ) -> Result<bool> {
        let name = name.map(profile_name).transpose()?;
        let emoji = emoji.map(profile_emoji).transpose()?;
        let conn = self.conn()?;
        let updated = conn
            .execute(
                "UPDATE profiles SET name = coalesce(?2, name), emoji = coalesce(?3, emoji)
                 WHERE id = ?1",
                params![id.0, name, emoji],
            )
            .map_err(|error| name_conflict(error, name.as_deref().unwrap_or_default()))?;
        Ok(updated > 0)
    }

    /// Deletes a profile and all its state; returns whether it existed.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn delete_profile(&self, id: ProfileId) -> Result<bool> {
        let conn = self.conn()?;
        Ok(conn.execute("DELETE FROM profiles WHERE id = ?1", params![id.0])? > 0)
    }

    /// Returns a profile by ID.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn profile(&self, id: ProfileId) -> Result<Option<Profile>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                "SELECT id, name, emoji, created_at FROM profiles WHERE id = ?1",
                params![id.0],
                profile_from_row,
            )
            .optional()?)
    }

    /// Returns a profile's state for an item (defaults when never touched).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn item_state(&self, profile: ProfileId, item: ItemId) -> Result<ItemState> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                "SELECT position_ms, watched, favorite, updated_at FROM item_state
                 WHERE profile_id = ?1 AND item_id = ?2",
                params![profile.0, item.0],
                |row| state_from_row(row, 0),
            )
            .optional()?
            .unwrap_or_default())
    }

    /// Changes a profile's state for an item and returns the new state, or `None` when the
    /// profile or the item does not exist.
    ///
    /// Rules: marking watched resets the position; a position within the last 5 % of the
    /// item's duration marks it watched (and resets the position); a position earlier
    /// than that, reported for a watched item, starts a re-watch (watched is cleared).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn update_item_state(
        &self,
        profile: ProfileId,
        item: ItemId,
        update: StateUpdate,
    ) -> Result<Option<ItemState>> {
        let now = self.clock.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let profile_exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM profiles WHERE id = ?1",
                params![profile.0],
                |row| row.get(0),
            )
            .optional()?;
        let duration_ms: Option<Option<i64>> = tx
            .query_row(
                "SELECT duration_ms FROM items WHERE id = ?1",
                params![item.0],
                |row| row.get(0),
            )
            .optional()?;
        let (Some(_), Some(duration_ms)) = (profile_exists, duration_ms) else {
            return Ok(None);
        };
        let current: ItemState = tx
            .query_row(
                "SELECT position_ms, watched, favorite, updated_at FROM item_state
                 WHERE profile_id = ?1 AND item_id = ?2",
                params![profile.0, item.0],
                |row| state_from_row(row, 0),
            )
            .optional()?
            .unwrap_or_default();

        let mut state = ItemState {
            updated_at: now,
            ..current
        };
        if let Some(favorite) = update.favorite {
            state.favorite = favorite;
        }
        if let Some(position) = update.position {
            let near_end = duration_ms.is_some_and(|total| {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "durations are far below 2^52 ms"
                )]
                let fraction = position.as_millis() as f64 / (total.max(1) as f64);
                fraction >= WATCHED_FRACTION
            });
            if near_end {
                state.watched = true;
                state.position = Duration::ZERO;
            } else {
                state.position = position;
                if !position.is_zero() {
                    state.watched = false;
                }
            }
        }
        if let Some(watched) = update.watched {
            state.watched = watched;
            if watched {
                state.position = Duration::ZERO;
            }
        }
        tx.execute(
            "INSERT INTO item_state (profile_id, item_id, position_ms, watched, favorite, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (profile_id, item_id) DO UPDATE SET
                 position_ms = ?3, watched = ?4, favorite = ?5, updated_at = ?6",
            params![
                profile.0,
                item.0,
                to_i64(u64::try_from(state.position.as_millis()).unwrap_or(u64::MAX)),
                state.watched,
                state.favorite,
                now
            ],
        )?;
        tx.commit()?;
        Ok(Some(state))
    }

    /// Marks many items watched or unwatched for a profile at once (the watched toggle of
    /// show, season and channel pages, Design.md Q-UX-29), in one transaction. Marking
    /// watched resets the position, as in [`update_item_state`](Self::update_item_state);
    /// favourites are kept. Items that do not exist are skipped.
    ///
    /// Returns how many items were marked, or `None` when the profile does not exist.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn set_watched(
        &self,
        profile: ProfileId,
        items: &[ItemId],
        watched: bool,
    ) -> Result<Option<usize>> {
        let now = self.clock.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM profiles WHERE id = ?1",
                params![profile.0],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(None);
        }
        let mut marked = 0;
        {
            let mut statement = tx.prepare(
                "INSERT INTO item_state (profile_id, item_id, position_ms, watched, favorite, updated_at)
                 SELECT ?1, id, 0, ?3, 0, ?4 FROM items WHERE id = ?2
                 ON CONFLICT (profile_id, item_id) DO UPDATE SET
                     watched = ?3,
                     position_ms = CASE WHEN ?3 THEN 0 ELSE position_ms END,
                     updated_at = ?4",
            )?;
            for item in items {
                marked += statement.execute(params![profile.0, item.0, watched, now])?;
            }
        }
        tx.commit()?;
        Ok(Some(marked))
    }

    /// Runs a query returning summary columns followed by state columns.
    fn summaries_with_state(
        &self,
        access: Access,
        sql: &str,
        params: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<(ItemSummary, ItemState)>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(&restrict(sql, access))?;
        let rows = statement.query_map(params, |row| {
            Ok((
                summary_from_row(row)?,
                state_from_row(row, SUMMARY_COLUMN_COUNT)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Items a profile started but did not finish, most recently played first.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn continue_watching(
        &self,
        profile: ProfileId,
        limit: u32,
        access: Access,
    ) -> Result<Vec<(ItemSummary, ItemState)>> {
        self.summaries_with_state(
            access,
            &format!(
                "SELECT {}, s.position_ms, s.watched, s.favorite, s.updated_at
                 FROM item_state s JOIN items ON items.id = s.item_id
                 WHERE s.profile_id = ?1 AND s.position_ms > 0 AND s.watched = 0
                   AND items.path IS NOT NULL AND items.hidden = 0
                 ORDER BY s.updated_at DESC LIMIT ?2",
                prefixed_summary_columns()
            ),
            &[&profile.0, &limit],
        )
    }

    /// A profile's favourites, by title.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn favorites(
        &self,
        profile: ProfileId,
        access: Access,
    ) -> Result<Vec<(ItemSummary, ItemState)>> {
        self.summaries_with_state(
            access,
            &format!(
                "SELECT {}, s.position_ms, s.watched, s.favorite, s.updated_at
                 FROM item_state s JOIN items ON items.id = s.item_id
                 WHERE s.profile_id = ?1 AND s.favorite = 1 AND items.path IS NOT NULL AND items.hidden = 0
                 ORDER BY items.sort_key",
                prefixed_summary_columns()
            ),
            &[&profile.0],
        )
    }

    /// The next episode to watch for each show and channel the profile has been watching:
    /// for the most recently finished episode of each series, the following unwatched
    /// episode (season, then episode order). Newest activity first.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn up_next(
        &self,
        profile: ProfileId,
        limit: u32,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        let conn = self.conn()?;
        let sql = format!(
            "WITH last AS (
                 SELECT items.category, items.show, items.season, items.episode, s.updated_at,
                        ROW_NUMBER() OVER (PARTITION BY items.category, items.show ORDER BY s.updated_at DESC) AS rank
                 FROM item_state s JOIN items ON items.id = s.item_id
                 WHERE s.profile_id = ?1 AND s.watched = 1
                   AND items.category IN ('shows', 'channels') AND items.show IS NOT NULL)
             SELECT {SUMMARY_COLUMNS} FROM (
                 SELECT items.*, last.updated_at AS activity,
                        ROW_NUMBER() OVER (PARTITION BY items.category, items.show
                            ORDER BY items.season, {order}) AS position
                 FROM last JOIN items ON items.category = last.category AND items.show = last.show
                 WHERE last.rank = 1 AND items.path IS NOT NULL AND items.hidden = 0
                   AND (coalesce(items.season, 0), coalesce(items.episode, 0))
                       > (coalesce(last.season, 0), coalesce(last.episode, 0))
                   AND NOT EXISTS (SELECT 1 FROM item_state w WHERE w.profile_id = ?1
                                   AND w.item_id = items.id AND w.watched = 1)
             ) AS items WHERE position = 1 ORDER BY activity DESC LIMIT ?2",
            order = crate::index::episode_order("items.")
        );
        let mut statement = conn.prepare(&restrict(&sql, access))?;
        let rows = statement.query_map(params![profile.0, limit], summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Returns every codec string used by visible items: the list clients check against
    /// their platform (decision Q-CAP-4).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn codecs(&self, access: Access) -> Result<BTreeSet<String>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(&restrict(
            "SELECT DISTINCT codecs FROM items WHERE path IS NOT NULL AND hidden = 0",
            access,
        ))?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut codecs = BTreeSet::new();
        for row in rows {
            codecs.extend(row?.split_whitespace().map(str::to_owned));
        }
        Ok(codecs)
    }
}

/// [`SUMMARY_COLUMNS`] qualified with the `items.` table name, for joins.
fn prefixed_summary_columns() -> String {
    SUMMARY_COLUMNS
        .split(',')
        .map(|column| format!("items.{}", column.trim()))
        .collect::<Vec<_>>()
        .join(", ")
}
