#!/usr/bin/env python3
# /// block
# name = "persona-docker-verify"
# summary = "Verify compose stack: build, up, auth + asset probes, recreate persistence, down."
# effects = "external"
# example = ["--dir", ".", "--port", "8080"]
# matches = ['docker compose (build|up|down)', '/api/assets']
#
# [returns]
# keys = ["ok", "checks", "port"]
# doc = "checks merges compose stages (deployed, health, recreated) with persona-probe and asset-probe checks; on failure exits non-zero with error plus partial checks"
#
# [params]
# dir = { type = "path", default = ".", help = "compose project directory (repo root), must hold docker-compose.yml" }
# port = { type = "int", default = 8080, min = 1, max = 65535, help = "host port the stack publishes" }
# email = { type = "str", default = "verify@example.com", help = "account email for the probe flow" }
# password = { type = "str", default = "VerifyPass123!", help = "account password for the probe flow" }
#
# [provenance]
# created = "2026-11-11"
# source = "promoted: session verification flow"
#
# [stamp]
# verified = "c43b5c02332f"
# ///
"""Verify the persona-sanus compose stack end to end and print one JSON verdict."""
import argparse
import json
import os
import subprocess
import sys
import time

ORDERED = [
    "deployed", "health", "home", "login", "dashboard", "signup", "enroll", "session",
    "signout", "session_after_signout", "signin", "recreated", "persistent_signin",
]
ASSETS = [
    "upload_image", "metadata", "quota_exceeded", "oversized_rejected",
    "webp_rejected", "svg_rejected", "signed_url_ttl", "signed_url_serves",
    "signed_url_tampered", "private_bucket", "logo_upload",
    "logo_excluded_from_quota", "template_publish_pins", "pinned_delete_refused",
]


def run_cmd(cmd, timeout, cwd=None):
    """Return True when the command exits 0 within timeout."""
    try:
        proc = subprocess.run(
            cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout,
            env={**os.environ, "PERSONA_ENV": "test"},
        )
        return proc.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def run_block(name, params, timeout):
    """Run one block through caveman-blocks; return (ok, parsed JSON or {})."""
    cmd = ["caveman-blocks", "run", name] + params
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except OSError:
        return False, {}
    try:
        return proc.returncode == 0, json.loads(proc.stdout.strip().splitlines()[-1])
    except (ValueError, IndexError):
        return False, {"error": proc.stderr.strip() or "block returned no valid JSON"}


def verify(project_dir, port, email, password):
    """Bring the stack up, probe it, recreate it, sign in again, tear it down."""
    checks = {}
    base = f"http://127.0.0.1:{port}"
    project_dir = os.path.abspath(project_dir)

    try:
        run_cmd(["docker", "compose", "down", "-v"], 120, cwd=project_dir)
        checks["built"] = run_cmd(["docker", "compose", "build"], 1800, cwd=project_dir)
        checks["deployed"] = run_cmd(["docker", "compose", "up", "-d"], 300, cwd=project_dir)
        if not (checks["built"] and checks["deployed"]):
            return {"error": "compose build or up failed", "checks": checks, "port": port}

        _, health = run_block(
            "wait-health",
            ["--url", base + "/health", "--timeout", "120", "--interval", "2"],
            180,
        )
        checks["health"] = bool(health.get("ok"))
        if not checks["health"]:
            return {"error": "container never healthy", "checks": checks, "port": port}

        ok, probe = run_block(
            "persona-probe",
            ["--base", base, "--email", email, "--password", password],
            120,
        )
        checks.update(probe.get("checks", {}))
        if not ok:
            return {
                "error": "persona-probe failed: " + probe.get("error", "unknown"),
                "checks": checks, "port": port,
            }

        ok, assets = run_block(
            "asset-probe",
            ["--base", base, "--email", email, "--password", password],
            240,
        )
        checks.update(assets.get("checks", {}))
        if not ok:
            return {
                "error": "asset-probe failed: " + assets.get("error", "unknown"),
                "checks": checks, "port": port,
            }
        time.sleep(30)

        checks["recreated"] = run_cmd(
            ["docker", "compose", "up", "-d", "--force-recreate"], 300, cwd=project_dir
        )
        if not checks["recreated"]:
            return {"error": "recreate failed", "checks": checks, "port": port}
        _, health = run_block(
            "wait-health",
            ["--url", base + "/health", "--timeout", "120", "--interval", "2"],
            180,
        )
        checks["health_after_recreate"] = bool(health.get("ok"))
        if not checks["health_after_recreate"]:
            return {"error": "container never healthy after recreate", "checks": checks, "port": port}
        ok, probe = run_block(
            "persona-probe",
            ["--base", base, "--email", email, "--password", password, "--flow", "signin"],
            120,
        )
        checks["persistent_signin"] = bool(probe.get("checks", {}).get("signin"))
        checks.update({f"signin_{k}": v for k, v in probe.get("checks", {}).items()})
        if not ok:
            return {
                "error": "post-recreate signin failed: " + probe.get("error", "unknown"),
                "checks": checks, "port": port,
            }
    finally:
        run_cmd(["docker", "compose", "down"], 120, cwd=project_dir)

    wanted = ORDERED + ["health_after_recreate"] + ASSETS
    ok = all(checks.get(name) for name in wanted)
    verdict = {
        "ok": ok,
        "checks": {name: bool(checks.get(name)) for name in wanted},
        "port": port,
    }
    if not ok:
        verdict["error"] = "one or more checks failed"
    return verdict


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dir", default=".")
    parser.add_argument("--port", type=int, default=8080)
    parser.add_argument("--email", default="verify@example.com")
    parser.add_argument("--password", default="VerifyPass123!")
    args = parser.parse_args()
    return verify(args.dir, args.port, args.email, args.password)


if __name__ == "__main__":
    try:
        result = main()
    except Exception as exc:
        print(json.dumps({"error": str(exc)}))
        sys.exit(1)
    print(json.dumps(result))
    sys.exit(0 if result.get("ok") else 1)
