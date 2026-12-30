[Phase 63 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p63-m2 — Tier 1 CLI & MCP Scenarios: 20/20 Crates `>= 80%` Line Coverage Checkpoint

**Wave:** 2 *(Sequential milestone — runs after `p63-m1` lands on `main`)*
**Branch / Worktree:** `phase-63-m2` / `../ChipCutter-wt-p63-m2`

---

## 1. Bottom Line & Goal

Add `~54–68` rule-compliant surface-specific scenarios and `Scenario Outline:` rows across `4` new MCP feature files and `3` new CLI feature files, lifting `chip-mcp` from `77.13%` to **`>= 80.0%` lines** (`~82–84%` L / `~64–66%` B) and `chip-cli` from `68.08%` (`74.63%` ex-`docgen`) to **`>= 80.0%` lines** (`~88–91%` L ex-`docgen` / `~68–70%` B) — achieving the **`20 / 20` workspace crates `>= 80.0%` line coverage checkpoint** with zero edits to pre-existing `.feature` files.

---

## 2. Scope & Deliverables

### 2.1 `chip-mcp` User-Facing Automation Coverage (`22–26` scenarios in `behavior/automation/`)
- **Target:** `chip-mcp` `77.13% -> >= 80.0%` lines (`~82–84%` L, `+640–880` L) and `55.69% -> ~64–66%` branches (`+160–230` B).
- **Honest surface applicability:** MCP-protocol scenarios execute on `DriverKind::Mcp` (and return `NotApplicableToDriver` on non-MCP drivers per the honest surface-applicability principle in [`behavior/RULES.md`](../../behavior/RULES.md)).
- **New `.feature` files (`4` files):**
  1. `behavior/automation/mcp_sketch_and_face_authoring.feature` (`7–8` scenarios):
     - Create face-anchored 3D sketches using `face_centroid` and `setup_wcs_projected` origins and verify reported sketch plane and origin.
     - Single-action sketch entity operations (`add`, `update`, `duplicate`, `reorder`) and sketch lifecycle operations (`duplicate`, `reorder`, `update`), each in its own focused scenario (never bundled into opposing round-trips).
     - Inspect authored sketches via `sketch_inspect` verifying entity counts, closed loops, and dimensions.
     - Single-fault rejections for out-of-range entity/sketch index and invalid host face ID.
  2. `behavior/automation/mcp_measurement_and_toolpath_inspection.feature` (`5–6` scenarios):
     - Measure CAD geometry via `cad_measure` across `edge`, `edges`, `vertex`, `vertices`, `mesh_point`, and `sketch_pair` targets (using randomized part/sketch dimensions where applicable so measurements are falsifiable).
     - Inspect generated toolpaths via `toolpath_inspect`, verifying motion counts, Z bounds, rapid clearance, and segment summary fields.
  3. `behavior/automation/mcp_tool_presets_calc_and_resources.feature` (`5–6` scenarios):
     - Run `tools_calc` (SFM, chipload, and radial chip-thinning recommendations) and verify finite cutting parameters match cutter geometry and material class.
     - Exercise `tools_match_preset`, `remove_preset`, and `sync_from_machine` as independent single-action scenarios verifying updated preset linkage and tool definitions.
     - Read static MCP catalog resources (`chipcutter://machines`, `chipcutter://materials`, `chipcutter://tools/global`) and assert valid structured payloads containing built-in definitions.
  4. `behavior/automation/mcp_operation_boundaries_and_setup_modes.feature` (`5–6` scenarios):
     - Apply `append` and `toggle` operation geometry selection modes in separate scenarios verifying exact selected entity sets.
     - Configure `local_avoid` keep-out regions and `machining` boundary modes on an operation via MCP.
     - Configure `preceding` and `reference_tool` rest-machining sources and verify resolved rest configuration.
     - Configure `relative_box` and `indexed_3plus1` setup modes, plus `set_auto_avoid` and `update_clamp` workholding updates.

### 2.2 `chip-cli` Human Terminal Reports, Tool Presets, & Flag Options (`32–42` scenarios/outline rows in `behavior/automation/`)
- **Target:** `chip-cli` **`>= 80.0%` lines** (`~88–91%` L ex-`docgen`, `+2,150–2,800` L) and `52.49% -> ~68–70%` branches (`+420–560` B).
- **Honest surface applicability:** CLI terminal-output and flag-option scenarios execute on `DriverKind::Cli` and return `NotApplicableToDriver` on non-CLI drivers.
- **New `.feature` files (`3` files):**
  1. `behavior/automation/cli_human_terminal_reports.feature` (`18–24` `Scenario Outline:` rows):
     - Human-readable stdout formatting (without `--json`) organized into cohesive domain `Scenario Outline:` tables so every command family verifies exit code `0` and concrete human-readable field labels/values (never vague catch-alls):
       - Project & model commands: `project info`, `model info`, `model reload`, `bundle pack`/`unpack`, `model transform`.
       - Machine & post profile commands: `machines list`/`show`, `posts list`/`show`.
       - Tool library commands: `tools list`, `tools inspect`, `tools calc`, `tools match`, `tools add`/`delete`.
       - Setup, workholding, & keep-out commands: `setup list`/`inspect`, `workholding list`, `keepout list`.
       - Sketch commands: `sketch list`, `sketch inspect`, `sketch extract`.
       - Operation & CAM commands: `op list`, `op inspect-toolpath`, `reach`, `advisor check`, `build`.
       - Measurement commands: `measure` output in both `mm` and `in` display units.
  2. `behavior/automation/cli_tool_presets_and_op_controls.feature` (`8–10` scenarios):
     - Previously unexercised `tools preset-add` and `tools preset-delete` for both project and global libraries, plus single-fault invalid-preset rejection scenarios (missing material, invalid feed/speed, unknown preset ID).
     - Previously unexercised `op set-suppressed` (suppress and unsuppress in separate single-action scenarios verifying operation suppression state).
     - `op edit` rest-source, machining-boundary, and feedrate-optimization flags.
     - `inspect --expand` modes and specialty cutter creation flags (`ball`, `bull`, `chamfer`, `lollipop`, `dovetail`, `slot`, `thread`, `tapered-ball`).
  3. `behavior/automation/cli_profile_and_workholding_flag_options.feature` (`6–8` scenarios):
     - `machines edit` and `posts edit` kinematic and dialect flags (`--from-file`, `--expand-drill-cycles`, `--max-line-length`).
     - Workholding geometry flags (`--no-base-plate`, `--no-spoilboard`, `--jaw-thickness`, `--chuck-end`).
     - `keepout --clear-geometry` and `keepout --unlink` flags.
     - Sketch face-anchor, polyline, and text CLI creation options.

---

## 3. Clean Harness & Guard Discipline

- **Macro & driver helper reuse:**
  - Use `cli_args!` and `CliDriver::with_project_workspace` (`crates/chip-bdd/src/driver/cli/mod.rs`) with compact dispatch tables so every driver helper stays strictly within `driver_call_fanout_ceiling <= 5`.
  - Use `McpDriver::{open_surface_session, open_edge_session, call_mcp_project_mutation, call_mcp_project_fault_probe, read_resource_text, read_resource_json}` (`crates/chip-bdd/src/driver/mcp/mod.rs`).
  - Define all new closed-set lowercase ASCII `kebab-case` `StepParam` enums via `define_step_param!` (`<= 8` variants or `<= 50%` single-use above `8`, zero workflow-macro enums that silently bundle unrelated actions).
  - Use `ensure_step!`, `ensure_approx_eq!`, `require_state!`, `define_capture_verifiers!`, and `define_multi_verifiers!` in `crates/chip-bdd/src/steps/`.
  - Add deterministic negative unit tests via `assert_rejects_mutations!` in domain-named files under `crates/chip-bdd/src/negative_tests/` (e.g., `cli_reports_and_presets.rs`, `mcp_authoring_and_resources.rs`).
- **No arbitrary hardcoded IDs:** Follow the behavior testing rules (`behavior/RULES.md`) by avoiding arbitrary hardcoded `snake_case` CLI IDs or arbitrary numeric literals where domain-class phrasing or randomized `$var` variables apply.
- **File size discipline:** Keep every `.rs` file strictly `< 2,500` LOC (split new step/driver modules cleanly by domain if approaching `1,800` LOC).

---

## 4. Verification Commands (Includes `20 / 20` Lines Checkpoint)

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
# Intermediate 20/20 >= 80.0% line coverage checkpoint (without mutating docs/bdd-coverage.json yet):
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
```
