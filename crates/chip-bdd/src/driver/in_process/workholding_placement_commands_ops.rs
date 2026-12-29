//! Phase 56 (`p56-m5`) `InProcessDriver` implementations executing D4 Workholding / Plate
//! Hardware / Wizard commands and D5 Part Placement / Model Pose / Arrange / Align / Pattern /
//! Sheet Nesting commands exclusively through [`ProjectSession::execute_with_context`] and
//! [`ProjectSession::undo`].

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, GrainDirectionRule, GridCoord,
    MirrorPlane, PartPatternSpec, PartSelector, RotaryFixturePreset, SetupModelTransform,
    SheetNestQuantity, SheetNestSpec,
};
use chip_math::ParamLength;
use chip_project::{
    ArrangePartsOptions, CommandOutcome, FixturePlateWorkflowConfig, FlipJigConfig, ModelPosePatch,
    PartAlignMode, PartPosePatch, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    SetupArrangeMode, SoftJawConfig, SoftJawOutputMode, ZGroundMode,
};

use super::InProcessDriver;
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

pub(crate) fn build_p56_mirror_xy_specs(
    setup: &chip_cam::Setup,
    model_id: &str,
    offset_mm: f64,
) -> Vec<PartPatternSpec> {
    let source = PartSelector::whole_model(model_id);
    let mut n = 1usize;
    let (pid_x, pid_y, pid_xy) = loop {
        let x = format!("mirror_x_{n}");
        let y = format!("mirror_y_{n}");
        let xy = format!("mirror_xy_{n}");
        let used = setup.part_patterns.iter().any(|p| {
            let id = p.pattern_id();
            id == x || id == y || id == xy
        });
        if !used {
            break (x, y, xy);
        }
        n += 1;
    };
    vec![
        PartPatternSpec::Mirror {
            pattern_id: pid_x.clone(),
            source: source.clone(),
            plane: MirrorPlane::Yz,
            offset_mm,
            keep_original: true,
        },
        PartPatternSpec::Mirror {
            pattern_id: pid_y,
            source: source.clone(),
            plane: MirrorPlane::Xz,
            offset_mm,
            keep_original: true,
        },
        PartPatternSpec::Mirror {
            pattern_id: pid_xy,
            source: source.with_instance(format!("{pid_x}_mirror_x")),
            plane: MirrorPlane::Xz,
            offset_mm,
            keep_original: true,
        },
    ]
}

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
    fn open_p56_session(&mut self, project: &ProjectDocument) -> ProjectSession {
        if let Some(existing) = self.p56_session.take()
            && existing.doc() == project
        {
            return existing;
        }
        ProjectSession::new(project.clone())
    }

    fn finish_p56_session(&mut self, project: &mut ProjectDocument, session: ProjectSession) {
        *project = session.doc().clone();
        self.p56_session = Some(session);
    }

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
            WorkholdingPlacementCommandRequest::Undo => self.p56_undo(project),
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
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::AddFixture {
                        setup_idx,
                        fixture: Box::new(body),
                        register_fixture_model: None,
                        undo_label: None,
                    })
                    .map_err(|e| StepError::Execution(format!("AddFixture rotary failed: {e}")))?;
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::AddFixture {
                        setup_idx,
                        fixture: Box::new(body),
                        register_fixture_model: None,
                        undo_label: None,
                    })
                    .map_err(|e| StepError::Execution(format!("AddFixture model failed: {e}")))?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => {
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::RemoveFixture {
                        setup_idx,
                        fixture_idx,
                    })
                    .map_err(|e| StepError::Execution(format!("RemoveFixture failed: {e}")))?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::DuplicateFixture {
                setup_idx,
                fixture_idx,
            } => {
                let mut session = self.open_p56_session(project);
                let out = session
                    .execute(ProjectCommand::DuplicateFixture {
                        setup_idx,
                        fixture_idx,
                    })
                    .map_err(|e| StepError::Execution(format!("DuplicateFixture failed: {e}")))?;
                self.finish_p56_session(project, session);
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
                        "unexpected DuplicateFixture outcome: {other:?}"
                    ))),
                }
            }
            WorkholdingPlacementCommandRequest::ReorderFixture {
                setup_idx,
                from_idx,
                to_slot,
            } => {
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::ReorderFixture {
                        setup_idx,
                        from_idx,
                        to_slot,
                    })
                    .map_err(|e| StepError::Execution(format!("ReorderFixture failed: {e}")))?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
                let before = snapshot_setup_fixtures(project, setup_idx);
                let cmd = build_p56_fixture_fault_cmd(project, setup_idx, fault);
                let mut session = self.open_p56_session(project);
                let res = session.execute(cmd);
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::AddPlateClamp {
                        setup_idx,
                        fixture_idx,
                        clamp,
                        snap_to_nearest_valid: true,
                    })
                    .map_err(|e| StepError::Execution(format!("AddPlateClamp failed: {e}")))?;
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::UpdatePlateDowelPin {
                        setup_idx,
                        fixture_idx,
                        pin_idx,
                        pin,
                        snap_to_nearest_valid: false,
                    })
                    .map_err(|e| {
                        StepError::Execution(format!("UpdatePlateDowelPin failed: {e}"))
                    })?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemovePlateHardware {
                setup_idx,
                fixture_idx,
                hardware_id,
            } => {
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::RemovePlateHardware {
                        setup_idx,
                        fixture_idx,
                        hardware_id,
                    })
                    .map_err(|e| {
                        StepError::Execution(format!("RemovePlateHardware failed: {e}"))
                    })?;
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                let out = session
                    .execute_with_context(cmd, &qctx)
                    .map_err(|e| StepError::Execution(format!("Workholding wizard failed: {e}")))?;
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                let res = session.execute(cmd);
                self.finish_p56_session(project, session);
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
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let patch = PartPosePatch {
                    translate_x_mm: Some(shift_x_mm),
                    translate_y_mm: Some(shift_y_mm),
                    translate_z_mm: Some(0.0),
                    ..PartPosePatch::default()
                };
                let mut session = self.open_p56_session(project);
                let out = session
                    .execute_with_context(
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
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("SetSetupPartPlacement failed: {e}"))
                    })?;
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                session
                    .execute_with_context(
                        ProjectCommand::SetSetupModelPose {
                            setup_idx,
                            transform: None,
                            patch: Some(patch),
                            undo_label: None,
                        },
                        &qctx,
                    )
                    .map_err(|e| StepError::Execution(format!("SetSetupModelPose failed: {e}")))?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
                setup_idx,
                gap_mm,
                max_row_width_mm,
            } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let mut session = self.open_p56_session(project);
                session
                    .execute_with_context(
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
                    )
                    .map_err(|e| StepError::Execution(format!("ArrangeSetupParts failed: {e}")))?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let mut session = self.open_p56_session(project);
                session
                    .execute_with_context(
                        ProjectCommand::AlignSetupParts {
                            setup_idx,
                            mode: PartAlignMode::CenterY,
                            part_keys: Vec::new(),
                            reference_part: None,
                        },
                        &qctx,
                    )
                    .map_err(|e| StepError::Execution(format!("AlignSetupParts failed: {e}")))?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
                setup_idx,
                model_id,
                mirror_gap_mm,
            } => {
                let part_cads = Self::load_part_cads_map(project, model_files, cad_doc);
                let qctx = QueryContext::empty().with_cad_docs(&part_cads);
                let offset_mm = -0.5 * mirror_gap_mm;
                let specs =
                    build_p56_mirror_xy_specs(&project.setups[setup_idx], &model_id, offset_mm);
                let mut session = self.open_p56_session(project);
                session
                    .execute_with_context(
                        ProjectCommand::ApplyPartPattern {
                            setup_idx,
                            specs,
                            undo_label: Some("Apply 4-Quadrant Mirror XY Pattern".to_string()),
                        },
                        &qctx,
                    )
                    .map_err(|e| StepError::Execution(format!("ApplyPartPattern failed: {e}")))?;
                self.finish_p56_session(project, session);
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                let mut session = self.open_p56_session(project);
                session
                    .execute(ProjectCommand::RemovePartPattern {
                        setup_idx,
                        pattern_id: None,
                        clear_sheet_nest: true,
                    })
                    .map_err(|e| StepError::Execution(format!("RemovePartPattern failed: {e}")))?;
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                session
                    .execute_with_context(
                        ProjectCommand::NestSetupSheet {
                            setup_idx,
                            spec: Box::new(spec),
                        },
                        &qctx,
                    )
                    .map_err(|e| StepError::Execution(format!("NestSetupSheet failed: {e}")))?;
                self.finish_p56_session(project, session);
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
                let mut session = self.open_p56_session(project);
                let res = session.execute_with_context(cmd, &qctx);
                self.finish_p56_session(project, session);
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

    fn p56_undo(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let mut session = self.open_p56_session(project);
        let label = session.undo();
        self.finish_p56_session(project, session);
        Ok(WorkholdingPlacementCommandOutcome::Undone { label })
    }
}

pub(crate) fn collect_plate_wizard_op_ids(
    project: &ProjectDocument,
    report: &chip_project::FixturePlateApplyReport,
) -> Vec<String> {
    let mut ids = Vec::new();
    for s_idx in [
        report.vise_prep_setup_idx,
        Some(report.setup1_idx),
        Some(report.setup2_idx),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(setup) = project.setups.get(s_idx) {
            for op in &setup.operations {
                if !ids.contains(&op.id) {
                    ids.push(op.id.clone());
                }
            }
        }
    }
    ids
}
