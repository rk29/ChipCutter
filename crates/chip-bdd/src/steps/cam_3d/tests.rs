//! Unit & negative assertion self-tests for all `cam_3d` `verify_*` helpers
//! (step-library self-testing — zero `.unwrap()` / `.expect()`).

use std::sync::Arc;

use chip_cam::{
    MachinabilityCheckKind, MachinabilityFinding, MachinabilitySeverity, MotionRole, Operation,
    OperationKind, OperationMachinabilityReport, OperationStatus, ResolvedRotaryConfig,
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, Setup, ToolpathBuilder,
    WorkOffsetSlot, rotary_chuck_guard_u,
};
use chip_math::DVec3;
use chip_post::PostOutputFile;
use chip_project::{
    BatchGenerationReport, DiagnosticSeverity, ProjectDocument, ProjectValidationReport,
    ToolpathCache, ValidationDiagnostic,
};

use crate::registry::StepError;

use super::*;

fn dummy_resolved_rotary() -> ResolvedRotaryConfig {
    ResolvedRotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::XAxis,
        direction: RotaryDirection::RightHandCcw,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_outer_radius_mm: 15.0,
        stock_u_min: -40.0,
        stock_u_max: 40.0,
        clearance_radius_mm: 20.0,
        chuck_end_positive: false,
        chuck_u_min: -40.0,
        chuck_u_max: -24.0,
        chuck_radius_mm: 25.0,
        tailstock_tip_u_mm: None,
        unwind_mode: RotaryUnwindMode::default(),
    }
}

