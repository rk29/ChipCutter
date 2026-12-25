#!/usr/bin/env python3
"""Unit tests for scripts/extract_release_notes.py."""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import extract_release_notes as ern  # noqa: E402

_RAW_MENTION_RE = re.compile(r"(?<![A-Za-z0-9._%+\-`])@[A-Za-z0-9][A-Za-z0-9_-]*(?!`)")


class TestExtractReleaseNotes(unittest.TestCase):
    def test_escape_github_mentions_wraps_gherkin_tags_without_touching_emails(self) -> None:
        self.assertEqual(
            ern.escape_github_mentions("0 @ignore, 0 @disabled, 0 unsupported"),
            "0 `@ignore`, 0 `@disabled`, 0 unsupported",
        )
        self.assertEqual(
            ern.escape_github_mentions("(@ignore/@disabled)"),
            "(`@ignore`/`@disabled`)",
        )
        # Already-backticked tags must not be double-wrapped.
        self.assertEqual(
            ern.escape_github_mentions("0 `@ignore`, 0 `@disabled`"),
            "0 `@ignore`, 0 `@disabled`",
        )
        # Email addresses must remain untouched.
        self.assertEqual(
            ern.escape_github_mentions("Contact dev+team@example.com for help"),
            "Contact dev+team@example.com for help",
        )

    def test_real_metainfo_releases_contain_zero_unquoted_github_mentions(self) -> None:
        for version in ("v0.52.0", "v0.51.0", "v0.50.0", "v0.49.0", "v0.48.0"):
            notes = ern.extract_notes(ern.DEFAULT_METAINFO, version)
            self.assertIsNotNone(notes, f"missing release notes for {version}")
            assert notes is not None
            stray = _RAW_MENTION_RE.findall(notes)
            self.assertEqual(
                stray,
                [],
                f"{version} release notes contain unquoted @mentions that GitHub treats as contributors: {stray}",
            )

        v52 = ern.extract_notes(ern.DEFAULT_METAINFO, "v0.52.0")
        assert v52 is not None
        self.assertIn("0 `@ignore`, 0 `@disabled`", v52)


if __name__ == "__main__":
    unittest.main()
