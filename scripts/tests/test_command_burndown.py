#!/usr/bin/env python3
"""Unit, ratchet-parity, freshness, and HTML integrity tests for Command Architecture Burndown."""

from __future__ import annotations

import copy
import json
import re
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

import command_burndown as cb  # noqa: E402


def _missing_git_tags(repo_dir: Path, *tags: str) -> list[str]:
    """Return any release tags missing from `repo_dir` (e.g., shallow CI clones)."""
    missing: list[str] = []
    for tag in tags:
        probe = subprocess.run(
            ["git", "rev-parse", "--verify", "-q", f"refs/tags/{tag}"],
            cwd=str(repo_dir),
            capture_output=True,
            text=True,
            check=False,
        )
        if probe.returncode != 0:
            missing.append(tag)
    return missing


def _render_minimal_progression_html(burndown_payload: dict[str, Any]) -> str:
    """Build a minimal progression HTML containing the required burndown tokens and DATA block."""
    data_line = "const DATA = " + json.dumps({"command_burndown": burndown_payload}, separators=(",", ":")) + ";"
    return (
        "<!doctype html>\n<html><body>\n"
        '<div id="command-burndown-panel">'
        '<canvas id="command-burndown-canvas"></canvas>'
        '<table id="command-burndown-table"></table>'
        "</div>\n<script>\n"
        f"{data_line}\n"
        "function renderCommandBurndown() {}\n"
        "</script></body></html>\n"
    )


def _parse_guard_ceilings(guard_path: Path) -> dict[str, dict[str, int]]:
    """Parse exact locked ceilings from `crates/chip-project/tests/command_encapsulation_guard.rs`."""
    src = guard_path.read_text(encoding="utf-8")
    pattern = re.compile(
        r'"(chip-(?:gui|cli|mcp))"\s*,\s*EscapeHatchCounts\s*\{'
        r'\s*legacy_doc_mut:\s*(\d+)\s*,'
        r'\s*legacy_doc_and_history_mut:\s*(\d+)\s*,'
        r'\s*mut_project_document:\s*(\d+)\s*,'
        r'\s*let_mut_proj:\s*(\d+)\s*,?\s*\}',
        re.S,
    )
    out: dict[str, dict[str, int]] = {}
    for m in pattern.finditer(src):
        out[m.group(1)] = {
            "legacy_doc_mut": int(m.group(2)),
            "legacy_doc_and_history_mut": int(m.group(3)),
            "mut_project_doc": int(m.group(4)),
            "let_mut_proj": int(m.group(5)),
        }
    return out


