-- QuickShow library schema, version 2: profiles and per-profile item state (decisions
-- Q-STATE-1, Q-STATE-2), and the codec strings of each item (decision Q-CAP-4).

-- Named profiles without passwords; any client may create, rename and delete them.
CREATE TABLE profiles (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    created_at INTEGER NOT NULL
);

-- Resume position, watched flag and favourite flag per profile and item.
CREATE TABLE item_state (
    profile_id  INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    item_id     INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    position_ms INTEGER NOT NULL DEFAULT 0,
    watched     INTEGER NOT NULL DEFAULT 0,
    favorite    INTEGER NOT NULL DEFAULT 0,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (profile_id, item_id)
);
CREATE INDEX item_state_recent ON item_state (profile_id, updated_at);

-- Space-separated codec strings of each item (filled in by the migration code for
-- existing rows).
ALTER TABLE items ADD COLUMN codecs TEXT NOT NULL DEFAULT '';
