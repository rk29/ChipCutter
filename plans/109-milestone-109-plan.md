# Milestone 109 Implementation Plan — CLI Parity, Desktop GUI Inspector/Wizard, & 3D Viewport Visualization

## Goal

Expose the complete modular fixture plate, grid-snapped pin/clamp, probed-pin WCS, and vise-to-fixture-plate dowel flip workflow with 100% parity across the `chipcutter` CLI (respecting the Windows `768 KiB` parser stack guard), the desktop GUI (Fixtures Tab, WCS Tab, Wizard Modal, Project Browser, and 3D Viewport grid/datum overlays), and `ChipCutterApp`'s dialog-free headless API (`headless_api.rs`).

---

## Proposed Changes

### 1. Composable CLI Commands (`crates/chip-cli/`)
- **Stack Discipline (`crates/chip-cli/src/cli.rs`, `main.rs`):**
  - Box every new `*Args` payload under `WorkholdingCommands` and mark every command handler `#[inline(never)]`, keeping `std::mem::size_of::<Cli>() <= 64` and `std::mem::size_of::<Commands>() <= 32`.
  - Extend `cli_parser_fits_inside_small_windows_stack` in `crates/chip-cli/src/main.rs` to parse every new Phase 29 subcommand on a `768 KiB` debug stack.
- **Extend `chipcutter workholding` (`crates/chip-cli/src/commands/workholding.rs`):**
  - `workholding add-plate <proj> --preset <smw-20mm|smw-half-inch|smw-1in|smw-10mm|custom> [--pitch <mm>] [--size <WxD>] [--thickness <mm>] [--pattern <checkerboard|combined|rows>] [--origin-xy <X,Y>] [--z-ref <stock-bottom|stock-top|wcs-origin>] [--z-offset <mm>] [--name <label>] [--setup <id>] [-o <out>] [--json]`
  - `workholding add-pin <proj> --fixture <id> --grid <col,row> [--diameter <mm>] [--protrusion <mm>] [--name <label>] [--reference-datum] [--setup <id>] [-o <out>] [--json]`
  - `workholding add-plate-clamp <proj> --fixture <id> --grid <col,row> [--yaw <deg>] [--strap <LxWxH>] [--nose <mm>] [--name <label>] [--setup <id>] [-o <out>] [--json]`
  - `workholding plate-flip-wizard <proj> --preset <...> [--flip-axis <x|y>] [--pin-count <2|4>] [--pin-dia <mm>] [--pin-protrusion <mm>] [--pin-depth <mm>] [--clamp-count <2|4>] [--include-vise-prep <bool>] [--probed-pin-wcs <bool>] [--z-datum <stock-top|plate-top|pin-top|stock-bottom>] [--localized-facing <bool>] [--perimeter-tabs <bool>] [--emit-probe-macro] [--setup <id>] [-o <out>] [--json]`
  - Extend `workholding list --json` to include full fixture plate metadata (`preset`, `grid_pitch_mm`, `pins`, `clamps`, and slot validation status).
- **Extend `chipcutter setup` (`crates/chip-cli/src/commands/setup.rs`):**
  - Extend `setup set-wcs` with `--origin fixture-pin --fixture <id> --pin <id> [--z-datum <stock-top|plate-top|pin-top|stock-bottom>] [--emit-probe-macro <bool>]`.
  - Extend `setup inspect --json` to emit `probed_pin_datum: Option<ProbedPinDatumJson>` (pin name, grid coord, diameter, Z datum, `wcs_anchored_to_pin`, `wcs_offset_from_pin_xy_mm`, `part_center_from_pin_xy_mm`, `stock_center_from_pin_xy_mm`, and `secondary_pins`).

### 2. Desktop GUI — Inspector, Browser, Wizard Modal, & Viewport (`crates/chip-gui/`)
- **Setup Inspector — Fixtures Tab (`panels/setup_inspector/fixtures_tab.rs`):**
  - Add `+ Fixture Plate` quick-add dropdown/button (offering SMW 20 mm, SMW 1/2", SMW 1", SMW 10 mm, Custom).
  - Add a dedicated `FixtureKind::FixturePlate` inspector section: preset selector, grid pitch & slab dimensions, grid-snapped **Dowel Pins** table (name, `(col, row)` integer steppers with auto-snap to nearest reamed hole, diameter, protrusion, `Ref Datum` radio toggle, slot validation status badge, add/delete), and **Bolt-Down Clamps** table (name, `(col, row)` snapped to threaded holes, yaw slider/drag, strap dims, add/delete).
