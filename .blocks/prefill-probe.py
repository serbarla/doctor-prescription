#!/usr/bin/env python3
# /// block
# name = "prefill-probe"
# summary = "Provision synthetic prescription-prefill fixtures and control manual delay/failure verification."
# effects = "external"
# example = ["--mode", "inspect", "--base", "http://127.0.0.1:8149", "--database", "/tmp/persona-49-ui/app.db", "--state", "/tmp/persona-49-ui/state.json"]
# [params]
# mode = { type = "enum", values = ["fixtures", "doctor", "foreign", "api", "proxy", "fault", "inspect"], required = true, help = "manual workflow" }
# base = { type = "str", required = true, help = "disposable server origin" }
# database = { type = "path", required = true, help = "disposable server SQLite database" }
# state = { type = "path", required = true, help = "fixture state in the database directory" }
# email = { type = "str", default = "prefill-nurse@example.com", help = "synthetic nursing account" }
# password = { type = "str", default = "PrefillPass123!", help = "synthetic account password" }
# "admin-email" = { type = "str", default = "admin@admin.com", help = "disposable staging administrator" }
# "admin-password" = { type = "str", default = "admin", help = "disposable administrator password" }
# port = { type = "int", default = 8150, help = "loopback proxy port" }
# "local-db" = { type = "path", default = "", help = "isolated desktop SQLite cache" }
# fault = { type = "enum", values = ["enable", "disable"], default = "disable", help = "local insert-failure trigger" }
# [returns]
# keys = ["ok", "checks", "error"]
# doc = "Small manual-workflow verdict; fixture state contains only synthetic values."
# ///
import argparse
import datetime
import http.cookiejar
import http.server
import importlib
import json
from contextlib import closing
from pathlib import Path
import sqlite3
import sys
import threading
import time
import urllib.error
import urllib.request
import uuid


class Client:
    def __init__(self, base):
        self.base = base.rstrip('/')
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))

    def call(self, method, path, body=None):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(self.base + path, data=data, method=method,
                                        headers={'Content-Type': 'application/json', 'Origin': self.base})
        try:
            response = self.opener.open(request, timeout=10)
        except urllib.error.HTTPError as error:
            response = error
        raw = response.read()
        return response.status, json.loads(raw) if raw else None

    def ok(self, method, path, body=None):
        status, value = self.call(method, path, body)
        if status not in (200, 201):
            raise RuntimeError(f'{method} {path.split("?")[0]} returned {status}')
        return value


def save(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2))
    path.chmod(0o600)


def sign_in(base, email, password):
    client = Client(base)
    value = client.ok('POST', '/api/auth/sign-in/email', {'email': email, 'password': password})
    if (value.get('session') or {}).get('assurance') != 'password_only':
        raise RuntimeError('This manual probe requires a synthetic account without an enabled factor')
    return client


def provision_staff(args, admin, admin_me, name, role, *, exclude=None):
    persona = importlib.import_module('persona-probe')
    admin_user = admin.ok('GET', '/api/auth/get-session')['user']['id']
    clinic_id = admin_me['clinic']['id']
    base = args.base.rstrip('/')
    email = args.email.strip().lower()
    with closing(persona.fixture_connection(base, args.database)) as connection:
        persona.require_fixture_admin(connection, admin_user, clinic_id)
        donor = None
        if not connection.execute('SELECT 1 FROM users WHERE email=?', (email,)).fetchone():
            donor_email = f'prefill-credential-{uuid.uuid4().hex}@example.invalid'
            status, signup = persona.signup_clinic(
                base, http.cookiejar.CookieJar(), donor_email, args.password, 'Synthetic Prefill Credential'
            )
            if status != 201:
                raise RuntimeError(f'Synthetic credential signup returned {status}')
            donor = signup['user']['id']
        with connection:
            profile = persona.seed_legacy_staff(
                connection, admin_user, clinic_id, email, name, credential_user_id=donor
            )
            if profile == exclude:
                raise RuntimeError('Use a separate email for the synthetic doctor account')
            if donor:
                donor_profile, donor_clinic = connection.execute(
                    "SELECT p.id,m.clinic_id FROM profiles p JOIN clinic_members m ON m.profile_id=p.id "
                    "WHERE p.auth_user_id=? AND p.account_kind='clinic' AND m.role='administrator'",
                    (donor,),
                ).fetchone()
                connection.execute('DELETE FROM clinics WHERE id=?', (donor_clinic,))
                connection.execute("UPDATE profiles SET status='disabled' WHERE id=?", (donor_profile,))
                connection.execute('DELETE FROM users WHERE id=?', (donor,))
    sign_in(base, email, args.password)
    users = admin.ok('GET', '/api/settings/users')['users']
    if not any(user['profileId'] == profile for user in users):
        raise RuntimeError('Synthetic staff is not visible to the clinic administrator')
    admin.ok('POST', '/api/settings/users/role', {'profileId': profile, 'role': role})
    return profile


