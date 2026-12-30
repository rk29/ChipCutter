//! Negative assertion & closed-set parameter parsing unit tests for Milestone `p45-m3`
//! (`chip-cad`, `chip-project`, `H9`, `H11`, `M2`).

#![allow(clippy::unwrap_used)]

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::{
    EdgeId, FaceId, MeasurementResult, ModelTransform, OrientedEdgeUse, PickTarget,
    encode_binary_stl,
};
use chip_cam::{GeneratedToolpath, Operation, OperationKind, OperationStatus, StockConfig};
use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_project::{
    BackplotToolSource, CadReloadReport, DiagnosticSeverity, OperationInputHash, ProjectDocument,
    ProjectValidationReport, ToolpathCache, ValidationDiagnostic,
};
use chip_tools::default_starter_tool_library;

use super::{assert_step_param_hygiene, blank_backplot_obs, empty_tp};
use crate::{
    driver::{
        DriverBackgroundCancelOutcome, DriverBackgroundGenOutcome, DriverBatchExportOutcome,
        DriverCadPickOutcome, DriverExtendedPairMeasureOutcome, DriverKeepoutPlateMutationOutcome,
    },
    registry::StepError,
    steps::{
        cad::{
            build_parametric_plate_step,
            step_surfaces_extra::{
                verify_featured_step_transforms, verify_high_knot_bspline_surface,
                verify_periodic_bspline_sleeve_doc, verify_slanted_periodic_tube_doc,
            },
            step_topology::{
                verify_copyable_measurement_readout, verify_curved_step_models,
                verify_extended_pair_metric, verify_filtered_3d_picks,
                verify_mirrored_outward_orientation, verify_multi_hole_planar_openings,
                verify_nested_assembly_body_aabbs,
                verify_reload_missing_loop_and_ambiguous_face_warnings,
                verify_stepped_holed_cylinder_area, verify_topology_expansions,
                verify_yup_and_mirrored_bounds,
            },
        },
        params::{
            CadPickFilter, ChipzPackFault, ChipzUnpackFault, ExtendedCadMeasureMetric,
            ModelTransformAction, ProjectValidationFault, StepRevisionChange, StepSurfaceAssetKind,
            TopologyExpansionRule,
        },
        project_bundles_and_imports::{
            verify_all_opened_samples_generated, verify_all_opened_samples_validated_zero_errors,
        },
        project_coverage::{
            MeshFixtureBundleObservation, verify_background_carryover_and_rest_completed,
            verify_fixture_and_asset_validation_diagnostics,
            verify_mesh_fixture_svg_bundle_roundtrip,
        },
        project_dispatch_cache::{
            BackplotBindingObservation, BatchExportObservation, CachedOpSnapshot,
            KeepoutPlateMutationObservation, Pure2DReorderObservation, SelectiveRegenObservation,
            verify_background_cancel_clean, verify_background_generation_completed,
            verify_backplot_explicit_stock_and_tool_library,
            verify_backplot_machine_warnings_and_rotary_autofit, verify_batch_export_all_setups,
            verify_keepout_and_plate_mutations, verify_keepout_regenerated_affected_ops,
            verify_pure_2d_reordered_sequence, verify_selective_single_op_cache_reuse,
            verify_validation_fault_reported,
        },
    },
    template::StepParam,
};

fn arc_tp(op_id: &str) -> Arc<GeneratedToolpath> {
    let mut tp = empty_tp();
    tp.op_id = op_id.into();
    Arc::new(tp)
}

