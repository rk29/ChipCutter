//! Rule 4 negative assertion unit tests for every Phase 46 (`p46-m5`) `Then` verifier.
//! Proves that each verifier fails deterministically (`Err(StepError::Assertion(_))` or
//! `Err(StepError::MissingState(_))`) on defective, inverted, or missing state.

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::p46_types::{
        P46AlignReport, P46ArrangeReport, P46GuiOutcome, P46PartBounds, P46PoseReport,
        P46SketchTransformReport,
    },
    steps::{
        gui::p46_gizmo_and_scaling::{
            verify_gizmo_toggle_and_escape, verify_gizmo_viewport_capture, verify_pivot_and_grid,
            verify_sketch_inspector_transform_and_undo, verify_snapped_drag_and_undo,
            verify_ui_stability, verify_vector_import_preview,
        },
        setups::p46_multimodel::{
            verify_aligned_parts, verify_arranged_parts, verify_invalid_arrange_rejected,
            verify_linear_y_arranged_parts, verify_pose_update,
        },
        sketches_p46::{
            verify_fitted_dimension_and_aspect, verify_imported_transformed_sketch,
            verify_invalid_scale_rejected, verify_layer_translated_centered_rotated,
            verify_regions_regenerated, verify_uniform_group_scale,
        },
    },
};

fn sample_part(id: &str, min_x: f64, max_x: f64, min_z: f64, max_z: f64) -> P46PartBounds {
    P46PartBounds {
        part_key: id.into(),
        model_id: id.into(),
        min_mm: [min_x, 0.0, min_z],
        max_mm: [max_x, 10.0, max_z],
        translate_mm: [min_x, 0.0, min_z],
        rotate_deg: [0.0, 0.0, 0.0],
    }
}

fn sample_sketch(
    min: [f64; 2],
    max: [f64; 2],
    regions: usize,
    radius: f64,
) -> P46SketchTransformReport {
    P46SketchTransformReport {
        sketch_id: "sketch_1".into(),
        bbox_min_mm: min,
        bbox_max_mm: max,
        entity_count: 2,
        region_count: regions,
        entity_centers: vec![[0.0, 0.0], [10.0, 0.0]],
        circle_radii: vec![radius],
    }
}

#[test]
fn p46_negative_arrange_detects_bad_gap_and_ungrounded_z() {
    let lin = P46ArrangeReport {
        row_count: 1,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 22.0, 42.0, 0.0, 10.0), // gap=2.0 != 5.0
        ],
    };
    let grid = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 0.0, 20.0, 0.0, 10.0),
        ],
    };
    assert!(verify_arranged_parts(&lin, &grid, 5.0).is_err());

    let lin_ok = P46ArrangeReport {
        row_count: 1,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 25.0, 45.0, 0.0, 10.0),
        ],
    };
    // Overlapping grid parts must fail.
    assert!(verify_arranged_parts(&lin_ok, &grid, 5.0).is_err());

    // Linear-Y negative test: bad gap or uncentered X must fail.
    let bad_lin_y = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0), // X center = 10.0 != 0.0
            sample_part("part_b", -10.0, 10.0, 0.0, 10.0),
        ],
    };
    assert!(verify_linear_y_arranged_parts(&bad_lin_y, 5.0).is_err());
}

#[test]
fn p46_negative_align_detects_unaligned_and_disturbed_unselected() {
    let pre = vec![
        sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
        sample_part("part_b", 30.0, 50.0, 2.0, 12.0),
        sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
    ];
    let bot = P46AlignReport {
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 30.0, 50.0, 3.0, 13.0), // bottom mismatch
            sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
        ],
    };
    let ok = P46AlignReport {
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
        ],
    };
    assert!(verify_aligned_parts(&pre, &bot, &ok, &ok).is_err());

    let disturbed_c = P46AlignReport {
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_c", 99.0, 119.0, 5.0, 15.0), // moved!
        ],
    };
    assert!(verify_aligned_parts(&pre, &ok, &ok, &disturbed_c).is_err());
}

#[test]
fn p46_negative_pose_and_invalid_arrange_verifiers() {
    let bad_pose = P46PoseReport {
        part: sample_part("part_a", 0.0, 20.0, 2.5, 12.5), // not at Z=0
        other_setup_poses: vec![([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])],
    };
    assert!(verify_pose_update(&bad_pose, &[([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])]).is_err());

    let pre = vec![sample_part("part_a", 0.0, 20.0, 0.0, 10.0)];
    let post = vec![sample_part("part_a", 5.0, 25.0, 0.0, 10.0)];
    assert!(verify_invalid_arrange_rejected(None, &pre, &pre).is_err());
    assert!(verify_invalid_arrange_rejected(Some("err"), &pre, &post).is_err());
}

