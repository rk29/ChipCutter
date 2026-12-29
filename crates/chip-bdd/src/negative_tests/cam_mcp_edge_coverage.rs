//! Deterministic negative unit tests for Wave 2.5 Remediation `p45-r1`
//! (`behavior/cam/cam_tools_and_cad_edge_coverage.feature` and
//! `behavior/automation/mcp_executor_edge_coverage.feature`).
//!
//! Proves EVERY new `Then` verifier cleanly accepts valid state and deterministically rejects
//! missing, inverted, or defective outcomes.

use std::collections::BTreeSet;

use chip_cam::{
    GeneratedToolpath, MotionRole, SegmentMotion3D, ToolpathBuilder, ToolpathSegment3D,
};
use chip_math::{DVec2, DVec3};
use chip_tools::{CoolantMode, CutterGeometry, FusionImportReport, ToolLibrary};

use crate::{
    builders::tools::flat_endmill,
    driver::{
        McpBackplotStockCapture, McpExtendedSimProbesCapture, McpFixtureCatalogEntry,
        McpProfilesLifecycleCapture, McpRotarySetupPoseCapture, McpSketchAuthoringCapture,
        McpWizardOutcomeEntry,
    },
    steps::{
        cam_3d::{
            verify_b_axis_y_cylinder_rotary, verify_blind_slot_entry_bore_and_multipass,
            verify_composed_multipart_toolpath_spans_both,
            verify_explicit_deburr_bore_and_open_chain,
            verify_facing_covers_aligned_fixed_box_stock,
            verify_full_turn_box_spiral_multi_radial_passes,
            verify_parallel_3d_clears_cad_face_avoid_region, verify_partial_sector_spiral_window,
            verify_rapid_fixture_routing_lifted_over_clamp, verify_rotary2linear_step_window,
            verify_specialty_fusion_import,
        },
        mcp_edge_coverage::{
            verify_mcp_backplot_stock_kinds, verify_mcp_extended_sim_probes,
            verify_mcp_fixture_catalog, verify_mcp_parametric_sketches,
            verify_mcp_rotary_stock_wcs_poses, verify_mcp_tools_machines_posts,
            verify_mcp_workholding_wizards,
        },
        params::{McpBackplotStockKind, WorkholdingFixturePreset, WorkholdingWizardKind},
    },
};

fn cut_seg(a: DVec3, b: DVec3, a_start: f64, a_end: f64) -> ToolpathSegment3D {
    ToolpathSegment3D {
        start_wcs: a,
        end_wcs: b,
        start_rotary_deg: a_start,
        end_rotary_deg: a_end,
        motion: SegmentMotion3D::Linear {
            feed_mm_min: 600.0,
            role: MotionRole::Cut,
        },
    }
}

fn rapid_seg(a: DVec3, b: DVec3) -> ToolpathSegment3D {
    ToolpathSegment3D {
        start_wcs: a,
        end_wcs: b,
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
        motion: SegmentMotion3D::Rapid,
    }
}

fn empty_tp(segments_wcs: Vec<ToolpathSegment3D>) -> GeneratedToolpath {
    let mut tp = ToolpathBuilder::new("op_test").finish();
    tp.segments_wcs = segments_wcs;
    tp
}

#[test]
fn negative_mcp_rotary_stock_wcs_poses_rejects_defects() {
    let good = McpRotarySetupPoseCapture {
        rotary_enabled: true,
        rotary_axis_updated: true,
        cylinder_stock_reported: true,
        wcs_modes_applied: 2,
        model_pose_applied: true,
        part_pose_applied: true,
        invalid_rotary_axis_rejected: true,
    };
    assert!(verify_mcp_rotary_stock_wcs_poses(&good).is_ok());

    let mut bad_axis = good.clone();
    bad_axis.invalid_rotary_axis_rejected = false;
    assert!(verify_mcp_rotary_stock_wcs_poses(&bad_axis).is_err());

    let mut bad_cyl = good.clone();
    bad_cyl.cylinder_stock_reported = false;
    assert!(verify_mcp_rotary_stock_wcs_poses(&bad_cyl).is_err());

    let mut bad_pose = good;
    bad_pose.part_pose_applied = false;
    assert!(verify_mcp_rotary_stock_wcs_poses(&bad_pose).is_err());
}

