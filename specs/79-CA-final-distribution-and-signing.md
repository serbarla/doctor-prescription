# Spec 79-CA — Final distribution and signing

- Source: `context/PRD.md` §11 M5 and §12 (signed updates); `context/runbook.md` §§3 and 6; signed installer and native update work transferred from 13-M and 35-AI.
- Depends on: 13-M, 26-Z, 64-BL, 78-BZ.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/79-CA-final-distribution-and-signing.md`, `specs/done/79-CA-final-distribution-and-signing.md`, `context/PRD.md`, `context/runbook.md`, `persona-sanus/Dioxus.toml`, `persona-sanus/Cargo.toml`, `persona-sanus/Cargo.lock`, `persona-sanus/src/update.rs`, `persona-sanus/src/jobs.rs`, `persona-sanus/src/main.rs`, `persona-sanus/release/*`, `.blocks/update-channel-verify.py`
- Gate: `caveman-blocks run update-channel-verify --repo . --port 8092`
- Desktop-verify: yes
- User-interface verification: required — on clean macOS and Windows hosts, install from the native signed package, exercise staged update and failed-launch recovery against a controlled HTTPS channel, and record OS, publisher trust outcome, and observed version and window state, using synthetic data only.
- Result carried forward: the verified publisher accounts and release keys are in the release owner's custody; macOS and Windows release packages and their staged update/rollback paths are verified before public rollout.

## 1. Objectives and scope

- [ ] 1. Start final distribution only after pre-release closure. Verify the full dependency graph, including the transitive desktop, acceptance, PDF and registration work, and all other approved pre-release specs. The release owner confirms the legal publisher identity and then completes enrollment and identity verification in Apple Developer Program, Google Play Console and Microsoft Partner Center. The owner handles agreements, fees and identity documents outside the repository.
- [ ] 2. Provision release signing material. Create the Apple Developer ID Application signing identity and notarization credentials; obtain a publicly trusted Windows Authenticode signing certificate or managed signing identity for direct MSI distribution; generate the Android upload key and export its public certificate for future Play App Signing enrollment. Generate a dedicated production Ed25519 update-manifest keypair, put only the public key on desktop clients, and record custody, recovery and rotation per runbook §3. Do not reuse any 35-AI fixture key.
- [ ] 3. Ship signed desktop installers to a controlled release channel. The platform signing and notarization credentials are external prerequisites. Use the release build process to sign the macOS app and DMG, notarize and staple the DMG, then sign and timestamp the Windows MSI. Produce an installable baseline and an update candidate for each OS. Serve them only through their matching controlled HTTPS manifests (`GET /api/updates/manifest`); sign the manifest with the production key and bind it to the exact artifact version and SHA-256 digest. Keep public rollout at zero.
- [ ] 4. Verify native apply and recovery. Use native installer semantics; do not treat writing `.new` as installing an update or copying a single executable as proof that a signed app bundle or MSI installation was restored. Demonstrate rollout exclusion, bad-signature refusal, successful upgrade and relaunch, and automatic recovery to the intact signed baseline after a controlled failed launch. Record the results and then update the PRD §12 signed-update criterion and runbook §8 with the evidence.

### Out of scope / no-go

- No automated worker dispatch, platform account signup, paid enrollment, or production key/certificate generation before the pre-release work is complete. 79-CA is a manual release-owner gate even after its spec dependencies pass.
- No self-signed or ad hoc substitutes, disabled OS trust checks, public rollout during controlled testing, credentials or real clinical data in git or logs, or claims that a pending enrollment or a fixture proves a release.
- No native Android or iOS build, Play App Signing activation, or store submission. Microsoft Partner Center enrollment is separate from direct MSI signing; Apple Developer ID here is for direct macOS distribution. Infrastructure TLS, legal sign-off and backup custody keep their own requirements.

## 2. Problem and decision

- Problem: release credentials previously blocked updater verification, operations closeout and registration work that can be done without them.
- Decision: finish pre-release development and acceptance first. Make enrollment, production credential provisioning, and genuine desktop release verification the last phase. If more pre-release work is approved, add it to this spec's dependency graph before starting.
- Open questions: Which legal publisher identity and eligible Windows signing provider will be used? The release owner decides at phase start; pending enrollment or issuer verification blocks the affected release work. Play App Signing activation requires a separately approved Android app and is not part of this gate.

## 3. Acceptance and verification

- [ ] Pre-release closure — run `caveman-blocks run spec-queue --specs-dir specs` and inspect dependency archives and gate receipts. All approved pre-release criteria pass, no pre-release dependency is open, and 79-CA is not in the ready dispatch set. Do not start enrollment otherwise.
- [ ] Account and credential readiness — in the three publishers' consoles confirm that the intended publisher accounts are verified, not pending. Record public certificate fingerprints or signing-identity references and restricted custody assignments, not account or recovery secrets. Compare the Android upload keystore entry (`keytool -list -v -keystore <upload-keystore>`) with the exported certificate (`keytool -printcert -file <upload-certificate>`); the SHA-256 fingerprints match. Using the deployed public key, the desktop verifies the manifest from the controlled channel. Blocked by divergence 1 until the owner completes provisioning.
- [ ] macOS OS trust — `xcrun stapler validate <dmg>` and `spctl -a -t open --context context:primary-signature -v <dmg>` accept the DMG. From the mounted image, `codesign --verify --deep --strict --verbose=2 <app>` succeeds and the signed app installs and launches without bypassing Gatekeeper. Check the baseline and candidate.
- [ ] Windows OS trust — `signtool verify /pa /all /tw /v <msi>` verifies the expected trusted publisher and timestamp for both artifacts. Install the MSI on the test host and observe the normal app window without bypassing OS trust checks.
- [ ] User-interface verification — on both supported platforms, an excluded rollout at 0% or a tampered signature causes no install and the baseline stays usable; a valid manifest at 100% on the controlled channel applies and relaunches at the candidate version; a validly signed candidate forced to fail at launch automatically restores the signed baseline and its visible window, without losing the synthetic profile. Record version, artifact digest, trust and window evidence for each outcome. Blocked by divergence 2 until native apply and recovery are verified.
- [ ] Gate: `caveman-blocks run update-channel-verify --repo . --port 8092` exits 0 with `ok: true` and every check true on the final tree. This protocol probe is necessary but cannot replace the native checks above.
- [ ] Every objective in section 1 is checked. Public rollout may only be authorized after every applicable criterion passes.

## 4. Execution and divergences

Read the applicable project instructions before executing. The project owner approves scope, ownership and publisher commitments; the release owner performs enrollment and signing. Record the evidence, attempts, impact, blocker, owner and decision needed for any mismatch. Stop affected work, preserve evidence, and leave its criteria unchecked. Archive only after all gates pass and no divergence remains open.

### Divergences

1. **OPEN — release credentials transferred from 35-AI.** On 2026-12-08, the earlier run recorded zero valid local code-signing identities, no relevant release env vars, and no `.p12`, `.pfx` or `.cer` files in the repository search. External stores, publisher account status, and signing services were not inspected; no provisioning was attempted. The release owner must confirm account status and provision genuine credentials after pre-release closure. This blocks production signing, not development or registration.
2. **OPEN — native staged apply and failed-launch recovery.** Static inspection of `persona-sanus/src/update.rs` shows that `run_check` stages verified bytes to `.new` and saves `.prev`; the startup path does not apply the package or invoke automatic rollback. The 35-AI probe stages fixture bytes only. No native run or fix was attempted in this documentation change. The release owner must implement or verify the native apply/recovery path within this spec's scope and record the signed macOS and Windows results before public rollout.
