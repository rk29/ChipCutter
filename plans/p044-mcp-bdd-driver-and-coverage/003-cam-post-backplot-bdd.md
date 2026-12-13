# Milestone p44-m3 Implementation Plan — CAM Strategies, Machinability Advisor, Post-Processor & G-Code Backplot BDD Expansion

## Goal

Close the largest remaining behavioral and line/branch coverage gaps across ChipCutter's core CAM, Machinability Advisor, Post-Processor, and Standalone G-Code Backplot engines (`chip-cam`, `chip-post`, `chip-gcode`, and `chip-sim`) by extending existing closed-set `kebab-case` `StepParam` enums and compact reusable step templates rather than proliferating single-use steps. Wire all new enum variants and assertions uniformly across **all four BDD drivers (`InProcess`, `CLI`, `GUI`, `MCP`)** with Rule 4 negative assertion unit tests, and untag **`13` scenarios** across `behavior/cam/untested_strategies_and_advisor.feature` (`8`), `behavior/post/post_dialects_and_controls.feature` (`3`), and `behavior/simulation/backplot_dialects_and_faults.feature` (`2`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-44-m3` / `../ChipCutter-wt-p44-m3` (branches off `main` after `p44-m1` lands `DriverKind::Mcp`)
- **Crates & Files:**
  - `crates/chip-bdd/`:
    - `src/steps/params/contextual.rs` — extend `CamOpKind` (`3d-pencil`, `rotary-wrap`), `CutterClass` (`face-mill`, `spot-drill`, `bull-nose-endmill`), and `OpPassModifier` (strategy/pass/linking modifiers for pencil cleanup, rotary wrap, face milling, spot drilling, bull-nose finishing, rest/stepover/lead controls).
    - `src/steps/params/cad_cam_post.rs` — extend `PostDialect` (`carvera`, `carvera-4-axis`), `PostRejectReason` (`extended-wcs-unsupported`), `AdvisorHazardOutcome` (plus compact advisor fix-kind enum/variants), and add `GCodeFaultKind` (closed-set `kebab-case` backplot fault taxonomy).
    - `src/steps/cam/` — bind new `CamOpKind`, `CutterClass`, `OpPassModifier`, and Machinability Advisor hazard + safe-fix assertions across all 4 drivers; add Rule 4 negative assertion tests.
    - `src/steps/post/` — bind Carvera / Carvera 4-Axis dialect verification, extended WCS rejection (`extended-wcs-unsupported`), and the `export-and-reimport` post profile round-trip template across all 4 drivers; add Rule 4 negative assertion tests.
    - `src/steps/simulation/standalone_backplot.rs` — bind backplot dialect & `GCodeFaultKind` scenarios across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`); add Rule 4 negative assertion tests.
    - `src/builders/` — add/reuse deterministic `GenCtx`-driven procedural CAD archetypes (internal-fillet concave valley for `3d-pencil`, cylindrical wrapped-engraving part for `rotary-wrap`, multi-feature stepped face/hole part for `face-mill` / `spot-drill` / `bull-nose-endmill`).
    - `src/driver/{in_process,cli,gui,mcp}/` — wire any missing driver plumbing for new cutter classes, `3d-pencil` / `rotary-wrap` ops, Carvera posts, advisor safe-fix kinds, and profile `export-and-reimport` so all 4 drivers pass with `0` `Not Yet Supported`.
  - `behavior/cam/untested_strategies_and_advisor.feature` — remove `@ignore` from all `8` scenarios.
  - `behavior/post/post_dialects_and_controls.feature` — remove `@ignore` from all `3` scenarios.
  - `behavior/simulation/backplot_dialects_and_faults.feature` — remove `@ignore` from all `2` scenarios.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Strict `kebab-case` & Zero Unused Bindings/Variants:** Every added `StepParam` variant uses lowercase ASCII `kebab-case`, passes `no_ambiguous_adjacent_contextual_ops`, and is exercised by at least one Active scenario (`0` unused bindings, `0` unused variants).
  - **4-Driver Parity (`0` NYS):** Every scenario across all `3` `.feature` files runs and passes on `InProcess`, `CLI`, `GUI`, and `MCP`.
  - **Rule 4 Negative Assertion Tests:** Every new or extended `Then` assertion helper has a corresponding `#[cfg(test)]` negative test proving it fails on missing/wrong diagnostics, wrong dialect headers, unapplied fixes, or silent fault suppression.
  - **Zero Rule 5 Edits:** None of the `83` pre-existing `.feature` files are modified.
  - **Zero Domain Regressions & File Size Hygiene:** Production CAM/Post/G-code behavior is preserved (any genuine bug uncovered during BDD expansion is fixed cleanly with focused unit tests), and all modified files remain well below `2,500` LOC.

