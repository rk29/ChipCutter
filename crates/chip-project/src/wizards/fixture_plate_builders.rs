//! Fixture-plate hardware, sketch, Setup 0 (vise prep), and Setup 2 (180° flip) builders
//! for the Milestone 108 Fixture-Plate Dowel Flip Wizard.

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, CamError, FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixtureZRef, GeometrySelectionItem, GridCoord, HeightReference, HeightSpec,
    MachiningBoundaryMode, Operation, OperationKind, ResolvedSetup, Setup, StrategyParams,
    ToolContainmentMode, ViseClampAxis, WcsOriginMode, grid_coord_to_xy_mm,
    resolve_sketch_world_frame_with_doc, validate_fixture_plate_slots,
};
use chip_geom2d::RegionSet2D;
use chip_math::{
    Aabb2, ArcPolyline2D, ArcSegment2D, DVec2, DVec3, DisplayUnit, ParamLength, RigidFrame3,
};
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};
use chip_tools::ToolId;

use super::{
    FlipAxis,
    fixture_plate::FixturePlateWorkflowConfig,
    fixture_plate_grid::{
        ClampDims, PlacedClampCandidate, PlateSpec, mirror_grid_coord, mirror_yaw_deg,
    },
    flip_jig::{configure_pin_drill_params, flip_wcs_orientation, mirror_stock_for_flip},
};

#[inline]
pub(super) fn clean_zero(v: f64) -> f64 {
    if v.abs() <= 1e-12 { 0.0 } else { v }
}

pub(super) fn build_plate_pins(
    coords: &[GridCoord],
    config: &FixturePlateWorkflowConfig,
) -> Vec<FixturePlatePin> {
    coords
        .iter()
        .enumerate()
        .map(|(idx, &coord)| {
            FixturePlatePin::new(
                format!("pin_{}", idx + 1),
                if idx == 0 {
                    "Datum Pin 1 (Reference)".to_string()
                } else {
                    format!("Locating Pin {}", idx + 1)
                },
                coord,
                config.pin_diameter_mm,
                config.pin_protrusion_mm,
                idx == 0,
            )
        })
        .collect()
}

pub(super) fn build_plate_clamps(
    placed: &[PlacedClampCandidate],
    dims: &ClampDims,
) -> Vec<FixturePlateClamp> {
    placed
        .iter()
        .enumerate()
        .map(|(idx, c)| FixturePlateClamp {
            id: format!("clamp_{}", idx + 1),
            name: format!("Plate Clamp {}", idx + 1),
            yaw_deg: c.yaw_deg,
            z_reference: FixtureZRef::StockTop,
            bolt_grid: c.grid,
            z_offset: ParamLength::from_mm(0.0),
            strap_length: ParamLength::from_mm(dims.strap_length),
            strap_width: ParamLength::from_mm(dims.strap_width),
            strap_height: ParamLength::from_mm(dims.strap_height),
            nose_overhang: ParamLength::from_mm(dims.nose_overhang),
            bolt_diameter: ParamLength::from_mm(dims.bolt_diameter),
            bolt_head_height: ParamLength::from_mm(dims.bolt_head_height),
        })
        .collect()
}

pub(super) fn build_fixture_plate_body(
    id: String,
    name: String,
    plate: &PlateSpec,
    origin_xy_wcs: DVec2,
    pins: Vec<FixturePlatePin>,
    clamps: Vec<FixturePlateClamp>,
) -> FixtureBody {
    let mut body = FixtureBody::default_fixture_plate(id, name, plate.preset);
    if let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs: orig,
        plate_width_x,
        plate_depth_y,
        plate_thickness,
        threaded_hole_dia,
        dowel_hole_dia,
        pins: body_pins,
        clamps: body_clamps,
        ..
    } = &mut body.kind
    {
        *hole_pattern = plate.pattern;
        *grid_pitch = ParamLength::from_mm(plate.pitch_mm);
        *orig = [
            ParamLength::from_mm(origin_xy_wcs.x),
            ParamLength::from_mm(origin_xy_wcs.y),
        ];
        *plate_width_x = ParamLength::from_mm(plate.width_x_mm);
        *plate_depth_y = ParamLength::from_mm(plate.depth_y_mm);
        *plate_thickness = ParamLength::from_mm(plate.thickness_mm);
        *threaded_hole_dia = ParamLength::from_mm(plate.threaded_hole_dia_mm);
        *dowel_hole_dia = ParamLength::from_mm(plate.dowel_hole_dia_mm);
        *body_pins = pins;
        *body_clamps = clamps;
    }
    body
}

