//! 2D sketches, parametric formulas, construction geometry, face-anchored 3D sketches,
//! DXF/SVG vector import, and CAM typography BDD steps (`behavior/sketches/*.feature`, Rules 3 & 4).

use std::fmt::Write as _;

use chip_cad::{CadKernel, FaceId, MonstertruckKernel, SurfaceKind, TopologyGraph};
use chip_cam::{
    BoxAnchor27, CamError, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, Setup,
    StockConfig, WcsOriginMode, WorkOffsetSlot, cad_binding_to_sketch_face,
    extract_selection_features_with_sketches, resolve_sketch_world_frame_with_doc,
};
use chip_math::{
    Aabb2, ArcPolyline2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, MM_PER_INCH,
    ParamLength,
};
use chip_project::{
    CadReloadReport, ModelEntry, ProjectDocument, compute_sha256_hex,
    rebind_project_to_reloaded_cad,
};
use chip_sketch::{
    DxfImportError, DxfImportOptions, DxfImportReport, FaceSketchOriginMode, HersheyFontKind,
    PointPatternSpec, RectAnchorMode, SketchAnchor, SketchDiagnosticKind, SketchEntity,
    SketchEntityEntry, SketchFontSource, SketchLayer, SketchTextSpec, SvgImportError,
    SvgImportOptions, SvgImportReport, TextHAlign, TextVAlign, VectorImportUnits, import_dxf_bytes,
    import_svg_bytes,
};

