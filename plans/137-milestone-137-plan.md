# Milestone 137 Implementation Plan — Full-Parity ChipCutter CLI Agent Skill

## Goal

Deliver Backlog item **9.2**: author and ship a complete, portable, agent-standard skill package under `skills/chipcutter-cli/` (`SKILL.md` + modular domain `references/*.md` sheets) enabling AI coding and CAM agents to use the `chipcutter` CLI to perform **100% of the non-visual project, CAD/mesh/sketch, setup/WCS/stock, workholding, tool/material/machine/post, operation/strategy, physics-advisor, simulation/metrology, and G-code build workflows** available in the desktop GUI—backed by an automated command-coverage parity test so the skill never falls behind `chip-cli`.

---

## Scope & Ownership

- **New Skill Directory (`skills/chipcutter-cli/`):**
  - `skills/chipcutter-cli/SKILL.md` — concise agent entry point with YAML frontmatter (`name: chipcutter-cli`, `description: ...`), installation instructions across Antigravity / Claude Code / Codex / generic agent harnesses, CNC safety & verification invariants, `CHIPCUTTER_CONFIG_DIR` isolation discipline, `--json` parsing workflow, and domain routing table pointing to `references/*.md`
  - `skills/chipcutter-cli/references/project-and-cad.md` — `project` (`new`, `info`, `set-properties`, `swap-machine`, `add-model`, `remove-model`, `save`), `inspect`, `import-mesh`, `import-2d`, `transform-model`, `reload-step`, `bundle` (`pack`, `unpack`), and `generate-sample-step`
  - `skills/chipcutter-cli/references/setups-wcs-stock.md` — all 12 `setup` actions (`list`, `inspect`, `add`, `duplicate`, `remove`, `reorder`, `set-stock` with `Setup.stock_transform`, `set-wcs` including `fixture-pin` probed datum & `--emit-probe-macro`, `set-model-pose` `Setup.model_transform`, `set-rotary` `X`/`Y`/`Z`, `set-post`, `set-target-bodies`)
  - `skills/chipcutter-cli/references/workholding.md` — all 13 `workholding` actions (`list`, `add-vise`, `add-clamp`, `add-spoilboard`, `add-plate` including SMW `20mm` staggered combined, `add-pin`, `add-plate-clamp`, `add-rotary` Carvera Air / Makera Z1 3-jaw & 4-jaw, `add-model`, `remove`, `flip-jig`, `plate-flip-wizard`, `soft-jaws`) and all 7 `keepout` actions (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`)
  - `skills/chipcutter-cli/references/tools-materials-posts.md` — all 14 `tools` actions (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`, `sync-from-machine`, `preset <add|delete>`, `add-preset`, `import-fusion`, `calc`, `match-preset`, `materials`), all 7 `machines` actions, all 7 `posts` actions, and `list-posts`, plus the 13 built-in materials & `Auto (Derived)` (`__auto_material__`) workflow
  - `skills/chipcutter-cli/references/operations-and-strategies.md` — all 10 `op` actions (`list`, `inspect`, `add`, `edit`, `select`, `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`), all 18 machining strategy kinds (2.5D, 3D Surface, Undercut/Deburr, ThreadMill, V-Carve/Inlay, 4th-Axis Rotary), and all 15 `sketch` actions (`list`, `inspect`, `create`, `add-rect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`, `move-entity`, `set-construction`, `remove-entity`, `rebuild`, `extract-features`)
  - `skills/chipcutter-cli/references/analysis-simulation-build.md` — `measure`, `reach`, `advisor` (`check`, `fix`), `generate` (`--emit-cl`), `validate` (`--physics`, `--strict-physics`), `simulate` (`--engine heightmap|tri-dexel`, `--all-setups`, `--probe-ray`, `--verify-tabs`, `--export-stock-stl`), `build`, and placeholder/section updated in M138 for `mcp`
  - `skills/chipcutter-cli/references/json-schemas-and-recipes.md` — structured `--json` field cheatsheets, exit code handling, common error recovery patterns (`NeedsRepick`, `PresetMaterialMismatch`, `FixtureCollision`, rotary box-stock `StockTop`), and 5 tested end-to-end CAM recipes (Pure-2D part, 3D STEP prismatic part, 3-axis STL surfacing, two-sided fixture-plate flip carryover, and 4th-axis rotary with rotary fixture)
- **Automated Parity Tests & Cross-Links:**
  - `crates/chip-cli/tests/cli_skill_parity.rs` — automated test walking `Cli::command()` to verify **100% of non-hidden top-level and nested subcommands** appear in `skills/chipcutter-cli/`, validating YAML frontmatter in `SKILL.md`, and checking that every relative link in `skills/chipcutter-cli/` resolves on disk
  - `README.md` — add a concise `"AI Agent Skill"` note linking to `skills/chipcutter-cli/SKILL.md`
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Zero modifications to existing `.feature` files (Rule 5).
  - Concise top-level `SKILL.md` (`<= 250` lines) so agents never blow up context window on load, deferring deep flag tables and recipes into modular `references/*.md` sheets.

---

## Proposed Changes

### 1. Concise Routing Entry Point (`skills/chipcutter-cli/SKILL.md`)
- Include standard agent-skill YAML frontmatter:
  ```yaml
  ---
  name: chipcutter-cli
  description: Full-parity offline CNC CAM authoring, CAD/mesh/sketch inspection, workholding, cutting-physics analysis, volumetric simulation, and verified G-code generation via the chipcutter CLI.
  ---
  ```
