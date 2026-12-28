#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    GeometrySelectionItem, MachinabilityFix, ManualTabAnchor, Operation, OperationKind,
    OperationStatus, RestMachiningMode, TabPlacementMode,
};
use chip_math::{DVec3, ParamLength};
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, BRASS_C360_ID, CutterGeometry, ProjectMaterialSelection, Tool, ToolId,
    ToolLibrary, default_starter_tool_library,
};

use crate::{
    ProjectDocument, ProjectSession,
    commands::{
        CommandError as ErrKind, CommandOutcome as Out, ProjectCommand as Cmd, SelectionEditMode,
        SelectionTarget,
    },
};

fn starter_flat() -> Tool {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .unwrap()
}

fn starter_drill() -> Tool {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .unwrap()
}

fn d2_session() -> ProjectSession {
    let mut doc = ProjectDocument::new("D2 Op Config");
    let flat = starter_flat();
    doc.ensure_tool_embedded(&flat);

    let mut op_dirty_unrelated =
        Operation::new("op_unrelated_dirty", "Face", OperationKind::Facing);
    op_dirty_unrelated.tool_id = Some(flat.id.clone());
    op_dirty_unrelated.runtime_status = OperationStatus::Dirty;

    let mut op_clean_unrelated =
        Operation::new("op_unrelated_clean", "Clean", OperationKind::Facing);
    op_clean_unrelated.tool_id = Some(flat.id.clone());
    op_clean_unrelated.runtime_status = OperationStatus::Clean;

    let mut op_target = Operation::new("op_contour", "Contour", OperationKind::Contour2D);
    op_target.tool_id = Some(flat.id.clone());
    op_target.runtime_status = OperationStatus::Clean;

    let mut op_rest = Operation::new("op_rest", "Rest", OperationKind::Pocket2D);
    op_rest.tool_id = Some(flat.id.clone());
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec!["op_contour".into()],
    };
    op_rest.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op_dirty_unrelated, op_clean_unrelated, op_target, op_rest];
    ProjectSession::new(doc)
}

#[test]
fn update_operation_config_preserves_unrelated_op_statuses_and_validates_strictly() {
    let mut s = d2_session();
    let mut bad = s.doc().setups[0].operations[2].clone();
    bad.name = "   ".into();
    assert_eq!(
        s.execute(Cmd::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 2,
            operation: Box::new(bad),
            undo_label: None,
            embed_tools: vec![],
        }),
        Err(ErrKind::EmptyName {
            entity: "operation"
        })
    );

    let mut bad_feed = s.doc().setups[0].operations[2].clone();
    bad_feed.feed_overrides.cutting_feed_mm_min = Some(f64::NAN);
    assert!(matches!(
        s.execute(Cmd::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 2,
            operation: Box::new(bad_feed),
            undo_label: None,
            embed_tools: vec![],
        }),
        Err(ErrKind::InvalidFeedOverride {
            field: "feed_overrides.cutting_feed_mm_min",
            ..
        })
    ));

    let mut dup_id = s.doc().setups[0].operations[2].clone();
    dup_id.id = "op_rest".into();
    assert_eq!(
        s.execute(Cmd::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 2,
            operation: Box::new(dup_id),
            undo_label: None,
            embed_tools: vec![],
        }),
        Err(ErrKind::DuplicateId {
            entity: "operation",
            id: "op_rest".into(),
        })
    );
    assert_eq!(s.undo_len(), 0);

    let mut same = s.doc().setups[0].operations[2].clone();
    same.runtime_status = OperationStatus::Dirty;
    assert_eq!(
        s.execute(Cmd::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 2,
            operation: Box::new(same),
            undo_label: None,
            embed_tools: vec![],
        })
        .unwrap(),
        Out::OperationConfigUpdated {
            setup_idx: 0,
            op_idx: 2,
            op_id: "op_contour".into(),
            changed: false,
            invalidated_op_ids: vec![],
        }
    );
    assert_eq!(s.undo_len(), 0);

    let mut edited = s.doc().setups[0].operations[2].clone();
    edited.passes.max_stepdown = ParamLength::from_mm(1.5);
    let out = s
        .execute(Cmd::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 2,
            operation: Box::new(edited),
            undo_label: Some("Edit Stepdown".into()),
            embed_tools: vec![],
        })
        .unwrap();
    assert_eq!(
        out,
        Out::OperationConfigUpdated {
            setup_idx: 0,
            op_idx: 2,
            op_id: "op_contour".into(),
            changed: true,
            invalidated_op_ids: vec!["op_contour".into(), "op_rest".into()],
        }
    );
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        s.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[0].operations[3].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(s.peek_undo_label(), Some("Edit Stepdown"));
}

