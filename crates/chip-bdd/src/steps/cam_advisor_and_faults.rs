//! BDD step bindings and read-only verifiers for `behavior/cam/advisor_fixes_and_strategy_faults.feature`.

use chip_cad::CadDocument;
use chip_cam::{
    Contour2DParams, Deburr3DParams, DovetailMode, DovetailParams, DrillBoreParams, EntryStrategy,
    FacingCutMode, FacingParams, HeightReference, HeightSpec, HoleMachiningMode,
    MachinabilityCheckKind, MachinabilityFix, Operation, OperationKind, Parallel3DParams,
    ParallelCutDirection, Pocket2DParams, PocketStrategyKind, Rotary2LinearParams,
    RotaryAxialBoundaryConfig, RotaryDriveMode, Setup, SlotUndercutMode, SlotUndercutParams,
    StockAxis, StockConfig, StrategyParams, ThreadFormKind, ThreadHandedness, ThreadMillParams,
    Undercut3DParams, Waterline3DParams, WorkOffsetSlot,
};
use chip_fixtures::{build_parametric_plate_step, sample_sculpted_dome_stl_bytes};
use chip_machines::builtin_carvera_air_machine;
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, ParamLength};
use chip_project::ProjectDocument;
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CutterGeometry, CutterKind, ProjectMaterialSelection,
    Tool, ToolId,
};

use crate::{
    builders::{
        project::fixed_box_stock,
        tools::{ball_endmill, flat_endmill, twist_drill},
    },
    driver::{
        DriverSimSetupRequest, in_process::tier3_cam_project_tools::build_stepover_strategy_op,
        measurement_queries_types::DriverQueryEnv, tier3_types::*,
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::{load_step_doc, run_setup_toolpath_generation, sketch_layer_all},
        params::{
            AdvisorFixKind, CamFeedRotaryStockMode, ExtendedStrategyMode, StepoverFixStrategy,
            StrategyRotaryValidationFault, UndercutValidationFault,
        },
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // 1. Six missing Machinability Advisor auto-fixes
    reg.given_param(
        "a machinability advisor test case configured for {fix:AdvisorFixKind}",
        given_advisor_fix_case,
    );
    reg.when_param(
        "I apply the {fix:AdvisorFixKind} Machinability Advisor fix to the operation",
        when_apply_advisor_fix,
    );
    reg.then_param(
        "the {fix:AdvisorFixKind} Machinability Advisor fix updates the operation parameter",
        |world, fix: AdvisorFixKind| {
            let obs = require_state!(world.tier3.advisor_fix_obs.as_ref());
            verify_advisor_fix_param_updated(obs, fix)
        },
    );
    reg.then_param(
        "the targeted {fix:AdvisorFixKind} advisory is resolved",
        |world, fix: AdvisorFixKind| {
            let obs = require_state!(world.tier3.advisor_fix_obs.as_ref());
            verify_advisor_fix_advisory_resolved(obs, fix)
        },
    );

    // 2. Stepover fix across 8 strategy kinds
    reg.given_param(
        "a {strategy:StepoverFixStrategy} operation prepared for a stepover advisor fix",
        given_stepover_strategy_op,
    );
    reg.when_param(
        "I apply a reduced stepover Machinability Advisor fix to the {strategy:StepoverFixStrategy} operation",
        when_apply_stepover_fix_on_strategy,
    );
    reg.then_param(
        "the {strategy:StepoverFixStrategy} operation records the reduced stepover parameter",
        |world, _strategy: StepoverFixStrategy| {
            let obs = require_state!(world.tier3.advisor_fix_obs.as_ref());
            verify_stepover_strategy_updated(obs)
        },
    );
    reg.then_param(
        "the {strategy:StepoverFixStrategy} operation is marked dirty for regeneration",
        |world, _strategy: StepoverFixStrategy| {
            let obs = require_state!(world.tier3.advisor_fix_obs.as_ref());
            verify_op_marked_dirty_after_fix(obs)
        },
    );

    // 3. Pure twist-drill & HSS vs Carbide substrate physics
    reg.given(
        "a pure twist-drill drilling operation configured for machinability analysis",
        given_pure_drill_machinability_case,
    );
    reg.when(
        "I run the Machinability Advisor on the drill setup",
        when_run_drill_machinability,
    );
    reg.then(
        "the drill machinability report records axial cutting power and zero radial deflection hazards",
        then_slot!(tier3.drill_obs => verify_pure_drill_machinability),
    );
    reg.given(
        "a cantilevered endmill cutting case prepared for flute-count physics comparison",
        given_substrate_comparison_case,
    );
    reg.when(
        "I compare single-flute and four-flute cutting physics on the operation",
        when_compare_substrates,
    );
    reg.then(
        "the single-flute cutter reports higher tip deflection than the four-flute cutter",
        then_slot!(tier3.substrate_obs => verify_hss_higher_deflection),
    );
    reg.then(
        "the single-flute cutter reports a lower bending safety factor than the four-flute cutter",
        then_slot!(tier3.substrate_obs => verify_hss_lower_safety_factor),
    );

    // 4. Single-fault undercut / deburr / depth / rotary validation matrices
    reg.given_param(
        "a single-fault undercut or deburr operation configured with {fault:UndercutValidationFault}",
        given_undercut_validation_fault,
    );
    reg.when(
        "I validate the single-fault strategy project",
        when_validate_single_fault_strategy,
    );
    reg.then_param(
        "single-fault strategy validation flags {fault:UndercutValidationFault}",
        |world, fault: UndercutValidationFault| {
            let obs = require_state!(world.tier3.validation_obs.as_ref());
            verify_undercut_validation_fault(obs, fault)
        },
    );
    reg.given_param(
        "a single-fault depth or rotary strategy operation configured with {fault:StrategyRotaryValidationFault}",
        given_depth_rotary_validation_fault,
    );
    reg.when(
        "I validate the single-fault depth or rotary strategy project",
        when_validate_single_fault_strategy,
    );
    reg.then_param(
        "single-fault depth or rotary strategy validation flags {fault:StrategyRotaryValidationFault}",
        |world, fault: StrategyRotaryValidationFault| {
            let obs = require_state!(world.tier3.validation_obs.as_ref());
            verify_depth_rotary_validation_fault(obs, fault)
        },
    );

    // 5. Extended 2.5D & 3D strategy modes
    reg.given_param(
        "an extended CAM strategy setup configured for {mode:ExtendedStrategyMode}",
        given_extended_strategy_setup,
    );
    reg.when(
        "I generate toolpaths for the extended strategy setup",
        when_generate_and_sim_extended_strategy,
    );
    reg.then_param(
        "the extended strategy toolpath for {mode:ExtendedStrategyMode} satisfies its geometric pass contract",
        |world, mode: ExtendedStrategyMode| {
            let obs = require_state!(world.tier3.extended_strategy_obs.as_ref());
            verify_extended_strategy_passes(obs, mode)
        },
    );
    reg.then_param(
        "stock verification for the extended strategy {mode:ExtendedStrategyMode} reports zero rapid crashes",
        |world, _mode: ExtendedStrategyMode| {
            let obs = require_state!(world.tier3.extended_strategy_obs.as_ref());
            verify_extended_strategy_zero_crashes(obs)
        },
    );

    // 6. CAM engineering modes (feed-opt, rotary LH CW, stock mode conversions, fixture plate grid/slots)
    reg.given_param(
        "a CAM engineering setup configured for {mode:CamFeedRotaryStockMode}",
        |world, mode: CamFeedRotaryStockMode| {
            world.tier3.cam_engineering_mode = Some(mode);
            Ok(())
        },
    );
    reg.when_param(
        "I execute the CAM engineering evaluation for {mode:CamFeedRotaryStockMode}",
        |world, mode: CamFeedRotaryStockMode| {
            let obs = world.driver.tier3_run_cam_engineering(mode)?;
            world.mark_driver_exercised();
            world.tier3.cam_engineering_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the CAM engineering outcome for {mode:CamFeedRotaryStockMode} satisfies its behavioral contract",
        |world, mode: CamFeedRotaryStockMode| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_cam_engineering_outcome(obs, mode)
        },
    );
}

// ── Given Builders ───────────────────────────────────────────────────────────────────────────────

fn build_specialty_tool(id: &str, num: u32, geometry: CutterGeometry, stickout: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: num,
        length_offset_number: num,
        diameter_offset_number: num,
        name: format!("Tool {id}"),
        vendor: None,
        product_id: None,
        native_unit: chip_math::DisplayUnit::Millimeter,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Disabled,
        stickout_length_mm: stickout,
        geometry,
        presets: Vec::new(),
    }
}

