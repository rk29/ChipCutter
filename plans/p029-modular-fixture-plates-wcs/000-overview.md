[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 29 — Modular Fixture Plates, Dowel-Pin Registration, & Probed-Pin WCS Workflows (Completed — M106–M110)

Bring first-class modular fixture plates (SMW-style metric & imperial threaded/reamed grids), grid-snapped dowel pins and low-profile bolt-down clamps, guided vise-to-fixture-plate dowel-flip workflows for rough stock, and probed dowel-pin WCS origins/offset callouts across the core CAM/post engine, CLI, desktop GUI, 3D viewport, and all three BDD test drivers (`in-process`, `cli`, `gui`).

### Milestone 106 — Parametric Modular Fixture Plate Library, Grid-Snapped Pins & Clamps ([`106-fixture-plate-library.md`](106-fixture-plate-library.md))
- **Modular Plate Library & Grid Math (`chip-cam`):** Add `FixturePlatePreset` (`SmwMetric20mm`, `SmwImperialHalfInch`, `SmwImperialOneInch`, `SmwMicro10mm`, `Custom`), `FixtureKind::FixturePlate` with grid-snapped `FixturePlatePin` and `FixturePlateClamp` collections, deterministic grid snapping, and threaded-vs-reamed hole occupancy validation.
- **Watertight 3D Collision Solids & Keep-Outs (`chip-cam`, `chip-project`):** Generate watertight plate/pin/clamp solids in `resolve_fixture_body` for full-assembly `FlatBvh` collision checking, rapid lifting, and Z-slab 2D keep-out projection, plus `QuickFixturePreset::FixturePlate` mutations and project validation rules (`schema_version = 3` backward-compatible).

### Milestone 107 — Probed Dowel-Pin WCS Origin, Offset Callouts, & Post-Processor Headers ([`107-probed-pin-wcs.md`](107-probed-pin-wcs.md))
- **Non-Circular Pin WCS & Offset Readouts (`chip-cam`):** Add `WcsOriginMode::FixtureDatumPin { fixture_id, pin_id, z_datum }` (`StockTop | PlateTop | PinTop | StockBottom`) resolved cleanly before WCS translation in `Setup::resolve_with_sketches`, and expose `ProbedPinDatumSummary` on `ResolvedSetup` for both pin-anchored WCS and part-center WCS with a probed reference pin.
- **GRBL-Safe Setup-Sheet Callouts & Opt-In Probe Macros (`chip-post`, `chip-project`):** Extend `SetupPostInput` with optional `fixture_datum: Option<PostFixtureDatumSummary>` emitting `<= 80`-char datum/offset comments and opt-in dialect-aware probe macro headers (`Setup.emit_probe_datum_macro`), preserving 100% golden G-code byte parity when unset.

### Milestone 108 — Vise-to-Fixture-Plate Dowel Flip Wizard ([`108-plate-flip-wizard.md`](108-plate-flip-wizard.md))
- **Guided Rough-Stock Multi-Setup Planner (`chip-project`):** Add `FixturePlateWorkflowConfig` / `FixturePlateWorkflowPlan` automating Setup 0 (vise dowel pre-boring at exact `N × grid_pitch`), Setup 1 (fixture-plate transfer with flip-invariant dowel pins, auto-placed clear bolt-down clamps, probed-pin WCS, optional localized facing window, and optional perimeter holding tabs), and Setup 2 (180°-flipped fixture-plate setup with verified reamed-hole flip invariance and Tri-Dexel carryover stock).
- **Atomic Application (`chip-project`):** Add `apply_fixture_plate_workflow_plan` wiring sketches, shared avoid regions, fixtures, carryover links, and dirty flags atomically.

### Milestone 109 — CLI Parity, Desktop GUI Inspector/Wizard, & 3D Viewport Visualization ([`109-plate-cli-gui.md`](109-plate-cli-gui.md))
- **CLI Authoring Parity (`chip-cli`):** Add boxed `workholding add-plate|add-pin|add-plate-clamp|plate-flip-wizard` subcommands, `setup set-wcs --origin fixture-pin`, and `setup inspect --json` probed-pin datum summaries while maintaining `size_of::<Cli>() <= 64` and the debug `768 KiB` Windows stack guard.
- **Desktop GUI, Viewport, & Headless API (`chip-gui`):** Add the Fixtures Tab plate/pin/clamp editor, WCS Tab `Fixture Datum Pin` controls + live XY offset readout, `FixturePlateWizardModalState`, 3D viewport plate grid-hole & probed-pin datum gizmos, and dialog-free `headless_api.rs` hooks.

### Milestone 110 — Multi-Driver Behavioral Verification, Sample Project, Tutorial, & Docs Sync ([`110-plate-bdd-tutorial.md`](110-plate-bdd-tutorial.md))
- **3-Driver BDD Coverage (`behavior/`, `chip-bdd`):** Add persona-grounded Gherkin scenarios (`behavior/setups/modular_fixture_plates.feature`) wired across `InProcessDriver`, `CliDriver`, and `GuiDriver`, keeping `bdd-report --driver all --fail-on-unsupported` at **`0` Not Yet Supported** across `CHIP_BDD_SEEDS=3`.
- **Sample, Tutorial, & Spec Sync (`chip-demos`, `docs/`, `specs/`, `README.md`):** Add a checked-in modular fixture-plate dowel-flip sample project and tutorial guide, and synchronize specs `03`, `07`, `08`, `09`, `10`, `12` and `README.md`.
