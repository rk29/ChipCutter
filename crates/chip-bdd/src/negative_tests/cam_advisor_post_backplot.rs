//! Negative assertion tests for all `p44-m3` CAM, Machinability Advisor, Post-Processor,
//! and Standalone Backplot `verify_*` helpers.
//!
//! Each test proves that its paired verifier returns `Err(StepError::Assertion(_))` when given
//! defective, missing, or corrupted domain observations (no vacuous passes).

use chip_cam::{
    ArcDir, ArcPlane, GeneratedToolpath, MachinabilityCheckKind, MachinabilityFinding,
    MachinabilitySeverity, MotionRole, OperationKind, OperationMachinabilityReport,
    SegmentMotion3D, SetupMachinabilityReport, ToolpathSegment3D, ToolpathStats,
};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_machines::builtin_machine_definitions;
use chip_math::{DVec2, DVec3};
use chip_post::{PostOutputFile, builtin_post_profiles};
use chip_project::{
    BackplotStockSource, DiagnosticSeverity, ProjectMachinabilityReport, ProjectValidationReport,
    ValidationDiagnostic,
};

use crate::{
    registry::StepError,
    steps::{
        cam_3d::{
            verify_advisor_detects_four_hazards, verify_advisor_fixes_resolved_four_hazards,
            verify_deburr_spring_and_undercut_cusp, verify_keyway_side_groove_and_rail,
            verify_left_hand_metric_thread_toolpath, verify_multi_strategy_suite_toolpaths,
            verify_parallel_cross_and_scallop_inside_out, verify_pencil_valley_toolpath,
            verify_wrapped_rotary_toolpath,
        },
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
            standalone_backplot::{BackplotParseDiagObs, BackplotRunObservation},
        },
    },
};

fn assert_is_assertion_err<T: std::fmt::Debug>(res: Result<T, StepError>, ctx: &str) {
    match res {
        Err(StepError::Assertion(_)) => {}
        other => panic!("{ctx}: expected Err(StepError::Assertion(_)), got {other:?}"),
    }
}

fn empty_tp() -> GeneratedToolpath {
    GeneratedToolpath {
        op_id: "neg_op".to_string(),
        events: Vec::new(),
        segments_wcs: Vec::new(),
        stats: ToolpathStats::default(),
        tab_markers_wcs: Vec::new(),
        warnings: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    }
}

fn empty_machinability_report() -> ProjectMachinabilityReport {
    ProjectMachinabilityReport {
        project_name: "neg".to_string(),
        machine_id: "m1".to_string(),
        machine_name: "M1".to_string(),
        material_id: "al6061".to_string(),
        material_name: "6061".to_string(),
        severity: MachinabilitySeverity::Ok,
        critical_count: 0,
        warning_count: 0,
        info_count: 0,
        setups: Vec::new(),
    }
}

fn cut_seg(a: DVec3, b: DVec3, role: MotionRole) -> ToolpathSegment3D {
    ToolpathSegment3D {
        start_wcs: a,
        end_wcs: b,
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
        motion: SegmentMotion3D::Linear {
            role,
            feed_mm_min: 600.0,
        },
    }
}

fn post_file(name: &str, content: &str) -> PostOutputFile {
    let max_line_chars = content.lines().map(str::len).max().unwrap_or(0);
    let line_count = content.lines().count();
    PostOutputFile {
        filename: name.to_string(),
        content: content.to_string(),
        line_count,
        max_line_chars,
        tool_numbers: vec![1],
        operation_names: vec!["Op 1".to_string()],
        est_time_sec: 1.0,
        warnings: Vec::new(),
    }
}

