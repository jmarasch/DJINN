-- Checking lyrics people wrote against what the lyrics listener hears.
CREATE TABLE lyrics_checks (
    track_id     INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
    -- Signs in the text that it may not be the song's words (space
    -- separated), and the chance they give it, 0 to 100.
    signs        TEXT    NOT NULL DEFAULT '',
    chance       INTEGER NOT NULL DEFAULT 0,
    -- 1 when an admin asked for this song: it goes first.
    asked        INTEGER NOT NULL DEFAULT 0,
    status       TEXT    NOT NULL DEFAULT 'new' CHECK (status IN ('new', 'working', 'done', 'failed')),
    worker       TEXT,
    taken_at     INTEGER,
    attempts     INTEGER NOT NULL DEFAULT 0,
    error        TEXT,
    verdict      TEXT CHECK (verdict IN ('right', 'unsure', 'wrong', 'no_singing')),
    -- Three-word runs the lyrics and the hearing share, in percent.
    shared_pct   INTEGER,
    lyric_words  INTEGER,
    heard_words  INTEGER,
    -- How sure the listener was of what it heard, in percent.
    sure_pct     INTEGER,
    language     TEXT,
    heard        TEXT,
    model        TEXT,
    checked_at   INTEGER,
    -- What an admin said, which stands over the listener.
    reviewed     TEXT CHECK (reviewed IN ('right', 'wrong'))
);
CREATE INDEX lyrics_checks_todo ON lyrics_checks (status, asked, chance);
CREATE INDEX lyrics_checks_verdict ON lyrics_checks (verdict);

-- Verdicts on lyrics since replaced or removed: only what's needed to learn
-- which signs mean wrong lyrics (never the text).
CREATE TABLE lyrics_check_log (
    id       INTEGER PRIMARY KEY,
    signs    TEXT    NOT NULL,
    wrong    INTEGER NOT NULL,
    ended_at INTEGER NOT NULL
);

-- New words are new lyrics: what was said about the old ones goes.
CREATE TRIGGER lyrics_checks_changed AFTER UPDATE OF plain ON lyrics
WHEN new.plain IS NOT old.plain BEGIN
    INSERT INTO lyrics_check_log (signs, wrong, ended_at)
    SELECT signs, coalesce(reviewed, verdict) = 'wrong', unixepoch() * 1000 FROM lyrics_checks
    WHERE track_id = new.track_id AND coalesce(reviewed, verdict) IN ('right', 'wrong');
    DELETE FROM lyrics_checks WHERE track_id = new.track_id;
END;
CREATE TRIGGER lyrics_checks_gone AFTER DELETE ON lyrics BEGIN
    DELETE FROM lyrics_checks WHERE track_id = old.track_id;
END;

-- Things on the Library Problems page an admin said are fine as they are.
-- `item` is the song ("t12"), the album ("a5"), or else the path or names.
CREATE TABLE problems_fine (
    kind      TEXT    NOT NULL,
    item      TEXT    NOT NULL,
    marked_at INTEGER NOT NULL,
    PRIMARY KEY (kind, item)
) WITHOUT ROWID;
