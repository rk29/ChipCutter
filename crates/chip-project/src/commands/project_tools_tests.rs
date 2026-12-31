//! Comprehensive unit and TOML serde round-trip tests for all 11 D7 project properties,
//! tool library, material presets, and machine swap commands (`commands/project_tools.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, RestMachiningMode,
    RotaryDriveMode, StrategyParams,
};
use chip_machines::{
    builtin_carvera_air_machine, builtin_carvera_machine, builtin_generic_machine,
    builtin_milo_1_5_machine,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CutterGeometry, CuttingPreset,
    ProjectMaterialSelection, Tool, ToolId, ToolLibrary, default_starter_tool_library,
};
use serde::{Deserialize, Serialize};

use crate::{
    ProjectDocument, ProjectSession, QueryContext,
    commands::{
        CommandError as ErrKind, CommandOutcome as Out, ProjectCommand as Cmd, SwapToolChoice,
    },
};

fn make_flat(id: &str, number: u32, dia: f64) -> Tool {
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

fn make_vbit(id: &str, number: u32) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| OperationKind::VCarve.is_compatible_with_tool(t))
        .expect("starter vbit");
    t.id = ToolId(id.to_string());
    t.tool_number = number;
    t.length_offset_number = number;
    t.diameter_offset_number = number;
    t
}

fn make_ball(id: &str, number: u32) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .expect("starter ball endmill");
    t.id = ToolId(id.to_string());
    t.tool_number = number;
    t.length_offset_number = number;
    t.diameter_offset_number = number;
    t
}

fn sample_preset(id: &str, rpm: f64, feed: f64) -> CuttingPreset {
    CuttingPreset {
        id: id.to_string(),
        name: format!("Preset {id}"),
        material: "Aluminum 6061-T6".to_string(),
        material_id: Some(ALUMINUM_6061_T6_ID.to_string()),
        spindle_rpm: rpm,
        surface_speed_m_min: 180.0,
        cutting_feed_mm_min: feed,
        chipload_mm_tooth: 0.03,
        lead_feed_mm_min: feed * 0.8,
        ramp_feed_mm_min: feed * 0.5,
        plunge_feed_mm_min: (feed / 3.0).max(10.0),
        default_stepdown_mm: 1.5,
        default_stepover_mm: 2.0,
        optimal_load_mm: Some(1.0),
        coolant_override: None,
    }
}

/// Builds a two-setup + third-unrelated-setup project containing:
/// - Setup 1 (`setup_1`):
///   - `op_rough`: Pocket2D using `flat_6` (preset `"plywood"`, `Clean`)
///   - `op_rest`: Pocket2D Rest Machining from preceding using `flat_3` (`Clean`)
///   - `op_vcarve`: VCarve using `vbit_60` primary + `flat_6` clearing (`Clean`)
/// - Setup 2 (`setup_2`, carryover from `setup_1`):
///   - `op_carry`: Facing using `flat_3` (`Clean`)
/// - Setup 3 (`setup_3`, unrelated):
///   - `op_unrelated`: Facing using `flat_3` (`Clean`)
///
/// Also embeds an idle `ball_6` in `doc.tools`.
fn rich_d7_session() -> ProjectSession {
    let mut doc = ProjectDocument::new("D7 Rich Project");
    let flat6 = make_flat("flat_6", 1, 6.0);
    let flat3 = make_flat("flat_3", 2, 3.0);
    let vbit60 = make_vbit("vbit_60", 3);
    let ball6 = make_ball("ball_6", 4);
    doc.ensure_tool_embedded(&flat6);
    doc.ensure_tool_embedded(&flat3);
    doc.ensure_tool_embedded(&vbit60);
    doc.ensure_tool_embedded(&ball6);

    let mut op_rough = Operation::new("op_rough", "Rough Pocket", OperationKind::Pocket2D);
    op_rough.tool_id = Some(flat6.id.clone());
    op_rough.preset_id = Some("plywood".to_string());
    op_rough.feed_overrides.spindle_rpm = Some(13_500.0);
    op_rough.runtime_status = OperationStatus::Clean;

    let mut op_rest = Operation::new("op_rest", "Rest Pocket", OperationKind::Pocket2D);
    op_rest.tool_id = Some(flat3.id.clone());
    op_rest.preset_id = Some("al6061_rough".to_string());
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec![],
    };
    op_rest.runtime_status = OperationStatus::Clean;

    let mut op_vcarve = Operation::new("op_vcarve", "VCarve Logo", OperationKind::VCarve);
    op_vcarve.tool_id = Some(vbit60.id.clone());
    op_vcarve.preset_id = Some(vbit60.presets[0].id.clone());
    if let Some(StrategyParams::VCarve(vp)) = &mut op_vcarve.strategy {
        vp.clearing_tool_id = Some(flat6.id.clone());
        vp.clearing_preset_id = Some("plywood".to_string());
    }
    op_vcarve.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op_rough, op_rest, op_vcarve];

    let mut setup2 = chip_cam::Setup::new("setup_2", "Setup 2 Flip", chip_cam::WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op_carry = Operation::new("op_carry", "Flip Face", OperationKind::Facing);
    op_carry.tool_id = Some(flat3.id.clone());
    op_carry.preset_id = Some("al6061_rough".to_string());
    op_carry.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op_carry);
    doc.setups.push(setup2);

    let mut setup3 = chip_cam::Setup::new(
        "setup_3",
        "Setup 3 Unrelated",
        chip_cam::WorkOffsetSlot::G56,
    );
    let mut op_unrelated = Operation::new("op_unrelated", "Unrelated", OperationKind::Facing);
    op_unrelated.tool_id = Some(flat3.id.clone());
    op_unrelated.preset_id = Some("al6061_rough".to_string());
    op_unrelated.runtime_status = OperationStatus::Clean;
    setup3.operations.push(op_unrelated);
    doc.setups.push(setup3);

    ProjectSession::new(doc)
}

