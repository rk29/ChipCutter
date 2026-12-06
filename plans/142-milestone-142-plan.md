# Milestone 142 Implementation Plan — Workholding Parity: CLI Subcommands, MCP Schema/Executor, GUI Fixtures Tab, & Docs/Skill Sync

## Goal

Expose full authoring, inspection, and viewport parity for **V-Blocks (`4.5`)**, the **Inception Machines Low Profile Vise (`4.6`)**, and **Machinist Parallels & 1-2-3 Setup Blocks (`4.7`)** across all three user/automation surfaces—`chip-cli`, `chip-mcp`, and `chip-gui` (including `headless_api/workholding.rs`)—while keeping the Windows `768 KiB` CLI parser stack guard green and synchronizing `docs/cli-reference.{html,md}` and `skills/chipcutter-cli/references/workholding.md` with zero drift.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-cli`:
    - `crates/chip-cli/src/cli.rs` — add boxed `WorkholdingCommands` variants `AddVblock(Box<AddVblockArgs>)`, `AddParallels(Box<AddParallelsArgs>)`, `AddBlock123(Box<AddBlock123Args>)` and `#[inline(never)]` dispatch arms
    - `crates/chip-cli/src/commands/workholding.rs` (plus optional sibling `workholding_fixtures.rs` to keep file sizes modular) — extend `AddViseArgs` (`--preset generic|inception-low-profile`, `--jaw-mode serrated|step-smooth-3mm`, `--include-body` / `--no-body`), extend `SoftJawsArgs` (`--bolt-pattern inception-low-profile`), implement `run_workholding_add_vblock`, `run_workholding_add_parallels`, `run_workholding_add_block_123`, and include rich preset/elevation/orientation fields in `workholding list --json`
    - `crates/chip-cli/src/docgen/mod.rs` — verify curated category mapping & JSON examples include the new `workholding` subcommands
    - `docs/cli-reference.html` & `docs/cli-reference.md` — regenerated deterministically via `cargo run --locked -p chip-cli --example generate_cli_docs`
    - `skills/chipcutter-cli/references/workholding.md` — document `add-vblock`, `add-parallels`, `add-block-123`, `add-vise --preset inception-low-profile`, and `soft-jaws --bolt-pattern inception-low-profile`
  - `chip-mcp`:
    - `crates/chip-mcp/src/catalog/tools_schema.rs` — extend `workholding_add` JSON schema (`kind` enum + typed parameters for `vblock`, `parallels`, `block_123`, `vise_preset`, `jaw_mode`) and `workholding_wizard` (`bolt_pattern = "inception_low_profile"`)
    - `crates/chip-mcp/src/executor/setups_workholding.rs` — implement `workholding_add` dispatch for `vblock`, `parallels`, `block_123`, and `vise` preset/jaw-mode selection, plus enriched `workholding_list` JSON readouts
    - `crates/chip-mcp/tests/mcp_e2e.rs` — add unit/E2E coverage exercising `workholding_add` for V-block, Inception Low Profile Vise, parallels, and 1-2-3 blocks
  - `chip-gui`:
    - `crates/chip-gui/src/panels/setup_inspector/fixtures_tab.rs` (and optional `fixtures_editors.rs` helper module to keep `fixtures_tab.rs` clean) — add `+ Vise` preset menu (`Standard 4" Vise`, `Inception Low Profile (Serrated)`, `Inception Low Profile (3 mm Step)`), `+ V-Block`, `+ Parallels`, and `+ 1-2-3 Block` quick-add buttons plus strict two-column `inspector_grid` editors with live elevation/capacity readouts and atomic Undo
    - `crates/chip-gui/src/panels/workholding_wizards/soft_jaw.rs` — expose `SoftJawBoltPattern::InceptionLowProfile` in the Auto Soft-Jaw Wizard modal
    - `crates/chip-gui/src/panels/browser/context_menus.rs` — add `Inception Low Profile Vise`, `V-Block`, `Machinist Parallels`, and `1-2-3 Setup Block` entries to the Setup node right-click `Add Fixture` submenu
    - `crates/chip-gui/src/app/headless_api/workholding.rs` — add dialog-free headless API hooks (`add_vise_preset_headless`, `add_vblock_fixture_headless`, `add_parallels_fixture_headless`, `add_block123_fixture_headless`) with atomic Undo and `Dirty` invalidation
  - `chip-bdd` & `behavior/`:
    - `crates/chip-bdd/src/driver/` & `crates/chip-bdd/src/steps/` — wire `InProcess`, `CLI`, and `GUI` step bindings for all 5 expanded workholding scenarios
    - `behavior/setups/expanded_workholding_fixtures.feature` — remove `@ignore` tags from all 5 scenarios once passing across `InProcess`, `CLI`, and `GUI`
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Windows `768 KiB` CLI parser stack guard (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, `cli_parser_fits_inside_small_windows_stack` passing).
  - Byte-exact `cli_docs_parity` and 100% subcommand coverage in `cli_skill_parity`.
  - `ui_hygiene_guards` passing (zero exotic Unicode glyphs, unit-aware `drag_length_mm`, `ThemeTokens` colors only, zero raw `egui::Window::new` outside `ModalShell`).
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Zero edits to existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. CLI Workholding Subcommands & Stack-Safe Boxing (`chip-cli`)
- **Extend `chipcutter workholding add-vise`:**
  - `--preset <generic|inception-low-profile>` (default `generic`, preserving 100% backward compatibility with all existing scripts and BDD runs).
  - `--jaw-mode <serrated|step-smooth-3mm>` (default `serrated`; when `step-smooth-3mm` with `inception-low-profile`, activates the `3.0 mm` step smooth jaw shelf automatically unless overridden).
  - `--include-body` / `--no-body` (defaults `true` for `inception-low-profile`, `false` for `generic`).
  - When `--preset inception-low-profile` is passed and `--jaw-width`/`--jaw-height`/`--jaw-thickness`/`--grip-depth` are not explicitly overridden, populate the exact Inception Machines dimensions (`75 mm` width, `20 mm` height, `14 mm` thickness, `210 × 35 mm` body, `128 mm` max opening).
