#!/usr/bin/env python3
"""Unit tests for `scripts/benchmark_bdd_runner.py`."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import benchmark_bdd_runner as bench  # noqa: E402


SAMPLE_STDOUT = """
===============================================================================================================
  ChipCutter BDD Multi-Driver Behavior Report — PASS
===============================================================================================================
  Driver       Total Applicable  Supported  Passed  Failed  Ignored  Disabled  Not Yet Supported  Not Applicable
  in-process    1368       1066       1066    1066       0        0         0                  0             302
  cli           1368        853        853     853       0        0         0                  0             515
  gui           1368       1099       1099    1099       0        0         0                  0             269
  mcp           1368        770        770     770       0        0         0                  0             598
---------------------------------------------------------------------------------------------------------------
  Seed / Iterations: CHIP_BDD_SEED=0 (x1), total elapsed 24.50s
  Concurrency:       jobs=4, cache-mode=prefix-partitioned
  Driver elapsed:    in-process=5.20s, cli=6.10s, gui=9.80s, mcp=3.40s
  Prefix cache [in-process]: 76.2% scenario hit (812/1066), 69.5% Given steps reused (2085/3000), 190 snapshots (3 bypassed)
  Prefix cache [cli       ]: 71.0% scenario hit (606/853), 65.0% Given steps reused (1300/2000), 150 snapshots (2 bypassed)
  Prefix cache [gui       ]: 80.1% scenario hit (880/1099), 74.0% Given steps reused (2220/3000), 210 snapshots (4 bypassed)
  Prefix cache [mcp       ]: 68.8% scenario hit (530/770), 60.0% Given steps reused (1200/2000), 120 snapshots (1 bypassed)
