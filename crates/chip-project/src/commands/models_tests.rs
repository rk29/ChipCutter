#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashSet};

use chip_cad::{
    BodyId, CadDocument, CadKernel as _, MeshUnitKind, ModelTransform, MonstertruckKernel,
    SelectionBinding, SurfaceKind, TopologyGraph,
};
use chip_cam::{
    FixedBoxZAlign, FixtureBody, FixtureKind, GeometrySelectionItem, Operation, OperationKind,
    OperationStatus, PartPatternSpec, PartSelector, RestMachiningMode, RotaryDriveMode,
    SetupPartPlacement, StockConfig, StrategyParams,
};
use chip_demos::SampleId;
use chip_math::{DisplayUnit, ParamLength};
use chip_sketch::{
    SketchEntity, SketchEntityEntry, SketchFontSource, SketchTextSpec, SvgImportOptions,
    import_svg_bytes,
};
use chip_tools::{
    CutterGeometry, ProjectMaterialSelection, Tool, ToolId, default_starter_tool_library,
};
use serde::{Deserialize, Serialize};

use crate::{
    CommandError, CommandOutcome, GenerationScope, ModelEntry, ModelRole, NewProjectSpec,
    NewProjectStockSpec, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    ToolpathCache, bundle::export_chipz_bundle, compute_sha256_hex,
};

fn make_part_entry(id: &str, path: &str, sha: &str) -> ModelEntry {
    ModelEntry::new(id, path, sha)
}

fn make_fixture_entry(id: &str, path: &str, sha: &str) -> ModelEntry {
    ModelEntry::new_fixture(id, path, sha)
}

fn make_flat_tool(id: &str, number: u32, dia: f64) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .expect("starter flat endmill");
    t.id = ToolId(id.to_string());
    t.tool_number = number;
    t.length_offset_number = number;
    t.diameter_offset_number = number;
    t.name = format!("Flat {dia:.1}mm");
    if let CutterGeometry::FlatEndmill {
        diameter_mm,
        shank_diameter_mm,
        ..
    } = &mut t.geometry
    {
        *diameter_mm = dia;
        *shank_diameter_mm = dia;
    }
    t
}

fn make_two_setup_carryover_session() -> ProjectSession {
    let mut doc = ProjectDocument::new("Carryover Model Test");
    doc.models
        .push(make_part_entry("model_1", "part.step", "sha_v1"));
    let mut op0 = Operation::new("op_face_1", "Face Setup 1", OperationKind::Facing);
    op0.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op0);

    let mut s2 = chip_cam::Setup::new("setup_2", "Setup 2 — Flip", chip_cam::WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some(doc.setups[0].id.clone());
    let mut op1 = Operation::new("op_face_2", "Face Setup 2", OperationKind::Facing);
    op1.runtime_status = OperationStatus::Clean;
    s2.operations.push(op1);
    doc.setups.push(s2);

    ProjectSession::new(doc)
}

fn load_sample_step(sample: SampleId) -> (CadDocument, Vec<u8>) {
    let bytes = sample
        .generate_asset_bytes()
        .unwrap()
        .expect("sample STEP bytes");
    let doc = MonstertruckKernel
        .load_step_bytes(sample.spec().default_filename, &bytes, 0.1)
        .unwrap();
    (doc, bytes)
}

fn face_selection_for_top_plane(
    doc: &CadDocument,
    model_id: Option<&str>,
) -> GeometrySelectionItem {
    let f = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .expect("planar +Z face");
    GeometrySelectionItem::PlanarFace {
        binding: SelectionBinding {
            model_id: model_id.map(str::to_string),
            body_id: f.body_id,
            last_index: f.id.0,
            signature: f.signature.clone(),
        },
    }
}

