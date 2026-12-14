-- Some songs carry only a release group's watermark in their lyrics tag or a
-- .lrc file (a Telegram or web link such as "www.t.me/pmedia_music") in place
-- of any words. DJINN now reads these as no lyrics and looks the song up
-- afresh, and lists them under Library Problems. `promo` holds the watermark
-- text (NULL for ordinary lyrics), as the evidence for the problem row.
ALTER TABLE lyrics ADD COLUMN promo TEXT;

-- Rows already read from a file or .lrc whose words look like a link are read
-- again, so the new check can reclassify a watermark as no lyrics (the check
-- runs in Rust, so this only forces the re-read; real lyrics are left alone).
UPDATE lyrics SET file_mtime = NULL
WHERE source IN ('file', 'lrc')
  AND plain IS NOT NULL
  AND (plain LIKE '%t.me/%'
    OR plain LIKE '%://%'
    OR plain LIKE '%www.%'
    OR plain LIKE '%telegram%');
