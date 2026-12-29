use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind, load_model_bytes_cad_doc};
use chip_cam::{
    GeometrySelectionItem, HeightReference, HeightSpec, Operation, OperationKind,
    cad_binding_to_sketch_face,
};
use chip_demos::*;
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::*;
use chip_tools::default_starter_tool_library;

use super::common;

#[test]
fn associative_step_reload_rebinds_resized_pocket_floor_and_open_chain_chamfer() {
    use chip_cad::TopologyGraph;
    use chip_cam::{ChamferSourceMode, ChamferTraceMode, StrategyParams};
    use chip_fixtures::sample_revised_part_pair_step;
    use chip_math::{ParamLength, approx_eq};
    use chip_sim::{MachineKinematicsConfig, SimResolution};

    let (v1_step, v2_step) = sample_revised_part_pair_step().unwrap();
    let doc_v1 = MonstertruckKernel
        .load_step_bytes("v1.step", v1_step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let doc_v2 = MonstertruckKernel
        .load_step_bytes("v2.step", v2_step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let topo_v1 = TopologyGraph::build(&doc_v1);
    let topo_v2 = TopologyGraph::build(&doc_v2);

    let starter = default_starter_tool_library();
    let flat_6mm = &starter.tools[0];
    let chamf_90 = &starter.tools[4];

    let mut proj = ProjectDocument::new("Associative Pocket & OpenChain Reload");
    proj.models.push(ModelEntry {
        id: "model_1".to_string(),
        path: "cad/part.step".to_string(),
        sha256: compute_sha256_hex(v1_step.as_bytes()),
        role: Default::default(),
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    proj.ensure_tool_embedded(flat_6mm);
    proj.ensure_tool_embedded(chamf_90);

    // Op 0: Blind Pocket (`Z = 12.0` on v1 -> `Z = 11.0` on v2)
    let v1_pkt = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2)
            )
        })
        .unwrap()
        .id;
    let mut op_pkt = Operation::new("op_pkt", "Resized Pocket", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(flat_6mm.id.clone());
    op_pkt.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc_v1.bind_face(v1_pkt).unwrap(),
    });

    // Op 1: Multi-edge OpenChain Chamfer along top front -> angled chamfer edge (`X=80..90` -> `X=82..92`)
    let e_front = doc_v1
        .edges
        .iter()
        .find(|e| {
            approx_eq(e.aabb_mm.min.z, 20.0, 1e-2)
                && approx_eq(e.aabb_mm.max.y, 0.0, 1e-2)
                && approx_eq(e.aabb_mm.max.x, 80.0, 1e-2)
        })
        .unwrap()
        .id;
    let e_ang = doc_v1
        .edges
        .iter()
        .find(|e| {
            approx_eq(e.aabb_mm.min.z, 20.0, 1e-2)
                && approx_eq(e.aabb_mm.min.x, 80.0, 1e-2)
                && approx_eq(e.aabb_mm.max.x, 90.0, 1e-2)
        })
        .unwrap()
        .id;
    let chain_v1 = topo_v1
        .find_open_edge_chain(&doc_v1, e_front, e_ang)
        .unwrap();
    let mut op_chamf = Operation::new(
        "op_chamf",
        "Front Chamfer Chain",
        OperationKind::ChamferTrace,
    );
    op_chamf.tool_id = Some(chamf_90.id.clone());
    op_chamf.selections.push(GeometrySelectionItem::OpenChain {
        body_id: doc_v1.bodies[0].id,
        start_edge: doc_v1.bind_edge(e_front).unwrap(),
        end_edge: doc_v1.bind_edge(e_ang).unwrap(),
        resolved_edges: chain_v1,
        reverse: false,
        side_flip: true,
    });
    if let StrategyParams::ChamferTrace(p) = op_chamf.strategy_mut() {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.chamfer_source = ChamferSourceMode::SharpEdge {
            width: ParamLength::from_mm(0.5),
        };
    }

    proj.setups[0].operations = vec![op_pkt, op_chamf];

    let mut cache = ToolpathCache::new(16);
    assert!(
        common::run_generate_blocking(&mut proj, &doc_v1, &mut cache, 1)
            .errors
            .is_empty()
    );

    let sha_v2 = compute_sha256_hex(v2_step.as_bytes());
    let reload_rep = common::run_reload_cad(&mut proj, 0, &doc_v2, &topo_v2, &sha_v2, None);
    assert_eq!(reload_rep.rebound_dirty_count, 2);
    assert_eq!(reload_rep.needs_repick_count, 0);
    assert!(reload_rep.setup_wcs_warnings.is_empty());

    let batch_v2 = common::run_generate_blocking(&mut proj, &doc_v2, &mut cache, 2);
    assert!(
        batch_v2.errors.is_empty(),
        "v2 generation errors: {:?}",
        batch_v2.errors
    );
    assert_eq!(batch_v2.generated.len(), 2);

    let sim_v2 = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &doc_v2,
        cad_revision: 2,
        cache: &cache,
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj, 0, &doc_v2, 2, &cache)
    })
    .unwrap();
    assert_eq!(
        sim_v2.critical_error_count(),
        0,
        "re-bound v2 operations must pass sim with 0 crashes/gouges, got: {:#?}",
        sim_v2.diagnostics
    );
}

