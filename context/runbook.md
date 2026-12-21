# intermed.ec — Runbook

| Field | Value |
|---|---|
| Source | `context/PRD.md` §9, §11 (M3–M5), §12; `context/architecture.md` §13–§14, §18 |
| Specs | 13-M (operations), 35-AI (local update probe), [79-CA](../specs/79-CA-final-distribution-and-signing.md) (final distribution), [68-BP](../specs/done/68-BP-online-first-prescriptions.md) (prescription cutover and acceptance) |

## 1. Deploy

From the repository root, install `npm install -g varlock@1.26.0` on the deployment host (Node 22). Use a clean deployment shell with only the actual target exports from protected storage. Do not set Varlock overrides or Compose control variables. Never deploy `development` or `staging`: both enable a shared password-only administrator for isolated synthetic data.

Export `PUBLIC_BASE_URL` and `ASSETS_PUBLIC_ENDPOINT` as browser-reachable HTTPS DNS bases, `PERSONA_COOKIE_SECURE=true`, unique `ASSETS_ACCESS_KEY_ID` and `ASSETS_SECRET_ACCESS_KEY` (at least 3 and 8 non-whitespace characters respectively), and the public `BACKUP_AGE_RECIPIENT`. Keep the private key offline. Set `PERSONA_BACKUP_DIR` per §2. Check DNS, TLS and key custody separately. Never log the environment or rendered Compose configuration. Filesystem and process access can expose plaintext even with Varlock redaction.

Immediately before deployment, force production for both validation and launch. Explicit schema-only loading uses exported target values, not local files. Compose reads the validated process environment and its own defaults, not `.env`. Keep service allowlists in `docker-compose.yml`; never bulk-inject secrets. Each `run` revalidates. A passing example or synthetic gate does not validate this host.

```sh
export PERSONA_ENV=production
test "$(varlock --version)" = 1.26.0 &&
varlock load -p .env.schema --agent >/dev/null 2>&1 &&
varlock run -p .env.schema --inject vars -- docker compose --env-file /dev/null -f docker-compose.yml config --quiet &&
varlock run -p .env.schema --inject vars -- docker compose --env-file /dev/null -f docker-compose.yml up -d --build &&
curl -sf http://127.0.0.1:8080/health
```

Expected health body: `{"ok":true,"foreign_keys":true,"journal_mode":"wal"}`. The `persona-sanus` service has `restart: unless-stopped` and a 5 s healthcheck; `minio` gates startup on its own healthcheck. Embedded Diesel migrations run at boot before any request is served; a migration failure aborts startup. No manual migration step.

Bare Compose bypasses preflight and can substitute development credentials. Rust release startup checks are narrower than preflight. Keep MinIO on loopback. Terminate TLS at Caddy/Nginx and route the public app and asset hosts to `:8080` and `127.0.0.1:9000` respectively. Keep the console on `127.0.0.1:9001` admin-only.

External prerequisites (not provided by this repo): TLS termination in front of the app (Caddy/Nginx) with `PERSONA_COOKIE_SECURE=1` once HTTPS is live, and host-level disk encryption for the Docker volumes.
Proxy topology: when the external TLS terminator forwards to the app, set `PERSONA_TRUSTED_PROXY_CIDRS` to its source CIDR (e.g. the compose network subnet covering the proxy container). Rate limits (`AUTH_RATE_LIMIT_PER_MINUTE`, `VERIFY_RATE_LIMIT_PER_MINUTE`) then key by the rightmost untrusted `X-Forwarded-For` value. Leave the variable empty for direct-to-app deployments so forwarded headers are ignored and the socket peer is the bucket key. Compose ships no proxy today, so the variable stays empty in Compose.

### Platform administrator setup and recovery

After the service is healthy, run `docker compose exec persona-sanus /app/persona-sanus --platform-admin-setup` in a private interactive terminal on the deployment host. Use the validated production Compose context from §1. Do not disable TTY allocation or pipe, redirect, screenshot, record, or log the output. Never run either operator command from an unattended job. The code is printed once and expires in 15 minutes. Running the same command again before activation invalidates the previous code and any pending enrollment.

Visit the production HTTPS `/admin/setup` page and submit the code in the form. Enroll the account email, a unique password and a TOTP authenticator. Setup does not sign the account in. Wait for a fresh authenticator code before signing in at `/admin/login`; the code used for enrollment cannot be replayed. Regular clinic and patient registration continues before and after activation.

