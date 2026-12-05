# Milestone 126 Implementation Plan — Global Tool Library Model & Harmonized Built-In Presets

## Goal

Make **tools and materials truly global** (rather than isolated per machine) while preserving each machine's **preferred starter tool set**, and harmonize built-in tool presets with canonical `material_id` linkage and consistent material coverage:
1. Unify `chip-tools` + `chip-machines` built-in catalogs and user-persisted global tools (`tools.toml`) into a **Global Tool Library** where *any* tool is available on *any* machine, while each `MachineDefinition` designates its **preferred tools** (used as defaults for new projects and surfaced first in pickers).
2. Annotate all built-in tool presets across `chip-tools` and `chip-machines` with canonical `material_id` and matching `WorkpieceMaterialProfile::name`.
3. Fill high-value material preset coverage gaps across starter cutters without restricting materials by machine (machine spindle/power envelopes are enforced dynamically at evaluation & Machinability Advisor time).

---

## Scope & Ownership

- **Crates:**
  - `chip-tools` (`crates/chip-tools/src/builtin.rs`, `crates/chip-tools/src/storage.rs`, `crates/chip-tools/src/lib.rs`)
  - `chip-machines` (`crates/chip-machines/src/builtin_machines/carvera.rs`, `milo.rs`, `voron_cascade.rs`, `generic.rs`, `mod.rs`, `crates/chip-machines/src/catalog.rs`, `crates/chip-machines/src/machine.rs`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - **Read-Only Built-Ins & Upgrade-Safe User Config Space (`AGENTS.md` §2.8):** Built-in tools remain read-only templates while user-created/cloned tools persist in `dirs::config_dir()/chipcutter/tools.toml`.
  - **Strict backward compatibility:** Keep every existing tool ID, tool number, existing preset ID, `presets[0]` default order, and existing numeric feeds/speeds on already-present presets unchanged so all golden G-code snapshots and existing `.chip.toml` projects stay 100% byte-for-byte identical.

---

## Proposed Changes

### 1. Global Tool Library Aggregation & Machine Preferred Tool Sets (`chip-tools`, `chip-machines`)
- Add a deterministic global catalog builder (e.g., `build_global_tool_library(user_lib: Option<&ToolLibrary>, machines: &[MachineDefinition], active_machine_id: Option<&str>) -> GlobalToolCatalog` or enriched `ToolLibrary` + preferred-ID set):
  - **User Global Tools** (loaded from `default_global_tool_library_path()` / `tools.toml`): editable, always available across all machines.
  - **Built-In Global Tools:** union of `default_starter_tool_library()`, `starter_undercut_tools()`, and built-in machine starter libraries (deduplicated deterministically by `ToolId`, keeping user tools cleanly distinguished from read-only built-in entries).
  - **Machine Preferred Tools:** Each `MachineDefinition` retains its `starter_tools` as its **preferred tool set** (`preferred_tool_ids()`), used to seed new projects created for that machine and to prioritize/group preferred cutters at the top of pickers—never hiding the rest of the global library!
- Preserve existing `MachineDefinition::to_tool_library()` for backward-compatible callers/tests while exposing the global library + preferred-set helper for GUI and CLI.

### 2. Annotate All Existing Built-In Presets with Canonical `material_id` & Standardized `material` Names
- In `crates/chip-tools/src/builtin.rs` and `crates/chip-machines/src/builtin_machines/{carvera,milo,voron_cascade}.rs`:
  - Map every existing preset to its canonical `material_id` and matching `WorkpieceMaterialProfile::name`:
    - `"Aluminum 6061"` → `ALUMINUM_6061_T6_ID` (`"Aluminum 6061-T6"`)
    - `"Aluminum 6063-T5"` → `ALUMINUM_6063_T5_ID` (`"Aluminum 6063-T5 Extrusion"`)
    - `"Engineering Plastic"` (Acetal / Delrin) → `ACETAL_DELRIN_ID` (`"Acetal / Delrin (POM)"`)
    - `"Hardwood / Plywood"` → `HARDWOOD_PLYWOOD_ID` (`"Hardwood / Baltic Birch Plywood"`)
    - `"Hardwood / Tooling Board"` (Epoxy Board) → `EPOXY_TOOLING_BOARD_ID` (`"Epoxy / Tooling Board"`) with distinct `HARDWOOD_PLYWOOD_ID` presets where both are appropriate
    - `"Mild Steel"` → `MILD_STEEL_1018_ID` (`"Mild Steel 1018"`)
    - `"FR4 PCB / Plastic"` → `G10_CARBON_FIBER_ID` (`"G10 / FR4 / Carbon Fiber"`)
    - `"Aluminum / Brass"` → link existing aluminum preset to `ALUMINUM_6061_T6_ID` and add dedicated `BRASS_C360_ID` presets.
  - Keep all existing preset `id` values unchanged so existing `.chip.toml` files continue resolving cleanly.

### 3. Fill High-Value Material Preset Coverage Gaps Across Built-In Cutters
- **Starter Shop Library (`crates/chip-tools/src/builtin.rs`):**
  - Append missing material presets (after existing presets so `presets[0]` never shifts!) across general-purpose cutters (`T1`–`T8` and undercut starters `T13`–`T15`):
    - Add `Brass C360 (Free-Machining)`, `Aluminum 6063-T5 Extrusion`, `Acrylic (PMMA)`, `Hardwood / Baltic Birch Plywood`, `Acetal / Delrin (POM)`, and `Machinable Wax` presets where appropriate for the cutter geometry.
- **Built-In Machine Preferred Libraries (`carvera.rs`, `milo.rs`, `voron_cascade.rs`):**
  - Append missing material presets across primary flat/ball/chamfer cutters (`Brass C360`, `Acetal / Delrin`, `Acrylic`, `Aluminum 6063-T5`, `Epoxy / Tooling Board`, `Hardwood / Baltic Birch Plywood`, `Machinable Wax`) so switching global workpiece material finds accurate authored presets across preferred cutters—with any remaining material automatically covered by Milestone 125's physics-derived preset engine.

### 4. Structural Consistency Invariant Tests (`chip-tools`, `chip-machines`)
- Add automated unit tests verifying across `default_starter_tool_library()`, `starter_undercut_tools()`, and every machine returned by `builtin_machines()`:
  1. Every built-in `CuttingPreset` has `material_id: Some(id)` where `id` exists in `builtin_workpiece_materials()`.
  2. Every built-in `CuttingPreset`'s `material` display string matches the canonical `WorkpieceMaterialProfile::name` for its `material_id`.
  3. Every preset's `cutting_feed_mm_min` is internally consistent with `rpm * flutes * chipload`, and preferred machine presets stay within that machine's `[min_rpm, max_rpm]` envelope.
  4. Global tool library aggregation includes user tools, active machine preferred tools, starter shop tools, undercut starters, and other built-in tools without losing any tools when switching machines.

---

## Verification Plan

1. **Library & Global Catalog Invariant Tests (`chip-tools`, `chip-machines`):**
   - Run `cargo test --locked -p chip-tools -p chip-machines` verifying canonical `material_id` linkage, consistent naming, and non-destructive global tool aggregation across machine switches.
2. **Golden G-Code & Project Parity:**
   - Run `cargo test --locked -p chip-project -p chip-cli` confirming zero golden G-code regressions across all existing sample projects and machine profiles.
