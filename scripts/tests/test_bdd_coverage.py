#!/usr/bin/env python3
"""Unit and negative invariant tests for scripts/bdd_coverage.py."""

from __future__ import annotations

import copy
import io
import json
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from typing import Any
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import bdd_coverage as bc  # noqa: E402


def _make_file_entry(
    filename: str,
    line_counts: dict[int, int],
    branch_records: list[list[int]] | None = None,
    *,
    extra_skipped_branches: list[list[int]] | None = None,
) -> dict[str, Any]:
    """Build a valid `llvm-cov export` file entry whose segments match `line_counts`.

    Each line in `line_counts` gets an isolated non-gap entry segment at col 1 and
    a closing segment at col 80 on the same line, so `LineCoverageIterator` maps
    precisely `set(line_counts.keys())` with exact execution counts.
    """
    segments: list[list[Any]] = []
    for line in sorted(line_counts.keys()):
        cnt = line_counts[line]
        segments.append([line, 1, cnt, True, True, False])
        segments.append([line, 80, 0, False, False, False])

    branches: list[list[int]] = []
    active_branch_arms = 0
    covered_branch_arms = 0
    for rec in branch_records or []:
        branches.append(list(rec))
        if rec[8] in bc.BRANCH_REGION_KINDS:
            active_branch_arms += 2
            if rec[4] > 0:
                covered_branch_arms += 1
            if rec[5] > 0:
                covered_branch_arms += 1
    for rec in extra_skipped_branches or []:
        branches.append(list(rec))

    total_lines = len(line_counts)
    covered_lines = sum(1 for c in line_counts.values() if c > 0)
    return {
        "filename": filename,
        "segments": segments,
        "branches": branches,
        "expansions": [],
        "summary": {
            "lines": {
                "count": total_lines,
                "covered": covered_lines,
                "percent": bc.compute_pct(covered_lines, total_lines),
            },
            "branches": {
                "count": active_branch_arms,
                "covered": covered_branch_arms,
                "notcovered": active_branch_arms - covered_branch_arms,
                "percent": bc.compute_pct(covered_branch_arms, active_branch_arms),
            },
        },
    }


def _make_export_payload(files: list[dict[str, Any]]) -> dict[str, Any]:
    return {
        "type": "llvm.coverage.json.export",
        "version": "3.1.0",
        "data": [{"files": files, "functions": [], "totals": {}}],
    }


