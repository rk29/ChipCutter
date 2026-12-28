//! Comprehensive unit and TOML serde round-trip tests for all 13 D6 2D sketch, typography,
//! vector import, and sketch layer transform commands (`commands/sketches.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, RestMachiningMode, Setup,
    WorkOffsetSlot,
};
use chip_math::{Aabb3, DVec2, DVec3, ParamLength};
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, CustomFontMap, FaceSketchOriginMode, SketchAnchor, SketchEntity,
    SketchEntityEntry, SketchFaceBinding, SketchFontSource, SketchLayer, SketchTextSpec,
    SketchTransform2D,
};
use serde::{Deserialize, Serialize};

use crate::{
    ProjectDocument, ProjectSession, QueryContext,
    commands::{
        CommandError as ErrKind, CommandOutcome as Out, ProjectCommand as Cmd, SketchEntityInsert,
    },
};

fn circle_entry(id: &str, name: &str, cx: f64, cy: f64, dia: f64) -> SketchEntityEntry {
    SketchEntityEntry {
        id: id.to_string(),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(cx),
            ParamLength::from_mm(cy),
            ParamLength::from_mm(dia),
        ),
    }
}

/// Builds a 3-setup project with a sketch `sk_1` (containing `c1` at `(10, 20)` D=12mm):
/// - Setup 1 (`setup_1`):
///   - `op_pocket`: Pocket2D referencing `sk_1` (`Clean`)
///   - `op_rest`: Pocket2D Rest Machining from preceding (`Clean`)
/// - Setup 2 (`setup_2`, carryover from `setup_1`):
///   - `op_carry`: Facing (`Clean`)
/// - Setup 3 (`setup_3`, unrelated):
///   - `op_unrelated`: Facing (`Clean`)
fn rich_sketch_session() -> ProjectSession {
    let mut doc = ProjectDocument::new("D6 Sketch Project");
    let mut sk = SketchLayer::new("sk_1", "Primary Sketch", "setup_1");
    sk.entities
        .push(circle_entry("c1", "Hole 1", 10.0, 20.0, 12.0));
    sk.rebuild_regions(None);
    doc.sketches.push(sk);

    let mut op_pocket = Operation::new("op_pocket", "Pocket Sketch", OperationKind::Pocket2D);
    op_pocket
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_1".into(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_pocket.runtime_status = OperationStatus::Clean;

    let mut op_rest = Operation::new("op_rest", "Rest Sketch", OperationKind::Pocket2D);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec![],
    };
    op_rest.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op_pocket, op_rest];

    let mut setup2 = Setup::new("setup_2", "Setup 2 Flip", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".into());
    let mut op_carry = Operation::new("op_carry", "Flip Face", OperationKind::Facing);
    op_carry.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op_carry);
    doc.setups.push(setup2);

    let mut setup3 = Setup::new("setup_3", "Setup 3 Unrelated", WorkOffsetSlot::G56);
    let mut op_unrelated = Operation::new("op_unrelated", "Unrelated", OperationKind::Facing);
    op_unrelated.runtime_status = OperationStatus::Clean;
    setup3.operations.push(op_unrelated);
    doc.setups.push(setup3);

    ProjectSession::new(doc)
}

