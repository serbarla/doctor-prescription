# Spec 66-BN — Release CSP hydration

- Source: User-reported Docker browser CSP error on localhost:8080.
- Depends on: 60-BH (complete).
- Project root: repository root. All paths and commands below are relative to it.
- Owned files: `persona-sanus/src/main.rs`, this spec and its completed archive path.
- Gate: `cd persona-sanus && cargo check`.
- Desktop-verify: no
- User-interface verification: required — inspect the release web application in a browser; confirm hydration, login navigation, styling, title and favicon without CSP errors.
- Result carried forward: The release web app hydrates under its existing CSP without changing desktop presentation.

## 1. Objectives and scope

- [x] 1. Remove dynamic web document-head evaluation while preserving stylesheet, favicon and title; leave desktop head behavior unchanged.
- [x] 2. Verify release browser hydration and security policy.

### Out of scope / no-go

- Do not weaken release CSP or introduce runtime policy overrides (spec 60-BH).
- Do not change desktop behavior, data, or unrelated application flows.

## 2. Problem and decision

- Problem: Docker release hydration aborts when Dioxus dynamically evaluates the document title under a CSP that forbids JavaScript evaluation.
- Decision: Render static web asset links as normal HTML and use the existing Dioxus web title; retain desktop document components.
- Open questions: None. Scope changes require the requesting user's approval.

## 3. Acceptance and verification

- [x] Release web homepage hydrates without CSP evaluation errors, retains its title, icons and styling, and navigates to login — verified in WebKit against the isolated release build; rebuilt Docker and verified interactive account switching without console errors.
- [x] Release CSP continues to exclude JavaScript `unsafe-eval` — `cd persona-sanus && cargo test server::security_header_tests -- --test-threads=1` passed both tests.
- [x] Gate: `cd persona-sanus && cargo check` passed.
- [x] User-interface verification: WebKit release homepage and login rendered with styling; navigation and account-switch control worked.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

### Divergences

None.
