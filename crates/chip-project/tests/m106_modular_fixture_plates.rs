#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    FixtureBody, FixtureGridPattern, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlatePreset, FixtureZRef, GridCoord, Operation, OperationKind, OperationStatus,
    RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation,
};
use chip_math::ParamLength;
use chip_project::{
    CommandOutcome, DiagnosticSeverity, ProjectCommand, ProjectDocument, ProjectSession,
    compute_operation_input_hash, validate_project,
};

#[test]
fn fixture_plate_toml_roundtrip_preserves_schema_v3_and_zero_diff_on_plain_projects() {
    // 1. Plain project without fixture plates keeps schema_version = 3 and omits fixtures completely
    let plain = ProjectDocument::new("Plain v3 Project");
    assert_eq!(plain.schema_version, 3);
    let plain_toml = plain.to_toml_string().unwrap();
    assert!(plain_toml.contains("schema_version = 3"));
    assert!(!plain_toml.contains("fixtures"));

    // 2. Project with SMW 20mm fixture plate + 2 pins + 2 clamps round-trips losslessly
    let mut session = ProjectSession::new(ProjectDocument::new("Modular Plate Project"));
    let fix_idx = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_fixture_plate(
                String::new(),
                FixturePlatePreset::SmwMetric20mm.short_name().to_string(),
                FixturePlatePreset::SmwMetric20mm,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap()
    {
        CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
        other => panic!("expected FixtureAdded, got {other:?}"),
    };
    session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: fix_idx,
            pin: FixturePlatePin::new(
                "pin_datum",
                "Datum Pin",
                GridCoord::new(-3, 0),
                6.0,
                12.0,
                true,
            ),
            snap_to_nearest_valid: false,
        })
        .unwrap();
    session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: fix_idx,
            pin: FixturePlatePin::new(
                "pin_align",
                "Align Pin",
                GridCoord::new(3, 0),
                6.0,
                12.0,
                false,
            ),
            snap_to_nearest_valid: false,
        })
        .unwrap();
    session
        .execute(ProjectCommand::AddPlateClamp {
            setup_idx: 0,
            fixture_idx: fix_idx,
            clamp: FixturePlateClamp::default_at(
                "clamp_f",
                "Front Clamp",
                GridCoord::new(0, -2),
                90.0,
                6.0,
            ),
            snap_to_nearest_valid: false,
        })
        .unwrap();
    let mut rear_clamp =
        FixturePlateClamp::default_at("clamp_r", "Rear Clamp", GridCoord::new(0, 2), 270.0, 6.0);
    rear_clamp.z_reference = FixtureZRef::StockBottom;
    rear_clamp.z_offset = ParamLength::from_mm(2.5);
    session
        .execute(ProjectCommand::AddPlateClamp {
            setup_idx: 0,
            fixture_idx: fix_idx,
            clamp: rear_clamp,
            snap_to_nearest_valid: false,
        })
        .unwrap();
    let proj = session.doc();

    let toml_text = proj.to_toml_string().unwrap();
    assert!(toml_text.contains("schema_version = 3"));
    assert!(toml_text.contains("type = \"fixture_plate\""));
    assert!(toml_text.contains("preset = \"smw_metric20mm\""));
    assert!(toml_text.contains("hole_pattern = \"staggered_combined\""));
    assert!(toml_text.contains("z_reference = \"stock_top\""));
    assert!(toml_text.contains("z_reference = \"stock_bottom\""));

    let reparsed = ProjectDocument::from_toml_str(&toml_text).unwrap();
    assert_eq!(reparsed.schema_version, 3);
    assert_eq!(reparsed.setups[0].fixtures, proj.setups[0].fixtures);
    assert_eq!(reparsed.to_toml_string().unwrap(), toml_text);

    // 3. Backward compatibility: legacy v3 TOML omitting `z_reference` and `z_offset` defaults to StockTop + 0.0 mm
    //    AND legacy explicit `hole_pattern = "alternating_checkerboard"` on `smw_metric20mm` deserializes verbatim!
    let legacy_toml = toml_text
        .replace("z_reference = \"stock_top\"\n", "")
        .replace(
            "hole_pattern = \"staggered_combined\"",
            "hole_pattern = \"alternating_checkerboard\"",
        );
    let legacy_reparsed = ProjectDocument::from_toml_str(&legacy_toml).unwrap();
    if let FixtureKind::FixturePlate {
        hole_pattern,
        clamps,
        ..
    } = &legacy_reparsed.setups[0].fixtures[0].kind
    {
        assert_eq!(*hole_pattern, FixtureGridPattern::AlternatingCheckerboard);
        assert_eq!(clamps[0].z_reference, FixtureZRef::StockTop);
        assert!((clamps[0].z_offset.value_mm).abs() < 1e-9);
    } else {
        panic!("expected FixturePlate");
    }

    // 4. Built-in 4th-axis RotaryModule fixture TOML roundtrip (default 4-jaw reverse + 3-jaw forward)
    let rot_idx = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_rotary_module(
                String::new(),
                RotaryFixturePreset::MakeraZ14thAxis
                    .short_name()
                    .to_string(),
                RotaryFixturePreset::MakeraZ14thAxis,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap()
    {
        CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
        other => panic!("expected FixtureAdded, got {other:?}"),
    };
    let proj = session.doc();
    assert_eq!(rot_idx, 1);
    let rot_toml = proj.to_toml_string().unwrap();
    assert!(rot_toml.contains("type = \"rotary_module\""));
    assert!(rot_toml.contains("preset = \"makera_z1_4th_axis\""));
    assert!(rot_toml.contains("chuck_kind = \"four_jaw\""));
    assert!(rot_toml.contains("jaw_orientation = \"reverse\""));
    let rot_reparsed = ProjectDocument::from_toml_str(&rot_toml).unwrap();
    assert_eq!(
        rot_reparsed.setups[0].fixtures[rot_idx],
        proj.setups[0].fixtures[rot_idx]
    );
    if let FixtureKind::RotaryModule(rot) = &rot_reparsed.setups[0].fixtures[rot_idx].kind {
        assert_eq!(rot.chuck_kind, RotaryChuckKind::FourJaw);
        assert_eq!(rot.jaw_orientation, RotaryJawOrientation::Reverse);
    } else {
        panic!("expected RotaryModule");
    }
}

