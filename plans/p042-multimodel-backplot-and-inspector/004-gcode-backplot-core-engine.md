# Milestone p42-m4 Implementation Plan — Standalone G-Code Backplot Core Engine (`chip-gcode` & `chip-project::backplot`)

## Goal

Build ChipCutter's UI-agnostic standalone G-code parser (`crates/chip-gcode`), end-to-end simulation line-number provenance (`chip-sim`), and shared standalone backplot & 6-rule verification orchestrator (`crates/chip-project/src/backplot.rs`) so external `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` files from GRBL, grblHAL, Carvera, LinuxCNC, Fanuc, Haas, and Fusion 360/HSMWorks parse deterministically into canonical `f64` millimeter `chip-cl` toolpaths and verify against ChipCutter's Tri-Dexel / Heightmap / Cylindrical 6-rule crash engine with exact `.nc` line attribution—ready for identical consumption by `chip-cli`, `chip-mcp`, and `chip-gui` in `p42-m5`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-42-m4` / `../ChipCutter-wt-p42-m4`
- **Crates & Files:**
  - `Cargo.toml` — register `crates/chip-gcode` in workspace `members` and `[workspace.dependencies]` (workspace version, Rust 2024 edition, workspace lints inherited).
  - `crates/chip-gcode/` *(new workspace crate — Layer 4 peer of `chip-post`, strictly above `chip-cl`)*:
    - `Cargo.toml` — depends **only** on `chip-cl`, `chip-math`, `chip-tools`, `serde`, and `thiserror` (`[lints] workspace = true`; `chip-post` as `dev-dependency` only for round-trip tests; zero `chip-cam`, zero CAD, zero `wgpu`/`egui`, zero new third-party dependencies).
    - `src/lib.rs` — public API exports (`parse_gcode`, `ParseOptions`, `ParsedGCodeProgram`, `ParsedToolSection`, `ParsedHeaderMetadata`, `ParseDiagnostic`, `ParseSeverity`, `ParseDiagnosticKind`, `ArcCenterInputMode`, `UnitsFallback`, `GCodeError`).
    - `src/lexer.rs` — whitespace-optional RS274NGC word tokenizer, comment extractor, tape/program/block-number handler, and DoS input guards.
    - `src/modal.rs` — modal state machine (`G20`/`G21`, `G90`/`G91`, `G90.1`/`G91.1`, `G17`/`G18`/`G19`, `G54`–`G59.3`, `G93`/`G94`, `G43`/`G49`, `G40`, `G61`/`G64`, spindle/coolant/feed/tool state).
    - `src/arcs.rs` — planar & 3D helical `G2`/`G3` solver (`I`/`J`/`K` center mode, `R` minor/major arc mode, full-circle & LinuxCNC multi-turn `P`, radius-mismatch validation).
    - `src/cycles.rs` — modal `G81`/`G82`/`G83`/`G73` + `G98`/`G99` + `G80` expansion via `ToolpathBuilder::emit_drill_cycle` / `expand_drill_cycle_segments` with per-segment line provenance and peck DoS bounds.
    - `src/comments.rs` — structured header metadata extractors for ChipCutter headers and Fusion 360 / HSMWorks tool & stock comments.
    - `src/diagnostics.rs` — structured line-numbered `ParseDiagnostic`, safety-first unsupported/hazardous G/M policy, and severity classification.
    - `src/parser.rs` — top-level block executor, `T# M6` per-tool section partitioning, 4th-axis rotary decoding (`A`/`B`/`C`), safe `G53` / `G91 G28 Z0` / `G30` handling, and `ToolpathBuilder` emission with sidecar `segment_source_lines: Vec<usize>`.
    - `tests/round_trip_posts.rs` — integration tests piping every built-in `chip-post` profile through `chip-gcode` and `run_gcode_backplot`.
  - `crates/chip-sim/src/{timeline.rs,result.rs,verifier.rs,verify_common.rs,driver.rs}` — add backward-compatible `#[serde(default, skip_serializing_if = "Option::is_none")] pub source_line: Option<usize>` on `MotionSpan`, `ScrubSnapshot`, and `SimDiagnostic`, plus `#[serde(default, skip_serializing_if = "Option::is_none")] pub source_gcode: Option<String>` on `SimDiagnostic`; wire optional sidecar segment-to-source-line slices (`source_lines` / `source_line_texts`) through `SimOperationInput` and `ViolationBatchCoalescer` so every Rule 1–6 diagnostic carries exact `.nc`/`.ngc` provenance.
  - `crates/chip-project/Cargo.toml` — add `chip-gcode.workspace = true`.
  - `crates/chip-project/src/backplot.rs` + `crates/chip-project/src/lib.rs` — shared standalone backplot & verification orchestrator (`BackplotRequest`, `BackplotToolBinding`, `BackplotStockSpec`, `BackplotReport`, `BackplotToolResolution`, `run_gcode_backplot`, `resolve_backplot_tools`, `resolve_backplot_stock`).
  - `crates/chip-project/tests/backplot_verification.rs` — integration tests covering all 7 built-in post-processor round-trips, tool/stock precedence, machine limit checks, reference CAD Rule 2 gouges, fixture Rule 6 collisions, and all 6 synthetic crash rules with exact `source_line` assertions.
