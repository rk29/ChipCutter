//! In-process Tier 3 domain driver implementations for `chip-sketch` (non-uniform XY scaling,
//! custom pivots, transform error matrix, DXF INSERT blocks / selective layers / OCS / NURBS /
//! units / healing diagnostics, typography & rounded primitives) and `chip-cad` (rich B-Rep STEP
//! topology, extended CAD entity measurement & single-fault errors, and non-destructive model
//! transforms).

use std::collections::HashSet;

use chip_cad::{
    CadMeasureResolveError, CadMeasureTargetSpec, CadModelInspectionReport, EdgeId, FaceId,
    ModelTransform, MonstertruckKernel, SurfaceKind, TopologyGraph, build_cad_measurement_report,
    inspect_cad_document, resolve_cad_measure_target,
};
use chip_fixtures::{
    build_parametric_plate_step, sample_machined_plate_step, sample_reach_measure_bosses_step,
};
use chip_math::{
    Aabb3, ArcPolyline2D, ArcSegment2D, DVec2, DVec3, DisplayUnit, ParamLength, RigidFrame3,
};
use chip_sketch::{
    DxfImportOptions, HersheyFontKind, PolygonSizingMode, RectAnchorMode, SketchDiagnosticKind,
    SketchEntity, SketchEntityEntry, SketchError, SketchFontSource, SketchLayer, SketchTextSpec,
    SketchTransform2D, SketchTransformAnchor, SlotLengthMode, TextHAlign, TextVAlign,
    VectorImportUnits, build_rectangle_polyline, build_regular_polygon_polyline,
    build_slot_polyline, import_dxf_bytes, inspect_sketch_layer,
};

use crate::{
    driver::{
        in_process::InProcessDriver,
        tier3_types::{CadExtendedObs, SketchExtendedObs},
    },
    registry::StepError,
    steps::params::{
        CadExtendedMeasurePair, CadMeasureFaultKind, CadModelTransformMode, DxfExtendedFixtureKind,
        SketchPivotMode, SketchTransformFault, SketchTypographyAndPrimitiveKind,
        StepRichTopologyShape,
    },
};

fn sketch_error_slug(err: &SketchError) -> &'static str {
    match err {
        SketchError::EmptyLayer => "empty-layer",
        SketchError::EmptyBounds => "empty-bounds",
        SketchError::InvalidScale { .. } => "invalid-zero-scale",
        SketchError::InvalidFitDimension { .. } => "invalid-fit-dimension",
        SketchError::ConflictingFitDimensions => "conflicting-fit-dimensions",
        SketchError::ZeroExtentForFit { .. } => "zero-extent-for-fit",
        SketchError::NonFiniteInput { .. } => "non-finite-input",
        SketchError::UnsupportedNonUniformScale { .. } => "unsupported-non-uniform-scale",
    }
}

fn measure_error_slug(err: &CadMeasureResolveError) -> &'static str {
    match err {
        CadMeasureResolveError::FaceNotFound { .. } => "face-not-found",
        CadMeasureResolveError::FaceNotPlanar { .. } => "face-not-planar",
        CadMeasureResolveError::FaceNotCylindrical { .. } => "face-not-cylindrical",
        CadMeasureResolveError::EdgeNotFound { .. } => "edge-not-found",
        CadMeasureResolveError::VertexNotFound { .. } => "vertex-out-of-range",
        CadMeasureResolveError::UnresolvedSketchTarget { .. } => "unresolved-sketch-target",
        CadMeasureResolveError::NonFiniteCoordinates => "non-finite-coordinates",
    }
}

fn dxf_doc(insunits: i32, blocks_section: &str, entities_section: &str) -> Vec<u8> {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n{insunits}\n0\nENDSEC\n\
         0\nSECTION\n2\nBLOCKS\n{blocks_section}0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{entities_section}0\nENDSEC\n0\nEOF\n"
    )
    .into_bytes()
}

fn dxf_line_str(x0: f64, y0: f64, x1: f64, y1: f64, layer: &str) -> String {
    format!("0\nLINE\n8\n{layer}\n10\n{x0}\n20\n{y0}\n30\n0.0\n11\n{x1}\n21\n{y1}\n31\n0.0\n")
}

