//! Shared world/driver/toolpath helpers and re-exports of canonical builders from
//! [`crate::builders`] reused across ChipCutter BDD step modules.

use std::sync::Arc;

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath, GeometrySelectionItem, MotionRole,
    SegmentMotion3D, StockConfig, ToolpathSegment3D,
};
use chip_math::{Aabb2, DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

pub use crate::builders::{
    geometry::{
        box_stl_bytes, build_stored_zip_bytes, closed_polygon_polyline, encode_binary_stl,
        make_centered_rect_sketch, make_rect_sketch, open_polyline, push_box_tris,
        rect_ccw_centered, rect_ccw_polyline, serialize_solid_step,
    },
    project::{make_single_setup_project, project_with_model},
    tools::{
        ball_endmill, chamfer_mill, find_starter_ball_endmill, find_starter_flat_endmill,
        flat_endmill, twist_drill,
    },
};
use crate::{
    driver::{
        DriverGenerateOutcome, DriverGenerateRequest, DriverSimResult, DriverSimSetupRequest,
    },
    registry::StepError,
    world::BddWorld,
};

// ── World, Driver & Toolpath Inspection Helpers ──────────────────────────────────────────────────

/// Retrieves the cached [`GeneratedToolpath`] for `(setup_idx, op_idx)` on `world`.
pub fn cached_toolpath(
    world: &BddWorld,
    setup_idx: usize,
    op_idx: usize,
    label: &str,
) -> Result<Arc<GeneratedToolpath>, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    world
        .toolpath_cache
        .get_for_operation(project, setup_idx, op_idx, world.cad_revision)
        .map(|(_, tp)| tp)
        .ok_or_else(|| StepError::MissingState(format!("cached toolpath '{label}'")))
}

/// Retrieves the cached [`GeneratedToolpath`] for `op_idx` on `world.active_setup_idx`.
pub fn active_op_toolpath(
    world: &BddWorld,
    op_idx: usize,
) -> Result<Arc<GeneratedToolpath>, StepError> {
    cached_toolpath(
        world,
        world.active_setup_idx,
        op_idx,
        &format!("op {op_idx}"),
    )
}

/// Runs [`crate::driver::BddDriver::generate_project`] against `world`'s active project,
/// CAD document, primary model bytes, and toolpath cache, marking the driver exercised.
pub fn generate_project_for_world(
    world: &mut BddWorld,
    setup_filter: Option<&str>,
    op_filter: Option<&str>,
) -> Result<DriverGenerateOutcome, StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        extra_model_files,
        setup_filter,
        op_filter,
    })?;
    world.mark_driver_exercised();
    Ok(outcome)
}

/// Runs [`crate::driver::BddDriver::generate_project`] against a caller-owned project/cache
/// using `world.driver`, marking the driver exercised.
pub fn generate_for_project(
    world: &mut BddWorld,
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    cad_revision: u64,
    cache: &mut ToolpathCache,
    model_bytes: Option<(&str, &[u8])>,
) -> Result<DriverGenerateOutcome, StepError> {
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project,
        cad_doc,
        cad_revision,
        cache,
        model_bytes,
        extra_model_files: None,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    Ok(outcome)
}

/// Runs [`crate::driver::BddDriver::simulate_setup`] against `world`'s active project, CAD doc,
/// primary model bytes, and toolpath cache, allowing the caller to customize optional request
/// flags (`initial_stock_from_part`, `probe_rays`, `rotary_u_zones`, etc.).
pub fn simulate_setup_for_world_with<F>(
    world: &mut BddWorld,
    setup_idx: usize,
    resolution: SimResolution,
    engine: SimEngineKind,
    verify_config: SimVerificationConfig,
    configure: F,
) -> Result<DriverSimResult, StepError>
where
    F: FnOnce(&mut DriverSimSetupRequest<'_>),
{
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let mut req = DriverSimSetupRequest::new(
        project,
        setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        resolution,
        engine,
        verify_config,
    );
    req.extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    configure(&mut req);
    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    Ok(sim)
}

/// Runs [`crate::driver::BddDriver::simulate_setup`] against `world` with default optional flags.
pub fn simulate_setup_for_world(
    world: &mut BddWorld,
    setup_idx: usize,
    resolution: SimResolution,
    engine: SimEngineKind,
    verify_config: SimVerificationConfig,
) -> Result<DriverSimResult, StepError> {
    simulate_setup_for_world_with(world, setup_idx, resolution, engine, verify_config, |_| {})
}

/// Returns the [`MotionRole`] of a toolpath segment, or `None` for rapid moves.
#[must_use]
pub fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

/// Returns `true` when `seg` is a cutting or finish-cutting move (`Cut | FinishCut`).
#[must_use]
pub fn is_cut_or_finish_motion(seg: &ToolpathSegment3D) -> bool {
    matches!(seg_role(seg), Some(MotionRole::Cut | MotionRole::FinishCut))
}

/// Computes the 2D XY bounding box and minimum Z across all cutting/finishing segments
/// (`Cut | FinishCut`) of `tp`, sampling start, midpoint, and end of each segment.
#[must_use]
pub fn cutting_xy_aabb(tp: &GeneratedToolpath) -> Option<(Aabb2, f64)> {
    let mut aabb = Aabb2::EMPTY;
    let mut min_z = f64::INFINITY;
    let mut any = false;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        any = true;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            aabb.extend_point(DVec2::new(pt.x, pt.y));
            min_z = min_z.min(pt.z);
        }
    }
    any.then_some((aabb, min_z))
}