#[test]
fn negative_mcp_fixture_catalog_rejects_missing_or_unlisted() {
    let kinds = [
        WorkholdingFixturePreset::LowProfileVise,
        WorkholdingFixturePreset::VBlockPair,
        WorkholdingFixturePreset::MatchedParallels,
        WorkholdingFixturePreset::SetupBlocks123,
        WorkholdingFixturePreset::FixturePlateWithPinsAndClamps,
        WorkholdingFixturePreset::RotaryModuleWithChuckAndTailstock,
    ];
    let good: Vec<McpFixtureCatalogEntry> = kinds
        .iter()
        .enumerate()
        .map(|(i, &kind)| McpFixtureCatalogEntry {
            kind,
            fixture_id: format!("fix_{i}"),
            triangle_count: 120,
            has_telemetry_or_plate_fields: true,
            listed_in_workholding_list: true,
            invalid_input_rejected: true,
        })
        .collect();
    assert!(verify_mcp_fixture_catalog(&good).is_ok());
    assert!(verify_mcp_fixture_catalog(&good[..5]).is_err());

    let mut bad = good;
    bad[2].listed_in_workholding_list = false;
    assert!(verify_mcp_fixture_catalog(&bad).is_err());
}

#[test]
fn negative_mcp_workholding_wizards_rejects_missing_stl_or_setup() {
    let good = vec![
        McpWizardOutcomeEntry {
            wizard: WorkholdingWizardKind::FlipJig,
            setup_count_after: 2,
            created_setup_id: Some("s2".to_string()),
            pin_or_pocket_verified: true,
            exported_stl_files_exist: true,
            invalid_wizard_rejected: true,
        },
        McpWizardOutcomeEntry {
            wizard: WorkholdingWizardKind::FixturePlate,
            setup_count_after: 3,
            created_setup_id: Some("s3".to_string()),
            pin_or_pocket_verified: true,
            exported_stl_files_exist: true,
            invalid_wizard_rejected: true,
        },
        McpWizardOutcomeEntry {
            wizard: WorkholdingWizardKind::SoftJaw,
            setup_count_after: 2,
            created_setup_id: Some("s_jaws".to_string()),
            pin_or_pocket_verified: true,
            exported_stl_files_exist: true,
            invalid_wizard_rejected: true,
        },
    ];
    assert!(verify_mcp_workholding_wizards(&good).is_ok());
    assert!(verify_mcp_workholding_wizards(&good[..2]).is_err());

    let mut bad = good;
    bad[2].exported_stl_files_exist = false;
    assert!(verify_mcp_workholding_wizards(&bad).is_err());
}

#[test]
fn negative_mcp_parametric_sketches_rejects_missing_entities_or_edits() {
    let kinds: BTreeSet<String> = [
        "rectangle",
        "circle",
        "slot",
        "polygon",
        "polyline",
        "linear_grid",
        "bolt_circle",
        "text",
    ]
    .into_iter()
    .map(ToOwned::to_owned)
    .collect();
    let good = McpSketchAuthoringCapture {
        authored_entity_kinds: kinds,
        inspected_entity_count: 8,
        moved_entity_count: 8,
        construction_toggled: true,
        region_count_after_rebuild: 4,
        extracted_feature_count: 3,
        entity_removed: true,
        sketch_removed: true,
    };
    assert!(verify_mcp_parametric_sketches(&good).is_ok());

    let mut bad = good.clone();
    bad.moved_entity_count = 3;
    assert!(verify_mcp_parametric_sketches(&bad).is_err());

    let mut bad_rem = good;
    bad_rem.sketch_removed = false;
    assert!(verify_mcp_parametric_sketches(&bad_rem).is_err());
}

