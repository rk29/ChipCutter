//! Deterministic negative-assertion unit tests for triangle-mesh codec syntax & archive safety
//! verifiers (`steps/cad/mesh_codec_syntax.rs`) and extended G-code dialect/diagnostic verifiers
//! (`steps/simulation/gcode_extended_dialects.rs`).

use std::collections::BTreeMap;

use chip_cad::CadError;
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_project::{BackplotStockSource, BackplotToolSource};

use super::assert_step_param_hygiene;
use crate::{
    driver::{
        BackplotParseDiagObs, BackplotRunObservation, backplot_shared::BackplotResolvedToolDetail,
    },
    steps::{
        cad::{
            mesh_codec_syntax::{verify_syntax_mesh_bounds, verify_syntax_mesh_triangle_count},
            mesh_edge_cases::verify_mesh_import_error_class,
        },
        params::{
            GcodeArcDiagnosticFault, GcodeCannedCycleFault, GcodeExtendedFault,
            GcodeExtendedProgramKind, GcodeHeaderAndPlaneProgram, GcodeLexerFault, GcodeModalFault,
            MeshBinaryAndBoundsFault, MeshImportErrorClass, MeshSyntaxFixtureKind,
            TextMeshSyntaxFault, ThreeMfArchiveSafetyFault, ValidationSeverityKind,
        },
        simulation::gcode_extended_dialects::{
            verify_arc_diagnostic_fault, verify_canned_cycle_fault, verify_cutting_travel_exceeds,
            verify_extended_gcode_fault, verify_extended_gcode_program,
            verify_header_and_plane_program, verify_lexer_fault, verify_modal_fault,
            verify_zero_parse_diagnostics,
        },
    },
};

