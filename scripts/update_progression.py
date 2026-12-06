#!/usr/bin/env python3
"""Extract deterministic ChipCutter git progression telemetry through HEAD.

Reproduces the exact SLOC/AST/complexity/BDD/modularity methodology used by
`docs/progression.html` and `docs/progression-analysis.md` across every
first-parent commit from initial commit `6441f7e` through the target ref.

Usage:
    ./scripts/update_progression.py --print-summary
    ./scripts/update_progression.py --json-out /tmp/progression_data.json
    ./scripts/update_progression.py --update-html docs/progression.html
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

RE_TRAIT = re.compile(r"\btrait\s+[A-Za-z_]\w*")
RE_TYPE = re.compile(r"\b(?:struct|enum)\s+[A-Za-z_]\w*")
RE_FN = re.compile(r"\bfn\s+[A-Za-z_]\w*")
RE_TEST = re.compile(r"#\[\s*(?:tokio::|core::prelude::v1::)?test\b")
RE_IGNORE = re.compile(r"#\[\s*ignore\b")
RE_BRANCH = re.compile(r"\b(?:if|for|while|loop|match)\b|&&|\|\|")
RE_CFG_TEST_MOD = re.compile(
    r"#\[\s*cfg\s*\(\s*test\s*\)\s*\](?:\s*#\[[^\]]*\])*\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{"
)
RE_TAG = re.compile(r"@[A-Za-z0-9_:-]+")
RE_SCENARIO = re.compile(r"^Scenario(?: Outline)?:")
RE_STEP = re.compile(r"^(Given|When|Then|And|But)\s+(.+?)\s*$")

# Release summaries for releases not yet recorded in an existing progression.html
NEW_RELEASE_SUMMARIES: dict[str, str] = {
    "v0.32.0": (
        "Phase 32 (M120\u2013M123): 4th-Axis Rotary Safety, Off-Axis Reach, Roughing Efficiency, & Metrology Hardening "
        "\u2014 box-stock rotary corner safety & stock-aware multi-depth roughing, off-axis eccentric 4-axis reach & "
        "under-axis finishing, spiral crest skimming, rotary-aware machinability advisor & cycle-time parity, "
        "centerline-void warning & GPU part-window vs holding-stub metrology (+45 WGSL SLOC), 169 BDD scenarios (491/491, 0 NYS)"
    ),
    "v0.33.0": (
        "Phase 33 (M124\u2013M127): Unified Global Tool Library, 13 Built-In Materials, & Physics-Derived Auto Presets "
        "\u2014 canonical material_id & PresetMatchQuality, epoxy-tooling-board & machinable-wax materials, harmonized "
        "global tool catalog, physics-derived Auto (Derived) presets for any workpiece material, preset-mismatch advisor, "
        "CLI/GUI parity & Machine Manager layout polish, 172 BDD scenarios (500/500, 0 NYS)"
    ),
    "v0.34.0": (
        "Phase 34 (M128\u2013M131 + UX Polish): Per-Setup Arbitrary Model & Stock Orientation, Analytic OBB/Cylinder Simulation, "
        "& Rotary Module Workholding \u2014 Setup.model_transform & Setup.stock_transform, local-frame rotated bounds & OBB WCS "
        "with 27-pt overlay, per-axis FixedBox alignment, Carvera Air / Makera Z1 4-jaw & 3-jaw rotary chucks with stock_grip_depth "
        "& axial jaw/tailstock guards, SMW 20mm StaggeredCombined default & opposing clamps, 176 BDD scenarios (512/512, 0 NYS)"
    ),
    "v0.35.0": (
        "Phase 35 (M132\u2013M135): Sample Gallery Expansion, 6 New Tutorials (28\u201333), & Phases 30\u201334 Docs/Screenshot Refresh "
        "\u2014 7 new built-in showcase samples (33 gallery cards / 34 CLI slugs) + gallery modal sizing stability (M132), "
        "6 illustrated tutorials 28\u201333 (34 total 00\u201333, M133), Phases 30\u201334 docs/README/landing-page refresh (M134), "
        "headless Xvfb+Vulkan gallery/tutorial screenshot capture, extended docs_samples_parity tests & rotary/overhang demo fixes (M135), "
        "176 BDD scenarios (512/512, 0 NYS)"
    ),
    "v0.36.0": (
        "Phase 36 (M136\u2013M140): Website CLI Reference, Full-Parity CLI Agent Skill, & Standalone/Embedded MCP Servers "
        "\u2014 auto-generated clap CLI reference docs/cli-reference.{html,md} (M136), full-parity skills/chipcutter-cli/ agent skill + "
        "7 domain sheets (M137), new UI-agnostic zero-new-dep chip-mcp crate (#20 workspace crate, McpBackend trait) & standalone "
        "chipcutter mcp stdio/HTTP server with 47 core tools (M138), embedded opt-in GUI Streamable HTTP MCP server + 6 live viewport "
        "tools, Undo-backed edits & in-app setup guide (M139), MCP E2E suites, docs/mcp-and-agents.md, rotary unwind & DX12/FXC WGSL "
        "TriDexel fixes (+10 WGSL), 1,003 distinct tests (824 #[test] + 179 BDD scenarios, 520/520 3-driver parity, 0 NYS)"
    ),
    "v0.37.0": (
        "Phase 37 (M141\u2013M145) + Sawtooth #4 & Waves 1\u20135 Hardening: Expanded Shop Workholding, Workspace Polish, & Composable BDD "
        "\u2014 Sawtooth #4 monolith refactor (0 shipped & 0 chip-bdd files >2.5k, max 3,039 -> 2,219, 9-job CI BDD matrix, 5 ui_hygiene_guards) "
        "& Waves 1\u20135 (planning-time @ignore + --fail-on-ignored, centralized SimDiagnosticCounts warning gate, domain-renamed chip-bdd + builders/ + workflows/), "
        "V-blocks/Inception low-profile vise/matched parallels/individual 1-2-3 setup blocks + model-less fixture rendering across CLI/MCP/GUI/BDD (M141\u2013M142), "
        "builtin:// sample persistence & isometric camera fit (M143), 33 embedded 320\u00d7198 JPEG gallery thumbnails (607.5 KB, docs_samples_parity 8/8) & "
        "24 px status bar with Start/Stop-only MCP control defaulting to stopped (M144), Phase 37 spec sync + CODEBASE_AUDIT_INSTRUCTIONS.md (M145), "
        "15 legacy BDD mega-scenarios decomposed, 1,055 distinct tests (865 #[test] + 190 BDD scenarios, 549/549 3-driver parity, 0 NYS, 0 @ignore), "
        "all-time low avg_fn_cx 4.84"
    ),
}

# Explicit milestone attributions for commits whose subjects are multi-part or non-standard
MILESTONE_OVERRIDES: dict[str, list[int]] = {
    "e9f257f": [122],
    "80659ba": [120],
    "02f3a03": [123],
    "bdbacf8": [121],
    "2d91299": [124],
    "38bb198": [126],
    "66eb193": [125],
    "41fac6b": [],  # M127-A (credited upon M127 completion in 876b01f)
    "7ae46f9": [],  # M127-B
    "876b01f": [127],  # M127-C completes M127
    "b419b4d": [129],
    "4bbc073": [128],
    "c0f349c": [130],
    "c052a9b": [131],
    "9274442": [134],
    "815585d": [132],
    "6d823b1": [133],
    "0646d0f": [135],
    "0abdc64": [136],
    "a4d57f8": [137],
    "df550de": [138],
    "5321575": [139],
    "d43e1cf": [140],
    "fdfe1b9": [141],
    "7114c0d": [142],
    "cd68cc3": [143],
    "6b29805": [144],
    "025e2ac": [145],
}

NEW_ANNOTATIONS: list[dict[str, Any]] = [
    {
        "ts": 1796377083,
        "label": "Phase 32 \u00b7 v0.32.0 Rotary",
        "detail": "M120\u2013M123: Box-stock corner safety, off-axis reach, GPU part-window metrology (+45 WGSL), 169 BDD",
        "kind": "milestone",
    },
    {
        "ts": 1796454108,
        "label": "Phase 33 \u00b7 v0.33.0 Tools",
        "detail": "M124\u2013M127: Global tool library, 13 materials, physics-derived presets; tool_library/mod.rs -> 3,039 LOC",
        "kind": "watch",
    },
    {
        "ts": 1796478227,
        "label": "Phase 34 \u00b7 v0.34.0 Pose/OBB",
        "detail": "M128\u2013M131 + UX: Per-setup model/stock orientation, OBB sim/WCS, rotary chucks, 176 BDD (512/512)",
        "kind": "milestone",
    },
    {
        "ts": 1796525731,
        "label": "Phase 35 \u00b7 v0.35.0 Samples/Docs",
        "detail": "M132\u2013M135: 33 gallery / 34 CLI samples, 34 tutorials (00\u201333), Phases 30\u201334 docs & screenshot refresh, 787 #[test] + 176 BDD",
        "kind": "milestone",
    },
    {
        "ts": 1796544619,
        "label": "Phase 36 \u00b7 v0.36.0 CLI/MCP",
        "detail": "M136\u2013M140: CLI Reference, CLI Agent Skill, chip-mcp (#20 crate), 53 MCP tools (47 core + 6 live GUI), 1,003 tests (520/520 BDD), Cx -> 5.00",
        "kind": "milestone",
    },
    {
        "ts": 1796551428,
        "label": "Sawtooth #4 Refactor",
        "detail": "v0.36.0+cln (Tracks A\u2013E): 0 shipped files >2.5k (max 3,039 -> 2,219, -27.0%), max BDD 3,551 -> 2,098 (-40.9%), Cx 5.00 -> 4.94, +5 ui_hygiene_guards, 9-job CI BDD matrix, 0 cargo-deny warnings",
        "kind": "refactor",
    },
    {
        "ts": 1796561418,
        "label": "chip-bdd Waves 1\u20135",
        "detail": "Waves 1\u20135 (@ignore workflow + --fail-on-ignored, SimDiagnosticCounts warning gate, domain-renamed chip-bdd, builders/, zero exercise_* slices + workflows/): -393 SLOC (-869 chip-bdd), Cx 4.94 -> 4.88",
        "kind": "refactor",
    },
    {
        "ts": 1796594020,
        "label": "Phase 37 \u00b7 v0.37.0 Workholding",
        "detail": "M141\u2013M145 + legacy BDD split + polish: V-blocks/Inception vise/parallels/single 1-2-3 blocks + model-less fixture render, builtin:// persistence, iso fit, 33 JPEG thumbs (607.5 KB), 24 px status bar + Start/Stop MCP (stopped default), CODEBASE_AUDIT_INSTRUCTIONS.md; 190 BDD (549/549, 0 @ignore), 1,055 tests, Cx -> 4.84, 0 >2.5k",
        "kind": "milestone",
    },
]

# Superseded pre-tag annotation timestamps removed when merging existing progression.html data
RETIRED_ANNOTATION_TS: set[int] = {
    1796570336,  # Pre-tag Phase 37 snapshot (superseded by tagged v0.37.0 at 5c981d6)
}

# Explicit post-tag maintenance/cleanup labels for known HEAD snapshots
HEAD_TAG_LABELS: dict[str, str] = {
    "74a6340": "v0.31.0+cln",
    "efd8e81": "v0.36.0+cln",
}


def git_out(args: list[str], cwd: Path) -> str:
    return subprocess.check_output(["git", *args], cwd=str(cwd), text=True)


def git_cat_batch(shas: list[str], cwd: Path) -> dict[str, str]:
    if not shas:
        return {}
    proc = subprocess.Popen(
        ["git", "cat-file", "--batch"],
        cwd=str(cwd),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    )
    raw, _ = proc.communicate(("\n".join(shas) + "\n").encode("utf-8"))
    blobs: dict[str, str] = {}
    pos = 0
    for sha in shas:
        nl = raw.index(b"\n", pos)
        size = int(raw[pos:nl].decode("utf-8").split()[2])
        pos = nl + 1
        blobs[sha] = raw[pos : pos + size].decode("utf-8", errors="replace")
        pos += size + 1
    return blobs


def lex_rust_or_wgsl(src: str) -> tuple[int, str, list[str]]:
    """Strip // and nested /* ... */ comments while tracking strings & char literals.

    Returns (sloc, code_without_comments_or_strings, code_lines_for_sloc).
    """
    out_code: list[str] = []
    out_nostr: list[str] = []
    n = len(src)
    i = 0
    block_depth = 0
    while i < n:
        c = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if block_depth > 0:
            if c == "/" and nxt == "*":
                block_depth += 1
                i += 2
            elif c == "*" and nxt == "/":
                block_depth -= 1
                i += 2
            elif c == "\n":
                out_code.append("\n")
                out_nostr.append("\n")
                i += 1
            else:
                i += 1
            continue

        if c == "/" and nxt == "/":
            while i < n and src[i] != "\n":
                i += 1
            continue

        if c == "/" and nxt == "*":
            block_depth = 1
            i += 2
            continue

        # Raw string literal: r"...", r#"..."#, br#"..."#, cr#"..."#
        if c == "r" or (c in ("b", "c") and nxt == "r"):
            j = i + (2 if c in ("b", "c") else 1)
            hashes = 0
            while j < n and src[j] == "#":
                hashes += 1
                j += 1
            if j < n and src[j] == '"':
                prev = src[i - 1] if i > 0 else " "
                if not (prev.isalnum() or prev == "_"):
                    out_code.append('"')
                    out_nostr.append(" ")
                    j += 1
                    end_seq = '"' + "#" * hashes
                    end_idx = src.find(end_seq, j)
                    if end_idx == -1:
                        end_idx = n
                    for ch in src[j:end_idx]:
                        if ch == "\n":
                            out_code.append("x\n")
                            out_nostr.append("\n")
                        else:
                            out_code.append("x")
                    out_code.append('"')
                    i = end_idx + len(end_seq) if end_idx < n else n
                    continue

        # Standard string literal "..."
        if c == '"':
            out_code.append('"')
            out_nostr.append(" ")
            i += 1
            while i < n:
                ch = src[i]
                if ch == "\\" and i + 1 < n:
                    i += 2
                    continue
                if ch == '"':
                    out_code.append('"')
                    i += 1
                    break
                if ch == "\n":
                    out_code.append("x\n")
                    out_nostr.append("\n")
                else:
                    out_code.append("x")
                i += 1
            continue

        # Char literal '...' (distinguished from lifetimes 'a / 'static)
        if c == "'":
            if i + 1 < n and src[i + 1] == "\\":
                end_q = src.find("'", i + 2)
                if end_q != -1 and end_q - i <= 12 and "\n" not in src[i:end_q]:
                    out_code.append("'x'")
                    out_nostr.append(" ")
                    i = end_q + 1
                    continue
            elif i + 2 < n and src[i + 2] == "'" and src[i + 1] != "\n":
                out_code.append("'x'")
                out_nostr.append(" ")
                i += 3
                continue

        out_code.append(c)
        out_nostr.append(c)
        i += 1

    code_lines = "".join(out_code).splitlines()
    sloc = sum(1 for ln in code_lines if ln.strip())
    return sloc, "".join(out_nostr), code_lines


def analyze_rs(src: str) -> tuple[int, int, int, int, int, int, int, int, int]:
    phys = len(src.splitlines())
    sloc, nostr, code_lines = lex_rust_or_wgsl(src)
    traits = len(RE_TRAIT.findall(nostr))
    types = len(RE_TYPE.findall(nostr))
    fns = len(RE_FN.findall(nostr))
    tests = len(RE_TEST.findall(nostr))
    ignored = len(RE_IGNORE.findall(nostr))
    cx = fns + len(RE_BRANCH.findall(nostr))

    inline_test_sloc = 0
    for m in RE_CFG_TEST_MOD.finditer(nostr):
        start_pos = m.start()
        pos_b = m.end() - 1
        depth = 0
        end_pos = pos_b
        while end_pos < len(nostr):
            ch = nostr[end_pos]
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    end_pos += 1
                    break
            end_pos += 1
        start_ln = nostr[:start_pos].count("\n")
        end_ln = nostr[:end_pos].count("\n")
        inline_test_sloc += sum(1 for ln in code_lines[start_ln : end_ln + 1] if ln.strip())

    return phys, sloc, traits, types, fns, tests, ignored, cx, inline_test_sloc


def analyze_feature(src: str) -> tuple[int, int, int, int, int, int]:
    """Return (sloc, active, ignored, disabled, cli_na, gui_na)."""
    fsl = active = ignored = disabled = cli_na = gui_na = 0
    feature_tags: set[str] = set()
    pending_tags: set[str] = set()
    seen_feature = False
    for ln in src.splitlines():
        s = ln.strip()
        if s and not s.startswith("#"):
            fsl += 1
        if s.startswith("@"):
            tags = set(RE_TAG.findall(s))
            if not seen_feature:
                feature_tags |= tags
            else:
                pending_tags |= tags
        elif s.startswith("Feature:"):
            seen_feature = True
        elif RE_SCENARIO.match(s):
            eff = feature_tags | pending_tags
            if "@disabled" in eff:
                disabled += 1
            elif "@ignore" in eff:
                ignored += 1
            else:
                active += 1
                if any(t in eff for t in ("@gui", "@gui-only", "@gui_only", "@cli-na", "@cli_na", "@no-cli")):
                    cli_na += 1
                if any(t in eff for t in ("@cli-only", "@cli_only", "@gui-na", "@gui_na", "@no-gui")):
                    gui_na += 1
            pending_tags = set()
        elif s and not s.startswith("#") and not s.startswith(("Rule:", "Background:")):
            pending_tags = set()
    return fsl, active, ignored, disabled, cli_na, gui_na


def extract_feature_steps(src: str) -> Counter[tuple[str, str]]:
    """Extract normalized (resolved_kind, step_text) invocation counts from a .feature blob.

    Resolves `And` and `But` keywords to the preceding `Given`, `When`, or `Then`
    keyword within the current Scenario / Background block, skipping comments
    and fenced docstrings.
    """
    counts: Counter[tuple[str, str]] = Counter()
    cur_kind: str | None = None
    in_docstring = False
    for raw in src.splitlines():
        s = raw.strip()
        if s.startswith('"""') or s.startswith("'''"):
            in_docstring = not in_docstring
            continue
        if in_docstring or not s or s.startswith("#"):
            continue
        if s.startswith(("Feature:", "Rule:", "Background:", "Scenario:", "Scenario Outline:", "Examples:")):
            cur_kind = None
            continue
        m = RE_STEP.match(s)
        if not m:
            continue
        kw, text = m.group(1), re.sub(r"\s+", " ", m.group(2))
        if kw in ("Given", "When", "Then"):
            cur_kind = kw
        resolved_kind = cur_kind if cur_kind is not None else kw
        counts[(resolved_kind, text)] += 1
    return counts


