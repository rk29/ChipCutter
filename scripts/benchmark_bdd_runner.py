#!/usr/bin/env python3
"""Reproducible empirical concurrency-vs-caching benchmark harness for `bdd-report`.

Builds release-mode `bdd-report` once (unless `--bdd-report` is provided) and runs a matrix
of worker thread counts (`1`, `2`, `4`, `8`) across all four prefix-cache concurrency modes
(`off`, `per-thread`, `prefix-partitioned`, `shared-arc`) on all selected UI drivers.

Captures per configuration:
- Per-driver and combined wall-clock seconds
- Speedup multiplier relative to `1t / per-thread`
- Cumulative `Given` / `When` / `Then` phase time percentage split from `[PROFILE]` output
- Combined scenario cache hit rate (%) and `Given`-step reuse rate (%)
- Exact child Peak RSS (MB) via `os.wait4` (`ru_maxrss`) or `/usr/bin/time -v`
- 100% pass/fail/NYS/applicable scoreboard parity vs. the `1t / per-thread` baseline
- Optional canonical `--trace-json` structural equivalence check

Outputs machine-readable JSON (`--json-out`), a copy-ready Markdown benchmark table
(`--markdown-out`), and a quantitative default recommendation per Phase 51 criteria.
"""

from __future__ import annotations

import argparse
import dataclasses
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

DRIVERS_ORDER: tuple[str, ...] = ("in-process", "cli", "gui", "mcp")
ALL_CACHE_MODES: tuple[str, ...] = (
    "off",
    "per-thread",
    "prefix-partitioned",
    "shared-arc",
)

SCOREBOARD_ROW_RE = re.compile(
    r"^\s*(in-process|cli|gui|mcp)\s+"
    r"(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*$"
)
TOTAL_ELAPSED_RE = re.compile(r"total elapsed\s+([0-9]+(?:\.[0-9]+)?)s")
DRIVER_ELAPSED_LINE_RE = re.compile(r"^\s*Driver elapsed:\s*(.+)$")
DRIVER_ELAPSED_ITEM_RE = re.compile(r"(in-process|cli|gui|mcp)=([0-9]+(?:\.[0-9]+)?)s")
CONCURRENCY_RE = re.compile(
    r"^\s*Concurrency:\s*jobs=(\d+),\s*cache-mode=([a-zA-Z0-9_-]+)\s*$"
)
PREFIX_CACHE_RE = re.compile(
    r"^\s*Prefix cache \[\s*(in-process|cli|gui|mcp)\s*\]:\s*"
    r"([0-9]+(?:\.[0-9]+)?)% scenario hit \((\d+)/(\d+)\),\s*"
    r"([0-9]+(?:\.[0-9]+)?)% Given steps reused \((\d+)/(\d+)\),\s*"
    r"(\d+) snapshots \((\d+) bypassed\)\s*$"
)
PROFILE_SUMMARY_RE = re.compile(
    r"^\[PROFILE\]\s+\[(in-process|cli|gui|mcp)\]\s+"
    r"total=([0-9]+(?:\.[0-9]+)?)s\s+\|\s+"
    r"(?:cpu=([0-9]+(?:\.[0-9]+)?)s\s+\|\s+)?"
    r"init=([0-9]+(?:\.[0-9]+)?)s\s+\|\s+"
    r"Given=([0-9]+(?:\.[0-9]+)?)s\s+\(([0-9]+(?:\.[0-9]+)?)%\)\s+\|\s+"
    r"When=([0-9]+(?:\.[0-9]+)?)s\s+\(([0-9]+(?:\.[0-9]+)?)%\)\s+\|\s+"
    r"Then=([0-9]+(?:\.[0-9]+)?)s\s+\(([0-9]+(?:\.[0-9]+)?)%\)\s*$"
)
TIME_V_MAX_RSS_RE = re.compile(r"Maximum resident set size \(kbytes\):\s*(\d+)")


@dataclass(frozen=True)
class MatrixPoint:
    jobs: int
    cache_mode: str


@dataclass(frozen=True)
class DriverScoreRow:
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


