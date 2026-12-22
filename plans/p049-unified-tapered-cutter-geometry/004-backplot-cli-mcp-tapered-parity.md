[Phase 49 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p49-m4 — Backplot, Post Headers, CLI, & MCP Tapered Parity

## Goal

Eliminate every hardcoded `90°` chamfer and straight-ball fallback across G-code post-processor tool headers, standalone G-code backplot resolution, the `chipcutter` CLI, and the `chip-mcp` server. Emit and parse exact taper angle, included angle, tip diameter, and `TaperedBallEndmill` metadata across ChipCutter and Fusion 360 / HSMWorks G-code headers, expose full `tapered-ball` and `ChamferMill` angle/tip authoring & editing across CLI (`tools add` / `tools edit`) and MCP (`tools_manage` `add`/`edit` + `verify_gcode` tool overrides), and regenerate `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/SKILL.md` so documentation and skill parity checks stay 100% green.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-49-m4` / `../ChipCutter-wt-p49-m4` (**Wave 2** — parallel & disjoint from `p49-m2` and `p49-m3`; lands before `p49-m5` wires `BackplotToolBinding::Spec` tapered fields in `backplot_inspector.rs`)
- **Crates & Files Owned:**
  - `crates/chip-post/src/emitter.rs` (`1,106` LOC):
    - Enrich emitted ChipCutter tool-table header comments for tapered cutters while remaining backward-compatible with existing parsers:
      - `ChamferMill`: include `[Angle: <deg>deg Tip: <tip><unit> Stickout: <st><unit>]`
      - `TaperedBallEndmill`: include `[Taper: <deg>deg Tip: <tip><unit> Shank: <shk><unit> Stickout: <st><unit>]`
      - Standard tools keep the existing concise `[Stickout: <st><unit>]` format.
  - `crates/chip-gcode/src/comments.rs` (`509` LOC):
    - Add `HeaderCutterKind::TaperedBallEndmill`.
    - Extend `HeaderToolHint` with `#[serde(default, skip_serializing_if = "Option::is_none")] pub tip_diameter_mm: Option<f64>`, `pub included_angle_deg: Option<f64>`, and `pub shank_diameter_mm: Option<f64>` (scaled properly in `finalize_program_units` when `uses_program_units && is_inch`).
    - Update `infer_cutter_kind` ordering so `"tapered ball"` / `"taper ball"` / `"tapered-ball"` matches `HeaderCutterKind::TaperedBallEndmill` **before** plain `"ball"` (eliminating the straight-ball misclassification!).
    - Upgrade `parse_chipcutter_tool_line` to extract optional `Angle:`, `Taper:`, `Tip:`, `Shank:`, and `Stickout:` bracket tags as well as fallback degree/tip descriptors in tool names (e.g. `20° 0.1mm Tip`, `5° Tapered Ball`).
    - Upgrade `parse_fusion_tool_line` (`T1 D=... CR=... TAPER=...deg - ...`) to detect `TaperedBallEndmill` whenever `TAPER=<deg>` is paired with `CR > 0` or `"ball"` / `"tapered"` description (recording `tip_diameter_mm`, `taper_angle_deg`, and `corner_radius_mm`), and preserve `TAPER=` as per-side half-angle for tapered/engraving/chamfer tools without discarding it on ball-nose tools.
    - Add unit tests covering ChipCutter and Fusion 360 headers (metric & inch `G20`) for `20°` V-engraving, `60°`/`90°` chamfer, and `5°` tapered ball-nose tools.
  - `crates/chip-project/src/backplot.rs` (`1,378` LOC):
    - Extend `BackplotToolBinding::Spec` (all new fields `#[serde(default)]` for 100% backward compatibility):
      - `pub is_tapered_ball: bool`
      - `pub tip_diameter_mm: Option<f64>`
      - `pub included_angle_deg: Option<f64>`
      - `pub taper_angle_deg: Option<f64>`
    - Update `BackplotToolBinding::into_tool`:
      - When `is_tapered_ball` is set, construct `CutterGeometry::TaperedBallEndmill` using `tip_diameter_mm.unwrap_or(d)`, `taper_angle_deg.unwrap_or(5.0).clamp(0.5, 44.0)`, `shank_diameter_mm.unwrap_or_else(|| d.max(3.175))`, and exact flute/overall lengths.
      - When `is_chamfer` is set, use `tip_diameter_mm.unwrap_or(0.0)` and `included_angle_deg.unwrap_or(90.0).clamp(5.0, 175.0)` (eliminating the hardcoded `0.0` tip / `90.0°` angle lock!).
    - Update `tool_from_header_hint`:
      - Add `Some(HeaderCutterKind::TaperedBallEndmill)` branch preserving exact `tip_diameter_mm`, `taper_angle_deg`, `flute_length_mm`, and `shank_diameter_mm`.
      - Update `Some(HeaderCutterKind::ChamferMill)` to preserve `hint.included_angle_deg` or `2.0 * hint.taper_angle_deg` AND `hint.tip_diameter_mm` (eliminating the hardcoded `90°` / `0.0` tip fallback whenever header metadata specifies them).
    - Update `resolve_backplot_stock` to compute `max_tool_radius` from `AnalyticCutterEnvelope::from_geometry(&r.tool.geometry).cutting_radius_mm()` so tapered cutters pad auto-fit stock using their full upper cutting radius.
    - Add unit tests verifying ChipCutter & Fusion header round-trips and explicit `BackplotToolBinding::Spec` overrides for `20°` V-engraving and `5°` tapered ball-nose programs.
  - `crates/chip-cli/src/commands/tools/{args.rs, geometry.rs}` (`494` / `390` LOC):
    - `args.rs`:
      - Extend `ToolsAddArgs` `--type` help text with `tapered-ball` and add `--taper-angle <DEG>` (per-side taper half-angle in degrees, for `tapered-ball`) while clarifying `--tip-diameter` applies to both `chamfer` and `tapered-ball`.
      - Extend `ToolsEditArgs` with `--tip-diameter <MM>`, `--included-angle <DEG>`, and `--taper-angle <DEG>` so existing `ChamferMill` and `TaperedBallEndmill` tools can be edited directly via CLI flags without raw JSON patching.
      - Keep `size_of::<Cli>() <= 64` and `size_of::<Commands>() <= 32` (Windows stack safety).
    - `geometry.rs`:
      - Add `"tapered-ball" | "tapered-ball-endmill" | "tapered-ball-nose"` arm to `build_cutter_geometry` (building `CutterGeometry::TaperedBallEndmill` with `tip_diameter_mm = args.tip_diameter.unwrap_or(d)`, `taper_angle_deg = args.taper_angle.unwrap_or(5.0)`, `shank_diameter_mm = args.shank_diameter.unwrap_or_else(|| d.max(3.175))`).
      - Update `apply_geometry_edits` for `CutterGeometry::TaperedBallEndmill` (`--diameter` / `--tip-diameter`, `--taper-angle`, `--flute-length`, `--overall-length`, `--shank-diameter`, `--flutes`) and wire `--tip-diameter` & `--included-angle` on `CutterGeometry::ChamferMill` (currently silently ignored by `..`!).
    - Also extend `chipcutter verify-gcode` tool override parsing (if flag-based `--tool` spec exists in `crates/chip-cli/src/commands/verify_gcode.rs`) to accept `tapered-ball` and optional angle/tip parameters cleanly.
    - Regenerate `docs/cli-reference.md`, `docs/cli-reference.html`, and update `skills/chipcutter-cli/SKILL.md` so `cli_docs_parity` and `cli_skill_parity` pass 100%.
  - `crates/chip-mcp/src/catalog/tools_schema.rs` (`1,087` LOC) & `crates/chip-mcp/src/executor/{tools_profiles.rs, backplot.rs}` (`781` / `823` LOC):
    - `tools_schema.rs`:
      - Extend `tools_manage` schema: add `"tapered_ball"` to `cutter_type` enum; add `tip_diameter_mm`, `taper_angle_deg`, and `shank_diameter_mm` properties; document `action: "edit"` support for `diameter_mm`, `tip_diameter_mm`, `included_angle_deg`, `taper_angle_deg`, `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, and `flutes`.
      - Extend `verify_gcode` `tool_overrides` item schema with `is_tapered_ball`, `tip_diameter_mm`, `included_angle_deg`, and `taper_angle_deg`.
    - `executor/tools_profiles.rs`:
      - In `tools_manage` `"add"`, add `"tapered_ball"` arm constructing `CutterGeometry::TaperedBallEndmill`, respect `tip_diameter_mm` & `shank_diameter_mm` on `"chamfer"` (eliminating hardcoded `tip_diameter_mm: 0.2`!), and validate via `new_tool.validate()`.
      - In `tools_manage` `"edit"`, support editing geometry fields (`diameter_mm`, `tip_diameter_mm`, `included_angle_deg`, `taper_angle_deg`, `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes`) and validate via `t.validate()`.
    - `executor/backplot.rs`:
      - Forward `is_tapered_ball`, `tip_diameter_mm`, `included_angle_deg`, and `taper_angle_deg` into `BackplotToolBinding::Spec` inside `tool_verify_gcode`.
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-post -p chip-gcode -p chip-project -p chip-cli -p chip-mcp
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_skill_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-post -p chip-gcode -p chip-project -p chip-cli -p chip-mcp --all-targets -- -D warnings
```
