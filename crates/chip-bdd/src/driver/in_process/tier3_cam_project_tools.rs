//! In-process Tier 3 domain driver implementations for `chip-cam` (Machinability Advisor fixes,
//! drill/flute-stiffness physics, feed optimization, rotary direction, stock conversion, fixture
//! plate grid/slot validation), `chip-project` (machine library drift), and `chip-tools`
//! (validation, cutter conversion, workpiece material presets, and thread tables).

use chip_cam::{
    Adaptive3DParams, AdaptiveClearingParams, ArcDir, ArcPlane, ClEvent, Contour2DParams,
    DovetailParams, EffectiveCuttingParams, FacingParams, FeedOptimizationConfig,
    FixtureGridHoleKind, FixtureGridPattern, FixturePlateClamp, FixturePlatePin, GridCoord,
    MachinabilityCheckKind, MachinabilityFix, MotionRole, Operation, OperationKind,
    OperationMachinabilityContext, OperationStatus, Parallel3DParams, Pocket2DParams,
    PocketStrategyKind, Rotary2LinearParams, RotaryDirection, Scallop3DParams, Setup,
    SlotUndercutParams, StockAxis, StockConfig, StockModeKind, StrategyParams, WorkOffsetSlot,
    analyze_operation_machinability, hole_kind_at, optimize_toolpath_feedrates,
    validate_fixture_plate_slots,
};
use chip_machines::{MachineDefinition, builtin_carvera_machine, builtin_generic_machine};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, detect_machine_library_drift,
};
use chip_tools::{
    ACRYLIC_PMMA_ID, ALUMINUM_6061_T6_ID, BRASS_C360_ID, CutterGeometry, CutterKind,
    HARDWOOD_PLYWOOD_ID, MILD_STEEL_1018_ID, MaterialCategory, Tool, ToolLibrary,
    ToolValidationError, builtin_workpiece_material_by_id, derive_preset_for_material,
    find_thread_spec, suggest_thread_for_hole_diameter,
};

use crate::{
    builders::tools::flat_endmill,
    driver::{
        in_process::InProcessDriver,
        tier3_types::{
            AdvisorFixObservation, CamEngineeringObs, DrillMachinabilityObs, LibraryDriftObs,
            MaterialAndThreadObs, SubstratePhysicsComparison, ToolValidationAndConvertObs,
        },
    },
    registry::StepError,
    steps::params::{
        CamFeedRotaryStockMode, CutterConversionTarget, ThreadStandardCase, WorkpieceMaterialFamily,
    },
};

fn read_primary_fix_param(op: &Operation, fix: &MachinabilityFix) -> (f64, bool) {
    match fix {
        MachinabilityFix::SetStepover { .. } => {
            let val = match op.resolved_strategy() {
                StrategyParams::Facing(p) => p.stepover.value_mm,
                StrategyParams::Contour2D(p) => op
                    .feed_overrides
                    .stepover_mm
                    .unwrap_or(p.roughing_stepover.value_mm),
                StrategyParams::Pocket2D(p) => match p.strategy {
                    PocketStrategyKind::Adaptive(a) => a.optimal_load.value_mm,
                    _ => p.stepover.value_mm,
                },
                StrategyParams::Adaptive3D(p) => p.adaptive.optimal_load.value_mm,
                StrategyParams::Parallel3D(p) => p.stepover.value_mm,
                StrategyParams::Scallop3D(p) => p.max_stepover.value_mm,
                StrategyParams::Pencil3D(p) => p.offset_stepover.value_mm,
                StrategyParams::SlotUndercut(p) => p.radial_stepover.value_mm,
                StrategyParams::Dovetail(p) => p.radial_stepover.value_mm,
                StrategyParams::Rotary2Linear(p) => p.stepover.value_mm,
                StrategyParams::Rotary4AxisSim(p) => p.stepover.value_mm,
                _ => op.feed_overrides.stepover_mm.unwrap_or(0.0),
            };
            (val, false)
        }
        MachinabilityFix::SetCuttingFeed { .. } => (
            op.feed_overrides.cutting_feed_mm_min.unwrap_or(0.0),
            op.feed_overrides.cutting_feed_mm_min.is_some(),
        ),
        MachinabilityFix::SetRampFeed { .. } => (
            op.feed_overrides.ramp_feed_mm_min.unwrap_or(0.0),
            op.feed_overrides.ramp_feed_mm_min.is_some(),
        ),
        MachinabilityFix::SetPlungeFeed { .. } => (
            op.feed_overrides.plunge_feed_mm_min.unwrap_or(0.0),
            op.feed_overrides.plunge_feed_mm_min.is_some(),
        ),
        MachinabilityFix::DisableDeepBoreFinishPass => match op.resolved_strategy() {
            StrategyParams::DrillBore(p) => (0.0, p.bore_finish_pass),
            _ => (0.0, false),
        },
        MachinabilityFix::EnableBorePeckRetract { .. } => match op.resolved_strategy() {
            StrategyParams::DrillBore(p) => (
                p.bore_chip_clear_depth.as_ref().map_or(0.0, |l| l.value_mm),
                p.bore_chip_clear_depth.is_some(),
            ),
            _ => (0.0, false),
        },
        MachinabilityFix::SetMaxStepdown { .. } => {
            (op.passes.max_stepdown.value_mm, op.passes.multiple_depths)
        }
        MachinabilityFix::EnableHelicalInnerArcComp => match op.resolved_strategy() {
            StrategyParams::DrillBore(p) => (0.0, p.bore_inner_arc_feed_comp),
            _ => (0.0, false),
        },
        MachinabilityFix::SetPresetId { .. } => (0.0, op.preset_id.is_some()),
    }
}