#[test]
fn rebound_planar_face_sketch_curve_trace_text_passes_sim() {
    use chip_cad::TopologyGraph;
    use chip_cam::{ChamferTraceMode, StrategyParams};
    use chip_fixtures::sample_revised_part_pair_step;
    use chip_math::ParamLength;
    use chip_sim::SimResolution;
    use chip_sketch::{
        FaceSketchOriginMode, HersheyFontKind, SketchAnchor, SketchEntity, SketchEntityEntry,
        SketchFontSource, SketchLayer, SketchTextSpec,
    };

    let (step_v1, step_v2) = sample_revised_part_pair_step().unwrap();
    let doc_v1 = MonstertruckKernel
        .load_step_bytes("rev_v1.step", step_v1.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let doc_v2 = MonstertruckKernel
        .load_step_bytes("rev_v2.step", step_v2.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let topo_v2 = TopologyGraph::build(&doc_v2);

    let starter = default_starter_tool_library();
    let ch_tool = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, chip_tools::CutterGeometry::ChamferMill { .. }))
        .unwrap();
    let mut proj = ProjectDocument::new("Rebound Face CurveTrace Text Sim");
    proj.models.push(ModelEntry {
        id: "model_1".to_string(),
        path: "rev_v1.step".to_string(),
        sha256: compute_sha256_hex(step_v1.as_bytes()),
        role: Default::default(),
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    proj.ensure_tool_embedded(ch_tool);

    let top_face_v1 = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - 20.0).abs() < 0.05
            )
        })
        .unwrap();
    let mut sk = SketchLayer::new("sk_top_face", "Top Face Serial", "setup_1");
    sk.anchor = SketchAnchor::PlanarFace {
        setup_id: "setup_1".to_string(),
        face_binding: cad_binding_to_sketch_face(&doc_v1.bind_face(top_face_v1.id).unwrap()),
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ser_1".to_string(),
        name: "Part Number".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "REV-A".to_string(),
            font: SketchFontSource::Hershey {
                font: HersheyFontKind::Mono,
            },
            cap_height: ParamLength::from_mm(4.5),
            y: ParamLength::from_mm(18.0),
            ..SketchTextSpec::default()
        }),
    });
    sk.rebuild_regions(None);
    proj.sketches.push(sk);

    let mut op_trace = Operation::new(
        "op_face_scribe",
        "Top Face Scribe",
        OperationKind::ChamferTrace,
    );
    op_trace.tool_id = Some(ch_tool.id.clone());
    op_trace.preset_id = ch_tool.presets.first().map(|p| p.id.clone());
    op_trace.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -0.3);
    op_trace
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_top_face".to_string(),
            entity_id: "ser_1".to_string(),
            reverse: false,
            side_flip: false,
        });
    if let StrategyParams::ChamferTrace(p) = op_trace.strategy_mut() {
        p.mode = ChamferTraceMode::CurveTrace;
    }
    proj.setups[0].operations.push(op_trace);

    let reload_rep = common::run_reload_cad(
        &mut proj,
        0,
        &doc_v2,
        &topo_v2,
        &compute_sha256_hex(step_v2.as_bytes()),
        Some("rev_v2.step".to_string()),
    );
    assert_eq!(reload_rep.needs_repick_count, 0);

    let mut cache = ToolpathCache::new(16);
    let batch_v2 = common::run_generate_blocking(&mut proj, &doc_v2, &mut cache, 2);
    assert!(batch_v2.is_ok(), "v2 errors: {:?}", batch_v2.errors);

    let sim_v2 = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &doc_v2,
        cad_revision: 2,
        cache: &cache,
        kinematics: resolve_kinematics_for_key("grbl", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj, 0, &doc_v2, 2, &cache)
    })
    .unwrap();
    assert!(!sim_v2.has_critical_errors());
}

