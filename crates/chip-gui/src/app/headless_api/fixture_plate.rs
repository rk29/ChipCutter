//! Headless modular fixture-plate, dowel pin, bolt-down clamp, probed-pin WCS, probe macro, and
//! Vise-to-Fixture-Plate Dowel Flip Wizard hooks on [`ChipCutterApp`] (`M109`).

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
    fn validate_fixture_plate_slot(
        &self,
        setup_idx: usize,
        fixture_idx: usize,
    ) -> Result<(), String> {
        let setup = self.setup_checked(setup_idx)?;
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
        Ok(())
    }

    /// Adds a modular [`FixtureKind::FixturePlate`] of `preset` to `self.project.setups[setup_idx]`
    /// with atomic Undo, selects it in the Fixtures tab, and returns its fixture index.
    pub fn add_fixture_plate_headless(
        &mut self,
        setup_idx: usize,
        preset: FixturePlatePreset,
    ) -> Result<usize, String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let (project, history) = tab.legacy_doc_and_history_mut();
        history.record_before_edit("Add Fixture Plate", None, project);
        let f_idx = add_fixture_plate_in_setup(project, setup_idx, preset)
            .ok_or_else(|| format!("failed to add fixture plate to setup {setup_idx}"))?;
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        self.invalidate_headless_preview_caches();
        Ok(f_idx)
    }

    /// Adds a grid-snapped [`FixturePlatePin`] to the active tab's `project.setups[setup_idx].fixtures[fixture_idx]`
    /// with atomic Undo, optionally snapping to the nearest valid in-bounds reamed dowel hole.
    pub fn add_plate_pin_headless(
        &mut self,
        setup_idx: usize,
        fixture_idx: usize,
        pin: FixturePlatePin,
        snap_to_nearest_valid: bool,
    ) -> Result<usize, String> {
        self.validate_fixture_plate_slot(setup_idx, fixture_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let (project, history) = tab.legacy_doc_and_history_mut();
        history.record_before_edit("Add Plate Dowel Pin", None, project);
        let pin_idx =
            add_plate_dowel_pin(project, setup_idx, fixture_idx, pin, snap_to_nearest_valid)
                .ok_or_else(|| "failed to add dowel pin to fixture plate".to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(pin_idx)
    }

    /// Adds a grid-snapped [`FixturePlateClamp`] to the active tab's `project.setups[setup_idx].fixtures[fixture_idx]`
    /// with atomic Undo, optionally snapping to the nearest valid in-bounds threaded hole.
    pub fn add_plate_clamp_headless(
        &mut self,
        setup_idx: usize,
        fixture_idx: usize,
        clamp: FixturePlateClamp,
        snap_to_nearest_valid: bool,
    ) -> Result<usize, String> {
        self.validate_fixture_plate_slot(setup_idx, fixture_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let (project, history) = tab.legacy_doc_and_history_mut();
        history.record_before_edit("Add Plate Bolt-Down Clamp", None, project);
        let clamp_idx = add_plate_clamp(
            project,
            setup_idx,
            fixture_idx,
            clamp,
            snap_to_nearest_valid,
        )
        .ok_or_else(|| "failed to add bolt-down clamp to fixture plate".to_string())?;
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

        self.mutate_setup_with_undo(
            setup_idx,
            "Set WCS Origin to Fixture Datum Pin",
            |setup_mut| {
                setup_mut.wcs.origin = WcsOriginMode::FixtureDatumPin {
                    fixture_id: fixture_id.to_string(),
                    pin_id: pin_id.to_string(),
                    z_datum,
                };
                setup_mut.emit_probe_datum_macro = emit_probe_datum_macro;
            },
        )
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
        {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Toggle Emit Probe Datum Macro", None, project);
            let setup_mut = project
                .setups
                .get_mut(setup_idx)
                .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
            setup_mut.emit_probe_datum_macro = emit_probe_datum_macro;
        }
        tab.gcode_panel.invalidate_preview();
        Ok(())
    }

    /// Runs the Vise-to-Fixture-Plate Dowel Flip Wizard headlessly through
    /// [`crate::panels::workholding_wizards::FixturePlateWizardModalState`], applying the multi-setup
    /// plan to the active project with atomic Undo and returning [`FixturePlateApplyReport`].
    pub fn run_fixture_plate_wizard_headless(
        &mut self,
        cfg: FixturePlateWorkflowConfig,
    ) -> Result<FixturePlateApplyReport, String> {
        let report =
            self.run_workholding_wizard_harness(|modals, project, cad_doc, setup_idx, history| {
                modals
                    .fixture_plate_wizard
                    .run_headless(project, cad_doc, setup_idx, cfg, history)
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
