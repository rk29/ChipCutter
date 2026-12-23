//! Negative assertion unit tests for Milestone `p45-m2` (`chip-mesh-io`, `chip-math`,
//! `chip-gcode`, and `chip-sketch` honest BDD verifiers).
//!
//! Every test proves that a new or modified `Then` helper deterministically rejects defective,
//! missing, or inverted domain state with [`StepError::Assertion`].

use std::collections::BTreeMap;

use chip_cad::{
    BodyId, CadDocument, CadError, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind,
    TriangleMeshBody,
};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_math::{
    Aabb3, ArcPolyline2D, ArcSegment2D, DVec2, DVec3, ExprError, METERS_PER_FOOT, MM_PER_INCH,
};
use chip_project::BackplotStockSource;
use chip_sketch::{SketchPickHit, SketchSnapResult, SnapKind};

use crate::{
    driver::{BackplotParseDiagObs, BackplotRunObservation},
    registry::StepError,
    steps::{
        cad::mesh_edge_cases_p45::{
            verify_mesh_error_fixture_rejected, verify_mirrored_3mf_outward_orientation,
            verify_obj_unit_comment_relative_bounds, verify_stl_disambiguation_bounds,
        },
        gui::formula_functions_p45::{
            FormulaDiagnosticRecord, FormulaErrorKind, FormulaEvalRecord,
            ImperialReadoutObservation, verify_formula_eval_records,
            verify_imperial_display_readouts, verify_invalid_math_diagnostics,
        },
        params::{
            HersheyFontChoice, MeshErrorFixture, SketchPickEntityKind, SketchSnapTarget,
            VectorErrorFixture,
        },
        simulation::backplot_extended::{
            verify_fusion_inch_and_cylindrical_headers, verify_g98_vs_g99_retract_planes,
            verify_hazardous_controller_codes, verify_incremental_and_g93_rotary,
            verify_invalid_r_arc_diagnostics, verify_r_mode_minor_major_arc_sweep,
        },
        sketches_hershey_snap_p45::{
            HersheyFontObservation, MirroredMultilineObservation, SketchPickObservation,
            SketchSnapObservation, verify_all_hershey_fonts_open_strokes,
            verify_mirrored_multiline_hershey, verify_sketch_pick_observations,
            verify_sketch_snap_observations, verify_vector_error_fixture_rejected,
        },
    },
};

fn assert_assertion_err(res: Result<(), StepError>, label: &str) {
    assert!(
        matches!(res, Err(StepError::Assertion(_))),
        "expected StepError::Assertion for `{label}`, got {res:?}"
    );
}

fn synthetic_mesh_doc(
    format: MeshFormat,
    unit: MeshUnitKind,
    size: [f64; 3],
    invert_normals: bool,
) -> CadDocument {
    let [sx, sy, sz] = size;
    let verts = vec![
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(sx, 0.0, 0.0),
        DVec3::new(sx, sy, 0.0),
        DVec3::new(0.0, sy, 0.0),
        DVec3::new(0.0, 0.0, sz),
        DVec3::new(sx, 0.0, sz),
        DVec3::new(sx, sy, sz),
        DVec3::new(0.0, sy, sz),
    ];
    let raw_idx: [[u32; 3]; 12] = [
        [0, 3, 2],
        [0, 2, 1],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [3, 7, 6],
        [3, 6, 2],
        [0, 4, 7],
        [0, 7, 3],
        [1, 2, 6],
        [1, 6, 5],
    ];
    let triangles = raw_idx
        .into_iter()
        .map(|mut idx| {
            if invert_normals {
                idx.swap(1, 2);
            }
            let v0 = verts[idx[0] as usize];
            let v1 = verts[idx[1] as usize];
            let v2 = verts[idx[2] as usize];
            let normal = (v1 - v0).cross(v2 - v0).normalize_or_zero();
            MeshTriangle {
                indices: idx,
                normal,
                aabb: Aabb3::new(v0.min(v1).min(v2), v0.max(v1).max(v2)),
            }
        })
        .collect();
    let aabb = Aabb3::new(DVec3::ZERO, DVec3::new(sx, sy, sz));
    let mut doc = CadDocument::empty();
    doc.aabb_mm = aabb;
    doc.meshes.push(TriangleMeshBody {
        id: BodyId(0),
        name: "synthetic".to_string(),
        format,
        detected_unit: Some(unit),
        applied_unit: unit,
        vertices_mm: verts,
        triangles,
        aabb_mm: aabb,
        diagnostics: MeshDiagnostics {
            raw_triangle_count: 12,
            valid_triangle_count: 12,
            degenerate_triangles_removed: 0,
            welded_vertex_count: 8,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: if invert_normals {
                -(sx * sy * sz)
            } else {
                sx * sy * sz
            },
        },
    });
    doc
}

