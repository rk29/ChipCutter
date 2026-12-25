[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m3 — CLI Measurement Tools, `sketch.rs` Modular Split, & Prober Retirement

**Wave:** 2 *(Parallel with `p54-m2` and `p54-m4` in a disjoint worktree owning `crates/chip-cli/`, CLI docs, and `skills/chipcutter-cli/` ONLY)*
**Branch / Worktree:** `phase-54-m3` / `../ChipCutter-wt-p54-m3`

---

## 1. Goal

Pre-split `crates/chip-cli/src/commands/sketch.rs` (`2,385` LOC) well below the `2,500`-LOC ceiling, route every CLI inspection and measurement command (`inspect`, `measure`, `setup inspect`, new `op inspect-toolpath`, `sketch inspect`, new `tools inspect`, and `simulate` metrology/probing) through `ProjectSession::query`, retire all duplicated stock-probing code from `validate_sim_build.rs`, and keep CLI reference documentation and the `chipcutter-cli` Agent Skill 100% synchronized.

---

## 2. Scope & Ownership (`crates/chip-cli/`, CLI Reference Docs, & `skills/chipcutter-cli/` ONLY)

- **Mandatory Pre-Split of `crates/chip-cli/src/commands/sketch.rs` (`2,385` LOC):**
  - Decompose `crates/chip-cli/src/commands/sketch.rs` into a clean directory module with every file `< 800` LOC:
    - `crates/chip-cli/src/commands/sketch/mod.rs` (dispatcher & shared helpers)
    - `crates/chip-cli/src/commands/sketch/args.rs` (`SketchCommands` clap definitions)
    - `crates/chip-cli/src/commands/sketch/inspect.rs` (`list`, `inspect`, `extract-features` routed through `ProjectQuery::InspectSketch`)
    - `crates/chip-cli/src/commands/sketch/author.rs` (parametric primitive/text/transform authoring)
    - `crates/chip-cli/src/commands/sketch/import.rs` (DXF/SVG import handlers)

- **CLI Surface Extensions & `ProjectSession::query` Routing:**
  - `crates/chip-cli/src/commands/inspect.rs` (`665` LOC):
    - Delegate CAD/mesh/vector inspection to `ProjectQuery::InspectCadModel` and add `--topology` (outward normals, per-face area/kind, inner hole loops, periodic boundary closure) + `--expand <mode>:<face_id>` (`coplanar`, `tangent_chain`, `coaxial_holes`, `pocket_walls`).
  - `crates/chip-cli/src/commands/measure.rs` (`650` LOC):
    - Route all existing modes (`--entities`, `--bore`, `--bores`, `--faces`) plus new single/pair modes (`--face <id>`, `--edge <id>`, `--edges <a,b>`, `--vertex <id>`, `--vertices <a,b>`, `--sketch-pair <sketch>:<a,b>`, `--mesh-point <x,y,z>`) through `ProjectQuery::MeasureCad`.
    - Add `--setup-clearances` routed through `ProjectQuery::MeasureSetupClearances` (Tool B3).
    - Add `--simulated-stock` with `--stock-point <x,y,z>`, `--stock-ray <ox,oy,oz,dx,dy,dz>`, `--verify-tabs`, `--groove-section <x0,y0,x1,y1,z_ref>`, and `--rotary-u-zone <u_min,u_max>` routed through `ProjectQuery::ProbeSimulatedStock` (Tool B1), running or loading the setup simulation seamlessly for stateless CLI invocations.
  - `crates/chip-cli/src/commands/setup/inspect.rs` (`527` LOC):
    - Delegate `chipcutter setup inspect [--json]` to `ProjectQuery::InspectSetup` (preserving 100% existing JSON keys while sharing the single canonical struct with GUI and MCP).
  - `crates/chip-cli/src/commands/op.rs` (`1,430` LOC):
    - Add `OpCommands::InspectToolpath` (`chipcutter op inspect-toolpath <project> --op <id|idx> [--setup <filter>] [--clearances] [--json]`) routed through `ProjectQuery::InspectToolpath` (Tool B2), and route `generate --json` summary fields via `ProjectQuery::InspectToolpathSummary` (Part A4).
  - `crates/chip-cli/src/commands/tools/{args.rs,inspect.rs,mod.rs}`:
    - Add `ToolsCommands::Inspect` (`chipcutter tools inspect <tool_id_or_project> [--tool <id>] [--at-z <dz_mm>...] [--json]`) routed through `ProjectQuery::InspectToolProfile` (Tool B5).
  - `crates/chip-cli/src/commands/validate_sim_build.rs` (`1,760` LOC):
    - Retire all duplicated stock ray-probe, tab-verification, and rotary U-zone prober helpers by delegating both `--probe-ray`/`--verify-tabs`/`--rotary-u-zone` compatibility flags and JSON metrology output directly to `ProjectQuery::QuerySimulationMetrics` and `ProjectQuery::ProbeSimulatedStock`.
    - Preserve existing CLI exit codes and structured JSON error semantics for negative queries (`unsimulated-setup`, `zero-length-ray`, `unknown-tool-id`, `negative-axial-height`, `out-of-range-setup-index`, etc.).

- **CLI Docs & Agent Skill Parity:**
  - Regenerate the auto-generated CLI Reference docs and update `skills/chipcutter-cli/` covering `inspect --topology`, extended `measure` modes (`--edge`, `--vertex`, `--setup-clearances`, `--simulated-stock`), `op inspect-toolpath`, `sketch inspect`, and `tools inspect`.
  - Add CLI integration tests covering every new subcommand/flag in both `--json` and human-readable text output, plus single-fault negative exit-code tests.

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cli --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
wc -l crates/chip-cli/src/commands/sketch/*.rs crates/chip-cli/src/commands/validate_sim_build.rs crates/chip-cli/src/commands/measure.rs crates/chip-cli/src/commands/op.rs
```
