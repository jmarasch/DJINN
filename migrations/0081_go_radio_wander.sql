-- How far each person's DJINN GO radio wanders from where it started:
-- close (its artist often, its genres only), some (the usual) or far.
ALTER TABLE go_prefs ADD COLUMN radio_wander TEXT NOT NULL DEFAULT 'some'
    CHECK (radio_wander IN ('close', 'some', 'far'));
