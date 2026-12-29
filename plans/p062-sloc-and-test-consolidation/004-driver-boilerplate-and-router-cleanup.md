[Phase 62 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p62-m4 — BDD Driver Boilerplate & Cross-Driver Router Cleanup

**Wave:** 4 *(Sequential `chip-bdd` driver milestone — runs after `p62-m3` lands on `main`)*
**Branch / Worktree:** `phase-62-m4` / `../ChipCutter-wt-p62-m4`

---

## 1. Bottom Line & Goal

Remove **`-12,000` to `-24,000` net Rust LOC** across `crates/chip-bdd/src/driver/` (`81,797` LOC, `146` files) and `crates/chip-bdd/src/workflows/` (`3,489` LOC) with **zero `.feature` edits** by deduplicating CLI arg/workspace boilerplate, MCP session/fault-probe loops, InProcess single-surface router variants (`99` `not_applicable` arms), and GUI modal/frame/scene-install helpers—while strictly preserving `zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`, and `0 / 0 / 0 / 0` direct sites (`100.0%`) in `scripts/command_burndown.py`.

---

## 2. Scope & File Ownership

**Owned Scope:** `crates/chip-bdd/src/driver/**`, `crates/chip-bdd/src/workflows/**`, affected callers in `crates/chip-bdd/src/steps/**`, and `scripts/command_burndown.py` (only if `ProjectCommand::` / `.query_*(` helpers move into `workflows/`).

### 2.1 `CliDriver` Deduplication (`crates/chip-bdd/src/driver/cli/`, `21,118` LOC -> `-4,000` to `-7,500` LOC)
- **Baseline:** `303` multi-line `vec![String::from(...), ...]` arg arrays (`3,628` LOC), `5` duplicate local `fn svec`, `3` duplicate workspace materializers, and `159` repeated `reload_project` blocks across `driver/cli/`.
- **Consolidation levers:**
  1. Introduce `cli_args![...]` macro in `driver/cli/mod.rs` converting mixed `&str`, `String`, and `Display` tokens into `Vec<String>` in 1 line, and delete all `5` duplicate `fn svec` helpers.
  2. Add unified `CliDriver::with_project_workspace(...)` consolidating the `3` duplicate workspace materializers and the `159` save -> invoke CLI -> `reload_project` boilerplate sequences.
  3. Replace repetitive human-text + `--json` invocation pairs across `driver/cli/command_coverage/` and `driver/cli/parity_surface.rs` (`1,921` LOC) with table-driven human/JSON pair helpers.

### 2.2 `McpDriver` Deduplication (`crates/chip-bdd/src/driver/mcp/`, `15,155` LOC -> `-2,500` to `-5,000` LOC)
- **Baseline:** Near-verbatim workspace setup in `driver/mcp/full_surface.rs:32` (`prepare_surface_workspace`) vs. `driver/mcp/edge_coverage.rs:29` (`prepare_r1_workspace`), plus `416` repeated session-setup / JSON-arg-building / project-reload blocks.
- **Consolidation levers:**
  1. Unify `prepare_surface_workspace` and `prepare_r1_workspace` into a single `McpDriver::with_surface_session(...)` helper in `driver/mcp/mod.rs`.
  2. Extract shared JSON-RPC mutation, fault-probe, and reload combinators across `driver/mcp/` (`full_surface.rs`, `edge_coverage.rs`, and `*_ops.rs`), reusing `driver/json_dto_shared.rs` and `driver/mcp_shared.rs`.

### 2.3 `InProcessDriver` & Cross-Driver Router Cleanup (`driver/in_process/` `9,814` LOC + `*_types.rs` `5,704` LOC -> `-2,500` to `-6,000` LOC)
- **Baseline:** `99` `not_applicable(` arms across the 4 drivers caused by single-surface variants placed onto 4-way enums (for example, `19/27` variants of `SurfaceCommandParityRequest` are single-surface, and `LibrarySeedDriftedProject` executes identical logic across all 4 drivers), plus duplicated `open_*_session` / `exec_*_cmd` fault-probe blocks in `driver/in_process/`.
- **Consolidation levers:**
  1. Extract `InProcessDriver::{exec_session_cmd, probe_session_fault}` to collapse duplicated session/fault-probe loops.
  2. Move single-surface request variants off 4-way `BddDriver` enums onto their single owning surface driver (eliminating the `99` `not_applicable(` arms and shrinking `*_types.rs` DTOs).
  3. Move driver-identical pure-data helpers (such as `LibrarySeedDriftedProject`) out of the 4 duplicated `*_ops.rs` files into `crates/chip-bdd/src/workflows/`.
- **`command_burndown.py` Alignment Rule:**
  - `scripts/command_burndown.py` scans `crates/chip-bdd/src/{steps,driver}/`. Either keep `ProjectCommand::` / `.query_*(` calls inside `driver/in_process/` or add `crates/chip-bdd/src/workflows/` to `SURFACE_CONFIG["bdd"]["prefixes"]` so `update_progression.py --check-command-burndown` stays at `0 / 0 / 0 / 0` direct sites (`100.0%`).

### 2.4 `GuiDriver` Helper Extraction (`crates/chip-bdd/src/driver/gui/`, `25,009` LOC -> `-3,000` to `-5,500` LOC)
- **Baseline:** `7×` duplicated `ensure_*_scene_installed`, `86` `render_headless_modals_frame`, `70` `pump_checked_frame`, `65` `click_rendered_label`, `39` `install_headless_project_only`, and `20` `assert_modal_stability_and_ascii_glyphs` call patterns across `driver/gui/` (including `gui/shell_panels_coverage/` `6,281` LOC and `gui/inspector_coverage/` `5,983` LOC).
- **Consolidation levers:**
  1. Extract `UiDriver` and `ModalDriver` helper abstractions (e.g., `driver/gui/ui_driver.rs`) consolidating the `7×` scene-install helpers, modal render/stability/ASCII-glyph checks, frame pumping, and table-driven combo/label clicks.
  2. **Strict Guardrail Preservation:**
     - Never introduce `ProjectCommand::` or `execute_command` calls outside `driver/gui/precondition_seeders.rs` (`zero_gui_driver_when_project_command_shortcuts` at `honesty_guards/main.rs:523` MUST stay PASS with `0` allowlists).
     - Keep `driver_call_fanout_ceiling <= 5` (`honesty_guards/driver_fanout.rs:13`) at `0` allowlists—do not merge independent step invocations into high-fanout mega-dispatchers.

---

## 3. Invariants

- **Zero tests, scenarios, or assertions removed:** All unit tests, negative-assertion tests, and all `1,651` Active BDD scenarios (`4,772/4,772` per seed) continue to execute and pass.
- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **`honesty_guards` (`19/19`) passes at `0` allowlists** (`zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`, `MAX_TOTAL_TRY_FNS == 2`).
- **`command_encapsulation_guard` (`7/7`) and `scripts/update_progression.py --check-command-burndown` pass at `0 / 0 / 0 / 0` direct sites (`100.0%`).**
- **Full 4-driver parity preserved (`4,772/4,772` per seed, `0` `Not Yet Supported`).**
- **Zero `.rs` files `> 2,500` LOC.**

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
python3 scripts/update_progression.py --check-command-burndown
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
git diff --stat behavior/
```
