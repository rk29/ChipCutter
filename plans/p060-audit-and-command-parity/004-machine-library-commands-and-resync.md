[Phase 60 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p60-m4 — Machine Setup Library Commands, Load-Time Drift Prompt, & Parity Scenarios

**Wave:** 4 *(Sequential architecture & behavioral verification milestone — lands after `p60-m3` so all Phase 60 capabilities are tested end-to-end across all 4 drivers before `p60-m5`'s global rename and convergence gate)*
**Branch / Worktree:** `phase-60-m4` / `../ChipCutter-wt-p60-m4`

---

## 1. Bottom Line & Goal

Treat **machine setup** (the user/global tool library in `chip-tools`, user machine definitions in `chip-machines`, and user post-processor profiles in `chip-post`) as its own first-class command-driven entity—separate from `ProjectCommand`—enforcing built-in read-only protection, validation, and atomic disk persistence uniformly across GUI, CLI, and MCP. Preserve self-contained project-local tool/machine copies via `ProjectCommand`, add pure load-time drift detection (`detect_machine_library_drift`) with an explicit Desktop GUI `ModalShell` re-sync-or-retain prompt and non-destructive CLI/MCP drift reporting, and promote all new Phase 60 parity BDD scenarios strictly in new `.feature` files (zero edits to pre-existing `.feature` files).

---

## 2. Scope & File Ownership

### 2.1 Typed Machine Setup & Global Library Commands (`chip-tools`, `chip-machines`, `chip-post`)
Keep `ProjectCommand` strictly scoped to a single `ProjectDocument`, and introduce dedicated library command types and executors inside their owning domain crates:

| Crate & Module | New Command & Session Surface | Enforced Invariants |
| :--- | :--- | :--- |
| **`crates/chip-tools/src/commands.rs`** *(wired in `lib.rs`, reusing `storage.rs`)* | `ToolLibraryCommand` (`UpsertTool`, `DeleteTool`, `RenameTool`, `UpsertMaterialPreset`, `DeleteMaterialPreset`, `ImportTools`, `CloneBuiltinTool`), `ToolLibrarySession`, `ToolLibraryOutcome`, `ToolLibraryError` | Rejects mutating or deleting built-in tool IDs (`builtin_global_tool_ids` / caller-supplied built-in set); validates cutter geometry, positive dimensions, and preset parameters before mutating; sorts deterministically; persists user global library atomically (`save_user_global_tool_library_to` / `save_user_global_tool_library`) when backed by a storage path (in-memory mode supported for headless/tests). |
| **`crates/chip-machines/src/commands.rs`** *(wired in `lib.rs`, reusing `machine.rs` & `catalog.rs`)* | `MachineLibraryCommand` (`SaveUserMachine`, `CloneMachine`, `DeleteUserMachine`, `ImportMachine`, `UpdatePreferredTools`), `MachineLibrarySession`, `MachineLibraryOutcome`, `MachineLibraryError` | Rejects overwriting or deleting built-in machine IDs (`is_builtin_machine_id`); calls `MachineDefinition::validate()` + `validate_machine_id()` pre-mutation; allocates unique custom IDs (`allocate_unique_custom_machine_id`); persists via `save_user_machine_in` / `delete_user_machine_in`. |
| **`crates/chip-post/src/commands.rs`** *(wired in `lib.rs`, reusing `profile.rs`)* | `PostProfileCommand` (`SaveUserPostProfile`, `ClonePostProfile`, `DeleteUserPostProfile`), `PostProfileSession`, `PostProfileOutcome`, `PostProfileError` | Rejects overwriting or deleting built-in post-processor profiles; validates profile IDs and arc/dialect parameters pre-mutation; persists via `save_user_post_profile_in` / `delete_user_post_profile_in`. |

### 2.2 Front-End Adoption Across GUI, CLI, & MCP
Replace all direct global-library/machine/post mutations across the three front-ends with the typed library sessions above (zero direct `user_global_tools.tools.push(...)`, `save_user_machine(...)`, or `save_user_post_profile(...)` bypasses outside the library command modules):

- **Desktop GUI (`crates/chip-gui/src/`):**
  - `app/mod.rs` (`L541-544, 605-642, 745-768, 1510-1554`): back `user_global_tools` / `global_tool_catalog` / `global_tools` and `machines` with `ToolLibrarySession` and `MachineLibrarySession` (plus `PostProfileSession` for user post profiles), rebuilding `global_tool_catalog` (`chip_machines::build_global_tool_catalog`) automatically after every executed library command.
  - `app/modals.rs` (`L243-251, 367-416`), `panels/tool_library/mod.rs` (`L971`), `panels/machine_manager.rs`, `panels/post_profile_inspector.rs`, and `app/headless_api/{profiles_tools.rs:86-113,453-484, ui_drive.rs:835}`: route all user global tool, machine profile, and post profile edits through `ToolLibraryCommand`, `MachineLibraryCommand`, and `PostProfileCommand` (retiring `ChipCutterApp::global_tools_mut()`).
  - Keep `app/headless_api/` tests clean and isolated from `$HOME` by constructing in-memory or temp-dir-backed library sessions during headless/self-test runs.
- **CLI (`crates/chip-cli/src/commands/`):**
  - `commands/tools/{catalog.rs:20, crud.rs, geometry.rs, presets.rs, import_calc.rs}`: route `ToolStore::Global` mutations through `ToolLibrarySession::execute` (while `ToolStore::Project` continues routing through `ProjectSession::execute`).
  - `commands/machines.rs` (`554` LOC) & `commands/posts.rs` (`584` LOC): route machine and post-profile CRUD (`clone`, `create`/`save`, `delete`, `import`) through `MachineLibrarySession::execute` and `PostProfileSession::execute`.
- **MCP (`crates/chip-mcp/src/executor/tools_profiles.rs`):**
  - Route global-scope actions in `tool_tools_manage` (`L102`), `tool_machines_manage` (`L1488`), and `tool_posts_manage` (`L1622`) through `ToolLibrarySession`, `MachineLibrarySession`, and `PostProfileSession` (preserving locked `56` core / `65` GUI tool counts).
- **Static Encapsulation Guard Extension (`crates/chip-project/tests/command_encapsulation_guard.rs`):**
  - Add a guard asserting zero production front-end calls (`chip-gui`, `chip-cli`, `chip-mcp`) to raw disk writers (`save_user_global_tool_library*`, `save_user_machine*`, `delete_user_machine*`, `save_user_post_profile*`, `delete_user_post_profile*`) or `global_tools_mut()` outside the owning library command modules.

### 2.3 Project Copy Semantics, Load-Time Drift Detection, & Explicit Re-Sync Prompt
- **Pure Drift Detection (`crates/chip-project/src/library_drift.rs`, re-exported from `lib.rs`):**
  - Add `pub fn detect_machine_library_drift(doc: &ProjectDocument, global_tools: &ToolLibrary, active_machine: Option<&MachineDefinition>) -> MachineLibraryDriftReport` returning structured, serializable diffs (`MachineLibraryDriftReport`, `ToolDriftEntry`, `MachineFieldDriftEntry`):
    - **Tool drift:** For every project tool in `doc.tools` whose `ToolId` exists in `global_tools`, compare geometry, flute/holder dimensions, and cutting presets (using canonical float tolerance `1e-6`), listing changed fields (ignoring project-only custom tools not present in `global_tools`).
    - **Machine drift:** When `doc.machine_id` resolves to `active_machine`, compare project-local machine-derived settings (e.g., active default post profile, rotary availability/chuck limits, or spindle/travel snapshot fields stored on the project) against `active_machine`, recording human-readable `field`, `project_value`, and `machine_value`.
    - Helper `is_empty(&self) -> bool` returns `true` when loaded project values match the current machine/global setup.
- **Desktop GUI Load-Time Prompt (`crates/chip-gui/src/app/loader/mod.rs` & `app/modals.rs`):**
  - On project open (`open_project_file` / `app/loader/mod.rs`, excluding built-in starter samples unless explicitly desired or when drift is empty), run `detect_machine_library_drift(tab.doc(), &self.global_tools, active_machine)`.
  - If `!report.is_empty()`, store the pending `MachineLibraryDriftPrompt` on `self.modals` and render a `ModalShell` confirmation dialog listing the differing tools and machine fields with two explicit choices:
    1. **`Re-Sync from Machine Setup`:** Executes `ProjectCommand::SyncProjectTools { tools, overwrite_existing: true }` (plus machine-field sync via `ProjectCommand::UpdateProjectProperties` / `SwapProjectMachine` if machine fields differ), recording an atomic Undo entry and dirtying affected operations, V-Carve clearing tools, Rest Machining dependents, and carryover setups.
    2. **`Keep Project Values`:** Closes the modal and leaves the loaded project document completely untouched (`undo_len() == 0`, project not marked dirty).
  - Add headless API inspection/action helpers (`pending_machine_drift_prompt()`, `confirm_machine_drift_resync()`, `keep_project_values_on_drift()`) so `GuiDriver` drives the real `ModalShell` buttons end-to-end.
- **CLI & MCP Non-Destructive Behavior (`crates/chip-cli/src/commands/{inspect.rs, validate_sim_build.rs}`, `crates/chip-mcp/src/executor/`):**
  - Never silently overwrite loaded project values on open, inspect, validate, generate, or build.
  - Surface `machine_library_drift: Option<MachineLibraryDriftReport>` (or advisory warning entries) during project inspection / validation when drift is detected, leaving re-sync strictly opt-in via explicit sync commands.

### 2.4 Incoming Phase 60 Parity BDD Scenarios (New `.feature` Files Only + Negative-Assertion Tests)
Author, wire, and pass new contextual `kebab-case` BDD scenarios strictly in **new** `.feature` files (zero edits to any of the `162` pre-existing `.feature` files), backed by deterministic negative-assertion unit tests in `crates/chip-bdd/src/negative_tests/command_and_dto_parity.rs` (wired into `crates/chip-bdd/src/lib.rs` ahead of `p60-m5`'s consolidation):

| New Feature File | Verified Capabilities |
| :--- | :--- |
| `behavior/automation/cli_command_completeness_parity.feature` | All `18` new CLI commands (`workholding {edit, duplicate, reorder, set-auto-avoid, remove --hardware-id, edit-pin, edit-plate-clamp}`, `op {set-tabs, materialize-preset}`, `keepout {promote, detach, reorder}`, `sketch {remove, duplicate, reorder, edit, duplicate-entity}`, `project edit-model`) + single-fault negative rejections. |
| `behavior/automation/mcp_fixture_update_and_carryover_build.feature` | MCP `workholding_add(action="update")` (`ProjectCommand::UpdateFixture`), MCP `build_gcode` running `TriDexel` multi-setup carryover chain (`carryover_from_setup_id`) with custom-post provenance warnings, `ImportedModel` `1.0 mm` canonical clearance, and `advisor_check` `setup`/`op` filtering. |
| `behavior/project/cross_surface_report_dto_and_advisor_parity.feature` | CLI `advisor fix --op` applying only Critical fixes without `--all` and Warning/Info fixes with `--all` (matching MCP/GUI/InProcess); identical canonical JSON schemas (`GenerateReportJson`, `ClExportBundle`, `BuildSummaryJson`, `AdvisorFixReportJson`, `VerifyGcodeReportJson`, `ProjectSimReportJson`, including Embedded GUI MCP `simulate(all_setups=false)` full metrics & `ActiveSimBackendInfo.adapter_name`); GUI backplot `sim_error` tally; GUI `Validate Project Invariants` active-machine/multi-part check; GUI `Export All Setups…` simulation safety gate (block critical error / warn unverified + override). |
| `behavior/project/machine_library_commands_and_resync.feature` | Typed global tool library, user machine profile, and user post profile commands across GUI/CLI/MCP (rejecting built-in read-only edits cleanly); project-local copy isolation after editing global tools; load-time drift detection triggering Desktop GUI `ModalShell` prompt with both **`Re-Sync from Machine Setup`** (updating project values with atomic Undo & dirtying) and **`Keep Project Values`** (leaving project untouched), plus non-destructive CLI/MCP drift reporting. |

---

## 3. Invariants

- **Zero edits to any of the `162` pre-existing `.feature` files** (`git diff behavior/` shows strictly the new Phase 60 `.feature` files).
- **Zero silent overwrites** of loaded project values across GUI, CLI, and MCP.
- **Built-in read-only protection preserved** across all built-in tools, machines, and post-processor profiles.
- **Exact MCP tool counts preserved:** `56` core / `65` GUI tools.
- **`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `0` `honesty_guards` allowlists**, and every modified `.rs` file `<= 2,500` LOC (split `machine_manager.rs` `2,197` LOC if changes would push it above `2,250` LOC).

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-tools -p chip-machines -p chip-post -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli -p chip-mcp -p chip-gui -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
```