#[test]
fn p45_m3_step_param_enums_reject_unknown_and_accept_canonical_tokens() {
    assert_step_param_hygiene::<ChipzUnpackFault>();
    assert_step_param_hygiene::<ChipzPackFault>();
    assert_step_param_hygiene::<StepSurfaceAssetKind>();
    assert_step_param_hygiene::<CadPickFilter>();
    assert_step_param_hygiene::<TopologyExpansionRule>();
    assert_step_param_hygiene::<ExtendedCadMeasureMetric>();
    assert_step_param_hygiene::<ModelTransformAction>();
    assert_step_param_hygiene::<ProjectValidationFault>();
    assert_step_param_hygiene::<StepRevisionChange>();
    assert!(ChipzUnpackFault::parse("chipz-external-asset").is_none());
    assert!(ChipzPackFault::parse("chipz-oversized-archive").is_none());
    assert!(StepSurfaceAssetKind::parse("step-model").is_none());
    assert!(CadPickFilter::parse("vertices-only").is_none());
    assert!(TopologyExpansionRule::parse("all-faces").is_none());
    assert!(ExtendedCadMeasureMetric::parse("bore-diameter").is_none());
    assert!(ModelTransformAction::parse("scale-zero").is_none());
    assert!(ProjectValidationFault::parse("unknown-fault").is_none());
}

#[test]
fn negative_curved_multi_hole_and_nested_assembly_verifiers_reject_defects() {
    let flat_step =
        build_parametric_plate_step("flat.step", [40.0, 30.0, 10.0], 0.0, &[], &[], false).unwrap();
    let flat_doc = crate::steps::common::load_step_doc("flat.step", flat_step.as_bytes()).unwrap();

    assert_step_assertion_err!(verify_curved_step_models(
        &flat_doc,
        [40.0, 30.0, 10.0],
        &flat_doc,
        [40.0, 30.0, 10.0],
        0.25
    ));
    assert_step_assertion_err!(verify_multi_hole_planar_openings(
        &flat_doc,
        &[(20.0, 15.0, 4.0)],
        10.0
    ));
    let bad_aabbs = vec![
        Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)),
        Aabb3::new(DVec3::new(50.0, 0.0, 0.0), DVec3::new(60.0, 10.0, 10.0)),
    ];
    assert_step_assertion_err!(verify_nested_assembly_body_aabbs(
        &flat_doc, &bad_aabbs, 0.05
    ));
    assert_step_assertion_err!(verify_stepped_holed_cylinder_area(&flat_doc, 10.0, 471.24));
    assert_step_assertion_err!(verify_high_knot_bspline_surface(
        &flat_doc,
        [40.0, 30.0, 10.0]
    ));
    assert_step_assertion_err!(verify_featured_step_transforms(
        &flat_doc,
        &flat_doc,
        &flat_doc,
        [40.0, 30.0, 10.0],
        100.0,
        [1.25, 0.85, 1.1],
        0.05
    ));
}