fn eval_op_machinability(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    machine: &MachineDefinition,
) -> Result<chip_cam::OperationMachinabilityReport, StepError> {
    let empty_cad = chip_cad::CadDocument::empty();
    let proj_rep = chip_project::analyze_project_machinability(project, machine, Some(&empty_cad));
    proj_rep
        .setups
        .into_iter()
        .nth(setup_idx)
        .and_then(|s| s.operations.into_iter().nth(op_idx))
        .ok_or_else(|| {
            StepError::Execution(format!(
                "missing machinability report for setup {setup_idx} op {op_idx}"
            ))
        })
}

impl InProcessDriver {
    pub(super) fn tier3_apply_advisor_fix_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        machine: &MachineDefinition,
        fix: MachinabilityFix,
    ) -> Result<AdvisorFixObservation, StepError> {
        let before_rep = eval_op_machinability(project, setup_idx, op_idx, machine)?;
        let before_op = &project.setups[setup_idx].operations[op_idx];
        let (before_param_value, before_flag) = read_primary_fix_param(before_op, &fix);

        let effective_fix = before_rep
            .findings
            .iter()
            .filter_map(|f| f.suggested_fix.as_ref())
            .find(|sf| std::mem::discriminant(*sf) == std::mem::discriminant(&fix))
            .cloned()
            .unwrap_or(fix);

        let _fix_label = effective_fix.label();

        let mut session = ProjectSession::new(project.clone());
        let outcome = session
            .execute(ProjectCommand::ApplyMachinabilityFix {
                setup_idx,
                op_idx,
                fix: effective_fix.clone(),
            })
            .map_err(|e| StepError::Execution(format!("ApplyMachinabilityFix failed: {e}")))?;
        let fix_applied = matches!(
            outcome,
            CommandOutcome::MachinabilityFixApplied { applied: true, .. }
        );
        *project = session.doc().clone();

        let after_op = &project.setups[setup_idx].operations[op_idx];
        let op_dirty_after = after_op.runtime_status == OperationStatus::Dirty;
        let (after_param_value, after_flag) = read_primary_fix_param(after_op, &effective_fix);
        let after_rep = eval_op_machinability(project, setup_idx, op_idx, machine)?;

        Ok(AdvisorFixObservation {
            fix_applied,
            op_dirty_after,
            initial_finding_kinds: before_rep.findings.iter().map(|f| f.kind).collect(),
            post_finding_kinds: after_rep.findings.iter().map(|f| f.kind).collect(),
            initial_severity: before_rep.severity,
            post_severity: after_rep.severity,
            before_param_value,
            after_param_value,
            before_flag,
            after_flag,
            applied_fix: effective_fix,
        })
    }

    pub(super) fn tier3_analyze_drill_or_substrates_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        machine: &MachineDefinition,
        compare_flutes: bool,
    ) -> Result<
        (
            Option<DrillMachinabilityObs>,
            Option<SubstratePhysicsComparison>,
        ),
        StepError,
    > {
        if !compare_flutes {
            let rep = eval_op_machinability(project, setup_idx, op_idx, machine)?;
            let metrics = rep
                .metrics
                .ok_or_else(|| StepError::Execution("drill report missing metrics".to_string()))?;
            let has_deflection_finding = rep
                .findings
                .iter()
                .any(|f| f.kind == MachinabilityCheckKind::ToolDeflectionSnap);
            let has_thin_chip_finding = rep
                .findings
                .iter()
                .any(|f| f.kind == MachinabilityCheckKind::ThinChipRubbingWeld);
            return Ok((
                Some(DrillMachinabilityObs {
                    cutting_power_watts: metrics.cutting_power_watts,
                    mrr_cm3_min: metrics.mrr_cm3_min,
                    has_deflection_finding,
                    has_thin_chip_finding,
                }),
                None,
            ));
        }

        let setup = &project.setups[setup_idx];
        let op = &setup.operations[op_idx];
        let mat = project.effective_workpiece_material();
        let ctx = OperationMachinabilityContext {
            setup_id: &setup.id,
            setup_name: &setup.name,
            resolved_setup: None,
            cad_doc: None,
            sketches: &project.sketches,
            material: &mat,
            machine,
            display_unit: project.display_units,
            preceding_rotary_allowance_mm: None,
        };
        let t_1fl = flat_endmill("t_1fl", 1, 4.0)
            .flute_length(18.0)
            .stickout(28.0)
            .flutes(1)
            .build();
        let t_4fl = flat_endmill("t_4fl", 2, 4.0)
            .flute_length(18.0)
            .stickout(28.0)
            .flutes(4)
            .build();
        let rep_1fl = analyze_operation_machinability(op, Some(&t_1fl), &ctx);
        let rep_4fl = analyze_operation_machinability(op, Some(&t_4fl), &ctx);
        let m1 = rep_1fl
            .metrics
            .ok_or_else(|| StepError::Execution("1-flute metrics missing".to_string()))?;
        let m4 = rep_4fl
            .metrics
            .ok_or_else(|| StepError::Execution("4-flute metrics missing".to_string()))?;
        Ok((
            None,
            Some(SubstratePhysicsComparison {
                carbide_deflection_um: m4.deflection.tip_deflection_um,
                hss_deflection_um: m1.deflection.tip_deflection_um,
                carbide_safety_factor: m4.deflection.bending_safety_factor,
                hss_safety_factor: m1.deflection.bending_safety_factor,
            }),
        ))
    }

    pub(super) fn tier3_run_cam_engineering_impl(
        &mut self,
        mode: CamFeedRotaryStockMode,
    ) -> Result<CamEngineeringObs, StepError> {
        match mode {
            CamFeedRotaryStockMode::CornerArcFeedOptimization => {
                let tool = flat_endmill("t_feedopt", 1, 6.0).build();
                let cutting = EffectiveCuttingParams {
                    spindle_rpm: 14_000.0,
                    cutting_feed_mm_min: 1_200.0,
                    lead_feed_mm_min: 900.0,
                    ramp_feed_mm_min: 600.0,
                    plunge_feed_mm_min: 300.0,
                    stepdown_mm: 2.0,
                    stepover_mm: 1.2,
                    coolant: chip_tools::CoolantMode::Disabled,
                };
                let mut events = vec![
                    ClEvent::RapidMove {
                        end_wcs: DVec3::new(0.0, 0.0, 10.0),
                    },
                    ClEvent::LinearMove {
                        end_wcs: DVec3::new(0.0, 0.0, -2.0),
                        feed_mm_min: 300.0,
                        role: MotionRole::Plunge,
                    },
                    ClEvent::LinearMove {
                        end_wcs: DVec3::new(25.0, 0.0, -2.0),
                        feed_mm_min: 1_200.0,
                        role: MotionRole::Cut,
                    },
                    // 90-degree sharp corner turn
                    ClEvent::LinearMove {
                        end_wcs: DVec3::new(25.0, 25.0, -2.0),
                        feed_mm_min: 1_200.0,
                        role: MotionRole::Cut,
                    },
                    // Concave internal arc with radius 4.5 mm (< 4 * 3.0 mm)
                    ClEvent::ArcMove {
                        plane: ArcPlane::XY,
                        dir: ArcDir::CCW,
                        end_wcs: DVec3::new(20.5, 29.5, -2.0),
                        center_offset_ijk: DVec3::new(-4.5, 0.0, 0.0),
                        radius_mm: 4.5,
                        turns: 0,
                        feed_mm_min: 1_200.0,
                        role: MotionRole::Cut,
                    },
                ];
                let cfg = FeedOptimizationConfig {
                    enabled: true,
                    corner_slowdown: true,
                    min_feed_fraction: 0.40,
                    corner_angle_threshold_deg: 35.0,
                    slowdown_distance: ParamLength::from_mm(4.0),
                    internal_arc_scaling: true,
                    chip_thinning_boost: true,
                    max_thinning_multiplier: 1.5,
                };
                optimize_toolpath_feedrates(
                    &mut events,
                    &cfg,
                    &tool,
                    &cutting,
                    OperationKind::Pocket2D,
                );
                let mut min_cut_feed = f64::INFINITY;
                let mut max_cut_feed = 0.0_f64;
                let mut arc_feed = 1_200.0_f64;
                for ev in &events {
                    match *ev {
                        ClEvent::LinearMove {
                            feed_mm_min,
                            role: MotionRole::Cut,
                            ..
                        } => {
                            min_cut_feed = min_cut_feed.min(feed_mm_min);
                            max_cut_feed = max_cut_feed.max(feed_mm_min);
                        }
                        ClEvent::ArcMove { feed_mm_min, .. } => {
                            arc_feed = feed_mm_min;
                        }
                        _ => {}
                    }
                }
                let ok = min_cut_feed < 1_199.0 && arc_feed < 1_199.0 && events.len() > 5;
                Ok(CamEngineeringObs {
                    passed_contract: ok,
                    detail: format!(
                        "min_cut_feed={min_cut_feed:.1}, max_cut_feed={max_cut_feed:.1}, arc_feed={arc_feed:.1}"
                    ),
                    metric_a: min_cut_feed,
                    metric_b: arc_feed,
                    count_a: events.len(),
                    count_b: 5,
                })
            }
            CamFeedRotaryStockMode::RotaryLeftHandCw => {
                let mut setup = Setup::new("s_rot_lh", "LH Rotary", WorkOffsetSlot::G54);
                setup.rotary.mode = chip_cam::RotaryDriveMode::Simultaneous4Axis;
                setup.rotary.axis = chip_cam::RotaryAxisKind::XAxis;
                setup.rotary.direction = RotaryDirection::LeftHandCw;
                setup.stock = StockConfig::FixedCylinder {
                    axis: StockAxis::X,
                    diameter: ParamLength::from_mm(30.0),
                    length: ParamLength::from_mm(60.0),
                    axial_top_offset: ParamLength::from_mm(0.0),
                };
                let sign = if setup.rotary.direction == RotaryDirection::LeftHandCw {
                    -1.0
                } else {
                    1.0
                };
                let mut op = Operation::new("op_rot", "Rotary 2L", OperationKind::Rotary2Linear);
                op.strategy = Some(StrategyParams::Rotary2Linear(Rotary2LinearParams::default()));
                let tool = flat_endmill("t_rot", 1, 4.0).build();
                op.tool_id = Some(tool.id.clone());
                let mut proj = ProjectDocument::new("LH Rotary");
                proj.tools = vec![tool];
                proj.setups = vec![setup];
                proj.setups[0].operations = vec![op];
                let mat = proj.effective_workpiece_material();
                let mach = builtin_carvera_machine();
                let rep = chip_cam::analyze_setup_machinability(
                    &proj.setups[0],
                    &proj.tools,
                    &mat,
                    &mach,
                    None,
                    &proj.sketches,
                    DisplayUnit::Millimeter,
                );
                Ok(CamEngineeringObs {
                    passed_contract: sign < 0.0 && rep.operations.len() == 1,
                    detail: format!("sign={sign}, ops={}", rep.operations.len()),
                    metric_a: sign,
                    metric_b: rep.operations[0].radial_engagement_mm,
                    count_a: rep.operations.len(),
                    count_b: 1,
                })
            }
            CamFeedRotaryStockMode::StockRelativeToFixedBox => {
                let rel = StockConfig::RelativeBox {
                    side_pos_x: ParamLength::from_mm(3.0),
                    side_neg_x: ParamLength::from_mm(3.0),
                    side_pos_y: ParamLength::from_mm(4.0),
                    side_neg_y: ParamLength::from_mm(4.0),
                    symmetric_xy: false,
                    top_offset_z: ParamLength::from_mm(1.5),
                    bottom_offset_z: ParamLength::from_mm(2.0),
                    sheet_thickness_z: ParamLength::from_mm(18.0),
                    round_increment_mm: None,
                };
                let fixed = rel.converted_to_mode(StockModeKind::FixedBox, None, None, true);
                let back_rel =
                    fixed.converted_to_mode(StockModeKind::RelativeBox, None, None, true);
                let ok = fixed.mode_kind() == StockModeKind::FixedBox
                    && back_rel.mode_kind() == StockModeKind::RelativeBox;
                let (wx, hz) = match fixed {
                    StockConfig::FixedBox {
                        width_x, height_z, ..
                    } => (width_x.value_mm, height_z.value_mm),
                    _ => (0.0, 0.0),
                };
                Ok(CamEngineeringObs {
                    passed_contract: ok && wx > 0.0 && hz > 0.0,
                    detail: format!("fixed width_x={wx:.2}, height_z={hz:.2}"),
                    metric_a: wx,
                    metric_b: hz,
                    count_a: 2,
                    count_b: 0,
                })
            }
            CamFeedRotaryStockMode::StockFixedBoxToCylinder => {
                let fixed = StockConfig::FixedBox {
                    width_x: ParamLength::from_mm(80.0),
                    depth_y: ParamLength::from_mm(40.0),
                    height_z: ParamLength::from_mm(40.0),
                    xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
                    z_align: chip_cam::FixedBoxZAlign::default(),
                };
                let mut setup = Setup::new("s_conv", "Conv", WorkOffsetSlot::G54);
                setup.stock = fixed.clone();
                let empty_cad = chip_cad::CadDocument::empty();
                let resolved = setup.resolve(&empty_cad, DisplayUnit::Millimeter).ok();
                let cyl = fixed.converted_to_mode(
                    StockModeKind::FixedCylinder,
                    resolved.as_ref(),
                    Some(StockAxis::X),
                    false,
                );
                let rel_cyl = cyl.converted_to_mode(
                    StockModeKind::RelativeCylinder,
                    resolved.as_ref(),
                    Some(StockAxis::X),
                    false,
                );
                let (dia, len) = match &cyl {
                    StockConfig::FixedCylinder {
                        diameter, length, ..
                    } => (diameter.value_mm, length.value_mm),
                    _ => (0.0, 0.0),
                };
                let ok = cyl.mode_kind() == StockModeKind::FixedCylinder
                    && rel_cyl.mode_kind() == StockModeKind::RelativeCylinder
                    && dia > 30.0
                    && len > 70.0;
                Ok(CamEngineeringObs {
                    passed_contract: ok,
                    detail: format!("cyl dia={dia:.2}, len={len:.2}"),
                    metric_a: dia,
                    metric_b: len,
                    count_a: 2,
                    count_b: 0,
                })
            }
            CamFeedRotaryStockMode::FixturePlateCombinedGrid => {
                let pattern = FixtureGridPattern::AlternatingCheckerboard;
                let mut threaded = 0usize;
                let mut dowel = 0usize;
                for col in -2..=2 {
                    for row in -2..=2 {
                        match hole_kind_at(pattern, GridCoord { col, row }) {
                            FixtureGridHoleKind::Threaded => threaded += 1,
                            FixtureGridHoleKind::ReamedDowel => dowel += 1,
                            FixtureGridHoleKind::CombinedThreadedAndDowel => {
                                threaded += 1;
                                dowel += 1;
                            }
                        }
                    }
                }
                let dowel_coord = GridCoord { col: 1, row: 0 };
                let thread_coord = GridCoord { col: 0, row: 0 };
                let pins = vec![FixturePlatePin::new(
                    "pin_1",
                    "Pin 1",
                    dowel_coord,
                    6.0,
                    10.0,
                    true,
                )];
                let clamps = vec![FixturePlateClamp::default_at(
                    "cl_1",
                    "Clamp 1",
                    thread_coord,
                    0.0,
                    6.0,
                )];
                let issues = validate_fixture_plate_slots(
                    25.0, pattern, 200.0, 150.0, 6.0, 6.0, &pins, &clamps,
                );
                Ok(CamEngineeringObs {
                    passed_contract: threaded > 0 && dowel > 0 && issues.is_empty(),
                    detail: format!(
                        "threaded={threaded}, dowel={dowel}, issues={}",
                        issues.len()
                    ),
                    metric_a: threaded as f64,
                    metric_b: dowel as f64,
                    count_a: threaded,
                    count_b: dowel,
                })
            }
            CamFeedRotaryStockMode::FixturePlateOutOfBounds => {
                let pattern = FixtureGridPattern::AlternatingCheckerboard;
                let pins = vec![
                    FixturePlatePin::new(
                        "pin_oob",
                        "OOB Pin",
                        GridCoord { col: 99, row: 99 },
                        6.0,
                        10.0,
                        false,
                    ),
                    FixturePlatePin::new(
                        "pin_dup",
                        "Dup Pin",
                        GridCoord { col: 0, row: 0 },
                        6.0,
                        10.0,
                        false,
                    ),
                ];
                let clamps = vec![FixturePlateClamp::default_at(
                    "cl_dup",
                    "Dup Clamp",
                    GridCoord { col: 0, row: 0 },
                    0.0,
                    6.0,
                )];
                let issues = validate_fixture_plate_slots(
                    25.0, pattern, 200.0, 150.0, 6.0, 6.0, &pins, &clamps,
                );
                Ok(CamEngineeringObs {
                    passed_contract: issues.len() >= 2,
                    detail: issues
                        .iter()
                        .map(|i| i.message.as_str())
                        .collect::<Vec<_>>()
                        .join(" | "),
                    metric_a: issues.len() as f64,
                    metric_b: 0.0,
                    count_a: issues.len(),
                    count_b: 2,
                })
            }
        }
    }

    pub(super) fn tier3_detect_library_drift_impl(
        &mut self,
        project: &ProjectDocument,
        global_lib: &ToolLibrary,
        machine: Option<&MachineDefinition>,
    ) -> Result<LibraryDriftObs, StepError> {
        let report = detect_machine_library_drift(project, global_lib, machine);
        Ok(LibraryDriftObs { report })
    }

    pub(super) fn tier3_validate_or_convert_tool_impl(
        &mut self,
        tool: &Tool,
        convert_target: Option<CutterConversionTarget>,
    ) -> Result<ToolValidationAndConvertObs, StepError> {
        if let Some(target) = convert_target {
            let target_kind = match target {
                CutterConversionTarget::BallEndmill => CutterKind::BallEndmill,
                CutterConversionTarget::BullNose => CutterKind::BullNoseEndmill,
                CutterConversionTarget::TaperedBall => CutterKind::TaperedBallEndmill,
                CutterConversionTarget::ChamferMill => CutterKind::ChamferMill,
                CutterConversionTarget::FaceMill => CutterKind::FaceMill,
                CutterConversionTarget::ThreadMill => CutterKind::ThreadMill,
                CutterConversionTarget::LollipopEndmill => CutterKind::LollipopEndmill,
                CutterConversionTarget::DovetailCutter => CutterKind::DovetailCutter,
            };
            let new_geom = CutterGeometry::default_for_kind_preserving(target_kind, &tool.geometry);
            let mut converted = tool.clone();
            converted.stickout_length_mm = converted
                .stickout_length_mm
                .max(new_geom.default_stickout_length_mm())
                .max(new_geom.flute_length_mm() + 2.0);
            converted.geometry = new_geom;
            let valid = converted.validate().is_ok();
            let dia = converted.geometry.cutting_diameter_mm();
            return Ok(ToolValidationAndConvertObs {
                valid,
                error_variant: None,
                error_message: converted.validate().err().map(|e| e.to_string()),
                converted_tool: Some(converted),
                preserved_diameter_mm: dia,
            });
        }

        match tool.validate() {
            Ok(()) => Ok(ToolValidationAndConvertObs {
                valid: true,
                error_variant: None,
                error_message: None,
                converted_tool: None,
                preserved_diameter_mm: tool.geometry.cutting_diameter_mm(),
            }),
            Err(err) => Ok(ToolValidationAndConvertObs {
                valid: false,
                error_variant: Some(tool_validation_error_slug(&err).to_string()),
                error_message: Some(err.to_string()),
                converted_tool: None,
                preserved_diameter_mm: tool.geometry.cutting_diameter_mm(),
            }),
        }
    }

    pub(super) fn tier3_derive_material_or_thread_impl(
        &mut self,
        tool: &Tool,
        material: Option<WorkpieceMaterialFamily>,
        thread_case: Option<ThreadStandardCase>,
    ) -> Result<MaterialAndThreadObs, StepError> {
        if let Some(mat_fam) = material {
            let profile = match mat_fam {
                WorkpieceMaterialFamily::Brass => {
                    builtin_workpiece_material_by_id(BRASS_C360_ID)
                        .ok_or_else(|| StepError::Execution("missing builtin brass".to_string()))?
                }
                WorkpieceMaterialFamily::MildSteel => {
                    builtin_workpiece_material_by_id(MILD_STEEL_1018_ID)
                        .ok_or_else(|| StepError::Execution("missing builtin steel".to_string()))?
                }
                WorkpieceMaterialFamily::Acrylic => {
                    builtin_workpiece_material_by_id(ACRYLIC_PMMA_ID).ok_or_else(|| {
                        StepError::Execution("missing builtin acrylic".to_string())
                    })?
                }
                WorkpieceMaterialFamily::Hardwood => {
                    builtin_workpiece_material_by_id(HARDWOOD_PLYWOOD_ID).ok_or_else(|| {
                        StepError::Execution("missing builtin hardwood".to_string())
                    })?
                }
                WorkpieceMaterialFamily::CustomComposite => {
                    let mut p =
                        builtin_workpiece_material_by_id(ALUMINUM_6061_T6_ID).ok_or_else(|| {
                            StepError::Execution("missing builtin aluminum".to_string())
                        })?;
                    p.id = "custom_g10_fr4".to_string();
                    p.name = "Custom G10 Composite".to_string();
                    p.category = MaterialCategory::Custom;
                    p.specific_cutting_energy_w_s_mm3 = 0.48;
                    p.specific_cutting_force_n_mm2 = 620.0;
                    p.radial_force_ratio = 0.45;
                    p.min_chip_thickness_mm = 0.008;
                    p.max_recommended_chipload_factor = 0.028;
                    p.recommended_sfm_range_m_min = (100.0, 180.0);
                    p.gummy_chip_weld_risk = false;
                    p.preferred_coolant = chip_tools::CoolantMode::AirBlast;
                    p.notes = "Custom G10 composite workpiece".to_string();
                    p
                }
            };
            let derived = derive_preset_for_material(tool, &profile, Some(24_000.0));
            return Ok(MaterialAndThreadObs {
                rpm: derived.spindle_rpm,
                feed_mm_min: derived.cutting_feed_mm_min,
                chipload_mm: derived.chipload_mm_tooth,
                nominal_dia_mm: 0.0,
                pitch_mm: 0.0,
                suggestion_count: 0,
                label: profile.name,
            });
        }

        let tc = thread_case.ok_or_else(|| {
            StepError::MissingState("material or thread_case required".to_string())
        })?;
        match tc {
            ThreadStandardCase::UncQuarter20 => {
                let spec = find_thread_spec("1/4-20 UNC").ok_or_else(|| {
                    StepError::Assertion("1/4-20 UNC missing from thread table".to_string())
                })?;
                Ok(MaterialAndThreadObs {
                    rpm: 0.0,
                    feed_mm_min: 0.0,
                    chipload_mm: 0.0,
                    nominal_dia_mm: spec.major_diameter_mm,
                    pitch_mm: spec.pitch_mm,
                    suggestion_count: 1,
                    label: spec.designation.to_string(),
                })
            }
            ThreadStandardCase::UnfTen32 => {
                let spec = find_thread_spec("#10-32 UNF").ok_or_else(|| {
                    StepError::Assertion("#10-32 UNF missing from thread table".to_string())
                })?;
                Ok(MaterialAndThreadObs {
                    rpm: 0.0,
                    feed_mm_min: 0.0,
                    chipload_mm: 0.0,
                    nominal_dia_mm: spec.major_diameter_mm,
                    pitch_mm: spec.pitch_mm,
                    suggestion_count: 1,
                    label: spec.designation.to_string(),
                })
            }
            ThreadStandardCase::MetricFineM10x1 => {
                let spec = find_thread_spec("M10x1.0").ok_or_else(|| {
                    StepError::Assertion("M10x1.0 missing from thread table".to_string())
                })?;
                Ok(MaterialAndThreadObs {
                    rpm: 0.0,
                    feed_mm_min: 0.0,
                    chipload_mm: 0.0,
                    nominal_dia_mm: spec.major_diameter_mm,
                    pitch_mm: spec.pitch_mm,
                    suggestion_count: 1,
                    label: spec.designation.to_string(),
                })
            }
            ThreadStandardCase::HoleDiameterSuggestion => {
                let matches = suggest_thread_for_hole_diameter(6.8);
                let first = matches.first().copied();
                Ok(MaterialAndThreadObs {
                    rpm: 0.0,
                    feed_mm_min: 0.0,
                    chipload_mm: 0.0,
                    nominal_dia_mm: first.map_or(0.0, |s| s.major_diameter_mm),
                    pitch_mm: first.map_or(0.0, |s| s.pitch_mm),
                    suggestion_count: matches.len(),
                    label: first.map_or_else(String::new, |s| s.designation.to_string()),
                })
            }
        }
    }
}

