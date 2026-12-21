#!/usr/bin/env python3
# /// block
# name = "deploy-verify"
# summary = "Validate deployment config and probe isolated Compose images before publication."
# effects = "external"
# example = ["--dir", "."]
# [returns]
# keys = ["ok", "checks"]
# doc = "Sanitized stage results; full success also returns app_id and minio_id. --retain keeps the tested images."
# [params]
# dir = { type = "path", default = ".", help = "Repository root" }
# port = { type = "int", default = 8080, min = 1, max = 65535, help = "Free loopback app port" }
# retain = { type = "bool", default = false, help = "Keep the tested images on success for publication" }
# minio-image = { type = "str", default = "", help = "Already-pulled immutable MinIO image, or empty to build" }
# revision = { type = "str", default = "", help = "Full revision for the app image label, or empty for HEAD" }
# preflight-only = { type = "bool", default = false, help = "Run static and production config checks without Docker daemon calls" }
# ///
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shlex
import shutil
import signal
import socket
import subprocess
import tempfile
import uuid


REPOSITORY = 'ghcr.io/serbarla/doctor-prescription/'
APP, MINIO = 'persona-sanus', 'minio'
PROJECT = 'doctor-prescriptions'
FILES = ('.env.schema', 'docker-compose.yml', 'deploy/compose.production.yml',
         'deploy/Caddyfile', 'deploy/release.sh')
VOLUMES = {APP: 'persona-data', MINIO: 'assets-data'}
DIGEST = r'sha256:[0-9a-f]{64}'
RECIPIENT = 'age1spcq47samsryflqew6gv3wjc2p4lr7uu0374ygnllrxgh5ypcqqqjt4nf9'


class Failed(Exception):
    pass


def require(condition):
    if not condition:
        raise Failed()


