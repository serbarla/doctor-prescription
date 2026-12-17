# Spec 77-BY — Approved immutable template sharing

- Source: `persona-sanus/src/service.rs` `template_access` and `create_template` replay; `persona-sanus/src/prescription_authorization_tests.rs`; `context/database-design.md` template versions and prescription snapshots; spec 76-BX.
- Depends on: 76-BX.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/77-BY-approved-template-sharing.md`, `persona-sanus/src/*.rs`, `persona-sanus/src/ui/*.rs`, `persona-sanus/migrations/*`, `persona-sanus/assets/main.css`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server approved_template_sharing_tests && cargo test --no-default-features --features server prescription_authorization_tests`
- Desktop-verify: yes
- User-interface verification: `required` — in browser and desktop with synthetic doctor and clinic admin, submit a published version, confirm invisibility before approval, approve, use, publish a new version and revoke; record sanitized states and keyboard/error behavior.
- Result carried forward: only an approved immutable version is shared with authorized members of the approving clinic, while issued prescriptions remain pinned.

## 1. Objectives and scope

- [x] 1. A doctor author explicitly submits one published immutable template version to the active clinic. Persist author, clinic and version with a single pending review per version/clinic. Administrator of that clinic may approve or reject pending review; author may withdraw pending or approved share, and administrator may revoke approved share. Repeated transitions are idempotent only when already in the requested terminal state; stale, unauthorized, cross-clinic and invalid transitions fail without changing state. A later publication is a distinct version and requires new submission and approval.
- [x] 2. Before approval, no non-owner sees or uses the submission. After approval, authorize only existing permitted members of that clinic to read/use the exact version and its pinned assets; nursing retains only existing read permissions. Edits and publishing remain owner-only. Withdrawal/revocation immediately prevents new shared access and use, without changing pinned versions, assets or issued prescriptions; already issued documents remain readable under their existing prescription authorization.
- [x] 3. Enforce version/clinic/actor authorization in list, detail, asset, prescription creation and sync/replay paths, including the existing client-ID `create_template` replay. Replayed IDs must not return or modify another owner's or clinic's template, nor bypass current approval or revocation. Preserve immutable existing prescription references and historical ownership. Add isolated `approved_template_sharing_tests` and extend `prescription_authorization_tests` using two clinics and distinct authors.

### Out of scope / no-go

- No global template directory, automatic approval of later versions, ownership transfer, mutation of issued prescriptions or expansion of nursing permissions.

## 2. Problem and decision

- Problem: sharing a mutable template without explicit clinic approval can expose unreviewed or cross-clinic clinical material.
- Decision: approve one author-submitted published version per clinic and recheck authorization at every access and replay boundary.
- Open questions: None. The user approves scope changes.

## 3. Acceptance and verification

- [x] Gate proves an unapproved version is invisible to non-owners, becomes usable only after the active clinic administrator approves, and later publication remains unapproved. Other clinics and unauthorized roles cannot read the version or assets.
- [x] Gate tests rejection, withdrawal, revocation, stale and duplicate transitions, owner-only edits, pinned issued prescriptions, nursing read-only behavior, forged IDs and client-ID replay before and after revocation.
- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server approved_template_sharing_tests && cargo test --no-default-features --features server prescription_authorization_tests` exits 0 with tests executed.
- [x] User-interface verification: complete the header workflow on browser and desktop using synthetic data and record sanitized evidence.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read targeted source and amended context ranges. Worker input including system instructions, tools and output reserve is limited to 300k tokens; target an estimated 200k or less, measuring only if a runtime counter exists. If estimated above 200k, request user approval to split sequentially before execution without weakening scope. Do not copy whole PRDs, source files or previous specs into prompts. Record divergence state, evidence, attempts, impact, blocker, owner and needed user decision; keep affected criteria unchecked. Incomplete dependencies block work; archive only after verification.

### Verification evidence

- The server gate passed: `approved_template_sharing_tests` ran 3 tests and `prescription_authorization_tests` ran 32. `cargo test --no-default-features --features desktop prescription_cache_authorization_tests` passed 17 tests.
- Browser: Enter opened the sharing form. Submission stayed disabled until a published version was selected. A second doctor had an empty template list while the version was pending. The administrator saw a pending row without a preview, approved version 1, and the second doctor created a prescription draft from it. Publishing version 2 left version 1 as the only shared choice. Revocation removed the list entry, and the old preview showed `Plantilla no encontrada.`
- macOS: The author used Down and Return to select the published version and submitted it. The administrator saw only pending review metadata, approved version 1, and the second doctor used it to create a prescription draft. The author saved version 2 locally, saved it to the server, and published it. The second doctor still saw version 1 until revocation, then saw an empty list. A stale approval displayed `La solicitud ya cambió de estado.` and refreshed to the rejected state.

### Divergences

- **Resolved: macOS sign-in input.** Background semantic input and a coordinate click could not focus or fill the sign-in fields. The user approved foreground input for the isolated synthetic app, and the native workflow completed.
