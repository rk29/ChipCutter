#![allow(clippy::unwrap_used, clippy::expect_used)]

//! All-samples crash-free E2E regression suite for Milestone 68's 6 gap-closing built-in sample
//! projects (`feed-opt-pocket`, `flip-jig-softjaws`, `curved-deburr-3d`, `dovetail-rail-keyway`,
//! `svg-badge`, `mesh-3mf-bracket`) plus byte-for-byte verification of checked-in minimal tutorial
//! starter assets under `docs/tutorials/assets/`.

use std::path::PathBuf;

use chip_cad::{
    CadDocument, CadKernel, MeshFormat, MeshImportOptions, MeshUnitKind, MonstertruckKernel,
    load_mesh_cad_document,
};
use chip_cam::{
    DovetailMode, FixedBoxZAlign, FixtureKind, MachiningBoundaryMode, OperationKind,
    OperationRotaryMode, SlotUndercutMode, StockConfig, StrategyParams, UndercutEntryMode,
};
use chip_demos::{
    SampleId, build_aluminum_6063_deep_bore_project, build_curved_deburr_3d_project,
    build_dovetail_rail_keyway_project, build_feed_opt_pocket_project,
    build_flip_jig_softjaws_project, build_indexed_model_bounds_project,
    build_keepout_clamps_project, build_mesh_3mf_bracket_project,
    build_multi_feature_bracket_project, build_multi_setup_oriented_stock_project,
    build_reach_measure_bosses_project, build_rotary_b_axis_fixture_project,
    build_rotary_crankshaft_fixture_project, build_svg_badge_sign_project,
    build_triple_helix_overhang_project, build_yup_stl_rescue_project,
};
use chip_fixtures::{
    sample_curved_deburr_overhang_step_bytes, sample_dovetail_rail_keyway_step_bytes,
    sample_eccentric_crankshaft_stl_bytes, sample_indexed_4sided_bar_step_bytes,
    sample_keepout_clamp_plate_step_bytes, sample_multibody_oriented_part_step_bytes,
    sample_overhang_flange_step, sample_reach_measure_bosses_step_bytes,
    sample_rotary_shaft_stl_bytes, sample_sculpted_mount_3mf_bytes,
    sample_sloped_boss_stepped_pocket_step, sample_svg_badge_bytes,
    sample_triple_helix_loft_stl_bytes, sample_undercut_deburr_block_step,
    tutorial_adaptive_pocket_step, tutorial_contour_plate_step, tutorial_yup_bracket_stl_bytes,
};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_post::builtin_post_profiles;
use chip_project::{
    ProjectDocument, SetupPostRequest, SetupSimRequest, ToolpathCache, compute_sha256_hex,
    generate_project_blocking, post_process_project_setup, resolve_kinematics_for_key,
    simulate_all_setups, simulate_project_setup, validate_project,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimIssueKind, SimResolution};
use chip_tools::default_starter_tool_library;

fn assert_posts_cleanly(
    proj: &ProjectDocument,
    cad_doc: &CadDocument,
    cache: &ToolpathCache,
    setup_idx: usize,
    expected_wcs: &str,
    stem: &str,
) -> (String, String) {
    let profiles = builtin_post_profiles();
    let grbl = profiles.iter().find(|p| p.id == "grbl").unwrap();
    let linuxcnc = profiles.iter().find(|p| p.id == "linuxcnc").unwrap();

    let mut outputs = Vec::new();
    for profile in [grbl, linuxcnc] {
        let files = post_process_project_setup(&SetupPostRequest {
            project: proj,
            setup_idx,
            cad_doc,
            cad_revision: 1,
            cache,
            post_profile: profile,
            project_label: &proj.project_name,
            program_stem: stem,
        })
        .unwrap_or_else(|e| panic!("{stem} setup {setup_idx} {} post failed: {e}", profile.id));
        assert!(
            !files.is_empty(),
            "{stem} setup {setup_idx} {} emitted no G-code files",
            profile.id
        );
        let combined: String = files.iter().map(|f| f.content.as_str()).collect();
        assert!(
            combined.contains(expected_wcs),
            "{stem} setup {setup_idx} {} missing {expected_wcs}",
            profile.id
        );
        assert!(
            combined.contains("G0"),
            "{stem} setup {setup_idx} {} missing G0 rapid",
            profile.id
        );
        assert!(
            combined.contains("G1"),
            "{stem} setup {setup_idx} {} missing G1 feed",
            profile.id
        );
        assert!(
            !combined.contains("NaN") && !combined.contains("inf") && !combined.contains("INF"),
            "{stem} setup {setup_idx} {} contains non-finite numeric output",
            profile.id
        );
        outputs.push(combined);
    }
    (outputs.remove(0), outputs.remove(0))
}

fn assert_toml_roundtrip_deterministic(proj: &ProjectDocument) {
    let toml_a = proj.to_toml_string().unwrap();
    let reparsed = ProjectDocument::from_toml_str(&toml_a).unwrap();
    assert_eq!(toml_a, reparsed.to_toml_string().unwrap());
}

/// `feed-opt-pocket`: Engagement-aware `FeedOptimizationConfig` produces `min_feed < max_feed`,
/// `0` critical errors, gouge-free stock removal, and clean GRBL + LinuxCNC G-code.
#[test]
fn sample_feed_opt_pocket_e2e_modulated_feed_and_zero_errors() {
    let step = tutorial_adaptive_pocket_step().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "20-feed-opt-pocket.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(step.as_bytes());
    let starter = default_starter_tool_library();

    let mut proj = build_feed_opt_pocket_project(
        &cad_doc,
        "20-feed-opt-pocket.step".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.setups.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 2);
    assert!(
        proj.setups[0]
            .operations
            .iter()
            .all(|op| op.passes.feed_optimization.enabled)
    );
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "feed-opt-pocket validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "feed-opt-pocket generation: {:?}",
        batch.errors
    );

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();

    assert_eq!(
        sim.critical_error_count(),
        0,
        "feed-opt-pocket critical errors: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.timeline.feed_modulated_segments > 0,
        "expected feed-modulated segments on feed-opt-pocket"
    );
    assert!(
        sim.timeline.min_cutting_feed_mm_min + 1.0 < sim.timeline.max_cutting_feed_mm_min,
        "expected min_feed < max_feed: min={:.1}, max={:.1}",
        sim.timeline.min_cutting_feed_mm_min,
        sim.timeline.max_cutting_feed_mm_min
    );

    let err = sim.error_report.as_ref().unwrap();
    assert!(
        err.max_gouge_mm <= 0.02,
        "feed-opt-pocket max_gouge_mm {:.4} > 0.02",
        err.max_gouge_mm
    );

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "feed_opt_pocket");
}

