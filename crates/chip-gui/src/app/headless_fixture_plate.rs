//! Dialog-free programmatic headless fixture-plate, probed-pin WCS, and Vise-to-Fixture-Plate
//! Dowel Flip Wizard hooks on [`ChipCutterApp`] (`chip-gui`, Milestone 109).
//!
//! Every entry point mirrors the exact GUI inspector/modal mutation paths with atomic Undo and
//! cache invalidation while bypassing OS dialogs and never mutating `$HOME/.config/chipcutter`.

use chip_cam::{
    FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, PinWcsZDatum,
    WcsOriginMode,
};
use chip_project::{
    FixturePlateApplyReport, FixturePlateWorkflowConfig, add_fixture_plate_in_setup,
    add_plate_clamp, add_plate_dowel_pin,
};

use crate::{app::ChipCutterApp, panels::InspectorFocus};

impl ChipCutterApp {
    /// Adds a modular [`FixtureKind::FixturePlate`] of `preset` to `self.project.setups[setup_idx]`
    /// with atomic Undo, selects it in the Fixtures tab, and returns its fixture index.
    pub fn add_fixture_plate_headless(
        &mut self,
        setup_idx: usize,
        preset: FixturePlatePreset,
    ) -> Result<usize, String> {
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Add Fixture Plate", None, &self.project);
        let f_idx = add_fixture_plate_in_setup(&mut self.project, setup_idx, preset)
            .ok_or_else(|| format!("failed to add fixture plate to setup {setup_idx}"))?;
        self.selection.selected_fixture_idx = Some(f_idx);
        self.highlight.show_fixtures = true;
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(f_idx)
    }

    /// Adds a grid-snapped [`FixturePlatePin`] to `self.project.setups[setup_idx].fixtures[fixture_idx]`
    /// with atomic Undo, optionally snapping to the nearest valid in-bounds reamed dowel hole.
    pub fn add_plate_pin_headless(
        &mut self,
        setup_idx: usize,
        fixture_idx: usize,
        pin: FixturePlatePin,
        snap_to_nearest_valid: bool,
    ) -> Result<usize, String> {
        let setup = self
            .project
            .setups
            .get(setup_idx)
            .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
        let fixture = setup
            .fixtures
            .get(fixture_idx)
            .ok_or_else(|| format!("invalid fixture index {fixture_idx} on setup {setup_idx}"))?;
        if !matches!(fixture.kind, FixtureKind::FixturePlate { .. }) {
            return Err(format!(
                "fixture '{}' ({}) is not a FixturePlate",
                fixture.id,
                fixture.kind.short_badge()
            ));
        }

        self.history
            .record_before_edit("Add Plate Dowel Pin", None, &self.project);
        let pin_idx = add_plate_dowel_pin(
            &mut self.project,
            setup_idx,
            fixture_idx,
            pin,
            snap_to_nearest_valid,
        )
        .ok_or_else(|| "failed to add dowel pin to fixture plate".to_string())?;
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(pin_idx)
    }

    /// Adds a grid-snapped [`FixturePlateClamp`] to `self.project.setups[setup_idx].fixtures[fixture_idx]`
    /// with atomic Undo, optionally snapping to the nearest valid in-bounds threaded hole.
    pub fn add_plate_clamp_headless(
        &mut self,
        setup_idx: usize,
        fixture_idx: usize,
        clamp: FixturePlateClamp,
        snap_to_nearest_valid: bool,
    ) -> Result<usize, String> {
        let setup = self
            .project
            .setups
            .get(setup_idx)
            .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
        let fixture = setup
            .fixtures
            .get(fixture_idx)
            .ok_or_else(|| format!("invalid fixture index {fixture_idx} on setup {setup_idx}"))?;
        if !matches!(fixture.kind, FixtureKind::FixturePlate { .. }) {
            return Err(format!(
                "fixture '{}' ({}) is not a FixturePlate",
                fixture.id,
                fixture.kind.short_badge()
            ));
        }

        self.history
            .record_before_edit("Add Plate Bolt-Down Clamp", None, &self.project);
        let clamp_idx = add_plate_clamp(
            &mut self.project,
            setup_idx,
            fixture_idx,
            clamp,
            snap_to_nearest_valid,
        )
        .ok_or_else(|| "failed to add bolt-down clamp to fixture plate".to_string())?;
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(clamp_idx)
    }

