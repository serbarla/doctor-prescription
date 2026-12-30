# intermed.ec production deployment

Target: the owner's eHost VPS (1 vCore, 2 GB RAM, 40 GB SSD, 2 TB transfer) and existing `intermed.ec` domain. This is one web writer, SQLite and private MinIO on the same host. Caddy terminates HTTPS. GitHub builds; the VPS never builds. This procedure **replaces the source-build launch command in [runbook §1](../context/runbook.md#1-deploy) and the rebuild advice in §7 for this VPS**. The runbook's security, backup, administrator recovery and legal rules still apply.

## 1. Inventory and approval

From the eHost console, verify the public IPs, SSH port and your out-of-band recovery access. On the host, inspect the OS and architecture, rootful Docker Engine and Compose, current workloads and firewall, mounts and volumes. Do not install or start anything until you know what already owns the ports and data.

```sh
cat /etc/os-release
uname -m
sudo docker version
sudo docker compose version
sudo docker ps -a --format '{{.Names}} {{.Ports}} {{.Image}}'
sudo docker volume ls
sudo ss -lntup
lsblk -o NAME,TYPE,FSTYPE,SIZE,MOUNTPOINTS
free -h
df -hT
for host in intermed.ec assets.intermed.ec; do
  dig +short "$host" A
  dig +short "$host" AAAA
done
dig +short intermed.ec NS
dig +short intermed.ec MX
```

