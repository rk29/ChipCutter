//! 3D Machining Boundary `Then` assertions (`machining_boundaries_25d_and_3d.feature` Scenarios 1–5):
//! `ModelSilhouette`, empty `SelectedRegions` fallback warning, `Adaptive3D` containment &
//! cylindrical stock, and `ModelSilhouette` fill through-holes toggle.

use chip_cam::{
    ExtractedSelectionSummary, MachiningBoundaryConfig, MachiningBoundaryMode, SurfaceMesh3D,
    ToolContainmentMode, resolve_3d_boundary_config_detailed,
    resolve_3d_containment_region_detailed, stock_xy_region,
};
use chip_math::{DVec2, DisplayUnit};

use super::verify::{verify_report_has_warning_containing, verify_report_within_radius};
use crate::{
    context::{OpTag, SetupTag},
    registry::{StepError, StepRegistry},
    steps::{
        p54_toolpath_inspector::query_toolpath_inspection_ok,
        params::{BoxContainmentMode, ThroughHoleFillBehavior},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the model silhouette matches the circular part outline without corner air-cuts",
        then_circular_silhouette_no_corner_air_cuts,
    );
    reg.then_param(
        "3D Adaptive roughing honors the {mode:BoxContainmentMode} stock-box containment margin",
        then_adaptive3d_honors_box_containment_mode,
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
    let (op_s, op_o, extra_tol, label) =
        if let Ok((s, o)) = world.cursor.op_by_tag(OpTag::PrimaryFinish) {
            (s, o, 0.35, "Parallel3D ModelSilhouette")
        } else if let Ok((s, o)) = world.cursor.op_by_tag(OpTag::SecondaryFinish) {
            (s, o, 0.65, "Scallop3D ModelSilhouette")
        } else {
            return Err(StepError::MissingState(
                "PrimaryFinish or SecondaryFinish op tag".to_string(),
            ));
        };
    let tool_r = world
        .cursor
        .op_params((op_s, op_o))
        .and_then(|p| p.tool_radius_mm)
        .ok_or_else(|| StepError::MissingState(format!("{label} tool_radius_mm")))?;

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
        .get(op_s)
        .ok_or_else(|| StepError::MissingState(format!("setup {op_s}")))?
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

    let rep = query_toolpath_inspection_ok(world, op_s, op_o, false)?;
    let max_r = radius - tool_r + extra_tol;
    verify_report_within_radius(&rep, max_r, label)
}

// ── Empty SelectedRegions Fallback Warning ───────────────────────────────────────────────────────

pub(super) fn then_selected_regions_emits_fallback_warning(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (s_idx, o_idx) = world.cursor.op_by_tag(OpTag::PrimaryFinish)?;
    let rep = query_toolpath_inspection_ok(world, s_idx, o_idx, false)?;
    verify_report_has_warning_containing(
        &rep,
        &["Selected 2D Contours"],
        "Parallel3D empty SelectedRegions",
    )?;
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "expected safe fallback passes after empty SelectedRegions warning".to_string(),
        ));
    }
    Ok(())
}

// ── Adaptive3D Containment Modes, Negative Offset & Cylindrical Z Stock ──────────────────────────

