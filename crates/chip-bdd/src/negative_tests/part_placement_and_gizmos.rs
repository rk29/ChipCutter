//! Negative assertion unit tests for every Phase 46 (`p46-m5`) `Then` verifier.
//! Proves that each verifier fails deterministically (`Err(StepError::Assertion(_))` or
//! `Err(StepError::MissingState(_))`) on defective, inverted, or missing state.

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::part_placement_types::{
        P46AlignReport, P46ArrangeReport, P46PartBounds, P46PoseReport, P46SketchTransformReport,
        PartPlacementGuiOutcome,
    },
    steps::{
        gui::gizmo_and_scaling::{
            verify_gizmo_toggle_and_escape, verify_gizmo_viewport_capture, verify_pivot_and_grid,
            verify_sketch_inspector_transform_and_undo, verify_snapped_drag_and_undo,
            verify_ui_stability, verify_vector_import_preview,
        },
        setups::multimodel_placement::{
            verify_aligned_parts, verify_arranged_parts, verify_invalid_arrange_rejected,
            verify_linear_y_arranged_parts, verify_pose_update,
        },
        sketches_group_transforms::{
            verify_fitted_dimension_and_aspect, verify_imported_transformed_sketch,
            verify_invalid_scale_rejected, verify_layer_translated_centered_rotated,
            verify_regions_regenerated, verify_uniform_group_scale,
        },
    },
};

fn sample_part(id: &str, min_x: f64, max_x: f64, min_z: f64, max_z: f64) -> P46PartBounds {
    sample_part_xy(id, min_x, max_x, 0.0, 10.0, min_z, max_z)
}

fn sample_part_xy(
    id: &str,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    min_z: f64,
    max_z: f64,
) -> P46PartBounds {
    P46PartBounds {
        part_key: id.into(),
        model_id: id.into(),
        min_mm: [min_x, min_y, min_z],
        max_mm: [max_x, max_y, max_z],
        translate_mm: [min_x, min_y, min_z],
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
fn p46_negative_arrange_detects_bad_gap_grid_row_col_spacing_and_ungrounded_z() {
    let lin = P46ArrangeReport {
        row_count: 1,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 22.0, 42.0, 0.0, 10.0), // gap=2.0 != 5.0
        ],
    };
    let grid_overlap = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 0.0, 20.0, 0.0, 10.0),
        ],
    };
    assert!(verify_arranged_parts(&lin, &grid_overlap, 5.0).is_err());

    let lin_ok = P46ArrangeReport {
        row_count: 1,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 25.0, 45.0, 0.0, 10.0),
        ],
    };
    // Overlapping grid parts must fail.
    assert!(verify_arranged_parts(&lin_ok, &grid_overlap, 5.0).is_err());

    // Non-overlapping 2-row grid with WRONG inter-row gap (12.0 != 5.0) must fail (H5).
    let grid_bad_row_gap = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part_xy("part_a", 0.0, 20.0, 0.0, 10.0, 0.0, 10.0),
            sample_part_xy("part_b", 0.0, 20.0, 22.0, 32.0, 0.0, 10.0),
        ],
    };
    assert!(verify_arranged_parts(&lin_ok, &grid_bad_row_gap, 5.0).is_err());

    // Non-overlapping 2-row grid with WRONG inter-column gap (10.0 != 5.0) must fail (H5).
    let grid_bad_col_gap = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part_xy("part_a", 0.0, 20.0, 0.0, 10.0, 0.0, 10.0),
            sample_part_xy("part_b", 30.0, 50.0, 0.0, 10.0, 0.0, 10.0), // col gap=10 != 5
            sample_part_xy("part_c", 0.0, 20.0, 15.0, 25.0, 0.0, 10.0), // row gap=5 OK
        ],
    };
    assert!(verify_arranged_parts(&lin_ok, &grid_bad_col_gap, 5.0).is_err());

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
fn p46_negative_align_detects_wrong_reference_unaligned_and_disturbed_unselected() {
    let pre = vec![
        sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
        sample_part("part_b", 30.0, 50.0, 4.0, 14.0),
        sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
    ];
    // Aligned to part_a (element 0) instead of reference part_b must fail (C3)!
    let wrong_ref = P46AlignReport {
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
        ],
    };
    let ok_ref_b = P46AlignReport {
        parts: vec![
            sample_part("part_a", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_b", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
        ],
    };
    assert!(verify_aligned_parts(&pre, &wrong_ref, &ok_ref_b, &ok_ref_b).is_err());

    let bot_mismatch = P46AlignReport {
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
        ],
    };
    assert!(verify_aligned_parts(&pre, &bot_mismatch, &ok_ref_b, &ok_ref_b).is_err());

    let disturbed_c = P46AlignReport {
        parts: vec![
            sample_part("part_a", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_b", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_c", 99.0, 119.0, 5.0, 15.0), // moved!
        ],
    };
    assert!(verify_aligned_parts(&pre, &ok_ref_b, &ok_ref_b, &disturbed_c).is_err());
}

