//! 3D Machining Boundary `Then` assertions (`machining_boundaries_25d_and_3d.feature` Scenarios 6–9):
//! `ModelBoundingBox` signed per-side offsets & collapse guard, `Undercut3D` `SelectedRegions`,
//! and `Deburr3D` auto-detected `SelectedRegions`.

use chip_cam::{
    ExtractedSelectionSummary, MachiningBoundaryConfig, MachiningBoundaryMode, SegmentMotion3D,
    SurfaceMesh3D, ToolContainmentMode, resolve_3d_boundary_config_detailed,
};
use chip_math::{DVec2, DisplayUnit, ParamLength};

use super::verify::verify_cut_x_span_within;
use crate::{
    context::{OpTag, SetupTag},
    registry::{StepError, StepRegistry},
    steps::{
        common::{cached_toolpath, is_cut_or_finish_motion},
        params::UndercutContainmentMode,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the model bounding-box boundary applies signed per-side offsets",
        then_model_bounding_box_applies_signed_offsets,
    );
    reg.then(
        "the model bounding-box boundary preserves sharp corners",
        then_model_bounding_box_preserves_sharp_corners,
    );
    reg.then(
        "the 3D Adaptive roughing toolpath clears the concave exterior bays",
        then_model_bounding_box_clears_concave_bays,
    );
    reg.then(
        "the 3D Adaptive roughing toolpath stops short of the extended stock ends",
        then_model_bounding_box_stops_short_of_stock_ends,
    );
    reg.then(
        "toolpath generation produces no invalid cutting passes for the collapsed boundary",
        then_collapsed_model_bounding_box_produces_no_passes,
    );
    reg.then_param(
        "3D undercut passes stay strictly within the {mode:UndercutContainmentMode} containment boundary",
        then_undercut3d_respects_selected_region_mode,
    );
    reg.then(
        "the restricted 3D edge deburring toolpath chamfers only sharp edges inside the selected boundary",
        then_deburr3d_restricted_to_selected_boundary,
    );
}

// ── ModelBoundingBox Per-Side Offsets & Concave Bay Clearing ─────────────────────────────────────

struct ModelBboxBoundaryEval {
    half_x: f64,
    tool_r: f64,
    x_neg_off: f64,
    x_pos_off: f64,
    bay_probe: DVec2,
    nom_warnings_empty: bool,
    nom_regions_len: usize,
    nom_outer_segs: usize,
    nom_contains_bay: bool,
    sil_contains_bay: bool,
    sides_warnings_empty: bool,
    sides_nom_regions_len: usize,
    sides_eff_regions_len: usize,
    sides_eff_outer_segs: usize,
    nb_bounds: Option<(f64, f64)>,
    eb_bounds: Option<(f64, f64)>,
}