/// `flip-jig-softjaws`: Spoilboard + Flip-Jig `TwoOnAxis` registration pins (`CylinderKeepOut`
/// + poka-yoke) + Setup 2 `180°` flip carryover + Setup 3 generated Auto Soft-Jaw machining setup.
#[test]
fn sample_flip_jig_softjaws_e2e_carryover_pins_and_soft_jaws() {
    let step = tutorial_contour_plate_step().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "02-contour-plate.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(step.as_bytes());
    let starter = default_starter_tool_library();

    let mut proj = build_flip_jig_softjaws_project(
        &cad_doc,
        "02-contour-plate.step".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(
        proj.setups.len(),
        3,
        "expected 3 setups (Op1 + Flip Op2 + Auto Soft-Jaws)"
    );
    assert!(
        proj.setups[0]
            .fixtures
            .iter()
            .any(|f| matches!(f.kind, FixtureKind::Spoilboard { .. })),
        "Setup 1 must include a Spoilboard fixture"
    );
    assert_eq!(
        proj.setups[1].carryover_from_setup_id.as_deref(),
        Some("setup_1")
    );
    let pin_keepouts = proj.setups[1]
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::CylinderKeepOut { .. }))
        .count();
    assert_eq!(
        pin_keepouts, 2,
        "Setup 2 must have 2 TwoOnAxis CylinderKeepOut pin fixtures"
    );
    assert_eq!(
        proj.setups[2].operations.len(),
        3,
        "Setup 3 Auto Soft-Jaw machining setup must have 3 operations"
    );
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "flip-jig-softjaws validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(64);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "flip-jig-softjaws generation: {:?}",
        batch.errors
    );

    // Simulate Setups 1 & 2 via sequential Tri-Dexel carryover (and Setup 3 soft jaws)
    let sims = simulate_all_setups(&chip_project::AllSetupsSimRequest {
        project: &proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        project_dir: None,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: Default::default(),
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims.len(), 3);
    for (idx, sim) in sims.iter().enumerate() {
        assert_eq!(
            sim.critical_error_count(),
            0,
            "flip-jig-softjaws Setup #{} had critical errors: {:#?}",
            idx + 1,
            sim.diagnostics
        );
    }
    assert!(
        sims[1].carried_over_from_setup.is_some(),
        "Setup 2 must report carried_over_from_setup"
    );
    let s2_t0_vol = sims[1].reconstruct_stock_at_time(0.0).compute_volume_mm3();
    assert!(
        (s2_t0_vol - sims[0].remaining_stock_volume_mm3).abs() < 1.5,
        "Setup 2 t=0 vol ({s2_t0_vol:.1}) != Setup 1 end vol ({:.1})",
        sims[0].remaining_stock_volume_mm3
    );

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "flip_jig_s1");
    assert_posts_cleanly(&proj, &cad_doc, &cache, 1, "G55", "flip_jig_s2");
    assert_posts_cleanly(&proj, &cad_doc, &cache, 2, "G56", "flip_jig_s3_softjaws");
}

/// `curved-deburr-3d`: Non-planar sloped arch + stepped boss wall trim + underside overhang lip
/// exercising `Deburr3D` across `ChamferMill`, `BallEndmill`, and `LollipopEndmill` with exact
/// CPU/GPU Tri-Dexel parity and `0` critical errors.
#[test]
fn sample_curved_deburr_3d_e2e_three_cutters_and_cpu_gpu_tridexel_parity() {
    let step_bytes = sample_curved_deburr_overhang_step_bytes().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "sample_curved_deburr_overhang.step",
            &step_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(&step_bytes);
    let starter = default_starter_tool_library();

    let mut proj = build_curved_deburr_3d_project(
        &cad_doc,
        "sample_curved_deburr_overhang.step".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.setups.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 6);
    let deburr_count = proj.setups[0]
        .operations
        .iter()
        .filter(|op| op.kind == OperationKind::Deburr3D)
        .count();
    assert_eq!(
        deburr_count, 3,
        "curved-deburr-3d must contain 3 Deburr3D ops (ChamferMill, BallEndmill, Lollipop)"
    );
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "curved-deburr-3d validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(64);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "curved-deburr-3d generation: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 6);

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim_cpu = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    let sim_gpu = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Auto,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();

    for (label, sim) in [("CPU", &sim_cpu), ("Auto/GPU", &sim_gpu)] {
        assert_eq!(
            sim.critical_error_count(),
            0,
            "curved-deburr-3d ({label}) critical errors: {:#?}",
            sim.diagnostics
        );
        let err = sim.error_report.as_ref().unwrap();
        assert!(
            err.in_tolerance_surface_pct >= 90.0,
            "curved-deburr-3d ({label}) In-Tol {:.2}% < 90%",
            err.in_tolerance_surface_pct
        );
    }

    let rel_vol = (sim_gpu.removed_volume_mm3 - sim_cpu.removed_volume_mm3).abs()
        / sim_cpu.removed_volume_mm3.max(1.0);
    assert!(
        rel_vol < 0.005,
        "curved-deburr-3d CPU/GPU removed volume parity mismatch: cpu={:.2}, gpu={:.2}",
        sim_cpu.removed_volume_mm3,
        sim_gpu.removed_volume_mm3
    );

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "curved_deburr_3d");
}

/// `dovetail-rail-keyway`: Facing -> Ø8 mm Entry Bore -> Blind Keyway (`EntryBoreCenter`) ->
/// External `60°` Dovetail Rail (`DovetailMode::ExternalRail`) with CPU/GPU Tri-Dexel parity
/// and `0` critical errors.
#[test]
fn sample_dovetail_rail_keyway_e2e_external_rail_entry_bore_and_cpu_gpu_parity() {
    let step_bytes = sample_dovetail_rail_keyway_step_bytes().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "sample_dovetail_rail_keyway.step",
            &step_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(&step_bytes);
    let starter = default_starter_tool_library();

    let mut proj = build_dovetail_rail_keyway_project(
        &cad_doc,
        "sample_dovetail_rail_keyway.step".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.setups.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 4);
    assert!(matches!(
        proj.setups[0].operations[2].strategy,
        Some(StrategyParams::SlotUndercut(ref p))
            if p.mode == SlotUndercutMode::Keyway
                && p.entry_mode == UndercutEntryMode::EntryBoreCenter
    ));
    assert!(matches!(
        proj.setups[0].operations[3].strategy,
        Some(StrategyParams::Dovetail(ref p)) if p.mode == DovetailMode::ExternalRail
    ));
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "dovetail-rail-keyway validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(64);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "dovetail-rail-keyway generation: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 4);

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim_cpu = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Fine,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    let sim_gpu = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Fine,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Auto,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();

    for (label, sim) in [("CPU", &sim_cpu), ("Auto/GPU", &sim_gpu)] {
        assert_eq!(
            sim.critical_error_count(),
            0,
            "dovetail-rail-keyway ({label}) critical errors: {:#?}",
            sim.diagnostics
        );
        let err = sim.error_report.as_ref().unwrap();
        assert!(
            err.max_gouge_mm <= 0.02,
            "dovetail-rail-keyway ({label}) max_gouge_mm {:.4} > 0.02 at {:?} (gouge_vol={:.3}mm³)",
            err.max_gouge_mm,
            err.max_gouge_location_wcs,
            err.gouge_volume_mm3
        );
        assert!(
            err.in_tolerance_surface_pct >= 90.0,
            "dovetail-rail-keyway ({label}) In-Tol {:.2}% < 90%",
            err.in_tolerance_surface_pct
        );
    }

    let rel_vol = (sim_gpu.removed_volume_mm3 - sim_cpu.removed_volume_mm3).abs()
        / sim_cpu.removed_volume_mm3.max(1.0);
    assert!(
        rel_vol < 0.005,
        "dovetail-rail-keyway CPU/GPU removed volume parity mismatch: cpu={:.2}, gpu={:.2}",
        sim_cpu.removed_volume_mm3,
        sim_gpu.removed_volume_mm3
    );

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "dovetail_rail_keyway");
}

