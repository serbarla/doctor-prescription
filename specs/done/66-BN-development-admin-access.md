# Spec 66-BN — Development administrator access

- Source: user request for admin@admin.com in development.
- Depends on: completed 53-BA staging administrator access.
- Project root: repository root. All paths and commands are relative to it.
- Owned files: `specs/66-BN-development-admin-access.md`, `persona-sanus/src/auth_server.rs`, `persona-sanus/src/server.rs`, `persona-sanus/src/mfa_enforcement_tests.rs`, `persona-sanus/README.md`, `context/architecture.md`.
- Gate: `cd persona-sanus && env -u PERSONA_ENV cargo test --no-default-features --features server staging_admin_ -- --test-threads=1`.
- Desktop-verify: no
- User-interface verification: not applicable — existing login UI is unchanged; real HTTP authentication is covered by the gate.
- Result carried forward: the existing synthetic administrator is available in explicitly configured development and staging environments only.

## 1. Objectives and scope

- [x] 1. Enable the existing isolated administrator seed and its authentication exception for exact `development`, retaining staging behavior and all other environment restrictions.
- [x] 2. Document credentials, explicit environment configuration and synthetic-data security restrictions.

### Out of scope / no-go

- No schema, UI, dependencies, account resets, production access, or changes to ordinary user MFA.
- Only owned files may change; requesting user is the scope approver.

## 2. Problem and decision

- Problem: developers cannot use the existing shared administrator with the Compose development environment.
- Decision: extend the existing explicit staging environment guard to exact development; unset and unknown environments remain denied for safety.
- Open questions: None.

## 3. Acceptance and verification

- [x] Both exact environments provision the isolated administrator and support password login, administrator access, password rotation and restart preservation; existing conflict and MFA protections hold — gate passes.
- [x] Unset, production, unknown and differently capitalized environments neither provision nor permit the reserved account and invalidate its sessions — gate passes.
- [x] Gate: command in header passes (1 test passed).
- [x] User-interface verification: not applicable — existing UI is unchanged.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

If required work falls outside owned files, record evidence and request a scope decision before proceeding.

### Divergences

None.
