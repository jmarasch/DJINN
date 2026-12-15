-- Lyrics can now be typed or pasted by hand in the Library Editor: source
-- 'edited', which a library re-scan, an LRCLIB lookup, the AI listener and
-- imports never overwrite. SQLite can't change a CHECK, so the table is
-- rebuilt with the new value allowed (the same dance as migration 0057).
DROP TRIGGER lyrics_fts_insert;
DROP TRIGGER lyrics_fts_update;
DROP TRIGGER lyrics_fts_delete;
DROP INDEX lyrics_source;
DROP INDEX lyrics_words;
DROP INDEX lyrics_timed;

ALTER TABLE lyrics RENAME TO lyrics_before_edited;

CREATE TABLE lyrics (
    track_id          INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
    synced            TEXT,
    plain             TEXT,
    instrumental      INTEGER NOT NULL DEFAULT 0,
    source            TEXT    NOT NULL CHECK (source IN ('lrc', 'file', 'lrclib', 'bulk', 'edited', 'none')),
    -- The song file's mtime when it was read, so a changed file is read again.
    file_mtime        INTEGER,
    -- When LRCLIB was last asked about it.
    online_checked_at INTEGER,
    updated_at        INTEGER NOT NULL,
    -- 0 nothing, 1 an AI made the words by listening, 2 a person's words an AI timed.
    ai                INTEGER NOT NULL DEFAULT 0,
    ai_model          TEXT,
    ai_match          INTEGER,
    import_name       TEXT,
    imported_at       INTEGER,
    -- 1 when an admin removed AI lyrics, to keep the song out of the AI queue.
    ai_removed        INTEGER NOT NULL DEFAULT 0,
    -- Junk kept as evidence for the Library Problems list (NULL for clean lyrics).
    promo             TEXT
);

INSERT INTO lyrics (track_id, synced, plain, instrumental, source, file_mtime, online_checked_at,
                    updated_at, ai, ai_model, ai_match, import_name, imported_at, ai_removed, promo)
SELECT track_id, synced, plain, instrumental, source, file_mtime, online_checked_at,
       updated_at, ai, ai_model, ai_match, import_name, imported_at, ai_removed, promo
FROM lyrics_before_edited;

DROP TABLE lyrics_before_edited;

CREATE INDEX lyrics_source ON lyrics (source);
CREATE INDEX lyrics_words ON lyrics (track_id) WHERE synced IS NOT NULL OR plain IS NOT NULL;
CREATE INDEX lyrics_timed ON lyrics (track_id) WHERE synced IS NOT NULL;

CREATE TRIGGER lyrics_fts_insert AFTER INSERT ON lyrics WHEN new.plain IS NOT NULL BEGIN
    INSERT INTO lyrics_fts (rowid, plain) VALUES (new.track_id, new.plain);
END;

CREATE TRIGGER lyrics_fts_update AFTER UPDATE OF plain ON lyrics BEGIN
    INSERT INTO lyrics_fts (lyrics_fts, rowid, plain)
    SELECT 'delete', old.track_id, old.plain WHERE old.plain IS NOT NULL;
    INSERT INTO lyrics_fts (rowid, plain)
    SELECT new.track_id, new.plain WHERE new.plain IS NOT NULL;
END;

CREATE TRIGGER lyrics_fts_delete AFTER DELETE ON lyrics WHEN old.plain IS NOT NULL BEGIN
    INSERT INTO lyrics_fts (lyrics_fts, rowid, plain) VALUES ('delete', old.track_id, old.plain);
END;

INSERT INTO lyrics_fts (lyrics_fts) VALUES ('rebuild');
