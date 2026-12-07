//! Core 4th-axis rotary BDD steps: shared rotary stock simulation `When` step
//! plus scenarios R1–R5 (2-linear+rotary, wrapped 2D pocket, indexed 3+1 four flats,
//! simultaneous 4th-axis helical flutes, and simultaneous-on-2-linear rejection).

use chip_cad::{CadDocument, MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, HeightReference, HeightSpec, Operation, OperationKind,
    OperationRotaryMode, Rotary4AxisPattern, RotaryAxisKind, RotaryCutDirection, RotaryDriveMode,
    RotaryPatternMode, RotaryTiltMode, SegmentMotion3D, Setup, StockAxis, StockConfig,
    StrategyParams, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::{sample_helical_flute_shaft_stl_bytes, sample_rotary_shaft_stl_bytes};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, ToolpathCache, compute_sha256_hex};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{
        cached_toolpath, find_starter_ball_endmill, find_starter_flat_endmill,
        generate_for_project, make_centered_rect_sketch, make_single_setup_project,
        simulate_project_setup, simulate_setup_for_world, sketch_layer_all,
    },
    world::BddWorld,
};

use super::{
    state::{
        IndexedFourFlatsState, Rotary2LinearAxesState, Rotary4AxisHelicalState, WrapPocketState,
    },
    verify::{verify_indexed_rotary_retract_and_angle, verify_rotary_centerline_lock},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Shared reusable rotary stock simulation & assertion steps
    reg.when(
        "I run 4th-axis rotary stock simulation for the setup",
        when_run_rotary_stock_simulation_for_setup,
    );
    reg.then(
        "every 2-linear-plus-rotary move stays locked to the rotary centerline",
        then_rotary_2linear_centerline_locked,
    );
    reg.then(
        "4th-axis rotary stock simulation removes substantial stock material",
        then_rotary_sim_removes_substantial_material,
    );

    // R1
    reg.given(
        "a 2-linear-plus-rotary setup with a 3D rotary shaft inside cylindrical stock configured for continuous spiral and axial-parallel machining across rotary axes",
        given_rotary_2linear_axes,
    );

    // R2
    reg.given(
        "a 2-linear-plus-rotary setup with a wrapped 2D rectangular pocket sketch on cylindrical stock",
        given_wrapped_2d_pocket,
    );
    reg.then(
        "the wrapped pocket spans the expected rotary angle and cut radius while removing stock material",
        then_wrapped_2d_pocket_span_and_removal,
    );

    // R3
    reg.given(
        "a 4th-axis rotary setup with a 3D rotary shaft and indexed 3+1 pocket operations across all four shaft faces",
        given_indexed_four_flats,
    );
    reg.then(
        "every indexed operation emits its rotary index angle and retracts to rotary clearance at entry and exit",
        then_indexed_four_flats_angles_and_retracts,
    );

    // R4
    reg.given(
        "a simultaneous 4th-axis setup with a helical flute shaft configured for auto-tilt spiral and offset flowline machining across rotary axes",
        given_rotary_4axis_helical,
    );
    reg.then(
        "the simultaneous 4th-axis passes move smoothly off the rotary centerline across rotary axes",
        then_rotary_4axis_helical_off_centerline,
    );
    reg.then(
        "the fixed-offset helical flowline honors the configured lateral offset",
        then_rotary_4axis_helical_lateral_offset,
    );

    // R5
    reg.given(
        "a centerline-locked 2-linear-plus-rotary setup containing a simultaneous 4th-axis operation",
        given_sim4ax_on_2linear_setup,
    );
}

// ── Shared reusable rotary stock simulation step ─────────────────────────────────────────────────

fn when_run_rotary_stock_simulation_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = super::try_run_rotary_sim(world) {
        return res;
    }
    if let Some(res) = crate::steps::orientation_workholding::try_sim_encroaching_rotary_pass(world)
    {
        return res;
    }
    if let Some(res) = crate::steps::simulation::try_sim_rotary_case(world) {
        return res;
    }
    if world.simulation.enable_surface_finish {
        return crate::steps::simulation::run_rotary_surface_finish_sim(world);
    }

    let engines: &[SimEngineKind] = if world.cam_rotary.sim_both_engines {
        &[SimEngineKind::Heightmap, SimEngineKind::TriDexel]
    } else {
        &[SimEngineKind::Heightmap]
    };

    let setup_idx = world.active_setup_idx;
    let mut results = Vec::with_capacity(engines.len());
    for &engine in engines {
        let sim = simulate_setup_for_world(
            world,
            setup_idx,
            SimResolution::Standard,
            engine,
            SimVerificationConfig::default(),
        )?;
        results.push(sim);
    }
    world.driver_sim_results = results;
    Ok(())
}