#[test]
fn negative_picking_topology_measurement_transform_and_reload_verifiers_reject_defects() {
    let step = build_parametric_plate_step(
        "pick_neg.step",
        [60.0, 40.0, 12.0],
        0.0,
        &[(20.0, 20.0, 4.0)],
        &[],
        false,
    )
    .unwrap();
    let doc = crate::steps::common::load_step_doc("pick_neg.step", step.as_bytes()).unwrap();

    let bad_picks = BTreeMap::from([(
        CadPickFilter::FacesOnly,
        DriverCadPickOutcome {
            target: Some(PickTarget::Face(doc.faces[0].id)),
            hit_point_mm: Some(DVec3::ZERO),
            ray_t: Some(1.0),
            surface_normal: Some((DVec3::ZERO, DVec3::NEG_Z)),
        },
    )]);
    assert_step_assertion_err!(verify_filtered_3d_picks(&doc, &bad_picks, DVec3::Z));

    let edge = |id| OrientedEdgeUse {
        edge_id: EdgeId(id),
        forward: true,
    };
    assert_step_assertion_err!(verify_topology_expansions(
        Some(&[edge(0)]),
        &[FaceId(0), FaceId(1)],
        2,
        &[FaceId(2), FaceId(3)],
        2,
        &[FaceId(4)]
    ));
    assert_step_assertion_err!(verify_topology_expansions(
        Some(&[edge(0), edge(1), edge(2)]),
        &[FaceId(0)],
        2,
        &[FaceId(2), FaceId(3)],
        2,
        &[FaceId(4)]
    ));

    let bad_meas = DriverExtendedPairMeasureOutcome {
        vertex_to_vertex: MeasurementResult::PointToPoint {
            p1_wcs: DVec3::ZERO,
            p2_wcs: DVec3::new(10.0, 0.0, 0.0),
            distance_3d_mm: 10.0,
            delta_wcs: DVec3::new(10.0, 0.0, 0.0),
            distance_xy_mm: 10.0,
        },
        point_to_plane: MeasurementResult::PointToPlane {
            point_wcs: DVec3::new(0.0, 0.0, 5.0),
            plane_point_wcs: DVec3::ZERO,
            plane_normal_wcs: DVec3::Z,
            signed_distance_mm: 5.0,
            abs_distance_mm: 5.0,
            delta_z_wcs: 5.0,
            projected_on_plane_wcs: DVec3::ZERO,
        },
        coaxial_bore_alignment: MeasurementResult::CylinderToCylinder {
            c1_wcs: DVec3::ZERO,
            c2_wcs: DVec3::new(2.0, 0.0, 0.0),
            diameter1_mm: 16.0,
            diameter2_mm: 8.0,
            center_distance_3d_mm: 2.0,
            center_distance_xy_mm: 2.0,
            perpendicular_pitch_mm: Some(2.0),
            delta_wcs: DVec3::new(2.0, 0.0, 0.0),
            min_wall_thickness_mm: Some(4.0),
            parallel_axes: true,
        },
        copy_text_v2v_mm: "wrong".into(),
        copy_text_p2p_mm: "wrong".into(),
        copy_text_coax_mm: "wrong".into(),
        copy_text_v2v_in: "wrong".into(),
    };
    assert_step_assertion_err!(verify_extended_pair_metric(
        &bad_meas,
        ExtendedCadMeasureMetric::VertexToVertexDistance,
        50.0,
        0.01
    ));
    assert_step_assertion_err!(verify_extended_pair_metric(
        &bad_meas,
        ExtendedCadMeasureMetric::PointToPlaneDistance,
        12.0,
        0.01
    ));
    assert_step_assertion_err!(verify_extended_pair_metric(
        &bad_meas,
        ExtendedCadMeasureMetric::CoaxialBoreAlignment,
        4.0,
        0.01
    ));
    assert_step_assertion_err!(verify_copyable_measurement_readout(&bad_meas));
    assert_step_assertion_err!(verify_yup_and_mirrored_bounds(
        &doc,
        &doc,
        [60.0, 40.0, 12.0],
        0.02
    ));

    let mut inverted_doc = doc.clone();
    for t in &mut inverted_doc.render_mesh.pick_triangles {
        std::mem::swap(&mut t.v1_mm, &mut t.v2_mm);
    }
    assert_step_assertion_err!(verify_mirrored_outward_orientation(&inverted_doc));
    assert!(
        verify_mirrored_outward_orientation(&doc.transformed(&ModelTransform::mirror_across_yz()))
            .is_ok()
    );

    let p = |x, y, z| DVec3::new(x, y, z);
    let stl_box = encode_binary_stl(
        "box",
        &[
            [p(0.0, 0.0, 0.0), p(20.0, 10.0, 0.0), p(20.0, 0.0, 0.0)],
            [p(0.0, 0.0, 0.0), p(0.0, 10.0, 0.0), p(20.0, 10.0, 0.0)],
            [p(0.0, 0.0, 5.0), p(20.0, 0.0, 5.0), p(20.0, 10.0, 5.0)],
            [p(0.0, 0.0, 5.0), p(20.0, 10.0, 5.0), p(0.0, 10.0, 5.0)],
            [p(0.0, 0.0, 0.0), p(20.0, 0.0, 0.0), p(20.0, 0.0, 5.0)],
            [p(0.0, 0.0, 0.0), p(20.0, 0.0, 5.0), p(0.0, 0.0, 5.0)],
            [p(0.0, 10.0, 0.0), p(20.0, 10.0, 5.0), p(20.0, 10.0, 0.0)],
            [p(0.0, 10.0, 0.0), p(0.0, 10.0, 5.0), p(20.0, 10.0, 5.0)],
            [p(0.0, 0.0, 0.0), p(0.0, 0.0, 5.0), p(0.0, 10.0, 5.0)],
            [p(0.0, 0.0, 0.0), p(0.0, 10.0, 5.0), p(0.0, 10.0, 0.0)],
            [p(20.0, 0.0, 0.0), p(20.0, 10.0, 5.0), p(20.0, 0.0, 5.0)],
            [p(20.0, 0.0, 0.0), p(20.0, 10.0, 0.0), p(20.0, 10.0, 5.0)],
        ],
    );
    let stl_doc = chip_cad::load_mesh_cad_document(
        "box.stl",
        &stl_box,
        &chip_cad::MeshImportOptions::default(),
    )
    .unwrap();
    assert!(
        verify_mirrored_outward_orientation(
            &stl_doc.transformed(&ModelTransform::mirror_across_yz())
        )
        .is_ok()
    );

    let empty_report = CadReloadReport::default();
    let empty_proj = ProjectDocument::new("Empty");
    assert_step_assertion_err!(verify_reload_missing_loop_and_ambiguous_face_warnings(
        &empty_report,
        &empty_proj,
        &empty_report,
        &empty_proj
    ));
}

