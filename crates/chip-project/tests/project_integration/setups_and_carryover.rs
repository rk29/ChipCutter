use chip_cad::{CadKernel, MonstertruckKernel};
use chip_demos::*;
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::*;
use chip_tools::default_starter_tool_library;

use super::common;

#[test]
fn rotary_setup_roundtrips_toml_omits_when_disabled_and_validates_post_compatibility() {
    use chip_cad::{CadDocument, MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::sample_rotary_shaft_stl_bytes;
    use chip_post::builtin_post_profiles;
    use chip_sim::SimResolution;

    let stl_bytes = sample_rotary_shaft_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "rotary_shaft.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    assert!(cad_doc.meshes[0].diagnostics.is_watertight);
    let sha = compute_sha256_hex(&stl_bytes);
    let starter = default_starter_tool_library();

    // 1. 3-axis default project omits `[setups.rotary]` completely (zero diff for existing files)
    let plain = ProjectDocument::new("Plain 3-Axis");
    let plain_toml = plain.to_toml_string().unwrap();
    assert!(
        !plain_toml.contains("rotary"),
        "Disabled rotary must be omitted from .chip.toml:\n{plain_toml}"
    );

    // 2. Rotary Shaft preview project round-trips deterministically & validates cleanly with `linuxcnc_4axis`
    let mut proj =
        build_rotary_shaft_preview_project("rotary_shaft.stl".to_string(), &sha, &starter.tools);
    let toml_1 = proj.to_toml_string().unwrap();
    assert!(toml_1.contains("simultaneous4_axis"));
    assert!(toml_1.contains("rotary_2linear"));
    assert!(toml_1.contains("indexed3_plus1"));
    let reparsed = ProjectDocument::from_toml_str(&toml_1).unwrap();
    assert_eq!(toml_1, reparsed.to_toml_string().unwrap());

    let val_ok = validate_project(&proj, None, Some(&cad_doc));
    assert!(
        val_ok.is_valid() && val_ok.warning_count() == 0,
        "Rotary shaft with linuxcnc_4axis should have 0 errors/warnings: {:?}",
        val_ok.diagnostics
    );

    // 3. Generate all 5 ops (Rotary Spiral + 4 Indexed 3+1 Flats), verify 0 sim crashes, and post-process!
    let mut cache = ToolpathCache::new(16);
    let batch = common::run_generate_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok() && batch.generated.len() == 5,
        "Expected all 5 rotary shaft ops to generate cleanly, got errors={:?}, gen={}",
        batch.errors,
        batch.generated.len()
    );
    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        kinematics: resolve_kinematics_for_key("linuxcnc_4axis", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj, 0, &cad_doc, 1, &cache)
    })
    .unwrap();
    assert!(
        !sim.has_critical_errors(),
        "Rotary Indexed Shaft sample must verify crash-free in CylindricalStock, got: {:#?}",
        sim.diagnostics
    );
    let profiles = builtin_post_profiles();
    let linux_4ax = profiles.iter().find(|p| p.id == "linuxcnc_4axis").unwrap();
    let grbl_wrap = profiles
        .iter()
        .find(|p| p.id == "grbl_rotary_wrap")
        .unwrap();
    let post_files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        post_profile: linux_4ax,
        project_label: &proj.project_name,
        program_stem: "rotary_shaft",
    })
    .unwrap();
    assert_eq!(post_files.len(), 1);
    assert!(
        post_files[0].content.contains("G93") && post_files[0].content.contains("A90.000"),
        "Expected G93 inverse-time and A90.000 indexed moves in LinuxCNC 4-axis output"
    );

    // 4. Switching to 3-axis `grbl` post triggers a helpful compatibility warning
    proj.setups[0].post_profile = "grbl".to_string();
    let val_warn = validate_project(&proj, None, Some(&cad_doc));
    assert!(val_warn.is_valid());
    assert!(
        val_warn
            .diagnostics
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Warning && d.message.contains("3-axis")),
        "Expected 3-axis post warning on rotary setup: {:?}",
        val_warn.diagnostics
    );

    // 5. Wrapped Rotary Engraving (`Z+X+A`) round-trips, validates, simulates crash-free,
    //    and posts cleanly to both `linuxcnc_4axis` (G93) and `grbl_rotary_wrap` (Y-swapped)!
    let mut wrap_proj = build_rotary_wrapped_engraving_project(&starter.tools);
    let wrap_toml = wrap_proj.to_toml_string().unwrap();
    assert!(wrap_toml.contains("wrap_cylinder"));
    assert_eq!(
        wrap_toml,
        ProjectDocument::from_toml_str(&wrap_toml)
            .unwrap()
            .to_toml_string()
            .unwrap()
    );
    let empty_cad = CadDocument::empty();
    let wrap_val = validate_project(&wrap_proj, None, Some(&empty_cad));
    assert!(
        wrap_val.is_valid() && wrap_val.warning_count() == 0,
        "Wrapped Rotary Engraving sample should validate cleanly: {:?}",
        wrap_val.diagnostics
    );
    let mut wrap_cache = ToolpathCache::new(16);
    let wrap_batch = common::run_generate_blocking(&mut wrap_proj, &empty_cad, &mut wrap_cache, 1);
    assert!(
        wrap_batch.is_ok() && wrap_batch.generated.len() == 2,
        "Expected both wrapped rotary ops to generate cleanly, got errors={:?}, gen={}",
        wrap_batch.errors,
        wrap_batch.generated.len()
    );
    let wrap_sim = simulate_project_setup(&SetupSimRequest {
        project: &wrap_proj,
        setup_idx: 0,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &wrap_cache,
        kinematics: resolve_kinematics_for_key("linuxcnc_4axis", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&wrap_proj, 0, &empty_cad, 1, &wrap_cache)
    })
    .unwrap();
    assert!(
        !wrap_sim.has_critical_errors(),
        "Wrapped Rotary Engraving sample must verify crash-free, got: {:#?}",
        wrap_sim.diagnostics
    );
    let wrap_post_linux = post_process_project_setup(&SetupPostRequest {
        project: &wrap_proj,
        setup_idx: 0,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &wrap_cache,
        post_profile: linux_4ax,
        project_label: &wrap_proj.project_name,
        program_stem: "rotary_wrap",
    })
    .unwrap();
    assert!(wrap_post_linux.iter().any(|f| f.content.contains("G93")));

    let wrap_post_grbl = post_process_project_setup(&SetupPostRequest {
        project: &wrap_proj,
        setup_idx: 0,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &wrap_cache,
        post_profile: grbl_wrap,
        project_label: &wrap_proj.project_name,
        program_stem: "rotary_wrap",
    })
    .unwrap();
    assert!(!wrap_post_grbl.is_empty());
    for f in &wrap_post_grbl {
        let motion_lines_have_a = f.content.lines().any(|line| {
            let trimmed = line.trim();
            !trimmed.starts_with('(')
                && !trimmed.starts_with(';')
                && trimmed.split_whitespace().any(|tok| tok.starts_with('A'))
        });
        assert!(
            !motion_lines_have_a && f.content.contains('Y'),
            "grbl_rotary_wrap must swap A onto Y and emit zero A motion words in {}",
            f.filename
        );
    }

    // 6. Simultaneous 4-Axis Helical Flute (`X+Y+Z+A`) round-trips, validates, simulates
    //    crash-free, and posts simultaneous `G93 X Y Z A` G-code on linuxcnc_4axis & grblhal_4axis!
    let flute_stl = chip_fixtures::sample_helical_flute_shaft_stl_bytes();
    let flute_doc = load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &flute_stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let flute_sha = compute_sha256_hex(&flute_stl);
    let mut flute_proj = build_rotary_helical_flute_project(
        "helical_flute_shaft.stl".to_string(),
        &flute_sha,
        &starter.tools,
    );
    let flute_toml = flute_proj.to_toml_string().unwrap();
    assert!(flute_toml.contains("rotary_4axis_sim"));
    assert_eq!(
        flute_toml,
        ProjectDocument::from_toml_str(&flute_toml)
            .unwrap()
            .to_toml_string()
            .unwrap()
    );
    let flute_val = validate_project(&flute_proj, None, Some(&flute_doc));
    assert!(
        flute_val.is_valid() && flute_val.warning_count() == 0,
        "Simultaneous 4-Axis Helical Flute should validate cleanly: {:?}",
        flute_val.diagnostics
    );
    let mut flute_cache = ToolpathCache::new(16);
    let flute_batch =
        common::run_generate_blocking(&mut flute_proj, &flute_doc, &mut flute_cache, 1);
    assert!(
        flute_batch.is_ok() && flute_batch.generated.len() == 2,
        "Expected both simultaneous 4-axis ops to generate cleanly: {:?}",
        flute_batch.errors
    );
    let flute_sim = simulate_project_setup(&SetupSimRequest {
        project: &flute_proj,
        setup_idx: 0,
        cad_doc: &flute_doc,
        cad_revision: 1,
        cache: &flute_cache,
        kinematics: resolve_kinematics_for_key("linuxcnc_4axis", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&flute_proj, 0, &flute_doc, 1, &flute_cache)
    })
    .unwrap();
    assert!(
        !flute_sim.has_critical_errors(),
        "Simultaneous 4-Axis Helical Flute must verify crash-free, got: {:#?}",
        flute_sim.diagnostics
    );
    let grblhal_4ax = profiles.iter().find(|p| p.id == "grblhal_4axis").unwrap();
    for prof in [linux_4ax, grblhal_4ax] {
        let files = post_process_project_setup(&SetupPostRequest {
            project: &flute_proj,
            setup_idx: 0,
            cad_doc: &flute_doc,
            cad_revision: 1,
            cache: &flute_cache,
            post_profile: prof,
            project_label: &flute_proj.project_name,
            program_stem: "helical_flute",
        })
        .unwrap();
        assert_eq!(files.len(), 1);
        let gcode = &files[0].content;
        assert!(gcode.contains("G93"), "{} must emit G93", prof.id);
        let has_simultaneous_xyza = gcode.lines().any(|line| {
            let t = line.trim();
            !t.starts_with('(')
                && !t.starts_with(';')
                && t.contains('X')
                && t.contains('Y')
                && t.contains('Z')
                && t.contains('A')
                && t.contains('F')
        });
        assert!(
            has_simultaneous_xyza,
            "{} must emit simultaneous X Y Z A F blocks",
            prof.id
        );
    }
}