// ── Scenario R1: 2-linear-plus-rotary across X and Y axes ────────────────────────────────────────

fn given_rotary_2linear_axes(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.0, 44.0, 0.5);
    let clearance_offset = world
        .rng
        .f64_step("clearance_radial_offset_mm", 10.0, 14.0, 1.0);
    let spiral_stepover = world.rng.f64_step("spiral_stepover_mm", 1.5, 2.0, 0.25);
    let stepdown = world.rng.f64_step("max_stepdown_mm", 2.5, 3.5, 0.5);

    let mut setup_x = Setup::new("setup_rot_x", "Rotary Shaft X/A", WorkOffsetSlot::G54);
    setup_x.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup_x.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_x.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_x.rotary.axis = RotaryAxisKind::XAxis;
    setup_x.rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset);
    let resolved_x = setup_x
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup_x: {e}")))?;

    let mut setup_y = Setup::new("setup_rot_y", "Rotary Shaft Y/B", WorkOffsetSlot::G54);
    setup_y.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 1,
        extra_z_rot_deg: 0.0,
    };
    setup_y.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup_y.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_y.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_y.rotary.axis = RotaryAxisKind::YAxis;
    setup_y.rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset);
    let resolved_y = setup_y
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup_y: {e}")))?;

    let mut op_spiral = Operation::new(
        "op_rot_spiral",
        "Rotary Spiral",
        OperationKind::Rotary2Linear,
    );
    op_spiral.tool_id = Some(ball_6mm.id.clone());
    op_spiral.passes.multiple_depths = true;
    op_spiral.passes.max_stepdown = ParamLength::from_mm(stepdown);
    if let StrategyParams::Rotary2Linear(p) = op_spiral.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.stepover = ParamLength::from_mm(spiral_stepover);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
        p.angular_sample_deg = 5.0;
        p.axial_sample_step = ParamLength::from_mm(1.0);
    }

    let mut op_axial = Operation::new(
        "op_rot_axial",
        "Rotary Axial Parallel",
        OperationKind::Rotary2Linear,
    );
    op_axial.tool_id = Some(ball_6mm.id.clone());
    if let StrategyParams::Rotary2Linear(p) = op_axial.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.stepover = ParamLength::from_mm(3.0);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
        p.angular_sample_deg = 5.0;
        p.axial_sample_step = ParamLength::from_mm(1.0);
    }

    world.cam_rotary.rotary_2lin_axes = Some(Rotary2LinearAxesState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_x_cfg: setup_x,
        setup_y_cfg: setup_y,
        setup_x: resolved_x,
        setup_y: resolved_y,
        op_spiral,
        op_axial,
        proj_x: None,
        cache_x: ToolpathCache::new(16),
        proj_y: None,
        cache_y: ToolpathCache::new(16),
        tp_x_spiral: None,
        tp_x_axial: None,
        tp_y_spiral: None,
        sim_x_removed_mm3: 0.0,
        sim_y_removed_mm3: 0.0,
    });
    Ok(())
}

pub(super) fn when_gen_rotary_2linear_axes(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_2lin_axes
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_2lin_axes".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));

    let mut proj_x = make_single_setup_project(
        "Rotary 2Lin X",
        model_ref,
        st.setup_x_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone(), st.op_axial.clone()],
    );
    let mut cache_x = ToolpathCache::new(16);
    let out_x = generate_for_project(world, &mut proj_x, &st.doc, 1, &mut cache_x, model_ref)?;
    if !out_x.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 2-linear X failed: {:?}",
            out_x.errors
        )));
    }
    let (_, tp_x_spiral) = cache_x
        .get_for_operation(&proj_x, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let (_, tp_x_axial) = cache_x
        .get_for_operation(&proj_x, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_axial".to_string()))?;

    let mut proj_y = make_single_setup_project(
        "Rotary 2Lin Y",
        model_ref,
        st.setup_y_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone()],
    );
    let mut cache_y = ToolpathCache::new(16);
    let out_y = generate_for_project(world, &mut proj_y, &st.doc, 1, &mut cache_y, model_ref)?;
    if !out_y.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 2-linear Y failed: {:?}",
            out_y.errors
        )));
    }
    let (_, tp_y_spiral) = cache_y
        .get_for_operation(&proj_y, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;

    st.proj_x = Some(proj_x);
    st.cache_x = cache_x;
    st.proj_y = Some(proj_y);
    st.cache_y = cache_y;
    st.tp_x_spiral = Some((*tp_x_spiral).clone());
    st.tp_x_axial = Some((*tp_x_axial).clone());
    st.tp_y_spiral = Some((*tp_y_spiral).clone());
    world.cam_rotary.rotary_2lin_axes = Some(st);
    Ok(())
}

