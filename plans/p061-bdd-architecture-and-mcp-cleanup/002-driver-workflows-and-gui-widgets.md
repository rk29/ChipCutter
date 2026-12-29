[Phase 61 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p61-m2 — `BddDriver` Tier 4 Workflow Decomposition, `OpPassModifier` Split, & `GuiDriver` Widget Fidelity

**Wave:** 2 *(Sequential `chip-bdd` architecture wave — runs after `p61-m1` builder consolidation on the domain-renamed tree)*
**Branch / Worktree:** `phase-61-m2` / `../ChipCutter-wt-p61-m2`

---

## 1. Bottom Line & Goal

Reverse the `69.6:1` `driver/`-to-`workflows/` bloat in `chip-bdd` by lifting multi-step orchestration out of the `20` Tier 4 multiplexed `BddDriver` routers (`512` enum variants) and non-wizard Tier 3 composites into `crates/chip-bdd/src/workflows/` over Tier 2 atomic primitives, split the `92`-variant `OpPassModifier` catch-all enum into cohesive domain pass-modifier enums, and remediate all `79` `GuiDriver` `When`-action direct `ProjectCommand` shortcuts onto real `egui` widgets/headless UI actions while keeping the `25` legitimate `Given` precondition seeders isolated and guard-locked.

---

## 2. Scope & File Ownership

### 2.1 `BddDriver` Tier 4 & Tier 3 Decomposition into `workflows/` (`crates/chip-bdd/src/{driver/, workflows/, steps/}`)
1. **Promote Shared Multi-Step Orchestration to `crates/chip-bdd/src/workflows/`:**
   - Decompose the `14` domain-renamed command/feature multiplexed routers (`176` variants) plus the `6` surface/coverage multiplexed routers (`336` variants — `cli_run_parity_action`, `mcp_run_surface_action`, `drive_gui_inspector_coverage`, `gui_shell_panels_execute`, `mcp_execute_edge_workflow`, `cli_run_command_coverage`) by:
     - Keeping thin Tier 2 atomic single-action methods on `BddDriver` (e.g., `add_setup`, `update_fixture`, `configure_op_tabs`, `create_sketch`, `inspect_toolpath`, `run_cli_subcommand`, `call_mcp_tool`, `invoke_gui_action`) where each driver translates a single atomic user intent onto its surface.
     - Moving multi-step sequences, assertion-setup loops, op-status preservation, and cross-step staging into driver-agnostic functions in `crates/chip-bdd/src/workflows/` (`workflows/cam_config.rs`, `workflows/workholding_placement.rs`, `workflows/project_tools_sketches.rs`, `workflows/models_persistence.rs`, `workflows/surface_coverage.rs`, `workflows/mcp_bridge.rs`).
   - Decompose the remaining `4` live Tier 4 multi-phase runners (`run_mcp_tool_sequence`, `probe_mcp_security_rejections`, `apply_authorized_mcp_edit_and_undo`, `gui_mcp_query_live_state_and_project`) and the non-wizard Tier 3 composites (`21` live methods after Phase 60 deleted `mcp_http_expire_and_followup`, retaining the `4` legitimate single-command/wizard composites `run_flip_jig_wizard`, `run_soft_jaw_wizard`, `run_cli_build_on_disk`, `run_fixture_plate_flip_wizard`) into composable `workflows/` helpers calling Tier 2 primitives.
   - *(Note: `mcp_probe_readonly_security_and_escapes` and `gui_mcp_probe_read_only_guard` are retired in `p61-m3`; keep their handling minimal here so `p61-m3` removes them cleanly.)*
2. **Preserve `BddDriver` Trait Modularity:**
   - Keep `crates/chip-bdd/src/driver/mod.rs` well below `1,800` LOC by grouping Tier 2 atomic sub-traits or cleanly organized trait sections and retiring bloated multiplexed request/response mega-enums.

### 2.2 Split `OpPassModifier` (`92` Variants) & Tighten `StepParam` Cohesion Guards
- **`crates/chip-bdd/src/steps/params/contextual.rs` (`L595`):**
  - Split `OpPassModifier` (`92` variants) into focused, domain-scoped `StepParam` enums (`RoughingPassModifier`, `FinishingPassModifier`, `PocketContourModifier`, `LinkingLeadModifier`, `RotaryAxisModifier`, `DrillingThreadingModifier`, `UndercutDeburrModifier`), binding cohesive parameterized step templates to the exact domain enum while preserving **100% of existing Gherkin step text** (zero `.feature` edits).
- **`crates/chip-bdd/tests/honesty_guards/main.rs` (`L95-145`):**
  - Ratchet the `OpPassModifier` max-variant ceiling down from `92` to the new exact per-enum maximum (target `<= 25` variants per enum).
  - Review and tighten single-use-heavy allowlists (`ImportAssetKind` `13`, `BoundaryModifier` `12`, `SimDiagnosticKind` `9`) where splitting or merging eliminates slack.

### 2.3 Remediate `79` `GuiDriver` `When`-Action Direct `ProjectCommand` Shortcuts
- **Distinction enforced across `crates/chip-bdd/src/driver/gui/`:**
  - **`79` `When`-action shortcuts (REMEDIATE):** Every `GuiDriver` method invoked from a `When` step (or `And` step in a `When` block) MUST drive real `egui` widgets, panels, menus, toolbars, modals, keyboard shortcuts, or `ChipCutterApp` headless UI-interaction methods (pumping real frames) rather than calling `tab.execute_command(ProjectCommand::...)` directly.
  - **`25` `Given` precondition seeders (PRESERVE & SEPARATE):** Legitimate `Given` setup/precondition seeders that construct initial project state before the `When` action under test remain cleanly isolated in a dedicated `crates/chip-bdd/src/driver/gui/precondition_seeders.rs` module.
- **Minimal Headless Widget-Driving Hooks (`crates/chip-gui/src/app/headless_api/`):**
  - If any of the `79` `When` actions lacks a headless widget/panel interaction hook (e.g., triggering an inspector button, combo box, drag value, or context-menu item during a real `egui` frame), add the minimal UI-driving method in `crates/chip-gui/src/app/headless_api/` — never adding a `ProjectCommand`-bypass shortcut.
- **Permanent Static Guard (`crates/chip-bdd/tests/honesty_guards/`):**
  - Add a mechanical guard verifying that zero `ProjectCommand::` or `execute_command` calls exist inside `crates/chip-bdd/src/driver/gui/` outside the explicitly isolated `precondition_seeders.rs` module (locking the `79 -> 0` `When`-shortcut remediation permanently).

---

## 3. Invariants

- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **Exact step-stats parity preserved:** `bdd-report --step-stats` and `scripts/update_progression.py --check-step-stats-parity` pass with `0` unused bindings, `0` unused variants, `0` non-`kebab-case` variants, and `0` ambiguous ops.
- **Zero `GuiDriver` `When`-action direct `ProjectCommand` shortcuts** (locked by static guard; `25` `Given` seeders isolated cleanly).
- **`command_encapsulation_guard` stays PASS at `0 / 0 / 0 / 0` direct sites.**
- Every file in `crates/chip-bdd/src/` and `crates/chip-gui/src/` remains `<= 2,500` LOC.

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
```
