//! 2D sketch primitives, entity editing, custom font typography, and complex DXF/SVG vector import
//! BDD steps (`behavior/sketches/sketch_primitives_and_vectors.feature`).

use std::f64::consts::PI;

use chip_cam::{
    ContourCompensation, GeometrySelectionItem, HeightReference, HeightSpec, Operation,
    OperationKind, Setup, StrategyParams, WorkOffsetSlot,
};
use chip_math::{Aabb2, ArcPolyline2D, ArcSegment2D, DVec2, DisplayUnit, ParamLength};
use chip_project::{ProjectDocument, compute_sha256_hex};
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, DxfImportReport, PointPatternSpec, PolygonSizingMode,
    SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchTextSpec, SlotLengthMode,
    SvgImportReport, TextHAlign, TextVAlign, VectorImportUnits,
};

use crate::{
    builders::{project::fixed_box_stock, tools::flat_endmill},
    registry::{StepError, StepRegistry},
    steps::{cad::TempDiskFile, params::SketchPrimitiveKind},
    template::StepArgs,
    world::BddWorld,
};

/// State for `behavior/sketches/sketch_primitives_and_vectors.feature`.
#[derive(Debug, Default)]
pub struct SketchesP44State {
    // Extended sketch primitives + entity move/remove CRUD
    pub primitives_sketch_id: Option<String>,
    pub active_entity_id: Option<String>,
    pub authored_kinds: Vec<SketchPrimitiveKind>,
    pub grid_holes_before_move: Vec<DVec2>,
    pub grid_holes_after_move: Vec<DVec2>,
    pub move_delta_mm: Option<(f64, f64)>,
    pub removed_entity_id: Option<String>,

    // Custom .ttf font outline typography + corrupt .ttf rejection
    pub custom_font_file: Option<TempDiskFile>,
    pub corrupt_font_file: Option<TempDiskFile>,
    pub custom_font_strokes: Vec<ArcPolyline2D>,
    pub baseline_unrotated_aabb: Option<Aabb2>,
    pub custom_font_aabb: Option<Aabb2>,
    pub custom_font_region_count: usize,
    pub corrupt_font_error: Option<String>,

    // Complex DXF (bulge arcs, splines, ellipses, blocks/inserts) & SVG (nested <g>, transforms, <use>)
    pub complex_dxf_bytes: Vec<u8>,
    pub complex_svg_bytes: Vec<u8>,
    pub complex_dxf_report: Option<DxfImportReport>,
    pub complex_svg_report: Option<SvgImportReport>,
}

impl SketchesP44State {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.custom_font_file.is_some() || self.corrupt_font_file.is_some() {
            return None;
        }
        Some(Self {
            primitives_sketch_id: self.primitives_sketch_id.clone(),
            active_entity_id: self.active_entity_id.clone(),
            authored_kinds: self.authored_kinds.clone(),
            grid_holes_before_move: self.grid_holes_before_move.clone(),
            grid_holes_after_move: self.grid_holes_after_move.clone(),
            move_delta_mm: self.move_delta_mm,
            removed_entity_id: self.removed_entity_id.clone(),
            custom_font_file: None,
            corrupt_font_file: None,
            custom_font_strokes: self.custom_font_strokes.clone(),
            baseline_unrotated_aabb: self.baseline_unrotated_aabb,
            custom_font_aabb: self.custom_font_aabb,
            custom_font_region_count: self.custom_font_region_count,
            corrupt_font_error: self.corrupt_font_error.clone(),
            complex_dxf_bytes: self.complex_dxf_bytes.clone(),
            complex_svg_bytes: self.complex_svg_bytes.clone(),
            complex_dxf_report: self.complex_dxf_report.clone(),
            complex_svg_report: self.complex_svg_report.clone(),
        })
    }
}

