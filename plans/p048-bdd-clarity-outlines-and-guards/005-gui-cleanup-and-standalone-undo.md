# Milestone p48-m5 Implementation Plan — `gui/` Behavioral Cleanup & Standalone Undo Extraction

## Goal

Remediate all **`96` flagged scenarios (`48` High, `26` Medium, `22` Low)** across all **`27` flagged `.feature` files** in `behavior/gui/` (`4` already clean files remain untouched). Break apart the **7 monolithic multi-panel GUI sweep files** backed by `GuiR3Request`/`GuiR4Request` (accounting for `35` of `48` High-severity GUI scenarios), rewrite `nesting_patterns_and_shared_tabs_ui.feature` using randomized `$dx`/`$dy`/`$radius`/`$offset` scenario variables + **observable Measure-tool horizontal/vertical/radial distance verifications**, split `inspectors_and_modals.feature`, `workspace_shortcuts_and_gizmos.feature`, and `tabbed_multi_project_workspace.feature`, eliminate `When->Then->When` cycles in `mcp_multi_agent_connections.feature`, and extract **all `18` `SIDE_EFFECT_UNDO` cases**—both explicit `And I invoke undo` tack-ons and all `6` hidden-inside-`When` undo invocations—into dedicated standalone `When`-as-`Given` Undo scenarios. Preserve `100%` real rendered `egui` widget/event execution in `GuiDriver` (zero `in_process` delegation, zero `.project_mut()` shortcuts) and ratchet all remaining `gui/` allowlists and GUI `driver_call_fanout_ceiling` entries in `honesty_guards.rs` down to **`0`**.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-48-m5` / `../ChipCutter-wt-p48-m5` (Wave 2 — forks after `p48-m1` lands)
- **Domain Directory Owned (Disjoint from `p48-m2`, `p48-m3`, `p48-m4`):**
  - `behavior/gui/` (`27` flagged files out of `31`; `4` already clean files untouched: `browser_sketch_hover_safety.feature`, `formula_functions_and_imperial_units.feature`, `model_inspector_setup_scope.feature`, `viewport_navigation_responsiveness.feature`)
- **Rust Step & Driver Files Owned:**
  - `crates/chip-bdd/src/steps/gui/` (`shell_panels_r4_p45/`, `inspectors_r3_p45/`, `inspectors_modals/`, `browser_and_undo.rs` [`1,955` LOC → split cleanly], `desktop_ux_p45/`, `workspace_gizmos.rs`, `p46_gizmo_and_scaling.rs`, `p47_tabs_and_nesting_ui.rs`, `mcp_agent_status.rs`)
  - `crates/chip-bdd/src/driver/gui/` (`remediation_r4/shell_picking.rs` [`1,867` LOC → decompose], `remediation_r3/`, `p46_ops.rs`, `p47_ops.rs`, `mcp_bridge_viewport_p45.rs`)
  - `crates/chip-bdd/tests/honesty_guards.rs` — zero out all `gui/` allowlist entries across all 8 Phase 48 checks AND zero out `driver_call_fanout_ceiling` allowlist entries for `driver/gui/`
  - `crates/chip-bdd/src/p48_m5_negative_tests.rs` *(new `#[cfg(test)]`)* — deterministic negative-assertion unit tests (per the behavior testing rules) for every new/updated GUI `Then` verifier in `p48-m5`
- **Invariants Preserved:**
  - Every `@gui` scenario drives real rendered headless `egui` widgets/keyboard/mouse/bridge events via `world.driver` (zero `in_process` delegation, zero direct GUI internal state mutations such as `.project_mut()`/`.global_tools_mut()`/`.prefs_mut()` per the user-mechanism rule in `behavior/RULES.md`).
  - Every UI stability assertion checks concrete `<= 1.0 px` 10-frame drift, `0` exotic Unicode glyphs, or `> 0` viewport diff pixels vs baseline rather than `"cleanly"`/`"accurately"`.
  - Every touched `.rs` file stays strictly `<= 2,500` LOC (`browser_and_undo.rs` and `shell_picking.rs` decomposed cleanly `< 1,500` LOC).
  - **Product-Code Boundary & Deferral Rule (Mandatory):** Do **NOT** modify `crates/chip-gui` or any other product crate under test (`crates/chip-*` outside `crates/chip-bdd`) during `p48-m5` — touch only `behavior/`, `crates/chip-bdd/`, and docs/plans. If splitting a GUI scenario, wiring Measure-tool observable distance verification, or extracting a standalone Undo scenario exposes a real GUI defect or missing headless/UI hook in `chip-gui`, **do not edit product code**: log it in the **Deferred Product-Code Findings Ledger** in [`000-overview.md`](000-overview.md), skip modifying that test (keeping it on the `honesty_guards.rs` allowlist tagged `deferred`), and address it at the Pre-Convergence Gate before `p48-m6`.