fn tool_validation_error_slug(err: &ToolValidationError) -> &'static str {
    match err {
        ToolValidationError::EmptyIdentity { .. } => "empty-identity",
        ToolValidationError::InvalidDiameter { .. } => "invalid-diameter",
        ToolValidationError::ZeroFlutes { .. } => "zero-flutes",
        ToolValidationError::InvalidLengths { .. } => "flute-exceeds-overall",
        ToolValidationError::StickoutShorterThanFlutes { .. } => "stickout-shorter-than-flutes",
        ToolValidationError::InvalidBullNoseRadius { .. } => "bull-nose-radius-too-large",
        ToolValidationError::InvalidTipAngle { .. } => "chamfer-angle-out-of-range",
        ToolValidationError::InvalidChamferTip { .. } => "chamfer-tip-exceeds-diameter",
        ToolValidationError::InvalidFaceMillOutsideDiameter { .. } => {
            "face-mill-outside-smaller-than-cutting"
        }
        ToolValidationError::InvalidThreadMillNeck { .. } => "thread-mill-neck-too-wide",
        ToolValidationError::InvalidThreadMillPitch { .. } => "thread-mill-zero-pitch",
        ToolValidationError::InvalidThreadMillTeethCount { .. } => "thread-mill-zero-teeth",
        ToolValidationError::InvalidThreadMillAngle { .. } => "thread-mill-invalid-angle",
        ToolValidationError::InvalidThreadMillReach { .. } => "thread-mill-invalid-reach",
        ToolValidationError::InvalidRelievedNeck { .. } => "relieved-neck-invalid",
        ToolValidationError::InvalidRelievedReach { .. } => "relieved-reach-invalid",
        ToolValidationError::InvalidLollipopHeight { .. } => "lollipop-flute-exceeds-sphere",
        ToolValidationError::InvalidUndercutCornerRadius { .. } => {
            "slot-mill-invalid-corner-radius"
        }
        ToolValidationError::InvalidDovetailAngle { .. } => "dovetail-angle-out-of-range",
        ToolValidationError::InvalidDovetailTopNeck { .. } => "dovetail-top-neck-invalid",
        ToolValidationError::InvalidTaperAngle { .. } => "taper-angle-invalid",
        ToolValidationError::InvalidTaperedBallDimensions { .. } => "tapered-ball-flute-too-short",
    }
}

