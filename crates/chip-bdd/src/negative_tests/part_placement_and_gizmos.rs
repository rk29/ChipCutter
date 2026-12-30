//! Negative assertion unit tests for every Phase 46 (`p46-m5`) `Then` verifier.

use super::valid_stability;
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
        rotate_deg: [0.0; 3],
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
            sample_part("part_b", 22.0, 42.0, 0.0, 10.0),
        ],
    };
    let lin_ok = P46ArrangeReport {
        row_count: 1,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 25.0, 45.0, 0.0, 10.0),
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
    assert!(verify_arranged_parts(&lin_ok, &grid_overlap, 5.0).is_err());

    let grid_bad_row_gap = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part_xy("part_a", 0.0, 20.0, 0.0, 10.0, 0.0, 10.0),
            sample_part_xy("part_b", 0.0, 20.0, 22.0, 32.0, 0.0, 10.0),
        ],
    };
    assert!(verify_arranged_parts(&lin_ok, &grid_bad_row_gap, 5.0).is_err());

    let grid_bad_col_gap = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part_xy("part_a", 0.0, 20.0, 0.0, 10.0, 0.0, 10.0),
            sample_part_xy("part_b", 30.0, 50.0, 0.0, 10.0, 0.0, 10.0),
            sample_part_xy("part_c", 0.0, 20.0, 15.0, 25.0, 0.0, 10.0),
        ],
    };
    assert!(verify_arranged_parts(&lin_ok, &grid_bad_col_gap, 5.0).is_err());

    let bad_lin_y = P46ArrangeReport {
        row_count: 2,
        stock_bottom_z: 0.0,
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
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
    let ok_ref_b = P46AlignReport {
        parts: vec![
            sample_part("part_a", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_b", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
        ],
    };
    let wrong_ref = P46AlignReport {
        parts: vec![
            sample_part("part_a", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_b", 0.0, 20.0, 0.0, 10.0),
            sample_part("part_c", 90.0, 110.0, 5.0, 15.0),
        ],
    };
    assert!(verify_aligned_parts(&pre, &wrong_ref, &ok_ref_b, &ok_ref_b).is_err());
    assert!(
        verify_aligned_parts(
            &pre,
            &P46AlignReport { parts: pre.clone() },
            &ok_ref_b,
            &ok_ref_b
        )
        .is_err()
    );

    let disturbed_c = P46AlignReport {
        parts: vec![
            sample_part("part_a", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_b", 30.0, 50.0, 4.0, 14.0),
            sample_part("part_c", 99.0, 119.0, 5.0, 15.0),
        ],
    };
    assert!(verify_aligned_parts(&pre, &ok_ref_b, &ok_ref_b, &disturbed_c).is_err());
}

#[test]
fn p46_negative_pose_and_invalid_arrange_verifiers() {
    let pre_box = sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 5.0, 17.0);
    let other = [([0.0, 0.0, 12.0], [180.0, 0.0, 0.0])];
    let mut fake_rot_part = sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 0.0, 12.0);
    fake_rot_part.rotate_deg = [0.0, 0.0, 45.0];

    for part in [
        sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 2.5, 14.5),
        sample_part_xy("part_a", 0.0, 30.0, 0.0, 20.0, 0.0, 12.0),
        fake_rot_part,
    ] {
        let rep = P46PoseReport {
            part,
            other_setup_poses: other.to_vec(),
        };
        assert!(verify_pose_update(&rep, &other, 45.0, Some(&pre_box)).is_err());
    }

    let pre = vec![sample_part("part_a", 0.0, 20.0, 0.0, 10.0)];
    let post = vec![sample_part("part_a", 5.0, 25.0, 0.0, 10.0)];
    assert!(verify_invalid_arrange_rejected(None, &pre, &pre).is_err());
    assert!(verify_invalid_arrange_rejected(Some("err"), &pre, &post).is_err());
}

