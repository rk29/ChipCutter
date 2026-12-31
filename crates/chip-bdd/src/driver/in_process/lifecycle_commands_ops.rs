//! Phase 53 (`p53-m5`) `InProcessDriver` implementations executing Setup & Operation Lifecycle
//! commands exclusively through [`ProjectSession::execute`] and [`ProjectSession::undo`].

use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};

use super::{InProcessDriver, SessionSlot};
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
            LifecycleCommandRequest::Undo => {
                let session = self.p53_session.as_mut().ok_or_else(|| {
                    StepError::MissingState("active ProjectSession for InProcess Undo".to_string())
                })?;
                let label = session.undo();
                *project = session.doc().clone();
                Ok(LifecycleCommandOutcome::Undone { label })
            }
            LifecycleCommandRequest::AddSetup => {
                let CommandOutcome::SetupAdded {
                    setup_idx,
                    setup_id,
                    wcs_slot,
                } = self.exec_session_cmd(
                    SessionSlot::P53,
                    project,
                    "AddSetup",
                    ProjectCommand::AddSetup {
                        name: None,
                        work_offset: None,
                        explicit_id: None,
                        post_profile: None,
                        post_profile_file: None,
                    },
                )?
                else {
                    return Err(StepError::Execution("unexpected AddSetup outcome".into()));
                };
                Ok(LifecycleCommandOutcome::SetupAdded {
                    setup_idx,
                    setup_id,
                    wcs_slot,
                })
            }
            LifecycleCommandRequest::DuplicateSetup { setup_idx } => {
                let CommandOutcome::SetupDuplicated {
                    source_idx,
                    setup_idx: new_idx,
                    setup_id,
                    wcs_slot,
                } = self.exec_session_cmd(
                    SessionSlot::P53,
                    project,
                    "DuplicateSetup",
                    ProjectCommand::DuplicateSetup {
                        setup_idx,
                        name: None,
                    },
                )?
                else {
                    return Err(StepError::Execution(
                        "unexpected DuplicateSetup outcome".into(),
                    ));
                };
                Ok(LifecycleCommandOutcome::SetupDuplicated {
                    source_idx,
                    setup_idx: new_idx,
                    setup_id,
                    wcs_slot,
                })
            }
            LifecycleCommandRequest::RemoveSetup { setup_idx } => {
                let CommandOutcome::SetupRemoved {
                    removed_id,
                    remaining_setups,
                    ..
                } = self.exec_session_cmd(
                    SessionSlot::P53,
                    project,
                    "RemoveSetup",
                    ProjectCommand::RemoveSetup { setup_idx },
                )?
                else {
                    return Err(StepError::Execution(
                        "unexpected RemoveSetup outcome".into(),
                    ));
                };
                Ok(LifecycleCommandOutcome::SetupRemoved {
                    removed_id,
                    remaining_setups,
                })
            }
            LifecycleCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => {
                let CommandOutcome::SetupRenamed {
                    setup_idx,
                    new_name,
                    ..
                } = self.exec_session_cmd(
                    SessionSlot::P53,
                    project,
                    "RenameSetup",
                    ProjectCommand::RenameSetup {
                        setup_idx,
                        name: new_name,
                    },
                )?
                else {
                    return Err(StepError::Execution(
                        "unexpected RenameSetup outcome".into(),
                    ));
                };
                Ok(LifecycleCommandOutcome::SetupRenamed {
                    setup_idx,
                    new_name,
                })
            }
            LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            } => {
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
                    OpLifecycleChange::SuppressOperation => {
                        ProjectCommand::SetOperationSuppressed {
                            setup_idx,
                            op_idx: upstream_op_idx,
                            suppressed: true,
                        }
                    }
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
                self.exec_session_cmd(SessionSlot::P53, project, "upstream op lifecycle", cmd)?;
                Ok(LifecycleCommandOutcome::UpstreamOpChanged { change, rest_op_id })
            }
            LifecycleCommandRequest::SubmitInvalidSetupFault { fault } => {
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
                    SetupLifecycleFault::RemovingLastSetup => {
                        ProjectCommand::RemoveSetup { setup_idx: 0 }
                    }
                };
                let (rejected, error_message, _) = self.probe_session_fault(project, cmd, None);
                self.p53_session = Some(ProjectSession::new(project.clone()));
                let setups_after = snapshot_setup_list(project);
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
        }
    }
}
