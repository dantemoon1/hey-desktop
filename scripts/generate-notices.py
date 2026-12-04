#!/usr/bin/env python3
"""Generate third-party license notices for distributable builds."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "third-party" / "THIRD-PARTY-NOTICES.md"


def markdown_cell(value: object) -> str:
    text = str(value or "").strip()
    return text.replace("|", "\\|").replace("\n", " ")


def public_url(package: dict) -> str:
    for key in ("repository", "homepage"):
        value = package.get(key)
        if isinstance(value, str) and value.startswith(("https://", "http://")):
            return value
    source = package.get("source") or ""
    if source.startswith("registry+"):
        return f"https://crates.io/crates/{package['name']}"
    if source.startswith("git+"):
        url = source[4:].split("?", 1)[0].split("#", 1)[0]
        if url.startswith(("https://", "http://")):
            return url
    return ""


def license_name(package: dict) -> str:
    value = package.get("license")
    if isinstance(value, str) and value.strip():
        return value.strip()
    value = package.get("license_file")
    if isinstance(value, str) and value.strip():
        return Path(value).name
    return "Not specified"


def generate() -> str:
    metadata = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT,
        check=True,
        text=True,
        stdout=subprocess.PIPE,
    ).stdout
    data = json.loads(metadata)
    workspace_ids = set(data.get("workspace_members", []))
    packages = [
        package
        for package in data["packages"]
        if package["id"] not in workspace_ids and package["name"] != "hey-desktop"
    ]
    packages.sort(key=lambda package: (package["name"], package["version"]))

    lines = [
        "# Third-Party Notices",
        "",
        "HEY Desktop bundles the official HEY CLI v1.7.0, distributed under the MIT License; see `third-party/hey-cli-LICENSE.md`. The application is built with Rune, distributed under the MIT License; see `third-party/rune-LICENSE`. macOS builds bundle Sparkle v2.10.1 for automatic updates, distributed under the MIT License; see `third-party/sparkle-LICENSE`.",
        "",
        "The Rust packages resolved by the locked dependency graph are listed below. License identifiers and repository links are reported by each package's published Cargo metadata.",
        "",
        "| Crate | Version | License | Repository |",
        "| --- | --- | --- | --- |",
    ]
    for package in packages:
        lines.append(
            "| {} | {} | {} | {} |".format(
                markdown_cell(package["name"]),
                markdown_cell(package["version"]),
                markdown_cell(license_name(package)),
                markdown_cell(public_url(package)),
            )
        )
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    expected = generate()
    if "--check" in sys.argv[1:]:
        if not OUTPUT.exists() or OUTPUT.read_text() != expected:
            print(
                "third-party/THIRD-PARTY-NOTICES.md is out of date; run `python3 scripts/generate-notices.py`.",
                file=sys.stderr,
            )
            return 1
        return 0
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(expected)
    print(f"Wrote {OUTPUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