def fixtures(args):
    state_path = Path(args.state)
    if state_path.exists():
        state = json.loads(state_path.read_text())
        client = sign_in(args.base, args.email, args.password)
        me = client.ok('GET', '/api/me')
        if me.get('role') != 'nursing' or (me.get('clinic') or {}).get('id') != state['clinic']:
            raise RuntimeError('Synthetic nursing account no longer belongs to the fixture clinic')
        return {'ok': True, 'reused': True, 'state': args.state}
    admin = sign_in(args.base, args.admin_email, args.admin_password)
    admin_me = admin.ok('GET', '/api/me')
    if admin_me.get('role') != 'administrator':
        raise RuntimeError('Disposable administrator required')
    profile = provision_staff(args, admin, admin_me, 'Synthetic Prefill Nurse', 'nursing')
    nurse = sign_in(args.base, args.email, args.password)
    patient = nurse.ok('POST', '/api/patients', {'fullName': 'Synthetic Prefill Patient', 'sex': 'female'})
    state = {'patient': patient['id'], 'profile': profile, 'clinic': admin_me['clinic']['id'], 'templates': {}}
    for label in ('A', 'B', 'Archived', 'Malformed'):
        template = admin.ok('POST', '/api/templates', {'name': 'Prefill ' + label, 'ownerType': 'clinic', 'preset': 'hvq'})
        detail = admin.ok('GET', '/api/templates/' + template['id'])
        version = detail['versions'][0]
        document = json.loads(version['docJson'])
        document['diagnosis'] = 'Synthetic diagnosis ' + label
        document['medications'] = [{'name': 'Synthetic medication ' + label, 'dose': label + ' dose', 'route': 'oral',
                                    'frequency': 'daily', 'duration': '1 day', 'quantity': '2', 'quantity_number': 2, 'notes': ''}]
        admin.ok('PUT', f"/api/templates/{template['id']}/versions/{version['id']}",
                 {'docJson': json.dumps(document), 'theme': version.get('theme')})
        admin.ok('POST', f"/api/templates/{template['id']}/publish", {'versionId': version['id']})
        state['templates'][label] = {'id': template['id'], 'version': version['id'], 'document': document}
        if label == 'Archived':
            admin.ok('POST', f"/api/templates/{template['id']}/archive", {})
    timestamp = datetime.datetime.now(datetime.timezone.utc).isoformat()
    with sqlite3.connect(args.database) as conn:
        for label, record in state['templates'].items():
            keys = ['patient.name'] if label == 'A' else ['doctor.name']
            conn.execute('UPDATE template_versions SET variables_spec=? WHERE id=?', (json.dumps(keys), record['version']))
        record = state['templates']['A']
        historical = str(uuid.uuid4())
        conn.execute('INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,status,created_at,updated_at) VALUES (?,?,0,?,?,?, ?, ?)',
                     (historical, record['id'], json.dumps(record['document']), '[]', 'published', timestamp, timestamp))
        state['historical'] = historical
    save(state_path, state)
    return {'ok': True, 'state': args.state, 'patient': state['patient'],
            'templates': {key: {'id': value['id'], 'version': value['version']} for key, value in state['templates'].items()}}


def doctor(args):
    state = json.loads(Path(args.state).read_text())
    admin = sign_in(args.base, args.admin_email, args.admin_password)
    admin_me = admin.ok('GET', '/api/me')
    if admin_me.get('role') != 'administrator' or admin_me['clinic']['id'] != state['clinic']:
        raise RuntimeError('Disposable administrator for the fixture clinic required')
    profile = provision_staff(args, admin, admin_me, 'Synthetic Prefill Doctor', 'doctor', exclude=state['profile'])
    state['doctor'] = {'profile': profile, 'email': args.email}
    save(Path(args.state), state)
    return {'ok': True, **state['doctor']}


