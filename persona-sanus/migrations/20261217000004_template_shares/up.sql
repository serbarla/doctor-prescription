CREATE TABLE template_shares (
  id TEXT PRIMARY KEY NOT NULL,
  clinic_id TEXT NOT NULL REFERENCES clinics(id),
  version_id TEXT NOT NULL REFERENCES template_versions(id),
  author_id TEXT NOT NULL REFERENCES profiles(id),
  status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected', 'withdrawn', 'revoked')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE (clinic_id, version_id)
);

CREATE INDEX template_shares_review ON template_shares(clinic_id, status);