pub(super) fn when_sim_rotary_2linear_axes(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_2lin_axes
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_2lin_axes".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    let proj_x = st
        .proj_x
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_x".to_string()))?;
    let proj_y = st
        .proj_y
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_y".to_string()))?;

    let sim_x = simulate_project_setup(
        world,
        proj_x,
        &st.doc,
        &st.cache_x,
        model_ref,
        SimEngineKind::Heightmap,
    )?;
    let sim_y = simulate_project_setup(
        world,
        proj_y,
        &st.doc,
        &st.cache_y,
        model_ref,
        SimEngineKind::Heightmap,
    )?;

    st.sim_x_removed_mm3 = sim_x.removed_volume_mm3;
    st.sim_y_removed_mm3 = sim_y.removed_volume_mm3;
    world.driver_sim_results = vec![sim_x, sim_y];
    world.cam_rotary.rotary_2lin_axes = Some(st);
    Ok(())
}

fn then_rotary_2linear_centerline_locked(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_rotary.rotary_2lin_axes.is_some() {
        return then_rotary_2linear_axes_centerline_locked(world);
    }
    then_wrapped_2d_pocket_centerline_locked(world)
}

fn then_rotary_sim_removes_substantial_material(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_rotary.rotary_2lin_axes.is_some() {
        return then_rotary_2linear_axes_removes_material(world);
    }
    if world.cam_rotary.indexed_four_flats.is_some() {
        return then_indexed_four_flats_removes_material(world);
    }
    if world.cam_rotary.rotary_4ax_helical.is_some() {
        return then_rotary_4axis_helical_removes_material(world);
    }
    super::rotary_hardening::then_box_stock_rotary_removes_material(world)
}

fn then_rotary_2linear_axes_centerline_locked(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_2lin_axes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_2lin_axes".to_string()))?;
    let rot_x = st
        .setup_x
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_x.rotary".to_string()))?;
    let rot_y = st
        .setup_y
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_y.rotary".to_string()))?;
    let tp_xs = st
        .tp_x_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let tp_xa = st
        .tp_x_axial
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_axial".to_string()))?;
    let tp_ys = st
        .tp_y_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;

    if tp_xs.segments_wcs.len() <= 150 {
        return Err(StepError::Assertion(format!(
            "spiral should produce dense rotary motion, got {}",
            tp_xs.segments_wcs.len()
        )));
    }
    verify_rotary_centerline_lock(tp_xs, RotaryAxisKind::XAxis, rot_x.center_wcs, 1e-9)?;
    verify_rotary_centerline_lock(tp_xa, RotaryAxisKind::XAxis, rot_x.center_wcs, 1e-9)?;
    verify_rotary_centerline_lock(tp_ys, RotaryAxisKind::YAxis, rot_y.center_wcs, 1e-9)
}

fn then_rotary_2linear_axes_removes_material(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_2lin_axes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_2lin_axes".to_string()))?;
    if st.sim_x_removed_mm3 <= 1_200.0 || st.sim_y_removed_mm3 <= 1_000.0 {
        return Err(StepError::Assertion(format!(
            "expected substantial rotary stock removal (X={:.1}, Y={:.1} mm³)",
            st.sim_x_removed_mm3, st.sim_y_removed_mm3
        )));
    }
    Ok(())
}

// ── Scenario R2: Wrapped 2D rectangular pocket ───────────────────────────────────────────────────

