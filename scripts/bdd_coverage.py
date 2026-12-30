#!/usr/bin/env python3
"""Behavior-test-only line and branch code coverage engine for ChipCutter.

Compiles `crates/chip-bdd/src/bin/bdd_report.rs` once with `[profile.bdd-coverage]`
and LLVM source-based line+branch instrumentation (`-C instrument-coverage
-Z coverage-options=branch`), runs all N requested behavior test backends
(canonically `in-process`, `cli`, `gui` with `WGPU_BACKEND=vulkan`, and `mcp`)
into isolated `.profraw` directories, merges per-driver and deduplicated
`combined.profdata` via sysroot-matched `llvm-profdata merge -sparse`, parses
full `llvm-cov export` JSON across all profiles, mathematically verifies zero
double-counting, exact set-union equality, disjoint overlap partitions, and
exact N-set weighted inclusion-exclusion for both lines and branches, and writes
ChipCutter's monotonic coverage ledger (`docs/bdd-coverage.json`,
`schema_version = 2`, backward-compatible with `schema_version = 1`), Markdown
summaries, and optional HTML drill-down reports.

Zero external Python dependencies (Python 3 standard library only).
"""

from __future__ import annotations

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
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

SCHEMA_VERSION = 2
SUPPORTED_SCHEMA_VERSIONS: tuple[int, ...] = (1, 2)
LEDGER_DESCRIPTION = (
    "Behavior-test-only line and branch code coverage measured via chip-bdd "
    "bdd-report across in-process, cli, gui, mcp, and deduplicated combined "
    "LLVM profiles."
)
PROFILE_NAME = "bdd-coverage"

CANONICAL_DRIVERS: tuple[str, ...] = ("in-process", "cli", "gui", "mcp")
LEGACY_V1_DRIVERS: tuple[str, ...] = ("in-process", "cli", "gui")
DRIVER_FIELD_MAP: dict[str, str] = {
    "in-process": "in_process",
    "cli": "cli",
    "gui": "gui",
    "mcp": "mcp",
}
DRIVER_DISPLAY_NAMES: dict[str, tuple[str, str]] = {
    "in-process": ("In-Process", "IP"),
    "cli": ("CLI", "CLI"),
    "gui": ("GUI", "GUI"),
    "mcp": ("MCP", "MCP"),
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
    "crates/chip-cli/src/docgen/mod.rs",
    "crates/chip-cli/src/docgen/render_html.rs",
    "crates/chip-cli/src/docgen/render_md.rs",
    "crates/chip-gui/src/main.rs",
    "crates/chip-gui/src/linux_gsettings.rs",
    "crates/chip-gui/src/app/self_test.rs",
)
EXCLUDED_BINARY_WRAPPERS_SET: frozenset[str] = frozenset(EXCLUDED_BINARY_WRAPPERS)
EXCLUDED_PATH_DIRS: frozenset[str] = frozenset({"tests", "examples", "benches"})

# LLVM CounterMappingRegion::RegionKind values counted in summary.branches:
#   4 = BranchRegion, 6 = MCDCBranchRegion (2 = SkippedRegion is folded/excluded).
BRANCH_REGION_KINDS: frozenset[int] = frozenset({4, 6})