pub(crate) fn register(reg: &mut StepRegistry) {
    // Scenario Outline 1: Extended sketch primitives
    reg.when_param(
        "I author a {primitive:SketchPrimitiveKind} sketch entity",
        when_author_sketch_primitive,
    );
    reg.then_template(
        "the sketch evaluates {regions:usize} closed region(s) and {holes:usize} hole(s) for the {primitive:SketchPrimitiveKind} entity",
        then_sketch_evaluates_regions_and_holes,
    );

    // Scenarios 2, 3, 4: Move, Remove, and 2D Contour on authored sketch entities
    reg.given(
        "authored slot, regular-polygon, arc-polyline, and linear-hole-grid sketch entities",
        given_authored_all_four_sketch_primitives,
    );
    reg.given(
        "authored slot, regular-polygon, and arc-polyline sketch entities targeted by a 2D contour operation",
        given_authored_closed_primitives_with_contour_op,
    );
    reg.when_template(
        "I move the active sketch entity by {dx:VarNum} mm in X and {dy:VarNum} mm in Y",
        when_move_active_sketch_entity,
    );
    reg.then_template(
        "every evaluated hole in the linear hole grid shifts by {dx:VarNum} mm in X and {dy:VarNum} mm in Y",
        then_linear_hole_grid_shifted_by_delta,
    );
    reg.when(
        "I remove the active sketch entity",
        when_remove_active_sketch_entity,
    );
    reg.then_template(
        "the removed sketch entity is absent and {regions:usize} closed regions remain",
        then_removed_entity_absent_and_regions_remain,
    );
    reg.then(
        "the 2D contour operation produces a non-empty cutting toolpath across the authored sketch regions",
        then_authored_primitives_contour_toolpath_non_empty,
    );

    // Scenarios 5 & 6: Custom font outline typography & corrupt font rejection
    reg.when(
        "I place custom-font outline typography with alignment, rotation, and letter spacing",
        when_place_custom_font_outline_typography,
    );
    reg.then(
        "the custom font outline typography produces aligned, rotated, and spaced closed letter shapes suitable for carving",
        then_custom_font_typography_aligned_rotated_spaced,
    );
    reg.given(
        "a corrupt font file on disk",
        given_corrupt_font_file_on_disk,
    );
    reg.when(
        "I attempt to place typography using the corrupt font file",
        when_attempt_place_corrupt_font_typography,
    );
    reg.then(
        "typography placement fails with a corrupt-font-file error",
        then_rejects_corrupt_font_file,
    );

    // Scenarios 7 & 8: Complex DXF & complex SVG imports (no silent op injection!)
    reg.given(
        "a complex DXF drawing containing arcs, splines, ellipses, and blocks",
        given_complex_dxf_drawing,
    );
    reg.given(
        "a complex SVG artwork containing nested groups and transforms",
        given_complex_svg_artwork,
    );
    reg.then_template(
        "the imported complex DXF drawing resolves into at least {min_regions:usize} closed machinable profiles",
        then_complex_dxf_resolves_closed_profiles,
    );
    reg.then_template(
        "the imported nested SVG artwork resolves into at least {min_regions:usize} closed machinable profiles",
        then_complex_svg_resolves_closed_profiles,
    );
}

// ── Extended Sketch Primitives & Entity Move/Remove CRUD ─────────────────────────────────────────

