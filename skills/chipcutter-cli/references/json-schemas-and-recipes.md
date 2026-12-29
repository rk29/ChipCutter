# JSON Output Schemas, Error Recovery, & End-to-End CAM Recipes

Every inspection, analysis, validation, simulation, and authoring command supports `--json`. Always parse stdout JSON directly rather than scraping human-readable tables.

---

## 1. Exit Codes & Config Isolation

| Exit Code | Meaning |
|---|---|
| `0` | Success (validation passed, physics passed, simulation had `0` critical crashes/gouges/fixture collisions, or mutation saved). |
| `1` | Domain failure: validation error, `--strict` / `--strict-physics` critical finding, simulation critical crash/gouge/fixture collision, `--verify-tabs` failure, `reload-step` `NeedsRepick`, or `BuiltInReadOnly` violation. |
| `2` | CLI argument / flag parsing error (`clap`). |

**Automation Config Isolation:**
```bash
export CHIPCUTTER_CONFIG_DIR="$(mktemp -d)"   # Isolates global tools, custom machines, and custom posts
```
Or pass `--config-dir <dir>` explicitly on `project`, `op`, `tools`, `machines`, and `posts` subcommands.

---

## 2. Key `--json` Output Schemas

### `setup inspect --json`
```json
{
  "index": 0,
  "id": "setup_1",
  "name": "Setup 1",
  "wcs_slot": "G54",
  "post_profile": "grbl",
  "target_bodies": [],
  "model_transform": { "rotate_deg": [0.0, 0.0, 0.0], "translate_mm": [0.0, 0.0, 0.0] },
  "wcs_description": "...",
  "wcs_frame": { "origin_world_mm": [0, 0, 0], "x_axis": [1, 0, 0], "y_axis": [0, 1, 0], "z_axis": [0, 0, 1] },
  "stock_kind": "FixedBox",
  "stock_transform": { "rotate_deg": [0, 0, 0], "translate_mm": [0, 0, 0], "is_identity": true, "has_xy_tilt": false },
  "stock_aabb_wcs": { "min": [0, 0, -6], "max": [100, 60, 0], "size": [100, 60, 6] },
  "stock_frame_wcs": { "origin_wcs_mm": [50, 30, -3], "local_size_mm": [100, 60, 6], "is_axis_aligned": true },
  "model_aabb_wcs": { "min": [0, 0, 0], "max": [0, 0, 0], "size": [0, 0, 0] },
  "clearance_z_wcs": 10.0,
  "retract_z_wcs": 5.0,
  "fixture_count": 1,
  "operation_count": 2,
  "emit_probe_datum_macro": false,
  "carryover_from_setup_id": null,
  "rotary_envelope": null,
  "probed_pin_datum": null
}
```

### `validate --physics --strict-physics --json`
```json
{
  "project_name": "Pure2D Bracket",
  "machine_id": "generic",
  "passed": true,
  "error_count": 0,
  "warning_count": 0,
  "diagnostics": [{ "severity": "Warning", "scope": "...", "message": "..." }],
  "physics": {
    "project_name": "Pure2D Bracket",
    "material_name": "Aluminum 6061-T6",
    "machine_name": "Generic 3/4-Axis CNC Mill",
    "severity": "Ok",
    "critical_count": 0,
    "warning_count": 0,
    "info_count": 0,
    "setups": []
  }
}
```

### `advisor check --json` & `advisor fix --json`
- `advisor check --json` emits `ProjectMachinabilityReport` directly (`severity`, `critical_count`, `warning_count`, `info_count`, `setups[].operations[].{op_id, severity, metrics, findings[]}`).
- `advisor fix --json` emits canonical `AdvisorFixReportJson`:
```json
{
  "project_name": "...",
  "output_path": "...",
  "applied_count": 1,
  "skipped_count": 0,
  "before_critical_count": 1,
  "after_critical_count": 0,
  "before_warning_count": 0,
  "after_warning_count": 0,
  "applied_fixes": [{ "setup_id": "setup_1", "op_id": "op_1", "finding_title": "...", "fix_label": "..." }],
  "before_report": { "...": "ProjectMachinabilityReport" },
  "after_report": { "...": "ProjectMachinabilityReport" }
}
```

### `simulate --json` (`ProjectSimReportJson`)
```json
{
  "project_name": "...",
  "passed": true,
  "setups": [
    {
      "setup_id": "setup_1",
      "setup_name": "Setup 1",
      "carried_over_from_setup": null,
      "engine": "Heightmap",
      "stock_kind": "Heightmap",
      "resolution": "Standard",
      "total_time_sec": 42.3,
      "total_time_hms": "00:00:42",
      "initial_stock_volume_mm3": 36000.0,
      "remaining_stock_volume_mm3": 29100.0,
      "removed_volume_mm3": 6900.0,
      "critical_error_count": 0,
      "warning_count": 0,
      "diagnostics": [],
      "error_report": {
        "total_error_volume_mm3": 0.0,
        "excess_volume_mm3": 0.0,
        "gouge_volume_mm3": 0.0,
        "rms_error_mm": 0.0,
        "in_tolerance_surface_pct": 100.0,
        "max_excess_mm": 0.0,
        "max_gouge_mm": 0.0
      },
      "tab_verification": { "total_tabs": 4, "intact_tabs": 4, "failed_tabs": 0, "passed": true },
      "surface_finish_report": {
        "analyzed_vertex_count": 12480,
        "min_vc_m_min": 42.1,
        "median_vc_m_min": 185.0,
        "p95_vc_m_min": 212.4,
        "max_vc_m_min": 220.0,
        "rubbing_area_pct": 1.2,
        "dwell_area_pct": 0.0,
        "speed_spike_area_pct": 0.0,
        "median_estimated_cusp_um": 3.8,
        "p95_estimated_cusp_um": 9.4,
        "estimated_finish_score": 88.5
      }
    }
  ],
  "cumulative_error_report": null
}
```
*(Note: `surface_finish_report` is populated when `--surface-finish` is passed.)*

