#!/usr/bin/env python3
"""Build a platform wheel for the optional gossamer-browser sidecar.

The sidecar is a prebuilt native executable, not a Python extension. This
script avoids a Python build backend so the release workflow can package the
exact binary produced by Cargo and give the wheel the correct platform tag.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import re
import stat
import zipfile
from pathlib import Path

DIST_NAME = "gossamer-browser"
PACKAGE_NAME = "gossamer_browser"
DESCRIPTION = "Hardened optional browser renderer sidecar for gossamer"


def wheel_hash(data: bytes) -> str:
    digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=")
    return f"sha256={digest.decode('ascii')}"


def write_member(
    archive: zipfile.ZipFile,
    name: str,
    data: bytes,
    mode: int = 0o644,
) -> None:
    info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = (stat.S_IFREG | mode) << 16
    archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


def parse_version(manifest: Path) -> str:
    text = manifest.read_text(encoding="utf-8")
    match = re.search(r'(?m)^version\s*=\s*"([^"]+)"\s*$', text)
    if not match:
        raise SystemExit(f"cannot read package version from {manifest}")
    return match.group(1)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--platform-tag", required=True)
    parser.add_argument("--out-dir", required=True, type=Path)
    parser.add_argument("--version", default=None)
    parser.add_argument("--manifest", type=Path, default=Path(__file__).parents[1] / "Cargo.toml")
    parser.add_argument("--license", type=Path, default=Path(__file__).parents[3] / "LICENSE")
    parser.add_argument("--readme", type=Path, default=Path(__file__).parents[1] / "README.md")
    parser.add_argument("--generator", default="gossamer-browser-packaging")
    args = parser.parse_args()

    binary = args.binary.resolve()
    if not binary.is_file():
        raise SystemExit(f"sidecar binary does not exist: {binary}")

    version = args.version or parse_version(args.manifest)
    binary_name = (
        "gossamer-browser.exe"
        if args.platform_tag.startswith("win")
        else "gossamer-browser"
    )
    if binary.name != binary_name:
        raise SystemExit(
            f"sidecar binary must be named {binary_name} for {args.platform_tag} "
            f"(got {binary.name}); rename it first"
        )

    args.out_dir.mkdir(parents=True, exist_ok=True)
    wheel_name = f"{PACKAGE_NAME}-{version}-py3-none-{args.platform_tag}.whl"
    wheel_path = args.out_dir / wheel_name
    dist_info = f"{PACKAGE_NAME}-{version}.dist-info"

    package_source = Path(__file__).with_name(PACKAGE_NAME) / "__init__.py"
    package_init = package_source.read_bytes()
    binary_data = binary.read_bytes()
    license_data = args.license.read_bytes() if args.license.is_file() else b""
    readme_data = args.readme.read_bytes() if args.readme.is_file() else b""

    metadata = [
        "Metadata-Version: 2.3",
        f"Name: {DIST_NAME}",
        f"Version: {version}",
        f"Summary: {DESCRIPTION}",
        "Home-page: https://github.com/opticsWolf/gossamer",
        "License: MIT OR Apache-2.0",
        "License-File: LICENSE",
        "Requires-Python: >=3.10",
        "Classifier: Programming Language :: Python :: 3",
        "Classifier: Programming Language :: Rust",
        "Classifier: Topic :: Internet :: WWW/HTTP :: Indexing/Search",
        "Description-Content-Type: text/markdown",
        "",
    ]
    if readme_data:
        metadata.append(readme_data.decode("utf-8", errors="replace"))
    metadata_text = "\n".join(metadata).rstrip() + "\n"

    wheel_text = "\n".join(
        [
            "Wheel-Version: 1.0",
            f"Generator: {args.generator}",
            "Root-Is-Purelib: false",
            f"Tag: py3-none-{args.platform_tag}",
            "",
        ]
    )
    entry_points = "\n".join(
        [
            "[console_scripts]",
            "gossamer-browser = gossamer_browser:main",
            "",
        ]
    )
    top_level = f"{PACKAGE_NAME}\n"

    members: list[tuple[str, bytes, int]] = [
        (f"{PACKAGE_NAME}/__init__.py", package_init, 0o644),
        (f"{PACKAGE_NAME}/bin/{binary_name}", binary_data, 0o755),
        (f"{dist_info}/METADATA", metadata_text.encode(), 0o644),
        (f"{dist_info}/WHEEL", wheel_text.encode(), 0o644),
        (f"{dist_info}/entry_points.txt", entry_points.encode(), 0o644),
        (f"{dist_info}/top_level.txt", top_level.encode(), 0o644),
    ]
    if license_data:
        members.append((f"{dist_info}/licenses/LICENSE", license_data, 0o644))

    record_rows: list[str] = []
    for name, data, _ in members:
        record_rows.append(f"{name},{wheel_hash(data)},{len(data)}")
    record = "\n".join(record_rows + [f"{dist_info}/RECORD,,", ""])
    members.append((f"{dist_info}/RECORD", record.encode(), 0o644))

    with zipfile.ZipFile(wheel_path, "w") as archive:
        for name, data, mode in members:
            write_member(archive, name, data, mode)

    print(wheel_path)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
