//! Comprehensive unit and `serde_json` round-trip tests for all 15 D4 workholding, modular
//! fixture-plate hardware, and workholding wizard commands (`commands/workholding.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
    Operation, OperationKind, OperationStatus, PinWcsZDatum, RestMachiningMode, RotaryAxisKind,
    RotaryDriveMode, RotaryFixturePreset, Setup, SharedAvoidRegion, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_tools::{CutterGeometry, default_starter_tool_library};
use serde::{Deserialize, Serialize};

use crate::{
    commands::{CommandError, CommandOutcome, ProjectCommand},
    document::{ModelEntry, ModelRole, ProjectDocument},
    query::QueryContext,
    session::ProjectSession,
    wizards::{
        FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, FlipJigPinCount, SoftJawConfig,
        SoftJawOutputMode,
    },
};

fn bracket_cad() -> CadDocument {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap()
}

fn make_session_with_carryover_and_unrelated() -> ProjectSession {
    let mut doc = ProjectDocument::new("D4 Test");
    let mut op0 = Operation::new("op_s0", "Pocket S0", OperationKind::Pocket2D);
    op0.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op0);

    let mut s1 = Setup::new("setup_2", "Setup 2 Carryover", WorkOffsetSlot::G55);
    s1.carryover_from_setup_id = Some(doc.setups[0].id.clone());
    let mut op1 = Operation::new("op_s1", "Finish S1", OperationKind::Contour2D);
    op1.runtime_status = OperationStatus::Clean;
    s1.operations.push(op1);
    doc.setups.push(s1);

    let mut s2 = Setup::new("setup_3", "Setup 3 Unrelated", WorkOffsetSlot::G56);
    let mut op2 = Operation::new("op_s2", "Unrelated S2", OperationKind::Contour2D);
    op2.runtime_status = OperationStatus::Clean;
    s2.operations.push(op2);
    doc.setups.push(s2);

    ProjectSession::new(doc)
}

fn make_wizard_session() -> (ProjectSession, CadDocument) {
    let cad = bracket_cad();
    let mut doc = ProjectDocument::new("D4 Wizard Test");
    let lib = default_starter_tool_library();
    if let Some(drill) = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
    {
        doc.ensure_tool_embedded(drill);
    }
    if let Some(em) = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    {
        doc.ensure_tool_embedded(em);
    }
    let mut op = Operation::new("op_clean", "Clean Op", OperationKind::Pocket2D);
    op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op);

    let mut s_carry = Setup::new("setup_carry", "Carryover", WorkOffsetSlot::G57);
    s_carry.carryover_from_setup_id = Some(doc.setups[0].id.clone());
    let mut op_c = Operation::new("op_c", "Carry Op", OperationKind::Contour2D);
    op_c.runtime_status = OperationStatus::Clean;
    s_carry.operations.push(op_c);
    doc.setups.push(s_carry);

    (ProjectSession::new(doc), cad)
}