fn dummy_backplot_observation(label: &str) -> BackplotRunObservation {
    BackplotRunObservation {
        label: label.to_string(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 6,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::AutoFitFromToolpath,
        stock_kind: "box".to_string(),
        stock_size_mm: [80.0, 60.0, 20.0],
        stock_rotary_axis: None,
        header_tool_numbers: Vec::new(),
        header_tool_diameters_mm: BTreeMap::new(),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: None,
        header_safe_retract_z_mm: None,
        resolved_tools: BTreeMap::new(),
        resolved_tool_details: BTreeMap::new(),
        total_time_sec: 10.0,
        cutting_distance_mm: 50.0,
        rapid_distance_mm: 20.0,
        removed_volume_mm3: 100.0,
        critical_error_count: 0,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    }
}

#[test]
fn mesh_codec_and_gcode_step_param_enums_satisfy_kebab_hygiene() {
    assert_step_param_hygiene::<MeshSyntaxFixtureKind>();
    assert_step_param_hygiene::<TextMeshSyntaxFault>();
    assert_step_param_hygiene::<MeshBinaryAndBoundsFault>();
    assert_step_param_hygiene::<ThreeMfArchiveSafetyFault>();
    assert_step_param_hygiene::<MeshImportErrorClass>();
    assert_step_param_hygiene::<GcodeArcDiagnosticFault>();
    assert_step_param_hygiene::<GcodeCannedCycleFault>();
    assert_step_param_hygiene::<GcodeLexerFault>();
    assert_step_param_hygiene::<GcodeExtendedProgramKind>();
    assert_step_param_hygiene::<GcodeHeaderAndPlaneProgram>();
    assert_step_param_hygiene::<GcodeExtendedFault>();
    assert_step_param_hygiene::<GcodeModalFault>();
}

#[test]
fn mesh_codec_syntax_and_error_verifiers_reject_defects() {
    let base_bounds = [50.0, 30.0, 15.0];
    assert_rejects_mutations!(
        assertion: base_bounds,
        |b| verify_syntax_mesh_bounds(*b, [50.0, 30.0, 15.0], 0.02),
        [
            "X out of tol" => |b| b[0] += 0.5,
            "Y out of tol" => |b| b[1] -= 0.5,
            "Z out of tol" => |b| b[2] += 0.5,
        ]
    );

    assert!(verify_syntax_mesh_triangle_count(12, 12).is_ok());
    assert!(verify_syntax_mesh_triangle_count(11, 12).is_err());

    let too_large = CadError::ArchiveTooLarge {
        limit_bytes: 128 * 1024 * 1024,
    };
    assert!(
        verify_mesh_import_error_class(MeshImportErrorClass::ArchiveTooLarge, Some(&too_large))
            .is_ok()
    );
    assert!(verify_mesh_import_error_class(MeshImportErrorClass::ArchiveTooLarge, None).is_err());
    assert!(
        verify_mesh_import_error_class(MeshImportErrorClass::MeshParseError, Some(&too_large))
            .is_err()
    );
}

#[test]
fn gcode_zero_diag_and_travel_verifiers_reject_defects() {
    let mut base = dummy_backplot_observation("helical");
    base.total_segments = 12;
    base.cutting_distance_mm = 180.0;
    base.parse_diagnostics.clear();

    assert_rejects_mutations!(
        assertion: base,
        verify_zero_parse_diagnostics,
        [
            "zero segments" => |o| o.total_segments = 0,
            "unexpected diagnostic" => |o| o.parse_diagnostics.push(BackplotParseDiagObs {
                line: 3,
                severity: ParseSeverity::Warning,
                kind: ParseDiagnosticKind::UnknownCode,
                code: Some("M999".to_string()),
                message: "unknown".to_string(),
                raw_line: "M999".to_string(),
            }),
        ]
    );

    assert_rejects_mutations!(
        assertion: base,
        |o| verify_cutting_travel_exceeds(o, 150.0),
        [
            "below threshold" => |o| o.cutting_distance_mm = 120.0,
            "NaN distance" => |o| o.cutting_distance_mm = f64::NAN,
        ]
    );
}

#[test]
fn gcode_fault_verifiers_reject_wrong_line_kind_or_severity() {
    let mut arc_obs = dummy_backplot_observation("arc_fault");
    arc_obs.parse_diagnostics.push(BackplotParseDiagObs {
        line: 6,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::MalformedArc,
        code: Some("G2".to_string()),
        message: "arc specifies both R radius and I/J/K center offsets".to_string(),
        raw_line: "G2 X20 R10 I5 J0".to_string(),
    });
    assert_rejects_mutations!(
        assertion: arc_obs,
        |o| verify_arc_diagnostic_fault(
            o,
            GcodeArcDiagnosticFault::ConflictingRAndIjk,
            ValidationSeverityKind::Error,
            6,
        ),
        [
            "wrong line" => |o| o.parse_diagnostics[0].line = 7,
            "wrong severity" => |o| o.parse_diagnostics[0].severity = ParseSeverity::Warning,
            "wrong kind" => |o| o.parse_diagnostics[0].kind = ParseDiagnosticKind::SyntaxError,
            "wrong message" => |o| o.parse_diagnostics[0].message = "unrelated".to_string(),
        ]
    );

    let mut canned_obs = dummy_backplot_observation("canned_fault");
    canned_obs.parse_diagnostics.push(BackplotParseDiagObs {
        line: 5,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::InvalidCannedCycle,
        code: Some("G81".to_string()),
        message: "missing Z".to_string(),
        raw_line: "G81 X20 Y20 R2 F250".to_string(),
    });
    assert_rejects_mutations!(
        assertion: canned_obs,
        |o| verify_canned_cycle_fault(o, GcodeCannedCycleFault::MissingZDepth, 5),
        [
            "wrong line" => |o| o.parse_diagnostics[0].line = 6,
            "warning severity" => |o| o.parse_diagnostics[0].severity = ParseSeverity::Warning,
            "wrong kind" => |o| o.parse_diagnostics[0].kind = ParseDiagnosticKind::InvalidFeedrate,
        ]
    );

    let mut lex_obs = dummy_backplot_observation("lexer_fault");
    lex_obs.parse_diagnostics.push(BackplotParseDiagObs {
        line: 4,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::UnsupportedCode,
        code: Some("#".to_string()),
        message: "macro".to_string(),
        raw_line: "#100 = 5".to_string(),
    });
    assert_rejects_mutations!(
        assertion: lex_obs,
        |o| verify_lexer_fault(o, GcodeLexerFault::MacroVariable, 4),
        [
            "wrong line" => |o| o.parse_diagnostics[0].line = 9,
            "wrong kind" => |o| o.parse_diagnostics[0].kind = ParseDiagnosticKind::SyntaxError,
            "warning" => |o| o.parse_diagnostics[0].severity = ParseSeverity::Warning,
        ]
    );

    let mut modal_obs = dummy_backplot_observation("modal_fault");
    modal_obs.parse_diagnostics.push(BackplotParseDiagObs {
        line: 6,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::InvalidFeedrate,
        code: Some("G93".to_string()),
        message: "missing F".to_string(),
        raw_line: "G1 X20".to_string(),
    });
    assert_rejects_mutations!(
        assertion: modal_obs,
        |o| verify_modal_fault(o, GcodeModalFault::G93MissingF, 6),
        [
            "wrong line" => |o| o.parse_diagnostics[0].line = 5,
            "wrong kind" => |o| o.parse_diagnostics[0].kind = ParseDiagnosticKind::UnknownCode,
            "warning" => |o| o.parse_diagnostics[0].severity = ParseSeverity::Warning,
        ]
    );
}

#[test]
fn gcode_extended_program_verifiers_reject_defects() {
    let mut fusion = dummy_backplot_observation("fusion");
    fusion.initial_units = UnitsFallback::Inches;
    fusion.stock_source = BackplotStockSource::HeaderComment;
    fusion.stock_size_mm = [101.6, 76.2, 25.4];
    fusion.resolved_tool_details = BTreeMap::from([
        (
            1,
            BackplotResolvedToolDetail {
                source: BackplotToolSource::HeaderComment,
                kind: "Tapered Ball Endmill".to_string(),
                diameter_mm: 6.35,
                tip_diameter_mm: Some(6.35),
                included_angle_deg: None,
                taper_angle_deg: Some(5.0),
            },
        ),
        (
            2,
            BackplotResolvedToolDetail {
                source: BackplotToolSource::HeaderComment,
                kind: "Chamfer Mill".to_string(),
                diameter_mm: 6.35,
                tip_diameter_mm: Some(0.254),
                included_angle_deg: Some(20.0),
                taper_angle_deg: None,
            },
        ),
    ]);
    assert_rejects_mutations!(
        assertion: fusion,
        |o| verify_extended_gcode_program(o, GcodeExtendedProgramKind::FusionStockAndTaper),
        [
            "wrong units" => |o| o.initial_units = UnitsFallback::Millimeters,
            "wrong stock X" => |o| o.stock_size_mm[0] = 50.0,
            "missing T1 taper" => |o| {
                if let Some(t) = o.resolved_tool_details.get_mut(&1) {
                    t.taper_angle_deg = None;
                }
            },
            "missing T2" => |o| { o.resolved_tool_details.remove(&2); },
        ]
    );

    let mut b_rot = dummy_backplot_observation("b_rot");
    b_rot.detected_rotary_axis = Some('B');
    b_rot.stock_rotary_axis = Some('B');
    assert_rejects_mutations!(
        assertion: b_rot,
        |o| verify_extended_gcode_program(o, GcodeExtendedProgramKind::BAxisRotaryHeader),
        [
            "wrong detected axis" => |o| o.detected_rotary_axis = Some('A'),
            "wrong stock axis" => |o| o.stock_rotary_axis = None,
        ]
    );

    let mut hdr_obs = dummy_backplot_observation("cc_full_hdr");
    hdr_obs.stock_source = BackplotStockSource::HeaderComment;
    hdr_obs.detected_rotary_axis = Some('A');
    hdr_obs.resolved_tool_details.insert(
        1,
        BackplotResolvedToolDetail {
            source: BackplotToolSource::HeaderComment,
            kind: "Flat Endmill".to_string(),
            diameter_mm: 6.0,
            tip_diameter_mm: None,
            included_angle_deg: None,
            taper_angle_deg: None,
        },
    );
    assert_rejects_mutations!(
        assertion: hdr_obs,
        |o| verify_header_and_plane_program(o, GcodeHeaderAndPlaneProgram::ChipcutterFullHeader),
        [
            "wrong rotary axis" => |o| o.detected_rotary_axis = None,
            "missing T1" => |o| { o.resolved_tool_details.clear(); },
            "auto-fit stock" => |o| o.stock_source = BackplotStockSource::AutoFitFromToolpath,
        ]
    );

    let mut ext_fault_obs = dummy_backplot_observation("short_r_clamp");
    ext_fault_obs.parse_diagnostics.push(BackplotParseDiagObs {
        line: 6,
        severity: ParseSeverity::Warning,
        kind: ParseDiagnosticKind::MalformedArc,
        code: Some("G2".to_string()),
        message: "clamped".to_string(),
        raw_line: "G2 X20 Y0 R9.98 F500".to_string(),
    });
    assert_rejects_mutations!(
        assertion: ext_fault_obs,
        |o| verify_extended_gcode_fault(
            o,
            GcodeExtendedFault::ShortRClampWarning,
            ValidationSeverityKind::Warning,
            6,
        ),
        [
            "wrong line" => |o| o.parse_diagnostics[0].line = 5,
            "wrong severity" => |o| o.parse_diagnostics[0].severity = ParseSeverity::Error,
            "wrong kind" => |o| o.parse_diagnostics[0].kind = ParseDiagnosticKind::UnknownCode,
        ]
    );
}
