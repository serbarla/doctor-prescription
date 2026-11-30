# Spec 52 — Desktop stylesheet parity

- Source: https://github.com/serbarla/doctor-prescription/issues/17.
- Depends on: nothing; this fix does not close the separate installer and authenticated-launch work in spec 33-AG.
- Project root: repository root. All paths and commands below are relative to it.
- Owned files: `persona-sanus/src/main.rs`, `persona-sanus/README.md`, `specs/52-AZ-desktop-style-parity.md` (and its completed archive path).
- Gate: `cd persona-sanus && cargo check --no-default-features --features desktop`.
- Desktop-verify: yes
- User-interface verification: required — launch the desktop client, inspect home and login at wide and narrow window sizes, and compare the shared responsive styling with web. Record actual evidence and any environment limits below.
- Result carried forward: desktop uses the same stylesheet and responsive rules as web without requiring a separately staged CSS asset.

## 1. Objectives and scope

- [x] 1. Make desktop styling independent of external CSS asset staging, using the existing shared stylesheet unchanged.
- [x] 2. Document desktop launch and verify styled responsive desktop pages.
### Out of scope / no-go

- No new stylesheet, visual design, dependency, route, authentication change, or database change.
- Do not close spec 33-AG or claim signed installer verification.
- Follow `context/Design.md`; preserve all existing shared responsive rules.
- No comments in code.

## 2. Problem and decision

- Problem: issue 17 reports an unstyled desktop client. `App` loads `assets/main.css` only through a Manganis asset URL. A native Cargo build does not stage the hashed asset that this URL requires.
- Decision: embed the existing CSS at compile time for desktop and mount it with `document::Style`. Keep the web stylesheet asset unchanged. This removes the desktop CSS filesystem dependency without creating a second style source.
- Open questions: none.

## 3. Acceptance and verification

- [x] Desktop compiles with the shared stylesheet embedded — verification: gate exits 0.
- [x] Desktop home and login use the shared colors, typography, spacing, and responsive layout at wide and narrow sizes — verification: native window inspection and screenshots.
- [x] Web retains its existing stylesheet asset and responsive rules — verification: unchanged web branch in `App`; both targets use `assets/main.css`. No running web server was available for visual comparison.
- [x] Gate: `cd persona-sanus && cargo check --no-default-features --features desktop` passes.
- [x] User-interface verification is complete with evidence below.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: issue requester. Record evidence before checking criteria. Open divergences block completion.

### Execution evidence

`cargo check --no-default-features --features desktop` passed after the final code edit in 5.32 seconds. Existing unused-code warnings remain. `cargo build --no-default-features --features desktop` also passed. The first build invocation timed out after dependency compilation; the resumed build finished successfully.

Launched the Cargo-built executable through `orca computer launch-app`, without a staged CSS asset or running API server. Inspected the actual native window:

- Home at 800 × 680: teal primary action, serif hero, mint preview, centered spacing.
- Home at 433 × 680: wrapped navbar and hero within the narrow window.
- Login at 433 × 680: stacked recovery action and full-width form within page gutters.
- Login at 842 × 680: centered bounded form and inline recovery action.

Screenshots are in `/var/folders/x2/nk8wfy812qg3mx9l92gxn__h0000gn/T/orca-computer-use/`:

- `040968de-8521-457f-925d-12f1d821f94f-screenshot.png` — wide home.
- `40f2ca25-0946-4d37-99a6-7c35c777e131-screenshot.png` — narrow home (2× capture).
- `b6c00390-07e9-48b6-a06e-81d8dcf3265c-screenshot.png` — narrow login.
- `d63fb207-e010-4a5d-97de-ac870f696265-screenshot.png` — wide login.

Web parity is established at the shared stylesheet source, not by a live side-by-side browser comparison. Authenticated pages, packaged installers, Windows, and Linux were not exercised.

### Divergences

None.
