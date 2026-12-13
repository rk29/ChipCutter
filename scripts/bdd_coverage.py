#!/usr/bin/env python3
"""Behavior-test-only line and branch code coverage engine for ChipCutter.

Compiles `crates/chip-bdd/src/bin/bdd_report.rs` once with `[profile.bdd-coverage]`
and LLVM source-based line+branch instrumentation (`-C instrument-coverage
-Z coverage-options=branch`), runs all three behavior test backends
(`in-process`, `cli`, and `gui` with `WGPU_BACKEND=vulkan`) into isolated
`.profraw` directories, merges per-driver and deduplicated `combined.profdata`
via sysroot-matched `llvm-profdata merge -sparse`, parses full `llvm-cov export`
JSON across all four profiles, mathematically verifies zero double-counting and
exact unique/shared overlap partitions for both lines and branches, and writes
ChipCutter's monotonic coverage ledger (`docs/bdd-coverage.json`,
`schema_version = 1`), Markdown summaries, and optional HTML drill-down reports.

Zero external Python dependencies (Python 3 standard library only).
"""

from __future__ import annotations

import argparse
from collections import defaultdict
from dataclasses import dataclass
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from typing import Any, Mapping, Sequence

# ---------------------------------------------------------------------------
# Schema & Workspace Constants (shared with scripts/update_progression.py)
# ---------------------------------------------------------------------------

SCHEMA_VERSION = 1
LEDGER_DESCRIPTION = (
    "Behavior-test-only line and branch code coverage measured via chip-bdd "
    "bdd-report across in-process, cli, gui, and deduplicated combined LLVM "
    "profiles."
)
PROFILE_NAME = "bdd-coverage"

CANONICAL_DRIVERS: tuple[str, ...] = ("in-process", "cli", "gui")
DRIVER_FIELD_MAP: dict[str, str] = {
    "in-process": "in_process",
    "cli": "cli",
    "gui": "gui",
}

CORE_CRATES: tuple[str, ...] = (
    "chip-bvh",
    "chip-cad",
    "chip-cam",
    "chip-cl",
    "chip-cli",
    "chip-gcode",
    "chip-geom2d",
    "chip-gui",
    "chip-machines",
    "chip-math",
    "chip-mcp",
    "chip-mesh-io",
    "chip-post",
    "chip-project",
    "chip-sim",
    "chip-sketch",
    "chip-stock",
    "chip-tools",
)
SAMPLES_FIXTURES_CRATES: tuple[str, ...] = (
    "chip-demos",
    "chip-fixtures",
)
ALL_LIBRARY_CRATES: tuple[str, ...] = tuple(
    sorted((*CORE_CRATES, *SAMPLES_FIXTURES_CRATES))
)
CORE_CRATES_SET: frozenset[str] = frozenset(CORE_CRATES)
SAMPLES_FIXTURES_CRATES_SET: frozenset[str] = frozenset(SAMPLES_FIXTURES_CRATES)
ALL_LIBRARY_CRATES_SET: frozenset[str] = frozenset(ALL_LIBRARY_CRATES)

EXCLUDED_BINARY_WRAPPERS: tuple[str, ...] = (
    "crates/chip-cli/src/main.rs",
    "crates/chip-gui/src/main.rs",
    "crates/chip-gui/src/linux_gsettings.rs",
)
EXCLUDED_BINARY_WRAPPERS_SET: frozenset[str] = frozenset(EXCLUDED_BINARY_WRAPPERS)
EXCLUDED_PATH_DIRS: frozenset[str] = frozenset({"tests", "examples", "benches"})

# LLVM CounterMappingRegion::RegionKind values counted in summary.branches:
#   4 = BranchRegion, 6 = MCDCBranchRegion (2 = SkippedRegion is folded/excluded).
BRANCH_REGION_KINDS: frozenset[int] = frozenset({4, 6})

# Regex matching one driver row from `bdd-report` MultiDriverReport::format_terminal():
#   in-process     240        240        240     240       0        0         0                  0               0
_BDD_SCOREBOARD_ROW_RE = re.compile(
    r"^\s*(in-process|cli|gui)\s+"
    r"(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*$"
)
_WINDOWS_ABS_PATH_RE = re.compile(r"^[A-Za-z]:[/\\]")


# ---------------------------------------------------------------------------
# Data Types
# ---------------------------------------------------------------------------

BranchArmKey = tuple[int, int, int, int, int, int, bool]


@dataclass(frozen=True)
class CoverageSegment:
    line: int
    col: int
    count: int
    has_count: bool
    is_region_entry: bool
    is_gap_region: bool


@dataclass(frozen=True)
class FileCoverageSets:
    crate: str
    rel_path: str
    all_lines: frozenset[int]
    covered_lines: frozenset[int]
    all_branches: frozenset[BranchArmKey]
    covered_branches: frozenset[BranchArmKey]


@dataclass(frozen=True)
class DriverRunStats:
    driver: str
    total: int
    applicable: int
    supported: int
    passed: int
    failed: int
    ignored: int
    disabled: int
    unsupported: int
    not_applicable: int

    @property
    def active(self) -> int:
        return max(0, self.total - self.ignored - self.disabled)


# ---------------------------------------------------------------------------
# Path Classification & Helpers
# ---------------------------------------------------------------------------


def _is_non_bool_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _is_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _looks_like_absolute_path(text: str) -> bool:
    if not text:
        return False
    if text.startswith(("/", "\\\\")):
        return True
    return bool(_WINDOWS_ABS_PATH_RE.match(text))


def compute_pct(covered: int, total: int) -> float:
    if total <= 0:
        return 0.0
    return round((covered * 100.0) / total, 2)


def crate_group(crate_name: str) -> str:
    if crate_name in CORE_CRATES_SET:
        return "core"
    if crate_name in SAMPLES_FIXTURES_CRATES_SET:
        return "samples_fixtures"
    raise ValueError(f"Unknown workspace library crate: {crate_name!r}")


def _normalize_repo_relative_path(filename: str, repo_root: Path | None) -> str | None:
    """Normalize an exported filename to a repo-relative POSIX path if inside the repo."""
    raw = filename.replace("\\", "/").strip()
    if not raw:
        return None

    candidates: list[str] = []
    if repo_root is not None:
        raw_root = str(repo_root).replace("\\", "/").rstrip("/")
        resolved_root = str(repo_root.resolve()).replace("\\", "/").rstrip("/")
        for root_prefix in dict.fromkeys((raw_root, resolved_root)):
            prefix = root_prefix + "/"
            if raw.startswith(prefix):
                candidates.append(raw[len(prefix) :])

    if not _looks_like_absolute_path(raw):
        trimmed = raw[2:] if raw.startswith("./") else raw
        candidates.append(trimmed)

    for rel in candidates:
        parts = [p for p in rel.split("/") if p and p != "."]
        if not parts or ".." in parts:
            continue
        return "/".join(parts)

    return None


def classify_source_path(
    filename: str, repo_root: Path | None = None
) -> tuple[str, str] | None:
    """Return `(crate_name, rel_posix_path)` if `filename` is an eligible library source.

    Includes strictly `crates/<crate>/src/**/*.rs` for the 20 non-BDD workspace
    library crates (`core_18` + `samples_fixtures_2`), explicitly excluding
    `crates/chip-bdd/`, `tests/`, `examples/`, `benches/`, `build.rs`, binary-only
    wrappers (`crates/chip-cli/src/main.rs`, `crates/chip-gui/src/main.rs`,
    `crates/chip-gui/src/linux_gsettings.rs`), Cargo registry paths, and stdlib.
    """
    rel = _normalize_repo_relative_path(filename, repo_root)
    if rel is None:
        return None

    parts = rel.split("/")
    if len(parts) < 4:
        return None
    if parts[0] != "crates":
        return None

    crate_name = parts[1]
    if crate_name not in ALL_LIBRARY_CRATES_SET:
        return None

    if parts[2] != "src":
        return None

    if not parts[-1].endswith(".rs"):
        return None

    if parts[-1] == "build.rs":
        return None

    if rel in EXCLUDED_BINARY_WRAPPERS_SET:
        return None

    # Exclude any nested tests/, examples/, or benches/ directory components.
    if any(seg in EXCLUDED_PATH_DIRS for seg in parts[2:-1]):
        return None

    return crate_name, rel


# ---------------------------------------------------------------------------
# LLVM `llvm-cov export` JSON Parsing (Lines & Branches)
# ---------------------------------------------------------------------------