@dataclass(frozen=True)
class DriverCacheTelemetry:
    driver: str
    scenarios_with_hit: int
    scenarios_total: int
    given_steps_reused: int
    given_steps_total: int
    snapshots_stored: int
    snapshots_bypassed: int


@dataclass(frozen=True)
class DriverProfileTelemetry:
    driver: str
    wall_secs: float
    cpu_secs: float
    init_secs: float
    given_secs: float
    when_secs: float
    then_secs: float


@dataclass
class ParsedReportOutput:
    scoreboard: dict[str, DriverScoreRow] = field(default_factory=dict)
    driver_elapsed: dict[str, float] = field(default_factory=dict)
    combined_elapsed_secs: float | None = None
    jobs: int | None = None
    cache_mode: str | None = None
    cache_stats: dict[str, DriverCacheTelemetry] = field(default_factory=dict)
    profiles: dict[str, DriverProfileTelemetry] = field(default_factory=dict)


@dataclass
class BenchmarkCellResult:
    jobs: int
    cache_mode: str
    returncode: int
    driver_elapsed: dict[str, float]
    combined_wall_secs: float
    speedup_vs_baseline: float
    given_pct: float
    when_pct: float
    then_pct: float
    scenario_hit_pct: float
    given_reuse_pct: float
    snapshots_stored: int
    peak_rss_mb: float
    total_passed: int
    total_applicable: int
    total_failed: int
    total_unsupported: int
    total_ignored: int
    parity_ok: bool
    parity_note: str
    trace_parity_ok: bool | None = None
    scoreboard: dict[str, DriverScoreRow] = field(default_factory=dict)


@dataclass(frozen=True)
class SelectionDecision:
    winner: BenchmarkCellResult | None
    baseline_wall_secs: float
    baseline_rss_mb: float
    eligible_count: int
    rationale: str


def default_matrix_points(quick: bool = False) -> list[MatrixPoint]:
    """Return the benchmark matrix points specified in Phase 51 `p51-m3`."""
    if quick:
        return [
            MatrixPoint(1, "per-thread"),
            MatrixPoint(4, "prefix-partitioned"),
            MatrixPoint(4, "shared-arc"),
        ]
    points: list[MatrixPoint] = [
        MatrixPoint(1, "off"),
        MatrixPoint(1, "per-thread"),
    ]
    for jobs in (2, 4, 8):
        for mode in ALL_CACHE_MODES:
            points.append(MatrixPoint(jobs, mode))
    return points


def build_custom_matrix_points(
    jobs_list: list[int], cache_modes: list[str]
) -> list[MatrixPoint]:
    """Build a custom `(jobs, cache_mode)` matrix deduplicating single-thread equivalents."""
    points: list[MatrixPoint] = []
    for jobs in jobs_list:
        for mode in cache_modes:
            if jobs == 1 and mode in ("prefix-partitioned", "shared-arc"):
                continue
            points.append(MatrixPoint(jobs, mode))
    return points


def parse_time_v_peak_rss_mb(stderr_text: str) -> float | None:
    """Parse `/usr/bin/time -v` Maximum resident set size (kbytes) into MiB."""
    match = TIME_V_MAX_RSS_RE.search(stderr_text)
    if not match:
        return None
    return int(match.group(1)) / 1024.0


def rusage_maxrss_to_mb(ru_maxrss: int, platform: str = sys.platform) -> float:
    """Convert `os.wait4` `ru_maxrss` into MiB (KiB on Linux, bytes on macOS)."""
    if platform == "darwin":
        return ru_maxrss / (1024.0 * 1024.0)
    return ru_maxrss / 1024.0