#[test]
fn tutorial_rotary_projects_roundtrip_simulate_crash_free_and_post() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::{
        sample_helical_flute_shaft_stl_bytes, sample_rotary_shaft_stl_bytes,
        tutorial_indexed_4side_block_step,
    };
    use chip_post::builtin_post_profiles;
    use chip_sim::SimResolution;

    let starter = default_starter_tool_library();
    let profiles = builtin_post_profiles();
    let linux_4ax = profiles.iter().find(|p| p.id == "linuxcnc_4axis").unwrap();
    let grblhal_4ax = profiles.iter().find(|p| p.id == "grblhal_4axis").unwrap();
    let grbl_wrap = profiles
        .iter()
        .find(|p| p.id == "grbl_rotary_wrap")
        .unwrap();

    // 1. Tutorial 10 — Rotary Axial Parallel (-60°..+60°) + Continuous Spiral (Z+X+A)
    let shaft_stl = sample_rotary_shaft_stl_bytes();
    let shaft_doc = load_mesh_cad_document(
        "09-rotary-shaft.stl",
        &shaft_stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let shaft_sha = compute_sha256_hex(&shaft_stl);
    let mut axial_proj = build_tutorial_rotary_axial_parallel_project(
        "09-rotary-shaft.stl".to_string(),
        &shaft_sha,
        &starter.tools,
    );
    let axial_toml = axial_proj.to_toml_string().unwrap();
    assert!(axial_toml.contains("axial_parallel"));
    assert!(axial_toml.contains("continuous_spiral"));
    assert_eq!(
        axial_toml,
        ProjectDocument::from_toml_str(&axial_toml)
            .unwrap()
            .to_toml_string()
            .unwrap()
    );
    let axial_val = validate_project(&axial_proj, None, Some(&shaft_doc));
    assert!(
        axial_val.is_valid() && axial_val.warning_count() == 0,
        "Tutorial 10 Axial Parallel validation issues: {:?}",
        axial_val.diagnostics
    );
    let mut axial_cache = ToolpathCache::new(16);
    let axial_batch =
        common::run_generate_blocking(&mut axial_proj, &shaft_doc, &mut axial_cache, 1);
    assert!(
        axial_batch.is_ok() && axial_batch.generated.len() == 2,
        "Tutorial 10 Axial Parallel generation errors: {:?}",
        axial_batch.errors
    );
    let axial_sim = simulate_project_setup(&SetupSimRequest {
        project: &axial_proj,
        setup_idx: 0,
        cad_doc: &shaft_doc,
        cad_revision: 1,
        cache: &axial_cache,
        kinematics: resolve_kinematics_for_key("linuxcnc_4axis", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&axial_proj, 0, &shaft_doc, 1, &axial_cache)
    })
    .unwrap();
    assert!(
        !axial_sim.has_critical_errors(),
        "Tutorial 10 Axial Parallel must have 0 critical errors in CylindricalStock: {:#?}",
        axial_sim.diagnostics
    );
    let axial_post_lcnc = post_process_project_setup(&SetupPostRequest {
        project: &axial_proj,
        setup_idx: 0,
        cad_doc: &shaft_doc,
        cad_revision: 1,
        cache: &axial_cache,
        post_profile: linux_4ax,
        project_label: &axial_proj.project_name,
        program_stem: "rotary_axial",
    })
    .unwrap();
    assert!(axial_post_lcnc[0].content.contains("G93"));
    let axial_post_wrap = post_process_project_setup(&SetupPostRequest {
        project: &axial_proj,
        setup_idx: 0,
        cad_doc: &shaft_doc,
        cad_revision: 1,
        cache: &axial_cache,
        post_profile: grbl_wrap,
        project_label: &axial_proj.project_name,
        program_stem: "rotary_axial",
    })
    .unwrap();
    assert!(!axial_post_wrap.is_empty());
    for f in &axial_post_wrap {
        let has_a_word = f.content.lines().any(|line| {
            let t = line.trim();
            !t.starts_with('(')
                && !t.starts_with(';')
                && t.split_whitespace().any(|tok| tok.starts_with('A'))
        });
        assert!(
            !has_a_word && f.content.contains('Y'),
            "grbl_rotary_wrap must swap A onto Y with zero A words in {}",
            f.filename
        );
    }

    // 2. Tutorial 11 — Indexed 3+1 Multi-Face STEP Block (0°, 45°, 90°, 180°, 270°)
    let block_step = tutorial_indexed_4side_block_step().unwrap();
    let block_doc = MonstertruckKernel
        .load_step_bytes(
            "11-indexed-multiface-block.step",
            block_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let block_sha = compute_sha256_hex(block_step.as_bytes());
    let mut idx_proj = build_tutorial_indexed_step_multiface_project(
        &block_doc,
        "11-indexed-multiface-block.step".to_string(),
        &block_sha,
        &starter.tools,
    );
    assert_eq!(idx_proj.setups[0].operations.len(), 5);
    let idx_toml = idx_proj.to_toml_string().unwrap();
    assert!(idx_toml.contains("indexed3_plus1"));
    assert_eq!(
        idx_toml,
        ProjectDocument::from_toml_str(&idx_toml)
            .unwrap()
            .to_toml_string()
            .unwrap()
    );
    let idx_val = validate_project(&idx_proj, None, Some(&block_doc));
    assert!(
        idx_val.is_valid() && idx_val.warning_count() == 0,
        "Tutorial 11 Indexed STEP validation issues: {:?}",
        idx_val.diagnostics
    );
    let mut idx_cache = ToolpathCache::new(16);
    let idx_batch = common::run_generate_blocking(&mut idx_proj, &block_doc, &mut idx_cache, 1);
    assert!(
        idx_batch.is_ok() && idx_batch.generated.len() == 5,
        "Tutorial 11 Indexed STEP generation errors: {:?}",
        idx_batch.errors
    );
    let idx_sim = simulate_project_setup(&SetupSimRequest {
        project: &idx_proj,
        setup_idx: 0,
        cad_doc: &block_doc,
        cad_revision: 1,
        cache: &idx_cache,
        kinematics: resolve_kinematics_for_key("linuxcnc_4axis", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&idx_proj, 0, &block_doc, 1, &idx_cache)
    })
    .unwrap();
    assert!(
        !idx_sim.has_critical_errors(),
        "Tutorial 11 Indexed STEP must have 0 critical errors in CylindricalStock: {:#?}",
        idx_sim.diagnostics
    );
    let idx_post = post_process_project_setup(&SetupPostRequest {
        project: &idx_proj,
        setup_idx: 0,
        cad_doc: &block_doc,
        cad_revision: 1,
        cache: &idx_cache,
        post_profile: linux_4ax,
        project_label: &idx_proj.project_name,
        program_stem: "indexed_multiface",
    })
    .unwrap();
    assert_eq!(idx_post.len(), 1);
    for word in ["A45.000", "A90.000", "A180.000", "A270.000"] {
        assert!(
            idx_post[0].content.contains(word),
            "Tutorial 11 Indexed STEP G-code must contain {word}"
        );
    }

    // 3. Tutorial 12 — Simultaneous 4-Axis Auto-Tilt Spiral vs. Fixed-Offset Helical Flowline
    let flute_stl = sample_helical_flute_shaft_stl_bytes();
    let flute_doc = load_mesh_cad_document(
        "10-helical-flute-shaft.stl",
        &flute_stl,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let flute_sha = compute_sha256_hex(&flute_stl);
    let mut flow_proj = build_tutorial_rotary_4axis_flowline_project(
        "10-helical-flute-shaft.stl".to_string(),
        &flute_sha,
        &starter.tools,
    );
    assert_eq!(flow_proj.setups[0].operations.len(), 3);
    let flow_toml = flow_proj.to_toml_string().unwrap();
    assert!(flow_toml.contains("surface_normal_auto_tilt"));
    assert!(flow_toml.contains("fixed_lateral_offset"));
    assert!(flow_toml.contains("helical_flowline"));
    assert_eq!(
        flow_toml,
        ProjectDocument::from_toml_str(&flow_toml)
            .unwrap()
            .to_toml_string()
            .unwrap()
    );
    let flow_val = validate_project(&flow_proj, None, Some(&flute_doc));
    assert!(
        flow_val.is_valid() && flow_val.warning_count() == 0,
        "Tutorial 12 4-Axis Flowline validation issues: {:?}",
        flow_val.diagnostics
    );
    let mut flow_cache = ToolpathCache::new(16);
    let flow_batch = common::run_generate_blocking(&mut flow_proj, &flute_doc, &mut flow_cache, 1);
    assert!(
        flow_batch.is_ok() && flow_batch.generated.len() == 3,
        "Tutorial 12 4-Axis Flowline generation errors: {:?}",
        flow_batch.errors
    );
    let flow_sim = simulate_project_setup(&SetupSimRequest {
        project: &flow_proj,
        setup_idx: 0,
        cad_doc: &flute_doc,
        cad_revision: 1,
        cache: &flow_cache,
        kinematics: resolve_kinematics_for_key("grblhal_4axis", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&flow_proj, 0, &flute_doc, 1, &flow_cache)
    })
    .unwrap();
    assert!(
        !flow_sim.has_critical_errors(),
        "Tutorial 12 4-Axis Flowline must have 0 critical errors in CylindricalStock: {:#?}",
        flow_sim.diagnostics
    );
    for prof in [linux_4ax, grblhal_4ax] {
        let files = post_process_project_setup(&SetupPostRequest {
            project: &flow_proj,
            setup_idx: 0,
            cad_doc: &flute_doc,
            cad_revision: 1,
            cache: &flow_cache,
            post_profile: prof,
            project_label: &flow_proj.project_name,
            program_stem: "rotary_4axis_flowline",
        })
        .unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].content.contains("G93"));
        assert!(
            files[0].content.lines().any(|line| {
                let t = line.trim();
                !t.starts_with('(')
                    && !t.starts_with(';')
                    && t.contains('X')
                    && t.contains('Y')
                    && t.contains('Z')
                    && t.contains('A')
                    && t.contains('F')
            }),
            "{} must emit simultaneous X Y Z A F blocks",
            prof.id
        );
    }
}