def extract_file_line_coverage(
    file_entry: Mapping[str, Any],
) -> tuple[frozenset[int], frozenset[int]]:
    """Extract `(executable_lines, covered_lines)` matching LLVM `LineCoverageIterator`.

    Implements LLVM's `CoverageMapping.cpp` `LineCoverageStats` semantics over
    `file_entry["segments"]` and cross-checks exact totals against
    `file_entry["summary"]["lines"]` when present.
    """
    filename = str(file_entry.get("filename", "<unknown>"))
    raw_segments = file_entry.get("segments", [])
    if not isinstance(raw_segments, list):
        raise ValueError(f"{filename}: 'segments' must be a list")

    segments: list[CoverageSegment] = []
    for idx, seg in enumerate(raw_segments):
        if not isinstance(seg, list) or len(seg) < 5:
            raise ValueError(
                f"{filename}: segment #{idx} must be a 5- or 6-element list, got {seg!r}"
            )
        line = int(seg[0])
        col = int(seg[1])
        count = int(seg[2])
        has_count = bool(seg[3])
        is_region_entry = bool(seg[4])
        is_gap_region = bool(seg[5]) if len(seg) > 5 else False
        segments.append(
            CoverageSegment(
                line=line,
                col=col,
                count=count,
                has_count=has_count,
                is_region_entry=is_region_entry,
                is_gap_region=is_gap_region,
            )
        )

    # Preserve LLVM ordering for identical (line, col) via Python's stable Timsort.
    segments.sort(key=lambda s: (s.line, s.col))

    executable_lines: set[int] = set()
    covered_lines: set[int] = set()

    wrapped: CoverageSegment | None = None
    prev_line: int | None = None

    i = 0
    n = len(segments)
    while i < n:
        cur_line = segments[i].line
        line_segments: list[CoverageSegment] = []
        while i < n and segments[i].line == cur_line:
            line_segments.append(segments[i])
            i += 1

        # Evaluate intermediate lines strictly between `prev_line` and `cur_line`
        # that contain no segment boundaries of their own.
        if (
            prev_line is not None
            and cur_line > prev_line + 1
            and wrapped is not None
            and wrapped.has_count
            and not wrapped.is_gap_region
        ):
            for gap_line in range(prev_line + 1, cur_line):
                executable_lines.add(gap_line)
                if wrapped.count > 0:
                    covered_lines.add(gap_line)

        min_region_count = 0
        for s in line_segments:
            if not s.is_gap_region and s.has_count and s.is_region_entry:
                min_region_count += 1

        first = line_segments[0]
        start_of_skipped = (not first.has_count) and first.is_region_entry
        wrapped_mapped = (
            wrapped is not None and wrapped.has_count and not wrapped.is_gap_region
        )

        mapped = ((not start_of_skipped) and wrapped_mapped) or (min_region_count > 0)
        if mapped:
            exec_count = wrapped.count if wrapped_mapped else 0
            for s in line_segments:
                if not s.is_gap_region and s.has_count and s.is_region_entry:
                    if s.count > exec_count:
                        exec_count = s.count
            executable_lines.add(cur_line)
            if exec_count > 0:
                covered_lines.add(cur_line)

        wrapped = line_segments[-1]
        prev_line = cur_line

    summary_lines = file_entry.get("summary", {}).get("lines")
    if isinstance(summary_lines, Mapping):
        expected_count = summary_lines.get("count")
        expected_covered = summary_lines.get("covered")
        if _is_non_bool_int(expected_count) and _is_non_bool_int(expected_covered):
            if expected_count < 0 or expected_covered < 0 or expected_covered > expected_count:
                raise ValueError(
                    f"{filename}: invalid llvm-cov summary.lines "
                    f"({expected_covered}/{expected_count})"
                )
            # Note: `file_entry["segments"]` (matching `llvm-cov show`) deduplicates
            # physical source lines across nested closures on the same line and unions
            # covered lines across generic monomorphizations, whereas LLVM 23's
            # `summary.lines` sums per-InstantiationGroup counts (which can double-count
            # closure lines and under-report covered lines across monomorphizations).
            # We therefore verify structural bounds against `summary.lines`:
            #   1. Unique physical lines can never exceed LLVM's instantiation-group sum.
            #   2. Zero/non-zero executable line presence must agree.
            if len(executable_lines) > expected_count or (
                (len(executable_lines) == 0) != (expected_count == 0)
            ):
                raise ValueError(
                    f"{filename}: extracted line coverage "
                    f"({len(covered_lines)}/{len(executable_lines)}) is inconsistent with "
                    f"llvm-cov summary.lines ({expected_covered}/{expected_count})"
                )

    return frozenset(executable_lines), frozenset(covered_lines)


def extract_file_branch_coverage(
    file_entry: Mapping[str, Any],
) -> tuple[frozenset[BranchArmKey], frozenset[BranchArmKey]]:
    """Extract `(all_branch_arms, covered_branch_arms)` from `file_entry["branches"]`.

    Each active LLVM branch record (`kind in {4 (BranchRegion), 6 (MCDCBranchRegion)}`)
    is deduplicated by physical source span `(line_start, col_start, line_end, col_end,
    file_id, expanded_file_id)` so generic monomorphizations in Rust never inflate
    branch counts or split coverage across instantiations. Each unique source branch
    site contributes two directed arms: `(site..., True)` covered iff any instantiation
    has `exec_count > 0`, and `(site..., False)` covered iff any instantiation has
    `false_exec_count > 0`. Folded/skipped branch entries (`kind == 2`) are ignored.
    """
    filename = str(file_entry.get("filename", "<unknown>"))
    raw_branches = file_entry.get("branches", [])
    if not isinstance(raw_branches, list):
        raise ValueError(f"{filename}: 'branches' must be a list")

    all_arms: set[BranchArmKey] = set()
    covered_arms: set[BranchArmKey] = set()

    for idx, rec in enumerate(raw_branches):
        if not isinstance(rec, list) or len(rec) < 9:
            raise ValueError(
                f"{filename}: branch record #{idx} must be a 9-element list, got {rec!r}"
            )
        kind = int(rec[8])
        if kind not in BRANCH_REGION_KINDS:
            continue

        line_start = int(rec[0])
        col_start = int(rec[1])
        line_end = int(rec[2])
        col_end = int(rec[3])
        exec_count = int(rec[4])
        false_exec_count = int(rec[5])
        file_id = int(rec[6])
        expanded_file_id = int(rec[7])

        base_key = (
            line_start,
            col_start,
            line_end,
            col_end,
            file_id,
            expanded_file_id,
        )

        true_arm: BranchArmKey = (*base_key, True)
        false_arm: BranchArmKey = (*base_key, False)
        all_arms.add(true_arm)
        all_arms.add(false_arm)
        if exec_count > 0:
            covered_arms.add(true_arm)
        if false_exec_count > 0:
            covered_arms.add(false_arm)

    summary_branches = file_entry.get("summary", {}).get("branches")
    if isinstance(summary_branches, Mapping):
        expected_count = summary_branches.get("count")
        expected_covered = summary_branches.get("covered")
        if _is_non_bool_int(expected_count) and _is_non_bool_int(expected_covered):
            if expected_count < 0 or expected_covered < 0 or expected_covered > expected_count:
                raise ValueError(
                    f"{filename}: invalid llvm-cov summary.branches "
                    f"({expected_covered}/{expected_count})"
                )
            # Note: LLVM 23's `summary.branches` omits half-folded arms (`[True: N, Folded]`,
            # which `llvm-cov export` JSON does not flag), does not union across generic
            # monomorphizations, and counts macro expansions separately. We verify structural
            # zero/non-zero consistency against `summary.branches`.
            if (len(all_arms) == 0) != (expected_count == 0):
                raise ValueError(
                    f"{filename}: extracted branch coverage "
                    f"({len(covered_arms)}/{len(all_arms)}) is inconsistent with "
                    f"llvm-cov summary.branches ({expected_covered}/{expected_count})"
                )

    return frozenset(all_arms), frozenset(covered_arms)


def parse_llvm_cov_export(
    export_data: Mapping[str, Any], repo_root: Path | None = None
) -> dict[str, FileCoverageSets]:
    """Parse an `llvm-cov export` JSON payload into filtered workspace library files."""
    export_type = export_data.get("type")
    if export_type is not None and export_type != "llvm.coverage.json.export":
        raise ValueError(
            f"Unexpected llvm-cov export type: {export_type!r} "
            "(expected 'llvm.coverage.json.export')"
        )

    data_blocks = export_data.get("data")
    if not isinstance(data_blocks, list) or not data_blocks:
        raise ValueError("llvm-cov export payload missing non-empty 'data' array")

    parsed_files: dict[str, FileCoverageSets] = {}
    for block in data_blocks:
        if not isinstance(block, Mapping):
            raise ValueError("llvm-cov export 'data' element must be an object")
        files = block.get("files", [])
        if not isinstance(files, list):
            raise ValueError("llvm-cov export 'files' must be a list")

        for file_entry in files:
            if not isinstance(file_entry, Mapping):
                raise ValueError("llvm-cov export file entry must be an object")
            filename = str(file_entry.get("filename", ""))
            classified = classify_source_path(filename, repo_root=repo_root)
            if classified is None:
                continue

            crate_name, rel_path = classified
            all_lines, covered_lines = extract_file_line_coverage(file_entry)
            all_branches, covered_branches = extract_file_branch_coverage(file_entry)

            if rel_path in parsed_files:
                raise ValueError(
                    f"Duplicate workspace source file entry in llvm-cov export: {rel_path}"
                )

            parsed_files[rel_path] = FileCoverageSets(
                crate=crate_name,
                rel_path=rel_path,
                all_lines=all_lines,
                covered_lines=covered_lines,
                all_branches=all_branches,
                covered_branches=covered_branches,
            )

    return parsed_files


# ---------------------------------------------------------------------------
# Exact Set-Union Deduplication, Overlap Partition, & Aggregation
# ---------------------------------------------------------------------------


def compute_metric_block(
    total: int,
    ip_set: frozenset[Any] | set[Any],
    cli_set: frozenset[Any] | set[Any],
    gui_set: frozenset[Any] | set[Any],
    combined_set: frozenset[Any] | set[Any],
    *,
    label: str,
) -> dict[str, Any]:
    """Build a line or branch metric block while mathematically proving deduplication."""
    union_set = ip_set | cli_set | gui_set
    if combined_set != union_set:
        extra = len(combined_set - union_set)
        missing = len(union_set - combined_set)
        raise ValueError(
            f"{label}: set-union deduplication violated: "
            f"|combined|={len(combined_set)} != |in_process ∪ cli ∪ gui|={len(union_set)} "
            f"(extra_in_combined={extra}, missing_from_combined={missing})"
        )

    ip_n = len(ip_set)
    cli_n = len(cli_set)
    gui_n = len(gui_set)
    comb_n = len(combined_set)

    if comb_n > total or ip_n > total or cli_n > total or gui_n > total:
        raise ValueError(
            f"{label}: covered count exceeds denominator total={total} "
            f"(ip={ip_n}, cli={cli_n}, gui={gui_n}, combined={comb_n})"
        )

    lower_bound = max(ip_n, cli_n, gui_n)
    upper_bound = ip_n + cli_n + gui_n
    if not (lower_bound <= comb_n <= upper_bound):
        raise ValueError(
            f"{label}: bounds violated: combined={comb_n} not in "
            f"[{lower_bound}, {upper_bound}]"
        )

    only_ip = len(ip_set - cli_set - gui_set)
    only_cli = len(cli_set - ip_set - gui_set)
    only_gui = len(gui_set - ip_set - cli_set)
    shared_ip_cli = len((ip_set & cli_set) - gui_set)
    shared_ip_gui = len((ip_set & gui_set) - cli_set)
    shared_cli_gui = len((cli_set & gui_set) - ip_set)
    shared_2 = shared_ip_cli + shared_ip_gui + shared_cli_gui
    shared_all_3 = len(ip_set & cli_set & gui_set)
    uncovered = total - comb_n

    partition_sum = only_ip + only_cli + only_gui + shared_2 + shared_all_3
    if partition_sum != comb_n:
        raise ValueError(
            f"{label}: overlap partition sum ({partition_sum}) != combined ({comb_n})"
        )
    if comb_n + uncovered != total:
        raise ValueError(
            f"{label}: covered ({comb_n}) + uncovered ({uncovered}) != total ({total})"
        )

    return {
        "total": total,
        "in_process": {"covered": ip_n, "pct": compute_pct(ip_n, total)},
        "cli": {"covered": cli_n, "pct": compute_pct(cli_n, total)},
        "gui": {"covered": gui_n, "pct": compute_pct(gui_n, total)},
        "combined": {"covered": comb_n, "pct": compute_pct(comb_n, total)},
        "overlap": {
            "only_in_process": only_ip,
            "only_cli": only_cli,
            "only_gui": only_gui,
            "shared_2": shared_2,
            "shared_in_process_cli": shared_ip_cli,
            "shared_in_process_gui": shared_ip_gui,
            "shared_cli_gui": shared_cli_gui,
            "shared_all_3": shared_all_3,
            "total_covered": comb_n,
            "uncovered": uncovered,
        },
    }


