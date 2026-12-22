-- Linked servers, stage 4: keeping copies of a linked server's songs.
--
-- The owner of the music decides whether the other side may keep copies
-- and for how long they last once the owner can't be reached (the lease,
-- in hours; NULL for no end). The other side keeps what it was last told,
-- and chooses what to keep: never, songs that play, chosen artists and
-- albums, or everything it lacks.
ALTER TABLE links ADD COLUMN copies_allowed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE links ADD COLUMN lease_hours INTEGER DEFAULT 720;
ALTER TABLE links ADD COLUMN their_copies INTEGER NOT NULL DEFAULT 0;
ALTER TABLE links ADD COLUMN their_lease_hours INTEGER DEFAULT 720;
ALTER TABLE links ADD COLUMN keep TEXT NOT NULL DEFAULT 'never'
    CHECK (keep IN ('never', 'played', 'chosen', 'everything'));

-- A kept copy: a plain file in the copies folder, which DJINN put there.
-- Only files listed here (still that size) are ever deleted.
ALTER TABLE linked_tracks ADD COLUMN copy_path TEXT;
ALTER TABLE linked_tracks ADD COLUMN copy_size INTEGER;
ALTER TABLE linked_tracks ADD COLUMN copy_at INTEGER;
ALTER TABLE linked_tracks ADD COLUMN copy_used INTEGER;
CREATE INDEX linked_tracks_copies ON linked_tracks (server_id) WHERE copy_path IS NOT NULL;

-- Artists and albums chosen to keep (the "chosen" choice). Copies of their
-- songs stay when the size limit makes room.
CREATE TABLE linked_keep (
    kind    TEXT    NOT NULL CHECK (kind IN ('artist', 'album')),
    item_id INTEGER NOT NULL,
    PRIMARY KEY (kind, item_id)
);
