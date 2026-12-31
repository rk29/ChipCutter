#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, RestMachiningMode,
};
use chip_math::ParamLength;

use crate::{
    ProjectDocument, ProjectSession,
    commands::{CommandError as ErrKind, CommandOutcome as Out, ProjectCommand as Cmd},
};

fn keepout_session() -> ProjectSession {
    let mut s = ProjectSession::new(ProjectDocument::new("D3 Keep-Out"));
    s.execute(Cmd::AddSetup {
        name: Some("Unrelated Setup".into()),
        work_offset: None,
        explicit_id: Some("setup_2".into()),
        post_profile: None,
        post_profile_file: None,
    })
    .unwrap();
    let (mut doc, hist) = s.into_parts();
    {
        let mk = |id: &str, rest: RestMachiningMode| {
            let mut op = Operation::new(id, id, OperationKind::Pocket2D);
            op.passes.rest_machining.mode = rest;
            op.runtime_status = OperationStatus::Clean;
            op
        };
        doc.setups[0].operations = vec![
            mk("op_rough", RestMachiningMode::Disabled),
            mk(
                "op_rest",
                RestMachiningMode::FromPrecedingOperations {
                    source_op_ids: vec![],
                },
            ),
        ];
        doc.setups[1].operations = vec![mk("op_other_setup", RestMachiningMode::Disabled)];
    }
    let mut s = ProjectSession::from_parts(doc, hist);
    s.clear_history();
    s
}

