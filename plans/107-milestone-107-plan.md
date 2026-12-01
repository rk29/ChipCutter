# Milestone 107 Implementation Plan — Probed Dowel-Pin WCS Origin, Offset Callouts, & Post-Processor Headers

## Goal

Enable machinists to anchor a Setup WCS directly to any named dowel pin on a modular fixture plate (or keep part/stock center as WCS zero while displaying the exact XY offset from a 3D-probed reference pin), emit GRBL-safe Setup Sheet datum callouts and optional opt-in probe macro headers in `chip-post`, and preserve 100% byte-for-byte golden G-code parity for all existing projects.

---

## Proposed Changes

### 1. Non-Circular Probed-Pin WCS Resolution (`crates/chip-cam/src/wcs.rs`, `setup.rs`)
- **Extend `WcsOriginMode` (`crates/chip-cam/src/wcs.rs`):**
  - Add `PinWcsZDatum` (`#[serde(rename_all = "snake_case")]`):
    - `StockTop` (default — probe XY on reference dowel pin, touch off Z on stock top)
    - `PlateTop` (probe XY on pin, touch off Z on precision fixture plate surface)
    - `PinTop` (probe XY + Z directly on precision-ground pin top)
    - `StockBottom` (equivalent to `PlateTop` when billet sits flush on the plate)
  - Add `WcsOriginMode::FixtureDatumPin { fixture_id: String, pin_id: String, #[serde(default)] z_datum: PinWcsZDatum }`.
  - Update `describe_wcs_origin(&WcsConfig)` to emit human-readable descriptions (e.g., `"Fixture Pin 'Pin A' (col=2, row=1) @ Stock Top"`).
- **Non-Circular Resolution Order in `Setup::resolve_with_sketches` (`crates/chip-cam/src/setup.rs`):**
  - Today, `Setup::resolve_with_sketches` resolves `WcsOriginMode` before `resolve_setup_fixtures` (because fixtures resolve against `stock_aabb_wcs`).
  - To prevent any circular dependency when `WcsOriginMode::FixtureDatumPin` is active:
    1. Resolve the rotated stock AABB in setup-local frame (centered at rotated stock/part reference before final WCS translation).
    2. Define `FixturePlate`'s grid origin (`origin_xy_stock_ref` / plate center offset relative to stock center in the rotated setup frame) and plate top Z (`z_top_ref` against rotated stock Z bounds) deterministically in the pre-translation frame.
    3. Compute the selected `FixturePlatePin`'s exact `(pin_x, pin_y)` and `z_datum` height in that pre-translation frame, and set the final WCS translation so that **`(pin_x, pin_y, z_datum)` maps to `(0.0, 0.0, 0.0)`** in WCS!
    4. When `resolve_setup_fixtures` runs afterward in WCS, translate the plate origin by the exact same WCS shift so the reference dowel pin sits at **`(0.0, 0.0)`** in WCS and every part face, stock bound, clamp, and toolpath is expressed in the probed-pin WCS frame!
    5. Handle Pure-2D (`FixedBox`) setups identically (lines `175-181` in `setup.rs`).
- **Probed-Pin Datum Offset Summary (`ProbedPinDatumSummary` on `ResolvedSetup`):**
  - Populate `ResolvedSetup::probed_pin_datum: Option<ProbedPinDatumSummary>` whenever either:
    - `WcsOriginMode::FixtureDatumPin` is active (`wcs_anchored_to_pin = true`, `pin_xy_wcs_mm = (0.0, 0.0)`), OR
    - Any enabled `FixturePlate` in the setup has a pin marked `is_reference_datum = true` (`wcs_anchored_to_pin = false`, `pin_xy_wcs_mm` = pin position in WCS, and `wcs_origin_from_pin_xy_mm = -pin_xy_wcs_mm` so the machinist can probe the pin and enter the exact `DX / DY` offset into their CNC controller!).
  - Fields: `fixture_id`, `fixture_name`, `pin_id`, `pin_name`, `grid_coord: GridCoord`, `grid_pitch_mm`, `pin_diameter_mm`, `z_datum`, `wcs_anchored_to_pin`, `pin_xy_wcs_mm`, `wcs_origin_from_pin_xy_mm`, `part_center_from_pin_xy_mm`, `stock_center_from_pin_xy_mm`, and `secondary_pins: Vec<ProbedSecondaryPinSummary>` (relative distance & angle from the primary reference pin for tramming/verification).
