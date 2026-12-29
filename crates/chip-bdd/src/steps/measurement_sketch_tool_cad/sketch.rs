//! Tool B4 — 2D Sketch Dimension, Entity, and Topology Inspector BDD steps.

use chip_cad::SurfaceKind;
use chip_cam::{Setup, WorkOffsetSlot, cad_binding_to_sketch_face};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_sketch::{
    DxfImportOptions, FaceSketchOriginMode, HersheyFontKind, PointPatternSpec, SketchAnchor,
    SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchTextSpec, TextHAlign,
    TextVAlign, VectorImportUnits, import_dxf_bytes,
};

use crate::{
    builders::{geometry::build_synthetic_dxf_bytes, project::fixed_box_stock},
    registry::{StepError, StepRegistry},
    steps::measurement_quant_stats::{QuantCmp, assert_quant_between, assert_quant_metric},
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "a pure-2D project with a parametric sketch containing a {hole_count:VarInt}-hole bolt circle of diameter {bcd:VarNum} mm and hole diameter {hole_dia:VarNum} mm",
        given_pure_2d_bolt_circle_sketch,
    );
    reg.given_template(
        "a pure-2D project with a sketch containing mirrored single-line engraving text of cap height {cap_height:VarNum} mm",
        given_pure_2d_mirrored_single_line_text_sketch,
    );
    reg.given(
        "a pure-2D project with an imported DXF vector drawing containing a gap-healed outer boundary and inner island",
        given_pure_2d_gap_healed_dxf_sketch,
    );
    reg.given(
        "a 2D sketch anchored to the top planar face of the part",
        given_2d_sketch_anchored_to_top_part_face,
    );
    reg.given_template(
        "a pure-2D project with a sketch containing two circles spaced {spacing:VarNum} mm apart scaled uniformly by {scale_factor:VarNum}",
        given_pure_2d_two_scaled_circles_sketch,
    );
    reg.given(
        "a pure-2D project with an empty sketch layer",
        given_pure_2d_empty_sketch_layer,
    );

    reg.when(
        "I inspect the active 2D sketch",
        when_inspect_active_2d_sketch,
    );
    reg.when(
        "I measure the distance between the two circles in the active 2D sketch",
        when_measure_distance_between_two_sketch_circles,
    );
    reg.when(
        "I submit a sketch inspection query for a non-existent sketch",
        when_submit_sketch_inspect_non_existent,
    );

    reg.then_template(
        "I expect that inspected sketch bolt-circle hole count is {expected:VarInt}",
        then_inspected_sketch_bolt_circle_hole_count_is,
    );
    reg.then_template(
        "I expect that inspected sketch bolt-circle radius is between {low:VarNum} and {high:VarNum} mm",
        then_inspected_sketch_bolt_circle_radius_between,
    );
    reg.then_template(
        "I expect that inspected sketch hole diameter is between {low:VarNum} and {high:VarNum} mm",
        then_inspected_sketch_hole_diameter_between,
    );
    reg.then_template(
        "I expect that inspected sketch text cap height is between {low:VarNum} and {high:VarNum} mm",
        then_inspected_sketch_text_cap_height_between,
    );
    reg.then(
        "the inspected sketch reports open single-stroke typography",
        then_inspected_sketch_reports_open_single_stroke_typography,
    );
    reg.then(
        "the inspected sketch reports mirrored text orientation",
        then_inspected_sketch_reports_mirrored_text_orientation,
    );
    reg.then_template(
        "I expect that inspected sketch closed region count is >= {min:usize}",
        then_inspected_sketch_closed_region_count_ge,
    );
    reg.then_template(
        "I expect that inspected sketch inner island count is >= {min:usize}",
        then_inspected_sketch_inner_island_count_ge,
    );
    reg.then_template(
        "I expect that inspected sketch open chain count is {expected:usize}",
        then_inspected_sketch_open_chain_count_is,
    );
    reg.then(
        "the inspected sketch reports a resolved 3D plane anchored to the selected part face",
        then_inspected_sketch_reports_face_anchored_3d_plane,
    );
    reg.then_template(
        "I expect that inspected sketch plane Z height matches the top part face Z within {tol:VarNum} mm",
        then_inspected_sketch_plane_z_matches_top_face,
    );
    reg.then_template(
        "I expect that measured sketch entity distance is between {low:VarNum} and {high:VarNum} mm",
        then_measured_sketch_entity_distance_between,
    );
    reg.then(
        "the sketch inspection query is rejected with a sketch-not-found error",
        then_sketch_inspection_rejected_not_found,
    );
}

