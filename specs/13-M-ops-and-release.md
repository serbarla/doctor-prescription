# Spec 13 — Phase M: Ops and release

- Source: `context/PRD.md` §11 (M3/M4), §9 (retention, backups, auto-update), §12 (acceptance criteria), D-08, D-12; `context/architecture.md` §13 (jobs), §14 (config), §18 (verification); `context/database-design.md` §6 (retention).
- Depends on: 06-F, 11-K, 12-L, 34-AH, 35-AI, 68-BP.
- Repo root: `/Users/sergiobarba/projects/doctor-prescriptions`. Every path and command below is relative to it.
- Owned files: `specs/13-M-ops-and-release.md`, `specs/done/13-M-ops-and-release.md`
- Gate: `caveman-blocks run persona-docker-verify --dir . --port 8080`
- Desktop-verify: no
- User-interface verification: use the recorded 34-AH and 68-BP evidence; no additional UI surface in this closeout.
- Result carried forward: the single node runs idempotent jobs, ships encrypted daily backups and a runbook, and has credential-free update-channel proof. Final distribution is owned by 79-CA.

Run the Compose gate only against an isolated test stack.

## Before you start

Unit testing is not required; avoid it. Prioritize end-to-end and integration
testing only.

Read the nearest `AGENTS.md` (target workspace, then parents up to repo root)
before executing.

If reality diverges from this spec: STOP, append a divergence (section 4), and
NEVER improvise outside the objectives.

## 1. Objectives

*The ordered work to implement — one item per step. Check `[x]` only after the
step is implemented and verified.*

*Item format:* `<verb phrase>` — requirements: `<what must change / constraints>`; commands: `<exact command>`.

- [x] 1. Build the in-process scheduler — requirements: one scheduler in the server process with idempotent, restart-safe jobs whose eligibility derives from row state (no job-state table): expired-session purge (replacing the lazy delete in `get_session`, which still rejects `expires_at < now` on every read), stale `pending` asset cleanup (rows older than one hour, row and object deleted), and retention trim; each completed run writes one `audit_log` row so re-running is provably idempotent; commands: `cargo check --manifest-path persona-sanus/Cargo.toml`
- [x] 2. Implement the retention trim with export-first — requirements: runs by default in v1 (`RETENTION_TRIM_ENABLED=true`, D-12) only when `now >= clinics.data_grace_ends_at`, deleting rows created after `clinics.server_retention_until` only (never the first 3 months), children before parents, never a row referenced by a retained record; eligible tables (in order): `prescription_items`, `prescriptions`, `verification_codes`, `patients` (only `deleted_at` set and no referenced prescriptions), `templates`/`template_versions` (only versions no retained prescription pins), `template_version_assets`, `assets` (only `deleted_at` set and unreferenced); `profiles`, `clinics`, `clinic_members`, `doctors`, `devices`, `rx_counters`, `users`, `sessions`, and `audit_log` are never trimmed; an export of the clinic's data (JSON: patients, prescriptions, items; no assets) is offered before trimming (ARCO, PRD §9) and an audited export action exists under `/settings/clinic`; no encrypted archive is kept; commands: `cargo check --manifest-path persona-sanus/Cargo.toml`
- [x] 3. Add operational backups — requirements: an encrypted daily backup of the SQLite file via `VACUUM INTO` (WAL-consistent snapshot, never a raw file copy) date-stamped to a host bind mount outside the `persona-data` volume (`docker-compose.yml` adds the mount), encrypted with a server-held key (`age` or equivalent, custody documented in the runbook) meeting RPO ≤ 24 h and RTO ≤ 4 h; the daily job also backs up the MinIO bucket (same cadence, via the S3 client or `mc mirror`) because `template_version_assets` pins objects — a DB-only backup breaks reprints; `docker-compose.yml` healthchecks and restart policy verified; TLS termination and secret handling documented as external prerequisites; commands: `python3 .blocks/persona-docker-verify.py --dir . --port 8080`
- [ ] 4. Close the pre-release update-channel criterion — requirements: record 35-AI's passing manifest verification and staging probe and desktop compile result. Do not require platform signing credentials, public release artifacts, or the native installer apply/rollback proof from 79-CA. Commands: `caveman-blocks run update-channel-verify --repo . --port 8092`
- [ ] 5. Close pre-release operations and acceptance evidence — requirements: keep the runbook's deployment, backup/restore, custody, retention/legal and incident instructions; attach 34-AH's Compose/TLS and es-EC results and reference 68-BP's current prescription verification. The production signed-update row in PRD §12 stays unchecked pending 79-CA; do not treat historical evidence as a new pass. Commands: `caveman-blocks run persona-docker-verify --dir . --port 8080`

## 2. No-go

*What this spec MUST NOT do, even if convenient. Never touch anything listed here.*

- No billing-driven trimming (`locked`/`canceled` restrictions, `data_grace_ends_at` set at lock) — v1.1 only (FR-069).
- No Linux desktop target; no horizontal scaling or external database.
- Do not delete audit rows before the 5-year window; no trim of the first 3 months of clinic data.
- Do not enroll platform publisher accounts, provision production release keys or certificates, or claim a distribution pass here. Those actions belong to 79-CA.
- No unit tests; no comments in any code.
- No rich-text, WYSIWYG, or contenteditable editor (PRD D-21): all text entry stays plain forms and inputs (`src/forms.rs`), online and offline; no editor dependency, no HTML anywhere.

## 3. Testing criteria

*Observable proof the spec is complete. Every box checked = spec done.*

