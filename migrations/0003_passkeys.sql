ALTER TABLE passkeys ADD COLUMN created INTEGER;
UPDATE passkeys SET created=(
 SELECT min(at) FROM audit_events WHERE event='register' AND target=passkeys.user_id AND result='ok'
);
ALTER TABLE enrollments ADD COLUMN existing_user INTEGER NOT NULL DEFAULT 0;
ALTER TABLE enrollments ADD COLUMN revoke_others INTEGER NOT NULL DEFAULT 0;