---

## Featured Rewrite Pattern: Observable Verification with Randomized `$var`s

### `behavior/gui/nesting_patterns_and_shared_tabs_ui.feature` (3/3 Flagged)
- **L7 (High — `VAGUE_THEN`, `KITCHEN_SINK_WHEN`, `SIDE_EFFECT_UNDO`, `MULTIPLE_TARGETS`)** → Split into **4 focused scenarios** sharing `Given an open desktop workspace / And the workspace contains an imported 3D model and a setup`:
  1. **Rectangular 2x3 Array (`$dx` in `[55..95]`, `$dy` in `[45..85]`):** `When I apply a 3 by 2 rectangular-array pattern with X spacing $dx mm and Y spacing $dy mm in the Setup Inspector` → `Then the active setup contains 6 placed instances` + concrete **Measure tool** horizontal/vertical distance assertions (`$dx mm` horizontal / `0 mm` vertical between parts 1–2, 2–3, 4–5, 5–6; `0 mm` horizontal / `$dy mm` vertical between parts 1–4), logging every variable assignment and measured gap into `world.value_log`!
  2. **6-Instance Rotating Polar Pattern (`$radius` in `[35..60]`):** `Then the active setup contains 6 placed instances`, Measure tool reports radial distance `$radius mm` from pattern center to parts 1–6, and consecutive instances are spaced `60°` apart with matching radial rotation.
  3. **X-Axis Mirrored Pattern (`$offset` in `[40..70]`):** `Then the active setup contains 2 placed instances`, part 2 is flagged mirrored across X, and Measure tool reports reference features equidistant from `X = $offset mm` with identical Y and Z.
  4. **Standalone Undo Scenario (`When`-as-`Given`):** `Given ... a 3 by 2 rectangular-array pattern with X spacing $dx mm and Y spacing $dy mm has been applied in the Setup Inspector`, `When I invoke undo`, `Then the active setup contains 1 placed instance` at the exact pre-pattern position and orientation.
- **L16 (Low — `VAGUE_THEN`):** Tighten `Then` to assert utilization % in `(0%, 100%]`, placed instances inside sheet X/Y bounds, and exact unplaced overflow count matching excess requested quantity.
- **L23 (Med — `MULTIPLE_TARGETS`):** Split into 2 scenarios: (1) enabling shared holding tabs sets `shared_tabs = true` on the Contour2D op with `<= 1.0 px` drift & `0` exotic glyphs; (2) Setup Inspector pattern & nesting controls maintain `<= 1.0 px` drift & `0` exotic glyphs.

---

## File-by-File Remediation Plan (`96` Flagged Scenarios across `27` Files)

### A. Seven Monolithic Multi-Panel GUI Sweep Files (`GuiR3Request`/`GuiR4Request` — `35` High, `5` Med, `3` Low = `43` Flagged)

