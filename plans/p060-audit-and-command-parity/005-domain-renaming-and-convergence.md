[Phase 60 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p60-m5 — Shipped-Crate & `chip-bdd` Domain Renaming & Convergence Gate

**Wave:** 5 *(Final sequential Phase 60 milestone — eliminates release-history naming across shipped crates, `22` integration test files, and `chip-bdd/src/` with zero edits to pre-existing `.feature` files, refreshes dashboards, and runs the single-pass Phase 60 convergence gate)*
**Branch / Worktree:** `phase-60-m5` / `../ChipCutter-wt-p60-m5`

---

## 1. Bottom Line & Goal

Eliminate release-history naming leakage (`phaseNN`, `pNN`, `mNNN`, `remediation_r*`, stale numbered `Scenario N` comments) across shipped crates, `22` integration test files, and `crates/chip-bdd/src/` with **zero edits to `.feature` files**, refresh all progression/coverage/step-graph dashboards and specs, and verify Phase 60 through the streamlined single-pass 4-driver 3-seed + LLVM coverage convergence gate.

---

## 2. Scope & File Ownership

### 2.1 Shipped Crates & Integration Tests (Executed First)
1. **`crates/chip-gui/`:**
   - Rename `crates/chip-gui/src/app/headless_api/remediation_r4.rs` -> `loader_viewport_obs.rs` (`mod loader_viewport_obs;` in `headless_api/mod.rs:13`).
   - Rename `pub fn p46_drag_gizmo_handles_headless` -> `drag_part_gizmo_handles_headless` and `pub fn p46_prepare_gizmo_hud_capture_headless` -> `prepare_part_gizmo_hud_capture_headless` (`crates/chip-gui/src/app/headless_api/ui_drive.rs:407,520`) and update callers in `chip-bdd`.
   - Strip `p42_`–`p58_` prefixes from the `26` inline unit test names across `chip-cli/src/commands/setup/tests.rs`, `chip-gui/src/app/headless_api/tests.rs`, and `chip-gui/src/panels/{model_inspector.rs, model_inspector_command_tests.rs, operation_inspector/op_config_command_tests.rs, setup_inspector/{fixture_placement_ui_tests.rs, nesting_patterns_tests.rs, part_placements_card.rs}}`.
2. **Shipped-Crate Comments & Expect Strings:**
   - Replace `31` `Phase NN` doc comments/expect strings (`chip-demos` `12`, `chip-fixtures` `10`, `chip-gui` `7`, `chip-mcp` `1`, `chip-stock` `1`) with capability descriptions.
   - Replace `70` genuine `M31`–`M139` comments/strings (`chip-gui` `24`, `chip-project` `16`, `chip-cam` `10`, `chip-mcp` `8`, `chip-cli` `6`, `chip-fixtures` `2`, `chip-sim` `2`, `chip-post` `1`, `chip-stock` `1`) with domain subsystem descriptions. *(Preserve `crates/chip-machines/src/builtin_machines/carvera/extended_tools.rs`, which is a genuine domain name for extended-length Carvera tools.)*
3. **Integration Test Filenames (`22` Files Across `4` Crates — `git mv`):**
   - `crates/chip-cam/tests/` (`5`): `m72_overhang_safety.rs` -> `overhang_safety.rs`, `m74_finishing_overhangs.rs` -> `finishing_overhangs.rs`, `m80_machining_boundary.rs` -> `machining_boundary.rs`, `m82_cutting_area_25d.rs` -> `cutting_area_25d.rs`, `p41_parity.rs` -> `pocket_clearing_parity.rs`.
   - `crates/chip-cli/tests/` (`7`): `m101_cli_parity.rs` -> `cli_parity.rs`, `m102_cli_authoring.rs` -> `cli_authoring.rs`, `m109_fixture_plate_cli.rs` -> `fixture_plate_cli.rs`, `m127_cli_advisor_parity.rs` -> `cli_advisor_parity.rs`, `p54_measurement_cli.rs` -> `measurement_cli.rs`, `p57_project_tools_sketch_cli.rs` -> `project_tools_sketch_cli.rs`, `p58_models_persistence_cli.rs` -> `models_persistence_cli.rs`.
   - `crates/chip-mcp/tests/` (`3`): `mcp_p44_parity.rs` -> `mcp_bundle_sketch_parity.rs`, `mcp_p46_placement.rs` -> `mcp_part_placement.rs`, `mcp_p54_measurement.rs` -> `mcp_measurement_queries.rs`.
   - `crates/chip-project/tests/` (`7`): `m73_indexed_carryover.rs` -> `indexed_carryover.rs`, `m85_avoid_keepout_regions.rs` -> `avoid_keepout_regions.rs`, `m94_machinability_physics.rs` -> `machinability_physics.rs`, `m106_modular_fixture_plates.rs` -> `modular_fixture_plates.rs`, `m108_fixture_plate_wizard.rs` -> `fixture_plate_wizard.rs`, `phase47_samples_sim.rs` -> `nesting_samples_sim.rs`, `phase52_samples_sim.rs` -> `prismatic_samples_sim.rs`.

### 2.2 `crates/chip-bdd/src/` Domain Renaming (`199` Strict + `30` Adjacent Files, `751` Symbols, `245` Comments)
1. **World State, Driver DTOs, & 4-Driver Dispatch Modules:**
   - Rename `BddWorld.{p46..p58}`, `dispatch_p46..p58`, `P54QueryEnv`, `driver/p46_types.rs`..`p58_types.rs` (`11` files), `p46_execute`..`p58_execute`, and the `52` mirrored 4-driver `p44_m4_ops.rs`..`p58_ops.rs` + `2` GUI-only `p45`/`p47` files to domain names:
     - `p44_m4` -> `bundle_sketch_mesh`
     - `p46` -> `part_placement`
     - `p47` -> `nesting_patterns`
     - `p49` -> `tapered_cutters`
     - `p50` -> `cross_surface_parity`
     - `p52` -> `mesh_features_vcarve`
     - `p53` -> `lifecycle_commands`
     - `p54` -> `measurement_queries`
     - `p55` -> `cam_config_commands`
     - `p56` -> `workholding_placement_commands`
     - `p57` -> `project_tools_sketch_commands`
     - `p58` -> `models_persistence_commands`
2. **Remediation-Wave Files (`30` Adjacent Files + `15` `*_r*_p45` Step Files + `m8_*`):**
   - `remediation_r1*` -> `cam_mcp_edge_coverage*`
   - `remediation_r2*` / `cli_remediation_r2_p45/` -> `cli_command_coverage*`
   - `remediation_r3*` / `inspectors_r3_p45/` -> `gui_inspector_coverage*`
   - `remediation_r4*` / `shell_panels_r4_p45/` -> `gui_shell_panels_coverage*`
   - Drop `m8_` prefixes -> `toolbar_panels.rs`, `extra_panels.rs`, `viewport_bridge.rs`.
3. **Step & Builder Modules (`78` Files):**
   - Rename `steps/p49..p59*`, `steps/*_p44.rs`, `steps/*_p45*`, `steps/setups/p46..p47*`, `steps/gui/p46..p50*`, `steps/simulation/{p59_routing_and_preconditions, backplot_extended}.rs`, and `builders/p52_geometry.rs` to self-explanatory domain names (`tapered_cutters.rs`, `cross_surface_parity.rs`, `mesh_feature_recognition.rs`, `vcarve_arcs.rs`, `vertical_face_pocket.rs`, `setup_op_lifecycle_parity.rs`, `engine_routing_and_preconditions.rs`, `backplot_dialects_and_faults.rs`, `builders/prismatic_mesh_geometry.rs`, etc.).
4. **`steps/params/` Consolidation & `5x` Enum Deduplication (`18` of `22` Files):**
   - Merge phase-named param files (`cam_p48.rs`, `gui_p48_m5.rs`, `cli_mcp_p45.rs`, `gui_bridge_viewport_p45.rs`, `p47_params.rs`–`p58_params.rs`, `remediation_r1..r4_p45.rs`) into domain param modules (`cam_roughing_finishing.rs`, `gui_workspace_panels.rs`, `command_faults.rs`, `measurement_queries.rs`, `workholding_catalog.rs`, etc.).
   - Collapse the `5` duplicated 3-variant workholding wizard enums (`WorkholdingWizardParam`, `P56WorkholdingWizardKind`, `McpWorkholdingWizardKind`, `CliWorkholdingWizardKind`, `GuiWorkholdingWizard`) into one shared `WorkholdingWizardKind` enum, and collapse the `5` duplicated workholding fixture catalog enums (`WorkholdingFixturePreset`, `WorkholdingFixtureCatalogParam`, `CliFixtureKind`, `FixturePreset`, `McpFixtureCatalogKind`) into canonical shared fixture-catalog enum(s) without changing any Gherkin step strings.
5. **Root Negative-Test Modules (`35` Files + `p60-m4`'s `command_and_dto_parity.rs`):**
   - Move `crates/chip-bdd/src/p41_negative_tests.rs`–`p59_negative_tests.rs` (`34` files) + `param_negative_tests_m4.rs` into `crates/chip-bdd/src/negative_tests/` named by domain (`pocket_and_chamfer.rs`, `lifecycle_commands.rs`, `measurement_queries.rs`, `engine_routing.rs`, `param_parsing.rs`, `command_and_dto_parity.rs`, etc.) with a `negative_tests/mod.rs` index.
6. **Stale Numbered `Scenario N` Comments (`245` Hits Across `41` Files):**
   - Replace all `245` stale numbered `Scenario N` comments with concrete domain invariant comments (preserving the `3` literal test fixture strings).

### 2.3 Phase 60 Dashboards, Specs, & Final Convergence Gate
- Regenerate and verify:
  - `docs/bdd-coverage.json` (single-pass `scripts/bdd_coverage.py --cov-jobs 1 --update-ledger`)
  - `docs/progression.html` & `docs/progression-analysis.md` (`scripts/update_progression.py` + `--check-step-stats-parity --check-coverage-ledger`)
  - `docs/bdd-step-graph.html` (`scripts/generate_bdd_step_graph.py --check`)
  - `docs/cli-reference.{md,html}` (confirm `cli_docs_parity` & `cli_skill_parity`)
- Synchronize `specs/{01-architecture.md, 06-simulation.md, 09-persistence-cli.md, 10-roadmap.md, 12-behavior-testing.md, 13-mcp-automation.md}` and `plans/p060-audit-and-command-parity/000-overview.md` with verified final metrics.

---

## 3. Invariants

- **Zero `.feature` file edits in `p60-m5`** (`git diff behavior/` is empty in this milestone; all `162` pre-existing `.feature` files remain completely untouched across all of Phase 60).
- **Exact step-stats parity preserved:** `bdd-report --step-stats` and `scripts/update_progression.py --check-step-stats-parity` pass (`0` unused bindings, `0` unused variants, `0` non-`kebab-case` variants, `0` ambiguous ops).
- **`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`** across all 4 drivers (`CHIP_BDD_SEEDS=3`).
- **Live 4-backend LLVM coverage:** `Core 18 >= 80.0%` lines / `>= 60.0%` branches and `All 20 >= 80.0%` lines / `>= 60.0%` branches (`5/5` exact proofs, `0` double-counting).
- **Zero `phaseNN` / `pNN` / `remediation_r*` filenames remaining** in shipped crates, `crates/*/tests/`, or `crates/chip-bdd/src/`.
- **Every `src/` `.rs` file `<= 2,500` LOC** and **`0` new external Rust crates**.

---

## 4. Verification Commands (Streamlined Single-Pass Phase 60 Convergence Gate)

```bash
# 1. Format, dual Clippy, dual Deny:
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --features flatpak-portal --all-targets -- -D warnings
cargo deny check
cargo deny check --features flatpak-portal

# 2. Deduplicated workspace tests + chip-bdd unit / meta / honesty guards:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops

# 3. Single-pass Seed-0 4-driver correctness + LLVM coverage ledger update:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --update-ledger

# 4. Seeds 1 & 2 multi-seed 4-driver parity sweep (no duplicate Seed-0 run):
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- \
  --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored

# 5. Dashboards, step-stats parity, step-graph check, & Python unit suite:
python3 scripts/update_progression.py
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -v
```
