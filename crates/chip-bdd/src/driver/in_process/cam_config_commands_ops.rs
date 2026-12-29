//! `InProcessDriver` implementations executing D1 Setup Config, D3 Keep-Out, and D2 Operation
//! Config / Advisor commands exclusively through [`ProjectSession::execute`] and
//! [`ProjectSession::undo`].

use chip_cad::BodyId;
use chip_cam::{
    OperationKind, PinWcsZDatum, RotaryDriveMode, StockConfig, StockTransform, TabPlacementMode,
    WcsOriginMode,
};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_math::ParamLength;
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession,
    SelectionEditMode, SelectionTarget, analyze_project_machinability,
};

use super::InProcessDriver;
use crate::{
    builders::tools::first_builtin_drill,
    driver::cam_config_commands_types::{
        CamConfigCommandOutcome, CamConfigCommandRequest, OperationConfigSnapshot,
        SetupConfigSnapshot, snapshot_keepout_list,
    },
    registry::StepError,
    steps::params::{
        KeepOutChange, KeepOutFault, OpConfigFault, SetupConfigChange, SetupConfigFault,
    },
    workflows::cam_config::{
        apply_advisor_fixes_with, build_relative_box_top_stock, build_relative_cylinder_stock,
        build_shifted_top_front_left_wcs, build_simultaneous_4axis_rotary, draft_op_with_stepdown,
        draft_op_with_stepover, finish_keepout_fault_obs, finish_op_fault_obs,
        finish_setup_fault_obs, manual_tab_anchor, sketch_layer_all_selection,
    },
};

impl InProcessDriver {
    fn open_p55_session(&mut self, project: &ProjectDocument) -> ProjectSession {
        if let Some(existing) = self.p55_session.take()
            && existing.doc() == project
        {
            return existing;
        }
        ProjectSession::new(project.clone())
    }

    fn finish_p55_session(&mut self, project: &mut ProjectDocument, session: ProjectSession) {
        *project = session.doc().clone();
        self.p55_session = Some(session);
    }

