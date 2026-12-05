-- Admin levels start on Basic for everyone until they choose Advanced: undo
-- 79, which had put existing admins on Advanced.
DELETE FROM settings WHERE key LIKE 'admin_level.%';