fn given_wrapped_2d_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let wrap_r = world.rng.f64_step("wrap_radius_mm", 18.0, 23.0, 1.0);
    let pocket_w = world.rng.f64_step("pocket_axial_w_mm", 18.0, 26.0, 2.0);
    let pocket_h = world.rng.f64_step("pocket_arc_h_mm", 16.0, 22.0, 2.0);
    let pocket_depth = world.rng.f64_step("pocket_depth_mm", 1.5, 2.5, 0.5);
    let clr_offset = world.rng.f64_step("clearance_offset_mm", 8.0, 12.0, 1.0);

    let flat_small = find_starter_flat_endmill(1.0, 3.9)?;
    let tool_r = 0.5 * flat_small.geometry.cutting_diameter_mm();

    let mut project = ProjectDocument::new("Wrapped Cylinder Pocket");
    project.tools.push(flat_small.clone());
    let setup = &mut project.setups[0];
    setup.id = "setup_wrap_2d".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(2.0 * wrap_r),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);

    let sk = make_centered_rect_sketch(
        "sk_wrap_slot",
        "Wrap Slot",
        &setup.id,
        0.0,
        0.0,
        pocket_w,
        pocket_h,
    );
    project.sketches.push(sk);

    let mut op = Operation::new("op_wrap_pocket", "Wrapped Slot", OperationKind::Pocket2D);
    op.tool_id = Some(flat_small.id.clone());
    op.selections.push(sketch_layer_all("sk_wrap_slot"));
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -pocket_depth);
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(wrap_r),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    project.setups[0].operations.push(op);

    let cad_doc = CadDocument::empty();
    let resolved = project.setups[0]
        .resolve_with_sketches(&cad_doc, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve wrap setup: {e}")))?;
    let resolved_rotary = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("missing resolved rotary config".to_string()))?;

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.wrap_pocket = Some(WrapPocketState {
        wrap_radius_mm: wrap_r,
        pocket_arc_height_mm: pocket_h,
        pocket_depth_mm: pocket_depth,
        tool_radius_mm: tool_r,
        resolved_rotary,
    });
    Ok(())
}

fn then_wrapped_2d_pocket_centerline_locked(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .wrap_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wrap_pocket".to_string()))?;
    let tp = cached_toolpath(world, 0, 0, "wrapped pocket toolpath")?;

    verify_rotary_centerline_lock(
        &tp,
        RotaryAxisKind::XAxis,
        st.resolved_rotary.center_wcs,
        1e-9,
    )
}

