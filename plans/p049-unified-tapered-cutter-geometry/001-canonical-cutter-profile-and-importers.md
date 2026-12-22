[Phase 49 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p49-m1 — Canonical Cutter Profile, `TaperedBallEndmill`, Importers, & Carvera Built-Ins

## Goal

Establish the **single canonical geometric source of truth** inside `chip-tools` (`AnalyticCutterEnvelope`) so every downstream crate (`chip-cam`, `chip-stock`, `chip-sim`, `chip-project`, `chip-gui`, `chip-cli`, `chip-mcp`) consumes exact, reconciled tapered cutter geometry. Introduce first-class **`CutterGeometry::TaperedBallEndmill`** with exact tangent sphere-to-cone mathematics, reconcile **`CutterEnvelopeShape::Conical`** (`ChamferMill` / `TwistDrill`) upper radius against `flute_length_mm`, publish **`AnalyticCutterEnvelope::revolved_profile()`** for unified 2D/3D visuals, fix Fusion 360 tapered and engraving imports, add tapered-ball auto-derived cutting presets, and add Makera Carvera's real **`20°` V-engraving bit** (`T27`) and **`5°` tapered ball-nose bit** (`T28`) to the built-in Carvera starter catalog — while splitting `envelope.rs` (`2,370` LOC) and `carvera.rs` (`2,219` LOC) comfortably below `2,000` LOC.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-49-m1` / `../ChipCutter-wt-p49-m1` (**Wave 1** — MUST land first on `phase-49-unified-tapered-cutter-geometry` before Wave 2 branches fork)
- **Crates & Files Owned:**
  - `crates/chip-tools/src/model.rs` (`919` LOC):
    - Add `#[serde(rename = "tapered_ball_endmill")] TaperedBallEndmill { tip_diameter_mm: f64, taper_angle_deg: f64, flute_length_mm: f64, overall_length_mm: f64, shank_diameter_mm: f64, flutes: u32 }` to `CutterGeometry` (zero serde changes to `BallEndmill` or any other existing variant).
    - Add analytic helpers:
      - `CutterGeometry::tapered_ball_tangent_point_mm(tip_diameter_mm, taper_angle_deg) -> (f64, f64)` returning `(r_tan, z_tan) = (R cos α, R (1 - sin α))`.
      - `CutterGeometry::tapered_ball_top_diameter_mm(tip_diameter_mm, taper_angle_deg, flute_length_mm, shank_diameter_mm) -> f64` returning `2.0 * r_top` where `r_top = min(R_shank, r_tan + (L_f - z_tan) * tan α)` (or hemisphere chord radius if `L_f < z_tan`).
      - `CutterGeometry::tip_diameter_mm(&self) -> f64` and `CutterGeometry::max_cutting_diameter_mm(&self) -> f64` so downstream callers explicitly select tip vs. upper cutting diameter.
    - Keep `cutting_diameter_mm(&self)` returning `tip_diameter_mm` for `TaperedBallEndmill` (matching how feeds/speeds, chipload, and micro-tip stepover scale with tip diameter) while `max_cutting_diameter_mm(&self)` and `AnalyticCutterEnvelope::cutting_radius_mm()` expose the full upper cutting envelope.
    - Update `kind_label()` (`"Tapered Ball Endmill"`), `corner_radius_mm()` (`0.5 * tip_diameter_mm`), `flute_length_mm()`, `overall_length_mm()`, `shank_diameter_mm()`, `flutes()`, and `tip_angle_rad()`.
    - Add `ToolValidationError` variants (`InvalidTaperAngle`, `InvalidTaperedBallDimensions`) and validate inside `Tool::validate()`:
      - `tip_diameter_mm` finite & `> 0.0`
      - `0.0 < taper_angle_deg < 45.0` (strictly per-side taper half-angle)
      - `tip_diameter_mm <= shank_diameter_mm` (tip cannot exceed shank)
      - `flute_length_mm >= z_tan` (cutting flutes must at least span the tangent hemisphere)
  - `crates/chip-tools/src/envelope/` (**split `envelope.rs` (`2,370` LOC) into clean directory module**):
    - `envelope/mod.rs` (`< 1,300` LOC):
      - Add `CutterEnvelopeShape::TaperedBall { flat_radius_mm, ball_radius_mm, upper_radius_mm, taper_angle_rad, tan_taper_angle, z_tan_mm, r_tan_mm }` (where `flat_radius_mm` is `0.0` nominal and `>= 0.0` under horizontal Minkowski disk dilation).
      - Reconcile `Conical` (`ChamferMill` & `TwistDrill`) in `AnalyticCutterEnvelope::from_geometry`:
        - Compute `r_max_at_flute = r_tip + flute_length_mm * tan_half_angle`.
        - Clamp `r_upper = r_nominal.min(r_max_at_flute)` and set `cutting_radius_mm = r_upper`.
      - Implement exact `TaperedBall` branches across every method:
        - `from_geometry` (setting `cutting_radius_mm = r_top`)
        - `with_stock_allowance` (exact horizontal disk Minkowski dilation: `flat_radius_mm += sr`, `upper_radius_mm += sr`, preserving exact `dz(0) = 0` and $C^1$ sphere-to-cone tangency at `(flat_radius_mm + r_tan_mm, z_tan_mm)`)
        - `with_radial_shrink` (shrinking `flat_radius_mm` first, then `ball_radius_mm` and `upper_radius_mm` consistently)
        - `effective_contact_diameter_mm` (hemisphere contact for `dz <= z_tan_mm`, conical flank radius `r(dz)` for `dz > z_tan_mm`)
        - `tip_profile_height_mm` (`z_cone_top = min(flute_length_mm, z_tan_mm + (upper_radius_mm - flat_radius_mm - r_tan_mm) / tan_taper_angle)`)
        - `conical_slope_cot` (returns `Some(1.0 / tan_taper_angle)` for `TaperedBall` as well as `Conical`, or expose dedicated `taper_slope_cot` so callers that need cone flank angle get exact values)
        - `profile_dz_at_radius(r)` (flat -> sphere -> cone, strictly `<= flute_length_mm`)
        - `cutting_z_interval_at_radius(r)` (`Some((dz_lo, flute_length_mm))`)
        - `cutting_radius_at_dz(dz)` (exact $C^1$ inverse of `profile_dz_at_radius` across `[0, flute_length_mm]`)
    - `envelope/profile.rs` (`< 500` LOC):
      - Define public `ProfileZone::{Cutting, Neck, Shank}`, `ProfileStation { r_mm: f64, z_mm: f64, zone: ProfileZone }`, and `ProfileExtent::{OverallLength, Stickout { stickout_length_mm: f64 }}`.
      - Implement `AnalyticCutterEnvelope::revolved_profile(&self, extent: ProfileExtent, arc_segments: usize) -> Vec<ProfileStation>` covering all **11** `CutterGeometry` variants with exact sharp/tangent corners:
        - Exact `(r_tip, 0.0)` tip corner for `Conical` (`ChamferMill`), followed by exact `(r_upper, z_cone_top)` and optional cylindrical body to `(r_upper, flute_length_mm)` (zero mushroom flange, zero `.max(1.0)`/`.max(0.1)` clamps).
        - Exact hemisphere arc stations `(0, 0) ..= (r_tan, z_tan)` followed by straight tapered flank to `(r_top, z_cone_top)` and optional cylinder to `(r_top, flute_length_mm)` for `TaperedBall`.
        - Exact V-tooth rings for `ThreadMill`, exact sphere-to-neck arc for `Lollipop`, exact top/bottom fillets for `SlotMill`, exact inverted cone + bottom fillet for `Dovetail`, exact 45° outer bevel for `Face`, and exact shank transition taper up to `extent` (`overall_length_mm` for 2D schematic, `stickout_length_mm` for 3D viewport mesh).
      - Re-export `ProfileZone`, `ProfileStation`, and `ProfileExtent` from `crates/chip-tools/src/lib.rs`.
    - `envelope/tests.rs` (`< 1,000` LOC):
      - Relocate existing `envelope.rs` unit tests + add comprehensive new unit tests verifying:
        - Exact `profile_dz_at_radius(cutting_radius_at_dz(dz)) == dz` round-trip inversion (`< 1e-9 mm`) for `TaperedBall` and reconciled `Conical` across shallow, tangent, mid-flank, and flute-capped depths.
        - Exact $C^1$ numerical derivative continuity at `(r_tan, z_tan)` for `TaperedBall`.
        - Exact `revolved_profile()` station verification for all 11 `CutterGeometry` variants (verifying every `Cutting`-zone vertex `(r, z)` satisfies `|r - cutting_radius_at_dz(z)| < 1e-6` or exact segment corner matching, zero negative radii, strictly monotonic `z` for monotonic tools, exact `(r_tip, 0)` presence on `ChamferMill`, and exact `(r_tan, z_tan)` presence on `TaperedBall`).
  - `crates/chip-tools/src/fusion_import.rs` (`1,057` LOC):
    - Add `#[serde(rename = "TPD", alias = "tip-diameter", default)]` on `FusionGeomRaw::tpd`.
    - Filter `g.sig` with `.filter(|&v| v.is_finite() && v > 0.0)` BEFORE falling back to `g.ta` so Fusion 360's exported `SIG = 0.0` never suppresses `TA`.
    - Fix `"engraving"` mapping: interpret `DC` as tip diameter when `SFDM > DC` (or honor `TPD`/`tip-diameter` when provided), compute `included_angle_deg = 2.0 * TA` (or `SIG > 0`), and set upper `diameter_mm = sfdm_mm.max(tip_mm + 2.0 * lcf_mm * half_rad.tan()).min(sfdm_mm)` when `sfdm_mm > tip_mm`.
    - Support `"tapered mill"`, `"tapered ball end mill"`, and `"ball end mill"` with positive `TA > 0.0`:
      - Emit `CutterGeometry::TaperedBallEndmill` when `ball end mill` has `TA > 0.0`, when type is `tapered ball end mill`, or when `tapered mill` has spherical tip radius `RE >= 0.45 * DC`.
      - Emit `CutterGeometry::ChamferMill` when `tapered mill` has a flat/small-corner tip (`RE < 0.45 * DC`), preserving `tip_diameter_mm = dc_mm`, `included_angle_deg = 2.0 * TA`, and upper `diameter_mm = sfdm_mm.max(dc_mm + 0.1)`.
    - Add unit tests for all 5 Fusion 360 JSON payloads (metric & inch, `SIG = 0` + `TA = 10`, `"tip-diameter"`, `"engraving"` `DC = 0.1 / SFDM = 3.175 / TA = 10`, `"ball end mill"` with `TA = 5`, `"tapered mill"` with `RE = 0.5 * DC` and flat-tip `"tapered mill"`).
  - `crates/chip-tools/src/materials.rs` (`1,631` LOC):
    - Add `CutterGeometry::TaperedBallEndmill` arms to `derive_preset_for_material` and helper factors (`vc_factor = 0.85`, conservative tip-scaled `ap`/`ae` bounded by `tip_diameter_mm` with tapered-stiffness bonus over straight micro ball endmills of equal tip diameter).
    - Add unit tests verifying finite, sensible derived presets across Aluminum, Hardwood, Brass, and Acrylic for a `0.5 mm` and `1.0 mm` tip tapered ball nose.
  - `crates/chip-machines/src/builtin_machines/carvera/` (**split `carvera.rs` (`2,219` LOC) cleanly into `carvera/mod.rs` + `carvera/tapered_tools.rs` or `carvera/tools.rs`**):
    - Add **`T27` — `20° 0.1mm Tip 1FL V-Engraving Bit (1/8" Shank)`** (`id: "t27_20deg_01mm_engrave"`, `product_id: "V20-01"`, `CutterGeometry::ChamferMill { diameter_mm: 3.175, tip_diameter_mm: 0.1, included_angle_deg: 20.0, flute_length_mm: 8.75, overall_length_mm: 38.0, shank_diameter_mm: 3.175, flutes: 1 }`, `stickout_length_mm: 16.0`) with curated multi-material presets.
    - Add **`T28` — `5° R0.5mm (1.0mm Tip) 2FL Tapered Ball Nose (1/8" Shank)`** (`id: "t28_5deg_r05_tapered_ball"`, `product_id: "TB-R05-5DEG"`, `CutterGeometry::TaperedBallEndmill { tip_diameter_mm: 1.0, taper_angle_deg: 5.0, flute_length_mm: 15.0, overall_length_mm: 38.0, shank_diameter_mm: 3.175, flutes: 2 }`, `stickout_length_mm: 20.0`) with curated multi-material presets.
    - Ensure all Carvera tiers (`Carvera`, `CarveraAir`, `CarveraZ1`) validate cleanly (`tool.validate().is_ok()` for all 28 tools) and update existing tool-count unit assertions in `chip-machines` if any assert the previous count `26`.
  - **Minimal compile-fix stubs (ONLY where exhaustive `match` on `CutterGeometry` / `CutterEnvelopeShape` requires a temporary arm so the workspace compiles cleanly at Wave 1 exit):**
    - Wait: keep Wave 1 strictly clean! Any exhaustive match in `chip-cam`, `chip-stock`, `chip-sim`, `chip-gui`, `chip-cli`, `chip-mcp` that breaks compilation when `TaperedBallEndmill` / `TaperedBall` is added gets a minimal compile-safe fallback arm (annotated `// TODO(p49-m2..m5): full tapered-ball implementation`) in `p49-m1` so `cargo test --locked --workspace` passes 100% green at the end of Wave 1 before Wave 2 fans out in parallel!
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-tools -p chip-machines
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-tools/src/envelope/*.rs crates/chip-machines/src/builtin_machines/carvera/*.rs
```