/// `svg-badge`: Pure-2D 96 DPI cubic Bézier `.svg` import with counter-islands, Pocket +
/// V-Carve + Contour + Tabs, `0` critical errors, and true `G2`/`G3` biarc G-code emission.
#[test]
fn sample_svg_badge_e2e_biarc_g2_g3_emission_and_zero_errors() {
    let starter = default_starter_tool_library();
    let mut proj = build_svg_badge_sign_project(None, &starter.tools);
    assert!(proj.models.is_empty(), "svg-badge must be a Pure-2D job");
    assert_eq!(proj.sketches.len(), 1);
    assert_eq!(proj.setups.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 3);

    // Verify emblem pocket region carries its nested counter-island
    assert!(
        proj.sketches[0]
            .regions
            .iter()
            .any(|r| r.sub_layer.as_deref() == Some("EMBLEM_POCKET") && r.islands_cw.len() == 1),
        "expected EMBLEM_POCKET region with 1 nested counter-island"
    );
    assert_toml_roundtrip_deterministic(&proj);

    let cad_doc = CadDocument::empty();
    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "svg-badge validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(batch.is_ok(), "svg-badge generation: {:?}", batch.errors);
    assert_eq!(batch.generated.len(), 3);

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "svg-badge critical errors: {:#?}",
        sim.diagnostics
    );

    let (grbl_gcode, linuxcnc_gcode) =
        assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "svg_badge");
    for (dialect, gcode) in [("GRBL", &grbl_gcode), ("LinuxCNC", &linuxcnc_gcode)] {
        assert!(
            gcode.contains("G2 ") || gcode.contains("G3 "),
            "svg-badge {dialect} G-code must emit true circular G2/G3 biarc moves"
        );
    }
}

/// `mesh-3mf-bracket`: Watertight unit-aware `.3mf` mesh import machined with 3D Adaptive
/// Roughing + 3D Constant-Scallop Finishing, `0` critical errors, and clean GRBL/LinuxCNC G-code.
#[test]
fn sample_mesh_3mf_bracket_e2e_watertight_import_and_zero_errors() {
    let mf_bytes = sample_sculpted_mount_3mf_bytes();
    let cad_doc =
        load_mesh_cad_document("08-bracket.3mf", &mf_bytes, &MeshImportOptions::default()).unwrap();
    assert_eq!(cad_doc.meshes.len(), 1);
    assert_eq!(cad_doc.meshes[0].format, MeshFormat::ThreeMf);
    assert_eq!(cad_doc.meshes[0].applied_unit, MeshUnitKind::Millimeter);
    assert!(cad_doc.meshes[0].diagnostics.is_watertight);
    assert_eq!(cad_doc.meshes[0].diagnostics.open_boundary_edges, 0);

    let sha = compute_sha256_hex(&mf_bytes);
    let starter = default_starter_tool_library();
    let mut proj =
        build_mesh_3mf_bracket_project("08-bracket.3mf".to_string(), &sha, &starter.tools);
    assert_eq!(proj.setups.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 2);
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "mesh-3mf-bracket validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "mesh-3mf-bracket generation: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 2);

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "mesh-3mf-bracket critical errors: {:#?}",
        sim.diagnostics
    );
    let err = sim.error_report.as_ref().unwrap();
    assert!(
        err.max_gouge_mm <= 0.03,
        "mesh-3mf-bracket max_gouge_mm {:.4} > 0.03",
        err.max_gouge_mm
    );

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "mesh_3mf_bracket");
}

/// `keepout-clamps`: Shared Avoid / Keep-Out region bundling two overhanging `ToeClamp` fixtures
/// and a 2D sketched central boss keep-out shared across Facing, 3D Adaptive (`ModelBoundingBox` +
/// signed offsets), and 3D Parallel Finish, plus `Contour2D` with `avoid_all_fixtures = true` —
/// verified `0` critical errors, `0` `FixtureCollision`, `0` `TargetModelGouge`, `0` `RapidIntoStock`.
#[test]
fn sample_keepout_clamps_e2e_shared_avoid_and_zero_fixture_collisions() {
    let step_bytes = sample_keepout_clamp_plate_step_bytes().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "sample_keepout_clamp_plate.step",
            &step_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(&step_bytes);
    let starter = default_starter_tool_library();

    let mut proj = build_keepout_clamps_project(
        &cad_doc,
        "sample_keepout_clamp_plate.step".to_string(),
        &sha,
        &starter.tools,
    );

    assert_eq!(proj.setups.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 4);
    assert_eq!(proj.avoid_regions.len(), 1);
    assert_eq!(proj.avoid_regions[0].id, "avoid_clamps_boss");
    assert_eq!(proj.avoid_regions[0].fixture_ids.len(), 2);
    assert_eq!(proj.avoid_regions[0].selections.len(), 1);

    let shared_users = proj.setups[0]
        .operations
        .iter()
        .filter(|op| {
            op.avoid
                .shared_region_ids
                .iter()
                .any(|id| id == "avoid_clamps_boss")
        })
        .count();
    assert_eq!(
        shared_users, 3,
        "expected exactly 3 operations linked to shared keep-out 'avoid_clamps_boss'"
    );
    assert!(
        proj.setups[0].operations[3].avoid.avoid_all_fixtures,
        "Op 4 Contour2D must enable avoid_all_fixtures"
    );
    assert!(matches!(
        proj.setups[0].operations[1].strategy,
        Some(StrategyParams::Adaptive3D(ref p))
            if p.boundary.boundary_mode == MachiningBoundaryMode::ModelBoundingBox
                && p.boundary.model_bounds_offset_x_neg.value_mm < 0.0
                && p.boundary.model_bounds_offset_y_pos.value_mm > 0.0
    ));
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "keepout-clamps validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(64);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "keepout-clamps generation: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 4);

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();

    assert_eq!(
        sim.critical_error_count(),
        0,
        "keepout-clamps critical errors: {:#?}",
        sim.diagnostics
    );
    for kind in [
        SimIssueKind::FixtureCollision,
        SimIssueKind::TargetModelGouge,
        SimIssueKind::RapidIntoStock,
    ] {
        assert!(
            !sim.diagnostics.iter().any(|d| d.kind == kind),
            "keepout-clamps reported unexpected {kind:?}: {:#?}",
            sim.diagnostics
        );
    }

    let err = sim.error_report.as_ref().unwrap();
    assert!(
        err.max_gouge_mm <= 0.02,
        "keepout-clamps max_gouge_mm {:.4} > 0.02",
        err.max_gouge_mm
    );

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "keepout_clamps");
}