#[test]
fn milestone_37_tutorial_16_yup_stl_and_tilted_step_simulate_crash_free() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::tutorial_yup_bracket_stl_bytes;
    use chip_sim::{MachineKinematicsConfig, SimResolution};

    let starter = default_starter_tool_library();

    // 1. Verify Tutorial 16 Y-up STL fixture is watertight, transforms to 90x60x27 mm at Z>=0,
    // validates cleanly, and simulates crash-free with 0 errors.
    let stl_bytes = tutorial_yup_bracket_stl_bytes();
    let raw_stl = load_mesh_cad_document(
        "16-yup-bracket.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    assert!(raw_stl.meshes[0].diagnostics.is_watertight);
    let sha_stl = compute_sha256_hex(&stl_bytes);
    let mut stl_proj = build_tutorial_16_yup_stl_project(
        "16-yup-bracket.stl".to_string(),
        &sha_stl,
        &starter.tools,
        true,
    );
    let transformed_stl = raw_stl.transformed(&stl_proj.models[0].transform);
    let sz = transformed_stl.aabb_mm.size();
    assert!((sz.x - 90.0).abs() < 0.05, "sz={sz:?}");
    assert!((sz.y - 60.0).abs() < 0.05, "sz={sz:?}");
    assert!((sz.z - 27.0).abs() < 0.05, "sz={sz:?}");
    assert!(transformed_stl.aabb_mm.min.z.abs() < 1e-4);

    let val_stl = validate_project(&stl_proj, None, Some(&transformed_stl));
    assert_eq!(
        val_stl.error_count(),
        0,
        "Tutorial 16 STL validation failed: {:?}",
        val_stl.diagnostics
    );
    let mut cache_stl = ToolpathCache::new(32);
    let gen_stl = common::run_generate_blocking(&mut stl_proj, &transformed_stl, &mut cache_stl, 1);
    assert!(
        gen_stl.errors.is_empty(),
        "STL generation errors: {gen_stl:?}"
    );
    let sim_stl = simulate_project_setup(&SetupSimRequest {
        project: &stl_proj,
        setup_idx: 0,
        cad_doc: &transformed_stl,
        cad_revision: 1,
        cache: &cache_stl,
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&stl_proj, 0, &transformed_stl, 1, &cache_stl)
    })
    .unwrap();
    assert!(
        !sim_stl.has_critical_errors(),
        "STL sim diagnostics: {:?}",
        sim_stl.diagnostics
    );

    // 2. Verify Tutorial 16 Tilted STEP 2-Setup project (Setup 1 G54 + Setup 2 G55 flip)
    // omits zero extra_z_rot_deg in TOML, validates cleanly, and simulates both Setups crash-free.
    let step_str = sample_multi_feature_bracket_step(true).unwrap();
    let step_doc = MonstertruckKernel
        .load_step_bytes(
            "16-tilted-bracket.step",
            step_str.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sha_step = compute_sha256_hex(step_str.as_bytes());
    let mut step_proj = build_tutorial_16_tilted_step_project(
        &step_doc,
        "16-tilted-bracket.step".to_string(),
        &sha_step,
        &starter.tools,
    );
    let toml_step = step_proj.to_toml_string().unwrap();
    assert!(
        !toml_step.contains("extra_z_rot_deg"),
        "zero extra_z_rot_deg should be omitted from TOML"
    );
    assert_eq!(step_proj.setups.len(), 2);
    let val_step = validate_project(&step_proj, None, Some(&step_doc));
    assert_eq!(
        val_step.error_count(),
        0,
        "Tutorial 16 STEP validation failed: {:?}",
        val_step.diagnostics
    );
    let mut cache_step = ToolpathCache::new(32);
    let gen_step = common::run_generate_blocking(&mut step_proj, &step_doc, &mut cache_step, 1);
    assert!(
        gen_step.errors.is_empty(),
        "STEP generation errors: {gen_step:?}"
    );
    for s_idx in 0..2 {
        let sim_step = simulate_project_setup(&SetupSimRequest {
            project: &step_proj,
            setup_idx: s_idx,
            cad_doc: &step_doc,
            cad_revision: 1,
            cache: &cache_step,
            kinematics: MachineKinematicsConfig::default(),
            resolution: SimResolution::Standard,
            cancel: None,
            ..SetupSimRequest::new(&step_proj, s_idx, &step_doc, 1, &cache_step)
        })
        .unwrap();
        assert!(
            !sim_step.has_critical_errors(),
            "STEP setup {s_idx} sim diagnostics: {:?}",
            sim_step.diagnostics
        );
    }
}

