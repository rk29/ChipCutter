# 04 — Tool Library, Cutting Presets, & Machine Definitions

## Overview (`chip-tools`)
ChipCutter separates **Tool Geometry** (physical dimensions of a cutter) from **Cutting Presets** (feeds, speeds, and engagement targets per workpiece material), and pairs global/project tool libraries with **Machine Definitions** (`*.machine.toml`) that bundle machine envelopes, spindle/kinematics limits, and per-machine tool sets.

### Library Scopes, Global Tool Catalog, & Storage (`crates/chip-tools/src/storage.rs`, `crates/chip-machines/src/catalog.rs`)
1. **Unified Global Tool Library (`GlobalToolCatalog`):** `build_global_tool_catalog` aggregates all read-only compiled-in tool catalogs (`default_starter_tool_library()`, `starter_undercut_tools()`, and every built-in `MachineDefinition::tools`) together with the user's global tool library so **any cutter in the shop is selectable on any CNC machine**. Each `MachineDefinition` designates its `preferred_tool_ids` (prioritized in pickers and default tool selection) rather than hard-isolating tools per machine.
2. **Upgrade-Safe User Global Tool Library (`.tools.toml`):** User-authored and cloned cutters persist in OS user configuration space (`dirs::config_dir()/chipcutter/default.tools.toml` on Linux/macOS/Windows, or isolated `--config-dir` / `CHIPCUTTER_CONFIG_DIR`) using `schema_version = 1` deterministic TOML sorted by `(tool_number, id)`. `save_user_global_tool_library` / `save_user_global_tool_library_to` strictly filter out `builtin_global_tool_ids()` so built-in catalog tools remain read-only and application upgrades never collide with user customizations. *(Fusion 360 `.json` and zipped `.tools` archives are accepted by the one-way importer below.)*
3. **Per-Machine Preferred Starter Tool Sets (`.machine.toml`):** Each `MachineDefinition` embeds its preferred `tools: Vec<Tool>` starter set tuned to that machine's spindle, collet/shank sizes, and rigidity (`preferred_tool_ids`), harmonized with canonical `material_id` links.
4. **Project-Embedded Tools:** Whenever an operation in a project uses a tool, a full snapshot of that `Tool` and its active preset is embedded in `.chip.toml` (including secondary `clearing_tool_id` flat endmills used by two-stage V-Carving). Opening a project on another machine always reproduces identical toolpaths even if the global/machine library changed or is absent, with an explicit "Sync from Global Library" action if desired.

---

## Supported Cutter Types (`CutterGeometry` in `crates/chip-tools/src/model.rs`)
All geometric dimensions are stored internally in `f64` millimeters (`*_mm`) while preserving `Tool::native_unit: DisplayUnit` (`Millimeter` or `Inch`) so a `"1/4 in Flat Endmill"` displays cleanly as `0.25 in` rather than `6.35 mm`. Every `CutterGeometry` variant includes `overall_length_mm`, `shank_diameter_mm`, and `flutes`:

| `CutterGeometry` Variant | Exact Geometric Fields | Valid Operations (`CutterGeometry::supports_operation`) |
|---|---|---|
| **`FlatEndmill`** | `diameter_mm`, `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `Facing`, `Contour2D`, `Pocket2D` (incl. 2D Adaptive), `HelicalBore`, `Trace`, `VCarveFlatClearance`, `SlotUndercut`, `Waterline3D`, `Adaptive3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`, `Rotary2Linear`, `Rotary4AxisSim` |
| **`BullNoseEndmill`** | `diameter_mm`, `corner_radius_mm` (`0 < R < D/2`), `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `Facing`, `Contour2D`, `Pocket2D` (incl. 2D Adaptive), `HelicalBore`, `Trace`, `Waterline3D`, `Adaptive3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`, `Rotary2Linear`, `Rotary4AxisSim` |
| **`BallEndmill`** | `diameter_mm` (`R = D/2`), `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `Contour2D`, `Pocket2D`, `Trace`, `Deburr3D`, `Waterline3D`, `Adaptive3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`, `Rotary2Linear`, `Rotary4AxisSim` |
| **`TaperedBallEndmill`** *(Phase 49 — `tapered_ball_endmill`)* | `tip_diameter_mm` (`R = D_tip/2 > 0`), `taper_angle_deg` (`0° < α < 45°` per-side half-angle), `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm` (`>= tip_diameter_mm`), `flutes` | `Contour2D`, `Pocket2D`, `Trace`, `Deburr3D`, `Waterline3D`, `Adaptive3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`, `Rotary2Linear`, `Rotary4AxisSim` |
| **`ChamferMill`** *(Chamfer / Spot / V-Bit / Engraving)* | `diameter_mm`, `tip_diameter_mm` (`0 <= tip < D`), `included_angle_deg` (`5°..=170°`), `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `VCarve` *(requires `5° <= included_angle_deg <= 160°`)*, `Chamfer`, `Trace`, `Drill` (spot drilling), `Deburr3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`, `Rotary2Linear`, `Rotary4AxisSim` |
| **`TwistDrill`** | `diameter_mm`, `point_angle_deg` (e.g. `118°` / `135°`), `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `Drill` (Simple, Peck, Chip-Break) |
| **`FaceMill`** | `cutting_diameter_mm`, `outside_diameter_mm`, `corner_radius_mm`, `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `Facing`, `Contour2D` |
| **`ThreadMill`** | `diameter_mm`, `neck_diameter_mm` (`< D`), `neck_length_mm`, `pitch_mm`, `teeth_count`, `thread_angle_deg` (`29°..=90°`, default `60°`), `flute_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `ThreadMill` (Internal & External) |
| **`LollipopEndmill`** | `diameter_mm`, `neck_diameter_mm` (`< D`), `neck_length_mm`, `flute_length_mm` (`R + √(R² − r_neck²)`), `overall_length_mm`, `shank_diameter_mm`, `flutes` | `Deburr3D` (incl. underside back-chamfer), `Undercut3D` *(only)* |
| **`SlotMill`** *(Slot / Keyway / T-Slot)* | `diameter_mm`, `cutting_thickness_mm`, `corner_radius_mm`, `neck_diameter_mm` (`< D`), `neck_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `SlotUndercut` |
| **`DovetailCutter`** | `diameter_mm`, `side_angle_deg` (`15° < α < 85°`), `cutting_height_mm`, `corner_radius_mm`, `neck_diameter_mm` (`<= D_top`), `neck_length_mm`, `overall_length_mm`, `shank_diameter_mm`, `flutes` | `Dovetail` |

All **11** cutter geometries share a single canonical **`AnalyticCutterEnvelope`** and **`ToolAssemblyEnvelope`** geometric source of truth in `chip-tools` (`crates/chip-tools/src/envelope/{mod.rs, holder.rs, profile.rs, tests.rs}`) supporting monotonic top-down profiles, exact tangent sphere-to-cone **`CutterEnvelopeShape::TaperedBall`** (`z_tan = R(1 - sin α)`, `r_tan = R cos α`, `r_top = min(R_shank, r_tan + (Lf - z_tan) tan α)`), **`flute_length_mm`-reconciled `CutterEnvelopeShape::Conical`** (`upper_radius_mm = r_nominal.min(r_tip + flute_length_mm * tan(α))`), non-monotonic relieved-neck undercut heads (`axial_z_interval_at_radius`, Minkowski radial/axial stock dilation, `dovetail_top_diameter_mm` / `lollipop_sphere_height_mm`), canonical **`HolderProfile`** (collet nut, `1.25×` upper cone transition, and semi-infinite upper holder body), and **`ToolAssemblyEnvelope::revolved_assembly_profile()`** emitting canonical `(r_mm, z_mm, ProfileZone::{Cutting, Neck, Shank, Holder})` stations consumed directly by CAM clearance checks, all 6 CPU/GPU stock simulation kernels, 2D Tool Library schematics, and 3D viewport cutter meshes (`<= 0.01 mm` parity; introduced in Phase 49 and extended with canonical holder assembly geometry in Phase 50). Canonical cutter creation and type switching route through **`CutterKind::from_slug`**, **`CutterGeometry::default_for_kind`** / **`default_for_kind_preserving`**, **`default_stickout_length_mm`**, and shared angle/RPM range constants in `chip-tools/src/model.rs` across GUI, CLI, MCP, and backplot (`p50-m4`). Starter shop presets for the relieved-neck undercut trio (`T13` 6 mm Lollipop, `T14` 12×4 mm T-Slot Mill, `T15` 12 mm 60° Dovetail) are exposed via `starter_undercut_tools()` without shifting `T1`–`T10` starter indices.

