PRAGMA foreign_keys=ON;
PRAGMA journal_mode=WAL;
PRAGMA secure_delete=ON;
PRAGMA busy_timeout=3000;
CREATE TABLE IF NOT EXISTS accounts(
 id TEXT PRIMARY KEY, recovery TEXT UNIQUE NOT NULL,
 passkey TEXT UNIQUE NOT NULL, publicKey TEXT NOT NULL, counter INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS devices(
 account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE, id TEXT NOT NULL,
 name TEXT NOT NULL, key TEXT NOT NULL, seen INTEGER NOT NULL, revoked INTEGER,
 PRIMARY KEY(account,id)
) STRICT;
CREATE TABLE IF NOT EXISTS sessions(
 family TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
 device TEXT, accessHash TEXT UNIQUE NOT NULL, accessEnd INTEGER NOT NULL,
 refreshHash TEXT UNIQUE NOT NULL, expires INTEGER NOT NULL, fresh INTEGER NOT NULL, revoked INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS account_sessions ON sessions(account);
CREATE TABLE IF NOT EXISTS consumed(
 hash TEXT PRIMARY KEY, family TEXT NOT NULL REFERENCES sessions(family) ON DELETE CASCADE, at INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS linking(
 codeHash TEXT PRIMARY KEY, attempt TEXT UNIQUE NOT NULL, serverId TEXT NOT NULL,
 name TEXT NOT NULL, platform TEXT NOT NULL, publicKey TEXT NOT NULL, secretHash TEXT NOT NULL,
 expires INTEGER NOT NULL, account TEXT REFERENCES accounts(id) ON DELETE CASCADE,
 client TEXT, ticket TEXT
) STRICT;
-- Google sign-in, approval and admin (MC-509). Accounts made before it have no row here and count as active.
CREATE TABLE IF NOT EXISTS members(
 account TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, sub TEXT UNIQUE, email TEXT, name TEXT,
 status TEXT NOT NULL CHECK(status IN ('active','pending','blocked')), created INTEGER, seen INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS audit(
 account TEXT REFERENCES accounts(id) ON DELETE CASCADE, event TEXT NOT NULL, at INTEGER NOT NULL
) STRICT;
-- MC-512: only new tables and indexes, so the build before it still starts on this database (rollback).
-- Refused requests (401, 429) are counted in memory and written as one row per event and minute.
CREATE TABLE IF NOT EXISTS refusals(event TEXT NOT NULL, at INTEGER NOT NULL, n INTEGER NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS refusals_at ON refusals(at);
-- The Google account (sub) each admin email signed in with first; only that account is admin for the email.
CREATE TABLE IF NOT EXISTS admins(email TEXT PRIMARY KEY, sub TEXT NOT NULL, at INTEGER NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS audit_event ON audit(event, at);
CREATE INDEX IF NOT EXISTS audit_account ON audit(account);
CREATE INDEX IF NOT EXISTS consumed_family ON consumed(family);
CREATE INDEX IF NOT EXISTS linking_account ON linking(account);
