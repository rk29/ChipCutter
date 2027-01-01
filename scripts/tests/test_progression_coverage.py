#!/usr/bin/env python3
"""Unit, negative-invariant, CLI, and HTML/JS integrity tests for BDD code coverage telemetry (p43-m2 / p44-m2)."""

from __future__ import annotations

import copy
from html.parser import HTMLParser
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


def _make_v2_metric_block(
    total: int,
    unique_by_backend: dict[str, int],
    pair_counts: dict[tuple[str, str], int],
    triple_counts: dict[tuple[str, str, str], int],
    shared_all_4: int,
) -> dict[str, Any]:
    """Construct a mathematically exact 4-backend `schema_version = 2` MetricBlock."""
    fields = ("in_process", "cli", "gui", "mcp")
    cov_by_field = {f: unique_by_backend[f] + shared_all_4 for f in fields}
    for (a, b), v in pair_counts.items():
        cov_by_field[a] += v
        cov_by_field[b] += v
    for (a, b, c), v in triple_counts.items():
        cov_by_field[a] += v
        cov_by_field[b] += v
        cov_by_field[c] += v

    shared_2 = sum(pair_counts.values())
    shared_3 = sum(triple_counts.values())
    shared_partial = shared_2 + shared_3
    comb_cov = sum(unique_by_backend.values()) + shared_partial + shared_all_4
    uncovered = total - comb_cov
    assert uncovered >= 0, "total must be >= combined covered"

    def pct(cov: int) -> float:
        return round(100.0 * cov / total, 2) if total > 0 else 0.0

    backends = {f: {"covered": cov_by_field[f], "pct": pct(cov_by_field[f])} for f in fields}
    blk: dict[str, Any] = {"total": total, "backends": backends}
    for f in fields:
        blk[f] = dict(backends[f])
    blk["combined"] = {"covered": comb_cov, "pct": pct(comb_cov)}
    blk["overlap"] = {
        "unique_by_backend": dict(unique_by_backend),
        "shared_by_count": {"2": shared_2, "3": shared_3, "4": shared_all_4},
        "shared_partial": shared_partial,
        "shared_all": shared_all_4,
        "total_covered": comb_cov,
        "uncovered": uncovered,
    }
    return blk


def _sum_v2_metric_blocks(blocks: list[dict[str, Any]]) -> dict[str, Any]:
    fields = ("in_process", "cli", "gui", "mcp")
    total = sum(b["total"] for b in blocks)
    cov_by_field = {f: sum(b["backends"][f]["covered"] for b in blocks) for f in fields}
    comb_cov = sum(b["combined"]["covered"] for b in blocks)
    uniq = {f: sum(b["overlap"]["unique_by_backend"][f] for b in blocks) for f in fields}
    sh = {k: sum(b["overlap"]["shared_by_count"][k] for b in blocks) for k in ("2", "3", "4")}
    sh_partial = sh["2"] + sh["3"]
    sh_all = sh["4"]
    uncovered = total - comb_cov

    def pct(cov: int) -> float:
        return round(100.0 * cov / total, 2) if total > 0 else 0.0

    backends = {f: {"covered": cov_by_field[f], "pct": pct(cov_by_field[f])} for f in fields}
    blk: dict[str, Any] = {"total": total, "backends": backends}
    for f in fields:
        blk[f] = dict(backends[f])
    blk["combined"] = {"covered": comb_cov, "pct": pct(comb_cov)}
    blk["overlap"] = {
        "unique_by_backend": uniq,
        "shared_by_count": sh,
        "shared_partial": sh_partial,
        "shared_all": sh_all,
        "total_covered": comb_cov,
        "uncovered": uncovered,
    }
    return blk


