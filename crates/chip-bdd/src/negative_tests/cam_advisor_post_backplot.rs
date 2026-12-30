//! Negative assertion tests for all `p44-m3` CAM, Machinability Advisor, Post-Processor,
//! and Standalone Backplot `verify_*` helpers.

use chip_cam::{
    ArcDir, ArcPlane, MachinabilityCheckKind, MachinabilityFinding, MachinabilitySeverity,
    MotionRole, OperationKind, SegmentMotion3D, SetupMachinabilityReport, ToolpathSegment3D,
};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity};
use chip_machines::builtin_machine_definitions;
use chip_math::{DVec2, DVec3};
use chip_post::builtin_post_profiles;
use chip_project::{
    BackplotStockSource, DiagnosticSeverity, ProjectMachinabilityReport, ProjectValidationReport,
    ValidationDiagnostic,
};

use super::{
    assert_assertion_err, blank_backplot_obs, empty_tp, lin_cut, make_op_machinability_report,
    make_post_file,
};
use crate::steps::{
    cam_3d::{
        verify_advisor_detects_four_hazards, verify_advisor_fixes_resolved_four_hazards,
        verify_deburr_spring_and_undercut_cusp, verify_keyway_side_groove_and_rail,
        verify_left_hand_metric_thread_toolpath, verify_multi_strategy_suite_toolpaths,
        verify_parallel_cross_and_scallop_inside_out, verify_pencil_valley_toolpath,
        verify_wrapped_rotary_toolpath,
    },
    params::RotaryUnwindChoice,
    post::{
        verify_carvera_3axis_gcode, verify_carvera_4axis_unwind_mode_gcode,
        verify_extended_wcs_rejected, verify_machine_limit_validation_report,
        verify_post_emits_all_controls, verify_reimported_profiles_match,
    },
    simulation::{
        backplot_dialects_and_faults::{
            verify_extended_backplot_dialects, verify_extended_backplot_fault_diagnostics,
            verify_oversized_gcode_rejected,
        },
        standalone_backplot::BackplotParseDiagObs,
    },
};

fn empty_machinability_report() -> ProjectMachinabilityReport {
    ProjectMachinabilityReport {
        project_name: "neg".into(),
        machine_id: "m1".into(),
        machine_name: "M1".into(),
        material_id: "al6061".into(),
        material_name: "6061".into(),
        severity: MachinabilitySeverity::Ok,
        critical_count: 0,
        warning_count: 0,
        info_count: 0,
        setups: Vec::new(),
    }
}

#[test]
fn neg_verify_pencil_valley_rejects_empty_and_flat_z() {
    assert_assertion_err(verify_pencil_valley_toolpath(&empty_tp()), "empty pencil");
    let mut flat = empty_tp();
    flat.segments_wcs.push(lin_cut(
        DVec3::new(0.0, 0.0, 2.0),
        DVec3::new(10.0, 0.0, 2.0),
        600.0,
    ));
    assert_assertion_err(verify_pencil_valley_toolpath(&flat), "pencil above Z=0");
}

#[test]
fn neg_verify_parallel_cross_and_scallop_rejects_missing_cross_pass() {
    let mut single_axis = empty_tp();
    for i in 0..8 {
        let x = f64::from(i) * 2.0;
        single_axis.segments_wcs.push(lin_cut(
            DVec3::new(x, 0.0, -1.0),
            DVec3::new(x + 2.0, 0.0, -1.0),
            600.0,
        ));
    }
    assert_assertion_err(
        verify_parallel_cross_and_scallop_inside_out(&single_axis, &empty_tp(), 0.0),
        "missing cross pass",
    );
}

#[test]
fn neg_verify_wrapped_rotary_rejects_missing_rotary_span() {
    let mut tp = empty_tp();
    tp.segments_wcs.push(lin_cut(
        DVec3::new(0.0, 0.0, 18.0),
        DVec3::new(10.0, 0.0, 18.0),
        600.0,
    ));
    assert_assertion_err(
        verify_wrapped_rotary_toolpath(&tp, 20.0, 14.0, 2.0, 2.0),
        "missing A-axis angles",
    );
}

#[test]
fn neg_verify_keyway_side_groove_and_rail_rejects_empty_paths() {
    assert_assertion_err(
        verify_keyway_side_groove_and_rail(
            &empty_tp(),
            &empty_tp(),
            &empty_tp(),
            DVec2::ZERO,
            20.0,
        ),
        "empty paths",
    );
}

