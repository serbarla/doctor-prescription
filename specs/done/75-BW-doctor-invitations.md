# Spec 75-BW — Account-bound doctor invitations

- Source: `persona-sanus/src/service.rs` membership authorization and `resolve_actor`; `persona-sanus/src/api_server.rs`; `context/database-design.md` clinic members; `context/screens/SettingsUsers.md`; spec 74-BV.
- Depends on: 74-BV.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/75-BW-doctor-invitations.md`, `persona-sanus/src/*.rs`, `persona-sanus/src/ui/*.rs`, `persona-sanus/migrations/*`, `persona-sanus/assets/main.css`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server doctor_invitation_tests`
- Desktop-verify: yes
- User-interface verification: `required` — using synthetic clinic admin and doctor accounts on browser and desktop, invite, inspect pending without membership, accept, switch practice, decline and cancel; capture sanitized role-specific evidence and keyboard/error states.
- Result carried forward: registered doctors can explicitly join additional clinics without exposing a profile directory or losing existing memberships.

## 1. Objectives and scope

- [x] 1. In `/settings/users`, an active clinic administrator submits exact normalized email. For an enabled existing doctor identity, persist one pending invitation per clinic and doctor, bound to those immutable IDs and expiring seven days after creation. No actionable invitation is created for absent, disabled or non-doctor accounts. Return the same generic success body and status for those cases and valid new invitations; no global directory, existence oracle for unauthorized callers, mail delivery or invite to an unregistered account. Duplicate pending requests are idempotent and do not extend expiry.
- [x] 2. Show pending invitations only to the authenticated bound doctor; accept or decline in the dashboard. Acceptance atomically revalidates doctor, clinic, membership, expiry and status, creates at most one membership, and is idempotent for the same accepted invitation. It grants nothing before acceptance and preserves solo and other memberships. Admin cancellation, expiry, decline, disabled identity, clinic removal or stale invitation never grants membership; cancellation and member removal obey active clinic authorization and last-administrator protections.
- [x] 3. Restrict staff lists and invitation management to the active clinic; reject forged IDs, cross-clinic actions, unauthorized/disabled users and replay of non-pending states. Record non-PHI audit events for create, accept, decline, cancel and removal, without account-existence disclosure. Add `doctor_invitation_tests` against isolated server/database fixtures, including concurrency and revocation.

### Out of scope / no-go

- No email service, bearer-link invitations, unregistered-doctor onboarding or cross-clinic staff directory. Do not infer patient record access.

## 2. Problem and decision

- Problem: doctors cannot join a clinic without losing their existing practice and staff discovery could expose account existence.
- Decision: exact-email lookup only for authorized administrators, non-enumerating responses and explicit profile-bound consent.
- Open questions: None. Scope changes require user approval.

## 3. Acceptance and verification

- [x] Gate demonstrates pending invitation grants no membership, accepted invitation adds exactly one while preserving prior clinics, and repeated or concurrent acceptance is idempotent.
- [x] Gate covers absent/non-doctor/disabled indistinguishable creation responses, duplicate and expired invite, decline, cancellation, removal/revocation, forged and cross-clinic requests, unauthorized callers and last-admin behavior; invalid invitations never add membership.
- [x] Gate checks audit events contain no PHI and staff lists are limited to active clinic.
- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server doctor_invitation_tests` exits 0 with tests executed.
- [x] User-interface verification: complete both role workflows in browser and desktop as in header and record sanitized evidence.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read only targeted source/context ranges. Worker input including system instructions, tools and output reserve is capped at 300k tokens; target an estimated 200k or less, measuring only with an available runtime counter. Above that estimate request user approval for a sequential split before execution, without reducing scope. Do not copy whole PRDs, code or previous specs into worker prompts. Record divergence state, evidence, attempts, impact, blocker, owner and user decision needed; leave affected criteria unchecked. Incomplete dependencies block work; archive only after verification.

### Verification evidence

- Server: all five invitation tests passed on isolated SQLite stores. Practice membership (8), registration (7), the optional MFA and draft migration regressions, and both staff role regressions passed.
- Browser administrator: Enter on malformed email retained field focus and showed native validation. Enter on a valid email showed `Solicitud recibida.` and a pending row; the invitee did not appear in `Personal`. Cancelling required inline confirmation and returned `Invitación cancelada.`
- Browser doctor: the dashboard displayed the intended clinic and doctor role while only the original practice was active. Accepting added the clinic to the practice selector. Switching activated the new clinic while retaining the original. A second doctor declined and stayed in their original practice. Attempting acceptance from a stale dashboard after administrator cancellation displayed `La invitación ya no está disponible.` and did not add the clinic.
- Native administrator: `cargo run --no-default-features --features desktop` launched the isolated client. Return on an invalid email showed `Enter an email address` and did not create a pending row. Return on a valid email showed `Solicitud recibida.` and a pending row without adding the invitee to `Personal`. Confirming cancellation showed `Invitación cancelada.` and removed the pending row.
- Native doctor: the pending dashboard showed the clinic, doctor role and expiry while the solo practice remained active. Accepting added the clinic to the selector; switching activated it and kept the solo practice selectable. A second doctor declined a fresh invitation, saw `Invitación rechazada.`, and kept only their solo practice.

### Divergences

- **Resolved: native interaction evidence.** Initial window inspection returned `screen_locked`. After the user unlocked the Mac, restarting the test client rendered the native UI. Both synthetic role workflows and native keyboard validation passed.