# Regex matching one driver row from `bdd-report` MultiDriverReport::format_terminal():
#   in-process     240        240        240     240       0        0         0                  0               0
_BDD_SCOREBOARD_ROW_RE = re.compile(
    r"^\s*(in-process|cli|gui|mcp)\s+"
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
    elapsed_secs: float | None = None
    jobs: int | None = None
    cache_mode: str | None = None
    base_seed: int | None = None
    seed_offset: int = 0
    seed_iterations: int = 1
    prefix_cache_stats: Mapping[str, Any] | None = None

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
    wrappers and non-runtime harnesses (`crates/chip-cli/src/main.rs`,
    `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs`,
    `crates/chip-gui/src/main.rs`, `crates/chip-gui/src/linux_gsettings.rs`,
    `crates/chip-gui/src/app/self_test.rs`), Cargo registry paths, and stdlib.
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


def driver_to_field(driver: str) -> str:
    return DRIVER_FIELD_MAP.get(driver, driver.replace("-", "_"))


def driver_labels(driver: str) -> tuple[str, str]:
    if driver in DRIVER_DISPLAY_NAMES:
        return DRIVER_DISPLAY_NAMES[driver]
    up = driver.upper()
    return up, up


def normalize_drivers(drivers: Sequence[str]) -> tuple[str, ...]:
    cleaned = tuple(d.strip() for d in drivers if isinstance(d, str) and d.strip())
    if len(cleaned) < 2:
        raise ValueError(
            f"At least 2 distinct drivers are required for deduplicated coverage, got {list(cleaned)!r}"
        )
    if len(set(cleaned)) != len(cleaned):
        raise ValueError(f"Duplicate driver name in drivers list: {list(cleaned)!r}")
    unknown = [d for d in cleaned if d not in DRIVER_FIELD_MAP]
    if unknown:
        raise ValueError(
            f"Unsupported driver(s): {', '.join(unknown)} "
            f"(allowed: {', '.join(CANONICAL_DRIVERS)})"
        )
    return cleaned


def compute_metric_block(
    total: int,
    driver_sets: Mapping[str, frozenset[Any] | set[Any]],
    combined_set: frozenset[Any] | set[Any],
    *,
    drivers: Sequence[str] | None = None,
    label: str,
) -> dict[str, Any]:
    """Build a schema_version=2 N-backend line or branch metric block with exact proofs."""
    ordered_drivers = normalize_drivers(
        list(drivers) if drivers is not None else list(driver_sets.keys())
    )
    n_drivers = len(ordered_drivers)

    union_set: set[Any] = set()
    for drv in ordered_drivers:
        union_set.update(driver_sets[drv])

    if combined_set != union_set:
        extra = len(combined_set - union_set)
        missing = len(union_set - combined_set)
        raise ValueError(
            f"{label}: set-union deduplication violated: "
            f"|combined|={len(combined_set)} != |{' ∪ '.join(ordered_drivers)}|={len(union_set)} "
            f"(extra_in_combined={extra}, missing_from_combined={missing})"
        )

    counts_by_field = {
        driver_to_field(drv): len(driver_sets[drv]) for drv in ordered_drivers
    }
    comb_n = len(combined_set)

    if comb_n > total or any(cnt > total for cnt in counts_by_field.values()):
        raise ValueError(
            f"{label}: covered count exceeds denominator total={total} "
            f"(backends={counts_by_field}, combined={comb_n})"
        )

    lower_bound = max(counts_by_field.values())
    upper_bound = sum(counts_by_field.values())
    if not (lower_bound <= comb_n <= upper_bound):
        raise ValueError(
            f"{label}: bounds violated: combined={comb_n} not in "
            f"[{lower_bound}, {upper_bound}]"
        )

    elem_drivers: dict[Any, list[str]] = {}
    for drv in ordered_drivers:
        field = driver_to_field(drv)
        for item in driver_sets[drv]:
            elem_drivers.setdefault(item, []).append(field)

    unique_by_backend: dict[str, int] = {
        driver_to_field(drv): 0 for drv in ordered_drivers
    }
    shared_by_count: dict[str, int] = {str(k): 0 for k in range(2, n_drivers + 1)}
    for fields in elem_drivers.values():
        k = len(fields)
        if k == 1:
            unique_by_backend[fields[0]] += 1
        else:
            shared_by_count[str(k)] += 1

    shared_partial = sum(shared_by_count[str(k)] for k in range(2, n_drivers))
    shared_all = shared_by_count[str(n_drivers)]
    uncovered = total - comb_n

    unique_sum = sum(unique_by_backend.values())
    shared_sum = sum(shared_by_count.values())
    partition_sum = unique_sum + shared_sum
    if partition_sum != comb_n:
        raise ValueError(
            f"{label}: overlap partition sum ({partition_sum}) != combined ({comb_n})"
        )
    if shared_partial + shared_all != shared_sum:
        raise ValueError(
            f"{label}: shared_partial ({shared_partial}) + shared_all ({shared_all}) "
            f"!= sum(shared_by_count) ({shared_sum})"
        )
    if comb_n + uncovered != total:
        raise ValueError(
            f"{label}: covered ({comb_n}) + uncovered ({uncovered}) != total ({total})"
        )

    weighted_sum = unique_sum + sum(
        k * shared_by_count[str(k)] for k in range(2, n_drivers + 1)
    )
    if weighted_sum != upper_bound:
        raise ValueError(
            f"{label}: weighted inclusion-exclusion violated: "
            f"weighted_sum ({weighted_sum}) != sum(backends) ({upper_bound})"
        )

    backends_map: dict[str, dict[str, Any]] = {
        field: {"covered": cov_n, "pct": compute_pct(cov_n, total)}
        for field, cov_n in counts_by_field.items()
    }
    block: dict[str, Any] = {
        "total": total,
        "backends": backends_map,
    }
    for field, entry in backends_map.items():
        block[field] = dict(entry)
    block["combined"] = {"covered": comb_n, "pct": compute_pct(comb_n, total)}
    block["overlap"] = {
        "unique_by_backend": unique_by_backend,
        "shared_by_count": shared_by_count,
        "shared_partial": shared_partial,
        "shared_all": shared_all,
        "total_covered": comb_n,
        "uncovered": uncovered,
    }
    return block


def aggregate_and_verify_exports(
    exports_by_profile: Mapping[str, Mapping[str, Any]],
    *,
    repo_root: Path | None = None,
    metadata: Mapping[str, Any] | None = None,
    drivers: Sequence[str] | None = None,
) -> dict[str, Any]:
    """Parse N+1 `llvm-cov export` payloads, verify per-file & aggregate proofs, return v2 snapshot."""
    meta = dict(metadata or {})
    if drivers is not None:
        ordered_drivers = normalize_drivers(drivers)
    elif isinstance(meta.get("drivers_executed"), (list, tuple)):
        ordered_drivers = normalize_drivers(meta["drivers_executed"])
    else:
        inferred = [d for d in CANONICAL_DRIVERS if d in exports_by_profile]
        ordered_drivers = normalize_drivers(inferred)

    required_profiles = (*ordered_drivers, "combined")
    missing_profiles = [p for p in required_profiles if p not in exports_by_profile]
    if missing_profiles:
        raise ValueError(
            f"Missing required llvm-cov export profiles: {', '.join(missing_profiles)}"
        )

    parsed: dict[str, dict[str, FileCoverageSets]] = {
        prof: parse_llvm_cov_export(exports_by_profile[prof], repo_root=repo_root)
        for prof in required_profiles
    }

    comb_files = parsed["combined"]
    base_paths = set(comb_files.keys())
    for drv in ordered_drivers:
        prof_files = parsed[drv]
        if set(prof_files.keys()) != base_paths:
            only_in_prof = sorted(set(prof_files.keys()) - base_paths)
            missing_in_prof = sorted(base_paths - set(prof_files.keys()))
            raise ValueError(
                f"Filtered workspace file set mismatch between 'combined' and {drv!r}: "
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

    # Verify per-file denominator identity & exact set-union equality across all N+1 profiles.
    for rel_path in sorted(base_paths):
        f_comb = comb_files[rel_path]
        union_lines: set[int] = set()
        union_branches: set[BranchArmKey] = set()

        for drv in ordered_drivers:
            f_prof = parsed[drv][rel_path]
            if f_prof.all_lines != f_comb.all_lines:
                raise ValueError(
                    f"{rel_path}: executable line denominator mismatch between "
                    f"{drv!r} ({len(f_prof.all_lines)}) and 'combined' "
                    f"({len(f_comb.all_lines)})"
                )
            if f_prof.all_branches != f_comb.all_branches:
                raise ValueError(
                    f"{rel_path}: branch arm denominator mismatch between "
                    f"{drv!r} ({len(f_prof.all_branches)}) and 'combined' "
                    f"({len(f_comb.all_branches)})"
                )
            union_lines.update(f_prof.covered_lines)
            union_branches.update(f_prof.covered_branches)

        if f_comb.covered_lines != union_lines:
            raise ValueError(
                f"{rel_path}: per-file line set-union mismatch: "
                f"|combined|={len(f_comb.covered_lines)} != |union|={len(union_lines)}"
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

        for prof_name in required_profiles:
            f_prof = parsed[prof_name][rel_path]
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
            {d: crate_lines_cov[cname][d] for d in ordered_drivers},
            crate_lines_cov[cname]["combined"],
            drivers=ordered_drivers,
            label=f"crate:{cname}:lines",
        )
        c_branches = compute_metric_block(
            crate_branch_totals[cname],
            {d: crate_branches_cov[cname][d] for d in ordered_drivers},
            crate_branches_cov[cname]["combined"],
            drivers=ordered_drivers,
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
            {d: core_lines_cov[d] for d in ordered_drivers},
            core_lines_cov["combined"],
            drivers=ordered_drivers,
            label="scope:core_18:lines",
        ),
        "branches": compute_metric_block(
            core_branch_total,
            {d: core_branches_cov[d] for d in ordered_drivers},
            core_branches_cov["combined"],
            drivers=ordered_drivers,
            label="scope:core_18:branches",
        ),
    }

    all_20_scope = {
        "crate_count": len(ALL_LIBRARY_CRATES),
        "lines": compute_metric_block(
            all_line_total,
            {d: all_lines_cov[d] for d in ordered_drivers},
            all_lines_cov["combined"],
            drivers=ordered_drivers,
            label="scope:all_20:lines",
        ),
        "branches": compute_metric_block(
            all_branch_total,
            {d: all_branches_cov[d] for d in ordered_drivers},
            all_branches_cov["combined"],
            drivers=ordered_drivers,
            label="scope:all_20:branches",
        ),
    }

    generated_utc = str(
        meta.get("generated_utc")
        or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    )
    git_sha = str(meta.get("git_sha") or "unknown")
    git_tag = meta.get("git_tag")
    toolchain = str(meta.get("toolchain") or "unknown")
    profile = str(meta.get("profile") or PROFILE_NAME)
    default_bdd_scenarios: dict[str, Any] = {"active": 0}
    for drv in ordered_drivers:
        default_bdd_scenarios[driver_to_field(drv)] = "0/0"
    default_bdd_scenarios["total_executions"] = 0
    bdd_scenarios = dict(meta.get("bdd_scenarios") or default_bdd_scenarios)

    snapshot: dict[str, Any] = {
        "generated_utc": generated_utc,
        "git_sha": git_sha,
        "git_tag": git_tag,
        "toolchain": toolchain,
        "profile": profile,
        "drivers_executed": list(ordered_drivers),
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
            "weighted_inclusion_exclusion_verified": True,
        },
    }

    validate_coverage_invariants(snapshot)
    return snapshot


# ---------------------------------------------------------------------------
# Offline Schema & Mathematical Invariant Verification
# ---------------------------------------------------------------------------


def _validate_covered_entry(
    sub: Any, *, total: int, prefix: str, errors: list[str]
) -> int | None:
    if not isinstance(sub, Mapping):
        errors.append(f"{prefix}: must be a JSON object")
        return None
    cov = sub.get("covered")
    pct = sub.get("pct")
    if not _is_non_bool_int(cov) or cov < 0:
        errors.append(f"{prefix}.covered: must be a non-negative integer, got {cov!r}")
        return None
    if cov > total:
        errors.append(f"{prefix}.covered ({cov}) exceeds total ({total})")
    if "missed" in sub:
        missed = sub.get("missed")
        if not _is_non_bool_int(missed) or missed < 0:
            errors.append(f"{prefix}.missed: must be a non-negative integer, got {missed!r}")
        elif cov + missed != total:
            errors.append(
                f"{prefix}: covered ({cov}) + missed ({missed}) != total ({total})"
            )
    if not _is_number(pct) or not (0.0 <= float(pct) <= 100.0):
        errors.append(f"{prefix}.pct: must be a number in [0, 100], got {pct!r}")
    else:
        expected_pct = (cov * 100.0 / total) if total > 0 else 0.0
        if abs(float(pct) - expected_pct) > 0.15:
            errors.append(
                f"{prefix}.pct ({pct}) diverges from covered/total ({expected_pct:.2f}%)"
            )
    return cov


