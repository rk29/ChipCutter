//! Deterministic negative-assertion unit tests for extended built-in gallery samples,
//! `builtin://` URI security rejections, fixture-plate datum/probe headers, post-processor
//! arc/linearization/formatting modes, and rotary inter-op unwind & `ReplaceX` verifiers.

use std::collections::BTreeMap;

use chip_cad::{CadDocument, load_model_bytes_cad_doc};
use chip_cam::{Operation, OperationKind};
use chip_demos::SampleId;
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, ValidationDiagnostic,
};

use super::{assert_step_param_hygiene, make_post_file};
use crate::{
    builders::geometry::box_stl_bytes,
    driver::{DriverBuiltinUriLoadOutcome, DriverLoadedSample},
    steps::{
        params::{BuiltinUriFault, ExtendedGallerySample, PostArcEmissionMode, PostDialect},
        post::{
            verify_all_comments_use_semicolon, verify_arcs_have_absolute_ijk_centers,
            verify_arcs_use_radius_r_format, verify_emits_extended_wcs_g59_1,
            verify_emits_g90_1_absolute_arc_mode, verify_emits_linear_cutting_moves,
            verify_emits_m0_manual_tool_changes, verify_has_planar_arcs,
            verify_header_datum_pin_offset, verify_header_wcs_zero_at_datum_pin,
            verify_max_line_length_bounded, verify_multi_op_continuous_rotary_no_spurious_unwind,
            verify_omits_probe_datum_comment_block, verify_probe_datum_comment_block,
            verify_replace_x_rotary_wrap_gcode, verify_zero_arc_commands, verify_zero_helical_arcs,
        },
        project_sample_extensions::{
            verify_alias_sample_matches_canonical, verify_builtin_uri_rejected,
            verify_builtin_uri_zero_loaded_models, verify_empty_starter_sample_zero_ops,
            verify_gallery_sample_zero_errors_and_warnings, verify_invalid_sample_slug_rejected,
        },
    },
};

fn make_box_cad_doc() -> CadDocument {
    let stl = box_stl_bytes(0.0, 0.0, 0.0, 20.0, 20.0, 10.0);
    match load_model_bytes_cad_doc("box.stl", &stl, None) {
        Ok(doc) => doc,
        Err(err) => panic!("synthetic box STL must load: {err}"),
    }
}

#[test]
fn new_step_param_enums_satisfy_kebab_hygiene() {
    assert_step_param_hygiene::<ExtendedGallerySample>();
    assert_step_param_hygiene::<BuiltinUriFault>();
    assert_step_param_hygiene::<PostArcEmissionMode>();
}

#[test]
fn sample_gallery_and_starter_verifiers_reject_defects() {
    let base_report = ProjectValidationReport::default();
    assert_rejects_mutations!(
        assertion: base_report,
        |r| verify_gallery_sample_zero_errors_and_warnings("vertical-wall-bar-rounding", r),
        [
            "error" => |r| r.diagnostics.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Error,
                scope: "Model".to_string(),
                message: "missing asset".to_string(),
            }),
            "warning" => |r| r.diagnostics.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                scope: "Setup 1".to_string(),
                message: "spindle near limit".to_string(),
            }),
        ]
    );

    let mut starter_proj = ProjectDocument::new("Empty Starter");
    starter_proj.models.push(ModelEntry::new(
        "m1",
        "vertical_wall_bar_rounding.step",
        "abc",
    ));
    let base_starter = DriverLoadedSample {
        project: starter_proj,
        cad_doc: make_box_cad_doc(),
        project_dir: None,
        model_bytes: None,
        extra_model_files: BTreeMap::new(),
    };
    assert_rejects_mutations!(
        assertion: base_starter,
        verify_empty_starter_sample_zero_ops,
        [
            "no setups" => |s| s.project.setups.clear(),
            "non-zero ops" => |s| s.project.setups[0].operations.push(Operation::new("op1", "Face", OperationKind::Facing)),
            "no models" => |s| s.project.models.clear(),
            "empty cad" => |s| s.cad_doc = CadDocument::empty(),
        ]
    );

    let mut alias_loaded = base_starter.clone();
    alias_loaded.project.setups[0]
        .operations
        .push(Operation::new("op1", "Face", OperationKind::Facing));
    assert_rejects_mutations!(
        assertion: alias_loaded,
        |s| verify_alias_sample_matches_canonical(
            SampleId::VerticalWallBarRounding,
            s,
            SampleId::VerticalWallBarRounding
        ),
        [
            "no setups" => |s| s.project.setups.clear(),
            "zero ops" => |s| s.project.setups[0].operations.clear(),
            "wrong filename" => |s| s.project.models[0].path = "wrong_part.step".to_string(),
        ]
    );
    assert!(
        verify_alias_sample_matches_canonical(
            SampleId::StlPrismatic25d,
            &alias_loaded,
            SampleId::VerticalWallBarRounding
        )
        .is_err()
    );

    assert!(verify_invalid_sample_slug_rejected(Some("unknown sample slug 'foo'")).is_ok());
    assert!(verify_invalid_sample_slug_rejected(None).is_err());
    assert!(verify_invalid_sample_slug_rejected(Some("some unrelated message")).is_err());
}

