//! Atomic in-process driver primitives for orientation, stock placement, machine resolution,
//! rotary module fixtures, and `.chip.toml` round-trip persistence.

use chip_cad::CadDocument;
use chip_cam::{
    FixtureKind, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, StockTransform,
};
use chip_machines::{MachineDefinition, resolve_machine_definition_in};
use chip_project::{
    ProjectCommand, ProjectDocument, ProjectSession, TempExtractGuard,
    add_rotary_module_fixture_in_setup, create_private_temp_extract_dir,
};

use crate::{
    driver::{DriverModelPoseSpec, in_process::InProcessDriver},
    registry::StepError,
    workflows::orientation_workholding::compute_model_pose_from_spec,
};

impl InProcessDriver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_rotary_module_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError> {
        let f_idx = add_rotary_module_fixture_in_setup(project, setup_idx, preset)
            .ok_or_else(|| StepError::Execution("add rotary module fixture".to_string()))?;
        if let FixtureKind::RotaryModule(rot) = &mut project.setups[setup_idx].fixtures[f_idx].kind
        {
            if let Some(chuck) = chuck_override {
                rot.chuck_kind = chuck;
            }
            if let Some(jaws) = jaw_override {
                rot.jaw_orientation = jaws;
            }
            rot.include_tailstock = include_tailstock;
        }
        Ok(f_idx)
    }

    pub(super) fn resolve_machine_profile_impl(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError> {
        let cfg_dir = create_private_temp_extract_dir("bdd_ip_machine_resolve")
            .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(cfg_dir.clone());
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
        let pose = compute_model_pose_from_spec(spec, cad_doc)?;
        self.undo_history
            .record_before_edit("Set Setup Model Pose", None, project);
        project.apply_setup_model_transform(setup_idx, pose);
        Ok(())
    }

    pub(super) fn revert_setup_model_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        _setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError> {
        Ok(self.undo_history.undo(project).is_some())
    }

    pub(super) fn set_setup_stock_transform_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::ConfigureSetupStock {
            setup_idx,
            stock: None,
            stock_transform: Some(transform),
        });
        self.undo_history = std::mem::take(session.legacy_history_mut());
        *project = session.into_document();
        res.map_err(|e| StepError::Execution(format!("ConfigureSetupStock failed: {e}")))?;
        Ok(())
    }

    pub(super) fn save_and_reload_project_impl(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError> {
        let temp_dir = create_private_temp_extract_dir("bdd_ip_roundtrip")
            .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(temp_dir.clone());
        let proj_path = temp_dir.join("roundtrip.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save project roundtrip: {e}")))?;
        ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload project roundtrip: {e}")))
    }
}