---

## Proposed Changes

### 1. Closed-Set `StepParam` Enum & Template Extensions (`crates/chip-bdd/src/steps/params/`)

Maximize step reuse by extending existing enums and adding only minimal, reusable templates:

1. **`CamOpKind` (`contextual.rs`):**
   - Add `Pencil3D` (`"3d-pencil"`, mapping to `OperationKind::Pencil3D`, `"3D Pencil"`) — exercises ChipCutter's 3D concave-corner pencil cleanup generator in `chip-cam`.
   - Add `RotaryWrap` (`"rotary-wrap"`, mapping to `OperationKind::RotaryWrap` / wrapped cylindrical 2-linear+rotary mode) — exercises cylindrical text/contour wrapping around the rotary axis.
2. **`CutterClass` (`contextual.rs`):**
   - Add `FaceMill` (`"face-mill"`) — exercises multi-insert face-milling envelopes, engagement physics, and facing passes.
   - Add `SpotDrill` (`"spot-drill"`) — exercises chamfer-tip spot-drill geometry, tip-depth compensation, and spotting/chamfering paths.
   - Add `BullNoseEndmill` (`"bull-nose-endmill"`) — exercises corner-radius (`corner_radius_mm > 0`) bull-nose cutter envelopes across 3D finishing and simulation sweeps.
3. **`OpPassModifier` (`contextual.rs`):**
   - Add cohesive `kebab-case` variants covering previously uncovered `chip-cam` strategy branches (e.g., pencil bitangency/threshold options, rotary wrap cylinder diameter & axis orientation, face-mill bi-directional / stepover overhang, spot-drill tip-depth / dwell, bull-nose cusp/scallop stepover, and multi-pass / lead-in / coolant / feed-optimization toggles) so all `8` scenarios in `untested_strategies_and_advisor.feature` compose cleanly via existing contextual `Given`/`When` templates.
4. **`PostDialect` & `PostRejectReason` (`cad_cam_post.rs`):**
   - Extend `PostDialect` with `Carvera` (`"carvera"`) and `Carvera4Axis` (`"carvera-4-axis"`), exercising Carvera-specific tool-change, laser/spindle safety, ATC, and 4th-axis rotary header/footer emission in `chip-post`.
   - Extend `PostRejectReason` with `ExtendedWcsUnsupported` (`"extended-wcs-unsupported"`), verifying that posting a Setup assigned to an extended WCS slot (`G59.1`–`G59.3`) against a controller profile that does not support extended WCS fails safely with a clear diagnostic rather than emitting invalid G-code.
   - Add the compact `export-and-reimport` profile round-trip action template (reusing `ProfileKind`) verifying `.post.toml` export, sanitization/reload, and deterministic field preservation across all 4 drivers.
5. **`AdvisorHazardOutcome` & Safe-Fix Kinds (`cad_cam_post.rs`):**
   - Extend `AdvisorHazardOutcome` (and add a compact closed-set advisor fix-kind `StepParam` enum) covering high-deflection / excessive-stickout `L/D`, spindle-load / torque-derated stall, radial chip-thinning, and atomic-Undo safe-fix remediation (`reduce-stepdown`, `reduce-feedrate`, `reduce-stepover`, `shorten-stickout` / preset realignment) across `chip-cam` / `chip-project`'s Machinability Advisor.