/// Builds a watertight binary STL of a two-sided stepped block:
/// - Lower flange: `X ∈ [0, 60], Y ∈ [0, 50], Z ∈ [0, 10]`
/// - Upper centered boss: `X ∈ [14, 46], Y ∈ [12, 38], Z ∈ [10, 16]`
fn build_two_sided_stepped_block_stl_bytes() -> Vec<u8> {
    let mut tris: Vec<([f32; 3], [f32; 3], [f32; 3])> = Vec::new();
    let mut push_quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| {
        tris.push((a, b, c));
        tris.push((a, c, d));
    };

    // Lower flange (0..60, 0..50, 0..10)
    let (x0, x1, y0, y1, z0, z1) = (0.0_f32, 60.0_f32, 0.0_f32, 50.0_f32, 0.0_f32, 10.0_f32);
    // Upper boss (14..46, 12..38, 10..16)
    let (bx0, bx1, by0, by1, bz1) = (14.0_f32, 46.0_f32, 12.0_f32, 38.0_f32, 16.0_f32);

    // Bottom face (Z = 0, normal -Z)
    push_quad([x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]);
    // Lower side walls
    push_quad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]); // -Y
    push_quad([x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]); // +Y
    push_quad([x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]); // -X
    push_quad([x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]); // +X

    // Stepped shelf on Z = 10 surrounding boss (4 non-overlapping rectangles, normal +Z)
    push_quad([x0, y0, z1], [x1, y0, z1], [x1, by0, z1], [x0, by0, z1]); // south strip
    push_quad([x0, by1, z1], [x1, by1, z1], [x1, y1, z1], [x0, y1, z1]); // north strip
    push_quad([x0, by0, z1], [bx0, by0, z1], [bx0, by1, z1], [x0, by1, z1]); // west strip
    push_quad([bx1, by0, z1], [x1, by0, z1], [x1, by1, z1], [bx1, by1, z1]); // east strip

    // Boss walls (Z = 10..16)
    push_quad(
        [bx0, by0, z1],
        [bx1, by0, z1],
        [bx1, by0, bz1],
        [bx0, by0, bz1],
    ); // -Y
    push_quad(
        [bx1, by1, z1],
        [bx0, by1, z1],
        [bx0, by1, bz1],
        [bx1, by1, bz1],
    ); // +Y
    push_quad(
        [bx0, by1, z1],
        [bx0, by0, z1],
        [bx0, by0, bz1],
        [bx0, by1, bz1],
    ); // -X
    push_quad(
        [bx1, by0, z1],
        [bx1, by1, z1],
        [bx1, by1, bz1],
        [bx1, by0, bz1],
    ); // +X

    // Boss top face (Z = 16, normal +Z)
    push_quad(
        [bx0, by0, bz1],
        [bx1, by0, bz1],
        [bx1, by1, bz1],
        [bx0, by1, bz1],
    );

    let mut bytes = Vec::with_capacity(84 + tris.len() * 50);
    bytes.extend_from_slice(&[0u8; 80]);
    bytes.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for (v0, v1, v2) in tris {
        let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
        let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
        let nx = e1[1] * e2[2] - e1[2] * e2[1];
        let ny = e1[2] * e2[0] - e1[0] * e2[2];
        let nz = e1[0] * e2[1] - e1[1] * e2[0];
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        for c in [nx / len, ny / len, nz / len] {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        for v in [v0, v1, v2] {
            for c in v {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    bytes
}

#[test]
fn milestone_62_two_sided_carryover_cache_invalidation_cpu_gpu_parity_and_async_waves() {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_cam::{
        BoxAnchor27, HeightReference, HeightSpec, MachiningBoundaryMode, Operation, OperationKind,
        Setup, StockConfig, StrategyParams, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
    };
    use chip_math::ParamLength;
    use chip_project::{JobDispatcher, compute_operation_input_hash, simulate_all_setups};
    use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};

    let stl_bytes = build_two_sided_stepped_block_stl_bytes();
    let cad_doc = load_mesh_cad_document(
        "stepped_block.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap();
    let starter = default_starter_tool_library();
    let flat_6 = starter.tools[0].clone();

    let make_project = || -> ProjectDocument {
        let mut proj = ProjectDocument::new("Two-Sided Stepped Block M62");
        proj.tools.push(flat_6.clone());

        let mut s1 = Setup::new("setup_1", "Setup 1 - Top Op", WorkOffsetSlot::G54);
        s1.wcs.orientation = WcsOrientationMode::ModelOrientation {
            flip_z: false,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        s1.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        s1.stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(3.0),
            side_neg_x: ParamLength::from_mm(3.0),
            side_pos_y: ParamLength::from_mm(3.0),
            side_neg_y: ParamLength::from_mm(3.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(1.0),
            bottom_offset_z: ParamLength::from_mm(5.0),
            sheet_thickness_z: ParamLength::from_mm(12.0),
            round_increment_mm: None,
        };

        let mut op1_face =
            Operation::new("op1_face_top", "Op 1.1 - Face Top", OperationKind::Facing);
        op1_face.tool_id = Some(flat_6.id.clone());
        op1_face.preset_id = flat_6.presets.first().map(|p| p.id.clone());
        op1_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op1_face.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op1_face.passes.multiple_depths = false;
        op1_face.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        s1.operations.push(op1_face);

        let mut op1 = Operation::new(
            "op1_top_rough",
            "Op 1.2 - 3D Adaptive Top",
            OperationKind::Adaptive3D,
        );
        op1.tool_id = Some(flat_6.id.clone());
        op1.preset_id = flat_6.presets.first().map(|p| p.id.clone());
        op1.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op1.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.0);
        op1.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op1.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Adaptive3D(p) = op1.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.max_roughing_stepdown = ParamLength::from_mm(5.0);
            p.fine_stepdown = ParamLength::from_mm(2.0);
            p.detect_flats = true;
            p.adaptive.optimal_load = ParamLength::from_mm(2.2);
        }
        s1.operations.push(op1);

        let mut s2 = Setup::new("setup_2", "Setup 2 - Flip Bottom Op", WorkOffsetSlot::G55);
        s2.wcs.orientation = WcsOrientationMode::ModelOrientation {
            flip_z: true,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        s2.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        s2.stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(3.0),
            side_neg_x: ParamLength::from_mm(3.0),
            side_pos_y: ParamLength::from_mm(3.0),
            side_neg_y: ParamLength::from_mm(3.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(5.0),
            bottom_offset_z: ParamLength::from_mm(1.0),
            sheet_thickness_z: ParamLength::from_mm(12.0),
            round_increment_mm: None,
        };
        s2.carryover_from_setup_id = Some("setup_1".to_string());

        let mut op2_face = Operation::new(
            "op2_face_hat",
            "Op 2.1 - Face Bottom Hat",
            OperationKind::Facing,
        );
        op2_face.tool_id = Some(flat_6.id.clone());
        op2_face.preset_id = flat_6.presets.first().map(|p| p.id.clone());
        op2_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op2_face.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op2_face.passes.multiple_depths = true;
        op2_face.passes.max_stepdown = ParamLength::from_mm(2.5);
        op2_face.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        s2.operations.push(op2_face);

        let mut op2 = Operation::new(
            "op2_bottom_rest",
            "Op 2.2 - Rest Profile Skirt",
            OperationKind::Adaptive3D,
        );
        op2.tool_id = Some(flat_6.id.clone());
        op2.preset_id = flat_6.presets.first().map(|p| p.id.clone());
        op2.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op2.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        op2.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op2.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Adaptive3D(p) = op2.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.max_roughing_stepdown = ParamLength::from_mm(4.0);
            p.fine_stepdown = ParamLength::from_mm(2.0);
            p.detect_flats = true;
            p.adaptive.optimal_load = ParamLength::from_mm(2.2);
        }
        s2.operations.push(op2);

        proj.setups = vec![s1, s2];
        proj
    };

    // 1. Cache invalidation: editing Setup 1 changes Setup 2's OperationInputHash
    let mut proj_carry = make_project();
    let h2_before = compute_operation_input_hash(&proj_carry, 1, 0, 1).unwrap();
    let mut proj_edited = make_project();
    proj_edited.setups[0].operations[0]
        .passes
        .stock_to_leave_axial = ParamLength::from_mm(0.25);
    assert_ne!(
        h2_before,
        compute_operation_input_hash(&proj_edited, 1, 0, 1).unwrap(),
        "editing Setup 1 must invalidate Setup 2 carryover OperationInputHash"
    );

    let mut cache_carry = ToolpathCache::new(32);
    let batch_carry = common::run_generate_blocking(&mut proj_carry, &cad_doc, &mut cache_carry, 1);
    assert!(
        batch_carry.is_ok(),
        "carry gen errors: {:?}",
        batch_carry.errors
    );
    let carry_dist = cache_carry
        .get_for_operation(&proj_carry, 1, 1, 1)
        .unwrap()
        .1
        .stats
        .cutting_distance_mm;

    // 2. CPU vs. GPU parity on Setup 2 carried-over Tri-Dexel simulation
    let run_sim = |backend_choice| {
        simulate_all_setups(&chip_project::AllSetupsSimRequest {
            project: &proj_carry,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &cache_carry,
            project_dir: None,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::TriDexel,
            backend_choice,
            verify_config: Default::default(),
            evaluate_surface_finish: false,
            cancel: None,
            progress: None,
        })
        .unwrap()
    };
    let sim2_cpu = &run_sim(SimComputeBackendChoice::Cpu)[1];
    let sim2_gpu = &run_sim(SimComputeBackendChoice::Auto)[1];
    assert!(
        !sim2_cpu.has_critical_errors(),
        "cpu diags: {:?}",
        sim2_cpu.diagnostics
    );
    assert!(
        !sim2_gpu.has_critical_errors(),
        "gpu diags: {:?}",
        sim2_gpu.diagnostics
    );
    let vol_rel_diff = (sim2_gpu.remaining_stock_volume_mm3 - sim2_cpu.remaining_stock_volume_mm3)
        .abs()
        / sim2_cpu.remaining_stock_volume_mm3.max(1.0);
    assert!(
        vol_rel_diff < 0.005,
        "CPU vs GPU carried-over remaining volume diff {:.3}% >= 0.5%",
        vol_rel_diff * 100.0
    );
    let err_cpu = sim2_cpu.error_report.as_ref().unwrap();
    let err_gpu = sim2_gpu.error_report.as_ref().unwrap();
    assert!(
        (err_gpu.in_tolerance_surface_pct - err_cpu.in_tolerance_surface_pct).abs() < 1.0,
        "CPU vs GPU In-Tol parity mismatch: cpu={:.2}%, gpu={:.2}%",
        err_cpu.in_tolerance_surface_pct,
        err_gpu.in_tolerance_surface_pct
    );

    // 3. Non-blocking JobDispatcher background wave test for carryover chain
    let mut proj_async = make_project();
    let mut cache_async = ToolpathCache::new(32);
    let mut dispatcher = JobDispatcher::new(None);
    let queued = common::run_dispatch_operations(
        &mut proj_async,
        &mut dispatcher,
        std::sync::Arc::new(cad_doc),
        1,
        &cache_async,
        None,
        None,
    );
    assert_eq!(queued, 4);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while dispatcher.is_busy() && std::time::Instant::now() < deadline {
        let _ = common::run_poll_events(&mut proj_async, &mut dispatcher, &mut cache_async, 1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = common::run_poll_events(&mut proj_async, &mut dispatcher, &mut cache_async, 1);
    assert!(!dispatcher.is_busy(), "JobDispatcher timed out");
    let (_, tp2_async) = cache_async
        .get_for_operation(&proj_async, 1, 1, 1)
        .expect("Setup 2 op must be Clean in async cache");
    assert!(
        (tp2_async.stats.cutting_distance_mm - carry_dist).abs() < 1.0,
        "async JobDispatcher carryover toolpath must match blocking batch"
    );
}