def parse_bdd_report_output(stdout_text: str, stderr_text: str) -> ParsedReportOutput:
    """Parse scoreboard, elapsed times, cache telemetry, and `[PROFILE]` lines."""
    parsed = ParsedReportOutput()

    for line in stdout_text.splitlines():
        m_row = SCOREBOARD_ROW_RE.match(line)
        if m_row:
            row = DriverScoreRow(
                driver=m_row.group(1),
                total=int(m_row.group(2)),
                applicable=int(m_row.group(3)),
                supported=int(m_row.group(4)),
                passed=int(m_row.group(5)),
                failed=int(m_row.group(6)),
                ignored=int(m_row.group(7)),
                disabled=int(m_row.group(8)),
                unsupported=int(m_row.group(9)),
                not_applicable=int(m_row.group(10)),
            )
            parsed.scoreboard[row.driver] = row
            continue

        m_tot = TOTAL_ELAPSED_RE.search(line)
        if m_tot:
            parsed.combined_elapsed_secs = float(m_tot.group(1))
            continue

        m_conc = CONCURRENCY_RE.match(line)
        if m_conc:
            parsed.jobs = int(m_conc.group(1))
            parsed.cache_mode = m_conc.group(2)
            continue

        m_drv_line = DRIVER_ELAPSED_LINE_RE.match(line)
        if m_drv_line:
            for drv, secs in DRIVER_ELAPSED_ITEM_RE.findall(m_drv_line.group(1)):
                parsed.driver_elapsed[drv] = float(secs)
            continue

        m_cache = PREFIX_CACHE_RE.match(line)
        if m_cache:
            drv = m_cache.group(1)
            parsed.cache_stats[drv] = DriverCacheTelemetry(
                driver=drv,
                scenarios_with_hit=int(m_cache.group(3)),
                scenarios_total=int(m_cache.group(4)),
                given_steps_reused=int(m_cache.group(6)),
                given_steps_total=int(m_cache.group(7)),
                snapshots_stored=int(m_cache.group(8)),
                snapshots_bypassed=int(m_cache.group(9)),
            )

    for line in stderr_text.splitlines():
        m_prof = PROFILE_SUMMARY_RE.match(line.strip())
        if m_prof:
            drv = m_prof.group(1)
            wall = float(m_prof.group(2))
            init_s = float(m_prof.group(4))
            given_s = float(m_prof.group(5))
            when_s = float(m_prof.group(7))
            then_s = float(m_prof.group(9))
            cpu_s = (
                float(m_prof.group(3))
                if m_prof.group(3) is not None
                else (init_s + given_s + when_s + then_s)
            )
            parsed.profiles[drv] = DriverProfileTelemetry(
                driver=drv,
                wall_secs=wall,
                cpu_secs=cpu_s,
                init_secs=init_s,
                given_secs=given_s,
                when_secs=when_s,
                then_secs=then_s,
            )
            parsed.driver_elapsed.setdefault(drv, wall)

    return parsed


def compute_phase_split(
    profiles: dict[str, DriverProfileTelemetry],
) -> tuple[float, float, float]:
    """Compute aggregate `(given_pct, when_pct, then_pct)` across all profiled drivers."""
    init_s = sum(p.init_secs for p in profiles.values())
    given_s = sum(p.given_secs for p in profiles.values())
    when_s = sum(p.when_secs for p in profiles.values())
    then_s = sum(p.then_secs for p in profiles.values())
    denom = init_s + given_s + when_s + then_s
    if denom <= 0.0:
        return (0.0, 0.0, 0.0)
    return (
        given_s * 100.0 / denom,
        when_s * 100.0 / denom,
        then_s * 100.0 / denom,
    )


def compute_combined_cache_rates(
    cache_stats: dict[str, DriverCacheTelemetry],
) -> tuple[float, float, int]:
    """Return `(scenario_hit_pct, given_reuse_pct, snapshots_stored)` across drivers."""
    sc_hit = sum(c.scenarios_with_hit for c in cache_stats.values())
    sc_tot = sum(c.scenarios_total for c in cache_stats.values())
    g_reused = sum(c.given_steps_reused for c in cache_stats.values())
    g_tot = sum(c.given_steps_total for c in cache_stats.values())
    snaps = sum(c.snapshots_stored for c in cache_stats.values())
    sc_pct = (sc_hit * 100.0 / sc_tot) if sc_tot > 0 else 0.0
    g_pct = (g_reused * 100.0 / g_tot) if g_tot > 0 else 0.0
    return (sc_pct, g_pct, snaps)


