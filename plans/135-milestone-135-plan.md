# Milestone 135 Implementation Plan — Full Screenshot Refresh, Parity Tests, Progression Finalization, Spec Sync, & Phase 35 Verification Gate

## Goal

Regenerate and visually verify every new and affected screenshot under headless Vulkan Lavapipe, lock in automated sample/tutorial/progression parity tests, finalize `docs/progression.html` & `docs/progression-analysis.md` against the final Phase 35 tree, synchronize all subsystem specifications, and pass the complete `AGENTS.md` §4 release verification gate with zero regressions:
1. **Sample Gallery Screenshot Capture & Refresh (`scripts/capture_sample_gallery.sh`):** Capture deterministic hero images, `480 px` thumbnails, and per-Setup / per-Operation simulation frames for all 7 new M132 samples (`rotary-crankshaft-fixture`, `rotary-b-axis-fixture`, `multi-setup-oriented-stock`, `aluminum-6063-deep-bore`, `triple-helix-overhang`, `reach-measure-bosses`, `yup-stl-rescue`), plus refresh `fixture-plate-dowel-flip` (capturing the Phase 34 `SMW Metric 20mm` `Staggered Combined` plate & opposing clamps) and `docs/images/chipcutter-gui.png` if layout/chrome changed.
2. **Tutorial Screenshot Capture & Refresh (`scripts/capture_tutorial_screenshots.sh`):** Wire Tutorial `27` (`27-modular-fixture-plates-dowel-flip`) and all 6 new Tutorials `28`–`33` into `scripts/capture_tutorial_screenshots.sh` (adding `--milestone 135` and extending `--milestone all`), and re-capture stale screenshots for updated Tutorials `00` (Sample Gallery modal & Global Tool Library), `15` (Global Tool Library & Machine Manager), `16` (Per-Setup Model Orientation & Placement), `23`/`26` (13 materials, `Auto (Derived)`, Advisor mismatch fix), and `25` (`--sample reach-measure-bosses`). Visually inspect captured PNGs to confirm crisp Dark/Light contrast, legible framing, and zero overlapping text!
3. **Automated Docs, Sample, Tutorial, & Progression Parity Tests (`chip-gui`, `chip-project`):** Extend `crates/chip-gui/tests/docs_samples_parity.rs` and `crates/chip-project/tests/samples_coverage_e2e.rs` to enforce 100% parity across all `34` documented samples (`33` `SAMPLE_CATALOG` cards + `revision-v2`), all `34` tutorials (`00`–`33`), starter assets, `docs/index.html`, and `docs/progression.html` / `docs/progression-analysis.md`.
4. **Progression Post-Release Readiness, Spec Sync, & Full Release Gate:** Verify `scripts/update_progression.py` cleanly refreshes `docs/progression.html` and `docs/progression-analysis.md` for Phase 35 (and re-run immediately after cutting `v0.35.0` per `AGENTS.md` §1's **Post-Release Progression Update** rule), synchronize `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, `specs/10-roadmap.md` (`Completed — M132–M135`, preserving Future Phase item `7.1 Sample Projects Gallery Visual Redesign` for a follow-up phase), and `specs/12-behavior-testing.md`, and pass every check in `AGENTS.md` §4 (with zero edits to existing `.feature` files).

---

## Scope & Ownership

- **Scripts:**
  - `scripts/capture_sample_gallery.sh` — Update header count (`27` → `34`), add capture blocks for all 7 new samples (using `WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan timeout --foreground ... xvfb-run ... </dev/null`), and refresh `fixture-plate-dowel-flip`.
  - `scripts/capture_tutorial_screenshots.sh` — Add `capture_27_fixture_plate_flip` and `capture_28_*` through `capture_33_*`, update `capture_00_*`, `capture_15_*`, `capture_16_*`, `capture_23_*`, `capture_25_*`, and `capture_26_*` as needed for Phase 33/34 UI tabs/modals, and add `--milestone 135` + wire all 34 tutorials into `--milestone all`.
- **Generated Images:**
  - `docs/images/samples/{rotary-crankshaft-fixture,rotary-b-axis-fixture,multi-setup-oriented-stock,aluminum-6063-deep-bore,triple-helix-overhang,reach-measure-bosses,yup-stl-rescue}/*.png`
  - Refreshed `docs/images/samples/fixture-plate-dowel-flip/*.png`
  - `docs/images/tutorials/{28-*,29-*,30-*,31-*,32-*,33-*}/*.png` + refreshed screenshots for `00-*`, `15-*`, `16-*`, `23-*`, `25-*`, `26-*`, `27-*`
- **Tests:**
  - `crates/chip-gui/tests/docs_samples_parity.rs` — Extend with:
    - `all_tutorials_are_indexed_and_have_valid_images` (verifying `00` through `33` exist on disk, are linked from `docs/tutorials/README.md`, and every referenced PNG is a valid non-empty PNG).
    - `website_index_and_progression_dashboard_are_consistent` (verifying `docs/index.html` links/counts match `SAMPLE_CATALOG.len() + 1` (`33 + 1 = 34`) and tutorial count (`34`), and verifying `docs/progression.html` contains valid parseable `const DATA = {...};` JSON whose milestone/sample/tutorial metadata is in sync with `docs/progression-analysis.md` and `SAMPLE_CATALOG`).
  - `crates/chip-project/tests/samples_coverage_e2e.rs` — Confirm all 7 new samples + `fixture-plate-dowel-flip` + starter asset byte-parity checks pass cleanly.
- **Progression & Specs:**
  - `scripts/update_progression.py` + `docs/progression.html` & `docs/progression-analysis.md` (updated via `scripts/update_progression.py` for Phase 35, and re-run post-`v0.35.0` tag per `AGENTS.md` §1)
  - `specs/08-ui-viewport.md` (Sample Projects Gallery `33` cards / `34` documented samples, user-resizable `resizable(true)` + filter-stable modal sizing invariant `<= 1.0 px` drift across filter changes, empty-state `"Clear Filter"` behavior)
  - `specs/09-persistence-cli.md` (`SampleId::generate_fixture_assets` companion fixture export in `generate-sample-step`, updated sample/tutorial parity summary)
  - `specs/10-roadmap.md` (mark Phase 35 `Completed — M132–M135`, preserving Future Phase item `7.1 Sample Projects Gallery Visual Redesign` for a future phase)
  - `specs/12-behavior-testing.md` (confirm documentation/sample/progression parity test coverage alongside existing 3-driver BDD suite)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Zero edits to existing `.feature` files** (Rule 5).
  - All headless screenshot captures MUST run with `WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan timeout --foreground <sec> xvfb-run ... </dev/null` so no host display windows ever open and no process ever hangs on stdin.
  - Every captured screenshot is visually checked (via image inspection) for Dark/Light readability, clean camera framing, visible toolpaths/fixtures/stock, and zero overlapping text or clipped UI cards.

---

## Proposed Changes

### 1. Sample Gallery Headless Capture Pipeline (`scripts/capture_sample_gallery.sh`)
- Add `</dev/null` stdin redirection inside `run_capture` alongside the existing `WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan timeout --foreground "$CAPTURE_TIMEOUT_SEC" xvfb-run ...` invocation for extra headless hygiene.
- Update total sample progress counters (`1/34`..`34/34`) and add capture recipes for all 7 new samples:
  1. `rotary-crankshaft-fixture` — `hero.png` + `thumb.png` (`--capture-sim-engine tri-dexel --capture-fixtures true --capture-focus setup:0:fixtures`), plus `op_01_box_rough.png` and `op_02_offaxis_finish.png`.
  2. `rotary-b-axis-fixture` — `hero.png` + `thumb.png` (`--capture-fixtures true --capture-focus setup:0:rotary`), plus `op_01_b_axis_rough.png` and `op_02_b_axis_indexed.png` (showing the `Y`-axis / `B`-axis `MakeraZ14thAxis` 4-jaw chuck + tailstock + wax workpiece).
  3. `multi-setup-oriented-stock` — `hero.png` + `thumb.png` (`--capture-setup 1 --capture-sim-engine tri-dexel`), `setup_01_oriented_stock.png` (`--capture-setup 0 --capture-focus setup:0:stock`), `setup_01_op_01_face.png`, `setup_01_op_02_pocket.png`, and `setup_02_op_01_flipped_carryover.png`.
  4. `aluminum-6063-deep-bore` — `hero.png` + `thumb.png`, `op_01_bar_trim.png`, and `op_02_deep_helical_bore.png` (`--capture-focus op:0:1:tool` showing `Auto (Derived)` / exact 6063-T5 preset + bore safety).
  5. `triple-helix-overhang` — `hero.png` + `thumb.png` (`--capture-sim-engine tri-dexel`), `op_01_idx_0deg.png`, `op_02_idx_120deg.png`, and `op_03_idx_240deg.png`.
  6. `reach-measure-bosses` — `hero.png` + `thumb.png` (`--capture-fixtures true`), `op_01_boss_clear.png`, `op_02_rough_reach.png`, `op_03_rest_slot.png`, `op_04_face_sketch_trace.png`, and `op_05_bores.png`.
  7. `yup-stl-rescue` — `hero.png` + `thumb.png`, `op_01_adaptive_3d.png`, and `op_02_parallel_3d.png`.
- Re-run `./scripts/capture_sample_gallery.sh fixture-plate-dowel-flip` so its hero and Setup 2 images reflect the Phase 34 `SMW Metric 20mm` `Staggered Combined` grid and opposite-end/opposite-side balanced clamps.

### 2. Tutorial Headless Capture Pipeline (`scripts/capture_tutorial_screenshots.sh`)
- Add `</dev/null` redirection inside `capture_shot`.
- Add capture functions:
  - `capture_27_fixture_plate_flip` (ensuring Tutorial 27 is reproducible via `--tutorial 27-modular-fixture-plates-dowel-flip`).
  - `capture_28_per_setup_orientation` (`01-setup-model-orientation.png`..`04-op2-flipped-carryover.png`).
  - `capture_29_offaxis_rotary_fixtures` (`01-rotary-fixture-setup.png`..`05-b-axis-makera-z1-fixture.png`).
  - `capture_30_global_tools_auto_presets` (`01-global-tool-library.png`..`04-advisor-and-simulation.png`).
  - `capture_31_overhang_advanced_cad` (`01-triple-helix-overhang-sim.png`..`04-imported-fixture-collision-clear.png`).
  - `capture_32_parametric_sketch_3mf_svg` (`01-parametric-sketch-editor.png`..`04-svg-badge-biarcs.png`).
  - `capture_33_cli_authoring` (runs the Tutorial 33 CLI authoring script into `$TMP_PROJ_DIR`, then captures `01-cli-generated-project-in-gui.png` directly from the CLI-authored `.chip.toml`!).
- Re-capture refreshed screenshots for updated Tutorials `00`, `15`, `16`, `23`, `25`, and `26` (plus a Daylight Light theme spot-check on the Sample Gallery modal and Global Tool Library modal to confirm clean Light/Dark contrast!).
- Visually inspect every newly captured and refreshed PNG (checking for clipped modals, overlapping text, illegible badges, or blank viewports) before committing.

### 3. Extended Parity & Regression Tests (`chip-gui`, `chip-project`)
- In `crates/chip-gui/tests/docs_samples_parity.rs`:
  - Keep existing `all_catalog_samples_have_gallery_pages_images_and_index_links` (now asserting `33 + 1 = 34` documented samples), `all_markdown_links_and_images_resolve_on_disk`, and `all_tutorial_starter_assets_are_documented_in_tutorials_readme`.
  - Add `all_tutorials_are_indexed_with_valid_numbered_files` asserting `docs/tutorials/00-*.md` through `docs/tutorials/33-*.md` (`34` files) all exist and are linked from `docs/tutorials/README.md`.
  - Add `website_index_and_progression_dashboard_stay_in_sync` asserting:
    - `docs/index.html` references exact sample (`34`) and tutorial (`34`) counts and all local `images/samples/.../thumb.png` paths resolve on disk.
    - `docs/progression.html` embeds valid `const DATA = {...};` JSON (no syntax/truncation errors), records `v0.32.0`, `v0.33.0`, and `v0.34.0`, and matches the documented sample/tutorial counts in `docs/progression-analysis.md`.
- In `crates/chip-project/tests/samples_coverage_e2e.rs`:
  - Add byte-for-byte parity assertions for all 5 new checked-in starter assets under `docs/tutorials/assets/` (`28-multibody-oriented-block.step`, `29-eccentric-crankshaft.stl`, `31-triple-helix-loft.stl`, `31-reach-measure-bosses.step`, `31-step-stop-fixture.stl`) matching `chip-fixtures` output deterministically.

### 4. Progression Dashboard Refresh (`scripts/update_progression.py`) & Spec Finalization
- Run `python3 scripts/update_progression.py` on the final Phase 35 tree so `docs/progression.html` and `docs/progression-analysis.md` reflect final M132–M135 SLOC, test count, docs/specs line count, `34` samples, and `34` tutorials (and re-run once more after tagging `v0.35.0` per `AGENTS.md` §1's **Post-Release Progression Update** rule).
- Synchronize:
  - `specs/08-ui-viewport.md`
  - `specs/09-persistence-cli.md`
  - `specs/10-roadmap.md` (Phase 35 marked `Completed — M132–M135`, preserving Future Phase item `7.1 Sample Projects Gallery Visual Redesign` for a future phase)
  - `specs/12-behavior-testing.md`

---

## Verification Plan (`AGENTS.md` §4 Full Phase 35 Gate)

1. **Screenshot Visual & Parity Verification:**
   - `./scripts/capture_sample_gallery.sh` (for all 7 new samples + `fixture-plate-dowel-flip`)
   - `./scripts/capture_tutorial_screenshots.sh --milestone 135` (plus refreshed `00`, `15`, `16`, `23`, `25`, `26`, `27` + Light-theme spot-check)
   - Visually inspect captured PNGs for contrast, framing, and zero overlapping text.
   - `cargo test --locked -p chip-gui --test docs_samples_parity`
   - `cargo test --locked -p chip-project --test samples_coverage_e2e`
2. **Format, Clippy, & Supply-Chain Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check`
   - `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
3. **Full Workspace & 3-Driver BDD Parity Gate (Zero Edits to Existing `.feature` Files):**
   - `WGPU_BACKEND=vulkan cargo test --locked --workspace`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_SEEDS=5 cargo run --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
   - `git diff -- behavior/` confirms zero modifications to existing `.feature` files.