fn empty_backplot_obs() -> BackplotRunObservation {
    BackplotRunObservation {
        label: "neg".to_string(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 0,
        section_count: 0,
        tool_numbers_used: Vec::new(),
        stock_source: BackplotStockSource::AutoFitFromToolpath,
        stock_kind: "box".to_string(),
        stock_size_mm: [0.0; 3],
        stock_rotary_axis: None,
        header_tool_numbers: Vec::new(),
        header_tool_diameters_mm: std::collections::BTreeMap::new(),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: None,
        header_safe_retract_z_mm: None,
        resolved_tools: std::collections::BTreeMap::new(),
        resolved_tool_details: std::collections::BTreeMap::new(),
        total_time_sec: 0.0,
        cutting_distance_mm: 0.0,
        rapid_distance_mm: 0.0,
        removed_volume_mm3: 0.0,
        critical_error_count: 0,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    }
}

// ── Domain 1: Extended CAM Strategies & Machinability Advisor ───────────────────────────────────

#[test]
fn neg_verify_pencil_valley_rejects_empty_and_flat_z() {
    assert_is_assertion_err(
        verify_pencil_valley_toolpath(&empty_tp()),
        "empty pencil toolpath",
    );
    let mut flat = empty_tp();
    flat.segments_wcs.push(cut_seg(
        DVec3::new(0.0, 0.0, 2.0),
        DVec3::new(10.0, 0.0, 2.0),
        MotionRole::Cut,
    ));
    assert_is_assertion_err(
        verify_pencil_valley_toolpath(&flat),
        "pencil above Z=0 with too few segments",
    );
}

#[test]
fn neg_verify_parallel_cross_and_scallop_rejects_missing_cross_pass() {
    let mut single_axis = empty_tp();
    for i in 0..8 {
        let x = f64::from(i) * 2.0;
        single_axis.segments_wcs.push(cut_seg(
            DVec3::new(x, 0.0, -1.0),
            DVec3::new(x + 2.0, 0.0, -1.0),
            MotionRole::Cut,
        ));
    }
    assert_is_assertion_err(
        verify_parallel_cross_and_scallop_inside_out(&single_axis, &empty_tp(), 0.0),
        "parallel missing orthogonal cross pass and empty scallop",
    );
}

#[test]
fn neg_verify_wrapped_rotary_rejects_missing_rotary_span() {
    let mut tp = empty_tp();
    tp.segments_wcs.push(cut_seg(
        DVec3::new(0.0, 0.0, 18.0),
        DVec3::new(10.0, 0.0, 18.0),
        MotionRole::Cut,
    ));
    assert_is_assertion_err(
        verify_wrapped_rotary_toolpath(&tp, 20.0, 14.0, 2.0, 2.0),
        "wrapped rotary missing A-axis angles",
    );
}

#[test]
fn neg_verify_keyway_side_groove_and_rail_rejects_empty_paths() {
    assert_is_assertion_err(
        verify_keyway_side_groove_and_rail(
            &empty_tp(),
            &empty_tp(),
            &empty_tp(),
            DVec2::ZERO,
            20.0,
        ),
        "empty keyway/side-groove/rail toolpaths",
    );
}

#[test]
fn neg_verify_left_hand_thread_rejects_wrong_direction_and_missing_spring_pass() {
    assert_is_assertion_err(
        verify_left_hand_metric_thread_toolpath(&empty_tp(), 1.5, 2, 1),
        "empty thread toolpath",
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
    assert_is_assertion_err(
        verify_left_hand_metric_thread_toolpath(&wrong_dir, 1.5, 2, 1),
        "CCW instead of CW bottom-up LH conventional thread",
    );
}

#[test]
fn neg_verify_multi_strategy_suite_rejects_empty_toolpaths() {
    let e = empty_tp();
    assert_is_assertion_err(
        verify_multi_strategy_suite_toolpaths(&e, &e, &e, &e, &e, &e, &e, &e),
        "all empty multi-strategy suite toolpaths",
    );
}

#[test]
fn neg_verify_advisor_four_hazards_rejects_missing_or_unresolved() {
    let empty_report = empty_machinability_report();
    assert_is_assertion_err(
        verify_advisor_detects_four_hazards(&empty_report),
        "empty machinability report missing all 4 hazards",
    );

    let mut unresolved = empty_machinability_report();
    unresolved.severity = MachinabilitySeverity::Critical;
    unresolved.critical_count = 1;
    unresolved.setups = vec![SetupMachinabilityReport {
        setup_id: "s1".to_string(),
        setup_name: "S1".to_string(),
        severity: MachinabilitySeverity::Critical,
        critical_count: 1,
        warning_count: 0,
        info_count: 0,
        operations: vec![OperationMachinabilityReport {
            setup_id: "s1".to_string(),
            setup_name: "S1".to_string(),
            op_id: "op1".to_string(),
            op_name: "Op 1".to_string(),
            op_kind: OperationKind::Contour2D,
            tool_id: None,
            tool_name: None,
            suppressed: false,
            severity: MachinabilitySeverity::Critical,
            axial_depth_mm: 2.0,
            radial_engagement_mm: 2.0,
            total_cut_depth_mm: 2.0,
            metrics: None,
            findings: vec![MachinabilityFinding {
                kind: MachinabilityCheckKind::ChiploadOverload,
                severity: MachinabilitySeverity::Critical,
                title: "overload".to_string(),
                detail: "too high".to_string(),
                suggested_fix: None,
            }],
        }],
    }];
    assert_is_assertion_err(
        verify_advisor_fixes_resolved_four_hazards(&unresolved, 4),
        "unresolved ChiploadOverload after fixes",
    );
    assert_is_assertion_err(
        verify_advisor_fixes_resolved_four_hazards(&empty_report, 1),
        "fewer than 4 applied fixes",
    );
}

#[test]
fn neg_verify_deburr_and_undercut_rejects_missing_levels_and_leadout() {
    assert_is_assertion_err(
        verify_deburr_spring_and_undercut_cusp(&empty_tp(), &empty_tp(), 2, 1.5),
        "empty deburr and undercut toolpaths",
    );
    let mut deb = empty_tp();
    for i in 0..4 {
        let x = f64::from(i);
        deb.segments_wcs.push(cut_seg(
            DVec3::new(x, 0.0, -0.5),
            DVec3::new(x + 1.0, 0.0, -0.5),
            MotionRole::Cut,
        ));
    }
    let mut u3d_no_leadout = empty_tp();
    u3d_no_leadout.segments_wcs.push(cut_seg(
        DVec3::new(0.0, 0.0, -2.0),
        DVec3::new(10.0, 0.0, -2.0),
        MotionRole::Cut,
    ));
    u3d_no_leadout.segments_wcs.push(cut_seg(
        DVec3::new(0.0, 0.0, -3.5),
        DVec3::new(10.0, 0.0, -3.5),
        MotionRole::Cut,
    ));
    assert_is_assertion_err(
        verify_deburr_spring_and_undercut_cusp(&deb, &u3d_no_leadout, 2, 1.5),
        "3D undercut missing horizontal lead-out move",
    );
}

// ── Domain 2: Extended Post Dialects, Controls & Profile Portability ────────────────────────────

#[test]
fn neg_verify_carvera_3axis_rejects_g53_and_long_lines() {
    let with_g53 = [post_file(
        "c.nc",
        "G90 G94 G17 G21\nT1 M6\nG53 G0 Z0\nG28\nM2\n",
    )];
    assert_is_assertion_err(
        verify_carvera_3axis_gcode(&with_g53),
        "carvera 3-axis must reject G53",
    );
    let long_line = format!("G90 G94 G17 G21\nT1 M6\n({})\nG28\nM2\n", "x".repeat(90));
    let too_long = [post_file("c.nc", &long_line)];
    assert_is_assertion_err(
        verify_carvera_3axis_gcode(&too_long),
        "carvera 3-axis must reject >80 char line",
    );
}

#[test]
fn neg_verify_carvera_4axis_rejects_missing_g93_and_unbounded_modulo() {
    use crate::steps::params::RotaryUnwindChoice;

    let missing_g93 = [post_file(
        "c4.nc",
        "G90 G94 G17 G21\nT1 M6\nG1 A420 F500\nG28\nM2\n",
    )];
    assert_is_assertion_err(
        verify_carvera_4axis_unwind_mode_gcode(&missing_g93, RotaryUnwindChoice::Continuous),
        "carvera_4axis missing G93 inverse-time feed",
    );
    let bad_mod = [post_file(
        "m.nc",
        "G90 G94 G17 G21\nT1 M6\nG93\nG1 X10 A10 F5\nG1 X12 A180 F5\nG1 X14 A450 F5\nG94\nG28\nM2\n",
    )];
    assert_is_assertion_err(
        verify_carvera_4axis_unwind_mode_gcode(&bad_mod, RotaryUnwindChoice::Modulo0To360),
        "carvera_4axis modulo mode angle outside [0, 360]",
    );
    let no_a_moves = [post_file(
        "s.nc",
        "G90 G94 G17 G21\nT1 M6\nG93\nG1 X10 F5\nG94\nG28\nM2\n",
    )];
    assert_is_assertion_err(
        verify_carvera_4axis_unwind_mode_gcode(&no_a_moves, RotaryUnwindChoice::WrapShortestPath),
        "carvera_4axis shortest-path mode with zero A moves",
    );
}

#[test]
fn neg_verify_post_controls_and_extended_wcs_reject_defects() {
    let incomplete = [post_file("ctrl.nc", "N10 G90 G21 G17\nG41 D1\nM8\nM30\n")];
    assert_is_assertion_err(
        verify_post_emits_all_controls(&incomplete),
        "controls G-code missing G42/M7/G81/G82/G73/G64/G18/G19",
    );
    assert_is_assertion_err(
        verify_extended_wcs_rejected(None),
        "extended WCS silently succeeded",
    );
    assert_is_assertion_err(
        verify_extended_wcs_rejected(Some("unrelated IO failure")),
        "extended WCS rejection lacked clear explanation",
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
    assert_is_assertion_err(
        verify_reimported_profiles_match(&m, &m_mut, &p, &p_mut),
        "mismatched re-imported machine spindle.max_rpm",
    );

    let clean_report = ProjectValidationReport::default();
    assert_is_assertion_err(
        verify_machine_limit_validation_report(&clean_report),
        "empty machine limit validation report",
    );
    let error_only = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "setup_1".to_string(),
            message: "rotary clearance invalid".to_string(),
        }],
    };
    assert_is_assertion_err(
        verify_machine_limit_validation_report(&error_only),
        "validation report missing spindle RPM and feedrate warnings",
    );
}