#[test]
fn add_update_remove_keepout_scopes_rest_invalidation_and_validates_strictly() {
    let mut s = keepout_session();
    let sel = GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_clamp".into(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    };

    assert_eq!(
        s.execute(Cmd::AddSharedKeepOut {
            id: Some("   ".into()),
            name: None,
            selections: vec![],
            fixture_ids: vec![],
            radial_clearance: None,
            axial_clearance: None,
            suppressed: false,
            insert_at: None,
            link_to_op: None,
        }),
        Err(ErrKind::EmptyId {
            entity: "keep-out region"
        })
    );
    assert_eq!(
        s.execute(Cmd::AddSharedKeepOut {
            id: Some("ko_1".into()),
            name: Some("Clamp".into()),
            selections: vec![],
            fixture_ids: vec![],
            radial_clearance: Some(ParamLength::from_mm(-0.2)),
            axial_clearance: None,
            suppressed: false,
            insert_at: None,
            link_to_op: None,
        }),
        Err(ErrKind::NegativeClearance {
            field: "radial_clearance"
        })
    );
    assert_eq!(s.undo_len(), 0);

    let added = s
        .execute(Cmd::AddSharedKeepOut {
            id: Some("ko_1".into()),
            name: Some("North Clamp".into()),
            selections: vec![sel],
            fixture_ids: vec!["clamp_1".into()],
            radial_clearance: Some(ParamLength::from_mm(1.5)),
            axial_clearance: Some(ParamLength::from_mm(0.8)),
            suppressed: false,
            insert_at: Some(0),
            link_to_op: Some((0, 0)),
        })
        .unwrap();
    assert_eq!(
        added,
        Out::SharedKeepOutAdded {
            region_idx: 0,
            region_id: "ko_1".into(),
            name: "North Clamp".into(),
            linked_op_id: Some("op_rough".into()),
            invalidated_op_ids: vec!["op_rough".into(), "op_rest".into()],
        }
    );
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    assert_eq!(
        s.execute(Cmd::AddSharedKeepOut {
            id: Some("ko_1".into()),
            name: None,
            selections: vec![],
            fixture_ids: vec![],
            radial_clearance: None,
            axial_clearance: None,
            suppressed: false,
            insert_at: None,
            link_to_op: None,
        }),
        Err(ErrKind::DuplicateId {
            entity: "keep-out region",
            id: "ko_1".into(),
        })
    );

    for s_idx in 0..s.doc().setups.len() {
        for o_idx in 0..s.doc().setups[s_idx].operations.len() {
            s.set_operation_runtime_status(s_idx, o_idx, OperationStatus::Clean);
        }
    }
    let undo_before = s.undo_len();
    assert_eq!(
        s.execute(Cmd::UpdateSharedKeepOut {
            region_id: "ko_1".into(),
            name: Some("North Clamp".into()),
            selections: None,
            fixture_ids: None,
            radial_clearance: None,
            axial_clearance: None,
            suppressed: Some(false),
        })
        .unwrap(),
        Out::SharedKeepOutUpdated {
            region_id: "ko_1".into(),
            changed: false,
            invalidated_op_ids: vec![],
        }
    );
    assert_eq!(s.undo_len(), undo_before);

    let upd = s
        .execute(Cmd::UpdateSharedKeepOut {
            region_id: "ko_1".into(),
            name: None,
            selections: None,
            fixture_ids: None,
            radial_clearance: Some(None),
            axial_clearance: None,
            suppressed: Some(true),
        })
        .unwrap();
    assert_eq!(
        upd,
        Out::SharedKeepOutUpdated {
            region_id: "ko_1".into(),
            changed: true,
            invalidated_op_ids: vec!["op_rough".into(), "op_rest".into()],
        }
    );
    assert_eq!(s.doc().avoid_regions[0].radial_clearance, None);
    assert!(s.doc().avoid_regions[0].suppressed);
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    for s_idx in 0..s.doc().setups.len() {
        for o_idx in 0..s.doc().setups[s_idx].operations.len() {
            s.set_operation_runtime_status(s_idx, o_idx, OperationStatus::Clean);
        }
    }
    let rem = s
        .execute(Cmd::RemoveSharedKeepOut {
            region_id: "ko_1".into(),
        })
        .unwrap();
    assert_eq!(
        rem,
        Out::SharedKeepOutRemoved {
            removed_id: "ko_1".into(),
            removed_name: "North Clamp".into(),
            remaining_regions: 0,
            invalidated_op_ids: vec!["op_rough".into(), "op_rest".into()],
        }
    );
    assert!(
        s.doc().setups[0].operations[0]
            .avoid
            .shared_region_ids
            .is_empty()
    );
    assert_eq!(
        s.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert!(s.undo().is_some());
    assert_eq!(s.doc().avoid_regions.len(), 1);
}

#[test]
fn reorder_link_batch_promote_and_detach_keepout_commands() {
    let mut s = keepout_session();
    s.execute(Cmd::AddSharedKeepOut {
        id: Some("ko_a".into()),
        name: Some("A".into()),
        selections: vec![],
        fixture_ids: vec!["f1".into()],
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.2)),
        suppressed: false,
        insert_at: None,
        link_to_op: None,
    })
    .unwrap();
    s.execute(Cmd::AddSharedKeepOut {
        id: Some("ko_b".into()),
        name: Some("B".into()),
        selections: vec![],
        fixture_ids: vec![],
        radial_clearance: None,
        axial_clearance: None,
        suppressed: false,
        insert_at: None,
        link_to_op: None,
    })
    .unwrap();
    s.clear_history();

    assert_eq!(
        s.execute(Cmd::ReorderSharedKeepOut {
            from_idx: 0,
            to_slot: 1,
        })
        .unwrap(),
        Out::SharedKeepOutReordered {
            from_idx: 0,
            to_idx: 0,
            changed: false,
        }
    );
    assert_eq!(s.undo_len(), 0);
    assert_eq!(
        s.execute(Cmd::ReorderSharedKeepOut {
            from_idx: 0,
            to_slot: 2,
        })
        .unwrap(),
        Out::SharedKeepOutReordered {
            from_idx: 0,
            to_idx: 1,
            changed: true,
        }
    );
    assert_eq!(s.doc().avoid_regions[0].id, "ko_b");

    assert_eq!(
        s.execute(Cmd::DetachSharedKeepOutToLocal {
            setup_idx: 0,
            op_idx: 0,
            region_id: "ko_a".into(),
        }),
        Err(ErrKind::KeepOutNotLinked {
            setup_idx: 0,
            op_idx: 0,
            region_id: "ko_a".into(),
        })
    );
    let link = s
        .execute(Cmd::SetOperationKeepOutLink {
            setup_idx: 0,
            op_idx: 0,
            region_id: "ko_a".into(),
            linked: true,
        })
        .unwrap();
    assert!(matches!(
        link,
        Out::OperationKeepOutLinkUpdated {
            changed: true,
            ref invalidated_op_ids,
            ..
        } if invalidated_op_ids == &["op_rough", "op_rest"]
    ));
    let undo_before = s.undo_len();
    assert!(matches!(
        s.execute(Cmd::SetOperationKeepOutLink {
            setup_idx: 0,
            op_idx: 0,
            region_id: "ko_a".into(),
            linked: true,
        })
        .unwrap(),
        Out::OperationKeepOutLinkUpdated { changed: false, .. }
    ));
    assert_eq!(s.undo_len(), undo_before);

    s.execute(Cmd::DetachSharedKeepOutToLocal {
        setup_idx: 0,
        op_idx: 0,
        region_id: "ko_a".into(),
    })
    .unwrap();
    assert!(s.doc().avoid_region("ko_a").is_some());
    assert_eq!(
        s.doc().setups[0].operations[0].avoid.fixture_ids,
        vec!["f1"]
    );
    assert!(
        (s.doc().setups[0].operations[0]
            .avoid
            .radial_clearance
            .value_mm
            - 2.0)
            .abs()
            < 1e-9
    );

    let promoted = s
        .execute(Cmd::PromoteLocalKeepOutToShared {
            setup_idx: 0,
            op_idx: 0,
            name: Some("Promoted Clamp".into()),
        })
        .unwrap();
    let promoted_id = match promoted {
        Out::LocalKeepOutPromotedToShared { region_id, .. } => region_id,
        other => panic!("unexpected: {other:?}"),
    };
    assert!(s.doc().setups[0].operations[0].avoid.fixture_ids.is_empty());
    assert!(
        s.doc().setups[0].operations[0]
            .avoid
            .shared_region_ids
            .contains(&promoted_id)
    );
    assert_eq!(
        s.execute(Cmd::PromoteLocalKeepOutToShared {
            setup_idx: 0,
            op_idx: 0,
            name: None,
        }),
        Err(ErrKind::EmptyLocalKeepOut {
            setup_idx: 0,
            op_idx: 0,
        })
    );

    assert!(matches!(
        s.execute(Cmd::SetSetupKeepOutForAllOps {
            setup_idx: 0,
            region_id: None,
            linked: false,
            avoid_all_fixtures: None,
        }),
        Err(ErrKind::InvalidKeepOutBatch { .. })
    ));
    let batch = s
        .execute(Cmd::SetSetupKeepOutForAllOps {
            setup_idx: 0,
            region_id: Some("ko_b".into()),
            linked: true,
            avoid_all_fixtures: Some(true),
        })
        .unwrap();
    assert_eq!(
        batch,
        Out::SetupKeepOutAppliedToAllOps {
            setup_idx: 0,
            setup_id: "setup_1".into(),
            region_id: Some("ko_b".into()),
            linked: true,
            avoid_all_fixtures: Some(true),
            changed_op_count: 2,
            invalidated_op_ids: vec!["op_rough".into(), "op_rest".into()],
        }
    );
    assert!(
        s.doc().setups[0]
            .operations
            .iter()
            .all(|o| o.avoid.avoid_all_fixtures
                && o.avoid.shared_region_ids.contains(&"ko_b".into()))
    );
}