def make_valid_v2_coverage_ledger(*, include_v1_history: bool = True) -> dict[str, Any]:
    """Build a complete, mathematically exact 4-backend `schema_version = 2` coverage ledger."""
    crates: list[dict[str, Any]] = []
    for idx, name in enumerate(sorted(up.COVERAGE_CORE_CRATES)):
        crates.append(
            {
                "name": name,
                "group": "core",
                "files": 3 + (idx % 5),
                "lines": _make_v2_metric_block(
                    total=1000 + idx * 50,
                    unique_by_backend={
                        "in_process": 15 + idx,
                        "cli": 10 + (idx % 4),
                        "gui": 30 + (idx % 7),
                        "mcp": 25 + (idx % 6),
                    },
                    pair_counts={
                        ("in_process", "cli"): 20,
                        ("in_process", "gui"): 30,
                        ("cli", "mcp"): 18,
                    },
                    triple_counts={
                        ("in_process", "cli", "gui"): 40,
                        ("in_process", "cli", "mcp"): 35,
                    },
                    shared_all_4=450 + idx * 20,
                ),
                "branches": _make_v2_metric_block(
                    total=400 + idx * 20,
                    unique_by_backend={
                        "in_process": 6 + (idx % 3),
                        "cli": 5 + (idx % 2),
                        "gui": 12 + (idx % 5),
                        "mcp": 10 + (idx % 4),
                    },
                    pair_counts={
                        ("in_process", "cli"): 10,
                        ("gui", "mcp"): 8,
                    },
                    triple_counts={
                        ("in_process", "cli", "gui"): 18,
                        ("in_process", "gui", "mcp"): 14,
                    },
                    shared_all_4=150 + idx * 8,
                ),
            }
        )
    for idx, name in enumerate(sorted(up.COVERAGE_SAMPLE_FIXTURE_CRATES)):
        crates.append(
            {
                "name": name,
                "group": "samples_fixtures",
                "files": 2 + idx,
                "lines": _make_v2_metric_block(
                    total=500 + idx * 100,
                    unique_by_backend={"in_process": 10, "cli": 4, "gui": 14, "mcp": 8},
                    pair_counts={("in_process", "cli"): 10, ("cli", "mcp"): 6},
                    triple_counts={("in_process", "cli", "gui"): 16},
                    shared_all_4=170 + idx * 20,
                ),
                "branches": _make_v2_metric_block(
                    total=180 + idx * 40,
                    unique_by_backend={"in_process": 4, "cli": 2, "gui": 6, "mcp": 4},
                    pair_counts={("in_process", "mcp"): 5},
                    triple_counts={("in_process", "cli", "gui"): 8},
                    shared_all_4=50 + idx * 10,
                ),
            }
        )

    core_crates = [c for c in crates if c["group"] == "core"]
    core_lines = _sum_v2_metric_blocks([c["lines"] for c in core_crates])
    core_branches = _sum_v2_metric_blocks([c["branches"] for c in core_crates])
    all_lines = _sum_v2_metric_blocks([c["lines"] for c in crates])
    all_branches = _sum_v2_metric_blocks([c["branches"] for c in crates])

    def _hist_v2_scope(ln: dict[str, Any], br: dict[str, Any]) -> dict[str, Any]:
        fields = ("in_process", "cli", "gui", "mcp")
        out: dict[str, Any] = {
            "lines_pct": ln["combined"]["pct"],
            "lines_covered": ln["combined"]["covered"],
            "lines_total": ln["total"],
            "branches_pct": br["combined"]["pct"],
            "branches_covered": br["combined"]["covered"],
            "branches_total": br["total"],
            "backends_lines_pct": {f: ln["backends"][f]["pct"] for f in fields},
            "backends_branches_pct": {f: br["backends"][f]["pct"] for f in fields},
        }
        for f in fields:
            out[f"{f}_lines_pct"] = ln["backends"][f]["pct"]
            out[f"{f}_branches_pct"] = br["backends"][f]["pct"]
        return out

    history: list[dict[str, Any]] = []
    if include_v1_history:
        v1 = make_valid_coverage_ledger()
        v1_entry = copy.deepcopy(v1["history"][0])
        v1_entry["label"] = "v0.43.0"
        history.append(v1_entry)
    history.append(
        {
            "label": "v0.44.0",
            "git_sha": "abc4444",
            "generated_utc": "2026-12-15T12:00:00Z",
            "drivers": ["in-process", "cli", "gui", "mcp"],
            "core_18": _hist_v2_scope(core_lines, core_branches),
            "all_20": _hist_v2_scope(all_lines, all_branches),
        }
    )

    return {
        "schema_version": 2,
        "description": (
            "Behavior-test-only line and branch code coverage measured via chip-bdd "
            "bdd-report across in-process, cli, gui, mcp, and deduplicated combined LLVM profiles."
        ),
        "latest": {
            "generated_utc": "2026-12-15T12:00:00Z",
            "git_sha": "abc4444",
            "git_tag": "v0.44.0",
            "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            "profile": "bdd-coverage",
            "drivers_executed": ["in-process", "cli", "gui", "mcp"],
            "bdd_scenarios": {
                "active": 292,
                "in_process": "292/292",
                "cli": "260/260",
                "gui": "291/291",
                "mcp": "260/260",
                "total_executions": 1103,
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
                "weighted_inclusion_exclusion_verified": True,
            },
        },
        "history": history,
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
        for bad_sv in (0, 3, 99, "1", True, None):
            ledger = make_valid_coverage_ledger()
            ledger["schema_version"] = bad_sv
            with self.subTest(schema_version=bad_sv):
                with self.assertRaises(ValueError) as ctx:
                    up.validate_coverage_ledger(ledger)
                self.assertIn("schema_version", str(ctx.exception))

        # Declaring schema_version=2 on a legacy v1 payload must also be rejected.
        mismatched = make_valid_coverage_ledger()
        mismatched["schema_version"] = 2
        with self.assertRaises(ValueError):
            up.validate_coverage_ledger(mismatched)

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

    def test_v2_four_backend_ledger_with_mixed_history_passes_and_cli_prints_mcp(self) -> None:
        ledger = make_valid_v2_coverage_ledger(include_v1_history=True)
        self.assertEqual(up.check_coverage_ledger_invariants(ledger), [])
        self.assertIs(up.validate_coverage_ledger(ledger), ledger)

        summary_lines = up.format_coverage_ledger_summary_lines(ledger)
        self.assertEqual(len(summary_lines), 2)
        for line in summary_lines:
            self.assertIn("IP ", line)
            self.assertIn("CLI ", line)
            self.assertIn("GUI ", line)
            self.assertIn("MCP ", line)

        with tempfile.TemporaryDirectory() as tmpdir:
            v2_path = Path(tmpdir) / "bdd-coverage-v2.json"
            v2_path.write_text(json.dumps(ledger, indent=2), encoding="utf-8")
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "update_progression.py"),
                    "--repo",
                    str(REPO_ROOT),
                    "--coverage-ledger",
                    str(v2_path),
                    "--check-coverage-ledger",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertIn("schema v2", proc.stdout)
            self.assertIn("MCP ", proc.stdout)
            self.assertIn("history=2", proc.stdout)

    def test_v2_rejects_4_backend_double_counting_and_weighted_ie_tampering(self) -> None:
        # 1. Naive sum double-counting across 4 backends
        bad1 = make_valid_v2_coverage_ledger()
        cr_ln = bad1["latest"]["crates"][0]["lines"]
        cr_ln["total"] = 8000
        cr_ln["combined"]["covered"] = (
            sum(cr_ln["backends"][f]["covered"] for f in ("in_process", "cli", "gui", "mcp")) + 1
        )
        cr_ln["combined"]["pct"] = round(100.0 * cr_ln["combined"]["covered"] / cr_ln["total"], 2)
        with self.assertRaises(ValueError) as ctx1:
            up.validate_coverage_ledger(bad1)
        self.assertIn("double-counting", str(ctx1.exception))

        # 2. Subtle weighted inclusion-exclusion shift: move 5 from shared_by_count["2"] -> ["3"]
        #    Preserves shared_partial, partition sum == combined.covered, and total_covered + uncovered == total!
        bad2 = make_valid_v2_coverage_ledger()
        ov = bad2["latest"]["scopes"]["core_18"]["lines"]["overlap"]
        ov["shared_by_count"]["2"] -= 5
        ov["shared_by_count"]["3"] += 5
        with self.assertRaises(ValueError) as ctx2:
            up.validate_coverage_ledger(bad2)
        self.assertIn("inclusion-exclusion", str(ctx2.exception))

        # 3. Missing backend key in unique_by_backend
        bad3 = make_valid_v2_coverage_ledger()
        del bad3["latest"]["scopes"]["core_18"]["lines"]["overlap"]["unique_by_backend"]["mcp"]
        with self.assertRaises(ValueError) as ctx3:
            up.validate_coverage_ledger(bad3)
        self.assertIn("unique_by_backend", str(ctx3.exception))

        # 4. Wrong shared_by_count key range (missing "4")
        bad4 = make_valid_v2_coverage_ledger()
        del bad4["latest"]["scopes"]["core_18"]["lines"]["overlap"]["shared_by_count"]["4"]
        with self.assertRaises(ValueError) as ctx4:
            up.validate_coverage_ledger(bad4)
        self.assertIn("shared_by_count", str(ctx4.exception))

        # 5. weighted_inclusion_exclusion_verified = False
        bad5 = make_valid_v2_coverage_ledger()
        bad5["latest"]["verification"]["weighted_inclusion_exclusion_verified"] = False
        with self.assertRaises(ValueError) as ctx5:
            up.validate_coverage_ledger(bad5)
        self.assertIn("weighted_inclusion_exclusion_verified", str(ctx5.exception))

        # 6. Crate-to-scope reconciliation mismatch on mcp unique hits
        bad6 = make_valid_v2_coverage_ledger()
        bad6["latest"]["scopes"]["core_18"]["lines"]["overlap"]["unique_by_backend"]["mcp"] += 1
        with self.assertRaises(ValueError):
            up.validate_coverage_ledger(bad6)

    def test_committed_docs_bdd_coverage_json_passes_validation(self) -> None:
        committed_path = REPO_ROOT / "docs" / "bdd-coverage.json"
        loaded = up.load_coverage_ledger(committed_path)
        self.assertIsNotNone(loaded)
        assert loaded is not None
        self.assertEqual(loaded["schema_version"], 2)
        self.assertEqual(loaded["latest"]["drivers_executed"], ["in-process", "cli", "gui", "mcp"])
        self.assertGreaterEqual(len(loaded["history"]), 2)
        self.assertEqual(loaded["history"][0]["git_sha"], "9eaebc3")
        self.assertEqual(up.check_coverage_ledger_invariants(loaded), [])

        # Confirm schema_version=1 backward compatibility still validates cleanly.
        v1_ledger = make_valid_coverage_ledger()
        self.assertEqual(v1_ledger["schema_version"], 1)
        self.assertEqual(up.check_coverage_ledger_invariants(v1_ledger), [])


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
            "COV_DRIVER_META",
            "normalizeCovOverlap",
            "unique_by_backend",
            "shared_by_count",
            "weighted_inclusion_exclusion_verified",
            "'mcp'",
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

    def test_fmt_ms_id_phase_44_and_js_fmt_ms_lockstep_parity(self) -> None:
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
            176: "p44-m1",
            177: "p44-m2",
            178: "p44-m3",
            179: "p44-m4",
            180: "p44-m5",
            181: "p44-m6",
            182: "p44-m7",
            183: "p45-m1",
            184: "p45-m2",
            185: "p45-m3",
            186: "p45-m4",
            187: "p45-m5",
            188: "p45-m6",
            189: "p45-m7",
            190: "p45-m8",
            191: "p46-m1",
            192: "p46-m2",
            193: "p46-m3",
            194: "p46-m4",
            195: "p46-m5",
            196: "p47-m1",
            197: "p47-m2",
            198: "p47-m3",
            199: "p47-m4",
            200: "p47-m5",
            201: "p47-m6",
            202: "p48-m1",
            203: "p48-m2",
            204: "p48-m3",
            205: "p48-m4",
            206: "p48-m5",
            207: "p48-m6",
            208: "p49-m1",
            209: "p49-m2",
            210: "p49-m3",
            211: "p49-m4",
            212: "p49-m5",
            213: "p49-m6",
            214: "p50-m1",
            215: "p50-m2",
            216: "p50-m3",
            217: "p50-m4",
            218: "p50-m5",
            219: "p50-m6",
            220: "p51-m1",
            221: "p51-m2",
            222: "p51-m3",
            223: "p51-m4",
            224: "p52-m1",
            225: "p52-m2",
            226: "p52-m3",
            227: "p52-m4",
            228: "p52-m5",
            229: "p53-m1",
            230: "p53-m2",
            231: "p53-m3",
            232: "p53-m4",
            233: "p53-m5",
            234: "p54-m1",
            235: "p54-m2",
            236: "p54-m3",
            237: "p54-m4",
            238: "p54-m5",
            239: "p54-m6",
            240: "p54-m7",
            241: "p54-m8",
            242: "p54-m9",
            243: "p54-m10",
            244: "p55-m1",
            245: "p55-m2",
            246: "p55-m3",
            247: "p55-m4",
            248: "p55-m5",
            249: "p56-m1",
            250: "p56-m2",
            251: "p56-m3",
            252: "p56-m4",
            253: "p56-m5",
            254: "p57-m1",
            255: "p57-m2",
            256: "p57-m3",
            257: "p57-m4",
            258: "p57-m5",
            259: "p58-m1",
            260: "p58-m2",
            261: "p58-m3",
            262: "p58-m4",
            263: "p58-m5",
            264: "p59-m1",
            265: "p59-m2",
            266: "p59-m3",
            267: "p59-m4",
            268: "p59-m5",
            269: "p60-m1",
            270: "p60-m2",
            271: "p60-m3",
            272: "p60-m4",
            273: "p60-m5",
            274: "p61-m1",
            275: "p61-m2",
            276: "p61-m3",
            277: "p61-m4",
            278: "p62-m1",
            279: "p62-m2",
            280: "p62-m3",
            281: "p62-m4",
            282: "p62-m5",
            283: "p63-m1",
            284: "p63-m2",
            285: "p63-m3",
            286: "p63-m4",
            287: "p63-m5",
            288: "p64-m1",
            289: "p64-m2",
            290: "p64-m3",
            291: "p64-m4",
            292: "p64-m5",
            293: "p64-m6",
            294: "p64-m7",
            295: "p64-m8",
            145: "M145",
            296: "M296",
        }
        for ms_num, label in expected.items():
            self.assertEqual(up.fmt_ms_id(ms_num), label)

        # Verify inline JS fmtMs matches Python fmt_ms_id for every milestone 145..244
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
            "m >= 176 && m <= 182",
            "m >= 183 && m <= 190",
            "m >= 191 && m <= 195",
            "m >= 196 && m <= 201",
            "m >= 202 && m <= 207",
            "m >= 208 && m <= 213",
            "m >= 214 && m <= 219",
            "m >= 220 && m <= 223",
            "m >= 224 && m <= 228",
            "m >= 229 && m <= 233",
            "m >= 234 && m <= 243",
            "m >= 244 && m <= 248",
            "m >= 249 && m <= 253",
            "m >= 254 && m <= 258",
            "m >= 259 && m <= 263",
            "m >= 264 && m <= 268",
            "m >= 269 && m <= 273",
            "m >= 274 && m <= 277",
            "m >= 278 && m <= 282",
            "m >= 283 && m <= 287",
            "m >= 288 && m <= 295",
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

    def test_html_recommendations_panel_tag_nesting_and_zero_stale_v047_markup(self) -> None:
        static_html = re.sub(r"^const DATA = \{.*\};$", "", self.html_text, count=1, flags=re.M)
        for token in (
            'id="recommendations-panel"',
            'id="recs-panel-title"',
            'id="recs-panel-sub"',
            'id="recs-highlights-grid"',
            'id="recs-scorecard-heading"',
            'id="recs-scorecard-thead"',
            'id="recs-scorecard-tbody"',
            'id="recs-next-heading"',
            'id="recs-list"',
            "renderRecommendations",
            "fmtInlineCode",
        ):
            with self.subTest(token=token):
                self.assertIn(token, static_html)

        # Ensure zero stale hardcoded v0.47.0 / v0.46.0 / Phase 48+ static HTML remains
        for stale in (
            "v0.47.0",
            "v0.46.0",
            "Phase 48+",
            "e9e2036",
            "6efcd71",
            "Prior (<code>v0.46.0</code>)",
            "v0.47.0 (PHASE 47)",
        ):
            with self.subTest(stale=stale):
                self.assertNotIn(stale, static_html, f"Found stale static markup {stale!r} in progression.html")

        # Verify strict HTML tag nesting on the recommendations panel and overall body markup
        void_tags = {
            "area", "base", "br", "col", "embed", "hr", "img", "input",
            "link", "meta", "param", "source", "track", "wbr",
        }

        class _TagBalanceParser(HTMLParser):
            def __init__(self) -> None:
                super().__init__(convert_charrefs=False)
                self.stack: list[str] = []
                self.errors: list[str] = []

            def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
                t = tag.lower()
                if t not in void_tags:
                    self.stack.append(t)

            def handle_endtag(self, tag: str) -> None:
                t = tag.lower()
                if t in void_tags:
                    return
                if not self.stack or self.stack[-1] != t:
                    top = self.stack[-1] if self.stack else "<empty>"
                    self.errors.append(f"Mismatched </{t}> (expected </{top}>)")
                else:
                    self.stack.pop()

        sec_m = re.search(
            r'<section class="panel" id="recommendations-panel">[\s\S]*?</section>',
            static_html,
        )
        self.assertIsNotNone(sec_m, "Expected `#recommendations-panel` <section> block")
        assert sec_m is not None
        p_sec = _TagBalanceParser()
        p_sec.feed(sec_m.group(0))
        p_sec.close()
        self.assertEqual(p_sec.errors, [], f"Tag nesting errors in #recommendations-panel: {p_sec.errors}")
        self.assertEqual(p_sec.stack, [], f"Unclosed tags in #recommendations-panel: {p_sec.stack}")

        # Full document markup check (stripping <script> and <style> raw text bodies)
        doc_no_raw = re.sub(r"<script[\s\S]*?</script>", "", self.html_text, flags=re.I)
        doc_no_raw = re.sub(r"<style[\s\S]*?</style>", "", doc_no_raw, flags=re.I)
        p_doc = _TagBalanceParser()
        p_doc.feed(doc_no_raw)
        p_doc.close()
        self.assertEqual(p_doc.errors, [], f"Tag nesting errors in docs/progression.html: {p_doc.errors}")
        self.assertEqual(p_doc.stack, [], f"Unclosed tags in docs/progression.html: {p_doc.stack}")