If platform credentials are lost or compromised, run `docker compose exec persona-sanus /app/persona-sanus --platform-admin-recover` with the same terminal precautions. This immediately locks the existing account and revokes its sessions and pending challenges. Redeem the recovery code at `/admin/setup` to replace its password and authenticator; the email and platform identity do not change. An expired code leaves the account locked. Reissue recovery to invalidate the previous code and complete enrollment. Do not use the clinic MFA recovery command for platform administration.

Before restoring an older snapshot, block external access to `/admin` and `/admin/*` at the HTTPS proxy. Start the service on the restored database and immediately reissue platform recovery before exposing those routes. Complete recovery before reopening access. If the snapshot predates initial activation, the recovery command refuses; keep the routes blocked while issuing and completing first-account setup through a private HTTPS path. A snapshot can otherwise resurrect previously revoked credentials or sessions.

## 2. Backups

The in-process scheduler runs the daily backup job (`BACKUP_INTERVAL_SECONDS`, default 86400):

- `VACUUM INTO` writes a WAL-consistent snapshot to a unique temp file inside `$BACKUP_DIR` (`.app-YYYYMMDD-HHMMSS-<pid>-<id>.db.tmp`, mode `0600`), encrypts it with `age` to a unique temp file (mode `0600`), syncs it, then atomically renames it to `$BACKUP_DIR/app-YYYYMMDD.db.age`. A previous successful `.db.age` is never truncated before the replacement is complete. The compose file bind-mounts a host directory outside the `persona-data` volume: `${PERSONA_BACKUP_DIR:-./backups}:/backups`.
- `$BACKUP_DIR` is PHI space: the MinIO mirror holds raw clinical images and a snapshot holds the full database. The app creates and tightens the directory to mode `0700` on every backup run and sets every plaintext and encrypted temp file to `0600`; keep the host directory outside any synced or backed-up-as-code directory (git checkout, dotfiles repo, cloud-sync folders), and never commit it. The default `./backups` is excluded by the root `.gitignore` (`/backups/`, `*.db.age`). If you set `PERSONA_BACKUP_DIR` to another path, it carries the same rules: inside the checkout it must satisfy `git check-ignore -v "$PERSONA_BACKUP_DIR"`; outside the repo it still needs mode `0700` and exclusion from host backup/sync tooling.
- The snapshot is encrypted with `age` to `$BACKUP_AGE_RECIPIENT` (an `age1…` recipient). An unset recipient aborts before the snapshot is taken, so no plaintext is written, and the failure is recorded in `audit_log` (`backup_daily`). Plaintext is removed on success and on every graceful failure (`age` spawn or encryption failure, `VACUUM INTO` failure) by a guard that wipes and deletes the temp file. A hard kill (`SIGKILL`, crash, container stop, host reboot) between snapshot and encryption can still leave the temp file until the next backup run: that run zeroes and removes every stale `*.db`/`*.db.tmp` file in `$BACKUP_DIR`, fails with an actionable `audit_log` error naming the removed files, and the following run proceeds. Recovery after a hard kill is therefore: restart the app, confirm the stale-file error in `audit_log`, rerun the backup, and confirm the new `app-*.db.age` decrypts to a valid SQLite file before trusting it.
- The same cadence mirrors the MinIO bucket with `mc mirror` into `$BACKUP_DIR/minio-YYYYMMDD`, one directory per day. A DB-only backup breaks reprints because `template_version_assets` pins objects; the mirror is required, not optional. `mc mirror` does not delete destination objects, so an object removed from the live bucket stays in that day's mirror — stale objects are retained, never deleted — and the mirror only reads the bucket, so it never mutates the live bucket. The `mc` binary in the image is selected per `TARGETARCH` (`amd64`/`arm64`) and verified against MinIO's published SHA-256 at build time.
- RPO ≤ 24 h, RTO ≤ 4 h. Restore: stop the app, decrypt with the age key, place the file at the `DATABASE_URL` path, restart, verify `/health` and a sign-in.

Verify backups: `ls -l backups/` shows the directory as `drwx------` and each `app-*.db.age` as `-rw-------`, with no `*.db`/`*.db.tmp` files left behind; `SELECT action, metadata_json, at FROM audit_log WHERE action = 'backup_daily' ORDER BY at DESC LIMIT 5;` shows `{"path": …, "encrypted": true, "mirror": "…"}` per run. A failed mirror is recorded as a `backup_daily` error naming the stage (`alias`/`mirror`) and carrying the SQLite path, with no `"encrypted": true` success. Treat that audit row as unconfirmed until you test-restore one file. Keep `backups/` out of git and mode-private.

