# Spec 35 — Phase AI: Credential-free update channel verification

- Source: `specs/13-M-ops-and-release.md` objective 4; the former update-channel and signed-installers trackers originally merged here on 2026-11-20. Final distribution proof now belongs to 79-CA.
- Depends on: nothing.
- Repo root: `/Users/sergiobarba/projects/doctor-prescriptions`. Every path and command below is relative to it.
- Owned files: `.blocks/update-channel-verify.py`, `specs/35-AI-update-channel-verification.md`, `specs/done/35-AI-update-channel-verification.md`
- Gate: `caveman-blocks run update-channel-verify --repo . --port 8092`
- Desktop-verify: no
- User-interface verification: not applicable — the gate exercises protocol behavior in a disposable probe; final native installer UI is verified in 79-CA.
- Result carried forward: the local Ed25519 update channel and desktop compile check pass without any publisher account, release certificate, or production signing key.

## Before you start

Unit testing is not required; avoid it. Prioritize end-to-end and integration testing only.

Read the nearest `AGENTS.md` (target workspace, then parents up to repo root) before executing.

If reality diverges from this spec: STOP, append a divergence (section 4), and NEVER improvise outside the objectives.

## 1. Objectives

*The ordered work to implement — one item per step. Check `[x]` only after the step is implemented and verified.*

*Item format:* `<verb phrase>` — requirements: `<what must change / constraints>`; commands: `<exact command>`.

- [ ] 1. Restore reproducible probe dependency resolution — requirements: use a resolvable dependency set in the probe without weakening any scenario; confine the fix to Owned files. Commands: `caveman-blocks run update-channel-verify --repo . --port 8092`
- [ ] 2. Verify the current update mechanism — requirements: exercise rollout at 50/0/100, empty-device refusal, stable device ID, HTTPS and the debug loopback exception, SHA-256 integrity, and bad-signature refusal using fixture bytes and a disposable keypair. Confirm `jobs.rs` and `update.rs` use the same `canonical_manifest` payload. Commands: `caveman-blocks run update-channel-verify --repo . --port 8092` and `cargo check --manifest-path persona-sanus/Cargo.toml --no-default-features --features desktop`

## 2. No-go

*What this spec MUST NOT do, even if convenient. Never touch anything listed here.*

- No publisher enrollment, production key or certificate generation, notarization, distributable installer, or claim of native apply or rollback. Fixture signatures and bytes are test evidence only. All platform release proofs belong to 79-CA.
- Read client and server source to compare the canonical manifest payload, but do not edit it. If the probe exposes product drift, record it and request a scope decision rather than overlapping another spec's Rust files.
- No new updater dependency (the mechanism is the in-house `update.rs` downloader); no unit tests; no comments in any code.

## 3. Testing criteria

*Observable proof the spec is complete. Every box checked = spec done.*

- [ ] The update-channel block exits 0 with `ok: true` and every `checks` value true — blocked by divergence 1.
- [ ] The desktop cargo check exits 0 and the client and server canonical manifest payload match; record evidence from the same revision as the green gate — blocked by divergence 1.
- [ ] every objective in section 1 is checked

## 4. Divergences

*Process and tracking-file rules: see `AGENTS.md` (§ Spec-Driven Development). Summary: when reality diverges from the spec, append a numbered entry below; leave the matching testing-criteria `- [ ]` unchecked and note the divergence inline next to it. Open divergences owned by a later spec also get a tracking file in `specs/divergences/`.*

- [ ] every divergence found is appended below (or the section reads "None.")

*Entry format (one numbered item per divergence):*

1. <what diverged and its current state> — <why it could not be done as written, citing the No-go rule or spec that blocks it> (Verified <date>: <N> fix attempts — <attempt 1>, <attempt 2>, <attempt 3> — all fenced by <constraint>; <impact> is deferred to <later spec> by design, not a defect.)

### Divergences

1. **OPEN — update-channel gate:** On 2026-12-08, the prescribed gate exited 1 before the debug probe built: offline Cargo resolution rejected yanked `pin-project-lite` 0.2.17 for `reqwest` 0.12.28. No channel scenarios ran. `jobs.rs` and `update.rs` share `canonical_manifest`, and the desktop cargo check passed with existing warnings. No fix was attempted in that run. This amendment assigns reproducible dependency resolution to objective 1; the 35-AI owner must restore it and rerun the gate before 13-M can close.

2. **Transferred — release credentials and native apply/rollback.** The prior environment check and remaining proof are recorded in 79-CA. Neither is a prerequisite of 35-AI.
3. **Removed dependency — 34-AH.** Its Compose and copy evidence is still required by 13-M, but the isolated update probe does not consume it.