#[test]
fn builtin_uri_security_verifiers_reject_defects() {
    let base = DriverBuiltinUriLoadOutcome {
        rejected_error: Some(
            "invalid or unregistered built-in sample URI 'builtin://sample/../secret.step'"
                .to_string(),
        ),
        loaded_model_count: 0,
    };
    assert_rejects_mutations!(
        assertion: base,
        |o| verify_builtin_uri_rejected(o, BuiltinUriFault::PathTraversal),
        [
            "missing error" => |o| o.rejected_error = None,
            "unrelated error" => |o| o.rejected_error = Some("disk full".to_string()),
        ]
    );
    assert_rejects_mutations!(
        assertion: base,
        verify_builtin_uri_zero_loaded_models,
        [
            "loaded model leaked" => |o| o.loaded_model_count = 1,
        ]
    );
}

#[test]
fn fixture_datum_and_probe_header_verifiers_reject_defects() {
    let anchored = vec![make_post_file(
        "anchored.nc",
        "( Datum Pin:  Datum Pin A grid (-3,-2) dia 6mm )\n\
         ( WCS Zero:     At Datum Pin | Z0: Plate Top )\n\
         ( --- PROBE DATUM SETUP [GRBL/grblHAL] --- )\n\
         ( 1. Probe pin boss +/-X +/-Y via G38.2 F100 )\n\
         ( 2. At pin center run: G10 L20 P1 X0.000 Y0.000 )\n\
         G54\nG1 X10 Y0 F500\nG1 X20 Y0\n",
    )];
    assert_rejects_mutations!(
        assertion: anchored,
        verify_header_wcs_zero_at_datum_pin,
        [
            "empty files" => |f| f.clear(),
            "missing datum pin" => |f| f[0].content = f[0].content.replace("Datum Pin:", "Pin:"),
            "missing WCS Zero At Datum Pin" => |f| f[0].content = f[0].content.replace("At Datum Pin", "Stock Center"),
        ]
    );
    assert_rejects_mutations!(
        assertion: anchored,
        |f| verify_probe_datum_comment_block(f, PostDialect::Grbl, 1),
        [
            "wrong banner" => |f| f[0].content = f[0].content.replace("[GRBL/grblHAL]", "[LinuxCNC RS274NGC]"),
            "missing G38.2" => |f| f[0].content = f[0].content.replace("G38.2 F100", "G0 Z5"),
            "wrong P number" => |f| f[0].content = f[0].content.replace("G10 L20 P1", "G10 L20 P7"),
        ]
    );

    let offset_files = vec![make_post_file(
        "offset.nc",
        "( Datum Pin:  Datum Pin A grid (-3,-2) dia 6mm )\n\
         ( WCS from Pin: X12.500 Y8.250 mm | Z0: Plate Top )\n\
         ( --- PROBE DATUM SETUP [GRBL/grblHAL] --- )\n\
         ( 1. Probe pin boss +/-X +/-Y via G38.2 F100 )\n\
         ( 2. At pin center run: G10 L20 P1 X-12.500 Y-8.250 )\n",
    )];
    assert_rejects_mutations!(
        assertion: offset_files,
        |f| verify_header_datum_pin_offset(f, 12.5, 8.25),
        [
            "missing WCS from Pin" => |f| f[0].content = f[0].content.replace("WCS from Pin:", "WCS:"),
            "wrong X offset" => |f| f[0].content = f[0].content.replace("X12.500", "X14.000"),
            "wrong Y offset" => |f| f[0].content = f[0].content.replace("Y8.250", "Y2.000"),
            "wrong G10 sign" => |f| f[0].content = f[0].content.replace("X-12.500", "X12.500"),
        ]
    );

    let linuxcnc_ext = vec![make_post_file(
        "ext.ngc",
        "( --- PROBE DATUM SETUP [LinuxCNC RS274NGC] --- )\n\
         ( 1. Load 3D probe; probe pin boss X/Y with G38.2 F100 )\n\
         ( 2. Center on pin & set G59.1: G10 L20 P7 X0.000 Y0.000 )\n\
         G90 G17 G21 G59.1\nG1 X10 Y0 F500\nG1 X20 Y0\n",
    )];
    assert_rejects_mutations!(
        assertion: linuxcnc_ext,
        verify_emits_extended_wcs_g59_1,
        [
            "replaced with G54" => |f| f[0].content = f[0].content.replace("G59.1", "G54"),
            "only in comment" => |f| f[0].content = "( G59.1 )\nG54\n".to_string(),
        ]
    );
    assert_rejects_mutations!(
        assertion: linuxcnc_ext,
        |f| verify_probe_datum_comment_block(f, PostDialect::LinuxCnc, 7),
        [
            "wrong dialect" => |f| f[0].content = f[0].content.replace("[LinuxCNC RS274NGC]", "[GRBL/grblHAL]"),
            "wrong P slot" => |f| f[0].content = f[0].content.replace("P7", "P1"),
        ]
    );

    let omitted = vec![make_post_file(
        "no_probe.nc",
        "( Datum Pin: Datum Pin A )\nG54\nG1 X10 Y0 F500\nG1 X20 Y0\n",
    )];
    assert_rejects_mutations!(
        assertion: omitted,
        verify_omits_probe_datum_comment_block,
        [
            "has banner" => |f| f[0].content.push_str("( PROBE DATUM SETUP )\n"),
            "has G38.2" => |f| f[0].content.push_str("( G38.2 F100 )\n"),
            "has G10 L20" => |f| f[0].content.push_str("( G10 L20 P1 )\n"),
        ]
    );
    assert_rejects_mutations!(
        assertion: omitted,
        verify_emits_linear_cutting_moves,
        [
            "only rapid" => |f| f[0].content = "G0 X10 Y0\nG0 X20 Y0\n".to_string(),
            "single move" => |f| f[0].content = "G1 X10 F500\n".to_string(),
        ]
    );
}

