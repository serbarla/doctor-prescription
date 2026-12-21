CREATE TABLE platform_admins (
    id TEXT PRIMARY KEY NOT NULL,
    slot INTEGER NOT NULL DEFAULT 1 UNIQUE CHECK (slot = 1),
    email TEXT NOT NULL COLLATE NOCASE,
    password_hash TEXT NOT NULL,
    totp_secret TEXT NOT NULL,
    last_step INTEGER NOT NULL,
    locked INTEGER NOT NULL CHECK (locked IN (0, 1))
);

CREATE TABLE platform_codes (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    token_hash TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('setup', 'recovery')),
    expires_at INTEGER NOT NULL
);

CREATE TABLE platform_enrollments (
    token_hash TEXT PRIMARY KEY NOT NULL,
    code_hash TEXT NOT NULL REFERENCES platform_codes(token_hash) ON DELETE CASCADE,
    secret TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);

CREATE TABLE platform_challenges (
    token_hash TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL REFERENCES platform_admins(id),
    expires_at INTEGER NOT NULL
);

CREATE TABLE platform_sessions (
    token_hash TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL REFERENCES platform_admins(id),
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL
);

CREATE TABLE platform_audit (
    id TEXT PRIMARY KEY NOT NULL,
    actor_id TEXT REFERENCES platform_admins(id),
    action TEXT NOT NULL CHECK (action IN (
        'setup_activated', 'setup_completed', 'login_succeeded',
        'recovery_activated', 'recovery_completed'
    )),
    at TEXT NOT NULL,
    CHECK ((action = 'setup_activated') = (actor_id IS NULL))
);

CREATE TRIGGER platform_audit_no_replace BEFORE INSERT ON platform_audit
WHEN EXISTS (SELECT 1 FROM platform_audit WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'platform audit is append-only');
END;

CREATE TRIGGER platform_audit_no_update BEFORE UPDATE ON platform_audit
BEGIN
    SELECT RAISE(ABORT, 'platform audit is append-only');
END;

CREATE TRIGGER platform_audit_no_delete BEFORE DELETE ON platform_audit
BEGIN
    SELECT RAISE(ABORT, 'platform audit is append-only');
END;