===============================================================================================================
"""

SAMPLE_STDERR = """
[PROFILE] [in-process] total=5.20s | cpu=19.00s | init=1.00s | Given=6.00s (31.6%) | When=10.00s (52.6%) | Then=2.00s (10.5%)
[PROFILE] [cli] total=6.10s | cpu=21.00s | init=1.00s | Given=7.00s (33.3%) | When=11.00s (52.4%) | Then=2.00s (9.5%)
[PROFILE] [gui] total=9.80s | cpu=32.00s | init=2.00s | Given=10.00s (31.3%) | When=17.00s (53.1%) | Then=3.00s (9.4%)
[PROFILE] [mcp] total=3.40s | cpu=12.00s | init=1.00s | Given=4.00s (33.3%) | When=6.00s (50.0%) | Then=1.00s (8.3%)
\tCommand being timed: "bdd-report --driver all"
\tMaximum resident set size (kbytes): 614400
"""


def _make_cell(
    *,
    jobs: int,
    cache_mode: str,
    wall: float,
    given_reuse: float,
    rss_mb: float,
    parity_ok: bool = True,
    returncode: int = 0,
    failed: int = 0,
    unsupported: int = 0,
    trace_parity_ok: bool | None = None,
) -> bench.BenchmarkCellResult:
    return bench.BenchmarkCellResult(
        jobs=jobs,
        cache_mode=cache_mode,
        returncode=returncode,
        driver_elapsed={"in-process": wall * 0.25, "cli": wall * 0.25, "gui": wall * 0.35, "mcp": wall * 0.15},
        combined_wall_secs=wall,
        speedup_vs_baseline=100.0 / wall if wall > 0 else 0.0,
        given_pct=32.0,
        when_pct=52.0,
        then_pct=10.0,
        scenario_hit_pct=given_reuse + 4.0,
        given_reuse_pct=given_reuse,
        snapshots_stored=500,
        peak_rss_mb=rss_mb,
        total_passed=3788 - failed,
        total_applicable=3788,
        total_failed=failed,
        total_unsupported=unsupported,
        total_ignored=0,
        parity_ok=parity_ok,
        parity_note="3,788/3,788" if parity_ok else "MISMATCH",
        trace_parity_ok=trace_parity_ok,
    )


class TestBenchmarkBddRunner(unittest.TestCase):
    def test_default_matrix_has_14_configurations(self) -> None:
        pts = bench.default_matrix_points(quick=False)
        self.assertEqual(len(pts), 14)
        self.assertEqual(pts[0], bench.MatrixPoint(1, "off"))
        self.assertEqual(pts[1], bench.MatrixPoint(1, "per-thread"))
        self.assertEqual(pts[-1], bench.MatrixPoint(8, "shared-arc"))

        quick_pts = bench.default_matrix_points(quick=True)
        self.assertEqual(len(quick_pts), 3)

    def test_parse_bdd_report_output_and_metrics(self) -> None:
        parsed = bench.parse_bdd_report_output(SAMPLE_STDOUT, SAMPLE_STDERR)
        self.assertEqual(parsed.jobs, 4)
        self.assertEqual(parsed.cache_mode, "prefix-partitioned")
        self.assertAlmostEqual(parsed.combined_elapsed_secs or 0.0, 24.50, places=2)
        self.assertEqual(set(parsed.scoreboard.keys()), set(bench.DRIVERS_ORDER))
        self.assertEqual(sum(r.passed for r in parsed.scoreboard.values()), 3788)
        self.assertAlmostEqual(parsed.driver_elapsed["gui"], 9.80, places=2)

        given_pct, when_pct, then_pct = bench.compute_phase_split(parsed.profiles)
        # total phase = 1+6+10+2 + 1+7+11+2 + 2+10+17+3 + 1+4+6+1 = 84.0s
        # given = 27.0s -> 32.14%, when = 44.0s -> 52.38%, then = 8.0s -> 9.52%
        self.assertAlmostEqual(given_pct, 27.0 * 100.0 / 84.0, places=2)
        self.assertAlmostEqual(when_pct, 44.0 * 100.0 / 84.0, places=2)
        self.assertAlmostEqual(then_pct, 8.0 * 100.0 / 84.0, places=2)

        sc_hit, g_reuse, snaps = bench.compute_combined_cache_rates(parsed.cache_stats)
        self.assertAlmostEqual(sc_hit, (812 + 606 + 880 + 530) * 100.0 / 3788, places=2)
        self.assertAlmostEqual(g_reuse, (2085 + 1300 + 2220 + 1200) * 100.0 / 10000, places=2)
        self.assertEqual(snaps, 190 + 150 + 210 + 120)

        rss = bench.parse_time_v_peak_rss_mb(SAMPLE_STDERR)
        self.assertAlmostEqual(rss or 0.0, 600.0, places=1)
        self.assertAlmostEqual(bench.rusage_maxrss_to_mb(512 * 1024, "linux"), 512.0, places=1)
        self.assertAlmostEqual(
            bench.rusage_maxrss_to_mb(512 * 1024 * 1024, "darwin"), 512.0, places=1
        )

    def test_parity_validation_detects_mismatches_and_traces(self) -> None:
        parsed = bench.parse_bdd_report_output(SAMPLE_STDOUT, SAMPLE_STDERR)
        ok, note = bench.check_scoreboard_parity(parsed.scoreboard, parsed.scoreboard)
        self.assertTrue(ok)
        self.assertEqual(note, "3,788/3,788")

        broken = dict(parsed.scoreboard)
        orig_cli = broken["cli"]
        broken["cli"] = bench.DriverScoreRow(
            driver=orig_cli.driver,
            total=orig_cli.total,
            applicable=orig_cli.applicable,
            supported=orig_cli.supported,
            passed=orig_cli.passed - 1,
            failed=1,
            ignored=0,
            disabled=0,
            unsupported=0,
            not_applicable=orig_cli.not_applicable,
        )
        ok_bad, note_bad = bench.check_scoreboard_parity(broken, parsed.scoreboard)
        self.assertFalse(ok_bad)
        self.assertIn("MISMATCH", note_bad)

        t_a = [
            {"driver": "in-process", "scenario_id": "a", "iteration": 0, "outcome": "passed"},
            {"driver": "in-process", "scenario_id": "b", "iteration": 0, "outcome": "passed"},
        ]
        t_b = list(reversed(t_a))
        self.assertTrue(bench.check_trace_structural_parity(t_a, t_a)[0])
        self.assertFalse(bench.check_trace_structural_parity(t_b, t_a)[0])

    def test_selection_tie_breaker_prefers_higher_cache_reuse_within_3pct(self) -> None:
        results = [
            _make_cell(jobs=1, cache_mode="per-thread", wall=100.0, given_reuse=72.0, rss_mb=400.0),
            # Fastest raw wall time (30.0s), but low Given reuse (0%)
            _make_cell(jobs=4, cache_mode="off", wall=30.0, given_reuse=0.0, rss_mb=500.0),
            # Within 3% of 30.0s (30.7s <= 30.9s) and high Given reuse (71.5%) -> MUST WIN
            _make_cell(
                jobs=4,
                cache_mode="prefix-partitioned",
                wall=30.7,
                given_reuse=71.5,
                rss_mb=540.0,
            ),
            # Exceeds 2.5x RSS ceiling (400 * 2.5 = 1000 MB) -> MUST BE EXCLUDED
            _make_cell(jobs=8, cache_mode="shared-arc", wall=22.0, given_reuse=72.0, rss_mb=1200.0),
        ]
        decision = bench.select_recommended_config(results)
        self.assertIsNotNone(decision.winner)
        assert decision.winner is not None
        self.assertEqual(decision.winner.jobs, 4)
        self.assertEqual(decision.winner.cache_mode, "prefix-partitioned")

        md = bench.format_markdown_report(results, decision)
        self.assertIn("| `4` | `prefix-partitioned` |", md)
        self.assertIn("Baseline", md)
        self.assertIn("**Recommendation:**", md)

    def test_selection_excludes_failed_parity_and_trace_divergence(self) -> None:
        results = [
            _make_cell(jobs=1, cache_mode="per-thread", wall=100.0, given_reuse=70.0, rss_mb=400.0),
            _make_cell(
                jobs=4,
                cache_mode="shared-arc",
                wall=25.0,
                given_reuse=70.0,
                rss_mb=500.0,
                parity_ok=False,
            ),
            _make_cell(
                jobs=4,
                cache_mode="prefix-partitioned",
                wall=26.0,
                given_reuse=69.5,
                rss_mb=500.0,
                trace_parity_ok=False,
            ),
            _make_cell(
                jobs=2,
                cache_mode="prefix-partitioned",
                wall=52.0,
                given_reuse=70.0,
                rss_mb=450.0,
            ),
        ]
        decision = bench.select_recommended_config(results)
        self.assertIsNotNone(decision.winner)
        assert decision.winner is not None
        self.assertEqual(decision.winner.jobs, 2)
        self.assertEqual(decision.winner.cache_mode, "prefix-partitioned")

    def test_selection_respects_disqualified_flaky_candidates(self) -> None:
        results = [
            _make_cell(jobs=1, cache_mode="per-thread", wall=1195.86, given_reuse=40.8, rss_mb=2225.2),
            _make_cell(jobs=4, cache_mode="per-thread", wall=552.86, given_reuse=33.9, rss_mb=3981.5),
            _make_cell(
                jobs=4,
                cache_mode="prefix-partitioned",
                wall=576.51,
                given_reuse=40.7,
                rss_mb=3569.5,
            ),
            _make_cell(jobs=4, cache_mode="shared-arc", wall=573.83, given_reuse=40.8, rss_mb=4023.5),
        ]
        # When 4t/per-thread is disqualified after failing repeat stability / RSS checks,
        # 4t/prefix-partitioned (40.7% reuse, 3569.5 MB) and 4t/shared-arc (40.8%, 4023.5 MB)
        # are within 3% wall-clock and 1% reuse; lower Peak RSS selects 4t/prefix-partitioned.
        dec_no_pt = bench.select_recommended_config(results, disqualified={(4, "per-thread")})
        self.assertIsNotNone(dec_no_pt.winner)
        assert dec_no_pt.winner is not None
        self.assertEqual(
            (dec_no_pt.winner.jobs, dec_no_pt.winner.cache_mode),
            (4, "prefix-partitioned"),
        )


if __name__ == "__main__":
    unittest.main()
