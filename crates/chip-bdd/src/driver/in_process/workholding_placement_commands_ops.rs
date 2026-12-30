//! Phase 56 (`p56-m5`) `InProcessDriver` implementations executing D4 Workholding / Plate
//! Hardware / Wizard commands and D5 Part Placement / Model Pose / Arrange / Align / Pattern /
//! Sheet Nesting commands exclusively through [`ProjectSession::execute_with_context`] and
//! [`ProjectSession::undo`].

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, GrainDirectionRule, GridCoord,
    PartSelector, RotaryFixturePreset, SetupModelTransform, SheetNestQuantity, SheetNestSpec,
};
use chip_math::ParamLength;
use chip_project::{
    ArrangePartsOptions, CommandOutcome, FixturePlateWorkflowConfig, FlipJigConfig, ModelPosePatch,
    PartAlignMode, PartPosePatch, ProjectCommand, ProjectDocument, QueryContext, SetupArrangeMode,
    SoftJawConfig, SoftJawOutputMode, ZGroundMode,
};

use super::{InProcessDriver, SessionSlot};
use crate::{
    driver::{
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

pub(crate) use crate::workflows::workholding_placement::{
    build_mirror_xy_pattern_specs as build_p56_mirror_xy_specs, collect_plate_wizard_op_ids,
};

pub(crate) fn build_p56_fixture_fault_cmd(
    doc: &ProjectDocument,
    setup_idx: usize,
    fault: WorkholdingFixtureFault,
) -> ProjectCommand {
    match fault {
        WorkholdingFixtureFault::OutOfRangeFixtureIndex => ProjectCommand::RemoveFixture {
            setup_idx,
            fixture_idx: doc
                .setups
                .get(setup_idx)
                .map_or(99, |s| s.fixtures.len() + 5),
        },
        WorkholdingFixtureFault::DuplicateFixtureId => {
            let existing_id = doc
                .setups
                .get(setup_idx)
                .and_then(|s| s.fixtures.first())
                .map_or_else(|| "fix_1".to_string(), |f| f.id.clone());
            ProjectCommand::AddFixture {
                setup_idx,
                fixture: Box::new(FixtureBody::default_vise(existing_id, "Duplicate ID Vise")),
                register_fixture_model: None,
                undo_label: None,
            }
        }
        WorkholdingFixtureFault::OutOfRangeReorderSlot => ProjectCommand::ReorderFixture {
            setup_idx,
            from_idx: 0,
            to_slot: doc
                .setups
                .get(setup_idx)
                .map_or(99, |s| s.fixtures.len() + 5),
        },
        WorkholdingFixtureFault::BlankFixtureName => ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(FixtureBody::default_vise(String::new(), "   ".to_string())),
            register_fixture_model: None,
            undo_label: None,
        },
    }
}

pub(crate) fn build_p56_plate_fault_cmd(
    doc: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    fault: PlateHardwareFault,
) -> ProjectCommand {
    match fault {
        PlateHardwareFault::OutOfBoundsPlateSlot => ProjectCommand::AddPlateDowelPin {
            setup_idx,
            fixture_idx,
            pin: FixturePlatePin::new(
                "pin_oob",
                "Out of Bounds Pin",
                GridCoord::new(99, 99),
                6.0,
                8.0,
                false,
            ),
            snap_to_nearest_valid: false,
        },
        PlateHardwareFault::WrongPlateHoleKind => ProjectCommand::AddPlateDowelPin {
            setup_idx,
            fixture_idx,
            pin: FixturePlatePin::new(
                "pin_wrong_kind",
                "Wrong Hole Kind Pin",
                GridCoord::new(2, 0),
                6.0,
                8.0,
                false,
            ),
            snap_to_nearest_valid: false,
        },
        PlateHardwareFault::DuplicateHardwareId => {
            let existing_id = doc
                .setups
                .get(setup_idx)
                .and_then(|s| s.fixtures.get(fixture_idx))
                .and_then(|f| match &f.kind {
                    FixtureKind::FixturePlate { pins, .. } => pins.first().map(|p| p.id.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "pin_1".to_string());
            ProjectCommand::AddPlateDowelPin {
                setup_idx,
                fixture_idx,
                pin: FixturePlatePin::new(
                    existing_id,
                    "Duplicate ID Pin",
                    GridCoord::new(1, 0),
                    6.0,
                    8.0,
                    false,
                ),
                snap_to_nearest_valid: false,
            }
        }
        PlateHardwareFault::UnknownHardwareId => ProjectCommand::RemovePlateHardware {
            setup_idx,
            fixture_idx,
            hardware_id: "nonexistent_plate_hw_999".to_string(),
        },
    }
}

pub(crate) fn build_p56_placement_fault_cmd(
    setup_idx: usize,
    model_id: &str,
    fault: PlacementFault,
) -> ProjectCommand {
    match fault {
        PlacementFault::NonFinitePartPose => ProjectCommand::SetSetupPartPlacement {
            setup_idx,
            model_id: model_id.to_string(),
            body_index: None,
            instance_id: None,
            transform: Some(SetupModelTransform::with_euler_deg(
                [0.0, 0.0, 0.0],
                [f64::NAN, 0.0, 0.0],
            )),
            patch: None,
            mirror_x: None,
            mirror_y: None,
            included: None,
            z_ground: None,
            undo_label: None,
        },
        PlacementFault::NegativeArrangeSpacing => ProjectCommand::ArrangeSetupParts {
            setup_idx,
            options: ArrangePartsOptions {
                mode: SetupArrangeMode::GridXY {
                    max_row_width_mm: 200.0,
                },
                gap_mm: -5.0,
                ground_z: ZGroundMode::Zero,
                part_selectors: Vec::new(),
            },
        },
        PlacementFault::UnknownPatternId => ProjectCommand::RemovePartPattern {
            setup_idx,
            pattern_id: Some("nonexistent_pattern_999".to_string()),
            clear_sheet_nest: false,
        },
        PlacementFault::OversizedSheetNestPart => ProjectCommand::NestSetupSheet {
            setup_idx,
            spec: Box::new(SheetNestSpec {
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
            }),
        },
    }
}

pub(crate) fn build_p56_wizard_cmd(
    setup_idx: usize,
    wizard_kind: WorkholdingWizardKind,
) -> ProjectCommand {
    match wizard_kind {
        WorkholdingWizardKind::FlipJig => ProjectCommand::ApplyFlipJigWizard {
            setup_idx,
            config: Box::new(FlipJigConfig::default()),
        },
        WorkholdingWizardKind::SoftJaw => ProjectCommand::ApplySoftJawWizard {
            setup_idx,
            config: Box::new(SoftJawConfig {
                output_mode: SoftJawOutputMode::MachiningSetup,
                ..SoftJawConfig::default()
            }),
        },
        WorkholdingWizardKind::FixturePlate => ProjectCommand::ApplyFixturePlateWizard {
            setup_idx,
            config: Box::new(FixturePlateWorkflowConfig::default()),
        },
    }
}

impl InProcessDriver {
    fn load_part_cads_map(
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
    ) -> BTreeMap<String, CadDocument> {
        if !model_files.is_empty()
            && let Ok(map) = load_part_cads_from_files(project, model_files)
            && !map.is_empty()
        {
            return map;
        }
        let mut map = BTreeMap::new();
        if let Some(doc) = cad_doc {
            let mid = project
                .primary_part_model()
                .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
            map.insert(mid, doc.clone());
        }
        map
    }

    pub(super) fn p56_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        req: WorkholdingPlacementCommandRequest,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        match req {
            WorkholdingPlacementCommandRequest::Undo => {
                let mut session = self.open_slot_session(SessionSlot::P56, project);
                let label = session.undo();
                self.finish_slot_session(SessionSlot::P56, project, session);
                Ok(WorkholdingPlacementCommandOutcome::Undone { label })
            }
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
                    if let Some(s) = project.setups.get(setup_idx)
                        && s.rotary.is_enabled()
                    {
                        spec.axis = s.rotary.axis;
                        spec.chuck_end_positive = s.rotary.chuck_end_positive;
                    }
                    spec.chuck_diameter = ParamLength::from_mm(chuck_diameter_mm);
                    spec.chuck_length = ParamLength::from_mm(chuck_length_mm);
                }
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "AddFixture rotary",
                    ProjectCommand::AddFixture {
                        setup_idx,
                        fixture: Box::new(body),
                        register_fixture_model: None,
                        undo_label: None,
                    },
                )?;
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
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "AddFixture model",
                    ProjectCommand::AddFixture {
                        setup_idx,
                        fixture: Box::new(body),
                        register_fixture_model: None,
                        undo_label: None,
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => {
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "RemoveFixture",
                    ProjectCommand::RemoveFixture {
                        setup_idx,
                        fixture_idx,
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::DuplicateFixture {
                setup_idx,
                fixture_idx,
            } => match self.exec_session_cmd(
                SessionSlot::P56,
                project,
                "DuplicateFixture",
                ProjectCommand::DuplicateFixture {
                    setup_idx,
                    fixture_idx,
                },
            )? {
                CommandOutcome::FixtureDuplicated {
                    new_idx,
                    new_fixture_id,
                    ..
                } => Ok(WorkholdingPlacementCommandOutcome::FixtureDuplicated {
                    new_idx,
                    new_fixture_id,
                }),
                other => Err(StepError::Execution(format!(
                    "unexpected DuplicateFixture outcome: {other:?}"
                ))),
            },
            WorkholdingPlacementCommandRequest::ReorderFixture {
                setup_idx,
                from_idx,
                to_slot,
            } => {
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "ReorderFixture",
                    ProjectCommand::ReorderFixture {
                        setup_idx,
                        from_idx,
                        to_slot,
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
                let before = snapshot_setup_fixtures(project, setup_idx);
                let cmd = build_p56_fixture_fault_cmd(project, setup_idx, fault);
                let (rejected, error_message, _) = self.probe_session_fault(project, cmd, None);
                let after = snapshot_setup_fixtures(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::FixtureFault(
                    P56FixtureFaultObs {
                        fault,
                        rejected,
                        error_message,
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
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "AddPlateClamp",
                    ProjectCommand::AddPlateClamp {
                        setup_idx,
                        fixture_idx,
                        clamp,
                        snap_to_nearest_valid: true,
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::MovePlateLocatingPin {
                setup_idx,
                fixture_idx,
                pin_idx,
                col,
                row,
            } => {
                let mut pin = match &project.setups[setup_idx].fixtures[fixture_idx].kind {
                    FixtureKind::FixturePlate { pins, .. } => pins
                        .get(pin_idx)
                        .cloned()
                        .ok_or_else(|| StepError::MissingState(format!("plate pin #{pin_idx}")))?,
                    _ => return Err(StepError::MissingState("fixture plate".to_string())),
                };
                pin.grid = GridCoord::new(col, row);
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "UpdatePlateDowelPin",
                    ProjectCommand::UpdatePlateDowelPin {
                        setup_idx,
                        fixture_idx,
                        pin_idx,
                        pin,
                        snap_to_nearest_valid: false,
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemovePlateHardware {
                setup_idx,
                fixture_idx,
                hardware_id,
            } => {
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "RemovePlateHardware",
                    ProjectCommand::RemovePlateHardware {
                        setup_idx,
                        fixture_idx,
                        hardware_id,
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
                setup_idx,
                wizard_kind,
            } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let primary = cad_doc.or_else(|| part_cads.values().next());
                let mut qctx = QueryContext::empty().with_cad_docs(&part_cads);
                if let Some(p) = primary {
                    qctx = qctx.with_primary_cad(p);
                }
                let cmd = build_p56_wizard_cmd(setup_idx, wizard_kind);
                let out = self.exec_session_cmd_with_ctx(
                    SessionSlot::P56,
                    project,
                    "Workholding wizard",
                    cmd,
                    &qctx,
                )?;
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
                let before = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
                let cmd = build_p56_plate_fault_cmd(project, setup_idx, fixture_idx, fault);
                let (rejected, error_message, _) = self.probe_session_fault(project, cmd, None);
                let after = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlateFault(
                    P56PlateFaultObs {
                        fault,
                        rejected,
                        error_message,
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
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let patch = PartPosePatch {
                    translate_x_mm: Some(shift_x_mm),
                    translate_y_mm: Some(shift_y_mm),
                    translate_z_mm: Some(0.0),
                    ..PartPosePatch::default()
                };
                let out = self.exec_session_cmd_with_ctx(
                    SessionSlot::P56,
                    project,
                    "SetSetupPartPlacement",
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
                    &qctx,
                )?;
                let (min_mm, max_mm) = match out {
                    CommandOutcome::SetupPartPlacementUpdated { placement, .. } => part_cads
                        .get(&model_id)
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
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let patch = ModelPosePatch {
                    translate_x_mm: Some(pose_x_mm),
                    translate_y_mm: Some(pose_y_mm),
                    translate_z_mm: Some(0.0),
                    ..ModelPosePatch::default()
                };
                self.exec_session_cmd_with_ctx(
                    SessionSlot::P56,
                    project,
                    "SetSetupModelPose",
                    ProjectCommand::SetSetupModelPose {
                        setup_idx,
                        transform: None,
                        patch: Some(patch),
                        undo_label: None,
                    },
                    &qctx,
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
                setup_idx,
                gap_mm,
                max_row_width_mm,
            } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                self.exec_session_cmd_with_ctx(
                    SessionSlot::P56,
                    project,
                    "ArrangeSetupParts",
                    ProjectCommand::ArrangeSetupParts {
                        setup_idx,
                        options: ArrangePartsOptions {
                            mode: SetupArrangeMode::GridXY { max_row_width_mm },
                            gap_mm,
                            ground_z: ZGroundMode::Zero,
                            part_selectors: Vec::new(),
                        },
                    },
                    &qctx,
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                self.exec_session_cmd_with_ctx(
                    SessionSlot::P56,
                    project,
                    "AlignSetupParts",
                    ProjectCommand::AlignSetupParts {
                        setup_idx,
                        mode: PartAlignMode::CenterY,
                        part_keys: Vec::new(),
                        reference_part: None,
                    },
                    &qctx,
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
                setup_idx,
                model_id,
                mirror_gap_mm,
            } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let specs = build_p56_mirror_xy_specs(
                    &project.setups[setup_idx],
                    &model_id,
                    -0.5 * mirror_gap_mm,
                );
                self.exec_session_cmd_with_ctx(
                    SessionSlot::P56,
                    project,
                    "ApplyPartPattern",
                    ProjectCommand::ApplyPartPattern {
                        setup_idx,
                        specs,
                        undo_label: Some("Apply 4-Quadrant Mirror XY Pattern".to_string()),
                    },
                    &qctx,
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                self.exec_session_cmd(
                    SessionSlot::P56,
                    project,
                    "RemovePartPattern",
                    ProjectCommand::RemovePartPattern {
                        setup_idx,
                        pattern_id: None,
                        clear_sheet_nest: true,
                    },
                )?;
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
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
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
                self.exec_session_cmd_with_ctx(
                    SessionSlot::P56,
                    project,
                    "NestSetupSheet",
                    ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec),
                    },
                    &qctx,
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlacementFault {
                setup_idx,
                model_id,
                fault,
            } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let before = snapshot_setup_placements(project, setup_idx);
                let cmd = build_p56_placement_fault_cmd(setup_idx, &model_id, fault);
                let (rejected, error_message, _) =
                    self.probe_session_fault(project, cmd, Some(&qctx));
                let after = snapshot_setup_placements(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlacementFault(
                    P56PlacementFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }
        }
    }
}