#[test]
fn negative_background_dispatch_cancel_and_cache_reuse_verifiers_reject_defects() {
    let mut proj = ProjectDocument::new("Dispatch Neg");
    let mut op0 = Operation::new("op_0", "Face", OperationKind::Facing);
    let mut op1 = Operation::new("op_1", "Pocket", OperationKind::Pocket2D);
    op0.runtime_status = OperationStatus::Clean;
    op1.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations = vec![op0, op1];

    let mut cache = ToolpathCache::new(16);
    let no_poll = DriverBackgroundGenOutcome {
        queued_count: 2,
        progress_snapshots: Vec::new(),
        event_logs: Vec::new(),
        elapsed_ms: 5,
        idle_at_end: true,
    };
    assert_step_assertion_err!(verify_background_generation_completed(
        &no_poll, &proj, &cache, 1, 0
    ));

    let prior = arc_tp("prior");
    cache.insert("op_0", OperationInputHash([0xA5; 32]), Arc::clone(&prior));
    let mut stuck_proj = proj.clone();
    stuck_proj.setups[0].operations[0].runtime_status = OperationStatus::Generating;
    let ok_cancel = DriverBackgroundCancelOutcome {
        queued_count: 2,
        in_flight_before_cancel: 1,
        cancelled_count: 1,
        idle_after_cancel: true,
        event_logs: Vec::new(),
    };
    assert_step_assertion_err!(verify_background_cancel_clean(
        &ok_cancel,
        &stuck_proj,
        &cache,
        1,
        0,
        Some(&prior)
    ));
    assert_step_assertion_err!(verify_background_cancel_clean(
        &ok_cancel,
        &proj,
        &ToolpathCache::new(16),
        1,
        0,
        Some(&prior)
    ));

    let snap0 = CachedOpSnapshot {
        op_id: "op_0".into(),
        hash: OperationInputHash([1; 32]),
        toolpath: arc_tp("op_0"),
        segment_count: 10,
        cutting_distance_mm: 100.0,
    };
    let snap1 = CachedOpSnapshot {
        op_id: "op_1".into(),
        hash: OperationInputHash([2; 32]),
        toolpath: arc_tp("op_1"),
        segment_count: 15,
        cutting_distance_mm: 150.0,
    };
    let mut bad_sel = SelectiveRegenObservation {
        op0_id: "op_0".into(),
        op1_id: "op_1".into(),
        dirty_ids_after_op1_edit: vec!["op_1".into()],
        op0_before: snap0.clone(),
        op1_before: snap1.clone(),
        op0_hash_after_edit: OperationInputHash([1; 32]),
        op1_hash_after_edit: OperationInputHash([3; 32]),
        op0_cache_hit_after_edit: true,
        op1_cache_hit_after_edit: false,
        op0_status_after_edit: OperationStatus::Clean,
        op1_status_after_edit: OperationStatus::Dirty,
        op0_after_gen2: Some(snap0.clone()),
        op1_after_gen2: Some(CachedOpSnapshot {
            hash: OperationInputHash([3; 32]),
            segment_count: 25,
            cutting_distance_mm: 240.0,
            ..snap1.clone()
        }),
        op0_arc_reused_after_gen2: false,
        op1_arc_changed_after_gen2: true,
        op0_hash_after_keepout: Some(OperationInputHash([1; 32])),
        op1_hash_after_keepout: Some(OperationInputHash([3; 32])),
        op0_cache_hit_before_keepout_regen: false,
        op1_cache_hit_before_keepout_regen: false,
        op0_after_keepout: Some(snap0),
        op1_after_keepout: Some(snap1),
        op0_status_after_keepout: Some(OperationStatus::Clean),
        op1_status_after_keepout: Some(OperationStatus::Clean),
    };
    assert_step_assertion_err!(verify_selective_single_op_cache_reuse(&bad_sel));
    bad_sel.op0_arc_reused_after_gen2 = true;
    assert!(verify_selective_single_op_cache_reuse(&bad_sel).is_ok());
    assert_step_assertion_err!(verify_keepout_regenerated_affected_ops(&bad_sel));
}

