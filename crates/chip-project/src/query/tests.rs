//! Exhaustive positive, negative, and serde round-trip unit tests for all 10 `ProjectQuery`
//! and `QueryOutcome` variants on `ProjectSession::query`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::{CadKernel, CadMeasureTargetSpec, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlatePin, FixturePlatePreset, GeometrySelectionItem,
    GridCoord, MotionRole, Operation, OperationKind, PinWcsZDatum, RotaryAxisKind, RotaryDriveMode,
    StockAxis, StockConfig, ToolpathBuilder, VisePreset, WcsOriginMode,
};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::{Aabb3, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, ParamLength};
use chip_sim::{
    ActiveSimBackendInfo, HeightfieldStock, SetupSimulationResult, SimEngineKind, SimResolution,
    SimTimingBreakdown, SimulatedStock, SimulationTimeline, StockCaliperProbe, StockShapeSpec,
};
use chip_sketch::{PointPatternSpec, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterProfileZone, ToolLibrary};
use serde::{Deserialize, Serialize};

use crate::{
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryError, QueryOutcome,
    SetupSimOverrideRequest,
    commands::workholding_helpers::{add_parallels_fixture_in_setup, add_vise_preset_in_setup},
};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct QWrap {
    q: ProjectQuery,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct OWrap {
    o: QueryOutcome,
}

fn roundtrip_query_and_outcome(
    session: &ProjectSession,
    query: ProjectQuery,
    ctx: &QueryContext<'_>,
) -> QueryOutcome {
    let q_toml = toml::to_string(&QWrap { q: query.clone() }).unwrap();
    assert_eq!(toml::from_str::<QWrap>(&q_toml).unwrap().q, query);
    let outcome = session.query(query, ctx).unwrap();
    let o_toml = toml::to_string(&OWrap { o: outcome.clone() }).unwrap();
    assert_eq!(toml::from_str::<OWrap>(&o_toml).unwrap().o, outcome);
    outcome
}

struct FixtureWorld {
    session: ProjectSession,
    cad_doc: chip_cad::CadDocument,
    direct_tps: BTreeMap<String, Arc<chip_cam::GeneratedToolpath>>,
    sim_map: BTreeMap<String, SetupSimulationResult>,
    lib: ToolLibrary,
}

fn build_fixture_world() -> FixtureWorld {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    let lib = ToolLibrary::default();
    let mut doc = ProjectDocument::new("Query Boundary Test");
    let tool = lib.tools[0].clone();
    doc.ensure_tool_embedded(&tool);

    // Add a sketch with a bolt circle & two circles
    let mut sk = SketchLayer::new("sk_1", "Layout Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "bc_1".into(),
        name: "Bolt Circle".into(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            bolt_circle_diameter: ParamLength::from_mm(32.0),
            hole_diameter: ParamLength::from_mm(6.0),
            count: 4,
            start_angle_deg: 0.0,
        }),
    });
    sk.entities.push(SketchEntityEntry {
        id: "c_a".into(),
        name: "Circle A".into(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(6.0),
        ),
    });
    sk.entities.push(SketchEntityEntry {
        id: "c_b".into(),
        name: "Circle B".into(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(25.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(6.0),
        ),
    });
    doc.sketches.push(sk);

    // Add vise & parallels fixtures on setup 0
    add_vise_preset_in_setup(
        &mut doc,
        0,
        VisePreset::Generic,
        chip_cam::InceptionJawMode::Serrated,
    );
    add_parallels_fixture_in_setup(
        &mut doc,
        0,
        chip_cam::ParallelsSpec::from_preset(chip_cam::ParallelsPreset::Thin3mm),
    );

    // Add one pocket operation with a deterministic toolpath
    let mut op = Operation::new("op_1", "Pocket 1", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    doc.setups[0].operations.push(op);

    let mut b = ToolpathBuilder::new("op_1");
    b.rapid_to(DVec3::new(0.0, 0.0, 15.0));
    b.rapid_to(DVec3::new(10.0, 10.0, 2.0));
    b.arc_xy_to(chip_cam::XyArcMove {
        end_wcs: DVec3::new(10.0, 10.0, -2.0),
        center_xy: DVec2::new(8.0, 10.0),
        radius_mm: 2.0,
        ccw: true,
        turns: 1,
        feed_mm_min: 600.0,
        role: MotionRole::Ramp,
    });
    b.linear_to(DVec3::new(20.0, 10.0, -2.0), 1000.0, MotionRole::Cut);
    b.linear_to(DVec3::new(20.0, 20.0, -2.0), 1000.0, MotionRole::Cut);
    b.linear_to(DVec3::new(10.0, 20.0, -2.0), 1000.0, MotionRole::Cut);
    b.linear_to(DVec3::new(10.0, 10.0, -2.0), 1000.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(10.0, 10.0, 15.0));
    let tp = b.finish();

    let mut direct_tps = BTreeMap::new();
    direct_tps.insert("op_1".to_string(), Arc::new(tp));

    // Build a deterministic Heightfield simulation result
    let aabb = Aabb3::new(DVec3::new(-40.0, -30.0, -20.0), DVec3::new(40.0, 30.0, 0.0));
    let mut hf = HeightfieldStock::from_stock_spec(
        &StockShapeSpec::Box { aabb_wcs: aabb },
        SimResolution::Standard,
    )
    .unwrap();
    // Cut center pocket to Z = -3.0 mm
    for j in 0..hf.ny {
        let y = hf.origin_wcs.y + (j as f64 + 0.5) * hf.dy_mm;
        if !(-10.0..=10.0).contains(&y) {
            continue;
        }
        for i in 0..hf.nx {
            let x = hf.origin_wcs.x + (i as f64 + 0.5) * hf.dx_mm;
            if !(-10.0..=10.0).contains(&x) {
                continue;
            }
            hf.z_stock[j * hf.nx + i] = (-3.0 - hf.origin_wcs.z) as f32;
        }
    }
    let rem_vol = hf.compute_volume_mm3();
    let init_vol = 80.0 * 60.0 * 20.0;
    let sim_res = SetupSimulationResult {
        engine: SimEngineKind::Heightmap,
        resolution: SimResolution::Standard,
        active_backend: ActiveSimBackendInfo::default(),
        timing: SimTimingBreakdown::default(),
        timeline: SimulationTimeline {
            total_time_sec: 42.5,
            total_cutting_time_sec: 35.0,
            total_rapid_time_sec: 7.5,
            ..SimulationTimeline::default()
        },
        initial_stock_volume_mm3: init_vol,
        remaining_stock_volume_mm3: rem_vol,
        removed_volume_mm3: (init_vol - rem_vol).max(0.0),
        final_stock: SimulatedStock::Heightfield(hf),
        target_tridexel_stock: None,
        checkpoints: Vec::new(),
        operation_profiles: Vec::new(),
        diagnostics: Vec::new(),
        error_report: None,
        surface_finish_report: None,
        carried_over_from_setup: None,
    };
    let mut sim_map = BTreeMap::new();
    sim_map.insert("setup_1".to_string(), sim_res);

    FixtureWorld {
        session: ProjectSession::new(doc),
        cad_doc,
        direct_tps,
        sim_map,
        lib,
    }
}

#[test]
fn all_ten_project_queries_happy_path_and_serde_roundtrip() {
    let FixtureWorld {
        session,
        cad_doc,
        direct_tps,
        sim_map,
        lib,
    } = build_fixture_world();
    let ctx = QueryContext::empty()
        .with_primary_cad(&cad_doc)
        .with_direct_toolpaths(&direct_tps)
        .with_sim_results(&sim_map)
        .with_tool_library(&lib);

    let planar_fid = cad_doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
        .unwrap()
        .id
        .0;
    let tool_id = session.doc().tools[0].id.0.clone();

    // 1. InspectCadModel
    let out1 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::InspectCadModel {
            model_key: None,
            include_topology: true,
            expansion_seed_face: Some(planar_fid),
        },
        &ctx,
    );
    assert!(matches!(out1, QueryOutcome::CadModelInspection(r) if r.planar_face_count >= 6));

    // 2. MeasureCad (single planar face + pair vertex-to-vertex)
    let out2 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::MeasureCad {
            setup_idx: Some(0),
            target_a: CadMeasureTargetSpec::PlanarFace {
                face_id: planar_fid,
            },
            target_b: None,
        },
        &ctx,
    );
    assert!(matches!(out2, QueryOutcome::CadMeasurement(r) if r.suggested_bottom_z_wcs.is_some()));

    let out2_pair = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::MeasureCad {
            setup_idx: Some(0),
            target_a: CadMeasureTargetSpec::Vertex { vertex_idx: 0 },
            target_b: Some(CadMeasureTargetSpec::Vertex { vertex_idx: 1 }),
        },
        &ctx,
    );
    assert!(matches!(out2_pair, QueryOutcome::CadMeasurement(r) if r.distance_3d_mm.is_some()));

    // 3. InspectSetup
    let out3 =
        roundtrip_query_and_outcome(&session, ProjectQuery::InspectSetup { setup_idx: 0 }, &ctx);
    assert!(
        matches!(out3, QueryOutcome::SetupInspection(r) if r.clearance_z_wcs > r.retract_z_wcs)
    );

    // 4. InspectToolpathSummary
    let out4 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::InspectToolpathSummary {
            setup_idx: 0,
            op_idx: Some(0),
        },
        &ctx,
    );
    assert!(matches!(out4, QueryOutcome::ToolpathSummary(r) if r.operations.len() == 1));

    // 5. InspectToolpath
    let out5 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::InspectToolpath {
            setup_idx: 0,
            op_idx: 0,
            include_clearances: true,
        },
        &ctx,
    );
    assert!(matches!(out5, QueryOutcome::ToolpathInspection(r) if r.distinct_z_level_count == 1));

    // 6. QuerySimulationMetrics
    let out6 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::QuerySimulationMetrics {
            setup_idx: Some(0),
            include_multi_setup: true,
            include_surface_finish: true,
        },
        &ctx,
    );
    assert!(
        matches!(out6, QueryOutcome::SimulationMetrics(r) if r.removed_volume_mm3 > 0.0 && r.multi_setup.is_some())
    );

    // 7. ProbeSimulatedStock (Point + Ray)
    let out7_pt = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::ProbeSimulatedStock {
            setup_idx: 0,
            probe: StockCaliperProbe::Point {
                point_wcs: [0.0, 0.0, 0.0],
            },
        },
        &ctx,
    );
    assert!(matches!(
        out7_pt,
        QueryOutcome::StockCaliper(chip_sim::StockCaliperReport::Point(p))
            if (p.cut_depth_mm.unwrap() - 3.0).abs() < 0.2
    ));

    let out7_ray = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::ProbeSimulatedStock {
            setup_idx: 0,
            probe: StockCaliperProbe::Ray {
                origin_wcs: [0.0, 0.0, 5.0],
                dir_wcs: [0.0, 0.0, -1.0],
            },
        },
        &ctx,
    );
    assert!(matches!(
        out7_ray,
        QueryOutcome::StockCaliper(chip_sim::StockCaliperReport::Ray(r)) if r.hit && r.span_count == 1
    ));

    // 8. MeasureSetupClearances
    let out8 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::MeasureSetupClearances { setup_idx: 0 },
        &ctx,
    );
    assert!(matches!(
        out8,
        QueryOutcome::SetupClearances(r)
            if !r.vise_readouts.is_empty() && !r.parallels_readouts.is_empty()
    ));

    // 9. InspectSketch
    let out9 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::InspectSketch {
            sketch_id: "sk_1".into(),
            measure_pair: Some((1, 2)),
            setup_idx: Some(0),
        },
        &ctx,
    );
    assert!(matches!(
        out9,
        QueryOutcome::SketchInspection(r)
            if (r.pair_distance.as_ref().unwrap().center_distance_mm - 25.0).abs() < 1e-5
                && r.resolved_plane_wcs.is_some()
    ));

    // 10. InspectToolProfile
    let out10 = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::InspectToolProfile {
            tool_id,
            probe_dz_mm: vec![0.0, 5.0, 100.0],
        },
        &ctx,
    );
    assert!(matches!(
        out10,
        QueryOutcome::ToolProfile(r)
            if r.probes.len() == 3 && r.probes[2].zone == CutterProfileZone::Holder
    ));
}

