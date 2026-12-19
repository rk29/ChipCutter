//! Rule 4 negative self-tests for all 14 `cam_2d` verification functions.

use chip_cam::{
    DrillCycleKind, DrillCycleSpec, MotionRole, TabMarker3D, ToolpathBuilder, XyArcMove,
};
use chip_math::{DVec2, DVec3};
use chip_project::{DiagnosticSeverity, ProjectValidationReport, ValidationDiagnostic};
use chip_tools::{ChipThinningHint, CuttingPreset, FusionImportReport, SurfaceSpeedPresetSpec};

use super::*;
use crate::{builders::geometry::open_polyline, registry::StepError};

#[test]
fn negative_feeds_and_speeds_and_thinning_assertions_reject_wrong_values() {
    let mut preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: "t",
        name: "T",
        material: "Al",
        diameter_mm: 6.0,
        flutes: 3,
        surface_speed_m_min: 180.0,
        chipload_mm_tooth: 0.03,
        default_stepdown_mm: 3.0,
        default_stepover_mm: 1.0,
        coolant_override: None,
    });
    preset.spindle_rpm += 500.0; // Corrupt RPM!
    assert!(matches!(
        verify_coupled_feeds_and_speeds(&preset, 6.0, 3, 180.0, 0.03),
        Err(StepError::Assertion(_))
    ));

    let bad_hint = Some(ChipThinningHint {
        thickness_ratio: 0.99,
        actual_hex_mm: 0.03,
        compensated_feed_mm_min: 500.0,
    });
    assert!(matches!(
        verify_radial_chip_thinning_hint(bad_hint, 6.0, 1.0, 0.03, 900.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_invalid_cutter_diagnostics_and_fusion_traversal_reject_missing_errors() {
    let empty_rep = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "tool".to_string(),
            message: "only a warning".to_string(),
        }],
    };
    assert!(matches!(
        verify_invalid_cutter_diagnostics(&empty_rep, &["Bad Cutter".to_string()]),
        Err(StepError::Assertion(_))
    ));

    let ok_fusion = Ok(FusionImportReport {
        library: chip_tools::ToolLibrary {
            schema_version: 1,
            name: "x".to_string(),
            tools: Vec::new(),
        },
        imported_tool_count: 0,
        imported_preset_count: 0,
        warnings: Vec::new(),
    });
    assert!(matches!(
        verify_fusion_traversal_rejected(&ok_fusion),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_facing_pocket_rest_and_rect_tabs_reject_defective_toolpaths() {
    // 1. Facing exceeding allowed boundary must fail
    let mut b = ToolpathBuilder::new("bad_face");
    b.rapid_to(DVec3::new(-40.0, 0.0, 5.0));
    b.linear_to(DVec3::new(-40.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(40.0, 0.0, -2.0), 900.0, MotionRole::Cut);
    let tp_face = b.finish();
    assert!(matches!(
        verify_facing_bounds_and_z(&tp_face, 20.0, 20.0, -2.0, "test"),
        Err(StepError::Assertion(_))
    ));

    // 2. Enclosed pocket without helical ramp must fail
    assert!(matches!(
        verify_enclosed_pocket_helical_entry(&tp_face, 50.0, 50.0, 3.0),
        Err(StepError::Assertion(_))
    ));

    // 3. Rest machining cutting through center (0, 0) must fail
    assert!(matches!(
        verify_rest_cuts_restricted_to_corners(&tp_face, 50.0, 40.0, 6.0),
        Err(StepError::Assertion(_))
    ));

    // 4. Rectangular tabs missing vertical lift must fail
    let mut bt = ToolpathBuilder::new("bad_rtabs");
    bt.rapid_to(DVec3::new(-10.0, -20.0, 5.0));
    bt.linear_to(DVec3::new(-10.0, -20.0, -8.0), 300.0, MotionRole::Plunge);
    bt.linear_to(DVec3::new(10.0, -20.0, -8.0), 800.0, MotionRole::Cut);
    bt.tab_markers_wcs.push(TabMarker3D {
        center_wcs: DVec3::new(0.0, -20.0, -8.0),
        tangent_xy: DVec2::new(1.0, 0.0),
        width_mm: 6.0,
        height_mm: 2.0,
        is_triangular: false,
        contour_index: 0,
        s_norm: 0.5,
        is_shared_bridge: false,
    });
    let tp_rtabs = bt.finish();
    assert!(matches!(
        verify_rectangular_tab_vertical_retracts(&tp_rtabs, 1, -6.0, 2.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_drill_bore_thread_chamfer_trace_and_inlay_reject_defective_toolpaths() {
    // 1. Drill cycle with wrong Z depth (missing tip breakthrough) must fail
    let mut bd = ToolpathBuilder::new("bad_drill");
    bd.emit_drill_cycle(DrillCycleSpec {
        kind: DrillCycleKind::DeepPeck,
        bottom_wcs: DVec3::new(0.0, 0.0, -10.0),
        r_plane_z_wcs: 2.0,
        clear_z_wcs: 5.0,
        peck_q_mm: 3.0,
        decreasing_factor: None,
        min_peck_mm: 0.5,
        chip_break_retract_mm: 0.5,
        dwell_sec: 0.0,
        feed_mm_min: 200.0,
    });
    assert!(matches!(
        verify_drill_cycles_and_tip_breakthrough(
            &bd.finish(),
            DrillCycleKind::DeepPeck,
            1,
            -12.5,
            3.0
        ),
        Err(StepError::Assertion(_))
    ));

    // 2. Helical bore using uncompensated full feedrate must fail
    let mut bb = ToolpathBuilder::new("bad_bore");
    bb.rapid_to(DVec3::new(2.0, 0.0, 2.0));
    bb.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(-2.0, 0.0, 0.0),
        center_xy: DVec2::ZERO,
        radius_mm: 2.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 500.0, // uncompensated!
        role: MotionRole::Ramp,
    });
    bb.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(2.0, 0.0, 0.0),
        center_xy: DVec2::ZERO,
        radius_mm: 2.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 1000.0, // uncompensated!
        role: MotionRole::Cut,
    });
    assert!(matches!(
        verify_helical_bore_inner_arc_feed(&bb.finish(), 10.0, 6.0, 1000.0, 500.0),
        Err(StepError::Assertion(_))
    ));

    // 3. Thread mill with wrong pitch must fail
    let mut btm = ToolpathBuilder::new("bad_tm");
    btm.rapid_to(DVec3::new(2.0, 0.0, -10.0));
    btm.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(2.0, 0.0, -7.0), // 3.0 mm/rev instead of 1.5 mm/rev!
        center_xy: DVec2::ZERO,
        radius_mm: 2.0,
        ccw: true,
        turns: 1,
        feed_mm_min: 300.0,
        role: MotionRole::FinishCut,
    });
    assert!(matches!(
        verify_thread_mill_helical_entry_exit_and_pitch(&btm.finish(), 1.5),
        Err(StepError::Assertion(_))
    ));

    // 4. Edge chamfer crashing below lower floor Z must fail
    let mut bc = ToolpathBuilder::new("bad_chamfer");
    bc.rapid_to(DVec3::new(-15.0, -15.0, 5.0));
    bc.linear_to(DVec3::new(-15.0, -15.0, -8.5), 300.0, MotionRole::Plunge);
    bc.linear_to(DVec3::new(15.0, -15.0, -8.5), 600.0, MotionRole::Cut);
    assert!(matches!(
        verify_edge_chamfer_kinematics_and_floor_clearance(
            &bc.finish(),
            &EdgeChamferExpectation {
                upper_z_wcs: 0.0,
                lower_floor_z_wcs: -8.0,
                chamfer_w: 1.0,
                tip_offset: 0.5,
                tip_dia: 0.2,
                included_deg: 90.0,
                boss_half_x: 14.4,
                boss_half_y: 14.4,
            },
        ),
        Err(StepError::Assertion(_))
    ));

    // 5. Curve trace off-stroke must fail
    let stroke = open_polyline(&[DVec2::new(-10.0, 0.0), DVec2::new(10.0, 0.0)]);
    let mut btr = ToolpathBuilder::new("bad_trace");
    btr.rapid_to(DVec3::new(-10.0, 4.0, 5.0));
    btr.linear_to(DVec3::new(-10.0, 4.0, -0.5), 200.0, MotionRole::Plunge);
    btr.linear_to(DVec3::new(10.0, 4.0, -0.5), 500.0, MotionRole::Cut);
    assert!(matches!(
        verify_curve_trace_strokes(&btr.finish(), &[stroke], 0.5, 5.0),
        Err(StepError::Assertion(_))
    ));

    // 6. V-Inlay cutting through the mirrored plateau probe must fail
    let mut bi = ToolpathBuilder::new("bad_inlay");
    bi.rapid_to(DVec3::new(8.0, 8.0, 5.0));
    bi.linear_to(DVec3::new(8.0, 8.0, -3.0), 200.0, MotionRole::Plunge);
    bi.linear_to(DVec3::new(10.0, 10.0, -3.0), 600.0, MotionRole::Cut);
    assert!(matches!(
        verify_inlay_mirrored_plug_preservation(
            &bi.finish(),
            DVec2::new(9.0, 9.0),
            DVec2::new(-9.0, 9.0),
            60.0,
            0.0,
        ),
        Err(StepError::Assertion(_))
    ));
}
