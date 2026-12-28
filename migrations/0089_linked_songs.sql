-- Songs from linked servers live in `tracks` like the library's own, so
-- the queue, playlists, search, favorites and stats work by id as they
-- always have. `linked` marks them, so nothing that opens files, checks
-- the library or writes tags ever touches one. Their path is made up
-- (djinn-link://<server>/<folder>/<their id>), never a real file.
ALTER TABLE tracks ADD COLUMN linked INTEGER NOT NULL DEFAULT 0;
CREATE INDEX tracks_linked ON tracks (id) WHERE linked = 1;

-- Which server and song each one is. Rows outlive a link, so plays and
-- playlists keep them and linking again brings the same songs back.
CREATE TABLE linked_tracks (
    track_id  INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
    -- The other server's id (`links.server_id`).
    server_id TEXT    NOT NULL,
    their_id  INTEGER NOT NULL,
    -- A fingerprint of what the other side sent, to fetch only changes.
    version   TEXT    NOT NULL,
    -- Why it's hidden ('' shown): away (its server can't be reached),
    -- same (the library has its own copy), gone (no longer shared, or the
    -- link ended).
    hidden    TEXT    NOT NULL DEFAULT '' CHECK (hidden IN ('', 'away', 'same', 'gone')),
    -- The library's own song it's a copy of, when hidden as 'same'.
    same_as   INTEGER,
    UNIQUE (server_id, their_id)
);

-- The other server's catalog as last fetched, to notice when it changes.
ALTER TABLE links ADD COLUMN catalog TEXT NOT NULL DEFAULT '';
ALTER TABLE links ADD COLUMN catalog_at INTEGER;