#[test]
fn all_thirteen_d6_commands_toml_serde_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct CW {
        cmd: Cmd,
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct OW {
        out: Out,
    }

    let mut sk = SketchLayer::new("sk_new", "New Sketch", "setup_1");
    sk.entities
        .push(circle_entry("c_a", "Circle A", 0.0, 0.0, 10.0));

    let face_anchor = SketchAnchor::PlanarFace {
        setup_id: "setup_1".into(),
        face_binding: SketchFaceBinding {
            body_id: 0,
            last_face_index: 2,
            normal_world: DVec3::Z,
            centroid_world_mm: DVec3::new(0.0, 0.0, 10.0),
            area_mm2: 100.0,
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)),
        },
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    };

    let cmds = vec![
        Cmd::AddSketch {
            sketch: Box::new(sk),
            initial_transform: Some(SketchTransform2D::uniform_scale(1.5)),
            undo_label: Some("Import Scaled".into()),
        },
        Cmd::UpdateSketchMetadata {
            sketch_idx: 0,
            name: Some("Updated Sketch".into()),
            visible: Some(false),
            cut_depth_default: Some(ParamLength::from_mm(4.0)),
            anchor: Some(face_anchor),
            undo_label: Some("Rebind Sketch".into()),
            undo_coalesce_key: Some("sk_meta_0".into()),
        },
        Cmd::DuplicateSketch { sketch_idx: 0 },
        Cmd::RemoveSketch { sketch_idx: 0 },
        Cmd::ReorderSketch {
            from_idx: 0,
            to_slot: 2,
        },
        Cmd::AddSketchEntity {
            sketch_idx: 0,
            entity: SketchEntityInsert::Entry {
                entry: Box::new(circle_entry("c_2", "Circle 2", 5.0, 5.0, 8.0)),
            },
            undo_label: Some("Add Circle".into()),
        },
        Cmd::AddSketchEntity {
            sketch_idx: 0,
            entity: SketchEntityInsert::Preset {
                spec: 0,
                sub_layer: Some("POCKETS".into()),
            },
            undo_label: None,
        },
        Cmd::UpdateSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
            id: Some("c_renamed".into()),
            name: Some("Renamed Circle".into()),
            sub_layer: Some(Some("CONTOURS".into())),
            is_construction: Some(true),
            entity: Some(Box::new(SketchEntity::new_circle(
                ParamLength::from_mm(2.0),
                ParamLength::from_mm(3.0),
                ParamLength::from_mm(9.0),
            ))),
            undo_label: Some("Edit Circle".into()),
            undo_coalesce_key: Some("sk_ent_0_0".into()),
        },
        Cmd::MoveSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
            dx: 4.5,
            dy: -2.25,
            undo_label: Some("Nudge".into()),
            undo_coalesce_key: Some("nudge_0".into()),
        },
        Cmd::DuplicateSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
        },
        Cmd::RemoveSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
        },
        Cmd::ReorderSketchEntity {
            sketch_idx: 0,
            from_idx: 0,
            to_slot: 2,
        },
        Cmd::TransformSketchLayer {
            sketch_idx: 0,
            transform: SketchTransform2D::uniform_scale(2.0).with_translate_mm(10.0, 0.0),
            undo_label: Some("Scale Layer".into()),
        },
        Cmd::RebuildSketches {
            sketch_idx: None,
            undo_label: Some("Rebuild All".into()),
        },
    ];

    for cmd in &cmds {
        let encoded = toml::to_string(&CW { cmd: cmd.clone() }).unwrap();
        let decoded: CW = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.cmd, *cmd);
    }

    // Representative CommandOutcome TOML roundtrip
    let mut s = rich_sketch_session();
    let out = s
        .execute(Cmd::TransformSketchLayer {
            sketch_idx: 0,
            transform: SketchTransform2D::uniform_scale(1.5),
            undo_label: None,
        })
        .unwrap();
    let encoded_out = toml::to_string(&OW { out: out.clone() }).unwrap();
    assert_eq!(toml::from_str::<OW>(&encoded_out).unwrap().out, out);
}