use crate::{
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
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
    pub plate_z_v1_mm: f64,
    pub plate_z_v2_mm: f64,
    pub sketch_id: String,
    pub initial_face_id: FaceId,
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

#[derive(Debug, Clone, Copy)]
enum MalformedVectorKind {
    CorruptDxf,
    CorruptSvgXml,
    NonXmlSvg,
}

#[derive(Debug, Clone)]
pub struct MalformedVectorState {
    kind: MalformedVectorKind,
    payload: Vec<u8>,
    dxf_error: Option<String>,
    svg_error: Option<String>,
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
    pub malformed_vector: Option<MalformedVectorState>,
    pub typography: Option<TypographyScenarioState>,
}

/// Registers all Domain 2 2D sketch, vector import, and typography BDD steps.
pub fn register(reg: &mut StepRegistry) {
    // Pure-2D parametric sketch & construction geometry
    reg.given(
        "a pure-2D project with generated flat stock dimensions",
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
        "a pure-2D project with a 2D sketch containing a machinable shape and a helper shape",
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
    reg.given(
        "a project with an imported STEP model and a 2D sketch anchored to its top planar face",
        given_project_with_top_face_anchored_sketch,
    );
    reg.when(
        "I reload a revised STEP model whose top planar face height has changed",
        when_reload_step_with_changed_top_height,
    );
    reg.then(
        "the face-anchored sketch rebinds to the revised top planar face",
        then_face_anchored_sketch_rebinds,
    );
    reg.then(
        "the sketch plane aligns with the revised planar face height and orientation",
        then_sketch_plane_aligns_with_revised_face,
    );
    reg.given(
        "a project with an imported STEP model and a 2D sketch anchored to a side planar face perpendicular to the setup spindle axis",
        given_project_with_side_face_anchored_sketch,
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
    reg.when(
        "I import the DXF drawing with an inch unit override",
        when_import_dxf_with_inch_override,
    );
    reg.then(
        "the imported sketch dimensions match the generated inch dimensions converted to millimeters",
        then_dxf_dimensions_match_mm,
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
    reg.when(
        "I import the SVG artwork with a configured DPI scale",
        when_import_svg_with_dpi,
    );
    reg.then(
        "the imported sketch canvas and shape dimensions match the generated pixel dimensions scaled by the configured DPI",
        then_svg_dimensions_match_dpi,
    );
    reg.then(
        "the upper-quadrant shape is flipped into machining orientation",
        then_svg_upper_shape_flipped_y_up,
    );
    reg.given(
        "a malformed DXF or SVG vector file",
        given_malformed_dxf_or_svg_file,
    );
    reg.when(
        "I attempt to import the malformed vector file",
        when_attempt_import_malformed_vector,
    );
    reg.then(
        "the vector import fails with a clear parse error",
        then_vector_import_fails_with_parse_error,
    );

    // CAM Typography (outline & single-line)
    reg.given(
        "a pure-2D sketch prepared for lettering",
        given_pure_2d_sketch_for_lettering,
    );
    reg.when(
        "I place outline typography containing letters with enclosed counters at a generated height",
        when_place_outline_typography,
    );
    reg.then(
        "the sketch produces closed letter shapes scaled to the generated height",
        then_outline_typography_closed_and_scaled,
    );
    reg.then(
        "each letter with an enclosed counter contains the expected number of inner islands",
        then_outline_typography_has_expected_islands,
    );
    reg.when(
        "I place single-line engraving typography at a generated height",
        when_place_single_line_typography,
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

// ── 6. Pure-2D parametric sketches & construction geometry ───────────────────────────────────────

fn make_pure_2d_setup(stock_x: f64, stock_y: f64, stock_z: f64) -> Setup {
    let mut setup = Setup::new("setup_1", "Pure-2D Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x),
        depth_y: ParamLength::from_mm(stock_y),
        height_z: ParamLength::from_mm(stock_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    setup
}

fn given_pure_2d_project_with_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_x = world.rng.f64_step("pure2d_stock_x_mm", 110.0, 200.0, 5.0);
    let stock_y = world.rng.f64_step("pure2d_stock_y_mm", 80.0, 150.0, 5.0);
    let stock_z = world.rng.f64_step("pure2d_stock_z_mm", 6.0, 18.0, 2.0);

    let mut project = ProjectDocument::new("Pure-2D Parametric Project");
    project.setups = vec![make_pure_2d_setup(stock_x, stock_y, stock_z)];

    world.project = Some(project);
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

    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup_1".to_string()))?;

    let resolved = setup
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve pure-2D setup: {e}")))?;
    let eval_ctx = resolved.eval_context(DisplayUnit::Millimeter);

    let parse_len = |expr: &str| -> Result<ParamLength, StepError> {
        ParamLength::parse(expr, &eval_ctx)
            .map_err(|e| StepError::Execution(format!("parse formula '{expr}': {e}")))
    };

    let mut sketch = SketchLayer::new(&sketch_id, "Parametric Plate", &setup.id);
    sketch.entities.push(SketchEntityEntry {
        id: rect_id,
        name: "Stock-Linked Perimeter".to_string(),
        sub_layer: Some("PERIMETER".to_string()),
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: parse_len("stock_x / 2")?,
            y: parse_len("stock_y / 2")?,
            width: parse_len(&format!("stock_x - {margin}"))?,
            height: parse_len(&format!("stock_y - {margin}"))?,
            corner_radius: ParamLength::from_mm(corner_r),
            rotation_deg: 0.0,
        },
    });
    sketch.entities.push(SketchEntityEntry {
        id: pat_id,
        name: "Bolt Circle".to_string(),
        sub_layer: Some("HOLES".to_string()),
        is_construction: false,
        entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
            center_x: parse_len("stock_x / 2")?,
            center_y: parse_len("stock_y / 2")?,
            bolt_circle_diameter: ParamLength::from_mm(bc_dia),
            hole_diameter: ParamLength::from_mm(hole_dia),
            count: hole_count,
            start_angle_deg,
        }),
    });

    sketch.reevaluate(&eval_ctx);
    sketch.rebuild_regions(None);
    project.sketches.push(sketch);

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

/// Verifies the evaluated perimeter rectangle contour matches stock-linked width, height, center, and filleted area.
pub fn verify_parametric_rect_contour(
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
            "parametric contour center={ctr:?} size={sz:?} area={actual_area:.3} differs from expected center={expected_center:?} size=({expected_w:.3}, {expected_h:.3}) area={expected_area:.3}"
        )));
    }
    Ok(())
}

fn then_sketch_closed_contours_match_formulas(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .sketches
        .pure_2d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.pure_2d".to_string()))?;

    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == st.sketch_id)
        .ok_or_else(|| StepError::MissingState(st.sketch_id.clone()))?;
    let rect_ent = sk
        .entities
        .iter()
        .find(|e| e.id == st.rect_entity_id)
        .ok_or_else(|| StepError::MissingState(st.rect_entity_id.clone()))?;

    let expected_w = st.stock_x_mm - st.margin_mm;
    let expected_h = st.stock_y_mm - st.margin_mm;
    let expected_ctr = DVec2::new(0.5 * st.stock_x_mm, 0.5 * st.stock_y_mm);

    let poly = rect_ent.entity.to_arc_polyline();
    verify_parametric_rect_contour(
        &poly,
        expected_ctr,
        expected_w,
        expected_h,
        st.corner_radius_mm,
        SKETCH_GEOM_TOL_MM,
    )?;

    // Also verify the classified region exists on the PERIMETER sub-layer.
    let has_perim_region = sk
        .regions
        .iter()
        .any(|r| r.sub_layer.as_deref() == Some("PERIMETER") && r.outer_ccw.closed);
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
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .sketches
        .pure_2d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.pure_2d".to_string()))?;

    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == st.sketch_id)
        .ok_or_else(|| StepError::MissingState(st.sketch_id.clone()))?;
    let pat_ent = sk
        .entities
        .iter()
        .find(|e| e.id == st.pattern_entity_id)
        .ok_or_else(|| StepError::MissingState(st.pattern_entity_id.clone()))?;

    let holes = pat_ent.entity.evaluate_holes();
    verify_bolt_circle_holes(
        &holes,
        DVec2::new(0.5 * st.stock_x_mm, 0.5 * st.stock_y_mm),
        st.bolt_circle_dia_mm,
        st.hole_dia_mm,
        st.hole_count,
        st.start_angle_deg,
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

    world.project = Some(project);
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
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let sk = project
        .sketches
        .iter_mut()
        .find(|s| s.id == sketch_id)
        .ok_or(StepError::MissingState(sketch_id))?;

    let helper = sk
        .entities
        .iter_mut()
        .find(|e| e.id == helper_id)
        .ok_or(StepError::MissingState(helper_id))?;
    helper.is_construction = true;
    sk.rebuild_regions(None);
    Ok(())
}

