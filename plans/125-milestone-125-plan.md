# Milestone 125 Implementation Plan — Physics-Derived Presets for Any Workpiece Material

## Goal

Guarantee that **every** globally available workpiece material selectable in **Project Properties** (all 13 built-ins plus any `Custom` material) works seamlessly on **every** cutter in the global tool library inside **Operation Inspector → Cutter & Material Preset**, regardless of which machine is active, even when the tool does not carry a hand-authored preset for that material:
1. Synthesize deterministic, physics-safe `CuttingPreset` baselines directly from `(Tool, WorkpieceMaterialProfile, Option<machine_max_rpm>)` — keeping materials global while respecting the active machine's spindle limits dynamically at evaluation time.
2. Support a first-class virtual **"Auto (Derived from Project Material)"** preset mode (`preset_id = Some("__auto_material__")`) that dynamically tracks changes to the project's workpiece material and active machine spindle envelope.
3. Provide a one-click materialization API to save a physics-derived preset as a concrete editable `CuttingPreset` on the tool, and make project-wide preset matching honest about exact matches vs. family fallbacks vs. mismatches.

---

## Scope & Ownership

- **Crates:**
  - `chip-tools` (`crates/chip-tools/src/materials.rs`, `crates/chip-tools/src/feeds_speeds.rs`, `crates/chip-tools/src/lib.rs`)
  - `chip-cam` (`crates/chip-cam/src/operation.rs`, `crates/chip-cam/src/strategies/vcarve.rs`, `crates/chip-cam/src/machinability_advisor.rs`)
  - `chip-project` (`crates/chip-project/src/document.rs`, `crates/chip-project/src/mutations.rs`, `crates/chip-project/src/pipeline.rs`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Existing operations with concrete `preset_id` (or `None` on legacy projects) resolve identically through `effective_cutting_params`, preserving 100% byte-for-byte golden G-code parity.
  - Derived presets must pass `chip-cam`'s Machinability Advisor checks (no thin-chip rubbing below `h_min`, no spindle overspeed above `machine_max_rpm`, no excessive cutter deflection on long stickout).

---

## Proposed Changes

### 1. Deterministic Physics-Based Preset Derivation (`crates/chip-tools/src/materials.rs`)
- Define sentinel constant:
  - `pub const AUTO_MATERIAL_PRESET_ID: &str = "__auto_material__";`
  - `pub fn is_auto_material_preset_id(id: Option<&str>) -> bool`
- Add `derive_preset_for_material(tool: &Tool, material: &WorkpieceMaterialProfile, machine_max_rpm: Option<f64>) -> CuttingPreset`:
  - **Surface Speed (`Vc`):** Take conservative operating point in `material.recommended_sfm_range_m_min` (e.g., 45% across `(vc_lo, vc_hi)`), scaled by cutter-type factor (`FlatEndmill`/`BullNoseEndmill`: `1.0`, `FaceMill`: `1.1`, `BallEndmill`: `0.90`, `ChamferMill`: `0.75`, `LollipopEndmill`/`SlotMill`/`DovetailCutter`: `0.70`, `ThreadMill`: `0.65`, `TwistDrill`: `0.45`).
  - **Spindle RPM:** Compute `rpm = rpm_from_surface_speed(vc, d)`, clamp to `[1_000.0, machine_max_rpm.unwrap_or(24_000.0)]`, and recompute actual `surface_speed_m_min` from the clamped RPM so `RPM ↔ Vc` stays exact.
  - **Chipload (`fz`):** Target a safe middle chipload based on `diameter_mm * material.max_recommended_chipload_factor` scaled by cutter geometry and stickout `L/D` derating (when `stickout / diameter > 4.0`), floored safely above `material.min_chip_thickness_mm * 1.35` (so the Machinability Advisor never flags rubbing/chip-welding on newly derived presets!).
  - **Axial & Radial Engagement (`ap`, `ae`):** Scale conservative `default_stepdown_mm` and `default_stepover_mm` by `material.specific_cutting_force_n_mm2` (`K_c`), flute length, and cutter geometry (e.g., peck depth for `TwistDrill`, pitch-based engagement for `ThreadMill`, light finishing stepover for `BallEndmill`, cutting-height-bounded depth for `SlotMill`/`DovetailCutter`).
  - **Metadata:** Populate `id = format!("derived_{}", material.id)`, `name = format!("{} (Derived)", material.name)`, `material = material.name.clone()`, `material_id = Some(material.id.clone())`, `coolant_override = Some(material.preferred_coolant)`.

### 2. Context-Aware Cutting Parameter Resolution (`crates/chip-cam/src/operation.rs`, `chip-project`)
- Add `Operation::effective_cutting_params_with_material(&self, tool: &Tool, material: &WorkpieceMaterialProfile, machine_max_rpm: Option<f64>) -> EffectiveCuttingParams`:
  - When `is_auto_material_preset_id(self.preset_id.as_deref())`, synthesize the baseline via `derive_preset_for_material(tool, material, machine_max_rpm)` and apply `self.feed_overrides` identically to concrete presets.
  - Otherwise delegate directly to `self.effective_cutting_params(tool)` (zero behavioral change for concrete presets).
- Update `chip-project` generation pipeline (`crates/chip-project/src/pipeline.rs`), `chip-cam` V-Carve Stage-1 clearing preset resolution (`vcarve.rs`), and `chip-cam` Machinability Advisor (`machinability_advisor.rs`) to pass `project.effective_workpiece_material()` and active machine `max_rpm` when resolving cutting params.

### 3. Honest Project Preset Status & One-Click Materialization (`crates/chip-project/src/document.rs`, `mutations.rs`)
- Add a structured summary struct:
  ```rust
  pub struct ProjectPresetMatchSummary {
      pub ops_with_tools: usize,
      pub exact_or_auto_count: usize,
      pub family_fallback_count: usize,
      pub mismatched_count: usize,
      pub needing_update_count: usize,
  }
  ```
- Add `ProjectDocument::preset_match_summary(&self) -> ProjectPresetMatchSummary` (and keep `count_operations_needing_preset_match` delegating to it).
- Update `apply_matching_presets_for_material(&mut self, machine_max_rpm: Option<f64>)` (preserving the existing no-arg wrapper):
  - If `match_best_preset_with_quality(tool, &material)` returns `Exact` or `FamilyFallback`, assign that authored preset ID.
  - If `match_best_preset_with_quality` returns `Mismatch` (no authored preset on the tool matches the workpiece material at all), assign `Some(AUTO_MATERIAL_PRESET_ID.to_string())` so the operation gets safe physics-derived feeds/speeds for the chosen material instead of staying stuck on an unrelated preset!
  - Always preserve explicit user `feed_overrides` untouched.
- Add `ProjectDocument::materialize_derived_preset_for_op(&mut self, setup_idx: usize, op_idx: usize, machine_max_rpm: Option<f64>) -> Option<String>`:
  - Calls `derive_preset_for_material` for the op's tool and project material, deduplicates/appends the concrete `CuttingPreset` onto `project.tools`, assigns `op.preset_id`, and returns the new preset ID.

---

## Verification Plan

1. **Derived Preset Physics & Safety Matrix (`chip-tools`, `chip-cam`):**
   - For all 13 built-in materials × all 9 `CutterGeometry` variants (Flat, BullNose, Ball, Chamfer, TwistDrill, FaceMill, ThreadMill, Lollipop, SlotMill, Dovetail) × benchtop (`15,000 RPM`) and VMC (`24,000 RPM`) ceilings:
     - Verify finite positive RPM, feed, chipload, `ap`, `ae`, `rpm <= machine_max_rpm`, `chipload >= material.min_chip_thickness_mm`, and `lead/ramp/plunge <= cutting_feed`.
2. **Dynamic Tracking & Override Preservation (`chip-project`):**
   - Assign `AUTO_MATERIAL_PRESET_ID` to an op, switch project material from `aluminum-6061-t6` → `mild-steel-1018` → `hardwood-plywood`, and confirm effective RPM/feed/coolant automatically adapt while explicit `feed_overrides` are preserved.
   - Verify `apply_matching_presets_for_material` switches mismatched tools to `AUTO_MATERIAL_PRESET_ID` rather than silently leaving `Aluminum 6061` on a `Brass C360` or `MDF` project.
   - Verify `materialize_derived_preset_for_op` persists a concrete editable preset with canonical `material_id` and round-trips through `.chip.toml`.
3. **Golden Parity:**
   - Run `cargo test --locked -p chip-tools -p chip-cam -p chip-project`.