def _build_synthetic_four_profile_exports(
    repo_root: Path,
) -> dict[str, dict[str, Any]]:
    """Create 4 realistic overlapping `llvm-cov export` payloads.

    Design of synthetic line & branch hits (exact hand-verifiable Venn buckets):

    1. `crates/chip-cam/src/ops.rs` (group: core)
       8 executable lines (lines 1..8):
         - line 1: IP, CLI, GUI -> shared_all_3
         - line 2: IP, CLI      -> shared_in_process_cli (shared_2)
         - line 3: IP, GUI      -> shared_in_process_gui (shared_2)
         - line 4: CLI, GUI     -> shared_cli_gui        (shared_2)
         - line 5: IP only      -> only_in_process
         - line 6: CLI only     -> only_cli
         - line 7: GUI only     -> only_gui
         - line 8: none         -> uncovered
       Summary for chip-cam lines:
         total=8, ip=4, cli=4, gui=4, combined=7
         only_ip=1, only_cli=1, only_gui=1, shared_2=3 (1+1+1), shared_all_3=1, uncovered=1

       3 active branch sites (= 6 arms) + 1 skipped branch (kind=2, ignored):
         - b0 (line 2, kind=4):
             true arm:  IP=3, CLI=2, GUI=1 -> shared_all_3
             false arm: IP=1, CLI=0, GUI=0 -> only_in_process
         - b1 (line 4, kind=4):
             true arm:  IP=0, CLI=4, GUI=2 -> shared_cli_gui (shared_2)
             false arm: IP=0, CLI=0, GUI=5 -> only_gui
         - b2 (line 6, kind=6 MCDCBranchRegion):
             true arm:  IP=0, CLI=2, GUI=0 -> only_cli
             false arm: IP=0, CLI=0, GUI=0 -> uncovered
       Summary for chip-cam branches:
         total=6, ip=2, cli=3, gui=3, combined=5
         only_ip=1, only_cli=1, only_gui=1, shared_2=1 (0+0+1), shared_all_3=1, uncovered=1

    2. `crates/chip-gui/src/app/self_test.rs` (group: core — verifies `self_test.rs` is NOT excluded!)
       3 executable lines (lines 10..12):
         - line 10: GUI only -> only_gui
         - line 11: GUI only -> only_gui
         - line 12: none     -> uncovered
       1 active branch site (= 2 arms):
         - b0 (line 10, kind=4): true=GUI(2), false=0 -> only_gui=1, uncovered=1

    3. `crates/chip-demos/src/gallery.rs` (group: samples_fixtures)
       4 executable lines (lines 1..4):
         - line 1: IP, CLI, GUI -> shared_all_3
         - line 2: IP, CLI      -> shared_in_process_cli
         - line 3: none         -> uncovered
         - line 4: none         -> uncovered
       1 active branch site (= 2 arms):
         - b0 (line 2, kind=4): true=IP(1)+CLI(1), false=0 -> shared_in_process_cli=1, uncovered=1

    4. Noise files that MUST be strictly excluded from all counts:
       - `<repo>/crates/chip-bdd/src/runner.rs`
       - `<repo>/crates/chip-cam/tests/integration.rs`
       - `<repo>/crates/chip-cam/src/tests/helper.rs`
       - `<repo>/crates/chip-cam/examples/demo.rs`
       - `<repo>/crates/chip-cam/benches/perf.rs`
       - `<repo>/crates/chip-cam/build.rs`
       - `<repo>/crates/chip-cli/src/main.rs`
       - `<repo>/crates/chip-gui/src/main.rs`
       - `<repo>/crates/chip-gui/src/linux_gsettings.rs`
       - `/opt/cargo/registry/src/index.crates.io/glam-0.29/src/vec3.rs`
       - `/rustc/abc123/library/core/src/option.rs`
    """
    root = str(repo_root.resolve()).replace("\\", "/")

    cam_lines = {
        "in-process": {1: 5, 2: 3, 3: 2, 4: 0, 5: 4, 6: 0, 7: 0, 8: 0},
        "cli":        {1: 2, 2: 1, 3: 0, 4: 6, 5: 0, 6: 3, 7: 0, 8: 0},
        "gui":        {1: 1, 2: 0, 3: 7, 4: 2, 5: 0, 6: 0, 7: 9, 8: 0},
    }
    cam_lines["combined"] = {
        ln: cam_lines["in-process"][ln] + cam_lines["cli"][ln] + cam_lines["gui"][ln]
        for ln in range(1, 9)
    }

    cam_branches = {
        "in-process": [
            [2, 5, 2, 15, 3, 1, 0, 0, 4],
            [4, 5, 4, 15, 0, 0, 0, 0, 4],
            [6, 5, 6, 15, 0, 0, 0, 0, 6],
        ],
        "cli": [
            [2, 5, 2, 15, 2, 0, 0, 0, 4],
            [4, 5, 4, 15, 4, 0, 0, 0, 4],
            [6, 5, 6, 15, 2, 0, 0, 0, 6],
        ],
        "gui": [
            [2, 5, 2, 15, 1, 0, 0, 0, 4],
            [4, 5, 4, 15, 2, 5, 0, 0, 4],
            [6, 5, 6, 15, 0, 0, 0, 0, 6],
        ],
    }
    cam_branches["combined"] = [
        [
            cam_branches["in-process"][i][0],
            cam_branches["in-process"][i][1],
            cam_branches["in-process"][i][2],
            cam_branches["in-process"][i][3],
            cam_branches["in-process"][i][4]
            + cam_branches["cli"][i][4]
            + cam_branches["gui"][i][4],
            cam_branches["in-process"][i][5]
            + cam_branches["cli"][i][5]
            + cam_branches["gui"][i][5],
            0,
            0,
            cam_branches["in-process"][i][8],
        ]
        for i in range(3)
    ]
    skipped_branch = [[7, 1, 7, 10, 0, 0, 0, 0, 2]]

    gui_lines = {
        "in-process": {10: 0, 11: 0, 12: 0},
        "cli":        {10: 0, 11: 0, 12: 0},
        "gui":        {10: 3, 11: 3, 12: 0},
        "combined":   {10: 3, 11: 3, 12: 0},
    }
    gui_branches = {
        "in-process": [[10, 4, 10, 12, 0, 0, 0, 0, 4]],
        "cli":        [[10, 4, 10, 12, 0, 0, 0, 0, 4]],
        "gui":        [[10, 4, 10, 12, 2, 0, 0, 0, 4]],
        "combined":   [[10, 4, 10, 12, 2, 0, 0, 0, 4]],
    }

    demo_lines = {
        "in-process": {1: 2, 2: 2, 3: 0, 4: 0},
        "cli":        {1: 4, 2: 1, 3: 0, 4: 0},
        "gui":        {1: 1, 2: 0, 3: 0, 4: 0},
        "combined":   {1: 7, 2: 3, 3: 0, 4: 0},
    }
    demo_branches = {
        "in-process": [[2, 4, 2, 12, 1, 0, 0, 0, 4]],
        "cli":        [[2, 4, 2, 12, 1, 0, 0, 0, 4]],
        "gui":        [[2, 4, 2, 12, 0, 0, 0, 0, 4]],
        "combined":   [[2, 4, 2, 12, 2, 0, 0, 0, 4]],
    }

    noise_paths = [
        f"{root}/crates/chip-bdd/src/runner.rs",
        f"{root}/crates/chip-cam/tests/integration.rs",
        f"{root}/crates/chip-cam/src/tests/helper.rs",
        f"{root}/crates/chip-cam/examples/demo.rs",
        f"{root}/crates/chip-cam/benches/perf.rs",
        f"{root}/crates/chip-cam/build.rs",
        f"{root}/crates/chip-cli/src/main.rs",
        f"{root}/crates/chip-gui/src/main.rs",
        f"{root}/crates/chip-gui/src/linux_gsettings.rs",
        "/opt/cargo/registry/src/index.crates.io/glam-0.29/src/vec3.rs",
        "/rustc/abc123/library/core/src/option.rs",
    ]

    exports: dict[str, dict[str, Any]] = {}
    for prof in ("in-process", "cli", "gui", "combined"):
        files = [
            _make_file_entry(
                f"{root}/crates/chip-cam/src/ops.rs",
                cam_lines[prof],
                cam_branches[prof],
                extra_skipped_branches=skipped_branch,
            ),
            _make_file_entry(
                f"{root}/crates/chip-gui/src/app/self_test.rs",
                gui_lines[prof],
                gui_branches[prof],
            ),
            _make_file_entry(
                f"{root}/crates/chip-demos/src/gallery.rs",
                demo_lines[prof],
                demo_branches[prof],
            ),
        ]
        # Noise files are deliberately marked 100% covered to ensure they never leak into metrics.
        for np in noise_paths:
            files.append(
                _make_file_entry(
                    np,
                    {1: 99, 2: 99},
                    [[1, 1, 1, 5, 99, 99, 0, 0, 4]],
                )
            )
        exports[prof] = _make_export_payload(files)

    return exports


