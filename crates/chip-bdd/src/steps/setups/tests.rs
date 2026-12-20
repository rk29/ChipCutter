//! the reusable step-library rule unit and negative assertion tests for Domain 3 setup verifiers.

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, MotionRole, ResolvedRotaryConfig,
    ResolvedStockGeometry, RotaryAxisKind, RotaryDirection, RotaryDriveMode, Setup, StockConfig,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{Aabb2, Aabb3, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{FlipAxis, ProjectValidationReport};

use crate::registry::StepError;

use chip_cam::ToolpathBuilder;

use super::{
    fixtures_keepout::{verify_cutting_passes_outside_keepout_box, verify_part_bounds_unpolluted},
    helpers::verify_validation_report_has_error_matching,
    rotary::verify_resolved_rotary_config,
    state::{RotaryExpectation, StockExpectation},
    stock::verify_resolved_stock_matches_expectation,
    wcs::verify_wcs_shifted_anchor_at_origin,
    wizards::{verify_closed_binary_stl_mesh, verify_pins_flip_invariant},
};

#[test]
fn negative_wcs_anchor_assertion_rejects_misaligned_offset() {
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let resolved = match setup.resolve(&CadDocument::empty(), DisplayUnit::Millimeter) {
        Ok(r) => r,
        Err(e) => panic!("setup resolve failed: {e}"),
    };
    // Claiming a non-zero offset when actual offset was ZERO must fail!
    let err = verify_wcs_shifted_anchor_at_origin(
        &resolved,
        BoxAnchor27::TOP_CENTER,
        DVec3::new(3.0, 0.0, 0.0),
    );
    assert!(matches!(err, Err(StepError::Assertion(_))));
}

#[test]
fn negative_stock_expectation_rejects_wrong_dimensions() {
    let stock = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
        DVec3::new(-25.0, -20.0, -10.0),
        DVec3::new(25.0, 20.0, 0.0),
    ));
    let wrong = StockExpectation {
        expected_size_xyz: Some(DVec3::new(60.0, 40.0, 10.0)),
        expected_cylinder_axis: None,
        expected_radius_mm: None,
        expected_length_mm: None,
    };
    assert!(matches!(
        verify_resolved_stock_matches_expectation("FixedBox", &stock, &wrong),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_part_bounds_unpolluted_rejects_shifted_bounds() {
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let before = match setup.resolve(&CadDocument::empty(), DisplayUnit::Millimeter) {
        Ok(r) => r,
        Err(e) => panic!("resolve before failed: {e}"),
    };
    let mut after = before.clone();
    after.model_aabb_wcs.max.x += 10.0;
    assert!(matches!(
        verify_part_bounds_unpolluted(&before, &after),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_keepout_assertion_rejects_intruding_cut() {
    let keepout = Aabb2 {
        min: DVec2::new(-10.0, -10.0),
        max: DVec2::new(10.0, 10.0),
    };
    let mut b = ToolpathBuilder::new("intruding_cut");
    b.rapid_to(DVec3::new(-20.0, 0.0, 5.0));
    b.linear_to(DVec3::new(-20.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(20.0, 0.0, -2.0), 800.0, MotionRole::Cut);
    let tp = b.finish();
    assert!(matches!(
        verify_cutting_passes_outside_keepout_box(&tp, keepout, 3.0, 2.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_flip_invariance_rejects_asymmetric_pins() {
    let asymmetric = vec![DVec2::new(-30.0, 0.0), DVec2::new(30.0, 5.0)];
    assert!(matches!(
        verify_pins_flip_invariant(&asymmetric, FlipAxis::XAxis, 0.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_closed_stl_checker_rejects_open_single_triangle_mesh() {
    let mut stl = vec![0u8; 84 + 50];
    stl[80..84].copy_from_slice(&1u32.to_le_bytes());
    // Single triangle (0,0,0) -> (10,0,0) -> (0,10,0) — open, NOT closed!
    let write_f32 = |buf: &mut [u8], off: usize, v: f32| {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    };
    write_f32(&mut stl, 84 + 12, 0.0);
    write_f32(&mut stl, 84 + 16, 0.0);
    write_f32(&mut stl, 84 + 20, 0.0);
    write_f32(&mut stl, 84 + 24, 10.0);
    write_f32(&mut stl, 84 + 28, 0.0);
    write_f32(&mut stl, 84 + 32, 0.0);
    write_f32(&mut stl, 84 + 36, 0.0);
    write_f32(&mut stl, 84 + 40, 10.0);
    write_f32(&mut stl, 84 + 44, 0.0);

    assert!(matches!(
        verify_closed_binary_stl_mesh("open_tri", &stl, 1),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_rotary_config_assertion_rejects_wrong_clearance_and_chuck() {
    let rot = ResolvedRotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::XAxis,
        direction: RotaryDirection::RightHandCcw,
        axis_letter: 'A',
        center_wcs: DVec3::ZERO,
        stock_u_min: -30.0,
        stock_u_max: 30.0,
        stock_outer_radius_mm: 20.0,
        clearance_radius_mm: 20.0, // Not > stock_outer_radius_mm!
        chuck_end_positive: false,
        chuck_u_min: -50.0,
        chuck_u_max: -30.0,
        chuck_radius_mm: 32.5,
        tailstock_tip_u_mm: None,
        unwind_mode: chip_cam::RotaryUnwindMode::ContinuousMultiTurn,
    };
    let exp = RotaryExpectation {
        axis: RotaryAxisKind::XAxis,
        expected_letter: 'A',
        expected_center_wcs: DVec3::ZERO,
        clearance_radial_offset_mm: 10.0,
        chuck_length_mm: 20.0,
        chuck_diameter_mm: 65.0,
        chuck_end_positive: false,
    };
    assert!(matches!(
        verify_resolved_rotary_config(&rot, &exp),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_validation_report_matcher_rejects_valid_report() {
    let clean = ProjectValidationReport::default();
    assert!(matches!(
        verify_validation_report_has_error_matching(&clean, &["stock"], "test"),
        Err(StepError::Assertion(_))
    ));
}
