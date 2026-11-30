DROP TABLE mfa_recovery_codes;
DROP TABLE mfa_tickets;
ALTER TABLE user_mfa DROP COLUMN last_step;
ALTER TABLE sessions DROP COLUMN mfa_verified;