| File | Flagged (Line) | Concrete Remediation Plan |
| :--- | :--- | :--- |
| `gui/desktop_toolbar_overlays_and_panels_p45.feature` | **10/10** (L7, L12, L17, L22, L27, L32, L37, L42, L47, L52 — ALL High) | **L7** → 3 scenarios (quick toolbar sketch+ops; pure-2D & 3D sample loaders `0` exotic glyphs; CAD v2 revision reload banner). **L12** → 4 scenarios (rotary sector `> 0` diff px; GPU heightfield & cylindrical stock non-blank captures; `>= 10` specialty cutter meshes; `6` measurement HUD cards). **L17** → **6-row `Scenario Outline:`** over specialty card (`indexed-3-plus-1`, `slot-undercut`, `dovetail`, `3d-deburr`, `feedrate-optimization`, `avoidance`). **L22** → 2 scenarios (multi-body STEP rows/badges/Add Model menu; Browser Tools Preferred vs Other grouping). **L27** → 3 scenarios (Settings MCP token & guides `<= 1.0 px`; Project Properties custom material persistence; Post Profile clone & 4+ tabs `<= 1.0 px`). **L32** → 2 scenarios (Backplot 4 stock modes + banner; G-Code Preview split-by-tool & safety gate). **L37** → 2 scenarios (live bridge focuses all 7 entity kinds; background gen/sim/export completion). **L42 (`SIDE_EFFECT_UNDO` hidden in `When`!)** → 3 scenarios: single-part Lay Flat & Align Edge; multi-part Lay Flat & Align Edge; **standalone Undo scenario** restoring prior orientation in 1 step. **L47** → 3 scenarios (Command Palette op/view commands; bottom status bar `0` exotic glyphs; Diagnostics Log severity filter). **L52** → **3-row `Scenario Outline:`** over modal (`soft-jaw`, `fixture-plate`, `vector-import`) verifying preview toggles & `<= 1.0 px` drift. |
| `gui/app_shell_menus_and_picking.feature` | **6/6** (L7, L13, L19, L24, L29, L38) | **L7 (`SIDE_EFFECT_UNDO` hidden in `When`!)** → 5 scenarios: Setup menu adds setup/sketch; Operation commands add/duplicate/reorder with exact count; **standalone Undo scenario** (`Given an operation was deleted via menu`, `When I invoke undo`, `Then op count & identity restore`); View menu display flags/units/theme; Project Properties modal rename & material `<= 1.0 px` drift. **L13** → 3 scenarios (6 dock panes & 8 inspector modes `<= 1.0 px` drift; Machinability diagnostics table + 1-click fix; Backplot panes + Activity Log). **L19** → 3 scenarios/outlines (async valid STEP/STL/`.chip`/`.chipz` counts; associative STEP reload; **4-row `Scenario Outline:`** over damaged inputs asserting error banner & zero project mutation). **L24** → 5 scenarios (WCS picks; op geometry picks; sketch/keep-out picks; manual tab & measurement picks; transform handle drag). **L29** → 4 scenarios sharing MCP workspace prefix (focus entities; toggle display modes; backplot diagnostics; negative invalid requests `0` mutations). **L38** → 2 scenarios (Sample Gallery filter narrows cards `<= 1.0 px`; opening sample loads tab). |
| `gui/operation_inspector_tabs_and_passes.feature` | **4/4** (L7, L13, L19, L25 — ALL High) | **L7** → 3 scenarios (cutter + material preset derives speeds/feeds; coupled RPM/SFM/feed/chipload with chipload lock & coolant; reset overrides restores baseline). **L13** → 4 scenarios (3D boundary mode & containment; 2D pocket/contour cutting area; rotary axial/angular window; shared keep-out region link). **L19** → **9-row `Scenario Outline:`** over 2.5D/specialty `<strategy>` asserting exact updated strategy fields. **L25** → 3 scenarios (3D/deburr/rotary pass fields; Z-height references/offsets; linking ramp/helix/lead parameters). |
| `gui/setup_inspector_tabs_and_fixtures.feature` | **5/5** (L7, L16, L26, L32, L38 — ALL High) | **L7** → **4-row `Scenario Outline:`** over stock mode + 1 carryover/rounding scenario asserting exact resolved dimensions. **L16** → 3 items: target bodies & WCS flips/clocking; **4-row `Scenario Outline:`** over WCS origin source (`stock-box`, `model-box`, `cad-feature`, `fixture-datum-pin`); legacy pose migration. **L26** → **8-row `Scenario Outline:`** over fixture type (asserting finite resolved bounds) + 1 fixture CRUD scenario (duplicate/toggle/remove counts). **L32** → 3 scenarios (plate preset pitch/dims; snapped pins & clamps validation; hardware removal count). **L38** → 3 scenarios (part inclusion toggle; XY non-overlapping arrangement; per-part handle mode & orientation preset). |
| `gui/tool_library_and_browser_context_menus.feature` | **4/4** (L7, L12, L21, L27 — ALL High) | **L7** → **Scenario Outline:** over cutter profiles/undercut templates (2D schematic + `<= 1.0 px` drift) + 1 scenario for units/spindle-direction/thread-pitch sync. **L12** → 4 scenarios (scope filters & search; clone built-in & preset CRUD; sync embedded project tool; in-use delete guard Cancel vs Confirm). **L21** → **6-row `Scenario Outline:`** over browser node category (`project-root`, `models`, `sketches`, `sketch-entities`, `keep-out-regions`, `tools`). **L27 (`SIDE_EFFECT_UNDO` hidden in `When`!)** → 4 scenarios: Setup context menu CRUD/reorder; Operation context menu suppress/hide/reorder/duplicate/delete; Fixture context menu CRUD; **standalone Undo scenario** reverting browser context-menu mutation. |
| `gui/settings_machine_gcode_and_simulation_ui.feature` | **8/8** (L7, L12, L17, L22, L28, L34, L40, L46) | **L7** → **3-row `Scenario Outline:`** over Settings section (`appearance-units`, `viewport-simulation`, `machines-mcp`) with `<= 1.0 px` drift. **L12** → 3 scenarios (Machine Manager search/tabs; clone/edit/assign machine; delete custom machine restores count). **L17** → 3 scenarios (split-by-tool tab count; post profile dialect switch; hazard safety-gate modal `<= 1.0 px`). **L22** → 2 scenarios (playback transport/scrub timeline progress; tolerance adjust/reset metrology cards). **L28 + L34 + L40** → consolidate into **1 3-row `Scenario Outline:`** over `<heatmap_mode>` (`error-deviation`, `cutting-speed`, `surface-finish`) asserting legend scale ticks + non-blank capture with `> 0` diff pixels vs baseline. **L46** → **4-row `Scenario Outline:`** over viewport capture mode (`daylight-ghost`, `fixture-plate-grid`, `rotary-sector`, `active-transform-handle`). |
| `gui/workholding_wizards_and_sketch_editor.feature` | **5/5** (L7, L13, L19, L25, L30) | **L7 + L13 + L19 (`3` hidden-in-`When` `SIDE_EFFECT_UNDO` cases!)** → consolidate into **two 3-row `Scenario Outline:`** blocks over `<wizard>` (`dowel-flip`, `soft-jaw`, `fixture-plate`): (1) apply wizard → preview banner, `<= 1.0 px` drift, modal closes, setup count increases & fixtures/sketches added; (2) **standalone Undo outline** (`Given the <wizard> workholding wizard has been applied`, `When I invoke undo`, `Then setup count & project state restore to baseline`). **L25** → 3 scenarios (9 primitive editors & 2 typography modes rebuild regions; snap/construction/layer/Look-at-Sketch toggles; quick primitives & quick operations). **L30** → 2 scenarios (Vector Import modal preview+commit vs Mesh Import modal preview+commit). |