#[test]
fn p46_negative_sketch_group_verifiers() {
    let mut pre = sample_sketch([10.0, 10.0], [110.0, 50.0], 2, 6.0);
    pre.entity_centers = vec![[40.0, 30.0], [95.0, 25.0]];
    assert!(verify_uniform_group_scale(&pre, &pre, 2.0).is_err());

    let drifted_centers = P46SketchTransformReport {
        bbox_min_mm: [-40.0, -10.0],
        bbox_max_mm: [160.0, 70.0],
        circle_radii: vec![12.0],
        ..pre.clone()
    };
    assert!(verify_uniform_group_scale(&pre, &drifted_centers, 2.0).is_err());
    assert!(verify_regions_regenerated(&sample_sketch([0.0, 0.0], [100.0, 40.0], 0, 6.0)).is_err());

    assert!(
        verify_fitted_dimension_and_aspect(
            &sample_sketch([0.0, 0.0], [99.0, 40.0], 2, 6.0),
            &sample_sketch([0.0, 0.0], [150.0, 60.0], 2, 6.0),
            160.0,
            60.0,
            2.5
        )
        .is_err()
    );
    assert!(
        verify_fitted_dimension_and_aspect(
            &sample_sketch([0.0, 0.0], [160.0, 64.0], 2, 6.0),
            &sample_sketch([0.0, 0.0], [100.0, 99.0], 2, 6.0),
            160.0,
            60.0,
            2.5
        )
        .is_err()
    );

    let centered_unrotated = P46SketchTransformReport {
        bbox_min_mm: [-50.0, -20.0],
        bbox_max_mm: [50.0, 20.0],
        entity_centers: vec![[-20.0, 0.0], [35.0, -5.0]],
        ..pre.clone()
    };
    assert!(
        verify_layer_translated_centered_rotated(&pre, &centered_unrotated, 0.0, 0.0, 30.0)
            .is_err()
    );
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

    let bad_drag = PartPlacementGuiOutcome::GizmoDragSnappedHandles {
        pre_drag_translate: [0.0; 3],
        post_axial_translate: [2.5, 0.0, 0.0],
        post_planar_xz_translate: [2.0, 0.0, 4.0],
        post_planar_yz_translate: [0.0, 4.0, 2.0],
        axial_undo_restored: false,
        planar_xz_undo_restored: true,
    };
    assert!(verify_snapped_drag_and_undo(Some(&bad_drag), None, 2.0).is_err());

    let bad_pivot = PartPlacementGuiOutcome::GizmoPivotSwitched {
        pivot_part_center: [0.0, 0.0, 5.0],
        pivot_bottom_center: [0.0, 0.0, 5.0],
        pivot_wcs_origin: [0.0; 3],
    };
    let bad_grid = PartPlacementGuiOutcome::InspectorGridArranged {
        grid_part_bounds: Vec::new(),
        grid_row_count: 1,
    };
    assert!(verify_pivot_and_grid(Some(&bad_pivot), Some(&bad_grid)).is_err());
    assert!(verify_pivot_and_grid(Some(&bad_pivot), None).is_err());

    let vp = |non_bg, unique, delta, rot_d, rot_vs_t, occ, unclipped, hud_p, hud_m| {
        PartPlacementGuiOutcome::GizmoViewportCapture {
            png_len: 100,
            width: 320,
            height: 240,
            non_bg_pixels: non_bg,
            unique_colors: unique,
            delta_vs_baseline_pixels: delta,
            rotate_delta_vs_baseline_pixels: rot_d,
            rotate_vs_translate_delta_pixels: rot_vs_t,
            occluded_center_gizmo_pixels: occ,
            inspector_gizmo_controls_unclipped: unclipped,
            hud_readout_present: hud_p,
            hud_rendered_texts_matched: hud_m,
        }
    };
    for bad_vp in [
        vp(0, 1, 0, 0, 0, 0, false, false, false),
        vp(500, 5, 100, 0, 0, 30, true, true, true),
        vp(500, 5, 100, 80, 60, 30, true, true, false),
        vp(500, 5, 100, 80, 60, 0, true, true, true),
        vp(500, 5, 100, 80, 60, 30, false, true, true),
    ] {
        assert!(verify_gizmo_viewport_capture(Some(&bad_vp)).is_err());
    }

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
            max_width_drift_px: 5.0,
            settled_rect: egui::Rect::NOTHING,
            ..valid_stability("w")
        },
        sketch_inspector_texts: vec!["Layer Bounds: 100.00 mm x 40.00 mm".into()],
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_ui_stability(Some(&drifted_ui)).is_err());

    let collapsed_sk_ui = PartPlacementGuiOutcome::UiStability {
        import_modal_stability: valid_stability("w"),
        sketch_inspector_texts: vec!["Layer / Group Transform".into()],
        exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_ui_stability(Some(&collapsed_sk_ui)).is_err());
}
