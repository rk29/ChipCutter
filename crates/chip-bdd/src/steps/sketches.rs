//! 2D sketches, parametric formulas, construction geometry, face-anchored 3D sketches,
//! DXF/SVG vector import, and CAM typography BDD steps (`behavior/sketches/*.feature`, per the behavior testing rules).

use chip_cad::SurfaceKind;
use chip_cam::{
    BoxAnchor27, CamError, Setup, WcsOriginMode, WorkOffsetSlot, cad_binding_to_sketch_face,
};
use chip_math::{ArcPolyline2D, DVec2, MM_PER_INCH, ParamLength};
use chip_project::{CadReloadReport, ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{
    DxfImportReport, FaceSketchOriginMode, HersheyFontKind, HolePoint2D, RectAnchorMode,
    SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchTextSpec,
    SvgImportReport, TextHAlign, TextVAlign, VectorImportUnits,
};

use crate::{
    builders::geometry::{build_parametric_plate_step, build_synthetic_dxf_bytes},
    driver::DriverParametricSketchSpec,
    registry::{StepError, StepRegistry},
    steps::params::{SketchAnchorFace, TypographyStyle},
    world::BddWorld,
};

/// Tolerance for 2D sketch bounds & hole coordinates (`<= 0.05 mm`).
pub const SKETCH_GEOM_TOL_MM: f64 = 0.05;
/// Tolerance for imported vector bounds (`<= 0.1 mm`).
pub const VECTOR_IMPORT_TOL_MM: f64 = 0.1;

#[derive(Debug, Clone)]
pub struct Pure2dParametricState {
    pub stock_x_mm: f64,
    pub stock_y_mm: f64,
    pub stock_z_mm: f64,
    pub margin_mm: f64,
    pub corner_radius_mm: f64,
    pub bolt_circle_dia_mm: f64,
    pub hole_dia_mm: f64,
    pub hole_count: u32,
    pub start_angle_deg: f64,
    pub sketch_id: String,
    pub rect_entity_id: String,
    pub pattern_entity_id: String,
}

#[derive(Debug, Clone)]
pub struct ConstructionGeoState {
    pub sketch_id: String,
    pub machinable_center: DVec2,
    pub machinable_size: DVec2,
    pub helper_entity_id: String,
    pub helper_center: DVec2,
}

#[derive(Debug, Clone)]
pub struct FaceAnchoredSketchState {
    pub plate_x_mm: f64,
    pub plate_y_mm: f64,
    pub plate_z_v2_mm: f64,
    pub sketch_id: String,
    pub reload_report: Option<CadReloadReport>,
    pub misalignment_error: Option<CamError>,
}

#[derive(Debug, Clone)]
pub struct DxfImportScenarioState {
    pub dxf_bytes: Vec<u8>,
    pub outer_w_in: f64,
    pub outer_h_in: f64,
    pub island_w_in: f64,
    pub island_h_in: f64,
    pub report: Option<DxfImportReport>,
}

#[derive(Debug, Clone)]
pub struct SvgImportScenarioState {
    pub svg_bytes: Vec<u8>,
    pub dpi: f64,
    pub canvas_w_px: f64,
    pub canvas_h_px: f64,
    pub rect_x_px: f64,
    pub rect_y_px: f64,
    pub rect_w_px: f64,
    pub rect_h_px: f64,
    pub report: Option<SvgImportReport>,
}

#[derive(Debug, Clone)]
pub struct TypographyScenarioState {
    pub sketch: SketchLayer,
    pub cap_height_mm: f64,
    pub expected_region_count: usize,
    pub expected_sorted_islands: Vec<usize>,
    pub single_line_strokes: Vec<ArcPolyline2D>,
}

/// Scenario state for Domain 2 sketch, vector import, and typography BDD steps.
#[derive(Debug, Default)]
pub struct SketchesState {
    pub pure_2d: Option<Pure2dParametricState>,
    pub construction: Option<ConstructionGeoState>,
    pub face_anchored: Option<FaceAnchoredSketchState>,
    pub dxf_import: Option<DxfImportScenarioState>,
    pub svg_import: Option<SvgImportScenarioState>,
    pub typography: Option<TypographyScenarioState>,
    pub p44_m4: super::sketches_vector_and_fonts::SketchesP44State,
    pub p45_m2: super::sketches_hershey_snap::SketchesHersheySnapP45State,
}

impl SketchesState {
    /// Clones pure-data sketch state for [`crate::prefix_cache::PrefixSnapshot`], returning `None`
    /// if RAII temporary font files are currently held.
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        Some(Self {
            pure_2d: self.pure_2d.clone(),
            construction: self.construction.clone(),
            face_anchored: self.face_anchored.clone(),
            dxf_import: self.dxf_import.clone(),
            svg_import: self.svg_import.clone(),
            typography: self.typography.clone(),
            p44_m4: self.p44_m4.clone_pure_snapshot()?,
            p45_m2: self.p45_m2.clone(),
        })
    }
}

/// Registers all Domain 2 2D sketch, vector import, and typography BDD steps.
pub fn register(reg: &mut StepRegistry) {
    // Pure-2D parametric sketch & construction geometry
    reg.given(
        "a pure-2D project with flat stock",
        given_pure_2d_project_with_stock,
    );
    reg.when(
        "I add a parametric 2D sketch with stock-linked shapes and a hole pattern",
        when_add_parametric_sketch_linked_to_stock,
    );
    reg.then(
        "the sketch evaluates exact closed contours matching the stock-linked formulas",
        then_sketch_closed_contours_match_formulas,
    );
    reg.then(
        "the sketch evaluates exact hole locations matching the generated hole pattern",
        then_sketch_hole_locations_match_pattern,
    );
    reg.given(
        "a 2D sketch containing a machinable shape and a helper shape",
        given_pure_2d_sketch_with_machinable_and_helper,
    );
    reg.when(
        "I mark the helper shape as construction geometry and rebuild sketch regions",
        when_mark_helper_as_construction_and_rebuild,
    );
    reg.then(
        "the construction geometry is excluded from the sketch's machinable regions",
        then_construction_excluded_from_regions,
    );
    reg.then(
        "the non-construction shape remains available as a machinable region",
        then_non_construction_remains_machinable,
    );

    // Face-anchored 3D sketches & spindle alignment
    reg.given_param(
        "a project with an imported STEP model and a 2D sketch anchored to {face:SketchAnchorFace}",
        given_project_with_face_anchored_sketch,
    );
    reg.then(
        "the face-anchored sketch rebinds to the revised top planar face",
        then_face_anchored_sketch_rebinds,
    );
    reg.then(
        "the sketch plane aligns with the revised planar face height and orientation",
        then_sketch_plane_aligns_with_revised_face,
    );
    reg.when(
        "I attempt to extract machinable features from the misaligned face-anchored sketch for the setup",
        when_attempt_extract_misaligned_sketch,
    );
    reg.then(
        "the feature selection is rejected with a clear spindle-axis alignment error",
        then_selection_rejected_for_spindle_alignment,
    );

    // DXF & SVG vector import
    reg.given(
        "a DXF drawing with generated inch dimensions, a non-printing layer, a small endpoint gap, and an inner island",
        given_dxf_drawing_with_inch_gap_layer_island,
    );
    reg.then(
        "the imported sketch dimensions match the generated parameters",
        then_imported_sketch_dimensions_match,
    );
    reg.then(
        "non-printing layer geometry is omitted from the imported sketch",
        then_dxf_non_printing_layer_omitted,
    );
    reg.then(
        "the small endpoint gap is healed into a closed outer shape containing the inner island",
        then_dxf_gap_healed_with_inner_island,
    );
    reg.given(
        "a unitless SVG artwork with generated pixel dimensions and an upper-quadrant shape",
        given_unitless_svg_artwork,
    );
    reg.then(
        "the upper-quadrant shape is flipped into machining orientation",
        then_svg_upper_shape_flipped_y_up,
    );

    // CAM Typography (outline & single-line)
    reg.given(
        "a pure-2D sketch prepared for lettering",
        given_pure_2d_sketch_for_lettering,
    );
    reg.when_param(
        "I place {style:TypographyStyle} typography at a generated height",
        when_place_typography,
    );
    reg.then(
        "the sketch produces closed letter shapes scaled to the generated height",
        then_outline_typography_closed_and_scaled,
    );
    reg.then(
        "each letter with an enclosed counter contains the expected number of inner islands",
        then_outline_typography_has_expected_islands,
    );
    reg.then(
        "the typography produces open single-pass strokes with no filled outline regions",
        then_single_line_produces_open_strokes_no_regions,
    );
    reg.then(
        "the engraved strokes match the generated lettering height within tolerance",
        then_single_line_matches_height,
    );
}