#[test]
fn d8_commands_serde_round_trip() {
    #[derive(Serialize, Deserialize)]
    struct CmdWrap {
        cmd: ProjectCommand,
    }
    #[derive(Serialize, Deserialize)]
    struct OutWrap {
        out: CommandOutcome,
    }

    let cmds = vec![
        ProjectCommand::AddModel {
            entry: make_part_entry("model_2", "aux.step", "abc123"),
            explicit_id: Some("aux_part".to_string()),
            insert_at: Some(0),
            upsert: true,
            record_undo: true,
            undo_label: Some("Add Aux".to_string()),
        },
        ProjectCommand::ReplacePrimaryPartModel {
            entry: make_part_entry("model_1", "new_primary.step", "def456"),
            record_undo: false,
            undo_label: None,
        },
        ProjectCommand::RemoveModel {
            model_id: "aux_part".to_string(),
        },
        ProjectCommand::UpdateModelMetadata {
            model_idx: 0,
            role: Some(ModelRole::Fixture),
            unit_override: Some(Some(MeshUnitKind::Inch)),
            undo_label: Some("Change Role".to_string()),
        },
        ProjectCommand::UpdateModelMetadata {
            model_idx: 0,
            role: None,
            unit_override: None,
            undo_label: None,
        },
        ProjectCommand::TransformModel {
            model_idx: 0,
            transform: ModelTransform {
                translate_mm: [10.0, -5.0, 2.5],
                rotate_deg: [0.0, 0.0, 90.0],
                scale: [1.5, 1.5, 1.5],
                mirror_x: true,
            },
            undo_label: Some("Move Part".to_string()),
        },
        ProjectCommand::ReloadModelCad {
            model_idx: 0,
            new_sha256: "999aaa".to_string(),
            new_stored_path: Some("part_v2.step".to_string()),
            allow_needs_repick: false,
            undo_label: Some("Reload STEP".to_string()),
        },
    ];

    for cmd in cmds {
        let encoded = toml::to_string(&CmdWrap { cmd: cmd.clone() }).unwrap();
        let decoded: CmdWrap = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.cmd, cmd);
    }

    let mut s = make_two_setup_carryover_session();
    let out = s
        .execute(ProjectCommand::TransformModel {
            model_idx: 0,
            transform: ModelTransform {
                translate_mm: [5.0, 0.0, 0.0],
                ..ModelTransform::IDENTITY
            },
            undo_label: None,
        })
        .unwrap();
    let encoded_out = toml::to_string(&OutWrap { out: out.clone() }).unwrap();
    let decoded_out: OutWrap = toml::from_str(&encoded_out).unwrap();
    assert_eq!(decoded_out.out, out);
}