/// `indexed-model-bounds`: 4-sided sculpted STEP bar in `FixedBox` with `FixedBoxZAlign::CenterZ`
/// on an `X`/`A` `Indexed3Plus1` rotary setup with `-X` chuck, exercising `ModelBoundingBox` with
/// both negative (`-X = -1.0 mm` chuck margin) and positive (`+X = +2.0 mm`, `±Y = +1.5 mm`)
/// per-side offsets across `0°`, `90°`, `180°`, and `270°` — verified `0` crashes, `0` gouges,
/// `0` chuck collisions, and clean 4-axis G-code.
#[test]
fn sample_indexed_model_bounds_e2e_center_z_offsets_and_zero_errors() {
    let step_bytes = sample_indexed_4sided_bar_step_bytes().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "sample_indexed_4sided_bar.step",
            &step_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(&step_bytes);
    let starter = default_starter_tool_library();

    let mut proj = build_indexed_model_bounds_project(
        "sample_indexed_4sided_bar.step".to_string(),
        &sha,
        &starter.tools,
    );

    assert_eq!(proj.setups.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 4);
    assert!(matches!(
        proj.setups[0].stock,
        StockConfig::FixedBox {
            z_align: FixedBoxZAlign::CenterZ,
            ..
        }
    ));

    let expected_angles = [0.0_f64, 90.0, 180.0, 270.0];
    for (op, expected_deg) in proj.setups[0].operations.iter().zip(expected_angles) {
        assert!(matches!(
            op.rotary,
            OperationRotaryMode::Indexed3Plus1 { angle_deg } if (angle_deg - expected_deg).abs() < 1e-6
        ));
        let boundary = match op.strategy.as_ref() {
            Some(StrategyParams::Adaptive3D(p)) => &p.boundary,
            Some(StrategyParams::Parallel3D(p)) => &p.boundary,
            other => panic!("unexpected strategy on {}: {other:?}", op.id),
        };
        assert_eq!(
            boundary.boundary_mode,
            MachiningBoundaryMode::ModelBoundingBox
        );
        assert!(
            boundary.model_bounds_offset_x_neg.value_mm < 0.0,
            "expected negative -X offset on {} for chuck clearance",
            op.id
        );
        assert!(
            boundary.model_bounds_offset_x_pos.value_mm > 0.0
                && boundary.model_bounds_offset_y_neg.value_mm > 0.0
                && boundary.model_bounds_offset_y_pos.value_mm > 0.0,
            "expected positive +X / ±Y offsets on {}",
            op.id
        );
    }
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "indexed-model-bounds validation: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(64);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "indexed-model-bounds generation: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 4);

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();

    assert_eq!(
        sim.critical_error_count(),
        0,
        "indexed-model-bounds critical errors: {:#?}",
        sim.diagnostics
    );
    for kind in [
        SimIssueKind::FixtureCollision,
        SimIssueKind::TargetModelGouge,
        SimIssueKind::RapidIntoStock,
    ] {
        assert!(
            !sim.diagnostics.iter().any(|d| d.kind == kind),
            "indexed-model-bounds reported unexpected {kind:?}: {:#?}",
            sim.diagnostics
        );
    }

    let err = sim.error_report.as_ref().unwrap();
    assert!(
        err.max_gouge_mm <= 0.02,
        "indexed-model-bounds max_gouge_mm {:.4} > 0.02",
        err.max_gouge_mm
    );

    // Post-process using linuxcnc_4axis to verify A-axis indexing G-code
    let profiles = builtin_post_profiles();
    let lcnc4 = profiles.iter().find(|p| p.id == "linuxcnc_4axis").unwrap();
    let files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        post_profile: lcnc4,
        project_label: &proj.project_name,
        program_stem: "indexed_model_bounds",
    })
    .unwrap();
    let combined: String = files.iter().map(|f| f.content.as_str()).collect();
    assert!(combined.contains("G54"), "missing G54");
    assert!(combined.contains("A90"), "missing A90 index move");
    assert!(combined.contains("A180"), "missing A180 index move");
    assert!(combined.contains("A270"), "missing A270 index move");
    assert!(
        !combined.contains("NaN") && !combined.contains("inf") && !combined.contains("INF"),
        "indexed-model-bounds 4-axis G-code contains non-finite numeric output"
    );
}

