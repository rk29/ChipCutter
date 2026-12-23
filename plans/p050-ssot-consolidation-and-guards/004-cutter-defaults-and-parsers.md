[Phase 50 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p50-m4 — Canonical Cutter Defaults & Shared CLI/MCP Domain Parsers

## Goal

Centralize cutter-kind slug parsing, valid default `CutterGeometry` construction, canonical cutter editor clamp constants, and core domain string parsers (`OperationKind`, `StrategyParams::set_stepover`, `BoxAnchor27`, `HeightSpec`, `WorkOffsetSlot`, `DisplayUnit`) onto their owning domain types so `chip-gui`, `chip-cli`, `chip-mcp`, and `chip-project::backplot` share one validated source of truth. Eliminates two classes of high-severity active bugs at `v0.49.0`:

1. **Divergent Cutter Defaults & Type-Switch Builders (`chip-cli`, `chip-mcp`, `chip-gui`, `chip-project`):**
   - `chip-mcp` `tools_manage(action="add")` silently maps `"thread_mill"`, `"lollipop"`, `"slot_mill"`, and `"dovetail"` to `FlatEndmill` with no error.
   - `chip-cli` sets `LollipopEndmill.flute_length_mm = d * 0.9` instead of `CutterGeometry::lollipop_sphere_height_mm(d, nd)`.
   - `chip-gui` constructs invalid micro `BullNoseEndmill` cutters (`corner_radius = (0.1 * d).max(0.2) > 0.5 * d` when `d < 0.4 mm`).
   - All 4 surfaces disagree on `FaceMill` outside-diameter and `TwistDrill` flute-count defaults.
2. **CLI vs. MCP Domain Parser & Operation Parameter Divergences:**
   - `chip-mcp/src/executor/ops_pipeline.rs:151-163` silently drops `stepover` on 7 strategies (`Contour2D`, `Pencil3D`, `Rotary2Linear`, `Rotary4AxisSim`, `SlotUndercut`, `Dovetail`) and writes the wrong field (`p.stepover` instead of `a.optimal_load`) on `Pocket2D::Adaptive`.
   - `chip-mcp` `parse_box_anchor` silently falls back to `VOLUMETRIC_CENTER` on invalid strings instead of returning an error, and defaults Z to `Center` versus CLI's `Max`.
   - `parse_height_spec` syntax disagrees (`<ref>:<expr>` in CLI vs. bare numeric Z in MCP), error-vs-clamp handling differs for non-positive RPM/feed, and strategy alias tables disagree across CLI and MCP.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-50-m4` / `../ChipCutter-wt-p50-m4` (**Wave 2** — forks after Wave 1 merges)
- **Crates & Files Owned:**
  - `crates/chip-tools/src/model.rs` (`1,185` LOC) & `crates/chip-tools/src/lib.rs`:
    - Add canonical `CutterKind` enum (covering all 11 variants) with `CutterKind::from_slug(raw: &str) -> Result<Self, String>` supporting all canonical slugs and documented aliases (`flat`, `ball`, `tapered-ball`, `bull-nose`, `chamfer`, `v-bit`, `drill`, `face-mill`, `thread-mill`, `lollipop`, `slot-mill`, `dovetail`, underscore & hyphen forms) and returning an explicit error on unknown slugs.
    - Add `CutterGeometry::default_for_kind(kind: CutterKind, diameter_mm: f64) -> Self` (and `default_for_kind_preserving(kind: CutterKind, prev: &CutterGeometry) -> Self` for GUI type-switching):
      - Guarantees valid `Tool::validate()` invariants across every finite positive diameter (`> 0.0`), including micro `BullNoseEndmill` (`corner_radius_mm = (0.1 * d).min(0.45 * d)` strictly `< 0.5 * d` even for `d = 0.15 mm`), exact `CutterGeometry::lollipop_sphere_height_mm(d, nd)` for `LollipopEndmill`, canonical `FaceMill` outside diameter (`d + 2.0`), and canonical `TwistDrill` (`2` flutes, `118°` point angle).
    - Export canonical UI/validation range constants (`CHAMFER_INCLUDED_ANGLE_DEG_RANGE`, `TAPER_ANGLE_DEG_RANGE`, `DRILL_POINT_ANGLE_DEG_RANGE`, `DOVETAIL_SIDE_ANGLE_DEG_RANGE`, `SPINDLE_RPM_RANGE`) so `geometry_editor.rs`, `presets_editor.rs`, and `tool_tab.rs` share identical bounds.
  - `crates/chip-math/src/units.rs` & `crates/chip-cl/src/types.rs`:
    - Add `DisplayUnit::parse(raw: &str) -> Result<Self, String>` and `WorkOffsetSlot::parse(raw: &str) -> Result<Self, String>` returning explicit errors on invalid strings.
  - `crates/chip-cam/src/{operation.rs,heights.rs,wcs.rs}`:
    - Add `OperationKind::parse_slug(raw: &str) -> Result<Self, String>` with one unified alias table covering all strategies.
    - Add `StrategyParams::set_stepover(&mut self, stepover: ParamLength) -> Result<(), String>` handling every strategy that accepts stepover—specifically `Facing`, `Pocket2D` (routing `Adaptive` to `a.optimal_load` and raster/offset to `p.stepover`), `Contour2D`, `Adaptive3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`, `Rotary2Linear`, `Rotary4AxisSim`, `SlotUndercut`, and `Dovetail`—and returning a clear error when called on a non-stepover strategy (such as `Drill`).
    - Add `BoxAnchor27::parse(raw: &str) -> Result<Self, String>` rejecting invalid strings with an explicit error and enforcing one canonical Z default (`Max` when only XY corner/edge is given, explicit `center`/`volumetric-center` for volumetric center).
    - Add `HeightSpec::parse(raw: &str, eval_ctx: &EvalContext) -> Result<Self, String>` supporting both `<ref>:<expr>` and explicit bare numeric absolute/offset expressions consistently across CLI and MCP.
  - `crates/chip-gui/src/panels/tool_library/geometry_editor.rs` (`1,212` LOC — **shrinks ~180 LOC**):
    - Replace inline per-variant default construction in type-switching (`lines 21-253`) with `CutterGeometry::default_for_kind_preserving`, fixing invalid micro bull-nose radii.
    - Replace hardcoded angle clamp literals (`lines 389-390`, `421-422`, `816-817`) with canonical constants from `chip-tools::model`.
  - `crates/chip-project/src/backplot.rs` (`1,458` LOC — `BackplotToolBinding::into_tool` only):
    - Delegate baseline geometry defaults in `BackplotToolBinding::Spec::into_tool` to `CutterGeometry::default_for_kind` before applying explicit optional overrides.
  - `crates/chip-cli/src/commands/{tools/geometry.rs,op.rs,author_util.rs,setup/stock_wcs.rs,workholding_fixtures.rs}` (`461` / `1,416` / `649` / `stock_wcs.rs` / `488` LOC) and `crates/chip-mcp/src/executor/{tools_profiles.rs,ops_pipeline.rs,mod.rs,setups_workholding.rs}` (`1,107` / `1,312` / `988` / `2,451` LOC):
    - Delete duplicate parser functions and wire both `chip-cli` and `chip-mcp` directly onto `CutterKind::from_slug`, `CutterGeometry::default_for_kind`, `OperationKind::parse_slug`, `StrategyParams::set_stepover`, `BoxAnchor27::parse`, `HeightSpec::parse`, `WorkOffsetSlot::parse`, and `DisplayUnit::parse`.
    - Enforce identical explicit error rejection for non-positive RPM / cutting feed / plunge feed across both CLI and MCP (zero silent clamping of `<= 0.0` to `1.0`!).
    - Keep `crates/chip-mcp/src/executor/setups_workholding.rs` strictly below `2,400` LOC (net shrink by deleting duplicated inline anchor/fixture parsers; extract a focused submodule if needed).
    - Regenerate `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/SKILL.md` only if any CLI help text changes; confirm `cli_docs_parity` and `cli_skill_parity` stay 100% green.
- **Incoming `@ignore` Scenarios Covered (untagged in `p50-m6`):**
  - `behavior/cam/cutter_defaults_and_parser_parity.feature` (`18` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-tools -p chip-math -p chip-cl -p chip-cam -p chip-project -p chip-cli -p chip-mcp -p chip-gui --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-mcp/src/executor/setups_workholding.rs crates/chip-cli/src/commands/op.rs crates/chip-gui/src/panels/tool_library/geometry_editor.rs crates/chip-tools/src/model.rs
```
