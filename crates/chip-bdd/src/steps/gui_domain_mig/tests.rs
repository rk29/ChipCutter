//! Rule 4 negative assertion unit tests for migrated GUI, CAD, Material, WCS, and Thread-Post
//! verifiers (zero `unwrap`/`expect`/`unsafe`).

use chip_cad::{CadDocument, FaceId, MeasureSnapTarget, StepUnitKind};
use chip_math::{Aabb3, DVec3};
use chip_post::{PostOutputFile, resolve_post_profile};
use egui::{Pos2, Rect};

use crate::registry::StepError;

use chip_cad::measure_pair;

use super::{
    browser_controls::{verify_keepout_and_setup_hover_controls, verify_operation_hover_controls},
    cad_units_measure::{
        verify_angled_planes_dihedral, verify_imperial_inch_bounds, verify_parallel_plane_gap,
    },
    state::{
        DIHEDRAL_ANGLE_TOL_DEG, INCH_STEP_BOUND_TOL_MM, KeepOutSetupHoverCapture, OpHoverCapture,
        PARALLEL_GAP_TOL_MM,
    },
    thread_mill_post::verify_thread_mill_helical_post,
};

#[test]
fn negative_hover_control_verifiers_reject_shifted_or_misordered_buttons() {
    let base_op = OpHoverCapture {
        op_id: "op_1".to_string(),
        op_name: "Rough".to_string(),
        unhovered_eye: Rect::from_min_size(Pos2::new(300.0, 100.0), egui::vec2(16.0, 16.0)),
        unhovered_chk: Rect::from_min_size(Pos2::new(324.0, 100.0), egui::vec2(16.0, 16.0)),
        hovered_trash: Rect::from_min_size(Pos2::new(252.0, 100.0), egui::vec2(16.0, 16.0)),
        hovered_dup: Rect::from_min_size(Pos2::new(276.0, 100.0), egui::vec2(16.0, 16.0)),
        hovered_eye: Rect::from_min_size(Pos2::new(300.0, 100.0), egui::vec2(16.0, 16.0)),
        hovered_chk: Rect::from_min_size(Pos2::new(324.0, 100.0), egui::vec2(16.0, 16.0)),
        count_after_first_click: 1,
        hidden_after_first_click: false,
        count_after_second_click: 1,
        hidden_after_second_click: true,
    };
    assert!(verify_operation_hover_controls(&base_op).is_ok());

    let mut shifted_eye = base_op.clone();
    shifted_eye.hovered_eye = Rect::from_min_size(Pos2::new(290.0, 100.0), egui::vec2(16.0, 16.0));
    assert!(matches!(
        verify_operation_hover_controls(&shifted_eye),
        Err(StepError::Assertion(_))
    ));

    let mut trash_overlaps_eye = base_op;
    trash_overlaps_eye.hovered_trash =
        Rect::from_min_size(Pos2::new(302.0, 100.0), egui::vec2(16.0, 16.0));
    assert!(matches!(
        verify_operation_hover_controls(&trash_overlaps_eye),
        Err(StepError::Assertion(_))
    ));

    let base_ks = KeepOutSetupHoverCapture {
        avoid_name: "Clamps".to_string(),
        setup1_name: "S1".to_string(),
        setup2_name: "S2".to_string(),
        unhovered_avoid_chk: Rect::from_min_size(Pos2::new(320.0, 50.0), egui::vec2(16.0, 16.0)),
        hovered_avoid_trash: Rect::from_min_size(Pos2::new(270.0, 50.0), egui::vec2(16.0, 16.0)),
        hovered_avoid_dup: Rect::from_min_size(Pos2::new(295.0, 50.0), egui::vec2(16.0, 16.0)),
        hovered_avoid_chk: Rect::from_min_size(Pos2::new(320.0, 50.0), egui::vec2(16.0, 16.0)),
        avoid_count_after_click: 1,
        avoid_suppressed_after_click: true,
        s1_top_view: Rect::from_min_size(Pos2::new(295.0, 80.0), egui::vec2(16.0, 16.0)),
        s1_generate: Rect::from_min_size(Pos2::new(320.0, 80.0), egui::vec2(16.0, 16.0)),
        s2_trash: Rect::from_min_size(Pos2::new(270.0, 80.0), egui::vec2(16.0, 16.0)),
        s2_top_view: Rect::from_min_size(Pos2::new(295.0, 80.0), egui::vec2(16.0, 16.0)),
        s2_generate: Rect::from_min_size(Pos2::new(320.0, 80.0), egui::vec2(16.0, 16.0)),
    };
    assert!(verify_keepout_and_setup_hover_controls(&base_ks).is_ok());

    let mut shifted_setup_gen = base_ks;
    shifted_setup_gen.s2_generate =
        Rect::from_min_size(Pos2::new(305.0, 80.0), egui::vec2(16.0, 16.0));
    assert!(matches!(
        verify_keepout_and_setup_hover_controls(&shifted_setup_gen),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_planar_measurement_verifiers_reject_wrong_gap_and_angle() {
    let p_top = MeasureSnapTarget::BRepPlanarFace {
        face_id: FaceId(1),
        point_wcs: DVec3::new(0.0, 0.0, 10.0),
        normal_wcs: DVec3::Z,
        z_wcs: 10.0,
        area_mm2: 100.0,
    };
    let p_bot = MeasureSnapTarget::BRepPlanarFace {
        face_id: FaceId(2),
        point_wcs: DVec3::new(0.0, 0.0, 2.0),
        normal_wcs: DVec3::Z,
        z_wcs: 2.0,
        area_mm2: 100.0,
    };
    let wrong_gap = measure_pair(&p_top, &p_bot);
    assert!(matches!(
        verify_parallel_plane_gap(&wrong_gap, 10.0, PARALLEL_GAP_TOL_MM),
        Err(StepError::Assertion(_))
    ));

    let rad30 = 30.0_f64.to_radians();
    let p_bevel = MeasureSnapTarget::BRepPlanarFace {
        face_id: FaceId(3),
        point_wcs: DVec3::new(10.0, 0.0, 8.0),
        normal_wcs: DVec3::new(rad30.sin(), 0.0, rad30.cos()).normalize(),
        z_wcs: 8.0,
        area_mm2: 50.0,
    };
    let wrong_angle = measure_pair(&p_top, &p_bevel);
    assert!(matches!(
        verify_angled_planes_dihedral(&wrong_angle, 45.0, DIHEDRAL_ANGLE_TOL_DEG),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_imperial_step_and_thread_post_verifiers_reject_mismatches() {
    let mut doc = CadDocument::empty();
    doc.detected_unit = StepUnitKind::Millimeter;
    doc.aabb_mm = Aabb3::new(DVec3::ZERO, DVec3::new(50.8, 25.4, 12.7));
    assert!(matches!(
        verify_imperial_inch_bounds(&doc, [50.8, 25.4, 12.7], INCH_STEP_BOUND_TOL_MM),
        Err(StepError::Assertion(_))
    ));

    let Ok(profile) = resolve_post_profile("linuxcnc", None) else {
        panic!("linuxcnc profile must resolve");
    };
    let bad_native = (
        "linuxcnc".to_string(),
        profile.clone(),
        vec![PostOutputFile {
            filename: "bad.ngc".to_string(),
            content: "T9 M6\nG43 H9\nG3 X10 Y10 Z-1 I1 J0 F200\nM30\n".to_string(),
            tool_numbers: vec![9],
            operation_names: vec!["Thread".to_string()],
            est_time_sec: 1.0,
            line_count: 4,
            max_line_chars: 28,
            warnings: Vec::new(),
        }],
    );
    // Missing G2 external helical arc -> MUST fail!
    assert!(matches!(
        verify_thread_mill_helical_post(&[], &bad_native, 1, 9),
        Err(StepError::Assertion(_))
    ));
}
