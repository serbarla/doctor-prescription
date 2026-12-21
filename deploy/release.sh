#!/bin/bash -p
set -euo pipefail
umask 077

base=/etc/intermed
state=$base/state
project=doctor-prescriptions
app_repo=ghcr.io/serbarla/doctor-prescription/persona-sanus
minio_repo=ghcr.io/serbarla/doctor-prescription/minio
keys='PERSONA_ENV PUBLIC_BASE_URL PERSONA_COOKIE_SECURE PERSONA_WEB_ORIGINS PERSONA_TRUSTED_PROXY_CIDRS ASSETS_PUBLIC_ENDPOINT ASSETS_ACCESS_KEY_ID ASSETS_SECRET_ACCESS_KEY BACKUP_AGE_RECIPIENT PERSONA_BACKUP_DIR RETENTION_TRIM_ENABLED JOBS_INTERVAL_SECONDS BACKUP_INTERVAL_SECONDS'
inputs=(.env.schema docker-compose.yml deploy/compose.production.yml deploy/Caddyfile deploy/release.sh)

fail() { printf '%s\n' "$1" >&3; exit 1; }
mode_owner() { stat -c '%a:%u' "$1" 2>/dev/null || stat -f '%Lp:%u' "$1"; }
sha() { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -d ' ' -f 1; }
config_hash() { (cd "$root" && cat "${inputs[@]}") | sha; }
hex() { [[ $1 =~ ^[0-9a-f]{64}$ ]]; }
revision_ok() { [[ $1 =~ ^[0-9a-f]{40}$ ]]; }
refs_ok() { [[ $1 == "$app_repo@sha256:"* && $2 == "$minio_repo@sha256:"* ]] && hex "${1##*:}" && hex "${2##*:}"; }