def foreign(args):
    state = json.loads(Path(args.state).read_text())
    if 'foreign' in state:
        return {'ok': True, 'reused': True, **state['foreign']}
    record = {key: str(uuid.uuid4()) for key in ('clinic', 'patient', 'template', 'version')}
    with sqlite3.connect(args.database) as conn:
        conn.execute('PRAGMA foreign_keys=ON')
        conn.execute('INSERT INTO clinics(id,name,timezone,retention_days,server_retention_until,created_at,updated_at) '
                     'SELECT ?,?,timezone,retention_days,server_retention_until,created_at,updated_at FROM clinics WHERE id=?',
                     (record['clinic'], 'Synthetic Foreign Prefill Clinic', state['clinic']))
        conn.execute('INSERT INTO patients(id,clinic_id,full_name,sex,created_at,updated_at) '
                     'SELECT ?,?,?,sex,created_at,updated_at FROM patients WHERE id=?',
                     (record['patient'], record['clinic'], 'Synthetic Foreign Prefill Patient', state['patient']))
        conn.execute('INSERT INTO templates(id,owner_type,owner_id,name,status,created_at,updated_at) '
                     'SELECT ?,owner_type,?,?,status,created_at,updated_at FROM templates WHERE id=?',
                     (record['template'], record['clinic'], 'Synthetic Foreign Prefill Template', state['templates']['A']['id']))
        conn.execute('INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,status,created_at,updated_at) '
                     'SELECT ?,?,version_no,doc_json,variables_spec,status,created_at,updated_at FROM template_versions WHERE id=?',
                     (record['version'], record['template'], state['templates']['A']['version']))
        conn.execute('UPDATE templates SET current_version_id=? WHERE id=?', (record['version'], record['template']))
    state['foreign'] = record
    save(Path(args.state), state)
    return {'ok': True, **record}


def api(args):
    state = json.loads(Path(args.state).read_text())
    nurse = sign_in(args.base, args.email, args.password)
    version = state['templates']['B']['version']
    checks = {}
    ids = []
    for name, diagnosis in [('omitted', None), ('cleared', ''), ('custom', 'Synthetic custom')]:
        body = {'patientId': state['patient'], 'templateVersionId': version,
                'clientId': f'prefill-probe:{version}:{name}'}
        if diagnosis is not None:
            body['diagnosis'] = diagnosis
        created = nurse.ok('POST', '/api/prescriptions', body)
        ids.append(created['id'])
        detail = nurse.ok('GET', '/api/prescriptions/' + created['id'])
        expected = 'Synthetic diagnosis B' if diagnosis is None else diagnosis
        checks[name] = (created.get('diagnosis') or '') == expected
        checks[name + '_medication_once'] = len(detail.get('items', [])) == 1
        replay = nurse.ok('POST', '/api/prescriptions', body)
        checks[name + '_unissued_replay'] = (
            replay == detail and detail['status'] == 'draft'
            and all(detail.get(field) is None for field in ('rxNumber', 'signedAt', 'verification'))
        )
    for name, invalid in [('historical', state['historical']), ('archived', state['templates']['Archived']['version']),
                           ('invalid', 'invalid'), ('blank', ''), ('missing', str(uuid.uuid4()))]:
        status, _ = nurse.call('POST', '/api/prescriptions', {'patientId': state['patient'], 'templateVersionId': invalid})
        checks[name + '_rejected'] = status in (400, 403, 404)
    record = state['templates']['Malformed']
    with sqlite3.connect(args.database) as conn:
        original = conn.execute('SELECT doc_json,variables_spec FROM template_versions WHERE id=?', (record['version'],)).fetchone()
        try:
            for name, doc, variables in [('document', '{', original[1]), ('variables', original[0], '{}'),
                                         ('variable_type', original[0], '[42]')]:
                conn.execute('UPDATE template_versions SET doc_json=?,variables_spec=? WHERE id=?', (doc, variables, record['version']))
                conn.commit()
                status, _ = nurse.call('POST', '/api/prescriptions', {'patientId': state['patient'], 'templateVersionId': record['version']})
                checks[name + '_rejected'] = status == 400
        finally:
            conn.execute('UPDATE template_versions SET doc_json=?,variables_spec=? WHERE id=?', (*original, record['version']))
            conn.commit()
    result = {'ok': all(checks.values()), 'checks': checks, 'created': ids}
    save(Path(args.state).with_name('api-verdict.json'), result)
    return result


def fault(args):
    if not args.local_db:
        raise RuntimeError('--local-db required')
    with sqlite3.connect(args.local_db) as conn:
        conn.execute('DROP TRIGGER IF EXISTS prefill_probe_failure')
        if args.fault == 'enable':
            conn.execute("CREATE TRIGGER prefill_probe_failure BEFORE INSERT ON prescriptions BEGIN SELECT RAISE(ABORT, 'Synthetic prefill transaction failure'); END")
        count = conn.execute('SELECT count(*) FROM prescriptions').fetchone()[0]
        outbox = conn.execute('SELECT count(*) FROM outbox').fetchone()[0]
    return {'ok': True, 'fault': args.fault, 'prescriptions': count, 'outbox': outbox}


