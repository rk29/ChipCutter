//! Core `ProjectCommand` lifecycle, additive field, Undo/Redo, and `serde_json`/TOML
//! round-trip tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::BodyId;
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, MachinabilityFix,
    ManualTabAnchor, Operation, OperationKind, OperationStatus, RestMachiningMode, RotaryConfig,
    RotaryDriveMode, SetupHeights, StockAxis, StockConfig, StockTransform, TabPlacementMode,
    WcsConfig, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DVec3, ParamLength};
use chip_tools::{CutterGeometry, Tool, ToolId, ToolLibrary, default_starter_tool_library};
use serde::{Deserialize, Serialize};

use crate::{
    ProjectDocument, ProjectSession,
    commands::{
        CommandError as ErrKind, CommandOutcome as Out, ProjectCommand as Cmd, SelectionEditMode,
        SelectionTarget,
    },
};

fn flat_em(id: &str, number: u32, dia: f64) -> Tool {
    let mut t = ToolLibrary::default()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .expect("starter flat endmill");
    t.id = ToolId(id.into());
    t.tool_number = number;
    t.name = format!("Flat {dia}mm");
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

fn rest_session() -> ProjectSession {
    let mut doc = ProjectDocument::new("Rest Lifecycle");
    let tool = flat_em("em_6", 1, 6.0);
    doc.ensure_tool_embedded(&tool);
    let mk = |id: &str, rest: RestMachiningMode| {
        let mut op = Operation::new(id, id, OperationKind::Pocket2D);
        op.tool_id = Some(tool.id.clone());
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
        mk(
            "op_rest_2",
            RestMachiningMode::FromPrecedingOperations {
                source_op_ids: vec!["op_rest".into()],
            },
        ),
    ];
    ProjectSession::new(doc)
}

fn s_add(name: Option<&str>, work_offset: Option<WorkOffsetSlot>) -> Cmd {
    Cmd::AddSetup {
        name: name.map(Into::into),
        work_offset,
        explicit_id: None,
        post_profile: None,
        post_profile_file: None,
    }
}

fn s_dup(setup_idx: usize, name: Option<&str>) -> Cmd {
    Cmd::DuplicateSetup {
        setup_idx,
        name: name.map(Into::into),
    }
}

fn op_add(
    kind: OperationKind,
    adaptive_2d: bool,
    name: Option<&str>,
    lib: Option<ToolLibrary>,
) -> Cmd {
    Cmd::AddOperation {
        setup_idx: 0,
        kind,
        adaptive_2d,
        name: name.map(Into::into),
        tool_library: lib,
        explicit_id: None,
        tool_id: None,
    }
}

#[test]
fn all_ten_commands_happy_path_and_serde_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct CW {
        cmd: Cmd,
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct OW {
        out: Out,
    }

    let cmds = vec![
        s_add(Some("  Op 2 Flip  "), Some(WorkOffsetSlot::G56)),
        s_dup(0, Some("  Op 1 Copy  ")),
        Cmd::RenameSetup {
            setup_idx: 1,
            name: "  Op 1 Renamed  ".into(),
        },
        Cmd::ReorderSetup {
            from_idx: 2,
            to_slot: 0,
        },
        Cmd::RemoveSetup { setup_idx: 0 },
        op_add(
            OperationKind::Facing,
            false,
            Some("  Face Top  "),
            Some(ToolLibrary::default()),
        ),
        op_add(OperationKind::Pocket2D, true, None, None),
        Cmd::DuplicateOperation {
            setup_idx: 0,
            op_idx: 0,
            name: Some("  Face Copy  ".into()),
        },
        Cmd::ReorderOperation {
            setup_idx: 0,
            from_idx: 0,
            to_slot: 3,
        },
        Cmd::SetOperationSuppressed {
            setup_idx: 0,
            op_idx: 0,
            suppressed: true,
        },
        Cmd::RemoveOperation {
            setup_idx: 0,
            op_idx: 0,
        },
    ];
    let mut s = ProjectSession::new(ProjectDocument::new("Happy Path"));
    let mut outs = Vec::new();
    for c in &cmds {
        let txt = toml::to_string(&CW { cmd: c.clone() }).unwrap();
        assert_eq!(toml::from_str::<CW>(&txt).unwrap().cmd, *c);
        let o = s.execute(c.clone()).unwrap();
        let otxt = toml::to_string(&OW { out: o.clone() }).unwrap();
        assert_eq!(toml::from_str::<OW>(&otxt).unwrap().out, o);
        outs.push(o);
    }
    assert!(matches!(
        outs[0],
        Out::SetupAdded {
            setup_idx: 1,
            wcs_slot: WorkOffsetSlot::G56,
            ..
        }
    ));
    assert!(matches!(
        outs[1],
        Out::SetupDuplicated {
            source_idx: 0,
            setup_idx: 1,
            wcs_slot: WorkOffsetSlot::G55,
            ..
        }
    ));
    assert!(
        matches!(&outs[2], Out::SetupRenamed { old_name, new_name, changed: true, .. } if old_name == "Op 1 Copy" && new_name == "Op 1 Renamed")
    );
    assert!(matches!(
        outs[3],
        Out::SetupReordered {
            from_idx: 2,
            to_idx: 0,
            changed: true,
            ..
        }
    ));
    assert!(matches!(
        outs[4],
        Out::SetupRemoved {
            remaining_setups: 2,
            ..
        }
    ));
    assert!(matches!(
        outs[5],
        Out::OperationAdded {
            op_idx: 0,
            tool_id: Some(_),
            ..
        }
    ));
    assert!(matches!(
        outs[6],
        Out::OperationAdded {
            op_idx: 1,
            tool_id: Some(_),
            ..
        }
    ));
    assert!(matches!(
        outs[7],
        Out::OperationDuplicated {
            source_idx: 0,
            op_idx: 1,
            ..
        }
    ));
    assert!(matches!(
        outs[8],
        Out::OperationReordered {
            from_idx: 0,
            to_idx: 2,
            changed: true,
            ..
        }
    ));
    assert!(matches!(
        outs[9],
        Out::OperationSuppressedChanged {
            suppressed: true,
            changed: true,
            ..
        }
    ));
    assert!(matches!(
        outs[10],
        Out::OperationRemoved {
            remaining_ops: 2,
            ..
        }
    ));

    let no_lib = toml::to_string(&CW {
        cmd: op_add(OperationKind::Facing, false, None, None),
    })
    .unwrap();
    assert!(!no_lib.contains("tool_library"));
    assert!(!no_lib.contains("explicit_id"));
    assert!(!no_lib.contains("tool_id"));
}

#[test]
fn add_setup_additive_explicit_id_and_post_profile_validation() {
    let mut s = ProjectSession::new(ProjectDocument::new("Additive Setup"));

    assert_eq!(
        s.execute(Cmd::AddSetup {
            name: None,
            work_offset: None,
            explicit_id: Some("   ".into()),
            post_profile: None,
            post_profile_file: None,
        }),
        Err(ErrKind::EmptyId { entity: "setup" })
    );
    assert_eq!(
        s.execute(Cmd::AddSetup {
            name: None,
            work_offset: None,
            explicit_id: Some("setup_1".into()),
            post_profile: None,
            post_profile_file: None,
        }),
        Err(ErrKind::DuplicateId {
            entity: "setup",
            id: "setup_1".into(),
        })
    );
    assert_eq!(
        s.execute(Cmd::AddSetup {
            name: None,
            work_offset: None,
            explicit_id: Some("setup_custom".into()),
            post_profile: Some("   ".into()),
            post_profile_file: None,
        }),
        Err(ErrKind::EmptyName {
            entity: "post profile"
        })
    );
    assert_eq!(s.undo_len(), 0);

    let out = s
        .execute(Cmd::AddSetup {
            name: Some("Op 2 Flip".into()),
            work_offset: Some(WorkOffsetSlot::G57),
            explicit_id: Some("  flip_op  ".into()),
            post_profile: Some("  fanuc  ".into()),
            post_profile_file: None,
        })
        .unwrap();
    assert_eq!(
        out,
        Out::SetupAdded {
            setup_idx: 1,
            setup_id: "flip_op".into(),
            wcs_slot: WorkOffsetSlot::G57,
        }
    );
    assert_eq!(s.doc().setups[1].post_profile, "fanuc");

    // Backward-compatible TOML deserialization without additive fields
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct CW {
        cmd: Cmd,
    }
    let legacy_toml = "[cmd.AddSetup]\nname = \"Legacy\"\n";
    let parsed: CW = toml::from_str(legacy_toml).unwrap();
    assert_eq!(
        parsed.cmd,
        Cmd::AddSetup {
            name: Some("Legacy".into()),
            work_offset: None,
            explicit_id: None,
            post_profile: None,
            post_profile_file: None,
        }
    );
}

#[test]
fn sequential_add_and_duplicate_setup_allocate_unused_wcs_slots_without_collision() {
    let mut s = ProjectSession::new(ProjectDocument::new("WCS"));
    let next_slot = |s: &mut ProjectSession| match s.execute(s_add(None, None)).unwrap() {
        Out::SetupAdded { wcs_slot, .. } => wcs_slot,
        other => panic!("{other:?}"),
    };
    assert_eq!(s.doc().setups[0].wcs_slot, WorkOffsetSlot::G54);
    assert_eq!(next_slot(&mut s), WorkOffsetSlot::G55);
    assert!(matches!(
        s.execute(s_dup(0, None)).unwrap(),
        Out::SetupDuplicated {
            setup_idx: 1,
            wcs_slot: WorkOffsetSlot::G56,
            ..
        }
    ));
    s.execute(Cmd::RemoveSetup { setup_idx: 2 }).unwrap(); // frees G55
    assert_eq!(next_slot(&mut s), WorkOffsetSlot::G55);
    assert!(matches!(
        s.execute(s_add(Some("Plate"), Some(WorkOffsetSlot::G58)))
            .unwrap(),
        Out::SetupAdded {
            wcs_slot: WorkOffsetSlot::G58,
            ..
        }
    ));
    assert_eq!(next_slot(&mut s), WorkOffsetSlot::G57);
    assert_eq!(next_slot(&mut s), WorkOffsetSlot::G59);
    assert_eq!(next_slot(&mut s), WorkOffsetSlot::G59);
}

#[test]
fn duplicate_remove_reorder_and_rename_setup_invariants() {
    let mut doc = ProjectDocument::new("Setup Lifecycle");
    let mut op = Operation::new("op_1", "Face", OperationKind::Facing);
    op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op);
    let mut s = ProjectSession::new(doc);
    let before = s.doc().clone();

    assert_eq!(
        s.execute(s_dup(3, None)),
        Err(ErrKind::SetupOutOfRange {
            setup_idx: 3,
            setup_count: 1
        })
    );
    assert_eq!(
        s.execute(s_dup(0, Some("   "))),
        Err(ErrKind::EmptyName { entity: "setup" })
    );
    assert_eq!(s.undo_len(), 0);
    assert_eq!(s.doc().setups, before.setups);

    s.execute(s_dup(0, Some("Flip Copy"))).unwrap();
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    let s1_id = s.doc().setups[0].id.clone();
    let s2_id = s.doc().setups[1].id.clone();
    {
        let (mut doc, hist) = s.into_parts();
        doc.setups[1].carryover_from_setup_id = Some(s1_id.clone());
        doc.setups[1].operations[0].runtime_status = OperationStatus::Clean;
        s = ProjectSession::from_parts(doc, hist);
    }
    s.clear_history();

    let moved = s
        .execute(Cmd::ReorderSetup {
            from_idx: 1,
            to_slot: 0,
        })
        .unwrap();
    assert_eq!(
        moved,
        Out::SetupReordered {
            from_idx: 1,
            to_idx: 0,
            changed: true,
            invalidated_setup_ids: vec![s2_id.clone()],
        }
    );
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    let removed = s.execute(Cmd::RemoveSetup { setup_idx: 1 }).unwrap();
    assert!(matches!(
        removed,
        Out::SetupRemoved {
            ref removed_id,
            ref cleared_carryover_setup_ids,
            remaining_setups: 1,
            ..
        } if removed_id == &s1_id && cleared_carryover_setup_ids == &[s2_id]
    ));
    assert_eq!(
        s.execute(Cmd::RemoveSetup { setup_idx: 0 }),
        Err(ErrKind::LastSetupCannotBeRemoved)
    );
}