/// Verifies construction geometry at `helper_center` does not appear in `sk.regions`.
pub fn verify_construction_excluded(
    sk: &SketchLayer,
    helper_center: DVec2,
) -> Result<(), StepError> {
    if sk.regions.iter().any(|r| r.contains_point(helper_center)) {
        return Err(StepError::Assertion(format!(
            "construction geometry at {helper_center:?} still appears in machinable regions ({} regions)",
            sk.regions.len()
        )));
    }
    if sk.closed_loop_count() != 1 {
        return Err(StepError::Assertion(format!(
            "expected closed_loop_count() == 1 after marking helper as construction, got {}",
            sk.closed_loop_count()
        )));
    }
    Ok(())
}

fn then_construction_excluded_from_regions(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .sketches
        .construction
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.construction".to_string()))?;
    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == st.sketch_id)
        .ok_or_else(|| StepError::MissingState(st.sketch_id.clone()))?;
    verify_construction_excluded(sk, st.helper_center)
}

fn then_non_construction_remains_machinable(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .sketches
        .construction
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.construction".to_string()))?;
    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == st.sketch_id)
        .ok_or_else(|| StepError::MissingState(st.sketch_id.clone()))?;

    if sk.regions.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected exactly 1 remaining machinable region, got {}",
            sk.regions.len()
        )));
    }
    let reg = &sk.regions[0];
    if !reg.contains_point(st.machinable_center) {
        return Err(StepError::Assertion(format!(
            "remaining machinable region does not contain expected center {:?}",
            st.machinable_center
        )));
    }
    let sz = reg.outer_ccw.exact_aabb().size();
    if (sz.x - st.machinable_size.x).abs() > SKETCH_GEOM_TOL_MM
        || (sz.y - st.machinable_size.y).abs() > SKETCH_GEOM_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "remaining machinable region size {sz:?} differs from expected {:?}",
            st.machinable_size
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
    let doc_v1 = MonstertruckKernel
        .load_step_bytes(
            "bdd_face_sk_v1.step",
            step_v1.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load STEP for face-anchored sketch: {e}")))?;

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

    world.project = Some(project);
    world.cad_doc = Some(doc_v1);
    world.cad_revision = 1;
    world.sketches.face_anchored = Some(FaceAnchoredSketchState {
        plate_x_mm: lx,
        plate_y_mm: ly,
        plate_z_v1_mm: lz_v1,
        plate_z_v2_mm: lz_v2,
        sketch_id: "sk_face_1".to_string(),
        initial_face_id: target_face_id,
        reload_report: None,
        misalignment_error: None,
    });
    Ok(())
}

fn given_project_with_top_face_anchored_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    build_face_anchored_project(world, false)
}