#[test]
fn machine_validation_emits_spindle_feed_and_rotary_capability_warnings() {
    use chip_machines::{DEFAULT_MACHINE_ID, builtin_generic_machine, clone_machine_definition};

    let starter = default_starter_tool_library();
    let mut proj =
        build_tutorial_facing_project("billet.step".to_string(), "", &starter.tools, false);
    assert_eq!(proj.effective_machine_id(), DEFAULT_MACHINE_ID);
    assert!(!proj.to_toml_string().unwrap().contains("machine_id"));

    let generic = builtin_generic_machine();
    let mut tiny = clone_machine_definition(&generic, "tiny-3ax", "Tiny 3-Axis Mill").unwrap();
    tiny.spindle.min_rpm = 10_000.0;
    tiny.spindle.max_rpm = 12_000.0;
    tiny.kinematics.max_cut_feed_xy_mm_min = 400.0;
    tiny.kinematics.max_cut_feed_z_mm_min = 100.0;
    tiny.rotary = None;

    let op = &mut proj.setups[0].operations[0];
    op.feed_overrides.spindle_rpm = Some(20_000.0);
    op.feed_overrides.cutting_feed_mm_min = Some(1_200.0);
    op.feed_overrides.plunge_feed_mm_min = Some(300.0);

    let step = chip_fixtures::tutorial_facing_billet_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("billet.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let report = validate_project_with_machine(&proj, None, Some(&doc), Some(&tiny));
    assert!(report.is_valid(), "machine checks must be non-blocking");
    let msgs: Vec<&str> = report
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert!(msgs.iter().any(|m| m.contains("spindle range")));
    assert!(msgs.iter().any(|m| m.contains("XY limit")));
    assert!(msgs.iter().any(|m| m.contains("Z limit")));

    let rot_proj = build_rotary_wrapped_engraving_project(&starter.tools);
    let rot_report = validate_project_with_machine(&rot_proj, None, None, Some(&tiny));
    assert!(
        rot_report
            .diagnostics
            .iter()
            .any(|d| d.message.contains("3-axis only")),
        "expected 3-axis-only rotary warning: {:?}",
        rot_report.diagnostics
    );
}

#[test]
fn milo_1_5_and_carvera_air_end_to_end_machining_simulates_crash_free_with_zero_warnings() {
    use chip_cam::{OperationKind, StrategyParams};
    use chip_fixtures::{sample_rotary_shaft_stl_bytes, tutorial_contour_plate_step};
    use chip_machines::{builtin_carvera_air_machine, builtin_milo_1_5_machine};
    use chip_math::ParamLength;
    use chip_sim::SimResolution;

    // 1. Millennium Milo v1.5 (LDO Kit): 2D Contour plate using Milo T1 (Ø6mm 1FL DLC Flat)
    let milo = builtin_milo_1_5_machine();
    let plate_step = tutorial_contour_plate_step().unwrap();
    let plate_doc = MonstertruckKernel
        .load_step_bytes(
            "plate.step",
            plate_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let mut milo_proj = build_tutorial_contour_project(
        &plate_doc,
        "plate.step".to_string(),
        "",
        &milo.tools,
        false,
    );
    milo_proj.tools.clear();
    let milo_t1 = &milo.tools[0];
    milo_proj.ensure_tool_embedded(milo_t1);
    milo_proj.setups[0].operations[0].tool_id = Some(milo_t1.id.clone());
    milo_proj.setups[0].operations[0].preset_id = Some(milo_t1.presets[0].id.clone());
    milo_proj.setups[0].operations[0].feed_overrides.clear_all();
    common::run_apply_machine_defaults(&mut milo_proj, &milo, true);

    let milo_val = validate_project(&milo_proj, None, Some(&plate_doc));
    assert!(
        milo_val.is_valid() && milo_val.warning_count() == 0,
        "Milo v1.5 job must pass with 0 errors and 0 warnings, got: {:?}",
        milo_val.diagnostics
    );
    let mut milo_cache = ToolpathCache::new(16);
    let milo_batch = common::run_generate_blocking(&mut milo_proj, &plate_doc, &mut milo_cache, 1);
    assert!(
        milo_batch.errors.is_empty(),
        "Milo gen errors: {:?}",
        milo_batch.errors
    );
    let milo_sim = simulate_project_setup(&SetupSimRequest {
        project: &milo_proj,
        setup_idx: 0,
        cad_doc: &plate_doc,
        cad_revision: 1,
        cache: &milo_cache,
        resolution: SimResolution::Standard,
        kinematics: milo.kinematics,
        cancel: None,
        ..SetupSimRequest::new(&milo_proj, 0, &plate_doc, 1, &milo_cache)
    })
    .unwrap();
    assert_eq!(
        milo_sim.critical_error_count(),
        0,
        "Milo simulation must be crash-free: {:?}",
        milo_sim.diagnostics
    );

    // 2. Makera Carvera Air: 4th-Axis Rotary Surfacing using Carvera T5 (Ø3.175mm 2FL Ball)
    let carvera = builtin_carvera_air_machine();
    let shaft_stl = sample_rotary_shaft_stl_bytes();
    let shaft_doc = load_model_bytes_cad_doc("shaft.stl", &shaft_stl, None).unwrap();
    let mut carvera_proj =
        build_tutorial_rotary_axial_parallel_project("shaft.stl".to_string(), "", &carvera.tools);
    carvera_proj.tools.clear();
    let carvera_ball = carvera.tools.iter().find(|t| t.tool_number == 5).unwrap();
    carvera_proj.ensure_tool_embedded(carvera_ball);
    let rot_op = &mut carvera_proj.setups[0].operations[0];
    assert_eq!(rot_op.kind, OperationKind::Rotary2Linear);
    rot_op.tool_id = Some(carvera_ball.id.clone());
    rot_op.preset_id = Some(carvera_ball.presets[0].id.clone());
    rot_op.feed_overrides.clear_all();
    if let StrategyParams::Rotary2Linear(p) = rot_op.strategy_mut() {
        p.stepover = ParamLength::from_mm(4.0);
    }
    common::run_apply_machine_defaults(&mut carvera_proj, &carvera, true);

    let carvera_val = validate_project(&carvera_proj, None, Some(&shaft_doc));
    assert!(
        carvera_val.is_valid() && carvera_val.warning_count() == 0,
        "Carvera Air 4th-axis job must pass with 0 errors and 0 warnings, got: {:?}",
        carvera_val.diagnostics
    );
    let mut carvera_cache = ToolpathCache::new(16);
    let carvera_batch =
        common::run_generate_blocking(&mut carvera_proj, &shaft_doc, &mut carvera_cache, 1);
    assert!(
        carvera_batch.errors.is_empty(),
        "Carvera gen errors: {:?}",
        carvera_batch.errors
    );
    let carvera_sim = simulate_project_setup(&SetupSimRequest {
        project: &carvera_proj,
        setup_idx: 0,
        cad_doc: &shaft_doc,
        cad_revision: 1,
        cache: &carvera_cache,
        resolution: SimResolution::Standard,
        kinematics: carvera.kinematics,
        cancel: None,
        ..SetupSimRequest::new(&carvera_proj, 0, &shaft_doc, 1, &carvera_cache)
    })
    .unwrap();
    assert_eq!(
        carvera_sim.critical_error_count(),
        0,
        "Carvera Air 4th-axis simulation must be crash-free: {:?}",
        carvera_sim.diagnostics
    );
    let post4 =
        chip_post::resolve_post_profile(&carvera_proj.setups[0].post_profile, None).unwrap();
    assert_eq!(post4.id, "carvera_4axis");
    let files = post_process_project_setup(&SetupPostRequest {
        project: &carvera_proj,
        setup_idx: 0,
        cad_doc: &shaft_doc,
        cad_revision: 1,
        cache: &carvera_cache,
        post_profile: &post4,
        project_label: &carvera_proj.project_name,
        program_stem: "carvera_rotary",
    })
    .unwrap();
    assert_eq!(files.len(), 1);
    assert!(files[0].content.contains("G93"));
    assert!(files[0].content.contains("\nG28\n"));
    assert!(files[0].content.ends_with("M2\n"));
    assert!(!files[0].content.contains("G53"));
}

#[test]
fn pure2d_sketch_thread_mill_posts_grbl_helical_arcs_within_80_chars() {
    use chip_cam::{
        GeometrySelectionItem, HeightReference, HeightSpec, Operation, OperationKind, Setup,
        StrategyParams, ThreadCutDirection, ThreadFormKind, ThreadHandedness, ThreadMillParams,
        WorkOffsetSlot,
    };
    use chip_math::ParamLength;
    use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

    let starter = default_starter_tool_library();
    let tm_475 = starter
        .tools
        .iter()
        .find(|t| t.tool_number == 9)
        .unwrap()
        .clone();

    let mut proj = ProjectDocument::new("Pure-2D Thread Mill GRBL 80-Char");
    proj.ensure_tool_embedded(&tm_475);

    let mut setup = Setup::new("setup_tm", "Setup 1 - Threading", WorkOffsetSlot::G54);
    let mut sk = SketchLayer::new("sk_holes", "M8 Pilot Holes", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "h1".to_string(),
        name: "M8 Hole 1".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(25.0),
            center_y: ParamLength::from_mm(25.0),
            center_xy: None,
            diameter: ParamLength::from_mm(6.8),
        },
    });

    let mut op = Operation::new(
        "op_tm_m8",
        "M8 x 1.25 Thread Mill",
        OperationKind::ThreadMill,
    );
    op.tool_id = Some(tm_475.id.clone());
    op.preset_id = Some(tm_475.presets[0].id.clone());
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: sk.id.clone(),
        entity_id: "h1".to_string(),
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
        form: ThreadFormKind::InternalHole,
        handedness: ThreadHandedness::RightHand,
        cut_direction: ThreadCutDirection::Climb,
        standard_preset: Some("M8 x 1.25".to_string()),
        major_diameter: ParamLength::from_mm(8.0),
        pitch: ParamLength::from_mm(1.25),
        pitch_diameter_offset: ParamLength::from_mm(0.02),
        radial_passes: 2,
        spring_passes: 1,
        lead_in_clearance: ParamLength::from_mm(0.5),
        compensate_centerline_feed: true,
        optimize_hole_order: true,
    }));
    setup.operations.push(op);
    proj.sketches.push(sk);
    proj.setups = vec![setup];

    let empty_cad = chip_cad::CadDocument::empty();
    let mut cache = ToolpathCache::new(16);
    let batch = common::run_generate_blocking(&mut proj, &empty_cad, &mut cache, 1);
    assert!(
        batch.errors.is_empty(),
        "thread mill errors: {:?}",
        batch.errors
    );
    let tp = &batch.generated[0].2;
    assert_eq!(tp.stats.pass_count, 3);
    assert!(tp.stats.arc_move_count >= 24);

    let resolved_setup = proj.setups[0]
        .resolve_with_sketches(&empty_cad, &proj.sketches, proj.display_units)
        .unwrap();
    let post_in = chip_post::SetupPostInput {
        project_name: "m45_thread.chip.toml",
        setup_name: &proj.setups[0].name,
        wcs_slot: proj.setups[0].wcs_slot,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: chip_post::PostStockSummary::Box {
            size_mm: resolved_setup.stock.aabb_wcs().size(),
        },
        rotary: None,
        fixture_datum: None,
        clearance_z_wcs: resolved_setup.clearance_z_wcs,
        retract_z_wcs: resolved_setup.retract_z_wcs,
        operations: vec![chip_post::OperationPostInput {
            op_name: &proj.setups[0].operations[0].name,
            tool: &proj.tools[0],
            toolpath: tp,
        }],
    };
    for post_id in ["grbl", "grblhal_atc"] {
        let prof = chip_post::resolve_post_profile(post_id, None).unwrap();
        let files = chip_post::post_process_setup(&post_in, &prof, "m45_thread").unwrap();
        assert!(
            files[0].content.contains("G3 "),
            "{post_id} missing G3 helical arc"
        );
        assert!(files[0].max_line_chars <= 80);
    }
}