class TestLlvmSegmentAndBranchExtraction(unittest.TestCase):
    def test_line_extraction_wrapped_gap_skipped_and_nested_closing_brace(self) -> None:
        # Simulates a function on lines 1..10:
        #   line 1: fn entry (count=10)
        #   line 2: wrapped inside fn (count=10)
        #   line 3: if cond { (wrapped count=10, inner region starts at col 12 with count=0)
        #   line 4: wrapped inside uncovered if-body (count=0)
        #   line 5: closing `}` at col 6 returns to outer count=10 (is_region_entry=False -> still count=0!)
        #   line 6: gap region from line 5 col 7 (is_gap_region=True -> line 6 NOT mapped!)
        #   line 7: region entry resumes at col 5 (count=10)
        #   line 8: skipped region starts at col 1 (has_count=False, is_region_entry=True -> NOT mapped!)
        #   line 9: wrapped inside skipped region (has_count=False -> NOT mapped!)
        #   line 10: skipped region ends + fn ends (has_count=False -> NOT mapped!)
        file_entry = {
            "filename": "crates/chip-math/src/lib.rs",
            "segments": [
                [1, 1, 10, True, True, False],
                [3, 12, 0, True, True, False],
                [5, 6, 10, True, False, False],
                [5, 7, 10, True, False, True],
                [7, 5, 10, True, True, False],
                [7, 20, 0, False, False, False],
                [8, 1, 0, False, True, False],
                [10, 1, 0, False, False, False],
            ],
            "branches": [],
            "summary": {
                "lines": {"count": 6, "covered": 4, "percent": 66.67},
                "branches": {"count": 0, "covered": 0, "notcovered": 0, "percent": 0.0},
            },
        }
        all_lines, covered_lines = bc.extract_file_line_coverage(file_entry)
        self.assertEqual(all_lines, frozenset({1, 2, 3, 4, 5, 7}))
        self.assertEqual(covered_lines, frozenset({1, 2, 3, 7}))

    def test_line_extraction_handles_llvm23_closure_and_generic_summary_diffs(self) -> None:
        # Simulates real LLVM 23 behavior on Rust files:
        # 1) Nested closure on same line inflates summary.lines.count above unique physical lines.
        # 2) Generic monomorphizations can make segments cover MORE lines than summary.lines.covered.
        file_entry = _make_file_entry("crates/chip-sim/src/driver.rs", {1: 5, 2: 3, 3: 0})
        file_entry["summary"]["lines"] = {"count": 4, "covered": 1, "percent": 25.0}
        all_lines, covered_lines = bc.extract_file_line_coverage(file_entry)
        self.assertEqual(all_lines, frozenset({1, 2, 3}))
        self.assertEqual(covered_lines, frozenset({1, 2}))

    def test_line_extraction_rejects_inconsistent_summary(self) -> None:
        file_entry = _make_file_entry("crates/chip-math/src/lib.rs", {1: 5, 2: 0})
        file_entry["summary"]["lines"]["count"] = 1  # fewer than unique physical lines (2)
        with self.assertRaisesRegex(ValueError, "inconsistent with llvm-cov summary.lines"):
            bc.extract_file_line_coverage(file_entry)

        file_entry2 = _make_file_entry("crates/chip-math/src/lib.rs", {1: 5, 2: 0})
        file_entry2["summary"]["lines"] = {"count": 2, "covered": 3, "percent": 150.0}
        with self.assertRaisesRegex(ValueError, "invalid llvm-cov summary.lines"):
            bc.extract_file_line_coverage(file_entry2)

    def test_branch_extraction_deduplicates_generic_monomorphizations_and_skips_kind2(
        self,
    ) -> None:
        # Two generic monomorphizations at identical (line, col) must deduplicate to ONE
        # physical branch site (2 arms) with unioned True/False coverage, plus one
        # MCDCBranchRegion (kind=6) and one SkippedRegion (kind=2) ignored.
        # Also simulates an odd summary.branches.count from a half-folded arm ([True: N, Folded]).
        file_entry = {
            "filename": "crates/chip-math/src/vec.rs",
            "segments": [],
            "branches": [
                [10, 5, 10, 15, 3, 0, 0, 0, 4],  # inst #0: true covered, false missed
                [10, 5, 10, 15, 0, 2, 0, 0, 4],  # inst #1: true missed, false covered -> union BOTH!
                [12, 5, 12, 15, 1, 0, 0, 0, 6],  # MCDCBranchRegion: true covered, false missed
                [14, 5, 14, 15, 9, 9, 0, 0, 2],  # SkippedRegion: MUST be ignored
            ],
            "summary": {
                "lines": {"count": 0, "covered": 0, "percent": 0.0},
                "branches": {"count": 3, "covered": 2, "notcovered": 1, "percent": 66.67},
            },
        }
        all_arms, cov_arms = bc.extract_file_branch_coverage(file_entry)
        self.assertEqual(len(all_arms), 4)
        self.assertEqual(len(cov_arms), 3)

    def test_branch_extraction_rejects_inconsistent_summary(self) -> None:
        file_entry = _make_file_entry(
            "crates/chip-math/src/lib.rs",
            {1: 1},
            [[1, 1, 1, 10, 1, 0, 0, 0, 4]],
        )
        file_entry["summary"]["branches"] = {"count": 0, "covered": 0, "notcovered": 0, "percent": 0.0}
        with self.assertRaisesRegex(ValueError, "inconsistent with llvm-cov summary.branches"):
            bc.extract_file_branch_coverage(file_entry)

        file_entry2 = _make_file_entry(
            "crates/chip-math/src/lib.rs",
            {1: 1},
            [[1, 1, 1, 10, 1, 0, 0, 0, 4]],
        )
        file_entry2["summary"]["branches"]["covered"] = 5  # covered > count
        with self.assertRaisesRegex(ValueError, "invalid llvm-cov summary.branches"):
            bc.extract_file_branch_coverage(file_entry2)