def inspect(args):
    with sqlite3.connect(args.local_db or args.database) as conn:
        conn.row_factory = sqlite3.Row
        rows = [dict(row) for row in conn.execute('SELECT id,template_version_id,diagnosis,status FROM prescriptions ORDER BY created_at DESC LIMIT 8')]
        counts = {row['id']: conn.execute('SELECT count(*) FROM prescription_items WHERE prescription_id=?', (row['id'],)).fetchone()[0] for row in rows}
        outbox = []
        if args.local_db:
            outbox = [dict(row) for row in conn.execute('SELECT operation,status,last_error FROM outbox ORDER BY created_at DESC LIMIT 8')]
    return {'ok': True, 'synthetic_prescriptions': rows, 'item_counts': counts, 'outbox': outbox}


def proxy(args):
    control = Path(args.state).with_name('proxy-control.json')
    if not control.exists():
        save(control, {})
    counts_path = Path(args.state).with_name('proxy-counts.json')
    counts = {'lists': 0, 'template_details': 0, 'patient_details': 0}
    counts_lock = threading.Lock()
    save(counts_path, counts)
    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass
        def do_GET(self):
            self.forward()
        def do_POST(self):
            self.forward()
        def do_PUT(self):
            self.forward()
        def do_DELETE(self):
            self.forward()
        def forward(self):
            options = json.loads(control.read_text())
            if options.get('offline'):
                self.close_connection = True
                return
            path = self.path.split('?')[0]
            if options.get('track_details') and self.command == 'GET':
                key = ('lists' if path in ('/api/templates', '/api/patients') else
                       'template_details' if path.startswith('/api/templates/') else
                       'patient_details' if path.startswith('/api/patients/') else None)
                if key:
                    with counts_lock:
                        counts[key] += 1
                        save(counts_path, counts)
            if path in ('/api/templates', '/api/patients'):
                time.sleep(float(options.get('delays', {}).get(path, options.get('delay', 0))))
                while path in options.get('hold', []):
                    time.sleep(0.1)
                    options = json.loads(control.read_text())
            data = self.rfile.read(int(self.headers.get('Content-Length', 0))) or None
            headers = {key: value for key, value in self.headers.items() if key.lower() not in ('host', 'content-length', 'origin')}
            headers['Origin'] = args.base
            request = urllib.request.Request(args.base + self.path, data=data, headers=headers, method=self.command)
            try:
                response = urllib.request.urlopen(request, timeout=20)
            except urllib.error.HTTPError as error:
                response = error
            except Exception:
                self.send_error(502)
                return
            raw = response.read()
            self.send_response(response.status)
            for key, value in response.headers.items():
                if key.lower() not in ('transfer-encoding', 'connection', 'content-length'):
                    self.send_header(key, value)
            self.send_header('Content-Length', str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)
    print(json.dumps({'ok': True, 'proxy_port': args.port, 'control': str(control)}), flush=True)
    http.server.ThreadingHTTPServer(('127.0.0.1', args.port), Handler).serve_forever()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--mode', choices=['fixtures', 'doctor', 'foreign', 'api', 'proxy', 'fault', 'inspect'], required=True)
    parser.add_argument('--base', required=True)
    parser.add_argument('--database', required=True)
    parser.add_argument('--state', required=True)
    parser.add_argument('--email', default='prefill-nurse@example.com')
    parser.add_argument('--password', default='PrefillPass123!')
    parser.add_argument('--admin-email', default='admin@admin.com')
    parser.add_argument('--admin-password', default='admin')
    parser.add_argument('--port', type=int, default=8150)
    parser.add_argument('--local-db', default='')
    parser.add_argument('--fault', choices=['enable', 'disable'], default='disable')
    args = parser.parse_args()
    try:
        if Path(args.database).resolve().parent != Path(args.state).resolve().parent:
            raise RuntimeError('Database and state must share the explicit disposable directory')
        result = globals()[args.mode](args)
        if result is not None:
            print(json.dumps(result))
            return 0 if result.get('ok') else 1
        return 0
    except Exception as error:
        print(json.dumps({'error': str(error)}))
        return 1


if __name__ == '__main__':
    sys.exit(main())