#[test]
fn query_error_paths_return_exact_typed_errors_and_codes() {
    let FixtureWorld {
        session,
        cad_doc,
        lib,
        ..
    } = build_fixture_world();
    let empty_ctx = QueryContext::empty()
        .with_primary_cad(&cad_doc)
        .with_tool_library(&lib);

    // Out-of-range setup index
    let err = session
        .query(ProjectQuery::InspectSetup { setup_idx: 9 }, &empty_ctx)
        .unwrap_err();
    assert_eq!(err.error_code(), "out-of-range-setup-index");

    // Out-of-range operation index
    let err = session
        .query(
            ProjectQuery::InspectToolpath {
                setup_idx: 0,
                op_idx: 9,
                include_clearances: false,
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "out-of-range-operation-index");

    // Ungenerated operation
    let err = session
        .query(
            ProjectQuery::InspectToolpath {
                setup_idx: 0,
                op_idx: 0,
                include_clearances: false,
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "ungenerated-operation");

    // Unsimulated setup (metrics + caliper)
    let err = session
        .query(
            ProjectQuery::QuerySimulationMetrics {
                setup_idx: Some(0),
                include_multi_setup: false,
                include_surface_finish: false,
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "unsimulated-setup");

    // Zero-length ray (with sim result present)
    let sim_map = build_fixture_world().sim_map;
    let sim_ctx = empty_ctx.with_sim_results(&sim_map);
    let err = session
        .query(
            ProjectQuery::ProbeSimulatedStock {
                setup_idx: 0,
                probe: StockCaliperProbe::Ray {
                    origin_wcs: [0.0, 0.0, 0.0],
                    dir_wcs: [0.0, 0.0, 0.0],
                },
            },
            &sim_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "zero-length-ray");

    // Sketch not found
    let err = session
        .query(
            ProjectQuery::InspectSketch {
                sketch_id: "missing_sketch".into(),
                measure_pair: None,
                setup_idx: None,
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "sketch-not-found");

    // Unknown tool ID
    let err = session
        .query(
            ProjectQuery::InspectToolProfile {
                tool_id: "no_such_tool".into(),
                probe_dz_mm: vec![],
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "unknown-tool-id");

    // Negative axial height
    let tid = session.doc().tools[0].id.0.clone();
    let err = session
        .query(
            ProjectQuery::InspectToolProfile {
                tool_id: tid,
                probe_dz_mm: vec![-2.0],
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert!(matches!(err, QueryError::NegativeAxialHeight { .. }));
    assert_eq!(err.error_code(), "negative-axial-height");

    // Unknown face & unknown edge IDs
    let err = session
        .query(
            ProjectQuery::MeasureCad {
                setup_idx: Some(0),
                target_a: CadMeasureTargetSpec::Face { face_id: 999_999 },
                target_b: None,
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "unknown-face-id");

    let err = session
        .query(
            ProjectQuery::MeasureCad {
                setup_idx: Some(0),
                target_a: CadMeasureTargetSpec::Edge { edge_id: 999_999 },
                target_b: None,
            },
            &empty_ctx,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "unknown-edge-id");
}

#[test]
fn setup_rotary_chuck_bounds_fixture_plate_shift_and_legacy_serde_compat() {
    let FixtureWorld {
        session,
        cad_doc,
        direct_tps,
        lib,
        ..
    } = build_fixture_world();

    // 1. Rotary setup populates chuck_u_min, chuck_u_max, chuck_radius_mm and survives legacy
    //    deserialization when those additive fields are omitted.
    let mut rot_doc = session.doc().clone();
    rot_doc.setups[0].stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    rot_doc.setups[0].rotary.mode = RotaryDriveMode::Indexed3Plus1;
    rot_doc.setups[0].rotary.axis = RotaryAxisKind::XAxis;
    let rot_session = ProjectSession::new(rot_doc);
    let rot_ctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let rot_out = roundtrip_query_and_outcome(
        &rot_session,
        ProjectQuery::InspectSetup { setup_idx: 0 },
        &rot_ctx,
    );
    let QueryOutcome::SetupInspection(rot_report) = rot_out else {
        panic!("expected SetupInspection outcome");
    };
    assert!(rot_report.fixture_plate_wcs_shift_xy_mm.is_none());
    let rot_info = rot_report.rotary.as_ref().expect("rotary inspection");
    assert!(rot_info.chuck_u_max > rot_info.chuck_u_min);
    assert!(rot_info.chuck_radius_mm >= rot_info.stock_outer_radius_mm);

    // Strip the additive fields from serialized TOML to simulate a legacy payload
    let rot_toml = toml::to_string(rot_info).unwrap();
    let legacy_rot_toml: String = rot_toml
        .lines()
        .filter(|line| {
            !line.starts_with("chuck_u_min")
                && !line.starts_with("chuck_u_max")
                && !line.starts_with("chuck_radius_mm")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let decoded_legacy_rot: crate::SetupRotaryInspection =
        toml::from_str(&legacy_rot_toml).unwrap();
    assert_eq!(decoded_legacy_rot.chuck_u_min, 0.0);
    assert_eq!(decoded_legacy_rot.chuck_u_max, 0.0);
    assert_eq!(decoded_legacy_rot.chuck_radius_mm, 0.0);
    assert_eq!(decoded_legacy_rot.stock_u_min, rot_info.stock_u_min);

    // 2. Fixture-plate datum pin populates fixture_plate_wcs_shift_xy_mm and deserializes cleanly
    //    when omitted from legacy payloads.
    let mut plate_doc = session.doc().clone();
    plate_doc.setups[0].fixtures.clear();
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { ref mut pins, .. } = plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Datum Pin",
            GridCoord { col: -2, row: 1 },
            6.0,
            6.0,
            true,
        ));
    }
    plate_doc.setups[0].fixtures.push(plate);
    plate_doc.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_1".to_string(),
        pin_id: "pin_1".to_string(),
        z_datum: PinWcsZDatum::PlateTop,
    };
    let plate_session = ProjectSession::new(plate_doc);
    let plate_out = roundtrip_query_and_outcome(
        &plate_session,
        ProjectQuery::InspectSetup { setup_idx: 0 },
        &rot_ctx,
    );
    let QueryOutcome::SetupInspection(plate_report) = plate_out else {
        panic!("expected SetupInspection outcome");
    };
    let shift = plate_report
        .fixture_plate_wcs_shift_xy_mm
        .expect("fixture_plate_wcs_shift_xy_mm should be Some for FixtureDatumPin");
    assert!(shift[0].is_finite() && shift[1].is_finite());
    assert!(shift[0].abs() > 1.0 || shift[1].abs() > 1.0);

    let plate_toml = toml::to_string(&plate_report).unwrap();
    let legacy_plate_toml: String = plate_toml
        .lines()
        .filter(|line| !line.starts_with("fixture_plate_wcs_shift_xy_mm"))
        .collect::<Vec<_>>()
        .join("\n");
    let decoded_legacy_plate: crate::SetupInspectionReport =
        toml::from_str(&legacy_plate_toml).unwrap();
    assert!(decoded_legacy_plate.fixture_plate_wcs_shift_xy_mm.is_none());
    assert_eq!(decoded_legacy_plate.setup_id, plate_report.setup_id);

    // 3. ToolpathInspectionReport::longest_horizontal_rapid_wcs populates via InspectToolpath and
    //    deserializes cleanly as None when omitted from legacy payloads.
    let tp_ctx = QueryContext::empty()
        .with_primary_cad(&cad_doc)
        .with_direct_toolpaths(&direct_tps)
        .with_tool_library(&lib);
    let tp_out = roundtrip_query_and_outcome(
        &session,
        ProjectQuery::InspectToolpath {
            setup_idx: 0,
            op_idx: 0,
            include_clearances: false,
        },
        &tp_ctx,
    );
    let QueryOutcome::ToolpathInspection(tp_report) = tp_out else {
        panic!("expected ToolpathInspection outcome");
    };
    let (r_start, r_end, r_len) = tp_report
        .longest_horizontal_rapid_wcs
        .expect("horizontal rapid expected");
    assert_eq!(r_start, [0.0, 0.0, 15.0]);
    assert_eq!(r_end, [10.0, 10.0, 2.0]);
    assert!((r_len - 10.0_f64.hypot(10.0)).abs() < 1e-6);

    let tp_toml = toml::to_string(&tp_report).unwrap();
    let legacy_tp_toml: String = tp_toml
        .lines()
        .filter(|line| !line.starts_with("longest_horizontal_rapid_wcs"))
        .collect::<Vec<_>>()
        .join("\n");
    let decoded_legacy_tp: chip_cam::ToolpathInspectionReport =
        toml::from_str(&legacy_tp_toml).unwrap();
    assert!(decoded_legacy_tp.longest_horizontal_rapid_wcs.is_none());
    assert_eq!(decoded_legacy_tp.summary.op_id, tp_report.summary.op_id);
}

#[test]
fn readonly_session_helpers_work_without_mutation_or_undo_push() {
    let FixtureWorld {
        mut session,
        cad_doc,
        direct_tps,
        lib,
        ..
    } = build_fixture_world();

    // Ensure sketch regions are built and attach a sketch selection to op_1 so feature extraction
    // succeeds cleanly.
    let mut doc = session.into_document();
    doc.sketches[0].rebuild_regions(None);
    doc.setups[0].operations[0]
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_1".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    session = ProjectSession::new(doc);

    let snapshot_before = session.doc().clone();
    assert_eq!(session.undo_len(), 0);

    let ctx = QueryContext::empty()
        .with_primary_cad(&cad_doc)
        .with_direct_toolpaths(&direct_tps)
        .with_tool_library(&lib);

    // 1. analyze_setup_reach
    let tool = session.doc().tools[0].clone();
    let reach = session.analyze_setup_reach(0, &tool, &ctx).unwrap();
    assert!(reach.tool_diameter_mm > 0.0);
    assert_eq!(
        session
            .analyze_setup_reach(9, &tool, &ctx)
            .unwrap_err()
            .error_code(),
        "out-of-range-setup-index"
    );

    // 2. extract_selection_features & extract_operation_selection_features
    let op_feats = session
        .extract_operation_selection_features(0, 0, &ctx)
        .unwrap()
        .unwrap();
    assert!(!op_feats.features.is_empty());

    let explicit_feats = session
        .extract_selection_features(
            0,
            &[GeometrySelectionItem::SketchLayerAll {
                sketch_id: "sk_1".to_string(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            }],
            &ctx,
        )
        .unwrap()
        .unwrap();
    assert_eq!(explicit_feats.features.len(), op_feats.features.len());
    assert_eq!(
        session
            .extract_operation_selection_features(0, 9, &ctx)
            .unwrap_err()
            .error_code(),
        "out-of-range-operation-index"
    );

    // 3. extract_setup_sketch_regions
    let sk_readout = session
        .extract_setup_sketch_regions(0, "sk_1", &ctx)
        .unwrap();
    assert!(sk_readout.region_count >= 1);
    let (l_min, l_max) = sk_readout
        .regions_bounds_local_xy_mm
        .expect("local region bounds");
    assert!(l_max[0] > l_min[0] && l_max[1] > l_min[1]);
    let (w_min, w_max) = sk_readout
        .regions_bounds_wcs_xy_mm
        .expect("wcs region bounds");
    assert!(w_max[0] > w_min[0] && w_max[1] > w_min[1]);
    assert_eq!(
        session
            .extract_setup_sketch_regions(0, "missing_sk", &ctx)
            .unwrap_err()
            .error_code(),
        "sketch-not-found"
    );

    // 4. setup_stock_bottom_z_wcs & setup_stock_bottom_z_world
    let z_wcs = session.setup_stock_bottom_z_wcs(0, &ctx).unwrap();
    let z_world = session.setup_stock_bottom_z_world(0, &ctx).unwrap();
    assert!(z_wcs.is_finite() && z_world.is_finite());
    let QueryOutcome::SetupInspection(insp) = session
        .query(ProjectQuery::InspectSetup { setup_idx: 0 }, &ctx)
        .unwrap()
    else {
        panic!("expected SetupInspection");
    };
    assert!((z_wcs - insp.stock_aabb_min_wcs[2]).abs() < 1e-9);

    // 5. simulate_setup_with_overrides (cl_override + initial_stock_from_part)
    let tp = (*direct_tps["op_1"]).clone();
    let cl_slice = vec![("op_1".to_string(), tp)];
    let mut cl_req = SetupSimOverrideRequest::new(0);
    cl_req.resolution = SimResolution::Standard;
    cl_req.cl_override = Some(&cl_slice);
    let sim_cl = session
        .simulate_setup_with_overrides(&cl_req, &ctx)
        .unwrap();
    assert!(sim_cl.initial_stock_volume_mm3 > 0.0);

    let mut part_req = SetupSimOverrideRequest::new(0);
    part_req.resolution = SimResolution::Standard;
    part_req.initial_stock_from_part = true;
    let sim_part = session
        .simulate_setup_with_overrides(&part_req, &ctx)
        .unwrap();
    assert_eq!(sim_part.engine, SimEngineKind::TriDexel);
    assert!(sim_part.initial_stock_volume_mm3 > 0.0);

    // Zero mutation and zero Undo snapshots across all read-only helpers
    assert_eq!(session.undo_len(), 0);
    assert_eq!(session.redo_len(), 0);
    assert_eq!(*session.doc(), snapshot_before);
}