fn then_wrapped_2d_pocket_span_and_removal(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .wrap_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wrap_pocket".to_string()))?;
    let tp = cached_toolpath(world, 0, 0, "wrapped pocket toolpath")?;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("wrapped pocket sim".to_string()))?;

    let mut min_deg = f64::INFINITY;
    let mut max_deg = f64::NEG_INFINITY;
    let mut min_r = f64::INFINITY;
    for seg in &tp.segments_wcs {
        min_deg = min_deg.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
        max_deg = max_deg.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
        min_r = min_r
            .min(seg.start_wcs.z - st.resolved_rotary.center_wcs.z)
            .min(seg.end_wcs.z - st.resolved_rotary.center_wcs.z);
    }

    let expected_deg =
        ((0.5 * st.pocket_arc_height_mm - st.tool_radius_mm) / st.wrap_radius_mm).to_degrees();
    if (max_deg - expected_deg).abs() >= 1.2 || (min_deg + expected_deg).abs() >= 1.2 {
        return Err(StepError::Assertion(format!(
            "expected wrapped angular span ±{expected_deg:.2}°, got [{min_deg:.2}°, {max_deg:.2}°]"
        )));
    }
    let expected_floor_r = st.wrap_radius_mm - st.pocket_depth_mm;
    if (min_r - expected_floor_r).abs() >= 0.06 {
        return Err(StepError::Assertion(format!(
            "expected wrapped cut floor radius {expected_floor_r:.3} mm, got {min_r:.3} mm"
        )));
    }
    if sim.removed_volume_mm3 <= 300.0 {
        return Err(StepError::Assertion(format!(
            "expected > 300 mm³ removed by wrapped pocket, got {:.1}",
            sim.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Scenario R3: Indexed 3+1 across four shaft faces ─────────────────────────────────────────────

fn given_indexed_four_flats(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let cad_doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;

    let clr_offset = world.rng.f64_step("clearance_offset_mm", 10.0, 14.0, 1.0);
    let stepdown = world.rng.f64_step("stepdown_mm", 1.8, 2.4, 0.2);
    let cut_depth = world.rng.f64_step("flat_cut_depth_mm", 4.4, 5.0, 0.2);

    let mut project = ProjectDocument::new("Indexed Four Flats");
    let sha = compute_sha256_hex(&stl);
    project
        .models
        .push(ModelEntry::new("model_1", "rotary_shaft.stl", &sha));
    world.set_primary_model_bytes("rotary_shaft.stl", stl);
    project.tools.push(flat_6mm.clone());
    let setup = &mut project.setups[0];
    setup.id = "setup_idx_3p1".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);

    let sk = make_centered_rect_sketch(
        "sk_flats",
        "Wrench Flats",
        &setup.id,
        -15.5,
        0.0,
        18.0,
        36.0,
    );
    project.sketches.push(sk);

    let angles = vec![0.0_f64, 90.0, 180.0, 270.0];
    for (idx, &angle_deg) in angles.iter().enumerate() {
        let mut op = Operation::new(
            format!("op_flat_{idx}"),
            format!("Indexed Flat {angle_deg:.0}°"),
            OperationKind::Pocket2D,
        );
        op.tool_id = Some(flat_6mm.id.clone());
        op.selections.push(sketch_layer_all("sk_flats"));
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.5);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(stepdown);
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        project.setups[0].operations.push(op);
    }

    let resolved = project.setups[0]
        .resolve_with_sketches(&cad_doc, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve indexed setup: {e}")))?;
    let rot = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("missing resolved rotary".to_string()))?;
    let safe_z = rot.center_wcs.z + rot.clearance_radius_mm;

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.indexed_four_flats = Some(IndexedFourFlatsState {
        expected_angles_deg: angles,
        safe_z_wcs: safe_z,
    });
    Ok(())
}

fn then_indexed_four_flats_angles_and_retracts(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .indexed_four_flats
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed_four_flats".to_string()))?;

    for (idx, &angle_deg) in st.expected_angles_deg.iter().enumerate() {
        let tp = cached_toolpath(world, 0, idx, &format!("indexed op {idx} toolpath"))?;
        verify_indexed_rotary_retract_and_angle(&tp, angle_deg, st.safe_z_wcs)?;
    }
    Ok(())
}

fn then_indexed_four_flats_removes_material(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("indexed sim".to_string()))?;
    if sim.removed_volume_mm3 <= 2_500.0 {
        return Err(StepError::Assertion(format!(
            "expected substantial removal across four indexed flats, got {:.1} mm³",
            sim.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Scenario R4: Simultaneous 4th-axis off-centerline helical flutes ─────────────────────────────

fn given_rotary_4axis_helical(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_helical_flute_shaft_stl_bytes();
    let doc = load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load helical flute shaft: {e}")))?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.5, 43.5, 0.5);
    let max_tilt = world.rng.f64_step("max_tilt_deg", 16.0, 20.0, 1.0);
    let lateral_off = world.rng.f64_step("lateral_offset_mm", 2.0, 3.0, 0.25);
    let stepover = world.rng.f64_step("spiral_stepover_mm", 1.8, 2.2, 0.2);
    let clr_offset = world.rng.f64_step("clearance_offset_mm", 10.0, 14.0, 1.0);

    let mut setup_x = Setup::new("s_4ax_x", "Simultaneous 4-Axis X/A", WorkOffsetSlot::G54);
    setup_x.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_x.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_x.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_x.rotary.axis = RotaryAxisKind::XAxis;
    setup_x.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
    let resolved_x = setup_x
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax setup_x: {e}")))?;

    let mut setup_y = Setup::new("s_4ax_y", "Simultaneous 4-Axis Y/B", WorkOffsetSlot::G54);
    setup_y.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 1,
        extra_z_rot_deg: 0.0,
    };
    setup_y.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_y.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_y.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_y.rotary.axis = RotaryAxisKind::YAxis;
    setup_y.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
    let resolved_y = setup_y
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax setup_y: {e}")))?;

    let mut op_spiral = Operation::new(
        "op_4ax_spiral",
        "Simultaneous 4-Axis Spiral",
        OperationKind::Rotary4AxisSim,
    );
    op_spiral.tool_id = Some(ball_6mm.id.clone());
    op_spiral.passes.multiple_depths = true;
    op_spiral.passes.max_stepdown = ParamLength::from_mm(3.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_spiral.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = max_tilt;
        p.tilt_smoothing_window = 3;
        p.stepover = ParamLength::from_mm(stepover);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
    }

    let mut op_flow = Operation::new(
        "op_4ax_flow",
        "Simultaneous 4-Axis Flowline",
        OperationKind::Rotary4AxisSim,
    );
    op_flow.tool_id = Some(ball_6mm.id.clone());
    op_flow.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_flow.strategy_mut() {
        p.pattern = Rotary4AxisPattern::HelicalFlowline;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.tilt_mode = RotaryTiltMode::FixedLateralOffset;
        p.lateral_offset = ParamLength::from_mm(lateral_off);
        p.stepover = ParamLength::from_mm(4.0);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
    }

    world.cam_rotary.rotary_4ax_helical = Some(Rotary4AxisHelicalState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_x_cfg: setup_x,
        setup_y_cfg: setup_y,
        setup_x: resolved_x,
        setup_y: resolved_y,
        op_spiral,
        op_flow,
        lateral_offset_mm: lateral_off,
        proj_x: None,
        cache_x: ToolpathCache::new(16),
        proj_y: None,
        cache_y: ToolpathCache::new(16),
        tp_x_spiral: None,
        tp_x_flow: None,
        tp_y_spiral: None,
        sim_x_removed_mm3: 0.0,
    });
    Ok(())
}

pub(super) fn when_gen_rotary_4axis_helical(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_4ax_helical
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_4ax_helical".to_string()))?;

    let model_ref = Some(("helical_flute_shaft.stl", st.stl_bytes.as_slice()));

    let mut proj_x = make_single_setup_project(
        "Rotary 4Ax X",
        model_ref,
        st.setup_x_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone(), st.op_flow.clone()],
    );
    let mut cache_x = ToolpathCache::new(16);
    let out_x = generate_for_project(world, &mut proj_x, &st.doc, 1, &mut cache_x, model_ref)?;
    if !out_x.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 4ax X failed: {:?}",
            out_x.errors
        )));
    }
    let (_, tp_x_spiral) = cache_x
        .get_for_operation(&proj_x, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let (_, tp_x_flow) = cache_x
        .get_for_operation(&proj_x, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_flow".to_string()))?;

    let mut proj_y = make_single_setup_project(
        "Rotary 4Ax Y",
        model_ref,
        st.setup_y_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone()],
    );
    let mut cache_y = ToolpathCache::new(16);
    let out_y = generate_for_project(world, &mut proj_y, &st.doc, 1, &mut cache_y, model_ref)?;
    if !out_y.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 4ax Y failed: {:?}",
            out_y.errors
        )));
    }
    let (_, tp_y_spiral) = cache_y
        .get_for_operation(&proj_y, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;

    st.proj_x = Some(proj_x);
    st.cache_x = cache_x;
    st.proj_y = Some(proj_y);
    st.cache_y = cache_y;
    st.tp_x_spiral = Some((*tp_x_spiral).clone());
    st.tp_x_flow = Some((*tp_x_flow).clone());
    st.tp_y_spiral = Some((*tp_y_spiral).clone());
    world.cam_rotary.rotary_4ax_helical = Some(st);
    Ok(())
}

