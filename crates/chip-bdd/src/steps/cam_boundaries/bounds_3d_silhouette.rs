//! 3D Machining Boundary `Then` assertions (`machining_boundaries_25d_and_3d.feature` Scenarios 1–5):
//! `ModelSilhouette`, empty `SelectedRegions` fallback warning, `Adaptive3D` containment &
//! cylindrical stock, and `ModelSilhouette` fill through-holes toggle.

use chip_cam::{
    ExtractedSelectionSummary, GeneratedToolpath, MachiningBoundaryConfig, MachiningBoundaryMode,
    SurfaceMesh3D, ToolContainmentMode, resolve_3d_boundary_config_detailed,
    resolve_3d_containment_region_detailed, stock_xy_region,
};
use chip_math::{DVec2, DisplayUnit};

use super::verify::{verify_toolpath_has_warning_containing, verify_toolpath_within_radius};
use crate::{
    context::{OpTag, SetupTag},
    registry::{StepError, StepRegistry},
    steps::{
        common::{cached_toolpath, is_cut_or_finish_motion, max_non_rapid_xy},
        params::ThroughHoleFillBehavior,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the model silhouette matches the circular part outline without corner air-cuts",
        then_circular_silhouette_no_corner_air_cuts,
    );
    reg.then(
        "3D Adaptive roughing honors tool inside, center, outside, and negative boundary offsets on box stock",
        then_adaptive3d_honors_box_containment_and_negative_offset,
    );
    reg.then(
        "3D Adaptive roughing stays within the circular cylindrical raw stock footprint",
        then_adaptive3d_honors_cylindrical_stock,
    );
    reg.then_param(
        "{behavior:ThroughHoleFillBehavior} the central through-hole void",
        then_hollow_ring_through_hole_behavior,
    );
}

fn then_hollow_ring_through_hole_behavior(
    world: &mut BddWorld,
    behavior: ThroughHoleFillBehavior,
) -> Result<(), StepError> {
    match behavior {
        ThroughHoleFillBehavior::FilledMachinesInside => {
            then_hollow_ring_filled_machines_interior_void(world)
        }
        ThroughHoleFillBehavior::UnfilledSkips => {
            then_hollow_ring_unfilled_skips_interior_void(world)
        }
    }
}

// ── Circular Dome ModelSilhouette ────────────────────────────────────────────────────────────────

fn then_circular_silhouette_no_corner_air_cuts(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?;
    let radius = features
        .outer_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.outer_radius_mm".to_string()))?;
    let (par_s, par_o) = world.cursor.op_by_tag(OpTag::PrimaryFinish)?;
    let (sc_s, sc_o) = world.cursor.op_by_tag(OpTag::SecondaryFinish)?;
    let tool_r = world
        .cursor
        .op_params((par_s, par_o))
        .and_then(|p| p.tool_radius_mm)
        .ok_or_else(|| StepError::MissingState("PrimaryFinish tool_radius_mm".to_string()))?;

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
        .get(par_s)
        .ok_or_else(|| StepError::MissingState(format!("setup {par_s}")))?
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve dome setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let res_sil = resolve_3d_containment_region_detailed(
        &surface,
        &resolved,
        &empty_sel,
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
        tool_r,
    );
    if !res_sil.warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette unexpectedly warned: {:?}",
            res_sil.warnings
        )));
    }
    let expected_area = std::f64::consts::PI * radius * radius;
    let actual_area = res_sil.nominal_region.total_area_mm2();
    let rel_err = (actual_area - expected_area).abs() / expected_area;
    if rel_err >= 0.02 {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette area ({actual_area:.1} mm²) differs from πR² ({expected_area:.1} mm²) by {:.2}%",
            rel_err * 100.0
        )));
    }
    let corner_xy = 0.9 * radius;
    for corner in [
        DVec2::new(corner_xy, corner_xy),
        DVec2::new(-corner_xy, corner_xy),
        DVec2::new(corner_xy, -corner_xy),
        DVec2::new(-corner_xy, -corner_xy),
    ] {
        if res_sil.nominal_region.contains_point(corner) {
            return Err(StepError::Assertion(format!(
                "empty AABB corner {corner:?} must lie outside circular ModelSilhouette"
            )));
        }
    }

    let tp_par = cached_toolpath(world, par_s, par_o, "PrimaryFinish")?;
    let tp_sc = cached_toolpath(world, sc_s, sc_o, "SecondaryFinish")?;
    let max_r_par = radius - tool_r + 0.35;
    verify_toolpath_within_radius(&tp_par, max_r_par, "Parallel3D ModelSilhouette")?;
    verify_toolpath_within_radius(&tp_sc, max_r_par + 0.3, "Scallop3D ModelSilhouette")?;
    Ok(())
}

