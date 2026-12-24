#!/usr/bin/env python3
"""Unit and integration tests for scripts/generate_bdd_step_graph.py."""

from __future__ import annotations

from html.parser import HTMLParser
import json
from pathlib import Path
import re
import sys
import tempfile
import unittest

SCRIPTS_DIR = Path(__file__).resolve().parent.parent
REPO_ROOT = SCRIPTS_DIR.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import generate_bdd_step_graph as gen  # noqa: E402


_HTML_VOID_TAGS = frozenset(
    {
        "area",
        "base",
        "br",
        "col",
        "embed",
        "hr",
        "img",
        "input",
        "link",
        "meta",
        "param",
        "source",
        "track",
        "wbr",
    }
)


class _StrictTagNestingParser(HTMLParser):
    """Verify balanced HTML tag nesting outside `<script>` / `<style>` raw text."""

    def __init__(self) -> None:
        super().__init__(convert_charrefs=False)
        self.stack: list[str] = []
        self.errors: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag in _HTML_VOID_TAGS:
            return
        self.stack.append(tag)

    def handle_startendtag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        return

    def handle_endtag(self, tag: str) -> None:
        if tag in _HTML_VOID_TAGS:
            return
        if not self.stack:
            self.errors.append(f"Unexpected closing tag </{tag}> with empty stack")
            return
        top = self.stack.pop()
        if top != tag:
            self.errors.append(f"Mismatched closing tag </{tag}> (expected </{top}>)")


def _check_js_delimiter_balance(js_src: str) -> list[str]:
    """Scan JS source lexically (skipping strings, templates, comments, regexes) for balanced () [] {}."""
    pairs = {"(": ")", "[": "]", "{": "}"}
    closing = {")": "(", "]": "[", "}": "{"}
    stack: list[tuple[str, int]] = []
    errors: list[str] = []

    i = 0
    n = len(js_src)
    line = 1
    prev_sig = ""  # last non-whitespace char outside comments

    def _can_start_regex(ch: str) -> bool:
        return ch in ("", "(", "[", "{", ",", ";", ":", "=", "!", "&", "|", "?", "+", "-", "*", "%", "~", "^", "\n")

    while i < n:
        ch = js_src[i]
        if ch == "\n":
            line += 1
            i += 1
            continue
        if ch in " \t\r":
            i += 1
            continue

        # Line comment
        if ch == "/" and i + 1 < n and js_src[i + 1] == "/":
            i += 2
            while i < n and js_src[i] != "\n":
                i += 1
            continue

        # Block comment
        if ch == "/" and i + 1 < n and js_src[i + 1] == "*":
            i += 2
            while i + 1 < n and not (js_src[i] == "*" and js_src[i + 1] == "/"):
                if js_src[i] == "\n":
                    line += 1
                i += 1
            i += 2
            continue

        # Regex literal heuristic
        if ch == "/" and _can_start_regex(prev_sig):
            i += 1
            in_class = False
            while i < n:
                c = js_src[i]
                if c == "\\":
                    i += 2
                    continue
                if c == "[":
                    in_class = True
                elif c == "]":
                    in_class = False
                elif c == "/" and not in_class:
                    i += 1
                    while i < n and js_src[i].isalpha():
                        i += 1
                    break
                elif c == "\n":
                    line += 1
                    break
                i += 1
            prev_sig = ")"
            continue

        # Single / double quoted string
        if ch in ("'", '"'):
            quote = ch
            i += 1
            while i < n:
                c = js_src[i]
                if c == "\\":
                    i += 2
                    continue
                if c == "\n":
                    line += 1
                if c == quote:
                    i += 1
                    break
                i += 1
            prev_sig = ")"
            continue

        # Template literal (skip content, tracking nested ${ ... } expressions)
        if ch == "`":
            i += 1
            while i < n:
                c = js_src[i]
                if c == "\\":
                    i += 2
                    continue
                if c == "\n":
                    line += 1
                if c == "`":
                    i += 1
                    break
                if c == "$" and i + 1 < n and js_src[i + 1] == "{":
                    stack.append(("${", line))
                    i += 2
                    prev_sig = "{"
                    break
                i += 1
            if not (stack and stack[-1][0] == "${"):
                prev_sig = ")"
            continue

        if ch in pairs:
            stack.append((ch, line))
            prev_sig = ch
            i += 1
            continue

        if ch in closing:
            if ch == "}" and stack and stack[-1][0] == "${":
                # Resume template literal after closing ${...}
                stack.pop()
                i += 1
                while i < n:
                    c = js_src[i]
                    if c == "\\":
                        i += 2
                        continue
                    if c == "\n":
                        line += 1
                    if c == "`":
                        i += 1
                        prev_sig = ")"
                        break
                    if c == "$" and i + 1 < n and js_src[i + 1] == "{":
                        stack.append(("${", line))
                        i += 2
                        prev_sig = "{"
                        break
                    i += 1
                continue

            if not stack:
                errors.append(f"Line {line}: unexpected closing '{ch}'")
            else:
                open_ch, open_line = stack.pop()
                if open_ch != closing[ch]:
                    errors.append(
                        f"Line {line}: mismatched '{ch}' closing '{open_ch}' from line {open_line}"
                    )
            prev_sig = ch
            i += 1
            continue

        prev_sig = ch
        i += 1

    for open_ch, open_line in stack:
        errors.append(f"Unclosed '{open_ch}' from line {open_line}")
    return errors


