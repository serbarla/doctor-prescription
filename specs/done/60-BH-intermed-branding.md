# Spec 60-BH — intermed.ec product branding

- Source: User-requested rebrand to `intermed.ec`, using the supplied SVG logos, favicon, and splash artwork while retaining colors and project name.
- Depends on: nothing; existing branding components are shipped.
- Project root: repository root. All paths and commands below are relative to it.
- Owned files: `context/**/*.md`, `persona-sanus/README.md`, `persona-sanus/Dioxus.toml`, `persona-sanus/src/main.rs`, `persona-sanus/src/ui/{brand,domain,gallery}.rs`, `persona-sanus/src/auth_server.rs`, `persona-sanus/src/dev_db.rs`, `persona-sanus/src/server.rs`, `persona-sanus/assets/main.css`, `.blocks/persona-probe.py`, this spec and its completed archive path.
- Gate: `cd persona-sanus && cargo check`.
- Desktop-verify: no
- User-interface verification: required — inspect home, login, public verification, and component gallery in a browser at desktop and mobile widths; confirm readable logos, splash artwork, unchanged palette, and working logo links. Shared components cover desktop branding; native installer artwork is outside this change.
- Result carried forward: The product presents as intermed.ec, supplied assets replace the old product mark, and context documents distinguish public branding from stable internal identifiers.

## 1. Objectives and scope

- [x] 1. Review repository branding and update context documents and README to intermed.ec, including obsolete logo instructions.
- [x] 2. Replace product branding in shared UI, browser metadata, favicon, splash imagery, developer surfaces, and newly issued authenticator enrollment labels.
- [x] 3. Update existing smoke expectations and verify the affected UI and authentication behavior — scoped checks and hydrated browser workflows pass.

### Out of scope / no-go

- Preserve `persona-sanus` crate, directory, executable, deployment service names, environment variables, cookies, storage keys, and local data paths. Existing device identity and offline data must remain accessible.
- Preserve existing color tokens, clinical flows, routes, dependencies, database contents, clinic/doctor logos, and historical completed execution specs.
- Do not change deployment domain configuration or invalidate existing MFA secrets. Existing authenticator entries retain their original labels until re-enrollment.
- Permit JavaScript evaluation only in debug-build CSP for Dioxus development hydration. Release CSP must retain its existing restrictions; runtime environment variables must not relax it.
- Do not alter supplied artwork originals or create a second icon/style system. Use SVG fragments when needed to display supplied wordmark geometry without canvas whitespace.

## 2. Problem and decision

- Problem: Product-facing copy and context still identify PersonaSanus, and the UI uses a constructed cross mark instead of the supplied intermed.ec identity.
- Decision: Use exact lowercase `intermed.ec` for public product identity, preserve technical identifiers, use the supplied color logo on light surfaces, retain white/black variants for appropriate contrasting surfaces, and display supplied cream splash artwork on the public home surface.
- Open questions: None. Scope changes require the requesting user's approval.

## 3. Acceptance and verification

- [x] Context documents and README use intermed.ec as product identity and document stable technical identifiers and asset variant usage — repository branding reviewed; `caveman-blocks run markdown-table-check --path context` passed: 32 files, 366 tables, no mismatches.
- [x] Shared logo, home splash, browser title and favicon, public verification copy, and gallery show intermed.ec without changing palette tokens — visual and asset checks pass; header, footer, and public-verification logo links return home.
- [x] New MFA enrollment URI uses intermed.ec as label and issuer, with unchanged algorithm and secret handling — `cd persona-sanus && cargo test mfa_enforcement_tests -- --test-threads=1` passed all 11 tests. A real enrollment against an isolated database returned HTTP 200, label and issuer `intermed.ec`, algorithm `SHA256`, and a URI secret matching the enrollment secret.
- [x] Development CSP permits hydration while release CSP excludes JavaScript `unsafe-eval` — `cd persona-sanus && cargo test server::security_header_tests -- --test-threads=1` passed both tests, covering both policies and HTTP/HTTPS response headers. Hydrated navigation passed in Chromium and WebKit.
- [x] Existing home probe expects the new title — changed its byte-string expectation to `<title>intermed.ec</title>`; the full clinical smoke suite was not run.
- [x] Gate: `cd persona-sanus && cargo check` passed after the CSP change. Existing unrelated compiler warnings remain.
- [x] User-interface verification: screenshots and image loads passed on all four routes at desktop and mobile widths. Earlier 320px home overflow proof remains applicable. Chromium and WebKit rendered login after navigation, logo links returned home, and a home verification submission resolved to the real API's not-found result. The gallery's valid-result copy and all supplied logo variants also passed.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Browser proof used isolated temporary SQLite databases, not the existing application database. Supplied artwork loaded successfully in WebKit and Chromium. Both favicon variants returned HTTP 200. Gallery rendered all three logo variants and cream splash, including the white logo on the existing Ink surface. The Deep Teal token remained `#006e75`. Narrow-screen brand wrapping removed observed 1px overflow; final home document widths matched 390px and 320px viewports. Public verification copy was confirmed through the gallery's valid-result component.

After the authorized CSP change, `cargo check` and both scoped security-header tests passed. Tests compare debug and release policies, ensure only debug permits JavaScript evaluation, and cover HSTS enabled/disabled plus unchanged anti-sniffing, referrer, and framing headers. Browser verification used a fresh isolated SQLite database. Both engines completed same-document home/login navigation after hydration; Chromium's create-account tab also reacted correctly. Home verification submission reached the real not-found result instead of staying in its loading state. Branding sections were inspected at 1440px and 390px; supplied images loaded and mobile document width matched the viewport. Existing Google Fonts request failures in Chromium did not prevent rendering or interactions; no external CSP source was added. Temporary browser tabs, server, and database were removed after verification.

### Divergences

1. Resolved: development CSP blocked the Dioxus development bundle's dynamic function construction. The user authorized the scope extension to `src/server.rs`. CSP now permits JavaScript `unsafe-eval` only when compiled with debug assertions; release policy remains unchanged and no environment variable can relax it. Scoped tests and hydrated Chromium/WebKit workflows pass. The unrelated temporary-server backup warning (`BACKUP_AGE_RECIPIENT is not set`) did not affect verification. No open divergences remain.
