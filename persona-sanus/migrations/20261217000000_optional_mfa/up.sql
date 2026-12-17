DELETE FROM mfa_tickets WHERE purpose = 'enroll';

ALTER TABLE mfa_tickets ADD COLUMN session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE;
ALTER TABLE mfa_tickets ADD COLUMN setup_secret TEXT CHECK (
  (purpose = 'challenge' AND session_id IS NULL AND setup_secret IS NULL) OR
  (purpose = 'enroll' AND session_id IS NOT NULL AND setup_secret IS NOT NULL)
);
CREATE INDEX idx_mfa_tickets_session ON mfa_tickets (session_id);

DELETE FROM sessions
WHERE mfa_pending <> 0
   OR mfa_verified <> (EXISTS (
     SELECT 1 FROM user_mfa WHERE user_mfa.user_id = sessions.user_id AND enabled = 1
   ))
   OR (mfa_verified = 0 AND EXISTS (
     SELECT 1 FROM profiles p
     JOIN clinic_members m ON m.profile_id = p.id
     WHERE p.auth_user_id = sessions.user_id AND p.status = 'active'
       AND m.clinic_id = sessions.active_clinic_id AND m.status = 'active'
       AND m.role IN ('administrator', 'doctor')
   ) AND NOT EXISTS (
     SELECT 1 FROM users WHERE users.id = sessions.user_id
       AND users.id = '019ad8f0-0000-7000-8000-000000000001' AND email = 'admin@admin.com' COLLATE BINARY
   ));