#[test]
fn plate_mutations_snap_slots_enforce_single_datum_and_invalidate_cache_hashes() {
    let mut doc = ProjectDocument::new("Plate Mutations & Cache");
    doc.setups[0]
        .operations
        .push(Operation::new("op_1", "Pocket 1", OperationKind::Pocket2D));
    let mut session = ProjectSession::new(doc);

    let hash_initial = compute_operation_input_hash(session.doc(), 0, 0, 1).unwrap();

    // Insert SMW 1/2" plate via ProjectCommand::AddFixture
    let fix_idx = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_fixture_plate(
                String::new(),
                FixturePlatePreset::SmwImperialHalfInch
                    .short_name()
                    .to_string(),
                FixturePlatePreset::SmwImperialHalfInch,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap()
    {
        CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
        other => panic!("expected FixtureAdded, got {other:?}"),
    };
    let hash_with_plate = compute_operation_input_hash(session.doc(), 0, 0, 1).unwrap();
    assert_ne!(hash_initial, hash_with_plate);

    // Request a pin on threaded slot (0, 0) with snap_to_nearest_valid = true -> snaps to valid reamed slot!
    let p0_idx = match session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: fix_idx,
            pin: FixturePlatePin::new("p1", "Pin 1", GridCoord::new(0, 0), 6.35, 10.0, true),
            snap_to_nearest_valid: true,
        })
        .unwrap()
    {
        CommandOutcome::PlateDowelPinAdded { pin_idx, .. } => pin_idx,
        other => panic!("expected PlateDowelPinAdded, got {other:?}"),
    };
    assert_eq!(p0_idx, 0);
    let hash_with_pin1 = compute_operation_input_hash(session.doc(), 0, 0, 1).unwrap();
    assert_ne!(hash_with_plate, hash_with_pin1);

    // Add a second datum pin -> clears is_reference_datum on Pin 1 automatically!
    let p1_idx = match session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx: fix_idx,
            pin: FixturePlatePin::new("p2", "Pin 2", GridCoord::new(3, 0), 6.35, 10.0, true),
            snap_to_nearest_valid: true,
        })
        .unwrap()
    {
        CommandOutcome::PlateDowelPinAdded { pin_idx, .. } => pin_idx,
        other => panic!("expected PlateDowelPinAdded, got {other:?}"),
    };
    assert_eq!(p1_idx, 1);

    if let FixtureKind::FixturePlate { pins, .. } = &session.doc().setups[0].fixtures[fix_idx].kind
    {
        assert_eq!(pins.len(), 2);
        // Pin 1 was snapped off (0, 0) onto a reamed dowel slot (col + row is odd)
        assert_eq!((pins[0].grid.col + pins[0].grid.row).rem_euclid(2), 1);
        // Single reference datum uniqueness enforced
        assert!(!pins[0].is_reference_datum);
        assert!(pins[1].is_reference_datum);
    } else {
        panic!("expected FixturePlate");
    }

    // Update Pin 1 back to reference datum -> clears Pin 2
    session.legacy_doc_mut().setups[0].operations[0].runtime_status = OperationStatus::Clean;
    session
        .execute(ProjectCommand::UpdatePlateDowelPin {
            setup_idx: 0,
            fixture_idx: fix_idx,
            pin_idx: 0,
            pin: FixturePlatePin::new(
                "p1",
                "Pin 1 Updated",
                GridCoord::new(-3, 0),
                6.35,
                14.0,
                true,
            ),
            snap_to_nearest_valid: true,
        })
        .unwrap();
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    if let FixtureKind::FixturePlate { pins, .. } = &session.doc().setups[0].fixtures[fix_idx].kind
    {
        assert!(pins[0].is_reference_datum);
        assert!(!pins[1].is_reference_datum);
    }

    // Add clamp on reamed slot (1, 0) with snap_to_nearest_valid = true -> snaps to threaded slot!
    let c0_idx = match session
        .execute(ProjectCommand::AddPlateClamp {
            setup_idx: 0,
            fixture_idx: fix_idx,
            clamp: FixturePlateClamp::default_at("c1", "Clamp 1", GridCoord::new(1, 0), 0.0, 6.35),
            snap_to_nearest_valid: true,
        })
        .unwrap()
    {
        CommandOutcome::PlateClampAdded { clamp_idx, .. } => clamp_idx,
        other => panic!("expected PlateClampAdded, got {other:?}"),
    };
    let hash_with_clamp = compute_operation_input_hash(session.doc(), 0, 0, 1).unwrap();
    assert_ne!(hash_with_pin1, hash_with_clamp);

    session
        .execute(ProjectCommand::UpdatePlateClamp {
            setup_idx: 0,
            fixture_idx: fix_idx,
            clamp_idx: c0_idx,
            clamp: FixturePlateClamp::default_at(
                "c1",
                "Clamp 1 Moved",
                GridCoord::new(2, 2),
                180.0,
                6.35,
            ),
            snap_to_nearest_valid: true,
        })
        .unwrap();
    let hash_after_clamp_move = compute_operation_input_hash(session.doc(), 0, 0, 1).unwrap();
    assert_ne!(hash_with_clamp, hash_after_clamp_move);

    // Changing plate Z elevation invalidates cache hash
    let mut updated_plate = session.doc().setups[0].fixtures[fix_idx].clone();
    if let FixtureKind::FixturePlate {
        z_top_ref,
        z_offset,
        ..
    } = &mut updated_plate.kind
    {
        *z_top_ref = FixtureZRef::WcsOrigin;
        *z_offset = ParamLength::from_mm(-18.0);
    }
    session
        .execute(ProjectCommand::UpdateFixture {
            setup_idx: 0,
            fixture_idx: fix_idx,
            fixture: Box::new(updated_plate),
            undo_label: None,
        })
        .unwrap();
    let hash_after_z_change = compute_operation_input_hash(session.doc(), 0, 0, 1).unwrap();
    assert_ne!(hash_after_clamp_move, hash_after_z_change);

    // Remove hardware by ID
    session
        .execute(ProjectCommand::RemovePlateHardware {
            setup_idx: 0,
            fixture_idx: fix_idx,
            hardware_id: "c1".to_string(),
        })
        .unwrap();
    assert!(
        session
            .execute(ProjectCommand::RemovePlateHardware {
                setup_idx: 0,
                fixture_idx: fix_idx,
                hardware_id: "nonexistent".to_string(),
            })
            .is_err()
    );
    if let FixtureKind::FixturePlate { clamps, .. } =
        &session.doc().setups[0].fixtures[fix_idx].kind
    {
        assert!(clamps.is_empty());
    }
}