fn author_single_primitive(
    world: &mut BddWorld,
    primitive: SketchPrimitiveKind,
) -> Result<(), StepError> {
    let mut project = match world.project.take() {
        Some(p) => p,
        None => {
            let mut p = ProjectDocument::new("Sketch Primitives Project");
            let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
            setup.stock = fixed_box_stock(80.0, 60.0, 10.0, 0.0);
            p.setups.push(setup);
            p
        }
    };
    let setup_idx = world.active_setup_idx;
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let setup_id = setup.id.clone();
    let (stock_w, stock_h) = match &setup.stock {
        chip_cam::StockConfig::FixedBox {
            width_x, depth_y, ..
        } => (width_x.value_mm, depth_y.value_mm),
        _ => (70.0, 60.0),
    };

    let sketch_id = world
        .sketches
        .p44_m4
        .primitives_sketch_id
        .clone()
        .unwrap_or_else(|| "sk_p44_primitives".to_string());
    if !project.sketches.iter().any(|s| s.id == sketch_id) {
        project.sketches.push(SketchLayer::new(
            &sketch_id,
            "P44 Primitives Layout",
            &setup_id,
        ));
    }

    let entry = match primitive {
        SketchPrimitiveKind::Slot => SketchEntityEntry {
            id: "ent_slot".to_string(),
            name: "Mount Slot".to_string(),
            sub_layer: Some("SLOTS".to_string()),
            is_construction: false,
            entity: SketchEntity::Slot {
                mode: SlotLengthMode::OverallLength,
                x: ParamLength::from_mm(stock_w * 0.28),
                y: ParamLength::from_mm(stock_h * 0.28),
                length: ParamLength::from_mm(18.0),
                width: ParamLength::from_mm(7.0),
                angle_deg: 0.0,
            },
        },
        SketchPrimitiveKind::RegularPolygon => SketchEntityEntry {
            id: "ent_polygon".to_string(),
            name: "Hex Boss".to_string(),
            sub_layer: Some("BOSSES".to_string()),
            is_construction: false,
            entity: SketchEntity::RegularPolygon {
                center_x: ParamLength::from_mm(stock_w * 0.72),
                center_y: ParamLength::from_mm(stock_h * 0.28),
                sides: 6,
                sizing: PolygonSizingMode::AcrossFlats,
                diameter: ParamLength::from_mm(14.0),
                corner_radius: ParamLength::from_mm(1.0),
                rotation_deg: 0.0,
            },
        },
        SketchPrimitiveKind::ArcPolyline => {
            let cx = stock_w * 0.28;
            let cy = stock_h * 0.72;
            let r = 6.0;
            let half_len = 5.0;
            let p_bl = DVec2::new(cx - half_len, cy - r);
            let p_br = DVec2::new(cx + half_len, cy - r);
            let p_tr = DVec2::new(cx + half_len, cy + r);
            let p_tl = DVec2::new(cx - half_len, cy + r);
            let poly = ArcPolyline2D {
                segments: vec![
                    ArcSegment2D::Line {
                        start: p_bl,
                        end: p_br,
                    },
                    ArcSegment2D::Arc {
                        start: p_br,
                        end: p_tr,
                        center: DVec2::new(cx + half_len, cy),
                        radius: r,
                        ccw: true,
                    },
                    ArcSegment2D::Line {
                        start: p_tr,
                        end: p_tl,
                    },
                    ArcSegment2D::Arc {
                        start: p_tl,
                        end: p_bl,
                        center: DVec2::new(cx - half_len, cy),
                        radius: r,
                        ccw: true,
                    },
                ],
                closed: true,
            };
            SketchEntityEntry {
                id: "ent_arc_poly".to_string(),
                name: "Curved Polyline".to_string(),
                sub_layer: Some("PROFILES".to_string()),
                is_construction: false,
                entity: SketchEntity::Polyline {
                    polyline: poly,
                    translate_x: ParamLength::from_mm(0.0),
                    translate_y: ParamLength::from_mm(0.0),
                    scale: 1.0,
                    rotation_deg: 0.0,
                },
            }
        }
        SketchPrimitiveKind::LinearHoleGrid => SketchEntityEntry {
            id: "ent_hole_grid".to_string(),
            name: "Linear Hole Grid".to_string(),
            sub_layer: Some("HOLES".to_string()),
            is_construction: false,
            entity: SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                origin_x: ParamLength::from_mm(stock_w * 0.62),
                origin_y: ParamLength::from_mm(stock_h * 0.64),
                count_x: 2,
                count_y: 2,
                spacing_x: ParamLength::from_mm(8.0),
                spacing_y: ParamLength::from_mm(8.0),
                angle_deg: 0.0,
                hole_diameter: ParamLength::from_mm(4.5),
            }),
        },
    };

    let entity_id = entry.id.clone();
    world
        .driver
        .author_sketch_entity(&mut project, &sketch_id, &entry)?;
    world.mark_driver_exercised();

    if primitive == SketchPrimitiveKind::LinearHoleGrid {
        let sk = project
            .sketches
            .iter()
            .find(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
        let holes: Vec<DVec2> = sk
            .entities
            .iter()
            .flat_map(|e| e.entity.evaluate_holes())
            .map(|h| h.center_xy)
            .collect();
        world.sketches.p44_m4.grid_holes_before_move = holes;
    }

    world.sketches.p44_m4.primitives_sketch_id = Some(sketch_id);
    world.sketches.p44_m4.active_entity_id = Some(entity_id);
    world.sketches.p44_m4.authored_kinds.push(primitive);
    world.install_project(project);
    Ok(())
}

fn when_author_sketch_primitive(
    world: &mut BddWorld,
    primitive: SketchPrimitiveKind,
) -> Result<(), StepError> {
    author_single_primitive(world, primitive)
}