- **Add `chipcutter workholding add-vblock` (`Box<AddVblockArgs>`):**
  - Flags: `<project>`, `-o/--output`, `--setup`, `--name`, `--axis <x|y>` (default `x`), `--v-angle <deg>` (default `90.0`), `--width <mm>` (`50.0`), `--length <mm>` (`60.0`), `--height <mm>` (`40.0`), `--groove-depth <mm>` (`18.0`), `--stock-profile <round|square-diamond>` (default `round`), `--seat-mode <auto|explicit-z>` (default `auto`), `--bridge-clamp` / `--no-bridge-clamp`, `--offset-x`/`--offset-y`/`--z-offset`, `--clearance`, `--json`.
- **Add `chipcutter workholding add-parallels` (`Box<AddParallelsArgs>`):**
  - Flags: `<project>`, `-o/--output`, `--setup`, `--name`, `--preset <thin-eighth|thin-3mm|heavy-quarter|heavy-6mm|custom>` (default `thin-3mm`), `--axis <y|x>` (default `y`), `--width <mm>`, `--height <mm>`, `--length <mm>`, `--auto-space` / `--spacing <mm>`, `--z-ref <stock_bottom|stock_top|wcs_origin>`, `--z-offset <mm>`, `--clearance`, `--json`.
- **Add `chipcutter workholding add-block-123` (`Box<AddBlock123Args>`):**
  - Flags: `<project>`, `-o/--output`, `--setup`, `--name`, `--standard <imperial|metric>` (default `imperial`), `--orientation <1-up|2-up|3-up>` (default `1-up`), `--layout <single|riser-pair|end-stop>` (default `riser-pair`), `--x`/`--y <mm>`, `--pair-spacing <mm>`, `--yaw <deg>`, `--z-ref <stock_bottom|stock_top|wcs_origin>`, `--z-offset <mm>`, `--clearance`, `--json`.
- **Extend `chipcutter workholding soft-jaws`:**
  - Accept `--bolt-pattern inception-low-profile` (alias `inception`) alongside `none`, `kurt6`, `milo4`, `carvera`, and `custom`.
- **Regenerate Docs & Sync Agent Skill:**
  - Run `cargo run --locked -p chip-cli --example generate_cli_docs` to refresh `docs/cli-reference.html` and `docs/cli-reference.md`.
  - Document every new subcommand and flag cleanly in `skills/chipcutter-cli/references/workholding.md`.

### 2. MCP Tool Schema & Executor Parity (`chip-mcp`)
- Update `workholding_add` in `crates/chip-mcp/src/catalog/tools_schema.rs`:
  - `kind`: `["vise", "clamp", "spoilboard", "plate", "pin", "plate_clamp", "rotary", "model", "vblock", "parallels", "block_123"]`.
  - Add typed optional parameters:
    - Vise: `vise_preset` (`"generic" | "inception_low_profile"`), `jaw_mode` (`"serrated" | "step_smooth_3mm"`), `include_vise_body`.
    - V-Block: `v_angle_deg`, `axis` (`"x" | "y"`), `block_width_mm`, `block_length_mm`, `block_height_mm`, `groove_depth_mm`, `stock_profile` (`"round_bar" | "square_on_diamond"`), `bridge_clamp`.
    - Parallels: `parallels_preset` (`"thin_eighth_inch" | "thin_3mm" | "heavy_quarter_inch" | "heavy_6mm" | "custom"`), `clamp_axis`, `parallel_width_mm`, `parallel_height_mm`, `parallel_length_mm`.
    - 1-2-3 Blocks: `standard` (`"imperial_123" | "metric_255075"`), `orientation` (`"flat_1_up" | "on_edge_2_up" | "standing_3_up"`), `layout` (`"single" | "riser_pair" | "end_stop"`), `pair_spacing_mm`, `yaw_deg`.