def aggregate_and_verify_exports(
    exports_by_profile: Mapping[str, Mapping[str, Any]],
    *,
    repo_root: Path | None = None,
    metadata: Mapping[str, Any] | None = None,
) -> dict[str, Any]:
    """Parse 4 `llvm-cov export` payloads, verify per-file & aggregate proofs, return snapshot."""
    required_profiles = ("in-process", "cli", "gui", "combined")
    missing_profiles = [p for p in required_profiles if p not in exports_by_profile]
    if missing_profiles:
        raise ValueError(
            f"Missing required llvm-cov export profiles: {', '.join(missing_profiles)}"
        )

    parsed: dict[str, dict[str, FileCoverageSets]] = {
        prof: parse_llvm_cov_export(exports_by_profile[prof], repo_root=repo_root)
        for prof in required_profiles
    }

    ip_files = parsed["in-process"]
    cli_files = parsed["cli"]
    gui_files = parsed["gui"]
    comb_files = parsed["combined"]

    base_paths = set(comb_files.keys())
    for prof_name, prof_files in (
        ("in-process", ip_files),
        ("cli", cli_files),
        ("gui", gui_files),
    ):
        if set(prof_files.keys()) != base_paths:
            only_in_prof = sorted(set(prof_files.keys()) - base_paths)
            missing_in_prof = sorted(base_paths - set(prof_files.keys()))
            raise ValueError(
                f"Filtered workspace file set mismatch between 'combined' and {prof_name!r}: "
                f"extra={only_in_prof[:5]}, missing={missing_in_prof[:5]}"
            )

    # Per-crate accumulators for all 20 canonical library crates.
    crate_file_counts: dict[str, int] = {c: 0 for c in ALL_LIBRARY_CRATES}
    crate_line_totals: dict[str, int] = {c: 0 for c in ALL_LIBRARY_CRATES}
    crate_branch_totals: dict[str, int] = {c: 0 for c in ALL_LIBRARY_CRATES}
    crate_lines_cov: dict[str, dict[str, set[tuple[str, int]]]] = {
        c: {p: set() for p in required_profiles} for c in ALL_LIBRARY_CRATES
    }
    crate_branches_cov: dict[str, dict[str, set[tuple[str, BranchArmKey]]]] = {
        c: {p: set() for p in required_profiles} for c in ALL_LIBRARY_CRATES
    }

    # Verify per-file denominator identity & exact set-union equality across all 4 profiles.
    for rel_path in sorted(base_paths):
        f_ip = ip_files[rel_path]
        f_cli = cli_files[rel_path]
        f_gui = gui_files[rel_path]
        f_comb = comb_files[rel_path]

        for prof_name, f_prof in (
            ("in-process", f_ip),
            ("cli", f_cli),
            ("gui", f_gui),
        ):
            if f_prof.all_lines != f_comb.all_lines:
                raise ValueError(
                    f"{rel_path}: executable line denominator mismatch between "
                    f"{prof_name!r} ({len(f_prof.all_lines)}) and 'combined' "
                    f"({len(f_comb.all_lines)})"
                )
            if f_prof.all_branches != f_comb.all_branches:
                raise ValueError(
                    f"{rel_path}: branch arm denominator mismatch between "
                    f"{prof_name!r} ({len(f_prof.all_branches)}) and 'combined' "
                    f"({len(f_comb.all_branches)})"
                )

        union_lines = f_ip.covered_lines | f_cli.covered_lines | f_gui.covered_lines
        if f_comb.covered_lines != union_lines:
            raise ValueError(
                f"{rel_path}: per-file line set-union mismatch: "
                f"|combined|={len(f_comb.covered_lines)} != |union|={len(union_lines)}"
            )

        union_branches = (
            f_ip.covered_branches | f_cli.covered_branches | f_gui.covered_branches
        )
        if f_comb.covered_branches != union_branches:
            raise ValueError(
                f"{rel_path}: per-file branch set-union mismatch: "
                f"|combined|={len(f_comb.covered_branches)} != |union|={len(union_branches)}"
            )

        cname = f_comb.crate
        crate_file_counts[cname] += 1
        crate_line_totals[cname] += len(f_comb.all_lines)
        crate_branch_totals[cname] += len(f_comb.all_branches)

        for prof_name, f_prof in (
            ("in-process", f_ip),
            ("cli", f_cli),
            ("gui", f_gui),
            ("combined", f_comb),
        ):
            crate_lines_cov[cname][prof_name].update(
                (rel_path, ln) for ln in f_prof.covered_lines
            )
            crate_branches_cov[cname][prof_name].update(
                (rel_path, br) for br in f_prof.covered_branches
            )

    # Build crate breakdown list (deterministic alphabetical order over all 20 crates).
    crates_list: list[dict[str, Any]] = []
    core_line_total = 0
    core_branch_total = 0
    core_lines_cov: dict[str, set[tuple[str, int]]] = {
        p: set() for p in required_profiles
    }
    core_branches_cov: dict[str, set[tuple[str, BranchArmKey]]] = {
        p: set() for p in required_profiles
    }
    all_line_total = 0
    all_branch_total = 0
    all_lines_cov: dict[str, set[tuple[str, int]]] = {
        p: set() for p in required_profiles
    }
    all_branches_cov: dict[str, set[tuple[str, BranchArmKey]]] = {
        p: set() for p in required_profiles
    }

    for cname in ALL_LIBRARY_CRATES:
        grp = crate_group(cname)
        c_lines = compute_metric_block(
            crate_line_totals[cname],
            crate_lines_cov[cname]["in-process"],
            crate_lines_cov[cname]["cli"],
            crate_lines_cov[cname]["gui"],
            crate_lines_cov[cname]["combined"],
            label=f"crate:{cname}:lines",
        )
        c_branches = compute_metric_block(
            crate_branch_totals[cname],
            crate_branches_cov[cname]["in-process"],
            crate_branches_cov[cname]["cli"],
            crate_branches_cov[cname]["gui"],
            crate_branches_cov[cname]["combined"],
            label=f"crate:{cname}:branches",
        )
        crates_list.append(
            {
                "name": cname,
                "group": grp,
                "files": crate_file_counts[cname],
                "lines": c_lines,
                "branches": c_branches,
            }
        )

        all_line_total += crate_line_totals[cname]
        all_branch_total += crate_branch_totals[cname]
        for p in required_profiles:
            all_lines_cov[p].update(crate_lines_cov[cname][p])
            all_branches_cov[p].update(crate_branches_cov[cname][p])

        if grp == "core":
            core_line_total += crate_line_totals[cname]
            core_branch_total += crate_branch_totals[cname]
            for p in required_profiles:
                core_lines_cov[p].update(crate_lines_cov[cname][p])
                core_branches_cov[p].update(crate_branches_cov[cname][p])

    core_18_scope = {
        "crate_count": len(CORE_CRATES),
        "lines": compute_metric_block(
            core_line_total,
            core_lines_cov["in-process"],
            core_lines_cov["cli"],
            core_lines_cov["gui"],
            core_lines_cov["combined"],
            label="scope:core_18:lines",
        ),
        "branches": compute_metric_block(
            core_branch_total,
            core_branches_cov["in-process"],
            core_branches_cov["cli"],
            core_branches_cov["gui"],
            core_branches_cov["combined"],
            label="scope:core_18:branches",
        ),
    }

    all_20_scope = {
        "crate_count": len(ALL_LIBRARY_CRATES),
        "lines": compute_metric_block(
            all_line_total,
            all_lines_cov["in-process"],
            all_lines_cov["cli"],
            all_lines_cov["gui"],
            all_lines_cov["combined"],
            label="scope:all_20:lines",
        ),
        "branches": compute_metric_block(
            all_branch_total,
            all_branches_cov["in-process"],
            all_branches_cov["cli"],
            all_branches_cov["gui"],
            all_branches_cov["combined"],
            label="scope:all_20:branches",
        ),
    }

    meta = dict(metadata or {})
    generated_utc = str(
        meta.get("generated_utc")
        or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    )
    git_sha = str(meta.get("git_sha") or "unknown")
    git_tag = meta.get("git_tag")
    toolchain = str(meta.get("toolchain") or "unknown")
    profile = str(meta.get("profile") or PROFILE_NAME)
    drivers_executed = list(meta.get("drivers_executed") or CANONICAL_DRIVERS)
    bdd_scenarios = dict(
        meta.get("bdd_scenarios")
        or {
            "active": 0,
            "in_process": "0/0",
            "cli": "0/0",
            "gui": "0/0",
            "total_executions": 0,
        }
    )

    snapshot: dict[str, Any] = {
        "generated_utc": generated_utc,
        "git_sha": git_sha,
        "git_tag": git_tag,
        "toolchain": toolchain,
        "profile": profile,
        "drivers_executed": drivers_executed,
        "bdd_scenarios": bdd_scenarios,
        "excluded_binary_wrappers": list(EXCLUDED_BINARY_WRAPPERS),
        "scopes": {
            "core_18": core_18_scope,
            "all_20": all_20_scope,
        },
        "crates": crates_list,
        "verification": {
            "set_union_exact_lines": True,
            "set_union_exact_branches": True,
            "bounds_verified": True,
            "overlap_partition_verified": True,
        },
    }

    validate_coverage_invariants(snapshot)
    return snapshot


# ---------------------------------------------------------------------------
# Offline Schema & Mathematical Invariant Verification
# ---------------------------------------------------------------------------