fn then_sketch_evaluates_regions_and_holes(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_regions = args.usize("regions")?;
    let expected_holes = args.usize("holes")?;
    let _primitive = args.param::<SketchPrimitiveKind>("primitive")?;
    let sketch_id = world
        .sketches
        .p44_m4
        .primitives_sketch_id
        .clone()
        .ok_or_else(|| StepError::MissingState("primitives_sketch_id".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    let actual_regions = rep.closed_region_count;
    let actual_holes: usize = rep.entities.iter().map(|e| e.hole_centers_xy.len()).sum();
    world.record_observation("sketch_regions", actual_regions.to_string());
    world.record_observation("sketch_holes", actual_holes.to_string());
    if actual_regions != expected_regions || actual_holes != expected_holes {
        return Err(StepError::Assertion(format!(
            "sketch '{sketch_id}' evaluated {actual_regions} closed region(s) and {actual_holes} hole(s), expected {expected_regions} and {expected_holes}"
        )));
    }
    Ok(())
}

fn given_authored_all_four_sketch_primitives(world: &mut BddWorld) -> Result<(), StepError> {
    for kind in [
        SketchPrimitiveKind::Slot,
        SketchPrimitiveKind::RegularPolygon,
        SketchPrimitiveKind::ArcPolyline,
        SketchPrimitiveKind::LinearHoleGrid,
    ] {
        author_single_primitive(world, kind)?;
    }
    Ok(())
}

fn given_authored_closed_primitives_with_contour_op(world: &mut BddWorld) -> Result<(), StepError> {
    for kind in [
        SketchPrimitiveKind::Slot,
        SketchPrimitiveKind::RegularPolygon,
        SketchPrimitiveKind::ArcPolyline,
    ] {
        author_single_primitive(world, kind)?;
    }
    let sketch_id = world
        .sketches
        .p44_m4
        .primitives_sketch_id
        .clone()
        .ok_or_else(|| StepError::MissingState("primitives_sketch_id".to_string()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool = flat_endmill("p44_sk_flat_3", 1, 3.0)
        .flute_length(12.0)
        .stickout(20.0)
        .build();
    let tool_id = tool.id.clone();
    project.ensure_tool_embedded(&tool);

    let region_ids: Vec<String> = project
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .map(|sk| sk.regions.iter().map(|r| r.id.clone()).collect())
        .unwrap_or_default();

    let mut op = Operation::new(
        "op_p44_sketch_contour",
        "Primitives 2D Contour",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool_id);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op.passes.multiple_depths = false;
    op.linking.lead_in.enabled = false;
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::CenterOff;
    }
    for rid in region_ids {
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: sketch_id.clone(),
            region_id: rid,
        });
    }
    if let Some(setup) = project.setups.get_mut(world.active_setup_idx) {
        setup.operations.push(op);
    }
    Ok(())
}

fn when_move_active_sketch_entity(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let dx = args.var_num("dx")?;
    let dy = args.var_num("dy")?;
    let sketch_id = world
        .sketches
        .p44_m4
        .primitives_sketch_id
        .clone()
        .ok_or_else(|| StepError::MissingState("primitives_sketch_id".to_string()))?;
    let entity_id = world
        .sketches
        .p44_m4
        .active_entity_id
        .clone()
        .ok_or_else(|| StepError::MissingState("active_entity_id".to_string()))?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    world
        .driver
        .move_sketch_entity(&mut project, &sketch_id, &entity_id, dx, dy)?;
    world.mark_driver_exercised();

    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
    let after: Vec<DVec2> = sk
        .entities
        .iter()
        .flat_map(|e| e.entity.evaluate_holes())
        .map(|h| h.center_xy)
        .collect();
    world.record_observation("moved_hole_count", after.len().to_string());
    world.sketches.p44_m4.grid_holes_after_move = after;
    world.sketches.p44_m4.move_delta_mm = Some((dx, dy));
    world.install_project(project);
    Ok(())
}

/// Verifies every evaluated hole center shifted by `(dx, dy)` within tolerance.
pub fn verify_linear_hole_grid_shifted(
    before: &[DVec2],
    after: &[DVec2],
    dx: f64,
    dy: f64,
) -> Result<(), StepError> {
    if before.len() != 4 || after.len() != 4 {
        return Err(StepError::Assertion(format!(
            "expected 4 grid holes before/after move, got {}/{}",
            before.len(),
            after.len()
        )));
    }
    for (b, a) in before.iter().zip(after.iter()) {
        let exp = *b + DVec2::new(dx, dy);
        let err = (*a - exp).length();
        if err > 0.05 {
            return Err(StepError::Assertion(format!(
                "moved linear grid hole {a:?} differs from expected {exp:?} (err {err:.4} mm)"
            )));
        }
    }
    Ok(())
}

fn then_linear_hole_grid_shifted_by_delta(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dx = args.var_num("dx")?;
    let dy = args.var_num("dy")?;
    let sketch_id = world
        .sketches
        .p44_m4
        .primitives_sketch_id
        .clone()
        .ok_or_else(|| StepError::MissingState("primitives_sketch_id".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    let after: Vec<DVec2> = rep
        .entities
        .iter()
        .flat_map(|e| e.hole_centers_xy.iter().map(|&p| DVec2::from_array(p)))
        .collect();
    world.record_observation("sketch.shifted_hole_count", after.len().to_string());
    verify_linear_hole_grid_shifted(
        &world.sketches.p44_m4.grid_holes_before_move,
        &after,
        dx,
        dy,
    )
}

fn when_remove_active_sketch_entity(world: &mut BddWorld) -> Result<(), StepError> {
    let sketch_id = world
        .sketches
        .p44_m4
        .primitives_sketch_id
        .clone()
        .ok_or_else(|| StepError::MissingState("primitives_sketch_id".to_string()))?;
    let entity_id = world
        .sketches
        .p44_m4
        .active_entity_id
        .clone()
        .ok_or_else(|| StepError::MissingState("active_entity_id".to_string()))?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    world
        .driver
        .remove_sketch_entity(&mut project, &sketch_id, &entity_id)?;
    world.mark_driver_exercised();
    world.sketches.p44_m4.removed_entity_id = Some(entity_id);
    world.install_project(project);
    Ok(())
}

fn then_removed_entity_absent_and_regions_remain(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_regions = args.usize("regions")?;
    let (sketch_id, removed_id) = {
        let st = &world.sketches.p44_m4;
        (
            st.primitives_sketch_id
                .clone()
                .ok_or_else(|| StepError::MissingState("primitives_sketch_id".to_string()))?,
            st.removed_entity_id
                .clone()
                .ok_or_else(|| StepError::MissingState("removed_entity_id".to_string()))?,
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
        "sketch.remaining_regions",
        rep.closed_region_count.to_string(),
    );
    if rep.entities.iter().any(|e| e.id == removed_id) {
        return Err(StepError::Assertion(format!(
            "removed entity '{removed_id}' still present in sketch '{sketch_id}'"
        )));
    }
    if rep.closed_region_count != expected_regions {
        return Err(StepError::Assertion(format!(
            "expected {expected_regions} remaining closed regions after removal, got {}",
            rep.closed_region_count
        )));
    }
    Ok(())
}

fn then_authored_primitives_contour_toolpath_non_empty(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let summary = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, setup_idx, Some(0)))?
        .map_err(|e| StepError::Assertion(format!("2D contour toolpath summary failed: {e}")))?;
    let op_sum = summary.operations.first().ok_or_else(|| {
        StepError::Assertion("2D contour toolpath summary returned 0 operations".to_string())
    })?;
    let total_len = op_sum.cutting_distance_mm + op_sum.rapid_distance_mm;
    if op_sum.segment_count == 0 || total_len <= 10.0 {
        return Err(StepError::Assertion(format!(
            "expected non-trivial 2D contour cutting toolpath, got {} segments ({total_len:.2} mm)",
            op_sum.segment_count,
        )));
    }
    world.record_observation("contour_cut_len_mm", format!("{total_len:.2}"));
    Ok(())
}

// ── Custom .ttf outline typography & corrupt font rejection ──────────────────────────────────────

pub(crate) fn given_corrupt_font_file_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let corrupt_bytes = b"CORRUPT_NOT_A_VALID_SFNT_OR_TTF_FONT_FILE_1234567890";
    let tmp = TempDiskFile::create("corrupt_font", "ttf", corrupt_bytes)?;
    world.sketches.p44_m4.corrupt_font_file = Some(tmp);
    world.sketches.p44_m4.corrupt_font_error = None;
    Ok(())
}

fn ensure_lettering_project(world: &mut BddWorld) -> ProjectDocument {
    world.project.take().unwrap_or_else(|| {
        let mut p = ProjectDocument::new("Custom Font Typography");
        let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = fixed_box_stock(80.0, 60.0, 10.0, 0.0);
        p.setups.push(setup);
        let sk = world
            .sketches
            .typography
            .as_ref()
            .map(|t| t.sketch.clone())
            .unwrap_or_else(|| SketchLayer::new("sk_text_1", "Lettering Sketch", "setup_1"));
        p.sketches.push(sk);
        p
    })
}

fn when_place_custom_font_outline_typography(world: &mut BddWorld) -> Result<(), StepError> {
    let font_file = TempDiskFile::create("custom_font", "ttf", BUILTIN_DEJAVU_SANS_BOLD_TTF)?;
    let font_path = font_file.path.display().to_string();
    let sha256 = compute_sha256_hex(BUILTIN_DEJAVU_SANS_BOLD_TTF);
    let cap_h = world.rng.f64_step("custom_font_cap_h_mm", 10.0, 14.0, 1.0);
    let rot_deg = world.rng.f64_step("custom_font_rot_deg", 20.0, 35.0, 5.0);
    let letter_spacing = world.rng.f64_step("custom_font_spacing_mm", 1.2, 2.4, 0.4);

    let baseline_spec = SketchTextSpec {
        content: "CAM".to_string(),
        font: SketchFontSource::CustomFile {
            path: font_path.clone(),
            sha256: sha256.clone(),
            face_index: 0,
        },
        cap_height: ParamLength::from_mm(cap_h),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        h_align: TextHAlign::Left,
        v_align: TextVAlign::Baseline,
        letter_spacing: ParamLength::from_mm(0.0),
        line_spacing_factor: 1.35,
        rotation_deg: 0.0,
        mirror_x: false,
        ..SketchTextSpec::default()
    };

    let spec = SketchTextSpec {
        content: "CAM".to_string(),
        font: SketchFontSource::CustomFile {
            path: font_path,
            sha256,
            face_index: 0,
        },
        cap_height: ParamLength::from_mm(cap_h),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        h_align: TextHAlign::Center,
        v_align: TextVAlign::Middle,
        letter_spacing: ParamLength::from_mm(letter_spacing),
        line_spacing_factor: 1.35,
        rotation_deg: rot_deg,
        mirror_x: false,
        ..SketchTextSpec::default()
    };

    let mut project = ensure_lettering_project(world);
    let sketch_id = project
        .sketches
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("typography sketch".to_string()))?;

    let strokes = world
        .driver
        .attempt_add_typography_sketch(&mut project, &sketch_id, &spec)?
        .map_err(|e| StepError::Execution(format!("valid custom font typography rejected: {e}")))?;
    world.mark_driver_exercised();

    let custom_fonts = project.load_custom_fonts(None);
    let baseline_strokes = baseline_spec.evaluate_polylines(Some(&custom_fonts));
    let baseline_aabb = polylines_aabb(&baseline_strokes);
    let custom_aabb = polylines_aabb(&strokes);
    let region_count = project
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .map_or(0, |s| s.regions.len());

    world.install_project(project);
    let st = &mut world.sketches.p44_m4;
    st.custom_font_file = Some(font_file);
    st.custom_font_strokes = strokes;
    st.baseline_unrotated_aabb = Some(baseline_aabb);
    st.custom_font_aabb = Some(custom_aabb);
    st.custom_font_region_count = region_count;
    Ok(())
}