/// `fixture-plate-dowel-flip`: 3-setup Vise Dowel-Prep -> SMW 20mm Fixture Plate Op 1 (probed
/// Pin 1 WCS @ Plate Top, localized facing, perimeter tabs) -> 180° Flipped Plate Op 2 carryover.
#[test]
fn sample_fixture_plate_dowel_flip_validates_generates_simulates_and_posts_cleanly() {
    let step_text = chip_fixtures::sample_machined_plate_step().unwrap();
    let step_bytes = step_text.as_bytes();
    let sha = compute_sha256_hex(step_bytes);
    let cad_doc = MonstertruckKernel
        .load_step_bytes("sample_machined_plate.step", step_bytes, 0.05)
        .unwrap();
    let tools = default_starter_tool_library().tools;

    let mut proj = chip_demos::build_fixture_plate_dowel_flip_project(
        &cad_doc,
        "sample_machined_plate.step".to_string(),
        &sha,
        &tools,
    );
    assert_eq!(
        proj.setups.len(),
        3,
        "expected Vise Prep + Plate Op 1 + Flipped Plate Op 2"
    );

    // Verify SMW 20 mm plate defaults to StaggeredCombined AND Setup 1 & Setup 2 clamps sit on
    // opposite ends / opposite sides (u_0 · u_1 < -0.5) rather than both on the same end.
    for setup_idx in [1usize, 2usize] {
        let plate = proj.setups[setup_idx]
            .fixtures
            .iter()
            .find_map(|f| match &f.kind {
                chip_cam::FixtureKind::FixturePlate {
                    hole_pattern,
                    clamps,
                    ..
                } => Some((*hole_pattern, clamps)),
                _ => None,
            })
            .expect("fixture-plate sample setup must include FixturePlate");
        assert_eq!(
            plate.0,
            chip_cam::FixtureGridPattern::StaggeredCombined,
            "Setup #{setup_idx} SMW 20mm plate must default to StaggeredCombined"
        );
        assert_eq!(
            plate.1.len(),
            2,
            "Setup #{setup_idx} sample should place 2 balanced clamps"
        );
        let u0 = chip_math::DVec2::new(
            plate.1[0].yaw_deg.to_radians().cos(),
            plate.1[0].yaw_deg.to_radians().sin(),
        );
        let u1 = chip_math::DVec2::new(
            plate.1[1].yaw_deg.to_radians().cos(),
            plate.1[1].yaw_deg.to_radians().sin(),
        );
        let dot = u0.dot(u1);
        assert!(
            dot < -0.5,
            "Setup #{setup_idx} sample clamps must sit on opposite ends/sides (u0·u1 = {dot:.3}, yaws = [{:.1}°, {:.1}°], grids = [{:?}, {:?}])",
            plate.1[0].yaw_deg,
            plate.1[1].yaw_deg,
            plate.1[0].bolt_grid,
            plate.1[1].bolt_grid,
        );
    }

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert_eq!(
        val.error_count(),
        0,
        "fixture-plate-dowel-flip validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(64);
    let gen_rep = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        gen_rep.errors.is_empty(),
        "fixture-plate-dowel-flip generation errors: {:?}",
        gen_rep.errors
    );

    let sims = chip_project::simulate_all_setups(&chip_project::AllSetupsSimRequest {
        project: &mut proj,
        project_dir: None,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &mut cache,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        verify_config: chip_sim::SimVerificationConfig::default(),
        backend_choice: SimComputeBackendChoice::Cpu,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims.len(), 3);
    for (idx, sim) in sims.iter().enumerate() {
        assert_eq!(
            sim.critical_error_count(),
            0,
            "fixture-plate-dowel-flip Setup #{idx} critical errors: {:#?}",
            sim.diagnostics
        );
    }

    let profiles = builtin_post_profiles();
    let grbl = profiles.iter().find(|p| p.id == "grbl").unwrap();
    let files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 1,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        post_profile: grbl,
        project_label: &proj.project_name,
        program_stem: "fixture_plate_op1",
    })
    .unwrap();
    assert!(!files.is_empty());
    for f in &files {
        assert!(
            f.max_line_chars <= 80,
            "GRBL line > 80 chars in {}",
            f.filename
        );
        assert!(f.content.contains("Datum Pin:"), "missing Datum Pin header");
        assert!(
            f.content.contains("PROBE DATUM SETUP"),
            "missing opt-in probe macro"
        );
    }
}

/// Verify all 6 minimal tutorial starter assets checked in under `docs/tutorials/assets/`
/// match their programmatic generators byte-for-byte.
#[test]
fn checked_in_m68_tutorial_starter_assets_match_generators_byte_for_byte() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs")
        .join("tutorials")
        .join("assets");

    let expected: Vec<(&str, Vec<u8>)> = vec![
        (
            "20-feed-opt-pocket.step",
            tutorial_adaptive_pocket_step().unwrap().into_bytes(),
        ),
        (
            "21-sloped-boss-deburr.step",
            sample_sloped_boss_stepped_pocket_step()
                .unwrap()
                .into_bytes(),
        ),
        (
            "21-overhang-flange.step",
            sample_overhang_flange_step().unwrap().into_bytes(),
        ),
        (
            "22-undercut-deburr-block.step",
            sample_undercut_deburr_block_step().unwrap().into_bytes(),
        ),
        ("13-badge-logo.svg", sample_svg_badge_bytes()),
        ("08-bracket.3mf", sample_sculpted_mount_3mf_bytes()),
    ];

    for (filename, gen_bytes) in expected {
        let path = assets_dir.join(filename);
        let disk_bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("missing tutorial starter asset {}: {e}", path.display()));
        assert_eq!(
            disk_bytes,
            gen_bytes,
            "checked-in tutorial starter asset {} differs from programmatic generator",
            path.display()
        );
    }
}

fn extract_rotary_axis_words(gcode: &str, axis_letter: char) -> Vec<f64> {
    let mut values = Vec::new();
    for line in gcode.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('(') || trimmed.starts_with(';') {
            continue;
        }
        let code_part = trimmed.split(['(', ';']).next().unwrap_or(trimmed);
        for tok in code_part.split_whitespace() {
            if let Some(rest) = tok.strip_prefix(axis_letter)
                && let Ok(val) = rest.parse::<f64>()
                && val.is_finite()
            {
                values.push(val);
            }
        }
    }
    values
}

fn assert_rotary_posts_cleanly(
    proj: &ProjectDocument,
    cad_doc: &CadDocument,
    cache: &ToolpathCache,
    setup_idx: usize,
    expected_wcs: &str,
    expected_axis_word: char,
    stem: &str,
) -> (String, String) {
    let profiles = builtin_post_profiles();
    let grbl4 = profiles.iter().find(|p| p.id == "grblhal_4axis").unwrap();
    let linux4 = profiles.iter().find(|p| p.id == "linuxcnc_4axis").unwrap();

    let mut outputs = Vec::new();
    for profile in [grbl4, linux4] {
        let files = post_process_project_setup(&SetupPostRequest {
            project: proj,
            setup_idx,
            cad_doc,
            cad_revision: 1,
            cache,
            post_profile: profile,
            project_label: &proj.project_name,
            program_stem: stem,
        })
        .unwrap_or_else(|e| panic!("{stem} setup {setup_idx} {} post failed: {e}", profile.id));
        assert!(!files.is_empty());
        let combined: String = files.iter().map(|f| f.content.as_str()).collect();
        assert!(
            combined.contains(expected_wcs),
            "{stem} {} missing {expected_wcs}",
            profile.id
        );
        assert!(
            combined.contains("G0") && combined.contains("G1"),
            "{stem} {} missing G0/G1 motion",
            profile.id
        );
        assert!(
            !combined.contains("NaN") && !combined.contains("inf") && !combined.contains("INF"),
            "{stem} {} contains non-finite numeric output",
            profile.id
        );
        let has_axis_word = combined.lines().any(|line| {
            let trimmed = line.trim();
            !trimmed.starts_with('(')
                && !trimmed.starts_with(';')
                && trimmed.split_whitespace().any(|tok| {
                    tok.starts_with(expected_axis_word)
                        && tok[1..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_digit() || c == '-')
                })
        });
        assert!(
            has_axis_word,
            "{stem} {} did not emit any '{expected_axis_word}' rotary axis motion words!",
            profile.id
        );
        outputs.push(combined);
    }
    (outputs.remove(0), outputs.remove(0))
}