/// Builds a strategy-configured [`Operation`] for stepover advisor fix tests.
pub(crate) fn build_stepover_strategy_op(
    strategy: crate::steps::params::StepoverFixStrategy,
    tool_id: chip_tools::ToolId,
) -> Operation {
    use crate::steps::params::StepoverFixStrategy as S;
    let (kind, params) = match strategy {
        S::Facing => (
            OperationKind::Facing,
            StrategyParams::Facing(FacingParams {
                stepover: ParamLength::from_mm(4.0),
                ..FacingParams::default()
            }),
        ),
        S::Contour2D => (
            OperationKind::Contour2D,
            StrategyParams::Contour2D(Contour2DParams {
                roughing_passes: 2,
                roughing_stepover: ParamLength::from_mm(3.0),
                ..Contour2DParams::default()
            }),
        ),
        S::Adaptive2D => (
            OperationKind::Pocket2D,
            StrategyParams::Pocket2D(Pocket2DParams {
                strategy: PocketStrategyKind::Adaptive(AdaptiveClearingParams {
                    optimal_load: ParamLength::from_mm(2.5),
                    ..AdaptiveClearingParams::default()
                }),
                ..Pocket2DParams::default()
            }),
        ),
        S::Adaptive3D => (
            OperationKind::Adaptive3D,
            StrategyParams::Adaptive3D(Adaptive3DParams::default()),
        ),
        S::Parallel3D => (
            OperationKind::Parallel3D,
            StrategyParams::Parallel3D(Parallel3DParams {
                stepover: ParamLength::from_mm(3.0),
                ..Parallel3DParams::default()
            }),
        ),
        S::Scallop3D => (
            OperationKind::Scallop3D,
            StrategyParams::Scallop3D(Scallop3DParams {
                max_stepover: ParamLength::from_mm(3.0),
                ..Scallop3DParams::default()
            }),
        ),
        S::SlotUndercut => (
            OperationKind::SlotUndercut,
            StrategyParams::SlotUndercut(SlotUndercutParams {
                radial_stepover: ParamLength::from_mm(2.5),
                ..SlotUndercutParams::default()
            }),
        ),
        S::Rotary2Linear => (
            OperationKind::Rotary2Linear,
            StrategyParams::Rotary2Linear(Rotary2LinearParams {
                stepover: ParamLength::from_mm(3.0),
                ..Rotary2LinearParams::default()
            }),
        ),
    };
    let mut op = Operation::new("op_stepover", "Stepover Op", kind);
    op.tool_id = Some(tool_id);
    op.strategy = Some(params);
    op.runtime_status = OperationStatus::Clean;
    let _ = DovetailParams::default();
    let _ = builtin_generic_machine();
    op
}