#[test]
fn add_model_collision_free_ids_duplicate_rejection_upsert_and_carryover_dirtying() {
    let mut session = make_two_setup_carryover_session();

    // Add a second model (gets model_2) and verify both Setup 1 and carryover Setup 2 are dirty.
    let out = session
        .execute(ProjectCommand::AddModel {
            entry: make_part_entry("", "part_b.step", "sha_b"),
            explicit_id: None,
            insert_at: None,
            upsert: false,
            record_undo: true,
            undo_label: None,
        })
        .unwrap();
    let CommandOutcome::ModelAdded {
        model_id,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = out
    else {
        panic!("expected ModelAdded");
    };
    assert_eq!(model_id, "model_2");
    assert_eq!(invalidated_setup_ids, vec!["setup_1", "setup_2"]);
    assert_eq!(invalidated_op_ids, vec!["op_face_1", "op_face_2"]);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Delete model_1, leaving ["model_2"]. Adding another model must NOT collide with "model_2".
    session
        .execute(ProjectCommand::RemoveModel {
            model_id: "model_1".to_string(),
        })
        .unwrap();
    let out = session
        .execute(ProjectCommand::AddModel {
            entry: make_part_entry("", "part_c.step", "sha_c"),
            explicit_id: None,
            insert_at: None,
            upsert: false,
            record_undo: true,
            undo_label: None,
        })
        .unwrap();
    let CommandOutcome::ModelAdded { model_id, .. } = out else {
        panic!("expected ModelAdded");
    };
    assert_eq!(model_id, "model_3");
    assert_eq!(session.doc().models.len(), 2);

    // Duplicate explicit ID rejected when upsert == false (zero mutation, zero Undo push).
    let undo_before = session.undo_len();
    let err = session
        .execute(ProjectCommand::AddModel {
            entry: make_part_entry("", "dup.step", "sha_dup"),
            explicit_id: Some("model_2".to_string()),
            insert_at: None,
            upsert: false,
            record_undo: true,
            undo_label: None,
        })
        .unwrap_err();
    assert_eq!(
        err,
        CommandError::DuplicateId {
            entity: "model",
            id: "model_2".to_string(),
        }
    );
    assert_eq!(session.undo_len(), undo_before);

    // Upsert == true replaces existing model in place.
    let out = session
        .execute(ProjectCommand::AddModel {
            entry: make_part_entry("", "part_b_updated.step", "sha_b2"),
            explicit_id: Some("model_2".to_string()),
            insert_at: None,
            upsert: true,
            record_undo: true,
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        out,
        CommandOutcome::ModelAdded {
            replaced_existing: true,
            model_count: 2,
            ..
        }
    ));
    assert_eq!(
        session.doc().model_by_id("model_2").unwrap().path,
        "part_b_updated.step"
    );

    // Out-of-range insert_at fails cleanly.
    let err = session
        .execute(ProjectCommand::AddModel {
            entry: make_part_entry("", "bad_slot.step", "sha"),
            explicit_id: None,
            insert_at: Some(99),
            upsert: false,
            record_undo: true,
            undo_label: None,
        })
        .unwrap_err();
    assert!(matches!(err, CommandError::IndexOutOfRange { .. }));

    // Adding a brand-new fixture model does not dirty clean operations.
    assert!(session.set_operation_runtime_status(0, 0, OperationStatus::Clean));
    assert!(session.set_operation_runtime_status(1, 0, OperationStatus::Clean));
    let out = session
        .execute(ProjectCommand::AddModel {
            entry: make_fixture_entry("", "vise.step", "sha_vise"),
            explicit_id: Some("vise_1".to_string()),
            insert_at: None,
            upsert: false,
            record_undo: false,
            undo_label: None,
        })
        .unwrap();
    let CommandOutcome::ModelAdded {
        invalidated_op_ids, ..
    } = out
    else {
        panic!("expected ModelAdded");
    };
    assert!(invalidated_op_ids.is_empty());
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn replace_primary_part_model_preserves_fixtures_prunes_stale_refs_and_undoes() {
    let mut doc = ProjectDocument::new("Replace Primary Test");
    doc.models
        .push(make_part_entry("old_primary", "old.step", "sha_old"));
    doc.models
        .push(make_fixture_entry("vise_fix", "vise.step", "sha_vise"));
    doc.setups[0].target_bodies = vec![BodyId(0), BodyId(1)];
    doc.setups[0]
        .part_placements
        .push(SetupPartPlacement::new("old_primary"));
    doc.setups[0]
        .part_patterns
        .push(PartPatternSpec::Rectangular2D {
            pattern_id: "pat_1".to_string(),
            source: PartSelector::whole_model("old_primary"),
            count_x: 2,
            count_y: 1,
            spacing_x_mm: 50.0,
            spacing_y_mm: 0.0,
            alternating_mirror_x: false,
        });
    let mut op = Operation::new("op_1", "Face", OperationKind::Facing);
    op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op);

    let mut session = ProjectSession::new(doc);
    let out = session
        .execute(ProjectCommand::ReplacePrimaryPartModel {
            entry: make_part_entry("model_1", "new.step", "sha_new"),
            record_undo: true,
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        out,
        CommandOutcome::PrimaryPartModelReplaced { model_count: 2, .. }
    ));
    assert_eq!(session.doc().models[0].id, "model_1");
    assert_eq!(session.doc().models[0].path, "new.step");
    assert_eq!(session.doc().models[1].id, "vise_fix");
    assert!(session.doc().setups[0].part_placements.is_empty());
    assert!(session.doc().setups[0].part_patterns.is_empty());
    assert!(session.doc().setups[0].target_bodies.is_empty());
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Undo restores previous primary model and all placements/patterns/target_bodies.
    assert!(session.undo().is_some());
    assert_eq!(session.doc().models[0].id, "old_primary");
    assert_eq!(session.doc().setups[0].part_placements.len(), 1);
    assert_eq!(session.doc().setups[0].part_patterns.len(), 1);
    assert_eq!(session.doc().setups[0].target_bodies.len(), 2);
}

#[test]
fn remove_model_prunes_placements_fixtures_and_patterns_and_undoes_atomically() {
    let mut doc = ProjectDocument::new("Remove Model Test");
    doc.models
        .push(make_part_entry("model_1", "primary.step", "sha1"));
    doc.models
        .push(make_part_entry("aux_model", "aux.step", "sha2"));
    doc.setups[0]
        .part_placements
        .push(SetupPartPlacement::new("aux_model"));
    doc.setups[0].fixtures.push(FixtureBody {
        id: "fix_aux".to_string(),
        name: "Aux Fixture".to_string(),
        kind: FixtureKind::ImportedModel {
            model_id: "aux_model".to_string(),
            offset_wcs: std::array::from_fn(|_| ParamLength::from_mm(0.0)),
            rotate_deg: [0.0; 3],
        },
        enabled: true,
        clearance_margin: ParamLength::from_mm(2.0),
        allowed_overcut: ParamLength::from_mm(0.0),
        color_rgba: None,
    });
    doc.setups[0]
        .part_patterns
        .push(PartPatternSpec::Rectangular2D {
            pattern_id: "pat_aux".to_string(),
            source: PartSelector::whole_model("aux_model"),
            count_x: 2,
            count_y: 1,
            spacing_x_mm: 40.0,
            spacing_y_mm: 0.0,
            alternating_mirror_x: false,
        });
    let mut op = Operation::new("op_1", "Contour", OperationKind::Contour2D);
    op.avoid.fixture_ids.push("fix_aux".to_string());
    op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op);

    let mut session = ProjectSession::new(doc);

    // Unknown model ID rejected with zero Undo push.
    let err = session
        .execute(ProjectCommand::RemoveModel {
            model_id: "nonexistent".to_string(),
        })
        .unwrap_err();
    assert_eq!(
        err,
        CommandError::ModelNotFound {
            model_id: "nonexistent".to_string(),
        }
    );
    assert_eq!(session.undo_len(), 0);

    // Remove aux_model -> prunes placement, imported fixture, pattern, and avoid fixture ref.
    let out = session
        .execute(ProjectCommand::RemoveModel {
            model_id: "aux_model".to_string(),
        })
        .unwrap();
    assert!(matches!(
        out,
        CommandOutcome::ModelRemoved {
            removed_placements: 1,
            removed_fixtures: 1,
            removed_patterns: 1,
            remaining_models: 1,
            ..
        }
    ));
    assert!(session.doc().model_by_id("aux_model").is_none());
    assert!(session.doc().setups[0].part_placements.is_empty());
    assert!(session.doc().setups[0].fixtures.is_empty());
    assert!(session.doc().setups[0].part_patterns.is_empty());
    assert!(
        session.doc().setups[0].operations[0]
            .avoid
            .fixture_ids
            .is_empty()
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Single-step Undo restores model, placement, fixture, pattern, and avoid ref atomically.
    assert!(session.undo().is_some());
    assert!(session.doc().model_by_id("aux_model").is_some());
    assert_eq!(session.doc().setups[0].part_placements.len(), 1);
    assert_eq!(session.doc().setups[0].fixtures.len(), 1);
    assert_eq!(session.doc().setups[0].part_patterns.len(), 1);
    assert_eq!(
        session.doc().setups[0].operations[0].avoid.fixture_ids,
        vec!["fix_aux"]
    );
}

#[test]
fn update_model_metadata_noop_preserves_clean_ops_and_change_dirties_with_undo() {
    let mut session = make_two_setup_carryover_session();

    // No-op update -> zero Undo, Clean ops remain Clean.
    let out = session
        .execute(ProjectCommand::UpdateModelMetadata {
            model_idx: 0,
            role: Some(ModelRole::Part),
            unit_override: Some(None),
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        out,
        CommandOutcome::ModelMetadataUpdated { changed: false, .. }
    ));
    assert_eq!(session.undo_len(), 0);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Real change -> records Undo and dirties both setups.
    let out = session
        .execute(ProjectCommand::UpdateModelMetadata {
            model_idx: 0,
            role: Some(ModelRole::Fixture),
            unit_override: Some(Some(MeshUnitKind::Inch)),
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        out,
        CommandOutcome::ModelMetadataUpdated { changed: true, .. }
    ));
    assert_eq!(session.undo_len(), 1);
    assert_eq!(session.doc().models[0].role, ModelRole::Fixture);
    assert_eq!(
        session.doc().models[0].unit_override,
        Some(MeshUnitKind::Inch)
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    assert!(session.undo().is_some());
    assert_eq!(session.doc().models[0].role, ModelRole::Part);
    assert_eq!(session.doc().models[0].unit_override, None);

    // Out-of-range index fails cleanly.
    let err = session
        .execute(ProjectCommand::UpdateModelMetadata {
            model_idx: 5,
            role: Some(ModelRole::Fixture),
            unit_override: None,
            undo_label: None,
        })
        .unwrap_err();
    assert!(matches!(
        err,
        CommandError::ModelOutOfRange { model_idx: 5, .. }
    ));
}

#[test]
fn transform_model_prevalidates_non_finite_and_zero_scale_and_dirties_on_change() {
    let mut session = make_two_setup_carryover_session();

    // NaN translation rejected with zero Undo and Clean ops untouched.
    let err = session
        .execute(ProjectCommand::TransformModel {
            model_idx: 0,
            transform: ModelTransform {
                translate_mm: [f64::NAN, 0.0, 0.0],
                ..ModelTransform::IDENTITY
            },
            undo_label: None,
        })
        .unwrap_err();
    assert!(matches!(err, CommandError::NonFiniteCoordinate { .. }));
    assert_eq!(session.undo_len(), 0);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Zero scale rejected with InvalidModelTransform and zero Undo.
    let err = session
        .execute(ProjectCommand::TransformModel {
            model_idx: 0,
            transform: ModelTransform {
                scale: [0.0, 1.0, 1.0],
                ..ModelTransform::IDENTITY
            },
            undo_label: None,
        })
        .unwrap_err();
    assert!(matches!(err, CommandError::InvalidModelTransform { .. }));
    assert_eq!(session.undo_len(), 0);

    // No-op identity transform -> zero Undo, ops stay Clean.
    let out = session
        .execute(ProjectCommand::TransformModel {
            model_idx: 0,
            transform: ModelTransform::IDENTITY,
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        out,
        CommandOutcome::ModelTransformed { changed: false, .. }
    ));
    assert_eq!(session.undo_len(), 0);

    // Valid transform updates model, records Undo, and dirties setups + carryover.
    let xf = ModelTransform {
        translate_mm: [12.5, -4.0, 0.0],
        rotate_deg: [0.0, 0.0, 90.0],
        scale: [1.0, 1.0, 1.0],
        mirror_x: false,
    };
    let out = session
        .execute(ProjectCommand::TransformModel {
            model_idx: 0,
            transform: xf,
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        out,
        CommandOutcome::ModelTransformed { changed: true, .. }
    ));
    assert_eq!(session.doc().models[0].transform, xf);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    assert!(session.undo().is_some());
    assert_eq!(session.doc().models[0].transform, ModelTransform::IDENTITY);
}

#[test]
fn reload_model_cad_rebinds_compatible_rejects_broken_and_propagates_carryover() {
    let (doc_v1, _) = load_sample_step(SampleId::MachinedPlate);
    let doc_v2_compat = doc_v1.transformed(&ModelTransform {
        translate_mm: [0.2, 0.0, 0.0],
        ..ModelTransform::IDENTITY
    });
    let topo_v2_compat = TopologyGraph::build(&doc_v2_compat);

    let doc_v2_broken = CadDocument::empty();
    let topo_v2_broken = TopologyGraph::build(&doc_v2_broken);

    let mut proj = ProjectDocument::new("Reload Test");
    proj.models
        .push(make_part_entry("model_1", "v1.step", "sha_v1"));
    let mut op = Operation::new("op_pocket", "Pocket", OperationKind::Pocket2D);
    op.selections
        .push(face_selection_for_top_plane(&doc_v1, Some("model_1")));
    op.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations.push(op);

    // Downstream carryover setup should also become Dirty when Setup 1 reloads.
    let mut s2 = chip_cam::Setup::new("setup_2", "Setup 2 — Flip", chip_cam::WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some(proj.setups[0].id.clone());
    let mut op2 = Operation::new("op_flip", "Flip Face", OperationKind::Facing);
    op2.runtime_status = OperationStatus::Clean;
    s2.operations.push(op2);
    proj.setups.push(s2);

    let mut session = ProjectSession::new(proj);

    // Missing reload_topo -> MissingCadContext, zero mutation, zero Undo.
    let err = session
        .execute_with_context(
            ProjectCommand::ReloadModelCad {
                model_idx: 0,
                new_sha256: "sha_v2".to_string(),
                new_stored_path: None,
                allow_needs_repick: false,
                undo_label: None,
            },
            &QueryContext::empty().with_primary_cad(&doc_v2_compat),
        )
        .unwrap_err();
    assert!(matches!(err, CommandError::MissingCadContext { .. }));
    assert_eq!(session.undo_len(), 0);

    // Incompatible CAD with allow_needs_repick=false -> rejected cleanly without mutating doc or Undo.
    let broken_ctx = QueryContext::empty()
        .with_primary_cad(&doc_v2_broken)
        .with_reload_topo(&topo_v2_broken);
    let err = session
        .execute_with_context(
            ProjectCommand::ReloadModelCad {
                model_idx: 0,
                new_sha256: "sha_broken".to_string(),
                new_stored_path: Some("broken.step".to_string()),
                allow_needs_repick: false,
                undo_label: None,
            },
            &broken_ctx,
        )
        .unwrap_err();
    assert!(matches!(
        err,
        CommandError::ReloadNeedsRepickRejected {
            needs_repick_count: 1,
            ..
        }
    ));
    assert_eq!(session.doc().models[0].sha256, "sha_v1");
    assert_eq!(session.doc().models[0].path, "v1.step");
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(session.undo_len(), 0);

    // Compatible reload rebinds face, updates sha/path, marks ops Dirty (including carryover), and supports Undo.
    let compat_ctx = QueryContext::empty()
        .with_primary_cad(&doc_v2_compat)
        .with_reload_topo(&topo_v2_compat);
    let out = session
        .execute_with_context(
            ProjectCommand::ReloadModelCad {
                model_idx: 0,
                new_sha256: "sha_v2".to_string(),
                new_stored_path: Some("v2.step".to_string()),
                allow_needs_repick: false,
                undo_label: None,
            },
            &compat_ctx,
        )
        .unwrap();
    let CommandOutcome::ModelCadReloaded { report, .. } = out else {
        panic!("expected ModelCadReloaded");
    };
    assert!(report.rebound_dirty_count >= 1);
    assert_eq!(report.needs_repick_count, 0);
    assert_eq!(session.doc().models[0].sha256, "sha_v2");
    assert_eq!(session.doc().models[0].path, "v2.step");
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    assert!(session.undo().is_some());
    assert_eq!(session.doc().models[0].sha256, "sha_v1");
    assert_eq!(session.doc().models[0].path, "v1.step");

    // Broken reload with allow_needs_repick=true commits NeedsRepick diagnostics cleanly.
    let out = session
        .execute_with_context(
            ProjectCommand::ReloadModelCad {
                model_idx: 0,
                new_sha256: "sha_broken".to_string(),
                new_stored_path: Some("broken.step".to_string()),
                allow_needs_repick: true,
                undo_label: None,
            },
            &broken_ctx,
        )
        .unwrap();
    let CommandOutcome::ModelCadReloaded { report, .. } = out else {
        panic!("expected ModelCadReloaded");
    };
    assert_eq!(report.needs_repick_count, 1);
    assert!(matches!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::NeedsRepick { .. }
    ));
}

#[test]
fn create_new_from_mesh_and_from_sample_validation_and_machine_defaults() {
    // Blank name rejected.
    let err = ProjectSession::create_new(NewProjectSpec::new("   ")).unwrap_err();
    assert_eq!(err, CommandError::EmptyName { entity: "project" });

    // Unknown machine rejected.
    let mut bad_machine = NewProjectSpec::new("Valid Job");
    bad_machine.machine_id = Some("nonexistent-cnc-999".to_string());
    let err = ProjectSession::create_new(bad_machine).unwrap_err();
    assert_eq!(
        err,
        CommandError::UnknownMachine {
            machine_id: "nonexistent-cnc-999".to_string(),
        }
    );

    // Rotary-capable machine (`carvera`) + cylindrical stock enables 4-axis rotary post & chuck sync.
    let carvera = chip_machines::resolve_machine_definition("carvera", None).unwrap();
    let carvera_rot = carvera.rotary.as_ref().unwrap();
    let mut rot_spec = NewProjectSpec::new("Rotary Job");
    rot_spec.machine_id = Some("carvera".to_string());
    rot_spec.stock = Some(NewProjectStockSpec::FixedCylinder {
        diameter_mm: 30.0,
        length_mm: 90.0,
        axis: None,
    });
    let rot_session = ProjectSession::create_new(rot_spec).unwrap();
    let setup0 = &rot_session.doc().setups[0];
    assert_eq!(rot_session.doc().effective_machine_id(), "carvera");
    assert_eq!(setup0.rotary.mode, RotaryDriveMode::Indexed3Plus1);
    assert_eq!(
        Some(setup0.post_profile.as_str()),
        carvera_rot.default_post_profile_4axis.as_deref()
    );
    assert!((setup0.rotary.chuck_diameter.value_mm - carvera_rot.chuck_diameter_mm).abs() < 1e-6);
    assert!((setup0.rotary.chuck_length.value_mm - carvera_rot.chuck_length_mm).abs() < 1e-6);

    // 3-axis machine + FixedBox honors default top-aligned Z (never forcing CenterZ).
    let mut box_spec = NewProjectSpec::new("Box Job");
    box_spec.machine_id = Some("generic".to_string());
    box_spec.display_units = DisplayUnit::Millimeter;
    box_spec.workpiece_material = Some(ProjectMaterialSelection::builtin("aluminum-6061-t6"));
    box_spec.stock = Some(NewProjectStockSpec::FixedBox {
        width_x_mm: 100.0,
        depth_y_mm: 80.0,
        height_z_mm: 20.0,
        z_align: None,
    });
    let box_session = ProjectSession::create_new(box_spec).unwrap();
    match &box_session.doc().setups[0].stock {
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            z_align,
            ..
        } => {
            assert!((width_x.value_mm - 100.0).abs() < 1e-6);
            assert!((depth_y.value_mm - 80.0).abs() < 1e-6);
            assert!((height_z.value_mm - 20.0).abs() < 1e-6);
            assert_eq!(*z_align, FixedBoxZAlign::default());
            assert_ne!(*z_align, FixedBoxZAlign::CenterZ);
        }
        other => panic!("expected FixedBox stock, got {other:?}"),
    }

    // from_mesh applies machine defaults and validates transform.
    let mesh_session = ProjectSession::from_mesh(
        "Mesh Job",
        make_part_entry("model_1", "mesh.stl", "mesh_sha"),
        &[],
        Some(&carvera),
    )
    .unwrap();
    assert_eq!(mesh_session.doc().effective_machine_id(), "carvera");
    assert_eq!(mesh_session.doc().models.len(), 1);

    // from_sample applies machine defaults and sorts embedded tools.
    let mut sample_doc = ProjectDocument::new("Sample");
    sample_doc.tools = vec![make_flat_tool("t_b", 5, 6.0), make_flat_tool("t_a", 1, 3.0)];
    let sample_session = ProjectSession::from_sample(sample_doc, Some(&carvera), false);
    assert_eq!(sample_session.doc().effective_machine_id(), "carvera");
    assert_eq!(sample_session.doc().tools[0].id.0, "t_a");
}

#[test]
fn save_to_path_cross_dir_normalizes_models_sketches_fonts_sorts_tools_with_zero_undo() {
    let base_dir = std::env::temp_dir().join(format!(
        "chipcutter_p58_m1_save_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base_dir);
    let dir_a = base_dir.join("dir_a");
    let dir_b = base_dir.join("dir_b");
    std::fs::create_dir_all(&dir_a).unwrap();

    let model_file = dir_a.join("part.step");
    let vec_file = dir_a.join("logo.svg");
    let font_file = dir_a.join("custom.ttf");
    let svg_bytes =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm"><rect x="0" y="0" width="20" height="20"/></svg>"#;
    std::fs::write(&model_file, b"ISO-10303-21;END-ISO-10303-21;").unwrap();
    std::fs::write(&vec_file, svg_bytes).unwrap();
    std::fs::write(&font_file, b"OTTO").unwrap();

    let mut doc = ProjectDocument::new("Save Normalization Test");
    doc.schema_version = 2;
    doc.models
        .push(make_part_entry("model_1", "part.step", "sha1"));
    doc.models.push(make_part_entry(
        "model_builtin",
        "builtin://sample/machined-plate/machined_plate.step",
        "sha2",
    ));
    let mut sk = import_svg_bytes(
        svg_bytes,
        &SvgImportOptions {
            sketch_id: "sketch_1".to_string(),
            setup_id: "setup_1".to_string(),
            source_path: Some("logo.svg".to_string()),
            ..SvgImportOptions::default()
        },
    )
    .unwrap()
    .sketch;
    sk.entities.push(SketchEntityEntry {
        id: "txt_1".to_string(),
        name: "Title".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "HI".to_string(),
            font: SketchFontSource::CustomFile {
                path: "custom.ttf".to_string(),
                sha256: "fontsha".to_string(),
                face_index: 0,
            },
            cap_height: ParamLength::from_mm(10.0),
            ..SketchTextSpec::default()
        }),
    });
    doc.sketches.push(sk);

    // Unsorted tools to verify deterministic tool sorting on save.
    doc.tools = vec![
        make_flat_tool("t_zeta", 5, 6.0),
        make_flat_tool("t_alpha", 1, 3.0),
    ];

    let mut session = ProjectSession::new(doc);
    session
        .execute(ProjectCommand::RenameSetup {
            setup_idx: 0,
            name: "Renamed Setup".to_string(),
        })
        .unwrap();
    assert_eq!(session.undo_len(), 1);

    let dest = dir_b.join("saved.chip.toml");
    session.save_to_path(&dest, Some(&dir_a)).unwrap();

    // Zero Undo pushed by save_to_path!
    assert_eq!(session.undo_len(), 1);
    assert_eq!(
        session.doc().schema_version,
        ProjectDocument::CURRENT_SCHEMA_VERSION
    );
    assert_eq!(session.doc().tools[0].id.0, "t_alpha");
    assert_eq!(session.doc().tools[1].id.0, "t_zeta");
    assert_eq!(session.doc().models[0].path, "../dir_a/part.step");
    assert_eq!(
        session.doc().models[1].path,
        "builtin://sample/machined-plate/machined_plate.step"
    );
    assert_eq!(
        session.doc().sketches[0]
            .source_asset
            .as_ref()
            .unwrap()
            .path,
        "../dir_a/logo.svg"
    );
    if let SketchEntity::Text(ref txt) = session.doc().sketches[0].entities.last().unwrap().entity
        && let SketchFontSource::CustomFile { ref path, .. } = txt.font
    {
        assert_eq!(path, "../dir_a/custom.ttf");
    } else {
        panic!("expected CustomFile font");
    }

    // Re-open via open_from_path & open_or_chipz (including packed .chipz) and test into_parts.
    let reopened = ProjectSession::open_from_path(&dest).unwrap();
    assert_eq!(reopened.doc().models[0].path, "../dir_a/part.step");
    let opened_toml = ProjectSession::open_or_chipz(&dest).unwrap();
    assert_eq!(
        opened_toml.session.doc().project_name,
        "Save Normalization Test"
    );
    assert!(opened_toml.guard.is_none());

    // Pack and re-open .chipz bundle via open_or_chipz (removing synthetic builtin URI first so
    // pack_chipz_bundle reads only on-disk assets).
    let mut packable = reopened.clone();
    packable
        .execute(ProjectCommand::RemoveModel {
            model_id: "model_builtin".to_string(),
        })
        .unwrap();
    let chipz_path = dir_b.join("bundle.chipz");
    export_chipz_bundle(packable.doc(), Some(&dir_b), &[], &[], &chipz_path).unwrap();
    let opened_chipz = ProjectSession::open_or_chipz(&chipz_path).unwrap();
    assert!(opened_chipz.guard.is_some());
    assert_eq!(
        opened_chipz.session.doc().project_name,
        "Save Normalization Test"
    );

    // Undo after Save As reverses the preceding setup rename.
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups[0].name, "Setup 1 — Top Op");
    let (extracted_doc, extracted_hist) = session.into_parts();
    assert_eq!(extracted_doc.project_name, "Save Normalization Test");
    assert!(extracted_hist.can_redo());

    let _ = std::fs::remove_dir_all(&base_dir);
}