#[test]
fn milestone_47_thread_mill_manifold_generates_and_simulates_cleanly_in_heightmap_and_tridexel() {
    use chip_fixtures::sample_threaded_manifold_step;
    use chip_sim::{SimEngineKind, SimResolution};

    let step = sample_threaded_manifold_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "18-threaded-manifold.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(step.as_bytes());
    let starter = default_starter_tool_library();

    let mut proj = build_thread_mill_manifold_project(
        &doc,
        "18-threaded-manifold.step".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.setups[0].operations.len(), 6);

    let val = validate_project(&proj, None, Some(&doc));
    assert!(
        val.is_valid(),
        "thread-mill manifold validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = common::run_generate_blocking(&mut proj, &doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "thread-mill manifold generation errors: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 6);

    for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
        let sim = simulate_project_setup(&SetupSimRequest {
            project: &proj,
            setup_idx: 0,
            cad_doc: &doc,
            cad_revision: 1,
            cache: &cache,
            kinematics: resolve_kinematics_for_key("linuxcnc", None),
            resolution: SimResolution::Standard,
            cancel: None,
            engine,
            ..SetupSimRequest::new(&proj, 0, &doc, 1, &cache)
        })
        .unwrap();

        assert_eq!(
            sim.critical_error_count(),
            0,
            "{engine:?}: thread-mill manifold must have 0 critical crashes/gouges, got: {:#?}",
            sim.diagnostics
        );

        let report = sim
            .error_report
            .as_ref()
            .expect("3D STEP model must produce StockErrorReport");
        assert!(
            report.gouge_volume_mm3 < 1_500.0,
            "{engine:?}: unexpected massive gouge in thread-mill manifold (max_gouge={:.3} mm, gouge_vol={:.1} mm³)",
            report.max_gouge_mm,
            report.gouge_volume_mm3
        );
        if let Some(op3_err) = report.per_operation.get(2) {
            assert!(
                op3_err.gouge_volume_mm3 < 200.0,
                "{engine:?}: Op 3 (Bore Pilot Holes) should not gouge surrounding stock (got {:.1} mm³)",
                op3_err.gouge_volume_mm3
            );
        }

        // Verify smooth stock-volume progression and checkpoint parity across Heightmap playback
        // (Issue #15): stepping across checkpoint boundaries (e.g. Seg 639 -> 640) must never jump.
        if engine == SimEngineKind::Heightmap {
            let mut prev_vol = sim.initial_stock_volume_mm3;
            let mut work_stock = sim.final_stock.clone();
            let mut cursor = None;
            for seg_idx in 0..sim.timeline.motion_spans.len() {
                let t = sim.timeline.motion_spans[seg_idx].t_end_sec;
                sim.sync_stock_to_time(&mut work_stock, &mut cursor, t);
                let vol = work_stock.compute_volume_mm3();
                let delta = prev_vol - vol;
                assert!(
                    (-1.0..3_500.0).contains(&delta),
                    "unexpected volume jump at seg {seg_idx}: prev={prev_vol:.1} mm³, cur={vol:.1} mm³ (delta={delta:.1} mm³)"
                );
                prev_vol = vol;
            }
            let final_hf = sim.as_heightfield().expect("expected heightfield");
            let playback_hf = work_stock.as_heightfield().expect("expected heightfield");
            assert_eq!(
                playback_hf.z_stock, final_hf.z_stock,
                "incremental heightfield playback must match final verified stock cell-for-cell"
            );
        }
    }
}

