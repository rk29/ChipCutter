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

    2. `crates/chip-gui/src/app/status_bar.rs` (group: core — genuine runtime GUI module)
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
       - `<repo>/crates/chip-cli/src/docgen/mod.rs`
       - `<repo>/crates/chip-cli/src/docgen/render_html.rs`
       - `<repo>/crates/chip-cli/src/docgen/render_md.rs`
       - `<repo>/crates/chip-gui/src/main.rs`
       - `<repo>/crates/chip-gui/src/linux_gsettings.rs`
       - `<repo>/crates/chip-gui/src/app/self_test.rs`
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
        f"{root}/crates/chip-cli/src/docgen/mod.rs",
        f"{root}/crates/chip-cli/src/docgen/render_html.rs",
        f"{root}/crates/chip-cli/src/docgen/render_md.rs",
        f"{root}/crates/chip-gui/src/main.rs",
        f"{root}/crates/chip-gui/src/linux_gsettings.rs",
        f"{root}/crates/chip-gui/src/app/self_test.rs",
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
                f"{root}/crates/chip-gui/src/app/status_bar.rs",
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


def _build_synthetic_five_profile_exports(
    repo_root: Path,
) -> dict[str, dict[str, Any]]:
    """Create 5 overlapping `llvm-cov export` payloads (in-process, cli, gui, mcp, combined).

    Hand-verifiable exact 4-set multiplicity buckets:
    1. `crates/chip-cam/src/ops.rs` (group: core) — 10 executable lines:
       - line 1: IP, CLI, GUI, MCP -> shared_by_count["4"] (all 4)
       - line 2: IP, CLI, GUI      -> shared_by_count["3"]
       - line 3: IP, CLI, MCP      -> shared_by_count["3"]
       - line 4: IP, GUI           -> shared_by_count["2"]
       - line 5: CLI, MCP          -> shared_by_count["2"]
       - line 6: IP only           -> unique_by_backend["in_process"]
       - line 7: CLI only          -> unique_by_backend["cli"]
       - line 8: GUI only          -> unique_by_backend["gui"]
       - line 9: MCP only          -> unique_by_backend["mcp"]
       - line 10: none             -> uncovered
       Counts: total=10, ip=5, cli=5, gui=4, mcp=4, sum=18, combined=9
       unique={ip:1, cli:1, gui:1, mcp:1} (sum=4), shared={"2":2, "3":2, "4":1} (sum=5)
       weighted = 4 + 2*2 + 3*2 + 4*1 = 18 == sum(backends)!

       4 active branch sites (= 8 arms) + 1 skipped (kind=2):
       - b0 (line 1, kind=4): T={IP,CLI,GUI,MCP} (4), F={IP,CLI,MCP} (3)
       - b1 (line 4, kind=4): T={IP,GUI} (2),         F={GUI} (only_gui)
       - b2 (line 6, kind=6): T={IP} (only_ip),       F={CLI} (only_cli)
       - b3 (line 9, kind=4): T={MCP} (only_mcp),     F=none (uncovered)
       Counts: total=8, ip=4, cli=3, gui=3, mcp=3, sum=13, combined=7
       unique={ip:1, cli:1, gui:1, mcp:1} (sum=4), shared={"2":1, "3":1, "4":1} (sum=3)
       weighted = 4 + 2*1 + 3*1 + 4*1 = 13 == sum(backends)!

    2. `crates/chip-mcp/src/server.rs` (group: core) — 3 lines, 2 branch arms:
       - lines 1, 2: MCP only -> unique_by_backend["mcp"] += 2
       - line 3: uncovered
       - b0 (line 1, kind=4): T={MCP}, F=none -> unique_by_backend["mcp"] += 1

    3. `crates/chip-gui/src/app/status_bar.rs` (group: core) — 3 lines, 2 branch arms:
       - lines 10, 11: GUI only -> unique_by_backend["gui"] += 2
       - line 12: uncovered
       - b0 (line 10, kind=4): T={GUI}, F=none -> unique_by_backend["gui"] += 1

    4. `crates/chip-demos/src/gallery.rs` (group: samples_fixtures) — 4 lines, 2 branch arms:
       - line 1: IP, CLI, GUI, MCP -> shared["4"]
       - line 2: IP, CLI, MCP      -> shared["3"]
       - line 3: none              -> uncovered
       - line 4: none              -> uncovered
       - b0 (line 2, kind=4): T={IP,CLI}, F=none -> shared["2"]
    """
    root = str(repo_root.resolve()).replace("\\", "/")
    drivers = ("in-process", "cli", "gui", "mcp")

    cam_lines: dict[str, dict[int, int]] = {
        "in-process": {1: 5, 2: 3, 3: 2, 4: 1, 5: 0, 6: 4, 7: 0, 8: 0, 9: 0, 10: 0},
        "cli":        {1: 2, 2: 1, 3: 2, 4: 0, 5: 3, 6: 0, 7: 3, 8: 0, 9: 0, 10: 0},
        "gui":        {1: 1, 2: 4, 3: 0, 4: 2, 5: 0, 6: 0, 7: 0, 8: 7, 9: 0, 10: 0},
        "mcp":        {1: 6, 2: 0, 3: 5, 4: 0, 5: 2, 6: 0, 7: 0, 8: 0, 9: 8, 10: 0},
    }
    cam_lines["combined"] = {
        ln: sum(cam_lines[d][ln] for d in drivers) for ln in range(1, 11)
    }

    cam_branches: dict[str, list[list[int]]] = {
        "in-process": [
            [1, 5, 1, 15, 3, 2, 0, 0, 4],
            [4, 5, 4, 15, 1, 0, 0, 0, 4],
            [6, 5, 6, 15, 2, 0, 0, 0, 6],
            [9, 5, 9, 15, 0, 0, 0, 0, 4],
        ],
        "cli": [
            [1, 5, 1, 15, 2, 1, 0, 0, 4],
            [4, 5, 4, 15, 0, 0, 0, 0, 4],
            [6, 5, 6, 15, 0, 3, 0, 0, 6],
            [9, 5, 9, 15, 0, 0, 0, 0, 4],
        ],
        "gui": [
            [1, 5, 1, 15, 1, 0, 0, 0, 4],
            [4, 5, 4, 15, 2, 5, 0, 0, 4],
            [6, 5, 6, 15, 0, 0, 0, 0, 6],
            [9, 5, 9, 15, 0, 0, 0, 0, 4],
        ],
        "mcp": [
            [1, 5, 1, 15, 4, 3, 0, 0, 4],
            [4, 5, 4, 15, 0, 0, 0, 0, 4],
            [6, 5, 6, 15, 0, 0, 0, 0, 6],
            [9, 5, 9, 15, 7, 0, 0, 0, 4],
        ],
    }
    cam_branches["combined"] = [
        [
            cam_branches["in-process"][i][0],
            cam_branches["in-process"][i][1],
            cam_branches["in-process"][i][2],
            cam_branches["in-process"][i][3],
            sum(cam_branches[d][i][4] for d in drivers),
            sum(cam_branches[d][i][5] for d in drivers),
            0,
            0,
            cam_branches["in-process"][i][8],
        ]
        for i in range(4)
    ]
    skipped_branch = [[7, 1, 7, 10, 0, 0, 0, 0, 2]]

    mcp_lines = {
        "in-process": {1: 0, 2: 0, 3: 0},
        "cli":        {1: 0, 2: 0, 3: 0},
        "gui":        {1: 0, 2: 0, 3: 0},
        "mcp":        {1: 5, 2: 4, 3: 0},
        "combined":   {1: 5, 2: 4, 3: 0},
    }
    mcp_branches = {
        "in-process": [[1, 4, 1, 12, 0, 0, 0, 0, 4]],
        "cli":        [[1, 4, 1, 12, 0, 0, 0, 0, 4]],
        "gui":        [[1, 4, 1, 12, 0, 0, 0, 0, 4]],
        "mcp":        [[1, 4, 1, 12, 3, 0, 0, 0, 4]],
        "combined":   [[1, 4, 1, 12, 3, 0, 0, 0, 4]],
    }

    gui_lines = {
        "in-process": {10: 0, 11: 0, 12: 0},
        "cli":        {10: 0, 11: 0, 12: 0},
        "gui":        {10: 3, 11: 3, 12: 0},
        "mcp":        {10: 0, 11: 0, 12: 0},
        "combined":   {10: 3, 11: 3, 12: 0},
    }
    gui_branches = {
        "in-process": [[10, 4, 10, 12, 0, 0, 0, 0, 4]],
        "cli":        [[10, 4, 10, 12, 0, 0, 0, 0, 4]],
        "gui":        [[10, 4, 10, 12, 2, 0, 0, 0, 4]],
        "mcp":        [[10, 4, 10, 12, 0, 0, 0, 0, 4]],
        "combined":   [[10, 4, 10, 12, 2, 0, 0, 0, 4]],
    }

    demo_lines = {
        "in-process": {1: 2, 2: 2, 3: 0, 4: 0},
        "cli":        {1: 4, 2: 1, 3: 0, 4: 0},
        "gui":        {1: 1, 2: 0, 3: 0, 4: 0},
        "mcp":        {1: 3, 2: 2, 3: 0, 4: 0},
        "combined":   {1: 10, 2: 5, 3: 0, 4: 0},
    }
    demo_branches = {
        "in-process": [[2, 4, 2, 12, 1, 0, 0, 0, 4]],
        "cli":        [[2, 4, 2, 12, 1, 0, 0, 0, 4]],
        "gui":        [[2, 4, 2, 12, 0, 0, 0, 0, 4]],
        "mcp":        [[2, 4, 2, 12, 0, 0, 0, 0, 4]],
        "combined":   [[2, 4, 2, 12, 2, 0, 0, 0, 4]],
    }

    noise_paths = [
        f"{root}/crates/chip-bdd/src/runner.rs",
        f"{root}/crates/chip-cam/tests/integration.rs",
        f"{root}/crates/chip-cli/src/main.rs",
        f"{root}/crates/chip-cli/src/docgen/mod.rs",
        f"{root}/crates/chip-cli/src/docgen/render_html.rs",
        f"{root}/crates/chip-cli/src/docgen/render_md.rs",
        f"{root}/crates/chip-gui/src/main.rs",
        f"{root}/crates/chip-gui/src/linux_gsettings.rs",
        f"{root}/crates/chip-gui/src/app/self_test.rs",
    ]

    exports: dict[str, dict[str, Any]] = {}
    for prof in (*drivers, "combined"):
        files = [
            _make_file_entry(
                f"{root}/crates/chip-cam/src/ops.rs",
                cam_lines[prof],
                cam_branches[prof],
                extra_skipped_branches=skipped_branch,
            ),
            _make_file_entry(
                f"{root}/crates/chip-mcp/src/server.rs",
                mcp_lines[prof],
                mcp_branches[prof],
            ),
            _make_file_entry(
                f"{root}/crates/chip-gui/src/app/status_bar.rs",
                gui_lines[prof],
                gui_branches[prof],
            ),
            _make_file_entry(
                f"{root}/crates/chip-demos/src/gallery.rs",
                demo_lines[prof],
                demo_branches[prof],
            ),
        ]
        for np in noise_paths:
            files.append(
                _make_file_entry(np, {1: 99, 2: 99}, [[1, 1, 1, 5, 99, 99, 0, 0, 4]])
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
            bc.classify_source_path("crates/chip-gui/src/app/status_bar.rs", repo),
            ("chip-gui", "crates/chip-gui/src/app/status_bar.rs"),
        )
        self.assertEqual(
            bc.classify_source_path("crates/chip-cli/src/commands/validate.rs", repo),
            ("chip-cli", "crates/chip-cli/src/commands/validate.rs"),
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
            "/workspace/ChipCutter/crates/chip-cli/src/docgen/mod.rs",
            "/workspace/ChipCutter/crates/chip-cli/src/docgen/render_html.rs",
            "/workspace/ChipCutter/crates/chip-cli/src/docgen/render_md.rs",
            "/workspace/ChipCutter/crates/chip-gui/src/main.rs",
            "/workspace/ChipCutter/crates/chip-gui/src/linux_gsettings.rs",
            "/workspace/ChipCutter/crates/chip-gui/src/app/self_test.rs",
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
                "drivers_executed": ["in-process", "cli", "gui"],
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

        # Verify chip-cam exact line & branch overlap partition (schema_version = 2).
        cam = crates_by_name["chip-cam"]
        self.assertEqual(cam["files"], 1)
        self.assertEqual(cam["lines"]["total"], 8)
        self.assertEqual(cam["lines"]["backends"]["in_process"]["covered"], 4)
        self.assertEqual(cam["lines"]["backends"]["cli"]["covered"], 4)
        self.assertEqual(cam["lines"]["backends"]["gui"]["covered"], 4)
        self.assertEqual(cam["lines"]["combined"]["covered"], 7)
        self.assertEqual(
            cam["lines"]["overlap"],
            {
                "unique_by_backend": {"in_process": 1, "cli": 1, "gui": 1},
                "shared_by_count": {"2": 3, "3": 1},
                "shared_partial": 3,
                "shared_all": 1,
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
                "unique_by_backend": {"in_process": 1, "cli": 1, "gui": 1},
                "shared_by_count": {"2": 1, "3": 1},
                "shared_partial": 1,
                "shared_all": 1,
                "total_covered": 5,
                "uncovered": 1,
            },
        )

        # Verify Core Production (18 crates): chip-cam + chip-gui (excludes chip-demos!).
        c18 = snapshot["scopes"]["core_18"]
        self.assertEqual(c18["crate_count"], 18)
        self.assertEqual(c18["lines"]["total"], 11)
        self.assertEqual(c18["lines"]["in_process"]["covered"], 4)
        self.assertEqual(c18["lines"]["cli"]["covered"], 4)
        self.assertEqual(c18["lines"]["gui"]["covered"], 6)
        self.assertEqual(c18["lines"]["combined"]["covered"], 9)
        self.assertEqual(c18["lines"]["overlap"]["unique_by_backend"]["gui"], 3)
        self.assertEqual(c18["lines"]["overlap"]["uncovered"], 2)

        self.assertEqual(c18["branches"]["total"], 8)
        self.assertEqual(c18["branches"]["combined"]["covered"], 6)
        self.assertEqual(c18["branches"]["overlap"]["unique_by_backend"]["gui"], 2)

        # Verify All Workspace Libraries (20 crates): Core 18 + chip-demos.
        a20 = snapshot["scopes"]["all_20"]
        self.assertEqual(a20["crate_count"], 20)
        self.assertEqual(a20["lines"]["total"], 15)
        self.assertEqual(a20["lines"]["in_process"]["covered"], 6)
        self.assertEqual(a20["lines"]["cli"]["covered"], 6)
        self.assertEqual(a20["lines"]["gui"]["covered"], 7)
        self.assertEqual(a20["lines"]["combined"]["covered"], 11)
        self.assertEqual(a20["lines"]["overlap"]["shared_all"], 2)
        self.assertEqual(a20["lines"]["overlap"]["shared_partial"], 4)

        self.assertEqual(a20["branches"]["total"], 10)
        self.assertEqual(a20["branches"]["combined"]["covered"], 7)
        self.assertEqual(a20["branches"]["overlap"]["shared_partial"], 2)
        self.assertEqual(a20["branches"]["overlap"]["uncovered"], 3)

        self.assertEqual(
            snapshot["verification"],
            {
                "set_union_exact_lines": True,
                "set_union_exact_branches": True,
                "bounds_verified": True,
                "overlap_partition_verified": True,
                "weighted_inclusion_exclusion_verified": True,
            },
        )

    def test_exact_four_backend_mcp_deduplication_and_weighted_ie(self) -> None:
        exports = _build_synthetic_five_profile_exports(REPO_ROOT)
        snapshot = bc.aggregate_and_verify_exports(
            exports,
            repo_root=REPO_ROOT,
            metadata={
                "generated_utc": "2026-12-14T12:00:00Z",
                "git_sha": "feed123",
                "git_tag": "v0.44.0",
                "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
                "bdd_scenarios": {
                    "active": 292,
                    "in_process": "292/292",
                    "cli": "260/260",
                    "gui": "291/291",
                    "mcp": "260/260",
                    "total_executions": 1103,
                },
            },
        )

        self.assertEqual(snapshot["drivers_executed"], ["in-process", "cli", "gui", "mcp"])
        self.assertTrue(snapshot["verification"]["weighted_inclusion_exclusion_verified"])
        crates_by_name = {c["name"]: c for c in snapshot["crates"]}

        # chip-cam lines & branches exact 4-backend overlap
        cam = crates_by_name["chip-cam"]
        self.assertEqual(cam["lines"]["total"], 10)
        self.assertEqual(cam["lines"]["combined"]["covered"], 9)
        self.assertEqual(
            cam["lines"]["overlap"],
            {
                "unique_by_backend": {"in_process": 1, "cli": 1, "gui": 1, "mcp": 1},
                "shared_by_count": {"2": 2, "3": 2, "4": 1},
                "shared_partial": 4,
                "shared_all": 1,
                "total_covered": 9,
                "uncovered": 1,
            },
        )
        self.assertEqual(cam["branches"]["total"], 8)
        self.assertEqual(cam["branches"]["combined"]["covered"], 7)
        self.assertEqual(
            cam["branches"]["overlap"],
            {
                "unique_by_backend": {"in_process": 1, "cli": 1, "gui": 1, "mcp": 1},
                "shared_by_count": {"2": 1, "3": 1, "4": 1},
                "shared_partial": 2,
                "shared_all": 1,
                "total_covered": 7,
                "uncovered": 1,
            },
        )

        # chip-mcp uniquely covered by mcp backend
        mcp_cr = crates_by_name["chip-mcp"]
        self.assertEqual(mcp_cr["lines"]["backends"]["mcp"]["covered"], 2)
        self.assertEqual(mcp_cr["lines"]["overlap"]["unique_by_backend"]["mcp"], 2)
        self.assertEqual(mcp_cr["branches"]["overlap"]["unique_by_backend"]["mcp"], 1)

        # Core 18: chip-cam (10L/8B) + chip-mcp (3L/2B) + chip-gui (3L/2B) = 16L / 12B
        c18 = snapshot["scopes"]["core_18"]
        self.assertEqual(c18["lines"]["total"], 16)
        self.assertEqual(c18["lines"]["combined"]["covered"], 13)
        self.assertEqual(
            c18["lines"]["overlap"]["unique_by_backend"],
            {"in_process": 1, "cli": 1, "gui": 3, "mcp": 3},
        )
        self.assertEqual(c18["lines"]["overlap"]["shared_by_count"], {"2": 2, "3": 2, "4": 1})
        self.assertEqual(c18["lines"]["overlap"]["shared_partial"], 4)
        self.assertEqual(c18["lines"]["overlap"]["shared_all"], 1)

        # Verify N-set weighted inclusion-exclusion explicitly on Core 18 & All 20
        for sc in snapshot["scopes"].values():
            for mk in ("lines", "branches"):
                blk = sc[mk]
                ov = blk["overlap"]
                sum_backends = sum(blk["backends"][f]["covered"] for f in ("in_process", "cli", "gui", "mcp"))
                weighted = sum(ov["unique_by_backend"].values()) + sum(
                    k * ov["shared_by_count"][str(k)] for k in (2, 3, 4)
                )
                self.assertEqual(weighted, sum_backends)

        # All 20: Core 18 + chip-demos (4L/2B)
        a20 = snapshot["scopes"]["all_20"]
        self.assertEqual(a20["lines"]["total"], 20)
        self.assertEqual(a20["lines"]["combined"]["covered"], 15)
        self.assertEqual(a20["lines"]["overlap"]["shared_by_count"], {"2": 2, "3": 3, "4": 2})
        self.assertEqual(a20["lines"]["overlap"]["shared_partial"], 5)
        self.assertEqual(a20["lines"]["overlap"]["shared_all"], 2)

    def test_two_driver_subset_override(self) -> None:
        exports5 = _build_synthetic_five_profile_exports(REPO_ROOT)
        # Build an exact 2-driver combined export for (in-process, mcp).
        root = str(REPO_ROOT.resolve()).replace("\\", "/")
        ip_files = bc.parse_llvm_cov_export(exports5["in-process"], repo_root=REPO_ROOT)
        mcp_files = bc.parse_llvm_cov_export(exports5["mcp"], repo_root=REPO_ROOT)
        comb_entries = []
        for rel in sorted(ip_files.keys()):
            f_ip = ip_files[rel]
            f_mcp = mcp_files[rel]
            l_counts = {
                ln: (1 if (ln in f_ip.covered_lines or ln in f_mcp.covered_lines) else 0)
                for ln in f_ip.all_lines
            }
            # Reconstruct branch sites
            sites: dict[tuple[int, int, int, int, int, int], list[int]] = {}
            for arm in f_ip.all_branches:
                base = arm[:6]
                if base not in sites:
                    sites[base] = [base[0], base[1], base[2], base[3], 0, 0, base[4], base[5], 4]
                if arm in f_ip.covered_branches or arm in f_mcp.covered_branches:
                    if arm[6]:
                        sites[base][4] = 1
                    else:
                        sites[base][5] = 1
            comb_entries.append(_make_file_entry(f"{root}/{rel}", l_counts, list(sites.values())))
        subset_exports = {
            "in-process": exports5["in-process"],
            "mcp": exports5["mcp"],
            "combined": _make_export_payload(comb_entries),
        }
        snap = bc.aggregate_and_verify_exports(
            subset_exports, repo_root=REPO_ROOT, drivers=("in-process", "mcp")
        )
        self.assertEqual(snap["drivers_executed"], ["in-process", "mcp"])
        c18_ov = snap["scopes"]["core_18"]["lines"]["overlap"]
        self.assertEqual(c18_ov["shared_partial"], 0)
        self.assertEqual(list(c18_ov["shared_by_count"].keys()), ["2"])
        self.assertEqual(c18_ov["shared_all"], c18_ov["shared_by_count"]["2"])


class TestNegativeDoubleCountingAndInvariantRejections(unittest.TestCase):
    def setUp(self) -> None:
        self.exports = _build_synthetic_five_profile_exports(REPO_ROOT)
        self.snapshot = bc.aggregate_and_verify_exports(
            self.exports,
            repo_root=REPO_ROOT,
            metadata={
                "generated_utc": "2026-12-14T12:00:00Z",
                "git_sha": "feed123",
                "git_tag": "v0.44.0",
                "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            },
        )
        self.ledger = bc.merge_coverage_ledger(None, self.snapshot)

    def test_reject_double_counted_shared_lines_in_v2_ledger(self) -> None:
        bad = copy.deepcopy(self.ledger)
        c18_lines = bad["latest"]["scopes"]["core_18"]["lines"]
        c18_lines["combined"]["covered"] = sum(
            c18_lines["backends"][f]["covered"] for f in ("in_process", "cli", "gui", "mcp")
        )
        c18_lines["combined"]["pct"] = bc.compute_pct(
            c18_lines["combined"]["covered"], c18_lines["total"]
        )
        with self.assertRaises(ValueError):
            bc.validate_coverage_invariants(bad)

    def test_reject_inflated_shared_lines_within_total_via_weighted_ie(self) -> None:
        bad = copy.deepcopy(self.ledger)
        # Inflate combined from 13 to 14 (still <= total=16 and <= sum=22) and fudge unique_by_backend
        c18_lines = bad["latest"]["scopes"]["core_18"]["lines"]
        c18_lines["combined"]["covered"] = 14
        c18_lines["combined"]["pct"] = bc.compute_pct(14, c18_lines["total"])
        c18_lines["overlap"]["total_covered"] = 14
        c18_lines["overlap"]["uncovered"] = 2
        c18_lines["overlap"]["unique_by_backend"]["mcp"] += 1
        with self.assertRaisesRegex(ValueError, "weighted inclusion-exclusion"):
            bc.validate_coverage_invariants(bad)

    def test_reject_subtle_4_backend_weighted_ie_shift_preserving_partition_sum(self) -> None:
        # Clever tampering: shift 1 from shared_by_count["2"] to shared_by_count["3"]
        # Keeps shared_partial, partition sum == combined.covered, and total_covered + uncovered == total,
        # but violates exact 4-set weighted inclusion-exclusion!
        bad = copy.deepcopy(self.ledger)
        ov = bad["latest"]["scopes"]["core_18"]["lines"]["overlap"]
        ov["shared_by_count"]["2"] -= 1
        ov["shared_by_count"]["3"] += 1
        with self.assertRaisesRegex(ValueError, "weighted inclusion-exclusion"):
            bc.validate_coverage_invariants(bad)

    def test_reject_missing_backend_key_and_wrong_shared_by_count_keys(self) -> None:
        bad1 = copy.deepcopy(self.ledger)
        del bad1["latest"]["scopes"]["core_18"]["lines"]["overlap"]["unique_by_backend"]["mcp"]
        with self.assertRaisesRegex(ValueError, "unique_by_backend"):
            bc.validate_coverage_invariants(bad1)

        bad2 = copy.deepcopy(self.ledger)
        del bad2["latest"]["scopes"]["core_18"]["lines"]["overlap"]["shared_by_count"]["4"]
        with self.assertRaisesRegex(ValueError, "shared_by_count"):
            bc.validate_coverage_invariants(bad2)

        bad3 = copy.deepcopy(self.ledger)
        bad3["latest"]["scopes"]["core_18"]["lines"]["overlap"]["shared_partial"] += 1
        with self.assertRaisesRegex(ValueError, "shared_partial"):
            bc.validate_coverage_invariants(bad3)

    def test_reject_double_counted_shared_branches_in_ledger(self) -> None:
        bad = copy.deepcopy(self.ledger)
        c18_br = bad["latest"]["scopes"]["core_18"]["branches"]
        c18_br["combined"]["covered"] = sum(
            c18_br["backends"][f]["covered"] for f in ("in_process", "cli", "gui", "mcp")
        )
        c18_br["combined"]["pct"] = bc.compute_pct(
            c18_br["combined"]["covered"], c18_br["total"]
        )
        with self.assertRaises(ValueError):
            bc.validate_coverage_invariants(bad)

    def test_reject_overlap_partition_sum_mismatch(self) -> None:
        bad = copy.deepcopy(self.ledger)
        bad["latest"]["scopes"]["all_20"]["lines"]["overlap"]["shared_by_count"]["2"] += 1
        bad["latest"]["scopes"]["all_20"]["lines"]["overlap"]["shared_partial"] += 1
        with self.assertRaisesRegex(ValueError, "partition sum"):
            bc.validate_coverage_invariants(bad)

    def test_reject_covered_plus_uncovered_ne_total(self) -> None:
        bad = copy.deepcopy(self.ledger)
        bad["latest"]["scopes"]["all_20"]["branches"]["overlap"]["uncovered"] += 1
        with self.assertRaisesRegex(ValueError, "total_covered .* uncovered"):
            bc.validate_coverage_invariants(bad)

    def test_reject_false_verification_flags(self) -> None:
        for flag in ("set_union_exact_lines", "weighted_inclusion_exclusion_verified"):
            bad = copy.deepcopy(self.ledger)
            bad["latest"]["verification"][flag] = False
            with self.subTest(flag=flag):
                with self.assertRaisesRegex(ValueError, flag):
                    bc.validate_coverage_invariants(bad)

    def test_reject_combined_export_missing_mcp_covered_line(self) -> None:
        bad_exports = copy.deepcopy(self.exports)
        # Drop line 9 (covered uniquely by mcp) from combined export -> combined != union!
        cam_entry = bad_exports["combined"]["data"][0]["files"][0]
        for seg in cam_entry["segments"]:
            if seg[0] == 9 and seg[3]:
                seg[2] = 0
        cam_entry["summary"]["lines"]["covered"] -= 1
        with self.assertRaisesRegex(ValueError, "per-file line set-union mismatch"):
            bc.aggregate_and_verify_exports(bad_exports, repo_root=REPO_ROOT)

    def test_reject_combined_export_missing_mcp_covered_branch(self) -> None:
        bad_exports = copy.deepcopy(self.exports)
        cam_entry = bad_exports["combined"]["data"][0]["files"][0]
        # Zero out true arm of branch 3 (covered uniquely by mcp) in combined export.
        cam_entry["branches"][3][4] = 0
        cam_entry["summary"]["branches"]["covered"] -= 1
        with self.assertRaisesRegex(ValueError, "per-file branch set-union mismatch"):
            bc.aggregate_and_verify_exports(bad_exports, repo_root=REPO_ROOT)

    def test_reject_denominator_mismatch_across_drivers(self) -> None:
        bad_exports = copy.deepcopy(self.exports)
        cam_entry = bad_exports["mcp"]["data"][0]["files"][0]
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
        for c in bad["latest"]["crates"]:
            if c["name"] == "chip-cam":
                c["lines"]["total"] += 1
                c["lines"]["overlap"]["uncovered"] += 1
                for dk in ("in_process", "cli", "gui", "mcp"):
                    pct = bc.compute_pct(c["lines"]["backends"][dk]["covered"], c["lines"]["total"])
                    c["lines"]["backends"][dk]["pct"] = pct
                    c["lines"][dk]["pct"] = pct
                c["lines"]["combined"]["pct"] = bc.compute_pct(
                    c["lines"]["combined"]["covered"], c["lines"]["total"]
                )
                break
        with self.assertRaisesRegex(ValueError, "scopes.core_18.lines.total"):
            bc.validate_coverage_invariants(bad)

    def test_committed_v2_ledger_is_valid_and_v1_optional_pairwise_works(self) -> None:
        committed = json.loads((REPO_ROOT / "docs" / "bdd-coverage.json").read_text(encoding="utf-8"))
        self.assertEqual(committed["schema_version"], 2)
        self.assertEqual(committed["latest"]["drivers_executed"], ["in-process", "cli", "gui", "mcp"])
        self.assertGreaterEqual(len(committed["history"]), 2)
        self.assertEqual(committed["history"][0]["git_sha"], "9eaebc3")
        self.assertEqual(bc.validate_coverage_ledger(committed), [])

        # Build a valid schema_version=1 ledger (with pairwise keys) and confirm both
        # full v1 and minimal v1 (without optional pairwise keys) validate cleanly.
        v1_ledger = _build_synthetic_v1_ledger()
        self.assertEqual(v1_ledger["schema_version"], 1)
        self.assertEqual(bc.validate_coverage_ledger(v1_ledger), [])

        minimal = copy.deepcopy(v1_ledger)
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


def _make_v1_metric(
    total: int,
    only_ip: int,
    only_cli: int,
    only_gui: int,
    sh_ip_cli: int,
    sh_ip_gui: int,
    sh_cli_gui: int,
    sh_all_3: int,
) -> dict[str, Any]:
    shared_2 = sh_ip_cli + sh_ip_gui + sh_cli_gui
    ip_cov = only_ip + sh_ip_cli + sh_ip_gui + sh_all_3
    cli_cov = only_cli + sh_ip_cli + sh_cli_gui + sh_all_3
    gui_cov = only_gui + sh_ip_gui + sh_cli_gui + sh_all_3
    comb_cov = only_ip + only_cli + only_gui + shared_2 + sh_all_3
    return {
        "total": total,
        "in_process": {"covered": ip_cov, "pct": bc.compute_pct(ip_cov, total)},
        "cli": {"covered": cli_cov, "pct": bc.compute_pct(cli_cov, total)},
        "gui": {"covered": gui_cov, "pct": bc.compute_pct(gui_cov, total)},
        "combined": {"covered": comb_cov, "pct": bc.compute_pct(comb_cov, total)},
        "overlap": {
            "only_in_process": only_ip,
            "only_cli": only_cli,
            "only_gui": only_gui,
            "shared_2": shared_2,
            "shared_in_process_cli": sh_ip_cli,
            "shared_in_process_gui": sh_ip_gui,
            "shared_cli_gui": sh_cli_gui,
            "shared_all_3": sh_all_3,
            "total_covered": comb_cov,
            "uncovered": total - comb_cov,
        },
    }


def _sum_v1_metrics(blocks: list[dict[str, Any]]) -> dict[str, Any]:
    return _make_v1_metric(
        total=sum(b["total"] for b in blocks),
        only_ip=sum(b["overlap"]["only_in_process"] for b in blocks),
        only_cli=sum(b["overlap"]["only_cli"] for b in blocks),
        only_gui=sum(b["overlap"]["only_gui"] for b in blocks),
        sh_ip_cli=sum(b["overlap"]["shared_in_process_cli"] for b in blocks),
        sh_ip_gui=sum(b["overlap"]["shared_in_process_gui"] for b in blocks),
        sh_cli_gui=sum(b["overlap"]["shared_cli_gui"] for b in blocks),
        sh_all_3=sum(b["overlap"]["shared_all_3"] for b in blocks),
    )


def _build_synthetic_v1_ledger() -> dict[str, Any]:
    crates: list[dict[str, Any]] = []
    for idx, name in enumerate(sorted(bc.CORE_CRATES)):
        crates.append(
            {
                "name": name,
                "group": "core",
                "files": 3 + (idx % 4),
                "lines": _make_v1_metric(100 + idx * 10, 5, 4, 6, 8, 9, 3, 40 + idx),
                "branches": _make_v1_metric(40 + idx * 4, 2, 1, 3, 3, 4, 1, 12 + (idx % 5)),
            }
        )
    for idx, name in enumerate(sorted(bc.SAMPLES_FIXTURES_CRATES)):
        crates.append(
            {
                "name": name,
                "group": "samples_fixtures",
                "files": 2 + idx,
                "lines": _make_v1_metric(50 + idx * 10, 2, 1, 3, 2, 3, 1, 10 + idx),
                "branches": _make_v1_metric(20 + idx * 4, 1, 0, 1, 1, 1, 0, 4 + idx),
            }
        )

    core_crates = [c for c in crates if c["group"] == "core"]
    core_lines = _sum_v1_metrics([c["lines"] for c in core_crates])
    core_branches = _sum_v1_metrics([c["branches"] for c in core_crates])
    all_lines = _sum_v1_metrics([c["lines"] for c in crates])
    all_branches = _sum_v1_metrics([c["branches"] for c in crates])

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
        "description": "Synthetic schema_version=1 3-backend BDD coverage ledger for unit tests.",
        "latest": {
            "generated_utc": "2026-12-10T10:00:00Z",
            "git_sha": "9eaebc3",
            "git_tag": "v0.43.0",
            "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            "profile": "bdd-coverage",
            "drivers_executed": ["in-process", "cli", "gui"],
            "bdd_scenarios": {
                "total": 203,
                "active": 203,
                "ignored": 0,
                "disabled": 0,
                "in_process": "203/203",
                "cli": "173/173",
                "gui": "200/200",
                "total_executions": 576,
            },
            "excluded_crates": ["chip-bdd"],
            "excluded_binary_wrappers": ["crates/chip-gui/src/main.rs"],
            "scopes": {
                "core_18": {"crate_count": 18, "lines": core_lines, "branches": core_branches},
                "all_20": {"crate_count": 20, "lines": all_lines, "branches": all_branches},
            },
            "crates": crates,
            "verification": {
                "set_union_exact_lines": True,
                "set_union_exact_branches": True,
                "bounds_verified": True,
                "overlap_partition_verified": True,
                "inclusion_exclusion_verified": True,
            },
        },
        "history": [
            {
                "label": "9eaebc3",
                "git_sha": "9eaebc3",
                "generated_utc": "2026-12-10T10:00:00Z",
                "core_18": _hist_scope(core_lines, core_branches),
                "all_20": _hist_scope(all_lines, all_branches),
            }
        ],
    }


class TestMonotonicLedgerMerge(unittest.TestCase):
    def test_monotonic_history_preserves_prior_releases_and_upserts_in_place(self) -> None:
        exports = _build_synthetic_five_profile_exports(REPO_ROOT)
        snap_v43 = bc.aggregate_and_verify_exports(
            exports,
            repo_root=REPO_ROOT,
            metadata={
                "generated_utc": "2026-12-10T10:00:00Z",
                "git_sha": "1111111",
                "git_tag": "v0.43.0",
                "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            },
        )
        ledger = bc.merge_coverage_ledger(None, snap_v43)
        self.assertEqual(ledger["schema_version"], 2)
        self.assertEqual(len(ledger["history"]), 1)
        self.assertEqual(ledger["history"][0]["label"], "v0.43.0")

        # Add new release v0.44.0 -> must preserve v0.43.0 and append v0.44.0.
        snap_v44 = copy.deepcopy(snap_v43)
        snap_v44["git_sha"] = "2222222"
        snap_v44["git_tag"] = "v0.44.0"
        snap_v44["generated_utc"] = "2026-12-14T12:00:00Z"
        ledger = bc.merge_coverage_ledger(ledger, snap_v44)
        self.assertEqual([h["label"] for h in ledger["history"]], ["v0.43.0", "v0.44.0"])

        # Re-run on same tag v0.44.0 -> must update in place without duplicating.
        snap_v44_rerun = copy.deepcopy(snap_v44)
        snap_v44_rerun["git_sha"] = "3333333"
        snap_v44_rerun["generated_utc"] = "2026-12-14T14:00:00Z"
        ledger = bc.merge_coverage_ledger(ledger, snap_v44_rerun)
        self.assertEqual([h["label"] for h in ledger["history"]], ["v0.43.0", "v0.44.0"])
        self.assertEqual(ledger["history"][1]["git_sha"], "3333333")
        self.assertEqual(ledger["latest"]["git_sha"], "3333333")

        # Untagged commit appends using git_sha as label.
        snap_untagged = copy.deepcopy(snap_v44_rerun)
        snap_untagged["git_sha"] = "4444444"
        snap_untagged["git_tag"] = None
        snap_untagged["generated_utc"] = "2026-12-15T08:00:00Z"
        ledger = bc.merge_coverage_ledger(ledger, snap_untagged)
        self.assertEqual(
            [h["label"] for h in ledger["history"]],
            ["v0.43.0", "v0.44.0", "4444444"],
        )

    def test_monotonic_v1_to_v2_upgrade_preserves_v043_history_verbatim(self) -> None:
        v1_committed = _build_synthetic_v1_ledger()
        self.assertEqual(v1_committed["schema_version"], 1)
        orig_v1_entry = copy.deepcopy(v1_committed["history"][0])

        exports = _build_synthetic_five_profile_exports(REPO_ROOT)
        snap_v44 = bc.aggregate_and_verify_exports(
            exports,
            repo_root=REPO_ROOT,
            metadata={
                "generated_utc": "2026-12-15T12:00:00Z",
                "git_sha": "abc4444",
                "git_tag": "v0.44.0",
                "toolchain": "rustc 1.100.1 (LLVM 23.1.5)",
            },
        )
        upgraded = bc.merge_coverage_ledger(v1_committed, snap_v44)
        self.assertEqual(upgraded["schema_version"], 2)
        self.assertEqual(len(upgraded["history"]), 2)
        # Historical 3-backend entry preserved verbatim!
        self.assertEqual(upgraded["history"][0], orig_v1_entry)
        # New 4-backend entry includes mcp + drivers + backends_* maps.
        new_h = upgraded["history"][1]
        self.assertEqual(new_h["label"], "v0.44.0")
        self.assertEqual(new_h["drivers"], ["in-process", "cli", "gui", "mcp"])
        self.assertIn("mcp_lines_pct", new_h["core_18"])
        self.assertIn("backends_lines_pct", new_h["core_18"])
        self.assertEqual(bc.validate_coverage_ledger(upgraded), [])


class TestBddReportParsingMarkdownAndCli(unittest.TestCase):
    def test_parse_bdd_report_terminal_output_including_mcp(self) -> None:
        sample_stdout = """
===============================================================================================================
  ChipCutter BDD Multi-Driver Behavior Report — PASS
===============================================================================================================
  Driver       Total Applicable  Supported  Passed  Failed  Ignored  Disabled  Not Yet Supported  Not Applicable
  cli            240        208        208     208       0        0         0                  0              32
  mcp            240        208        208     208       0        0         0                  0              32
---------------------------------------------------------------------------------------------------------------
  Seed / Iterations: CHIP_BDD_SEED=42 (x1), total elapsed 1.23s
===============================================================================================================
"""
        cli_stats = bc.parse_bdd_report_output(sample_stdout, "cli")
        mcp_stats = bc.parse_bdd_report_output(sample_stdout, "mcp")
        self.assertEqual(cli_stats.passed, 208)
        self.assertEqual(mcp_stats.driver, "mcp")
        self.assertEqual(mcp_stats.passed, 208)
        self.assertEqual(mcp_stats.not_applicable, 32)

        all_stats = {
            "in-process": bc.DriverRunStats("in-process", 240, 240, 240, 240, 0, 0, 0, 0, 0),
            "cli": cli_stats,
            "gui": bc.DriverRunStats("gui", 240, 239, 239, 239, 0, 0, 0, 0, 1),
            "mcp": mcp_stats,
        }
        self.assertEqual(
            bc.build_bdd_scenarios_metadata(all_stats),
            {
                "active": 240,
                "in_process": "240/240",
                "cli": "208/208",
                "gui": "239/239",
                "mcp": "208/208",
                "total_executions": 895,
            },
        )

    def test_cli_offline_replay_4_backend_markdown_and_check_invariants_end_to_end(self) -> None:
        exports = _build_synthetic_five_profile_exports(REPO_ROOT)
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
                        "active": 292,
                        "in_process": "292/292",
                        "cli": "260/260",
                        "gui": "291/291",
                        "mcp": "260/260",
                        "total_executions": 1103,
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
                        "v0.44.0",
                    ]
                )
            self.assertEqual(rc, 0, msg=buf_err.getvalue())
            self.assertTrue(ledger_path.is_file())
            self.assertTrue(json_out_path.is_file())
            self.assertTrue(md_out_path.is_file())
            self.assertIn("Core (18):", buf_out.getvalue())
            self.assertIn("MCP ", buf_out.getvalue())
            self.assertIn("weighted_inclusion_exclusion=true", buf_out.getvalue())

            md_text = md_out_path.read_text(encoding="utf-8")
            self.assertIn("Core Production (18 crates)", md_text)
            self.assertIn("All Workspace Libraries (20 crates)", md_text)
            self.assertIn("Unique vs. Shared Backend Overlap Proof", md_text)
            self.assertIn("Only MCP", md_text)
            self.assertIn("Shared (All 4)", md_text)
            self.assertIn("MCP (L / B)", md_text)
            self.assertIn("Unique Lines (IP / CLI / GUI / MCP)", md_text)
            self.assertIn("`chip-cam`", md_text)
            self.assertIn("`chip-mcp`", md_text)
            self.assertIn("`chip-demos`", md_text)
            self.assertIn("`crates/chip-cli/src/main.rs`", md_text)
            self.assertIn("`crates/chip-cli/src/docgen/mod.rs`", md_text)
            self.assertIn("`crates/chip-cli/src/docgen/render_html.rs`", md_text)
            self.assertIn("`crates/chip-cli/src/docgen/render_md.rs`", md_text)
            self.assertIn("`crates/chip-gui/src/app/self_test.rs`", md_text)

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
                self.assertIn("schema v2", chk_out.getvalue())

            # Corrupt ledger by double-counting combined lines -> `--check-ledger` must exit 1!
            corrupted = json.loads(ledger_path.read_text(encoding="utf-8"))
            corrupted["latest"]["scopes"]["core_18"]["lines"]["combined"]["covered"] = 22
            ledger_path.write_text(json.dumps(corrupted), encoding="utf-8")

            bad_out = io.StringIO()
            bad_err = io.StringIO()
            with redirect_stdout(bad_out), redirect_stderr(bad_err):
                rc_bad = bc.main(["--check-ledger", str(ledger_path)])
            self.assertEqual(rc_bad, 1)
            self.assertIn("FAIL:", bad_err.getvalue())

    def test_cli_offline_replay_3_backend_auto_detection(self) -> None:
        exports = _build_synthetic_four_profile_exports(REPO_ROOT)
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            exports_dir = tmp / "exports3"
            exports_dir.mkdir()
            for prof, payload in exports.items():
                (exports_dir / f"{prof}.json").write_text(json.dumps(payload), encoding="utf-8")
            out_path = tmp / "ledger3.json"
            buf_out, buf_err = io.StringIO(), io.StringIO()
            with redirect_stdout(buf_out), redirect_stderr(buf_err):
                rc = bc.main(
                    [
                        "--repo",
                        str(REPO_ROOT),
                        "--from-exports-dir",
                        str(exports_dir),
                        "--json-out",
                        str(out_path),
                    ]
                )
            self.assertEqual(rc, 0, msg=buf_err.getvalue())
            loaded = json.loads(out_path.read_text(encoding="utf-8"))
            self.assertEqual(loaded["schema_version"], 2)
            self.assertEqual(loaded["latest"]["drivers_executed"], ["in-process", "cli", "gui"])
            self.assertEqual(bc.validate_coverage_ledger(loaded), [])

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

    def test_parse_bdd_report_json_and_telemetry_line(self) -> None:
        payload = {
            "schema_version": 1,
            "ok": True,
            "base_seed": 12345,
            "seed_offset": 0,
            "seed_iterations": 1,
            "jobs": 1,
            "cache_mode": "prefix-partitioned",
            "elapsed_secs": 142.35,
            "total_unsupported": 0,
            "total_ignored": 0,
            "drivers": [
                {
                    "driver": "cli",
                    "ok": True,
                    "total": 1368,
                    "applicable": 853,
                    "supported": 853,
                    "passed": 853,
                    "failed": 0,
                    "ignored": 0,
                    "ignored_known_fail": 0,
                    "ignored_now_passing": 0,
                    "disabled": 0,
                    "unsupported": 0,
                    "not_applicable": 515,
                    "base_seed": 12345,
                    "seed_offset": 0,
                    "seed_iterations": 1,
                    "jobs": 1,
                    "cache_mode": "prefix-partitioned",
                    "elapsed_secs": 142.35,
                    "prefix_cache_stats": {
                        "scenarios_total": 853,
                        "scenarios_with_hit": 392,
                        "scenarios_full_given_hit": 310,
                        "scenario_hit_rate_pct": 45.96,
                        "given_steps_total": 3100,
                        "given_steps_reused": 1265,
                        "given_steps_executed": 1835,
                        "given_step_reuse_pct": 40.81,
                        "snapshots_stored": 250,
                        "snapshots_bypassed_ineligible": 4,
                    },
                }
            ],
        }
        stats = bc.parse_bdd_report_json(payload, "cli")
        self.assertEqual(stats.driver, "cli")
        self.assertEqual(stats.passed, 853)
        self.assertEqual(stats.applicable, 853)
        self.assertEqual(stats.jobs, 1)
        self.assertEqual(stats.cache_mode, "prefix-partitioned")
        self.assertEqual(stats.elapsed_secs, 142.35)
        self.assertEqual(stats.seed_offset, 0)
        self.assertEqual(stats.seed_iterations, 1)
        self.assertIsNotNone(stats.prefix_cache_stats)

        line = bc.format_driver_telemetry_line(stats)
        self.assertIn("cli: 853/853 PASS", line)
        self.assertIn("142.35s", line)
        self.assertIn("jobs=1/prefix-partitioned", line)
        self.assertIn("46.0%", line)

        with self.assertRaisesRegex(ValueError, "missing driver entry"):
            bc.parse_bdd_report_json(payload, "gui")

        bad_schema = dict(payload, schema_version=99)
        with self.assertRaisesRegex(ValueError, "schema_version"):
            bc.parse_bdd_report_json(bad_schema, "cli")

    def test_run_bdd_driver_passes_jobs_1_seed_0_and_parses_report_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            raw_dir = tmp / "raw" / "mcp"
            report_json = tmp / "reports" / "mcp.json"
            fake_bin = tmp / "bdd-report"
            fake_bin.write_text("", encoding="utf-8")

            captured_cmds: list[list[str]] = []
            captured_envs: list[dict[str, str]] = []

            def fake_run(cmd: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
                captured_cmds.append(list(cmd))
                captured_envs.append(dict(kwargs.get("env") or {}))
                (raw_dir / "prof-1-0.profraw").write_bytes(b"profraw")
                report_json.write_text(
                    json.dumps(
                        {
                            "schema_version": 1,
                            "ok": True,
                            "base_seed": 77,
                            "seed_offset": 0,
                            "seed_iterations": 1,
                            "jobs": 1,
                            "cache_mode": "prefix-partitioned",
                            "elapsed_secs": 88.5,
                            "total_unsupported": 0,
                            "total_ignored": 0,
                            "drivers": [
                                {
                                    "driver": "mcp",
                                    "ok": True,
                                    "total": 1368,
                                    "applicable": 770,
                                    "supported": 770,
                                    "passed": 770,
                                    "failed": 0,
                                    "ignored": 0,
                                    "ignored_known_fail": 0,
                                    "ignored_now_passing": 0,
                                    "disabled": 0,
                                    "unsupported": 0,
                                    "not_applicable": 598,
                                    "base_seed": 77,
                                    "seed_offset": 0,
                                    "seed_iterations": 1,
                                    "jobs": 1,
                                    "cache_mode": "prefix-partitioned",
                                    "elapsed_secs": 88.5,
                                    "prefix_cache_stats": {
                                        "scenarios_total": 770,
                                        "scenarios_with_hit": 360,
                                        "scenarios_full_given_hit": 300,
                                        "scenario_hit_rate_pct": 46.75,
                                        "given_steps_total": 2500,
                                        "given_steps_reused": 1020,
                                        "given_steps_executed": 1480,
                                        "given_step_reuse_pct": 40.8,
                                        "snapshots_stored": 240,
                                        "snapshots_bypassed_ineligible": 2,
                                    },
                                }
                            ],
                        }
                    ),
                    encoding="utf-8",
                )
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            buf_err = io.StringIO()
            with (
                mock.patch.object(bc.subprocess, "run", side_effect=fake_run),
                redirect_stderr(buf_err),
            ):
                stats, profraws = bc.run_bdd_driver(
                    fake_bin,
                    "mcp",
                    raw_dir,
                    REPO_ROOT,
                    cov_jobs=1,
                    seed=77,
                    report_json_path=report_json,
                )

            self.assertEqual(len(captured_cmds), 1)
            cmd = captured_cmds[0]
            self.assertIn("--driver", cmd)
            self.assertEqual(cmd[cmd.index("--driver") + 1], "mcp")
            self.assertIn("--jobs", cmd)
            self.assertEqual(cmd[cmd.index("--jobs") + 1], "1")
            self.assertIn("--seeds", cmd)
            self.assertEqual(cmd[cmd.index("--seeds") + 1], "1")
            self.assertIn("--seed-offset", cmd)
            self.assertEqual(cmd[cmd.index("--seed-offset") + 1], "0")
            self.assertIn("--seed", cmd)
            self.assertEqual(cmd[cmd.index("--seed") + 1], "77")
            self.assertIn("--fail-on-unsupported", cmd)
            self.assertIn("--fail-on-ignored", cmd)
            self.assertIn("--report-json", cmd)
            self.assertEqual(captured_envs[0]["RAYON_NUM_THREADS"], "1")
            self.assertEqual(stats.passed, 770)
            self.assertEqual(stats.jobs, 1)
            self.assertEqual(len(profraws), 1)

    def test_run_extra_fuzz_seeds_starts_at_seed_offset_1_zero_duplicate_seed_0(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            report_path = Path(tmpdir) / "extra.json"
            captured_cmds: list[list[str]] = []

            def fake_run(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                captured_cmds.append(list(cmd))
                report_path.write_text(
                    json.dumps({"schema_version": 1, "ok": True, "seed_offset": 1, "seed_iterations": 2, "drivers": []}),
                    encoding="utf-8",
                )
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            buf_err = io.StringIO()
            with (
                mock.patch.object(bc.subprocess, "run", side_effect=fake_run),
                redirect_stderr(buf_err),
            ):
                res = bc.run_extra_fuzz_seeds(
                    REPO_ROOT,
                    bc.CANONICAL_DRIVERS,
                    extra_seeds=2,
                    seed=999,
                    report_json_path=report_path,
                )

            self.assertEqual(len(captured_cmds), 1)
            cmd = captured_cmds[0]
            self.assertIn("--release", cmd)
            self.assertEqual(cmd[cmd.index("--driver") + 1], "all")
            self.assertEqual(cmd[cmd.index("--seed-offset") + 1], "1")
            self.assertEqual(cmd[cmd.index("--seeds") + 1], "2")
            self.assertEqual(cmd[cmd.index("--seed") + 1], "999")
            self.assertIn("--fail-on-unsupported", cmd)
            self.assertIn("--fail-on-ignored", cmd)
            self.assertNotIn("--jobs", cmd)  # uses bdd-report's default 4t/prefix-partitioned
            self.assertIsNotNone(res)
            self.assertEqual(res["seed_offset"], 1)
            self.assertEqual(res["seed_iterations"], 2)

        buf_err = io.StringIO()
        with redirect_stderr(buf_err):
            rc_conflict = bc.main(["--extra-seeds", "2", "--total-seeds", "3"])
        self.assertEqual(rc_conflict, 2)


if __name__ == "__main__":
    unittest.main()