fn dxf_rect_block_str(name: &str, w: f64, h: f64, layer: &str) -> String {
    format!(
        "0\nBLOCK\n8\n0\n2\n{name}\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n3\n{name}\n\
         {}{}{}{}0\nENDBLK\n8\n0\n",
        dxf_line_str(0.0, 0.0, w, 0.0, layer),
        dxf_line_str(w, 0.0, w, h, layer),
        dxf_line_str(w, h, 0.0, h, layer),
        dxf_line_str(0.0, h, 0.0, 0.0, layer),
    )
}

fn run_dxf_fixture(kind: DxfExtendedFixtureKind) -> Result<SketchExtendedObs, StepError> {
    let mut opts = DxfImportOptions {
        sketch_id: "sk_dxf_ext".to_string(),
        sketch_name: "DXF Extended".to_string(),
        setup_id: "setup_1".to_string(),
        units: VectorImportUnits::AutoDetect {
            fallback: DisplayUnit::Millimeter,
        },
        join_tolerance_mm: 0.25,
        ..DxfImportOptions::default()
    };

    let bytes: Vec<u8> = match kind {
        DxfExtendedFixtureKind::RotatedInsertBlock => {
            let blk = dxf_rect_block_str("TAB", 20.0, 10.0, "CUT");
            let ins = "0\nINSERT\n8\nCUT\n2\nTAB\n10\n10.0\n20\n5.0\n30\n0.0\n41\n1.0\n42\n1.0\n50\n90.0\n";
            dxf_doc(4, &blk, ins)
        }
        DxfExtendedFixtureKind::ArrayedInsertBlock => {
            let blk = dxf_rect_block_str("CELL", 8.0, 8.0, "CUT");
            let ins = "0\nINSERT\n8\nCUT\n2\nCELL\n10\n0.0\n20\n0.0\n30\n0.0\n41\n1.0\n42\n1.0\n70\n2\n71\n2\n44\n15.0\n45\n15.0\n";
            dxf_doc(4, &blk, ins)
        }
        DxfExtendedFixtureKind::NonUniformScaledInsert => {
            let blk = "0\nBLOCK\n8\n0\n2\nROUND\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n3\nROUND\n\
                       0\nCIRCLE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n40\n10.0\n0\nENDBLK\n8\n0\n";
            let ins = "0\nINSERT\n8\n0\n2\nROUND\n10\n0.0\n20\n0.0\n30\n0.0\n41\n2.0\n42\n1.0\n";
            dxf_doc(4, blk, ins)
        }
        DxfExtendedFixtureKind::SelectiveLayerFilter => {
            let mut ents = String::new();
            ents.push_str(&dxf_line_str(0.0, 0.0, 20.0, 0.0, "PROFILE"));
            ents.push_str(&dxf_line_str(20.0, 0.0, 20.0, 10.0, "PROFILE"));
            ents.push_str(&dxf_line_str(20.0, 10.0, 0.0, 10.0, "PROFILE"));
            ents.push_str(&dxf_line_str(0.0, 10.0, 0.0, 0.0, "PROFILE"));
            ents.push_str(&dxf_line_str(50.0, 50.0, 80.0, 50.0, "NOTES"));
            ents.push_str(&dxf_line_str(80.0, 50.0, 80.0, 70.0, "NOTES"));
            ents.push_str(&dxf_line_str(80.0, 70.0, 50.0, 70.0, "NOTES"));
            ents.push_str(&dxf_line_str(50.0, 70.0, 50.0, 50.0, "NOTES"));
            let mut inc = HashSet::new();
            inc.insert("PROFILE".to_string());
            opts.include_layers = Some(inc);
            dxf_doc(4, "", &ents)
        }
        DxfExtendedFixtureKind::MirroredOcsArc => {
            let arc = "0\nARC\n8\n0\n10\n15.0\n20\n10.0\n30\n0.0\n40\n8.0\n50\n0.0\n51\n90.0\n210\n0.0\n220\n0.0\n230\n-1.0\n";
            dxf_doc(4, "", arc)
        }
        DxfExtendedFixtureKind::Over180DegArcAndNurbs => {
            let ents = "\
0\nARC\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n40\n12.0\n50\n0.0\n51\n270.0\n\
0\nSPLINE\n8\n0\n70\n4\n71\n2\n72\n6\n73\n3\n\
40\n0.0\n40\n0.0\n40\n0.0\n40\n1.0\n40\n1.0\n40\n1.0\n\
41\n1.0\n41\n0.70710678\n41\n1.0\n\
10\n20.0\n20\n0.0\n30\n0.0\n\
10\n30.0\n20\n15.0\n30\n0.0\n\
10\n40.0\n20\n0.0\n30\n0.0\n";
            dxf_doc(4, "", ents)
        }
        DxfExtendedFixtureKind::ImperialAndCmUnits => {
            let mut ents = String::new();
            ents.push_str(&dxf_line_str(0.0, 0.0, 2.0, 0.0, "0"));
            ents.push_str(&dxf_line_str(2.0, 0.0, 2.0, 1.0, "0"));
            ents.push_str(&dxf_line_str(2.0, 1.0, 0.0, 1.0, "0"));
            ents.push_str(&dxf_line_str(0.0, 1.0, 0.0, 0.0, "0"));
            dxf_doc(1, "", &ents)
        }
        DxfExtendedFixtureKind::DuplicateAndOpenChainHeal => {
            let mut ents = String::new();
            ents.push_str(&dxf_line_str(0.0, 0.0, 20.0, 0.0, "0"));
            ents.push_str(&dxf_line_str(0.0, 0.0, 20.0, 0.0, "0"));
            ents.push_str(&dxf_line_str(20.05, 0.0, 20.05, 15.0, "0"));
            dxf_doc(4, "", &ents)
        }
    };

    let rep = import_dxf_bytes(&bytes, &opts)
        .map_err(|e| StepError::Execution(format!("import_dxf_bytes failed: {e}")))?;
    let insp = inspect_sketch_layer(&rep.sketch, None, None, None)
        .map_err(|e| StepError::Execution(format!("inspect_sketch_layer failed: {e}")))?;
    let dup_count = rep
        .sketch
        .diagnostics
        .iter()
        .filter(|d| matches!(d.kind, SketchDiagnosticKind::DuplicateSegmentRemoved))
        .count();
    let arc_count: usize = insp.entities.iter().map(|e| e.arc_radii_mm.len()).sum();

    Ok(SketchExtendedObs {
        ok: true,
        error_kind: None,
        before_width_mm: insp.size_xy[0],
        before_height_mm: insp.size_xy[1],
        after_width_mm: insp.size_xy[0],
        after_height_mm: insp.size_xy[1],
        after_center_xy: [
            0.5 * (insp.aabb_min_xy[0] + insp.aabb_max_xy[0]),
            0.5 * (insp.aabb_min_xy[1] + insp.aabb_max_xy[1]),
        ],
        entity_count: insp.entity_count,
        region_count: insp.closed_region_count,
        arc_count,
        available_layers: rep.available_layers,
        unit_scale_to_mm: rep.unit_scale_to_mm,
        duplicate_removed_count: dup_count,
        open_chain_count: insp.open_chain_count,
    })
}