fn when_reload_step_with_changed_top_height(world: &mut BddWorld) -> Result<(), StepError> {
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
    let doc_v2 = MonstertruckKernel
        .load_step_bytes(
            "bdd_face_sk_v2.step",
            step_v2.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load Rev 2 STEP for face sketch: {e}")))?;
    let topo_v2 = TopologyGraph::build(&doc_v2);
    let sha_v2 = compute_sha256_hex(step_v2.as_bytes());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let report = rebind_project_to_reloaded_cad(
        project,
        0,
        &doc_v2,
        &topo_v2,
        &sha_v2,
        Some("bdd_face_sk_v2.step".to_string()),
    );

    world.cad_doc = Some(doc_v2);
    world.cad_revision = world.cad_revision.saturating_add(1);
    if let Some(slot) = world.sketches.face_anchored.as_mut() {
        slot.reload_report = Some(report);
    }
    Ok(())
}

/// Verifies `sketch` has rebound its `SketchAnchor::PlanarFace` to the top planar face at `expected_z_mm`.
pub fn verify_face_sketch_rebound_to_height(
    doc: &chip_cad::CadDocument,
    sketch: &SketchLayer,
    report: &CadReloadReport,
    expected_z_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if !report.setup_wcs_warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "unexpected reload warnings while rebinding face-anchored sketch: {:?}",
            report.setup_wcs_warnings
        )));
    }
    let SketchAnchor::PlanarFace { face_binding, .. } = &sketch.anchor else {
        return Err(StepError::Assertion(
            "sketch anchor is no longer SketchAnchor::PlanarFace".to_string(),
        ));
    };
    let face = doc
        .face(FaceId(face_binding.last_face_index))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "rebound FaceId({}) does not exist in revised CAD model",
                face_binding.last_face_index
            ))
        })?;
    let SurfaceKind::Plane { normal, .. } = face.surface else {
        return Err(StepError::Assertion(format!(
            "rebound sketch face is not planar: {:?}",
            face.surface
        )));
    };
    if normal.z < 0.999 || (face.aabb_mm.max.z - expected_z_mm).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "rebound planar face normal={normal:?} z={:.4} differs from expected +Z at z={expected_z_mm:.4}",
            face.aabb_mm.max.z
        )));
    }
    Ok(())
}

fn then_face_anchored_sketch_rebinds(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc_v2 = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let st = world
        .sketches
        .face_anchored
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.face_anchored".to_string()))?;
    let report = st
        .reload_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("face_anchored.reload_report".to_string()))?;
    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == st.sketch_id)
        .ok_or_else(|| StepError::MissingState(st.sketch_id.clone()))?;

    verify_face_sketch_rebound_to_height(doc_v2, sk, report, st.plate_z_v2_mm, SKETCH_GEOM_TOL_MM)
}

fn then_sketch_plane_aligns_with_revised_face(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc_v2 = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let st = world
        .sketches
        .face_anchored
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.face_anchored".to_string()))?;
    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup_1".to_string()))?;
    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == st.sketch_id)
        .ok_or_else(|| StepError::MissingState(st.sketch_id.clone()))?;

    let resolved = setup
        .resolve_with_sketches(doc_v2, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup for revised face sketch: {e}")))?;
    let sk_frame = resolve_sketch_world_frame_with_doc(doc_v2, sk, &resolved);

    if sk_frame.z_axis.dot(DVec3::Z) < 0.999 {
        return Err(StepError::Assertion(format!(
            "resolved face-anchored sketch z_axis {:?} is not aligned with +Z",
            sk_frame.z_axis
        )));
    }
    if (sk_frame.origin_mm.z - st.plate_z_v2_mm).abs() > SKETCH_GEOM_TOL_MM {
        return Err(StepError::Assertion(format!(
            "resolved face-anchored sketch plane Z={:.4} differs from revised face Z={:.4}",
            sk_frame.origin_mm.z, st.plate_z_v2_mm
        )));
    }
    Ok(())
}

fn given_project_with_side_face_anchored_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    build_face_anchored_project(world, true)
}

