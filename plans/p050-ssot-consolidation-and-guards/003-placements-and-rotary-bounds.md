[Phase 50 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p50-m3 — Canonical Multi-Part Placements, Mirrored AABBs, & Rotary Radial Bounds

## Goal

Eliminate two high-severity GUI-versus-CAM/Project geometric divergences by deleting duplicated helpers in `chip-gui` and routing every consumer through canonical domain methods in `chip-project` and `chip-cam`:

1. **Multi-Part Placement & Mirrored Part AABB Divergence:** `crates/chip-gui/src/panels/setup_inspector/part_placements_card.rs:177-313` duplicates `effective_placements_for_setup`, `seed_placements_in_place`, `part_local_aabb`, and `transform_aabb`—causing three active bugs:
   - **Inverted new-part inclusion:** When `setup.part_placements` is non-empty and a new part model exists, `chip-project` marks it `included: false`, while `chip-gui` marks it `included: true` and copies `setup.model_transform` onto it.
   - **Legacy multi-body filtering drift:** `chip-project` gates legacy `target_bodies` on `is_single_model && !target_bodies.is_empty()` and uses `body.id.0`; `chip-gui` omits `is_single_model` and uses loop index `body_idx as u32`.
   - **Mirrored parts break 3D gizmos & pickers:** `part_placements_card.rs::transform_aabb` ignores `mirror_x` / `mirror_y`, yielding wrong 3D gizmo pivots, Lay-Flat / Align-Edge pick frames, and auto-grid row widths on mirrored patterned instances.
2. **Rotary Equivalent Radii (`R_max`, `R_min`) Divergence:** `crates/chip-gui/src/panels/operation_inspector/heights_tab.rs:46-59` computes `rotary_equivalent_radii_mm` unconditionally using `top_z_wcs - center_z` (`half`), whereas `crates/chip-cam/src/rotary/window.rs:512-522` uses circumscribed corner radius (`rot.stock_outer_radius_mm` = `half * √2`) for `HeightReference::StockTop` on square/box rotary stock—causing a 41% readout error (`10.00 mm` displayed when CAM cuts from `14.14 mm` on a `20 × 20 mm` bar).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-50-m3` / `../ChipCutter-wt-p50-m3` (**Wave 1** — disjoint from `p50-m1` and `p50-m2`)
- **Crates & Files Owned:**
  - `crates/chip-project/src/document.rs` (`1,721` LOC):
    - Generalize `ProjectDocument::effective_setup_part_placements<D: Borrow<CadDocument>>(&self, setup_idx: usize, part_cads: &BTreeMap<String, D>) -> Vec<SetupPartPlacement>` and `ProjectDocument::seed_setup_part_placements<D: Borrow<CadDocument>>(&mut self, setup_idx: usize, part_cads: &BTreeMap<String, D>, expand_model_bodies: Option<&str>) -> bool` so both `BTreeMap<String, CadDocument>` (CLI/MCP/project) and `BTreeMap<String, Arc<CadDocument>>` (GUI) call the exact same canonical method with zero cloning!
    - Also expose a focused free helper `effective_placements_for_setup_parts<D: Borrow<CadDocument>>(setup: &Setup, models: &[ModelEntry], part_cads: &BTreeMap<String, D>) -> Vec<SetupPartPlacement>` if any GUI call site holds split borrows `&Setup` + `&[ModelEntry]`, delegating directly to the same single implementation.
  - `crates/chip-cam/src/setup.rs` (`1,768` LOC):
    - Ensure `SetupPartPlacement::posed_aabb_for_doc(&self, doc: &CadDocument) -> Aabb3` (and a thin helper `posed_aabb_in_map<D: Borrow<CadDocument>>(&self, part_cads: &BTreeMap<String, D>) -> Aabb3`) handles `mirror_x` / `mirror_y`, body lookup by `BodyId(body_index)`, and rigid transforms consistently for every caller.
    - Add unit tests confirming mirrored placements (`mirror_x = true`, `mirror_y = true`, both) produce exact reflected AABBs matching `CadDocument::compose`.
  - `crates/chip-gui/src/panels/setup_inspector/part_placements_card.rs` (`1,876` LOC — **shrinks ~150 LOC**), `wcs_tab.rs` (`1,532` LOC), `nesting_patterns_card.rs` (`1,096` LOC), `crates/chip-gui/src/app/viewport_controller/viewport_sync.rs` (`1,155` LOC), and `crates/chip-gui/src/app/viewport_controller/picking.rs` (`1,443` LOC):
    - **Delete** `effective_placements_for_setup`, `seed_placements_in_place`, `part_local_aabb`, and `transform_aabb` from `part_placements_card.rs`.
    - Rewire every call site in `part_placements_card.rs`, `wcs_tab.rs`, `nesting_patterns_card.rs`, `viewport_sync.rs`, and `picking.rs` to call `ProjectDocument::effective_setup_part_placements` / `seed_setup_part_placements` and `SetupPartPlacement::posed_aabb_for_doc`.
    - Add GUI unit tests verifying:
      - Adding a second model to a setup with explicit `part_placements` yields `included: false` identically in `ProjectDocument` and Setup Inspector.
      - A mirrored patterned instance produces the exact mirrored gizmo pivot center and picker AABB (`< 1e-6 mm` parity against `posed_aabb_for_doc`).
  - `crates/chip-cam/src/rotary/mod.rs` (`2,028` LOC) & `crates/chip-cam/src/rotary/window.rs` (`601` LOC):
    - Add `ResolvedRotaryConfig::resolve_radial_bounds(&self, top_height_ref: HeightReference, top_offset_mm: f64, top_z_wcs: f64, bottom_z_wcs: f64) -> (f64, f64)` returning `(r_max, r_min)` using the exact formula currently in `resolve_rotary_window` (`rot.stock_outer_radius_mm + top_offset_mm` when `top_height_ref == HeightReference::StockTop`, clamped cleanly to `[r_floor, stock_outer_radius_mm.max(r_floor)]`).
    - Call `rot.resolve_radial_bounds(...)` from `resolve_rotary_window` in `window.rs` (zero behavioral change for CAM!).
  - `crates/chip-gui/src/panels/operation_inspector/heights_tab.rs` (`320` LOC):
    - Replace the duplicated `rotary_equivalent_radii_mm` math with a direct call to `rot.resolve_radial_bounds(op.heights.top.reference, h_eval.top.offset.value_mm, resolved.top_z_wcs, resolved.bottom_z_wcs)`.
    - Add unit tests verifying square box stock (`20 × 20 mm`) with `HeightReference::StockTop` reports `R_max = 10.0 * √2 ≈ 14.142 mm` identically in `resolve_rotary_window` and `heights_tab.rs` (plus positive/negative `StockTop` offsets and explicit `ModelTop` / `Absolute` height references).
- **Incoming `@ignore` Scenarios Covered (untagged in `p50-m6`):**
  - `behavior/setups/placement_and_rotary_bounds_parity.feature` (`3` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cam -p chip-project -p chip-gui --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-cam/src/rotary/mod.rs crates/chip-cam/src/setup.rs crates/chip-project/src/document.rs crates/chip-gui/src/panels/setup_inspector/part_placements_card.rs crates/chip-gui/src/panels/operation_inspector/heights_tab.rs
```