fn when_place_typography(world: &mut BddWorld, style: TypographyStyle) -> Result<(), StepError> {
    match style {
        TypographyStyle::Outline => when_place_outline_typography(world),
        TypographyStyle::SingleLineEngraving => when_place_single_line_typography(world),
    }
}

// ── 6. Pure-2D parametric sketches & construction geometry ───────────────────────────────────────

fn make_pure_2d_setup(stock_x: f64, stock_y: f64, stock_z: f64) -> Setup {
    let mut setup = Setup::new("setup_1", "Pure-2D Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = crate::steps::common::fixed_box_stock(stock_x, stock_y, stock_z);
    setup
}

fn given_pure_2d_project_with_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_x = world.rng.f64_step("pure2d_stock_x_mm", 110.0, 200.0, 5.0);
    let stock_y = world.rng.f64_step("pure2d_stock_y_mm", 80.0, 150.0, 5.0);
    let stock_z = world.rng.f64_step("pure2d_stock_z_mm", 6.0, 18.0, 2.0);

    let mut project = ProjectDocument::new("Pure-2D Parametric Project");
    project.setups = vec![make_pure_2d_setup(stock_x, stock_y, stock_z)];

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.sketches.pure_2d = Some(Pure2dParametricState {
        stock_x_mm: stock_x,
        stock_y_mm: stock_y,
        stock_z_mm: stock_z,
        margin_mm: 0.0,
        corner_radius_mm: 0.0,
        bolt_circle_dia_mm: 0.0,
        hole_dia_mm: 0.0,
        hole_count: 0,
        start_angle_deg: 0.0,
        sketch_id: "sk_param_1".to_string(),
        rect_entity_id: "ent_rect_1".to_string(),
        pattern_entity_id: "ent_bc_1".to_string(),
    });
    Ok(())
}

fn when_add_parametric_sketch_linked_to_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let margin = world.rng.f64_step("sketch_margin_mm", 10.0, 24.0, 2.0);
    let corner_r = world.rng.f64_step("sketch_corner_r_mm", 2.0, 6.0, 1.0);
    let hole_count = world.rng.u32_range("sketch_bc_count", 4, 8);
    let hole_dia = world.rng.f64_step("sketch_hole_dia_mm", 4.0, 8.0, 0.5);
    let start_angle_deg = world.rng.f64_step("sketch_bc_start_deg", 0.0, 45.0, 15.0);

    let (stock_x, stock_y, sketch_id, rect_id, pat_id) = {
        let st = world
            .sketches
            .pure_2d
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.pure_2d".to_string()))?;
        (
            st.stock_x_mm,
            st.stock_y_mm,
            st.sketch_id.clone(),
            st.rect_entity_id.clone(),
            st.pattern_entity_id.clone(),
        )
    };
    let bc_dia = (stock_x.min(stock_y) * 0.45).round();
    world
        .rng
        .record_param("sketch_bc_dia_mm", format!("{bc_dia:.4}"));

    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_id = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup_1".to_string()))?
        .id
        .clone();

    let spec = DriverParametricSketchSpec {
        setup_id,
        sketch_id,
        sketch_name: "Parametric Plate".to_string(),
        rect_entity_id: rect_id,
        pattern_entity_id: pat_id,
        margin_mm: margin,
        corner_radius_mm: corner_r,
        bolt_circle_dia_mm: bc_dia,
        hole_dia_mm: hole_dia,
        hole_count,
        start_angle_deg,
    };
    world.driver.author_parametric_sketch(&mut project, &spec)?;
    world.mark_driver_exercised();
    world.install_project(project);

    if let Some(st) = world.sketches.pure_2d.as_mut() {
        st.margin_mm = margin;
        st.corner_radius_mm = corner_r;
        st.bolt_circle_dia_mm = bc_dia;
        st.hole_dia_mm = hole_dia;
        st.hole_count = hole_count;
        st.start_angle_deg = start_angle_deg;
    }
    Ok(())
}

fn then_sketch_closed_contours_match_formulas(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch_id, rect_entity_id, expected_w, expected_h, expected_ctr, corner_radius_mm) = {
        let st = world
            .sketches
            .pure_2d
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.pure_2d".to_string()))?;
        (
            st.sketch_id.clone(),
            st.rect_entity_id.clone(),
            st.stock_x_mm - st.margin_mm,
            st.stock_y_mm - st.margin_mm,
            DVec2::new(0.5 * st.stock_x_mm, 0.5 * st.stock_y_mm),
            st.corner_radius_mm,
        )
    };

    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    let rect = rep
        .entities
        .iter()
        .find(|e| e.id == rect_entity_id)
        .ok_or_else(|| StepError::MissingState(rect_entity_id.clone()))?;
    if !rect.closed {
        return Err(StepError::Assertion(
            "expected stock-linked perimeter contour to be closed".to_string(),
        ));
    }
    let ctr = rect.center_xy.map(DVec2::from_array).ok_or_else(|| {
        StepError::Assertion("inspected perimeter rectangle missing center_xy".to_string())
    })?;
    let actual_area = rect.signed_area_mm2.ok_or_else(|| {
        StepError::Assertion("inspected perimeter rectangle missing signed_area_mm2".to_string())
    })?;
    let expected_area = expected_w * expected_h
        - (4.0 - std::f64::consts::PI) * corner_radius_mm * corner_radius_mm;
    world.record_observation(
        "sketch.rect_size_mm",
        format!("{:.3}x{:.3}", rect.size_xy[0], rect.size_xy[1]),
    );
    world.record_observation("sketch.rect_area_mm2", format!("{actual_area:.3}"));

    if (rect.size_xy[0] - expected_w).abs() > SKETCH_GEOM_TOL_MM
        || (rect.size_xy[1] - expected_h).abs() > SKETCH_GEOM_TOL_MM
        || ctr.distance(expected_ctr) > SKETCH_GEOM_TOL_MM
        || (actual_area - expected_area).abs() > 0.25
    {
        return Err(StepError::Assertion(format!(
            "parametric contour center={ctr:?} size={:?} area={actual_area:.3} differs from expected center={expected_ctr:?} size=({expected_w:.3}, {expected_h:.3}) area={expected_area:.3}",
            rect.size_xy
        )));
    }

    let has_perim_region = rep
        .regions
        .iter()
        .any(|r| r.sub_layer.as_deref() == Some("PERIMETER") && r.area_mm2 > 0.0);
    if !has_perim_region {
        return Err(StepError::Assertion(
            "expected classified closed PERIMETER region on parametric sketch".to_string(),
        ));
    }
    Ok(())
}