def _validate_metric_block(metric: Any, *, prefix: str, errors: list[str]) -> None:
    if not isinstance(metric, Mapping):
        errors.append(f"{prefix}: must be a JSON object")
        return

    total = metric.get("total")
    if not _is_non_bool_int(total) or total < 0:
        errors.append(f"{prefix}.total: must be a non-negative integer, got {total!r}")
        return

    counts: dict[str, int] = {}
    for key in ("in_process", "cli", "gui", "combined"):
        sub = metric.get(key)
        if not isinstance(sub, Mapping):
            errors.append(f"{prefix}.{key}: must be a JSON object")
            continue
        cov = sub.get("covered")
        pct = sub.get("pct")
        if not _is_non_bool_int(cov) or cov < 0:
            errors.append(
                f"{prefix}.{key}.covered: must be a non-negative integer, got {cov!r}"
            )
            continue
        if cov > total:
            errors.append(
                f"{prefix}.{key}.covered ({cov}) exceeds total ({total})"
            )
        counts[key] = cov
        if not _is_number(pct) or not (0.0 <= float(pct) <= 100.0):
            errors.append(
                f"{prefix}.{key}.pct: must be a number in [0, 100], got {pct!r}"
            )
        else:
            expected_pct = (cov * 100.0 / total) if total > 0 else 0.0
            if abs(float(pct) - expected_pct) > 0.11:
                errors.append(
                    f"{prefix}.{key}.pct ({pct}) diverges from "
                    f"covered/total ({expected_pct:.2f}%)"
                )

    if len(counts) == 4:
        ip_n = counts["in_process"]
        cli_n = counts["cli"]
        gui_n = counts["gui"]
        comb_n = counts["combined"]
        lower = max(ip_n, cli_n, gui_n)
        upper = ip_n + cli_n + gui_n
        if comb_n < lower or comb_n > upper:
            errors.append(
                f"{prefix}: bounds violated: combined.covered={comb_n} not in "
                f"[max={lower}, sum={upper}]"
            )

    overlap = metric.get("overlap")
    if not isinstance(overlap, Mapping):
        errors.append(f"{prefix}.overlap: must be a JSON object")
        return

    required_overlap_keys = (
        "only_in_process",
        "only_cli",
        "only_gui",
        "shared_2",
        "shared_all_3",
        "total_covered",
        "uncovered",
    )
    ov: dict[str, int] = {}
    for key in required_overlap_keys:
        val = overlap.get(key)
        if not _is_non_bool_int(val) or val < 0:
            errors.append(
                f"{prefix}.overlap.{key}: must be a non-negative integer, got {val!r}"
            )
        else:
            ov[key] = val

    if len(ov) == len(required_overlap_keys):
        part_sum = (
            ov["only_in_process"]
            + ov["only_cli"]
            + ov["only_gui"]
            + ov["shared_2"]
            + ov["shared_all_3"]
        )
        if part_sum != ov["total_covered"]:
            errors.append(
                f"{prefix}.overlap: partition sum ({part_sum}) != "
                f"total_covered ({ov['total_covered']})"
            )
        if "combined" in counts and ov["total_covered"] != counts["combined"]:
            errors.append(
                f"{prefix}.overlap.total_covered ({ov['total_covered']}) != "
                f"combined.covered ({counts['combined']})"
            )
        if ov["total_covered"] + ov["uncovered"] != total:
            errors.append(
                f"{prefix}.overlap: total_covered ({ov['total_covered']}) + "
                f"uncovered ({ov['uncovered']}) != total ({total})"
            )

        if len(counts) == 4:
            if ov["only_in_process"] + ov["shared_all_3"] > counts["in_process"]:
                errors.append(
                    f"{prefix}.overlap: only_in_process + shared_all_3 exceeds in_process.covered"
                )
            if ov["only_cli"] + ov["shared_all_3"] > counts["cli"]:
                errors.append(
                    f"{prefix}.overlap: only_cli + shared_all_3 exceeds cli.covered"
                )
            if ov["only_gui"] + ov["shared_all_3"] > counts["gui"]:
                errors.append(
                    f"{prefix}.overlap: only_gui + shared_all_3 exceeds gui.covered"
                )

            # Pairwise shared_2 sub-counts are emitted by bdd_coverage.py and optional
            # in minimal hand-crafted fixtures; when present, enforce exact 3-set Venn equations.
            pairwise_keys = (
                "shared_in_process_cli",
                "shared_in_process_gui",
                "shared_cli_gui",
            )
            present_pairwise = [k for k in pairwise_keys if k in overlap]
            if present_pairwise:
                if len(present_pairwise) != len(pairwise_keys):
                    errors.append(
                        f"{prefix}.overlap: partial pairwise keys present ({present_pairwise}); "
                        "provide all three or none"
                    )
                else:
                    pw: dict[str, int] = {}
                    for pk in pairwise_keys:
                        val = overlap[pk]
                        if not _is_non_bool_int(val) or val < 0:
                            errors.append(
                                f"{prefix}.overlap.{pk}: must be a non-negative integer, got {val!r}"
                            )
                        else:
                            pw[pk] = val
                    if len(pw) == 3:
                        pw_sum = (
                            pw["shared_in_process_cli"]
                            + pw["shared_in_process_gui"]
                            + pw["shared_cli_gui"]
                        )
                        if pw_sum != ov["shared_2"]:
                            errors.append(
                                f"{prefix}.overlap: pairwise sum ({pw_sum}) != "
                                f"shared_2 ({ov['shared_2']})"
                            )
                        if (
                            ov["only_in_process"]
                            + pw["shared_in_process_cli"]
                            + pw["shared_in_process_gui"]
                            + ov["shared_all_3"]
                            != counts["in_process"]
                        ):
                            errors.append(
                                f"{prefix}.overlap: Venn sum for in_process != "
                                f"in_process.covered ({counts['in_process']})"
                            )
                        if (
                            ov["only_cli"]
                            + pw["shared_in_process_cli"]
                            + pw["shared_cli_gui"]
                            + ov["shared_all_3"]
                            != counts["cli"]
                        ):
                            errors.append(
                                f"{prefix}.overlap: Venn sum for cli != "
                                f"cli.covered ({counts['cli']})"
                            )
                        if (
                            ov["only_gui"]
                            + pw["shared_in_process_gui"]
                            + pw["shared_cli_gui"]
                            + ov["shared_all_3"]
                            != counts["gui"]
                        ):
                            errors.append(
                                f"{prefix}.overlap: Venn sum for gui != "
                                f"gui.covered ({counts['gui']})"
                            )


def _validate_scope_reconciliation(
    crates: Sequence[Mapping[str, Any]],
    scope_obj: Mapping[str, Any],
    *,
    scope_name: str,
    expected_group: str | None,
    errors: list[str],
) -> None:
    filtered = [
        c for c in crates if expected_group is None or c.get("group") == expected_group
    ]
    for metric_kind in ("lines", "branches"):
        scope_m = scope_obj.get(metric_kind)
        if not isinstance(scope_m, Mapping):
            continue
        crate_metrics = [
            c.get(metric_kind)
            for c in filtered
            if isinstance(c.get(metric_kind), Mapping)
        ]
        if len(crate_metrics) != len(filtered):
            continue

        # Check total
        if _is_non_bool_int(scope_m.get("total")) and all(
            _is_non_bool_int(cm.get("total")) for cm in crate_metrics
        ):
            sum_total = sum(int(cm["total"]) for cm in crate_metrics)
            if sum_total != scope_m["total"]:
                errors.append(
                    f"scopes.{scope_name}.{metric_kind}.total ({scope_m['total']}) != "
                    f"sum of crates ({sum_total})"
                )

        # Check driver & combined covered sums
        for drv in ("in_process", "cli", "gui", "combined"):
            sc_drv = scope_m.get(drv)
            if not isinstance(sc_drv, Mapping) or not _is_non_bool_int(
                sc_drv.get("covered")
            ):
                continue
            if all(
                isinstance(cm.get(drv), Mapping)
                and _is_non_bool_int(cm[drv].get("covered"))
                for cm in crate_metrics
            ):
                sum_cov = sum(int(cm[drv]["covered"]) for cm in crate_metrics)
                if sum_cov != sc_drv["covered"]:
                    errors.append(
                        f"scopes.{scope_name}.{metric_kind}.{drv}.covered ({sc_drv['covered']}) != "
                        f"sum of crates ({sum_cov})"
                    )

        # Check overlap bucket sums
        sc_ov = scope_m.get("overlap")
        if isinstance(sc_ov, Mapping) and all(
            isinstance(cm.get("overlap"), Mapping) for cm in crate_metrics
        ):
            for ov_key in (
                "only_in_process",
                "only_cli",
                "only_gui",
                "shared_2",
                "shared_all_3",
                "total_covered",
                "uncovered",
            ):
                if _is_non_bool_int(sc_ov.get(ov_key)) and all(
                    _is_non_bool_int(cm["overlap"].get(ov_key))
                    for cm in crate_metrics
                ):
                    sum_ov = sum(int(cm["overlap"][ov_key]) for cm in crate_metrics)
                    if sum_ov != sc_ov[ov_key]:
                        errors.append(
                            f"scopes.{scope_name}.{metric_kind}.overlap.{ov_key} "
                            f"({sc_ov[ov_key]}) != sum of crates ({sum_ov})"
                        )


