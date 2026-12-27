#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-end workholding, multi-setup carryover, Flip-Jig Wizard, and Auto Soft-Jaw Wizard
//! regression suite (`chip-project`, Milestone 63).

use chip_cad::{
    CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_bytes, load_mesh_cad_document,
};
use chip_cam::{
    HeightReference, HeightSpec, Operation, OperationKind, Setup, StockConfig, ViseClampAxis,
    WorkOffsetSlot,
};
use chip_demos::build_two_sided_vise_workholding_project;
use chip_fixtures::sample_two_sided_vise_part_stl_bytes;
use chip_fixtures::{sample_multi_feature_bracket_step, sample_sculpted_dome_stl_bytes};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_post::builtin_post_profiles;
use chip_project::{
    FlipAxis, FlipJigConfig, FlipJigPinCount, ProjectDocument, SetupPostRequest, SetupSimRequest,
    SoftJawBoltPattern, SoftJawConfig, SoftJawOutputMode, ToolpathCache, build_soft_jaw_plan,
    build_two_sided_flip_jig, compute_sha256_hex, generate_project_blocking,
    post_process_project_setup, resolve_kinematics_for_key, simulate_all_setups,
    simulate_project_setup, validate_project,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_tools::{CutterGeometry, default_starter_tool_library};

/// 1. Full built-in `two-sided-vise` Op-1 -> Op-2 generation, fixture avoidance, CPU + GPU
///    Tri-Dexel carryover simulation (`0` critical errors, `In-Tol >= 95%`), and valid GRBL +
///    LinuxCNC G-code emission.
#[test]
fn two_sided_vise_sample_generates_simulates_cpu_gpu_and_posts_cleanly() {
    let stl_bytes = sample_two_sided_vise_part_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "two_sided_vise_bracket.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    assert!(cad_doc.meshes[0].diagnostics.is_watertight);
    assert_eq!(cad_doc.meshes[0].diagnostics.open_boundary_edges, 0);

    let sha = compute_sha256_hex(&stl_bytes);
    let starter = default_starter_tool_library();
    let mut proj = build_two_sided_vise_workholding_project(
        "two_sided_vise_bracket.stl".to_string(),
        &sha,
        &starter.tools,
    );

    assert_eq!(proj.setups.len(), 2);
    assert_eq!(proj.setups[0].fixtures.len(), 3); // Vise + 2 Toe Clamps
    assert_eq!(proj.setups[1].fixtures.len(), 1); // Contoured Soft Jaws
    assert_eq!(
        proj.setups[1].carryover_from_setup_id.as_deref(),
        Some("setup_1")
    );

    // Deterministic TOML round-trip
    let toml_a = proj.to_toml_string().unwrap();
    let reparsed = ProjectDocument::from_toml_str(&toml_a).unwrap();
    assert_eq!(toml_a, reparsed.to_toml_string().unwrap());

    // Project validation passes with 0 errors
    let val = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val.is_valid(),
        "two-sided-vise validation errors: {:?}",
        val.diagnostics
    );

    // Parallel wave generation (Op-1 -> carryover -> Op-2)
    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "two-sided-vise generation errors: {:?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 4);

    // CPU Tri-Dexel sequential carryover simulation
    let sims_cpu = simulate_all_setups(&chip_project::AllSetupsSimRequest {
        project: &proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        project_dir: None,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: Default::default(),
        evaluate_surface_finish: false,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims_cpu.len(), 2);

    let sim1 = &sims_cpu[0];
    let sim2 = &sims_cpu[1];
    assert!(
        !sim1.has_critical_errors(),
        "Setup 1 critical errors: {:#?}",
        sim1.diagnostics
    );
    assert!(
        !sim2.has_critical_errors(),
        "Setup 2 critical errors: {:#?}",
        sim2.diagnostics
    );
    assert_eq!(
        sim2.carried_over_from_setup.as_deref(),
        Some("Setup 1 — Top Op (G54)")
    );

    // Setup 2 starts from Op-1 remaining stock (significantly less than raw blank)
    let s2_t0_vol = sim2.reconstruct_stock_at_time(0.0).compute_volume_mm3();
    assert!(
        (s2_t0_vol - sim1.remaining_stock_volume_mm3).abs() < 1.0,
        "Setup 2 t=0 vol ({s2_t0_vol:.1}) != Setup 1 end vol ({:.1})",
        sim1.remaining_stock_volume_mm3
    );
    assert!(s2_t0_vol < sim1.initial_stock_volume_mm3 * 0.85);

    let err2_cpu = sim2.error_report.as_ref().unwrap();
    eprintln!(
        "[M63 two-sided-vise CPU] In-Tol={:.2}% RMS={:.4}mm MaxGouge={:.4}mm ExcessVol={:.1}mm³",
        err2_cpu.in_tolerance_surface_pct,
        err2_cpu.rms_error_mm,
        err2_cpu.max_gouge_mm,
        err2_cpu.excess_volume_mm3
    );
    assert!(
        err2_cpu.in_tolerance_surface_pct >= 95.0,
        "expected cumulative In-Tol >= 95%, got {:.2}%",
        err2_cpu.in_tolerance_surface_pct
    );
    assert!(
        err2_cpu.max_gouge_mm <= 0.02,
        "expected max_gouge <= 0.02 mm, got {:.4} mm",
        err2_cpu.max_gouge_mm
    );

    // GPU (Auto) Tri-Dexel parity check
    let sims_gpu = simulate_all_setups(&chip_project::AllSetupsSimRequest {
        project: &proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        project_dir: None,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Auto,
        verify_config: Default::default(),
        evaluate_surface_finish: false,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert!(
        !sims_gpu[0].has_critical_errors(),
        "Setup 1 GPU critical errors: {:#?}",
        sims_gpu[0].diagnostics
    );
    assert!(
        !sims_gpu[1].has_critical_errors(),
        "Setup 2 GPU critical errors: {:#?}",
        sims_gpu[1].diagnostics
    );
    let err2_gpu = sims_gpu[1].error_report.as_ref().unwrap();
    assert!(
        err2_gpu.in_tolerance_surface_pct >= 95.0,
        "GPU cumulative In-Tol {:.2}% < 95%",
        err2_gpu.in_tolerance_surface_pct
    );
    assert!(
        (err2_gpu.in_tolerance_surface_pct - err2_cpu.in_tolerance_surface_pct).abs() < 1.0,
        "CPU/GPU In-Tol mismatch: cpu={:.2}% gpu={:.2}%",
        err2_cpu.in_tolerance_surface_pct,
        err2_gpu.in_tolerance_surface_pct
    );

    // GRBL + LinuxCNC post-processing for BOTH Setups
    let profiles = builtin_post_profiles();
    let grbl = profiles.iter().find(|p| p.id == "grbl").unwrap();
    let linuxcnc = profiles.iter().find(|p| p.id == "linuxcnc").unwrap();
    for (s_idx, expected_wcs) in [(0usize, "G54"), (1usize, "G55")] {
        for profile in [grbl, linuxcnc] {
            let files = post_process_project_setup(&SetupPostRequest {
                project: &proj,
                setup_idx: s_idx,
                cad_doc: &cad_doc,
                cad_revision: 1,
                cache: &cache,
                post_profile: profile,
                project_label: &proj.project_name,
                program_stem: &format!("two_sided_s{}", s_idx + 1),
            })
            .unwrap();
            assert!(!files.is_empty());
            assert!(
                files[0].content.contains(expected_wcs),
                "Setup {} {} G-code missing {expected_wcs}",
                s_idx + 1,
                profile.id
            );
        }
    }
}

/// 2. Flip-Jig Wizard: verifies crash-free 3-setup (Op-1 + Op-2 + Spoilboard) Tri-Dexel simulation.
#[test]
fn flip_jig_wizard_e2e_three_setup_tridexel_simulation() {
    let stl_bytes = sample_two_sided_vise_part_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "two_sided_part.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let starter = default_starter_tool_library();
    let flat_6 = starter.tools[0].clone();
    let drill_6 = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .cloned()
        .unwrap();

    let mut proj = ProjectDocument::new("Flip-Jig E2E");
    proj.tools.push(flat_6.clone());
    proj.tools.push(drill_6.clone());

    let mut s1 = Setup::new("setup_1", "Setup 1 - Top", WorkOffsetSlot::G54);
    s1.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(4.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    proj.setups = vec![s1];

    let cfg = FlipJigConfig {
        flip_axis: FlipAxis::XAxis,
        pin_diameter_mm: 6.0,
        pin_fit_clearance_mm: 0.02,
        pin_count: FlipJigPinCount::FourSymmetric,
        poka_yoke_offset_mm: 4.0,
        stock_pin_depth_mm: 0.0,
        spoilboard_pin_depth_mm: 10.0,
        edge_margin_mm: 6.0,
        expand_stock_if_needed: true,
        include_spoilboard_setup: true,
        pin_protrusion_z_mm: 5.0,
        pin_tool_id: Some(drill_6.id.clone()),
        pin_tool_diameter_mm: Some(drill_6.geometry.cutting_diameter_mm()),
        setup2_id: Some("setup_2_flip".to_string()),
        setup2_wcs_slot: WorkOffsetSlot::G55,
        spoilboard_setup_id: Some("setup_spoilboard_pins".to_string()),
        spoilboard_wcs_slot: WorkOffsetSlot::G54,
    };

    let plan = build_two_sided_flip_jig(
        &cad_doc,
        &proj.setups[0],
        &proj.sketches,
        DisplayUnit::Millimeter,
        &cfg,
    )
    .unwrap();

    if let Some(stk) = plan.updated_setup1_stock {
        proj.setups[0].stock = stk;
    }
    proj.sketches.push(plan.pin_sketch);
    proj.setups[0].operations.push(plan.setup1_pin_op);

    let mut setup2 = plan.setup2_flip;
    let mut op2_face = Operation::new("op2_face_hat", "Op 2 Face Hat", OperationKind::Facing);
    op2_face.tool_id = Some(flat_6.id.clone());
    op2_face.preset_id = flat_6.presets.first().map(|p| p.id.clone());
    op2_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op2_face.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op2_face.passes.multiple_depths = true;
    op2_face.passes.max_stepdown = ParamLength::from_mm(2.0);
    op2_face.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    setup2.operations.push(op2_face);

    proj.setups.push(setup2);
    if let Some(sb_sk) = plan.spoilboard_sketch {
        proj.sketches.push(sb_sk);
    }
    if let Some(sb_s) = plan.spoilboard_setup {
        proj.setups.push(sb_s);
    }

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "flip-jig generation errors: {:?}",
        batch.errors
    );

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
        evaluate_surface_finish: false,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims.len(), 3);
    for (idx, sim) in sims.iter().enumerate() {
        assert!(
            !sim.has_critical_errors(),
            "Flip-Jig Setup #{} had critical errors: {:#?}",
            idx + 1,
            sim.diagnostics
        );
    }
}

/// 3. Auto Soft-Jaw Wizard: exact pocket depth & radial clearance measurements, CNC aluminum
///    soft-jaw machining simulation, and organic STL dome soft jaws.
#[test]
fn soft_jaw_wizard_e2e_pocket_measurements_cnc_simulation_and_organic_dome() {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let bracket_doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let starter = default_starter_tool_library();
    let flat_3 = starter
        .tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. }
                if (diameter_mm - 3.0).abs() < 0.2
            )
        })
        .cloned()
        .unwrap_or_else(|| starter.tools[0].clone());

    let mut proj = ProjectDocument::new("Soft-Jaw E2E");
    proj.tools.push(flat_3.clone());
    proj.setups = vec![Setup::new("setup_1", "Part Setup 1", WorkOffsetSlot::G54)];

    let grip_depth_mm = 4.5;
    let clearance_mm = 0.12;
    let cfg = SoftJawConfig {
        clamp_axis: ViseClampAxis::Y,
        jaw_width_mm: 152.4,
        jaw_depth_mm: 45.0,
        jaw_height_mm: 45.0,
        jaw_gap_mm: 6.0,
        grip_depth_mm,
        part_clearance_mm: clearance_mm,
        corner_relief_radius_mm: 2.0,
        mounting_bolt_pattern: SoftJawBoltPattern::Kurt6Inch,
        output_mode: SoftJawOutputMode::Both,
        z_band_bottom_offset_mm: 0.0,
        roughing_tool_id: Some(flat_3.id.clone()),
        finishing_tool_id: Some(flat_3.id.clone()),
        setup_id: Some("setup_soft_jaws".to_string()),
        wcs_slot: WorkOffsetSlot::G56,
    };

    let plan = build_soft_jaw_plan(
        &bracket_doc,
        &proj.setups[0],
        &proj.sketches,
        DisplayUnit::Millimeter,
        &cfg,
    )
    .unwrap();

    // A. Exact pocket floor Z & pocket span width measurements on emitted STL jaws
    let expected_floor_z = 45.0 - grip_depth_mm;
    for (name, bytes) in [
        ("fixed_jaw.stl", plan.fixed_jaw_stl.as_ref().unwrap()),
        ("movable_jaw.stl", plan.movable_jaw_stl.as_ref().unwrap()),
    ] {
        let mesh = load_mesh_bytes(name, bytes, &MeshImportOptions::default()).unwrap();
        let pocket_floor_xs: Vec<f64> = mesh
            .triangles
            .iter()
            .filter(|t| {
                t.normal.z > 0.99
                    && (mesh.vertices_mm[t.indices[0] as usize].z - expected_floor_z).abs() < 0.02
            })
            .flat_map(|t| {
                t.indices
                    .into_iter()
                    .map(|i| mesh.vertices_mm[i as usize].x)
            })
            .collect();
        assert!(
            !pocket_floor_xs.is_empty(),
            "{name} missing horizontal pocket floor at Z = {expected_floor_z:.2} mm"
        );
        let min_px = pocket_floor_xs
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let max_px = pocket_floor_xs
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let pocket_span_x = max_px - min_px;
        assert!(
            pocket_span_x >= 90.0 + 2.0 * clearance_mm - 0.05,
            "{name} pocket span X ({pocket_span_x:.3} mm) smaller than part + 2*clearance"
        );
    }

    // B. Generated aluminum soft-jaw machining Setup generates & simulates crash-free
    proj.sketches.push(plan.pocket_sketch.unwrap());
    proj.setups.push(plan.machining_setup.unwrap());

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &bracket_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "soft-jaw generation errors: {:?}",
        batch.errors
    );
    assert_eq!(proj.setups[1].operations.len(), 3);

    let sim_sj = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 1,
        cad_doc: &bracket_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: resolve_kinematics_for_key("grbl", None),
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 1, &bracket_doc, 1, &cache)
    })
    .unwrap();
    assert!(
        !sim_sj.has_critical_errors(),
        "soft-jaw machining simulation errors: {:#?}",
        sim_sj.diagnostics
    );

    // C. Organic STL dome soft jaws with CarveraModVise pattern
    let dome_bytes = sample_sculpted_dome_stl_bytes();
    let dome_doc =
        load_mesh_cad_document("dome.stl", &dome_bytes, &MeshImportOptions::default()).unwrap();
    let dome_plan = build_soft_jaw_plan(
        &dome_doc,
        &Setup::new("s1", "Dome", WorkOffsetSlot::G54),
        &[],
        DisplayUnit::Millimeter,
        &SoftJawConfig {
            jaw_width_mm: 100.0,
            jaw_depth_mm: 40.0,
            jaw_height_mm: 38.0,
            jaw_gap_mm: 6.0,
            grip_depth_mm: 4.0,
            part_clearance_mm: 0.15,
            corner_relief_radius_mm: 1.5,
            mounting_bolt_pattern: SoftJawBoltPattern::CarveraModVise,
            output_mode: SoftJawOutputMode::PrintableStl,
            ..SoftJawConfig::default()
        },
    )
    .unwrap();
    let dome_fixed = load_mesh_bytes(
        "dome_fixed.stl",
        dome_plan.fixed_jaw_stl.as_ref().unwrap(),
        &MeshImportOptions::default(),
    )
    .unwrap();
    assert!(dome_fixed.diagnostics.is_watertight);
}

