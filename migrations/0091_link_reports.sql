-- Listeners' reports on a linked server's songs go to that server.
--
-- On the server that owns the music: reports that came from a linked
-- server, one per server, song and reason. No names come with them, only
-- the server's name as it was then.
CREATE TABLE link_reports (
    track_id   INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    server_id  TEXT    NOT NULL,
    from_name  TEXT    NOT NULL,
    reason     TEXT    NOT NULL,
    note       TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (track_id, server_id, reason)
);

-- On the listener's server: reports on linked songs waiting to be sent,
-- kept until the owner has them (it may be away).
CREATE TABLE link_reports_out (
    track_id   INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    reason     TEXT    NOT NULL,
    note       TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (track_id, user_id)
);
