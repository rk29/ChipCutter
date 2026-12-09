//! Core 4th-axis rotary BDD steps: shared rotary stock simulation `When` step
//! plus scenarios R1–R5 (2-linear+rotary, wrapped 2D pocket, indexed 3+1 four flats,
//! simultaneous 4th-axis helical flutes, and simultaneous-on-2-linear rejection).

use chip_cam::{RotaryAxisKind, SegmentMotion3D};
use chip_project::ToolpathCache;
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{
        cached_toolpath, generate_for_project, make_single_setup_project, simulate_project_setup,
        simulate_setup_for_world_with,
    },
    world::BddWorld,
};

use super::verify::{verify_indexed_rotary_retract_and_angle, verify_rotary_centerline_lock};

pub(super) fn register(reg: &mut StepRegistry) {
    // Shared reusable rotary stock simulation & assertion steps
    reg.then(
        "every 2-linear-plus-rotary move stays locked to the rotary centerline",
        then_rotary_2linear_centerline_locked,
    );
    reg.then(
        "4th-axis rotary stock simulation removes substantial stock material",
        then_rotary_sim_removes_substantial_material,
    );

    // R2
    reg.then(
        "the wrapped pocket spans the expected rotary angle and cut radius while removing stock material",
        then_wrapped_2d_pocket_span_and_removal,
    );

    // R3
    reg.then(
        "every indexed operation emits its rotary index angle and retracts to rotary clearance at entry and exit",
        then_indexed_four_flats_angles_and_retracts,
    );

    // R4
    reg.then(
        "the simultaneous 4th-axis passes move smoothly off the rotary centerline across rotary axes",
        then_rotary_4axis_helical_off_centerline,
    );
    reg.then(
        "the fixed-offset helical flowline honors the configured lateral offset",
        then_rotary_4axis_helical_lateral_offset,
    );
}

// ── Shared reusable rotary stock simulation step ─────────────────────────────────────────────────

pub(crate) fn when_run_rotary_stock_simulation_for_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
    if world.cursor.sim_plan.surface_finish {
        return crate::steps::simulation::run_rotary_surface_finish_sim(world);
    }

    let engines: Vec<SimEngineKind> =
        if let Some(preferred) = world.cursor.sim_plan.preferred_engine {
            vec![preferred]
        } else if world.cam_rotary.sim_both_engines {
            vec![SimEngineKind::Heightmap, SimEngineKind::TriDexel]
        } else {
            vec![SimEngineKind::Heightmap]
        };

    let setup_idx = world.active_setup_idx;
    let sim_plan = world.cursor.sim_plan.clone();
    let res = sim_plan
        .preferred_resolution
        .unwrap_or(SimResolution::Standard);
    let mut results = Vec::with_capacity(engines.len());
    for engine in engines {
        let sim = simulate_setup_for_world_with(
            world,
            setup_idx,
            res,
            engine,
            SimVerificationConfig::default(),
            |req| {
                crate::builders::world_context::apply_sim_plan_to_request(&sim_plan, req);
                req.engine = engine;
            },
        )?;
        results.push(sim);
    }
    world.driver_sim_results = results;
    Ok(())
}

// ── Scenario R1: 2-linear-plus-rotary across X and Y axes ────────────────────────────────────────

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