---

### B. Remaining `20` Flagged GUI Feature Files (`13` High, `21` Med, `19` Low = `53` Flagged)

| File | Flagged (Line) | Concrete Remediation Plan |
| :--- | :--- | :--- |
| `gui/nesting_patterns_and_shared_tabs_ui.feature` | **3/3** (L7, L16, L23) | See Featured Rewrite Pattern above (`$dx`/`$dy`/`$radius`/`$offset` + Measure-tool distance assertions + standalone Undo scenario). |
| `gui/inspectors_and_modals.feature` | **9/9** (L8, L17, L26, L34, L41, L50, L59, L66, L74) | **Extract `3` `SIDE_EFFECT_UNDO` cases (L8, L17, L41):** L8 → 3 scenarios (browse 2.5D/specialty passes; edit stepdown marks `OutOfDate`; **standalone Undo**); L17 → 3 scenarios (browse 3D/4-axis passes; edit stepover; **standalone Undo**); L26 → 2 scenarios (5 shared inspector tabs; Advisor 1-click fix); L34 → 5 tab scenarios (`Stock`, `Heights`, `Fixtures/Plate`, `Rotary`, `Part Placement`); L41 → 5 scenarios (cutter CRUD, material preset, Fusion import, embed tool, **standalone Undo**); L50 → 2 scenarios (Machine Manager vs Post-Processor readonly + CRUD); L59 → 2 scenarios (Settings vs Project Properties); L66 → 3-row wizard `Scenario Outline:` + Mesh Import + Vector Import; L74 → 3 scenarios (grid snap, dimension edit, construction role toggle). |
| `gui/workspace_shortcuts_and_gizmos.feature` | **5/6** (L8, L15, L22, L34, L44) | L8 → 3 scenarios (Simulation Timeline scrub; G-Code Preview lines; Diagnostics Log filter/clear); L15 → 2 scenarios (tool/stock backplot overrides; exiting Backplot leaves open project untouched); L22 → 4 scenarios (Cheatsheet & About `<= 1.0 px`; Command Palette; menus/toolbar/shortcuts; Escape cancellation cascade); **L34 (`SIDE_EFFECT_UNDO`)** → 4 scenarios (snapped drag by `$step`; **standalone Undo** reverting drag in 1 step; Shift-bypass & Z-rotation; Keep-Out Inspector radial/axial clearance edits); L44 → 4 scenarios (27-point origin pick; ViewCube snap; reach legend; interactive manual holding tab add/remove). |
| `gui/browser_controls_and_menus.feature` | **3/4** (L14, L24, L34) | L14 → 2 scenarios (keep-out suppression hover/click vs single/multi-setup row hover); **L24 (`SIDE_EFFECT_UNDO`)** → 3 scenarios (Escape cancels rename; Enter commits rename; **standalone Undo** restores original name); **L34 (`SIDE_EFFECT_UNDO`)** → 6 scenarios (apply/suppress keep-out; duplicate setup; sync embedded tool marks `OutOfDate`; duplicate fixture; collapse/expand all; **standalone Undo** reverting browser context-menu mutation). |
| `gui/desktop_camera_navigation_and_panels.feature` | **8/11** (L7, L13, L19, L25, L31, L37, L43, L48) | L7 → 2 scenarios (standard camera axis alignment vs perspective/orthographic toggle); L13 → `Scenario Outline:` over mouse presets asserting non-zero orbit/pan/zoom deltas; L19 → 3 scenarios (arrow focus/expand; rename shortcut; delete shortcut); L25 → 2 scenarios (Lay Flat `+Z` vs Align Edge); L31 → 2 scenarios (toe clamp click vs cylindrical keep-out click); L37 → **5-row `Scenario Outline:`** over interactive sketch shape; L43 → 2 scenarios (save/reload prefs vs reset dock layout); L48 → 2 scenarios (Command Palette execution vs Post-Processor profile tabs `<= 1.0 px`). |
| `gui/tabbed_multi_project_workspace.feature` | **3/5** (L7, L27, L37) | L7 → 2 scenarios (zero-tab main-window Welcome view with 0 modals vs opening saved project creates tab 1); L27 → 4 scenarios (clean tab closes unprompted; dirty Cancel keeps tab; dirty Discard closes without saving; final dirty Save writes disk & returns to Welcome view `tabs == 0`); L37 → 2 scenarios (Light/Dark tab bar `<= 1.0 px` drift & `0` exotic glyphs vs `Close All Tabs` dirty prompts returning to Welcome view). |
| `gui/drawing_group_scaling_ui.feature` | **3/3** (L7, L13, L20) | L7 → tighten with `$scale` variable asserting scaled preview W/H and `(0, 0)` center; **L13 (`SIDE_EFFECT_UNDO`)** → 2 scenarios (group scale/move/rotate updates bounds by exact deltas; **standalone Undo** restores pre-transform bounds); L20 → split into 2 stability checks (or fold `<= 1.0 px` & `0` exotic glyphs into L7 and L13). |
| `gui/viewport_transform_gizmo_and_placement.feature` | **3/4** (L7, L14, L21) | L7 → tighten to assert Translate/Rotate handle activation and inactive state after Escape; **L14 (`SIDE_EFFECT_UNDO`)** → 2 scenarios (snapped drag moves by integer multiples of snap step; **standalone Undo** reverts drag in 1 step); L21 → 2 scenarios (pivot switch to `part-center`/`bottom-center`/`wcs-origin` vs 2D grid arrangement non-overlapping rows/cols). |
| `gui/viewport_capture_and_gizmo_rendering.feature` | **3/4** (L13, L19, L25) | Tighten L13, L19, L25 `Then`s (matching clean L7) to assert non-blank shaded render with `> 0` diff pixels vs baseline. |
| `gui/project_session_and_measurement.feature` | **2/3** (L7, L25) | L7 → 3 scenarios (dirty close shows prompt; save clears dirty flag; discard closes unprompted); **L25 (`SIDE_EFFECT_UNDO`)** → 3 scenarios (Measure tool reports `$gap` & applies bottom height; **standalone Undo** reverts bottom height; Escape clears & shortcut toggles measure mode). |
| `gui/mcp_multi_agent_connections.feature` | **2/3** (L13, L23) | **Eliminate both `When->Then->When` oscillations:** L13 → `Given ... has 1 active connection / When I connect 1 external automation agent / Then displays 2 active connections`; L23 → 2 scenarios (`2 -> 1` active connection; `1 -> 0` active connections). |
| `gui/gui_mcp_bridge_workflows.feature` | **2/4** (L17, L27) | **L17 (`SIDE_EFFECT_UNDO`)** → 2 scenarios (agent creates op/fixture/keep-out incrementing counts by 1; **standalone Undo/Redo scenario**); L27 → tighten `Then` (`UpToDate` with `> 0` cutting moves, finite positive removed volume & cycle time). |
| `gui/browser_tree_and_reordering.feature` | **1/2** (L12) | Split into 2 scenarios (same-section drag updates indices & focus vs cross-section drop leaves indices unchanged). |
| `gui/expression_input_and_units.feature` | **1/1** (L7) | Split positive vs negative into 2 scenarios (mixed-unit/variable formula evaluates exact mm vs invalid syntax reports parse error & preserves stored value). |
| `gui/machine_switch_tool_swap.feature` | **1/1** (L7) | **Extract `SIDE_EFFECT_UNDO`:** 2 scenarios (confirming switch swaps tools, marks `OutOfDate`, prunes unused; **standalone Undo** restores source machine, original op tools, & pruned tools). |
| `gui/mcp_agent_status_indicator.feature` | **1/4** (L21) | Split into 2 scenarios (explicit disconnect -> `0` connections, server running vs idle session expiry -> `0` connections, server running). |
| `gui/pocket_inspector_parity.feature` | **1/1** (L8) | Split into 2 scenarios (3D Waterline Passes tab stepdown visibility vs 2D Pocket Linking tab finish-wall lead visibility). |
| `gui/undo_redo_document_history.feature` | **1/1** (L7) | Split into 2 scenarios (Undo restores prior state & Redo re-applies vs branching edit after Undo empties Redo stack). |
| `gui/viewport_picking_and_camera.feature` | **1/1** (L7) | Convert into a **2-row `Scenario Outline:`** over `<target_role>` (`cutting-targets`, `keep-out-targets`). |
| `gui/workspace_polish_and_status_bar.feature` | **1/4** (L23) | Split into 2 scenarios (stopped server click -> Listening + `<= 1.0 px` drift; `Given` running server click -> Stopped + `<= 1.0 px` drift). |

