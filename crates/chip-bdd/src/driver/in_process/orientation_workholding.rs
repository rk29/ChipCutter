//! Atomic in-process driver primitives for orientation, stock placement, machine resolution,
//! rotary module fixtures, and `.chip.toml` round-trip persistence.

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation,
    StockTransform,
};
use chip_machines::{MachineDefinition, resolve_machine_definition_in};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, TempExtractGuard,
    create_private_temp_extract_dir,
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
        let mut body = FixtureBody::default_rotary_module(
            String::new(),
            preset.short_name().to_string(),
            preset,
        );
        if let FixtureKind::RotaryModule(rot) = &mut body.kind {
            if let Some(setup) = project.setups.get(setup_idx)
                && setup.rotary.is_enabled()
            {
                rot.axis = setup.rotary.axis;
                rot.chuck_end_positive = setup.rotary.chuck_end_positive;
                rot.center_offset_wcs = setup.rotary.center_offset_wcs.clone();
            }
            if let Some(chuck) = chuck_override {
                rot.chuck_kind = chuck;
            }
            if let Some(jaws) = jaw_override {
                rot.jaw_orientation = jaws;
            }
            rot.include_tailstock = include_tailstock;
        }
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: None,
        });
        self.undo_history = std::mem::take(session.legacy_history_mut());
        *project = session.into_document();
        match res {
            Ok(CommandOutcome::FixtureAdded { fixture_idx, .. }) => Ok(fixture_idx),
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "add rotary module fixture: {e}"
            ))),
        }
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
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::SetSetupModelPose {
            setup_idx,
            transform: Some(pose),
            patch: None,
            undo_label: Some("Set Setup Model Pose".to_string()),
        });
        self.undo_history = std::mem::take(session.legacy_history_mut());
        *project = session.into_document();
        res.map_err(|e| StepError::Execution(format!("SetSetupModelPose failed: {e}")))?;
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
