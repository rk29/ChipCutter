use chip_cad::{CadKernel, MonstertruckKernel};
use chip_demos::*;
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_project::*;
use chip_tools::default_starter_tool_library;

use super::common;

#[test]
fn chipz_bundle_pins_deterministic_zip_metadata_and_custom_post_entries() {
    use chip_post::{BUILTIN_GRBL_TOML, PostProfile};

    let step_bytes = sample_multi_feature_bracket_step(false)
        .unwrap()
        .into_bytes();
    let mut proj = ProjectDocument::new("Portable Bundle Job");
    proj.models.push(ModelEntry {
        id: "model_1".to_string(),
        path: "bracket.step".to_string(),
        sha256: compute_sha256_hex(&step_bytes),
        role: Default::default(),
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    let starter = default_starter_tool_library();
    proj.ensure_tool_embedded(&starter.tools[0]);
    proj.setups[0].post_profile = "shop_custom_grbl".to_string();

    let mut custom_post = PostProfile::from_toml_str("custom", BUILTIN_GRBL_TOML).unwrap();
    custom_post.id = "shop_custom_grbl".to_string();
    custom_post.name = "Shop Custom GRBL".to_string();

    let (bytes_1, sum_1) = pack_chipz_bundle_bytes(
        &proj,
        None,
        &[("model_1", &step_bytes)],
        std::slice::from_ref(&custom_post),
    )
    .unwrap();
    let (bytes_2, _) = pack_chipz_bundle_bytes(
        &proj,
        None,
        &[("model_1", &step_bytes)],
        std::slice::from_ref(&custom_post),
    )
    .unwrap();
    assert_eq!(
        bytes_1, bytes_2,
        ".chipz archive output must be byte-for-byte deterministic"
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes_1)).unwrap();
    assert!(archive.len() >= 3);
    for idx in 0..archive.len() {
        let entry = archive.by_index(idx).unwrap();
        let name = entry.name().unwrap().into_owned();
        assert_eq!(
            entry.system(),
            zip::System::Unix,
            ".chipz entry '{name}' must pin System::Unix"
        );
        assert_eq!(
            entry.external_attributes(),
            0o100644 << 16,
            ".chipz entry '{name}' must pin 0o100644 permissions"
        );
        assert_eq!(
            entry.last_modified(),
            Some(zip::DateTime::default()),
            ".chipz entry '{name}' must pin DOS epoch timestamp"
        );
    }
    assert_eq!(sum_1.model_files, vec!["models/bracket.step".to_string()]);
    assert_eq!(
        sum_1.custom_post_files,
        vec!["posts/shop_custom_grbl.post.toml".to_string()]
    );
}

#[test]
fn pure2d_dxf_chipz_bundle_packs_and_unpacks_vector_assets() {
    use chip_fixtures::sample_router_panel_dxf;

    let starter = default_starter_tool_library();
    let dxf_bytes = sample_router_panel_dxf();
    let proj =
        build_pure2d_router_panel_demo_project(Some("panel.dxf".to_string()), &starter.tools);

    let (bundle_bytes, sum) = pack_chipz_bundle_with_options(&ChipzPackOptions {
        project: &proj,
        project_dir: None,
        fallback_model_bytes: &[],
        fallback_vector_bytes: &[("sketch_panel", &dxf_bytes)],
        extra_custom_posts: &[],
    })
    .unwrap();
    assert!(sum.model_files.is_empty());
    assert_eq!(sum.vector_files, vec!["vectors/panel.dxf".to_string()]);

    let tmp = std::env::temp_dir().join(format!("chipz_pure2d_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let unpacked = unpack_chipz_bytes(&bundle_bytes, &tmp).unwrap();
    assert!(unpacked.project.models.is_empty());
    assert_eq!(unpacked.project.sketches.len(), 1);
    assert!(tmp.join("vectors/panel.dxf").is_file());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn engraved_nameplate_demo_passes_sim_and_chipz_bundles_custom_ttf_fonts() {
    use chip_cad::CadDocument;
    use chip_sim::SimResolution;
    use chip_sketch::{BUILTIN_DEJAVU_SANS_BOLD_TTF, SketchEntity, SketchFontSource};

    let starter = default_starter_tool_library();
    let mut proj = build_engraved_nameplate_demo_project(&starter.tools);
    assert!(proj.models.is_empty());
    assert_eq!(proj.sketches.len(), 1);
    assert_eq!(proj.setups[0].operations.len(), 5);

    let empty_cad = CadDocument::empty();
    let mut cache = ToolpathCache::new(32);
    let batch = common::run_generate_blocking(&mut proj, &empty_cad, &mut cache, 1);
    assert!(batch.is_ok(), "nameplate batch errors: {:?}", batch.errors);
    assert_eq!(batch.generated.len(), 5);

    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &cache,
        kinematics: resolve_kinematics_for_key("grbl", None),
        resolution: SimResolution::Standard,
        cancel: None,
        ..SetupSimRequest::new(&proj, 0, &empty_cad, 1, &cache)
    })
    .unwrap();
    assert!(
        !sim.has_critical_errors(),
        "Nameplate + Text demo must pass heightfield sim with 0 crashes/gouges, got: {:?}",
        sim.diagnostics
    );

    // Verify custom `.ttf` font asset packing & SHA-256 verification inside `.chipz` (`fonts/*`)
    let tmp_src = std::env::temp_dir().join(format!("chipz_font_src_{}", std::process::id()));
    let tmp_dst = std::env::temp_dir().join(format!("chipz_font_dst_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_src);
    let _ = std::fs::remove_dir_all(&tmp_dst);
    std::fs::create_dir_all(&tmp_src).unwrap();
    let custom_ttf_path = tmp_src.join("CustomSansBold.ttf");
    std::fs::write(&custom_ttf_path, BUILTIN_DEJAVU_SANS_BOLD_TTF).unwrap();

    if let Some(ent) = proj.sketches[0]
        .entities
        .iter_mut()
        .find(|e| e.id == "ent_title_ttf")
        && let SketchEntity::Text(txt) = &mut ent.entity
    {
        txt.font = SketchFontSource::CustomFile {
            path: "CustomSansBold.ttf".to_string(),
            sha256: String::new(),
            face_index: 0,
        };
    }

    let (bundle_bytes, sum) = pack_chipz_bundle_bytes(&proj, Some(&tmp_src), &[], &[]).unwrap();
    assert_eq!(sum.font_files, vec!["fonts/CustomSansBold.ttf".to_string()]);

    let unpacked = unpack_chipz_bytes(&bundle_bytes, &tmp_dst).unwrap();
    assert!(tmp_dst.join("fonts/CustomSansBold.ttf").is_file());
    assert!(!unpacked.project.sketches[0].regions.is_empty());

    let _ = std::fs::remove_dir_all(&tmp_src);
    let _ = std::fs::remove_dir_all(&tmp_dst);
}

#[test]
fn vcarve_sign_and_inlay_demo_passes_sim_and_posts_atc_and_grbl_split_files() {
    use chip_cad::CadDocument;
    use chip_post::resolve_post_profile;
    use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};

    let starter = default_starter_tool_library();
    let mut proj = build_vcarve_sign_and_inlay_demo_project(&starter.tools);
    assert_eq!(proj.setups.len(), 2);

    let empty_cad = CadDocument::empty();
    let val = validate_project(&proj, None, Some(&empty_cad));
    assert!(
        val.is_valid(),
        "expected valid vcarve demo project, got: {:?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = common::run_generate_blocking(&mut proj, &empty_cad, &mut cache, 1);
    assert!(batch.is_ok(), "vcarve batch errors: {:?}", batch.errors);
    assert_eq!(batch.generated.len(), 4);

    // Setup 1 (`Op 1` 2-stage + `Op 2` medial + `Op 3` contour = 4 ReadySetupOperation items!)
    let ready_s0 = collect_ready_setup_operations(&proj, 0, &cache, 1);
    assert_eq!(ready_s0.len(), 4);
    assert_eq!(ready_s0[0].tool.tool_number, 1); // Stage 1 Ø6mm Flat Endmill
    assert_eq!(ready_s0[1].tool.tool_number, 8); // Stage 2 60° V-Bit

    // Both Setup 1 (Female Sign Plaque) and Setup 2 (Male V-Inlay Plug) must pass Heightmap and
    // Tri-Dexel (CPU + GPU/Auto) sims cleanly — including Setup 1's Z = -6.0 mm coplanar retract!
    for setup_idx in [0, 1] {
        for (engine, backend_choice) in [
            (SimEngineKind::Heightmap, SimComputeBackendChoice::Cpu),
            (SimEngineKind::TriDexel, SimComputeBackendChoice::Cpu),
            (SimEngineKind::TriDexel, SimComputeBackendChoice::Auto),
        ] {
            let sim = simulate_project_setup(&SetupSimRequest {
                project: &proj,
                setup_idx,
                cad_doc: &empty_cad,
                cad_revision: 1,
                cache: &cache,
                kinematics: resolve_kinematics_for_key("linuxcnc", None),
                resolution: SimResolution::Standard,
                engine,
                backend_choice,
                cancel: None,
                ..SetupSimRequest::new(&proj, setup_idx, &empty_cad, 1, &cache)
            })
            .unwrap();
            assert!(
                !sim.has_critical_errors(),
                "V-Carve demo setup {setup_idx} must pass {engine:?} ({backend_choice:?}) sim with 0 crashes/gouges, got: {:?}",
                sim.diagnostics
            );
        }
    }

    // Verify ATC (`linuxcnc`) emits 1 unified program with `T1 M6` + `T8 M6`!
    let linuxcnc = resolve_post_profile("linuxcnc", None).unwrap();
    let atc_files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 1,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &cache,
        post_profile: &linuxcnc,
        project_label: &proj.project_name,
        program_stem: "inlay_plug",
    })
    .unwrap();
    assert_eq!(atc_files.len(), 1);
    assert!(atc_files[0].content.contains("T1 M6"));
    assert!(atc_files[0].content.contains("T8 M6"));

    // Verify GRBL (`split_files_by_tool = true`) splits the single Two-Tool V-Carve op into 2 files!
    let grbl = resolve_post_profile("grbl", None).unwrap();
    let grbl_files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 1,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &cache,
        post_profile: &grbl,
        project_label: &proj.project_name,
        program_stem: "inlay_plug",
    })
    .unwrap();
    assert_eq!(
        grbl_files.len(),
        2,
        "GRBL must split Two-Tool V-Carve into Stage 1 (T1) and Stage 2 (T8) files!"
    );
    assert!(grbl_files[0].filename.contains("T1"));
    assert!(grbl_files[1].filename.contains("T8"));
}

