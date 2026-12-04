# Spec 45-AS — Offline draft conflicts

> Historical spec. [68-BP](68-BP-online-first-prescriptions.md) supersedes queued signatures and provisional snapshot recovery, not draft conflict protection.

- Source: `context/PRD.md` §4 flow 2, FR-013–014 and FR-040–043; `context/architecture.md` §9; `context/database-design.md` §§6–7; `persona-sanus/src/main.rs` (`replay_outbox_row`, `drain_outbox`, cache refresh), `persona-sanus/src/desktop_local.rs`, `persona-sanus/src/service.rs` (prescription mutations), `persona-sanus/src/api.rs`.
- Depends on: 44-AR.
- Project root: `/Users/sergiobarba/projects/doctor-prescriptions`. All paths and commands below are relative to it.
- Owned files: `specs/45-AS-offline-draft-conflicts.md`, `persona-sanus/migrations/*`, `persona-sanus/src/schema.rs`, `persona-sanus/src/db.rs`, `persona-sanus/src/service.rs`, `persona-sanus/src/api_server.rs`, `persona-sanus/src/api.rs`, `persona-sanus/src/http.rs`, `persona-sanus/src/sync_server.rs`, `persona-sanus/src/desktop_local.rs`, `persona-sanus/src/main.rs`, `persona-sanus/src/prescription_authorization_tests.rs` (revision-aware callers and assertions, approved during execution), `persona-sanus/assets/*`, `persona-sanus/README.md`
- Approved ownership extension: `persona-sanus/src/auth_server.rs`, limited to the structured draft-conflict error variant and response.
- Approved ownership extension: `persona-sanus/src/prescription_cache_authorization_tests.rs`, limited to revision-aware fixtures and acknowledged state transitions.
- Gate: `cd persona-sanus && cargo test --no-default-features --features server draft_conflict && cargo test --no-default-features --features desktop draft_conflict`
- Desktop-verify: yes
- User-interface verification: `required` — on desktop with two test clients and synthetic data, edit the same draft offline and online, reconnect, inspect both alternatives, keyboard-select each resolution in separate trials, and verify preserved data and the resulting server record. Capture screenshots with synthetic data plus observed state transitions in section 4; also verify cancel/restart keeps the conflict visible.
- Result carried forward: concurrent edits never silently overwrite one another, draft choices are explicit and safely replayed, and signed server records remain authoritative.

## 1. Objectives and scope

- [x] 1. Add authoritative draft concurrency control — requirements: use a server-issued monotonic revision (not a wall-clock timestamp) for each prescription draft, changed atomically by every header and item mutation including add, delete and reorder. Persist each local draft's last acknowledged base revision and carry it with offline changes. Server checks expected revision and draft status in the same transaction as each mutation, returning a structured conflict and current authorized draft on mismatch, not a generic retryable string. Do not expose another clinic's data; preserve existing role checks and signed immutability. Handle normal online writes and multiple queued local edits coherently, including locally created drafts and create replay.
- [x] 2. Detect before destructive replay or cache replacement — requirements: retain a durable local working version, its acknowledged base and ordered pending operations; compare against authoritative current revision before replay. If both diverged, stop all dependent operations for that prescription and persist a visible conflict with both current server and local draft values including medication order/deletes; do not overwrite either or mark failed/synced as a side effect of merely detecting it. Unrelated entities may continue safely. Cache refresh, SSE/polling, offline restart and local retention must not evict, overwrite or hide a pending/conflicted version. For old unsynced outboxes lacking a trustworthy base, preserve them and require explicit review rather than assume no conflict; migrate existing local/server databases without data loss.
- [x] 3. Implement explicit resolution on the existing desktop prescription/sync surface — requirements: present accessible `es-EC` labels, local versus server content and choice: use server or apply local; cancel leaves both intact and visibly unresolved. Choosing server is explicit confirmation before retiring superseded pending draft operations and installing the fetched server version in one local transaction. Choosing local submits the complete intended header and item set as one server-side compare-and-swap against the revision displayed to the user; do not replay stale intermediate writes or silently merge. Only after acknowledged success atomically update local base/cache and retire corresponding operations. If server changes again, retain local and show a fresh conflict for a new choice. Preserve earlier queued dependent sign operations until safely reconciled; never auto-sign a chosen version without a valid explicit sign action and the snapshot guarantees of 44-AR.
- [x] 4. Enforce signed server wins — requirements: if the authoritative prescription is signed, voided or superseded at detection, choice or write time, reject draft writes atomically and load the server record as authoritative, without presenting an option to overwrite it. Preserve unsent local edits and any offline-signed provisional snapshot durably as a clearly labeled, non-authoritative local recovery copy; do not silently discard, renumber, mutate the issued server record, replay a stale sign, or call the local copy issued. Provide a user-visible route to inspect/copy its contents into a new draft through normal authorization and validation, with fresh identity and no automatic signing; keep number-block consumption/burn and rejection visible. Prevent cache refresh and eviction from removing this only copy.
- [x] 5. Implement deterministic `draft_conflict` behavioral regression tests in the existing Rust source test modules for both server and desktop features, using isolated SQLite and synthetic fixtures; test real persistence, atomic mutation and replay/resolution boundaries, not only serialization. Document the user resolution and upgrade/recovery behavior in `persona-sanus/README.md`.