- **New Dependencies:** None (`0` new third-party crates).
- **Invariants Preserved:**
  - `unsafe_code = "deny"`, `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"` across `chip-gcode`, `chip-sim`, and `chip-project` outside `#[cfg(test)]`.
  - `chip-gcode` remains strictly UI-agnostic with zero `chip-cam`, CAD, `wgpu`, or `egui` dependency—exact symmetrical peer of `chip-post` (`AGENTS.md` §2).
  - Canonical `f64` millimeter kernel: inch (`G20`) inputs convert strictly at the `chip-gcode` parse boundary into canonical `f64` mm and `mm/min`.
  - Backward-compatible `chip-sim` serde structs: existing CAM simulations emit `source_line: None` / `source_gcode: None` (omitted when serialized via `skip_serializing_if`) with zero behavioral change to existing tests or golden outputs.
  - Zero `.feature` file edits in `p42-m4` (`233` Active scenarios from `p42-m1`–`p42-m3` remain green; `7` `@ignore` scenarios in `behavior/simulation/standalone_gcode_backplot.feature` stay tagged until `p42-m5`).

---

## Proposed Changes

### 1. New `crates/chip-gcode` Crate — Tokenizer, Modal Parser, Arcs, Cycles, & Header Extractors
- **Crate Boundary & Registration (`Cargo.toml`, `crates/chip-gcode/Cargo.toml`):**
  - Register `crates/chip-gcode` as the 21st workspace crate (Layer 4 peer of `chip-post`, depending strictly on `chip-cl`, `chip-math`, `chip-tools`, `serde`, `thiserror`).
  - Enforce hard DoS input ceilings in `ParseOptions` (defaults: max input size `64 MiB`, max line count `2_000_000`, max emitted segments `2_000_000`, max pecks per canned-cycle hole `2_000`) returning structured `GCodeError::LimitExceeded` rather than OOM or hangs.
- **Lexer (`crates/chip-gcode/src/lexer.rs`):**
  - Whitespace-optional word tokenization (`G1X10.5Y-3.2F800`, signed floats, leading-dot `.5` / `-.25`, trailing-dot `10.`, explicit `+` signs) with case-insensitive letter parsing and strict rejection of `NaN`/`Inf` numeric literals.
  - Leading-zero code normalization (`G00` → `G0`, `G01` → `G1`, `M06` → `M6`, `G04` → `G4`, preserving fractional sub-codes such as `G90.1`, `G91.1`, `G59.1`–`G59.3`, `G38.2`–`G38.5`).
  - Strip & capture inline `(parenthesized)` comments (rejecting malformed unclosed parentheses with a line-numbered warning) and `;` end-of-line comments while preserving the trimmed raw source line text for diagnostic snippets.
  - Handle `%` tape start/end markers, `O####` program headers, `N####` block numbers, and leading `/` block-delete flags (emit an explicit `Warning` diagnostic noting block-delete lines are executed or skipped per `ParseOptions::skip_block_delete`).
