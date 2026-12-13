#!/usr/bin/env python3
"""Unit, negative-invariant, CLI, and HTML/JS integrity tests for BDD code coverage telemetry (p43-m2)."""

from __future__ import annotations

import copy
import json
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import update_progression as up  # noqa: E402


def _make_metric_block(
    total: int,
    only_ip: int,
    only_cli: int,
    only_gui: int,
    sh_ip_cli: int,
    sh_ip_gui: int,
    sh_cli_gui: int,
    sh_all_3: int,
) -> dict[str, Any]:
    """Construct a mathematically exact MetricBlock from disjoint 3-set Venn regions."""
    shared_2 = sh_ip_cli + sh_ip_gui + sh_cli_gui
    ip_cov = only_ip + sh_ip_cli + sh_ip_gui + sh_all_3
    cli_cov = only_cli + sh_ip_cli + sh_cli_gui + sh_all_3
    gui_cov = only_gui + sh_ip_gui + sh_cli_gui + sh_all_3
    comb_cov = only_ip + only_cli + only_gui + shared_2 + sh_all_3
    uncovered = total - comb_cov
    assert uncovered >= 0, "total must be >= combined covered"

    def pct(cov: int) -> float:
        return round(100.0 * cov / total, 2) if total > 0 else 0.0

    return {
        "total": total,
        "in_process": {"covered": ip_cov, "pct": pct(ip_cov)},
        "cli": {"covered": cli_cov, "pct": pct(cli_cov)},
        "gui": {"covered": gui_cov, "pct": pct(gui_cov)},
        "combined": {"covered": comb_cov, "pct": pct(comb_cov)},
        "overlap": {
            "only_in_process": only_ip,
            "only_cli": only_cli,
            "only_gui": only_gui,
            "shared_2": shared_2,
            "shared_all_3": sh_all_3,
            "total_covered": comb_cov,
            "uncovered": uncovered,
            "shared_2_pairs": {
                "in_process_cli": sh_ip_cli,
                "in_process_gui": sh_ip_gui,
                "cli_gui": sh_cli_gui,
            },
        },
    }


def _sum_metric_blocks(blocks: list[dict[str, Any]]) -> dict[str, Any]:
    total = sum(b["total"] for b in blocks)
    only_ip = sum(b["overlap"]["only_in_process"] for b in blocks)
    only_cli = sum(b["overlap"]["only_cli"] for b in blocks)
    only_gui = sum(b["overlap"]["only_gui"] for b in blocks)
    sh_ip_cli = sum(b["overlap"]["shared_2_pairs"]["in_process_cli"] for b in blocks)
    sh_ip_gui = sum(b["overlap"]["shared_2_pairs"]["in_process_gui"] for b in blocks)
    sh_cli_gui = sum(b["overlap"]["shared_2_pairs"]["cli_gui"] for b in blocks)
    sh_all_3 = sum(b["overlap"]["shared_all_3"] for b in blocks)
    return _make_metric_block(
        total=total,
        only_ip=only_ip,
        only_cli=only_cli,
        only_gui=only_gui,
        sh_ip_cli=sh_ip_cli,
        sh_ip_gui=sh_ip_gui,
        sh_cli_gui=sh_cli_gui,
        sh_all_3=sh_all_3,
    )