fn init_pure_2d_sketch_project(
    world: &mut BddWorld,
    name: &str,
    sketch: SketchLayer,
) -> Result<(), StepError> {
    world.reset_contextual_project();
    let mut project = ProjectDocument::new(name);
    let mut setup = Setup::new("setup_1", "2D Sheet Setup", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(160.0, 120.0, 12.0, 0.0);
    project.setups = vec![setup];
    project.display_units = DisplayUnit::Millimeter;
    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.set_active_setup(0);
    world.execute_project_command_with_context(chip_project::ProjectCommand::AddSketch {
        sketch: Box::new(sketch),
        initial_transform: None,
        undo_label: None,
    })?;
    Ok(())
}

fn given_pure_2d_bolt_circle_sketch(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let hole_count = args.var_int("hole_count")?.max(2) as u32;
    let bcd = args.var_num("bcd")?;
    let hole_dia = args.var_num("hole_dia")?;

    let mut sk = SketchLayer::new("sk_p54_bc", "Bolt Circle Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_bc".to_string(),
        name: "Bolt Circle".to_string(),
        sub_layer: Some("HOLES".to_string()),
        is_construction: false,
        entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
            center_x: ParamLength::from_mm(50.0),
            center_y: ParamLength::from_mm(40.0),
            bolt_circle_diameter: ParamLength::from_mm(bcd),
            hole_diameter: ParamLength::from_mm(hole_dia),
            count: hole_count,
            start_angle_deg: 0.0,
        }),
    });
    sk.rebuild_regions(None);
    init_pure_2d_sketch_project(world, "P54 Bolt Circle Project", sk)?;
    Ok(())
}

fn given_pure_2d_mirrored_single_line_text_sketch(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let cap_height = args.var_num("cap_height")?;
    let mut sk = SketchLayer::new("sk_p54_text", "Mirrored Engraving Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_text".to_string(),
        name: "Mirrored Label".to_string(),
        sub_layer: Some("ENGRAVE".to_string()),
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CNC-54".to_string(),
            font: SketchFontSource::Hershey {
                font: HersheyFontKind::SimplexSans,
            },
            cap_height: ParamLength::from_mm(cap_height),
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Baseline,
            mirror_x: true,
            ..SketchTextSpec::default()
        }),
    });
    sk.rebuild_regions(None);
    init_pure_2d_sketch_project(world, "P54 Mirrored Text Project", sk)?;
    Ok(())
}

fn given_pure_2d_gap_healed_dxf_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let dxf_bytes = build_synthetic_dxf_bytes(3.0, 2.0, 0.8, 0.6, 0.001);
    let rep = import_dxf_bytes(
        &dxf_bytes,
        &DxfImportOptions {
            units: VectorImportUnits::Inches,
            join_tolerance_mm: 0.1,
            ..DxfImportOptions::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("build gap-healed DXF sketch: {e}")))?;
    let mut sk = rep.sketch;
    sk.id = "sk_p54_dxf".to_string();
    sk.name = "Gap-Healed DXF".to_string();
    init_pure_2d_sketch_project(world, "P54 DXF Gap-Heal Project", sk)?;
    Ok(())
}

fn given_2d_sketch_anchored_to_top_part_face(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let top_face = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.99))
        .max_by(|a, b| a.aabb_mm.max.z.total_cmp(&b.aabb_mm.max.z))
        .ok_or_else(|| StepError::Execution("missing top planar face on 3D part".to_string()))?;
    let cad_bind = doc
        .bind_face(top_face.id)
        .ok_or_else(|| StepError::Execution("bind top planar face".to_string()))?;
    let face_binding = cad_binding_to_sketch_face(&cad_bind);

    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup_id = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?
        .id
        .clone();

    let mut sk = SketchLayer::new("sk_p54_face_top", "Top Face Sketch", &setup_id);
    sk.anchor = SketchAnchor::PlanarFace {
        setup_id,
        face_binding,
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_face_circle".to_string(),
        name: "Face Reference Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(10.0),
        },
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);
    Ok(())
}

fn given_pure_2d_two_scaled_circles_sketch(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let spacing = args.var_num("spacing")?;
    let scale_factor = args.var_num("scale_factor")?;
    let mut sk = SketchLayer::new("sk_p54_circles", "Scaled Two Circles", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_c1".to_string(),
        name: "Circle 1".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(10.0),
            center_y: ParamLength::from_mm(20.0),
            center_xy: None,
            diameter: ParamLength::from_mm(6.0),
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_c2".to_string(),
        name: "Circle 2".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(10.0 + spacing),
            center_y: ParamLength::from_mm(20.0),
            center_xy: None,
            diameter: ParamLength::from_mm(6.0),
        },
    });
    sk.transform_entities(
        &chip_sketch::SketchTransform2D::uniform_scale(scale_factor),
        None,
    )
    .map_err(|e| StepError::Execution(format!("scale sketch circles: {e}")))?;
    sk.rebuild_regions(None);
    init_pure_2d_sketch_project(world, "P54 Scaled Circles Project", sk)?;
    Ok(())
}