#[test]
fn p46_negative_pose_and_invalid_arrange_verifiers() {
    let pre_box = sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 5.0, 17.0);
    let ungrounded = P46PoseReport {
        part: sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 2.5, 14.5), // not at Z=0
        other_setup_poses: vec![([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])],
    };
    assert!(
        verify_pose_update(
            &ungrounded,
            &[([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])],
            45.0,
            Some(&pre_box),
        )
        .is_err()
    );

    // Grounded at Z=0 but NOT rotated (`rotate_deg == [0,0,0]` / unrotated XY extents) must fail (H5)!
    let unrotated = P46PoseReport {
        part: sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 0.0, 12.0),
        other_setup_poses: vec![([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])],
    };
    assert!(
        verify_pose_update(
            &unrotated,
            &[([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])],
            45.0,
            Some(&pre_box),
        )
        .is_err()
    );

    // `rotate_deg` claims 45 deg, but XY extents were never actually rotated -> must fail (H5)!
    let mut fake_rot_part = sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 0.0, 12.0);
    fake_rot_part.rotate_deg = [0.0, 0.0, 45.0];
    let fake_rot = P46PoseReport {
        part: fake_rot_part,
        other_setup_poses: vec![([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])],
    };
    assert!(
        verify_pose_update(
            &fake_rot,
            &[([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])],
            45.0,
            Some(&pre_box),
        )
        .is_err()
    );

    let pre = vec![sample_part("part_a", 0.0, 20.0, 0.0, 10.0)];
    let post = vec![sample_part("part_a", 5.0, 25.0, 0.0, 10.0)];
    assert!(verify_invalid_arrange_rejected(None, &pre, &pre).is_err());
    assert!(verify_invalid_arrange_rejected(Some("err"), &pre, &post).is_err());
}

#[test]
fn p46_negative_sketch_group_verifiers() {
    let mut pre = sample_sketch([10.0, 10.0], [110.0, 50.0], 2, 6.0);
    pre.entity_centers = vec![[40.0, 30.0], [95.0, 25.0]];

    // Unscaled post must fail.
    let bad_scale_post = pre.clone();
    assert!(verify_uniform_group_scale(&pre, &bad_scale_post, 2.0).is_err());

    // Overall bbox + circle radius scaled 2x, but entity centers NOT scaled around group center -> must fail (H5)!
    let drifted_centers = P46SketchTransformReport {
        sketch_id: "sketch_1".into(),
        bbox_min_mm: [-40.0, -10.0],
        bbox_max_mm: [160.0, 70.0],
        entity_count: 2,
        region_count: 2,
        entity_centers: vec![[40.0, 30.0], [95.0, 25.0]], // unscaled relative hole-to-outline spacing!
        circle_radii: vec![12.0],
    };
    assert!(verify_uniform_group_scale(&pre, &drifted_centers, 2.0).is_err());

    let zero_regions = sample_sketch([0.0, 0.0], [100.0, 40.0], 0, 6.0);
    assert!(verify_regions_regenerated(&zero_regions).is_err());

    // Fit width bad even when fit height is good -> must fail (H5)!
    let bad_fit_w = sample_sketch([0.0, 0.0], [99.0, 40.0], 2, 6.0);
    let ok_fit_h = sample_sketch([0.0, 0.0], [150.0, 60.0], 2, 6.0);
    assert!(verify_fitted_dimension_and_aspect(&bad_fit_w, &ok_fit_h, 160.0, 60.0, 2.5).is_err());
    // Fit height bad even when fit width is good -> must fail (H5)!
    let ok_fit_w = sample_sketch([0.0, 0.0], [160.0, 64.0], 2, 6.0);
    let bad_fit_h = sample_sketch([0.0, 0.0], [100.0, 99.0], 2, 6.0);
    assert!(verify_fitted_dimension_and_aspect(&ok_fit_w, &bad_fit_h, 160.0, 60.0, 2.5).is_err());

    // Layer translated/centered at (0,0) but NOT rotated (same 100x40 dims & unrotated centers) -> must fail (H5)!
    let centered_unrotated = P46SketchTransformReport {
        sketch_id: "sketch_1".into(),
        bbox_min_mm: [-50.0, -20.0],
        bbox_max_mm: [50.0, 20.0],
        entity_count: 2,
        region_count: 2,
        entity_centers: vec![[-20.0, 0.0], [35.0, -5.0]],
        circle_radii: vec![6.0],
    };
    assert!(
        verify_layer_translated_centered_rotated(&pre, &centered_unrotated, 0.0, 0.0, 30.0)
            .is_err()
    );

    // Imported sketch centered at (0,0) but unscaled & unrotated -> must fail (H5)!
    assert!(verify_imported_transformed_sketch(&centered_unrotated, 2.0, 30.0).is_err());

    let off_center = sample_sketch([5.0, 5.0], [105.0, 45.0], 2, 6.0);
    assert!(verify_invalid_scale_rejected(None, &pre, &pre).is_err());
    assert!(verify_invalid_scale_rejected(Some("err"), &pre, &off_center).is_err());
}

