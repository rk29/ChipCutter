//! Oriented/cylindrical stock geometry simulations, non-cardinal 45-degree oblique 3+1
//! volumetric carryover, and full-matrix `StockCaliper` probes (`Point`, `Ray`, `GrooveSection`,
//! `RotaryUZones` hits, misses, and engine rejections) BDD steps
//! (`behavior/simulation/oriented_stock_and_caliper_matrix.feature`).

use chip_cam::{
    AxisAnchor, BoxAnchor27, ChamferTraceMode, ChamferTraceParams, FixedBoxXyAlign, FixedBoxZAlign,
    GeometrySelectionItem, HeightReference, HeightSpec, MotionRole, Operation, OperationKind,
    RotaryAxialBoundaryMode, RotaryAxisKind, RotaryConfig, RotaryDriveMode, RotaryPatternMode,
    Setup, SetupModelTransform, StockAxis, StockConfig, StockTransform, StrategyParams,
    ToolpathBuilder, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DVec2, DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, QueryError, compute_sha256_hex};
use chip_sim::{
    SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig,
    StockCaliperProbe, StockCaliperReport, chip_stock::RotaryUZoneSpec,
};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{
        geometry::{build_parametric_plate_step, open_polyline},
        tools::{chamfer_mill, flat_endmill},
    },
    driver::{
        DriverAllSetupsSimRequest, DriverGenerateRequest, DriverSimResult, DriverSimSetupRequest,
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::{load_step_doc, relative_box_stock_z},
        params::{
            StockCaliperMatrixFault, StockCaliperMatrixProbe, StockGeometryBlankKind, UserSimEngine,
        },
    },
    template::StepArgs,
    world::BddWorld,
};

/// Scenario state for `behavior/simulation/oriented_stock_and_caliper_matrix.feature`.
#[derive(Debug, Clone, Default)]
pub struct OrientedStockAndCaliperState {
    pub oblique_carryover_sims: Vec<DriverSimResult>,
    pub last_caliper_result: Option<Result<StockCaliperReport, QueryError>>,
    pub last_caliper_engine: Option<UserSimEngine>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "a stock-geometry test project with {stock_shape:StockGeometryBlankKind} stock and {engine:UserSimEngine} engine",
        given_stock_geometry_project,
    );

    reg.given(
        "an oblique 45-degree 3+1 multi-setup project with volumetric carryover",
        given_oblique_45_carryover_project,
    );
    reg.when(
        "I run multi-setup stock simulation with oblique 3+1 carryover",
        when_run_oblique_45_carryover,
    );
    reg.then(
        "the oblique 45-degree setup reports carried-over volumetric removal below the setup 1 remaining volume",
        then_oblique_45_carryover_verified,
    );

    reg.given_template(
        "a simulated {engine:UserSimEngine} caliper fixture for {probe:StockCaliperMatrixProbe}",
        given_simulated_caliper_matrix_fixture,
    );
    reg.when_param(
        "I execute the {probe:StockCaliperMatrixProbe} stock caliper matrix probe",
        when_execute_caliper_matrix_probe,
    );
    reg.then_param(
        "the {probe:StockCaliperMatrixProbe} stock caliper matrix result satisfies its expected hit and measurement bounds",
        then_verify_caliper_matrix_probe,
    );

    reg.given_param(
        "a simulated caliper fixture prepared for the {fault:StockCaliperMatrixFault} rejection check",
        given_simulated_caliper_fault_fixture,
    );
    reg.when_param(
        "I submit the {fault:StockCaliperMatrixFault} stock caliper matrix fault query",
        when_submit_caliper_matrix_fault,
    );
    reg.then_param(
        "the stock caliper matrix fault query is rejected with a {fault:StockCaliperMatrixFault} error",
        then_verify_caliper_matrix_fault_rejected,
    );
}

// ── Oriented & cylindrical stock blank simulations ───────────────────────────────────────────────