/// Verifies evaluated bolt-circle holes match count, radius, angular spacing, and hole diameter.
pub fn verify_bolt_circle_holes(
    holes: &[chip_sketch::HolePoint2D],
    expected_center: DVec2,
    expected_bc_dia: f64,
    expected_hole_dia: f64,
    expected_count: u32,
    start_angle_deg: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if holes.len() != expected_count as usize {
        return Err(StepError::Assertion(format!(
            "expected {expected_count} bolt-circle holes, got {}",
            holes.len()
        )));
    }
    let bc_r = 0.5 * expected_bc_dia;
    for (idx, h) in holes.iter().enumerate() {
        let ang = (start_angle_deg + (idx as f64) * 360.0 / f64::from(expected_count)).to_radians();
        let expected_pt = expected_center + DVec2::new(bc_r * ang.cos(), bc_r * ang.sin());
        if h.center_xy.distance(expected_pt) > tol_mm
            || (h.diameter_mm - expected_hole_dia).abs() > tol_mm
        {
            return Err(StepError::Assertion(format!(
                "hole #{idx} at {:?} D={:.4} differs from expected {expected_pt:?} D={expected_hole_dia:.4}",
                h.center_xy, h.diameter_mm
            )));
        }
    }
    Ok(())
}

fn then_sketch_hole_locations_match_pattern(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch_id, pattern_entity_id, expected_ctr, bc_dia, hole_dia, hole_count, start_angle) = {
        let st = world
            .sketches
            .pure_2d
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.pure_2d".to_string()))?;
        (
            st.sketch_id.clone(),
            st.pattern_entity_id.clone(),
            DVec2::new(0.5 * st.stock_x_mm, 0.5 * st.stock_y_mm),
            st.bolt_circle_dia_mm,
            st.hole_dia_mm,
            st.hole_count,
            st.start_angle_deg,
        )
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    let pat_ent = rep
        .entities
        .iter()
        .find(|e| e.id == pattern_entity_id)
        .ok_or_else(|| StepError::MissingState(pattern_entity_id.clone()))?;
    let holes: Vec<HolePoint2D> = pat_ent
        .hole_centers_xy
        .iter()
        .zip(pat_ent.hole_diameters_mm.iter())
        .map(|(&c, &d)| HolePoint2D {
            center_xy: DVec2::from_array(c),
            diameter_mm: d,
        })
        .collect();
    world.record_observation("sketch.bolt_circle_holes", holes.len().to_string());
    verify_bolt_circle_holes(
        &holes,
        expected_ctr,
        bc_dia,
        hole_dia,
        hole_count,
        start_angle,
        SKETCH_GEOM_TOL_MM,
    )
}

fn given_pure_2d_sketch_with_machinable_and_helper(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_x = world.rng.f64_step("constr_stock_x_mm", 120.0, 180.0, 5.0);
    let stock_y = world.rng.f64_step("constr_stock_y_mm", 90.0, 140.0, 5.0);
    let mach_w = world.rng.f64_step("constr_mach_w_mm", 30.0, 50.0, 2.0);
    let mach_h = world.rng.f64_step("constr_mach_h_mm", 24.0, 40.0, 2.0);
    let helper_w = world.rng.f64_step("constr_helper_w_mm", 20.0, 36.0, 2.0);
    let helper_h = world.rng.f64_step("constr_helper_h_mm", 18.0, 30.0, 2.0);

    // Place machinable shape on left side and helper shape cleanly separated on right side.
    let mach_ctr = DVec2::new(stock_x * 0.28, stock_y * 0.5);
    let helper_ctr = DVec2::new(stock_x * 0.75, stock_y * 0.5);

    let mut project = ProjectDocument::new("Construction Geometry Project");
    project.setups = vec![make_pure_2d_setup(stock_x, stock_y, 12.0)];

    let mut sk = SketchLayer::new("sk_constr_1", "Layout Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_mach".to_string(),
        name: "Machinable Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(mach_ctr.x),
            y: ParamLength::from_mm(mach_ctr.y),
            width: ParamLength::from_mm(mach_w),
            height: ParamLength::from_mm(mach_h),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_helper".to_string(),
        name: "Alignment Helper".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(helper_ctr.x),
            y: ParamLength::from_mm(helper_ctr.y),
            width: ParamLength::from_mm(helper_w),
            height: ParamLength::from_mm(helper_h),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    if sk.regions.len() != 2 {
        return Err(StepError::Execution(format!(
            "expected 2 initial machinable regions before marking construction, got {}",
            sk.regions.len()
        )));
    }
    project.sketches.push(sk);

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.sketches.construction = Some(ConstructionGeoState {
        sketch_id: "sk_constr_1".to_string(),
        machinable_center: mach_ctr,
        machinable_size: DVec2::new(mach_w, mach_h),
        helper_entity_id: "ent_helper".to_string(),
        helper_center: helper_ctr,
    });
    Ok(())
}

fn when_mark_helper_as_construction_and_rebuild(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch_id, helper_id) = {
        let st = world
            .sketches
            .construction
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.construction".to_string()))?;
        (st.sketch_id.clone(), st.helper_entity_id.clone())
    };
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    world
        .driver
        .set_sketch_entity_construction(&mut project, &sketch_id, &helper_id, true)?;
    world.mark_driver_exercised();
    world.install_project(project);
    Ok(())
}

fn point_in_region_aabb(min_xy: [f64; 2], max_xy: [f64; 2], pt: DVec2) -> bool {
    pt.x >= min_xy[0] - 1e-4
        && pt.x <= max_xy[0] + 1e-4
        && pt.y >= min_xy[1] - 1e-4
        && pt.y <= max_xy[1] + 1e-4
}

fn then_construction_excluded_from_regions(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch_id, helper_id, helper_center) = {
        let st = world
            .sketches
            .construction
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.construction".to_string()))?;
        (
            st.sketch_id.clone(),
            st.helper_entity_id.clone(),
            st.helper_center,
        )
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    world.record_observation(
        "sketch.construction_closed_regions",
        rep.closed_region_count.to_string(),
    );
    let helper_is_constr = rep
        .entities
        .iter()
        .find(|e| e.id == helper_id)
        .is_some_and(|e| e.is_construction);
    if !helper_is_constr {
        return Err(StepError::Assertion(format!(
            "helper entity '{helper_id}' is not marked as construction geometry"
        )));
    }
    if rep
        .regions
        .iter()
        .any(|r| point_in_region_aabb(r.aabb_min_xy, r.aabb_max_xy, helper_center))
    {
        return Err(StepError::Assertion(format!(
            "construction geometry at {helper_center:?} still appears in machinable regions ({} regions)",
            rep.regions.len()
        )));
    }
    if rep.closed_region_count != 1 {
        return Err(StepError::Assertion(format!(
            "expected closed_region_count == 1 after marking helper as construction, got {}",
            rep.closed_region_count
        )));
    }
    Ok(())
}

fn then_non_construction_remains_machinable(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch_id, machinable_center, machinable_size) = {
        let st = world
            .sketches
            .construction
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.construction".to_string()))?;
        (
            st.sketch_id.clone(),
            st.machinable_center,
            st.machinable_size,
        )
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    if rep.regions.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected exactly 1 remaining machinable region, got {}",
            rep.regions.len()
        )));
    }
    let reg = &rep.regions[0];
    if !point_in_region_aabb(reg.aabb_min_xy, reg.aabb_max_xy, machinable_center) {
        return Err(StepError::Assertion(format!(
            "remaining machinable region [{:?}..{:?}] does not contain expected center {machinable_center:?}",
            reg.aabb_min_xy, reg.aabb_max_xy
        )));
    }
    let sz_x = reg.aabb_max_xy[0] - reg.aabb_min_xy[0];
    let sz_y = reg.aabb_max_xy[1] - reg.aabb_min_xy[1];
    world.record_observation("sketch.machinable_size_mm", format!("{sz_x:.3}x{sz_y:.3}"));
    if (sz_x - machinable_size.x).abs() > SKETCH_GEOM_TOL_MM
        || (sz_y - machinable_size.y).abs() > SKETCH_GEOM_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "remaining machinable region size ({sz_x:.3}, {sz_y:.3}) differs from expected {machinable_size:?}"
        )));
    }
    Ok(())
}