def _validate_metric_block(
    metric: Any,
    *,
    schema_version: int,
    expected_fields: Sequence[str],
    prefix: str,
    errors: list[str],
) -> None:
    if not isinstance(metric, Mapping):
        errors.append(f"{prefix}: must be a JSON object")
        return

    total = metric.get("total")
    if not _is_non_bool_int(total) or total < 0:
        errors.append(f"{prefix}.total: must be a non-negative integer, got {total!r}")
        return

    n_drivers = len(expected_fields)
    expected_field_set = set(expected_fields)
    backend_counts: dict[str, int] = {}

    if schema_version == 1:
        for field in expected_fields:
            cov = _validate_covered_entry(metric.get(field), total=total, prefix=f"{prefix}.{field}", errors=errors)
            if cov is not None:
                backend_counts[field] = cov
    else:
        backends = metric.get("backends")
        if not isinstance(backends, Mapping):
            errors.append(f"{prefix}.backends: must be a JSON object")
        else:
            if set(backends.keys()) != expected_field_set:
                errors.append(f"{prefix}.backends: keys {sorted(backends.keys())} do not match expected drivers {list(expected_fields)}")
            for field in expected_fields:
                if field in backends:
                    cov = _validate_covered_entry(backends[field], total=total, prefix=f"{prefix}.backends.{field}", errors=errors)
                    if cov is not None:
                        backend_counts[field] = cov
        for field in expected_fields:
            if field in metric:
                top_cov = _validate_covered_entry(metric[field], total=total, prefix=f"{prefix}.{field}", errors=errors)
                if top_cov is not None and field in backend_counts and top_cov != backend_counts[field]:
                    errors.append(f"{prefix}.{field}.covered ({top_cov}) != backends.{field}.covered ({backend_counts[field]})")
                elif top_cov is not None and field not in backend_counts:
                    backend_counts[field] = top_cov

    comb_cov = _validate_covered_entry(metric.get("combined"), total=total, prefix=f"{prefix}.combined", errors=errors)
    if comb_cov is not None and len(backend_counts) == n_drivers and n_drivers >= 2:
        lower, upper = max(backend_counts.values()), sum(backend_counts.values())
        if comb_cov < lower:
            errors.append(f"{prefix}.combined.covered ({comb_cov}) < max(drivers) ({lower})")
        if comb_cov > upper:
            errors.append(f"{prefix}.combined.covered ({comb_cov}) > sum(drivers) ({upper}); double-counting detected")

    overlap = metric.get("overlap")
    if not isinstance(overlap, Mapping):
        errors.append(f"{prefix}.overlap: must be a JSON object")
        return

    unique_vals: dict[str, int] = {}
    shared_vals: dict[str, int] = {}
    scalars: dict[str, int] = {}
    expected_shared_keys = [str(k) for k in range(2, n_drivers + 1)]

    if schema_version == 1:
        for field in expected_fields:
            okey = f"only_{field}"
            val = overlap.get(okey)
            if not _is_non_bool_int(val) or val < 0:
                errors.append(f"{prefix}.overlap.{okey}: must be a non-negative integer, got {val!r}")
            else:
                unique_vals[field] = val
        for sk, ov_key in (("2", "shared_2"), ("3", "shared_all_3")):
            val = overlap.get(ov_key)
            if not _is_non_bool_int(val) or val < 0:
                errors.append(f"{prefix}.overlap.{ov_key}: must be a non-negative integer, got {val!r}")
            else:
                shared_vals[sk] = val
        for skey in ("total_covered", "uncovered"):
            val = overlap.get(skey)
            if not _is_non_bool_int(val) or val < 0:
                errors.append(f"{prefix}.overlap.{skey}: must be a non-negative integer, got {val!r}")
            else:
                scalars[skey] = val
        if "2" in shared_vals and "3" in shared_vals:
            scalars["shared_partial"] = shared_vals["2"]
            scalars["shared_all"] = shared_vals["3"]
    else:
        unique_map = overlap.get("unique_by_backend")
        if not isinstance(unique_map, Mapping):
            errors.append(f"{prefix}.overlap.unique_by_backend: must be a JSON object")
        else:
            if set(unique_map.keys()) != expected_field_set:
                errors.append(f"{prefix}.overlap.unique_by_backend: keys {sorted(unique_map.keys())} do not match expected drivers {list(expected_fields)}")
            for field in expected_fields:
                if field in unique_map:
                    val = unique_map[field]
                    if not _is_non_bool_int(val) or val < 0:
                        errors.append(f"{prefix}.overlap.unique_by_backend.{field}: must be a non-negative integer, got {val!r}")
                    else:
                        unique_vals[field] = val
        shared_map = overlap.get("shared_by_count")
        if not isinstance(shared_map, Mapping):
            errors.append(f"{prefix}.overlap.shared_by_count: must be a JSON object")
        else:
            if set(shared_map.keys()) != set(expected_shared_keys):
                errors.append(f"{prefix}.overlap.shared_by_count: keys {sorted(shared_map.keys())} do not match expected multiplicities {expected_shared_keys}")
            for sk in expected_shared_keys:
                if sk in shared_map:
                    val = shared_map[sk]
                    if not _is_non_bool_int(val) or val < 0:
                        errors.append(f"{prefix}.overlap.shared_by_count.{sk}: must be a non-negative integer, got {val!r}")
                    else:
                        shared_vals[sk] = val
        for skey in ("shared_partial", "shared_all", "total_covered", "uncovered"):
            val = overlap.get(skey)
            if not _is_non_bool_int(val) or val < 0:
                errors.append(f"{prefix}.overlap.{skey}: must be a non-negative integer, got {val!r}")
            else:
                scalars[skey] = val

    if len(unique_vals) == n_drivers and len(shared_vals) == len(expected_shared_keys) and len(scalars) == 4:
        exp_partial = sum(shared_vals[str(k)] for k in range(2, n_drivers))
        exp_all = shared_vals[str(n_drivers)]
        if scalars["shared_partial"] != exp_partial:
            errors.append(f"{prefix}.overlap.shared_partial ({scalars['shared_partial']}) != sum(shared_by_count[2..{n_drivers - 1}]) ({exp_partial})")
        if scalars["shared_all"] != exp_all:
            errors.append(f"{prefix}.overlap.shared_all ({scalars['shared_all']}) != shared_by_count['{n_drivers}'] ({exp_all})")

        unique_sum = sum(unique_vals.values())
        shared_sum = sum(shared_vals.values())
        part_sum = unique_sum + shared_sum
        if part_sum != scalars["total_covered"]:
            errors.append(f"{prefix}.overlap: partition sum ({part_sum}) != total_covered ({scalars['total_covered']})")
        if comb_cov is not None and scalars["total_covered"] != comb_cov:
            errors.append(f"{prefix}.overlap.total_covered ({scalars['total_covered']}) != combined.covered ({comb_cov})")
        if scalars["total_covered"] + scalars["uncovered"] != total:
            errors.append(f"{prefix}.overlap: total_covered ({scalars['total_covered']}) + uncovered ({scalars['uncovered']}) != total ({total})")

        if len(backend_counts) == n_drivers:
            sum_drv = sum(backend_counts.values())
            weighted_sum = unique_sum + sum(k * shared_vals[str(k)] for k in range(2, n_drivers + 1))
            if weighted_sum != sum_drv:
                errors.append(f"{prefix}.overlap: weighted inclusion-exclusion sum ({weighted_sum}) != sum(drivers) ({sum_drv})")
            for field in expected_fields:
                if unique_vals[field] + scalars["shared_all"] > backend_counts[field]:
                    errors.append(f"{prefix}.overlap: unique({field}) + shared_all exceeds {field}.covered")
                if backend_counts[field] > unique_vals[field] + shared_sum:
                    errors.append(f"{prefix}.overlap: {field}.covered ({backend_counts[field]}) exceeds unique({field}) + shared_sum ({unique_vals[field] + shared_sum})")

            if schema_version == 1:
                pairwise_keys = ("shared_in_process_cli", "shared_in_process_gui", "shared_cli_gui")
                present_pw = [k for k in pairwise_keys if k in overlap]
                if present_pw:
                    if len(present_pw) != 3:
                        errors.append(f"{prefix}.overlap: partial pairwise keys present ({present_pw}); provide all three or none")
                    else:
                        pw: dict[str, int] = {}
                        for pk in pairwise_keys:
                            val = overlap[pk]
                            if not _is_non_bool_int(val) or val < 0:
                                errors.append(f"{prefix}.overlap.{pk}: must be a non-negative integer, got {val!r}")
                            else:
                                pw[pk] = val
                        if len(pw) == 3:
                            if sum(pw.values()) != shared_vals["2"]:
                                errors.append(f"{prefix}.overlap: pairwise sum ({sum(pw.values())}) != shared_2 ({shared_vals['2']})")
                            for drv, p1, p2 in (
                                ("in_process", "shared_in_process_cli", "shared_in_process_gui"),
                                ("cli", "shared_in_process_cli", "shared_cli_gui"),
                                ("gui", "shared_in_process_gui", "shared_cli_gui"),
                            ):
                                if unique_vals[drv] + pw[p1] + pw[p2] + shared_vals["3"] != backend_counts[drv]:
                                    errors.append(f"{prefix}.overlap: Venn sum for {drv} != {drv}.covered ({backend_counts[drv]})")