/// M132 #1 (`rotary-crankshaft-fixture`): Eccentric crankshaft in `80x40x40 mm` box stock with
/// `-X` holding stub, `CarveraAir4thAxis` 4-jaw `RotaryModule` + tailstock, `epoxy-tooling-board`
/// + `Auto (Derived)`, Tri-Dexel verification with `0` crashes, `0` gouges, `0` fixture collisions,
///   and intact `-X` holding stub metrology.
#[test]
fn sample_rotary_crankshaft_fixture_e2e_tridexel_and_zero_fixture_collisions() {
    let _ = build_multi_feature_bracket_project;
    let stl = sample_eccentric_crankshaft_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "29-eccentric-crankshaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let sha = compute_sha256_hex(&stl);
    let starter = default_starter_tool_library();

    let mut proj = build_rotary_crankshaft_fixture_project(
        "29-eccentric-crankshaft.stl".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.machine_id.as_deref(), Some("carvera-air"));
    assert_eq!(proj.setups[0].operations.len(), 2);
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "rotary-crankshaft-fixture validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "rotary-crankshaft-fixture generation errors: {:?}",
        batch.errors
    );

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();

    let fixture_hits = sim
        .diagnostics
        .iter()
        .filter(|d| d.kind == SimIssueKind::FixtureCollision)
        .count();
    assert_eq!(
        fixture_hits, 0,
        "rotary-crankshaft-fixture fixture collisions: {:#?}",
        sim.diagnostics
    );
    assert_eq!(
        sim.critical_error_count(),
        0,
        "rotary-crankshaft-fixture critical errors: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.removed_volume_mm3 > 10_000.0,
        "expected substantial material removal on box-stock crankshaft, got {:.1} mm^3",
        sim.removed_volume_mm3
    );
    let err = sim
        .error_report
        .as_ref()
        .expect("rotary-crankshaft-fixture TriDexel error report");
    let part_err_vol =
        err.part_excess_volume_mm3.unwrap_or(err.excess_volume_mm3) + err.gouge_volume_mm3;
    let part_err_pct = 100.0 * part_err_vol / err.target_volume_mm3.max(1e-6);
    assert!(
        err.max_gouge_mm <= 0.05,
        "rotary-crankshaft-fixture max_gouge_mm {:.4} > 0.05",
        err.max_gouge_mm
    );
    assert!(
        err.gouge_volume_mm3 <= 0.1,
        "rotary-crankshaft-fixture gouge_volume_mm3 {:.4} > 0.1",
        err.gouge_volume_mm3
    );
    assert!(
        err.in_tolerance_surface_pct >= 85.0,
        "rotary-crankshaft-fixture In-Tol {:.2}% < 85.0% (expected cleanly finished journals, webs, & crankpins)",
        err.in_tolerance_surface_pct
    );
    assert!(
        part_err_pct <= 2.0,
        "rotary-crankshaft-fixture Part Err Vol {:.2}% ({:.1} mm^3) > 2.0%",
        part_err_pct,
        part_err_vol
    );
    assert!(
        err.max_excess_mm <= 9.5,
        "rotary-crankshaft-fixture max_excess_mm {:.3} > 9.5 (no leftover end collars)",
        err.max_excess_mm
    );
    assert!(
        err.holding_stub_volume_mm3.is_some_and(|v| v > 10_000.0),
        "expected intact -X/+X holding stub volume on box-stock crankshaft, got {:?}",
        err.holding_stub_volume_mm3
    );

    let (grbl4_nc, linux4_ngc) =
        assert_rotary_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", 'A', "rotary_crankshaft");
    for (post_name, gcode) in [
        ("grblhal_4axis", &grbl4_nc),
        ("linuxcnc_4axis", &linux4_ngc),
    ] {
        let (op1_section, op2_section) = gcode
            .split_once("Off-Axis Crankshaft Finishing")
            .unwrap_or_else(|| panic!("{post_name} rotary_crankshaft missing Op 2 header"));
        let op1_a = extract_rotary_axis_words(op1_section, 'A');
        let op2_a = extract_rotary_axis_words(op2_section, 'A');
        assert!(
            op1_a.len() >= 10 && op2_a.len() >= 10,
            "{post_name} rotary_crankshaft emitted too few A-axis words (op1={}, op2={})",
            op1_a.len(),
            op2_a.len()
        );
        let op1_last = *op1_a.last().unwrap();
        let op2_first = *op2_a.first().unwrap();
        assert!(
            op1_last > 10_000.0,
            "{post_name} expected Op 1 continuous spiral to wind many turns, ended at {op1_last:.3}°"
        );
        let interop_delta = (op2_first - op1_last).abs();
        assert!(
            interop_delta <= 180.0,
            "{post_name} rotary_crankshaft inter-op jump {interop_delta:.3}° ({op1_last:.3}° -> {op2_first:.3}°) exceeded 180° unwind limit!"
        );
        for w in op2_a.windows(2) {
            let step = (w[1] - w[0]).abs();
            assert!(
                step <= 180.0,
                "{post_name} rotary_crankshaft Op 2 jumped by {step:.3}° ({:.3}° -> {:.3}°), exceeding 180°!",
                w[0],
                w[1]
            );
        }
        let all_a = extract_rotary_axis_words(gcode, 'A');
        for w in all_a.windows(2) {
            let signed_delta = w[1] - w[0];
            assert!(
                signed_delta >= -180.0 && signed_delta.abs() < 360.0,
                "{post_name} rotary_crankshaft had multi-turn/unwind step {signed_delta:.3}° ({:.3}° -> {:.3}°)",
                w[0],
                w[1]
            );
        }
    }
}

/// M132 #2 (`rotary-b-axis-fixture`): Makera Z1 `Y`-axis (`B`-axis) 4th-axis rotary milling in
/// `machinable-wax` with `Setup.model_transform` rotating the shaft onto `Y`, `MakeraZ14thAxis`
/// 4-jaw `RotaryModule` + tailstock, `0` crashes/gouges/fixture collisions, and verified `B`-word
/// G-code emission.
#[test]
fn sample_rotary_b_axis_fixture_e2e_b_word_gcode_and_zero_collisions() {
    let stl = sample_rotary_shaft_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "29-rotary-b-axis-shaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let sha = compute_sha256_hex(&stl);
    let starter = default_starter_tool_library();

    let mut proj = build_rotary_b_axis_fixture_project(
        "29-rotary-b-axis-shaft.stl".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.machine_id.as_deref(), Some("carvera-z1"));
    assert_eq!(proj.setups[0].rotary.axis, chip_cam::RotaryAxisKind::YAxis);
    assert_eq!(proj.setups[0].operations.len(), 5);
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "rotary-b-axis-fixture validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "rotary-b-axis-fixture generation errors: {:?}",
        batch.errors
    );

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();

    let fixture_hits = sim
        .diagnostics
        .iter()
        .filter(|d| d.kind == SimIssueKind::FixtureCollision)
        .count();
    assert_eq!(
        fixture_hits, 0,
        "rotary-b-axis-fixture fixture collisions: {:#?}",
        sim.diagnostics
    );
    assert_eq!(
        sim.critical_error_count(),
        0,
        "rotary-b-axis-fixture critical errors: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.removed_volume_mm3 > 25_000.0,
        "expected material removal on B-axis wax shaft, got {:.1} mm^3",
        sim.removed_volume_mm3
    );
    let err = sim
        .error_report
        .as_ref()
        .expect("rotary-b-axis-fixture TriDexel error report");
    let part_err_vol =
        err.part_excess_volume_mm3.unwrap_or(err.excess_volume_mm3) + err.gouge_volume_mm3;
    let part_err_pct = 100.0 * part_err_vol / err.target_volume_mm3.max(1e-6);
    assert!(
        err.max_gouge_mm <= 0.05,
        "rotary-b-axis-fixture max_gouge_mm {:.4} > 0.05",
        err.max_gouge_mm
    );
    assert!(
        err.in_tolerance_surface_pct >= 55.0,
        "rotary-b-axis-fixture In-Tol {:.2}% < 55.0% (expected all 4 cardinal flats + collar/cam finished)",
        err.in_tolerance_surface_pct
    );
    assert!(
        part_err_pct <= 4.5,
        "rotary-b-axis-fixture Part Err Vol {:.2}% ({:.1} mm^3) > 4.5%",
        part_err_pct,
        part_err_vol
    );

    let (grbl_gcode, linux_gcode) =
        assert_rotary_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", 'B', "rotary_b_axis");
    for angle_word in ["B90", "B180", "B270"] {
        assert!(
            grbl_gcode.contains(angle_word) && linux_gcode.contains(angle_word),
            "expected indexed {angle_word} rotary move in emitted B-axis G-code"
        );
    }
}

