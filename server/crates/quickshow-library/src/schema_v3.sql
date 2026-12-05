-- QuickShow library schema, version 3: PIN locks (decisions Q-PIN-1, Q-PIN-2).

-- Server-wide settings: `pin_hash`, `pin_salt` (hex) and `lock_explicit` ('0' or '1').
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Locked folders: every item at or below one of these paths needs the PIN.
CREATE TABLE locks (
    path       BLOB PRIMARY KEY,
    created_at INTEGER NOT NULL
);

-- Whether the item is tagged explicit (rtng), and whether it is currently locked. Both are
-- filled in by the migration code and kept up to date by the library.
ALTER TABLE items ADD COLUMN explicit INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN locked INTEGER NOT NULL DEFAULT 0;
CREATE INDEX items_locked ON items (locked);
