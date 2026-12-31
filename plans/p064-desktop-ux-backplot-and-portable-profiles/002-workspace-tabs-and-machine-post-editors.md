[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m2 — Unified 4-Kind `WorkspaceTab` Shell & First-Class Machine/Post Document Tabs

**Wave:** 2 *(Sequential — runs after `p64-m1` lands on the Phase 64 branch)*
**Branch / Worktree:** `phase-64-m2` / `../ChipCutter-wt-p64-m2`

---

## 1. Bottom Line & Goal

Evolve ChipCutter's desktop shell from single-kind `ProjectTab` tabs to a unified **4-kind `WorkspaceTab` document architecture** (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`), replace the Machine Manager and Post-Processor modal dialogs with first-class document tabs featuring a collapsible read-only Library sidebar, copy-on-write built-in auto-forking on first edit, standard `Ctrl+S` / `Save As...` / `Open` / `Open Recent` / per-tab Undo/Redo / dirty-close workflows, Preamble/Postamble G-code editing with post-switch divergence confirmation, and explicit unambiguous preset-versus-file source selectors and badges — keeping every `.rs` file strictly `< 2,500` LOC and executing the `9` user-approved modal-to-editor-tab scenario prose updates.

---

## 2. Architecture & Design Invariants

### 2.1 Unified 4-Kind `WorkspaceTab` Shell (`crates/chip-gui/src/app/tabs.rs`, `tab_bar.rs`, `machine_post_tabs.rs`)
Evolve `TabManager::tabs` from `Vec<ProjectTab>` to `Vec<WorkspaceTab>`:

```rust
pub struct WorkspaceTab {
    pub id: TabId,
    pub content: TabContent,
}

pub enum TabContent {
    CamProject(Box<ProjectTab>),
    GCodeBackplot(Box<BackplotTab>),          // Full workspace wired in p64-m3
    MachineDefinition(Box<MachineEditorTab>),
    PostProfile(Box<PostEditorTab>),
}
```

- **Uniform Tab Bar & Lifecycle:**
  - Distinct ASCII/vector document kind badges (`[M]` for Machine Definition, `[P]` for Post-Processor, `[NC]` for G-Code Backplot, zero exotic Unicode glyphs), `*` dirty indicator, `x`/middle-click/`Ctrl+W` close, and unified `PendingCloseAction` save/discard/cancel queue on individual tab close, `Close All Tabs`, and application quit.
  - `File -> Open...`, drag-and-drop, and `Open Recent` support all five workspace file formats (`.chip.toml`, `.chipz`, `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc`, `.machine.toml`, `.post.toml`) with duplicate-path canonical tab focusing.
  - `Ctrl+S` (`Save`), `Ctrl+Shift+S` (`Save As...`), and per-tab `Ctrl+Z` / `Ctrl+Y` Undo/Redo operate cleanly on the active document tab regardless of kind.
- **Proactive File-Size Modularization (`< 2,500` LOC Ceiling):**
  - Because `crates/chip-gui/src/app/mod.rs` (`2,201` LOC), `app/tabs.rs` (`1,815` LOC), and `app/pane_behavior.rs` (`1,953` LOC) sit near the `2,500` LOC ceiling, extract Machine/Post tab state, Undo stacks, and CentralPanel rendering into dedicated modules (`crates/chip-gui/src/app/machine_post_tabs.rs` and modularized `crates/chip-gui/src/panels/machine_manager/` + `crates/chip-gui/src/panels/post_editor/`).

### 2.2 Single-Document Tabs + Collapsible Read-Only Library Sidebar + Copy-on-Write Auto-Fork
- **1 Tab = 1 Document:** Each Machine Definition tab edits one `MachineDefinition`; each Post-Processor tab edits one `PostProfile`.
- **Collapsible Read-Only Library Sidebar:** Both tab editors include a compact collapsible sidebar listing built-in and OS user-library presets with live search. Clicking any other preset opens (or focuses) that preset in its own document tab so `*` dirty state, `Ctrl+S`, and file paths stay 100% unambiguous.
- **Copy-on-Write Built-In Auto-Fork (Zero Forced Clone Ceremony):**
  - Built-in machines and built-in post-processors remain strictly read-only (`is_builtin_machine_id` / `is_builtin_post_id` invariants enforced at the command boundary).
  - Opening any built-in preset displays editable controls beneath a clear banner: `"Built-in preset (read-only) — your first edit forks a custom copy."`
  - On the **first edit** to any field on a built-in tab, the tab automatically forks in-tab into an unsaved dirty (`*`) custom copy (`id` allocated uniquely via `allocate_unique_custom_*_id`, `name = "{name} (Custom)"`, `is_builtin = false`, `file_path = None`, original built-in untouched and read-only).
  - Saving (`Ctrl+S` / `Save As...`) executes `MachineLibraryCommand::{SaveUserMachine, SaveMachineToFile}` or `PostProfileCommand::{SaveUserPostProfile, SavePostProfileToFile}` to write either into the OS user library (`<config>/machines/` or `<config>/posts/`) or into any portable shop/project directory, immediately refreshing open CAM project catalogs and G-code previews and clearing the `*` dirty marker.
- **Zero Modal Dialogs for Machine / Post Editing:** Route `Setup -> Machine Manager...`, `Post -> Post Profile Inspector...`, `File -> New Machine Definition`, `File -> New Post-Processor`, `File -> Open...`, and Setup/Project Inspector links directly to opening or focusing the corresponding `WorkspaceTab` in `CentralPanel`.

### 2.3 Preamble/Postamble Editor, Divergence Modal, & Unambiguous Source Selectors
- **Preamble & Postamble Section in Machine Definition Tabs:**
  - Displays effective Preamble and Postamble G-code lines with an explicit status badge (`[Inherited from <post>]` vs. `[Custom Override]`), direct multi-line G-code editing (auto-forking built-ins on first edit), ASCII control-character validation, and a one-click **`Reset to Post Default`** button.
- **Post-Switch Divergence Confirmation Modal:**
  - When changing a machine's default post-processor (3-axis or 4-axis), call `chip_project::detect_machine_post_preamble_divergence`:
    - If uncustomized: update the linked post-processor directly and refresh the inherited preamble/postamble preview.
    - If customized/divergent: open a bounded `ModalShell` confirmation dialog showing current custom vs. new post-processor lines with three explicit actions: **`Overwrite with New Post G-Code`**, **`Keep Custom G-Code`**, and **`Cancel`**.
- **Unambiguous Preset-ID vs. External File Controls (Machine Tab, Setup Inspector, Project Properties):**
  - Display distinct source badges (`[Built-in Preset]` / `[Library Preset]` vs. `[External File: <rel-path>]`) and explicit **`Select Preset...`** vs. **`Link .post.toml File...`** / **`Link .machine.toml File...`** selectors.
  - Selecting a preset sets `PresetId(...)` and clears any external file variant; linking an external file sets `File(...)` and clears any preset-ID variant (guaranteeing zero ambiguous TOML output).

### 2.4 User-Approved Contract Updates on Existing Scenarios
Apply the user-approved prose update (`"dialog"` / `"modal"` -> `"editor tab"`) across strictly the `9` pre-existing scenarios in `2` `.feature` files (preserving every behavioral assertion, read-only guard, clone/edit/delete outcome, and `<= 1 px` 10-frame stability check):
- [`behavior/gui/inspectors_and_modals.feature`](../../behavior/gui/inspectors_and_modals.feature#L144-L208) (`8` scenarios)
- [`behavior/gui/desktop_camera_navigation_and_panels.feature`](../../behavior/gui/desktop_camera_navigation_and_panels.feature#L129-L133) (`1` scenario)

Update `GuiDriver` step bindings in `crates/chip-bdd/src/driver/gui/` to drive the real `egui` document tab widgets via `UiDriver` (zero `When`-action `ProjectCommand` shortcuts).

---

## 3. Crate & File Ownership

- `crates/chip-gui/src/app/{mod.rs, tabs.rs, tab_bar.rs, machine_post_tabs.rs, menus.rs, toolbar.rs, status_bar.rs, shortcuts.rs, modals.rs, pane_behavior.rs, commands.rs, loader/}`
- `crates/chip-gui/src/panels/{machine_manager/, post_profile_inspector.rs, setup_inspector/, project_properties.rs}`
- `crates/chip-gui/src/widgets/{pills.rs, status.rs}`
- `behavior/gui/machine_and_post_editor_tabs.feature`
- `behavior/gui/inspectors_and_modals.feature` *(strictly `L144-208` approved wording update)*
- `behavior/gui/desktop_camera_navigation_and_panels.feature` *(strictly `L129-133` approved wording update)*
- `crates/chip-bdd/src/{driver/gui/, steps/, negative_tests/}`

---

## 4. Incoming `@ignore` BDD Scenarios Untagged by `p64-m2`

All `11` scenarios (`22` expanded rows) in [`behavior/gui/machine_and_post_editor_tabs.feature`](../../behavior/gui/machine_and_post_editor_tabs.feature):

1. `Opening a built-in <profile_kind> preset opens a read-only document tab with a collapsible library sidebar` (`machine-definition`, `post-processor`)
2. `First edit on a built-in <profile_kind> document tab forks an unsaved custom copy without altering the built-in preset` (`machine-definition`, `post-processor`)
3. `Saving a forked <profile_kind> document tab to a portable file clears the dirty marker and records the file path` (`machine-definition`, `post-processor`)
4. `Opening a saved portable <profile_kind> file loads it directly into a clean document tab` (`machine-definition`, `post-processor`)
5. `Closing an unsaved <profile_kind> document tab with <choice> action follows the unified dirty prompt` (`machine-definition` × `{cancel, discard}`, `post-processor` × `{cancel, discard}`)
6. `Undoing an edit inside a machine definition document tab reverts the modified parameter`
7. `Editing preamble and postamble inside a machine definition document tab marks the tab dirty and updates the custom badge`
8. `Resetting customized preamble and postamble inside a machine definition document tab restores the inherited post-processor lines`
9. `Switching post-processor on a machine tab with customized preamble and choosing <modal_action> resolves the divergence modal` (`overwrite-with-new-post`, `keep-custom-gcode`, `cancel`)
10. `Selecting <source_mode> post-processor reference source in a machine definition tab updates the source badge and clears the opposite variant` (`library-preset`, `external-file`)
11. `Machine and post-processor document tabs render tab badges within 1 px drift and zero exotic glyphs in <theme> theme` (`light`, `dark`)

Back every new `Then` verifier with deterministic negative unit tests (`assert_rejects_mutations!`) in `crates/chip-bdd/src/negative_tests/machine_post_editor_tabs.rs`.

---

## 5. Verification Commands

```bash
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver gui --filter "machine_and_post_editor_tabs|inspectors_and_modals|desktop_camera_navigation_and_panels|tabbed_multi_project_workspace" --fail-on-unsupported
```
