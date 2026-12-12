-- Admin pages show Basic or Advanced settings, chosen per admin (key
-- admin_level.<user id>; no row means Basic). Admins who already had every
-- setting in front of them keep seeing all of it.
INSERT OR IGNORE INTO settings (key, value)
SELECT 'admin_level.' || id, 'advanced' FROM users WHERE role = 'admin';
