#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlatePin, FixturePlatePreset, GridCoord, Operation,
    OperationKind, PinWcsZDatum, Setup, StockConfig, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_post::resolve_post_profile;
use chip_project::{
    DiagnosticSeverity, ProjectDocument, SetupPostRequest, ToolpathCache,
    generate_project_blocking, post_process_project_setup, validate_project,
};
use chip_tools::default_starter_tool_library;

fn build_pure_2d_plate_project() -> ProjectDocument {
    let mut proj = ProjectDocument::new("Probed Pin E2E");
    proj.display_units = DisplayUnit::Millimeter;
    proj.tools = default_starter_tool_library().tools;

    let mut setup = Setup::new("setup_1", "Op 1 Plate", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(15.0),
        xy_align: Default::default(),
        z_align: Default::default(),
    };
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_smw",
        "SMW 20mm Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { pins, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_a",
            "Pin A",
            GridCoord::new(-3, 0),
            6.0,
            10.0,
            true,
        ));
    }
    setup.fixtures.push(plate);
    setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_smw".to_string(),
        pin_id: "pin_a".to_string(),
        z_datum: PinWcsZDatum::StockTop,
    };

    let mut face_op = Operation::new("op_face", "Face Stock", OperationKind::Facing);
    face_op.tool_id = Some(proj.tools[0].id.clone());
    setup.operations.push(face_op);

    proj.setups.clear();
    proj.setups.push(setup);
    proj
}

#[test]
fn validation_flags_missing_disabled_non_plate_and_missing_pin_in_fixture_datum_pin() {
    let empty_cad = CadDocument::empty();

    // 1. Valid FixtureDatumPin passes with zero errors
    let valid_proj = build_pure_2d_plate_project();
    let valid_rep = validate_project(&valid_proj, None, Some(&empty_cad));
    assert_eq!(
        valid_rep.error_count(),
        0,
        "valid FixtureDatumPin should pass validation: {:?}",
        valid_rep.diagnostics
    );

    // 2. Missing fixture_id -> Error
    let mut missing_fix = build_pure_2d_plate_project();
    missing_fix.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "ghost_plate".to_string(),
        pin_id: "pin_a".to_string(),
        z_datum: PinWcsZDatum::StockTop,
    };
    let rep = validate_project(&missing_fix, None, Some(&empty_cad));
    assert_eq!(rep.error_count(), 1);
    assert!(rep.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && d.message.contains("missing fixture_id")
    }));

    // 3. Disabled fixture_id -> Error
    let mut disabled_fix = build_pure_2d_plate_project();
    disabled_fix.setups[0].fixtures[0].enabled = false;
    let rep = validate_project(&disabled_fix, None, Some(&empty_cad));
    assert_eq!(rep.error_count(), 1);
    assert!(rep.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && d.message.contains("disabled fixture")
    }));

    // 4. Non-plate fixture_id (e.g. ViseJaws) -> Error
    let mut non_plate = build_pure_2d_plate_project();
    non_plate.setups[0]
        .fixtures
        .push(FixtureBody::default_vise("vise_1", "Kurt Vise"));
    non_plate.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "vise_1".to_string(),
        pin_id: "pin_a".to_string(),
        z_datum: PinWcsZDatum::StockTop,
    };
    let rep = validate_project(&non_plate, None, Some(&empty_cad));
    assert_eq!(rep.error_count(), 1);
    assert!(rep.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && d.message.contains("not a FixturePlate")
    }));

    // 5. Missing pin_id on valid plate -> Error
    let mut missing_pin = build_pure_2d_plate_project();
    missing_pin.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_smw".to_string(),
        pin_id: "pin_missing".to_string(),
        z_datum: PinWcsZDatum::PlateTop,
    };
    let rep = validate_project(&missing_pin, None, Some(&empty_cad));
    assert_eq!(rep.error_count(), 1);
    assert!(rep.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && d.message.contains("missing pin_id")
    }));
}

#[test]
fn end_to_end_post_process_project_setup_emits_datum_header_and_opt_in_probe_macro() {
    let empty_cad = CadDocument::empty();
    let mut proj = build_pure_2d_plate_project();
    proj.setups[0].emit_probe_datum_macro = true;

    let mut cache = ToolpathCache::new(16);
    let report = generate_project_blocking(&mut proj, &empty_cad, &mut cache, 1);
    assert!(
        report.errors.is_empty(),
        "generation failed: {:?}",
        report.errors
    );

    let grbl = resolve_post_profile("grbl", None).unwrap();
    let files = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &cache,
        post_profile: &grbl,
        project_label: "probed_pin_e2e.chip.toml",
        program_stem: "probed_pin_e2e",
    })
    .unwrap();
    assert_eq!(files.len(), 1);
    assert!(files[0].max_line_chars <= 80);
    let nc = &files[0].content;

    let wcs_zero_count = nc.lines().filter(|l| l.contains("WCS Zero:")).count();
    assert_eq!(
        wcs_zero_count, 1,
        "anchored datum-pin header must emit exactly 1 WCS Zero line (got {wcs_zero_count}):\n{nc}"
    );
    assert!(
        nc.contains("Datum Pin:    Pin A grid [-3,0] dia 6mm"),
        "missing Datum Pin line:\n{nc}"
    );
    assert!(
        nc.contains("WCS Zero:     At Datum Pin | Z0: Stock Top"),
        "missing WCS Zero At Datum Pin line:\n{nc}"
    );
    assert!(
        nc.contains("Part Center from Pin: X60.000 Y0.000 mm"),
        "missing Part Center from Pin line:\n{nc}"
    );
    assert!(
        nc.contains("PROBE DATUM SETUP [GRBL/grblHAL]"),
        "missing opt-in probe macro block:\n{nc}"
    );
    assert!(
        nc.contains("G10 L20 P1 X0 Y0"),
        "missing G10 L20 instruction:\n{nc}"
    );

    // Turning off opt-in probe macro suppresses probe block while keeping Setup Sheet callouts
    proj.setups[0].emit_probe_datum_macro = false;
    let files_no_macro = post_process_project_setup(&SetupPostRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &empty_cad,
        cad_revision: 1,
        cache: &cache,
        post_profile: &grbl,
        project_label: "probed_pin_e2e.chip.toml",
        program_stem: "probed_pin_e2e",
    })
    .unwrap();
    assert!(files_no_macro[0].content.contains("Datum Pin:"));
    assert!(!files_no_macro[0].content.contains("PROBE DATUM SETUP"));

    // 3. Schema v3 TOML backward-compatibility: default `emit_probe_datum_macro = false` is omitted,
    //    and `WcsOriginMode::FixtureDatumPin` round-trips cleanly!
    let toml_default = proj.to_toml_string().unwrap();
    assert!(
        !toml_default.contains("emit_probe_datum_macro"),
        "default emit_probe_datum_macro=false must be skipped during serialization"
    );
    let roundtrip = ProjectDocument::from_toml_str(&toml_default).unwrap();
    assert_eq!(roundtrip.setups[0].wcs.origin, proj.setups[0].wcs.origin);
    assert!(!roundtrip.setups[0].emit_probe_datum_macro);

    proj.setups[0].emit_probe_datum_macro = true;
    let toml_macro = proj.to_toml_string().unwrap();
    assert!(toml_macro.contains("emit_probe_datum_macro = true"));
    let roundtrip_macro = ProjectDocument::from_toml_str(&toml_macro).unwrap();
    assert!(roundtrip_macro.setups[0].emit_probe_datum_macro);
}