#[test]
fn all_eleven_d7_commands_toml_serde_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct CW {
        cmd: Cmd,
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct OW {
        out: Out,
    }

    let flat_new = make_flat("flat_8", 8, 8.0);
    let flat_upd = make_flat("flat_6", 1, 5.5);
    let mut custom_machine = builtin_milo_1_5_machine();
    custom_machine.is_builtin = false;

    let mut choices = BTreeMap::new();
    choices.insert(
        ToolId("flat_6".into()),
        SwapToolChoice::ReplaceWith {
            tool: Box::new(flat_new.clone()),
        },
    );
    choices.insert(
        ToolId("flat_3".into()),
        SwapToolChoice::ReplaceWithId {
            replacement_tool_id: custom_machine.tools[0].id.clone(),
        },
    );
    choices.insert(ToolId("vbit_60".into()), SwapToolChoice::KeepExisting);

    let cmds = vec![
        Cmd::UpdateProjectProperties {
            name: Some("Roundtrip Job".into()),
            display_units: Some(DisplayUnit::Inch),
            workpiece_material: Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID)),
            machine_id: Some(custom_machine.id.clone()),
            machine_file: None,
            machine_definition: Some(Box::new(custom_machine.clone())),
            sync_setups: true,
            apply_matching_presets: true,
            undo_label: Some("Props Edit".into()),
            undo_coalesce_key: Some("props_key".into()),
        },
        Cmd::ApplyMatchingMaterialPresets {
            workpiece_material: Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID)),
            undo_label: Some("Match Al6061".into()),
        },
        Cmd::SwapProjectMachine {
            target_machine_id: custom_machine.id.clone(),
            target_machine_file: None,
            target_machine_definition: Some(Box::new(custom_machine)),
            sync_setups: true,
            choices,
            prune_unused: true,
            undo_label: Some("Swap Milo".into()),
        },
        Cmd::AddProjectTool {
            tool: Box::new(flat_new.clone()),
            undo_label: Some("Add Flat 8".into()),
        },
        Cmd::UpdateProjectTool {
            tool_id: ToolId("flat_6".into()),
            tool: Box::new(flat_upd),
            undo_label: Some("Resize Flat 6".into()),
            undo_coalesce_key: Some("tool_edit_flat_6".into()),
        },
        Cmd::DuplicateProjectTool {
            tool_id: ToolId("flat_6".into()),
            new_id: Some(ToolId("flat_6_dup".into())),
            new_name: Some("Flat 6 Dup".into()),
            new_tool_number: Some(12),
        },
        Cmd::RemoveProjectTool {
            tool_id: ToolId("ball_6".into()),
            force: false,
        },
        Cmd::PruneUnusedProjectTools {
            undo_label: Some("Prune Idle".into()),
        },
        Cmd::SyncProjectTools {
            tools: vec![flat_new],
            overwrite_existing: true,
            prune_unused: false,
            undo_label: Some("Sync Tools".into()),
        },
        Cmd::UpsertProjectToolPreset {
            tool_id: ToolId("flat_6".into()),
            preset: Box::new(sample_preset("custom_al", 14_000.0, 900.0)),
            undo_label: Some("Upsert Preset".into()),
        },
        Cmd::RemoveProjectToolPreset {
            tool_id: ToolId("flat_6".into()),
            preset_id: "al6061_rough".into(),
        },
    ];

    for cmd in &cmds {
        let encoded = toml::to_string(&CW { cmd: cmd.clone() }).unwrap();
        let decoded: CW = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.cmd, *cmd);
    }

    // Also verify CommandOutcome roundtrip for representative D7 outcomes
    let mut s = rich_d7_session();
    let out = s
        .execute(Cmd::PruneUnusedProjectTools { undo_label: None })
        .unwrap();
    let out_toml = toml::to_string(&OW { out: out.clone() }).unwrap();
    assert_eq!(toml::from_str::<OW>(&out_toml).unwrap().out, out);
}

