[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 50 — Single-Source-of-Truth Consolidation & Regression Guards (Shipped — v0.50.0, p50-m1–p50-m6)

Eliminates all audited cross-crate single-source-of-truth (SSOT) divergences across ChipCutter's 21-crate workspace and locks every consolidated domain behind deterministic unit tests and 4-driver behavioral regression scenarios with **zero new external Rust crates**. Builds directly on `v0.49.0` (`fb59f2c0`) by uniting five scheduled architectural themes moved from `BACKLOG.md`:

1. **Unified Tool Holder & Full-Assembly Geometry (`p50-m1`):** Extend `chip-tools::ToolAssemblyEnvelope` with a canonical `HolderProfile` and full-assembly meridional stations (`ProfileZone::Holder`) consumed identically by `chip-cam`, all 6 `chip-stock` CPU/GPU sweep kernels (fixing the dropped `1.25×` upper holder cone/body and the oriented Tri-Dexel `stickout + 40 mm` height cap), `chip-gui` 3D viewport cutter meshes (eliminating the phantom `6 mm` collet chamfer above `stickout_z`), and `chip-gui` 2D Tool Library schematics (adding canonical holder/stickout silhouettes and stickout callouts on top of the revolved cutter profiles introduced in Phase 49).
2. **Canonical G-Code Structured Header Schema & Cutter Classification (`p50-m2`):** Move ChipCutter's structured G-code header schema, field keys, and formatter/parser helpers into `chip-cl` (shared by `chip-post` and `chip-gcode`) carrying an explicit all-variant cutter-kind tag—eliminating `HeaderCutterKind`'s missing specialty types (`ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`), Lollipop-as-FlatEndmill misclassification, inch-header double-scaling hazards, and duplicate `"WCS Zero:"` datum-pin lines.
3. **Canonical Multi-Part Placement, Mirrored Part AABBs, & Rotary Heights Readouts (`p50-m3`):** Delete `chip-gui`'s duplicated `effective_placements_for_setup`, `seed_placements_in_place`, `part_local_aabb`, and `transform_aabb` helpers in favor of generalized `ProjectDocument::effective_setup_part_placements` (fixing inverted new-part inclusion semantics and legacy multi-body filtering) and `SetupPartPlacement::posed_aabb_for_doc` (fixing mirrored-part 3D gizmo pivots, Lay-Flat/Align-Edge pickers, and auto-grid row widths). Move rotary equivalent-radius calculation to `ResolvedRotaryConfig::resolve_radial_bounds` in `chip-cam` so the GUI Heights tab reports circumscribed corner radius (`half * √2`) on square rotary stock instead of `half`.
4. **Canonical Cutter Defaults & Shared CLI/MCP Domain Parsers (`p50-m4`):** Centralize `CutterKind::from_slug`, `CutterGeometry::default_for_kind`, and canonical editor angle/RPM range constants in `chip-tools` (fixing `chip-mcp` silently turning 4 specialty types into `FlatEndmill`, `chip-cli` lollipop flute clipping, `chip-gui` invalid micro bull-nose radii for `d < 0.4 mm`, and inconsistent face-mill/drill defaults). Move `OperationKind::parse_slug`, `StrategyParams::set_stepover`, `BoxAnchor27::parse`, `HeightSpec::parse`, `WorkOffsetSlot::parse`, and `DisplayUnit::parse` onto the domain types so `chip-cli` and `chip-mcp` share identical parsing and validation (fixing `chip-mcp` silently dropping `stepover` on 7 strategies, writing the wrong adaptive field, and silently swallowing invalid box anchors).
5. **Unified Sample Catalog, Machine Limits, Workholding Validation, & Shared UI/CLI Constants (`p50-m5`):** Collapse `chip-gui::SampleProjectId` into `chip-demos::SampleId` (eliminating gallery-vs-catalog slug drift and hardcoded CLI tutorial lists); consolidate triplicated machine-limits validation (`chip-project/src/validation.rs` ×2 and `backplot.rs`) onto shared `MachineDefinition` limit checks; consolidate duplicate workholding fixture validation, clamp footprints, and `SetupBlock123` duplicate-offset logic into `chip-cam::workholding`; and eliminate minor CLI/GUI vector-unit, surface-speed conversion, secondary feed-ratio, and `DragValue` angle/RPM range duplications.

---

## Single-Source-of-Truth Consolidation Map

```text
  p50-m1 (Tool Holder & Assembly)       p50-m2 (G-Code Header Schema)        p50-m3 (Placements & Rotary Bounds)
  ───────────────────────────────       ─────────────────────────────        ───────────────────────────────────
  chip-tools::ToolAssemblyEnvelope      chip-cl::header_schema               chip-project::ProjectDocument
    + HolderProfile                       + HeaderCutterKind (11 variants)     effective_setup_part_placements
    + ProfileZone::Holder                 + canonical line keys & parser     chip-cam::SetupPartPlacement
    + revolved_assembly_profile()         + unit-safe inch/mm scaling          posed_aabb_for_doc (mirror-safe)
          │                               + single deduplicated WCS Zero     chip-cam::ResolvedRotaryConfig
          ▼                                       │                            resolve_radial_bounds()
  • chip-cam (clearance checks)                   ▼                                  │
  • chip-stock (all 6 CPU/GPU kernels)  • chip-post::emitter                         ▼
  • chip-gui (tool_mesh + 2D schematic) • chip-gcode::comments               • chip-gui (part_placements_card,
                                        • chip-project::backplot               viewport_sync, picking, wcs_tab,
                                                                               nesting_patterns_card, heights_tab)

  p50-m4 (Cutter Defaults & Parsers)    p50-m5 (Catalog, Limits, Fixtures)
  ──────────────────────────────────    ──────────────────────────────────
  chip-tools::model                     chip-demos::SampleId (single enum)
    + CutterKind::from_slug             chip-machines::MachineDefinition
    + CutterGeometry::default_for_kind    + shared travel/RPM/feed limit checks
    + canonical angle/RPM constants     chip-cam::workholding
  chip-cam / chip-cl / chip-math          + FixtureBody::validate_params()
    + OperationKind::parse_slug           + FixtureBody::offset_for_duplicate()
    + StrategyParams::set_stepover        + FixturePlateClamp::footprint_2d()
    + BoxAnchor27::parse                        │
    + HeightSpec::parse                         ▼
    + WorkOffsetSlot::parse             • chip-gui (welcome_gallery, sample_thumbs,
    + DisplayUnit::parse                  command_palette, fixtures_tab, presets/tool tabs)
          │                             • chip-cli (generate_sample, import_2d, sketch, import_calc)
          ▼                             • chip-project (validation, backplot, mutations, wizards)
  • chip-cli & chip-mcp (100% parity)
  • chip-gui & chip-project::backplot
```

---

## Verified LOC Headroom Guardrails (`HEAD = fb59f2c0` / `v0.49.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC when splitting):

| File | Verified LOC (`fb59f2c0`) | Headroom to `2,500` | Phase 50 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-mcp/src/executor/setups_workholding.rs` | `2,451` | `49` | **Shrinks in `p50-m4`** by replacing inline anchor/fixture parsers with domain `.parse()` calls; split out fixture parser helpers if net LOC would ever approach `2,400` |
| `crates/chip-stock/src/gpu/tridexel_sweep.wgsl` | `2,408` | *(WGSL)* | Keep new `holder_radius_at_dz` WGSL helper compact and shared across cardinal & oriented entrypoints in `p50-m1` |
| `crates/chip-cli/src/commands/sketch.rs` | `2,390` | `110` | **Shrinks in `p50-m5`** by delegating vector-unit parsing to shared `chip-sketch`/`chip-math` parser |
| `crates/chip-stock/src/gpu/tridexel.rs` | `2,260` | `240` | Minimal host-side holder-radius packing updates in `p50-m1`; place new upper-holder parity tests in a dedicated `crates/chip-stock/tests/` integration file |
| `crates/chip-project/src/validation.rs` | `2,207` | `293` | **Shrinks substantially in `p50-m5`** (~300 LOC removed by delegating duplicated machine limits & fixture validation to `chip-machines` / `chip-cam::workholding`) |
| `crates/chip-cam/src/rotary/mod.rs` | `2,028` | `472` | Safe headroom; add concise `ResolvedRotaryConfig::resolve_radial_bounds` (~25 LOC) in `p50-m3` |
| `crates/chip-cam/src/workholding/mesh_gen.rs` | `1,920` | `580` | Safe headroom; unify `nose_overhang` tolerance constant in `p50-m5` |
| `crates/chip-project/src/mutations.rs` | `1,917` | `583` | Safe headroom; delegate duplicate-offset logic to `FixtureBody::offset_for_duplicate` in `p50-m5` |
| `crates/chip-gui/src/panels/setup_inspector/part_placements_card.rs` | `1,876` | `624` | **Shrinks ~150 LOC in `p50-m3`** by deleting duplicated placement & AABB helpers |
| `crates/chip-tools/src/envelope/mod.rs` | `1,873` | `627` | Keep well below `2,000` LOC in `p50-m1` by placing `HolderProfile` & holder station helpers in `envelope/holder.rs` |
| `crates/chip-demos/src/catalog.rs` | `1,795` | `705` | Safe headroom; add gallery metadata & legacy aliases to `SampleSpec` in `p50-m5` |
| `crates/chip-cam/src/setup.rs` | `1,768` | `732` | Safe headroom; ensure `SetupPartPlacement::posed_aabb_for_doc` handles `Borrow<CadDocument>` cleanly in `p50-m3` |
| `crates/chip-project/src/document.rs` | `1,721` | `779` | Safe headroom; generalize `effective_setup_part_placements` & `seed_setup_part_placements` over `BTreeMap<String, impl Borrow<CadDocument>>` in `p50-m3` |
| `crates/chip-stock/src/tridexel/sweep/cardinal.rs` | `1,569` | `931` | Safe headroom; use `ToolAssemblyEnvelope::holder_radius_at_dz` in `p50-m1` |
| `crates/chip-project/src/backplot.rs` | `1,458` | `1,042` | Safe headroom; wire all-variant header hints (`p50-m2`), `default_for_kind` (`p50-m4`), and shared machine limits (`p50-m5` — net shrink) |
| `crates/chip-gui/src/app/viewport_controller/picking.rs` | `1,443` | `1,057` | Safe headroom; call `posed_aabb_for_doc` in `p50-m3` |
| `crates/chip-cli/src/commands/op.rs` | `1,416` | `1,084` | **Shrinks in `p50-m4`** by delegating `OperationKind::parse_slug` & `StrategyParams::set_stepover` |
| `crates/chip-gui/src/panels/welcome_gallery.rs` | `1,406` | `1,094` | **Shrinks in `p50-m5`** by deleting `SampleProjectId` & reading `chip_demos::SAMPLE_CATALOG` |
| `crates/chip-gui/src/panels/setup_inspector/fixtures_tab.rs` | `1,385` | `1,115` | **Shrinks in `p50-m5`** by deleting `offset_duplicated_fixture` |
| `crates/chip-mcp/src/executor/ops_pipeline.rs` | `1,312` | `1,188` | **Shrinks in `p50-m4`** by delegating to `StrategyParams::set_stepover` & `OperationKind::parse_slug` |
| `crates/chip-stock/src/types.rs` | `1,241` | `1,259` | Safe headroom; expose `HolderProfile` & full `max_assembly_radius_mm()` in `p50-m1` |
| `crates/chip-gui/src/panels/tool_library/geometry_editor.rs` | `1,212` | `1,288` | Adds holder/stickout overlay (`p50-m1`) and **shrinks ~180 LOC in `p50-m4`** via `CutterGeometry::default_for_kind` |
| `crates/chip-tools/src/model.rs` | `1,185` | `1,315` | Safe headroom; add `CutterKind::from_slug`, `CutterGeometry::default_for_kind`, & canonical clamp constants in `p50-m4` |
| `crates/chip-post/src/emitter.rs` | `1,149` | `1,351` | Safe headroom; emit canonical `chip-cl` header schema & deduplicated `"WCS Zero:"` in `p50-m2` |
| `crates/chip-gcode/src/comments.rs` | `927` | `1,573` | **Shrinks in `p50-m2`** by consuming canonical `chip-cl` header schema & fixing inch double-scaling |
| `crates/chip-stock/src/gpu/types.rs` | `741` | `1,759` | Safe headroom; extend `GpuToolProfile` (`64 -> 80` bytes, `5 × 16B` Pod) with `holder_body_radius_mm`, `holder_cone_z0`, `holder_cone_z1` in `p50-m1` |
| `crates/chip-gui/src/viewport/tool_mesh.rs` | `508` | `1,992` | **Shrinks in `p50-m1`** by consuming `revolved_assembly_profile()` & removing the phantom `6 mm` chamfer |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.49.0 / fb59f2c0 — Phase 50 planning baseline + 36 incoming @ignore scenarios)
 │
 ├── Wave 1 (3 Disjoint Parallel Worktrees — ZERO overlapping files):
 │    ├── p50-m1 (chip-tools/envelope, chip-stock CPU+GPU, chip-gui tool_mesh + 2D schematic holder)
 │    ├── p50-m2 (chip-cl header_schema, chip-post emitter, chip-gcode comments, chip-project backplot headers)
 │    └── p50-m3 (chip-project document, chip-cam setup + rotary bounds, chip-gui placements/picking/heights)
 │
 ├── Wave 2 (2 Parallel Worktrees after Wave 1 merges — disjoint except minor backplot/model boundary):
 │    ├── p50-m4 (chip-tools model defaults/constants, chip-cam/cl/math domain parsers,
 │    │           chip-cli tools/op/author_util/setup, chip-mcp tools/ops/mod/setups_workholding,
 │    │           chip-gui geometry_editor type-switch, chip-project backplot Spec builder)
 │    └── p50-m5 (chip-demos SampleId, chip-machines limit checks, chip-cam workholding validation/offset/clamp,
 │                chip-project validation/mutations/wizards/backplot limits, chip-gui gallery/thumbs/palette/
 │                fixtures_tab/presets/tool_tab, chip-cli generate_sample/import_2d/sketch/import_calc —
 │                rebases cleanly on p50-m4 for backplot.rs & model.rs clamp constants)
 │
 └── Wave 3 (Convergence — 4-Driver BDD Parity, Coverage Refresh, Step Graph, Spec Sync, & Release Gate):
      └── p50-m6 (wire & untag all 36 incoming @ignore scenarios across all 4 drivers,
                  p50_negative_tests.rs, 17/17 honesty_guards at 0 allowlists,
                  live 4-backend LLVM coverage + progression + docs/bdd-step-graph.html --check,
                  specs sync, full AGENTS.md §4 CHIP_BDD_SEEDS=3 gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files |
| :--- | :---: | :--- | :--- |
| `p50-m1` | 1 | `phase-50-m1` / `../ChipCutter-wt-p50-m1` | `chip-tools/src/envelope/*`, `chip-stock/src/{types,heightfield/sweep,cylindrical/sweep,tridexel/sweep/*,gpu/*}`, `chip-gui/src/{viewport/tool_mesh.rs,panels/tool_library/geometry_editor.rs}` (schematic holder) |
| `p50-m2` | 1 | `phase-50-m2` / `../ChipCutter-wt-p50-m2` | `chip-cl/src/{lib.rs,header_schema.rs}`, `chip-post/src/emitter.rs`, `chip-gcode/src/comments.rs`, `chip-project/src/backplot.rs` (header resolution) |
| `p50-m3` | 1 | `phase-50-m3` / `../ChipCutter-wt-p50-m3` | `chip-project/src/document.rs`, `chip-cam/src/{setup.rs,rotary/mod.rs,rotary/window.rs}`, `chip-gui/src/{panels/setup_inspector/{part_placements_card,wcs_tab,nesting_patterns_card}.rs,app/viewport_controller/{viewport_sync,picking}.rs,panels/operation_inspector/heights_tab.rs}` |
| `p50-m4` | 2 | `phase-50-m4` / `../ChipCutter-wt-p50-m4` | `chip-tools/src/model.rs`, `chip-math/src/units.rs`, `chip-cl/src/types.rs`, `chip-cam/src/{operation,heights,wcs}.rs`, `chip-cli/src/commands/{tools/geometry,op,author_util,setup/stock_wcs,workholding_fixtures}.rs`, `chip-mcp/src/executor/{tools_profiles,ops_pipeline,mod,setups_workholding}.rs`, `chip-gui/src/panels/tool_library/geometry_editor.rs` (defaults/clamps), `chip-project/src/backplot.rs` (`Spec::into_tool`) |
| `p50-m5` | 2 | `phase-50-m5` / `../ChipCutter-wt-p50-m5` | `chip-demos/src/{lib,catalog}.rs`, `chip-machines/src/machine.rs`, `chip-cam/src/workholding/{model,catalog_model,catalog_mesh,mesh_gen,plate_grid}.rs`, `chip-project/src/{validation,mutations,wizards/fixture_plate_grid,backplot}.rs`, `chip-gui/src/{panels/{welcome_gallery,sample_thumbs,command_palette,setup_inspector/fixtures_tab,tool_library/presets_editor,operation_inspector/tool_tab}.rs,app/{mod,perf_regression_tests}.rs,main.rs}`, `chip-cli/src/commands/{generate_sample,import_2d,sketch,tools/import_calc}.rs` |
| `p50-m6` | 3 | `phase-50-m6` / `../ChipCutter-wt-p50-m6` | `behavior/` (untag 5 new `.feature` files), `crates/chip-bdd/`, `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py`, `specs/{04..10,12,13,14}` |

---

## Baseline (`v0.49.0`) vs. Phase 50 Targets

| Metric | Verified `v0.49.0` Baseline (`fb59f2c0`) | Phase 50 Target (`p50-m6`) |
| :--- | :--- | :--- |
| Tool holder profile SSOT | `chip-stock` flattens holder to `holder_nut_radius_mm`, oriented Tri-Dexel caps at `stickout + 40 mm`, 3D mesh adds phantom `6 mm` chamfer, 2D schematic omits holder | **Single `HolderProfile` + `revolved_assembly_profile()`** consumed by CAM, all 6 CPU/GPU kernels, 3D mesh, and 2D schematic (`<= 0.01 mm` parity) |
| G-code header schema & cutter classification | 7-variant `HeaderCutterKind` misses 4 undercut cutters, inch double-scaling risk, duplicate `"WCS Zero:"` line | **Canonical `chip-cl::header_schema`** with all 11 cutter kinds, single unit conversion, and deduplicated `"WCS Zero:"` |
| Multi-part placement & rotary bounds | Duplicate GUI placement/AABB helpers invert new-part inclusion & break mirrored gizmos; Heights tab omits `√2` on square rotary stock | **Zero GUI duplicates**: `ProjectDocument::effective_setup_part_placements`, `SetupPartPlacement::posed_aabb_for_doc`, `ResolvedRotaryConfig::resolve_radial_bounds` |
| Cutter defaults & CLI/MCP parsers | 4 divergent default builders (`chip-mcp` maps 4 cutters to `FlatEndmill`, micro bull-nose invalid); `chip-mcp` drops `stepover` on 7 strategies & swallows bad anchors | **Canonical `CutterGeometry::default_for_kind`** + domain `.parse()` / `StrategyParams::set_stepover` shared identically by GUI, CLI, MCP, and backplot |
| Sample catalog, machine limits, & workholding | `SampleProjectId` slug drift, triplicated machine-limit checks, duplicate fixture validation & `SetupBlock123` copy-offset drift | **Single `chip_demos::SampleId`**, shared `MachineDefinition` limit checks, canonical `FixtureBody` / `FixturePlateClamp` helpers |
| Active BDD scenarios (`behavior/`) | `1,332` Active across `134` `.feature` files (`0` `@ignore`) | **`1,368` Active across `139` `.feature` files** (`+36` incoming regression scenarios wired & untagged across all 4 drivers, `0` `@ignore`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `17 / 17` passing (`0` allowlists) | **`17 / 17` passing (`0` allowlists)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` files `> 2,500` LOC** (net LOC reduction across `validation.rs`, `part_placements_card.rs`, `welcome_gallery.rs`, `geometry_editor.rs`, `setups_workholding.rs`) |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` Regression BDD Scenario Inventory (`36` Expanded Scenarios Across `5` New Files)

All incoming scenarios are authored with `@ignore` at the Phase 50 planning baseline, strictly follow every requirement in `behavior/RULES.md` (defined personas, randomized `$<name>` scenario variables, `Scenario Outline:` matrices, single-target `When`, atomic current-state `Then`, zero vague phrasing, zero internal implementation jargon), and pass **`17 / 17` `honesty_guards`** with **`0` allowlists** from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/simulation/tool_holder_envelope_parity.feature`](../../behavior/simulation/tool_holder_envelope_parity.feature) | CNC Machinist | 3 | `5` | `p50-m1`, wired in `p50-m6` |
| [`behavior/post/gcode_header_roundtrip_parity.feature`](../../behavior/post/gcode_header_roundtrip_parity.feature) | CNC Machinist | 3 | `6` | `p50-m2`, wired in `p50-m6` |
| [`behavior/setups/placement_and_rotary_bounds_parity.feature`](../../behavior/setups/placement_and_rotary_bounds_parity.feature) | CNC Machinist | 3 | `3` | `p50-m3`, wired in `p50-m6` |
| [`behavior/cam/cutter_defaults_and_parser_parity.feature`](../../behavior/cam/cutter_defaults_and_parser_parity.feature) | CNC Machinist | 4 | `18` | `p50-m4`, wired in `p50-m6` |
| [`behavior/project/catalog_limits_and_workholding_parity.feature`](../../behavior/project/catalog_limits_and_workholding_parity.feature) | CNC Machinist | 4 | `4` | `p50-m5`, wired in `p50-m6` |
| **Total** | | **17** | **`36`** | All untagged to `0` `@ignore` in `p50-m6` |

---

## Milestones

### Milestone p50-m1 — Unified Tool Holder & Full-Assembly Geometry ([`001-tool-holder-assembly.md`](001-tool-holder-assembly.md))
- Introduce canonical `HolderProfile` and `ProfileZone::Holder` / `ToolAssemblyEnvelope::revolved_assembly_profile()` in `chip-tools` so CAM clearance checks, all 6 `chip-stock` CPU/GPU sweep kernels (`GpuToolProfile` extended cleanly to `80` bytes), `chip-gui` 3D viewport cutter meshes, and `chip-gui` 2D Tool Library schematics consume one exact physical holder envelope.
- Eliminate the dropped `1.25×` upper holder cone/body in stock simulation, the oriented Tri-Dexel `stickout + 40 mm` height cap, the phantom `6 mm` collet chamfer in `tool_mesh.rs`, and the missing holder/stickout display in `geometry_editor.rs`.

### Milestone p50-m2 — Canonical G-Code Structured Header Schema & Cutter Classification ([`002-gcode-header-schema.md`](002-gcode-header-schema.md))
- Move ChipCutter's structured G-code header schema, field keys, all-11-variant `HeaderCutterKind`, and formatter/parser helpers into `chip-cl::header_schema` shared by `chip-post`, `chip-gcode`, and `chip-project::backplot`.
- Fix missing specialty cutter kinds (`ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`), Lollipop-as-FlatEndmill misclassification, inch-header double-scaling hazards, and duplicate `"WCS Zero:"` datum-pin comment lines.

### Milestone p50-m3 — Canonical Multi-Part Placements, Mirrored AABBs, & Rotary Radial Bounds ([`003-placements-and-rotary-bounds.md`](003-placements-and-rotary-bounds.md))
- Generalize `ProjectDocument::effective_setup_part_placements` and `seed_setup_part_placements` over `BTreeMap<String, impl Borrow<CadDocument>>`, delete all duplicated placement/AABB helpers in `chip-gui/src/panels/setup_inspector/part_placements_card.rs`, and route all 3D gizmo, picker, WCS, and grid consumers through `SetupPartPlacement::posed_aabb_for_doc`.
- Extract `ResolvedRotaryConfig::resolve_radial_bounds(...)` in `chip-cam/src/rotary/mod.rs` and consume it from both `resolve_rotary_window` and `heights_tab.rs` so square rotary stock displays exact circumscribed corner radius (`half * √2`).

### Milestone p50-m4 — Canonical Cutter Defaults & Shared CLI/MCP Domain Parsers ([`004-cutter-defaults-and-parsers.md`](004-cutter-defaults-and-parsers.md))
- Centralize `CutterKind::from_slug`, `CutterGeometry::default_for_kind`, and canonical angle/RPM clamp constants in `chip-tools/src/model.rs`, wiring `chip-cli`, `chip-mcp`, `chip-gui`, and `chip-project::backplot` onto them.
- Move `OperationKind::parse_slug`, `StrategyParams::set_stepover`, `BoxAnchor27::parse`, `HeightSpec::parse`, `WorkOffsetSlot::parse`, and `DisplayUnit::parse` onto domain types so `chip-cli` and `chip-mcp` achieve 100% parsing and error-rejection parity (fixing dropped stepover on 7 strategies, wrong adaptive field, and silent invalid-anchor fallback).

### Milestone p50-m5 — Unified Sample Catalog, Machine Limits, Workholding Validation, & Shared Constants ([`005-samples-limits-workholding.md`](005-samples-limits-workholding.md))
- Collapse `chip-gui::SampleProjectId` into `chip-demos::SampleId` (`SampleSpec` owning gallery metadata and legacy aliases) and drive GUI gallery, thumbnails, command palette, and CLI tutorial lists directly from `chip_demos::SAMPLE_CATALOG`.
- Consolidate triplicated machine-limits checks onto `chip-machines::MachineDefinition`, move fixture validation, clamp footprint/defaults, and `SetupBlock123` duplicate-offset math into `chip-cam::workholding`, and remove minor CLI/GUI unit, feed-ratio, and `DragValue` clamp duplications.

### Milestone p50-m6 — 4-Driver BDD Parity, Coverage & Step-Graph Refresh, Spec Sync, & Release Gate ([`006-bdd-parity-and-gate.md`](006-bdd-parity-and-gate.md))
- Wire and untag all `36` incoming Phase 50 `@ignore` scenarios across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`), add deterministic negative-assertion unit tests (`crates/chip-bdd/src/p50_negative_tests.rs`), and verify `17/17` `honesty_guards` at `0` allowlists.
- Refresh live 4-backend LLVM coverage (`docs/bdd-coverage.json`), `docs/progression.html`, `docs/progression-analysis.md`, and `docs/bdd-step-graph.html` (`--check`), synchronize affected specifications, and pass the complete `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` gate.

---

## Phase Exit Criteria

- [x] `chip-tools::ToolAssemblyEnvelope` publishes canonical `HolderProfile` and `revolved_assembly_profile()` consumed identically by `chip-cam`, all 6 `chip-stock` CPU/GPU sweep kernels (full `1.25×` upper cone/body, no oriented `stickout + 40 mm` cap), `chip-gui` 3D cutter meshes (zero phantom `6 mm` chamfer), and `chip-gui` 2D Tool Library schematics (`<= 0.01 mm` parity, `p50-m1`).
- [x] `chip-cl::header_schema` is the sole structured G-code header definition shared by `chip-post`, `chip-gcode`, and `chip-project::backplot`, preserving all 11 cutter kinds, exact inch stock/safe-Z values without double-scaling, and a single deduplicated `"WCS Zero:"` header (`p50-m2`).
- [x] All duplicated placement/AABB helpers in `chip-gui` are deleted in favor of `ProjectDocument::effective_setup_part_placements` and `SetupPartPlacement::posed_aabb_for_own_body` / `posed_aabb_in_map` (including fixing `cad_apply.rs` `LoadPurpose::AddPartModel` exclusion parity on explicit-placement setups), and `ResolvedRotaryConfig::resolve_radial_bounds` drives both `resolve_rotary_window` and `heights_tab.rs` (`p50-m3`, `p50-m6`).
- [x] `CutterKind::from_slug`, `CutterGeometry::default_for_kind` / `default_for_kind_preserving`, and shared domain parsers (`OperationKind::parse_slug`, `StrategyParams::set_stepover`, `BoxAnchor27::parse`, `HeightSpec::parse`, `WorkOffsetSlot::parse`, `DisplayUnit::parse`) eliminate every audited cutter-default and CLI-vs-MCP parsing divergence (`p50-m4`, `p50-m6`).
- [x] `SampleProjectId` is collapsed into `chip_demos::SampleId`, machine-limits validation is unified on `MachineDefinition`, workholding validation/clamp footprints/duplicate-offset logic live solely in `chip-cam::workholding`, and minor CLI/GUI constant duplications are removed (`p50-m5`).
- [x] All `36` incoming Phase 50 `@ignore` scenarios across `5` new `.feature` files are wired and untagged across all 4 drivers (`1,368` Active [`550` outline rows] across `139` `.feature` files; `3,788/3,788` per seed across `in-process 1,066`, `cli 853`, `gui 1,099`, `mcp 770` = `11,364/11,364` over `CHIP_BDD_SEEDS=3`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`; `424` templates at `585/2,201 = 26.58%` / `3.07×` reuse), backed by `6/6` deterministic negative-assertion test suites in `crates/chip-bdd/src/p50_negative_tests.rs`, `17/17` `honesty_guards` at `0` allowlists, `<= 2,500` LOC ceiling across all `.rs` files, `0` new external Rust crates, live 4-backend LLVM `23.1.5` coverage (`Core 18: 80.68%` L [`+0.37 pp`] / `60.16%` B [`+0.32 pp`]; `All 20: 81.04%` L [`+0.33 pp`] / `60.11%` B [`+0.30 pp`]; `16/20 >= 80.0%`; `5/5` exact proofs; `0` double-counting; `12` history entries), refreshed `docs/progression.html` & `docs/bdd-step-graph.html` (`--check`), synchronized specs (`04`–`10`, `12`, `13`), and a 100% green `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` gate (`p50-m6`).