// ── Empty SelectedRegions Fallback Warning ───────────────────────────────────────────────────────

pub(super) fn then_selected_regions_emits_fallback_warning(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryFinish)?;
    let tp_warn = cached_toolpath(world, s_idx, o_idx, "PrimaryFinish")?;
    verify_toolpath_has_warning_containing(
        &tp_warn,
        &["Selected 2D Contours"],
        "Parallel3D empty SelectedRegions",
    )?;
    if tp_warn.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "expected safe fallback passes after empty SelectedRegions warning".to_string(),
        ));
    }
    Ok(())
}

// ── Adaptive3D Containment Modes, Negative Offset & Cylindrical Z Stock ──────────────────────────

fn then_adaptive3d_honors_box_containment_and_negative_offset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (in_s, in_o) = world.cursor.op_by_tag(OpTag::ToolInside)?;
    let (ctr_s, ctr_o) = world.cursor.op_by_tag(OpTag::ToolCenter)?;
    let (out_s, out_o) = world.cursor.op_by_tag(OpTag::ToolOutside)?;
    let (neg_s, neg_o) = world.cursor.op_by_tag(OpTag::NegativeOffset)?;

    let tool_r = world
        .cursor
        .op_params((in_s, in_o))
        .and_then(|p| p.tool_radius_mm)
        .ok_or_else(|| StepError::MissingState("ToolInside tool_radius_mm".to_string()))?;
    let neg_off = world
        .cursor
        .op_params((neg_s, neg_o))
        .and_then(|p| p.boundary_offset_mm)
        .map(f64::abs)
        .ok_or_else(|| StepError::MissingState("NegativeOffset boundary_offset_mm".to_string()))?;

    let half_stock = {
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
            .get(in_s)
            .ok_or_else(|| StepError::MissingState(format!("setup {in_s}")))?
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve box setup: {e}")))?;
        0.5 * resolved.stock.aabb_wcs().size().x
    };

    let tp_in = cached_toolpath(world, in_s, in_o, "ToolInside")?;
    let tp_ctr = cached_toolpath(world, ctr_s, ctr_o, "ToolCenter")?;
    let tp_out0 = cached_toolpath(world, out_s, out_o, "ToolOutside")?;
    let tp_neg = cached_toolpath(world, neg_s, neg_o, "NegativeOffset")?;
    let max_in = max_non_rapid_xy(&tp_in);
    let max_ctr = max_non_rapid_xy(&tp_ctr);
    let max_out0 = max_non_rapid_xy(&tp_out0);
    let max_neg = max_non_rapid_xy(&tp_neg);

    if max_in > half_stock - tool_r + 0.15 {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolInside must stay <= {:.2}, got {max_in:.2}",
            half_stock - tool_r
        )));
    }
    if max_neg > half_stock - neg_off + 0.15 {
        return Err(StepError::Assertion(format!(
            "Adaptive3D negative offset (-{neg_off:.2}) must stay <= {:.2}, got {max_neg:.2}",
            half_stock - neg_off
        )));
    }
    if !(max_ctr <= half_stock + 0.15 && max_ctr > max_in + 1.5) {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolCenter expected in ({:.2}, {:.2}], got {max_ctr:.2}",
            max_in + 1.5,
            half_stock
        )));
    }
    if !(max_out0 <= half_stock + tool_r + 0.15 && max_out0 > max_ctr + 1.5) {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolOutside (offset=0) expected in ({:.2}, {:.2}], got {max_out0:.2}",
            max_ctr + 1.5,
            half_stock + tool_r
        )));
    }
    Ok(())
}

