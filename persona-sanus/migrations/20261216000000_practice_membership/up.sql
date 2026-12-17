DROP INDEX uq_clinic_members_profile;
ALTER TABLE clinic_members ADD COLUMN status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled'));
CREATE INDEX idx_clinic_members_profile ON clinic_members(profile_id, status);
ALTER TABLE sessions ADD COLUMN active_clinic_id TEXT REFERENCES clinics(id) ON DELETE SET NULL;

CREATE VIEW single_active_practice AS
SELECT p.auth_user_id, MIN(m.clinic_id) AS clinic_id
FROM profiles p
JOIN clinic_members m ON m.profile_id = p.id
JOIN clinics c ON c.id = m.clinic_id
WHERE p.status = 'active' AND m.status = 'active'
GROUP BY p.auth_user_id HAVING COUNT(*) = 1;

UPDATE sessions SET active_clinic_id = (
  SELECT clinic_id FROM single_active_practice WHERE auth_user_id = sessions.user_id
);

CREATE TRIGGER sessions_select_single_practice
AFTER INSERT ON sessions WHEN NEW.active_clinic_id IS NULL
BEGIN
  UPDATE sessions SET active_clinic_id = (
    SELECT clinic_id FROM single_active_practice WHERE auth_user_id = NEW.user_id
  ) WHERE id = NEW.id;
END;

CREATE TRIGGER clinic_members_clear_prior_selection
AFTER INSERT ON clinic_members
BEGIN
  UPDATE sessions SET active_clinic_id = NULL
  WHERE active_clinic_id = NEW.clinic_id AND user_id = (SELECT auth_user_id FROM profiles WHERE id = NEW.profile_id);
END;

CREATE TRIGGER clinic_members_clear_deleted_selection
BEFORE DELETE ON clinic_members
BEGIN
  UPDATE sessions SET active_clinic_id = NULL
  WHERE active_clinic_id = OLD.clinic_id AND user_id = (SELECT auth_user_id FROM profiles WHERE id = OLD.profile_id);
END;

CREATE TRIGGER clinic_members_clear_changed_selection
AFTER UPDATE OF status, clinic_id, profile_id ON clinic_members
WHEN NEW.status <> OLD.status OR NEW.clinic_id <> OLD.clinic_id OR NEW.profile_id <> OLD.profile_id
BEGIN
  UPDATE sessions SET active_clinic_id = NULL
  WHERE active_clinic_id = OLD.clinic_id AND user_id = (SELECT auth_user_id FROM profiles WHERE id = OLD.profile_id);
END;

CREATE TRIGGER profiles_clear_disabled_selection
AFTER UPDATE OF status, auth_user_id ON profiles
WHEN NEW.status <> OLD.status OR NEW.auth_user_id <> OLD.auth_user_id
BEGIN
  UPDATE sessions SET active_clinic_id = NULL WHERE user_id = OLD.auth_user_id;
END;

CREATE TRIGGER profiles_clear_deleted_selection
BEFORE DELETE ON profiles
BEGIN
  UPDATE sessions SET active_clinic_id = NULL WHERE user_id = OLD.auth_user_id;
END;