#[test]
fn negative_validation_backplot_binding_pure2d_and_h11_verifiers_reject_defects() {
    let clean_report = ProjectValidationReport::default();
    for fault in [
        ProjectValidationFault::MissingToolReference,
        ProjectValidationFault::ZeroSpindleSpeed,
        ProjectValidationFault::ExcludedTargetBody,
        ProjectValidationFault::RotaryOpOn3AxisMachine,
    ] {
        assert_step_assertion_err!(verify_validation_fault_reported(&clean_report, fault));
    }

    let wrong_fault_rep = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "Op".into(),
            message: "referenced tool_id 'x' is not present in project tools".into(),
        }],
    };
    assert!(
        verify_validation_fault_reported(
            &wrong_fault_rep,
            ProjectValidationFault::MissingToolReference
        )
        .is_ok()
    );
    assert_step_assertion_err!(verify_validation_fault_reported(
        &wrong_fault_rep,
        ProjectValidationFault::ZeroSpindleSpeed
    ));

    let mut bad_run = blank_backplot_obs();
    bad_run.total_segments = 10;
    bad_run.section_count = 1;
    bad_run.tool_numbers_used = vec![1];
    bad_run.stock_size_mm = [80.0, 50.0, 16.0];
    bad_run
        .resolved_tools
        .insert(1, (BackplotToolSource::FallbackDefault, 8.0));
    bad_run.total_time_sec = 10.0;
    bad_run.cutting_distance_mm = 50.0;
    bad_run.rapid_distance_mm = 20.0;
    bad_run.removed_volume_mm3 = 100.0;
    let bad_bp = BackplotBindingObservation {
        expected_box_size_mm: [80.0, 50.0, 16.0],
        expected_box_top_z_mm: 0.0,
        expected_cyl_dia_mm: 40.0,
        expected_cyl_len_mm: 80.0,
        expected_tool_dia_mm: 8.0,
        box_obs: bad_run.clone(),
        cyl_obs: bad_run.clone(),
    };
    assert_step_assertion_err!(verify_backplot_explicit_stock_and_tool_library(&bad_bp));
    assert_step_assertion_err!(verify_backplot_machine_warnings_and_rotary_autofit(
        &bad_run, &bad_run
    ));

    let bad_batch = BatchExportObservation {
        expected_setup_count: 2,
        outcome: DriverBatchExportOutcome {
            setup_count: 2,
            succeeded_setups: 1,
            failed_setups: 1,
            written_files: Vec::new(),
        },
        file_contents: vec![("s1.nc".into(), "G0 X0".into())],
    };
    assert_step_assertion_err!(verify_batch_export_all_setups(&bad_batch));

    let empty_proj = ProjectDocument::new("No Mutations");
    let bad_ko_plate = KeepoutPlateMutationObservation {
        fixture_idx: 0,
        updated_pin_protrusion_mm: 14.0,
        updated_clamp_yaw_deg: 90.0,
        removed_hardware_id: "pin_stop".into(),
        outcome: Some(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id: "sh_1".into(),
            created_shared_id: "sh_2".into(),
            detached_ok: false,
            pin_updated: true,
            clamp_updated: true,
            hardware_removed: true,
        }),
    };
    assert_step_assertion_err!(verify_keepout_and_plate_mutations(
        &empty_proj,
        0,
        &bad_ko_plate
    ));

    let bad_carry = DriverBackgroundGenOutcome {
        queued_count: 1,
        progress_snapshots: Vec::new(),
        event_logs: Vec::new(),
        elapsed_ms: 1,
        idle_at_end: false,
    };
    assert_step_assertion_err!(verify_background_carryover_and_rest_completed(
        &bad_carry,
        &empty_proj,
        &ToolpathCache::new(8),
        1
    ));
    assert_step_assertion_err!(verify_fixture_and_asset_validation_diagnostics(
        &clean_report
    ));
    let bad_mesh_bundle = MeshFixtureBundleObservation {
        expected_model_id: "m1".into(),
        expected_fixture_model_id: "f1".into(),
        expected_svg_sketch_id: "sk1".into(),
        portable_rel_path: "/abs/wrong.stl".into(),
        placement_count_before: 0,
        roundtrip: None,
    };
    assert!(matches!(
        verify_mesh_fixture_svg_bundle_roundtrip(&bad_mesh_bundle),
        Err(StepError::MissingState(_))
    ));

    let starter = default_starter_tool_library();
    let proj_2d =
        ProjectDocument::new_pure_2d_sheet("2D Neg", 10.0, DisplayUnit::Millimeter, &starter.tools);
    assert!(matches!(
        proj_2d.setups[0].stock,
        StockConfig::RelativeBox { .. }
    ));
    let obs_2d = Pure2DReorderObservation {
        sheet_thickness_mm: 10.0,
        expected_sketch_ids: vec!["sk_a".into()],
        expected_op_ids: vec!["op_a".into()],
    };
    assert_step_assertion_err!(verify_pure_2d_reordered_sequence(&proj_2d, 0, &obs_2d));

    let four_generated = vec![
        ("s1".into(), 2),
        ("s2".into(), 1),
        ("s3".into(), 3),
        ("s4".into(), 2),
    ];
    assert_step_assertion_err!(verify_all_opened_samples_generated(5, &four_generated));
    let four_validated = (1..=4)
        .map(|i| (format!("s{i}"), ProjectValidationReport::default()))
        .collect::<Vec<_>>();
    assert_step_assertion_err!(verify_all_opened_samples_validated_zero_errors(
        5,
        &four_validated
    ));
}

#[test]
fn periodic_bspline_sleeve_verifier_rejects_missing_nurbs_and_nonfinite_normals() {
    let empty = chip_cad::CadDocument::empty();
    assert_step_assertion_err!(verify_periodic_bspline_sleeve_doc(
        &empty,
        [40.0, 24.0, 24.0]
    ));
    assert_step_assertion_err!(verify_slanted_periodic_tube_doc(&empty, [24.0, 24.0, 28.0]));
}
