ALTER TABLE sessions ADD COLUMN mfa_verified INTEGER NOT NULL DEFAULT 0;

DELETE FROM sessions WHERE user_id IN (
  SELECT profiles.auth_user_id
  FROM profiles
  JOIN clinic_members ON clinic_members.profile_id = profiles.id
  WHERE clinic_members.role IN ('doctor', 'administrator')
);

CREATE TABLE mfa_tickets (
  id         TEXT NOT NULL PRIMARY KEY,
  token_hash TEXT NOT NULL UNIQUE,
  user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  purpose    TEXT NOT NULL CHECK (purpose IN ('challenge', 'enroll')),
  expires_at TEXT NOT NULL,
  created_at TEXT NOT NULL
);

CREATE INDEX idx_mfa_tickets_user ON mfa_tickets (user_id);
CREATE INDEX idx_mfa_tickets_expiry ON mfa_tickets (expires_at);

CREATE TABLE mfa_recovery_codes (
  id         TEXT NOT NULL PRIMARY KEY,
  user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  code_hash  TEXT NOT NULL,
  created_at TEXT NOT NULL,
  used_at    TEXT
);

CREATE INDEX idx_mfa_recovery_codes_user ON mfa_recovery_codes (user_id);

ALTER TABLE user_mfa ADD COLUMN last_step INTEGER NOT NULL DEFAULT 0;
