# ChipCutter Codebase Audit & Refactoring Playbook

This guide defines the repeatable, evidence-driven architectural and refactoring audit methodology for the 21-crate ChipCutter workspace. It captures the exact 5-axis audit discipline used between major release phases (such as the pre-Phase 37 cleanup waves and Sawtooth hygiene passes) to keep production crates, multi-surface automation, and the 4-driver BDD harness modular, consistent, and free of release-history leakage.

It is written for both **human contributors** and **AI coding/audit agents** (especially foreground coordinators dispatching read-only research sweeps before proposing refactoring waves).

> [!IMPORTANT]
> **Non-Negotiable Rule — Read-Only Audit First, Evidence Over Guesswork:** Perform the entire audit **read-only** with zero edits to source code, `.feature` files, or documentation. Every finding must cite exact `path:line` locations and empirical counts produced by live commands—never estimates, paraphrased symbol names, or unverified assumptions. Do not start behavioral changes, cross-surface schema changes, or [`behavior/RULES.md`](behavior/RULES.md) Rule 5 `.feature` edits without explicit user approval.

---

## When to Run This Audit

Run a full or targeted 5-axis audit whenever any of the following triggers occur:

- **Pre-Phase Gate:** Before kicking off a new major phase or high-churn milestone sequence.
- **Post-Milestone Hygiene ("Sawtooth Pass"):** After a burst of feature milestones adds significant SLOC across multiple crates.
- **Guardrail Watch Thresholds:** Whenever any shipped production `.rs` file or `crates/chip-bdd/src/**/*.rs` file approaches or exceeds the `2,500` physical LOC upper watch ceiling (indicating a candidate for conceptual decomposition), workspace `avg_fn_cx` approaches `5.00`, BDD step reuse stagnates, or a new execution surface / MCP / CLI capability is added.

---

## Axis 1 — Release-Management & History Naming Leakage Audit

### 1.1 Why Domain Naming Matters

Production crates and test harnesses must be named for **stable CNC/CAM domain concepts** (`orientation_workholding`, `fixture_plate`, `global_tools_derived_presets`, `cam_rotary`, `keepout_reach`) rather than transient project-management history (`phase34*`, `m127*`, `*_mig`, `*_ext`). Release-history names rot as later phases extend the same subsystems, obscure where a capability actually lives, and encourage copy-pasted vertical silos instead of cohesive modules.

### 1.2 Scope & Exemptions

- **Primary scan targets:**
  - `crates/chip-bdd/src/` (filenames, `mod` declarations, world state structs/fields, step/workflow functions, and doc comments).
  - Shipped library & binary crates (`crates/*/src/` across all 20 shipped crates).
  - Crate integration tests (`crates/*/tests/`) — catalog milestone-prefixed integration test files (`m101_*.rs`, `m127_*.rs`, `phase37_*.rs`) separately so they can be renamed to domain names opportunistically without conflating them with shipped library or `chip-bdd` harness leakage.
- **Explicit exemptions (NOT leakage):**
  - Roadmap, backlog, and planning history: [`specs/10-roadmap.md`](specs/10-roadmap.md), [`BACKLOG.md`](BACKLOG.md), [`PLANNING.md`](PLANNING.md), `plans/**/*.md`, [`docs/progression-analysis.md`](docs/progression-analysis.md), [`docs/progression.html`](docs/progression.html), and Git commit messages.
  - Persistence backward-compatibility comments referencing wire formats (`schema_version = 1 / 2`).
  - Standard CNC/G-code tokens (`M0`, `M3`, `M5`, `M6`, `M8`, `M9`, `M30`, `G54`–`G59`) and metric fastener threads (`M3`, `M6`, `M8`, `M10`).

### 1.3 Concrete Audit Commands

```bash
# 1. File-name leakage in chip-bdd and shipped crates
find crates -path '*/src/*' -type f -name '*.rs' \
  | grep -E '(phase[0-9]{2}|(^|/|_)m[0-9]{2,3}(_|\.)|_mig\.rs$|_ext\.rs$|extended\.rs$)' \
  | sort

# 2. Phase-number identifiers & stale doc comments
rg -n -i 'phase[ _-]?[0-9]{2}\b' crates/chip-bdd/src/ crates/*/src/

# 3. Milestone IDs (M20–M999 / m20–m999, excluding M0–M9 G-code & metric thread sizes)
rg -n '\b[mM]([2-9][0-9]|[1-9][0-9]{2})\b' crates/chip-bdd/src/ crates/*/src/

# 4. Migration and incremental-extension suffixes
rg -n '([a-z0-9_]+_mig|[a-z0-9_]+_ext)\b' crates/chip-bdd/src/ crates/*/src/

# 5. Stale numbered-scenario or step-state doc tags
rg -n -i '(Scenario\s+[0-9]+\s+state|Step\s+[0-9]+\s+state|Scenario\s+#?[0-9]+)' crates/chip-bdd/src/

# 6. Inventory milestone-prefixed integration test files (separate lower-priority bucket)
find crates -path '*/tests/*.rs' \
  | grep -E '(phase[0-9]{2}|(^|/|_)m[0-9]{2,3}_)' \
  | sort
```