- **Setup Inspector — WCS Tab (`panels/setup_inspector/wcs_tab.rs`):**
  - Add `Fixture Datum Pin` to the `WcsOriginMode` selector with fixture plate dropdown, named pin dropdown, `Z Datum` dropdown (`Stock Top`, `Plate Top`, `Pin Top`, `Stock Bottom`), and `Emit Probe Macro Header` checkbox.
  - Display a live **Probed-Pin Datum Callout** card whenever either `FixtureDatumPin` is selected OR any plate pin is marked `is_reference_datum = true`—showing `Pin (col, row) / Ø`, `WCS Offset from Pin (DX, DY)`, and `Part Center from Pin (DX, DY)` in the active display unit (`mm` or `in`).
- **Workholding Wizard Modal (`panels/workholding_wizards/fixture_plate.rs`, `app/modals.rs`, `app/menus.rs`, `app/commands.rs`, `panels/browser/`):**
  - Add `FixturePlateWizardModalState` (`CommandId::OpenFixturePlateWizard`, `BrowserAction::OpenFixturePlateWizard`, `Workholding -> Vise-to-Fixture-Plate Dowel Flip Wizard...`).
  - Show live computed pin spacing (`N × pitch`), flip-invariance check badge, clamp hole assignments, and toggles for Vise Prep, Probed-Pin WCS, Localized Facing Window, Perimeter Holding Tabs, and Probe Macro Header.
  - Add `[Plate]` badge and `Add Fixture Plate` / `Vise-to-Fixture-Plate Wizard...` actions to the Project Browser `Fixtures` folder context menu (`panels/browser/setups_section.rs`, `context_menus.rs`).
- **3D Viewport Rendering (`crates/chip-gui/src/viewport/`):**
  - Render the `FixturePlate` slab, raised dowel pins, and bolt-down clamps through `build_fixture_shaded_mesh` (automatically synced by `viewport_sync.rs`), plus crisp grid-hole markers (`emit_fixture_wireframe_edges` / `gizmos/stock_wcs.rs`) visually distinguishing reamed dowel holes vs. threaded bolt holes on the plate surface.
  - Draw a distinct **Probed-Pin Datum Ring + Offset Callout** gizmo around the active reference pin (with a dashed line to WCS origin when WCS is offset from the pin).
- **Dialog-Free Headless GUI API (`crates/chip-gui/src/app/headless_api.rs`):**
  - Add `add_fixture_plate_headless`, `add_plate_pin_headless`, `add_plate_clamp_headless`, `set_probed_pin_wcs_headless`, and `run_fixture_plate_wizard_headless` exercising the exact same modal/inspector mutation paths without `rfd` dialogs or `$HOME/.config/chipcutter` side effects.

---

## Verification Plan

- Unit & integration tests in `crates/chip-cli`:
  - Debug `768 KiB` stack guard (`cargo test --locked -p chip-cli --bin chipcutter`) passes with `size_of::<Cli>() <= 64` and `size_of::<Commands>() <= 32`.
  - End-to-end CLI integration test exercising `workholding add-plate`, `add-pin`, `add-plate-clamp`, `setup set-wcs --origin fixture-pin`, `setup inspect --json`, `workholding plate-flip-wizard --json`, `generate`, `simulate`, and `build`.
- Unit tests in `crates/chip-gui`:
  - Headless modal/API tests for `FixturePlateWizardModalState` and `headless_api` fixture-plate/probed-pin methods.
  - Viewport fixture signature invalidation test confirming adding/moving a plate pin or clamp refreshes `fixture_meshes`.
- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo clippy -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
- `cargo deny check` & `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
- `cargo test --release --locked -p chip-cli -p chip-gui`
