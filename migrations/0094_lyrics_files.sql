-- Fixing lyrics in the files themselves, here or on another DJINN that
-- shares them.

-- When the `.lrc` beside a song was last changed, so a new, edited or
-- removed one is noticed though the song file is the same. 0: there was
-- none; NULL: not looked yet.
ALTER TABLE lyrics ADD COLUMN lrc_mtime INTEGER;

-- Words found not to be a song's, by a fingerprint of the words alone (no
-- timing, punctuation or capitals). They're refused wherever they come from,
-- where `lyrics_blocks` refuses one source's exact text.
CREATE TABLE lyrics_wrong (
    track_id INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    words    TEXT    NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (track_id, words)
) WITHOUT ROWID;

-- What a file's sound is, tags left out: '' when DJINN can't tell, NULL when
-- it hasn't looked. A file that changed but has the same mark was only
-- retagged (by another program or another DJINN, over a shared folder), so
-- its sound analysis, loudness and what the AI heard still hold.
ALTER TABLE tracks ADD COLUMN audio_mark TEXT;

DROP TRIGGER tracks_file_changed;
CREATE TRIGGER tracks_file_changed AFTER UPDATE OF size, mtime ON tracks
WHEN (old.size <> new.size OR old.mtime <> new.mtime)
 AND NOT (coalesce(old.audio_mark, '') <> '' AND new.audio_mark IS old.audio_mark)
 AND NOT EXISTS (SELECT 1 FROM file_edits f
                 WHERE f.path = new.path AND f.size = new.size AND f.mtime = new.mtime
                   AND f.kind NOT IN ('replace', 'undo-replace'))
BEGIN
    UPDATE track_sound SET features_version = NULL WHERE track_id = new.id;
    DELETE FROM track_heard WHERE track_id = new.id;
END;