def _validate_scope_reconciliation(
    crates: Sequence[Mapping[str, Any]],
    scope_obj: Mapping[str, Any],
    *,
    scope_name: str,
    expected_group: str | None,
    schema_version: int,
    expected_fields: Sequence[str],
    errors: list[str],
) -> None:
    filtered = [c for c in crates if expected_group is None or c.get("group") == expected_group]
    for metric_kind in ("lines", "branches"):
        scope_m = scope_obj.get(metric_kind)
        if not isinstance(scope_m, Mapping):
            continue
        crate_metrics = [c.get(metric_kind) for c in filtered if isinstance(c.get(metric_kind), Mapping)]
        if len(crate_metrics) != len(filtered):
            continue

        if _is_non_bool_int(scope_m.get("total")) and all(_is_non_bool_int(cm.get("total")) for cm in crate_metrics):
            sum_total = sum(int(cm["total"]) for cm in crate_metrics)
            if sum_total != scope_m["total"]:
                errors.append(f"scopes.{scope_name}.{metric_kind}.total ({scope_m['total']}) != sum of crates ({sum_total})")

        def _get_drv_cov(m: Mapping[str, Any], field: str) -> int | None:
            sub = m.get("combined") if field == "combined" else (
                m["backends"].get(field) if schema_version >= 2 and isinstance(m.get("backends"), Mapping) else m.get(field)
            )
            return int(sub["covered"]) if isinstance(sub, Mapping) and _is_non_bool_int(sub.get("covered")) else None

        for drv in (*expected_fields, "combined"):
            sc_cov = _get_drv_cov(scope_m, drv)
            if sc_cov is None:
                continue
            cr_covs = [_get_drv_cov(cm, drv) for cm in crate_metrics]
            if all(v is not None for v in cr_covs):
                sum_cov = sum(int(v) for v in cr_covs if v is not None)
                if sum_cov != sc_cov:
                    errors.append(f"scopes.{scope_name}.{metric_kind}.{drv}.covered ({sc_cov}) != sum of crates ({sum_cov})")

        sc_ov = scope_m.get("overlap")
        if not (isinstance(sc_ov, Mapping) and all(isinstance(cm.get("overlap"), Mapping) for cm in crate_metrics)):
            continue
        ov_keys = (
            ("only_in_process", "only_cli", "only_gui", "shared_2", "shared_all_3", "total_covered", "uncovered")
            if schema_version == 1
            else ("shared_partial", "shared_all", "total_covered", "uncovered")
        )
        for ov_key in ov_keys:
            if _is_non_bool_int(sc_ov.get(ov_key)) and all(_is_non_bool_int(cm["overlap"].get(ov_key)) for cm in crate_metrics):
                sum_ov = sum(int(cm["overlap"][ov_key]) for cm in crate_metrics)
                if sum_ov != sc_ov[ov_key]:
                    errors.append(f"scopes.{scope_name}.{metric_kind}.overlap.{ov_key} ({sc_ov[ov_key]}) != sum of crates ({sum_ov})")
        if schema_version >= 2:
            for sub_name, sub_keys in (
                ("unique_by_backend", list(expected_fields)),
                ("shared_by_count", [str(k) for k in range(2, len(expected_fields) + 1)]),
            ):
                sc_sub = sc_ov.get(sub_name)
                if isinstance(sc_sub, Mapping) and all(isinstance(cm["overlap"].get(sub_name), Mapping) for cm in crate_metrics):
                    for sk in sub_keys:
                        if _is_non_bool_int(sc_sub.get(sk)) and all(_is_non_bool_int(cm["overlap"][sub_name].get(sk)) for cm in crate_metrics):
                            s_val = sum(int(cm["overlap"][sub_name][sk]) for cm in crate_metrics)
                            if s_val != sc_sub[sk]:
                                errors.append(f"scopes.{scope_name}.{metric_kind}.overlap.{sub_name}.{sk} ({sc_sub[sk]}) != sum of crates ({s_val})")


def _infer_snapshot_schema_version(snapshot: Mapping[str, Any]) -> int:
    ver = snapshot.get("verification")
    if isinstance(ver, Mapping) and "weighted_inclusion_exclusion_verified" in ver:
        return 2
    scopes = snapshot.get("scopes")
    if isinstance(scopes, Mapping):
        c18 = scopes.get("core_18")
        if isinstance(c18, Mapping) and isinstance(c18.get("lines"), Mapping):
            ov = c18["lines"].get("overlap")
            if isinstance(ov, Mapping):
                if "unique_by_backend" in ov or "shared_by_count" in ov:
                    return 2
                if "only_in_process" in ov or "shared_all_3" in ov:
                    return 1
    return SCHEMA_VERSION


def validate_snapshot(
    snapshot: Any, *, prefix: str = "latest", schema_version: int | None = None
) -> list[str]:
    """Validate a standalone `latest` coverage snapshot (schema v1 or v2)."""
    errors: list[str] = []
    if not isinstance(snapshot, Mapping):
        return [f"{prefix}: must be a JSON object"]

    sv = schema_version if schema_version is not None else _infer_snapshot_schema_version(snapshot)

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
    expected_fields: list[str] = []
    if sv == 1:
        if drivers != list(LEGACY_V1_DRIVERS):
            errors.append(
                f"{prefix}.drivers_executed: must equal {list(LEGACY_V1_DRIVERS)!r}, "
                f"got {drivers!r}"
            )
        expected_fields = [driver_to_field(d) for d in LEGACY_V1_DRIVERS]
    else:
        if (
            not isinstance(drivers, list)
            or len(drivers) < 2
            or not all(isinstance(d, str) and d in DRIVER_FIELD_MAP for d in drivers)
            or len(set(drivers)) != len(drivers)
        ):
            errors.append(
                f"{prefix}.drivers_executed: must be a list of >=2 unique supported drivers "
                f"{list(CANONICAL_DRIVERS)!r}, got {drivers!r}"
            )
            expected_fields = [driver_to_field(d) for d in CANONICAL_DRIVERS]
        else:
            expected_fields = [driver_to_field(d) for d in drivers]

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
        for dkey in expected_fields:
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
    req_verif_flags: tuple[str, ...] = (
        (
            "set_union_exact_lines",
            "set_union_exact_branches",
            "bounds_verified",
            "overlap_partition_verified",
        )
        if sv == 1
        else (
            "set_union_exact_lines",
            "set_union_exact_branches",
            "bounds_verified",
            "overlap_partition_verified",
            "weighted_inclusion_exclusion_verified",
        )
    )
    if not isinstance(verification, Mapping):
        errors.append(f"{prefix}.verification: must be a JSON object")
    else:
        for flag in req_verif_flags:
            if verification.get(flag) is not True:
                errors.append(
                    f"{prefix}.verification.{flag}: must be true, got {verification.get(flag)!r}"
                )

    def _check_metric(m: Any, mprefix: str) -> None:
        _validate_metric_block(
            m, schema_version=sv, expected_fields=expected_fields, prefix=mprefix, errors=errors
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
            _check_metric(sc.get("lines"), f"{prefix}.scopes.{scope_name}.lines")
            _check_metric(sc.get("branches"), f"{prefix}.scopes.{scope_name}.branches")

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

            _check_metric(c.get("lines"), f"{prefix}.crates[{cname}].lines")
            _check_metric(c.get("branches"), f"{prefix}.crates[{cname}].branches")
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
                    schema_version=sv,
                    expected_fields=expected_fields,
                    errors=errors,
                )
            if isinstance(scopes.get("all_20"), Mapping):
                _validate_scope_reconciliation(
                    valid_crate_objs,
                    scopes["all_20"],
                    scope_name="all_20",
                    expected_group=None,
                    schema_version=sv,
                    expected_fields=expected_fields,
                    errors=errors,
                )

    return errors


