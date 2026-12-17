#!/usr/bin/env python3
# /// block
# name = "pdf-probe"
# summary = "Check issued A4 PDFs, filename, QR verification, draft refusal, and optional HVQ text."
# effects = "network"
# example = ["--base", "http://127.0.0.1:8080"]
# matches = ['/api/prescriptions', '/api/prescriptions/:id/pdf', '/api/pdf/config', '/api/verify/:code']
#
# [returns]
# keys = ["ok", "checks", "base", "prescription_id", "code", "qr_payload", "extracted_text"]
# doc = "Composes persona-probe --flow rx (or --flow hvq), then checks issued PDF headers, A4 MediaBox, filename and the independently decoded QR's exact public URL and verification result. A saved and replayed draft remains unissued and returns 422 from the issued PDF route. --hvq additionally checks the landscape MediaBox and extracts HVQ text via ToUnicode CMaps."
#
# [params]
# base = { type = "str", required = true, help = "server origin, e.g. http://127.0.0.1:8080" }
# email = { type = "str", default = "probe-rx-doctor@example.com", help = "doctor account created by persona-probe --flow rx" }
# password = { type = "str", default = "ProbePass123!", help = "password shared by the probe accounts" }
# hvq = { type = "bool", default = false, help = "HVQ mode: compose persona-probe --flow hvq and assert landscape MediaBox plus HVQ text" }
# qr-attempts = { type = "int", default = 10, min = 1, max = 10, help = "maximum QR version tested by the independent decoder" }
# logo-replacement-mfa = { type = "str", help = "check pinned logo replacement on a disposable loopback stack; path to that fixture's private MFA state file" }
# db = { type = "path", default = "", help = "disposable server SQLite file for same-practice staff fixtures; defaults to DATABASE_URL" }
#
# [provenance]
# created = "2026-11-12"
# source = "spec 08-H"
# ///
"""Probe the prescription PDF route and print one small JSON verdict."""
import argparse
import http.cookiejar
import importlib.util
import json
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
import uuid
import zlib
from pathlib import Path

A4_WIDTH = 595.28
A4_HEIGHT = 841.89

M_BLOCKS = {
    1: [16],
    2: [28],
    3: [44],
    4: [32, 32],
    5: [43, 43],
    6: [27, 27, 27, 27],
    7: [31, 31, 31, 31],
    8: [38, 38, 39, 39],
    9: [36, 36, 36, 37, 37],
    10: [43, 43, 43, 43, 44],
}


def _persona_probe_cmd(base, password, flow, db_path):
    import shutil

    cmd = [
        "caveman-blocks", "run", "persona-probe",
        "--base", base, "--password", password, "--flow", flow,
    ]
    if shutil.which("caveman-blocks") is None:
        cmd = [
            "python3", ".blocks/persona-probe.py",
            "--base", base, "--password", password, "--flow", flow,
        ]
    if db_path:
        cmd.extend(["--db", db_path])
    return cmd


def run_probe(base, password, db_path):
    """Run persona-probe --flow rx and return its verdict dict."""
    cmd = _persona_probe_cmd(base, password, "rx", db_path)
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=180)
    except (OSError, subprocess.TimeoutExpired):
        return {}
    try:
        return json.loads(proc.stdout.strip().splitlines()[-1])
    except (ValueError, IndexError):
        return {}


def open_url(base, path, jar, accept=None):
    """Open one URL with the cookie jar; return (status, headers, body)."""
    request = urllib.request.Request(base + path)
    if accept:
        request.add_header("Accept", accept)
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    try:
        with opener.open(request, timeout=60) as response:
            return response.status, dict(response.headers), response.read()
    except urllib.error.HTTPError as exc:
        return exc.code, dict(exc.headers), exc.read()
    except OSError:
        return None, {}, b""


def post_json(base, path, jar, payload):
    """POST JSON with a same-origin Origin header; return (status, parsed body)."""
    request = urllib.request.Request(
        base + path,
        data=json.dumps(payload).encode(),
        headers={"Origin": base, "Content-Type": "application/json"},
        method="POST",
    )
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    try:
        with opener.open(request, timeout=30) as response:
            return response.status, json.loads(response.read() or b"{}")
    except urllib.error.HTTPError as exc:
        try:
            return exc.code, json.loads(exc.read() or b"{}")
        except ValueError:
            return exc.code, {}
    except OSError:
        return None, {}