pub(super) fn when_sim_rotary_4axis_helical(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_4ax_helical
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_4ax_helical".to_string()))?;

    let model_ref = Some(("helical_flute_shaft.stl", st.stl_bytes.as_slice()));
    let proj_x = st
        .proj_x
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_x".to_string()))?;
    let proj_y = st
        .proj_y
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_y".to_string()))?;

    let sim_x = simulate_project_setup(
        world,
        proj_x,
        &st.doc,
        &st.cache_x,
        model_ref,
        SimEngineKind::Heightmap,
    )?;
    let sim_y = simulate_project_setup(
        world,
        proj_y,
        &st.doc,
        &st.cache_y,
        model_ref,
        SimEngineKind::Heightmap,
    )?;

    st.sim_x_removed_mm3 = sim_x.removed_volume_mm3;
    world.driver_sim_results = vec![sim_x, sim_y];
    world.cam_rotary.rotary_4ax_helical = Some(st);
    Ok(())
}

fn then_rotary_4axis_helical_off_centerline(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_4ax_helical
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_4ax_helical".to_string()))?;
    let rot_x = st
        .setup_x
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_x.rotary".to_string()))?;
    let rot_y = st
        .setup_y
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_y.rotary".to_string()))?;
    let tp_xs = st
        .tp_x_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let tp_ys = st
        .tp_y_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;

    let mut max_abs_y = 0.0_f64;
    let mut max_dy_cut = 0.0_f64;
    for seg in &tp_xs.segments_wcs {
        max_abs_y = max_abs_y
            .max((seg.start_wcs.y - rot_x.center_wcs.y).abs())
            .max((seg.end_wcs.y - rot_x.center_wcs.y).abs());
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            max_dy_cut = max_dy_cut.max((seg.end_wcs.y - seg.start_wcs.y).abs());
        }
    }
    if max_abs_y <= 1.2 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis X/A auto-tilt did not move off centerline: max |Y|={max_abs_y:.3}"
        )));
    }
    if max_dy_cut >= 2.5 {
        return Err(StepError::Assertion(format!(
            "smoothed cross-axis step too abrupt: max |dY|={max_dy_cut:.3}"
        )));
    }

    let max_abs_x = tp_ys
        .segments_wcs
        .iter()
        .map(|s| {
            (s.start_wcs.x - rot_y.center_wcs.x)
                .abs()
                .max((s.end_wcs.x - rot_y.center_wcs.x).abs())
        })
        .fold(0.0_f64, f64::max);
    if max_abs_x <= 1.2 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis Y/B auto-tilt did not move off centerline: max |X|={max_abs_x:.3}"
        )));
    }
    Ok(())
}

