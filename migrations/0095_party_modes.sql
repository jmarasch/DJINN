-- Party styles become party modes: each can also lean into music and ban
-- music. `lean_share` is how much of the mode's own mix (percent) comes
-- from what it leans into.
ALTER TABLE party_styles ADD COLUMN lean_share INTEGER NOT NULL DEFAULT 70;

-- What a mode leans into (lean = 1) or bans (lean = 0). `ref` is an
-- artist's or a song's id, or a genre's name.
CREATE TABLE party_mode_rules (
    style_id INTEGER NOT NULL REFERENCES party_styles (id) ON DELETE CASCADE,
    kind     TEXT    NOT NULL CHECK (kind IN ('artist', 'genre', 'track')),
    ref      TEXT    NOT NULL COLLATE NOCASE,
    lean     INTEGER NOT NULL DEFAULT 0,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (style_id, kind, ref)
) WITHOUT ROWID;

-- The first style is what parties teach while no mode is on, so it has to
-- exist.
INSERT OR IGNORE INTO party_styles (id, name, created_at)
VALUES (1, 'Everyday', CAST(strftime('%s', 'now') AS INTEGER) * 1000);

-- A style other than that one in use is now a mode that's on.
INSERT OR IGNORE INTO settings (key, value)
SELECT 'party_mode', value FROM settings
WHERE key = 'party_style' AND CAST(value AS INTEGER) > 1;
