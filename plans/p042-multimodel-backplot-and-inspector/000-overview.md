[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 42 — Multi-Model & Multi-Body STEP Placement, Standalone G-Code Backplot, & Setup-Scoped Inspector Cleanup (Completed — p42-m1–p42-m6)

Delivers three cohesive CAM, verification, and desktop ergonomics capabilities across the full ChipCutter stack (`GUI`, `CLI`, `MCP`, and `chip-bdd`): removing setup-scoped orientation/placement controls from the global Model Properties inspector so setup poses live exclusively in the Setup context; enabling true multi-model projects and multi-body STEP assemblies with independent per-part placement on shared Setup stock, interactive 3D gizmos, and unified multi-body volumetric gouge/collision verification; and introducing a standalone G-Code Backplot & 6-Rule Crash Verification engine powered by the new zero-dependency `chip-gcode` crate. Promotes **`18` incoming `@ignore` contextual BDD scenarios** across **four new `.feature` files** (with zero edits to the `79` pre-existing `.feature` files) to `100%` passing three-driver parity (`InProcess`, `CLI`, `GUI`) while keeping `cargo deny check`, Windows CLI stack limits, and all release gates green.

---

## Scheduled Capabilities

1. **Remove Orientation & Placement Panel from Model Properties Group (`p42-m1`):** Placement and orientation are associated with each setup individually, and having those controls available when the model is selected implies that they are global—even though the panel clearly states that it is for the active setup. Remove the orientation & placement panel from the model properties inspector group so setup-scoped placement/orientation controls live only in the Setup context (relocating the conditional legacy project-level rigid pose migration banner into the Setup Inspector WCS tab so legacy projects migrate seamlessly).
2. **Multi-Model Projects & Multi-Body STEP Part Placement (`p42-m2`–`p42-m3`):** Support loading multiple CAD/mesh model files into the same CAM project so all parts in a Setup can be machined from a single shared piece of stock, with independent per-part placement and orientation transforms. When a single STEP file contains multiple solid bodies, treat each body as a separate, independently selectable and transformable part in the CAM project while preserving their initial relative positions from the STEP file (with full GUI/CLI/MCP parity and unified multi-body gouge/collision verification).
3. **Standalone G-Code Backplot & Crash Verification Mode (`p42-m4`–`p42-m5`):** Open any external `.nc`/`.ngc` file and run ChipCutter's Tri-Dexel simulator and 6-rule crash verifier on it via a new pure-Rust `chip-gcode` parser crate, complete with modal state tracking, helical/arc/canned-cycle decoding, tool-change reconciliation, and full GUI/CLI/MCP parity.

---

## Architectural Invariants & Authoring Rules

- **Zero New External Crate Dependencies (`cargo deny check`):** All multi-body STEP assembly parsing (`chip-cad`), multi-part Setup composition (`chip-cam`, `chip-project`), Tri-Dexel union fixes (`chip-stock`), multi-body gouge diagnostics (`chip-sim`), the new `chip-gcode` parser crate, and GUI/CLI/MCP surfaces use pure Rust and existing workspace dependencies only (`0` `unsafe`, `0` `unwrap()`/`expect()` in library crates outside `#[cfg(test)]`), passing `cargo deny check` across default and `flatpak-portal` feature sets.
- **UI-Agnostic Core Crates & Canonical `f64` Millimeters (`AGENTS.md` §2):** `chip-cad`, `chip-cam`, `chip-project`, `chip-stock`, `chip-sim`, and the new `chip-gcode` crate never depend on `egui` or `wgpu`. All STEP assembly transformations (`ITEM_DEFINED_TRANSFORMATION` along `NAUO` trees), per-part Setup placements, G-code modal/arc geometry, and volumetric dexel unions operate in canonical `f64` millimeters.
- **100% Lossless Backward Compatibility (`schema_version = 1 / 2 / 3`):** New TOML fields (`Setup.part_placements`, `SelectionBinding.model_id`, `SolidBody` STEP occurrence metadata, `SimDiagnostic.part_name`) use `#[serde(default, skip_serializing_if = ...)]`. Projects with empty `part_placements` and `model_id: None` execute bit-for-bit identically to pre-Phase 42 behavior (`setup.model_transform` + `setup.target_bodies`), preserving every existing golden snapshot and single-model fast path.
- **Desktop GUI 60 FPS & Layout Hygiene:** Idle frames perform zero `ProjectDocument` clones and zero CAD recompositions; interactive 3D gizmo drags update per-part GPU transforms zero-copy and commit a single atomic `UndoHistory` snapshot + composed-CAD rebuild on release. All updated inspector panels pass 10-frame headless `egui` layout-stability tests (`<= 1.0 px` drift) with zero banned Unicode glyphs (`'✓'`, `'☑'`, `'☐'`, `'▾'`, `'▸'`, `'↳'`).
- **Windows CLI Stack Guard (`768 KiB`):** Every new or expanded `clap` subcommand payload in `chip-cli` is boxed (`Box<...>`) and dispatched via `#[inline(never)]` handlers so `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and `cli_parser_fits_inside_small_windows_stack` remains green.
- **Contextual BDD Hygiene (`behavior/RULES.md` Rules 1–7):**
  - All `18` incoming scenarios across the `4` new `.feature` files start tagged `@ignore` on the Phase 42 planning commit and are untagged in their respective delivery milestones (`p42-m1`, `p42-m3`, `p42-m5`).
  - Zero edits to the `79` pre-existing `.feature` files under Rule 5.
  - All `StepParam` variants obey strict lowercase ASCII `kebab-case`, pass `no_ambiguous_adjacent_contextual_ops`, and pair every new `Then` assertion helper with Rule 4 negative assertion unit tests.
- **File Size & Code Health:** Keep every touched or newly created production `.rs` file well below `2,500` LOC (decomposing cohesive submodules cleanly rather than growing monoliths).

---

## Parallel Execution Topology

Phase 42 decomposes cleanly into two independent delivery tracks that converge at the final spec-sync & release gate (`p42-m6`):

```text
main (Phase 42 planning baseline + 18 @ignore scenarios)
 ├── Track A (Inspector & Multi-Model): p42-m1 ──▶ p42-m2 ──▶ p42-m3 ──┐
 │                                                                      ├──▶ p42-m6 (Spec Sync & Release Gate)
 └── Track B (Standalone Backplot):     p42-m4 ──────────────▶ p42-m5 ──┘
```

- **Immediate Parallelism (`p42-m1` || `p42-m4`):** `p42-m1` touches only `chip-gui` inspector/pick cleanup + `behavior/gui/model_inspector_setup_scope.feature`, while `p42-m4` creates the standalone `crates/chip-gcode` crate and backplot simulation entrypoints in `chip-sim`—completely disjoint crate ownership suitable for parallel git worktrees sharing `CARGO_TARGET_DIR`.
- **Mid-Phase Parallelism (`p42-m2` || `p42-m4` / `p42-m5`):** `p42-m2` owns `chip-cad`, `chip-cam`, `chip-project`, `chip-stock`, and multi-body gouge verification in `chip-sim`, while `p42-m5` wires standalone backplot across `chip-gui`, `chip-cli`, `chip-mcp`, and `chip-bdd`. Only minor merge integration on shared `chip-gui`/`chip-cli`/`chip-mcp`/`chip-bdd` command/dispatch registries is needed when landing Track A (`p42-m3`) and Track B (`p42-m5`) linearly onto `main` prior to `p42-m6`.

---

## Quantitative Baseline & Verified Outcomes

| Metric | Verified Post-Phase 41 Baseline | Verified Phase 42 Outcome (`p42-m6`) |
|---|---|---|
| Workspace crates | `20` | **`21`** (`+1`: `crates/chip-gcode` added in `p42-m4`) |
| CLI subcommands / MCP tools | `25` CLI / `47` core (`53` GUI) MCP | **`26` CLI / `49` core (`58` GUI) MCP** (`+verify-gcode`, `+setup_set_part_pose`, `+verify_gcode`, `+gui_open_gcode_backplot`, `+gui_select_model`, `+gui_focus_setup_part`) |
| Feature files / Active BDD scenarios | `79` files / `222` Active (`0` `@ignore`, `0` `@disabled`) | **`83` files / `240` Active** (`+4` files, `+18` scenarios, **`0` `@ignore`**, `0` `@disabled`) |
| 3-driver parity (`InProcess` / `CLI` / `GUI`) | `636/636` (`222` / `193` / `221`, `0` NYS) | **`687/687`** (`240` / `208` / `239`, **`100%` passing**, **`0` NYS**, verified across `CHIP_BDD_SEEDS=3` `--release`) |
| Parameterized templates / `StepParam` enums | `69` templates / `68` enums (`411` variants, `0` non-`kebab-case`, `0` unused) | **`69` templates / `68` enums (`413` variants, `942 / 1,655` matched invocations, `23.08%` / `3.18×` template-aware reuse, `0` non-`kebab-case`, `0` unused bindings/variants, `0` ambiguous adjacent ops)** |
| Existing `.feature` files modified (Rule 5) | `0` | **`0`** (all `79` pre-existing `.feature` files untouched) |
| Rust↔Python step-stats parity (`--check-step-stats-parity`) | Exact match | **Exact match** (`120 / 520` template-aware, `156 / 885` exact) |

### Incoming `@ignore` BDD Feature Files (`4` New Files, `18` Scenarios Total)

| `.feature` File | Scenarios | Untagged In | Capability Covered |
|---|---:|---|---|
| `behavior/gui/model_inspector_setup_scope.feature` | `2` | `p42-m1` | Setup-scoped pose removal from Model Properties & global controls preservation |
| `behavior/cad/multi_body_step_parts.feature` | `4` | `p42-m3` | Multi-body STEP body extraction, initial relative pose preservation, & independent placement |
| `behavior/setups/multi_model_shared_stock.feature` | `5` | `p42-m3` | Multi-model shared Setup stock, independent per-part poses, part-local rebinding, & multi-body gouge detection |
| `behavior/simulation/standalone_gcode_backplot.feature` | `7` | `p42-m5` | External `.nc`/`.ngc` parsing, Tri-Dexel stock removal, tool changes, & 6-rule crash verification |

---

### Milestone p42-m1 — Model Properties Inspector Cleanup & Setup-Scoped Pose Hygiene ([`001-model-inspector-cleanup.md`](001-model-inspector-cleanup.md))
- **Model Inspector Scope Cleanup (`model_inspector.rs`, `pane_behavior.rs`, `browser/context_menus.rs`, `orientation_panel.rs`):** Remove the `"Quick Orientation & Placement (Active Setup)"` card, `setup_pose_changed` result flag, and `active_setup_idx` coupling from `ModelInspectorCtx`, leaving Model Properties strictly global (`Model Info`, `Fit View`, `Inspect Entities`, `Model Role & Import Units`, and `Scale & Target Dimensions`) plus an optional read-only footer link to open the active Setup Inspector.
- **Legacy Pose Migration Relocation & Pick-Mode Cleanup (`setup_inspector/wcs_tab.rs`, `panels/mod.rs`, `viewport_controller/picking.rs`):** Relocate the conditional legacy rigid pose migration banner (`"Migrate Pose to Active Setup"` / `"Clear Legacy Pose"`) into `setup_inspector/wcs_tab.rs` with atomic Undo, and retire legacy `ViewportPickMode::PickModelLayFlatFace`.
- **Headless Tests & BDD Promotion (`2` scenarios):** Update headless `egui` layout-stability (`<= 1.0 px`) and banned-glyph tests, add Rule 4 negative assertion tests, and untag `behavior/gui/model_inspector_setup_scope.feature` (`2` scenarios).

### Milestone p42-m2 — Multi-Model & Multi-Body STEP Core Kernel, Persistence, & Simulation ([`002-multimodel-core-and-sim.md`](002-multimodel-core-and-sim.md))
- **Multi-Body STEP Assembly & Document Composition (`chip-cad`):** Extract `MANIFOLD_SOLID_BREP` / `PRODUCT` / `NEXT_ASSEMBLY_USAGE_OCCURRENCE` body names and `step_entity_id` occurrence keys, compose `ITEM_DEFINED_TRANSFORMATION` rigid frames along `NAUO` trees (instantiating shared `CLOSED_SHELL`s per occurrence), and add `CadDocument::extract_body` + deterministic `CadDocument::compose` with globally unique `BodyId`s, distinct per-mesh pick sentinels, and bidirectional provenance maps.
- **Setup Multi-Part Placements & Part-Local Selections (`chip-cam`, `chip-project`):** Add backward-compatible `SetupPartPlacement` on `Setup` and `model_id: Option<String>` on `SelectionBinding`, resolve selections in part-local coordinates prior to Setup part transforms, update `Setup::resolve_with_sketches` and all 3D/2.5D strategies to consume the Setup's composed `CadDocument`, migrate `chip-project` (`load_project_part_cads`, `compose_setup_cad_document`, `apply_setup_part_placement`, `cache.rs` hashing, scoped `reload.rs`), and emit carryover inter-part alignment warnings.
- **Tri-Dexel Boolean Union & Multi-Body Gouge Diagnostics (`chip-stock`, `chip-sim`):** Replace even-odd parity in `rasterize_triangles_onto_plane` with signed winding-number / per-body dexel boolean union, and enrich `SimDiagnostic` with optional `part_name` across `Heightmap`, `TriDexel`, and `Cylindrical` verifiers.

### Milestone p42-m3 — Multi-Model & Multi-Body Parity Across GUI, CLI, & MCP ([`003-multimodel-gui-cli-mcp.md`](003-multimodel-gui-cli-mcp.md))
- **Desktop GUI Multi-Part Workspace & 3D Transform Gizmo (`chip-gui`):** Generalize `CadAssetsState` to `part_cads: BTreeMap<String, LoadedModelState>` with `"Add Model to Project..."`, expandable STEP solid body rows in the Project Browser, **Setup Parts & Placement** in `wcs_tab.rs`, per-part GPU viewport buffers with inverse-transform picking, an interactive 3D translate/rotate gizmo (atomic Undo on drag release), and embedded GUI MCP bridge sync.
- **Full CLI & MCP Parity (`chip-cli`, `chip-mcp`):** Migrate all 15+ CLI commands off `load_primary_cad_for_project`, add `project list-models`, per-body `inspect --json`, `setup list-parts`, `setup set-part-pose`, `transform-model --model`, and `reload-step --model` (strictly preserving `768 KiB` Windows stack boxing), and generalize `chip-mcp` (`LoadedCadAssets`, `project_models`, `cad_inspect`, `setup_inspect`, `setup_set_part_pose`).
- **BDD Promotion (`9` scenarios):** Wire `InProcess`, `CLI`, and `GUI` drivers + Rule 4 negative tests and untag `behavior/cad/multi_body_step_parts.feature` (`4` scenarios) and `behavior/setups/multi_model_shared_stock.feature` (`5` scenarios).

### Milestone p42-m4 — Standalone G-Code Parser (`chip-gcode`) & Tri-Dexel 6-Rule Backplot Engine ([`004-gcode-backplot-core-engine.md`](004-gcode-backplot-core-engine.md))
- **Pure-Rust `chip-gcode` Crate:** Introduce workspace crate #21 (`crates/chip-gcode`, zero new external dependencies, UI-agnostic) implementing RS-274 / GRBL / LinuxCNC G-code tokenization, modal state tracking (`G0`/`G1`/`G2`/`G3`, `G17`/`G18`/`G19`, `G20`/`G21`, `G90`/`G91`, `G90.1`/`G91.1`, `G54`–`G59.3`, `M3`/`M4`/`M5`, `T`/`M6`, `S`, `F`), helical/arc interpolation, canned drilling cycles (`G81`/`G82`/`G83`/`G73`/`G80`), security/DoS caps, and conversion to canonical `chip-cl` motion segments with source-line provenance.
- **Tri-Dexel Backplot & 6-Rule Crash Verifier (`chip-sim`):** Connect parsed external G-code programs directly into ChipCutter's volumetric Tri-Dexel stock simulator and 6-rule crash verifier (rapid-into-stock, target gouge against optional reference CAD, holder/shank collision, spindle-off cut, plunge-rate/tool-table checks, and optional fixture collision) with source G-code line mapping on every diagnostic.

### Milestone p42-m5 — Standalone G-Code Backplot Parity Across GUI, CLI, & MCP ([`005-gcode-backplot-gui-cli-mcp.md`](005-gcode-backplot-gui-cli-mcp.md))
- **Desktop GUI, CLI, & MCP Backplot Surfaces (`chip-gui`, `chip-cli`, `chip-mcp`):** Add interactive **Backplot G-Code** desktop workflow (`WorkspaceMode::GCodeBackplot`: load external `.nc`/`.ngc`, configure stock/tool table/optional reference CAD, scrub timeline with line-highlighted click-line-to-scrub `[G-Code Preview]` and clickable 6-rule crash markers), headless `chipcutter verify-gcode` CLI command (JSON + summary + exit codes + boxed args), and standalone/embedded `verify_gcode` / `gui_open_gcode_backplot` MCP tools.
- **BDD Promotion (`7` scenarios):** Wire `InProcess`, `CLI`, and `GUI` bindings + Rule 4 negative tests and untag `behavior/simulation/standalone_gcode_backplot.feature` (`7` scenarios).

### Milestone p42-m6 — Spec Sync, CLI/Skill Docgen, BDD Parity, & Phase 42 Release Gate ([`006-spec-sync-and-release-gate.md`](006-spec-sync-and-release-gate.md))
- **Spec, CLI Reference, & Agent Skill Sync:** Synchronize `specs/` (`01-architecture.md`, `02-cad-selection.md`, `03-setups-wcs.md`, `06-simulation.md`, `07-post-processor.md`, `08-ui-viewport.md`, `09-persistence-cli.md`, `10-roadmap.md`, `12-behavior-testing.md`, `13-mcp-automation.md`), top-level docs (`README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`), regenerate `docs/cli-reference.md`, `docs/cli-reference.html`, and the `chipcutter-cli` Agent Skill, and verify zero broken links across `specs/`, `plans/`, and `BACKLOG.md`.
- **Full `AGENTS.md` §4 Release Gate:** Pass `cargo fmt`, `cargo clippy` (default + `flatpak-portal`), `cargo deny check` (default + `flatpak-portal`), workspace tests (including Windows `768 KiB` stack guard), Python test suite, `--check-step-stats-parity`, and `--release` `CHIP_BDD_SEEDS=3` 3-driver `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` at `240/240` Active scenarios (`0` `@ignore`, `0` NYS).

---

## Phase Exit Criteria

- [x] Model Properties Inspector (`model_inspector.rs`) contains strictly project-global controls (zero setup orientation/placement widgets, zero `PickModelLayFlatFace` remnants), while legacy rigid pose migration lives cleanly in `setup_inspector/wcs_tab.rs` with atomic Undo and `<= 1.0 px` 10-frame layout stability.
- [x] Multi-model projects and multi-body STEP assemblies preserve initial STEP `NAUO`/`ITEM_DEFINED_TRANSFORMATION` positions, support independent per-part Setup placement/include/exclude, bind selections part-locally, pass signed-winding Tri-Dexel union & multi-body gouge diagnostics (`SimDiagnostic.part_name`), and achieve full GUI/CLI/MCP parity (including interactive 3D transform gizmo).
- [x] Standalone G-Code Backplot (`chip-gcode` + `chip-sim`) parses external `.nc`/`.ngc` programs cleanly with zero new external dependencies and runs Tri-Dexel material removal plus all 6 crash-verification rules across GUI, CLI, and MCP.
- [x] All **`240` Active BDD scenarios** across **`83` `.feature` files** (`+18` new scenarios, **`0` `@ignore`**, `0` `@disabled`, `0` `Not Yet Supported`) pass `100%` across `InProcess`, `CLI`, and `GUI` (`687/687`) under `--release` `CHIP_BDD_SEEDS=3` with zero Rule 5 edits to the `79` pre-existing `.feature` files, zero non-`kebab-case` variants, zero unused bindings/variants, and Rule 4 negative assertion tests for every new `Then` helper.
- [x] All specifications, CLI/Skill auto-generated documentation, `specs/10-roadmap.md`, and `000-overview.md` are synchronized, zero touched/new production `.rs` files exceed `2,500` LOC, and the full `AGENTS.md` §4 release gate passes cleanly.