fn given_advisor_fix_case(world: &mut BddWorld, fix: AdvisorFixKind) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let setup_id = world.require_project()?.setups[setup_idx].id.clone();
    let machine = builtin_carvera_air_machine();

    let (tool, op, sketch_opt, payload) = match fix {
        AdvisorFixKind::SetStepover => {
            let tool = flat_endmill("t_adv_ae", 1, 6.0).stickout(24.0).build();
            let mut op = Operation::new("op_adv_ae", "Face Stepover", OperationKind::Facing);
            op.tool_id = Some(tool.id.clone());
            op.strategy = Some(StrategyParams::Facing(FacingParams {
                stepover: ParamLength::from_mm(5.0),
                ..FacingParams::default()
            }));
            (
                tool,
                op,
                None,
                MachinabilityFix::SetStepover { stepover_mm: 2.0 },
            )
        }
        AdvisorFixKind::SetCuttingFeed => {
            // Very slow feed -> triggers ThinChipRubbingWeld suggesting SetCuttingFeed
            let tool = flat_endmill("t_adv_vf", 1, 6.0).stickout(24.0).build();
            let mut op = Operation::new("op_adv_vf", "Rubbing Pocket", OperationKind::Pocket2D);
            op.tool_id = Some(tool.id.clone());
            op.feed_overrides.spindle_rpm = Some(18_000.0);
            op.feed_overrides.cutting_feed_mm_min = Some(40.0);
            op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
                stepover: ParamLength::from_mm(1.5),
                ..Pocket2DParams::default()
            }));
            (
                tool,
                op,
                None,
                MachinabilityFix::SetCuttingFeed { feed_mm_min: 900.0 },
            )
        }
        AdvisorFixKind::SetRampFeed => {
            // Deep helical bore with finish_pass = false and aggressive ramp -> ToolDeflectionSnap suggesting SetRampFeed
            let tool = flat_endmill("t_adv_ramp", 1, 3.175)
                .flute_length(18.0)
                .stickout(28.0)
                .flutes(1)
                .build();
            let mut sk = SketchLayer::new("sk_adv_ramp", "Bore", &setup_id);
            sk.entities.push(SketchEntityEntry {
                id: "hole_r".to_string(),
                name: "Bore".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(5.0),
                ),
            });
            sk.rebuild_regions(None);
            let mut op = Operation::new("op_adv_ramp", "Aggressive Bore", OperationKind::DrillBore);
            op.tool_id = Some(tool.id.clone());
            op.selections.push(sketch_layer_all("sk_adv_ramp"));
            op.feed_overrides.spindle_rpm = Some(12_000.0);
            op.feed_overrides.ramp_feed_mm_min = Some(950.0);
            op.feed_overrides.cutting_feed_mm_min = Some(950.0);
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
            op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
                mode: HoleMachiningMode::HelicalBore,
                bore_finish_pass: false,
                bore_inner_arc_feed_comp: true,
                bore_pitch_per_rev: Some(ParamLength::from_mm(2.2)),
                ..DrillBoreParams::default()
            }));
            (
                tool,
                op,
                Some(sk),
                MachinabilityFix::SetRampFeed { feed_mm_min: 350.0 },
            )
        }
        AdvisorFixKind::SetPlungeFeed => {
            // Facing with pass_extension > 0.5*D and Plunge entry + slow plunge -> SlowOpenAirPlunge suggesting SetPlungeFeed
            let tool = flat_endmill("t_adv_plunge", 1, 6.0).stickout(22.0).build();
            let mut op = Operation::new("op_adv_plunge", "Slow Plunge Face", OperationKind::Facing);
            op.tool_id = Some(tool.id.clone());
            op.linking.entry_mode = EntryStrategy::Plunge;
            op.feed_overrides.spindle_rpm = Some(12_000.0);
            op.feed_overrides.cutting_feed_mm_min = Some(1_200.0);
            op.feed_overrides.plunge_feed_mm_min = Some(100.0);
            op.strategy = Some(StrategyParams::Facing(FacingParams {
                pass_extension: ParamLength::from_mm(6.0),
                stepover: ParamLength::from_mm(2.5),
                ..FacingParams::default()
            }));
            (
                tool,
                op,
                None,
                MachinabilityFix::SetPlungeFeed { feed_mm_min: 600.0 },
            )
        }
        AdvisorFixKind::DisableDeepBoreFinishPass => {
            let tool = flat_endmill("t_adv_dbf", 1, 3.175)
                .flute_length(18.0)
                .stickout(26.0)
                .flutes(1)
                .build();
            let mut sk = SketchLayer::new("sk_adv_dbf", "Deep Bore", &setup_id);
            sk.entities.push(SketchEntityEntry {
                id: "hole_d".to_string(),
                name: "Deep Bore".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(6.0),
                ),
            });
            sk.rebuild_regions(None);
            let mut op = Operation::new("op_adv_dbf", "Deep Finish Bore", OperationKind::DrillBore);
            op.tool_id = Some(tool.id.clone());
            op.selections.push(sketch_layer_all("sk_adv_dbf"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -16.0);
            op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
                mode: HoleMachiningMode::HelicalBore,
                bore_finish_pass: true,
                bore_finish_stepover: ParamLength::from_mm(0.15),
                bore_inner_arc_feed_comp: true,
                bore_chip_clear_depth: Some(ParamLength::from_mm(6.0)),
                ..DrillBoreParams::default()
            }));
            (
                tool,
                op,
                Some(sk),
                MachinabilityFix::DisableDeepBoreFinishPass,
            )
        }
        AdvisorFixKind::EnableBorePeckRetract => {
            let tool = flat_endmill("t_adv_peck", 1, 4.0)
                .flute_length(22.0)
                .stickout(28.0)
                .build();
            let mut sk = SketchLayer::new("sk_adv_peck", "Deep Chip Bore", &setup_id);
            sk.entities.push(SketchEntityEntry {
                id: "hole_p".to_string(),
                name: "Chip Bore".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(6.0),
                ),
            });
            sk.rebuild_regions(None);
            let mut op = Operation::new("op_adv_peck", "Deep Chip Bore", OperationKind::DrillBore);
            op.tool_id = Some(tool.id.clone());
            op.selections.push(sketch_layer_all("sk_adv_peck"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -20.0);
            op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
                mode: HoleMachiningMode::HelicalBore,
                bore_finish_pass: false,
                bore_inner_arc_feed_comp: true,
                bore_chip_clear_depth: None,
                ..DrillBoreParams::default()
            }));
            (
                tool,
                op,
                Some(sk),
                MachinabilityFix::EnableBorePeckRetract {
                    clear_depth_mm: 8.0,
                },
            )
        }
    };

    let mut project = world.edit_project_doc()?;
    project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    project.ensure_tool_embedded(&tool);
    if let Some(sk) = sketch_opt {
        project.sketches.push(sk);
    }
    project.setups[setup_idx].operations.clear();
    project.setups[setup_idx].operations.push(op);
    drop(project);
    world.cursor.active_setup_idx = Some(setup_idx);
    world.cursor.active_op_idx = Some(0);
    world.tier3.advisor_fix_kind = Some(fix);
    world.tier3.advisor_fix_payload = Some(payload);
    world.tier3.advisor_machine = Some(machine);
    Ok(())
}