### 1.4 Target Domain Taxonomy

When proposing renames, map every hit to a concrete, stable CNC/CAM domain name:

| Leakage Pattern | Example Smell | Target Domain Name / Action |
|---|---|---|
| Phase-prefixed module/state | `phase34_orientation.rs`, `Phase34State` | `orientation_workholding.rs`, `OrientationWorkholdingState` |
| Milestone-prefixed module/helper | `m124_m127_tools.rs`, `m109_fixture_plate` | `global_tools_derived_presets.rs`, `fixture_plate` |
| Migration suffix (`*_mig`) | `steps/post_mig.rs`, `cad_mig` | Merge into canonical domain module (`steps/post/`, `steps/cad/`) |
| Incremental catch-all (`*_ext` / `extended.rs`) | `steps/cam_ext.rs`, `steps/gui/extended.rs` | Split or rename by concrete capability (e.g., `chamfer_and_vcarve.rs`, `workspace_polish.rs`, `viewport_and_hover.rs`) |
| Stale scenario doc tag | `/// Scenario 1 state` | Describe the actual invariant or domain state (e.g., `/// Active setup WCS and stock transform state`) |

---

## Axis 2 — BDD Step Composition, `BddDriver` Surface, & Shared Builder Audit (`crates/chip-bdd/` & `behavior/`)

`crates/chip-bdd/` enforces behavioral parity across three drivers (`InProcess`, `CLI`, `GUI`) against [`behavior/`](behavior/RULES.md). Audit all three layers below.

### 2.1 `BddDriver` Trait Surface Classification

Inspect `pub trait BddDriver` in [`crates/chip-bdd/src/driver/mod.rs`](crates/chip-bdd/src/driver/mod.rs) and classify **every** trait method into one of four tiers:

| Tier | Description | Examples | Audit Verdict |
|---|---|---|---|
| **1. Capability Guards** | Driver identity and surface-applicability checks | `kind`, `require_gui`, `require_in_process_only` | Healthy — keep minimal and explicit. |
| **2. Atomic Single-Action Primitives** | 1:1 user-observable actions implemented cleanly across `InProcess`, `CLI`, and `GUI` | `import_step`, `validate_project`, `simulate_setup`, `post_project_setup`, `edit_operation_stepdown`, `set_sketch_entity_construction` | **Target steady state.** |
| **3. Semi-Bundled Composites** | Multi-step operations that map to one cohesive user-facing command or wizard dialog | `run_flip_jig_wizard`, `run_soft_jaw_wizard`, `pack_and_unpack_bundle` | Acceptable **only** when backed by a single cohesive CLI command / GUI wizard; otherwise flag for splitting. |
| **4. Vertical-Slice Super-Methods** | Scenario-specific end-to-end runners bundling setup + mutate + generate + simulate + assert inside all 3 drivers | Any `exercise_*`, `run_*_scenario`, `verify_*_flow` on `BddDriver` | **Red flag / regression.** Must be decomposed into Tier 2 atomic primitives orchestrated by shared `crates/chip-bdd/src/workflows/` modules so driver files stay thin and non-duplicated. |

```bash
# Count and list all BddDriver trait methods
awk '/pub trait BddDriver/,/^}/' crates/chip-bdd/src/driver/mod.rs | grep -n 'fn '

# Flag potential vertical-slice regressions on BddDriver or in driver/{in_process,cli,gui}/
rg -n 'fn (exercise_|run_.*scenario|verify_.*flow|test_)' crates/chip-bdd/src/driver/

# Measure driver layer weight vs. shared workflows
wc -l crates/chip-bdd/src/driver/{in_process,cli,gui}/*.rs crates/chip-bdd/src/workflows/*.rs | sort -n
```

### 2.2 Gherkin Scenarios (`behavior/**/*.feature`) & Step Library (`crates/chip-bdd/src/steps/`)

Audit both the Gherkin feature files and their Rust step bindings:

1. **Step Reuse Ratio, Parameterized Template Health, & Compound Step Detection:**
   - **Automated Historical & Live Template Telemetry:** Template-aware BDD step reuse statistics (`bdd_reused_steps`, `bdd_step_reuse_pct`, `bdd_reuse_ratio`, `bdd_step_invocations`, `bdd_unique_steps`, parameterized templates `[T]`, and BDD behavioral coverage/area metrics) are tracked across full Git history in [`scripts/update_progression.py`](scripts/update_progression.py), [`docs/progression.html`](docs/progression.html), and [`docs/progression-analysis.md`](docs/progression-analysis.md). Run `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats` for live Rust template/audit statistics and `python3 scripts/update_progression.py --check-step-stats-parity` to verify exact Rust↔Python agreement at `HEAD` (plus `python3 scripts/update_progression.py --print-summary` for historical release deltas).
   - **Parameterized Template, Global `kebab-case`, & Contextual Builder Hygiene (`crates/chip-bdd/src/{template.rs,registry.rs,context.rs,steps/params/,steps/simulation/setup_sim.rs}`):**
     - Verify **`0` unused step bindings**, **`0` unused closed-set `StepParam` enum variants**, **`0` non-`kebab-case` `StepParam` variants** (`^[a-z0-9]+(-[a-z0-9]+)*$`, enforced globally by `StepRegistry::validate_templates()` and `is_valid_kebab_case`), zero template ambiguities, strict Rule 1 exclusion of unconstrained `str`/`f64` wildcards, and cohesive domain `StepParam` enums (flag any catch-all mega-enum bundling unrelated actions or concepts).
     - Verify **`0` ambiguous adjacent contextual operation pairs** via `no_ambiguous_adjacent_contextual_ops` (`audit_no_ambiguous_adjacent_contextual_ops` in `crates/chip-bdd/tests/behavior_scenarios.rs`).
     - Verify **`WorldCursor` & `ContextSimPlan` hygiene**: confirm `crates/chip-bdd/src/steps/simulation/setup_sim.rs` consumes `world.cursor.sim_plan` via `apply_sim_plan_to_request` with zero cross-module side-channel peeks, contextual `Then` steps resolve contrasted setups/operations via semantic `SetupTag`/`OpTag` lookups rather than fragile positional array indices, multi-model CLI setups register assets in `world.model_files`, and no retired top-level shadow state structs creep back into `BddWorld`.
   - Compute total step lines (`Given`/`When`/`Then`/`And`/`But`), exact and template-aware unique canonical steps, reused steps (`> 1×`), reuse percentage, and reuse ratio (`total / unique`).
   - Flag **compound multi-action `When` steps** (e.g., a single `When` line chaining unrelated actions with ` and ` instead of separate reusable `When`/`And` steps).
   - Flag **multi-invariant `Then` steps** (conflating unrelated postconditions into one bespoke assertion string).
2. **[`behavior/RULES.md`](behavior/RULES.md) Rules 1–7 Compliance:**
   - **Rule 1 (Behaviorally Significant Setup Values):** Flag arbitrary hardcoded dimensions, counts, IDs, or names in `.feature` files when any valid value in the equivalence class behaves identically (should be generated via `GenCtx` at test time).
   - **Rule 2 (Independent Single-Behavior Scenarios):** Flag monolithic mega-scenarios bundling unrelated assertions or preconditions.
   - **Rule 3 (Complete Coverage):** Note missing error/negative paths or branch combinations for recently added features.
   - **Rule 4 (Reusable Step Library):** Prefer canonical phrasing backed by shared step definitions in `crates/chip-bdd/src/steps/common.rs` and domain step modules.
   - **Rule 5 (`.feature` Stability & Review Discipline):**
     - **Internal harness refactors MUST NOT touch any existing `.feature` file.** Renaming `crates/chip-bdd/src/` modules, consolidating `builders/`, moving orchestration into `workflows/`, and replacing vertical-slice `BddDriver` methods with atomic primitives are strictly zero-`.feature`-diff changes.
     - **Legacy `.feature` decompositions or wording changes require explicit user review and approval first**, and once approved must be **isolated into a single dedicated review commit** separate from production or internal harness refactors.
   - **Rule 6 (Persona Vocabulary):** Every `Feature:` header must reference a defined persona under `behavior/personas/`, and steps must not leak crate names, struct names, shader terms, or internal dirty flags.
   - **Rule 7 (User-Available Mechanisms):** Steps should act through real user workflows (import, edit, generate, simulate, post, UI interaction) rather than injecting artificial internal states, except controlled negative fixtures (e.g., malformed files on disk).
3. **`@ignore` & `@disabled` Lifecycle Hygiene:**
   - Verify active parity and zero leftover `@ignore` scenarios before any phase completion or release using `bdd-report`.