#[test]
fn add_sketch_collision_free_id_after_deletion_and_initial_transform_validation() {
    let mut s = ProjectSession::new(ProjectDocument::new("Sketch IDs"));

    // Add two sketches -> sketch_1, sketch_2
    let mut sk1 = SketchLayer::new("", "First", "setup_1");
    sk1.entities.push(circle_entry("", "C1", 0.0, 0.0, 10.0));
    let o1 = s
        .execute(Cmd::AddSketch {
            sketch: Box::new(sk1),
            initial_transform: None,
            undo_label: None,
        })
        .unwrap();
    let id1 = match o1 {
        Out::SketchAdded { sketch_id, .. } => sketch_id,
        other => panic!("unexpected {other:?}"),
    };
    let o2 = s
        .execute(Cmd::AddSketch {
            sketch: Box::new(SketchLayer::new("", "Second", "setup_1")),
            initial_transform: None,
            undo_label: None,
        })
        .unwrap();
    let id2 = match o2 {
        Out::SketchAdded { sketch_id, .. } => sketch_id,
        other => panic!("unexpected {other:?}"),
    };
    assert_ne!(id1, id2);

    // Delete sketch 0 -> remaining sketch has id2 (`sketch_2`); adding another must NOT collide!
    s.execute(Cmd::RemoveSketch { sketch_idx: 0 }).unwrap();
    let o3 = s
        .execute(Cmd::AddSketch {
            sketch: Box::new(SketchLayer::new("", "Third", "setup_1")),
            initial_transform: None,
            undo_label: None,
        })
        .unwrap();
    let id3 = match o3 {
        Out::SketchAdded { sketch_id, .. } => sketch_id,
        other => panic!("unexpected {other:?}"),
    };
    assert_ne!(id3, id2);
    assert_eq!(s.doc().sketches.len(), 2);

    // Reject blank name, duplicate explicit ID, and zero-scale initial_transform with zero Undo
    let undo_before = s.undo_len();
    assert_eq!(
        s.execute(Cmd::AddSketch {
            sketch: Box::new(SketchLayer::new("", "   ", "setup_1")),
            initial_transform: None,
            undo_label: None,
        }),
        Err(ErrKind::EmptyName { entity: "sketch" })
    );
    assert_eq!(
        s.execute(Cmd::AddSketch {
            sketch: Box::new(SketchLayer::new(id2.clone(), "Dup", "setup_1")),
            initial_transform: None,
            undo_label: None,
        }),
        Err(ErrKind::DuplicateId {
            entity: "sketch",
            id: id2
        })
    );
    let mut scaled_sk = SketchLayer::new("", "Vector Import", "setup_1");
    scaled_sk
        .entities
        .push(circle_entry("vc1", "Circle", 0.0, 0.0, 20.0));
    assert!(matches!(
        s.execute(Cmd::AddSketch {
            sketch: Box::new(scaled_sk.clone()),
            initial_transform: Some(SketchTransform2D::uniform_scale(0.0)),
            undo_label: None,
        }),
        Err(ErrKind::InvalidSketchTransform { .. })
    ));
    assert_eq!(s.undo_len(), undo_before);

    // Valid initial_transform scales circle diameter 20 -> 30mm and returns exact bounds_mm
    let added = s
        .execute(Cmd::AddSketch {
            sketch: Box::new(scaled_sk),
            initial_transform: Some(SketchTransform2D::uniform_scale(1.5)),
            undo_label: None,
        })
        .unwrap();
    match added {
        Out::SketchAdded {
            region_count,
            bounds_mm,
            ..
        } => {
            assert_eq!(region_count, 1);
            let b = bounds_mm.expect("bounds");
            assert!(((b[2] - b[0]) - 30.0).abs() < 1e-4);
            assert!(((b[3] - b[1]) - 30.0).abs() < 1e-4);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn update_sketch_metadata_visibility_undo_preserves_clean_ops_while_face_rebind_dirties() {
    let mut s = rich_sketch_session();

    // Hiding sketch records Undo and leaves clean dependent operations Clean
    let vis = s
        .execute(Cmd::UpdateSketchMetadata {
            sketch_idx: 0,
            name: None,
            visible: Some(false),
            cut_depth_default: None,
            anchor: None,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    assert_eq!(
        vis,
        Out::SketchMetadataUpdated {
            sketch_idx: 0,
            sketch_id: "sk_1".into(),
            changed: true,
            invalidated_setup_ids: vec![],
            invalidated_op_ids: vec![],
        }
    );
    assert!(!s.doc().sketches[0].visible);
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(s.undo_len(), 1);

    // Undo restores visibility
    assert!(s.undo().is_some());
    assert!(s.doc().sketches[0].visible);

    // Rebinding anchor to a 3D planar face dirties dependent op + Rest + carryover setup
    let face_anchor = SketchAnchor::PlanarFace {
        setup_id: "setup_1".into(),
        face_binding: SketchFaceBinding {
            body_id: 0,
            last_face_index: 4,
            normal_world: DVec3::Z,
            centroid_world_mm: DVec3::new(0.0, 0.0, 25.0),
            area_mm2: 400.0,
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(20.0, 20.0, 25.0)),
        },
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    };
    let rebind = s
        .execute(Cmd::UpdateSketchMetadata {
            sketch_idx: 0,
            name: None,
            visible: None,
            cut_depth_default: None,
            anchor: Some(face_anchor.clone()),
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    match rebind {
        Out::SketchMetadataUpdated {
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert!(changed);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_pocket".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
            assert!(!invalidated_op_ids.contains(&"op_unrelated".to_string()));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(s.doc().sketches[0].anchor, face_anchor);
    assert_eq!(
        s.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn add_sketch_entity_uses_custom_fonts_from_query_context_and_rejects_duplicate_ids() {
    let mut s = rich_sketch_session();
    let mut custom_fonts = CustomFontMap::new();
    custom_fonts.insert(
        "fonts/brand_custom.ttf".to_string(),
        Arc::new(BUILTIN_DEJAVU_SANS_BOLD_TTF.to_vec()),
    );
    let qctx = QueryContext::empty().with_custom_fonts(&custom_fonts);

    // Reject duplicate explicit entity ID
    assert_eq!(
        s.execute_with_context(
            Cmd::AddSketchEntity {
                sketch_idx: 0,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(circle_entry("c1", "Dup", 0.0, 0.0, 5.0)),
                },
                undo_label: None,
            },
            &qctx,
        ),
        Err(ErrKind::DuplicateId {
            entity: "sketch entity",
            id: "c1".into(),
        })
    );
    assert_eq!(s.undo_len(), 0);

    // Insert CustomFile TrueType text -> custom font MUST build closed outline lettering regions!
    let text_spec = SketchTextSpec {
        content: "CNC".to_string(),
        font: SketchFontSource::CustomFile {
            path: "fonts/brand_custom.ttf".to_string(),
            sha256: String::new(),
            face_index: 0,
        },
        cap_height: ParamLength::from_mm(16.0),
        ..SketchTextSpec::default()
    };
    let added = s
        .execute_with_context(
            Cmd::AddSketchEntity {
                sketch_idx: 0,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(SketchEntityEntry {
                        id: String::new(),
                        name: "Brand Title".into(),
                        sub_layer: None,
                        is_construction: false,
                        entity: SketchEntity::Text(text_spec),
                    }),
                },
                undo_label: None,
            },
            &qctx,
        )
        .unwrap();
    match added {
        Out::SketchEntityAdded {
            region_count,
            invalidated_op_ids,
            ..
        } => {
            // 1 existing circle region + 3 letters ("C", "N", "C") = 4 closed regions!
            assert!(
                region_count >= 4,
                "custom TTF font via QueryContext must build lettering regions (got {region_count})"
            );
            assert!(invalidated_op_ids.contains(&"op_pocket".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
        }
        other => panic!("unexpected {other:?}"),
    }

    // Preset insertion also works cleanly with collision-free ID
    let preset_out = s
        .execute_with_context(
            Cmd::AddSketchEntity {
                sketch_idx: 0,
                entity: SketchEntityInsert::Preset {
                    spec: 0,
                    sub_layer: Some("FRAME".into()),
                },
                undo_label: None,
            },
            &qctx,
        )
        .unwrap();
    assert!(matches!(preset_out, Out::SketchEntityAdded { .. }));
}

#[test]
fn move_sketch_entity_normalizes_legacy_circle_center_xy_rejects_non_finite_and_dirties() {
    let mut s = rich_sketch_session();
    // Simulate legacy M7 Circle using `center_xy: Some(...)` while `center_x/center_y == 0`
    {
        let (mut doc, hist) = s.into_parts();
        doc.sketches[0].entities[0].entity = SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: Some(DVec2::new(10.0, 20.0)),
            diameter: ParamLength::from_mm(12.0),
        };
        s = ProjectSession::from_parts(doc, hist);
    }

    // Non-finite offset rejected with zero mutation / zero Undo
    assert_eq!(
        s.execute(Cmd::MoveSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
            dx: f64::NAN,
            dy: 5.0,
            undo_label: None,
            undo_coalesce_key: None,
        }),
        Err(ErrKind::NonFiniteCoordinate { field: "dx" })
    );
    assert_eq!(s.undo_len(), 0);

    // Zero offset is a zero-Undo no-op
    let noop = s
        .execute(Cmd::MoveSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
            dx: 0.0,
            dy: 0.0,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    assert!(matches!(
        noop,
        Out::SketchEntityMoved { changed: false, .. }
    ));
    assert_eq!(s.undo_len(), 0);

    // Move by (6.5, -4.25) normalizes legacy center_xy -> (16.5, 15.75) and dirties ops + Rest + carryover
    let moved = s
        .execute(Cmd::MoveSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
            dx: 6.5,
            dy: -4.25,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    match moved {
        Out::SketchEntityMoved {
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert!(changed);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_pocket".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
            assert!(!invalidated_op_ids.contains(&"op_unrelated".to_string()));
        }
        other => panic!("unexpected {other:?}"),
    }

    match &s.doc().sketches[0].entities[0].entity {
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            ..
        } => {
            assert!(center_xy.is_none(), "legacy center_xy must be normalized");
            assert!((center_x.value_mm - 16.5).abs() < 1e-9);
            assert!((center_y.value_mm - 15.75).abs() < 1e-9);
        }
        other => panic!("expected circle, got {other:?}"),
    }
    assert_eq!(
        s.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn transform_sketch_layer_atomic_scale_translate_zero_scale_rejection_and_undo() {
    let mut s = rich_sketch_session();
    s.execute(Cmd::AddSketchEntity {
        sketch_idx: 0,
        entity: SketchEntityInsert::Entry {
            entry: Box::new(circle_entry("c2", "Hole 2", 30.0, 20.0, 12.0)),
        },
        undo_label: None,
    })
    .unwrap();
    // Mark ops Clean again to verify transform dirtying cleanly
    for s_idx in 0..s.doc().setups.len() {
        for o_idx in 0..s.doc().setups[s_idx].operations.len() {
            s.set_operation_runtime_status(s_idx, o_idx, OperationStatus::Clean);
        }
    }
    s.clear_history();

    // Zero scale rejected before mutating or recording Undo
    assert!(matches!(
        s.execute(Cmd::TransformSketchLayer {
            sketch_idx: 0,
            transform: SketchTransform2D::uniform_scale(0.0),
            undo_label: None,
        }),
        Err(ErrKind::InvalidSketchTransform { .. })
    ));
    assert_eq!(s.undo_len(), 0);
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Scale by 1.5 around group center (20, 20) and translate +10 in X:
    // Old centers: (10, 20) & (30, 20), spacing = 20 -> scaled spacing = 30, new centroid = (30, 20)
    // New centers: (15, 20) & (45, 20)
    let out = s
        .execute(Cmd::TransformSketchLayer {
            sketch_idx: 0,
            transform: SketchTransform2D::uniform_scale(1.5).with_translate_mm(10.0, 0.0),
            undo_label: None,
        })
        .unwrap();
    match out {
        Out::SketchLayerTransformed {
            entity_count,
            region_count,
            bounds_mm,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert_eq!(entity_count, 2);
            assert_eq!(region_count, 2);
            // Diameter 12 * 1.5 = 18 (radius 9); min_x = 15 - 9 = 6, max_x = 45 + 9 = 54
            assert!((bounds_mm[0] - 6.0).abs() < 1e-4);
            assert!((bounds_mm[2] - 54.0).abs() < 1e-4);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_pocket".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
        }
        other => panic!("unexpected {other:?}"),
    }

    let c1 = s.doc().sketches[0].entities[0]
        .entity
        .circle_center_mm()
        .unwrap();
    let c2 = s.doc().sketches[0].entities[1]
        .entity
        .circle_center_mm()
        .unwrap();
    assert!(((c2.x - c1.x) - 30.0).abs() < 1e-6);
    assert!((0.5 * (c1.x + c2.x) - 30.0).abs() < 1e-6);

    // Undo restores original spacing (20mm) and centroid (20mm)
    assert!(s.undo().is_some());
    let u1 = s.doc().sketches[0].entities[0]
        .entity
        .circle_center_mm()
        .unwrap();
    let u2 = s.doc().sketches[0].entities[1]
        .entity
        .circle_center_mm()
        .unwrap();
    assert!(((u2.x - u1.x) - 20.0).abs() < 1e-6);
    assert!((0.5 * (u1.x + u2.x) - 20.0).abs() < 1e-6);
}

#[test]
fn update_duplicate_reorder_remove_entity_and_rebuild_sketches_none_dirtying() {
    let mut s = rich_sketch_session();

    // Pure entity rename preserves Clean ops and coalesces Undo
    let r1 = s
        .execute(Cmd::UpdateSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
            id: None,
            name: Some("Hole A".into()),
            sub_layer: None,
            is_construction: None,
            entity: None,
            undo_label: Some("Rename Entity".into()),
            undo_coalesce_key: Some("ent_name_0".into()),
        })
        .unwrap();
    assert!(matches!(
        r1,
        Out::SketchEntityUpdated {
            changed: true,
            ref invalidated_op_ids,
            ..
        } if invalidated_op_ids.is_empty()
    ));
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    s.execute(Cmd::UpdateSketchEntity {
        sketch_idx: 0,
        entity_idx: 0,
        id: None,
        name: Some("Hole B".into()),
        sub_layer: None,
        is_construction: None,
        entity: None,
        undo_label: Some("Rename Entity".into()),
        undo_coalesce_key: Some("ent_name_0".into()),
    })
    .unwrap();
    assert_eq!(s.undo_len(), 1);

    // Setting is_construction=true drops region and dirties dependent + Rest + carryover ops
    let constr = s
        .execute(Cmd::UpdateSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
            id: None,
            name: None,
            sub_layer: Some(Some("GUIDE".into())),
            is_construction: Some(true),
            entity: None,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    assert!(matches!(
        constr,
        Out::SketchEntityUpdated {
            changed: true,
            region_count: 0,
            ..
        }
    ));
    assert_eq!(
        s.doc().sketches[0].entities[0].sub_layer.as_deref(),
        Some("GUIDE")
    );
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Clear sub_layer back to None and restore is_construction=false
    s.execute(Cmd::UpdateSketchEntity {
        sketch_idx: 0,
        entity_idx: 0,
        id: None,
        name: None,
        sub_layer: Some(None),
        is_construction: Some(false),
        entity: None,
        undo_label: None,
        undo_coalesce_key: None,
    })
    .unwrap();
    assert_eq!(s.doc().sketches[0].entities[0].sub_layer, None);
    assert_eq!(s.doc().sketches[0].regions.len(), 1);

    // Duplicate + Reorder + Remove entity
    let dup = s
        .execute(Cmd::DuplicateSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
        })
        .unwrap();
    assert!(matches!(
        dup,
        Out::SketchEntityDuplicated {
            source_idx: 0,
            new_idx: 1,
            ..
        }
    ));
    let reord = s
        .execute(Cmd::ReorderSketchEntity {
            sketch_idx: 0,
            from_idx: 1,
            to_slot: 0,
        })
        .unwrap();
    assert!(matches!(
        reord,
        Out::SketchEntityReordered {
            from_idx: 1,
            to_idx: 0,
            changed: true,
            ..
        }
    ));
    let rem = s
        .execute(Cmd::RemoveSketchEntity {
            sketch_idx: 0,
            entity_idx: 0,
        })
        .unwrap();
    assert!(matches!(
        rem,
        Out::SketchEntityRemoved {
            remaining_entities: 1,
            ..
        }
    ));

    // DuplicateSketch + ReorderSketch
    let dsk = s.execute(Cmd::DuplicateSketch { sketch_idx: 0 }).unwrap();
    assert!(matches!(
        dsk,
        Out::SketchDuplicated {
            source_idx: 0,
            new_idx: 1,
            ..
        }
    ));
    let rsk = s
        .execute(Cmd::ReorderSketch {
            from_idx: 1,
            to_slot: 0,
        })
        .unwrap();
    assert!(matches!(
        rsk,
        Out::SketchReordered {
            from_idx: 1,
            to_idx: 0,
            changed: true
        }
    ));

    // RebuildSketches(None) marks dependent ops + Rest + carryover dirty across all sketches!
    let mut s2 = rich_sketch_session();
    assert_eq!(
        s2.execute(Cmd::RebuildSketches {
            sketch_idx: Some(99),
            undo_label: None,
        }),
        Err(ErrKind::SketchOutOfRange {
            sketch_idx: 99,
            sketch_count: 1
        })
    );
    assert_eq!(s2.undo_len(), 0);

    let rebuilt = s2
        .execute(Cmd::RebuildSketches {
            sketch_idx: None,
            undo_label: None,
        })
        .unwrap();
    match rebuilt {
        Out::SketchesRebuilt {
            rebuilt_sketch_ids,
            total_entity_count,
            total_region_count,
            invalidated_setup_ids,
            invalidated_op_ids,
        } => {
            assert_eq!(rebuilt_sketch_ids, vec!["sk_1".to_string()]);
            assert_eq!(total_entity_count, 1);
            assert_eq!(total_region_count, 1);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_pocket".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
            assert!(!invalidated_op_ids.contains(&"op_unrelated".to_string()));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(
        s2.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s2.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s2.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s2.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );
}
