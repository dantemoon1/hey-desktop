#!/usr/bin/env python3
"""Unit check for scripts/generate-appcast.py."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "generate-appcast.py"
SPARKLE = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"


def main() -> int:
    with tempfile.TemporaryDirectory() as directory:
        scratch = Path(directory)
        archive = scratch / "update.zip"
        archive.write_bytes(b"hey-desktop-test-archive")
        output = scratch / "appcast.xml"
        subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--version",
                "0.1.2",
                "--zip",
                str(archive),
                "--url",
                "https://example.test/HEY Desktop.zip?x=1&y=2",
                "--signature",
                "signature+with/special=chars",
                "--release-notes-url",
                "https://example.test/releases/tag/v0.1.2?a=1&b=2",
                "--output",
                str(output),
            ],
            check=True,
        )
        root = ET.parse(output).getroot()
        item = root.find("./channel/item")
        assert root.tag == "rss"
        assert item is not None
        assert item.findtext(f"{SPARKLE}version") == "0.1.2"
        assert item.findtext(f"{SPARKLE}shortVersionString") == "0.1.2"
        assert item.findtext(f"{SPARKLE}minimumSystemVersion") == "13.0"
        assert (
            item.findtext(f"{SPARKLE}releaseNotesLink")
            == "https://example.test/releases/tag/v0.1.2?a=1&b=2"
        )
        enclosure = item.find("enclosure")
        assert enclosure is not None
        assert enclosure.attrib["url"] == "https://example.test/HEY Desktop.zip?x=1&y=2"
        assert enclosure.attrib["length"] == str(archive.stat().st_size)
        assert enclosure.attrib["type"] == "application/octet-stream"
        assert enclosure.attrib[f"{SPARKLE}edSignature"] == "signature+with/special=chars"
        assert item.findtext("pubDate")
    print("generate-appcast.py unit check passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