#[test]
fn arc_modes_linearization_and_formatting_verifiers_reject_defects() {
    let g90_1 = vec![make_post_file(
        "abs_ijk.ngc",
        "G90 G94 G17 G21 G54\nG90.1\nG3 X12.0 Y0.0 I10.0 J0.0 F400\nG3 X8.0 Y0.0 I10.0 J0.0\n",
    )];
    assert_rejects_mutations!(
        assertion: g90_1,
        verify_emits_g90_1_absolute_arc_mode,
        [
            "missing G90.1" => |f| f[0].content = f[0].content.replace("G90.1", ""),
            "emits G91.1" => |f| f[0].content = f[0].content.replace("G90.1", "G90.1 G91.1"),
        ]
    );
    assert_rejects_mutations!(
        assertion: g90_1,
        |f| verify_arcs_have_absolute_ijk_centers(f, &[[10.0, 0.0]]),
        [
            "shifted center" => |f| f[0].content = f[0].content.replace("I10.0", "I0.0"),
            "no arcs" => |f| f[0].content = "G90.1\nG1 X10 Y0 F400\n".to_string(),
        ]
    );

    let r_mode = vec![make_post_file(
        "r_arcs.ngc",
        "G90 G17 G21\nG3 X12.0 Y0.0 R2.0 F400\nG3 X8.0 Y0.0 R2.0\n",
    )];
    assert_rejects_mutations!(
        assertion: r_mode,
        verify_arcs_use_radius_r_format,
        [
            "emits I word" => |f| f[0].content = f[0].content.replace("R2.0", "I2.0 R2.0"),
            "negative R" => |f| f[0].content = f[0].content.replace("R2.0", "R-2.0"),
            "zero arcs" => |f| f[0].content = "G1 X10 Y0 F400\n".to_string(),
        ]
    );

    let no_arcs = vec![make_post_file(
        "linearized.ngc",
        "G90 G17 G21\nG1 X10.0 Y0.0 F400\nG1 X11.0 Y1.0\n",
    )];
    assert_rejects_mutations!(
        assertion: no_arcs,
        verify_zero_arc_commands,
        [
            "has G2" => |f| f[0].content.push_str("G2 X12 Y0 I1 J0\n"),
            "has G3" => |f| f[0].content.push_str("G3 X12 Y0 I1 J0\n"),
        ]
    );

    let planar_only = vec![make_post_file(
        "planar_only.ngc",
        "G90 G17 G21\nG1 X12.0 Y0.0 Z-2.0 F400\nG3 X8.0 Y0.0 I-2.0 J0.0\n",
    )];
    assert_rejects_mutations!(
        assertion: planar_only,
        verify_zero_helical_arcs,
        [
            "has helical Z arc" => |f| f[0].content.push_str("G3 X12.0 Y0.0 Z-4.0 I2.0 J0.0\n"),
        ]
    );
    assert_rejects_mutations!(
        assertion: planar_only,
        verify_has_planar_arcs,
        [
            "all helical" => |f| f[0].content = "G3 X8.0 Y0.0 Z-3.0 I-2.0 J0.0\n".to_string(),
            "no arcs" => |f| f[0].content = "G1 X10.0 Y0.0 F400\n".to_string(),
        ]
    );

    let semi_m0 = vec![make_post_file(
        "semi_m0.ngc",
        "; Header 1\n; Header 2\n; Header 3\n; Header 4\n; Header 5\n\
         M0\nG1 X10 Y0 F500\nM0\nG1 X20 Y0\n",
    )];
    assert_rejects_mutations!(
        assertion: semi_m0,
        verify_all_comments_use_semicolon,
        [
            "paren comment" => |f| f[0].content.push_str("( leaked paren )\n"),
            "too few comments" => |f| f[0].content = "; Only one\nM0\n".to_string(),
        ]
    );
    assert_rejects_mutations!(
        assertion: semi_m0,
        |f| verify_max_line_length_bounded(f, 52),
        [
            "line exceeds 52" => |f| {
                f[0].content.push_str(&format!("{}\n", "X".repeat(60)));
                f[0].max_line_chars = 60;
            },
            "metadata exceeds 52" => |f| f[0].max_line_chars = 80,
        ]
    );
    assert_rejects_mutations!(
        assertion: semi_m0,
        |f| verify_emits_m0_manual_tool_changes(f, 2),
        [
            "missing M0" => |f| f[0].content = f[0].content.replace("M0\n", ""),
            "only one M0" => |f| f[0].content = f[0].content.replacen("M0\n", "", 1),
        ]
    );
}