```bash
# Step reuse metrics & compound When/Then scan across behavior/**/*.feature
python3 - <<'PY'
import glob, re
from collections import Counter

steps = []
compound_when = []
compound_then = []
for path in sorted(glob.glob("behavior/**/*.feature", recursive=True)):
    cur_kind = None
    with open(path, encoding="utf-8") as f:
        for lineno, raw in enumerate(f, 1):
            m = re.match(r'^\s*(Given|When|Then|And|But)\s+(.+?)\s*$', raw)
            if not m:
                continue
            kw, text = m.group(1), m.group(2)
            if kw in ("Given", "When", "Then"):
                cur_kind = kw
            steps.append(text)
            if cur_kind == "When" and " and " in text:
                compound_when.append((path, lineno, text))
            if cur_kind == "Then" and text.count(" and ") >= 2:
                compound_then.append((path, lineno, text))

counts = Counter(steps)
single_use = sum(1 for c in counts.values() if c == 1)
print(f"Total steps: {len(steps)}, Unique: {len(counts)}, Reuse ratio: {len(steps)/max(1,len(counts)):.2f}x, Single-use: {single_use} ({100*single_use/max(1,len(counts)):.1f}%)")
print(f"Potential compound When steps (' and '): {len(compound_when)}")
for p, l, t in compound_when[:25]:
    print(f"  {p}:{l}: {t}")
print(f"Potential multi-invariant Then steps (2+ ' and '): {len(compound_then)}")
for p, l, t in compound_then[:25]:
    print(f"  {p}:{l}: {t}")
PY

# Check @ignore / @disabled lifecycle tags and Rule 6 persona headers
rg -n '@(ignore|disabled)\b' behavior/
rg --files-without-match '^\s*As a ' behavior/ -g '*.feature' || true

# Live Rust parameterized template reuse stats, audit health (0 unused bindings / 0 unused variants / 0 non-kebab variants), & Rust<->Python parity
cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity

# Verify mechanical contextual-op contrast audit and global kebab-case / cursor tests
cargo test --locked -p chip-bdd --test behavior_scenarios no_ambiguous_adjacent_contextual_ops

# Check WorldCursor / ContextSimPlan hygiene in setup_sim.rs (flag any cross-module shadow-state peeks)
rg -n 'world\.(cam_|setups_state|keepout_reach|post_state|orientation_workholding)' crates/chip-bdd/src/steps/simulation/setup_sim.rs || true

# Inspect closed-set StepParam enums for cohesion (flag any catch-all mega-enum)
rg -n 'pub enum ' crates/chip-bdd/src/steps/params/

# Full 3-driver parity + zero-@ignore report (authoritative phase-completion gate)
WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
```

### 2.3 Shared Builder Duplication Audit (`crates/chip-bdd/src/builders/`)

Check [`crates/chip-bdd/src/builders/`](crates/chip-bdd/src/builders/mod.rs) (`geometry.rs`, `gui_harness.rs`, `model_archetypes.rs`, `project.rs`, `tools.rs`, `world_context.rs`) against `crates/chip-bdd/src/steps/` and `crates/chip-bdd/src/driver/` for duplicated setup scaffolding:

- Synthetic STEP/mesh/sketch geometry builders (e.g., repeated box/pocket/bore/rotary blank generators).
- Tool, cutter geometry, and cutting-preset constructors.
- Project, setup, stock, WCS, and workholding fixture builders.
- Headless `egui` / `ChipCutterApp` harness setup, frame-pumping loops, and modal/viewport helpers.

```bash
# Find local builder/helper functions across steps/ and driver/ that belong in builders/
rg -n '^\s*(pub(\(crate\))?\s+)?fn\s+(make_|build_|create_|sample_|default_|headless_|pump_)' \
  crates/chip-bdd/src/steps/ crates/chip-bdd/src/driver/

# Detect duplicated headless GUI harness construction outside builders/gui_harness.rs
rg -n 'ChipCutterApp::new|egui::Context::default|run_headless' crates/chip-bdd/src/
```

Any helper pattern duplicated across two or more step or driver modules should be consolidated into `crates/chip-bdd/src/builders/` (with unit tests where non-trivial).

---

## Axis 3 — Workspace-Wide Domain-Summary & Diagnostic-Counting Duplication + Cross-Surface Drift Audit

Audit all **21 workspace crates** defined in [`Cargo.toml`](Cargo.toml):

- **Core geometry, physics, & data crates (16):** `chip-math`, `chip-mesh-io`, `chip-fixtures`, `chip-bvh`, `chip-geom2d`, `chip-cad`, `chip-sketch`, `chip-tools`, `chip-machines`, `chip-cl`, `chip-stock`, `chip-cam`, `chip-sim`, `chip-post`, `chip-gcode`, `chip-project`
- **Demos & automation/UI/test surfaces (5):** `chip-demos`, `chip-mcp`, `chip-cli`, `chip-gui`, `chip-bdd`

### 3.1 Domain-Summary & Diagnostic-Counting Duplication

Search across all 21 crates (including `tests/`) for manual filtering, tallying, or aggregation logic that bypasses canonical domain helpers:

1. **Simulation Diagnostics & Severity Counting:**
   - Canonical source of truth: `SimDiagnosticCounts::from_diagnostics(...)` in [`crates/chip-sim/src/verifier.rs`](crates/chip-sim/src/verifier.rs) and helper methods on `SetupSimulationResult` in [`crates/chip-sim/src/result.rs`](crates/chip-sim/src/result.rs) (`diagnostic_counts()`, `critical_error_count()`, `warning_count()`, `has_critical_errors()`, `passed()`, `count_kind(...)`, `has_issue(...)`, `critical_diagnostics()`, `warning_diagnostics()`, `colliding_fixture_ids()`).
   - Flag manual `.diagnostics.iter().filter(...)` / `.iter().any(...)` loops re-implementing severity or `SimIssueKind` counts.
2. **Fixture Collision-ID Extraction:**
   - Flag manual loops extracting `fixture_id` from `SimIssueKind::FixtureCollision` instead of `SetupSimulationResult::colliding_fixture_ids()`.
3. **Multi-Setup Aggregation:**
   - Inspect how multi-setup simulation counts, removed volumes, cycle times, and pass/warn/fail rollups are aggregated in `chip-cli`, `chip-mcp`, `chip-gui`, and `chip-bdd`. Flag divergent rollup formulas and propose a shared helper in `chip-sim` or `chip-project` when two or more surfaces repeat the same aggregation.
4. **Other Domain Summaries:**
   - Audit advisor/machinability severity counting (`ProjectMachinabilityReport`), validation error/warning grouping (`ProjectValidationReport`), tool/material preset matching, and post-processor split-file/header summaries for duplicated loops across surfaces.

```bash
# 1. Manual simulation diagnostic loops bypassing SimDiagnosticCounts / SetupSimulationResult
rg -n '\.diagnostics\s*\.\s*iter\(' crates/

# 2. Manual SimSeverity / SimIssueKind filtering outside chip-sim
rg -n 'SimSeverity::|SimIssueKind::' crates/ --glob '!crates/chip-sim/**'

# 3. Manual fixture_id extraction from collision diagnostics
rg -n 'FixtureCollision|fixture_id' crates/ --glob '!crates/chip-sim/**'

# 4. Duplicated validation or machinability severity counting across surfaces
rg -n '\.(issues|findings|diagnostics|warnings|errors)\s*\.\s*iter\(\)\s*\.\s*(filter|any|all|count)' crates/
```

### 3.2 Cross-Surface Semantic & Schema Drift Audit

Systematically compare ChipCutter's **five execution surfaces** to ensure identical machining semantics, validation gates, schemas, and defaults:

| Surface | Primary Code Locations |
|---|---|
| **Headless CLI** | `crates/chip-cli/src/` |
| **Standalone MCP Server** | `crates/chip-mcp/src/` (`backend.rs`, `catalog/`, `executor/`, `headless.rs`) |
| **Embedded GUI MCP Bridge** | `crates/chip-gui/src/app/mcp_bridge/` (`dispatch.rs`, `gui_tools.rs`, `helpers.rs`, `jobs.rs`, `schema.rs`, `server.rs`) |
| **Desktop GUI** | `crates/chip-gui/src/panels/`, `crates/chip-gui/src/app/` |
| **Multi-Driver BDD Harness** | `crates/chip-bdd/src/driver/{in_process,cli,gui}/`, `crates/chip-bdd/src/driver/cli/json_dto.rs` |

Check these five drift vectors explicitly:

1. **Warning & Error Gates:** Verify that `validate`, `simulate`, `advisor check`, and `build` apply identical pass/warning/critical criteria across CLI flags (`--strict`, `--strict-physics`), standalone MCP, embedded GUI MCP, GUI banners/diagnostics panels, and BDD assertions.
2. **JSON Response Schemas & Field Names:** Diff serialized DTO fields across `chip-cli` `--json` outputs, `chip-mcp` tool responses/schemas, `chip-gui/src/app/mcp_bridge/schema.rs` + `gui_tools.rs`, and `chip-bdd/src/driver/cli/json_dto.rs`. Flag renamed, missing, or inconsistently typed fields.
3. **Validation Rules & Error Diagnostics:** Confirm core validation rules live in `chip-project` / `chip-cam` / `chip-sim` / `chip-post` rather than being re-checked with diverging predicates inside `chip-cli`, `chip-mcp`, or `chip-gui`.
4. **Default Preset & Fixture Parameters:** Verify that defaults for workholding fixtures (e.g., vises, parallels, V-blocks, 1-2-3 blocks, fixture plates, rotary chucks), stock margins, WCS origin, simulation engine/resolution auto-promotion, and cutting-physics presets come from single canonical constructors/defaults in core crates—never duplicated literals per surface.
5. **Non-Negotiable Dependency Boundaries ([`AGENTS.md`](AGENTS.md) §2):**
   - Confirm UI-agnostic crates (`chip-math` through `chip-mcp`) never depend on `egui`, `eframe`, `egui_tiles`, or `wgpu` (except optional `chip-stock/gpu-compute`).
   - Confirm `chip-post` depends only on `chip-cl`, `chip-tools`, and `chip-math` (never `chip-cam` or CAD crates).
   - Confirm `monstertruck-*` remains strictly encapsulated inside `chip-cad` (as the sole production CAD kernel) and `chip-fixtures` (as the synthetic STEP fixture generator, keeping `chip-bdd` free of direct `monstertruck-*` dependencies).