fn when_attempt_extract_misaligned_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let sketch_id = world
        .sketches
        .face_anchored
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.face_anchored".to_string()))?
        .sketch_id
        .clone();

    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup_1".to_string()))?;
    let resolved = setup
        .resolve_with_sketches(doc, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup for misaligned sketch: {e}")))?;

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

    let sel = GeometrySelectionItem::SketchRegion {
        sketch_id,
        region_id,
    };
    let res = extract_selection_features_with_sketches(doc, &project.sketches, &resolved, &[sel]);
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

/// Builds a minimal ASCII DXF document with:
/// - `$INSUNITS = 4` (mm) so an explicit inch override is verified,
/// - `ARTWORK` outer rectangle `[0..outer_w] x [0..outer_h]` with a small endpoint gap `gap_in`,
/// - `ARTWORK` centered inner island rectangle `[ix0..ix1] x [iy0..iy1]`,
/// - `DEFPOINTS` non-printing oversized border far outside the artwork bounds.
fn build_synthetic_dxf_bytes(
    outer_w_in: f64,
    outer_h_in: f64,
    island_w_in: f64,
    island_h_in: f64,
    gap_in: f64,
) -> Vec<u8> {
    let mut s = String::new();
    s.push_str("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    s.push_str("0\nSECTION\n2\nENTITIES\n");

    let push_line = |buf: &mut String, layer: &str, x0: f64, y0: f64, x1: f64, y1: f64| {
        let _ = write!(
            buf,
            "0\nLINE\n8\n{layer}\n10\n{x0:.8}\n20\n{y0:.8}\n30\n0.0\n11\n{x1:.8}\n21\n{y1:.8}\n31\n0.0\n"
        );
    };

    // Outer rectangle with deliberate small endpoint gap at (0, 0) -> (0, gap_in)
    push_line(&mut s, "ARTWORK", 0.0, 0.0, outer_w_in, 0.0);
    push_line(&mut s, "ARTWORK", outer_w_in, 0.0, outer_w_in, outer_h_in);
    push_line(&mut s, "ARTWORK", outer_w_in, outer_h_in, 0.0, outer_h_in);
    push_line(&mut s, "ARTWORK", 0.0, outer_h_in, 0.0, gap_in);

    // Centered closed inner island on ARTWORK
    let ix0 = 0.5 * (outer_w_in - island_w_in);
    let iy0 = 0.5 * (outer_h_in - island_h_in);
    let ix1 = ix0 + island_w_in;
    let iy1 = iy0 + island_h_in;
    push_line(&mut s, "ARTWORK", ix0, iy0, ix1, iy0);
    push_line(&mut s, "ARTWORK", ix1, iy0, ix1, iy1);
    push_line(&mut s, "ARTWORK", ix1, iy1, ix0, iy1);
    push_line(&mut s, "ARTWORK", ix0, iy1, ix0, iy0);

    // Oversized non-printing helper frame on DEFPOINTS (must be omitted!)
    let pad = 25.0;
    push_line(&mut s, "DEFPOINTS", -pad, -pad, outer_w_in + pad, -pad);
    push_line(
        &mut s,
        "DEFPOINTS",
        outer_w_in + pad,
        -pad,
        outer_w_in + pad,
        outer_h_in + pad,
    );
    push_line(
        &mut s,
        "DEFPOINTS",
        outer_w_in + pad,
        outer_h_in + pad,
        -pad,
        outer_h_in + pad,
    );
    push_line(&mut s, "DEFPOINTS", -pad, outer_h_in + pad, -pad, -pad);

    s.push_str("0\nENDSEC\n0\nEOF\n");
    s.into_bytes()
}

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

fn when_import_dxf_with_inch_override(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world
        .sketches
        .dxf_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.dxf_import".to_string()))?
        .dxf_bytes
        .clone();

    let report = import_dxf_bytes(
        &bytes,
        &DxfImportOptions {
            sketch_id: "sk_dxf_1".to_string(),
            sketch_name: "Imported DXF".to_string(),
            setup_id: "setup_1".to_string(),
            units: VectorImportUnits::Inches,
            join_tolerance_mm: 0.05,
            ..DxfImportOptions::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("DXF import failed: {e}")))?;

    if let Some(st) = world.sketches.dxf_import.as_mut() {
        st.report = Some(report);
    }
    Ok(())
}

/// Verifies DXF report scale and exact sketch AABB match `[0..expected_w_mm] x [0..expected_h_mm]`.
pub fn verify_dxf_inch_dimensions(
    report: &DxfImportReport,
    expected_w_mm: f64,
    expected_h_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if (report.unit_scale_to_mm - MM_PER_INCH).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "expected DXF unit_scale_to_mm == {MM_PER_INCH}, got {}",
            report.unit_scale_to_mm
        )));
    }
    let aabb = report.sketch.exact_aabb();
    if !aabb.is_valid() {
        return Err(StepError::Assertion(
            "imported DXF sketch has invalid bounding box".to_string(),
        ));
    }
    if aabb.min.x.abs() > tol_mm
        || aabb.min.y.abs() > tol_mm
        || (aabb.max.x - expected_w_mm).abs() > tol_mm
        || (aabb.max.y - expected_h_mm).abs() > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "imported DXF bounds min={:?} max={:?} differ from expected [0..{expected_w_mm:.3}] x [0..{expected_h_mm:.3}]",
            aabb.min, aabb.max
        )));
    }
    Ok(())
}

fn then_dxf_dimensions_match_mm(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .dxf_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.dxf_import".to_string()))?;
    let report = st
        .report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("dxf_import.report".to_string()))?;
    verify_dxf_inch_dimensions(
        report,
        st.outer_w_in * MM_PER_INCH,
        st.outer_h_in * MM_PER_INCH,
        VECTOR_IMPORT_TOL_MM,
    )
}