pub(super) fn verify_plate_has_no_slot_issues(plate_body: &FixtureBody) -> Result<(), CamError> {
    if let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &plate_body.kind
    {
        let issues = validate_fixture_plate_slots(
            grid_pitch.value_mm,
            *hole_pattern,
            plate_width_x.value_mm,
            plate_depth_y.value_mm,
            threaded_hole_dia.value_mm,
            dowel_hole_dia.value_mm,
            pins,
            clamps,
        );
        if let Some(first) = issues.first() {
            return Err(CamError::InvalidFixture {
                fixture_name: plate_body.name.clone(),
                reason: first.message.clone(),
            });
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_vise_prep_and_pin_sketch(
    doc: &CadDocument,
    setup1: &Setup,
    effective_setup1: &Setup,
    resolved1_raw: &ResolvedSetup,
    resolved1_final: &ResolvedSetup,
    sketches: &[SketchLayer],
    display_unit: DisplayUnit,
    config: &FixturePlateWorkflowConfig,
    plate: &PlateSpec,
    center_ref: DVec2,
    pin_grid_coords: &[GridCoord],
    pin_hole_dia_mm: f64,
    pin_tool_id: Option<&ToolId>,
    pin_tool_dia_mm: Option<f64>,
) -> Result<(Option<Setup>, SketchLayer), CamError> {
    if !config.include_vise_prep_setup {
        let sk_id = format!("sketch_plate_pins_{}", setup1.id);
        let mut pin_sketch =
            SketchLayer::new(sk_id, "Fixture-Plate Dowel Pin Holes", setup1.id.clone());
        pin_sketch.anchor = SketchAnchor::SetupXy {
            setup_id: setup1.id.clone(),
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        let sk_frame = resolve_sketch_world_frame_with_doc(doc, &pin_sketch, resolved1_final);
        for (idx, &coord) in pin_grid_coords.iter().enumerate() {
            let p_raw = grid_coord_to_xy_mm(center_ref, plate.pitch_mm, plate.pattern, coord);
            let pt_sk = map_raw_xy_to_sketch(p_raw, &resolved1_raw.frame, &sk_frame);
            pin_sketch.entities.push(SketchEntityEntry {
                id: format!("plate_pin_{}", idx + 1),
                name: format!(
                    "Dowel Pin {} [{}, {}] (Ø{:.2} mm)",
                    idx + 1,
                    coord.col,
                    coord.row,
                    pin_hole_dia_mm
                ),
                sub_layer: Some("PLATE_PINS".to_string()),
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(pt_sk.x),
                    ParamLength::from_mm(pt_sk.y),
                    ParamLength::from_mm(pin_hole_dia_mm),
                ),
            });
        }
        pin_sketch.rebuild_regions(None);
        return Ok((None, pin_sketch));
    }

    let vise_id = config
        .vise_prep_setup_id
        .clone()
        .unwrap_or_else(|| "setup_0_vise_dowel_prep".to_string());
    let mut vise_setup = Setup::new(
        vise_id.clone(),
        format!(
            "Setup 0 — Vise Dowel Prep ({})",
            config.vise_prep_wcs_slot.short_code()
        ),
        config.vise_prep_wcs_slot,
    );
    vise_setup.target_bodies = setup1.target_bodies.clone();
    vise_setup.post_profile = setup1.post_profile.clone();
    vise_setup.heights = setup1.heights.clone();
    vise_setup.wcs.orientation = setup1.wcs.orientation.clone();
    vise_setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    vise_setup.stock = effective_setup1.stock.clone();
    vise_setup.auto_avoid_fixtures_on_rapids = true;

    let resolved0 = vise_setup.resolve_with_sketches(doc, sketches, display_unit)?;
    let stock0_sz = resolved0.stock.aabb_wcs().size();

    let mut vise = FixtureBody::default_vise("fix_vise_dowel_prep", "Dowel-Prep Machinist Vise");
    if let FixtureKind::ViseJaws {
        clamp_axis,
        jaw_width,
        grip_depth,
        include_parallels,
        ..
    } = &mut vise.kind
    {
        *clamp_axis = match config.flip_axis {
            FlipAxis::XAxis => ViseClampAxis::Y,
            FlipAxis::YAxis => ViseClampAxis::X,
        };
        let along_span = match *clamp_axis {
            ViseClampAxis::Y => stock0_sz.x,
            ViseClampAxis::X => stock0_sz.y,
        };
        *jaw_width = ParamLength::from_mm((along_span * 0.9).clamp(80.0, 200.0));
        *grip_depth = ParamLength::from_mm((stock0_sz.z * 0.35).clamp(2.5, 5.0));
        *include_parallels = true;
    }
    vise_setup.fixtures.push(vise);

    let sk_id = format!("sketch_plate_pins_{vise_id}");
    let mut pin_sketch = SketchLayer::new(
        sk_id.clone(),
        "Fixture-Plate Dowel Pin Holes",
        vise_id.clone(),
    );
    pin_sketch.anchor = SketchAnchor::SetupXy {
        setup_id: vise_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    let sk_frame0 = resolve_sketch_world_frame_with_doc(doc, &pin_sketch, &resolved0);

    let mut pin_selections = Vec::with_capacity(pin_grid_coords.len());
    for (idx, &coord) in pin_grid_coords.iter().enumerate() {
        let p_raw = grid_coord_to_xy_mm(center_ref, plate.pitch_mm, plate.pattern, coord);
        let pt_sk = map_raw_xy_to_sketch(p_raw, &resolved1_raw.frame, &sk_frame0);
        let ent_id = format!("plate_pin_{}", idx + 1);
        pin_sketch.entities.push(SketchEntityEntry {
            id: ent_id.clone(),
            name: format!(
                "Dowel Pin {} [{}, {}] (Ø{:.2} mm)",
                idx + 1,
                coord.col,
                coord.row,
                pin_hole_dia_mm
            ),
            sub_layer: Some("PLATE_PINS".to_string()),
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(pt_sk.x),
                ParamLength::from_mm(pt_sk.y),
                ParamLength::from_mm(pin_hole_dia_mm),
            ),
        });
        pin_selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.clone(),
            entity_id: ent_id,
            reverse: false,
            side_flip: false,
        });
    }
    pin_sketch.rebuild_regions(None);

    let mut op_pins = Operation::new(
        "op_vise_dowel_holes",
        "Bore Fixture-Plate Dowel Holes",
        OperationKind::DrillBore,
    );
    op_pins.tool_id = pin_tool_id.cloned();
    op_pins.selections = pin_selections;
    op_pins.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_pins.heights.bottom = HeightSpec::new(HeightReference::StockTop, -config.pin_bore_depth_mm);
    configure_pin_drill_params(&mut op_pins, pin_hole_dia_mm, pin_tool_dia_mm);
    vise_setup.operations.push(op_pins);

    Ok((Some(vise_setup), pin_sketch))
}

pub(super) fn build_facing_window_sketch(
    doc: &CadDocument,
    setup1: &Setup,
    resolved1_raw: &ResolvedSetup,
    resolved1_final: &ResolvedSetup,
    win_aabb_raw: Aabb2,
) -> (SketchLayer, String) {
    let sk_id = format!("sketch_plate_facing_window_{}", setup1.id);
    let mut sk = SketchLayer::new(sk_id, "Fixture-Plate Facing Window", setup1.id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup1.id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    let sk_frame = resolve_sketch_world_frame_with_doc(doc, &sk, resolved1_final);
    let win_c_sk = map_raw_xy_to_sketch(win_aabb_raw.center(), &resolved1_raw.frame, &sk_frame);
    let sz = win_aabb_raw.size();
    let ent_id = "facing_window_rect".to_string();
    sk.entities.push(SketchEntityEntry {
        id: ent_id.clone(),
        name: "Localized Facing Window".to_string(),
        sub_layer: Some("FACING_WINDOW".to_string()),
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(win_c_sk.x),
            y: ParamLength::from_mm(win_c_sk.y),
            width: ParamLength::from_mm(sz.x.max(1.0)),
            height: ParamLength::from_mm(sz.y.max(1.0)),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    (sk, ent_id)
}

pub(super) fn build_perimeter_sketch(
    doc: &CadDocument,
    setup1: &Setup,
    resolved1_raw: &ResolvedSetup,
    resolved1_final: &ResolvedSetup,
    part_sil_raw: &RegionSet2D,
) -> (SketchLayer, Vec<GeometrySelectionItem>) {
    let sk_id = format!("sketch_plate_part_perimeter_{}", setup1.id);
    let mut sk = SketchLayer::new(
        sk_id.clone(),
        "Fixture-Plate Part Perimeter",
        setup1.id.clone(),
    );
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup1.id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    let sk_frame = resolve_sketch_world_frame_with_doc(doc, &sk, resolved1_final);

    let mut selections = Vec::with_capacity(part_sil_raw.regions.len());
    for (idx, reg) in part_sil_raw.regions.iter().enumerate() {
        let poly_sk = map_polyline_raw_to_sketch(&reg.outer_ccw, &resolved1_raw.frame, &sk_frame);
        if poly_sk.segments.is_empty() {
            continue;
        }
        let ent_id = format!("part_perimeter_{}", idx + 1);
        sk.entities.push(SketchEntityEntry {
            id: ent_id.clone(),
            name: format!("Part Outer Perimeter {}", idx + 1),
            sub_layer: Some("PERIMETER".to_string()),
            is_construction: false,
            entity: SketchEntity::new_polyline(poly_sk),
        });
        selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.clone(),
            entity_id: ent_id,
            reverse: false,
            side_flip: false,
        });
    }
    sk.rebuild_regions(None);
    (sk, selections)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_setup2_flipped(
    doc: &CadDocument,
    setup1: &Setup,
    effective_setup1: &Setup,
    resolved1_final: &ResolvedSetup,
    sketches: &[SketchLayer],
    display_unit: DisplayUnit,
    config: &FixturePlateWorkflowConfig,
    plate: &PlateSpec,
    clamp_dims: &ClampDims,
    setup1_pin_coords: &[GridCoord],
    setup2_pin_coords: &[GridCoord],
    setup1_clamps: &[PlacedClampCandidate],
    milling_tool_id: Option<&ToolId>,
    warnings: &mut Vec<String>,
) -> Result<(Setup, f64), CamError> {
    let setup2_id = config
        .setup2_id
        .clone()
        .unwrap_or_else(|| "setup_2_plate_flip".to_string());
    let mut setup2 = Setup::new(
        setup2_id.clone(),
        format!(
            "Setup 2 — Flipped Plate ({})",
            config.setup2_wcs_slot.short_code()
        ),
        config.setup2_wcs_slot,
    );
    setup2.target_bodies = setup1.target_bodies.clone();
    setup2.post_profile = setup1.post_profile.clone();
    setup2.heights = setup1.heights.clone();
    setup2.auto_avoid_fixtures_on_rapids = true;
    setup2.emit_probe_datum_macro = config.emit_probe_datum_macro;
    setup2.carryover_from_setup_id = Some(setup1.id.clone());
    setup2.wcs.orientation = flip_wcs_orientation(&setup1.wcs.orientation, config.flip_axis);
    setup2.stock = mirror_stock_for_flip(&effective_setup1.stock, config.flip_axis);

    let plate2_id = format!("plate_s2_{setup2_id}");
    let pins2 = build_plate_pins(setup2_pin_coords, config);
    let clamps2: Vec<PlacedClampCandidate> = setup1_clamps
        .iter()
        .map(|c| PlacedClampCandidate {
            grid: mirror_grid_coord(plate.pattern, config.flip_axis, c.grid),
            bolt_xy_centered: match config.flip_axis {
                FlipAxis::XAxis => DVec2::new(c.bolt_xy_centered.x, -c.bolt_xy_centered.y),
                FlipAxis::YAxis => DVec2::new(-c.bolt_xy_centered.x, c.bolt_xy_centered.y),
            },
            yaw_deg: mirror_yaw_deg(c.yaw_deg, config.flip_axis),
            min_part_clearance_mm: c.min_part_clearance_mm,
            outside_stock: c.outside_stock,
            dist_to_stock_edge_mm: c.dist_to_stock_edge_mm,
        })
        .collect();
    let plate2_clamps = build_plate_clamps(&clamps2, clamp_dims);

    let plate2_body = build_fixture_plate_body(
        plate2_id.clone(),
        format!("{} (Setup 2 Flipped)", plate.preset.short_name()),
        plate,
        DVec2::ZERO,
        pins2,
        plate2_clamps,
    );
    verify_plate_has_no_slot_issues(&plate2_body)?;
    setup2.fixtures.push(plate2_body);

    setup2.wcs.origin = if config.anchor_wcs_to_reference_pin {
        WcsOriginMode::FixtureDatumPin {
            fixture_id: plate2_id.clone(),
            pin_id: "pin_1".to_string(),
            z_datum: config.z_datum,
        }
    } else {
        WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        }
    };

    let resolved2 = setup2.resolve_with_sketches(doc, sketches, display_unit)?;
    let stock1_aabb = resolved1_final.stock.aabb_wcs();
    let stock2_aabb = resolved2.stock.aabb_wcs();

    let plate1_origin_eff = DVec2::new(stock1_aabb.center().x, stock1_aabb.center().y);
    let plate2_origin_eff = DVec2::new(stock2_aabb.center().x, stock2_aabb.center().y);
    let mut max_align_err = 0.0_f64;
    for (&c1, &c2) in setup1_pin_coords.iter().zip(setup2_pin_coords.iter()) {
        let p1_xy = grid_coord_to_xy_mm(plate1_origin_eff, plate.pitch_mm, plate.pattern, c1);
        let p2_xy = grid_coord_to_xy_mm(plate2_origin_eff, plate.pitch_mm, plate.pattern, c2);
        let p1_world = resolved1_final.frame.local_to_world_point(DVec3::new(
            p1_xy.x,
            p1_xy.y,
            stock1_aabb.min.z,
        ));
        let p2_world =
            resolved2
                .frame
                .local_to_world_point(DVec3::new(p2_xy.x, p2_xy.y, stock2_aabb.max.z));
        let err = p1_world.distance(p2_world);
        if err > max_align_err {
            max_align_err = err;
        }
    }

    if config.include_setup2_hat_facing {
        if stock2_aabb.max.z > resolved2.model_aabb_wcs.max.z + 0.05 {
            let mut op_hat = Operation::new(
                "op_setup2_hat_facing",
                "Bottom-Side Hat Removal Facing",
                OperationKind::Facing,
            );
            op_hat.tool_id = milling_tool_id.cloned();
            op_hat.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op_hat.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op_hat.passes.multiple_depths = true;
            op_hat.passes.max_stepdown = ParamLength::from_mm(2.0);
            op_hat.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            op_hat.avoid.fixture_ids = vec![plate2_id];
            op_hat.avoid.radial_clearance = ParamLength::from_mm(1.5);
            op_hat.avoid.axial_clearance = ParamLength::from_mm(1.0);
            if let StrategyParams::Facing(p) = op_hat.strategy_mut() {
                p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
                p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
                p.boundary.boundary_offset = ParamLength::from_mm(1.5);
            }
            setup2.operations.push(op_hat);
        } else {
            warnings.push(
                "Setup 1 bottom stock allowance is <= 0.05 mm; Setup 2 bottom-side hat-removal facing operation omitted."
                    .to_string(),
            );
        }
    }

    Ok((setup2, max_align_err))
}

fn map_raw_xy_to_sketch(pt_raw: DVec2, raw_frame: &RigidFrame3, sk_frame: &RigidFrame3) -> DVec2 {
    let p_world = raw_frame.local_to_world_point(DVec3::new(pt_raw.x, pt_raw.y, 0.0));
    let p_sk = sk_frame.world_to_local_point(p_world);
    DVec2::new(clean_zero(p_sk.x), clean_zero(p_sk.y))
}

fn map_polyline_raw_to_sketch(
    poly: &ArcPolyline2D,
    raw_frame: &RigidFrame3,
    sk_frame: &RigidFrame3,
) -> ArcPolyline2D {
    let flip_ccw = raw_frame.z_axis.dot(sk_frame.z_axis) < 0.0;
    let mut segs = Vec::with_capacity(poly.segments.len());
    for seg in &poly.segments {
        match *seg {
            ArcSegment2D::Line { start, end } => segs.push(ArcSegment2D::Line {
                start: map_raw_xy_to_sketch(start, raw_frame, sk_frame),
                end: map_raw_xy_to_sketch(end, raw_frame, sk_frame),
            }),
            ArcSegment2D::Arc {
                start,
                end,
                center,
                radius,
                ccw,
            } => segs.push(ArcSegment2D::Arc {
                start: map_raw_xy_to_sketch(start, raw_frame, sk_frame),
                end: map_raw_xy_to_sketch(end, raw_frame, sk_frame),
                center: map_raw_xy_to_sketch(center, raw_frame, sk_frame),
                radius,
                ccw: if flip_ccw { !ccw } else { ccw },
            }),
        }
    }
    ArcPolyline2D {
        segments: segs,
        closed: poly.closed,
    }
}
