[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 64 — Friendly Operation Inspector, Dedicated Backplot Tabs, & Portable Tabbed Machine/Post/Tool Definitions (Shipped — v0.64.0, p64-m1–p64-m8)

**Bottom Line:** Phase 64 delivers cohesive desktop UX, external G-code verification, and portable profile-management capabilities across all eight completed milestones (`p64-m1`–`p64-m5` core plus `p64-m6`–`p64-m8` Addendum), while keeping Live CAD Auto-Reload & Diff Preview unscheduled in [`BACKLOG.md`](../../BACKLOG.md). Unifying external G-code backplotting, machine/post editing, and Tool Library editing onto a single **5-kind `WorkspaceTab` document architecture** (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`, `ToolLibrary`) provides first-class tabs for external NC programs, machine definitions, post-processors, and portable `.tools.toml` tool libraries; copy-on-write auto-forking of strictly read-only built-in presets on first edit; unambiguous typed `MachineRef` and `PostProfileRef` references (`PresetId` vs. mutually exclusive external `.machine.toml` / `.post.toml` `File` paths) plus optional portable `ProjectDocument::tools_file` with transitive `.chipz` archiving; machine preamble/postamble G-code overrides with explicit post-switch divergence prompts; dedicated `[NC]` backplot tabs free of CAM chrome leaks; single-document `[M]`/`[P]` tabs driven by menu submenus, first-time `Save -> Save As`, and forked built-in Apply-to-Setups prompts; and a friendly Operation Inspector with a pinned Summary & Health Strip, plain-English procedural `ThemeTokens` diagrams (including angle-accurate chamfer bevels and finish-stepdown bands), strategy-first `[Passes]` ordering, and progressive disclosure — all with **zero new external Rust crates**, **zero `chip-post <-> chip-machines` coupling**, **zero `.chip.toml` schema-version breaks**, **`0 / 0 / 0 / 0` command encapsulation preserved (`1,377` cmd/query = `100.0%`)**, and **`20 / 20` workspace crates maintained `>= 80.0%` live LLVM line coverage** (`Core 18: 83.29%` L / `63.93%` B; `All 20: 83.82%` L / `63.87%` B; `chip-gui: 81.53%` L / `59.93%` B).

---

## 1. First-Class Architectural Invariant: Zero Ambiguity Between Preset Identifier vs. External File Reference

Every layer of ChipCutter — Rust domain types, TOML serialization, CLI flags, MCP schemas, and desktop GUI controls — enforces strict separation between an internal preset identifier (built-in or OS user-library preset) and an explicit external profile file path. ChipCutter **never** probes the filesystem heuristically to guess whether a string is a preset ID or a path.

1. **Strongly Typed Rust Domain Enums (`crates/chip-tools/src/profile_ref.rs`, re-exported across `chip-machines`, `chip-post`, `chip-cam`, and `chip-project`):**
   - `PostProfileRef::PresetId(String)` (internal built-in or user-library identifier, such as `"grbl"` or `"carvera"`) vs. `PostProfileRef::File(String)` (explicit `.post.toml` file path resolved relative to the owning `.machine.toml` or `.chip.toml`).
   - `MachineRef::PresetId(String)` vs. `MachineRef::File(String)` (explicit `.machine.toml` file path resolved relative to `.chip.toml`).
   - Placing both canonical types and shared validators in `chip-tools` keeps `chip-post` and `chip-machines` completely decoupled (`AGENTS.md` §2 invariant).
2. **Unambiguous, Mutually Exclusive TOML Serialization (100% Lossless Backward Compatibility with `schema_version = 1/2/3` and 21/21 Goldens):**
   - **Preset identifier keys:** `machine_id`, `post_profile`, `default_post_profile`, `default_post_profile_4axis` — validated to **never** look like a file path (rejecting `/`, `\`, `..`, `.post.toml`, and `.machine.toml`).
   - **External file keys:** `machine_file`, `post_profile_file`, `default_post_profile_file`, `default_post_profile_4axis_file` — validated to end with `.machine.toml` / `.post.toml` and reject unsafe path traversal or absolute escape outside permitted bases.
   - **Strict Mutual-Exclusion Rejection:** Specifying **both** a preset identifier key and an external file key for the same reference (for example, both `machine_id` and `machine_file`, both `post_profile` and `post_profile_file`, both `default_post_profile` and `default_post_profile_file`, or both `default_post_profile_4axis` and `default_post_profile_4axis_file`) fails immediately with a structured `AmbiguousMachineReference` or `AmbiguousPostReference` error.
   - **Canonical Omission on Serialize:** Serializing a `File(...)` reference omits the paired preset-ID key (`skip_serializing_if`); serializing a `PresetId(...)` reference omits the paired `*_file` key — guaranteeing byte-for-byte parity with all existing `.chip.toml` / `.machine.toml` files and all 21/21 golden G-code tests.
3. **Unambiguous Cross-Surface Controls (Zero Heuristic Path-vs-ID Probing):**
   - **CLI (`chip-cli`):** Mutually exclusive flags enforced via `clap`'s `conflicts_with`: `--post <id>` vs. `--post-file <path>`, `--default-post <id>` vs. `--default-post-file <path>`, `--machine <id>` vs. `--machine-file <path>`.
   - **MCP (`chip-mcp`):** Mutually exclusive schema properties (`post_profile` vs. `post_profile_file`, `default_post_profile` vs. `default_post_profile_file`, `machine_id` vs. `machine_file`), returning a structured invalid-argument error whenever both appear in the same tool call.
   - **GUI (`chip-gui`):** Explicit source selector and distinct UI badges (`[Built-in Preset]` / `[Library Preset]` vs. `[External File: <rel-path>]`) with dedicated `"Select Preset..."` vs. `"Link .post.toml File..."` / `"Link .machine.toml File..."` actions; switching source clears the opposite variant immediately.

---

## 2. Scheduled Capabilities Moved from `BACKLOG.md`

### 2.1 Portable Machine/Post Definitions, Tabbed Editors, & Preamble/Postamble G-Code Controls (`p64-m1`, `p64-m2`)
- **Portable File Reference Graph & Precedence Fix (`p64-m1`):** Relative `.chip.toml -> .machine.toml -> .post.toml` links (`machine_file`, `post_profile_file`, `default_post_profile_file`, `default_post_profile_4axis_file`) with strict path-traversal containment, Save-As path re-relativization, and transitive `.chipz` packing/unpacking (`machines/<name>.machine.toml`, `../posts/<name>.post.toml`, `posts/<name>.post.toml`). Updates `crates/chip-tools/src/preset_store.rs` so custom project/bundle profiles take precedence over same-named `UserConfig` profiles (`Explicit File > ProjectOrBundle > UserConfig > BuiltIn`) while compiled-in built-in IDs remain strictly unshadowable.
- **Machine Preamble & Postamble G-Code Overrides (`p64-m1`):** Adds `program_header_override: Option<Vec<String>>` and `program_footer_override: Option<Vec<String>>` to `MachineDefinition` (`None` inherits from the linked post-processor), bridged in `chip-project` via `resolve_project_machine`, `resolve_setup_post_profile` (applied to 3-axis and 4-axis setups unless an explicit CLI `--post` / `--post-file` override is supplied), and `detect_machine_post_preamble_divergence`. Adds `MachineLibraryCommand::SaveMachineToFile`, `PostProfileCommand::SavePostProfileToFile`, and CLI/MCP parity including explicit divergence confirmation policies.
- **Unified 4-Kind `WorkspaceTab` Shell & Copy-on-Write Machine/Post Tabs (`p64-m2`):** Evolves `TabManager::tabs` to `Vec<WorkspaceTab>` hosting `CamProject`, `GCodeBackplot`, `MachineDefinition` (`[M]`), and `PostProfile` (`[P]`) tabs (`1 tab = 1 document` with a collapsible read-only Library sidebar). Built-in presets remain strictly read-only and auto-fork into a dirty (`*`) custom copy on the first edit, supporting `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+W`, per-tab Undo/Redo, unified `PendingCloseAction` prompts, preamble/postamble editing with `"Reset to Post Default"`, and the bounded post-switch divergence confirmation modal (`Overwrite with New Post G-Code` / `Keep Custom G-Code` / `Cancel`).

### 2.2 Dedicated External G-Code Backplot Tabs & Ergonomics (`p64-m3`)
- **First-Class `[NC]` Workspace Tabs:** Opening `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` creates or focuses a dedicated `TabContent::GCodeBackplot` tab beside open CAM/Machine/Post tabs, eliminating CAM tab hijacking, orphaned `"Untitled Job"` tabs, and spurious unsaved-CAM close prompts.
- **Zero CAM Chrome Leaks Across All 6 Shell Surfaces:** Dedicated Backplot menu bar, toolbar, left pane, bottom diagnostics pane, right inspector, status bar, viewport HUD, and `Space`/`Esc` shortcuts.
- **Simultaneous Inspection Layout & Unit-Aware Inspector:** Left pane combines searchable Interactive G-Code Listing (`Prev`/`Next Issue` jump) with a docked Playback Scrubber & Display Bar (`0.25x–16x`, Play/Pause, Step Prev/Next Move, Stock/Heatmap/Trail toggles). Right `backplot_inspector` presents `DisplayUnit`-aware collapsible `section_card`s (`Tool Table`, `Raw Stock` with `Box Min/Max` vs. `Centered`, `Target CAD`, `Parser & Units` exposing `Units Fallback`/`Arc IJK Mode`/`Block Delete`, `Machine & Verification` exposing `Auto/CPU/GPU`), sticky amber `"Config changed — Re-Verify"` indicator + opt-in debounced auto-reverify, `Reload from Disk`, JSON report export, and `Open Recent`.

### 2.3 Friendly Operation Inspector Layout & Visual Hierarchy (`p64-m4`)
- **Pinned Operation Summary & Health Strip:** Rendered persistently above all five tabs (`Tool | Geometry | Heights | Passes | Linking`) with clickable status/machinability badge (`Clean`/`Dirty`/`Needs Re-Pick`/`WARN`/`CRITICAL`), clickable assigned tool chip jumping to `[Tool]`, and key cut telemetry (`RPM · Feed · Z range` or rotary `R range`).
- **Procedural `ThemeTokens`-Only `egui::Painter` Diagrams (`crates/chip-gui/src/widgets/diagrams.rs`):** Fixed-height (`<= 1 px` 10-frame drift), zero exotic Unicode glyphs, Dark & Light WCAG-AA contrast across four schematics: (1) Z-Height Clearance Stack / 4th-axis concentric radial clearance diagram on `[Heights]`, (2) Cut Engagement, Stepdown/Stepover, 3D cusp, & chamfer bevel schematic on `[Passes]`, (3) Compact Spindle Load & Tip Deflection meter bars on `[Tool]` / `Machinability`, and (4) Entry, Ramp, Lead-In, & Seam Overlap schematic on `[Linking]`.
- **Strategy-First `[Passes]` Ordering & Progressive Disclosure:** Places the strategy-specific primary card first on `[Passes]` ahead of `Depth Passes & Stock to Leave`, collapses secondary/advanced cards by default unless active or overridden (`Advanced Feeds & Overrides`, `Rest Machining`, `4th-Axis Indexing / Wrapping`, `Holding Tabs`, 3D kernel tuning, `Toolpath Geometry & Clearance Inspector`), and updates `GuiDriver` (`crates/chip-bdd/src/driver/gui/inspector_coverage/operation_inspector.rs`) to expand disclosure cards cleanly (`0` `.feature` removals).

### 2.4 Phase 64 Addendum: Diagram Clarity, Single-Document Machine/Post Tabs, & First-Class Tool Library `[T]` Tabs (`p64-m6`–`p64-m8`, Complete)
- **Cut Engagement Diagram Clarity (`p64-m6`):** Render both the workpiece chamfer bevel and blue (`tok.accent`) tapered V-cutter at the actual `chamfer_angle_deg` / `included_angle_deg` slope so the cutter flank sits flush along the bevel; replace `"ap"` / `"ae"` / `"ae/D"` shorthand with plain-English ASCII labels (`Stepdown`, `Floor`, `Stepover`, `Wall`, `Cusp`); and wire `finish_stepdown_mm` / `finish_passes` from Facing and 2.5D strategies into `CutEngagementDiagramData` with a distinct finish-pass band and readout.
- **Single-Document `[M]` / `[P]` Tabs, Submenus, First-Time `Save -> Save As`, & Apply-to-Setups Prompt (`p64-m6`):** Convert `Setup -> Machine Manager` (and symmetric `Post -> Post-Processor`) into preset submenus (`Current`, built-in/custom presets, `Load ... File`), remove the redundant left sidebar from `[M]` and `[P]` tabs, rename Setup Inspector's `"Manage Machines…"` button to **`Edit`** alongside **`Link .machine.toml File...`**, trigger `Save As...` (displaying the saved path or `"Unsaved"`) on first-time `Save` when `file_path.is_none()`, and show a bounded `ModalShell` Apply-to-Setups confirmation dialog listing every affected setup by name when saving a machine forked from a built-in.
- **Unified 5-Kind `WorkspaceTab` & First-Class `[T]` Tool Library Document Tabs (`p64-m7`):** Add `ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}` and optional portable `ProjectDocument::tools_file` with `.chipz` `tools/*.tools.toml` archiving (preserving embedded `ProjectDocument::tools` losslessly), extract `ToolLibraryTab` state and handlers into a dedicated `crates/chip-gui/src/app/tool_library_tab.rs` (`< 2,500` LOC ceiling), migrate `ToolLibraryModalState` out of `ModalShell` into a first-class `[T]` tab with copy-on-write built-in auto-forking, first-time `Save -> Save As (.tools.toml)`, per-tab Undo/Redo, dirty close prompts, Fusion 360 import, `Tools` / `Edit -> Tool Library` submenu, and all `9` GUI entry points rewired.

---

## 3. Verified Baseline (`v0.63.0` / `p64-m5`) vs. Phase 64 Addendum Complete (`p64-m8`)

| Metric | Baseline (`p63-m5`) | Core Complete (`p64-m5`) | Addendum Complete (`p64-m8`) |
| :--- | :--- | :--- | :--- |
| Desktop document tab kinds | `1` (`ProjectTab` only; backplot hijacks CAM tab; Machine/Post/Tools locked in modals) | `4` (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`) | **`5` (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`, `ToolLibrary`)** |
| Profile & tool file linking | Untyped `String` IDs only; no relative `.machine.toml` / `.post.toml` / `.tools.toml` linking | Typed `MachineRef` / `PostProfileRef` (`PresetId` vs. `File`) + transitive `.chipz` | **Adds optional portable `ProjectDocument::tools_file` + `.chipz` `tools/*.tools.toml` & `ToolLibraryCommand` file I/O** |
| Machine/Post tab UX & preamble controls | Modal dialogs; post switches blind to custom machine headers | Tabbed editors with preamble/postamble overrides & post-switch divergence prompt | **Single-document `[M]`/`[P]` tabs (no sidebar), menu submenus, Setup `Edit` + `Link`, first-time `Save -> Save As`, forked Apply-to-Setups dialog** |
| Operation Inspector visual hierarchy | Flat text forms; no pinned strip; advanced cards expanded inline | Pinned Summary Strip + `4` `ThemeTokens` diagrams + strategy-first `[Passes]` + disclosure | **Angle-accurate chamfer bevel/cutter, plain-English `Stepdown`/`Stepover` labels, Facing/2.5D finish-pass band** |
| Pre-existing `.feature` edits | `194` pre-existing `.feature` files | `9` user-approved modal-to-editor-tab updates (`p64-m2`); `0` removals; `4` new files | **User-approved updates applied: `1` outline (`2` rows, `p64-m6`) + `20` scenarios across `4` files (`p64-m7`); `0` removals; `2` new files** |
| Active BDD scenarios & `@ignore` count | `2,276` Active (`0` `@ignore`) | `2,375` Active (`+99`, `198` `.feature` files; `6,380/6,380` per seed; `0` `@ignore`) | **`2,411` Active (`+36` Addendum, `200` `.feature` files; `6,460/6,460` per seed = `19,380/19,380` across 3 seeds; `0` `@ignore`, `0` `@disabled`, `0` NYS)** |
| Live 4-backend LLVM coverage (`20` crates) | `20 / 20 >= 80.0%` L (`All 20: 84.03%` L / `63.96%` B) | `20 / 20 >= 80.0%` L (`Core 18: 83.26%` L / `63.91%` B; `All 20: 83.80%` L / `63.85%` B) | **`20 / 20 >= 80.0%` L (`Core 18: 83.29%` L / `63.93%` B; `All 20: 83.82%` L / `63.87%` B; `chip-gui: 81.53%` L; `5/5` exact proofs)** |
| Static, encapsulation, & LOC guards | `19/19` `honesty_guards`, `7/7` encapsulation (`0/0/0/0`), `0` files `> 2,500` LOC | `19/19` `honesty_guards`, `7/7` (`0/0/0/0`, `1,373` cmd/query), `5/5` `ui_hygiene_guards`, max `2,438` LOC | **`19/19` `honesty_guards` at `0` allowlists, `7/7` (`0/0/0/0`, `1,377` cmd/query), `5/5` `ui_hygiene_guards`, max `2,438` LOC (`0 > 2,500`), `0` new crates** |

---

## 4. Execution DAG & Sequential Milestone Plan

```text
main (v0.63.0 + Phase 64 planning baseline)
 │
 ├── Wave 1–5 (p64-m1–p64-m5 — COMPLETE):
 │    Portable Machine/Post Refs & Preamble Core -> 4-Kind WorkspaceTab & [M]/[P] Tabs ->
 │    Dedicated [NC] Backplot Tabs -> Friendly Operation Inspector -> Core Convergence Gate
 │
 ├── Wave 6 (p64-m6 — Cut Engagement Diagram Clarity & Single-Document Machine/Post Tab UX):
 │    crates/chip-gui/src/{widgets/diagrams.rs, panels/operation_inspector/passes_tab/mod.rs,
 │    panels/setup_inspector/mod.rs, panels/machine_manager/, panels/post_profile_inspector.rs,
 │    app/{menus.rs, machine_post_tabs.rs, modals.rs}},
 │    behavior/gui/machine_tab_save_as_and_diagram_clarity.feature,
 │    pending user-approved update on 1 Scenario Outline (2 rows) in machine_and_post_editor_tabs.feature,
 │    crates/chip-bdd/
 │
 ├── Wave 7 (p64-m7 — First-Class Tool Library [T] Document Tabs & Portable .tools.toml):
 │    crates/{chip-tools, chip-project, chip-cli, chip-mcp}/,
 │    crates/chip-gui/src/{app/tool_library_tab.rs, app/{tabs.rs, tab_bar.rs, menus.rs, toolbar.rs,
 │    commands.rs, pane_behavior.rs, machine_post_tabs.rs, modals.rs, self_test.rs, headless_api/},
 │    panels/tool_library/, panels/operation_inspector/tool_tab.rs},
 │    behavior/gui/tool_library_editor_tabs.feature,
 │    pending user-approved wording update on 20 scenarios across 4 pre-existing .feature files,
 │    crates/chip-bdd/
 │
 └── Wave 8 (p64-m8 — Addendum Convergence Gate, 4-Driver x 3-Seed + Live LLVM Coverage, & Docs):
      Workspace-wide verification, docs/{bdd-coverage.json, progression.html, progression-analysis.md, bdd-step-graph.html},
      specs/{04,07,08,09,10,12,13}, plans/p064-desktop-ux-backplot-and-portable-profiles/000-overview.md
```

| Milestone | Wave | Status | Branch / Worktree | Incoming `.feature` File Untagged | Primary Crates / Surfaces |
| :--- | :---: | :---: | :--- | :--- | :--- |
| `p64-m1` | 1 | Complete | `phase-64-m1` / `../ChipCutter-wt-p64-m1` | `behavior/post/machine_preamble_and_portable_profile_refs.feature` (`16` scenarios / `26` expanded rows) | `chip-tools`, `chip-machines`, `chip-post`, `chip-cam`, `chip-project`, `chip-cli`, `chip-mcp`, `chip-bdd` |
| `p64-m2` | 2 | Complete | `phase-64-m2` / `../ChipCutter-wt-p64-m2` | `behavior/gui/machine_and_post_editor_tabs.feature` (`11` scenarios / `22` expanded rows) + `9` approved modal-to-tab updates | `chip-gui`, `chip-bdd` |
| `p64-m3` | 3 | Complete | `phase-64-m3` / `../ChipCutter-wt-p64-m3` | `behavior/gui/dedicated_backplot_tabs_and_workspace.feature` (`16` scenarios / `23` expanded rows) | `chip-project`, `chip-gui`, `chip-bdd` |
| `p64-m4` | 4 | Complete | `phase-64-m4` / `../ChipCutter-wt-p64-m4` | `behavior/gui/friendly_operation_inspector_visuals.feature` (`7` scenarios / `28` expanded rows) | `chip-gui`, `chip-bdd` |
| `p64-m5` | 5 | Complete | `phase-64-m5` / `../ChipCutter-wt-p64-m5` | `0` (`0` `@ignore` gate) | Workspace-wide, `docs/`, `specs/`, `skills/chipcutter-cli/` |
| `p64-m6` | 6 | Complete | `phase-64-m6` / `../ChipCutter-wt-p64-m6` | `behavior/gui/machine_tab_save_as_and_diagram_clarity.feature` (`9` scenarios / `18` expanded rows) + `1` approved outline (`2` rows) | `chip-gui`, `chip-bdd` |
| `p64-m7` | 7 | Complete | `phase-64-m7` / `../ChipCutter-wt-p64-m7` | `behavior/gui/tool_library_editor_tabs.feature` (`12` scenarios / `18` expanded rows) + `20` approved dialog-to-tab scenarios | `chip-tools`, `chip-project`, `chip-cli`, `chip-mcp`, `chip-gui`, `chip-bdd` |
| `p64-m8` | 8 | Complete | `phase-64-m8` / `../ChipCutter-wt-p64-m8` | `0` (`0` `@ignore` Addendum convergence gate) | Workspace-wide, `docs/`, `specs/`, `skills/chipcutter-cli/` |

---

## 5. Existing BDD Contract Updates

### 5.1 Completed in `p64-m2` (User-Approved)
Replaced Machine Manager and Post-Processor modal dialog prose (`"dialog"` / `"modal"` -> `"editor tab"`) across `9` pre-existing scenarios in `2` `.feature` files:
- [`behavior/gui/inspectors_and_modals.feature`](../../behavior/gui/inspectors_and_modals.feature#L144-L208) (`8` scenarios for Machine Manager and Post-Processor Profile interactions).
- [`behavior/gui/desktop_camera_navigation_and_panels.feature`](../../behavior/gui/desktop_camera_navigation_and_panels.feature#L129-L133) (`1` scenario asserting Post-Processor tab layout stability).

### 5.2 Completed in Addendum `p64-m6` & `p64-m7` (User-Approved)
Per the contract-stability rule (`behavior/RULES.md`), all pre-existing `.feature` updates below received explicit user review and approval prior to editing (`0` scenario removals; all functional assertions preserved):
- **Completed in `p64-m6` (`1` Scenario Outline / `2` rows in `1` file):**
  - [`behavior/gui/machine_and_post_editor_tabs.feature`](../../behavior/gui/machine_and_post_editor_tabs.feature#L7-L17) — removed the left collapsible preset library sidebar assertion from the opening Scenario Outline (`machine-definition`, `post-processor`) alongside [`crates/chip-bdd/src/driver/gui/shell_panels_coverage/settings_sim_vp.rs`](../../crates/chip-bdd/src/driver/gui/shell_panels_coverage/settings_sim_vp.rs#L214-L223).
- **Completed in `p64-m7` (`20` scenarios across `4` files — `"Tool Library dialog"` -> `"Tool Library tab"`):**
  - [`behavior/gui/inspectors_and_modals.feature`](../../behavior/gui/inspectors_and_modals.feature#L82-L141) (`8` scenarios).
  - [`behavior/gui/tool_library_and_browser_context_menus.feature`](../../behavior/gui/tool_library_and_browser_context_menus.feature#L4-L77) (`9` scenarios across `L7-L77` plus Feature description `L4`).
  - [`behavior/gui/tapered_cutter_visuals_and_editors.feature`](../../behavior/gui/tapered_cutter_visuals_and_editors.feature#L7-L19) (`2` scenarios).
  - [`behavior/simulation/tool_holder_envelope_parity.feature`](../../behavior/simulation/tool_holder_envelope_parity.feature#L38-L45) (`1` scenario).

---

## 6. Milestones

### Milestone p64-m1 — Portable Profile References, `.chipz` Transitive Archiving, & Preamble/Postamble Core ([`001-portable-profiles-and-preamble-core.md`](001-portable-profiles-and-preamble-core.md))
- Introduce strongly typed `MachineRef` / `PostProfileRef` (`PresetId` vs. mutually exclusive `File`), enforce zero-ambiguity validation across TOML/CLI/MCP, fix `preset_store.rs` precedence (`ProjectOrBundle > UserConfig > BuiltIn`), add `MachineDefinition::{program_header_override, program_footer_override}`, `SaveMachineToFile` / `SavePostProfileToFile`, canonical `chip-project` resolvers and divergence detection, transitive `.chipz` archiving with zip-slip protection, and full CLI/MCP parity; untag `behavior/post/machine_preamble_and_portable_profile_refs.feature`.

### Milestone p64-m2 — Unified 4-Kind `WorkspaceTab` Shell & First-Class Machine/Post Document Tabs ([`002-workspace-tabs-and-machine-post-editors.md`](002-workspace-tabs-and-machine-post-editors.md))
- Refactor `TabManager` to 4-kind `WorkspaceTab` (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`), ship 1-tab-per-document Machine & Post editor tabs with collapsible read-only Library sidebars, copy-on-write built-in auto-forking, unified save/close/Undo lifecycle, preamble/postamble G-code editor with post-switch divergence modal, explicit preset-vs-file linking badges, and the `9` user-approved modal-to-editor-tab scenario prose updates; untag `behavior/gui/machine_and_post_editor_tabs.feature`.

### Milestone p64-m3 — Dedicated `[NC]` Backplot Tabs & Ergonomic Workspace ([`003-dedicated-backplot-tabs-and-ux.md`](003-dedicated-backplot-tabs-and-ux.md))
- Ship standalone `TabContent::GCodeBackplot` tabs with zero CAM chrome leaks across all `6` shell surfaces, simultaneous searchable Interactive G-Code Listing + docked Playback Scrubber bar + Diagnostics + `DisplayUnit`-aware collapsible `backplot_inspector`, sticky amber `"Config changed — Re-Verify"` indicator + opt-in debounced auto-reverify, `ParseOptions` / `Box Min/Max` / `Auto/CPU/GPU`, `Reload from Disk`, JSON report export, `Open Recent`, and `Space`/`Esc` shortcuts; untag `behavior/gui/dedicated_backplot_tabs_and_workspace.feature`.

### Milestone p64-m4 — Friendly Operation Inspector Layout, Procedural Diagrams, & Progressive Disclosure ([`004-friendly-operation-inspector-layout.md`](004-friendly-operation-inspector-layout.md))
- Ship the pinned Operation Summary & Health Strip above all five tabs, four fixed-height `ThemeTokens`-only `egui::Painter` diagrams (`widgets/diagrams.rs`), strategy-first `[Passes]` card ordering, default-collapsed secondary/advanced disclosure cards (auto-expanding when configured/active), and `GuiDriver` (`operation_inspector.rs`) disclosure-expansion support; untag `behavior/gui/friendly_operation_inspector_visuals.feature`.

### Milestone p64-m5 — Convergence Gate, Live 4-Backend LLVM Coverage, & Synchronized Docs ([`005-convergence-coverage-and-docs.md`](005-convergence-coverage-and-docs.md))
- Verify `0` `@ignore` scenarios across all 4 drivers × 3 seeds + memory-safe live 4-backend LLVM coverage maintaining `20 / 20` crates `>= 80.0%` L and `5/5` exact proofs, verify `19/19` `honesty_guards`, `7/7` `command_encapsulation_guard` (`0 / 0 / 0 / 0`), `cli_docs_parity`, `cli_skill_parity`, `ui_hygiene_guards`, `0` `.rs` files `> 2,500` LOC, `0` new external crates, and synchronize all `docs/`, `skills/chipcutter-cli/`, and `specs/`.

### Milestone p64-m6 — Cut Engagement Diagram Clarity & Single-Document Machine/Post Tab Ergonomics ([`006-diagram-clarity-and-machine-tab-ux.md`](006-diagram-clarity-and-machine-tab-ux.md))
- Align chamfer bevel and tapered V-cutter geometry to configured bevel/tool angles, replace `"ap"` / `"ae"` / `"ae/D"` with plain-English ASCII labels (`Stepdown`, `Floor`, `Stepover`, `Wall`, `Cusp`), render Facing and 2.5D finish-pass stepdown bands, convert `Setup -> Machine Manager` and `Post -> Post-Processor` into preset submenus, remove the redundant left sidebar from `[M]` and `[P]` tabs, rename Setup Inspector `"Manage Machines…"` to `Edit` alongside `Link .machine.toml File...`, route first-time `Save` to `Save As` with visible path indicators, add the forked built-in machine Apply-to-Setups confirmation modal, and untag `behavior/gui/machine_tab_save_as_and_diagram_clarity.feature` (plus the user-approved `1`-outline sidebar removal update in `machine_and_post_editor_tabs.feature`).

### Milestone p64-m7 — First-Class Tool Library `[T]` Document Tabs & Portable `.tools.toml` Support ([`007-first-class-tool-library-tabs.md`](007-first-class-tool-library-tabs.md))
- Add `ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}` and optional portable `ProjectDocument::tools_file` with lossless `.chipz` `tools/*.tools.toml` archiving, evolve `WorkspaceTab` to 5 document kinds with dedicated `crates/chip-gui/src/app/tool_library_tab.rs`, migrate `ToolLibraryModalState` out of `ModalShell` into first-class `[T]` tabs with copy-on-write built-in auto-forking, first-time `Save -> Save As`, per-tab Undo/Redo, dirty close prompts, Fusion 360 import, `Tools` / `Edit -> Tool Library` submenu, and all `9` entry points rewired, and untag `behavior/gui/tool_library_editor_tabs.feature` (plus the user-approved `20`-scenario dialog-to-tab prose update across `4` files).

### Milestone p64-m8 — Phase 64 Addendum Convergence Gate, Live 4-Backend LLVM Coverage, & Synchronized Docs ([`008-addendum-convergence-and-docs.md`](008-addendum-convergence-and-docs.md))
- Verify `0` `@ignore` scenarios across all 4 drivers × 3 seeds + memory-safe 2-wave live 4-backend LLVM coverage maintaining `20 / 20` crates `>= 80.0%` L (`5/5` exact proofs), verify `19/19` `honesty_guards`, `5/5` `ui_hygiene_guards`, `7/7` `command_encapsulation_guard` (`0 / 0 / 0 / 0`), `0` `.rs` files `> 2,500` LOC, `cli_docs_parity`, `cli_skill_parity`, `107/107` Python unit tests, dual `clippy`/`deny`/`fmt`, and synchronize `docs/`, `skills/chipcutter-cli/`, and `specs/{04,07,08,09,10,12,13}`.

---

## 7. Phase Exit Criteria

- [x] **Zero-ambiguity profile references (`p64-m1`, `p64-m2`):** `MachineRef` and `PostProfileRef` enforce strict `PresetId` vs. `File` separation with mutual-exclusion errors across TOML, CLI (`clap` `conflicts_with`), MCP schema validation, and GUI source selectors; `preset_store.rs` precedence honors `Explicit File > ProjectOrBundle > UserConfig > BuiltIn`; transitive `.chipz` archives pack and unpack with zip-slip protection; and all `21 / 21` golden G-code tests preserve byte-for-byte parity.
- [x] **Machine preamble/postamble controls (`p64-m1`, `p64-m2`):** Effective preamble/postamble display, custom machine overrides, reset to post defaults, explicit CLI `--post` / `--post-file` bypass, and post-switch divergence confirmation operate across GUI, CLI, and MCP with zero `chip-post <-> chip-machines` coupling.
- [x] **Unified 4-kind `WorkspaceTab` & Machine/Post tabs (`p64-m2`):** `CamProject`, `GCodeBackplot`, `MachineDefinition` (`[M]`), and `PostProfile` (`[P]`) tabs share uniform dirty/save/close/Undo semantics; built-in presets remain read-only and auto-fork on first edit; collapsible Library sidebar opens/focuses any preset into its own tab; and the `9` user-approved modal-to-editor-tab scenario prose updates pass.
- [x] **Dedicated `[NC]` Backplot tabs (`p64-m3`):** External G-code files open in standalone `[NC]` tabs beside CAM projects with zero CAM chrome leaks across all `6` shell surfaces, simultaneous G-code listing + playback scrubber + diagnostics + `DisplayUnit`-aware inspector, stale-config re-verify + opt-in auto-reverify, `ParseOptions` / `Box Min/Max` / `Auto/CPU/GPU`, `Reload from Disk`, JSON export, `Open Recent`, and `Space`/`Esc` shortcuts.
- [x] **Friendly Operation Inspector (`p64-m4`):** Pinned Operation Summary & Health Strip, all `4` `ThemeTokens`-only procedural `egui::Painter` diagrams (`<= 1 px` 10-frame drift, zero exotic glyphs, Dark & Light contrast), strategy-first `[Passes]` ordering, and progressive disclosure cards pass headless layout and `ui_hygiene_guards` checks with `0` `.feature` removals.
- [x] **Phase 64 core convergence gate (`p64-m5`):** `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported` across all 4 drivers × 3 seeds (`6,380/6,380` per seed = `19,140/19,140` total across `2,375` Active scenarios / `198` `.feature` files); live 4-backend LLVM `23.1.8` coverage maintains `20 / 20` crates `>= 80.0%` L (`Core 18: 83.26%` L / `63.91%` B; `All 20: 83.80%` L / `63.85%` B; `4/20 >= 80.0%` B; `5/5` exact proofs); `19/19` `honesty_guards` at `0` allowlists; `7/7` `command_encapsulation_guard` at `0 / 0 / 0 / 0` (`1,373` cmd/query = `100.0%`); `5/5` `ui_hygiene_guards`; `cli_docs_parity` (`3/3`) & `cli_skill_parity` (`4/4`) green; `0` `.rs` files `> 2,500` LOC (max `2,438`); `0` new external crates; dual `clippy`/`deny`/`fmt` and `107/107` Python unit tests pass; and `docs/` + `specs/` are synchronized.
- [x] **Cut engagement diagram clarity & single-document Machine/Post tab UX (`p64-m6`):** Chamfer bevel and blue tapered V-cutter align to configured chamfer/tool angles; plain-English ASCII labels (`Stepdown`, `Finish`, `Floor`, `Stepover`, `Wall`, `Cusp`) replace `"ap"` / `"ae"` shorthand; Facing and 2.5D finish-pass stepdowns render a distinct finish band; `Setup -> Machine Manager` and `Post -> Post-Processor` submenus replace the left sidebar on `[M]`/`[P]` tabs; Setup Inspector exposes `Edit` + `Link .machine.toml File...`; first-time `Save` triggers `Save As` with visible file paths (`"Unsaved"` until saved); and saving a forked built-in machine prompts with a bounded Apply-to-Setups dialog listing affected setups by name.
- [x] **Unified 5-kind `WorkspaceTab` & first-class Tool Library `[T]` tabs (`p64-m7`):** `ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}` and optional portable `ProjectDocument::tools_file` + `.chipz` `tools/*.tools.toml` archiving preserve `0 / 0 / 0 / 0` command encapsulation and `21 / 21` golden parity; `ToolLibraryTab` lives in dedicated `crates/chip-gui/src/app/tool_library_tab.rs` (`< 2,500` LOC ceiling); all `9` GUI entry points open `[T]` tabs with copy-on-write built-in auto-forking, first-time `Save -> Save As`, per-tab Undo/Redo, dirty close prompts, and Fusion 360 import; and all `12` new scenarios (`18` rows) plus the `20` user-approved dialog-to-tab scenarios pass.
- [x] **Phase 64 Addendum convergence gate (`p64-m8`):** `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported` across all 4 drivers × 3 seeds (`6,460/6,460` per seed = `19,380/19,380` total across `2,411` Active scenarios / `200` `.feature` files); memory-safe 2-wave live 4-backend LLVM `23.1.8` coverage maintains `20 / 20` crates `>= 80.0%` L (`Core 18: 83.29%` L [`193,144/231,898`] / `63.93%` B [`31,287/48,942`]; `All 20: 83.82%` L [`204,046/243,421`] / `63.87%` B [`32,084/50,230`]; `chip-gui: 81.53%` L / `59.93%` B; `4/20 >= 80.0%` B; `5/5` exact proofs); `19/19` `honesty_guards` at `0` allowlists; `5/5` `ui_hygiene_guards`; `7/7` `command_encapsulation_guard` (`0 / 0 / 0 / 0`, `1,377` cmd/query = `100.0%`); `0` `.rs` files `> 2,500` LOC (max `2,438`); `0` new external crates; `cli_docs_parity` (`3/3`), `cli_skill_parity` (`4/4`), `107/107` Python unit tests, dual `clippy`/`deny`/`fmt` pass; and `docs/` + `specs/{04,07,08,09,10,12,13}` are synchronized.
