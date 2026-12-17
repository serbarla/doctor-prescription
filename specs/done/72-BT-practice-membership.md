# Spec 72-BT — Practice membership and selection

- Source: `persona-sanus/src/service.rs` `resolve_actor`; `persona-sanus/src/db.rs` `immediate_transaction`; `context/database-design.md` clinic membership and sessions; `persona-sanus/src/prescription_authorization_tests.rs`; spec 71-BS.
- Depends on: 71-BS, 65-BM (approved exception for 72-BT only; see §4).
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/72-BT-practice-membership.md`, `persona-sanus/src/*.rs`, `persona-sanus/src/ui/*.rs`, `persona-sanus/migrations/*`, `persona-sanus/assets/main.css`, `persona-sanus/src/desktop_pdf/mod.rs` (test fixture only, approved in §4)
- Gate: `cd persona-sanus && cargo test --no-default-features --features server practice_membership_tests && cargo test --no-default-features --features desktop prescription_cache_authorization_tests`
- Desktop-verify: yes
- User-interface verification: `required` — with synthetic users and two practices, select and switch online in browser and desktop, disconnect with queued work, reconnect and return; record practice labels, denied offline switch and restored original work without PHI or credentials.
- Result carried forward: each session has a validated active membership and offline work remains bound to its original practice.

## 1. Objectives and scope

- [x] 1. Add a non-destructive append-only Diesel migration removing only profile-only unique membership while retaining `(clinic_id, profile_id)` uniqueness and last-administrator protections. Persist active membership per session; backfill existing sessions only to their unique pre-migration membership. Preserve IDs, historic clinic ownership, sessions where safely backfilled, factors, assets, offline drafts and outbox provenance. Ambiguous, missing, disabled or deleted memberships require explicit selection or reauthentication, never arbitrary selection.
- [x] 2. Use `service::resolve_actor`, `db::immediate_transaction` and existing clinic scoping to validate the selected active membership on every request; supply an explicit online switch that atomically confirms ownership and active status. Reject forged, stale, disabled and deleted selections; do not let a switch confer another clinic's rights. Update all callers and assertions, including API, PDF, sync, desktop cache and session paths.
- [x] 3. Keep each cached record and unacknowledged outbox operation associated with its original clinic, including legacy data; never replay it under another practice. Switching requires connectivity and returning to the original practice restores its pending work. If existing provenance cannot safely be determined, retain and quarantine work instead of sending or deleting it. Add focused `practice_membership_tests` and extend existing desktop cache tests using populated pre-migration databases and isolated synthetic fixtures.

### Out of scope / no-go

- No patient registration, invitations or shared-template policy; later specs own those behaviors. No destructive reset, silent record transfer or cross-practice sync.

## 2. Problem and decision

- Problem: a profile's single membership is treated as its clinic, preventing safe multi-practice access.
- Decision: server-authoritative per-session selection, continuously revalidated and kept separate from offline work provenance.
- Open questions: None. The user is scope-change approver.

## 3. Acceptance and verification

- [x] Gate tests two existing clinics: explicit selection and switching permit only selected-clinic server, PDF, sync and cache data; forged, stale, disabled and removed memberships fail, last-admin removal remains denied, and ambiguous selection is not automatic.
- [x] Gate tests a populated migration preserves IDs, sessions with a unique membership, factors, assets and historical ownership; queued offline edits remain with their original clinic through offline switch denial, reconnection and switching back, without replay into the other clinic.
- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server practice_membership_tests && cargo test --no-default-features --features desktop prescription_cache_authorization_tests` exits 0 and executes the named tests.
- [x] User-interface verification: execute the header's browser and desktop synthetic workflow, including offline and recovery, and record sanitized evidence.
- [x] Every objective in section 1 is checked.


## 4. Execution and divergences

Use targeted ranges of the named anchors and relevant amended context. Including system instructions, tools and output reserve, worker input is capped at 300k tokens; target an estimated 200k or less, measured only if a runtime counter exists. If estimated input exceeds 200k, request user approval for a sequential split before execution without weakening scope. Do not copy whole PRDs, source files or preceding specs into worker prompts. For scope mismatch record current state, evidence, attempts, impact, blocker, owner and user decision needed; leave criteria unchecked. Incomplete dependencies block affected work; archive only after verification.

### Verification evidence

- Both gate commands exited 0: 8 server membership tests and 15 desktop cache authorization tests passed. Additional focused runs passed 48 server tests and 26 desktop tests. `dx build --fullstack` and `cargo build --no-default-features --features desktop` succeeded.
- Browser: a synthetic staff login showed `Selecciona un consultorio` with no clinical navigation. Selecting `Consultorio Norte` and switching to `Consultorio Sur` showed only the selected practice’s patient list. Successful switching focused the dashboard heading. With the API stopped, the browser stayed in Sur, focused the attempted destination and displayed `Conéctate a internet para cambiar de consultorio.` Reconnecting and selecting Norte restored its list.
- macOS desktop: a separate server-issued session started without a selected practice. Selecting Norte showed its draft. Switching to Sur showed no drafts. Back in Norte, reordering two draft items with the API stopped showed `Sin conexión` and `1 pendiente`. Attempting to switch displayed the same offline notice and retained Norte and the edited order.
- After reconnection, switching the desktop to Sur left the Norte operation pending with zero attempts and the server draft at revision 0. Returning to Norte synced the operation once. The reopened draft showed the edited order, the server recorded revision 1 and one operation receipt, and Sur had no prescriptions.

### Divergences

- **Resolved: desktop fixture ownership.** The requesting user approved adding the missing practice list to the `api::Me` literal in `persona-sanus/src/desktop_pdf/mod.rs:378` only. PDF actions and rendering remain unchanged.

- **Resolved for 72-BT only, December 16:** 71-BS is archived. On recheck, 65-BM's post-wrapping evidence superseded its earlier desktop gap: PDF fidelity, offline desktop actions, cached reissue and UI acceptance all passed. The production TLS proxy check in 34-AH still blocks closure of 65-BM. The requesting user explicitly authorized proceeding with 72-BT despite this dependency, superseding the earlier decision to wait. Neither prerequisite is closed by this exception. All 72-BT checks remain required.
