CREATE TABLE instance_state (
 id INTEGER PRIMARY KEY CHECK(id=1), issuer TEXT NOT NULL,
 initialized INTEGER NOT NULL DEFAULT 0, generation INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE users (
 id TEXT PRIMARY KEY NOT NULL, login TEXT UNIQUE NOT NULL, email TEXT UNIQUE NOT NULL,
 name TEXT NOT NULL, verified_at INTEGER, evidence TEXT,
 active INTEGER NOT NULL DEFAULT 1, admin INTEGER NOT NULL, generation INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE enrollments (
 hash TEXT PRIMARY KEY NOT NULL, user_id TEXT UNIQUE NOT NULL, login TEXT NOT NULL,
 email TEXT NOT NULL, name TEXT NOT NULL, admin INTEGER NOT NULL,
 generation INTEGER NOT NULL, expires INTEGER NOT NULL, consumed INTEGER
);
CREATE TABLE passkeys (
 credential BLOB PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users,
 version INTEGER NOT NULL DEFAULT 1, data TEXT NOT NULL, counter INTEGER NOT NULL,
 nickname TEXT NOT NULL DEFAULT 'Passkey', last_used INTEGER
);
CREATE INDEX user_keys ON passkeys(user_id);
CREATE TABLE clients (
 id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, secret TEXT NOT NULL,
 auth TEXT NOT NULL CHECK(auth IN ('client_secret_basic','client_secret_post')),
 scopes TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 1, policy INTEGER NOT NULL DEFAULT 1,
 first_party INTEGER NOT NULL DEFAULT 0, skip_consent INTEGER NOT NULL DEFAULT 0,
 require_verified INTEGER NOT NULL DEFAULT 0, CHECK(first_party OR NOT skip_consent)
);
CREATE TABLE client_redirects (
 client_id TEXT NOT NULL REFERENCES clients, uri TEXT NOT NULL, PRIMARY KEY(client_id,uri)
);
CREATE TABLE consents (
 user_id TEXT NOT NULL REFERENCES users, client_id TEXT NOT NULL REFERENCES clients,
 scopes TEXT NOT NULL, policy INTEGER NOT NULL, granted INTEGER NOT NULL, revoked INTEGER,
 PRIMARY KEY(user_id,client_id)
);
CREATE TABLE sessions (
 hash TEXT PRIMARY KEY NOT NULL, user_id TEXT REFERENCES users, enrollment TEXT REFERENCES enrollments,
 method TEXT NOT NULL, generation INTEGER NOT NULL, auth_time INTEGER NOT NULL,
 touched INTEGER NOT NULL, expires INTEGER NOT NULL, revoked INTEGER,
 CHECK((user_id IS NULL) <> (enrollment IS NULL))
);
CREATE TABLE auth_requests (
 id TEXT PRIMARY KEY NOT NULL, binding TEXT NOT NULL, session TEXT REFERENCES sessions,
 client_id TEXT NOT NULL REFERENCES clients, policy INTEGER NOT NULL,
 uri TEXT NOT NULL, scopes TEXT NOT NULL, state TEXT, nonce TEXT, challenge TEXT NOT NULL,
 prompt TEXT NOT NULL, max_age INTEGER, hint_sub TEXT, stage TEXT NOT NULL, expires INTEGER NOT NULL
);
CREATE TABLE authorization_codes (
 hash TEXT PRIMARY KEY NOT NULL, request_id TEXT UNIQUE NOT NULL, user_id TEXT NOT NULL REFERENCES users,
 session TEXT NOT NULL REFERENCES sessions, client_id TEXT NOT NULL REFERENCES clients,
 policy INTEGER NOT NULL, uri TEXT NOT NULL, scopes TEXT NOT NULL, challenge TEXT NOT NULL,
 nonce TEXT, auth_time INTEGER NOT NULL, expires INTEGER NOT NULL, exchanged INTEGER
);
CREATE TABLE access_tokens (
 hash TEXT PRIMARY KEY NOT NULL, code TEXT UNIQUE NOT NULL REFERENCES authorization_codes,
 session TEXT NOT NULL REFERENCES sessions, user_id TEXT NOT NULL REFERENCES users,
 client_id TEXT NOT NULL REFERENCES clients, scopes TEXT NOT NULL, policy INTEGER NOT NULL,
 expires INTEGER NOT NULL, revoked INTEGER
);
CREATE TABLE signing_keys (
 kid TEXT PRIMARY KEY NOT NULL, jwk TEXT NOT NULL, file TEXT NOT NULL UNIQUE, published INTEGER NOT NULL,
 activated INTEGER, retired INTEGER, removed INTEGER
);
CREATE UNIQUE INDEX one_signer ON signing_keys((1)) WHERE activated IS NOT NULL AND retired IS NULL;
CREATE TABLE audit_events (
 id INTEGER PRIMARY KEY, actor TEXT, target TEXT, event TEXT NOT NULL, result TEXT NOT NULL,
 at INTEGER NOT NULL, request_id TEXT NOT NULL
);