fn given_pure_2d_empty_sketch_layer(world: &mut BddWorld) -> Result<(), StepError> {
    let sk = SketchLayer::new("sk_p54_empty", "Empty Sketch", "setup_1");
    init_pure_2d_sketch_project(world, "P54 Empty Sketch Project", sk)?;
    Ok(())
}

fn active_sketch_id(world: &BddWorld) -> Result<String, StepError> {
    world
        .project_doc()
        .and_then(|p| p.sketches.last())
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active sketch".to_string()))
}

fn when_inspect_active_2d_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let sketch_id = active_sketch_id(world)?;
    let setup_idx = world
        .project_doc()
        .and_then(|p| (!p.setups.is_empty()).then_some(world.active_setup_idx));
    let outcome = world.query_with_driver(|drv, env| {
        drv.query_sketch_inspection(env, &sketch_id, None, setup_idx)
    })?;
    match outcome {
        Ok(rep) => {
            world.record_observation("sketch.inspect_id", &rep.sketch_id);
            world.record_observation(
                "sketch.closed_region_count",
                rep.closed_region_count.to_string(),
            );
            world.measurement_queries.last_sketch_inspection = Some(rep);
            world.measurement_queries.last_query_error = None;
            Ok(())
        }
        Err(qerr) => Err(StepError::Assertion(format!(
            "inspect active 2D sketch '{sketch_id}' failed [{}]: {qerr}",
            qerr.error_code()
        ))),
    }
}

fn when_measure_distance_between_two_sketch_circles(world: &mut BddWorld) -> Result<(), StepError> {
    let sketch_id = active_sketch_id(world)?;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.query_sketch_inspection(env, &sketch_id, Some((0, 1)), None)
        })?
        .map_err(|e| {
            StepError::Assertion(format!(
                "measure pair (0, 1) on sketch '{sketch_id}' failed: {e}"
            ))
        })?;
    if let Some(pair) = &rep.pair_distance {
        world.record_observation(
            "sketch.pair_center_distance_mm",
            format!("{:.4}", pair.center_distance_mm),
        );
    }
    world.measurement_queries.last_sketch_inspection = Some(rep);
    Ok(())
}

fn when_submit_sketch_inspect_non_existent(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world.query_with_driver(|drv, env| {
        drv.query_sketch_inspection(env, "sk_non_existent_p54_id", None, None)
    })?;
    match outcome {
        Ok(rep) => {
            world.measurement_queries.last_sketch_inspection = Some(rep);
            world.measurement_queries.last_query_error = None;
        }
        Err(qerr) => {
            world.record_observation("sketch.rejected_error_code", qerr.error_code());
            world.measurement_queries.last_query_error = Some(qerr);
        }
    }
    Ok(())
}

fn then_inspected_sketch_bolt_circle_hole_count_is(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.var_int("expected")? as usize;
    let count = {
        let rep = world
            .measurement_queries
            .last_sketch_inspection
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p54.last_sketch_inspection".to_string()))?;
        rep.entities
            .iter()
            .find(|e| e.bolt_circle_radius_mm.is_some())
            .map_or(0, |e| e.hole_centers_xy.len())
    };
    world.record_observation(
        "sketch.bolt_circle_hole_count",
        format!("{count} (expected {expected})"),
    );
    if count != expected {
        return Err(StepError::Assertion(format!(
            "inspected sketch bolt-circle hole count = {count}, expected {expected}"
        )));
    }
    Ok(())
}

fn then_inspected_sketch_bolt_circle_radius_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let radius = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .and_then(|r| r.entities.iter().find_map(|e| e.bolt_circle_radius_mm))
        .ok_or_else(|| {
            StepError::Assertion("inspected sketch missing bolt_circle_radius_mm".to_string())
        })?;
    assert_quant_between(
        world,
        "sketch.bolt_circle_radius_mm",
        radius,
        low,
        high,
        "mm",
    )
}

fn then_inspected_sketch_hole_diameter_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let dia = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .and_then(|r| {
            r.entities
                .iter()
                .find_map(|e| e.hole_diameters_mm.first().copied().or(e.diameter_mm))
        })
        .ok_or_else(|| {
            StepError::Assertion("inspected sketch missing hole diameter".to_string())
        })?;
    assert_quant_between(world, "sketch.hole_diameter_mm", dia, low, high, "mm")
}

fn then_inspected_sketch_text_cap_height_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let cap_h = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .and_then(|r| r.entities.iter().find_map(|e| e.text_cap_height_mm))
        .ok_or_else(|| {
            StepError::Assertion("inspected sketch missing text_cap_height_mm".to_string())
        })?;
    assert_quant_between(world, "sketch.text_cap_height_mm", cap_h, low, high, "mm")
}

