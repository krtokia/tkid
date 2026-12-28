-- Keep assets in the same SQLite snapshot as their immutable manifest.
CREATE TABLE themes (
 id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, manifest TEXT NOT NULL,
 image BLOB NOT NULL, font BLOB NOT NULL, checksum BLOB NOT NULL, created INTEGER NOT NULL
);
ALTER TABLE instance_state ADD COLUMN theme TEXT NOT NULL DEFAULT 'default';
ALTER TABLE instance_state ADD COLUMN previous_theme TEXT;