// ── 7. Face-anchored 3D sketches & spindle-axis alignment ────────────────────────────────────────

fn build_face_anchored_project(
    world: &mut BddWorld,
    anchor_to_side_face: bool,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("face_sk_plate_x_mm", 70.0, 110.0, 2.0);
    let ly = world.rng.f64_step("face_sk_plate_y_mm", 50.0, 80.0, 2.0);
    let lz_v1 = world.rng.f64_step("face_sk_plate_z1_mm", 14.0, 24.0, 1.0);
    let dz = world.rng.f64_step("face_sk_plate_dz_mm", 1.5, 4.5, 0.5);
    let lz_v2 = lz_v1 + dz;

    let step_v1 =
        build_parametric_plate_step("bdd_face_sk_v1.step", [lx, ly, lz_v1], 0.0, &[], &[], false)?;
    let doc_v1 = crate::steps::common::load_step_doc("bdd_face_sk_v1.step", step_v1.as_bytes())?;

    let target_face_id = doc_v1
        .faces
        .iter()
        .find(|f| match f.surface {
            SurfaceKind::Plane { normal, .. } => {
                if anchor_to_side_face {
                    normal.x > 0.99 && normal.z.abs() < 0.01
                } else {
                    normal.z > 0.99 && (f.aabb_mm.max.z - lz_v1).abs() < 0.05
                }
            }
            _ => false,
        })
        .map(|f| f.id)
        .ok_or_else(|| {
            StepError::Execution(format!(
                "could not locate target planar face (side={anchor_to_side_face}) in STEP block"
            ))
        })?;

    let cad_bind = doc_v1.bind_face(target_face_id).ok_or_else(|| {
        StepError::Execution("failed to create SelectionBinding for target planar face".to_string())
    })?;
    let face_binding = cad_binding_to_sketch_face(&cad_bind);

    let mut project = ProjectDocument::new("Face-Anchored Sketch Project");
    project.models.push(ModelEntry::new(
        "model_1",
        "bdd_face_sk_v1.step",
        compute_sha256_hex(step_v1.as_bytes()),
    ));

    let setup = Setup::new("setup_1", "Top Setup", WorkOffsetSlot::G54);
    project.setups = vec![setup];

    let mut sk = SketchLayer::new("sk_face_1", "Face Sketch", "setup_1");
    sk.anchor = SketchAnchor::PlanarFace {
        setup_id: "setup_1".to_string(),
        face_binding,
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_face_rect".to_string(),
        name: "Face Feature".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(12.0),
            height: ParamLength::from_mm(8.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    world.install_project(project);
    world.cad_doc = Some(doc_v1);
    world.set_primary_model_bytes("bdd_face_sk_v1.step", step_v1.into_bytes());
    world.cad_revision = 1;
    world.sketches.face_anchored = Some(FaceAnchoredSketchState {
        plate_x_mm: lx,
        plate_y_mm: ly,
        plate_z_v2_mm: lz_v2,
        sketch_id: "sk_face_1".to_string(),
        reload_report: None,
        misalignment_error: None,
    });
    Ok(())
}

fn given_project_with_top_face_anchored_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    build_face_anchored_project(world, false)
}

pub(crate) fn when_reload_step_with_changed_top_height(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .sketches
        .face_anchored
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.face_anchored".to_string()))?
        .clone();

    // Permute shell face order so FaceId genuinely changes on reload!
    let step_v2 = build_parametric_plate_step(
        "bdd_face_sk_v2.step",
        [st.plate_x_mm, st.plate_y_mm, st.plate_z_v2_mm],
        0.0,
        &[],
        &[],
        true,
    )?;
    let (v1_name, v1_bytes) = world
        .primary_model_bytes
        .clone()
        .ok_or_else(|| StepError::MissingState("primary_model_bytes".to_string()))?;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let outcome = world.driver.reload_step(
        &mut project,
        &v1_name,
        &v1_bytes,
        "bdd_face_sk_v2.step",
        step_v2.as_bytes(),
        false,
    )?;
    world.mark_driver_exercised();

    if let Some(m) = project.models.first_mut() {
        m.path = "bdd_face_sk_v2.step".to_string();
    }
    world.install_project(project);
    world.cad_doc = Some(outcome.cad_doc);
    world.model_files.clear();
    world.set_primary_model_bytes("bdd_face_sk_v2.step", step_v2.into_bytes());
    world.cad_revision = world.cad_revision.saturating_add(1);
    if let Some(slot) = world.sketches.face_anchored.as_mut() {
        slot.reload_report = Some(outcome.report);
    }
    Ok(())
}

fn then_face_anchored_sketch_rebinds(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch_id, expected_z_v2, warnings) = {
        let st = world
            .sketches
            .face_anchored
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.face_anchored".to_string()))?;
        let report = st
            .reload_report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("face_anchored.reload_report".to_string()))?;
        (
            st.sketch_id.clone(),
            st.plate_z_v2_mm,
            report.setup_wcs_warnings.clone(),
        )
    };
    if !warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "unexpected reload warnings while rebinding face-anchored sketch: {warnings:?}"
        )));
    }
    let cad_insp = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| StepError::Assertion(format!("query_cad_inspection failed: {e}")))?;
    let setup_insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let sk_insp = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, Some(0)))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    let plane = sk_insp.resolved_plane_wcs.ok_or_else(|| {
        StepError::Assertion("inspected face-anchored sketch missing resolved_plane_wcs".into())
    })?;
    world.record_observation("sketch.rebound_plane_z_wcs", format!("{:.4}", plane.z_wcs));
    if !plane.is_face_anchored {
        return Err(StepError::Assertion(
            "sketch anchor is no longer face-anchored after STEP reload".to_string(),
        ));
    }
    if (cad_insp.aabb_max_mm[2] - expected_z_v2).abs() > SKETCH_GEOM_TOL_MM {
        return Err(StepError::Assertion(format!(
            "reloaded CAD top Z {:.4} differs from expected {expected_z_v2:.4}",
            cad_insp.aabb_max_mm[2]
        )));
    }
    if plane.normal_wcs[2] < 0.999
        || (plane.z_wcs - setup_insp.model_aabb_max_wcs[2]).abs() > SKETCH_GEOM_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "rebound planar face normal={:?} z_wcs={:.4} differs from expected +Z at top face z_wcs={:.4}",
            plane.normal_wcs, plane.z_wcs, setup_insp.model_aabb_max_wcs[2]
        )));
    }
    Ok(())
}

fn then_sketch_plane_aligns_with_revised_face(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch_id, expected_z_v2) = {
        let st = world
            .sketches
            .face_anchored
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.face_anchored".to_string()))?;
        (st.sketch_id.clone(), st.plate_z_v2_mm)
    };
    let cad_insp = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| StepError::Assertion(format!("query_cad_inspection failed: {e}")))?;
    let setup_insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let sk_insp = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, Some(0)))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    let plane = sk_insp.resolved_plane_wcs.ok_or_else(|| {
        StepError::Assertion("inspected face-anchored sketch missing resolved_plane_wcs".into())
    })?;
    world.record_observation("sketch.aligned_plane_z_wcs", format!("{:.4}", plane.z_wcs));
    if plane.normal_wcs[2] < 0.999 {
        return Err(StepError::Assertion(format!(
            "resolved face-anchored sketch normal {:?} is not aligned with +Z",
            plane.normal_wcs
        )));
    }
    if (cad_insp.aabb_max_mm[2] - expected_z_v2).abs() > SKETCH_GEOM_TOL_MM
        || (plane.z_wcs - setup_insp.model_aabb_max_wcs[2]).abs() > SKETCH_GEOM_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "resolved face-anchored sketch plane Z={:.4} (CAD max Z={:.4}) differs from revised face Z={:.4} (WCS top={:.4})",
            plane.z_wcs, cad_insp.aabb_max_mm[2], expected_z_v2, setup_insp.model_aabb_max_wcs[2]
        )));
    }
    Ok(())
}