fn resolve_model_bbox_boundary_pair(world: &BddWorld) -> Result<ModelBboxBoundaryEval, StepError> {
    let features = world.cursor.require_model_features()?;
    let half_x = features.half_size_xy().x;
    let y_end = features
        .y_end_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.y_end_mm".to_string()))?;
    let bay_depth = features
        .bay_depth_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.bay_depth_mm".to_string()))?;

    let (face_s, face_o) = world.cursor.op_by_tag(OpTag::FullPart)?;
    let face_params = world
        .cursor
        .op_params((face_s, face_o))
        .ok_or_else(|| StepError::MissingState("FullPart op_params".to_string()))?;
    let tool_r = face_params
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("FullPart tool_radius_mm".to_string()))?;
    let [x_neg_off, x_pos_off, y_neg_off, y_pos_off] = face_params
        .per_side_offsets_mm
        .ok_or_else(|| StepError::MissingState("FullPart per_side_offsets_mm".to_string()))?;

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project
        .setups
        .get(face_s)
        .ok_or_else(|| StepError::MissingState(format!("setup {face_s}")))?
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve wavy bar setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let cfg_nom = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
    );
    let res_nom =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg_nom, tool_r);
    let res_sil = resolve_3d_boundary_config_detailed(
        &surface,
        &resolved,
        &empty_sel,
        &MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolCenterOnBoundary,
            0.0,
        ),
        tool_r,
    );
    let mut cfg_sides = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolOutsideBoundary,
        1.0,
    );
    cfg_sides.model_bounds_offset_x_neg = ParamLength::from_mm(x_neg_off);
    cfg_sides.model_bounds_offset_x_pos = ParamLength::from_mm(x_pos_off);
    cfg_sides.model_bounds_offset_y_neg = ParamLength::from_mm(y_neg_off);
    cfg_sides.model_bounds_offset_y_pos = ParamLength::from_mm(y_pos_off);
    let res_sides =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg_sides, tool_r);

    let bay_probe = DVec2::new(0.0, y_end - 0.45 * bay_depth);
    let nb_bounds = res_sides.nominal_region.regions.first().map(|r| {
        let b = r.outer_ccw.exact_aabb();
        (b.min.x, b.max.x)
    });
    let eb_bounds = res_sides.effective_region.regions.first().map(|r| {
        let b = r.outer_ccw.exact_aabb();
        (b.min.x, b.max.x)
    });

    Ok(ModelBboxBoundaryEval {
        half_x,
        tool_r,
        x_neg_off,
        x_pos_off,
        bay_probe,
        nom_warnings_empty: res_nom.warnings.is_empty(),
        nom_regions_len: res_nom.nominal_region.regions.len(),
        nom_outer_segs: res_nom
            .nominal_region
            .regions
            .first()
            .map_or(0, |r| r.outer_ccw.segments.len()),
        nom_contains_bay: res_nom.nominal_region.contains_point(bay_probe),
        sil_contains_bay: res_sil.nominal_region.contains_point(bay_probe),
        sides_warnings_empty: res_sides.warnings.is_empty(),
        sides_nom_regions_len: res_sides.nominal_region.regions.len(),
        sides_eff_regions_len: res_sides.effective_region.regions.len(),
        sides_eff_outer_segs: res_sides
            .effective_region
            .regions
            .first()
            .map_or(0, |r| r.outer_ccw.segments.len()),
        nb_bounds,
        eb_bounds,
    })
}

fn then_model_bounding_box_applies_signed_offsets(world: &mut BddWorld) -> Result<(), StepError> {
    let ev = resolve_model_bbox_boundary_pair(world)?;

    if !ev.nom_contains_bay {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox must contain concave bay probe {:?}",
            ev.bay_probe
        )));
    }
    if ev.sil_contains_bay {
        return Err(StepError::Assertion(format!(
            "sanity check failed: {:?} should sit outside ModelSilhouette",
            ev.bay_probe
        )));
    }
    let (Some((nb_min_x, nb_max_x)), Some((eb_min_x, eb_max_x))) = (ev.nb_bounds, ev.eb_bounds)
    else {
        return Err(StepError::Assertion(
            "per-side offset ModelBoundingBox must produce a single region".to_string(),
        ));
    };
    if ev.sides_nom_regions_len != 1 || ev.sides_eff_regions_len != 1 {
        return Err(StepError::Assertion(
            "per-side offset ModelBoundingBox must produce a single region".to_string(),
        ));
    }
    let delta = ev.tool_r + 1.0;
    if (nb_min_x - (-ev.half_x - ev.x_neg_off)).abs() > 1e-2
        || (nb_max_x - (ev.half_x + ev.x_pos_off)).abs() > 1e-2
        || (eb_min_x - (nb_min_x - delta)).abs() > 1e-2
        || (eb_max_x - (nb_max_x + delta)).abs() > 1e-2
    {
        return Err(StepError::Assertion(format!(
            "per-side/effective ModelBoundingBox AABB mismatch: nb=({nb_min_x:.3}..{nb_max_x:.3}), eb=({eb_min_x:.3}..{eb_max_x:.3})"
        )));
    }
    Ok(())
}

