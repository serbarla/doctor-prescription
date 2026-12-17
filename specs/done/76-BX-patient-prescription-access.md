# Spec 76-BX — Consented patient prescription access

- Source: `persona-sanus/src/prescription_authorization_tests.rs` direct read/PDF tests; `persona-sanus/src/pdf_server.rs`; `persona-sanus/src/service.rs` clinic scoping; amended `context/database-design.md` patients and prescriptions; spec 75-BW.
- Depends on: 75-BW.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/76-BX-patient-prescription-access.md`, `persona-sanus/src/*.rs`, `persona-sanus/src/ui/*.rs`, `persona-sanus/migrations/*`, `persona-sanus/assets/main.css`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server patient_prescription_access_tests && cargo test --no-default-features --features server prescription_authorization_tests`
- Desktop-verify: yes
- User-interface verification: `required` — synthetic clinic staff and patient in browser and desktop: request, accept, view linked issued prescription and PDF, reject/revoke another, inspect empty/pending/revoked and offline states; capture no real PHI or secrets.
- Result carried forward: patients have online-only read access to explicitly consented records' non-draft prescriptions and no staff privileges.

## 1. Objectives and scope

- [x] 1. An authorized doctor, nurse or secretary initiates linking from a specific existing patient record in the active clinic using exact normalized patient-account email, only after out-of-band identity verification. The operator attests that verification occurred; the application does not claim to perform it. Return the same generic response whether an enabled patient account exists or not and store no actionable request for absent, disabled or non-patient accounts. Never match on cédula, name or email to grant access automatically.
- [x] 2. Persist each request against the exact clinic patient record, clinic ID and existing patient profile ID; no transferable bearer token. One pending request per record/account expires seven days after creation; duplicate pending requests do not extend expiry. A patient sees only their own pending requests and explicitly accepts or rejects; acceptance transactionally rechecks state, account and record and creates one link. Repeat acceptance is idempotent; expired, rejected, revoked, wrong-account or forged requests grant nothing. Allow patient or authorized clinic staff to revoke a link immediately, and allow multiple independent links across clinics. Record non-PHI lifecycle and access audit events.
- [x] 3. Expose an online-only read-only patient portal: list, detail and PDF include only issued, voided or superseded prescriptions for records linked to the authenticated patient, filtered server-side before pagination and reauthorized on every direct request. Drafts, unrelated patients and clinics, staff APIs, sync and desktop caches are inaccessible. Use only opaque IDs in URLs, never names, cédulas or other PHI. Support clear empty, pending, revoked and offline states; patient revocation removes access immediately.
- [x] 4. Implement isolated `patient_prescription_access_tests` with real HTTP/PDF authorization and update existing `prescription_authorization_tests`; test unverified mismatches, account binding, two clinics, simultaneous acceptance, pagination, forged IDs, drafts, revoked links and direct access to staff/sync/cache routes.

### Out of scope / no-go

- No demographic auto-link, real identity-proofing service, offline patient cache, patient writes to clinical records or disclosure of account existence to staff.

## 2. Problem and decision

- Problem: demographic similarity is not proof of identity and cross-tenant prescription access risks exposing PHI.
- Decision: staff-initiated, account-bound request after external identity check plus patient acceptance; scope authorization to each linked record.
- Open questions: None. The user approves scope changes.

## 3. Acceptance and verification

- [x] Gate proves a patient sees only linked records' issued/voided/superseded prescriptions and their PDFs, never drafts; filtering precedes pagination and two clinics remain independently scoped.
- [x] Gate verifies mismatched identity, nonexistent account response parity, forged IDs, rejected/expired/pending requests, wrong patient, clinic/patient revocation and direct staff, sync or cache requests deny access and audit appropriately.
- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server patient_prescription_access_tests && cargo test --no-default-features --features server prescription_authorization_tests` exits 0 with tests executed.
- [x] User-interface verification: perform synthetic browser and desktop header workflow, including offline state, and record sanitized evidence.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read relevant source and context ranges only. Worker input including system instructions, tools and output reserve is capped at 300k tokens; target an estimated 200k or less, and measure only using an available runtime counter. Above 200k estimated request user approval for a sequential split before execution without reducing scope. Never copy whole PRDs, code files or previous specs into worker prompts. Record divergence state, evidence, attempts, impact, blocker, owner and user decision needed; leave affected criteria unchecked. Incomplete dependencies block work; archive only after verification.

### Verification evidence

- Server gates: `patient_prescription_access_tests` passed 4 tests and `prescription_authorization_tests` passed 31. The isolated HTTP tests parsed authorized PDFs and checked the diagnosis and prescription number for issued, voided and superseded records. The `portal_path_tests` filter passed 1 opaque-ID routing test.
- Desktop cache: `cargo test --no-default-features --features desktop prescription_cache_authorization_tests` passed 17 tests.
- Browser: Staff submitted from the exact patient record. The email alone did not enable submission, and an unknown email and an enabled patient email produced the same acknowledgment after attestation. The patient saw pending requests and an empty prescription list, rejected one request, accepted the other, opened the issued prescription and downloaded its PDF. Stopping the server cleared the detail and PDF control; restarting restored them. Patient revocation showed the revoked and empty states, and the old direct detail URL denied access.
- macOS: Staff requested access from two distinct records. The patient saw pending requests with no prescriptions, rejected one and accepted the other. The issued detail showed the expected synthetic medication. The native save dialog produced a valid one-page PDF with the synthetic prescription content. Disconnection cleared the detail and PDF control; reconnection reloaded them. Staff revoked the link from the browser, then the native portal displayed the revoked link and an empty prescription list.

### Divergences

- **Resolved: native window and input.** The WebView was initially blank in the background. A window reflow rendered the app; the user approved foreground input for the isolated sign-in and save dialog. The native workflow then completed.
