//! Phase 53 (`p53-m5`) `InProcessDriver` implementations executing Setup & Operation Lifecycle
//! commands exclusively through [`ProjectSession::execute`] and [`ProjectSession::undo`].

use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};

use super::InProcessDriver;
use crate::{
    driver::lifecycle_commands_types::{
        LifecycleCommandOutcome, LifecycleCommandRequest, P53FaultRejectionObs, snapshot_setup_list,
    },
    registry::StepError,
    steps::params::{OpLifecycleChange, SetupLifecycleFault},
};

impl InProcessDriver {
    pub(super) fn p53_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        req: LifecycleCommandRequest,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        match req {
            LifecycleCommandRequest::Undo => self.p53_undo(project),
            LifecycleCommandRequest::AddSetup => self.p53_add_setup(project),
            LifecycleCommandRequest::DuplicateSetup { setup_idx } => {
                self.p53_duplicate_setup(project, setup_idx)
            }
            LifecycleCommandRequest::RemoveSetup { setup_idx } => {
                self.p53_remove_setup(project, setup_idx)
            }
            LifecycleCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => self.p53_rename_setup(project, setup_idx, new_name),
            LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            } => self.p53_apply_upstream_op_lifecycle(
                project,
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            ),
            LifecycleCommandRequest::SubmitInvalidSetupFault { fault } => {
                self.p53_submit_invalid_fault(project, fault)
            }
        }
    }

    fn p53_add_setup(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let mut session = ProjectSession::new(project.clone());
        let out = session
            .execute(ProjectCommand::AddSetup {
                name: None,
                work_offset: None,
                explicit_id: None,
                post_profile: None,
            })
            .map_err(|e| StepError::Execution(format!("AddSetup failed: {e}")))?;
        let CommandOutcome::SetupAdded {
            setup_idx,
            setup_id,
            wcs_slot,
        } = out
        else {
            return Err(StepError::Execution("unexpected AddSetup outcome".into()));
        };
        *project = session.doc().clone();
        self.p53_session = Some(session);
        Ok(LifecycleCommandOutcome::SetupAdded {
            setup_idx,
            setup_id,
            wcs_slot,
        })
    }

    fn p53_duplicate_setup(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let mut session = ProjectSession::new(project.clone());
        let out = session
            .execute(ProjectCommand::DuplicateSetup {
                setup_idx,
                name: None,
            })
            .map_err(|e| StepError::Execution(format!("DuplicateSetup failed: {e}")))?;
        let CommandOutcome::SetupDuplicated {
            source_idx,
            setup_idx: new_idx,
            setup_id,
            wcs_slot,
        } = out
        else {
            return Err(StepError::Execution(
                "unexpected DuplicateSetup outcome".into(),
            ));
        };
        *project = session.doc().clone();
        self.p53_session = Some(session);
        Ok(LifecycleCommandOutcome::SetupDuplicated {
            source_idx,
            setup_idx: new_idx,
            setup_id,
            wcs_slot,
        })
    }

    fn p53_remove_setup(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let mut session = ProjectSession::new(project.clone());
        let out = session
            .execute(ProjectCommand::RemoveSetup { setup_idx })
            .map_err(|e| StepError::Execution(format!("RemoveSetup failed: {e}")))?;
        let CommandOutcome::SetupRemoved {
            removed_id,
            remaining_setups,
            ..
        } = out
        else {
            return Err(StepError::Execution(
                "unexpected RemoveSetup outcome".into(),
            ));
        };
        *project = session.doc().clone();
        self.p53_session = Some(session);
        Ok(LifecycleCommandOutcome::SetupRemoved {
            removed_id,
            remaining_setups,
        })
    }

    fn p53_rename_setup(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        new_name: String,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let mut session = ProjectSession::new(project.clone());
        let out = session
            .execute(ProjectCommand::RenameSetup {
                setup_idx,
                name: new_name,
            })
            .map_err(|e| StepError::Execution(format!("RenameSetup failed: {e}")))?;
        let CommandOutcome::SetupRenamed {
            setup_idx,
            new_name,
            ..
        } = out
        else {
            return Err(StepError::Execution(
                "unexpected RenameSetup outcome".into(),
            ));
        };
        *project = session.doc().clone();
        self.p53_session = Some(session);
        Ok(LifecycleCommandOutcome::SetupRenamed {
            setup_idx,
            new_name,
        })
    }

    fn p53_apply_upstream_op_lifecycle(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        upstream_op_idx: usize,
        rest_op_idx: usize,
        change: OpLifecycleChange,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let rest_op_id = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(rest_op_idx))
            .map(|o| o.id.clone())
            .ok_or_else(|| {
                StepError::MissingState(format!(
                    "rest op index {rest_op_idx} in setup #{setup_idx}"
                ))
            })?;
        let cmd = match change {
            OpLifecycleChange::ReorderAfterRest => ProjectCommand::ReorderOperation {
                setup_idx,
                from_idx: upstream_op_idx,
                to_slot: rest_op_idx + 1,
            },
            OpLifecycleChange::SuppressOperation => ProjectCommand::SetOperationSuppressed {
                setup_idx,
                op_idx: upstream_op_idx,
                suppressed: true,
            },
            OpLifecycleChange::DuplicateOperation => ProjectCommand::DuplicateOperation {
                setup_idx,
                op_idx: upstream_op_idx,
                name: None,
            },
            OpLifecycleChange::RemoveOperation => ProjectCommand::RemoveOperation {
                setup_idx,
                op_idx: upstream_op_idx,
            },
        };
        let mut session = ProjectSession::new(project.clone());
        session
            .execute(cmd)
            .map_err(|e| StepError::Execution(format!("upstream op lifecycle failed: {e}")))?;
        *project = session.doc().clone();
        self.p53_session = Some(session);
        Ok(LifecycleCommandOutcome::UpstreamOpChanged { change, rest_op_id })
    }

    fn p53_submit_invalid_fault(
        &mut self,
        project: &mut ProjectDocument,
        fault: SetupLifecycleFault,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let setups_before = snapshot_setup_list(project);
        let cmd = match fault {
            SetupLifecycleFault::BlankSetupName => ProjectCommand::RenameSetup {
                setup_idx: 0,
                name: "   \t  ".to_string(),
            },
            SetupLifecycleFault::OutOfRangeSetupIndex => ProjectCommand::RenameSetup {
                setup_idx: project.setups.len() + 5,
                name: "Out Of Range Setup".to_string(),
            },
            SetupLifecycleFault::RemovingLastSetup => ProjectCommand::RemoveSetup { setup_idx: 0 },
        };
        let mut session = ProjectSession::new(project.clone());
        let (rejected, error_message) = match session.execute(cmd) {
            Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
            Err(err) => (true, err.to_string()),
        };
        *project = session.doc().clone();
        let setups_after = snapshot_setup_list(project);
        self.p53_session = Some(session);
        Ok(LifecycleCommandOutcome::InvalidSetupRejected(
            P53FaultRejectionObs {
                fault,
                rejected,
                error_message,
                setups_before,
                setups_after,
            },
        ))
    }

    fn p53_undo(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let session = self.p53_session.as_mut().ok_or_else(|| {
            StepError::MissingState("active ProjectSession for InProcess Undo".to_string())
        })?;
        let label = session.undo();
        *project = session.doc().clone();
        Ok(LifecycleCommandOutcome::Undone { label })
    }
}