class TestDynamicRecommendationsAndBacklog(unittest.TestCase):
    def test_parse_backlog_priorities_real_file_and_dynamic_updates(self) -> None:
        real_backlog = REPO_ROOT / "BACKLOG.md"
        parsed = up.parse_backlog_priorities(real_backlog)
        self.assertGreaterEqual(len(parsed), 5)
        cat_names = [c["category"] for c in parsed]
        self.assertEqual(cat_names[0], "Live CAD Reload & Diff Preview")
        self.assertIn("4-Axis Simultaneous Milling Speed & Reachability", cat_names)
        self.assertIn("Test Improvements", cat_names)

        # Ensure brittle numeric item prefixes like "1.1 " or "8.1 " are stripped cleanly
        for cat in parsed:
            self.assertFalse(re.match(r"^\d+\.", cat["category"]), f"Numeric prefix leaked in {cat['category']!r}")
            self.assertGreater(len(cat["items"]), 0)
            for item in cat["items"]:
                self.assertFalse(
                    re.match(r"^\d+\.\d+\b", item["title"]),
                    f"Brittle numeric backlog prefix leaked in {item['title']!r}",
                )

        # Verify dynamic response to BACKLOG.md edits & missing file fallback
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp_bl = Path(tmpdir) / "BACKLOG.md"
            tmp_bl.write_text(
                "# Custom Backlog\n\n"
                "1. **Custom Spindle Control:**\n"
                "   - **1.1 Adaptive Chipload Feed Override:** Keep chipload steady in corners.\n"
                "   - **1.2 Spindle Warmup Cycle:** Ramp RPM safely.\n"
                "2. **Test Improvements:**\n"
                "   - **2.1 Measure Stock Via User Tool:** Avoid internal harness peeks.\n",
                encoding="utf-8",
            )
            custom = up.parse_backlog_priorities(tmp_bl)
            self.assertEqual(len(custom), 2)
            self.assertEqual(custom[0]["category"], "Custom Spindle Control")
            self.assertEqual(
                [i["title"] for i in custom[0]["items"]],
                ["Adaptive Chipload Feed Override", "Spindle Warmup Cycle"],
            )
            self.assertEqual(custom[1]["category"], "Test Improvements")
            self.assertEqual([i["title"] for i in custom[1]["items"]], ["Measure Stock Via User Tool"])

            self.assertEqual(up.parse_backlog_priorities(Path(tmpdir) / "missing.md"), [])

    def test_build_recommendations_snapshot_live_metrics_and_empty_watchlists(self) -> None:
        html_text = (REPO_ROOT / "docs" / "progression.html").read_text(encoding="utf-8")
        m = re.search(r"^const DATA = (\{.*\});$", html_text, re.M)
        self.assertIsNotNone(m)
        assert m is not None
        data = json.loads(m.group(1))
        cov_ledger = up.load_coverage_ledger(REPO_ROOT / "docs" / "bdd-coverage.json")
        self.assertIsNotNone(cov_ledger)
        assert cov_ledger is not None
        backlog = up.parse_backlog_priorities(REPO_ROOT / "BACKLOG.md")

        snap = up.build_recommendations_snapshot(
            series=data["series"],
            releases=data["releases"],
            meta=data["meta"],
            bdd_coverage=data["bdd_coverage"],
            bdd_step_reuse=data["bdd_step_reuse"],
            coverage_ledger=cov_ledger,
            top_prod_files=data["top_prod_files"],
            top_bdd_files=data["top_bdd_files"],
            backlog_priorities=backlog,
        )

        lr = snap["latest_release"]
        expected_tag = cov_ledger["latest"]["git_tag"] or data["meta"]["latest_tag"]
        expected_phase = int(expected_tag.lstrip("v").split(".")[1])
        minor_releases = [r for r in data["releases"] if not r.get("is_patch")]
        expected_prev_tag = minor_releases[-2]["tag"]
        self.assertEqual(lr["tag"], expected_tag)
        self.assertEqual(lr["phase"], expected_phase)
        self.assertEqual(lr["next_phase"], expected_phase + 1)
        self.assertEqual(lr["previous_tag"], expected_prev_tag)
        self.assertEqual(len(snap["highlights"]), 4)
        self.assertGreaterEqual(len(snap["scorecard"]), 5)
        self.assertEqual([r["kind"] for r in snap["recommendations"]], ["backlog", "coverage", "modularity", "bdd_quality"])

        # Exact live coverage watchlist < 80.0% matching docs/bdd-coverage.json sorted lowest-first
        expected_below = sorted(
            (
                {
                    "crate": c["name"],
                    "pct": round(float(c["lines"]["combined"]["pct"]), 2),
                    "missed": int(c["lines"]["total"]) - int(c["lines"]["combined"]["covered"]),
                }
                for c in cov_ledger["latest"]["crates"]
                if float(c["lines"]["combined"]["pct"]) < 80.0
            ),
            key=lambda x: (x["pct"], x["crate"]),
        )
        actual_below = [
            {"crate": c["crate"], "pct": c["lines_pct"], "missed": c["missed_lines"]}
            for c in snap["watchlists"]["coverage_below_floor"]
        ]
        self.assertEqual(actual_below, expected_below)

        # Exact live modularity watchlist >= 2,250 LOC matching top_prod_files
        expected_mod = [
            {"path": f["path"], "phys": f["phys"], "headroom": 2500 - f["phys"]}
            for f in data["top_prod_files"]
            if f["phys"] >= 2250
        ]
        actual_mod = [
            {"path": f["path"], "phys": f["phys"], "headroom": f["headroom"]}
            for f in snap["watchlists"]["modularity_prod"]
        ]
        self.assertEqual(actual_mod, expected_mod)

        # Live BACKLOG.md top categories present without brittle Rule N / Backlog X.Y citations
        serialized = json.dumps(snap)
        self.assertNotRegex(serialized, r"\bRule\s+\d+\b")
        self.assertNotRegex(serialized, r"\bBacklog\s+\d+\.\d+\b")
        self.assertEqual(
            snap["watchlists"]["backlog_categories"][0]["category"],
            backlog[0]["category"],
        )

        # Synthetic branch: all 20 crates >= 80.0% and zero production files >= 2,250 LOC
        all_high_cov = copy.deepcopy(cov_ledger)
        for cr in all_high_cov["latest"]["crates"]:
            tot = cr["lines"]["total"]
            cov_85 = int(tot * 0.85)
            cr["lines"]["combined"]["covered"] = cov_85
            cr["lines"]["combined"]["pct"] = round(100.0 * cov_85 / tot, 2)
        small_prod = [
            {"path": "crates/chip-math/src/lib.rs", "phys": 1400, "sloc": 1200, "fns": 40, "inline_test_sloc": 100}
        ]
        snap_clear = up.build_recommendations_snapshot(
            series=data["series"],
            releases=data["releases"],
            meta=data["meta"],
            bdd_coverage=data["bdd_coverage"],
            bdd_step_reuse=data["bdd_step_reuse"],
            coverage_ledger=all_high_cov,
            top_prod_files=small_prod,
            top_bdd_files=[],
            backlog_priorities=[],
        )
        self.assertEqual(snap_clear["watchlists"]["coverage_below_floor"], [])
        self.assertEqual(snap_clear["watchlists"]["modularity_prod"], [])
        cov_card = next(r for r in snap_clear["recommendations"] if r["kind"] == "coverage")
        mod_card = next(r for r in snap_clear["recommendations"] if r["kind"] == "modularity")
        self.assertIn("All 20 Workspace Crates Hold", cov_card["title"])
        self.assertIn("Modularity Watchlist Clear", mod_card["title"])
        cov_score = next(s for s in snap_clear["scorecard"] if "LLVM behavior coverage" in s["metric"])
        self.assertEqual(cov_score["status"], "PASS")

    def test_check_recommendations_freshness_live_pass_and_drift_detection(self) -> None:
        html_path = REPO_ROOT / "docs" / "progression.html"
        cov_path = REPO_ROOT / "docs" / "bdd-coverage.json"
        backlog_path = REPO_ROOT / "BACKLOG.md"
        cov_ledger = up.load_coverage_ledger(cov_path)

        self.assertEqual(
            up.check_recommendations_freshness(html_path, cov_ledger, backlog_path),
            [],
        )

        # CLI --check-recommendations on live repo passes
        proc_ok = subprocess.run(
            [
                sys.executable,
                str(SCRIPTS_DIR / "update_progression.py"),
                "--repo",
                str(REPO_ROOT),
                "--check-recommendations",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        expected_tag = cov_ledger["latest"].get("git_tag")
        if not expected_tag:
            tagged = [
                h["label"]
                for h in cov_ledger.get("history", [])
                if isinstance(h.get("label"), str) and h["label"].startswith("v")
            ]
            expected_tag = tagged[-1] if tagged else "v0.53.0"
        expected_next_phase = int(expected_tag.lstrip("v").split(".")[1]) + 1
        self.assertEqual(proc_ok.returncode, 0, msg=proc_ok.stderr)
        self.assertIn("PASS: Progression recommendations verified", proc_ok.stdout)
        self.assertIn(f"{expected_tag} -> Phase {expected_next_phase}+", proc_ok.stdout)

        # Drift detection against modified temp BACKLOG.md and tampered embedded DATA
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp_dir = Path(tmpdir)
            tmp_html = tmp_dir / "progression.html"
            tmp_backlog = tmp_dir / "BACKLOG.md"
            tmp_html.write_text(html_path.read_text(encoding="utf-8"), encoding="utf-8")
            tmp_backlog.write_text(
                backlog_path.read_text(encoding="utf-8")
                + "\n9. **Brand New Priority Track:**\n   - **9.1 Live Probe:** Added dynamically.\n",
                encoding="utf-8",
            )
            violations_bl = up.check_recommendations_freshness(tmp_html, cov_ledger, tmp_backlog)
            self.assertTrue(
                any("backlog_categories" in v for v in violations_bl),
                f"Expected backlog drift violation, got: {violations_bl}",
            )

            # Tamper embedded DATA.recommendations.latest_release.tag and next_phase
            raw = html_path.read_text(encoding="utf-8")
            m = re.search(r"^const DATA = (\{.*\});$", raw, re.M)
            assert m is not None
            tampered = json.loads(m.group(1))
            tampered["recommendations"]["latest_release"]["tag"] = "v0.47.0"
            tampered["recommendations"]["latest_release"]["next_phase"] = 48
            tampered["recommendations"]["watchlists"]["coverage_below_floor"] = (
                []
                if tampered["recommendations"]["watchlists"]["coverage_below_floor"]
                else [{"crate": "chip-stale", "lines_pct": 75.0, "gap_pp": 5.0}]
            )
            tampered["recommendations"]["watchlists"]["modularity_prod"] = (
                []
                if tampered["recommendations"]["watchlists"]["modularity_prod"]
                else [{"path": "crates/chip-cam/src/stale_monolith.rs", "loc": 2499, "headroom": 1}]
            )
            tampered_html = tmp_dir / "tampered.html"
            payload = "const DATA = " + json.dumps(tampered, separators=(",", ":")) + ";"
            tampered_html.write_text(
                re.sub(r"^const DATA = \{.*\};$", lambda _: payload, raw, count=1, flags=re.M),
                encoding="utf-8",
            )
            cov_tagged = copy.deepcopy(cov_ledger)
            if cov_tagged["latest"]["git_tag"] is None:
                cov_tagged["latest"]["git_tag"] = "v0.52.0"
            violations_t = up.check_recommendations_freshness(tampered_html, cov_tagged, backlog_path)
            self.assertTrue(any("latest_tag" in v for v in violations_t), violations_t)
            self.assertTrue(any("git_tag" in v for v in violations_t), violations_t)
            self.assertTrue(any("coverage_below_floor" in v for v in violations_t), violations_t)
            self.assertTrue(any("modularity_prod" in v for v in violations_t), violations_t)

            proc_fail = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "update_progression.py"),
                    "--repo",
                    str(REPO_ROOT),
                    "--html",
                    str(tampered_html),
                    "--check-recommendations",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc_fail.returncode, 0)
            self.assertIn("FAIL: Progression recommendations freshness check", proc_fail.stderr)


if __name__ == "__main__":
    unittest.main()