#[test]
fn schema_v3_migrates_v1_v2_and_omits_default_unit_override_in_toml() {
    use chip_cad::MeshUnitKind;

    // 1. Lossless v1 -> v3 and v2 -> v3 migration with `unit_override` omitted when None
    for ver in [1u32, 2u32] {
        let legacy_toml = format!(
            r#"
schema_version = {ver}
project_name = "Legacy v{ver}"
display_units = "mm"
tools = []
setups = []

[[models]]
id = "model_1"
path = "part.step"
sha256 = "abc"
"#
        );
        let parsed = ProjectDocument::from_toml_str(&legacy_toml).unwrap();
        assert_eq!(
            parsed.schema_version,
            ProjectDocument::CURRENT_SCHEMA_VERSION
        );
        assert_eq!(parsed.models[0].unit_override, None);
        assert!(!parsed.to_toml_string().unwrap().contains("unit_override"));
    }

    // 2. Explicit `unit_override` serializes and roundtrips cleanly
    let mut proj = ProjectDocument::new("Unit Override Roundtrip");
    proj.models = vec![
        ModelEntry {
            id: "dome_stl".to_string(),
            path: "sculpted_dome.stl".to_string(),
            sha256: "deadbeef".to_string(),
            role: Default::default(),
            unit_override: Some(MeshUnitKind::Millimeter),
            transform: chip_cad::ModelTransform::IDENTITY,
        },
        ModelEntry {
            id: "wave_obj".to_string(),
            path: "relief_wave.obj".to_string(),
            sha256: "cafebabe".to_string(),
            role: Default::default(),
            unit_override: None,
            transform: chip_cad::ModelTransform::IDENTITY,
        },
    ];
    let toml_out = proj.to_toml_string().unwrap();
    assert!(toml_out.contains("unit_override = \"millimeter\""));
    let reparsed = ProjectDocument::from_toml_str(&toml_out).unwrap();
    assert_eq!(
        reparsed.models[0].unit_override,
        Some(MeshUnitKind::Millimeter)
    );
    assert_eq!(reparsed.models[1].unit_override, None);
}

