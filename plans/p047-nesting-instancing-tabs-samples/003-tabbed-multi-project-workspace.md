# Milestone p47-m3 Implementation Plan — Multi-Project Tabbed Desktop Workspace & Zero-Tab Welcome View

## Goal

Upgrade the ChipCutter desktop application (`chip-gui`) from a single-document workspace with a floating Welcome dialog modal to a **multi-project tabbed desktop workspace with an embedded zero-tab Welcome View**. When the application launches without a file argument (or whenever the final open tab is closed), `tabs` is empty (`0` tabs, `active_tab_idx == None`) and the main window's central area directly renders the embedded **Welcome View**—completely eliminating the floating Welcome dialog modal. Opening any project, sample, CAD/mesh/vector import, pure-2D sketch job, G-code backplot, CLI file argument, or drag-and-drop creates the first `ProjectTab` (or opens an additional tab / focuses an already-open tab on duplicate canonical path). Each tab owns isolated document, CAD asset, undo history, selection, camera, toolpath cache, simulation, backplot, and background worker state, while GPU scene caches invalidate cleanly on tab switches via monotonic cross-tab revisions and embedded MCP jobs remain pinned to their originating `tab_id`. Because `crates/chip-gui/src/app/mod.rs` is already at `2,424` LOC, all tab data structures, lifecycle orchestration, and tab bar UI must be extracted into dedicated submodules (`tabs.rs` and `tab_bar.rs`) so `app/mod.rs` shrinks cleanly and remains well under the `2,500` LOC ceiling.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-47-m3` / `../ChipCutter-wt-p47-m3` (Wave 1 — 100% disjoint from `p47-m1` and `p47-m2`)
- **Crates & Files Owned:**
  - `crates/chip-gui/src/app/tabs.rs` (new module):
    - Define `TabId(pub u64)`, `ProjectTab`, `TabSessionState` (owning per-tab `project_file_path`, `bundle_extract_dir` with `Drop` cleanup, `clean_undo_len`, `last_disk_check`, `external_step_modified`, `last_reload_banner`, `last_reload_report`), `TabManager` (**`tabs: Vec<ProjectTab>` (may be empty, `0` tabs) + `active_tab_idx: Option<usize>`**, `next_tab_id: u64`, `global_cad_revision: u64`, `pending_close: Option<PendingCloseAction>`), and `PendingCloseAction` state machine (`CloseTab(TabId)`, `CloseOtherTabs(TabId)`, `CloseAllTabs`, `QuitApp`).
    - Provide clean ergonomic accessors (`active_tab() -> Option<&ProjectTab>`, `active_tab_mut() -> Option<&mut ProjectTab>`, `tab_by_id(id) -> Option<&ProjectTab>`, `tab_by_id_mut(id) -> Option<&mut ProjectTab>`, `is_welcome_view() -> bool`) and lifecycle operations (`switch_to_tab`, `open_new_blank_tab`, `open_or_focus_tab`, `close_tab`, `close_other_tabs`, `close_all_tabs`, dirty-state checks, monotonic global revision allocator shared across tabs).
  - `crates/chip-gui/src/app/tab_bar.rs` (new module):
    - Render a fixed-height (`28.0 px`, `.exact_size(28.0)`) top tab strip directly underneath `egui::Panel::top("chip_toolbar")` whenever `tabs.len() >= 1` (hidden when `tabs.is_empty()` so the embedded Welcome View occupies `egui::CentralPanel` cleanly without an empty tab strip).
    - Strictly zero exotic Unicode glyphs: use ASCII `*` (or painted accent dot via `egui::Painter`) for dirty indicator, procedural vector `IconKind::Plus` / ASCII `+` for New Tab, procedural `IconKind::Close` / ASCII `x` for per-tab Close, horizontal scroll for overflow, middle-click close, and right-click context menu (`Close`, `Close Others`, `Close All Tabs`).
  - `crates/chip-gui/src/panels/welcome_gallery.rs`:
    - Refactor the floating Welcome modal (`WelcomeModalState`, `show_welcome_modal`, `"Show Welcome overlay on bare startup"` checkbox, and `"Continue to Workspace"` / `"Dismiss"` modal button) into an embedded central-panel **`show_welcome_view(ui: &mut egui::Ui, prefs: &mut UserPreferences) -> Option<WelcomeGalleryAction>`** rendered directly in the main window whenever `tabs.is_empty()`.
    - Remove `WelcomeModalState` and `show_welcome_modal`; retain `SampleGalleryModalState` / `show_sample_gallery_modal` for the filterable Sample Projects Gallery modal.
  - `crates/chip-gui/src/prefs.rs` & `crates/chip-gui/src/panels/settings.rs`:
    - Remove the `"Show Welcome Gallery on startup"` preference checkbox from `settings.rs` since bare startup and zero-tab state always show the main-window Welcome View.
    - Keep `#[serde(default)]` backward-compatible deserialization of legacy `show_welcome_on_startup` in `prefs.rs` so existing `preferences.toml` / `prefs.toml` files load cleanly without error.
  - `crates/chip-gui/src/app/mod.rs` (currently `2,424` LOC — must **decrease** or stay strictly `<= 2,400` LOC):
    - Store `shared_gpu_ctx` (`Option<Arc<...>>`) on `ChipCutterApp` so newly created tabs initialize GPU-accelerated simulation cleanly without re-extracting `RenderState`.
    - Store `tab_manager: TabManager` (`tabs: Vec<ProjectTab>`, `active_tab_idx: Option<usize>`, `next_tab_id`, `global_cad_revision`, `pending_close: Option<PendingCloseAction>`).
    - Bare startup (no CLI file argument) starts with `tabs.is_empty()` (`active_tab_idx == None`), rendering `egui::CentralPanel::default()` with `show_welcome_view(ui, &mut self.session.prefs)` instead of `egui_tiles` CAM panes.
    - Opening any item (CLI file argument, New Project, Open Project/Bundle, Recent Project, Sample Project from Welcome View or Sample Gallery, Import STEP/Mesh/Vector, Start Pure-2D Sketch Job, Open G-Code Backplot, drag-and-drop) allocates the first `ProjectTab` (`tabs.len() == 1`, `active_tab_idx = Some(0)`) when `tabs.is_empty()`, or opens a new tab (or focuses the existing tab on duplicate canonical path) when tabs are already open.
    - Closing the final tab (or `Close All Tabs`) drops the last `ProjectTab` so `tabs.is_empty()` (`active_tab_idx = None`) and returns the main window to the Welcome View—never synthesizing an automatic blank `"Untitled Job"` tab.
    - Provide `ChipCutterApp::new_headless(&ctx)` compatibility ergonomics (see §4 below) so existing 240+ headless GUI tests stay clean and predictable.
    - Clean up all open tabs' `bundle_extract_dir` directories on `ChipCutterApp::drop` via `TabSessionState::drop`.
  - `crates/chip-gui/src/viewport/pipeline.rs`:
    - Add `ViewportRenderer::invalidate_scene_caches(&mut self)` (clearing cached CAD/stock/toolpath/fixture/sim GPU revision keys and transient highlight buffers) called whenever switching active tabs or transitioning to `0` tabs so stale geometry from Tab A can never flash or persist in Tab B.
  - `crates/chip-gui/src/app/loader/mod.rs`:
    - Update `poll_background_jobs(&mut self, egui_ctx: &egui::Context)` to iterate **all `ProjectTab`s in `tabs: Vec<ProjectTab>`** (active and inactive alike), polling `JobDispatcher`, `LoadJobResult`, `reach_job_rx`, and simulation workers cleanly without dropping results when a user switches tabs mid-generation or mid-load.
  - `crates/chip-gui/src/app/mcp_bridge/`:
    - Pin `tab_id: TabId` on `PendingMcpJob` (`jobs.rs`, `dispatch.rs`, `gui_tools.rs`). If the user switches tabs while an MCP `generate` or `simulate` job is running, complete the MCP response strictly against its pinned `tab_id` (or return a structured error if that tab was closed or if no tab is open for a project-scoped tool).
    - Expose open-tab and Welcome View state in both `gui_get_session_state` and `chipcutter://gui/state`: report `tabs: []`, `active_tab_id: null`, and `welcome_view: true` when `tabs.is_empty()`, and `tabs: [{ tab_id, title, path, dirty, active }]`, `active_tab_id: <id>`, `welcome_view: false` when one or more tabs are open.
  - `crates/chip-gui/src/app/{menus.rs, commands.rs, shortcuts.rs, modals.rs, self_test.rs}`:
    - Remove `modals.welcome` and the `"Welcome & Quick-Start…"` floating-modal entries from `File`/`Help` menus and Command Palette (`commands.rs`), replacing any obsolete `OpenWelcomeScreen` modal trigger cleanly (e.g., removing it or routing via `Close All Tabs` / `Sample Projects Gallery…`).
    - Disable/guard project-specific menu and toolbar actions (`Save`, `Save As`, `Close Tab`, `Close All Tabs`, `Undo`/`Redo`, `Generate`, `Simulate`, `Post G-Code`, viewport display toggles) cleanly whenever `tabs.is_empty()`, while keeping global actions (`New Project`/`New Tab`, `Open Project/Bundle`, `Import STEP/Mesh/Vector`, `Sample Projects Gallery`, `Tools`, `Machines`, `Settings`, `Command Palette`, `Shortcuts`, `About`, `Quit`, MCP toggle) active in the Welcome View.
    - Wire `File` menu entries (`New Tab`, `Close Tab`, `Close All Tabs`), Command Palette commands, and keyboard shortcuts (`Ctrl+T` new blank tab, `Ctrl+W` close active tab, `Ctrl+Tab` / `Ctrl+Shift+Tab` cycle tabs).
    - Render the unsaved-changes confirmation modal driven by `PendingCloseAction` (`Save`, `Discard`, `Cancel`, with sequential stepping across multiple dirty tabs for `Close All Tabs` and `QuitApp`).
    - Update `self_test.rs` (`CaptureModal::Welcome`) to capture the zero-tab main-window Welcome View directly instead of toggling a removed Welcome modal.
  - `crates/chip-gui/src/app/headless_api/` & `crates/chip-gui/tests/workspace_polish.rs`:
    - Remove `welcome_modal_mut()` / `modals.welcome` test helpers; expose clean inspection/action hooks for `p47-m6` GUI BDD steps (`is_welcome_view`, tab count, active tab ID/title/dirty state, Welcome View actions, tab bar click/new/close/close-all verification) and update `workspace_polish.rs` tests accordingly.
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - `crates/chip-gui/src/app/mod.rs` stays strictly `<= 2,500` LOC (target `<= 2,350` LOC after extraction).
  - Zero exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`) in tab bar, Welcome View, menus, or dirty-close modals.
  - `<= 1.0 px` 10-frame headless `egui` layout stability across both Dark and Light themes (Welcome View, tab bar height, and dirty-close modal rect never creep).
  - Zero orphaned temporary `.chipz` extraction directories (`TabSessionState::drop` cleans `bundle_extract_dir`).
  - Zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.

---

## Proposed Design

### 1. Zero-Tab `TabManager` & `ProjectTab` Isolation (`crates/chip-gui/src/app/tabs.rs`)

1. **Tab Container Invariant (`tabs: Vec<ProjectTab>` + `active_tab_idx: Option<usize>`):**
   - `tabs` may be **empty (`0` tabs)**, in which case `active_tab_idx == None` (`is_welcome_view() == true`).
   - Whenever `tabs` is non-empty (`tabs.len() >= 1`), `active_tab_idx` is guaranteed `Some(idx)` with `idx < tabs.len()`.
   - Ergonomic helpers on `ChipCutterApp` / `TabManager`:
     - `pub fn active_tab(&self) -> Option<&ProjectTab>`
     - `pub fn active_tab_mut(&mut self) -> Option<&mut ProjectTab>`
     - `pub fn active_tab_id(&self) -> Option<TabId>`
     - `pub fn is_welcome_view(&self) -> bool { self.tabs.is_empty() }`
   - Every panel, menu item, toolbar action, viewport pass, and shortcut handler that operates on a project explicitly handles `active_tab()` / `active_tab_mut()` returning `None` (disabling project-specific controls cleanly when in the Welcome View).
2. **Per-Tab Isolated State (`ProjectTab`):**
   - `id: TabId`
   - `project: ProjectDocument`
   - `history: UndoHistory`
   - `toolpath_cache: ToolpathCache`
   - `assets: CadAssetsState`
   - `selection: SelectionAndPickState`
   - `overlay_prefs: ViewportOverlayPrefs`
   - `camera: CadCamera`
   - `highlight: HighlightState`
   - `sim_panel: SimulationPanelState` (initialized with `shared_gpu_ctx.clone()`)
   - `gcode_panel: GCodePreviewPanelState`
   - `backplot: BackplotSessionState`
   - `workers: BackgroundWorkers`
   - `workspace_mode: WorkspaceMode`
   - `session: TabSessionState` (`project_file_path`, `bundle_extract_dir`, `clean_undo_len`, `last_disk_check`, `external_step_modified`, `last_reload_banner`, `last_reload_report`)
   - Shared across all tabs (global desktop state on `ChipCutterApp`): `theme`, `prefs`, `machines`, `user_global_tools`, `global_tool_catalog`, `global_tools`, `viewport_renderer`, `wgpu_render_state`, `shared_gpu_ctx`, `tree` (dock layout), `mcp` runtime, and `logs`.
3. **Monotonic Cross-Tab Revisions & GPU Cache Invalidation:**
   - Replace per-tab `assets.next_revision` starting at `1` with an app-wide monotonic `global_cad_revision: u64` allocator so two tabs can never collide on the same CAD or fixture revision ID.
   - On every `switch_to_tab(target_id)` (and whenever closing the final tab drops `active_tab_idx` to `None`):
     - Update `active_tab_idx`, call `viewport_renderer.invalidate_scene_caches()`, and clear transient `highlight` buffers so stale geometry from Tab A can never flash or persist in Tab B.
4. **First-Tab Creation on Open & Duplicate-Path Focus (Zero Blank-Tab Reuse Hacks):**
   - Startup with no CLI file argument starts with `0` tabs (`tabs.is_empty()`, `active_tab_idx == None`) and displays the embedded **Welcome View** directly in `egui::CentralPanel`.
   - Opening **anything** (New Project / `Ctrl+T`, Open Project/Bundle, Recent Project, Built-In Sample from Welcome View or Sample Gallery, Import STEP/Mesh/Vector, Start Pure-2D Sketch Job, Open G-Code Backplot, CLI file argument, or drag-and-drop):
     - If opening a path-backed file (project, bundle, or canonical sample path) that matches an already-open tab's canonical path, **focus that existing tab** instead of opening a duplicate.
     - Otherwise, allocate a new `ProjectTab`, push it onto `tabs`, set `active_tab_idx = Some(tabs.len() - 1)` (becoming the **first tab** `tabs.len() == 1`, `active_tab_idx = Some(0)` when launched from the Welcome View), invalidate GPU scene caches, and load into it.
5. **Safe Close & `Close All Tabs` State Machine (`PendingCloseAction`):**
   - `CloseTab(id)`: if clean, remove the tab immediately (if it was the final open tab, `tabs` becomes empty, `active_tab_idx = None`, GPU scene caches invalidate, and the main window displays the **Welcome View** again; otherwise focus the nearest remaining tab). If dirty, focus that tab, set `pending_close = Some(PendingCloseAction::CloseTab(id))`, and open the confirmation dialog (`Save`, `Discard`, `Cancel`).
   - `CloseOtherTabs(keep_id)`: queue all tabs except `keep_id`, closing clean tabs immediately and stepping through dirty tabs sequentially (`Save` / `Discard` / `Cancel`), keeping `keep_id` active.
   - `CloseAllTabs`: queue all open tab IDs in order; close clean tabs immediately, pause on the first dirty tab (switching to it so the user sees what they are deciding on), and advance through remaining tabs after `Save` or `Discard` (aborting cleanly on `Cancel`). Once all tabs have closed, `tabs.is_empty()` (`active_tab_idx = None`) and the main window displays the **Welcome View** again (no automatic blank `"Untitled Job"` tab is spawned).
   - `QuitApp`: uses the exact same sequential dirty-tab prompt before setting `allow_close_without_prompt = true` (if `tabs.is_empty()`, quits immediately without prompting).

### 2. Embedded Main-Window Welcome View & Fixed-Height Tab Bar

- **Embedded Main-Window Welcome View (`welcome_gallery.rs` → `show_welcome_view`):**
  - Rendered inside `egui::CentralPanel::default()` whenever `tabs.is_empty()`, replacing `egui_tiles` CAM dock panes and eliminating the floating Welcome dialog modal (`WelcomeModalState` / `show_welcome_modal`).
  - Preserves all Welcome quick-start actions (`New Project`, `Open Project or Portable Bundle…`, `Import STEP / Mesh / DXF / SVG…`, `Start Pure-2D Sketch Job`, `Open G-Code Backplot…`, `Browse Sample Projects Gallery…`, curated quick-start sample cards, and clickable Recent Projects with clear-recent action), with centered responsive layout and zero `"Show Welcome overlay on bare startup"` checkbox or `"Dismiss"` button.
  - Because `tabs.is_empty()` itself *is* the Welcome state, closing the last tab naturally returns the user to the Welcome View, and clicking any Welcome action immediately transitions to `tabs.len() == 1` (`active_tab_idx = Some(0)`).
- **Fixed-Height Zero-Exotic-Glyph Tab Bar (`crates/chip-gui/src/app/tab_bar.rs`):**
  - Rendered inside `egui::Panel::top("chip_project_tabs").exact_size(28.0).show(ctx, ...)` directly after `chip_toolbar` whenever `tabs.len() >= 1` (pinned at `28.0 px` across `1`, `2`, or `N` tabs so opening additional tabs never causes a viewport height jump).
  - Each tab pill displays:
    - Truncated project/sample title (filename stem or `"Untitled"`),
    - Dirty marker (`*` or painted accent dot — never exotic Unicode),
    - Per-tab close button (`widgets::paint_icon(..., IconKind::Close)` or ASCII `x`),
    - Tooltip showing full file path + dirty status,
    - Click to focus, middle-click to close, right-click context menu (`Close`, `Close Others`, `Close All Tabs`).
  - Trailing `+` button opens a new blank project tab (`Ctrl+T`).

### 3. Background Worker Polling & `tab_id`-Pinned MCP Jobs

- `poll_background_jobs`: iterate every `tab` in `tab_manager.tabs.iter_mut()`, draining each tab's `workers.job_rx`, `workers.dispatcher`, `workers.reach_job_rx`, and `sim_panel` completion channels into that tab's own `assets`/`toolpath_cache`/`sim_panel` (calling `egui_ctx.request_repaint()` if any tab made progress).
- `PendingMcpJob`: store `pub tab_id: TabId`. When polling MCP job completion, inspect `tab_by_id_mut(job.tab_id)`. If `job.tab_id` was closed before completion, send a clean `McpError` (`"Target project tab was closed before job completed"`) instead of silently completing against another tab.
- `gui_get_session_state` & `chipcutter://gui/state`: always succeed even when `tabs.is_empty()`, returning `welcome_view: true`, `active_tab_id: null`, and `tabs: []` when no project tab is open (and full per-tab metadata with `welcome_view: false` when one or more tabs are open). Project-scoped GUI MCP commands invoked while `tabs.is_empty()` return a clear structured error rather than panicking.

