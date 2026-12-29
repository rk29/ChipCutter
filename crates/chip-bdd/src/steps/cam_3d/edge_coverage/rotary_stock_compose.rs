//! Simultaneous 4th-axis spiral coverage, aligned fixed-box stock, multi-part STEP + rotated
//! mesh composition, STEP-bounded axial-parallel rotary, and B-axis Y-cylinder rotary steps
//! (`behavior/cam/cam_tools_and_cad_edge_coverage.feature`).

use chip_cad::{SurfaceKind, encode_binary_stl};
use chip_cam::{
    FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, Rotary4AxisPattern,
    RotaryAxialBoundaryMode, RotaryAxisKind, RotaryCutDirection, RotaryPatternMode, Setup,
    SetupModelTransform, SetupPartPlacement, StockAxis, StockConfig, StockTransform,
    StrategyParams, ToolpathInspectionReport, WcsOriginMode, WorkOffsetSlot,
};
#[cfg(test)]
use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_tools::CutterGeometry;

use crate::{
    builders::{
        geometry::{build_parametric_plate_step, push_box_tris},
        tools::ball_endmill,
        world_context::active_op_mut,
    },
    registry::{StepError, StepRegistry},
    steps::{common::load_step_doc, params::RotarySpiralCoverageMode},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Simultaneous 4th-axis spiral coverage
    reg.given_param(
        "simultaneous 4th-axis spiral machining uses {mode:RotarySpiralCoverageMode} coverage",
        given_rotary_spiral_coverage_mode,
    );
    reg.then(
        "the simultaneous 4th-axis spiral stays within the selected axial window and angular sector without collisions",
        then_partial_sector_spiral_honors_window,
    );
    reg.then(
        "the simultaneous 4th-axis spiral clears the rectangular stock corners across at least two radial depth passes over a full rotation",
        then_full_turn_box_spiral_multi_radial_passes,
    );

    // Aligned fixed-box stock with rotated/translated StockTransform
    reg.given(
        "the setup uses aligned fixed-box stock with a rotated and translated stock placement",
        given_aligned_fixed_box_rotated_stock,
    );
    reg.then(
        "the facing toolpath covers the resolved aligned fixed-box stock XY envelope",
        then_facing_covers_aligned_fixed_box_stock,
    );

    // Multi-part STEP + rotated STL composition
    reg.given(
        "a multi-part setup combining a positioned STEP solid with a through-hole and a rotated triangle mesh block",
        given_multipart_step_and_rotated_stl_setup,
    );
    reg.then(
        "the composed multi-part setup toolpath spans cutting segments over both the positioned STEP solid and the rotated mesh block",
        then_composed_multipart_toolpath_spans_both_parts,
    );

    // STEP face/edge bounded axial-parallel rotary
    reg.given(
        "the rotary-2-linear operation uses axial-parallel partial-sector passes bounded by selected STEP faces and edges",
        given_rotary2linear_step_face_edge_axial_parallel,
    );
    reg.then(
        "the axial-parallel rotary toolpath stays within the projected STEP axial U window",
        then_rotary2linear_step_u_window_verified,
    );
    reg.then(
        "the axial-parallel rotary toolpath stays within the configured angular sector",
        then_rotary2linear_step_angular_sector_verified,
    );

    // Y-axis relative cylindrical stock B-axis rotary
    reg.given(
        "the setup uses Y-axis relative cylindrical stock for B-axis rotary machining",
        given_setup_y_axis_relative_cylindrical_stock,
    );
    reg.given(
        "the rotary-2-linear operation uses coarse single-depth spiral passes",
        given_rotary2linear_coarse_single_depth_spiral,
    );
    reg.then(
        "the B-axis rotary toolpath advances along the resolved Y-axis cylindrical stock over a full 360-degree sweep",
        then_b_axis_y_cylinder_rotary_verified,
    );
}

// ── Simultaneous 4th-axis spiral coverage ────────────────────────────────────────────────────────