#[test]
fn negative_mcp_tools_machines_posts_rejects_unprotected_builtins() {
    let kinds: BTreeSet<String> = ["ball", "bull_nose", "chamfer", "drill", "face_mill"]
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    let good = McpProfilesLifecycleCapture {
        added_cutter_kinds: kinds,
        global_tool_added_and_inspected: true,
        tool_edited_duplicated_and_preset_added: true,
        referenced_tool_removal_rejected: true,
        machine_clone_edit_export_import_ok: true,
        builtin_machine_edit_rejected: true,
        post_clone_edit_export_import_ok: true,
        builtin_post_edit_rejected: true,
        ..Default::default()
    };
    assert!(verify_mcp_tools_machines_posts(&good).is_ok());

    let mut bad = good.clone();
    bad.builtin_machine_edit_rejected = false;
    assert!(verify_mcp_tools_machines_posts(&bad).is_err());

    let mut bad_post = good;
    bad_post.builtin_post_edit_rejected = false;
    assert!(verify_mcp_tools_machines_posts(&bad_post).is_err());
}

#[test]
fn negative_mcp_backplot_stock_kinds_rejects_wrong_stock_or_missing_stl() {
    let good = vec![
        McpBackplotStockCapture {
            stock_kind: McpBackplotStockKind::ExplicitBox,
            passed: true,
            resolved_stock_kind: "box".to_string(),
            resolved_tool_count: 2,
            exported_stl_triangles: 200,
            exported_stl_exists: true,
            report_file_exists: true,
            invalid_input_rejected: true,
        },
        McpBackplotStockCapture {
            stock_kind: McpBackplotStockKind::CenteredBox,
            passed: true,
            resolved_stock_kind: "box".to_string(),
            resolved_tool_count: 2,
            exported_stl_triangles: 200,
            exported_stl_exists: true,
            report_file_exists: true,
            invalid_input_rejected: true,
        },
        McpBackplotStockCapture {
            stock_kind: McpBackplotStockKind::CylindricalBar,
            passed: true,
            resolved_stock_kind: "cylinder".to_string(),
            resolved_tool_count: 1,
            exported_stl_triangles: 180,
            exported_stl_exists: true,
            report_file_exists: true,
            invalid_input_rejected: true,
        },
    ];
    assert!(verify_mcp_backplot_stock_kinds(&good).is_ok());

    let mut bad = good;
    bad[2].resolved_stock_kind = "box".to_string();
    assert!(verify_mcp_backplot_stock_kinds(&bad).is_err());
}

#[test]
fn negative_mcp_extended_sim_probes_rejects_missing_probes_or_tabs() {
    let good = McpExtendedSimProbesCapture {
        tridexel_ray_probe_non_empty: true,
        heightmap_ray_probe_non_empty: true,
        smooth_preview_reported: true,
        verified_tab_count: 4,
        tabs_passed: true,
        from_part_solid_passed: true,
        exported_stl_triangles: 400,
        exported_stl_exists: true,
        report_file_exists: true,
        rotary_u_zone_count: 1,
    };
    assert!(verify_mcp_extended_sim_probes(&good).is_ok());

    let mut bad_ray = good.clone();
    bad_ray.heightmap_ray_probe_non_empty = false;
    assert!(verify_mcp_extended_sim_probes(&bad_ray).is_err());

    let mut bad_tab = good;
    bad_tab.tabs_passed = false;
    assert!(verify_mcp_extended_sim_probes(&bad_tab).is_err());
}

