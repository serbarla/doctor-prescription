# Spec 61-BI — Authenticator compatibility

- Source: https://github.com/serbarla/doctor-prescription/issues/24.
- Depends on: completed 46-AT mandatory MFA enrollment.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/61-BI-authenticator-compatibility.md`, `persona-sanus/Cargo.toml`, `persona-sanus/Cargo.lock`, `persona-sanus/src/auth_server.rs`, `persona-sanus/src/mfa_enforcement_tests.rs`, `.blocks/persona-probe.py`, `.blocks/pdf-probe.py`, `.blocks/asset-probe.py`, `context/architecture.md`.
- Gate: `cd persona-sanus && cargo test --no-default-features --features server mfa_enforcement_tests`.
- Desktop-verify: yes
- User-interface verification: required — use Orca computer use with a disposable account and Google Authenticator to enroll and sign in; do not capture secrets or recovery codes.
- Result carried forward: manual Google Authenticator codes work while existing SHA-256 factors remain usable.

## 1. Objectives and scope

- [x] 1. Issue SHA-1 TOTP enrollment URIs and accept manual Google Authenticator codes without invalidating existing SHA-256 factors. Preserve replay prevention and rate limiting.
- [x] 2. Verify independent TOTP vectors, enrollment, login, invalid codes, replay and existing SHA-256 compatibility; update existing probes.

### Out of scope / no-go

- Do not reset factors, revoke accounts, bypass MFA, expose secrets, or change authorization.
- Do not modify unrelated screens or data.

## 2. Problem and decision

- Problem: enrollment displays a secret for manual entry, but the server uses SHA-256 and Google Authenticator manual entry defaults to SHA-1.
- Decision: issue standard SHA-1 for new enrollment and accept both SHA-1 and legacy SHA-256 codes for existing secrets. This doubles the set of valid guesses; existing rate limits and shared step replay protection remain in force.
- Open questions: None.

## 3. Acceptance and verification

- [x] Independent RFC 6238 SHA-1 and SHA-256 vectors pass, including six-digit output and both algorithms.
- [x] Enrollment and challenge accept SHA-1, legacy SHA-256 remains accepted, and bad and replayed codes fail — gate.
- [x] Gate passes: 12 tests passed.
- [x] User-interface verification: confirmed by the user.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

The project owner decides scope changes. Record evidence and blockers below; leave unverified criteria unchecked.

### Divergences

1. Google Authenticator UI verification was initially unavailable to Orca computer use. The user subsequently confirmed verification.