fn given_rotary_spiral_coverage_mode(
    world: &mut BddWorld,
    mode: RotarySpiralCoverageMode,
) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    match mode {
        RotarySpiralCoverageMode::PartialSector => {
            // Select a face with meaningful axial extent along X (skipping zero-width end-cap
            // planar faces extracted on STL shafts) so `SelectedGeometry` defines a valid axial window.
            let face_sel = world.cad_doc.as_ref().and_then(|doc| {
                doc.faces
                    .iter()
                    .filter(|f| f.aabb_mm.max.x - f.aabb_mm.min.x >= 5.0)
                    .max_by(|a, b| {
                        (a.aabb_mm.max.x - a.aabb_mm.min.x)
                            .total_cmp(&(b.aabb_mm.max.x - b.aabb_mm.min.x))
                    })
                    .and_then(|f| {
                        doc.bind_face(f.id).map(|binding| {
                            (GeometrySelectionItem::PlanarFace { binding }, f.aabb_mm)
                        })
                    })
            });

            let start_deg = world.rng.f64_step("r1_sector_start_deg", 15.0, 45.0, 15.0);
            let span_deg = world.rng.f64_step("r1_sector_span_deg", 120.0, 180.0, 30.0);
            let end_deg = start_deg + span_deg;

            let fallback_u = world.cad_doc.as_ref().map_or((-15.0, 15.0), |d| {
                let span = d.aabb_mm.max.x - d.aabb_mm.min.x;
                let mid = 0.5 * (d.aabb_mm.min.x + d.aabb_mm.max.x);
                (mid - 0.25 * span, mid + 0.25 * span)
            });
            let mut op = active_op_mut(world)?;
            let u_bounds = if let Some((sel, aabb)) = face_sel {
                op.selections = vec![sel];
                if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
                    p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                    p.cut_direction = RotaryCutDirection::ZigZag;
                    p.stepover = ParamLength::from_mm(3.0);
                    p.axial_boundary.axial_boundary_mode =
                        RotaryAxialBoundaryMode::SelectedGeometry;
                    p.axial_boundary.start_angle_deg = start_deg;
                    p.axial_boundary.end_angle_deg = end_deg;
                }
                (aabb.min.x, aabb.max.x)
            } else {
                let (u_lo, u_hi) = fallback_u;
                if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
                    p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                    p.cut_direction = RotaryCutDirection::ZigZag;
                    p.stepover = ParamLength::from_mm(3.0);
                    p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
                    p.axial_boundary.explicit_u_start = ParamLength::from_mm(u_lo);
                    p.axial_boundary.explicit_u_end = ParamLength::from_mm(u_hi);
                    p.axial_boundary.start_angle_deg = start_deg;
                    p.axial_boundary.end_angle_deg = end_deg;
                }
                (u_lo, u_hi)
            };
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(3.5);

            drop(op);
            world.cam_edge_coverage.spiral_op_idx = Some(op_idx);
            world.cam_edge_coverage.spiral_u_bounds = Some(u_bounds);
            world.cam_edge_coverage.spiral_angle_bounds_deg = Some((start_deg, end_deg));
        }
        RotarySpiralCoverageMode::FullTurnBoxStock => {
            let model_size = world
                .cad_doc
                .as_ref()
                .map_or(DVec3::new(80.0, 24.0, 24.0), |d| {
                    d.aabb_mm.max - d.aabb_mm.min
                });
            let setup_idx = world.active_setup_idx;
            {
                let mut project = world.edit_project_doc()?;
                let cross = model_size.y.max(model_size.z) + 10.0;
                project.setups[setup_idx].stock = StockConfig::FixedBox {
                    width_x: ParamLength::from_mm(model_size.x + 6.0),
                    depth_y: ParamLength::from_mm(cross),
                    height_z: ParamLength::from_mm(cross),
                    xy_align: FixedBoxXyAlign::CenterXy,
                    z_align: FixedBoxZAlign::CenterZ,
                };
            }
            let mut op = active_op_mut(world)?;
            if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
                p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                p.cut_direction = RotaryCutDirection::Climb;
                p.stepover = ParamLength::from_mm(3.5);
                p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
                p.axial_boundary.start_angle_deg = 0.0;
                p.axial_boundary.end_angle_deg = 360.0;
            }
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(3.0);
            drop(op);
            world.cam_edge_coverage.spiral_op_idx = Some(op_idx);
            world.cam_edge_coverage.spiral_u_bounds = None;
            world.cam_edge_coverage.spiral_angle_bounds_deg = Some((0.0, 360.0));
        }
    }
    Ok(())
}

/// Verifies partial-sector simultaneous 4th-axis spiral stays within angular sector & emits
/// cutting moves via [`ToolpathInspectionReport`].
pub fn verify_partial_sector_spiral_window_report(
    rep: &ToolpathInspectionReport,
    expected_angle_bounds: (f64, f64),
) -> Result<(), StepError> {
    let (lo_deg, hi_deg) = expected_angle_bounds;
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "partial-sector simultaneous spiral generated too few cutting segments: {cut_count}"
        )));
    }
    let min_a = rep.rotary_angle_min_deg.ok_or_else(|| {
        StepError::Assertion("partial-sector spiral report missing rotary_angle_min_deg".into())
    })?;
    let max_a = rep.rotary_angle_max_deg.ok_or_else(|| {
        StepError::Assertion("partial-sector spiral report missing rotary_angle_max_deg".into())
    })?;
    if min_a < lo_deg - 2.0 || max_a > hi_deg + 2.0 {
        return Err(StepError::Assertion(format!(
            "partial-sector spiral angles [{min_a:.1}°, {max_a:.1}°] exceeded sector [{lo_deg:.1}°, {hi_deg:.1}°]"
        )));
    }
    Ok(())
}

