ALTER TABLE profiles ADD COLUMN account_kind TEXT CHECK (account_kind IN ('patient', 'solo_doctor', 'clinic'));
ALTER TABLE profiles ADD COLUMN national_id TEXT;
ALTER TABLE profiles ADD COLUMN birth_date TEXT;
ALTER TABLE profiles ADD COLUMN phone TEXT;
ALTER TABLE profiles ADD COLUMN identity_status TEXT CHECK (identity_status = 'unverified');
ALTER TABLE clinics ADD COLUMN legal_identifier TEXT;
ALTER TABLE clinics ADD COLUMN identifier_status TEXT CHECK (identifier_status = 'unverified');
ALTER TABLE doctors ADD COLUMN license_status TEXT CHECK (license_status = 'unverified');
ALTER TABLE doctors ADD COLUMN identity_status TEXT CHECK (identity_status = 'unverified');
UPDATE doctors SET license_status = 'unverified' WHERE license_no IS NOT NULL;
UPDATE doctors SET identity_status = 'unverified' WHERE national_id IS NOT NULL;
ALTER TABLE clinic_members ADD COLUMN solo_owner BOOLEAN NOT NULL DEFAULT 0
  CHECK (solo_owner IN (0, 1) AND (solo_owner = 0 OR role = 'doctor'));

CREATE TRIGGER clinic_members_reject_patient_insert
BEFORE INSERT ON clinic_members
WHEN EXISTS (SELECT 1 FROM profiles WHERE id = NEW.profile_id AND account_kind = 'patient')
BEGIN
  SELECT RAISE(ABORT, 'patient accounts cannot hold staff memberships');
END;

CREATE TRIGGER clinic_members_reject_patient_update
BEFORE UPDATE OF profile_id ON clinic_members
WHEN EXISTS (SELECT 1 FROM profiles WHERE id = NEW.profile_id AND account_kind = 'patient')
BEGIN
  SELECT RAISE(ABORT, 'patient accounts cannot hold staff memberships');
END;

CREATE TRIGGER profiles_reject_patient_with_membership
BEFORE UPDATE OF account_kind ON profiles
WHEN NEW.account_kind = 'patient' AND EXISTS (SELECT 1 FROM clinic_members WHERE profile_id = NEW.id)
BEGIN
  SELECT RAISE(ABORT, 'patient accounts cannot hold staff memberships');
END;