Confirm Docker and `/var/backups/intermed` are on encrypted storage, including any swap. Provider-managed encryption needs provider evidence; `lsblk` alone does not prove it. Review present website, DNS and email records with the owner. Save the exact original apex/asset values and TTLs privately. Stop if another workload owns 80/443, the domain, or either data volume until the owner approves a migration. Obtain approval for the maintenance window, DNS change, recovery destination, retention, key custody and synthetic test traffic. No clinical traffic before §6 and [runbook §5](../context/runbook.md#5-retention-and-legal-prerequisites) pass.

## 2. One-time host installation

Use a supported Linux LTS host. Install current patched rootful Docker Engine (28+; older releases do not reliably isolate loopback publishes), Compose **5.8.1**, Caddy **2.11.9**, Bash 5, Node **22**, `varlock@1.26.0`, `age`, `restic` (0.17+), `sqlite3`, `jq`, GNU coreutils, `curl`, `flock`, `openssl` and OpenSSH from verified packages or upstream releases. Install Node and Varlock system-wide, reachable in `/usr/local/bin:/usr/bin:/bin`, not by sourcing an interactive profile. For example, after installing Node 22 system-wide:

```sh
sudo npm install --global varlock@1.26.0
sudo env -i PATH=/usr/local/bin:/usr/bin:/bin node --version
sudo env -i PATH=/usr/local/bin:/usr/bin:/bin varlock --version
```

From a **reviewed commit** in a trusted workspace, install the release files, not the repository or an upload from CI. For upgrades, disable and lock releases per §5 before replacing these files. Keep a private copy of the installed versions for the last two healthy manifests.

```sh
sudo install -d -o root -g root -m 0700 /etc/intermed /etc/intermed/deploy /etc/intermed/state /etc/intermed/docker /var/backups/intermed
sudo install -o root -g root -m 0644 .env.schema docker-compose.yml /etc/intermed/
sudo install -o root -g root -m 0644 deploy/Caddyfile deploy/compose.production.yml /etc/intermed/deploy/
sudo install -o root -g root -m 0700 deploy/release.sh /etc/intermed/deploy/
sudo caddy validate --config /etc/intermed/deploy/Caddyfile --adapter caddyfile
sudo install -o root -g root -m 0644 deploy/Caddyfile /etc/caddy/Caddyfile
```

The Caddy service needs a directory and private admin socket. For the standard `caddy.service`, use `sudo systemctl edit caddy`:

```ini
[Service]
RuntimeDirectory=caddy
RuntimeDirectoryMode=0750
ExecReload=
ExecReload=/usr/bin/caddy reload --config /etc/caddy/Caddyfile --adapter caddyfile --address unix//run/caddy/admin.sock
```

After checking the unit, firewall and DNS approval, run `sudo systemctl daemon-reload` and `sudo systemctl restart caddy`. Restrict ingress to the approved SSH port and TCP 80/443. Leave 8080/9000 on loopback only; never publish 9001. The Caddyfile serves only signed `GET` requests for the app's object paths on `assets.intermed.ec`; it forwards the original host, path and query and lets MinIO verify the signature. Keep `persona-assets` private; never apply an anonymous policy. Do not enable request logging on either host.

### Production settings and storage identity

Run the `install /dev/null` commands only for new files; they truncate existing files. Edit as root in a private session without recording output. Do not log the settings, Compose JSON, Docker container configuration, signed URLs, codes or cookies.

```sh
sudo install -o root -g root -m 0600 /dev/null /etc/intermed/production.env
sudoedit /etc/intermed/production.env
```

```dotenv
PERSONA_ENV=production
PUBLIC_BASE_URL=https://intermed.ec
PERSONA_COOKIE_SECURE=true
PERSONA_WEB_ORIGINS=https://intermed.ec
PERSONA_TRUSTED_PROXY_CIDRS=
ASSETS_PUBLIC_ENDPOINT=https://assets.intermed.ec
ASSETS_ACCESS_KEY_ID=
ASSETS_SECRET_ACCESS_KEY=
BACKUP_AGE_RECIPIENT=
PERSONA_BACKUP_DIR=/var/backups/intermed
RETENTION_TRIM_ENABLED=true
JOBS_INTERVAL_SECONDS=3600
BACKUP_INTERVAL_SECONDS=86400
```

- Fill every blank. Verify the Caddy-to-app TCP peer by observing a synthetic request on the actual production Compose bridge, with `tcpdump -ni <verified-bridge> -c 3 'tcp dst port 8080 and tcp[tcpflags] & tcp-syn != 0'`. Use that IPv4 address with `/32`. On a confirmed new host, pre-create the stable bridge with `sudo docker network create --label com.docker.compose.project=doctor-prescriptions --label com.docker.compose.network=default doctor-prescriptions_default`. Measure with a disposable HTTP container attached to that bridge and published to `127.0.0.1:8080`; remove the container only, not the bridge. A mismatch requires operator review, not a guessed subnet. Caddy overwrites untrusted forwarded headers; do not configure trusted upstreams without reviewing the ingress topology.
- New installations: generate the access ID with `openssl rand -hex 16` and the secret separately with `openssl rand -hex 32`. Store both privately. Reuse strong existing credentials on upgrades. The parser allows letters, digits and `_+=.@/~-` in existing identifiers and passwords; rotate other formats in an approved maintenance window. It rejects default credentials, blank or duplicate entries, and shell expressions. It never sources the file.
- On a trusted offline Mac outside the checkout, install `age` with `brew install age` if needed. Generate an X25519 identity with `age-keygen -pq=false -o intermed-backup.key` on age 1.4+ (`age-keygen -o intermed-backup.key` on older X25519-default versions). Copy only the public `age1…` recipient to the VPS. Keep the identity offline and retain older identities until their last backup expires.
- Verify the existing `doctor-prescriptions_persona-data` and `doctor-prescriptions_assets-data` volumes by inspecting their labels, creation times, mountpoints and the services that attach them. Compare with the reviewed pre-existing stack and a known restorable backup. If names or identity differ, stop for operator review; do not substitute new empty volumes. On a confirmed **new** VPS, explicitly create the two volumes with `sudo docker volume create doctor-prescriptions_persona-data` and `sudo docker volume create doctor-prescriptions_assets-data`.
- Record the output of `sudo /etc/intermed/deploy/release.sh --volume-fingerprint` after verifying both volumes. Create private root-owned `/etc/intermed/host.json` with `architecture` (`amd64` or `arm64`), `proxy_cidr` (verified `/32`), `volume_fingerprint` (recorded SHA-256), `minimum_free_kib` (measured threshold from §6), and `restore_verified_epoch` (actual isolated restore completion time, `date +%s`). The last value expires after 90 days. Do not stamp a restore that did not happen. The command checks these values, backup freshness, and the active Caddy config before stopping the writer.

The fixed project is `doctor-prescriptions`; the base file is unchanged for developers. The launcher uses schema-only `varlock load`, then `varlock run` before Compose `config --quiet` and `up -d --no-build --pull never`, with both installed Compose files and `--env-file /dev/null`. Only explicit service environment entries reach containers. No checkout `.env` is read. The app release label must match the installed schema, base/production Compose files, Caddyfile and command byte-for-byte. Compare with the published app image's `ec.intermed.config` label without inspecting its environment:

```sh
cat .env.schema docker-compose.yml deploy/compose.production.yml deploy/Caddyfile deploy/release.sh | sha256sum
```

### GitHub and SSH

Require the `Production preflight` GitHub Actions check on pull requests to `master`. The check cannot publish packages or deploy. Keep repository Actions variable `VPS_DEPLOY_ENABLED` unset during bootstrap: protected `master` pushes can publish tested images but skip SSH deployment. Set it to `true` only after operator cutover approval; the host disable marker is a separate safeguard.

Protect `master` with blocking checks/review and no force pushes. Create Environment `production` restricted to branch `master`. Confirm private GHCR package visibility and Actions access for `serbarla/doctor-prescription` for both images. Set repository Actions variable `VPS_ARCH` to the verified `amd64` or `arm64`; the workflow refuses any other value. Use the automatic `GITHUB_TOKEN` (`contents: read`, `packages: write` only in the build/publish job). The deploy job has no registry write permission. Subscribe to failed workflow notifications for the repository.

| Production environment secret | Value |
|---|---|
| `VPS_HOST` | Verified public VPS IP or SSH DNS name. |
| `VPS_PORT` | Actual SSH port, normally `22`. |
| `VPS_USER` | Restricted deployment account, normally `deploy`. |
| `VPS_SSH_KEY` | Dedicated private deployment key. |
| `VPS_KNOWN_HOSTS` | One corresponding server host key entry independently verified in the eHost console. Use `[host]:port` on a nonstandard port. |

Create an account without usable password, interactive keys or groups such as `docker` or `sudo`. On a Linux LTS host with shadow-utils, for a **new** account:

```sh
sudo useradd --create-home --shell /bin/sh deploy
sudo passwd -l deploy
sudo chown root:root /home/deploy
sudo chmod 0755 /home/deploy
sudo install -d -o root -g root -m 0755 /home/deploy/.ssh
sudo install -o root -g root -m 0644 /dev/null /home/deploy/.ssh/authorized_keys
```

Confirm SSH allows locked-password accounts with public keys under your PAM configuration. Allow only public-key authentication for this user; disable forwarding, tunnels, TTY, user RC and user-controlled environments in `sshd_config`. Add only this root-owned `authorized_keys` entry, replacing the example key:

```text
restrict,command="/usr/bin/sudo -n /etc/intermed/deploy/release.sh --ssh" ssh-ed25519 <DEDICATED_PUBLIC_KEY>
```

Use `sudo visudo -f /etc/sudoers.d/intermed-deploy`:

```sudoers
Cmnd_Alias INTERMED_RELEASE = /etc/intermed/deploy/release.sh --ssh
Defaults!INTERMED_RELEASE env_reset,env_keep += "SSH_ORIGINAL_COMMAND"
deploy ALL=(root) NOPASSWD: INTERMED_RELEASE
```

Run `sudo sshd -t` and `sudo visudo -c` before reloading SSH. From the eHost console get the actual host fingerprint with `sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`. Compare it independently with the entry before setting `VPS_KNOWN_HOSTS`. `ssh-keyscan` alone is not verification. With the deploy key and correct host key, `ssh -T ... id` must fail, not print a user ID. With the wrong host key SSH must refuse before running any command.

On the VPS only, provision a separate GitHub machine account with package **read** rights and a classic token scoped to `read:packages`, no write scope. From a private root terminal, import it on stdin with `docker --config /etc/intermed/docker login ghcr.io --username <reader> --password-stdin`; set `chmod 0600 /etc/intermed/docker/config.json`. Confirm read access on both packages and review effective grants for lack of write access. Do not put that token, production settings or age identity in GitHub Actions. Protect the Caddy socket, Docker socket, registry file and volume paths from `deploy`.

### DNS cutover

After approval and after confirming the authoritative zone, set `A` for `@` and `assets` to the verified IPv4 at the authoritative provider (eHost only if it serves the zone). Preserve unrelated records, especially MX and mail-related TXT/CNAME. Keep or add `AAAA` only if this host actually serves those addresses. Confirm inbound TCP 80/443 and verify `dig +short intermed.ec A` and `dig +short assets.intermed.ec A`, both `AAAA` answers, HTTP redirects and trusted TLS from an independent network. Automatic certificate issuance needs the real DNS and ingress to work. For DNS rollback restore the saved records and TTLs at the same authoritative provider; DNS caches can keep either address until expiry.

## 3. Off-host backup setup

Use a dedicated, encrypted off-host restic repository approved by the owner, preferably append-only for the VPS writer with a separate retention administrator. Use pinned SSH trust for SFTP or verified HTTPS. Put the repository URI and repository password in `/etc/intermed/restic.repository` and `/etc/intermed/restic.password`, root-owned mode `0600`; use SSH credentials with no shell and no unrelated access. Initialize with `sudo restic --repository-file /etc/intermed/restic.repository --password-file /etc/intermed/restic.password init` for a new repository only. The restic credential allows storing ciphertext; the separate offline age identity is required to read clinical contents.

[Runbook §2](../context/runbook.md#2-backups) covers the app's daily SQLite snapshot and raw MinIO mirror. Use the `backup_daily` success audit event to select the completed **matching pair**, not a temp file or an in-progress mirror. Configure a root timer that ships the newest completed pair after that event, retries failures within the 24-hour RPO and alerts on missing or stale pairs. Do not run another backup of the same date while shipping that day's pair. Use the following in the timer job or private terminal (`DAY` is the confirmed snapshot's `YYYYMMDD`, not just today's date):

```sh
set -eu
umask 077
recipient=$(sed -n 's/^BACKUP_AGE_RECIPIENT=//p' /etc/intermed/production.env)
work=$(mktemp -d /var/backups/intermed/.ship.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
set -o pipefail
tar -C /var/backups/intermed -cf - "app-$DAY.db.age" "minio-$DAY" |
  age -r "$recipient" -o "$work/daily.tar.age"
restic --no-cache --repository-file /etc/intermed/restic.repository \
  --password-file /etc/intermed/restic.password backup --tag intermed --tag daily "$work/daily.tar.age"
```

The launcher requires a snapshot tagged `intermed` for this hostname no older than 24 hours. For an empty first installation, seed this check using a verified, age-encrypted synthetic backup and isolated restore on the target before deploying. It is not evidence of a production-data backup. Never tag an unverified empty placeholder or an incomplete pair. No unattended code deletes a backup repository or any live volume.

Before a migration fingerprint or storage configuration changes, the launcher stops the writer, takes a WAL-consistent SQLite backup, mirrors the objects while nothing is writing to MinIO, age-encrypts the bundle and uploads it off-host. It will not start the new writer if any step fails. Only the then-current live writer and backup helper may have write credentials; no other MinIO clients may mutate the bucket during checkpoint. Verify the checkpoint snapshot ID in root-only state. A hard kill may leave `.precutover.*` or `.ship.*` on encrypted storage: with releases disabled verify no task still owns the directory, then remove or quarantine staging material under the approved policy. Never send staging paths or raw mirrors to unencrypted destinations.

## 4. Unattended releases

A push to protected `master` builds and tests on matching GitHub-hosted Linux. Publication tags lookup by full SHA; deploy uses the exact tested digests. Unchanged MinIO uses the same digest and is not recreated on routine app releases. Production jobs queue without cancelling cutover. Recheck the live `master` head just before SSH; skip superseded runs. The host locks, validates both fixed references, compares image architecture, source revision and installed configuration, checks free space before and after pulls, and preserves existing volumes. Migrations run inside the one writer on boot. GitHub reports pass/fail, revision and digests. The launcher waits for Docker health and TLS `/health` with the expected response on both the local proxy and public DNS path. No interactive host command runs on normal pushes.

After an approved first live push, observe the GitHub deployment summary. `curl -fsS https://intermed.ec/health` must report `ok: true`, `foreign_keys: true`, `journal_mode: wal`. Record only status, digests, timing and run link. Verify secure session flags, rendered signed image, rejected tampered URL and PDF QR target from an independent client with synthetic data. Observe a second app release and restart; SQLite, objects and the MinIO container must persist. Test that a pre-existing client-supplied forwarding header cannot sidestep the app's per-client limiter. Do not record PHI, login details, signed URLs, cookies or verification codes.

## 5. Disable, rotate or recover

Disable unattended releases before infrastructure or credential maintenance, without stopping the current release:

```sh
sudo flock /etc/intermed/state/lock install -m 0600 /dev/null /etc/intermed/state/disabled
```

An operator holds the same lock for changes to the installed files, protected configuration, volumes or Caddy; leave the marker set across separate commands. After verifying configuration and when ready to resume, remove only the `disabled` marker under the lock. For an emergency lockout, also revoke the authorized key and GitHub environment secret; never interrupt an active cutover to rotate credentials. To rotate the SSH key, install and verify the new restricted key first, replace the GitHub secret, then remove the old key. For host key rotation verify the new key in the provider console before updating both host trust and `VPS_KNOWN_HOSTS`. For registry rotation verify the new read-only token and replace the private Docker login, then revoke the old token. For storage credential rotation install both new values together; the next approved release checkpoints using the old running MinIO credentials before changing both services. Existing presigned URLs expire or must be refreshed. For age rotation install the new public recipient and test a decrypt into isolated storage before retiring any old identity.

If preflight or pull fails, the running containers stay untouched. A failed candidate has no restart loop: it starts with restart disabled and gets `unless-stopped` only after health passes. On failure the host restores the previous writer only when the migration fingerprint, installed configuration, settings and existing healthy storage match. Otherwise it leaves the writer stopped and retains `state/pending` and a sanitized stage in `state/failed`. A terminated or crashed transaction with a pending marker requires operator recovery, even if the writer is now healthy. Don't retry by clearing pending or restarting blindly. If the operator is unsure whether migration changed data, treat it as incompatible. No automatic path restores data.

**Compatible manual rollback:** With deploy disabled, read `/etc/intermed/state/previous` privately. Confirm the old/current migration fingerprint, MinIO identity and configuration match, check a current checkpoint, and confirm backward compatibility of the application data. Preserve the two referenced images locally and in private GHCR. Block pushes during the maintenance window, clear only the disable marker under the lock, and run the reviewed operator command with the first three fields of the chosen manifest:

```sh
sudo /etc/intermed/deploy/release.sh --operator-deploy "$REV" "$APP_REPO_DIGEST" "$MINIO_REPO_DIGEST"
```

Verify public health, synthetic sign-in and an existing issued prescription with an image. A first release has no previous image. Do not claim rollback success without these observations.

**Interrupted or incompatible release:** Keep the public site in maintenance and block `/admin` per [runbook §1](../context/runbook.md#platform-administrator-setup-and-recovery). Acquire the host lock and stop the writer; confirm no container can restart on the live SQLite volume. Preserve the current DB (including WAL/SHM), MinIO volume, pending record, previous/healthy manifests and diagnostics on encrypted storage. Select the last valid checkpoint (or matching daily pair), never unrelated SQLite and object dates. Restore the selected restic snapshot to an empty encrypted scratch directory with `restic restore "$SNAPSHOT" --target "$SCRATCH"` using the protected repository options. Move the ciphertext to a trusted offline recovery station and decrypt the outer archive and inner SQLite snapshot with `age -d -i intermed-backup.key`. Extract only reviewed bundle members on encrypted storage. Run `sqlite3 -readonly "$RESTORED_DB" 'PRAGMA integrity_check;'` (must return `ok`). In a **separate disposable Compose project and volumes**, restore to an empty `persona-assets` bucket using `mc mirror "$OBJECTS" recovery/persona-assets` with an isolated authenticated alias; never set an anonymous policy. Use the recorded compatible image digests; restore the DB before any writer starts. Verify sign-in, issued PDF and linked object access. Document snapshot age and elapsed restore time.

Only after isolated validation and owner approval, with both production services stopped, quarantine the original volume contents on encrypted storage. Copy the verified SQLite DB and the recovered MinIO **storage directory from the isolated MinIO instance stopped on the target MinIO version** into their original empty volume mountpoints, with their required ownership. Do not carry over WAL/SHM from the failed release. Do not delete or recreate the production volume identities. Install and verify the compatible reviewed host config. Archive `pending` under the lock, then use the verified restored image tuple with `--operator-recovered` instead of `--operator-deploy` after clearing the disable marker. It skips the pre-cutover checkpoint because the operator already preserved and restored an explicit pair. With no previous release, retain failed data for review and follow the same recovery procedure for a known clean or restored pair. Follow the runbook's platform credential recovery before reopening `/admin`. Re-enable traffic and unattended deploys only after independent verification.

## 6. Capacity and verification before clinical use

Run the representative synthetic workload on the verified plan: concurrent sign-ins, image upload/download, PDF issue/download, daily backup and a migration checkpoint. Use `docker stats`, `free -h`, `df -k`, storage usage, host OOM events, interface byte counters and health timings. Record peak memory including Caddy and backup, disk high-water mark during digest pulls and snapshot staging, estimated transfer against 2 TB, app restart downtime and checkpoint downtime. Set `minimum_free_kib` above measured extra peak space plus growth cushion on both Docker and backup mounts. Preserve at least the last healthy and previous app/MinIO digests and keep the matching source/install files. Bound container logs at 10 MiB × 3 per service; apply host journal quotas and omit request logs. Review usage periodically and remove only explicitly identified unreferenced images after checking both manifests; never run global pruning on this host. Set owner-approved local/off-host retention and legal hold, back up both components, and test isolated restores against **RPO ≤ 24 h, RTO ≤ 4 h**. A plan that fails these measurements is not ready; do not drop storage or backups to fit it.

Use an isolated local Docker VM or GitHub-hosted runner, not the VPS. Required tooling matches CI: Docker Compose 5.8.1, Caddy 2.11.9, queue-aware `kjanat/actionlint` 1.17.1, Node 22, Varlock 1.26.0, Python 3 and age. The Blocks runner is built from `caveman-ai/blocks` commit `f7210f72f439c416db274520a7cffdaf9a935478` (0.1.0-rc.5) with only the hardcoded runner deadline extended from 10 to 50 minutes for cold builds. Follow the verified archive, patch and Go build steps in [the workflow](../.github/workflows/deploy.yml) for a local cold gate. On an isolated host with free loopback port 8080:

```sh
caveman-blocks run deploy-verify --dir .
```

For settings, workflow, Caddy and rendered Compose checks without starting Docker services: `caveman-blocks run deploy-verify --dir . --preflight-only`. The full gate invokes the existing probe on a unique project with synthetic data; its test volumes are disposable. Never point the probe at the VPS. In a disposable infrastructure drill, run one real release twice, then test bad digest pull, insufficient measured disk, hard interruption, unhealthy first boot, unhealthy compatible release and migration mismatch. Compare writer counts, MinIO IDs, private pending/healthy markers and preserved synthetic data. Run the isolated restore above. Exercise feature branch, PR, failed `master`, rapid passing `master`, stale rerun and unauthorized SSH in an isolated GitHub environment. Keep checks in spec 81-CC open until their evidence is recorded.