#[test]
fn soft_jaw_wizard_90deg_twisted_helical_loft_zero_scalloping_interference() {
    use chip_cam::{AxisAnchor, BoxAnchor27, WcsOriginMode};
    use chip_math::{DVec2, DVec3};

    let nz = 48usize;
    let n_theta = 64usize;
    let z_max = 12.0_f64;
    let a = 18.0_f64;
    let b = 6.0_f64;

    let section_pt = |z: f64, phi: f64| -> DVec3 {
        let twist = std::f64::consts::FRAC_PI_2 * (z / z_max);
        let lx = a * phi.cos();
        let ly = b * phi.sin();
        let (st, ct) = twist.sin_cos();
        DVec3::new(lx * ct - ly * st, lx * st + ly * ct, z)
    };

    let mut rings: Vec<Vec<DVec3>> = Vec::with_capacity(nz + 1);
    for iz in 0..=nz {
        let z = z_max * (iz as f64 / nz as f64);
        let mut ring = Vec::with_capacity(n_theta);
        for it in 0..n_theta {
            let phi = std::f64::consts::TAU * (it as f64 / n_theta as f64);
            ring.push(section_pt(z, phi));
        }
        rings.push(ring);
    }

    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    for iz in 0..nz {
        for it in 0..n_theta {
            let it_n = (it + 1) % n_theta;
            let p00 = rings[iz][it];
            let p01 = rings[iz][it_n];
            let p11 = rings[iz + 1][it_n];
            let p10 = rings[iz + 1][it];
            tris.push([p00, p01, p11]);
            tris.push([p00, p11, p10]);
        }
    }
    let c_bot = DVec3::new(0.0, 0.0, 0.0);
    let c_top = DVec3::new(0.0, 0.0, z_max);
    for it in 0..n_theta {
        let it_n = (it + 1) % n_theta;
        tris.push([c_bot, rings[0][it_n], rings[0][it]]);
        tris.push([c_top, rings[nz][it], rings[nz][it_n]]);
    }

    let stl = chip_cad::encode_binary_stl("twisted_90deg_helix", &tris);
    let doc = load_mesh_cad_document(
        "twisted_90deg_helix.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .unwrap();

    let mut setup = Setup::new("setup_helical_jaw", "Helical Soft Jaw", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    let grip_depth_mm = 10.0;
    let cfg = SoftJawConfig {
        jaw_width_mm: 80.0,
        jaw_depth_mm: 30.0,
        jaw_height_mm: 36.0,
        jaw_gap_mm: 4.0,
        grip_depth_mm,
        part_clearance_mm: 0.05,
        corner_relief_radius_mm: 0.0,
        mounting_bolt_pattern: SoftJawBoltPattern::CarveraModVise,
        output_mode: SoftJawOutputMode::Both,
        z_band_bottom_offset_mm: 0.0,
        ..SoftJawConfig::default()
    };

    let plan = build_soft_jaw_plan(&doc, &setup, &[], DisplayUnit::Millimeter, &cfg).unwrap();

    let mut outside_sil_count = 0usize;
    let mut outside_jaw_pocket_count = 0usize;
    let mut max_miss_mm = 0.0_f64;
    let half_gap = 0.5 * cfg.jaw_gap_mm;

    for iz in 0..=100 {
        let z = grip_depth_mm * (iz as f64 / 100.0);
        let twist = std::f64::consts::FRAC_PI_2 * (z / z_max);
        let (st, ct) = twist.sin_cos();
        for it in 0..64 {
            let phi = std::f64::consts::TAU * (it as f64 / 64.0);
            let lx = (a - 0.002) * phi.cos();
            let ly = (b - 0.002) * phi.sin();
            let pt = DVec2::new(lx * ct - ly * st, lx * st + ly * ct);

            if !plan.part_silhouette_2d.contains_point(pt) {
                let d = plan.part_silhouette_2d.min_distance_to_boundary(pt);
                if d > 0.01 {
                    outside_sil_count += 1;
                    max_miss_mm = max_miss_mm.max(d);
                }
            }

            if pt.y > half_gap + 0.05 && !plan.fixed_pocket_2d.contains_point(pt) {
                outside_jaw_pocket_count += 1;
            }
            if pt.y < -(half_gap + 0.05) && !plan.movable_pocket_2d.contains_point(pt) {
                outside_jaw_pocket_count += 1;
            }
        }
    }

    assert_eq!(
        outside_sil_count, 0,
        "Continuous swept helical silhouette must contain every twisted blade point in [0, {grip_depth_mm}] (missed {outside_sil_count} pts, max_miss={max_miss_mm:.4} mm)"
    );
    assert_eq!(
        outside_jaw_pocket_count, 0,
        "Generated soft-jaw pockets must have zero scalloping interference with the 90° twisted helical loft (missed {outside_jaw_pocket_count} pts)"
    );

    for (label, bytes) in [
        ("helical_fixed.stl", plan.fixed_jaw_stl.as_ref().unwrap()),
        (
            "helical_movable.stl",
            plan.movable_jaw_stl.as_ref().unwrap(),
        ),
    ] {
        let reloaded = load_mesh_bytes(label, bytes, &MeshImportOptions::default()).unwrap();
        assert!(
            reloaded.diagnostics.is_watertight,
            "{label} must be watertight: {:?}",
            reloaded.diagnostics
        );
        assert_eq!(reloaded.diagnostics.open_boundary_edges, 0);
        assert_eq!(reloaded.diagnostics.non_manifold_edges, 0);
    }
}

/// 5. `schema_version = 3` deterministic `.chip.toml` round-trip for catalog workholding
///    fixture types + backward-compatible deserialization of legacy `ViseJaws` TOML.
#[test]
fn workholding_catalog_schema_v3_roundtrip_and_legacy_vise_compat() {
    use chip_cam::{
        Block123Layout, Block123Orientation, Block123Standard, FixtureBody, FixtureKind,
        InceptionJawMode, ParallelsPreset, ParallelsSpec, SetupBlock123Spec, VBlockAxis,
        VBlockSpec, VisePreset,
    };
    use chip_project::{CommandOutcome, ProjectCommand, ProjectSession};

    let mut proj = ProjectDocument::new("Workholding Catalog");
    assert_eq!(proj.schema_version, 3);
    let mut setup = Setup::new("setup_1", "Catalog Test", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    proj.setups = vec![setup];
    let mut session = ProjectSession::new(proj);

    let mut add_fix = |fixture: FixtureBody| -> usize {
        match session
            .execute(ProjectCommand::AddFixture {
                setup_idx: 0,
                fixture: Box::new(fixture),
                register_fixture_model: None,
                undo_label: None,
            })
            .unwrap()
        {
            CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
            other => panic!("expected FixtureAdded, got {other:?}"),
        }
    };

    // Add via ProjectCommand::AddFixture
    assert_eq!(
        add_fix(FixtureBody::default_vise_preset(
            String::new(),
            VisePreset::InceptionLowProfile.short_name().to_string(),
            VisePreset::InceptionLowProfile,
            InceptionJawMode::StepSmooth3mm,
        )),
        0
    );
    let vb_spec = VBlockSpec {
        axis: VBlockAxis::X,
        include_bridge_clamp: true,
        pair_count: 2,
        pair_spacing: ParamLength::from_mm(90.0),
        ..VBlockSpec::default()
    };
    let mut vb_body = FixtureBody::default_vblock(String::new(), "Precision V-Block".to_string());
    vb_body.kind = FixtureKind::VBlock(Box::new(vb_spec));
    assert_eq!(add_fix(vb_body), 1);

    let par_spec = ParallelsSpec::from_preset(ParallelsPreset::Thin3mm);
    let mut par_body = FixtureBody::default_parallels_pair(
        String::new(),
        par_spec.preset.short_name().to_string(),
        par_spec.preset,
    );
    par_body.kind = FixtureKind::ParallelsPair(Box::new(par_spec));
    assert_eq!(add_fix(par_body), 2);

    let b123_spec = SetupBlock123Spec {
        standard: Block123Standard::Metric255075,
        orientation: Block123Orientation::Standing3Up,
        layout: Block123Layout::EndStop,
        yaw_deg: 15.0,
        ..SetupBlock123Spec::default()
    };
    let mut b123_body =
        FixtureBody::default_setup_block_123(String::new(), "1-2-3 Setup Block".to_string());
    b123_body.kind = FixtureKind::SetupBlock123(Box::new(b123_spec));
    assert_eq!(add_fix(b123_body), 3);

    // Add a second set of each catalog preset
    assert_eq!(
        add_fix(FixtureBody::default_vise_preset(
            String::new(),
            format!("{} 2", VisePreset::InceptionLowProfile.short_name()),
            VisePreset::InceptionLowProfile,
            InceptionJawMode::Serrated,
        )),
        4
    );
    assert_eq!(
        add_fix(FixtureBody::default_vblock(
            String::new(),
            "Precision V-Block 2".to_string(),
        )),
        5
    );
    assert_eq!(
        add_fix(FixtureBody::default_parallels_pair(
            String::new(),
            format!("{} 2", ParallelsPreset::Thin3mm.short_name()),
            ParallelsPreset::Thin3mm,
        )),
        6
    );
    assert_eq!(
        add_fix(FixtureBody::default_setup_block_123(
            String::new(),
            "1-2-3 Setup Block 2".to_string(),
        )),
        7
    );
    let proj = session.into_document();
    assert_eq!(proj.setups[0].fixtures.len(), 8);
    match &proj.setups[0].fixtures[6].kind {
        FixtureKind::ParallelsPair(spec) => {
            assert_eq!(spec.preset, ParallelsPreset::Thin3mm);
            assert!((spec.parallel_width.value_mm - 3.0).abs() < 1e-6);
            assert!((spec.parallel_height.value_mm - 24.0).abs() < 1e-6);
            assert!((spec.parallel_length.value_mm - 150.0).abs() < 1e-6);
        }
        other => panic!("expected ParallelsPair, got {other:?}"),
    }
    assert!(
        proj.setups[0].fixtures[7]
            .name
            .starts_with("1-2-3 Setup Block"),
        "expected singular 1-2-3 Setup Block name, got {}",
        proj.setups[0].fixtures[7].name
    );
    match &proj.setups[0].fixtures[7].kind {
        FixtureKind::SetupBlock123(spec) => {
            assert_eq!(spec.layout, Block123Layout::Single);
        }
        other => panic!("expected SetupBlock123, got {other:?}"),
    }

    // Deterministic TOML round-trip
    let toml_a = proj.to_toml_string().unwrap();
    let reparsed = ProjectDocument::from_toml_str(&toml_a).unwrap();
    assert_eq!(reparsed.setups[0].fixtures, proj.setups[0].fixtures);
    assert_eq!(toml_a, reparsed.to_toml_string().unwrap());

    // Legacy ViseJaws TOML (without preset/body fields) deserializes cleanly & omits defaults on re-save
    let legacy_vise = r#"
id = "vise_legacy"
name = "Legacy 4in Vise"

[kind]
type = "vise_jaws"
clamp_axis = "y"
jaw_width = { value_mm = 100.0 }
jaw_thickness = { value_mm = 18.0 }
jaw_height = { value_mm = 38.0 }
grip_depth = { value_mm = 5.0 }
include_parallels = true
parallel_thickness = { value_mm = 3.175 }
fixed_jaw_side = "positive"
"#;
    let parsed_fix: FixtureBody = toml::from_str(legacy_vise).unwrap();
    match &parsed_fix.kind {
        FixtureKind::ViseJaws {
            preset,
            jaw_mode,
            include_vise_body,
            body_length,
            body_height,
            max_jaw_opening,
            ..
        } => {
            assert_eq!(*preset, VisePreset::Generic);
            assert_eq!(*jaw_mode, InceptionJawMode::Serrated);
            assert!(!*include_vise_body);
            assert_eq!(body_length.value_mm, 0.0);
            assert_eq!(body_height.value_mm, 0.0);
            assert_eq!(max_jaw_opening.value_mm, 0.0);
        }
        other => panic!("expected ViseJaws, got {other:?}"),
    }
    let reserialized = toml::to_string(&parsed_fix).unwrap();
    assert!(!reserialized.contains("preset"));
    assert!(!reserialized.contains("jaw_mode"));
    assert!(!reserialized.contains("include_vise_body"));
    assert!(!reserialized.contains("body_length"));
    assert!(!reserialized.contains("body_height"));
    assert!(!reserialized.contains("max_jaw_opening"));
}

/// 6. Validation rules catch oversized stock on Inception Low Profile Vise
///    (`128 mm` max opening) plus invalid V-block, parallels, and 1-2-3 setup block parameters.
#[test]
fn inception_low_profile_vise_capacity_and_catalog_fixture_validation() {
    use chip_cam::{
        Block123Layout, FixtureBody, FixtureKind, InceptionJawMode, ParallelsSpec,
        SetupBlock123Spec, VBlockSpec, VisePreset,
    };
    use chip_project::{DiagnosticSeverity, ProjectCommand, ProjectSession};

    let make_session = |wx: f64, wy: f64, wz: f64| -> ProjectSession {
        let mut proj = ProjectDocument::new("Validation Test");
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(wx),
            depth_y: ParamLength::from_mm(wy),
            height_z: ParamLength::from_mm(wz),
            xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
            z_align: chip_cam::FixedBoxZAlign::CenterZ,
        };
        proj.setups = vec![setup];
        ProjectSession::new(proj)
    };

    // 1. Stock 140 mm along Y > 128 mm Inception max jaw opening -> Error!
    let mut sess_wide = make_session(100.0, 140.0, 20.0);
    sess_wide
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_vise_preset(
                String::new(),
                VisePreset::InceptionLowProfile.short_name().to_string(),
                VisePreset::InceptionLowProfile,
                InceptionJawMode::StepSmooth3mm,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    let rep_wide = validate_project(sess_wide.doc(), None, None);
    assert!(
        rep_wide.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error && d.message.contains("max jaw opening")
        }),
        "expected jaw opening capacity error, got: {:?}",
        rep_wide.diagnostics
    );

    // 2. Stock 100 mm along Y <= 128 mm Inception max jaw opening -> Valid!
    let mut sess_ok = make_session(100.0, 100.0, 20.0);
    sess_ok
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_vise_preset(
                String::new(),
                VisePreset::InceptionLowProfile.short_name().to_string(),
                VisePreset::InceptionLowProfile,
                InceptionJawMode::StepSmooth3mm,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    let rep_ok = validate_project(sess_ok.doc(), None, None);
    assert!(
        rep_ok.is_valid(),
        "expected valid Inception vise setup, got: {:?}",
        rep_ok.diagnostics
    );

    // 3. Invalid V-block parameters (bad angle + groove too deep) -> Errors!
    let mut sess_vb = make_session(80.0, 40.0, 30.0);
    let bad_vb = VBlockSpec {
        v_angle_deg: 20.0,
        groove_depth: ParamLength::from_mm(39.5),
        block_height: ParamLength::from_mm(40.0),
        ..VBlockSpec::default()
    };
    let mut vb_fix = FixtureBody::default_vblock(String::new(), "Precision V-Block".to_string());
    vb_fix.kind = FixtureKind::VBlock(Box::new(bad_vb));
    sess_vb
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(vb_fix),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    let rep_vb = validate_project(sess_vb.doc(), None, None);
    assert!(
        rep_vb.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error && d.message.contains("v_angle_deg")
        }),
        "expected v_angle_deg error, got: {:?}",
        rep_vb.diagnostics
    );
    assert!(
        rep_vb.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error && d.message.contains("groove_depth")
        }),
        "expected groove_depth error, got: {:?}",
        rep_vb.diagnostics
    );

    // 4. Overlapping parallels (2 * 25 mm >= 40 mm stock width) -> Warning!
    let mut sess_par = make_session(100.0, 40.0, 15.0);
    let wide_par = ParallelsSpec {
        parallel_width: ParamLength::from_mm(25.0),
        ..ParallelsSpec::default()
    };
    let mut par_fix = FixtureBody::default_parallels_pair(
        String::new(),
        wide_par.preset.short_name().to_string(),
        wide_par.preset,
    );
    par_fix.kind = FixtureKind::ParallelsPair(Box::new(wide_par));
    sess_par
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(par_fix),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    let rep_par = validate_project(sess_par.doc(), None, None);
    assert!(
        rep_par.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Warning && d.message.contains("parallel bars overlap")
        }),
        "expected overlapping parallels warning, got: {:?}",
        rep_par.diagnostics
    );

    // 5. Invalid 1-2-3 setup block pair_spacing <= 0 when RiserPair -> Error!
    let mut sess_123 = make_session(100.0, 80.0, 20.0);
    let bad_123 = SetupBlock123Spec {
        layout: Block123Layout::RiserPair,
        pair_spacing: ParamLength::from_mm(0.0),
        ..SetupBlock123Spec::default()
    };
    let mut fix_123 =
        FixtureBody::default_setup_block_123(String::new(), "1-2-3 Setup Blocks".to_string());
    fix_123.kind = FixtureKind::SetupBlock123(Box::new(bad_123));
    sess_123
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(fix_123),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    let mut proj_123 = sess_123.into_document();
    let rep_123 = validate_project(&proj_123, None, None);
    assert!(
        rep_123.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error && d.message.contains("pair_spacing")
        }),
        "expected 1-2-3 pair_spacing error, got: {:?}",
        rep_123.diagnostics
    );

    // Ensure non-zero pair_spacing still succeeds when valid
    if let FixtureKind::SetupBlock123(spec) = &mut proj_123.setups[0].fixtures[0].kind {
        spec.pair_spacing = ParamLength::from_mm(80.0);
    }
    let rep_123_ok = validate_project(&proj_123, None, None);
    assert!(
        rep_123_ok.is_valid(),
        "expected valid 1-2-3 setup, got: {:?}",
        rep_123_ok.diagnostics
    );
}

