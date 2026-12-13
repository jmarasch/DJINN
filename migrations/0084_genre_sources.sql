-- Genre sources: each online source's answer for each album, kept apart so
-- the admin's order of sources can change without asking again.
CREATE TABLE genre_answers (
    album_id   INTEGER NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    -- discogs, deezer, apple, musicbrainz or spotify
    source     TEXT    NOT NULL,
    -- What the source matched ("Artist - Album (id)"); NULL: it didn't find
    -- the album.
    matched    TEXT,
    -- The genres it gave, as it gave them, comma separated.
    genres     TEXT    NOT NULL DEFAULT '',
    checked_at INTEGER NOT NULL,
    PRIMARY KEY (album_id, source)
);

-- The genre DJINN shows and plays a song by: a hand correction, else the
-- first source in the admin's order that found its album, else the file's
-- own tag when it's a genre DJINN knows; '' for none. NULL until worked
-- out. Library checks never write it, so the database stays master over
-- the files.
ALTER TABLE tracks ADD COLUMN chosen_genre TEXT;

-- MusicBrainz's album lookups so far become its answers, so nothing is
-- asked again.
INSERT INTO genre_answers (album_id, source, matched, genres, checked_at)
    SELECT id, 'musicbrainz', mbid, coalesce(genres, ''), info_checked_at
    FROM albums WHERE info_checked_at IS NOT NULL;

-- The chosen genre shows in the song lists.
DROP TRIGGER browse_tracks_update;
CREATE TRIGGER browse_tracks_update AFTER UPDATE OF
    title, artist, album, album_artist, artist_id, album_id, track_no, disc_no,
    year, genre, chosen_genre, added_at, removed_at ON tracks
BEGIN UPDATE browse_version SET version = version + 1; END;
