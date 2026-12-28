//! Deterministic negative-assertion unit tests for every CAD Model Management, Associative
//! Reload, Persistence (`D8`), and Read-Only Filtered Generation (`D9`) `Then` verifier.
//!
//! Proves every verifier fails deterministically on duplicate IDs, leaked placements/fixtures/
//! patterns, drifted transforms, missed dirtying, mutated state after rejected reload,
//! un-normalized Save As paths (including custom fonts), unsorted tools, leaked `.suppressed`
//! flags after filtered generation, or broken Undo restoration.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::{BodyId, EntitySignatureKind, GeometricSignature, MeshUnitKind, SelectionBinding};
use chip_cam::{
    FixedBoxZAlign, FixtureBody, GeometrySelectionItem, Operation, OperationKind, OperationStatus,
    PartPatternSpec, PartSelector, SetupModelTransform, SetupPartPlacement, StockAxis, StockConfig,
};
use chip_machines::builtin_carvera_machine;
use chip_math::{Aabb3, DVec3, ParamLength};
use chip_project::{
    ModelEntry, ModelRole, ProjectDocument, compute_sha256_hex, create_private_temp_extract_dir,
};
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer,
    SketchTextSpec, SvgImportOptions, TextHAlign, TextVAlign, import_svg_bytes,
};
use chip_tools::{ToolId, default_starter_tool_library};

use crate::{
    driver::p58_types::{
        P58FilteredGenObs, P58ModelReloadFaultObs, P58ModelsSnapshot, P58PersistenceGenFaultObs,
        P58SaveAsObs,
    },
    steps::{
        p58_command_parity::{
            models_and_reload::{
                verify_first_setup_facing_dirty, verify_model_absent, verify_model_present,
                verify_model_reload_fault_rejected, verify_models_snapshot_unchanged,
                verify_no_imported_fixtures_referencing, verify_no_part_patterns_referencing,
                verify_no_part_placements_referencing, verify_pocket_op_clean,
                verify_pocket_op_valid_face_bindings, verify_primary_model_checksum,
                verify_primary_model_role, verify_primary_model_translation_xy,
                verify_primary_model_unit_override, verify_restored_imported_fixture,
                verify_restored_placement_and_pattern, verify_two_part_models_distinct_ids,
            },
            persistence_and_generation::{
                verify_cylinder_stock_default_origin, verify_fixed_box_stock_dims,
                verify_fixed_box_top_aligned_z, verify_op_generated,
                verify_persistence_gen_fault_rejected, verify_rotary_chuck_dims_match_machine,
                verify_saved_custom_font_resolves, verify_saved_model_path_resolves,
                verify_saved_sketch_asset_resolves, verify_setup_name_equals,
                verify_tools_ordered_deterministically, verify_unrelated_op_dirty_without_toolpath,
                verify_unrelated_op_unsuppressed, verify_uses_3axis_machine,
                verify_uses_4axis_post_profile, verify_uses_rotary_machine,
            },
        },
        params::{P58ModelReloadFault, P58ModelRole, P58PersistenceGenFault},
    },
};

fn base_p58_project() -> ProjectDocument {
    let mut proj = ProjectDocument::new("P58 Negative Fixture");
    proj.models
        .push(ModelEntry::new("model_1", "part.step", "sha_primary"));
    let mut face = Operation::new("op_face", "Face", OperationKind::Facing);
    face.runtime_status = OperationStatus::Dirty;
    let mut pocket = Operation::new("op_pocket", "Pocket", OperationKind::Pocket2D);
    pocket.runtime_status = OperationStatus::Clean;
    pocket.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: SelectionBinding {
            model_id: Some("model_1".to_string()),
            body_id: BodyId(0),
            last_index: 0,
            signature: GeometricSignature {
                kind: EntitySignatureKind::PlanarFace,
                centroid_mm: DVec3::new(0.0, 0.0, 10.0),
                normal_or_axis: DVec3::Z,
                characteristic_measure: 100.0,
                aabb_mm: Aabb3::from_points([
                    DVec3::new(-5.0, -5.0, 10.0),
                    DVec3::new(5.0, 5.0, 10.0),
                ]),
            },
        },
    }];
    proj.setups[0].operations.push(face);
    proj.setups[0].operations.push(pocket);
    proj
}

