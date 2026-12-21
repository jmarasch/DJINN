-- Linked servers: another DJINN whose music shows in this one's library,
-- and the other way round. Either side asks; the other side's admin
-- accepts with their password. Each side keeps the other's certificate
-- pinned, a secret of its own to sign its requests with, and only a hash
-- of the other side's secret. Ending a link deletes the row.
CREATE TABLE links (
    id                INTEGER PRIMARY KEY,
    -- The other server's id (`go_announce::server_id`).
    server_id         TEXT    NOT NULL UNIQUE,
    name              TEXT    NOT NULL,
    -- Where to reach it, like https://192.168.1.20:8066.
    address           TEXT    NOT NULL,
    -- SHA-256 of its certificate, hex: the only one accepted from it.
    fingerprint       TEXT    NOT NULL,
    -- What this server signs its requests to the other with.
    own_secret        TEXT    NOT NULL,
    -- SHA-256 of the other side's secret, hex. Empty while this side asked
    -- and the other hasn't accepted yet.
    their_secret_hash TEXT    NOT NULL DEFAULT '',
    -- asking: this side asked. waiting: the other side asked, for this
    -- side's admin to answer. linked. declined: the other side said no.
    status            TEXT    NOT NULL CHECK (status IN ('asking', 'waiting', 'linked', 'declined')),
    -- Library folders this side shares with the other, a JSON array.
    shared            TEXT    NOT NULL DEFAULT '[]',
    -- What the other side said it shares, at the last contact.
    their_folders     INTEGER NOT NULL DEFAULT 0,
    their_songs       INTEGER NOT NULL DEFAULT 0,
    version           TEXT,
    requested_at      INTEGER NOT NULL,
    linked_at         INTEGER,
    linked_by         INTEGER REFERENCES users (id) ON DELETE SET NULL,
    -- This side's last request that the other answered.
    last_contact      INTEGER,
    -- The other side's last signed request here.
    last_heard        INTEGER,
    -- Why this side's last request failed, if it did.
    problem           TEXT
);