/// M132 #3 (`multi-setup-oriented-stock`): 2-body STEP assembly isolating `BodyId(0)` on Milo v1.5
/// with tilted `Setup.stock_transform` (auto Tri-Dexel + OBB WCS), independent Op 1 / Op 2
/// `Setup.model_transform`, and Op 1 -> Op 2 volumetric carryover.
#[test]
fn sample_multi_setup_oriented_stock_e2e_body_isolation_and_carryover() {
    let step = sample_multibody_oriented_part_step_bytes().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "28-multibody-oriented-block.step",
            &step,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    assert!(
        cad_doc.bodies.len() >= 2,
        "expected 2 bodies in multibody STEP, got {}",
        cad_doc.bodies.len()
    );
    let sha = compute_sha256_hex(&step);
    let starter = default_starter_tool_library();

    let mut proj = build_multi_setup_oriented_stock_project(
        &cad_doc,
        "28-multibody-oriented-block.step".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.machine_id.as_deref(), Some("milo-1.5"));
    assert_eq!(proj.setups.len(), 2);
    assert_eq!(proj.setups[0].target_bodies, vec![chip_cad::BodyId(0)]);
    assert!(proj.setups[0].stock_transform.has_xy_tilt());
    assert_eq!(
        proj.setups[1].carryover_from_setup_id.as_deref(),
        Some("setup_1")
    );
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "multi-setup-oriented-stock validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "multi-setup-oriented-stock generation errors: {:?}",
        batch.errors
    );

    let sims = simulate_all_setups(&chip_project::AllSetupsSimRequest {
        project: &proj,
        project_dir: None,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        verify_config: chip_sim::SimVerificationConfig::default(),
        backend_choice: SimComputeBackendChoice::Cpu,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims.len(), 2);
    for (idx, sim) in sims.iter().enumerate() {
        assert_eq!(
            sim.critical_error_count(),
            0,
            "multi-setup-oriented-stock Setup #{idx} critical errors: {:#?}",
            sim.diagnostics
        );
        if let Some(err) = sim.error_report.as_ref() {
            assert!(
                err.max_gouge_mm <= 0.12,
                "multi-setup-oriented-stock Setup #{idx} max_gouge_mm {:.4} > 0.12",
                err.max_gouge_mm
            );
        }
    }

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "oriented_stock_op1");
    assert_posts_cleanly(&proj, &cad_doc, &cache, 1, "G55", "oriented_stock_op2");
}

/// M132 #4 (`aluminum-6063-deep-bore`): Pure-2D 6063-T5 extrusion bar trim + deep Ø5x20mm helical
/// through-bore on Carvera Air with exact canonical preset + `Auto (Derived)` preset and `0`
/// critical Machinability Advisor alerts.
#[test]
fn sample_aluminum_6063_deep_bore_e2e_zero_critical_advisor_alerts() {
    let starter = default_starter_tool_library();
    let mut proj = build_aluminum_6063_deep_bore_project(&starter.tools);
    assert_eq!(proj.machine_id.as_deref(), Some("carvera-air"));
    assert_eq!(proj.setups[0].operations.len(), 2);
    assert_toml_roundtrip_deterministic(&proj);

    let cad_doc = CadDocument::empty();
    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "aluminum-6063-deep-bore validation errors: {:?}",
        val.diagnostics
    );

    let carvera_air = chip_machines::resolve_machine_definition("carvera-air", None).unwrap();
    let mach = chip_project::analyze_project_machinability(&proj, &carvera_air, Some(&cad_doc));
    assert_eq!(
        mach.critical_count, 0,
        "aluminum-6063-deep-bore must have 0 critical Machinability Advisor alerts, got: {:#?}",
        mach.setups
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "aluminum-6063-deep-bore generation errors: {:?}",
        batch.errors
    );

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "aluminum-6063-deep-bore critical errors: {:#?}",
        sim.diagnostics
    );
    assert!(sim.removed_volume_mm3 > 300.0);

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "al6063_deep_bore");
}

/// M132 #5 (`triple-helix-overhang`): Overhanging 3-blade twisted loft + axial shroud undercut
/// with `avoid_model_overhangs = true`, `Indexed3Plus1` (`0° / 120° / 240°`) Tri-Dexel carryover
/// roughing, and full-circumference 6-index (`0° / 60° / 120° / 180° / 240° / 300°`) `Waterline3D`
/// ball finishing.
#[test]
fn sample_triple_helix_overhang_e2e_indexed_carryover_and_overhang_guard() {
    let stl = sample_triple_helix_loft_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "31-triple-helix-loft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let sha = compute_sha256_hex(&stl);
    let starter = default_starter_tool_library();

    let mut proj = build_triple_helix_overhang_project(
        "31-triple-helix-loft.stl".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.setups[0].operations.len(), 9);
    assert!(
        proj.setups[0]
            .operations
            .iter()
            .all(|op| op.passes.avoid_model_overhangs)
    );
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "triple-helix-overhang validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "triple-helix-overhang generation errors: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 9);

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Auto,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "triple-helix-overhang critical errors: {:#?}",
        sim.diagnostics
    );
    let err = sim
        .error_report
        .as_ref()
        .expect("triple-helix-overhang TriDexel error report");
    let part_err_vol =
        err.part_excess_volume_mm3.unwrap_or(err.excess_volume_mm3) + err.gouge_volume_mm3;
    let part_err_pct = 100.0 * part_err_vol / err.target_volume_mm3.max(1e-6);
    assert!(
        err.max_gouge_mm <= 0.05 && err.gouge_volume_mm3 <= 0.1,
        "triple-helix-overhang gouge exceeded tolerance: max={:.4} mm, vol={:.4} mm^3",
        err.max_gouge_mm,
        err.gouge_volume_mm3
    );
    assert!(
        err.in_tolerance_surface_pct >= 65.0,
        "triple-helix-overhang In-Tol {:.2}% < 65.0% (expected full-circumference blade & journal finishing)",
        err.in_tolerance_surface_pct
    );
    assert!(
        part_err_pct <= 7.5,
        "triple-helix-overhang Part Err Vol {:.2}% ({:.1} mm^3) > 7.5% (only unreachable axial shroud cavity should remain)",
        part_err_pct,
        part_err_vol
    );

    let (grbl_gcode, linux_gcode) =
        assert_rotary_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", 'A', "triple_helix");
    for (dialect, gcode) in [
        ("grblhal_4axis", &grbl_gcode),
        ("linuxcnc_4axis", &linux_gcode),
    ] {
        let a_words = extract_rotary_axis_words(gcode, 'A');
        for target_deg in [0.0_f64, 60.0, 120.0, 180.0, 240.0, 300.0] {
            assert!(
                a_words
                    .iter()
                    .any(|&a| (a.rem_euclid(360.0) - target_deg).abs() < 0.05),
                "triple-helix-overhang {dialect} G-code missing indexed angle {target_deg} deg (mod 360): {a_words:?}"
            );
        }
        for pair in a_words.windows(2) {
            let delta = (pair[1] - pair[0]).abs();
            assert!(
                delta <= 180.05,
                "triple-helix-overhang {dialect} G-code had multi-turn unwind {:.3} -> {:.3} (delta={delta:.3})",
                pair[0],
                pair[1]
            );
        }
    }
}