fn then_rotary_4axis_helical_lateral_offset(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_4ax_helical
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_4ax_helical".to_string()))?;
    let rot_x = st
        .setup_x
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_x.rotary".to_string()))?;
    let tp_xf = st
        .tp_x_flow
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_flow".to_string()))?;

    let expected_y = rot_x.center_wcs.y + st.lateral_offset_mm;
    if !tp_xf
        .segments_wcs
        .iter()
        .all(|s| (s.start_wcs.y - expected_y).abs() < 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "fixed lateral offset flowline did not stay at Y={expected_y:.3}"
        )));
    }
    Ok(())
}

fn then_rotary_4axis_helical_removes_material(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_4ax_helical
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_4ax_helical".to_string()))?;
    if st.sim_x_removed_mm3 <= 2_000.0 {
        return Err(StepError::Assertion(format!(
            "expected substantial helical flute removal, got {:.1} mm³",
            st.sim_x_removed_mm3
        )));
    }
    Ok(())
}

// ── Scenario R5: Simultaneous 4th-axis rejected on 2-linear-plus-rotary setup ────────────────────

fn given_sim4ax_on_2linear_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_helical_flute_shaft_stl_bytes();
    let doc = load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load helical shaft: {e}")))?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 40.0, 46.0, 1.0);
    let use_y = world.rng.bool_choice("use_y_rotary_axis");

    let mut setup = Setup::new("s_2lin_reject", "2-Linear Only", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: if use_y { StockAxis::Y } else { StockAxis::X },
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup.rotary.axis = if use_y {
        RotaryAxisKind::YAxis
    } else {
        RotaryAxisKind::XAxis
    };
    let _resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 2-linear setup: {e}")))?;

    let mut op = Operation::new(
        "op_4ax_reject",
        "Simultaneous 4-Axis Spiral",
        OperationKind::Rotary4AxisSim,
    );
    op.tool_id = Some(ball_6mm.id.clone());
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
    }

    let proj = make_single_setup_project(
        "Rotary Reject",
        Some(("helical_flute_shaft.stl", stl.as_slice())),
        setup,
        Vec::new(),
        vec![ball_6mm],
        vec![op],
    );
    world.set_primary_model_bytes("helical_flute_shaft.stl", stl);
    world.project = Some(proj);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.last_gen_errors.clear();
    Ok(())
}

pub(super) fn then_rotary_reject_invalid_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let err_msg = world
        .cam_2d
        .last_gen_errors
        .first()
        .map(|(_, m)| m.as_str());
    match err_msg {
        Some(msg)
            if msg
                .to_ascii_lowercase()
                .contains("invalid 4th-axis rotary configuration")
                || msg.to_ascii_lowercase().contains("simultaneous") =>
        {
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected InvalidRotarySetup error, got {other:?}"
        ))),
    }
}
