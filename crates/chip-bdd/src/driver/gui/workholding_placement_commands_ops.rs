//! Phase 56 (`p56-m5`) `GuiDriver` implementations routing D4 Workholding / Plate Hardware /
//! Wizards, D5 Part Placements / Model Pose / Arrange / Align / Patterns / Sheet Nesting, and
//! interactive Undo through live `ChipCutterApp` command execution
//! (`execute_project_command_headless`, `execute_project_command_with_context_headless`, and
//! `undo_headless`).

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, GrainDirectionRule, GridCoord, PartSelector,
    RotaryFixturePreset, SheetNestQuantity, SheetNestSpec,
};
use chip_math::ParamLength;
use chip_project::{
    ArrangePartsOptions, CommandOutcome, ModelPosePatch, PartAlignMode, PartPosePatch,
    ProjectCommand, ProjectDocument, SetupArrangeMode, ToolpathCache, ZGroundMode,
};

use super::GuiDriver;
use crate::{
    driver::{
        in_process::workholding_placement_commands_ops::{
            build_p56_fixture_fault_cmd, build_p56_mirror_xy_specs, build_p56_placement_fault_cmd,
            build_p56_plate_fault_cmd, build_p56_wizard_cmd, collect_plate_wizard_op_ids,
        },
        load_part_cads_from_files,
        workholding_placement_commands_types::{
            P56FixtureFaultObs, P56PlacementFaultObs, P56PlateFaultObs, PlateHardwareSnapshot,
            WorkholdingPlacementCommandOutcome, WorkholdingPlacementCommandRequest,
            snapshot_setup_fixtures, snapshot_setup_placements,
        },
    },
    registry::StepError,
};