6. **`GCodeFaultKind` (`cad_cam_post.rs`):**
   - Add closed-set `kebab-case` `GCodeFaultKind` enum enumerating injected external G-code backplot parse and simulation fault classes (e.g., `spindle-off-cut`, `holder-collision`, `excessive-plunge-rate`, `malformed-arc-ijk`, `unsupported-modal-code`, `rotary-axis-out-of-range`) so `backplot_dialects_and_faults.feature` reuses the existing standalone backplot driver pipeline cleanly across all 4 drivers.

### 2. Four-Driver Wiring (`InProcess`, `CLI`, `GUI`, `MCP`)

- **`InProcessDriver`:** Direct calls into `chip-cam` (`Pencil3D`, `RotaryWrap`, `FaceMill`, `SpotDrill`, `BullNoseEndmill`), `chip-project` (Machinability Advisor evaluation & safe-fix application), `chip-post` (`Carvera`, `Carvera4Axis`, extended WCS rejection, `.post.toml` export/reimport), and `chip-gcode` / `chip-sim` backplot verification.
- **`CliDriver`:** Invoke real `chipcutter` subcommands (`op add`, `op edit`, `advisor`, `advisor --apply-fix`, `posts export`, `posts import`, `build`, `verify-gcode --json`) inside isolated temp workspaces and verify exit codes + JSON contracts.
- **`GuiDriver`:** Exercise headless `ChipCutterApp` operation/tool/post/advisor/backplot actions (including atomic Undo verification on advisor safe fixes and post profile round-trip) with `WGPU_BACKEND=vulkan`.
- **`McpDriver`:** Exercise real JSON-RPC `McpServer::handle_request` calls (`tools_manage`, `op_add`, `op_edit`, `advisor_check`, `advisor_apply_fix`, `posts_manage`, `build_gcode`, `simulate`, `verify_gcode`) verifying identical domain outcomes and structured diagnostics.

### 3. Rule 4 Negative Assertion Unit Tests & Scenario Promotion

- Add deterministic `#[cfg(test)]` negative tests in `crates/chip-bdd` proving:
  - Pencil/rotary-wrap/cutter-class assertions reject empty toolpaths, wrong cutter geometries, or missing rotary A-axis/concave-corner engagement.
  - Machinability Advisor hazard & safe-fix assertions reject suppressed hazards or unmitigated post-fix safety factors.
  - Carvera / Carvera 4-Axis dialect assertions reject mismatched headers/rotary moves, `extended-wcs-unsupported` rejects silent emission, and `export-and-reimport` rejects mutated profile parameters.
  - Backplot `GCodeFaultKind` assertions reject suppressed faults or wrong 1-based `source_line` attribution.
- Remove `@ignore` from all `13` scenarios across the `3` target `.feature` files.

---

## BDD Scenarios Planned

- **Untagged in `p44-m3` (`+13` Active scenarios):**
  1. `behavior/cam/untested_strategies_and_advisor.feature` (`8` scenarios) — `3d-pencil` concave-valley cleanup, `rotary-wrap` cylindrical wrapping, `face-mill` multi-pass facing, `spot-drill` tip-depth spotting, `bull-nose-endmill` 3D finishing, pass/linking modifiers, and Machinability Advisor critical hazard detection + safe-fix verification.
  2. `behavior/post/post_dialects_and_controls.feature` (`3` scenarios) — `carvera` and `carvera-4-axis` post-processor G-code emission, `extended-wcs-unsupported` safety rejection, and `export-and-reimport` post profile round-trip.
  3. `behavior/simulation/backplot_dialects_and_faults.feature` (`2` scenarios) — external G-code dialect/arc/modal edge cases and `GCodeFaultKind` 6-rule crash/parse fault verification with exact line attribution.

---

## Verification Plan

1. **Crate & BDD Unit / Meta-Audit Tests:**
   - `cargo test --locked -p chip-cam -p chip-post -p chip-gcode`
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios` (verifies `0` unused bindings, `0` unused variants, `0` non-`kebab-case` variants, `0` ambiguous adjacent ops, and all Rule 4 negative tests)
2. **4-Driver Full Parity Run (`InProcess`, `CLI`, `GUI`, `MCP`):**
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
3. **Template & Reuse Parity:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
4. **Lint, Format, & Hygiene Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - Confirm `git diff --name-only` touches zero pre-existing `.feature` files.
