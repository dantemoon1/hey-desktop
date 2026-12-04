#!/usr/bin/env python3
"""Generate the Sparkle appcast for a HEY Desktop release."""

from __future__ import annotations

import argparse
from datetime import UTC, datetime
from email.utils import format_datetime
from pathlib import Path
from xml.sax.saxutils import escape

SPARKLE_NS = "http://www.andymatuschak.org/xml-namespaces/sparkle"
DC_NS = "http://purl.org/dc/elements/1.1/"


def xml_text(value: str) -> str:
    return escape(value)


def xml_attr(value: str) -> str:
    return escape(value, {'"': "&quot;"})


def build_appcast(
    *,
    version: str,
    zip_path: Path,
    url: str,
    signature: str,
    minimum_system_version: str,
    release_notes_url: str,
) -> str:
    length = zip_path.stat().st_size
    pub_date = format_datetime(datetime.now(UTC), usegmt=True)
    return f'''<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="{SPARKLE_NS}" xmlns:dc="{DC_NS}">
  <channel>
    <title>HEY Desktop Updates</title>
    <link>{xml_text(url)}</link>
    <description>Release updates for HEY Desktop.</description>
    <language>en</language>
    <item>
      <title>HEY Desktop {xml_text(version)}</title>
      <sparkle:releaseNotesLink>{xml_text(release_notes_url)}</sparkle:releaseNotesLink>
      <pubDate>{pub_date}</pubDate>
      <sparkle:version>{xml_text(version)}</sparkle:version>
      <sparkle:shortVersionString>{xml_text(version)}</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>{xml_text(minimum_system_version)}</sparkle:minimumSystemVersion>
      <enclosure url="{xml_attr(url)}" length="{length}" type="application/octet-stream" sparkle:edSignature="{xml_attr(signature)}" />
    </item>
  </channel>
</rss>
'''


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--zip", required=True, type=Path)
    parser.add_argument("--url", required=True)
    parser.add_argument("--signature", required=True)
    parser.add_argument("--min-system-version", default="13.0")
    parser.add_argument("--release-notes-url", required=True)
    parser.add_argument("--output", required=True, type=Path)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    appcast = build_appcast(
        version=args.version,
        zip_path=args.zip,
        url=args.url,
        signature=args.signature,
        minimum_system_version=args.min_system_version,
        release_notes_url=args.release_notes_url,
    )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(appcast)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