def _sample_catalog_dict() -> dict:
    return {
        "schema_version": 2,
        "scenarios": [
            {
                "id": "cam/facing.feature::Facing stock [Example #1: boundary=stock-box]",
                "file_path": "behavior/cam/facing.feature",
                "scenario_line": 22,
                "feature_name": "Facing Operations",
                "scenario_name": "Facing stock [Example #1: boundary=stock-box]",
                "outline_name": "Facing <boundary>",
                "example_row": 1,
                "tags": ["@cam", "smoke", "@cam"],
                "execution_mode": "active",
                "steps": [
                    {
                        "kind": "given",
                        "text": "a prismatic-block 3D model",
                        "template": "a {kind:ModelKind} 3D model",
                        "source_file": "crates/chip-bdd/src/steps/contextual/setup_and_ops.rs",
                        "source_line": 38,
                    },
                    {
                        "kind": "when",
                        "text": "I generate toolpaths for the setup",
                        "template": "I generate toolpaths for the setup",
                        "source_file": "crates/chip-bdd/src/steps/cam_2d/facing_and_pocket.rs",
                        "source_line": 42,
                    },
                    {
                        "kind": "then",
                        "text": "toolpath length is positive",
                        "template": "toolpath length is positive",
                        "source_file": "crates/chip-bdd/src/steps/cam_2d/facing_and_pocket.rs",
                        "source_line": 91,
                    },
                ],
            },
            {
                "id": "cam/facing.feature::Planned rotary facing",
                "file_path": "behavior/cam/facing.feature",
                "scenario_line": 40,
                "feature_name": "Facing Operations",
                "scenario_name": "Planned rotary facing",
                "outline_name": None,
                "example_row": None,
                "tags": ["@cam", "@ignore"],
                "execution_mode": "ignored",
                "steps": [
                    {
                        "kind": "given",
                        "text": "a cylindrical-shaft 3D model",
                        "template": "a {kind:ModelKind} 3D model",
                        "source_file": "crates/chip-bdd/src/steps/contextual/setup_and_ops.rs",
                        "source_line": 38,
                    },
                    {
                        "kind": "when",
                        "text": "an unbound planned step",
                        "template": "an unbound planned step",
                        "source_file": None,
                        "source_line": None,
                    },
                ],
            },
            {
                "id": "gui/disabled.feature::Disabled legacy scenario",
                "file_path": "behavior/gui/disabled.feature",
                "scenario_line": 9,
                "feature_name": "Disabled Cases",
                "scenario_name": "Disabled legacy scenario",
                "outline_name": None,
                "example_row": None,
                "tags": ["@gui", "@disabled"],
                "execution_mode": "disabled",
                "steps": [
                    {
                        "kind": "given",
                        "text": "an open desktop workspace",
                        "template": "an open desktop workspace",
                        "source_file": None,
                        "source_line": None,
                    }
                ],
            },
        ],
    }


