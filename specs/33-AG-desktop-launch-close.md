# Spec 33 — Phase AG: Desktop launch proof close

- Source: `specs/done/31-AE-style-a11y-and-docs-close.md` objective 4 and section 3; independent macOS development-bundle verification carried forward from the former desktop-launch tracker.
- Depends on: 32-AF.
- Repo root: `/Users/sergiobarba/projects/doctor-prescriptions`. Every path and command below is relative to it.
- Owned files: `persona-sanus/Dioxus.toml`, `specs/33-AG-desktop-launch-close.md`, `specs/done/33-AG-desktop-launch-close.md`
- Gate: `cd persona-sanus && dx bundle --desktop --package-types macos --release && cargo check --no-default-features --features desktop`
- Desktop-verify: yes
- Result carried forward: the dx-packaged macOS development bundle launches styled, renders one authenticated screen via `Panel`, and shows the offline indicator. Record evidence here without reopening completed 31-AE.

## Before you start

Unit testing is not required; avoid it. Prioritize end-to-end and integration testing only.

Read the nearest `AGENTS.md` (target workspace, then parents up to repo root) before executing.

If reality diverges from this spec: STOP, append a divergence (section 4), and NEVER improvise outside the objectives.

## 1. Objectives

*The ordered work to implement — one item per step. Check `[x]` only after the step is implemented and verified.*

*Item format:* `<verb phrase>` — requirements: `<what must change / constraints>`; commands: `<exact command>`.

- [ ] 1. Provide a macOS bundle identifier — requirements: in `persona-sanus/Dioxus.toml` add the bundle identifier `com.doctorprescriptions.persona` under the macOS bundle section, so `dx bundle --desktop --package-types macos --release` no longer fails with `Bundle identifier was not provided in Dioxus.toml`. No other `Dioxus.toml` field changes. Use a development bundle; do not use a publisher account or release certificate. Commands: `cd persona-sanus && dx bundle --desktop --package-types macos --release`
- [ ] 2. Launch the packaged bundle to one authenticated screen — requirements: launch `target/dx/persona-sanus/release/macos/PersonaSanus.app`, restore or complete a synthetic signed-in session, navigate via `Panel` to `/dashboard`, and observe the authenticated screen. Stop the isolated test stack and observe the `Sin conexión` indicator and authenticated navbar. Record the observed states and screenshot paths in this spec's section 3. If the UI cannot be driven, record the divergence instead of claiming a pass. Commands: `cd persona-sanus && dx bundle --desktop --package-types macos --release`
- [ ] 3. Close the launch follow-up — requirements: reference the historical styled launch in `specs/done/31-AE-style-a11y-and-docs-close.md` and archive 33-AG only after its own bundle gate and UI evidence pass. Commands: `cd persona-sanus && cargo check --no-default-features --features desktop`

## 2. No-go

*What this spec MUST NOT do, even if convenient. Never touch anything listed here.*

- No signed, notarized, self-signed, or fake-signed installer claim. Distribution is deferred to 79-CA and is not part of this spec's gate.
- No editing `docker-compose.yml`, `.blocks/`, `persona-sanus/src/server.rs`, or any file outside Owned files. No new route, API, table, migration, dependency, or visual language.
- No closing any 26-Z gate, no 13-M objective edits. No rich-text, WYSIWYG, or contenteditable editor (PRD D-21): all text entry is plain forms and inputs (`src/forms.rs` — single-line inputs, multi-line textareas, selects, check controls; plain-text values only), identical online and offline. No editor dependency, no HTML payloads, unless the spec's Source explicitly supersedes D-21.
- No comment in any code. No unit tests.

## 3. Testing criteria

*Observable proof the spec is complete. Every box checked = spec done.*

- [ ] `cd persona-sanus && dx bundle --desktop --package-types macos --release` exits 0 and stages `PersonaSanus.app` with styled `main-*.css` under `Contents/Resources/assets/`
- [ ] objective 2: this spec records the packaged `/dashboard` authenticated screen and the `Sin conexión` indicator with the test stack stopped.
- [ ] `cd persona-sanus && cargo check --no-default-features --features desktop` exits 0
- [ ] every objective in section 1 is checked

## 4. Divergences

*Process and tracking-file rules: see `AGENTS.md` (§ Spec-Driven Development). Summary: when reality diverges from the spec, append a numbered entry below; leave the matching testing-criteria `- [ ]` unchecked and note the divergence inline next to it. Open divergences owned by a later spec also get a tracking file in `specs/divergences/`.*

- [ ] every divergence found is appended below (or the section reads "None.")

*Entry format (one numbered item per divergence):*

1. <what diverged and its current state> — <why it could not be done as written, citing the No-go rule or spec that blocks it> (Verified <date>: <N> fix attempts — <attempt 1>, <attempt 2>, <attempt 3> — all fenced by <constraint>; <impact> is deferred to <later spec> by design, not a defect.)

### Divergences

None yet.
