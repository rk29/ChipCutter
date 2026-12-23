[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 49 — Unified Tapered Cutting Tool Geometry (Shipped — v0.49.0, p49-m1–p49-m6)

Establishes a **single canonical geometric source of truth** in `chip-tools` (`AnalyticCutterEnvelope`) for all cutting tool profiles — introducing first-class **`CutterGeometry::TaperedBallEndmill`** (exact tangent sphere-to-cone mathematics), reconciling **`CutterEnvelopeShape::Conical`** (`ChamferMill` / `TwistDrill`) upper radius against `flute_length_mm`, and adding **`AnalyticCutterEnvelope::revolved_profile()`** so path generation (`chip-cam`), all 6 CPU/GPU simulation backends (`chip-stock` / `chip-sim`), 2D Tool Library schematics (`chip-gui`), 3D viewport cutter meshes (`chip-gui`), importers (`fusion_import`), G-code post headers & standalone backplot (`chip-post` / `chip-gcode` / `chip-project`), CLI (`chip-cli`), and MCP (`chip-mcp`) all consume the exact same physical cutter profile with **zero new external Rust crates**. Eliminates duplicated profile geometry math, `.max(1.0)` / `.max(0.1)` schematic distortions, missed `(r_tip, 0)` corners, conical mushroom flanges, Fusion 360 engraving/`SIG = 0`/tapered-mill import defects, and hardcoded `90°` / straight-ball backplot fallbacks, while adding Makera Carvera's real **`20°` 0.1 mm-tip V-engraving bit** (`T27`) and **`5°` tapered ball-nose endmill** (`T28`) to the built-in Carvera starter catalog.

---

## Single-Source-of-Truth Architecture

Every downstream consumer in ChipCutter derives its cutting, clearance, and visual geometry from `AnalyticCutterEnvelope` in `chip-tools`:

```text
                       CutterGeometry (11 variants, f64 mm)
                   [includes new TaperedBallEndmill variant]
                                       │
                                       ▼
          ┌────────────────────────────────────────────────────────┐
          │   chip-tools :: AnalyticCutterEnvelope (SSOT, f64 mm)  │
          │  • Reconciled Conical upper_radius <= r_tip + Lf*tan α │
          │  • Exact TaperedBall tangent sphere-to-cone math:      │
          │      z_tan = R(1 - sin α), r_tan = R cos α             │
          │      r_top = min(R_shank, r_tan + (Lf - z_tan)*tan α)  │
          │  • profile_dz_at_radius(r)  <─ exact inverse ─>        │
          │      cutting_radius_at_dz(dz)                          │
          │  • cutting_z_interval_at_radius(r)                     │
          │  • revolved_profile() -> Vec<ProfileStation>           │
          │      (r_mm, z_mm, ProfileZone::{Cutting, Neck, Shank}) │
          └──────────┬───────────────────┬──────────────────┬──────┘
                     │                   │                  │
        ┌────────────▼──────┐   ┌────────▼────────┐   ┌─────▼──────────────┐
        │   chip-cam (m2)   │   │ chip-stock /    │   │   chip-gui (m5)    │
        │ SurfaceCutterShape│   │  chip-sim (m3)  │   │ • 2D schematic     │
        │ • Drop/Push-cutter│   │ • GpuToolProfile│   │   (geometry_editor)│
        │ • Cusp stepover   │   │   SHAPE_TAPERED │   │ • 3D viewport mesh │
        │ • Deburr3D        │   │   _BALL = 9     │   │   (tool_mesh.rs)   │
        │ • Physics & Reach │   │ • 6 CPU/GPU sims│   │   <= 0.01 mm parity│
        └───────────────────┘   └─────────────────┘   └────────────────────┘
                                         ▲
        ┌────────────────────────────────┴─────────────────────────────────┐
        │   Importers, Post Headers, Backplot, CLI, & MCP (m1 + m4)        │
        │ • fusion_import.rs (tapered mill, ball+TA, engraving, SIG>0, TPD)│
        │ • carvera.rs (T27 20° 0.1 mm V-bit, T28 5° R0.5 mm tapered ball) │
        │ • chip-post emitter.rs + chip-gcode comments.rs + backplot.rs    │
        │ • chip-cli tools add/edit + chip-mcp tools_manage / verify_gcode │
        └──────────────────────────────────────────────────────────────────┘
```

### Core Mathematical & Compatibility Invariants

1. **Zero Serde Breakage:** `CutterGeometry::TaperedBallEndmill { tip_diameter_mm, taper_angle_deg, flute_length_mm, overall_length_mm, shank_diameter_mm, flutes }` (`#[serde(rename = "tapered_ball_endmill")]`) is additive; every existing `BallEndmill` and `ChamferMill` project (`.chip.toml` / `.chipz`) deserializes identically with zero schema migration required.
2. **Exact Tangent Sphere-to-Cone Continuity (`TaperedBall`):**
   - Tip radius $R = 0.5 \cdot \text{tip\_diameter\_mm}$, taper half-angle $\alpha = \text{taper\_angle\_deg} \cdot \frac{\pi}{180}$ (`0° < taper_angle_deg < 45°`).
   - Exact tangency transition: $z_{\text{tan}} = R(1 - \sin\alpha)$, $r_{\text{tan}} = R \cos\alpha$.
   - Upper cutting radius at $z = L_f$: $r_{\text{top}} = \min\big(R_{\text{shank}},\; r_{\text{tan}} + (L_f - z_{\text{tan}})\tan\alpha\big)$ (with upper cone height $z_{\text{cone\_top}} = \min\big(L_f,\; z_{\text{tan}} + (r_{\text{top}} - r_{\text{tan}})/\tan\alpha\big)$).
   - Horizontal Minkowski disk dilation by radial stock-to-leave $s_r \ge 0$ shifts every radial coordinate by $+s_r$ (`flat_radius_mm = s_r`, `upper_radius_mm = r_top + s_r`) while preserving exact $dz(0) = 0$, $C^1$ slope continuity $\frac{dz}{dr} = \cot\alpha$ at $(s_r + r_{\text{tan}}, z_{\text{tan}})$, and exact inversion between `profile_dz_at_radius(r)` and `cutting_radius_at_dz(dz)`.
3. **Reconciled `Conical` (`ChamferMill` / `TwistDrill`) Upper Radius:**
   - Inside `AnalyticCutterEnvelope::from_geometry`, `upper_radius_mm = r_nominal.min(r_tip + flute_length_mm * tan_half_angle)` and `cutting_radius_mm = upper_radius_mm`.
   - Guarantees `profile_dz_at_radius(r) <= flute_length_mm` for every valid $r \le r_{\text{upper}}$, exact inversion with `cutting_radius_at_dz(dz)`, and identical groove widths across CPU/GPU Heightfield, Tri-Dexel, Cylindrical, and visual profiles.
4. **Canonical Visual Revolved Profile (`revolved_profile()`):**
   - Both `crates/chip-gui/src/panels/tool_library/geometry_editor.rs` (2D schematic) and `crates/chip-gui/src/viewport/tool_mesh.rs` (3D viewport mesh) render directly from `AnalyticCutterEnvelope::revolved_profile()` — eliminating `.max(1.0)` / `.max(0.1)` clamps, preserving exact `(r_tip, 0)` and `(r_tan, z_tan)` corners, and guaranteeing `<= 0.01 mm` radial/axial parity against `AnalyticCutterEnvelope` across all 11 `CutterGeometry` variants.
5. **Zero New External Rust Crates:** Pure Rust + WGSL across all 6 milestones; `cargo deny check` (default and `flatpak-portal`) remains clean.

---

## Verified LOC Headroom Guardrails (`HEAD = e60a1aa2` / `v0.48.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC when splitting):

| File | Verified LOC (`e60a1aa2`) | Headroom to `2,500` | Phase 49 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-tools/src/envelope.rs` | `2,370` | `130` | **Split in `p49-m1`** into `envelope/{mod.rs, profile.rs, tests.rs}` (`< 1,500` LOC each) |
| `crates/chip-stock/src/gpu/tridexel.rs` | `2,260` | `240` | Keep changes minimal in `p49-m3`; place new parity/groove tests in a dedicated `tests/` integration file |
| `crates/chip-machines/src/builtin_machines/carvera.rs` | `2,219` | `281` | **Split in `p49-m1`** into `carvera/{mod.rs, tools.rs}` (or extract `T27`/`T28` + tests cleanly) to stay `< 2,000` LOC |
| `crates/chip-tools/src/materials.rs` | `1,631` | `869` | Safe headroom; add `TaperedBallEndmill` arms cleanly in `p49-m1` |
| `crates/chip-project/src/backplot.rs` | `1,378` | `1,122` | Safe headroom; extend `BackplotToolBinding::Spec` & `tool_from_header_hint` in `p49-m4` |
| `crates/chip-gui/src/panels/tool_library/geometry_editor.rs` | `1,308` | `1,192` | **Shrinks substantially in `p49-m5`** (~400 LOC removed by replacing duplicated per-cutter schematic code with `revolved_profile()`) |
| `crates/chip-stock/src/types.rs` | `1,241` | `1,259` | Safe headroom; update `RadialCutterProfile` delegation in `p49-m3` |
| `crates/chip-post/src/emitter.rs` | `1,106` | `1,394` | Safe headroom; emit optional angle/tip tool-table comments in `p49-m4` |
| `crates/chip-cam/src/machinability_physics.rs` | `1,098` | `1,402` | Safe headroom; add tapered stiffness & core-diameter model in `p49-m2` |
| `crates/chip-mcp/src/catalog/tools_schema.rs` | `1,087` | `1,413` | Safe headroom; add `tapered_ball`, `tip_diameter_mm`, `taper_angle_deg` fields in `p49-m4` |
| `crates/chip-tools/src/fusion_import.rs` | `1,057` | `1,443` | Safe headroom; fix tapered/engraving/`SIG > 0`/`tip-diameter` import in `p49-m1` |
| `crates/chip-cam/src/reach_analysis.rs` | `1,006` | `1,494` | Safe headroom; add tip-vs-upper reach checks for tapered cutters in `p49-m2` |
| `crates/chip-sim/src/surface_finish.rs` | `989` | `1,511` | Safe headroom; add `TaperedBall` contact diameter in `p49-m3` |
| `crates/chip-tools/src/model.rs` | `919` | `1,581` | Safe headroom; add `TaperedBallEndmill`, helpers, and validation in `p49-m1` |
| `crates/chip-mcp/src/executor/tools_profiles.rs` | `781` | `1,719` | Safe headroom; wire `tools_manage` `add`/`edit` tapered & chamfer fields in `p49-m4` |
| `crates/chip-gui/src/panels/backplot_inspector.rs` | `652` | `1,848` | Safe headroom; add `TaperedBall` & angle/tip quick-edit fields in `p49-m5` |
| `crates/chip-stock/src/gpu/types.rs` | `651` | `1,849` | Safe headroom; add `SHAPE_TAPERED_BALL = 9` in `p49-m3` (`64`-byte Pod layout unchanged) |
| `crates/chip-cam/src/surface3d/cutter.rs` | `583` | `1,917` | Safe headroom; add `SurfaceCutterShape::TaperedBall` derived from `AnalyticCutterEnvelope` in `p49-m2` |
| `crates/chip-gcode/src/comments.rs` | `509` | `1,991` | Safe headroom; parse `TaperedBallEndmill`, angle, and tip diameter in `p49-m4` |
| `crates/chip-gui/src/viewport/tool_mesh.rs` | `493` | `2,007` | **Shrinks in `p49-m5`** by revolving directly from `revolved_profile()` |
| `crates/chip-cli/src/commands/tools/geometry.rs` | `390` | `2,110` | Safe headroom; add `tapered-ball` & chamfer/taper edit flags in `p49-m4` |
| `crates/chip-gui/src/panels/project_tool_inspector.rs` | `234` | `2,266` | Safe headroom; display tip diameter, taper/included angle, & derived upper diameter in `p49-m5` |

*(Non-Rust WGSL shader note: `crates/chip-stock/src/gpu/tridexel_sweep.wgsl` is currently `2,384` lines; keep new `SHAPE_TAPERED_BALL` helpers concise and shared across axis sweepers.)*

---

## 3-Wave Execution Topology & Milestone Dependencies

```text
main (v0.48.0 / e60a1aa2 — Phase 49 planning baseline + 17 incoming @ignore scenarios)
 │
 ├── Wave 1 (Foundation — MUST land first on phase-49-unified-tapered-cutter-geometry):
 │    └── p49-m1 (chip-tools: TaperedBallEndmill, TaperedBall, reconciled Conical,
 │                revolved_profile(), fusion_import, materials; chip-machines: Carvera T27/T28)
 │
 ├── Wave 2 (Disjoint Domain Tracks — parallel worktrees after Wave 1 lands):
 │    ├── p49-m2 (chip-cam: SurfaceCutterShape::TaperedBall, drop/push-cutter, cusp stepover,
 │    │           deburr3d clearance, machinability_physics, reach_analysis, operation/validation)
 │    ├── p49-m3 (chip-stock + chip-sim: SHAPE_TAPERED_BALL = 9, all 6 CPU/GPU backends,
 │    │           surface_finish, CPU-vs-GPU parity & groove-width metrology tests)
 │    ├── p49-m4 (chip-post + chip-gcode + chip-project + chip-cli + chip-mcp:
 │    │           enriched headers, backplot resolution, CLI/MCP tools & docs/skill parity)
 │    └── p49-m5 (chip-gui: canonical 2D schematic + 3D mesh via revolved_profile(),
 │                Tool Library / Project Tool / Backplot inspectors — rebases after p49-m4
 │                for BackplotToolBinding::Spec tapered fields)
 │
 └── Wave 3 (Convergence — BDD Wiring, Coverage Refresh, Spec Sync, & Release Gate):
      └── p49-m6 (wire & untag all 17 incoming @ignore scenarios across all 4 drivers,
                  negative-assertion unit tests, 17/17 honesty_guards at 0 allowlists,
                  live 4-backend LLVM coverage & progression refresh, specs sync, SEEDS=3 gate)
```

---

## Baseline (`v0.48.0`) vs. Phase 49 Targets

| Metric | Verified `v0.48.0` Baseline (`e60a1aa2`) | Phase 49 Target (`p49-m6`) |
| :--- | :--- | :--- |
| `CutterGeometry` variants | `10` (no tapered ball nose) | **`11`** (adds first-class `TaperedBallEndmill`, 100% serde backward compatible) |
| Canonical visual profile source | Duplicated 2D schematic (`geometry_editor.rs`) & 3D mesh (`tool_mesh.rs`) with `.max(1.0)`/`.max(0.1)` clamps & mushroom flange | **Single `AnalyticCutterEnvelope::revolved_profile()`** powering both 2D & 3D visuals (`<= 0.01 mm` parity, zero clamps/flanges) |
| `Conical` (`ChamferMill`) `flute_length_mm` agreement | `upper_radius_mm` uncapped vs `flute_length_mm` | **Reconciled in `AnalyticCutterEnvelope::from_geometry`** across CAM, all 6 sim backends, and visuals |
| GPU compute cutter shape discriminants | `9` (`0..=8`, no `TaperedBall`) | **`10`** (`SHAPE_TAPERED_BALL = 9` in 64-byte Pod `GpuToolProfile` across all 3 WGSL sweepers) |
| Built-in Makera Carvera starter catalog | `26` tools (`T1`–`T26`; missing `20°` V-bit & `5°` tapered ball nose) | **`28` tools** (`+T27` `20°` 0.1 mm tip V-engraving bit, `+T28` `5°` R0.5 mm tapered ball nose) |
| Fusion 360 tapered / engraving import | Drops `tapered mill`, strips `TA` on ball mills, mis-reads `SIG = 0` & engraving `DC`/`SFDM` | **Lossless import** of tapered ball, tapered mill, engraving, `SIG > 0` filtering, and `tip-diameter` alias |
| Standalone G-code backplot tapered tools | Hardcoded `90°` chamfer & straight-ball fallbacks | **Exact angle, tip diameter, & `TaperedBallEndmill`** from ChipCutter/Fusion headers, CLI, MCP, and GUI overrides |
| Active BDD scenarios (`behavior/`) | `1,315` Active across `131` files (`0` `@ignore`) | **`1,332` Active across `134` files** (`+17` incoming scenarios wired & untagged across all 4 drivers, `0` `@ignore`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `17 / 17` passing (`0` allowlists) | **`17 / 17` passing (`0` allowlists)** |
| Production file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` files `> 2,500` LOC** (`envelope.rs` & `carvera.rs` split cleanly) |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` BDD Scenario Inventory (`17` Expanded Scenarios Across `3` New Files)

All incoming scenarios are committed with `@ignore` at the Phase 49 planning baseline, follow every requirement in `behavior/RULES.md` (defined personas, randomized `$<name>` scenario variables, `Scenario Outline:` matrices, single-target `When`, atomic current-state `Then`, zero vague phrasing), and pass `17/17` `honesty_guards` from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| `behavior/cam/tapered_cutter_geometry_and_imports.feature` | CNC Machinist | 5 | `8` | `p49-m1`, `p49-m2`, `p49-m4`, wired in `p49-m6` |
| `behavior/simulation/tapered_cutter_stock_simulation.feature` | CNC Machinist | 3 | `6` | `p49-m1`, `p49-m3`, `p49-m4`, wired in `p49-m6` |
| `behavior/gui/tapered_cutter_visuals_and_editors.feature` | CNC Machinist | 3 | `3` | `p49-m1`, `p49-m4`, `p49-m5`, wired in `p49-m6` |
| **Total** | | **11** | **`17`** | All untagged to `0` `@ignore` in `p49-m6` |

---

## Milestones

### Milestone p49-m1 — Canonical Cutter Profile, `TaperedBallEndmill`, Importers, & Carvera Built-Ins ([`001-canonical-cutter-profile-and-importers.md`](001-canonical-cutter-profile-and-importers.md))
- Add `CutterGeometry::TaperedBallEndmill` (`model.rs`), `CutterEnvelopeShape::TaperedBall`, reconciled `Conical` `flute_length_mm` upper-radius cap, and `AnalyticCutterEnvelope::revolved_profile()` (splitting `envelope.rs` into `envelope/{mod.rs, profile.rs, tests.rs}`).
- Fix Fusion 360 import (`fusion_import.rs`), add `TaperedBallEndmill` physics presets (`materials.rs`), and add Makera Carvera `T27` (`20°` 0.1 mm tip V-engraving bit) and `T28` (`5°` R0.5 mm tapered ball nose) while splitting `carvera.rs` safely below `2,000` LOC.

### Milestone p49-m2 — CAM Tapered-Ball & Conical Engine Parity ([`002-cam-tapered-ball-and-conical-engine.md`](002-cam-tapered-ball-and-conical-engine.md))
- Derive `SurfaceCutterShape` directly from `AnalyticCutterEnvelope` with exact `SurfaceCutterShape::TaperedBall` drop-cutter triangle/edge contact, Minkowski disk dilation, cusp-height stepover, and gouge-safe chord simplification.
- Add `TaperedBallEndmill` operation compatibility, validation, `deburr3d` tapered wall clearance, `machinability_physics` tapered stiffness/core diameter, and tip-vs-upper `reach_analysis`.

### Milestone p49-m3 — 6-Backend CPU/GPU Stock Simulation Parity ([`003-stock-sim-cpu-gpu-tapered-parity.md`](003-stock-sim-cpu-gpu-tapered-parity.md))
- Pack `SHAPE_TAPERED_BALL = 9` into the existing 64-byte Pod `GpuToolProfile` derived from `AnalyticCutterEnvelope`, and implement exact `TaperedBall` & reconciled `Conical` profile evaluation across all 6 backends (CPU+GPU Heightfield, CPU+GPU Tri-Dexel, CPU+GPU Cylindrical Rotary) and `chip-sim` surface-finish evaluation.
- Lock in CPU-vs-GPU parity and geometric groove-width metrology tests on both `20°` V-engraving and `5°` tapered ball-nose cuts.

### Milestone p49-m4 — Backplot, Post Headers, CLI, & MCP Tapered Parity ([`004-backplot-cli-mcp-tapered-parity.md`](004-backplot-cli-mcp-tapered-parity.md))
- Enrich `chip-post/src/emitter.rs` tool-table comments with taper/included angle & tip diameter, teach `chip-gcode/src/comments.rs` and `chip-project/src/backplot.rs` to parse and resolve `TaperedBallEndmill` and exact `ChamferMill` angles/tips (eliminating hardcoded `90°` & straight-ball fallbacks).
- Add full `tapered-ball` and `ChamferMill` angle/tip support to `chip-cli` (`tools add/edit` + regenerated `docs/cli-reference.{md,html}` & `skills/chipcutter-cli/SKILL.md`) and `chip-mcp` (`tools_manage` & `verify_gcode`).

### Milestone p49-m5 — Canonical 2D/3D GUI Visuals & Tool Inspectors ([`005-gui-canonical-2d-3d-visuals-and-editors.md`](005-gui-canonical-2d-3d-visuals-and-editors.md))
- Drive both `geometry_editor.rs` (2D schematic) and `tool_mesh.rs` (3D viewport mesh) directly from `AnalyticCutterEnvelope::revolved_profile()`, eliminating `.max(1.0)`/`.max(0.1)` clamps, missing `(r_tip, 0)` corners, and mushroom flanges.
- Expose `TaperedBallEndmill` and full angle/tip controls across the Tool Library, Project Tool Inspector, Backplot Inspector, and Operation Inspector, backed by `<= 0.01 mm` geometric parity tests across all 11 cutter types and 10-frame layout-stability checks (`<= 1.0 px`).

### Milestone p49-m6 — 4-Driver BDD Parity, Coverage Refresh, Spec Sync, & Release Gate ([`006-bdd-parity-coverage-and-release-gate.md`](006-bdd-parity-coverage-and-release-gate.md))
- Wire and untag all `17` incoming Phase 49 `@ignore` scenarios across `InProcess`, `CLI`, `GUI`, and `MCP`, add deterministic negative-assertion unit tests for every new/modified `Then` verifier, and keep `17/17` `honesty_guards` at `0` allowlists.
- Refresh live 4-backend LLVM coverage (`docs/bdd-coverage.json`), progression metrics (`docs/progression.html`, `docs/progression-analysis.md`), and specs (`04`–`10`, `12`, `13`), and pass the complete `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` release gate.

---

## Phase Exit Criteria

- [x] `CutterGeometry::TaperedBallEndmill` and `CutterEnvelopeShape::TaperedBall` ship with exact tangent sphere-to-cone math, reconciled `Conical` `flute_length_mm` bounds, `AnalyticCutterEnvelope::revolved_profile()`, and 100% serde compatibility with existing `BallEndmill` projects (`p49-m1`).
- [x] Fusion 360 import (`tapered mill`, `ball end mill` with `TA`, `engraving`, `SIG > 0`, `tip-diameter`) and Makera Carvera `T27` (`20°` V-engraving) & `T28` (`5°` tapered ball nose) pass unit and integration verification (`p49-m1`).
- [x] `chip-cam` derives `SurfaceCutterShape` from `AnalyticCutterEnvelope` with exact `TaperedBall` drop-cutter/push-cutter contact, cusp stepover, `deburr3d` clearance, `machinability_physics`, and tip-vs-upper `reach_analysis` (`p49-m2`).
- [x] All 6 stock simulation backends (CPU+GPU Heightfield, Tri-Dexel, Cylindrical) support `SHAPE_TAPERED_BALL = 9` and reconciled `Conical` profiles with verified CPU-vs-GPU parity and theoretical groove-width metrology (`p49-m3`).
- [x] G-code post headers, standalone backplot (`comments.rs` + `backplot.rs` + `backplot_inspector.rs`), `chip-cli` (`tools add/edit` + docs/skill parity), and `chip-mcp` (`tools_manage` + `verify_gcode`) preserve full `TaperedBallEndmill` and `ChamferMill` angle/tip parameters with zero hardcoded `90°` or straight-ball fallbacks (`p49-m4`).
- [x] Both 2D Tool Library schematics (`geometry_editor.rs`) and 3D viewport cutter meshes (`tool_mesh.rs`) consume `AnalyticCutterEnvelope::revolved_profile()` and pass `<= 0.01 mm` radial/axial geometric parity across all 11 cutter types plus `<= 1.0 px` 10-frame GUI layout stability (`p49-m5`).
- [x] All `17` incoming Phase 49 `@ignore` scenarios are wired and untagged across all 4 drivers (`1,332` Active across `134` `.feature` files; `3,659/3,659` per seed across `in-process 1,033`, `cli 821`, `gui 1,067`, `mcp 738`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `17/17` `honesty_guards` at `0` allowlists, `9/9` `p49_negative_tests` passing), live 4-backend LLVM coverage (`Core 18: 80.31%` L / `59.84%` B; `All 20: 80.71%` L / `59.81%` B; `16/20 >= 80.0%`; `5/5` exact proofs; `0` double-counting) & progression artifacts and specs (`04`–`10`, `12`, `13`) are updated, `0` `.rs` files exceed `2,500` LOC, `0` new external crates are added, and the full `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` release gate passes (`p49-m6`).