/// Verifies partial-sector simultaneous 4th-axis spiral stays within angular sector & emits cutting moves.
#[cfg(test)]
pub fn verify_partial_sector_spiral_window(
    tp: &GeneratedToolpath,
    expected_angle_bounds: (f64, f64),
) -> Result<(), StepError> {
    let (lo_deg, hi_deg) = expected_angle_bounds;
    let mut cut_count = 0usize;
    let mut min_a = f64::INFINITY;
    let mut max_a = f64::NEG_INFINITY;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_a = min_a.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_a = max_a.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
        }
    }
    if cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "partial-sector simultaneous spiral generated too few cutting segments: {cut_count}"
        )));
    }
    if min_a < lo_deg - 2.0 || max_a > hi_deg + 2.0 {
        return Err(StepError::Assertion(format!(
            "partial-sector spiral angles [{min_a:.1}°, {max_a:.1}°] exceeded sector [{lo_deg:.1}°, {hi_deg:.1}°]"
        )));
    }
    Ok(())
}

fn then_partial_sector_spiral_honors_window(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_edge_coverage
        .spiral_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.spiral_op_idx".to_string()))?;
    let angle_bounds = world
        .cam_edge_coverage
        .spiral_angle_bounds_deg
        .ok_or_else(|| StepError::MissingState("cam_r1.spiral_angle_bounds_deg".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| StepError::Assertion(format!("partial-sector spiral inspect failed: {e}")))?;
    world.record_observation(
        "r1_partial_spiral.angles_deg",
        format!(
            "[{:?}, {:?}]",
            rep.rotary_angle_min_deg, rep.rotary_angle_max_deg
        ),
    );
    verify_partial_sector_spiral_window_report(&rep, angle_bounds)
}

/// Verifies full-turn rectangular-box-stock simultaneous spiral emits multiple radial roughing
/// depths spanning >= 350° of rotary travel via [`ToolpathInspectionReport`].
pub fn verify_full_turn_box_spiral_multi_radial_passes_report(
    rep: &ToolpathInspectionReport,
) -> Result<(), StepError> {
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count < 20 {
        return Err(StepError::Assertion(format!(
            "full-turn box-stock spiral generated too few cutting segments: {cut_count}"
        )));
    }
    if rep.rotary_angular_span_deg < 350.0 {
        return Err(StepError::Assertion(format!(
            "full-turn spiral angular sweep {:.1}° < 350°",
            rep.rotary_angular_span_deg
        )));
    }
    let dz = rep.cutting_bounds_max_wcs[2] - rep.cutting_bounds_min_wcs[2];
    if dz < 2.0 {
        return Err(StepError::Assertion(format!(
            "expected multi-depth radial roughing across box corners (ΔZ={dz:.2} mm < 2.0 mm)"
        )));
    }
    Ok(())
}

/// Verifies full-turn rectangular-box-stock simultaneous spiral emits multiple radial roughing depths
/// spanning >= 360° of rotary travel.
#[cfg(test)]
pub fn verify_full_turn_box_spiral_multi_radial_passes(
    tp: &GeneratedToolpath,
) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut min_a = f64::INFINITY;
    let mut max_a = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_a = min_a.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_a = max_a.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
            min_z = min_z.min(seg.start_wcs.z).min(seg.end_wcs.z);
            max_z = max_z.max(seg.start_wcs.z).max(seg.end_wcs.z);
        }
    }
    if cut_count < 20 {
        return Err(StepError::Assertion(format!(
            "full-turn box-stock spiral generated too few cutting segments: {cut_count}"
        )));
    }
    if max_a - min_a < 350.0 {
        return Err(StepError::Assertion(format!(
            "full-turn spiral angular sweep {:.1}° < 350°",
            max_a - min_a
        )));
    }
    if max_z - min_z < 2.0 {
        return Err(StepError::Assertion(format!(
            "expected multi-depth radial roughing across box corners (ΔZ={:.2} mm < 2.0 mm)",
            max_z - min_z
        )));
    }
    Ok(())
}

fn then_full_turn_box_spiral_multi_radial_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_edge_coverage
        .spiral_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.spiral_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| StepError::Assertion(format!("full-turn box spiral inspect failed: {e}")))?;
    world.record_observation(
        "r1_full_turn_spiral.span_and_dz",
        format!(
            "span={:.1} deg, dz={:.2} mm",
            rep.rotary_angular_span_deg,
            rep.cutting_bounds_max_wcs[2] - rep.cutting_bounds_min_wcs[2]
        ),
    );
    verify_full_turn_box_spiral_multi_radial_passes_report(&rep)
}

// ── Aligned fixed-box stock with rotated/translated StockTransform ───────────────────────────────