- **Modal State Machine (`crates/chip-gcode/src/modal.rs`):**
  - Track canonical RS274NGC / GRBL / LinuxCNC / Fanuc / Haas modal groups:
    - Units: `G20` (inch) / `G21` (mm, default configurable via `ParseOptions::units_fallback`). Convert every coordinate (`X`/`Y`/`Z`), arc offset (`I`/`J`/`K`), arc radius (`R`), canned-cycle parameter (`Q`/`R`), and feedrate (`F` under `G94`) strictly at the parse boundary (`* 25.4` for `G20`) into canonical `f64` mm and `mm/min`.
    - Distance mode: `G90` (absolute, default) / `G91` (incremental).
    - Arc center mode: `G90.1` (absolute IJK) / `G91.1` (incremental IJK, default; configurable via `ParseOptions::arc_ijk_mode`).
    - Plane select: `G17` (XY, default), `G18` (ZX), `G19` (YZ).
    - Work offsets: `G54`–`G59.3` (record initial active WCS in program metadata; emit an explicit `Warning` on any mid-program WCS switch so multi-offset shifts are never silently merged into a single datum).
    - Feed mode: `G94` (units/min, default) / `G93` (inverse-time feed). Under `G93`, recover exact equivalent `mm/min` per move from `dt_min = 1.0 / F_g93` and the combined linear + rotary arc-length displacement; reject any `G93` cutting/rotary block missing `F` or with `F <= 0` with an `Error` diagnostic.
    - Tool length & path modes: track `G43 H#` / `G49` (emit `Info` noting length-offset simulation assumption), `G40` (comp off), `G61` / `G64` (exact stop / blend).
- **Motion & Arc Solver (`crates/chip-gcode/src/arcs.rs`):**
  - Support `G0` (rapid), `G1` (linear feed), `G2` (CW arc), and `G3` (CCW arc) across `G17`/`G18`/`G19` planes, both planar and 3D helical.
  - `I`/`J`/`K` center mode: compute start radius `r_start` and end radius `r_end`; warn if `|r_start - r_end| > 0.05 mm`, emit `Error` and reject the arc if `|r_start - r_end| > 0.5 mm`, or if `radius < 1e-6 mm`, or if any component is non-finite. Support full `360°` circles when `start == end` with valid `I`/`J`/`K`, plus LinuxCNC multi-turn helical `P` word (`P >= 1` integer turns).
  - `R` radius mode: resolve minor arc (`R > 0`) vs. major arc (`R < 0`); strictly reject `start == end` full-circle `R`-mode arcs (undefined geometry), `|R| < chord / 2 - tol`, zero radius, and non-finite values.
- **Modal Canned Cycles (`crates/chip-gcode/src/cycles.rs`):**
  - Support `G81` (standard drill), `G82` (spot/dwell drill with `P`), `G83` (deep peck drill with `Q`), `G73` (high-speed chip-break peck with `Q`), retract mode `G98` (initial Z) / `G99` (R-plane), and `G80` cancel.
  - Honor modal repeat across subsequent coordinate-only `X`/`Y` lines until `G80` or another Group 1 motion code (`G0`/`G1`/`G2`/`G3`) cancels the cycle.
  - Expand cycles via `chip_cl::ToolpathBuilder::emit_drill_cycle` / `expand_drill_cycle_segments` so chip-sim receives exact plunge/retract/rapid segments, tagging **every** expanded sub-segment with the triggering block's 1-based `source_line`. Enforce `<= 2_000` pecks per hole (rejecting `Q <= 0` or excessive peck counts with a line-numbered `Error` diagnostic).
