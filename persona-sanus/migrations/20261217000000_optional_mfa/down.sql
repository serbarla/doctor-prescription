DELETE FROM mfa_tickets WHERE purpose = 'enroll';
DROP INDEX idx_mfa_tickets_session;
ALTER TABLE mfa_tickets DROP COLUMN setup_secret;
ALTER TABLE mfa_tickets DROP COLUMN session_id;