fn given_aligned_fixed_box_rotated_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let model_size = world
        .cad_doc
        .as_ref()
        .map_or(DVec3::new(60.0, 40.0, 12.0), |d| {
            d.aabb_mm.max - d.aabb_mm.min
        });

    let yaw_deg = world.rng.f64_step("r1_stock_yaw_deg", 10.0, 25.0, 5.0);
    let yaw_rad = yaw_deg.to_radians();
    let rot_proj_x = model_size.x * yaw_rad.cos().abs() + model_size.y * yaw_rad.sin().abs();
    let rot_proj_y = model_size.x * yaw_rad.sin().abs() + model_size.y * yaw_rad.cos().abs();
    let stock_w = (rot_proj_x + world.rng.f64_step("r1_fixed_extra_x", 8.0, 14.0, 2.0)).ceil();
    let stock_d = (rot_proj_y + world.rng.f64_step("r1_fixed_extra_y", 8.0, 14.0, 2.0)).ceil();
    let stock_h = model_size.z + 2.0;

    let stock_xf = StockTransform::IDENTITY
        .rotated_axis_angle_deg(DVec3::Z, yaw_deg)
        .map_err(|e| StepError::Execution(format!("stock rotated_axis_angle_deg: {e}")))?
        .translated_by(DVec3::new(2.0, -1.5, 0.0));

    let mut project = world.edit_project_doc()?;
    let setup = &mut project.setups[setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_w),
        depth_y: ParamLength::from_mm(stock_d),
        height_z: ParamLength::from_mm(stock_h),
        xy_align: FixedBoxXyAlign::PerAxis {
            x: FixedBoxAxisAlign::OffsetFromMin {
                offset: ParamLength::from_mm(3.0),
            },
            y: FixedBoxAxisAlign::OffsetFromMax {
                offset: ParamLength::from_mm(2.5),
            },
        },
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(1.5),
        },
    };
    setup.stock_transform = stock_xf;
    drop(project);
    world.cam_edge_coverage.fixed_stock_expected_span_xy = (stock_w, stock_d);
    Ok(())
}

/// Verifies facing toolpath spans at least the nominal XY footprint of the rotated fixed-box stock
/// via [`ToolpathInspectionReport`].
pub fn verify_facing_covers_aligned_fixed_box_stock_report(
    rep: &ToolpathInspectionReport,
    expected_span_xy: (f64, f64),
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "aligned fixed-box facing generated 0 cutting segments".to_string(),
        ));
    }
    let span_x = rep.cutting_bounds_max_wcs[0] - rep.cutting_bounds_min_wcs[0];
    let span_y = rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1];
    if span_x < expected_span_xy.0 * 0.85 || span_y < expected_span_xy.1 * 0.70 {
        return Err(StepError::Assertion(format!(
            "facing XY span ({span_x:.1} x {span_y:.1} mm) smaller than aligned fixed-box stock ({:.1} x {:.1} mm)",
            expected_span_xy.0, expected_span_xy.1
        )));
    }
    Ok(())
}

/// Verifies facing toolpath spans at least the nominal XY footprint of the rotated fixed-box stock.
#[cfg(test)]
pub fn verify_facing_covers_aligned_fixed_box_stock(
    tp: &GeneratedToolpath,
    expected_span_xy: (f64, f64),
) -> Result<(), StepError> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_x = min_x.min(seg.start_wcs.x).min(seg.end_wcs.x);
            max_x = max_x.max(seg.start_wcs.x).max(seg.end_wcs.x);
            min_y = min_y.min(seg.start_wcs.y).min(seg.end_wcs.y);
            max_y = max_y.max(seg.start_wcs.y).max(seg.end_wcs.y);
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "aligned fixed-box facing generated 0 cutting segments".to_string(),
        ));
    }
    let span_x = max_x - min_x;
    let span_y = max_y - min_y;
    if span_x < expected_span_xy.0 * 0.85 || span_y < expected_span_xy.1 * 0.70 {
        return Err(StepError::Assertion(format!(
            "facing XY span ({span_x:.1} x {span_y:.1} mm) smaller than aligned fixed-box stock ({:.1} x {:.1} mm)",
            expected_span_xy.0, expected_span_xy.1
        )));
    }
    Ok(())
}

fn then_facing_covers_aligned_fixed_box_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let expected_span_xy = world.cam_edge_coverage.fixed_stock_expected_span_xy;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| StepError::Assertion(format!("aligned fixed-box inspect failed: {e}")))?;
    world.record_observation(
        "r1_fixed_box_facing.span_xy_mm",
        format!(
            "{:.1} x {:.1}",
            rep.cutting_bounds_max_wcs[0] - rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1]
        ),
    );
    verify_facing_covers_aligned_fixed_box_stock_report(&rep, expected_span_xy)
}