#[test]
fn neg_verify_left_hand_thread_rejects_wrong_direction_and_missing_spring_pass() {
    assert_assertion_err(
        verify_left_hand_metric_thread_toolpath(&empty_tp(), 1.5, 2, 1),
        "empty thread",
    );
    let mut wrong_dir = empty_tp();
    wrong_dir.segments_wcs.push(ToolpathSegment3D {
        start_wcs: DVec3::new(4.0, 0.0, -10.0),
        end_wcs: DVec3::new(4.0, 0.0, -8.5),
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
        motion: SegmentMotion3D::Arc {
            plane: ArcPlane::XY,
            center_wcs: DVec3::new(0.0, 0.0, -10.0),
            radius_mm: 4.0,
            dir: ArcDir::CCW,
            signed_sweep_rad: std::f64::consts::TAU,
            role: MotionRole::Cut,
            feed_mm_min: 300.0,
        },
    });
    assert_assertion_err(
        verify_left_hand_metric_thread_toolpath(&wrong_dir, 1.5, 2, 1),
        "CCW instead of CW",
    );
}

#[test]
fn neg_verify_multi_strategy_suite_rejects_empty_toolpaths() {
    let e = empty_tp();
    assert_assertion_err(
        verify_multi_strategy_suite_toolpaths(&e, &e, &e, &e, &e, &e, &e, &e),
        "all empty suite",
    );
}

#[test]
fn neg_verify_advisor_four_hazards_rejects_missing_or_unresolved() {
    let empty_report = empty_machinability_report();
    assert_assertion_err(
        verify_advisor_detects_four_hazards(&empty_report),
        "empty machinability report",
    );

    let mut op_rep = make_op_machinability_report(
        MachinabilitySeverity::Critical,
        vec![MachinabilityFinding {
            kind: MachinabilityCheckKind::ChiploadOverload,
            severity: MachinabilitySeverity::Critical,
            title: "overload".into(),
            detail: "too high".into(),
            suggested_fix: None,
        }],
    );
    op_rep.op_kind = OperationKind::Contour2D;
    let mut unresolved = empty_machinability_report();
    unresolved.severity = MachinabilitySeverity::Critical;
    unresolved.critical_count = 1;
    unresolved.setups = vec![SetupMachinabilityReport {
        setup_id: "s1".into(),
        setup_name: "S1".into(),
        severity: MachinabilitySeverity::Critical,
        critical_count: 1,
        warning_count: 0,
        info_count: 0,
        operations: vec![op_rep],
    }];
    assert_assertion_err(
        verify_advisor_fixes_resolved_four_hazards(&unresolved, 4),
        "unresolved ChiploadOverload",
    );
    assert_assertion_err(
        verify_advisor_fixes_resolved_four_hazards(&empty_report, 1),
        "fewer than 4 fixes",
    );
}

#[test]
fn neg_verify_deburr_and_undercut_rejects_missing_levels_and_leadout() {
    assert_assertion_err(
        verify_deburr_spring_and_undercut_cusp(&empty_tp(), &empty_tp(), 2, 1.5),
        "empty deburr/undercut",
    );
    let mut deb = empty_tp();
    for i in 0..4 {
        let x = f64::from(i);
        deb.segments_wcs.push(lin_cut(
            DVec3::new(x, 0.0, -0.5),
            DVec3::new(x + 1.0, 0.0, -0.5),
            600.0,
        ));
    }
    let mut u3d_no_leadout = empty_tp();
    u3d_no_leadout.segments_wcs.push(lin_cut(
        DVec3::new(0.0, 0.0, -2.0),
        DVec3::new(10.0, 0.0, -2.0),
        600.0,
    ));
    u3d_no_leadout.segments_wcs.push(lin_cut(
        DVec3::new(0.0, 0.0, -3.5),
        DVec3::new(10.0, 0.0, -3.5),
        600.0,
    ));
    assert_assertion_err(
        verify_deburr_spring_and_undercut_cusp(&deb, &u3d_no_leadout, 2, 1.5),
        "missing lead-out",
    );
}

#[test]
fn neg_verify_carvera_3axis_rejects_g53_and_long_lines() {
    assert_assertion_err(
        verify_carvera_3axis_gcode(&[make_post_file(
            "c.nc",
            "G90 G94 G17 G21\nT1 M6\nG53 G0 Z0\nG28\nM2\n",
        )]),
        "reject G53",
    );
    let long_line = format!("G90 G94 G17 G21\nT1 M6\n({})\nG28\nM2\n", "x".repeat(90));
    assert_assertion_err(
        verify_carvera_3axis_gcode(&[make_post_file("c.nc", &long_line)]),
        "reject >80 char",
    );
}