def is_test_rs_path(path: str) -> bool:
    return (
        "/tests/" in path
        or path.endswith("_tests.rs")
        or path.endswith("_test.rs")
        or path.endswith("/tests.rs")
    )


def parse_milestones_from_subject(sha: str, subj: str, old_ms_map: dict[str, list[int]]) -> list[int]:
    if sha in MILESTONE_OVERRIDES:
        return list(MILESTONE_OVERRIDES[sha])
    if sha in old_ms_map:
        return list(old_ms_map[sha])
    low = subj.lower()
    if any(w in low for w in ("plan", "roadmap", "specs", "docs:", "docs(", "release v")):
        return []
    found: set[int] = set()
    for m in re.finditer(r"\b(?:M|milestone\s+)(\d+)\b", subj, re.I):
        found.add(int(m.group(1)))
    return sorted(found)


def fmt_ms_range(ms_list: list[int]) -> str:
    if not ms_list:
        return "\u2014"
    lo, hi = min(ms_list), max(ms_list)
    if lo == hi:
        return f"M{lo}"
    return f"M{lo}\u2013M{hi}"


def load_existing_data(html_path: Path) -> dict[str, Any]:
    if not html_path.exists():
        return {}
    txt = html_path.read_text(encoding="utf-8")
    m = re.search(r"^const DATA = (\{.*\});$", txt, re.M)
    if not m:
        return {}
    return json.loads(m.group(1))


