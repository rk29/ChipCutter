//! Phase 55 (`p55-m5`) `InProcessDriver` implementations executing D1 Setup Config, D3 Keep-Out,
//! and D2 Operation Config / Advisor commands exclusively through [`ProjectSession::execute`] and
//! [`ProjectSession::undo`].

use chip_cad::BodyId;
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, MachinabilitySeverity, ManualTabAnchor, OperationKind,
    PinWcsZDatum, RotaryDriveMode, StockAxis, StockConfig, StockTransform, StrategyParams,
    TabPlacementMode, WcsOriginMode,
};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_math::{DVec3, ParamLength};
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession,
    SelectionEditMode, SelectionTarget, analyze_project_machinability,
};
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};

use super::InProcessDriver;
use crate::{
    driver::cam_config_commands_types::{
        CamConfigCommandOutcome, CamConfigCommandRequest, OperationConfigSnapshot,
        P55KeepOutFaultObs, P55OpFaultObs, P55SetupFaultObs, SetupConfigSnapshot,
        snapshot_keepout_list,
    },
    registry::StepError,
    steps::params::{
        KeepOutChange, KeepOutFault, OpConfigFault, SetupConfigChange, SetupConfigFault,
    },
};

fn first_builtin_drill() -> Result<Tool, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .ok_or_else(|| StepError::Execution("starter library missing drill tool".to_string()))
}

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

    pub(super) fn p55_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        req: CamConfigCommandRequest,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        match req {
            CamConfigCommandRequest::Undo => self.p55_undo(project),
            CamConfigCommandRequest::ConfigureRelativeCylindricalStock {
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            } => self.p55_configure_rel_cyl_stock(
                project,
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            ),
            CamConfigCommandRequest::UpdateRelativeBoxTopAllowance {
                setup_idx,
                top_allowance_mm,
            } => self.p55_update_rel_box_top(project, setup_idx, top_allowance_mm),
            CamConfigCommandRequest::ConfigureSimultaneous4AxisRotary {
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            } => self.p55_configure_sim_4axis(
                project,
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            ),
            CamConfigCommandRequest::ChangeUpstreamSetupConfig { setup_idx, change } => {
                self.p55_change_upstream_setup(project, setup_idx, change)
            }
            CamConfigCommandRequest::AssignSetupPostProfile {
                setup_idx,
                post_profile,
            } => self.p55_assign_post_profile(project, setup_idx, post_profile),
            CamConfigCommandRequest::SubmitInvalidSetupConfigFault { setup_idx, fault } => {
                self.p55_submit_setup_fault(project, setup_idx, fault)
            }
            CamConfigCommandRequest::CreateSharedKeepOut {
                name,
                sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            } => self.p55_create_keepout(
                project,
                name,
                sketch_id,
                radial_clearance_mm,
                axial_clearance_mm,
            ),
            CamConfigCommandRequest::ApplySharedKeepOutChange {
                setup_idx,
                rough_op_idx,
                region_id,
                change,
            } => self.p55_apply_keepout_change(project, setup_idx, rough_op_idx, region_id, change),
            CamConfigCommandRequest::ApplySharedKeepOutToAllSetupOps {
                setup_idx,
                region_id,
            } => self.p55_apply_keepout_all_ops(project, setup_idx, region_id),
            CamConfigCommandRequest::PromoteLocalKeepOutToShared {
                setup_idx,
                op_idx,
                name,
            } => self.p55_promote_keepout(project, setup_idx, op_idx, name),
            CamConfigCommandRequest::DetachSharedKeepOutToLocal {
                setup_idx,
                op_idx,
                region_id,
            } => self.p55_detach_keepout(project, setup_idx, op_idx, region_id),
            CamConfigCommandRequest::RemoveSharedKeepOut { region_id } => {
                self.p55_remove_keepout(project, region_id)
            }
            CamConfigCommandRequest::SubmitInvalidKeepOutFault {
                existing_region_id,
                fault,
            } => self.p55_submit_keepout_fault(project, existing_region_id, fault),
            CamConfigCommandRequest::UpdateOpMaxStepdown {
                setup_idx,
                op_idx,
                stepdown_mm,
            } => self.p55_update_op_stepdown(project, setup_idx, op_idx, stepdown_mm),
            CamConfigCommandRequest::UpdateOpStepover {
                setup_idx,
                op_idx,
                stepover_mm,
            } => self.p55_update_op_stepover(project, setup_idx, op_idx, stepover_mm),
            CamConfigCommandRequest::AssignCompatibleToolFromGlobalLibrary {
                setup_idx,
                op_idx,
                tool,
            } => self.p55_assign_tool(project, setup_idx, op_idx, tool),
            CamConfigCommandRequest::ReplaceOpMachiningSelection {
                setup_idx,
                op_idx,
                sketch_id,
            } => self.p55_replace_selection(project, setup_idx, op_idx, sketch_id),
            CamConfigCommandRequest::PlaceManualHoldingTab {
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            } => self.p55_place_manual_tab(project, setup_idx, op_idx, s_norm, world_point_mm),
            CamConfigCommandRequest::ApplySafeMachinabilityFixes => {
                self.p55_apply_advisor_fixes(project)
            }
            CamConfigCommandRequest::SaveDerivedPresetForOp {
                setup_idx,
                op_idx,
                max_spindle_rpm,
            } => self.p55_save_derived_preset(project, setup_idx, op_idx, max_spindle_rpm),
            CamConfigCommandRequest::SubmitInvalidOpConfigFault {
                setup_idx,
                op_idx,
                fault,
            } => self.p55_submit_op_fault(project, setup_idx, op_idx, fault),
        }
    }

    fn p55_undo(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<CamConfigCommandOutcome, StepError> {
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

    fn p55_configure_rel_cyl_stock(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        radial_allowance_mm: f64,
        axial_allowance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let axis = match &session.doc().setups[setup_idx].stock {
            StockConfig::RelativeCylinder { axis, .. }
            | StockConfig::FixedCylinder { axis, .. } => *axis,
            _ => StockAxis::X,
        };
        let stock = StockConfig::RelativeCylinder {
            axis,
            radial_offset: ParamLength::from_mm(radial_allowance_mm),
            top_offset: ParamLength::from_mm(axial_allowance_mm),
            bottom_offset: ParamLength::from_mm(0.0),
        };
        session
            .execute(ProjectCommand::ConfigureSetupStock {
                setup_idx,
                stock: Some(stock),
                stock_transform: None,
            })
            .map_err(|e| StepError::Execution(format!("ConfigureSetupStock failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_update_rel_box_top(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        top_allowance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let mut stock = session.doc().setups[setup_idx].stock.clone();
        if let StockConfig::RelativeBox {
            ref mut top_offset_z,
            ..
        } = stock
        {
            *top_offset_z = ParamLength::from_mm(top_allowance_mm);
        } else {
            return Err(StepError::Execution(
                "expected RelativeBox stock before top allowance update".to_string(),
            ));
        }
        session
            .execute(ProjectCommand::ConfigureSetupStock {
                setup_idx,
                stock: Some(stock),
                stock_transform: None,
            })
            .map_err(|e| StepError::Execution(format!("ConfigureSetupStock failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_configure_sim_4axis(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        chuck_diameter_mm: f64,
        clearance_offset_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let mut rotary = session.doc().setups[setup_idx].rotary.clone();
        rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        rotary.chuck_diameter = ParamLength::from_mm(chuck_diameter_mm);
        if rotary.chuck_length.value_mm <= 0.0 {
            rotary.chuck_length = ParamLength::from_mm(25.0);
        }
        rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset_mm);
        session
            .execute(ProjectCommand::ConfigureSetupRotary { setup_idx, rotary })
            .map_err(|e| StepError::Execution(format!("ConfigureSetupRotary failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_change_upstream_setup(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        change: SetupConfigChange,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let cmd = match change {
            SetupConfigChange::StockAllowance => {
                let mut stock = session.doc().setups[setup_idx].stock.clone();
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
            SetupConfigChange::WorkOrigin => {
                let mut wcs = session.doc().setups[setup_idx].wcs.clone();
                wcs.origin = WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_FRONT_LEFT,
                };
                wcs.additional_offset_wcs[0] =
                    ParamLength::from_mm(wcs.additional_offset_wcs[0].value_mm + 2.0);
                ProjectCommand::ConfigureSetupWcs {
                    setup_idx,
                    wcs_slot: None,
                    wcs: Some(Box::new(wcs)),
                    heights: None,
                    emit_probe_datum_macro: None,
                }
            }
            SetupConfigChange::RotaryConfiguration => {
                let mut rotary = session.doc().setups[setup_idx].rotary.clone();
                rotary.mode = RotaryDriveMode::Indexed3Plus1;
                rotary.clearance_radial_offset = ParamLength::from_mm(8.0);
                ProjectCommand::ConfigureSetupRotary { setup_idx, rotary }
            }
            SetupConfigChange::TargetBodies => ProjectCommand::SetSetupTargetBodies {
                setup_idx,
                target_bodies: vec![BodyId(0)],
            },
        };
        session
            .execute(cmd)
            .map_err(|e| StepError::Execution(format!("upstream setup change failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_assign_post_profile(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        post_profile: String,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        session
            .execute(ProjectCommand::SetSetupPostProfile {
                setup_idx,
                post_profile,
            })
            .map_err(|e| StepError::Execution(format!("SetSetupPostProfile failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::SetupUpdated)
    }

    fn p55_submit_setup_fault(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        fault: SetupConfigFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let before = SetupConfigSnapshot::from_setup(&session.doc().setups[setup_idx]);
        let s0_id = session.doc().setups[setup_idx].id.clone();
        let s1_id = session
            .doc()
            .setups
            .get(1)
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "setup_2".to_string());
        let cmd = match fault {
            SetupConfigFault::SelfCarryoverLink => ProjectCommand::SetSetupCarryover {
                setup_idx,
                carryover_from_setup_id: Some(s0_id),
            },
            SetupConfigFault::CyclicCarryoverLink => ProjectCommand::SetSetupCarryover {
                setup_idx,
                carryover_from_setup_id: Some(s1_id),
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
            SetupConfigFault::NonFiniteStockTransform => ProjectCommand::ConfigureSetupStock {
                setup_idx,
                stock: None,
                stock_transform: Some(StockTransform::with_euler_deg(
                    [0.0, 0.0, 0.0],
                    [f64::NAN, 0.0, 0.0],
                )),
            },
        };
        let (rejected, error_message) = match session.execute(cmd) {
            Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
            Err(err) => (true, err.to_string()),
        };
        let after = SetupConfigSnapshot::from_setup(&session.doc().setups[setup_idx]);
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::SetupFaultRejected(Box::new(
            P55SetupFaultObs {
                fault,
                rejected,
                error_message,
                before,
                after,
            },
        )))
    }

    fn p55_create_keepout(
        &mut self,
        project: &mut ProjectDocument,
        name: String,
        sketch_id: String,
        radial_clearance_mm: f64,
        axial_clearance_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let out = session
            .execute(ProjectCommand::AddSharedKeepOut {
                id: None,
                name: Some(name),
                selections: vec![GeometrySelectionItem::SketchLayerAll {
                    sketch_id,
                    sub_layer: None,
                    reverse: false,
                    side_flip: false,
                }],
                fixture_ids: Vec::new(),
                radial_clearance: Some(ParamLength::from_mm(radial_clearance_mm)),
                axial_clearance: Some(ParamLength::from_mm(axial_clearance_mm)),
                suppressed: false,
                insert_at: None,
                link_to_op: None,
            })
            .map_err(|e| StepError::Execution(format!("AddSharedKeepOut failed: {e}")))?;
        let CommandOutcome::SharedKeepOutAdded { region_id, .. } = out else {
            return Err(StepError::Execution(
                "unexpected AddSharedKeepOut outcome".to_string(),
            ));
        };
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::KeepOutCreated { region_id })
    }

    fn p55_apply_keepout_change(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        rough_op_idx: usize,
        region_id: String,
        change: KeepOutChange,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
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
            KeepOutChange::RemoveSharedRegion => ProjectCommand::RemoveSharedKeepOut { region_id },
        };
        session
            .execute(cmd)
            .map_err(|e| StepError::Execution(format!("shared keep-out change failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_apply_keepout_all_ops(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        region_id: String,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        session
            .execute(ProjectCommand::SetSetupKeepOutForAllOps {
                setup_idx,
                region_id: Some(region_id),
                linked: true,
                avoid_all_fixtures: None,
            })
            .map_err(|e| StepError::Execution(format!("SetSetupKeepOutForAllOps failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_promote_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        name: String,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let out = session
            .execute(ProjectCommand::PromoteLocalKeepOutToShared {
                setup_idx,
                op_idx,
                name: Some(name),
            })
            .map_err(|e| {
                StepError::Execution(format!("PromoteLocalKeepOutToShared failed: {e}"))
            })?;
        let CommandOutcome::LocalKeepOutPromotedToShared { region_id, .. } = out else {
            return Err(StepError::Execution(
                "unexpected PromoteLocalKeepOutToShared outcome".to_string(),
            ));
        };
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::KeepOutPromoted { region_id })
    }

    fn p55_detach_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        region_id: String,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        session
            .execute(ProjectCommand::DetachSharedKeepOutToLocal {
                setup_idx,
                op_idx,
                region_id,
            })
            .map_err(|e| StepError::Execution(format!("DetachSharedKeepOutToLocal failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::KeepOutDetached)
    }

    fn p55_remove_keepout(
        &mut self,
        project: &mut ProjectDocument,
        region_id: String,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        session
            .execute(ProjectCommand::RemoveSharedKeepOut { region_id })
            .map_err(|e| StepError::Execution(format!("RemoveSharedKeepOut failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::KeepOutUpdated)
    }

    fn p55_submit_keepout_fault(
        &mut self,
        project: &mut ProjectDocument,
        existing_region_id: String,
        fault: KeepOutFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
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
        Ok(CamConfigCommandOutcome::KeepOutFaultRejected(
            P55KeepOutFaultObs {
                fault,
                rejected,
                error_message,
                before,
                after,
            },
        ))
    }

    fn p55_update_op_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        stepdown_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let mut draft = session.doc().setups[setup_idx].operations[op_idx].clone();
        draft.passes.max_stepdown = ParamLength::from_mm(stepdown_mm);
        draft.passes.multiple_depths = true;
        session
            .execute(ProjectCommand::UpdateOperationConfig {
                setup_idx,
                op_idx,
                operation: Box::new(draft),
                undo_label: Some("Update Operation Stepdown".to_string()),
                embed_tools: Vec::new(),
            })
            .map_err(|e| StepError::Execution(format!("UpdateOperationConfig failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::OperationUpdated)
    }

    fn p55_update_op_stepover(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        stepover_mm: f64,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let mut draft = session.doc().setups[setup_idx].operations[op_idx].clone();
        let mut strat = draft
            .strategy
            .take()
            .unwrap_or_else(|| StrategyParams::default_for_kind(draft.kind));
        strat
            .set_stepover(ParamLength::from_mm(stepover_mm))
            .map_err(|e| StepError::Execution(format!("set_stepover failed: {e}")))?;
        draft.strategy = Some(strat);
        session
            .execute(ProjectCommand::UpdateOperationConfig {
                setup_idx,
                op_idx,
                operation: Box::new(draft),
                undo_label: Some("Update Operation Stepover".to_string()),
                embed_tools: Vec::new(),
            })
            .map_err(|e| StepError::Execution(format!("UpdateOperationConfig failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::OperationUpdated)
    }

    fn p55_assign_tool(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        tool: Tool,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let out = session
            .execute(ProjectCommand::AssignOperationTool {
                setup_idx,
                op_idx,
                tool,
                preset_id: None,
                clear_feed_overrides: false,
            })
            .map_err(|e| StepError::Execution(format!("AssignOperationTool failed: {e}")))?;
        let CommandOutcome::OperationToolAssigned {
            tool_id, preset_id, ..
        } = out
        else {
            return Err(StepError::Execution(
                "unexpected AssignOperationTool outcome".to_string(),
            ));
        };
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::ToolAssigned {
            tool_id,
            preset_id: Some(preset_id),
        })
    }

    fn p55_replace_selection(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        sketch_id: String,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let item = GeometrySelectionItem::SketchLayerAll {
            sketch_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        };
        session
            .execute(ProjectCommand::SetOperationSelections {
                setup_idx,
                op_idx,
                target: SelectionTarget::Machining,
                mode: SelectionEditMode::Replace,
                items: vec![item],
            })
            .map_err(|e| StepError::Execution(format!("SetOperationSelections failed: {e}")))?;
        let selections = session.doc().setups[setup_idx].operations[op_idx]
            .selections
            .clone();
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::SelectionReplaced { selections })
    }

    fn p55_place_manual_tab(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        s_norm: f64,
        world_point_mm: [f64; 3],
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let anchor = ManualTabAnchor {
            contour_index: 0,
            s_norm,
            world_point_mm: DVec3::from_array(world_point_mm),
        };
        session
            .execute(ProjectCommand::SetOperationHoldingTabs {
                setup_idx,
                op_idx,
                enabled: Some(true),
                placement: Some(TabPlacementMode::Manual),
                manual_anchors: Some(vec![anchor]),
                undo_label: Some("Place Manual Holding Tab".to_string()),
            })
            .map_err(|e| StepError::Execution(format!("SetOperationHoldingTabs failed: {e}")))?;
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::ManualTabPlaced)
    }

    fn p55_apply_advisor_fixes(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let machine = resolve_machine_definition(session.doc().effective_machine_id(), None)
            .unwrap_or_else(|_| builtin_generic_machine());
        let mut applied_count = 0usize;
        for _pass in 0..4 {
            let report = analyze_project_machinability(session.doc(), &machine, None);
            let mut applied_this_pass = 0usize;
            for setup_rep in &report.setups {
                let Some(si) = session
                    .doc()
                    .setups
                    .iter()
                    .position(|s| s.id == setup_rep.setup_id)
                else {
                    continue;
                };
                for op_rep in &setup_rep.operations {
                    if op_rep.suppressed {
                        continue;
                    }
                    let Some(oi) = session.doc().setups[si]
                        .operations
                        .iter()
                        .position(|o| o.id == op_rep.op_id)
                    else {
                        continue;
                    };
                    if let Some(fix) = op_rep.findings.iter().find_map(|f| {
                        if matches!(
                            f.severity,
                            MachinabilitySeverity::Critical | MachinabilitySeverity::Warning
                        ) {
                            f.suggested_fix.clone()
                        } else {
                            None
                        }
                    }) {
                        match session.execute(ProjectCommand::ApplyMachinabilityFix {
                            setup_idx: si,
                            op_idx: oi,
                            fix,
                        }) {
                            Ok(CommandOutcome::MachinabilityFixApplied {
                                applied: true, ..
                            }) => {
                                applied_this_pass += 1;
                                applied_count += 1;
                            }
                            Ok(_) | Err(CommandError::OperationSuppressed { .. }) => {}
                            Err(e) => {
                                return Err(StepError::Execution(format!(
                                    "ApplyMachinabilityFix failed: {e}"
                                )));
                            }
                        }
                    }
                }
            }
            if applied_this_pass == 0 {
                break;
            }
        }
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::AdvisorFixesApplied { applied_count })
    }

    fn p55_save_derived_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        max_spindle_rpm: Option<f64>,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        let mut session = self.open_p55_session(project);
        let out = session
            .execute(ProjectCommand::MaterializeOperationDerivedPreset {
                setup_idx,
                op_idx,
                tool_fallback: None,
                max_spindle_rpm,
            })
            .map_err(|e| {
                StepError::Execution(format!("MaterializeOperationDerivedPreset failed: {e}"))
            })?;
        let CommandOutcome::OperationDerivedPresetMaterialized { preset_id, .. } = out else {
            return Err(StepError::Execution(
                "unexpected MaterializeOperationDerivedPreset outcome".to_string(),
            ));
        };
        self.finish_p55_session(project, session);
        Ok(CamConfigCommandOutcome::DerivedPresetSaved { preset_id })
    }

    fn p55_submit_op_fault(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        fault: OpConfigFault,
    ) -> Result<CamConfigCommandOutcome, StepError> {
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
        Ok(CamConfigCommandOutcome::OpFaultRejected(Box::new(
            P55OpFaultObs {
                fault,
                rejected,
                error_message,
                before_op,
                after_op,
                before_op_count,
                after_op_count,
            },
        )))
    }
}