### `build` Output (`<output_dir>/build_summary.json`)
```json
{
  "project_name": "...",
  "output_dir": "out_pure2d",
  "file_count": 1,
  "files": [
    {
      "setup_id": "setup_1",
      "setup_name": "Setup 1",
      "post_profile_id": "grbl",
      "filename": "bracket_01_T1_6mm_3fl_carbide_flat_end.nc",
      "path": "out_pure2d/bracket_01_T1_6mm_3fl_carbide_flat_end.nc",
      "line_count": 204,
      "byte_count": 4820,
      "max_line_chars": 62,
      "tool_numbers": [1],
      "operation_names": ["Center Pocket", "Outer Profile"],
      "est_time_sec": 42.3,
      "warnings": []
    }
  ],
  "simulation": [ "...SetupSimReportJson..." ]
}
```

---

## 3. Common Error Recovery Playbooks

1. **`NeedsRepick` after `reload-step`:**
   - Parse `operation_outcomes` from `chipcutter reload-step <proj> --step <v2.step> --json`.
   - Run `chipcutter measure <proj> --entities --json` to find updated face/hole IDs.
   - Re-bind each flagged operation with `chipcutter op select <proj> --op <op_id> --clear --faces ... --holes ...`, then re-run `validate` and `simulate`.
2. **`PresetMaterialMismatch` / Physics `Critical` findings:**
   - Check `preset_match_summary` in `project info --json`.
   - Set `--material <id>` via `project set-properties --apply-presets`, or switch operations to `--preset auto`, or run `chipcutter advisor fix <proj> --json` to converge stepdown/RPM/feed within machine power and deflection limits.
3. **`FixtureCollision` in `simulate`:**
   - Inspect `diagnostics[].{op_name, message}` and `workholding list <proj> --json` to see fixture WCS AABBs.
   - Enable setup-wide avoidance (`keepout apply-to-setup <proj> --avoid-all-fixtures true`), raise `--clearance` / `--retract` above clamp stud tops, or move clamps/pins outward (`workholding remove` + `add-clamp` / `add-plate-clamp`).
4. **Rotary Box-Stock `StockTop` / Corner Sweep:**
   - On 4th-axis box stock, corners sweep `R_corner = hypot(W/2, H/2)`. Inspect `rotary_envelope.stock_outer_radius_mm` and `clearance_radius_mm` via `setup inspect --json` and verify operation `Top` and `Clearance` exceed `R_corner`.

---

## 4. Five Verified End-to-End CAM Recipes

All five recipes below assume an isolated config root (`export CHIPCUTTER_CONFIG_DIR="$(mktemp -d)"`).

### Recipe 1: Pure-2D Parametric Bracket with Holding Tabs
```bash
chipcutter project new bracket.chip.toml --name "Pure2D Bracket" \
  --machine generic --material aluminum-6061-t6 --pure-2d --stock-x 100 --stock-y 60 --stock-z 6 --json
chipcutter workholding add-spoilboard bracket.chip.toml --thickness 18 --allowed-overcut 0.5 --json
chipcutter sketch create bracket.chip.toml --name "Plate" --setup setup_1 --id sk_plate \
  --anchor setup-xy --plane-ref stock-top --cut-depth 6 --json
chipcutter sketch add-rect bracket.chip.toml --sketch sk_plate --id outer \
  --anchor center --x 50 --y 30 --width 80 --height 40 --corner-radius 4 --json
chipcutter sketch add-rect bracket.chip.toml --sketch sk_plate --id pocket \
  --anchor center --x 50 --y 30 --width 40 --height 20 --corner-radius 4 --json
chipcutter sketch rebuild bracket.chip.toml --sketch sk_plate --json

chipcutter op add bracket.chip.toml --strategy pocket-2d --id op_pocket --name "Center Pocket" \
  --tool T1 --preset auto --top stock_top --bottom stock_top-3 --stepdown 1.5 --multiple-depths true --json
chipcutter op select bracket.chip.toml --op op_pocket --sketches sk_plate/entity/pocket --json

chipcutter op add bracket.chip.toml --strategy contour-2d --id op_profile --name "Outer Profile" \
  --tool T1 --preset auto --top stock_top --bottom stock_bottom --stepdown 2.0 --multiple-depths true \
  --tabs-count 4 --tabs-width 5 --tabs-height 1.5 --tabs-shape triangular --json
chipcutter op select bracket.chip.toml --op op_profile --sketches sk_plate/entity/outer --json

chipcutter advisor check bracket.chip.toml --strict --json
chipcutter validate bracket.chip.toml --generate --physics --strict-physics --json
chipcutter simulate bracket.chip.toml --engine heightmap --verify-tabs --json
chipcutter build bracket.chip.toml -o out_pure2d
```