/// Computes total cutting path length (`Cut | FinishCut`) in millimeters of `tp`.
#[must_use]
pub fn cutting_path_length_mm(tp: &GeneratedToolpath) -> f64 {
    tp.segments_wcs
        .iter()
        .filter(|seg| is_cut_or_finish_motion(seg))
        .map(|seg| seg.length_mm())
        .sum()
}

/// Returns the maximum absolute X or Y coordinate reached by any non-rapid segment in `tp`.
#[must_use]
pub fn max_non_rapid_xy(tp: &GeneratedToolpath) -> f64 {
    tp.segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| {
            s.start_wcs
                .x
                .abs()
                .max(s.start_wcs.y.abs())
                .max(s.end_wcs.x.abs())
                .max(s.end_wcs.y.abs())
        })
        .fold(0.0_f64, f64::max)
}

/// Shorthand for a `GeometrySelectionItem::SketchLayerAll` referencing `sketch_id`.
#[must_use]
pub fn sketch_layer_all(sketch_id: &str) -> GeometrySelectionItem {
    GeometrySelectionItem::SketchLayerAll {
        sketch_id: sketch_id.to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    }
}

/// Parses STEP bytes into a [`CadDocument`] with default tessellation chord tolerance.
pub fn load_step_doc(name: &str, step_bytes: &[u8]) -> Result<CadDocument, StepError> {
    MonstertruckKernel
        .load_step_bytes(name, step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load STEP '{name}': {e}")))
}

/// Builds a symmetric `StockConfig::RelativeBox` with explicit top/bottom allowances and sheet thickness.
#[must_use]
pub fn relative_box_stock_z(
    side_xy_mm: f64,
    top_z_mm: f64,
    bottom_z_mm: f64,
    sheet_z_mm: f64,
) -> StockConfig {
    StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_xy_mm),
        side_neg_x: ParamLength::from_mm(side_xy_mm),
        side_pos_y: ParamLength::from_mm(side_xy_mm),
        side_neg_y: ParamLength::from_mm(side_xy_mm),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_z_mm),
        bottom_offset_z: ParamLength::from_mm(bottom_z_mm),
        sheet_thickness_z: ParamLength::from_mm(sheet_z_mm),
        round_increment_mm: None,
    }
}

/// Builds a center-XY, zero-top-allowance `StockConfig::FixedBox`.
#[must_use]
pub fn fixed_box_stock(width_x_mm: f64, depth_y_mm: f64, height_z_mm: f64) -> StockConfig {
    StockConfig::FixedBox {
        width_x: ParamLength::from_mm(width_x_mm),
        depth_y: ParamLength::from_mm(depth_y_mm),
        height_z: ParamLength::from_mm(height_z_mm),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    }
}

/// Runs [`crate::driver::BddDriver::simulate_setup`] on a caller-owned single-setup project
/// at `cad_revision = 1` with standard resolution and default verification config, marking
/// the driver exercised.
pub fn simulate_project_setup(
    world: &mut BddWorld,
    project: &ProjectDocument,
    cad_doc: &CadDocument,
    cache: &ToolpathCache,
    model_bytes: Option<(&str, &[u8])>,
    engine: SimEngineKind,
) -> Result<DriverSimResult, StepError> {
    let sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
        project,
        0,
        cad_doc,
        1,
        cache,
        model_bytes,
        SimResolution::Standard,
        engine,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();
    Ok(sim)
}