fn then_adaptive3d_honors_cylindrical_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let cyl_setup_idx = world.cursor.setup_by_tag(SetupTag::CylindricalStock)?;
    let (op_s, op_o) = world.cursor.op_by_tag(OpTag::ToolOutside)?;
    let params = world.cursor.op_params_by_tag(OpTag::ToolOutside)?;
    let cyl_r = params
        .cyl_stock_radius_mm
        .ok_or_else(|| StepError::MissingState("cyl_stock_radius_mm".to_string()))?;
    let tool_r = params
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("cyl tool_radius_mm".to_string()))?;
    let cyl_off = params.boundary_offset_mm.unwrap_or(0.0);

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved_cyl = project
        .setups
        .get(cyl_setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup {cyl_setup_idx}")))?
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve cyl setup: {e}")))?;

    let cyl_reg = stock_xy_region(&resolved_cyl);
    let expected_area = std::f64::consts::PI * cyl_r * cyl_r;
    if (cyl_reg.total_area_mm2() - expected_area).abs() / expected_area >= 0.01 {
        return Err(StepError::Assertion(format!(
            "cylindrical stock XY area ({:.1}) does not match πR² ({expected_area:.1})",
            cyl_reg.total_area_mm2()
        )));
    }

    let tp_cyl = cached_toolpath(world, op_s, op_o, "ToolOutsideCyl")?;
    let max_cyl_r = cyl_r + tool_r + cyl_off + 0.25;
    verify_toolpath_within_radius(&tp_cyl, max_cyl_r, "Adaptive3D Cylindrical Z-Stock")
}

// ── ModelSilhouette Fill Through-Holes Toggle ────────────────────────────────────────────────────

fn cuts_inside_radius(tp: &GeneratedToolpath, probe_r: f64) -> bool {
    tp.segments_wcs.iter().any(|s| {
        is_cut_or_finish_motion(s)
            && (s.start_wcs.x.hypot(s.start_wcs.y) < probe_r
                || s.end_wcs.x.hypot(s.end_wcs.y) < probe_r)
    })
}

fn then_hollow_ring_filled_machines_interior_void(world: &mut BddWorld) -> Result<(), StepError> {
    let r_inner = world
        .cursor
        .require_model_features()?
        .inner_hole_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.inner_hole_radius_mm".to_string()))?;
    let (fill_s, fill_o) = world.cursor.op_by_tag(OpTag::FilledHoles)?;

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
        .get(fill_s)
        .ok_or_else(|| StepError::MissingState(format!("setup {fill_s}")))?
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve ring setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.5,
    );
    let res_filled =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 1.5);
    if !res_filled
        .nominal_region
        .regions
        .iter()
        .all(|r| r.islands_cw.is_empty())
        || !res_filled.effective_region.contains_point(DVec2::ZERO)
    {
        return Err(StepError::Assertion(
            "silhouette_fill_holes=true must fill interior through-hole and include origin"
                .to_string(),
        ));
    }

    let tp_fill = cached_toolpath(world, fill_s, fill_o, "FilledHoles")?;
    let probe_r = 0.55 * r_inner;
    if !cuts_inside_radius(&tp_fill, probe_r) {
        return Err(StepError::Assertion(
            "Adaptive3D must machine inside the through-hole when silhouette_fill_holes=true"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_hollow_ring_unfilled_skips_interior_void(world: &mut BddWorld) -> Result<(), StepError> {
    let r_inner = world
        .cursor
        .require_model_features()?
        .inner_hole_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.inner_hole_radius_mm".to_string()))?;
    let (keep_s, keep_o) = world.cursor.op_by_tag(OpTag::UnfilledHoles)?;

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
        .get(keep_s)
        .ok_or_else(|| StepError::MissingState(format!("setup {keep_s}")))?
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve ring setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let mut cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.5,
    );
    cfg.silhouette_fill_holes = false;
    let res_hollow =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 1.5);
    let hole_count: usize = res_hollow
        .nominal_region
        .regions
        .iter()
        .map(|r| r.islands_cw.len())
        .sum();
    if hole_count != 1 || res_hollow.effective_region.contains_point(DVec2::ZERO) {
        return Err(StepError::Assertion(format!(
            "silhouette_fill_holes=false must preserve 1 interior hole and exclude origin (holes={hole_count})"
        )));
    }

    let tp_keep = cached_toolpath(world, keep_s, keep_o, "UnfilledHoles")?;
    let probe_r = 0.55 * r_inner;
    if cuts_inside_radius(&tp_keep, probe_r) {
        return Err(StepError::Assertion(
            "Adaptive3D must skip the through-hole when silhouette_fill_holes=false".to_string(),
        ));
    }
    Ok(())
}
