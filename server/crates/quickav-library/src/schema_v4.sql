-- QuickAV library schema, version 4: no table changes. Since this version the probe reads
-- more tags (work and movement, rating, cast and crew, music credits; decision Q-MEDIA-7),
-- so every file is read again on the next scan: a modification time no file has makes
-- each item look changed. Items keep their IDs and per-profile state.
UPDATE items SET modified_ns = -1;