#[test]
fn d4_all_15_commands_serde_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct CW {
        cmd: ProjectCommand,
    }
    let vise = FixtureBody::default_vise("vise_1", "Machinist Vise");
    let pin = FixturePlatePin::new(
        "pin_1",
        "Datum Pin",
        GridCoord { col: 0, row: 0 },
        6.0,
        6.0,
        true,
    );
    let clamp = FixturePlateClamp::default_at(
        "clamp_1",
        "Strap Clamp",
        GridCoord { col: 1, row: 0 },
        90.0,
        6.0,
    );
    let cmds = vec![
        ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(vise.clone()),
            register_fixture_model: Some(ModelEntry {
                id: "fix_m1".to_string(),
                path: "vise.step".to_string(),
                role: ModelRole::Fixture,
                sha256: String::new(),
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            }),
            undo_label: Some("Add Vise".to_string()),
        },
        ProjectCommand::UpdateFixture {
            setup_idx: 0,
            fixture_idx: 0,
            fixture: Box::new(vise.clone()),
            undo_label: None,
        },
        ProjectCommand::ReplaceSetupFixtures {
            setup_idx: 0,
            fixtures: vec![vise],
            undo_label: Some("Replace".to_string()),
        },
        ProjectCommand::RemoveFixture {
            setup_idx: 0,
            fixture_idx: 0,
        },
        ProjectCommand::DuplicateFixture {
            setup_idx: 0,
            fixture_idx: 0,
        },
        ProjectCommand::ReorderFixture {
            setup_idx: 0,
            from_idx: 0,
            to_slot: 2,
        },
        ProjectCommand::SetSetupAutoAvoidFixtures {
            setup_idx: 0,
            enabled: true,
        },
        ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: 0,
            pin: pin.clone(),
            snap_to_nearest_valid: true,
        },
        ProjectCommand::UpdatePlateDowelPin {
            setup_idx: 0,
            fixture_idx: 0,
            pin_idx: 0,
            pin,
            snap_to_nearest_valid: false,
        },
        ProjectCommand::AddPlateClamp {
            setup_idx: 0,
            fixture_idx: 0,
            clamp: clamp.clone(),
            snap_to_nearest_valid: false,
        },
        ProjectCommand::UpdatePlateClamp {
            setup_idx: 0,
            fixture_idx: 0,
            clamp_idx: 0,
            clamp,
            snap_to_nearest_valid: true,
        },
        ProjectCommand::RemovePlateHardware {
            setup_idx: 0,
            fixture_idx: 0,
            hardware_id: "pin_1".to_string(),
        },
        ProjectCommand::ApplyFlipJigWizard {
            setup_idx: 0,
            config: Box::new(FlipJigConfig::default()),
        },
        ProjectCommand::ApplySoftJawWizard {
            setup_idx: 0,
            config: Box::new(SoftJawConfig::default()),
        },
        ProjectCommand::ApplyFixturePlateWizard {
            setup_idx: 0,
            config: Box::new(FixturePlateWorkflowConfig::default()),
        },
    ];
    assert_eq!(cmds.len(), 15);
    for cmd in cmds {
        let encoded = toml::to_string(&CW { cmd: cmd.clone() }).unwrap();
        let back: CW = toml::from_str(&encoded).unwrap();
        assert_eq!(back.cmd, cmd);
    }
}