/// M132 #6 (`reach-measure-bosses`): STEP inspection/boss block on Makera Z1 with
/// `ClearOutsideSelectedToStock` boss clearing, `R1.5` & `3.5 mm` tight reach features,
/// `SketchAnchor::PlanarFace` associative sketch, and real `FixtureKind::ImportedModel` stop block.
#[test]
fn sample_reach_measure_bosses_e2e_boss_clear_planar_sketch_and_imported_fixture() {
    let step = sample_reach_measure_bosses_step_bytes().unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "31-reach-measure-bosses.step",
            &step,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha = compute_sha256_hex(&step);
    let starter = default_starter_tool_library();

    let tmp_dir = std::env::temp_dir().join(format!(
        "chipcutter_m132_reach_fixture_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    std::fs::write(tmp_dir.join("31-reach-measure-bosses.step"), &step).unwrap();
    for (_id, fname, bytes) in SampleId::ReachMeasureBosses
        .generate_fixture_assets()
        .unwrap()
    {
        std::fs::write(tmp_dir.join(fname), bytes).unwrap();
    }

    let mut proj = build_reach_measure_bosses_project(
        &cad_doc,
        "31-reach-measure-bosses.step".to_string(),
        &sha,
        &starter.tools,
    );
    assert_eq!(proj.machine_id.as_deref(), Some("carvera-z1"));
    assert_eq!(proj.setups[0].operations.len(), 5);
    assert!(proj.setups[0].fixtures.iter().any(|f| matches!(
        f.kind,
        FixtureKind::ImportedModel { ref model_id, .. } if model_id == "fixture_stop_1"
    )));
    assert_toml_roundtrip_deterministic(&proj);

    let val = validate_project(&proj, Some(&tmp_dir), Some(&cad_doc));
    assert!(
        val.is_valid(),
        "reach-measure-bosses validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = chip_project::generate_project_blocking_in_dir(
        &mut proj,
        &cad_doc,
        Some(tmp_dir.as_path()),
        &mut cache,
        1,
    );
    assert!(
        batch.is_ok(),
        "reach-measure-bosses generation errors: {:?}",
        batch.errors
    );

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        project_dir: Some(&tmp_dir),
        kinematics: kin,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(&tmp_dir);

    let fixture_hits = sim
        .diagnostics
        .iter()
        .filter(|d| d.kind == SimIssueKind::FixtureCollision)
        .count();
    assert_eq!(
        fixture_hits, 0,
        "reach-measure-bosses fixture collisions: {:#?}",
        sim.diagnostics
    );
    assert_eq!(
        sim.critical_error_count(),
        0,
        "reach-measure-bosses critical errors: {:#?}",
        sim.diagnostics
    );
    if let Some(err) = sim.error_report.as_ref() {
        assert!(
            err.max_gouge_mm <= 0.12 && err.gouge_volume_mm3 <= 0.1,
            "reach-measure-bosses gouge exceeded tolerance: max={:.4} mm, vol={:.4} mm^3",
            err.max_gouge_mm,
            err.gouge_volume_mm3
        );
    }

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "reach_measure_bosses");
}

/// M132 #7 (`yup-stl-rescue`): Clean Phase 34 split between project-level uniform `1.5x` scale
/// (`ModelEntry.transform.scale`) and per-setup rigid `Y-Up -> Z-Up` placement
/// (`Setup.model_transform`) with 3D Adaptive Roughing + 3D Parallel Finishing.
#[test]
fn sample_yup_stl_rescue_e2e_phase34_scale_pose_split() {
    let stl = tutorial_yup_bracket_stl_bytes();
    let raw_doc =
        load_mesh_cad_document("16-yup-bracket.stl", &stl, &MeshImportOptions::default()).unwrap();
    let sha = compute_sha256_hex(&stl);
    let starter = default_starter_tool_library();

    let mut proj =
        build_yup_stl_rescue_project("16-yup-bracket.stl".to_string(), &sha, &starter.tools);
    assert_eq!(proj.models[0].transform.scale, [1.5, 1.5, 1.5]);
    assert_eq!(proj.models[0].transform.rotate_deg, [0.0, 0.0, 0.0]);
    assert_eq!(proj.models[0].transform.translate_mm, [0.0, 0.0, 0.0]);
    assert!((proj.setups[0].model_transform.rotate_deg[0] - 90.0).abs() < 1e-6);
    assert_eq!(proj.setups[0].operations.len(), 2);
    assert_toml_roundtrip_deterministic(&proj);

    // Apply project-level ModelEntry.transform (uniform 1.5x scale) just like GUI/CLI loaders
    let cad_doc = raw_doc.transformed(&proj.models[0].transform);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "yup-stl-rescue validation errors: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "yup-stl-rescue generation errors: {:?}",
        batch.errors
    );

    let kin = resolve_kinematics_for_key(&proj.setups[0].post_profile, None);
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: kin,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "yup-stl-rescue critical errors: {:#?}",
        sim.diagnostics
    );
    if let Some(err) = sim.error_report.as_ref() {
        assert!(
            err.max_gouge_mm <= 0.05,
            "yup-stl-rescue max_gouge_mm {:.4} > 0.05",
            err.max_gouge_mm
        );
    }

    assert_posts_cleanly(&proj, &cad_doc, &cache, 0, "G54", "yup_stl_rescue");
}