fn given_stepover_strategy_op(
    world: &mut BddWorld,
    strategy: StepoverFixStrategy,
) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let tool = flat_endmill("t_so_strat", 1, 6.0).stickout(24.0).build();
    let op = build_stepover_strategy_op(strategy, tool.id.clone());
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    project.setups[setup_idx].operations.clear();
    project.setups[setup_idx].operations.push(op);
    drop(project);
    world.cursor.active_setup_idx = Some(setup_idx);
    world.cursor.active_op_idx = Some(0);
    world.tier3.stepover_strategy = Some(strategy);
    world.tier3.advisor_machine = Some(builtin_carvera_air_machine());
    Ok(())
}

fn given_pure_drill_machinability_case(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let tool = twist_drill("t_pure_drill", 1, 5.0).build();
    let mut op = Operation::new("op_pure_drill", "Pure Drill", OperationKind::DrillBore);
    op.tool_id = Some(tool.id.clone());
    op.feed_overrides.spindle_rpm = Some(4_000.0);
    op.feed_overrides.plunge_feed_mm_min = Some(180.0);
    op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
        mode: HoleMachiningMode::Drill,
        ..DrillBoreParams::default()
    }));
    let mut project = world.edit_project_doc()?;
    project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    project.ensure_tool_embedded(&tool);
    project.setups[setup_idx].operations.clear();
    project.setups[setup_idx].operations.push(op);
    drop(project);
    world.cursor.active_setup_idx = Some(setup_idx);
    world.cursor.active_op_idx = Some(0);
    world.tier3.advisor_machine = Some(builtin_carvera_air_machine());
    Ok(())
}