impl GuiDriver {
    fn ensure_p56_scene_installed(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) {
        if self.dirty_live_gui_state {
            return;
        }
        let part_cads = if !model_files.is_empty() {
            load_part_cads_from_files(project, model_files).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        if part_cads.len() > 1 {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                cad_revision,
                cache.clone(),
                0,
            );
        } else if let Some(cad) = cad_doc {
            self.app.install_headless_scene(
                project.clone(),
                Arc::new(cad.clone()),
                cad_revision,
                cache.clone(),
                0,
            );
        } else if !part_cads.is_empty() {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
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

    pub(super) fn p56_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        req: WorkholdingPlacementCommandRequest,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        if matches!(req, WorkholdingPlacementCommandRequest::Undo) {
            return self.p56_gui_undo(project);
        }
        self.ensure_p56_scene_installed(project, model_files, cad_doc, cad_revision, cache);
        match req {
            WorkholdingPlacementCommandRequest::Undo => unreachable!(),
            WorkholdingPlacementCommandRequest::AddRotaryChuckFixture {
                setup_idx,
                chuck_diameter_mm,
                chuck_length_mm,
            } => {
                let mut body = FixtureBody::default_rotary_module(
                    String::new(),
                    "Custom Rotary Chuck".to_string(),
                    RotaryFixturePreset::Custom,
                );
                if let FixtureKind::RotaryModule(ref mut spec) = body.kind {
                    if let Some(s) = self.app.project().setups.get(setup_idx)
                        && s.rotary.is_enabled()
                    {
                        spec.axis = s.rotary.axis;
                        spec.chuck_end_positive = s.rotary.chuck_end_positive;
                    }
                    spec.chuck_diameter = ParamLength::from_mm(chuck_diameter_mm);
                    spec.chuck_length = ParamLength::from_mm(chuck_length_mm);
                }
                self.app
                    .execute_project_command_headless(ProjectCommand::AddFixture {
                        setup_idx,
                        fixture: Box::new(body),
                        register_fixture_model: None,
                        undo_label: None,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI AddFixture rotary: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AddCustomModelFixture {
                setup_idx,
                model_id,
                ..
            } => {
                let body = FixtureBody::default_imported_model(
                    String::new(),
                    format!("Custom Fixture ({model_id})"),
                    model_id,
                );
                self.app
                    .execute_project_command_headless(ProjectCommand::AddFixture {
                        setup_idx,
                        fixture: Box::new(body),
                        register_fixture_model: None,
                        undo_label: None,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI AddFixture model: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => {
                self.app
                    .execute_project_command_headless(ProjectCommand::RemoveFixture {
                        setup_idx,
                        fixture_idx,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI RemoveFixture: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::DuplicateFixture {
                setup_idx,
                fixture_idx,
            } => {
                let out = self
                    .app
                    .execute_project_command_headless(ProjectCommand::DuplicateFixture {
                        setup_idx,
                        fixture_idx,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI DuplicateFixture: {e}")))?;
                *project = self.app.project().clone();
                match out {
                    CommandOutcome::FixtureDuplicated {
                        new_idx,
                        new_fixture_id,
                        ..
                    } => Ok(WorkholdingPlacementCommandOutcome::FixtureDuplicated {
                        new_idx,
                        new_fixture_id,
                    }),
                    other => Err(StepError::Execution(format!(
                        "unexpected GUI DuplicateFixture outcome: {other:?}"
                    ))),
                }
            }
            WorkholdingPlacementCommandRequest::ReorderFixture {
                setup_idx,
                from_idx,
                to_slot,
            } => {
                self.app
                    .execute_project_command_headless(ProjectCommand::ReorderFixture {
                        setup_idx,
                        from_idx,
                        to_slot,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI ReorderFixture: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
                let before = snapshot_setup_fixtures(self.app.project(), setup_idx);
                let cmd = build_p56_fixture_fault_cmd(self.app.project(), setup_idx, fault);
                let res = self.app.execute_project_command_headless(cmd);
                *project = self.app.project().clone();
                let after = snapshot_setup_fixtures(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::FixtureFault(
                    P56FixtureFaultObs {
                        fault,
                        rejected: res.is_err(),
                        error_message: res.err().map(|e| e.to_string()).unwrap_or_default(),
                        before,
                        after,
                    },
                ))
            }
            WorkholdingPlacementCommandRequest::AddPlateClamp {
                setup_idx,
                fixture_idx,
                bolt_diameter_mm,
                strap_height_mm,
            } => {
                let mut clamp = FixturePlateClamp::default_at(
                    String::new(),
                    "Hold-Down Clamp",
                    GridCoord::new(0, 0),
                    0.0,
                    bolt_diameter_mm,
                );
                clamp.bolt_diameter = ParamLength::from_mm(bolt_diameter_mm);
                clamp.strap_height = ParamLength::from_mm(strap_height_mm);
                self.app
                    .execute_project_command_headless(ProjectCommand::AddPlateClamp {
                        setup_idx,
                        fixture_idx,
                        clamp,
                        snap_to_nearest_valid: true,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI AddPlateClamp: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::MovePlateLocatingPin {
                setup_idx,
                fixture_idx,
                pin_idx,
                col,
                row,
            } => {
                let mut pin = match &self.app.project().setups[setup_idx].fixtures[fixture_idx].kind
                {
                    FixtureKind::FixturePlate { pins, .. } => pins
                        .get(pin_idx)
                        .cloned()
                        .ok_or_else(|| StepError::MissingState(format!("plate pin #{pin_idx}")))?,
                    _ => return Err(StepError::MissingState("fixture plate".to_string())),
                };
                pin.grid = GridCoord::new(col, row);
                self.app
                    .execute_project_command_headless(ProjectCommand::UpdatePlateDowelPin {
                        setup_idx,
                        fixture_idx,
                        pin_idx,
                        pin,
                        snap_to_nearest_valid: false,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI UpdatePlateDowelPin: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemovePlateHardware {
                setup_idx,
                fixture_idx,
                hardware_id,
            } => {
                self.app
                    .execute_project_command_headless(ProjectCommand::RemovePlateHardware {
                        setup_idx,
                        fixture_idx,
                        hardware_id,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI RemovePlateHardware: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
                setup_idx,
                wizard_kind,
            } => {
                let cmd = build_p56_wizard_cmd(setup_idx, wizard_kind);
                let out = self
                    .app
                    .execute_project_command_with_context_headless(cmd)
                    .map_err(|e| StepError::Execution(format!("GUI Workholding wizard: {e}")))?;
                *project = self.app.project().clone();
                let created_op_ids = match out {
                    CommandOutcome::FlipJigWizardApplied { created_op_ids, .. }
                    | CommandOutcome::SoftJawWizardApplied { created_op_ids, .. } => created_op_ids,
                    CommandOutcome::FixturePlateWizardApplied { report, .. } => {
                        collect_plate_wizard_op_ids(project, &report)
                    }
                    _ => Vec::new(),
                };
                Ok(WorkholdingPlacementCommandOutcome::WizardApplied { created_op_ids })
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlateHardwareFault {
                setup_idx,
                fixture_idx,
                fault,
            } => {
                let before =
                    PlateHardwareSnapshot::from_project(self.app.project(), setup_idx, fixture_idx);
                let cmd =
                    build_p56_plate_fault_cmd(self.app.project(), setup_idx, fixture_idx, fault);
                let res = self.app.execute_project_command_headless(cmd);
                *project = self.app.project().clone();
                let after = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlateFault(
                    P56PlateFaultObs {
                        fault,
                        rejected: res.is_err(),
                        error_message: res.err().map(|e| e.to_string()).unwrap_or_default(),
                        before,
                        after,
                    },
                ))
            }
            WorkholdingPlacementCommandRequest::SetMirroredPartPlacement {
                setup_idx,
                model_id,
                shift_x_mm,
                shift_y_mm,
            } => {
                let patch = PartPosePatch {
                    translate_x_mm: Some(shift_x_mm),
                    translate_y_mm: Some(shift_y_mm),
                    translate_z_mm: Some(0.0),
                    ..PartPosePatch::default()
                };
                let out = self
                    .app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::SetSetupPartPlacement {
                            setup_idx,
                            model_id: model_id.clone(),
                            body_index: None,
                            instance_id: None,
                            transform: None,
                            patch: Some(patch),
                            mirror_x: Some(true),
                            mirror_y: None,
                            included: Some(true),
                            z_ground: None,
                            undo_label: None,
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI SetSetupPartPlacement: {e}")))?;
                *project = self.app.project().clone();
                let part_cads = self.app.part_cad_docs_headless();
                let (min_mm, max_mm) = match out {
                    CommandOutcome::SetupPartPlacementUpdated { placement, .. } => part_cads
                        .get(&model_id)
                        .or(cad_doc)
                        .map(|doc| {
                            let bb = placement.posed_aabb_for_doc(doc, &[]);
                            (
                                [bb.min.x, bb.min.y, bb.min.z],
                                [bb.max.x, bb.max.y, bb.max.z],
                            )
                        })
                        .map_or((None, None), |(mn, mx)| (Some(mn), Some(mx))),
                    _ => (None, None),
                };
                Ok(WorkholdingPlacementCommandOutcome::MirroredPartPlaced {
                    posed_aabb_min_mm: min_mm,
                    posed_aabb_max_mm: max_mm,
                })
            }
            WorkholdingPlacementCommandRequest::SetSetupModelPoseTranslation {
                setup_idx,
                pose_x_mm,
                pose_y_mm,
            } => {
                let patch = ModelPosePatch {
                    translate_x_mm: Some(pose_x_mm),
                    translate_y_mm: Some(pose_y_mm),
                    translate_z_mm: Some(0.0),
                    ..ModelPosePatch::default()
                };
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::SetSetupModelPose {
                            setup_idx,
                            transform: None,
                            patch: Some(patch),
                            undo_label: None,
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI SetSetupModelPose: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
                setup_idx,
                gap_mm,
                max_row_width_mm,
            } => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::ArrangeSetupParts {
                            setup_idx,
                            options: ArrangePartsOptions {
                                mode: SetupArrangeMode::GridXY { max_row_width_mm },
                                gap_mm,
                                ground_z: ZGroundMode::Zero,
                                part_selectors: Vec::new(),
                            },
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI ArrangeSetupParts: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::AlignSetupParts {
                            setup_idx,
                            mode: PartAlignMode::CenterY,
                            part_keys: Vec::new(),
                            reference_part: None,
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI AlignSetupParts: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
                setup_idx,
                model_id,
                mirror_gap_mm,
            } => {
                let offset_mm = -0.5 * mirror_gap_mm;
                let specs = build_p56_mirror_xy_specs(
                    &self.app.project().setups[setup_idx],
                    &model_id,
                    offset_mm,
                );
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::ApplyPartPattern {
                            setup_idx,
                            specs,
                            undo_label: Some("Apply 4-Quadrant Mirror XY Pattern".to_string()),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI ApplyPartPattern: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                self.app
                    .execute_project_command_headless(ProjectCommand::RemovePartPattern {
                        setup_idx,
                        pattern_id: None,
                        clear_sheet_nest: true,
                    })
                    .map_err(|e| StepError::Execution(format!("GUI RemovePartPattern: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::NestSheetCopies {
                setup_idx,
                model_id,
                copy_count,
                gap_mm,
                sheet_width_mm,
                sheet_height_mm,
            } => {
                let spec = SheetNestSpec {
                    sheet_width_mm,
                    sheet_height_mm,
                    border_margin_mm: 5.0,
                    part_spacing_mm: gap_mm,
                    tool_diameter_mm: None,
                    grain_rule: GrainDirectionRule::Locked0,
                    allow_mirror: false,
                    sync_stock: true,
                    quantities: vec![SheetNestQuantity {
                        part: PartSelector::whole_model(model_id),
                        quantity: copy_count,
                    }],
                };
                self.app
                    .execute_project_command_with_context_headless(ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec),
                    })
                    .map_err(|e| StepError::Execution(format!("GUI NestSetupSheet: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlacementFault {
                setup_idx,
                model_id,
                fault,
            } => {
                let before = snapshot_setup_placements(self.app.project(), setup_idx);
                let cmd = build_p56_placement_fault_cmd(setup_idx, &model_id, fault);
                let res = self.app.execute_project_command_with_context_headless(cmd);
                *project = self.app.project().clone();
                let after = snapshot_setup_placements(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlacementFault(
                    P56PlacementFaultObs {
                        fault,
                        rejected: res.is_err(),
                        error_message: res.err().map(|e| e.to_string()).unwrap_or_default(),
                        before,
                        after,
                    },
                ))
            }
        }
    }

    fn p56_gui_undo(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let undone = self.app.undo_headless();
        if !undone {
            return Err(StepError::Assertion(
                "GUI undo_headless() returned false".to_string(),
            ));
        }
        *project = self.app.project().clone();
        Ok(WorkholdingPlacementCommandOutcome::Undone {
            label: Some("GUI Undo".to_string()),
        })
    }
}
