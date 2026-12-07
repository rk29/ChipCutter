# Milestone 101 Implementation Plan — CLI Core Pipeline, Analysis, & Profile Parity

## Goal

Close the core CAM pipeline, geometric inspection, machinability advisor, and machine/post/tool library gaps in `chip-cli`—adding `generate`, `measure`, `reach`, `advisor`, `posts`, `tools calc|match-preset|materials`, `machines delete|edit`, and `simulate` inspection extensions while preserving 100% backward compatibility with all existing CLI invocations, byte-for-byte golden G-code parity, zero new external dependencies, and the Windows `768 KiB` CLI parser stack guard.

---

## Proposed Changes

### 1. Boxed `clap` Stack Discipline (`chip-cli`)
- **Enforce `Box<...>` payloads across `crates/chip-cli/src/cli.rs`:**
  - Box every nested `Subcommand` enum in `Commands` (`Posts(Box<PostCommands>)`, `Advisor(Box<AdvisorCommands>)`, `Machines(Box<MachineCommands>)`, `Tools(Box<ToolCommands>)`, `Workholding(Box<WorkholdingCommands>)`, `Bundle(Box<BundleCommands>)`) and every non-trivial `*Args` payload struct so `std::mem::size_of::<Cli>() <= 64` and `std::mem::size_of::<Commands>() <= 32`.
  - Mark top-level command dispatch helpers `#[inline(never)]` in `crates/chip-cli/src/commands/` so unoptimized debug builds do not fuse stack frames.
  - Extend `cli_parser_fits_inside_small_windows_stack` in `crates/chip-cli/src/main.rs` to assert `std::mem::size_of::<Cli>() <= 64` and parse representative invocations of every new subcommand.

### 2. `generate` Command & Structured CL-Data Output (`chip-cli`, `chip-cam`)
- **Add `chipcutter generate <project> [--setup <id>] [--op <id>] [--emit-cl <path>] [--json]`** (`crates/chip-cli/src/commands/generate.rs`):
  - Runs ChipCutter's parallel DAG toolpath generation (`generate_project_blocking` / setup-scoped generation) and prints human-readable or `--json` per-operation results (status, cutting/rapid/plunge/helix segment counts, warnings, structured errors, tab markers, min/max feedrates, cycle-time estimate).
  - When `--emit-cl <path>` is provided, serializes the generated `GeneratedToolpath` CL-data JSON cleanly to disk so downstream scripts and `CliDriver` can inspect toolpath geometry, tab ramps, feed modulation, and clearance margins directly.
  - Exits non-zero on generation failure with structured JSON error diagnostics when `--json` is passed.

### 3. Geometric Measurement, Reach Analysis, & Machinability Advisor (`chip-cli`)
- **Add `chipcutter measure <model_or_project>`** (`crates/chip-cli/src/commands/measure.rs`):
  - Supports `--bore <face_id>`, `--bores <id_a,id_b>`, `--faces <id_a,id_b>`, `--entities`, `--units <mm|in>`, and `--json` backed directly by `chip_cad::measurement::{measure_single, measure_pair}`.
  - Reports cylindrical bore diameter/center/depth, parallel bore center-to-center pitch & wall thickness, parallel planar gap, and angled planar dihedral angle.
- **Add `chipcutter reach <project> [--setup <id>] [--tool <id> | --op <id>] [--json]`** (`crates/chip-cli/src/commands/reach.rs`):
  - Executes `chip_cam::reach_analysis` against the active setup CAD/sketch geometry and tool assembly, reporting tight concave corners (`< R_tool`), blocked holes/slots, flute-length rub zones, and critical stickout/holder reach violations.
- **Add `chipcutter advisor <check|fix>`** (`crates/chip-cli/src/commands/advisor.rs`):
  - `advisor check <project> [--machine <id>] [--setup <id>] [--op <id>] [--strict] [--json]` — evaluates cutting physics against project workpiece material and machine limits, returning structured `ProjectMachinabilityReport` findings.
  - `advisor fix <project> [--setup <id>] [--op <id>] [--all] [-o <out>] [--json]` — applies recommended `MachinabilityFix` actions (`apply_machinability_fix`) and writes the updated `.chip.toml` cleanly.

### 4. Profile Libraries & Tool Calculator Parity (`chip-cli`)
- **Add `chipcutter posts <list|inspect|clone|edit|delete|export|import>`** (`crates/chip-cli/src/commands/posts.rs`):
  - Keep `list-posts` as a 100% backward-compatible alias.
  - Support `--config-dir <dir>` (and `CHIPCUTTER_CONFIG_DIR`) so user profile storage is isolated cleanly in scripts and CI, enforcing `PostError::BuiltInReadOnly` on direct modification or deletion of built-in profiles.
- **Extend `chipcutter machines`** (`crates/chip-cli/src/commands/machines.rs`):
  - Add `machines delete <id>`, `machines edit <id>`, `--json`, and `--config-dir <dir>` / `CHIPCUTTER_CONFIG_DIR` while preserving built-in read-only protection.
- **Extend `chipcutter tools`** (`crates/chip-cli/src/commands/tools.rs`):
  - Add `tools calc --diameter <mm> --flutes <n> [--sfm | --rpm | --chipload | --feed | --ae <mm> --max-thinning-mult <m>] --json` exposing coupled SFM/RPM/chipload/feed and radial chip-thinning calculations.
  - Add `tools match-preset --project <proj> --tool <id> --material <id> --json` and `tools materials [--json]` exposing built-in workpiece material catalog and family-fallback preset matching.

### 5. `simulate`, `inspect`, & `reload-step` Extensions (`chip-cli`)
- **Extend `chipcutter simulate`** (`crates/chip-cli/src/commands/validate_sim_build.rs`):
  - Add `--setup <id>`, `--smooth-preview` (verifies raw vs. smoothed display mesh extraction and reports metrology invariance metrics), `--export-stock-stl <path>`, `--probe-ray <ox,oy,oz,dx,dy,dz>` (volumetric overhang/roof span inspection), `--verify-tabs` (checks uncut bridge Z at every tab marker), and `--initial-stock-from-part` (for pre-machined 3D deburring scenarios).
- **Extend `inspect` & `reload-step`**:
  - Add `--json` output to `chipcutter inspect` (reporting bounding box, Z bounds, face/edge/hole summary, unit normalization) and `chipcutter reload-step` (reporting rebound/dirty/needs-repick operation outcomes).

---

## Verification Plan

- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo clippy -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
- `cargo deny check` & `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
- `cargo test --release -p chip-cli` (including expanded `768 KiB` Windows stack-size guard and all 6 golden G-code regression tests)
- `cargo test --release -p chip-bdd` & `cargo run --release -p chip-bdd --bin bdd-report -- --driver cli`
