//! Comprehensive unit and `serde_json` round-trip tests for all 9 D5 part placement, model
//! pose, arrange/align, parametric pattern, and 2D sheet nesting commands (`commands/placement.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use chip_cad::{CadDocument, CadKernel, ModelTransform, MonstertruckKernel};
use chip_cam::{
    GrainDirectionRule, MirrorPlane, Operation, OperationKind, OperationStatus, PartPatternSpec,
    PartSelector, Setup, SetupModelTransform, SetupPartPlacement, SheetNestSpec, WorkOffsetSlot,
};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use serde::{Deserialize, Serialize};

use crate::{
    commands::{
        CommandError, CommandOutcome, LayFlatTarget, ModelPosePatch, PartPosePatch, ProjectCommand,
    },
    document::{ModelEntry, ModelRole, ProjectDocument},
    nesting::SHEET_NEST_PATTERN_ID,
    placement::{ArrangePartsOptions, PartAlignMode, ZGroundMode},
    query::QueryContext,
    session::ProjectSession,
};

fn bracket_cad() -> CadDocument {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap()
}

fn make_part_session() -> (ProjectSession, BTreeMap<String, CadDocument>) {
    let cad_a = bracket_cad();
    let cad_b = bracket_cad();
    let mut doc = ProjectDocument::new("D5 Test");
    doc.models.push(ModelEntry {
        id: "part_a".to_string(),
        path: "part_a.step".to_string(),
        role: ModelRole::Part,
        sha256: String::new(),
        unit_override: None,
        transform: ModelTransform::default(),
    });
    doc.models.push(ModelEntry {
        id: "part_b".to_string(),
        path: "part_b.step".to_string(),
        role: ModelRole::Part,
        sha256: String::new(),
        unit_override: None,
        transform: ModelTransform::default(),
    });
    let mut op0 = Operation::new("op_s0", "Pocket S0", OperationKind::Pocket2D);
    op0.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op0);

    let mut s1 = Setup::new("setup_2", "Carryover S2", WorkOffsetSlot::G55);
    s1.carryover_from_setup_id = Some(doc.setups[0].id.clone());
    let mut op1 = Operation::new("op_s1", "Finish S1", OperationKind::Contour2D);
    op1.runtime_status = OperationStatus::Clean;
    s1.operations.push(op1);
    doc.setups.push(s1);

    let mut s2 = Setup::new("setup_3", "Unrelated S3", WorkOffsetSlot::G56);
    let mut op2 = Operation::new("op_s2", "Unrelated", OperationKind::Contour2D);
    op2.runtime_status = OperationStatus::Clean;
    s2.operations.push(op2);
    doc.setups.push(s2);

    let mut cads = BTreeMap::new();
    cads.insert("part_a".to_string(), cad_a);
    cads.insert("part_b".to_string(), cad_b);
    (ProjectSession::new(doc), cads)
}

