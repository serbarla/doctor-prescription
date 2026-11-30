# Spec 53-BA — Staging administrator access

- Source: approved staging administrator plan from requesting user.
- Depends on: completed 46-AT mandatory MFA enrollment and enforcement.
- Project root: repository root. All paths and commands below are relative to it.
- Owned files: `specs/53-BA-staging-admin-access.md`, `persona-sanus/src/auth_server.rs`, `persona-sanus/src/service.rs`, `persona-sanus/src/server.rs`, `persona-sanus/src/mfa_enforcement_tests.rs`, `persona-sanus/README.md`, `context/architecture.md`.
- Gate: `cd persona-sanus && env -u PERSONA_ENV cargo test --no-default-features --features server staging_admin_ -- --test-threads=1` followed by `env -u PERSONA_ENV cargo test --no-default-features --features server mfa_enforcement_tests -- --skip staging_admin_`.
- Desktop-verify: no
- User-interface verification: required — disposable local web staging, exact credentials, dashboard Administrator shortcuts, staff settings, audit, reload persistence and sign-out redirect.
- Result carried forward: the reserved synthetic staging administrator authenticates with a real password and cookies only in exact staging; all other privileged identities retain MFA.

## 1. Objectives and scope

- [x] 1. Provision reserved UUID-v7 user `019ad8f0-0000-7000-8000-000000000001`, exact email `admin@admin.com`, display name `Staging Administrator`, Argon2 password `admin`, active profile and Administrator membership in a new isolated `Staging Demo Clinic`. Provision before jobs only when `PERSONA_ENV` is exactly `staging`; validate existing seed without resetting it; conflict rather than adopt existing identities. Recheck in an immediate transaction and audit `staging_admin_seed` with only `{"staging":true}`. Warn without logging password.
- [x] 2. Authenticate using existing Argon2, session, cookie, audit and rate-limit paths. Only the exact ID/email seed in staging skips factor/assurance requirements; retain false MFA assurance, all membership/profile/device/expiry/permission checks. Deny seed sign-in and invalidate presented sessions outside staging, including assured sessions. MFA status and password rotation preserve the exception truthfully. Document deployment contract.
- [x] 3. Exercise security boundaries in the existing MFA harness; environment mutations live in one test with a restoring drop guard, isolated execution and no production data.
- [x] 4. Verify the disposable staging web workflow and clean up this task's server/database.

### Out of scope / no-go

- No UI markup, dependencies, migrations, schema or clinical sample records; no production configuration or real staging host changes.
- Never seize, reset or promote an unrelated account, join an arbitrary clinic, weaken signup password minimums, fabricate an enabled factor or claim MFA verification.
- Only owned files may change. Scope approver: requesting user.

## 2. Problem and decision

- Problem: the user needs to inspect the existing Administrator dashboard with shared test credentials without enrolling MFA.
- Decision: exact server environment `staging` gates a fixed ID plus exact stored email exception and atomic isolated provisioning. Publicly guessable credentials are for synthetic data only and grant real full Administrator permissions in that clinic. Preserve changed passwords and valid seed data across restarts. Conflicts abort startup for operator resolution.
- Open questions: None.

## 3. Acceptance and verification

All backend criteria use the first gate command and real HTTP requests through the existing fixture; expected results:

- [x] Empty staging DB provisions; exact login returns 200/cookie, no MFA ticket; get-session identifies seed, me is administrator, audit succeeds, MFA status required=false, stored password is hashed and session assurance is zero.
- [x] Wrong email/password return generic 401 without session.
- [x] Existing unrelated clinic/account unchanged; isolated seed membership; repeat provisioning preserves rows, identity, membership, clinic and changed password.
- [x] Unowned email and malformed reserved identity/email/profile/membership conflict atomically with no partial inserts or overwrite.
- [x] Unset, development, production and unknown environments do not seed or permit seed authentication; staging cookies return null get-session and unauthorized me after each switch, even with enabled factor/assured session. Obtain fresh staging cookies for each mode.
- [x] Other administrators, doctors and ordinary identities sharing email without reserved ID retain mandatory MFA; disabled seed profile, revoked device and expired session stay denied.
- [x] Password rotation creates usable staging cookie with assurance zero; sign-out invalidates it.
- [x] Gate: both header commands pass; ordinary MFA tests run separately without PERSONA_ENV and remain unchanged.
- [x] User-interface verification: disposable local staging at `http://127.0.0.1:8096` passed exact login, Administrator dashboard shortcuts, visible staff/audit links, reload persistence and protected-dashboard redirect after sign-out. No MFA prompt appeared. Task runtime stopped and disposable database removed.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Applicable project instructions, auth implementation, architecture, PRD, crate manifest and completed dependency read before implementation. Spec number 53-BA was free in specs listing. Execute only approved scope. Record evidence and attempts, impact, blocker, owner and decision needed below when reality differs; stop affected work and request requesting user's decision before expanding ownership. Keep affected criteria unchecked. Archive in specs/done only once complete without divergences.

### Divergences

None.

### Verification evidence

- After final code edits, staging gate passed: 1 test, 39 filtered; ordinary MFA gate passed: 10 tests, 30 filtered. Both exact header commands exited 0 (15 compiler warnings each).
- Browser: new Orca tab opened `/login`; exact shared credentials reached `/dashboard` with `Administrador`, `Staging Demo Clinic`, `Usuarios y roles`, `Clínica y biblioteca`, and `Auditoría`. Visible shortcuts opened `/settings/users` with active Administrator staff and `/audit` with real events including secret-free `staging_admin_seed`. Reload retained the dashboard session. Sign-out followed by visiting `/dashboard` redirected to `/login`.
- Rendered dashboard screenshot observed: `/var/folders/x2/nk8wfy812qg3mx9l92gxn__h0000gn/T/orca-browser-screenshots/d6dd6b96-acf8-4531-83c9-fd584475d21d-screenshot.png`.
- Existing unrelated runtime notices: external Google Fonts stylesheet blocked by CSP; backup audit reports missing `BACKUP_AGE_RECIPIENT` in disposable local runtime. Neither prevented acceptance workflows; no unrelated configuration changed.
- No real staging deployment contacted. Local service `staging-admin-ui` stopped; disposable `/tmp/persona-staging-admin.bnE2pB` removed.