fn then_adaptive3d_honors_box_containment_mode(
    world: &mut BddWorld,
    mode: BoxContainmentMode,
) -> Result<(), StepError> {
    let (tag, label) = match mode {
        BoxContainmentMode::ToolInside => (OpTag::ToolInside, "ToolInside"),
        BoxContainmentMode::ToolCenter => (OpTag::ToolCenter, "ToolCenter"),
        BoxContainmentMode::ToolOutside => (OpTag::ToolOutside, "ToolOutside"),
        BoxContainmentMode::NegativeOffset => (OpTag::NegativeOffset, "NegativeOffset"),
    };
    let (op_s, op_o) = world.cursor.op_by_tag(tag)?;
    let tool_r = world
        .cursor
        .op_params((op_s, op_o))
        .and_then(|p| p.tool_radius_mm)
        .ok_or_else(|| StepError::MissingState(format!("{label} tool_radius_mm")))?;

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
            .get(op_s)
            .ok_or_else(|| StepError::MissingState(format!("setup {op_s}")))?
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve box setup: {e}")))?;
        0.5 * resolved.stock.aabb_wcs().size().x
    };

    let rep = query_toolpath_inspection_ok(world, op_s, op_o, false)?;
    let max_xy = rep.cutting_bounds_min_wcs[0]
        .abs()
        .max(rep.cutting_bounds_max_wcs[0].abs())
        .max(rep.cutting_bounds_min_wcs[1].abs())
        .max(rep.cutting_bounds_max_wcs[1].abs());

    match mode {
        BoxContainmentMode::ToolInside => {
            if max_xy > half_stock - tool_r + 0.15 {
                return Err(StepError::Assertion(format!(
                    "Adaptive3D ToolInside must stay <= {:.2}, got {max_xy:.2}",
                    half_stock - tool_r
                )));
            }
        }
        BoxContainmentMode::NegativeOffset => {
            let neg_off = world
                .cursor
                .op_params((op_s, op_o))
                .and_then(|p| p.boundary_offset_mm)
                .map(f64::abs)
                .ok_or_else(|| {
                    StepError::MissingState("NegativeOffset boundary_offset_mm".to_string())
                })?;
            if max_xy > half_stock - neg_off + 0.15 {
                return Err(StepError::Assertion(format!(
                    "Adaptive3D negative offset (-{neg_off:.2}) must stay <= {:.2}, got {max_xy:.2}",
                    half_stock - neg_off
                )));
            }
        }
        BoxContainmentMode::ToolCenter => {
            let min_lo = half_stock - tool_r + 1.0;
            if !(max_xy <= half_stock + 0.15 && max_xy > min_lo) {
                return Err(StepError::Assertion(format!(
                    "Adaptive3D ToolCenter expected in ({min_lo:.2}, {:.2}], got {max_xy:.2}",
                    half_stock
                )));
            }
        }
        BoxContainmentMode::ToolOutside => {
            let min_lo = half_stock + 0.5;
            if !(max_xy <= half_stock + tool_r + 0.15 && max_xy > min_lo) {
                return Err(StepError::Assertion(format!(
                    "Adaptive3D ToolOutside (offset=0) expected in ({min_lo:.2}, {:.2}], got {max_xy:.2}",
                    half_stock + tool_r
                )));
            }
        }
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

    let rep_cyl = query_toolpath_inspection_ok(world, op_s, op_o, false)?;
    let max_cyl_r = cyl_r + tool_r + cyl_off + 0.25;
    verify_report_within_radius(&rep_cyl, max_cyl_r, "Adaptive3D Cylindrical Z-Stock")
}

// ── ModelSilhouette Fill Through-Holes Toggle ────────────────────────────────────────────────────

fn then_hollow_ring_filled_machines_interior_void(world: &mut BddWorld) -> Result<(), StepError> {
    let r_inner = world
        .cursor
        .require_model_features()?
        .inner_hole_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.inner_hole_radius_mm".to_string()))?;
    let (fill_s, fill_o) = world.cursor.op_by_tag(OpTag::FilledHoles)?;

    {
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
    }

    let rep_fill = query_toolpath_inspection_ok(world, fill_s, fill_o, false)?;
    let cut_moves = rep_fill.summary.cut_move_count + rep_fill.summary.finish_cut_move_count;
    let void_lim = r_inner - 1.5;
    let cuts_interior = rep_fill.cutting_bounds_min_wcs[0] < void_lim
        && rep_fill.cutting_bounds_max_wcs[0] > -void_lim
        && rep_fill.cutting_bounds_min_wcs[1] < void_lim
        && rep_fill.cutting_bounds_max_wcs[1] > -void_lim;
    if cut_moves == 0 || rep_fill.summary.cutting_distance_mm <= 0.0 || !cuts_interior {
        return Err(StepError::Assertion(format!(
            "Adaptive3D must machine inside the through-hole (|x|,|y| < {void_lim:.2}) when silhouette_fill_holes=true, got bounds [{:.2}..{:.2}]x[{:.2}..{:.2}]",
            rep_fill.cutting_bounds_min_wcs[0],
            rep_fill.cutting_bounds_max_wcs[0],
            rep_fill.cutting_bounds_min_wcs[1],
            rep_fill.cutting_bounds_max_wcs[1]
        )));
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

    {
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
    }

    let rep_keep = query_toolpath_inspection_ok(world, keep_s, keep_o, false)?;
    let cut_moves = rep_keep.summary.cut_move_count + rep_keep.summary.finish_cut_move_count;
    let spans_annular_ring = rep_keep.cutting_bounds_min_wcs[0] < -r_inner
        && rep_keep.cutting_bounds_max_wcs[0] > r_inner
        && rep_keep.cutting_bounds_min_wcs[1] < -r_inner
        && rep_keep.cutting_bounds_max_wcs[1] > r_inner;
    if cut_moves == 0 || rep_keep.summary.cutting_distance_mm <= 0.0 || !spans_annular_ring {
        return Err(StepError::Assertion(format!(
            "Adaptive3D must emit annular cuts around the ring (spanning ±{r_inner:.2}) when silhouette_fill_holes=false, got bounds [{:.2}..{:.2}]x[{:.2}..{:.2}]",
            rep_keep.cutting_bounds_min_wcs[0],
            rep_keep.cutting_bounds_max_wcs[0],
            rep_keep.cutting_bounds_min_wcs[1],
            rep_keep.cutting_bounds_max_wcs[1]
        )));
    }
    Ok(())
}