/// 7. `SoftJawBoltPattern::InceptionLowProfile` generates strictly watertight
///    counterbored soft-jaw STL meshes sized for the 75 mm Inception Low Profile Vise.
#[test]
fn inception_low_profile_vise_soft_jaw_bolt_pattern_is_watertight() {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let setup = Setup::new("setup_inc_sj", "Op 1", WorkOffsetSlot::G54);
    let cfg = SoftJawConfig {
        clamp_axis: ViseClampAxis::Y,
        jaw_width_mm: 75.0,
        jaw_depth_mm: 16.0,
        jaw_height_mm: 20.0,
        jaw_gap_mm: 4.0,
        grip_depth_mm: 3.0,
        part_clearance_mm: 0.05,
        corner_relief_radius_mm: 1.5,
        mounting_bolt_pattern: SoftJawBoltPattern::InceptionLowProfile,
        output_mode: SoftJawOutputMode::Both,
        ..SoftJawConfig::default()
    };

    let plan = build_soft_jaw_plan(&doc, &setup, &[], DisplayUnit::Millimeter, &cfg).unwrap();
    assert!(plan.fixed_jaw_triangle_count > 100);
    assert!(plan.movable_jaw_triangle_count > 100);

    for (label, bytes) in [
        ("inception_fixed.stl", plan.fixed_jaw_stl.as_ref().unwrap()),
        (
            "inception_movable.stl",
            plan.movable_jaw_stl.as_ref().unwrap(),
        ),
    ] {
        let reloaded = load_mesh_bytes(label, bytes, &MeshImportOptions::default()).unwrap();
        assert!(
            reloaded.diagnostics.is_watertight,
            "{label} must be watertight: {:?}",
            reloaded.diagnostics
        );
        assert_eq!(reloaded.diagnostics.open_boundary_edges, 0);
        assert_eq!(reloaded.diagnostics.non_manifold_edges, 0);
    }
}