#[test]
fn workholding_toml_omission_cache_hash_invalidation_and_dangling_fixture_validation() {
    use chip_cam::{FixtureBody, FixtureKind, Operation, OperationKind};
    use chip_math::{DVec2, ParamLength};
    use chip_project::{
        DiagnosticSeverity, ModelEntry, ProjectDocument, compute_operation_input_hash,
        validate_project,
    };

    // 1. Zero-diff `.chip.toml` backward compatibility: defaults omitted
    let mut proj = ProjectDocument::new("Workholding TOML & Cache");
    proj.models
        .push(ModelEntry::new("model_1", "part.step", "abc123"));
    proj.setups[0]
        .operations
        .push(Operation::new("op_1", "Facing", OperationKind::Facing));
    let base_toml = proj.to_toml_string().unwrap();
    assert!(!base_toml.contains("fixtures"));
    assert!(!base_toml.contains("auto_avoid_fixtures_on_rapids"));
    assert!(!base_toml.contains("role ="));

    // 2. Cache-hash invalidation: enabled fixtures & rapid-avoid toggle invalidate; disabled rename does not
    let hash_no_fixtures = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();
    proj.setups[0].fixtures = vec![
        FixtureBody::default_vise("vise_1", "4in Kurt Vise"),
        FixtureBody::default_toe_clamp("clamp_1", "Right Clamp", DVec2::new(45.0, 0.0), 0.0),
    ];
    let hash_with_fixtures = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();
    assert_ne!(hash_no_fixtures, hash_with_fixtures);

    proj.setups[0].fixtures[1].enabled = false;
    let hash_clamp_disabled = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();
    assert_ne!(hash_with_fixtures, hash_clamp_disabled);
    proj.setups[0].fixtures[1].name = "Renamed Disabled Clamp".to_string();
    assert_eq!(
        compute_operation_input_hash(&proj, 0, 0, 1).unwrap(),
        hash_clamp_disabled
    );

    proj.setups[0].fixtures[1].enabled = true;
    proj.setups[0].auto_avoid_fixtures_on_rapids = false;
    assert_ne!(
        compute_operation_input_hash(&proj, 0, 0, 1).unwrap(),
        hash_with_fixtures
    );

    // 3. Validation catches dangling ImportedModel ID, negative margin, and vise grip_depth > stock_z
    let part_step = sample_multi_feature_bracket_step(false).unwrap();
    let part_doc = MonstertruckKernel
        .load_step_bytes("part.step", part_step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    proj.setups[0]
        .fixtures
        .push(FixtureBody::default_imported_model(
            "bad_imp",
            "Ghost Vise",
            "does_not_exist",
        ));
    let mut bad_margin = FixtureBody::default_spoilboard("bad_m", "Neg Margin");
    bad_margin.clearance_margin = ParamLength::from_mm(-2.0);
    proj.setups[0].fixtures.push(bad_margin);
    if let FixtureKind::ViseJaws { grip_depth, .. } = &mut proj.setups[0].fixtures[0].kind {
        *grip_depth = ParamLength::from_mm(35.0); // exceeds 21 mm stock height
    }
    let val_bad = validate_project(&proj, None, Some(&part_doc));
    assert!(
        val_bad.error_count() >= 2,
        "expected >=2 fixture validation errors, got: {:?}",
        val_bad.diagnostics
    );
    assert!(
        val_bad.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Warning && d.message.contains("exceeds stock height")
        }),
        "expected vise grip_depth warning, got: {:?}",
        val_bad.diagnostics
    );
}