    fn exec_p55_cmd(
        &mut self,
        project: &mut ProjectDocument,
        label: &str,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let out = session
            .execute(cmd)
            .map_err(|e| StepError::Execution(format!("{label} failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(out)
    }

    pub(super) fn p55_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        req: CamConfigCommandRequest,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        match req {
            CamConfigCommandRequest::Undo => {
                let mut session = self
                    .p55_session
                    .take()
                    .ok_or_else(|| StepError::MissingState("p55_session for Undo".to_string()))?;
                let label = session.undo();
                if label.is_none() {
                    self.p55_session = Some(session);
                    return Err(StepError::Assertion(
                        "InProcess ProjectSession::undo() returned None".to_string(),
                    ));
                }
                self.finish_p55_session(project, session);
                Ok(CamConfigCommandOutcome::Undone { label })
            }
            CamConfigCommandRequest::ConfigureRelativeCylindricalStock {
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            } => {
                let stock = build_relative_cylinder_stock(
                    project,
                    setup_idx,
                    radial_allowance_mm,
                    axial_allowance_mm,
                );
                self.exec_p55_cmd(
                    project,
                    "ConfigureSetupStock",
                    ProjectCommand::ConfigureSetupStock {
                        setup_idx,
                        stock: Some(stock),
                        stock_transform: None,
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::UpdateRelativeBoxTopAllowance {
                setup_idx,
                top_allowance_mm,
            } => {
                let stock = build_relative_box_top_stock(project, setup_idx, top_allowance_mm)?;
                self.exec_p55_cmd(
                    project,
                    "ConfigureSetupStock",
                    ProjectCommand::ConfigureSetupStock {
                        setup_idx,
                        stock: Some(stock),
                        stock_transform: None,
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ConfigureSimultaneous4AxisRotary {
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            } => {
                let rotary = build_simultaneous_4axis_rotary(
                    project,
                    setup_idx,
                    chuck_diameter_mm,
                    clearance_offset_mm,
                );
                self.exec_p55_cmd(
                    project,
                    "ConfigureSetupRotary",
                    ProjectCommand::ConfigureSetupRotary { setup_idx, rotary },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ChangeUpstreamSetupConfig { setup_idx, change } => {
                let cmd = match change {
                    SetupConfigChange::StockAllowance => {
                        let mut stock = project.setups[setup_idx].stock.clone();
                        match &mut stock {
                            StockConfig::RelativeBox { top_offset_z, .. } => {
                                *top_offset_z = ParamLength::from_mm(top_offset_z.value_mm + 1.5);
                            }
                            StockConfig::FixedBox { height_z, .. } => {
                                *height_z = ParamLength::from_mm(height_z.value_mm + 1.5);
                            }
                            StockConfig::RelativeCylinder { top_offset, .. } => {
                                *top_offset = ParamLength::from_mm(top_offset.value_mm + 1.5);
                            }
                            StockConfig::FixedCylinder { length, .. } => {
                                *length = ParamLength::from_mm(length.value_mm + 1.5);
                            }
                        }
                        ProjectCommand::ConfigureSetupStock {
                            setup_idx,
                            stock: Some(stock),
                            stock_transform: None,
                        }
                    }
                    SetupConfigChange::WorkOrigin => ProjectCommand::ConfigureSetupWcs {
                        setup_idx,
                        wcs_slot: None,
                        wcs: Some(Box::new(build_shifted_top_front_left_wcs(
                            project, setup_idx,
                        ))),
                        heights: None,
                        emit_probe_datum_macro: None,
                    },
                    SetupConfigChange::RotaryConfiguration => {
                        let mut rotary = project.setups[setup_idx].rotary.clone();
                        rotary.mode = RotaryDriveMode::Indexed3Plus1;
                        rotary.clearance_radial_offset = ParamLength::from_mm(8.0);
                        ProjectCommand::ConfigureSetupRotary { setup_idx, rotary }
                    }
                    SetupConfigChange::TargetBodies => ProjectCommand::SetSetupTargetBodies {
                        setup_idx,
                        target_bodies: vec![BodyId(0)],
                    },
                };
                self.exec_p55_cmd(project, "upstream setup change", cmd)?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::AssignSetupPostProfile {
                setup_idx,
                post_profile,
            } => {
                self.exec_p55_cmd(
                    project,
                    "SetSetupPostProfile",
                    ProjectCommand::SetSetupPostProfile {
                        setup_idx,
                        post_profile,
                    },
                )?;
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidSetupConfigFault { setup_idx, fault } => {
                let mut session = self.open_p55_session(project);
                let before = SetupConfigSnapshot::from_setup(&session.doc().setups[setup_idx]);
                let s0 = session.doc().setups[setup_idx].id.clone();
                let s1 = session
                    .doc()
                    .setups
                    .get(1)
                    .map_or_else(|| "setup_2".to_string(), |s| s.id.clone());
                let cmd = match fault {
                    SetupConfigFault::SelfCarryoverLink => ProjectCommand::SetSetupCarryover {
                        setup_idx,
                        carryover_from_setup_id: Some(s0),
                    },
                    SetupConfigFault::CyclicCarryoverLink => ProjectCommand::SetSetupCarryover {
                        setup_idx,
                        carryover_from_setup_id: Some(s1),
                    },
                    SetupConfigFault::MissingFixturePinOrigin => {
                        let mut wcs = session.doc().setups[setup_idx].wcs.clone();
                        wcs.origin = WcsOriginMode::FixtureDatumPin {
                            fixture_id: "missing_plate".to_string(),
                            pin_id: "missing_pin".to_string(),
                            z_datum: PinWcsZDatum::StockTop,
                        };
                        ProjectCommand::ConfigureSetupWcs {
                            setup_idx,
                            wcs_slot: None,
                            wcs: Some(Box::new(wcs)),
                            heights: None,
                            emit_probe_datum_macro: None,
                        }
                    }
                    SetupConfigFault::BlankPostProfile => ProjectCommand::SetSetupPostProfile {
                        setup_idx,
                        post_profile: "   ".to_string(),
                    },
                    SetupConfigFault::NonFiniteStockTransform => {
                        ProjectCommand::ConfigureSetupStock {
                            setup_idx,
                            stock: None,
                            stock_transform: Some(StockTransform::with_euler_deg(
                                [0.0, 0.0, 0.0],
                                [f64::NAN, 0.0, 0.0],
                            )),
                        }
                    }
                };
                let (rejected, error_message) = match session.execute(cmd) {
                    Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                    Err(err) => (true, err.to_string()),
                };
                let after = SetupConfigSnapshot::from_setup(&session.doc().setups[setup_idx]);
                self.finish_p55_session(project, session);
                Ok(finish_setup_fault_obs(
                    fault,
                    before,
                    after,
                    rejected,
                    error_message,
                ))
            }
            CamConfigCommandRequest::CreateSharedKeepOut {
                name,
                sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            } => {
                let CommandOutcome::SharedKeepOutAdded { region_id, .. } = self.exec_p55_cmd(
                    project,
                    "AddSharedKeepOut",
                    ProjectCommand::AddSharedKeepOut {
                        id: None,
                        name: Some(name),
                        selections: vec![sketch_layer_all_selection(sketch_id)],
                        fixture_ids: Vec::new(),
                        radial_clearance: Some(ParamLength::from_mm(radial_clearance_mm)),
                        axial_clearance: Some(ParamLength::from_mm(axial_clearance_mm)),
                        suppressed: false,
                        insert_at: None,
                        link_to_op: None,
                    },
                )?
                else {
                    return Err(StepError::Execution(
                        "unexpected AddSharedKeepOut outcome".to_string(),
                    ));
                };
                Ok(CamConfigCommandOutcome::KeepOutCreated { region_id })
            }
            CamConfigCommandRequest::ApplySharedKeepOutChange {
                setup_idx,
                rough_op_idx,
                region_id,
                change,
            } => {
                let cmd = match change {
                    KeepOutChange::ClearanceUpdate => ProjectCommand::UpdateSharedKeepOut {
                        region_id,
                        name: None,
                        selections: None,
                        fixture_ids: None,
                        radial_clearance: Some(Some(ParamLength::from_mm(4.5))),
                        axial_clearance: None,
                        suppressed: None,
                    },
                    KeepOutChange::SuppressionToggle => ProjectCommand::UpdateSharedKeepOut {
                        region_id,
                        name: None,
                        selections: None,
                        fixture_ids: None,
                        radial_clearance: None,
                        axial_clearance: None,
                        suppressed: Some(true),
                    },
                    KeepOutChange::UnlinkFromOperation => ProjectCommand::SetOperationKeepOutLink {
                        setup_idx,
                        op_idx: rough_op_idx,
                        region_id,
                        linked: false,
                    },
                    KeepOutChange::RemoveSharedRegion => {
                        ProjectCommand::RemoveSharedKeepOut { region_id }
                    }
                };
                self.exec_p55_cmd(project, "shared keep-out change", cmd)?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::ApplySharedKeepOutToAllSetupOps {
                setup_idx,
                region_id,
            } => {
                self.exec_p55_cmd(
                    project,
                    "SetSetupKeepOutForAllOps",
                    ProjectCommand::SetSetupKeepOutForAllOps {
                        setup_idx,
                        region_id: Some(region_id),
                        linked: true,
                        avoid_all_fixtures: None,
                    },
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::PromoteLocalKeepOutToShared {
                setup_idx,
                op_idx,
                name,
            } => {
                let CommandOutcome::LocalKeepOutPromotedToShared { region_id, .. } = self
                    .exec_p55_cmd(
                        project,
                        "PromoteLocalKeepOutToShared",
                        ProjectCommand::PromoteLocalKeepOutToShared {
                            setup_idx,
                            op_idx,
                            name: Some(name),
                        },
                    )?
                else {
                    return Err(StepError::Execution(
                        "unexpected PromoteLocalKeepOutToShared outcome".to_string(),
                    ));
                };
                Ok(CamConfigCommandOutcome::KeepOutPromoted { region_id })
            }
            CamConfigCommandRequest::DetachSharedKeepOutToLocal {
                setup_idx,
                op_idx,
                region_id,
            } => {
                self.exec_p55_cmd(
                    project,
                    "DetachSharedKeepOutToLocal",
                    ProjectCommand::DetachSharedKeepOutToLocal {
                        setup_idx,
                        op_idx,
                        region_id,
                    },
                )?;
                Ok(CamConfigCommandOutcome::KeepOutDetached)
            }
            CamConfigCommandRequest::RemoveSharedKeepOut { region_id } => {
                self.exec_p55_cmd(
                    project,
                    "RemoveSharedKeepOut",
                    ProjectCommand::RemoveSharedKeepOut { region_id },
                )?;
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidKeepOutFault {
                existing_region_id,
                fault,
            } => {
                let mut session = self.open_p55_session(project);
                let before = snapshot_keepout_list(session.doc());
                let cmd = match fault {
                    KeepOutFault::DuplicateKeepOutId => ProjectCommand::AddSharedKeepOut {
                        id: Some(existing_region_id),
                        name: Some("Duplicate Keep-Out".to_string()),
                        selections: Vec::new(),
                        fixture_ids: Vec::new(),
                        radial_clearance: Some(ParamLength::from_mm(2.0)),
                        axial_clearance: None,
                        suppressed: false,
                        insert_at: None,
                        link_to_op: None,
                    },
                    KeepOutFault::UnknownKeepOutId => ProjectCommand::UpdateSharedKeepOut {
                        region_id: "nonexistent_keepout_id".to_string(),
                        name: None,
                        selections: None,
                        fixture_ids: None,
                        radial_clearance: Some(Some(ParamLength::from_mm(2.0))),
                        axial_clearance: None,
                        suppressed: None,
                    },
                    KeepOutFault::NegativeKeepOutClearance => ProjectCommand::UpdateSharedKeepOut {
                        region_id: existing_region_id,
                        name: None,
                        selections: None,
                        fixture_ids: None,
                        radial_clearance: Some(Some(ParamLength::from_mm(-2.5))),
                        axial_clearance: None,
                        suppressed: None,
                    },
                };
                let (rejected, error_message) = match session.execute(cmd) {
                    Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                    Err(err) => (true, err.to_string()),
                };
                let after = snapshot_keepout_list(session.doc());
                self.finish_p55_session(project, session);
                Ok(finish_keepout_fault_obs(
                    fault,
                    before,
                    after,
                    rejected,
                    error_message,
                ))
            }
            CamConfigCommandRequest::UpdateOpMaxStepdown {
                setup_idx,
                op_idx,
                stepdown_mm,
            } => {
                let draft = draft_op_with_stepdown(project, setup_idx, op_idx, stepdown_mm);
                self.exec_p55_cmd(
                    project,
                    "UpdateOperationConfig",
                    ProjectCommand::UpdateOperationConfig {
                        setup_idx,
                        op_idx,
                        operation: Box::new(draft),
                        undo_label: Some("Update Operation Stepdown".to_string()),
                        embed_tools: Vec::new(),
                    },
                )?;
                Ok(CamConfigCommandOutcome::OperationUpdated)
            }
            CamConfigCommandRequest::UpdateOpStepover {
                setup_idx,
                op_idx,
                stepover_mm,
            } => {
                let draft = draft_op_with_stepover(project, setup_idx, op_idx, stepover_mm)?;
                self.exec_p55_cmd(
                    project,
                    "UpdateOperationConfig",
                    ProjectCommand::UpdateOperationConfig {
                        setup_idx,
                        op_idx,
                        operation: Box::new(draft),
                        undo_label: Some("Update Operation Stepover".to_string()),
                        embed_tools: Vec::new(),
                    },
                )?;
                Ok(CamConfigCommandOutcome::OperationUpdated)
            }
            CamConfigCommandRequest::AssignCompatibleToolFromGlobalLibrary {
                setup_idx,
                op_idx,
                tool,
            } => {
                let CommandOutcome::OperationToolAssigned {
                    tool_id, preset_id, ..
                } = self.exec_p55_cmd(
                    project,
                    "AssignOperationTool",
                    ProjectCommand::AssignOperationTool {
                        setup_idx,
                        op_idx,
                        tool,
                        preset_id: None,
                        clear_feed_overrides: false,
                    },
                )?
                else {
                    return Err(StepError::Execution(
                        "unexpected AssignOperationTool outcome".to_string(),
                    ));
                };
                Ok(CamConfigCommandOutcome::ToolAssigned {
                    tool_id,
                    preset_id: Some(preset_id),
                })
            }
            CamConfigCommandRequest::ReplaceOpMachiningSelection {
                setup_idx,
                op_idx,
                sketch_id,
            } => {
                self.exec_p55_cmd(
                    project,
                    "SetOperationSelections",
                    ProjectCommand::SetOperationSelections {
                        setup_idx,
                        op_idx,
                        target: SelectionTarget::Machining,
                        mode: SelectionEditMode::Replace,
                        items: vec![sketch_layer_all_selection(sketch_id)],
                    },
                )?;
                let selections = project.setups[setup_idx].operations[op_idx]
                    .selections
                    .clone();
                Ok(CamConfigCommandOutcome::SelectionReplaced { selections })
            }
            CamConfigCommandRequest::PlaceManualHoldingTab {
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            } => {
                self.exec_p55_cmd(
                    project,
                    "SetOperationHoldingTabs",
                    ProjectCommand::SetOperationHoldingTabs {
                        setup_idx,
                        op_idx,
                        enabled: Some(true),
                        placement: Some(TabPlacementMode::Manual),
                        manual_anchors: Some(vec![manual_tab_anchor(s_norm, world_point_mm)]),
                        undo_label: Some("Place Manual Holding Tab".to_string()),
                    },
                )?;
                Ok(CamConfigCommandOutcome::ManualTabPlaced)
            }
            CamConfigCommandRequest::ApplySafeMachinabilityFixes => {
                let mut session = self.open_p55_session(project);
                let machine =
                    resolve_machine_definition(session.doc().effective_machine_id(), None)
                        .unwrap_or_else(|_| builtin_generic_machine());
                let applied_count = apply_advisor_fixes_with(
                    &mut session,
                    ProjectSession::doc,
                    |s| analyze_project_machinability(s.doc(), &machine, None),
                    |s, si, oi, fix| match s.execute(ProjectCommand::ApplyMachinabilityFix {
                        setup_idx: si,
                        op_idx: oi,
                        fix,
                    }) {
                        Ok(CommandOutcome::MachinabilityFixApplied { applied: true, .. }) => {
                            Ok(true)
                        }
                        Ok(_) | Err(CommandError::OperationSuppressed { .. }) => Ok(false),
                        Err(e) => Err(StepError::Execution(format!(
                            "ApplyMachinabilityFix failed: {e}"
                        ))),
                    },
                )?;
                self.finish_p55_session(project, session);
                Ok(CamConfigCommandOutcome::AdvisorFixesApplied { applied_count })
            }
            CamConfigCommandRequest::SaveDerivedPresetForOp {
                setup_idx,
                op_idx,
                max_spindle_rpm,
            } => {
                let CommandOutcome::OperationDerivedPresetMaterialized { preset_id, .. } = self
                    .exec_p55_cmd(
                        project,
                        "MaterializeOperationDerivedPreset",
                        ProjectCommand::MaterializeOperationDerivedPreset {
                            setup_idx,
                            op_idx,
                            tool_fallback: None,
                            max_spindle_rpm,
                        },
                    )?
                else {
                    return Err(StepError::Execution(
                        "unexpected MaterializeOperationDerivedPreset outcome".to_string(),
                    ));
                };
                Ok(CamConfigCommandOutcome::DerivedPresetSaved { preset_id })
            }
            CamConfigCommandRequest::SubmitInvalidOpConfigFault {
                setup_idx,
                op_idx,
                fault,
            } => {
                let mut session = self.open_p55_session(project);
                let before_op = OperationConfigSnapshot::from_operation(
                    &session.doc().setups[setup_idx].operations[op_idx],
                );
                let before_op_count = session.doc().setups[setup_idx].operations.len();
                let existing_id = session.doc().setups[setup_idx].operations[op_idx]
                    .id
                    .clone();
                let cmd = match fault {
                    OpConfigFault::IncompatibleCutterKind => ProjectCommand::AssignOperationTool {
                        setup_idx,
                        op_idx,
                        tool: first_builtin_drill()?,
                        preset_id: None,
                        clear_feed_overrides: false,
                    },
                    OpConfigFault::DuplicateOperationId => ProjectCommand::AddOperation {
                        setup_idx,
                        kind: OperationKind::Pocket2D,
                        adaptive_2d: false,
                        name: Some("Duplicate Op".to_string()),
                        tool_library: None,
                        explicit_id: Some(existing_id),
                        tool_id: None,
                    },
                    OpConfigFault::OutOfRangeOperationIndex => {
                        let draft = session.doc().setups[setup_idx].operations[op_idx].clone();
                        ProjectCommand::UpdateOperationConfig {
                            setup_idx,
                            op_idx: 99,
                            operation: Box::new(draft),
                            undo_label: None,
                            embed_tools: Vec::new(),
                        }
                    }
                    OpConfigFault::NonFiniteFeedrateOverride => {
                        let mut draft = session.doc().setups[setup_idx].operations[op_idx].clone();
                        draft.feed_overrides.cutting_feed_mm_min = Some(f64::NAN);
                        ProjectCommand::UpdateOperationConfig {
                            setup_idx,
                            op_idx,
                            operation: Box::new(draft),
                            undo_label: None,
                            embed_tools: Vec::new(),
                        }
                    }
                    OpConfigFault::BlankOperationName => {
                        let mut draft = session.doc().setups[setup_idx].operations[op_idx].clone();
                        draft.name = "   ".to_string();
                        ProjectCommand::UpdateOperationConfig {
                            setup_idx,
                            op_idx,
                            operation: Box::new(draft),
                            undo_label: None,
                            embed_tools: Vec::new(),
                        }
                    }
                };
                let (rejected, error_message) = match session.execute(cmd) {
                    Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                    Err(err) => (true, err.to_string()),
                };
                let after_op = OperationConfigSnapshot::from_operation(
                    &session.doc().setups[setup_idx].operations[op_idx],
                );
                let after_op_count = session.doc().setups[setup_idx].operations.len();
                self.finish_p55_session(project, session);
                Ok(finish_op_fault_obs(
                    fault,
                    before_op,
                    after_op,
                    before_op_count,
                    after_op_count,
                    rejected,
                    error_message,
                ))
            }
        }
    }
}
