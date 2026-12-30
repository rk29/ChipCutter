#!/usr/bin/env python3
"""Unit and Rust<->Python parity tests for template-aware BDD reuse and coverage telemetry."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import update_progression as up  # noqa: E402


class TestRustParamAndTemplateExtraction(unittest.TestCase):
    def test_extract_multiline_step_param_with_comments_and_multiword_variants(self) -> None:
        rs_src = r'''
        pub enum SimMode { Volumetric, Rotary, Standard }

        impl crate::template::StepParam for SimMode {
            const TYPE_NAME: &'static str = "SimMode";
            const VARIANTS: &'static [&'static str] = &[
                // comment mentioning "fake variant"
                "volumetric 3D",
                "4th-axis rotary",
                /* nested /* block */ comment */
                r#"authenticated network"#,
                "fixture collision", // trailing comment
            ];

            fn parse(token: &str) -> Option<Self> {
                match token {
                    "volumetric 3D" => Some(Self::Volumetric),
                    _ => None,
                }
            }
        }

        #[cfg(test)]
        mod tests {
            impl StepParam for DummyOnlyInTests {
                const TYPE_NAME: &'static str = "DummyOnlyInTests";
                const VARIANTS: &'static [&'static str] = &["should not appear"];
                fn parse(_: &str) -> Option<Self> { None }
            }
        }
        '''
        params = up.extract_step_params_from_rs(rs_src)
        self.assertEqual(
            params,
            {
                "SimMode": [
                    "volumetric 3D",
                    "4th-axis rotary",
                    "authenticated network",
                    "fixture collision",
                ]
            },
        )
        self.assertNotIn("DummyOnlyInTests", params)

    def test_extract_define_step_param_macro_with_aliases_and_multiple_enums(self) -> None:
        rs_src = r'''
        define_step_param! {
            /// Toggle state.
            pub enum EnableDisable {
                Disable => "disabled",
                Enable => "enabled",
            }

            pub enum WorkholdingWizardKind {
                FlipJig => "flip-jig" | "two-sided-flip-jig" | "dowel-flip",
                SoftJaw => "soft-jaw" | "soft-jaws",
            }
        }
        '''
        params = up.extract_step_params_from_rs(rs_src)
        self.assertEqual(
            params,
            {
                "EnableDisable": ["disabled", "enabled"],
                "WorkholdingWizardKind": [
                    "flip-jig",
                    "two-sided-flip-jig",
                    "dowel-flip",
                    "soft-jaw",
                    "soft-jaws",
                ],
            },
        )

    def test_extract_all_template_registration_forms_and_ignore_tests_or_strings(self) -> None:
        rs_src = r'''
        const SHARED_TPL: &'static str = "I load {count:u32} fixture(s)";

        pub fn register(reg: &mut StepRegistry) {
            reg.given_template(
                "the project has {count:usize} active connection(s)",
                given_connections,
            );
            reg.when_template(SHARED_TPL, when_load_fixtures);
            reg.then_template(
                r#"simulation reports {count:u32} {diag:CriticalSimDiagnostic} diagnostic(s)"#,
                then_sim_diag,
            );
            reg.given_param::<SimMode>(
                "a {mode:SimMode} workspace",
                given_workspace,
            );
            reg.when_param(
                "I run {mode:SimMode} stock simulation for the setup",
                when_run_sim,
            );
            reg.then_param::<SimMode>(
                "the {mode:SimMode} preview is visible",
                then_preview,
            );
            reg.register_template(
                StepKind::When,
                "I offset Z by {delta:i32} mm",
                when_offset,
            );
            reg.register_param_step::<SimMode>(
                crate::registry::StepKind::Then,
                "active mode is {mode:SimMode}",
                then_mode,
            );
            // Commented-out registration must be ignored:
            // reg.given_template("commented out {n:usize}", ignored);
            let _doc = "reg.when_template(\"inside string {n:usize}\", ignored)";
            self.register_template(StepKind::Given, template, handler);
        }

        #[cfg(test)]
        mod tests {
            fn helper(reg: &mut StepRegistry) {
                reg.given_template("test-only {n:usize}", h);
            }
        }
        '''
        tpls = up.extract_step_templates_from_rs(rs_src)
        self.assertEqual(
            tpls,
            [
                ("Given", "the project has {count:usize} active connection(s)"),
                ("When", "I load {count:u32} fixture(s)"),
                ("Then", "simulation reports {count:u32} {diag:CriticalSimDiagnostic} diagnostic(s)"),
                ("Given", "a {mode:SimMode} workspace"),
                ("When", "I run {mode:SimMode} stock simulation for the setup"),
                ("Then", "the {mode:SimMode} preview is visible"),
                ("When", "I offset Z by {delta:i32} mm"),
                ("Then", "active mode is {mode:SimMode}"),
            ],
        )


class TestTemplateMatchingSemantics(unittest.TestCase):
    def test_optional_plural_s_singular_plural_and_word_boundary(self) -> None:
        tpl = up.parse_step_template("the status bar reports {count:usize} active connection(s)")
        self.assertEqual(
            tpl.match_text("the status bar reports 0 active connections", {}),
            {"count": 0},
        )
        self.assertEqual(
            tpl.match_text("the status bar reports 1 active connection", {}),
            {"count": 1},
        )
        self.assertEqual(
            tpl.match_text("the status bar reports 2 active connections", {}),
            {"count": 2},
        )
        self.assertIsNone(
            tpl.match_text("the status bar reports 2 active connectionsx", {})
        )
        self.assertIsNone(
            tpl.match_text("the status bar reports 1 active connectionx", {})
        )

    def test_integer_types_and_range_bounds(self) -> None:
        tpl_u32 = up.parse_step_template("count is {n:u32}")
        self.assertEqual(tpl_u32.match_text("count is 0", {}), {"n": 0})
        self.assertEqual(tpl_u32.match_text("count is 4294967295", {}), {"n": 4294967295})
        self.assertIsNone(tpl_u32.match_text("count is 4294967296", {}))
        self.assertIsNone(tpl_u32.match_text("count is -1", {}))
        self.assertIsNone(tpl_u32.match_text("count is 3.5", {}))

        tpl_i32 = up.parse_step_template("offset is {d:i32} mm")
        self.assertEqual(tpl_i32.match_text("offset is -2147483648 mm", {}), {"d": -2147483648})
        self.assertEqual(tpl_i32.match_text("offset is 2147483647 mm", {}), {"d": 2147483647})
        self.assertIsNone(tpl_i32.match_text("offset is -2147483649 mm", {}))
        self.assertIsNone(tpl_i32.match_text("offset is 2147483648 mm", {}))
        self.assertIsNone(tpl_i32.match_text("offset is - mm", {}))

        tpl_usize = up.parse_step_template("items: {n:usize}")
        self.assertEqual(
            tpl_usize.match_text("items: 18446744073709551615", {}),
            {"n": 18446744073709551615},
        )
        self.assertIsNone(tpl_usize.match_text("items: 18446744073709551616", {}))

    def test_multiword_enum_longest_first_and_whitespace_normalization(self) -> None:
        params = up.sort_param_types_longest_first(
            {
                "Transport": ["network", "authenticated network"],
                "Diag": ["collision", "fixture collision", "volumetric 3D"],
            }
        )
        tpl = up.parse_step_template("I start {t:Transport} mode checking {d:Diag}")
        self.assertEqual(
            tpl.match_text(
                "  I   start   authenticated network   mode checking   fixture collision ",
                params,
            ),
            {"t": "authenticated network", "d": "fixture collision"},
        )
        self.assertEqual(
            tpl.match_text("I start network mode checking volumetric 3D", params),
            {"t": "network", "d": "volumetric 3D"},
        )
        self.assertIsNone(
            tpl.match_text("I start unknown mode checking collision", params)
        )

    def test_rule1_disallowed_types_and_invalid_syntax(self) -> None:
        for bad in (
            "step with {x:str}",
            "step with {x:string}",
            "step with {x:text}",
            "step with {x:f32}",
            "step with {x:f64}",
            "step with {x:float}",
            "adjacent {a:usize}{b:usize}",
            "dup {a:usize} and {a:usize}",
            "(s) leading plural",
            "bad plural(s)midword",
        ):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    up.parse_step_template(bad)


class TestCanonicalizationAndHistoricalFallback(unittest.TestCase):
    def test_zero_templates_exact_historical_fallback(self) -> None:
        exact = Counter(
            {
                ("When", "I generate toolpaths for the setup"): 5,
                ("Then", "the status bar shows 1 active connection"): 1,
                ("Then", "the status bar shows 2 active connections"): 1,
            }
        )
        counts, tpl_keys, param_inv = up.canonicalize_step_counts(exact, [], {})
        self.assertEqual(counts, exact)
        self.assertEqual(tpl_keys, set())
        self.assertEqual(param_inv, 0)

    def test_template_canonicalization_collapses_variants(self) -> None:
        exact = Counter(
            {
                ("When", "I generate toolpaths for the setup"): 5,
                ("Then", "the status bar shows 1 active connection"): 2,
                ("Then", "the status bar shows 2 active connections"): 3,
                ("Then", "unmatched literal step"): 1,
            }
        )
        tpls = [("Then", "the status bar shows {count:usize} active connection(s)")]
        stats = up.compute_step_reuse_stats_dict(
            total_scenarios=4,
            active_scenarios=3,
            ignored_scenarios=1,
            disabled_scenarios=0,
            exact_counts=exact,
            templates=tpls,
            param_types={},
        )
        self.assertEqual(stats["total_invocations"], 11)
        self.assertEqual(stats["exact_unique_steps"], 4)
        self.assertEqual(stats["exact_reused_steps"], 3)
        self.assertEqual(stats["template_unique_steps"], 3)
        self.assertEqual(stats["template_reused_steps"], 2)
        self.assertEqual(stats["parameterized_template_count"], 1)
        self.assertEqual(stats["parameterized_invocations"], 5)
        self.assertEqual(stats["template_reuse_pct"], 66.67)
        self.assertEqual(stats["template_reuse_ratio"], 3.67)

        by_key = {(e["kind"], e["canonical"]): (e["count"], e["is_template"]) for e in stats["canonical_counts"]}
        self.assertEqual(
            by_key[("Then", "the status bar shows {count:usize} active connection(s)")],
            (5, True),
        )
        self.assertEqual(
            by_key[("When", "I generate toolpaths for the setup")],
            (5, False),
        )
        self.assertEqual(by_key[("Then", "unmatched literal step")], (1, False))


class TestBddCoverageAndAreaExtraction(unittest.TestCase):
    def test_analyze_feature_tags_and_background_steps(self) -> None:
        feat_src = """
        @gui
        Feature: Sample Feature

          Background:
            Given an open desktop workspace
            And a default project is loaded

          Scenario: Active scenario
            When I generate toolpaths for the setup
            Then toolpaths succeed

          @ignore
          Scenario: Planned pending scenario
            When I trigger pending flow
            Then pending result appears

          @disabled
          Scenario: Disabled scenario
            When I trigger disabled flow
            Then disabled result appears
        """
        fsl, active, ignored, disabled, cli_na, gui_na = up.analyze_feature(feat_src)
        self.assertGreater(fsl, 0)
        self.assertEqual(active, 1)
        self.assertEqual(ignored, 1)
        self.assertEqual(disabled, 1)
        self.assertEqual(cli_na, 1)
        self.assertEqual(gui_na, 0)

        steps = up.extract_feature_steps(feat_src)
        # Background steps run once per scenario (3 scenarios -> 3 each)
        self.assertEqual(steps[("Given", "an open desktop workspace")], 3)
        self.assertEqual(steps[("Given", "a default project is loaded")], 3)
        self.assertEqual(steps[("When", "I generate toolpaths for the setup")], 1)
        self.assertEqual(sum(steps.values()), 12)

    def test_area_breakdown_and_scenarios_per_kloc(self) -> None:
        self.assertEqual(up.bdd_area_for_path("behavior/cam/facing.feature"), "cam")
        self.assertEqual(up.bdd_area_for_path("behavior/gui/status.feature"), "gui")
        self.assertEqual(up.bdd_area_for_path("behavior/root_only.feature"), "other")

        entries = [
            ("behavior/cam/a.feature", 4, 1, 0, 25),
            ("behavior/cam/b.feature", 3, 0, 0, 15),
            ("behavior/gui/c.feature", 2, 0, 0, 12),
            ("behavior/post/d.feature", 1, 0, 1, 8),
        ]
        areas = up.build_bdd_coverage_by_area(entries)
        self.assertEqual([a["area"] for a in areas], ["cam", "gui", "post"])
        cam = areas[0]
        self.assertEqual(cam["features"], 2)
        self.assertEqual(cam["scenarios"], 8)
        self.assertEqual(cam["active_scenarios"], 7)
        self.assertEqual(cam["ignored_scenarios"], 1)
        self.assertEqual(cam["steps"], 40)
        self.assertEqual(cam["steps_per_scenario"], 5.0)
        self.assertEqual(cam["share_pct"], 66.7)

        prod_loc = 200_000
        active_total = sum(a["active_scenarios"] for a in areas)
        self.assertEqual(round(active_total * 1000.0 / prod_loc, 2), 0.05)

    def test_scenario_outline_multi_examples_tags_and_background_multiplication(self) -> None:
        feat_src = """
        @cad
        Feature: Malformed Mesh Matrix

          Background:
            Given a clean workspace for <format>

          Scenario Outline: Rejects malformed <format> mesh with <fault>
            Given a variable "offset" with an arbitrary value between 10 and 50
            When I import a <fault> <format> mesh at $offset mm
            Then import reports <fault>

            Examples: Active binary faults
              | format     | fault            |
              | binary-stl | truncated-header |
              | binary-stl | zero-triangles   |

            @ignore
            Examples: Pending ASCII fault
              | format    | fault           |
              | ascii-stl | unclosed-facet  |

            @disabled
            Examples: Disabled OBJ fault
              | format | fault       |
              | obj    | bad-indices |
        """
        fsl, active, ignored, disabled, cli_na, gui_na = up.analyze_feature(feat_src)
        self.assertGreater(fsl, 0)
        self.assertEqual(active, 2)
        self.assertEqual(ignored, 1)
        self.assertEqual(disabled, 1)
        self.assertEqual(cli_na, 0)
        self.assertEqual(gui_na, 0)

        steps = up.extract_feature_steps(feat_src)
        # 4 expanded rows * 4 steps (1 Background + 3 Outline steps) = 16 step invocations
        self.assertEqual(sum(steps.values()), 16)
        self.assertEqual(steps[("Given", "a clean workspace for binary-stl")], 2)
        self.assertEqual(steps[("Given", "a clean workspace for ascii-stl")], 1)
        self.assertEqual(steps[("Given", "a clean workspace for obj")], 1)
        self.assertEqual(
            steps[("Given", 'a variable "offset" with an arbitrary value between 10 and 50')],
            4,
        )
        self.assertEqual(
            steps[("When", "I import a truncated-header binary-stl mesh at $offset mm")],
            1,
        )
        self.assertEqual(steps[("Then", "import reports bad-indices")], 1)

        # Verify VarNum template + built-in variable declaration canonicalization parity.
        params = {"Format": ["binary-stl", "ascii-stl", "obj"], "Fault": ["truncated-header", "zero-triangles", "unclosed-facet", "bad-indices"]}
        tpls = [
            ("When", "I import a {fault:Fault} {fmt:Format} mesh at {off:VarNum} mm"),
            ("Then", "import reports {fault:Fault}"),
        ]
        stats = up.compute_step_reuse_stats_dict(
            total_scenarios=4,
            active_scenarios=2,
            ignored_scenarios=1,
            disabled_scenarios=1,
            exact_counts=steps,
            templates=tpls,
            param_types=params,
        )
        by_key = {
            (e["kind"], e["canonical"]): (e["count"], e["is_template"])
            for e in stats["canonical_counts"]
        }
        self.assertEqual(
            by_key[("Given", up.CANONICAL_FLOAT_VAR_STEP)],
            (4, False),
        )
        self.assertEqual(
            by_key[("When", "I import a {fault:Fault} {fmt:Format} mesh at {off:VarNum} mm")],
            (4, True),
        )
        self.assertEqual(
            by_key[("Then", "import reports {fault:Fault}")],
            (4, True),
        )
        self.assertEqual(stats["parameterized_invocations"], 8)

    def test_var_num_and_var_int_placeholder_matching(self) -> None:
        tpl = up.parse_step_template(
            "I array {rows:VarInt} by {cols:VarInt} at spacing {dx:VarNum} mm"
        )
        self.assertEqual(
            tpl.match_text("I array $rows by $(cols + 1) at spacing $dx mm", {}),
            {"rows": "$rows", "cols": "$(cols + 1)", "dx": "$dx"},
        )
        self.assertEqual(
            tpl.match_text("I array 3 by 2 at spacing 74.25 mm", {}),
            {"rows": 3, "cols": 2, "dx": 74.25},
        )
        self.assertIsNone(tpl.match_text("I array abc by 2 at spacing 74.25 mm", {}))
        self.assertIsNone(tpl.match_text("I array 3 by 2 at spacing xyz mm", {}))

    def test_distinct_var_decl_canonicalization(self) -> None:
        exact = Counter(
            {
                ("Given", 'a variable "gap_x" with an arbitrary value between 10 and 16'): 1,
                (
                    "Given",
                    'a variable "gap_y" with an arbitrary value between 10 and 16 that is not equal to $gap_x',
                ): 2,
                ("Given", 'a variable "rows" with an arbitrary integer between 2 and 5'): 1,
                (
                    "Given",
                    'a variable "cols" with an arbitrary integer between 2 and 5 that is not equal to $rows',
                ): 1,
            }
        )
        stats = up.compute_step_reuse_stats_dict(
            total_scenarios=1,
            active_scenarios=1,
            ignored_scenarios=0,
            disabled_scenarios=0,
            exact_counts=exact,
            templates=[("When", "I trigger {n:usize} check(s)")],
            param_types={},
        )
        by_key = {
            (e["kind"], e["canonical"]): (e["count"], e["is_template"])
            for e in stats["canonical_counts"]
        }
        self.assertEqual(by_key[("Given", up.CANONICAL_FLOAT_VAR_STEP)], (1, False))
        self.assertEqual(by_key[("Given", up.CANONICAL_DISTINCT_FLOAT_VAR_STEP)], (2, False))
        self.assertEqual(by_key[("Given", up.CANONICAL_INT_VAR_STEP)], (1, False))
        self.assertEqual(by_key[("Given", up.CANONICAL_DISTINCT_INT_VAR_STEP)], (1, False))


class TestLiveRustPythonParityGate(unittest.TestCase):
    def test_live_parity_matches_bdd_report_exactly(self) -> None:
        ok, diffs, py_stats, rust_stats = up.check_step_stats_parity(REPO_ROOT)
        self.assertTrue(ok, msg="Parity diffs:\n" + "\n".join(diffs[:20]))
        self.assertEqual(py_stats["total_invocations"], rust_stats["total_invocations"])
        self.assertEqual(py_stats["template_unique_steps"], rust_stats["template_unique_steps"])
        self.assertEqual(py_stats["template_reused_steps"], rust_stats["template_reused_steps"])

    def test_parity_gate_detects_mismatched_json(self) -> None:
        py_stats = up.collect_working_tree_step_stats(REPO_ROOT)
        mutated = json.loads(json.dumps(py_stats))
        mutated["total_invocations"] += 1
        with tempfile.TemporaryDirectory() as tmpdir:
            json_path = Path(tmpdir) / "bad_stats.json"
            json_path.write_text(json.dumps(mutated), encoding="utf-8")
            ok, diffs, _, _ = up.check_step_stats_parity(REPO_ROOT, bdd_stats_json=json_path)
            self.assertFalse(ok)
            self.assertTrue(any("total_invocations" in d for d in diffs))


if __name__ == "__main__":
    unittest.main()