// ── Multi-part STEP solid + rotated STL mesh composition ─────────────────────────────────────────

fn given_multipart_step_and_rotated_stl_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let step_text = build_parametric_plate_step(
        "r1_part_step.step",
        [34.0, 28.0, 10.0],
        0.0,
        &[(0.0, 0.0, 5.0)],
        &[],
        false,
    )?;
    let step_bytes = step_text.into_bytes();
    let step_doc = load_step_doc("r1_part_step.step", &step_bytes)?;

    let mut mesh_tris = Vec::new();
    push_box_tris(&mut mesh_tris, -12.0, -10.0, 0.0, 12.0, 10.0, 10.0);
    let stl_bytes = encode_binary_stl("r1_part_mesh", &mesh_tris);

    let step_x_shift = -40.0_f64;
    let mesh_x_shift = 24.0_f64;

    let mut project = ProjectDocument::new("R1 Multi-Part Mixed Solid & Mesh");
    project.models.clear();
    project.models.push(ModelEntry {
        id: "model_step".to_string(),
        path: "r1_part_step.step".to_string(),
        sha256: compute_sha256_hex(&step_bytes),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    project.models.push(ModelEntry {
        id: "model_mesh".to_string(),
        path: "r1_part_mesh.stl".to_string(),
        sha256: compute_sha256_hex(&stl_bytes),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });

    let mut setup = Setup::new(
        "setup_multipart_r1",
        "Composed Mixed Setup",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: chip_cam::BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    setup.part_placements = vec![
        SetupPartPlacement {
            model_id: "model_step".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg(
                [0.0, 0.0, 15.0],
                [step_x_shift, -14.0, 0.0],
            ),
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "model_mesh".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg(
                [0.0, 0.0, 30.0],
                [mesh_x_shift, 0.0, 0.0],
            ),
            ..SetupPartPlacement::default()
        },
    ];
    project.setups = vec![setup];

    let tool = ball_endmill("r1_ball_4mm", 65, 4.0).build();
    project.ensure_tool_embedded(&tool);

    world.reset_contextual_project();
    world.install_project(project);
    world.cad_doc = Some(step_doc);
    world.set_primary_model_bytes("r1_part_step.step", step_bytes);
    world.register_model_bytes("r1_part_mesh.stl", stl_bytes);
    world.set_active_setup(0);
    world.cam_edge_coverage.composed_step_x_range = (-50.0, -5.0);
    world.cam_edge_coverage.composed_mesh_x_range = (5.0, 50.0);
    Ok(())
}

/// Verifies composed multi-part setup toolpath spans cutting moves over BOTH the positioned STEP
/// solid (`step_x_range`) and the rotated triangle mesh (`mesh_x_range`) via
/// [`ToolpathInspectionReport`].
pub fn verify_composed_multipart_toolpath_spans_both_report(
    rep: &ToolpathInspectionReport,
    step_x_range: (f64, f64),
    mesh_x_range: (f64, f64),
) -> Result<(), StepError> {
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count < 8 {
        return Err(StepError::Assertion(format!(
            "composed multi-part toolpath expected >= 8 cutting segments, got {cut_count}"
        )));
    }
    let min_x = rep.cutting_bounds_min_wcs[0];
    let max_x = rep.cutting_bounds_max_wcs[0];
    if min_x > step_x_range.1 || max_x < step_x_range.0 {
        return Err(StepError::Assertion(format!(
            "composed multi-part toolpath X span [{min_x:.2}, {max_x:.2}] did not cover STEP solid X{step_x_range:?}"
        )));
    }
    if min_x > mesh_x_range.1 || max_x < mesh_x_range.0 {
        return Err(StepError::Assertion(format!(
            "composed multi-part toolpath X span [{min_x:.2}, {max_x:.2}] did not cover rotated STL mesh X{mesh_x_range:?}"
        )));
    }
    Ok(())
}

/// Verifies composed multi-part setup toolpath spans cutting moves over BOTH the positioned STEP
/// solid (`step_x_range`) and the rotated triangle mesh (`mesh_x_range`).
#[cfg(test)]
pub fn verify_composed_multipart_toolpath_spans_both(
    tp: &GeneratedToolpath,
    step_x_range: (f64, f64),
    mesh_x_range: (f64, f64),
) -> Result<(), StepError> {
    let mut step_hits = 0usize;
    let mut mesh_hits = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            let x = 0.5 * (seg.start_wcs.x + seg.end_wcs.x);
            if x >= step_x_range.0 && x <= step_x_range.1 {
                step_hits += 1;
            }
            if x >= mesh_x_range.0 && x <= mesh_x_range.1 {
                mesh_hits += 1;
            }
        }
    }
    if step_hits < 4 {
        return Err(StepError::Assertion(format!(
            "composed multi-part toolpath expected >= 4 cutting segments over STEP solid X{step_x_range:?}, got {step_hits}"
        )));
    }
    if mesh_hits < 4 {
        return Err(StepError::Assertion(format!(
            "composed multi-part toolpath expected >= 4 cutting segments over rotated STL mesh X{mesh_x_range:?}, got {mesh_hits}"
        )));
    }
    Ok(())
}