class TestPathFilteringAndCrateClassification(unittest.TestCase):
    def test_workspace_library_filtering_and_exclusions(self) -> None:
        repo = Path("/workspace/ChipCutter")
        self.assertEqual(
            bc.classify_source_path("/workspace/ChipCutter/crates/chip-cam/src/ops.rs", repo),
            ("chip-cam", "crates/chip-cam/src/ops.rs"),
        )
        self.assertEqual(
            bc.classify_source_path("crates/chip-gui/src/app/self_test.rs", repo),
            ("chip-gui", "crates/chip-gui/src/app/self_test.rs"),
        )
        self.assertEqual(
            bc.classify_source_path("crates/chip-demos/src/lib.rs", repo),
            ("chip-demos", "crates/chip-demos/src/lib.rs"),
        )
        self.assertEqual(bc.crate_group("chip-cam"), "core")
        self.assertEqual(bc.crate_group("chip-demos"), "samples_fixtures")
        self.assertEqual(bc.crate_group("chip-fixtures"), "samples_fixtures")
        self.assertEqual(len(bc.CORE_CRATES), 18)
        self.assertEqual(len(bc.SAMPLES_FIXTURES_CRATES), 2)
        self.assertEqual(len(bc.ALL_LIBRARY_CRATES), 20)

        excluded = [
            "/workspace/ChipCutter/crates/chip-bdd/src/lib.rs",
            "/workspace/ChipCutter/crates/chip-cam/tests/e2e.rs",
            "/workspace/ChipCutter/crates/chip-cam/src/tests/unit.rs",
            "/workspace/ChipCutter/crates/chip-cam/examples/run.rs",
            "/workspace/ChipCutter/crates/chip-cam/benches/bench.rs",
            "/workspace/ChipCutter/crates/chip-cam/build.rs",
            "/workspace/ChipCutter/crates/chip-cli/src/main.rs",
            "/workspace/ChipCutter/crates/chip-gui/src/main.rs",
            "/workspace/ChipCutter/crates/chip-gui/src/linux_gsettings.rs",
            "/opt/cargo/registry/src/index/glam/src/lib.rs",
            "/rustc/abcdef/library/std/src/vec.rs",
            "/other/repo/crates/chip-cam/src/lib.rs",
            "crates/chip-cam/src/../../secret.rs",
        ]
        for path in excluded:
            with self.subTest(path=path):
                self.assertIsNone(bc.classify_source_path(path, repo))