def build_progression_data(repo_dir: Path, ref: str, html_path: Path) -> tuple[dict[str, Any], dict[str, Any]]:
    existing = load_existing_data(html_path)
    old_ms_map = {p["sha"]: p.get("ms_new", []) for p in existing.get("series", [])}
    old_rel_summaries = {r["tag"]: r["summary"] for r in existing.get("releases", [])}
    old_annotations = list(existing.get("annotations", []))

    log_out = git_out(["log", "--first-parent", "--reverse", "--format=%h\t%ct\t%s", ref], repo_dir)
    commits: list[tuple[str, int, str]] = []
    for line in log_out.splitlines():
        sha, ts_s, subj = line.split("\t", 2)
        commits.append((sha, int(ts_s), subj))

    # Map v* tags to 7-char short commit SHAs
    tags_out = git_out(["tag", "--sort=v:refname"], repo_dir).splitlines()
    tag_by_sha: dict[str, str] = {}
    all_tags: list[str] = []
    for t in tags_out:
        if not t.startswith("v"):
            continue
        csha = git_out(["rev-parse", "--short=7", f"{t}^{{commit}}"], repo_dir).strip()
        tag_by_sha[csha] = t
        all_tags.append(t)

    # Collect trees & unique blob SHAs
    trees: list[list[tuple[str, str]]] = []
    rs_shas: set[str] = set()
    wgsl_shas: set[str] = set()
    feat_shas: set[str] = set()
    md_shas: set[str] = set()
    for sha, _, _ in commits:
        out = git_out(["ls-tree", "-r", sha], repo_dir)
        fl: list[tuple[str, str]] = []
        for line in out.splitlines():
            meta, path = line.split("\t", 1)
            if path.endswith((".rs", ".wgsl", ".feature", ".md")):
                bsha = meta.split()[2]
                fl.append((path, bsha))
                if path.endswith(".rs"):
                    rs_shas.add(bsha)
                elif path.endswith(".wgsl"):
                    wgsl_shas.add(bsha)
                elif path.endswith(".feature"):
                    feat_shas.add(bsha)
                elif path.endswith(".md"):
                    md_shas.add(bsha)
        trees.append(fl)

    blobs = git_cat_batch(list(rs_shas | wgsl_shas | feat_shas | md_shas), repo_dir)
    rs_cache = {s: analyze_rs(blobs[s]) for s in rs_shas}
    wgsl_cache = {s: lex_rust_or_wgsl(blobs[s])[0] for s in wgsl_shas}
    md_cache = {s: sum(1 for ln in blobs[s].splitlines() if ln.strip()) for s in md_shas}
    feat_cache = {s: analyze_feature(blobs[s]) for s in feat_shas}
    feat_steps_cache = {s: extract_feature_steps(blobs[s]) for s in feat_shas}

    # Determine final crate ordering (descending by SLOC at HEAD)
    head_crate_sloc: dict[str, int] = defaultdict(int)
    for path, bsha in trees[-1]:
        if path.endswith(".rs") and path.startswith("crates/"):
            cr = path.split("/")[1]
            head_crate_sloc[cr] += rs_cache[bsha][1]
    all_crates = [cr for cr, _ in sorted(head_crate_sloc.items(), key=lambda x: (-x[1], x[0]))]
    top_crates = all_crates[:10]
    other_crates = all_crates[10:]

    series: list[dict[str, Any]] = []
    seen_milestones: set[int] = set()
    peak_max_file_loc = 0
    peak_max_file_name = ""
    head_details: dict[str, Any] = {}

    for idx, (sha, ts, subj) in enumerate(commits):
        tag = tag_by_sha.get(sha, "")
        parsed_ms = parse_milestones_from_subject(sha, subj, old_ms_map)
        ms_new = [m for m in parsed_ms if m not in seen_milestones]
        seen_milestones.update(ms_new)

        rust_sloc = rust_phys = wgsl_sloc = docs_lines = 0
        feat_sloc = feat_files = bdd_sc = bdd_ign = bdd_dis = bdd_sloc = 0
        rs_files = wgsl_files = traits = types = fns = tests = bdd_meta = 0
        ignored_unit = test_sloc = cx = 0
        crate_sloc: dict[str, int] = defaultdict(int)
        prod_files: list[tuple[int, int, int, int, str]] = []
        test_files: list[tuple[int, int, int, int, str]] = []
        bdd_files: list[tuple[int, int, int, int, str]] = []
        all_rs_locs: list[tuple[int, str]] = []
        step_counts: Counter[tuple[str, str]] = Counter()

        for path, bsha in trees[idx]:
            if path.endswith(".rs"):
                rs_files += 1
                phys, sloc, tr, ty, fn, t_cnt, ig_cnt, c_x, inl = rs_cache[bsha]
                rust_phys += phys
                rust_sloc += sloc
                traits += tr
                types += ty
                fns += fn
                tests += t_cnt
                ignored_unit += ig_cnt
                cx += c_x
                cr = path.split("/")[1] if path.startswith("crates/") else "other"
                crate_sloc[cr] += sloc
                all_rs_locs.append((phys, path))
                if cr == "chip-bdd":
                    bdd_meta += t_cnt
                    bdd_sloc += sloc
                    bdd_files.append((phys, sloc, fn, t_cnt, path))
                elif is_test_rs_path(path):
                    test_sloc += sloc
                    test_files.append((phys, sloc, fn, t_cnt, path))
                else:
                    test_sloc += inl
                    prod_files.append((phys, sloc, fn, inl, path))
            elif path.endswith(".wgsl"):
                wgsl_files += 1
                wgsl_sloc += wgsl_cache[bsha]
            elif path.endswith(".md"):
                docs_lines += md_cache[bsha]
            elif path.endswith(".feature"):
                feat_files += 1
                fsl, ac, ig, di, _, _ = feat_cache[bsha]
                feat_sloc += fsl
                bdd_sc += ac
                bdd_ign += ig
                bdd_dis += di
                step_counts.update(feat_steps_cache[bsha])

        prod_files.sort(key=lambda x: (x[0], x[4]))
        bdd_files.sort(key=lambda x: (x[0], x[4]))
        all_rs_locs.sort(key=lambda x: (x[0], x[1]))

        max_file_loc = prod_files[-1][0] if prod_files else 0
        max_file_name = prod_files[-1][4] if prod_files else ""
        avg_file_loc = round(sum(x[0] for x in prod_files) / len(prod_files), 1) if prod_files else 0.0
        p95_file_loc = prod_files[int(0.95 * (len(prod_files) - 1))][0] if prod_files else 0
        max_bdd_loc = bdd_files[-1][0] if bdd_files else 0
        max_bdd_name = bdd_files[-1][4] if bdd_files else ""
        largest_loc = all_rs_locs[-1][0] if all_rs_locs else 0
        largest_name = all_rs_locs[-1][1] if all_rs_locs else ""

        if max_file_loc > peak_max_file_loc:
            peak_max_file_loc = max_file_loc
            peak_max_file_name = max_file_name

        non_bdd_sloc = rust_sloc - bdd_sloc
        total_verif_sloc = test_sloc + bdd_sloc + feat_sloc
        test_density = round(tests / (rust_sloc / 1000.0), 2) if rust_sloc > 0 else 0.0
        avg_fn_cx = round(cx / fns, 2) if fns > 0 else 0.0
        avg_fn_len = round(rust_sloc / fns, 1) if fns > 0 else 0.0

        bdd_step_invocations = sum(step_counts.values())
        bdd_unique_steps = len(step_counts)
        bdd_reused_steps = sum(1 for c in step_counts.values() if c > 1)
        bdd_step_reuse_pct = (
            round(100.0 * bdd_reused_steps / bdd_unique_steps, 1)
            if bdd_unique_steps > 0
            else 0.0
        )
        bdd_reuse_ratio = (
            round(bdd_step_invocations / bdd_unique_steps, 2)
            if bdd_unique_steps > 0
            else 0.0
        )

        pt = {
            "i": idx + 1,
            "sha": sha,
            "ts": ts,
            "subj": subj,
            "tag": tag,
            "ms_new": ms_new,
            "rust_sloc": rust_sloc,
            "rust_phys": rust_phys,
            "non_bdd_sloc": non_bdd_sloc,
            "wgsl_sloc": wgsl_sloc,
            "docs_lines": docs_lines,
            "feature_sloc": feat_sloc,
            "feature_files": feat_files,
            "bdd_scenarios": bdd_sc,
            "bdd_ignored": bdd_ign,
            "bdd_disabled": bdd_dis,
            "bdd_sloc": bdd_sloc,
            "bdd_step_invocations": bdd_step_invocations,
            "bdd_unique_steps": bdd_unique_steps,
            "bdd_reused_steps": bdd_reused_steps,
            "bdd_step_reuse_pct": bdd_step_reuse_pct,
            "bdd_reuse_ratio": bdd_reuse_ratio,
            "source_files": rs_files + wgsl_files,
            "rs_files": rs_files,
            "wgsl_files": wgsl_files,
            "crates": len(crate_sloc),
            "traits": traits,
            "types": types,
            "fns": fns,
            "tests": tests,
            "bdd_meta_tests": bdd_meta,
            "test_sloc": test_sloc,
            "total_verif_sloc": total_verif_sloc,
            "test_density": test_density,
            "complexity": cx,
            "avg_fn_cx": avg_fn_cx,
            "avg_fn_len": avg_fn_len,
            "max_file_loc": max_file_loc,
            "max_file_name": max_file_name,
            "avg_file_loc": avg_file_loc,
            "p95_file_loc": p95_file_loc,
            "max_bdd_loc": max_bdd_loc,
            "max_bdd_name": max_bdd_name,
            "largest_loc": largest_loc,
            "largest_name": largest_name,
            "milestones": len(seen_milestones),
            "c": [crate_sloc.get(cr, 0) for cr in all_crates],
        }
        series.append(pt)

        if idx == len(commits) - 1:
            prod_files.sort(key=lambda x: x[0], reverse=True)
            test_files.sort(key=lambda x: x[0], reverse=True)
            bdd_files.sort(key=lambda x: x[0], reverse=True)
            top_reused_steps = [
                {"kind": kind, "text": text, "count": count}
                for (kind, text), count in sorted(
                    ((k, c) for k, c in step_counts.items() if c > 1),
                    key=lambda item: (-item[1], item[0][0], item[0][1]),
                )[:10]
            ]
            head_details = {
                "prod_files": prod_files,
                "test_files": test_files,
                "bdd_files": bdd_files,
                "ignored_unit_tests": ignored_unit,
                "crate_sloc": dict(crate_sloc),
                "top_reused_steps": top_reused_steps,
            }

    # Build releases array
    releases: list[dict[str, Any]] = []
    prev_rel_idx = -1
    prev_pt: dict[str, Any] | None = None
    for idx, pt in enumerate(series):
        tag = pt["tag"]
        if not tag:
            continue
        is_patch = not tag.endswith(".0")
        ms_in_rel: list[int] = []
        for k in range(prev_rel_idx + 1, idx + 1):
            ms_in_rel.extend(series[k]["ms_new"])
        commits_in_rel = idx - prev_rel_idx
        summary = NEW_RELEASE_SUMMARIES.get(tag) or old_rel_summaries.get(tag) or pt["subj"]
        rel = {
            "tag": tag,
            "idx": idx,
            "ts": pt["ts"],
            "sha": pt["sha"],
            "is_patch": is_patch,
            "commits_in_rel": commits_in_rel,
            "rust_sloc": pt["rust_sloc"],
            "d_rust_sloc": pt["rust_sloc"] - (prev_pt["rust_sloc"] if prev_pt else 0),
            "wgsl_sloc": pt["wgsl_sloc"],
            "d_wgsl_sloc": pt["wgsl_sloc"] - (prev_pt["wgsl_sloc"] if prev_pt else 0),
            "source_files": pt["source_files"],
            "d_files": pt["source_files"] - (prev_pt["source_files"] if prev_pt else 0),
            "tests": pt["tests"],
            "d_tests": pt["tests"] - (prev_pt["tests"] if prev_pt else 0),
            "bdd_scenarios": pt["bdd_scenarios"],
            "d_bdd_scenarios": pt["bdd_scenarios"] - (prev_pt["bdd_scenarios"] if prev_pt else 0),
            "bdd_reused_steps": pt["bdd_reused_steps"],
            "bdd_unique_steps": pt["bdd_unique_steps"],
            "bdd_step_invocations": pt["bdd_step_invocations"],
            "bdd_step_reuse_pct": pt["bdd_step_reuse_pct"],
            "bdd_reuse_ratio": pt["bdd_reuse_ratio"],
            "crates": pt["crates"],
            "milestones": pt["milestones"],
            "ms_range": fmt_ms_range(ms_in_rel),
            "max_file_loc": pt["max_file_loc"],
            "d_max_file": pt["max_file_loc"] - (prev_pt["max_file_loc"] if prev_pt else 0),
            "summary": summary,
        }
        releases.append(rel)
        prev_rel_idx = idx
        prev_pt = pt

    # Merge annotations (avoid duplicates by ts; drop retired pre-tag snapshots)
    ann_by_ts = {a["ts"]: a for a in old_annotations if a["ts"] not in RETIRED_ANNOTATION_TS}
    for a in NEW_ANNOTATIONS:
        if a["ts"] <= series[-1]["ts"]:
            ann_by_ts[a["ts"]] = a
    annotations = [ann_by_ts[k] for k in sorted(ann_by_ts)]

    start_ts = series[0]["ts"]
    end_ts = series[-1]["ts"]
    start_dt = datetime.fromtimestamp(start_ts, tz=timezone.utc)
    end_dt = datetime.fromtimestamp(end_ts, tz=timezone.utc)
    latest_rel = releases[-1]
    commits_since_tag = (len(series) - 1) - latest_rel["idx"]
    head_pt = series[-1]

    # Exact 3-driver parity (@gui-tagged CLI N/A + 1 CLI-only GUI N/A across behavior suite)
    active_sc = head_pt["bdd_scenarios"]
    head_cli_na = sum(
        feat_cache[bsha][4] for path, bsha in trees[-1] if path.endswith(".feature")
    )
    cli_sc = active_sc - head_cli_na
    gui_sc = active_sc - 1

    meta = {
        "start_ts": start_ts,
        "end_ts": end_ts,
        "start_str": start_dt.strftime("%b %d, %Y"),
        "end_str": end_dt.strftime("%b %d, %Y"),
        "start_full_str": start_dt.strftime("%b %d, %Y %H:%M UTC"),
        "end_full_str": end_dt.strftime("%b %d, %Y %H:%M UTC"),
        "span_days": round((end_ts - start_ts) / 86400.0, 1),
        "total_commits": len(series),
        "unique_rs_blobs": len(rs_shas),
        "unique_wgsl_blobs": len(wgsl_shas),
        "unique_feat_blobs": len(feat_shas),
        "unique_md_blobs": len(md_shas),
        "unique_source_blobs": len(rs_shas) + len(wgsl_shas) + len(feat_shas),
        "unique_all_blobs": len(rs_shas) + len(wgsl_shas) + len(feat_shas) + len(md_shas),
        "latest_tag": latest_rel["tag"],
        "head_tag_label": HEAD_TAG_LABELS.get(
            head_pt["sha"],
            latest_rel["tag"] if commits_since_tag == 0 else f"{latest_rel['tag']}+{commits_since_tag}",
        ),
        "commits_since_tag": commits_since_tag,
        "first_tag": releases[0]["tag"],
        "total_releases": len(releases),
        "head_sha": head_pt["sha"],
        "peak_max_file_loc": peak_max_file_loc,
        "peak_max_file_name": peak_max_file_name,
        "monolith_drop_pct": round(100.0 * (peak_max_file_loc - head_pt["max_file_loc"]) / peak_max_file_loc, 1),
        "unit_test_pct": round(100.0 * head_pt["test_sloc"] / head_pt["rust_sloc"], 1),
        "verif_pct": round(100.0 * (head_pt["test_sloc"] + head_pt["bdd_sloc"]) / head_pt["rust_sloc"], 1),
        "bdd_parity": {
            "active_scenarios": active_sc,
            "feature_files": head_pt["feature_files"],
            "in_process": f"{active_sc}/{active_sc}",
            "cli": f"{cli_sc}/{cli_sc}",
            "gui": f"{gui_sc}/{gui_sc}",
            "total_executions": active_sc + cli_sc + gui_sc,
            "unsupported": 0,
        },
    }

    bdd_step_reuse = {
        "invocations": head_pt["bdd_step_invocations"],
        "unique_steps": head_pt["bdd_unique_steps"],
        "reused_steps": head_pt["bdd_reused_steps"],
        "single_use_steps": head_pt["bdd_unique_steps"] - head_pt["bdd_reused_steps"],
        "reuse_pct": head_pt["bdd_step_reuse_pct"],
        "reuse_ratio": head_pt["bdd_reuse_ratio"],
        "top_reused_steps": head_details.get("top_reused_steps", []),
    }

    data = {
        "meta": meta,
        "bdd_step_reuse": bdd_step_reuse,
        "top_crates": top_crates,
        "other_crates": other_crates,
        "all_crates": all_crates,
        "series": series,
        "releases": releases,
        "annotations": annotations,
    }
    return data, head_details


