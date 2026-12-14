#!/usr/bin/env python3
# /// block
# name = "varlock-verify"
# summary = "Validate synthetic Varlock fixtures, Git ignores and Compose injection without starting services."
# effects = "exec"
# example = ["--dir", "."]
# [returns]
# keys = ["ok", "varlock", "compose"]
# doc = "Pinned CLI and Compose versions on success; failing check only on error."
# [params]
# dir = { type = "path", default = ".", help = "Repository root" }
# [stamp]
# verified = "d833011b7b35"
# ///
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def verify(root, work):
    env = {"PATH": os.environ["PATH"], "HOME": str(work), "DO_NOT_TRACK": "1"}
    plugin = Path.home() / '.docker/cli-plugins/docker-compose'
    if plugin.is_file():
        target = work / '.docker/cli-plugins/docker-compose'
        target.parent.mkdir(parents=True)
        target.symlink_to(plugin.resolve())

    def run(label, args, values=None, status=0):
        result = subprocess.run(args, cwd=work, env={**env, **(values or {})},
                                capture_output=True, text=True, timeout=15)
        if result.returncode != status:
            raise ValueError(label)
        return result.stdout.strip()

    version = run('Varlock unavailable', ['varlock', '--version'])
    if version != '1.26.0':
        raise ValueError('require Varlock 1.26.0')
    compose = run('Compose unavailable', ['docker', 'compose', 'version', '--short'])
    for name in ['.env', '.env.local', '.env.development.local', '.env.production.local',
                 '.env.schema', '.env.example']:
        run('ignore rule: ' + name, ['git', '-C', root, 'check-ignore', '--no-index', '-q', name],
            status=int(name in ('.env.schema', '.env.example')))
    for name in ['.env.schema', 'docker-compose.yml']:
        shutil.copyfile(root / name, work / name)
    local = work / '.env.local'
    shutil.copyfile(root / '.env.example', local)
    (work / '.env').write_text('PERSONA_ENV=invalid\nASSETS_ACCESS_KEY_ID=unexpected\n')
    schema = ['-p', '.env.schema']
    paths = schema + ['-p', '.env.local']
    load = ['varlock', 'load', '--agent']
    wrapper = ['varlock', 'run', '--inject', 'vars']
    config = ['--', 'docker', 'compose', '--env-file', '/dev/null', '-f', 'docker-compose.yml', 'config']
    run('minimal direct', load + paths)
    run('direct defaults', wrapper + paths + ['--', 'sh', '-c',
        'test -z "${PERSONA_ENV+x}${DATABASE_URL+x}${ASSETS_ACCESS_KEY_ID+x}"'])

    def render(label, sources, values=None):
        raw = run(label, wrapper + sources + ['--no-redact-stdout'] + config + ['--format', 'json'], values)
        services = json.loads(raw)['services']
        return services['persona-sanus']['environment'], services['minio']['environment']

    app, _ = render('minimal Compose', paths)
    if app['PERSONA_ENV'] != 'development' or app['ASSETS_ACCESS_KEY_ID'] != 'persona':
        raise ValueError('Compose defaults')
    for key, value in [('PERSONA_ENV', 'unknown'), ('PUBLIC_BASE_URL', 'not-a-url'),
                       ('JOBS_INTERVAL_SECONDS', '0'), ('BACKUP_INTERVAL_SECONDS', '1.5')]:
        local.write_text(f'{key}={value}\n')
        run('accepted invalid ' + key, load + paths, status=1)

    prod = dict(PERSONA_ENV='production', PUBLIC_BASE_URL='https://app.example.org',
                ASSETS_PUBLIC_ENDPOINT='https://assets.example.org', PERSONA_COOKIE_SECURE='true',
                ASSETS_ACCESS_KEY_ID='fixture-user', ASSETS_SECRET_ACCESS_KEY='fixture-password',
                BACKUP_AGE_RECIPIENT='age1' + 'q' * 58)
    run('production preflight', load + schema, prod)
    run('production Compose', wrapper + schema + config + ['--quiet'], prod)
    for key in prod.keys() - {'PERSONA_ENV'}:
        missing = prod.copy()
        del missing[key]
        run('accepted missing ' + key, load + schema, missing, 1)
    invalid = [('ASSETS_ACCESS_KEY_ID', 'persona'), ('ASSETS_SECRET_ACCESS_KEY', 'persona-secret'),
               ('PERSONA_COOKIE_SECURE', 'false'), ('ASSETS_SECRET_ACCESS_KEY', '        ')]
    for key in ['PUBLIC_BASE_URL', 'ASSETS_PUBLIC_ENDPOINT']:
        for url in ['http://app.example.org', 'https://localhost', 'https://app.localhost',
                    'https://127.0.0.2', 'https://[::1]', 'https://app.example.org@localhost']:
            invalid.append((key, url))
    for index, (key, value) in enumerate(invalid):
        run(f'accepted unsafe {key} (case {index})', load + schema, {**prod, key: value}, 1)

    selected = {**prod, 'PERSONA_ENV': 'staging', 'UNLISTED_PROBE': 'not-forwarded'}
    local.write_text(''.join(f'{k}={v}\n' for k, v in selected.items()))
    run('local Compose', wrapper + paths + config + ['--quiet'])
    app, minio = render('Compose injection', paths)
    for key, destination in [('ASSETS_ACCESS_KEY_ID', 'MINIO_ROOT_USER'),
                             ('ASSETS_SECRET_ACCESS_KEY', 'MINIO_ROOT_PASSWORD')]:
        if app[key] != selected[key] or minio[destination] != selected[key]:
            raise ValueError('credential mapping: ' + key)
    for key in ['PERSONA_ENV', 'PUBLIC_BASE_URL', 'ASSETS_PUBLIC_ENDPOINT']:
        if app[key] != selected[key]:
            raise ValueError('app mapping: ' + key)
    if 'UNLISTED_PROBE' in app or 'UNLISTED_PROBE' in minio:
        raise ValueError('unlisted variable forwarded')
    return dict(ok=True, varlock=version, compose=compose)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--dir', type=Path, default=Path('.'))
    args = parser.parse_args()
    try:
        with tempfile.TemporaryDirectory(prefix='varlock-verify-') as directory:
            result = verify(args.dir.resolve(), Path(directory))
    except (OSError, subprocess.SubprocessError, json.JSONDecodeError, KeyError, TypeError) as error:
        print(json.dumps({'error': type(error).__name__}))
        raise SystemExit(1)
    except ValueError as error:
        print(json.dumps({'error': str(error)}))
        raise SystemExit(1)
    print(json.dumps(result))