#[test]
fn neg_verify_carvera_4axis_rejects_missing_g93_and_unbounded_modulo() {
    assert_assertion_err(
        verify_carvera_4axis_unwind_mode_gcode(
            &[make_post_file(
                "c4.nc",
                "G90 G94 G17 G21\nT1 M6\nG1 A420 F500\nG28\nM2\n",
            )],
            RotaryUnwindChoice::Continuous,
        ),
        "missing G93",
    );
    assert_assertion_err(
        verify_carvera_4axis_unwind_mode_gcode(
            &[make_post_file(
                "m.nc",
                "G90 G94 G17 G21\nT1 M6\nG93\nG1 X10 A10 F5\nG1 X12 A180 F5\nG1 X14 A450 F5\nG94\nG28\nM2\n",
            )],
            RotaryUnwindChoice::Modulo0To360,
        ),
        "modulo outside [0,360]",
    );
    assert_assertion_err(
        verify_carvera_4axis_unwind_mode_gcode(
            &[make_post_file(
                "s.nc",
                "G90 G94 G17 G21\nT1 M6\nG93\nG1 X10 F5\nG94\nG28\nM2\n",
            )],
            RotaryUnwindChoice::WrapShortestPath,
        ),
        "zero A moves",
    );
}

#[test]
fn neg_verify_post_controls_and_extended_wcs_reject_defects() {
    assert_assertion_err(
        verify_post_emits_all_controls(&[make_post_file(
            "ctrl.nc",
            "N10 G90 G21 G17\nG41 D1\nM8\nM30\n",
        )]),
        "missing controls",
    );
    assert_assertion_err(verify_extended_wcs_rejected(None), "extended WCS succeeded");
    assert_assertion_err(
        verify_extended_wcs_rejected(Some("unrelated IO failure")),
        "vague WCS error",
    );
}

#[test]
fn neg_verify_reimported_profiles_and_machine_limits_reject_defects() {
    let Some(m) = builtin_machine_definitions().into_iter().next() else {
        panic!("expected at least one built-in machine definition");
    };
    let Some(p) = builtin_post_profiles().into_iter().next() else {
        panic!("expected at least one built-in post profile");
    };
    let mut m_mut = m.clone();
    m_mut.is_builtin = false;
    m_mut.spindle.max_rpm = m.spindle.max_rpm + 1234.0;
    let mut p_mut = p.clone();
    p_mut.is_builtin = false;
    assert_assertion_err(
        verify_reimported_profiles_match(&m, &m_mut, &p, &p_mut),
        "mismatched max_rpm",
    );

    assert_assertion_err(
        verify_machine_limit_validation_report(&ProjectValidationReport::default()),
        "empty limit report",
    );
    let error_only = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "setup_1".into(),
            message: "rotary clearance invalid".into(),
        }],
    };
    assert_assertion_err(
        verify_machine_limit_validation_report(&error_only),
        "missing RPM/feed warnings",
    );
}

#[test]
fn neg_verify_extended_backplot_dialects_rejects_autofit_and_missing_tools() {
    assert_assertion_err(
        verify_extended_backplot_dialects(&blank_backplot_obs(), &[1, 2, 3], 3),
        "autofit stock",
    );
    let mut obs = blank_backplot_obs();
    obs.stock_source = BackplotStockSource::HeaderComment;
    obs.header_tool_numbers = vec![1];
    obs.tool_numbers_used = vec![1];
    obs.section_count = 1;
    obs.total_segments = 30;
    assert_assertion_err(
        verify_extended_backplot_dialects(&obs, &[1, 2, 3], 3),
        "missing T2/T3",
    );
}

#[test]
fn neg_verify_extended_backplot_faults_and_oversized_reject_defects() {
    assert_assertion_err(
        verify_extended_backplot_fault_diagnostics(
            &blank_backplot_obs(),
            &[(2, ParseDiagnosticKind::SyntaxError)],
        ),
        "passed=true",
    );

    let mut missing_kind = blank_backplot_obs();
    missing_kind.passed = false;
    missing_kind.parse_diagnostics.push(BackplotParseDiagObs {
        line: 2,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::SyntaxError,
        code: None,
        message: "syntax error".into(),
        raw_line: "G1 @".into(),
    });
    assert_assertion_err(
        verify_extended_backplot_fault_diagnostics(
            &missing_kind,
            &[
                (2, ParseDiagnosticKind::SyntaxError),
                (3, ParseDiagnosticKind::UnclosedComment),
            ],
        ),
        "missing UnclosedComment",
    );
    assert_assertion_err(verify_oversized_gcode_rejected(None), "oversized accepted");
    assert_assertion_err(
        verify_oversized_gcode_rejected(Some("file not found")),
        "missing safety limit msg",
    );
}
