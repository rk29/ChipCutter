//! Headless modular fixture-plate, dowel pin, bolt-down clamp, probed-pin WCS, probe macro, and
//! Vise-to-Fixture-Plate Dowel Flip Wizard hooks on [`ChipCutterApp`] (`M109`).

use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, PinWcsZDatum,
    WcsOriginMode,
};
use chip_project::{
    CommandOutcome, FixturePlateApplyReport, FixturePlateWorkflowConfig, ProjectCommand,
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
        let setup = self.setup_checked(setup_idx)?;
        let n = setup
            .fixtures
            .iter()
            .filter(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
            .count()
            + 1;
        let name = if n == 1 {
            preset.short_name().to_string()
        } else {
            format!("{} {n}", preset.short_name())
        };
        let body = FixtureBody::default_fixture_plate(String::new(), name, preset);
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let f_idx = match tab
            .execute_command(ProjectCommand::AddFixture {
                setup_idx,
                fixture: Box::new(body),
                register_fixture_model: None,
                undo_label: Some("Add Fixture Plate".to_string()),
            })
            .map_err(|e| e.to_string())?
        {
            CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
            _ => return Err("unexpected CommandOutcome from AddFixture".to_string()),
        };
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        self.invalidate_headless_preview_caches();
        Ok(f_idx)
    }

    /// Adds a grid-snapped [`FixturePlatePin`] to the active tab's
    /// `project.setups[setup_idx].fixtures[fixture_idx]` with atomic Undo, optionally snapping to
    /// the nearest valid in-bounds reamed dowel hole.
    pub fn add_plate_pin_headless(
        &mut self,
        setup_idx: usize,
        fixture_idx: usize,
        pin: FixturePlatePin,
        snap_to_nearest_valid: bool,
    ) -> Result<usize, String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let pin_idx = match tab
            .execute_command(ProjectCommand::AddPlateDowelPin {
                setup_idx,
                fixture_idx,
                pin,
                snap_to_nearest_valid,
            })
            .map_err(|e| e.to_string())?
        {
            CommandOutcome::PlateDowelPinAdded { pin_idx, .. } => pin_idx,
            _ => return Err("unexpected CommandOutcome from AddPlateDowelPin".to_string()),
        };
        self.invalidate_headless_preview_caches();
        Ok(pin_idx)
    }

    /// Adds a grid-snapped [`FixturePlateClamp`] to the active tab's
    /// `project.setups[setup_idx].fixtures[fixture_idx]` with atomic Undo, optionally snapping to
    /// the nearest valid in-bounds threaded hole.
    pub fn add_plate_clamp_headless(
        &mut self,
        setup_idx: usize,
        fixture_idx: usize,
        clamp: FixturePlateClamp,
        snap_to_nearest_valid: bool,
    ) -> Result<usize, String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let clamp_idx = match tab
            .execute_command(ProjectCommand::AddPlateClamp {
                setup_idx,
                fixture_idx,
                clamp,
                snap_to_nearest_valid,
            })
            .map_err(|e| e.to_string())?
        {
            CommandOutcome::PlateClampAdded { clamp_idx, .. } => clamp_idx,
            _ => return Err("unexpected CommandOutcome from AddPlateClamp".to_string()),
        };
        self.invalidate_headless_preview_caches();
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
        let setup = self.setup_checked(setup_idx)?;
        let mut next_wcs = setup.wcs.clone();
        next_wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: fixture_id.to_string(),
            pin_id: pin_id.to_string(),
            z_datum,
        };
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot: None,
            wcs: Some(Box::new(next_wcs)),
            heights: None,
            emit_probe_datum_macro: Some(emit_probe_datum_macro),
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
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
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot: None,
            wcs: None,
            heights: None,
            emit_probe_datum_macro: Some(emit_probe_datum_macro),
        })
        .map_err(|e| e.to_string())?;
        tab.gcode_panel.invalidate_preview();
        Ok(())
    }

    /// Runs the Vise-to-Fixture-Plate Dowel Flip Wizard headlessly through
    /// [`crate::panels::workholding_wizards::FixturePlateWizardModalState`], applying the
    /// multi-setup plan via `ProjectSession::execute_with_context` and returning
    /// [`FixturePlateApplyReport`].
    pub fn run_fixture_plate_wizard_headless(
        &mut self,
        cfg: FixturePlateWorkflowConfig,
    ) -> Result<FixturePlateApplyReport, String> {
        let report =
            self.run_workholding_wizard_harness(|modals, doc_session, cad_doc, setup_idx| {
                modals
                    .fixture_plate_wizard
                    .run_headless(doc_session, cad_doc, setup_idx, cfg)
            })?;
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.active_setup_idx = report.setup1_idx;
            tab.selection.inspector_focus = InspectorFocus::Setup {
                setup_idx: report.setup1_idx,
            };
            tab.highlight.show_fixtures = true;
            tab.gcode_panel.invalidate_preview();
        }
        Ok(report)
    }
}