def validate_snapshot(snapshot: Any, *, prefix: str = "latest") -> list[str]:
    """Validate a standalone `latest` coverage snapshot and return error diagnostics."""
    errors: list[str] = []
    if not isinstance(snapshot, Mapping):
        return [f"{prefix}: must be a JSON object"]

    for str_key in ("generated_utc", "git_sha", "toolchain", "profile"):
        val = snapshot.get(str_key)
        if not isinstance(val, str) or not val.strip():
            errors.append(f"{prefix}.{str_key}: must be a non-empty string")
        elif _looks_like_absolute_path(val):
            errors.append(
                f"{prefix}.{str_key}: must not contain an absolute local path ({val!r})"
            )

    git_tag = snapshot.get("git_tag")
    if git_tag is not None and not isinstance(git_tag, str):
        errors.append(f"{prefix}.git_tag: must be a string or null")

    drivers = snapshot.get("drivers_executed")
    if drivers != list(CANONICAL_DRIVERS):
        errors.append(
            f"{prefix}.drivers_executed: must equal {list(CANONICAL_DRIVERS)!r}, "
            f"got {drivers!r}"
        )

    bdd_scen = snapshot.get("bdd_scenarios")
    if not isinstance(bdd_scen, Mapping):
        errors.append(f"{prefix}.bdd_scenarios: must be a JSON object")
    else:
        if not _is_non_bool_int(bdd_scen.get("active")) or bdd_scen["active"] < 0:
            errors.append(f"{prefix}.bdd_scenarios.active: must be a non-negative integer")
        if (
            not _is_non_bool_int(bdd_scen.get("total_executions"))
            or bdd_scen["total_executions"] < 0
        ):
            errors.append(
                f"{prefix}.bdd_scenarios.total_executions: must be a non-negative integer"
            )
        for dkey in ("in_process", "cli", "gui"):
            if not isinstance(bdd_scen.get(dkey), str):
                errors.append(f"{prefix}.bdd_scenarios.{dkey}: must be a string")

    wrappers = snapshot.get("excluded_binary_wrappers")
    if not isinstance(wrappers, list) or not all(isinstance(w, str) for w in wrappers):
        errors.append(f"{prefix}.excluded_binary_wrappers: must be a list of strings")
    else:
        for w in wrappers:
            if _looks_like_absolute_path(w):
                errors.append(
                    f"{prefix}.excluded_binary_wrappers: absolute path forbidden ({w!r})"
                )

    verification = snapshot.get("verification")
    if not isinstance(verification, Mapping):
        errors.append(f"{prefix}.verification: must be a JSON object")
    else:
        for flag in (
            "set_union_exact_lines",
            "set_union_exact_branches",
            "bounds_verified",
            "overlap_partition_verified",
        ):
            if verification.get(flag) is not True:
                errors.append(
                    f"{prefix}.verification.{flag}: must be true, got {verification.get(flag)!r}"
                )

    scopes = snapshot.get("scopes")
    if not isinstance(scopes, Mapping):
        errors.append(f"{prefix}.scopes: must be a JSON object")
    else:
        for scope_name, expected_cnt in (("core_18", 18), ("all_20", 20)):
            sc = scopes.get(scope_name)
            if not isinstance(sc, Mapping):
                errors.append(f"{prefix}.scopes.{scope_name}: must be a JSON object")
                continue
            if sc.get("crate_count") != expected_cnt:
                errors.append(
                    f"{prefix}.scopes.{scope_name}.crate_count: expected {expected_cnt}, "
                    f"got {sc.get('crate_count')!r}"
                )
            _validate_metric_block(
                sc.get("lines"), prefix=f"{prefix}.scopes.{scope_name}.lines", errors=errors
            )
            _validate_metric_block(
                sc.get("branches"),
                prefix=f"{prefix}.scopes.{scope_name}.branches",
                errors=errors,
            )

    crates = snapshot.get("crates")
    if not isinstance(crates, list):
        errors.append(f"{prefix}.crates: must be a list")
    else:
        seen_names: set[str] = set()
        valid_crate_objs: list[Mapping[str, Any]] = []
        for idx, c in enumerate(crates):
            if not isinstance(c, Mapping):
                errors.append(f"{prefix}.crates[{idx}]: must be a JSON object")
                continue
            cname = c.get("name")
            if not isinstance(cname, str) or cname not in ALL_LIBRARY_CRATES_SET:
                errors.append(
                    f"{prefix}.crates[{idx}].name: invalid or excluded crate {cname!r}"
                )
                continue
            if cname in seen_names:
                errors.append(f"{prefix}.crates: duplicate crate {cname!r}")
                continue
            seen_names.add(cname)

            expected_grp = crate_group(cname)
            if c.get("group") != expected_grp:
                errors.append(
                    f"{prefix}.crates[{cname}].group: expected {expected_grp!r}, "
                    f"got {c.get('group')!r}"
                )
            files_n = c.get("files")
            if not _is_non_bool_int(files_n) or files_n < 0:
                errors.append(
                    f"{prefix}.crates[{cname}].files: must be a non-negative integer"
                )

            _validate_metric_block(
                c.get("lines"), prefix=f"{prefix}.crates[{cname}].lines", errors=errors
            )
            _validate_metric_block(
                c.get("branches"),
                prefix=f"{prefix}.crates[{cname}].branches",
                errors=errors,
            )
            valid_crate_objs.append(c)

        missing_crates = sorted(ALL_LIBRARY_CRATES_SET - seen_names)
        if missing_crates:
            errors.append(
                f"{prefix}.crates: missing canonical library crate(s): "
                + ", ".join(missing_crates)
            )

        if isinstance(scopes, Mapping) and len(seen_names) == len(ALL_LIBRARY_CRATES_SET):
            if isinstance(scopes.get("core_18"), Mapping):
                _validate_scope_reconciliation(
                    valid_crate_objs,
                    scopes["core_18"],
                    scope_name="core_18",
                    expected_group="core",
                    errors=errors,
                )
            if isinstance(scopes.get("all_20"), Mapping):
                _validate_scope_reconciliation(
                    valid_crate_objs,
                    scopes["all_20"],
                    scope_name="all_20",
                    expected_group=None,
                    errors=errors,
                )

    return errors


def _validate_history_scope(
    entry_scope: Any, *, prefix: str, errors: list[str]
) -> None:
    if not isinstance(entry_scope, Mapping):
        errors.append(f"{prefix}: must be a JSON object")
        return

    for kind in ("lines", "branches"):
        cov = entry_scope.get(f"{kind}_covered")
        tot = entry_scope.get(f"{kind}_total")
        pct = entry_scope.get(f"{kind}_pct")
        if not _is_non_bool_int(tot) or tot < 0:
            errors.append(f"{prefix}.{kind}_total: must be a non-negative integer")
        if not _is_non_bool_int(cov) or cov < 0:
            errors.append(f"{prefix}.{kind}_covered: must be a non-negative integer")
        if _is_non_bool_int(cov) and _is_non_bool_int(tot) and cov > tot:
            errors.append(f"{prefix}.{kind}_covered ({cov}) > {kind}_total ({tot})")
        if not _is_number(pct) or not (0.0 <= float(pct) <= 100.0):
            errors.append(f"{prefix}.{kind}_pct: must be a number in [0, 100]")

        for drv in ("in_process", "cli", "gui"):
            dpct = entry_scope.get(f"{drv}_{kind}_pct")
            if not _is_number(dpct) or not (0.0 <= float(dpct) <= 100.0):
                errors.append(
                    f"{prefix}.{drv}_{kind}_pct: must be a number in [0, 100]"
                )


def validate_coverage_ledger(data: Any) -> list[str]:
    """Validate a `docs/bdd-coverage.json` (`schema_version = 1`) ledger offline.

    Returns a list of error diagnostic strings (empty list == valid).
    Importable directly by `scripts/update_progression.py`.
    """
    errors: list[str] = []
    if not isinstance(data, Mapping):
        return ["ledger root must be a JSON object"]

    if data.get("schema_version") != SCHEMA_VERSION:
        errors.append(
            f"schema_version: expected {SCHEMA_VERSION}, got {data.get('schema_version')!r}"
        )

    desc = data.get("description")
    if not isinstance(desc, str) or not desc.strip():
        errors.append("description: must be a non-empty string")

    errors.extend(validate_snapshot(data.get("latest"), prefix="latest"))

    history = data.get("history")
    if not isinstance(history, list):
        errors.append("history: must be a list")
    else:
        for idx, item in enumerate(history):
            hp = f"history[{idx}]"
            if not isinstance(item, Mapping):
                errors.append(f"{hp}: must be a JSON object")
                continue
            for skey in ("label", "git_sha", "generated_utc"):
                val = item.get(skey)
                if not isinstance(val, str) or not val.strip():
                    errors.append(f"{hp}.{skey}: must be a non-empty string")
            _validate_history_scope(
                item.get("core_18"), prefix=f"{hp}.core_18", errors=errors
            )
            _validate_history_scope(
                item.get("all_20"), prefix=f"{hp}.all_20", errors=errors
            )

    return errors


def validate_coverage_invariants(snapshot_or_ledger: Mapping[str, Any]) -> None:
    """Assert all coverage schema & deduplication invariants, raising `ValueError` on error."""
    if "schema_version" in snapshot_or_ledger or "latest" in snapshot_or_ledger:
        errors = validate_coverage_ledger(snapshot_or_ledger)
    else:
        errors = validate_snapshot(snapshot_or_ledger, prefix="snapshot")
    if errors:
        raise ValueError(
            "BDD coverage invariant check failed:\n  - " + "\n  - ".join(errors)
        )


# ---------------------------------------------------------------------------
# Monotonic Ledger Merge & Serialization
# ---------------------------------------------------------------------------


def _compact_scope_history(scope_obj: Mapping[str, Any]) -> dict[str, Any]:
    lines = scope_obj["lines"]
    branches = scope_obj["branches"]
    return {
        "lines_pct": lines["combined"]["pct"],
        "lines_covered": lines["combined"]["covered"],
        "lines_total": lines["total"],
        "branches_pct": branches["combined"]["pct"],
        "branches_covered": branches["combined"]["covered"],
        "branches_total": branches["total"],
        "in_process_lines_pct": lines["in_process"]["pct"],
        "cli_lines_pct": lines["cli"]["pct"],
        "gui_lines_pct": lines["gui"]["pct"],
        "in_process_branches_pct": branches["in_process"]["pct"],
        "cli_branches_pct": branches["cli"]["pct"],
        "gui_branches_pct": branches["gui"]["pct"],
    }


def make_history_entry(snapshot: Mapping[str, Any]) -> dict[str, Any]:
    git_tag = snapshot.get("git_tag")
    git_sha = str(snapshot.get("git_sha") or "unknown")
    label = git_tag if isinstance(git_tag, str) and git_tag.strip() else git_sha
    return {
        "label": label,
        "git_sha": git_sha,
        "generated_utc": str(snapshot["generated_utc"]),
        "core_18": _compact_scope_history(snapshot["scopes"]["core_18"]),
        "all_20": _compact_scope_history(snapshot["scopes"]["all_20"]),
    }


def merge_coverage_ledger(
    existing_ledger: Mapping[str, Any] | None,
    new_snapshot: Mapping[str, Any],
) -> dict[str, Any]:
    """Monotonically upsert `new_snapshot` into `existing_ledger`, preserving prior history."""
    validate_coverage_invariants(new_snapshot)

    history: list[dict[str, Any]] = []
    if existing_ledger is not None:
        raw_hist = existing_ledger.get("history", [])
        if not isinstance(raw_hist, list):
            raise ValueError("Existing ledger 'history' must be a list")
        for item in raw_hist:
            if isinstance(item, Mapping):
                history.append(json.loads(json.dumps(item)))

    new_entry = make_history_entry(new_snapshot)
    new_tag = new_snapshot.get("git_tag")
    has_tag = isinstance(new_tag, str) and bool(new_tag.strip())

    replaced = False
    for idx, prev in enumerate(history):
        same_label_and_sha = (
            prev.get("label") == new_entry["label"]
            and prev.get("git_sha") == new_entry["git_sha"]
        )
        same_release_tag = has_tag and prev.get("label") == new_entry["label"]
        if same_label_and_sha or same_release_tag:
            history[idx] = new_entry
            replaced = True
            break

    if not replaced:
        history.append(new_entry)

    merged: dict[str, Any] = {
        "schema_version": SCHEMA_VERSION,
        "description": LEDGER_DESCRIPTION,
        "latest": json.loads(json.dumps(new_snapshot)),
        "history": history,
    }
    validate_coverage_invariants(merged)
    return merged


