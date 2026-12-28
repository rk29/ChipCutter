//! Atomic headless GUI driver primitives for orientation, stock placement, machine resolution,
//! rotary module fixtures, and `.chip.toml` round-trip persistence.

use chip_cad::CadDocument;
use chip_cam::{
    FixtureKind, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, StockTransform,
};
use chip_machines::{MachineDefinition, resolve_machine_definition_in};
use chip_project::{ProjectDocument, ToolpathCache};

use crate::{
    builders::gui_harness::new_headless_app,
    driver::{DriverModelPoseSpec, gui::GuiDriver},
    registry::StepError,
    workflows::orientation_workholding::compute_model_pose_from_spec,
};

impl GuiDriver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_rotary_module_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(8), setup_idx);
        let f_idx = self
            .app
            .add_rotary_module_fixture_headless(setup_idx, preset, include_tailstock)
            .map_err(StepError::Execution)?;
        let mut updated_fix = self.app.project().setups[setup_idx].fixtures[f_idx].clone();
        if let FixtureKind::RotaryModule(rot) = &mut updated_fix.kind {
            if let Some(chuck) = chuck_override {
                rot.chuck_kind = chuck;
            }
            if let Some(jaws) = jaw_override {
                rot.jaw_orientation = jaws;
            }
            rot.include_tailstock = include_tailstock;
        }
        self.app
            .execute_project_command_headless(chip_project::ProjectCommand::UpdateFixture {
                setup_idx,
                fixture_idx: f_idx,
                fixture: Box::new(updated_fix),
                undo_label: None,
            })
            .map_err(|e| StepError::Execution(format!("UpdateFixture rotary module: {e}")))?;
        *project = self.app.project().clone();
        Ok(f_idx)
    }

    pub(super) fn resolve_machine_profile_impl(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError> {
        let cfg_dir = self.workspaces.alloc_dir("bdd_gui_machine_resolve")?;
        resolve_machine_definition_in(id_or_alias, Some(&cfg_dir), None).map_err(|e| {
            StepError::Assertion(format!("failed to resolve machine '{id_or_alias}': {e}"))
        })
    }

    pub(super) fn set_setup_model_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &DriverModelPoseSpec,
    ) -> Result<(), StepError> {
        self.dirty_live_gui_state = true;
        let pose = compute_model_pose_from_spec(spec, cad_doc)?;
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(8), setup_idx);
        self.app
            .set_setup_model_transform_headless(setup_idx, pose)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(())
    }

    pub(super) fn revert_setup_model_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        _setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError> {
        let undone = self.app.undo_headless();
        *project = self.app.project().clone();
        Ok(undone)
    }

    pub(super) fn set_setup_stock_transform_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError> {
        self.dirty_live_gui_state = true;
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(8), setup_idx);
        self.app
            .set_setup_stock_transform_headless(setup_idx, transform)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(())
    }

    pub(super) fn save_and_reload_project_impl(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_gui_roundtrip")?;
        let proj_path = dir.join("roundtrip.chip.toml");
        self.app
            .install_headless_project_only(project.clone(), Some(&dir), 0);
        self.app.save_project_file(&proj_path);

        let (_ctx, mut reloaded_app) = new_headless_app();
        reloaded_app
            .open_project_headless(&proj_path)
            .map_err(|e| StepError::Execution(format!("GUI open_project_headless: {e}")))?;
        Ok(reloaded_app.project().clone())
    }
}