fn when_attempt_place_corrupt_font_typography(world: &mut BddWorld) -> Result<(), StepError> {
    let corrupt_path = world
        .sketches
        .p44_m4
        .corrupt_font_file
        .as_ref()
        .ok_or_else(|| StepError::MissingState("corrupt_font_file".to_string()))?
        .path
        .display()
        .to_string();
    let mut project = ensure_lettering_project(world);
    let sketch_id = project
        .sketches
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("typography sketch".to_string()))?;
    let bad_spec = SketchTextSpec {
        content: "BAD".to_string(),
        font: SketchFontSource::CustomFile {
            path: corrupt_path,
            sha256: String::new(),
            face_index: 0,
        },
        cap_height: ParamLength::from_mm(10.0),
        ..SketchTextSpec::default()
    };
    let outcome =
        world
            .driver
            .attempt_add_typography_sketch(&mut project, &sketch_id, &bad_spec)?;
    world.mark_driver_exercised();
    world.install_project(project);
    match outcome {
        Ok(_) => {
            world.sketches.p44_m4.corrupt_font_error = None;
        }
        Err(err) => {
            world.sketches.p44_m4.corrupt_font_error = Some(err);
        }
    }
    Ok(())
}

/// Verifies `err` is `Some(non_empty_msg)` rejecting a corrupt `.ttf` font file.
pub fn verify_corrupt_font_rejection(err: Option<&str>) -> Result<(), StepError> {
    let msg = err.ok_or_else(|| {
        StepError::Assertion(
            "expected corrupt .ttf font file to be rejected, but it succeeded".to_string(),
        )
    })?;
    if msg.trim().is_empty() {
        return Err(StepError::Assertion(
            "corrupt font rejection error returned an empty message".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn then_rejects_corrupt_font_file(world: &mut BddWorld) -> Result<(), StepError> {
    verify_corrupt_font_rejection(world.sketches.p44_m4.corrupt_font_error.as_deref())
}

fn polylines_aabb(polys: &[ArcPolyline2D]) -> Aabb2 {
    let mut tmp = SketchLayer::new("tmp_bounds", "Bounds", "setup_1");
    for (idx, poly) in polys.iter().enumerate() {
        tmp.entities.push(chip_sketch::SketchEntityEntry {
            id: format!("e_{idx}"),
            name: format!("e_{idx}"),
            sub_layer: None,
            is_construction: false,
            entity: chip_sketch::SketchEntity::new_polyline(poly.clone()),
        });
    }
    match chip_sketch::inspect_sketch_layer(&tmp, None, None, None) {
        Ok(rep) if rep.has_geometry => Aabb2 {
            min: DVec2::new(rep.aabb_min_xy[0], rep.aabb_min_xy[1]),
            max: DVec2::new(rep.aabb_max_xy[0], rep.aabb_max_xy[1]),
        },
        _ => Aabb2::EMPTY,
    }
}

fn then_custom_font_typography_aligned_rotated_spaced(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (sketch_id, base) = {
        let proj = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let sid = proj
            .sketches
            .first()
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("typography sketch".to_string()))?;
        let base = world
            .sketches
            .p44_m4
            .baseline_unrotated_aabb
            .ok_or_else(|| StepError::MissingState("baseline_unrotated_aabb".to_string()))?;
        (sid, base)
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    world.record_observation("custom_font.regions", rep.closed_region_count.to_string());
    world.record_observation("custom_font.y_span_mm", format!("{:.3}", rep.size_xy[1]));
    if !rep.has_geometry {
        return Err(StepError::Assertion(
            "custom font outline typography produced zero geometry".to_string(),
        ));
    }
    if rep.open_chain_count != 0 {
        return Err(StepError::Assertion(format!(
            "custom font outline typography produced {} non-closed open chain(s)",
            rep.open_chain_count
        )));
    }
    if rep.closed_region_count < 3 {
        return Err(StepError::Assertion(format!(
            "expected >= 3 closed regions for 'CAM' custom font glyphs, got {}",
            rep.closed_region_count
        )));
    }
    if !base.is_valid() {
        return Err(StepError::Assertion(
            "invalid baseline bounding box on custom font typography".to_string(),
        ));
    }
    let custom_center = DVec2::new(
        0.5 * (rep.aabb_min_xy[0] + rep.aabb_max_xy[0]),
        0.5 * (rep.aabb_min_xy[1] + rep.aabb_max_xy[1]),
    );
    if custom_center.length() > 3.5 {
        return Err(StepError::Assertion(format!(
            "Center/Middle aligned custom font centroid {custom_center:?} is not centered near (0, 0)"
        )));
    }
    let base_sz = base.size();
    if rep.size_xy[1] <= base_sz.y + 1.0 {
        return Err(StepError::Assertion(format!(
            "rotated custom font Y span ({:.2} mm) did not expand over unrotated baseline ({:.2} mm)",
            rep.size_xy[1], base_sz.y
        )));
    }
    Ok(())
}

// ── Complex DXF (bulge arcs, splines, ellipses, blocks/inserts) & nested SVG ─────────────────────

fn build_complex_dxf_bytes() -> Vec<u8> {
    let mut dxf = String::new();
    dxf.push_str("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    dxf.push_str(
        "0\nSECTION\n2\nBLOCKS\n\
         0\nBLOCK\n8\n0\n2\nLUG_BLK\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
         0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n\
         10\n0.0\n20\n0.0\n\
         10\n10.0\n20\n0.0\n\
         10\n10.0\n20\n8.0\n\
         10\n0.0\n20\n8.0\n\
         0\nENDBLK\n\
         0\nENDSEC\n",
    );
    dxf.push_str("0\nSECTION\n2\nENTITIES\n");
    dxf.push_str(
        "0\nLWPOLYLINE\n8\nOUTLINE\n90\n4\n70\n1\n\
         10\n14.0\n20\n10.0\n42\n0.0\n\
         10\n26.0\n20\n10.0\n42\n1.0\n\
         10\n26.0\n20\n18.0\n42\n0.0\n\
         10\n14.0\n20\n18.0\n42\n1.0\n",
    );
    let tau = 2.0 * PI;
    dxf.push_str(&format!(
        "0\nELLIPSE\n8\nOUTLINE\n\
         10\n48.0\n20\n16.0\n30\n0.0\n\
         11\n8.0\n21\n0.0\n31\n0.0\n\
         40\n0.625\n41\n0.0\n42\n{tau:.8}\n"
    ));
    dxf.push_str(
        "0\nSPLINE\n8\nOUTLINE\n70\n1\n71\n2\n72\n8\n73\n5\n74\n0\n\
         40\n0.0\n40\n0.0\n40\n0.0\n40\n0.333333\n40\n0.666667\n40\n1.0\n40\n1.0\n40\n1.0\n\
         10\n12.0\n20\n34.0\n30\n0.0\n\
         10\n22.0\n20\n30.0\n30\n0.0\n\
         10\n26.0\n20\n42.0\n30\n0.0\n\
         10\n16.0\n20\n46.0\n30\n0.0\n\
         10\n12.0\n20\n34.0\n30\n0.0\n",
    );
    dxf.push_str(
        "0\nINSERT\n8\nOUTLINE\n2\nLUG_BLK\n10\n42.0\n20\n34.0\n30\n0.0\n41\n1.0\n42\n1.0\n50\n0.0\n",
    );
    dxf.push_str("0\nENDSEC\n0\nEOF\n");
    dxf.into_bytes()
}

fn build_complex_svg_bytes() -> Vec<u8> {
    let svg = r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="60mm" viewBox="0 0 80 60">
  <defs>
    <rect id="pad_tpl" x="0" y="0" width="12" height="10" rx="2" ry="2"/>
  </defs>
  <g transform="translate(8, 8)">
    <g transform="scale(1.25)">
      <path d="M 4 4 L 22 4 C 26 4 26 16 22 16 L 4 16 C 0 16 0 4 4 4 Z" fill="none" stroke="black"/>
      <use href="#pad_tpl" x="30" y="4"/>
    </g>
  </g>
</svg>
"##;
    svg.as_bytes().to_vec()
}

fn ensure_complex_vector_project_setup(world: &mut BddWorld) {
    if world.project.is_none() {
        let mut proj = ProjectDocument::new("Complex Vector Import Job");
        let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = fixed_box_stock(100.0, 80.0, 12.0, 0.0);
        proj.setups.push(setup);
        proj.display_units = DisplayUnit::Millimeter;
        world.install_project(proj);
        world.cad_doc = Some(chip_cad::CadDocument::empty());
        world.set_active_setup(0);
    }
}

fn given_complex_dxf_drawing(world: &mut BddWorld) -> Result<(), StepError> {
    world.sketches.p44_m4.complex_dxf_bytes = build_complex_dxf_bytes();
    world.sketches.p44_m4.complex_dxf_report = None;
    ensure_complex_vector_project_setup(world);
    Ok(())
}

fn given_complex_svg_artwork(world: &mut BddWorld) -> Result<(), StepError> {
    world.sketches.p44_m4.complex_svg_bytes = build_complex_svg_bytes();
    world.sketches.p44_m4.complex_svg_report = None;
    ensure_complex_vector_project_setup(world);
    Ok(())
}

pub(crate) fn when_import_dxf_arcs_splines_blocks(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_complex_vector_project_setup(world);
    let bytes = world.sketches.p44_m4.complex_dxf_bytes.clone();
    if bytes.is_empty() {
        return Err(StepError::MissingState("complex_dxf_bytes".to_string()));
    }
    let report = world
        .driver
        .import_dxf(&bytes, VectorImportUnits::Millimeters, 0.05)?
        .map_err(|e| StepError::Execution(format!("complex DXF import failed: {e}")))?;
    world.mark_driver_exercised();

    let mut sk = report.sketch.clone();
    sk.id = "sk_complex_dxf".to_string();
    sk.name = "Complex DXF".to_string();
    sk.anchor = chip_sketch::SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: chip_sketch::SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.rebuild_regions(None);
    world.record_observation("dxf_closed_regions", sk.regions.len().to_string());
    if let Some(project) = world.project.as_mut() {
        project.sketches.push(sk);
    }
    world.sketches.p44_m4.complex_dxf_report = Some(report);
    Ok(())
}

pub(crate) fn when_import_svg_nested_transforms(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_complex_vector_project_setup(world);
    let bytes = world.sketches.p44_m4.complex_svg_bytes.clone();
    if bytes.is_empty() {
        return Err(StepError::MissingState("complex_svg_bytes".to_string()));
    }
    let report = world
        .driver
        .import_svg(&bytes, 96.0)?
        .map_err(|e| StepError::Execution(format!("complex SVG import failed: {e}")))?;
    world.mark_driver_exercised();

    let mut sk = report.sketch.clone();
    sk.id = "sk_complex_svg".to_string();
    sk.name = "Complex SVG".to_string();
    sk.anchor = chip_sketch::SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: chip_sketch::SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.rebuild_regions(None);
    world.record_observation("svg_closed_regions", sk.regions.len().to_string());
    if let Some(project) = world.project.as_mut() {
        project.sketches.push(sk);
    }
    world.sketches.p44_m4.complex_svg_report = Some(report);
    Ok(())
}

/// Verifies an imported vector sketch resolved at least `min_regions` closed machinable regions.
pub fn verify_imported_vector_min_regions(
    label: &str,
    actual_regions: usize,
    min_regions: usize,
) -> Result<(), StepError> {
    if actual_regions < min_regions {
        return Err(StepError::Assertion(format!(
            "{label} expected at least {min_regions} closed machinable profiles, got {actual_regions}"
        )));
    }
    Ok(())
}

fn then_complex_dxf_resolves_closed_profiles(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min_regions = args.usize("min_regions")?;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.query_sketch_inspection(env, "sk_complex_dxf", None, None)
        })?
        .map_err(|e| StepError::Assertion(format!("complex DXF sketch inspection failed: {e}")))?;
    world.record_observation("complex_dxf.regions", rep.closed_region_count.to_string());
    verify_imported_vector_min_regions("complex DXF", rep.closed_region_count, min_regions)
}

fn then_complex_svg_resolves_closed_profiles(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min_regions = args.usize("min_regions")?;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.query_sketch_inspection(env, "sk_complex_svg", None, None)
        })?
        .map_err(|e| StepError::Assertion(format!("complex SVG sketch inspection failed: {e}")))?;
    world.record_observation("complex_svg.regions", rep.closed_region_count.to_string());
    verify_imported_vector_min_regions("complex SVG", rep.closed_region_count, min_regions)
}

