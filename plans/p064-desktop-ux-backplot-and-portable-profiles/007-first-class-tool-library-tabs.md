[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m7 — First-Class Tool Library `[T]` Document Tabs & Portable `.tools.toml` Support

**Wave:** 7 *(Sequential — Phase 64 Addendum Wave 2, runs after `p64-m6`)*
**Branch / Worktree:** `phase-64-m7` / `../ChipCutter-wt-p64-m7`

---

## 1. Bottom Line & Goal

Elevate the Tool Library out of its `ModalShell` dialog (`chipcutter_tool_library_modal`) into a first-class **`[T]` Tool Library document tab** inside a unified **5-kind `WorkspaceTab` architecture** (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`, `ToolLibrary`), backed by typed `ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}` commands and optional portable `ProjectDocument::tools_file` references with lossless `.chipz` archiving (`tools/*.tools.toml`) — placing all `ToolLibraryTab` state and handlers in a dedicated `crates/chip-gui/src/app/tool_library_tab.rs` module so `app/tabs.rs` (`2,161` LOC) and `panels/tool_library/mod.rs` (`1,327` LOC) stay strictly `< 2,500` LOC and command encapsulation remains `0 / 0 / 0 / 0`.

---

## 2. Architecture & Design Invariants

### 2.1 Typed File Commands & Portable `.tools.toml` Support (`chip-tools`, `chip-project`, `chip-cli`, `chip-mcp`)
- **Typed `ToolLibraryCommand` Extensions (`crates/chip-tools/src/commands.rs`):**
  - Add `ToolLibraryCommand::SaveToolLibraryToFile { path: PathBuf, ... }` and `ToolLibraryCommand::LoadToolLibraryFromFile { path: PathBuf }` with atomic writes, strict validation, and compiled-in starter tool read-only enforcement.
  - Maintain **`0 / 0 / 0 / 0`** direct-mutation sites in `command_encapsulation_guard` and `scripts/command_burndown.py`.
- **Optional Portable `ProjectDocument::tools_file: Option<String>` (`crates/chip-project/`):**
  - Store relative `.tools.toml` links cleanly alongside existing embedded `ProjectDocument::tools: Vec<Tool>` (`skip_serializing_if = "Option::is_none"`), keeping all existing `schema_version = 1/2/3` `.chip.toml` projects and `21 / 21` golden G-code tests 100% lossless and backward-compatible.
  - Validate `tools_file` against unsafe parent-directory traversal (`..`) and absolute path escape outside permitted project bases, normalizing relative paths cleanly on project `Save As...`.
  - Extend `.chipz` packing and unpacking to embed linked external `.tools.toml` files under `tools/<name>.tools.toml` with zip-slip protection and lossless isolated-workstation resolution.
  - Provide CLI and MCP parity for resolving, inspecting, and validating portable `.tools.toml` links where applicable (keeping `cli_docs_parity` and `cli_skill_parity` green).

### 2.2 Unified 5-Kind `WorkspaceTab` & Dedicated `tool_library_tab.rs` Module (`crates/chip-gui/src/app/tool_library_tab.rs`)
- **Strict `< 2,500` LOC Budget:**
  - Put all `ToolLibraryTab` state, Undo/Redo stack, copy-on-write fork logic, file save/load handlers, and `CentralPanel` dispatch into a dedicated **`crates/chip-gui/src/app/tool_library_tab.rs`** so `crates/chip-gui/src/app/tabs.rs` (`2,161` LOC) and `crates/chip-gui/src/panels/tool_library/mod.rs` (`1,327` LOC) stay well below the `2,500` LOC ceiling.
- **5-Kind `TabContent` & `[T]` Document Badge:**
  - Extend `TabContent` with `ToolLibrary(Box<ToolLibraryTab>)` rendered with a crisp ASCII `[T]` badge in `tab_bar.rs` (`<= 1.0 px` 10-frame height drift, zero exotic glyphs, Light and Dark WCAG-AA contrast), `*` dirty marker, `x`/middle-click/`Ctrl+W` close, and unified `PendingCloseAction` dirty close/quit save queue (`Save` / `Discard` / `Cancel`).
- **First-Class Tool Library Editing Lifecycle:**
  - **First-time `Save` -> `Save As (.tools.toml)`:** When a `[T]` tab has `file_path.is_none()` (new library or auto-forked from built-in starter tools), `Ctrl+S` and the tab `Save` button open `Save As...` defaulting to the active project folder (else OS user config directory), displaying the saved path clearly in the tab header/status bar (or `"Unsaved"` until saved).
  - **Copy-on-Write Built-In Auto-Fork:** Opening Built-In Starter Tools shows a read-only banner; the first edit forks in-tab into an unsaved dirty (`*`) custom library while built-in starter tools remain strictly read-only and unmodified.
  - **Per-Tab Undo/Redo:** Dedicated `Ctrl+Z` / `Ctrl+Y` stack inside `ToolLibraryTab` independent of open CAM project tabs.
  - **In-Tab Fusion 360 Import & Workspace File Integration:** Support Fusion 360 `.tools`/`.json` import directly inside `[T]` tabs, plus `File -> Open (Ctrl+O)`, drag-and-drop, and `Open Recent` for `.tools.toml` files (focusing an already-open tab on canonical path match).
- **Menu Submenu & All `9` Entry-Point Rewiring:**
  - Provide a `Tools` / `Edit -> Tool Library` submenu with `Project Tools`, `Global User Tools`, `Built-In Starter Tools`, `Load Tool Library File (.tools.toml)...`, and `New Tool Library`.
  - Migrate `ToolLibraryModalState` out of `ModalShell` (`chipcutter_tool_library_modal`) and rewire all `9` entry points cleanly: `menus.rs`, `toolbar.rs`, `commands.rs`, `pane_behavior.rs`, `tool_tab.rs`, `machine_post_tabs.rs`, `modals.rs`, `self_test.rs`, and `headless_api/`.

---

## 3. Scheduled Pre-Existing `.feature` Contract-Stability Update (Requires Explicit User Review & Approval Before Execution)

Per the contract-stability rule (`behavior/RULES.md`), migrating the Tool Library from a modal dialog into a first-class `[T]` document tab requires updating the wording from `"Tool Library dialog"` to `"Tool Library tab"` across **`20` existing scenarios in `4` pre-existing `.feature` files** (zero scenario removals; every behavioral assertion, cutter geometry check, preset check, Fusion import check, holder envelope check, and `<= 1.0 px` 10-frame layout stability check is preserved intact):

1. [`behavior/gui/inspectors_and_modals.feature`](../../behavior/gui/inspectors_and_modals.feature#L82-L141) — `8` scenarios (`Creating a custom cutter`, `Editing a custom cutter geometry`, `Adding a material cutting preset`, `Cloning a custom cutter`, `Deleting a cloned custom cutter`, `Importing a Fusion 360 tool library`, `Embedding a cutter`, and `Undoing a Tool Library project embed`).
2. [`behavior/gui/tool_library_and_browser_context_menus.feature`](../../behavior/gui/tool_library_and_browser_context_menus.feature#L4-L77) — `9` scenarios (`L7-L77`, plus Feature description line `L4`) covering cutter profile cycling, undercut starter templates, search filtering, machine scope switching, cloning, duplicating, and material preset editing.
3. [`behavior/gui/tapered_cutter_visuals_and_editors.feature`](../../behavior/gui/tapered_cutter_visuals_and_editors.feature#L7-L19) — `2` scenarios covering tapered ball-nose authoring and narrow engraving angle schematic/3D preview parity.
4. [`behavior/simulation/tool_holder_envelope_parity.feature`](../../behavior/simulation/tool_holder_envelope_parity.feature#L38-L45) — `1` scenario covering 3D cutter preview and 2D Tool Library schematic holder/stickout envelope parity.

All `4` pre-existing `.feature` files remain **untouched during planning** and will be updated strictly during `p64-m7` execution after explicit user approval. Update `GuiDriver` step bindings in `crates/chip-bdd/src/driver/gui/` to drive the rendered `[T]` tab controls via `UiDriver` (zero `When`-action `ProjectCommand` shortcuts).

---

## 4. Crate & File Ownership

- `crates/chip-tools/src/{commands.rs, storage.rs, lib.rs}`
- `crates/chip-project/src/{document.rs, archive.rs, commands/, validation.rs}`
- `crates/chip-cli/src/` & `crates/chip-mcp/src/` *(portable `tools_file` parity where applicable)*
- `crates/chip-gui/src/app/{tool_library_tab.rs, tabs.rs, tab_bar.rs, menus.rs, toolbar.rs, commands.rs, pane_behavior.rs, machine_post_tabs.rs, modals.rs, self_test.rs, headless_api/}`
- `crates/chip-gui/src/panels/{tool_library/, operation_inspector/tool_tab.rs}`
- `behavior/gui/tool_library_editor_tabs.feature`
- `behavior/gui/inspectors_and_modals.feature` *(strictly `L82-L141`, upon user approval)*
- `behavior/gui/tool_library_and_browser_context_menus.feature` *(strictly `L4`, `L7-L77`, upon user approval)*
- `behavior/gui/tapered_cutter_visuals_and_editors.feature` *(strictly `L7-L19`, upon user approval)*
- `behavior/simulation/tool_holder_envelope_parity.feature` *(strictly `L38-L45`, upon user approval)*
- `crates/chip-bdd/src/{driver/, steps/, negative_tests/}`

---

## 5. Incoming `@ignore` BDD Scenarios Untagged by `p64-m7`

All `12` scenarios (`18` expanded rows) in [`behavior/gui/tool_library_editor_tabs.feature`](../../behavior/gui/tool_library_editor_tabs.feature):

1. `Opening <library_source> tool library opens a first-class Tool Library document tab` (`project-tools`, `global-user-tools`, `builtin-starter`, `portable-tools-file`)
2. `First edit on a built-in starter tool library tab forks an unsaved custom copy without altering built-in tools`
3. `First-time Save on an unsaved tool library tab opens Save As and displays the saved file path`
4. `Opening a saved portable tool library file loads it directly into a clean document tab`
5. `Undoing an edit inside a tool library document tab reverts the modified cutter parameter`
6. `Closing an unsaved tool library document tab with <choice> action follows the unified dirty prompt` (`cancel`, `discard`, `save`)
7. `Importing a Fusion 360 tool library inside a Tool Library tab populates cutters and marks the tab dirty`
8. `Tool Library document tab badge renders within 1 px drift and zero exotic glyphs in <theme> theme` (`light`, `dark`)
9. `Loading a portable project directory linked to an external tool library file resolves its cutters`
10. `Rejecting a project tools_file reference with parent directory traversal`
11. `Packing a project with a linked external tool library embeds it under tools in a chipz archive`
12. `Unpacking a chipz archive with an external tool library preserves linked cutters in an isolated directory`

Back every new `Then` verifier with deterministic negative unit tests (`assert_rejects_mutations!`) in `crates/chip-bdd/src/negative_tests/tool_library_editor_tabs.rs`.

---

## 6. Verification Commands

```bash
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-tools -p chip-project -p chip-gui -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --filter "tool_library_editor_tabs|inspectors_and_modals|tool_library_and_browser_context_menus|tapered_cutter_visuals_and_editors|tool_holder_envelope_parity" --fail-on-unsupported
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
```
