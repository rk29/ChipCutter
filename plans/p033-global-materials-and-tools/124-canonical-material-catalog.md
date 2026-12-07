# Milestone 124 Implementation Plan — Canonical Material Linkage, Match Quality Diagnostics, & Expanded Built-In Material Catalog

## Goal

Establish a single canonical material vocabulary connecting **Project Properties → Workpiece Material** with **Tool Library & Operation Material Presets**:
1. Expand the built-in `WorkpieceMaterialProfile` catalog to include common machining materials already referenced in built-in machine tool libraries (`Epoxy / Tooling Board` and `Machinable Wax`).
2. Add backward-compatible canonical `material_id: Option<String>` linkage to `CuttingPreset` so presets explicitly reference built-in workpiece material profiles instead of relying solely on inconsistent free-text strings.
3. Replace silent score-0 fallbacks in preset matching with structured `PresetMatchQuality` (`Exact`, `FamilyFallback`, `Mismatch`) so downstream UI, CLI, and Advisor layers can accurately distinguish true matches from mismatches.

---

## Scope & Ownership

- **Crates:**
  - `chip-tools` (`crates/chip-tools/src/materials.rs`, `crates/chip-tools/src/feeds_speeds.rs`, `crates/chip-tools/src/fusion_import.rs`, `crates/chip-tools/src/lib.rs`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - All 11 existing built-in material IDs, names, physics parameters, and canonical ordering remain unchanged.
  - Legacy `.chip.toml`, `.tools.toml`, and Fusion 360 `.tools` JSON files without `material_id` deserialize cleanly (`#[serde(default, skip_serializing_if = "Option::is_none")]`).
  - Existing `match_best_preset_for_material` signature remains intact and deterministic.

---

## Proposed Changes

### 1. Expand Built-In Workpiece Material Catalog (`crates/chip-tools/src/materials.rs`)
- Append two curated built-in `WorkpieceMaterialProfile` entries (bringing the catalog from 11 to 13) in their appropriate `MaterialCategory` groups:
  - `EPOXY_TOOLING_BOARD_ID = "epoxy-tooling-board"` — **Epoxy / Tooling Board** (`MaterialCategory::Composite`, `u_s = 0.20 J/mm³`, `K_c = 200 N/mm²`, `k_r = 0.35`, `h_min = 0.012 mm`, `max_recommended_chipload_factor = 0.025`, `recommended_sfm_range_m_min = (140.0, 420.0)`, `gummy_chip_weld_risk = false`, `preferred_coolant = CoolantMode::Disabled`, keywords: `&["tooling board", "epoxy board", "epoxy", "renshape", "butterboard"]`).
  - `MACHINABLE_WAX_ID = "machinable-wax"` — **Machinable Wax** (`MaterialCategory::Plastic`, `u_s = 0.08 J/mm³`, `K_c = 80 N/mm²`, `k_r = 0.30`, `h_min = 0.015 mm`, `max_recommended_chipload_factor = 0.035`, `recommended_sfm_range_m_min = (150.0, 450.0)`, `gummy_chip_weld_risk = true`, `preferred_coolant = CoolantMode::AirBlast`, keywords: `&["wax", "machinable wax", "ferris"]`).
- Update `MaterialCategory::Wood::fallback_tokens()` and `MaterialCategory::Composite::fallback_tokens()` so `"tooling board"` / `"epoxy"` route cleanly to `Composite` (not `Wood`).
- Export both new ID constants from `chip_tools`.

### 2. Add Canonical `material_id` to `CuttingPreset` (`crates/chip-tools/src/feeds_speeds.rs`, `fusion_import.rs`)
- Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub material_id: Option<String>` to `CuttingPreset`.
- Add builder method `CuttingPreset::with_material_id(mut self, material_id: impl Into<String>) -> Self` (setting `material_id` when non-empty).
- Add `infer_material_id_for_preset(preset: &CuttingPreset) -> Option<String>` in `materials.rs`:
  - Returns `Some(id)` if `preset.material_id` is already set to a valid built-in ID, or if `preset.material` / `preset.name` / `preset.id` achieves a strong exact/specific keyword match (`score >= 500`) against a built-in material profile.
  - Returns `None` for ambiguous or custom material labels.
- In `fusion_import.rs`, populate `material_id` via `infer_material_id_for_preset` on imported Fusion 360 cutting presets when unambiguous.

### 3. Structured `PresetMatchQuality` & Honest Matching (`crates/chip-tools/src/materials.rs`)
- Add public types:
  - `PresetMatchQuality`: `Exact`, `FamilyFallback`, `Mismatch` (`Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize`, `#[serde(rename_all = "snake_case")]`).
  - `PresetMatchResult<'a>`: `{ pub preset: &'a CuttingPreset, pub quality: PresetMatchQuality, pub score: u32 }`.
- Upgrade `score_preset_against_material`:
  - **Tier 0 (`1500` → `Exact`):** `preset.material_id` matches `material.id` (case-insensitive).
  - **Tier 1 (`950..=1200` → `Exact`):** Exact material/preset name match.
  - **Tier 2 (`500..=660` → `Exact`):** Primary specific keyword match (e.g., `"6063"` for `aluminum-6063-t5`, `"brass"` for `brass-c360`, or explicit custom material name token match).
  - **Tier 3 (`1..500` → `FamilyFallback`):** Same `MaterialCategory` (e.g., `preset.material_id` belongs to the same `MaterialCategory` as `material.category`, or broad family keyword/fallback token such as `"aluminum"` matching `6061` for a `7075` project).
  - **Tier 4 (`0` → `Mismatch`):** No overlap between preset and workpiece material (e.g., `Aluminum 6061` preset evaluated against `Brass C360` or `Hardwood`).
- Add:
  - `evaluate_preset_match(preset: &CuttingPreset, material: &WorkpieceMaterialProfile) -> PresetMatchQuality`
  - `match_best_preset_with_quality<'a>(tool: &'a Tool, material: &WorkpieceMaterialProfile) -> Option<PresetMatchResult<'a>>`
- Keep `match_best_preset_for_material` returning `match_best_preset_with_quality(tool, material).map(|r| r.preset)` so existing callers remain 100% compatible.

---

## Verification Plan

1. **Catalog & Physics Invariants (`chip-tools`):**
   - Verify all 13 built-in materials have unique IDs, finite positive physics constants (`u_s`, `K_c`, `h_min`, `sfm_range`), and valid keyword tables.
2. **Match Quality Classification Tests (`chip-tools`):**
   - `material_id` match yields `PresetMatchQuality::Exact` and beats keyword-only matches.
   - `Aluminum 6061-T6` preset against `Aluminum 7075-T6` project yields `PresetMatchQuality::FamilyFallback`.
   - `Aluminum 6061-T6` preset against `Brass C360` or `Hardwood` project yields `PresetMatchQuality::Mismatch` (`score == 0`) instead of silently appearing matched.
   - Legacy TOML/JSON without `material_id` round-trips cleanly and infers canonical IDs accurately.
3. **Workspace Gate:**
   - `cargo clippy -p chip-tools --all-targets -- -D warnings && cargo test -p chip-tools`.