fn then_dxf_non_printing_layer_omitted(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .sketches
        .dxf_import
        .as_ref()
        .and_then(|s| s.report.as_ref())
        .ok_or_else(|| StepError::MissingState("dxf_import.report".to_string()))?;

    let has_defpoints_avail = report
        .available_layers
        .iter()
        .any(|l| l.eq_ignore_ascii_case("DEFPOINTS"));
    let has_defpoints_ent = report.sketch.entities.iter().any(|e| {
        e.sub_layer
            .as_deref()
            .is_some_and(|l| l.eq_ignore_ascii_case("DEFPOINTS"))
    });
    if has_defpoints_avail || has_defpoints_ent {
        return Err(StepError::Assertion(format!(
            "non-printing DEFPOINTS layer leaked into imported sketch (available={:?})",
            report.available_layers
        )));
    }
    Ok(())
}

fn then_dxf_gap_healed_with_inner_island(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .dxf_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.dxf_import".to_string()))?;
    let report = st
        .report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("dxf_import.report".to_string()))?;
    let sk = &report.sketch;

    let healed = sk
        .diagnostics
        .iter()
        .any(|d| d.kind == SketchDiagnosticKind::HealedEndpointGap);
    if !healed {
        return Err(StepError::Assertion(format!(
            "expected HealedEndpointGap diagnostic on DXF import, got {:?}",
            sk.diagnostics
        )));
    }
    if sk.open_chain_count() != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 open chains after endpoint gap healing, got {}",
            sk.open_chain_count()
        )));
    }
    if sk.regions.len() != 1 || sk.regions[0].islands_cw.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 outer region with 1 inner island, got {} regions (islands={:?})",
            sk.regions.len(),
            sk.regions
                .iter()
                .map(|r| r.islands_cw.len())
                .collect::<Vec<_>>()
        )));
    }

    let center_mm = DVec2::new(
        0.5 * st.outer_w_in * MM_PER_INCH,
        0.5 * st.outer_h_in * MM_PER_INCH,
    );
    let rim_mm = DVec2::new(
        0.1 * st.outer_w_in * MM_PER_INCH,
        0.5 * st.outer_h_in * MM_PER_INCH,
    );
    if sk.regions[0].contains_point(center_mm) {
        return Err(StepError::Assertion(
            "point inside inner island was incorrectly classified as inside outer region"
                .to_string(),
        ));
    }
    if !sk.regions[0].contains_point(rim_mm) {
        return Err(StepError::Assertion(
            "point between outer shape and inner island was not classified inside region"
                .to_string(),
        ));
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

fn when_import_svg_with_dpi(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, dpi) = {
        let st = world
            .sketches
            .svg_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.svg_import".to_string()))?;
        (st.svg_bytes.clone(), st.dpi)
    };

    let report = import_svg_bytes(
        &bytes,
        &SvgImportOptions {
            sketch_id: "sk_svg_1".to_string(),
            sketch_name: "Imported SVG".to_string(),
            setup_id: "setup_1".to_string(),
            svg_dpi: dpi,
            ..SvgImportOptions::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("SVG import failed: {e}")))?;

    if let Some(st) = world.sketches.svg_import.as_mut() {
        st.report = Some(report);
    }
    Ok(())
}

/// Verifies SVG report canvas size and shape bounds match `(px * 25.4 / dpi)` with `+Y up` flip.
pub fn verify_svg_dpi_and_orientation(
    report: &SvgImportReport,
    st: &SvgImportScenarioState,
    tol_mm: f64,
) -> Result<(), StepError> {
    let px_to_mm = MM_PER_INCH / st.dpi;
    let expected_canvas_w = st.canvas_w_px * px_to_mm;
    let expected_canvas_h = st.canvas_h_px * px_to_mm;

    if (report.canvas_size_mm.x - expected_canvas_w).abs() > tol_mm
        || (report.canvas_size_mm.y - expected_canvas_h).abs() > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "SVG canvas_size_mm {:?} differs from expected ({expected_canvas_w:.3}, {expected_canvas_h:.3}) at {} DPI",
            report.canvas_size_mm, st.dpi
        )));
    }

    let aabb = report.sketch.exact_aabb();
    let expected_min_x = st.rect_x_px * px_to_mm;
    let expected_max_x = (st.rect_x_px + st.rect_w_px) * px_to_mm;
    let expected_min_y = (st.canvas_h_px - (st.rect_y_px + st.rect_h_px)) * px_to_mm;
    let expected_max_y = (st.canvas_h_px - st.rect_y_px) * px_to_mm;

    if (aabb.min.x - expected_min_x).abs() > tol_mm
        || (aabb.max.x - expected_max_x).abs() > tol_mm
        || (aabb.min.y - expected_min_y).abs() > tol_mm
        || (aabb.max.y - expected_max_y).abs() > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "SVG shape bounds min={:?} max={:?} differ from expected X=[{expected_min_x:.3}..{expected_max_x:.3}] Y=[{expected_min_y:.3}..{expected_max_y:.3}]",
            aabb.min, aabb.max
        )));
    }
    Ok(())
}

