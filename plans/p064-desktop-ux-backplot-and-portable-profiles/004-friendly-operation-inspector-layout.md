[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m4 — Friendly Operation Inspector Layout, Procedural Diagrams, & Progressive Disclosure

**Wave:** 4 *(Sequential — runs after `p64-m3` lands on the Phase 64 branch)*
**Branch / Worktree:** `phase-64-m4` / `../ChipCutter-wt-p64-m4`

---

## 1. Bottom Line & Goal

Make the Operation Inspector immediately approachable and visually scannable by pinning a compact **Operation Summary & Health Strip** above all five tabs (`Tool | Geometry | Heights | Passes | Linking`), rendering four fixed-height procedural `ThemeTokens`-only `egui::Painter` parameter diagrams (`crates/chip-gui/src/widgets/diagrams.rs`), placing strategy-specific pass controls first on `[Passes]`, and tucking unconfigured secondary/advanced cards cleanly "below the fold" with progressive disclosure (auto-expanding whenever configured or active) — while updating `GuiDriver` (`crates/chip-bdd/src/driver/gui/inspector_coverage/operation_inspector.rs`) so all pre-existing Operation Inspector BDD scenarios pass with **`0` `.feature` removals** and **`0` `ui_hygiene_guards` regressions**.

---

## 2. Architecture & Design Invariants

### 2.1 Pinned Operation Summary & Health Strip (`crates/chip-gui/src/panels/operation_inspector/mod.rs`)
Render a compact, fixed-height summary strip persistently above the five Operation Inspector tabs:
- **Clickable Status & Machinability Badge:** Surfaces the active status (`Clean`, `Dirty`, `Needs Re-Pick`, or highest active Machinability Advisor severity `WARN` / `CRITICAL`). Clicking navigates directly to the actionable tab (`[Geometry]` for `Needs Re-Pick`, `[Tool]` / Machinability card for `WARN`/`CRITICAL`).
- **Clickable Assigned Tool Chip:** Displays tool number, diameter in active `DisplayUnit`, and cutter kind (for example `T1 6.0 mm Flat`, ASCII-clean with zero exotic glyphs); clicking switches directly to the `[Tool]` tab.
- **Key Cut Telemetry Summary:** Compact single-line readout of spindle RPM, cutting feedrate (in active `DisplayUnit`), and Z cutting range (`Top -> Bottom`) or rotary radial range (`R_top -> R_bot`) for 4th-axis operations.

### 2.2 Procedural `ThemeTokens`-Only `egui::Painter` Diagrams (`crates/chip-gui/src/widgets/diagrams.rs`)
All four diagrams are drawn purely with `egui::Painter` primitives using `ThemeTokens` semantic colors (zero raw `Color32::from_rgb` outside tokens, complying with `ui_hygiene_guards`), strict fixed vertical heights (guaranteeing `<= 1 px` 10-frame layout stability), pure ASCII labels (zero exotic Unicode glyphs), and WCAG-AA legibility in both Dark and Light themes:
1. **Z-Height Clearance Stack Diagram (`[Heights]` tab top):**
   - Planar/3-axis operations: labeled horizontal reference planes (`CLR`, `RET`, `FEED`, `TOP`, `BOT`) overlaid against stock and part cross-section bands with `DisplayUnit`-formatted offsets.
   - 4th-axis rotary operations: concentric radial clearance rings (`R_CLR`, `R_RET`, `R_FEED`, `R_TOP`, `R_BOT`) around the stock/rotary axis.
2. **Cut Engagement & Stepdown/Stepover Schematic (`[Passes]` tab top):**
   - Axial stepdown cross-section showing `ap` depth passes + bottom stock-to-leave alongside a radial `ae/D` engagement arc, 3D ball-nose cusp height `h` preview (for ball/tapered-ball finishing), or chamfer bevel profile (for Chamfer/Deburr operations).
3. **Compact Spindle Load & Tip Deflection Meter Bars (`[Tool]` tab / `Machinability` card):**
   - Horizontal thresholded bar meters for `Spindle Load %` and `Tip Deflection (%D)` colored semantically (`success`, `warning`, `error` from `ThemeTokens`) with numeric percentage readouts.
4. **Entry & Lead-In Mini-Schematic (`[Linking]` tab top):**
   - Visualizes active entry mode (helical coil, zig-zag ramp, straight plunge, or pre-drill pilot) paired with tangent lead-in arc and finish-wall seam overlap when enabled.

### 2.3 Strategy-First `[Passes]` Ordering & Progressive Disclosure ("Below the Fold")
- **Strategy-First `[Passes]` Order (`panels/operation_inspector/passes_tab/`):** Render the operation's strategy-specific primary card first (for example, `Pocket Clearing`, `Adaptive Clearing`, `Contour Profile`, `3D Scallop`, `Drilling Cycle`, `Thread Milling`, `Rotary Passes`), followed by `Depth Passes & Stock to Leave`.
- **Default-Collapsed Secondary / Advanced Cards (Auto-Expanded When Active or Overridden):**
  - `[Tool]` tab: `Advanced Feeds & Overrides` (collapsed unless any lead/plunge/ramp/retract override is explicitly active).
  - `[Passes]` tab: `Rest Machining` (collapsed when `Off`, auto-expanded when enabled), `4th-Axis Indexing / Wrapping` (collapsed when `None`, auto-expanded when indexed/wrapped/simultaneous), 3D kernel tuning / smoothing sub-controls (collapsed when at defaults).
  - `[Linking]` tab: `Holding Tabs` (collapsed when disabled / `0` tabs, auto-expanded when tabs exist).
  - Bottom diagnostic card: `Toolpath Geometry & Clearance Inspector` (collapsed by default).
- **Deterministic Headless Disclosure State & `GuiDriver` Compatibility:**
  - Use stable, named `egui::CollapsingHeader` / `section_card` IDs keyed cleanly by `(op_id, section_slug)` so user expand/collapse toggles persist across frames without layout drift.
  - Update `GuiDriver` in `crates/chip-bdd/src/driver/gui/inspector_coverage/operation_inspector.rs` (via real `UiDriver` clicks on the disclosure header) to expand secondary cards when existing scenarios drive them, keeping **`0` pre-existing `.feature` edits or removals** and **`0` `When`-action `ProjectCommand` shortcuts**.

---

## 3. Crate & File Ownership

- `crates/chip-gui/src/widgets/{mod.rs, diagrams.rs}`
- `crates/chip-gui/src/panels/operation_inspector/{mod.rs, tool_tab.rs, heights_tab.rs, passes_tab/, linking_tab.rs, machinability_card.rs, toolpath_inspector_card.rs, tests.rs}`
- `behavior/gui/friendly_operation_inspector_visuals.feature`
- `crates/chip-bdd/src/driver/gui/inspector_coverage/operation_inspector.rs`
- `crates/chip-bdd/src/{driver/gui/, steps/, negative_tests/}`

---

## 4. Incoming `@ignore` BDD Scenarios Untagged by `p64-m4`

All `7` scenarios (`28` expanded rows) in [`behavior/gui/friendly_operation_inspector_visuals.feature`](../../behavior/gui/friendly_operation_inspector_visuals.feature):

1. `Pinned Operation Summary and Health Strip remains visible across the <tab> operation inspector tab` (`tool`, `geometry`, `heights`, `passes`, `linking`)
2. `Clicking the assigned tool chip in the Operation Summary Strip navigates to the Tool tab`
3. `Procedural <diagram_kind> diagram renders with fixed height within 1 px drift and zero exotic glyphs in <theme> theme` (`z-height-clearance-stack` × `{dark, light}`, `rotary-radial-clearance-stack` × `{dark}`, `cut-engagement-stepdown` × `{dark, light}`, `spindle-load-deflection-bars` × `{dark}`, `entry-lead-in-schematic` × `{dark, light}`)
4. `Passes tab places the strategy-specific primary card ahead of Depth Passes and Stock to Leave`
5. `Unconfigured secondary <section_kind> card starts collapsed by default in the Operation Inspector` (`advanced-feeds`, `rest-machining`, `rotary-indexing`, `holding-tabs`, `toolpath-clearance-inspector`)
6. `Expanding a collapsed <section_kind> disclosure card reveals its controls without layout drift` (`advanced-feeds`, `rest-machining`, `rotary-indexing`, `holding-tabs`, `toolpath-clearance-inspector`)
7. `Configured active <section_kind> card auto-expands when opening the Operation Inspector` (`rest-machining`, `holding-tabs`, `rotary-indexing`)

Back every new `Then` verifier with deterministic negative unit tests (`assert_rejects_mutations!`) in `crates/chip-bdd/src/negative_tests/operation_inspector_visuals.rs`.

---

## 5. Verification Commands

```bash
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --test ui_hygiene_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver gui --filter "friendly_operation_inspector_visuals|operation_inspector_tabs_and_passes|pocket_inspector_parity|inspectors_and_modals" --fail-on-unsupported
```