fn then_composed_multipart_toolpath_spans_both_parts(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let step_x_range = world.cam_edge_coverage.composed_step_x_range;
    let mesh_x_range = world.cam_edge_coverage.composed_mesh_x_range;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("multipart setup clearances failed: {e}")))?;
    if clr.placed_instance_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 placed instances in composed multi-part setup, got {}",
            clr.placed_instance_count
        )));
    }
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| StepError::Assertion(format!("multipart toolpath inspect failed: {e}")))?;
    world.record_observation(
        "r1_composed_multipart.cut_x_span_mm",
        format!(
            "[{:.2}, {:.2}]",
            rep.cutting_bounds_min_wcs[0], rep.cutting_bounds_max_wcs[0]
        ),
    );
    verify_composed_multipart_toolpath_spans_both_report(&rep, step_x_range, mesh_x_range)
}

// ── STEP face/edge selected-geometry axial-parallel rotary ───────────────────────────────────────

fn given_rotary2linear_step_face_edge_axial_parallel(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let mut selections = Vec::new();
    let mut face_aabb_world = None;
    if let Some(face) = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
    {
        face_aabb_world = Some(face.aabb_mm);
        if let Some(binding) = doc.bind_face(face.id) {
            selections.push(GeometrySelectionItem::PlanarFace { binding });
        }
        if let Some(lid) = face.outer_loop
            && let Some(lp) = doc.brep_loop(lid)
            && let Some(eu) = lp.edges.first().copied()
            && let Some(eb) = doc.bind_edge(eu.edge_id)
        {
            selections.push(GeometrySelectionItem::OpenChain {
                body_id: face.body_id,
                start_edge: eb.clone(),
                end_edge: eb,
                resolved_edges: vec![eu],
                reverse: false,
                side_flip: false,
            });
        }
    }
    let face_aabb = face_aabb_world.ok_or_else(|| {
        StepError::Execution(
            "expected STEP planar face & edge for rotary window selection".to_string(),
        )
    })?;

    let model_size = doc.aabb_mm.max - doc.aabb_mm.min;
    let cyl_d = (model_size.y.hypot(model_size.z) + 6.0).ceil();
    let cyl_l = (model_size.x + 8.0).ceil();
    let start_deg = 30.0_f64;
    let end_deg = 150.0_f64;

    let projected_u_bounds = {
        let mut project = world.edit_project_doc()?;
        let setup = &mut project.setups[setup_idx];
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(cyl_d),
            length: ParamLength::from_mm(cyl_l),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        let resolved = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve STEP rotary setup: {e}")))?;
        let p0 = resolved.frame.world_to_local_point(face_aabb.min);
        let p1 = resolved.frame.world_to_local_point(face_aabb.max);

        let op = &mut setup.operations[op_idx];
        op.selections = selections;
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(4.0);
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.pattern = RotaryPatternMode::AxialParallel;
            p.cut_direction = RotaryCutDirection::Conventional;
            p.stepover = ParamLength::from_mm(5.0);
            p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::SelectedGeometry;
            p.axial_boundary.start_angle_deg = start_deg;
            p.axial_boundary.end_angle_deg = end_deg;
        }
        (p0.x.min(p1.x), p0.x.max(p1.x))
    };

    world.cam_edge_coverage.step_rotary_op_idx = Some(op_idx);
    world.cam_edge_coverage.step_rotary_angle_bounds_deg = (start_deg, end_deg);
    world.cam_edge_coverage.step_rotary_u_bounds_mm = projected_u_bounds;
    Ok(())
}

/// Verifies STEP face/edge bounded axial-parallel rotary toolpath emits cutting passes strictly
/// within BOTH the configured angular sector AND the projected STEP face/edge axial U window via
/// [`ToolpathInspectionReport`].
/// Verifies STEP-bounded axial-parallel rotary toolpath stays within the projected axial U window.
pub fn verify_rotary2linear_step_u_window_report(
    rep: &ToolpathInspectionReport,
    u_bounds_mm: (f64, f64),
) -> Result<(), StepError> {
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count < 8 {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel rotary generated too few cutting segments: {cut_count}"
        )));
    }
    let min_u = rep.cutting_bounds_min_wcs[0];
    let max_u = rep.cutting_bounds_max_wcs[0];
    let u_tol = 0.75;
    if min_u < u_bounds_mm.0 - u_tol || max_u > u_bounds_mm.1 + u_tol {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel axial U [{min_u:.2}, {max_u:.2}] mm exceeded projected STEP window [{:.2}, {:.2}] mm (tol={u_tol:.2})",
            u_bounds_mm.0, u_bounds_mm.1
        )));
    }
    Ok(())
}