#[test]
fn update_project_properties_validation_rotary_preservation_and_unit_sketch_reeval() {
    // 1. Validation & zero-Undo rejection
    let mut s = rich_d7_session();
    assert_eq!(
        s.execute(Cmd::UpdateProjectProperties {
            name: None,
            display_units: None,
            workpiece_material: None,
            machine_id: None,
            machine_file: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        }),
        Err(ErrKind::EmptyUpdate {
            command: "UpdateProjectProperties"
        })
    );
    assert_eq!(
        s.execute(Cmd::UpdateProjectProperties {
            name: Some("   ".into()),
            display_units: None,
            workpiece_material: None,
            machine_id: None,
            machine_file: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        }),
        Err(ErrKind::EmptyName { entity: "project" })
    );
    assert_eq!(
        s.execute(Cmd::UpdateProjectProperties {
            name: None,
            display_units: None,
            workpiece_material: None,
            machine_id: Some("definitely_not_a_real_machine_xyz".into()),
            machine_file: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        }),
        Err(ErrKind::UnknownMachine {
            machine_id: "definitely_not_a_real_machine_xyz".into()
        })
    );
    assert_eq!(s.undo_len(), 0);

    // Zero-Undo no-op when name is identical
    let noop = s
        .execute(Cmd::UpdateProjectProperties {
            name: Some("D7 Rich Project".into()),
            display_units: None,
            workpiece_material: None,
            machine_id: None,
            machine_file: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    assert!(matches!(
        noop,
        Out::ProjectPropertiesUpdated { changed: false, .. }
    ));
    assert_eq!(s.undo_len(), 0);

    // 2. Rotary 4-axis post preservation + chuck dim sync on `sync_setups = true`
    let carvera = builtin_carvera_machine();
    let rot_defaults = carvera.rotary.as_ref().expect("carvera rotary defaults");
    {
        let (mut doc, hist) = s.into_parts();
        doc.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        doc.setups[0].rotary.chuck_diameter = ParamLength::from_mm(99.0);
        doc.setups[0].rotary.chuck_length = ParamLength::from_mm(88.0);
        doc.setups[0].post_profile = "grbl-4axis".to_string();
        doc.setups[2].post_profile = "custom-shop-post".to_string();
        s = ProjectSession::from_parts(doc, hist);
    }

    // Without sync_setups, custom post overrides remain untouched
    let no_sync = s
        .execute(Cmd::UpdateProjectProperties {
            name: None,
            display_units: None,
            workpiece_material: None,
            machine_id: Some(carvera.id.clone()),
            machine_file: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    assert!(matches!(
        no_sync,
        Out::ProjectPropertiesUpdated {
            changed: true,
            setups_synced: false,
            ..
        }
    ));
    assert_eq!(s.doc().setups[2].post_profile, "custom-shop-post");
    assert_eq!(s.doc().setups[0].post_profile, "grbl-4axis");

    // With sync_setups = true, rotary setup preserves 4-axis post & syncs chuck dims and dirties setup 1 + carryover setup 2
    let synced = s
        .execute(Cmd::UpdateProjectProperties {
            name: None,
            display_units: None,
            workpiece_material: None,
            machine_id: Some(carvera.id.clone()),
            machine_file: None,
            machine_definition: None,
            sync_setups: true,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .unwrap();
    match synced {
        Out::ProjectPropertiesUpdated {
            changed,
            setups_synced,
            invalidated_setup_ids,
            ..
        } => {
            assert!(changed);
            assert!(setups_synced);
            assert!(invalidated_setup_ids.contains(&"setup_1".to_string()));
            assert!(invalidated_setup_ids.contains(&"setup_2".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(
        Some(s.doc().setups[0].post_profile.as_str()),
        rot_defaults.default_post_profile_4axis.as_deref()
    );
    assert!(
        (s.doc().setups[0].rotary.chuck_diameter.value_mm - rot_defaults.chuck_diameter_mm).abs()
            < 1e-6
    );
    assert!(
        (s.doc().setups[0].rotary.chuck_length.value_mm - rot_defaults.chuck_length_mm).abs()
            < 1e-6
    );
    assert_eq!(
        s.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 3. Switching display_units re-evaluates unit-aware sketch expressions and dirties sketch-driven ops
    let mut udoc = ProjectDocument::new("Units Sketch Test");
    let mut sk = SketchLayer::new("sk_1", "Param Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "c1".into(),
        name: "Circle 1".into(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength {
                expr: Some("1".to_string()),
                value_mm: 1.0,
            },
        ),
    });
    sk.rebuild_regions(None);
    udoc.sketches.push(sk);

    let mut op = Operation::new("op_sk", "Contour", OperationKind::Contour2D);
    op.selections.push(GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_1".into(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    });
    op.runtime_status = OperationStatus::Clean;
    udoc.setups[0].operations.push(op);

    let mut us = ProjectSession::new(udoc);
    let out = us
        .execute_with_context(
            Cmd::UpdateProjectProperties {
                name: None,
                display_units: Some(DisplayUnit::Inch),
                workpiece_material: None,
                machine_id: None,
                machine_file: None,
                machine_definition: None,
                sync_setups: false,
                apply_matching_presets: false,
                undo_label: None,
                undo_coalesce_key: None,
            },
            &QueryContext::empty(),
        )
        .unwrap();
    match out {
        Out::ProjectPropertiesUpdated {
            changed,
            sketches_reevaluated,
            invalidated_op_ids,
            ..
        } => {
            assert!(changed);
            assert!(sketches_reevaluated);
            assert_eq!(invalidated_op_ids, vec!["op_sk".to_string()]);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(us.doc().display_units, DisplayUnit::Inch);
    match &us.doc().sketches[0].entities[0].entity {
        SketchEntity::Circle { diameter, .. } => {
            assert!((diameter.value_mm - 25.4).abs() < 1e-6);
        }
        other => panic!("expected circle, got {other:?}"),
    }
    assert_eq!(
        us.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
}

#[test]
fn apply_matching_material_presets_dirties_primary_vcarve_clearing_rest_and_carryover() {
    let mut s = rich_d7_session();

    // Reject blank material selection without mutating or pushing Undo
    assert_eq!(
        s.execute(Cmd::ApplyMatchingMaterialPresets {
            workpiece_material: Some(ProjectMaterialSelection::builtin("   ")),
            undo_label: None,
        }),
        Err(ErrKind::EmptyName {
            entity: "workpiece material"
        })
    );
    assert_eq!(s.undo_len(), 0);

    let out = s
        .execute(Cmd::ApplyMatchingMaterialPresets {
            workpiece_material: Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID)),
            undo_label: None,
        })
        .unwrap();
    match out {
        Out::MaterialPresetsApplied {
            material_id,
            updated_op_count,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert_eq!(material_id, ALUMINUM_6061_T6_ID);
            assert_eq!(updated_op_count, 2); // op_rough + op_vcarve clearing
            assert!(changed);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_rough".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
            assert!(!invalidated_op_ids.contains(&"op_unrelated".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    // Explicit feed override preserved; V-Carve clearing preset updated; unrelated setup remains Clean
    assert_eq!(
        s.doc().setups[0].operations[0].preset_id.as_deref(),
        Some("al6061_rough")
    );
    assert_eq!(
        s.doc().setups[0].operations[0].feed_overrides.spindle_rpm,
        Some(13_500.0)
    );
    if let Some(StrategyParams::VCarve(vp)) = &s.doc().setups[0].operations[2].strategy {
        assert_eq!(vp.clearing_preset_id.as_deref(), Some("al6061_rough"));
    } else {
        panic!("expected VCarve strategy");
    }
    assert_eq!(
        s.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Idempotent second call is a zero-Undo no-op
    let undo_before = s.undo_len();
    let noop = s
        .execute(Cmd::ApplyMatchingMaterialPresets {
            workpiece_material: Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID)),
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        noop,
        Out::MaterialPresetsApplied { changed: false, .. }
    ));
    assert_eq!(s.undo_len(), undo_before);
}

#[test]
fn swap_project_machine_remaps_primary_and_clearing_prunes_validates_and_undoes() {
    let mut s = rich_d7_session();
    let target = builtin_carvera_air_machine();
    let target_flat = target
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .expect("carvera-air flat endmill")
        .clone();

    // Pre-validation rejects unknown machine & unknown replacement tool with zero Undo
    assert_eq!(
        s.execute(Cmd::SwapProjectMachine {
            target_machine_id: "bogus-machine-id".into(),
            target_machine_file: None,
            target_machine_definition: None,
            sync_setups: true,
            choices: BTreeMap::new(),
            prune_unused: false,
            undo_label: None,
        }),
        Err(ErrKind::UnknownMachine {
            machine_id: "bogus-machine-id".into()
        })
    );
    let mut bad_choices = BTreeMap::new();
    bad_choices.insert(
        ToolId("flat_6".into()),
        SwapToolChoice::ReplaceWithId {
            replacement_tool_id: ToolId("missing_replacement_999".into()),
        },
    );
    assert_eq!(
        s.execute(Cmd::SwapProjectMachine {
            target_machine_id: target.id.clone(),
            target_machine_file: None,
            target_machine_definition: None,
            sync_setups: true,
            choices: bad_choices,
            prune_unused: true,
            undo_label: None,
        }),
        Err(ErrKind::ToolNotFound {
            tool_id: "missing_replacement_999".into()
        })
    );
    assert_eq!(s.undo_len(), 0);
    assert_eq!(s.doc().effective_machine_id(), builtin_generic_machine().id);

    // Valid swap using ReplaceWithId resolves from target machine tools
    let mut choices = BTreeMap::new();
    choices.insert(
        ToolId("flat_6".into()),
        SwapToolChoice::ReplaceWithId {
            replacement_tool_id: target_flat.id.clone(),
        },
    );
    let out = s
        .execute_with_context(
            Cmd::SwapProjectMachine {
                target_machine_id: target.id.clone(),
                target_machine_file: None,
                target_machine_definition: None,
                sync_setups: true,
                choices,
                prune_unused: true,
                undo_label: None,
            },
            &QueryContext::empty(),
        )
        .unwrap();
    match out {
        Out::ProjectMachineSwapped {
            target_machine_id,
            summary,
            pruned_tool_ids,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert_eq!(target_machine_id, target.id);
            assert_eq!(summary.replaced_tool_count, 1);
            assert_eq!(summary.updated_operation_count, 2); // op_rough + op_vcarve clearing
            assert!(pruned_tool_ids.contains(&ToolId("ball_6".into())));
            assert!(pruned_tool_ids.contains(&ToolId("flat_6".into())));
            assert!(invalidated_setup_ids.contains(&"setup_1".to_string()));
            assert!(invalidated_setup_ids.contains(&"setup_2".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rough".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    assert_eq!(s.doc().effective_machine_id(), target.id);
    assert_eq!(
        s.doc().setups[0].operations[0].tool_id.as_ref(),
        Some(&target_flat.id)
    );
    assert_eq!(
        s.doc().setups[0].operations[2].clearing_tool_id(),
        Some(&target_flat.id)
    );
    assert!(s.doc().tool(&ToolId("ball_6".into())).is_none());
    assert!(s.doc().tool(&target_flat.id).is_some());

    // Undo restores previous machine, original embedded tools, and op assignments
    assert!(s.undo().is_some());
    assert_eq!(s.doc().effective_machine_id(), "generic");
    assert_eq!(
        s.doc().setups[0].operations[0].tool_id,
        Some(ToolId("flat_6".into()))
    );
    assert_eq!(
        s.doc().setups[0].operations[2].clearing_tool_id(),
        Some(&ToolId("flat_6".into()))
    );
    assert!(s.doc().tool(&ToolId("ball_6".into())).is_some());

    // SwapProjectMachine also resolves replacement_tool_id from QueryContext::tool_library & custom machine_definition
    let mut custom_machine = target.clone();
    custom_machine.id = "shop-custom-router".to_string();
    custom_machine.name = "Shop Custom Router".to_string();
    custom_machine.is_builtin = false;
    let lib_flat = make_flat("user_lib_flat_4", 44, 4.0);
    let user_lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "User Lib".to_string(),
        tools: vec![lib_flat.clone()],
    };
    let mut lib_choices = BTreeMap::new();
    lib_choices.insert(
        ToolId("flat_6".into()),
        SwapToolChoice::ReplaceWithId {
            replacement_tool_id: lib_flat.id.clone(),
        },
    );
    let custom_out = s
        .execute_with_context(
            Cmd::SwapProjectMachine {
                target_machine_id: custom_machine.id.clone(),
                target_machine_file: None,
                target_machine_definition: Some(Box::new(custom_machine)),
                sync_setups: true,
                choices: lib_choices,
                prune_unused: false,
                undo_label: None,
            },
            &QueryContext::empty().with_tool_library(&user_lib),
        )
        .unwrap();
    assert!(matches!(
        custom_out,
        Out::ProjectMachineSwapped {
            ref target_machine_id,
            ..
        } if target_machine_id == "shop-custom-router"
    ));
    assert_eq!(
        s.doc().setups[0].operations[0].tool_id.as_ref(),
        Some(&lib_flat.id)
    );
}

#[test]
fn tool_crud_sorted_order_vcarve_clearing_protection_force_remove_and_undo() {
    let mut s = rich_d7_session();

    // AddProjectTool rejects duplicate ID and invalid geometry
    assert_eq!(
        s.execute(Cmd::AddProjectTool {
            tool: Box::new(make_flat("flat_6", 9, 6.0)),
            undo_label: None,
        }),
        Err(ErrKind::DuplicateId {
            entity: "tool",
            id: "flat_6".into()
        })
    );
    let mut bad_geo = make_flat("bad_flat", 9, -2.0);
    if let CutterGeometry::FlatEndmill { diameter_mm, .. } = &mut bad_geo.geometry {
        *diameter_mm = 0.0;
    }
    assert!(matches!(
        s.execute(Cmd::AddProjectTool {
            tool: Box::new(bad_geo),
            undo_label: None,
        }),
        Err(ErrKind::InvalidToolGeometry { .. })
    ));
    assert_eq!(s.undo_len(), 0);

    // Valid add inserts in deterministic sorted order without dirtying Clean ops
    let added = s
        .execute(Cmd::AddProjectTool {
            tool: Box::new(make_flat("a_micro_flat", 1, 2.0)),
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(added, Out::ProjectToolAdded { tool_count: 5, .. }));
    assert_eq!(s.doc().tools[0].id, ToolId("a_micro_flat".into()));
    assert_eq!(s.doc().tools[1].id, ToolId("flat_6".into()));
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // UpdateProjectTool dirties primary, V-Carve clearing, Rest, & carryover; supports coalescing
    let mut edited = s.doc().tool(&ToolId("flat_6".into())).unwrap().clone();
    if let CutterGeometry::FlatEndmill { diameter_mm, .. } = &mut edited.geometry {
        *diameter_mm = 5.0;
    }
    let undo_before = s.undo_len();
    let upd = s
        .execute(Cmd::UpdateProjectTool {
            tool_id: ToolId("flat_6".into()),
            tool: Box::new(edited.clone()),
            undo_label: Some("Edit Flat 6".into()),
            undo_coalesce_key: Some("edit_flat_6".into()),
        })
        .unwrap();
    match upd {
        Out::ProjectToolUpdated {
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
            assert!(invalidated_op_ids.contains(&"op_rough".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
            assert!(!invalidated_op_ids.contains(&"op_unrelated".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(s.undo_len(), undo_before + 1);

    // Second edit with same coalesce key does not inflate Undo stack
    if let CutterGeometry::FlatEndmill { diameter_mm, .. } = &mut edited.geometry {
        *diameter_mm = 4.5;
    }
    s.execute(Cmd::UpdateProjectTool {
        tool_id: ToolId("flat_6".into()),
        tool: Box::new(edited),
        undo_label: Some("Edit Flat 6".into()),
        undo_coalesce_key: Some("edit_flat_6".into()),
    })
    .unwrap();
    assert_eq!(s.undo_len(), undo_before + 1);

    // DuplicateProjectTool clones cleanly without dirtying unrelated Clean ops
    let dup = s
        .execute(Cmd::DuplicateProjectTool {
            tool_id: ToolId("flat_3".into()),
            new_id: None,
            new_name: None,
            new_tool_number: None,
        })
        .unwrap();
    assert!(matches!(dup, Out::ProjectToolDuplicated { .. }));
    assert_eq!(
        s.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // RemoveProjectTool protects active V-Carve clearing tool unless force=true
    let mut s2 = rich_d7_session();
    // Detach op_rough from flat_6 so flat_6 is ONLY referenced as V-Carve clearing tool
    {
        let (mut doc, hist) = s2.into_parts();
        doc.setups[0].operations[0].tool_id = Some(ToolId("flat_3".into()));
        s2 = ProjectSession::from_parts(doc, hist);
    }
    assert_eq!(
        s2.execute(Cmd::RemoveProjectTool {
            tool_id: ToolId("flat_6".into()),
            force: false,
        }),
        Err(ErrKind::ToolInUse {
            tool_id: "flat_6".into(),
            op_count: 1,
            includes_clearing_ref: true,
        })
    );
    assert_eq!(s2.undo_len(), 0);

    // PruneUnusedProjectTools removes ball_6 while SPARING flat_6 (active V-Carve clearing tool)
    let pruned = s2
        .execute(Cmd::PruneUnusedProjectTools { undo_label: None })
        .unwrap();
    assert_eq!(
        pruned,
        Out::UnusedProjectToolsPruned {
            removed_tool_ids: vec![ToolId("ball_6".into())],
            remaining_tools: 3,
        }
    );
    assert!(s2.doc().tool(&ToolId("flat_6".into())).is_some());

    // Force removal detaches V-Carve clearing ref, dirties setup 1 + carryover setup 2, and Undo restores it
    let force_rm = s2
        .execute(Cmd::RemoveProjectTool {
            tool_id: ToolId("flat_6".into()),
            force: true,
        })
        .unwrap();
    match force_rm {
        Out::ProjectToolRemoved {
            detached_op_ids,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert_eq!(detached_op_ids, vec!["op_vcarve".to_string()]);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(s2.doc().tool(&ToolId("flat_6".into())).is_none());
    assert!(
        s2.doc().setups[0].operations[2]
            .clearing_tool_id()
            .is_none()
    );

    assert!(s2.undo().is_some());
    assert!(s2.doc().tool(&ToolId("flat_6".into())).is_some());
    assert_eq!(
        s2.doc().setups[0].operations[2].clearing_tool_id(),
        Some(&ToolId("flat_6".into()))
    );
}

#[test]
fn sync_project_tools_and_preset_upsert_remove_dirty_primary_clearing_rest_and_carryover() {
    let mut s = rich_d7_session();
    let mut updated_flat6 = s.doc().tool(&ToolId("flat_6".into())).unwrap().clone();
    if let CutterGeometry::FlatEndmill {
        flute_length_mm, ..
    } = &mut updated_flat6.geometry
    {
        *flute_length_mm = 22.0;
    }
    let fresh_tool = make_flat("flat_10", 10, 10.0);

    // Sync with overwrite_existing=true & prune_unused=false updates flat_6, adds flat_10, dirties ops + Rest + carryover
    let synced = s
        .execute(Cmd::SyncProjectTools {
            tools: vec![updated_flat6.clone(), fresh_tool],
            overwrite_existing: true,
            prune_unused: false,
            undo_label: None,
        })
        .unwrap();
    match synced {
        Out::ProjectToolsSynced {
            added_ids,
            updated_ids,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert!(changed);
            assert_eq!(added_ids, vec![ToolId("flat_10".into())]);
            assert_eq!(updated_ids, vec![ToolId("flat_6".into())]);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_rough".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(
        (s.doc()
            .tool(&ToolId("flat_6".into()))
            .unwrap()
            .geometry
            .flute_length_mm()
            - 22.0)
            .abs()
            < 1e-9
    );

    // Reset statuses to Clean and test UpsertProjectToolPreset & RemoveProjectToolPreset
    let mut s2 = rich_d7_session();
    assert!(matches!(
        s2.execute(Cmd::UpsertProjectToolPreset {
            tool_id: ToolId("flat_6".into()),
            preset: Box::new(sample_preset("bad_rpm", 0.0, 600.0)),
            undo_label: None,
        }),
        Err(ErrKind::InvalidCuttingParams {
            field: "spindle_rpm",
            ..
        })
    ));
    assert_eq!(s2.undo_len(), 0);

    let upserted = s2
        .execute(Cmd::UpsertProjectToolPreset {
            tool_id: ToolId("flat_6".into()),
            preset: Box::new(sample_preset("shop_al6061", 15_000.0, 950.0)),
            undo_label: None,
        })
        .unwrap();
    match upserted {
        Out::ProjectToolPresetUpserted {
            created,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert!(created);
            assert!(changed);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_rough".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    // Remove preset referenced by op_rough & op_vcarve ("plywood") clears dangling preset refs & dirties
    let removed = s2
        .execute(Cmd::RemoveProjectToolPreset {
            tool_id: ToolId("flat_6".into()),
            preset_id: "plywood".into(),
        })
        .unwrap();
    assert!(matches!(
        removed,
        Out::ProjectToolPresetRemoved { ref preset_id, .. } if preset_id == "plywood"
    ));
    assert_eq!(s2.doc().setups[0].operations[0].preset_id, None);
    if let Some(StrategyParams::VCarve(vp)) = &s2.doc().setups[0].operations[2].strategy {
        assert_eq!(vp.clearing_preset_id, None);
    }

    // Removing missing preset fails cleanly
    assert_eq!(
        s2.execute(Cmd::RemoveProjectToolPreset {
            tool_id: ToolId("flat_6".into()),
            preset_id: "nonexistent".into(),
        }),
        Err(ErrKind::PresetNotFound {
            tool_id: "flat_6".into(),
            preset_id: "nonexistent".into(),
        })
    );
}

#[test]
fn apply_matching_material_presets_dirties_auto_material_preset_ops_on_material_switch() {
    let mut s = rich_d7_session();
    {
        let (mut doc, hist) = s.into_parts();
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        doc.setups[0].operations[0].preset_id = Some(chip_tools::AUTO_MATERIAL_PRESET_ID.into());
        if let Some(StrategyParams::VCarve(vp)) = &mut doc.setups[0].operations[2].strategy {
            vp.clearing_preset_id = Some(chip_tools::AUTO_MATERIAL_PRESET_ID.into());
        }
        s = ProjectSession::from_parts(doc, hist);
    }

    let out = s
        .execute(Cmd::ApplyMatchingMaterialPresets {
            workpiece_material: Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID)),
            undo_label: None,
        })
        .unwrap();
    match out {
        Out::MaterialPresetsApplied {
            material_id,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert_eq!(material_id, ALUMINUM_6061_T6_ID);
            assert!(changed);
            assert_eq!(
                invalidated_setup_ids,
                vec!["setup_1".to_string(), "setup_2".to_string()]
            );
            assert!(invalidated_op_ids.contains(&"op_rough".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
            assert!(!invalidated_op_ids.contains(&"op_unrelated".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    // Auto-derived bindings stay bound to AUTO_MATERIAL_PRESET_ID and are dirtied
    assert_eq!(
        s.doc().setups[0].operations[0].preset_id.as_deref(),
        Some(chip_tools::AUTO_MATERIAL_PRESET_ID)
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
        s.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn update_project_properties_builder_defaults_optional_fields_cleanly() {
    let cmd = Cmd::update_project_properties()
        .with_name("Builder Rename")
        .with_display_units(DisplayUnit::Inch)
        .with_undo_label("Rename & Units")
        .with_undo_coalesce_key(Some("prop_edit".to_string()))
        .build();

    assert_eq!(
        cmd,
        Cmd::UpdateProjectProperties {
            name: Some("Builder Rename".to_string()),
            display_units: Some(DisplayUnit::Inch),
            workpiece_material: None,
            machine_id: None,
            machine_file: None,
            machine_definition: None,
            sync_setups: false,
            apply_matching_presets: false,
            undo_label: Some("Rename & Units".to_string()),
            undo_coalesce_key: Some("prop_edit".to_string()),
        }
    );

    let mut session = ProjectSession::new(ProjectDocument::new("Original"));
    let from_cmd: Cmd = Cmd::update_project_properties()
        .with_name("Updated Via Builder")
        .into();
    session.execute(from_cmd).unwrap();
    assert_eq!(session.doc().project_name, "Updated Via Builder");
}