#[test]
fn assign_tool_enforces_compatibility_and_material_preset_matching() {
    let mut s = d2_session();
    let drill = starter_drill();
    assert!(matches!(
        s.execute(Cmd::AssignOperationTool {
            setup_idx: 0,
            op_idx: 2,
            tool: drill,
            preset_id: None,
            clear_feed_overrides: true,
        }),
        Err(ErrKind::IncompatibleTool { .. })
    ));
    assert_eq!(s.undo_len(), 0);

    {
        let (mut doc, hist) = s.into_parts();
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(BRASS_C360_ID));
        doc.setups[0].operations[2].feed_overrides.spindle_rpm = Some(12_000.0);
        s = ProjectSession::from_parts(doc, hist);
    }
    let mut flat2 = starter_flat();
    flat2.id = ToolId("flat_custom_8".into());
    let out = s
        .execute(Cmd::AssignOperationTool {
            setup_idx: 0,
            op_idx: 2,
            tool: flat2,
            preset_id: None,
            clear_feed_overrides: true,
        })
        .unwrap();
    assert_eq!(
        out,
        Out::OperationToolAssigned {
            setup_idx: 0,
            op_idx: 2,
            op_id: "op_contour".into(),
            tool_id: ToolId("flat_custom_8".into()),
            preset_id: "brass_c360".into(),
            changed: true,
            invalidated_op_ids: vec!["op_contour".into(), "op_rest".into()],
        }
    );
    assert!(s.doc().tool(&ToolId("flat_custom_8".into())).is_some());
    assert!(
        s.doc().setups[0].operations[2]
            .feed_overrides
            .is_all_inherited()
    );

    let mut flat_no_brass = starter_flat();
    flat_no_brass.id = ToolId("flat_no_brass".into());
    flat_no_brass.presets.clear();
    let out2 = s
        .execute(Cmd::AssignOperationTool {
            setup_idx: 0,
            op_idx: 2,
            tool: flat_no_brass,
            preset_id: None,
            clear_feed_overrides: false,
        })
        .unwrap();
    assert_eq!(
        out2,
        Out::OperationToolAssigned {
            setup_idx: 0,
            op_idx: 2,
            op_id: "op_contour".into(),
            tool_id: ToolId("flat_no_brass".into()),
            preset_id: AUTO_MATERIAL_PRESET_ID.into(),
            changed: true,
            invalidated_op_ids: vec!["op_contour".into(), "op_rest".into()],
        }
    );
}

