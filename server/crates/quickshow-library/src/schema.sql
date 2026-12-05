-- QuickShow library schema, version 1. Applied by `index.rs` when `PRAGMA user_version` is 0.

-- Every media item ever seen. `path` is NULL while the file is missing; the row is kept for
-- the retention period so a returning (renamed, moved, re-mounted) file keeps its ID.
CREATE TABLE items (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,  -- stable object ID, never reused
    path          BLOB UNIQUE,                        -- raw OS path bytes
    size          INTEGER NOT NULL,
    modified_ns   INTEGER NOT NULL,
    fingerprint   BLOB NOT NULL,
    category      TEXT NOT NULL,
    info          TEXT NOT NULL,                      -- MediaInfo as JSON
    title         TEXT NOT NULL,
    sort_key      TEXT NOT NULL,
    show          TEXT,
    season        INTEGER,
    episode       INTEGER,
    grouping      TEXT,
    artist        TEXT,
    album_artist  TEXT,
    album         TEXT,
    disc          INTEGER,
    track         INTEGER,
    year          INTEGER,
    duration_ms   INTEGER,
    search_text   TEXT NOT NULL,                      -- lower-cased searchable fields
    added_at      INTEGER NOT NULL,
    changed_at    INTEGER NOT NULL,
    missing_since INTEGER,
    hidden        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX items_fingerprint ON items (fingerprint);
CREATE INDEX items_category ON items (category, sort_key);
CREATE INDEX items_show ON items (category, show, season, episode);
CREATE INDEX items_album ON items (category, album_artist, album, disc, track);

-- Files that could not be probed, so unchanged broken files are not probed on every scan.
CREATE TABLE failures (
    path        BLOB PRIMARY KEY,
    size        INTEGER NOT NULL,
    modified_ns INTEGER NOT NULL,
    error       TEXT NOT NULL,
    at          INTEGER NOT NULL
);

-- Change log: the source of update IDs and push notifications (pruned to a bounded length).
CREATE TABLE changes (
    seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id INTEGER NOT NULL,
    kind    TEXT NOT NULL,
    at      INTEGER NOT NULL
);
