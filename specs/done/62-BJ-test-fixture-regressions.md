# Spec 62-BJ — Repair test fixture regressions

- Source: failing default `cargo test` run: prescription authorization returns 401 and issued-snapshot migration assertion fails.
- Depends on: 44-AR issued snapshots, 45-AS draft conflicts, 46-AT mandatory MFA (complete).
- Project root: repository root.
- Owned files: `persona-sanus/src/prescription_authorization_tests.rs`, `persona-sanus/src/service.rs` (issued snapshot tests only), `specs/62-BJ-test-fixture-regressions.md`, `specs/done/62-BJ-test-fixture-regressions.md`.
- Gate: `cargo test --manifest-path persona-sanus/Cargo.toml prescription_authorization_tests` and `cargo test --manifest-path persona-sanus/Cargo.toml issued_snapshot_tests`.
- Desktop-verify: no
- User-interface verification: not applicable — test fixtures only; no UI behavior changes.
- Result carried forward: authorization and migration tests exercise their intended behavior under current MFA and migration rules.

## 1. Objectives and scope

- [x] 1. Update authorization fixtures to represent MFA-enrolled, verified privileged sessions and a current, valid published template while retaining existing role and authorization assertions.
- [x] 2. Make legacy snapshot and draft conflict migration tests roll back through their named migrations regardless of later migrations.

### Out of scope / no-go

- Do not relax production authentication or authorization, modify migrations, or weaken assertions.

## 2. Problem and decision

- Problem: fixtures predate mandatory MFA; the migration test assumes a fixed number of later migrations.
- Decision: update only synthetic fixtures and roll back through the named migration.
- Open questions: None.

## 3. Acceptance and verification

- [x] Authorization tests pass with MFA-enrolled privileged fixtures and a valid current template; draft conflict migration is actually rolled back — first gate command (23 passed).
- [x] Issued snapshot tests pass, including legacy migration and immutable snapshot checks — second gate command (6 passed).
- [x] Gate: both commands exited 0 with nonzero tests.
- [x] User-interface verification: not applicable; no UI changes.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: requesting user.

### Divergences

None.
