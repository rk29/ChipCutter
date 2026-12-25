#!/usr/bin/env python3
"""Extract Markdown release highlights from AppStream metainfo.xml.

Reads `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`, locates the
`<release version="...">` entry matching the requested version (with or without
a leading `v`), and formats its `<p>` summary and `<li>` items as concise
Markdown highlights suitable for GitHub Release notes.

Uses only the Python 3 standard library.
"""

from __future__ import annotations

import argparse
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_METAINFO = (
    REPO_ROOT / "packaging" / "flatpak" / "io.github.rk29.ChipCutter.metainfo.xml"
)


def normalize_ws(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


# Match standalone `@tag` tokens (e.g. Gherkin `@ignore`, `@disabled`) that are
# not part of an email address and not already wrapped in Markdown backticks so
# GitHub Releases does not treat them as `@username` mentions/contributors.
_UNQUOTED_AT_TAG_RE = re.compile(r"(?<![A-Za-z0-9._%+\-`])(@[A-Za-z0-9][A-Za-z0-9_-]*)(?!`)")


def escape_github_mentions(text: str) -> str:
    """Wrap standalone `@tag` tokens in Markdown inline code backticks."""
    return _UNQUOTED_AT_TAG_RE.sub(r"`\1`", text)


def extract_notes(metainfo_path: Path, version: str) -> str | None:
    target = version.lstrip("v").strip()
    tree = ET.parse(metainfo_path)
    root = tree.getroot()

    releases = root.find("releases")
    if releases is None:
        return None

    matched = None
    for rel in releases.findall("release"):
        if (rel.attrib.get("version") or "").strip() == target:
            matched = rel
            break

    if matched is None:
        return None

    desc = matched.find("description")
    if desc is None:
        return None

    lines: list[str] = ["## Highlights", ""]
    has_content = False

    for child in desc:
        if child.tag == "p":
            para = escape_github_mentions(normalize_ws("".join(child.itertext())))
            if para:
                lines.append(para)
                lines.append("")
                has_content = True
        elif child.tag == "ul":
            bullets: list[str] = []
            for li in child.findall("li"):
                item = escape_github_mentions(normalize_ws("".join(li.itertext())))
                if item:
                    bullets.append(f"- {item}")
            if bullets:
                lines.extend(bullets)
                lines.append("")
                has_content = True

    if not has_content:
        return None

    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Extract Markdown release highlights from AppStream metainfo.xml."
    )
    parser.add_argument(
        "version",
        help="Release version to extract (e.g. 0.29.1 or v0.29.1).",
    )
    parser.add_argument(
        "--metainfo",
        type=Path,
        default=DEFAULT_METAINFO,
        help="Path to AppStream metainfo.xml.",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="Optional output Markdown file path (writes to stdout if omitted).",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="Exit non-zero if no matching release entry is found.",
    )
    args = parser.parse_args()

    notes = extract_notes(args.metainfo, args.version)
    if notes is None:
        msg = (
            f"No AppStream <release version=\"{args.version.lstrip('v')}\"> "
            f"description found in {args.metainfo}"
        )
        print(f"::warning::{msg}", file=sys.stderr)
        if args.strict:
            return 1
        notes = ""

    if args.output is not None:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(notes, encoding="utf-8")
    else:
        sys.stdout.write(notes)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