/// 8. End-to-end `auto_avoid_fixtures_on_rapids` safe-rapid lifting AND
///    `chip-sim` Rule 6 `FixtureCollision` positive & negative tests across all four catalog fixtures:
///    Inception Low Profile Vise, V-Block (+ bridge clamp), Machinist Parallels Pair, & 1-2-3 Blocks.
#[test]
fn catalog_fixtures_rule6_collision_and_rapid_avoidance_e2e() {
    use chip_cam::{
        Block123Layout, Block123Orientation, Block123Standard, BoxAnchor27, FixedBoxXyAlign,
        FixedBoxZAlign, FixtureBody, FixtureKind, InceptionJawMode, MotionRole, ParallelsPreset,
        SetupBlock123Spec, StockAxis, ToolpathBuilder, WcsOriginMode,
        resolve_setup_fixtures_parametric, route_toolpath_around_fixtures,
    };
    use chip_math::DVec3;
    use chip_sim::{
        MachineKinematicsConfig, SetupSimulationInput, SimIssueKind, SimOperationInput,
        SimVerificationConfig, run_setup_simulation,
    };

    let empty_doc = chip_cad::CadDocument::empty();
    let lib = default_starter_tool_library();
    let flat_6mm = &lib.tools[0];

    let run_sim = |res: &chip_cam::ResolvedSetup,
                   fixtures: &[chip_cam::ResolvedFixtureSolid],
                   tp: &chip_cam::GeneratedToolpath| {
        run_setup_simulation(&SetupSimulationInput {
            setup: res,
            target_bodies: &[],
            fixtures,
            operations: &[SimOperationInput {
                op_id: "op_test",
                op_name: "Test Op",
                tool: flat_6mm,
                fallback_spindle_rpm: 15_000.0,
                intentional_edge_break_mm: 0.0,
                toolpath: tp,
                source_provenance: None,
            }],
            resolution: SimResolution::Standard,
            kinematics: MachineKinematicsConfig::default(),
            verify_config: SimVerificationConfig::default(),
            initial_stock: None,
            initial_raw_volume_mm3: None,
            carried_over_from_setup: None,
            cancel: None,
            ..SetupSimulationInput::new(&empty_doc, res, &[])
        })
        .unwrap()
    };

    let count_fixture_collisions = |sim: &chip_sim::SetupSimulationResult| -> usize {
        sim.diagnostics
            .iter()
            .filter(|d| d.kind == SimIssueKind::FixtureCollision)
            .count()
    };

    // --- A. Inception Machines Low Profile Vise (StepSmooth3mm) ---
    {
        let mut setup = Setup::new("s_inc", "Inception Vise Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup
            .fixtures
            .push(FixtureBody::default_inception_low_profile_vise(
                "fix_inc",
                "Inception Vise",
                InceptionJawMode::StepSmooth3mm,
            ));
        let res = setup
            .resolve_immutable(&empty_doc, DisplayUnit::Millimeter)
            .unwrap();
        let fixes =
            resolve_setup_fixtures_parametric(&setup, &res, DisplayUnit::Millimeter).unwrap();

        // Safe pass over stock top + rapid transition routed cleanly over jaws
        let mut tb_safe = ToolpathBuilder::new("op_inc_safe");
        tb_safe.rapid_to(DVec3::new(-30.0, 0.0, 5.0));
        tb_safe.linear_to(DVec3::new(-30.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
        tb_safe.linear_to(DVec3::new(30.0, 0.0, -2.0), 800.0, MotionRole::Cut);
        tb_safe.rapid_to(DVec3::new(30.0, 0.0, -18.0));
        tb_safe.rapid_to(DVec3::new(30.0, 48.0, -18.0)); // low rapid across +Y jaw -> lifted!
        tb_safe.rapid_to(DVec3::new(30.0, 48.0, 5.0));
        let mut tp_routed = tb_safe.finish();
        let routing =
            route_toolpath_around_fixtures(&mut tp_routed, flat_6mm, &res, &fixes, true, None);
        assert!(
            routing.rapid_lifts_inserted > 0,
            "expected rapid lift over Inception vise jaw"
        );
        assert_eq!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tp_routed)),
            0
        );

        // Encroaching cut directly into +Y vise jaw (`Y = +36 mm`, `Z = -19 mm` < jaw top `-17 mm`)
        let mut tb_crash = ToolpathBuilder::new("op_inc_crash");
        tb_crash.rapid_to(DVec3::new(-10.0, 36.0, 5.0));
        tb_crash.linear_to(DVec3::new(-10.0, 36.0, -19.0), 300.0, MotionRole::Plunge);
        tb_crash.linear_to(DVec3::new(10.0, 36.0, -19.0), 600.0, MotionRole::Cut);
        tb_crash.rapid_to(DVec3::new(10.0, 36.0, 5.0));
        assert!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tb_crash.finish())) > 0,
            "encroaching cut into Inception vise jaw must trigger Rule 6 FixtureCollision"
        );
    }

    // --- B. V-Block with Overhead Bridge Clamp on Cylindrical Stock ---
    {
        let mut setup = Setup::new("s_vb", "V-Block Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(30.0),
            length: ParamLength::from_mm(120.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        let mut vb = FixtureBody::default_vblock("fix_vb", "V-Block + Clamp");
        if let FixtureKind::VBlock(spec) = &mut vb.kind {
            spec.include_bridge_clamp = true;
        }
        setup.fixtures.push(vb);
        let res = setup
            .resolve_immutable(&empty_doc, DisplayUnit::Millimeter)
            .unwrap();
        let fixes =
            resolve_setup_fixtures_parametric(&setup, &res, DisplayUnit::Millimeter).unwrap();

        // Low rapid crossing bridge clamp at Z = +10 mm -> auto_avoid lifts over screw tower (+32 mm)!
        let mut tb_safe = ToolpathBuilder::new("op_vb_safe");
        tb_safe.rapid_to(DVec3::new(-45.0, 0.0, 10.0));
        tb_safe.linear_to(DVec3::new(-45.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
        tb_safe.linear_to(DVec3::new(-35.0, 0.0, -2.0), 600.0, MotionRole::Cut);
        tb_safe.rapid_to(DVec3::new(-35.0, 0.0, 10.0));
        tb_safe.rapid_to(DVec3::new(35.0, 0.0, 10.0)); // crosses bridge clamp at x=0 -> lifted!
        tb_safe.linear_to(DVec3::new(35.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
        tb_safe.linear_to(DVec3::new(45.0, 0.0, -2.0), 600.0, MotionRole::Cut);
        tb_safe.rapid_to(DVec3::new(45.0, 0.0, 40.0));
        let mut tp_routed = tb_safe.finish();
        let routing =
            route_toolpath_around_fixtures(&mut tp_routed, flat_6mm, &res, &fixes, true, None);
        assert!(
            routing.rapid_lifts_inserted > 0 && routing.max_lifted_z_wcs > 32.0,
            "rapid crossing V-block bridge clamp must lift above screw tower (+32 mm), got {:?}",
            routing
        );
        assert_eq!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tp_routed)),
            0
        );

        // Encroaching linear cut straight through the overhead bridge clamp at Z = +12 mm
        let mut tb_crash = ToolpathBuilder::new("op_vb_crash");
        tb_crash.rapid_to(DVec3::new(-25.0, 0.0, 40.0));
        tb_crash.linear_to(DVec3::new(-25.0, 0.0, 12.0), 300.0, MotionRole::Plunge);
        tb_crash.linear_to(DVec3::new(25.0, 0.0, 12.0), 600.0, MotionRole::Cut);
        tb_crash.rapid_to(DVec3::new(25.0, 0.0, 40.0));
        assert!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tb_crash.finish())) > 0,
            "cutting pass through V-block bridge clamp must trigger Rule 6 FixtureCollision"
        );
    }

    // --- C. Machinist Parallels Pair (Open Central Through-Cut Channel vs. Encroachment) ---
    {
        let mut setup = Setup::new("s_par", "Parallels Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(100.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(15.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.fixtures.push(FixtureBody::default_parallels_pair(
            "fix_par",
            "1/8in Parallels",
            ParallelsPreset::ThinEighthInch,
        ));
        let res = setup
            .resolve_immutable(&empty_doc, DisplayUnit::Millimeter)
            .unwrap();
        let fixes =
            resolve_setup_fixtures_parametric(&setup, &res, DisplayUnit::Millimeter).unwrap();

        // Safe through-cut down the open central channel (`Y = 0`, `Z = -17 mm` = 2 mm below stock bottom!)
        let mut tb_safe = ToolpathBuilder::new("op_par_safe");
        tb_safe.rapid_to(DVec3::new(-20.0, 0.0, 5.0));
        tb_safe.linear_to(DVec3::new(-20.0, 0.0, -17.0), 300.0, MotionRole::Plunge);
        tb_safe.linear_to(DVec3::new(20.0, 0.0, -17.0), 700.0, MotionRole::Cut);
        tb_safe.rapid_to(DVec3::new(20.0, 0.0, 5.0));
        assert_eq!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tb_safe.finish())),
            0,
            "central through-cut in open channel between parallels must have 0 fixture collisions"
        );

        // Encroaching pass directly into the +Y parallel bar (`Y = +28.5 mm`, `Z = -18 mm`)
        let mut tb_crash = ToolpathBuilder::new("op_par_crash");
        tb_crash.rapid_to(DVec3::new(-20.0, 28.5, 5.0));
        tb_crash.linear_to(DVec3::new(-20.0, 28.5, -18.0), 300.0, MotionRole::Plunge);
        tb_crash.linear_to(DVec3::new(20.0, 28.5, -18.0), 700.0, MotionRole::Cut);
        tb_crash.rapid_to(DVec3::new(20.0, 28.5, 5.0));
        assert!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tb_crash.finish())) > 0,
            "encroaching pass into machinist parallel bar must trigger Rule 6 FixtureCollision"
        );
    }

    // --- D. 1-2-3 Setup Block End Stop (Rapid Avoidance vs. Encroachment) ---
    {
        let mut setup = Setup::new("s_123", "1-2-3 End Stop Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        // EndStop with OnEdge2Up (50.8 mm tall) rises from Z = -20 to Z = +30.8 mm flush at X = -40!
        let mut blk = FixtureBody::default_setup_block_123("fix_123_stop", "1-2-3 End Stop");
        blk.kind = FixtureKind::SetupBlock123(Box::new(SetupBlock123Spec {
            standard: Block123Standard::Imperial123,
            orientation: Block123Orientation::OnEdge2Up,
            layout: Block123Layout::EndStop,
            ..SetupBlock123Spec::default()
        }));
        setup.fixtures.push(blk);
        let res = setup
            .resolve_immutable(&empty_doc, DisplayUnit::Millimeter)
            .unwrap();
        let fixes =
            resolve_setup_fixtures_parametric(&setup, &res, DisplayUnit::Millimeter).unwrap();

        // Low rapid crossing over the tall 1-2-3 end stop at Z = +10 mm -> lifted above +30.8 mm!
        let mut tb_safe = ToolpathBuilder::new("op_123_safe");
        tb_safe.rapid_to(DVec3::new(-125.0, 0.0, 10.0));
        tb_safe.rapid_to(DVec3::new(0.0, 0.0, 10.0));
        tb_safe.linear_to(DVec3::new(0.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
        tb_safe.linear_to(DVec3::new(20.0, 0.0, -3.0), 700.0, MotionRole::Cut);
        tb_safe.rapid_to(DVec3::new(20.0, 0.0, 40.0));
        let mut tp_routed = tb_safe.finish();
        let routing =
            route_toolpath_around_fixtures(&mut tp_routed, flat_6mm, &res, &fixes, true, None);
        assert!(
            routing.rapid_lifts_inserted > 0 && routing.max_lifted_z_wcs > 30.8,
            "rapid crossing 1-2-3 end stop must lift above +30.8 mm, got {:?}",
            routing
        );
        assert_eq!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tp_routed)),
            0
        );

        // Encroaching cut straight into the 1-2-3 end stop at X = -60 mm, Z = +5 mm
        let mut tb_crash = ToolpathBuilder::new("op_123_crash");
        tb_crash.rapid_to(DVec3::new(-20.0, 0.0, 40.0));
        tb_crash.linear_to(DVec3::new(-20.0, 0.0, 5.0), 300.0, MotionRole::Plunge);
        tb_crash.linear_to(DVec3::new(-60.0, 0.0, 5.0), 600.0, MotionRole::Cut);
        tb_crash.rapid_to(DVec3::new(-60.0, 0.0, 40.0));
        assert!(
            count_fixture_collisions(&run_sim(&res, &fixes, &tb_crash.finish())) > 0,
            "encroaching cut into 1-2-3 setup block end stop must trigger Rule 6 FixtureCollision"
        );
    }
}