### Out of scope / no-go

- No automatic field-level merge, last-writer-wins for divergent drafts, deletion of unsynced edits, cross-clinic data exposure, or overwriting a signed document. No PHI in logs, public sync notifications or conflict identifiers. Keep outbox, local DB and snapshots within current private storage/session controls.
- No new general-purpose collaboration system or patient/template conflict policy. No edit to context or other specs; do not change spec 44's issued-snapshot guarantees. If additional files or a different product decision are necessary, stop that portion and request project-owner approval.

## 2. Problem and decision

- Problem: the desktop outbox replays header and item mutations independently, and refresh skips rows with pending outbox work; no common draft revision detects another client's edits. Replay can overwrite a newer draft or replay into a record already signed elsewhere.
- Decision: established product rule is server wins for signed data and an explicit choice for concurrent in-progress drafts. Recommended implementation is revision-based compare-and-swap, durable local conflict state and a full-draft atomic resolution; a recovery copy protects otherwise unsent content without overriding the signed record. These mechanics are design recommendations, not additional established product policy.
- Open questions: None. The project owner decides any divergence or scope change.

## 3. Acceptance and verification

- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server draft_conflict && cargo test --no-default-features --features desktop draft_conflict` exits 0; each command must run nonzero named tests, with counts recorded.
- [x] Server `draft_conflict` tests: two clients start from one revision; first header/item mutation succeeds and stale second is rejected without partial writes. Include add/delete/reorder and a sign racing with resolution. Assert a new change between display and selection yields another conflict, and unauthenticated, wrong-clinic or unauthorized mutations cannot read or write conflict content.
- [x] Desktop `draft_conflict` tests: preserve both versions and pending operations through refresh, network loss, process restart and migration of a legacy pending outbox. Test local-only/no-server-change and independent prescription replay without false conflicts. Explicit server choice and local choice yield exactly the selected complete state; cancellation changes neither. Verify multi-operation ordering, deletes, item IDs and idempotent create/retry.
- [x] Lost-ack tests: server commits selected local version then response is lost; retry uses stable operation identity and returns the original acknowledged result, never duplicates items or overwrites a later third-party revision. Crash at each local commit/ack boundary retains either pending choice or acknowledged result; a later server change requires fresh conflict. Assert rejected writes never mark the outbox synced.
- [x] Signed-race tests: server signs before detection and between choice/commit; server signed snapshot/code/number remains unchanged, local edits and any provisional snapshot survive restart as a recovery copy, old queued writes/sign are not applied, and copying to a new draft has a new identity and requires explicit signing. No active QR or issued claim is made for the recovery copy.
- [x] User-interface verification: complete the desktop workflow in the header, including keyboard focus, actionable conflict/error copy and cancel/restart, recording evidence without real PHI. Every objective in section 1 is checked only after its evidence passes.

## 4. Execution and divergences

Read applicable `AGENTS.md` files before execution. If a prerequisite is incomplete or needed work falls outside owned files, stop affected work, record the evidence, impact, owner and requested decision here, and ask the project owner for scope changes. Open divergences block completion. Record actual desktop evidence here; archive only after all criteria pass.

### Divergences

### Authorization regression callers require additional ownership

- Current state and evidence: `persona-sanus/src/prescription_authorization_tests.rs:60-65` constructs draft mutation inputs without an expected revision. Lines 94–105 call header/item/delete/reorder service functions directly, and lines 151–157 call the corresponding HTTP handlers directly.
- Attempts: inspected prerequisite 44-AR completion, the mutation call sites, client API declarations and desktop persistence declarations. No production code or fixture changes have been applied.
- Impact: objective 1 requires a mandatory expected revision for normal online writes as well as replay. Existing direct callers and successful authorization assertions must migrate with that contract; retaining an unchecked mutation path would defeat concurrency control. This regression file is outside the owned files.
- Resolution: the project owner approved extending ownership to this authorization regression file during execution. Preserve all authorization checks while migrating affected callers and assertions.
- Owner: project owner, as scope-change approver.
- Status: resolved; implementation and verification passed.

### Structured service errors require additional ownership

- Current state and evidence: draft mutations return `AuthError` through `auth_server::with_conn`. `persona-sanus/src/auth_server.rs:82-98` defines this error enum; lines 100–169 own its HTTP representation. `Conflict(String)` currently emits only a message at line 104.
- Attempts: inspected the service transaction boundary, HTTP mutation handlers and complete error response mapping. No production code has been changed.
- Impact: objective 1 requires a structured conflict containing the current authorized draft captured by the transaction, not a generic retryable string. Extending the existing shared error contract avoids a parallel error/transaction mechanism or a post-transaction fetch race. The owning file is outside the approved scope.
- Resolution: the project owner approved this ownership extension during execution.
- Owner: project owner, as scope-change approver.
- Status: resolved; implementation and verification passed.

### Desktop authorization fixtures require acknowledgment-boundary migration

- Current state and evidence: both `draft_conflict` gates pass (11 server tests and 11 desktop tests). The affected desktop authorization regression command reports four failures in `persona-sanus/src/prescription_cache_authorization_tests.rs`. Lines 115–116, 147–148, 162–163 and 190–191 mark an outbox row synced directly and assume that this alone authorizes cache replacement.
- Attempts: ran the focused authorization regression command once after the conflict gates and inspected its failing assertions. The new durable working version intentionally remains protected until an acknowledged server result or explicit choice commits atomically; changing an outbox status alone is not an acknowledgment.
- Impact: migrate these fixtures to real acknowledgment/resolution boundaries while preserving their role, identity and data-retention assertions. This test file is outside the approved owned files. Production implementation is not weakened to satisfy the old shortcut.
- Resolution: the project owner approved this ownership extension during execution.
- Owner: project owner, as scope-change approver.
- Status: resolved; fixture migration and verification passed.

### Verification evidence

- Final gate after the last code edit: `cd persona-sanus && cargo test --no-default-features --features server draft_conflict` exited 0 with 11 tests; `cargo test --no-default-features --features desktop draft_conflict` exited 0 with 11 tests.
- Affected regressions: server `prescription_authorization_tests` 12 passed; server `issued_snapshot` 7 passed; desktop `prescription_cache_authorization_tests` 11 passed; desktop `issued_snapshot` 5 passed. `dx build --desktop --fullstack false --no-default-features --features desktop` succeeded.
- UI environment: isolated server on `127.0.0.1:8195`, isolated desktop data directory, synthetic accounts, patient, template and draft. No real PHI was used.
- Online/offline conflict: desktop saved `Versión local sintética A` offline with one pending operation, restarted, then a second client wrote `Versión servidor sintética A` at revision 1. Reconnect showed `Revisa las dos versiones` with both header values and one medication per side, preserving local medication identity and order.
- Cancel and restart: keyboard focus reached `Cancelar`; Return showed `Revisión cancelada. Ambas versiones siguen guardadas.` The pending row and local diagnosis remained, the server kept revision 1, and a process restart showed `Revisar conflicto` again with both versions.
- Server choice: keyboard selection reached `Usar versión del servidor`, then `Confirmar versión del servidor`. Local cache became the server diagnosis at revision 1, pending operations became 0, and the previous local version remained visible as a recovery copy.
- New change between display and choice: a second client wrote revision 2 while the conflict was displayed. Saving the local edit produced a new conflict showing the new server value; no stale overwrite occurred.
- Local choice: keyboard `Aplicar versión local` produced server revision 4 with the local diagnosis, the displayed server validity/instructions, one medication with stable item identity and position, matching local cache, and no pending operations. Earlier recovery copies stayed visible.
- Recovery copy: `Copiar cambios a un nuevo borrador` created fresh unsigned draft `01a22d24-d651-701e-a438-953094f88104` with exactly one `Paracetamol` item sharing its id with the server record, no number, snapshot or verification code, and synced create/update/item operations.
- Signed-race, lost-ack, legacy-review and migration behavior passed in the named server and desktop tests; the recovery UI labels the copy non-authoritative and shows the consumed provisional number without claiming issuance.
- Screenshots with synthetic data were captured in `/tmp/persona-draft-conflict.vQX0XN/evidence/`: `conflict.png`, `cancel-keyboard.png`, `server-choice.png`, `local-choice-focus.png`, `local-choice.png`, `recovery-copy.png`.
- Side effect recorded: the first native launch used `dx serve` and applied migration `20261130000000_draft_conflicts` to the existing development `persona-sanus/app.db`. Subsequent verification used the isolated database. No rollback was attempted.
