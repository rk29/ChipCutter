//! Phase 56 (`p56-m5`) `GuiDriver` implementations routing D4 Workholding / Plate Hardware /
//! Wizards, D5 Part Placements / Model Pose / Arrange / Align / Patterns / Sheet Nesting, and
//! interactive Undo through live `ChipCutterApp` UI-panel & wizard modal headless hooks.

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, GrainDirectionRule, GridCoord,
    PartSelector, RotaryFixturePreset, SetupModelTransform, SheetNestQuantity, SheetNestSpec,
};
use chip_math::ParamLength;
use chip_project::{
    ArrangePartsOptions, FixturePlateWorkflowConfig, FlipJigConfig, ModelPosePatch, PartAlignMode,
    PartPosePatch, ProjectDocument, SetupArrangeMode, SoftJawConfig, SoftJawOutputMode,
    ToolpathCache, ZGroundMode,
};

use super::GuiDriver;
use crate::{
    driver::{
        in_process::workholding_placement_commands_ops::{
            build_p56_mirror_xy_specs, collect_plate_wizard_op_ids,
        },
        load_part_cads_from_files,
        workholding_placement_commands_types::{
            P56FixtureFaultObs, P56PlacementFaultObs, P56PlateFaultObs, PlateHardwareSnapshot,
            WorkholdingPlacementCommandOutcome, WorkholdingPlacementCommandRequest,
            snapshot_setup_fixtures, snapshot_setup_placements,
        },
    },
    registry::StepError,
    steps::params::{
        PlacementFault, PlateHardwareFault, WorkholdingFixtureFault, WorkholdingWizardKind,
    },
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
                    .add_fixture_headless(setup_idx, body)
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
                    .add_fixture_headless(setup_idx, body)
                    .map_err(|e| StepError::Execution(format!("GUI AddFixture model: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => {
                self.app
                    .remove_fixture_ui_headless(&self.ctx, setup_idx, fixture_idx)
                    .map_err(|e| StepError::Execution(format!("GUI RemoveFixture: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::DuplicateFixture {
                setup_idx,
                fixture_idx,
            } => {
                let (new_idx, new_fixture_id) = self
                    .app
                    .duplicate_fixture_ui_headless(&self.ctx, setup_idx, fixture_idx)
                    .map_err(|e| StepError::Execution(format!("GUI DuplicateFixture: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::FixtureDuplicated {
                    new_idx,
                    new_fixture_id,
                })
            }
            WorkholdingPlacementCommandRequest::ReorderFixture {
                setup_idx,
                from_idx,
                to_slot,
            } => {
                self.app
                    .reorder_fixture_ui_headless(&self.ctx, setup_idx, from_idx, to_slot)
                    .map_err(|e| StepError::Execution(format!("GUI ReorderFixture: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
                let before = snapshot_setup_fixtures(self.app.project(), setup_idx);
                let res = match fault {
                    WorkholdingFixtureFault::OutOfRangeFixtureIndex => {
                        let oob = self
                            .app
                            .project()
                            .setups
                            .get(setup_idx)
                            .map_or(99, |s| s.fixtures.len() + 5);
                        self.app
                            .remove_fixture_ui_headless(&self.ctx, setup_idx, oob)
                    }
                    WorkholdingFixtureFault::DuplicateFixtureId => {
                        let existing_id = self
                            .app
                            .project()
                            .setups
                            .get(setup_idx)
                            .and_then(|s| s.fixtures.first())
                            .map_or_else(|| "fix_1".to_string(), |f| f.id.clone());
                        self.app.add_fixture_headless(
                            setup_idx,
                            FixtureBody::default_vise(existing_id, "Duplicate ID Vise"),
                        )
                    }
                    WorkholdingFixtureFault::OutOfRangeReorderSlot => {
                        let oob = self
                            .app
                            .project()
                            .setups
                            .get(setup_idx)
                            .map_or(99, |s| s.fixtures.len() + 5);
                        self.app
                            .reorder_fixture_ui_headless(&self.ctx, setup_idx, 0, oob)
                    }
                    WorkholdingFixtureFault::BlankFixtureName => self.app.add_fixture_headless(
                        setup_idx,
                        FixtureBody::default_vise(String::new(), "   ".to_string()),
                    ),
                };
                *project = self.app.project().clone();
                let after = snapshot_setup_fixtures(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::FixtureFault(
                    P56FixtureFaultObs {
                        fault,
                        rejected: res.is_err(),
                        error_message: res.err().unwrap_or_default(),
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
                    .add_plate_clamp_headless(setup_idx, fixture_idx, clamp, true)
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
                    .update_plate_pin_ui_headless(
                        &self.ctx,
                        setup_idx,
                        fixture_idx,
                        pin_idx,
                        pin,
                        false,
                    )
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
                    .remove_plate_hardware_ui_headless(
                        &self.ctx,
                        setup_idx,
                        fixture_idx,
                        hardware_id,
                    )
                    .map_err(|e| StepError::Execution(format!("GUI RemovePlateHardware: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
                setup_idx,
                wizard_kind,
            } => {
                let before_ops: std::collections::BTreeSet<String> = self
                    .app
                    .project()
                    .setups
                    .iter()
                    .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
                    .collect();
                self.app.set_active_setup_idx(setup_idx);
                let created_op_ids = match wizard_kind {
                    WorkholdingWizardKind::FlipJig => {
                        self.app
                            .run_flip_jig_wizard_headless(FlipJigConfig::default())
                            .map_err(|e| {
                                StepError::Execution(format!("GUI FlipJig wizard: {e}"))
                            })?;
                        self.app
                            .project()
                            .setups
                            .iter()
                            .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
                            .filter(|id| !before_ops.contains(id))
                            .collect()
                    }
                    WorkholdingWizardKind::SoftJaw => {
                        self.app
                            .run_soft_jaw_wizard_headless(SoftJawConfig {
                                output_mode: SoftJawOutputMode::MachiningSetup,
                                ..SoftJawConfig::default()
                            })
                            .map_err(|e| {
                                StepError::Execution(format!("GUI SoftJaw wizard: {e}"))
                            })?;
                        self.app
                            .project()
                            .setups
                            .iter()
                            .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
                            .filter(|id| !before_ops.contains(id))
                            .collect()
                    }
                    WorkholdingWizardKind::FixturePlate => {
                        let report =
                            self.app
                                .run_fixture_plate_wizard_headless(
                                    FixturePlateWorkflowConfig::default(),
                                )
                                .map_err(|e| {
                                    StepError::Execution(format!("GUI FixturePlate wizard: {e}"))
                                })?;
                        collect_plate_wizard_op_ids(self.app.project(), &report)
                    }
                };
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::WizardApplied { created_op_ids })
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlateHardwareFault {
                setup_idx,
                fixture_idx,
                fault,
            } => {
                let before =
                    PlateHardwareSnapshot::from_project(self.app.project(), setup_idx, fixture_idx);
                let res = match fault {
                    PlateHardwareFault::OutOfBoundsPlateSlot => self
                        .app
                        .add_plate_pin_headless(
                            setup_idx,
                            fixture_idx,
                            FixturePlatePin::new(
                                "pin_oob",
                                "Out of Bounds Pin",
                                GridCoord::new(99, 99),
                                6.0,
                                8.0,
                                false,
                            ),
                            false,
                        )
                        .map(|_| ()),
                    PlateHardwareFault::WrongPlateHoleKind => self
                        .app
                        .add_plate_pin_headless(
                            setup_idx,
                            fixture_idx,
                            FixturePlatePin::new(
                                "pin_wrong_kind",
                                "Wrong Hole Kind Pin",
                                GridCoord::new(2, 0),
                                6.0,
                                8.0,
                                false,
                            ),
                            false,
                        )
                        .map(|_| ()),
                    PlateHardwareFault::DuplicateHardwareId => {
                        let existing_id = self
                            .app
                            .project()
                            .setups
                            .get(setup_idx)
                            .and_then(|s| s.fixtures.get(fixture_idx))
                            .and_then(|f| match &f.kind {
                                FixtureKind::FixturePlate { pins, .. } => {
                                    pins.first().map(|p| p.id.clone())
                                }
                                _ => None,
                            })
                            .unwrap_or_else(|| "pin_1".to_string());
                        self.app
                            .add_plate_pin_headless(
                                setup_idx,
                                fixture_idx,
                                FixturePlatePin::new(
                                    existing_id,
                                    "Duplicate ID Pin",
                                    GridCoord::new(1, 0),
                                    6.0,
                                    8.0,
                                    false,
                                ),
                                false,
                            )
                            .map(|_| ())
                    }
                    PlateHardwareFault::UnknownHardwareId => {
                        self.app.remove_plate_hardware_ui_headless(
                            &self.ctx,
                            setup_idx,
                            fixture_idx,
                            "nonexistent_plate_hw_999".to_string(),
                        )
                    }
                };
                *project = self.app.project().clone();
                let after = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlateFault(
                    P56PlateFaultObs {
                        fault,
                        rejected: res.is_err(),
                        error_message: res.err().unwrap_or_default(),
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
                let placement = self
                    .app
                    .set_setup_part_placement_ui_headless(
                        &self.ctx,
                        setup_idx,
                        model_id.clone(),
                        None,
                        None,
                        None,
                        Some(patch),
                        Some(true),
                        None,
                        Some(true),
                        None,
                    )
                    .map_err(|e| StepError::Execution(format!("GUI SetSetupPartPlacement: {e}")))?;
                *project = self.app.project().clone();
                let part_cads = self.app.part_cad_docs_headless();
                let (min_mm, max_mm) = part_cads
                    .get(&model_id)
                    .or(cad_doc)
                    .map(|doc| {
                        let bb = placement.posed_aabb_for_doc(doc, &[]);
                        (
                            [bb.min.x, bb.min.y, bb.min.z],
                            [bb.max.x, bb.max.y, bb.max.z],
                        )
                    })
                    .map_or((None, None), |(mn, mx)| (Some(mn), Some(mx)));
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
                    .set_setup_model_pose_patch_ui_headless(&self.ctx, setup_idx, patch)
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
                    .arrange_setup_parts_headless(
                        setup_idx,
                        &ArrangePartsOptions {
                            mode: SetupArrangeMode::GridXY { max_row_width_mm },
                            gap_mm,
                            ground_z: ZGroundMode::Zero,
                            part_selectors: Vec::new(),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI ArrangeSetupParts: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                self.app
                    .align_setup_parts_headless(setup_idx, PartAlignMode::CenterY, &[], None)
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
                    .apply_part_patterns_ui_headless(
                        &self.ctx,
                        setup_idx,
                        specs,
                        Some("Apply 4-Quadrant Mirror XY Pattern".to_string()),
                    )
                    .map_err(|e| StepError::Execution(format!("GUI ApplyPartPattern: {e}")))?;
                *project = self.app.project().clone();
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                self.app
                    .remove_part_pattern_headless(setup_idx, None)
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
                    .nest_setup_sheet_headless(setup_idx, &spec)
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
                let res = match fault {
                    PlacementFault::NonFinitePartPose => self
                        .app
                        .set_setup_part_placement_ui_headless(
                            &self.ctx,
                            setup_idx,
                            model_id,
                            None,
                            None,
                            Some(SetupModelTransform::with_euler_deg(
                                [0.0, 0.0, 0.0],
                                [f64::NAN, 0.0, 0.0],
                            )),
                            None,
                            None,
                            None,
                            None,
                            None,
                        )
                        .map(|_| ()),
                    PlacementFault::NegativeArrangeSpacing => self
                        .app
                        .arrange_setup_parts_headless(
                            setup_idx,
                            &ArrangePartsOptions {
                                mode: SetupArrangeMode::GridXY {
                                    max_row_width_mm: 200.0,
                                },
                                gap_mm: -5.0,
                                ground_z: ZGroundMode::Zero,
                                part_selectors: Vec::new(),
                            },
                        )
                        .map(|_| ()),
                    PlacementFault::UnknownPatternId => self
                        .app
                        .remove_part_pattern_headless(setup_idx, Some("nonexistent_pattern_999"))
                        .map(|_| ()),
                    PlacementFault::OversizedSheetNestPart => self
                        .app
                        .nest_setup_sheet_headless(
                            setup_idx,
                            &SheetNestSpec {
                                sheet_width_mm: 10.0,
                                sheet_height_mm: 10.0,
                                border_margin_mm: 2.0,
                                part_spacing_mm: 2.0,
                                tool_diameter_mm: None,
                                grain_rule: GrainDirectionRule::Locked0,
                                allow_mirror: false,
                                sync_stock: false,
                                quantities: vec![SheetNestQuantity {
                                    part: PartSelector::whole_model(model_id),
                                    quantity: 1,
                                }],
                            },
                        )
                        .map(|_| ()),
                };
                *project = self.app.project().clone();
                let after = snapshot_setup_placements(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlacementFault(
                    P56PlacementFaultObs {
                        fault,
                        rejected: res.is_err(),
                        error_message: res.err().unwrap_or_default(),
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