#[test]
fn d5_all_9_commands_serde_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct CW {
        cmd: ProjectCommand,
    }
    let cmds = vec![
        ProjectCommand::SetSetupModelPose {
            setup_idx: 0,
            transform: Some(SetupModelTransform::with_euler_deg(
                [0.0, 0.0, 90.0],
                [10.0, -5.0, 0.0],
            )),
            patch: Some(ModelPosePatch {
                reset: false,
                y_up_to_z_up: true,
                rot_axis: Some([0.0, 0.0, 1.0]),
                rot_angle_deg: Some(45.0),
                rot_x_deg: Some(10.0),
                rot_y_deg: None,
                rot_z_deg: None,
                translate_x_mm: None,
                translate_y_mm: Some(5.0),
                translate_z_mm: None,
                center_xy: true,
                drop_z0: true,
                align_top_z0: false,
            }),
            undo_label: Some("Pose".to_string()),
        },
        ProjectCommand::SetSetupPartPlacement {
            setup_idx: 0,
            model_id: "part_a".to_string(),
            body_index: Some(0),
            instance_id: None,
            transform: None,
            patch: Some(PartPosePatch {
                reset: false,
                lay_flat_face: Some(LayFlatTarget::Direction {
                    normal: [0.0, 0.0, 1.0],
                }),
                y_up_to_z_up: false,
                rot_axis: None,
                rot_angle_deg: None,
                rot_x_deg: None,
                rot_y_deg: None,
                rot_z_deg: None,
                translate_x_mm: None,
                translate_y_mm: None,
                translate_z_mm: None,
                center_xy: true,
                drop_z0: true,
                align_top_z0: false,
            }),
            mirror_x: Some(true),
            mirror_y: Some(false),
            included: Some(true),
            z_ground: Some(ZGroundMode::Zero),
            undo_label: None,
        },
        ProjectCommand::ReplaceSetupPartPlacements {
            setup_idx: 0,
            placements: vec![SetupPartPlacement::new("part_a")],
            undo_label: Some("Gizmo Commit".to_string()),
        },
        ProjectCommand::ArrangeSetupParts {
            setup_idx: 0,
            options: ArrangePartsOptions::linear_x(5.0, ZGroundMode::Zero),
        },
        ProjectCommand::AlignSetupParts {
            setup_idx: 0,
            mode: PartAlignMode::Bottoms,
            part_keys: vec!["part_a".to_string(), "part_b".to_string()],
            reference_part: Some("part_a".to_string()),
        },
        ProjectCommand::ApplyPartPattern {
            setup_idx: 0,
            specs: vec![PartPatternSpec::Rectangular2D {
                pattern_id: "rect_1".to_string(),
                source: PartSelector::whole_model("part_a"),
                count_x: 2,
                count_y: 2,
                spacing_x_mm: 120.0,
                spacing_y_mm: 80.0,
                alternating_mirror_x: false,
            }],
            undo_label: None,
        },
        ProjectCommand::RemovePartPattern {
            setup_idx: 0,
            pattern_id: None,
            clear_sheet_nest: true,
        },
        ProjectCommand::NestSetupSheet {
            setup_idx: 0,
            spec: Box::new(SheetNestSpec {
                sheet_width_mm: 300.0,
                sheet_height_mm: 200.0,
                border_margin_mm: 5.0,
                part_spacing_mm: 6.0,
                tool_diameter_mm: None,
                grain_rule: GrainDirectionRule::Orthogonal90,
                allow_mirror: false,
                sync_stock: true,
                quantities: Vec::new(),
            }),
        },
        ProjectCommand::MigrateLegacyModelPose {
            setup_idx: 0,
            clear_only: false,
        },
    ];
    assert_eq!(cmds.len(), 9);
    for cmd in cmds {
        let encoded = toml::to_string(&CW { cmd: cmd.clone() }).unwrap();
        let back: CW = toml::from_str(&encoded).unwrap();
        assert_eq!(back.cmd, cmd);
    }
}