class TestCatalogLoading(unittest.TestCase):
    def test_parse_valid_catalog_modes_tags_provenance_and_outline_metadata(self) -> None:
        scenarios = gen.parse_catalog_data(_sample_catalog_dict())
        self.assertEqual(len(scenarios), 3)

        s0, s1, s2 = scenarios
        self.assertEqual(s0.domain, "cam")
        self.assertEqual(s0.rel_path, "cam/facing.feature")
        self.assertEqual(s0.scenario_line, 22)
        self.assertEqual(s0.execution_mode, "active")
        self.assertEqual(s0.tags, ("@cam", "@smoke"))
        self.assertEqual(s0.outline_name, "Facing <boundary>")
        self.assertEqual(s0.example_row, 1)
        self.assertEqual(s0.steps[0].template, "a {kind:ModelKind} 3D model")
        self.assertEqual(
            s0.steps[0].source_file,
            "crates/chip-bdd/src/steps/contextual/setup_and_ops.rs",
        )
        self.assertEqual(s0.steps[0].source_line, 38)

        self.assertEqual(s1.execution_mode, "ignored")
        self.assertEqual(s1.scenario_line, 40)
        self.assertIn("@ignore", s1.tags)
        self.assertIsNone(s1.outline_name)
        self.assertIsNone(s1.example_row)
        self.assertEqual(
            s1.steps[0].source_file,
            "crates/chip-bdd/src/steps/contextual/setup_and_ops.rs",
        )
        self.assertEqual(s1.steps[0].source_line, 38)
        self.assertIsNone(s1.steps[1].source_file)
        self.assertIsNone(s1.steps[1].source_line)

        self.assertEqual(s2.execution_mode, "disabled")
        self.assertEqual(s2.scenario_line, 9)
        self.assertEqual(s2.domain, "gui")
        self.assertIsNone(s2.steps[0].source_file)
        self.assertIsNone(s2.steps[0].source_line)

    def test_reject_invalid_schema_version_mode_step_kind_and_provenance(self) -> None:
        for bad_schema in (1, 99, "2", None):
            bad_ver = _sample_catalog_dict()
            bad_ver["schema_version"] = bad_schema
            with self.subTest(schema_version=bad_schema):
                with self.assertRaises(gen.CatalogLoadError):
                    gen.parse_catalog_data(bad_ver)

        bad_mode = _sample_catalog_dict()
        bad_mode["scenarios"][0]["execution_mode"] = "skipped"
        with self.assertRaises(gen.CatalogLoadError):
            gen.parse_catalog_data(bad_mode)

        bad_kind = _sample_catalog_dict()
        bad_kind["scenarios"][0]["steps"][0]["kind"] = "and"
        with self.assertRaises(gen.CatalogLoadError):
            gen.parse_catalog_data(bad_kind)

        for bad_sc_line in (0, -3, True, None, "22"):
            bad_line = _sample_catalog_dict()
            bad_line["scenarios"][0]["scenario_line"] = bad_sc_line
            with self.subTest(scenario_line=bad_sc_line):
                with self.assertRaises(gen.CatalogLoadError):
                    gen.parse_catalog_data(bad_line)

        # source_line without source_file
        orphan_line = _sample_catalog_dict()
        orphan_line["scenarios"][1]["steps"][1]["source_file"] = None
        orphan_line["scenarios"][1]["steps"][1]["source_line"] = 12
        with self.assertRaises(gen.CatalogLoadError):
            gen.parse_catalog_data(orphan_line)

        # source_file without valid source_line
        for bad_src_line in (None, 0, -1, True):
            missing_line = _sample_catalog_dict()
            missing_line["scenarios"][0]["steps"][0]["source_line"] = bad_src_line
            with self.subTest(source_line=bad_src_line):
                with self.assertRaises(gen.CatalogLoadError):
                    gen.parse_catalog_data(missing_line)

        # Path traversal / absolute / backslash paths rejected
        for bad_path in (
            "../etc/passwd",
            "crates/chip-bdd/../../secret.rs",
            "/abs/path/step.rs",
            r"crates\chip-bdd\src\steps\foo.rs",
            "C:/repo/step.rs",
        ):
            bad_src = _sample_catalog_dict()
            bad_src["scenarios"][0]["steps"][0]["source_file"] = bad_path
            with self.subTest(source_file=bad_path):
                with self.assertRaises(gen.CatalogLoadError):
                    gen.parse_catalog_data(bad_src)

        bad_feat = _sample_catalog_dict()
        bad_feat["scenarios"][0]["file_path"] = "../behavior/cam/facing.feature"
        with self.assertRaises(gen.CatalogLoadError):
            gen.parse_catalog_data(bad_feat)

        with self.assertRaises(gen.CatalogLoadError):
            gen.parse_catalog_data(["not-an-object"])


class TestGithubSourceUrlResolution(unittest.TestCase):
    def test_workspace_cargo_toml_default_repo_resolution(self) -> None:
        self.assertEqual(
            gen.resolve_default_github_repo(REPO_ROOT),
            "https://github.com/rk29/ChipCutter",
        )
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            # Missing Cargo.toml -> fallback
            self.assertEqual(
                gen.resolve_default_github_repo(tmp_path),
                gen.DEFAULT_GITHUB_REPO,
            )
            # Custom Cargo.toml with trailing .git and /
            (tmp_path / "Cargo.toml").write_text(
                '[workspace.package]\nrepository = "https://github.com/acme/ChipFork.git/"\n',
                encoding="utf-8",
            )
            self.assertEqual(
                gen.resolve_default_github_repo(tmp_path),
                "https://github.com/acme/ChipFork",
            )

    def test_validate_github_repo_and_git_ref_and_url_encoding(self) -> None:
        self.assertEqual(
            gen.normalize_and_validate_github_repo("https://github.com/rk29/ChipCutter.git/"),
            "https://github.com/rk29/ChipCutter",
        )
        self.assertEqual(
            gen.build_repo_blob_base("https://github.com/rk29/ChipCutter", "v0.51.0"),
            "https://github.com/rk29/ChipCutter/blob/v0.51.0",
        )
        self.assertEqual(
            gen.build_repo_blob_base("https://github.com/rk29/ChipCutter", "release/v0.51.0"),
            "https://github.com/rk29/ChipCutter/blob/release/v0.51.0",
        )

        # Reject unsafe URLs and schemes
        for bad_repo in (
            "",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "ssh://git@galileo.local/rk29/ChipCutter.git",
            "https://github.com/rk29/ChipCutter?foo=bar",
            "https://github.com/rk29/ChipCutter#frag",
            "https://github.com/rk29/Chip Cutter",
            'https://github.com/rk29/Chip"Cutter',
            "https://github.com/rk29/<script>",
            "https://github.com/",
        ):
            with self.subTest(bad_repo=bad_repo):
                with self.assertRaises(ValueError):
                    gen.normalize_and_validate_github_repo(bad_repo)

        for bad_ref in ("", "main branch", "v0.51.0\"onclick", "../main", "/main", "main/", "a<b>c"):
            with self.subTest(bad_ref=bad_ref):
                with self.assertRaises(ValueError):
                    gen.validate_git_ref(bad_ref)

        base = gen.build_repo_blob_base("https://github.com/rk29/ChipCutter", "main")
        self.assertEqual(
            gen.build_github_source_url(base, "behavior/cam/facing.feature", 22),
            "https://github.com/rk29/ChipCutter/blob/main/behavior/cam/facing.feature#L22",
        )
        self.assertEqual(
            gen.build_github_source_url(base, "crates/chip-bdd/src/steps/cam 2d/file#1.rs", 42),
            "https://github.com/rk29/ChipCutter/blob/main/crates/chip-bdd/src/steps/cam%202d/file%231.rs#L42",
        )
        self.assertEqual(
            gen.build_github_source_url(base, "behavior/cam/facing.feature"),
            "https://github.com/rk29/ChipCutter/blob/main/behavior/cam/facing.feature",
        )


