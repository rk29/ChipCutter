[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m6 — Cut Engagement Diagram Clarity & Single-Document Machine/Post Tab Ergonomics

**Wave:** 6 *(Sequential — Phase 64 Addendum Wave 1, runs after `p64-m5`)*
**Branch / Worktree:** `phase-64-m6` / `../ChipCutter-wt-p64-m6`

---

## 1. Bottom Line & Goal

Refine the `[Passes]` Cut Engagement & Stepdown procedural diagram so chamfer cutters render flush against the configured bevel angle, replace cryptic `"ap"` / `"ae"` / `"ae/D"` abbreviations with plain-English ASCII labels, and display Facing and 2.5D finish-pass stepdown bands; concurrently streamline Machine Definition (`[M]`) and Post-Processor (`[P]`) document tabs into true single-document editors backed by `Setup -> Machine Manager` and `Post -> Post-Processor` submenus, Setup Inspector's `Edit` + `Link .machine.toml File...` controls, first-time `Save -> Save As` with visible file paths, and an explicit Apply-to-Setups confirmation modal when saving a forked built-in machine — keeping every `.rs` file strictly `< 2,500` LOC and `0` `ui_hygiene_guards` regressions.

---

## 2. Architecture & Design Invariants

### 2.1 Cut Engagement & Stepdown Diagram Clarity (`crates/chip-gui/src/widgets/diagrams.rs`, `panels/operation_inspector/passes_tab/mod.rs`)
- **True Chamfer Bevel & Flush Tapered Cutter Angle:**
  - Use the actual chamfer bevel angle (`chamfer_angle_deg`) and cutter taper angle (tool `included_angle_deg`, clamped visually to a readable display range only for extreme angles) to draw both the workpiece chamfer bevel polygon and the blue (`tok.accent`) tapered V-cutter profile so the cutter flank sits flush along the bevel slope.
- **Plain-English ASCII Labels (Zero Shorthand, Zero Exotic Glyphs):**
  - Replace `"ap "` / `"ae "` / `"ae/D"` abbreviations with clear plain-English ASCII labels (`Stepdown`, `Floor`, `Stepover`, `Wall`, `Cusp`), keeping zero missing/exotic glyphs, WCAG-AA Dark and Light `ThemeTokens` contrast, and `<= 1.0 px` 10-frame height stability.
- **Finish-Pass Stepdown Band (`finish_stepdown_mm` & `finish_passes`):**
  - Extend `CutEngagementDiagramData` with optional `finish_stepdown_mm: Option<f64>` and `finish_passes: u32` populated from Facing (`FinishingPass`) and 2.5D depth-pass strategies in `passes_tab/mod.rs`.
  - Whenever finish stepdown passes are enabled, render a distinct semantic finish-pass band at the bottom of the axial stepdown stack and include the finish stepdown value in the diagram readout.

### 2.2 Single-Document Machine & Post Tabs, Submenus, & Setup Inspector Ergonomics
- **Menu-Bar Preset Submenus (`crates/chip-gui/src/app/menus.rs`):**
  - Convert `Setup -> Machine Manager` into a submenu listing:
    1. `Current Machine (<active machine name>)`
    2. Known built-in and saved custom machines
    3. `Load Machine File (.machine.toml)...`
  - Add a symmetric `Post -> Post-Processor` submenu (`Current Post (<active post name>)`, known built-in and saved custom post-processors, and `Load Post File (.post.toml)...`) so removing the left sidebar keeps every preset one click away.
- **True Single-Document `[M]` and `[P]` Tabs (`panels/machine_manager/mod.rs`, `panels/post_profile_inspector.rs`, `app/machine_post_tabs.rs`):**
  - Remove the left collapsible Library sidebar from Machine Definition (`[M]`) and Post-Processor (`[P]`) tabs so each tab renders strictly its single machine or post-processor document with full horizontal workspace.
- **Setup Inspector Target CNC Machine Controls (`crates/chip-gui/src/panels/setup_inspector/mod.rs`):**
  - Rename the `"Manage Machines…"` button (`setup_inspector/mod.rs:468`) to **`Edit`** (opening or focusing the `[M]` tab for the setup's currently selected machine) and place **`Link .machine.toml File...`** alongside it.

### 2.3 First-Time `Save -> Save As` & Forked Built-In Machine Apply-to-Setups Prompt (`app/machine_post_tabs.rs`)
- **First-Time `Save` Triggers `Save As`:**
  - In `save_active_document_dialog()` (`crates/chip-gui/src/app/machine_post_tabs.rs:935`), when an active Machine Definition (`[M]`) or Post-Processor (`[P]`) tab has `file_path.is_none()` (newly created or auto-forked from a built-in), both `Ctrl+S` and the tab's `Save` button route to `Save As...`.
  - Default the `Save As...` directory to the active CAM project's folder when saved on disk, falling back to the OS user configuration directory (`dirs::config_dir()/chipcutter/{machines,posts}/`).
  - Display the saved file path clearly in the tab header and status banner (showing `"Unsaved"` until saved to disk).
- **Forked Built-In Machine Apply-to-Setups Confirmation Modal:**
  - When saving a machine definition forked from a built-in (`forked_from_builtin_id: Some(id)`), inspect open CAM project tab(s) for setups currently assigned to that built-in machine ID.
  - If one or more setups match, open a bounded `ModalShell` confirmation dialog (`<= 1.0 px` 10-frame drift) that lists every affected setup explicitly by name and offers two clear actions: **`Apply to Listed Setups`** (linking the newly saved custom machine definition to those setups via `ProjectCommand`) and **`Keep Current Machine`** (leaving setups on the built-in machine).

---

## 3. Scheduled Pre-Existing `.feature` Contract-Stability Update (Requires Explicit User Review & Approval Before Execution)

Per the contract-stability rule (`behavior/RULES.md`), removing the collapsible preset library sidebar from `[M]` and `[P]` tabs requires updating **`1` existing Scenario Outline (`2` expanded rows)** in `1` pre-existing `.feature` file (preserving all other assertions and zero scenario removals):
- [`behavior/gui/machine_and_post_editor_tabs.feature`](../../behavior/gui/machine_and_post_editor_tabs.feature#L7-L17) — update the opening Scenario Outline (`machine-definition`, `post-processor`) to remove `"with a collapsible library sidebar"` from the title and remove the `And the collapsible preset library sidebar is available inside the <profile_kind> tab` line.
- Companion driver update in [`crates/chip-bdd/src/driver/gui/shell_panels_coverage/settings_sim_vp.rs`](../../crates/chip-bdd/src/driver/gui/shell_panels_coverage/settings_sim_vp.rs#L214-L223) removing the sidebar `mt.search_query` assertion.

This pre-existing `.feature` file remains **untouched during planning** and will be modified strictly during `p64-m6` execution after explicit user approval.

---

## 4. Crate & File Ownership

- `crates/chip-gui/src/widgets/diagrams.rs`
- `crates/chip-gui/src/panels/operation_inspector/passes_tab/mod.rs`
- `crates/chip-gui/src/panels/setup_inspector/mod.rs`
- `crates/chip-gui/src/panels/machine_manager/`
- `crates/chip-gui/src/panels/post_profile_inspector.rs`
- `crates/chip-gui/src/app/{menus.rs, machine_post_tabs.rs, modals.rs, tabs.rs, tab_bar.rs}`
- `behavior/gui/machine_tab_save_as_and_diagram_clarity.feature`
- `behavior/gui/machine_and_post_editor_tabs.feature` *(strictly `L7-L17`, upon user approval)*
- `crates/chip-bdd/src/{driver/gui/, steps/, negative_tests/}`

---

## 5. Incoming `@ignore` BDD Scenarios Untagged by `p64-m6`

All `9` scenarios (`18` expanded rows) in [`behavior/gui/machine_tab_save_as_and_diagram_clarity.feature`](../../behavior/gui/machine_tab_save_as_and_diagram_clarity.feature):

1. `Cut engagement diagram aligns chamfer bevel and tapered cutter flank to the configured chamfer angle`
2. `Cut engagement diagram uses plain-English Stepdown and Stepover labels without shorthand in <theme> theme` (`light`, `dark`)
3. `Cut engagement diagram renders a distinct finish-pass band when Facing finish stepdown is enabled`
4. `Opening <menu_target> from the profile manager submenu focuses a single-document tab without a sidebar` (`current-machine`, `builtin-machine`, `load-machine-file`, `current-post`, `builtin-post`, `load-post-file`)
5. `Setup Inspector Target CNC Machine row exposes Edit and Link machine file controls`
6. `Clicking Edit on Target CNC Machine in the Setup Inspector opens the active machine definition tab`
7. `Unsaved forked <profile_kind> document tab displays an Unsaved path indicator before saving` (`machine-definition`, `post-processor`)
8. `First-time Save on an unsaved <profile_kind> tab opens Save As and displays the saved file path` (`machine-definition`, `post-processor`)
9. `Saving a forked built-in machine prompts to update affected setups and resolves <apply_choice>` (`apply-to-listed-setups`, `keep-current-machine`)

Back every new `Then` verifier with deterministic negative unit tests (`assert_rejects_mutations!`) in `crates/chip-bdd/src/negative_tests/machine_tab_and_diagram_clarity.rs`.

---

## 6. Verification Commands

```bash
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --test ui_hygiene_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver gui --filter "machine_tab_save_as_and_diagram_clarity|machine_and_post_editor_tabs|friendly_operation_inspector_visuals|inspectors_and_modals" --fail-on-unsupported
```