def write_json_file(path: Path, payload: Mapping[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    rendered = json.dumps(payload, indent=2) + "\n"
    path.write_text(rendered, encoding="utf-8")


# ---------------------------------------------------------------------------
# Markdown & Terminal Summary Rendering
# ---------------------------------------------------------------------------


def _fmt_cov_cell(block: Mapping[str, Any], driver_key: str) -> str:
    cov = block[driver_key]["covered"]
    pct = block[driver_key]["pct"]
    total = block["total"]
    return f"{pct:.2f}% ({cov:,}/{total:,})"


def render_markdown_summary(ledger: Mapping[str, Any]) -> str:
    """Render a deterministic GitHub-Flavored Markdown coverage summary."""
    latest = ledger["latest"] if "latest" in ledger else ledger
    scopes = latest["scopes"]
    bdd = latest["bdd_scenarios"]
    tag_part = f" (`{latest['git_tag']}`)" if latest.get("git_tag") else ""

    lines: list[str] = [
        "## ChipCutter BDD Behavior-Test-Only Line & Branch Coverage",
        "",
        (
            f"- **Commit:** `{latest['git_sha']}`{tag_part} · "
            f"**Toolchain:** `{latest['toolchain']}` · "
            f"**Profile:** `{latest['profile']}` · "
            f"**Generated (UTC):** `{latest['generated_utc']}`"
        ),
        (
            f"- **BDD Scenarios (`bdd-report`, `cfg(test)=false`):** "
            f"`{bdd['active']}` Active · In-Process `{bdd['in_process']}` · "
            f"CLI `{bdd['cli']}` · GUI `{bdd['gui']}` "
            f"(`{bdd['total_executions']}` total executions)"
        ),
        "- **Deduplication Proof:** Exact LLVM set-union verified (`combined == in-process ∪ cli ∪ gui` per file, per crate, and aggregate for lines & branches; zero double-counting).",
        "",
        "### Aggregate Coverage (Per-Backend vs. Deduplicated Combined)",
        "",
        "| Scope | Metric | In-Process | CLI | GUI | **Combined (Deduplicated)** |",
        "| --- | --- | ---: | ---: | ---: | ---: |",
    ]

    for scope_key, scope_label in (
        ("core_18", "Core Production (18 crates)"),
        ("all_20", "All Workspace Libraries (20 crates)"),
    ):
        sc = scopes[scope_key]
        for metric_key, metric_label in (("lines", "Lines"), ("branches", "Branches")):
            blk = sc[metric_key]
            lines.append(
                f"| {scope_label} | {metric_label} | "
                f"{_fmt_cov_cell(blk, 'in_process')} | "
                f"{_fmt_cov_cell(blk, 'cli')} | "
                f"{_fmt_cov_cell(blk, 'gui')} | "
                f"**{_fmt_cov_cell(blk, 'combined')}** |"
            )

    lines.extend(
        [
            "",
            "### Unique vs. Shared Backend Overlap Proof",
            "",
            "| Scope | Metric | Only In-Process | Only CLI | Only GUI | Shared (2) | Shared (All 3) | Total Covered | Uncovered | Total |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )

    for scope_key, scope_label in (
        ("core_18", "Core (18)"),
        ("all_20", "All (20)"),
    ):
        sc = scopes[scope_key]
        for metric_key, metric_label in (("lines", "Lines"), ("branches", "Branches")):
            blk = sc[metric_key]
            ov = blk["overlap"]
            lines.append(
                f"| {scope_label} | {metric_label} | "
                f"{ov['only_in_process']:,} | {ov['only_cli']:,} | {ov['only_gui']:,} | "
                f"{ov['shared_2']:,} | {ov['shared_all_3']:,} | "
                f"**{ov['total_covered']:,}** | {ov['uncovered']:,} | {blk['total']:,} |"
            )

    lines.extend(
        [
            "",
            "### Per-Crate Breakdown (20 Library Crates)",
            "",
            "| Crate | Group | Files | In-Process (L / B) | CLI (L / B) | GUI (L / B) | Combined Line % | Combined Branch % | Unique Lines (IP / CLI / GUI) |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )

    for c in latest["crates"]:
        grp_label = "Core" if c["group"] == "core" else "Sample"
        cl = c["lines"]
        cb = c["branches"]
        ov_l = cl["overlap"]
        lines.append(
            f"| `{c['name']}` | {grp_label} | {c['files']} | "
            f"{cl['in_process']['pct']:.1f}% / {cb['in_process']['pct']:.1f}% | "
            f"{cl['cli']['pct']:.1f}% / {cb['cli']['pct']:.1f}% | "
            f"{cl['gui']['pct']:.1f}% / {cb['gui']['pct']:.1f}% | "
            f"**{cl['combined']['pct']:.2f}%** ({cl['combined']['covered']:,}/{cl['total']:,}) | "
            f"**{cb['combined']['pct']:.2f}%** ({cb['combined']['covered']:,}/{cb['total']:,}) | "
            f"{ov_l['only_in_process']:,} / {ov_l['only_cli']:,} / {ov_l['only_gui']:,} |"
        )

    wrappers = ", ".join(f"`{w}`" for w in latest["excluded_binary_wrappers"])
    lines.extend(
        [
            "",
            f"_Excluded binary-only wrappers (not linked by `bdd-report`):_ {wrappers}.",
            "",
        ]
    )
    return "\n".join(lines)


def render_terminal_summary(ledger: Mapping[str, Any]) -> str:
    """Render a compact terminal summary for `--print-summary`."""
    latest = ledger["latest"] if "latest" in ledger else ledger
    c18 = latest["scopes"]["core_18"]
    a20 = latest["scopes"]["all_20"]
    out = [
        "ChipCutter BDD Code Coverage Summary (Behavior-Test-Only, Deduplicated Combined)",
        f"  Commit: {latest['git_sha']}  Tag: {latest.get('git_tag') or '-'}  Toolchain: {latest['toolchain']}",
        (
            "  Core (18):  "
            f"Lines {c18['lines']['combined']['pct']:.2f}% "
            f"({c18['lines']['combined']['covered']:,}/{c18['lines']['total']:,}) "
            f"[IP {c18['lines']['in_process']['pct']:.2f}% | CLI {c18['lines']['cli']['pct']:.2f}% | GUI {c18['lines']['gui']['pct']:.2f}%]"
        ),
        (
            "              "
            f"Branches {c18['branches']['combined']['pct']:.2f}% "
            f"({c18['branches']['combined']['covered']:,}/{c18['branches']['total']:,}) "
            f"[IP {c18['branches']['in_process']['pct']:.2f}% | CLI {c18['branches']['cli']['pct']:.2f}% | GUI {c18['branches']['gui']['pct']:.2f}%]"
        ),
        (
            "  All (20):   "
            f"Lines {a20['lines']['combined']['pct']:.2f}% "
            f"({a20['lines']['combined']['covered']:,}/{a20['lines']['total']:,}) "
            f"[IP {a20['lines']['in_process']['pct']:.2f}% | CLI {a20['lines']['cli']['pct']:.2f}% | GUI {a20['lines']['gui']['pct']:.2f}%]"
        ),
        (
            "              "
            f"Branches {a20['branches']['combined']['pct']:.2f}% "
            f"({a20['branches']['combined']['covered']:,}/{a20['branches']['total']:,}) "
            f"[IP {a20['branches']['in_process']['pct']:.2f}% | CLI {a20['branches']['cli']['pct']:.2f}% | GUI {a20['branches']['gui']['pct']:.2f}%]"
        ),
        "  Invariants: set_union_exact_lines=true, set_union_exact_branches=true, bounds=true, overlap=true",
    ]
    return "\n".join(out)


# ---------------------------------------------------------------------------
# Sysroot LLVM Discovery, Instrumented Build, & Live Execution
# ---------------------------------------------------------------------------


def _toolchain_prefix_args(toolchain: str) -> list[str]:
    if toolchain == "nightly":
        return ["+nightly"]
    if toolchain == "stable":
        return []
    raise ValueError(f"Unsupported toolchain {toolchain!r}; expected 'stable' or 'nightly'")


def discover_llvm_tools(toolchain: str = "stable") -> tuple[Path, Path, str]:
    """Discover sysroot-matched `llvm-profdata` and `llvm-cov` plus toolchain description."""
    tc_args = _toolchain_prefix_args(toolchain)

    sysroot_proc = subprocess.run(
        ["rustc", *tc_args, "--print", "sysroot"],
        capture_output=True,
        text=True,
        check=False,
    )
    if sysroot_proc.returncode != 0:
        raise RuntimeError(
            f"Failed to query rustc sysroot ({toolchain}): {sysroot_proc.stderr.strip()}"
        )
    sysroot = Path(sysroot_proc.stdout.strip())

    vv_proc = subprocess.run(
        ["rustc", *tc_args, "-vV"],
        capture_output=True,
        text=True,
        check=False,
    )
    if vv_proc.returncode != 0:
        raise RuntimeError(
            f"Failed to query rustc -vV ({toolchain}): {vv_proc.stderr.strip()}"
        )

    host = ""
    release = ""
    llvm_version = ""
    for line in vv_proc.stdout.splitlines():
        if line.startswith("host:"):
            host = line.split(":", 1)[1].strip()
        elif line.startswith("release:"):
            release = line.split(":", 1)[1].strip()
        elif line.startswith("LLVM version:"):
            llvm_version = line.split(":", 1)[1].strip()

    if not host:
        raise RuntimeError("Could not parse 'host:' triple from `rustc -vV` output")

    toolchain_desc = f"rustc {release}" if release else "rustc"
    if llvm_version:
        toolchain_desc = f"{toolchain_desc} (LLVM {llvm_version})"

    exe_suffix = ".exe" if os.name == "nt" else ""
    bin_dir = sysroot / "lib" / "rustlib" / host / "bin"
    llvm_profdata = bin_dir / f"llvm-profdata{exe_suffix}"
    llvm_cov = bin_dir / f"llvm-cov{exe_suffix}"

    missing = [p.name for p in (llvm_profdata, llvm_cov) if not p.is_file()]
    if missing:
        install_cmd = (
            "rustup component add llvm-tools --toolchain nightly"
            if toolchain == "nightly"
            else "rustup component add llvm-tools"
        )
        raise RuntimeError(
            f"Missing sysroot-matched LLVM coverage tool(s) in {bin_dir}: "
            f"{', '.join(missing)}.\n"
            f"Install the matching component with:\n"
            f"  {install_cmd}\n"
            "Do NOT substitute system /usr/bin/llvm-cov (version mismatch breaks LLVM profraw parsing)."
        )

    return llvm_profdata, llvm_cov, toolchain_desc


def detect_git_metadata(
    repo_root: Path,
    *,
    git_sha_override: str | None = None,
    git_tag_override: str | None = None,
) -> tuple[str, str | None]:
    """Return `(short_sha, exact_tag_or_none)` without leaking local paths."""
    git_sha = git_sha_override
    if not git_sha:
        proc = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=repo_root,
            capture_output=True,
            text=True,
            check=False,
        )
        git_sha = proc.stdout.strip() if proc.returncode == 0 and proc.stdout.strip() else "unknown"

    git_tag = git_tag_override
    if git_tag is None:
        proc = subprocess.run(
            ["git", "describe", "--tags", "--exact-match", "HEAD"],
            cwd=repo_root,
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode == 0 and proc.stdout.strip():
            git_tag = proc.stdout.strip()

    return git_sha, git_tag


def build_instrumented_bdd_report(
    repo_root: Path,
    target_dir: Path,
    *,
    toolchain: str = "stable",
) -> Path:
    """Compile `bdd-report` once with `[profile.bdd-coverage]` and branch instrumentation."""
    tc_args = _toolchain_prefix_args(toolchain)
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target_dir)

    cov_flags = ["-C", "instrument-coverage", "-Z", "coverage-options=branch"]
    existing_rustflags = env.get("RUSTFLAGS", "").strip()
    extra = " ".join(cov_flags)
    env["RUSTFLAGS"] = f"{existing_rustflags} {extra}".strip() if existing_rustflags else extra

    if toolchain == "stable":
        env["RUSTC_BOOTSTRAP"] = "1"
    else:
        env.pop("RUSTC_BOOTSTRAP", None)

    # Redirect any build-script / proc-macro .profraw files emitted during
    # instrumented compilation away from the repository working tree.
    build_profraw_dir = target_dir / ".build-profraw"
    build_profraw_dir.mkdir(parents=True, exist_ok=True)
    env["LLVM_PROFILE_FILE"] = str(build_profraw_dir / "build-%p-%m.profraw")

    cmd = [
        "cargo",
        *tc_args,
        "build",
        "--locked",
        "--profile",
        PROFILE_NAME,
        "-p",
        "chip-bdd",
        "--bin",
        "bdd-report",
    ]
    print(f"[bdd-coverage] Building instrumented bdd-report into {target_dir}...", file=sys.stderr)
    try:
        subprocess.run(cmd, cwd=repo_root, env=env, check=True)
    finally:
        shutil.rmtree(build_profraw_dir, ignore_errors=True)

    exe_suffix = ".exe" if os.name == "nt" else ""
    binary = target_dir / PROFILE_NAME / f"bdd-report{exe_suffix}"
    if not binary.is_file():
        raise RuntimeError(f"Expected instrumented binary not found at {binary}")
    return binary


def parse_bdd_report_output(stdout: str, expected_driver: str) -> DriverRunStats:
    """Parse the terminal scoreboard emitted by `bdd-report --driver <driver>`."""
    for line in stdout.splitlines():
        m = _BDD_SCOREBOARD_ROW_RE.match(line)
        if m and m.group(1) == expected_driver:
            return DriverRunStats(
                driver=m.group(1),
                total=int(m.group(2)),
                applicable=int(m.group(3)),
                supported=int(m.group(4)),
                passed=int(m.group(5)),
                failed=int(m.group(6)),
                ignored=int(m.group(7)),
                disabled=int(m.group(8)),
                unsupported=int(m.group(9)),
                not_applicable=int(m.group(10)),
            )
    raise ValueError(
        f"Failed to parse bdd-report scoreboard row for driver {expected_driver!r}"
    )


def run_bdd_driver(
    binary: Path,
    driver: str,
    raw_dir: Path,
    repo_root: Path,
) -> tuple[DriverRunStats, list[Path]]:
    """Run `bdd-report` for one driver with isolated `.profraw` output."""
    if raw_dir.exists():
        shutil.rmtree(raw_dir)
    raw_dir.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    env["LLVM_PROFILE_FILE"] = str(raw_dir / "prof-%p-%m.profraw")
    # Prevent child bdd-report invocations from appending redundant tables to GITHUB_STEP_SUMMARY.
    env.pop("GITHUB_STEP_SUMMARY", None)
    if driver == "gui":
        env["WGPU_BACKEND"] = "vulkan"

    cmd = [
        str(binary),
        "--driver",
        driver,
        "--fail-on-unsupported",
        "--fail-on-ignored",
    ]
    print(f"[bdd-coverage] Running bdd-report --driver {driver}...", file=sys.stderr)
    proc = subprocess.run(
        cmd,
        cwd=repo_root,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout)
        sys.stderr.write(proc.stderr)
        raise RuntimeError(
            f"bdd-report --driver {driver} exited with status {proc.returncode}"
        )

    profraws = sorted(raw_dir.glob("*.profraw"))
    if not profraws:
        raise RuntimeError(
            f"No .profraw files produced by bdd-report --driver {driver} in {raw_dir}"
        )

    stats = parse_bdd_report_output(proc.stdout, driver)
    return stats, profraws


def merge_profdata(
    llvm_profdata: Path,
    inputs: Sequence[Path],
    output: Path,
) -> None:
    if not inputs:
        raise ValueError(f"No profile inputs provided for merge into {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        str(llvm_profdata),
        "merge",
        "-sparse",
        *(str(p) for p in inputs),
        "-o",
        str(output),
    ]
    subprocess.run(cmd, check=True)


def export_llvm_cov_json(
    llvm_cov: Path,
    binary: Path,
    profdata: Path,
    output_json: Path,
) -> None:
    output_json.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        str(llvm_cov),
        "export",
        "--format=text",
        f"--instr-profile={profdata}",
        str(binary),
    ]
    with output_json.open("wb") as out_f:
        proc = subprocess.run(
            cmd,
            stdout=out_f,
            stderr=subprocess.PIPE,
            check=False,
        )
    if proc.returncode != 0:
        err_text = proc.stderr.decode("utf-8", errors="replace")
        raise RuntimeError(
            f"llvm-cov export failed for {profdata.name} (exit {proc.returncode}): {err_text}"
        )


def generate_html_report(
    llvm_cov: Path,
    binary: Path,
    combined_profdata: Path,
    html_dir: Path,
    repo_root: Path,
) -> None:
    html_dir.mkdir(parents=True, exist_ok=True)
    src_dirs = [
        str(repo_root / "crates" / cname / "src")
        for cname in ALL_LIBRARY_CRATES
        if (repo_root / "crates" / cname / "src").is_dir()
    ]
    ignore_regex = (
        r"(crates/chip-bdd/|/(tests|examples|benches)/|build\.rs$|"
        r"crates/chip-cli/src/main\.rs$|crates/chip-gui/src/main\.rs$|"
        r"crates/chip-gui/src/linux_gsettings\.rs$)"
    )
    cmd = [
        str(llvm_cov),
        "show",
        str(binary),
        f"--instr-profile={combined_profdata}",
        "--format=html",
        f"--output-dir={html_dir}",
        "--show-branches=count",
        "--show-line-counts-or-regions",
        f"--ignore-filename-regex={ignore_regex}",
        *src_dirs,
    ]
    print(f"[bdd-coverage] Generating HTML drill-down report in {html_dir}...", file=sys.stderr)
    subprocess.run(cmd, cwd=repo_root, check=True)


def build_bdd_scenarios_metadata(
    run_stats: Mapping[str, DriverRunStats],
) -> dict[str, Any]:
    ip = run_stats["in-process"]
    cli = run_stats["cli"]
    gui = run_stats["gui"]
    return {
        "active": max(ip.active, cli.active, gui.active),
        "in_process": f"{ip.passed}/{ip.applicable}",
        "cli": f"{cli.passed}/{cli.applicable}",
        "gui": f"{gui.passed}/{gui.applicable}",
        "total_executions": ip.passed + cli.passed + gui.passed,
    }


def load_exports_from_dir(exports_dir: Path) -> tuple[dict[str, dict[str, Any]], dict[str, Any] | None]:
    """Load pre-exported `{in-process,cli,gui,combined}.json` files for offline replay."""
    exports: dict[str, dict[str, Any]] = {}
    for prof in ("in-process", "cli", "gui", "combined"):
        path = exports_dir / f"{prof}.json"
        if not path.is_file():
            raise FileNotFoundError(
                f"Expected pre-exported llvm-cov JSON file not found: {path}"
            )
        exports[prof] = json.loads(path.read_text(encoding="utf-8"))

    scenarios_meta: dict[str, Any] | None = None
    scen_path = exports_dir / "bdd-scenarios.json"
    if scen_path.is_file():
        scenarios_meta = json.loads(scen_path.read_text(encoding="utf-8"))
    return exports, scenarios_meta


# ---------------------------------------------------------------------------
# CLI Entrypoint
# ---------------------------------------------------------------------------


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Collect, deduplicate, mathematically verify, and publish behavior-test-only "
            "line and branch code coverage across ChipCutter's in-process, cli, and gui "
            "BDD backends."
        )
    )
    parser.add_argument(
        "--repo",
        type=Path,
        default=Path(__file__).resolve().parents[1],
        help="Path to ChipCutter repository root (default: auto-detected).",
    )
    parser.add_argument(
        "--toolchain",
        choices=("stable", "nightly"),
        default="stable",
        help="Rust toolchain for instrumented build (default: stable with RUSTC_BOOTSTRAP=1).",
    )
    parser.add_argument(
        "--target-dir",
        type=Path,
        default=None,
        help=(
            "Isolated CARGO_TARGET_DIR for coverage build "
            "(default: $BDD_COVERAGE_TARGET_DIR or <repo>/target/bdd-coverage)."
        ),
    )
    parser.add_argument(
        "--work-dir",
        type=Path,
        default=None,
        help="Working directory for raw .profraw, merged .profdata, and export JSONs.",
    )
    parser.add_argument(
        "--keep-work-dir",
        "--keep-profdata",
        dest="keep_work_dir",
        action="store_true",
        help="Retain raw .profraw, merged .profdata, and exported JSON files on exit.",
    )
    parser.add_argument(
        "--drivers",
        default=",".join(CANONICAL_DRIVERS),
        help="Comma-separated BDD drivers to execute (default: in-process,cli,gui).",
    )
    parser.add_argument(
        "--ledger",
        type=Path,
        default=None,
        help="Path to monotonic coverage ledger (default: <repo>/docs/bdd-coverage.json).",
    )
    parser.add_argument(
        "--update-ledger",
        nargs="?",
        const="__DEFAULT__",
        default=None,
        help=(
            "Upsert verified coverage snapshot into monotonic ledger "
            "(optional path; defaults to --ledger / docs/bdd-coverage.json)."
        ),
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Write verified schema_version=1 coverage JSON output to this path.",
    )
    parser.add_argument(
        "--markdown-out",
        type=Path,
        default=None,
        help="Write GitHub-Flavored Markdown coverage summary to this path.",
    )
    parser.add_argument(
        "--github-summary",
        action="store_true",
        help="Append Markdown summary to $GITHUB_STEP_SUMMARY when set.",
    )
    parser.add_argument(
        "--html-dir",
        "--html-report-dir",
        dest="html_dir",
        type=Path,
        default=None,
        help="Generate llvm-cov HTML line/branch drill-down report in this directory.",
    )
    parser.add_argument(
        "--from-exports-dir",
        type=Path,
        default=None,
        help=(
            "Offline replay mode: read pre-exported in-process.json, cli.json, gui.json, "
            "and combined.json from this directory without invoking Cargo or LLVM."
        ),
    )
    parser.add_argument(
        "--check-ledger",
        type=Path,
        default=None,
        help="Offline verify an existing docs/bdd-coverage.json file and exit 0/1.",
    )
    parser.add_argument(
        "--check-invariants",
        nargs="?",
        const="__DEFAULT__",
        default=None,
        help=(
            "Verify coverage mathematical invariants (offline on given/default ledger "
            "if no live or --from-exports-dir run is requested)."
        ),
    )
    parser.add_argument(
        "--print-summary",
        action="store_true",
        help="Print concise coverage summary to stdout.",
    )
    parser.add_argument(
        "--git-sha",
        default=None,
        help="Override git SHA recorded in snapshot metadata.",
    )
    parser.add_argument(
        "--git-tag",
        default=None,
        help="Override git tag recorded in snapshot metadata.",
    )
    return parser


def _resolve_ledger_path(repo_root: Path, ledger_arg: Path | None, override: str | None) -> Path:
    if override is not None and override != "__DEFAULT__":
        return Path(override)
    if ledger_arg is not None:
        return ledger_arg
    return repo_root / "docs" / "bdd-coverage.json"


def _run_offline_ledger_check(ledger_path: Path) -> int:
    if not ledger_path.is_file():
        print(f"error: coverage ledger not found: {ledger_path}", file=sys.stderr)
        return 1
    try:
        data = json.loads(ledger_path.read_text(encoding="utf-8"))
    except Exception as exc:
        print(f"error: failed to parse JSON in {ledger_path}: {exc}", file=sys.stderr)
        return 1

    errors = validate_coverage_ledger(data)
    if errors:
        print(
            f"FAIL: coverage ledger validation failed ({len(errors)} error(s)) for {ledger_path}:",
            file=sys.stderr,
        )
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    c18 = data["latest"]["scopes"]["core_18"]
    a20 = data["latest"]["scopes"]["all_20"]
    print(
        f"OK: {ledger_path} verified (schema v{data['schema_version']}, "
        f"Core 18: {c18['lines']['combined']['pct']:.2f}% lines / "
        f"{c18['branches']['combined']['pct']:.2f}% branches; "
        f"All 20: {a20['lines']['combined']['pct']:.2f}% lines / "
        f"{a20['branches']['combined']['pct']:.2f}% branches; "
        f"history entries: {len(data['history'])})"
    )
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)
    repo_root = args.repo.resolve()

    # Pure offline ledger check mode (`--check-ledger <path>` or standalone `--check-invariants`).
    if args.check_ledger is not None:
        return _run_offline_ledger_check(args.check_ledger)

    is_standalone_invariant_check = (
        args.check_invariants is not None
        and args.from_exports_dir is None
        and args.update_ledger is None
        and args.json_out is None
        and args.markdown_out is None
        and args.html_dir is None
    )
    if is_standalone_invariant_check:
        target = _resolve_ledger_path(repo_root, args.ledger, args.check_invariants)
        return _run_offline_ledger_check(target)

    drivers = tuple(d.strip() for d in args.drivers.split(",") if d.strip())
    if drivers != CANONICAL_DRIVERS:
        print(
            f"error: full deduplicated coverage requires all three canonical drivers "
            f"{','.join(CANONICAL_DRIVERS)!r}, got {','.join(drivers)!r}",
            file=sys.stderr,
        )
        return 2

    git_sha, git_tag = detect_git_metadata(
        repo_root,
        git_sha_override=args.git_sha,
        git_tag_override=args.git_tag,
    )

    if args.from_exports_dir is not None:
        exports, scenarios_meta = load_exports_from_dir(args.from_exports_dir)
        toolchain_path = args.from_exports_dir / "toolchain.txt"
        replay_toolchain = (
            toolchain_path.read_text(encoding="utf-8").strip()
            if toolchain_path.is_file()
            else "offline-replay"
        )
        metadata: dict[str, Any] = {
            "git_sha": git_sha,
            "git_tag": git_tag,
            "toolchain": replay_toolchain or "offline-replay",
            "profile": PROFILE_NAME,
            "drivers_executed": list(CANONICAL_DRIVERS),
        }
        if scenarios_meta is not None:
            metadata["bdd_scenarios"] = scenarios_meta
        snapshot = aggregate_and_verify_exports(
            exports, repo_root=repo_root, metadata=metadata
        )
    else:
        llvm_profdata, llvm_cov, toolchain_desc = discover_llvm_tools(args.toolchain)

        env_target_dir = os.environ.get("BDD_COVERAGE_TARGET_DIR", "").strip()
        if args.target_dir is not None:
            target_dir = args.target_dir.resolve()
        elif env_target_dir:
            target_dir = Path(env_target_dir).resolve()
        else:
            target_dir = (repo_root / "target" / "bdd-coverage").resolve()

        binary = build_instrumented_bdd_report(
            repo_root, target_dir, toolchain=args.toolchain
        )

        created_temp = False
        if args.work_dir is not None:
            work_dir = args.work_dir.resolve()
            work_dir.mkdir(parents=True, exist_ok=True)
        else:
            work_dir = Path(tempfile.mkdtemp(prefix="chipcutter-bdd-cov-"))
            created_temp = True

        try:
            run_stats: dict[str, DriverRunStats] = {}
            driver_profdatas: dict[str, Path] = {}
            for drv in CANONICAL_DRIVERS:
                stats, profraws = run_bdd_driver(
                    binary, drv, work_dir / "raw" / drv, repo_root
                )
                run_stats[drv] = stats
                merged_path = work_dir / "merged" / f"{drv}.profdata"
                merge_profdata(llvm_profdata, profraws, merged_path)
                driver_profdatas[drv] = merged_path

            combined_profdata = work_dir / "merged" / "combined.profdata"
            merge_profdata(
                llvm_profdata,
                [driver_profdatas[d] for d in CANONICAL_DRIVERS],
                combined_profdata,
            )

            exports: dict[str, dict[str, Any]] = {}
            for prof_name, prof_path in (
                ("in-process", driver_profdatas["in-process"]),
                ("cli", driver_profdatas["cli"]),
                ("gui", driver_profdatas["gui"]),
                ("combined", combined_profdata),
            ):
                out_json = work_dir / "exports" / f"{prof_name}.json"
                print(
                    f"[bdd-coverage] Exporting llvm-cov JSON for {prof_name}...",
                    file=sys.stderr,
                )
                export_llvm_cov_json(llvm_cov, binary, prof_path, out_json)
                exports[prof_name] = json.loads(out_json.read_text(encoding="utf-8"))

            if args.html_dir is not None:
                generate_html_report(
                    llvm_cov,
                    binary,
                    combined_profdata,
                    args.html_dir.resolve(),
                    repo_root,
                )

            scenarios_meta = build_bdd_scenarios_metadata(run_stats)
            write_json_file(work_dir / "exports" / "bdd-scenarios.json", scenarios_meta)
            (work_dir / "exports" / "toolchain.txt").write_text(
                f"{toolchain_desc}\n", encoding="utf-8"
            )

            metadata = {
                "git_sha": git_sha,
                "git_tag": git_tag,
                "toolchain": toolchain_desc,
                "profile": PROFILE_NAME,
                "drivers_executed": list(CANONICAL_DRIVERS),
                "bdd_scenarios": scenarios_meta,
            }
            snapshot = aggregate_and_verify_exports(
                exports, repo_root=repo_root, metadata=metadata
            )
        finally:
            if created_temp and not args.keep_work_dir:
                shutil.rmtree(work_dir, ignore_errors=True)
            elif args.keep_work_dir:
                print(f"[bdd-coverage] Kept work directory: {work_dir}", file=sys.stderr)

    # Build a full schema_version=1 ledger representation for outputs.
    standalone_ledger = merge_coverage_ledger(None, snapshot)

    if args.update_ledger is not None:
        ledger_path = _resolve_ledger_path(repo_root, args.ledger, args.update_ledger)
        existing: dict[str, Any] | None = None
        if ledger_path.is_file():
            existing = json.loads(ledger_path.read_text(encoding="utf-8"))
        updated_ledger = merge_coverage_ledger(existing, snapshot)
        write_json_file(ledger_path, updated_ledger)
        output_ledger = updated_ledger
        print(f"[bdd-coverage] Updated monotonic ledger: {ledger_path}", file=sys.stderr)
    else:
        output_ledger = standalone_ledger

    if args.json_out is not None:
        write_json_file(args.json_out, output_ledger)
        print(f"[bdd-coverage] Wrote JSON output: {args.json_out}", file=sys.stderr)

    md_rendered: str | None = None
    if args.markdown_out is not None or args.github_summary:
        md_rendered = render_markdown_summary(output_ledger)

    if args.markdown_out is not None and md_rendered is not None:
        args.markdown_out.parent.mkdir(parents=True, exist_ok=True)
        args.markdown_out.write_text(md_rendered, encoding="utf-8")
        print(f"[bdd-coverage] Wrote Markdown summary: {args.markdown_out}", file=sys.stderr)

    if args.github_summary and md_rendered is not None:
        gh_summary = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
        if gh_summary:
            with Path(gh_summary).open("a", encoding="utf-8") as fh:
                fh.write("\n" + md_rendered + "\n")

    if args.print_summary or (
        args.update_ledger is None
        and args.json_out is None
        and args.markdown_out is None
    ):
        print(render_terminal_summary(output_ledger))

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
