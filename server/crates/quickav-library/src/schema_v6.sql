-- QuickAV library schema, version 6: the release date of each item, as much of
-- `YYYY-MM-DD` as its date tag gives (decisions Q-LIB-13, Q-API-8). Episode order (episode
-- number, then release date) and sorting by date use it. The migration code fills it in
-- from the stored descriptions.
ALTER TABLE items ADD COLUMN released TEXT;
CREATE INDEX items_released ON items (category, released);
