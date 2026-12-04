# Spec 63-BK — Compiler warning remediation

Status: closed without completion by the requesting user. The upstream fix and post-cutover gate were not verified. Revisit the warning during a relevant dependency or Rust toolchain update, as documented in the [project README](../../persona-sanus/README.md#desktop).

- Source: default and desktop test build warnings reported by the user.
- Depends on: 62-BJ (complete), 68-BP (complete).
- Cutover baseline: verify shared files after [68-BP](../done/68-BP-online-first-prescriptions.md).
- Project root: repository root.
- Owned files: `persona-sanus/src/main.rs`, `persona-sanus/src/forms.rs`, `persona-sanus/src/http.rs`, `persona-sanus/src/api.rs`, `persona-sanus/src/db.rs`, `persona-sanus/src/desktop_local.rs`, `specs/63-BK-compiler-warnings.md`, `specs/closed/63-BK-compiler-warnings.md`, `persona-sanus/README.md`.
- Gate: `cargo check --manifest-path persona-sanus/Cargo.toml --tests` and `cargo check --manifest-path persona-sanus/Cargo.toml --no-default-features --features desktop --tests`; project compiler warnings must be absent.
- Desktop-verify: no
- User-interface verification: not applicable — behavior-preserving compilation and dead-code cleanup only.
- Result carried forward: project warnings are removed without changing authorization, synchronization, session expiry, or UI behavior.

## 1. Objectives and scope

- [x] 1. Remove project compiler warnings in default and desktop configurations while preserving feature-specific behavior and security boundaries.
- [ ] 2. Resolve the upstream desktop future-incompatibility warning without an unsafe or unreviewed dependency replacement.

### Out of scope / no-go

- No broad lint suppression, schema or authorization changes, or deletion of behavior used in another feature configuration. Preserve online-only issuance, desktop draft replay, and authorized read-only issued caching; do not restore removed number-block or offline-signing code.

## 2. Problem and decision

- Problem: default and desktop builds emit unused-code warnings; desktop also uses an upstream crate with a future Rust incompatibility.
- Decision: remove genuinely unused code and scope feature-specific code correctly; investigate the upstream warning separately.
- Open questions: None.

## 3. Acceptance and verification

- [x] Historical project-warning cleanup: default and desktop test builds passed with no project compiler warnings before the cutover.
- [ ] Upstream future-incompatibility warning resolved — blocked by divergence 1.
- [ ] Current gate: both commands exit 0 with no project warnings on the post-68-BP checkout; pre-cutover runs do not establish this result.
- [x] User-interface verification: not applicable; no UI behavior changes.
- [ ] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: requesting user.

### Divergences

1. Desktop dependency future incompatibility remains open: `cargo report future-incompatibilities --id 1` identifies an uninhabited extern static in `block 0.1.6`, reached through Dioxus desktop's Cocoa dependency. `cargo search block` reports 0.1.6 as the current release. Impact: a future Rust release may reject desktop builds. Owner: project owner/upstream maintainers. Decision needed: approve a maintained upstream fix or a reviewed replacement/patch for this native dependency; no safe dependency-only upgrade was identified. Project warning cleanup can proceed independently.