#[cfg(test)]
pub use tests::{verify_removed_entity_and_remaining_regions, verify_sketch_regions_and_holes};

#[cfg(test)]
mod tests {
    use super::*;

    pub fn verify_sketch_regions_and_holes(
        sk: &SketchLayer,
        expected_regions: usize,
        expected_holes: usize,
    ) -> Result<(), StepError> {
        let actual_regions = sk.regions.len();
        let actual_holes: usize = sk
            .entities
            .iter()
            .map(|e| e.entity.evaluate_holes().len())
            .sum();
        if actual_regions != expected_regions || actual_holes != expected_holes {
            return Err(StepError::Assertion(format!(
                "sketch '{}' evaluated {actual_regions} closed region(s) and {actual_holes} hole(s), expected {expected_regions} and {expected_holes}",
                sk.id
            )));
        }
        Ok(())
    }

    pub fn verify_removed_entity_and_remaining_regions(
        sk: &SketchLayer,
        removed_id: &str,
        expected_regions: usize,
    ) -> Result<(), StepError> {
        if sk.entities.iter().any(|e| e.id == removed_id) {
            return Err(StepError::Assertion(format!(
                "removed entity '{removed_id}' still present in sketch '{}'",
                sk.id
            )));
        }
        if sk.regions.len() != expected_regions {
            return Err(StepError::Assertion(format!(
                "expected {expected_regions} remaining closed regions after removal, got {}",
                sk.regions.len()
            )));
        }
        Ok(())
    }
}
