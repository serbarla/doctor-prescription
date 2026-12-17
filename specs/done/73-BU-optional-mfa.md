# Spec 73-BU — Optional MFA with factor-bound assurance

- Source: `persona-sanus/src/auth_server.rs` sign-in, enrollment, challenge and recovery; `persona-sanus/src/mfa_enforcement_tests.rs`; `persona-sanus/src/desktop_local.rs`; spec 72-BT and amended authentication context.
- Depends on: 72-BT.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/73-BU-optional-mfa.md`, `persona-sanus/src/*.rs`, `persona-sanus/src/ui/*.rs`, `persona-sanus/migrations/*`, `persona-sanus/assets/main.css`, `persona-sanus/README.md`, `.blocks/asset-probe.py`, `.blocks/persona-probe.py`, `.blocks/prefill-probe.py`, `.blocks/reconnect-probe.py`
- Gate: `cd persona-sanus && cargo test --no-default-features --features server mfa_enforcement_tests && cargo test --no-default-features --features desktop prescription_cache_authorization_tests`
- Desktop-verify: yes
- User-interface verification: `required` — browser and desktop synthetic accounts: password-only login, profile enrollment, sign-out and challenge, recovery, offline resume and online factor change; record sanitized states without passwords, TOTP secrets or recovery codes.
- Result carried forward: factor-free accounts can use password-only sessions; every enabled factor is challenged and offline assurance remains token-bound.

## 1. Objectives and scope

- [x] 1. Remove role-based enrollment requirements; every account without an enabled factor receives a password-only session, and every account with an enabled factor must complete a fresh login challenge regardless of role. Preserve factors across migration and practice switch; role changes and operator recovery must not downgrade enabled factors or bypass a challenge. Retain cookie controls, staging restrictions, rate limits, replay defense and one-use tickets.
- [x] 2. Enable explicit profile enrollment after password reauthentication and TOTP confirmation. On activation atomically revoke other sessions and tickets and rotate the current session to MFA-verified. Keep recovery codes securely stored and single-use. Factor-removing recovery requires password plus recovery code, consumes the code, revokes all sessions and tickets and requires a fresh password login; re-enrollment is optional, never automatic. Adapt documented local operator recovery and preserve its independent identity/approval controls.
- [x] 3. Allow desktop offline resumption only for a token-bound cached unexpired session last authenticated while MFA was disabled, or for a session with verified assurance when enabled. Invalidate stale local assurance on an online factor-state change; remote changes cannot be learned while offline and this limitation must be documented in `persona-sanus/README.md`. Preserve offline work; do not infer assurance merely from membership or role.
- [x] 4. Update all affected callers and old assertions; extend focused MFA and desktop-cache tests for unenrolled and enrolled doctors, all roles, activation rotation, concurrent/replayed challenges and recovery, role changes, existing factors, stale assurance, reconnection and preserved data.

### Out of scope / no-go

- No email/SMS factor, mock identity proofing or weakened rate limits; no secret-bearing logs, URLs or screenshots.

## 2. Problem and decision

- Problem: mandatory role-based setup blocks password-only users and desktop assurance currently follows privileged roles.
- Decision: factor state, not role, controls challenge and cached assurance; server state wins when online.
- Open questions: None. The user is scope-change approver.

## 3. Acceptance and verification

- [x] Gate proves an unenrolled doctor logs in without MFA and an enrolled doctor and enrolled non-doctor cannot obtain a session without a fresh challenge; switched practices and role changes do not downgrade factors.
- [x] Gate proves password reauthentication and confirmation are both required for activation, old sessions/tickets are revoked, rotation is verified, recovery requires password plus one-use code and requires fresh login, and existing factors survive migration.
- [x] Gate tests offline password-only resume only for the correctly token-bound disabled-factor state, enabled-factor verified assurance, online invalidation of stale assurance and preserved pending work; document offline remote-change limitation.
- [x] Gate: `cd persona-sanus && cargo test --no-default-features --features server mfa_enforcement_tests && cargo test --no-default-features --features desktop prescription_cache_authorization_tests` exits 0 with named tests executed.
- [x] User-interface verification: perform header workflows with synthetic accounts on browser and desktop; record evidence without secrets.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read targeted ranges of the named anchors and relevant amended context. Worker input, including system instructions, tools and output reserve, must not exceed 300k tokens; target an estimated 200k or less, using a runtime counter when available without claiming unmeasured precision. If estimated above 200k, request user approval to split sequentially before execution without reducing scope. Never copy whole PRDs, code files or prior specs into prompts. Record divergence state, evidence, attempts, impact, blocker, owner and user decision; leave affected criteria unchecked. Incomplete dependencies block work; archive only after verification.

### Verification evidence

- The required gate exited 0: 14 MFA tests and 17 desktop cache authorization tests passed. Supplemental practice membership and prescription authorization tests passed (38 total), as did all 5 issued snapshot tests.
- The fullstack development build served the browser workflow. `cargo build --no-default-features --features desktop` built the macOS app used for native verification.
- Browser: password-only signup and login reached `Panel`. In `Mi perfil`, password reauthentication exposed the authenticator setup. Confirmation displayed `Verificación en dos pasos activada` and 10 recovery codes. Sign-out followed by password login displayed the TOTP challenge. Successful verification returned to `Panel`. Recovery left no active session; a fresh password login reached `Panel` without enrollment.
- macOS desktop: password-only login reached `Panel`. Relaunching with the API disconnected showed `Sin conexión` and retained password-only authorization. Browser activation while desktop was offline left that state unchanged until reconnection. Reconnection returned desktop to sign-in and removed the cached authorization.
- A successful desktop TOTP challenge persisted verified assurance. Desktop resumed offline with that assurance after relaunch. Browser recovery revoked the session; desktop removed verified assurance on reconnection. Desktop then signed in with password only, enrolled from `Mi perfil`, rotated to verified assurance, and required TOTP after signing out. Native recovery removed the session and required a fresh password-only login.
- All four modified Python probes parsed. The isolated persona auth smoke passed all nine checks, and the prefill signer rejected the enrolled synthetic account. The asset and reconnect probes were not run end to end.

### Divergences

- **Resolved: smoke probe ownership.** The scope approver authorized updating the four affected probes. Their changes are limited to the auth and desktop assurance fixtures.