class TestProductionStrippingAndCounting(unittest.TestCase):
    def test_strip_line_comment_preserves_slashes_in_strings(self) -> None:
        self.assertEqual(
            cb.strip_line_comment('let url = "builtin://sample"; // trailing legacy_doc_mut'),
            'let url = "builtin://sample"; ',
        )
        self.assertEqual(
            cb.strip_line_comment(r'let s = "escaped \" // still string"; // comment'),
            r'let s = "escaped \" // still string"; ',
        )

    def test_cfg_test_stripping_and_test_file_exclusion(self) -> None:
        self.assertTrue(cb.is_test_source_file("crates/chip-gui/src/panels/browser/tests.rs"))
        self.assertTrue(cb.is_test_source_file("crates/chip-gui/src/panels/browser/foo_tests.rs"))
        self.assertFalse(cb.is_test_source_file("crates/chip-gui/src/panels/browser/mod.rs"))
        self.assertFalse(cb.is_test_source_file("crates/chip-gui/src/panels/browser/test_helpers.rs"))

        rust_src = """
fn prod_one(doc: &mut ProjectDocument) {
    let _ = tab.legacy_doc_mut();
    let _ = ProjectCommand::AddSetup { name: None, work_offset: None };
}

#[cfg(test)]
mod external_tests;

#[cfg(test)]
#[allow(unused)]
mod inline_tests {
    fn helper(doc: &mut ProjectDocument) {
        let _ = tab.legacy_doc_mut();
        let _ = tab.legacy_doc_and_history_mut();
        let mut proj = ProjectDocument::default();
        let _ = add_setup_in_project(&mut proj);
    }
}

fn prod_two() {
    let _ = ProjectQuery::InspectSetup { setup_idx: 0 };
    // comment mentioning legacy_doc_mut and &mut ProjectDocument
    let _not_ident = my_legacy_doc_mut_helper();
}
"""
        sources = {
            "crates/chip-gui/src/sample.rs": rust_src,
            "crates/chip-gui/src/tests.rs": "fn t() { tab.legacy_doc_mut(); }",
            "crates/chip-gui/src/extra_tests.rs": "fn t() { let mut proj = 0; }",
        }
        res = cb.measure_surface_sources("gui", sources)
        self.assertEqual(res["command_sites"], 2)
        self.assertEqual(res["command_breakdown"], {"project_command": 1, "project_query": 1})
        self.assertEqual(res["breakdown"]["legacy_doc_mut"], 1)
        self.assertEqual(res["breakdown"]["legacy_doc_and_history_mut"], 0)
        self.assertEqual(res["breakdown"]["mut_project_doc"], 1)
        self.assertEqual(res["breakdown"]["let_mut_proj"], 0)
        self.assertEqual(res["breakdown"]["locked_lifecycle_helpers"], 0)
        self.assertEqual(res["breakdown"]["pre_session_direct_mut"], 0)
        self.assertEqual(res["direct_sites"], 2)
        self.assertEqual(res["command_pct"], 50.0)

    def test_bdd_query_migration_reduces_direct_peeks_and_lifts_command_pct(self) -> None:
        before = {
            "crates/chip-bdd/src/steps/sample.rs": """
fn check_sim(world: &mut BddWorld) {
    let r = world.sim_results.get("s1");
    let z = final_stock.sample_stock_z(0.0, 0.0);
    let _ = world.cursor.sim_plan.probe_rays.len();
    world.project.display_units = DisplayUnit::Millimeter;
}
"""
        }
        after = {
            "crates/chip-bdd/src/steps/sample.rs": """
fn check_sim(world: &mut BddWorld) {
    let _ = world.driver.query_simulation_metrics(0);
    let _ = world.driver.query_stock_caliper(0);
    let _ = ProjectQuery::ProbeSimulatedStock { setup_idx: 0 };
    let _ = world.p53_execute(ProjectCommand::RemoveSetup { setup_idx: 0 });
}
"""
        }
        m_before = cb.measure_surface_sources("bdd", before)
        m_after = cb.measure_surface_sources("bdd", after)
        self.assertEqual(m_before["command_sites"], 0)
        self.assertEqual(m_before["breakdown"]["internal_peeks"], 3)
        self.assertEqual(m_before["breakdown"]["world_project_mut"], 1)
        self.assertEqual(m_before["direct_sites"], 4)
        self.assertEqual(m_before["command_pct"], 0.0)

        self.assertEqual(m_after["command_sites"], 5)
        self.assertEqual(m_after["direct_sites"], 0)
        self.assertEqual(m_after["command_pct"], 100.0)


