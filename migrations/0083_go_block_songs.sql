-- DJINN GO: never play a single song too. SQLite can't change a CHECK, so
-- the table is made again with 'track' allowed and the blocks copied over.

CREATE TABLE go_blocks_new (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind    TEXT    NOT NULL CHECK (kind IN ('artist', 'album', 'genre', 'track')),
    ref     TEXT    NOT NULL,
    name    TEXT    NOT NULL,
    at      INTEGER NOT NULL,
    PRIMARY KEY (user_id, kind, ref)
);

INSERT INTO go_blocks_new (user_id, kind, ref, name, at)
    SELECT user_id, kind, ref, name, at FROM go_blocks;

DROP TABLE go_blocks;

ALTER TABLE go_blocks_new RENAME TO go_blocks;