#[test]
fn p46_negative_gui_verifiers() {
    assert!(verify_gizmo_toggle_and_escape(Some((true, false)), Some(true)).is_err());
    assert!(verify_gizmo_toggle_and_escape(Some((true, true)), Some(false)).is_err());
    assert!(verify_gizmo_toggle_and_escape(Some((true, true)), None).is_err());
    assert!(verify_snapped_drag_and_undo(None, None, 2.0).is_err());

    // Unsnapped axial drag or failed prior atomic undo must fail.
    let bad_drag = PartPlacementGuiOutcome::GizmoDragSnappedHandles {
        pre_drag_translate: [0.0, 0.0, 0.0],
        post_axial_translate: [2.5, 0.0, 0.0], // not a multiple of 2.0
        post_planar_xz_translate: [2.0, 0.0, 4.0],
        post_planar_yz_translate: [0.0, 4.0, 2.0],
        axial_undo_restored: false,
        planar_xz_undo_restored: true,
    };
    assert!(verify_snapped_drag_and_undo(Some(&bad_drag), None, 2.0).is_err());

    let bad_pivot = PartPlacementGuiOutcome::GizmoPivotSwitched {
        pivot_part_center: [0.0, 0.0, 5.0],
        pivot_bottom_center: [0.0, 0.0, 5.0], // same as PartCenter!
        pivot_wcs_origin: [0.0, 0.0, 0.0],
    };
    let bad_grid = PartPlacementGuiOutcome::InspectorGridArranged {
        grid_part_bounds: vec![],
        grid_row_count: 1,
    };
    assert!(verify_pivot_and_grid(Some(&bad_pivot), Some(&bad_grid)).is_err());
    assert!(verify_pivot_and_grid(Some(&bad_pivot), None).is_err());

    let blank_vp = PartPlacementGuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 0,
        unique_colors: 1,
        delta_vs_baseline_pixels: 0,
        rotate_delta_vs_baseline_pixels: 0,
        rotate_vs_translate_delta_pixels: 0,
        occluded_center_gizmo_pixels: 0,
        inspector_gizmo_controls_unclipped: false,
        hud_readout_present: false,
        hud_rendered_texts_matched: false,
    };
    assert!(verify_gizmo_viewport_capture(Some(&blank_vp)).is_err());

    // Missing Rotate rings render delta must fail (C2).
    let missing_rotate_vp = PartPlacementGuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 500,
        unique_colors: 5,
        delta_vs_baseline_pixels: 100,
        rotate_delta_vs_baseline_pixels: 0,
        rotate_vs_translate_delta_pixels: 0,
        occluded_center_gizmo_pixels: 30,
        inspector_gizmo_controls_unclipped: true,
        hud_readout_present: true,
        hud_rendered_texts_matched: true,
    };
    assert!(verify_gizmo_viewport_capture(Some(&missing_rotate_vp)).is_err());

    // HUD formatted but NOT actually rendered into viewport overlay must fail (C2).
    let missing_hud_render_vp = PartPlacementGuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 500,
        unique_colors: 5,
        delta_vs_baseline_pixels: 100,
        rotate_delta_vs_baseline_pixels: 80,
        rotate_vs_translate_delta_pixels: 60,
        occluded_center_gizmo_pixels: 30,
        inspector_gizmo_controls_unclipped: true,
        hud_readout_present: true,
        hud_rendered_texts_matched: false,
    };
    assert!(verify_gizmo_viewport_capture(Some(&missing_hud_render_vp)).is_err());

    let occluded_vp = PartPlacementGuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 500,
        unique_colors: 5,
        delta_vs_baseline_pixels: 100,
        rotate_delta_vs_baseline_pixels: 80,
        rotate_vs_translate_delta_pixels: 60,
        occluded_center_gizmo_pixels: 0,
        inspector_gizmo_controls_unclipped: true,
        hud_readout_present: true,
        hud_rendered_texts_matched: true,
    };
    assert!(verify_gizmo_viewport_capture(Some(&occluded_vp)).is_err());

    let clipped_vp = PartPlacementGuiOutcome::GizmoViewportCapture {
        png_len: 100,
        width: 320,
        height: 240,
        non_bg_pixels: 500,
        unique_colors: 5,
        delta_vs_baseline_pixels: 100,
        rotate_delta_vs_baseline_pixels: 80,
        rotate_vs_translate_delta_pixels: 60,
        occluded_center_gizmo_pixels: 30,
        inspector_gizmo_controls_unclipped: false,
        hud_readout_present: true,
        hud_rendered_texts_matched: true,
    };
    assert!(verify_gizmo_viewport_capture(Some(&clipped_vp)).is_err());

    let bad_preview = PartPlacementGuiOutcome::VectorImportPreview {
        base_dims_mm: (100.0, 40.0),
        scaled_dims_mm: (200.0, 80.0),
        centered_bbox_center: [0.0, 0.0],
        preview_group_bounds_rendered: false,
        committed_sketch_count: 0,
        committed_bbox_dims_mm: (0.0, 0.0),
        committed_bbox_center: [0.0, 0.0],
    };
    assert!(verify_vector_import_preview(Some(&bad_preview), 2.0).is_err());

    let unchanged_sk = PartPlacementGuiOutcome::SketchInspectorGroupTransform {
        pre_bbox_min: [0.0, 0.0],
        pre_bbox_max: [100.0, 40.0],
        post_bbox_min: [0.0, 0.0],
        post_bbox_max: [100.0, 40.0],
        dependent_op_dirty: false,
        layer_bounds_rendered: false,
        center_origin_verified: false,
        redo_restored_post_bbox: false,
    };
    assert!(verify_sketch_inspector_transform_and_undo(Some(&unchanged_sk), None).is_err());

    let drifted_ui = PartPlacementGuiOutcome::UiStability {
        import_modal_stability: ModalStabilityReport {
            window_id: "w".into(),
            frame_count: 10,
            settled_rect: egui::Rect::NOTHING,
            max_width_drift_px: 5.0,
            max_height_drift_px: 0.0,
            exotic_glyph_violations: vec![],
            rendered_texts: vec![],
        },
        sketch_inspector_texts: vec!["Layer Bounds: 100.00 mm x 40.00 mm".into()],
        exotic_glyph_violations: vec![],
    };
    assert!(verify_ui_stability(Some(&drifted_ui)).is_err());

    // Collapsed Sketch Inspector missing "Layer Bounds:" must fail (C1)!
    let collapsed_sk_ui = PartPlacementGuiOutcome::UiStability {
        import_modal_stability: ModalStabilityReport {
            window_id: "w".into(),
            frame_count: 10,
            settled_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(560.0, 520.0)),
            max_width_drift_px: 0.0,
            max_height_drift_px: 0.0,
            exotic_glyph_violations: vec![],
            rendered_texts: vec![],
        },
        sketch_inspector_texts: vec!["Layer / Group Transform".into()],
        exotic_glyph_violations: vec![],
    };
    assert!(verify_ui_stability(Some(&collapsed_sk_ui)).is_err());
}