```bash
# Quick check for forbidden UI/CAD dependency leakage in Cargo.toml manifests
rg -n 'egui|eframe|wgpu' crates/*/Cargo.toml
rg -n 'monstertruck' crates/*/Cargo.toml
rg -n 'chip-cam|chip-cad|chip-sketch' crates/chip-post/Cargo.toml || true

# Compare MCP tool catalogs across standalone chip-mcp and embedded GUI mcp_bridge
rg -n 'fn |"[a-z]+_[a-z_]+"' crates/chip-mcp/src/catalog/ crates/chip-gui/src/app/mcp_bridge/schema.rs
```

---

## Axis 4 — File Modularity, Complexity, & Hygiene Guardrails

### 4.1 File Size Upper Watch Ceiling & Conceptual Decomposition (Physical LOC)

ChipCutter uses **`2,500` physical LOC** as the upper watch ceiling on both shipped production `.rs` files and `crates/chip-bdd/src/**/*.rs` to flag oversized files that may benefit from **conceptual decomposition** (separating distinct domain responsibilities or extracting large inline `#[cfg(test)] mod tests` blocks). Do **not** artificially split cohesive files below `2,500` LOC purely to hit a lower line-count threshold:

- **Within Ceiling (`<= 2,500` physical LOC):** Acceptable; only decompose when a file mixes distinct responsibilities or a large inline `mod tests` block obscures production code.
- **Over Ceiling (`> 2,500` physical LOC):** Flag for conceptual decomposition into cohesive submodules (or sibling `tests.rs` extraction when inline tests account for the bulk of the file).

```bash
# Top 15 shipped production .rs files by physical LOC (excluding chip-bdd and integration tests/)
find crates -path '*/src/*' -type f -name '*.rs' -not -path 'crates/chip-bdd/*' -print0 \
  | xargs -0 wc -l | grep -v ' total$' | sort -nr | head -n 15

# Top 10 chip-bdd .rs files by physical LOC
find crates/chip-bdd/src -name '*.rs' -print0 \
  | xargs -0 wc -l | grep -v ' total$' | sort -nr | head -n 10

# Flag files exceeding the 2,500 LOC upper watch ceiling and list top 5 largest files
python3 - <<'PY'
import glob
def scan(pattern, exclude=None):
    files = []
    for p in sorted(glob.glob(pattern, recursive=True)):
        if exclude and exclude in p:
            continue
        with open(p, encoding="utf-8") as f:
            loc = sum(1 for _ in f)
        files.append((loc, p))
    files.sort(reverse=True)
    over_2500 = [x for x in files if x[0] > 2500]
    return files, over_2500

for label, pat, exc in [
    ("Shipped prod", "crates/*/src/**/*.rs", "crates/chip-bdd/"),
    ("chip-bdd", "crates/chip-bdd/src/**/*.rs", None),
]:
    all_f, over = scan(pat, exc)
    print(f"{label}: {len(all_f)} files | max={all_f[0][0]} ({all_f[0][1]}) | >2500: {len(over)}")
    for loc, p in (over if over else all_f[:5]):
        flag = " [OVER 2500]" if loc > 2500 else ""
        print(f"  {loc:5d}  {p}{flag}")
PY
```

### 4.2 Cyclomatic Complexity (`avg_fn_cx`)

- **Hard ceiling:** workspace **`avg_fn_cx <= 5.00`** (healthy target `< 4.90`).
- Measure canonically (read-only, without `--update-html`) using [`scripts/update_progression.py`](scripts/update_progression.py):

```bash
python3 scripts/update_progression.py --print-summary
```

When `avg_fn_cx` trends upward or a specific crate spikes, inspect the highest-complexity functions inside files over `1,500` LOC and propose cohesive helper extractions.

### 4.3 Static Parity & Hygiene Guard Tests

Run every static guard and record pass/fail counts plus any legacy allowlist entries that can be ratcheted down:

| Guard Test | Exact Command | What It Enforces |
|---|---|---|
| **UI Hygiene Guards** | `cargo test --locked -p chip-gui --test ui_hygiene_guards` | Zero forbidden exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`); capped allowlist for raw `" mm"`/`" mm/min"`/`" mm/rev"` `DragValue::suffix(...)`; `ModalShell`-only `egui::Window::new`; theme-aware `Color32::from_rgb` allowlist in `panels/`. Check whether legacy allowlist caps in [`crates/chip-gui/tests/ui_hygiene_guards.rs`](crates/chip-gui/tests/ui_hygiene_guards.rs) can be reduced. |
| **FXC-Safe WGSL Guard** | `cargo test --locked -p chip-stock --features gpu-compute --lib all_compute_wgsl_shaders_have_fxc_safe_return_paths` | Static DX12/FXC shader hygiene (`assert_fxc_safe_wgsl`) across all 5 GPU compute WGSL shaders in `crates/chip-stock/src/gpu/`. |
| **CLI Reference Docs Parity** | `cargo test --locked -p chip-cli --test cli_docs_parity` | [`docs/cli-reference.md`](docs/cli-reference.md) and [`docs/cli-reference.html`](docs/cli-reference.html) match live `clap` commands, flags, and defaults. |
| **CLI Agent Skill Parity** | `cargo test --locked -p chip-cli --test cli_skill_parity` | [`skills/chipcutter-cli/SKILL.md`](skills/chipcutter-cli/SKILL.md) and domain reference sheets match live `chipcutter` CLI commands and flags. |
| **Docs, Tutorials, & Samples Parity** | `cargo test --locked -p chip-gui --test docs_samples_parity` | Sample Gallery pages/PNGs, contiguous numbered tutorials (`docs/tutorials/00..NN`), starter assets, Markdown relative links, MCP guide links, and compact embedded JPEG thumbnails (`8/8` tests). |

### 4.4 Supply-Chain, Compiler, & Lint Hygiene

Run the workspace lint and supply-chain checks (per [`AGENTS.md`](AGENTS.md) §4) and report any warnings, suppressed dead-code sprawl (`#[allow(dead_code)]`), or overly broad `pub mod` exposure:

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
cargo deny check
cargo deny --no-default-features --features chip-gui/flatpak-portal check