fn base_backplot_obs() -> BackplotRunObservation {
    BackplotRunObservation {
        label: "neg".to_string(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 12,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::HeaderComment,
        stock_kind: "box".to_string(),
        stock_size_mm: [100.0, 60.0, 20.0],
        stock_rotary_axis: None,
        header_tool_numbers: vec![1],
        header_tool_diameters_mm: BTreeMap::from([(1, 6.0)]),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: None,
        header_safe_retract_z_mm: None,
        resolved_tools: BTreeMap::new(),
        resolved_tool_details: BTreeMap::new(),
        total_time_sec: 10.0,
        cutting_distance_mm: 100.0,
        rapid_distance_mm: 50.0,
        removed_volume_mm3: 500.0,
        critical_error_count: 0,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    }
}

// ── 1. Mesh IO Negative Tests (`chip-mesh-io`) ───────────────────────────────────────────────────

#[test]
fn neg_stl_disambiguation_rejects_swapped_format_or_wrong_bounds() {
    let ascii = synthetic_mesh_doc(
        MeshFormat::StlAscii,
        MeshUnitKind::Millimeter,
        [20.0, 15.0, 10.0],
        false,
    );
    let binary = synthetic_mesh_doc(
        MeshFormat::StlBinary,
        MeshUnitKind::Millimeter,
        [30.0, 20.0, 12.0],
        false,
    );
    assert!(
        verify_stl_disambiguation_bounds(
            &ascii,
            [20.0, 15.0, 10.0],
            &binary,
            [30.0, 20.0, 12.0],
            0.02
        )
        .is_ok()
    );

    assert_assertion_err(
        verify_stl_disambiguation_bounds(
            &binary,
            [30.0, 20.0, 12.0],
            &binary,
            [30.0, 20.0, 12.0],
            0.02,
        ),
        "binary misclassified as ASCII STL",
    );
    assert_assertion_err(
        verify_stl_disambiguation_bounds(
            &ascii,
            [20.0, 15.0, 10.0],
            &ascii,
            [20.0, 15.0, 10.0],
            0.02,
        ),
        "ASCII misclassified as binary STL",
    );
    assert_assertion_err(
        verify_stl_disambiguation_bounds(
            &ascii,
            [25.0, 15.0, 10.0],
            &binary,
            [30.0, 20.0, 12.0],
            0.02,
        ),
        "mismatched ASCII STL bounds",
    );
}

#[test]
fn neg_obj_unit_comment_and_mirrored_3mf_reject_wrong_scale_and_inverted_normals() {
    let wrong_unit_obj = synthetic_mesh_doc(
        MeshFormat::Obj,
        MeshUnitKind::Millimeter,
        [50.8, 25.4, 12.7],
        false,
    );
    assert_assertion_err(
        verify_obj_unit_comment_relative_bounds(&wrong_unit_obj, [50.8, 25.4, 12.7], 0.02),
        "OBJ applied_unit != Inch",
    );

    let inverted_3mf = synthetic_mesh_doc(
        MeshFormat::ThreeMf,
        MeshUnitKind::Millimeter,
        [20.0, 15.0, 10.0],
        true,
    );
    assert_assertion_err(
        verify_mirrored_3mf_outward_orientation(&inverted_3mf, -1.0, DVec3::new(10.0, 7.5, 5.0)),
        "inverted mirrored 3MF triangle normals",
    );
}

#[test]
fn neg_mesh_error_fixtures_reject_silent_success_or_wrong_variant() {
    for fixture in [
        MeshErrorFixture::TruncatedBinaryStl,
        MeshErrorFixture::UnsafePath3mf,
        MeshErrorFixture::EmptyMeshFile,
        MeshErrorFixture::CorruptObjFaceIndex,
    ] {
        assert_assertion_err(
            verify_mesh_error_fixture_rejected(fixture, None),
            "silently accepted invalid mesh",
        );
    }
    assert_assertion_err(
        verify_mesh_error_fixture_rejected(
            MeshErrorFixture::UnsafePath3mf,
            Some(&CadError::EmptyInput),
        ),
        "wrong CadError variant for unsafe 3MF",
    );
    assert_assertion_err(
        verify_mesh_error_fixture_rejected(
            MeshErrorFixture::EmptyMeshFile,
            Some(&CadError::MeshParse {
                format: "STL",
                detail: "bad".into(),
            }),
        ),
        "wrong CadError variant for empty mesh",
    );
}

// ── 2. Math Formulas & Imperial Display Negative Tests (`chip-math`) ─────────────────────────────

#[test]
fn neg_formula_eval_and_diagnostics_reject_mismatch_and_corrupted_state() {
    let bad_eval = vec![FormulaEvalRecord {
        label: "trig".into(),
        formula: "sin(30 deg) * 10 mm".into(),
        actual_mm: 8.0,
        expected_mm: 5.0,
    }];
    assert_assertion_err(
        verify_formula_eval_records(&bad_eval, 1, 1e-4),
        "mismatched formula result",
    );

    let wrong_err_kind = vec![FormulaDiagnosticRecord {
        label: "div0".into(),
        formula: "10 / 0".into(),
        expected_kind: FormulaErrorKind::DivisionByZero,
        actual_error: Some(ExprError::UnknownFunction { name: "x".into() }),
        preserved_value_mm: 10.0,
        expected_preserved_mm: 10.0,
    }];
    assert_assertion_err(
        verify_invalid_math_diagnostics(&wrong_err_kind, 1),
        "wrong ExprError variant",
    );

    let corrupted_val = vec![FormulaDiagnosticRecord {
        label: "div0".into(),
        formula: "10 / 0".into(),
        expected_kind: FormulaErrorKind::DivisionByZero,
        actual_error: Some(ExprError::DivisionByZero),
        preserved_value_mm: 0.0,
        expected_preserved_mm: 10.0,
    }];
    assert_assertion_err(
        verify_invalid_math_diagnostics(&corrupted_val, 1),
        "corrupted stored widget value",
    );
}

#[test]
fn neg_imperial_display_readouts_reject_metric_label_leakage() {
    let valid = ImperialReadoutObservation {
        raw_feed_mm_min: 1270.0,
        raw_surface_speed_m_min: 152.4,
        raw_chipload_mm_tooth: 0.0508,
        raw_area_mm2: 645.16,
        raw_length_mm: 25.4,
        raw_cycle_sec: 125.0,
        feed_ipm: 1270.0 / MM_PER_INCH,
        feed_roundtrip_mm_min: 1270.0,
        feed_label: "50.00 ipm".into(),
        surface_speed_sfm: 152.4 / METERS_PER_FOOT,
        surface_speed_roundtrip_m_min: 152.4,
        surface_speed_label: "500.0 SFM".into(),
        chipload_in_tooth: 0.0508 / MM_PER_INCH,
        chipload_roundtrip_mm: 0.0508,
        chipload_label: "0.0020 in/tooth".into(),
        area_in2: 1.0,
        area_roundtrip_mm2: 645.16,
        area_label: "1.000 in²".into(),
        length_label: "1.0000 in".into(),
        bare_number_label: "1".into(),
        cycle_hms_label: "00:02:05".into(),
    };
    assert!(verify_imperial_display_readouts(&valid).is_ok());

    let mut metric_feed = valid.clone();
    metric_feed.feed_label = "1270.00 mm/min".into();
    assert_assertion_err(
        verify_imperial_display_readouts(&metric_feed),
        "metric mm/min label in imperial feed readout",
    );

    let mut metric_sfm = valid.clone();
    metric_sfm.surface_speed_label = "152.4 m/min".into();
    assert_assertion_err(
        verify_imperial_display_readouts(&metric_sfm),
        "metric m/min label in imperial surface speed readout",
    );

    let mut metric_area = valid;
    metric_area.area_label = "645.16 mm²".into();
    assert_assertion_err(
        verify_imperial_display_readouts(&metric_area),
        "metric mm² label in imperial area readout",
    );
}

// ── 3. G-Code Backplot Negative Tests (`chip-gcode`) ─────────────────────────────────────────────

#[test]
fn neg_backplot_r_arcs_g91_headers_cycles_and_hazardous_codes_reject_defects() {
    let mut bad_sweep = base_backplot_obs();
    bad_sweep.cutting_distance_mm = 30.0;
    assert_assertion_err(
        verify_r_mode_minor_major_arc_sweep(&bad_sweep, 130.0, 1.5),
        "wrong R-mode arc sweep length",
    );

    let mut missing_full_arc = base_backplot_obs();
    missing_full_arc.passed = false;
    missing_full_arc
        .parse_diagnostics
        .push(BackplotParseDiagObs {
            line: 6,
            severity: ParseSeverity::Error,
            kind: ParseDiagnosticKind::MalformedArc,
            code: Some("G2".into()),
            message: "radius smaller than half chord length".into(),
            raw_line: "G2 X100 Y0 R10".into(),
        });
    assert_assertion_err(
        verify_invalid_r_arc_diagnostics(&missing_full_arc, 6, 7, &[6, 7]),
        "suppressed full-circle R-mode arc diagnostic",
    );

    let mut bad_rotary = base_backplot_obs();
    bad_rotary.detected_rotary_axis = None;
    assert_assertion_err(
        verify_incremental_and_g93_rotary(&bad_rotary, 20.0, 4.0),
        "missing rotary axis on G91/G93 program",
    );

    let mut bad_fusion = base_backplot_obs();
    bad_fusion.initial_units = UnitsFallback::Millimeters;
    let cyl = base_backplot_obs();
    assert_assertion_err(
        verify_fusion_inch_and_cylindrical_headers(
            &bad_fusion,
            [101.6, 50.8, 12.7],
            &[(1, 6.35)],
            &cyl,
            40.0,
            80.0,
        ),
        "non-inch Fusion header or non-cylinder rotary stock",
    );

    let g98 = base_backplot_obs();
    let g99_same = base_backplot_obs();
    assert_assertion_err(
        verify_g98_vs_g99_retract_planes(&g98, &g99_same),
        "equal G98 and G99 rapid travel (swapped/ignored retract plane)",
    );

    let mut missing_hazard = base_backplot_obs();
    missing_hazard.passed = false;
    missing_hazard.parse_diagnostics.push(BackplotParseDiagObs {
        line: 2,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::UnsupportedCode,
        code: Some("G68".into()),
        message: "G68 unsupported".into(),
        raw_line: "G68".into(),
    });
    assert_assertion_err(
        verify_hazardous_controller_codes(&missing_hazard, &[(2, "G68"), (13, "M99")]),
        "suppressed hazardous M99 warning",
    );
}

// ── 4. Sketch Hershey, Snap, Pick, & Vector Rejection Negative Tests (`chip-sketch`) ─────────────

#[test]
fn neg_hershey_snap_pick_and_vector_errors_reject_defects() {
    let empty_hershey = BTreeMap::new();
    assert_assertion_err(
        verify_all_hershey_fonts_open_strokes(&empty_hershey),
        "missing Hershey font observations",
    );

    let open_line = ArcPolyline2D {
        segments: vec![ArcSegment2D::Line {
            start: DVec2::new(0.0, 0.0),
            end: DVec2::new(10.0, 10.0),
        }],
        closed: false,
    };
    let mut non_empty_regions = BTreeMap::new();
    for f in [
        HersheyFontChoice::SimplexSans,
        HersheyFontChoice::DuplexRoman,
        HersheyFontChoice::Monospace,
        HersheyFontChoice::Script,
    ] {
        non_empty_regions.insert(
            f,
            HersheyFontObservation {
                font: f,
                cap_height_mm: 10.0,
                strokes: vec![open_line.clone(); 90],
                region_count: 1,
            },
        );
    }
    assert_assertion_err(
        verify_all_hershey_fonts_open_strokes(&non_empty_regions),
        "Hershey font unexpectedly produced filled outline regions",
    );

    // Unmirrored single-line strokes must fail mirrored multi-line check.
    let bad_mirror = MirroredMultilineObservation {
        cap_height_mm: 10.0,
        line_spacing_factor: 1.35,
        mirrored_strokes: vec![open_line.clone()],
        unmirrored_reference_strokes: vec![open_line],
    };
    assert_assertion_err(
        verify_mirrored_multiline_hershey(&bad_mirror),
        "unmirrored single-line strokes",
    );

    let wrong_snap = vec![SketchSnapObservation {
        target: SketchSnapTarget::Center,
        expected_point: DVec2::new(50.0, 50.0),
        expected_kind: SnapKind::Center,
        result: SketchSnapResult {
            point_xy: DVec2::new(50.0, 50.0),
            kind: Some(SnapKind::Grid),
            distance_mm: 0.0,
        },
    }];
    assert_assertion_err(
        verify_sketch_snap_observations(&wrong_snap, 1, 1e-4),
        "mismatched SnapKind",
    );

    let wrong_pick = vec![SketchPickObservation {
        entity_kind: SketchPickEntityKind::Circle,
        expected_entity_id: "ent_pick_circle".into(),
        hit: Some(SketchPickHit::Entity {
            sketch_id: "sk_pick_1".into(),
            entity_id: "ent_pick_line".into(),
            distance_mm: 0.1,
        }),
        region_hit: None,
    }];
    assert_assertion_err(
        verify_sketch_pick_observations(&wrong_pick, 1),
        "wrong picked sketch entity_id",
    );

    assert_assertion_err(
        verify_vector_error_fixture_rejected(VectorErrorFixture::EmptyDxfFile, None),
        "silently accepted empty DXF",
    );
    assert_assertion_err(
        verify_vector_error_fixture_rejected(VectorErrorFixture::MalformedSvgXml, Some("   ")),
        "blank malformed SVG error message",
    );
}
