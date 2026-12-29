use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{GeometrySelectionItem, Operation, OperationKind};
use chip_demos::*;
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::*;
use chip_tools::default_starter_tool_library;

use super::common;

#[test]
fn undo_history_coalesces_consecutive_edits_by_key() {
    let mut doc = ProjectDocument::new("Initial");
    let mut history = UndoHistory::new(5);

    history.record_before_edit("Rename to V1", None, &doc);
    doc.project_name = "V1".to_string();

    // Coalesced edits with key "stock_drag" keep V1 as the single undo target
    history.record_before_edit("Adjust Stock", Some("stock_drag"), &doc);
    doc.project_name = "V2a".to_string();
    history.record_before_edit("Adjust Stock", Some("stock_drag"), &doc);
    doc.project_name = "V2b".to_string();

    assert_eq!(history.undo_len(), 2);
    assert_eq!(history.undo(&mut doc).as_deref(), Some("Adjust Stock"));
    assert_eq!(doc.project_name, "V1");
    assert_eq!(history.redo(&mut doc).as_deref(), Some("Adjust Stock"));
    assert_eq!(doc.project_name, "V2b");
}

#[test]
fn dispatcher_generates_in_parallel_invalidates_on_edit_and_restores_clean_on_undo() {
    use std::{collections::HashSet, sync::Arc, time::Instant};

    use chip_cam::OperationStatus;
    use chip_fixtures::sample_cam_torture_block_step;
    use chip_math::ParamLength;

    let step_str = sample_cam_torture_block_step().unwrap();
    let cad_doc = Arc::new(
        MonstertruckKernel
            .load_step_bytes(
                "torture.step",
                step_str.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap(),
    );

    let starter = default_starter_tool_library();
    let flat_6mm = &starter.tools[0];
    let face_38mm = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, chip_tools::CutterGeometry::FaceMill { .. }))
        .unwrap();

    let mut proj = ProjectDocument::new("M3 Dispatcher + Undo Cache Test");
    proj.ensure_tool_embedded(flat_6mm);
    proj.ensure_tool_embedded(face_38mm);

    let mut op_face = Operation::new("op_1_face", "Face Stock", OperationKind::Facing);
    op_face.tool_id = Some(face_38mm.id.clone());

    let pkt_floor = cad_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - 12.0).abs() < 0.05
            )
        })
        .unwrap()
        .id;
    let mut op_pkt = Operation::new("op_2_pkt", "Island Pocket", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(flat_6mm.id.clone());
    op_pkt.selections.push(GeometrySelectionItem::PlanarFace {
        binding: cad_doc.bind_face(pkt_floor).unwrap(),
    });

    proj.setups[0].operations = vec![op_face, op_pkt];

    // Deterministic .chip.toml roundtrip with full Passes, Linking, and StrategyParams!
    let toml_1 = proj.to_toml_string().unwrap();
    let reparsed = ProjectDocument::from_toml_str(&toml_1).unwrap();
    assert_eq!(toml_1, reparsed.to_toml_string().unwrap());

    let mut cache = ToolpathCache::new(64);
    let mut dispatcher = JobDispatcher::new(None);
    let mut history = UndoHistory::new(50);

    let spawned = common::run_dispatch_operations(
        &mut proj,
        &mut dispatcher,
        Arc::clone(&cad_doc),
        1,
        &cache,
        None,
        None,
    );
    assert_eq!(spawned, 2);
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Generating
    );

    // Wait briefly for rayon background tasks to complete
    let start_wait = Instant::now();
    while dispatcher.is_busy() && start_wait.elapsed().as_secs() < 60 {
        common::run_poll_events(&mut proj, &mut dispatcher, &mut cache, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    common::run_poll_events(&mut proj, &mut dispatcher, &mut cache, 1);

    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        proj.setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );

    // Mutate stepdown on op_2_pkt -> reconciles immediately to Dirty while op_1_face stays Clean!
    history.record_before_edit("Change Stepdown", None, &proj);
    proj.setups[0].operations[1].passes.max_stepdown = ParamLength::from_mm(1.25);
    common::run_reconcile_statuses(&mut proj, &cache, 1, &HashSet::new());
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        proj.setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );

    // Undo (`Ctrl+Z`) -> restores Clean status + cached GeneratedToolpath without re-dispatching!
    let t_undo = Instant::now();
    history.undo(&mut proj).unwrap();
    common::run_reconcile_statuses(&mut proj, &cache, 1, &HashSet::new());
    let undo_ms = t_undo.elapsed().as_millis();
    assert!(
        undo_ms < 500,
        "Undo + cache reconciliation should not trigger recomputation, took {undo_ms} ms"
    );
    assert!(!dispatcher.is_busy());
    assert_eq!(
        proj.setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );
    assert!(cache.get_for_operation(&proj, 0, 1, 1).is_some());
}