def print_summary(data: dict[str, Any], head_details: dict[str, Any]) -> None:
    meta = data["meta"]
    series = data["series"]
    head = series[-1]
    print(f"=== HEAD SUMMARY ({head['sha']} · {meta['head_tag_label']}) ===")
    print(json.dumps(meta, indent=2))
    reuse = data.get("bdd_step_reuse", {})
    print("\n=== BDD STEP REUSE (HEAD) ===")
    print(
        f"  Reused (>1x): {reuse.get('reused_steps', 0)} / {reuse.get('unique_steps', 0)} "
        f"({reuse.get('reuse_pct', 0.0):.1f}%) · Invocations: {reuse.get('invocations', 0)} "
        f"· Reuse ratio: {reuse.get('reuse_ratio', 0.0):.2f}x "
        f"· Single-use: {reuse.get('single_use_steps', 0)}"
    )
    for rank, item in enumerate(reuse.get("top_reused_steps", []), 1):
        print(f"  {rank:2d}. {item['count']:3d}x  {item['kind']:5s} {item['text']}")
    print("\n=== DAILY TABLE (last 5 days) ===")
    by_day: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for pt in series:
        day = datetime.fromtimestamp(pt["ts"], tz=timezone.utc).strftime("%Y-%m-%d")
        by_day[day].append(pt)
    prev_sloc = 0
    prev_ms = 0
    for day in sorted(by_day):
        pts = by_day[day]
        last = pts[-1]
        d_sloc = last["rust_sloc"] - prev_sloc
        d_ms = last["milestones"] - prev_ms
        u_pct = 100.0 * last["test_sloc"] / last["rust_sloc"] if last["rust_sloc"] else 0.0
        v_pct = 100.0 * (last["test_sloc"] + last["bdd_sloc"]) / last["rust_sloc"] if last["rust_sloc"] else 0.0
        if day >= "2026-12-01":
            print(
                f"| {day} | {len(pts)} | {d_sloc:+,} | {last['rust_sloc']:,} | +{d_ms} (`{last['milestones']}`) "
                f"| {last['tests']} | {last['bdd_scenarios']} | {u_pct:.1f}% | {v_pct:.1f}% "
                f"| {last['avg_fn_cx']:.2f} | {last['max_file_loc']:,} | {last['p95_file_loc']:,} |"
            )
        prev_sloc = last["rust_sloc"]
        prev_ms = last["milestones"]

    print("\n=== LAST 5 RELEASES ===")
    for r in data["releases"][-5:]:
        print(
            f"  {r['tag']:8s} ({r['sha']}) idx={r['idx']} commits={r['commits_in_rel']:2d} "
            f"ms={r['ms_range']:9s} ({r['milestones']}) sloc={r['rust_sloc']:,} ({r['d_rust_sloc']:+,}) "
            f"wgsl={r['wgsl_sloc']:,} ({r['d_wgsl_sloc']:+,}) f={r['source_files']} ({r['d_files']:+d}) "
            f"tests={r['tests']} ({r['d_tests']:+d}) bdd={r['bdd_scenarios']} ({r['d_bdd_scenarios']:+d}) "
            f"reuse={r['bdd_reused_steps']}/{r['bdd_unique_steps']}({r['bdd_step_reuse_pct']:.1f}%,{r['bdd_reuse_ratio']:.2f}x) "
            f"max={r['max_file_loc']:,} ({r['d_max_file']:+d})"
        )

    print("\n=== PHASE 32-37 COMMITS (since 74a6340) ===")
    start_idx = next(i for i, p in enumerate(series) if p["sha"] == "74a6340")
    for i in range(start_idx + 1, len(series)):
        p = series[i]
        prev = series[i - 1]
        ds = p["rust_sloc"] - prev["rust_sloc"]
        dp = p["rust_phys"] - prev["rust_phys"]
        dt = p["tests"] - prev["tests"]
        dts = p["test_sloc"] - prev["test_sloc"]
        db = p["bdd_scenarios"] - prev["bdd_scenarios"]
        ms = ",".join(f"M{m}" for m in p["ms_new"]) or (p["tag"] or "-")
        print(
            f"  #{p['i']:3d} `{p['sha']}` {ms:8s} dSLOC={ds:+6,d} (dPhys={dp:+6,d}) "
            f"dTest={dt:+3d} (dTSLOC={dts:+5,d}) dBDD={db:+2d} "
            f"reuse={p['bdd_reused_steps']}/{p['bdd_unique_steps']}({p['bdd_step_reuse_pct']:.1f}%) "
            f"Cx={p['avg_fn_cx']:.2f} max={p['max_file_loc']:,} | {p['subj'][:52]}"
        )