class TestSetUnionAggregationAndOverlapProofs(unittest.TestCase):
    def test_exact_four_profile_deduplication_core_18_vs_all_20_and_overlap(self) -> None:
        exports = _build_synthetic_four_profile_exports(REPO_ROOT)
        snapshot = bc.aggregate_and_verify_exports(
            exports,
            repo_root=REPO_ROOT,
            metadata={
                "generated_utc": "2026-12-13T12:00:00Z",
                "git_sha": "abcdef1",
                "git_tag": "v0.42.0",
                "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
                "bdd_scenarios": {
                    "active": 240,
                    "in_process": "240/240",
                    "cli": "208/208",
                    "gui": "239/239",
                    "total_executions": 687,
                },
            },
        )

        # All 20 canonical library crates must be present (18 core + 2 samples_fixtures).
        self.assertEqual(len(snapshot["crates"]), 20)
        crates_by_name = {c["name"]: c for c in snapshot["crates"]}
        self.assertNotIn("chip-bdd", crates_by_name)

        # Verify chip-cam exact line & branch overlap partition.
        cam = crates_by_name["chip-cam"]
        self.assertEqual(cam["files"], 1)
        self.assertEqual(cam["lines"]["total"], 8)
        self.assertEqual(cam["lines"]["in_process"]["covered"], 4)
        self.assertEqual(cam["lines"]["cli"]["covered"], 4)
        self.assertEqual(cam["lines"]["gui"]["covered"], 4)
        self.assertEqual(cam["lines"]["combined"]["covered"], 7)
        self.assertEqual(
            cam["lines"]["overlap"],
            {
                "only_in_process": 1,
                "only_cli": 1,
                "only_gui": 1,
                "shared_2": 3,
                "shared_in_process_cli": 1,
                "shared_in_process_gui": 1,
                "shared_cli_gui": 1,
                "shared_all_3": 1,
                "total_covered": 7,
                "uncovered": 1,
            },
        )
        self.assertEqual(cam["branches"]["total"], 6)
        self.assertEqual(cam["branches"]["in_process"]["covered"], 2)
        self.assertEqual(cam["branches"]["cli"]["covered"], 3)
        self.assertEqual(cam["branches"]["gui"]["covered"], 3)
        self.assertEqual(cam["branches"]["combined"]["covered"], 5)
        self.assertEqual(
            cam["branches"]["overlap"],
            {
                "only_in_process": 1,
                "only_cli": 1,
                "only_gui": 1,
                "shared_2": 1,
                "shared_in_process_cli": 0,
                "shared_in_process_gui": 0,
                "shared_cli_gui": 1,
                "shared_all_3": 1,
                "total_covered": 5,
                "uncovered": 1,
            },
        )

        # Verify Core Production (18 crates): chip-cam + chip-gui (excludes chip-demos!).
        c18 = snapshot["scopes"]["core_18"]
        self.assertEqual(c18["crate_count"], 18)
        self.assertEqual(c18["lines"]["total"], 11)  # 8 + 3
        self.assertEqual(c18["lines"]["in_process"]["covered"], 4)
        self.assertEqual(c18["lines"]["cli"]["covered"], 4)
        self.assertEqual(c18["lines"]["gui"]["covered"], 6)  # 4 + 2
        self.assertEqual(c18["lines"]["combined"]["covered"], 9)  # 7 + 2 (NOT 14!)
        self.assertEqual(c18["lines"]["overlap"]["only_gui"], 3)  # 1 + 2
        self.assertEqual(c18["lines"]["overlap"]["uncovered"], 2)  # 1 + 1

        self.assertEqual(c18["branches"]["total"], 8)  # 6 + 2
        self.assertEqual(c18["branches"]["combined"]["covered"], 6)  # 5 + 1
        self.assertEqual(c18["branches"]["overlap"]["only_gui"], 2)  # 1 + 1

        # Verify All Workspace Libraries (20 crates): Core 18 + chip-demos.
        a20 = snapshot["scopes"]["all_20"]
        self.assertEqual(a20["crate_count"], 20)
        self.assertEqual(a20["lines"]["total"], 15)  # 11 + 4
        self.assertEqual(a20["lines"]["in_process"]["covered"], 6)  # 4 + 2
        self.assertEqual(a20["lines"]["cli"]["covered"], 6)  # 4 + 2
        self.assertEqual(a20["lines"]["gui"]["covered"], 7)  # 6 + 1
        self.assertEqual(a20["lines"]["combined"]["covered"], 11)  # 9 + 2 (NOT 19!)
        self.assertEqual(a20["lines"]["overlap"]["shared_all_3"], 2)  # 1 + 1
        self.assertEqual(a20["lines"]["overlap"]["shared_2"], 4)  # 3 + 1

        self.assertEqual(a20["branches"]["total"], 10)  # 8 + 2
        self.assertEqual(a20["branches"]["combined"]["covered"], 7)  # 6 + 1
        self.assertEqual(a20["branches"]["overlap"]["shared_2"], 2)  # 1 + 1
        self.assertEqual(a20["branches"]["overlap"]["uncovered"], 3)  # 2 + 1

        # Verification flags all strictly True.
        self.assertEqual(
            snapshot["verification"],
            {
                "set_union_exact_lines": True,
                "set_union_exact_branches": True,
                "bounds_verified": True,
                "overlap_partition_verified": True,
            },
        )