#[test]
fn milestone_33_private_temp_dir_and_external_asset_detection_and_entry_cap() {
    use std::io::Write as _;

    // 1. Private exclusive temp dir creation (`0o700` on Unix)
    let priv_dir = create_private_temp_extract_dir("chipcutter_m33_test").unwrap();
    assert!(priv_dir.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&priv_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "temp extract dir must be owner-only 0700");
    }

    // 2. Archive with > MAX_CHIPZ_ENTRIES is rejected cleanly
    let mut many_zip = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut many_zip);
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..=MAX_CHIPZ_ENTRIES {
            zw.start_file(format!("f_{i}.txt"), opts).unwrap();
            zw.write_all(b"x").unwrap();
        }
        zw.finish().unwrap();
    }
    let err = unpack_chipz_bytes(&many_zip.into_inner(), &priv_dir).unwrap_err();
    assert!(matches!(err, BundleError::ArchiveTooLarge));

    // 3. External / non-standard assets are flagged before packing
    let mut proj = ProjectDocument::new("Untrusted Project");
    proj.models.push(ModelEntry {
        id: "m_ext".to_string(),
        path: "/etc/passwd".to_string(),
        sha256: String::new(),
        role: Default::default(),
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    let flagged = external_or_suspicious_assets_referenced(&proj, Some(&priv_dir));
    assert_eq!(flagged.len(), 1);

    let _ = std::fs::remove_dir_all(&priv_dir);
}

#[test]
fn milestone_35_model_transform_toml_omission_chipz_roundtrip_and_reload_preservation() {
    // 1. Identity transform is omitted from `.chip.toml` for 100% backward compatibility
    let mut proj = ProjectDocument::new("Transform Test");
    proj.models.push(ModelEntry::new("m1", "part.step", "abc"));
    let toml_id = proj.to_toml_string().unwrap();
    assert!(
        !toml_id.contains("transform"),
        "identity transform must be omitted from TOML:\n{toml_id}"
    );

    // 2. Non-identity transform (scale + rotate + translate) roundtrips cleanly through TOML & `.chipz`
    let xf = chip_cad::ModelTransform {
        translate_mm: [12.5, -4.0, 2.0],
        rotate_deg: [90.0, 0.0, 45.0],
        scale: [1.5, 1.5, 1.5],
        mirror_x: false,
    };
    proj.models[0].transform = xf;
    let toml_xf = proj.to_toml_string().unwrap();
    let parsed = ProjectDocument::from_toml_str(&toml_xf).unwrap();
    assert_eq!(parsed.models[0].transform, xf);

    let step_text = sample_multi_feature_bracket_step(false).unwrap();
    let step_bytes = step_text.as_bytes();
    let (chipz_bytes, _sum) =
        pack_chipz_bundle_bytes(&proj, None, &[("m1", step_bytes)], &[]).unwrap();
    let tmp = create_private_temp_extract_dir("chipcutter_m35_chipz").unwrap();
    let unpacked = unpack_chipz_bytes(&chipz_bytes, &tmp).unwrap();
    assert_eq!(unpacked.project.models[0].transform, xf);

    // 3. Associative reload preserves `ModelEntry.transform`
    let raw_doc = MonstertruckKernel
        .load_step_bytes("part.step", step_bytes, 0.05)
        .unwrap();
    let t_doc = raw_doc.transformed(&xf);
    let topo = chip_cad::TopologyGraph::build(&t_doc);
    let mut reloaded_proj = unpacked.project.clone();
    let _rep = common::run_reload_cad(
        &mut reloaded_proj,
        0,
        &t_doc,
        &topo,
        &compute_sha256_hex(step_bytes),
        None,
    );
    assert_eq!(reloaded_proj.models[0].transform, xf);
    let _ = std::fs::remove_dir_all(&tmp);
}