- **4th-Axis Rotary, Tool Changes, Machine Retracts, & Safety-First Policy (`parser.rs`, `diagnostics.rs`):**
  - Decode `A`/`B`/`C` rotary axes (pure rotary index, rapid index, and simultaneous `X/Y/Z + A/B/C` interpolation) into `ClEvent` rotary motion, capturing detected rotary axis letter in `ParsedGCodeProgram`.
  - Handle `G4` dwell (`P` seconds or `X` seconds, warning if ambiguous millisecond dialect detected), `S# M3`/`M4`/`M5` spindle state, `M7`/`M8`/`M9` coolant, and `M0`/`M1`/`M2`/`M30` program pause/end.
  - Partition emitted CL toolpaths on every `T# M6` (or standalone `M6 T#`) tool change into ordered `ParsedToolSection` blocks (`tool_number`, `start_line`, `toolpath: GeneratedToolpath`, `segment_source_lines: Vec<usize>`) so `chip-sim` cleanly swaps active cutter geometry (`Tool`) and records accurate `M6` tool-change durations.
  - Handle machine-coordinate retract idioms (`G53 G0 Z0`, `G91 G28 Z0` / `G28 G91 Z0`, `G30`) safely: elevate to safe clearance Z without corrupting active WCS XY coordinates or plunging through stock, and emit an explicit `Info`/`Warning` diagnostic explaining the machine-home retract interpretation.
  - **Safety-First Unsupported/Hazardous Code Policy (NEVER silently swallow):** emit structured, line-numbered `ParseDiagnostic { line, column, severity, kind, code, message, raw_line }` for:
    - `Error` (hazardous / geometry-altering codes that would falsify collision results): `G41`/`G42` cutter radius compensation, `G92`/`G10` coordinate/offset redefinition, `G68`/`G69` coordinate rotation, `G51`/`G50` scaling, `G38.2`–`G38.5` probing, `G33`/`G76`/`G84` synchronized threading/rigid tapping, `M98`/`M99` / `O-sub` subprograms / `#` macro variables & expressions, `G05` NURBS/high-speed splines, `G1`/`G2`/`G3` cutting move with active `F == 0`, and malformed arcs/cycles.
    - `Warning`: unknown `G`/`M` codes, cutting feed move (`G1`/`G2`/`G3`) while spindle is stopped (`M5` or before any `M3`/`M4`), mid-program WCS switch (`G54`→`G55`), `/` block-delete line encountered, arc radius mismatch in `(0.05, 0.5] mm`, unclosed comment.
    - `Info`: `G53`/`G28`/`G30` safe retract lift, `G43 H#` tool-length offset assumption.
- **Header Metadata Extractors (`crates/chip-gcode/src/comments.rs`):**
  - Extract optional hints from leading program comments (never overriding explicit user specs):
    - **ChipCutter structured headers** (matching `chip-post/src/emitter.rs`):
      - `( Stock:        X=... Y=... Z=... mm|in )` and `( Stock:        Cyl(X|Y|Z) D=... L=... mm|in )`
      - `(   T1: 6.000mm ... [Stickout: 25.0mm] )`
      - `( Rotary 4th:   A-Axis (X) | ... | Clearance R=... )`
    - **Fusion 360 / HSMWorks headers**:
      - `(T1 D=6. CR=0. - ZMIN=-10. - flat end mill)` / ball / bull / chamfer / drill variants (capturing diameter `D`, corner radius `CR`, taper `TAPER`, and cutter type hint)
      - `(STOCK/BLOCK,dx,dy,dz,ox,oy,oz)` (converting inches to mm when `G20` is active in the program).

