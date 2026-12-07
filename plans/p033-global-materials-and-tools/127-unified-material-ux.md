# Milestone 127 Implementation Plan — Unified Material & Preset UX Across GUI, CLI, Machinability Advisor, & 3-Driver BDD

## Goal

Surface global tool & material availability (with machine-preferred tool grouping), canonical material alignment, honest match/mismatch status, and physics-derived presets consistently across every user-facing surface (**Operation Inspector**, **Project Properties**, **Tool Library Manager**, **Project Browser**, **Machinability Advisor**, and **CLI**) and verify end-to-end parity across all 3 BDD drivers.

---

## Scope & Ownership

- **Crates:**
  - `chip-gui` (`crates/chip-gui/src/panels/operation_inspector/tool_tab.rs`, `crates/chip-gui/src/panels/project_properties.rs`, `crates/chip-gui/src/panels/tool_library/mod.rs`, `crates/chip-gui/src/panels/tool_library/presets_editor.rs`, `crates/chip-gui/src/panels/browser/tools_section.rs`, `crates/chip-gui/src/panels/operation_inspector/passes_tab/vcarve.rs`, `crates/chip-gui/src/app/mod.rs`)
  - `chip-cam` (`crates/chip-cam/src/machinability_advisor.rs`)
  - `chip-cli` (`crates/chip-cli/src/commands/tools.rs`, `crates/chip-cli/src/commands/project.rs`, `crates/chip-cli/src/commands/op.rs`)
  - `chip-bdd` (`behavior/`, `crates/chip-bdd/src/steps/`, `crates/chip-bdd/src/driver/`)
  - `specs/` (`04-tool-library.md`, `08-ui-viewport.md`, `09-persistence-cli.md`, `10-roadmap.md`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - All GUI mutations remain atomically undoable through `UndoHistory`.
  - Clean ASCII / WCAG-AA theme token adherence in dark and light themes.

---

## Proposed Changes

### 1. Operation Inspector → Cutter & Material Preset (`crates/chip-gui/src/panels/operation_inspector/tool_tab.rs`, `vcarve.rs`, `app/mod.rs`)
- **Global Tool Picker with Machine-Preferred Grouping:**
  - Stop overwriting `app.global_tools` with only the active machine's starter tools on launch/machine switch (`app/mod.rs::sync_active_machine_tools`); instead load the unified Global Tool Library (user `tools.toml` + all built-in catalogs) alongside the active machine's preferred tool IDs.
  - In `Active Cutter` (Operation Inspector) and `Project Browser → Tools`, group compatible cutters clearly as:
    1. **Project Tools**
    2. **Preferred for `<Active Machine>`**
    3. **Global Tool Library** (all other user & built-in cutters, always selectable on any machine!).
- **Always-Available Material Preset Selector:**
  - Show the `Material Preset` row whenever a tool is assigned (even if `active_tool.presets.is_empty()`), with **`Auto (Derived from <Project Material>)`** (`AUTO_MATERIAL_PRESET_ID`) always selectable at the top of the dropdown.
  - Group authored tool presets inside the dropdown into:
    1. **Matching `<Project Material>`** (`Exact` and `FamilyFallback` presets, annotated with match tag and material label).
    2. **Other Materials** (presets targeting different materials, clearly showing `[<preset.material>]` so the user never mistakes an aluminum preset for brass or wood).
- **Live Match Quality Badge & Inline Fix:**
  - Display a compact badge next to `Material Preset`:
    - `Auto` / `Matches` (info/ok tone) when using `AUTO_MATERIAL_PRESET_ID` or an `Exact` preset.
    - `Family` (neutral/info tone) when using a `FamilyFallback` preset (hover tooltip explains e.g. *"Using Aluminum 6061-T6 preset for Aluminum 7075-T6 project"*).
    - `Mismatch` (warning tone) when the selected preset targets a different material family (hover tooltip names both preset material and project material).
  - When `Mismatch` (or `FamilyFallback`) is shown, offer a compact inline action button:
    - **`Use Derived`** (switches `op.preset_id` to `AUTO_MATERIAL_PRESET_ID`, undoable) and/or **`+ Save Preset`** (calls `materialize_derived_preset_for_op` to add an editable preset for the project material to the tool, undoable).
- Apply the same `Auto` + match-aware preset resolution to V-Carve Stage-1 clearing preset selection (`passes_tab/vcarve.rs`).
- Update feeds/speeds readout in `tool_tab.rs` to resolve via `op.effective_cutting_params_with_material(&active_tool, &proj_mat, active_machine_max_rpm)` so derived presets display accurate live RPM, SFM, chipload, feed, `ap`, `ae`, and coolant.

### 2. Project Properties → Workpiece Material (`crates/chip-gui/src/panels/project_properties.rs`)
- Replace the binary `"All N op(s) matched"` status with `project.preset_match_summary()`:
  - Show exact vs. family vs. mismatched counts (e.g., `"2 exact, 1 auto"` or `"1 matched, 2 mismatched"` with a warning pill when `mismatched_count > 0`).
  - Enable **"Apply Matching Presets to Ops"** whenever `needing_update_count > 0` (including when mismatched ops can be upgraded to `Auto (Derived from Project Material)`), passing the active machine's `max_rpm` and preserving atomic Undo.

### 3. Tool Library Manager → Global Scope & Canonical Material Presets (`crates/chip-gui/src/panels/tool_library/mod.rs`, `presets_editor.rs`)
- **Global Library First (Preferred Machine Filter, Not Hard Scope):**
  - Display the full Global Tool Library (user tools + built-in tools) with a quick filter pill (`All Tools` | `Preferred for <Active Machine>` | `My Custom Tools`) so any tool can be browsed, cloned, edited, or added to the project regardless of the active machine.
  - User tools in the global library are always editable and persist to `dirs::config_dir()/chipcutter/tools.toml` without requiring the user to clone a built-in machine profile first; built-in catalog tools remain read-only templates with one-click **Clone to My Tools**.
- **Canonical Material Picker & Physics Generator (`presets_editor.rs`):**
  - Replace the raw free-text `Material` `TextEdit` with a categorized **Canonical Material `ComboBox`** matching Project Properties (`MaterialCategory::BUILTIN_ORDER` across all 13 built-ins + `"Custom Material..."`):
    - Selecting a built-in material sets both `preset.material_id = Some(profile.id)` and `preset.material = profile.name`.
    - Selecting `"Custom Material..."` sets `preset.material_id = None` and shows a single-line `TextEdit` for the custom material label.
  - Add a **`+ Generate for Material…`** menu button beside `+ Preset` that lets the user pick any of the 13 built-in materials and inserts a physics-derived preset via `derive_preset_for_material` (using the active machine's `max_rpm` when available).

### 4. Machinability Advisor & CLI Parity (`chip-cam`, `chip-cli`)
- **Machinability Advisor (`crates/chip-cam/src/machinability_advisor.rs`):**
  - When an operation uses an authored preset with `PresetMatchQuality::Mismatch` against `material` (and has no manual RPM+feed override), emit a structured `MachinabilityFinding` (`Warning` or `Info`) noting the material mismatch and offering a one-click `MachinabilityFix` to switch to the best matching or derived preset.
- **CLI (`crates/chip-cli/src/commands/tools.rs`, `project.rs`, `op.rs`):**
  - `chipcutter tools list-materials` outputs all 13 built-in materials (including `epoxy-tooling-board` and `machinable-wax`).
  - `chipcutter tools match-preset` includes `quality` (`exact` / `family_fallback` / `mismatch`), `material_id`, and supports `--derive-if-mismatch`.
  - `chipcutter tools add-preset` accepts `--material-id <id>` (validating canonical IDs) and `--derive` to auto-populate physics-based feeds/speeds from a built-in material.
  - `chipcutter op set --preset auto` (or `--preset __auto_material__`) selects the dynamic derived preset mode.

### 5. 3-Driver BDD Verification & Specification Sync (`behavior/`, `chip-bdd`, `specs/`)
- Add new Gherkin scenario(s) under `behavior/` (leaving existing `.feature` scenarios untouched unless explicitly approved per `behavior/RULES.md` Rule 5) exercising across **InProcess**, **CLI**, and **GUI** drivers:
  - Switching project material to a material with no authored preset on a cutter (e.g., `Machinable Wax` or `Custom` material) flags the mismatch accurately in Project Properties and Operation Inspector.
  - Applying matching presets transitions unmatched ops to `Auto (Derived from Project Material)` with safe, physics-valid feeds/speeds (preserving explicit manual overrides) and Undo reverts cleanly.
  - Materializing a derived preset onto a tool persists canonical `material_id` through `.chip.toml` save/reload.
  - Selecting a tool from the Global Tool Library that is not in the active machine's preferred starter set succeeds across machine switches.
- Update `specs/04-tool-library.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, and `specs/10-roadmap.md` to document Phase 33 (`M124–M127`).

---

## Verification Plan

1. **GUI & Unit Tests (`chip-gui`, `chip-cam`, `chip-cli`):**
   - `operation_inspector::tests` verifying `Auto (Derived)` selection, `Exact` / `FamilyFallback` / `Mismatch` badges, inline `Use Derived` / `+ Save Preset`, and atomic Undo.
   - `project_properties` tests verifying accurate match/mismatch counts and `Apply Matching Presets` behavior.
   - `tool_library` tests verifying canonical material ComboBox assignment, `+ Generate for Material…`, global tool library filter pills, and multi-frame headless `egui` opening-frame rect stability (`<= 1.0 px` drift across 10 frames so the modal never expands as it opens).
   - `machinability_advisor` test verifying mismatch advisory and fix application.
2. **Full Workspace & 3-Driver BDD Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace --exclude chip-bdd`
   - `cargo test -p chip-bdd` (all 3 drivers: `in_process`, `cli`, `gui`)