def command(args, cwd, env, *, output=False, timeout=30, reject=False):
    with subprocess.Popen(args, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE if output else subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL, start_new_session=True) as proc:
        try:
            stdout, _ = proc.communicate(timeout=timeout)
        except BaseException:
            try:
                os.killpg(proc.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                proc.wait()
            raise
    require(proc.returncode > 0 if reject else proc.returncode == 0)
    return stdout


def add_file(digest, path):
    with path.open('rb') as source:
        for chunk in iter(lambda: source.read(65536), b''):
            digest.update(chunk)
    return digest


def config_hash(root):
    digest = hashlib.sha256()
    for name in FILES:
        add_file(digest, root / name)
    return digest.hexdigest()


def migration_hash(root):
    migrations = root / APP / 'migrations'
    paths = sorted((path for path in migrations.rglob('*') if path.is_file()),
                   key=lambda path: os.fsencode(path.relative_to(migrations)))
    require(paths)
    digest = hashlib.sha256()
    for path in paths:
        digest.update(add_file(hashlib.sha256(), path).hexdigest().encode())
        digest.update(b'  ' + os.fsencode(path.relative_to(migrations)) + b'\n')
    return digest.hexdigest()


def verify_mounts(model, backup, project, *, external):
    require(model['name'] == project)
    services = model['services']
    require(set(services) == set(VOLUMES) and set(model['volumes']) == set(VOLUMES.values()))
    for service, volume in VOLUMES.items():
        definition = model['volumes'][volume]
        require(definition['name'] == f'{project}_{volume}' and bool(definition.get('external')) == external)
        require(set(definition) <= {'name', 'external'})
        spec = services[service]
        require(spec.get('deploy', {}).get('replicas', 1) == spec.get('scale', 1) == 1
                and not any(spec.get(key) for key in ('volumes_from', 'container_name', 'network_mode')))
        mounts = spec['volumes']
        expected = {('volume', volume, '/data')}
        if service == APP:
            expected.add(('bind', str(backup), '/backups'))
        require(len(mounts) == len(expected) and not any(m.get('read_only') for m in mounts))
        require({(m['type'], m['source'], m['target']) for m in mounts} == expected)
        require(spec['healthcheck']['test'] == ['CMD', 'curl', '-sf', {
            APP: 'http://127.0.0.1:8080/health', MINIO: 'http://127.0.0.1:9000/minio/health/live',
        }[service]])
        require(not spec['healthcheck'].get('disable'))
    require(services[APP]['depends_on'][MINIO]['condition'] == 'service_healthy')
    for network in model.get('networks', {}).values():
        require(not network.get('external') and network['name'].startswith(project + '_'))


def verify_ports(spec, published, target):
    port, = spec['ports']
    require(port['host_ip'] == '127.0.0.1' and int(port['published']) == published
            and port['target'] == target and port['protocol'] == 'tcp')


def production_fixture(host, backup, env, checks):
    config = config_hash(host)
    settings = host.parent / 'production.env'
    app_ref, minio_ref = (REPOSITORY + service + '@sha256:' + digit * 64
                          for service, digit in ((APP, 'a'), (MINIO, 'b')))
    values = dict(PERSONA_ENV='production', PUBLIC_BASE_URL='https://intermed.ec',
                  PERSONA_COOKIE_SECURE='true', PERSONA_WEB_ORIGINS='https://intermed.ec',
                  PERSONA_TRUSTED_PROXY_CIDRS='172.31.89.1/32',
                  ASSETS_PUBLIC_ENDPOINT='https://assets.intermed.ec',
                  ASSETS_ACCESS_KEY_ID=secrets.token_hex(16),
                  ASSETS_SECRET_ACCESS_KEY=secrets.token_hex(32), BACKUP_AGE_RECIPIENT=RECIPIENT,
                  PERSONA_BACKUP_DIR=str(backup), RETENTION_TRIM_ENABLED='true',
                  JOBS_INTERVAL_SECONDS='3600', BACKUP_INTERVAL_SECONDS='86400')
    (host / '.env').write_text('PERSONA_ENV=development\nASSETS_ACCESS_KEY_ID=persona\n'
                              'INTERMED_APP_IMAGE=invalid\nINTERMED_MINIO_IMAGE=invalid\n')

    def write_settings(overrides=None, drop=(), extra='', mode=0o600):
        settings.unlink(missing_ok=True)
        data = {**values, **(overrides or {})}
        with os.fdopen(os.open(settings, os.O_WRONLY | os.O_CREAT | os.O_EXCL, mode), 'w') as file:
            file.writelines(f'{key}={value}\n' for key, value in data.items() if key not in drop)
            file.write(extra)
        settings.chmod(mode)

    def validate(app=app_ref, minio=minio_ref, reject=False):
        return command(['bash', 'deploy/release.sh', '--validate', str(host), str(settings),
                        app, minio, config], host, env, output=not reject, reject=reject)

    with checks.stage('production_config'):
        write_settings()
        model = json.loads(validate())
        verify_mounts(model, backup, PROJECT, external=True)
        services = model['services']
        for service, ref, port in ((APP, app_ref, 8080), (MINIO, minio_ref, 9000)):
            spec = services[service]
            require('build' not in spec and spec['image'] == ref and spec['restart'] == 'unless-stopped'
                    and not spec.get('env_file'))
            verify_ports(spec, port, port)
        app_env = {key: value for key, value in values.items() if key != 'PERSONA_BACKUP_DIR'}
        app_env.update(IP='0.0.0.0', DATABASE_URL='sqlite:///data/app.db', ASSETS_BUCKET='persona-assets',
                       ASSETS_ENDPOINT='http://minio:9000', ASSETS_REGION='us-east-1',
                       ASSETS_SIGNED_URL_TTL_SECONDS='900', BACKUP_DIR='/backups')
        require(services[APP]['environment'] == app_env)
        require(services[MINIO]['environment'] == {
            'MINIO_ROOT_USER': values['ASSETS_ACCESS_KEY_ID'],
            'MINIO_ROOT_PASSWORD': values['ASSETS_SECRET_ACCESS_KEY'],
        })

    with checks.stage('settings_missing'):
        settings.unlink()
        validate(reject=True)
    marker = host.parent / 'shell-expression-ran'
    fixtures = (
        ('settings_permissions', {'mode': 0o640}),
        ('settings_blank_proxy', {'overrides': {'PERSONA_TRUSTED_PROXY_CIDRS': ''}}),
        ('settings_duplicate', {'extra': 'PERSONA_ENV=production\n'}),
        ('settings_unknown', {'extra': 'UNLISTED_PROBE=fixture\n'}),
        ('settings_environment', {'overrides': {'PERSONA_ENV': 'development'}}),
        ('settings_shell_expression', {'overrides': {
            'PERSONA_TRUSTED_PROXY_CIDRS': f'$(touch {shlex.quote(str(marker))})',
        }}),
        ('settings_missing_recipient', {'drop': ('BACKUP_AGE_RECIPIENT',)}),
        ('settings_default_user', {'overrides': {'ASSETS_ACCESS_KEY_ID': 'persona'}}),
        ('settings_default_password', {'overrides': {'ASSETS_SECRET_ACCESS_KEY': 'persona-secret'}}),
        ('settings_http_origin', {'overrides': {'PUBLIC_BASE_URL': 'http://intermed.ec'}}),
    )
    for name, overrides in fixtures:
        with checks.stage(name):
            write_settings(**overrides)
            validate(reject=True)
            require(not marker.exists())
    write_settings()
    with checks.stage('malformed_digest'):
        validate(app=REPOSITORY + APP + '@sha256:123', reject=True)
    with checks.stage('unexpected_repository'):
        validate(minio=minio_ref.replace('/minio@', '/other@'), reject=True)
    with checks.stage('stale_host_config'):
        with (host / 'deploy/Caddyfile').open('ab') as caddyfile:
            caddyfile.write(b'\n')
        validate(reject=True)


def copy_contexts(root, copied, env):
    contexts = (Path(APP), Path('docker/minio'))
    listed = command(['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard',
                      '--', *contexts], root, env, output=True)
    for raw in set(listed.rstrip(b'\0').split(b'\0')) - {b''}:
        name = Path(os.fsdecode(raw))
        context = next(path for path in contexts if name.is_relative_to(path))
        if (any(part.startswith('.env') or part in ('.git', 'target', 'backups') for part in name.parts)
                or name.name.endswith(('.db', '.db-wal', '.db-shm', '.db.age'))):
            continue
        source, target = root / name, copied / name
        require(source.parent.resolve().is_relative_to(root / context) or name == context)
        if source.is_symlink():
            link = source.readlink()
            require(not link.is_absolute() and (source.parent / link).resolve().is_relative_to(root / context))
            target.parent.mkdir(parents=True, exist_ok=True)
            target.symlink_to(link)
        elif source.is_file():
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
            shutil.copymode(source, target)
        else:
            require(not source.exists())


def free_ports(app_port):
    with socket.socket() as app, socket.socket() as storage:
        app.bind(('127.0.0.1', app_port))
        storage.bind(('127.0.0.1', 0))
        return storage.getsockname()[1]


def tested_images(root, host, args, config, env, checks, backup):
    project = 'intermed-gate-' + uuid.uuid4().hex
    app_tag, fresh_minio = f'{project}-app:gate', f'{project}-minio:gate'
    minio_ref = args.minio_image or fresh_minio
    with tempfile.TemporaryDirectory(prefix=f'.{project}-', dir=root) as copied_dir:
        copied = Path(copied_dir)
        with checks.stage('probe_context'):
            copy_contexts(root, copied, env)
            shutil.copyfile(host / 'docker-compose.yml', copied / 'docker-compose.yml')
            revision = args.revision or command(['git', 'rev-parse', 'HEAD'], root, env, output=True).decode().strip()
            require(re.fullmatch(r'[0-9a-f]{40}', revision))
            require(not args.minio_image or re.fullmatch(re.escape(REPOSITORY + MINIO + '@') + DIGEST, minio_ref))
            labels = {'org.opencontainers.image.revision': revision, 'ec.intermed.config': config,
                      'ec.intermed.migrations': migration_hash(copied)}
            storage_port = free_ports(args.port)
            (copied / 'probe.yml').write_text(f'''services:
  {APP}:
    image: {app_tag}
    pull_policy: never
    restart: "no"
    build:
      labels: {json.dumps(labels)}
    ports: !override ["127.0.0.1:{args.port}:8080"]
  {MINIO}:
    image: {minio_ref}
    pull_policy: never
    restart: "no"
    ports: !override ["127.0.0.1:{storage_port}:9000"]
''' + ('    build: !reset null\n' if args.minio_image else ''))
            probe_env = {**env, 'COMPOSE_DISABLE_ENV_FILE': '1', 'COMPOSE_PROJECT_NAME': project,
                         'COMPOSE_FILE': 'docker-compose.yml:probe.yml', 'PERSONA_ENV': 'test',
                         'PUBLIC_BASE_URL': f'http://127.0.0.1:{args.port}',
                         'ASSETS_PUBLIC_ENDPOINT': f'http://127.0.0.1:{storage_port}',
                         'ASSETS_ACCESS_KEY_ID': secrets.token_hex(16),
                         'ASSETS_SECRET_ACCESS_KEY': secrets.token_hex(32),
                         'PERSONA_BACKUP_DIR': str(backup)}
            context = command(['docker', 'context', 'show'], copied, env, output=True).decode().strip()
            endpoint = command(['docker', 'context', 'inspect', '--format', '{{.Endpoints.docker.Host}}',
                                context], copied, env, output=True).decode().strip()
            require(endpoint.startswith('unix://'))
            probe_env['DOCKER_CONTEXT'] = context

            def compose(*parts, output=False):
                return command(['docker', 'compose', '--env-file', '/dev/null', *parts], copied, probe_env,
                               output=output, timeout=120)

            model = json.loads(compose('config', '--format', 'json', output=True))
            verify_mounts(model, backup, project, external=False)
            services = model['services']
            for service, image, published, target in ((APP, app_tag, args.port, 8080),
                                                       (MINIO, minio_ref, storage_port, 9000)):
                spec = services[service]
                require(spec['image'] == image and spec['pull_policy'] == 'never')
                verify_ports(spec, published, target)
            require(services[APP]['build']['context'] == str(copied / APP)
                    and services[APP]['build']['labels'] == labels)
            if args.minio_image:
                require('build' not in services[MINIO])
            else:
                require(services[MINIO]['build']['context'] == str(copied / 'docker/minio'))

        def inspect(image):
            item, = json.loads(command(['docker', 'image', 'inspect', image], copied, probe_env, output=True))
            require(re.fullmatch(DIGEST, item['Id']))
            return item

        cached = None
        if args.minio_image:
            with checks.stage('cached_minio'):
                cached = inspect(minio_ref)
                require(minio_ref in cached['RepoDigests'])
        images = None
        try:
            with checks.stage('compose_probe'):
                result = json.loads(command(['caveman-blocks', 'run', 'persona-docker-verify',
                                             '--dir', str(copied.relative_to(root)), '--port', str(args.port),
                                             '--email', f'{project}@example.com',
                                             '--password', 'VerifyPass123!' + secrets.token_hex(12)],
                                            root, probe_env, output=True, timeout=2700))
                require(result.get('ok') is True and result.get('port') == args.port)
            with checks.stage('tested_image_ids'):
                app, minio = inspect(app_tag), inspect(minio_ref)
                require(all(app['Config']['Labels'].get(key) == val for key, val in labels.items()))
                require(cached is None or minio['Id'] == cached['Id'])
                images = {'app_id': app['Id'], 'minio_id': minio['Id']}
        finally:
            keep = False
            try:
                with checks.stage('compose_cleanup'):
                    compose('down', '--volumes', '--remove-orphans')
                keep = args.retain and images is not None
            finally:
                if not keep:
                    with checks.stage('image_cleanup'):
                        created = []
                        for tag in (app_tag,) if cached else (app_tag, fresh_minio):
                            image = command(['docker', 'image', 'ls', '--quiet', '--filter', f'reference={tag}'],
                                            copied, probe_env, output=True)
                            if image.strip():
                                created.append(tag)
                        if created:
                            command(['docker', 'image', 'rm', *created], copied, probe_env)
        return images


class Checks(dict):
    @contextmanager
    def stage(self, name):
        self[name] = False
        yield
        self[name] = True


def interrupted(*_):
    raise Failed()


def run(args, checks):
    root = args.dir.resolve()
    env = {key: os.environ[key] for key in ('HOME', 'PATH', 'DOCKER_CONFIG') if key in os.environ}
    env.update(DO_NOT_TRACK='1', LC_ALL='C')
    with tempfile.TemporaryDirectory(prefix='intermed-gate-') as temp:
        work = Path(temp).resolve()
        host = work / 'host'
        backup = work / 'backup'
        with checks.stage('snapshot'):
            (host / 'deploy').mkdir(parents=True)
            backup.mkdir(mode=0o700)
            for name in FILES:
                shutil.copyfile(root / name, host / name)
            config = config_hash(host)
        with checks.stage('actionlint'):
            command(['actionlint', '.github/workflows/deploy.yml'], root, env)
        with checks.stage('caddy'):
            command(['caddy', 'validate', '--config', 'deploy/Caddyfile', '--adapter', 'caddyfile'], host,
                    {**env, 'XDG_DATA_HOME': str(work), 'XDG_CONFIG_HOME': str(work)})
        with checks.stage('varlock'):
            result = json.loads(command(['caveman-blocks', 'run', 'varlock-verify', '--dir', '.'], root, env,
                                        output=True, timeout=300))
            require(result.get('ok') is True)
        production_fixture(host, backup, env, checks)
        if args.preflight_only:
            return {}
        return tested_images(root, host, args, config, env, checks, backup)


def main():
    parser = argparse.ArgumentParser(description='Validate and probe a disposable deployment project.')
    parser.add_argument('--dir', type=Path, default=Path('.'))
    parser.add_argument('--port', type=int, default=8080)
    parser.add_argument('--retain', action='store_true')
    parser.add_argument('--minio-image', default='')
    parser.add_argument('--revision', default='')
    parser.add_argument('--preflight-only', action='store_true')
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error('--port must be between 1 and 65535')
    signal.signal(signal.SIGINT, interrupted)
    signal.signal(signal.SIGHUP, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    checks = Checks()
    try:
        images = run(args, checks)
    except (Failed, OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        failed = ', '.join(name for name, ok in checks.items() if not ok)
        print(json.dumps({'ok': False, 'checks': checks, 'error': failed or 'gate failed'}))
        return 1
    print(json.dumps({'ok': True, 'checks': checks, **images}))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