#[test]
fn rotary_interop_unwind_and_replace_x_verifiers_reject_defects() {
    let mut lines = String::from("G90 G94 G17 G21\n");
    for k in 0..25 {
        let a = (k as f64) * 40.0;
        lines.push_str(&format!("G93 G1 X{k:.1} A{a:.3} F60.00\n"));
    }
    let rotary_ok = vec![make_post_file("rot_interop.ngc", &lines)];
    assert_rejects_mutations!(
        assertion: rotary_ok,
        verify_multi_op_continuous_rotary_no_spurious_unwind,
        [
            "spurious unwind jump" => |f| f[0].content.push_str("G0 A0.000\n"),
            "span < 720 deg" => |f| f[0].content = "G1 A0\nG1 A40\nG1 A80\nG1 A120\nG1 A160\nG1 A200\nG1 A240\nG1 A280\nG1 A320\nG1 A360\n".to_string(),
        ]
    );

    let mut replace_x = make_post_file(
        "wrap_x.nc",
        "G90 G94 G17 G21\nG1 X0.000 Y0.000 Z20.000 F500\nG1 X31.416 Y0.000 Z20.000\nG1 X62.832 Y0.000 Z20.000\n",
    );
    replace_x.warnings.push(
        "Profile 'bdd_replace_x_wrap' maps rotary angular commands onto linear axis X at wrap radius 20.000 mm.".to_string(),
    );
    let wrap_ok = vec![replace_x];
    assert_rejects_mutations!(
        assertion: wrap_ok,
        verify_replace_x_rotary_wrap_gcode,
        [
            "leaks A word" => |f| f[0].content.push_str("G1 A90.000 F500\n"),
            "leaks B word" => |f| f[0].content.push_str("G1 B90.000 F500\n"),
            "leaks G93" => |f| f[0].content.push_str("G93 G1 X70.000 F10.0\n"),
            "missing warning" => |f| f[0].warnings.clear(),
            "flat X span" => |f| f[0].content = "G1 X1.000 Y0.000 F500\nG1 X2.000 Y0.000\n".to_string(),
        ]
    );
}