#[test]
fn selections_holding_tabs_advisor_fix_and_derived_preset() {
    let mut s = d2_session();

    let item_a = GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_1".into(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    };
    let item_b = GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_2".into(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    };
    {
        let (mut doc, hist) = s.into_parts();
        doc.setups[0].operations[2].selections = vec![item_a];
        doc.setups[0].operations[2].runtime_status = OperationStatus::NeedsRepick {
            message: "stale".into(),
        };
        s = ProjectSession::from_parts(doc, hist);
    }
    let sel_out = s
        .execute(Cmd::SetOperationSelections {
            setup_idx: 0,
            op_idx: 2,
            target: SelectionTarget::Machining,
            mode: SelectionEditMode::Add,
            items: vec![item_b.clone()],
        })
        .unwrap();
    assert_eq!(
        sel_out,
        Out::OperationSelectionsUpdated {
            setup_idx: 0,
            op_idx: 2,
            op_id: "op_contour".into(),
            selection_count: 1,
            changed: true,
            invalidated_op_ids: vec!["op_contour".into(), "op_rest".into()],
        }
    );
    assert_eq!(s.doc().setups[0].operations[2].selections, vec![item_b]);

    assert!(matches!(
        s.execute(Cmd::SetOperationHoldingTabs {
            setup_idx: 0,
            op_idx: 0,
            enabled: Some(true),
            placement: None,
            manual_anchors: None,
            undo_label: None,
        }),
        Err(ErrKind::UnsupportedOperationStrategy { .. })
    ));
    assert!(matches!(
        s.execute(Cmd::SetOperationHoldingTabs {
            setup_idx: 0,
            op_idx: 2,
            enabled: Some(true),
            placement: Some(TabPlacementMode::Manual),
            manual_anchors: Some(vec![ManualTabAnchor {
                contour_index: 0,
                s_norm: 1.5,
                world_point_mm: DVec3::ZERO,
            }]),
            undo_label: None,
        }),
        Err(ErrKind::InvalidTabAnchor { index: 0, .. })
    ));
    for o_idx in 0..s.doc().setups[0].operations.len() {
        s.set_operation_runtime_status(0, o_idx, OperationStatus::Clean);
    }
    let tab_out = s
        .execute(Cmd::SetOperationHoldingTabs {
            setup_idx: 0,
            op_idx: 2,
            enabled: Some(true),
            placement: Some(TabPlacementMode::Manual),
            manual_anchors: Some(vec![ManualTabAnchor {
                contour_index: 0,
                s_norm: 0.25,
                world_point_mm: DVec3::new(10.0, 20.0, 0.0),
            }]),
            undo_label: Some("Add Manual Holding Tab".into()),
        })
        .unwrap();
    assert_eq!(
        tab_out,
        Out::OperationHoldingTabsUpdated {
            setup_idx: 0,
            op_idx: 2,
            op_id: "op_contour".into(),
            tab_count: 1,
            changed: true,
            invalidated_op_ids: vec!["op_contour".into(), "op_rest".into()],
        }
    );

    {
        let (mut doc, hist) = s.into_parts();
        doc.setups[0].operations[2].suppressed = true;
        s = ProjectSession::from_parts(doc, hist);
    }
    assert_eq!(
        s.execute(Cmd::ApplyMachinabilityFix {
            setup_idx: 0,
            op_idx: 2,
            fix: MachinabilityFix::SetMaxStepdown { stepdown_mm: 1.2 },
        }),
        Err(ErrKind::OperationSuppressed {
            setup_idx: 0,
            op_idx: 2,
            op_id: "op_contour".into(),
        })
    );
    {
        let (mut doc, hist) = s.into_parts();
        doc.setups[0].operations[2].suppressed = false;
        for op in &mut doc.setups[0].operations {
            op.runtime_status = OperationStatus::Clean;
        }
        s = ProjectSession::from_parts(doc, hist);
    }
    let fix_out = s
        .execute(Cmd::ApplyMachinabilityFix {
            setup_idx: 0,
            op_idx: 2,
            fix: MachinabilityFix::SetMaxStepdown { stepdown_mm: 1.2 },
        })
        .unwrap();
    assert!(matches!(
        fix_out,
        Out::MachinabilityFixApplied {
            applied: true,
            ref invalidated_op_ids,
            ..
        } if invalidated_op_ids == &["op_contour", "op_rest"]
    ));

    assert_eq!(
        s.execute(Cmd::MaterializeOperationDerivedPreset {
            setup_idx: 0,
            op_idx: 2,
            tool_fallback: None,
            max_spindle_rpm: Some(f64::INFINITY),
        }),
        Err(ErrKind::NonFiniteCoordinate {
            field: "max_spindle_rpm"
        })
    );
    {
        let (mut doc, hist) = s.into_parts();
        doc.setups[0].operations[2].feed_overrides.spindle_rpm = Some(15_000.0);
        for op in &mut doc.setups[0].operations {
            op.runtime_status = OperationStatus::Clean;
        }
        s = ProjectSession::from_parts(doc, hist);
    }
    let mat_out = s
        .execute(Cmd::MaterializeOperationDerivedPreset {
            setup_idx: 0,
            op_idx: 2,
            tool_fallback: None,
            max_spindle_rpm: Some(18_000.0),
        })
        .unwrap();
    assert!(matches!(
        mat_out,
        Out::OperationDerivedPresetMaterialized {
            ref invalidated_op_ids,
            ..
        } if invalidated_op_ids == &["op_contour", "op_rest"]
    ));
    assert!(
        s.doc().setups[0].operations[2]
            .feed_overrides
            .is_all_inherited()
    );

    let drill = starter_drill();
    let lib = ToolLibrary {
        schema_version: 1,
        name: "Lib".into(),
        tools: vec![drill.clone()],
    };
    assert_eq!(
        s.execute(Cmd::AddOperation {
            setup_idx: 0,
            kind: OperationKind::Facing,
            adaptive_2d: false,
            name: None,
            tool_library: Some(lib.clone()),
            explicit_id: Some("op_contour".into()),
            tool_id: None,
        }),
        Err(ErrKind::DuplicateId {
            entity: "operation",
            id: "op_contour".into(),
        })
    );
    assert!(matches!(
        s.execute(Cmd::AddOperation {
            setup_idx: 0,
            kind: OperationKind::Facing,
            adaptive_2d: false,
            name: None,
            tool_library: Some(lib.clone()),
            explicit_id: Some("op_unique".into()),
            tool_id: Some(drill.id.clone()),
        }),
        Err(ErrKind::IncompatibleTool { .. })
    ));
    let added = s
        .execute(Cmd::AddOperation {
            setup_idx: 0,
            kind: OperationKind::DrillBore,
            adaptive_2d: false,
            name: Some("Spot Drill".into()),
            tool_library: Some(lib),
            explicit_id: Some("op_drill_1".into()),
            tool_id: Some(drill.id.clone()),
        })
        .unwrap();
    assert!(matches!(
        added,
        Out::OperationAdded {
            ref op_id,
            tool_id: Some(ref tid),
            ..
        } if op_id == "op_drill_1" && tid == &drill.id
    ));
}