#[test]
fn operation_lifecycle_commands_propagate_rest_invalidation_and_bottom_height_roundtrips() {
    let rest_ids = vec!["op_rest".to_string(), "op_rest_2".to_string()];

    let mut ds = rest_session();
    let d_out = ds
        .execute(Cmd::DuplicateOperation {
            setup_idx: 0,
            op_idx: 0,
            name: None,
        })
        .unwrap();
    assert!(
        matches!(&d_out, Out::OperationDuplicated { source_idx: 0, op_idx: 1, invalidated_op_ids, .. } if invalidated_op_ids == &rest_ids)
    );

    let mut rs = rest_session();
    assert_eq!(
        rs.execute(Cmd::RemoveOperation {
            setup_idx: 0,
            op_idx: 0
        })
        .unwrap(),
        Out::OperationRemoved {
            setup_idx: 0,
            removed_id: "op_rough".into(),
            removed_name: "op_rough".into(),
            remaining_ops: 2,
            invalidated_op_ids: rest_ids.clone()
        }
    );

    let mut ms = rest_session();
    assert_eq!(
        ms.execute(Cmd::ReorderOperation {
            setup_idx: 0,
            from_idx: 0,
            to_slot: 2
        })
        .unwrap(),
        Out::OperationReordered {
            setup_idx: 0,
            from_idx: 0,
            to_idx: 1,
            changed: true,
            invalidated_op_ids: rest_ids
        }
    );

    let mut bs = rest_session();
    let old_h = bs.doc().setups[0].operations[0].heights.bottom.clone();
    assert_eq!(
        bs.execute(Cmd::SetOperationBottomHeightWcs {
            setup_idx: 0,
            op_idx: 0,
            z_wcs: f64::NAN,
        }),
        Err(ErrKind::NonFiniteCoordinate { field: "z_wcs" })
    );
    let out = bs
        .execute(Cmd::SetOperationBottomHeightWcs {
            setup_idx: 0,
            op_idx: 0,
            z_wcs: -8.25,
        })
        .unwrap();
    assert_eq!(
        out,
        Out::OperationBottomHeightUpdated {
            setup_idx: 0,
            op_idx: 0,
            op_id: "op_rough".into(),
            old_bottom_height: old_h.clone(),
            new_bottom_height: HeightSpec::new(HeightReference::WcsOrigin, -8.25),
            changed: true,
            invalidated_op_ids: vec!["op_rough".into(), "op_rest".into(), "op_rest_2".into()],
        }
    );
    assert!(bs.undo().is_some());
    assert_eq!(bs.doc().setups[0].operations[0].heights.bottom, old_h);
}