#[test]
fn rest_machining_dag_invalidates_downstream_cache_hash_and_restores_on_undo() {
    use chip_cam::OperationStatus;
    use chip_fixtures::sample_cam_torture_block_step;
    use chip_math::ParamLength;

    let step = sample_cam_torture_block_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("torture.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let sha = compute_sha256_hex(step.as_bytes());
    let starter = default_starter_tool_library();

    let mut proj = build_adaptive_rest_demo_project(
        &doc,
        "models/torture.step".to_string(),
        &sha,
        &starter.tools,
    );

    let mut cache = ToolpathCache::new(32);
    let mut history = UndoHistory::new(32);
    let batch = common::run_generate_blocking(&mut proj, &doc, &mut cache, 1);
    assert!(batch.is_ok(), "batch errors: {:?}", batch.errors);

    let h_rest_before = compute_operation_input_hash(&proj, 0, 3, 1).unwrap();
    let h_indep_before = compute_operation_input_hash(&proj, 0, 4, 1).unwrap();

    // Editing upstream Roughing Op (`operations[2]`) changes downstream Rest Op (`operations[3]`) hash
    // while leaving independent `operations[4]` hash & Clean status untouched.
    history.record_before_edit("Change Rough Stock to Leave", None, &proj);
    proj.setups[0].operations[2].passes.stock_to_leave_radial = ParamLength::from_mm(0.5);
    assert_ne!(
        compute_operation_input_hash(&proj, 0, 3, 1).unwrap(),
        h_rest_before
    );
    assert_eq!(
        compute_operation_input_hash(&proj, 0, 4, 1).unwrap(),
        h_indep_before
    );

    common::run_reconcile_statuses(&mut proj, &cache, 1, &std::collections::HashSet::new());
    assert_eq!(
        proj.setups[0].operations[3].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        proj.setups[0].operations[4].runtime_status,
        OperationStatus::Clean
    );

    // Undo restores original input hash and instantaneously marks all ops Clean from cache
    assert!(history.undo(&mut proj).is_some());
    assert_eq!(
        compute_operation_input_hash(&proj, 0, 3, 1).unwrap(),
        h_rest_before
    );
    common::run_reconcile_statuses(&mut proj, &cache, 1, &std::collections::HashSet::new());
    assert!(
        proj.setups[0]
            .operations
            .iter()
            .all(|o| o.runtime_status == OperationStatus::Clean)
    );
}

#[test]
fn minimal_tutorial_projects_pass_heightmap_sim_with_zero_crashes() {
    use chip_fixtures::{
        tutorial_adaptive_pocket_step, tutorial_chamfer_engrave_block_step,
        tutorial_contour_plate_step, tutorial_drill_bore_plate_step, tutorial_facing_billet_step,
        tutorial_pocket_block_step,
    };
    use chip_post::resolve_post_profile;
    use chip_sim::SimResolution;

    let kernel = MonstertruckKernel;
    let starter = default_starter_tool_library();
    let grbl = resolve_post_profile("grbl", None).unwrap();
    let linuxcnc = resolve_post_profile("linuxcnc", None).unwrap();

    let cases: Vec<(&str, String, usize)> = vec![
        ("01-facing", tutorial_facing_billet_step().unwrap(), 1),
        ("02-contour", tutorial_contour_plate_step().unwrap(), 1),
        ("03-pocket", tutorial_pocket_block_step().unwrap(), 2),
        (
            "04-drill-bore",
            tutorial_drill_bore_plate_step().unwrap(),
            2,
        ),
        (
            "05-adaptive-rest",
            tutorial_adaptive_pocket_step().unwrap(),
            2,
        ),
        (
            "06-chamfer-trace",
            tutorial_chamfer_engrave_block_step().unwrap(),
            3,
        ),
    ];

    for (slug, step, expected_ops) in cases {
        let doc = kernel
            .load_step_bytes(slug, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let sha = compute_sha256_hex(step.as_bytes());
        let mut proj = match slug {
            "01-facing" => {
                build_tutorial_facing_project(slug.to_string(), &sha, &starter.tools, false)
            }
            "02-contour" => {
                build_tutorial_contour_project(&doc, slug.to_string(), &sha, &starter.tools, false)
            }
            "03-pocket" => {
                build_tutorial_pocket_project(&doc, slug.to_string(), &sha, &starter.tools, false)
            }
            "04-drill-bore" => build_tutorial_drill_bore_project(
                &doc,
                slug.to_string(),
                &sha,
                &starter.tools,
                false,
            ),
            "05-adaptive-rest" => {
                build_tutorial_adaptive_rest_project(&doc, slug.to_string(), &sha, false)
            }
            "06-chamfer-trace" => build_tutorial_chamfer_trace_project(
                &doc,
                slug.to_string(),
                &sha,
                &starter.tools,
                false,
            ),
            _ => unreachable!(),
        };
        assert_eq!(proj.setups[0].operations.len(), expected_ops);

        let mut cache = ToolpathCache::new(32);
        let report = common::run_generate_blocking(&mut proj, &doc, &mut cache, 1);
        assert!(
            report.errors.is_empty(),
            "tutorial '{slug}' generation failed: {:?}",
            report.errors
        );

        let sim = simulate_project_setup(&SetupSimRequest {
            project: &proj,
            setup_idx: 0,
            cad_doc: &doc,
            cad_revision: 1,
            cache: &cache,
            kinematics: resolve_kinematics_for_key("linuxcnc", None),
            resolution: SimResolution::Standard,
            cancel: None,
            ..SetupSimRequest::new(&proj, 0, &doc, 1, &cache)
        })
        .unwrap();
        assert!(
            !sim.has_critical_errors(),
            "tutorial '{slug}' must pass heightmap sim with 0 crashes/gouges, got: {:?}",
            sim.diagnostics
        );

        for profile in [&grbl, &linuxcnc] {
            let files = post_process_project_setup(&SetupPostRequest {
                project: &proj,
                setup_idx: 0,
                cad_doc: &doc,
                cad_revision: 1,
                cache: &cache,
                post_profile: profile,
                project_label: &proj.project_name,
                program_stem: slug,
            })
            .unwrap();
            assert!(!files.is_empty());
        }
    }

    // 07 V-Carve (pure medial-axis + two-stage flat clearance & mated Male V-Inlay plug)
    let empty_cad = chip_cad::CadDocument::empty();
    for medial_only in [true, false] {
        let mut vc_proj = build_tutorial_vcarve_inlay_project(&starter.tools, medial_only);
        let mut cache = ToolpathCache::new(32);
        let report = common::run_generate_blocking(&mut vc_proj, &empty_cad, &mut cache, 1);
        assert!(
            report.errors.is_empty(),
            "tutorial 07 (medial_only={medial_only}) generation failed: {:?}",
            report.errors
        );
        for setup_idx in 0..vc_proj.setups.len() {
            let sim = simulate_project_setup(&SetupSimRequest {
                project: &vc_proj,
                setup_idx,
                cad_doc: &empty_cad,
                cad_revision: 1,
                cache: &cache,
                kinematics: resolve_kinematics_for_key("linuxcnc", None),
                resolution: SimResolution::Standard,
                cancel: None,
                ..SetupSimRequest::new(&vc_proj, setup_idx, &empty_cad, 1, &cache)
            })
            .unwrap();
            assert!(
                !sim.has_critical_errors(),
                "tutorial 07 (medial_only={medial_only}, setup={setup_idx}) sim errors: {:?}",
                sim.diagnostics
            );
            let grbl_files = post_process_project_setup(&SetupPostRequest {
                project: &vc_proj,
                setup_idx,
                cad_doc: &empty_cad,
                cad_revision: 1,
                cache: &cache,
                post_profile: &grbl,
                project_label: &vc_proj.project_name,
                program_stem: "07_vcarve",
            })
            .unwrap();
            if medial_only {
                assert_eq!(grbl_files.len(), 1);
            } else {
                assert_eq!(
                    grbl_files.len(),
                    2,
                    "GRBL must split Two-Stage V-Carve into Stage 1 clearing + Stage 2 V-bit files"
                );
            }
        }
    }
}

#[test]
fn sculpted_mesh_dome_3d_adaptive_and_waterline_roundtrips_simulates_and_posts_gcode() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::sample_sculpted_dome_stl_bytes;
    use chip_post::builtin_post_profiles;
    use chip_sim::SimResolution;

    let stl_bytes = sample_sculpted_dome_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "sculpted_dome.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let sha = compute_sha256_hex(&stl_bytes);
    let starter = default_starter_tool_library();

    let mut proj =
        build_sculpted_mesh_dome_project("sculpted_dome.stl".to_string(), &sha, &starter.tools);
    assert_eq!(proj.schema_version, 3);
    assert_eq!(proj.setups[0].operations.len(), 3);

    // 1. Deterministic Schema v3 TOML round-trip
    let toml_1 = proj.to_toml_string().unwrap();
    let reparsed = ProjectDocument::from_toml_str(&toml_1).unwrap();
    assert_eq!(toml_1, reparsed.to_toml_string().unwrap());

    // 2. Project validation passes with 0 errors
    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "dome validation errors: {:?}",
        val.diagnostics
    );

    // 3. Parallel generation & 5-rule heightmap simulation pass with 0 critical errors
    let mut cache = ToolpathCache::new(16);
    let batch = common::run_generate_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(batch.is_ok(), "dome generation errors: {:?}", batch.errors);
    assert_eq!(batch.generated.len(), 3);

    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: resolve_kinematics_for_key("grbl", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert!(
        !sim.has_critical_errors(),
        "Sculpted Dome sample must pass simulation with 0 critical errors, got: {:#?}",
        sim.diagnostics
    );

    // 4. Both GRBL (3 split tool files: T1 Flat + T4 Ø6mm Ball + T11 Ø3mm Ball) and LinuxCNC (1 ATC file) post cleanly
    let profiles = builtin_post_profiles();
    let grbl = profiles.iter().find(|p| p.id == "grbl").unwrap();
    let linuxcnc = profiles.iter().find(|p| p.id == "linuxcnc").unwrap();

    let grbl_files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        post_profile: grbl,
        project_label: &proj.project_name,
        program_stem: "sculpted_dome",
    })
    .unwrap();
    assert_eq!(
        grbl_files.len(),
        3,
        "GRBL must split T1 Adaptive3D, T4 Waterline3D, and T11 Pencil3D into 3 separate .nc files"
    );

    let lcnc_files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        post_profile: linuxcnc,
        project_label: &proj.project_name,
        program_stem: "sculpted_dome",
    })
    .unwrap();
    assert_eq!(lcnc_files.len(), 1);
    assert!(lcnc_files[0].content.contains("M6"));
}