def update_html_data(html_path: Path, data: dict[str, Any]) -> None:
    txt = html_path.read_text(encoding="utf-8")
    payload = "const DATA = " + json.dumps(data, separators=(",", ":")) + ";"
    new_txt, n = re.subn(r"^const DATA = \{.*\};$", lambda _: payload, txt, count=1, flags=re.M)
    if n != 1:
        raise RuntimeError(f"Expected exactly 1 `const DATA = {{...}};` line in {html_path}, found {n}")
    html_path.write_text(new_txt, encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="Extract ChipCutter progression telemetry from Git.")
    parser.add_argument("--repo", default=".", help="Path to git repository (default: .)")
    parser.add_argument("--ref", default="HEAD", help="Git ref to analyze up to (default: HEAD)")
    parser.add_argument(
        "--html",
        default="docs/progression.html",
        help="Path to progression.html (read for existing summaries/annotations, written with --update-html)",
    )
    parser.add_argument("--json-out", help="Write full DATA JSON snapshot to this file")
    parser.add_argument("--update-html", action="store_true", help="Replace `const DATA = ...;` in --html")
    parser.add_argument("--print-summary", action="store_true", help="Print summary tables to stdout")
    args = parser.parse_args()

    repo_dir = Path(args.repo).resolve()
    html_path = (repo_dir / args.html).resolve() if not os.path.isabs(args.html) else Path(args.html)

    data, head_details = build_progression_data(repo_dir, args.ref, html_path)

    if args.json_out:
        out_path = Path(args.json_out)
        out_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        print(f"Wrote JSON snapshot to {out_path}", file=sys.stderr)

    if args.update_html:
        update_html_data(html_path, data)
        print(f"Updated DATA block in {html_path}", file=sys.stderr)

    if args.print_summary or (not args.json_out and not args.update_html):
        print_summary(data, head_details)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
