[Phase 50 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p50-m2 — Canonical G-Code Structured Header Schema & Cutter Classification

## Goal

Move ChipCutter's structured G-code header schema, field keys, all-11-variant cutter-kind classification, and formatter/parser helpers into `chip-cl::header_schema` (already depended on by both `chip-post` and `chip-gcode`). Eliminates three confirmed divergences at `v0.49.0`:

1. `chip-gcode::comments::HeaderCutterKind` covers only 7 cutter types (missing `ThreadMill`, `LollipopEndmill`, `SlotMill`, and `DovetailCutter`), `chip-post` only emits `T<n> Spec:` continuation lines for `TaperedBallEndmill` and `ChamferMill`, and `infer_cutter_kind` matches `"endmill"` on `"Lollipop Endmill"`, misclassifying it as `FlatEndmill`.
2. `parse_chipcutter_stock` and `parse_chipcutter_safe_z` in `crates/chip-gcode/src/comments.rs` apply `parse_number_with_optional_unit` AND line-level `unit_scale_from_suffix`, creating an inch-header `25.4×` double-scaling hazard when both per-token and trailing unit markers appear.
3. Fixture datum-pin setups emit `"WCS Zero:"` twice in `crates/chip-post/src/emitter.rs` (lines `619` and `761`), and `chip-gcode` silently drops the second datum-pin line because `wcs_origin_hint.is_none()` already fired on line `619`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-50-m2` / `../ChipCutter-wt-p50-m2` (**Wave 1** — disjoint from `p50-m1` and `p50-m3`)
- **Crates & Files Owned:**
  - `crates/chip-cl/src/header_schema.rs` (**new module**) & `crates/chip-cl/src/lib.rs` (`15` LOC):
    - Define canonical header key constants (`HEADER_KEY_GENERATOR`, `HEADER_KEY_PROJECT`, `HEADER_KEY_SETUP`, `HEADER_KEY_WCS_ZERO`, `HEADER_KEY_DATUM_PIN`, `HEADER_KEY_WCS_FROM_PIN`, `HEADER_KEY_PART_CENTER_FROM_PIN`, `HEADER_KEY_STOCK`, `HEADER_KEY_ROTARY_4TH`, `HEADER_KEY_SAFE_Z`, `HEADER_KEY_TOOLS_USED`, `HEADER_KEY_EST_CYCLE`).
    - Define canonical `HeaderCutterKind` covering **all 11** `CutterGeometry` variants:
      `FlatEndmill`, `BallEndmill`, `TaperedBallEndmill`, `BullNoseEndmill`, `ChamferMill`, `TwistDrill`, `FaceMill`, `ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter` — with explicit canonical header tags (`Flat`, `Ball`, `TaperedBall`, `BullNose`, `Chamfer`, `Drill`, `FaceMill`, `ThreadMill`, `Lollipop`, `SlotMill`, `Dovetail`), `as_tag(&self) -> &'static str`, and `parse_tag(s: &str) -> Option<Self>`.
    - Define `HeaderToolSpec` struct capturing structured `T<n> Spec:` fields (explicit `cutter_kind: HeaderCutterKind`, optional `diameter_mm`, `corner_radius_mm`, `tip_diameter_mm`, `included_angle_deg`, `taper_angle_deg`, `point_angle_deg`, `side_angle_deg`, `flute_length_mm`, `neck_diameter_mm`, `neck_length_mm`, `pitch_mm`, `teeth_count`, `thread_angle_deg`, `shank_diameter_mm`, `stickout_mm`) plus canonical `format_tool_spec_line(&self, unit: DisplayUnit, decimals: usize) -> String` and `parse_tool_spec_line(line: &str) -> Option<HeaderToolSpec>`.
    - Provide canonical unit-safe numeric parsing helper (`parse_dimension_mm(token: &str, line_default_unit: Option<DisplayUnit>) -> Option<f64>`) that strips and applies an explicit per-token unit **at most once**, falling back to `line_default_unit` ONLY when the token itself carries no unit suffix—making inch double-scaling structurally impossible.
    - Add thorough unit tests in `chip-cl` verifying lossless `format -> parse` round-trips for all 11 cutter kinds in both `mm` and `in` units, zero double-scaling on inch tokens with trailing `"in"` line suffixes, and zero misclassification of `"Lollipop Endmill"`.
  - `crates/chip-post/src/emitter.rs` (`1,149` LOC):
    - Emit every structured header key via `chip_cl::header_schema` constants.
    - Emit canonical `T<n> Spec:` continuation lines via `HeaderToolSpec::format_tool_spec_line` for all specialty cutters (`TaperedBallEndmill`, `ChamferMill`, `BullNoseEndmill`, `FaceMill`, `TwistDrill`, `ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`) and optional compact kind tags for `FlatEndmill`/`BallEndmill` (preserving all existing human-readable `T<n>:` summary lines for backward compatibility with existing G-code assertions).
    - Deduplicate `"WCS Zero:"` when `setup_in.fixture_datum` is anchored at the datum pin: emit a single consolidated `"WCS Zero:     At Datum Pin (...) | Z0: ..."` line (instead of emitting both line `619` and line `761`) so every posted program has exactly one `"WCS Zero:"` header line.
  - `crates/chip-gcode/src/comments.rs` (`927` LOC) & `crates/chip-gcode/src/lib.rs`:
    - Re-export `chip_cl::header_schema::HeaderCutterKind` (11 variants) instead of maintaining a private 7-variant duplicate.
    - Extend `HeaderToolHint` with optional undercut/specialty fields (`neck_diameter_mm`, `neck_length_mm`, `pitch_mm`, `teeth_count`, `thread_angle_deg`, `side_angle_deg`, `point_angle_deg`).
    - Delegate ChipCutter header prefix matching, `T<n> Spec:` parsing, and unit-safe dimension extraction (`parse_chipcutter_stock`, `parse_chipcutter_safe_z`) to `chip_cl::header_schema`—fixing inch double-scaling permanently.
    - Fix heuristic `infer_cutter_kind` fallback ordering for third-party comments so `"lollipop"` / `"dovetail"` / `"slot"` / `"t-slot"` / `"thread"` match **before** generic `"endmill"`.
  - `crates/chip-project/src/backplot.rs` (`1,458` LOC — header-hint resolution only, lines `430-560`):
    - Update `tool_from_header_hint` to construct exact `CutterGeometry::ThreadMill`, `LollipopEndmill`, `SlotMill`, and `DovetailCutter` (as well as all 7 existing variants) from `HeaderToolHint`, preserving neck/pitch/angle/flute parameters from `HeaderToolSpec` and passing `Tool::validate()` cleanly.
    - Add end-to-end `chip-post -> chip-gcode -> chip-project::backplot` round-trip unit tests covering all 11 cutter types, inch (`G20`) box & cylindrical headers + safe Z, and fixture-plate datum-pin setups (asserting exactly `1` `"WCS Zero:"` line).
- **Incoming `@ignore` Scenarios Covered (untagged in `p50-m6`):**
  - `behavior/post/gcode_header_roundtrip_parity.feature` (`6` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cl -p chip-post -p chip-gcode -p chip-project
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-cl/src/*.rs crates/chip-post/src/emitter.rs crates/chip-gcode/src/comments.rs crates/chip-project/src/backplot.rs
```
