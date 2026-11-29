#!/usr/bin/env python3
"""Audit the Rust dependency tree in Cargo.lock against OSV.dev.

Stdlib only. The OSV database mirrors the RustSec advisory DB, so this
covers the same advisories as cargo-audit without a cargo toolchain step
(cargo-audit's crates.io release is stale and its prebuilt binaries are a
moving target — this script is neither).

Only registry (crates.io) packages are audited; path and git dependencies
are first-party or direct refs and are audited in their own repositories.

Usage: python scripts/audit_cargo.py [path-to-Cargo.lock] [--allowlist PATH]
Default lock: rust/python-bindings/Cargo.lock.
Default allowlist: scripts/audit_allowlist.json (next to this script).
Exit code: 0 = clean or every hit is allowlisted, 1 = unallowlisted advisory,
2 = unexpected error (including an expired allowlist).
"""

from __future__ import annotations

import datetime
import json
import re
import sys
import urllib.request
from pathlib import Path

OSV_BATCH_URL = "https://api.osv.dev/v1/querybatch"
TIMEOUT_SECONDS = 60
DEFAULT_ALLOWLIST = Path(__file__).with_name("audit_allowlist.json")


def load_registry_packages(lock_text: str) -> list[tuple[str, str]]:
    """Return (name, version) for every crates.io package in the lock."""
    packages: list[tuple[str, str]] = []
    blocks = re.findall(r"\[\[package\]\](.*?)(?=\[\[package\]\]|\Z)", lock_text, re.S)
    for block in blocks:
        name = re.search(r'^name = "([^"]+)"', block, re.M)
        version = re.search(r'^version = "([^"]+)"', block, re.M)
        source = re.search(r'^source = "([^"]+)"', block, re.M)
        if not (name and version):
            continue
        if source is None or "registry+" not in source.group(1):
            continue  # path/git dependency — not a crates.io release
        packages.append((name.group(1), version.group(1)))
    return packages


def load_allowlist(path: Path) -> tuple[datetime.date, dict[tuple[str, str], str]]:
    """Return the expiry date and {(package, advisory id): reason}."""
    data = json.loads(path.read_text(encoding="utf-8"))
    expires = datetime.date.fromisoformat(data["expires"])
    allowed: dict[tuple[str, str], str] = {}
    for entry in data.get("packages", []):
        package = entry["package"]
        reason = entry.get("reason", "")
        for advisory in entry.get("ids", []):
            allowed[(package, advisory)] = reason
    return expires, allowed


def main(argv: list[str]) -> int:
    allowlist_path = DEFAULT_ALLOWLIST
    positional: list[str] = []
    index = 0
    while index < len(argv):
        argument = argv[index]
        if argument == "--allowlist":
            index += 1
            if index >= len(argv):
                print("--allowlist requires a path", file=sys.stderr)
                return 2
            allowlist_path = Path(argv[index])
        elif argument.startswith("--allowlist="):
            allowlist_path = Path(argument.split("=", 1)[1])
        else:
            positional.append(argument)
        index += 1
    lock_path = positional[0] if positional else "rust/python-bindings/Cargo.lock"
    try:
        with open(lock_path, encoding="utf-8") as handle:
            packages = load_registry_packages(handle.read())
    except OSError as exc:
        print(f"cannot read {lock_path}: {exc}", file=sys.stderr)
        return 2

    if not packages:
        print(f"no registry packages found in {lock_path}")
        return 0

    try:
        expires, allowed = load_allowlist(allowlist_path)
    except OSError as exc:
        print(f"cannot read allowlist {allowlist_path}: {exc}", file=sys.stderr)
        return 2
    except (KeyError, TypeError, ValueError) as exc:
        print(f"invalid allowlist {allowlist_path}: {exc}", file=sys.stderr)
        return 2

    today = datetime.date.today()
    if today > expires:
        print(
            f"audit allowlist {allowlist_path} expired on {expires.isoformat()} "
            f"(today is {today.isoformat()}); review the advisories and update it",
            file=sys.stderr,
        )
        return 2

    queries = [
        {"package": {"name": name, "ecosystem": "crates.io"}, "version": version}
        for name, version in packages
    ]
    body = json.dumps({"queries": queries}).encode()
    request = urllib.request.Request(
        OSV_BATCH_URL, data=body, headers={"Content-Type": "application/json"}
    )
    try:
        with urllib.request.urlopen(request, timeout=TIMEOUT_SECONDS) as response:
            result = json.load(response)
    except Exception as exc:  # network/parse failures are hard errors, not "clean"
        print(f"OSV query failed: {exc}", file=sys.stderr)
        return 2

    results = result.get("results") or []
    hits = 0
    allowed_hits = 0
    unallowlisted = 0
    for index, (name, version) in enumerate(packages):
        entry = results[index] if index < len(results) else None
        vulns = entry.get("vulns") if isinstance(entry, dict) else None
        if not vulns:
            continue
        for vuln in vulns:
            hits += 1
            advisory_ids = [vuln.get("id", "")] + list(vuln.get("aliases") or [])
            reason = next(
                (
                    allowed.get((name, advisory))
                    for advisory in advisory_ids
                    if (name, advisory) in allowed
                ),
                None,
            )
            aliases = ", ".join(vuln.get("aliases") or [])
            summary = (vuln.get("summary") or vuln.get("details") or "").strip()
            marker = "ALLOWED" if reason is not None else "VULNERABLE"
            print(f"{marker}: {name} {version} — {vuln.get('id')}"
                  + (f" ({aliases})" if aliases else ""))
            if summary:
                print(f"   {summary[:160]}")
            if reason is None:
                unallowlisted += 1
            else:
                allowed_hits += 1
                print(f"   allowlisted until {expires.isoformat()}: {reason}")

    if hits:
        print(
            f"\n{hits} Rust advisory/advisories found in {lock_path} "
            f"({allowed_hits} allowlisted, {unallowlisted} blocking)"
        )
    else:
        print(f"cargo audit (OSV): {len(packages)} registry packages, no known vulnerabilities")
    return 1 if unallowlisted else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