def load_probe(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def sign_in(base, email, password):
    persona = load_probe("persona-probe")
    jar = http.cookiejar.CookieJar()
    return jar if persona.signin_with_mfa(base, jar, email, password) else None


def header_value(headers, name):
    """Return a response header value case-insensitively."""
    for key, value in headers.items():
        if key.lower() == name.lower():
            return value
    return ""


def media_box(pdf):
    """Return the (width, height) floats from the first /MediaBox."""
    match = re.search(
        rb"/MediaBox\s*\[\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)\s*\]",
        pdf,
    )
    if not match:
        return None
    values = [float(value) for value in match.groups()]
    return values[2] - values[0], values[3] - values[1]

def pdf_stream_objects(pdf):
    """Yield (dict_bytes, decoded_stream_bytes) for every stream object."""
    for match in re.finditer(rb"(\d+)\s+(\d+)\s+obj\b(.*?)endobj", pdf, re.S):
        body = match.group(3)
        stream_at = body.find(b"stream")
        if stream_at < 0:
            continue
        header = body[:stream_at]
        start = stream_at + len(b"stream")
        if body[start:start + 2] == b"\r\n":
            start += 2
        elif body[start:start + 1] in (b"\n", b"\r"):
            start += 1
        end = body.find(b"endstream", start)
        if end < 0:
            continue
        length = re.search(rb"/Length\s+(\d+)(?!\s+\d+\s+R)", header)
        stream = body[start:start + int(length.group(1))] if length else body[start:end]
        if b"/FlateDecode" in header:
            try:
                stream = zlib.decompress(stream)
            except zlib.error:
                continue
        yield header, stream


def to_unicode_map(pdf):
    """Build the CID -> unicode string map from the embedded ToUnicode CMaps."""
    mapping = {}
    for header, stream in pdf_stream_objects(pdf):
        text = stream.decode("latin-1", errors="ignore")
        if "beginbfchar" not in text and "beginbfrange" not in text:
            continue
        for section in re.findall(r"beginbfchar(.*?)endbfchar", text, re.S):
            for source, target in re.findall(
                r"<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>", section
            ):
                try:
                    cid = int(source, 16)
                    decoded = bytes.fromhex(target).decode(
                        "utf-16-be", errors="ignore"
                    )
                except ValueError:
                    continue
                if decoded:
                    mapping[cid] = decoded
        for section in re.findall(r"beginbfrange(.*?)endbfrange", text, re.S):
            for low, high, target in re.findall(
                r"<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>", section
            ):
                try:
                    low_v, high_v, base_v = int(low, 16), int(high, 16), int(target, 16)
                except ValueError:
                    continue
                for offset, cid in enumerate(range(low_v, high_v + 1)):
                    try:
                        mapping[cid] = chr(base_v + offset)
                    except ValueError:
                        pass
    return mapping


def _cmap_for_stream(text):
    mapping = {}
    for section in re.findall(r"beginbfchar(.*?)endbfchar", text, re.S):
        for source, target in re.findall(
            r"<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>", section
        ):
            try:
                cid = int(source, 16)
                decoded = bytes.fromhex(target).decode(
                    "utf-16-be", errors="ignore"
                )
            except ValueError:
                continue
            if decoded:
                mapping[cid] = decoded
    for section in re.findall(r"beginbfrange(.*?)endbfrange", text, re.S):
        for low, high, target in re.findall(
            r"<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>", section
        ):
            try:
                low_v = int(low, 16)
                high_v = int(high, 16)
                base_v = int(target, 16)
            except ValueError:
                continue
            for offset, cid in enumerate(range(low_v, high_v + 1)):
                try:
                    mapping[cid] = chr(base_v + offset)
                except ValueError:
                    pass
    return mapping


def font_cmaps(pdf):
    """Map resource name -> CID map from each font's ToUnicode stream."""
    raw = pdf.decode("latin-1", errors="ignore")
    cmaps = {}
    for match in re.finditer(r"(?m)^(\d+) 0 obj\n?(.*?)endobj", raw, re.S):
        num = int(match.group(1))
        body = match.group(2)
        if "/ToUnicode" not in body:
            continue
        tu = int(re.search(r"/ToUnicode (\d+) 0 R", body).group(1))
        cmap_match = re.search(
            rf"(?m)^{tu} 0 obj\n?(.*?)endobj", raw, re.S
        )
        text = ""
        if cmap_match:
            stream_match = re.search(r"stream(.*?)endstream", cmap_match.group(1), re.S)
            if stream_match:
                data = stream_match.group(1)
                if data.startswith("\r\n"):
                    data = data[2:]
                elif data.startswith(("\r", "\n")):
                    data = data[1:]
                length = re.search(r"/Length\s+(\d+)(?!\s+\d+\s+R)", cmap_match.group(1))
                if length:
                    data = data[:int(length.group(1))]
                try:
                    text = zlib.decompress(data.encode("latin-1")).decode(
                        "latin-1", errors="ignore"
                    )
                except Exception:
                    text = data
        mapping = _cmap_for_stream(text)
        if mapping:
            for name, res in re.findall(r"/(\w+)\s+(\d+)\s+0\s+R", raw):
                if int(res) == num:
                    cmaps[name] = mapping
    return cmaps


def extract_pdf_text(pdf):
    """Return PDF text, decoding each Tj with its active font's CMap."""
    cmaps = font_cmaps(pdf)
    pieces = []
    for header, stream in pdf_stream_objects(pdf):
        if b"Tj" not in stream and b"TJ" not in stream:
            continue
        text = stream.decode("latin-1", errors="ignore")
        current = None
        for token in re.finditer(r"/(\w+)\s+[\d.]+\s+Tf|<([0-9A-Fa-f]+)>\s*Tj", text):
            if token.group(1):
                current = token.group(1)
                continue
            mapping = cmaps.get(current or "", {})
            raw = bytes.fromhex(token.group(2)) if len(token.group(2)) % 2 == 0 else b""
            if mapping:
                decoded = "".join(
                    mapping.get(int.from_bytes(raw[i:i + 2], "big"), "")
                    for i in range(0, len(raw) - 1, 2)
                )
            else:
                decoded = raw.decode("latin-1", errors="ignore")
            if decoded:
                pieces.append(decoded)
    return " ".join(pieces) if pieces else ""


def disposition_filename(headers):
    """Return the Content-Disposition value, or an empty string."""
    return header_value(headers, "content-disposition")


def image_objects(pdf):
    """Yield (dict_bytes, stream_bytes) for every image XObject in the PDF."""
    for match in re.finditer(rb"(\d+)\s+(\d+)\s+obj\b(.*?)endobj", pdf, re.S):
        body = match.group(3)
        stream_at = body.find(b"stream")
        if stream_at < 0:
            continue
        header = body[:stream_at]
        if b"/Image" not in header:
            continue
        start = stream_at + len(b"stream")
        if body[start:start + 2] == b"\r\n":
            start += 2
        elif body[start:start + 1] in (b"\n", b"\r"):
            start += 1
        end = body.find(b"endstream", start)
        if end < 0:
            continue
        yield header, body[start:end]


def square_grayscale(header, stream):
    """Return (width, height, bits, row_bytes, pixels) for the largest square image."""
    width = re.search(rb"/Width\s+(\d+)", header)
    height = re.search(rb"/Height\s+(\d+)", header)
    bits = re.search(rb"/BitsPerComponent\s+(\d+)", header)
    if not width or not height:
        return None
    width, height = int(width.group(1)), int(height.group(1))
    bits = int(bits.group(1)) if bits else 8
    if width != height or width < 200 or bits not in (1, 8):
        return None
    if b"/FlateDecode" in header:
        try:
            stream = zlib.decompress(stream)
        except zlib.error:
            return None
    channels = 1 if b"/DeviceGray" in header else 3
    row_bytes = (width * bits * channels + 7) // 8
    if len(stream) < row_bytes * height:
        return None
    return width, height, bits, row_bytes, stream


def dark_at(width, bits, row_bytes, stream, channels, x, y):
    """Return True when the pixel at (x, y) is dark."""
    row = y * row_bytes
    if bits == 1:
        value = stream[row + (x // 8)]
        return ((value >> (7 - (x % 8))) & 1) == 0
    offset = row + x * channels
    if channels == 1:
        value = stream[offset]
    else:
        value = (stream[offset] + stream[offset + 1] + stream[offset + 2]) // 3
    return value < 128


def sample_matrix(width, height, bits, row_bytes, channels, stream, version, quiet):
    """Sample the QR module matrix for one version and quiet-zone width."""
    size = 17 + 4 * version
    scale = width / (size + 2 * quiet)
    matrix = []
    for row in range(size):
        y = int((quiet + row + 0.5) * scale)
        y = min(max(y, 0), height - 1)
        line = []
        for col in range(size):
            x = int((quiet + col + 0.5) * scale)
            x = min(max(x, 0), width - 1)
            line.append(dark_at(width, bits, row_bytes, stream, channels, x, y))
        matrix.append(line)
    return matrix


def read_format(matrix, second=False):
    """Read and unmask one 15-bit format word; return (ec, mask) or None."""
    size = len(matrix)

    def get(col, row):
        return 1 if matrix[row][col] else 0

    value = 0
    if not second:
        for index in range(6):
            value = (value << 1) | get(8, index)
        value = (value << 1) | get(8, 7)
        value = (value << 1) | get(8, 8)
        value = (value << 1) | get(7, 8)
        for index in range(9, 15):
            value = (value << 1) | get(14 - index, 8)
    else:
        for index in range(8):
            value = (value << 1) | get(8, size - 1 - index)
        for index in range(7):
            value = (value << 1) | get(size - 7 + index, 8)
    value ^= 0x5412
    ec = (value >> 13) & 0x3
    mask = (value >> 10) & 0x7
    if ec != 0:
        return None
    return mask


def alignment_positions(version):
    """Return the alignment pattern centers for a version."""
    if version == 1:
        return []
    count = version // 7 + 2
    step = 26 if version == 32 else ((version * 4 + count * 2 + 1) // (count * 2 - 2)) * 2
    size = 17 + 4 * version
    positions = [6]
    for index in range(count - 1):
        positions.append(size - 7 - index * step)
    return sorted(positions)


def function_modules(version):
    """Return the reserved-module mask for a QR version."""
    size = 17 + 4 * version
    reserved = [[False] * size for _ in range(size)]

    def mark(row, col):
        if 0 <= row < size and 0 <= col < size:
            reserved[row][col] = True

    for row_start, col_start in ((0, 0), (0, size - 7), (size - 7, 0)):
        for row in range(row_start - 1, row_start + 8):
            for col in range(col_start - 1, col_start + 8):
                mark(row, col)
    for index in range(size):
        mark(6, index)
        mark(index, 6)
    for center_row in alignment_positions(version):
        for center_col in alignment_positions(version):
            if (center_row, center_col) in ((6, 6), (6, size - 7), (size - 7, 6)):
                continue
            for row in range(center_row - 2, center_row + 3):
                for col in range(center_col - 2, center_col + 3):
                    mark(row, col)
    for index in range(9):
        mark(8, index)
        mark(index, 8)
    for index in range(8):
        mark(8, size - 1 - index)
        mark(size - 1 - index, 8)
    mark(size - 8, 8)
    if version >= 7:
        for index in range(6):
            for offset in range(3):
                mark(size - 11 + offset, index)
                mark(index, size - 11 + offset)
    return reserved


def unmask(row, col, mask):
    """Return True when the mask flips the module at (row, col)."""
    if mask == 0:
        return (row + col) % 2 == 0
    if mask == 1:
        return row % 2 == 0
    if mask == 2:
        return col % 3 == 0
    if mask == 3:
        return (row + col) % 3 == 0
    if mask == 4:
        return (row // 2 + col // 3) % 2 == 0
    if mask == 5:
        return (row * col) % 2 + (row * col) % 3 == 0
    if mask == 6:
        return ((row * col) % 2 + (row * col) % 3) % 2 == 0
    return ((row + col) % 2 + (row * col) % 3) % 2 == 0


def codewords(matrix, mask):
    """Read the unmasked data codewords in zigzag order."""
    size = len(matrix)
    reserved = function_modules((size - 17) // 4)
    bits = []
    upward = True
    col = size - 1
    while col > 0:
        if col == 6:
            col -= 1
        rows = range(size - 1, -1, -1) if upward else range(size)
        for row in rows:
            for current in (col, col - 1):
                if reserved[row][current]:
                    continue
                value = matrix[row][current] ^ unmask(row, current, mask)
                bits.append(1 if value else 0)
        col -= 2
        upward = not upward
    output = bytearray()
    for index in range(0, len(bits) - 7, 8):
        byte = 0
        for bit in bits[index:index + 8]:
            byte = (byte << 1) | bit
        output.append(byte)
    return output


def deinterleave(data, version):
    """Return the concatenated data blocks of one EC-M symbol."""
    lengths = M_BLOCKS.get(version)
    if not lengths:
        return b""
    total = sum(lengths)
    stream = data[:total]
    blocks = [[] for _ in lengths]
    position = 0
    for index in range(max(lengths)):
        for block_index, length in enumerate(lengths):
            if index < length and position < len(stream):
                blocks[block_index].append(stream[position])
                position += 1
    return bytes(byte for block in blocks for byte in block)


def parse_payload(data, version):
    """Decode the numeric, alphanumeric, and byte segments of a QR bit stream."""
    alphanumeric = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:"
    bits = "".join(f"{byte:08b}" for byte in data)
    position = 0
    output = ""
    length_bits = 8 if version < 10 else 16
    while position + 4 <= len(bits):
        mode = int(bits[position:position + 4], 2)
        position += 4
        if mode == 0:
            break
        if mode == 1:
            count_bits = 10 if version < 10 else 12
            if position + count_bits > len(bits):
                return ""
            length = int(bits[position:position + count_bits], 2)
            position += count_bits
            while length >= 3:
                if position + 10 > len(bits):
                    return ""
                output += f"{int(bits[position:position + 10], 2):03d}"
                position += 10
                length -= 3
            if length == 2:
                if position + 7 > len(bits):
                    return ""
                output += f"{int(bits[position:position + 7], 2):02d}"
                position += 7
            elif length == 1:
                if position + 4 > len(bits):
                    return ""
                output += f"{int(bits[position:position + 4], 2):01d}"
                position += 4
        elif mode == 2:
            count_bits = 9 if version < 10 else 11
            if position + count_bits > len(bits):
                return ""
            length = int(bits[position:position + count_bits], 2)
            position += count_bits
            for _ in range(length // 2):
                if position + 11 > len(bits):
                    return ""
                value = int(bits[position:position + 11], 2)
                position += 11
                if value // 45 >= len(alphanumeric) or value % 45 >= len(alphanumeric):
                    return ""
                output += alphanumeric[value // 45] + alphanumeric[value % 45]
            if length % 2:
                if position + 6 > len(bits):
                    return ""
                value = int(bits[position:position + 6], 2)
                if value >= len(alphanumeric):
                    return ""
                output += alphanumeric[value]
                position += 6
        elif mode == 4:
            if position + length_bits > len(bits):
                return ""
            length = int(bits[position:position + length_bits], 2)
            position += length_bits
            if position + length * 8 > len(bits):
                return ""
            for _ in range(length):
                output += chr(int(bits[position:position + 8], 2))
                position += 8
        else:
            return ""
    return output


def decode_qr(header, stream, expected, attempts):
    """Decode an image XObject into the expected QR payload."""
    square = square_grayscale(header, stream)
    if not square:
        return ""
    width, height, bits, row_bytes, pixels = square
    channels = 1 if b"/DeviceGray" in header else 3
    for quiet in range(0, 8):
        for version in range(1, min(attempts, 10) + 1):
            matrix = sample_matrix(
                width, height, bits, row_bytes, channels, pixels, version, quiet
            )
            for second in (False, True):
                mask = read_format(matrix, second)
                if mask is None:
                    continue
                data = deinterleave(codewords(matrix, mask), version)
                payload = parse_payload(data, version)
                if payload:
                    if payload == expected:
                        return payload
                    if "/verify/" in payload:
                        return payload
    return ""


def issued_qr_payload(pdf, expected, attempts):
    for header, stream in image_objects(pdf):
        payload = decode_qr(header, stream, expected, attempts)
        if payload:
            return payload
    return ""


def draft_status(base, jar, template_id, patient_id):
    status, template = open_json(base, f"/api/templates/{template_id}", jar)
    version_id = template.get("currentVersionId")
    if not version_id or not patient_id or status != 200:
        return False, None
    payload = {
        "patientId": patient_id,
        "templateVersionId": version_id,
        "clientId": f"pdf-probe-{uuid.uuid4().hex}",
    }
    status, draft = post_json(base, "/api/prescriptions", jar, payload)
    if status != 200 or not draft.get("id"):
        return False, None
    status, replay = post_json(base, "/api/prescriptions", jar, payload)
    unissued = (
        status == 200 and replay == draft and draft.get("status") == "draft"
        and all(draft.get(field) is None for field in ("rxNumber", "signedAt", "verification"))
    )
    pdf_status, _, _ = open_url(base, f"/api/prescriptions/{draft['id']}/pdf", jar)
    return unissued, pdf_status


def open_json(base, path, jar):
    """GET a JSON endpoint; return (status, parsed body)."""
    status, _, body = open_url(base, path, jar, accept="application/json")
    try:
        return status, json.loads(body or b"{}")
    except ValueError:
        return status, {}


def run_probe_hvq(base, password, db_path):
    """Run persona-probe --flow hvq and return its verdict dict."""
    cmd = _persona_probe_cmd(base, password, "hvq", db_path)
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=180)
    except (OSError, subprocess.TimeoutExpired):
        return {}
    try:
        return json.loads(proc.stdout.strip().splitlines()[-1])
    except (ValueError, IndexError):
        return {}


def probe_logo_replacement(base, password, mfa_file, attempts, db_path):
    if urllib.parse.urlsplit(base).hostname not in ("127.0.0.1", "::1", "localhost"):
        raise ValueError("logo replacement requires a disposable loopback stack")
    persona = load_probe("persona-probe")
    assets = load_probe("asset-probe")
    Path(mfa_file).touch(mode=0o600, exist_ok=True)
    persona.MFA_SECRETS_PATH = mfa_file
    admin, doctor = http.cookiejar.CookieJar(), http.cookiejar.CookieJar()
    checks = {}
    if not persona.signup_or_signin(base, admin, "pdf-logo-admin@example.test", password, "Synthetic Logo Admin"):
        raise ValueError("synthetic administrator sign-in failed")
    persona.provision_prescription_doctor(
        base, password, "pdf-logo-doctor@example.test", admin, doctor, checks, db_path=db_path
    )
    run = uuid.uuid4().hex
    device_status, _ = persona.register_device(base, doctor, run, "Synthetic PDF probe")
    if not all(checks.values()) or device_status != 200:
        raise ValueError("synthetic doctor or device setup failed")

    def send(path, jar, payload=None):
        status, data = open_json(base, path, jar) if payload is None else post_json(base, path, jar, payload)
        if status != 200:
            raise ValueError(f"{path} returned {status}: {data.get('code', '')}")
        return data

    def upload(data, filename, media):
        status, logo = assets.upload(base, "/api/clinic/logo", admin, data, filename, media)
        if status != 201:
            raise ValueError(f"synthetic logo upload returned {status}")
        return logo

    def publish(template, document):
        version = send(f"/api/templates/{template}/versions", admin, {"docJson": json.dumps(document)})["id"]
        current = send(f"/api/templates/{template}/publish", admin, {"versionId": version})["currentVersionId"]
        if current != version:
            raise ValueError("synthetic template version was not published")
        return version

    def capture(path):
        preview = send(f"{path}/preview", doctor)
        status, headers, pdf = open_url(base, f"{path}/pdf", doctor)
        if status != 200 or header_value(headers, "Content-Type") != "application/pdf":
            raise ValueError(f"issued PDF returned {status}")
        return preview, extract_pdf_text(pdf), sorted(stream for _, stream in image_objects(pdf)), pdf

    unpinned = upload(assets.PNG, "synthetic-unpinned.png", "image/png")
    original = upload(assets.JPEG, "synthetic-original.jpg", "image/jpeg")
    status, _, _ = open_url(base, f"/api/assets/{unpinned['id']}/url", admin)
    checks["unpinned_removed"] = status == 404 and assets.fetch_asset(unpinned["url"])[0] == 404
    patient = send("/api/patients", doctor, {"fullName": f"Synthetic PDF {run[:8]}"})["id"]
    verification_base = send("/api/pdf/config", doctor)["publicBaseUrl"]
    originals = []
    for orientation, document in (("portrait", persona.template_document("Paciente: {{patient.name}}")),
                                  ("landscape", persona.hvq_preset_document())):
        document["letterhead"]["logo_asset_id"] = original["id"]
        template = send("/api/templates", admin, {"name": f"Synthetic {orientation} {run}", "ownerType": "clinic"})["id"]
        version = publish(template, document)
        draft = send("/api/prescriptions", doctor, {"patientId": patient, "templateVersionId": version,
                     "clientId": f"{run}-{orientation}", "diagnosis": "Diagnóstico sintético", "validityDays": 3})
        path = f"/api/prescriptions/{draft['id']}"
        if not draft["items"]:
            draft = send(f"{path}/items", doctor, {"expectedRevision": draft["revision"], "medName": "Medicina sintética",
                         "dose": "10 mg", "route": "oral", "frequency": "diaria", "duration": "3 días", "quantityNumber": 3})
        signed = send(f"{path}/sign", doctor, persona.issue_fields(draft))
        qr = f"{verification_base}/verify/{signed['verification']['code']}"
        originals.append((orientation, document, template, path, qr, capture(path)))

    replacement = upload(assets.PNG, "synthetic-replacement.png", "image/png")
    clinic = send("/api/clinic", admin)
    checks["current_logo_replaced"] = clinic["logo"]["id"] == replacement["id"] and original["sha256"] != replacement["sha256"]
    checks["pinned_logo_still_readable"] = assets.fetch_asset(original["url"])[0] == 200
    status, _, _ = assets.http_json(base, "DELETE", f"/api/assets/{original['id']}", admin)
    checks["pinned_logo_delete_refused"] = status == 409
    checks["pinned_logo_private"] = assets.fetch_asset(original["url"].split("?", 1)[0])[0] == 403
    for orientation, document, template, path, qr, before in originals:
        document["letterhead"].update(logo_asset_id=replacement["id"], doctor_details="Nueva plantilla sintética")
        publish(template, document)
        preview, text, images, pdf = capture(path)
        box = media_box(pdf)
        expected = (A4_WIDTH, A4_HEIGHT) if orientation == "portrait" else (A4_HEIGHT, A4_WIDTH)
        checks[f"{orientation}_pinned_pdf"] = (
            preview == before[0] and preview["status"] == "signed" and preview["rxNumber"] > 0
            and [asset["assetId"] for asset in preview["imageSources"]] == [original["id"]]
            and text and text == before[1] and len(images) >= 2 and images == before[2]
            and box and all(abs(x-y) <= 1 for x, y in zip(box, expected))
            and issued_qr_payload(before[3], qr, attempts) == qr and issued_qr_payload(pdf, qr, attempts) == qr
        )
    checks = {key: bool(value) for key, value in checks.items()}
    return {"ok": True, "checks": checks} if all(checks.values()) else {"ok": False, "checks": checks, "error": "logo replacement checks failed"}


def probe(base, email, password, attempts, hvq=False, db_path=""):
    """Run the PDF probe; return the verdict dict."""
    checks = {}
    run = run_probe_hvq if hvq else run_probe
    verdict = run(base, password, db_path)
    checks["fixture"] = bool(verdict.get("ok"))
    prescription_id = verdict.get("prescription_id")
    code = verdict.get("code")
    flow = "hvq" if hvq else "rx"
    if not checks["fixture"] or not prescription_id or not code:
        return {
            "ok": False,
            "checks": checks,
            "base": base,
            "error": f"persona-probe --flow {flow} failed: "
            + str(verdict.get("error", "unknown")),
        }
    jar = sign_in(base, email, password)
    checks["doctor_session"] = jar is not None
    if jar is None:
        return {"ok": False, "checks": checks, "base": base, "error": "doctor sign-in failed"}

    status, headers, pdf = open_url(base, f"/api/prescriptions/{prescription_id}/pdf", jar)
    checks["signed_pdf"] = (
        status == 200
        and header_value(headers, "Content-Type").startswith("application/pdf")
        and pdf.startswith(b"%PDF-")
    )
    box = media_box(pdf)
    if hvq:
        checks["a4_media_box"] = bool(
            box
            and abs(box[0] - A4_HEIGHT) <= 1
            and abs(box[1] - A4_WIDTH) <= 1
        )
    else:
        checks["a4_media_box"] = bool(
            box
            and abs(box[0] - A4_WIDTH) <= 1
            and abs(box[1] - A4_HEIGHT) <= 1
        )
    disposition = disposition_filename(headers)
    checks["rfc5987_filename"] = bool(
        re.search(r"filename\*=UTF-8''", disposition)
        and re.search(r"filename=\"[^\"]+\"", disposition)
        and re.search(r"-receta-\d{2}-\d{2}-\d{4}-[^/\"]+\.pdf", disposition)
    )
    config_status, config = open_json(base, "/api/pdf/config", jar)
    public_base = config.get("publicBaseUrl")
    expected = f"{public_base}/verify/{code}"
    payload = issued_qr_payload(pdf, expected, attempts)
    checks["qr_payload"] = config_status == 200 and bool(public_base) and payload == expected
    status, verified = open_json(
        base, f"/api/verify/{urllib.parse.quote(code, safe='')}", http.cookiejar.CookieJar()
    )
    checks["qr_verification"] = (
        checks["qr_payload"] and status == 200
        and verified.get("status") == ("valid" if hvq else "superseded")
        and verified.get("rxNumber") == verdict.get("rx_number")
    )

    checks["draft_unissued_replay"], draft_pdf_status = draft_status(
        base, jar, verdict.get("template_id"), verdict.get("patient_id")
    )
    checks["draft_rejected"] = draft_pdf_status == 422

    text = extract_pdf_text(pdf)
    if hvq:
        checks["hvq_landscape_media_box"] = checks["a4_media_box"]
        for key, needle in (
            ("medicacion", "MEDICACIÓN"),
            ("indicaciones", "INDICACIONES"),
            ("cantidad", "CANTIDAD (EN"),
            ("cantidad_40", "40 (CUARENTA)"),
            ("observacion", "Observación:"),
            ("vigencia", "VIGENCIA"),
            ("prescriptor", "DATOS DEL PRESCRIPTOR"),
            ("doctor_license", "1803693264"),
            ("patient_hcl", "722846-774928"),
            ("recepcion", "RECEPCIÓN"),
        ):
            if key in ("cantidad", "cantidad_40"):
                checks[f"hvq_text_{key}"] = re.sub(r"\s+", "", needle) in re.sub(r"\s+", "", text)
            else:
                checks[f"hvq_text_{key}"] = needle in text
        checks["hvq_text_checkbox"] = ("☒" in text) or ("[X]" in text)

    ok = all(checks.values())
    result = {
        "ok": ok,
        "checks": {key: bool(value) for key, value in checks.items()},
        "base": base,
        "prescription_id": prescription_id,
        "code": code,
        "qr_payload": payload,
        "extracted_text": text[:4000],
    }
    if not ok:
        result["error"] = "one or more PDF checks failed"
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True)
    parser.add_argument("--email", default="")
    parser.add_argument("--password", default="ProbePass123!")
    parser.add_argument("--qr-attempts", type=int, default=10)
    parser.add_argument("--hvq", action="store_true", default=False)
    parser.add_argument("--logo-replacement-mfa")
    parser.add_argument("--db", default="")
    args = parser.parse_args()
    if args.logo_replacement_mfa:
        return probe_logo_replacement(
            args.base.rstrip("/"), args.password, args.logo_replacement_mfa, args.qr_attempts, args.db
        )
    email = args.email or (
        "probe-hvq-doctor@example.com" if args.hvq else "probe-rx-doctor@example.com"
    )
    return probe(
        args.base.rstrip("/"), email, args.password, args.qr_attempts, args.hvq, args.db
    )


if __name__ == "__main__":
    try:
        result = main()
    except Exception as exc:
        print(json.dumps({"error": str(exc)}))
        sys.exit(1)
    print(json.dumps(result))
    sys.exit(0 if result.get("ok") else 1)
