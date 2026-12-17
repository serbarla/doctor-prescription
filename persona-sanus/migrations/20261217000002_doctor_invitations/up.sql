CREATE TABLE doctor_invitations (
  id TEXT PRIMARY KEY NOT NULL,
  clinic_id TEXT NOT NULL REFERENCES clinics(id) ON DELETE CASCADE,
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  status TEXT NOT NULL CHECK (status IN ('pending', 'accepted', 'declined', 'cancelled', 'expired', 'revoked')),
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL
);
CREATE UNIQUE INDEX doctor_invitations_pending_clinic_profile
  ON doctor_invitations(clinic_id, profile_id) WHERE status = 'pending';
CREATE INDEX doctor_invitations_pending_profile
  ON doctor_invitations(profile_id, expires_at) WHERE status = 'pending';

CREATE TRIGGER doctor_invitations_revoke_on_member_removal AFTER DELETE ON clinic_members
BEGIN
  UPDATE doctor_invitations SET status = 'revoked'
  WHERE clinic_id = OLD.clinic_id AND profile_id = OLD.profile_id AND status IN ('pending', 'accepted');
END;

CREATE TRIGGER doctor_invitations_revoke_on_profile_disable AFTER UPDATE OF status ON profiles
WHEN OLD.status = 'active' AND NEW.status <> 'active'
BEGIN
  UPDATE doctor_invitations SET status = 'revoked'
  WHERE profile_id = NEW.id AND status = 'pending';
END;

CREATE TRIGGER doctor_invitations_revoke_on_doctor_removal AFTER DELETE ON doctors
BEGIN
  UPDATE doctor_invitations SET status = 'revoked'
  WHERE profile_id = OLD.profile_id AND status = 'pending';
END;
