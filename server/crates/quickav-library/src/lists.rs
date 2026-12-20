//! Sorted and filtered lists (decision Q-API-8, Design.md Q-UX-28).
//!
//! A list is sorted by title or by release date, either way round, and filtered by genre,
//! 4K, HDR (Dolby Vision included), person, decade, unwatched and favourites. Filters are
//! applied in the query, before paging, so every page is full. Shows and channels are
//! listed when any of their episodes matches.

use quickav_core::Category;
use rusqlite::types::Value;

use crate::access::{Access, restrict};
use crate::error::{LibraryError, Result};
use crate::index::{SUMMARY_COLUMNS, summary_from_row};
use crate::library::Library;
use crate::model::{Group, ItemId, ItemSummary, Page};
use crate::state::ProfileId;

/// The longer side, in pixels, from which a video counts as 4K: the width, or the height
/// when the video is vertical (Design.md §5.5, the 4K range starts at 3500).
pub const UHD_MIN_SIDE: u32 = 3500;

/// The order of a list.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Sort {
    /// The list's own order: by title for category grids, shows and channels; episode
    /// order (episode number, then release date) for episodes.
    #[default]
    Natural,
    /// By title (sort title when tagged).
    Title,
    /// By release date; items without one come last.
    Date,
}

/// How a list is sorted and filtered. The default lists everything in its own order.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent filters, one per query parameter"
)]
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ListOptions {
    /// The order.
    pub sort: Sort,
    /// Reverse the order (items without a release date stay last).
    pub reverse: bool,
    /// Only this genre (ASCII case ignored).
    pub genre: Option<String>,
    /// Only 4K and larger (see [`UHD_MIN_SIDE`]).
    pub uhd: bool,
    /// Only HDR: HDR10, HLG or Dolby Vision.
    pub hdr: bool,
    /// Only items crediting this person (ASCII case ignored).
    pub person: Option<String>,
    /// Only this decade, given by its first year (1980 for 1980–1989).
    pub decade: Option<u16>,
    /// Only items `profile` has not watched.
    pub unwatched: bool,
    /// Only `profile`'s favourites.
    pub favorites: bool,
    /// The profile the unwatched and favourites filters follow.
    pub profile: Option<ProfileId>,
}

/// What a category's items can be filtered by.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct FilterChoices {
    /// The genres, alphabetically (ASCII case ignored; spellings differing only in case
    /// are listed once).
    pub genres: Vec<String>,
    /// The decades, by their first year, oldest first.
    pub decades: Vec<u16>,
    /// The people credited, alphabetically.
    pub people: Vec<String>,
    /// Whether any item is 4K or larger.
    pub uhd: bool,
    /// Whether any item is HDR.
    pub hdr: bool,
}

/// A filter as SQL conditions on one `items` alias, with their parameters in order (`?`).
struct Filter {
    /// `AND …` conditions.
    sql: String,
    /// The parameters of `sql`, in order.
    params: Vec<Value>,
}

impl Filter {
    /// Builds the conditions of `options` on the rows of `alias` (`items` or another).
    fn new(options: &ListOptions, alias: &str) -> Result<Self> {
        let mut conditions = Vec::new();
        let mut params = Vec::new();
        if let Some(genre) = &options.genre {
            conditions.push(format!("{alias}.genre = ? COLLATE NOCASE"));
            params.push(Value::Text(genre.clone()));
        }
        if options.uhd {
            conditions.push(format!(
                "max(coalesce({alias}.width, 0), coalesce({alias}.height, 0)) >= {UHD_MIN_SIDE}"
            ));
        }
        if options.hdr {
            conditions.push(format!("{alias}.hdr = 1"));
        }
        if let Some(person) = &options.person {
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM people p WHERE p.item_id = {alias}.id
                   AND p.name = ? COLLATE NOCASE)"
            ));
            params.push(Value::Text(person.clone()));
        }
        if let Some(decade) = options.decade {
            conditions.push(format!("{alias}.year >= ? AND {alias}.year < ?"));
            params.push(Value::Integer(i64::from(decade)));
            params.push(Value::Integer(i64::from(decade) + 10));
        }
        for (wanted, condition) in [
            (options.unwatched, "NOT EXISTS"),
            (options.favorites, "EXISTS"),
        ] {
            if !wanted {
                continue;
            }
            let profile = options.profile.ok_or(LibraryError::ProfileRequired)?;
            let column = if condition == "EXISTS" {
                "favorite"
            } else {
                "watched"
            };
            conditions.push(format!(
                "{condition} (SELECT 1 FROM item_state s WHERE s.item_id = {alias}.id
                   AND s.profile_id = ? AND s.{column} = 1)"
            ));
            params.push(Value::Integer(profile.0));
        }
        let sql = conditions
            .iter()
            .flat_map(|condition| [" AND ", condition.as_str()])
            .collect();
        Ok(Self { sql, params })
    }

    /// Whether nothing is filtered.
    fn is_empty(&self) -> bool {
        self.sql.is_empty()
    }
}