def make_valid_coverage_ledger() -> dict[str, Any]:
    """Build a complete, mathematically exact `schema_version = 1` coverage ledger."""
    crates: list[dict[str, Any]] = []
    for idx, name in enumerate(sorted(up.COVERAGE_CORE_CRATES)):
        crates.append(
            {
                "name": name,
                "group": "core",
                "files": 3 + (idx % 5),
                "lines": _make_metric_block(
                    total=1000 + idx * 50,
                    only_ip=20 + idx,
                    only_cli=10 + (idx % 4),
                    only_gui=35 + (idx % 7),
                    sh_ip_cli=40,
                    sh_ip_gui=60,
                    sh_cli_gui=15,
                    sh_all_3=500 + idx * 20,
                ),
                "branches": _make_metric_block(
                    total=400 + idx * 20,
                    only_ip=8 + (idx % 3),
                    only_cli=5 + (idx % 2),
                    only_gui=14 + (idx % 5),
                    sh_ip_cli=16,
                    sh_ip_gui=24,
                    sh_cli_gui=6,
                    sh_all_3=170 + idx * 8,
                ),
            }
        )
    for idx, name in enumerate(sorted(up.COVERAGE_SAMPLE_FIXTURE_CRATES)):
        crates.append(
            {
                "name": name,
                "group": "samples_fixtures",
                "files": 2 + idx,
                "lines": _make_metric_block(
                    total=500 + idx * 100,
                    only_ip=12,
                    only_cli=4,
                    only_gui=18,
                    sh_ip_cli=10,
                    sh_ip_gui=20,
                    sh_cli_gui=6,
                    sh_all_3=180 + idx * 20,
                ),
                "branches": _make_metric_block(
                    total=180 + idx * 40,
                    only_ip=4,
                    only_cli=2,
                    only_gui=7,
                    sh_ip_cli=5,
                    sh_ip_gui=8,
                    sh_cli_gui=3,
                    sh_all_3=55 + idx * 10,
                ),
            }
        )

    core_crates = [c for c in crates if c["group"] == "core"]
    core_lines = _sum_metric_blocks([c["lines"] for c in core_crates])
    core_branches = _sum_metric_blocks([c["branches"] for c in core_crates])
    all_lines = _sum_metric_blocks([c["lines"] for c in crates])
    all_branches = _sum_metric_blocks([c["branches"] for c in crates])

    def _hist_scope(ln: dict[str, Any], br: dict[str, Any]) -> dict[str, Any]:
        return {
            "lines_pct": ln["combined"]["pct"],
            "lines_covered": ln["combined"]["covered"],
            "lines_total": ln["total"],
            "branches_pct": br["combined"]["pct"],
            "branches_covered": br["combined"]["covered"],
            "branches_total": br["total"],
            "in_process_lines_pct": ln["in_process"]["pct"],
            "cli_lines_pct": ln["cli"]["pct"],
            "gui_lines_pct": ln["gui"]["pct"],
            "in_process_branches_pct": br["in_process"]["pct"],
            "cli_branches_pct": br["cli"]["pct"],
            "gui_branches_pct": br["gui"]["pct"],
        }

    return {
        "schema_version": 1,
        "description": (
            "Behavior-test-only line and branch code coverage measured via chip-bdd "
            "bdd-report across in-process, cli, gui, and deduplicated combined LLVM profiles."
        ),
        "latest": {
            "generated_utc": "2026-12-13T12:00:00Z",
            "git_sha": "6d84e03",
            "git_tag": "v0.42.0",
            "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            "profile": "bdd-coverage",
            "drivers_executed": ["in-process", "cli", "gui"],
            "bdd_scenarios": {
                "active": 240,
                "in_process": "240/240",
                "cli": "208/208",
                "gui": "239/239",
                "total_executions": 687,
            },
            "excluded_binary_wrappers": [
                "crates/chip-cli/src/main.rs",
                "crates/chip-gui/src/main.rs",
                "crates/chip-gui/src/linux_gsettings.rs",
            ],
            "scopes": {
                "core_18": {
                    "crate_count": 18,
                    "lines": core_lines,
                    "branches": core_branches,
                },
                "all_20": {
                    "crate_count": 20,
                    "lines": all_lines,
                    "branches": all_branches,
                },
            },
            "crates": crates,
            "verification": {
                "set_union_exact_lines": True,
                "set_union_exact_branches": True,
                "bounds_verified": True,
                "overlap_partition_verified": True,
            },
        },
        "history": [
            {
                "label": "v0.42.0",
                "git_sha": "6d84e03",
                "generated_utc": "2026-12-13T12:00:00Z",
                "core_18": _hist_scope(core_lines, core_branches),
                "all_20": _hist_scope(all_lines, all_branches),
            }
        ],
    }