#[test]
fn filtered_generation_runs_target_and_rest_upstream_without_touching_unrelated_ops() {
    let (cad_doc, step_bytes) = load_sample_step(SampleId::MultiFeatureBracket);

    // Pick the largest internal planar pocket floor below top Z for a 2D Pocket + Rest Pocket pair.
    let top_z = cad_doc.aabb_mm.max.z;
    let pocket_face = cad_doc
        .faces
        .iter()
        .filter(|f| {
            matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9)
                && f.signature.centroid_mm.z < top_z - 0.5
        })
        .max_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
        .expect("multi-feature bracket should have an internal planar pocket floor");
    let pocket_sel = GeometrySelectionItem::PlanarFace {
        binding: SelectionBinding {
            model_id: Some("model_1".to_string()),
            body_id: pocket_face.body_id,
            last_index: pocket_face.id.0,
            signature: pocket_face.signature.clone(),
        },
    };

    let big_tool = make_flat_tool("flat_6", 1, 6.0);
    let small_tool = make_flat_tool("flat_2", 2, 2.0);

    let mut doc = ProjectDocument::new("Filtered Generation Test");
    doc.models.push(make_part_entry(
        "model_1",
        "bracket.step",
        &compute_sha256_hex(&step_bytes),
    ));
    doc.ensure_tool_embedded(&big_tool);
    doc.ensure_tool_embedded(&small_tool);

    let mut op_rough = Operation::new("op_rough", "Rough Pocket", OperationKind::Pocket2D);
    op_rough.tool_id = Some(big_tool.id.clone());
    op_rough.selections.push(pocket_sel.clone());

    let mut op_rest = Operation::new("op_rest", "Rest Pocket", OperationKind::Pocket2D);
    op_rest.tool_id = Some(small_tool.id.clone());
    op_rest.selections.push(pocket_sel);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };

    let mut op_face = Operation::new("op_face", "Unrelated Face", OperationKind::Facing);
    op_face.tool_id = Some(big_tool.id.clone());
    if let Some(StrategyParams::Facing(ref mut fp)) = op_face.strategy {
        fp.stepover = ParamLength::from_mm(big_tool.geometry.cutting_diameter_mm() * 0.6);
    }

    doc.setups[0].operations = vec![op_rough, op_rest, op_face];
    let mut session = ProjectSession::new(doc);

    // Unknown op filter returns OperationNotFound cleanly.
    let bad_scope = GenerationScope::from_filters(session.doc(), None, Some("does_not_exist"));
    assert_eq!(
        bad_scope.unwrap_err(),
        CommandError::OperationNotFound {
            op_id: "does_not_exist".to_string(),
        }
    );

    let scope = GenerationScope::from_filters(session.doc(), None, Some("op_rest")).unwrap();
    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), cad_doc);
    let mut cache = ToolpathCache::new(64);

    let report =
        session.generate_blocking_with_parts_filtered(&part_cads, None, &mut cache, 1, &scope);
    assert!(report.is_ok(), "unexpected errors: {:?}", report.errors);

    // Both target rest op AND upstream roughing pocket were generated and marked Clean.
    assert!(cache.get_for_operation(session.doc(), 0, 0, 1).is_some());
    assert!(cache.get_for_operation(session.doc(), 0, 1, 1).is_some());
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );

    // Unrelated facing op remained unsuppressed, Dirty, and absent from cache.
    assert!(!session.doc().setups[0].operations[2].suppressed);
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Dirty
    );
    assert!(cache.get_for_operation(session.doc(), 0, 2, 1).is_none());

    // Reconcile runtime statuses via ProjectSession preserves Clean/Dirty accurately.
    session.reconcile_runtime_statuses(&cache, 1, &HashSet::new());
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Dirty
    );
}