class TestCanonicalTemplatesAndTrieInvariants(unittest.TestCase):
    def test_trie_conservation_with_prefix_scenarios(self) -> None:
        sc_a = gen.ScenarioRecord(
            scenario_id="a.feature::A",
            file_path="behavior/a.feature",
            rel_path="a.feature",
            domain="root",
            feature_name="F",
            scenario_name="A",
            execution_mode="active",
            tags=("@cam",),
            steps=(
                gen.StepRecord("given", "start", "start"),
                gen.StepRecord("when", "act", "act"),
                gen.StepRecord("then", "ok", "ok"),
            ),
        )
        sc_b = gen.ScenarioRecord(
            scenario_id="a.feature::B",
            file_path="behavior/a.feature",
            rel_path="a.feature",
            domain="root",
            feature_name="F",
            scenario_name="B",
            execution_mode="active",
            tags=("@cam",),
            steps=(
                gen.StepRecord("given", "start", "start"),
                gen.StepRecord("when", "act", "act"),
                gen.StepRecord("then", "ok", "ok"),
                gen.StepRecord("then", "extra check", "extra check"),
            ),
        )
        sc_c = gen.ScenarioRecord(
            scenario_id="a.feature::C",
            file_path="behavior/a.feature",
            rel_path="a.feature",
            domain="root",
            feature_name="F",
            scenario_name="C",
            execution_mode="active",
            tags=("@gui",),
            steps=(
                gen.StepRecord("given", "other start", "other start"),
                gen.StepRecord("when", "click", "click"),
                gen.StepRecord("then", "visible", "visible"),
            ),
        )
        trie = gen.build_step_trie([sc_a, sc_b, sc_c], group_by_template=False)
        gen.verify_trie_invariants(trie, 3)

        roots = trie.sorted_children()
        self.assertEqual([(n.text, n.count) for n in roots], [("start", 2), ("other start", 1)])

        ok_node = roots[0].children[("when", "act")].children[("then", "ok")]
        self.assertEqual(ok_node.count, 2)
        self.assertEqual(len(ok_node.terminal_scenarios), 1)
        self.assertEqual(ok_node.children[("then", "extra check")].count, 1)

        ok_node.count = 99
        with self.assertRaises(AssertionError):
            gen.verify_trie_invariants(trie, 3)

    def test_global_and_other_counts_exact_and_canonical_template_modes(self) -> None:
        tpl_model = "a {kind:ModelKind} 3D model"
        tpl_val = "value is {n:u32} mm"
        sc1 = gen.ScenarioRecord(
            scenario_id="f.feature::S1",
            file_path="behavior/f.feature",
            rel_path="f.feature",
            domain="root",
            feature_name="F",
            scenario_name="S1",
            execution_mode="active",
            tags=("@cam",),
            steps=(
                gen.StepRecord("given", "a prismatic-block 3D model", tpl_model),
                gen.StepRecord("when", "shared action", "shared action"),
                gen.StepRecord("when", "shared action", "shared action"),
                gen.StepRecord("then", "done", "done"),
            ),
        )
        sc2 = gen.ScenarioRecord(
            scenario_id="f.feature::S2",
            file_path="behavior/f.feature",
            rel_path="f.feature",
            domain="root",
            feature_name="F",
            scenario_name="S2",
            execution_mode="active",
            tags=("@cam",),
            steps=(
                gen.StepRecord("given", "a prismatic-block 3D model", tpl_model),
                gen.StepRecord("when", "shared action", "shared action"),
                gen.StepRecord("then", "done", "done"),
            ),
        )
        sc3 = gen.ScenarioRecord(
            scenario_id="f.feature::S3",
            file_path="behavior/f.feature",
            rel_path="f.feature",
            domain="root",
            feature_name="F",
            scenario_name="S3",
            execution_mode="active",
            tags=("@cam",),
            steps=(
                gen.StepRecord("given", "a cylindrical-shaft 3D model", tpl_model),
                gen.StepRecord("when", "shared action", "shared action"),
                gen.StepRecord("then", "value is 10 mm", tpl_val),
            ),
        )
        sc4 = gen.ScenarioRecord(
            scenario_id="f.feature::S4",
            file_path="behavior/f.feature",
            rel_path="f.feature",
            domain="root",
            feature_name="F",
            scenario_name="S4",
            execution_mode="active",
            tags=("@cam",),
            steps=(
                gen.StepRecord("given", "start C", "start C"),
                gen.StepRecord("when", "only here", "only here"),
                gen.StepRecord("then", "value is 25 mm", tpl_val),
            ),
        )
        scs = [sc1, sc2, sc3, sc4]

        # Exact mode: 3 distinct starting steps; ("when", "shared action") used by {S1, S2, S3} = 3
        trie_exact = gen.build_step_trie(scs, group_by_template=False)
        gen.verify_trie_invariants(trie_exact, 4)
        global_exact = gen.verify_other_scenario_invariants(
            trie_exact, scs, group_by_template=False
        )
        self.assertEqual(len(trie_exact.children), 3)
        self.assertEqual(global_exact[("when", "shared action")], 3)

        node_a_shared = (
            trie_exact.children[("given", "a prismatic-block 3D model")]
            .children[("when", "shared action")]
        )
        self.assertEqual(node_a_shared.count, 2)
        self.assertEqual(gen.compute_node_other_count(node_a_shared, global_exact), 1)
        node_repeat = node_a_shared.children[("when", "shared action")]
        self.assertEqual(gen.compute_node_other_count(node_repeat, global_exact), 2)

        # Canonical-Template Grouped mode: prismatic-block & cylindrical-shaft merge into 1 starting node (count=3)
        trie_tpl = gen.build_step_trie(scs, group_by_template=True)
        gen.verify_trie_invariants(trie_tpl, 4)
        global_tpl = gen.verify_other_scenario_invariants(
            trie_tpl, scs, group_by_template=True
        )
        self.assertEqual(len(trie_tpl.children), 2)
        self.assertEqual(trie_tpl.children[("given", tpl_model)].count, 3)
        self.assertEqual(global_tpl[("then", tpl_val)], 2)
        node_tpl_val = (
            trie_tpl.children[("given", tpl_model)]
            .children[("when", "shared action")]
            .children[("then", tpl_val)]
        )
        self.assertEqual(gen.compute_node_other_count(node_tpl_val, global_tpl), 1)