fn then_inspected_sketch_reports_open_single_stroke_typography(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (closed_regions, open_chains, is_single_stroke) = {
        let rep = world
            .measurement_queries
            .last_sketch_inspection
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p54.last_sketch_inspection".to_string()))?;
        let has_single = rep
            .entities
            .iter()
            .any(|e| e.text_mode.as_deref() == Some("single_line_stroke") && !e.closed);
        (rep.closed_region_count, rep.open_chain_count, has_single)
    };
    world.record_observation(
        "sketch.single_stroke",
        format!("single_stroke={is_single_stroke}, open={open_chains}, closed={closed_regions}"),
    );
    if !is_single_stroke || closed_regions != 0 || open_chains == 0 {
        return Err(StepError::Assertion(format!(
            "expected open single-stroke typography (single_stroke={is_single_stroke}, open_chains={open_chains}, closed_regions={closed_regions})"
        )));
    }
    Ok(())
}

pub(super) fn then_inspected_sketch_reports_mirrored_text_orientation(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mirrored = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .is_some_and(|r| r.entities.iter().any(|e| e.text_mirror_x == Some(true)));
    world.record_observation("sketch.text_mirror_x", mirrored.to_string());
    if !mirrored {
        return Err(StepError::Assertion(
            "inspected sketch did not report mirrored text orientation (text_mirror_x=true)"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_inspected_sketch_closed_region_count_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let actual = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_sketch_inspection".to_string()))?
        .closed_region_count;
    assert_quant_metric(
        world,
        "sketch.closed_region_count",
        actual as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

fn then_inspected_sketch_inner_island_count_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let actual = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_sketch_inspection".to_string()))?
        .total_inner_island_count;
    assert_quant_metric(
        world,
        "sketch.inner_island_count",
        actual as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

fn then_inspected_sketch_open_chain_count_is(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.usize("expected")?;
    let actual = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_sketch_inspection".to_string()))?
        .open_chain_count;
    world.record_observation(
        "sketch.open_chain_count",
        format!("{actual} (expected {expected})"),
    );
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "inspected sketch open_chain_count = {actual}, expected {expected}"
        )));
    }
    Ok(())
}

fn then_inspected_sketch_reports_face_anchored_3d_plane(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let plane = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .and_then(|r| r.resolved_plane_wcs)
        .ok_or_else(|| {
            StepError::Assertion("inspected sketch missing resolved_plane_wcs".to_string())
        })?;
    world.record_observation(
        "sketch.resolved_plane_wcs",
        format!(
            "anchored={}, z={:.4}, n={:?}",
            plane.is_face_anchored, plane.z_wcs, plane.normal_wcs
        ),
    );
    if !plane.is_face_anchored || plane.normal_wcs[2] < 0.99 {
        return Err(StepError::Assertion(format!(
            "expected face-anchored +Z 3D sketch plane, got anchored={}, normal={:?}",
            plane.is_face_anchored, plane.normal_wcs
        )));
    }
    Ok(())
}

fn then_inspected_sketch_plane_z_matches_top_face(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tol = args.var_num("tol")?;
    let plane_z = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .and_then(|r| r.resolved_plane_wcs)
        .ok_or_else(|| {
            StepError::Assertion("inspected sketch missing resolved_plane_wcs".to_string())
        })?
        .z_wcs;
    let setup_idx = world.active_setup_idx;
    let setup_insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let top_z_wcs = setup_insp.model_aabb_max_wcs[2];
    assert_quant_between(
        world,
        "sketch.plane_z_wcs",
        plane_z,
        top_z_wcs - tol,
        top_z_wcs + tol,
        "mm",
    )
}

fn then_measured_sketch_entity_distance_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let dist = world
        .measurement_queries
        .last_sketch_inspection
        .as_ref()
        .and_then(|r| r.pair_distance.as_ref())
        .map(|p| p.center_distance_mm)
        .ok_or_else(|| {
            StepError::Assertion("inspected sketch missing pair_distance measurement".to_string())
        })?;
    assert_quant_between(world, "sketch.pair_distance_mm", dist, low, high, "mm")
}

pub(super) fn then_sketch_inspection_rejected_not_found(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (code, detail) = {
        let err = world
            .measurement_queries
            .last_query_error
            .as_ref()
            .ok_or_else(|| {
                StepError::Assertion(
                    "expected sketch-not-found rejection, but query succeeded".to_string(),
                )
            })?;
        (err.error_code(), err.to_string())
    };
    world.record_observation("sketch.error_code", code);
    if code != "sketch-not-found" {
        return Err(StepError::Assertion(format!(
            "expected sketch error code `sketch-not-found`, got `{code}` ({detail})"
        )));
    }
    Ok(())
}