### 4. Headless Test Ergonomics (`ChipCutterApp::new_headless`)

- Keep `ChipCutterApp::new_headless(&ctx)` faithful to real bare startup (starting with `0` tabs / Welcome View active) or provide an explicit `ChipCutterApp::new_headless_with_blank_tab(&ctx)` alongside `ensure_active_tab()` inside `load_project_headless` / project-authoring headless helpers so the existing 240+ headless GUI unit/integration tests and `GuiDriver` setup paths remain clean, explicit, and predictable without mass churn.

---

## BDD Scenarios Prepared & User-Approved Rule 5 Note

- Prepares the desktop GUI zero-tab Welcome View & multi-tab workspace for `behavior/gui/tabbed_multi_project_workspace.feature` (`5` scenarios, untagged in `p47-m6`).
- **User-Approved Rule 5 Update (Executed During Implementation in `p47-m6`, Not Edited During Planning):**
  - `behavior/gui/workspace_shortcuts_and_gizmos.feature`: Scenario `"Welcome dialog opens a built-in sample project into the workspace, tracks recent projects, and fits the 3D viewport camera"` is approved by the user to be updated in `p47-m6` so it launches a built-in sample directly from the zero-tab main-window Welcome screen (creating the first workspace tab, recording it in recent projects, and fitting the 3D viewport camera) because the floating Welcome dialog modal is intentionally eliminated.
  - `behavior/gui/app_shell_menus_and_picking.feature`: Scenario `"Browsing the Welcome screen and filtering the Sample Projects Gallery loads a sample workspace"` already uses `"Welcome screen"` phrasing and needs **zero `.feature` edits**—only its `GuiDriver` step wiring in `p47-m6` updates to drive the embedded zero-tab Welcome View rather than a modal.