class TestHistoricalReleasesAndGuardParity(unittest.TestCase):
    def test_v052_vs_v053_burndown_and_locked_helper_elimination(self) -> None:
        missing = _missing_git_tags(REPO_ROOT, "v0.52.0", "v0.53.0")
        if missing:
            self.skipTest(
                f"shallow git checkout is missing historical release tag(s): {', '.join(missing)}"
            )

        v52_surfs, v52_tot = cb.measure_ref(REPO_ROOT, "v0.52.0")
        v53_surfs, v53_tot = cb.measure_ref(REPO_ROOT, "v0.53.0")

        # Every surface adopts typed commands/queries and burns down direct sites from v0.52.0 -> v0.53.0
        for s in cb.SURFACE_ORDER:
            with self.subTest(surface=s):
                self.assertEqual(v52_surfs[s]["command_sites"], 0)
                self.assertGreater(v53_surfs[s]["command_sites"], v52_surfs[s]["command_sites"])
                self.assertLess(v53_surfs[s]["direct_sites"], v52_surfs[s]["direct_sites"])
                self.assertGreater(v52_surfs[s]["breakdown"]["locked_lifecycle_helpers"], 0)
                self.assertEqual(v53_surfs[s]["breakdown"]["locked_lifecycle_helpers"], 0)

        # Pre-Phase-53 GUI tab.project direct mutations drop cleanly to 0 in v0.53.0
        self.assertGreater(v52_surfs["gui"]["breakdown"]["pre_session_direct_mut"], 100)
        self.assertEqual(v53_surfs["gui"]["breakdown"]["pre_session_direct_mut"], 0)

        # Total burndown drops cleanly
        self.assertLess(v53_tot["direct_sites"], v52_tot["direct_sites"])
        self.assertGreater(v53_tot["command_sites"], 0)
        self.assertGreater(v53_tot["command_pct"], 0.0)

    def test_v053_escape_hatches_match_command_encapsulation_guard_ceilings_exactly(self) -> None:
        guard_path = REPO_ROOT / "crates" / "chip-project" / "tests" / "command_encapsulation_guard.rs"
        ceilings = _parse_guard_ceilings(guard_path)
        self.assertEqual(set(ceilings.keys()), {"chip-gui", "chip-cli", "chip-mcp"})

        head_surfs, _ = cb.measure_worktree(REPO_ROOT)
        crate_to_surface = {"chip-gui": "gui", "chip-cli": "cli", "chip-mcp": "mcp"}
        for crate_name, surf in crate_to_surface.items():
            bd = head_surfs[surf]["breakdown"]
            expected = ceilings[crate_name]
            with self.subTest(crate=crate_name):
                self.assertEqual(bd["legacy_doc_mut"], expected["legacy_doc_mut"])
                self.assertEqual(
                    bd["legacy_doc_and_history_mut"], expected["legacy_doc_and_history_mut"]
                )
                self.assertEqual(bd["mut_project_doc"], expected["mut_project_doc"])
                self.assertEqual(bd["let_mut_proj"], expected["let_mut_proj"])
                self.assertEqual(bd["locked_lifecycle_helpers"], 0)
                self.assertEqual(head_surfs[surf]["direct_sites"], sum(expected.values()))

    def test_tagged_ref_has_no_duplicate_head_point_while_ahead_head_appends_unreleased(self) -> None:
        at_head = cb.build_command_burndown(REPO_ROOT, ref="HEAD", scan_working_tree=True)
        self.assertEqual(cb.validate_command_burndown_schema(at_head), [])
        self.assertTrue(at_head["points"][-1]["is_head"])

        missing = _missing_git_tags(REPO_ROOT, "v0.52.0", "v0.53.0")
        if missing:
            self.skipTest(
                f"shallow git checkout is missing historical release tag(s): {', '.join(missing)}"
            )

        at_tag = cb.build_command_burndown(REPO_ROOT, ref="v0.53.0", scan_working_tree=False)
        self.assertEqual(cb.validate_command_burndown_schema(at_tag), [])
        self.assertEqual([p["label"] for p in at_tag["points"]], ["v0.52.0", "v0.53.0"])
        self.assertTrue(at_tag["points"][-1]["is_release"])
        self.assertTrue(at_tag["points"][-1]["is_head"])

        labels = [p["label"] for p in at_head["points"]]
        self.assertEqual(labels[:2], ["v0.52.0", "v0.53.0"])