---

## Complete `18`-Case GUI `SIDE_EFFECT_UNDO` Extraction Checklist

Every single one of the `18` GUI `SIDE_EFFECT_UNDO` scenarios MUST become a clean standalone `When`-as-`Given` Undo scenario (`Given <baseline + applied edit>, When I invoke undo, Then <exact pre-edit state restored>`):
1. `app_shell_menus_and_picking.feature:7` *(hidden in `When`)*
2. `browser_controls_and_menus.feature:24`
3. `browser_controls_and_menus.feature:34`
4. `desktop_toolbar_overlays_and_panels_p45.feature:42` *(hidden in `When`)*
5. `drawing_group_scaling_ui.feature:13`
6. `gui_mcp_bridge_workflows.feature:17`
7. `inspectors_and_modals.feature:8`
8. `inspectors_and_modals.feature:17`
9. `inspectors_and_modals.feature:41`
10. `machine_switch_tool_swap.feature:7`
11. `nesting_patterns_and_shared_tabs_ui.feature:7`
12. `project_session_and_measurement.feature:25`
13. `tool_library_and_browser_context_menus.feature:27` *(hidden in `When`)*
14. `viewport_transform_gizmo_and_placement.feature:14`
15. `workholding_wizards_and_sketch_editor.feature:7` *(hidden in `When`)*
16. `workholding_wizards_and_sketch_editor.feature:13` *(hidden in `When`)*
17. `workholding_wizards_and_sketch_editor.feature:19` *(hidden in `When`)*
18. `workspace_shortcuts_and_gizmos.feature:34`

---

## Verification Commands

- `cargo test --locked -p chip-bdd --lib` (including `p48_m5_negative_tests.rs`)
- `cargo test --locked -p chip-bdd --test honesty_guards` (`16/16` passing; `0` remaining allowlist entries across all `9` domains and all `8` Phase 48 static checks!)
- `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
- `python3 scripts/update_progression.py --check-step-stats-parity`
- `cargo clippy --locked -p chip-bdd --all-targets -- -D warnings`
- Verify every touched `.rs` file is strictly `<= 2,500` LOC (especially decomposed `browser_and_undo.rs` and `shell_picking.rs`).