fn then_svg_dimensions_match_dpi(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .svg_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.svg_import".to_string()))?;
    let report = st
        .report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("svg_import.report".to_string()))?;
    verify_svg_dpi_and_orientation(report, st, VECTOR_IMPORT_TOL_MM)
}

fn then_svg_upper_shape_flipped_y_up(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .svg_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.svg_import".to_string()))?;
    let report = st
        .report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("svg_import.report".to_string()))?;
    let aabb = report.sketch.exact_aabb();
    let mid_y_mm = 0.5 * report.canvas_size_mm.y;
    if aabb.min.y <= mid_y_mm {
        return Err(StepError::Assertion(format!(
            "SVG upper-quadrant shape was not flipped into +Y up machining orientation: min.y={:.3} <= canvas mid_y={mid_y_mm:.3}",
            aabb.min.y
        )));
    }
    Ok(())
}

fn given_malformed_dxf_or_svg_file(world: &mut BddWorld) -> Result<(), StepError> {
    let kind = world
        .rng
        .pick(
            "malformed_vector_kind",
            &[
                MalformedVectorKind::CorruptDxf,
                MalformedVectorKind::CorruptSvgXml,
                MalformedVectorKind::NonXmlSvg,
            ],
        )
        .copied()
        .ok_or_else(|| {
            StepError::Execution("failed to pick malformed vector variant".to_string())
        })?;

    let payload = match kind {
        MalformedVectorKind::CorruptDxf => {
            b"NOT_A_VALID_GROUP_CODE\nCORRUPT_DXF_CONTENT\n".to_vec()
        }
        MalformedVectorKind::CorruptSvgXml => {
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"100\" unclosed".to_vec()
        }
        MalformedVectorKind::NonXmlSvg => b"THIS IS DEFINITELY NOT AN SVG DOCUMENT".to_vec(),
    };

    world.sketches.malformed_vector = Some(MalformedVectorState {
        kind,
        payload,
        dxf_error: None,
        svg_error: None,
    });
    Ok(())
}

fn when_attempt_import_malformed_vector(world: &mut BddWorld) -> Result<(), StepError> {
    let (kind, payload) = {
        let st = world
            .sketches
            .malformed_vector
            .as_ref()
            .ok_or_else(|| StepError::MissingState("sketches.malformed_vector".to_string()))?;
        (st.kind, st.payload.clone())
    };

    match kind {
        MalformedVectorKind::CorruptDxf => {
            let err = import_dxf_bytes(&payload, &DxfImportOptions::default()).err();
            if let Some(st) = world.sketches.malformed_vector.as_mut() {
                st.dxf_error = err.map(|e| match e {
                    DxfImportError::DxfParse(msg) => msg,
                    other => other.to_string(),
                });
            }
        }
        MalformedVectorKind::CorruptSvgXml | MalformedVectorKind::NonXmlSvg => {
            let err = import_svg_bytes(&payload, &SvgImportOptions::default()).err();
            if let Some(st) = world.sketches.malformed_vector.as_mut() {
                st.svg_error = err.map(|e| match e {
                    SvgImportError::SvgParse(msg) => msg,
                    other => other.to_string(),
                });
            }
        }
    }
    Ok(())
}

fn then_vector_import_fails_with_parse_error(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .malformed_vector
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.malformed_vector".to_string()))?;

    let msg = match st.kind {
        MalformedVectorKind::CorruptDxf => st.dxf_error.as_deref(),
        MalformedVectorKind::CorruptSvgXml | MalformedVectorKind::NonXmlSvg => {
            st.svg_error.as_deref()
        }
    };
    match msg {
        Some(m) if !m.trim().is_empty() => Ok(()),
        _ => Err(StepError::Assertion(format!(
            "expected malformed {:?} import to fail with a clear parse error, got {:?}",
            st.kind, msg
        ))),
    }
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

    let st = world
        .sketches
        .typography
        .as_mut()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;

    st.sketch.entities.push(SketchEntityEntry {
        id: "ent_outline_text".to_string(),
        name: "Outline Lettering".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(spec),
    });
    st.sketch.rebuild_regions(None);
    st.cap_height_mm = cap_height;
    st.expected_region_count = chosen.regions;
    st.expected_sorted_islands = chosen.sorted_islands.to_vec();
    Ok(())
}

