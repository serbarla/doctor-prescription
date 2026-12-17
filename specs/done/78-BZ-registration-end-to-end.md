# Spec 78-BZ — Registration end-to-end verification

- Source: specs 71-BS through 77-BY; `persona-sanus/src/prescription_authorization_tests.rs`; `.blocks/persona-probe.py`; `.blocks/pdf-probe.py`; amended architecture and database migration contracts.
- Depends on: 77-BY.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: this spec and its completed archive path, `persona-sanus/tests/registration_end_to_end.rs`, `.blocks/persona-probe.py`, `.blocks/pdf-probe.py`, `.blocks/persona-smoke.py`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server --test registration_end_to_end`
- Desktop-verify: yes
- User-interface verification: `required` — perform the combined synthetic workflow in browser and desktop, including offline handoff, and capture sanitized state and authorization results; screenshots must contain no real PHI, passwords, MFA secrets, recovery codes or session tokens.
- Result carried forward: integrated registration, consent, multi-practice, MFA, sharing, migration and offline isolation are evidenced without expanding application ownership.

## 1. Objectives and scope

- [x] 1. Add the focused `registration_end_to_end` integration test using isolated disposable server/database instances and synthetic identities. Register patient, solo doctor and clinic; exercise password-only login, opt-in MFA enrollment and challenge, one-use recovery and fresh password login. Invite the existing doctor, prove pending grants no access, accept and switch between solo practice and clinic. Verify forged and cross-tenant selections fail.
- [x] 2. With a synthetic clinic patient record, request a patient link after simulated out-of-band operator attestation, verify no pre-consent access, accept, and check issued prescription list/detail/PDF against drafts, wrong patient, two clinics and revoked access. Submit a published template version, prove it is unavailable before approval, approve and use it, publish another version, revoke sharing and prove new use denied while an issued prescription remains pinned.
- [x] 3. Migrate a populated pre-change database through all applicable migrations, verifying preservation of existing patient/doctor/clinic IDs, ownership, enrolled factors, sessions safely selectable by unique membership, assets, historical prescriptions, offline drafts and original-practice outbox attribution. Exercise online switching and disconnected queued-work handoff: no cross-practice replay and original work appears when returning. Use existing integration helpers or probes, modifying only owned tests and probes; do not add application hooks.
- [x] 4. Record browser and desktop evidence for the integrated flows and relevant empty/error/offline states using only synthetic data. If application changes are required or an end-to-end behavior fails, record a divergence and ask the user for scope approval rather than editing application files.

### Out of scope / no-go

- No application source, schema, migration, context or dependency edits; no real PHI, real identity proofing, production credentials or secret-bearing evidence. Existing behavior defects outside ownership require a user decision.

## 2. Problem and decision

- Problem: individually passing boundaries can still fail in their combined migration, authentication and cross-tenant workflows.
- Decision: use one isolated end-to-end test target plus browser and desktop observations; keep this slice test/probe-only.
- Open questions: None. The user is scope-change approver.

## 3. Acceptance and verification

- [x] Gate runs all three registrations, MFA off/on/recovery, pending and accepted invitations and multi-clinic switching; forged and cross-tenant access fails.
- [x] Gate exercises consent and scoped issued-prescription/PDF access, drafts and revocations; template submit, approval, exact version, later-version denial, revocation and preserved issued output all have observable assertions.
- [x] Gate migrates populated pre-change data and verifies preservation plus safe offline work handoff and original-practice provenance; no records silently migrate between clinics.
- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server --test registration_end_to_end` exits 0 and executes the named integration test.
- [x] User-interface verification: execute the synthetic browser and desktop workflow in the header; record sanitized evidence and no secrets or real PHI.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read targeted ranges of anchors and relevant amended context. Worker input including system instructions, tools and output reserve must not exceed 300k tokens; target an estimated 200k or less, using a runtime counter where available and never claiming unmeasured precision. If estimated above 200k, request the user's approval for a sequential split before execution without reducing scope. Do not copy whole PRDs, code files or earlier specs into worker prompts. For any divergence record current state, evidence, attempts, impact, blocker, owner and needed user decision; leave affected criteria unchecked. Incomplete dependencies block work; archive only after verification.

### Verification evidence

- Server gate: 2 passed. The test ran the real server binary against disposable SQLite databases. It covered registration, optional MFA and one-use recovery; invitation and practice authorization; consent, issued detail and PDF boundaries; exact-version template sharing; and populated migration with original-practice replay after a server restart. The migrated session with one eligible membership retained its selection. The session without a membership remained unselected, and the unverified session did not authorize access.
- Native gate: `cd persona-sanus && cargo test --no-default-features --features desktop prescription_cache_authorization_tests` passed 17 tests. This included running the desktop cache migration on a populated legacy cache, preserving drafts and assets, attributing recoverable outbox rows to their original practice, and retaining ambiguous rows without replay.
- Browser: registered a synthetic patient, solo doctor, and clinic. The portal started empty. The doctor enabled optional MFA, completed a fresh sign-in challenge, then recovered access and signed in with the password. The clinic invited the doctor; the doctor remained in the solo practice before acceptance, accepted the invitation, and selected the clinic on a fresh login. The clinic administrator approved and revoked a seeded template share. The patient consented to a seeded record, viewed the issued prescription, downloaded its PDF, then revoked consent. The old detail showed `Esta receta no está disponible para tu cuenta.` The portal reported `Sin conexión. Conéctate al servidor para acceder al portal.` when the synthetic server stopped.
- Browser switching on the rebuilt fullstack bundle: entered the clinic with Enter, saw its synthetic patient, then returned to the solo practice with a mouse click. The patient disappeared from the list, which showed `Sin pacientes`. A same-session `/api/me` read confirmed the new selection. Captured the switched practice and empty list with synthetic data only.
- macOS: registered a synthetic patient, solo doctor, and clinic. Observed the empty portal, enrolled optional MFA, completed a fresh challenge, and used recovery followed by a password-only sign-in. The clinic sent an invitation; the doctor still saw the solo practice while it was pending, accepted it, and switched into the clinic. The doctor’s template list excluded the pending share, showed only version 1 after approval, and removed it after revocation. The patient saw an empty prescription list while consent was pending, accepted the link, opened the issued detail, saved the PDF (`%PDF-`), and revoked the link.
- macOS offline handoff: stopped the isolated server, saved a draft edit, and observed `Sin conexión`, `1 pendiente`, and `Conéctate a internet para cambiar de consultorio.` After reconnecting, the solo practice showed no recent prescriptions; a direct solo-practice read returned 404 and the owning clinic still saw revision 0. Returning to the clinic restored the draft and replayed the edit at revision 1. Captured sanitized browser denial and native queued/offline states; no capture included credentials, session tokens, or real patient data.

### Divergences

- **Resolved — browser verification artifacts.** The pre-existing debug bundle nested the practice-choice button in the login link after hydration. Activation navigated to `/login` without changing the active practice. The user approved fixing the verification blocker. Rebuilding both web artifacts together with `cd persona-sanus && dx build --fullstack --platform web` and restarting the isolated server removed the misnesting. First selection and switching from an active practice both passed on the rebuilt bundle. No application code changed.
- **Resolved — native background text entry.** The user approved foreground input in the isolated synthetic app. After focusing the fields with native input, registration, MFA, and sign-in passed.