fn run_typography_or_primitive(
    kind: SketchTypographyAndPrimitiveKind,
) -> Result<SketchExtendedObs, StepError> {
    let mut layer = SketchLayer::new("sk_typo_prim", "Typo/Prim", "setup_1");
    let mut extra_polys: Vec<ArcPolyline2D> = Vec::new();
    match kind {
        SketchTypographyAndPrimitiveKind::KernedWeldedTtf => {
            let spec = SketchTextSpec {
                content: "AVATAR".to_string(),
                font: SketchFontSource::BuiltinSansBold,
                cap_height: ParamLength::from_mm(12.0),
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                h_align: TextHAlign::Center,
                v_align: TextVAlign::Middle,
                letter_spacing: ParamLength::from_mm(-0.6),
                line_spacing_factor: 1.2,
                rotation_deg: 0.0,
                mirror_x: false,
                arc_fit_tolerance_mm: 0.05,
            };
            extra_polys = spec.evaluate_polylines(None);
            layer.entities.push(SketchEntityEntry {
                id: "txt_weld".to_string(),
                name: "Welded TTF".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Text(spec),
            });
        }
        SketchTypographyAndPrimitiveKind::MirroredTtf => {
            let spec = SketchTextSpec {
                content: "STAMP".to_string(),
                font: SketchFontSource::BuiltinSansBold,
                cap_height: ParamLength::from_mm(10.0),
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                h_align: TextHAlign::Right,
                v_align: TextVAlign::Top,
                letter_spacing: ParamLength::from_mm(0.4),
                line_spacing_factor: 1.2,
                rotation_deg: 0.0,
                mirror_x: true,
                arc_fit_tolerance_mm: 0.05,
            };
            extra_polys = spec.evaluate_polylines(None);
            layer.entities.push(SketchEntityEntry {
                id: "txt_mirror".to_string(),
                name: "Mirrored TTF".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Text(spec),
            });
        }
        SketchTypographyAndPrimitiveKind::HersheySerifText => {
            let spec = SketchTextSpec {
                content: "CNC 2026".to_string(),
                font: SketchFontSource::Hershey {
                    font: HersheyFontKind::DuplexRoman,
                },
                cap_height: ParamLength::from_mm(8.0),
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                h_align: TextHAlign::Left,
                v_align: TextVAlign::Baseline,
                letter_spacing: ParamLength::from_mm(0.0),
                line_spacing_factor: 1.2,
                rotation_deg: 15.0,
                mirror_x: false,
                arc_fit_tolerance_mm: 0.05,
            };
            extra_polys = spec.evaluate_polylines(None);
            layer.entities.push(SketchEntityEntry {
                id: "txt_hershey".to_string(),
                name: "Hershey Serif".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Text(spec),
            });
        }
        SketchTypographyAndPrimitiveKind::RoundedRectangleAndSlot => {
            let rect_poly = build_rectangle_polyline(chip_sketch::RectEvalSpec {
                anchor_xy: DVec2::new(0.0, 0.0),
                width_mm: 40.0,
                height_mm: 24.0,
                corner_radius_mm: 4.0,
                rotation_deg: 0.0,
                anchor: RectAnchorMode::Center,
            });
            let slot_poly = build_slot_polyline(
                SlotLengthMode::OverallLength,
                DVec2::new(0.0, 22.0),
                20.0,
                6.0,
                30.0,
            );
            extra_polys.push(rect_poly.clone());
            extra_polys.push(slot_poly.clone());
            layer.entities.push(SketchEntityEntry {
                id: "rrect".to_string(),
                name: "Rounded Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_poly),
            });
            layer.entities.push(SketchEntityEntry {
                id: "slot".to_string(),
                name: "Obround Slot".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(slot_poly),
            });
        }
        SketchTypographyAndPrimitiveKind::InscribedAndCircumscribedPoly => {
            let p_in = build_regular_polygon_polyline(chip_sketch::PolygonEvalSpec {
                center_xy: DVec2::new(-15.0, 0.0),
                sides: 6,
                diameter_mm: 16.0,
                corner_radius_mm: 1.0,
                rotation_deg: 0.0,
                sizing: PolygonSizingMode::InscribedDiameter,
            });
            let p_circ = build_regular_polygon_polyline(chip_sketch::PolygonEvalSpec {
                center_xy: DVec2::new(15.0, 0.0),
                sides: 6,
                diameter_mm: 16.0,
                corner_radius_mm: 0.0,
                rotation_deg: 15.0,
                sizing: PolygonSizingMode::CircumscribedDiameter,
            });
            extra_polys.push(p_in.clone());
            extra_polys.push(p_circ.clone());
            layer.entities.push(SketchEntityEntry {
                id: "poly_in".to_string(),
                name: "Inscribed Hex".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(p_in),
            });
            layer.entities.push(SketchEntityEntry {
                id: "poly_circ".to_string(),
                name: "Circumscribed Hex".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(p_circ),
            });
        }
    }

    layer.rebuild_regions(None);
    let insp = inspect_sketch_layer(&layer, None, None, None)
        .map_err(|e| StepError::Execution(format!("inspect_sketch_layer failed: {e}")))?;
    let arc_count: usize = extra_polys
        .iter()
        .flat_map(|p| p.segments.iter())
        .filter(|s| matches!(s, ArcSegment2D::Arc { .. }))
        .count();

    Ok(SketchExtendedObs {
        ok: true,
        error_kind: None,
        before_width_mm: insp.size_xy[0],
        before_height_mm: insp.size_xy[1],
        after_width_mm: insp.size_xy[0],
        after_height_mm: insp.size_xy[1],
        after_center_xy: [
            0.5 * (insp.aabb_min_xy[0] + insp.aabb_max_xy[0]),
            0.5 * (insp.aabb_min_xy[1] + insp.aabb_max_xy[1]),
        ],
        entity_count: extra_polys.len().max(insp.entity_count),
        region_count: insp.closed_region_count,
        arc_count,
        available_layers: Vec::new(),
        unit_scale_to_mm: 1.0,
        duplicate_removed_count: 0,
        open_chain_count: insp.open_chain_count,
    })
}