- Implement corresponding handlers in `crates/chip-mcp/src/executor/setups_workholding.rs` returning resolved `aabb_wcs`, triangle count, and fixture-specific telemetry (e.g., Inception max jaw opening check, parallels stock elevation above bed, V-block seated Z).
- Update `workholding_wizard` (`soft_jaws`) to accept optional `bolt_pattern` including `"inception_low_profile"`.

### 3. Desktop GUI Fixtures Tab, Context Menus, & Headless API (`chip-gui`)
- **`fixtures_tab.rs`:**
  - Upgrade `+ Vise` to a clean dropdown menu (`+ Vise...`) offering `Standard 4" Machinist Vise`, `Inception Low Profile Vise (Serrated Jaws)`, and `Inception Low Profile Vise (3 mm Step Smooth Jaws)`.
  - Add `+ V-Block`, `+ Parallels`, and `+ 1-2-3 Block` quick-add buttons in the Workholding quick-add wrap bar (matching existing `+ Toe Clamp`, `+ Spoilboard`, `+ Fixture Plate`, `+ Rotary Module`).
  - Render aligned two-column `inspector_grid` + `InspectorForm` parameter cards for each new fixture kind:
    - **Vise (`ViseJaws`):** Preset selector (`Generic` | `Inception Low Profile`), reversible jaw mode toggle (`Serrated` | `3 mm Step Smooth`), body toggle (`210 x 35 mm` low-profile body), M6 `75-100 mm` mounting hint, and amber warning banner if stock clamping width exceeds `128 mm`.
    - **V-Block (`VBlock`):** Groove axis (`X` / `Y`), V-angle (`deg`), stock profile (`Round Bar` / `Square on Diamond`), seating mode (`Auto-Seat to Stock` / `Explicit Z`), block width/length/height & groove depth, and collapsible optional Bridge / Strap Clamp toggle & screw height.
    - **Machinist Parallels (`ParallelsPair`):** Standard preset picker (`1/8" Thin`, `3 mm Thin`, `1/4" Heavy`, `6 mm Heavy`, `Custom`), clamp axis, width/height/length, auto-spacing toggle, and live read-only **Stock Elevation / Through-Cut Clearance** summary row.
    - **1-2-3 Setup Blocks (`SetupBlock123`):** Standard toggle (`Imperial 1" x 2" x 3"` | `Metric 25 x 50 x 75 mm`), 3 orientation chips (`1" / 25 mm Up`, `2" / 50 mm Up`, `3" / 75 mm Up`), layout selector (`Single Block` | `Riser Pair` | `End Stop`), anchor XY / pair spacing / yaw angle, and Z datum reference.
- **Browser Context Menu & Soft-Jaw Wizard:**
  - Add all new quick fixtures to the Setup right-click `Add Fixture` submenu in `crates/chip-gui/src/panels/browser/context_menus.rs`.
  - Add `Inception Low Profile Vise (50 mm · M6)` option to the Auto Soft-Jaw Wizard modal (`crates/chip-gui/src/panels/workholding_wizards/soft_jaw.rs`).
- **Headless API (`crates/chip-gui/src/app/headless_api/workholding.rs`):**
  - Expose `add_vise_preset_headless`, `add_vblock_fixture_headless`, `add_parallels_fixture_headless`, and `add_block123_fixture_headless` with atomic Undo snapshots and scene cache invalidation.

---

## BDD Scenarios Planned

- **Untags 5 `@ignore` scenarios in `behavior/setups/expanded_workholding_fixtures.feature`** (wired across `InProcess`, `CLI`, and `GUI`; `11` → `6` Phase 37 `@ignore` scenarios remaining):
  1. `V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions` (`4.5`)
  2. `Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions` (`4.6`)
  3. `Low-profile vise reports a validation error when stock width exceeds maximum jaw opening` (`4.6`)
  4. `Matched machinist parallels elevate stock for through-cuts while guarding against cutter collisions into the parallels` (`4.7`)
  5. `1-2-3 setup blocks support stock in any of the three face-up orientations with collision guarding and project persistence` (`4.7`)

---

## Verification Plan

1. **CLI Stack Guard & Docs/Skill Parity:**
   - `cargo run --locked -p chip-cli --example generate_cli_docs`
   - `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
   - `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
2. **MCP & GUI Hygiene / Unit Tests:**
   - `cargo test --locked -p chip-mcp --test mcp_e2e`
   - `cargo test --locked -p chip-gui --test ui_hygiene_guards --test docs_samples_parity`
   - `cargo test --locked -p chip-gui setup_inspector`
3. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