class TestPayloadEscapingAndHtmlRendering(unittest.TestCase):
    def test_catalog_file_roundtrip_escaping_overrides_and_check_mode(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            cat_path = tmp_path / "catalog.json"
            catalog = {
                "schema_version": 2,
                "scenarios": [
                    {
                        "id": "gui/escape.feature::Title with </script> <SCRIPT> <!-- \u2028\u2029",
                        "file_path": "behavior/gui/escape.feature",
                        "scenario_line": 14,
                        "feature_name": "Escaping </script> Safety",
                        "scenario_name": "Title with </script> <SCRIPT> <!-- \u2028\u2029",
                        "outline_name": None,
                        "example_row": None,
                        "tags": ["@gui"],
                        "execution_mode": "active",
                        "steps": [
                            {
                                "kind": "given",
                                "text": "an open desktop workspace",
                                "template": "an open desktop workspace",
                                "source_file": "crates/chip-bdd/src/steps/gui/workspace.rs",
                                "source_line": 27,
                            },
                            {
                                "kind": "when",
                                "text": "I inspect 10mm <script>alert(1)</script>",
                                "template": "I inspect {n:u32}mm <script>",
                                "source_file": "crates/chip-bdd/src/steps/gui/workspace.rs",
                                "source_line": 55,
                            },
                            {
                                "kind": "then",
                                "text": "the value is 10mm",
                                "template": "the value is {n:u32}mm",
                                "source_file": "crates/chip-bdd/src/steps/gui/assertions.rs",
                                "source_line": 103,
                            },
                        ],
                    },
                    {
                        "id": "gui/escape.feature::Unbound planned step",
                        "file_path": "behavior/gui/escape.feature",
                        "scenario_line": 28,
                        "feature_name": "Escaping </script> Safety",
                        "scenario_name": "Unbound planned step",
                        "outline_name": "Outline <x>",
                        "example_row": 2,
                        "tags": ["@gui", "@ignore"],
                        "execution_mode": "ignored",
                        "steps": [
                            {
                                "kind": "given",
                                "text": "an unbound planned workspace",
                                "template": "an unbound planned workspace",
                                "source_file": None,
                                "source_line": None,
                            }
                        ],
                    },
                ],
            }
            cat_path.write_text(json.dumps(catalog), encoding="utf-8")
            out_html = tmp_path / "out.html"

            payload, html = gen.generate_step_graph(
                output_html=out_html,
                catalog_file=cat_path,
            )
            _, html2 = gen.generate_step_graph(
                output_html=out_html,
                catalog_file=cat_path,
            )
            self.assertEqual(html, html2)

            self.assertEqual(
                gen.main(
                    [
                        "--catalog-file",
                        str(cat_path),
                        "--output",
                        str(out_html),
                        "--check",
                    ]
                ),
                0,
            )

            m = re.search(
                r'<script id="bdd-graph-data" type="application/json">(.*?)</script>',
                html,
                re.DOTALL,
            )
            self.assertIsNotNone(m)
            assert m is not None
            raw_inline = m.group(1)
            self.assertNotIn("</script", raw_inline.lower())
            self.assertNotIn("<script", raw_inline.lower())
            self.assertNotIn("<!--", raw_inline)
            self.assertNotIn("\u2028", raw_inline)
            self.assertNotIn("\u2029", raw_inline)

            parsed = json.loads(raw_inline)
            self.assertEqual(parsed, payload)
            self.assertEqual(parsed["version"], 3)
            self.assertEqual(
                parsed["repoBlobBase"],
                "https://github.com/rk29/ChipCutter/blob/main",
            )
            self.assertEqual(parsed["summary"]["totalScenarios"], 2)
            self.assertEqual(parsed["summary"]["uniqueSourceFiles"], 2)
            self.assertEqual(
                parsed["sourceFiles"],
                [
                    "crates/chip-bdd/src/steps/gui/assertions.rs",
                    "crates/chip-bdd/src/steps/gui/workspace.rs",
                ],
            )
            self.assertEqual(parsed["scenarios"][0][0], catalog["scenarios"][0]["id"])
            self.assertEqual(parsed["scenarios"][0][6], 14)
            self.assertEqual(len(parsed["scenarios"][0]), 7)
            self.assertEqual(parsed["scenarios"][1][6], 28)
            self.assertEqual(parsed["scenarios"][1][7], 2)
            self.assertIn("I inspect {n:u32}mm <script>", parsed["templates"])

            # Verify unbound step encodes (-1, 0) gracefully while bound steps carry valid indices
            unbound_steps = [st for st in parsed["steps"] if st[1] == "an unbound planned workspace"]
            self.assertEqual(len(unbound_steps), 1)
            self.assertEqual(unbound_steps[0][3], -1)
            self.assertEqual(unbound_steps[0][4], 0)

            bound_steps = [st for st in parsed["steps"] if st[1] == "an open desktop workspace"]
            self.assertEqual(len(bound_steps), 1)
            self.assertEqual(
                parsed["sourceFiles"][bound_steps[0][3]],
                "crates/chip-bdd/src/steps/gui/workspace.rs",
            )
            self.assertEqual(bound_steps[0][4], 27)

            # Custom --github-repo and --git-ref overrides update repoBlobBase deterministically
            out_custom = tmp_path / "custom.html"
            self.assertEqual(
                gen.main(
                    [
                        "--catalog-file",
                        str(cat_path),
                        "--output",
                        str(out_custom),
                        "--github-repo",
                        "https://github.com/example/ChipCutterFork.git/",
                        "--git-ref",
                        "v0.51.0",
                    ]
                ),
                0,
            )
            self.assertEqual(
                gen.main(
                    [
                        "--catalog-file",
                        str(cat_path),
                        "--output",
                        str(out_custom),
                        "--github-repo",
                        "https://github.com/example/ChipCutterFork",
                        "--git-ref",
                        "v0.51.0",
                        "--check",
                    ]
                ),
                0,
            )
            custom_html = out_custom.read_text(encoding="utf-8")
            custom_match = re.search(
                r'<script id="bdd-graph-data" type="application/json">(.*?)</script>',
                custom_html,
                re.DOTALL,
            )
            self.assertIsNotNone(custom_match)
            assert custom_match is not None
            custom_parsed = json.loads(custom_match.group(1))
            self.assertEqual(
                custom_parsed["repoBlobBase"],
                "https://github.com/example/ChipCutterFork/blob/v0.51.0",
            )

            # Invalid --github-repo scheme rejected cleanly
            with self.assertRaises(ValueError):
                gen.generate_step_graph(
                    output_html=out_custom,
                    catalog_file=cat_path,
                    github_repo="javascript:alert(1)",
                )

            # Verify zero external URLs outside embedded data and SVG namespace, and zero runtime fetches
            html_without_data = re.sub(
                r'<script id="bdd-graph-data" type="application/json">.*?</script>',
                "",
                html,
                flags=re.DOTALL,
            ).replace("http://www.w3.org/2000/svg", "")
            self.assertNotIn("https://", html_without_data)
            self.assertNotIn("http://", html_without_data)
            self.assertIsNone(re.search(r"<script\b[^>]*\bsrc\s*=", html, re.IGNORECASE))
            self.assertIsNone(
                re.search(r'<link\b[^>]*\bhref\s*=\s*["\']?https?:', html, re.IGNORECASE)
            )
            self.assertIsNone(re.search(r"@import\s+url\s*\(", html, re.IGNORECASE))
            self.assertIsNone(re.search(r"\bfetch\s*\(", html_without_data))
            self.assertIsNone(re.search(r"\bXMLHttpRequest\b", html_without_data))


class TestRepositoryIntegrationAndDeepLinks(unittest.TestCase):
    def test_live_catalog_generated_html_deep_links_github_links_and_bidirectional_nav(self) -> None:
        html_path = REPO_ROOT / "docs" / "bdd-step-graph.html"
        prog_path = REPO_ROOT / "docs" / "progression.html"
        self.assertTrue(html_path.is_file(), "docs/bdd-step-graph.html must exist")
        self.assertTrue(prog_path.is_file(), "docs/progression.html must exist")

        # Live fetch from Rust `bdd-report --catalog-json`
        scenarios = gen.fetch_catalog_from_bdd_report(REPO_ROOT)
        active = [sc for sc in scenarios if sc.execution_mode == "active"]
        ignored = [sc for sc in scenarios if sc.execution_mode == "ignored"]
        self.assertEqual(len(active), 1392)
        self.assertEqual(len(ignored), 0)

        # Verify conservation & other-scenario invariants in both Exact and Template modes
        active_exact = gen.build_step_trie(active, group_by_template=False)
        active_tpl = gen.build_step_trie(active, group_by_template=True)
        gen.verify_trie_invariants(active_exact, len(active))
        gen.verify_trie_invariants(active_tpl, len(active))
        global_exact = gen.verify_other_scenario_invariants(
            active_exact, active, group_by_template=False
        )
        gen.verify_other_scenario_invariants(
            active_tpl, active, group_by_template=True
        )
        self.assertTrue(
            any(cnt > 10 for cnt in global_exact.values()),
            "Expected reused steps across multiple scenarios in live catalog",
        )
        # Canonical Rust templates must collapse starting steps relative to exact mode
        self.assertLess(len(active_tpl.children), len(active_exact.children))

        # Verify docs/bdd-step-graph.html matches generator output byte-for-byte (`--check`)
        self.assertEqual(gen.main(["--output", str(html_path), "--check"]), 0)

        actual_html = html_path.read_text(encoding="utf-8")
        data_match = re.search(
            r'<script id="bdd-graph-data" type="application/json">(.*?)</script>',
            actual_html,
            re.DOTALL,
        )
        self.assertIsNotNone(data_match)
        assert data_match is not None
        embedded = json.loads(data_match.group(1))
        self.assertEqual(embedded["version"], 3)
        self.assertEqual(
            embedded["repoBlobBase"],
            "https://github.com/rk29/ChipCutter/blob/main",
        )
        self.assertEqual(embedded["summary"]["activeScenarios"], len(active))
        self.assertEqual(embedded["summary"]["ignoredScenarios"], len(ignored))
        self.assertGreater(len(embedded["templates"]), 100)
        self.assertGreater(len(embedded["sourceFiles"]), 20)
        self.assertEqual(embedded["scenarios"][0][0], scenarios[0].scenario_id)

        # Every scenario carries a valid 1-based scenarioLine and resolves to a valid GitHub .feature URL
        source_files = embedded["sourceFiles"]
        steps_table = embedded["steps"]
        for sc_row in embedded["scenarios"]:
            self.assertGreaterEqual(len(sc_row), 7)
            sc_line = sc_row[6]
            self.assertIsInstance(sc_line, int)
            self.assertGreaterEqual(sc_line, 1)
            if sc_row[3] == 0:  # active
                for s_idx in sc_row[5]:
                    st = steps_table[s_idx]
                    self.assertEqual(len(st), 5)
                    self.assertGreaterEqual(st[3], 0)
                    self.assertLess(st[3], len(source_files))
                    self.assertTrue(source_files[st[3]].startswith("crates/chip-bdd/src/"))
                    self.assertGreaterEqual(st[4], 1)

        sample_feature_url = gen.build_github_source_url(
            embedded["repoBlobBase"],
            embedded["features"][embedded["scenarios"][0][1]][0],
            embedded["scenarios"][0][6],
        )
        self.assertRegex(
            sample_feature_url,
            r"^https://github\.com/rk29/ChipCutter/blob/main/behavior/.+\.feature#L\d+$",
        )
        first_step = steps_table[embedded["scenarios"][0][5][0]]
        sample_rust_url = gen.build_github_source_url(
            embedded["repoBlobBase"],
            source_files[first_step[3]],
            first_step[4],
        )
        self.assertRegex(
            sample_rust_url,
            r"^https://github\.com/rk29/ChipCutter/blob/main/crates/chip-bdd/src/.+\.rs#L\d+$",
        )

        # Verify strict HTML tag nesting & balanced JS delimiters
        html_no_scripts = re.sub(
            r"<script\b[^>]*>.*?</script>",
            "<script></script>",
            actual_html,
            flags=re.DOTALL,
        )
        html_no_scripts = re.sub(
            r"<style\b[^>]*>.*?</style>",
            "<style></style>",
            html_no_scripts,
            flags=re.DOTALL,
        )
        tag_parser = _StrictTagNestingParser()
        tag_parser.feed(html_no_scripts)
        self.assertEqual(tag_parser.errors, [], f"HTML tag nesting errors: {tag_parser.errors}")
        self.assertEqual(tag_parser.stack, [], f"Unclosed HTML tags: {tag_parser.stack}")

        script_blocks = re.findall(r"<script>(.*?)</script>", actual_html, re.DOTALL)
        self.assertEqual(len(script_blocks), 1)
        js_code = script_blocks[0]
        js_errors = _check_js_delimiter_balance(js_code)
        self.assertEqual(js_errors, [], f"JS delimiter errors: {js_errors}")

        # Verify every static document.getElementById("...") exists in HTML
        html_ids = set(re.findall(r'\bid="([^"]+)"', actual_html))
        js_ids = set(re.findall(r'document\.getElementById\("([^"]+)"\)', js_code))
        dynamic_ids = {"insp-toggle-expand", "insp-focus-node"}
        missing_ids = js_ids - html_ids - dynamic_ids
        self.assertEqual(missing_ids, set(), f"Missing HTML element IDs: {missing_ids}")

        # Verify every target="_blank" anchor sets rel="noopener noreferrer"
        blank_anchors = re.findall(r'<a\b[^>]*target="_blank"[^>]*>', actual_html)
        self.assertGreaterEqual(len(blank_anchors), 5)
        for anchor in blank_anchors:
            self.assertIn('rel="noopener noreferrer"', anchor)

        # Verify "+N other", canonical template grouping, deep-linking, GitHub links, & back-link
        for token in (
            "legend-chip other",
            "node-other-pill",
            "stepGlobalScenarios",
            "getOtherScenarioIndices",
            "Group by step template",
            "DATA.templates",
            "DATA.repoBlobBase",
            "DATA.sourceFiles",
            "buildGithubBlobUrl",
            "getNodeSourceLocation",
            "formatShortRustPath",
            "link-trace-feature",
            "View .feature",
            "View Rust step",
            "rs-badge-link",
            "ext-link-btn",
            "ext-link-pill",
            "tooltip-source",
            "Unbound (@ignore)",
            'target="_blank" rel="noopener noreferrer"',
            "readScenarioParamFromUrl",
            "openDeepLinkedScenario",
            "hashchange",
            "history.replaceState",
            "copy-link-btn",
            "btn-copy-trace-link",
            "notice-banner",
            'href="./progression.html"',
        ):
            with self.subTest(token=token):
                self.assertIn(token, actual_html)

        # Verify zero external URLs outside embedded data and SVG namespace, and zero runtime fetches
        html_without_data = re.sub(
            r'<script id="bdd-graph-data" type="application/json">.*?</script>',
            "",
            actual_html,
            flags=re.DOTALL,
        ).replace("http://www.w3.org/2000/svg", "")
        self.assertNotIn("https://", html_without_data)
        self.assertNotIn("http://", html_without_data)
        self.assertIsNone(re.search(r"<script\b[^>]*\bsrc\s*=", actual_html, re.IGNORECASE))
        self.assertIsNone(
            re.search(r'<link\b[^>]*\bhref\s*=\s*["\']?https?:', actual_html, re.IGNORECASE)
        )
        self.assertIsNone(re.search(r"@import\s+url\s*\(", actual_html, re.IGNORECASE))
        self.assertIsNone(re.search(r"\bfetch\s*\(", html_without_data))
        self.assertIsNone(re.search(r"\bXMLHttpRequest\b", html_without_data))

        # Verify bidirectional navigation from docs/progression.html -> bdd-step-graph.html
        prog_html = prog_path.read_text(encoding="utf-8")
        self.assertIn('href="./bdd-step-graph.html"', prog_html)
        self.assertIn("Explore Interactive Step Graph", prog_html)

    def test_update_progression_forwards_github_repo_and_git_ref(self) -> None:
        from unittest import mock
        import update_progression as up  # noqa: E402

        fake_out = REPO_ROOT / "docs" / "bdd-step-graph.html"
        with mock.patch.object(gen, "generate_step_graph", return_value=({"summary": {}}, "<html/>")) as patched:
            up.refresh_bdd_step_graph(REPO_ROOT, fake_out)
            patched.assert_called_once_with(output_html=fake_out, repo_root=REPO_ROOT)

        with mock.patch.object(gen, "generate_step_graph", return_value=({"summary": {}}, "<html/>")) as patched:
            up.refresh_bdd_step_graph(
                REPO_ROOT,
                fake_out,
                github_repo="https://github.com/example/ChipCutter",
                git_ref="v0.51.0",
            )
            patched.assert_called_once_with(
                output_html=fake_out,
                repo_root=REPO_ROOT,
                github_repo="https://github.com/example/ChipCutter",
                git_ref="v0.51.0",
            )


if __name__ == "__main__":
    unittest.main()