---

## Verification Plan

1. **Unit & Headless `egui` / `wgpu` Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui` including:
     - Zero-tab bare startup rendering the embedded main-window Welcome View (`tabs.is_empty()`, `active_tab_idx == None`, zero floating Welcome modal), and legacy `prefs.toml` deserialization with `show_welcome_on_startup`.
     - Opening a project/sample/import from the Welcome View creating the first tab (`tabs.len() == 1`, `active_tab_idx = Some(0)`), duplicate-path focus, and disabled/guarded project-specific menu/toolbar actions when `tabs.is_empty()`.
     - Per-tab state isolation (undo, camera, selection, CAD assets, toolpaths, simulation, `bundle_extract_dir` `Drop` cleanup).
     - `PendingCloseAction` state machine (`CloseTab`, `CloseOtherTabs`, `CloseAllTabs`, `QuitApp` with `Save`/`Discard`/`Cancel`), confirming closing the final tab or `Close All Tabs` returns to `tabs.is_empty()` / Welcome View without spawning a blank tab.
     - `gui_get_session_state` reporting `tabs: []` / `welcome_view: true` at `0` tabs, and `tab_id`-pinned MCP job completion across tab switch and tab close.
     - 10-frame headless `egui` layout stability tests (`<= 1.0 px` drift) for the embedded Welcome View, the tab bar, and the unsaved-changes close dialog across **both Dark and Light themes**, plus static assertion that zero exotic Unicode glyphs appear in `tab_bar.rs` or `show_welcome_view`.
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-gui --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
3. **File Size Guardrail Check:**
   - Confirm `crates/chip-gui/src/app/mod.rs`, `tabs.rs`, `tab_bar.rs`, `panels/welcome_gallery.rs`, and all touched `.rs` files are `<= 2,500` LOC.