fn given_project_with_side_face_anchored_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    build_face_anchored_project(world, true)
}

fn when_attempt_extract_misaligned_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let sketch_id = world
        .sketches
        .face_anchored
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.face_anchored".to_string()))?
        .sketch_id
        .clone();

    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .ok_or_else(|| StepError::MissingState(sketch_id.clone()))?;
    let region_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::MissingState("side face sketch region".to_string()))?;

    let res = world
        .driver
        .extract_sketch_features(&project, 0, doc, model_ref, &sketch_id, &region_id)?;
    world.mark_driver_exercised();
    if let Some(st) = world.sketches.face_anchored.as_mut() {
        st.misalignment_error = res.err();
    }
    Ok(())
}

fn then_selection_rejected_for_spindle_alignment(world: &mut BddWorld) -> Result<(), StepError> {
    let err = world
        .sketches
        .face_anchored
        .as_ref()
        .and_then(|s| s.misalignment_error.as_ref())
        .ok_or_else(|| {
            StepError::Assertion(
                "expected misaligned face-anchored sketch extraction to fail, but it succeeded"
                    .to_string(),
            )
        })?;

    match err {
        CamError::SketchNotAlignedWithSetupZ { cos_z, .. }
            if cos_z.abs() < 0.05 && !err.to_string().trim().is_empty() =>
        {
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected CamError::SketchNotAlignedWithSetupZ with perpendicular cos_z, got {other:?}"
        ))),
    }
}

// ── 8. DXF & SVG vector artwork import ───────────────────────────────────────────────────────────

fn given_dxf_drawing_with_inch_gap_layer_island(world: &mut BddWorld) -> Result<(), StepError> {
    let outer_w_in = world.rng.f64_step("dxf_outer_w_in", 3.0, 6.0, 0.5);
    let outer_h_in = world.rng.f64_step("dxf_outer_h_in", 2.0, 4.5, 0.5);
    let island_w_in = world.rng.f64_step("dxf_island_w_in", 0.75, 1.5, 0.25);
    let island_h_in = world.rng.f64_step("dxf_island_h_in", 0.5, 1.0, 0.25);
    // Small gap strictly inside default 0.05 mm healing tolerance once scaled to mm!
    let gap_mm = world.rng.f64_range("dxf_gap_mm", 0.012, 0.032);
    let gap_in = gap_mm / MM_PER_INCH;

    let dxf_bytes =
        build_synthetic_dxf_bytes(outer_w_in, outer_h_in, island_w_in, island_h_in, gap_in);
    world.sketches.dxf_import = Some(DxfImportScenarioState {
        dxf_bytes,
        outer_w_in,
        outer_h_in,
        island_w_in,
        island_h_in,
        report: None,
    });
    Ok(())
}

fn given_project_with_face_anchored_sketch(
    world: &mut BddWorld,
    face: SketchAnchorFace,
) -> Result<(), StepError> {
    match face {
        SketchAnchorFace::TopPlanarFace => given_project_with_top_face_anchored_sketch(world),
        SketchAnchorFace::SidePlanarFacePerpendicularToSpindle => {
            given_project_with_side_face_anchored_sketch(world)
        }
    }
}

pub(crate) fn when_import_dxf_with_inch_override(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world
        .sketches
        .dxf_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.dxf_import".to_string()))?
        .dxf_bytes
        .clone();

    let report = world
        .driver
        .import_dxf(&bytes, VectorImportUnits::Inches, 0.05)?
        .map_err(|e| StepError::Execution(format!("DXF import failed: {e}")))?;
    world.mark_driver_exercised();

    if let Some(st) = world.sketches.dxf_import.as_mut() {
        st.report = Some(report);
    }
    Ok(())
}

fn inspect_standalone_sketch_via_driver(
    world: &mut BddWorld,
    sketch: &SketchLayer,
) -> Result<crate::driver::measurement_queries_types::SketchInspectionReport, StepError> {
    let mut proj = ProjectDocument::new("Sketch Inspection");
    proj.sketches.push(sketch.clone());
    let empty_files = std::collections::BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: Some(&proj),
        cad_doc: None,
        primary_model_bytes: None,
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let rep = world
        .driver
        .query_sketch_inspection(&env, &sketch.id, None, None)?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{}') failed: {e}",
                sketch.id
            ))
        })?;
    world.mark_driver_exercised();
    Ok(rep)
}

fn then_dxf_dimensions_match_mm(world: &mut BddWorld) -> Result<(), StepError> {
    let (unit_scale, expected_w_mm, expected_h_mm, sketch) = {
        let st = world
            .sketches
            .dxf_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.dxf_import".to_string()))?;
        let report = st
            .report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("dxf_import.report".to_string()))?;
        (
            report.unit_scale_to_mm,
            st.outer_w_in * MM_PER_INCH,
            st.outer_h_in * MM_PER_INCH,
            report.sketch.clone(),
        )
    };
    if (unit_scale - MM_PER_INCH).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "expected DXF unit_scale_to_mm == {MM_PER_INCH}, got {unit_scale}"
        )));
    }
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    if !insp.has_geometry {
        return Err(StepError::Assertion(
            "imported DXF sketch has no geometry".to_string(),
        ));
    }
    if insp.aabb_min_xy[0].abs() > VECTOR_IMPORT_TOL_MM
        || insp.aabb_min_xy[1].abs() > VECTOR_IMPORT_TOL_MM
        || (insp.aabb_max_xy[0] - expected_w_mm).abs() > VECTOR_IMPORT_TOL_MM
        || (insp.aabb_max_xy[1] - expected_h_mm).abs() > VECTOR_IMPORT_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "imported DXF bounds min={:?} max={:?} differ from expected [0..{expected_w_mm:.3}] x [0..{expected_h_mm:.3}]",
            insp.aabb_min_xy, insp.aabb_max_xy
        )));
    }
    Ok(())
}

fn then_dxf_non_printing_layer_omitted(world: &mut BddWorld) -> Result<(), StepError> {
    let (available_layers, sketch) = {
        let report = world
            .sketches
            .dxf_import
            .as_ref()
            .and_then(|s| s.report.as_ref())
            .ok_or_else(|| StepError::MissingState("dxf_import.report".to_string()))?;
        (report.available_layers.clone(), report.sketch.clone())
    };
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    let has_defpoints_avail = available_layers
        .iter()
        .any(|l| l.eq_ignore_ascii_case("DEFPOINTS"));
    let has_defpoints_sub = insp
        .sub_layers
        .iter()
        .any(|l| l.eq_ignore_ascii_case("DEFPOINTS"));
    let has_defpoints_ent = insp.entities.iter().any(|e| {
        e.sub_layer
            .as_deref()
            .is_some_and(|l| l.eq_ignore_ascii_case("DEFPOINTS"))
    });
    if has_defpoints_avail || has_defpoints_sub || has_defpoints_ent {
        return Err(StepError::Assertion(format!(
            "non-printing DEFPOINTS layer leaked into imported sketch (available={available_layers:?}, sub_layers={:?})",
            insp.sub_layers
        )));
    }
    Ok(())
}

