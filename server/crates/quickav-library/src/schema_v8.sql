-- QuickAV library schema, version 8: what the music screen shows for each track in a
-- list (Design.md §5.9): work, movement name, number and count, "show work and movement",
-- and composer. The migration code fills them in from the stored descriptions.
ALTER TABLE items ADD COLUMN work TEXT;
ALTER TABLE items ADD COLUMN movement TEXT;
ALTER TABLE items ADD COLUMN movement_number INTEGER;
ALTER TABLE items ADD COLUMN movement_count INTEGER;
ALTER TABLE items ADD COLUMN show_movement INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN composer TEXT;