class TestIsolatedGitRepoBurndownFreshness(unittest.TestCase):
    """Deterministic, self-contained temp-git-repo tests independent of CI checkout depth."""

    def _init_sample_repo(self, repo: Path) -> Path:
        def run_git(*args: str) -> None:
            subprocess.run(
                ["git", *args],
                cwd=str(repo),
                check=True,
                capture_output=True,
                text=True,
            )

        run_git("init", "-q")
        run_git("config", "user.name", "Test")
        run_git("config", "user.email", "test@example.com")

        gui_src = repo / "crates" / "chip-gui" / "src" / "app.rs"
        cli_src = repo / "crates" / "chip-cli" / "src" / "main.rs"
        gui_src.parent.mkdir(parents=True, exist_ok=True)
        cli_src.parent.mkdir(parents=True, exist_ok=True)

        # v0.52.0 baseline: 1 direct escape hatch in GUI, 0 commands
        gui_src.write_text("fn edit(tab: &mut Tab) { let _ = tab.legacy_doc_mut(); }\n", encoding="utf-8")
        cli_src.write_text("fn main() {}\n", encoding="utf-8")
        run_git("add", "crates/chip-gui/src/app.rs", "crates/chip-cli/src/main.rs")
        run_git("commit", "-q", "-m", "v0.52.0 baseline")
        run_git("tag", "v0.52.0")

        # v0.53.0 release: 0 direct sites, 1 command each in GUI and CLI
        gui_src.write_text("fn edit() { let _ = ProjectCommand::AddSetup; }\n", encoding="utf-8")
        cli_src.write_text("fn main() { let _ = ProjectCommand::AddSetup; }\n", encoding="utf-8")
        run_git("add", "crates/chip-gui/src/app.rs", "crates/chip-cli/src/main.rs")
        run_git("commit", "-q", "-m", "v0.53.0 release")
        run_git("tag", "v0.53.0")

        html_path = repo / "docs" / "progression.html"
        html_path.parent.mkdir(parents=True, exist_ok=True)
        tagged_payload = cb.build_command_burndown(repo, ref="v0.53.0", scan_working_tree=False)
        html_path.write_text(_render_minimal_progression_html(tagged_payload), encoding="utf-8")
        return html_path

    def test_tagged_non_code_post_tag_code_drift_and_tampered_html(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            html_path = self._init_sample_repo(repo)

            def run_git(*args: str) -> None:
                subprocess.run(
                    ["git", *args],
                    cwd=str(repo),
                    check=True,
                    capture_output=True,
                    text=True,
                )

            # 1. Tagged ref produces no duplicate 'HEAD (unreleased)' point and passes freshness
            at_tag = cb.build_command_burndown(repo, ref="v0.53.0", scan_working_tree=False)
            self.assertEqual([p["label"] for p in at_tag["points"]], ["v0.52.0", "v0.53.0"])
            self.assertTrue(at_tag["points"][-1]["is_release"])
            self.assertTrue(at_tag["points"][-1]["is_head"])
            self.assertEqual(cb.check_command_burndown_freshness(repo, html_path), [])

            # 2. Ahead-of-tag non-code commit (.gitignore / docs) has identical counts -> passes cleanly
            (repo / ".gitignore").write_text("__pycache__/\n*.py[cod]\n", encoding="utf-8")
            (repo / "README.md").write_text("# ChipCutter\n", encoding="utf-8")
            run_git("add", ".gitignore", "README.md", "docs/progression.html")
            run_git("commit", "-q", "-m", "chore(git): ignore pycache and docs")

            at_non_code_head = cb.build_command_burndown(repo, ref="HEAD", scan_working_tree=True)
            self.assertEqual(
                [p["label"] for p in at_non_code_head["points"]],
                ["v0.52.0", "v0.53.0", "HEAD (unreleased)"],
            )
            self.assertEqual(cb.check_command_burndown_freshness(repo, html_path), [])

            # 3. Tampered HTML on that same post-tag non-code commit is rejected with exact surface drift
            tampered_payload = copy.deepcopy(at_tag)
            gui_pt = tampered_payload["points"][-1]["surfaces"]["gui"]
            gui_pt["breakdown"]["legacy_doc_mut"] += 1
            gui_pt["direct_sites"] += 1
            gui_pt["command_pct"] = cb.compute_command_pct(
                gui_pt["command_sites"], gui_pt["direct_sites"]
            )
            tot_pt = tampered_payload["points"][-1]["total"]
            tot_pt["direct_sites"] += 1
            tot_pt["command_pct"] = cb.compute_command_pct(
                tot_pt["command_sites"], tot_pt["direct_sites"]
            )
            tampered_html = repo / "docs" / "tampered.html"
            tampered_html.write_text(
                _render_minimal_progression_html(tampered_payload), encoding="utf-8"
            )
            tampered_violations = cb.check_command_burndown_freshness(repo, tampered_html)
            self.assertTrue(
                any("surface `gui`" in v for v in tampered_violations),
                f"Expected GUI drift violation, got: {tampered_violations}",
            )

            # 4. Ahead-of-tag code commit changing CLI command count is rejected with exact surface drift
            cli_src = repo / "crates" / "chip-cli" / "src" / "main.rs"
            cli_src.write_text(
                "fn main() { let _ = (ProjectCommand::AddSetup, ProjectCommand::RemoveSetup); }\n",
                encoding="utf-8",
            )
            run_git("add", "crates/chip-cli/src/main.rs")
            run_git("commit", "-q", "-m", "feat(cli): add second command")

            drift_violations = cb.check_command_burndown_freshness(repo, html_path)
            self.assertTrue(
                any("HEAD (unreleased)" in v and "surface `cli`" in v for v in drift_violations),
                f"Expected CLI drift violation, got: {drift_violations}",
            )

            # Refreshing HTML with live HEAD counts restores clean freshness pass
            refreshed_payload = cb.build_command_burndown(repo, ref="HEAD", scan_working_tree=True)
            html_path.write_text(
                _render_minimal_progression_html(refreshed_payload), encoding="utf-8"
            )
            self.assertEqual(cb.check_command_burndown_freshness(repo, html_path), [])

    def test_shallow_clone_without_tags_still_validates_live_head_counts(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            origin = base / "origin"
            shallow = base / "shallow"
            origin.mkdir()

            html_path = self._init_sample_repo(origin)
            (origin / ".gitignore").write_text("__pycache__/\n", encoding="utf-8")
            subprocess.run(
                ["git", "add", ".gitignore", "docs/progression.html"],
                cwd=str(origin),
                check=True,
                capture_output=True,
                text=True,
            )
            subprocess.run(
                ["git", "commit", "-q", "-m", "chore: post-tag non-code commit"],
                cwd=str(origin),
                check=True,
                capture_output=True,
                text=True,
            )

            # Simulate GitHub Actions shallow checkout (`fetch-depth: 1`, no historical tags)
            subprocess.run(
                ["git", "clone", "-q", "--depth", "1", "--no-tags", origin.as_uri(), str(shallow)],
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertEqual(cb.list_release_tags_since(shallow), [])

            shallow_html = shallow / "docs" / "progression.html"
            self.assertEqual(cb.check_command_burndown_freshness(shallow, shallow_html), [])

            # Live code drift in shallow clone is still caught immediately
            cli_src = shallow / "crates" / "chip-cli" / "src" / "main.rs"
            cli_src.write_text(
                "fn main() { let _ = (ProjectCommand::AddSetup, ProjectCommand::RemoveSetup); }\n",
                encoding="utf-8",
            )
            violations = cb.check_command_burndown_freshness(shallow, shallow_html)
            self.assertTrue(
                any("surface `cli`" in v for v in violations),
                f"Expected CLI drift violation in shallow clone, got: {violations}",
            )
            # Silence unused variable lint for html_path
            self.assertTrue(html_path.is_file())


class TestEmbeddedProgressionHtmlAndFreshness(unittest.TestCase):
    def test_embedded_html_contains_burndown_ui_and_passes_freshness_check(self) -> None:
        html_path = REPO_ROOT / "docs" / "progression.html"
        html_text = html_path.read_text(encoding="utf-8")

        for token in (
            'id="command-burndown-panel"',
            'id="command-burndown-canvas"',
            'id="command-burndown-table"',
            'id="cmd-burndown-pills"',
            'id="cmd-burndown-bars"',
            'id="cmd-burndown-kpis"',
            "renderCommandBurndown",
            "drawCommandBurndownChart",
            "Target: 0 Direct Writes/Calls",
        ):
            with self.subTest(token=token):
                self.assertIn(token, html_text)

        self.assertEqual(
            cb.check_command_burndown_freshness(REPO_ROOT, html_path),
            [],
        )

        # CLI --check-command-burndown passes cleanly on live repo
        proc_ok = subprocess.run(
            [
                sys.executable,
                str(SCRIPTS_DIR / "update_progression.py"),
                "--repo",
                str(REPO_ROOT),
                "--check-command-burndown",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc_ok.returncode, 0, msg=proc_ok.stderr)
        self.assertIn("PASS: Command architecture burndown verified", proc_ok.stdout)

    def test_freshness_check_detects_stale_counts_and_tampered_schema(self) -> None:
        html_path = REPO_ROOT / "docs" / "progression.html"
        raw = html_path.read_text(encoding="utf-8")
        m = re.search(r"^const DATA = (\{.*\});$", raw, re.M)
        self.assertIsNotNone(m)
        assert m is not None
        orig_data = json.loads(m.group(1))

        with tempfile.TemporaryDirectory() as tmpdir:
            tmp_dir = Path(tmpdir)

            # 1. Tamper GUI direct count -> detected as stale
            stale_data: dict[str, Any] = copy.deepcopy(orig_data)
            last_gui = stale_data["command_burndown"]["points"][-1]["surfaces"]["gui"]
            last_gui["breakdown"]["legacy_doc_mut"] += 1
            last_gui["direct_sites"] += 1
            last_gui["command_pct"] = cb.compute_command_pct(
                last_gui["command_sites"], last_gui["direct_sites"]
            )
            last_tot = stale_data["command_burndown"]["points"][-1]["total"]
            last_tot["direct_sites"] += 1
            last_tot["command_pct"] = cb.compute_command_pct(
                last_tot["command_sites"], last_tot["direct_sites"]
            )
            stale_html = tmp_dir / "stale.html"
            payload = "const DATA = " + json.dumps(stale_data, separators=(",", ":")) + ";"
            stale_html.write_text(
                re.sub(r"^const DATA = \{.*\};$", lambda _: payload, raw, count=1, flags=re.M),
                encoding="utf-8",
            )
            violations = cb.check_command_burndown_freshness(REPO_ROOT, stale_html)
            self.assertTrue(
                any("surface `gui`" in v for v in violations),
                f"Expected GUI drift violation, got: {violations}",
            )

            proc_fail = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "update_progression.py"),
                    "--repo",
                    str(REPO_ROOT),
                    "--html",
                    str(stale_html),
                    "--check-command-burndown",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc_fail.returncode, 0)
            self.assertIn("FAIL: Command architecture burndown freshness check", proc_fail.stderr)

            # 2. Tamper breakdown arithmetic (direct_sites != sum(breakdown)) -> schema error
            bad_math = copy.deepcopy(orig_data["command_burndown"])
            bad_math["points"][0]["surfaces"]["cli"]["direct_sites"] += 5
            math_errs = cb.validate_command_burndown_schema(bad_math)
            self.assertTrue(any("sum(breakdown)" in e for e in math_errs), math_errs)

    def test_ci_clone_without_untagged_v060_tag_preserves_timeline_and_drift_detection(self) -> None:
        """Simulate GitHub Actions `fetch-depth: 0` clone lacking local-only tag `v0.60.0`."""
        v60_sha = cb.UNTAGGED_RELEASE_COMMITS["v0.60.0"]
        missing = _missing_git_tags(REPO_ROOT, "v0.52.0", "v0.53.0")
        if missing:
            self.skipTest(
                f"shallow git checkout is missing historical release tag(s): {', '.join(missing)}"
            )
        has_v60_commit = (
            subprocess.run(
                ["git", "merge-base", "--is-ancestor", v60_sha, "HEAD"],
                cwd=str(REPO_ROOT),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            ).returncode
            == 0
        )
        if not has_v60_commit:
            self.skipTest(f"git checkout does not contain historical commit {v60_sha}")

        with tempfile.TemporaryDirectory() as tmpdir:
            tmp_dir = Path(tmpdir)
            clone_dir = tmp_dir / "ci-clone"
            subprocess.run(
                ["git", "clone", "-q", "--shared", "--no-checkout", str(REPO_ROOT), str(clone_dir)],
                check=True,
                capture_output=True,
                text=True,
            )
            # Strip the local-only `v0.60.0` tag so the clone matches `origin` on CI.
            subprocess.run(
                ["git", "tag", "-d", "v0.60.0"],
                cwd=str(clone_dir),
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(_missing_git_tags(clone_dir, "v0.60.0"), ["v0.60.0"])

            # Untagged `v0.60.0` resolves by commit SHA in ascending semver order
            refs = cb.list_release_refs_since(clone_dir)
            self.assertIn(("v0.60.0", v60_sha), refs)
            labels = [lbl for lbl, _ in refs]
            self.assertEqual(labels, cb.list_release_tags_since(clone_dir))
            self.assertEqual(labels, cb.list_release_tags_since(REPO_ROOT))
            self.assertEqual(labels[labels.index("v0.59.0") + 1], "v0.60.0")

            # Older refs (e.g. v0.53.0) must NOT include future untagged v0.60.0
            self.assertEqual(
                cb.list_release_refs_since(clone_dir, ref="v0.53.0"),
                [("v0.52.0", "v0.52.0"), ("v0.53.0", "v0.53.0")],
            )

            # Building directly at the untagged v0.60.0 commit marks it as both release and HEAD
            at_v60 = cb.build_command_burndown(
                clone_dir, ref=v60_sha, baseline_tag="v0.60.0", scan_working_tree=False
            )
            self.assertEqual(cb.validate_command_burndown_schema(at_v60), [])
            self.assertEqual([p["label"] for p in at_v60["points"]], ["v0.60.0"])
            self.assertEqual(at_v60["points"][0]["sha"], v60_sha[:7])
            self.assertTrue(at_v60["points"][0]["is_release"])
            self.assertTrue(at_v60["points"][0]["is_head"])

            # Embedded HTML freshness passes cleanly without the `v0.60.0` tag
            html_path = REPO_ROOT / "docs" / "progression.html"
            self.assertEqual(
                cb.check_command_burndown_freshness(
                    clone_dir, html_path, scan_working_tree=False
                ),
                [],
            )

            # Tampered GUI count is caught with exact `surface \`gui\`` drift (not timeline mismatch)
            raw = html_path.read_text(encoding="utf-8")
            m = re.search(r"^const DATA = (\{.*\});$", raw, re.M)
            self.assertIsNotNone(m)
            assert m is not None
            tampered_data: dict[str, Any] = json.loads(m.group(1))
            last_gui = tampered_data["command_burndown"]["points"][-1]["surfaces"]["gui"]
            last_gui["breakdown"]["legacy_doc_mut"] += 1
            last_gui["direct_sites"] += 1
            last_gui["command_pct"] = cb.compute_command_pct(
                last_gui["command_sites"], last_gui["direct_sites"]
            )
            last_tot = tampered_data["command_burndown"]["points"][-1]["total"]
            last_tot["direct_sites"] += 1
            last_tot["command_pct"] = cb.compute_command_pct(
                last_tot["command_sites"], last_tot["direct_sites"]
            )
            tampered_html = tmp_dir / "tampered.html"
            payload = "const DATA = " + json.dumps(tampered_data, separators=(",", ":")) + ";"
            tampered_html.write_text(
                re.sub(r"^const DATA = \{.*\};$", lambda _: payload, raw, count=1, flags=re.M),
                encoding="utf-8",
            )
            violations = cb.check_command_burndown_freshness(
                clone_dir, tampered_html, scan_working_tree=False
            )
            self.assertTrue(
                any("surface `gui`" in v for v in violations),
                f"Expected GUI drift violation in tagless-v0.60.0 clone, got: {violations}",
            )


if __name__ == "__main__":
    unittest.main()