# Audit #[allow(dead_code)] / #[allow(clippy::...)] growth
rg -n '#\[allow\((dead_code|clippy::)' crates/*/src/
```

---

## Axis 5 — Required Audit Report Structure & Execution Rules

### 5.1 Execution Rules

1. **Read-Only Audit Pass First:** Make **zero file modifications** during the audit. Use only read-only commands, searches, metrics scripts, and test/lint/deny checks.
2. **Exact Citations & Empirical Counts:** Every finding must include exact `path:line` (or `path:start-end`) references and exact counts from tool output. Never use vague quantifiers ("a few", "several", "around 2,000 lines").
3. **Concrete Before/After Proposals:** Every recommended refactor must name:
   - Exact files and symbols affected (`before -> after`),
   - Architectural invariants preserved (including "zero `.feature` edits" where applicable), and
   - Exact verification commands to prove zero regressions.
4. **Risk-Ordered Refactoring Waves (Low-Risk First):** Group approved recommendations into small, independently verifiable waves following the proven Wave 1–5 progression:
   - **Wave 1 — Static Guards & Lifecycle Gates:** Tighten CI/BDD `--fail-on-ignored` gates, ratchet `ui_hygiene_guards` allowlists, fix trivial lint/deny/doc-parity items.
   - **Wave 2 — Canonical Domain Helpers & Cross-Surface Convergence:** Centralize duplicated diagnostic counting (`SimDiagnosticCounts` / `SetupSimulationResult`), multi-setup rollups, validation rules, and default constructors across CLI, MCP, GUI, and BDD.
   - **Wave 3 — Release-History Domain Renaming:** Rename `phase*`, `m*`, `*_mig`, and `*_ext` modules/types/functions to stable CNC/CAM domain names (**zero `.feature` edits**).
   - **Wave 4 — Shared Builders & Conceptual Decomposition:** Consolidate duplicated test/BDD builders into `crates/chip-bdd/src/builders/` and conceptually decompose any files exceeding the `2,500` LOC upper watch ceiling (separating distinct responsibilities or extracting heavy inline test blocks where appropriate).
   - **Wave 5 — `BddDriver` Primitive Decomposition & `workflows/`:** Eliminate any vertical-slice `BddDriver` super-methods by lifting orchestration into `crates/chip-bdd/src/workflows/` over atomic driver primitives (**zero `.feature` edits**).
   - **Dedicated Rule 5 Wave (Only If Explicitly Approved):** Any legacy `.feature` scenario decomposition or wording cleanup must be reviewed and approved by the user beforehand and landed in its own dedicated review commit.
5. **Explicit Decision Gate Before Editing:** End every audit report with a concise **Decisions Needed from User** section calling out any Rule 5 `.feature` changes, CLI/MCP JSON schema changes, or behavioral trade-offs. Wait for explicit approval before creating worktrees or modifying code.
6. **Worktree & Linear History Discipline:** Once approved, execute disjoint waves in isolated `git worktree` checkouts (sharing `CARGO_TARGET_DIR`), verify each wave independently, and land linearly via rebase/cherry-pick per [`AGENTS.md`](AGENTS.md) §1.

### 5.2 Required Audit Report Template

Every completed codebase audit must produce a structured Markdown report containing the following sections:

```markdown
# ChipCutter Codebase Audit Report (<date / ref>)

## 1. Executive Health Snapshot
| Metric | Current Value | Guardrail / Target | Status |
|---|---|---|---|
| Max Shipped Prod File LOC | `<N>` (`<path>`) | `<= 2,500` upper watch ceiling (conceptual decomposition) | Pass / Watch / Fail |
| Max `chip-bdd` File LOC | `<N>` (`<path>`) | `<= 2,500` upper watch ceiling (conceptual decomposition) | Pass / Watch / Fail |
| Workspace `avg_fn_cx` | `<X.XX>` | `<= 5.00` hard / `< 4.90` target | Pass / Watch / Fail |
| BDD 3-Driver Parity & `@ignore` | `<pass>/<total>`, `<N>` NYS, `<M>` `@ignore` | `0` NYS, `0` `@ignore` pre-release | Pass / Watch / Fail |
| BDD Step Reuse, Templates, & Contextual Hygiene (`bdd-report --step-stats` & `--check-step-stats-parity`) | `<reused>/<unique>` (`<pct>%`), `<inv>` steps, `<ratio>x`, `<T>` templates, `<0>` unused bindings / `<0>` unused variants / `<0>` non-kebab / `<0>` ambiguous ops | Trend upward via cohesive `kebab-case` templates & `WorldCursor`/`ContextSimPlan`; exact Rust↔Python parity; `0` audit violations | Pass / Watch / Fail |
| Static Guards (`ui_hygiene`, `fxc_wgsl`, `cli_docs`, `cli_skill`, `docs_samples`) | `<pass>/<total>` | `100%` passing | Pass / Fail |
| `cargo clippy` (default + `flatpak-portal`) & `cargo deny` | `<0>` warnings / `<0>` advisories | `0` warnings / `0` advisories | Pass / Fail |

## 2. Axis 1 — Release-History Naming Leakage
| Location (`path:line`) | Current Identifier / File | Leakage Class | Proposed Domain Name | Risk |
|---|---|---|---|---|

## 3. Axis 2 — BDD Composition, `BddDriver` Surface, & Builder Duplication
- **`BddDriver` Trait Classification:** counts by Tier 1 / Tier 2 / Tier 3 / Tier 4 (list every Tier 3–4 method with `path:line`).
- **Step Reuse, Parameterized Templates, Contextual Hygiene, & Rules 1–7:** total steps, exact vs. template-aware unique canonical steps, reuse ratio, single-use `Given` count, parameterized template count & `StepParam` enum cohesion audit (no mega-enums, `0` unused bindings, `0` unused variants, `0` non-`kebab-case` variants, `0` ambiguous adjacent contextual ops via `no_ambiguous_adjacent_contextual_ops`, `--check-step-stats-parity` status), `WorldCursor`/`ContextSimPlan` hygiene (`setup_sim.rs` peek audit & zero retired shadow state regressions), compound `When`/`Then` findings (`path:line`), Rule 1–7 violations, `@ignore`/`@disabled` inventory.
- **Shared Builder Duplication:** table of duplicated helper families (`path:line` occurrences -> proposed `builders/*.rs` home).

## 4. Axis 3 — Domain-Summary Duplication & Cross-Surface Drift
- **Bypassed Canonical Helpers:** table of manual diagnostic/collision/rollup loops (`path:line` -> canonical replacement).
- **Cross-Surface Parity Matrix:** CLI vs. Standalone MCP vs. Embedded GUI MCP vs. Desktop GUI vs. BDD across warning/error gates, JSON DTO fields, validation rules, and default presets (cite exact `path:line` for every divergence).
- **Architectural Boundary Verification:** `AGENTS.md` §2 crate dependency checks.

## 5. Axis 4 — Modularity, Complexity, & Guardrail Health
- Top 10 shipped production `.rs` files and Top 6 `chip-bdd` `.rs` files (physical LOC + inline test share).
- Static guard results and ratchetable `ui_hygiene_guards` allowlist entries.
- Clippy, `cargo deny`, and `#[allow(dead_code)]` inventory.

## 6. Prioritized Refactoring Waves (Low-Risk First)
For each Wave (1..N):
- **Scope & Disjoint Ownership:** exact files/crates touched.
- **Before -> After:** concrete structural change.
- **`.feature` Impact:** `Zero .feature edits` vs. `Requires Rule 5 approval`.
- **Verification Commands:** exact `cargo test` / `bdd-report` / guard commands.

## 7. Open Decisions Requiring User Approval
- Numbered list of explicit yes/no or option decisions (any Rule 5 `.feature` edits, CLI/MCP JSON schema changes, or behavioral trade-offs).
```
