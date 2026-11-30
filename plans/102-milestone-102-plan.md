# Milestone 102 Implementation Plan — Composable CLI Authoring Nouns (`project`, `setup`, `sketch`, `op`, `keepout`, `tools`, `workholding`)

## Goal

Bring `chip-cli` to **100% non-visual authoring parity** with the desktop GUI by introducing composable, script-friendly noun-verb subcommands (`project`, `setup`, `sketch`, `op`, `keepout`, plus `tools` CRUD and `workholding` extensions) backed by shared `chip-project` mutation helpers—allowing any ChipCutter project to be created, configured, edited, simulated, and posted end-to-end from the command line without hand-editing `.chip.toml`, while keeping `size_of::<Cli>() <= 64` and zero breaking changes to existing commands.

---

## Proposed Changes

### 1. `project` Authoring Noun (`crates/chip-cli/src/commands/project.rs`)
- `project new <out> [--name <str>] [--units <mm|in>] [--machine <id>] [--material <id>] [--pure-2d --stock-x --stock-y --stock-z]`
- `project info <proj> [--json]` — dumps normalized project summary (schema version, models, sketches, keep-outs, tools, setups, active machine, workpiece material).
- `project set-properties <proj> [--name] [--units] [--machine] [--material <id>] [--apply-presets] [-o <out>] [--json]` — sets project metadata and optionally auto-matches cutting presets across existing operations while preserving manual overrides.
- `project swap-machine <proj> --machine <id> [--prune-unused] [--dry-run] [-o <out>] [--json]` — previews or applies compatible tool swaps atomically via `chip_project::{plan_machine_tool_swap, apply_machine_tool_swap}`.
- `project add-model <proj> <path> [--role <part|fixture>] [--mesh-units <...>] [-o <out>] [--json]` & `project remove-model <proj> --id <id> [-o <out>]`.
- `project save <proj> [-o <out>]` — deterministic canonical serialization and lossless v1/v2→v3 schema migration.

### 2. `setup` Authoring Noun (`crates/chip-cli/src/commands/setup.rs`)
- `setup list <proj> [--json]` & `setup inspect <proj> [--setup <id>] [--json]` — outputs resolved WCS origin/axes, raw stock AABB, target part AABB, fixture count, and rotary envelope (`Setup::resolve_with_sketches`).
- `setup add|duplicate|remove|reorder <proj> ... [-o <out>] [--json]` — delegates to canonical `chip-project` mutation & carryover/rest dirty-propagation helpers.
- `setup set-stock <proj> --setup <id> ...` — supports `relative-box` (`--round-increment`), `fixed-box` (`--x/--y/--z`, XY/Z alignment), `relative-cylinder`, `fixed-cylinder`, and `--carryover-from <setup_id>`.
- `setup set-wcs <proj> --setup <id> ...` — supports `stock-box-point`, `model-box-point`, `selected-face-edge` alignment, `--offset <x,y,z>`, `--flip-z`, `--flip-x`, `--clock-deg`.
- `setup set-rotary <proj> --setup <id> ...` — enables/configures 4th-axis rotary axis (`a|b|c`), drive mode (`2-linear|indexed|simultaneous`), chuck diameter/length/side, and clearance radius.
- `setup set-post <proj> --setup <id> --post <profile_id>` & `setup set-target-bodies`.

### 3. `sketch` Authoring Noun (`crates/chip-cli/src/commands/sketch.rs`)
- `sketch list <proj> [--json]` & `sketch inspect <proj> --sketch <id> [--json]` — evaluates regions, islands, open chains, and hole centers (`SketchLayer::rebuild_regions`, `evaluate_holes`).
- `sketch create <proj> --name <str> --setup <id> [--anchor <setup-xy|planar-face>] [--face <id>] [--z-offset <expr>] [-o <out>] [--json]`
- Entity authoring verbs: `sketch add-rect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text` (`--font <outline|hershey>`, `--text`, `--height`, `--spacing`, `--mirror-x`), `move-entity`, `set-construction`, `remove-entity`, `rebuild`, and `extract-features --setup <id> --json` (exposing spindle-axis alignment validation errors cleanly).

### 4. `op` Authoring Noun (`crates/chip-cli/src/commands/op.rs`)
- `op list <proj> [--setup <id>] [--json]` & `op inspect <proj> --op <id> [--json]`
- `op add <proj> --setup <id> --strategy <kind> --tool <tool_id> [--name <str>] [--params-json <json|@file>] [-o <out>] [--json]` — supports all 18 operation strategies with ergonomic flags for common parameters (heights, stepdown/stepover, stock-to-leave, boundary mode/offset, holding tabs, rest mode, feed-opt, rotary bounds, thread/undercut params) plus `--params-json` for full schema fidelity.
- `op edit <proj> --op <id> [--tool] [--heights] [--boundary] [--tabs] [--rest] [--feed-opt] [--params-json <...>] [-o <out>] [--json]` — propagates Rest DAG dirty flags identically to GUI edits.
- `op select <proj> --op <id> [--faces|--edges|--holes|--sketches|--clear]`
- `op suppress|unsuppress|duplicate|remove|reorder <proj> --op <id> ... [-o <out>] [--json]`

### 5. `keepout`, `tools` CRUD, & `workholding` Extensions (`crates/chip-cli/src/commands/`)
- **`keepout`** (`keepout.rs`): `list`, `add` (from sketch/face/box with radial & axial clearance), `edit`, `remove`, `link --op <id>`, `unlink --op <id>`, `apply-to-setup --setup <id>` (`avoid_all_setup_fixtures`).
- **`tools` CRUD** (`tools.rs`): `list`, `inspect`, `add` (all cutter geometries + holder dimensions), `edit`, `duplicate`, `remove`, `prune-unused`, `sync-from-machine`, `preset add|delete` (all supporting `--project <proj>` or `--config-dir <dir>` + `--json`).
- **`workholding` extensions** (`workholding.rs`): `add-model` (attaches fixture-role STEP/STL/OBJ/3MF model), `remove`, `--bolt-pattern` / `--pin-protrusion` / `--z-band-bottom` flags on `soft-jaws` and `flip-jig`, and `--json` output across all subcommands.

---

## Verification Plan

- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo clippy -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
- `cargo deny check`
- `cargo test --release -p chip-cli` (verifying `cli_parser_fits_inside_small_windows_stack` with `size_of::<Cli>() <= 64`, every new noun/verb parser test, and all 6 golden G-code tests)
- `cargo test --release -p chip-project -p chip-bdd`