#[test]
fn relief_wave_mesh_sample_round_trips_simulates_and_posts_cleanly() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::sample_relief_wave_obj_text;
    use chip_post::builtin_post_profiles;
    use chip_sim::SimResolution;

    let obj_text = sample_relief_wave_obj_text();
    let obj_bytes = obj_text.as_bytes();
    let cad_doc =
        load_mesh_cad_document("relief_wave.obj", obj_bytes, &MeshImportOptions::default())
            .unwrap();
    let sha = compute_sha256_hex(obj_bytes);
    let starter = default_starter_tool_library();

    let mut proj =
        build_relief_wave_mesh_project("relief_wave.obj".to_string(), &sha, &starter.tools);
    assert_eq!(proj.schema_version, 3);
    assert_eq!(proj.setups[0].operations.len(), 3);

    // 1. Deterministic Schema v3 TOML round-trip
    let toml_1 = proj.to_toml_string().unwrap();
    let reparsed = ProjectDocument::from_toml_str(&toml_1).unwrap();
    assert_eq!(toml_1, reparsed.to_toml_string().unwrap());

    // 2. Project validation passes with 0 errors
    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "wave validation errors: {:?}",
        val.diagnostics
    );

    // 3. Generation & 5-rule heightmap simulation pass with 0 critical errors
    let mut cache = ToolpathCache::new(16);
    let batch = common::run_generate_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(batch.is_ok(), "wave generation errors: {:?}", batch.errors);
    assert_eq!(batch.generated.len(), 3);

    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: resolve_kinematics_for_key("grbl", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert!(
        !sim.has_critical_errors(),
        "Relief Wave sample must pass simulation with 0 critical errors, got: {:#?}",
        sim.diagnostics
    );

    // 4. Both GRBL (2 split tool files: T1 Flat + T4 Ball) and LinuxCNC post cleanly
    let profiles = builtin_post_profiles();
    let grbl = profiles.iter().find(|p| p.id == "grbl").unwrap();
    let linuxcnc = profiles.iter().find(|p| p.id == "linuxcnc").unwrap();

    let grbl_files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        post_profile: grbl,
        project_label: &proj.project_name,
        program_stem: "relief_wave",
    })
    .unwrap();
    assert_eq!(
        grbl_files.len(),
        2,
        "GRBL must split T1 Adaptive3D and T4 Parallel3D/Scallop3D into 2 separate .nc files"
    );

    let lcnc_files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        post_profile: linuxcnc,
        project_label: &proj.project_name,
        program_stem: "relief_wave",
    })
    .unwrap();
    assert_eq!(lcnc_files.len(), 1);
    assert!(lcnc_files[0].content.contains("M6"));
}