### `Tool` Identity & Machine Metadata
- `id: ToolId` (`String`), `name: String`
- `vendor: Option<String>`, `product_id: Option<String>`
- `native_unit: DisplayUnit` (`Millimeter` | `Inch`)
- `tool_number: u32` (`T1`, `T2`, …)
- `length_offset_number: u32` (defaults to `tool_number`, emitted as `H1`, `H2` in LinuxCNC `G43`)
- `diameter_offset_number: u32` (defaults to `tool_number`, `D1`, `D2`)
- `spindle_direction: SpindleDirection` (`Cw` / `M3` default | `Ccw` / `M4`)
- `default_coolant: CoolantMode` (`Disabled` | `Flood` | `Mist` | `AirBlast`)
- `stickout_length_mm: f64` — Distance from collet/holder nose to tool tip (`mm`, must be `>= flute_length_mm`), checked during simulation for holder/collet clearance against stock and fixtures.

---

## Per-Material Cutting Presets (`CuttingPreset` in `crates/chip-tools/src/feeds_speeds.rs`)
Each tool carries zero or more named `CuttingPreset` entries (`id`, `name`, `material`, optional canonical `material_id: Option<String>`, plus coupled cutting fields):

- **Canonical `material_id` Linkage (`M124` / `M126`):** Built-in presets and canonically authored/imported presets persist `material_id: Option<String>` matching a `WorkpieceMaterialProfile::id` (e.g., `"aluminum-6061-t6"`, `"epoxy-tooling-board"`, `"machinable-wax"`) alongside the human-readable `material` label (`WorkpieceMaterialProfile::name`). Legacy `.chip.toml`/`.tools.toml` presets without `material_id` and unambiguous Fusion 360 imported presets are classified deterministically via `infer_material_id_for_preset`, preserving 100% backward compatibility.

| Field | Canonical Unit | Coupled Formula / Default (`CuttingPreset::from_surface_speed`) |
|---|---|---|
| `spindle_rpm` | `RPM` | `RPM = (surface_speed_m_min * 1000) / (π * D_mm)` |
| `surface_speed_m_min` | `m/min` (displayed as `m/min` or `SFM`) | Coupled bidirectionally with `spindle_rpm` |
| `cutting_feed_mm_min` | `mm/min` (displayed as `mm/min` or `IPM`) | `Vf = spindle_rpm * flutes * chipload_mm_tooth` |
| `chipload_mm_tooth` | `mm/tooth` | Coupled bidirectionally with `cutting_feed_mm_min` |
| `lead_feed_mm_min` | `mm/min` | Defaults to `0.8 * cutting_feed_mm_min` |
| `ramp_feed_mm_min` | `mm/min` | Defaults to `0.5 * cutting_feed_mm_min` |
| `plunge_feed_mm_min` | `mm/min` | Defaults to `(cutting_feed_mm_min / 3.0).max(10.0)` |
| `default_stepdown_mm` (`ap`) | `mm` | Axial depth of cut preset |
| `default_stepover_mm` (`ae`) | `mm` | Radial width of cut preset (contour-parallel / zig-zag) |
| `optimal_load_mm` (`Option<f64>`) | `mm` | Recommended constant radial engagement for Adaptive strategies (defaults to `0.20 * diameter` when unset) |
| `coolant_override` (`Option<CoolantMode>`) | `CoolantMode` | Overrides `Tool::default_coolant` per material |

### Operation-Level Overrides
When a user picks a Tool + Preset inside an Operation, the operation copies those values as defaults. Any individual field in the Operation Inspector can be overridden locally (visually badged with an "overridden from preset" reset icon).

---