#[test]
fn p58_models_and_reload_verifiers_fail_deterministically_on_defects() {
    let mut proj = base_p58_project();

    // 1. Two part models with distinct IDs
    assert!(verify_two_part_models_distinct_ids(&proj).is_err());
    proj.models
        .push(ModelEntry::new("model_1", "dup.step", "sha_dup"));
    assert!(verify_two_part_models_distinct_ids(&proj).is_err());
    proj.models[1].id = "model_2".to_string();
    assert!(verify_two_part_models_distinct_ids(&proj).is_ok());

    // 2. First setup facing dirty
    assert!(verify_first_setup_facing_dirty(&proj).is_ok());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Clean;
    assert!(verify_first_setup_facing_dirty(&proj).is_err());

    // 3. Absent / present model & pruned placements, fixtures, patterns
    assert!(verify_model_present(&proj, "model_2").is_ok());
    assert!(verify_model_absent(&proj, "model_2").is_err());
    assert!(verify_model_absent(&proj, "removed_id").is_ok());
    assert!(verify_model_present(&proj, "removed_id").is_err());

    assert!(verify_no_part_placements_referencing(&proj, "aux").is_ok());
    proj.setups[0].part_placements.push(SetupPartPlacement {
        model_id: "aux".to_string(),
        body_index: Some(0),
        body_name_hint: None,
        instance_id: None,
        pattern_id: None,
        included: true,
        transform: SetupModelTransform::default(),
        mirror_x: false,
        mirror_y: false,
    });
    assert!(verify_no_part_placements_referencing(&proj, "aux").is_err());

    assert!(verify_no_imported_fixtures_referencing(&proj, "aux").is_ok());
    proj.setups[0]
        .fixtures
        .push(FixtureBody::default_imported_model(
            "f_aux",
            "Aux Fixture",
            "aux",
        ));
    assert!(verify_no_imported_fixtures_referencing(&proj, "aux").is_err());

    assert!(verify_no_part_patterns_referencing(&proj, "aux").is_ok());
    proj.setups[0]
        .part_patterns
        .push(PartPatternSpec::Rectangular2D {
            pattern_id: "pat_aux".to_string(),
            source: PartSelector::whole_model("aux"),
            count_x: 2,
            count_y: 1,
            spacing_x_mm: 30.0,
            spacing_y_mm: 0.0,
            alternating_mirror_x: false,
        });
    assert!(verify_no_part_patterns_referencing(&proj, "aux").is_err());

    // Restored fixture + placement + pattern verifiers
    assert!(verify_restored_imported_fixture(&proj, "aux").is_ok());
    assert!(verify_restored_imported_fixture(&proj, "other").is_err());
    assert!(verify_restored_placement_and_pattern(&proj, "aux").is_ok());
    proj.setups[0].part_patterns.clear();
    assert!(verify_restored_placement_and_pattern(&proj, "aux").is_err());

    // 4. Model translation, role, unit override, checksum
    proj.models[0].transform.translate_mm = [12.5, 19.0, 0.0];
    assert!(verify_primary_model_translation_xy(&proj, 12.5, 19.0).is_ok());
    assert!(verify_primary_model_translation_xy(&proj, 12.5, 20.0).is_err());

    assert!(verify_primary_model_role(&proj, P58ModelRole::Part).is_ok());
    assert!(verify_primary_model_role(&proj, P58ModelRole::Fixture).is_err());
    proj.models[0].role = ModelRole::Fixture;
    assert!(verify_primary_model_role(&proj, P58ModelRole::Fixture).is_ok());

    assert!(verify_primary_model_unit_override(&proj, Some(MeshUnitKind::Inch)).is_err());
    proj.models[0].unit_override = Some(MeshUnitKind::Inch);
    assert!(verify_primary_model_unit_override(&proj, Some(MeshUnitKind::Inch)).is_ok());

    assert!(verify_primary_model_checksum(&proj, "sha_primary").is_ok());
    assert!(verify_primary_model_checksum(&proj, "sha_other").is_err());

    // 5. Pocket face bindings & clean status
    assert!(verify_pocket_op_valid_face_bindings(&proj, 0).is_ok());
    assert!(verify_pocket_op_valid_face_bindings(&proj, 1).is_err());
    assert!(verify_pocket_op_clean(&proj).is_ok());
    proj.setups[0].operations[1].runtime_status = OperationStatus::NeedsRepick {
        message: "broken".to_string(),
    };
    assert!(verify_pocket_op_valid_face_bindings(&proj, 0).is_err());
    assert!(verify_pocket_op_clean(&proj).is_err());

    // 6. Fault rejection & unchanged models snapshot
    let before = P58ModelsSnapshot::from_project(&proj);
    let mut mutated = proj.clone();
    mutated.models[0].transform.translate_mm = [99.0, 0.0, 0.0];
    let after_mutated = P58ModelsSnapshot::from_project(&mutated);

    let ok_obs = P58ModelReloadFaultObs {
        fault: P58ModelReloadFault::DuplicateModelId,
        rejected: true,
        error_message: "duplicate model id".to_string(),
        before: before.clone(),
        after: before.clone(),
    };
    assert!(
        verify_model_reload_fault_rejected(&ok_obs, P58ModelReloadFault::DuplicateModelId).is_ok()
    );
    assert!(
        verify_model_reload_fault_rejected(&ok_obs, P58ModelReloadFault::UnknownModelId).is_err()
    );
    assert!(verify_models_snapshot_unchanged(&ok_obs).is_ok());

    let mut bad_obs = ok_obs.clone();
    bad_obs.rejected = false;
    assert!(
        verify_model_reload_fault_rejected(&bad_obs, P58ModelReloadFault::DuplicateModelId)
            .is_err()
    );

    let mut mutated_obs = ok_obs;
    mutated_obs.after = after_mutated;
    assert!(verify_models_snapshot_unchanged(&mutated_obs).is_err());
}

