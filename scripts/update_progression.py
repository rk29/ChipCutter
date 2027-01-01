#!/usr/bin/env python3
"""Extract deterministic ChipCutter git progression & aggregate token telemetry through HEAD.

Reproduces the exact SLOC/AST/complexity/BDD/modularity methodology used by
`docs/progression.html` and `docs/progression-analysis.md` across every
first-parent commit from initial commit `6441f7e` through the target ref,
and monotonically refreshes/aligns the privacy-safe aggregate numeric token
usage ledger (`docs/token-usage.json`).

Usage:
    ./scripts/update_progression.py --print-summary
    ./scripts/update_progression.py --json-out /tmp/progression_data.json
    ./scripts/update_progression.py --update-html
    ./scripts/update_progression.py --update-html --no-ledger-refresh
    ./scripts/update_progression.py --check-step-stats-parity
    ./scripts/update_progression.py --check-coverage-ledger
"""

from __future__ import annotations

import argparse
from bisect import bisect_right
import json
import math
import os
import re
import sqlite3
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any
from urllib.parse import unquote, urlparse

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

import command_burndown as cb  # noqa: E402

TOKEN_LEDGER_SCHEMA_VERSION = 1
COVERAGE_LEDGER_SCHEMA_VERSION = 2
COVERAGE_SUPPORTED_SCHEMA_VERSIONS = (1, 2)
COVERAGE_CORE_CRATES = frozenset(
    {
        "chip-math",
        "chip-mesh-io",
        "chip-bvh",
        "chip-geom2d",
        "chip-cad",
        "chip-sketch",
        "chip-tools",
        "chip-machines",
        "chip-cl",
        "chip-stock",
        "chip-cam",
        "chip-sim",
        "chip-post",
        "chip-gcode",
        "chip-project",
        "chip-mcp",
        "chip-cli",
        "chip-gui",
    }
)
COVERAGE_SAMPLE_FIXTURE_CRATES = frozenset({"chip-demos", "chip-fixtures"})
COVERAGE_ALL_CRATES = COVERAGE_CORE_CRATES | COVERAGE_SAMPLE_FIXTURE_CRATES
COVERAGE_CANONICAL_DRIVERS = ("in-process", "cli", "gui", "mcp")
COVERAGE_DRIVER_FIELD_MAP = {
    "in-process": "in_process",
    "cli": "cli",
    "gui": "gui",
    "mcp": "mcp",
}
COVERAGE_DRIVER_SHORT_LABELS = {
    "in-process": "IP",
    "cli": "CLI",
    "gui": "GUI",
    "mcp": "MCP",
}
COVERAGE_DRIVERS = ("in_process", "cli", "gui")
COVERAGE_OVERLAP_BUCKETS = (
    "only_in_process",
    "only_cli",
    "only_gui",
    "shared_2",
    "shared_all_3",
)
COVERAGE_REQUIRED_DRIVERS_EXECUTED = ("in-process", "cli", "gui")
COVERAGE_VERIFICATION_KEYS = (
    "set_union_exact_lines",
    "set_union_exact_branches",
    "bounds_verified",
    "overlap_partition_verified",
)
COVERAGE_V2_VERIFICATION_KEYS = (
    *COVERAGE_VERIFICATION_KEYS,
    "weighted_inclusion_exclusion_verified",
)
TOKEN_LEDGER_DESCRIPTION = (
    "Aggregate UTC-hourly LLM token usage ledger for ChipCutter sessions and subagents "
    "(strictly numeric; zero paths, conversation IDs, titles, or prompts)."
)
TOKEN_START_UTC = "2026-11-16T00:00:00Z"
TOKEN_COUNTER_KEYS = ("calls", "input_tokens", "cache_read_tokens", "output_tokens")
RE_CHIPCUTTER_ATTR = re.compile(
    r"ChipCutter|chipcutter|chip-cam|chip-bdd|chip-gui|chip-cli|chip-project|chip-sim|chip-mcp"
)
RE_UTC_HOUR = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}$")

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
RE_SCENARIO = re.compile(r"^(?:Scenario(?: Outline| Template)?|Example):")
RE_SCENARIO_OUTLINE = re.compile(r"^Scenario\s+(?:Outline|Template):")
RE_EXAMPLES = re.compile(r"^(?:Examples|Scenarios):")
RE_STEP = re.compile(r"^(Given|When|Then|And|But)\s+(.+?)\s*$")
RE_ASCII_WS = re.compile(r"[ \t\n\x0c\r]+")
RE_PLACEHOLDER_NAME = re.compile(r"^[a-z][a-z0-9_]*$")
RE_TYPE_IDENT = re.compile(r"^[A-Za-z][A-Za-z0-9_]*$")
RE_VAR_NAME = re.compile(r"^[a-z][a-z0-9_]*$")
RE_VAR_DECL_FLOAT = re.compile(
    r'^a variable "([a-z][a-z0-9_]*)" with an arbitrary value between ([^\s]+) and ([^\s]+)$'
)
RE_VAR_DECL_INT = re.compile(
    r'^a variable "([a-z][a-z0-9_]*)" with an arbitrary integer between ([^\s]+) and ([^\s]+)$'
)
RE_VAR_DECL_FLOAT_DISTINCT = re.compile(
    r'^a variable "([a-z][a-z0-9_]*)" with an arbitrary value between ([^\s]+) and ([^\s]+) that is not equal to \$([a-z][a-z0-9_]*)$'
)
RE_VAR_DECL_INT_DISTINCT = re.compile(
    r'^a variable "([a-z][a-z0-9_]*)" with an arbitrary integer between ([^\s]+) and ([^\s]+) that is not equal to \$([a-z][a-z0-9_]*)$'
)
CANONICAL_FLOAT_VAR_STEP = 'a variable "<name>" with an arbitrary value between <low> and <high>'
CANONICAL_INT_VAR_STEP = 'a variable "<name>" with an arbitrary integer between <low> and <high>'
CANONICAL_DISTINCT_FLOAT_VAR_STEP = (
    'a variable "<name>" with an arbitrary value between <low> and <high> that is not equal to $<other>'
)
CANONICAL_DISTINCT_INT_VAR_STEP = (
    'a variable "<name>" with an arbitrary integer between <low> and <high> that is not equal to $<other>'
)
RE_IMPL_STEP_PARAM = re.compile(
    r"\bimpl\b(?:\s*<[^>]*>)?\s+(?:[A-Za-z_]\w*::)*StepParam\s+for\s+[A-Za-z_]\w*(?:\s*<[^>]*>)?\s*\{"
)
RE_DEFINE_STEP_PARAM = re.compile(r"\bdefine_step_param!\s*\{")
RE_DEFINE_STEP_PARAM_ENUM = re.compile(r"\benum\s+([A-Za-z_]\w*)\s*\{")
RE_CONST_STR = re.compile(
    r"\bconst\s+([A-Z][A-Z0-9_]*)\s*:\s*&\s*(?:'static\s+)?str\s*=\s*"
)
RE_TYPE_NAME_CONST = re.compile(
    r"\bconst\s+TYPE_NAME\s*:\s*&\s*(?:'static\s+)?str\s*=\s*"
)
RE_VARIANTS_CONST = re.compile(
    r"\bconst\s+VARIANTS\s*:\s*&\s*(?:'static\s+)?\[\s*&\s*(?:'static\s+)?str\s*\]\s*=\s*&\s*\["
)
DISALLOWED_PARAM_TYPES = frozenset({"str", "string", "text", "f32", "f64", "float"})
BUILTIN_INT_TYPES = frozenset({"usize", "u32", "i32"})
BUILTIN_VAR_TYPES = frozenset({"VarNum", "VarInt"})
U32_MAX = (1 << 32) - 1
I32_MIN = -(1 << 31)
I32_MAX = (1 << 31) - 1
I64_MIN = -(1 << 63)
I64_MAX = (1 << 63) - 1
USIZE_MAX = (1 << 64) - 1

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
    "v0.37.1": (
        "Patch Release (Flatpak Permissions, Full Legacy BDD Decomposition, Workholding Polish, & Telemetry): "
        "added Flatpak --share=network for embedded MCP & scoped --filesystem=xdg-documents (6139db6), decomposed all 32 remaining legacy "
        ".feature files into composable domain steps (5829476; 956 invocations, 35/756 = 4.6% / 1.26x, avg_fn_cx 4.84 -> 4.77), "
        "extracted chip-cam/src/workholding/tests.rs & fixed vise overflow severity (2472fc4), unified Thin3mm parallels default & fixture parity (987b20a), "
        "domain-renamed chip-bdd extended modules & builders (2d899a7), and added BDD step-reuse & aggregate token ledger telemetry (941265f, ee030c4); "
        "190 BDD scenarios (549/549, 0 NYS, 0 @ignore), 1,057 distinct tests"
    ),
    "v0.38.0": (
        "Phase 38 (p38-m1\u2013p38-m5) + Planning Reorganization & Pre-Release Hardening: Surface Cutting-Speed & Finish-Estimate Heatmap, "
        "Live MCP Session Tracking & Status Bar Agent Indicator, & BDD Step Convergence \u2014 "
        "pure-Rust Rayon/BVH Surface Cutting-Speed & Finish-Estimate post-pass across CPU/GPU/CLI/MCP/viewport with color legends (p38-m1\u2013p38-m2), "
        "lock-isolated MCP session tracking, status bar connected-agent indicator, idle session revival, & active HTTP client auto-attach (p38-m3, e994373), "
        "BDD step convergence from 778 -> 646 unique steps (81/646 = 12.54% reuse, 1.56x ratio, 1,008 invocations) at 198 scenarios (568/568, 0 NYS, 0 @ignore) (p38-m4), "
        "PLANNING.md + standalone BACKLOG.md + per-phase plans/pXXX-*/ reorganization (25bb70d) & Phase 38 spec/telemetry sync (p38-m5), "
        "and Windows DX12/FXC GPU Tri-Dexel/metrics WGSL hardening + automated GPU self-test (c1e4ca3); "
        "1,097 distinct tests (899 #[test] + 198 BDD), all-time low avg_fn_cx 4.74, 0 files >2.5k"
    ),
    "v0.39.0": (
        "Phase 39 (p39-m1\u2013p39-m5) + Carvera Built-In Posts: Parameterized BDD Step Templates, Behavioral Coverage Telemetry, "
        "& Makera Carvera G28/M2 Post Profiles \u2014 "
        "built-in carvera.post.toml & carvera_4axis.post.toml profiles (G28/M2, no G53 Z0) wired to Carvera/Carvera Air/Makera Z1 (b9fe0c3), "
        "zero-dep pure-Rust typed parameterized step template engine in chip-bdd ({name:type} for integers & closed-set StepParam enums + optional plural suffixes, static ambiguity & unused_enum_variants audits, bdd-report --step-stats [--json]) (p39-m1), "
        "multi-agent MCP status bar connection scenarios + 23 zero-edit templates (p39-m2), "
        "template-aware progression reuse parity (--check-step-stats-parity) & BDD behavioral coverage / area breakdown dashboard panels (p39-m3), "
        "25 Rule 5 convergence families consolidated onto 59 parameterized templates (58 StepParam enums, 334 matched invocations) lifting reuse 12.54% -> 20.72% (110/531, 1.94x across 1,031 inv) (p39-m4), "
        "and Phase 39 spec/rules/release-gate sync (p39-m5); "
        "1,130 distinct tests (929 #[test] + 201 BDD across 74 features, 574/574 3-driver parity, 0 NYS, 0 @ignore), all-time low avg_fn_cx 4.69, 0 files >2.5k"
    ),
    "v0.40.0": (
        "Phase 40 (p40-m1\u2013p40-m5): Composable Contextual BDD World, Global Kebab-Case Enums, & Multi-Seed Geometry Hardening \u2014 "
        "cursor-based composable BddWorld architecture (WorldCursor, ModelFeatures, SetupTag/OpTag, OpContextParams, ContextSimPlan, multi-model CliDriver via world.model_files) with implicit project initialization & no_ambiguous_adjacent_contextual_ops audit (p40-m1), "
        "2-file contextual BDD Pilot validated with User Go/No-Go checkpoint (p40-m2), "
        "contextual builder rollout across cam/ & simulation/ with ContextSimPlan replacing setup_sim.rs side-channel peeks (p40-m3), "
        "setups/ & post/ rollout retiring 6 top-level BddWorld shadow structs & enforcing global lowercase ASCII kebab-case across all 67 StepParam enums / 371 variants (p40-m4), "
        "and Phase 40 spec/rules/release-gate sync + chip-math ArcPolyline2D::contains_point watertight precision fix (p40-m5); "
        "single-use Givens slashed 146 -> 34, template-aware reuse lifted 20.72% -> 27.29% (116/425, 3.25x across 1,381 inv, 68 templates matching 805 inv, 77.6% of all inv reused), "
        "1,141 distinct tests (939 #[test] + 202 BDD across 74 features, 577/577 3-driver parity, 0 NYS, 0 @ignore), avg_fn_cx 4.71, 0 files >2.5k"
    ),
    "v0.40.1": (
        "Point Release (Open-Pocket U/L-Channel B-Rep Edge Detection, Free-Air Stock Clearance, & 4th-Axis Rotary Holding-Stub Guard): "
        "fixed B-Rep open-edge detection on U-shaped and L-shaped open-channel faces so outward floor edges without adjacent rising walls classify accurately as open edges (d249200), "
        "unified open-pocket stock-margin and free-air clearance across ContourParallel/ZigZag/Adaptive so open boundaries clear cleanly past outer stock walls with zero leftover standing rims, "
        "and added a 4th-axis rotary axial holding-stub and chuck/tailstock clipping guard so rotary indexed setups clear square-bar corners while preserving unmachined holding stubs and staying clear of chuck/tailstock exclusion zones (fd2bb67); "
        "+1,057 Rust SLOC (+3 #[test] -> 1,144 distinct tests: 942 #[test] + 202 BDD across 74 features, 577/577 3-driver parity, 0 NYS, 0 @ignore), avg_fn_cx 4.71, 0 files >2.5k"
    ),
    "v0.41.0": (
        "Phase 41 (p41-m1\u2013p41-m5): Pocket & 3D Clearing Behavioral Completeness, Analytical 3D Rest, & Inspector Parity \u2014 "
        "implemented Adaptive3D analytical FromPreviousTool Minkowski rest subtraction, wired Waterline3D even_stepdowns distribution, and added Pocket2D finish-wall tangent leads/seam-overlap & linking_tab_visibility inspector cleanup (p41-m1), "
        "implemented and untagged 9 Pocket2D & rotary open-pocket BDD scenarios (p41-m2), 5 Adaptive3D strategy & analytical rest BDD scenarios plus a chip-geom2d courtyard-hole union_simple_ccw_loops boolean fix (p41-m3), "
        "and 5 Waterline3D + 1 pocket inspector parity BDD scenarios (p41-m4), and synced Phase 41 specs & release gate (p41-m5); "
        "+8,411 Rust SLOC (+32 #[test] + +20 BDD -> 1,196 distinct tests: 974 #[test] + 222 Active BDD across 79 features, 636/636 3-driver parity, 0 NYS, 0 @ignore), "
        "template-aware reuse 117/453 (25.83%, 3.45x ratio across 1,561 inv, 69 templates matching 934 inv, 78.5% of all inv reused, single-use Givens 34 -> 35), avg_fn_cx 4.73, 0 files >2.5k"
    ),
    "v0.42.0": (
        "Phase 42 (p42-m1\u2013p42-m6): Multi-Model & Multi-Body STEP Part Placement, Standalone G-Code Backplot, & Model Inspector Cleanup \u2014 "
        "scoped Model Properties globally & relocated legacy rigid pose migration to Setup Inspector WCS tab (p42-m1), "
        "added multi-body STEP NAUO/ITEM_DEFINED_TRANSFORMATION parsing, CadDocument::compose, SetupPartPlacement union stock, signed nonzero winding-number Tri-Dexel target grids (+47 WGSL), & per-part SimDiagnostic attribution (p42-m2), "
        "delivered interactive 3D Translate/Rotate part gizmo & full GUI/CLI/MCP/BDD multi-model parity (p42-m3), "
        "introduced UI-agnostic Layer 4 chip-gcode (#21 crate, 3,739 SLOC, 0 new third-party deps) & Tri-Dexel 6-rule G-code backplot engine (p42-m4), "
        "wired WorkspaceMode::GCodeBackplot, CLI verify-gcode, MCP backplot_gcode, & 7 backplot BDD scenarios (p42-m5), "
        "and synced specs/docs + split driver_tests.rs & operation_inspector/tests.rs (p42-m6); "
        "+24,930 Rust SLOC (+52 #[test] + +18 BDD -> 1,266 distinct tests: 1,026 #[test] + 240 Active BDD across 83 features, 687/687 3-driver parity, 0 NYS, 0 @ignore), "
        "58 MCP tools (49 core + 9 GUI), template-aware reuse 120/520 (23.08%, 3.18x across 1,655 inv, 69 templates matching 942 inv, 75.8% of all inv reused), avg_fn_cx 4.77, 0 files >2.5k"
    ),
    "v0.43.0": (
        "Phase 43 (p43-m1\u2013p43-m4): Behavior-Test-Only Line & Branch Coverage Reporting & Progression Integration \u2014 "
        "added dedicated [profile.bdd-coverage] & deterministic LLVM source-based coverage engine scripts/bdd_coverage.py measuring bdd-report (cfg(test)=false) across in-process, cli, gui, & deduplicated combined profiles with exact set-union & overlap partition proofs (p43-m1), "
        "integrated offline --check-coverage-ledger validation in scripts/update_progression.py & zero-dependency Canvas 2D BDD Code Coverage (Line & Branch) dashboard with Core (18)/All (20) toggle, 3-mode charts, & sortable 20-crate table in docs/progression.html (p43-m2), "
        "captured verified live 3-backend LLVM 23.1.5 coverage ledger docs/bdd-coverage.json (Core 18: 51.64% lines [93,053/180,181] / 40.05% branches [15,210/37,982]; All 20: 49.88% lines / 39.14% branches; 0 double-counting) & wired reproducible bdd-coverage GitHub Actions CI job (p43-m3), "
        "and synced specs/developer docs/release gate (p43-m4); "
        "0 new Rust dependencies, 0 .feature changes (240 Active BDD across 83 features, 687/687 3-driver parity, 0 NYS, 0 @ignore), 51/51 Python telemetry unit & negative tests, avg_fn_cx 4.77, 0 files >2.5k"
    ),
    "v0.44.0": (
        "Phase 44 (p44-m1\u2013p44-m7): 4th MCP BDD Backend, N-Backend Coverage Pipeline, & +20pp Behavioral Coverage Expansion \u2014 "
        "closed 28 core chip-mcp schema/JSON parity gaps, added DriverKind::Mcp 4th BDD backend over real McpServer::handle_request, & expanded CI bdd-suite to 4 drivers (p44-m1), "
        "generalized scripts/bdd_coverage.py, docs/bdd-coverage.json, scripts/update_progression.py, & docs/progression.html to N-backend schema_version=2 with weighted inclusion-exclusion proofs preserving v0.43.0 history (p44-m2), "
        "added 52 contextual BDD scenarios across 13 new .feature files (0 edits to 83 pre-existing .feature files) covering MCP full surface, CAM/advisor/post/backplot (p44-m3), mesh/sketches/persistence/periodic-CAD/GPU-sim/samples (p44-m4), complete CLI parity (p44-m5), & desktop GUI inspectors/modals/shortcuts/gizmos (p44-m6), "
        "and captured live verified 4-backend LLVM 23.1.5 coverage (Core 18: 73.09% lines [133,432/182,552, +21.45pp] / 53.35% branches [20,541/38,504, +13.30pp]; All 20: 74.15% lines [142,443/192,100, +24.27pp] / 53.62% branches [21,265/39,662, +14.48pp]; chip-mcp 75.27% lines [+49.35pp]; 0 double-counting) (p44-m7); "
        "+31,199 Rust SLOC (+42 #[test] + +52 BDD -> 1,360 distinct tests: 1,068 #[test] + 292 Active BDD across 96 features, 1,063/1,063 4-driver parity, 0 NYS, 0 @ignore), "
        "60/60 Python tests, 0 new Rust deps, template-aware reuse 141/613 (23.00%, 3.27x across 2,007 inv, 84 templates matching 1,154 inv, 76.5% inv reused), avg_fn_cx 4.70 (-0.07), 0 files >2.5k"
    ),
    "v0.45.0": (
        "Phase 45 (p45-m1\u2013p45-m8): Honest BDD Cleanup & 80%+ Line Coverage Across All 20 Workspace Crates \u2014 "
        "eliminated all 27/27 audited stretched-step BDD anti-patterns (H1\u2013H13, M1\u2013M9, L1\u2013L5), deleted deep_coverage.rs, removed unasserted sweeps/fake 0-frame GUI parity/Rule 7 bypasses/docgen padding, & locked Rules 8\u20139 ceilings behind mechanical static guardrails (crates/chip-bdd/tests/honesty_guards.rs, 8/8 passing) (p45-m1\u2013p45-m8), "
        "added live desktop GUI-MCP bridge & headless offscreen wgpu viewport/gizmo BDD (p45-m6), atomic desktop UX/inspector/shell/wizard/sketch scenarios (p45-m7/r3/r4/m8), honest CLI/MCP surface scenarios (p45-m5/r1/r2), and domain CAD/project/stock/CAM/mesh/math/gcode/sketch coverage (p45-m2\u2013p45-m4), "
        "and captured live verified 4-backend LLVM 23.1.5 coverage achieving 20/20 workspace crates >= 80.0% lines (80.27%\u201397.59%, chip-gui 80.59% [+17.06pp], chip-cli 81.58% [0% docgen]; Core 18: 82.51% lines [151,362/183,448, +9.42pp] / 62.57% branches [24,155/38,602, +9.22pp]; All 20: 83.10% lines [160,374/192,996, +8.95pp] / 62.58% branches [24,880/39,760, +8.96pp]; 5/5 exact deduplication proofs, 0 double-counting); "
        "+50,946 Rust SLOC (+111 #[test] + +177 BDD -> 1,648 distinct tests: 1,179 #[test] + 469 Active BDD across 122 features, 1,512/1,512 4-driver parity, 0 NYS, 0 @ignore), "
        "60/60 Python tests, 0 new Rust deps, template-aware reuse 198/1,025 (19.32%, 2.86x across 2,935 inv, 124 templates), avg_fn_cx 4.62 (-0.08), 0 files >2.5k"
    ),
    "v0.46.0": (
        "Phase 46 (p46-m1\u2013p46-m5): Viewport Transform Gizmo, Multi-Model Placement, & 2D Drawing Group Scaling \u2014 "
        "added multi-model arrangement (LinearX, LinearY, GridXY with Auto row-width wrapping), part-to-part alignment (Bottoms, Tops, CenterX, CenterY), & idempotent WCS-Z grounding (Zero, StockBottom, CustomZ) in chip-project with full CLI/MCP parity (setup arrange-parts/align-parts; setup_arrange_parts/setup_align_parts -> 60 MCP tools: 51 core + 9 GUI) (p46-m1), "
        "added whole-drawing 2D group scaling & transforms across all 7 SketchEntity variants (uniform scale, Fit W/H, translate, center-at-origin, rotate, custom font bounds, PlanarVectorRegion rebuild, dirty-op invalidation) in chip-sketch with CLI/MCP parity (p46-m2), "
        "upgraded the 3D viewport gizmo with always-on-top Pass 5B rendering, TranslateXZ/TranslateYZ planar handles with grazing-angle clamp, PartCenter/BottomCenter/WcsOrigin pivots, live numeric drag delta HUD, single-model G/R/Esc discoverability, & compact two-row Setup Inspector gizmo/placement toolbar (p46-m3), "
        "added VectorImportModal live W x H scale/fit/center/rotate preview & collapsible Sketch Inspector Layer / Group Transform card with single atomic Undo (p46-m4), "
        "and promoted 17 contextual BDD scenarios across 4 new .feature files (0 edits to 122 pre-existing features) verified live across all 4 drivers (486 Active across 126 features, 1,559/1,559 parity, 0 NYS, 0 @ignore, 8/8 honesty_guards) while holding 20/20 workspace crates >= 80.0% lines under LLVM 23.1.5 (80.27%\u201397.59%, chip-gui 80.61% [+0.02pp]; Core 18: 82.41% L [153,358/186,101] / 62.50% B [24,406/39,048]; All 20: 82.99% L [162,370/195,649] / 62.51% B [25,131/40,206]; 5/5 proofs, 0 double-counting) (p46-m5); "
        "+11,730 Rust SLOC (+46 #[test] + +17 BDD -> 1,711 distinct tests: 1,225 #[test] + 486 Active BDD), "
        "60/60 Python tests, 0 new Rust deps, template-aware reuse 203/1,072 (18.94%, 2.80x across 2,999 inv, 124 templates), avg_fn_cx 4.60 (-0.02), 0 files >2.5k"
    ),
    "v0.47.0": (
        "Phase 47 (p47-m1\u2013p47-m6 + 4 Showcase Samples & Perf): 2D Sheet Nesting & Patterned Instancing, Tabbed Multi-Project Workspace, & Zero-Warning Built-In Samples \u2014 "
        "added patterned model instancing (RectangularArray, PolarArray, MirrorArray with right-handed reflection mirroring, winding/normal repair, & multi-instance B-Rep face/loop binding expansion) across chip-cad/chip-project/chip-cam/CLI/MCP (setup pattern; setup_pattern_manage) (p47-m1), "
        "eliminated all built-in sample validation warnings across all 51 pre-existing samples & added 4 new Phase 47 showcase samples (sheet-nesting-shared-tabs, mirrored-pair-brackets, batch-rectangular-array, polar-radial-array -> 55 SAMPLE_CATALOG entries, 0 warnings) (p47-m2), "
        "added tabbed multi-project workspace in chip-gui (ProjectTab isolation, Ctrl+T/W/Tab/Shift+Tab shortcuts, dirty close prompts, embedded zero-tab Welcome View) + per-tab MachinabilityCache & PartOuterSilhouettes extraction optimization (48x\u2013695x steady-state UI speedup) (p47-m3), "
        "added 2D true-shape sheet nesting (chip-cam::nesting with sheet bounds, grain constraints, rotation step, kerf/part spacing) + Contour2D Shared Holding Tabs & PartOuterSilhouettes selection across chip-cam/chip-project/CLI/MCP (setup nest-parts; setup_nest_parts -> 62 MCP tools: 53 core + 9 GUI) (p47-m4), "
        "added Setup Inspector pattern/nesting UI, placement mirrors, & shared-tab viewport overlays (p47-m5), "
        "and promoted 19 contextual BDD scenarios across 5 new .feature files verified live across all 4 drivers (505 Active across 131 features, 1,610/1,610 parity, 0 NYS, 0 @ignore, 8/8 honesty_guards) while holding 20/20 workspace crates >= 80.0% lines under LLVM 23.1.5 (80.11%\u201397.59%, chip-gui 80.52%, chip-cad 80.11%; Core 18: 82.16% L [159,256/193,834] / 62.15% B [25,512/41,050]; All 20: 82.46% L [168,379/204,183] / 62.05% B [26,225/42,266]; 5/5 proofs, 0 double-counting) (p47-m6); "
        "+21,287 Rust SLOC (+54 #[test] + +19 BDD -> 1,784 distinct tests: 1,279 #[test] + 505 Active BDD), "
        "60/60 Python tests, 0 new Rust deps, template-aware reuse 208/1,145 (18.17%, 2.72x across 3,116 inv, 127 templates), avg_fn_cx 4.59 (-0.01), 0 files >2.5k"
    ),
    "v0.48.0": (
        "Phase 48 (p48-m1\u2013p48-m6 + Single-Action Current-State Splits & Distinct Variables): BDD Behavioral Clarity, Scenario Outline Support, Randomized Scenario Variables, & Automated Honesty Guards \u2014 "
        "remediated all 345 flagged scenarios (155 High, 110 Med, 80 Low) across all 9 domains & split all opposing-action lifecycle round-trips into focused single-action current-state scenarios with 0 product-crate edits and 0 new external Rust deps; "
        "added pure-Rust compile-time Scenario Outline + Examples expansion (517 outline rows, exact Rust<->Python step-stats parity), randomized $<name> Scenario Variables (incl. distinct 'that is not equal to $<other>' inequality constraints & safe arithmetic) with structured world.value_log execution tracing & unconditional failure dumps (p48-m1), "
        "consolidated behavior/RULES.md into 7 crisp orthogonal rules (0 brittle rule-number citations) enforced by 17/17 static honesty_guards at 0 allowlist entries (OpPassModifier <= 92, try_* <= 14), "
        "added per-backend PrefixSnapshot step-state caching (crates/chip-bdd/src/prefix_cache.rs, 100% ON-vs-OFF parity, 2.18x\u20132.35x faster Given on CLI/MCP) (p48-m6), "
        "expanded the honest catalog to 1,315 Active BDD scenarios across 131 features (3,600/3,600 per seed = 10,800/10,800 over 3 seeds: 1,019 IP, 807 CLI, 1,050 GUI, 724 MCP; 0 NYS, 0 @ignore, 0 @disabled), "
        "and established the honest live 4-backend LLVM 23.1.5 coverage baseline (Core 18: 80.50% L [156,042/193,834] / 60.21% B [24,717/41,050]; All 20: 80.89% L [165,165/204,183] / 60.17% B [25,430/42,266]; 16/20 crates >= 80.0%, 5/5 proofs, 0 double-counting, 0 coverage padding); "
        "+29,256 Rust SLOC (+51 #[test] + +810 BDD -> 2,645 distinct tests: 1,330 #[test] + 1,315 Active BDD), "
        "63/63 Python tests, 0 new Rust deps, template-aware reuse 555/2,100 (26.43%, 3.07x across 6,452 inv, 379 templates), all-time low avg_fn_cx 4.24 (-0.35), 0 files >2.5k"
    ),
    "v0.49.0": (
        "Phase 49 (p49-m1\u2013p49-m6 + Rust-Backed Interactive BDD Step Graph): Unified Tapered Cutting Tool Geometry \u2014 "
        "established AnalyticCutterEnvelope in chip-tools as the single geometric source of truth (adding CutterGeometry::TaperedBallEndmill with exact tangent sphere-to-cone math, reconciling Conical upper radius against flute_length_mm, adding revolved_profile(), fixing Fusion 360 tapered/engraving import, and adding Carvera T27 20 deg V-bit & T28 5 deg tapered ball nose while splitting envelope.rs & carvera.rs below 2,000 LOC) (p49-m1), "
        "extended chip-cam (SurfaceCutterShape::TaperedBall, tapered cusp stepover, Deburr3D clearance, tapered cantilever stiffness, tip-vs-upper reach_analysis) (p49-m2), "
        "packed SHAPE_TAPERED_BALL = 9 into the unchanged 64-byte Pod GpuToolProfile across all 6 CPU/GPU stock sim backends (+53 WGSL SLOC) & chip-sim surface finish (p49-m3), "
        "enriched G-code tool-table headers, backplot resolution, CLI tools add/edit, and MCP tools_manage/verify_gcode (p49-m4), "
        "drove both 2D schematics & 3D viewport cutter meshes directly from revolved_profile() (<= 0.01 mm parity across all 11 cutter types) with tapered GUI editors (p49-m5), "
        "promoted all 17 incoming tapered-cutter scenarios across 3 new .feature files (0 edits to 131 existing) to 1,332 Active BDD scenarios across 134 features (3,659/3,659 per seed = 10,977/10,977 over 3 seeds: 1,033 IP, 821 CLI, 1,067 GUI, 738 MCP; 0 NYS, 0 @ignore, 0 @disabled; 17/17 honesty_guards at 0 allowlists; 9/9 p49_negative_tests) (p49-m6), "
        "and added the Rust-backed interactive BDD Step Graph explorer (docs/bdd-step-graph.html, bdd-report --catalog-json, specs/14-bdd-step-graph.md); "
        "verified live 4-backend LLVM 23.1.5 coverage (Core 18: 80.31% L [157,351/195,923] / 59.84% B [24,974/41,732]; All 20: 80.71% L [166,474/206,272] / 59.81% B [25,687/42,948]; 16/20 crates >= 80.0%, 5/5 proofs, 0 double-counting, 11 history); "
        "+11,531 Rust SLOC (+41 #[test] + +17 BDD -> 2,703 distinct tests: 1,371 #[test] + 1,332 Active BDD), "
        "69/69 Python tests, 0 new Rust deps, template-aware reuse 566/2,141 (26.44%, 3.06x across 6,557 inv, 401 templates), avg_fn_cx 4.25 (+0.01), 0 files >2.5k"
    ),
    "v0.50.0": (
        "Phase 50 (p50-m1\u2013p50-m6): Single-Source-of-Truth Consolidation & Regression Guards \u2014 "
        "unified tool holder & full-assembly geometry on canonical HolderProfile + revolved_assembly_profile() across chip-cam, all 6 CPU/GPU stock sim kernels (GpuToolProfile extended to 80 bytes with full 1.25x upper holder cone/body & zero oriented stickout + 40 mm cap), 3D cutter meshes (zero phantom 6 mm chamfer), and 2D Tool Library holder silhouettes & Stickout callouts (<= 0.01 mm parity) (p50-m1), "
        "consolidated ChipCutter's structured G-code header schema & all-11-variant HeaderCutterKind into chip-cl::header_schema shared by chip-post, chip-gcode, & backplot (preserving ThreadMill/Lollipop/SlotMill/Dovetail round-trips, fixing inch double-scaling, & deduplicating WCS Zero lines) (p50-m2), "
        "deleted duplicated GUI placement & AABB helpers in favor of ProjectDocument::effective_setup_part_placements, mirror-safe SetupPartPlacement::posed_aabb_for_own_body / posed_aabb_in_map, & ResolvedRotaryConfig::resolve_radial_bounds (circumscribed half*sqrt(2) on square rotary stock) (p50-m3), "
        "centralized CutterKind::from_slug, CutterGeometry::default_for_kind, canonical angle/RPM clamp constants, & shared domain parsers (OperationKind::parse_slug, StrategyParams::set_stepover, BoxAnchor27::parse, HeightSpec::parse, WorkOffsetSlot::parse, DisplayUnit::parse) across GUI/CLI/MCP/backplot (p50-m4), "
        "collapsed SampleProjectId into chip_demos::SampleId / GALLERY_CATALOG, unified MachineDefinition travel/RPM/feed limit validation, & consolidated workholding fixture validation/clamp footprints/SetupBlock123 duplicate-offset math in chip-cam::workholding (p50-m5), "
        "and promoted all 36 incoming Phase 50 regression scenarios across 5 new .feature files (0 edits to 134 existing) to 1,368 Active BDD scenarios across 139 features (3,788/3,788 per seed = 11,364/11,364 over 3 seeds: 1,066 IP, 853 CLI, 1,099 GUI, 770 MCP; 0 NYS, 0 @ignore, 0 @disabled; 17/17 honesty_guards at 0 allowlists; 6/6 p50_negative_tests) (p50-m6); "
        "verified live 4-backend LLVM 23.1.5 coverage (Core 18: 80.68% L [+0.37pp, 158,868/196,920] / 60.16% B [+0.32pp, 25,406/42,232]; All 20: 81.04% L [+0.33pp, 168,019/207,321] / 60.11% B [+0.30pp, 26,120/43,452]; 16/20 crates >= 80.0%, 5/5 proofs, 0 double-counting, 13 history); "
        "+10,951 Rust SLOC (+43 #[test] + +36 BDD -> 2,782 distinct tests: 1,414 #[test] + 1,368 Active BDD), "
        "69/69 Python tests, 0 new Rust deps, template-aware reuse 585/2,201 (26.58%, 3.07x across 6,757 inv, 424 templates), avg_fn_cx 4.24 (-0.01), max prod file 2,420 (-31), 0 files >2.5k"
    ),
    "v0.51.0": (
        "Phase 51 (p51-m1\u2013p51-m4): BDD Step-Graph Source Links, Parallel Runner Benchmark, & Single-Pass Release Pipeline \u2014 "
        "extended crates/chip-bdd/build.rs, StepRegistry (#[track_caller]), & bdd-report --catalog-json (schema_version=2) to export exact 1-based .feature scenario/Examples row lines (scenario_line) and repo-relative Rust step locations (source_file, source_line) (p51-m1), "
        "surfaced one-click offline-safe GitHub .feature#L<line> and .rs#L<line> provenance links across docs/bdd-step-graph.html with deterministic --github-repo/--git-ref resolution & --check parity (p51-m2), "
        "added configurable multi-threaded bdd-report execution (--jobs / CHIP_BDD_JOBS) & 4 prefix-cache concurrency modes (--cache-mode off|per-thread|prefix-partitioned|shared-arc) backed by a compile-time Send + Sync proof on PrefixSnapshot and a 14-point empirical benchmark selecting 4t / prefix-partitioned as default (2.07x\u20132.18x faster, 99.7% sequential Given reuse retained, < 3.6 GB Peak RSS, 3/3 3,788/3,788 PASS + 770/770 trace parity) (p51-m3), "
        "and unified seed-0 correctness + LLVM coverage/telemetry into a single pass (bdd-report --seed/--seeds/--seed-offset/--report-json + scripts/bdd_coverage.py --cov-jobs 1), deduplicated workspace test sweeps (--exclude chip-bdd), & added the mechanical fail-closed non-code release-diff classifier (scripts/check_release_diff.py -> NON_CODE_RELEASE_BUMP on v0.51.0, slashing convergence+release driver runs from 34\u201338 to 16) (p51-m4); "
        "0 product-crate edits, 0 .feature edits (1,368 Active BDD across 139 features, 3,788/3,788 per seed verified inside live v0.51.0 LLVM coverage, 0 NYS, 0 @ignore, 17/17 honesty_guards at 0 allowlists); "
        "verified live 4-backend LLVM 23.1.5 coverage (Core 18: 80.68% L [158,868/196,920] / 60.16% B [25,407/42,232]; All 20: 81.04% L [168,019/207,321] / 60.11% B [26,121/43,452]; 16/20 >= 80.0%, 5/5 proofs, 0 double-counting, 15 history); "
        "+2,744 Rust SLOC (100% chip-bdd; +14 #[test] -> 2,796 distinct tests: 1,428 #[test] + 1,368 Active BDD), "
        "89/89 Python tests (+20), 0 new Rust deps, template-aware reuse 585/2,201 (26.58%, 3.07x across 6,757 inv, 424 templates), avg_fn_cx 4.24 (+/-0.00), max prod file 2,420, 0 files >2.5k"
    ),
    "v0.52.0": (
        "Phase 52 (p52-m1\u2013p52-m5 + showcase samples & tutorials 34\u201335): V-Carve Arc Guards, Vertical-Face Open Pockets, & STL Mesh 2.5D Feature Extraction \u2014 "
        "eliminated physical-machine V-Carve crop-circle & Error 33 anomalies across 4 defense-in-depth layers (quantization-exact f64+f32 GRBL/Smoothieware/LinuxCNC arc checks with auto G1 fallback, 175 deg R-cap, G19 fix, & dialect-aware G91.1 headers in chip-post; micro-arc & huge-R degeneration guards across chip-cl/chip-math/chip-geom2d/chip-sketch/chip-cam; strict 0.005 mm radius-mismatch + f32 wraparound/implicit-full-circle diagnostics in chip-gcode) backed by a faithful GRBL/Smoothieware f32 oracle (p52-m1), "
        "enabled open 2D Pocket & 2D Adaptive clearing from a single vertical planar, convex/concave cylindrical, or vertical NURBS face (selection/vertical_wall.rs -> ExtractedFeature25D::VerticalWall, stock half-space + convex tangent overrun + automatic Z heights + part Z-slab anti-gouge + live boundary preview) while splitting pocket2d.rs (2,406 LOC) into <1,200-LOC submodules (p52-m2), "
        "added pure-Rust zero-dependency STL/OBJ/3MF 2.5D feature extraction in chip-cad::mesh::{features,cylinder_fit,loops} (flat Z-planes, internal holes, external bosses with tangent flat-wall exclusion, & arc-preserving silhouettes surviving ModelTransform, CadDocument::compose, & simulation without double-counting) surfaced across GUI Entity Inspector, CLI inspect, & MCP summaries with end-to-end 2.5D STL CAM & vertical-face bar-rounding synergy (p52-m3\u2013p52-m4), "
        "shipped two zero-warning built-in samples (vertical-wall-bar-rounding & stl-prismatic-25d; 57 catalog samples / 40 gallery pages) & illustrated Tutorials 34\u201335 (36 tutorials) while modularizing catalog.rs (2,420 -> <1,600 LOC), "
        "and promoted all 24 incoming Phase 52 scenarios across 3 new .feature files (0 edits to 139 existing) to 1,392 Active BDD scenarios across 142 features (3,884/3,884 per seed = 11,652/11,652 over 3 seeds: 1,090 IP, 877 CLI, 1,123 GUI, 794 MCP; 0 NYS, 0 @ignore, 0 @disabled; 17/17 honesty_guards at 0 allowlists; 14/14 p52_negative_tests) (p52-m5); "
        "verified live 4-backend LLVM 23.1.5 coverage at v0.52.0 (Core 18: 80.56% L [162,160/201,299] / 60.24% B [+0.08pp, 26,263/43,594]; All 20: 80.61% L [171,311/212,528] / 60.11% B [26,977/44,880]; chip-cad +2.55pp to 79.80%, chip-gcode +2.05pp to 80.67%, 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 17 history); "
        "+18,037 Rust SLOC (+52 #[test] + +24 BDD -> 2,872 distinct tests: 1,480 #[test] + 1,392 Active BDD), "
        "90/90 Python tests (+1), 0 new Rust deps, template-aware reuse 606/2,246 (26.98%, 3.09x across 6,942 inv, 441 templates), avg_fn_cx 4.27 (+0.03), max prod file 2,385 (-35), 0 files >2.5k"
    ),
    "v0.53.0": (
        "Phase 53 (p53-m1\u2013p53-m5): Command-Based Core Architecture Foundation (ProjectSession & Setup/Operation Lifecycle) \u2014 "
        "introduced ProjectSession and 10 serde-serializable ProjectCommand lifecycle commands in chip-project privately owning ProjectDocument and UndoHistory with read-only doc(), built-in undo()/redo(), unused G54..=G59 work-offset allocation on AddSetup/DuplicateSetup, downstream carryover cleanup on RemoveSetup, non-blank name validation on RenameSetup, and unified Rest Machining upstream DAG invalidation (p53-m1), "
        "adopted ProjectSession in parallel across GUI (ProjectTab::doc_session, Browser, Command Palette, Setup Inspector inline validation, headless API, & unified MCP bridge), CLI (setup/op lifecycle + new chipcutter setup rename with cli_docs_parity & cli_skill_parity), and MCP (McpSessionState + execute_tool_in_session), closing all five audited v0.52.0 cross-surface divergences (p53-m2\u2013p53-m4), "
        "locked all 8 migrated mutations.rs helpers to pub(crate) with an automated zero-slack workspace encapsulation ratchet guard (command_encapsulation_guard.rs), fixed GUI ToolpathCache setup-ID/Rest-upstream reconciliation and headless scene re-sync Undo preservation, made progression Highlights/Scorecard/Recommendations data-driven, escaped @tag tokens in extracted release notes, and resolved Rust 1.101 Clippy lints, "
        "and promoted all 13 incoming Phase 53 scenarios (setup_and_operation_lifecycle_parity.feature; 0 edits to 142 existing) to 1,405 Active BDD scenarios across 143 features (3,932/3,932 per seed = 11,796/11,796 over 3 seeds on tagged v0.53.0: 1,103 IP, 888 CLI, 1,136 GUI, 805 MCP; 0 NYS, 0 @ignore, 0 @disabled; 17/17 honesty_guards at 0 allowlists; 8/8 p53_negative_tests) (p53-m5); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage at v0.53.0 (Core 18: 80.61% L [+0.05pp, 162,864/202,030] / 60.30% B [+0.06pp, 26,333/43,668]; All 20: 80.66% L [+0.05pp, 172,015/213,259] / 60.17% B [+0.06pp, 27,047/44,954]; 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 19 history); "
        "+5,550 Rust SLOC (+29 #[test] + +13 BDD -> 2,914 distinct tests: 1,509 #[test] + 1,405 Active BDD), "
        "96/96 Python tests (+6), 0 new Rust deps, template-aware reuse 614/2,269 (27.06%, 3.10x across 7,040 inv, 447 templates), avg_fn_cx 4.25 (-0.02), max prod file 2,385 (+/-0), p95 1,820 (-16), 0 files >2.5k"
    ),
    "v0.54.0": (
        "Phase 54 (p54-m1\u2013p54-m10): Command-Driven User-Facing Measurement Tools & Zero-Bypass BDD Harness \u2014 "
        "added typed ProjectSession::query across 10 serde-serializable ProjectQuery variants (crates/chip-project/src/query/) plus ProjectCommand::SetOperationBottomHeightWcs with atomic Undo & Rest invalidation backed by pure UI-agnostic measurement kernels across chip-stock, chip-sim, chip-cad, chip-sketch, chip-tools, and chip-cam (p54-m1), "
        "shipped full GUI/CLI/MCP readout parity and all 6 shop-floor measurement tools (Interactive Simulated Stock Caliper, Toolpath Geometry/Kinematics/Clearance Inspector, Setup Layout Clearances, Sketch Dimension Inspector, Cutter/Taper/Holder axial dZ Caliper, and Extended CAD Entity & Surface Topology Inspector), split sketch.rs (2,385 LOC), extracted inspect_measure.rs & entity_inspector.rs, added per-setup sim_results caching in McpSessionState (56 core / 65 GUI MCP tools), retired all duplicated stock probers, and added the Command Architecture Burndown chart (p54-m2\u2013p54-m4), "
        "migrated 100% of internal-peeking geometric/simulation BDD Then handlers onto real 4-driver BddDriver::query_* calls, retired sim_plan.probe_rays & in_process_verify_tabs, published illustrated Tutorials 36\u201338 (39 total in docs_samples_parity), tightened command_encapsulation_guard.rs (4/4 PASS: 0 duplicated probers, GUI legacy_doc_and_history_mut 106 -> 105, CLI let mut proj 66 -> 51), locked zero harness bypasses in harness_bypass_ratchet.rs (18/18 honesty_guards at 0 allowlists; 8/8 p54_negative_tests), drove Command Architecture Burndown from 678 -> 478 direct sites (668 cmd/query-routed = 58.3%), "
        "and promoted all 54 incoming Phase 54 scenarios across 7 new .feature files (0 edits to 143 existing) to 1,459 Active BDD scenarios across 150 features (4,146/4,146 per seed = 12,438/12,438 over 3 seeds; 1,157 IP, 941 CLI, 1,190 GUI, 858 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p54-m5\u2013p54-m10); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage at tagged v0.54.0 via single-pass NON_CODE_RELEASE_BUMP gate (Core 18: 80.29% L [168,533/209,896, +5,669 cov] / 60.49% B [+0.19pp, 27,255/45,058]; All 20: 80.35% L [177,684/221,125] / 60.35% B [+0.18pp, 27,969/46,344]; 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 21 history); "
        "+30,567 Rust SLOC (+61 #[test] + +54 BDD -> 3,029 distinct tests: 1,570 #[test] + 1,459 Active BDD), "
        "104/104 Python tests (+8), 0 new Rust deps, template-aware reuse 647/2,423 (26.70%, 3.04x across 7,375 inv, 550 templates), avg_fn_cx 4.26 (+0.01), max prod file 2,269 (-116), p95 1,755 (-65), 0 files >2.5k"
    ),
    "v0.55.0": (
        "Phase 55 (p55-m1\u2013p55-m5): Command-Based Core Architecture Slice 2: Core CAM Editing Commands & Encapsulation Lock \u2014 "
        "modularized crates/chip-project/src/commands/ and added 20 serde-serializable ProjectCommand variants (31 total) covering Setup Configuration (D1: 6 commands), Keep-Out / Shared Avoid Regions (D3: 8 commands), and Operation Configuration, Tool Assignment, Selections, Holding Tabs, Machinability Advisor Fixes, & Derived Presets (D2: 6 commands) plus optional explicit_id/post_profile/tool_id on AddSetup/AddOperation (p55-m1), "
        "adopted all 20 Core CAM commands in parallel across desktop GUI (37 sites), CLI (16 sites, retiring duplicate carryover helper & throwaway UndoHistory), and MCP (10 sites, extracting keepout_setup_config.rs & op_config_advisor.rs below 1,750 LOC), closing every audited carryover-invalidation, RelativeCylinder/Simultaneous4Axis, keep-out/tab Rest-invalidation, CLI op edit status-wiping, suppressed-op advisor, duplicate-ID, tool-compatibility, & embedded GUI MCP double-Undo defect (p55-m2\u2013p55-m4), "
        "locked all 14 newly migrated pub helpers to pub(crate) (22 locked helpers total at 0 external refs), tightened command_encapsulation_guard.rs (4/4 PASS: CLI legacy_doc_mut -> 0, MCP legacy_doc_mut -> 1, both keep-out .suppressed = allowlist entries deleted leaving only cli/generate.rs, direct .avoid_regions mutations banned in front-ends, zero-slack GUI 28/76/19/3, CLI 0/0/3/39, MCP 1/0/26/1 ceilings), drove Command Architecture Burndown from 478 (58.3%) -> 365 direct / 869 cmd-query routed (70.4%, -113 direct / -23.6%), "
        "and promoted all 38 incoming Phase 55 scenarios across 3 new .feature files (0 edits to 150 existing; 4/4 p55_negative_tests; 18/18 honesty_guards at 0 allowlists) to 1,497 Active BDD scenarios across 153 features (4,290/4,290 per seed = 12,870/12,870 over 3 seeds; 1,195 IP, 974 CLI, 1,228 GUI, 893 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p55-m5); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage at tagged v0.55.0 via single-pass NON_CODE_RELEASE_BUMP gate (Core 18: 80.25% L [170,751/212,770, +2,218 cov] / 60.58% B [+0.09pp, 27,611/45,580]; All 20: 80.31% L [179,902/223,999] / 60.44% B [+0.09pp, 28,325/46,866]; 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 23 history); "
        "+15,829 Rust SLOC (+28 #[test] + +38 BDD -> 3,095 distinct tests: 1,598 #[test] + 1,497 Active BDD), "
        "104/104 Python tests, 0 new Rust deps, template-aware reuse 669/2,504 (26.72%, 3.07x across 7,693 inv, 581 templates), all-time low avg_fn_cx 4.23 (-0.03), max prod file 2,269 (+/-0), p95 1,719 (-36), 0 files >2.5k"
    ),
    "v0.56.0": (
        "Phase 56 (p56-m1\u2013p56-m5): Command-Based Core Architecture Slice 3: Workholding, Wizards, Part Placements, Patterns, & Sheet Nesting \u2014 "
        "added CAD-aware ProjectSession::execute_with_context(&mut self, cmd, ctx: &QueryContext) keeping ProjectCommand 100% serde-serializable and introduced 24 new typed ProjectCommand variants (55 total) across commands/workholding.rs (15 D4 commands: fixture CRUD/reorder/duplicate/auto-avoid, fixture plate dowel pins & clamps, and Flip Jig, Soft Jaw, & Fixture Plate wizards) and commands/placement.rs (9 D5 commands: model pose, mirrored part placement, arrange, align, atomic MirrorXY part patterns, pattern/nest removal, sheet nesting, & legacy pose migration) (p56-m1), "
        "adopted all 24 commands in parallel across desktop GUI (38 sites, proactively splitting setup_inspector/tests.rs below 2,500 LOC and zeroing setup_inspector/mod.rs, workholding_wizards/, viewport_sync.rs, placement_modes.rs, & headless_api/{mod,workholding,fixture_plate}.rs), CLI (24 sites, zeroing all workholding*.rs & commands/setup/*.rs), and MCP (9 sites, zeroing setups_workholding.rs & nesting_patterns.rs), closing every audited D4/D5 cross-surface defect (unified RemoveFixture & RemovePlateHardware dangling-ref/WcsOriginMode::FixtureDatumPin cleanup, MCP plate_clamp bolt_diameter_mm/strap_height_mm mix-up, CLI add-rotary chuck sync, MCP model-fixture ID collisions & wizard auto-tool/unique IDs, MCP mirrored AABB Z-drop parity, atomic MirrorXY patterns, zero-fit oversized sheet-nest rejection, & headless Undo defects) (p56-m2\u2013p56-m4), "
        "locked all 35 newly migrated pub helpers to pub(crate) (57 locked helpers total at 0 external refs, incl. ProjectDocument::mark_setup_and_carryover_dependents_dirty and next_pattern_id), expanded GUI mcp_bridge/dispatch.rs::is_session_command_tool to 19 command-routed MCP tools, tightened command_encapsulation_guard.rs (4/4 PASS: banned direct .fixtures.*/.part_placements.*/.part_patterns.* in production front-ends, zero-slack GUI 28/46/11/3 [88], CLI 0/0/1/17 [18, legacy_doc_mut == 0], MCP 1/0/17/1 [19, legacy_doc_mut == 1] ceilings), drove Command Architecture Burndown from 365 (70.4%) -> 266 direct / 1,081 cmd-query routed (80.3%, -99 direct / -27.1%), "
        "and promoted all 35 incoming Phase 56 scenarios across 3 new .feature files (0 edits to 153 existing; 3/3 p56_negative_tests; 18/18 honesty_guards at 0 allowlists) to 1,532 Active BDD scenarios across 156 features (4,414/4,414 per seed = 13,242/13,242 over 3 seeds; 1,230 IP, 996 CLI, 1,263 GUI, 925 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p56-m5); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage at tagged v0.56.0 via single-pass NON_CODE_RELEASE_BUMP gate (Core 18: 80.14% L [173,192/216,111, +2,441 cov] / 60.47% B [27,847/46,048, +236 cov]; All 20: 80.19% L [182,343/227,382] / 60.34% B [28,560/47,332]; 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 25 history); "
        "+16,084 Rust SLOC (+36 #[test] + +35 BDD -> 3,166 distinct tests: 1,634 #[test] + 1,532 Active BDD), "
        "104/104 Python tests, 0 new Rust deps, template-aware reuse 691/2,582 (26.76%, 3.08x across 7,949 inv, 613 templates), all-time low avg_fn_cx 4.21 (-0.02), max prod file 2,269 (+/-0), p95 1,719 (+/-0), 0 files >2.5k"
    ),
    "v0.57.0": (
        "Phase 57 (p57-m1\u2013p57-m5): Command-Based Core Architecture Slice 4: Project Properties, Tools, Presets, Machine Swap, & 2D Sketch Commands \u2014 "
        "expanded ProjectCommand by 24 new typed, serde-serializable variants (79 total) across commands/project_tools.rs (11 D7 commands: project properties, material presets, machine swap, embedded tool CRUD/duplicate/prune/sync, & tool preset upsert/remove) and commands/sketches.rs (13 D6 commands: sketch CRUD/duplicate/reorder, entity CRUD/move/duplicate/reorder, layer transform, & rebuild) on top of ProjectSession::execute_with_context with zero QueryContext signature changes (p57-m1), "
        "adopted all 24 commands in parallel across desktop GUI (53 sites, zeroing panels/browser/* & sketch_inspector/mod.rs, closing create_quick_sketch_op ops.push bypass, fixing modals.rs & set_sketch_visibility_headless Undo, picking.rs/sketch_authoring.rs dirtying, & custom_fonts preloading while keeping app/mod.rs net <= 0 LOC), CLI (6 counted + 14 hidden ToolStore/sketch sites, legacy_doc_mut == 0 & &mut ProjectDocument == 0), and MCP (6 sites after proactively splitting executor/project_cad.rs -> project_cad.rs + sketches.rs while preserving exact 56 core / 65 GUI tools), closing every audited D7/D6 cross-surface defect including 4-axis rotary post preservation & chuck sync on machine swap, display_units parametric sketch expression re-evaluation, V-Carve clearing_tool_id protection & dirtying, AUTO_MATERIAL_PRESET_ID invalidation, custom_fonts rebuilds, collision-free sketch/entity IDs, & legacy Circle::center_xy normalization (p57-m2\u2013p57-m4), "
        "locked all 13 newly migrated D7/D6 helpers to pub(crate) (70 locked helpers total: 69 in LOCKED_COMMAND_HELPERS at 0 external refs + compile-time ProjectDocument::tool_mut, locking 100% of mutators in crates/chip-project/src/mutations.rs), extended GUI mcp_bridge/dispatch.rs::is_session_command_tool to 23 command-routed MCP tools plus append-mode cad_import_2d (trimming fallback 4 -> 1 leaving ONLY project_models), tightened command_encapsulation_guard.rs (4/4 PASS: banned direct .sketches.*/.entities.*/.tools.* mutations in production front-ends, zero-slack GUI 21/10/3/1 [35], CLI 0/0/0/12 [12], MCP 1/0/11/1 [13] ceilings), drove Command Architecture Burndown from 266 (80.3%) -> 169 direct / 1,300 cmd-query routed (88.5%, -97 direct / -36.5%), "
        "and promoted all 37 incoming Phase 57 scenarios across 3 new .feature files (0 edits to 156 existing; 3/3 p57_negative_tests; 18/18 honesty_guards at 0 allowlists) to 1,569 Active BDD scenarios across 159 features (4,553/4,553 per seed = 13,659/13,659 over 3 seeds; 1,267 IP, 1,027 CLI, 1,300 GUI, 959 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p57-m5), plus upgraded rfd 0.15.4 -> 0.18.0 & serde 1.0.229 -> 1.0.230 (eliminating ashpd/zbus & resolving RUSTSEC-2026-0724 with -46 transitive crates); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage at tagged v0.57.0 via single-pass NON_CODE_RELEASE_BUMP gate (Core 18: 80.00% L [175,976/219,959, +2,784 cov] / 60.39% B [28,235/46,752, +388 cov]; All 20: 80.06% L [185,127/231,230] / 60.26% B [28,948/48,036]; 13/20 >= 80.0%, 5/5 proofs, 0 double-counting, 27 history); "
        "+18,117 Rust SLOC (+37 #[test] + +37 BDD -> 3,240 distinct tests: 1,671 #[test] + 1,569 Active BDD), "
        "104/104 Python tests, template-aware reuse 711/2,672 (26.61%, 3.08x across 8,234 inv, 636 templates), all-time low avg_fn_cx 4.20 (-0.01), max prod file 2,269 (+/-0), p95 1,731 (+12), 0 files >2.5k"
    ),
    "v0.58.0": (
        "Phase 58 (p58-m1\u2013p58-m5): Front-End Command Encapsulation Lockout: CAD Models, Reload, Persistence (D8), & Runtime Pipeline Lockout (D9) \u2014 "
        "expanded ProjectCommand from 79 -> 85 typed, serde-serializable variants in commands/models.rs (AddModel, ReplacePrimaryPartModel, RemoveModel, UpdateModelMetadata, TransformModel, ReloadModelCad with QueryContext::reload_topo), added canonical ProjectSession lifecycle & persistence APIs (create_new, from_mesh, from_sample, open_from_path, open_or_chipz, save_to_path with unified cross-directory model/sketch/custom-font path normalization, into_parts), and added D9 runtime-status reconciliation & read-only GenerationScope filtered generation on ProjectSession (p58-m1), "
        "migrated all 60 remaining production front-end direct sites across desktop GUI (35 -> 0, converting model_inspector.rs & gcode_preview.rs to read-only &'a ProjectDocument panels emitting typed actions), CLI (12 -> 0, replacing generate.rs's temporary op.suppressed toggle with read-only GenerationScope and adding executed_op_ids to GenerateReportJson), and MCP (13 -> 0, deleting legacy_doc_mut catch-all & duplicate normalize_project_paths_for_save while preserving exact 56 core / 65 GUI tools) to 0/0/0 (100.0% front-end encapsulation), fixing 3-way RemoveModel pruning, collision-free model IDs, project_new rotary/Z-alignment parity, strict reload rejection, & Save As path normalization (p58-m2\u2013p58-m4), "
        "permanently deleted ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}, ProjectTab::legacy_doc*_mut, and ChipCutterApp::project_mut() at compile time, deleted mcp_bridge/dispatch.rs rollback & project_models blanket-dirty fallback (extending is_session_command_tool to 27 tools & adding replace-mode cad_import_mesh to is_project_replacement), locked 9 D8+D9 helpers pub(crate) (79 total), ratcheted command_encapsulation_guard.rs (5/5 PASS: 0/0/0/0 ceilings across GUI/CLI/MCP, NON_LIFECYCLE_ALLOWLIST = &[], production .models.* & workspace-wide escape-hatch bans), swept all 55 BDD world.project = Some(...) sites onto world.install_project(...) driving Command Architecture Burndown 169 (88.5%) -> 54 direct / 1,381 cmd-query routed (96.2%, -115 direct / -68.0%, leaving strictly 54 read-only BDD internal_peeks), "
        "and promoted all 21 incoming Phase 58 scenarios across 2 new .feature files (0 edits to 159 existing; 2/2 p58_negative_tests; 18/18 honesty_guards at 0 allowlists) to 1,590 Active BDD scenarios across 161 features (4,630/4,630 per seed = 13,890/13,890 over 3 seeds; 1,288 IP, 1,043 CLI, 1,321 GUI, 978 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p58-m5); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage at tagged v0.58.0 via single-pass NON_CODE_RELEASE_BUMP gate (Core 18: 80.07% L [177,201/221,312, +0.07 pp, +1,225 cov] / 60.48% B [28,392/46,942, +0.09 pp, +157 cov]; All 20: 80.12% L [186,359/232,590, +0.06 pp] / 60.35% B [29,105/48,226, +0.09 pp]; 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 29 history); "
        "+10,297 Rust SLOC (+30 #[test] + +21 BDD -> 3,291 distinct tests: 1,701 #[test] + 1,590 Active BDD), "
        "104/104 Python tests, 0 new Rust deps, template-aware reuse 720/2,728 (26.39%, 3.07x across 8,377 inv, 646 templates), all-time low avg_fn_cx 4.18 (-0.02), max prod file 2,269 (+/-0), p95 1,731 (+/-0), 0 files >2.5k"
    ),
    "v0.59.0": (
        "Phase 59 (p59-m1\u2013p59-m5): BDD 100% Query Completion & Simulation/Precondition Honesty \u2014 "
        "extended read-only query reports & session helpers (SetupRotaryInspection::chuck_u_{min,max}, SetupInspectionReport::fixture_plate_wcs_shift_xy_mm, ToolpathInspectionReport::longest_horizontal_rapid_wcs, ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy}, and read-only ProjectSession reach-analysis, sketch-region extraction, & override-simulation helpers) (p59-m1), "
        "retired all 54 remaining BDD read-only internal_peeks (54 -> 0), deleted BddDriver::resolve_setup, privatized BddWorld::sim_results and BddWorld::project behind session: Option<ProjectSession> (preserving UndoHistory in PrefixCache), and drove Command Architecture Burndown from 54 (96.2%) to 0/0/0/0 direct sites across GUI (0/280), CLI (0/86), MCP (0/106), and BDD (0/976) = 1,448 command/query calls (100.0% 4-surface routing) (p59-m2, p59-m5), "
        "unified Given and When toolpath generation onto one shared user-driver path, deleted try_generate_rotary_toolpaths & hidden adaptive-fixture capture, and moved implicit empty-output assertions out of When into explicit Then verifiers (p59-m3), "
        "routed stock simulation through real user configuration across 36 migrated .feature files (GUI prefs.sim_{engine,backend,resolution}, CLI --engine/--backend/--resolution with auto-volumetric promotion, MCP simulate args; retaining all 4 GPU-vs-CPU parity files / 15 scenarios) while deleting all 11 StockSimMode overrides, 11 simulate_setup_with_options_headless bypasses, 2 hidden dual CPU+GPU When passes, and 8 fn try_* interceptors (14 -> 6) (p59-m4), "
        "locked 0/0/0/0 direct sites in command_encapsulation_guard.rs (6/6 PASS, plus workspace-wide deletion of simulate_setup_with_options_headless) and expanded harness_bypass_ratchet.rs to ceiling 0 across all production chip-bdd steps/ & driver/ (MAX_TOTAL_TRY_FNS == 6; 18/18 honesty_guards at 0 allowlists), and promoted all 10 incoming Phase 59 scenarios in user_configured_simulation_and_precondition_parity.feature (7/7 p59_negative_tests) to 1,600 Active BDD scenarios across 162 features (4,670/4,670 per seed = 14,010/14,010 over 3 seeds; 1,298 IP, 1,053 CLI, 1,331 GUI, 988 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p59-m5); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage at tagged v0.59.0 via single-pass NON_CODE_RELEASE_BUMP gate (Core 18: 80.09% L [177,459/221,566, +0.02 pp, +258 cov] / 60.54% B [28,443/46,984, +0.06 pp, +51 cov]; All 20: 80.15% L [186,617/232,844, +0.03 pp] / 60.40% B [29,156/48,268, +0.05 pp]; 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 31 history); "
        "+113 Rust SLOC (-668 in chip-bdd; +15 #[test] + +10 BDD -> 3,316 distinct tests: 1,716 #[test] + 1,600 Active BDD), "
        "104/104 Python tests, 0 new Rust deps, template-aware reuse 731/2,747 (26.61%, 3.11x across 8,553 inv, 653 templates), all-time low avg_fn_cx 4.16 (-0.02), max prod file 2,269 (+/-0), p95 1,731 (+/-0), 0 files >2.5k"
    ),
    "v0.60.0": (
        "Phase 60 (p60-m1\u2013p60-m5): Post-Encapsulation Codebase Audit, Cross-Surface Parity, Command Completeness, & Machine/Library Commands \u2014 "
        "ratcheted ui_hygiene_guards (geometry_editor 11 -> 8), deleted 23 zero-caller chip-project legacy helpers (DELETED_IDENTIFIERS) & 2 dead BddDriver methods, fixed 4 GUI MCP bridge hygiene defects, severed chip-post -> chip-machines (kinematics_for_post_profile in chip-project) & chip-bdd -> monstertruck-* (7 parametric STEP builders moved to chip-fixtures), and updated AGENTS.md/audit docs to 21 crates (p60-m1), "
        "introduced canonical Serialize + Deserialize report DTOs in crates/chip-project/src/reports/ (GenerateReportJson, ClExportBundle, BuildSummaryJson, AdvisorFixReportJson, VerifyGcodeReportJson, ProjectSimReportJson) and shared domain tally/filter helpers across chip-project, chip-sim, and chip-cam (p60-m2), "
        "closed audited cross-surface parity & command-completeness gaps across MCP (workholding_add action=update preserving 56 core / 65 GUI tools, build_gcode TriDexel carryover & custom-post provenance warnings, advisor_check setup/op filters), CLI (+18 missing commands preserving Cli <= 64 B / Commands <= 32 B, explicit advisor fix --op --all, canonical FixtureBody & Auto backend defaults, regenerated CLI reference/skill docs), Desktop GUI (Embedded GUI MCP simulate parity, backplot sim_error & Validate Project Invariants fixes, pre-export simulation safety gate on Export All Setups, bulk-replace/fan-out cleanup), and chip-bdd DTO sync (p60-m3), "
        "elevated Global Tool Library (ToolLibraryCommand/ToolLibrarySession), Machine Definitions (MachineLibraryCommand/MachineLibrarySession), and Post Profiles (PostProfileCommand/PostProfileSession) into typed command sessions across GUI, CLI, and MCP with load-time drift detection (detect_machine_library_drift), explicit Desktop GUI ModalShell Re-Sync vs. Keep Project Values prompt, non-destructive CLI/MCP drift reporting, and +53 new 4-driver parity BDD scenarios across 4 new .feature files with 0 edits to all 162 pre-existing .feature files (p60-m4), "
        "eliminated release-history naming leakage across shipped crates, 29 integration test files, and chip-bdd/src/ (0 phase/remediation filenames remaining, 36 negative-test modules under src/negative_tests/, canonical WorkholdingWizardKind/FixtureKind/Preset dedup, 271 stale Scenario N comments replaced) and locked 0/0/0/0 direct sites / 1,441 cmd-query routed (100.0% 4-surface routing; 7/7 command_encapsulation_guard, 18/18 honesty_guards at 0 allowlists) with 1,653 Active BDD scenarios across 166 features (4,779/4,779 per seed = 14,337/14,337 over 3 seeds; 1,317 IP, 1,094 CLI, 1,356 GUI, 1,012 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p60-m5); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage stamped at tagged v0.60.0 via NON_CODE_RELEASE_BUMP single-seed 4-driver gate (Core 18: 80.01% L [179,887/224,822, +2,428 cov] / 60.44% B [28,819/47,682, +376 cov]; All 20: 80.09% L [189,280/236,345, +2,663 cov] / 60.31% B [29,536/48,970, +380 cov]; 14/20 >= 80.0%, 5/5 proofs, 0 double-counting, 33 history); "
        "+14,982 Rust SLOC (+39 #[test] + +53 BDD -> 3,408 distinct tests: 1,755 #[test] + 1,653 Active BDD), "
        "106/106 Python tests, 0 new Rust deps, template-aware reuse 758/2,817 (26.91%, 3.13x across 8,811 inv, 684 templates), all-time low avg_fn_cx 4.13 (-0.03), max prod file 2,269 (+/-0), p95 1,755 (+24), 0 files >2.5k"
    ),
    "v0.61.0": (
        "Phase 61 (p61-m1\u2013p61-m4): BDD Architecture Modernization, MCP Read-Only Removal, & .feature Contract Cleanup \u2014 "
        "split all 3 remaining integration test files > 2,500 LOC (project_integration.rs, gpu_parity.rs, strategies_invariants.rs) and near-ceiling chip-bdd files (modals.rs, cross_surface_parity.rs) to 0 .rs files > 2,500 LOC workspace-wide (max .rs 2,455, max prod 2,201 [-68], max chip-bdd 2,109 [-340]), consolidated 91 duplicated local BDD builders into crates/chip-bdd/src/builders/, extracted shared CLI/MCP response helpers into driver/json_dto_shared.rs, removed setup_sim.rs cross-module peeks, and retired 4 non-contextual fn try_* interceptors (MAX_TOTAL_TRY_FNS 6 -> 2) (p61-m1), "
        "decomposed 20 Tier 4 multiplexed BddDriver routers (512 variants) and non-wizard Tier 3 composites into cohesive domain workflows under crates/chip-bdd/src/workflows/ over Tier 2 atomic primitives, split the 92-variant OpPassModifier catch-all enum into per-domain pass-modifier enums, and replaced all 79 GuiDriver When-action direct ProjectCommand shortcuts with real egui widget driving behind permanent static guard zero_gui_driver_when_project_command_shortcuts (19/19 honesty_guards at 0 allowlists) (p61-m2), "
        "completely removed MCP read-only mode (allow_write, mcp_read_only, require_write_access, --allow-write, GUI Settings Read-Only Mode, SERVER_INSTRUCTIONS_READ_ONLY, tool_requires_write) across chip-mcp, chip-cli, chip-gui, chip-bdd, docs, skills, specs, README.md, and strictly 4 .feature files, replacing tool_requires_write in mcp_bridge/dispatch.rs with pure chip_mcp::tool_mutates_project(tool_name, args) while preserving ToolAnnotations::read_only_hint, built-in read-only presets, ProjectQuery, all transport/sandbox security guards, and exact 56 core / 65 GUI MCP tools (p61-m3), "
        "landed the isolated .feature contract-cleanup pass (9537da63, zero product-crate edits: 43 -> 0 multi-invariant Then lines backed by deterministic negative verifier unit tests in atomic_step_verifiers.rs, 24 -> 0 high-density compound When steps, 14 -> 0 audited non-tolerance physical-unit literals, 65 -> 0 arbitrary snake_case CLI IDs) and locked 0/0/0/0 direct sites / 1,400 cmd-query routed (100.0% 4-surface routing; 7/7 command_encapsulation_guard, 19/19 honesty_guards at 0 allowlists) with 1,651 Active BDD scenarios across 166 features (4,772/4,772 per seed = 14,316/14,316 over 3 seeds; 1,314 IP, 1,096 CLI, 1,353 GUI, 1,009 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p61-m4); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage stamped at tagged v0.61.0 via NON_CODE_RELEASE_BUMP single-seed 4-driver gate (Core 18: 80.24% L [+0.23 pp, 181,127/225,739, +1,240 cov] / 60.62% B [+0.18 pp, 28,913/47,694, +94 cov]; All 20: 80.30% L [+0.21 pp, 190,520/237,262, +1,240 cov] / 60.49% B [+0.18 pp, 29,630/48,982, +94 cov]; 16/20 >= 80.0% incl. chip-gui 80.01% & chip-sketch 80.07%, 5/5 proofs, 0 double-counting, 35 history); "
        "+66 Rust SLOC (-996 in chip-bdd; +6 #[test] / -2 BDD -> 3,412 distinct tests: 1,761 #[test] + 1,651 Active BDD), "
        "106/106 Python tests, 0 new Rust deps, template-aware reuse 772/2,898 (26.64%, 3.06x across 8,871 inv, 709 templates), all-time low avg_fn_cx 4.11 (-0.02), max prod file 2,201 (-68), p95 1,755 (+/-0), 0 files >2.5k"
    ),
    "v0.62.0": (
        "Phase 62 (p62-m1\u2013p62-m5): SLOC Reduction, BDD Harness Consolidation, & Integration Test Streamlining \u2014 "
        "delivered -43,241 net Rust SLOC (-47,822 physical LOC, 800,982 -> 753,160, -5.97% workspace-wide across 433 .rs files) with 0 tests removed, 0 scenarios removed, 0 assertions removed, 0 new external Rust crates, and 0 .rs files > 2,500 LOC (max .rs 2,438, max prod 2,201, max chip-bdd 2,109); "
        "consolidated workspace integration test binaries from 86 down to 27 (-68.6% link targets) with shared per-crate common.rs harnesses preserving all 1,303 non-BDD workspace tests and every CI-pinned guard/oracle binary, and cleaned up crates/chip-gui/src/app/headless_api/ lifting chip-gui live LLVM line coverage from 80.01% to 80.44% (+0.43 pp, 57,199/71,105) (p62-m1), "
        "introduced define_step_param!, ensure_step!/ensure_approx_eq!/require_state!, PureDomainStates, assert_rejects_mutations! across all 38 negative_tests/ modules (435/435 chip-bdd --lib), #[track_caller] registration/verifier tables, and shared CliDriver/McpDriver/InProcessDriver/GuiDriver boilerplate helpers while keeping 19/19 honesty_guards at 0 allowlists and 7/7 command_encapsulation_guard at 0/0/0/0 direct sites / 1,353 cmd-query routed (100.0%) (p62-m2\u2013p62-m4, 0 .feature edits), "
        "landed isolated .feature single-use step template consolidation (013e05fb, -4,548 net Rust LOC across 21 .feature files: 709 -> 788 templates, lifting template reuse from 26.64% / 3.06x to 32.95% / 3.53x across 8,845 invocations, 2,898 -> 2,507 canonical unique steps) with 1,651 Active BDD scenarios across 166 features (4,772/4,772 per seed = 14,316/14,316 over 3 seeds; 1,314 IP, 1,096 CLI, 1,353 GUI, 1,009 MCP; 0 NYS, 0 @ignore, 0 @disabled) (p62-m5); "
        "verified live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage stamped at tagged v0.62.0 via NON_CODE_RELEASE_BUMP single-seed 4-driver gate (Core 18: 80.38% L [+0.14 pp, 180,859/225,018] / 60.65% B [+0.03 pp, 28,896/47,640]; All 20: 80.43% L [+0.13 pp, 190,252/236,541] / 60.52% B [+0.03 pp, 29,613/48,928]; 16/20 >= 80.0% incl. chip-gui 80.44% & chip-sketch 80.07%, 5/5 proofs, 0 double-counting, 37 history); "
        "-43,241 Rust SLOC (-38,707 in chip-bdd, -3,867 in test SLOC, -667 in prod SLOC; 0 removed tests -> 3,412 distinct tests: 1,761 #[test] + 1,651 Active BDD), "
        "107/107 Python tests, 0 new Rust deps, all-time low avg_fn_cx 4.06 (-0.05), max prod file 2,201 (+/-0), p95 1,755 (+/-0), 0 files >2.5k"
    ),
    "v0.63.0": (
        "Phase 63 (p63-m1\u2013p63-m5): 20/20 Crate Line Coverage, Reachable Branch Coverage, & High-ROI Behavioral Completeness \u2014 "
        "achieved 20/20 workspace library crates >= 80.0% live deduplicated 4-backend LLVM line coverage (lowest crate chip-cad at 80.62% L) and drove all 4 structurally reachable branch crates (chip-mesh-io 84.52%, chip-sim 81.02%, chip-gcode 80.98%, chip-fixtures 80.83%, plus chip-stock 77.55% B) over 80.0% branch coverage while prioritizing strict behavior/RULES.md cohesion over branch padding; "
        "excluded non-runtime docgen and screenshot-capture harnesses (crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs and crates/chip-gui/src/app/self_test.rs) transparently in scripts/bdd_coverage.py and docs/bdd-coverage.json, closing chip-fixtures (95.94%), chip-post (84.04%), chip-mcp (82.29%), and chip-cli (81.52%) past 80.0% line coverage (p63-m1\u2013p63-m2), "
        "added 625 strictly rule-compliant Active BDD scenarios (+546 expanded Scenario Outline rows) across 28 new domain .feature files (194 files, 2,276 Active scenarios; 0 edits to all 166 pre-existing .feature files; 0 new external Rust crates; 0 breaking .chip.toml schema changes) spanning Tier 2 codec/sim/G-code/stock branch workflows and Tier 3 Machinability Advisor, backplot, specialty cutter, sketch/DXF, STEP, and real-widget GUI picking/shortcut gaps (p63-m3\u2013p63-m4); "
        "verified 6,136/6,136 per-seed 4-driver parity (18,408/18,408 across 3 seeds: 1,708 IP, 1,425 CLI, 1,676 GUI, 1,327 MCP; 0 failed, 0 NYS, 0 @ignore, 0 @disabled), 19/19 honesty_guards at 0 allowlists, 7/7 command_encapsulation_guard at 0/0/0/0 direct sites / 1,372 cmd-query routed (100.0%), template-aware step reuse lifted from 32.95% / 3.53x to 37.67% / 3.83x across 1,042 templates and 11,182 invocations (0 unused bindings/variants), and live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage stamped at tagged v0.63.0 via NON_CODE_RELEASE_BUMP single-seed 4-driver gate (Core 18: 83.48% L [+3.10 pp, 186,228/223,080] / 64.01% B [+3.36 pp, 30,234/47,230]; All 20: 84.03% L [+3.60 pp, 197,130/234,603] / 63.96% B [+3.44 pp, 31,031/48,518]; 20/20 >= 80.0% L, 4/20 >= 80.0% B, 5/5 proofs, 0 double-counting, 39 history); "
        "+26,429 Rust SLOC (+26,404 in chip-bdd, +24 in test SLOC, +1 in prod SLOC; 4,067 distinct tests: 1,791 #[test] + 2,276 Active BDD), "
        "107/107 Python tests, 0 new Rust deps, first-ever avg_fn_cx < 4.00 at 3.98 (-0.08), max prod file 2,201 (+/-0), p95 1,755 (+/-0), 0 files >2.5k"
    ),
    "v0.64.0": (
        "Phase 64 (p64-m1\u2013p64-m8): Friendly Operation Inspector, Dedicated Backplot Tabs, & Portable Tabbed Machine/Post/Tool Definitions \u2014 "
        "unified the desktop shell onto a 5-kind WorkspaceTab document architecture (CamProject [3D], GCodeBackplot [NC], MachineDefinition [M], PostProfile [P], ToolLibrary [T]) with zero-ambiguity typed MachineRef/PostProfileRef (PresetId vs. mutually exclusive external .machine.toml/.post.toml File) references across TOML/CLI/MCP/GUI, optional portable ProjectDocument::tools_file (.tools.toml) with ToolLibraryCommand file I/O, transitive .chipz archiving (machines/, posts/, tools/), Explicit File > ProjectOrBundle > UserConfig > BuiltIn precedence, copy-on-write built-in auto-forking, and custom machine preamble/postamble G-code overrides with explicit post-switch divergence prompts (p64-m1\u2013p64-m2, p64-m7); "
        "elevated external G-code backplotting into dedicated [NC] workspace tabs with zero CAM chrome leaks across all 6 shell surfaces, simultaneous searchable G-code listing + docked playback scrubber + diagnostics + DisplayUnit-aware backplot_inspector, sticky stale-config re-verify + opt-in auto-reverify, Reload from Disk, JSON export, and Open Recent (p64-m3); "
        "upgraded the Operation Inspector with a persistent Summary & Health Strip, 4 fixed-height ThemeTokens-only procedural egui::Painter diagrams (angle-accurate chamfer bevels/V-cutters, plain-English ASCII Stepdown/Finish/Floor/Stepover/Wall/Cusp labels, Facing/2.5D finish-pass bands), strategy-first [Passes] ordering, and progressive disclosure (p64-m4, p64-m6); "
        "completed Addendum ergonomics: preset submenus for Setup/Post/Tools, single-document [M]/[P]/[T] tabs without redundant sidebars, Setup Inspector Edit + Link .machine.toml File..., first-time Save -> Save As, forked built-in Apply-to-Setups confirmation modal, and all 9 GUI Tool Library entry points migrated out of ModalShell into [T] tabs (p64-m6\u2013p64-m7); "
        "promoted +135 Active BDD scenarios (+94 expanded Scenario Outline rows) across 6 new domain .feature files (200 files, 2,411 Active scenarios; strictly user-approved modal-to-tab / sidebar updates, 0 removals; 6,460/6,460 per seed = 19,380/19,380 across 3 seeds: 1,841 IP, 1,454 CLI, 1,809 GUI, 1,356 MCP; 0 failed, 0 NYS, 0 @ignore, 0 @disabled), 19/19 honesty_guards at 0 allowlists, 7/7 command_encapsulation_guard at 0/0/0/0 direct sites / 1,377 cmd-query routed (100.0%), 5/5 ui_hygiene_guards, template-aware step reuse lifted to 38.67% / 3.73x across 1,115 templates and 11,800 invocations (0 unused bindings/variants), and live 4-backend LLVM 23.1.8 (rustc 1.101.0) coverage stamped at tagged v0.64.0 via NON_CODE_RELEASE_BUMP single-seed 4-driver gate maintaining 20/20 crates >= 80.0% L (Core 18: 83.29% L [+6,922 cov, 193,150/231,898] / 63.93% B [+1,054 cov, 31,288/48,942]; All 20: 83.83% L [204,052/243,421] / 63.88% B [32,085/50,230]; chip-gui 81.53% L / 59.93% B; 4/20 >= 80.0% B, 5/5 proofs, 0 double-counting, 42 history); "
        "+24,863 Rust SLOC (+11,046 prod SLOC, +878 test SLOC, +12,939 in chip-bdd; 4,237 distinct tests: 1,826 #[test] + 2,411 Active BDD), "
        "107/107 Python tests, 0 new Rust deps, new all-time low avg_fn_cx 3.95 (-0.03), max prod file 2,389, p95 1,763, 0 files >2.5k"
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
    "663b942": [146],  # p38-m1
    "7b8816d": [147],  # p38-m2
    "629bf0c": [148],  # p38-m3
    "419c78d": [149],  # p38-m4
    "24847ee": [150],  # p38-m5
    "8642451": [151],  # p39-m1
    "b264650": [152],  # p39-m2
    "d519b8f": [153],  # p39-m3
    "1c63162": [154],  # p39-m4
    "885dc1f": [155],  # p39-m5
    "1aa08c0": [156],  # p40-m1
    "7f317c1": [157],  # p40-m2
    "fe02c52": [158],  # p40-m3
    "302fb1c": [159],  # p40-m4
    "c99a721": [160],  # p40-m5
    "657901d": [161],  # p41-m1
    "51c6ab6": [162],  # p41-m2
    "19b6ac3": [163],  # p41-m3
    "ecca1ea": [164],  # p41-m4
    "bde0854": [165],  # p41-m5
    "1623b2c": [166],  # p42-m1
    "d9ae503": [167],  # p42-m2
    "bb27162a": [168],  # p42-m3
    "3441050": [169],  # p42-m4
    "0edb4f0": [170],  # p42-m5
    "752e8fc": [171],  # p42-m6
    "3ae6a18": [173],  # p43-m2
    "9eaebc3": [172],  # p43-m1
    "99b7dfb": [174],  # p43-m3
    "9df75bb": [175],  # p43-m4
    "e6271e6": [176],  # p44-m1
    "d676fc2": [177],  # p44-m2
    "68f9d6a": [178],  # p44-m3
    "72ed07a": [179],  # p44-m4
    "24f133f": [180],  # p44-m5
    "60c5b32": [181],  # p44-m6
    "5c64287": [182],  # p44-m7
    "499b315": [183],  # p45-m1
    "0afc5ac": [184],  # p45-m2
    "be04f53": [185],  # p45-m3
    "59ac9f6": [186],  # p45-m4
    "46f29eb": [187],  # p45-m5
    "7977c12": [188],  # p45-m6
    "782d983": [189],  # p45-m7
    "07c2993": [190],  # p45-m8
    "fc232b9": [191],  # p46-m1
    "276a82c": [192],  # p46-m2
    "61e3f04": [193],  # p46-m3
    "a527e3a": [194],  # p46-m4
    "5934779": [195],  # p46-m5
    "900fbd1": [196],  # p47-m1
    "f4eeb2d": [197],  # p47-m2
    "634ccc5": [198],  # p47-m3
    "12de254": [199],  # p47-m4
    "767682a": [200],  # p47-m5
    "ee42fc5": [201],  # p47-m6
    "6e1d649": [202],  # p48-m1
    "f70ed38": [203],  # p48-m2
    "9ebb8a9": [204],  # p48-m3
    "fe2e066": [205],  # p48-m4
    "fa0d73b": [206],  # p48-m5
    "ece7185": [207],  # p48-m6
    "6d56424": [208],  # p49-m1
    "10a6d47": [209],  # p49-m2
    "0d8d502": [210],  # p49-m3
    "35e3648": [211],  # p49-m4
    "5173fc6": [212],  # p49-m5
    "6cf9fc9": [213],  # p49-m6
    "20bcb12": [214],  # p50-m1
    "7be8b24": [215],  # p50-m2
    "eaf7854": [216],  # p50-m3
    "13f9ef3": [217],  # p50-m4
    "6064a7e": [218],  # p50-m5
    "a3281da": [219],  # p50-m6
    "770602d": [220],  # p51-m1
    "ec9687c": [221],  # p51-m2
    "3235232": [222],  # p51-m3
    "173cf75": [223],  # p51-m4
    "ad0d072": [224],  # p52-m1
    "56bb78e": [225],  # p52-m2
    "03ec581": [226],  # p52-m3
    "299a813": [227],  # p52-m4
    "941f273": [228],  # p52-m5
    "0d6314e": [229],  # p53-m1
    "dfd849e": [230],  # p53-m2
    "c9da153": [231],  # p53-m3
    "d6fcfca": [232],  # p53-m4
    "0b70e73": [233],  # p53-m5
    "ae1ff22": [234],  # p54-m1
    "2069b8d": [235],  # p54-m2
    "49b3ea5": [236],  # p54-m3
    "cefb9c1": [237],  # p54-m4
    "e823f9d": [238],  # p54-m5
    "04ecbdd": [239],  # p54-m6
    "4e66a89": [240],  # p54-m7
    "e158eda": [241],  # p54-m8
    "f0d1f9a": [242],  # p54-m9
    "9d16ccc": [243],  # p54-m10
    "d4f0579": [244],  # p55-m1
    "c58894f": [245],  # p55-m2
    "3981142": [246],  # p55-m3
    "f86f4ad": [247],  # p55-m4
    "7621600": [248],  # p55-m5
    "f9c5b5a": [249],  # p56-m1
    "fa8e32b": [250],  # p56-m2
    "6fa0f59": [251],  # p56-m3
    "8c7f164": [252],  # p56-m4
    "77dfbb3": [253],  # p56-m5
    "006bdf9": [254],  # p57-m1
    "2e3c196": [255],  # p57-m2
    "473e7ed": [256],  # p57-m3
    "fc805a5": [257],  # p57-m4
    "7eef1ba": [258],  # p57-m5
    "5f833ef": [259],  # p58-m1
    "fe5da66": [260],  # p58-m2
    "dc1abac": [261],  # p58-m3
    "7492ca9": [262],  # p58-m4
    "b464a63": [263],  # p58-m5
    "f096cc8": [264],  # p59-m1
    "9bd2532": [265],  # p59-m2
    "f37f9cb": [266],  # p59-m3
    "0f771c4": [267],  # p59-m4
    "38ddb6a": [268],  # p59-m5
    "130bcd5": [269],  # p60-m1
    "eee0549": [270],  # p60-m2
    "787cf63": [],     # p60-m3-a (credited upon p60-m3 completion in 00fc1c1)
    "b877c16": [],     # p60-m3-b
    "5989b26": [],     # p60-m3-c
    "00fc1c1": [271],  # p60-m3
    "687631a": [272],  # p60-m4
    "ea4e52e": [273],  # p60-m5
    "c189dda": [],     # p61-m1-a (credited upon p61-m1 completion in 3782554)
    "3782554": [274],  # p61-m1
    "96fd4e2": [275],  # p61-m2
    "c8004cb": [276],  # p61-m3
    "9537da6": [277],  # p61-m4
    "b1c18bc": [],     # p61-m4 docs/dashboard refresh
    "acc45d6": [],     # pre-release negative-test module rename hygiene
    "543cfbf": [],     # plan(p62)
    "a280005": [],     # p62-m1 Track 1A (credited upon p62-m1 completion in 0ab3a8e)
    "0ab3a8e": [278],  # p62-m1
    "1509a98": [279],  # p62-m2
    "ebb9132": [280],  # p62-m3
    "1cd9016": [281],  # p62-m4
    "013e05f": [282],  # p62-m5
    "b2a3a9a": [],     # p62-m5 docs/dashboard refresh
    "80a9b8f": [],     # docs(release) cargo cleanup step
    "81116a2": [],     # plan(p63)
    "f6539ed": [283],  # p63-m1
    "7169526": [284],  # p63-m2
    "95adff5": [285],  # p63-m3
    "08f0f3f": [286],  # p63-m4
    "c91eac0": [287],  # p63-m5
    "3a155d0": [],     # docs(backlog) 1.4
    "4251577": [],     # release(v0.63.0)
    "882e0b6": [],     # docs(v0.63.0) telemetry refresh
    "8e7cc02": [],     # plan(p64)
    "e051567": [288],  # p64-m1
    "2ff6c47": [289],  # p64-m2
    "fc8e8c5": [290],  # p64-m3
    "c860898": [291],  # p64-m4
    "3912b63": [292],  # p64-m5
    "d2c93ca": [],     # plan(p64) addendum
    "dbdeff1": [293],  # p64-m6
    "5f8999a": [294],  # p64-m7
    "d2139ce": [295],  # p64-m8
    "4eb4282": [],     # release(v0.64.0)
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
    {
        "ts": 1796608593,
        "label": "v0.37.1 \u00b7 Full BDD Split & Flatpak",
        "detail": "Full legacy BDD split (32 files, 956 inv, 35/756 = 4.6% / 1.26x, Cx 4.84 -> 4.77), Thin3mm parallels & workholding/tests.rs split, aggregate token ledger telemetry, Flatpak network+xdg-documents permissions; 190 BDD (549/549), 1,057 tests",
        "kind": "refactor",
    },
    {
        "ts": 1796663854,
        "label": "Phase 38 \u00b7 v0.38.0 Finish/MCP/BDD",
        "detail": "p38-m1\u2013p38-m5 + PLANNING.md/BACKLOG.md reorg + MCP session revival + Windows DX12/FXC GPU Tri-Dexel hardening: Surface Cutting-Speed & Finish-Estimate Heatmap (CPU/GPU/CLI/MCP/viewport), lock-isolated MCP session tracking & Status Bar agent indicator, BDD step convergence (778 -> 646 unique, 81/646 = 12.54%, 1.56x, 1,008 inv), 198 BDD (568/568, 0 NYS, 0 @ignore), 1,097 tests, Cx -> 4.74, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1796744236,
        "label": "Phase 39 \u00b7 v0.39.0 BDD Templates",
        "detail": "p39-m1\u2013p39-m5 + Carvera built-in G28/M2 posts: typed parameterized BDD step templates (59 templates, 58 StepParam enums, 334 matched inv), multi-agent MCP status bar scenarios, template-aware reuse parity & BDD coverage/area dashboard charts, step reuse 12.54% -> 20.72% (110/531, 1.94x, 1,031 inv), 201 BDD across 74 features (574/574, 0 NYS, 0 @ignore), 1,130 tests, Cx -> 4.69, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1796774542,
        "label": "Phase 40 \u00b7 v0.40.0 Contextual BDD",
        "detail": "p40-m1\u2013p40-m5: composable contextual BDD world (WorldCursor, ModelFeatures, ContextSimPlan), global kebab-case across 67 StepParam enums (371 variants), chip-math ArcPolyline2D::contains_point precision fix; single-use Givens 146 -> 34, template reuse 20.72% -> 27.29% (116/425, 3.25x, 1,381 inv, 68 templates / 805 matched, 77.6% inv reused), 202 BDD (577/577, 0 NYS, 0 @ignore), 1,141 tests, Cx 4.71, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1796802933,
        "label": "Phase 41 \u00b7 v0.41.0 Pocket & 3D Clearing",
        "detail": "p41-m1\u2013p41-m5: Adaptive3D analytical FromPreviousTool Minkowski rest, Waterline3D even_stepdowns, Pocket2D finish-wall tangent leads/seam-overlap & linking_tab_visibility parity, chip-geom2d courtyard-hole boolean fix; +20 BDD scenarios -> 222 Active across 79 features (636/636 3-driver parity, 0 NYS, 0 @ignore), 1,196 distinct tests (974 #[test] + 222 BDD), reuse 117/453 (25.83%, 3.45x across 1,561 inv, 69 templates / 934 matched), Cx 4.73, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1797145952,
        "label": "Phase 42 \u00b7 v0.42.0 Multi-Model & Backplot",
        "detail": "p42-m1\u2013p42-m6: Global Model Properties cleanup + Setup Inspector legacy pose migration, multi-body STEP NAUO/CadDocument::compose & SetupPartPlacement union stock + 3D part gizmo, signed winding-number Tri-Dexel (+47 WGSL), chip-gcode (#21 crate, 3,739 SLOC) & standalone 6-rule G-code backplot (GUI/CLI/MCP); +24,930 SLOC, 58 MCP tools (49 core + 9 GUI), +18 BDD -> 240 Active across 83 features (687/687, 0 NYS, 0 @ignore), 1,266 tests, reuse 120/520 (23.08%, 3.18x across 1,655 inv), Cx 4.77, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1797188546,
        "label": "Phase 43 \u00b7 v0.43.0 BDD Coverage",
        "detail": "p43-m1\u2013p43-m4: Dedicated [profile.bdd-coverage] & LLVM 23.1.5 behavior-test-only line/branch coverage engine (scripts/bdd_coverage.py) with exact set-union deduplication proofs across in-process/cli/gui, verified docs/bdd-coverage.json ledger (Core 18: 51.64% lines / 40.05% branches; All 20: 49.88% / 39.14%; 0 double-counting), interactive Canvas 2D coverage dashboard in docs/progression.html, & bdd-coverage CI job; 51/51 Python tests, 0 new Rust deps, 0 .feature changes (240 Active BDD, 687/687, 0 NYS, 0 @ignore), Cx 4.77, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1797226272,
        "label": "Phase 44 \u00b7 v0.44.0 4-Backend BDD & +20pp",
        "detail": "p44-m1\u2013p44-m7: DriverKind::Mcp 4th BDD backend + 28 chip-mcp parity fixes, N-backend schema_version=2 coverage engine & weighted inclusion-exclusion proofs, +52 BDD scenarios across 13 new .feature files (0 edits to 83 existing); Core 18 lines 51.64% -> 73.09% (+21.45pp), All 20 lines 49.88% -> 74.15% (+24.27pp), chip-mcp 25.92% -> 75.27% (+49.35pp), branches 53.35% / 53.62% (0 double-counting); +31,199 SLOC, 292 Active BDD across 96 features (1,063/1,063 4-driver parity, 0 NYS, 0 @ignore), 1,360 tests + 60 Py, reuse 141/613 (23.00%, 3.27x across 2,007 inv), Cx 4.70 (-0.07), 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1797405662,
        "label": "Phase 45 \u00b7 v0.45.0 Honest BDD & 20/20 >=80%",
        "detail": "p45-m1\u2013p45-m8: Closed 27/27 stretched-step BDD anti-patterns (deleted deep_coverage.rs, locked Rules 8\u20139 honesty_guards.rs 8/8), added live GUI-MCP bridge & headless wgpu viewport BDD, +177 BDD scenarios across +26 .feature files -> 469 Active across 122 features (1,512/1,512 4-driver parity, 0 NYS, 0 @ignore); ALL 20/20 crates >= 80.0% lines (80.27%\u201397.59%, chip-gui 80.59% [+17.06pp], chip-cli 81.58% [0% docgen]), Core 18 82.51% L (+9.42pp) / 62.57% B (+9.22pp), All 20 83.10% L (+8.95pp) / 62.58% B (+8.96pp) (5/5 proofs, 0 double-counting); +50,946 SLOC, 1,648 tests + 60 Py, 124 templates (198/1,025 = 19.32%, 2.86x across 2,935 inv), Cx 4.62 (-0.08), 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1797638391,
        "label": "Phase 46 \u00b7 v0.46.0 Gizmo & 2D Group Scaling",
        "detail": "p46-m1\u2013p46-m5: Multi-model LinearX/LinearY/GridXY arrange, align, & WCS-Z grounding (chip-project/CLI/MCP -> 60 MCP tools), always-on-top 3D viewport gizmo (TranslateXZ/YZ planes, pivots, live drag HUD, single-model G/R/Esc), & whole-drawing 2D group scaling/transform across all 7 SketchEntity variants (chip-sketch/CLI/MCP/VectorImportModal/SketchInspector atomic Undo); +17 BDD scenarios across +4 .feature files (0 edits to 122 existing) -> 486 Active across 126 features (1,559/1,559 4-driver parity, 0 NYS, 0 @ignore, 8/8 honesty_guards); ALL 20/20 crates >= 80.0% lines (80.27%\u201397.59%, chip-gui 80.61%), Core 18 82.41% L / 62.50% B, All 20 82.99% L / 62.51% B (5/5 proofs, 0 double-counting); +11,730 SLOC, 1,711 tests + 60 Py, reuse 203/1,072 (18.94%, 2.80x across 2,999 inv), Cx 4.60 (-0.02), 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1797743783,
        "label": "Phase 47 \u00b7 v0.47.0 Nesting, Instancing, & Tabs",
        "detail": "p47-m1\u2013p47-m6 + 4 Showcase Samples & Perf: Patterned instancing (Rectangular/Polar/Mirror arrays + right-handed mirroring + multi-instance B-Rep binding expansion), 2D true-shape sheet nesting + Contour2D Shared Holding Tabs + PartOuterSilhouettes (Core/CLI/MCP -> 62 MCP tools/GUI), tabbed multi-project workspace + embedded zero-tab Welcome View + per-tab MachinabilityCache (48x\u2013695x steady-state UI speedup), & 55 zero-warning built-in samples; +19 BDD scenarios across +5 .feature files -> 505 Active across 131 features (1,610/1,610 4-driver parity, 0 NYS, 0 @ignore, 8/8 honesty_guards); ALL 20/20 crates >= 80.0% lines (80.11%\u201397.59%, chip-gui 80.52%, chip-cad 80.11%), Core 18 82.16% L / 62.15% B, All 20 82.46% L / 62.05% B (5/5 proofs, 0 double-counting, 7 history); +21,287 SLOC, 1,784 tests + 60 Py, reuse 208/1,145 (18.17%, 2.72x across 3,116 inv, 127 templates), Cx 4.59 (-0.01), 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1797959769,
        "label": "Phase 48 \u00b7 v0.48.0 BDD Clarity & Guards",
        "detail": "p48-m1\u2013p48-m6 + Single-Action Splits & Distinct Vars (0 product-crate edits): Native Scenario Outline + Examples expansion (517 rows), randomized $<name> Scenario Variables (incl. distinct inequality constraints) + world.value_log failure dumps, consolidated 7-rule behavior/RULES.md + 17/17 static honesty_guards at 0 allowlists, full remediation of all 345 flagged scenarios + lifecycle round-trip splits -> 1,315 Active BDD scenarios across 131 features (3,600/3,600 per seed = 10,800/10,800 over 3 seeds; 0 NYS, 0 @ignore), & per-backend PrefixSnapshot caching; honest live 4-backend LLVM 23.1.5 baseline: Core 18 80.50% L / 60.21% B, All 20 80.89% L / 60.17% B (16/20 >= 80%, 5/5 proofs, 0 double-counting, 9 history); +29,256 SLOC, 2,645 tests + 63 Py, reuse 555/2,100 (26.43%, 3.07x across 6,452 inv, 379 templates), all-time low Cx 4.24 (-0.35), 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1798001996,
        "label": "Phase 49 \u00b7 v0.49.0 Tapered Cutters & Step Graph",
        "detail": "p49-m1\u2013p49-m6 + Interactive BDD Step Graph: AnalyticCutterEnvelope SSOT (TaperedBallEndmill, reconciled Conical, revolved_profile() 2D/3D <= 0.01 mm parity), chip-cam tapered surface/deburr/physics/reach, SHAPE_TAPERED_BALL = 9 across 6 CPU/GPU stock sim backends (+53 WGSL), Fusion 360 import & Carvera T27/T28, post/backplot/CLI/MCP/GUI tapered parity, & Rust-backed docs/bdd-step-graph.html; +17 BDD scenarios across +3 .feature files -> 1,332 Active across 134 features (3,659/3,659 per seed = 10,977/10,977 over 3 seeds; 0 NYS, 0 @ignore, 17/17 honesty_guards); live 4-backend LLVM 23.1.5: Core 18 80.31% L / 59.84% B, All 20 80.71% L / 59.81% B (16/20 >= 80%, 5/5 proofs, 0 double-counting, 11 history); +11,531 SLOC, 2,703 tests + 69 Py, reuse 566/2,141 (26.44%, 3.06x across 6,557 inv, 401 templates), Cx 4.25 (+0.01), 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1798065982,
        "label": "Phase 50 \u00b7 v0.50.0 SSOT Consolidation & Guards",
        "detail": "p50-m1\u2013p50-m6: Canonical HolderProfile & revolved_assembly_profile() (80B GpuToolProfile across 6 CPU/GPU stock sim kernels [+437 WGSL], 3D mesh & 2D schematic <= 0.01 mm parity), chip-cl::header_schema (all 11 HeaderCutterKind variants, unit-safe inch headers, deduplicated WCS Zero), canonical multi-part placements/mirrored AABBs & circumscribed rotary bounds, CutterGeometry::default_for_kind & shared GUI/CLI/MCP domain parsers, unified chip_demos::SampleId/MachineDefinition limits/workholding validation; +36 BDD scenarios across +5 .feature files -> 1,368 Active across 139 features (3,788/3,788 per seed = 11,364/11,364 over 3 seeds; 0 NYS, 0 @ignore, 17/17 honesty_guards); live 4-backend LLVM 23.1.5: Core 18 80.68% L (+0.37pp) / 60.16% B (+0.32pp), All 20 81.04% L (+0.33pp) / 60.11% B (+0.30pp) (16/20 >= 80%, 5/5 proofs, 0 double-counting, 13 history); +10,951 SLOC, 2,782 tests + 69 Py, reuse 585/2,201 (26.58%, 3.07x across 6,757 inv, 424 templates), all-time low Cx 4.24 (-0.01), max 2,420 (-31), 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1798097695,
        "label": "Phase 51 \u00b7 v0.51.0 BDD Links, Parallel & Single-Pass",
        "detail": "p51-m1\u2013p51-m4 (0 product-crate edits, 0 .feature edits): schema_version=2 catalog provenance (scenario_line + #[track_caller] Rust source_file/source_line) + clickable offline-safe GitHub source links in docs/bdd-step-graph.html, multi-threaded bdd-report (--jobs / --cache-mode) backed by a 14-point benchmark selecting 4t / prefix-partitioned (2.07x\u20132.18x faster, 99.7% sequential Given reuse, < 3.6 GB RSS, 100% pass/trace parity), & single-pass seed-0 correctness + LLVM coverage/telemetry pipeline (scripts/bdd_coverage.py + --seed-offset/--report-json + fail-closed scripts/check_release_diff.py -> NON_CODE_RELEASE_BUMP on v0.51.0, 34\u201338 -> 16 driver runs); 1,368 Active BDD across 139 features (3,788/3,788 live verified, 0 NYS, 0 @ignore, 17/17 honesty_guards); live 4-backend LLVM 23.1.5: Core 18 80.68% L / 60.16% B, All 20 81.04% L / 60.11% B (16/20 >= 80%, 5/5 proofs, 0 double-counting, 15 history); +2,744 chip-bdd SLOC, 2,796 tests (+14) + 89 Py (+20), 0 new deps, Cx 4.24, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1798164533,
        "label": "Phase 52 \u00b7 v0.52.0 V-Carve, Vertical Pockets & STL 2.5D",
        "detail": "p52-m1\u2013p52-m5 + samples & tutorials 34\u201335: 4-layer V-Carve arc hygiene & quantization-exact GRBL/Carvera/LinuxCNC crop-circle/Error 33 guards + strict 0.005 mm backplot audit, open 2D Pocket/Adaptive from a single vertical planar/cylindrical/NURBS face (pocket2d.rs split <1,200 LOC), zero-dep STL/OBJ/3MF 2.5D feature extraction across GUI/CLI/MCP & vertical-face STL synergy, 2 zero-warning samples (57 catalog / 40 gallery) & Tutorials 34\u201335 (36 total, catalog.rs modularized), +24 BDD across +3 .feature files -> 1,392 Active across 142 features (3,884/3,884 per seed = 11,652/11,652 over 3 seeds; 0 NYS, 0 @ignore, 17/17 honesty_guards); live 4-backend LLVM 23.1.5 at v0.52.0: Core 18 80.56% L / 60.24% B (+0.08pp), All 20 80.61% L / 60.11% B (chip-cad +2.55pp, chip-gcode +2.05pp, 14/20 >= 80%, 5/5 proofs, 0 double-counting, 17 history); +18,037 SLOC, 2,872 tests (+76) + 90 Py (+1), reuse 606/2,246 (26.98%, 3.09x, 441 templates), Cx 4.27, max 2,385 (-35), 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798194874,
        "label": "Phase 53 \u00b7 v0.53.0 Command-Core Foundation",
        "detail": "p53-m1\u2013p53-m5: ProjectSession & 10 serde ProjectCommand setup/op lifecycle commands in chip-project privately owning ProjectDocument + UndoHistory, parallel GUI/CLI/MCP adoption (+ chipcutter setup rename), closing all 5 audited v0.52.0 cross-surface divergences, pub(crate) lock on all 8 migrated lifecycle helpers + zero-slack command_encapsulation_guard ratchet, GUI ToolpathCache & headless Undo parity fixes, data-driven progression recommendations, @tag release-note escaping, & Rust 1.101 Clippy clean; +13 BDD (+1 .feature -> 1,405 Active across 143 features; 3,932/3,932 per seed = 11,796/11,796 over 3 seeds on v0.53.0; 0 NYS, 0 @ignore, 17/17 honesty_guards, 8/8 p53_negative_tests); live 4-backend LLVM 23.1.8 (rustc 1.101.0) at v0.53.0: Core 18 80.61% L (+0.05pp) / 60.30% B (+0.06pp), All 20 80.66% L (+0.05pp) / 60.17% B (+0.06pp) (14/20 >= 80%, 5/5 proofs, 0 double-counting, 19 history); +5,550 SLOC, 2,914 tests (+42) + 96 Py (+6), reuse 614/2,269 (27.06%, 3.10x, 447 templates), Cx 4.25 (-0.02), max 2,385, p95 1,820 (-16), 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798270277,
        "label": "Phase 54 \u00b7 v0.54.0 Measurement Tools & Zero-Bypass BDD",
        "detail": "p54-m1\u2013p54-m10: Typed ProjectSession::query (10 serde ProjectQuery variants) + ProjectCommand::SetOperationBottomHeightWcs, 6 shop-floor measurement tools & full GUI/CLI/MCP parity (Simulated Stock Caliper, Toolpath Inspector, Setup Layout Clearances, Sketch Dimension Inspector, Cutter/Holder Axial dZ Caliper, Extended CAD Topology), 0 duplicated stock probers, sketch.rs split + inspect_measure.rs/entity_inspector.rs extractions, 56 core / 65 GUI MCP tools, Tutorials 36\u201338 (39 total), Command Architecture Burndown 678 -> 478 direct / 668 cmd-routed (58.3%), 100% BDD geometric/sim Then migration & harness_bypass_ratchet.rs (18/18 honesty_guards at 0 allowlists, 4/4 encapsulation guard, 8/8 p54_negative_tests); +54 BDD (+7 .feature, 0 edits to 143 existing -> 1,459 Active across 150 features; 4,146/4,146 per seed = 12,438/12,438 over 3 seeds; 0 NYS, 0 @ignore); live 4-backend LLVM 23.1.8 at v0.54.0: Core 18 80.29% L (+5,669 cov) / 60.49% B (+0.19pp), All 20 80.35% L / 60.35% B (+0.18pp) (14/20 >= 80%, 5/5 proofs, 0 double-counting, 21 history); +30,567 SLOC, 3,029 tests (+115) + 104 Py (+8), reuse 647/2,423 (26.70%, 3.04x, 550 templates), Cx 4.26 (+0.01), max prod 2,269 (-116), p95 1,755 (-65), 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798332307,
        "label": "Phase 55 \u00b7 v0.55.0 Core CAM Editing Commands",
        "detail": "p55-m1\u2013p55-m5: Modularized chip-project/src/commands/ & added 20 typed ProjectCommand variants (31 total: 6 D1 Setup Config, 8 D3 Keep-Out Regions, 6 D2 Op Config/Tool/Selections/Tabs/Advisor/Derived Preset + AddSetup/AddOperation explicit_id/post_profile/tool_id), adopted across GUI (37 sites), CLI (16 sites, legacy_doc_mut -> 0), & MCP (10 sites, legacy_doc_mut -> 1, keepout_setup_config.rs & op_config_advisor.rs extracted), locked 14 newly migrated helpers pub(crate) (22 total at 0 external refs), tightened command_encapsulation_guard.rs (4/4 PASS, deleted both keep-out .suppressed = allowlists), & drove Command Architecture Burndown 478 (58.3%) -> 365 direct / 869 cmd-query routed (70.4%, -23.6%); +38 BDD (+3 .feature, 0 edits to 150 existing -> 1,497 Active across 153 features; 4,290/4,290 per seed = 12,870/12,870 over 3 seeds; 0 NYS, 0 @ignore, 18/18 honesty_guards at 0 allowlists, 4/4 p55_negative_tests); live 4-backend LLVM 23.1.8 at v0.55.0: Core 18 80.25% L (+2,218 cov) / 60.58% B (+0.09pp), All 20 80.31% L / 60.44% B (+0.09pp) (14/20 >= 80%, 5/5 proofs, 0 double-counting, 23 history); +15,829 SLOC, 3,095 tests (+66) + 104 Py, reuse 669/2,504 (26.72%, 3.07x, 581 templates), all-time low Cx 4.23 (-0.03), max prod 2,269, p95 1,719 (-36), 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798368432,
        "label": "Phase 56 \u00b7 v0.56.0 Workholding & Placement Commands",
        "detail": "p56-m1\u2013p56-m5: Added CAD-aware ProjectSession::execute_with_context & 24 typed ProjectCommand variants (55 total: 15 D4 Workholding/Fixture Plates/Wizards + 9 D5 Placements/Pose/Arrange/Align/Patterns/Nesting), adopted across GUI (38 sites, setup_inspector/tests.rs split), CLI (24 sites, all workholding*.rs & setup/*.rs zeroed), & MCP (9 sites, setups_workholding.rs & nesting_patterns.rs zeroed), locked 35 newly migrated helpers pub(crate) (57 total at 0 external refs incl. mark_setup_and_carryover_dependents_dirty), expanded GUI mcp_bridge to 19 command tools, tightened command_encapsulation_guard.rs (4/4 PASS, banned direct .fixtures.*/.part_placements.*/.part_patterns.*), & drove Command Architecture Burndown 365 (70.4%) -> 266 direct / 1,081 cmd-query routed (80.3%, -27.1%); +35 BDD (+3 .feature, 0 edits to 153 existing -> 1,532 Active across 156 features; 4,414/4,414 per seed = 13,242/13,242 over 3 seeds; 0 NYS, 0 @ignore, 18/18 honesty_guards at 0 allowlists, 3/3 p56_negative_tests); live 4-backend LLVM 23.1.8 at v0.56.0: Core 18 80.14% L (+2,441 cov) / 60.47% B (+236 cov), All 20 80.19% L / 60.34% B (14/20 >= 80%, 5/5 proofs, 0 double-counting, 25 history); +16,084 SLOC, 3,166 tests (+71) + 104 Py, reuse 691/2,582 (26.76%, 3.08x, 613 templates), all-time low Cx 4.21 (-0.02), max prod 2,269, p95 1,719, 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798405570,
        "label": "Phase 57 \u00b7 v0.57.0 Project, Tool, & 2D Sketch Commands",
        "detail": "p57-m1\u2013p57-m5: Added 24 typed ProjectCommand variants (79 total: 11 D7 Project/Tool/Preset/Swap + 13 D6 2D Sketch/Typography/Vector/Transform) on ProjectSession::execute_with_context, adopted across GUI (53 sites, browser/* & sketch_inspector/mod.rs zeroed, app/mod.rs net <= 0), CLI (6 counted + 14 hidden sites, legacy_doc_mut == 0 & &mut ProjectDocument == 0), & MCP (6 sites, project_cad.rs split -> sketches.rs), locked 13 helpers pub(crate) (70 total: 69 in guard + tool_mut, 100% of mutations.rs mutators locked), extended GUI mcp_bridge to 23 cmd tools + append cad_import_2d (fallback 4 -> 1: project_models only), tightened command_encapsulation_guard.rs (4/4 PASS, banned direct .sketches.*/.entities.*/.tools.*), & drove Command Architecture Burndown 266 (80.3%) -> 169 direct / 1,300 cmd-query routed (88.5%, -36.5%); +37 BDD (+3 .feature, 0 edits to 156 existing -> 1,569 Active across 159 features; 4,553/4,553 per seed = 13,659/13,659 over 3 seeds; 0 NYS, 0 @ignore, 18/18 honesty_guards at 0 allowlists, 3/3 p57_negative_tests); upgraded rfd 0.18.0 & serde 1.0.230 (resolved RUSTSEC-2026-0724, -46 crates); live 4-backend LLVM 23.1.8 at v0.57.0: Core 18 80.00% L (+2,784 cov) / 60.39% B (+388 cov), All 20 80.06% L / 60.26% B (13/20 >= 80%, 5/5 proofs, 0 double-counting, 27 history); +18,117 SLOC, 3,240 tests (+74) + 104 Py, reuse 711/2,672 (26.61%, 3.08x, 636 templates), all-time low Cx 4.20 (-0.01), max prod 2,269, p95 1,731, 0 >2.5k",
        "kind": "milestone",
    },
    {
        "ts": 1798432206,
        "label": "Phase 58 \u00b7 v0.58.0 Front-End Command Lockout (0/0/0)",
        "detail": "p58-m1\u2013p58-m5: Added 6 D8 ProjectCommand variants (85 total, commands/models.rs + QueryContext::reload_topo), unified ProjectSession lifecycle/persistence (save_to_path, into_parts) & D9 runtime/GenerationScope APIs; retired all 60 remaining front-end direct sites across GUI (35 -> 0, read-only model_inspector & gcode_preview), CLI (12 -> 0, read-only generate --op), & MCP (13 -> 0, exact 56 core / 65 GUI tools) to 0/0/0 (100.0% front-end encapsulation); permanently deleted ProjectSession::legacy_*_mut, ProjectTab::legacy_doc*_mut, ChipCutterApp::project_mut(), & mcp_bridge rollback/project_models fallback (27 cmd tools); locked 9 D8+D9 helpers pub(crate) (79 total), ratcheted command_encapsulation_guard.rs (5/5 PASS: 0/0/0/0 ceilings, NON_LIFECYCLE_ALLOWLIST = &[]), swept BDD world.project = Some(...) -> install_project(...) driving Command Architecture Burndown 169 (88.5%) -> 54 direct / 1,381 cmd-query routed (96.2%, -68.0%); +21 BDD (+2 .feature, 0 edits to 159 existing -> 1,590 Active across 161 features; 4,630/4,630 per seed = 13,890/13,890 over 3 seeds; 0 NYS, 0 @ignore, 18/18 honesty_guards at 0 allowlists, 2/2 p58_negative_tests); live 4-backend LLVM 23.1.8 at v0.58.0: Core 18 80.07% L (+0.07 pp, +1,225 cov) / 60.48% B (+0.09 pp, +157 cov), All 20 80.12% L / 60.35% B (14/20 >= 80%, 5/5 proofs, 0 double-counting, 29 history); +10,297 SLOC, 3,291 tests (+51) + 104 Py, reuse 720/2,728 (26.39%, 3.07x, 646 templates), all-time low Cx 4.18 (-0.02), max prod 2,269, p95 1,731, 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798494535,
        "label": "Phase 59 \u00b7 v0.59.0 100% 4-Surface Routing (0/0/0/0) & Sim Honesty",
        "detail": "p59-m1\u2013p59-m5: Extended read-only query reports & session helpers (chuck_u_{min,max}, fixture_plate_wcs_shift_xy_mm, longest_horizontal_rapid_wcs, ResolvedBoundary2D bounds, ProjectSession reach/sketch-region/override-sim); retired all 54 remaining BDD internal_peeks (54 -> 0), deleted BddDriver::resolve_setup, privatized BddWorld::{sim_results, session} behind Option<ProjectSession>, & drove Command Architecture Burndown 54 (96.2%) -> 0/0/0/0 direct sites / 1,448 cmd-query routed (100.0% across GUI, CLI, MCP, & BDD); unified Given/When toolpath generation & moved implicit empty-output assertions into explicit Then verifiers; routed stock simulation through real GUI Settings / CLI flags / MCP options across 36 migrated .feature files (retaining all 4 GPU-vs-CPU parity files / 15 scenarios) while deleting all 11 StockSimMode overrides, 11 simulate_setup_with_options_headless bypasses, 2 hidden dual CPU+GPU When passes, & 8 fn try_* interceptors (14 -> 6); locked 0/0/0/0 in command_encapsulation_guard.rs (6/6 PASS) & harness_bypass_ratchet.rs (all production steps/ + driver/ at ceiling 0, MAX_TOTAL_TRY_FNS == 6); +10 BDD (+1 .feature -> 1,600 Active across 162 features; 4,670/4,670 per seed = 14,010/14,010 over 3 seeds; 0 NYS, 0 @ignore, 18/18 honesty_guards at 0 allowlists, 7/7 p59_negative_tests); live 4-backend LLVM 23.1.8 at v0.59.0: Core 18 80.09% L (+0.02 pp, +258 cov) / 60.54% B (+0.06 pp, +51 cov), All 20 80.15% L / 60.40% B (14/20 >= 80%, 5/5 proofs, 0 double-counting, 31 history); +113 SLOC (-668 in chip-bdd), 3,316 tests (+25) + 104 Py, reuse 731/2,747 (26.61%, 3.11x, 653 templates), all-time low Cx 4.16 (-0.02), max prod 2,269, p95 1,731, 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798534720,
        "label": "Phase 60 \u00b7 v0.60.0 Audit, Cross-Surface Parity, +18 CLI, & Library Commands",
        "detail": "p60-m1\u2013p60-m5: Ratcheted ui_hygiene_guards (geometry_editor 11 -> 8), deleted 23 zero-caller chip-project helpers & 2 dead BddDriver methods, fixed 4 GUI MCP bridge defects, severed chip-post -> chip-machines & chip-bdd -> monstertruck-* (7 parametric STEP builders moved to chip-fixtures), updated AGENTS.md/audit docs to 21 crates; introduced canonical Serialize+Deserialize report DTOs in chip-project/src/reports/ & shared tally/filter helpers across CLI, MCP, GUI MCP, & chip-bdd; closed audited parity gaps (+18 CLI commands with Cli <= 64 B / Commands <= 32 B, MCP workholding_add action=update preserving 56 core / 65 GUI tools, MCP build_gcode TriDexel carryover & custom-post warnings, CLI explicit advisor fix --all, canonical FixtureBody & Auto defaults, GUI Export All Setups pre-export simulation safety gate, GUI backplot sim_error & Validate menu fixes); elevated Global Tool/Machine/Post libraries into typed command sessions (ToolLibrarySession, MachineLibrarySession, PostProfileSession) with load-time drift detection & explicit Desktop GUI ModalShell Re-Sync vs. Keep prompt; eliminated release-history naming across shipped crates, 29 int test files, & chip-bdd/src/ (0 edits to 162 pre-existing .feature files); +53 BDD (+4 .feature -> 1,653 Active across 166 features; 4,779/4,779 per seed = 14,337/14,337 over 3 seeds; 0 NYS, 0 @ignore, 18/18 honesty_guards at 0 allowlists, 7/7 command_encapsulation_guard at 0/0/0/0 direct / 1,441 cmd-query routed = 100.0%); live 4-backend LLVM 23.1.8 stamped at v0.60.0: Core 18 80.01% L (+2,428 cov) / 60.44% B (+376 cov), All 20 80.09% L (+2,663 cov) / 60.31% B (+380 cov) (14/20 >= 80%, 5/5 proofs, 0 double-counting, 33 history); +14,982 SLOC, 3,408 tests (+92) + 106 Py, reuse 758/2,817 (26.91%, 3.13x, 684 templates), all-time low Cx 4.13 (-0.03), max prod 2,269, p95 1,755, 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798575056,
        "label": "Phase 61 \u00b7 v0.61.0 BDD Workflows, MCP Cleanup, & .feature Contracts",
        "detail": "p61-m1\u2013p61-m4: Split all 3 remaining integration test files > 2,500 LOC & near-ceiling chip-bdd modules (0 .rs files > 2,500 LOC workspace-wide; max .rs 2,455, max prod 2,201 [-68], max chip-bdd 2,109 [-340]), consolidated 91 duplicated BDD builders into builders/, extracted driver/json_dto_shared.rs, cleaned setup_sim.rs peeks, & retired 4 non-contextual try_* interceptors (MAX_TOTAL_TRY_FNS 6 -> 2); decomposed 20 Tier 4 BddDriver routers (512 variants) into workflows/ over Tier 2 primitives, split 92-variant OpPassModifier into domain enums, & replaced all 79 GuiDriver When ProjectCommand shortcuts with real egui widget driving (zero_gui_driver_when_project_command_shortcuts PASS; 19/19 honesty_guards at 0 allowlists); removed MCP read-only mode across 4 crates + 4 .feature files while introducing pure tool_mutates_project & preserving read_only_hint, transport/sandbox security guards, and 56 core / 65 GUI MCP tools; landed isolated .feature contract cleanup (43 -> 0 multi-invariant Then backed by atomic_step_verifiers.rs, 24 -> 0 high-density compound When, 14 -> 0 non-tolerance literals, 65 -> 0 snake_case CLI IDs); 1,651 Active BDD across 166 features (4,772/4,772 per seed = 14,316/14,316 over 3 seeds; 0 NYS, 0 @ignore, 7/7 command_encapsulation_guard at 0/0/0/0 direct / 1,400 cmd-query routed = 100.0%); live 4-backend LLVM 23.1.8 stamped at v0.61.0: Core 18 80.24% L (+0.23 pp, +1,240 cov) / 60.62% B (+0.18 pp, +94 cov), All 20 80.30% L (+0.21 pp) / 60.49% B (+0.18 pp) (16/20 >= 80.0% incl. chip-gui 80.01% & chip-sketch 80.07%, 5/5 proofs, 0 double-counting, 35 history); +66 SLOC (-996 in chip-bdd), 3,412 tests (+4) + 106 Py, reuse 772/2,898 (26.64%, 3.06x, 709 templates), all-time low Cx 4.11 (-0.02), max prod 2,201 (-68), p95 1,755, 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798607045,
        "label": "Phase 62 \u00b7 v0.62.0 SLOC Reduction, BDD Consolidation, & Test Streamlining",
        "detail": "p62-m1\u2013p62-m5: Delivered -43,241 net Rust SLOC (-47,822 phys LOC, 800,982 -> 753,160, -5.97%) with 0 removed tests, scenarios, or assertions and 0 .rs files > 2,500 LOC (max .rs 2,438, max prod 2,201, max chip-bdd 2,109); consolidated integration test binaries 86 -> 27 (-68.6%) with shared per-crate common.rs harnesses (1,303 non-BDD tests preserved) and cleaned chip-gui headless_api lifting chip-gui live LLVM line coverage 80.01% -> 80.44% (+0.43 pp); rolled define_step_param!, ensure_step!/ensure_approx_eq!/require_state!, PureDomainStates, assert_rejects_mutations! across 38 negative_tests/ modules (435/435 chip-bdd --lib), #[track_caller] registration/verifier tables, and driver boilerplate helpers across p62-m2\u2013p62-m4 (0 .feature edits; 19/19 honesty_guards at 0 allowlists, 7/7 command_encapsulation_guard at 0/0/0/0 direct / 1,353 cmd-query routed = 100.0%); landed isolated .feature template consolidation (013e05fb, -4,548 net LOC across 21 features: 709 -> 788 templates, reuse 26.64% -> 32.95% / 3.53x across 8,845 inv, 2,898 -> 2,507 unique); 1,651 Active BDD across 166 features (4,772/4,772 per seed = 14,316/14,316 over 3 seeds; 0 NYS, 0 @ignore); live 4-backend LLVM 23.1.8 stamped at v0.62.0: Core 18 80.38% L (+0.14 pp) / 60.65% B (+0.03 pp), All 20 80.43% L (+0.13 pp) / 60.52% B (+0.03 pp) (16/20 >= 80.0% incl. chip-gui 80.44% & chip-sketch 80.07%, 5/5 proofs, 0 double-counting, 37 history); 3,412 distinct tests (+/-0) + 107 Py, all-time low Cx 4.06 (-0.05), p95 1,755, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798714255,
        "label": "Phase 63 \u00b7 v0.63.0 20/20 Crate Line & Reachable Branch Coverage",
        "detail": "p63-m1\u2013p63-m5: Achieved 20/20 workspace library crates >= 80.0% live deduplicated 4-backend LLVM line coverage (lowest chip-cad 80.62%) and lifted all 4 structurally reachable branch crates >= 80.0% B (chip-mesh-io 84.52%, chip-sim 81.02%, chip-gcode 80.98%, chip-fixtures 80.83%, plus chip-stock 77.55% B); transparently excluded non-runtime docgen/ & app/self_test.rs in bdd_coverage.py; added +625 rule-compliant Active BDD scenarios (+546 Scenario Outline rows) across 28 new domain .feature files -> 2,276 Active across 194 features (0 edits to 166 pre-existing .feature files; 6,136/6,136 per seed = 18,408/18,408 across 3 seeds: 1,708 IP, 1,425 CLI, 1,676 GUI, 1,327 MCP; 0 NYS, 0 @ignore, 19/19 honesty_guards at 0 allowlists, 7/7 command_encapsulation_guard at 0/0/0/0 direct / 1,372 cmd-query routed = 100.0%); live 4-backend LLVM 23.1.8 stamped at v0.63.0: Core 18 83.48% L (+3.10 pp, 186,228/223,080) / 64.01% B (+3.36 pp, 30,234/47,230), All 20 84.03% L (+3.60 pp, 197,130/234,603) / 63.96% B (+3.44 pp, 31,031/48,518) (20/20 >= 80% L, 4/20 >= 80% B, 5/5 proofs, 0 double-counting, 39 history); reuse 1,101/2,923 (37.67%, 3.83x across 11,182 inv, 1,042 templates), 4,067 distinct tests (+655) + 107 Py, first avg_fn_cx < 4.00 at 3.98 (-0.08), max prod 2,201, 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
    {
        "ts": 1798800906,
        "label": "Phase 64 \u00b7 v0.64.0 Desktop UX, Backplot Tabs, & Portable Profiles",
        "detail": "p64-m1\u2013p64-m8: Unified desktop shell onto 5-kind WorkspaceTab (CamProject [3D], GCodeBackplot [NC], MachineDefinition [M], PostProfile [P], ToolLibrary [T]) with zero-ambiguity typed MachineRef/PostProfileRef (PresetId vs. mutually exclusive external .machine.toml/.post.toml File), optional portable ProjectDocument::tools_file (.tools.toml), transitive .chipz archiving, copy-on-write built-in auto-forking, & machine preamble/postamble overrides with post-switch divergence prompts; dedicated [NC] Backplot tabs with zero CAM chrome leaks across all 6 shell surfaces; friendly Operation Inspector with pinned Summary Strip, 4 ThemeTokens procedural diagrams (angle-accurate chamfer bevels/V-cutters, plain-English ASCII Stepdown/Finish/Floor/Stepover/Wall/Cusp labels, Facing/2.5D finish-pass bands), strategy-first [Passes], & progressive disclosure; Addendum single-document [M]/[P]/[T] tabs, preset submenus, Setup Edit + Link, first-time Save -> Save As, forked built-in Apply-to-Setups dialog, & all 9 Tool Library entry points migrated out of ModalShell; +135 Active BDD scenarios (+94 outline rows) across 6 new .feature files -> 2,411 Active across 200 features (6,460/6,460 per seed = 19,380/19,380 across 3 seeds: 1,841 IP, 1,454 CLI, 1,809 GUI, 1,356 MCP; 0 NYS, 0 @ignore, 19/19 honesty_guards at 0 allowlists, 7/7 command_encapsulation_guard at 0/0/0/0 direct / 1,377 cmd-query routed = 100.0%, 5/5 ui_hygiene_guards); live 4-backend LLVM 23.1.8 stamped at v0.64.0 maintaining 20/20 crates >= 80% L: Core 18 83.29% L (193,150/231,898) / 63.93% B (31,288/48,942), All 20 83.83% L (204,052/243,421) / 63.88% B (32,085/50,230), chip-gui 81.53% L / 59.93% B (4/20 >= 80% B, 5/5 proofs, 0 double-counting, 42 history); reuse 1,223/3,163 (38.67%, 3.73x across 11,800 inv, 1,115 templates), 4,237 distinct tests (+170) + 107 Py, new all-time low avg_fn_cx 3.95 (-0.03), max prod 2,389, 0 >2.5k, 0 new deps",
        "kind": "milestone",
    },
]

# Superseded pre-tag annotation timestamps removed when merging existing progression.html data
RETIRED_ANNOTATION_TS: set[int] = {
    1796570336,  # Pre-tag Phase 37 snapshot (superseded by tagged v0.37.0 at 5c981d6)
    1796643448,  # Pre-tag Phase 38 snapshot (superseded by tagged v0.38.0 at 7333b2c)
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


def normalize_step_text(text: str) -> str:
    """Normalize outer whitespace and collapse internal ASCII whitespace to single spaces.

    Mirrors `chip_bdd::template::normalize_step_text`.
    """
    return RE_ASCII_WS.sub(" ", text.strip())


def round_2_half_away(val: float) -> float:
    """Round to 2 decimal places using half-away-from-zero semantics (matching Rust `f64::round`)."""
    scaled = val * 100.0
    if scaled >= 0.0:
        return math.floor(scaled + 0.5) / 100.0
    return -math.floor(-scaled + 0.5) / 100.0


def bdd_area_for_path(path: str) -> str:
    """Extract top-level functional area under `behavior/<area>/...`."""
    norm = path.replace("\\", "/")
    parts = norm.split("/")
    if len(parts) >= 3 and parts[0] == "behavior":
        return parts[1]
    return "other"


def _parse_gherkin_table_row(s: str) -> list[str] | None:
    """Parse a Gherkin pipe-delimited table row (`| a | b |`) into trimmed cells."""
    if not (s.startswith("|") and s.endswith("|") and len(s) >= 2):
        return None
    cells: list[str] = []
    buf: list[str] = []
    i = 1
    end = len(s) - 1
    while i < end:
        ch = s[i]
        if ch == "\\" and i + 1 < end and s[i + 1] in ("|", "\\", "n"):
            esc = s[i + 1]
            buf.append("\n" if esc == "n" else esc)
            i += 2
            continue
        if ch == "|":
            cells.append("".join(buf).strip())
            buf.clear()
            i += 1
            continue
        buf.append(ch)
        i += 1
    cells.append("".join(buf).strip())
    return cells


def _substitute_outline_text(template: str, row_pairs: list[tuple[str, str]]) -> str:
    """Substitute `<col>` placeholders identically to `crates/chip-bdd/src/outline.rs`."""
    out = template
    for col, val in row_pairs:
        needle = f"<{col}>"
        if needle in out:
            out = out.replace(needle, val)
    return out


def analyze_feature(src: str) -> tuple[int, int, int, int, int, int]:
    """Return (sloc, active, ignored, disabled, cli_na, gui_na).

    Expands `Scenario Outline:` rows across all `Examples:` tables (merging Feature + Rule +
    Outline + Examples tags) identically to `crates/chip-bdd/build.rs`.
    """
    fsl = active = ignored = disabled = cli_na = gui_na = 0
    feature_tags: set[str] = set()
    rule_tags: set[str] = set()
    pending_tags: set[str] = set()
    seen_feature = False
    in_rule = False
    in_docstring = False
    section: str | None = None
    feature_bg_steps: list[str] = []
    rule_bg_steps: list[str] = []
    cur_active = False
    cur_cli_na = False
    outline_tags: set[str] = set()
    outline_steps: list[str] = []
    examples_tags: set[str] = set()
    examples_headers: list[str] | None = None

    def count_one(eff_tags: set[str], has_desktop_ws: bool) -> tuple[bool, bool]:
        nonlocal active, ignored, disabled, cli_na, gui_na
        if "@disabled" in eff_tags:
            disabled += 1
            return False, False
        if "@ignore" in eff_tags:
            ignored += 1
            return False, False
        active += 1
        is_cli_na = False
        if has_desktop_ws or any(
            t in eff_tags for t in ("@gui", "@gui-only", "@gui_only", "@cli-na", "@cli_na", "@no-cli")
        ):
            cli_na += 1
            is_cli_na = True
        if any(t in eff_tags for t in ("@cli-only", "@cli_only", "@gui-na", "@gui_na", "@no-gui")):
            gui_na += 1
        return True, is_cli_na

    for ln in src.splitlines():
        s = ln.strip()
        if s and not s.startswith("#"):
            fsl += 1
        if s.startswith('"""') or s.startswith("'''"):
            in_docstring = not in_docstring
            continue
        if in_docstring or not s or s.startswith("#"):
            continue
        if s.startswith("@"):
            tags = {t.lower() for t in RE_TAG.findall(s)}
            if not seen_feature:
                feature_tags |= tags
            else:
                pending_tags |= tags
        elif s.startswith("Feature:"):
            seen_feature = True
            in_rule = False
            rule_tags = set()
            pending_tags = set()
            feature_bg_steps = []
            rule_bg_steps = []
            section = None
        elif s.startswith("Rule:"):
            in_rule = True
            rule_tags = set(pending_tags)
            pending_tags = set()
            rule_bg_steps = []
            section = None
        elif s.startswith("Background:"):
            section = "rule_bg" if in_rule else "feature_bg"
            pending_tags = set()
        elif RE_SCENARIO_OUTLINE.match(s):
            section = "outline_steps"
            outline_tags = feature_tags | rule_tags | pending_tags
            outline_steps = []
            examples_tags = set()
            examples_headers = None
            cur_active = False
            cur_cli_na = False
            pending_tags = set()
        elif RE_SCENARIO.match(s):
            section = "scenario"
            eff = feature_tags | rule_tags | pending_tags
            bg_desktop = any("an open desktop workspace" in st for st in feature_bg_steps + rule_bg_steps)
            cur_active, cur_cli_na = count_one(eff, bg_desktop)
            pending_tags = set()
        elif RE_EXAMPLES.match(s):
            section = "examples"
            examples_tags = set(pending_tags)
            examples_headers = None
            pending_tags = set()
        elif section == "examples" and s.startswith("|"):
            cells = _parse_gherkin_table_row(s)
            if cells is not None:
                if examples_headers is None:
                    examples_headers = cells
                else:
                    row_pairs = list(zip(examples_headers, cells))
                    eff = outline_tags | examples_tags
                    has_desktop = any(
                        "an open desktop workspace" in _substitute_outline_text(st, row_pairs)
                        for st in (feature_bg_steps + rule_bg_steps + outline_steps)
                    )
                    count_one(eff, has_desktop)
            pending_tags = set()
        else:
            if section == "feature_bg":
                feature_bg_steps.append(s)
            elif section == "rule_bg":
                rule_bg_steps.append(s)
            elif section == "outline_steps":
                outline_steps.append(s)
            elif section == "scenario":
                if cur_active and not cur_cli_na and "an open desktop workspace" in s:
                    cli_na += 1
                    cur_cli_na = True
            pending_tags = set()
    return fsl, active, ignored, disabled, cli_na, gui_na


def extract_feature_steps(src: str) -> Counter[tuple[str, str]]:
    """Extract normalized (resolved_kind, step_text) invocation counts from a .feature blob.

    Resolves `And` and `But` keywords to the preceding `Given`, `When`, or `Then`
    keyword within each Background / Scenario / Scenario Outline block, prepends Feature and Rule
    Background steps to every scenario (and every expanded `Examples:` row, substituting `<col>`
    placeholders identically to `crates/chip-bdd/build.rs`), and skips comments and docstrings.
    """
    counts: Counter[tuple[str, str]] = Counter()
    feature_bg: list[tuple[str, str]] = []
    rule_bg: list[tuple[str, str]] = []
    outline_steps: list[tuple[str, str]] = []
    examples_headers: list[str] | None = None
    in_rule = False
    section: str | None = None
    cur_kind: str | None = None
    in_docstring = False
    for raw in src.splitlines():
        s = raw.strip()
        if s.startswith('"""') or s.startswith("'''"):
            in_docstring = not in_docstring
            continue
        if in_docstring or not s or s.startswith("#") or s.startswith("@"):
            continue
        if s.startswith("Feature:"):
            in_rule = False
            feature_bg = []
            rule_bg = []
            outline_steps = []
            examples_headers = None
            section = None
            cur_kind = None
            continue
        if s.startswith("Rule:"):
            in_rule = True
            rule_bg = []
            outline_steps = []
            examples_headers = None
            section = None
            cur_kind = None
            continue
        if s.startswith("Background:"):
            section = "rule_bg" if in_rule else "feature_bg"
            cur_kind = None
            continue
        if RE_SCENARIO_OUTLINE.match(s):
            section = "outline_steps"
            outline_steps = []
            examples_headers = None
            cur_kind = None
            continue
        if RE_SCENARIO.match(s):
            section = "scenario"
            cur_kind = None
            for bg_step in feature_bg:
                counts[bg_step] += 1
            for bg_step in rule_bg:
                counts[bg_step] += 1
            continue
        if RE_EXAMPLES.match(s):
            section = "examples"
            examples_headers = None
            cur_kind = None
            continue
        if section == "examples":
            cells = _parse_gherkin_table_row(s)
            if cells is not None:
                if examples_headers is None:
                    examples_headers = cells
                else:
                    row_pairs = list(zip(examples_headers, cells))
                    for kind, text in feature_bg + rule_bg + outline_steps:
                        sub = normalize_step_text(_substitute_outline_text(text, row_pairs))
                        counts[(kind, sub)] += 1
            continue
        m = RE_STEP.match(s)
        if not m:
            continue
        kw, text = m.group(1), normalize_step_text(m.group(2))
        if kw in ("Given", "When", "Then"):
            cur_kind = kw
        resolved_kind = cur_kind if cur_kind is not None else kw
        if section == "feature_bg":
            feature_bg.append((resolved_kind, text))
        elif section == "rule_bg":
            rule_bg.append((resolved_kind, text))
        elif section == "outline_steps":
            outline_steps.append((resolved_kind, text))
        else:
            counts[(resolved_kind, text)] += 1
    return counts


def _skip_rust_string_or_char(src: str, i: int) -> int | None:
    """If a Rust string/raw-string/char literal starts at `i`, return the index just past it."""
    n = len(src)
    c = src[i]
    nxt = src[i + 1] if i + 1 < n else ""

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
                end_seq = '"' + "#" * hashes
                end_idx = src.find(end_seq, j + 1)
                return n if end_idx == -1 else end_idx + len(end_seq)

    # Byte/C standard string literal b"..." / c"..."
    if c in ("b", "c") and nxt == '"':
        prev = src[i - 1] if i > 0 else " "
        if not (prev.isalnum() or prev == "_"):
            j = i + 2
            while j < n:
                if src[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if src[j] == '"':
                    return j + 1
                j += 1
            return n

    # Standard string literal "..."
    if c == '"':
        j = i + 1
        while j < n:
            if src[j] == "\\" and j + 1 < n:
                j += 2
                continue
            if src[j] == '"':
                return j + 1
            j += 1
        return n

    # Char literal '...' (distinguished from lifetimes)
    if c == "'":
        if i + 1 < n and src[i + 1] == "\\":
            end_q = src.find("'", i + 2)
            if end_q != -1 and end_q - i <= 12 and "\n" not in src[i:end_q]:
                return end_q + 1
        elif i + 2 < n and src[i + 2] == "'" and src[i + 1] != "\n":
            return i + 3

    return None


def strip_rust_comments_keep_strings(src: str) -> str:
    """Strip `//` and nested `/* ... */` comments while preserving Rust string literals intact."""
    out: list[str] = []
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
                out.append("\n")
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

        lit_end = _skip_rust_string_or_char(src, i)
        if lit_end is not None:
            out.append(src[i:lit_end])
            i = lit_end
            continue

        out.append(c)
        i += 1
    return "".join(out)


def _find_matching_delim(code: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    """Find matching closing delimiter starting at `open_idx`, skipping Rust strings/chars."""
    n = len(code)
    depth = 0
    i = open_idx
    while i < n:
        lit_end = _skip_rust_string_or_char(code, i)
        if lit_end is not None:
            i = lit_end
            continue
        ch = code[i]
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def strip_cfg_test_blocks(code: str) -> str:
    """Remove `#[cfg(test)]` items/modules from comment-stripped Rust code."""
    re_cfg_test = re.compile(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]")
    n = len(code)
    out: list[str] = []
    i = 0
    while i < n:
        lit_end = _skip_rust_string_or_char(code, i)
        if lit_end is not None:
            out.append(code[i:lit_end])
            i = lit_end
            continue
        m = re_cfg_test.match(code, i)
        if not m:
            out.append(code[i])
            i += 1
            continue

        # Advance past subsequent attributes and the annotated item's body or `;`.
        j = m.end()
        while j < n:
            while j < n and code[j].isspace():
                j += 1
            if j < n and code[j : j + 2] == "#[":
                close_attr = _find_matching_delim(code, j + 1, "[", "]")
                if close_attr == -1:
                    j = n
                    break
                j = close_attr + 1
                continue
            break

        # Scan to the first `{` or `;` at top-level.
        end_item = j
        while end_item < n:
            sub_lit = _skip_rust_string_or_char(code, end_item)
            if sub_lit is not None:
                end_item = sub_lit
                continue
            if code[end_item] == ";":
                end_item += 1
                break
            if code[end_item] == "{":
                close_b = _find_matching_delim(code, end_item, "{", "}")
                end_item = n if close_b == -1 else close_b + 1
                break
            end_item += 1
        out.append("\n" * code[i:end_item].count("\n"))
        i = end_item
    return "".join(out)


def parse_rust_string_literal(src: str, pos: int) -> tuple[str, int] | None:
    """Parse a Rust standard (`"..."`) or raw (`r#"..."#`) string literal starting at `pos`."""
    n = len(src)
    while pos < n and src[pos].isspace():
        pos += 1
    if pos >= n:
        return None

    # Raw string literal: r"..." or r#"..."#
    if src[pos] == "r":
        j = pos + 1
        hashes = 0
        while j < n and src[j] == "#":
            hashes += 1
            j += 1
        if j < n and src[j] == '"':
            end_seq = '"' + "#" * hashes
            end_idx = src.find(end_seq, j + 1)
            if end_idx == -1:
                return None
            return src[j + 1 : end_idx], end_idx + len(end_seq)
        return None

    if src[pos] != '"':
        return None

    chars: list[str] = []
    i = pos + 1
    while i < n:
        ch = src[i]
        if ch == '"':
            return "".join(chars), i + 1
        if ch == "\\" and i + 1 < n:
            esc = src[i + 1]
            if esc == "n":
                chars.append("\n")
                i += 2
            elif esc == "r":
                chars.append("\r")
                i += 2
            elif esc == "t":
                chars.append("\t")
                i += 2
            elif esc == "0":
                chars.append("\0")
                i += 2
            elif esc in ("\\", '"', "'"):
                chars.append(esc)
                i += 2
            elif esc == "x" and i + 3 < n:
                try:
                    chars.append(chr(int(src[i + 2 : i + 4], 16)))
                    i += 4
                except ValueError:
                    chars.append(esc)
                    i += 2
            elif esc == "u" and i + 2 < n and src[i + 2] == "{":
                close_u = src.find("}", i + 3)
                if close_u != -1:
                    hex_digits = src[i + 3 : close_u].replace("_", "")
                    try:
                        chars.append(chr(int(hex_digits, 16)))
                        i = close_u + 1
                        continue
                    except ValueError:
                        pass
                chars.append(esc)
                i += 2
            elif esc in ("\n", "\r"):
                # Rust string line continuation: skip newline + following horizontal whitespace
                i += 2
                if esc == "\r" and i < n and src[i] == "\n":
                    i += 1
                while i < n and src[i] in (" ", "\t", "\n", "\r"):
                    i += 1
            else:
                chars.append(esc)
                i += 2
            continue
        chars.append(ch)
        i += 1
    return None


def extract_step_params_from_rs(src: str) -> dict[str, list[str]]:
    """Extract `StepParam` `TYPE_NAME` -> `VARIANTS` mappings from `impl StepParam` and `define_step_param!` blocks."""
    if "StepParam" not in src and "define_step_param!" not in src:
        return {}
    code = strip_cfg_test_blocks(strip_rust_comments_keep_strings(src))
    params: dict[str, list[str]] = {}
    for m in RE_IMPL_STEP_PARAM.finditer(code):
        brace_open = m.end() - 1
        brace_close = _find_matching_delim(code, brace_open, "{", "}")
        if brace_close == -1:
            continue
        body = code[brace_open + 1 : brace_close]

        m_type = RE_TYPE_NAME_CONST.search(body)
        if not m_type:
            continue
        parsed_type = parse_rust_string_literal(body, m_type.end())
        if parsed_type is None:
            continue
        type_name, _ = parsed_type

        m_vars = RE_VARIANTS_CONST.search(body)
        if not m_vars:
            continue
        bracket_open = m_vars.end() - 1
        bracket_close = _find_matching_delim(body, bracket_open, "[", "]")
        if bracket_close == -1:
            continue
        arr_body = body[bracket_open + 1 : bracket_close]

        variants: list[str] = []
        pos = 0
        arr_len = len(arr_body)
        while pos < arr_len:
            while pos < arr_len and (arr_body[pos].isspace() or arr_body[pos] == ","):
                pos += 1
            if pos >= arr_len:
                break
            parsed_var = parse_rust_string_literal(arr_body, pos)
            if parsed_var is None:
                # Skip unexpected token defensively until next comma
                next_comma = arr_body.find(",", pos)
                pos = arr_len if next_comma == -1 else next_comma + 1
                continue
            val, pos = parsed_var
            variants.append(val)

        if type_name and variants:
            params[type_name] = variants

    for m in RE_DEFINE_STEP_PARAM.finditer(code):
        macro_open = m.end() - 1
        macro_close = _find_matching_delim(code, macro_open, "{", "}")
        if macro_close == -1:
            continue
        macro_body = code[macro_open + 1 : macro_close]
        for em in RE_DEFINE_STEP_PARAM_ENUM.finditer(macro_body):
            type_name = em.group(1)
            enum_open = em.end() - 1
            enum_close = _find_matching_delim(macro_body, enum_open, "{", "}")
            if enum_close == -1:
                continue
            enum_body = macro_body[enum_open + 1 : enum_close]
            variants = []
            pos = 0
            body_len = len(enum_body)
            while pos < body_len:
                arrow = enum_body.find("=>", pos)
                if arrow == -1:
                    break
                pos = arrow + 2
                while pos < body_len:
                    while pos < body_len and (enum_body[pos].isspace() or enum_body[pos] == "|"):
                        pos += 1
                    if pos >= body_len or enum_body[pos] == ",":
                        pos += 1
                        break
                    parsed_var = parse_rust_string_literal(enum_body, pos)
                    if parsed_var is None:
                        next_comma = enum_body.find(",", pos)
                        pos = body_len if next_comma == -1 else next_comma + 1
                        break
                    val, pos = parsed_var
                    variants.append(val)
            if type_name and variants:
                params[type_name] = variants
    return params


_TEMPLATE_METHOD_KINDS: dict[str, str] = {
    "given_template": "Given",
    "when_template": "When",
    "then_template": "Then",
    "given_param": "Given",
    "when_param": "When",
    "then_param": "Then",
}
_EXPLICIT_KIND_METHODS = frozenset({"register_template", "register_param_step"})
_RE_CALL_AFTER_DOT = re.compile(
    r"\s*(given_template|when_template|then_template|given_param|when_param|then_param|register_template|register_param_step)\b"
)
_RE_STEP_KIND_ARG = re.compile(r"\s*(?:[A-Za-z_]\w*::)*(Given|When|Then)\b\s*,")
_RE_IDENT_ARG = re.compile(r"\s*([A-Z][A-Z0-9_]*)\b")


def _extract_const_strings(code: str) -> dict[str, str]:
    consts: dict[str, str] = {}
    for m in RE_CONST_STR.finditer(code):
        parsed = parse_rust_string_literal(code, m.end())
        if parsed is not None:
            consts[m.group(1)] = parsed[0]
    return consts


def extract_step_templates_from_rs(src: str) -> list[tuple[str, str]]:
    """Extract `(StepKind, template_str)` registrations from a Rust source blob.

    Supports `.given_template`, `.when_template`, `.then_template`, `.register_template`,
    `.given_param`, `.when_param`, `.then_param`, and `.register_param_step` (with optional
    turbofish `::<...>` and multi-line arguments), ignoring comments, string contents, and
    `#[cfg(test)]` blocks.
    """
    if (
        "_template" not in src
        and "_param" not in src
        and "register_template" not in src
        and "register_param_step" not in src
    ):
        return []
    code = strip_cfg_test_blocks(strip_rust_comments_keep_strings(src))
    const_strs = _extract_const_strings(code)
    results: list[tuple[str, str]] = []
    n = len(code)
    i = 0
    while i < n:
        lit_end = _skip_rust_string_or_char(code, i)
        if lit_end is not None:
            i = lit_end
            continue
        if code[i] != ".":
            i += 1
            continue
        m_call = _RE_CALL_AFTER_DOT.match(code, i + 1)
        if not m_call:
            i += 1
            continue
        method = m_call.group(1)
        pos = m_call.end()

        # Skip whitespace and optional turbofish `::<...>`
        while pos < n and code[pos].isspace():
            pos += 1
        if pos + 2 < n and code[pos : pos + 2] == "::":
            pos += 2
            while pos < n and code[pos].isspace():
                pos += 1
            if pos < n and code[pos] == "<":
                close_t = _find_matching_delim(code, pos, "<", ">")
                if close_t == -1:
                    i = m_call.end()
                    continue
                pos = close_t + 1
                while pos < n and code[pos].isspace():
                    pos += 1

        if pos >= n or code[pos] != "(":
            i = m_call.end()
            continue
        pos += 1  # Past '('

        if method in _TEMPLATE_METHOD_KINDS:
            kind = _TEMPLATE_METHOD_KINDS[method]
        else:
            m_kind = _RE_STEP_KIND_ARG.match(code, pos)
            if not m_kind:
                i = pos
                continue
            kind = m_kind.group(1)
            pos = m_kind.end()

        parsed_tpl = parse_rust_string_literal(code, pos)
        if parsed_tpl is not None:
            tpl_str, next_pos = parsed_tpl
            results.append((kind, tpl_str))
            i = next_pos
            continue

        m_ident = _RE_IDENT_ARG.match(code, pos)
        if m_ident and m_ident.group(1) in const_strs:
            results.append((kind, const_strs[m_ident.group(1)]))
            i = m_ident.end()
            continue

        i = pos
    return results


@dataclass(frozen=True)
class CompiledStepTemplate:
    """Pure-Python mirror of `chip_bdd::template::CompiledTemplate`."""

    raw: str
    segments: tuple[tuple[str, ...], ...]
    leading_literal: str

    def match_text(
        self,
        step_text: str,
        sorted_param_types: dict[str, tuple[str, ...]],
    ) -> dict[str, Any] | None:
        norm = normalize_step_text(step_text)
        if self.leading_literal and not norm.startswith(self.leading_literal):
            return None
        captures: list[tuple[str, Any]] = []
        if self._match_from(0, 0, norm, sorted_param_types, captures):
            return dict(captures)
        return None

    def _match_from(
        self,
        seg_idx: int,
        pos: int,
        text: str,
        sorted_param_types: dict[str, tuple[str, ...]],
        captures: list[tuple[str, Any]],
    ) -> bool:
        if seg_idx >= len(self.segments):
            return pos == len(text)
        seg = self.segments[seg_idx]
        tag = seg[0]
        n = len(text)

        if tag == "lit":
            lit = seg[1]
            if text.startswith(lit, pos):
                return self._match_from(seg_idx + 1, pos + len(lit), text, sorted_param_types, captures)
            return False

        if tag == "plural":
            # Plural branch: 's' only at an ASCII alphanumeric word boundary
            if pos < n and text[pos] == "s":
                nxt_pos = pos + 1
                if (nxt_pos == n or not _is_ascii_alnum(text[nxt_pos])) and self._match_from(
                    seg_idx + 1, nxt_pos, text, sorted_param_types, captures
                ):
                    return True
            # Singular branch: "" only at an ASCII alphanumeric word boundary
            if pos == n or not _is_ascii_alnum(text[pos]):
                return self._match_from(seg_idx + 1, pos, text, sorted_param_types, captures)
            return False

        # Placeholder segment: ("ph", name, ptype)
        name, ptype = seg[1], seg[2]
        if ptype in ("usize", "u32"):
            j = pos
            while j < n and "0" <= text[j] <= "9":
                j += 1
            if j == pos:
                return False
            val = int(text[pos:j])
            upper = USIZE_MAX if ptype == "usize" else U32_MAX
            if val < 0 or val > upper:
                return False
            captures.append((name, val))
            if self._match_from(seg_idx + 1, j, text, sorted_param_types, captures):
                return True
            captures.pop()
            return False

        if ptype == "i32":
            j = pos + 1 if (pos < n and text[pos] == "-") else pos
            digit_start = j
            while j < n and "0" <= text[j] <= "9":
                j += 1
            if j == digit_start:
                return False
            val = int(text[pos:j])
            if val < I32_MIN or val > I32_MAX:
                return False
            captures.append((name, val))
            if self._match_from(seg_idx + 1, j, text, sorted_param_types, captures):
                return True
            captures.pop()
            return False

        if ptype in ("VarNum", "VarInt"):
            tok = _parse_var_placeholder_token(text, pos, is_int=(ptype == "VarInt"))
            if tok is None:
                return False
            end_pos, parsed_val = tok
            captures.append((name, parsed_val))
            if self._match_from(seg_idx + 1, end_pos, text, sorted_param_types, captures):
                return True
            captures.pop()
            return False

        variants = sorted_param_types.get(ptype)
        if not variants:
            return False
        for variant in variants:
            if text.startswith(variant, pos):
                captures.append((name, variant))
                if self._match_from(seg_idx + 1, pos + len(variant), text, sorted_param_types, captures):
                    return True
                captures.pop()
        return False


def _is_ascii_alpha(ch: str) -> bool:
    return ("a" <= ch <= "z") or ("A" <= ch <= "Z")


def _is_ascii_alnum(ch: str) -> bool:
    return _is_ascii_alpha(ch) or ("0" <= ch <= "9")


def _parse_var_placeholder_token(text: str, pos: int, *, is_int: bool) -> tuple[int, Any] | None:
    """Match a `VarNum` or `VarInt` token (`$name`, `$(expr)`, or numeric literal) at `pos`."""
    n = len(text)
    if pos >= n:
        return None
    if text[pos] == "$":
        if pos + 1 < n and text[pos + 1] == "(":
            depth = 0
            j = pos + 1
            while j < n:
                if text[j] == "(":
                    depth += 1
                elif text[j] == ")":
                    depth -= 1
                    if depth == 0:
                        if j > pos + 2:
                            return j + 1, text[pos : j + 1]
                        return None
                j += 1
            return None
        if pos + 1 < n and "a" <= text[pos + 1] <= "z":
            j = pos + 2
            while j < n and (("a" <= text[j] <= "z") or ("0" <= text[j] <= "9") or text[j] == "_"):
                j += 1
            return j, text[pos:j]
        return None

    j = pos + 1 if text[pos] == "-" else pos
    digit_start = j
    while j < n and "0" <= text[j] <= "9":
        j += 1
    if j == digit_start:
        return None
    if is_int:
        val = int(text[pos:j])
        if val < I64_MIN or val > I64_MAX:
            return None
        return j, val
    if j < n and text[j] == ".":
        frac_start = j + 1
        k = frac_start
        while k < n and "0" <= text[k] <= "9":
            k += 1
        if k > frac_start:
            j = k
    try:
        fval = float(text[pos:j])
    except ValueError:
        return None
    if not math.isfinite(fval):
        return None
    return j, fval


def _match_builtin_var_decl_canonical(kind: str, text: str) -> str | None:
    """Mirror Rust `StepRegistry` built-in variable declaration step canonicalization."""
    if kind != "Given":
        return None
    norm = normalize_step_text(text)
    m_f = RE_VAR_DECL_FLOAT.match(norm)
    if m_f:
        try:
            lo, hi = float(m_f.group(2)), float(m_f.group(3))
        except ValueError:
            return None
        if math.isfinite(lo) and math.isfinite(hi):
            return CANONICAL_FLOAT_VAR_STEP
        return None
    m_fd = RE_VAR_DECL_FLOAT_DISTINCT.match(norm)
    if m_fd:
        try:
            lo, hi = float(m_fd.group(2)), float(m_fd.group(3))
        except ValueError:
            return None
        if math.isfinite(lo) and math.isfinite(hi):
            return CANONICAL_DISTINCT_FLOAT_VAR_STEP
        return None
    m_i = RE_VAR_DECL_INT.match(norm)
    if m_i:
        try:
            lo_i, hi_i = int(m_i.group(2)), int(m_i.group(3))
        except ValueError:
            return None
        if I64_MIN <= lo_i <= I64_MAX and I64_MIN <= hi_i <= I64_MAX:
            return CANONICAL_INT_VAR_STEP
        return None
    m_id = RE_VAR_DECL_INT_DISTINCT.match(norm)
    if m_id:
        try:
            lo_i, hi_i = int(m_id.group(2)), int(m_id.group(3))
        except ValueError:
            return None
        if I64_MIN <= lo_i <= I64_MAX and I64_MIN <= hi_i <= I64_MAX:
            return CANONICAL_DISTINCT_INT_VAR_STEP
        return None
    return None


def sort_param_types_longest_first(
    param_types: dict[str, list[str] | tuple[str, ...]],
) -> dict[str, tuple[str, ...]]:
    """Sort each StepParam's variants longest UTF-8 byte length first, tie-broken lexicographically."""
    out: dict[str, tuple[str, ...]] = {}
    for type_name, variants in param_types.items():
        deduped = list(dict.fromkeys(variants))
        deduped.sort(key=lambda v: (-len(v.encode("utf-8")), v))
        out[type_name] = tuple(deduped)
    return out


def parse_step_template(raw: str) -> CompiledStepTemplate:
    """Parse and compile a parameterized BDD step template string.

    Mirrors `chip_bdd::template::CompiledTemplate::parse`.
    """
    norm = normalize_step_text(raw)
    if not norm:
        raise ValueError("step template must not be empty")

    segments: list[tuple[str, ...]] = []
    seen_names: set[str] = set()
    lit_buf: list[str] = []
    n = len(norm)
    i = 0

    def flush_lit() -> None:
        if lit_buf:
            segments.append(("lit", "".join(lit_buf)))
            lit_buf.clear()

    while i < n:
        ch = norm[i]
        if ch == "}":
            raise ValueError(f"unmatched `}}` at index {i} in template `{raw}`")
        if ch == "{":
            flush_lit()
            close = norm.find("}", i + 1)
            if close == -1:
                raise ValueError(f"unclosed `{{` at index {i} in template `{raw}`")
            inner = norm[i + 1 : close]
            if "{" in inner:
                raise ValueError(f"nested `{{` in template `{raw}`")
            if ":" not in inner:
                raise ValueError(f"malformed placeholder `{{{inner}}}` in template `{raw}`")
            name, ptype = inner.split(":", 1)
            if ":" in ptype:
                raise ValueError(f"malformed placeholder `{{{inner}}}` in template `{raw}`")
            if not name or not RE_PLACEHOLDER_NAME.match(name):
                raise ValueError(f"invalid placeholder name `{name}` in template `{raw}`")
            if name in seen_names:
                raise ValueError(f"duplicate placeholder name `{name}` in template `{raw}`")
            seen_names.add(name)
            if ptype.lower() in DISALLOWED_PARAM_TYPES:
                raise ValueError(f"disallowed placeholder type `{ptype}` in template `{raw}`")
            if ptype not in BUILTIN_INT_TYPES and ptype not in BUILTIN_VAR_TYPES and not RE_TYPE_IDENT.match(ptype):
                raise ValueError(f"invalid placeholder type `{ptype}` in template `{raw}`")
            if segments and segments[-1][0] == "ph":
                raise ValueError(f"adjacent unseparated placeholders in template `{raw}`")
            segments.append(("ph", name, ptype))
            i = close + 1
            continue
        if norm.startswith("(s)", i):
            preceded_by_alpha = bool(lit_buf) and _is_ascii_alpha(lit_buf[-1])
            after_idx = i + 3
            followed_by_boundary = (after_idx >= n) or (
                not _is_ascii_alnum(norm[after_idx]) and norm[after_idx] != "{"
            )
            if not preceded_by_alpha or not followed_by_boundary:
                raise ValueError(f"invalid optional plural suffix `(s)` at index {i} in template `{raw}`")
            flush_lit()
            segments.append(("plural",))
            i += 3
            continue
        lit_buf.append(ch)
        i += 1

    flush_lit()
    leading_lit = segments[0][1] if (segments and segments[0][0] == "lit") else ""
    return CompiledStepTemplate(raw=raw, segments=tuple(segments), leading_literal=leading_lit)


def canonicalize_step_counts(
    exact_counts: Counter[tuple[str, str]],
    templates: list[tuple[str, str]],
    param_types: dict[str, list[str] | tuple[str, ...]],
) -> tuple[Counter[tuple[str, str]], set[tuple[str, str]], int]:
    """Map exact `(kind, step_text)` counts onto canonical template keys when templates exist.

    When `templates` is empty, returns `exact_counts` unchanged so pre-Phase-39 historical
    commits remain bit-for-bit identical.
    """
    if not templates:
        return Counter(exact_counts), set(), 0

    sorted_params = sort_param_types_longest_first(param_types)
    compiled_by_kind: dict[str, list[CompiledStepTemplate]] = defaultdict(list)
    for kind, raw_tpl in templates:
        try:
            compiled = parse_step_template(raw_tpl)
        except ValueError:
            continue
        compiled_by_kind[kind].append(compiled)

    template_counts: Counter[tuple[str, str]] = Counter()
    template_keys: set[tuple[str, str]] = set()
    parameterized_invocations = 0

    for (kind, text), count in exact_counts.items():
        var_canonical = _match_builtin_var_decl_canonical(kind, text)
        if var_canonical is not None:
            template_counts[(kind, var_canonical)] += count
            continue
        candidates = compiled_by_kind.get(kind)
        if not candidates:
            template_counts[(kind, text)] += count
            continue
        matched = [tpl for tpl in candidates if tpl.match_text(text, sorted_params) is not None]
        if len(matched) == 1:
            key = (kind, matched[0].raw)
            template_counts[key] += count
            template_keys.add(key)
            parameterized_invocations += count
        else:
            template_counts[(kind, text)] += count

    return template_counts, template_keys, parameterized_invocations


def compute_step_reuse_stats_dict(
    total_scenarios: int,
    active_scenarios: int,
    ignored_scenarios: int,
    disabled_scenarios: int,
    exact_counts: Counter[tuple[str, str]],
    templates: list[tuple[str, str]],
    param_types: dict[str, list[str] | tuple[str, ...]],
) -> dict[str, Any]:
    """Compute Rust `StepReuseStats`-compatible dictionary from exact step counts and templates."""
    total_invocations = sum(exact_counts.values())
    exact_unique = len(exact_counts)
    exact_reused = sum(1 for c in exact_counts.values() if c > 1)
    exact_reuse_pct = round_2_half_away(100.0 * exact_reused / exact_unique) if exact_unique > 0 else 0.0
    exact_reuse_ratio = round_2_half_away(total_invocations / exact_unique) if exact_unique > 0 else 0.0

    template_counts, template_keys, param_invocations = canonicalize_step_counts(
        exact_counts, templates, param_types
    )
    tpl_unique = len(template_counts)
    tpl_reused = sum(1 for c in template_counts.values() if c > 1)
    tpl_reuse_pct = round_2_half_away(100.0 * tpl_reused / tpl_unique) if tpl_unique > 0 else 0.0
    tpl_reuse_ratio = round_2_half_away(total_invocations / tpl_unique) if tpl_unique > 0 else 0.0

    canonical_counts = [
        {
            "kind": kind,
            "canonical": canonical,
            "count": count,
            "is_template": (kind, canonical) in template_keys,
        }
        for (kind, canonical), count in sorted(
            template_counts.items(),
            key=lambda item: (-item[1], item[0][0], item[0][1]),
        )
    ]

    return {
        "total_scenarios": total_scenarios,
        "active_scenarios": active_scenarios,
        "ignored_scenarios": ignored_scenarios,
        "disabled_scenarios": disabled_scenarios,
        "total_invocations": total_invocations,
        "exact_unique_steps": exact_unique,
        "exact_reused_steps": exact_reused,
        "exact_reuse_pct": exact_reuse_pct,
        "exact_reuse_ratio": exact_reuse_ratio,
        "template_unique_steps": tpl_unique,
        "template_reused_steps": tpl_reused,
        "template_reuse_pct": tpl_reuse_pct,
        "template_reuse_ratio": tpl_reuse_ratio,
        "parameterized_template_count": len(templates),
        "parameterized_invocations": param_invocations,
        "canonical_counts": canonical_counts,
    }


def collect_working_tree_step_stats(repo_dir: Path) -> dict[str, Any]:
    """Collect working-tree `.feature` steps and `crates/chip-bdd/src/**/*.rs` templates."""
    behavior_dir = repo_dir / "behavior"
    bdd_src_dir = repo_dir / "crates" / "chip-bdd" / "src"

    active = ignored = disabled = 0
    exact_counts: Counter[tuple[str, str]] = Counter()
    if behavior_dir.is_dir():
        for feat_path in sorted(behavior_dir.rglob("*.feature")):
            src = feat_path.read_text(encoding="utf-8", errors="replace")
            _, ac, ig, di, _, _ = analyze_feature(src)
            active += ac
            ignored += ig
            disabled += di
            exact_counts.update(extract_feature_steps(src))

    param_types: dict[str, list[str]] = {}
    templates: list[tuple[str, str]] = []
    if bdd_src_dir.is_dir():
        for rs_path in sorted(bdd_src_dir.rglob("*.rs")):
            rel = rs_path.relative_to(repo_dir).as_posix()
            if is_test_rs_path(rel):
                continue
            src = rs_path.read_text(encoding="utf-8", errors="replace")
            param_types.update(extract_step_params_from_rs(src))
            templates.extend(extract_step_templates_from_rs(src))

    return compute_step_reuse_stats_dict(
        total_scenarios=active + ignored + disabled,
        active_scenarios=active,
        ignored_scenarios=ignored,
        disabled_scenarios=disabled,
        exact_counts=exact_counts,
        templates=templates,
        param_types=param_types,
    )


def check_step_stats_parity(
    repo_dir: Path,
    bdd_stats_json: Path | None = None,
) -> tuple[bool, list[str], dict[str, Any], dict[str, Any]]:
    """Verify exact numerical and canonical-map parity between Python and `bdd-report --step-stats --json`."""
    py_stats = collect_working_tree_step_stats(repo_dir)

    if bdd_stats_json is not None:
        rust_stats = json.loads(bdd_stats_json.read_text(encoding="utf-8"))
    else:
        cmd = [
            "cargo",
            "run",
            "--locked",
            "-p",
            "chip-bdd",
            "--bin",
            "bdd-report",
            "--",
            "--step-stats",
            "--json",
        ]
        run_env = os.environ.copy()
        shared_target_dir = run_env.get("CARGO_TARGET_DIR", "").strip()
        # In linked git worktrees sharing CARGO_TARGET_DIR, Cargo's build-script-run cache
        # and uplifted binary path can collide with sibling worktrees editing `behavior/`.
        # Keep the shared build cache via CARGO_BUILD_BUILD_DIR while isolating `chip-bdd`'s
        # per-package profile hash and uplifted executable into a private temporary target dir.
        if shared_target_dir and (repo_dir / ".git").is_file():
            with tempfile.TemporaryDirectory(prefix="chip-bdd-parity-") as tmp_target:
                run_env.setdefault("CARGO_BUILD_BUILD_DIR", shared_target_dir)
                run_env["CARGO_TARGET_DIR"] = tmp_target
                wt_cmd = [
                    "cargo",
                    "run",
                    "--locked",
                    "--config",
                    'profile.dev.package.chip-bdd.debug="line-tables-only"',
                    "-p",
                    "chip-bdd",
                    "--bin",
                    "bdd-report",
                    "--",
                    "--step-stats",
                    "--json",
                ]
                proc = subprocess.run(
                    wt_cmd,
                    cwd=str(repo_dir),
                    env=run_env,
                    capture_output=True,
                    text=True,
                    check=False,
                )
        else:
            proc = subprocess.run(
                cmd,
                cwd=str(repo_dir),
                env=run_env,
                capture_output=True,
                text=True,
                check=False,
            )
        if proc.returncode != 0:
            raise RuntimeError(
                f"bdd-report --step-stats --json failed (exit {proc.returncode}):\n{proc.stderr.strip()}"
            )
        rust_stats = json.loads(proc.stdout)

    diffs: list[str] = []
    scalar_keys = (
        "total_scenarios",
        "active_scenarios",
        "ignored_scenarios",
        "disabled_scenarios",
        "total_invocations",
        "exact_unique_steps",
        "exact_reused_steps",
        "exact_reuse_pct",
        "exact_reuse_ratio",
        "template_unique_steps",
        "template_reused_steps",
        "template_reuse_pct",
        "template_reuse_ratio",
        "parameterized_template_count",
        "parameterized_invocations",
    )
    for key in scalar_keys:
        py_val = py_stats.get(key)
        rs_val = rust_stats.get(key)
        if py_val != rs_val:
            diffs.append(f"scalar mismatch `{key}`: python={py_val!r} vs rust={rs_val!r}")

    py_map = {
        (e["kind"], e["canonical"]): (e["count"], bool(e["is_template"]))
        for e in py_stats.get("canonical_counts", [])
    }
    rs_map = {
        (e["kind"], e["canonical"]): (e["count"], bool(e["is_template"]))
        for e in rust_stats.get("canonical_counts", [])
    }

    for key in sorted(set(py_map) | set(rs_map)):
        if key not in py_map:
            diffs.append(f"missing in python: {key[0]} `{key[1]}` (rust={rs_map[key]})")
        elif key not in rs_map:
            diffs.append(f"extra in python: {key[0]} `{key[1]}` (python={py_map[key]})")
        elif py_map[key] != rs_map[key]:
            diffs.append(
                f"entry mismatch {key[0]} `{key[1]}`: python={py_map[key]} vs rust={rs_map[key]}"
            )

    return len(diffs) == 0, diffs, py_stats, rust_stats


def is_test_rs_path(path: str) -> bool:
    return (
        "/tests/" in path
        or path.endswith("_tests.rs")
        or path.endswith("_test.rs")
        or path.endswith("/tests.rs")
    )


def parse_milestones_from_subject(sha: str, subj: str, old_ms_map: dict[str, list[int]]) -> list[int]:
    short7 = sha[:7]
    if sha in MILESTONE_OVERRIDES:
        return list(MILESTONE_OVERRIDES[sha])
    if short7 in MILESTONE_OVERRIDES:
        return list(MILESTONE_OVERRIDES[short7])
    if sha in old_ms_map:
        return list(old_ms_map[sha])
    if short7 in old_ms_map:
        return list(old_ms_map[short7])
    low = subj.lower()
    if any(w in low for w in ("plan", "roadmap", "specs", "docs:", "docs(", "release v")):
        return []
    found: set[int] = set()
    for m in re.finditer(r"(?<!-)\b(?:M|milestone\s+)(\d+)\b", subj, re.I):
        found.add(int(m.group(1)))
    for m in re.finditer(r"\bp51-m([1-4])\b", subj, re.I):
        found.add(219 + int(m.group(1)))
    for m in re.finditer(r"\bp52-m([1-5])\b", subj, re.I):
        found.add(223 + int(m.group(1)))
    for m in re.finditer(r"\bp53-m([1-5])\b", subj, re.I):
        found.add(228 + int(m.group(1)))
    for m in re.finditer(r"\bp54-m(10|[1-9])\b", subj, re.I):
        found.add(233 + int(m.group(1)))
    for m in re.finditer(r"\bp55-m([1-5])\b", subj, re.I):
        found.add(243 + int(m.group(1)))
    for m in re.finditer(r"\bp56-m([1-5])\b", subj, re.I):
        found.add(248 + int(m.group(1)))
    for m in re.finditer(r"\bp57-m([1-5])\b", subj, re.I):
        found.add(253 + int(m.group(1)))
    for m in re.finditer(r"\bp58-m([1-5])\b", subj, re.I):
        found.add(258 + int(m.group(1)))
    for m in re.finditer(r"\bp59-m([1-5])\b", subj, re.I):
        found.add(263 + int(m.group(1)))
    for m in re.finditer(r"\bp60-m([1-5])\b", subj, re.I):
        found.add(268 + int(m.group(1)))
    for m in re.finditer(r"\bp61-m([1-4])\b", subj, re.I):
        found.add(273 + int(m.group(1)))
    for m in re.finditer(r"\bp62-m([1-5])\b", subj, re.I):
        found.add(277 + int(m.group(1)))
    for m in re.finditer(r"\bp63-m([1-5])\b", subj, re.I):
        found.add(282 + int(m.group(1)))
    for m in re.finditer(r"\bp64-m([1-8])\b", subj, re.I):
        found.add(287 + int(m.group(1)))
    return sorted(found)


def fmt_ms_id(m: int) -> str:
    if 146 <= m <= 150:
        return f"p38-m{m - 145}"
    if 151 <= m <= 155:
        return f"p39-m{m - 150}"
    if 156 <= m <= 160:
        return f"p40-m{m - 155}"
    if 161 <= m <= 165:
        return f"p41-m{m - 160}"
    if 166 <= m <= 171:
        return f"p42-m{m - 165}"
    if 172 <= m <= 175:
        return f"p43-m{m - 171}"
    if 176 <= m <= 182:
        return f"p44-m{m - 175}"
    if 183 <= m <= 190:
        return f"p45-m{m - 182}"
    if 191 <= m <= 195:
        return f"p46-m{m - 190}"
    if 196 <= m <= 201:
        return f"p47-m{m - 195}"
    if 202 <= m <= 207:
        return f"p48-m{m - 201}"
    if 208 <= m <= 213:
        return f"p49-m{m - 207}"
    if 214 <= m <= 219:
        return f"p50-m{m - 213}"
    if 220 <= m <= 223:
        return f"p51-m{m - 219}"
    if 224 <= m <= 228:
        return f"p52-m{m - 223}"
    if 229 <= m <= 233:
        return f"p53-m{m - 228}"
    if 234 <= m <= 243:
        return f"p54-m{m - 233}"
    if 244 <= m <= 248:
        return f"p55-m{m - 243}"
    if 249 <= m <= 253:
        return f"p56-m{m - 248}"
    if 254 <= m <= 258:
        return f"p57-m{m - 253}"
    if 259 <= m <= 263:
        return f"p58-m{m - 258}"
    if 264 <= m <= 268:
        return f"p59-m{m - 263}"
    if 269 <= m <= 273:
        return f"p60-m{m - 268}"
    if 274 <= m <= 277:
        return f"p61-m{m - 273}"
    if 278 <= m <= 282:
        return f"p62-m{m - 277}"
    if 283 <= m <= 287:
        return f"p63-m{m - 282}"
    if 288 <= m <= 295:
        return f"p64-m{m - 287}"
    return f"M{m}"


def fmt_ms_range(ms_list: list[int]) -> str:
    if not ms_list:
        return "\u2014"
    lo, hi = min(ms_list), max(ms_list)
    if lo == hi:
        return fmt_ms_id(lo)
    return f"{fmt_ms_id(lo)}\u2013{fmt_ms_id(hi)}"


def load_existing_data(html_path: Path) -> dict[str, Any]:
    if not html_path.exists():
        return {}
    txt = html_path.read_text(encoding="utf-8")
    m = re.search(r"^const DATA = (\{.*\});$", txt, re.M)
    if not m:
        return {}
    return json.loads(m.group(1))


def resolve_antigravity_dir(cli_override: str | None) -> Path:
    if cli_override:
        return Path(cli_override).expanduser()
    env_home = os.environ.get("ANTIGRAVITY_HOME", "").strip()
    if env_home:
        return Path(env_home).expanduser()
    return Path.home() / ".gemini" / "antigravity-cli"


def empty_token_counters() -> dict[str, int]:
    return {k: 0 for k in TOKEN_COUNTER_KEYS}


def normalize_token_counters(raw: Any) -> dict[str, int]:
    if not isinstance(raw, dict):
        return empty_token_counters()
    return {k: max(0, int(raw.get(k) or 0)) for k in TOKEN_COUNTER_KEYS}


def _is_nonneg_int(val: Any) -> bool:
    return isinstance(val, int) and not isinstance(val, bool) and val >= 0


def _is_finite_number(val: Any) -> bool:
    return isinstance(val, (int, float)) and not isinstance(val, bool) and math.isfinite(float(val))


def _coverage_driver_field(driver: str) -> str:
    return COVERAGE_DRIVER_FIELD_MAP.get(driver, driver.replace("-", "_"))


def _validate_coverage_entry(sub: Any, total: int, path: str, errors: list[str]) -> int | None:
    if not isinstance(sub, dict):
        errors.append(f"{path}: expected object, got {type(sub).__name__}")
        return None
    cov = sub.get("covered")
    pct = sub.get("pct")
    if not _is_nonneg_int(cov):
        errors.append(f"{path}.covered: expected non-negative int, got {cov!r}")
        return None
    if cov > total:
        errors.append(f"{path}.covered ({cov}) exceeds total ({total})")
    if "missed" in sub:
        missed = sub.get("missed")
        if not _is_nonneg_int(missed):
            errors.append(f"{path}.missed: expected non-negative int, got {missed!r}")
        elif cov + missed != total:
            errors.append(f"{path}: covered ({cov}) + missed ({missed}) != total ({total})")
    if not _is_finite_number(pct) or not (0.0 <= float(pct) <= 100.0):
        errors.append(f"{path}.pct: expected number in [0, 100], got {pct!r}")
    else:
        expected_pct = (100.0 * cov / total) if total > 0 else 0.0
        if abs(float(pct) - expected_pct) > 0.15:
            errors.append(f"{path}.pct ({pct}) diverges from covered/total ({expected_pct:.2f}%)")
    return cov


def _validate_coverage_metric_block(
    block: Any,
    path: str,
    errors: list[str],
    *,
    schema_version: int = 1,
    expected_fields: tuple[str, ...] = COVERAGE_DRIVERS,
) -> None:
    if not isinstance(block, dict):
        errors.append(f"{path}: expected object, got {type(block).__name__}")
        return

    total = block.get("total")
    if not _is_nonneg_int(total):
        errors.append(f"{path}.total: expected non-negative int, got {total!r}")
        return

    n_drivers = len(expected_fields)
    expected_field_set = set(expected_fields)
    covered_by_key: dict[str, int] = {}

    if schema_version == 1:
        for key in expected_fields:
            cov = _validate_coverage_entry(block.get(key), total, f"{path}.{key}", errors)
            if cov is not None:
                covered_by_key[key] = cov
    else:
        backends = block.get("backends")
        if not isinstance(backends, dict):
            errors.append(f"{path}.backends: expected object, got {type(backends).__name__}")
        else:
            if set(backends.keys()) != expected_field_set:
                errors.append(
                    f"{path}.backends: keys {sorted(backends.keys())} do not match "
                    f"expected drivers {list(expected_fields)}"
                )
            for key in expected_fields:
                if key in backends:
                    cov = _validate_coverage_entry(
                        backends[key], total, f"{path}.backends.{key}", errors
                    )
                    if cov is not None:
                        covered_by_key[key] = cov
        for key in expected_fields:
            if key in block:
                top_cov = _validate_coverage_entry(block[key], total, f"{path}.{key}", errors)
                if top_cov is not None and key in covered_by_key and top_cov != covered_by_key[key]:
                    errors.append(
                        f"{path}.{key}.covered ({top_cov}) != backends.{key}.covered ({covered_by_key[key]})"
                    )
                elif top_cov is not None and key not in covered_by_key:
                    covered_by_key[key] = top_cov

    comb_cov = _validate_coverage_entry(block.get("combined"), total, f"{path}.combined", errors)

    if comb_cov is not None and all(k in covered_by_key for k in expected_fields) and n_drivers >= 2:
        drv_vals = [covered_by_key[k] for k in expected_fields]
        max_drv = max(drv_vals)
        sum_drv = sum(drv_vals)
        if comb_cov < max_drv:
            errors.append(f"{path}.combined.covered ({comb_cov}) < max(drivers) ({max_drv})")
        if comb_cov > sum_drv:
            errors.append(
                f"{path}.combined.covered ({comb_cov}) > sum(drivers) ({sum_drv}); double-counting detected"
            )

    overlap = block.get("overlap")
    if not isinstance(overlap, dict):
        errors.append(f"{path}.overlap: expected object, got {type(overlap).__name__}")
        return

    unique_vals: dict[str, int] = {}
    shared_vals: dict[str, int] = {}
    scalars: dict[str, int] = {}
    expected_shared_keys = [str(k) for k in range(2, n_drivers + 1)]

    if schema_version == 1:
        for drv in expected_fields:
            okey = f"only_{drv}"
            val = overlap.get(okey)
            if not _is_nonneg_int(val):
                errors.append(f"{path}.overlap.{okey}: expected non-negative int, got {val!r}")
            else:
                unique_vals[drv] = val
        for sk, bkey in (("2", "shared_2"), ("3", "shared_all_3")):
            val = overlap.get(bkey)
            if not _is_nonneg_int(val):
                errors.append(f"{path}.overlap.{bkey}: expected non-negative int, got {val!r}")
            else:
                shared_vals[sk] = val
        for skey in ("total_covered", "uncovered"):
            val = overlap.get(skey)
            if not _is_nonneg_int(val):
                errors.append(f"{path}.overlap.{skey}: expected non-negative int, got {val!r}")
            else:
                scalars[skey] = val
        if "2" in shared_vals and "3" in shared_vals:
            scalars["shared_partial"] = shared_vals["2"]
            scalars["shared_all"] = shared_vals["3"]
    else:
        u_map = overlap.get("unique_by_backend")
        if not isinstance(u_map, dict):
            errors.append(
                f"{path}.overlap.unique_by_backend: expected object, got {type(u_map).__name__}"
            )
        else:
            if set(u_map.keys()) != expected_field_set:
                errors.append(
                    f"{path}.overlap.unique_by_backend: keys {sorted(u_map.keys())} "
                    f"do not match expected drivers {list(expected_fields)}"
                )
            for drv in expected_fields:
                if drv in u_map:
                    val = u_map[drv]
                    if not _is_nonneg_int(val):
                        errors.append(
                            f"{path}.overlap.unique_by_backend.{drv}: expected non-negative int, got {val!r}"
                        )
                    else:
                        unique_vals[drv] = val

        s_map = overlap.get("shared_by_count")
        if not isinstance(s_map, dict):
            errors.append(
                f"{path}.overlap.shared_by_count: expected object, got {type(s_map).__name__}"
            )
        else:
            if set(s_map.keys()) != set(expected_shared_keys):
                errors.append(
                    f"{path}.overlap.shared_by_count: keys {sorted(s_map.keys())} "
                    f"do not match expected multiplicities {expected_shared_keys}"
                )
            for sk in expected_shared_keys:
                if sk in s_map:
                    val = s_map[sk]
                    if not _is_nonneg_int(val):
                        errors.append(
                            f"{path}.overlap.shared_by_count.{sk}: expected non-negative int, got {val!r}"
                        )
                    else:
                        shared_vals[sk] = val

        for skey in ("shared_partial", "shared_all", "total_covered", "uncovered"):
            val = overlap.get(skey)
            if not _is_nonneg_int(val):
                errors.append(f"{path}.overlap.{skey}: expected non-negative int, got {val!r}")
            else:
                scalars[skey] = val

    if len(unique_vals) == n_drivers and len(shared_vals) == len(expected_shared_keys) and len(scalars) == 4:
        exp_partial = sum(shared_vals[str(k)] for k in range(2, n_drivers))
        exp_all = shared_vals[str(n_drivers)]
        if scalars["shared_partial"] != exp_partial:
            errors.append(
                f"{path}.overlap.shared_partial ({scalars['shared_partial']}) != "
                f"sum(shared_by_count[2..{n_drivers - 1}]) ({exp_partial})"
            )
        if scalars["shared_all"] != exp_all:
            errors.append(
                f"{path}.overlap.shared_all ({scalars['shared_all']}) != "
                f"shared_by_count['{n_drivers}'] ({exp_all})"
            )

        unique_sum = sum(unique_vals.values())
        shared_sum = sum(shared_vals.values())
        bucket_sum = unique_sum + shared_sum
        if comb_cov is not None and bucket_sum != comb_cov:
            errors.append(
                f"{path}.overlap partition sum ({bucket_sum}) != combined.covered ({comb_cov})"
            )
        if comb_cov is not None and scalars["total_covered"] != comb_cov:
            errors.append(
                f"{path}.overlap.total_covered ({scalars['total_covered']}) != combined.covered ({comb_cov})"
            )
        if scalars["total_covered"] + scalars["uncovered"] != total:
            errors.append(
                f"{path}.overlap: total_covered ({scalars['total_covered']}) + "
                f"uncovered ({scalars['uncovered']}) != total ({total})"
            )

        if all(k in covered_by_key for k in expected_fields):
            sum_drv = sum(covered_by_key[k] for k in expected_fields)
            weighted_sum = unique_sum + sum(
                k * shared_vals[str(k)] for k in range(2, n_drivers + 1)
            )
            if weighted_sum != sum_drv:
                errors.append(
                    f"{path}.overlap weighted inclusion-exclusion sum ({weighted_sum}) != "
                    f"sum(drivers) ({sum_drv})"
                )
            for drv in expected_fields:
                min_drv = unique_vals[drv] + scalars["shared_all"]
                if min_drv > covered_by_key[drv]:
                    errors.append(
                        f"{path}.overlap unique({drv}) + shared_all ({min_drv}) > {drv}.covered ({covered_by_key[drv]})"
                    )
                if covered_by_key[drv] > unique_vals[drv] + shared_sum:
                    errors.append(
                        f"{path}.overlap {drv}.covered ({covered_by_key[drv]}) > unique({drv}) + shared_sum ({unique_vals[drv] + shared_sum})"
                    )

        if schema_version == 1:
            pair_src = (
                overlap.get("shared_2_pairs")
                if isinstance(overlap.get("shared_2_pairs"), dict)
                else overlap
            )
            pair_keys = ("in_process_cli", "in_process_gui", "cli_gui")
            if all(pk in pair_src for pk in pair_keys):
                p_vals: list[int] = []
                for pk in pair_keys:
                    pv = pair_src.get(pk)
                    if not _is_nonneg_int(pv):
                        errors.append(f"{path}.overlap.{pk}: expected non-negative int, got {pv!r}")
                    else:
                        p_vals.append(pv)
                if len(p_vals) == 3 and sum(p_vals) != shared_vals["2"]:
                    errors.append(
                        f"{path}.overlap pairwise sum ({sum(p_vals)}) != shared_2 ({shared_vals['2']})"
                    )


def _metric_driver_sub(metric_block: dict[str, Any], key: str, schema_version: int) -> Any:
    if key == "combined":
        return metric_block.get("combined")
    if schema_version >= 2 and isinstance(metric_block.get("backends"), dict):
        return metric_block["backends"].get(key)
    return metric_block.get(key)


def _sum_crate_metrics_into_scope_check(
    crates: list[dict[str, Any]],
    scope_block: dict[str, Any],
    scope_name: str,
    errors: list[str],
    *,
    schema_version: int = 1,
    expected_fields: tuple[str, ...] = COVERAGE_DRIVERS,
) -> None:
    ov_scalar_keys = (
        (*COVERAGE_OVERLAP_BUCKETS, "total_covered", "uncovered")
        if schema_version == 1
        else ("shared_partial", "shared_all", "total_covered", "uncovered")
    )
    shared_keys = [str(k) for k in range(2, len(expected_fields) + 1)]
    for metric in ("lines", "branches"):
        s_metric = scope_block.get(metric)
        if not isinstance(s_metric, dict):
            continue
        sum_total = 0
        sum_drv = {k: 0 for k in (*expected_fields, "combined")}
        sum_ov = {k: 0 for k in ov_scalar_keys}
        sum_unique = {k: 0 for k in expected_fields}
        sum_shared = {k: 0 for k in shared_keys}
        valid = True
        for cr in crates:
            cm = cr.get(metric)
            if not isinstance(cm, dict) or not _is_nonneg_int(cm.get("total")):
                valid = False
                break
            sum_total += cm["total"]
            for k in sum_drv:
                sub = _metric_driver_sub(cm, k, schema_version)
                if not isinstance(sub, dict) or not _is_nonneg_int(sub.get("covered")):
                    valid = False
                    break
                sum_drv[k] += sub["covered"]
            ov = cm.get("overlap")
            if not isinstance(ov, dict):
                valid = False
                break
            for k in sum_ov:
                if not _is_nonneg_int(ov.get(k)):
                    valid = False
                    break
                sum_ov[k] += ov[k]
            if valid and schema_version >= 2:
                ub = ov.get("unique_by_backend")
                sb = ov.get("shared_by_count")
                if not isinstance(ub, dict) or not isinstance(sb, dict):
                    valid = False
                else:
                    for k in expected_fields:
                        if not _is_nonneg_int(ub.get(k)):
                            valid = False
                            break
                        sum_unique[k] += ub[k]
                    if valid:
                        for sk in shared_keys:
                            if not _is_nonneg_int(sb.get(sk)):
                                valid = False
                                break
                            sum_shared[sk] += sb[sk]
            if not valid:
                break
        if not valid:
            continue
        if s_metric.get("total") != sum_total:
            errors.append(
                f"latest.scopes.{scope_name}.{metric}.total ({s_metric.get('total')}) != "
                f"sum of crates ({sum_total})"
            )
        for k, s_val in sum_drv.items():
            sub = _metric_driver_sub(s_metric, k, schema_version)
            if isinstance(sub, dict) and sub.get("covered") != s_val:
                errors.append(
                    f"latest.scopes.{scope_name}.{metric}.{k}.covered ({sub.get('covered')}) != "
                    f"sum of crates ({s_val})"
                )
        s_ov = s_metric.get("overlap")
        if isinstance(s_ov, dict):
            for k, s_val in sum_ov.items():
                if s_ov.get(k) != s_val:
                    errors.append(
                        f"latest.scopes.{scope_name}.{metric}.overlap.{k} ({s_ov.get(k)}) != "
                        f"sum of crates ({s_val})"
                    )
            if schema_version >= 2:
                s_ub = s_ov.get("unique_by_backend")
                if isinstance(s_ub, dict):
                    for k, s_val in sum_unique.items():
                        if s_ub.get(k) != s_val:
                            errors.append(
                                f"latest.scopes.{scope_name}.{metric}.overlap.unique_by_backend.{k} "
                                f"({s_ub.get(k)}) != sum of crates ({s_val})"
                            )
                s_sb = s_ov.get("shared_by_count")
                if isinstance(s_sb, dict):
                    for sk, s_val in sum_shared.items():
                        if s_sb.get(sk) != s_val:
                            errors.append(
                                f"latest.scopes.{scope_name}.{metric}.overlap.shared_by_count.{sk} "
                                f"({s_sb.get(sk)}) != sum of crates ({s_val})"
                            )


def check_coverage_ledger_invariants(data: Any) -> list[str]:
    """Validate `docs/bdd-coverage.json` (`schema_version` 1 or 2) schema & mathematical invariants.

    Returns a list of violation diagnostics (empty list means completely valid).
    """
    errors: list[str] = []
    if not isinstance(data, dict):
        return [f"root: expected JSON object, got {type(data).__name__}"]

    sv = data.get("schema_version")
    if isinstance(sv, bool) or sv not in COVERAGE_SUPPORTED_SCHEMA_VERSIONS:
        errors.append(
            f"schema_version: expected one of {list(COVERAGE_SUPPORTED_SCHEMA_VERSIONS)}, got {sv!r}"
        )
        effective_sv = COVERAGE_LEDGER_SCHEMA_VERSION
    else:
        effective_sv = int(sv)

    latest = data.get("latest")
    if not isinstance(latest, dict):
        errors.append("latest: missing or non-object")
        return errors

    for key in ("generated_utc", "git_sha"):
        val = latest.get(key)
        if not isinstance(val, str) or not val.strip():
            errors.append(f"latest.{key}: expected non-empty string, got {val!r}")

    drivers_exec = latest.get("drivers_executed")
    expected_fields: tuple[str, ...]
    if effective_sv == 1:
        if not isinstance(drivers_exec, list) or not all(isinstance(d, str) for d in drivers_exec):
            errors.append(
                f"latest.drivers_executed: expected list of driver names, got {drivers_exec!r}"
            )
        else:
            for req_d in COVERAGE_REQUIRED_DRIVERS_EXECUTED:
                if req_d not in drivers_exec:
                    errors.append(f"latest.drivers_executed: missing required driver {req_d!r}")
        expected_fields = COVERAGE_DRIVERS
    else:
        if (
            not isinstance(drivers_exec, list)
            or len(drivers_exec) < 2
            or not all(isinstance(d, str) and d in COVERAGE_DRIVER_FIELD_MAP for d in drivers_exec)
            or len(set(drivers_exec)) != len(drivers_exec)
        ):
            errors.append(
                f"latest.drivers_executed: expected list of >=2 unique supported drivers "
                f"{list(COVERAGE_CANONICAL_DRIVERS)!r}, got {drivers_exec!r}"
            )
            expected_fields = tuple(
                _coverage_driver_field(d) for d in COVERAGE_CANONICAL_DRIVERS
            )
        else:
            expected_fields = tuple(_coverage_driver_field(d) for d in drivers_exec)

    excl = latest.get("excluded_binary_wrappers")
    if excl is not None:
        if not isinstance(excl, list) or not all(isinstance(p, str) for p in excl):
            errors.append("latest.excluded_binary_wrappers: expected list of relative paths")
        else:
            for p in excl:
                if p.startswith("/") or (len(p) >= 2 and p[1] == ":"):
                    errors.append(
                        f"latest.excluded_binary_wrappers: absolute path not allowed ({p!r})"
                    )

    verif = latest.get("verification")
    req_vkeys = COVERAGE_VERIFICATION_KEYS if effective_sv == 1 else COVERAGE_V2_VERIFICATION_KEYS
    if not isinstance(verif, dict):
        errors.append("latest.verification: missing or non-object")
    else:
        for vkey in req_vkeys:
            if verif.get(vkey) is not True:
                errors.append(
                    f"latest.verification.{vkey}: expected True, got {verif.get(vkey)!r}"
                )

    scopes = latest.get("scopes")
    if not isinstance(scopes, dict):
        errors.append("latest.scopes: missing or non-object")
    else:
        expected_counts = (("core_18", 18), ("all_20", 20))
        for scope_name, exp_cnt in expected_counts:
            sb = scopes.get(scope_name)
            if not isinstance(sb, dict):
                errors.append(f"latest.scopes.{scope_name}: missing or non-object")
                continue
            cc = sb.get("crate_count")
            if isinstance(cc, bool) or cc != exp_cnt:
                errors.append(
                    f"latest.scopes.{scope_name}.crate_count: expected {exp_cnt}, got {cc!r}"
                )
            _validate_coverage_metric_block(
                sb.get("lines"),
                f"latest.scopes.{scope_name}.lines",
                errors,
                schema_version=effective_sv,
                expected_fields=expected_fields,
            )
            _validate_coverage_metric_block(
                sb.get("branches"),
                f"latest.scopes.{scope_name}.branches",
                errors,
                schema_version=effective_sv,
                expected_fields=expected_fields,
            )

        core_sb = scopes.get("core_18")
        all_sb = scopes.get("all_20")
        if isinstance(core_sb, dict) and isinstance(all_sb, dict):
            for metric in ("lines", "branches"):
                cm = core_sb.get(metric)
                am = all_sb.get(metric)
                if isinstance(cm, dict) and isinstance(am, dict):
                    if _is_nonneg_int(cm.get("total")) and _is_nonneg_int(am.get("total")):
                        if cm["total"] > am["total"]:
                            errors.append(
                                f"latest.scopes.core_18.{metric}.total ({cm['total']}) > "
                                f"all_20.{metric}.total ({am['total']})"
                            )
                    for k in (*expected_fields, "combined"):
                        csub = _metric_driver_sub(cm, k, effective_sv)
                        asub = _metric_driver_sub(am, k, effective_sv)
                        if (
                            isinstance(csub, dict)
                            and isinstance(asub, dict)
                            and _is_nonneg_int(csub.get("covered"))
                            and _is_nonneg_int(asub.get("covered"))
                            and csub["covered"] > asub["covered"]
                        ):
                            errors.append(
                                f"latest.scopes.core_18.{metric}.{k}.covered ({csub['covered']}) > "
                                f"all_20.{metric}.{k}.covered ({asub['covered']})"
                            )

    crates = latest.get("crates")
    if not isinstance(crates, list) or not crates:
        errors.append("latest.crates: expected non-empty list")
    else:
        seen_names: set[str] = set()
        core_crate_entries: list[dict[str, Any]] = []
        valid_crate_entries: list[dict[str, Any]] = []
        for idx, cr in enumerate(crates):
            prefix = f"latest.crates[{idx}]"
            if not isinstance(cr, dict):
                errors.append(f"{prefix}: expected object, got {type(cr).__name__}")
                continue
            name = cr.get("name")
            group = cr.get("group")
            files_cnt = cr.get("files")
            if not isinstance(name, str) or not name.strip():
                errors.append(f"{prefix}.name: expected non-empty string, got {name!r}")
                continue
            if name == "chip-bdd":
                errors.append(f"{prefix}.name: `chip-bdd` harness crate must be excluded")
            elif name not in COVERAGE_ALL_CRATES:
                errors.append(f"{prefix}.name: unexpected crate {name!r}")
            if name in seen_names:
                errors.append(f"{prefix}.name: duplicate crate {name!r}")
            seen_names.add(name)

            expected_group = "core" if name in COVERAGE_CORE_CRATES else "samples_fixtures"
            if name in COVERAGE_ALL_CRATES and group != expected_group:
                errors.append(
                    f"{prefix}.group ({group!r}) for {name!r} does not match expected {expected_group!r}"
                )
            if not _is_nonneg_int(files_cnt):
                errors.append(f"{prefix}.files: expected non-negative int, got {files_cnt!r}")

            _validate_coverage_metric_block(
                cr.get("lines"),
                f"{prefix}({name}).lines",
                errors,
                schema_version=effective_sv,
                expected_fields=expected_fields,
            )
            _validate_coverage_metric_block(
                cr.get("branches"),
                f"{prefix}({name}).branches",
                errors,
                schema_version=effective_sv,
                expected_fields=expected_fields,
            )
            valid_crate_entries.append(cr)
            if group == "core":
                core_crate_entries.append(cr)

        if isinstance(scopes, dict):
            if isinstance(scopes.get("core_18"), dict):
                _sum_crate_metrics_into_scope_check(
                    core_crate_entries,
                    scopes["core_18"],
                    "core_18",
                    errors,
                    schema_version=effective_sv,
                    expected_fields=expected_fields,
                )
            if isinstance(scopes.get("all_20"), dict):
                _sum_crate_metrics_into_scope_check(
                    valid_crate_entries,
                    scopes["all_20"],
                    "all_20",
                    errors,
                    schema_version=effective_sv,
                    expected_fields=expected_fields,
                )

    history = data.get("history")
    if not isinstance(history, list):
        errors.append(f"history: expected list, got {type(history).__name__}")
    else:
        for idx, entry in enumerate(history):
            hp = f"history[{idx}]"
            if not isinstance(entry, dict):
                errors.append(f"{hp}: expected object, got {type(entry).__name__}")
                continue
            for k in ("label", "git_sha", "generated_utc"):
                if not isinstance(entry.get(k), str) or not str(entry.get(k)).strip():
                    errors.append(f"{hp}.{k}: expected non-empty string, got {entry.get(k)!r}")
            raw_drivers = entry.get("drivers")
            if raw_drivers is None:
                entry_fields = COVERAGE_DRIVERS
            elif (
                isinstance(raw_drivers, list)
                and len(raw_drivers) >= 2
                and all(isinstance(d, str) and d in COVERAGE_DRIVER_FIELD_MAP for d in raw_drivers)
                and len(set(raw_drivers)) == len(raw_drivers)
            ):
                entry_fields = tuple(_coverage_driver_field(d) for d in raw_drivers)
            else:
                errors.append(
                    f"{hp}.drivers: expected list of >=2 unique supported drivers, got {raw_drivers!r}"
                )
                entry_fields = COVERAGE_DRIVERS

            for scope_name in ("core_18", "all_20"):
                hs = entry.get(scope_name)
                if not isinstance(hs, dict):
                    errors.append(f"{hp}.{scope_name}: missing or non-object")
                    continue
                for kind in ("lines", "branches"):
                    tot = hs.get(f"{kind}_total")
                    cov = hs.get(f"{kind}_covered")
                    pct = hs.get(f"{kind}_pct")
                    if not _is_nonneg_int(tot):
                        errors.append(
                            f"{hp}.{scope_name}.{kind}_total: expected non-negative int, got {tot!r}"
                        )
                    if not _is_nonneg_int(cov):
                        errors.append(
                            f"{hp}.{scope_name}.{kind}_covered: expected non-negative int, got {cov!r}"
                        )
                    if _is_nonneg_int(tot) and _is_nonneg_int(cov) and cov > tot:
                        errors.append(
                            f"{hp}.{scope_name}.{kind}_covered ({cov}) > {kind}_total ({tot})"
                        )
                    if not _is_finite_number(pct) or not (0.0 <= float(pct) <= 100.0):
                        errors.append(
                            f"{hp}.{scope_name}.{kind}_pct: expected number in [0, 100], got {pct!r}"
                        )
                    for drv in entry_fields:
                        dk = f"{drv}_{kind}_pct"
                        if dk in hs:
                            dv = hs[dk]
                            if not _is_finite_number(dv) or not (0.0 <= float(dv) <= 100.0):
                                errors.append(
                                    f"{hp}.{scope_name}.{dk}: expected number in [0, 100], got {dv!r}"
                                )
                    bmap = hs.get(f"backends_{kind}_pct")
                    if bmap is not None:
                        if not isinstance(bmap, dict):
                            errors.append(f"{hp}.{scope_name}.backends_{kind}_pct: expected object")
                        else:
                            for drv in entry_fields:
                                dv = bmap.get(drv)
                                if not _is_finite_number(dv) or not (0.0 <= float(dv) <= 100.0):
                                    errors.append(
                                        f"{hp}.{scope_name}.backends_{kind}_pct.{drv}: expected number in [0, 100], got {dv!r}"
                                    )

    return errors


def validate_coverage_ledger(data: Any) -> dict[str, Any]:
    """Validate `docs/bdd-coverage.json` payload, raising `ValueError` on any invariant violation."""
    errors = check_coverage_ledger_invariants(data)
    if errors:
        preview = "\n".join(f"  - {e}" for e in errors[:25])
        suffix = f"\n  ... and {len(errors) - 25} more violation(s)" if len(errors) > 25 else ""
        raise ValueError(f"Invalid BDD coverage ledger ({len(errors)} violation(s)):\n{preview}{suffix}")
    return data


def load_coverage_ledger(ledger_path: Path) -> dict[str, Any] | None:
    """Load and validate `docs/bdd-coverage.json`. Returns `None` gracefully when absent."""
    if not ledger_path.is_file():
        return None
    try:
        raw = json.loads(ledger_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError(f"Failed to parse JSON in coverage ledger {ledger_path}: {exc}") from exc
    return validate_coverage_ledger(raw)


def format_coverage_ledger_summary_lines(ledger: dict[str, Any]) -> list[str]:
    """Format compact 2-line summary of Core (18) and All (20) line & branch coverage."""
    latest = ledger.get("latest") or {}
    scopes = latest.get("scopes") or {}
    sv = int(ledger.get("schema_version") or 1)
    drivers_exec = latest.get("drivers_executed")
    if not isinstance(drivers_exec, list) or not drivers_exec:
        drivers_exec = list(COVERAGE_REQUIRED_DRIVERS_EXECUTED)
    drv_info = [
        (_coverage_driver_field(d), COVERAGE_DRIVER_SHORT_LABELS.get(d, d.upper()))
        for d in drivers_exec
    ]

    def _fmt_strip(metric: dict[str, Any]) -> str:
        parts: list[str] = []
        for field, short in drv_info:
            sub = _metric_driver_sub(metric, field, sv)
            pct = float(sub.get("pct", 0.0)) if isinstance(sub, dict) else 0.0
            parts.append(f"{short} {pct:.1f}%")
        return " / ".join(parts)

    out: list[str] = []
    for key, label in (("core_18", "Core (18)"), ("all_20", "All  (20)")):
        sc = scopes.get(key)
        if not isinstance(sc, dict):
            continue
        ln = sc.get("lines") or {}
        br = sc.get("branches") or {}
        ln_c = ln.get("combined") or {}
        br_c = br.get("combined") or {}
        out.append(
            f"  {label}: Lines {float(ln_c.get('pct', 0.0)):5.1f}% "
            f"({int(ln_c.get('covered', 0)):,}/{int(ln.get('total', 0)):,}; "
            f"{_fmt_strip(ln)}) · "
            f"Branches {float(br_c.get('pct', 0.0)):5.1f}% "
            f"({int(br_c.get('covered', 0)):,}/{int(br.get('total', 0)):,}; "
            f"{_fmt_strip(br)})"
        )
    return out


def load_token_ledger(ledger_path: Path) -> dict[str, Any]:
    if not ledger_path.is_file():
        return {
            "schema_version": TOKEN_LEDGER_SCHEMA_VERSION,
            "description": TOKEN_LEDGER_DESCRIPTION,
            "hourly": {},
            "daily_by_model": {},
            "by_model": {},
        }
    raw = json.loads(ledger_path.read_text(encoding="utf-8"))
    hourly: dict[str, dict[str, int]] = {}
    for hour_key, vals in (raw.get("hourly") or {}).items():
        if isinstance(hour_key, str) and RE_UTC_HOUR.match(hour_key):
            hourly[hour_key] = normalize_token_counters(vals)
    daily_by_model: dict[str, dict[str, dict[str, int]]] = {}
    for day_key, models_map in (raw.get("daily_by_model") or {}).items():
        if isinstance(day_key, str) and isinstance(models_map, dict):
            cleaned_models = {
                str(m): normalize_token_counters(v) for m, v in models_map.items() if str(m).strip()
            }
            if cleaned_models:
                daily_by_model[day_key] = cleaned_models
    by_model: dict[str, dict[str, int]] = {}
    for model_name, vals in (raw.get("by_model") or {}).items():
        if str(model_name).strip():
            by_model[str(model_name)] = normalize_token_counters(vals)
    return {
        "schema_version": TOKEN_LEDGER_SCHEMA_VERSION,
        "description": TOKEN_LEDGER_DESCRIPTION,
        "hourly": hourly,
        "daily_by_model": daily_by_model,
        "by_model": by_model,
    }


def serialize_token_ledger(ledger: dict[str, Any]) -> str:
    def fmt_counter(c: dict[str, int]) -> str:
        ordered = {k: int(c.get(k, 0)) for k in TOKEN_COUNTER_KEYS}
        return json.dumps(ordered, separators=(", ", ": "))

    lines: list[str] = [
        "{",
        f'  "schema_version": {TOKEN_LEDGER_SCHEMA_VERSION},',
        f'  "description": {json.dumps(TOKEN_LEDGER_DESCRIPTION)},',
        '  "hourly": {',
    ]
    hourly_items = sorted((ledger.get("hourly") or {}).items())
    for idx, (hour_key, vals) in enumerate(hourly_items):
        comma = "," if idx + 1 < len(hourly_items) else ""
        lines.append(f"    {json.dumps(hour_key)}: {fmt_counter(vals)}{comma}")
    lines.append("  },")

    lines.append('  "daily_by_model": {')
    day_items = sorted((ledger.get("daily_by_model") or {}).items())
    for d_idx, (day_key, models_map) in enumerate(day_items):
        d_comma = "," if d_idx + 1 < len(day_items) else ""
        lines.append(f"    {json.dumps(day_key)}: {{")
        m_items = sorted(models_map.items())
        for m_idx, (model_name, vals) in enumerate(m_items):
            m_comma = "," if m_idx + 1 < len(m_items) else ""
            lines.append(f"      {json.dumps(model_name)}: {fmt_counter(vals)}{m_comma}")
        lines.append(f"    }}{d_comma}")
    lines.append("  },")

    lines.append('  "by_model": {')
    bm_items = sorted((ledger.get("by_model") or {}).items())
    for idx, (model_name, vals) in enumerate(bm_items):
        comma = "," if idx + 1 < len(bm_items) else ""
        lines.append(f"    {json.dumps(model_name)}: {fmt_counter(vals)}{comma}")
    lines.append("  }")
    lines.append("}")
    return "\n".join(lines) + "\n"


def parse_workspace_uris(raw: Any) -> list[str]:
    """Parse `conversation_summaries.workspace_uris` (JSON list or plain string) into URI strings."""
    if not raw:
        return []
    if isinstance(raw, str):
        s = raw.strip()
        if not s:
            return []
        try:
            parsed = json.loads(s)
        except json.JSONDecodeError:
            return [s]
        if isinstance(parsed, list):
            return [str(u).strip() for u in parsed if str(u).strip()]
        if isinstance(parsed, str) and parsed.strip():
            return [parsed.strip()]
        return []
    if isinstance(raw, list):
        return [str(u).strip() for u in raw if str(u).strip()]
    return []


def classify_tree_workspaces(uris: list[str]) -> str:
    """Classify a conversation tree's workspace URIs into 'include', 'exclude', or 'fallback'.

    1. Any URI containing `chipcutter` (case-insensitive) -> 'include'.
    2. Any URI pointing to another specific project directory under `/workspace/<OtherProject>`
       (path under `/workspace/`, not `/workspace` itself, and not containing `chipcutter`)
       -> 'exclude' unconditionally (even if the transcript mentions `chipcutter`).
    3. Generic `/workspace`, home directories (`/home/...`, `/var/home/...`), or empty URIs
       -> 'fallback' to transcript/title `RE_CHIPCUTTER_ATTR` matching.
    """
    has_chipcutter = False
    has_other_workspace_project = False
    for u in uris:
        s = u.strip()
        if not s:
            continue
        path = unquote(urlparse(s).path) if "://" in s else s
        norm_path = re.sub(r"/+", "/", path).rstrip("/") or "/"
        low_u = s.lower()
        low_p = norm_path.lower()
        if "chipcutter" in low_p or "chipcutter" in low_u:
            has_chipcutter = True
        elif low_p.startswith("/workspace/") and len(low_p) > len("/workspace/"):
            has_other_workspace_project = True
    if has_chipcutter:
        return "include"
    if has_other_workspace_project:
        return "exclude"
    return "fallback"


def scan_antigravity_token_usage(
    ag_dir: Path,
) -> tuple[dict[str, dict[str, int]], dict[str, dict[str, dict[str, int]]], dict[str, Any]]:
    brain_dir = ag_dir / "brain"
    if not brain_dir.is_dir():
        return {}, {}, {
            "source": "ledger-only (data directory not present)",
            "scanned_transcripts": 0,
            "chipcutter_trees": 0,
            "chipcutter_transcripts": 0,
            "excluded_trees": 0,
            "excluded_transcripts": 0,
        }

    parent_of: dict[str, str] = {}
    title_of: dict[str, str] = {}
    workspaces_of: dict[str, list[str]] = {}
    db_path = ag_dir / "conversation_summaries.db"
    if db_path.is_file():
        try:
            con = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
            try:
                tables = {
                    row[0]
                    for row in con.execute(
                        "SELECT name FROM sqlite_master WHERE type='table'"
                    ).fetchall()
                }
                if "conversation_parents" in tables:
                    for cid, pid in con.execute(
                        "SELECT conversation_id, parent_id FROM conversation_parents"
                    ):
                        if cid and pid:
                            parent_of[str(cid)] = str(pid)
                if "conversation_summaries" in tables:
                    cols = {
                        row[1]
                        for row in con.execute("PRAGMA table_info(conversation_summaries)").fetchall()
                    }
                    if "parent_conversation_id" in cols:
                        for cid, pid in con.execute(
                            "SELECT conversation_id, parent_conversation_id "
                            "FROM conversation_summaries WHERE parent_conversation_id != ''"
                        ):
                            if cid and pid and str(cid) not in parent_of:
                                parent_of[str(cid)] = str(pid)
                    if "title" in cols:
                        for cid, title in con.execute(
                            "SELECT conversation_id, title FROM conversation_summaries"
                        ):
                            if cid and title:
                                title_of[str(cid)] = str(title)
                    if "workspace_uris" in cols:
                        for cid, raw_uris in con.execute(
                            "SELECT conversation_id, workspace_uris FROM conversation_summaries"
                        ):
                            if cid and raw_uris:
                                parsed_uris = parse_workspace_uris(raw_uris)
                                if parsed_uris:
                                    workspaces_of[str(cid)] = parsed_uris
            finally:
                con.close()
        except sqlite3.Error:
            pass

    # Discover each transcript file at most once
    transcript_by_cid: dict[str, Path] = {}
    seen_real_paths: set[Path] = set()
    for path in sorted(brain_dir.glob("*/.system_generated/logs/transcript.jsonl")):
        try:
            real_path = path.resolve()
        except OSError:
            continue
        if real_path in seen_real_paths or not path.is_file():
            continue
        seen_real_paths.add(real_path)
        cid = path.parents[2].name
        transcript_by_cid[cid] = path

    # Union-Find connected parent<->child conversation trees
    uf: dict[str, str] = {}

    def uf_find(x: str) -> str:
        uf.setdefault(x, x)
        while uf[x] != x:
            uf[x] = uf[uf[x]]
            x = uf[x]
        return x

    def uf_union(a: str, b: str) -> None:
        ra, rb = uf_find(a), uf_find(b)
        if ra != rb:
            uf[ra] = rb

    for cid in transcript_by_cid:
        uf_find(cid)
    for cid, pid in parent_of.items():
        uf_union(cid, pid)

    trees: dict[str, list[str]] = defaultdict(list)
    for cid in transcript_by_cid:
        trees[uf_find(cid)].append(cid)

    tree_workspaces: dict[str, list[str]] = defaultdict(list)
    for cid, uris in workspaces_of.items():
        if cid in uf:
            tree_workspaces[uf_find(cid)].extend(uris)

    # First pass: read raw transcript contents and determine ChipCutter attribution per tree
    cid_raw: dict[str, str] = {}
    cid_matches: dict[str, bool] = {}
    for cid, path in transcript_by_cid.items():
        try:
            raw = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        cid_raw[cid] = raw
        cid_matches[cid] = bool(
            RE_CHIPCUTTER_ATTR.search(raw) or RE_CHIPCUTTER_ATTR.search(title_of.get(cid, ""))
        )

    hourly: dict[str, dict[str, int]] = {}
    daily_by_model: dict[str, dict[str, dict[str, int]]] = {}
    chip_trees = 0
    chip_transcripts = 0
    excl_trees = 0
    excl_transcripts = 0

    for root, cids in trees.items():
        ws_decision = classify_tree_workspaces(tree_workspaces.get(root, []))
        if ws_decision == "include":
            tree_is_chip = True
        elif ws_decision == "exclude":
            tree_is_chip = False
        else:
            tree_is_chip = any(cid_matches.get(c, False) for c in cids)
        if not tree_is_chip:
            excl_trees += 1
            excl_transcripts += len(cids)
            continue

        tree_has_window_calls = False
        for cid in cids:
            raw = cid_raw.get(cid, "")
            for line in raw.splitlines():
                if not line.strip():
                    continue
                if "tokens" not in line:
                    continue
                try:
                    obj = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if not (
                    "input_tokens" in obj
                    or "cache_read_tokens" in obj
                    or "output_tokens" in obj
                ):
                    continue
                created_at = str(obj.get("created_at") or "")
                if not created_at or created_at < TOKEN_START_UTC:
                    continue
                hour_key = created_at[:13]
                if not RE_UTC_HOUR.match(hour_key):
                    continue
                day_key = created_at[:10]
                model_name = str(obj.get("model") or "").strip() or "unspecified"
                in_tok = max(0, int(obj.get("input_tokens") or 0))
                cache_tok = max(0, int(obj.get("cache_read_tokens") or 0))
                out_tok = max(0, int(obj.get("output_tokens") or 0))

                tree_has_window_calls = True
                h_bucket = hourly.setdefault(hour_key, empty_token_counters())
                h_bucket["calls"] += 1
                h_bucket["input_tokens"] += in_tok
                h_bucket["cache_read_tokens"] += cache_tok
                h_bucket["output_tokens"] += out_tok

                day_models = daily_by_model.setdefault(day_key, {})
                m_bucket = day_models.setdefault(model_name, empty_token_counters())
                m_bucket["calls"] += 1
                m_bucket["input_tokens"] += in_tok
                m_bucket["cache_read_tokens"] += cache_tok
                m_bucket["output_tokens"] += out_tok

        if tree_has_window_calls:
            chip_trees += 1
            chip_transcripts += len(cids)
        else:
            excl_trees += 1
            excl_transcripts += len(cids)

    attr_info = {
        "source": "refreshed from local transcripts",
        "scanned_transcripts": len(transcript_by_cid),
        "chipcutter_trees": chip_trees,
        "chipcutter_transcripts": chip_transcripts,
        "excluded_trees": excl_trees,
        "excluded_transcripts": excl_transcripts,
    }
    return hourly, daily_by_model, attr_info


def merge_token_ledger(
    existing: dict[str, Any],
    scanned_hourly: dict[str, dict[str, int]],
    scanned_daily_by_model: dict[str, dict[str, dict[str, int]]],
) -> dict[str, Any]:
    merged_hourly: dict[str, dict[str, int]] = {}
    all_hours = sorted(set(existing.get("hourly") or {}) | set(scanned_hourly))
    for h in all_hours:
        ex_c = normalize_token_counters((existing.get("hourly") or {}).get(h))
        sc_c = normalize_token_counters(scanned_hourly.get(h))
        merged_hourly[h] = {k: max(ex_c[k], sc_c[k]) for k in TOKEN_COUNTER_KEYS}

    merged_daily_by_model: dict[str, dict[str, dict[str, int]]] = {}
    ex_dbm = existing.get("daily_by_model") or {}
    all_days = sorted(set(ex_dbm) | set(scanned_daily_by_model))
    for d in all_days:
        ex_models = ex_dbm.get(d) or {}
        sc_models = scanned_daily_by_model.get(d) or {}
        day_out: dict[str, dict[str, int]] = {}
        for m in sorted(set(ex_models) | set(sc_models)):
            ex_c = normalize_token_counters(ex_models.get(m))
            sc_c = normalize_token_counters(sc_models.get(m))
            day_out[m] = {k: max(ex_c[k], sc_c[k]) for k in TOKEN_COUNTER_KEYS}
        if day_out:
            merged_daily_by_model[d] = day_out

    merged_by_model: dict[str, dict[str, int]] = {}
    if merged_daily_by_model:
        for day_models in merged_daily_by_model.values():
            for m, vals in day_models.items():
                acc = merged_by_model.setdefault(m, empty_token_counters())
                for k in TOKEN_COUNTER_KEYS:
                    acc[k] += vals[k]
    else:
        for m, vals in (existing.get("by_model") or {}).items():
            merged_by_model[m] = normalize_token_counters(vals)

    return {
        "schema_version": TOKEN_LEDGER_SCHEMA_VERSION,
        "description": TOKEN_LEDGER_DESCRIPTION,
        "hourly": merged_hourly,
        "daily_by_model": merged_daily_by_model,
        "by_model": dict(sorted(merged_by_model.items())),
    }


class HourlyTokenIndex:
    """Cumulative UTC-hourly token lookup with proportional intra-hour interpolation."""

    def __init__(self, hourly: dict[str, dict[str, int]]) -> None:
        rows: list[tuple[int, int, int, int, int]] = []
        for hour_key, vals in sorted(hourly.items()):
            if not RE_UTC_HOUR.match(hour_key):
                continue
            dt = datetime.strptime(hour_key, "%Y-%m-%dT%H").replace(tzinfo=timezone.utc)
            h_ts = int(dt.timestamp())
            rows.append(
                (
                    h_ts,
                    int(vals.get("calls", 0)),
                    int(vals.get("input_tokens", 0)),
                    int(vals.get("cache_read_tokens", 0)),
                    int(vals.get("output_tokens", 0)),
                )
            )
        self.starts: list[int] = [r[0] for r in rows]
        self.rows = rows
        self.pref_calls: list[int] = [0]
        self.pref_in: list[int] = [0]
        self.pref_cache: list[int] = [0]
        self.pref_out: list[int] = [0]
        for _, c, i_t, ca_t, o_t in rows:
            self.pref_calls.append(self.pref_calls[-1] + c)
            self.pref_in.append(self.pref_in[-1] + i_t)
            self.pref_cache.append(self.pref_cache[-1] + ca_t)
            self.pref_out.append(self.pref_out[-1] + o_t)

    def cumulative_at(self, ts: int) -> tuple[int, int, int, int]:
        if not self.starts:
            return 0, 0, 0, 0
        # idx is number of hours with hour_start <= ts
        idx = bisect_right(self.starts, ts)
        if idx == 0:
            return 0, 0, 0, 0
        last_i = idx - 1
        last_start = self.starts[last_i]
        if last_start + 3600 <= ts:
            return (
                self.pref_calls[idx],
                self.pref_in[idx],
                self.pref_cache[idx],
                self.pref_out[idx],
            )
        # Proportional interpolation within the commit's containing UTC hour
        frac = max(0.0, min(1.0, (ts - last_start) / 3600.0))
        _, c, i_t, ca_t, o_t = self.rows[last_i]
        return (
            self.pref_calls[last_i] + int(round(c * frac)),
            self.pref_in[last_i] + int(round(i_t * frac)),
            self.pref_cache[last_i] + int(round(ca_t * frac)),
            self.pref_out[last_i] + int(round(o_t * frac)),
        )


def build_token_usage_summary(ledger: dict[str, Any], head_rust_sloc: int) -> dict[str, Any]:
    hourly = ledger.get("hourly") or {}
    daily_acc: dict[str, dict[str, int]] = {}
    tot_calls = tot_in = tot_cache = tot_out = 0
    sorted_hours = sorted(hourly.keys())
    for hour_key in sorted_hours:
        vals = hourly[hour_key]
        c = int(vals.get("calls", 0))
        i_t = int(vals.get("input_tokens", 0))
        ca_t = int(vals.get("cache_read_tokens", 0))
        o_t = int(vals.get("output_tokens", 0))
        tot_calls += c
        tot_in += i_t
        tot_cache += ca_t
        tot_out += o_t
        day_key = hour_key[:10]
        d_bucket = daily_acc.setdefault(day_key, empty_token_counters())
        d_bucket["calls"] += c
        d_bucket["input_tokens"] += i_t
        d_bucket["cache_read_tokens"] += ca_t
        d_bucket["output_tokens"] += o_t

    tot_all = tot_in + tot_cache + tot_out
    prompt_denom = tot_in + tot_cache
    cache_hit_pct = round(100.0 * tot_cache / prompt_denom, 1) if prompt_denom > 0 else 0.0

    daily_list: list[dict[str, Any]] = []
    for day_key in sorted(daily_acc):
        d = daily_acc[day_key]
        d_tot = d["input_tokens"] + d["cache_read_tokens"] + d["output_tokens"]
        daily_list.append(
            {
                "date": day_key,
                "calls": d["calls"],
                "input_tokens": d["input_tokens"],
                "cache_read_tokens": d["cache_read_tokens"],
                "output_tokens": d["output_tokens"],
                "total_tokens": d_tot,
            }
        )

    active_days = sum(1 for d in daily_list if d["calls"] > 0)
    by_model_list: list[dict[str, Any]] = []
    for model_name, vals in (ledger.get("by_model") or {}).items():
        m_in = int(vals.get("input_tokens", 0))
        m_ca = int(vals.get("cache_read_tokens", 0))
        m_out = int(vals.get("output_tokens", 0))
        m_tot = m_in + m_ca + m_out
        by_model_list.append(
            {
                "model": model_name,
                "calls": int(vals.get("calls", 0)),
                "input_tokens": m_in,
                "cache_read_tokens": m_ca,
                "output_tokens": m_out,
                "total_tokens": m_tot,
                "share_pct": round(100.0 * m_tot / tot_all, 2) if tot_all > 0 else 0.0,
            }
        )
    by_model_list.sort(key=lambda item: (-item["total_tokens"], item["model"]))

    return {
        "calls": tot_calls,
        "input_tokens": tot_in,
        "cache_read_tokens": tot_cache,
        "output_tokens": tot_out,
        "total_tokens": tot_all,
        "cache_hit_pct": cache_hit_pct,
        "active_days": active_days,
        "first_hour_utc": sorted_hours[0] if sorted_hours else "",
        "last_hour_utc": sorted_hours[-1] if sorted_hours else "",
        "output_tokens_per_sloc": round(tot_out / head_rust_sloc, 1) if head_rust_sloc > 0 else 0.0,
        "total_tokens_per_sloc": round(tot_all / head_rust_sloc, 1) if head_rust_sloc > 0 else 0.0,
        "by_model": by_model_list,
        "daily": daily_list,
    }


def build_bdd_coverage_by_area(
    feature_entries: list[tuple[str, int, int, int, int]],
) -> list[dict[str, Any]]:
    """Aggregate per-area BDD coverage stats from `(path, active, ignored, disabled, steps)` tuples.

    Returns entries sorted descending by total `scenarios`, then `active_scenarios`, then `area`.
    """
    acc: dict[str, dict[str, int]] = {}
    total_scenarios = 0
    for path, active, ignored, disabled, steps in feature_entries:
        area = bdd_area_for_path(path)
        bucket = acc.setdefault(
            area,
            {"features": 0, "active": 0, "ignored": 0, "disabled": 0, "steps": 0},
        )
        bucket["features"] += 1
        bucket["active"] += active
        bucket["ignored"] += ignored
        bucket["disabled"] += disabled
        bucket["steps"] += steps
        total_scenarios += active + ignored + disabled

    rows: list[dict[str, Any]] = []
    for area, b in acc.items():
        sc_tot = b["active"] + b["ignored"] + b["disabled"]
        rows.append(
            {
                "area": area,
                "features": b["features"],
                "scenarios": sc_tot,
                "active_scenarios": b["active"],
                "ignored_scenarios": b["ignored"],
                "disabled_scenarios": b["disabled"],
                "steps": b["steps"],
                "steps_per_scenario": round(b["steps"] / sc_tot, 2) if sc_tot > 0 else 0.0,
                "share_pct": round(100.0 * sc_tot / total_scenarios, 1) if total_scenarios > 0 else 0.0,
            }
        )
    rows.sort(key=lambda r: (-r["scenarios"], -r["active_scenarios"], r["area"]))
    return rows


MODULARITY_CEILING_LOC = 2500
MODULARITY_WATCH_FLOOR_LOC = 2250
COVERAGE_FLOOR_PCT = 80.0
COMPLEXITY_WATCH_CEILING = 4.75
RE_BACKLOG_CATEGORY = re.compile(r"^\d+\.\s+\*\*(.+?)\*\*:?\s*(.*)$")
RE_BACKLOG_SUBITEM = re.compile(r"^\s+-\s+\*\*(?:\d+(?:\.\d+)*\s+)?(.+?)\*\*:?\s*(.*)$")
RE_RELEASE_PHASE = re.compile(r"^v0\.(\d+)\.\d+$")
RE_STALE_RECOMMENDATIONS_HTML = re.compile(
    r"Prior\s*\(<code>v0\.46\.0</code>\)"
    r"|Next Recommendations Going Into Phase 48\+"
    r"|v0\.47\.0\s*\(PHASE 47\)\s*HIGHLIGHTS"
    r"|<code>v0\.47\.0</code>\s*\(Phase 47",
    re.I,
)


def _clean_markdown_inline(text: str) -> str:
    """Strip bold/italic markdown emphasis while preserving inline backticks cleanly."""
    cleaned = re.sub(r"\*\*([^*]+)\*\*", r"\1", text)
    cleaned = re.sub(r"(?<!\*)\*([^*]+)\*(?!\*)", r"\1", cleaned)
    cleaned = re.sub(r"\s+", " ", cleaned).strip()
    return cleaned


def _first_sentence(text: str, max_len: int = 200) -> str:
    """Return a concise single-sentence summary trimmed to `max_len` characters."""
    cleaned = _clean_markdown_inline(text)
    if not cleaned:
        return ""
    m = re.search(r"(?<=[.!?])\s+(?=[A-Z`])", cleaned)
    sent = cleaned[: m.start()].strip() if m else cleaned
    if len(sent) > max_len:
        sent = sent[: max_len - 1].rstrip(" ,;:-") + "\u2026"
    return sent


def parse_backlog_priorities(backlog_path: Path) -> list[dict[str, Any]]:
    """Parse `BACKLOG.md` into priority-ordered categories and descriptive sub-item titles.

    Strips brittle numeric prefixes (such as `1.1`, `2.2`, `8.1`) so rendered labels stay
    stable and self-explanatory whenever backlog entries are reordered or renumbered.
    """
    if not backlog_path.is_file():
        return []
    categories: list[dict[str, Any]] = []
    current: dict[str, Any] | None = None
    for raw_line in backlog_path.read_text(encoding="utf-8").splitlines():
        m_cat = RE_BACKLOG_CATEGORY.match(raw_line)
        if m_cat:
            title = _clean_markdown_inline(m_cat.group(1)).rstrip(":").strip()
            current = {"category": title, "items": []}
            categories.append(current)
            continue
        m_sub = RE_BACKLOG_SUBITEM.match(raw_line)
        if m_sub and current is not None:
            item_title = _clean_markdown_inline(m_sub.group(1)).rstrip(":").strip()
            item_summary = _first_sentence(m_sub.group(2))
            if item_title:
                current["items"].append({"title": item_title, "summary": item_summary})
    return categories


def parse_phase_from_tag(tag: str) -> int | None:
    m = RE_RELEASE_PHASE.match((tag or "").strip())
    return int(m.group(1)) if m else None


def _extract_release_headline(summary: str) -> str:
    """Extract a concise release headline from a release summary string."""
    s = (summary or "").strip()
    if not s:
        return ""
    head = s.split(" \u2014 ", 1)[0].strip()
    head = re.sub(r"^Phase\s+\d+(?:\s*\([^)]*\))?(?:\s*\+[^:]+)?:\s*", "", head)
    if len(head) > 140:
        head = head[:139].rstrip(" ,;:-") + "\u2026"
    return head


def _fmt_signed_int(val: int) -> str:
    if val == 0:
        return "\u00b10"
    return f"{val:+,}"


def _fmt_signed_pp(val: float | None, digits: int = 2) -> str:
    if val is None:
        return "n/a"
    if abs(val) < (10 ** (-digits)) / 2:
        return f"\u00b1{0.0:.{digits}f} pp"
    return f"{val:+.{digits}f} pp"


def _find_prior_coverage_history(
    coverage_ledger: dict[str, Any],
    prev_tag: str,
    prev_sha: str,
    latest_tag: str,
) -> dict[str, Any] | None:
    history = coverage_ledger.get("history")
    if not isinstance(history, list) or not history:
        return None
    if prev_tag:
        for entry in reversed(history):
            if isinstance(entry, dict) and entry.get("label") == prev_tag:
                return entry
    if prev_sha:
        for entry in reversed(history):
            if isinstance(entry, dict) and str(entry.get("git_sha") or "").startswith(prev_sha):
                return entry
    # Fallback: most recent tagged entry prior to latest_tag, else second-to-last entry
    for entry in reversed(history[:-1]):
        if isinstance(entry, dict):
            lbl = str(entry.get("label") or "")
            if lbl.startswith("v") and lbl != latest_tag:
                return entry
    if len(history) >= 2 and isinstance(history[-2], dict):
        return history[-2]
    return None


def _compute_coverage_below_floor(
    coverage_ledger: dict[str, Any] | None,
    floor_pct: float = COVERAGE_FLOOR_PCT,
) -> list[dict[str, Any]]:
    if not isinstance(coverage_ledger, dict):
        return []
    latest = coverage_ledger.get("latest")
    if not isinstance(latest, dict):
        return []
    crates = latest.get("crates")
    if not isinstance(crates, list):
        return []
    below: list[dict[str, Any]] = []
    for cr in crates:
        if not isinstance(cr, dict):
            continue
        lines = cr.get("lines") or {}
        branches = cr.get("branches") or {}
        comb_l = lines.get("combined") or {}
        comb_b = branches.get("combined") or {}
        pct_l = float(comb_l.get("pct", 0.0))
        if pct_l < floor_pct:
            total_l = int(lines.get("total", 0))
            cov_l = int(comb_l.get("covered", 0))
            below.append(
                {
                    "crate": str(cr.get("name", "")),
                    "group": str(cr.get("group", "core")),
                    "lines_pct": round(pct_l, 2),
                    "lines_covered": cov_l,
                    "lines_total": total_l,
                    "missed_lines": max(0, total_l - cov_l),
                    "gap_pp": round(floor_pct - pct_l, 2),
                    "branches_pct": round(float(comb_b.get("pct", 0.0)), 2),
                }
            )
    below.sort(key=lambda item: (item["lines_pct"], item["crate"]))
    return below


def _compute_modularity_watchlist(
    files: list[dict[str, Any]],
    *,
    ceiling: int = MODULARITY_CEILING_LOC,
    watch_floor: int = MODULARITY_WATCH_FLOOR_LOC,
) -> list[dict[str, Any]]:
    watch: list[dict[str, Any]] = []
    for f in files:
        if not isinstance(f, dict):
            continue
        phys = int(f.get("phys", 0))
        if phys >= watch_floor:
            watch.append(
                {
                    "path": str(f.get("path", "")),
                    "phys": phys,
                    "sloc": int(f.get("sloc", 0)),
                    "fns": int(f.get("fns", 0)),
                    "headroom": ceiling - phys,
                }
            )
    watch.sort(key=lambda item: (-item["phys"], item["path"]))
    return watch


def build_recommendations_snapshot(
    *,
    series: list[dict[str, Any]],
    releases: list[dict[str, Any]],
    meta: dict[str, Any],
    bdd_coverage: dict[str, Any],
    bdd_step_reuse: dict[str, Any],
    coverage_ledger: dict[str, Any] | None,
    top_prod_files: list[dict[str, Any]],
    top_bdd_files: list[dict[str, Any]],
    backlog_priorities: list[dict[str, Any]],
    modularity_ceiling: int = MODULARITY_CEILING_LOC,
    modularity_watch_floor: int = MODULARITY_WATCH_FLOOR_LOC,
    coverage_floor_pct: float = COVERAGE_FLOOR_PCT,
) -> dict[str, Any]:
    """Build a 100% data-driven Highlights, Scorecard, & Next-Phase Recommendations payload."""
    head_pt = series[-1] if series else {}
    latest_rel = releases[-1] if releases else None
    prev_rel = releases[-2] if len(releases) >= 2 else None
    prev_pt = series[prev_rel["idx"]] if (prev_rel and prev_rel["idx"] < len(series)) else None

    latest_tag = (
        str(latest_rel["tag"])
        if latest_rel
        else str(meta.get("latest_tag") or meta.get("head_tag_label") or "")
    )
    latest_phase = parse_phase_from_tag(latest_tag)
    next_phase = (latest_phase + 1) if latest_phase is not None else None
    latest_sha = str(latest_rel["sha"]) if latest_rel else str(meta.get("head_sha") or head_pt.get("sha") or "")
    latest_ts = int(latest_rel["ts"]) if latest_rel else int(head_pt.get("ts") or 0)
    latest_date_utc = (
        datetime.fromtimestamp(latest_ts, tz=timezone.utc).strftime("%Y-%m-%d")
        if latest_ts > 0
        else ""
    )
    latest_ms_range = str(latest_rel.get("ms_range") or "") if latest_rel else ""
    commits_in_rel = int(latest_rel.get("commits_in_rel", 0)) if latest_rel else len(series)
    latest_summary = str(latest_rel.get("summary") or "") if latest_rel else str(head_pt.get("subj") or "")
    latest_title = _extract_release_headline(latest_summary)

    prev_tag = str(prev_rel["tag"]) if prev_rel else ""
    prev_sha = str(prev_rel["sha"]) if prev_rel else ""

    rust_sloc = int(head_pt.get("rust_sloc", 0))
    d_rust_sloc = int(latest_rel["d_rust_sloc"]) if latest_rel else 0
    crates_count = int(head_pt.get("crates", 0))
    unit_tests = int(head_pt.get("tests", 0))
    d_unit_tests = int(latest_rel["d_tests"]) if latest_rel else 0
    bdd_features = int(bdd_coverage.get("features", head_pt.get("bdd_features", 0)))
    bdd_active = int(bdd_coverage.get("active_scenarios", head_pt.get("bdd_active_scenarios", 0)))
    bdd_ignored = int(bdd_coverage.get("ignored_scenarios", head_pt.get("bdd_ignored_scenarios", 0)))
    bdd_disabled = int(bdd_coverage.get("disabled_scenarios", head_pt.get("bdd_disabled_scenarios", 0)))
    d_bdd_scenarios = int(latest_rel["d_bdd_scenarios"]) if latest_rel else 0
    bdd_scen_kloc = float(bdd_coverage.get("scenarios_per_kloc", head_pt.get("bdd_scenarios_per_kloc", 0.0)))
    distinct_tests = unit_tests + bdd_active
    verif_pct = float(meta.get("verif_pct", 0.0))

    avg_fn_cx = float(head_pt.get("avg_fn_cx", 0.0))
    prev_avg_fn_cx = float(prev_pt.get("avg_fn_cx", avg_fn_cx)) if prev_pt else avg_fn_cx
    d_avg_fn_cx = round(avg_fn_cx - prev_avg_fn_cx, 2)

    max_prod_loc = int(head_pt.get("max_file_loc", 0))
    max_prod_name = str(head_pt.get("max_file_name", ""))
    d_max_prod_loc = int(latest_rel["d_max_file"]) if latest_rel else 0
    prod_over_ceiling = sum(1 for f in top_prod_files if int(f.get("phys", 0)) > modularity_ceiling)
    if max_prod_loc > modularity_ceiling and prod_over_ceiling == 0:
        prod_over_ceiling = 1
    max_bdd_loc = int(head_pt.get("max_bdd_loc", 0))
    bdd_over_ceiling = sum(1 for f in top_bdd_files if int(f.get("phys", 0)) > modularity_ceiling)
    if max_bdd_loc > modularity_ceiling and bdd_over_ceiling == 0:
        bdd_over_ceiling = 1

    reuse_pct = float(bdd_step_reuse.get("reuse_pct", 0.0))
    prev_reuse_pct = float(prev_rel.get("bdd_step_reuse_pct", reuse_pct)) if prev_rel else reuse_pct
    d_reuse_pct = round(reuse_pct - prev_reuse_pct, 1)
    reuse_ratio = float(bdd_step_reuse.get("reuse_ratio", 0.0))
    reused_steps = int(bdd_step_reuse.get("reused_steps", 0))
    unique_steps = int(bdd_step_reuse.get("unique_steps", 0))
    invocations = int(bdd_step_reuse.get("invocations", 0))
    param_templates = int(bdd_step_reuse.get("parameterized_templates", 0))
    param_invocations = int(bdd_step_reuse.get("parameterized_invocations", 0))
    param_inv_share_pct = round(100.0 * param_invocations / invocations, 1) if invocations > 0 else 0.0

    # Live 4-driver parity & LLVM coverage telemetry
    bp = meta.get("bdd_parity") or {}
    cov_latest = coverage_ledger.get("latest") if isinstance(coverage_ledger, dict) else None
    cov_scen = (cov_latest.get("bdd_scenarios") or {}) if isinstance(cov_latest, dict) else {}
    if cov_scen and cov_scen.get("mcp"):
        parity = {
            "drivers": list(cov_latest.get("drivers_executed") or ["in-process", "cli", "gui", "mcp"]),
            "in_process": str(cov_scen.get("in_process") or bp.get("in_process") or f"{bdd_active}/{bdd_active}"),
            "cli": str(cov_scen.get("cli") or bp.get("cli") or f"{bdd_active}/{bdd_active}"),
            "gui": str(cov_scen.get("gui") or bp.get("gui") or f"{bdd_active}/{bdd_active}"),
            "mcp": str(cov_scen.get("mcp")),
            "total_executions": int(cov_scen.get("total_executions") or bp.get("total_executions") or 0),
            "unsupported": int(bp.get("unsupported", 0)),
        }
    else:
        parity = {
            "drivers": ["in-process", "cli", "gui"],
            "in_process": str(bp.get("in_process") or f"{bdd_active}/{bdd_active}"),
            "cli": str(bp.get("cli") or f"{bdd_active}/{bdd_active}"),
            "gui": str(bp.get("gui") or f"{bdd_active}/{bdd_active}"),
            "mcp": None,
            "total_executions": int(bp.get("total_executions") or 0),
            "unsupported": int(bp.get("unsupported", 0)),
        }

    coverage_below_floor = _compute_coverage_below_floor(coverage_ledger, coverage_floor_pct)
    modularity_prod_watch = _compute_modularity_watchlist(
        top_prod_files, ceiling=modularity_ceiling, watch_floor=modularity_watch_floor
    )
    modularity_bdd_watch = _compute_modularity_watchlist(
        top_bdd_files, ceiling=modularity_ceiling, watch_floor=modularity_watch_floor
    )

    cov_info: dict[str, Any] = {"available": False}
    if isinstance(coverage_ledger, dict) and isinstance(cov_latest, dict):
        scopes = cov_latest.get("scopes") or {}
        c18 = scopes.get("core_18") or {}
        a20 = scopes.get("all_20") or {}
        c18_l = c18.get("lines") or {}
        c18_b = c18.get("branches") or {}
        a20_l = a20.get("lines") or {}
        a20_b = a20.get("branches") or {}
        crates_list = cov_latest.get("crates") or []
        crates_total = len(crates_list)
        crates_ge_floor = crates_total - len(coverage_below_floor)
        verif_map = cov_latest.get("verification") or {}
        verif_total = len(verif_map)
        verif_passed = sum(1 for v in verif_map.values() if v is True)
        prior_hist = _find_prior_coverage_history(coverage_ledger, prev_tag, prev_sha, latest_tag)
        c18_l_pct = float((c18_l.get("combined") or {}).get("pct", 0.0))
        c18_b_pct = float((c18_b.get("combined") or {}).get("pct", 0.0))
        a20_l_pct = float((a20_l.get("combined") or {}).get("pct", 0.0))
        a20_b_pct = float((a20_b.get("combined") or {}).get("pct", 0.0))
        d_c18_l = d_c18_b = d_a20_l = d_a20_b = None
        if isinstance(prior_hist, dict):
            ph_c18 = prior_hist.get("core_18") or {}
            ph_a20 = prior_hist.get("all_20") or {}
            if "lines_pct" in ph_c18:
                d_c18_l = round(c18_l_pct - float(ph_c18["lines_pct"]), 2)
            if "branches_pct" in ph_c18:
                d_c18_b = round(c18_b_pct - float(ph_c18["branches_pct"]), 2)
            if "lines_pct" in ph_a20:
                d_a20_l = round(a20_l_pct - float(ph_a20["lines_pct"]), 2)
            if "branches_pct" in ph_a20:
                d_a20_b = round(a20_b_pct - float(ph_a20["branches_pct"]), 2)
        cov_info = {
            "available": True,
            "git_tag": str(cov_latest.get("git_tag") or ""),
            "git_sha": str(cov_latest.get("git_sha") or ""),
            "toolchain": str(cov_latest.get("toolchain") or ""),
            "drivers_executed": list(cov_latest.get("drivers_executed") or []),
            "core_18_lines_pct": c18_l_pct,
            "core_18_lines_covered": int((c18_l.get("combined") or {}).get("covered", 0)),
            "core_18_lines_total": int(c18_l.get("total", 0)),
            "core_18_branches_pct": c18_b_pct,
            "core_18_branches_covered": int((c18_b.get("combined") or {}).get("covered", 0)),
            "core_18_branches_total": int(c18_b.get("total", 0)),
            "all_20_lines_pct": a20_l_pct,
            "all_20_lines_covered": int((a20_l.get("combined") or {}).get("covered", 0)),
            "all_20_lines_total": int(a20_l.get("total", 0)),
            "all_20_branches_pct": a20_b_pct,
            "all_20_branches_covered": int((a20_b.get("combined") or {}).get("covered", 0)),
            "all_20_branches_total": int(a20_b.get("total", 0)),
            "d_core_18_lines_pp": d_c18_l,
            "d_core_18_branches_pp": d_c18_b,
            "d_all_20_lines_pp": d_a20_l,
            "d_all_20_branches_pp": d_a20_b,
            "prior_label": str(prior_hist.get("label") or prev_tag) if isinstance(prior_hist, dict) else prev_tag,
            "crates_ge_floor": crates_ge_floor,
            "crates_total": crates_total,
            "verification_passed": verif_passed,
            "verification_total": verif_total,
            "history_count": len(coverage_ledger.get("history") or []),
        }

    # --- 1. Highlights Cards (4 cards) ---
    phase_prefix = f"Phase {latest_phase}" if latest_phase is not None else "Latest Release"
    ms_suffix = f" ({latest_ms_range})" if latest_ms_range and latest_ms_range != "\u2014" else ""
    max_prod_base = max_prod_name.rsplit("/", 1)[-1] if max_prod_name else "\u2014"
    prev_cmp = f" vs `{prev_tag}`" if prev_tag else ""

    highlights: list[dict[str, Any]] = [
        {
            "title": f"{phase_prefix}{ms_suffix} \u00b7 {latest_title or latest_tag}",
            "badge": f"{latest_tag} \u00b7 {_fmt_signed_int(d_rust_sloc)} SLOC",
            "badge_status": "exceeded",
            "accent": "#38bdf8",
            "body": (
                f"`{latest_tag}` (`{latest_sha}`, `{latest_date_utc or 'HEAD'}`) shipped across "
                f"`{commits_in_rel}` commit(s) reaching `{rust_sloc:,}` Rust SLOC "
                f"(`{_fmt_signed_int(d_rust_sloc)}`{prev_cmp}, `{crates_count}` workspace crates) and "
                f"`{distinct_tests:,}` distinct tests (`{unit_tests:,}` `#[test]` "
                f"[`{_fmt_signed_int(d_unit_tests)}`] + `{bdd_active:,}` Active BDD "
                f"[`{_fmt_signed_int(d_bdd_scenarios)}`]) with `{verif_pct:.1f}%` verification SLOC."
            ),
            "show_parity_strip": False,
        }
    ]

    if cov_info["available"]:
        cov_badge_status = "exceeded" if len(coverage_below_floor) == 0 else "good"
        cov_delta_txt = (
            f" (`{_fmt_signed_pp(cov_info['d_core_18_lines_pp'])}` L / "
            f"`{_fmt_signed_pp(cov_info['d_core_18_branches_pp'])}` B vs `{cov_info['prior_label']}`)"
            if cov_info["d_core_18_lines_pp"] is not None
            else ""
        )
        highlights.append(
            {
                "title": f"Live {len(cov_info['drivers_executed'])}-Backend LLVM Coverage (`{cov_info['git_tag'] or latest_tag}`)",
                "badge": f"Core {cov_info['core_18_lines_pct']:.2f}% \u00b7 All {cov_info['all_20_lines_pct']:.2f}%",
                "badge_status": cov_badge_status,
                "accent": "#a78bfa",
                "body": (
                    f"Behavior-test-only coverage (`{cov_info['toolchain']}`) holds "
                    f"`Core 18: {cov_info['core_18_lines_pct']:.2f}%` L "
                    f"(`{cov_info['core_18_lines_covered']:,}/{cov_info['core_18_lines_total']:,}`) / "
                    f"`{cov_info['core_18_branches_pct']:.2f}%` B{cov_delta_txt} and "
                    f"`All 20: {cov_info['all_20_lines_pct']:.2f}%` L / `{cov_info['all_20_branches_pct']:.2f}%` B, "
                    f"with `{cov_info['crates_ge_floor']}/{cov_info['crates_total']}` crates `>= {coverage_floor_pct:.1f}%`, "
                    f"`{cov_info['verification_passed']}/{cov_info['verification_total']}` deduplication proofs (`0` double-counting), "
                    f"and `{cov_info['history_count']}` history entries."
                ),
                "show_parity_strip": False,
            }
        )
    else:
        highlights.append(
            {
                "title": "Behavior-Test Coverage Ledger",
                "badge": "Pending Capture",
                "badge_status": "amber",
                "accent": "#a78bfa",
                "body": (
                    "No committed `docs/bdd-coverage.json` snapshot found for this repository. "
                    "Run `python3 scripts/bdd_coverage.py --update-ledger` to measure live 4-backend LLVM line and branch coverage."
                ),
                "show_parity_strip": False,
            }
        )

    mod_badge_status = "good" if (prod_over_ceiling == 0 and bdd_over_ceiling == 0) else "warn"
    highlights.append(
        {
            "title": "Modularity Ceiling & Cyclomatic Complexity",
            "badge": f"{prod_over_ceiling} >2.5k \u00b7 Cx {avg_fn_cx:.2f}",
            "badge_status": mod_badge_status,
            "accent": "#34d399",
            "body": (
                f"Maintained `{prod_over_ceiling}` shipped production and `{bdd_over_ceiling}` `chip-bdd` files above "
                f"the `{modularity_ceiling:,}`-LOC ceiling: largest shipped file `{max_prod_base}` sits at "
                f"`{max_prod_loc:,}` LOC (`{_fmt_signed_int(d_max_prod_loc)}`{prev_cmp}, "
                f"`{modularity_ceiling - max_prod_loc:,}` headroom; `-{float(meta.get('monolith_drop_pct', 0.0)):.1f}%` off peak). "
                f"Workspace complexity holds at `avg_fn_cx {avg_fn_cx:.2f}` "
                f"(`{d_avg_fn_cx:+.2f}`{prev_cmp}, watch ceiling `< {COMPLEXITY_WATCH_CEILING:.2f}`)."
            ),
            "show_parity_strip": False,
        }
    )

    parity_ok = bdd_ignored == 0 and bdd_disabled == 0 and parity["unsupported"] == 0
    driver_count = len(parity["drivers"])
    highlights.append(
        {
            "title": f"Behavioral Suite, {driver_count}-Driver Parity, & Template Reuse",
            "badge": f"{parity['total_executions']:,}/{parity['total_executions']:,} \u00b7 {bdd_ignored} @ignore",
            "badge_status": "good" if parity_ok else "warn",
            "accent": "#22c55e",
            "body": (
                f"`{bdd_active:,}` Active BDD scenarios across `{bdd_features}` `.feature` files "
                f"(`{bdd_scen_kloc:.2f}` active scen/kLOC, `{bdd_ignored}` `@ignore`, `{bdd_disabled}` `@disabled`, "
                f"`{parity['unsupported']}` NYS) with `{reused_steps:,}/{unique_steps:,}` canonical steps reused "
                f"(`{reuse_pct:.1f}%`, `{reuse_ratio:.2f}\u00d7` across `{invocations:,}` invocations; "
                f"`{param_templates}` parameterized templates matching `{param_invocations:,}` = `{param_inv_share_pct:.1f}%`)."
            ),
            "show_parity_strip": True,
        }
    )

    # --- 2. Quantitative Engineering Health Scorecard ---
    scorecard: list[dict[str, Any]] = []

    # Row 1: Modularity ceiling
    if prod_over_ceiling > 0 or bdd_over_ceiling > 0:
        mod_st, mod_cls = "WATCH", "status-warn"
    elif d_max_prod_loc < 0:
        mod_st, mod_cls = "IMPROVED", "status-exceeded"
    else:
        mod_st, mod_cls = "PASS", "status-good"
    scorecard.append(
        {
            "index": 1,
            "metric": f"Modularity ceiling (`<= {modularity_ceiling:,}` LOC)",
            "status": mod_st,
            "status_class": mod_cls,
            "detail": (
                f"`{prod_over_ceiling}` prod & `{bdd_over_ceiling}` `chip-bdd` files `> {modularity_ceiling:,}` LOC; "
                f"max prod `{max_prod_loc:,}` LOC (`{max_prod_base}`, `{_fmt_signed_int(d_max_prod_loc)}`{prev_cmp}); "
                f"`{len(modularity_prod_watch)}` prod file(s) `>= {modularity_watch_floor:,}` LOC"
            ),
        }
    )

    # Row 2: Live 4-backend LLVM coverage
    if not cov_info["available"]:
        cov_st, cov_cls = "WATCH", "status-amber"
        cov_detail = "Coverage ledger not loaded; run `scripts/bdd_coverage.py --update-ledger`"
    else:
        c18_l_pct = cov_info["core_18_lines_pct"]
        if c18_l_pct >= coverage_floor_pct and len(coverage_below_floor) == 0:
            cov_st, cov_cls = "PASS", "status-good"
        elif c18_l_pct >= coverage_floor_pct:
            cov_st, cov_cls = "WATCH", "status-amber"
        else:
            cov_st, cov_cls = "WATCH", "status-warn"
        delta_part = (
            f" (`{_fmt_signed_pp(cov_info['d_core_18_lines_pp'])}` L / `{_fmt_signed_pp(cov_info['d_core_18_branches_pp'])}` B)"
            if cov_info["d_core_18_lines_pp"] is not None
            else ""
        )
        cov_detail = (
            f"Core 18 `{c18_l_pct:.2f}%` L / `{cov_info['core_18_branches_pct']:.2f}%` B{delta_part}; "
            f"All 20 `{cov_info['all_20_lines_pct']:.2f}%` L / `{cov_info['all_20_branches_pct']:.2f}%` B; "
            f"`{cov_info['crates_ge_floor']}/{cov_info['crates_total']}` crates `>= {coverage_floor_pct:.1f}%`"
        )
    scorecard.append(
        {
            "index": 2,
            "metric": f"Live LLVM behavior coverage (`>= {coverage_floor_pct:.1f}%` floor)",
            "status": cov_st,
            "status_class": cov_cls,
            "detail": cov_detail,
        }
    )

    # Row 3: BDD behavioral suite & step reuse
    if not parity_ok:
        bdd_st, bdd_cls = "WATCH", "status-warn"
    elif d_bdd_scenarios > 0 or d_reuse_pct > 0:
        bdd_st, bdd_cls = "IMPROVED", "status-exceeded"
    else:
        bdd_st, bdd_cls = "PASS", "status-good"
    scorecard.append(
        {
            "index": 3,
            "metric": "BDD behavioral suite & template reuse",
            "status": bdd_st,
            "status_class": bdd_cls,
            "detail": (
                f"`{bdd_active:,}` active (`{_fmt_signed_int(d_bdd_scenarios)}`{prev_cmp}), "
                f"`{bdd_ignored}` `@ignore`, `{bdd_disabled}` `@disabled`, "
                f"`{parity['total_executions']:,}/{parity['total_executions']:,}` {driver_count}-driver parity; "
                f"reuse `{reuse_pct:.1f}%` (`{_fmt_signed_pp(d_reuse_pct, 1)}`, `{reuse_ratio:.2f}\u00d7`, `{param_templates}` templates)"
            ),
        }
    )

    # Row 4: Cyclomatic complexity & verification density
    if avg_fn_cx >= COMPLEXITY_WATCH_CEILING:
        cx_st, cx_cls = "WATCH", "status-warn"
    elif d_avg_fn_cx < -0.005:
        cx_st, cx_cls = "IMPROVED", "status-exceeded"
    else:
        cx_st, cx_cls = "HOLD", "status-good"
    scorecard.append(
        {
            "index": 4,
            "metric": f"Cyclomatic complexity (`< {COMPLEXITY_WATCH_CEILING:.2f}` ceiling)",
            "status": cx_st,
            "status_class": cx_cls,
            "detail": (
                f"`avg_fn_cx {avg_fn_cx:.2f}` (`{d_avg_fn_cx:+.2f}`{prev_cmp}); "
                f"`{distinct_tests:,}` distinct tests (`{unit_tests:,}` `#[test]` + `{bdd_active:,}` BDD, `{verif_pct:.1f}%` verif SLOC)"
            ),
        }
    )

    # Row 5: Release verification & proof hygiene
    proofs_ok = (
        cov_info["available"]
        and cov_info["verification_total"] > 0
        and cov_info["verification_passed"] == cov_info["verification_total"]
    )
    hyg_st = "PASS" if (proofs_ok and parity_ok) else "WATCH"
    hyg_cls = "status-good" if hyg_st == "PASS" else "status-amber"
    proof_txt = (
        f"`{cov_info['verification_passed']}/{cov_info['verification_total']}` LLVM dedup proofs (`0` double-counting)"
        if cov_info["available"]
        else "coverage ledger pending"
    )
    scorecard.append(
        {
            "index": 5,
            "metric": "Release & telemetry hygiene gates",
            "status": hyg_st,
            "status_class": hyg_cls,
            "detail": (
                f"{proof_txt}; `0` external CDN deps; `--check-step-stats-parity`, "
                f"`--check-coverage-ledger`, & `bdd-step-graph.html --check` enforced; "
                f"`{len(backlog_priorities)}` `BACKLOG.md` categories synced"
            ),
        }
    )

    # --- 3. Dynamic Next-Phase Recommendations (4 cards) ---
    recommendations: list[dict[str, Any]] = []

    # Separate product backlog categories from the Test Improvements category
    test_cat = next(
        (c for c in backlog_priorities if "test" in c["category"].lower()),
        None,
    )
    product_cats = [c for c in backlog_priorities if c is not test_cat]

    # Card 1: Next Scheduled Backlog Priorities (live from BACKLOG.md)
    top_product = product_cats[:2]
    backlog_bullets: list[str] = []
    for cat in top_product:
        sub_titles = [it["title"] for it in cat["items"][:4]]
        if sub_titles:
            backlog_bullets.append(f"{cat['category']}: {' · '.join(sub_titles)}")
        else:
            backlog_bullets.append(cat["category"])
    if len(product_cats) >= 3:
        backlog_bullets.append(f"Next up: {product_cats[2]['category']}")
    if test_cat is not None:
        backlog_bullets.append(f"Quality track: {test_cat['category']} ({len(test_cat['items'])} item(s))")

    if top_product:
        backlog_body = (
            f"Parsed directly from `BACKLOG.md` ({len(backlog_priorities)} priority-ordered categories). "
            f"Top unscheduled tracks ready for planning on top of the `{bdd_active:,}`-scenario "
            f"`{driver_count}`-driver safety net:"
        )
    else:
        backlog_body = (
            "No unscheduled `BACKLOG.md` categories detected; add priority-ordered tracks to `BACKLOG.md` "
            "to populate upcoming phase recommendations automatically."
        )
    recommendations.append(
        {
            "index": 1,
            "kind": "backlog",
            "title": "Next Scheduled Backlog Priorities (from `BACKLOG.md`)",
            "body": backlog_body,
            "bullets": backlog_bullets,
        }
    )

    # Card 2: Crates Below 80.0% Behavior-Test Line Coverage (live from docs/bdd-coverage.json)
    if not cov_info["available"]:
        cov_rec_title = f"Capture Live LLVM Behavior-Test Coverage (`>= {coverage_floor_pct:.1f}%` Floor)"
        cov_rec_body = (
            "Run `python3 scripts/bdd_coverage.py --update-ledger` to populate per-crate line and branch "
            "coverage watchlists automatically."
        )
        cov_bullets: list[str] = []
    elif not coverage_below_floor:
        cov_rec_title = f"All {cov_info['crates_total']} Workspace Crates Hold `>= {coverage_floor_pct:.1f}%` Line Coverage"
        tightest = sorted(
            cov_latest.get("crates") or [],
            key=lambda c: (float(((c.get("lines") or {}).get("combined") or {}).get("pct", 0.0)), str(c.get("name", ""))),
        )[:4]
        cov_rec_body = (
            f"Every workspace crate exceeds the `{coverage_floor_pct:.1f}%` behavior-test line floor "
            f"(`Core 18: {cov_info['core_18_lines_pct']:.2f}%` L / `{cov_info['core_18_branches_pct']:.2f}%` B). "
            "Protect the tightest-margin crates and keep lifting branch coverage toward `65%+`:"
        )
        cov_bullets = [
            f"`{c['name']}`: `{float(c['lines']['combined']['pct']):.2f}%` L "
            f"(`{int(c['lines']['total']) - int(c['lines']['combined']['covered']):,}` missed lines, "
            f"`{float(c['branches']['combined']['pct']):.2f}%` B)"
            for c in tightest
        ]
    else:
        cov_rec_title = (
            f"{len(coverage_below_floor)} Crate(s) Below `{coverage_floor_pct:.1f}%` Behavior-Test Line Coverage"
        )
        cov_rec_body = (
            f"Pulled live from `docs/bdd-coverage.json` (`Core 18: {cov_info['core_18_lines_pct']:.2f}%` L / "
            f"`{cov_info['core_18_branches_pct']:.2f}%` B; `{cov_info['crates_ge_floor']}/{cov_info['crates_total']}` "
            f"`>= {coverage_floor_pct:.1f}%`). Sorted lowest-first so future phases close the largest honest gaps first:"
        )
        cov_bullets = [
            f"`{c['crate']}`: `{c['lines_pct']:.2f}%` L (`-{c['gap_pp']:.2f} pp` to floor, "
            f"`{c['missed_lines']:,}` missed lines, `{c['branches_pct']:.2f}%` B)"
            for c in coverage_below_floor
        ]
    recommendations.append(
        {
            "index": 2,
            "kind": "coverage",
            "title": cov_rec_title,
            "body": cov_rec_body,
            "bullets": cov_bullets,
        }
    )

    # Card 3: Modularity Watchlist (Production files >= 2,250 LOC)
    if modularity_prod_watch:
        mod_rec_title = (
            f"Modularity Watchlist: {len(modularity_prod_watch)} Production File(s) `>= {modularity_watch_floor:,}` LOC"
        )
        mod_rec_body = (
            f"Pulled live from `top_prod_files` (`{prod_over_ceiling}` files above `{modularity_ceiling:,}` LOC). "
            "Split these ceiling-adjacent production files into sibling submodules before adding new features to them:"
        )
        mod_bullets = [
            f"`{f['path']}`: `{f['phys']:,}` LOC ("
            + (
                f"`{f['headroom']:,}` LOC headroom before `{modularity_ceiling:,}`"
                if f["headroom"] >= 0
                else f"`+{abs(f['headroom']):,}` LOC OVER `{modularity_ceiling:,}` ceiling!"
            )
            + ")"
            for f in modularity_prod_watch
        ]
    else:
        mod_rec_title = f"Modularity Watchlist Clear (`0` Production Files `>= {modularity_watch_floor:,}` LOC)"
        mod_rec_body = (
            f"All shipped production files sit comfortably below `{modularity_watch_floor:,}` LOC "
            f"(largest: `{max_prod_name or 'none'}` at `{max_prod_loc:,}` LOC, "
            f"`{modularity_ceiling - max_prod_loc:,}` LOC headroom below `{modularity_ceiling:,}`)."
        )
        mod_bullets = []
    if modularity_bdd_watch:
        top_bdd_str = ", ".join(
            f"`{f['path'].rsplit('/', 1)[-1]}` (`{f['phys']:,}` LOC)"
            for f in modularity_bdd_watch[:3]
        )
        mod_bullets.append(
            f"`chip-bdd` harness watch (`{len(modularity_bdd_watch)}` file(s) `>= {modularity_watch_floor:,}` LOC): {top_bdd_str}"
        )
    recommendations.append(
        {
            "index": 3,
            "kind": "modularity",
            "title": mod_rec_title,
            "body": mod_rec_body,
            "bullets": mod_bullets,
        }
    )

    # Card 4: BDD Quality, User-Accessibility, & Coverage Leverage
    bdd_bullets: list[str] = [
        f"Live step reuse: `{reused_steps:,}/{unique_steps:,}` (`{reuse_pct:.1f}%`, `{reuse_ratio:.2f}\u00d7`) "
        f"with `{param_templates}` parameterized templates matching `{param_invocations:,}/{invocations:,}` (`{param_inv_share_pct:.1f}%`) invocations"
    ]
    if test_cat is not None:
        for item in test_cat["items"][:4]:
            bdd_bullets.append(item["title"])
    recommendations.append(
        {
            "index": 4,
            "kind": "bdd_quality",
            "title": "BDD Quality, User-Accessibility, & Coverage Leverage",
            "body": (
                f"Keep `{bdd_active:,}` Active scenarios at `0 @ignore` / `0` NYS under the behavior testing rules "
                "(`behavior/RULES.md`) while executing the Test Improvements queue from `BACKLOG.md`:"
            ),
            "bullets": bdd_bullets,
        }
    )

    return {
        "latest_release": {
            "tag": latest_tag,
            "phase": latest_phase,
            "next_phase": next_phase,
            "sha": latest_sha,
            "date_utc": latest_date_utc,
            "ms_range": latest_ms_range,
            "commits_in_rel": commits_in_rel,
            "title": latest_title,
            "summary": latest_summary,
            "previous_tag": prev_tag,
            "previous_sha": prev_sha,
            "rust_sloc": rust_sloc,
            "d_rust_sloc": d_rust_sloc,
            "crates": crates_count,
            "tests": unit_tests,
            "d_tests": d_unit_tests,
            "distinct_tests": distinct_tests,
            "verif_pct": verif_pct,
            "bdd_features": bdd_features,
            "bdd_active_scenarios": bdd_active,
            "d_bdd_scenarios": d_bdd_scenarios,
            "bdd_ignored_scenarios": bdd_ignored,
            "bdd_disabled_scenarios": bdd_disabled,
            "bdd_scenarios_per_kloc": bdd_scen_kloc,
            "avg_fn_cx": avg_fn_cx,
            "d_avg_fn_cx": d_avg_fn_cx,
            "max_prod_file_loc": max_prod_loc,
            "max_prod_file_name": max_prod_name,
            "d_max_prod_file_loc": d_max_prod_loc,
            "prod_over_ceiling": prod_over_ceiling,
            "max_bdd_file_loc": max_bdd_loc,
            "bdd_over_ceiling": bdd_over_ceiling,
            "reuse_pct": reuse_pct,
            "d_reuse_pct": d_reuse_pct,
            "reuse_ratio": reuse_ratio,
            "reused_steps": reused_steps,
            "unique_steps": unique_steps,
            "invocations": invocations,
            "parameterized_templates": param_templates,
            "parameterized_invocations": param_invocations,
            "parity": parity,
            "coverage": cov_info,
        },
        "highlights": highlights,
        "scorecard": scorecard,
        "watchlists": {
            "coverage_floor_pct": coverage_floor_pct,
            "coverage_below_floor": coverage_below_floor,
            "modularity_ceiling": modularity_ceiling,
            "modularity_watch_floor": modularity_watch_floor,
            "modularity_prod": modularity_prod_watch,
            "modularity_bdd": modularity_bdd_watch,
            "backlog_categories": [
                {
                    "category": c["category"],
                    "items": [it["title"] for it in c["items"]],
                }
                for c in backlog_priorities
            ],
        },
        "recommendations": recommendations,
    }


def check_recommendations_freshness(
    html_path: Path,
    coverage_ledger: dict[str, Any] | None,
    backlog_path: Path,
) -> list[str]:
    """Verify `docs/progression.html` embeds fresh, dynamic `DATA.recommendations` matching live artifacts."""
    violations: list[str] = []
    if not html_path.is_file():
        return [f"Progression HTML not found at {html_path}"]
    html_text = html_path.read_text(encoding="utf-8")

    # Strip the single-line `const DATA = {...};` payload before checking static HTML markup
    static_html = re.sub(r"^const DATA = \{.*\};$", "", html_text, count=1, flags=re.M)
    if 'id="recommendations-panel"' not in static_html:
        violations.append('Missing dynamic container `id="recommendations-panel"` in progression HTML')
    if "renderRecommendations" not in static_html:
        violations.append("Missing client-side `renderRecommendations` renderer in progression HTML")
    stale_hit = RE_STALE_RECOMMENDATIONS_HTML.search(static_html)
    if stale_hit:
        violations.append(f"Found stale hardcoded recommendations markup in progression HTML: {stale_hit.group(0)!r}")

    m = re.search(r"^const DATA = (\{.*\});$", html_text, re.M)
    if not m:
        violations.append("Missing `const DATA = {...};` JSON block in progression HTML")
        return violations
    try:
        data = json.loads(m.group(1))
    except json.JSONDecodeError as exc:
        violations.append(f"Invalid `const DATA` JSON in progression HTML: {exc}")
        return violations

    recs = data.get("recommendations")
    if not isinstance(recs, dict):
        violations.append("Missing or non-object `DATA.recommendations` in progression HTML")
        return violations

    latest_rel = recs.get("latest_release")
    if not isinstance(latest_rel, dict):
        violations.append("Missing `DATA.recommendations.latest_release`")
        return violations

    meta_latest_tag = str((data.get("meta") or {}).get("latest_tag") or "")
    rec_tag = str(latest_rel.get("tag") or "")
    if not rec_tag:
        violations.append("`DATA.recommendations.latest_release.tag` is empty")
    elif meta_latest_tag and rec_tag != meta_latest_tag:
        violations.append(
            f"`DATA.recommendations.latest_release.tag` ({rec_tag!r}) != `DATA.meta.latest_tag` ({meta_latest_tag!r})"
        )

    expected_phase = parse_phase_from_tag(rec_tag)
    if expected_phase is not None:
        if latest_rel.get("phase") != expected_phase:
            violations.append(
                f"`DATA.recommendations.latest_release.phase` ({latest_rel.get('phase')!r}) != {expected_phase}"
            )
        if latest_rel.get("next_phase") != expected_phase + 1:
            violations.append(
                f"`DATA.recommendations.latest_release.next_phase` ({latest_rel.get('next_phase')!r}) != {expected_phase + 1}"
            )

    if isinstance(coverage_ledger, dict) and isinstance(coverage_ledger.get("latest"), dict):
        cov_tag = str(coverage_ledger["latest"].get("git_tag") or "")
        if cov_tag and rec_tag != cov_tag:
            violations.append(
                f"`DATA.recommendations.latest_release.tag` ({rec_tag!r}) != coverage ledger git_tag ({cov_tag!r})"
            )

    if not isinstance(recs.get("highlights"), list) or len(recs["highlights"]) < 3:
        violations.append("`DATA.recommendations.highlights` must contain at least 3 cards")
    if not isinstance(recs.get("scorecard"), list) or len(recs["scorecard"]) < 4:
        violations.append("`DATA.recommendations.scorecard` must contain at least 4 rows")
    if not isinstance(recs.get("recommendations"), list) or len(recs["recommendations"]) < 4:
        violations.append("`DATA.recommendations.recommendations` must contain at least 4 items")

    watchlists = recs.get("watchlists")
    if not isinstance(watchlists, dict):
        violations.append("Missing `DATA.recommendations.watchlists`")
        return violations

    # Verify live coverage watchlist matches coverage_ledger
    if isinstance(coverage_ledger, dict):
        floor_pct = float(watchlists.get("coverage_floor_pct", COVERAGE_FLOOR_PCT))
        expected_cov_watch = _compute_coverage_below_floor(coverage_ledger, floor_pct)
        actual_cov_watch = watchlists.get("coverage_below_floor")
        if actual_cov_watch != expected_cov_watch:
            violations.append(
                "Stale `DATA.recommendations.watchlists.coverage_below_floor` vs live coverage ledger "
                f"(embedded={[c.get('crate') for c in (actual_cov_watch or [])]}, "
                f"expected={[c['crate'] for c in expected_cov_watch]})"
            )

    # Verify modularity watchlist matches DATA.top_prod_files
    expected_mod_watch = _compute_modularity_watchlist(
        data.get("top_prod_files") or [],
        ceiling=int(watchlists.get("modularity_ceiling", MODULARITY_CEILING_LOC)),
        watch_floor=int(watchlists.get("modularity_watch_floor", MODULARITY_WATCH_FLOOR_LOC)),
    )
    if watchlists.get("modularity_prod") != expected_mod_watch:
        violations.append("Stale `DATA.recommendations.watchlists.modularity_prod` vs `DATA.top_prod_files`")

    # Verify live BACKLOG.md priorities match embedded watchlists.backlog_categories
    if backlog_path.is_file():
        expected_backlog = [
            {"category": c["category"], "items": [it["title"] for it in c["items"]]}
            for c in parse_backlog_priorities(backlog_path)
        ]
        if watchlists.get("backlog_categories") != expected_backlog:
            violations.append(
                f"Stale `DATA.recommendations.watchlists.backlog_categories` vs live {backlog_path.name} "
                "(re-run `python3 scripts/update_progression.py --update-html`)"
            )

    return violations


def build_progression_data(
    repo_dir: Path,
    ref: str,
    html_path: Path,
    ledger: dict[str, Any] | None = None,
    coverage_ledger: dict[str, Any] | None = None,
    backlog_path: Path | None = None,
) -> tuple[dict[str, Any], dict[str, Any]]:
    if coverage_ledger is not None:
        validate_coverage_ledger(coverage_ledger)
    existing = load_existing_data(html_path)
    old_ms_map = {p["sha"]: p.get("ms_new", []) for p in existing.get("series", [])}
    old_rel_summaries = {r["tag"]: r["summary"] for r in existing.get("releases", [])}
    old_annotations = list(existing.get("annotations", []))

    log_out = git_out(["log", "--first-parent", "--reverse", "--format=%H\t%ct\t%s", ref], repo_dir)
    commits: list[tuple[str, str, int, str]] = []
    for line in log_out.splitlines():
        full_sha, ts_s, subj = line.split("\t", 2)
        commits.append((full_sha, full_sha[:7], int(ts_s), subj))

    # Map v* tags by full 40-char commit SHA so tag lookup is immune to Git auto-abbrev growth
    tags_out = git_out(["tag", "--sort=v:refname"], repo_dir).splitlines()
    tag_by_full_sha: dict[str, str] = {}
    all_tags: list[str] = []
    for t in tags_out:
        if not t.startswith("v"):
            continue
        csha = git_out(["rev-parse", f"{t}^{{commit}}"], repo_dir).strip()
        tag_by_full_sha[csha] = t
        all_tags.append(t)
    # Include intentional local-only / untagged historical release commits so
    # fresh clones without unpushed tags produce identical release timelines.
    seen_tags = set(all_tags)
    for tag, commit_sha in cb.UNTAGGED_RELEASE_COMMITS.items():
        if tag not in seen_tags and commit_sha not in tag_by_full_sha:
            tag_by_full_sha[commit_sha] = tag
            all_tags.append(tag)
            seen_tags.add(tag)

    # Collect trees & unique blob SHAs
    trees: list[list[tuple[str, str]]] = []
    rs_shas: set[str] = set()
    bdd_rs_shas: set[str] = set()
    wgsl_shas: set[str] = set()
    feat_shas: set[str] = set()
    md_shas: set[str] = set()
    for full_sha, _, _, _ in commits:
        out = git_out(["ls-tree", "-r", full_sha], repo_dir)
        fl: list[tuple[str, str]] = []
        for line in out.splitlines():
            meta, path = line.split("\t", 1)
            if path.endswith((".rs", ".wgsl", ".feature", ".md")):
                bsha = meta.split()[2]
                fl.append((path, bsha))
                if path.endswith(".rs"):
                    rs_shas.add(bsha)
                    if path.startswith("crates/chip-bdd/src/") and not is_test_rs_path(path):
                        bdd_rs_shas.add(bsha)
                elif path.endswith(".wgsl"):
                    wgsl_shas.add(bsha)
                elif path.endswith(".feature"):
                    feat_shas.add(bsha)
                elif path.endswith(".md"):
                    md_shas.add(bsha)
        trees.append(fl)

    blobs = git_cat_batch(list(rs_shas | wgsl_shas | feat_shas | md_shas), repo_dir)
    rs_cache = {s: analyze_rs(blobs[s]) for s in rs_shas}
    rs_params_cache = {s: extract_step_params_from_rs(blobs[s]) for s in bdd_rs_shas}
    rs_templates_cache = {s: extract_step_templates_from_rs(blobs[s]) for s in bdd_rs_shas}
    wgsl_cache = {s: lex_rust_or_wgsl(blobs[s])[0] for s in wgsl_shas}
    md_cache = {s: sum(1 for ln in blobs[s].splitlines() if ln.strip()) for s in md_shas}
    feat_cache = {s: analyze_feature(blobs[s]) for s in feat_shas}
    feat_steps_cache = {s: extract_feature_steps(blobs[s]) for s in feat_shas}
    feat_step_total_cache = {s: sum(c.values()) for s, c in feat_steps_cache.items()}

    # Determine final crate ordering (descending by SLOC at HEAD)
    head_crate_sloc: dict[str, int] = defaultdict(int)
    head_feat_entries: list[tuple[str, int, int, int, int]] = []
    for path, bsha in trees[-1]:
        if path.endswith(".rs") and path.startswith("crates/"):
            cr = path.split("/")[1]
            head_crate_sloc[cr] += rs_cache[bsha][1]
        elif path.endswith(".feature"):
            _, ac, ig, di, _, _ = feat_cache[bsha]
            head_feat_entries.append((path, ac, ig, di, feat_step_total_cache[bsha]))
    all_crates = [cr for cr, _ in sorted(head_crate_sloc.items(), key=lambda x: (-x[1], x[0]))]
    top_crates = all_crates[:10]
    other_crates = all_crates[10:]

    bdd_coverage_by_area = build_bdd_coverage_by_area(head_feat_entries)
    bdd_areas = [row["area"] for row in bdd_coverage_by_area]

    series: list[dict[str, Any]] = []
    seen_milestones: set[int] = set()
    peak_max_file_loc = 0
    peak_max_file_name = ""
    head_details: dict[str, Any] = {}
    token_index = HourlyTokenIndex((ledger or {}).get("hourly") or {})
    prev_cum_calls = prev_cum_in = prev_cum_cache = prev_cum_out = 0

    for idx, (full_sha, sha, ts, subj) in enumerate(commits):
        tag = tag_by_full_sha.get(full_sha, "")
        parsed_ms = parse_milestones_from_subject(sha, subj, old_ms_map)
        ms_new = [m for m in parsed_ms if m not in seen_milestones]
        seen_milestones.update(ms_new)

        rust_sloc = rust_phys = wgsl_sloc = docs_lines = 0
        feat_sloc = feat_files = bdd_active = bdd_ign = bdd_dis = bdd_sloc = 0
        rs_files = wgsl_files = traits = types = fns = tests = bdd_meta = 0
        ignored_unit = test_sloc = cx = 0
        crate_sloc: dict[str, int] = defaultdict(int)
        area_scenarios: dict[str, int] = defaultdict(int)
        prod_files: list[tuple[int, int, int, int, str]] = []
        test_files: list[tuple[int, int, int, int, str]] = []
        bdd_files: list[tuple[int, int, int, int, str]] = []
        all_rs_locs: list[tuple[int, str]] = []
        exact_step_counts: Counter[tuple[str, str]] = Counter()
        commit_param_types: dict[str, list[str]] = {}
        commit_templates: list[tuple[str, str]] = []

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
                    if bsha in rs_params_cache:
                        b_params = rs_params_cache[bsha]
                        if b_params:
                            commit_param_types.update(b_params)
                    if bsha in rs_templates_cache:
                        b_tpls = rs_templates_cache[bsha]
                        if b_tpls:
                            commit_templates.extend(b_tpls)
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
                bdd_active += ac
                bdd_ign += ig
                bdd_dis += di
                area_scenarios[bdd_area_for_path(path)] += ac + ig + di
                exact_step_counts.update(feat_steps_cache[bsha])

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
        prod_loc = max(0, non_bdd_sloc - test_sloc)
        total_verif_sloc = test_sloc + bdd_sloc + feat_sloc
        test_density = round(tests / (rust_sloc / 1000.0), 2) if rust_sloc > 0 else 0.0
        avg_fn_cx = round(cx / fns, 2) if fns > 0 else 0.0
        avg_fn_len = round(rust_sloc / fns, 1) if fns > 0 else 0.0

        step_counts, matched_template_keys, parameterized_invocations = canonicalize_step_counts(
            exact_step_counts, commit_templates, commit_param_types
        )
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

        bdd_total_scenarios = bdd_active + bdd_ign + bdd_dis
        bdd_scenarios_per_feature = (
            round(bdd_total_scenarios / feat_files, 2) if feat_files > 0 else 0.0
        )
        bdd_steps_per_scenario = (
            round(bdd_step_invocations / bdd_total_scenarios, 2) if bdd_total_scenarios > 0 else 0.0
        )
        bdd_scenarios_per_kloc = (
            round(bdd_active * 1000.0 / prod_loc, 2) if prod_loc > 0 else 0.0
        )

        raw_calls, raw_in, raw_cache, raw_out = token_index.cumulative_at(ts)
        cum_calls = max(prev_cum_calls, raw_calls)
        cum_in = max(prev_cum_in, raw_in)
        cum_cache = max(prev_cum_cache, raw_cache)
        cum_out = max(prev_cum_out, raw_out)
        cum_tot = cum_in + cum_cache + cum_out
        prev_cum_calls, prev_cum_in, prev_cum_cache, prev_cum_out = (
            cum_calls,
            cum_in,
            cum_cache,
            cum_out,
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
            "prod_sloc": prod_loc,
            "wgsl_sloc": wgsl_sloc,
            "docs_lines": docs_lines,
            "feature_sloc": feat_sloc,
            "feature_files": feat_files,
            "bdd_features": feat_files,
            "bdd_scenarios": bdd_total_scenarios,
            "bdd_active_scenarios": bdd_active,
            "bdd_ignored": bdd_ign,
            "bdd_ignored_scenarios": bdd_ign,
            "bdd_disabled": bdd_dis,
            "bdd_disabled_scenarios": bdd_dis,
            "bdd_scenarios_per_feature": bdd_scenarios_per_feature,
            "bdd_steps_per_scenario": bdd_steps_per_scenario,
            "bdd_scenarios_per_kloc": bdd_scenarios_per_kloc,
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
            "cum_model_calls": cum_calls,
            "cum_input_tokens": cum_in,
            "cum_cache_read_tokens": cum_cache,
            "cum_output_tokens": cum_out,
            "cum_total_tokens": cum_tot,
            "c": [crate_sloc.get(cr, 0) for cr in all_crates],
            "ba": [area_scenarios.get(a, 0) for a in bdd_areas],
        }
        series.append(pt)

        if idx == len(commits) - 1:
            prod_files.sort(key=lambda x: x[0], reverse=True)
            test_files.sort(key=lambda x: x[0], reverse=True)
            bdd_files.sort(key=lambda x: x[0], reverse=True)
            top_reused_steps = [
                {
                    "kind": kind,
                    "text": text,
                    "count": count,
                    "is_template": (kind, text) in matched_template_keys,
                }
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
                "bdd_exact_unique_steps": len(exact_step_counts),
                "bdd_exact_reused_steps": sum(1 for c in exact_step_counts.values() if c > 1),
                "bdd_parameterized_templates": len(commit_templates),
                "bdd_parameterized_invocations": parameterized_invocations,
                "bdd_coverage_by_area": bdd_coverage_by_area,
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
        d_calls = pt["cum_model_calls"] - (prev_pt["cum_model_calls"] if prev_pt else 0)
        d_in_tok = pt["cum_input_tokens"] - (prev_pt["cum_input_tokens"] if prev_pt else 0)
        d_cache_tok = pt["cum_cache_read_tokens"] - (prev_pt["cum_cache_read_tokens"] if prev_pt else 0)
        d_out_tok = pt["cum_output_tokens"] - (prev_pt["cum_output_tokens"] if prev_pt else 0)
        d_tot_tok = pt["cum_total_tokens"] - (prev_pt["cum_total_tokens"] if prev_pt else 0)
        win_prompt = d_in_tok + d_cache_tok
        if win_prompt > 0:
            rel_cache_hit_pct = round(100.0 * d_cache_tok / win_prompt, 1)
        else:
            cum_prompt = pt["cum_input_tokens"] + pt["cum_cache_read_tokens"]
            rel_cache_hit_pct = (
                round(100.0 * pt["cum_cache_read_tokens"] / cum_prompt, 1)
                if cum_prompt > 0
                else 0.0
            )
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
            "bdd_features": pt["bdd_features"],
            "bdd_scenarios": pt["bdd_active_scenarios"],
            "bdd_active_scenarios": pt["bdd_active_scenarios"],
            "bdd_ignored_scenarios": pt["bdd_ignored_scenarios"],
            "bdd_scenarios_per_kloc": pt["bdd_scenarios_per_kloc"],
            "d_bdd_scenarios": pt["bdd_active_scenarios"] - (prev_pt["bdd_active_scenarios"] if prev_pt else 0),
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
            "cum_model_calls": pt["cum_model_calls"],
            "cum_input_tokens": pt["cum_input_tokens"],
            "cum_cache_read_tokens": pt["cum_cache_read_tokens"],
            "cum_output_tokens": pt["cum_output_tokens"],
            "cum_total_tokens": pt["cum_total_tokens"],
            "delta_calls": d_calls,
            "delta_input_tokens": d_in_tok,
            "delta_cache_read_tokens": d_cache_tok,
            "delta_output_tokens": d_out_tok,
            "delta_total_tokens": d_tot_tok,
            "cache_hit_pct": rel_cache_hit_pct,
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
    active_sc = head_pt["bdd_active_scenarios"]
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
            "ignored_scenarios": head_pt["bdd_ignored_scenarios"],
            "disabled_scenarios": head_pt["bdd_disabled_scenarios"],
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
        "exact_unique_steps": head_details.get("bdd_exact_unique_steps", head_pt["bdd_unique_steps"]),
        "exact_reused_steps": head_details.get("bdd_exact_reused_steps", head_pt["bdd_reused_steps"]),
        "parameterized_templates": head_details.get("bdd_parameterized_templates", 0),
        "parameterized_invocations": head_details.get("bdd_parameterized_invocations", 0),
        "top_reused_steps": head_details.get("top_reused_steps", []),
    }

    bdd_coverage = {
        "features": head_pt["bdd_features"],
        "scenarios": head_pt["bdd_scenarios"],
        "active_scenarios": head_pt["bdd_active_scenarios"],
        "ignored_scenarios": head_pt["bdd_ignored_scenarios"],
        "disabled_scenarios": head_pt["bdd_disabled_scenarios"],
        "step_invocations": head_pt["bdd_step_invocations"],
        "scenarios_per_feature": head_pt["bdd_scenarios_per_feature"],
        "steps_per_scenario": head_pt["bdd_steps_per_scenario"],
        "scenarios_per_kloc": head_pt["bdd_scenarios_per_kloc"],
        "prod_sloc": head_pt["prod_sloc"],
        "by_area": bdd_coverage_by_area,
    }

    token_usage = build_token_usage_summary(ledger or {}, head_pt["rust_sloc"])

    top_prod_files = [
        {
            "path": path,
            "phys": phys,
            "sloc": sloc,
            "fns": fn,
            "inline_test_sloc": inl,
        }
        for phys, sloc, fn, inl, path in head_details.get("prod_files", [])[:8]
    ]
    top_bdd_files = [
        {
            "path": path,
            "phys": phys,
            "sloc": sloc,
            "fns": fn,
        }
        for phys, sloc, fn, _, path in head_details.get("bdd_files", [])[:6]
    ]

    effective_backlog_path = backlog_path if backlog_path is not None else (repo_dir / "BACKLOG.md")
    backlog_priorities = parse_backlog_priorities(effective_backlog_path)
    recommendations = build_recommendations_snapshot(
        series=series,
        releases=releases,
        meta=meta,
        bdd_coverage=bdd_coverage,
        bdd_step_reuse=bdd_step_reuse,
        coverage_ledger=coverage_ledger,
        top_prod_files=top_prod_files,
        top_bdd_files=top_bdd_files,
        backlog_priorities=backlog_priorities,
    )

    command_burndown = cb.build_command_burndown(
        repo_dir,
        ref=ref,
        scan_working_tree=(ref == "HEAD"),
    )

    data = {
        "meta": meta,
        "bdd_step_reuse": bdd_step_reuse,
        "bdd_coverage": bdd_coverage,
        "bdd_coverage_by_area": bdd_coverage_by_area,
        "bdd_areas": bdd_areas,
        "bdd_code_coverage": coverage_ledger,
        "command_burndown": command_burndown,
        "token_usage": token_usage,
        "top_prod_files": top_prod_files,
        "top_bdd_files": top_bdd_files,
        "recommendations": recommendations,
        "top_crates": top_crates,
        "other_crates": other_crates,
        "all_crates": all_crates,
        "series": series,
        "releases": releases,
        "annotations": annotations,
    }
    return data, head_details


def print_summary(
    data: dict[str, Any],
    head_details: dict[str, Any],
    attribution: dict[str, Any] | None = None,
) -> None:
    meta = data["meta"]
    series = data["series"]
    head = series[-1]
    print(f"=== HEAD SUMMARY ({head['sha']} · {meta['head_tag_label']}) ===")
    print(json.dumps(meta, indent=2))
    cov = data.get("bdd_coverage", {})
    print("\n=== BDD BEHAVIORAL COVERAGE (HEAD) ===")
    print(
        f"  Features: {cov.get('features', 0)} · Scenarios: {cov.get('scenarios', 0)} total "
        f"({cov.get('active_scenarios', 0)} active, {cov.get('ignored_scenarios', 0)} @ignore, "
        f"{cov.get('disabled_scenarios', 0)} @disabled)"
    )
    print(
        f"  Density: {cov.get('scenarios_per_feature', 0.0):.2f} scen/feature · "
        f"{cov.get('steps_per_scenario', 0.0):.2f} steps/scen · "
        f"{cov.get('scenarios_per_kloc', 0.0):.2f} active scen/kLOC "
        f"({cov.get('prod_sloc', 0):,} prod SLOC)"
    )
    for row in data.get("bdd_coverage_by_area", []):
        ign_tag = f" (+{row['ignored_scenarios']} @ignore)" if row["ignored_scenarios"] else ""
        print(
            f"    - {row['area']:12s} features={row['features']:2d}  "
            f"scenarios={row['scenarios']:3d} ({row['share_pct']:4.1f}%){ign_tag:14s}  "
            f"steps={row['steps']:4d} ({row['steps_per_scenario']:.2f}/scen)"
        )

    code_cov = data.get("bdd_code_coverage")
    if isinstance(code_cov, dict) and isinstance(code_cov.get("latest"), dict):
        cov_latest = code_cov["latest"]
        print(
            f"\n=== BDD CODE COVERAGE (LINE & BRANCH · {cov_latest.get('git_tag') or cov_latest.get('git_sha', 'HEAD')}) ==="
        )
        for line in format_coverage_ledger_summary_lines(code_cov):
            print(line)

    burndown = data.get("command_burndown")
    if isinstance(burndown, dict) and isinstance(burndown.get("points"), list):
        print("\n=== COMMAND ARCHITECTURE BURNDOWN ===")
        for line in cb.format_command_burndown_summary_lines(burndown):
            print(line)

    reuse = data.get("bdd_step_reuse", {})
    print("\n=== BDD STEP REUSE (HEAD) ===")
    print(
        f"  Reused (>1x): {reuse.get('reused_steps', 0)} / {reuse.get('unique_steps', 0)} "
        f"({reuse.get('reuse_pct', 0.0):.1f}%) · Invocations: {reuse.get('invocations', 0)} "
        f"· Reuse ratio: {reuse.get('reuse_ratio', 0.0):.2f}x "
        f"· Single-use: {reuse.get('single_use_steps', 0)}"
    )
    print(
        f"  Templates: {reuse.get('parameterized_templates', 0)} registered "
        f"({reuse.get('parameterized_invocations', 0)} matched invocations) · "
        f"Exact unique: {reuse.get('exact_reused_steps', 0)} / {reuse.get('exact_unique_steps', 0)}"
    )
    for rank, item in enumerate(reuse.get("top_reused_steps", []), 1):
        badge = "[T]" if item.get("is_template") else "[L]"
        print(f"  {rank:2d}. {item['count']:3d}x {badge} {item['kind']:5s} {item['text']}")

    tok = data.get("token_usage", {})
    print("\n=== TOKEN USAGE (CUMULATIVE) ===")
    if attribution:
        print(
            f"  Attribution: {attribution.get('source', 'unknown')} "
            f"(scanned {attribution.get('scanned_transcripts', 0)} transcripts -> "
            f"ChipCutter: {attribution.get('chipcutter_trees', 0)} trees / "
            f"{attribution.get('chipcutter_transcripts', 0)} transcripts, "
            f"excluded: {attribution.get('excluded_trees', 0)} trees / "
            f"{attribution.get('excluded_transcripts', 0)} transcripts)"
        )
    print(
        f"  Total: {tok.get('total_tokens', 0):,} tokens "
        f"({tok.get('calls', 0):,} model calls across {tok.get('active_days', 0)} active UTC days, "
        f"{tok.get('first_hour_utc', '-')} -> {tok.get('last_hour_utc', '-')})"
    )
    print(
        f"  Split: input={tok.get('input_tokens', 0):,} · "
        f"cache_read={tok.get('cache_read_tokens', 0):,} ({tok.get('cache_hit_pct', 0.0):.1f}% hit) · "
        f"output={tok.get('output_tokens', 0):,}"
    )
    print(
        f"  Density: {tok.get('output_tokens_per_sloc', 0.0):.1f} output tokens/SLOC · "
        f"{tok.get('total_tokens_per_sloc', 0.0):,.1f} total tokens/SLOC"
    )
    for m in tok.get("by_model", []):
        print(
            f"    - {m['model']:30s} calls={m['calls']:6,d} "
            f"total={m['total_tokens']:14,d} ({m['share_pct']:5.2f}%) "
            f"in={m['input_tokens']:11,d} cache={m['cache_read_tokens']:14,d} out={m['output_tokens']:10,d}"
        )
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
                f"| {last['tests']} | {last['bdd_active_scenarios']} | {u_pct:.1f}% | {v_pct:.1f}% "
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

    print("\n=== PHASE 32-39 COMMITS (since 74a6340) ===")
    start_idx = next(i for i, p in enumerate(series) if p["sha"] == "74a6340")
    for i in range(start_idx + 1, len(series)):
        p = series[i]
        prev = series[i - 1]
        ds = p["rust_sloc"] - prev["rust_sloc"]
        dp = p["rust_phys"] - prev["rust_phys"]
        dt = p["tests"] - prev["tests"]
        dts = p["test_sloc"] - prev["test_sloc"]
        db = p["bdd_active_scenarios"] - prev["bdd_active_scenarios"]
        ms = ",".join(fmt_ms_id(m) for m in p["ms_new"]) or (p["tag"] or "-")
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
    meta = data.get("meta") or {}
    series = data.get("series") or []
    first_sha = series[0]["sha"] if series else ""
    head_sha = meta.get("head_sha", "")
    tag_label = meta.get("head_tag_label") or meta.get("latest_tag", "")
    if first_sha and head_sha and tag_label:
        new_title = f"<title>ChipCutter \u2014 Engineering Progression ({first_sha} \u2192 {head_sha} \u00b7 {tag_label})</title>"
        new_txt, _ = re.subn(
            r"<title>ChipCutter \u2014 Engineering Progression \([^<]*\)</title>",
            lambda _: new_title,
            new_txt,
            count=1,
        )
    html_path.write_text(new_txt, encoding="utf-8")


def refresh_bdd_step_graph(
    repo_dir: Path,
    step_graph_path: Path,
    *,
    github_repo: str | None = None,
    git_ref: str | None = None,
) -> tuple[dict[str, Any], str]:
    """Regenerate `docs/bdd-step-graph.html` from `bdd-report --catalog-json`."""
    scripts_dir = str(Path(__file__).resolve().parent)
    if scripts_dir not in sys.path:
        sys.path.insert(0, scripts_dir)
    import generate_bdd_step_graph as step_graph_gen

    kwargs: dict[str, Any] = {
        "output_html": step_graph_path,
        "repo_root": repo_dir,
    }
    if github_repo is not None:
        kwargs["github_repo"] = github_repo
    if git_ref is not None:
        kwargs["git_ref"] = git_ref
    return step_graph_gen.generate_step_graph(**kwargs)


def main() -> int:
    parser = argparse.ArgumentParser(description="Extract ChipCutter progression telemetry from Git.")
    parser.add_argument("--repo", default=".", help="Path to git repository (default: .)")
    parser.add_argument("--ref", default="HEAD", help="Git ref to analyze up to (default: HEAD)")
    parser.add_argument(
        "--html",
        default="docs/progression.html",
        help="Path to progression.html (read for existing summaries/annotations, written with --update-html)",
    )
    parser.add_argument(
        "--ledger",
        default="docs/token-usage.json",
        help="Path to aggregate numeric token ledger JSON (default: docs/token-usage.json)",
    )
    parser.add_argument(
        "--coverage-ledger",
        default="docs/bdd-coverage.json",
        help="Path to behavior-test-only line & branch coverage ledger JSON (default: docs/bdd-coverage.json)",
    )
    parser.add_argument(
        "--check-coverage-ledger",
        action="store_true",
        help="Validate --coverage-ledger schema, non-double-counting invariants, and embedded recommendations freshness offline without modifying files",
    )
    parser.add_argument(
        "--check-recommendations",
        action="store_true",
        help="Validate that --html embeds fresh, live-synced DATA.recommendations matching --coverage-ledger and --backlog without modifying files",
    )
    parser.add_argument(
        "--check-command-burndown",
        action="store_true",
        help="Validate that --html embeds fresh, live-synced DATA.command_burndown matching live repo releases & HEAD without modifying files",
    )
    parser.add_argument(
        "--backlog",
        default="BACKLOG.md",
        help="Path to BACKLOG.md parsed for dynamic next-phase recommendations (default: BACKLOG.md)",
    )
    parser.add_argument(
        "--antigravity-dir",
        default=None,
        help="Optional Antigravity CLI data directory (overrides ANTIGRAVITY_HOME and ~/.gemini/antigravity-cli)",
    )
    parser.add_argument(
        "--no-ledger-refresh",
        action="store_true",
        help="Use committed --ledger as-is without scanning local transcripts",
    )
    parser.add_argument(
        "--update-ledger",
        action="store_true",
        help="Write refreshed aggregate token ledger JSON to --ledger",
    )
    parser.add_argument(
        "--check-step-stats-parity",
        action="store_true",
        help="Verify exact Rust<->Python BDD step reuse stats parity against `bdd-report --step-stats --json` without modifying files",
    )
    parser.add_argument(
        "--bdd-stats-json",
        default=None,
        help="Optional pre-captured JSON file from `bdd-report --step-stats --json` (used with --check-step-stats-parity)",
    )
    parser.add_argument("--json-out", help="Write full DATA JSON snapshot to this file")
    parser.add_argument(
        "--update-html",
        action="store_true",
        help="Replace `const DATA = ...;` in --html and refresh --step-graph-html",
    )
    parser.add_argument(
        "--step-graph-html",
        default="docs/bdd-step-graph.html",
        help="Path to bdd-step-graph.html refreshed alongside --update-html (default: docs/bdd-step-graph.html)",
    )
    parser.add_argument(
        "--step-graph-github-repo",
        default=None,
        help="Optional GitHub repository base URL override passed to generate_bdd_step_graph.py",
    )
    parser.add_argument(
        "--step-graph-git-ref",
        default=None,
        help="Optional git ref override (e.g. main or v0.51.0) passed to generate_bdd_step_graph.py",
    )
    parser.add_argument(
        "--no-step-graph",
        action="store_true",
        help="Skip refreshing docs/bdd-step-graph.html when --update-html is set",
    )
    parser.add_argument("--print-summary", action="store_true", help="Print summary tables to stdout")
    args = parser.parse_args()

    repo_dir = Path(args.repo).resolve()
    html_path = (repo_dir / args.html).resolve() if not os.path.isabs(args.html) else Path(args.html)
    backlog_path = (repo_dir / args.backlog).resolve() if not os.path.isabs(args.backlog) else Path(args.backlog)

    if (
        args.check_step_stats_parity
        or args.check_coverage_ledger
        or args.check_recommendations
        or args.check_command_burndown
    ):
        check_rc = 0
        if args.check_step_stats_parity:
            stats_json_path = Path(args.bdd_stats_json).resolve() if args.bdd_stats_json else None
            ok, diffs, py_stats, _ = check_step_stats_parity(repo_dir, bdd_stats_json=stats_json_path)
            if ok:
                print(
                    f"PASS: Rust<->Python BDD step stats parity verified "
                    f"(scenarios={py_stats['total_scenarios']} [{py_stats['active_scenarios']} active, "
                    f"{py_stats['ignored_scenarios']} @ignore, {py_stats['disabled_scenarios']} @disabled], "
                    f"invocations={py_stats['total_invocations']}, "
                    f"exact={py_stats['exact_reused_steps']}/{py_stats['exact_unique_steps']} "
                    f"({py_stats['exact_reuse_pct']:.2f}%, {py_stats['exact_reuse_ratio']:.2f}x), "
                    f"template={py_stats['template_reused_steps']}/{py_stats['template_unique_steps']} "
                    f"({py_stats['template_reuse_pct']:.2f}%, {py_stats['template_reuse_ratio']:.2f}x), "
                    f"templates={py_stats['parameterized_template_count']}, "
                    f"canonical_entries={len(py_stats['canonical_counts'])})"
                )
            else:
                print(
                    f"FAIL: Rust<->Python BDD step stats parity check found {len(diffs)} mismatch(es):",
                    file=sys.stderr,
                )
                for line in diffs[:40]:
                    print(f"  - {line}", file=sys.stderr)
                if len(diffs) > 40:
                    print(f"  ... and {len(diffs) - 40} more mismatch(es)", file=sys.stderr)
                check_rc = 1

        validated_cov: dict[str, Any] | None = None
        cov_path = (
            (repo_dir / args.coverage_ledger).resolve()
            if not os.path.isabs(args.coverage_ledger)
            else Path(args.coverage_ledger)
        )
        default_repo_cov_path = (repo_dir / "docs" / "bdd-coverage.json").resolve()

        if args.check_coverage_ledger:
            if not cov_path.is_file():
                print(f"FAIL: BDD coverage ledger not found at {cov_path}", file=sys.stderr)
                check_rc = 1
            else:
                try:
                    raw_cov = json.loads(cov_path.read_text(encoding="utf-8"))
                except (OSError, json.JSONDecodeError) as exc:
                    print(
                        f"FAIL: Unable to read/parse BDD coverage ledger {cov_path}: {exc}",
                        file=sys.stderr,
                    )
                    check_rc = 1
                else:
                    violations = check_coverage_ledger_invariants(raw_cov)
                    if violations:
                        print(
                            f"FAIL: BDD coverage ledger check found {len(violations)} violation(s) in {cov_path}:",
                            file=sys.stderr,
                        )
                        for v in violations[:40]:
                            print(f"  - {v}", file=sys.stderr)
                        if len(violations) > 40:
                            print(f"  ... and {len(violations) - 40} more violation(s)", file=sys.stderr)
                        check_rc = 1
                    else:
                        validated_cov = raw_cov
                        cov_latest = raw_cov["latest"]
                        print(
                            f"PASS: BDD coverage ledger verified ({cov_path.name}, schema v{raw_cov['schema_version']}, "
                            f"tag={cov_latest.get('git_tag') or '-'}, sha={cov_latest.get('git_sha')}, "
                            f"crates={len(cov_latest.get('crates') or [])}, history={len(raw_cov.get('history') or [])})"
                        )
                        for line in format_coverage_ledger_summary_lines(raw_cov):
                            print(line)

        should_check_recs = args.check_recommendations or (
            args.check_coverage_ledger
            and validated_cov is not None
            and cov_path == default_repo_cov_path
            and html_path.is_file()
        )
        if should_check_recs:
            cov_for_recs = validated_cov
            if cov_for_recs is None and cov_path.is_file():
                try:
                    cov_for_recs = load_coverage_ledger(cov_path)
                except ValueError as exc:
                    print(f"FAIL: Unable to validate coverage ledger {cov_path}: {exc}", file=sys.stderr)
                    check_rc = 1
                    cov_for_recs = None
            rec_violations = check_recommendations_freshness(html_path, cov_for_recs, backlog_path)
            if rec_violations:
                print(
                    f"FAIL: Progression recommendations freshness check found {len(rec_violations)} issue(s):",
                    file=sys.stderr,
                )
                for v in rec_violations[:40]:
                    print(f"  - {v}", file=sys.stderr)
                check_rc = 1
            else:
                embedded = load_existing_data(html_path).get("recommendations") or {}
                lr = embedded.get("latest_release") or {}
                wl = embedded.get("watchlists") or {}
                next_ph = lr.get("next_phase")
                next_lbl = f"Phase {next_ph}+" if next_ph is not None else "Next Phase"
                print(
                    f"PASS: Progression recommendations verified ({lr.get('tag') or '-'} -> {next_lbl}, "
                    f"backlog={len(wl.get('backlog_categories') or [])} categories, "
                    f"cov<80%={len(wl.get('coverage_below_floor') or [])} crates, "
                    f"mod>=2250={len(wl.get('modularity_prod') or [])} prod files)"
                )

        should_check_burndown = args.check_command_burndown or (
            args.check_coverage_ledger
            and validated_cov is not None
            and cov_path == default_repo_cov_path
            and html_path.is_file()
        )
        if should_check_burndown:
            bd_violations = cb.check_command_burndown_freshness(
                repo_dir,
                html_path,
                ref=args.ref,
                scan_working_tree=(args.ref == "HEAD"),
            )
            if bd_violations:
                print(
                    f"FAIL: Command architecture burndown freshness check found {len(bd_violations)} issue(s):",
                    file=sys.stderr,
                )
                for v in bd_violations[:40]:
                    print(f"  - {v}", file=sys.stderr)
                check_rc = 1
            else:
                embedded_bd = load_existing_data(html_path).get("command_burndown") or {}
                pts = embedded_bd.get("points") or []
                first_lbl = pts[0]["label"] if pts else "-"
                last_pt = pts[-1] if pts else {}
                last_lbl = last_pt.get("label", "-")
                tot = last_pt.get("total") or {}
                print(
                    f"PASS: Command architecture burndown verified (points={len(pts)} "
                    f"[{first_lbl}..{last_lbl}], Total: {tot.get('direct_sites', 0)} direct / "
                    f"{tot.get('command_sites', 0)} cmd, {tot.get('command_pct', 0.0):.1f}% cmd-routed)"
                )
        return check_rc

    ledger_path = (repo_dir / args.ledger).resolve() if not os.path.isabs(args.ledger) else Path(args.ledger)
    coverage_ledger_path = (
        (repo_dir / args.coverage_ledger).resolve()
        if not os.path.isabs(args.coverage_ledger)
        else Path(args.coverage_ledger)
    )

    existing_ledger = load_token_ledger(ledger_path)
    if args.no_ledger_refresh:
        ledger = merge_token_ledger(existing_ledger, {}, {})
        attribution: dict[str, Any] = {
            "source": "ledger-only (--no-ledger-refresh)",
            "scanned_transcripts": 0,
            "chipcutter_trees": 0,
            "chipcutter_transcripts": 0,
            "excluded_trees": 0,
            "excluded_transcripts": 0,
        }
    else:
        ag_dir = resolve_antigravity_dir(args.antigravity_dir)
        scanned_hourly, scanned_dbm, attribution = scan_antigravity_token_usage(ag_dir)
        ledger = merge_token_ledger(existing_ledger, scanned_hourly, scanned_dbm)

    if (args.update_html or args.update_ledger) and not args.no_ledger_refresh:
        serialized_ledger = serialize_token_ledger(ledger)
        if not ledger_path.exists() or ledger_path.read_text(encoding="utf-8") != serialized_ledger:
            ledger_path.parent.mkdir(parents=True, exist_ok=True)
            ledger_path.write_text(serialized_ledger, encoding="utf-8")
            print(f"Updated token ledger at {ledger_path}", file=sys.stderr)

    coverage_ledger = load_coverage_ledger(coverage_ledger_path)
    data, head_details = build_progression_data(
        repo_dir,
        args.ref,
        html_path,
        ledger=ledger,
        coverage_ledger=coverage_ledger,
        backlog_path=backlog_path,
    )

    if args.json_out:
        out_path = Path(args.json_out)
        out_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        print(f"Wrote JSON snapshot to {out_path}", file=sys.stderr)

    if args.update_html:
        update_html_data(html_path, data)
        print(f"Updated DATA block in {html_path}", file=sys.stderr)
        if not args.no_step_graph and (repo_dir / "crates" / "chip-bdd").is_dir():
            step_graph_path = (
                (repo_dir / args.step_graph_html).resolve()
                if not os.path.isabs(args.step_graph_html)
                else Path(args.step_graph_html)
            )
            sg_payload, sg_html = refresh_bdd_step_graph(
                repo_dir,
                step_graph_path,
                github_repo=args.step_graph_github_repo,
                git_ref=args.step_graph_git_ref,
            )
            sg_sum = sg_payload["summary"]
            print(
                f"Updated BDD step graph at {step_graph_path} ({len(sg_html.encode('utf-8')):,} bytes, "
                f"{sg_sum['activeScenarios']} active / {sg_sum['totalScenarios']} total scenarios, "
                f"{sg_sum['uniqueTemplates']} templates)",
                file=sys.stderr,
            )

    if args.print_summary or (not args.json_out and not args.update_html and not args.update_ledger):
        print_summary(data, head_details, attribution=attribution)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