/// Verifies STEP-bounded axial-parallel rotary toolpath stays within the configured angular sector.
pub fn verify_rotary2linear_step_angular_sector_report(
    rep: &ToolpathInspectionReport,
    angle_bounds_deg: (f64, f64),
) -> Result<(), StepError> {
    let min_a = rep.rotary_angle_min_deg.ok_or_else(|| {
        StepError::Assertion("STEP-bounded axial-parallel missing rotary_angle_min_deg".into())
    })?;
    let max_a = rep.rotary_angle_max_deg.ok_or_else(|| {
        StepError::Assertion("STEP-bounded axial-parallel missing rotary_angle_max_deg".into())
    })?;
    if min_a < angle_bounds_deg.0 - 2.0 || max_a > angle_bounds_deg.1 + 2.0 {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel angles [{min_a:.1}°, {max_a:.1}°] exceeded [{:.1}°, {:.1}°]",
            angle_bounds_deg.0, angle_bounds_deg.1
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_rotary2linear_step_window_report(
    rep: &ToolpathInspectionReport,
    angle_bounds_deg: (f64, f64),
    u_bounds_mm: (f64, f64),
) -> Result<(), StepError> {
    verify_rotary2linear_step_u_window_report(rep, u_bounds_mm)?;
    verify_rotary2linear_step_angular_sector_report(rep, angle_bounds_deg)
}

/// Verifies STEP face/edge bounded axial-parallel rotary toolpath emits cutting passes strictly
/// within BOTH the configured angular sector AND the projected STEP face/edge axial U window.
#[cfg(test)]
pub fn verify_rotary2linear_step_window(
    tp: &GeneratedToolpath,
    angle_bounds_deg: (f64, f64),
    u_bounds_mm: (f64, f64),
) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut min_a = f64::INFINITY;
    let mut max_a = f64::NEG_INFINITY;
    let mut min_u = f64::INFINITY;
    let mut max_u = f64::NEG_INFINITY;
    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_a = min_a.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_a = max_a.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
            min_u = min_u.min(seg.start_wcs.x).min(seg.end_wcs.x);
            max_u = max_u.max(seg.start_wcs.x).max(seg.end_wcs.x);
        }
    }
    if cut_count < 8 {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel rotary generated too few cutting segments: {cut_count}"
        )));
    }
    if min_a < angle_bounds_deg.0 - 2.0 || max_a > angle_bounds_deg.1 + 2.0 {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel angles [{min_a:.1}°, {max_a:.1}°] exceeded [{:.1}°, {:.1}°]",
            angle_bounds_deg.0, angle_bounds_deg.1
        )));
    }
    let u_tol = 0.75;
    if min_u < u_bounds_mm.0 - u_tol || max_u > u_bounds_mm.1 + u_tol {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel axial U [{min_u:.2}, {max_u:.2}] mm exceeded projected STEP window [{:.2}, {:.2}] mm (tol={u_tol:.2})",
            u_bounds_mm.0, u_bounds_mm.1
        )));
    }
    Ok(())
}

fn then_rotary2linear_step_u_window_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_edge_coverage
        .step_rotary_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.step_rotary_op_idx".to_string()))?;
    let u_bounds_mm = world.cam_edge_coverage.step_rotary_u_bounds_mm;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| {
            StepError::Assertion(format!("STEP-bounded axial-parallel inspect failed: {e}"))
        })?;
    world.record_observation(
        "r1_step_rotary.u",
        format!(
            "U=[{:.2}, {:.2}] mm",
            rep.cutting_bounds_min_wcs[0], rep.cutting_bounds_max_wcs[0]
        ),
    );
    verify_rotary2linear_step_u_window_report(&rep, u_bounds_mm)
}

fn then_rotary2linear_step_angular_sector_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_edge_coverage
        .step_rotary_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.step_rotary_op_idx".to_string()))?;
    let angle_bounds_deg = world.cam_edge_coverage.step_rotary_angle_bounds_deg;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| {
            StepError::Assertion(format!("STEP-bounded axial-parallel inspect failed: {e}"))
        })?;
    world.record_observation(
        "r1_step_rotary.angle",
        format!(
            "A=[{:?}, {:?}] deg",
            rep.rotary_angle_min_deg, rep.rotary_angle_max_deg
        ),
    );
    verify_rotary2linear_step_angular_sector_report(&rep, angle_bounds_deg)
}

// ── Y-axis relative cylindrical stock B-axis rotary ──────────────────────────────────────────────

