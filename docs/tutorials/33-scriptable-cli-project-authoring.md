[<- Back to Tutorials Index](README.md)

# Tutorial 33: Scriptable Headless CLI Project Authoring & CI/Batch Automation

## 1. Goal & What You'll Learn

Because ChipCutter keeps its entire CAD, sketching, workholding, toolpath, physics-advisor, volumetric-simulation, and post-processing kernel strictly UI-agnostic, the **`chipcutter`** CLI is not just a build runner — it is a complete, deterministic **scriptable CAM compiler**. You can generate parametric part families, run nightly CI regression checks across shop fixtures, or batch-post verified G-code from a blank directory without ever launching a GUI window.

> **Complete Flag & Subcommand Lookup:** Keep the auto-generated [**ChipCutter CLI Reference**](../cli-reference.md) (or the [**interactive searchable website edition**](https://rk29.github.io/ChipCutter/cli-reference.html)) handy alongside this walkthrough for every subcommand, `--long` flag, default value, enum option, and `--json` schema.

In this tutorial you will build an end-to-end headless CAM pipeline exercising every major CLI domain:

1. **Isolated Config & Project Bootstrapping (`CHIPCUTTER_CONFIG_DIR`, `project`, `posts`):** Isolate custom machines, tools, and cloned `.post.toml` profiles from `$HOME/.config/chipcutter` so CI runners and batch scripts remain 100% reproducible.
2. **Authoring Setups, Workholding, Keep-Outs, & Parametric Sketches (`setup`, `workholding`, `keepout`, `sketch`):** Configure WCS, spoilboards, toe clamps, shared keep-out regions, and multi-layer parametric sketches with lines, circles, slots, bolt circles, and Hershey text.
3. **Global & Project Tooling + Operations (`tools`, `op`):** Add custom cutters, synthesize physics-derived cutting presets (`--derive`), assign dynamic **`--preset auto`** (`__auto_material__`), bind sketch sub-layers, reorder/suppress/unsuppress operations, and apply keep-outs setup-wide.
4. **Headless Metrology, Reach, & Physics Gating (`inspect`, `measure`, `reach`, `advisor`, `validate --strict-physics --json`):** Enforce automated safety gates with structured `--json` outputs and deterministic exit codes.
5. **CL-Data Export, Volumetric Tri-Dexel Simulation, `.chipz` Bundling, & G-Code `build` (`generate --emit-cl`, `simulate --engine tri-dexel`, `bundle pack`, `build`):** Verify `0 Crashes` / `0 Gouges` / `0 Fixture Collisions` and emit shop-ready `.nc`/`.ngc` files + `build_summary.json`.

![CLI-Authored Pure-2D Bracket Project Opened & Verified in ChipCutter GUI](../images/tutorials/33-scriptable-cli-project-authoring/01-cli-generated-project-in-gui.png)

---

## 2. Prerequisites & Isolated Workspace Setup

Confirm `chipcutter` is on your `PATH` (or substitute `flatpak run --command=chipcutter io.github.rk29.ChipCutter` on Linux Flatpak):

```bash
chipcutter --version
chipcutter --help
```

Always set **`CHIPCUTTER_CONFIG_DIR`** (or pass `--config-dir`) in automated scripts so custom post-processors, cloned machines, and custom tools live inside your job workspace rather than mutating your personal `~/.config/chipcutter`:

```bash
export WORK=/tmp/chipcutter_batch_demo
rm -rf "$WORK" && mkdir -p "$WORK/config" "$WORK/job"
export CHIPCUTTER_CONFIG_DIR="$WORK/config"
```

---

## 3. Step-by-Step CLI Authoring Walkthrough

### Step 1 — Clone & Customize a Post-Processor Profile (`posts`)

Built-in post profiles (`grbl`, `grblhal_atc`, `linuxcnc`, `linuxcnc_4axis`, `grblhal_4axis`, `grbl_rotary_wrap`) are strictly read-only. Clone `grbl` into your isolated config directory and customize its line-length limit:

```bash
chipcutter posts clone grbl shop_grbl_t33 \
  --name "Shop GRBL T33" \
  --config-dir "$CHIPCUTTER_CONFIG_DIR" --json
chipcutter posts edit shop_grbl_t33 \
  --max-line-length 72 \
  --config-dir "$CHIPCUTTER_CONFIG_DIR" --json
```

### Step 2 — Bootstrap a Project, Machine, Material, & Custom Tools (`project`, `tools`)

Create a `130 × 80 × 8 mm` Pure-2D **Aluminum 6061-T6** project targeting **Voron Cascade**, then add a custom `Ø3 mm` 3-flute flat endmill and a `60°` V-engraver with physics-derived presets:

```bash
chipcutter project new "$WORK/job/bracket_2d.chip.toml" \
  --name "CLI Batch Bracket" \
  --pure-2d \
  --machine voron-cascade \
  --material aluminum-6061-t6 \
  --stock-x 130 --stock-y 80 --stock-z 8 --json

chipcutter project set-properties "$WORK/job/bracket_2d.chip.toml" \
  --name "CLI Batch Bracket Rev A" \
  --material aluminum-6061-t6 \
  --apply-presets --json

chipcutter tools add --project "$WORK/job/bracket_2d.chip.toml" \
  --id t_flat_3mm --number 10 --name "3mm 3FL AlTiN Flat" \
  --type flat --diameter 3.0 --flutes 3 --flute-length 12 --stickout 16 --json
chipcutter tools preset add --project "$WORK/job/bracket_2d.chip.toml" \
  --tool t_flat_3mm --material-id aluminum-6061-t6 --derive --machine voron-cascade --json

chipcutter tools add --project "$WORK/job/bracket_2d.chip.toml" \
  --id t_engrave_60 --number 11 --name "6mm 60deg V-Engraver" \
  --type chamfer --diameter 6.0 --flutes 2 --included-angle 60 --tip-diameter 0.2 \
  --flute-length 8 --stickout 14 --json
chipcutter tools preset add --project "$WORK/job/bracket_2d.chip.toml" \
  --tool t_engrave_60 --material-id aluminum-6061-t6 --derive --machine voron-cascade --json
```

### Step 3 — Configure Setup WCS, Post, Workholding, & Keep-Out Regions (`setup`, `workholding`, `keepout`)

Anchor `G54` to Stock Top Center, assign our custom `shop_grbl_t33` post, attach an MDF spoilboard and two side toe clamps, and register a reusable shared keep-out region:

```bash
chipcutter setup set-wcs "$WORK/job/bracket_2d.chip.toml" \
  --setup 0 --origin stock-box-point --anchor top-center --slot g54 --json
chipcutter setup set-post "$WORK/job/bracket_2d.chip.toml" \
  --setup 0 --post shop_grbl_t33 --json

chipcutter workholding add-spoilboard "$WORK/job/bracket_2d.chip.toml" \
  --setup 0 --name "MDF Spoilboard" --json
chipcutter workholding add-clamp "$WORK/job/bracket_2d.chip.toml" \
  --setup 0 --name "Left Clamp" --x -65 --y 0 --yaw 180 --nose-overhang 5 --json
chipcutter workholding add-clamp "$WORK/job/bracket_2d.chip.toml" \
  --setup 0 --name "Right Clamp" --x 65 --y 0 --yaw 0 --nose-overhang 5 --json

chipcutter keepout add "$WORK/job/bracket_2d.chip.toml" \
  --id ko_clamps --name "Outer Clamp Zones" \
  --box "-62,0,4,10,20,14" --setup 0 --radial-clearance 2.0 --json
```

*(For 3D STEP/mesh jobs, you can also chain `project add-model`, `setup add`, `setup set-model-pose`, `setup set-stock`, `setup set-rotary`, `setup set-target-bodies`, `workholding add-vise`, `workholding add-rotary`, and `workholding plate-flip-wizard`.)*

### Step 4 — Author a Multi-Layer Parametric 2D Sketch (`sketch`)

Create a `Main Layout` sketch organized by sub-layers (`OUTER`, `POCKET`, `SLOT`, `BOLTS`, `ENGRAVE`):

```bash
chipcutter sketch create "$WORK/job/bracket_2d.chip.toml" \
  --setup 0 --id sk_main --name "Main Layout" --plane-ref stock-top --cut-depth 8.0 --json
chipcutter sketch add-rect "$WORK/job/bracket_2d.chip.toml" \
  --sketch sk_main --id e_outer --sub-layer OUTER --width 90 --height 54 --corner-radius 6 --json
chipcutter sketch add-circle "$WORK/job/bracket_2d.chip.toml" \
  --sketch sk_main --id e_pocket --sub-layer POCKET --x -18 --y 0 --diameter 18 --json
chipcutter sketch add-slot "$WORK/job/bracket_2d.chip.toml" \
  --sketch sk_main --id e_slot --sub-layer SLOT --x 20 --y 6 --length 16 --width 6 --json
chipcutter sketch add-bolt-circle "$WORK/job/bracket_2d.chip.toml" \
  --sketch sk_main --id e_bolts --sub-layer BOLTS --x -18 --y 0 --bcd 28 --hole-diameter 4.5 --count 4 --start-angle 45 --json
chipcutter sketch add-text "$WORK/job/bracket_2d.chip.toml" \
  --sketch sk_main --id e_label --sub-layer ENGRAVE --text "REV-A" --font hershey --height 5.5 --x 20 --y -12 --json
```

### Step 5 — Author, Order, & Guard CAM Operations (`op`, `keepout apply-to-setup`)

Wire four operations using **`--preset auto`** (dynamic physics-derived feeds/speeds), bind each to its sketch sub-layer, reorder the engraving pass first, demonstrate `suppress`/`unsuppress`, and enforce keep-out + fixture avoidance across the entire Setup:

```bash
chipcutter op add "$WORK/job/bracket_2d.chip.toml" --setup 0 --id op_pocket --name "Central Bore Pocket" \
  --strategy pocket-2d --tool t_flat_3mm --preset auto \
  --top stock_top --bottom stock_top-4 --stepdown 1.5 --multiple-depths true --json
chipcutter op select "$WORK/job/bracket_2d.chip.toml" --op op_pocket --sketches "sk_main:POCKET" --json

chipcutter op add "$WORK/job/bracket_2d.chip.toml" --setup 0 --id op_slot --name "Adjustment Slot" \
  --strategy pocket-2d --tool t_flat_3mm --preset auto \
  --top stock_top --bottom stock_top-4 --stepdown 1.5 --multiple-depths true --json
chipcutter op select "$WORK/job/bracket_2d.chip.toml" --op op_slot --sketches "sk_main:SLOT" --json

chipcutter op add "$WORK/job/bracket_2d.chip.toml" --setup 0 --id op_engrave --name "Engrave REV-A" \
  --strategy chamfer-trace --tool t_engrave_60 --preset auto \
  --params-json '{"mode": "curve_trace"}' \
  --top stock_top --bottom stock_top-0.3 --json
chipcutter op select "$WORK/job/bracket_2d.chip.toml" --op op_engrave --sketches "sk_main:ENGRAVE" --json

chipcutter op add "$WORK/job/bracket_2d.chip.toml" --setup 0 --id op_profile --name "Outer Profile + Tabs" \
  --strategy contour-2d --tool t_flat_3mm --preset auto \
  --top stock_top --bottom stock_bottom --stepdown 2.0 --multiple-depths true \
  --tabs-count 4 --tabs-width 8.0 --tabs-height 2.5 --tabs-shape rectangular --json
chipcutter op select "$WORK/job/bracket_2d.chip.toml" --op op_profile --sketches "sk_main:OUTER" --json

chipcutter op reorder "$WORK/job/bracket_2d.chip.toml" --op op_engrave --to 0 --json
chipcutter op suppress "$WORK/job/bracket_2d.chip.toml" --op op_engrave --json
chipcutter op unsuppress "$WORK/job/bracket_2d.chip.toml" --op op_engrave --json

chipcutter keepout apply-to-setup "$WORK/job/bracket_2d.chip.toml" \
  --setup 0 --id ko_clamps --avoid-all-fixtures true --json
```

### Step 6 — Headless Metrology, Physics Gating, Tri-Dexel Simulation, `.chipz` Bundle, & `build`

```bash
# Inspect normalized project metadata & gate cutting physics (exit non-zero on Critical findings)
chipcutter project info "$WORK/job/bracket_2d.chip.toml" --json
chipcutter advisor check "$WORK/job/bracket_2d.chip.toml" --strict --json
chipcutter validate "$WORK/job/bracket_2d.chip.toml" --physics --strict-physics --json

# Generate CL-data JSON, run volumetric Tri-Dexel verification, pack portable .chipz, & post G-code
chipcutter generate "$WORK/job/bracket_2d.chip.toml" --emit-cl "$WORK/job/cl_data.json" --json
chipcutter simulate "$WORK/job/bracket_2d.chip.toml" \
  --all-setups --engine tri-dexel --report "$WORK/job/sim_report.json" --json
chipcutter bundle pack "$WORK/job/bracket_2d.chip.toml" -o "$WORK/job/bracket_2d.chipz"
chipcutter build "$WORK/job/bracket_2d.chip.toml" -o "$WORK/job/out_gcode"
```

*(For 3D STEP/mesh projects, add `chipcutter inspect <asset> --json`, `chipcutter measure <project> --entities --json`, and `chipcutter reach <project> --tool T1 --json` right before `validate` to assert geometric tolerances and minimum internal corner radii in CI!)*

---

## 4. Key CLI Domains & `--json` Automation Reference

| CLI Subcommand | Primary Role in Automation / CI | Key Flags |
|---|---|---|
| `project` | Bootstrap, edit material/machine, attach models, swap machines | `new`, `info`, `set-properties --apply-presets`, `swap-machine --dry-run`, `add-model` |
| `setup` | Multi-setup WCS, stock, per-setup pose, rotary, post, target bodies | `add`, `inspect`, `set-stock`, `set-wcs`, `set-model-pose`, `set-rotary`, `set-post`, `set-target-bodies` |
| `sketch` | Parametric 2D layers, shapes, bolt circles, & typography | `create --anchor planar-face`, `add-rect`, `add-circle`, `add-slot`, `add-bolt-circle`, `add-text`, `inspect` |
| `op` | Full 18-strategy CAM authoring & DAG management | `add --preset auto`, `edit`, `select`, `reorder`, `suppress`, `unsuppress` |
| `keepout` & `workholding` | 3D collision fixtures, wizards, & shared keep-out regions | `add-vise`, `add-clamp`, `add-spoilboard`, `add-plate`, `add-rotary`, `add-model`, `plate-flip-wizard`, `apply-to-setup` |
| `tools` & `posts` | Global/project tools, 13 materials, derived presets, custom posts | `tools list --preferred-only`, `tools materials`, `tools match-preset --derive-if-mismatch`, `tools preset add --derive`, `posts clone/edit` |
| `measure`, `reach`, `advisor`, `validate` | Exact `f64` metrology, min-radius reach, & strict physics CI gates | `--entities`, `--bore`, `--bores`, `--faces`, `advisor check --strict`, `advisor fix`, `validate --strict-physics --json` |
| `generate`, `simulate`, `bundle`, `build` | CL-data export, Tri-Dexel 6-rule verification, `.chipz`, & G-code | `--emit-cl`, `--all-setups --engine tri-dexel --report`, `bundle pack`, `build -o <dir>` |

---

## 5. Opening Your CLI-Authored Project in the GUI (`100%` Interoperability)

Every `.chip.toml` and `.chipz` file created by `chipcutter` uses the exact same deterministic `schema_version = 3` persistence layer as the desktop application:

```bash
chip-gui "$WORK/job/bracket_2d.chip.toml"
# Or open the self-contained portable archive (which embeds your custom shop_grbl_t33 post!):
chip-gui "$WORK/job/bracket_2d.chipz"
```

Inspect the **CAM Browser**, **3D Viewport**, **Simulation Timeline**, and **Diagnostics & Log**: every fixture, keep-out box, parametric sketch sub-layer, custom tool, derived preset, and generated toolpath loads identically with zero manual fixups.

![CLI-Authored Project G-Code Preview — Custom shop_grbl_t33 Post Output](../images/tutorials/33-scriptable-cli-project-authoring/02-cli-generated-gcode-preview.png)

---

## 6. Exit Codes, `build_summary.json`, & Troubleshooting

`chipcutter build` writes `build_summary.json` alongside every emitted `.nc`/`.ngc` file, recording exact file paths, line counts, max line length, active tool numbers, estimated cycle time, and simulation verification status. Any validation error, critical physics finding (under `--strict-physics` / `--strict`), or 6-rule crash/gouge/fixture collision exits non-zero so CI pipelines fail fast before bad G-code reaches the shop floor.

### Troubleshooting

- **"My CI script failed because a custom post-processor wasn't found."** — Make sure `CHIPCUTTER_CONFIG_DIR` is exported in the environment before calling both `posts clone` and `build` (or pass `--config-dir` consistently).
- **"`chipcutter tools match-preset` complained about `--project` and `--machine` together."** — Pass either `--project <file.chip.toml>` (which already carries the project's active machine) OR `--machine <id>` when querying the global catalog without a project.
- **"`chipcutter reach --op` didn't accept a 0-based index."** — Pass the operation ID (e.g. `--op op_2_rough_reach`), operation name, or `--tool T1`.
- **"My `chamfer-trace` Hershey engraving failed with `Edge Chamfer requires a Chamfer Mill`."** — Pass `--params-json '{"mode": "curve_trace"}'` when using `chamfer-trace` for single-line curve/Hershey engraving, and assign an angled engraver/chamfer cutter.

---

## 7. Complete Copy-Pasteable End-to-End Batch Script

Save the script below as `run_batch_bracket.sh` and run `bash run_batch_bracket.sh` to reproduce the entire workflow from a clean directory to verified G-code and a portable `.chipz` bundle:

```bash
#!/usr/bin/env bash
set -euo pipefail

WORK="${1:-/tmp/chipcutter_t33_demo}"
rm -rf "$WORK"
mkdir -p "$WORK/config" "$WORK/job"
export CHIPCUTTER_CONFIG_DIR="$WORK/config"

# 1. Clone and customize a user post-processor inside isolated config dir
chipcutter posts clone grbl shop_grbl_t33 --name "Shop GRBL T33" --config-dir "$CHIPCUTTER_CONFIG_DIR" --json > /dev/null
chipcutter posts edit shop_grbl_t33 --max-line-length 72 --config-dir "$CHIPCUTTER_CONFIG_DIR" --json > /dev/null

# 2. Bootstrap a Pure-2D Aluminum 6061-T6 plate project on Voron Cascade
PROJECT="$WORK/job/bracket_2d.chip.toml"
chipcutter project new "$PROJECT" \
  --name "CLI Batch Bracket" \
  --pure-2d --machine voron-cascade --material aluminum-6061-t6 \
  --stock-x 130 --stock-y 80 --stock-z 8 --json > /dev/null
chipcutter project set-properties "$PROJECT" \
  --name "CLI Batch Bracket Rev A" --material aluminum-6061-t6 --apply-presets --json > /dev/null

# 3. Add custom cutters with physics-derived 6061-T6 presets
chipcutter tools add --project "$PROJECT" \
  --id t_flat_3mm --number 10 --name "3mm 3FL AlTiN Flat" \
  --type flat --diameter 3.0 --flutes 3 --flute-length 12 --stickout 16 --json > /dev/null
chipcutter tools preset add --project "$PROJECT" \
  --tool t_flat_3mm --material-id aluminum-6061-t6 --derive --machine voron-cascade --json > /dev/null

chipcutter tools add --project "$PROJECT" \
  --id t_engrave_60 --number 11 --name "6mm 60deg V-Engraver" \
  --type chamfer --diameter 6.0 --flutes 2 --included-angle 60 --tip-diameter 0.2 \
  --flute-length 8 --stickout 14 --json > /dev/null
chipcutter tools preset add --project "$PROJECT" \
  --tool t_engrave_60 --material-id aluminum-6061-t6 --derive --machine voron-cascade --json > /dev/null

# 4. Configure Setup 1 WCS, custom post, workholding, & shared keep-out
chipcutter setup set-wcs "$PROJECT" --setup 0 --origin stock-box-point --anchor top-center --slot g54 --json > /dev/null
chipcutter setup set-post "$PROJECT" --setup 0 --post shop_grbl_t33 --json > /dev/null
chipcutter workholding add-spoilboard "$PROJECT" --setup 0 --name "MDF Spoilboard" --json > /dev/null
chipcutter workholding add-clamp "$PROJECT" --setup 0 --name "Left Clamp" --x -65 --y 0 --yaw 180 --nose-overhang 5 --json > /dev/null
chipcutter workholding add-clamp "$PROJECT" --setup 0 --name "Right Clamp" --x 65 --y 0 --yaw 0 --nose-overhang 5 --json > /dev/null
chipcutter keepout add "$PROJECT" --id ko_clamps --name "Outer Clamp Zones" \
  --box "-62,0,4,10,20,14" --setup 0 --radial-clearance 2.0 --json > /dev/null

# 5. Author parametric 2D sketch layers
chipcutter sketch create "$PROJECT" --setup 0 --id sk_main --name "Main Layout" --plane-ref stock-top --cut-depth 8.0 --json > /dev/null
chipcutter sketch add-rect "$PROJECT" --sketch sk_main --id e_outer --sub-layer OUTER --width 90 --height 54 --corner-radius 6 --json > /dev/null
chipcutter sketch add-circle "$PROJECT" --sketch sk_main --id e_pocket --sub-layer POCKET --x -18 --y 0 --diameter 18 --json > /dev/null
chipcutter sketch add-slot "$PROJECT" --sketch sk_main --id e_slot --sub-layer SLOT --x 20 --y 6 --length 16 --width 6 --json > /dev/null
chipcutter sketch add-bolt-circle "$PROJECT" --sketch sk_main --id e_bolts --sub-layer BOLTS --x -18 --y 0 --bcd 28 --hole-diameter 4.5 --count 4 --start-angle 45 --json > /dev/null
chipcutter sketch add-text "$PROJECT" --sketch sk_main --id e_label --sub-layer ENGRAVE --text "REV-A" --font hershey --height 5.5 --x 20 --y -12 --json > /dev/null

# 6. Author operations with Auto (Derived) presets & holding tabs
chipcutter op add "$PROJECT" --setup 0 --id op_pocket --name "Central Bore Pocket" \
  --strategy pocket-2d --tool t_flat_3mm --preset auto \
  --top stock_top --bottom stock_top-4 --stepdown 1.5 --multiple-depths true --json > /dev/null
chipcutter op select "$PROJECT" --op op_pocket --sketches "sk_main:POCKET" --json > /dev/null

chipcutter op add "$PROJECT" --setup 0 --id op_slot --name "Adjustment Slot" \
  --strategy pocket-2d --tool t_flat_3mm --preset auto \
  --top stock_top --bottom stock_top-4 --stepdown 1.5 --multiple-depths true --json > /dev/null
chipcutter op select "$PROJECT" --op op_slot --sketches "sk_main:SLOT" --json > /dev/null

chipcutter op add "$PROJECT" --setup 0 --id op_engrave --name "Engrave REV-A" \
  --strategy chamfer-trace --tool t_engrave_60 --preset auto \
  --params-json '{"mode": "curve_trace"}' \
  --top stock_top --bottom stock_top-0.3 --json > /dev/null
chipcutter op select "$PROJECT" --op op_engrave --sketches "sk_main:ENGRAVE" --json > /dev/null

chipcutter op add "$PROJECT" --setup 0 --id op_profile --name "Outer Profile + Tabs" \
  --strategy contour-2d --tool t_flat_3mm --preset auto \
  --top stock_top --bottom stock_bottom --stepdown 2.0 --multiple-depths true \
  --tabs-count 4 --tabs-width 8.0 --tabs-height 2.5 --tabs-shape rectangular --json > /dev/null
chipcutter op select "$PROJECT" --op op_profile --sketches "sk_main:OUTER" --json > /dev/null

chipcutter op reorder "$PROJECT" --op op_engrave --to 0 --json > /dev/null
chipcutter keepout apply-to-setup "$PROJECT" --setup 0 --id ko_clamps --avoid-all-fixtures true --json > /dev/null

# 7. Gate physics, simulate in Tri-Dexel, pack .chipz, and build verified G-code
chipcutter advisor check "$PROJECT" --strict --json > /dev/null
chipcutter validate "$PROJECT" --physics --strict-physics --json > /dev/null
chipcutter generate "$PROJECT" --emit-cl "$WORK/job/cl_data.json" --json > /dev/null
chipcutter simulate "$PROJECT" --all-setups --engine tri-dexel --report "$WORK/job/sim_report.json" --json > /dev/null
chipcutter bundle pack "$PROJECT" -o "$WORK/job/bracket_2d.chipz"
chipcutter build "$PROJECT" -o "$WORK/job/out_gcode"

echo "Done! Verified G-code & build_summary.json written to: $WORK/job/out_gcode"
```

---

## Next Steps

- Consult the full auto-generated [**ChipCutter CLI Reference (`docs/cli-reference.md`)**](../cli-reference.md) or the [**interactive searchable web CLI Reference**](https://rk29.github.io/ChipCutter/cli-reference.html) for every subcommand, flag, default, and enum value.
- Connecting an AI coding/CAM assistant? Read the [**AI Agents, CLI Skill, & MCP Automation Guide**](../mcp-and-agents.md) to install `skills/chipcutter-cli/` or connect via standalone `chipcutter mcp` / the embedded desktop GUI MCP server.
- Return to the [ChipCutter Tutorials Index](README.md) or browse all 34 built-in projects in the [Sample Projects Gallery](../samples/README.md).
- See [Tutorial 27: Modular Fixture Plates, Dowel-Pin Flips, & Probed-Pin WCS](27-modular-fixture-plates-dowel-flip.md) for automating 3-setup dowel-flip jobs via `chipcutter workholding plate-flip-wizard`.
