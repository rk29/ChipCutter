//! Headless workholding fixtures, shared keep-outs, and flip-jig / soft-jaw
//! wizard hooks on [`ChipCutterApp`].

#[cfg(test)]
use chip_cam::SharedAvoidRegion;
use chip_cam::{
    Block123Layout, FixtureBody, FixtureKind, InceptionJawMode, ParallelsSpec, RotaryFixturePreset,
    Setup, SetupBlock123Spec, VBlockSpec, VisePreset,
};
use chip_project::{
    CommandOutcome, FlipJigConfig, FlipJigPlan, ProjectCommand, SoftJawConfig, SoftJawPlan,
};

use crate::app::ChipCutterApp;

fn count_fixtures(setup: &Setup, pred: impl Fn(&FixtureKind) -> bool) -> usize {
    setup.fixtures.iter().filter(|f| pred(&f.kind)).count() + 1
}

impl ChipCutterApp {
    fn execute_add_fixture_headless(
        &mut self,
        setup_idx: usize,
        fixture: FixtureBody,
        undo_label: &str,
    ) -> Result<usize, String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let f_idx = match tab
            .execute_command(ProjectCommand::AddFixture {
                setup_idx,
                fixture: Box::new(fixture),
                register_fixture_model: None,
                undo_label: Some(undo_label.to_string()),
            })
            .map_err(|e| e.to_string())?
        {
            CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
            _ => return Err("unexpected CommandOutcome from AddFixture".to_string()),
        };
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        tab.workers.cached_frame_geo = None;
        Ok(f_idx)
    }

    /// Appends a [`FixtureBody`] to `self.project.setups[setup_idx]` with atomic Undo and marks
    /// that setup's operations (and carryover dependents) dirty.
    pub fn add_fixture_headless(
        &mut self,
        setup_idx: usize,
        fixture: FixtureBody,
    ) -> Result<(), String> {
        let _ = self.execute_add_fixture_headless(setup_idx, fixture, "Add Workholding Fixture")?;
        Ok(())
    }

    /// Adds a built-in 4th-axis [`FixtureKind::RotaryModule`] preset to
    /// the active tab's `project.setups[setup_idx]` with atomic Undo, configuring tailstock
    /// inclusion and returning the new fixture index.
    pub fn add_rotary_module_fixture_headless(
        &mut self,
        setup_idx: usize,
        preset: RotaryFixturePreset,
        include_tailstock: bool,
    ) -> Result<usize, String> {
        let setup = self.setup_checked(setup_idx)?;
        let n = count_fixtures(setup, |k| matches!(k, FixtureKind::RotaryModule(_)));
        let name = if n == 1 {
            preset.short_name().to_string()
        } else {
            format!("{} {n}", preset.short_name())
        };
        let mut body = FixtureBody::default_rotary_module(String::new(), name, preset);
        if let FixtureKind::RotaryModule(rot) = &mut body.kind {
            if setup.rotary.is_enabled() {
                rot.axis = setup.rotary.axis;
                rot.chuck_end_positive = setup.rotary.chuck_end_positive;
                rot.center_offset_wcs = setup.rotary.center_offset_wcs.clone();
            }
            rot.include_tailstock = include_tailstock;
        }
        self.execute_add_fixture_headless(setup_idx, body, "Add 4th-Axis Rotary Fixture")
    }

    /// Adds a catalog machinist vise preset (`Generic` or `InceptionLowProfile` with selectable
    /// reversible jaw mode) to the active tab's `project.setups[setup_idx]` with atomic Undo.
    pub fn add_vise_preset_headless(
        &mut self,
        setup_idx: usize,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, String> {
        let setup = self.setup_checked(setup_idx)?;
        let n = count_fixtures(setup, |k| matches!(k, FixtureKind::ViseJaws { .. }));
        let name = if n == 1 {
            preset.short_name().to_string()
        } else {
            format!("{} {n}", preset.short_name())
        };
        let body = FixtureBody::default_vise_preset(String::new(), name, preset, jaw_mode);
        self.execute_add_fixture_headless(setup_idx, body, "Add Vise Fixture")
    }

    /// Adds a parametric [`FixtureKind::VBlock`] fixture to the active tab's
    /// `project.setups[setup_idx]` with atomic Undo.
    pub fn add_vblock_headless(
        &mut self,
        setup_idx: usize,
        spec: VBlockSpec,
    ) -> Result<usize, String> {
        let setup = self.setup_checked(setup_idx)?;
        let n = count_fixtures(setup, |k| matches!(k, FixtureKind::VBlock(_)));
        let name = if n == 1 {
            "Precision V-Block".to_string()
        } else {
            format!("Precision V-Block {n}")
        };
        let mut body = FixtureBody::default_vblock(String::new(), name);
        body.kind = FixtureKind::VBlock(Box::new(spec));
        self.execute_add_fixture_headless(setup_idx, body, "Add V-Block Fixture")
    }

    /// Adds a matched [`FixtureKind::ParallelsPair`] fixture to the active tab's
    /// `project.setups[setup_idx]` with atomic Undo.
    pub fn add_parallels_headless(
        &mut self,
        setup_idx: usize,
        spec: ParallelsSpec,
    ) -> Result<usize, String> {
        let setup = self.setup_checked(setup_idx)?;
        let n = count_fixtures(setup, |k| matches!(k, FixtureKind::ParallelsPair(_)));
        let name = if n == 1 {
            spec.preset.short_name().to_string()
        } else {
            format!("{} {n}", spec.preset.short_name())
        };
        let mut body = FixtureBody::default_parallels_pair(String::new(), name, spec.preset);
        body.kind = FixtureKind::ParallelsPair(Box::new(spec));
        self.execute_add_fixture_headless(setup_idx, body, "Add Parallels Fixture")
    }

    /// Adds a [`FixtureKind::SetupBlock123`] fixture to the active tab's
    /// `project.setups[setup_idx]` with atomic Undo.
    pub fn add_block123_headless(
        &mut self,
        setup_idx: usize,
        spec: SetupBlock123Spec,
    ) -> Result<usize, String> {
        let setup = self.setup_checked(setup_idx)?;
        let n = count_fixtures(setup, |k| matches!(k, FixtureKind::SetupBlock123(_)));
        let base_name = if spec.layout == Block123Layout::RiserPair {
            "1-2-3 Setup Blocks"
        } else {
            "1-2-3 Setup Block"
        };
        let name = if n == 1 {
            base_name.to_string()
        } else {
            format!("{base_name} {n}")
        };
        let mut body = FixtureBody::default_setup_block_123(String::new(), name);
        body.kind = FixtureKind::SetupBlock123(Box::new(spec));
        self.execute_add_fixture_headless(setup_idx, body, "Add 1-2-3 Setup Block")
    }

    /// Adds (or updates) a project-level [`SharedAvoidRegion`] with atomic Undo.
    #[cfg(test)]
    pub fn add_shared_keepout_headless(&mut self, region: SharedAvoidRegion) {
        let tab = self.ensure_active_tab_mut();
        if tab.project().avoid_region(&region.id).is_some() {
            let _ = tab.execute_command(ProjectCommand::UpdateSharedKeepOut {
                region_id: region.id,
                name: (!region.name.trim().is_empty()).then_some(region.name),
                selections: Some(region.selections),
                fixture_ids: Some(region.fixture_ids),
                radial_clearance: Some(region.radial_clearance),
                axial_clearance: Some(region.axial_clearance),
                suppressed: Some(region.suppressed),
            });
        } else {
            let id = (!region.id.trim().is_empty()).then_some(region.id);
            let name = (!region.name.trim().is_empty()).then_some(region.name);
            let _ = tab.execute_command(ProjectCommand::AddSharedKeepOut {
                id,
                name,
                selections: region.selections,
                fixture_ids: region.fixture_ids,
                radial_clearance: region.radial_clearance,
                axial_clearance: region.axial_clearance,
                suppressed: region.suppressed,
                insert_at: None,
                link_to_op: None,
            });
        }
        self.invalidate_headless_scene_caches();
    }

    /// Idempotently links project-level shared keep-out `region_id` to
    /// the active tab's `project.setups[setup_idx].operations[op_idx]` with atomic Undo.
    pub fn link_shared_keepout_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        region_id: &str,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::SetOperationKeepOutLink {
            setup_idx,
            op_idx,
            region_id: region_id.to_string(),
            linked: true,
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_scene_caches();
        Ok(())
    }

    /// Runs the Two-Sided Flip-Jig Wizard headlessly through
    /// [`crate::panels::workholding_wizards::FlipJigWizardModalState`], applying the plan to the
    /// active project via `ProjectSession::execute_with_context` and returning the computed
    /// [`FlipJigPlan`].
    pub fn run_flip_jig_wizard_headless(
        &mut self,
        cfg: FlipJigConfig,
    ) -> Result<FlipJigPlan, String> {
        self.run_workholding_wizard_harness(|modals, doc_session, cad_doc, setup_idx| {
            modals
                .flip_jig_wizard
                .run_headless(doc_session, cad_doc, setup_idx, cfg)
        })
    }

    /// Runs the Auto Soft-Jaw Generator Wizard headlessly through
    /// [`crate::panels::workholding_wizards::SoftJawWizardModalState`], applying any generated
    /// CNC setup to the active project via `ProjectSession::execute_with_context` and returning
    /// the computed [`SoftJawPlan`].
    pub fn run_soft_jaw_wizard_headless(
        &mut self,
        cfg: SoftJawConfig,
    ) -> Result<SoftJawPlan, String> {
        self.run_workholding_wizard_harness(|modals, doc_session, cad_doc, setup_idx| {
            modals
                .soft_jaw_wizard
                .run_headless(doc_session, cad_doc, setup_idx, cfg)
        })
    }
}