read_settings() {
    local file=$1 key value line seen=' '
    [[ -f $file && ! -L $file && $(mode_owner "$file") == "600:$EUID" ]] || fail 'Insecure or missing settings file'
    while IFS= read -r line || [[ -n $line ]]; do
        [[ -n $line ]] || continue
        key=${line%%=*} value=${line#*=}
        [[ $line == *=* && $key =~ ^[A-Z_]+$ && " $keys " == *" $key "* && $seen != *" $key "* && -n $value ]] || fail 'Invalid settings entry'
        seen+="$key "
        export "$key=$value"
    done < "$file"
    for key in $keys; do [[ $seen == *" $key "* ]] || fail 'Missing required setting'; done
    [[ $PERSONA_ENV == production && $PUBLIC_BASE_URL == https://intermed.ec && $PERSONA_COOKIE_SECURE == true && $PERSONA_WEB_ORIGINS == https://intermed.ec && $ASSETS_PUBLIC_ENDPOINT == https://assets.intermed.ec ]] || fail 'Production target mismatch'
    [[ $PERSONA_TRUSTED_PROXY_CIDRS =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}/32$ ]] || fail 'Expected one IPv4 Caddy peer /32'
    local octets octet
    IFS=. read -r -a octets <<< "${PERSONA_TRUSTED_PROXY_CIDRS%/*}"
    for octet in "${octets[@]}"; do
        if ! [[ $octet == 0 || $octet != 0* ]] || (( octet > 255 )); then fail 'Invalid Caddy peer address'; fi
    done
    [[ $PERSONA_TRUSTED_PROXY_CIDRS != 0.0.0.0/32 ]] || fail 'Invalid Caddy peer address'
    [[ $ASSETS_ACCESS_KEY_ID =~ ^[[:alnum:]_+=.@/~\-]{3,}$ && $ASSETS_SECRET_ACCESS_KEY =~ ^[[:alnum:]_+=.@/~\-]{8,}$ && $ASSETS_ACCESS_KEY_ID != "$ASSETS_SECRET_ACCESS_KEY" ]] || fail 'Invalid storage credentials'
    [[ $ASSETS_ACCESS_KEY_ID != persona && $ASSETS_ACCESS_KEY_ID != change-me && $ASSETS_SECRET_ACCESS_KEY != persona-secret && $ASSETS_SECRET_ACCESS_KEY != change-me ]] || fail 'Default storage credentials refused'
    [[ $PERSONA_BACKUP_DIR == /* && -d $PERSONA_BACKUP_DIR && ! -L $PERSONA_BACKUP_DIR && $(mode_owner "$PERSONA_BACKUP_DIR") == "700:$EUID" ]] || fail 'Backup directory must be private and absolute'
    [[ $(cd "$PERSONA_BACKUP_DIR" && pwd -P) == "$PERSONA_BACKUP_DIR" && $PERSONA_BACKUP_DIR != "$root" && $PERSONA_BACKUP_DIR != "$root"/* ]] || fail 'Backup directory must be canonical and outside release files'
    age -r "$BACKUP_AGE_RECIPIENT" </dev/null >/dev/null 2>&1 || fail 'Invalid public backup recipient'
}

compose() {
    local -a command=(varlock run -p "$root/.env.schema" --inject vars)
    if [[ $1 == --render ]]; then command+=(--no-redact-stdout); shift; fi
    if [[ $1 == --timed ]]; then command=(timeout -k 15 125 "${command[@]}"); shift; fi
    "${command[@]}" -- docker compose --env-file /dev/null --project-directory "$root" -p "$project" -f "$root/docker-compose.yml" -f "$root/deploy/compose.production.yml" "$@"
}

validate() {
    refs_ok "$INTERMED_APP_IMAGE" "$INTERMED_MINIO_IMAGE" || fail 'Invalid image reference'
    [[ $(varlock --version 2>/dev/null) == 1.26.0 && $(node -p 'process.versions.node.split(".")[0]' 2>/dev/null) == 22 ]] || fail 'Require Node 22 and Varlock 1.26.0'
    varlock load -p "$root/.env.schema" --agent >/dev/null 2>&1 || fail 'Production schema rejected settings'
    compose config --quiet >/dev/null 2>&1 || fail 'Production Compose configuration invalid'
    if [[ ${1:-} == render ]]; then compose --render config --format json 2>/dev/null || fail 'Production Compose render failed'; fi
}

trusted_file() {
    local f=$1 mode
    [[ -f $f && ! -L $f ]] || fail 'Missing or untrusted installed configuration'
    mode=$(mode_owner "$f")
    if [[ ${mode##*:} != 0 ]] || (( (8#${mode%:*} & 022) != 0 )); then fail 'Untrusted installed configuration'; fi
}

volumes() {
    docker volume inspect "${project}_persona-data" "${project}_assets-data" |
        jq -ce 'if length == 2 and all(.[]; .Driver == "local" and .Scope == "local" and ((.Options // {}) == {}) and .CreatedAt != "" and .Mountpoint != "") then . else error("volume identity") end' |
        sha
}

health() {
    local body endpoint
    for endpoint in local public; do
        if [[ $endpoint == local ]]; then
            body=$(curl -qfsS --max-time 8 --resolve intermed.ec:443:127.0.0.1 https://intermed.ec/health 2>/dev/null) || return 1
        else
            body=$(curl -qfsS --max-time 8 https://intermed.ec/health 2>/dev/null) || return 1
        fi
        jq -e '.ok == true and .foreign_keys == true and .journal_mode == "wal"' >/dev/null <<< "$body" || return 1
    done
}

service_id() { docker ps -aq --filter "label=com.docker.compose.project=$project" --filter "label=com.docker.compose.service=$1" --filter 'label=com.docker.compose.oneoff=False'; }
mountpoint() { docker volume inspect --format '{{.Mountpoint}}' "${project}_$1"; }
verify_attachment() {
    local name=$1 expected=$2 attached
    attached=$(docker ps -aq --filter "volume=${project}_$name") || return 1
    [[ $attached == "$expected" && $attached != *$'\n'* ]]
}
image_id() { docker image inspect --format '{{.Id}}' "$1"; }
container_image() { docker inspect --format '{{.Image}}' "$1"; }
is_healthy() { [[ -n $1 && $(docker inspect --format '{{.State.Running}}/{{.State.Health.Status}}' "$1" 2>/dev/null) == true/healthy ]]; }
space() { df -Pk "$1" | awk -v min="$2" 'END {exit !($4 >= min)}'; }
restic_run() { timeout -k 15 900 restic --no-cache --repository-file "$base/restic.repository" --password-file "$base/restic.password" "$@"; }

readiness() {
    local disk now latest config expected loaded
    arch=$(jq -er '.architecture | select(. == "amd64" or . == "arm64")' "$base/host.json") || fail 'Invalid host architecture'
    case $(docker info --format '{{.OSType}}/{{.Architecture}}'):$arch in
        linux/x86_64:amd64|linux/aarch64:arm64) ;;
        *) fail 'Docker architecture mismatch' ;;
    esac
    [[ $(jq -er '.proxy_cidr' "$base/host.json") == "$PERSONA_TRUSTED_PROXY_CIDRS" ]] || fail 'Caddy peer differs from operator-approved address'
    expected=$(volumes) || fail 'Cannot inspect volume identity'
    [[ $(jq -er '.volume_fingerprint' "$base/host.json") == "$expected" ]] || fail 'Volume identity mismatch'
    min_kib=$(jq -er '.minimum_free_kib | select(type == "number" and . >= 1 and . == floor)' "$base/host.json") || fail 'Invalid disk threshold'
    [[ $min_kib =~ ^[1-9][0-9]{0,9}$ ]] || fail 'Invalid disk threshold'
    disk=$(docker info --format '{{.DockerRootDir}}') || fail 'Docker storage location unavailable'
    if ! space "$disk" "$min_kib" || ! space "$PERSONA_BACKUP_DIR" "$min_kib"; then fail 'Insufficient free disk space'; fi
    now=$(date +%s)
    latest=$(jq -er '.restore_verified_epoch | select(type == "number" and . == floor)' "$base/host.json") || fail 'Restore drill not recorded'
    if ! [[ $latest =~ ^[1-9][0-9]{0,11}$ ]] || (( latest > now || now - latest >= 90 * 86400 )); then fail 'Restore drill not current'; fi
    latest=$(restic_run snapshots --host "$(hostname)" --latest 1 --tag intermed --json | jq -er 'map(.time) | max') || fail 'No protected off-host recovery point'
    latest=$(date -d "$latest" +%s) || fail 'Invalid off-host recovery timestamp'
    (( latest <= now && now - latest <= 86400 )) || fail 'Off-host recovery point older than 24 hours'
    config=$(caddy adapt --config "$root/deploy/Caddyfile" --adapter caddyfile 2>/dev/null) || fail 'Installed proxy configuration invalid'
    expected=$(jq -cS . <<< "$config")
    loaded=$(curl -qfsS --max-time 5 --unix-socket /run/caddy/admin.sock http://localhost/config/ | jq -cS .) || fail 'Running proxy configuration unavailable'
    [[ $loaded == "$expected" ]] || fail 'Running proxy configuration differs from reviewed file'
}

quiet_up() {
    compose --timed up -d --no-build --pull never --no-deps --wait --wait-timeout 90 "$1" >/dev/null 2>&1
}

start_app() {
    export INTERMED_APP_RESTART=no
    quiet_up persona-sanus && is_healthy "$(service_id persona-sanus)" && health
}

wait_for_health() {
    local attempt
    for ((attempt = 0; attempt < 18; attempt++)); do
        if is_healthy "$1"; then health; return; fi
        sleep 5
    done
    return 1
}

checkpoint() (
    local work db snapshot
    local -a members=(images)
    work=$(mktemp -d "$PERSONA_BACKUP_DIR/.precutover.XXXXXXXX") || return 1
    trap 'rm -rf -- "$work"' EXIT
    if [[ -f $(mountpoint persona-data)/app.db ]]; then
        db=$(mountpoint persona-data)/app.db
        if ! timeout -k 5 180 sqlite3 -readonly -batch "$db" ".backup '$work/snapshot.db'" ||
            ! age -r "$BACKUP_AGE_RECIPIENT" -o "$work/snapshot.db.age" "$work/snapshot.db"; then
            rm -f -- "$work/snapshot.db"
            return 1
        fi
        rm -f -- "$work/snapshot.db" || return 1
        members+=(snapshot.db.age)
    fi
    if [[ -n $old_minio ]]; then
        timeout -k 15 900 docker run --rm --network "${project}_default" --mount "type=bind,source=$work,target=/checkpoint" \
            --log-driver none --env ASSETS_ACCESS_KEY_ID --env ASSETS_SECRET_ACCESS_KEY --entrypoint /bin/sh "$wanted_app" -ec "
                mc --config-dir /tmp/mc alias set storage http://minio:9000 \"\$ASSETS_ACCESS_KEY_ID\" \"\$ASSETS_SECRET_ACCESS_KEY\" >/dev/null
                mc --config-dir /tmp/mc mirror storage/persona-assets /checkpoint/objects >/dev/null
            " >/dev/null 2>&1 || return 1
        members+=(objects)
    fi
    printf '%s\n' "$old_image" "$old_minio_image" > "$work/images" || return 1
    (cd "$work" && tar -cf - -- "${members[@]}") |
        age -r "$BACKUP_AGE_RECIPIENT" -o "$work/precutover.tar.age" || return 1
    snapshot=$(restic_run backup --json --tag intermed --tag precutover "$work/precutover.tar.age" |
        jq -er 'select(.message_type == "summary") | .snapshot_id') || return 1
    record checkpoint "$snapshot"
)

record() { printf '%s\n' "$2" > "$state/$1.tmp" && mv -f -- "$state/$1.tmp" "$state/$1" && sync -f "$state"; }
stop_candidate() {
    local id
    id=$(service_id persona-sanus) || return 1
    [[ -n $id ]] || return 0
    [[ $id != *$'\n'* ]] || return 1
    docker update --restart=no "$id" >/dev/null 2>&1 && timeout -k 5 30 docker stop -t 15 "$id" >/dev/null 2>&1
}

on_failure() {
    local rc=$?
    trap - EXIT
    (( rc != 0 )) || return 0
    set +e
    if [[ ! -e $state/pending && -f $state/healthy && $(< "$state/healthy") == "$manifest" ]]; then exit "$rc"; fi
    if [[ $app_touched == yes ]]; then
        if ! stop_candidate; then
            record failed "$release stop-failed"
            printf '%s\n' 'Release failed: cannot confirm writer stopped; operator recovery required' >&3
            exit "$rc"
        fi
        if [[ $compatible == yes && $storage_touched == no && $(service_id minio) == "$old_minio" ]] && is_healthy "$old_minio"; then
            export INTERMED_APP_IMAGE=$old_image INTERMED_MINIO_IMAGE=$old_minio_image
            if start_app && docker update --restart=unless-stopped "$(service_id persona-sanus)" >/dev/null 2>&1; then
                record failed "$release rolled-back" && rm -f -- "$state/pending"
                printf '%s\n' 'Release failed: compatible previous writer restored' >&3
                exit "$rc"
            fi
            stop_candidate
        fi
    elif [[ $storage_touched == no && -n $old_app ]]; then
        if docker start "$old_app" >/dev/null 2>&1 && wait_for_health "$old_app"; then
            record failed "$release old-writer-preserved" && rm -f -- "$state/pending"
            printf '%s\n' 'Release failed before replacement; original writer preserved' >&3
            exit "$rc"
        fi
        stop_candidate
    fi
    record failed "$release $stage recovery-required"
    printf 'Release failed at %s; operator recovery required\n' "$stage" >&3
    exit "$rc"
}

release_images() {
    local release=$1 app=$2 minio=$3 operation=${4:-deploy}
    local arch min_kib fingerprint env_hash migrations wanted_app wanted_minio old_app old_minio old_image=none old_minio_image=none old_rev old_hash old_migrations old_env
    local old_id old_secret storage_hash manifest path old_record_app old_record_minio
    local compatible=no storage_change=no storage_touched=no app_touched=no stage=precutover
    local settings=$base/production.env
    if ! revision_ok "$release" || ! refs_ok "$app" "$minio"; then fail 'Invalid release request'; fi
    root=$base
    for path in "$base" "$base/deploy" "$state"; do
        [[ -d $path && ! -L $path && $(mode_owner "$path") == 700:0 ]] || fail 'Insecure release directory'
    done
    exec 9>"$state/lock"
    flock -n 9 || fail 'Another release or operator operation holds the lock'
    [[ ! -e $state/pending ]] || fail 'Interrupted release; operator recovery required'
    [[ ! -e $state/disabled ]] || fail 'Deployment disabled by operator'
    for path in "${inputs[@]/#/$base/}" "$base/host.json" "$base/restic.repository" "$base/restic.password"; do trusted_file "$path"; done
    for path in "$base/restic.repository" "$base/restic.password" "$base/docker/config.json"; do
        [[ -f $path && ! -L $path && $(mode_owner "$path") == 600:0 ]] || fail 'Insecure or missing registry or backup credentials'
    done
    [[ -d $base/docker && ! -L $base/docker && $(mode_owner "$base/docker") == 700:0 ]] || fail 'Insecure registry configuration directory'
    export DOCKER_CONFIG=$base/docker
    read_settings "$settings"
    [[ $PERSONA_BACKUP_DIR == /var/backups/intermed ]] || fail 'Unexpected VPS backup directory'
    export INTERMED_APP_IMAGE=$app INTERMED_MINIO_IMAGE=$minio INTERMED_APP_RESTART=unless-stopped
    validate
    readiness 2>/dev/null || fail 'Host readiness failed; check storage, registry, Caddy and recovery policy'
    fingerprint=$(config_hash)
    env_hash=$(sha < "$settings")
    old_app=$(service_id persona-sanus)
    old_minio=$(service_id minio)
    if ! verify_attachment persona-data "$old_app" || ! verify_attachment assets-data "$old_minio"; then fail 'Unexpected container holds a production volume'; fi
    if [[ -n $old_app ]]; then old_image=$(docker inspect --format '{{.Config.Image}}' "$old_app"); fi
    if [[ -n $old_minio ]]; then old_minio_image=$(docker inspect --format '{{.Config.Image}}' "$old_minio"); fi
    if [[ ! -f $state/healthy && -z $old_app && $operation != recovered && -n $(find "$(mountpoint persona-data)" -mindepth 1 -maxdepth 1 -print -quit) ]]; then
        fail 'Unenrolled SQLite data; operator recovery required'
    fi
    if [[ ! -f $state/healthy && -z $old_minio && $operation != recovered && -n $(find "$(mountpoint assets-data)" -mindepth 1 -maxdepth 1 -print -quit) ]]; then
        fail 'Unenrolled asset data; operator recovery required'
    fi
    if [[ $operation == deploy && -f $state/healthy ]]; then
        read -r old_rev old_record_app old_record_minio old_hash old_migrations old_env < "$state/healthy"
        [[ $old_image == "$old_record_app" && $old_minio_image == "$old_record_minio" ]] || fail 'Running containers differ from last healthy release'
    fi
    for path in "$app" "$minio"; do timeout -k 15 900 docker pull "$path" >/dev/null 2>&1 || fail 'Digest pull failed; writer unchanged'; done
    for path in "$app" "$minio"; do
        [[ $(docker image inspect --format '{{.Os}}/{{.Architecture}}' "$path") == "linux/$arch" ]] || fail 'Image architecture mismatch'
    done
    [[ $(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$app") == "$release" ]] || fail 'Image revision mismatch'
    [[ $(docker image inspect --format '{{index .Config.Labels "ec.intermed.config"}}' "$app") == "$fingerprint" ]] || fail 'Installed files do not match tested release'
    migrations=$(docker image inspect --format '{{index .Config.Labels "ec.intermed.migrations"}}' "$app")
    hex "$migrations" || fail 'Image migration identity missing'
    wanted_app=$(image_id "$app")
    wanted_minio=$(image_id "$minio")
    if ! space "$(docker info --format '{{.DockerRootDir}}')" "$min_kib" || ! space "$PERSONA_BACKUP_DIR" "$min_kib"; then fail 'Insufficient disk after image pull'; fi
    if [[ -n $old_minio ]]; then
        old_id=$(docker inspect --format '{{range .Config.Env}}{{println .}}{{end}}' "$old_minio" | sed -n 's/^MINIO_ROOT_USER=//p')
        old_secret=$(docker inspect --format '{{range .Config.Env}}{{println .}}{{end}}' "$old_minio" | sed -n 's/^MINIO_ROOT_PASSWORD=//p')
    fi
    storage_hash=$(compose config --hash minio | awk '$1 == "minio" {print $2}')
    hex "$storage_hash" || fail 'Storage configuration hash unavailable'
    if ! is_healthy "$old_minio" || [[ $(container_image "$old_minio" 2>/dev/null) != "$wanted_minio" || $old_minio_image != "$minio" || ${old_id:-} != "$ASSETS_ACCESS_KEY_ID" || ${old_secret:-} != "$ASSETS_SECRET_ACCESS_KEY" || $(docker inspect --format '{{index .Config.Labels "com.docker.compose.config-hash"}}' "$old_minio" 2>/dev/null) != "$storage_hash" ]]; then
        storage_change=yes
    fi
    if [[ $storage_change == no && ${old_env:-} == "$env_hash" && ${old_hash:-} == "$fingerprint" && ${old_migrations:-} == "$migrations" && -n $old_app && $(container_image "$old_app") == "$(image_id "$old_image")" ]]; then
        compatible=yes
        if [[ $old_rev == "$release" && $old_image == "$app" ]] && is_healthy "$old_app" && health; then
            printf 'Already healthy: %s\n' "$release"
            return
        fi
    fi

    manifest="$release $app $minio $fingerprint $migrations $env_hash"
    record pending "$manifest"
    trap on_failure EXIT
    trap 'exit 1' HUP INT TERM
    if [[ -n $old_app ]]; then timeout -k 5 45 docker stop -t 25 "$old_app" >/dev/null 2>&1 || fail 'Cannot stop original writer'; fi
    if [[ $operation != recovered && ( $storage_change == yes || ${old_migrations:-} != "$migrations" ) && ( -n $old_app || -n $old_minio ) ]]; then
        stage=checkpoint
        ASSETS_ACCESS_KEY_ID=${old_id:-} ASSETS_SECRET_ACCESS_KEY=${old_secret:-} checkpoint >/dev/null 2>&1 || fail 'Pre-cutover recovery point failed'
    fi
    if [[ $storage_change == yes ]]; then
        stage=storage
        storage_touched=yes
        quiet_up minio || fail 'MinIO did not become healthy'
    fi
    is_healthy "$(service_id minio)" && [[ $(container_image "$(service_id minio)") == "$wanted_minio" ]] || fail 'Storage image or health mismatch'
    stage=startup
    app_touched=yes
    start_app || fail 'Writer or public HTTPS health failed'
    local running
    running=$(service_id persona-sanus)
    if [[ $(container_image "$running") != "$wanted_app" ]] || ! verify_attachment persona-data "$running"; then fail 'Writer image or volume mismatch'; fi
    stage=commit
    if [[ -f $state/healthy ]] && [[ $(< "$state/healthy") != "$manifest" ]]; then record previous "$(< "$state/healthy")"; fi
    docker update --restart=unless-stopped "$running" >/dev/null 2>&1 || fail 'Cannot enable restart policy'
    mv -f -- "$state/pending" "$state/healthy"
    sync -f "$state"
    trap - EXIT HUP INT TERM
    printf 'Healthy: %s %s %s\n' "$release" "${app##*@}" "${minio##*@}"
}

exec 3>&2
case ${1:-} in
    --validate)
        [[ $# == 5 || $# == 6 ]] || fail 'Invalid validation arguments'
        exec env -i PATH="$PATH" HOME="$HOME" bash -p "$0" --validate-clean "${@:2}" ;;
    --validate-clean)
        root=$(cd "$2" && pwd -P)
        read_settings "$3"
        export INTERMED_APP_IMAGE=$4 INTERMED_MINIO_IMAGE=$5
        if [[ $# == 6 ]]; then [[ $(config_hash) == "$6" ]] || fail 'Installed configuration fingerprint mismatch'; fi
        validate render ;;
    --ssh)
        [[ $EUID == 0 && $# == 1 ]] || fail 'Restricted release command'
        request=${SSH_ORIGINAL_COMMAND:-}
        [[ $request =~ ^release\ ([0-9a-f]{40})\ (sha256:[0-9a-f]{64})\ (sha256:[0-9a-f]{64})$ ]] || fail 'Invalid release request'
        exec /usr/bin/env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=/root /bin/bash -p "$base/deploy/release.sh" --operator-deploy "${BASH_REMATCH[1]}" "$app_repo@${BASH_REMATCH[2]}" "$minio_repo@${BASH_REMATCH[3]}" </dev/null ;;
    --operator-deploy|--operator-recovered)
        [[ $EUID == 0 && $# == 4 ]] || fail 'Operator authorization required'
        if [[ $1 == --operator-recovered ]]; then mode=recovered; else mode=deploy; fi
        exec /usr/bin/env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=/root /bin/bash -p "$base/deploy/release.sh" --release-clean "${@:2}" "$mode" </dev/null ;;
    --release-clean)
        [[ $EUID == 0 && $# == 5 ]] || fail 'Operator authorization required'
        release_images "${@:2}" 2>/dev/null ;;
    --volume-fingerprint)
        [[ $EUID == 0 && $# == 1 ]] || fail 'Operator authorization required'
        volumes ;;
    *) fail 'Invalid release command' ;;
esac