fn then_dxf_gap_healed_with_inner_island(world: &mut BddWorld) -> Result<(), StepError> {
    let (outer_w_mm, outer_h_mm, sketch) = {
        let st = world
            .sketches
            .dxf_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.dxf_import".to_string()))?;
        let report = st
            .report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("dxf_import.report".to_string()))?;
        (
            st.outer_w_in * MM_PER_INCH,
            st.outer_h_in * MM_PER_INCH,
            report.sketch.clone(),
        )
    };
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    world.record_observation(
        "dxf.healed_endpoints",
        insp.has_healed_endpoints.to_string(),
    );
    world.record_observation("dxf.closed_regions", insp.closed_region_count.to_string());
    world.record_observation(
        "dxf.inner_islands",
        insp.total_inner_island_count.to_string(),
    );

    if !insp.has_healed_endpoints {
        return Err(StepError::Assertion(
            "expected HealedEndpointGap diagnostic on DXF import, got has_healed_endpoints=false"
                .to_string(),
        ));
    }
    if insp.open_chain_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 open chains after endpoint gap healing, got {}",
            insp.open_chain_count
        )));
    }
    if insp.closed_region_count != 1
        || insp.total_inner_island_count != 1
        || insp.regions.first().map_or(0, |r| r.island_count) != 1
    {
        return Err(StepError::Assertion(format!(
            "expected 1 outer region with 1 inner island, got {} regions ({} islands)",
            insp.closed_region_count, insp.total_inner_island_count
        )));
    }
    let outer_rect_area = outer_w_mm * outer_h_mm;
    let reg = &insp.regions[0];
    if reg.area_mm2 <= 0.0 || reg.area_mm2 >= outer_rect_area - 1.0 {
        return Err(StepError::Assertion(format!(
            "DXF region net area {:.3} mm2 did not subtract inner island from outer rectangle area {outer_rect_area:.3} mm2",
            reg.area_mm2
        )));
    }
    Ok(())
}

fn given_unitless_svg_artwork(world: &mut BddWorld) -> Result<(), StepError> {
    let dpi = world
        .rng
        .pick("svg_dpi", &[72.0_f64, 90.0, 96.0, 150.0])
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick SVG DPI".to_string()))?;
    let canvas_w_px = world.rng.f64_step("svg_canvas_w_px", 200.0, 480.0, 20.0);
    let canvas_h_px = world.rng.f64_step("svg_canvas_h_px", 160.0, 380.0, 20.0);

    // Place rectangle strictly in SVG upper half (`y_svg + h_svg < 0.45 * canvas_h_px`).
    let rect_x_px = canvas_w_px * 0.20;
    let rect_y_px = canvas_h_px * 0.10;
    let rect_w_px = canvas_w_px * 0.45;
    let rect_h_px = canvas_h_px * 0.25;

    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{canvas_w_px}" height="{canvas_h_px}" viewBox="0 0 {canvas_w_px} {canvas_h_px}">
  <g id="ART">
    <rect x="{rect_x_px}" y="{rect_y_px}" width="{rect_w_px}" height="{rect_h_px}" fill="none" stroke="black"/>
  </g>
</svg>"#
    );

    world.sketches.svg_import = Some(SvgImportScenarioState {
        svg_bytes: svg.into_bytes(),
        dpi,
        canvas_w_px,
        canvas_h_px,
        rect_x_px,
        rect_y_px,
        rect_w_px,
        rect_h_px,
        report: None,
    });
    Ok(())
}

pub(crate) fn when_import_svg_with_dpi(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, dpi) = {
        let st = world
            .sketches
            .svg_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.svg_import".to_string()))?;
        (st.svg_bytes.clone(), st.dpi)
    };

    let report = world
        .driver
        .import_svg(&bytes, dpi)?
        .map_err(|e| StepError::Execution(format!("SVG import failed: {e}")))?;
    world.mark_driver_exercised();

    if let Some(st) = world.sketches.svg_import.as_mut() {
        st.report = Some(report);
    }
    Ok(())
}

fn then_svg_dimensions_match_dpi(world: &mut BddWorld) -> Result<(), StepError> {
    let (
        canvas_size_mm,
        dpi,
        canvas_w_px,
        canvas_h_px,
        rect_x_px,
        rect_y_px,
        rect_w_px,
        rect_h_px,
        sketch,
    ) = {
        let st = world
            .sketches
            .svg_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.svg_import".to_string()))?;
        let report = st
            .report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("svg_import.report".to_string()))?;
        (
            report.canvas_size_mm,
            st.dpi,
            st.canvas_w_px,
            st.canvas_h_px,
            st.rect_x_px,
            st.rect_y_px,
            st.rect_w_px,
            st.rect_h_px,
            report.sketch.clone(),
        )
    };
    let px_to_mm = MM_PER_INCH / dpi;
    let expected_canvas_w = canvas_w_px * px_to_mm;
    let expected_canvas_h = canvas_h_px * px_to_mm;
    if (canvas_size_mm.x - expected_canvas_w).abs() > VECTOR_IMPORT_TOL_MM
        || (canvas_size_mm.y - expected_canvas_h).abs() > VECTOR_IMPORT_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "SVG canvas_size_mm {canvas_size_mm:?} differs from expected ({expected_canvas_w:.3}, {expected_canvas_h:.3}) at {dpi} DPI"
        )));
    }
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    let expected_min_x = rect_x_px * px_to_mm;
    let expected_max_x = (rect_x_px + rect_w_px) * px_to_mm;
    let expected_min_y = (canvas_h_px - (rect_y_px + rect_h_px)) * px_to_mm;
    let expected_max_y = (canvas_h_px - rect_y_px) * px_to_mm;
    if (insp.aabb_min_xy[0] - expected_min_x).abs() > VECTOR_IMPORT_TOL_MM
        || (insp.aabb_max_xy[0] - expected_max_x).abs() > VECTOR_IMPORT_TOL_MM
        || (insp.aabb_min_xy[1] - expected_min_y).abs() > VECTOR_IMPORT_TOL_MM
        || (insp.aabb_max_xy[1] - expected_max_y).abs() > VECTOR_IMPORT_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "SVG shape bounds min={:?} max={:?} differ from expected X=[{expected_min_x:.3}..{expected_max_x:.3}] Y=[{expected_min_y:.3}..{expected_max_y:.3}]",
            insp.aabb_min_xy, insp.aabb_max_xy
        )));
    }
    Ok(())
}

fn then_svg_upper_shape_flipped_y_up(world: &mut BddWorld) -> Result<(), StepError> {
    let (mid_y_mm, sketch) = {
        let st = world
            .sketches
            .svg_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.svg_import".to_string()))?;
        let report = st
            .report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("svg_import.report".to_string()))?;
        (0.5 * report.canvas_size_mm.y, report.sketch.clone())
    };
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    if insp.aabb_min_xy[1] <= mid_y_mm {
        return Err(StepError::Assertion(format!(
            "SVG upper-quadrant shape was not flipped into +Y up machining orientation: min.y={:.3} <= canvas mid_y={mid_y_mm:.3}",
            insp.aabb_min_xy[1]
        )));
    }
    Ok(())
}

fn then_imported_sketch_dimensions_match(world: &mut BddWorld) -> Result<(), StepError> {
    if world.sketches.dxf_import.is_some() {
        return then_dxf_dimensions_match_mm(world);
    }
    then_svg_dimensions_match_dpi(world)
}

// ── 9. CAM Typography (outline & single-line engraving) ──────────────────────────────────────────

fn given_pure_2d_sketch_for_lettering(world: &mut BddWorld) -> Result<(), StepError> {
    let sketch = SketchLayer::new("sk_text_1", "Lettering Sketch", "setup_1");
    world.sketches.typography = Some(TypographyScenarioState {
        sketch,
        cap_height_mm: 0.0,
        expected_region_count: 0,
        expected_sorted_islands: Vec::new(),
        single_line_strokes: Vec::new(),
    });
    Ok(())
}

