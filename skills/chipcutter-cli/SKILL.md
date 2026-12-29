---
name: chipcutter-cli
description: Full-parity offline CNC CAM authoring, CAD/mesh/sketch inspection, setup/WCS/stock configuration, workholding, tool/material/machine/post management, cutting-physics analysis, volumetric simulation, and verified G-code generation via the chipcutter CLI.
---

# ChipCutter CLI Agent Skill

`chipcutter` is ChipCutter's headless, UI-agnostic offline CAM compiler. It gives AI coding and manufacturing agents **100% non-visual parity** with the desktop GUI across 3D STEP B-Rep models, triangle meshes (`.stl`, `.obj`, `.3mf`), 2D vectors (`.dxf`, `.svg`), parametric 2D sketches/typography, multi-setup workholding, cutting-physics verification, Heightmap/Tri-Dexel/Cylindrical simulation, and multi-dialect G-code posting.

**Mental Model (Offline CAM Compiler Pipeline):**

```text
CAD / Mesh / DXF / SVG / Sketch
  -> .chip.toml (Project, Models, Setups, WCS, Stock, Fixtures, Tools, Operations)
  -> ClEvent IR (parallel DAG toolpath generation with Rest & Carryover dependencies)
  -> Physics & Volumetric Verification (advisor + validate --strict-physics + simulate)
  -> Verified G-code (.nc / .ngc) + build_summary.json (+ optional .chipz bundle)
```

---

## Non-Negotiable CNC Safety & Automation Discipline

Bad CAM output breaks endmills, ruins stock, and damages spindles. Follow these rules on every job:

1. **Isolate User Configuration:** Always set `CHIPCUTTER_CONFIG_DIR=<tmp_dir>` (or pass `--config-dir <dir>` on `project`, `op`, `tools`, `machines`, and `posts` commands) during automated workflows so you never mutate the operator's personal `~/.config/chipcutter` libraries.
2. **Inspect with `--json`:** Always pass `--json` on inspection, validation, reach, advisor, simulation, and mutation commands; parse structured JSON instead of scraping human prose. Respect exit codes (`0` = success, `1` = validation/physics/crash/domain failure, `2` = CLI usage error).
3. **Preserve the Z-Height Hierarchy:** Every operation MUST satisfy `Clearance >= Retract >= Feed >= Top >= Bottom`. Never silence or fudge invalid heights; fix the reference (`setup_clearance`, `setup_retract`, `operation_top+2`, `from_selection`, `stock_top`, `model_bottom`, etc.).
4. **Measure & Check Reach Before Picking Cutters:** Inspect CAD/sketch dimensions (`inspect --json`, `measure --entities --json`) and verify minimum internal corner radii, blocked slots, flute length (LOC), and stickout (`reach --tool <T#> --json`) before authoring roughing or finishing operations.
5. **Enforce Material-Matched Cutting Physics:** Set the project's workpiece material (`project set-properties --material <id>`), derive or match presets (`tools preset add --derive`, `tools match-preset`, or `op add --preset auto` / `__auto_material__`), and gate with `advisor check --strict --json` + `validate --physics --strict-physics --json` (fixing overloads via `advisor fix` or conservative stepdown/stepover/RPM edits).
6. **Verify Zero Crashes, Zero Gouges, Zero Fixture Collisions Before Posting:** Always run `chipcutter simulate <proj> --json` and confirm `passed == true` and `critical_error_count == 0` across every Setup before running `chipcutter build`.
   - Use **`--engine heightmap`** for standard 2.5D/3-axis top-down jobs.
   - Use **`--engine tri-dexel`** (full 3D volumetric stock) for undercuts (`slot-undercut`, `dovetail`, `undercut-3d`, `deburr-3d`), tilted stock (`Setup.stock_transform`), off-axis 4th-axis parts, and multi-setup carryover (`--all-setups`).
   - Cylindrical 4th-axis setups (`set-rotary` with cylindrical stock) automatically use the cylindrical simulation engine when not overridden to `tri-dexel`.
7. **Never Mutate Built-In Profiles Directly:** Built-in machines (`generic`, `milo-1.5`, `milo-2.0`, `voron-cascade`, `carvera`, `carvera-air`, `carvera-z1`) and built-in post-processors (`grbl`, `grblhal_atc`, `carvera`, `carvera_4axis`, `grblhal_4axis`, `grbl_rotary_wrap`, `linuxcnc`, `linuxcnc_4axis`) are strictly read-only. Always `clone` into user config space before `edit` or `delete`.

---

## Task-to-Reference Routing Table

Load **only** the reference sheet(s) relevant to the current task:

| User / Agent Task | Reference Sheet | Commands Covered |
|---|---|---|
| Create/inspect projects, swap machines, import STEP/STL/OBJ/3MF/DXF/SVG, transform/reload CAD, pack `.chipz` bundles, generate sample parts | [project-and-cad.md](references/project-and-cad.md) | `project` (`new`, `info`, `set-properties`, `swap-machine`, `add-model`, `list-models`, `edit-model`, `remove-model`, `save`), `inspect`, `import-mesh`, `import-2d`, `transform-model`, `reload-step`, `bundle` (`pack`, `unpack`), `generate-sample-step` |
| Configure clamping Setups, stock shape/orientation/carryover, WCS origin/axes/probed pin datum, per-Setup model pose, multi-part arrangement/alignment/patterning/2D sheet nesting, 4th-axis rotary kinematics, posts, target bodies | [setups-wcs-stock.md](references/setups-wcs-stock.md) | `setup` (`list`, `inspect`, `list-parts`, `add`, `duplicate`, `remove`, `reorder`, `rename`, `set-stock`, `set-wcs`, `set-model-pose`, `set-part-pose`, `arrange-parts`, `align-parts`, `pattern-parts`, `nest-sheet`, `set-rotary`, `set-post`, `set-target-bodies`) |
| Add/edit/reorder/remove vises (generic & Inception Low Profile), V-blocks, machinist parallels, 1-2-3 setup blocks, toe clamps, spoilboards, SMW fixture plates/pins/clamps, Carvera/Z1 rotary modules, imported fixture models, flip/soft-jaw wizards, shared keep-outs | [workholding.md](references/workholding.md) | `workholding` (`list`, `add-vise`, `add-vblock`, `add-parallels`, `add-block-123`, `add-clamp`, `add-spoilboard`, `add-plate`, `add-pin`, `edit-pin`, `add-plate-clamp`, `edit-plate-clamp`, `add-rotary`, `add-model`, `edit`, `duplicate`, `reorder`, `set-auto-avoid`, `remove`, `flip-jig`, `plate-flip-wizard`, `soft-jaws`), `keepout` (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`, `promote`, `detach`, `reorder`) |
| Manage project/global tools, derive/match cutting presets, calculate SFM/chipload/chip-thinning, import Fusion 360 libraries, manage machines & post profiles | [tools-materials-posts.md](references/tools-materials-posts.md) | `tools` (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`, `sync-from-machine`, `preset add\|delete`, `add-preset`, `import-fusion`, `calc`, `match-preset`, `materials`), `machines` (7 verbs), `posts` (7 verbs), `list-posts` |
| Author/edit/select/reorder operations across all 18 CAM strategies (`+ adaptive-2d`), configure holding tabs, materialize derived presets, deep toolpath inspection, JSON patches, and parametric 2D Sketch Layers / text engraving | [operations-and-strategies.md](references/operations-and-strategies.md) | `op` (`list`, `inspect`, `inspect-toolpath`, `add`, `edit`, `select`, `set-tabs`, `materialize-preset`, `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`), `sketch` (22 verbs) |
| Run exact `f64` measurements, reach analysis, physics advisor checks/fixes, CL-data generation, validation, volumetric simulation/metrology, and G-code builds | [analysis-simulation-build.md](references/analysis-simulation-build.md) | `measure`, `reach`, `advisor` (`check`, `fix`), `generate`, `validate`, `simulate`, `build` |
| Parse `--json` output shapes, handle errors (`NeedsRepick`, `FixtureCollision`, physics criticals), or adapt complete end-to-end CAM recipes | [json-schemas-and-recipes.md](references/json-schemas-and-recipes.md) | Key `--json` schemas, error recovery playbooks, and 5 tested end-to-end recipes |

---

## Standard 7-Step CAM Workflow

1. **Inspect & Measure Input:** `chipcutter inspect <file> --json` and (for 3D STEP/projects) `chipcutter measure <file> --entities --json`.
2. **Initialize Project & Setup:** `chipcutter project new <job.chip.toml> --machine <id> --material <mat_id> ...` (or `import-mesh` / `import-2d`), attach models with `project add-model`, and configure `setup set-model-pose`, `setup set-stock`, `setup set-wcs`, and (if 4-axis) `setup set-rotary`.
3. **Add Workholding & Keep-Outs:** Attach fixtures (`workholding add-vise`, `add-vblock`, `add-parallels`, `add-block-123`, `add-plate` + `add-pin` + `add-plate-clamp`, `add-rotary`, `add-spoilboard`, `add-model`, or `plate-flip-wizard` / `flip-jig`), then link shared keep-outs (`keepout apply-to-setup --avoid-all-fixtures true`).
4. **Select Tools & Author Operations:** Verify cutter reach (`reach --tool <T#> --json`), add/derive presets (`tools preset add --derive`), create parametric sketches if needed (`sketch create` + `add-*` + `rebuild`), add operations (`op add --strategy ... --preset auto`), and bind geometry (`op select`).
5. **Validate & Optimize Physics:** Run `chipcutter advisor check <job.chip.toml> --strict --json` (and `advisor fix` if needed) followed by `chipcutter validate <job.chip.toml> --generate --physics --strict-physics --json`.
6. **Simulate & Verify Metrology:** Run `chipcutter simulate <job.chip.toml> --engine <heightmap|tri-dexel> --json` (add `--all-setups` for multi-setup carryover, `--verify-tabs` for tabbed profiles, and `--surface-finish` for effective cutting-speed, center-tip rubbing/dwell/spike, and finish-estimate analysis in `surface_finish_report`). Confirm `passed == true`, `critical_error_count == 0`, and acceptable `error_report` deviation.
7. **Post G-Code & Archive:** Run `chipcutter build <job.chip.toml> -o <out_dir>` to emit verified `.nc`/`.ngc` programs + `build_summary.json`, and optionally package with `chipcutter bundle pack <job.chip.toml> -o <job.chipz>`.

---

## Installing This Skill

Copy or symlink `skills/chipcutter-cli` into your agent harness's skill directory:

- **Antigravity (user-global):**
  ```bash
  ln -s "$(pwd)/skills/chipcutter-cli" ~/.gemini/config/skills/chipcutter-cli
  ```
- **Claude Code (user-global):**
  ```bash
  ln -s "$(pwd)/skills/chipcutter-cli" ~/.claude/skills/chipcutter-cli
  ```
- **Codex / Repo-Local Standard (`.agents/skills/`):**
  ```bash
  mkdir -p .agents/skills
  ln -s "$(pwd)/skills/chipcutter-cli" .agents/skills/chipcutter-cli
  ```

Verify `chipcutter` is on `PATH` (or invoke via `cargo run --locked -p chip-cli --bin chipcutter -- ...`) and confirm with `chipcutter --version`.