## Built-In SFM, Chipload, & Radial Chip Thinning Calculator
Inside both the Tool Library Editor and the Operation Inspector:
- Editing **`surface_speed_m_min`** updates **`spindle_rpm`** (and vice versa), either preserving `chipload_mm_tooth` (`lock_chipload = true`, scaling linear feeds proportionally) or preserving `cutting_feed_mm_min` (`lock_chipload = false`, recalculating `chipload_mm_tooth`).
- Editing **`chipload_mm_tooth`** updates **`cutting_feed_mm_min`** (and scales secondary feeds), and vice versa.
- **Radial Chip Thinning (`h_ex`):** When radial engagement `ae < 0.5 * diameter`, effective chip thickness thins by $h_{\text{ex}} = f_z \cdot \frac{2\sqrt{a_e(D - a_e)}}{D}$. `compute_radial_chip_thinning` (capped at `2.5×` for calculator hints) and `compute_adaptive_thinning_feed` (capped by each operation's `max_thinning_feed_multiplier`, clamped to `[1.0, 5.0]`) compute exact compensated feedrates.

---

## Fusion 360 Tool Library Import (`crates/chip-tools/src/fusion_import.rs`)
`chip-tools` includes a one-way importer (and CLI command `chipcutter tools import-fusion <file.json|.tools>`) supporting Fusion 360 `.json` and zipped `.tools` exports (capped at `32 MiB` / `256` archive entries with symlink rejection):
- Maps all **11** supported cutter families by normalized `"type"` (refined Phase 49 — `p49-m1`):
  - `"flat end mill"` -> `FlatEndmill`
  - `"bull nose end mill"` -> `BullNoseEndmill`
  - `"ball end mill"` (without taper) -> `BallEndmill`; `"ball end mill"` with positive taper angle (`TA > 0`) or `"tapered mill"` with full-ball corner radius (`RE >= 0.45 * DC`) -> `TaperedBallEndmill`
  - `"tapered mill"` (flat/conical tip, `RE < 0.45 * DC`) | `"chamfer mill"` | `"spot drill"` | `"engraving"` -> `ChamferMill` (reading `tip-diameter` / `TPD` / `DC` tip vs. `SFDM` upper diameter for engraving cutters, computing included angle from `2 * TA` or `SIG > 0` without letting `SIG = 0` overwrite `TA`)
  - `"drill"` -> `TwistDrill`
  - `"face mill"` -> `FaceMill`
  - `"thread mill"` -> `ThreadMill`
  - `"lollipop mill"` -> `LollipopEndmill`
  - `"slot mill" | "t-slot mill"` -> `SlotMill`
  - `"dovetail mill"` -> `DovetailCutter`
- Preserves original tool `"unit"` (`"inches"` vs `"millimeters"`), flute counts, vendor/product metadata, shaft/flute/relieved-neck geometry (`neck_diameter_mm`, `neck_length_mm`, `cutting_thickness_mm`, `cutting_height_mm`, `side_angle_deg`, `pitch_mm`, `teeth_count`), tool/offset numbers, and all `"start-values"` material cutting presets (including `"optimal-load"` / `"v_ae"` when present).
- Unsupported exotic tool types (e.g., arbitrary custom form mills or turning inserts) are skipped with non-fatal warnings in `FusionImportReport::warnings`.

---

## Machine Definitions (`*.machine.toml`, `crates/chip-tools/src/machine.rs`)
ChipCutter models complete CNC machines as self-contained `.machine.toml` (`schema_version = 1`) documents bundling physical limits, default post-processing, optional rotary hardware, and a dedicated per-machine tool library:

- **Core Schema (`MachineDefinition`):**
  - Identity & metadata: `schema_version`, `id` (slug `[a-z0-9._-]`), `name`, `manufacturer`, `description`, `is_builtin` (runtime-only, read-only guard).
  - **`travel_mm: MachineTravelEnvelope`:** `{ x_mm, y_mm, z_mm }` physical XYZ axis envelope.
  - **`spindle: MachineSpindleSpec`:** `{ min_rpm, max_rpm, power_watts: Option<f64>, peak_torque_rpm: Option<f64>, drive_efficiency: Option<f64>, collet_type: String, supported_shank_diameters_mm: Vec<f64> }` (with `available_power_watts_at_rpm` torque-curve derating below `peak_torque_rpm`).
  - **`kinematics: MachineKinematicsSpec`:** `{ max_rapid_xy_mm_min, max_rapid_z_mm_min, max_cut_feed_xy_mm_min, max_cut_feed_z_mm_min, accel_mm_s2, junction_deviation_mm, tool_change_time_sec, max_rotary_rate_deg_min }` (feeds into cycle-time estimation and feed/spindle limit checks).
  - Tool changing & post defaults: `tool_change: MachineToolChangeKind::{Manual, QuickChange, AutomaticAtc}`, `has_toolsetter: bool`, `default_post_profile: String`.
  - **`rotary: Option<MachineRotaryDefaults>`:** Optional 4th-axis module limits and default chuck dimensions (`axis`, `max_stock_diameter_mm`, `max_stock_length_mm`, `chuck_diameter_mm`, `chuck_length_mm`, `default_post_profile_4axis`).
  - **Per-Machine Tool Library & Shared Limit Validation:** `tools: Vec<Tool>` (convertible to a `ToolLibrary` via `to_tool_library()`). Shared `MachineDefinition` travel, spindle RPM, and feed-rate limit checks (`crates/chip-machines/src/machine.rs`, consolidated in Phase 50 `p50-m5`) serve both project validation (`chip-project/src/validation.rs`) and standalone G-code backplot (`chip-project/src/backplot.rs`) from a single source of truth.
- **7 Read-Only Built-In Machines & User Clones:**
  - Built-in compiled presets: **`generic`** (`DEFAULT_MACHINE_ID`), **`milo-1.5`**, **`milo-2.0`**, **`voron-cascade`**, **`carvera`**, **`carvera-air`**, and **`carvera-z1`**. Built-in IDs are read-only and cannot be shadowed by user files so upgrades stay clean. Carvera profiles include dedicated **Aluminum 6063-T5 Extrusion** presets (including conservative long-reach `3.175 x 25 mm` 1FL O-flute parameters with air-blast/mist coolant) and ship **28 starter tools** (`T1`–`T28`, including `T27` `20°` 0.1 mm-tip V-engraving bit and `T28` `5°` R0.5 mm tapered ball-nose endmill added in Phase 49).
  - Users clone any built-in or custom machine into editable `.machine.toml` files stored in `~/.config/chipcutter/machines/` (OS user config directory), where custom travel, spindle, kinematics, post defaults, and dedicated tool sets are persisted.
- **Project Binding & Interactive Machine-Switch Tool Swapping:**
  - `ProjectDocument::machine_id` links a project to a target machine (defaulting to `"generic"` when omitted) and syncs Setup post profiles and rotary chuck defaults via `apply_machine_defaults`.
  - Switching a project to a different machine in the GUI offers **interactive tool swapping**, matching or remapping each operation's embedded tool against the new machine's dedicated tool library (and checking shank/spindle compatibility) while keeping operations cleanly re-evaluated.

---

## Workpiece Material Physics Library, Honest Preset Matching, & Physics-Derived Presets *(Phase 26 — M93–M94; extended Phase 33 — M124–M127)*
- **Expanded Global Workpiece Material Catalog (`crates/chip-tools/src/materials.rs`):**
  - `WorkpieceMaterialProfile` models physical cutting-mechanics constants per stock alloy/polymer/wood/composite: `specific_cutting_energy_w_s_mm3` ($u_s$), `specific_cutting_force_n_mm2` ($K_c$), `radial_force_ratio` ($k_r$), `min_chip_thickness_mm` ($h_{\min}$), recommended carbide surface-speed & chipload envelopes, `gummy_chip_weld_risk`, and `preferred_coolant`.
  - Ships with **13 curated built-in materials** globally available across all machines (`aluminum-6061-t6`, `aluminum-6063-t5`, `aluminum-7075-t6`, `brass-c360`, `acetal-delrin`, `acrylic-pmma`, `hdpe-plastic`, `machinable-wax`, `hardwood-plywood`, `mdf`, `g10-carbon-fiber`, `epoxy-tooling-board`, `mild-steel-1018`) via `builtin_workpiece_materials()` and `builtin_workpiece_material_by_id(id)`, plus custom project-level overrides via `ProjectMaterialSelection::{builtin, custom}`.
- **Honest Preset Match Quality (`PresetMatchQuality`):**
  - `evaluate_preset_match(preset, material)` and `match_best_preset_with_quality(tool, material)` classify every preset explicitly as **`Exact`** (canonical `material_id` or unambiguous exact token match), **`FamilyFallback`** (same material family, e.g., `aluminum-6061-t6` preset on an `aluminum-7075-t6` project), or **`Mismatch`** (score `0` / unrelated material family), eliminating silent score-0 mismatches.
- **Deterministic Physics-Derived Presets & Virtual Auto Mode (`M125`):**
  - `derive_preset_for_material(tool, material, machine_max_rpm)` synthesizes a safe, coupled `CuttingPreset` (with canonical `material_id`, spindle-ceiling-clamped RPM, anti-rubbing chipload `>= 1.35 * h_min`, L/D stickout-derated `ap`/`ae`, and material-preferred coolant) for any of the 13 built-in materials or Custom material across all **11** `CutterGeometry` variants (including `TaperedBallEndmill`).
  - Operations support virtual **`Auto (Derived from Project Material)`** mode via `AUTO_MATERIAL_PRESET_ID` (`"__auto_material__"` / `is_auto_material_preset_id`), dynamically tracking changes to `project.workpiece_material` and the active machine's spindle ceiling while honoring explicit `feed_overrides`.
  - `ProjectDocument::preset_match_summary()` reports exact/auto, family-fallback, mismatched, and needing-update operation counts; `apply_matching_presets_for_material()` upgrades unmatched operations to matching presets or `AUTO_MATERIAL_PRESET_ID` without overwriting manual overrides; and `materialize_derived_preset_for_op(...)` saves a concrete, editable preset with canonical `material_id` onto the project-embedded tool.
- **Engagement Physics & Flute-Aware Stepped Cantilever Deflection (`crates/chip-tools/src/machinability.rs`):**
  - `compute_engagement_physics` evaluates `f64` **MRR** (`cm³/min`), torque-curve-derated **Spindle Load** (`W` & `%`), revolution-averaged and peak instantaneous per-tooth **Tangential/Radial Forces** (`N`), effective chip thickness $h_{\max}$ with radial chip thinning, concave internal-bore inner-arc wall feed amplification ($R_{\text{hole}} / r_{\text{orbit}}$), and stepped cantilever **Tip Deflection** (`µm` & `% D`) + extreme-fiber **Bending Safety Factor** using flute-count-aware core diameters (`1FL ≈ 0.54·D`, `2FL ≈ 0.62·D`, `3FL ≈ 0.72·D`, `4+FL ≈ 0.78·D`) and relieved-neck core diameters (`ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`) with interrupted-cut fatigue knockdown.

---

## Cutter, Taper, & Holder Profile Caliper (`crates/chip-tools/src/caliper.rs`, `p54-m1`)
- **Canonical Axial Profile Query (`ProjectQuery::InspectToolProfile` -> `ToolProfileReport`):**
  - Driven directly by `AnalyticCutterEnvelope` and `ToolAssemblyEnvelope`, returning canonical derived cutting/tip/upper diameters, corner radius, taper half-angle / included angle, flute/neck/shank/overall/stickout dimensions, effective non-rubbing reach, holder starting height, holder step table (`HolderStepEntry`), and evaluated `AxialProfileProbe` entries (`dz_mm`, `radius_mm`, `diameter_mm`, `CutterProfileZone::{Tip, Flute, Taper, Neck, Shank, Holder}`) at arbitrary axial heights `dZ >= 0.0 mm` above the cutter tip.
  - Rejects unknown tools with `QueryError::ToolNotFound` (`unknown-tool-id`) and negative or non-finite axial heights with `QueryError::NegativeAxialHeight` (`negative-axial-height`), consumed uniformly by the desktop Tool Library axial `dZ` crosshair caliper, CLI `tools inspect --probe-dz`, and MCP `tools_inspect`.

---

## Command-Backed Project Properties, Tool Library, Presets, & Machine Swap (`crates/chip-project/src/commands/project_tools.rs`, `p57-m1`–`p57-m5`)
- **Deterministic ID-Sorted Project Tools & V-Carve Clearing-Tool Protection:**
  - `AddProjectTool`, `UpdateProjectTool`, `DuplicateProjectTool`, `RemoveProjectTool`, `PruneUnusedProjectTools`, `SyncProjectTools`, `UpsertProjectToolPreset`, and `RemoveProjectToolPreset` keep `doc.tools` deterministically sorted by `ToolId`, reject duplicate/empty IDs and non-finite or non-positive cutter geometry before mutating or recording Undo, and consult `tool_usage_map()` across **both** primary `op.tool_id` and V-Carve `clearing_tool_id`.
  - Active V-Carve clearing tools are protected from non-force deletion (`CommandError::ToolInUse`) and spared by `PruneUnusedProjectTools`; `RemoveProjectTool { force: true }` detaches primary and clearing references and invalidates all referencing operations plus downstream Rest Machining and transitive carryover dependents.
- **Unified Sync, Preset Matching, & Atomic Machine Swap:**
  - `SyncProjectTools` supports explicit `overwrite_existing` and `prune_unused` consistently across single-tool sync, machine sync, and Fusion 360 import, dirtying both primary and V-Carve clearing operations plus Rest and carryover dependents whenever an existing tool changes.
  - `ApplyMatchingMaterialPresets` and `UpdateProjectProperties` (with `apply_matching_presets = true`) upgrade primary and V-Carve clearing presets without overwriting explicit feed overrides, also invalidate operations bound to `AUTO_MATERIAL_PRESET_ID` when `workpiece_material` changes, preserve 4-axis rotary post profiles and synchronize rotary chuck defaults when `sync_setups = true`, and re-evaluate parametric sketch expressions on `display_units` changes.
  - `SwapProjectMachine` pre-validates the target machine and every replacement choice before mutating or pushing Undo, atomically remaps primary and V-Carve clearing cutters, optionally prunes unused cutters (sparing active clearing cutters), and propagates Rest Machining and transitive carryover invalidation under a single Undo snapshot.
- **Compile-Time Encapsulation Lock:** `apply_matching_presets_for_material`, `sync_tool_from_global`, `remove_tool_if_unused`, `prune_unused_tools`, `apply_machine_tool_swap`, and `ProjectDocument::tool_mut` are locked `pub(crate)` inside `chip-project` (while `chip_tools::ToolLibrary::tool_mut` remains `pub` for global user tool libraries).

---

## Portable `.tools.toml` Libraries & First-Class `[T]` Tool Library Tabs *(Phase 64 Addendum — `p64-m7`)*
- **Typed Standalone Tool Library File I/O (`crates/chip-tools/src/{commands.rs, profile_ref.rs}`):**
  - Adds `TOOLS_FILE_SUFFIX` (`".tools.toml"`), `validate_relative_tools_file_path` (strict relative `.tools.toml` path validation rejecting absolute paths, backslashes, control characters, wrong extensions, and `..` traversal), and `validate_explicit_tools_file_arg` (explicit on-disk `.tools.toml` path validation).
  - Extends `ToolLibraryCommand` with **`SaveToolLibraryToFile { library, target_path }`** and **`LoadToolLibraryFromFile { source_path }`** (emitting `ToolLibraryOutcome::{ToolLibrarySavedToFile, ToolLibraryLoadedFromFile}`), preserving `0 / 0 / 0 / 0` command encapsulation across GUI, CLI, and MCP.
- **Optional Portable Project Link (`ProjectDocument::tools_file`) & `.chipz` Archiving (`crates/chip-project/src/{document.rs, commands/project_tools.rs, profile_resolution.rs, bundle.rs}`):**
  - Adds optional backward-compatible `ProjectDocument::tools_file: Option<String>` (`skip_serializing_if = "Option::is_none"`) manipulated via `ProjectCommand::SetProjectToolsFile { tools_file, undo_label }` without disturbing self-contained embedded `ProjectDocument::tools` snapshots.
  - `resolve_project_tools(&proj, project_dir)` merges embedded project tools with tools loaded from the linked portable `.tools.toml` file; `normalize_project_paths_for_save` re-relativizes `tools_file` across Save-As directories; and `.chipz` bundle export archives linked tool libraries under `tools/<name>.tools.toml` with zip-slip `BundleError::UnsafeEntryPath` guards on unpack.
- **First-Class `[T]` Tool Library Document Tabs (`crates/chip-gui/src/app/tool_library_tab.rs`, `panels/tool_library/`):**
  - Migrates the Tool Library Manager out of `ModalShell` into a 5th `WorkspaceTab` document kind (`TabContent::ToolLibrary(Box<ToolLibraryTab>)`, `[T]` badge) with copy-on-write auto-forking when editing strictly read-only built-in starter cutters, first-time `Save -> Save As` (defaulting to the active project directory and displaying `"Unsaved"` until saved), per-tab `Ctrl+Z` / `Ctrl+Y` Undo/Redo, unified dirty close prompts, in-tab Fusion 360 `.json`/`.tools` import, `File -> Open` / drag-and-drop / `Open Recent` `.tools.toml` support, and `Edit -> Tool Library` preset submenu.