def check_scoreboard_parity(
    candidate: dict[str, DriverScoreRow],
    baseline: dict[str, DriverScoreRow],
) -> tuple[bool, str]:
    """Verify exact per-driver scoreboard parity against the `1t / per-thread` reference."""
    if not baseline:
        return (False, "missing baseline")
    if set(candidate.keys()) != set(baseline.keys()):
        return (
            False,
            f"drivers mismatch: got {sorted(candidate.keys())}, expected {sorted(baseline.keys())}",
        )
    diffs: list[str] = []
    for drv in sorted(baseline.keys()):
        c = candidate[drv]
        b = baseline[drv]
        if c != b:
            diffs.append(
                f"{drv} (pass {c.passed}/{c.applicable} fail {c.failed} nys {c.unsupported} "
                f"vs baseline pass {b.passed}/{b.applicable} fail {b.failed} nys {b.unsupported})"
            )
    if diffs:
        return (False, "MISMATCH: " + "; ".join(diffs))
    passed_sum = sum(r.passed for r in candidate.values())
    applicable_sum = sum(r.applicable for r in candidate.values())
    return (True, f"{passed_sum:,}/{applicable_sum:,}")


def check_trace_structural_parity(
    candidate_traces: list[dict[str, Any]],
    baseline_traces: list[dict[str, Any]],
) -> tuple[bool, str]:
    """Compare canonical `(driver, scenario_id, iteration, outcome)` ordering of traces."""
    cand_keys = [
        (t.get("driver"), t.get("scenario_id"), t.get("iteration"), t.get("outcome"))
        for t in candidate_traces
    ]
    base_keys = [
        (t.get("driver"), t.get("scenario_id"), t.get("iteration"), t.get("outcome"))
        for t in baseline_traces
    ]
    if cand_keys != base_keys:
        return (
            False,
            f"trace sequence diverged (got {len(cand_keys)} records vs baseline {len(base_keys)})",
        )
    return (True, f"{len(cand_keys)} traces identical")


def select_recommended_config(
    results: list[BenchmarkCellResult],
    *,
    max_rss_multiplier: float = 2.5,
    max_rss_mb_ceiling: float = 4096.0,
    wall_tie_tolerance: float = 0.03,
    disqualified: set[tuple[int, str]] | None = None,
) -> SelectionDecision:
    """Apply Phase 51 `p51-m3` quantitative default selection criteria."""
    baseline = next(
        (r for r in results if r.jobs == 1 and r.cache_mode == "per-thread"),
        None,
    )
    if baseline is None:
        return SelectionDecision(
            winner=None,
            baseline_wall_secs=0.0,
            baseline_rss_mb=0.0,
            eligible_count=0,
            rationale="Missing required `1t / per-thread` baseline measurement.",
        )

    excluded = disqualified or set()
    rss_limit = min(baseline.peak_rss_mb * max_rss_multiplier, max_rss_mb_ceiling)
    eligible = [
        r
        for r in results
        if (r.jobs, r.cache_mode) not in excluded
        and r.returncode == 0
        and r.parity_ok
        and r.total_failed == 0
        and r.total_unsupported == 0
        and (r.trace_parity_ok is not False)
        and r.peak_rss_mb <= rss_limit
    ]

    if not eligible:
        return SelectionDecision(
            winner=None,
            baseline_wall_secs=baseline.combined_wall_secs,
            baseline_rss_mb=baseline.peak_rss_mb,
            eligible_count=0,
            rationale=(
                f"No configuration satisfied 100% parity and RSS <= {rss_limit:.1f} MB "
                f"(2.5x baseline {baseline.peak_rss_mb:.1f} MB, ceiling {max_rss_mb_ceiling:.0f} MB)."
            ),
        )

    fastest_wall = min(r.combined_wall_secs for r in eligible)
    threshold_wall = fastest_wall * (1.0 + wall_tie_tolerance)
    near_fastest = [r for r in eligible if r.combined_wall_secs <= threshold_wall]

    # Tie-break within 3% wall-clock band: higher Given-step reuse % (1% quantization so
    # sub-percent noise yields to lower Peak RSS), then lower Peak RSS, then faster wall time,
    # then fewer workers.
    winner = min(
        near_fastest,
        key=lambda r: (
            -round(r.given_reuse_pct),
            round(r.peak_rss_mb, 1),
            r.combined_wall_secs,
            r.jobs,
        ),
    )

    speedup = (
        baseline.combined_wall_secs / winner.combined_wall_secs
        if winner.combined_wall_secs > 0.0
        else 0.0
    )
    rationale = (
        f"Selected `--jobs {winner.jobs} --cache-mode {winner.cache_mode}`: "
        f"{winner.combined_wall_secs:.2f}s ({speedup:.2f}x vs 1t/per-thread "
        f"{baseline.combined_wall_secs:.2f}s), Given reuse {winner.given_reuse_pct:.1f}%, "
        f"Peak RSS {winner.peak_rss_mb:.1f} MB (limit {rss_limit:.1f} MB), "
        f"parity {winner.parity_note} ({len(near_fastest)} candidate(s) within "
        f"{wall_tie_tolerance * 100:.0f}% of fastest {fastest_wall:.2f}s)."
    )
    return SelectionDecision(
        winner=winner,
        baseline_wall_secs=baseline.combined_wall_secs,
        baseline_rss_mb=baseline.peak_rss_mb,
        eligible_count=len(eligible),
        rationale=rationale,
    )