fn then_model_bounding_box_preserves_sharp_corners(world: &mut BddWorld) -> Result<(), StepError> {
    let ev = resolve_model_bbox_boundary_pair(world)?;
    if !ev.nom_warnings_empty || ev.nom_regions_len != 1 || ev.nom_outer_segs != 4 {
        return Err(StepError::Assertion(
            "ModelBoundingBox must emit a warning-free 4-segment rectangle".to_string(),
        ));
    }
    if !ev.sides_warnings_empty || ev.sides_eff_regions_len != 1 || ev.sides_eff_outer_segs != 4 {
        return Err(StepError::Assertion(
            "per-side offset ModelBoundingBox must preserve 4-segment sharp corners".to_string(),
        ));
    }
    Ok(())
}

fn then_model_bounding_box_clears_concave_bays(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?;
    let half_x = features.half_size_xy().x;
    let y_end = features
        .y_end_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.y_end_mm".to_string()))?;
    let bay_depth = features
        .bay_depth_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.bay_depth_mm".to_string()))?;

    let (rough_s, rough_o) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let tp_rough = cached_toolpath(world, rough_s, rough_o, "PrimaryRough")?;

    let bay_y_thresh = y_end - bay_depth + 2.0;
    let cuts_bay = tp_rough.segments_wcs.iter().any(|s| {
        is_cut_or_finish_motion(s)
            && s.end_wcs.x.abs() < 0.4 * half_x
            && s.end_wcs.y.abs() > bay_y_thresh
    });
    if !cuts_bay {
        return Err(StepError::Assertion(
            "Adaptive3D with ModelBoundingBox did not clear concave exterior bays".to_string(),
        ));
    }
    Ok(())
}

fn then_model_bounding_box_stops_short_of_stock_ends(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?;
    let half_x = features.half_size_xy().x;
    let (rough_s, rough_o) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let tool_r = world
        .cursor
        .op_params((rough_s, rough_o))
        .and_then(|p| p.tool_radius_mm)
        .ok_or_else(|| StepError::MissingState("PrimaryRough tool_radius_mm".to_string()))?;
    let tp_rough = cached_toolpath(world, rough_s, rough_o, "PrimaryRough")?;

    let max_abs_x = tp_rough
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| s.start_wcs.x.abs().max(s.end_wcs.x.abs()))
        .fold(0.0_f64, f64::max);
    let x_limit = half_x + tool_r + 1.5;
    if max_abs_x > x_limit {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox roughing extended to |X|={max_abs_x:.2} > limit {x_limit:.2} (towards extended stock ends)"
        )));
    }
    Ok(())
}

// ── Collapsed ModelBoundingBox Guard ─────────────────────────────────────────────────────────────

pub(super) fn then_collapsed_model_bounding_box_warns(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.cursor.setup_by_tag(SetupTag::Primary)?;
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?;
    let [collapse_neg_x_neg, collapse_neg_x_pos, _, _] = params
        .per_side_offsets_mm
        .ok_or_else(|| StepError::MissingState("collapsed per_side_offsets_mm".to_string()))?;
    let tool_r = params.tool_radius_mm.unwrap_or(3.0);

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve collapsed setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let mut cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolOutsideBoundary,
        5.0,
    );
    cfg.model_bounds_offset_x_neg = ParamLength::from_mm(collapse_neg_x_neg);
    cfg.model_bounds_offset_x_pos = ParamLength::from_mm(collapse_neg_x_pos);

    let res = resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, tool_r);
    if !res.nominal_region.is_empty() || !res.effective_region.is_empty() {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox must produce empty nominal and effective regions"
                .to_string(),
        ));
    }
    if !res.warnings.iter().any(|w| w.contains("collapsed")) {
        return Err(StepError::Assertion(format!(
            "collapsed ModelBoundingBox must emit a clear diagnostic warning, got: {:?}",
            res.warnings
        )));
    }
    Ok(())
}