class TestNegativeDoubleCountingAndInvariantRejections(unittest.TestCase):
    def setUp(self) -> None:
        self.exports = _build_synthetic_four_profile_exports(REPO_ROOT)
        self.snapshot = bc.aggregate_and_verify_exports(
            self.exports,
            repo_root=REPO_ROOT,
            metadata={
                "generated_utc": "2026-12-13T12:00:00Z",
                "git_sha": "abcdef1",
                "git_tag": "v0.42.0",
                "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            },
        )
        self.ledger = bc.merge_coverage_ledger(None, self.snapshot)

    def test_reject_double_counted_shared_lines_in_ledger(self) -> None:
        bad = copy.deepcopy(self.ledger)
        # Double-count shared lines: set combined = ip + cli + gui (exceeds true union & total!)
        c18_lines = bad["latest"]["scopes"]["core_18"]["lines"]
        c18_lines["combined"]["covered"] = (
            c18_lines["in_process"]["covered"]
            + c18_lines["cli"]["covered"]
            + c18_lines["gui"]["covered"]
        )
        c18_lines["combined"]["pct"] = bc.compute_pct(
            c18_lines["combined"]["covered"], c18_lines["total"]
        )
        with self.assertRaises(ValueError):
            bc.validate_coverage_invariants(bad)

    def test_reject_inflated_shared_lines_within_total_via_venn_and_overlap(self) -> None:
        bad = copy.deepcopy(self.ledger)
        # Inflate combined from 9 to 10 (still <= total=11 and <= sum=14) by double-counting 1 shared line.
        c18_lines = bad["latest"]["scopes"]["core_18"]["lines"]
        c18_lines["combined"]["covered"] = 10
        c18_lines["combined"]["pct"] = bc.compute_pct(10, c18_lines["total"])
        c18_lines["overlap"]["total_covered"] = 10
        c18_lines["overlap"]["uncovered"] = 1
        c18_lines["overlap"]["only_in_process"] += 1  # fudge overlap to hide double-count
        with self.assertRaises(ValueError):
            bc.validate_coverage_invariants(bad)

    def test_reject_double_counted_shared_branches_in_ledger(self) -> None:
        bad = copy.deepcopy(self.ledger)
        c18_br = bad["latest"]["scopes"]["core_18"]["branches"]
        c18_br["combined"]["covered"] = (
            c18_br["in_process"]["covered"]
            + c18_br["cli"]["covered"]
            + c18_br["gui"]["covered"]
        )
        c18_br["combined"]["pct"] = bc.compute_pct(
            c18_br["combined"]["covered"], c18_br["total"]
        )
        with self.assertRaises(ValueError):
            bc.validate_coverage_invariants(bad)

    def test_reject_overlap_partition_sum_mismatch(self) -> None:
        bad = copy.deepcopy(self.ledger)
        bad["latest"]["scopes"]["all_20"]["lines"]["overlap"]["shared_2"] += 1
        with self.assertRaisesRegex(ValueError, "partition sum"):
            bc.validate_coverage_invariants(bad)

    def test_reject_covered_plus_uncovered_ne_total(self) -> None:
        bad = copy.deepcopy(self.ledger)
        bad["latest"]["scopes"]["all_20"]["branches"]["overlap"]["uncovered"] += 1
        with self.assertRaisesRegex(ValueError, "total_covered .* uncovered"):
            bc.validate_coverage_invariants(bad)

    def test_reject_false_verification_flag(self) -> None:
        bad = copy.deepcopy(self.ledger)
        bad["latest"]["verification"]["set_union_exact_lines"] = False
        with self.assertRaisesRegex(ValueError, "set_union_exact_lines"):
            bc.validate_coverage_invariants(bad)

    def test_reject_combined_export_missing_gui_covered_line(self) -> None:
        bad_exports = copy.deepcopy(self.exports)
        # Drop line 7 (covered by gui) from combined export -> combined != union!
        cam_entry = bad_exports["combined"]["data"][0]["files"][0]
        # Replace line 7 segment count from 9 to 0 and adjust its summary.
        for seg in cam_entry["segments"]:
            if seg[0] == 7 and seg[3]:
                seg[2] = 0
        cam_entry["summary"]["lines"]["covered"] -= 1
        with self.assertRaisesRegex(ValueError, "per-file line set-union mismatch"):
            bc.aggregate_and_verify_exports(bad_exports, repo_root=REPO_ROOT)

    def test_reject_combined_export_missing_gui_covered_branch(self) -> None:
        bad_exports = copy.deepcopy(self.exports)
        cam_entry = bad_exports["combined"]["data"][0]["files"][0]
        # Zero out false arm of branch 1 (covered by gui) in combined export.
        cam_entry["branches"][1][5] = 0
        cam_entry["summary"]["branches"]["covered"] -= 1
        with self.assertRaisesRegex(ValueError, "per-file branch set-union mismatch"):
            bc.aggregate_and_verify_exports(bad_exports, repo_root=REPO_ROOT)

    def test_reject_denominator_mismatch_across_drivers(self) -> None:
        bad_exports = copy.deepcopy(self.exports)
        # Add an extra executable line in cli export only.
        cam_entry = bad_exports["cli"]["data"][0]["files"][0]
        cam_entry["segments"].append([99, 1, 0, True, True, False])
        cam_entry["segments"].append([99, 80, 0, False, False, False])
        cam_entry["summary"]["lines"]["count"] += 1
        with self.assertRaisesRegex(ValueError, "executable line denominator mismatch"):
            bc.aggregate_and_verify_exports(bad_exports, repo_root=REPO_ROOT)

    def test_reject_absolute_local_path_in_ledger_metadata(self) -> None:
        bad = copy.deepcopy(self.ledger)
        bad["latest"]["excluded_binary_wrappers"].append("/home/alice/ChipCutter/main.rs")
        errors = bc.validate_coverage_ledger(bad)
        self.assertTrue(any("absolute path forbidden" in e for e in errors))

    def test_reject_crate_to_scope_reconciliation_mismatch(self) -> None:
        bad = copy.deepcopy(self.ledger)
        # Mutate chip-cam's total & uncovered without updating core_18 -> must fail!
        for c in bad["latest"]["crates"]:
            if c["name"] == "chip-cam":
                c["lines"]["total"] += 1
                c["lines"]["overlap"]["uncovered"] += 1
                for dk in ("in_process", "cli", "gui", "combined"):
                    c["lines"][dk]["pct"] = bc.compute_pct(
                        c["lines"][dk]["covered"], c["lines"]["total"]
                    )
                break
        with self.assertRaisesRegex(ValueError, "scopes.core_18.lines.total"):
            bc.validate_coverage_invariants(bad)

    def test_minimal_ledger_without_optional_pairwise_keys_remains_valid(self) -> None:
        # Ensures interop with minimal synthetic fixtures omitting pairwise sub-counts.
        minimal = copy.deepcopy(self.ledger)
        for scope_obj in minimal["latest"]["scopes"].values():
            for metric_key in ("lines", "branches"):
                ov = scope_obj[metric_key]["overlap"]
                for pk in ("shared_in_process_cli", "shared_in_process_gui", "shared_cli_gui"):
                    ov.pop(pk, None)
        for crate_obj in minimal["latest"]["crates"]:
            for metric_key in ("lines", "branches"):
                ov = crate_obj[metric_key]["overlap"]
                for pk in ("shared_in_process_cli", "shared_in_process_gui", "shared_cli_gui"):
                    ov.pop(pk, None)
        self.assertEqual(bc.validate_coverage_ledger(minimal), [])


class TestMonotonicLedgerMerge(unittest.TestCase):
    def test_monotonic_history_preserves_prior_releases_and_upserts_in_place(self) -> None:
        exports = _build_synthetic_four_profile_exports(REPO_ROOT)
        snap_v42 = bc.aggregate_and_verify_exports(
            exports,
            repo_root=REPO_ROOT,
            metadata={
                "generated_utc": "2026-12-10T10:00:00Z",
                "git_sha": "1111111",
                "git_tag": "v0.42.0",
                "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            },
        )
        ledger = bc.merge_coverage_ledger(None, snap_v42)
        self.assertEqual(len(ledger["history"]), 1)
        self.assertEqual(ledger["history"][0]["label"], "v0.42.0")

        # Add new release v0.43.0 -> must preserve v0.42.0 and append v0.43.0.
        snap_v43 = copy.deepcopy(snap_v42)
        snap_v43["git_sha"] = "2222222"
        snap_v43["git_tag"] = "v0.43.0"
        snap_v43["generated_utc"] = "2026-12-13T12:00:00Z"
        ledger = bc.merge_coverage_ledger(ledger, snap_v43)
        self.assertEqual([h["label"] for h in ledger["history"]], ["v0.42.0", "v0.43.0"])

        # Re-run on same tag v0.43.0 -> must update in place without duplicating.
        snap_v43_rerun = copy.deepcopy(snap_v43)
        snap_v43_rerun["git_sha"] = "3333333"
        snap_v43_rerun["generated_utc"] = "2026-12-13T14:00:00Z"
        ledger = bc.merge_coverage_ledger(ledger, snap_v43_rerun)
        self.assertEqual([h["label"] for h in ledger["history"]], ["v0.42.0", "v0.43.0"])
        self.assertEqual(ledger["history"][1]["git_sha"], "3333333")
        self.assertEqual(ledger["latest"]["git_sha"], "3333333")

        # Untagged commit appends using git_sha as label.
        snap_untagged = copy.deepcopy(snap_v43_rerun)
        snap_untagged["git_sha"] = "4444444"
        snap_untagged["git_tag"] = None
        snap_untagged["generated_utc"] = "2026-12-14T08:00:00Z"
        ledger = bc.merge_coverage_ledger(ledger, snap_untagged)
        self.assertEqual(
            [h["label"] for h in ledger["history"]],
            ["v0.42.0", "v0.43.0", "4444444"],
        )


class TestBddReportParsingMarkdownAndCli(unittest.TestCase):
    def test_parse_bdd_report_terminal_output(self) -> None:
        sample_stdout = """
===============================================================================================================
  ChipCutter BDD Multi-Driver Behavior Report — PASS
===============================================================================================================
  Driver       Total Applicable  Supported  Passed  Failed  Ignored  Disabled  Not Yet Supported  Not Applicable
  cli            240        208        208     208       0        0         0                  0              32
---------------------------------------------------------------------------------------------------------------
  Seed / Iterations: CHIP_BDD_SEED=42 (x1), total elapsed 1.23s
===============================================================================================================
"""
        stats = bc.parse_bdd_report_output(sample_stdout, "cli")
        self.assertEqual(stats.total, 240)
        self.assertEqual(stats.applicable, 208)
        self.assertEqual(stats.passed, 208)
        self.assertEqual(stats.active, 240)
        self.assertEqual(stats.not_applicable, 32)

        all_stats = {
            "in-process": bc.DriverRunStats("in-process", 240, 240, 240, 240, 0, 0, 0, 0, 0),
            "cli": stats,
            "gui": bc.DriverRunStats("gui", 240, 239, 239, 239, 0, 0, 0, 0, 1),
        }
        self.assertEqual(
            bc.build_bdd_scenarios_metadata(all_stats),
            {
                "active": 240,
                "in_process": "240/240",
                "cli": "208/208",
                "gui": "239/239",
                "total_executions": 687,
            },
        )

    def test_cli_offline_replay_markdown_and_check_invariants_end_to_end(self) -> None:
        exports = _build_synthetic_four_profile_exports(REPO_ROOT)
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            exports_dir = tmp / "exports"
            exports_dir.mkdir()
            for prof, payload in exports.items():
                (exports_dir / f"{prof}.json").write_text(
                    json.dumps(payload), encoding="utf-8"
                )
            (exports_dir / "bdd-scenarios.json").write_text(
                json.dumps(
                    {
                        "active": 240,
                        "in_process": "240/240",
                        "cli": "208/208",
                        "gui": "239/239",
                        "total_executions": 687,
                    }
                ),
                encoding="utf-8",
            )

            ledger_path = tmp / "bdd-coverage.json"
            json_out_path = tmp / "snapshot.json"
            md_out_path = tmp / "summary.md"

            buf_out = io.StringIO()
            buf_err = io.StringIO()
            with redirect_stdout(buf_out), redirect_stderr(buf_err):
                rc = bc.main(
                    [
                        "--repo",
                        str(REPO_ROOT),
                        "--from-exports-dir",
                        str(exports_dir),
                        "--update-ledger",
                        str(ledger_path),
                        "--json-out",
                        str(json_out_path),
                        "--markdown-out",
                        str(md_out_path),
                        "--print-summary",
                        "--git-sha",
                        "deadbeef",
                        "--git-tag",
                        "v0.42.0",
                    ]
                )
            self.assertEqual(rc, 0, msg=buf_err.getvalue())
            self.assertTrue(ledger_path.is_file())
            self.assertTrue(json_out_path.is_file())
            self.assertTrue(md_out_path.is_file())
            self.assertIn("Core (18):", buf_out.getvalue())

            md_text = md_out_path.read_text(encoding="utf-8")
            self.assertIn("Core Production (18 crates)", md_text)
            self.assertIn("All Workspace Libraries (20 crates)", md_text)
            self.assertIn("Unique vs. Shared Backend Overlap Proof", md_text)
            self.assertIn("`chip-cam`", md_text)
            self.assertIn("`chip-demos`", md_text)
            self.assertIn("`crates/chip-cli/src/main.rs`", md_text)

            # `--check-ledger` and `--check-invariants` must both exit 0 on valid ledger.
            for check_argv in (
                ["--check-ledger", str(ledger_path)],
                ["--check-invariants", str(ledger_path)],
                ["--check-ledger", str(json_out_path)],
            ):
                chk_out = io.StringIO()
                chk_err = io.StringIO()
                with redirect_stdout(chk_out), redirect_stderr(chk_err):
                    rc_chk = bc.main(check_argv)
                self.assertEqual(rc_chk, 0, msg=f"{check_argv}: {chk_err.getvalue()}")
                self.assertIn("OK:", chk_out.getvalue())

            # Corrupt ledger by double-counting combined lines -> `--check-ledger` must exit 1!
            corrupted = json.loads(ledger_path.read_text(encoding="utf-8"))
            corrupted["latest"]["scopes"]["core_18"]["lines"]["combined"]["covered"] = 14
            ledger_path.write_text(json.dumps(corrupted), encoding="utf-8")

            bad_out = io.StringIO()
            bad_err = io.StringIO()
            with redirect_stdout(bad_out), redirect_stderr(bad_err):
                rc_bad = bc.main(["--check-ledger", str(ledger_path)])
            self.assertEqual(rc_bad, 1)
            self.assertIn("FAIL:", bad_err.getvalue())

    def test_discover_llvm_tools_success_and_missing_remediation(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sysroot = Path(tmpdir)
            bin_dir = sysroot / "lib" / "rustlib" / "x86_64-unknown-linux-gnu" / "bin"
            bin_dir.mkdir(parents=True)

            vv_stdout = (
                "rustc 1.100.1 (20ddd0171 2026-11-25)\n"
                "host: x86_64-unknown-linux-gnu\n"
                "release: 1.100.1\n"
                "LLVM version: 23.1.5\n"
            )

            def fake_run(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                if "--print" in cmd:
                    return subprocess.CompletedProcess(cmd, 0, stdout=str(sysroot) + "\n", stderr="")
                return subprocess.CompletedProcess(cmd, 0, stdout=vv_stdout, stderr="")

            with mock.patch.object(bc.subprocess, "run", side_effect=fake_run):
                with self.assertRaisesRegex(RuntimeError, "rustup component add llvm-tools"):
                    bc.discover_llvm_tools("stable")

                (bin_dir / "llvm-profdata").write_text("", encoding="utf-8")
                (bin_dir / "llvm-cov").write_text("", encoding="utf-8")
                profdata, cov, tc_desc = bc.discover_llvm_tools("stable")
                self.assertEqual(profdata, bin_dir / "llvm-profdata")
                self.assertEqual(cov, bin_dir / "llvm-cov")
                self.assertEqual(tc_desc, "rustc 1.100.1 (LLVM 23.1.5)")


if __name__ == "__main__":
    unittest.main()
