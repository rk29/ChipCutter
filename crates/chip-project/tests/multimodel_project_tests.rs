#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind, TopologyGraph};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, Setup, SetupModelTransform,
    SetupPartPlacement, WorkOffsetSlot,
};
use chip_fixtures::{sample_multi_feature_bracket_step, sample_revised_part_pair_step};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, approx_eq};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectCommand, ProjectDocument, ProjectSession, ToolpathCache,
    compose_setup_cad_document, compute_operation_input_hash, compute_sha256_hex,
    create_private_temp_extract_dir, load_project_part_cads, pack_chipz_bundle_bytes,
    rebind_project_to_reloaded_cad, unpack_chipz_bytes, validate_project,
};
use chip_tools::default_starter_tool_library;

#[test]
fn chipz_multi_model_roundtrip_and_compose_setup_cad_document() {
    let step_a = sample_multi_feature_bracket_step(false).unwrap();
    let (step_b, _) = sample_revised_part_pair_step().unwrap();

    let mut proj = ProjectDocument::new("Multi-Model Plate");
    proj.models = vec![
        ModelEntry::new(
            "model_a",
            "part.step",
            compute_sha256_hex(step_a.as_bytes()),
        ),
        // Intentionally colliding basename `part.step` to test zero-collision `.chipz` bundling!
        ModelEntry::new(
            "model_b",
            "sub/part.step",
            compute_sha256_hex(step_b.as_bytes()),
        ),
    ];
    let mut pb = SetupPartPlacement::new("model_b");
    pb.transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [120.0, 0.0, 0.0]);
    proj.setups[0].part_placements = vec![SetupPartPlacement::new("model_a"), pb];

    let (chipz_bytes, summary) = pack_chipz_bundle_bytes(
        &proj,
        None,
        &[
            ("model_a", step_a.as_bytes()),
            ("model_b", step_b.as_bytes()),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(summary.model_files.len(), 2);
    assert_ne!(
        summary.model_files[0], summary.model_files[1],
        "colliding basenames must pack to distinct archive paths"
    );

    let tmp = create_private_temp_extract_dir("chipcutter_p42_m2_rt").unwrap();
    let unpacked = unpack_chipz_bytes(&chipz_bytes, &tmp).unwrap();
    assert_eq!(unpacked.project.models.len(), 2);
    assert_eq!(unpacked.project.setups[0].part_placements.len(), 2);
    assert!(approx_eq(
        unpacked.project.setups[0].part_placements[1]
            .transform
            .translate_mm[0],
        120.0,
        1e-9
    ));

    let part_cads = load_project_part_cads(&unpacked.project, Some(&tmp)).unwrap();
    assert_eq!(part_cads.len(), 2);
    let composed = compose_setup_cad_document(&unpacked.project, 0, &part_cads).unwrap();
    assert_eq!(composed.doc.bodies.len(), 2);
    assert!(composed.doc.aabb_mm.max.x > 200.0);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn scoped_reload_rebinds_only_target_model_leaving_sibling_model_clean() {
    let step_a = sample_multi_feature_bracket_step(false).unwrap();
    let (v1_b, v2_b) = sample_revised_part_pair_step().unwrap();

    let doc_a = MonstertruckKernel
        .load_step_bytes("a.step", step_a.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let doc_b_v1 = MonstertruckKernel
        .load_step_bytes("b_v1.step", v1_b.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let doc_b_v2 = MonstertruckKernel
        .load_step_bytes("b_v2.step", v2_b.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let topo_b_v2 = TopologyGraph::build(&doc_b_v2);

    let floor_a = doc_a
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
    let floor_b_v1 = doc_b_v1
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

    let mut proj = ProjectDocument::new("Scoped Reload Test");
    proj.models = vec![
        ModelEntry::new("model_a", "a.step", compute_sha256_hex(step_a.as_bytes())),
        ModelEntry::new("model_b", "b.step", compute_sha256_hex(v1_b.as_bytes())),
    ];
    let mut op_a = Operation::new("op_a", "Pocket A", OperationKind::Pocket2D);
    op_a.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc_a.bind_face_for_model(Some("model_a"), floor_a).unwrap(),
    }];
    op_a.runtime_status = OperationStatus::Clean;

    let mut op_b = Operation::new("op_b", "Pocket B", OperationKind::Pocket2D);
    op_b.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc_b_v1
            .bind_face_for_model(Some("model_b"), floor_b_v1)
            .unwrap(),
    }];
    op_b.runtime_status = OperationStatus::Clean;

    proj.setups[0].operations = vec![op_a, op_b];

    let new_sha = compute_sha256_hex(v2_b.as_bytes());
    let report =
        rebind_project_to_reloaded_cad(&mut proj, 1, &doc_b_v2, &topo_b_v2, &new_sha, None);

    assert_eq!(report.model_id, "model_b");
    assert_eq!(report.rebound_dirty_count, 1);
    assert_eq!(report.needs_repick_count, 0);

    // Model A operation stayed Clean and untouched!
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    // Model B operation rebound to v2 and marked Dirty while preserving model_id!
    assert_eq!(
        proj.setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    if let GeometrySelectionItem::PlanarFace { binding } =
        &proj.setups[0].operations[1].selections[0]
    {
        assert_eq!(binding.model_id.as_deref(), Some("model_b"));
        assert_ne!(
            binding.last_index, floor_b_v1.0,
            "v2 permuted shell must update Model B face index"
        );
    } else {
        panic!("expected PlanarFace binding");
    }
}

#[test]
fn placement_mutation_dirties_only_target_and_carryover_setups_and_cache_preserves_independent_setup()
 {
    let lib = default_starter_tool_library();
    let tool = &lib.tools[0];

    let mut proj = ProjectDocument::new("Cache Scope Test");
    proj.models = vec![
        ModelEntry::new("model_a", "a.step", "sha_a"),
        ModelEntry::new("model_b", "b.step", "sha_b"),
    ];
    proj.ensure_tool_embedded(tool);

    let mut s1 = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    let mut op1 = Operation::new("op_1", "Op 1", OperationKind::Facing);
    op1.tool_id = Some(tool.id.clone());
    op1.runtime_status = OperationStatus::Clean;
    s1.operations.push(op1);
    s1.part_placements = vec![
        SetupPartPlacement::new("model_a"),
        SetupPartPlacement::new("model_b"),
    ];

    let mut s2 = Setup::new("setup_2", "Setup 2 (Carryover)", WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op2 = Operation::new("op_2", "Op 2", OperationKind::Facing);
    op2.tool_id = Some(tool.id.clone());
    op2.runtime_status = OperationStatus::Clean;
    s2.operations.push(op2);

    let mut s3 = Setup::new("setup_3", "Setup 3 (Independent)", WorkOffsetSlot::G56);
    let mut op3 = Operation::new("op_3", "Op 3", OperationKind::Facing);
    op3.tool_id = Some(tool.id.clone());
    op3.runtime_status = OperationStatus::Clean;
    s3.operations.push(op3);

    proj.setups = vec![s1, s2, s3];

    let h1_before = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();
    let h2_before = compute_operation_input_hash(&proj, 1, 0, 1).unwrap();
    let h3_before = compute_operation_input_hash(&proj, 2, 0, 1).unwrap();

    // Move Part B in Setup 1 by +30 mm in X
    let mut session = ProjectSession::new(proj);
    session
        .execute(ProjectCommand::SetSetupPartPlacement {
            setup_idx: 0,
            model_id: "model_b".to_string(),
            body_index: None,
            instance_id: None,
            transform: Some(SetupModelTransform::with_euler_deg(
                [0.0, 0.0, 0.0],
                [30.0, 0.0, 0.0],
            )),
            patch: None,
            mirror_x: None,
            mirror_y: None,
            included: None,
            z_ground: None,
            undo_label: None,
        })
        .unwrap();
    let proj = session.into_document();

    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        proj.setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        proj.setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    let h1_after = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();
    let h2_after = compute_operation_input_hash(&proj, 1, 0, 1).unwrap();
    let h3_after = compute_operation_input_hash(&proj, 2, 0, 1).unwrap();

    assert_ne!(h1_before, h1_after, "Setup 1 hash must invalidate");
    assert_ne!(
        h2_before, h2_after,
        "carryover-dependent Setup 2 hash must invalidate"
    );
    assert_eq!(
        h3_before, h3_after,
        "independent Setup 3 hash must stay cached!"
    );

    let cache = ToolpathCache::new(32);
    let _ = cache.get_for_operation(&proj, 2, 0, 1);
}

#[test]
fn carryover_validation_warns_on_relative_inter_part_shift_and_is_silent_on_rigid_group_move() {
    let mut proj = ProjectDocument::new("Carryover Alignment");
    proj.models = vec![
        ModelEntry::new("model_a", "a.step", "sha_a"),
        ModelEntry::new("model_b", "b.step", "sha_b"),
    ];

    let mut s1 = Setup::new("setup_1", "Top Side", WorkOffsetSlot::G54);
    let mut s1_b = SetupPartPlacement::new("model_b");
    s1_b.transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
    s1.part_placements = vec![SetupPartPlacement::new("model_a"), s1_b];

    // Case 1: Both parts flipped 180 deg around X AND shifted +20 mm together rigidly!
    let mut s2_rigid = Setup::new("setup_2", "Flip Rigid", WorkOffsetSlot::G55);
    s2_rigid.carryover_from_setup_id = Some("setup_1".to_string());
    let mut s2_a_rigid = SetupPartPlacement::new("model_a");
    s2_a_rigid.transform = SetupModelTransform::with_euler_deg([180.0, 0.0, 0.0], [20.0, 5.0, 0.0]);
    let mut s2_b_rigid = SetupPartPlacement::new("model_b");
    // Under Rx(180) + [20, 5, 0], local origin of B (at +100 X) maps to (120, 5, 0) with Rx(180)!
    s2_b_rigid.transform =
        SetupModelTransform::with_euler_deg([180.0, 0.0, 0.0], [120.0, 5.0, 0.0]);
    s2_rigid.part_placements = vec![s2_a_rigid, s2_b_rigid];

    proj.setups = vec![s1.clone(), s2_rigid];
    let rep_rigid = validate_project(&proj, None, None);
    assert!(
        !rep_rigid.diagnostics.iter().any(|d| d
            .message
            .contains("moved independently relative to one another")),
        "rigid group move must emit zero carryover divergence warning: {:?}",
        rep_rigid.diagnostics
    );

    // Case 2: Part B shifted independently by +15 mm relative to Part A!
    let mut s2_div = Setup::new("setup_2", "Rearranged", WorkOffsetSlot::G55);
    s2_div.carryover_from_setup_id = Some("setup_1".to_string());
    let mut s2_b_div = SetupPartPlacement::new("model_b");
    s2_b_div.transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [115.0, 0.0, 0.0]);
    s2_div.part_placements = vec![SetupPartPlacement::new("model_a"), s2_b_div];

    proj.setups = vec![s1, s2_div];
    let rep_div = validate_project(&proj, None, None);
    let warn = rep_div.diagnostics.iter().find(|d| {
        d.severity == DiagnosticSeverity::Warning
            && d.message
                .contains("moved independently relative to one another")
    });
    assert!(
        warn.is_some(),
        "independent inter-part shift must emit non-blocking carryover warning: {:?}",
        rep_div.diagnostics
    );

    // Keep unused import check clean
    let _empty: BTreeMap<String, chip_cad::CadDocument> = BTreeMap::new();
}

#[test]
fn legacy_v1_v2_v3_toml_omits_empty_part_placements_and_model_id_and_loads_losslessly() {
    let proj = ProjectDocument::new("Legacy Compat");
    let toml_text = proj.to_toml_string().unwrap();
    assert!(
        !toml_text.contains("part_placements"),
        "empty part_placements must be omitted from .chip.toml"
    );
    assert!(
        !toml_text.contains("model_id"),
        "SelectionBinding with model_id=None must omit model_id"
    );

    // Load v1, v2, and v3 schema strings cleanly
    for ver in [1u32, 2, 3] {
        let legacy =
            toml_text.replacen("schema_version = 3", &format!("schema_version = {ver}"), 1);
        let parsed = ProjectDocument::from_toml_str(&legacy).unwrap();
        assert_eq!(parsed.setups.len(), 1);
        assert!(parsed.setups[0].part_placements.is_empty());
    }
}