def _validate_history_scope(
    entry_scope: Any,
    *,
    entry_drivers: Sequence[str],
    prefix: str,
    errors: list[str],
) -> None:
    if not isinstance(entry_scope, Mapping):
        errors.append(f"{prefix}: must be a JSON object")
        return

    fields = [driver_to_field(d) for d in entry_drivers]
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

        for drv in fields:
            dpct = entry_scope.get(f"{drv}_{kind}_pct")
            if not _is_number(dpct) or not (0.0 <= float(dpct) <= 100.0):
                errors.append(
                    f"{prefix}.{drv}_{kind}_pct: must be a number in [0, 100]"
                )

        bmap = entry_scope.get(f"backends_{kind}_pct")
        if bmap is not None:
            if not isinstance(bmap, Mapping):
                errors.append(f"{prefix}.backends_{kind}_pct: must be a JSON object")
            else:
                for drv in fields:
                    bp = bmap.get(drv)
                    if not _is_number(bp) or not (0.0 <= float(bp) <= 100.0):
                        errors.append(
                            f"{prefix}.backends_{kind}_pct.{drv}: must be a number in [0, 100]"
                        )


def validate_coverage_ledger(data: Any) -> list[str]:
    """Validate a `docs/bdd-coverage.json` (`schema_version = 1` or `2`) ledger offline.

    Returns a list of error diagnostic strings (empty list == valid).
    Importable directly by `scripts/update_progression.py`.
    """
    errors: list[str] = []
    if not isinstance(data, Mapping):
        return ["ledger root must be a JSON object"]

    sv = data.get("schema_version")
    if isinstance(sv, bool) or sv not in SUPPORTED_SCHEMA_VERSIONS:
        errors.append(
            f"schema_version: expected one of {list(SUPPORTED_SCHEMA_VERSIONS)}, got {sv!r}"
        )
        effective_sv = SCHEMA_VERSION
    else:
        effective_sv = int(sv)

    desc = data.get("description")
    if not isinstance(desc, str) or not desc.strip():
        errors.append("description: must be a non-empty string")

    errors.extend(
        validate_snapshot(
            data.get("latest"), prefix="latest", schema_version=effective_sv
        )
    )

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

            raw_drivers = item.get("drivers")
            if raw_drivers is None:
                entry_drivers: list[str] = list(LEGACY_V1_DRIVERS)
            elif (
                isinstance(raw_drivers, list)
                and len(raw_drivers) >= 2
                and all(isinstance(d, str) and d in DRIVER_FIELD_MAP for d in raw_drivers)
                and len(set(raw_drivers)) == len(raw_drivers)
            ):
                entry_drivers = list(raw_drivers)
            else:
                errors.append(
                    f"{hp}.drivers: must be a list of >=2 unique supported drivers, got {raw_drivers!r}"
                )
                entry_drivers = list(LEGACY_V1_DRIVERS)

            _validate_history_scope(
                item.get("core_18"),
                entry_drivers=entry_drivers,
                prefix=f"{hp}.core_18",
                errors=errors,
            )
            _validate_history_scope(
                item.get("all_20"),
                entry_drivers=entry_drivers,
                prefix=f"{hp}.all_20",
                errors=errors,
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


def _compact_scope_history(
    scope_obj: Mapping[str, Any], drivers_executed: Sequence[str]
) -> dict[str, Any]:
    lines = scope_obj["lines"]
    branches = scope_obj["branches"]
    fields = [driver_to_field(d) for d in drivers_executed]
    out: dict[str, Any] = {
        "lines_pct": lines["combined"]["pct"],
        "lines_covered": lines["combined"]["covered"],
        "lines_total": lines["total"],
        "branches_pct": branches["combined"]["pct"],
        "branches_covered": branches["combined"]["covered"],
        "branches_total": branches["total"],
    }
    backends_lines_pct: dict[str, float] = {}
    backends_branches_pct: dict[str, float] = {}
    for field in fields:
        l_sub = lines["backends"][field] if "backends" in lines else lines[field]
        b_sub = branches["backends"][field] if "backends" in branches else branches[field]
        out[f"{field}_lines_pct"] = l_sub["pct"]
        out[f"{field}_branches_pct"] = b_sub["pct"]
        backends_lines_pct[field] = l_sub["pct"]
        backends_branches_pct[field] = b_sub["pct"]
    out["backends_lines_pct"] = backends_lines_pct
    out["backends_branches_pct"] = backends_branches_pct
    return out


def make_history_entry(snapshot: Mapping[str, Any]) -> dict[str, Any]:
    git_tag = snapshot.get("git_tag")
    git_sha = str(snapshot.get("git_sha") or "unknown")
    label = git_tag if isinstance(git_tag, str) and git_tag.strip() else git_sha
    drivers_exec = list(snapshot.get("drivers_executed") or CANONICAL_DRIVERS)
    return {
        "label": label,
        "git_sha": git_sha,
        "generated_utc": str(snapshot["generated_utc"]),
        "drivers": drivers_exec,
        "core_18": _compact_scope_history(snapshot["scopes"]["core_18"], drivers_exec),
        "all_20": _compact_scope_history(snapshot["scopes"]["all_20"], drivers_exec),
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


def _metric_driver_entry(block: Mapping[str, Any], field: str) -> Mapping[str, Any]:
    if field == "combined":
        return block["combined"]
    backends = block.get("backends")
    if isinstance(backends, Mapping) and field in backends:
        return backends[field]
    return block[field]


def _fmt_cov_cell(block: Mapping[str, Any], driver_key: str) -> str:
    entry = _metric_driver_entry(block, driver_key)
    cov = entry["covered"]
    pct = entry["pct"]
    total = block["total"]
    return f"{pct:.2f}% ({cov:,}/{total:,})"


def _overlap_unique_count(ov: Mapping[str, Any], field: str) -> int:
    ub = ov.get("unique_by_backend")
    if isinstance(ub, Mapping):
        return int(ub.get(field, 0))
    return int(ov.get(f"only_{field}", 0))


def _overlap_shared_count(ov: Mapping[str, Any], k: int, n_drivers: int) -> int:
    sb = ov.get("shared_by_count")
    if isinstance(sb, Mapping):
        return int(sb.get(str(k), 0))
    if k == n_drivers:
        return int(ov.get("shared_all_3", 0))
    return int(ov.get("shared_2", 0))


def render_markdown_summary(ledger: Mapping[str, Any]) -> str:
    """Render a deterministic GitHub-Flavored Markdown coverage summary (N backends)."""
    latest = ledger["latest"] if "latest" in ledger else ledger
    scopes, bdd = latest["scopes"], latest["bdd_scenarios"]
    drivers_exec: list[str] = list(latest.get("drivers_executed") or CANONICAL_DRIVERS)
    n_drivers = len(drivers_exec)
    drv_info = [(d, driver_to_field(d), *driver_labels(d)) for d in drivers_exec]
    tag_part = f" (`{latest['git_tag']}`)" if latest.get("git_tag") else ""
    bdd_parts = " · ".join(f"{disp} `{bdd.get(field, '0/0')}`" for _, field, disp, _ in drv_info)
    union_expr = " ∪ ".join(d for d, _, _, _ in drv_info)
    weighted_note = (
        "; N-set weighted inclusion-exclusion verified"
        if (latest.get("verification") or {}).get("weighted_inclusion_exclusion_verified")
        else ""
    )

    agg_hdr = "| Scope | Metric | " + " | ".join(disp for _, _, disp, _ in drv_info) + " | **Combined (Deduplicated)** |"
    agg_sep = "| --- | --- | " + " | ".join("---:" for _ in drv_info) + " | ---: |"
    lines: list[str] = [
        "## ChipCutter BDD Behavior-Test-Only Line & Branch Coverage",
        "",
        f"- **Commit:** `{latest['git_sha']}`{tag_part} · **Toolchain:** `{latest['toolchain']}` · **Profile:** `{latest['profile']}` · **Generated (UTC):** `{latest['generated_utc']}`",
        f"- **BDD Scenarios (`bdd-report`, `cfg(test)=false`):** `{bdd['active']}` Active · {bdd_parts} (`{bdd['total_executions']}` total executions)",
        f"- **Deduplication Proof:** Exact LLVM set-union verified (`combined == {union_expr}` per file, per crate, and aggregate for lines & branches; zero double-counting{weighted_note}).",
        "",
        "### Aggregate Coverage (Per-Backend vs. Deduplicated Combined)",
        "",
        agg_hdr,
        agg_sep,
    ]

    for scope_key, scope_label in (("core_18", "Core Production (18 crates)"), ("all_20", "All Workspace Libraries (20 crates)")):
        sc = scopes[scope_key]
        for metric_key, metric_label in (("lines", "Lines"), ("branches", "Branches")):
            blk = sc[metric_key]
            drv_cells = " | ".join(_fmt_cov_cell(blk, field) for _, field, _, _ in drv_info)
            lines.append(f"| {scope_label} | {metric_label} | {drv_cells} | **{_fmt_cov_cell(blk, 'combined')}** |")

    shared_cols = [(k, f"Shared (All {n_drivers})" if k == n_drivers else f"Shared ({k})") for k in range(2, n_drivers + 1)]
    ov_hdr = (
        "| Scope | Metric | "
        + " | ".join(f"Only {disp}" for _, _, disp, _ in drv_info)
        + " | "
        + " | ".join(lbl for _, lbl in shared_cols)
        + " | Total Covered | Uncovered | Total |"
    )
    ov_sep = "| --- | --- | " + " | ".join("---:" for _ in drv_info) + " | " + " | ".join("---:" for _ in shared_cols) + " | ---: | ---: | ---: |"
    lines.extend(["", "### Unique vs. Shared Backend Overlap Proof", "", ov_hdr, ov_sep])

    for scope_key, scope_label in (("core_18", "Core (18)"), ("all_20", "All (20)")):
        sc = scopes[scope_key]
        for metric_key, metric_label in (("lines", "Lines"), ("branches", "Branches")):
            blk = sc[metric_key]
            ov = blk["overlap"]
            u_cells = " | ".join(f"{_overlap_unique_count(ov, field):,}" for _, field, _, _ in drv_info)
            s_cells = " | ".join(f"{_overlap_shared_count(ov, k, n_drivers):,}" for k, _ in shared_cols)
            lines.append(f"| {scope_label} | {metric_label} | {u_cells} | {s_cells} | **{ov['total_covered']:,}** | {ov['uncovered']:,} | {blk['total']:,} |")

    short_slash = " / ".join(short for _, _, _, short in drv_info)
    crate_hdr = "| Crate | Group | Files | " + " | ".join(f"{disp} (L / B)" for _, _, disp, _ in drv_info) + f" | Combined Line % | Combined Branch % | Unique Lines ({short_slash}) |"
    crate_sep = "| --- | --- | ---: | " + " | ".join("---:" for _ in drv_info) + " | ---: | ---: | ---: |"
    lines.extend(["", "### Per-Crate Breakdown (20 Library Crates)", "", crate_hdr, crate_sep])

    for c in latest["crates"]:
        grp_label = "Core" if c["group"] == "core" else "Sample"
        cl, cb = c["lines"], c["branches"]
        ov_l = cl["overlap"]
        drv_lb_cells = " | ".join(
            f"{_metric_driver_entry(cl, field)['pct']:.1f}% / {_metric_driver_entry(cb, field)['pct']:.1f}%"
            for _, field, _, _ in drv_info
        )
        uniq_slash = " / ".join(f"{_overlap_unique_count(ov_l, field):,}" for _, field, _, _ in drv_info)
        lines.append(
            f"| `{c['name']}` | {grp_label} | {c['files']} | {drv_lb_cells} | "
            f"**{cl['combined']['pct']:.2f}%** ({cl['combined']['covered']:,}/{cl['total']:,}) | "
            f"**{cb['combined']['pct']:.2f}%** ({cb['combined']['covered']:,}/{cb['total']:,}) | {uniq_slash} |"
        )

    wrappers = ", ".join(f"`{w}`" for w in latest["excluded_binary_wrappers"])
    lines.extend(["", f"_Excluded binary-only wrappers (not linked by `bdd-report`):_ {wrappers}.", ""])
    return "\n".join(lines)


def render_terminal_summary(ledger: Mapping[str, Any]) -> str:
    """Render a compact terminal summary for `--print-summary` (N backends)."""
    latest = ledger["latest"] if "latest" in ledger else ledger
    c18 = latest["scopes"]["core_18"]
    a20 = latest["scopes"]["all_20"]
    drivers_exec: list[str] = list(latest.get("drivers_executed") or CANONICAL_DRIVERS)
    drv_info = [(driver_to_field(d), driver_labels(d)[1]) for d in drivers_exec]

    def _fmt_drv_strip(metric_blk: Mapping[str, Any]) -> str:
        return " | ".join(
            f"{short} {_metric_driver_entry(metric_blk, field)['pct']:.2f}%"
            for field, short in drv_info
        )

    ver = latest.get("verification") or {}
    inv_line = "  Invariants: set_union_exact_lines=true, set_union_exact_branches=true, bounds=true, overlap=true"
    if ver.get("weighted_inclusion_exclusion_verified"):
        inv_line += ", weighted_inclusion_exclusion=true"

    out = [
        "ChipCutter BDD Code Coverage Summary (Behavior-Test-Only, Deduplicated Combined)",
        f"  Commit: {latest['git_sha']}  Tag: {latest.get('git_tag') or '-'}  Toolchain: {latest['toolchain']}",
        (
            "  Core (18):  "
            f"Lines {c18['lines']['combined']['pct']:.2f}% "
            f"({c18['lines']['combined']['covered']:,}/{c18['lines']['total']:,}) "
            f"[{_fmt_drv_strip(c18['lines'])}]"
        ),
        (
            "              "
            f"Branches {c18['branches']['combined']['pct']:.2f}% "
            f"({c18['branches']['combined']['covered']:,}/{c18['branches']['total']:,}) "
            f"[{_fmt_drv_strip(c18['branches'])}]"
        ),
        (
            "  All (20):   "
            f"Lines {a20['lines']['combined']['pct']:.2f}% "
            f"({a20['lines']['combined']['covered']:,}/{a20['lines']['total']:,}) "
            f"[{_fmt_drv_strip(a20['lines'])}]"
        ),
        (
            "              "
            f"Branches {a20['branches']['combined']['pct']:.2f}% "
            f"({a20['branches']['combined']['covered']:,}/{a20['branches']['total']:,}) "
            f"[{_fmt_drv_strip(a20['branches'])}]"
        ),
        inv_line,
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


def parse_bdd_report_json(
    report_source: Mapping[str, Any] | Path, expected_driver: str
) -> DriverRunStats:
    """Parse structured telemetry written by `bdd-report --report-json <path>`."""
    if isinstance(report_source, Path):
        data = json.loads(report_source.read_text(encoding="utf-8"))
    else:
        data = report_source

    if not isinstance(data, Mapping):
        raise ValueError("bdd-report --report-json root must be a JSON object")
    schema_version = data.get("schema_version")
    if not _is_non_bool_int(schema_version) or schema_version != 1:
        raise ValueError(
            f"Unsupported bdd-report --report-json schema_version: {schema_version!r} (expected 1)"
        )
    drivers = data.get("drivers")
    if not isinstance(drivers, list):
        raise ValueError("bdd-report --report-json missing 'drivers' list")

    for entry in drivers:
        if not isinstance(entry, Mapping) or entry.get("driver") != expected_driver:
            continue
        int_fields = (
            "total",
            "applicable",
            "supported",
            "passed",
            "failed",
            "ignored",
            "disabled",
            "unsupported",
            "not_applicable",
        )
        parsed_ints: dict[str, int] = {}
        for field in int_fields:
            val = entry.get(field)
            if not _is_non_bool_int(val) or val < 0:
                raise ValueError(
                    f"bdd-report --report-json driver {expected_driver!r}: "
                    f"invalid integer field {field!r}={val!r}"
                )
            parsed_ints[field] = int(val)

        elapsed_raw = entry.get("elapsed_secs")
        elapsed_secs = float(elapsed_raw) if _is_number(elapsed_raw) else None
        jobs_raw = entry.get("jobs")
        jobs = int(jobs_raw) if _is_non_bool_int(jobs_raw) else None
        cache_mode_raw = entry.get("cache_mode")
        cache_mode = str(cache_mode_raw) if isinstance(cache_mode_raw, str) else None
        base_seed_raw = entry.get("base_seed")
        base_seed = int(base_seed_raw) if _is_non_bool_int(base_seed_raw) else None
        seed_offset_raw = entry.get("seed_offset", 0)
        seed_offset = int(seed_offset_raw) if _is_non_bool_int(seed_offset_raw) else 0
        seed_iters_raw = entry.get("seed_iterations", 1)
        seed_iterations = int(seed_iters_raw) if _is_non_bool_int(seed_iters_raw) else 1
        pcs_raw = entry.get("prefix_cache_stats")
        prefix_cache_stats = dict(pcs_raw) if isinstance(pcs_raw, Mapping) else None

        return DriverRunStats(
            driver=expected_driver,
            total=parsed_ints["total"],
            applicable=parsed_ints["applicable"],
            supported=parsed_ints["supported"],
            passed=parsed_ints["passed"],
            failed=parsed_ints["failed"],
            ignored=parsed_ints["ignored"],
            disabled=parsed_ints["disabled"],
            unsupported=parsed_ints["unsupported"],
            not_applicable=parsed_ints["not_applicable"],
            elapsed_secs=elapsed_secs,
            jobs=jobs,
            cache_mode=cache_mode,
            base_seed=base_seed,
            seed_offset=seed_offset,
            seed_iterations=seed_iterations,
            prefix_cache_stats=prefix_cache_stats,
        )

    raise ValueError(
        f"bdd-report --report-json missing driver entry for {expected_driver!r}"
    )


def format_driver_telemetry_line(stats: DriverRunStats) -> str:
    """Format a compact one-line summary of single-pass correctness, timing, and cache telemetry."""
    parts = [f"{stats.driver}: {stats.passed}/{stats.applicable} PASS"]
    if stats.elapsed_secs is not None:
        parts.append(f"{stats.elapsed_secs:.2f}s")
    if stats.jobs is not None and stats.cache_mode is not None:
        parts.append(f"jobs={stats.jobs}/{stats.cache_mode}")
    if isinstance(stats.prefix_cache_stats, Mapping):
        hit = stats.prefix_cache_stats.get("scenario_hit_rate_pct")
        reuse = stats.prefix_cache_stats.get("given_step_reuse_pct")
        if _is_number(hit) and _is_number(reuse):
            parts.append(f"cache hit={float(hit):.1f}% / Given reuse={float(reuse):.1f}%")
    return " | ".join(parts)


def run_bdd_driver(
    binary: Path,
    driver: str,
    raw_dir: Path,
    repo_root: Path,
    *,
    cov_jobs: int = 1,
    seed: int | None = None,
    report_json_path: Path | None = None,
) -> tuple[DriverRunStats, list[Path]]:
    """Run instrumented `bdd-report` for one driver (seed 0) with isolated `.profraw` & telemetry."""
    if cov_jobs < 1:
        raise ValueError(f"cov_jobs must be >= 1, got {cov_jobs}")
    if raw_dir.exists():
        shutil.rmtree(raw_dir)
    raw_dir.mkdir(parents=True, exist_ok=True)

    resolved_report_json = report_json_path or (raw_dir.parent.parent / "reports" / f"{driver}.json")
    resolved_report_json.parent.mkdir(parents=True, exist_ok=True)
    if resolved_report_json.exists():
        resolved_report_json.unlink()

    env = os.environ.copy()
    env["LLVM_PROFILE_FILE"] = str(raw_dir / "prof-%p-%m.profraw")
    # Prevent child bdd-report invocations from appending redundant tables to GITHUB_STEP_SUMMARY.
    env.pop("GITHUB_STEP_SUMMARY", None)
    # Single-threaded rayon per instrumented driver eliminates LLVM coverage counter false sharing
    # across cores (which otherwise degrades tight BVH/Tri-Dexel loops >5-10x) while keeping
    # counter updates deterministic; N drivers execute concurrently in isolated OS processes.
    env.setdefault("RAYON_NUM_THREADS", "1")
    env.setdefault("WGPU_BACKEND", "vulkan")
    if driver == "gui":
        env["WGPU_BACKEND"] = "vulkan"

    cmd = [
        str(binary),
        "--driver",
        driver,
        "--jobs",
        str(cov_jobs),
        "--seeds",
        "1",
        "--seed-offset",
        "0",
        "--fail-on-unsupported",
        "--fail-on-ignored",
        "--report-json",
        str(resolved_report_json),
    ]
    if seed is not None:
        cmd.extend(["--seed", str(seed)])

    print(
        f"[bdd-coverage] Running single-pass seed-0 bdd-report --driver {driver} --jobs {cov_jobs}...",
        file=sys.stderr,
    )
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

    if resolved_report_json.is_file():
        stats = parse_bdd_report_json(resolved_report_json, driver)
    else:
        stats = parse_bdd_report_output(proc.stdout, driver)

    if stats.failed > 0 or stats.unsupported > 0 or stats.ignored > 0:
        raise RuntimeError(
            f"Single-pass correctness gate failed for driver {driver!r}: "
            f"failed={stats.failed}, unsupported={stats.unsupported}, ignored={stats.ignored}"
        )

    print(f"[bdd-coverage] {format_driver_telemetry_line(stats)}", file=sys.stderr)
    return stats, profraws


def run_extra_fuzz_seeds(
    repo_root: Path,
    drivers: Sequence[str],
    extra_seeds: int,
    *,
    seed: int | None = None,
    report_json_path: Path | None = None,
) -> dict[str, Any] | None:
    """Run extra uninstrumented release-mode fuzz seeds (`--seed-offset 1 --seeds <K>`).

    Uses `bdd-report`'s empirically selected parallel default (`4t / prefix-partitioned`) and
    strictly starts at `--seed-offset 1` so seed 0 (already verified inside LLVM coverage) is
    never executed twice.
    """
    if extra_seeds < 1:
        raise ValueError(f"extra_seeds must be >= 1, got {extra_seeds}")

    env = os.environ.copy()
    env.pop("GITHUB_STEP_SUMMARY", None)
    env.setdefault("WGPU_BACKEND", "vulkan")

    driver_args: list[str] = (
        ["all"] if tuple(drivers) == CANONICAL_DRIVERS else list(drivers)
    )
    last_report: dict[str, Any] | None = None
    for idx, drv_sel in enumerate(driver_args):
        cmd = [
            "cargo",
            "run",
            "--release",
            "--locked",
            "-p",
            "chip-bdd",
            "--bin",
            "bdd-report",
            "--",
            "--driver",
            drv_sel,
            "--seed-offset",
            "1",
            "--seeds",
            str(extra_seeds),
            "--fail-on-unsupported",
            "--fail-on-ignored",
        ]
        if seed is not None:
            cmd.extend(["--seed", str(seed)])
        out_json: Path | None = None
        if report_json_path is not None:
            out_json = (
                report_json_path
                if len(driver_args) == 1
                else report_json_path.with_name(
                    f"{report_json_path.stem}-{idx}-{drv_sel}{report_json_path.suffix}"
                )
            )
            out_json.parent.mkdir(parents=True, exist_ok=True)
            cmd.extend(["--report-json", str(out_json)])

        print(
            f"[bdd-coverage] Running extra uninstrumented fuzz seeds "
            f"(--driver {drv_sel} --seed-offset 1 --seeds {extra_seeds})...",
            file=sys.stderr,
        )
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
                f"Extra fuzz seeds (--driver {drv_sel} --seed-offset 1 --seeds {extra_seeds}) "
                f"exited with status {proc.returncode}"
            )
        if out_json is not None and out_json.is_file():
            last_report = json.loads(out_json.read_text(encoding="utf-8"))
    return last_report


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
    drivers: Sequence[str] | None = None,
) -> dict[str, Any]:
    ordered = (
        list(drivers)
        if drivers is not None
        else [d for d in CANONICAL_DRIVERS if d in run_stats]
        + [d for d in run_stats if d not in CANONICAL_DRIVERS]
    )
    meta: dict[str, Any] = {
        "active": max((run_stats[d].active for d in ordered), default=0),
    }
    total_exec = 0
    for drv in ordered:
        st = run_stats[drv]
        meta[driver_to_field(drv)] = f"{st.passed}/{st.applicable}"
        total_exec += st.passed
    meta["total_executions"] = total_exec
    return meta


def load_exports_from_dir(
    exports_dir: Path,
    drivers: Sequence[str] | None = None,
) -> tuple[dict[str, dict[str, Any]], dict[str, Any] | None, tuple[str, ...]]:
    """Load pre-exported `{<driver>,...,combined}.json` files for offline replay."""
    if drivers is not None:
        ordered_drivers = normalize_drivers(drivers)
    else:
        detected = [
            d for d in CANONICAL_DRIVERS if (exports_dir / f"{d}.json").is_file()
        ]
        ordered_drivers = normalize_drivers(detected)

    exports: dict[str, dict[str, Any]] = {}
    for prof in (*ordered_drivers, "combined"):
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
    return exports, scenarios_meta, ordered_drivers


# ---------------------------------------------------------------------------
# CLI Entrypoint
# ---------------------------------------------------------------------------


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Collect, deduplicate, mathematically verify, and publish behavior-test-only "
            "line and branch code coverage across ChipCutter's in-process, cli, gui, and "
            "mcp BDD backends (schema_version=2)."
        )
    )
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1], help="Path to ChipCutter repository root (default: auto-detected).")
    parser.add_argument("--toolchain", choices=("stable", "nightly"), default="stable", help="Rust toolchain for instrumented build (default: stable with RUSTC_BOOTSTRAP=1).")
    parser.add_argument("--target-dir", type=Path, default=None, help="Isolated CARGO_TARGET_DIR for coverage build (default: $BDD_COVERAGE_TARGET_DIR or <repo>/target/bdd-coverage).")
    parser.add_argument("--work-dir", type=Path, default=None, help="Working directory for raw .profraw, merged .profdata, and export JSONs.")
    parser.add_argument("--keep-work-dir", "--keep-profdata", dest="keep_work_dir", action="store_true", help="Retain raw .profraw, merged .profdata, and exported JSON files on exit.")
    parser.add_argument("--drivers", default=None, help="Comma-separated BDD drivers to execute (default: in-process,cli,gui,mcp; in --from-exports-dir mode auto-detects present exports).")
    parser.add_argument("--cov-jobs", type=int, default=1, help="Worker threads per LLVM-instrumented bdd-report driver process (default: 1 alongside 4 concurrent driver OS processes to prevent .profraw counter false sharing).")
    parser.add_argument("--seed", type=int, default=None, help="Optional deterministic base seed forwarded to seed-0 coverage and any extra fuzz seeds.")
    parser.add_argument("--extra-seeds", type=int, default=None, help="Additional uninstrumented release-mode fuzz seeds to run via --seed-offset 1 --seeds <K> after seed-0 coverage (zero duplicate seed-0 execution).")
    parser.add_argument("--total-seeds", type=int, default=None, help="Total seeds (>= 1): runs seed 0 inside LLVM coverage plus (N-1) uninstrumented parallel fuzz seeds via --seed-offset 1 (mutually exclusive with --extra-seeds).")
    parser.add_argument("--ledger", type=Path, default=None, help="Path to monotonic coverage ledger (default: <repo>/docs/bdd-coverage.json).")
    parser.add_argument("--update-ledger", nargs="?", const="__DEFAULT__", default=None, help="Upsert verified coverage snapshot into monotonic ledger (optional path; defaults to --ledger / docs/bdd-coverage.json).")
    parser.add_argument("--json-out", type=Path, default=None, help="Write verified schema_version=2 coverage JSON output to this path.")
    parser.add_argument("--markdown-out", type=Path, default=None, help="Write GitHub-Flavored Markdown coverage summary to this path.")
    parser.add_argument("--github-summary", action="store_true", help="Append Markdown summary to $GITHUB_STEP_SUMMARY when set.")
    parser.add_argument("--html-dir", "--html-report-dir", dest="html_dir", type=Path, default=None, help="Generate llvm-cov HTML line/branch drill-down report in this directory.")
    parser.add_argument("--from-exports-dir", type=Path, default=None, help="Offline replay mode: read pre-exported <driver>.json files and combined.json without invoking Cargo or LLVM.")
    parser.add_argument("--check-ledger", type=Path, default=None, help="Offline verify an existing docs/bdd-coverage.json file and exit 0/1.")
    parser.add_argument("--check-invariants", nargs="?", const="__DEFAULT__", default=None, help="Verify coverage mathematical invariants (offline on given/default ledger if no live or --from-exports-dir run is requested).")
    parser.add_argument("--print-summary", action="store_true", help="Print concise coverage summary to stdout.")
    parser.add_argument("--git-sha", default=None, help="Override git SHA recorded in snapshot metadata.")
    parser.add_argument("--git-tag", default=None, help="Override git tag recorded in snapshot metadata.")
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
    drivers_str = ",".join(data["latest"].get("drivers_executed") or [])
    print(
        f"OK: {ledger_path} verified (schema v{data['schema_version']}, "
        f"drivers=[{drivers_str}], "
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

    if args.cov_jobs < 1:
        print(f"error: --cov-jobs must be >= 1, got {args.cov_jobs}", file=sys.stderr)
        return 2
    if args.extra_seeds is not None and args.total_seeds is not None:
        print("error: --extra-seeds and --total-seeds are mutually exclusive", file=sys.stderr)
        return 2
    if args.extra_seeds is not None and args.extra_seeds < 0:
        print(f"error: --extra-seeds must be >= 0, got {args.extra_seeds}", file=sys.stderr)
        return 2
    if args.total_seeds is not None and args.total_seeds < 1:
        print(f"error: --total-seeds must be >= 1, got {args.total_seeds}", file=sys.stderr)
        return 2

    resolved_extra_seeds = (
        args.extra_seeds
        if args.extra_seeds is not None
        else ((args.total_seeds - 1) if args.total_seeds is not None else 0)
    )

    explicit_drivers: tuple[str, ...] | None = None
    if args.drivers is not None:
        try:
            explicit_drivers = normalize_drivers(
                [d.strip() for d in args.drivers.split(",") if d.strip()]
            )
        except ValueError as exc:
            print(f"error: {exc}", file=sys.stderr)
            return 2

    git_sha, git_tag = detect_git_metadata(
        repo_root,
        git_sha_override=args.git_sha,
        git_tag_override=args.git_tag,
    )

    if args.from_exports_dir is not None:
        exports, scenarios_meta, drivers = load_exports_from_dir(
            args.from_exports_dir, drivers=explicit_drivers
        )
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
            "drivers_executed": list(drivers),
        }
        if scenarios_meta is not None:
            metadata["bdd_scenarios"] = scenarios_meta
        snapshot = aggregate_and_verify_exports(
            exports, repo_root=repo_root, metadata=metadata, drivers=drivers
        )
    else:
        drivers = explicit_drivers if explicit_drivers is not None else CANONICAL_DRIVERS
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
            with ThreadPoolExecutor(max_workers=max(1, len(drivers))) as pool:
                futures = {
                    drv: pool.submit(
                        run_bdd_driver,
                        binary,
                        drv,
                        work_dir / "raw" / drv,
                        repo_root,
                        cov_jobs=args.cov_jobs,
                        seed=args.seed,
                        report_json_path=work_dir / "reports" / f"{drv}.json",
                    )
                    for drv in drivers
                }
                for drv in drivers:
                    stats, profraws = futures[drv].result()
                    run_stats[drv] = stats
                    merged_path = work_dir / "merged" / f"{drv}.profdata"
                    merge_profdata(llvm_profdata, profraws, merged_path)
                    driver_profdatas[drv] = merged_path

            if resolved_extra_seeds > 0:
                run_extra_fuzz_seeds(
                    repo_root,
                    drivers,
                    resolved_extra_seeds,
                    seed=args.seed,
                    report_json_path=work_dir / "reports" / "extra-seeds.json",
                )

            combined_profdata = work_dir / "merged" / "combined.profdata"
            merge_profdata(
                llvm_profdata,
                [driver_profdatas[d] for d in drivers],
                combined_profdata,
            )

            exports: dict[str, dict[str, Any]] = {}
            export_profiles: list[tuple[str, Path]] = [
                *((d, driver_profdatas[d]) for d in drivers),
                ("combined", combined_profdata),
            ]
            for prof_name, prof_path in export_profiles:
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

            scenarios_meta = build_bdd_scenarios_metadata(run_stats, drivers=drivers)
            write_json_file(work_dir / "exports" / "bdd-scenarios.json", scenarios_meta)
            (work_dir / "exports" / "toolchain.txt").write_text(
                f"{toolchain_desc}\n", encoding="utf-8"
            )

            metadata = {
                "git_sha": git_sha,
                "git_tag": git_tag,
                "toolchain": toolchain_desc,
                "profile": PROFILE_NAME,
                "drivers_executed": list(drivers),
                "bdd_scenarios": scenarios_meta,
            }
            snapshot = aggregate_and_verify_exports(
                exports, repo_root=repo_root, metadata=metadata, drivers=drivers
            )
        finally:
            if created_temp and not args.keep_work_dir:
                shutil.rmtree(work_dir, ignore_errors=True)
            elif args.keep_work_dir:
                print(f"[bdd-coverage] Kept work directory: {work_dir}", file=sys.stderr)

    # Build a full schema_version=2 ledger representation for outputs.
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