fn load_step_for_cad_obs(step_text: &str, name: &str) -> Result<chip_cad::CadDocument, StepError> {
    use chip_cad::CadKernel as _;
    MonstertruckKernel
        .load_step_bytes(
            name,
            step_text.as_bytes(),
            chip_math::DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load STEP '{name}': {e}")))
}

fn cad_obs_from_inspect(insp: &CadModelInspectionReport) -> CadExtendedObs {
    let sphere_count = insp.faces_topology.as_ref().map_or(0, |fs| {
        fs.iter()
            .filter(|f| f.surface_kind.to_ascii_lowercase().contains("spher"))
            .count()
    });
    let max_coax = insp
        .logical_coaxial_holes
        .iter()
        .map(|h| h.face_ids.len())
        .max()
        .unwrap_or(0);
    CadExtendedObs {
        ok: true,
        error_kind: None,
        extent_mm: insp.size_mm,
        face_count: insp.face_count,
        planar_face_count: insp.planar_face_count,
        cylindrical_face_count: insp.cylindrical_face_count,
        spherical_face_count: sphere_count,
        coaxial_group_size: max_coax,
        horizontal_bore_count: 0,
        horizontal_bore_diameter_mm: 0.0,
        primary_value_mm: None,
        summary_mm: String::new(),
        summary_in: String::new(),
    }
}

impl InProcessDriver {
    pub(super) fn tier3_sketch_transform_or_import_impl(
        &mut self,
        layer: Option<&SketchLayer>,
        non_uniform_xy: Option<(f64, f64)>,
        pivot: Option<SketchPivotMode>,
        fault: Option<SketchTransformFault>,
        dxf_fixture: Option<DxfExtendedFixtureKind>,
        typo_kind: Option<SketchTypographyAndPrimitiveKind>,
    ) -> Result<SketchExtendedObs, StepError> {
        if let Some(dxf_k) = dxf_fixture {
            return run_dxf_fixture(dxf_k);
        }
        if let Some(tk) = typo_kind {
            return run_typography_or_primitive(tk);
        }

        let mut sk = layer
            .cloned()
            .ok_or_else(|| StepError::MissingState("tier3.sketch_layer".to_string()))?;
        let before_bb = sk.bounding_box_2d();
        let before_w = before_bb.map_or(0.0, |b| b.size().x);
        let before_h = before_bb.map_or(0.0, |b| b.size().y);

        let xf = if let Some((sx, sy)) = non_uniform_xy {
            SketchTransform2D::default().with_scale_xy(sx, sy)
        } else if let Some(piv) = pivot {
            let anchor = match piv {
                SketchPivotMode::Origin => SketchTransformAnchor::Origin,
                SketchPivotMode::GroupCenter => SketchTransformAnchor::GroupCenter,
                SketchPivotMode::CustomPoint => SketchTransformAnchor::Custom(10.0, 10.0),
            };
            SketchTransform2D::default()
                .with_rotation_deg(90.0)
                .with_anchor(anchor)
        } else if let Some(flt) = fault {
            match flt {
                SketchTransformFault::EmptyLayer => SketchTransform2D::uniform_scale(2.0),
                SketchTransformFault::InvalidZeroScale => {
                    SketchTransform2D::default().with_scale_xy(0.0, 1.0)
                }
                SketchTransformFault::ConflictingFitDimensions => SketchTransform2D {
                    fit_width_mm: Some(50.0),
                    fit_height_mm: Some(50.0),
                    ..SketchTransform2D::default()
                },
                SketchTransformFault::InvalidFitDimension => SketchTransform2D::fit_width(-10.0),
                SketchTransformFault::ZeroExtentForFit => SketchTransform2D::fit_height(25.0),
                SketchTransformFault::UnsupportedNonUniformScale => {
                    SketchTransform2D::default().with_scale_xy(1.5, 2.5)
                }
            }
        } else {
            SketchTransform2D::default()
        };

        match sk.transform_entities(&xf, None) {
            Ok(_) => {
                let after_bb = sk.bounding_box_2d();
                let after_w = after_bb.map_or(0.0, |b| b.size().x);
                let after_h = after_bb.map_or(0.0, |b| b.size().y);
                let after_c = after_bb.map_or(DVec2::ZERO, |b| b.center());
                Ok(SketchExtendedObs {
                    ok: true,
                    error_kind: None,
                    before_width_mm: before_w,
                    before_height_mm: before_h,
                    after_width_mm: after_w,
                    after_height_mm: after_h,
                    after_center_xy: [after_c.x, after_c.y],
                    entity_count: sk.entities.len(),
                    region_count: sk.regions.len(),
                    arc_count: 0,
                    available_layers: Vec::new(),
                    unit_scale_to_mm: 1.0,
                    duplicate_removed_count: 0,
                    open_chain_count: 0,
                })
            }
            Err(err) => Ok(SketchExtendedObs {
                ok: false,
                error_kind: Some(sketch_error_slug(&err).to_string()),
                before_width_mm: before_w,
                before_height_mm: before_h,
                after_width_mm: 0.0,
                after_height_mm: 0.0,
                after_center_xy: [0.0, 0.0],
                entity_count: sk.entities.len(),
                region_count: sk.regions.len(),
                arc_count: 0,
                available_layers: Vec::new(),
                unit_scale_to_mm: 1.0,
                duplicate_removed_count: 0,
                open_chain_count: 0,
            }),
        }
    }

    pub(super) fn tier3_cad_topology_or_measure_impl(
        &mut self,
        rich_shape: Option<StepRichTopologyShape>,
        measure_pair: Option<CadExtendedMeasurePair>,
        measure_fault: Option<CadMeasureFaultKind>,
        transform_mode: Option<CadModelTransformMode>,
    ) -> Result<CadExtendedObs, StepError> {
        if let Some(shape) = rich_shape {
            let doc = match shape {
                StepRichTopologyShape::MultiHoleConcavePlate => {
                    let step = build_parametric_plate_step(
                        "multi_hole_plate.step",
                        [90.0, 60.0, 12.0],
                        0.0,
                        &[
                            (15.0, 15.0, 3.0),
                            (45.0, 15.0, 3.0),
                            (75.0, 15.0, 3.0),
                            (15.0, 45.0, 3.0),
                            (45.0, 45.0, 3.0),
                            (75.0, 45.0, 3.0),
                        ],
                        &[],
                        false,
                    )
                    .map_err(|e| StepError::Execution(format!("multi-hole STEP: {e}")))?;
                    load_step_for_cad_obs(&step, "multi_hole_plate.step")?
                }
                StepRichTopologyShape::SphericalFaceSolid => {
                    let step = sample_reach_measure_bosses_step()
                        .map_err(|e| StepError::Execution(format!("boss STEP: {e}")))?;
                    load_step_for_cad_obs(&step, "bosses_solid.step")?
                }
                StepRichTopologyShape::CoaxialSteppedBore => {
                    let step = build_parametric_plate_step(
                        "coaxial_bore.step",
                        [60.0, 60.0, 16.0],
                        0.0,
                        &[],
                        &[(30.0, 30.0, 8.0, 4.0, 6.0)],
                        false,
                    )
                    .map_err(|e| StepError::Execution(format!("coaxial STEP: {e}")))?;
                    load_step_for_cad_obs(&step, "coaxial_bore.step")?
                }
            };
            let insp = inspect_cad_document(&doc, true, None)
                .map_err(|e| StepError::Execution(format!("inspect_cad_document: {e:?}")))?;
            return Ok(cad_obs_from_inspect(&insp));
        }

        if let Some(pair) = measure_pair {
            let step = sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("plate STEP: {e}")))?;
            let doc = load_step_for_cad_obs(&step, "measure_plate.step")?;
            let topo = TopologyGraph::build(&doc);
            let frame = RigidFrame3::IDENTITY;
            let planar_id = doc
                .faces
                .iter()
                .find(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
                .map(|f| f.id.0)
                .ok_or_else(|| StepError::Execution("no planar face".to_string()))?;
            let cyl_id = doc
                .faces
                .iter()
                .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
                .map(|f| f.id.0)
                .ok_or_else(|| StepError::Execution("no cylindrical face".to_string()))?;
            let edge_a = doc
                .edges
                .first()
                .map(|e| e.id.0)
                .ok_or_else(|| StepError::Execution("no edge 0".to_string()))?;
            let edge_b = doc
                .edges
                .iter()
                .find(|e| e.id.0 != edge_a)
                .map(|e| e.id.0)
                .unwrap_or(edge_a);

            let (ta, tb) = match pair {
                CadExtendedMeasurePair::SkewCylinders => {
                    let c1 = chip_cad::MeasureSnapTarget::BRepCylindricalFace {
                        face_id: FaceId(cyl_id),
                        axis_origin_wcs: DVec3::new(0.0, 0.0, 0.0),
                        axis_dir_wcs: DVec3::Z,
                        diameter_mm: 8.0,
                        depth_mm: 10.0,
                        is_internal: true,
                        top_z_wcs: 0.0,
                        bottom_z_wcs: -10.0,
                    };
                    let c2 = chip_cad::MeasureSnapTarget::BRepCylindricalFace {
                        face_id: FaceId(cyl_id + 100),
                        axis_origin_wcs: DVec3::new(10.0, 0.0, 5.0),
                        axis_dir_wcs: DVec3::X,
                        diameter_mm: 6.0,
                        depth_mm: 10.0,
                        is_internal: true,
                        top_z_wcs: 8.0,
                        bottom_z_wcs: 2.0,
                    };
                    (c1, c2)
                }
                CadExtendedMeasurePair::FaceToAxis => (
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::PlanarFace { face_id: planar_id },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::CylindricalFace { face_id: cyl_id },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                ),
                CadExtendedMeasurePair::FaceToEdge => (
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::PlanarFace { face_id: planar_id },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::Edge { edge_id: edge_a },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                ),
                CadExtendedMeasurePair::EdgeToEdge => (
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::Edge { edge_id: edge_a },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::Edge { edge_id: edge_b },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                ),
                CadExtendedMeasurePair::SketchPoint => (
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::SketchPoint {
                            sketch_id: "sk1".to_string(),
                            point_wcs: [0.0, 0.0, 0.0],
                        },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                    resolve_cad_measure_target(
                        &doc,
                        &topo,
                        &frame,
                        &CadMeasureTargetSpec::SketchCircle {
                            sketch_id: "sk1".to_string(),
                            center_wcs: [15.0, 20.0, 0.0],
                            diameter_mm: 8.0,
                        },
                    )
                    .map_err(|e| StepError::Execution(e.to_string()))?,
                ),
            };
            let rep = build_cad_measurement_report(ta, Some(tb));
            let summary_in = rep.result.format_copy_text(DisplayUnit::Inch);
            let _ = EdgeId(edge_a);
            return Ok(CadExtendedObs {
                ok: true,
                error_kind: None,
                extent_mm: [0.0; 3],
                face_count: 0,
                planar_face_count: 0,
                cylindrical_face_count: 0,
                spherical_face_count: 0,
                coaxial_group_size: 0,
                horizontal_bore_count: 0,
                horizontal_bore_diameter_mm: 0.0,
                primary_value_mm: rep.primary_value_mm.or(rep.distance_3d_mm),
                summary_mm: rep.summary_mm,
                summary_in,
            });
        }

        if let Some(fault) = measure_fault {
            let step = sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("plate STEP: {e}")))?;
            let doc = load_step_for_cad_obs(&step, "fault_plate.step")?;
            let topo = TopologyGraph::build(&doc);
            let frame = RigidFrame3::IDENTITY;
            let planar_id = doc
                .faces
                .iter()
                .find(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
                .map(|f| f.id.0)
                .unwrap_or(0);
            let cyl_id = doc
                .faces
                .iter()
                .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
                .map(|f| f.id.0)
                .unwrap_or(0);

            let spec = match fault {
                CadMeasureFaultKind::FaceNotFound => {
                    CadMeasureTargetSpec::Face { face_id: 999_999 }
                }
                CadMeasureFaultKind::FaceNotPlanar => {
                    CadMeasureTargetSpec::PlanarFace { face_id: cyl_id }
                }
                CadMeasureFaultKind::FaceNotCylindrical => {
                    CadMeasureTargetSpec::CylindricalFace { face_id: planar_id }
                }
                CadMeasureFaultKind::EdgeNotFound => {
                    CadMeasureTargetSpec::Edge { edge_id: 999_999 }
                }
                CadMeasureFaultKind::VertexOutOfRange => CadMeasureTargetSpec::Vertex {
                    vertex_idx: topo.vertices_mm.len() + 42,
                },
                CadMeasureFaultKind::UnresolvedSketchTarget => CadMeasureTargetSpec::SketchEntity {
                    sketch_id: "sk_unresolved".to_string(),
                    entity_idx: 0,
                },
            };
            let err_slug = match resolve_cad_measure_target(&doc, &topo, &frame, &spec) {
                Ok(_) => None,
                Err(e) => Some(measure_error_slug(&e).to_string()),
            };
            return Ok(CadExtendedObs {
                ok: err_slug.is_none(),
                error_kind: err_slug,
                extent_mm: [0.0; 3],
                face_count: 0,
                planar_face_count: 0,
                cylindrical_face_count: 0,
                spherical_face_count: 0,
                coaxial_group_size: 0,
                horizontal_bore_count: 0,
                horizontal_bore_diameter_mm: 0.0,
                primary_value_mm: None,
                summary_mm: String::new(),
                summary_in: String::new(),
            });
        }

        if let Some(xf_mode) = transform_mode {
            let step = build_parametric_plate_step(
                "xf_plate.step",
                [60.0, 30.0, 10.0],
                0.0,
                &[],
                &[],
                false,
            )
            .map_err(|e| StepError::Execution(format!("xf plate STEP: {e}")))?;
            let doc = load_step_for_cad_obs(&step, "xf_plate.step")?;
            let base_insp = inspect_cad_document(&doc, false, None)
                .map_err(|e| StepError::Execution(format!("base inspect: {e:?}")))?;
            let aabb = Aabb3 {
                min: DVec3::from_array(base_insp.aabb_min_mm),
                max: DVec3::from_array(base_insp.aabb_max_mm),
            };
            let base_xf = ModelTransform::default();
            let xf = match xf_mode {
                CadModelTransformMode::LayFlatToNegZ => {
                    base_xf.laid_flat_normal_to_neg_z(DVec3::X, aabb.center())
                }
                CadModelTransformMode::AlignEdgeToX => base_xf
                    .aligned_edge_to_axis(DVec3::Y, DVec3::X, aabb.center())
                    .map_err(|e| StepError::Execution(format!("align edge: {e}")))?,
                CadModelTransformMode::FitAxisLength => {
                    base_xf.scaled_uniformly_to_fit_axis(aabb, 0, 120.0)
                }
                CadModelTransformMode::MirrorXAxis => {
                    let mut m = base_xf;
                    m.mirror_x = true;
                    m
                }
                CadModelTransformMode::InvalidZeroScale => ModelTransform {
                    scale: [0.0, 1.0, 1.0],
                    ..ModelTransform::default()
                },
            };
            if let Err(err) = xf.validate() {
                return Ok(CadExtendedObs {
                    ok: false,
                    error_kind: Some("invalid-zero-scale".to_string()),
                    extent_mm: [0.0; 3],
                    face_count: 0,
                    planar_face_count: 0,
                    cylindrical_face_count: 0,
                    spherical_face_count: 0,
                    coaxial_group_size: 0,
                    horizontal_bore_count: 0,
                    horizontal_bore_diameter_mm: 0.0,
                    primary_value_mm: None,
                    summary_mm: err.to_string(),
                    summary_in: String::new(),
                });
            }
            let transformed = doc.transformed(&xf);
            let insp = inspect_cad_document(&transformed, false, None)
                .map_err(|e| StepError::Execution(format!("transformed inspect: {e:?}")))?;
            return Ok(cad_obs_from_inspect(&insp));
        }

        Err(StepError::MissingState(
            "tier3_cad_topology_or_measure requires a mode".to_string(),
        ))
    }
}