fn given_stock_geometry_project(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let stock_shape: StockGeometryBlankKind = args.param("stock_shape")?;
    let engine: UserSimEngine = args.param("engine")?;

    world.reset_contextual_project();
    let step_text = build_parametric_plate_step(
        "stock_geom_part.step",
        [20.0, 20.0, 8.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("stock_geom_part.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_stock_geom", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Stock Geometry Blank");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_sg", "stock_geom_part.step", &sha));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_sg", "Stock Geom Setup", WorkOffsetSlot::G54);
    let cut_z = match stock_shape {
        StockGeometryBlankKind::OrientedBox => {
            setup.stock = StockConfig::FixedBox {
                width_x: ParamLength::from_mm(56.0),
                depth_y: ParamLength::from_mm(56.0),
                height_z: ParamLength::from_mm(24.0),
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::OffsetFromTop {
                    top_allowance: ParamLength::from_mm(7.0),
                },
            };
            setup.stock_transform =
                StockTransform::with_euler_deg([8.0, 5.0, 20.0], [0.0, 0.0, 0.0]);
            -2.5
        }
        StockGeometryBlankKind::OrientedCylinder => {
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::Z,
                diameter: ParamLength::from_mm(52.0),
                length: ParamLength::from_mm(24.0),
                axial_top_offset: ParamLength::from_mm(7.0),
            };
            setup.stock_transform =
                StockTransform::with_euler_deg([8.0, 5.0, 0.0], [0.0, 0.0, 0.0]);
            -3.0
        }
        StockGeometryBlankKind::CylinderX => {
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(34.0),
                length: ParamLength::from_mm(46.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            -1.5
        }
        StockGeometryBlankKind::CylinderY => {
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::Y,
                diameter: ParamLength::from_mm(34.0),
                length: ParamLength::from_mm(46.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            -1.5
        }
        StockGeometryBlankKind::CylinderZ => {
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::Z,
                diameter: ParamLength::from_mm(44.0),
                length: ParamLength::from_mm(18.0),
                axial_top_offset: ParamLength::from_mm(5.0),
            };
            -2.0
        }
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new("op_sg_face", "Face Blank", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // Shallow skimming pass across the top crown of the blank well above the 8 mm target core
    // seated beneath the top allowance, ensuring substantial removal with zero part gouges!
    let mut tb = ToolpathBuilder::new("op_sg_face");
    tb.rapid_to(DVec3::new(-16.0, -8.0, 12.0));
    tb.linear_to(DVec3::new(-16.0, -8.0, cut_z), 300.0, MotionRole::Plunge);
    for row in 0..4 {
        let y = -8.0 + (row as f64) * 5.0;
        let x_end = if row % 2 == 0 { 16.0 } else { -16.0 };
        tb.linear_to(DVec3::new(x_end, y, cut_z), 700.0, MotionRole::Cut);
    }
    tb.rapid_to(DVec3::new(-16.0, 7.0, 12.0));

    world.install_project(project);
    world.set_primary_model_bytes("stock_geom_part.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(engine.to_sim_engine_kind());
    world.cursor.sim_config.backend = Some(SimComputeBackendChoice::Cpu);
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.cl_override = Some(vec![("op_sg_face".to_string(), tb.finish())]);
    Ok(())
}

// ── Oblique 45° 3+1 carryover ────────────────────────────────────────────────────────────────────

fn given_oblique_45_carryover_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_plate_step(
        "oblique_block.step",
        [36.0, 36.0, 14.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("oblique_block.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_obl_flat", 1, 8.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Oblique 45 Carryover");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_obl", "oblique_block.step", &sha));
    project.tools.push(tool);

    let mut s1 = Setup::new("setup_obl_1", "Setup 1 Top", WorkOffsetSlot::G54);
    s1.stock = relative_box_stock_z(3.0, 2.5, 2.5, 19.0);
    s1.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op1 = Operation::new("op_obl_1", "Face Top", OperationKind::Facing);
    op1.tool_id = Some(tool_id.clone());
    s1.operations.push(op1);

    // Setup 2 rotates the part by a non-cardinal 45° around X and carries over Setup 1's Tri-Dexel stock.
    let mut s2 = Setup::new("setup_obl_2", "Setup 2 Oblique 45", WorkOffsetSlot::G55);
    s2.stock = relative_box_stock_z(3.0, 2.5, 2.5, 19.0);
    s2.model_transform = SetupModelTransform {
        rotate_deg: [45.0, 0.0, 0.0],
        translate_mm: [0.0, 0.0, 0.0],
    };
    s2.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    s2.carryover_from_setup_id = Some("setup_obl_1".to_string());
    let mut op2 = Operation::new("op_obl_2", "Face Oblique", OperationKind::Facing);
    op2.tool_id = Some(tool_id);
    s2.operations.push(op2);

    project.setups.push(s1);
    project.setups.push(s2);

    world.install_project(project);
    world.set_primary_model_bytes("oblique_block.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn when_run_oblique_45_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, history) = require_state!(world.take_project_parts(), "project");
    let cad_doc = require_state!(world.cad_doc.as_ref()).clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let req = DriverAllSetupsSimRequest {
        project: &mut project,
        cad_doc: &cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        extra_model_files: None,
        resolution: Some(SimResolution::Standard),
        engine: Some(SimEngineKind::TriDexel),
        backend_choice: Some(SimComputeBackendChoice::Cpu),
        verify_config: SimVerificationConfig::default(),
    };
    let sims = world.driver.simulate_all_setups(req);
    world.restore_project_parts(project, history);
    let sims = sims?;
    world.mark_driver_exercised();
    world.simulation.oriented_caliper.oblique_carryover_sims = sims;
    Ok(())
}

/// Verifies oblique 45° 3+1 volumetric carryover ran Setup 2 on Tri-Dexel from Setup 1's carried
/// stock and removed additional material on the angled face.
pub fn verify_oblique_45_carryover(sims: &[DriverSimResult]) -> Result<(), StepError> {
    ensure_step!(
        sims.len() >= 2,
        "expected >= 2 simulated setups for oblique 45 carryover, got {}",
        sims.len()
    );
    let s1 = &sims[0];
    let s2 = &sims[1];
    ensure_step!(
        s2.carried_over_from_setup.is_some() && s2.stock_kind == "tri_dexel",
        "expected Setup 2 carried_over_from_setup on tri_dexel, got carried={:?} kind='{}'",
        s2.carried_over_from_setup,
        s2.stock_kind
    );
    ensure_step!(
        s2.remaining_stock_volume_mm3.is_finite()
            && s2.remaining_stock_volume_mm3 > 0.0
            && s2.remaining_stock_volume_mm3 < s1.remaining_stock_volume_mm3 - 20.0,
        "expected oblique Setup 2 remaining volume ({:.1}) < Setup 1 ({:.1})",
        s2.remaining_stock_volume_mm3,
        s1.remaining_stock_volume_mm3
    );
    Ok(())
}

fn then_oblique_45_carryover_verified(world: &mut BddWorld) -> Result<(), StepError> {
    verify_oblique_45_carryover(&world.simulation.oriented_caliper.oblique_carryover_sims)
}

// ── Full-matrix StockCaliper fixtures, probes, and fault rejections ──────────────────────────────

fn build_and_simulate_caliper_fixture(
    world: &mut BddWorld,
    engine: UserSimEngine,
    use_vgroove: bool,
) -> Result<(), StepError> {
    world.reset_contextual_project();
    let model_dims = if engine == UserSimEngine::Rotary4Axis {
        [36.0, 14.0, 14.0]
    } else {
        [40.0, 40.0, 10.0]
    };
    let step_text =
        build_parametric_plate_step("caliper_matrix_part.step", model_dims, 0.0, &[], &[], false)?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("caliper_matrix_part.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = if use_vgroove {
        chamfer_mill("t_cal_vbit", 1, 8.0, 90.0).build()
    } else {
        flat_endmill("t_cal_flat", 1, 6.0).build()
    };
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Caliper Matrix Fixture");
    project.setups.clear();
    project.models.push(ModelEntry::new(
        "model_cal",
        "caliper_matrix_part.step",
        &sha,
    ));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_cal", "Caliper Setup", WorkOffsetSlot::G54);
    if engine == UserSimEngine::Rotary4Axis {
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(28.0),
            length: ParamLength::from_mm(46.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Center,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            },
        };
        setup.rotary = RotaryConfig {
            mode: RotaryDriveMode::TwoLinearPlusRotary,
            axis: RotaryAxisKind::XAxis,
            axis_letter_override: Some('A'),
            clearance_radial_offset: ParamLength::from_mm(10.0),
            chuck_length: ParamLength::from_mm(0.0),
            ..Default::default()
        };
        let mut op = Operation::new("op_cal_rot", "Rotary Turn", OperationKind::Rotary2Linear);
        op.tool_id = Some(tool_id);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(3.0);
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.pattern = RotaryPatternMode::ContinuousSpiral;
            p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
            p.use_cusp_height = false;
            p.stepover = ParamLength::from_mm(2.0);
            p.smoothing_tolerance = ParamLength::from_mm(0.01);
        }
        setup.operations.push(op);
    } else if use_vgroove {
        setup.stock = relative_box_stock_z(5.0, 4.0, 0.0, 14.0);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        let mut sk = SketchLayer::new("sk_cal_groove", "Groove Line", "setup_cal");
        sk.anchor = SketchAnchor::SetupXy {
            setup_id: "setup_cal".to_string(),
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        sk.entities.push(SketchEntityEntry {
            id: "ent_cal_groove".to_string(),
            name: "Center Groove".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_polyline(open_polyline(&[
                DVec2::new(-22.0, 0.0),
                DVec2::new(22.0, 0.0),
            ])),
        });
        sk.rebuild_regions(None);
        project.sketches.push(sk);

        let mut op = Operation::new("op_cal_groove", "V-Bit Groove", OperationKind::ChamferTrace);
        op.tool_id = Some(tool_id);
        op.selections = vec![GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_cal_groove".to_string(),
            entity_id: "ent_cal_groove".to_string(),
            reverse: false,
            side_flip: false,
        }];
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
        op.passes.multiple_depths = false;
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        op.strategy = Some(StrategyParams::ChamferTrace(ChamferTraceParams {
            mode: ChamferTraceMode::CurveTrace,
            trace_axial_offset: ParamLength::from_mm(0.0),
            ..ChamferTraceParams::default()
        }));
        setup.operations.push(op);
    } else {
        setup.stock = relative_box_stock_z(5.0, 3.0, 1.0, 14.0);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        let mut op = Operation::new("op_cal_cut", "Caliper Face", OperationKind::Facing);
        op.tool_id = Some(tool_id);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
        op.passes.max_stepdown = ParamLength::from_mm(3.0);
        setup.operations.push(op);
    }
    project.setups.push(setup);

    world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: &doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: Some(("caliper_matrix_part.step", bytes.as_slice())),
        extra_model_files: None,
        setup_filter: None,
        op_filter: None,
    })?;

    let mut req = DriverSimSetupRequest::new(
        &project,
        0,
        &doc,
        world.cad_revision,
        &world.toolpath_cache,
        Some(("caliper_matrix_part.step", bytes.as_slice())),
        SimResolution::Standard,
        engine.to_sim_engine_kind(),
        SimVerificationConfig::default(),
    );
    req.backend_choice = Some(SimComputeBackendChoice::Cpu);
    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();

    world.install_project(project);
    world.set_primary_model_bytes("caliper_matrix_part.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.driver_sim_results.push(sim);
    world.simulation.oriented_caliper.last_caliper_engine = Some(engine);
    world.simulation.oriented_caliper.last_caliper_result = None;
    Ok(())
}

fn given_simulated_caliper_matrix_fixture(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let engine: UserSimEngine = args.param("engine")?;
    let probe: StockCaliperMatrixProbe = args.param("probe")?;
    let use_vgroove = probe == StockCaliperMatrixProbe::GrooveHit;
    build_and_simulate_caliper_fixture(world, engine, use_vgroove)
}

fn when_execute_caliper_matrix_probe(
    world: &mut BddWorld,
    probe_kind: StockCaliperMatrixProbe,
) -> Result<(), StepError> {
    let engine = world
        .simulation
        .oriented_caliper
        .last_caliper_engine
        .unwrap_or(UserSimEngine::TopDown25d);
    let probe = match probe_kind {
        StockCaliperMatrixProbe::PointHit => {
            if engine == UserSimEngine::Rotary4Axis {
                StockCaliperProbe::Point {
                    point_wcs: [0.0, 0.0, 12.0],
                }
            } else {
                StockCaliperProbe::Point {
                    point_wcs: [0.0, 0.0, -3.0],
                }
            }
        }
        StockCaliperMatrixProbe::PointMiss => StockCaliperProbe::Point {
            point_wcs: [400.0, 400.0, 0.0],
        },
        StockCaliperMatrixProbe::ObliqueRayHit => StockCaliperProbe::Ray {
            origin_wcs: [-10.0, -10.0, 8.0],
            dir_wcs: [0.35, 0.25, -1.0],
        },
        StockCaliperMatrixProbe::RotaryRayHit => StockCaliperProbe::Ray {
            origin_wcs: [0.0, 0.0, 26.0],
            dir_wcs: [0.0, 0.0, -1.0],
        },
        StockCaliperMatrixProbe::GrooveHit => StockCaliperProbe::GrooveSection {
            start_xy_wcs: [0.0, -14.0],
            end_xy_wcs: [0.0, 14.0],
            z_ref_wcs: 0.0,
        },
        StockCaliperMatrixProbe::XAxisRayHit => StockCaliperProbe::Ray {
            origin_wcs: [-40.0, 0.0, -6.0],
            dir_wcs: [1.0, 0.0, 0.0],
        },
        StockCaliperMatrixProbe::YAxisRayHit => StockCaliperProbe::Ray {
            origin_wcs: [0.0, -40.0, -6.0],
            dir_wcs: [0.0, 1.0, 0.0],
        },
        StockCaliperMatrixProbe::RayMiss => StockCaliperProbe::Ray {
            origin_wcs: [300.0, 300.0, 10.0],
            dir_wcs: [0.0, 0.0, -1.0],
        },
    };
    let setup_idx = world.active_setup_idx;
    let res =
        world.query_with_driver(|drv, env| drv.probe_simulated_stock(env, setup_idx, probe))?;
    world.simulation.oriented_caliper.last_caliper_result = Some(res);
    Ok(())
}

/// Verifies positive hit / clean miss bounds for every probe in the stock caliper matrix.
pub fn verify_caliper_matrix_probe_result(
    probe: StockCaliperMatrixProbe,
    res: &Result<StockCaliperReport, QueryError>,
) -> Result<(), StepError> {
    let report = require_ok!(res, "caliper matrix probe {probe:?} unexpectedly failed");
    match (probe, report) {
        (StockCaliperMatrixProbe::PointHit, StockCaliperReport::Point(p)) => {
            ensure_step!(
                p.hit && p.cut_depth_mm.is_some_and(|d| d.is_finite() && d > 0.5),
                "expected PointHit with cut_depth_mm > 0.5, got {p:?}"
            );
        }
        (StockCaliperMatrixProbe::PointMiss, StockCaliperReport::Point(p)) => {
            ensure_step!(
                !p.hit,
                "expected PointMiss (hit == false) outside stock, got {p:?}"
            );
        }
        (
            StockCaliperMatrixProbe::ObliqueRayHit
            | StockCaliperMatrixProbe::RotaryRayHit
            | StockCaliperMatrixProbe::XAxisRayHit
            | StockCaliperMatrixProbe::YAxisRayHit,
            StockCaliperReport::Ray(r),
        ) => {
            ensure_step!(
                r.hit && r.span_count >= 1 && r.spans[0].length_mm > 1.0,
                "expected ray hit with >= 1 span of length > 1 mm, got {r:?}"
            );
        }
        (StockCaliperMatrixProbe::RayMiss, StockCaliperReport::Ray(r)) => {
            ensure_step!(
                !r.hit && r.span_count == 0,
                "expected RayMiss (hit == false, span_count == 0) outside stock, got {r:?}"
            );
        }
        (StockCaliperMatrixProbe::GrooveHit, StockCaliperReport::GrooveSection(g)) => {
            ensure_step!(
                g.groove_depth_mm > 1.5 && g.top_width_mm > g.bottom_width_mm,
                "expected V-groove on Tri-Dexel with depth > 1.5 mm and top > bottom width, got {g:?}"
            );
        }
        other => {
            return Err(StepError::Assertion(format!(
                "unexpected caliper matrix report variant for {probe:?}: {other:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_caliper_matrix_probe(
    world: &mut BddWorld,
    probe: StockCaliperMatrixProbe,
) -> Result<(), StepError> {
    let res = require_state!(
        world
            .simulation
            .oriented_caliper
            .last_caliper_result
            .as_ref()
    );
    verify_caliper_matrix_probe_result(probe, res)
}

fn given_simulated_caliper_fault_fixture(
    world: &mut BddWorld,
    fault: StockCaliperMatrixFault,
) -> Result<(), StepError> {
    let engine = match fault {
        StockCaliperMatrixFault::GrooveOnCylindrical
        | StockCaliperMatrixFault::RotaryZonesEmpty
        | StockCaliperMatrixFault::RotaryZonesInverted => UserSimEngine::Rotary4Axis,
        StockCaliperMatrixFault::RotaryZonesOnTridexel => UserSimEngine::Volumetric3d,
        StockCaliperMatrixFault::RotaryZonesOnHeightfield
        | StockCaliperMatrixFault::GrooveZeroLength
        | StockCaliperMatrixFault::GrooveMissStock => UserSimEngine::TopDown25d,
    };
    build_and_simulate_caliper_fixture(world, engine, false)
}

fn when_submit_caliper_matrix_fault(
    world: &mut BddWorld,
    fault: StockCaliperMatrixFault,
) -> Result<(), StepError> {
    let probe = match fault {
        StockCaliperMatrixFault::GrooveOnCylindrical => StockCaliperProbe::GrooveSection {
            start_xy_wcs: [0.0, -10.0],
            end_xy_wcs: [0.0, 10.0],
            z_ref_wcs: 0.0,
        },
        StockCaliperMatrixFault::RotaryZonesOnHeightfield
        | StockCaliperMatrixFault::RotaryZonesOnTridexel => StockCaliperProbe::RotaryUZones {
            zones: vec![RotaryUZoneSpec {
                u_min_mm: -10.0,
                u_max_mm: 10.0,
            }],
            tolerance_mm: 0.05,
        },
        StockCaliperMatrixFault::GrooveZeroLength => StockCaliperProbe::GrooveSection {
            start_xy_wcs: [0.0, 0.0],
            end_xy_wcs: [0.0, 0.0],
            z_ref_wcs: 0.0,
        },
        StockCaliperMatrixFault::GrooveMissStock => StockCaliperProbe::GrooveSection {
            start_xy_wcs: [300.0, 300.0],
            end_xy_wcs: [320.0, 300.0],
            z_ref_wcs: 0.0,
        },
        StockCaliperMatrixFault::RotaryZonesEmpty => StockCaliperProbe::RotaryUZones {
            zones: Vec::new(),
            tolerance_mm: 0.05,
        },
        StockCaliperMatrixFault::RotaryZonesInverted => StockCaliperProbe::RotaryUZones {
            zones: vec![RotaryUZoneSpec {
                u_min_mm: 10.0,
                u_max_mm: -10.0,
            }],
            tolerance_mm: 0.05,
        },
    };
    let setup_idx = world.active_setup_idx;
    let res =
        world.query_with_driver(|drv, env| drv.probe_simulated_stock(env, setup_idx, probe))?;
    world.simulation.oriented_caliper.last_caliper_result = Some(res);
    Ok(())
}

/// Verifies invalid or engine-unsupported stock caliper fault queries return a matching error.
pub fn verify_caliper_matrix_fault_rejected(
    fault: StockCaliperMatrixFault,
    res: &Result<StockCaliperReport, QueryError>,
) -> Result<(), StepError> {
    let err = match res {
        Ok(rep) => {
            return Err(StepError::Assertion(format!(
                "expected caliper fault {fault:?} to be rejected, but succeeded with {rep:?}"
            )));
        }
        Err(e) => e,
    };
    let msg = err.to_string().to_ascii_lowercase();
    let matched = match fault {
        StockCaliperMatrixFault::GrooveOnCylindrical
        | StockCaliperMatrixFault::RotaryZonesOnHeightfield
        | StockCaliperMatrixFault::RotaryZonesOnTridexel => {
            msg.contains("unsupported") || msg.contains("requires")
        }
        StockCaliperMatrixFault::GrooveZeroLength => msg.contains("distinct"),
        StockCaliperMatrixFault::GrooveMissStock => msg.contains("did not intersect"),
        StockCaliperMatrixFault::RotaryZonesEmpty => {
            msg.contains("at least one") || msg.contains("requires exactly one probe flag")
        }
        StockCaliperMatrixFault::RotaryZonesInverted => msg.contains("u_min_mm"),
    };
    ensure_step!(
        matched,
        "expected caliper rejection matching {fault:?}, got '{err}'"
    );
    Ok(())
}

fn then_verify_caliper_matrix_fault_rejected(
    world: &mut BddWorld,
    fault: StockCaliperMatrixFault,
) -> Result<(), StepError> {
    let res = require_state!(
        world
            .simulation
            .oriented_caliper
            .last_caliper_result
            .as_ref()
    );
    verify_caliper_matrix_fault_rejected(fault, res)
}