fn given_substrate_comparison_case(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let tool = flat_endmill("t_sub_cmp", 1, 4.0)
        .flute_length(16.0)
        .stickout(28.0)
        .flutes(2)
        .build();
    let mut op = Operation::new("op_sub_cmp", "Substrate Op", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.feed_overrides.spindle_rpm = Some(14_000.0);
    op.feed_overrides.cutting_feed_mm_min = Some(800.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(3.0);
    let mut project = world.edit_project_doc()?;
    project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    project.ensure_tool_embedded(&tool);
    project.setups[setup_idx].operations.clear();
    project.setups[setup_idx].operations.push(op);
    drop(project);
    world.cursor.active_setup_idx = Some(setup_idx);
    world.cursor.active_op_idx = Some(0);
    world.tier3.advisor_machine = Some(builtin_carvera_air_machine());
    Ok(())
}

fn given_undercut_validation_fault(
    world: &mut BddWorld,
    fault: UndercutValidationFault,
) -> Result<(), StepError> {
    let step =
        build_parametric_plate_step("fault_plate.step", [50.0, 40.0, 15.0], 0.0, &[], &[], false)
            .map_err(|e| StepError::Execution(format!("build plate STEP: {e}")))?;
    let cad = load_step_doc("fault_plate.step", step.as_bytes())?;
    let mut project = ProjectDocument::new("Undercut Fault Project");
    project.setups.clear();
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(60.0, 50.0, 15.0, 0.0);

    let (tool, op) = match fault {
        UndercutValidationFault::DeburrZeroWidth => {
            let t = build_specialty_tool(
                "t_chamf",
                1,
                CutterGeometry::default_for_kind(CutterKind::ChamferMill, 6.0),
                24.0,
            );
            let mut op = Operation::new("op_f", "Deburr", OperationKind::Deburr3D);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
                chamfer_width: ParamLength::from_mm(0.0),
                ..Deburr3DParams::default()
            }));
            (t, op)
        }
        UndercutValidationFault::DeburrUndersideNonLollipop => {
            let t = build_specialty_tool(
                "t_chamf2",
                1,
                CutterGeometry::default_for_kind(CutterKind::ChamferMill, 6.0),
                24.0,
            );
            let mut op = Operation::new("op_f", "Deburr Underside", OperationKind::Deburr3D);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
                allow_underside_back_chamfer: true,
                ..Deburr3DParams::default()
            }));
            (t, op)
        }
        UndercutValidationFault::DeburrChamferSpanExceeded => {
            let t = build_specialty_tool(
                "t_chamf3",
                1,
                CutterGeometry::ChamferMill {
                    diameter_mm: 4.0,
                    tip_diameter_mm: 1.0,
                    included_angle_deg: 90.0,
                    flute_length_mm: 4.0,
                    overall_length_mm: 40.0,
                    shank_diameter_mm: 4.0,
                    flutes: 2,
                },
                20.0,
            );
            let mut op = Operation::new("op_f", "Deburr Span", OperationKind::Deburr3D);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
                chamfer_width: ParamLength::from_mm(2.5),
                tip_offset: ParamLength::from_mm(1.0),
                ..Deburr3DParams::default()
            }));
            (t, op)
        }
        UndercutValidationFault::SlotOversizedDiameter => {
            let t = build_specialty_tool(
                "t_slot",
                1,
                CutterGeometry::default_for_kind(CutterKind::SlotMill, 12.0),
                32.0,
            );
            let mut op = Operation::new("op_f", "Oversized Slot", OperationKind::SlotUndercut);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
                slot_width: ParamLength::from_mm(8.0),
                ..SlotUndercutParams::default()
            }));
            (t, op)
        }
        UndercutValidationFault::SlotNeckCollidesThroat => {
            let t = build_specialty_tool(
                "t_slot_n",
                1,
                CutterGeometry::SlotMill {
                    diameter_mm: 12.0,
                    cutting_thickness_mm: 3.0,
                    corner_radius_mm: 0.0,
                    neck_diameter_mm: 8.0,
                    neck_length_mm: 20.0,
                    overall_length_mm: 55.0,
                    shank_diameter_mm: 8.0,
                    flutes: 4,
                },
                32.0,
            );
            let mut op = Operation::new("op_f", "Neck Throat Slot", OperationKind::SlotUndercut);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
                mode: SlotUndercutMode::TSlot,
                slot_width: ParamLength::from_mm(16.0),
                throat_width: ParamLength::from_mm(7.0),
                slot_height: ParamLength::from_mm(5.0),
                ..SlotUndercutParams::default()
            }));
            (t, op)
        }
        UndercutValidationFault::SlotFlatEndmillTslot => {
            let t = flat_endmill("t_flat_slot", 1, 6.0).stickout(28.0).build();
            let mut op = Operation::new("op_f", "Flat TSlot", OperationKind::SlotUndercut);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
                mode: SlotUndercutMode::TSlot,
                slot_width: ParamLength::from_mm(12.0),
                throat_width: ParamLength::from_mm(8.0),
                ..SlotUndercutParams::default()
            }));
            (t, op)
        }
        UndercutValidationFault::DovetailAngleMismatch => {
            let t = build_specialty_tool(
                "t_dove",
                1,
                CutterGeometry::default_for_kind(CutterKind::DovetailCutter, 12.0),
                32.0,
            );
            let mut op = Operation::new("op_f", "Dove Angle", OperationKind::Dovetail);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                side_angle_deg: 45.0,
                ..DovetailParams::default()
            }));
            (t, op)
        }
        UndercutValidationFault::DovetailShallowCutHeight => {
            let t = build_specialty_tool(
                "t_dove_h",
                1,
                CutterGeometry::DovetailCutter {
                    diameter_mm: 12.0,
                    side_angle_deg: 60.0,
                    cutting_height_mm: 4.0,
                    corner_radius_mm: 0.0,
                    neck_diameter_mm: 6.0,
                    neck_length_mm: 18.0,
                    overall_length_mm: 55.0,
                    shank_diameter_mm: 8.0,
                    flutes: 4,
                },
                32.0,
            );
            let mut op = Operation::new("op_f", "Dove Depth", OperationKind::Dovetail);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                side_angle_deg: 60.0,
                dovetail_depth: ParamLength::from_mm(8.0),
                ..DovetailParams::default()
            }));
            (t, op)
        }
    };

    project.models.push(chip_project::ModelEntry {
        id: "m_fault".to_string(),
        path: "fault_plate.step".to_string(),
        sha256: String::new(),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    project.tools.push(tool);
    setup.operations.push(op);
    project.setups.push(setup);
    world.install_project(project);
    world.cad_doc = Some(cad);
    world.set_primary_model_bytes("fault_plate.step", step.into_bytes());
    world.tier3.undercut_fault = Some(fault);
    world.tier3.depth_rotary_fault = None;
    Ok(())
}

fn given_depth_rotary_validation_fault(
    world: &mut BddWorld,
    fault: StrategyRotaryValidationFault,
) -> Result<(), StepError> {
    let step = build_parametric_plate_step(
        "fault_dr_plate.step",
        [50.0, 40.0, 20.0],
        0.0,
        &[],
        &[],
        false,
    )
    .map_err(|e| StepError::Execution(format!("build plate STEP: {e}")))?;
    let cad = load_step_doc("fault_dr_plate.step", step.as_bytes())?;
    let mut project = ProjectDocument::new("Depth Rotary Fault Project");
    project.setups.clear();
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(60.0, 50.0, 20.0, 0.0);

    let (tool, op) = match fault {
        StrategyRotaryValidationFault::DovetailNeckExceedsThroat => {
            let t = build_specialty_tool(
                "t_dove_n",
                1,
                CutterGeometry::DovetailCutter {
                    diameter_mm: 12.0,
                    side_angle_deg: 60.0,
                    cutting_height_mm: 5.0,
                    corner_radius_mm: 0.0,
                    neck_diameter_mm: 6.0,
                    neck_length_mm: 18.0,
                    overall_length_mm: 55.0,
                    shank_diameter_mm: 8.0,
                    flutes: 4,
                },
                32.0,
            );
            let mut op = Operation::new("op_f", "Dove Neck", OperationKind::Dovetail);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                mode: DovetailMode::InternalSlot,
                side_angle_deg: 60.0,
                dovetail_depth: ParamLength::from_mm(4.0),
                top_throat_width: ParamLength::from_mm(5.0),
                ..DovetailParams::default()
            }));
            (t, op)
        }
        StrategyRotaryValidationFault::DovetailUpperFlankExceedsThroat => {
            let t = build_specialty_tool(
                "t_dove_uf",
                1,
                CutterGeometry::DovetailCutter {
                    diameter_mm: 14.0,
                    side_angle_deg: 60.0,
                    cutting_height_mm: 5.0,
                    corner_radius_mm: 0.0,
                    neck_diameter_mm: 5.0,
                    neck_length_mm: 18.0,
                    overall_length_mm: 55.0,
                    shank_diameter_mm: 8.0,
                    flutes: 4,
                },
                32.0,
            );
            let mut op = Operation::new("op_f", "Dove Upper Flank", OperationKind::Dovetail);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                mode: DovetailMode::InternalSlot,
                side_angle_deg: 60.0,
                dovetail_depth: ParamLength::from_mm(2.0),
                top_throat_width: ParamLength::from_mm(7.0),
                ..DovetailParams::default()
            }));
            (t, op)
        }
        StrategyRotaryValidationFault::Undercut3DZeroStepdown => {
            let t = build_specialty_tool(
                "t_lol",
                1,
                CutterGeometry::default_for_kind(CutterKind::LollipopEndmill, 6.0),
                28.0,
            );
            let mut op = Operation::new("op_f", "UC3D Step", OperationKind::Undercut3D);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
                use_cusp_height: false,
                z_stepdown: ParamLength::from_mm(0.0),
                ..Undercut3DParams::default()
            }));
            (t, op)
        }
        StrategyRotaryValidationFault::Undercut3DInvalidOverhangAngle => {
            let t = build_specialty_tool(
                "t_lol2",
                1,
                CutterGeometry::default_for_kind(CutterKind::LollipopEndmill, 6.0),
                28.0,
            );
            let mut op = Operation::new("op_f", "UC3D Angle", OperationKind::Undercut3D);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
                min_overhang_angle_deg: 90.0,
                ..Undercut3DParams::default()
            }));
            (t, op)
        }
        StrategyRotaryValidationFault::RotarySimWithoutSimultaneousMode => {
            setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(30.0),
                length: ParamLength::from_mm(60.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            let t = ball_endmill("t_rsim", 1, 4.0).build();
            let mut op = Operation::new("op_f", "Rot Sim", OperationKind::Rotary4AxisSim);
            op.tool_id = Some(t.id.clone());
            (t, op)
        }
        StrategyRotaryValidationFault::RotaryInvalidAngularSpan => {
            setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(30.0),
                length: ParamLength::from_mm(60.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            let t = flat_endmill("t_rspan", 1, 4.0).build();
            let mut op = Operation::new("op_f", "Rot Span", OperationKind::Rotary2Linear);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Rotary2Linear(Rotary2LinearParams {
                axial_boundary: RotaryAxialBoundaryConfig {
                    start_angle_deg: 180.0,
                    end_angle_deg: 90.0,
                    ..RotaryAxialBoundaryConfig::default()
                },
                ..Rotary2LinearParams::default()
            }));
            (t, op)
        }
        StrategyRotaryValidationFault::SlotNeckShorterThanDepth => {
            let t = build_specialty_tool(
                "t_slot_short",
                1,
                CutterGeometry::SlotMill {
                    diameter_mm: 10.0,
                    cutting_thickness_mm: 2.0,
                    corner_radius_mm: 0.0,
                    neck_diameter_mm: 5.0,
                    neck_length_mm: 6.0,
                    overall_length_mm: 40.0,
                    shank_diameter_mm: 6.0,
                    flutes: 4,
                },
                25.0,
            );
            let mut op = Operation::new("op_f", "Slot Reach", OperationKind::SlotUndercut);
            op.tool_id = Some(t.id.clone());
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -14.0);
            op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
                mode: SlotUndercutMode::SideGroove,
                slot_width: ParamLength::from_mm(12.0),
                throat_width: ParamLength::from_mm(12.0),
                slot_height: ParamLength::from_mm(4.0),
                ..SlotUndercutParams::default()
            }));
            (t, op)
        }
        StrategyRotaryValidationFault::DovetailNeckShorterThanDepth => {
            let t = build_specialty_tool(
                "t_dove_short",
                1,
                CutterGeometry::DovetailCutter {
                    diameter_mm: 10.0,
                    side_angle_deg: 60.0,
                    cutting_height_mm: 4.0,
                    corner_radius_mm: 0.0,
                    neck_diameter_mm: 5.0,
                    neck_length_mm: 6.0,
                    overall_length_mm: 40.0,
                    shank_diameter_mm: 6.0,
                    flutes: 4,
                },
                25.0,
            );
            let mut op = Operation::new("op_f", "Dove Reach", OperationKind::Dovetail);
            op.tool_id = Some(t.id.clone());
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -14.0);
            op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                mode: DovetailMode::ExternalRail,
                side_angle_deg: 60.0,
                dovetail_depth: ParamLength::from_mm(3.5),
                ..DovetailParams::default()
            }));
            (t, op)
        }
    };

    project.models.push(chip_project::ModelEntry {
        id: "m_dr_fault".to_string(),
        path: "fault_dr_plate.step".to_string(),
        sha256: String::new(),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    project.tools.push(tool);
    setup.operations.push(op);
    project.setups.push(setup);
    world.install_project(project);
    world.cad_doc = Some(cad);
    world.set_primary_model_bytes("fault_dr_plate.step", step.into_bytes());
    world.tier3.undercut_fault = None;
    world.tier3.depth_rotary_fault = Some(fault);
    Ok(())
}

fn given_extended_strategy_setup(
    world: &mut BddWorld,
    mode: ExtendedStrategyMode,
) -> Result<(), StepError> {
    let mut project = ProjectDocument::new("Extended Strategy Project");
    project.setups.clear();
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(60.0, 60.0, 12.0, 0.0);
    let mut cad = CadDocument::empty();
    let mut model_bytes: Option<(&str, Vec<u8>)> = None;

    match mode {
        ExtendedStrategyMode::FacingZigzagWithIsland => {
            let t = flat_endmill("t_fz", 1, 6.0).stickout(24.0).build();
            let mut sk = SketchLayer::new("sk_isl", "Island", "s1");
            sk.entities.push(SketchEntityEntry {
                id: "isl_rect".to_string(),
                name: "Keepout Island".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(12.0),
                    height: ParamLength::from_mm(12.0),
                    corner_radius: ParamLength::from_mm(0.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk.rebuild_regions(None);
            project.sketches.push(sk);
            let mut op = Operation::new("op_ext", "Face ZigZag", OperationKind::Facing);
            op.tool_id = Some(t.id.clone());
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
            op.avoid.selections.push(sketch_layer_all("sk_isl"));
            op.strategy = Some(StrategyParams::Facing(FacingParams {
                cut_mode: FacingCutMode::BothWaysZigZag,
                stepover: ParamLength::from_mm(4.0),
                ..FacingParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
        ExtendedStrategyMode::OpenContourLeadsWearComp => {
            let t = flat_endmill("t_oc", 1, 4.0).stickout(24.0).build();
            let mut sk = SketchLayer::new("sk_open", "Open Line", "s1");
            sk.entities.push(SketchEntityEntry {
                id: "open_seg".to_string(),
                name: "Open Edge".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(ArcPolyline2D {
                    segments: vec![ArcSegment2D::Line {
                        start: DVec2::new(-18.0, 0.0),
                        end: DVec2::new(18.0, 0.0),
                    }],
                    closed: false,
                }),
            });
            sk.rebuild_regions(None);
            project.sketches.push(sk);
            let mut op = Operation::new("op_ext", "Open Contour", OperationKind::Contour2D);
            op.tool_id = Some(t.id.clone());
            op.selections.push(sketch_layer_all("sk_open"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
            op.linking.lead_in.enabled = true;
            op.linking.lead_in.horizontal_radius = ParamLength::from_mm(2.0);
            op.linking.lead_in.linear_length = ParamLength::from_mm(2.0);
            op.linking.lead_out_same_as_in = true;
            op.strategy = Some(StrategyParams::Contour2D(Contour2DParams {
                wear_comp_metadata: true,
                open_chain_extension: ParamLength::from_mm(1.5),
                ..Contour2DParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
        ExtendedStrategyMode::PocketCenterBoreEntry => {
            let t = flat_endmill("t_pcb", 1, 4.0).stickout(24.0).build();
            let mut sk = SketchLayer::new("sk_pcb", "Pocket", "s1");
            sk.entities.push(SketchEntityEntry {
                id: "p_rect".to_string(),
                name: "Pocket Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(26.0),
                    height: ParamLength::from_mm(20.0),
                    corner_radius: ParamLength::from_mm(3.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk.rebuild_regions(None);
            project.sketches.push(sk);
            let mut op = Operation::new("op_ext", "Pocket CenterBore", OperationKind::Pocket2D);
            op.tool_id = Some(t.id.clone());
            op.selections.push(sketch_layer_all("sk_pcb"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
            op.linking.entry_mode = EntryStrategy::PreDrilled {
                point_wcs: DVec2::ZERO,
            };
            op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
                strategy: PocketStrategyKind::ContourParallel,
                stepover: ParamLength::from_mm(2.0),
                ..Pocket2DParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
        ExtendedStrategyMode::PocketPlungeZigzag => {
            let t = flat_endmill("t_pzz", 1, 4.0).stickout(24.0).build();
            let mut sk = SketchLayer::new("sk_pzz", "Pocket ZZ", "s1");
            sk.entities.push(SketchEntityEntry {
                id: "p_rect".to_string(),
                name: "Pocket Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(24.0),
                    height: ParamLength::from_mm(18.0),
                    corner_radius: ParamLength::from_mm(2.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk.rebuild_regions(None);
            project.sketches.push(sk);
            let mut op = Operation::new("op_ext", "Pocket Plunge ZZ", OperationKind::Pocket2D);
            op.tool_id = Some(t.id.clone());
            op.selections.push(sketch_layer_all("sk_pzz"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.5);
            op.linking.entry_mode = EntryStrategy::Plunge;
            op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
                strategy: PocketStrategyKind::ZigZag {
                    pass_angle_deg: 30.0,
                },
                stepover: ParamLength::from_mm(2.2),
                ..Pocket2DParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
        ExtendedStrategyMode::MultiHole2OptDrill => {
            let t = twist_drill("t_2opt", 1, 4.0).build();
            let mut sk = SketchLayer::new("sk_holes", "Holes", "s1");
            for (i, (x, y)) in [
                (-20.0, -15.0),
                (20.0, 15.0),
                (-18.0, 15.0),
                (18.0, -15.0),
                (0.0, 0.0),
                (8.0, -6.0),
            ]
            .into_iter()
            .enumerate()
            {
                sk.entities.push(SketchEntityEntry {
                    id: format!("h_{i}"),
                    name: format!("Hole {i}"),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_circle(
                        ParamLength::from_mm(x),
                        ParamLength::from_mm(y),
                        ParamLength::from_mm(4.0),
                    ),
                });
            }
            sk.rebuild_regions(None);
            project.sketches.push(sk);
            let mut op = Operation::new("op_ext", "2-Opt Drill", OperationKind::DrillBore);
            op.tool_id = Some(t.id.clone());
            op.selections.push(sketch_layer_all("sk_holes"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -6.0);
            op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
                mode: HoleMachiningMode::Drill,
                optimize_hole_order: true,
                ..DrillBoreParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
        ExtendedStrategyMode::ExternalRightHandThread => {
            let t = build_specialty_tool(
                "t_tm_ext",
                1,
                CutterGeometry::default_for_kind(CutterKind::ThreadMill, 5.0),
                28.0,
            );
            let mut sk = SketchLayer::new("sk_boss", "Boss", "s1");
            sk.entities.push(SketchEntityEntry {
                id: "boss_c".to_string(),
                name: "Boss Circle".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(12.0),
                ),
            });
            sk.rebuild_regions(None);
            project.sketches.push(sk);
            let mut op = Operation::new("op_ext", "External Thread", OperationKind::ThreadMill);
            op.tool_id = Some(t.id.clone());
            op.selections.push(sketch_layer_all("sk_boss"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.0);
            op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
                form: ThreadFormKind::ExternalBoss,
                handedness: ThreadHandedness::RightHand,
                major_diameter: ParamLength::from_mm(12.0),
                pitch: ParamLength::from_mm(1.5),
                radial_passes: 2,
                spring_passes: 1,
                ..ThreadMillParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
        ExtendedStrategyMode::Parallel3DConventional => {
            let stl = sample_sculpted_dome_stl_bytes();
            cad = chip_cad::load_mesh_cad_document(
                "dome_p3d.stl",
                &stl,
                &chip_cad::MeshImportOptions::default(),
            )
            .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;
            model_bytes = Some(("dome_p3d.stl", stl));
            project.models.push(chip_project::ModelEntry {
                id: "model_1".to_string(),
                path: "dome_p3d.stl".to_string(),
                sha256: String::new(),
                role: chip_project::ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            setup.stock = chip_cam::StockConfig::RelativeBox {
                side_pos_x: ParamLength::from_mm(0.0),
                side_neg_x: ParamLength::from_mm(0.0),
                side_pos_y: ParamLength::from_mm(0.0),
                side_neg_y: ParamLength::from_mm(0.0),
                symmetric_xy: true,
                top_offset_z: ParamLength::from_mm(0.0),
                bottom_offset_z: ParamLength::from_mm(0.0),
                sheet_thickness_z: ParamLength::from_mm(12.0),
                round_increment_mm: None,
            };
            let t = ball_endmill("t_p3d", 1, 6.0).build();
            let mut op = Operation::new("op_ext", "Parallel 3D Conv", OperationKind::Parallel3D);
            op.tool_id = Some(t.id.clone());
            op.strategy = Some(StrategyParams::Parallel3D(Parallel3DParams {
                stepover: ParamLength::from_mm(3.0),
                cut_direction: ParallelCutDirection::OneWayConventional,
                ..Parallel3DParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
        ExtendedStrategyMode::Waterline3DSlopeFilter => {
            let stl = sample_sculpted_dome_stl_bytes();
            cad = chip_cad::load_mesh_cad_document(
                "dome_wl.stl",
                &stl,
                &chip_cad::MeshImportOptions::default(),
            )
            .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;
            model_bytes = Some(("dome_wl.stl", stl));
            project.models.push(chip_project::ModelEntry {
                id: "model_1".to_string(),
                path: "dome_wl.stl".to_string(),
                sha256: String::new(),
                role: chip_project::ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            setup.stock = chip_cam::StockConfig::RelativeBox {
                side_pos_x: ParamLength::from_mm(0.0),
                side_neg_x: ParamLength::from_mm(0.0),
                side_pos_y: ParamLength::from_mm(0.0),
                side_neg_y: ParamLength::from_mm(0.0),
                symmetric_xy: true,
                top_offset_z: ParamLength::from_mm(0.0),
                bottom_offset_z: ParamLength::from_mm(0.0),
                sheet_thickness_z: ParamLength::from_mm(12.0),
                round_increment_mm: None,
            };
            let t = ball_endmill("t_wl", 1, 6.0).build();
            let mut op = Operation::new("op_ext", "Waterline Slope", OperationKind::Waterline3D);
            op.tool_id = Some(t.id.clone());
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(6.0);
            op.strategy = Some(StrategyParams::Waterline3D(Waterline3DParams {
                min_slope_deg: 25.0,
                max_slope_deg: 89.0,
                adaptive_stepdown: false,
                detect_flats: false,
                ..Waterline3DParams::default()
            }));
            project.tools.push(t);
            setup.operations.push(op);
        }
    }

    project.setups.push(setup);
    world.install_project(project);
    world.cad_doc = Some(cad);
    if let Some((name, bytes)) = model_bytes {
        world.set_primary_model_bytes(name, bytes);
    } else {
        world.primary_model_bytes = None;
    }
    world.cursor.active_setup_idx = Some(0);
    world.cursor.active_op_idx = Some(0);
    world.tier3.extended_strategy_mode = Some(mode);
    Ok(())
}

// ── When Actions ─────────────────────────────────────────────────────────────────────────────────

fn when_apply_advisor_fix(world: &mut BddWorld, _fix: AdvisorFixKind) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let machine = require_state!(world.tier3.advisor_machine.clone());
    let payload = require_state!(world.tier3.advisor_fix_payload.clone());
    let (mut project, history) = require_state!(world.take_project_parts());
    let res =
        world
            .driver
            .tier3_apply_advisor_fix(&mut project, setup_idx, op_idx, &machine, payload);
    world.restore_project_parts(project, history);
    let obs = res?;
    world.mark_driver_exercised();
    world.tier3.advisor_fix_obs = Some(obs);
    Ok(())
}

fn when_apply_stepover_fix_on_strategy(
    world: &mut BddWorld,
    _strategy: StepoverFixStrategy,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let machine = require_state!(world.tier3.advisor_machine.clone());
    let fix = MachinabilityFix::SetStepover { stepover_mm: 1.25 };
    let (mut project, history) = require_state!(world.take_project_parts());
    let res = world
        .driver
        .tier3_apply_advisor_fix(&mut project, setup_idx, op_idx, &machine, fix);
    world.restore_project_parts(project, history);
    let obs = res?;
    world.mark_driver_exercised();
    world.tier3.advisor_fix_obs = Some(obs);
    Ok(())
}

fn when_run_drill_machinability(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let machine = require_state!(world.tier3.advisor_machine.clone());
    let project = world.require_project()?.clone();
    let (drill, _) = world
        .driver
        .tier3_analyze_drill_or_substrates(&project, setup_idx, op_idx, &machine, false)?;
    world.mark_driver_exercised();
    world.tier3.drill_obs = drill;
    Ok(())
}

fn when_compare_substrates(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let machine = require_state!(world.tier3.advisor_machine.clone());
    let project = world.require_project()?.clone();
    let (_, sub) = world
        .driver
        .tier3_analyze_drill_or_substrates(&project, setup_idx, op_idx, &machine, true)?;
    world.mark_driver_exercised();
    world.tier3.substrate_obs = sub;
    Ok(())
}

fn when_validate_single_fault_strategy(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world.require_project()?.clone();
    let cad = world.cad_doc.clone();
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let rep = world
        .driver
        .validate_project(&project, None, cad.as_ref(), model_ref, None)?;
    world.mark_driver_exercised();
    let messages = rep
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.severity == chip_project::DiagnosticSeverity::Error,
                d.message.clone(),
            )
        })
        .collect();
    world.tier3.validation_obs = Some(SingleFaultValidationObs {
        error_count: rep.error_count(),
        warning_count: rep.warning_count(),
        messages,
    });
    Ok(())
}

fn when_generate_and_sim_extended_strategy(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = run_setup_toolpath_generation(world, None, None)?;
    ensure_step!(
        outcome.errors.is_empty(),
        "extended strategy generation errors: {:?}",
        outcome.errors
    );
    let project = world.require_project()?.clone();
    let cad = require_state!(world.cad_doc.as_ref()).clone();
    let cache = world.toolpath_cache.clone();
    let model_files = world.model_files.clone();
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let env = DriverQueryEnv {
        project: Some(&project),
        cad_doc: Some(&cad),
        primary_model_bytes: model_ref,
        model_files: &model_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let tp_rep = world
        .driver
        .query_toolpath_inspection(&env, 0, 0, false)?
        .map_err(|e| StepError::Execution(format!("query_toolpath_inspection: {e}")))?;
    let mut sim_req = DriverSimSetupRequest::with_defaults(
        &project,
        0,
        &cad,
        world.cad_revision,
        &cache,
        model_ref,
    );
    sim_req.engine = Some(SimEngineKind::Heightmap);
    sim_req.backend_choice = Some(SimComputeBackendChoice::Cpu);
    sim_req.resolution = Some(SimResolution::Standard);
    let sim = world.driver.simulate_setup(sim_req)?;
    world.mark_driver_exercised();
    let rapid_crash_count = sim
        .diagnostics
        .iter()
        .filter(|d| d.kind == chip_sim::SimIssueKind::RapidIntoStock)
        .count();
    let target_gouge_count = sim
        .diagnostics
        .iter()
        .filter(|d| d.kind == chip_sim::SimIssueKind::TargetModelGouge)
        .count();
    let cutting_segment_count = tp_rep.summary.cut_move_count
        + tp_rep.summary.finish_cut_move_count
        + tp_rep.summary.drill_cycle_count
        + tp_rep.summary.plunge_move_count;
    world.tier3.extended_strategy_obs = Some(ExtendedStrategyObs {
        segment_count: tp_rep.summary.segment_count,
        cutting_segment_count,
        arc_segment_count: tp_rep.summary.arc_move_count,
        rapid_crash_count,
        target_gouge_count,
        has_cutter_comp: tp_rep.cutter_comp_left_count + tp_rep.cutter_comp_right_count > 0,
        total_cut_length_mm: tp_rep.summary.cutting_distance_mm,
        min_z_wcs: tp_rep.summary.bounds_min_wcs[2],
        max_z_wcs: tp_rep.summary.bounds_max_wcs[2],
    });
    Ok(())
}

// ── Pure Read-Only Verifiers (Negative-Tested via `assert_rejects_mutations!`) ───────────────────

pub fn verify_advisor_fix_param_updated(
    obs: &AdvisorFixObservation,
    fix: AdvisorFixKind,
) -> Result<(), StepError> {
    ensure_step!(obs.fix_applied, "MachinabilityFix {fix:?} was not applied");
    match fix {
        AdvisorFixKind::SetStepover => ensure_step!(
            obs.after_param_value < obs.before_param_value - 1e-4 && obs.after_param_value > 0.0,
            "SetStepover did not reduce stepover: before={}, after={}",
            obs.before_param_value,
            obs.after_param_value
        ),
        AdvisorFixKind::SetCuttingFeed => ensure_step!(
            obs.after_param_value > obs.before_param_value + 1.0,
            "SetCuttingFeed did not increase rubbing feed: before={}, after={}",
            obs.before_param_value,
            obs.after_param_value
        ),
        AdvisorFixKind::SetRampFeed => ensure_step!(
            obs.after_param_value < obs.before_param_value - 1.0 && obs.after_param_value > 0.0,
            "SetRampFeed did not reduce bore ramp feed: before={}, after={}",
            obs.before_param_value,
            obs.after_param_value
        ),
        AdvisorFixKind::SetPlungeFeed => ensure_step!(
            obs.after_param_value > obs.before_param_value + 1.0,
            "SetPlungeFeed did not increase open-air plunge feed: before={}, after={}",
            obs.before_param_value,
            obs.after_param_value
        ),
        AdvisorFixKind::DisableDeepBoreFinishPass => ensure_step!(
            obs.before_flag && !obs.after_flag,
            "DisableDeepBoreFinishPass did not turn off bore_finish_pass: before={}, after={}",
            obs.before_flag,
            obs.after_flag
        ),
        AdvisorFixKind::EnableBorePeckRetract => ensure_step!(
            !obs.before_flag && obs.after_flag && obs.after_param_value > 0.5,
            "EnableBorePeckRetract did not set bore_chip_clear_depth: before={}, after={}, mm={}",
            obs.before_flag,
            obs.after_flag,
            obs.after_param_value
        ),
    }
    Ok(())
}

pub fn verify_advisor_fix_advisory_resolved(
    obs: &AdvisorFixObservation,
    fix: AdvisorFixKind,
) -> Result<(), StepError> {
    let target_kind = match fix {
        AdvisorFixKind::SetStepover => return Ok(()),
        AdvisorFixKind::SetCuttingFeed => MachinabilityCheckKind::ThinChipRubbingWeld,
        AdvisorFixKind::SetRampFeed => MachinabilityCheckKind::ToolDeflectionSnap,
        AdvisorFixKind::SetPlungeFeed => MachinabilityCheckKind::SlowOpenAirPlunge,
        AdvisorFixKind::DisableDeepBoreFinishPass => {
            MachinabilityCheckKind::DeepBoreFullDepthFinish
        }
        AdvisorFixKind::EnableBorePeckRetract => MachinabilityCheckKind::DeepHoleChipEvacuation,
    };
    ensure_step!(
        obs.initial_finding_kinds.contains(&target_kind),
        "initial machinability report did not trigger {target_kind:?}: {:?}",
        obs.initial_finding_kinds
    );
    if fix != AdvisorFixKind::SetRampFeed {
        ensure_step!(
            !obs.post_finding_kinds.contains(&target_kind),
            "post-fix machinability report still contains {target_kind:?}: {:?}",
            obs.post_finding_kinds
        );
    }
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_stepover_strategy_updated(obs: &AdvisorFixObservation) =>
        obs.fix_applied && (obs.after_param_value - 1.25).abs() <= 1e-4,
        "expected stepover updated to 1.25 mm (applied={}, after={})",
        obs.fix_applied, obs.after_param_value;

    pub fn verify_op_marked_dirty_after_fix(obs: &AdvisorFixObservation) =>
        obs.op_dirty_after,
        "expected operation to be marked Dirty after applying MachinabilityFix";

    pub fn verify_pure_drill_machinability(obs: &DrillMachinabilityObs) =>
        obs.cutting_power_watts > 0.0 && obs.mrr_cm3_min > 0.0 && !obs.has_deflection_finding && !obs.has_thin_chip_finding,
        "expected positive axial drill power ({}) and MRR ({}) without radial deflection/thin-chip findings",
        obs.cutting_power_watts, obs.mrr_cm3_min;

    pub fn verify_hss_higher_deflection(obs: &SubstratePhysicsComparison) =>
        obs.hss_deflection_um > obs.carbide_deflection_um * 2.0,
        "expected HSS tip deflection ({:.2} um) > 2x carbide ({:.2} um)",
        obs.hss_deflection_um, obs.carbide_deflection_um;

    pub fn verify_hss_lower_safety_factor(obs: &SubstratePhysicsComparison) =>
        obs.hss_safety_factor < obs.carbide_safety_factor,
        "expected HSS bending safety factor ({:.2}) < carbide ({:.2})",
        obs.hss_safety_factor, obs.carbide_safety_factor;

    pub fn verify_extended_strategy_zero_crashes(obs: &ExtendedStrategyObs) =>
        obs.rapid_crash_count == 0,
        "expected 0 rapid crashes, got {}",
        obs.rapid_crash_count;
}

pub fn verify_undercut_validation_fault(
    obs: &SingleFaultValidationObs,
    fault: UndercutValidationFault,
) -> Result<(), StepError> {
    let needle = match fault {
        UndercutValidationFault::DeburrZeroWidth => "chamfer width",
        UndercutValidationFault::DeburrUndersideNonLollipop => "lollipop endmill",
        UndercutValidationFault::DeburrChamferSpanExceeded => "flute span",
        UndercutValidationFault::SlotOversizedDiameter => "exceeds slot width",
        UndercutValidationFault::SlotNeckCollidesThroat => "throat",
        UndercutValidationFault::SlotFlatEndmillTslot => "relieved-neck slot",
        UndercutValidationFault::DovetailAngleMismatch => "mismatches target dovetail angle",
        UndercutValidationFault::DovetailShallowCutHeight => "shallower than dovetail depth",
    };
    ensure_step!(
        obs.error_count >= 1
            && obs
                .messages
                .iter()
                .any(|(is_err, msg)| *is_err && msg.to_ascii_lowercase().contains(needle)),
        "expected error containing '{needle}' for {fault:?}, got {:?}",
        obs.messages
    );
    Ok(())
}

pub fn verify_depth_rotary_validation_fault(
    obs: &SingleFaultValidationObs,
    fault: StrategyRotaryValidationFault,
) -> Result<(), StepError> {
    let needle = match fault {
        StrategyRotaryValidationFault::DovetailNeckExceedsThroat => {
            "strictly smaller than top throat"
        }
        StrategyRotaryValidationFault::DovetailUpperFlankExceedsThroat => "upper flank diameter",
        StrategyRotaryValidationFault::Undercut3DZeroStepdown => "3d undercut z stepdown",
        StrategyRotaryValidationFault::Undercut3DInvalidOverhangAngle => "overhang angle",
        StrategyRotaryValidationFault::RotarySimWithoutSimultaneousMode => "simultaneous 4-axis",
        StrategyRotaryValidationFault::RotaryInvalidAngularSpan => "angular span",
        StrategyRotaryValidationFault::SlotNeckShorterThanDepth => "relieved neck length",
        StrategyRotaryValidationFault::DovetailNeckShorterThanDepth => "relieved neck length",
    };
    ensure_step!(
        obs.error_count >= 1
            && obs
                .messages
                .iter()
                .any(|(is_err, msg)| *is_err && msg.to_ascii_lowercase().contains(needle)),
        "expected error containing '{needle}' for {fault:?}, got {:?}",
        obs.messages
    );
    Ok(())
}

pub fn verify_extended_strategy_passes(
    obs: &ExtendedStrategyObs,
    mode: ExtendedStrategyMode,
) -> Result<(), StepError> {
    ensure_step!(
        obs.segment_count > 0 && obs.cutting_segment_count > 0 && obs.total_cut_length_mm > 0.5,
        "expected non-empty cutting toolpath for {mode:?} (segs={}, cuts={}, len={:.2})",
        obs.segment_count,
        obs.cutting_segment_count,
        obs.total_cut_length_mm
    );
    if mode == ExtendedStrategyMode::OpenContourLeadsWearComp {
        ensure_step!(
            obs.has_cutter_comp,
            "expected cutter wear compensation on open contour"
        );
    }
    if mode == ExtendedStrategyMode::ExternalRightHandThread {
        ensure_step!(
            obs.arc_segment_count > 0,
            "expected helical arc segments for external right-hand thread mill"
        );
    }
    Ok(())
}

pub fn verify_cam_engineering_outcome(
    obs: &CamEngineeringObs,
    mode: CamFeedRotaryStockMode,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract,
        "CAM engineering contract failed for {mode:?}: {}",
        obs.detail
    );
    Ok(())
}
