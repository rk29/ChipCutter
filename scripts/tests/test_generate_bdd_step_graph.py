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
        "schema_version": 1,
        "scenarios": [
            {
                "id": "cam/facing.feature::Facing stock [Example #1: boundary=stock-box]",
                "file_path": "behavior/cam/facing.feature",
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
                    },
                    {
                        "kind": "when",
                        "text": "I generate toolpaths for the setup",
                        "template": "I generate toolpaths for the setup",
                    },
                    {
                        "kind": "then",
                        "text": "toolpath length is positive",
                        "template": "toolpath length is positive",
                    },
                ],
            },
            {
                "id": "cam/facing.feature::Planned rotary facing",
                "file_path": "behavior/cam/facing.feature",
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
                    },
                    {
                        "kind": "when",
                        "text": "an unbound planned step",
                        "template": "an unbound planned step",
                    },
                ],
            },
            {
                "id": "gui/disabled.feature::Disabled legacy scenario",
                "file_path": "behavior/gui/disabled.feature",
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
                    }
                ],
            },
        ],
    }


class TestCatalogLoading(unittest.TestCase):
    def test_parse_valid_catalog_modes_tags_and_outline_metadata(self) -> None:
        scenarios = gen.parse_catalog_data(_sample_catalog_dict())
        self.assertEqual(len(scenarios), 3)

        s0, s1, s2 = scenarios
        self.assertEqual(s0.domain, "cam")
        self.assertEqual(s0.rel_path, "cam/facing.feature")
        self.assertEqual(s0.execution_mode, "active")
        self.assertEqual(s0.tags, ("@cam", "@smoke"))
        self.assertEqual(s0.outline_name, "Facing <boundary>")
        self.assertEqual(s0.example_row, 1)
        self.assertEqual(s0.steps[0].template, "a {kind:ModelKind} 3D model")

        self.assertEqual(s1.execution_mode, "ignored")
        self.assertIn("@ignore", s1.tags)
        self.assertIsNone(s1.outline_name)
        self.assertIsNone(s1.example_row)

        self.assertEqual(s2.execution_mode, "disabled")
        self.assertEqual(s2.domain, "gui")

    def test_reject_invalid_schema_version_mode_and_step_kind(self) -> None:
        bad_ver = _sample_catalog_dict()
        bad_ver["schema_version"] = 99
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

        with self.assertRaises(gen.CatalogLoadError):
            gen.parse_catalog_data(["not-an-object"])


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
    def test_catalog_file_roundtrip_escaping_and_check_mode(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            cat_path = tmp_path / "catalog.json"
            catalog = {
                "schema_version": 1,
                "scenarios": [
                    {
                        "id": "gui/escape.feature::Title with </script> <SCRIPT> <!-- \u2028\u2029",
                        "file_path": "behavior/gui/escape.feature",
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
                            },
                            {
                                "kind": "when",
                                "text": "I inspect 10mm <script>alert(1)</script>",
                                "template": "I inspect {n:u32}mm <script>",
                            },
                            {
                                "kind": "then",
                                "text": "the value is 10mm",
                                "template": "the value is {n:u32}mm",
                            },
                        ],
                    }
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
            self.assertEqual(parsed["version"], 2)
            self.assertEqual(parsed["summary"]["totalScenarios"], 1)
            self.assertEqual(parsed["scenarios"][0][0], catalog["scenarios"][0]["id"])
            self.assertIn("I inspect {n:u32}mm <script>", parsed["templates"])

            scrubbed = html.replace("http://www.w3.org/2000/svg", "")
            self.assertNotIn("https://", scrubbed)
            self.assertNotIn("http://", scrubbed)


class TestRepositoryIntegrationAndDeepLinks(unittest.TestCase):
    def test_live_catalog_generated_html_deep_links_and_bidirectional_nav(self) -> None:
        html_path = REPO_ROOT / "docs" / "bdd-step-graph.html"
        prog_path = REPO_ROOT / "docs" / "progression.html"
        self.assertTrue(html_path.is_file(), "docs/bdd-step-graph.html must exist")
        self.assertTrue(prog_path.is_file(), "docs/progression.html must exist")

        # Live fetch from Rust `bdd-report --catalog-json`
        scenarios = gen.fetch_catalog_from_bdd_report(REPO_ROOT)
        active = [sc for sc in scenarios if sc.execution_mode == "active"]
        ignored = [sc for sc in scenarios if sc.execution_mode == "ignored"]
        self.assertEqual(len(active), 1332)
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
        self.assertEqual(embedded["summary"]["activeScenarios"], len(active))
        self.assertEqual(embedded["summary"]["ignoredScenarios"], len(ignored))
        self.assertGreater(len(embedded["templates"]), 100)
        self.assertEqual(embedded["scenarios"][0][0], scenarios[0].scenario_id)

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

        # Verify "+N other", canonical template grouping, deep-linking, copy-link, & back-link
        for token in (
            "legend-chip other",
            "node-other-pill",
            "stepGlobalScenarios",
            "getOtherScenarioIndices",
            "Group by step template",
            "DATA.templates",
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

        # Verify zero external URLs outside embedded data and SVG namespace
        html_without_data = re.sub(
            r'<script id="bdd-graph-data" type="application/json">.*?</script>',
            "",
            actual_html,
            flags=re.DOTALL,
        ).replace("http://www.w3.org/2000/svg", "")
        self.assertNotIn("https://", html_without_data)
        self.assertNotIn("http://", html_without_data)

        # Verify bidirectional navigation from docs/progression.html -> bdd-step-graph.html
        prog_html = prog_path.read_text(encoding="utf-8")
        self.assertIn('href="./bdd-step-graph.html"', prog_html)
        self.assertIn("Explore Interactive Step Graph", prog_html)


if __name__ == "__main__":
    unittest.main()