#[test]
fn tutorial_3d_surfacing_projects_roundtrip_simulate_crash_free_and_post() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::{sample_relief_wave_obj_text, sample_sculpted_dome_stl_bytes};
    use chip_post::builtin_post_profiles;
    use chip_sim::SimResolution;

    let starter = default_starter_tool_library();
    let profiles = builtin_post_profiles();
    let grbl = profiles.iter().find(|p| p.id == "grbl").unwrap();
    let linuxcnc = profiles.iter().find(|p| p.id == "linuxcnc").unwrap();

    // ── Tutorial 08: 3D Adaptive Roughing & Waterline / Z-Level (08-sculpted-dome.stl) ──
    let dome_bytes = sample_sculpted_dome_stl_bytes();
    let dome_doc = load_mesh_cad_document(
        "08-sculpted-dome.stl",
        &dome_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let dome_sha = compute_sha256_hex(&dome_bytes);
    let mut proj_08 = build_tutorial_3d_adaptive_waterline_project(
        "08-sculpted-dome.stl".to_string(),
        &dome_sha,
        &starter.tools,
    );
    assert_eq!(proj_08.schema_version, 3);
    assert_eq!(proj_08.sketches.len(), 1);
    assert_eq!(proj_08.setups[0].operations.len(), 2);

    let toml_08_a = proj_08.to_toml_string().unwrap();
    let toml_08_b = ProjectDocument::from_toml_str(&toml_08_a)
        .unwrap()
        .to_toml_string()
        .unwrap();
    assert_eq!(toml_08_a, toml_08_b);

    let val_08 = validate_project(&proj_08, None, Some(&dome_doc));
    assert!(
        val_08.is_valid(),
        "Tutorial 08 validation errors: {:?}",
        val_08.diagnostics
    );

    let mut cache_08 = ToolpathCache::new(16);
    let batch_08 = common::run_generate_blocking(&mut proj_08, &dome_doc, &mut cache_08, 1);
    assert!(
        batch_08.is_ok(),
        "Tutorial 08 generation errors: {:?}",
        batch_08.errors
    );
    assert_eq!(batch_08.generated.len(), 2);

    let sim_08 = simulate_project_setup(&SetupSimRequest {
        project: &proj_08,
        setup_idx: 0,
        cad_doc: &dome_doc,
        cad_revision: 1,
        cache: &cache_08,
        kinematics: resolve_kinematics_for_key("grbl", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj_08, 0, &dome_doc, 1, &cache_08)
    })
    .unwrap();
    assert_eq!(
        sim_08.critical_error_count(),
        0,
        "Tutorial 08 must simulate crash-free with 0 critical errors, got: {:#?}",
        sim_08.diagnostics
    );

    let grbl_08 = post_process_project_setup(&SetupPostRequest {
        project: &proj_08,
        setup_idx: 0,
        cad_doc: &dome_doc,
        cad_revision: 1,
        cache: &cache_08,
        post_profile: grbl,
        project_label: &proj_08.project_name,
        program_stem: "08_adaptive_waterline",
    })
    .unwrap();
    assert_eq!(
        grbl_08.len(),
        2,
        "GRBL must split T1 Adaptive3D and T4 Waterline3D into 2 separate .nc files"
    );

    let lcnc_08 = post_process_project_setup(&SetupPostRequest {
        project: &proj_08,
        setup_idx: 0,
        cad_doc: &dome_doc,
        cad_revision: 1,
        cache: &cache_08,
        post_profile: linuxcnc,
        project_label: &proj_08.project_name,
        program_stem: "08_adaptive_waterline",
    })
    .unwrap();
    assert_eq!(lcnc_08.len(), 1);
    assert!(lcnc_08[0].content.contains("M6"));

    // ── Tutorial 09: 3D Surface Finishing (09-relief-wave.obj) ──
    let wave_text = sample_relief_wave_obj_text();
    let wave_bytes = wave_text.as_bytes();
    let wave_doc = load_mesh_cad_document(
        "09-relief-wave.obj",
        wave_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let wave_sha = compute_sha256_hex(wave_bytes);
    let mut proj_09 = build_tutorial_3d_surface_finishing_project(
        "09-relief-wave.obj".to_string(),
        &wave_sha,
        &starter.tools,
    );
    assert_eq!(proj_09.schema_version, 3);
    assert_eq!(proj_09.setups[0].operations.len(), 3);

    let toml_09_a = proj_09.to_toml_string().unwrap();
    let toml_09_b = ProjectDocument::from_toml_str(&toml_09_a)
        .unwrap()
        .to_toml_string()
        .unwrap();
    assert_eq!(toml_09_a, toml_09_b);

    let val_09 = validate_project(&proj_09, None, Some(&wave_doc));
    assert!(
        val_09.is_valid(),
        "Tutorial 09 validation errors: {:?}",
        val_09.diagnostics
    );

    let mut cache_09 = ToolpathCache::new(16);
    let batch_09 = common::run_generate_blocking(&mut proj_09, &wave_doc, &mut cache_09, 1);
    assert!(
        batch_09.is_ok(),
        "Tutorial 09 generation errors: {:?}",
        batch_09.errors
    );
    assert_eq!(batch_09.generated.len(), 3);

    let sim_09 = simulate_project_setup(&SetupSimRequest {
        project: &proj_09,
        setup_idx: 0,
        cad_doc: &wave_doc,
        cad_revision: 1,
        cache: &cache_09,
        kinematics: resolve_kinematics_for_key("grbl", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj_09, 0, &wave_doc, 1, &cache_09)
    })
    .unwrap();
    assert_eq!(
        sim_09.critical_error_count(),
        0,
        "Tutorial 09 must simulate crash-free with 0 critical errors, got: {:#?}",
        sim_09.diagnostics
    );

    let grbl_09 = post_process_project_setup(&SetupPostRequest {
        project: &proj_09,
        setup_idx: 0,
        cad_doc: &wave_doc,
        cad_revision: 1,
        cache: &cache_09,
        post_profile: grbl,
        project_label: &proj_09.project_name,
        program_stem: "09_surface_finishing",
    })
    .unwrap();
    assert_eq!(
        grbl_09.len(),
        2,
        "GRBL must split T1 Adaptive3D and T4 Parallel3D/Scallop3D into 2 separate .nc files"
    );

    let lcnc_09 = post_process_project_setup(&SetupPostRequest {
        project: &proj_09,
        setup_idx: 0,
        cad_doc: &wave_doc,
        cad_revision: 1,
        cache: &cache_09,
        post_profile: linuxcnc,
        project_label: &proj_09.project_name,
        program_stem: "09_surface_finishing",
    })
    .unwrap();
    assert_eq!(lcnc_09.len(), 1);
    assert!(lcnc_09[0].content.contains("M6"));
}