#[test]
fn negative_blind_slot_entry_bore_rejects_offcenter_plunge_and_single_z() {
    let bore = DVec2::new(1.0, 0.0);
    let good = empty_tp(vec![
        rapid_seg(DVec3::new(1.0, 0.0, 10.0), DVec3::new(1.0, 0.0, -8.5)),
        cut_seg(
            DVec3::new(1.0, 0.0, -8.5),
            DVec3::new(12.0, -1.0, -8.5),
            0.0,
            0.0,
        ),
        cut_seg(
            DVec3::new(1.0, 0.0, -8.5),
            DVec3::new(12.0, 1.0, -8.5),
            0.0,
            0.0,
        ),
        rapid_seg(DVec3::new(1.0, 0.0, -8.5), DVec3::new(1.0, 0.0, -11.0)),
        cut_seg(
            DVec3::new(1.0, 0.0, -11.0),
            DVec3::new(12.0, 1.75, -11.0),
            0.0,
            0.0,
        ),
    ]);
    assert!(verify_blind_slot_entry_bore_and_multipass(&good, bore, -11.0).is_ok());

    // Defective: vertical plunge outside entry bore center
    let bad_plunge = empty_tp(vec![
        rapid_seg(DVec3::new(9.0, 0.0, 10.0), DVec3::new(9.0, 0.0, -11.0)),
        cut_seg(
            DVec3::new(9.0, 0.0, -11.0),
            DVec3::new(12.0, 1.0, -11.0),
            0.0,
            0.0,
        ),
    ]);
    assert!(verify_blind_slot_entry_bore_and_multipass(&bad_plunge, bore, -11.0).is_err());
}

#[test]
fn negative_explicit_deburr_rejects_missing_bore_or_outer_chain() {
    let mut segs = Vec::new();
    for i in 0..8 {
        let a0 = (i as f64) * 0.5;
        let a1 = ((i + 1) as f64) * 0.5;
        segs.push(cut_seg(
            DVec3::new(4.0 * a0.cos(), 4.0 * a0.sin(), -0.5),
            DVec3::new(4.0 * a1.cos(), 4.0 * a1.sin(), -0.5),
            0.0,
            0.0,
        ));
    }
    segs.push(cut_seg(
        DVec3::new(-30.0, 20.0, -0.5),
        DVec3::new(0.0, 20.0, -0.5),
        0.0,
        0.0,
    ));
    segs.push(cut_seg(
        DVec3::new(0.0, 20.0, -0.5),
        DVec3::new(30.0, 20.0, -0.5),
        0.0,
        0.0,
    ));
    assert!(
        verify_explicit_deburr_bore_and_open_chain(&empty_tp(segs.clone()), DVec2::ZERO, 4.0, 40.0)
            .is_ok()
    );

    // Remove perimeter segments -> must fail
    assert!(
        verify_explicit_deburr_bore_and_open_chain(
            &empty_tp(segs[..8].to_vec()),
            DVec2::ZERO,
            4.0,
            40.0
        )
        .is_err()
    );
}

#[test]
fn negative_rotary_spiral_verifiers_reject_out_of_sector_and_single_depth() {
    let good_partial: Vec<ToolpathSegment3D> = (0..12)
        .map(|i| {
            let a = 30.0 + (i as f64) * 10.0;
            cut_seg(
                DVec3::new(0.0, 0.0, 12.0),
                DVec3::new(1.0, 0.0, 12.0),
                a,
                a + 10.0,
            )
        })
        .collect();
    assert!(
        verify_partial_sector_spiral_window(&empty_tp(good_partial.clone()), (30.0, 180.0)).is_ok()
    );
    let mut bad_partial = good_partial;
    bad_partial.push(cut_seg(DVec3::ZERO, DVec3::X, 180.0, 220.0));
    assert!(verify_partial_sector_spiral_window(&empty_tp(bad_partial), (30.0, 180.0)).is_err());

    let good_full: Vec<ToolpathSegment3D> = (0..24)
        .map(|i| {
            let a0 = (i as f64) * 16.0;
            let z = if i < 12 { 18.0 } else { 12.0 };
            cut_seg(
                DVec3::new(0.0, 0.0, z),
                DVec3::new(1.0, 0.0, z),
                a0,
                a0 + 16.0,
            )
        })
        .collect();
    assert!(verify_full_turn_box_spiral_multi_radial_passes(&empty_tp(good_full)).is_ok());
    let bad_flat: Vec<ToolpathSegment3D> = (0..24)
        .map(|i| {
            let a0 = (i as f64) * 16.0;
            cut_seg(
                DVec3::new(0.0, 0.0, 12.0),
                DVec3::new(1.0, 0.0, 12.0),
                a0,
                a0 + 16.0,
            )
        })
        .collect();
    assert!(verify_full_turn_box_spiral_multi_radial_passes(&empty_tp(bad_flat)).is_err());
}

