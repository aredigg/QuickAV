-- QuickAV library schema, version 7: what lists are filtered by (decision Q-API-8). The
-- genre, the size of the largest video track and whether any video track is HDR (HDR10,
-- HLG or Dolby Vision), and the people credited (`iTunMOVI`). The migration code fills
-- them in from the stored descriptions.
ALTER TABLE items ADD COLUMN genre TEXT;
ALTER TABLE items ADD COLUMN width INTEGER;
ALTER TABLE items ADD COLUMN height INTEGER;
ALTER TABLE items ADD COLUMN hdr INTEGER NOT NULL DEFAULT 0;
CREATE INDEX items_genre ON items (category, genre COLLATE NOCASE);

-- The people of each item, in tag order.
CREATE TABLE people (
    item_id   INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    job       TEXT NOT NULL,
    name      TEXT NOT NULL,
    character TEXT,
    PRIMARY KEY (item_id, position)
);
CREATE INDEX people_name ON people (name COLLATE NOCASE);