### Recipe 2: 3D STEP Prismatic Part in Machinist Vise
```bash
chipcutter generate-sample-step part.step --multi-feature
chipcutter inspect part.step --json
chipcutter project new part.chip.toml --name "Bracket Op1" --machine milo-2.0 --material aluminum-6061-t6 --json
chipcutter project add-model part.chip.toml part.step --id part_1 --role part --json
chipcutter setup set-stock part.chip.toml --mode relative-box --side-x 2 --side-y 2 --top-offset 1.0 --bottom-offset 5.0 --json
chipcutter setup set-wcs part.chip.toml --origin stock-box-point --anchor top-front-left --slot g54 --json
chipcutter workholding add-vise part.chip.toml --axis y --jaw-width 100 --grip-depth 4.0 --clearance 1.0 --json
chipcutter measure part.chip.toml --entities --json
chipcutter reach part.chip.toml --tool T1 --json
chipcutter op add part.chip.toml --strategy facing --id op_face --name "Face Top" \
  --tool T1 --preset auto --top stock_top --bottom model_top --stepdown 1.0 --json
chipcutter keepout apply-to-setup part.chip.toml --avoid-all-fixtures true --json
chipcutter advisor check part.chip.toml --strict --json
chipcutter validate part.chip.toml --generate --physics --strict-physics --json
chipcutter simulate part.chip.toml --engine heightmap --json
chipcutter build part.chip.toml -o out_step
```

### Recipe 3: 3-Axis STL Mesh Roughing & Parallel Surfacing
```bash
chipcutter generate-sample-step surface.stl --tutorial 08-mesh-surfacing
chipcutter inspect surface.stl --json
chipcutter import-mesh surface.stl -o mesh.chip.toml --mesh-units mm --center-xy --drop-z0
chipcutter project set-properties mesh.chip.toml --machine generic --material aluminum-6061-t6 --sync-setups --json
chipcutter setup set-stock mesh.chip.toml --mode relative-box --side-x 2 --side-y 2 --top-offset 1.0 --bottom-offset 2.0 --json
chipcutter op add mesh.chip.toml --strategy adaptive-3d --id op_rough --name "3D Rough" \
  --tool T1 --preset auto --boundary-mode silhouette --tool-containment outside \
  --stepdown 2.0 --stepover 1.2 --stock-radial 0.3 --stock-axial 0.3 --json
chipcutter op add mesh.chip.toml --strategy parallel-3d --id op_finish --name "3D Parallel Finish" \
  --tool T4 --preset auto --boundary-mode silhouette --tool-containment center --stepover 0.6 --json
chipcutter advisor fix mesh.chip.toml --json
chipcutter validate mesh.chip.toml --generate --physics --strict-physics --json
chipcutter simulate mesh.chip.toml --engine heightmap --json
chipcutter build mesh.chip.toml -o out_mesh
```

### Recipe 4: Two-Sided Fixture-Plate Flip with Tri-Dexel Carryover
```bash
chipcutter generate-sample-step part.step --multi-feature
chipcutter project new flip.chip.toml --name "Plate Flip Job" --machine generic --material aluminum-6061-t6 --json
chipcutter project add-model flip.chip.toml part.step --id part_1 --role part --json
chipcutter setup set-stock flip.chip.toml --mode relative-box --side-x 8 --side-y 8 --top-offset 1.0 --bottom-offset 1.0 --json
chipcutter workholding plate-flip-wizard flip.chip.toml --preset smw-20mm --flip-axis x \
  --pin-count 2 --clamp-count 2 --include-vise-prep false --probed-pin-wcs true \
  --z-datum stock-top --localized-facing true --perimeter-tabs false --json
chipcutter setup list flip.chip.toml --json
chipcutter advisor fix flip.chip.toml --json
chipcutter validate flip.chip.toml --generate --physics --strict-physics --json
chipcutter simulate flip.chip.toml --engine tri-dexel --all-setups --json
chipcutter build flip.chip.toml -o out_flip
```

### Recipe 5: 4th-Axis Rotary Job with Built-In Rotary Module Fixture
```bash
chipcutter generate-sample-step shaft.stl --tutorial 10-rotary-axial --project-out rotary.chip.toml --machine carvera-air
chipcutter workholding add-rotary rotary.chip.toml --preset carvera-air --chuck 3-jaw --jaws forward --tailstock --base-plate --json
chipcutter setup inspect rotary.chip.toml --json
chipcutter advisor fix rotary.chip.toml --json
chipcutter validate rotary.chip.toml --generate --physics --strict-physics --json
chipcutter simulate rotary.chip.toml --json
chipcutter build rotary.chip.toml -o out_rotary
```