- [x] `python3 .blocks/persona-smoke.py --dir persona-sanus --port 8091` passes (fmt, check, clippy, release build, auth probe)
- [x] `python3 .blocks/persona-docker-verify.py --dir . --port 8080` passes (compose build, boot, health, auth persistence)
- [x] objective 2: with fixture rows past `data_grace_ends_at`, running the trim deletes only rows created after `server_retention_until` (`python3 .blocks/sqlite-schema-check.py --db <booted-db> --query "select min(created_at) from prescriptions"` → ≥ `server_retention_until`) and writes an audit row; the export action produces the clinic's data before deletion
- [x] objective 1: jobs are idempotent — running each twice changes nothing beyond one audit row per run; stale `pending` assets are removed after one hour
- [ ] objective 4: 35-AI records passing local tests for bad-signature refusal, HTTPS policy, digest validation, rollout and staging. Blocked by the open 35-AI probe gate.
- [ ] objective 5: reference 34-AH's verified outcomes and 68-BP's cutover evidence in this spec. Blocked by 34-AH. The 2026-11-20 acceptance walk is historical; 79-CA independently owns the unchecked signed-update criterion.
- [ ] every objective in section 1 is checked

## 4. Divergences

*Process and tracking-file rules: see `AGENTS.md` (§ Spec-Driven Development).
Summary: when reality diverges from the spec, append a numbered entry below;
leave the matching testing-criteria `- [ ]` unchecked and note the divergence
inline next to it. Open divergences owned by a later spec also get a tracking
file in `specs/divergences/`.*

- [x] every divergence found is appended below (or the section reads "None.")

*Entry format (one numbered item per divergence):*

1. <what diverged and its current state> — <why it could not be done as written, citing the No-go rule or spec that blocks it> (Verified <date>: <N> fix attempts — <attempt 1>, <attempt 2>, <attempt 3> — all fenced by <constraint>; <impact> is deferred to <later spec> by design, not a defect.)

### Divergences

1. **Transferred to final distribution:** signed macOS DMG and Windows MSI and real staged-apply/rollback proof were not available in the 2026-11-13 environment (no release credentials; no fix attempted). 79-CA owns the outstanding evidence; 35-AI owns the credential-free channel probe. Missing publisher credentials no longer block 13-M.
2. Backup file safety (objective 3) — RESOLVED 2026-11-20: the daily backup now writes a unique plaintext temp file (mode `0600`) in a `0700` `$BACKUP_DIR`, encrypts to a unique temp file, syncs, and atomically renames to `app-YYYYMMDD.db.age`, so a previous good copy is never truncated; a guard wipes the plaintext on success and graceful failure (including `age` spawn failure), and the next run sweeps stale `*.db`/`*.db.tmp`/`*.age.tmp` files, zeroes them, and fails with an actionable `audit_log` error before proceeding. Failure-path proof: `python3 .blocks/backup-verify.py --dir . --port 8080` exits 0 with all checks true (`dir_mode_0700`, `file_mode_0600`, `happy_decrypts`, `atomic_rename_always_valid`, `second_backup_decrypts`, `age_absent_no_plain`, `age_absent_audits_error` (`{"error":"No such file or directory (os error 2)"}`), `stale_swept`, `stale_audits_actionable`, `stale_second_run_succeeds`) — run 2026-11-20 with host ports remapped via a temporary compose override (8081/9002/9003) because a sibling worker's stack held 9000; the port argument does not affect the backup checks, which run inside the container; `python3 .blocks/persona-docker-verify.py --dir . --port 8080` exits 0; `cargo check --manifest-path persona-sanus/Cargo.toml` exits 0. Tracking file `specs/divergences/13-M-backup-file-safety.md` deleted after this entry.

2. Stale pending asset cleanup in `src/jobs.rs` (`cleanup_stale_assets`) was fixed and CLEARED 2026-11-20 (was `specs/divergences/13-M-stale-asset-cleanup.md`, now deleted): storage failure leaves the row `pending` with an `asset_cleanup_failed` audit (asset id, object key, bounded error) and retries next tick; storage success wraps `hard_delete_asset` + `asset_cleanup` audit in one `db::immediate_transaction`; storage not configured skips with `asset_cleanup_skipped` (`reason: storage_not_configured`, documented in `context/runbook.md`); every run writes one summary `asset_cleanup` row with `deleted`/`failed`/`skipped` counts. Evidence: `python3 .blocks/stale-asset-probe-native.py --dir . --port 8080 --minio-port 9000` exit 0 with all 11 checks true (success row+object gone with summary `deleted>0`; MinIO stopped keeps row `pending` with failure audit; MinIO restored deletes both; rerun adds only audit rows with zero counts; no-storage run keeps row with skipped audit). Failure injection was MinIO container stop against a native server binary with `JOBS_INTERVAL_SECONDS=5` — the docker `dx build` exceeded 45 min cold, so the native binary was used instead. Objective 1 and its criterion are `[x]`.
3. **Tracker merge (2026-11-20):** the deleted Compose configuration and es-EC trackers were absorbed by 34-AH; the deleted update-channel and signed-installers trackers were initially absorbed by 35-AI. Under the revised scope, 34-AH and 35-AI supply evidence for 13-M and 79-CA carries the signed release proof. The completion checks remain unchecked until their respective evidence passes.

---

*Housekeeping: once a spec is fully done with no open divergences, move its
file to `specs/done/` (e.g. `specs/done/13-M-ops-and-release.md`).
Specs with open divergences stay in `specs/` next to `TEMPLATE.md` until the
tracking file is cleared.*