- **Opt-In Probe Macro Flag on `Setup` (`crates/chip-cam/src/setup.rs`):**
  - Add `#[serde(default, skip_serializing_if = "is_false")] pub emit_probe_datum_macro: bool` on `Setup` (defaults to `false`, preserving zero diff on existing `.chip.toml` files).

### 2. Post-Processor Setup-Sheet Datum Callouts & Opt-In Probe Macros (`crates/chip-post/`, `crates/chip-project/src/pipeline.rs`)
- **Extend `SetupPostInput` (`crates/chip-post/src/partition.rs`):**
  - Mirror the existing `rotary: Option<PostRotarySetup>` pattern by adding:
    - `pub fixture_datum: Option<PostFixtureDatumSummary>` (containing `fixture_name`, `pin_name`, `grid_col`, `grid_row`, `pin_diameter_mm`, `z_datum_label`, `wcs_anchored_to_pin`, `wcs_offset_from_pin_xy_mm`, `part_center_from_pin_xy_mm`, `display_units`, and `emit_probe_macro: bool`).
  - When `fixture_datum` is `None` (all existing projects without fixture-plate reference pins), **zero bytes change** in posted G-code—preserving 100% byte-for-byte golden G-code parity.
- **Structured Header Callouts (`crates/chip-post/src/emitter.rs`):**
  - In `emit_structured_header`, when `setup_in.fixture_datum` is `Some(datum)`, emit concise Setup Sheet comments formatted in the project's `display_units` (`mm` or `in`), strictly respecting `profile.max_line_length` (`<= 80` chars on GRBL/grblHAL!):
    - `( Datum Pin: <pin_name> grid (<col>,<row>) dia <D> )`
    - `( WCS from Pin: X<dx> Y<dy> | Z0: <z_datum> )` (or `( WCS Zero: At Datum Pin | Z0: <z_datum> )`)
    - `( Part Center from Pin: X<px> Y<py> )`
- **Opt-In Probe Macro Header Block (`crates/chip-post/src/emitter.rs`):**
  - Only when `datum.emit_probe_macro == true`, emit a clearly commented, controller-dialect-aware probing setup block right after the structured header (and before spindle start!):
    - Uses safe commented guidance + optional `M0` operator confirmation / `G10 L20` offset-application reference comments tailored to GRBL/grblHAL (`G38.2` boss-center probing instructions + `G10 L20 P<n> X<x> Y<y>`) vs LinuxCNC (`G38.2` + `G10 L20`), sanitized through `LineWriter` so control characters and `> 80` char lines are impossible.
- **Wire Pipeline (`crates/chip-project/src/pipeline.rs`):**
  - Populate `SetupPostInput.fixture_datum` from `ResolvedSetup.probed_pin_datum` + `setup.emit_probe_datum_macro` inside `post_process_project_setup`.
- **Validation (`crates/chip-project/src/validation.rs`):**
  - Emit a clear `ValidationSeverity::Error` if `WcsOriginMode::FixtureDatumPin` references a missing or disabled `fixture_id` or non-existent `pin_id` (instead of silently falling back to origin `(0, 0, 0)`).

---

## Verification Plan

- Unit tests in `crates/chip-cam`:
  - `WcsOriginMode::FixtureDatumPin` places the named pin at exact `(0.0, 0.0)` in WCS across all 4 `PinWcsZDatum` modes (`StockTop`, `PlateTop`, `PinTop`, `StockBottom`) and shifts part/stock/clamp coordinates consistently.
  - Non-anchored `is_reference_datum = true` pin computes exact `wcs_origin_from_pin_xy_mm` and `part_center_from_pin_xy_mm` offsets (both mm and inch display units).
  - Pure-2D `FixedBox` setup with `FixtureDatumPin` resolves deterministically without circularity.
- Unit tests in `crates/chip-post`:
  - `fixture_datum: None` leaves GRBL, grblHAL, and LinuxCNC outputs byte-for-byte identical.
  - `fixture_datum: Some(...)` emits datum callout comments strictly `<= 80` chars on GRBL (`max_line_length = 80`) and rejects control-char injection in pin/fixture names.
  - `emit_probe_macro: true` emits dialect-appropriate probe setup headers before spindle start without violating GRBL line-length limits.
- Unit tests in `crates/chip-project`:
  - Validation catches dangling/disabled `FixtureDatumPin` references.
- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo test --release --locked -p chip-cam -p chip-post -p chip-project -p chip-cli` (confirming all 21 golden G-code files match byte-for-byte!)
