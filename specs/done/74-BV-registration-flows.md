# Spec 74-BV — Patient, solo-doctor and clinic registration

- Source: `persona-sanus/src/auth_server.rs` `sign_up`; `persona-sanus/src/service.rs` `register_user`; `context/database-design.md` profiles, clinics, doctors and patients; spec 73-BU and amended registration context.
- Depends on: 73-BU.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/74-BV-registration-flows.md`, `persona-sanus/src/*.rs`, `persona-sanus/src/ui/*.rs`, `persona-sanus/src/desktop_pdf/mod.rs` (test fixture only), `persona-sanus/migrations/*`, `persona-sanus/assets/main.css`, `.blocks/persona-probe.py`, `.blocks/persona-smoke.py`, `.blocks/pdf-probe.py`, `.blocks/asset-probe.py`, `.blocks/persona-docker-verify.py`, `.blocks/prefill-probe.py`, `.blocks/reconnect-probe.py`, `persona-sanus/README.md`, `context/architecture.md`, `context/sitemap.md`, `context/screens/AuthPage.md`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server registration_flow_tests`
- Desktop-verify: yes
- User-interface verification: `required` — register three disposable synthetic accounts in browser and desktop, inspect their intended landing pages and optional MFA prompt, exercise invalid and duplicate fields and legacy onboarding; retain no real PHI, passwords or secrets in evidence.
- Result carried forward: all three registration paths atomically create the correct account and practice identity without implicit patient linking.

## 1. Objectives and scope

- [x] 1. Replace bootstrap-dependent signup with the following JSON contract on `POST /api/auth/sign-up`; all fields are strings. Patient: `{"kind":"patient","name":"...","email":"...","password":"...","cedula":"...","birth_date":"YYYY-MM-DD","phone":"..."}`. Solo doctor: `{"kind":"solo_doctor","name":"...","email":"...","password":"...","cedula":"...","medical_license_number":"...","specialty":"...","phone":"..."}`. Clinic: `{"kind":"clinic","name":"...","email":"...","password":"...","clinic_legal_name":"...","clinic_id":"...","address":"...","phone":"..."}`; common name/email/password are the administrator's. Trim non-password inputs, normalize email by the existing rule, validate all values server-side using existing email/password/date conventions; never trim passwords. Use strict calendar dates and actionable field errors.
- [x] 2. Success is HTTP 201 JSON `{"user":{"id":"<opaque-id>","name":"...","email":"..."},"kind":"patient|solo_doctor|clinic","mfa_enrollment_optional":true}` and the normal secure password-only session cookie; never include a password, token or verification claim in JSON. Invalid/missing fields or unknown kind return HTTP 400 `{"error":{"code":"validation_error","fields":{"<field>":"<actionable es-EC message>"}}}`; existing normalized email returns HTTP 409 `{"error":{"code":"email_in_use","message":"Este correo ya está registrado."}}`; rate limiting remains HTTP 429 with existing protections. Internal failures leave no partial account or practice. Update web, desktop, API consumers, fixtures, probes and existing assertions together.
- [x] 3. Create transactionally: patient account/profile without clinic membership; solo-doctor account/profile, private practice clinic, doctor identity and membership with an explicit solo owner permission administering that practice; clinic account/profile, clinic and administrator membership. An administrator who is not a doctor cannot prescribe. Preserve existing doctor IDs and installations; legacy unaffiliated accounts can sign in and complete onboarding without re-registering. Enforce duplicate email atomically under concurrency and roll back all created resources on failure.
- [x] 4. Add nullable cédula, license and clinic identifier storage where needed with truthful `unverified` status. No external calls, fake verification, badges, clinical-access block, or implicit link of patient accounts to records by email/cédula. Present optional MFA after success, not forced setup. Add isolated `registration_flow_tests` for each path, permissions, validation, errors, rollback, concurrency and legacy onboarding.

### Out of scope / no-go

- No real or simulated license, identity or clinic-ID verification; no automatic patient-record association. Do not grant every clinic administrator doctor rights.

## 2. Problem and decision

- Problem: signup bootstraps an administrator instead of expressing the registrant's intent, and lacks safe patient and solo identities.
- Decision: explicit discriminated payloads and one atomic account/resource transaction; unverified identifiers are data, not proof.
- Patient registration lands at the patient-only `/portal`, with optional MFA and no clinical records. Spec 76-BX owns consent, links and prescription views.
- Open questions: None. The user approves scope changes.

## 3. Acceptance and verification

- [x] Gate verifies all three exact request/response contracts, patient has no membership, solo owner can administer and prescribe, ordinary clinic admin cannot prescribe, and successful accounts receive password-only sessions.
- [x] Gate verifies missing/whitespace/invalid date and credentials, duplicate normalized email, concurrent duplicates and injected transaction failure produce the specified errors and no partial resources; legacy accounts retain IDs and can onboard.
- [x] Gate proves identifiers stay unverified without blocking work, and a matching cédula/email never links a patient record.
- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server registration_flow_tests` exits 0 with tests executed.
- [x] User-interface verification: complete header workflows in browser and desktop with synthetic identities and sanitized evidence.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read targeted ranges of source anchors and amended context. Worker input including system instructions, tools and output reserve has a 300k-token maximum; aim at an estimated 200k or less, using the runtime counter when available and never asserting unmeasured precision. Above 200k estimated, request the user's approval to split sequentially before execution without reducing scope. Do not copy whole PRDs, code files or earlier specs into prompts. Record divergence state, evidence, attempts, impact, blocker, owner and needed user decision; leave affected criteria unchecked. Incomplete dependencies block work. Archive only after verification.

### Verification evidence

- The registration gate passed all 7 tests. Focused regressions passed: MFA (14), practice membership (8), prescription authorization (30), desktop cache authorization (17), and desktop PDF (9). The signup limiter returned HTTP 429. Fullstack and native desktop builds passed.
- Browser and native macOS: all three registration modes displayed the optional MFA prompt. Skipping it sent the patient to `Portal del paciente` and the independent doctor and clinic administrator to `Panel`. Both clients showed field errors for invalid submissions and rejected a duplicate email before accepting a new one.
- Browser and native macOS: a synthetic unaffiliated account signed in, reached `Completa tu registro`, completed independent-doctor onboarding, and reached `Panel` without changing its user or profile identity.
- All seven migrated Python probes compiled. The `persona-probe` auth, roles, and prescription flows passed against the isolated server. Other probe flows were not run end to end. The supplemental `cargo fmt --check` reported formatting differences; it is not the registration gate.

### Divergences

- **Resolved: signup cutover ownership.** The scope approver added the prefill and reconnect probe callers, current auth documentation and the desktop PDF test fixture.
- **Resolved: patient landing scope.** The scope approver authorized a patient-only `/portal` landing and optional MFA entry point without record access; spec 76-BX retains consent, links and prescription views.