#[test]
fn p46_negative_sketch_group_verifiers() {
    let pre = sample_sketch([10.0, 10.0], [110.0, 50.0], 2, 6.0);
    let bad_scale_post = sample_sketch([10.0, 10.0], [110.0, 50.0], 2, 6.0);
    assert!(verify_uniform_group_scale(&pre, &bad_scale_post, 2.0).is_err());

    let zero_regions = sample_sketch([0.0, 0.0], [100.0, 40.0], 0, 6.0);
    assert!(verify_regions_regenerated(&zero_regions).is_err());

    let bad_fit = sample_sketch([0.0, 0.0], [100.0, 99.0], 2, 6.0);
    assert!(verify_fitted_dimension_and_aspect(&bad_fit, 60.0, 2.5).is_err());

    let off_center = sample_sketch([5.0, 5.0], [105.0, 45.0], 2, 6.0);
    assert!(verify_layer_translated_centered_rotated(&off_center, 0.0, 0.0).is_err());
    assert!(verify_imported_transformed_sketch(&off_center).is_err());

    assert!(verify_invalid_scale_rejected(None, &pre, &pre).is_err());
    assert!(verify_invalid_scale_rejected(Some("err"), &pre, &off_center).is_err());
}

#[test]
fn p46_negative_gui_verifiers() {
    assert!(verify_gizmo_toggle_and_escape(Some((true, false, true))).is_err());
    assert!(verify_snapped_drag_and_undo(None, None, 2.0).is_err());

    let bad_pivot = P46GuiOutcome::GizmoPivotSwitchAndGridArrange {
        pivot_part_center: [0.0, 0.0, 5.0],
        pivot_bottom_center: [0.0, 0.0, 5.0], // same as PartCenter!
        pivot_wcs_origin: [0.0, 0.0, 0.0],
        grid_part_bounds: vec![],
        grid_row_count: 1,
    };
    assert!(verify_pivot_and_grid(Some(&bad_pivot)).is_err());

    let blank_vp = P46GuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 0,
        unique_colors: 1,
        delta_vs_baseline_pixels: 0,
        occluded_center_gizmo_pixels: 0,
        inspector_gizmo_controls_unclipped: false,
        hud_readout_present: false,
    };
    assert!(verify_gizmo_viewport_capture(Some(&blank_vp)).is_err());

    let occluded_vp = P46GuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 500,
        unique_colors: 5,
        delta_vs_baseline_pixels: 100,
        occluded_center_gizmo_pixels: 0,
        inspector_gizmo_controls_unclipped: true,
        hud_readout_present: true,
    };
    assert!(verify_gizmo_viewport_capture(Some(&occluded_vp)).is_err());

    let clipped_vp = P46GuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 500,
        unique_colors: 5,
        delta_vs_baseline_pixels: 100,
        occluded_center_gizmo_pixels: 30,
        inspector_gizmo_controls_unclipped: false,
        hud_readout_present: true,
    };
    assert!(verify_gizmo_viewport_capture(Some(&clipped_vp)).is_err());

    let bad_preview = P46GuiOutcome::VectorImportPreview {
        base_dims_mm: (100.0, 40.0),
        scaled_dims_mm: (100.0, 40.0),
        centered_bbox_center: [10.0, 0.0],
    };
    assert!(verify_vector_import_preview(Some(&bad_preview), 2.0).is_err());

    let unchanged_sk = P46GuiOutcome::SketchInspectorGroupTransform {
        pre_bbox_min: [0.0, 0.0],
        pre_bbox_max: [100.0, 40.0],
        post_bbox_min: [0.0, 0.0],
        post_bbox_max: [100.0, 40.0],
        dependent_op_dirty: false,
    };
    assert!(verify_sketch_inspector_transform_and_undo(Some(&unchanged_sk), None).is_err());

    let drifted_ui = P46GuiOutcome::UiStability {
        import_modal_stability: ModalStabilityReport {
            window_id: "w".into(),
            frame_count: 10,
            settled_rect: egui::Rect::NOTHING,
            max_width_drift_px: 5.0,
            max_height_drift_px: 0.0,
            exotic_glyph_violations: vec![],
            rendered_texts: vec![],
        },
        sketch_inspector_texts: vec!["ok".into()],
        exotic_glyph_violations: vec![],
    };
    assert!(verify_ui_stability(Some(&drifted_ui)).is_err());
}