class TestCoverageLedgerValidation(unittest.TestCase):
    def test_valid_ledger_passes_validation_and_file_load(self) -> None:
        ledger = make_valid_coverage_ledger()
        self.assertEqual(up.check_coverage_ledger_invariants(ledger), [])
        validated = up.validate_coverage_ledger(ledger)
        self.assertIs(validated, ledger)

        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "bdd-coverage.json"
            path.write_text(json.dumps(ledger), encoding="utf-8")
            loaded = up.load_coverage_ledger(path)
            self.assertEqual(loaded, ledger)

    def test_missing_ledger_returns_none_gracefully(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            missing = Path(tmpdir) / "does-not-exist.json"
            self.assertIsNone(up.load_coverage_ledger(missing))

    def test_rejects_unknown_schema_version(self) -> None:
        for bad_sv in (0, 2, "1", True, None):
            ledger = make_valid_coverage_ledger()
            ledger["schema_version"] = bad_sv
            with self.subTest(schema_version=bad_sv):
                with self.assertRaises(ValueError) as ctx:
                    up.validate_coverage_ledger(ledger)
                self.assertIn("schema_version", str(ctx.exception))

    def test_rejects_double_counted_combined_exceeding_sum_and_total(self) -> None:
        # Case 1: combined.covered exceeds sum(drivers) on a crate
        ledger = make_valid_coverage_ledger()
        cr_ln = ledger["latest"]["crates"][0]["lines"]
        cr_ln["total"] = 5000
        cr_ln["combined"]["covered"] = (
            cr_ln["in_process"]["covered"] + cr_ln["cli"]["covered"] + cr_ln["gui"]["covered"] + 1
        )
        cr_ln["combined"]["pct"] = round(100.0 * cr_ln["combined"]["covered"] / cr_ln["total"], 2)
        with self.assertRaises(ValueError) as ctx:
            up.validate_coverage_ledger(ledger)
        self.assertIn("double-counting", str(ctx.exception))

        # Case 2: combined.covered set to naive sum (exceeding true deduplicated union)
        ledger2 = make_valid_coverage_ledger()
        sc_br = ledger2["latest"]["scopes"]["core_18"]["branches"]
        naive = sc_br["in_process"]["covered"] + sc_br["cli"]["covered"] + sc_br["gui"]["covered"]
        sc_br["combined"]["covered"] = min(naive, sc_br["total"])
        sc_br["combined"]["pct"] = round(100.0 * sc_br["combined"]["covered"] / sc_br["total"], 2)
        with self.assertRaises(ValueError):
            up.validate_coverage_ledger(ledger2)

    def test_rejects_combined_less_than_max_driver(self) -> None:
        ledger = make_valid_coverage_ledger()
        sc_ln = ledger["latest"]["scopes"]["core_18"]["lines"]
        max_drv = max(
            sc_ln["in_process"]["covered"],
            sc_ln["cli"]["covered"],
            sc_ln["gui"]["covered"],
        )
        sc_ln["combined"]["covered"] = max_drv - 1
        sc_ln["combined"]["pct"] = round(100.0 * (max_drv - 1) / sc_ln["total"], 2)
        with self.assertRaises(ValueError) as ctx:
            up.validate_coverage_ledger(ledger)
        self.assertIn("< max(drivers)", str(ctx.exception))

    def test_rejects_overlap_partition_and_inclusion_exclusion_violations(self) -> None:
        # Broken partition sum: only_gui bumped by +1
        ledger = make_valid_coverage_ledger()
        ledger["latest"]["scopes"]["core_18"]["lines"]["overlap"]["only_gui"] += 1
        with self.assertRaises(ValueError) as ctx:
            up.validate_coverage_ledger(ledger)
        self.assertIn("overlap partition sum", str(ctx.exception))

        # Clever tampering preserving bucket sum == combined.covered, but violating
        # weighted inclusion-exclusion (moving 10 from shared_all_3 to shared_2)
        ledger2 = make_valid_coverage_ledger()
        ov = ledger2["latest"]["scopes"]["core_18"]["lines"]["overlap"]
        ov["shared_all_3"] -= 10
        ov["shared_2"] += 10
        ov["shared_2_pairs"]["in_process_cli"] += 10
        with self.assertRaises(ValueError) as ctx2:
            up.validate_coverage_ledger(ledger2)
        self.assertIn("inclusion-exclusion", str(ctx2.exception))

    def test_rejects_covered_plus_missed_or_uncovered_mismatch(self) -> None:
        ledger = make_valid_coverage_ledger()
        ledger["latest"]["scopes"]["all_20"]["branches"]["overlap"]["uncovered"] += 5
        with self.assertRaises(ValueError) as ctx:
            up.validate_coverage_ledger(ledger)
        self.assertIn("uncovered", str(ctx.exception))

        # Explicit optional `missed` field inconsistent with `total`
        ledger2 = make_valid_coverage_ledger()
        comb = ledger2["latest"]["scopes"]["core_18"]["lines"]["combined"]
        comb["missed"] = ledger2["latest"]["scopes"]["core_18"]["lines"]["total"] - comb["covered"] + 1
        with self.assertRaises(ValueError) as ctx2:
            up.validate_coverage_ledger(ledger2)
        self.assertIn("missed", str(ctx2.exception))

    def test_rejects_false_verification_flag_and_excluded_chip_bdd(self) -> None:
        ledger = make_valid_coverage_ledger()
        ledger["latest"]["verification"]["set_union_exact_lines"] = False
        with self.assertRaises(ValueError) as ctx:
            up.validate_coverage_ledger(ledger)
        self.assertIn("set_union_exact_lines", str(ctx.exception))

        ledger2 = make_valid_coverage_ledger()
        fake_bdd = copy.deepcopy(ledger2["latest"]["crates"][0])
        fake_bdd["name"] = "chip-bdd"
        ledger2["latest"]["crates"].append(fake_bdd)
        with self.assertRaises(ValueError) as ctx2:
            up.validate_coverage_ledger(ledger2)
        self.assertIn("chip-bdd", str(ctx2.exception))

    def test_rejects_absolute_path_and_invalid_json_file(self) -> None:
        ledger = make_valid_coverage_ledger()
        ledger["latest"]["excluded_binary_wrappers"].append("/home/dev/ChipCutter/crates/chip-cli/src/main.rs")
        with self.assertRaises(ValueError) as ctx:
            up.validate_coverage_ledger(ledger)
        self.assertIn("absolute path", str(ctx.exception))

        with tempfile.TemporaryDirectory() as tmpdir:
            bad_json = Path(tmpdir) / "bad.json"
            bad_json.write_text("{not valid json", encoding="utf-8")
            with self.assertRaises(ValueError):
                up.load_coverage_ledger(bad_json)


class TestCoverageLedgerCliAndEmbedding(unittest.TestCase):
    def test_cli_check_coverage_ledger_pass_fail_and_zero_mutation(self) -> None:
        ledger = make_valid_coverage_ledger()
        before_status = subprocess.check_output(
            ["git", "status", "--porcelain"], cwd=str(REPO_ROOT), text=True
        )
        with tempfile.TemporaryDirectory() as tmpdir:
            valid_path = Path(tmpdir) / "valid-coverage.json"
            valid_path.write_text(json.dumps(ledger, indent=2), encoding="utf-8")

            proc_ok = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "update_progression.py"),
                    "--repo",
                    str(REPO_ROOT),
                    "--coverage-ledger",
                    str(valid_path),
                    "--check-coverage-ledger",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc_ok.returncode, 0, msg=proc_ok.stderr)
            self.assertIn("PASS: BDD coverage ledger verified", proc_ok.stdout)
            self.assertIn("Core (18):", proc_ok.stdout)
            self.assertIn("All  (20):", proc_ok.stdout)

            # Mutate combined.covered -> fail non-zero
            bad_ledger = copy.deepcopy(ledger)
            bad_ledger["latest"]["scopes"]["core_18"]["lines"]["combined"]["covered"] += 1
            bad_path = Path(tmpdir) / "bad-coverage.json"
            bad_path.write_text(json.dumps(bad_ledger), encoding="utf-8")

            proc_bad = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "update_progression.py"),
                    "--repo",
                    str(REPO_ROOT),
                    "--coverage-ledger",
                    str(bad_path),
                    "--check-coverage-ledger",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc_bad.returncode, 0)
            self.assertIn("FAIL: BDD coverage ledger check", proc_bad.stderr)

            # Missing ledger -> fail non-zero
            proc_missing = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "update_progression.py"),
                    "--repo",
                    str(REPO_ROOT),
                    "--coverage-ledger",
                    str(Path(tmpdir) / "missing.json"),
                    "--check-coverage-ledger",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc_missing.returncode, 0)
            self.assertIn("not found", proc_missing.stderr)

        after_status = subprocess.check_output(
            ["git", "status", "--porcelain"], cwd=str(REPO_ROOT), text=True
        )
        self.assertEqual(before_status, after_status)

    def test_build_progression_data_embeds_or_falls_back_cleanly(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            repo = Path(tmpdir) / "mini-repo"
            repo.mkdir()
            env = {
                "GIT_AUTHOR_NAME": "Test",
                "GIT_AUTHOR_EMAIL": "test@example.com",
                "GIT_COMMITTER_NAME": "Test",
                "GIT_COMMITTER_EMAIL": "test@example.com",
            }
            subprocess.check_call(["git", "init", "-q"], cwd=str(repo))
            (repo / "crates" / "chip-math" / "src").mkdir(parents=True)
            (repo / "crates" / "chip-math" / "src" / "lib.rs").write_text(
                "pub fn add(a: i32, b: i32) -> i32 { a + b }\n", encoding="utf-8"
            )
            subprocess.check_call(["git", "add", "."], cwd=str(repo))
            subprocess.check_call(
                ["git", "commit", "-q", "-m", "completed milestone 1"],
                cwd=str(repo),
                env=env,
            )
            subprocess.check_call(["git", "tag", "v0.1.0"], cwd=str(repo), env=env)

            html_stub = repo / "progression.html"
            # Missing coverage ledger -> bdd_code_coverage is None
            data_none, _ = up.build_progression_data(repo, "HEAD", html_stub, ledger={})
            self.assertIn("bdd_code_coverage", data_none)
            self.assertIsNone(data_none["bdd_code_coverage"])

            # Valid coverage ledger -> embedded verbatim
            ledger = make_valid_coverage_ledger()
            data_with, _ = up.build_progression_data(
                repo, "HEAD", html_stub, ledger={}, coverage_ledger=ledger
            )
            self.assertEqual(data_with["bdd_code_coverage"], ledger)

            # Invalid coverage ledger -> rejected immediately
            bad = copy.deepcopy(ledger)
            bad["schema_version"] = 99
            with self.assertRaises(ValueError):
                up.build_progression_data(repo, "HEAD", html_stub, ledger={}, coverage_ledger=bad)


class TestProgressionHtmlCoverageIntegrity(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.html_path = REPO_ROOT / "docs" / "progression.html"
        cls.html_text = cls.html_path.read_text(encoding="utf-8")

    def test_html_contains_coverage_panel_canvas_table_and_empty_state(self) -> None:
        required_tokens = (
            'id="bdd-code-coverage-panel"',
            'id="bdd-code-cov-scope"',
            'id="bdd-code-cov-mode"',
            'id="bdd-code-cov-kpis"',
            'id="bdd-code-cov-canvas"',
            'id="bdd-code-cov-table"',
            'id="bdd-code-cov-tbody"',
            'id="bdd-code-cov-empty"',
            "python3 scripts/bdd_coverage.py --update-ledger",
            "-C instrument-coverage -Z coverage-options=branch",
            "llvm-profdata merge -sparse",
            "renderBddCodeCoverage",
            "drawBddCodeCovChart",
        )
        for token in required_tokens:
            with self.subTest(token=token):
                self.assertIn(token, self.html_text)

    def test_html_has_zero_external_js_or_css_dependencies(self) -> None:
        ext_scripts = re.findall(r'<script[^>]+src\s*=\s*["\']https?://', self.html_text, re.I)
        ext_links = re.findall(r'<link[^>]+href\s*=\s*["\']https?://', self.html_text, re.I)
        self.assertEqual(ext_scripts, [], f"External script CDNs found: {ext_scripts}")
        self.assertEqual(ext_links, [], f"External CSS/link CDNs found: {ext_links}")

    def test_html_embedded_data_json_valid_and_contains_bdd_code_coverage(self) -> None:
        m = re.search(r"^const DATA = (\{.*\});$", self.html_text, re.M)
        self.assertIsNotNone(m, "Expected `const DATA = {...};` line in docs/progression.html")
        assert m is not None
        parsed = json.loads(m.group(1))
        self.assertIn("bdd_code_coverage", parsed)
        if parsed["bdd_code_coverage"] is not None:
            up.validate_coverage_ledger(parsed["bdd_code_coverage"])

    def test_fmt_ms_id_phase_43_and_js_fmt_ms_lockstep_parity(self) -> None:
        expected = {
            146: "p38-m1",
            150: "p38-m5",
            151: "p39-m1",
            155: "p39-m5",
            156: "p40-m1",
            160: "p40-m5",
            161: "p41-m1",
            165: "p41-m5",
            166: "p42-m1",
            171: "p42-m6",
            172: "p43-m1",
            173: "p43-m2",
            174: "p43-m3",
            175: "p43-m4",
            145: "M145",
            176: "M176",
        }
        for ms_num, label in expected.items():
            self.assertEqual(up.fmt_ms_id(ms_num), label)

        # Verify inline JS fmtMs matches Python fmt_ms_id for every milestone 145..176
        m = re.search(r"const fmtMs = m => \{([\s\S]*?)\n\s*\};", self.html_text)
        self.assertIsNotNone(m, "Expected inline `const fmtMs = m => { ... };` in docs/progression.html")
        assert m is not None
        js_body = m.group(1)
        for phrase in (
            "m >= 146 && m <= 150",
            "m >= 151 && m <= 155",
            "m >= 156 && m <= 160",
            "m >= 161 && m <= 165",
            "m >= 166 && m <= 171",
            "m >= 172 && m <= 175",
        ):
            self.assertIn(phrase, js_body)

    def test_html_inline_script_balanced_and_valid_js(self) -> None:
        scripts = re.findall(r"<script>([\s\S]*?)</script>", self.html_text)
        self.assertEqual(len(scripts), 1, "Expected single inline <script> block")
        js_src = scripts[0]

        # Pure-Python JS delimiter balance check (handles //, /* */, ', ", `, and regexes lightly)
        # Skip the single-line `const DATA = {...};` line (already JSON-validated above)
        js_body = re.sub(r"^const DATA = \{.*\};$", "", js_src, count=1, flags=re.M)
        stack: list[str] = []
        pairs = {")": "(", "]": "[", "}": "{"}
        i = 0
        n = len(js_body)
        while i < n:
            ch = js_body[i]
            nxt = js_body[i + 1] if i + 1 < n else ""
            if ch == "/" and nxt == "/":
                nl = js_body.find("\n", i)
                i = n if nl == -1 else nl + 1
                continue
            if ch == "/" and nxt == "*":
                end = js_body.find("*/", i + 2)
                self.assertNotEqual(end, -1, "Unterminated /* */ comment in inline JS")
                i = end + 2
                continue
            if ch in ("'", '"'):
                quote = ch
                i += 1
                while i < n:
                    if js_body[i] == "\\":
                        i += 2
                        continue
                    if js_body[i] == quote:
                        i += 1
                        break
                    i += 1
                continue
            if ch == "`":
                i += 1
                while i < n:
                    if js_body[i] == "\\":
                        i += 2
                        continue
                    if js_body[i] == "`":
                        i += 1
                        break
                    if js_body[i] == "$" and i + 1 < n and js_body[i + 1] == "{":
                        depth = 1
                        i += 2
                        while i < n and depth > 0:
                            c2 = js_body[i]
                            if c2 in ("'", '"'):
                                q2 = c2
                                i += 1
                                while i < n:
                                    if js_body[i] == "\\":
                                        i += 2
                                        continue
                                    if js_body[i] == q2:
                                        i += 1
                                        break
                                    i += 1
                                continue
                            if c2 == "`":
                                # nested template literal
                                i += 1
                                while i < n:
                                    if js_body[i] == "\\":
                                        i += 2
                                        continue
                                    if js_body[i] == "`":
                                        i += 1
                                        break
                                    i += 1
                                continue
                            if c2 == "{":
                                depth += 1
                            elif c2 == "}":
                                depth -= 1
                            i += 1
                        continue
                    i += 1
                continue
            if ch in "([{":
                stack.append(ch)
            elif ch in ")]}":
                self.assertTrue(stack and stack[-1] == pairs[ch], f"Unmatched {ch!r} near offset {i}")
                stack.pop()
            i += 1
        self.assertEqual(stack, [], f"Unclosed JS delimiters remaining: {stack}")

        node_bin = shutil.which("node")
        if node_bin:
            with tempfile.TemporaryDirectory() as tmpdir:
                js_path = Path(tmpdir) / "progression_inline.js"
                js_path.write_text(js_src, encoding="utf-8")
                proc = subprocess.run(
                    [node_bin, "--check", str(js_path)],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, 0, msg=f"JS syntax error:\n{proc.stderr}")


if __name__ == "__main__":
    unittest.main()
