CREATE UNIQUE INDEX patient_portal_record_clinic ON patients(id, clinic_id);

CREATE TABLE patient_portal_links (
  id TEXT PRIMARY KEY NOT NULL,
  patient_id TEXT NOT NULL,
  clinic_id TEXT NOT NULL,
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  created_by TEXT REFERENCES profiles(id) ON DELETE SET NULL,
  status TEXT NOT NULL CHECK (status IN ('pending', 'accepted', 'rejected', 'expired', 'revoked')),
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  decided_at TEXT,
  FOREIGN KEY (patient_id, clinic_id) REFERENCES patients(id, clinic_id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX patient_portal_links_open
  ON patient_portal_links(patient_id, profile_id) WHERE status IN ('pending', 'accepted');
CREATE INDEX patient_portal_links_account ON patient_portal_links(profile_id, status);
CREATE INDEX patient_portal_links_record ON patient_portal_links(patient_id, clinic_id, status);

CREATE TRIGGER patient_portal_links_disable_profile AFTER UPDATE OF status, account_kind ON profiles
WHEN NEW.status <> 'active' OR NEW.account_kind IS NOT 'patient'
BEGIN
  UPDATE patient_portal_links SET status = 'revoked', decided_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
  WHERE profile_id = NEW.id AND status IN ('pending', 'accepted');
END;

CREATE TRIGGER patient_portal_links_delete_record AFTER UPDATE OF deleted_at ON patients
WHEN NEW.deleted_at IS NOT NULL
BEGIN
  UPDATE patient_portal_links SET status = 'revoked', decided_at = NEW.deleted_at
  WHERE patient_id = NEW.id AND clinic_id = NEW.clinic_id AND status IN ('pending', 'accepted');
END;