## 3. Key custody

| Key | Where | Notes |
|---|---|---|
| age recipient/key | Host env (`BACKUP_AGE_RECIPIENT`) + offline key copy | The server holds only the recipient. Decryption key stays off the server. |
| MinIO credentials | Compose env (`ASSETS_*`) | Rotate by changing env and recreating the stack. |
| Update manifest signing key | Final distribution: `UPDATE_SIGNING_KEY` in server-side secret storage; `UPDATE_PUBLIC_KEY` on desktop | Use disposable keys in development. Never ship the private key to clients. Distribute the new public key to intended clients before switching the signer. |
| macOS signing and notarization | Apple Developer Program; Developer ID Application certificate and notarization credentials in restricted release storage | Sign the app and DMG, notarize and staple the DMG. An Apple Account alone is not a signing identity. |
| Android upload key | Verified Google Play Console publisher; release upload keystore and recovery material in restricted release storage | Generate the upload key and public certificate in 79-CA. Activate Play App Signing when a separately approved Android app can be registered for distribution; the upload key is not Google's app-signing key. |
| Windows signing | Verified Microsoft Partner Center publisher; publicly trusted Authenticode code-signing certificate or managed signing identity in restricted release storage | Partner Center enrollment by itself does not sign a direct-distribution MSI. Sign and timestamp the MSI with the trusted identity. |

The release owner starts account enrollment, identity verification, and release key or certificate generation only after the prerequisites in 79-CA are complete. Record non-secret status and custody references there; never put credentials or recovery material in the repository or probe logs. This timing does not change infrastructure TLS, backup encryption, or counsel requirements.

## 4. Scheduled jobs

One scheduler runs in the server process. Jobs are idempotent and restart-safe; eligibility derives from row state, there is no job-state table, and every completed run writes one `audit_log` row.

| Job | Cadence | What it does |
|---|---|---|
| Session purge | `JOBS_INTERVAL_SECONDS` (default 3600) | Deletes `sessions` rows with `expires_at < now`. `get_session` still rejects expired sessions on every read. |
| Stale asset cleanup | same | Deletes `assets` rows with `status='pending'` created more than one hour ago, plus their objects. Fail-closed: if the object cannot be deleted, the row stays `pending` and an `asset_cleanup_failed` audit row is written for retry on the next run; if storage is not configured, rows are left untouched with an `asset_cleanup_skipped` audit row per asset (`reason: storage_not_configured`). Every run writes one summary `asset_cleanup` audit row with `deleted`/`failed`/`skipped` counts. |
| Retention trim | same | Legacy default `RETENTION_TRIM_ENABLED=true`. Past `data_grace_ends_at`, targets records created after `server_retention_until`, irrespective of prescription age. It can delete prescriptions, items and codes. Not authorized clinical disposal; see §5. |
| Daily backup | `BACKUP_INTERVAL_SECONDS` (default 86400) | Section 2 above. |

## 5. Retention and legal prerequisites