def format_markdown_report(
    results: list[BenchmarkCellResult],
    decision: SelectionDecision,
) -> str:
    """Render a copy-ready Markdown benchmark table matching `000-overview.md`."""
    lines = [
        "| Workers (`--jobs`) | Cache Mode (`--cache-mode`) | `in-process` (s) | `cli` (s) | `gui` (s) | `mcp` (s) | Combined Wall (s) | Speedup vs. `1t/per-thread` | `Given` / `When` Split | Scenario Hit % / `Given` Reuse % | Peak RSS (MB) | Parity vs. `1t` |",
        "| :---: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :---: | :---: | ---: | :---: |",
    ]
    for r in results:
        ip_s = f"{r.driver_elapsed.get('in-process', 0.0):.2f}"
        cli_s = f"{r.driver_elapsed.get('cli', 0.0):.2f}"
        gui_s = f"{r.driver_elapsed.get('gui', 0.0):.2f}"
        mcp_s = f"{r.driver_elapsed.get('mcp', 0.0):.2f}"
        split = f"{r.given_pct:.1f}% / {r.when_pct:.1f}%"
        cache_col = f"{r.scenario_hit_pct:.1f}% / {r.given_reuse_pct:.1f}%"
        parity_col = (
            "Baseline"
            if r.jobs == 1 and r.cache_mode == "per-thread" and r.parity_ok
            else r.parity_note
        )
        lines.append(
            f"| `{r.jobs}` | `{r.cache_mode}` | {ip_s} | {cli_s} | {gui_s} | {mcp_s} | "
            f"{r.combined_wall_secs:.2f} | `{r.speedup_vs_baseline:.2f}×` | {split} | "
            f"{cache_col} | {r.peak_rss_mb:.1f} | {parity_col} |"
        )
    lines.append("")
    lines.append(f"**Recommendation:** {decision.rationale}")
    return "\n".join(lines) + "\n"


def resolve_bdd_report_binary(repo_root: Path, explicit_bin: Path | None) -> Path:
    """Build or locate release-mode `bdd-report` binary."""
    if explicit_bin is not None:
        if not explicit_bin.is_file():
            raise FileNotFoundError(f"--bdd-report binary not found: {explicit_bin}")
        return explicit_bin

    env = os.environ.copy()
    target_dir = Path(env.get("CARGO_TARGET_DIR", str(repo_root / "target")))
    cmd = [
        "cargo",
        "build",
        "--release",
        "--locked",
        "-p",
        "chip-bdd",
        "--bin",
        "bdd-report",
    ]
    print(f"[bench] Building release bdd-report: {' '.join(cmd)}", file=sys.stderr)
    subprocess.run(cmd, cwd=repo_root, env=env, check=True)
    exe_suffix = ".exe" if os.name == "nt" else ""
    binary = target_dir / "release" / f"bdd-report{exe_suffix}"
    if not binary.is_file():
        raise FileNotFoundError(f"Expected built binary at {binary}")
    return binary


