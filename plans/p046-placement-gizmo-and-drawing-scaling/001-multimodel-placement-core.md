# Milestone p46-m1 Implementation Plan — Multi-Model Arrangement, Alignment, & CLI/MCP Pose Parity

## Goal

Build the UI-agnostic core engine for multi-model and multi-body STEP placement in `chip-project`, and expose complete arrangement, alignment, Z-grounding, and pose parity across `chip-cli` and `chip-mcp`. Every placement mutation must deterministically update `Setup.part_placements`, invalidate affected `ToolpathCache` entries and CAD compose caches, mark affected operations (and downstream Rest Machining operations) `Dirty`, and reject invalid targets or non-finite/negative spacing with structured errors.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-46-m1` / `../ChipCutter-wt-p46-m1`
- **Crates & Files Owned:**
  - `crates/chip-project/src/`:
    - `placement.rs` (new submodule re-exported from `lib.rs` and wired into `document.rs` / `mutations.rs` so all files stay `<= 2,500` LOC) — define `SetupArrangeMode`, `PartAlignMode`, `ZGroundMode`, `ArrangePartsOptions`, `ArrangePartsReport`, `arrange_setup_parts(...)`, and `align_setup_parts(...)`.
    - `lib.rs` / `document.rs` — re-export public placement types and ensure CAD compose cache + `mark_ops_dirty_with_rest` invalidation on setup placement updates.
  - `crates/chip-cli/src/commands/setup/`:
    - `args.rs` — add `ArrangeParts(Box<SetupArrangePartsArgs>)` and `AlignParts(Box<SetupAlignPartsArgs>)` variants to `SetupCommands` (boxed to preserve `size_of::<Cli>() <= 64` and `size_of::<Commands>() <= 32`).
    - `mod.rs` — dispatch `SetupCommands::ArrangeParts` and `SetupCommands::AlignParts`.
    - `pose_rotary.rs` — implement `run_setup_arrange_parts` (`--mode`, `--gap`, `--max-row-width`, `--ground-z`) and `run_setup_align_parts` (`--align`, `--reference-part`), with deterministic JSON and human-readable output.
    - `tests.rs` — add unit tests for CLI argument parsing, `ArrangeParts`/`AlignParts` execution, and error exits, plus verify `cli_parser_fits_inside_small_windows_stack`.
  - `crates/chip-mcp/src/`:
    - `catalog/tools_schema.rs` — add `setup_arrange_parts` tool schema; extend `setup_set_model_pose` (`center_xy`, `drop_z0`, `align_top_z0`) and `setup_set_part_pose` (`rot_axis`, `rot_angle_deg`, `y_up_to_z_up`, `lay_flat_face`) schemas.
    - `executor/mod.rs` — route `"setup_arrange_parts"`.
    - `executor/setups_workholding.rs` — implement `tool_setup_arrange_parts` and close the `setup_set_model_pose` / `setup_set_part_pose` parity gaps.
  - Documentation & Skill Parity:
    - `docs/cli-reference.md`, `docs/cli-reference.html`, `skills/chipcutter-cli/SKILL.md` — document `setup arrange-parts` and `setup align-parts`.
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - `chip-project`, `chip-cli`, and `chip-mcp` remain strictly free of `egui`/`eframe`/`wgpu`.
  - All geometry and bounding-box calculations use `f64` millimeters with `chip-math` epsilon constants; zero `unwrap()`/`expect()` outside `#[cfg(test)]`.
  - `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and `cli_parser_fits_inside_small_windows_stack` continue to pass.
  - Every touched or created `.rs` file remains `<= 2,500` LOC.

---

## Proposed Design

### 1. `chip-project` Placement Engine (`crates/chip-project/src/placement.rs`)

1. **Public Types:**
   - `SetupArrangeMode`:
     - `LinearX` — pack included parts left-to-right along `+X` with `gap_mm` spacing, aligned along `Y = 0` (or preserving Y centerline).
     - `GridXY { max_row_width_mm: f64 }` — wrap parts into `+Y` (or `-Y` row-major) rows whenever the current row width exceeds `max_row_width_mm`, using each row's maximum Y extent plus `gap_mm` as the row stride.
   - `PartAlignMode`:
     - `Bottoms` (align `min.z` to reference part `min.z`), `Tops` (align `max.z` to reference part `max.z`), `CenterX` (align X midpoint), `CenterY` (align Y midpoint).
   - `ZGroundMode`:
     - `Zero` (`min.z = 0.0`), `StockBottom` (`min.z = stock_min_z`), `CustomZ(f64)` (`min.z = z`).
2. **Validation & Execution (`arrange_setup_parts`, `align_setup_parts`):**
   - Validate `gap_mm.is_finite() && gap_mm >= 0.0`, `max_row_width_mm.is_finite() && max_row_width_mm > 0.0` (for `GridXY`), and `z.is_finite()` (for `CustomZ`).
   - Resolve effective `SetupPartPlacement` entries via `ProjectDocument::effective_part_placements(...)` (handling both multi-model setups and multi-body STEP assemblies deterministically in `BTreeMap` / catalog order).
   - Compute exact posed `Aabb3` for each included part in `f64`, apply translation deltas to `SetupPartPlacement.transform.translate_mm`, and ground Z according to `ZGroundMode`.
   - For `align_setup_parts`, validate target part keys and reference part key (defaulting to first selected/included part or explicit `reference_part`), returning structured errors if any target part is missing or excluded.
   - Mark all operations in the setup `Dirty` via `mark_ops_dirty_with_rest` and bump/invalidate CAD compose caches so subsequent generation and viewport rendering reflect the updated poses.

### 2. `chip-cli` Subcommands (`setup arrange-parts` & `setup align-parts`)

- **`chipcutter setup arrange-parts`:**
  - Flags: `--project <FILE>`, `--setup <ID_OR_INDEX>`, `--mode <linear-x|grid-xy>`, `--gap <MM>` (default `5.0`), `--max-row-width <MM>`, `--ground-z <zero|stock-bottom|<MM>>`, `--json`.
  - Boxed `SetupArrangePartsArgs` inside `SetupCommands::ArrangeParts` to keep stack usage tiny.
- **`chipcutter setup align-parts`:**
  - Flags: `--project <FILE>`, `--setup <ID_OR_INDEX>`, `--align <bottoms|tops|center-x|center-y>`, `--reference <PART_KEY>`, `--parts <PART_KEYS...>`, `--json`.
- Update `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/SKILL.md` so CLI documentation parity stays exact.

### 3. `chip-mcp` Tool Parity (`setup_arrange_parts` + Pose Gaps)

- **`setup_arrange_parts`:** Expose `mode` (`linear_x` | `grid_xy`), `gap_mm`, `max_row_width_mm`, `ground_z` (`zero` | `stock_bottom` | numeric), and `setup_id`, returning structured JSON with updated part placements and bounding boxes.
- **`setup_set_model_pose` parity:** Add `center_xy` (bool), `drop_z0` (bool), and `align_top_z0` (bool) matching `chip-cli`'s `setup set-model-pose`.
- **`setup_set_part_pose` parity:** Add `rot_axis` (`x` | `y` | `z`), `rot_angle_deg` (`f64`), `y_up_to_z_up` (bool), and `lay_flat_face` (`+x` | `-x` | `+y` | `-y` | `+z` | `-z`), matching `chip-cli`'s `setup set-part-pose`.

---

## BDD Scenarios Prepared

- Prepares the core engine, CLI, and MCP surface for `behavior/setups/multi_model_arrangement_and_pose_parity.feature` (`4` scenarios, untagged in `p46-m5`).

---

## Verification Plan

1. **Core & CLI Unit Tests:**
   - `cargo test --locked -p chip-project`
   - `cargo test --locked -p chip-cli` (including `cli_parser_fits_inside_small_windows_stack` and `size_of` assertions)
   - `cargo test --locked -p chip-mcp`
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-project -p chip-cli -p chip-mcp --all-targets -- -D warnings`
3. **File Size Check:**
   - Confirm `placement.rs`, `document.rs`, `pose_rotary.rs`, `setups_workholding.rs`, and `tools_schema.rs` are all `<= 2,500` LOC.