/// Verifies outline typography produced closed letter shapes scaled to `cap_height_mm`.
pub fn verify_outline_typography_closed_and_scaled(
    sk: &SketchLayer,
    expected_region_count: usize,
    cap_height_mm: f64,
) -> Result<(), StepError> {
    if sk.regions.len() != expected_region_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_region_count} closed glyph regions, got {}",
            sk.regions.len()
        )));
    }
    let mut overall = Aabb2::EMPTY;
    for reg in &sk.regions {
        if !reg.outer_ccw.closed {
            return Err(StepError::Assertion(
                "outline letter outer boundary is not closed".to_string(),
            ));
        }
        for isl in &reg.islands_cw {
            if !isl.closed {
                return Err(StepError::Assertion(
                    "outline letter inner counter island is not closed".to_string(),
                ));
            }
        }
        overall = overall.union(&reg.outer_ccw.exact_aabb());
    }
    let tol = (cap_height_mm * 0.08).max(1.0);
    if (overall.size().y - cap_height_mm).abs() > tol {
        return Err(StepError::Assertion(format!(
            "outline typography height {:.3} mm differs from generated cap_height {cap_height_mm:.3} mm (tol={tol:.3})",
            overall.size().y
        )));
    }
    Ok(())
}

/// Verifies sorted counter-island counts across outline glyph regions match `expected_sorted`.
pub fn verify_outline_typography_islands(
    sk: &SketchLayer,
    expected_sorted: &[usize],
) -> Result<(), StepError> {
    let mut actual: Vec<usize> = sk.regions.iter().map(|r| r.islands_cw.len()).collect();
    actual.sort_unstable();
    if actual != expected_sorted {
        return Err(StepError::Assertion(format!(
            "outline typography sorted counter island counts {actual:?} differ from expected {expected_sorted:?}"
        )));
    }
    Ok(())
}

fn then_outline_typography_closed_and_scaled(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .typography
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
    verify_outline_typography_closed_and_scaled(
        &st.sketch,
        st.expected_region_count,
        st.cap_height_mm,
    )
}

fn then_outline_typography_has_expected_islands(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .typography
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
    verify_outline_typography_islands(&st.sketch, &st.expected_sorted_islands)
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
    let strokes = spec.evaluate_polylines(None);

    let st = world
        .sketches
        .typography
        .as_mut()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;

    st.sketch.entities.push(SketchEntityEntry {
        id: "ent_single_line_text".to_string(),
        name: "Single-Line Engraving".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(spec),
    });
    st.sketch.rebuild_regions(None);
    st.cap_height_mm = cap_height;
    st.single_line_strokes = strokes;
    Ok(())
}

/// Verifies single-line typography yields open strokes and zero filled outline regions.
pub fn verify_single_line_strokes_open_no_regions(
    sk: &SketchLayer,
    strokes: &[ArcPolyline2D],
) -> Result<(), StepError> {
    if !sk.regions.is_empty() {
        return Err(StepError::Assertion(format!(
            "single-line engraving typography must produce 0 filled outline regions, got {}",
            sk.regions.len()
        )));
    }
    if strokes.is_empty() {
        return Err(StepError::Assertion(
            "single-line engraving typography produced zero strokes".to_string(),
        ));
    }
    if strokes.iter().any(|p| p.closed) {
        return Err(StepError::Assertion(
            "expected open single-pass strokes for single-line engraving label".to_string(),
        ));
    }
    if sk.open_chain_count() != strokes.len() {
        return Err(StepError::Assertion(format!(
            "sketch open_chain_count() ({}) disagrees with evaluated strokes ({})",
            sk.open_chain_count(),
            strokes.len()
        )));
    }
    Ok(())
}

fn then_single_line_produces_open_strokes_no_regions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .sketches
        .typography
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
    verify_single_line_strokes_open_no_regions(&st.sketch, &st.single_line_strokes)
}

fn then_single_line_matches_height(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .sketches
        .typography
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketches.typography".to_string()))?;
    let aabb = st
        .single_line_strokes
        .iter()
        .fold(Aabb2::EMPTY, |acc, p| acc.union(&p.exact_aabb()));
    let tol = (st.cap_height_mm * 0.12).max(0.8);
    if (aabb.size().y - st.cap_height_mm).abs() > tol {
        return Err(StepError::Assertion(format!(
            "single-line stroke height {:.3} mm differs from generated cap_height {:.3} mm (tol={tol:.3})",
            aabb.size().y,
            st.cap_height_mm
        )));
    }
    Ok(())
}

// ── Unit & Negative Assertion Tests (Rule 4 — zero `.unwrap()` / `.expect()`) ────────────────────

#[cfg(test)]
mod tests {
    use chip_sketch::build_rectangle_polyline;

    use super::*;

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

        let bc = SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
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
