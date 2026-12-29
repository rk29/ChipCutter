//! `GuiDriver` implementations routing D1 Setup Config, D3 Keep-Out, D2 Operation Config /
//! Advisor fixes, and interactive Undo through live `ChipCutterApp` UI-panel headless hooks.

use std::sync::Arc;

use chip_cad::{BodyId, CadDocument};
use chip_cam::{
    OperationKind, PinWcsZDatum, RotaryDriveMode, StockConfig, StockTransform, TabPlacementMode,
    WcsOriginMode,
};
use chip_math::ParamLength;
use chip_project::{ProjectDocument, SelectionEditMode, SelectionTarget, ToolpathCache};

use super::GuiDriver;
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

impl GuiDriver {
    fn ensure_p55_scene_installed(
        &mut self,
        project: &ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) {
        if self.dirty_live_gui_state {
            return;
        }
        if let Some(cad) = cad_doc {
            self.app.install_headless_scene(
                project.clone(),
                Arc::new(cad.clone()),
                cad_revision,
                cache.clone(),
                0,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, 0);
        }
        self.dirty_live_gui_state = true;
    }

    pub(super) fn p55_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        req: CamConfigCommandRequest,
    ) -> Result<CamConfigCommandOutcome, StepError> {
        if matches!(req, CamConfigCommandRequest::Undo) {
            if !self.app.undo_headless() {
                return Err(StepError::Assertion(
                    "GUI undo_headless() returned false".to_string(),
                ));
            }
            *project = self.app.project().clone();
            return Ok(CamConfigCommandOutcome::Undone {
                label: Some("GUI Undo".to_string()),
            });
        }
        self.ensure_p55_scene_installed(project, cad_doc, cad_revision, cache);
        match req {
            CamConfigCommandRequest::Undo => unreachable!(),
            CamConfigCommandRequest::ConfigureRelativeCylindricalStock {
                setup_idx,
                radial_allowance_mm,
                axial_allowance_mm,
            } => {
                let stock = build_relative_cylinder_stock(
                    self.app.project(),
                    setup_idx,
                    radial_allowance_mm,
                    axial_allowance_mm,
                );
                self.app
                    .set_setup_stock_headless(setup_idx, stock)
                    .map_err(|e| StepError::Execution(format!("GUI stock failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::UpdateRelativeBoxTopAllowance {
                setup_idx,
                top_allowance_mm,
            } => {
                let stock =
                    build_relative_box_top_stock(self.app.project(), setup_idx, top_allowance_mm)?;
                self.app
                    .set_setup_stock_headless(setup_idx, stock)
                    .map_err(|e| StepError::Execution(format!("GUI stock failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ConfigureSimultaneous4AxisRotary {
                setup_idx,
                chuck_diameter_mm,
                clearance_offset_mm,
            } => {
                let rotary = build_simultaneous_4axis_rotary(
                    self.app.project(),
                    setup_idx,
                    chuck_diameter_mm,
                    clearance_offset_mm,
                );
                self.app
                    .set_setup_rotary_headless(setup_idx, rotary)
                    .map_err(|e| StepError::Execution(format!("GUI rotary failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::ChangeUpstreamSetupConfig { setup_idx, change } => {
                match change {
                    SetupConfigChange::StockAllowance => {
                        let mut stock = self.app.project().setups[setup_idx].stock.clone();
                        if let StockConfig::RelativeBox {
                            ref mut top_offset_z,
                            ..
                        } = stock
                        {
                            *top_offset_z = ParamLength::from_mm(top_offset_z.value_mm + 1.5);
                        }
                        self.app.set_setup_stock_headless(setup_idx, stock)
                    }
                    SetupConfigChange::WorkOrigin => {
                        let wcs = build_shifted_top_front_left_wcs(self.app.project(), setup_idx);
                        self.app.set_setup_wcs_headless(setup_idx, wcs)
                    }
                    SetupConfigChange::RotaryConfiguration => {
                        let mut rotary = self.app.project().setups[setup_idx].rotary.clone();
                        rotary.mode = RotaryDriveMode::Indexed3Plus1;
                        rotary.clearance_radial_offset = ParamLength::from_mm(8.0);
                        self.app.set_setup_rotary_headless(setup_idx, rotary)
                    }
                    SetupConfigChange::TargetBodies => self
                        .app
                        .set_setup_target_bodies_ui_headless(&self.ctx, setup_idx, vec![BodyId(0)]),
                }
                .map_err(|e| StepError::Execution(format!("GUI upstream setup failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::AssignSetupPostProfile {
                setup_idx,
                post_profile,
            } => {
                self.app
                    .set_setup_post_profile_ui_headless(&self.ctx, setup_idx, post_profile)
                    .map_err(|e| StepError::Execution(format!("GUI post profile failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::SetupUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidSetupConfigFault { setup_idx, fault } => {
                let before = SetupConfigSnapshot::from_setup(&self.app.project().setups[setup_idx]);
                let s0 = self.app.project().setups[setup_idx].id.clone();
                let s1 = self
                    .app
                    .project()
                    .setups
                    .get(1)
                    .map_or_else(|| "setup_2".to_string(), |s| s.id.clone());
                let res = match fault {
                    SetupConfigFault::SelfCarryoverLink => self
                        .app
                        .set_setup_carryover_ui_headless(&self.ctx, setup_idx, Some(s0)),
                    SetupConfigFault::CyclicCarryoverLink => self
                        .app
                        .set_setup_carryover_ui_headless(&self.ctx, setup_idx, Some(s1)),
                    SetupConfigFault::MissingFixturePinOrigin => {
                        let mut wcs = self.app.project().setups[setup_idx].wcs.clone();
                        wcs.origin = WcsOriginMode::FixtureDatumPin {
                            fixture_id: "missing_plate".to_string(),
                            pin_id: "missing_pin".to_string(),
                            z_datum: PinWcsZDatum::StockTop,
                        };
                        self.app.set_setup_wcs_headless(setup_idx, wcs)
                    }
                    SetupConfigFault::BlankPostProfile => {
                        self.app.set_setup_post_profile_ui_headless(
                            &self.ctx,
                            setup_idx,
                            "   ".to_string(),
                        )
                    }
                    SetupConfigFault::NonFiniteStockTransform => {
                        self.app.set_setup_stock_transform_headless(
                            setup_idx,
                            StockTransform::with_euler_deg([0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]),
                        )
                    }
                };
                let (rejected, error_message) = match res {
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
                    Err(err) => (true, err),
                };
                let after = SetupConfigSnapshot::from_setup(&self.app.project().setups[setup_idx]);
                *project = self.app.project().clone();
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
                let region_id = self
                    .app
                    .add_shared_keepout_ui_headless(
                        &self.ctx,
                        None,
                        Some(name),
                        vec![sketch_layer_all_selection(sketch_id)],
                        Some(radial_clearance_mm),
                        Some(axial_clearance_mm),
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("GUI AddSharedKeepOut failed: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::KeepOutCreated { region_id })
            }
            CamConfigCommandRequest::ApplySharedKeepOutChange {
                setup_idx,
                rough_op_idx,
                region_id,
                change,
            } => {
                match change {
                    KeepOutChange::ClearanceUpdate => self.app.update_shared_keepout_ui_headless(
                        &self.ctx,
                        region_id,
                        Some(4.5),
                        None,
                    ),
                    KeepOutChange::SuppressionToggle => self.app.update_shared_keepout_ui_headless(
                        &self.ctx,
                        region_id,
                        None,
                        Some(true),
                    ),
                    KeepOutChange::UnlinkFromOperation => {
                        self.app.set_operation_keepout_link_ui_headless(
                            &self.ctx,
                            setup_idx,
                            rough_op_idx,
                            region_id,
                            false,
                        )
                    }
                    KeepOutChange::RemoveSharedRegion => self
                        .app
                        .remove_shared_keepout_ui_headless(&self.ctx, region_id),
                }
                .map_err(|e| StepError::Execution(format!("GUI keep-out change failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::ApplySharedKeepOutToAllSetupOps {
                setup_idx,
                region_id,
            } => {
                self.app
                    .set_setup_keepout_all_ops_ui_headless(&self.ctx, setup_idx, region_id, true)
                    .map_err(|e| {
                        StepError::Execution(format!("GUI SetSetupKeepOutForAllOps failed: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::PromoteLocalKeepOutToShared {
                setup_idx,
                op_idx,
                name,
            } => {
                let region_id = self
                    .app
                    .promote_local_keepout_ui_headless(&self.ctx, setup_idx, op_idx, Some(name))
                    .map_err(|e| {
                        StepError::Execution(format!("GUI PromoteLocalKeepOutToShared failed: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::KeepOutPromoted { region_id })
            }
            CamConfigCommandRequest::DetachSharedKeepOutToLocal {
                setup_idx,
                op_idx,
                region_id,
            } => {
                self.app
                    .detach_shared_keepout_ui_headless(&self.ctx, setup_idx, op_idx, region_id)
                    .map_err(|e| {
                        StepError::Execution(format!("GUI DetachSharedKeepOutToLocal failed: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::KeepOutDetached)
            }
            CamConfigCommandRequest::RemoveSharedKeepOut { region_id } => {
                self.app
                    .remove_shared_keepout_ui_headless(&self.ctx, region_id)
                    .map_err(|e| {
                        StepError::Execution(format!("GUI keep-out remove failed: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::KeepOutUpdated)
            }
            CamConfigCommandRequest::SubmitInvalidKeepOutFault {
                existing_region_id,
                fault,
            } => {
                let before = snapshot_keepout_list(self.app.project());
                let res = match fault {
                    KeepOutFault::DuplicateKeepOutId => self
                        .app
                        .add_shared_keepout_ui_headless(
                            &self.ctx,
                            Some(existing_region_id),
                            Some("Duplicate Keep-Out".to_string()),
                            Vec::new(),
                            Some(2.0),
                            None,
                        )
                        .map(|_| ()),
                    KeepOutFault::UnknownKeepOutId => self.app.update_shared_keepout_ui_headless(
                        &self.ctx,
                        "nonexistent_keepout_id".to_string(),
                        Some(2.0),
                        None,
                    ),
                    KeepOutFault::NegativeKeepOutClearance => {
                        self.app.update_shared_keepout_ui_headless(
                            &self.ctx,
                            existing_region_id,
                            Some(-2.5),
                            None,
                        )
                    }
                };
                let (rejected, error_message) = match res {
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
                    Err(err) => (true, err),
                };
                let after = snapshot_keepout_list(self.app.project());
                *project = self.app.project().clone();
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
                let draft =
                    draft_op_with_stepdown(self.app.project(), setup_idx, op_idx, stepdown_mm);
                self.app
                    .update_operation_config_ui_headless(
                        &self.ctx,
                        setup_idx,
                        op_idx,
                        draft,
                        Some("Update Operation Stepdown".to_string()),
                    )
                    .map_err(|e| StepError::Execution(format!("GUI op stepdown failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::OperationUpdated)
            }
            CamConfigCommandRequest::UpdateOpStepover {
                setup_idx,
                op_idx,
                stepover_mm,
            } => {
                let draft =
                    draft_op_with_stepover(self.app.project(), setup_idx, op_idx, stepover_mm)?;
                self.app
                    .update_operation_config_ui_headless(
                        &self.ctx,
                        setup_idx,
                        op_idx,
                        draft,
                        Some("Update Operation Stepover".to_string()),
                    )
                    .map_err(|e| StepError::Execution(format!("GUI op stepover failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::OperationUpdated)
            }
            CamConfigCommandRequest::AssignCompatibleToolFromGlobalLibrary {
                setup_idx,
                op_idx,
                tool,
            } => {
                let (tool_id, preset_id) = self
                    .app
                    .assign_operation_tool_ui_headless(&self.ctx, setup_idx, op_idx, tool)
                    .map_err(|e| StepError::Execution(format!("GUI assign tool failed: {e}")))?;
                *project = self.app.project().clone();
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
                self.app
                    .set_operation_selections_ui_headless(
                        &self.ctx,
                        setup_idx,
                        op_idx,
                        SelectionTarget::Machining,
                        SelectionEditMode::Replace,
                        vec![sketch_layer_all_selection(sketch_id)],
                    )
                    .map_err(|e| StepError::Execution(format!("GUI selection failed: {e}")))?;
                let selections = self.app.project().setups[setup_idx].operations[op_idx]
                    .selections
                    .clone();
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::SelectionReplaced { selections })
            }
            CamConfigCommandRequest::PlaceManualHoldingTab {
                setup_idx,
                op_idx,
                s_norm,
                world_point_mm,
            } => {
                self.app
                    .set_operation_holding_tabs_ui_headless(
                        &self.ctx,
                        setup_idx,
                        op_idx,
                        Some(true),
                        Some(TabPlacementMode::Manual),
                        Some(vec![manual_tab_anchor(s_norm, world_point_mm)]),
                    )
                    .map_err(|e| StepError::Execution(format!("GUI holding tabs failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::ManualTabPlaced)
            }
            CamConfigCommandRequest::ApplySafeMachinabilityFixes => {
                let applied_count = apply_advisor_fixes_with(
                    &mut self.app,
                    |app| app.project(),
                    |app| app.analyze_machinability_headless(None),
                    |app, si, oi, fix| {
                        Ok(app.apply_machinability_fix_headless(si, oi, &fix).is_ok())
                    },
                )?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::AdvisorFixesApplied { applied_count })
            }
            CamConfigCommandRequest::SaveDerivedPresetForOp {
                setup_idx, op_idx, ..
            } => {
                let preset_id = self
                    .app
                    .materialize_derived_preset_for_op_headless(setup_idx, op_idx)
                    .ok_or_else(|| {
                        StepError::Execution(
                            "GUI materialize_derived_preset_for_op_headless returned None"
                                .to_string(),
                        )
                    })?;
                *project = self.app.project().clone();
                Ok(CamConfigCommandOutcome::DerivedPresetSaved { preset_id })
            }
            CamConfigCommandRequest::SubmitInvalidOpConfigFault {
                setup_idx,
                op_idx,
                fault,
            } => {
                let before_op = OperationConfigSnapshot::from_operation(
                    &self.app.project().setups[setup_idx].operations[op_idx],
                );
                let before_op_count = self.app.project().setups[setup_idx].operations.len();
                let existing_id = self.app.project().setups[setup_idx].operations[op_idx]
                    .id
                    .clone();
                let res = match fault {
                    OpConfigFault::IncompatibleCutterKind => self
                        .app
                        .assign_operation_tool_ui_headless(
                            &self.ctx,
                            setup_idx,
                            op_idx,
                            first_builtin_drill()?,
                        )
                        .map(|_| ()),
                    OpConfigFault::DuplicateOperationId => self
                        .app
                        .add_operation_ui_headless(
                            &self.ctx,
                            setup_idx,
                            OperationKind::Pocket2D,
                            false,
                            Some("Duplicate Op".to_string()),
                            Some(existing_id),
                            None,
                        )
                        .map(|_| ()),
                    OpConfigFault::OutOfRangeOperationIndex => {
                        let draft = self.app.project().setups[setup_idx].operations[op_idx].clone();
                        self.app.update_operation_config_ui_headless(
                            &self.ctx, setup_idx, 99, draft, None,
                        )
                    }
                    OpConfigFault::NonFiniteFeedrateOverride => {
                        let mut draft =
                            self.app.project().setups[setup_idx].operations[op_idx].clone();
                        draft.feed_overrides.cutting_feed_mm_min = Some(f64::NAN);
                        self.app.update_operation_config_ui_headless(
                            &self.ctx, setup_idx, op_idx, draft, None,
                        )
                    }
                    OpConfigFault::BlankOperationName => {
                        let mut draft =
                            self.app.project().setups[setup_idx].operations[op_idx].clone();
                        draft.name = "   ".to_string();
                        self.app.update_operation_config_ui_headless(
                            &self.ctx, setup_idx, op_idx, draft, None,
                        )
                    }
                };
                let (rejected, error_message) = match res {
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
                    Err(err) => (true, err),
                };
                let after_op = OperationConfigSnapshot::from_operation(
                    &self.app.project().setups[setup_idx].operations[op_idx],
                );
                let after_op_count = self.app.project().setups[setup_idx].operations.len();
                *project = self.app.project().clone();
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