#[test]
fn all_twenty_new_core_cam_commands_serde_and_undo_redo_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct CW {
        cmd: Cmd,
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct OW {
        out: Out,
    }

    // Also verify `double_option::deserialize` preserves explicit null (`Some(None)`) for JSON callers.
    let explicit_null: Option<Option<ParamLength>> =
        crate::commands::double_option::deserialize(serde::de::IntoDeserializer::<
            serde::de::value::Error,
        >::into_deserializer(()))
        .unwrap();
    assert_eq!(explicit_null, Some(None));

    let mut s = ProjectSession::with_history_depth(ProjectDocument::new("All 20 Roundtrip"), 100);
    let flat = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .unwrap();
    s.execute(Cmd::AddSetup {
        name: Some("Op 2".into()),
        work_offset: None,
        explicit_id: Some("setup_2".into()),
        post_profile: Some("grbl".into()),
        post_profile_file: None,
    })
    .unwrap();
    s.execute(Cmd::AddOperation {
        setup_idx: 0,
        kind: OperationKind::Contour2D,
        adaptive_2d: false,
        name: Some("Contour 1".into()),
        tool_library: Some(default_starter_tool_library()),
        explicit_id: Some("op_c1".into()),
        tool_id: Some(flat.id.clone()),
    })
    .unwrap();
    s.clear_history();

    let mut edited_op = s.doc().setups[0].operations[0].clone();
    edited_op.name = "Contour Renamed".into();
    edited_op.passes.max_stepdown = ParamLength::from_mm(2.0);

    let rot = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        ..RotaryConfig::default()
    };

    let wcs = WcsConfig {
        origin: WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        },
        ..WcsConfig::default()
    };

    let sel = GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_demo".into(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    };

    let all_20: Vec<Cmd> = vec![
        // D1 (6)
        Cmd::ConfigureSetupStock {
            setup_idx: 0,
            stock: Some(StockConfig::RelativeCylinder {
                axis: StockAxis::X,
                radial_offset: ParamLength::from_mm(2.0),
                top_offset: ParamLength::from_mm(1.0),
                bottom_offset: ParamLength::from_mm(1.0),
            }),
            stock_transform: Some(StockTransform::with_euler_deg(
                [0.0, 0.0, 5.0],
                [1.0, 0.0, 0.0],
            )),
        },
        Cmd::ConfigureSetupWcs {
            setup_idx: 0,
            wcs_slot: Some(WorkOffsetSlot::G56),
            wcs: Some(Box::new(wcs)),
            heights: Some(SetupHeights::default()),
            emit_probe_datum_macro: Some(true),
        },
        Cmd::ConfigureSetupRotary {
            setup_idx: 0,
            rotary: rot,
        },
        Cmd::SetSetupPostProfile {
            setup_idx: 0,
            post_profile: "linuxcnc".into(),
            post_profile_file: None,
        },
        Cmd::SetSetupTargetBodies {
            setup_idx: 0,
            target_bodies: vec![BodyId(0)],
        },
        Cmd::SetSetupCarryover {
            setup_idx: 1,
            carryover_from_setup_id: Some("setup_1".into()),
        },
        // D3 (8)
        Cmd::AddSharedKeepOut {
            id: Some("ko_1".into()),
            name: Some("Clamp 1".into()),
            selections: vec![sel.clone()],
            fixture_ids: vec!["clamp_a".into()],
            radial_clearance: Some(ParamLength::from_mm(1.0)),
            axial_clearance: Some(ParamLength::from_mm(0.5)),
            suppressed: false,
            insert_at: None,
            link_to_op: None,
        },
        Cmd::AddSharedKeepOut {
            id: Some("ko_2".into()),
            name: Some("Clamp 2".into()),
            selections: vec![],
            fixture_ids: vec![],
            radial_clearance: None,
            axial_clearance: None,
            suppressed: false,
            insert_at: None,
            link_to_op: None,
        },
        Cmd::UpdateSharedKeepOut {
            region_id: "ko_1".into(),
            name: Some("Clamp 1 Updated".into()),
            selections: None,
            fixture_ids: None,
            radial_clearance: Some(Some(ParamLength::from_mm(1.25))),
            axial_clearance: Some(Some(ParamLength::from_mm(0.75))),
            suppressed: Some(true),
        },
        Cmd::ReorderSharedKeepOut {
            from_idx: 0,
            to_slot: 2,
        },
        Cmd::SetOperationKeepOutLink {
            setup_idx: 0,
            op_idx: 0,
            region_id: "ko_1".into(),
            linked: true,
        },
        Cmd::SetSetupKeepOutForAllOps {
            setup_idx: 0,
            region_id: Some("ko_2".into()),
            linked: true,
            avoid_all_fixtures: Some(true),
        },
        Cmd::DetachSharedKeepOutToLocal {
            setup_idx: 0,
            op_idx: 0,
            region_id: "ko_1".into(),
        },
        Cmd::PromoteLocalKeepOutToShared {
            setup_idx: 0,
            op_idx: 0,
            name: Some("Promoted 1".into()),
        },
        Cmd::RemoveSharedKeepOut {
            region_id: "ko_2".into(),
        },
        // D2 (6)
        Cmd::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 0,
            operation: Box::new(edited_op),
            undo_label: Some("Edit Contour".into()),
            embed_tools: vec![],
        },
        Cmd::AssignOperationTool {
            setup_idx: 0,
            op_idx: 0,
            tool: flat_em("flat_8_new", 8, 8.0),
            preset_id: None,
            clear_feed_overrides: true,
        },
        Cmd::SetOperationSelections {
            setup_idx: 0,
            op_idx: 0,
            target: SelectionTarget::Machining,
            mode: SelectionEditMode::Replace,
            items: vec![sel],
        },
        Cmd::SetOperationHoldingTabs {
            setup_idx: 0,
            op_idx: 0,
            enabled: Some(true),
            placement: Some(TabPlacementMode::Manual),
            manual_anchors: Some(vec![ManualTabAnchor {
                contour_index: 0,
                s_norm: 0.5,
                world_point_mm: DVec3::new(5.0, 5.0, 0.0),
            }]),
            undo_label: Some("Place Tab".into()),
        },
        Cmd::ApplyMachinabilityFix {
            setup_idx: 0,
            op_idx: 0,
            fix: MachinabilityFix::SetMaxStepdown { stepdown_mm: 1.0 },
        },
        Cmd::MaterializeOperationDerivedPreset {
            setup_idx: 0,
            op_idx: 0,
            tool_fallback: None,
            max_spindle_rpm: Some(18_000.0),
        },
    ];

    for cmd in all_20 {
        // Verify exact serde round-trip of the command
        let cmd_toml = toml::to_string(&CW { cmd: cmd.clone() }).unwrap();
        let cmd_rt: CW = toml::from_str(&cmd_toml).unwrap();
        assert_eq!(
            cmd_rt.cmd, cmd,
            "command serde round-trip mismatch: {cmd_toml}"
        );

        let before = s.doc().clone();
        let prev_undo = s.undo_len();
        let out = s.execute(cmd.clone()).unwrap();

        // Verify exact serde round-trip of the outcome
        let out_toml = toml::to_string(&OW { out: out.clone() }).unwrap();
        let out_rt: OW = toml::from_str(&out_toml).unwrap();
        assert_eq!(
            out_rt.out, out,
            "outcome serde round-trip mismatch: {out_toml}"
        );

        // Verify atomic Undo + Redo restoration
        let after = s.doc().clone();
        assert_eq!(s.undo_len(), prev_undo + 1);
        assert!(s.undo().is_some());
        assert_eq!(s.doc().setups, before.setups);
        assert_eq!(s.doc().avoid_regions, before.avoid_regions);
        assert_eq!(s.doc().tools, before.tools);
        assert!(s.redo().is_some());
        assert_eq!(s.doc().setups, after.setups);
        assert_eq!(s.doc().avoid_regions, after.avoid_regions);
        assert_eq!(s.doc().tools, after.tools);
    }
}
