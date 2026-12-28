-- Songs DJINN couldn't read before (AAC over 65 kHz, MP3s whose length
-- header says zero) are analyzed and listened to again. Songs whose loudness
-- was lost to a retag need nothing here: they count as waiting on their own.
UPDATE track_sound SET features_version = NULL
WHERE features IS NULL AND track_id IN
    (SELECT id FROM tracks WHERE linked = 0 AND loudness_lufs IS NULL);
DELETE FROM track_heard
WHERE heard IS NULL AND track_id IN
    (SELECT id FROM tracks WHERE linked = 0 AND loudness_lufs IS NULL);