#[test]
fn negative_boundary_and_rest_assertions_reject_violations() {
    // 1. Cut outside boundary [-20, 20] with tool_r=4 -> limit ±16 -> cut at X=19 MUST fail
    let mut b = ToolpathBuilder::new("bad_boundary");
    b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b.linear_to(DVec3::new(19.0, 0.0, -2.0), 800.0, MotionRole::Cut);
    let tp_bad = b.finish();
    assert!(matches!(
        verify_toolpath_inside_rect_boundary(&tp_bad, 20.0, 20.0, 4.0, 0.2),
        Err(StepError::Assertion(_))
    ));

    // 2. Rest finishing with same length as full baseline MUST fail
    let mut b_full = ToolpathBuilder::new("full");
    b_full.linear_to(DVec3::new(0.0, 0.0, -2.0), 800.0, MotionRole::FinishCut);
    b_full.linear_to(DVec3::new(20.0, 0.0, -2.0), 800.0, MotionRole::FinishCut);
    let tp_full = b_full.finish();
    assert!(matches!(
        verify_rest_finishing_focuses_on_boss_and_skips_flats(
            &tp_full, &tp_full, 8.0, 8.0, 25.0, 25.0
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_overhang_protection_rejects_roof_plunge_and_steep_cliff_dive() {
    let st = OverhangProtectionState {
        roof_half_x_mm: 20.0,
        stem_half_x_mm: 10.0,
        part_ly_mm: 30.0,
        base_top_z_wcs: -15.0,
        roof_bottom_z_wcs: -5.0,
        roof_top_z_wcs: 0.0,
        finish_tool_d_mm: 4.0,
    };

    // 1. Plunge right through the roof interior at X=5, Z=-8 -> MUST fail!
    let mut b1 = ToolpathBuilder::new("roof_plunge");
    b1.linear_to(DVec3::new(5.0, 0.0, 0.0), 600.0, MotionRole::FinishCut);
    b1.linear_to(DVec3::new(5.0, 0.0, -8.0), 300.0, MotionRole::Plunge);
    assert!(matches!(
        verify_finishing_overhang_protection(&b1.finish(), &st),
        Err(StepError::Assertion(_))
    ));

    // 2. Steep downward FinishCut dive off cliff X=21 -> X=21.2, Z=0 -> Z=-15 -> MUST fail!
    let mut b2 = ToolpathBuilder::new("cliff_dive");
    b2.linear_to(DVec3::new(21.0, 0.0, 0.0), 600.0, MotionRole::FinishCut);
    b2.linear_to(DVec3::new(21.2, 0.0, -15.0), 600.0, MotionRole::FinishCut);
    assert!(matches!(
        verify_finishing_overhang_protection(&b2.finish(), &st),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_deburr_wall_clearance_and_undercut_open_air_reject_collisions() {
    // 1. Deburr cut too close to wall at X=10 (tool_r=3, clearance=0.5 -> min X=13.5, cut at 11.0 -> MUST fail!)
    let st_deb = DeburrWallClearanceState {
        wall_x_wcs: 10.0,
        wall_top_z_wcs: 25.0,
        shelf_top_z_wcs: 10.0,
        wall_clearance_mm: 0.5,
        chamfer_width_mm: 0.5,
        tip_offset_mm: 0.6,
        cutter_diameter_mm: 6.0,
    };
    let mut b_deb = ToolpathBuilder::new("wall_gouge");
    b_deb.linear_to(DVec3::new(25.0, 0.0, 9.0), 500.0, MotionRole::Cut);
    b_deb.linear_to(DVec3::new(11.0, 0.0, 9.0), 500.0, MotionRole::Cut);
    assert!(matches!(
        verify_deburr3d_wall_clearance(&b_deb.finish(), &st_deb, 0.08),
        Err(StepError::Assertion(_))
    ));

    // 2. Undercut vertical plunge at X=0 inside stock [-40, 40] -> MUST fail!
    let mut b_uc = ToolpathBuilder::new("roof_plunge_undercut");
    b_uc.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b_uc.linear_to(DVec3::new(0.0, 0.0, -12.0), 200.0, MotionRole::Plunge);
    b_uc.linear_to(DVec3::new(30.0, 0.0, -12.0), 600.0, MotionRole::Cut);
    assert!(matches!(
        verify_undercut_open_air_entry_exit(&b_uc.finish(), 40.0, 0.0, 5.0, "T-Slot"),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_validation_assertions_reject_missing_diagnostics() {
    let empty_rep = ProjectValidationReport::default();
    assert!(matches!(
        verify_invalid_undercut_and_deburr_errors(&empty_rep),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_inverted_rotary_span_error(&empty_rep),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_wrapped_chuck_intrusion_warning(&empty_rep),
        Err(StepError::Assertion(_))
    ));

    // Warning-only diagnostic must not satisfy inverted angular span Error assertion
    let mut warn_only = ProjectValidationReport::default();
    warn_only.diagnostics.push(ValidationDiagnostic {
        severity: DiagnosticSeverity::Warning,
        scope: "op".to_string(),
        message: "Rotary angular span warning".to_string(),
    });
    assert!(matches!(
        verify_inverted_rotary_span_error(&warn_only),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_rotary_bounds_and_indexed_carryover_reject_violations() {
    let rot = dummy_resolved_rotary();
    let guard_u = rotary_chuck_guard_u(&rot, 4.0);
    let st = RotaryBoundsState {
        explicit_u_start_mm: -38.0,
        explicit_u_end_mm: 25.0,
        start_angle_deg: 30.0,
        end_angle_deg: 180.0,
        chuck_guard_u_mm: guard_u,
        resolved_rotary: rot,
        tool_d_mm: 4.0,
    };

    // 1. Rotary cut with angle 240° outside [30°, 180°] -> MUST fail!
    let mut b_ang = ToolpathBuilder::new("bad_rot_ang");
    b_ang.rotary_rapid_to(DVec3::new(0.0, 0.0, 22.0), 30.0);
    b_ang.rotary_linear_to(
        DVec3::new(10.0, 0.0, 12.0),
        240.0,
        500.0,
        12.0,
        MotionRole::Cut,
    );
    assert!(matches!(
        verify_rotary_bounds_and_chuck_clearance(&b_ang.finish(), &st),
        Err(StepError::Assertion(_))
    ));

    // 2. Indexed rotary with zero reduction compared to baseline -> MUST fail!
    let mut b0 = ToolpathBuilder::new("idx0");
    b0.rotary_linear_to(
        DVec3::new(0.0, 0.0, 10.0),
        0.0,
        600.0,
        10.0,
        MotionRole::Cut,
    );
    b0.rotary_linear_to(
        DVec3::new(20.0, 0.0, 10.0),
        0.0,
        600.0,
        10.0,
        MotionRole::Cut,
    );
    let mut b1 = ToolpathBuilder::new("idx1");
    b1.rotary_linear_to(
        DVec3::new(0.0, 0.0, 10.0),
        90.0,
        600.0,
        10.0,
        MotionRole::Cut,
    );
    b1.rotary_linear_to(
        DVec3::new(20.0, 0.0, 10.0),
        90.0,
        600.0,
        10.0,
        MotionRole::Cut,
    );
    let tp1 = b1.finish();
    assert!(matches!(
        verify_indexed_rotary_carryover_reduction(&b0.finish(), &tp1, &tp1, 0.0, 90.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_lifecycle_feed_opt_and_advisor_assertions_reject_regressions() {
    // 1. Suppressed op leaking into posted G-code -> MUST fail!
    let batch = BatchGenerationReport {
        generated: vec![(
            "setup_1/op_1".to_string(),
            "op_1".to_string(),
            Arc::new(ToolpathBuilder::new("ok").finish()),
        )],
        errors: Vec::new(),
    };
    let leaked_post = vec![PostOutputFile {
        filename: "job.nc".to_string(),
        content: "(Extra Top Facing Op)\nT9 M6\n".to_string(),
        tool_numbers: vec![1, 9],
        operation_names: vec![
            "Pocket Roughing".to_string(),
            "Extra Top Facing Op".to_string(),
        ],
        est_time_sec: 10.0,
        line_count: 2,
        max_line_chars: 25,
        warnings: Vec::new(),
    }];
    assert!(matches!(
        verify_suppressed_excluded_from_gen_and_post(
            &batch,
            &leaked_post,
            "Extra Top Facing Op",
            9
        ),
        Err(StepError::Assertion(_))
    ));

    // 2. Downstream rest op left Clean after upstream edit -> MUST fail!
    let mut proj = ProjectDocument::new("dirty_check");
    let mut setup = Setup::new("s1", "S1", WorkOffsetSlot::G54);
    let mut op_rough = Operation::new("op0", "Rough", OperationKind::Pocket2D);
    op_rough.runtime_status = OperationStatus::Dirty;
    let mut op_rest = Operation::new("op1", "Rest", OperationKind::Pocket2D);
    op_rest.runtime_status = OperationStatus::Clean;
    setup.operations = vec![op_rough, op_rest];
    proj.setups = vec![setup];
    let cache = ToolpathCache::default();
    assert!(matches!(
        verify_upstream_edit_flags_downstream_rest_dirty(&proj, 0, 0, 1, &cache, 1),
        Err(StepError::Assertion(_))
    ));

    // 3. Unchanged toolpath fed to feed_opt slowdown assertion -> MUST fail!
    let mut b_unchanged = ToolpathBuilder::new("unchanged");
    b_unchanged.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b_unchanged.linear_to(DVec3::new(0.0, 0.0, -2.0), 250.0, MotionRole::Plunge);
    b_unchanged.linear_to(DVec3::new(20.0, 0.0, -2.0), 900.0, MotionRole::Cut);
    let tp_same = b_unchanged.finish();
    assert!(matches!(
        verify_feed_opt_slows_corners_and_concave_arcs(&tp_same, &tp_same, 900.0, 0.4),
        Err(StepError::Assertion(_))
    ));

    // 4. Altered plunge feed in feed_opt preservation check -> MUST fail!
    let mut b_alt = ToolpathBuilder::new("altered_plunge");
    b_alt.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b_alt.linear_to(DVec3::new(0.0, 0.0, -2.0), 150.0, MotionRole::Plunge);
    b_alt.linear_to(DVec3::new(20.0, 0.0, -2.0), 900.0, MotionRole::Cut);
    let tp_alt = b_alt.finish();
    assert!(matches!(
        verify_feed_opt_preserves_rapids_plunges_and_drills(&tp_same, &tp_alt, &tp_same, &tp_same),
        Err(StepError::Assertion(_))
    ));

    // 5. Advisor report still Critical after fix -> MUST fail!
    let still_bad = OperationMachinabilityReport {
        setup_id: "s1".to_string(),
        setup_name: "S1".to_string(),
        op_id: "op1".to_string(),
        op_name: "Heavy".to_string(),
        op_kind: OperationKind::Contour2D,
        tool_id: None,
        tool_name: None,
        suppressed: false,
        severity: MachinabilitySeverity::Critical,
        axial_depth_mm: 4.0,
        radial_engagement_mm: 6.0,
        total_cut_depth_mm: 10.0,
        metrics: None,
        findings: vec![MachinabilityFinding {
            severity: MachinabilitySeverity::Critical,
            kind: MachinabilityCheckKind::SpindlePowerStall,
            title: "Spindle stall".to_string(),
            detail: "Exceeds limit".to_string(),
            suggested_fix: None,
        }],
    };
    // Missing suggested_fix must fail initial check
    assert!(matches!(
        verify_initial_advisor_critical_hazard(&still_bad),
        Err(StepError::Assertion(_))
    ));
    // Still-Critical finding must fail post-fix resolution check
    assert!(matches!(
        verify_advisor_fix_resolved_critical_hazard(
            &still_bad,
            MachinabilityCheckKind::SpindlePowerStall
        ),
        Err(StepError::Assertion(_))
    ));
}
