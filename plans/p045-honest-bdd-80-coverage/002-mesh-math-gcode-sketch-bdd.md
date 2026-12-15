[Phase 45 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p45-m2 Implementation Plan — Honest BDD Coverage for `chip-mesh-io`, `chip-math`, `chip-gcode`, & `chip-sketch`

## Goals & Coverage Targets

Eliminate hidden coverage-padding and bundled-fault anti-patterns (`H8`, `H10`, `M4`) while lifting all four foundational geometry, expression, G-code, and 2D sketch crates (`chip-mesh-io`, `chip-math`, `chip-gcode`, `chip-sketch`) cleanly above **80%** combined BDD line coverage (`v0.44.0` baseline from `docs/bdd-coverage.json`, `schema_version = 2`) using strictly literal, single-behavior scenarios wired through `BddDriver`.

| Crate | `v0.44.0` Combined Line % | Covered / Total | Uncovered | Lines Needed for 80% | Est. Honest Lift | Expected Post-Milestone % |
|---|---:|---:|---:|---:|---:|---:|
| `chip-mesh-io` | **63.83%** | `586 / 918` | `332` | **`+149`** | `~225 L` | **~84–88%** |
| `chip-math` | **73.76%** | `1,141 / 1,547` | `406` | **`+97`** | `~175 L` | **~83–87%** |
| `chip-gcode` | **74.66%** | `1,724 / 2,309` | `585` | **`+124`** | `~230 L` | **~84–88%** |
| `chip-sketch` | **76.38%** | `2,458 / 3,218` | `760` | **`+117`** | `~495 L` | **~86–90%** |
| **Milestone Total** | — | **`5,909 / 7,992`** | **`2,083`** | **`+487`** | **`~1,125 L`** | **All 4 crates `>= 83%`** |

Untags **`19` incoming `@ignore` scenarios** across **`4` `.feature` files**:
- `behavior/cad/mesh_format_edge_cases.feature` (`4` scenarios)
- `behavior/gui/formula_functions_and_imperial_units.feature` (`4` scenarios)
- `behavior/simulation/gcode_arcs_cycles_and_headers.feature` (`6` scenarios)
- `behavior/sketches/hershey_fonts_snapping_and_picking.feature` (`5` scenarios)

---

## Stretched-Step Cleanup Plan

Phase 45 includes explicit user-approved refactors (per `behavior/RULES.md` Rule 5) to remove hidden sweeps and bundled fault matrices in lockstep with their honest scenario replacements so coverage rises monotonically without regression:

| Cleanup ID | Step / Feature Location | Implementation Location | Defect Removed & Concrete Refactor |
|---|---|---|---|
| **H8** | `"And I import the obj-ngon-mesh"` in `behavior/cad/mesh_formats_and_errors.feature` | `crates/chip-bdd/src/steps/cad/mesh_formats_p44.rs:341–390` (`when_import_obj_ngon_mesh`) | Delete the hidden inline `ascii_cube.stl` import and the three unasserted `let _ = world.driver.import_mesh(...)` probes (`bad_trunc.stl`, `bad_ascii.stl`, `bad_empty.obj`). Keep `when_import_obj_ngon_mesh` strictly scoped to importing `pentagon_prism.obj`. Genuine ASCII STL parsing, `"solid "`-prefixed binary STL disambiguation, and malformed STL/OBJ/3MF rejections move cleanly into explicit scenarios in `behavior/cad/mesh_format_edge_cases.feature`. |
| **H10** | `"When I place custom-font outline typography with alignment, rotation, and letter spacing"` in `behavior/sketches/sketch_primitives_and_vectors.feature:21` (with single-line Hershey engraving behavior scoped to `behavior/sketches/cam_typography.feature` & `hershey_fonts_snapping_and_picking.feature`) | `crates/chip-bdd/src/steps/sketches_p44.rs:518–550` | Delete the hidden in-process loop over `chip_sketch::HersheyFontKind::ALL` that constructed an ephemeral `SketchLayer` and bypassed `world.driver` inside the custom-font TrueType outline step. Preserve `behavior/sketches/cam_typography.feature` as clean outline + basic single-line engraving, and exercise all four `HersheyFontKind` glyph tables (`SimplexSans`, `DuplexRoman`, `Mono`, `Script`) plus mirrored multi-line signage explicitly through `world.driver` in `behavior/sketches/hershey_fonts_snapping_and_picking.feature`. |
| **M4** | Scenario 2 (`"Standalone backplot surfaces explicit line-numbered diagnostics..."`) in `behavior/simulation/backplot_dialects_and_faults.feature:15–21` | `crates/chip-bdd/src/steps/simulation/backplot_extended.rs` | Decompose the 12-fault-plus-64-MiB-DoS compound scenario in `behavior/simulation/backplot_dialects_and_faults.feature` into focused, single-concern scenarios (syntax/modal/safety parse diagnostics vs. `DEFAULT_MAX_INPUT_BYTES` oversized-file rejection) and align `backplot_extended.rs` so each step checks only what its Gherkin wording declares. Move any purely internal parser edge-case checks not tied to user-visible diagnostics into `crates/chip-gcode` unit tests. |

---

## Honest Step Reuse & Narrow Atomic Step / Enum Design

> [!IMPORTANT]
> **Anti-Pattern Guardrail:** `p45-m2` adds **ZERO** variants to `CliWorkflowKind`, `McpToolGroup`, `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind` compound CRUD macros, or `OpPassModifier` macros, and adds **ZERO** hidden `try_*` side-channel interceptors. Every `StepParam` token is lowercase ASCII `kebab-case` (`^[a-z0-9]+(-[a-z0-9]+)*$`), zero unconstrained `str`/`f64` wildcards are introduced, and arbitrary dimensions/values are generated via `GenCtx` per `behavior/RULES.md` Rules 1–7.

### 1. `chip-mesh-io` (`stl.rs`, `obj.rs`, `threemf.rs`, `lib.rs`)
- **Reused Atomic Steps:** `When I import the {asset:ImportAssetKind}`, `Given {fixture:InvalidAssetFixture} on disk`, `When I attempt to {action:FileLoadAction} the invalid {target:InvalidAssetTarget}`, `Then attempting to {action:FileLoadAction} rejects the {fault:InvalidAssetFault} with a clear error`, and bounding-box verification helpers.
- **Narrow Enum Extensions (`crates/chip-bdd/src/steps/params/cad_cam_post.rs`):**
  - `ImportAssetKind`: `ascii-stl-block`, `binary-stl-solid-header` (exercises `"solid "` binary STL disambiguation in `chip_mesh_io::stl::parse_stl`), `obj-unit-comment-relative` (OBJ unit comment scaling & negative relative face indices `f -4/-1` in `chip_mesh_io::obj::parse_obj`), `3mf-mirrored-nested-assembly` (recursive `<component>` placement transforms & `det < 0` mirrored winding flip in `chip_mesh_io::threemf::parse_3mf`).
  - `InvalidAssetFixture` / `InvalidAssetFault`: single-fault tokens `truncated-binary-stl`, `unsafe-path-3mf` (`..` path traversal archive), `empty-mesh-file`, and `corrupt-obj-face-index` (out-of-range face vertex index).

### 2. `chip-math` (`expr.rs`, `units.rs`)
- **Reused Atomic Steps:** `When I enter {kind:FormulaInputKind} in a numeric field`, `When I switch display units to imperial`, and evaluated-value assertions.
- **Narrow Enum Extensions (`crates/chip-bdd/src/steps/params/gui_mcp.rs` + dedicated `FormulaErrorKind`):**
  - `FormulaInputKind`: `trig-and-angle-formula` (`sin`, `cos`, `tan`, `deg`, `rad`), `min-max-sqrt-abs-formula` (`min`, `max`, `sqrt`, `abs`), `imperial-default-unit-formula` (bare numeric expression evaluated with `EvalContext` imperial default via `evaluate_length_mm`), `division-by-zero-formula`, `unknown-function-formula`, `wrong-arity-formula`, `deeply-nested-formula` (exceeding `MAX_EXPR_DEPTH` / unmatched parens).
  - Narrow closed-set `FormulaErrorKind` (`division-by-zero`, `unknown-function`, `wrong-arity`, `too-complex`) mapping cleanly to `chip_math::expr::ExprError` variants (`DivisionByZero`, `UnknownFunction`, `WrongArity`, `TooComplex` / `MissingCloseParen`).
  - Narrow atomic assertion steps: `Then the formula input reports a {error:FormulaErrorKind} diagnostic` and `Then cutting speeds and feeds display in imperial units` (verifying `DisplayUnit::Inch` formatting for `ipm`, `SFM`, `in/tooth`, and `in²` in `chip-math/src/units.rs`).

### 3. `chip-gcode` (`arcs.rs`, `cycles.rs`, `comments.rs`, `diagnostics.rs`, `modal.rs`, `parser.rs`)
- **Reused Atomic Steps:** `When I open the external G-code file in standalone backplot mode`, `Then the standalone backplot completes cleanly`, and line-numbered diagnostic assertions.
- **Narrow Atomic Enum (`BackplotProgramKind` in `crates/chip-bdd/src/steps/params/setups_sim.rs` or `cad_cam_post.rs`):**
  - `Given an external G-code program with {program:BackplotProgramKind}` with cohesive single-purpose tokens:
    - `r-mode-minor-and-major-arcs` (`+R` minor and `-R` major circular arcs in `arcs.rs`)
    - `invalid-r-arc-faults` (chord `> 2R` and full-circle `R`-mode faults in `arcs.rs` / `parser.rs`)
    - `incremental-g91-inverse-time-g93-rotary` (`G91` relative modal moves + `G93` inverse-time rotary integration in `modal.rs` / `parser.rs`)
    - `fusion360-inch-stock-header` (`(STOCK/BLOCK)` and `(T1 D=...)` inch metadata extraction in `comments.rs`)
    - `cylindrical-rotary-header` (`HeaderStockHint` / `HeaderRotaryHint` cylindrical rotary metadata in `comments.rs`)
    - `g98-g99-canned-cycle-retract` (`G98` initial-plane vs `G99` R-plane retracts and malformed canned-cycle validation in `cycles.rs`)
    - `hazardous-controller-codes` (`G68`, `G51`, `G38.2`, `G33`, `G84`, `G5.1`, `M99` classifier in `diagnostics.rs`)

### 4. `chip-sketch` (`typography/hershey.rs`, `snap.rs`, `picker.rs`, `dxf_import.rs`, `svg_import.rs`)
- **Reused Atomic Steps:** `When I place {style:TypographyStyle} typography ...`, `When I import the {asset:ImportAssetKind}`, `Given {fixture:InvalidAssetFixture} on disk`, `When I attempt to {action:FileLoadAction} the invalid {target:InvalidAssetTarget}`.
- **Narrow Atomic Steps & Closed-Set Enums:**
  - `HersheyFontChoice` (`simplex-sans`, `duplex-roman`, `mono`, `script` matching `HersheyFontKind`) + `HersheyTextSample` (`lowercase-digits-punctuation`, `mirrored-multiline`) bound to literal single-line engraving steps (`When I place {sample:HersheyTextSample} single-line text using the {font:HersheyFontChoice} font`) exercising `evaluate_hershey_strokes` and `lowercase_strokes` across all 4 fonts.
  - `SketchSnapTarget` (`grid`, `origin`, `endpoint`, `midpoint`, `center`, `quadrant` matching `chip_sketch::snap::SnapKind`) bound to `When I snap a sketch point near the {target:SketchSnapTarget}` exercising `snap_sketch_point_2d`.
  - `SketchEntityKind` (`line`, `arc`, `circle`, `rectangle`, `text` matching `chip_sketch::picker::SketchPickHit`) bound to `When I pick the {entity:SketchEntityKind} in the 2D sketch` exercising `pick_sketch_layer_2d`.
  - `InvalidAssetFixture` / `InvalidAssetFault`: `empty-dxf-file` (`dxf_import.rs`) and `malformed-svg-xml` (`svg_import.rs`).

---

## Scope, Disjoint Ownership, & Driver Wiring

- **Branch / Worktree:** `phase-45-m2` / `../ChipCutter-wt-p45-m2` (disjoint from `p45-m3`, `p45-m4`, and `p45-m5` step/feature files).
- **Owned Files:**
  - `crates/chip-bdd/src/steps/cad/mesh_formats_p44.rs` (H8 cleanup) & `crates/chip-bdd/src/steps/cad/mesh_edge_cases_p45.rs` *(NEW)*
  - `crates/chip-bdd/src/steps/cad/units_measure.rs` (or `crates/chip-bdd/src/steps/math_formulas_p45.rs` *(NEW)*)
  - `crates/chip-bdd/src/steps/simulation/backplot_extended.rs` (M4 cleanup + new `BackplotProgramKind` bindings)
  - `crates/chip-bdd/src/steps/sketches_p44.rs` (H10 cleanup) & `crates/chip-bdd/src/steps/sketches_hershey_snap_p45.rs` *(NEW)*
  - `crates/chip-bdd/src/steps/params/{cad_cam_post,gui_mcp,setups_sim}.rs` (narrow closed-set enum additions only)
  - `crates/chip-bdd/src/driver/{mod,in_process,cli,gui,mcp}/` — extend `BddDriver` methods for mesh edge-case imports, standalone backplot fixture loading, Hershey font placement, and interactive formula/snap/pick queries
  - `crates/chip-bdd/src/p45_m2_negative_tests.rs` *(NEW)* — Rule 4 negative assertion tests
  - `behavior/cad/mesh_formats_and_errors.feature`, `behavior/sketches/sketch_primitives_and_vectors.feature`, `behavior/simulation/backplot_dialects_and_faults.feature` (approved H8/H10/M4 cleanups)
  - `behavior/cad/mesh_format_edge_cases.feature`, `behavior/gui/formula_functions_and_imperial_units.feature`, `behavior/simulation/gcode_arcs_cycles_and_headers.feature`, `behavior/sketches/hershey_fonts_snapping_and_picking.feature` (untag `@ignore`)
  - `crates/chip-mesh-io/`, `crates/chip-math/`, `crates/chip-gcode/`, `crates/chip-sketch/` *(only for genuine bugs uncovered or migrated low-level unit tests)*
- **Driver Wiring Matrix (`0` `NotYetSupported`):**
  - **`chip-mesh-io` (`4` scenarios):** Full 4-driver parity (`InProcess`, `CLI`, `GUI`, `MCP`) via `BddDriver::import_mesh`.
  - **`chip-math` (`4` scenarios):** `InProcess` + `GUI` execute formula evaluation and imperial display formatting through `BddDriver`; `CLI` and `MCP` return `StepError::NotApplicableToDriver` cleanly for interactive GUI numeric-field formula entry / imperial display readout steps.
  - **`chip-gcode` (`6` scenarios):** Full 4-driver parity (`InProcess`, `CLI`, `GUI`, `MCP`) via `BddDriver` standalone backplot API (eliminating ad-hoc driver bypasses).
  - **`chip-sketch` (`5` scenarios):** Hershey engraving (`2` scenarios) and invalid DXF/SVG rejection (`1` scenario) run across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`); interactive 2D sketch snapping and 2D entity picking (`2` scenarios) run on `InProcess` + `GUI` and return `StepError::NotApplicableToDriver` cleanly on `CLI` and `MCP`.
- **Invariants Preserved:** UI-agnostic core crates (`chip-mesh-io`, `chip-math`, `chip-gcode`, `chip-sketch` never depend on `egui`/`wgpu`); canonical `f64` mm kernel; zero `unwrap()`/`expect()` in library crates; all modified `.rs` files stay strictly `<= 2,500` LOC.

---

## Rule 4 Negative Assertion Unit Tests (`#[cfg(test)]`)

Add deterministic negative tests in `crates/chip-bdd/src/p45_m2_negative_tests.rs` proving every new or refactored `Then` assertion fails on defective state:
1. **Mesh IO:** Reject inverted mirrored 3MF triangle normals (`det < 0` not flipped), wrong OBJ unit-comment scaling, misclassified `"solid "` binary STL bounds, and silently accepted truncated STL / `..` 3MF / empty mesh / out-of-range OBJ indices.
2. **Math Formulas & Imperial Formatting:** Reject mismatched trig/min-max/imperial evaluation results, wrong `ExprError` kind (`DivisionByZero` vs `UnknownFunction` vs `WrongArity` vs `TooComplex`), and metric labels (`mm/min`) appearing when imperial display (`ipm`, `SFM`, `in/tooth`, `in²`) is expected.
3. **G-Code Backplot:** Reject wrong minor/major `R`-arc swept geometry, suppressed chord `> 2R` or full-circle `R` diagnostics, wrong `G91`/`G93` motion integration, missing Fusion 360 / cylindrical header metadata, swapped `G98`/`G99` retract heights, and suppressed hazardous G/M code warnings.
4. **Sketch Hershey, Snap, & Pick:** Reject missing lowercase/digit/punctuation strokes, unmirrored or single-line output when mirrored multi-line is expected, mismatched `SnapKind` hit or snap point tolerance, wrong `SketchPickHit` entity kind, and silently accepted empty DXF or malformed SVG XML.

---

## Incoming `@ignore` Scenarios Untagged (`4` Files, `19` Scenarios)

| Feature File | Scenarios Untagged | Target Crate & Subsystems | Drivers |
|---|---:|---|---|
| `behavior/cad/mesh_format_edge_cases.feature` | `4` | `chip-mesh-io`: ASCII & `"solid "` binary STL (`stl.rs`), OBJ unit comments & negative indices (`obj.rs`), nested mirrored 3MF (`threemf.rs`), 4 malformed/unsafe mesh rejections | IP, CLI, GUI, MCP |
| `behavior/gui/formula_functions_and_imperial_units.feature` | `4` | `chip-math`: trig/angle/min-max/sqrt/abs (`expr.rs`), imperial-default evaluation, 4 formula error diagnostics (`ExprError`), imperial display formatters (`units.rs`) | IP, GUI (`CLI`/`MCP`: N/A) |
| `behavior/simulation/gcode_arcs_cycles_and_headers.feature` | `6` | `chip-gcode`: `+R`/`-R` arcs (`arcs.rs`), invalid `R`-arc faults, `G91`+`G93` rotary (`modal.rs`/`parser.rs`), Fusion 360 & rotary headers (`comments.rs`), `G98`/`G99` cycles (`cycles.rs`), hazardous G/M codes (`diagnostics.rs`) | IP, CLI, GUI, MCP |
| `behavior/sketches/hershey_fonts_snapping_and_picking.feature` | `5` | `chip-sketch`: all 4 Hershey fonts lowercase/digits/punctuation (`hershey.rs`), mirrored multi-line Hershey, 6 snap modes (`snap.rs`), 5 entity pick kinds (`picker.rs`), empty DXF & malformed SVG rejection (`dxf_import.rs`/`svg_import.rs`) | IP, CLI, GUI, MCP (snap/pick: IP, GUI) |

---

## Verification Plan

1. **Formatting & Lints:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
2. **Owning Crate & BDD Meta-Audit Unit Tests:**
   - `cargo test --locked -p chip-mesh-io -p chip-math -p chip-gcode -p chip-sketch`
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios` (verifies `0` unused bindings, `0` unused variants, `0` non-`kebab-case` tokens, `0` ambiguous adjacent ops, and all Rule 4 negative tests)
3. **4-Driver BDD Execution (Single-Threaded Lavapipe Vulkan for GUI):**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd -- --test-threads=1`
   - `CHIP_BDD_DRIVER=mcp cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
4. **Coverage & Step-Stats Verification:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Run targeted LLVM BDD coverage check confirming `chip-mesh-io`, `chip-math`, `chip-gcode`, and `chip-sketch` each exceed **80.0%** combined line coverage.