### 2. End-to-End Line Provenance in `chip-sim` (`timeline.rs`, `result.rs`, `verifier.rs`, `verify_common.rs`, `driver.rs`)
- **Backward-Compatible Provenance Fields:**
  - `crates/chip-sim/src/timeline.rs`:
    - Add `pub source_lines: Option<&'a [usize]>` and `pub source_line_texts: Option<&'a [String]>` (or a small `SourceLineMap<'a>` helper defaulting to `None` inside `SimOperationInput::from_operation`) to `SimOperationInput<'a>`.
    - Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub source_line: Option<usize>` to `MotionSpan` and `ScrubSnapshot`.
    - Populate `MotionSpan.source_line` from `op.source_lines.and_then(|m| m.get(local_seg_idx).copied())` during `SimulationTimeline::from_operations`, and propagate `span.source_line` into `ScrubSnapshot` in `scrub_at_time` / `scrub_at_distance`.
    - Add helper `SimulationTimeline::first_time_for_source_line(&self, line: usize) -> Option<f64>` (deterministic `O(N)` or binary/index lookup over `motion_spans`) for click-line-to-scrub in `p42-m5`.
  - `crates/chip-sim/src/verifier.rs`:
    - Add to `SimDiagnostic`:
      ```rust
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub source_line: Option<usize>,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub source_gcode: Option<String>,
      ```
  - `crates/chip-sim/src/verify_common.rs` & `crates/chip-sim/src/driver.rs`:
    - Thread `source_line` and trimmed `source_gcode` through `RuleViolationHit`, `ViolationBatchCoalescer::push`, Rule 1–5 sweep checks, and Rule 6 `check_segments_fixture_collisions_par` diagnostic construction so **every** Rule 1–6 violation emitted during standalone backplot carries exact 1-based `.nc` line number and G-code block text (and `None` for standard CAM-project runs without a G-code source map).
  - `crates/chip-sim/src/result.rs`:
    - Ensure `SetupSimulationResult` helpers preserve and expose `source_line` / `source_gcode` cleanly without breaking any existing caller or serialization test.

### 3. Shared Standalone Backplot & Verification Orchestrator (`crates/chip-project/src/backplot.rs`)
- **Public Types & Entrypoint (`crates/chip-project/src/backplot.rs`, re-exported from `lib.rs`):**
  - `BackplotRequest`:
    - `gcode_text: String` (plus optional `source_name: Option<String>`)
    - `parse_options: ParseOptions`
    - `tool_overrides: BTreeMap<u32, BackplotToolBinding>` (explicit per-`T#` specs)
    - `tool_library: Option<ToolLibrary>` (machine/global/user library fallback)
    - `stock: BackplotStockSpec` (`AutoFit { margin_xy_mm, margin_z_top_mm, margin_z_bottom_mm }`, `Box { min_wcs, max_wcs }`, `BoxCentered { size_mm, z_top_mm }`, `Cylinder { axis, diameter_mm, length_mm, center_wcs }`)
    - `target_cad: Option<Arc<CadDocument>>` (loaded via `chip_cad::load_model_bytes_cad_doc` by callers when `--target` / GUI target CAD is provided)
    - `fixtures: Vec<ResolvedFixtureSolid>` (optional fixtures enabling Rule 6 `FixtureCollision`)
    - `machine: Option<MachineDefinition>` (optional envelope, spindle RPM, and feedrate validation reusing `validation::validate_setup_machine_limits` criteria)
    - `engine: SimEngineKind` (default: **`SimEngineKind::TriDexel`**)
    - `backend_choice: SimComputeBackendChoice` (default: `Auto`)
    - `resolution: SimResolution` (default: `Standard`)
    - `verify_config: SimVerificationConfig` (`gouge_tol_mm`, `rapid_crash_tol_mm`, etc.)
    - `cancel: Option<Arc<AtomicBool>>`
  - **Deterministic Tool Resolution Precedence (`BTreeMap<u32, Tool>`):**
    1. Explicit user override / tool-table binding (`tool_overrides`)
    2. Header comment tool hint extracted by `chip-gcode` (ChipCutter or Fusion 360/HSMWorks comment)
    3. Machine / global `ToolLibrary` match by `tool_number`
    4. Explicit fallback `6.0 mm` flat endmill (`flute_length = 22.0 mm`, `stickout = 30.0 mm`) **accompanied by a mandatory `Warning` diagnostic** recording the fallback `T#` and assumed dimensions.
  - **Deterministic Stock Resolution Precedence:**
    1. Explicit `BackplotStockSpec` (`Box` / `BoxCentered` / `Cylinder`)
    2. Header comment stock hint (when `BackplotStockSpec::AutoFit` is selected and header metadata is valid)
    3. Auto-fit bounding box over cutting moves (`G1`/`G2`/`G3`) expanded radially by max active tool radius + margin, clamping `Z_top = 0.0` when cutting moves descend below `Z = 0` (so rapid crashes at `Z < 0` against standard top-of-stock WCS zero are reliably detected).
  - **Verification Pipeline (`run_gcode_backplot`):**
    1. Parse G-code with `chip_gcode::parse_gcode(&req.gcode_text, &req.parse_options)`.
    2. Resolve `BTreeMap<u32, BackplotToolResolution>` and `ResolvedSetup` (synthesizing a clean stock & rotary `ResolvedSetup` without creating or mutating any `ProjectDocument`).
    3. If `req.machine` is provided, evaluate axis travel bounds, max spindle RPM, and max feedrate against the parsed toolpaths using `validation::validate_setup_machine_limits` criteria.
    4. Build one `SimOperationInput` per `ParsedToolSection` with its `Tool`, `GeneratedToolpath`, `segment_source_lines`, and source line table, and execute `chip_sim::run_setup_simulation` across all **6 crash rules** (`RapidIntoStock`, `TargetModelGouge`, `FluteLengthExceeded`, `HolderCollision`, `UnsafeVerticalPlunge`, `FixtureCollision`) + rotary advisory (`PolarRotaryCenterlineVoid`).
    5. Return `BackplotReport` containing `passed: bool` (`!has_parse_errors && sim.passed()`), `parsed` summary, `parse_diagnostics`, `machine_warnings`, `resolved_tools`, `resolved_stock`, and `sim_result: Option<SetupSimulationResult>` (with `timeline`, `diagnostics` carrying `source_line`/`source_gcode`, and `error_report`).