**Release hold:** use synthetic data only pending [84-CF release evidence](../specs/84-CF-ecuador-prescription-context-alignment.md#how-we-demonstrate-compliance). The actual production trim setting and presence of clinical data have not been checked by this documentation update. If Ops confirms real records, obtain separate immediate authorization to set `RETENTION_TRIM_ENABLED=false`, verify the effective setting on the running service without exposing secrets, preserve backups, and reconcile signed-copy availability with the clinic custodian. Restore-test in isolation; do not run trim to test it. A clinic export is audited but neither prevents deletion nor proves receipt or custody.

**Approved custody target (not implemented):** The designated clinic custodian indexes the signed copy by practice, prescription date and number, verifies signed evidence on filing and retrieval, and maintains restricted inspection access for five years from the prescription date regardless of trial or billing. Honor holds and document approval and evidence of disposal. Test recovery in isolation; on exit reconcile inventory, receipt and retrieval at the successor archive. Keep paper provision, loss/alteration, void and contingency registers; use approved independent paper stock and numbering during outages, not app draft printouts. Reconcile the series without recycling or backdating numbers. Verify handoff, signed-copy filing and inspection with the custodian. Pharmacy dispensing retention, local caches, drafts, audit and backups are separate. Review incident detection, escalation and applicable notification with the privacy owner. Do not publish a compliance claim from this runbook.

### Patient ARCO export

1. Verify the requester's identity and authority outside the application under the clinic's approved procedure. Confirm the correct patient and request scope. The app does not verify the requester or fulfill a legal request.
2. Reconcile pending or conflicting desktop changes and confirm server acknowledgment before exporting. Open the patient's record as an administrator and choose “Descargar datos del paciente (JSON)”. This is separate from the clinic-wide export.
3. Check the file against the approved scope before release. Schema version 1 contains the selected patient and retained server prescriptions, including acknowledged drafts. An `issuedSnapshot` of `null` means no issued snapshot was retained; the JSON is not a copy of the original PDF. Offline-only changes, deleted records and trimmed data are excluded. Record any gap and escalate it under the clinic's approved procedure; do not reconstruct missing clinical data.
4. Keep the file in approved protected storage and transfer it only to the verified recipient using the clinic's approved secure channel. Track delivery separately. `patient_export` records authorized server release, not a saved file or delivery.

Before production, obtain local counsel sign-off on requester identity and authority, export scope and delivery, and how rights requests interact with custody and holds. Technical verification does not replace that sign-off.

## 6. Updates

Desktop installs check `UPDATE_MANIFEST_URL` at launch. The manifest (`version`, `rolloutPercent`, `url`, `sha256`, `signature`) is served by `GET /api/updates/manifest` and signed with the server-side ed25519 key over `version|rolloutPercent|url|sha256`. The client verifies signature and version before staging, honors the staged rollout bucket, and retains the previous executable (`.prev`). This proves neither installer application nor automatic failed-launch recovery. A bad signature is refused and the running version is untouched. Updates never carry clinical data.

Rollout identity resolves in this order: `PERSONA_DEVICE_ID` when set and non-empty (test override only), otherwise the persisted `device::device_id()`. The client never evaluates a rollout with an empty device id.

Transport is HTTPS-only in release builds: both `UPDATE_MANIFEST_URL` and the manifest `url` must be `https`. The only exception is a debug build with `PERSONA_UPDATE_ALLOW_INSECURE_HTTP=1` and a loopback host (`127.0.0.1`, `::1`, `localhost`); anything else is refused before any network call or filesystem write.

The server serves the installer digest from `UPDATE_MANIFEST_SHA256` (hex SHA-256 of the installer bytes). The client checks the downloaded bytes against the signed digest after download and before any `.new`/`.prev` staging write. Changing the installer always requires updating `UPDATE_MANIFEST_VERSION`, `UPDATE_MANIFEST_DOWNLOAD_URL`, and `UPDATE_MANIFEST_SHA256` together, then restarting the app container.

Keep public rollout at `UPDATE_MANIFEST_ROLLOUT=0` until 79-CA passes. Use 35-AI with disposable keys and an isolated host for development. In 79-CA, serve each signed artifact from its matching platform's controlled HTTPS manifest endpoint. Verify rollout exclusion, bad-signature refusal, successful apply and relaunch, and previous-version recovery after a forced failed launch on macOS and Windows. Record observed versions and signature results in the spec before opening public rollout.

## Desktop PDF actions

Use FileVault on macOS or BitLocker on Windows before storing clinical data on a desktop. The app's local database is not application-encrypted. On a shared device, protect saved files and remove printed pages promptly.

From a signed prescription in the list or A4 preview, choose **Guardar como PDF**, **Abrir PDF**, or **Imprimir**. Save uses the system destination chooser; cancelling does not select a file. Choose a new filename: the app refuses to overwrite an existing file, even if the system chooser offers to replace it. The managed viewer holds the document in memory until it is closed. Printing opens the native print dialog; choose A4 paper. A submitted job is not proof that physical pages printed. The app does not create a temporary PDF for these actions; files explicitly saved by the user remain under the user's control. This is not a claim of secure erasure.

Issue prescriptions online only. If an issue response is lost, reconnect and check the authoritative record or retry the same request. Offline drafts offer the same three actions from A4 preview, not the list. Draft output shows `BORRADOR — NO EMITIDO` and text-only QR and image labels. It has no issued number, issue time, or verification code. Reconnecting uploads the draft; the doctor must still issue it online.

Authorized synced issued records remain available offline within the cache window. When the desktop shows offline, PDF actions use only local inputs. Reconnect for expired records or missing issued-document inputs. A server authorization refusal does not fall back to cached data; contact the clinic administrator. If printing fails, check the configured printer and retry. Native PDF and print verification on supported desktops is tracked in 50-AX and 68-BP.

### 68-BP development cutover

Use matching server and desktop builds with synthetic data. Start the server with `DATABASE_URL` pointing to a new writable SQLite path, and the desktop with `PERSONA_LOCAL_DATA_DIR` pointing to a separate empty directory. Use isolated volumes if testing Compose. Authenticate online and populate the cache before disconnecting. No pre-cutover prescription migration or pending signature replay is required; do not delete or repurpose an existing database, cache, or volume unless it was explicitly selected as disposable.

For a clean development start, stop the old disposable stack. Point the next matching server and desktop launches at unused paths instead of deleting the old stores. Do not reuse a pre-cutover SQLite file, its WAL or SHM sidecars, or the old desktop outbox. Do not use these steps for a normal upgrade or to resolve an unsynced draft.

For the sequential synthetic `rx`, `sync`, and `verify` probes in §3 of 68-BP, set `AUTH_RATE_LIMIT_PER_MINUTE=120` on the disposable server. This prevents fixture setup and MFA from exhausting the shared localhost sign-in budget. The public verification limiter remains enabled and is checked by the `verify` probe. Do not use the probe setting on normal deployments.

## 7. Incidents

- **App down:** `docker compose ps`; `docker compose logs persona-sanus`. Recreate: `docker compose up -d --build`.
- **DB locked errors:** WAL + busy timeout are already configured; sustained lock contention means jobs plus traffic exceed a single SQLite file. Reduce `JOBS_INTERVAL_SECONDS` contention by raising the interval, then restore database from the latest backup if corruption is suspected.
- **MinIO unreachable:** the app still boots; `/api/assets` answers 503. Check `docker compose ps minio` and its healthcheck.
- **Bad update in rollout:** the manifest is the kill switch — set `UPDATE_MANIFEST_ROLLOUT=0` (or sign a manifest pointing at the previous version) and restart the app container. Clients that already staged keep `.prev` for rollback.
- **Suspected trim data loss:** Preserve backups and review per-clinic `retention_trim` audit counts. Restore to an isolated scratch store under the incident procedure, then reconcile available copies and gaps with the clinic custodian. Do not rerun trim or replace production data to test recovery.

## 8. PRD §12 acceptance evidence

Use [68-BP §3](../specs/done/68-BP-online-first-prescriptions.md) for current online-first prescription checks. The evidence below is historical and does not verify the new workflow.

| Criterion in the pre-cutover build | Historical evidence (2026-11-20, release server built by `python3 .blocks/persona-smoke.py --dir persona-sanus --port 8091`, exit 0) |
|---|---|
| Online issued A4 PDF with logo and verification QR | `persona-probe --flow rx`, `--flow templates`, and `pdf-probe` reported `ok: true` with the previous numbering contract |
| Former offline issuance, numbering and reconnect workflow | Historical evidence in specs 07-G, 10-J and 11-K. Replaced by 68-BP; do not use those cases as new acceptance gates |
| 30-day local cache eviction, on-demand regeneration | `sqlite-schema-check` (`retention_days = 30`); `desktop_local.rs` eviction cutoff + regeneration on miss |
| Issued QR verification without PHI | Pre-cutover `persona-probe --flow verify` (`no_phi`), `pdf-probe` (`qr_payload`); the offline draft placeholder is a separate 68-BP check |
| LLM link carries drug name only | `main.rs` `llm_explain_url` (trimmed medication name only, into `clinics.llm_url_template`) |
| Print title `{Patient}-receta-{dd-mm-aaaa}-{Doctor}.pdf` | `pdf-probe` (`rfc5987_filename`) |
| Secretary cannot edit signed; nursing cannot sign; all audited | `persona-probe --flow roles` + `--flow security` (`member_forbidden`, `audit_listed`, `audit_admin_only`); `service.rs` Doctor-only sign + signed-edit guard |
| One 10 MB image; second and oversize rejected; logo free; offline refused | `asset-probe` (`quota_exceeded`, `oversized_rejected`, `logo_excluded_from_quota`) against native server + MinIO |
| Pinned image cannot be deleted | `asset-probe` (`template_publish_pins`, `pinned_delete_refused`) |
| 3-month retention: export offered, trim after 30-day grace | `sqlite-schema-check` (window = creation + 3 months, grace + 30 days); export `/settings/clinic`; trim per `specs/13-M-ops-and-release.md` §3 objective 2 |
| Auto-update only with valid signature, rollback on failure | Unverified end to end. 35-AI owns the local channel probe; 79-CA owns the signed installer gate. PRD §12 stays unchecked until the native proof passes. |