fn when_place_outline_typography(world: &mut BddWorld) -> Result<(), StepError> {
    #[derive(Debug, Clone, Copy)]
    struct CounterWord {
        text: &'static str,
        regions: usize,
        sorted_islands: &'static [usize],
    }

    const WORDS: &[CounterWord] = &[
        CounterWord {
            text: "BO",
            regions: 2,
            sorted_islands: &[1, 2],
        },
        CounterWord {
            text: "AB",
            regions: 2,
            sorted_islands: &[1, 2],
        },
        CounterWord {
            text: "OD",
            regions: 2,
            sorted_islands: &[1, 1],
        },
        CounterWord {
            text: "B8O",
            regions: 3,
            sorted_islands: &[1, 2, 2],
        },
    ];

    let cap_height = world
        .rng
        .f64_step("outline_text_height_mm", 12.0, 28.0, 2.0);
    let chosen = world
        .rng
        .pick("outline_text_word", WORDS)
        .copied()
        .ok_or_else(|| {
            StepError::Execution("failed to pick outline typography word".to_string())
        })?;

    let spec = SketchTextSpec {
        content: chosen.text.to_string(),
        font: SketchFontSource::BuiltinSansBold,
        cap_height: ParamLength::from_mm(cap_height),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        h_align: TextHAlign::Left,
        v_align: TextVAlign::Baseline,
        ..SketchTextSpec::default()
    };

    let existing_sketch = world
        .sketches
        .typography
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?
        .sketch
        .clone();
    let sketch_id = existing_sketch.id.clone();

    let mut project = ProjectDocument::new("Outline Typography Project");
    project.setups = vec![make_pure_2d_setup(200.0, 100.0, 12.0)];
    project.sketches.push(existing_sketch);

    let _strokes = world
        .driver
        .add_typography_sketch(&mut project, &sketch_id, &spec)?;
    world.mark_driver_exercised();

    let updated_sketch = project
        .sketches
        .into_iter()
        .find(|s| s.id == sketch_id)
        .ok_or_else(|| {
            StepError::Execution("updated outline typography sketch missing".to_string())
        })?;

    let st = world
        .sketches
        .typography
        .as_mut()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
    st.sketch = updated_sketch;
    st.cap_height_mm = cap_height;
    st.expected_region_count = chosen.regions;
    st.expected_sorted_islands = chosen.sorted_islands.to_vec();
    Ok(())
}

fn then_outline_typography_closed_and_scaled(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch, expected_region_count, cap_height_mm) = {
        let st = world
            .sketches
            .typography
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
        (
            st.sketch.clone(),
            st.expected_region_count,
            st.cap_height_mm,
        )
    };
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    world.record_observation(
        "typography.outline_regions",
        insp.closed_region_count.to_string(),
    );
    world.record_observation(
        "typography.outline_height_mm",
        format!("{:.3}", insp.size_xy[1]),
    );
    if insp.closed_region_count != expected_region_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_region_count} closed glyph regions, got {}",
            insp.closed_region_count
        )));
    }
    if insp.open_chain_count != 0 {
        return Err(StepError::Assertion(format!(
            "outline typography unexpectedly produced {} open chain(s)",
            insp.open_chain_count
        )));
    }
    let tol = (cap_height_mm * 0.08).max(1.0);
    if (insp.size_xy[1] - cap_height_mm).abs() > tol {
        return Err(StepError::Assertion(format!(
            "outline typography height {:.3} mm differs from generated cap_height {cap_height_mm:.3} mm (tol={tol:.3})",
            insp.size_xy[1]
        )));
    }
    Ok(())
}

fn then_outline_typography_has_expected_islands(world: &mut BddWorld) -> Result<(), StepError> {
    let (sketch, expected_sorted) = {
        let st = world
            .sketches
            .typography
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
        (st.sketch.clone(), st.expected_sorted_islands.clone())
    };
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    let mut actual: Vec<usize> = insp.regions.iter().map(|r| r.island_count).collect();
    actual.sort_unstable();
    world.record_observation("typography.outline_islands", format!("{actual:?}"));
    if actual != expected_sorted {
        return Err(StepError::Assertion(format!(
            "outline typography sorted counter island counts {actual:?} differ from expected {expected_sorted:?}"
        )));
    }
    Ok(())
}

fn when_place_single_line_typography(world: &mut BddWorld) -> Result<(), StepError> {
    let cap_height = world.rng.f64_step("single_line_height_mm", 5.0, 18.0, 1.0);
    let font = world
        .rng
        .pick("single_line_font", &HersheyFontKind::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick single-line font".to_string()))?;
    // Open-stroke uppercase / numeric labels so every stroke is a single-pass open centerline chain.
    let label = world
        .rng
        .pick("single_line_label", &["CNC-27", "E-H-T", "M-N-X", "V-W-Z"])
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick single-line label".to_string()))?;

    let spec = SketchTextSpec {
        content: label.to_string(),
        font: SketchFontSource::Hershey { font },
        cap_height: ParamLength::from_mm(cap_height),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        h_align: TextHAlign::Left,
        v_align: TextVAlign::Baseline,
        ..SketchTextSpec::default()
    };
    let existing_sketch = world
        .sketches
        .typography
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?
        .sketch
        .clone();
    let sketch_id = existing_sketch.id.clone();

    let mut project = ProjectDocument::new("Single-Line Typography Project");
    project.setups = vec![make_pure_2d_setup(200.0, 100.0, 12.0)];
    project.sketches.push(existing_sketch);

    let strokes = world
        .driver
        .add_typography_sketch(&mut project, &sketch_id, &spec)?;
    world.mark_driver_exercised();

    let updated_sketch = project
        .sketches
        .into_iter()
        .find(|s| s.id == sketch_id)
        .ok_or_else(|| {
            StepError::Execution("updated single-line typography sketch missing".to_string())
        })?;

    let st = world
        .sketches
        .typography
        .as_mut()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
    st.sketch = updated_sketch;
    st.cap_height_mm = cap_height;
    st.single_line_strokes = strokes;
    Ok(())
}

fn then_single_line_produces_open_strokes_no_regions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (sketch, expected_stroke_count) = {
        let st = world
            .sketches
            .typography
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
        (st.sketch.clone(), st.single_line_strokes.len())
    };
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    world.record_observation(
        "typography.single_line_regions",
        insp.closed_region_count.to_string(),
    );
    world.record_observation(
        "typography.single_line_open_chains",
        insp.open_chain_count.to_string(),
    );
    if insp.closed_region_count != 0 {
        return Err(StepError::Assertion(format!(
            "single-line engraving typography must produce 0 filled outline regions, got {}",
            insp.closed_region_count
        )));
    }
    if insp.open_chain_count == 0 {
        return Err(StepError::Assertion(
            "single-line engraving typography produced zero open strokes".to_string(),
        ));
    }
    if expected_stroke_count > 0 && insp.open_chain_count != expected_stroke_count {
        return Err(StepError::Assertion(format!(
            "sketch open_chain_count ({}) disagrees with evaluated strokes ({expected_stroke_count})",
            insp.open_chain_count
        )));
    }
    let has_single_line_ent = insp
        .entities
        .iter()
        .any(|e| e.text_mode.as_deref() == Some("single_line_stroke") && !e.closed);
    if !has_single_line_ent {
        return Err(StepError::Assertion(
            "expected open single_line_stroke typography entity in sketch inspection".to_string(),
        ));
    }
    Ok(())
}

fn then_single_line_matches_height(world: &mut BddWorld) -> Result<(), StepError> {
    let (cap_height_mm, sketch) = {
        let st = world
            .sketches
            .typography
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
        (st.cap_height_mm, st.sketch.clone())
    };
    let insp = inspect_standalone_sketch_via_driver(world, &sketch)?;
    let tol = (cap_height_mm * 0.12).max(0.8);
    if (insp.size_xy[1] - cap_height_mm).abs() > tol {
        return Err(StepError::Assertion(format!(
            "single-line stroke height {:.3} mm differs from generated cap_height {cap_height_mm:.3} mm (tol={tol:.3})",
            insp.size_xy[1],
        )));
    }
    Ok(())
}