#[test]
fn add_fixture_allocates_collision_free_ids_syncs_rotary_chuck_and_dirties_carryover() {
    let mut session = make_session_with_carryover_and_unrelated();
    {
        let (mut doc, hist) = session.into_parts();
        doc.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        doc.setups[0].rotary.axis = RotaryAxisKind::XAxis;
        session = ProjectSession::from_parts(doc, hist);
    }

    // 1. Add fixture model with auto-ID, delete first, add another -> collision-free IDs!
    let mut model_fix_a = FixtureBody::default_toe_clamp("", "Clamp A", DVec2::new(20.0, 0.0), 0.0);
    model_fix_a.id.clear();
    let id_a = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(model_fix_a),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap()
    {
        CommandOutcome::FixtureAdded {
            fixture_id,
            invalidated_setup_ids,
            ..
        } => {
            assert_eq!(invalidated_setup_ids, vec!["setup_1", "setup_2"]);
            fixture_id
        }
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    let mut fix_b = FixtureBody::default_toe_clamp("", "Clamp B", DVec2::new(-20.0, 0.0), 180.0);
    fix_b.id.clear();
    let id_b = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(fix_b),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap()
    {
        CommandOutcome::FixtureAdded { fixture_id, .. } => fixture_id,
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_ne!(id_a, id_b);

    // Delete first fixture, then add another auto-ID -> must NEVER collide with id_b!
    session
        .execute(ProjectCommand::RemoveFixture {
            setup_idx: 0,
            fixture_idx: 0,
        })
        .unwrap();
    let mut fix_c = FixtureBody::default_toe_clamp("", "Clamp C", DVec2::new(0.0, 20.0), 90.0);
    fix_c.id.clear();
    let id_c = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(fix_c),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap()
    {
        CommandOutcome::FixtureAdded { fixture_id, .. } => fixture_id,
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_ne!(id_c, id_b);

    // Explicit duplicate ID rejected with zero Undo!
    let undo_before = session.undo_len();
    let dup_err = session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_toe_clamp(
                &id_b,
                "Dup",
                DVec2::ZERO,
                0.0,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap_err();
    assert!(matches!(
        dup_err,
        CommandError::DuplicateId {
            entity: "fixture",
            ..
        }
    ));
    assert_eq!(session.undo_len(), undo_before);

    // Rotary fixture add syncs setup.rotary.{chuck_diameter, chuck_length}
    let mut rot_fix = FixtureBody::default_rotary_module(
        "rot_1",
        "4th Axis",
        RotaryFixturePreset::CarveraAir4thAxis,
    );
    if let FixtureKind::RotaryModule(ref mut spec) = rot_fix.kind {
        spec.chuck_diameter = ParamLength::from_mm(63.5);
        spec.chuck_length = ParamLength::from_mm(28.0);
    }
    session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(rot_fix),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    assert!((session.doc().setups[0].rotary.chuck_diameter.value_mm - 63.5).abs() < 1e-9);
    assert!((session.doc().setups[0].rotary.chuck_length.value_mm - 28.0).abs() < 1e-9);

    // Undo restores prior rotary chuck dims & fixture count
    assert!(session.undo().is_some());
    assert!((session.doc().setups[0].rotary.chuck_diameter.value_mm - 63.5).abs() > 1e-3);
}

#[test]
fn remove_fixture_prunes_op_keepout_rest_and_wcs_datum_pin_atomically() {
    let mut doc = ProjectDocument::new("RemoveFixture Cascade");
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { ref mut pins, .. } = plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Datum Pin",
            GridCoord { col: 0, row: 0 },
            6.0,
            6.0,
            true,
        ));
    }
    doc.setups[0].fixtures.push(plate);
    doc.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_1".to_string(),
        pin_id: "pin_1".to_string(),
        z_datum: PinWcsZDatum::PlateTop,
    };
    let mut op0 = Operation::new("op_s0", "Op 0", OperationKind::Pocket2D);
    op0.avoid.fixture_ids.push("plate_1".to_string());
    op0.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op0);

    // Shared avoid region referencing plate_1 linked in Setup 2, plus a downstream Rest op in Setup 2
    let mut shared = SharedAvoidRegion::new("avoid_plate", "Plate Avoid");
    shared.fixture_ids.push("plate_1".to_string());
    doc.avoid_regions.push(shared);

    let mut s2 = Setup::new("setup_2", "Linked Setup", WorkOffsetSlot::G55);
    let mut op_linked = Operation::new("op_s2_linked", "Linked", OperationKind::Pocket2D);
    op_linked
        .avoid
        .shared_region_ids
        .push("avoid_plate".to_string());
    op_linked.runtime_status = OperationStatus::Clean;
    let mut op_rest = Operation::new("op_s2_rest", "Rest", OperationKind::Pocket2D);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec!["op_s2_linked".to_string()],
    };
    op_rest.runtime_status = OperationStatus::Clean;
    s2.operations.push(op_linked);
    s2.operations.push(op_rest);
    doc.setups.push(s2);

    // Unrelated Setup 3 must remain Clean
    let mut s3 = Setup::new("setup_3", "Unrelated", WorkOffsetSlot::G56);
    let mut op_u = Operation::new("op_s3", "Unrelated", OperationKind::Contour2D);
    op_u.runtime_status = OperationStatus::Clean;
    s3.operations.push(op_u);
    doc.setups.push(s3);

    let mut session = ProjectSession::new(doc);
    let out = session
        .execute(ProjectCommand::RemoveFixture {
            setup_idx: 0,
            fixture_idx: 0,
        })
        .unwrap();

    match out {
        CommandOutcome::FixtureRemoved {
            removed_fixture_id,
            remaining_fixtures,
            cleared_wcs_pin_datum,
            invalidated_op_ids,
            ..
        } => {
            assert_eq!(removed_fixture_id, "plate_1");
            assert_eq!(remaining_fixtures, 0);
            assert!(cleared_wcs_pin_datum);
            assert!(invalidated_op_ids.contains(&"op_s0".to_string()));
            assert!(invalidated_op_ids.contains(&"op_s2_linked".to_string()));
            assert!(invalidated_op_ids.contains(&"op_s2_rest".to_string()));
            assert!(!invalidated_op_ids.contains(&"op_s3".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    assert!(
        session.doc().setups[0].operations[0]
            .avoid
            .fixture_ids
            .is_empty()
    );
    assert!(session.doc().avoid_regions[0].fixture_ids.is_empty());
    assert!(matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint { .. }
    ));
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Undo restores fixture, WCS datum pin, and clean states atomically!
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups[0].fixtures.len(), 1);
    assert!(matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::FixtureDatumPin { .. }
    ));
    assert_eq!(session.doc().avoid_regions[0].fixture_ids, vec!["plate_1"]);
    assert_eq!(
        session.doc().setups[1].operations[1].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn duplicate_reorder_update_replace_and_auto_avoid_fixtures() {
    let mut session = make_session_with_carryover_and_unrelated();
    session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_vise("vise_1", "Main Vise")),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_spoilboard("sb_1", "Spoilboard")),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();

    // Duplicate index 0 -> inserts deterministically at index 1 named "Main Vise (Copy)"
    let dup = session
        .execute(ProjectCommand::DuplicateFixture {
            setup_idx: 0,
            fixture_idx: 0,
        })
        .unwrap();
    match dup {
        CommandOutcome::FixtureDuplicated {
            source_idx,
            new_idx,
            new_name,
            invalidated_setup_ids,
            ..
        } => {
            assert_eq!(source_idx, 0);
            assert_eq!(new_idx, 1);
            assert_eq!(new_name, "Main Vise (Copy)");
            assert_eq!(invalidated_setup_ids, vec!["setup_1", "setup_2"]);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(session.doc().setups[0].fixtures[2].id, "sb_1");

    // Reorder no-op pushes 0 Undo
    let undo_before = session.undo_len();
    let noop = session
        .execute(ProjectCommand::ReorderFixture {
            setup_idx: 0,
            from_idx: 0,
            to_slot: 1,
        })
        .unwrap();
    assert!(matches!(
        noop,
        CommandOutcome::FixtureReordered { changed: false, .. }
    ));
    assert_eq!(session.undo_len(), undo_before);

    // Reorder moves sb_1 (idx 2) to slot 0 without dirtying unrelated setup
    let moved = session
        .execute(ProjectCommand::ReorderFixture {
            setup_idx: 0,
            from_idx: 2,
            to_slot: 0,
        })
        .unwrap();
    assert!(matches!(
        moved,
        CommandOutcome::FixtureReordered {
            to_idx: 0,
            changed: true,
            ..
        }
    ));
    assert_eq!(session.doc().setups[0].fixtures[0].id, "sb_1");
    assert_eq!(
        session.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // UpdateFixture no-op pushes 0 Undo; actual edit updates + dirties carryover
    let cur = session.doc().setups[0].fixtures[0].clone();
    let undo_before = session.undo_len();
    let upd_noop = session
        .execute(ProjectCommand::UpdateFixture {
            setup_idx: 0,
            fixture_idx: 0,
            fixture: Box::new(cur.clone()),
            undo_label: None,
        })
        .unwrap();
    assert!(matches!(
        upd_noop,
        CommandOutcome::FixtureUpdated { changed: false, .. }
    ));
    assert_eq!(session.undo_len(), undo_before);

    let mut edited = cur;
    edited.name = "MDF Spoilboard Updated".to_string();
    let upd = session
        .execute(ProjectCommand::UpdateFixture {
            setup_idx: 0,
            fixture_idx: 0,
            fixture: Box::new(edited),
            undo_label: Some("Rename Fixture".to_string()),
        })
        .unwrap();
    assert!(matches!(
        upd,
        CommandOutcome::FixtureUpdated { changed: true, .. }
    ));
    assert_eq!(session.peek_undo_label(), Some("Rename Fixture"));

    // SetSetupAutoAvoidFixtures toggle + no-op
    let cur_auto = session.doc().setups[0].auto_avoid_fixtures_on_rapids;
    let toggled = session
        .execute(ProjectCommand::SetSetupAutoAvoidFixtures {
            setup_idx: 0,
            enabled: !cur_auto,
        })
        .unwrap();
    assert!(matches!(
        toggled,
        CommandOutcome::SetupAutoAvoidFixturesUpdated { changed: true, .. }
    ));
    let undo_before = session.undo_len();
    let same = session
        .execute(ProjectCommand::SetSetupAutoAvoidFixtures {
            setup_idx: 0,
            enabled: !cur_auto,
        })
        .unwrap();
    assert!(matches!(
        same,
        CommandOutcome::SetupAutoAvoidFixturesUpdated { changed: false, .. }
    ));
    assert_eq!(session.undo_len(), undo_before);

    // ReplaceSetupFixtures rejects duplicate IDs with zero Undo
    let undo_before = session.undo_len();
    let rep_err = session
        .execute(ProjectCommand::ReplaceSetupFixtures {
            setup_idx: 0,
            fixtures: vec![
                FixtureBody::default_vise("dup", "V1"),
                FixtureBody::default_vise("dup", "V2"),
            ],
            undo_label: None,
        })
        .unwrap_err();
    assert!(matches!(
        rep_err,
        CommandError::DuplicateId {
            entity: "fixture",
            ..
        }
    ));
    assert_eq!(session.undo_len(), undo_before);
}

#[test]
fn plate_hardware_prevalidates_slots_preserves_clamp_dims_and_resets_wcs_datum_pin() {
    let mut session = make_session_with_carryover_and_unrelated();
    let plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW Half-Inch",
        FixturePlatePreset::SmwImperialHalfInch,
    );
    session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(plate),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();

    // On AlternatingCheckerboard: (0, 0) is Threaded; (1, 0) is ReamedDowel!
    // Attempting to add a dowel pin at (0, 0) with snap=false MUST fail pre-mutation with 0 Undo!
    let undo_before = session.undo_len();
    let bad_pin = FixturePlatePin::new(
        "pin_bad",
        "Bad Pin",
        GridCoord { col: 0, row: 0 },
        6.0,
        6.0,
        true,
    );
    let err = session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: 0,
            pin: bad_pin,
            snap_to_nearest_valid: false,
        })
        .unwrap_err();
    assert!(matches!(err, CommandError::InvalidPlateSlot { .. }));
    assert_eq!(session.undo_len(), undo_before);

    // Valid dowel pin at (1, 0) succeeds and sets is_reference_datum = true
    let good_pin = FixturePlatePin::new(
        "",
        "Ref Pin 1",
        GridCoord { col: 1, row: 0 },
        6.0,
        6.0,
        true,
    );
    let pin1_id = match session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: 0,
            pin: good_pin,
            snap_to_nearest_valid: false,
        })
        .unwrap()
    {
        CommandOutcome::PlateDowelPinAdded {
            pin_id, col, row, ..
        } => {
            assert_eq!((col, row), (1, 0));
            pin_id
        }
        other => panic!("unexpected outcome: {other:?}"),
    };

    // Second pin with is_reference_datum=true clears first pin's flag
    let pin2 = FixturePlatePin::new(
        "",
        "Ref Pin 2",
        GridCoord { col: -1, row: 0 },
        6.0,
        6.0,
        true,
    );
    let pin2_id = match session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: 0,
            pin: pin2,
            snap_to_nearest_valid: false,
        })
        .unwrap()
    {
        CommandOutcome::PlateDowelPinAdded { pin_id, .. } => pin_id,
        other => panic!("unexpected outcome: {other:?}"),
    };
    if let FixtureKind::FixturePlate { pins, .. } = &session.doc().setups[0].fixtures[0].kind {
        assert!(!pins[0].is_reference_datum);
        assert!(pins[1].is_reference_datum);
    }

    // AddPlateClamp with distinct bolt_diameter (6.0) vs strap_height (12.0) — verifies no mix-up!
    let mut clamp =
        FixturePlateClamp::default_at("", "M6 Clamp", GridCoord { col: 0, row: 0 }, 0.0, 6.0);
    clamp.bolt_diameter = ParamLength::from_mm(6.0);
    clamp.strap_height = ParamLength::from_mm(12.0);
    let clamp_id = match session
        .execute(ProjectCommand::AddPlateClamp {
            setup_idx: 0,
            fixture_idx: 0,
            clamp,
            snap_to_nearest_valid: false,
        })
        .unwrap()
    {
        CommandOutcome::PlateClampAdded {
            clamp_id, col, row, ..
        } => {
            assert_eq!((col, row), (0, 0));
            clamp_id
        }
        other => panic!("unexpected outcome: {other:?}"),
    };
    if let FixtureKind::FixturePlate { clamps, .. } = &session.doc().setups[0].fixtures[0].kind {
        assert!((clamps[0].bolt_diameter.value_mm - 6.0).abs() < 1e-9);
        assert!((clamps[0].strap_height.value_mm - 12.0).abs() < 1e-9);
    }

    // UpdatePlateClamp rejects non-positive strap_height_mm with 0 Undo
    let undo_before = session.undo_len();
    let mut bad_clamp =
        FixturePlateClamp::default_at(&clamp_id, "Bad", GridCoord { col: 0, row: 0 }, 0.0, 6.0);
    bad_clamp.strap_height = ParamLength::from_mm(0.0);
    let err = session
        .execute(ProjectCommand::UpdatePlateClamp {
            setup_idx: 0,
            fixture_idx: 0,
            clamp_idx: 0,
            clamp: bad_clamp,
            snap_to_nearest_valid: false,
        })
        .unwrap_err();
    assert!(matches!(err, CommandError::InvalidFixtureConfig { .. }));
    assert_eq!(session.undo_len(), undo_before);

    // Anchor WCS to pin2, then RemovePlateHardware(pin2_id) -> resets WCS to StockBoxPoint + dirties carryover
    {
        let (mut doc, hist) = session.into_parts();
        doc.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: "plate_1".to_string(),
            pin_id: pin2_id.clone(),
            z_datum: PinWcsZDatum::PlateTop,
        };
        doc.setups[1].operations[0].runtime_status = OperationStatus::Clean;
        session = ProjectSession::from_parts(doc, hist);
    }
    let rem = session
        .execute(ProjectCommand::RemovePlateHardware {
            setup_idx: 0,
            fixture_idx: 0,
            hardware_id: pin2_id,
        })
        .unwrap();
    match rem {
        CommandOutcome::PlateHardwareRemoved {
            cleared_wcs_pin_datum,
            invalidated_setup_ids,
            ..
        } => {
            assert!(cleared_wcs_pin_datum);
            assert_eq!(invalidated_setup_ids, vec!["setup_1", "setup_2"]);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint { .. }
    ));
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // UpdatePlateDowelPin on remaining pin1 works + Undo restores
    let mut upd_pin = FixturePlatePin::new(
        &pin1_id,
        "Pin 1 Tall",
        GridCoord { col: 1, row: 0 },
        6.0,
        10.0,
        true,
    );
    upd_pin.protrusion = ParamLength::from_mm(10.0);
    let upd_out = session
        .execute(ProjectCommand::UpdatePlateDowelPin {
            setup_idx: 0,
            fixture_idx: 0,
            pin_idx: 0,
            pin: upd_pin,
            snap_to_nearest_valid: false,
        })
        .unwrap();
    assert!(matches!(
        upd_out,
        CommandOutcome::PlateDowelPinUpdated { changed: true, .. }
    ));
}