    /// Anchors `self.project.setups[setup_idx]` WCS origin to [`WcsOriginMode::FixtureDatumPin`]
    /// for `(fixture_id, pin_id, z_datum)` and updates `emit_probe_datum_macro` with atomic Undo.
    pub fn set_probed_pin_wcs_headless(
        &mut self,
        setup_idx: usize,
        fixture_id: &str,
        pin_id: &str,
        z_datum: PinWcsZDatum,
        emit_probe_datum_macro: bool,
    ) -> Result<(), String> {
        let setup = self
            .project
            .setups
            .get(setup_idx)
            .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
        let fixture = setup
            .fixtures
            .iter()
            .find(|f| f.id == fixture_id)
            .ok_or_else(|| format!("fixture '{fixture_id}' not found on setup {setup_idx}"))?;
        let FixtureKind::FixturePlate { pins, .. } = &fixture.kind else {
            return Err(format!("fixture '{fixture_id}' is not a FixturePlate"));
        };
        if !pins.iter().any(|p| p.id == pin_id) {
            return Err(format!(
                "dowel pin '{pin_id}' not found on fixture plate '{fixture_id}'"
            ));
        }

        self.history
            .record_before_edit("Set WCS Origin to Fixture Datum Pin", None, &self.project);
        let setup_mut = &mut self.project.setups[setup_idx];
        setup_mut.wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: fixture_id.to_string(),
            pin_id: pin_id.to_string(),
            z_datum,
        };
        setup_mut.emit_probe_datum_macro = emit_probe_datum_macro;
        for op in &mut setup_mut.operations {
            op.mark_dirty();
        }
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(())
    }

    /// Toggles `emit_probe_datum_macro` on `self.project.setups[setup_idx]` with atomic Undo
    /// while preserving the Setup's current WCS origin mode (e.g. Stock/Part Center WCS with a
    /// reference dowel pin).
    pub fn set_emit_probe_datum_macro_headless(
        &mut self,
        setup_idx: usize,
        emit_probe_datum_macro: bool,
    ) -> Result<(), String> {
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Toggle Emit Probe Datum Macro", None, &self.project);
        let setup_mut = &mut self.project.setups[setup_idx];
        setup_mut.emit_probe_datum_macro = emit_probe_datum_macro;
        self.gcode_panel.invalidate_preview();
        Ok(())
    }

    /// Reverts the most recent recorded Undo snapshot headlessly and invalidates viewport caches.
    pub fn undo_headless(&mut self) -> bool {
        if self.history.undo(&mut self.project).is_some() {
            self.workers.cached_frame_geo = None;
            self.workers.boundary_preview_cache.clear();
            self.gcode_panel.invalidate_preview();
            true
        } else {
            false
        }
    }

    /// Runs the Vise-to-Fixture-Plate Dowel Flip Wizard headlessly through
    /// [`crate::panels::workholding_wizards::FixturePlateWizardModalState`], applying the multi-setup
    /// plan to the active project with atomic Undo and returning [`FixturePlateApplyReport`].
    pub fn run_fixture_plate_wizard_headless(
        &mut self,
        cfg: FixturePlateWorkflowConfig,
    ) -> Result<FixturePlateApplyReport, String> {
        let (cad_doc, _) = self
            .effective_cad_arc()
            .ok_or_else(|| "Load a STEP/mesh model or 2D Sketch first.".to_string())?;
        let setup_idx = self
            .selection
            .active_setup_idx
            .min(self.project.setups.len().saturating_sub(1));
        let report = self.modals.fixture_plate_wizard.run_headless(
            &mut self.project,
            cad_doc.as_ref(),
            setup_idx,
            cfg,
            &mut self.history,
        )?;
        self.selection.active_setup_idx = report.setup1_idx;
        self.selection.inspector_focus = InspectorFocus::Setup {
            setup_idx: report.setup1_idx,
        };
        self.highlight.show_fixtures = true;
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(report)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cam::{
        FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
        PinWcsZDatum, WcsOriginMode,
    };
    use chip_fixtures::sample_machined_plate_step;
    use chip_project::FixturePlateWorkflowConfig;

    use crate::app::ChipCutterApp;

    fn headless_app_with_sample_step() -> (ChipCutterApp, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("chipcutter_m109_headless_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let step_path = dir.join("plate.step");
        let step_src = sample_machined_plate_step().unwrap();
        std::fs::write(&step_path, step_src).unwrap();

        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        app.import_step_headless(&step_path).unwrap();
        (app, dir)
    }

    #[test]
    fn m109_headless_fixture_plate_pins_clamps_probed_wcs_and_wizard() {
        let (mut app, dir) = headless_app_with_sample_step();

        // 1. Add SMW 20 mm plate headlessly
        let f_idx = app
            .add_fixture_plate_headless(0, FixturePlatePreset::SmwMetric20mm)
            .unwrap();
        let plate_id = app.project.setups[0].fixtures[f_idx].id.clone();

        // 2. Add reference pin (with snap from threaded (2,0) -> valid reamed hole) + clamp
        let p_idx = app
            .add_plate_pin_headless(
                0,
                f_idx,
                FixturePlatePin::new("", "Datum Pin 1", GridCoord::new(2, 0), 6.0, 6.0, true),
                true,
            )
            .unwrap();
        let c_idx = app
            .add_plate_clamp_headless(
                0,
                f_idx,
                FixturePlateClamp::default_at("", "Clamp 1", GridCoord::new(-3, 0), 0.0, 6.0),
                true,
            )
            .unwrap();
        let pin_id = match &app.project.setups[0].fixtures[f_idx].kind {
            FixtureKind::FixturePlate { pins, clamps, .. } => {
                let p = &pins[p_idx];
                assert_eq!((p.grid.col + p.grid.row).rem_euclid(2), 1);
                let c = &clamps[c_idx];
                assert_eq!((c.bolt_grid.col + c.bolt_grid.row).rem_euclid(2), 0);
                p.id.clone()
            }
            _ => panic!("expected FixturePlate"),
        };

        // 3. Anchor WCS to probed datum pin + enable probe macro header
        app.set_probed_pin_wcs_headless(0, &plate_id, &pin_id, PinWcsZDatum::PlateTop, true)
            .unwrap();
        assert!(matches!(
            app.project.setups[0].wcs.origin,
            WcsOriginMode::FixtureDatumPin {
                z_datum: PinWcsZDatum::PlateTop,
                ..
            }
        ));
        assert!(app.project.setups[0].emit_probe_datum_macro);

        let resolved = app.resolve_active_setup_headless().unwrap();
        let datum = resolved
            .probed_pin_datum
            .as_ref()
            .expect("probed_pin_datum must resolve");
        assert!(datum.wcs_anchored_to_pin);
        assert!(datum.pin_xy_wcs_mm[0].abs() < 1e-9);
        assert!(datum.pin_xy_wcs_mm[1].abs() < 1e-9);

        // 4. Sync viewport scene state and verify plate grid overlay + probed datum visual populate
        app.sync_viewport_scene_state();
        assert_eq!(app.highlight.fixture_meshes.len(), 1);
        assert!(app.highlight.fixture_meshes[0].plate_grid_overlay.is_some());
        assert!(app.highlight.probed_pin_datum.is_some());

        // 5. Run Vise-to-Fixture-Plate Dowel Flip Wizard headlessly on a fresh app
        let ctx2 = egui::Context::default();
        let mut app2 = ChipCutterApp::new_headless_for_test(&ctx2);
        app2.import_step_headless(&dir.join("plate.step")).unwrap();
        let report = app2
            .run_fixture_plate_wizard_headless(FixturePlateWorkflowConfig::for_preset(
                FixturePlatePreset::SmwMetric20mm,
            ))
            .unwrap();
        assert_eq!(report.vise_prep_setup_idx, Some(0));
        assert_eq!(report.setup1_idx, 1);
        assert_eq!(report.setup2_idx, 2);
        assert_eq!(app2.project.setups.len(), 3);
        assert_eq!(app2.selection.active_setup_idx, 1);

        // Atomic undo reverts wizard cleanly
        assert!(app2.history.undo(&mut app2.project).is_some());
        assert_eq!(app2.project.setups.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