fn then_collapsed_model_bounding_box_produces_no_passes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryRough)?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if world.cam_2d.last_gen_errors.is_empty() {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox toolpath generation must not silently succeed with invalid passes"
                .to_string(),
        ));
    }
    if world
        .toolpath_cache
        .get_for_operation(project, s_idx, o_idx, world.cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox must not cache invalid cutting passes".to_string(),
        ));
    }
    Ok(())
}

// ── Undercut3D SelectedRegions ───────────────────────────────────────────────────────────────────

fn then_undercut3d_respects_selected_region_mode(
    world: &mut BddWorld,
    mode: UndercutContainmentMode,
) -> Result<(), StepError> {
    let tag = match mode {
        UndercutContainmentMode::ToolInside => OpTag::ToolInside,
        UndercutContainmentMode::ToolOutside => OpTag::ToolOutside,
    };
    let (op_s, op_o) = world.cursor.op_by_tag(tag)?;
    let params = world.cursor.op_params_by_tag(tag)?;
    let win_cx = params
        .region_center_xy_mm
        .map(|c| c.x)
        .ok_or_else(|| StepError::MissingState(format!("{tag:?} region_center_xy_mm")))?;
    let win_w = params
        .region_size_xy_mm
        .map(|s| s.x)
        .ok_or_else(|| StepError::MissingState(format!("{tag:?} region_size_xy_mm")))?;
    let half_w = 0.5 * win_w;
    let r = params
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState(format!("{tag:?} tool_radius_mm")))?;

    match mode {
        UndercutContainmentMode::ToolInside => {
            let tp_in = cached_toolpath(world, op_s, op_o, "UndercutToolInside")?;
            let (min_in, max_in) = verify_cut_x_span_within(
                &tp_in,
                win_cx - half_w + r - 0.15,
                win_cx + half_w - r + 0.15,
                "Undercut3D ToolInsideBoundary",
            )?;
            if max_in - min_in <= 4.0 {
                return Err(StepError::Assertion(format!(
                    "Undercut3D ToolInside span too narrow: [{min_in:.2}, {max_in:.2}]"
                )));
            }
        }
        UndercutContainmentMode::ToolOutside => {
            let out_offset = params.boundary_offset_mm.unwrap_or(0.0);
            let tp_out = cached_toolpath(world, op_s, op_o, "UndercutToolOutside")?;
            let (min_out, max_out) = verify_cut_x_span_within(
                &tp_out,
                win_cx - half_w - r - out_offset - 0.15,
                win_cx + half_w + r + out_offset + 0.15,
                "Undercut3D ToolOutsideBoundary",
            )?;
            if !(min_out < win_cx - half_w && max_out > win_cx + half_w) {
                return Err(StepError::Assertion(format!(
                    "Undercut3D ToolOutside expected to extend beyond nominal window, got [{min_out:.2}, {max_out:.2}]"
                )));
            }
        }
    }
    Ok(())
}

// ── Deburr3D Auto-Detect SelectedRegions ─────────────────────────────────────────────────────────

fn then_deburr3d_restricted_to_selected_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let (left_s, left_o) = world.cursor.op_by_tag(OpTag::RestrictedRegion)?;
    let split_x = world
        .cursor
        .op_params((left_s, left_o))
        .and_then(|p| p.split_x_mm)
        .ok_or_else(|| StepError::MissingState("RestrictedRegion split_x_mm".to_string()))?;

    let tp_left = cached_toolpath(world, left_s, left_o, "DeburrRestricted")?;

    let mut left_cut_count = 0usize;
    for seg in &tp_left.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            left_cut_count += 1;
            if seg.start_wcs.x > split_x + 0.1 || seg.end_wcs.x > split_x + 0.1 {
                return Err(StepError::Assertion(format!(
                    "Deburr3D SelectedRegions escaped X <= {split_x:.2} at {:?}",
                    seg
                )));
            }
        }
    }
    if left_cut_count <= 10 {
        return Err(StepError::Assertion(format!(
            "Deburr3D SelectedRegions expected > 10 cut segments, got {left_cut_count}"
        )));
    }
    Ok(())
}