#[test]
fn set_setup_model_pose_patch_noop_and_carryover_dirtying() {
    let (mut session, cads) = make_part_session();
    let qctx = QueryContext::empty().with_cad_docs(&cads);

    // Patch with y_up_to_z_up + center_xy + drop_z0
    let out = session
        .execute_with_context(
            ProjectCommand::SetSetupModelPose {
                setup_idx: 0,
                transform: None,
                patch: Some(ModelPosePatch {
                    y_up_to_z_up: true,
                    center_xy: true,
                    drop_z0: true,
                    ..ModelPosePatch::default()
                }),
                undo_label: None,
            },
            &qctx,
        )
        .unwrap();
    let xf = match out {
        CommandOutcome::SetupModelPoseUpdated {
            transform,
            changed,
            invalidated_setup_ids,
            ..
        } => {
            assert!(changed);
            assert_eq!(invalidated_setup_ids, vec!["setup_1", "setup_2"]);
            transform
        }
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_eq!(
        session.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Repeating same transform is zero-Undo no-op
    let undo_before = session.undo_len();
    let noop = session
        .execute(ProjectCommand::SetSetupModelPose {
            setup_idx: 0,
            transform: Some(xf),
            patch: None,
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        noop,
        CommandOutcome::SetupModelPoseUpdated { changed: false, .. }
    ));
    assert_eq!(session.undo_len(), undo_before);

    // Mutually exclusive drop_z0 + align_top_z0 rejected with 0 Undo
    let err = session
        .execute_with_context(
            ProjectCommand::SetSetupModelPose {
                setup_idx: 0,
                transform: None,
                patch: Some(ModelPosePatch {
                    drop_z0: true,
                    align_top_z0: true,
                    ..ModelPosePatch::default()
                }),
                undo_label: None,
            },
            &qctx,
        )
        .unwrap_err();
    assert!(matches!(err, CommandError::PlacementFailed { .. }));
    assert_eq!(session.undo_len(), undo_before);
}

#[test]
fn set_setup_part_placement_uses_mirrored_aabb_for_center_xy_and_z_drop() {
    let (mut session, cads) = make_part_session();
    let qctx = QueryContext::empty().with_cad_docs(&cads);

    // Offset part_a asymmetrically, then mirror_x=true + center_xy + drop_z0
    let out = session
        .execute_with_context(
            ProjectCommand::SetSetupPartPlacement {
                setup_idx: 0,
                model_id: "part_a".to_string(),
                body_index: None,
                instance_id: None,
                transform: Some(SetupModelTransform::with_euler_deg(
                    [0.0, 0.0, 0.0],
                    [35.0, 15.0, 12.0],
                )),
                patch: Some(PartPosePatch {
                    center_xy: true,
                    drop_z0: true,
                    ..PartPosePatch::default()
                }),
                mirror_x: Some(true),
                mirror_y: Some(false),
                included: Some(true),
                z_ground: None,
                undo_label: None,
            },
            &qctx,
        )
        .unwrap();

    let pl = match out {
        CommandOutcome::SetupPartPlacementUpdated {
            placement,
            mirror_x,
            changed,
            invalidated_setup_ids,
            ..
        } => {
            assert!(changed);
            assert!(mirror_x);
            assert_eq!(invalidated_setup_ids, vec!["setup_1", "setup_2"]);
            placement
        }
        other => panic!("unexpected outcome: {other:?}"),
    };

    // Verify mirrored AABB is centered at XY=(0,0) and grounded at min.z=0!
    let mirrored_aabb =
        pl.transform
            .posed_aabb_for_doc_mirrored(cads.get("part_a").unwrap(), &[], true, false);
    assert!(
        (mirrored_aabb.center().x).abs() < 1e-6,
        "mirrored center X = {}",
        mirrored_aabb.center().x
    );
    assert!(
        (mirrored_aabb.center().y).abs() < 1e-6,
        "mirrored center Y = {}",
        mirrored_aabb.center().y
    );
    assert!(
        (mirrored_aabb.min.z).abs() < 1e-6,
        "mirrored min Z = {}",
        mirrored_aabb.min.z
    );

    // ReplaceSetupPartPlacements rejects NaN with 0 Undo
    let undo_before = session.undo_len();
    let mut bad_pl = pl.clone();
    bad_pl.transform.translate_mm[0] = f64::NAN;
    let err = session
        .execute(ProjectCommand::ReplaceSetupPartPlacements {
            setup_idx: 0,
            placements: vec![bad_pl],
            undo_label: None,
        })
        .unwrap_err();
    assert!(matches!(err, CommandError::NonFiniteCoordinate { .. }));
    assert_eq!(session.undo_len(), undo_before);
}

#[test]
fn arrange_and_align_parts_fail_transactionally_with_zero_undo() {
    let (mut session, cads) = make_part_session();
    let qctx = QueryContext::empty().with_cad_docs(&cads);

    // Negative gap fails with 0 Undo & untouched document
    let err = session
        .execute_with_context(
            ProjectCommand::ArrangeSetupParts {
                setup_idx: 0,
                options: ArrangePartsOptions::linear_x(-5.0, ZGroundMode::Zero),
            },
            &qctx,
        )
        .unwrap_err();
    assert!(matches!(err, CommandError::PlacementFailed { .. }));
    assert_eq!(session.undo_len(), 0);

    // Unknown part selector on AlignSetupParts fails with 0 Undo
    let err = session
        .execute_with_context(
            ProjectCommand::AlignSetupParts {
                setup_idx: 0,
                mode: PartAlignMode::Bottoms,
                part_keys: vec!["no_such_part".to_string()],
                reference_part: None,
            },
            &qctx,
        )
        .unwrap_err();
    assert!(matches!(err, CommandError::PlacementFailed { .. }));
    assert_eq!(session.undo_len(), 0);

    // Happy-path arrange + align + Undo/Redo
    let arr = session
        .execute_with_context(
            ProjectCommand::ArrangeSetupParts {
                setup_idx: 0,
                options: ArrangePartsOptions::linear_x(10.0, ZGroundMode::Zero),
            },
            &qctx,
        )
        .unwrap();
    match arr {
        CommandOutcome::SetupPartsArranged {
            report,
            invalidated_setup_ids,
            ..
        } => {
            assert_eq!(report.arranged_parts.len(), 2);
            assert_eq!(invalidated_setup_ids, vec!["setup_1", "setup_2"]);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(session.undo_len(), 1);

    let aln = session
        .execute_with_context(
            ProjectCommand::AlignSetupParts {
                setup_idx: 0,
                mode: PartAlignMode::CenterY,
                part_keys: vec!["part_a".to_string(), "part_b".to_string()],
                reference_part: Some("part_a".to_string()),
            },
            &qctx,
        )
        .unwrap();
    assert!(matches!(aln, CommandOutcome::SetupPartsAligned { .. }));
    assert_eq!(session.undo_len(), 2);
    assert!(session.undo().is_some());
    assert!(session.redo().is_some());
}

#[test]
fn apply_part_pattern_atomic_mirror_xy_batch_rollback_and_single_undo() {
    let (mut session, cads) = make_part_session();
    let qctx = QueryContext::empty().with_cad_docs(&cads);

    // Empty batch rejected
    let err = session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: 0,
                specs: Vec::new(),
                undo_label: None,
            },
            &qctx,
        )
        .unwrap_err();
    assert!(matches!(err, CommandError::EmptyPatternBatch));
    assert_eq!(session.undo_len(), 0);

    // Partial failure in 3-step batch rolls back completely (0 mutation, 0 Undo!)
    let bad_batch = vec![
        PartPatternSpec::Mirror {
            pattern_id: "mx_1".to_string(),
            source: PartSelector::whole_model("part_a"),
            plane: MirrorPlane::Yz,
            offset_mm: 50.0,
            keep_original: true,
        },
        PartPatternSpec::Mirror {
            pattern_id: "bad_step".to_string(),
            source: PartSelector::whole_model("nonexistent_part"),
            plane: MirrorPlane::Xz,
            offset_mm: 50.0,
            keep_original: true,
        },
    ];
    let err = session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: 0,
                specs: bad_batch,
                undo_label: None,
            },
            &qctx,
        )
        .unwrap_err();
    assert!(matches!(err, CommandError::PatternFailed { .. }));
    assert_eq!(session.undo_len(), 0);
    assert!(session.doc().setups[0].part_patterns.is_empty());

    // Valid 4-quadrant MirrorXY batch succeeds under ONE atomic Undo!
    let src = PartSelector::whole_model("part_a");
    let mirror_xy_batch = vec![
        PartPatternSpec::Mirror {
            pattern_id: "mx_1".to_string(),
            source: src.clone(),
            plane: MirrorPlane::Yz,
            offset_mm: 100.0,
            keep_original: true,
        },
        PartPatternSpec::Mirror {
            pattern_id: "my_1".to_string(),
            source: src.clone(),
            plane: MirrorPlane::Xz,
            offset_mm: 100.0,
            keep_original: true,
        },
        PartPatternSpec::Mirror {
            pattern_id: "mxy_1".to_string(),
            source: src.with_instance("mx_1_mirror_x"),
            plane: MirrorPlane::Xz,
            offset_mm: 100.0,
            keep_original: true,
        },
    ];
    let applied = session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: 0,
                specs: mirror_xy_batch,
                undo_label: Some("4-Quadrant MirrorXY".to_string()),
            },
            &qctx,
        )
        .unwrap();
    match applied {
        CommandOutcome::PartPatternApplied {
            pattern_ids,
            total_generated_instances,
            ..
        } => {
            assert_eq!(pattern_ids, vec!["mx_1", "my_1", "mxy_1"]);
            assert_eq!(total_generated_instances, 3);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(session.undo_len(), 1);
    assert_eq!(session.doc().setups[0].part_patterns.len(), 3);

    // Single Undo rolls back all 3 mirror patterns cleanly
    assert!(session.undo().is_some());
    assert!(session.doc().setups[0].part_patterns.is_empty());
}

#[test]
fn nest_setup_sheet_and_remove_part_pattern_clear_sheet_nest_parity() {
    let (mut session, cads) = make_part_session();
    let qctx = QueryContext::empty().with_cad_docs(&cads);

    // Invalid spec (zero sheet width) fails with 0 Undo
    let bad_spec = SheetNestSpec {
        sheet_width_mm: 0.0,
        sheet_height_mm: 200.0,
        border_margin_mm: 5.0,
        part_spacing_mm: 6.0,
        tool_diameter_mm: None,
        grain_rule: GrainDirectionRule::Orthogonal90,
        allow_mirror: false,
        sync_stock: true,
        quantities: Vec::new(),
    };
    let err = session
        .execute_with_context(
            ProjectCommand::NestSetupSheet {
                setup_idx: 0,
                spec: Box::new(bad_spec),
            },
            &qctx,
        )
        .unwrap_err();
    assert!(matches!(err, CommandError::NestFailed { .. }));
    assert_eq!(session.undo_len(), 0);

    // Valid sheet nest populates placements & setup.sheet_nest
    let good_spec = SheetNestSpec {
        sheet_width_mm: 400.0,
        sheet_height_mm: 300.0,
        border_margin_mm: 5.0,
        part_spacing_mm: 6.0,
        tool_diameter_mm: None,
        grain_rule: GrainDirectionRule::Orthogonal90,
        allow_mirror: false,
        sync_stock: true,
        quantities: Vec::new(),
    };
    let nested = session
        .execute_with_context(
            ProjectCommand::NestSetupSheet {
                setup_idx: 0,
                spec: Box::new(good_spec),
            },
            &qctx,
        )
        .unwrap();
    match nested {
        CommandOutcome::SetupSheetNested { report, .. } => {
            assert_eq!(report.placed_count, 2);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(session.doc().setups[0].sheet_nest.is_some());
    assert_eq!(session.undo_len(), 1);

    // RemovePartPattern with clear_sheet_nest=true clears both nested placements AND setup.sheet_nest
    let cleared = session
        .execute(ProjectCommand::RemovePartPattern {
            setup_idx: 0,
            pattern_id: Some(SHEET_NEST_PATTERN_ID.to_string()),
            clear_sheet_nest: true,
        })
        .unwrap();
    match cleared {
        CommandOutcome::PartPatternRemoved {
            sheet_nest_cleared,
            changed,
            ..
        } => {
            assert!(sheet_nest_cleared);
            assert!(changed);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(session.doc().setups[0].sheet_nest.is_none());

    // Undo restores sheet_nest and placed instances
    assert!(session.undo().is_some());
    assert!(session.doc().setups[0].sheet_nest.is_some());
}

#[test]
fn migrate_legacy_model_pose_migrates_clears_and_undoes_cleanly() {
    let (mut session, _cads) = make_part_session();

    // No-op when no legacy pose exists (0 Undo)
    let noop = session
        .execute(ProjectCommand::MigrateLegacyModelPose {
            setup_idx: 0,
            clear_only: false,
        })
        .unwrap();
    assert!(matches!(
        noop,
        CommandOutcome::LegacyModelPoseMigrated {
            migrated: false,
            ..
        }
    ));
    assert_eq!(session.undo_len(), 0);

    // Set legacy pose on primary part model
    {
        let (mut doc, hist) = session.into_parts();
        doc.models[0].transform.translate_mm = [15.0, -10.0, 5.0];
        doc.models[0].transform.rotate_deg = [0.0, 0.0, 90.0];
        session = ProjectSession::from_parts(doc, hist);
    }

    // Migrate to setup 0
    let mig = session
        .execute(ProjectCommand::MigrateLegacyModelPose {
            setup_idx: 0,
            clear_only: false,
        })
        .unwrap();
    match mig {
        CommandOutcome::LegacyModelPoseMigrated {
            migrated,
            cleared_only,
            invalidated_setup_ids,
            ..
        } => {
            assert!(migrated);
            assert!(!cleared_only);
            assert_eq!(invalidated_setup_ids.len(), 3);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(session.doc().models[0].transform.translate_mm, [0.0; 3]);
    assert_eq!(session.doc().models[0].transform.rotate_deg, [0.0; 3]);
    assert!((session.doc().setups[0].model_transform.translate_mm[0] - 15.0).abs() < 1e-6);
    assert!((session.doc().setups[0].model_transform.rotate_deg[2] - 90.0).abs() < 1e-6);

    // Undo restores legacy pose and setup identity pose; then test clear_only=true
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().models[0].transform.translate_mm,
        [15.0, -10.0, 5.0]
    );
    assert_eq!(
        session.doc().setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );

    let clr = session
        .execute(ProjectCommand::MigrateLegacyModelPose {
            setup_idx: 0,
            clear_only: true,
        })
        .unwrap();
    assert!(matches!(
        clr,
        CommandOutcome::LegacyModelPoseMigrated {
            migrated: true,
            cleared_only: true,
            ..
        }
    ));
    assert_eq!(session.doc().models[0].transform.translate_mm, [0.0; 3]);
    assert_eq!(
        session.doc().setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );
}