#[test]
fn p58_persistence_and_filtered_generation_verifiers_fail_deterministically_on_defects() {
    // 1. Rotary & 3-axis project creation verifiers
    let carvera = builtin_carvera_machine();
    let rot_def = carvera.rotary.as_ref().expect("carvera rotary");
    let mut rot_proj = ProjectDocument::new("Rotary");
    rot_proj.machine_id = Some(carvera.id.clone());
    rot_proj.setups[0].post_profile = rot_def
        .default_post_profile_4axis
        .clone()
        .unwrap_or_else(|| "carvera_4axis".to_string());
    rot_proj.setups[0].rotary.chuck_diameter = ParamLength::from_mm(rot_def.chuck_diameter_mm);
    rot_proj.setups[0].rotary.chuck_length = ParamLength::from_mm(rot_def.chuck_length_mm);
    rot_proj.setups[0].stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(30.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    assert!(verify_uses_rotary_machine(&rot_proj).is_ok());
    assert!(verify_uses_4axis_post_profile(&rot_proj).is_ok());
    assert!(verify_rotary_chuck_dims_match_machine(&rot_proj).is_ok());
    assert!(verify_cylinder_stock_default_origin(&rot_proj).is_ok());

    rot_proj.setups[0].post_profile = "grbl".to_string();
    assert!(verify_uses_4axis_post_profile(&rot_proj).is_err());
    rot_proj.setups[0].rotary.chuck_diameter = ParamLength::from_mm(999.0);
    assert!(verify_rotary_chuck_dims_match_machine(&rot_proj).is_err());
    rot_proj.machine_id = Some("milo-1.5".to_string());
    assert!(verify_uses_rotary_machine(&rot_proj).is_err());
    assert!(verify_uses_3axis_machine(&rot_proj).is_ok());

    // 2. Fixed-box stock dimensions & top-aligned Z policy
    let mut box_proj = ProjectDocument::new("Box");
    box_proj.machine_id = Some("milo-1.5".to_string());
    box_proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(90.0),
        depth_y: ParamLength::from_mm(70.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    assert!(verify_fixed_box_stock_dims(&box_proj, 90.0, 70.0, 20.0).is_ok());
    assert!(verify_fixed_box_stock_dims(&box_proj, 95.0, 70.0, 20.0).is_err());
    assert!(verify_fixed_box_top_aligned_z(&box_proj).is_ok());
    box_proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(90.0),
        depth_y: ParamLength::from_mm(70.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    assert!(verify_fixed_box_top_aligned_z(&box_proj).is_err());
    assert!(verify_cylinder_stock_default_origin(&box_proj).is_err());

    // 3. Save As path normalization & deterministic tool sorting
    let root = create_private_temp_extract_dir("p58_neg_save").unwrap();
    let src_dir = root.join("src");
    let out_dir = root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(src_dir.join("part.step"), b"STEP").unwrap();
    std::fs::write(src_dir.join("logo.svg"), b"<svg/>").unwrap();
    std::fs::write(src_dir.join("font.ttf"), BUILTIN_DEJAVU_SANS_BOLD_TTF).unwrap();

    let mut saved_doc = ProjectDocument::new("Saved");
    saved_doc
        .models
        .push(ModelEntry::new("m1", "../src/part.step", "sha"));
    let svg_bytes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><rect x="1" y="1" width="18" height="18"/></svg>"#;
    let sk_vec = import_svg_bytes(
        svg_bytes,
        &SvgImportOptions {
            sketch_id: "sk1".to_string(),
            setup_id: saved_doc.setups[0].id.clone(),
            source_path: Some("../src/logo.svg".to_string()),
            ..SvgImportOptions::default()
        },
    )
    .unwrap()
    .sketch;
    saved_doc.sketches.push(sk_vec);
    let mut sk_font = SketchLayer::new("sk2", "Font", saved_doc.setups[0].id.clone());
    sk_font.entities.push(SketchEntityEntry {
        id: "t1".to_string(),
        name: "T".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "A".to_string(),
            font: SketchFontSource::CustomFile {
                path: "../src/font.ttf".to_string(),
                sha256: compute_sha256_hex(BUILTIN_DEJAVU_SANS_BOLD_TTF),
                face_index: 0,
            },
            cap_height: ParamLength::from_mm(6.0),
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            h_align: TextHAlign::Center,
            v_align: TextVAlign::Baseline,
            letter_spacing: ParamLength::from_mm(0.0),
            line_spacing_factor: 1.2,
            rotation_deg: 0.0,
            mirror_x: false,
            arc_fit_tolerance_mm: 0.05,
        }),
    });
    saved_doc.sketches.push(sk_font);

    let mut tools = default_starter_tool_library().tools;
    tools.truncate(2);
    tools[0].id = ToolId("a".to_string());
    tools[0].tool_number = 1;
    tools[1].id = ToolId("b".to_string());
    tools[1].tool_number = 2;
    saved_doc.tools = tools;

    let mut obs = P58SaveAsObs {
        source_dir: src_dir.clone(),
        output_dir: out_dir.clone(),
        saved_project_path: out_dir.join("out.chip.toml"),
        reloaded_project: saved_doc.clone(),
    };
    assert!(verify_saved_model_path_resolves(&obs).is_ok());
    assert!(verify_saved_sketch_asset_resolves(&obs).is_ok());
    assert!(verify_saved_custom_font_resolves(&obs).is_ok());
    assert!(verify_tools_ordered_deterministically(&obs.reloaded_project).is_ok());

    // Corrupt paths & tool sort order -> every verifier must fail
    obs.reloaded_project.models[0].path = "missing_part.step".to_string();
    assert!(verify_saved_model_path_resolves(&obs).is_err());
    if let Some(asset) = obs.reloaded_project.sketches[0].source_asset.as_mut() {
        asset.path = "/abs/logo.svg".to_string();
    }
    assert!(verify_saved_sketch_asset_resolves(&obs).is_err());
    if let SketchEntity::Text(ref mut txt) = obs.reloaded_project.sketches[1].entities[0].entity {
        txt.font = SketchFontSource::CustomFile {
            path: "missing_font.ttf".to_string(),
            sha256: String::new(),
            face_index: 0,
        };
    }
    assert!(verify_saved_custom_font_resolves(&obs).is_err());
    obs.reloaded_project.tools.reverse();
    assert!(verify_tools_ordered_deterministically(&obs.reloaded_project).is_err());

    // 4. Filtered generation & unrelated op protection verifiers
    let mut fproj = base_p58_project();
    let fobs = P58FilteredGenObs {
        target_op_id: "op_rest".to_string(),
        upstream_op_id: "op_rough".to_string(),
        unrelated_op_id: "op_face".to_string(),
        generated_op_ids: vec!["op_rough".to_string(), "op_rest".to_string()],
    };
    assert!(verify_op_generated(&fobs, "op_rest").is_ok());
    assert!(verify_op_generated(&fobs, "op_rough").is_ok());
    assert!(verify_op_generated(&fobs, "op_face").is_err());
    assert!(verify_unrelated_op_unsuppressed(&fproj, "op_face").is_ok());
    assert!(verify_unrelated_op_dirty_without_toolpath(&fproj, &fobs, "op_face").is_ok());

    fproj.setups[0].operations[0].suppressed = true;
    assert!(verify_unrelated_op_unsuppressed(&fproj, "op_face").is_err());
    fproj.setups[0].operations[0].runtime_status = OperationStatus::Clean;
    assert!(verify_unrelated_op_dirty_without_toolpath(&fproj, &fobs, "op_face").is_err());

    // 5. Persistence/gen fault & setup rename revert verifiers
    let pf_obs = P58PersistenceGenFaultObs {
        fault: P58PersistenceGenFault::BlankNewProjectName,
        rejected: true,
        error_message: "blank project name".to_string(),
    };
    assert!(
        verify_persistence_gen_fault_rejected(&pf_obs, P58PersistenceGenFault::BlankNewProjectName)
            .is_ok()
    );
    assert!(
        verify_persistence_gen_fault_rejected(&pf_obs, P58PersistenceGenFault::UnknownFilteredOpId)
            .is_err()
    );
    let mut bad_pf = pf_obs;
    bad_pf.rejected = false;
    assert!(
        verify_persistence_gen_fault_rejected(&bad_pf, P58PersistenceGenFault::BlankNewProjectName)
            .is_err()
    );

    let orig_name = fproj.setups[0].name.clone();
    assert!(verify_setup_name_equals(&fproj, &orig_name).is_ok());
    assert!(verify_setup_name_equals(&fproj, "Wrong Title").is_err());
}
