# Milestone 110 Implementation Plan — Multi-Driver Behavioral Verification, Sample Project, Tutorial, & Docs Sync

## Goal

Lock in permanent **3-driver (`in-process`, `cli`, `gui`) behavioral parity** for all Phase 29 modular fixture-plate, dowel-pin registration, and probed-pin WCS workflows (`bdd-report --driver all --fail-on-unsupported` green with `0` Not Yet Supported), ship a checked-in sample project and illustrated tutorial guide, and synchronize all architecture specs and CLI documentation.

---

## Proposed Changes

### 1. Persona-Grounded BDD Feature Scenarios (`behavior/setups/modular_fixture_plates.feature`)
Author clean, domain-language Gherkin scenarios compliant with `behavior/RULES.md` (Rules 1–7, CNC Machinist persona, seeded parameterized inputs via `GenCtx`, zero internal type names):
1. **Modular fixture plate grid snapping & collision protection:** Adding an SMW `20 mm` (or `1/2"`) modular fixture plate, snapping precision dowel pins to reamed grid holes and low-profile clamps to threaded grid holes, rejecting misplaced hardware on incompatible hole types, and verifying full-assembly collision checking and rapid lifting protect both the plate, pins, and bolt-down clamps.
2. **Vise-to-fixture-plate dowel flip workflow with localized facing & perimeter tabs:** Starting from rough stock on a two-sided part, running the vise-to-fixture-plate dowel flip wizard to pre-bore grid-spaced (`N × grid_pitch`) dowel holes in a vise, transferring onto the modular plate with localized facing window + perimeter holding tabs in Setup 1, and flipping 180° onto flip-invariant reamed plate holes in Setup 2 with Tri-Dexel stock carryover and zero fixture or rapid-into-stock collisions.
3. **Probed dowel-pin WCS origin & G-code setup-sheet callouts:** Anchoring Setup WCS directly to a named reference dowel pin (`Stock Top` and `Plate Top` Z datums), verifying the pin sits at `(0, 0)` in WCS with shifted part/toolpath coordinates and GRBL-safe (`<= 80` char) setup-sheet datum header callouts.
4. **Part-center WCS with probed reference-pin XY offset & opt-in probe macro header:** Keeping part/stock center as WCS zero while marking a reference dowel pin, verifying exact `DX / DY` offset callouts in Setup inspection and posted G-code headers (plus opt-in probe macro headers on GRBL/LinuxCNC without altering non-plate golden outputs).

### 2. Full 3-Driver `BddDriver` Wiring (`crates/chip-bdd/`)
- **Expand `BddDriver` (`crates/chip-bdd/src/driver/mod.rs`):**
  - Add clean driver-neutral methods (`add_fixture_plate_with_hardware`, `set_probed_pin_wcs`, `run_fixture_plate_flip_wizard`) returning typed summaries (`DriverFixturePlateSummary`, `DriverProbedPinDatum`, `DriverPlateFlipOutcome`).
- **Implement across all 3 drivers:**
  - `InProcessDriver` (`driver/in_process.rs`): direct `chip-project` / `chip-cam` / `chip-post` calls.
  - `CliDriver` (`driver/cli.rs`): real `chip_cli::run_from_args(...)` invocations (`workholding add-plate`, `add-pin`, `add-plate-clamp`, `plate-flip-wizard`, `setup set-wcs --origin fixture-pin`, `setup inspect --json`, `generate`, `simulate`, `build`).
  - `GuiDriver` (`driver/gui.rs`): real `ChipCutterApp::new_headless(&ctx)` invocations via M109's `headless_api.rs` hooks.
- **Step Definitions & Negative Tests (`crates/chip-bdd/src/steps/`):**
  - Register steps cleanly in `steps/setups_ext.rs` (or `steps/fixture_plate.rs` mounted in `steps/mod.rs`) with focused negative-assertion unit tests proving the verifiers catch grid-parity violations, non-zero pin WCS drift, missing datum callouts, and fixture collisions.

### 3. Sample Project, Tutorial Guide, & Docs Sync (`crates/chip-demos/`, `docs/`, `specs/`, `README.md`)
- **Sample Project (`crates/chip-demos/`, `samples/`):**
  - Add a checked-in modular fixture-plate dowel-flip starter sample (`fixture-plate-dowel-flip`) demonstrating the 3-setup Vise → Plate Setup 1 → Flipped Plate Setup 2 workflow with probed-pin WCS and localized facing + tabs.
- **Tutorial Guide (`docs/tutorials/`):**
  - Add a concise, practical guide walking hobby/benchtop machinists through pre-boring dowel holes in rough stock, transferring to an SMW-style fixture plate, probing the reference dowel pin, and executing a zero-rezero 180° flip.
- **Specification & Reference Sync:**
  - Update `specs/03-setups-wcs.md` (modular fixture plates, grid-snapped hardware, `WcsOriginMode::FixtureDatumPin`, `ProbedPinDatumSummary`).
  - Update `specs/07-post-processor.md` (`PostFixtureDatumSummary` header callouts & opt-in probe macro contract).
  - Update `specs/08-ui-viewport.md` (Fixtures Tab plate editor, WCS probed-pin callout, Wizard modal, viewport grid/datum gizmos).
  - Update `specs/09-persistence-cli.md` & `README.md` (new `workholding add-plate|add-pin|add-plate-clamp|plate-flip-wizard` & `setup set-wcs --origin fixture-pin` CLI grammar).
  - Update `specs/12-behavior-testing.md` (updated scenario counts across all 3 drivers) and `specs/10-roadmap.md` (mark Phase 29 Completed).

---

## Verification Plan

- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo clippy -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
- `cargo deny check` & `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
- `cargo test --locked -p chip-cli --bin chipcutter` (debug `768 KiB` stack guard)
- `cargo test --release --locked --workspace` (all 19 crates + all 21 golden G-code regression files untouched & byte-for-byte green)
- `CHIP_BDD_DRIVER=all CHIP_BDD_SEEDS=3 cargo test --release --locked -p chip-bdd --test behavior_scenarios`
- `cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported` — MUST exit `0` with **`0` Not Yet Supported** across `in-process`, `cli`, and `gui`!
- Smoke-test `target/release/chipcutter workholding --help` and `plate-flip-wizard --help` outside the repository directory.