/// `ASC` or `DESC`.
const fn direction(reverse: bool) -> &'static str {
    if reverse { "DESC" } else { "ASC" }
}

/// The `ORDER BY` of items: `natural` is the list's own order when [`Sort::Natural`].
fn item_order(options: &ListOptions, natural: &str) -> String {
    let dir = direction(options.reverse);
    match options.sort {
        Sort::Natural if options.reverse => reversed(natural),
        Sort::Natural => natural.to_owned(),
        Sort::Title => format!("items.sort_key {dir}, items.id {dir}"),
        Sort::Date => format!(
            "items.released IS NULL, items.released {dir}, items.sort_key {dir}, items.id {dir}"
        ),
    }
}

/// Reverses an `ORDER BY` list, keeping `… IS NULL` terms (missing values stay last).
fn reversed(order: &str) -> String {
    order
        .split(',')
        .map(str::trim)
        .map(|term| {
            if term.ends_with("IS NULL") {
                term.to_owned()
            } else {
                format!("{term} DESC")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Library {
    /// Runs a summary query with positional (`?`) parameters.
    fn list_summaries(
        &self,
        access: Access,
        sql: &str,
        params: Vec<Value>,
    ) -> Result<Vec<ItemSummary>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(&restrict(sql, access))?;
        let rows = statement.query_map(rusqlite::params_from_iter(params), summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Lists the items of a category, sorted and filtered (the Movies and Standalone
    /// grids). The natural order is by title.
    ///
    /// # Errors
    ///
    /// Fails on database errors, and with [`LibraryError::ProfileRequired`] when the
    /// unwatched or favourites filter is given without a profile.
    pub fn list_items(
        &self,
        category: Category,
        options: &ListOptions,
        page: Page,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        let filter = Filter::new(options, "items")?;
        let sql = format!(
            "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
             AND category = ?{} ORDER BY {} LIMIT ? OFFSET ?",
            filter.sql,
            item_order(options, "items.sort_key, items.id"),
        );
        let mut params = vec![Value::Text(category.id().to_owned())];
        params.extend(filter.params);
        params.push(Value::Integer(i64::from(page.limit)));
        params.push(Value::Integer(i64::from(page.offset)));
        self.list_summaries(access, &sql, params)
    }

    /// Lists the shows, sorted and filtered: a show is listed when any of its episodes
    /// matches; its date is its first release. The natural order is by name.
    ///
    /// # Errors
    ///
    /// As [`list_items`](Self::list_items).
    pub fn list_shows(&self, options: &ListOptions, access: Access) -> Result<Vec<Group>> {
        self.list_groups(Category::Shows, options, access)
    }

    /// Lists the channels, sorted and filtered like [`list_shows`](Self::list_shows).
    ///
    /// # Errors
    ///
    /// As [`list_items`](Self::list_items).
    pub fn list_channels(&self, options: &ListOptions, access: Access) -> Result<Vec<Group>> {
        self.list_groups(Category::Channels, options, access)
    }

    /// Groups a category by show, keeping the groups with a matching episode.
    fn list_groups(
        &self,
        category: Category,
        options: &ListOptions,
        access: Access,
    ) -> Result<Vec<Group>> {
        let filter = Filter::new(options, "e")?;
        let dir = direction(options.reverse);
        let order = match options.sort {
            Sort::Natural | Sort::Title => format!("lower(show) {dir}, show {dir}"),
            Sort::Date => {
                format!("MIN(released) IS NULL, MIN(released) {dir}, lower(show) {dir}")
            }
        };
        let matching = if filter.is_empty() {
            String::new()
        } else {
            format!(
                " AND show IN (SELECT e.show FROM items e WHERE e.category = items.category
                   AND e.path IS NOT NULL AND e.hidden = 0{})",
                filter.sql
            )
        };
        // The first episode: regular seasons before specials (season 0), then episode order.
        let sql = format!(
            "SELECT show, show, COUNT(*), MAX(year), MIN(genre),
                 (SELECT id FROM items i2 WHERE i2.category = items.category
                  AND i2.show = items.show AND i2.path IS NOT NULL AND i2.hidden = 0
                  ORDER BY coalesce(i2.season, 0) = 0, i2.season, {} LIMIT 1)
             FROM items WHERE path IS NOT NULL AND hidden = 0 AND category = ?{matching}
             GROUP BY show ORDER BY {order}",
            crate::index::episode_order("i2.")
        );
        let mut params = vec![Value::Text(category.id().to_owned())];
        params.extend(filter.params);
        let conn = self.conn()?;
        let mut statement = conn.prepare(&restrict(&sql, access))?;
        let rows = statement.query_map(rusqlite::params_from_iter(params), |row| {
            Ok(Group {
                key: row.get(0)?,
                title: row.get(1)?,
                count: row.get(2)?,
                year: row.get(3)?,
                genre: row.get(4)?,
                representative: ItemId(row.get(5)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Lists the episodes of one season of a show, sorted and filtered. The natural order
    /// is episode order.
    ///
    /// # Errors
    ///
    /// As [`list_items`](Self::list_items).
    pub fn list_episodes(
        &self,
        show: &str,
        season: u32,
        options: &ListOptions,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        let filter = Filter::new(options, "items")?;
        let sql = format!(
            "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
             AND category = 'shows' AND show = ? AND season = ?{} ORDER BY {}",
            filter.sql,
            item_order(options, &crate::index::episode_order("items.")),
        );
        let mut params = vec![
            Value::Text(show.to_owned()),
            Value::Integer(i64::from(season)),
        ];
        params.extend(filter.params);
        self.list_summaries(access, &sql, params)
    }

    /// Lists every episode of a show across its seasons, sorted and filtered (the show
    /// page). The natural order is regular seasons first, then specials (season 0), each
    /// in episode order.
    ///
    /// # Errors
    ///
    /// As [`list_items`](Self::list_items).
    pub fn list_show_episodes(
        &self,
        show: &str,
        options: &ListOptions,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        let filter = Filter::new(options, "items")?;
        // No commas inside terms: `reversed` splits the order on them.
        let natural = format!(
            "(items.season IS NULL OR items.season = 0), items.season, {}",
            crate::index::episode_order("items.")
        );
        let sql = format!(
            "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
             AND category = 'shows' AND show = ?{} ORDER BY {}",
            filter.sql,
            item_order(options, &natural),
        );
        let mut params = vec![Value::Text(show.to_owned())];
        params.extend(filter.params);
        self.list_summaries(access, &sql, params)
    }

    /// Lists a channel's episodes, optionally only one grouping, sorted and filtered. The
    /// natural order is episode order.
    ///
    /// # Errors
    ///
    /// As [`list_items`](Self::list_items).
    pub fn list_channel_episodes(
        &self,
        channel: &str,
        grouping: Option<&str>,
        options: &ListOptions,
        page: Page,
        access: Access,
    ) -> Result<Vec<ItemSummary>> {
        let filter = Filter::new(options, "items")?;
        let sql = format!(
            "SELECT {SUMMARY_COLUMNS} FROM items WHERE path IS NOT NULL AND hidden = 0
             AND category = 'channels' AND show = ?1 AND (?2 IS NULL OR grouping = ?2){}
             ORDER BY {} LIMIT ? OFFSET ?",
            filter.sql,
            item_order(options, &crate::index::episode_order("items.")),
        );
        let mut params = vec![
            Value::Text(channel.to_owned()),
            grouping.map_or(Value::Null, |g| Value::Text(g.to_owned())),
        ];
        params.extend(filter.params);
        params.push(Value::Integer(i64::from(page.limit)));
        params.push(Value::Integer(i64::from(page.offset)));
        self.list_summaries(access, &sql, params)
    }

    /// What a category's items can be filtered by.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn filter_choices(&self, category: Category, access: Access) -> Result<FilterChoices> {
        const VISIBLE: &str = "items.path IS NOT NULL AND items.hidden = 0 AND items.category = ?1";
        let conn = self.conn()?;
        let id = category.id();
        let strings = |sql: &str| -> Result<Vec<String>> {
            let mut statement = conn.prepare(&restrict(sql, access))?;
            let rows = statement.query_map([id], |row| row.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let genres = strings(&format!(
            "SELECT MIN(genre) FROM items WHERE {VISIBLE} AND genre IS NOT NULL AND genre <> ''
             GROUP BY lower(genre) ORDER BY lower(genre)"
        ))?;
        let people = strings(&format!(
            "SELECT MIN(p.name) FROM people p JOIN items ON items.id = p.item_id
             WHERE {VISIBLE} GROUP BY lower(p.name) ORDER BY lower(p.name)"
        ))?;
        let decades = {
            let mut statement = conn.prepare(&restrict(
                &format!(
                    "SELECT DISTINCT year / 10 * 10 FROM items WHERE {VISIBLE}
                     AND year IS NOT NULL ORDER BY 1"
                ),
                access,
            ))?;
            let rows = statement.query_map([id], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let exists = |condition: &str| -> Result<bool> {
            Ok(conn.query_row(
                &restrict(
                    &format!("SELECT EXISTS (SELECT 1 FROM items WHERE {VISIBLE} AND {condition})"),
                    access,
                ),
                [id],
                |row| row.get(0),
            )?)
        };
        let uhd = exists(&format!(
            "max(coalesce(width, 0), coalesce(height, 0)) >= {UHD_MIN_SIDE}"
        ))?;
        let hdr = exists("hdr = 1")?;
        Ok(FilterChoices {
            genres,
            decades,
            people,
            uhd,
            hdr,
        })
    }
}

/// Unit tests for building orders.
#[cfg(test)]
mod tests {
    use super::reversed;

    /// Reversing keeps missing values last.
    #[test]
    fn reverses_orders() {
        assert_eq!(
            reversed("episode IS NULL, episode, sort_key"),
            "episode IS NULL, episode DESC, sort_key DESC"
        );
    }
}
