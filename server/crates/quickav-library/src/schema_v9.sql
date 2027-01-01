-- QuickAV library schema, version 9: how videos played on each device, for deciding which
-- ones it gets in segments (Implementation.md Q-API-11). Kept for 30 days.
CREATE TABLE playbacks (
    device   TEXT NOT NULL,             -- the client's own random ID
    network  TEXT NOT NULL,             -- wired, wifi, mobile or other
    item     INTEGER NOT NULL,          -- may be gone: the numbers still count
    at       INTEGER NOT NULL,          -- seconds since the Unix epoch
    length   INTEGER NOT NULL,          -- the video's length in seconds
    bitrate  INTEGER NOT NULL,          -- its bits per second
    segments INTEGER NOT NULL,          -- played in segments (1) or from the file (0)
    stalled  INTEGER NOT NULL           -- whether it stopped to wait for data
);
CREATE INDEX playbacks_device ON playbacks (device, network);
CREATE INDEX playbacks_at ON playbacks (at);