### 4. Round-Trip & Synthetic 6-Rule Crash Verification Suite
- **Built-In Post-Processor Round-Trip Tests (`crates/chip-gcode/tests/round_trip_posts.rs` & `crates/chip-project/tests/backplot_verification.rs`):**
  - Generate real toolpaths (facing, pocketing, helical ramping, `G2`/`G3` arcs, `G81`/`G83` drilling, `T# M6` ATC tool change, and 4th-axis rotary indexed + continuous `G93`/`G94` passes), post-process through all 7 primary built-in `chip-post` profiles (`grbl`, `grblhal_atc`, `grblhal_4axis`, `carvera`, `carvera_4axis`, `linuxcnc`, `linuxcnc_4axis`), and pipe every emitted `.nc`/`.ngc` file through `chip-gcode` + `run_gcode_backplot`:
    - Assert `0` parse errors, `0` false-positive crashes across all 6 rules, accurate tool/stock header extraction, removed stock volume matching the CAM simulation oracle within tolerance, and cycle time matching within tolerance.
- **Synthetic 6-Rule Crash & Hazard Tests (`crates/chip-project/tests/backplot_verification.rs`):**
  - Dedicated fixtures triggering each of the 6 rules independently—(1) `RapidIntoStock` (`G0` plunge into uncut blank), (2) `TargetModelGouge` (cut penetrating a reference STEP/mesh target), (3) `FluteLengthExceeded` (deep cut exceeding `flute_length_mm`), (4) `HolderCollision` (deep slot exceeding `stickout_length_mm`), (5) `UnsafeVerticalPlunge` (non-center-cutting vertical plunge), and (6) `FixtureCollision` (move intersecting a vise/clamp fixture solid)—asserting each diagnostic's `kind`, `severity`, exact 1-based `source_line`, and `source_gcode` snippet.
  - Dedicated parser safety tests confirming `G41`/`G42`, `G92`, `G68`, `G38.2`, `M98`, `F0` cutting moves, `G93` missing `F`, `R`-mode full circle, radius mismatch `> 0.5 mm`, spindle-off cutting, and `G20` inch conversion emit exact line-numbered diagnostics and never silently succeed.

---

## BDD Scenarios Planned

- **Zero `.feature` modifications in `p42-m4`:** All `233` Active scenarios from `p42-m1`–`p42-m3` remain Active and `100%` passing, and the `7` scenarios in `behavior/simulation/standalone_gcode_backplot.feature` remain tagged `@ignore` pending CLI, MCP, GUI, and `chip-bdd` driver wiring in `p42-m5`.

---

## Verification Plan

1. **New `chip-gcode` Crate & Round-Trip Tests:**
   - `cargo test --locked -p chip-gcode`
2. **Simulation Provenance & Standalone Backplot Orchestrator Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-sim`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-project backplot`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-project`
3. **Architecture & Dependency Hygiene Checks:**
   - Verify `cargo tree -p chip-gcode` contains **zero** `chip-cam`, `chip-cad`, `wgpu`, or `egui` edges.
   - `cargo deny check`
4. **Workspace Regression & Lint Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