def run_single_configuration(
    binary: Path,
    repo_root: Path,
    point: MatrixPoint,
    *,
    driver_arg: str,
    seed: int,
    rayon_threads: int | None,
    trace_json_path: Path | None,
) -> tuple[int, str, str, float, float]:
    """Execute one `bdd-report` configuration and measure wall time + exact Peak RSS (MB)."""
    cmd = [
        str(binary),
        "--driver",
        driver_arg,
        "--jobs",
        str(point.jobs),
        "--cache-mode",
        point.cache_mode,
        "--fail-on-unsupported",
        "--fail-on-ignored",
    ]
    if trace_json_path is not None:
        cmd.extend(["--trace-json", str(trace_json_path)])

    env = os.environ.copy()
    env.pop("GITHUB_STEP_SUMMARY", None)
    env["CHIP_BDD_SEED"] = str(seed)
    env["CHIP_BDD_SEEDS"] = "1"
    env["CHIP_BDD_PROFILE"] = "1"
    env.setdefault("WGPU_BACKEND", "vulkan")
    if rayon_threads is not None:
        env["RAYON_NUM_THREADS"] = str(rayon_threads)

    time_bin = shutil.which("/usr/bin/time")
    use_time_v = time_bin is not None
    actual_cmd = [time_bin, "-v", *cmd] if use_time_v and time_bin else cmd

    t0 = time.monotonic()
    with (
        tempfile.TemporaryFile(mode="w+b") as out_f,
        tempfile.TemporaryFile(mode="w+b") as err_f,
    ):
        proc = subprocess.Popen(
            actual_cmd,
            cwd=repo_root,
            env=env,
            stdout=out_f,
            stderr=err_f,
        )
        if hasattr(os, "wait4"):
            _, wait_status, rusage = os.wait4(proc.pid, 0)
            returncode = os.waitstatus_to_exitcode(wait_status)
            wait4_rss_mb = rusage_maxrss_to_mb(rusage.ru_maxrss)
        else:
            returncode = proc.wait()
            wait4_rss_mb = 0.0
        wall_secs = time.monotonic() - t0
        out_f.seek(0)
        err_f.seek(0)
        stdout_text = out_f.read().decode("utf-8", errors="replace")
        stderr_text = err_f.read().decode("utf-8", errors="replace")

    time_v_rss = parse_time_v_peak_rss_mb(stderr_text) if use_time_v else None
    peak_rss_mb = time_v_rss if time_v_rss is not None else wait4_rss_mb
    return (returncode, stdout_text, stderr_text, wall_secs, peak_rss_mb)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Empirically benchmark parallel `bdd-report` concurrency vs. prefix caching."
    )
    parser.add_argument(
        "--bdd-report",
        type=Path,
        default=None,
        help="Optional pre-built release `bdd-report` executable.",
    )
    parser.add_argument(
        "--drivers",
        default="all",
        help="Driver selection passed to `--driver` (default: `all`).",
    )
    parser.add_argument(
        "--seed",
        type=int,
        default=0,
        help="Deterministic `CHIP_BDD_SEED` value (default: 0).",
    )
    parser.add_argument(
        "--quick",
        action="store_true",
        help="Run a quick 3-point smoke subset (1t/per-thread, 4t/prefix-partitioned, 4t/shared-arc).",
    )
    parser.add_argument(
        "--jobs-list",
        default=None,
        help="Optional comma-separated job counts (e.g. `1,2,4,8`).",
    )
    parser.add_argument(
        "--cache-modes",
        default=None,
        help="Optional comma-separated cache modes (e.g. `off,per-thread,prefix-partitioned,shared-arc`).",
    )
    parser.add_argument(
        "--rayon-threads",
        type=int,
        default=None,
        help="Optional `RAYON_NUM_THREADS` cap applied to every benchmarked run.",
    )
    parser.add_argument(
        "--verify-traces",
        action="store_true",
        help="Capture `--trace-json` and verify canonical trace sequence parity vs. `1t/per-thread`.",
    )
    parser.add_argument(
        "--verify-winner-repeats",
        type=int,
        default=0,
        help="Run the recommended winner N extra consecutive times to verify zero flakiness.",
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Optional path to write full machine-readable JSON benchmark output.",
    )
    parser.add_argument(
        "--markdown-out",
        type=Path,
        default=None,
        help="Optional path to write the copy-ready Markdown benchmark table.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    repo_root = Path(__file__).resolve().parent.parent
    binary = resolve_bdd_report_binary(repo_root, args.bdd_report)

    if args.jobs_list or args.cache_modes:
        jobs_list = (
            [int(x.strip()) for x in args.jobs_list.split(",") if x.strip()]
            if args.jobs_list
            else [1, 2, 4, 8]
        )
        modes = (
            [x.strip() for x in args.cache_modes.split(",") if x.strip()]
            if args.cache_modes
            else list(ALL_CACHE_MODES)
        )
        points = build_custom_matrix_points(jobs_list, modes)
    else:
        points = default_matrix_points(quick=args.quick)

    raw_runs: list[
        tuple[MatrixPoint, int, ParsedReportOutput, float, float, list[dict[str, Any]] | None]
    ] = []

    with tempfile.TemporaryDirectory(prefix="p51_bench_traces_") as tmp_dir:
        tmp_path = Path(tmp_dir)
        for idx, pt in enumerate(points, start=1):
            print(
                f"[bench] ({idx}/{len(points)}) Running --driver {args.drivers} "
                f"--jobs {pt.jobs} --cache-mode {pt.cache_mode}...",
                file=sys.stderr,
                flush=True,
            )
            trace_file = (
                tmp_path / f"trace_{pt.jobs}_{pt.cache_mode}.json"
                if args.verify_traces
                else None
            )
            rc, stdout_text, stderr_text, wall_secs, peak_rss_mb = run_single_configuration(
                binary,
                repo_root,
                pt,
                driver_arg=args.drivers,
                seed=args.seed,
                rayon_threads=args.rayon_threads,
                trace_json_path=trace_file,
            )
            parsed = parse_bdd_report_output(stdout_text, stderr_text)
            traces_payload: list[dict[str, Any]] | None = None
            if trace_file is not None and trace_file.is_file():
                traces_payload = json.loads(trace_file.read_text(encoding="utf-8"))
            reported_wall = (
                parsed.combined_elapsed_secs
                if parsed.combined_elapsed_secs is not None
                else wall_secs
            )
            print(
                f"[bench]   -> rc={rc} wall={reported_wall:.2f}s rss={peak_rss_mb:.1f}MB "
                f"drivers={parsed.driver_elapsed}",
                file=sys.stderr,
                flush=True,
            )
            raw_runs.append((pt, rc, parsed, reported_wall, peak_rss_mb, traces_payload))

    # Locate 1t/per-thread baseline (fall back to first run if custom subset omitted it)
    baseline_entry = next(
        (r for r in raw_runs if r[0].jobs == 1 and r[0].cache_mode == "per-thread"),
        raw_runs[0] if raw_runs else None,
    )
    baseline_scoreboard = baseline_entry[2].scoreboard if baseline_entry else {}
    baseline_wall = baseline_entry[3] if baseline_entry else 1.0
    baseline_traces = baseline_entry[5] if baseline_entry else None

    results: list[BenchmarkCellResult] = []
    for pt, rc, parsed, wall_secs, peak_rss_mb, traces_payload in raw_runs:
        given_pct, when_pct, then_pct = compute_phase_split(parsed.profiles)
        sc_hit_pct, given_reuse_pct, snaps = compute_combined_cache_rates(parsed.cache_stats)
        parity_ok, parity_note = check_scoreboard_parity(parsed.scoreboard, baseline_scoreboard)
        trace_ok: bool | None = None
        if args.verify_traces and baseline_traces is not None and traces_payload is not None:
            trace_ok, trace_note = check_trace_structural_parity(
                traces_payload, baseline_traces
            )
            if not trace_ok:
                parity_ok = False
                parity_note = trace_note

        speedup = (baseline_wall / wall_secs) if wall_secs > 0.0 else 0.0
        results.append(
            BenchmarkCellResult(
                jobs=pt.jobs,
                cache_mode=pt.cache_mode,
                returncode=rc,
                driver_elapsed=dict(parsed.driver_elapsed),
                combined_wall_secs=wall_secs,
                speedup_vs_baseline=speedup,
                given_pct=given_pct,
                when_pct=when_pct,
                then_pct=then_pct,
                scenario_hit_pct=sc_hit_pct,
                given_reuse_pct=given_reuse_pct,
                snapshots_stored=snaps,
                peak_rss_mb=peak_rss_mb,
                total_passed=sum(r.passed for r in parsed.scoreboard.values()),
                total_applicable=sum(r.applicable for r in parsed.scoreboard.values()),
                total_failed=sum(r.failed for r in parsed.scoreboard.values()),
                total_unsupported=sum(r.unsupported for r in parsed.scoreboard.values()),
                total_ignored=sum(r.ignored for r in parsed.scoreboard.values()),
                parity_ok=parity_ok,
                parity_note=parity_note,
                trace_parity_ok=trace_ok,
                scoreboard=dict(parsed.scoreboard),
            )
        )

    disqualified: set[tuple[int, str]] = set()
    decision = select_recommended_config(results, disqualified=disqualified)

    repeat_checks: list[dict[str, Any]] = []
    rss_limit = min(decision.baseline_rss_mb * 2.5, 4096.0) if decision.baseline_rss_mb > 0 else 4096.0
    while args.verify_winner_repeats > 0 and decision.winner is not None:
        win_pt = MatrixPoint(decision.winner.jobs, decision.winner.cache_mode)
        candidate_ok = True
        for rep_idx in range(1, args.verify_winner_repeats + 1):
            print(
                f"[bench] Winner stability check {rep_idx}/{args.verify_winner_repeats}: "
                f"--jobs {win_pt.jobs} --cache-mode {win_pt.cache_mode}...",
                file=sys.stderr,
                flush=True,
            )
            rc, stdout_text, stderr_text, wall_secs, peak_rss_mb = run_single_configuration(
                binary,
                repo_root,
                win_pt,
                driver_arg=args.drivers,
                seed=args.seed,
                rayon_threads=args.rayon_threads,
                trace_json_path=None,
            )
            parsed = parse_bdd_report_output(stdout_text, stderr_text)
            parity_ok, parity_note = check_scoreboard_parity(
                parsed.scoreboard, baseline_scoreboard
            )
            rss_ok = peak_rss_mb <= rss_limit
            repeat_checks.append(
                {
                    "jobs": win_pt.jobs,
                    "cache_mode": win_pt.cache_mode,
                    "repeat": rep_idx,
                    "returncode": rc,
                    "wall_secs": parsed.combined_elapsed_secs or wall_secs,
                    "peak_rss_mb": peak_rss_mb,
                    "rss_ok": rss_ok,
                    "parity_ok": parity_ok,
                    "parity_note": parity_note,
                }
            )
            if rc != 0 or not parity_ok or not rss_ok:
                candidate_ok = False
                break
        if candidate_ok:
            break
        disqualified.add((win_pt.jobs, win_pt.cache_mode))
        decision = select_recommended_config(results, disqualified=disqualified)

    markdown = format_markdown_report(results, decision)
    print(markdown)

    if args.markdown_out is not None:
        args.markdown_out.parent.mkdir(parents=True, exist_ok=True)
        args.markdown_out.write_text(markdown, encoding="utf-8")

    if args.json_out is not None:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        payload = {
            "seed": args.seed,
            "drivers": args.drivers,
            "rayon_threads": args.rayon_threads,
            "results": [dataclasses.asdict(r) for r in results],
            "decision": {
                "winner_jobs": decision.winner.jobs if decision.winner else None,
                "winner_cache_mode": (
                    decision.winner.cache_mode if decision.winner else None
                ),
                "baseline_wall_secs": decision.baseline_wall_secs,
                "baseline_rss_mb": decision.baseline_rss_mb,
                "eligible_count": decision.eligible_count,
                "rationale": decision.rationale,
            },
            "winner_repeat_checks": repeat_checks,
        }
        args.json_out.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")

    all_ok = all(r.returncode == 0 and r.parity_ok for r in results) and all(
        c["returncode"] == 0 and c["parity_ok"] for c in repeat_checks
    )
    return 0 if all_ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