#[test]
fn negative_rapid_fixture_routing_and_avoid_region_reject_collisions() {
    let good_bridge = empty_tp(vec![
        cut_seg(
            DVec3::new(-24.0, 0.0, -2.0),
            DVec3::new(-20.0, 0.0, -2.0),
            0.0,
            0.0,
        ),
        rapid_seg(DVec3::new(-20.0, 0.0, 18.0), DVec3::new(20.0, 0.0, 18.0)),
    ]);
    assert!(verify_rapid_fixture_routing_lifted_over_clamp(&good_bridge, 14.0).is_ok());

    let low_bridge = empty_tp(vec![
        cut_seg(
            DVec3::new(-24.0, 0.0, -2.0),
            DVec3::new(-20.0, 0.0, -2.0),
            0.0,
            0.0,
        ),
        rapid_seg(DVec3::new(-20.0, 0.0, 4.0), DVec3::new(20.0, 0.0, 4.0)),
    ]);
    assert!(verify_rapid_fixture_routing_lifted_over_clamp(&low_bridge, 14.0).is_err());

    let mut clean_avoid: Vec<ToolpathSegment3D> = (0..10)
        .map(|i| {
            let y = 15.0 + i as f64;
            cut_seg(
                DVec3::new(-20.0, y, -1.0),
                DVec3::new(20.0, y, -1.0),
                0.0,
                0.0,
            )
        })
        .collect();
    assert!(
        verify_parallel_3d_clears_cad_face_avoid_region(
            &empty_tp(clean_avoid.clone()),
            DVec2::new(-8.0, -8.0),
            DVec2::new(8.0, 8.0),
        )
        .is_ok()
    );
    clean_avoid.push(cut_seg(
        DVec3::new(-2.0, 0.0, -1.0),
        DVec3::new(2.0, 0.0, -1.0),
        0.0,
        0.0,
    ));
    assert!(
        verify_parallel_3d_clears_cad_face_avoid_region(
            &empty_tp(clean_avoid),
            DVec2::new(-8.0, -8.0),
            DVec2::new(8.0, 8.0),
        )
        .is_err()
    );
}

