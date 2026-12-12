-- DJINN GO: hearts on genres, and what someone never wants GO to pick for
-- them. Genres have no ids, so they go by their normalized name; `name` is
-- how the genre (or artist or album) was shown when it was marked.

CREATE TABLE go_genre_likes (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    genre   TEXT    NOT NULL,
    name    TEXT    NOT NULL,
    at      INTEGER NOT NULL,
    PRIMARY KEY (user_id, genre)
);

-- Never play: an artist's or album's id, or a genre's normalized name, as
-- text. Wild play, radio and the phone's own picks leave these out; searching
-- and playing them on purpose still works.
CREATE TABLE go_blocks (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind    TEXT    NOT NULL CHECK (kind IN ('artist', 'album', 'genre')),
    ref     TEXT    NOT NULL,
    name    TEXT    NOT NULL,
    at      INTEGER NOT NULL,
    PRIMARY KEY (user_id, kind, ref)
);
