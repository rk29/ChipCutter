//! Headless workholding fixtures, fixture models, shared keep-outs, and flip-jig / soft-jaw
//! wizard hooks on [`ChipCutterApp`].

use std::sync::Arc;

use chip_cad::load_model_entry_cad_doc_transformed;
#[cfg(test)]
use chip_cam::SharedAvoidRegion;
use chip_cam::{
    FixtureBody, FixtureKind, InceptionJawMode, ParallelsSpec, RotaryFixturePreset,
    SetupBlock123Spec, VBlockSpec, VisePreset,
};
use chip_project::{
    FlipJigConfig, FlipJigPlan, ModelEntry, SoftJawConfig, SoftJawPlan,
    add_block123_fixture_in_setup, add_parallels_fixture_in_setup,
    add_rotary_module_fixture_in_setup, add_vblock_fixture_in_setup, add_vise_preset_in_setup,
    mark_ops_dirty_with_rest, resolve_model_path,
};

use crate::app::ChipCutterApp;

impl ChipCutterApp {
    /// Appends a [`FixtureBody`] to `self.project.setups[setup_idx]` with atomic Undo and marks
    /// that setup's operations dirty.
    pub fn add_fixture_headless(
        &mut self,
        setup_idx: usize,
        fixture: FixtureBody,
    ) -> Result<(), String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let selected_idx = {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add Workholding Fixture", None, project);
            let setup = project
                .setups
                .get_mut(setup_idx)
                .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
            setup.fixtures.push(fixture);
            for op in &mut setup.operations {
                op.mark_dirty();
            }
            setup.fixtures.len().checked_sub(1)
        };
        tab.selection.selected_fixture_idx = selected_idx;
        tab.highlight.show_fixtures = true;
        tab.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Adds a built-in 4th-axis [`FixtureKind::RotaryModule`] preset to
    /// the active tab's `project.setups[setup_idx]` with atomic Undo, configuring tailstock inclusion and
    /// returning the new fixture index.
    pub fn add_rotary_module_fixture_headless(
        &mut self,
        setup_idx: usize,
        preset: RotaryFixturePreset,
        include_tailstock: bool,
    ) -> Result<usize, String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let f_idx = {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add 4th-Axis Rotary Fixture", None, project);
            let f_idx = add_rotary_module_fixture_in_setup(project, setup_idx, preset)
                .ok_or_else(|| format!("setup index {setup_idx} out of range"))?;
            if let Some(fix) = project.setups[setup_idx].fixtures.get_mut(f_idx)
                && let FixtureKind::RotaryModule(rot) = &mut fix.kind
            {
                rot.include_tailstock = include_tailstock;
            }
            f_idx
        };
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        tab.workers.cached_frame_geo = None;
        Ok(f_idx)
    }

    /// Adds a catalog machinist vise preset (`Generic` or `InceptionLowProfile` with selectable
    /// reversible jaw mode) to the active tab's `project.setups[setup_idx]` with atomic Undo.
    pub fn add_vise_preset_headless(
        &mut self,
        setup_idx: usize,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let f_idx = {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add Vise Fixture", None, project);
            add_vise_preset_in_setup(project, setup_idx, preset, jaw_mode)
                .ok_or_else(|| format!("setup index {setup_idx} out of range"))?
        };
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        tab.workers.cached_frame_geo = None;
        Ok(f_idx)
    }

    /// Adds a parametric [`FixtureKind::VBlock`] fixture to the active tab's `project.setups[setup_idx]`
    /// with atomic Undo.
    pub fn add_vblock_headless(
        &mut self,
        setup_idx: usize,
        spec: VBlockSpec,
    ) -> Result<usize, String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let f_idx = {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add V-Block Fixture", None, project);
            add_vblock_fixture_in_setup(project, setup_idx, spec)
                .ok_or_else(|| format!("setup index {setup_idx} out of range"))?
        };
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        tab.workers.cached_frame_geo = None;
        Ok(f_idx)
    }

    /// Adds a matched [`FixtureKind::ParallelsPair`] fixture to the active tab's `project.setups[setup_idx]`
    /// with atomic Undo.
    pub fn add_parallels_headless(
        &mut self,
        setup_idx: usize,
        spec: ParallelsSpec,
    ) -> Result<usize, String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let f_idx = {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add Parallels Fixture", None, project);
            add_parallels_fixture_in_setup(project, setup_idx, spec)
                .ok_or_else(|| format!("setup index {setup_idx} out of range"))?
        };
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        tab.workers.cached_frame_geo = None;
        Ok(f_idx)
    }

    /// Adds a [`FixtureKind::SetupBlock123`] fixture to the active tab's `project.setups[setup_idx]`
    /// with atomic Undo.
    pub fn add_block123_headless(
        &mut self,
        setup_idx: usize,
        spec: SetupBlock123Spec,
    ) -> Result<usize, String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let f_idx = {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add 1-2-3 Setup Block", None, project);
            add_block123_fixture_in_setup(project, setup_idx, spec)
                .ok_or_else(|| format!("setup index {setup_idx} out of range"))?
        };
        tab.selection.selected_fixture_idx = Some(f_idx);
        tab.highlight.show_fixtures = true;
        tab.workers.cached_frame_geo = None;
        Ok(f_idx)
    }

    /// Registers a fixture-role [`ModelEntry`] on the active tab's `project.models` with atomic Undo and
    /// eagerly loads its transformed CAD mesh if resolvable on disk.
    pub fn add_fixture_model_headless(&mut self, model: ModelEntry) -> Result<(), String> {
        if model.id.trim().is_empty() {
            return Err("fixture model id cannot be empty".to_string());
        }
        let resolved_path = resolve_model_path(self.active_project_dir(), &model.path);
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let model_id = model.id.clone();
        let unit_override = model.unit_override;
        let xf = model.transform;
        {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add Fixture Model Entry", None, project);
            if let Some(existing) = project.models.iter_mut().find(|m| m.id == model_id) {
                *existing = model;
            } else {
                project.models.push(model);
            }
        }

        if resolved_path.is_file()
            && let Ok(doc) =
                load_model_entry_cad_doc_transformed(&resolved_path, unit_override, &xf)
        {
            tab.assets.fixture_models.insert(model_id, Arc::new(doc));
            tab.assets.bump_fixture_models_revision();
        }
        tab.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Adds a project-level [`SharedAvoidRegion`] with atomic Undo.
    #[cfg(test)]
    pub fn add_shared_keepout_headless(&mut self, region: SharedAvoidRegion) {
        let tab = self.ensure_active_tab_mut();
        {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Add Shared Keep-Out Region", None, project);
            if let Some(existing) = project.avoid_regions.iter_mut().find(|r| r.id == region.id) {
                *existing = region;
            } else {
                project.avoid_regions.push(region);
            }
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
        {
            let tab = self
                .tab_manager
                .active_tab()
                .ok_or_else(|| "no active project tab".to_string())?;
            if !tab
                .project()
                .avoid_regions
                .iter()
                .any(|r| r.id == region_id)
            {
                return Err(format!("unknown shared keep-out region '{region_id}'"));
            }
        }
        let (_, op) = self.setup_op_checked(setup_idx, op_idx)?;
        if op.avoid.shared_region_ids.iter().any(|id| id == region_id) {
            return Ok(());
        }
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Link Shared Keep-Out Region", None, project);
            let setup = project
                .setups
                .get_mut(setup_idx)
                .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
            setup.operations[op_idx]
                .avoid
                .shared_region_ids
                .push(region_id.to_string());
            mark_ops_dirty_with_rest(setup, &[op_idx]);
        }
        self.invalidate_headless_scene_caches();
        Ok(())
    }

    /// Runs the Two-Sided Flip-Jig Wizard headlessly through
    /// [`crate::panels::workholding_wizards::FlipJigWizardModalState`], applying the plan to the
    /// active project and returning the computed [`FlipJigPlan`].
    pub fn run_flip_jig_wizard_headless(
        &mut self,
        cfg: FlipJigConfig,
    ) -> Result<FlipJigPlan, String> {
        self.run_workholding_wizard_harness(|modals, project, cad_doc, setup_idx, history| {
            modals
                .flip_jig_wizard
                .run_headless(project, cad_doc, setup_idx, cfg, history)
        })
    }

    /// Runs the Auto Soft-Jaw Generator Wizard headlessly through
    /// [`crate::panels::workholding_wizards::SoftJawWizardModalState`], applying any generated
    /// CNC setup to the active project and returning the computed [`SoftJawPlan`].
    pub fn run_soft_jaw_wizard_headless(
        &mut self,
        cfg: SoftJawConfig,
    ) -> Result<SoftJawPlan, String> {
        self.run_workholding_wizard_harness(|modals, project, cad_doc, setup_idx, history| {
            modals
                .soft_jaw_wizard
                .run_headless(project, cad_doc, setup_idx, cfg, history)
        })
    }
}
