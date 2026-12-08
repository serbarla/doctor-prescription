# Spec 78-BZ — Registration end-to-end verification

- Source: specs 71-BS through 77-BY; `persona-sanus/src/prescription_authorization_tests.rs`; `.blocks/persona-probe.py`; `.blocks/pdf-probe.py`; amended architecture and database migration contracts.
- Depends on: 77-BY.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/78-BZ-registration-end-to-end.md`, `persona-sanus/tests/registration_end_to_end.rs`, `.blocks/persona-probe.py`, `.blocks/pdf-probe.py`, `.blocks/persona-smoke.py`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server --test registration_end_to_end`
- Desktop-verify: yes
- User-interface verification: `required` — perform the combined synthetic workflow in browser and desktop, including offline handoff, and capture sanitized state and authorization results; screenshots must contain no real PHI, passwords, MFA secrets, recovery codes or session tokens.
- Result carried forward: integrated registration, consent, multi-practice, MFA, sharing, migration and offline isolation are evidenced without expanding application ownership.

## 1. Objectives and scope

- [ ] 1. Add the focused `registration_end_to_end` integration test using isolated disposable server/database instances and synthetic identities. Register patient, solo doctor and clinic; exercise password-only login, opt-in MFA enrollment and challenge, one-use recovery and fresh password login. Invite the existing doctor, prove pending grants no access, accept and switch between solo practice and clinic. Verify forged and cross-tenant selections fail.
- [ ] 2. With a synthetic clinic patient record, request a patient link after simulated out-of-band operator attestation, verify no pre-consent access, accept, and check issued prescription list/detail/PDF against drafts, wrong patient, two clinics and revoked access. Submit a published template version, prove it is unavailable before approval, approve and use it, publish another version, revoke sharing and prove new use denied while an issued prescription remains pinned.
- [ ] 3. Migrate a populated pre-change database through all applicable migrations, verifying preservation of existing patient/doctor/clinic IDs, ownership, enrolled factors, sessions safely selectable by unique membership, assets, historical prescriptions, offline drafts and original-practice outbox attribution. Exercise online switching and disconnected queued-work handoff: no cross-practice replay and original work appears when returning. Use existing integration helpers or probes, modifying only owned tests and probes; do not add application hooks.
- [ ] 4. Record browser and desktop evidence for the integrated flows and relevant empty/error/offline states using only synthetic data. If application changes are required or an end-to-end behavior fails, record a divergence and ask the user for scope approval rather than editing application files.

### Out of scope / no-go

- No application source, schema, migration, context or dependency edits; no real PHI, real identity proofing, production credentials or secret-bearing evidence. Existing behavior defects outside ownership require a user decision.

## 2. Problem and decision

- Problem: individually passing boundaries can still fail in their combined migration, authentication and cross-tenant workflows.
- Decision: use one isolated end-to-end test target plus browser and desktop observations; keep this slice test/probe-only.
- Open questions: None. The user is scope-change approver.

## 3. Acceptance and verification

- [ ] Gate runs all three registrations, MFA off/on/recovery, pending and accepted invitations and multi-clinic switching; forged and cross-tenant access fails.
- [ ] Gate exercises consent and scoped issued-prescription/PDF access, drafts and revocations; template submit, approval, exact version, later-version denial, revocation and preserved issued output all have observable assertions.
- [ ] Gate migrates populated pre-change data and verifies preservation plus safe offline work handoff and original-practice provenance; no records silently migrate between clinics.
- [ ] Gate: `cd persona-sanus && cargo test --no-default-features --features server --test registration_end_to_end` exits 0 and executes the named integration test.
- [ ] User-interface verification: execute the synthetic browser and desktop workflow in the header; record sanitized evidence and no secrets or real PHI.
- [ ] Every objective in section 1 is checked.

## 4. Execution and divergences

Read targeted ranges of anchors and relevant amended context. Worker input including system instructions, tools and output reserve must not exceed 300k tokens; target an estimated 200k or less, using a runtime counter where available and never claiming unmeasured precision. If estimated above 200k, request the user's approval for a sequential split before execution without reducing scope. Do not copy whole PRDs, code files or earlier specs into worker prompts. For any divergence record current state, evidence, attempts, impact, blocker, owner and needed user decision; leave affected criteria unchecked. Incomplete dependencies block work; archive only after verification.

### Divergences

None.