// ── Domain 3: Extended Standalone Backplot & Fault Diagnostics ──────────────────────────────────

#[test]
fn neg_verify_extended_backplot_dialects_rejects_autofit_and_missing_tools() {
    let obs = empty_backplot_obs();
    assert_is_assertion_err(
        verify_extended_backplot_dialects(&obs, &[1, 2, 3], 3),
        "autofit stock instead of HeaderComment",
    );
    let mut obs_with_header = empty_backplot_obs();
    obs_with_header.stock_source = BackplotStockSource::HeaderComment;
    obs_with_header.header_tool_numbers = vec![1];
    obs_with_header.tool_numbers_used = vec![1];
    obs_with_header.section_count = 1;
    obs_with_header.total_segments = 30;
    assert_is_assertion_err(
        verify_extended_backplot_dialects(&obs_with_header, &[1, 2, 3], 3),
        "missing T2/T3 header tools and sections",
    );
}

#[test]
fn neg_verify_extended_backplot_faults_and_oversized_reject_defects() {
    let mut passing = empty_backplot_obs();
    passing.passed = true;
    assert_is_assertion_err(
        verify_extended_backplot_fault_diagnostics(
            &passing,
            &[(2, ParseDiagnosticKind::SyntaxError)],
        ),
        "faulty G-code reported passed=true",
    );

    let mut missing_kind = empty_backplot_obs();
    missing_kind.passed = false;
    missing_kind.parse_diagnostics.push(BackplotParseDiagObs {
        line: 2,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::SyntaxError,
        code: None,
        message: "syntax error".to_string(),
        raw_line: "G1 @".to_string(),
    });
    assert_is_assertion_err(
        verify_extended_backplot_fault_diagnostics(
            &missing_kind,
            &[
                (2, ParseDiagnosticKind::SyntaxError),
                (3, ParseDiagnosticKind::UnclosedComment),
            ],
        ),
        "missing UnclosedComment diagnostic on line 3",
    );

    assert_is_assertion_err(
        verify_oversized_gcode_rejected(None),
        "oversized G-code was accepted instead of rejected",
    );
    assert_is_assertion_err(
        verify_oversized_gcode_rejected(Some("file not found")),
        "oversized G-code error did not mention safety limit",
    );
}