#[test]
fn validate_project_reports_errors_and_warnings_for_invalid_fixture_plate_slots() {
    let mut session = ProjectSession::new(ProjectDocument::new("Plate Validation"));
    // Use an alternating-checkerboard preset (`SmwImperialHalfInch`) to verify strict pin/clamp
    // hole-kind mismatch diagnostics alongside duplicate-slot and out-of-bounds checks.
    let fix_idx = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_fixture_plate(
                String::new(),
                FixturePlatePreset::SmwImperialHalfInch
                    .short_name()
                    .to_string(),
                FixturePlatePreset::SmwImperialHalfInch,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap()
    {
        CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
        other => panic!("expected FixtureAdded, got {other:?}"),
    };
    let mut proj = session.into_document();

    // Populate intentionally malformed plate placements (simulating a hand-edited .chip.toml)
    // to exercise `validate_project` diagnostics directly:
    let FixtureKind::FixturePlate { pins, clamps, .. } = &mut proj.setups[0].fixtures[fix_idx].kind
    else {
        panic!("expected FixturePlate");
    };
    // 1. Valid pin at (-1, 0)
    pins.push(FixturePlatePin::new(
        "p_ok",
        "OK Pin",
        GridCoord::new(-1, 0),
        6.0,
        10.0,
        true,
    ));
    // 2. Error: pin on threaded-only hole (0, 0)
    pins.push(FixturePlatePin::new(
        "p_bad",
        "Wrong Hole Pin",
        GridCoord::new(0, 0),
        6.0,
        10.0,
        false,
    ));
    // 3. Error: duplicate pin on (-1, 0)
    pins.push(FixturePlatePin::new(
        "p_dup",
        "Dup Pin",
        GridCoord::new(-1, 0),
        6.0,
        10.0,
        false,
    ));
    // 4. Error: clamp on reamed-only hole (1, 0)
    clamps.push(FixturePlateClamp::default_at(
        "c_bad",
        "Wrong Hole Clamp",
        GridCoord::new(1, 0),
        0.0,
        6.0,
    ));
    // 5. Warning: clamp at valid threaded parity (20, 0) but outside 300 mm plate (20*20 = 400 mm > 150 mm)
    clamps.push(FixturePlateClamp::default_at(
        "c_oob",
        "OOB Clamp",
        GridCoord::new(20, 0),
        0.0,
        6.0,
    ));

    let report = validate_project(&proj, None, None);
    assert!(!report.is_valid());
    assert!(
        report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error
                && d.message.contains("Wrong Hole Pin")
                && d.message.contains("Reamed Dowel")
        }),
        "expected pin hole-kind error, got {:?}",
        report.diagnostics
    );
    assert!(
        report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error
                && d.message.contains("Dup Pin")
                && d.message.contains("duplicates grid slot")
        }),
        "expected duplicate slot error, got {:?}",
        report.diagnostics
    );
    assert!(
        report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error
                && d.message.contains("Wrong Hole Clamp")
                && d.message.contains("Threaded")
        }),
        "expected clamp hole-kind error, got {:?}",
        report.diagnostics
    );
    assert!(
        report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Warning
                && d.message.contains("OOB Clamp")
                && d.message.contains("outside")
        }),
        "expected out-of-plate warning, got {:?}",
        report.diagnostics
    );
}