- Structure `SKILL.md` for immediate agent effectiveness:
  1. **When to Activate & Quick Mental Model:** Offline CAM compiler (`STEP/STL/OBJ/3MF/DXF/SVG` → `.chip.toml` → `ClEvent` → 6-rule simulation → `.nc`/`.ngc`).
  2. **Mandatory CNC Safety & Automation Discipline:**
     - Always pass `--json` on inspection, validation, analysis, and mutation commands; parse structured JSON instead of scraping human prose.
     - Always isolate automation config with `CHIPCUTTER_CONFIG_DIR=<tmp_dir>` (or `--config-dir`) so personal `~/.config/chipcutter` profiles are never mutated.
     - Always check `measure` & `reach` before picking cutters, use `tools preset add --derive` or `--preset auto` for material-matched speeds/feeds, run `advisor check` + `validate --strict-physics --json`, and verify `0 Crashes` / `0 Gouges` / `0 Fixture Collisions` via `simulate` (using `--engine tri-dexel` for undercuts, tilted stock, off-axis 4th-axis, and multi-setup carryover) before running `build`.
     - Never edit built-in read-only machines or post profiles directly; `clone` into user config space first.
  3. **Task-to-Reference Routing Table:** Clear 1-line mapping from user task to the exact `references/<sheet>.md` file so agents load only the domain needed.
  4. **Standard 7-Step CAM Workflow Cheatsheet:** `inspect` → `project new` / `setup` → `workholding` → `tools` / `op add` + `op select` → `advisor check` / `validate --strict-physics` → `simulate` → `build` / `bundle pack`.
  5. **Harness Installation:** Copy or symlink `skills/chipcutter-cli` into:
     - Antigravity: `~/.gemini/config/skills/chipcutter-cli` (or workspace `.agents/skills/chipcutter-cli`)
     - Claude Code / Codex / generic agents: `~/.claude/skills/chipcutter-cli` or `.agents/skills/chipcutter-cli`

### 2. Seven Modular Reference Sheets (`skills/chipcutter-cli/references/*.md`)
- Author each domain reference with exact `chipcutter` subcommand syntax verified against `crates/chip-cli/src/commands/*.rs`:
  - Exact subcommand names (including hyphenated names like `set-model-pose`, `add-rotary`, `plate-flip-wizard`, `prune-unused`, `sync-from-machine`, `match-preset`, `extract-features`, `apply-to-setup`, `import-mesh`, `import-2d`, `transform-model`, `reload-step`, `generate-sample-step`).
  - Exact strategy identifiers (`facing`, `contour_2d`, `pocket_2d`, `adaptive_2d`, `drill`, `bore`, `thread_mill`, `chamfer`, `trace`, `deburr_3d`, `slot_undercut`, `dovetail`, `undercut_3d`, `vcarve`, `adaptive_3d`, `waterline_3d`, `parallel_3d`, `scallop_3d`, `pencil_3d`, `rotary_2linear`, `rotary_4axis_sim`), built-in machine IDs (`generic`, `milo-1.5`, `milo-2.0`, `voron-cascade`, `carvera`, `carvera-air`, `carvera-z1` + alias `makera-z1`), built-in post IDs (`grbl`, `grbl_rotary_wrap`, `grblhal_atc`, `grblhal_4axis`, `linuxcnc`, `linuxcnc_4axis`), and all 13 built-in material IDs.
  - Concrete decision trees (e.g., when to pick `heightmap` vs `tri-dexel`, when to use `Setup.model_transform` vs `ModelEntry.transform`, how to handle `NeedsRepick` after `reload-step`, how to configure `probed_pin_datum` WCS).

### 3. Automated Skill Command-Coverage Parity Test (`crates/chip-cli/tests/cli_skill_parity.rs`)
- Verify on every workspace test run:
  1. `skill_frontmatter_and_structure_are_valid`: checks `skills/chipcutter-cli/SKILL.md` YAML frontmatter (`name: chipcutter-cli`, non-empty `description`), line-count conciseness (`<= 300` lines), and existence of every referenced file under `references/`.
  2. `skill_covers_every_user_facing_cli_subcommand`: walks `Cli::command()` recursively and asserts every non-hidden top-level and nested command path (e.g. `workholding add-rotary`, `setup set-model-pose`, `tools preset delete`, etc.) appears verbatim across `skills/chipcutter-cli/SKILL.md` + `references/*.md`.
  3. `skill_markdown_links_resolve_on_disk`: validates all relative Markdown links inside `skills/chipcutter-cli/` resolve to real files.
  4. `skill_smoke_recipe_executes_cleanly`: executes one representative Pure-2D recipe from `json-schemas-and-recipes.md` in-process via `chip_cli::run_from_args` inside a scoped temp directory (`CHIPCUTTER_CONFIG_DIR`) to confirm the documented flags work cleanly end-to-end!

---

## BDD Scenarios Planned

- No `.feature` changes in M137 (Phase 36 BDD scenarios covering CLI automation and MCP servers land in M140).

---

## Verification Plan

1. **Skill Parity & Recipe Smoke Tests:**
   - `cargo test --locked -p chip-cli --test cli_skill_parity`
   - `cargo test --locked -p chip-gui --test docs_samples_parity`
2. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