#[test]
fn wizards_require_cad_context_pick_tools_allocate_unique_ids_and_undo_atomically() {
    let (mut session, cad) = make_wizard_session();

    // Missing CAD context fails cleanly with zero Undo
    let err = session
        .execute(ProjectCommand::ApplyFlipJigWizard {
            setup_idx: 0,
            config: Box::new(FlipJigConfig::default()),
        })
        .unwrap_err();
    assert!(matches!(err, CommandError::MissingCadContext { .. }));
    assert_eq!(session.undo_len(), 0);

    let qctx = QueryContext::empty().with_primary_cad(&cad);

    // Run FlipJig wizard TWICE -> globally unique setup & sketch IDs, auto-picked tool, atomic Undo!
    let fj_cfg = FlipJigConfig {
        flip_axis: FlipAxis::XAxis,
        pin_count: FlipJigPinCount::TwoOnAxis,
        include_spoilboard_setup: true,
        ..FlipJigConfig::default()
    };

    let out1 = session
        .execute_with_context(
            ProjectCommand::ApplyFlipJigWizard {
                setup_idx: 0,
                config: Box::new(fj_cfg.clone()),
            },
            &qctx,
        )
        .unwrap();
    let (s2_id_1, sk_id_1) = match out1 {
        CommandOutcome::FlipJigWizardApplied {
            flip_setup_id,
            pin_sketch_id,
            spoilboard_setup_id,
            ..
        } => {
            assert!(spoilboard_setup_id.is_some());
            (flip_setup_id, pin_sketch_id)
        }
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert!(session.doc().setups[0].operations[0].tool_id.is_some());

    let out2 = session
        .execute_with_context(
            ProjectCommand::ApplyFlipJigWizard {
                setup_idx: 0,
                config: Box::new(fj_cfg),
            },
            &qctx,
        )
        .unwrap();
    let (s2_id_2, sk_id_2) = match out2 {
        CommandOutcome::FlipJigWizardApplied {
            flip_setup_id,
            pin_sketch_id,
            ..
        } => (flip_setup_id, pin_sketch_id),
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_ne!(s2_id_1, s2_id_2);
    assert_ne!(sk_id_1, sk_id_2);

    // Single Undo reverts the second flip-jig run completely
    let setups_before_undo = session.doc().setups.len();
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups.len(), setups_before_undo - 2);

    // SoftJaw wizard: PrintableStl mode returns STL bytes without pushing Undo; Both adds setup + auto-picks endmill
    let undo_before = session.undo_len();
    let stl_only = SoftJawConfig {
        output_mode: SoftJawOutputMode::PrintableStl,
        ..SoftJawConfig::default()
    };
    let sj_stl = session
        .execute_with_context(
            ProjectCommand::ApplySoftJawWizard {
                setup_idx: 0,
                config: Box::new(stl_only),
            },
            &qctx,
        )
        .unwrap();
    match sj_stl {
        CommandOutcome::SoftJawWizardApplied {
            jaw_setup_idx,
            fixed_jaw_stl,
            movable_jaw_stl,
            ..
        } => {
            assert!(jaw_setup_idx.is_none());
            assert!(fixed_jaw_stl.as_ref().is_some_and(|b| !b.is_empty()));
            assert!(movable_jaw_stl.as_ref().is_some_and(|b| !b.is_empty()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(session.undo_len(), undo_before);

    let sj_both = session
        .execute_with_context(
            ProjectCommand::ApplySoftJawWizard {
                setup_idx: 0,
                config: Box::new(SoftJawConfig::default()),
            },
            &qctx,
        )
        .unwrap();
    match sj_both {
        CommandOutcome::SoftJawWizardApplied {
            jaw_setup_idx,
            created_op_ids,
            ..
        } => {
            let idx = jaw_setup_idx.expect("machining setup created");
            assert!(!created_op_ids.is_empty());
            assert!(
                session.doc().setups[idx]
                    .operations
                    .iter()
                    .all(|o| o.tool_id.is_some())
            );
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(session.undo_len(), undo_before + 1);

    // FixturePlate wizard on fresh session
    let (mut fp_session, fp_cad) = make_wizard_session();
    let mut cad_map = BTreeMap::new();
    cad_map.insert("part_1".to_string(), fp_cad);
    let fp_ctx = QueryContext::empty().with_cad_docs(&cad_map);
    let fp_out = fp_session
        .execute_with_context(
            ProjectCommand::ApplyFixturePlateWizard {
                setup_idx: 0,
                config: Box::new(FixturePlateWorkflowConfig::default()),
            },
            &fp_ctx,
        )
        .unwrap();
    match fp_out {
        CommandOutcome::FixturePlateWizardApplied {
            fixture_id,
            pin_count,
            clamp_count,
            report,
            ..
        } => {
            assert!(!fixture_id.is_empty());
            assert_eq!(pin_count, 2);
            assert_eq!(clamp_count, 2);
            assert!(report.vise_prep_setup_idx.is_some());
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(fp_session.undo_len(), 1);
    assert!(fp_session.undo().is_some());
    assert_eq!(fp_session.doc().setups.len(), 2);
}