// ── Unit & Negative Assertion Tests (step-library self-testing — zero `.unwrap()` / `.expect()`) ────────────────────

#[cfg(test)]
mod tests {
    use chip_sketch::{DxfImportOptions, build_rectangle_polyline, import_dxf_bytes};

    use super::*;

    fn verify_parametric_rect_contour(
        poly: &ArcPolyline2D,
        expected_center: DVec2,
        expected_w: f64,
        expected_h: f64,
        expected_corner_r: f64,
        tol_mm: f64,
    ) -> Result<(), StepError> {
        if !poly.closed {
            return Err(StepError::Assertion(
                "expected stock-linked perimeter contour to be closed".to_string(),
            ));
        }
        let aabb = poly.exact_aabb();
        let sz = aabb.size();
        let ctr = aabb.center();
        let expected_area = expected_w * expected_h
            - (4.0 - std::f64::consts::PI) * expected_corner_r * expected_corner_r;
        let actual_area = poly.signed_area().abs();
        if (sz.x - expected_w).abs() > tol_mm
            || (sz.y - expected_h).abs() > tol_mm
            || ctr.distance(expected_center) > tol_mm
            || (actual_area - expected_area).abs() > 0.25
        {
            return Err(StepError::Assertion(format!(
                "parametric contour center={ctr:?} size={sz:?} area={actual_area:.3} differs from expected"
            )));
        }
        Ok(())
    }

    fn verify_construction_excluded(
        sk: &SketchLayer,
        helper_center: DVec2,
    ) -> Result<(), StepError> {
        if sk.regions.iter().any(|r| r.contains_point(helper_center)) {
            return Err(StepError::Assertion(
                "construction geometry still appears in machinable regions".to_string(),
            ));
        }
        if sk.closed_loop_count() != 1 {
            return Err(StepError::Assertion(
                "expected closed_loop_count() == 1".to_string(),
            ));
        }
        Ok(())
    }

    fn verify_dxf_inch_dimensions(
        report: &DxfImportReport,
        expected_w_mm: f64,
        expected_h_mm: f64,
        tol_mm: f64,
    ) -> Result<(), StepError> {
        if (report.unit_scale_to_mm - MM_PER_INCH).abs() > 1e-6 {
            return Err(StepError::Assertion(
                "expected DXF unit_scale_to_mm == 25.4".to_string(),
            ));
        }
        let aabb = report.sketch.exact_aabb();
        if !aabb.is_valid()
            || aabb.min.x.abs() > tol_mm
            || aabb.min.y.abs() > tol_mm
            || (aabb.max.x - expected_w_mm).abs() > tol_mm
            || (aabb.max.y - expected_h_mm).abs() > tol_mm
        {
            return Err(StepError::Assertion(
                "imported DXF bounds differ from expected".to_string(),
            ));
        }
        Ok(())
    }

    fn verify_outline_typography_islands(
        sk: &SketchLayer,
        expected_sorted: &[usize],
    ) -> Result<(), StepError> {
        let mut actual: Vec<usize> = sk.regions.iter().map(|r| r.islands_cw.len()).collect();
        actual.sort_unstable();
        if actual != expected_sorted {
            return Err(StepError::Assertion(format!(
                "outline typography sorted counter island counts {actual:?} != {expected_sorted:?}"
            )));
        }
        Ok(())
    }

    fn verify_single_line_strokes_open_no_regions(
        sk: &SketchLayer,
        strokes: &[ArcPolyline2D],
    ) -> Result<(), StepError> {
        if !sk.regions.is_empty() || strokes.is_empty() || strokes.iter().any(|p| p.closed) {
            return Err(StepError::Assertion(
                "single-line engraving typography invariant failed".to_string(),
            ));
        }
        Ok(())
    }

    #[test]
    fn negative_parametric_contour_and_bolt_circle_assertions_reject_wrong_geometry() {
        let poly = build_rectangle_polyline(chip_sketch::RectEvalSpec {
            anchor: RectAnchorMode::Center,
            anchor_xy: DVec2::new(50.0, 40.0),
            width_mm: 80.0,
            height_mm: 60.0,
            corner_radius_mm: 4.0,
            rotation_deg: 0.0,
        });
        assert!(
            matches!(
                verify_parametric_rect_contour(
                    &poly,
                    DVec2::new(50.0, 40.0),
                    90.0, // wrong width!
                    60.0,
                    4.0,
                    SKETCH_GEOM_TOL_MM
                ),
                Err(StepError::Assertion(_))
            ),
            "wrong rectangle width must fail parametric contour assertion"
        );

        let bc = SketchEntity::PointPattern(chip_sketch::PointPatternSpec::BoltCircle {
            center_x: ParamLength::from_mm(50.0),
            center_y: ParamLength::from_mm(40.0),
            bolt_circle_diameter: ParamLength::from_mm(40.0),
            hole_diameter: ParamLength::from_mm(6.0),
            count: 4,
            start_angle_deg: 0.0,
        });
        let holes = bc.evaluate_holes();
        assert!(
            matches!(
                verify_bolt_circle_holes(
                    &holes,
                    DVec2::new(50.0, 40.0),
                    40.0,
                    6.0,
                    6, // wrong count!
                    0.0,
                    SKETCH_GEOM_TOL_MM
                ),
                Err(StepError::Assertion(_))
            ),
            "wrong hole count must fail bolt-circle assertion"
        );
    }

    #[test]
    fn negative_construction_and_dxf_assertions_reject_defects() {
        let mut sk = SketchLayer::new("sk_neg", "Neg", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "r1".to_string(),
            name: "Active Helper".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(20.0),
                y: ParamLength::from_mm(20.0),
                width: ParamLength::from_mm(10.0),
                height: ParamLength::from_mm(10.0),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
            },
        });
        sk.rebuild_regions(None);
        assert!(
            matches!(
                verify_construction_excluded(&sk, DVec2::new(20.0, 20.0)),
                Err(StepError::Assertion(_))
            ),
            "non-construction helper still inside regions must fail assertion"
        );

        let dxf_bytes = build_synthetic_dxf_bytes(4.0, 3.0, 1.0, 0.75, 0.001);
        let report = match import_dxf_bytes(
            &dxf_bytes,
            &DxfImportOptions {
                units: VectorImportUnits::Inches,
                ..DxfImportOptions::default()
            },
        ) {
            Ok(r) => r,
            Err(e) => panic!("expected synthetic DXF to import, got {e}"),
        };
        // Unscaled inch dims (4.0 x 3.0 instead of 101.6 x 76.2) must fail!
        assert!(
            matches!(
                verify_dxf_inch_dimensions(&report, 4.0, 3.0, VECTOR_IMPORT_TOL_MM),
                Err(StepError::Assertion(_))
            ),
            "unscaled DXF dimensions must fail millimeter assertion"
        );
    }

    #[test]
    fn negative_typography_assertions_reject_wrong_island_counts_and_outline_as_single_line() {
        let mut sk = SketchLayer::new("sk_txt_neg", "Neg Text", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "txt_1".to_string(),
            name: "BO".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(SketchTextSpec {
                content: "BO".to_string(),
                font: SketchFontSource::BuiltinSansBold,
                cap_height: ParamLength::from_mm(20.0),
                ..SketchTextSpec::default()
            }),
        });
        sk.rebuild_regions(None);

        // Wrong expected island counts ([0, 0] instead of [1, 2]) must fail!
        assert!(
            matches!(
                verify_outline_typography_islands(&sk, &[0, 0]),
                Err(StepError::Assertion(_))
            ),
            "wrong counter island count must fail outline typography assertion"
        );

        // Passing outline sketch (which has filled regions!) into single-line verifier must fail!
        assert!(
            matches!(
                verify_single_line_strokes_open_no_regions(&sk, &[]),
                Err(StepError::Assertion(_))
            ),
            "filled outline regions must fail single-line typography assertion"
        );
    }
}