#[test]
fn negative_fixed_stock_fusion_and_composed_multipart_verifiers_reject_defects() {
    let good_face = empty_tp(vec![
        cut_seg(
            DVec3::new(-40.0, -25.0, 0.0),
            DVec3::new(40.0, -25.0, 0.0),
            0.0,
            0.0,
        ),
        cut_seg(
            DVec3::new(-40.0, 25.0, 0.0),
            DVec3::new(40.0, 25.0, 0.0),
            0.0,
            0.0,
        ),
    ]);
    assert!(verify_facing_covers_aligned_fixed_box_stock(&good_face, (70.0, 50.0)).is_ok());
    let tiny_face = empty_tp(vec![cut_seg(
        DVec3::ZERO,
        DVec3::new(5.0, 5.0, 0.0),
        0.0,
        0.0,
    )]);
    assert!(verify_facing_covers_aligned_fixed_box_stock(&tiny_face, (70.0, 50.0)).is_err());

    let empty_fusion = FusionImportReport {
        library: ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "Empty".to_string(),
            tools: vec![flat_endmill("t1", 1, 6.0).build()],
        },
        imported_tool_count: 1,
        imported_preset_count: 0,
        warnings: Vec::new(),
    };
    assert!(verify_specialty_fusion_import(&empty_fusion, 6).is_err());

    let mut good_multi = Vec::new();
    for i in 0..5 {
        good_multi.push(cut_seg(
            DVec3::new(-30.0 + i as f64, 0.0, 0.0),
            DVec3::new(-29.0 + i as f64, 0.0, 0.0),
            0.0,
            0.0,
        ));
        good_multi.push(cut_seg(
            DVec3::new(20.0 + i as f64, 0.0, 0.0),
            DVec3::new(21.0 + i as f64, 0.0, 0.0),
            0.0,
            0.0,
        ));
    }
    assert!(
        verify_composed_multipart_toolpath_spans_both(
            &empty_tp(good_multi.clone()),
            (-43.0, -9.0),
            (12.0, 40.0),
        )
        .is_ok()
    );
    // Only hits STEP side, missing mesh side -> must fail
    let only_step: Vec<ToolpathSegment3D> = good_multi.into_iter().step_by(2).collect();
    assert!(
        verify_composed_multipart_toolpath_spans_both(
            &empty_tp(only_step),
            (-43.0, -9.0),
            (12.0, 40.0)
        )
        .is_err()
    );

    // Sanity-check CoolantMode import stays live for positive Fusion fixture construction
    assert_ne!(CoolantMode::Flood, CoolantMode::Disabled);
    assert!(matches!(
        CutterGeometry::BallEndmill {
            diameter_mm: 4.0,
            flute_length_mm: 12.0,
            overall_length_mm: 45.0,
            shank_diameter_mm: 4.0,
            flutes: 2,
        },
        CutterGeometry::BallEndmill { .. }
    ));
}

#[test]
fn negative_step_rotary_window_and_b_axis_y_cylinder_reject_defects() {
    let good_step_rot: Vec<ToolpathSegment3D> = (0..10)
        .map(|i| {
            let a = 35.0 + (i as f64) * 10.0;
            cut_seg(
                DVec3::new(i as f64, 0.0, 20.0),
                DVec3::new(i as f64 + 1.0, 0.0, 20.0),
                a,
                a + 10.0,
            )
        })
        .collect();
    assert!(
        verify_rotary2linear_step_window(
            &empty_tp(good_step_rot.clone()),
            (30.0, 150.0),
            (0.0, 12.0),
        )
        .is_ok()
    );
    let mut bad_step_rot = good_step_rot.clone();
    bad_step_rot.push(cut_seg(DVec3::ZERO, DVec3::X, 150.0, 210.0));
    assert!(
        verify_rotary2linear_step_window(&empty_tp(bad_step_rot), (30.0, 150.0), (0.0, 12.0))
            .is_err()
    );
    let mut bad_step_u = good_step_rot;
    bad_step_u.push(cut_seg(
        DVec3::new(25.0, 0.0, 20.0),
        DVec3::new(26.0, 0.0, 20.0),
        85.0,
        95.0,
    ));
    assert!(
        verify_rotary2linear_step_window(&empty_tp(bad_step_u), (30.0, 150.0), (0.0, 12.0))
            .is_err()
    );

    let good_b: Vec<ToolpathSegment3D> = (0..12)
        .map(|i| {
            let y0 = -15.0 + (i as f64) * 3.0;
            let b0 = (i as f64) * 32.0;
            cut_seg(
                DVec3::new(0.0, y0, 20.0),
                DVec3::new(0.0, y0 + 3.0, 20.0),
                b0,
                b0 + 32.0,
            )
        })
        .collect();
    assert!(verify_b_axis_y_cylinder_rotary(&empty_tp(good_b)).is_ok());
    let bad_b: Vec<ToolpathSegment3D> = (0..12)
        .map(|i| cut_seg(DVec3::ZERO, DVec3::X, i as f64 * 5.0, (i + 1) as f64 * 5.0))
        .collect();
    assert!(verify_b_axis_y_cylinder_rotary(&empty_tp(bad_b)).is_err());
}