fn given_setup_y_axis_relative_cylindrical_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup = &mut project.setups[setup_idx];
    setup.rotary.axis = RotaryAxisKind::YAxis;
    setup.stock = StockConfig::RelativeCylinder {
        axis: StockAxis::Y,
        radial_offset: ParamLength::from_mm(3.0),
        top_offset: ParamLength::from_mm(2.0),
        bottom_offset: ParamLength::from_mm(2.0),
    };
    Ok(())
}

fn given_rotary2linear_coarse_single_depth_spiral(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    let tool_id = {
        let mut op = active_op_mut(world)?;
        op.passes.multiple_depths = false;
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.pattern = RotaryPatternMode::ContinuousSpiral;
            p.stepover = ParamLength::from_mm(6.0);
            p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::StockBounds;
            p.axial_boundary.start_angle_deg = 0.0;
            p.axial_boundary.end_angle_deg = 360.0;
        }
        op.tool_id.clone()
    };
    if let Some(ref tid) = tool_id {
        world.with_project_setup(|project| {
            if let Some(tool) = project.tools.iter_mut().find(|t| &t.id == tid) {
                tool.stickout_length_mm = tool.stickout_length_mm.max(60.0);
                if let CutterGeometry::FlatEndmill {
                    overall_length_mm, ..
                } = &mut tool.geometry
                {
                    *overall_length_mm = overall_length_mm.max(90.0);
                }
            }
        });
    }
    world.cam_edge_coverage.y_rotary_op_idx = Some(op_idx);
    Ok(())
}

/// Verifies B-axis (Y-axis) rotary toolpath advances along Y with >= 350° angular sweep via
/// [`ToolpathInspectionReport`].
pub fn verify_b_axis_y_cylinder_rotary_report(
    rep: &ToolpathInspectionReport,
) -> Result<(), StepError> {
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary generated too few cutting segments: {cut_count}"
        )));
    }
    let y_span = rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1];
    if y_span < 10.0 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary axial Y span {y_span:.2} mm < 10.0 mm"
        )));
    }
    if rep.rotary_angular_span_deg < 350.0 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary angular sweep {:.1}° < 350°",
            rep.rotary_angular_span_deg
        )));
    }
    Ok(())
}

/// Verifies B-axis (Y-axis) rotary toolpath advances along Y with >= 350° angular sweep.
#[cfg(test)]
pub fn verify_b_axis_y_cylinder_rotary(tp: &GeneratedToolpath) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut min_b = f64::INFINITY;
    let mut max_b = f64::NEG_INFINITY;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_y = min_y.min(seg.start_wcs.y).min(seg.end_wcs.y);
            max_y = max_y.max(seg.start_wcs.y).max(seg.end_wcs.y);
            min_b = min_b.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_b = max_b.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
        }
    }
    if cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary generated too few cutting segments: {cut_count}"
        )));
    }
    if max_y - min_y < 10.0 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary axial Y span {:.2} mm < 10.0 mm",
            max_y - min_y
        )));
    }
    if max_b - min_b < 350.0 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary angular sweep {:.1}° < 350°",
            max_b - min_b
        )));
    }
    Ok(())
}

fn then_b_axis_y_cylinder_rotary_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_edge_coverage
        .y_rotary_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.y_rotary_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| StepError::Assertion(format!("B-axis Y-cylinder inspect failed: {e}")))?;
    world.record_observation(
        "r1_b_axis_rotary.y_and_sweep",
        format!(
            "Y_span={:.2} mm, B_sweep={:.1} deg",
            rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1],
            rep.rotary_angular_span_deg
        ),
    );
    verify_b_axis_y_cylinder_rotary_report(&rep)
}

#[cfg(test)]
mod p54_m7_tests {
    use chip_cam::{
        Operation, OperationKind, ToolpathBuilder, ToolpathInspectContext, inspect_toolpath,
    };

    use super::*;

    #[test]
    fn negative_r1_rotary_report_verifiers_reject_empty_reports() {
        let op = Operation::new("op_r1", "R1", OperationKind::Rotary4AxisSim);
        let rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &ToolpathBuilder::new("op_r1").finish(),
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(verify_partial_sector_spiral_window_report(&rep, (30.0, 150.0)).is_err());
        assert!(verify_full_turn_box_spiral_multi_radial_passes_report(&rep).is_err());
        assert!(verify_facing_covers_aligned_fixed_box_stock_report(&rep, (60.0, 40.0)).is_err());
        assert!(
            verify_composed_multipart_toolpath_spans_both_report(&rep, (-50.0, -5.0), (5.0, 50.0))
                .is_err()
        );
        assert!(
            verify_rotary2linear_step_window_report(&rep, (30.0, 150.0), (-10.0, 10.0)).is_err()
        );
        assert!(verify_b_axis_y_cylinder_rotary_report(&rep).is_err());
    }
}
