# Spec 72-BT — Practice membership and selection

- Source: `persona-sanus/src/service.rs` `resolve_actor`; `persona-sanus/src/db.rs` `immediate_transaction`; `context/database-design.md` clinic membership and sessions; `persona-sanus/src/prescription_authorization_tests.rs`; spec 71-BS.
- Depends on: 71-BS, 65-BM.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/72-BT-practice-membership.md`, `persona-sanus/src/*.rs`, `persona-sanus/src/ui/*.rs`, `persona-sanus/migrations/*`, `persona-sanus/assets/main.css`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server practice_membership_tests && cargo test --no-default-features --features desktop prescription_cache_authorization_tests`
- Desktop-verify: yes
- User-interface verification: `required` — with synthetic users and two practices, select and switch online in browser and desktop, disconnect with queued work, reconnect and return; record practice labels, denied offline switch and restored original work without PHI or credentials.
- Result carried forward: each session has a validated active membership and offline work remains bound to its original practice.

## 1. Objectives and scope

- [ ] 1. Add a non-destructive append-only Diesel migration removing only profile-only unique membership while retaining `(clinic_id, profile_id)` uniqueness and last-administrator protections. Persist active membership per session; backfill existing sessions only to their unique pre-migration membership. Preserve IDs, historic clinic ownership, sessions where safely backfilled, factors, assets, offline drafts and outbox provenance. Ambiguous, missing, disabled or deleted memberships require explicit selection or reauthentication, never arbitrary selection.
- [ ] 2. Use `service::resolve_actor`, `db::immediate_transaction` and existing clinic scoping to validate the selected active membership on every request; supply an explicit online switch that atomically confirms ownership and active status. Reject forged, stale, disabled and deleted selections; do not let a switch confer another clinic's rights. Update all callers and assertions, including API, PDF, sync, desktop cache and session paths.
- [ ] 3. Keep each cached record and unacknowledged outbox operation associated with its original clinic, including legacy data; never replay it under another practice. Switching requires connectivity and returning to the original practice restores its pending work. If existing provenance cannot safely be determined, retain and quarantine work instead of sending or deleting it. Add focused `practice_membership_tests` and extend existing desktop cache tests using populated pre-migration databases and isolated synthetic fixtures.

### Out of scope / no-go

- No patient registration, invitations or shared-template policy; later specs own those behaviors. No destructive reset, silent record transfer or cross-practice sync.

## 2. Problem and decision

- Problem: a profile's single membership is treated as its clinic, preventing safe multi-practice access.
- Decision: server-authoritative per-session selection, continuously revalidated and kept separate from offline work provenance.
- Open questions: None. The user is scope-change approver.

## 3. Acceptance and verification

- [ ] Gate tests two existing clinics: explicit selection and switching permit only selected-clinic server, PDF, sync and cache data; forged, stale, disabled and removed memberships fail, last-admin removal remains denied, and ambiguous selection is not automatic.
- [ ] Gate tests a populated migration preserves IDs, sessions with a unique membership, factors, assets and historical ownership; queued offline edits remain with their original clinic through offline switch denial, reconnection and switching back, without replay into the other clinic.
- [ ] Gate: `cd persona-sanus && cargo test --no-default-features --features server practice_membership_tests && cargo test --no-default-features --features desktop prescription_cache_authorization_tests` exits 0 and executes the named tests.
- [ ] User-interface verification: execute the header's browser and desktop synthetic workflow, including offline and recovery, and record sanitized evidence.
- [ ] Every objective in section 1 is checked.

All acceptance criteria remain blocked by the prerequisite divergence in §4.

## 4. Execution and divergences

Use targeted ranges of the named anchors and relevant amended context. Including system instructions, tools and output reserve, worker input is capped at 300k tokens; target an estimated 200k or less, measured only if a runtime counter exists. If estimated input exceeds 200k, request user approval for a sequential split before execution without weakening scope. Do not copy whole PRDs, source files or preceding specs into worker prompts. For scope mismatch record current state, evidence, attempts, impact, blocker, owner and user decision needed; leave criteria unchecked. Incomplete dependencies block affected work; archive only after verification.

### Divergences

- **Blocked: 65-BM is incomplete.** 71-BS is archived with all acceptance criteria checked. 65-BM records a passing fidelity gate, but its desktop PDF boundary, cached reissue, and UI acceptance remain unchecked. Its latest desktop evidence is a pre-cutover online workflow, not the required post-cutover offline workflow.
- **Impact:** Objective 2 changes the actor used by PDF routes via `api_server::require_actor`. Objective 1 cannot safely remove the profile-only uniqueness constraint while `service::resolve_actor` still looks up membership by profile alone. Objective 3 requires the same authorized switch to verify that pending work returns only in its original practice. No objective can be closed independently.
- **Attempts and decision:** Reviewed both prerequisite specs and traced actor resolution through `service.rs`, `api_server.rs`, and `pdf_server.rs`. No product code or migration changed. No tests or UI workflows ran. The requesting user, as scope-change approver, chose to wait until 65-BM closes. The 72-BT gate and browser and desktop acceptance remain required.
