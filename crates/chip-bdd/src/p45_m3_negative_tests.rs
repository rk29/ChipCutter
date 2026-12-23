//! Negative assertion & closed-set parameter parsing unit tests for Milestone `p45-m3`
//! (`chip-cad`, `chip-project`, `H9`, `H11`, `M2`).

#![allow(clippy::unwrap_used)]

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::{
    EdgeId, FaceId, MeasurementResult, ModelTransform, OrientedEdgeUse, PickTarget,
    encode_binary_stl,
};
use chip_cam::{
    GeneratedToolpath, Operation, OperationKind, OperationStatus, StockConfig, ToolpathStats,
};
use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_project::{
    BackplotStockSource, BackplotToolSource, CadReloadReport, DiagnosticSeverity,
    OperationInputHash, ProjectDocument, ProjectValidationReport, ToolpathCache,
    ValidationDiagnostic,
};
use chip_tools::default_starter_tool_library;

use crate::{
    driver::{
        BackplotRunObservation, DriverBackgroundCancelOutcome, DriverBackgroundGenOutcome,
        DriverBatchExportOutcome, DriverCadPickOutcome, DriverExtendedPairMeasureOutcome,
        DriverKeepoutPlateMutationOutcome,
    },
    registry::StepError,
    steps::{
        cad::{
            build_parametric_plate_step,
            step_surfaces_extra_p45::{
                verify_featured_step_transforms, verify_high_knot_bspline_surface,
            },
            step_topology_p45::{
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
        project_coverage_p45::{
            MeshFixtureBundleObservation, verify_background_carryover_and_rest_completed,
            verify_fixture_and_asset_validation_diagnostics,
            verify_mesh_fixture_svg_bundle_roundtrip,
        },
        project_dispatch_cache_p45::{
            BackplotBindingObservation, BatchExportObservation, CachedOpSnapshot,
            KeepoutPlateMutationObservation, Pure2DReorderObservation, SelectiveRegenObservation,
            verify_background_cancel_clean, verify_background_generation_completed,
            verify_backplot_explicit_stock_and_tool_library,
            verify_backplot_machine_warnings_and_rotary_autofit, verify_batch_export_all_setups,
            verify_keepout_and_plate_mutations, verify_keepout_regenerated_affected_ops,
            verify_pure_2d_reordered_sequence, verify_selective_single_op_cache_reuse,
            verify_validation_fault_reported,
        },
        project_p44::{
            verify_all_opened_samples_generated, verify_all_opened_samples_validated_zero_errors,
        },
    },
    template::StepParam,
};

fn empty_tp(op_id: &str) -> Arc<GeneratedToolpath> {
    Arc::new(GeneratedToolpath {
        op_id: op_id.to_string(),
        events: Vec::new(),
        segments_wcs: Vec::new(),
        stats: ToolpathStats::default(),
        tab_markers_wcs: Vec::new(),
        warnings: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    })
}

#[test]
fn p45_m3_step_param_enums_reject_unknown_and_accept_canonical_tokens() {
    assert!(ChipzUnpackFault::parse("chipz-oversized-archive").is_some());
    assert!(ChipzUnpackFault::parse("chipz-missing-manifest").is_some());
    assert!(ChipzUnpackFault::parse("chipz-checksum-mismatch").is_some());
    assert!(ChipzUnpackFault::parse("chipz-external-asset").is_none());

    assert!(ChipzPackFault::parse("chipz-external-asset").is_some());
    assert!(ChipzPackFault::parse("chipz-missing-model").is_some());
    assert!(ChipzPackFault::parse("chipz-oversized-archive").is_none());

    assert!(StepSurfaceAssetKind::parse("freeform-curved-step").is_some());
    assert!(StepSurfaceAssetKind::parse("spherical-dome-step").is_some());
    assert!(StepSurfaceAssetKind::parse("multi-hole-plate-step").is_some());
    assert!(StepSurfaceAssetKind::parse("nested-transformed-step-assembly").is_some());
    assert!(StepSurfaceAssetKind::parse("stepped-holed-cylinder-step").is_some());
    assert!(StepSurfaceAssetKind::parse("high-knot-bspline-step").is_some());
    assert!(StepSurfaceAssetKind::parse("step-model").is_none());

    assert!(CadPickFilter::parse("faces-only").is_some());
    assert!(CadPickFilter::parse("edges-only").is_some());
    assert!(CadPickFilter::parse("edge-loops").is_some());
    assert!(CadPickFilter::parse("cylindrical-holes-only").is_some());
    assert!(CadPickFilter::parse("vertices-only").is_none());

    assert!(TopologyExpansionRule::parse("open-edge-chain").is_some());
    assert!(TopologyExpansionRule::parse("coplanar-faces").is_some());
    assert!(TopologyExpansionRule::parse("matching-diameter-holes").is_some());
    assert!(TopologyExpansionRule::parse("coaxial-bores").is_some());
    assert!(TopologyExpansionRule::parse("all-faces").is_none());

    assert!(ExtendedCadMeasureMetric::parse("vertex-to-vertex-distance").is_some());
    assert!(ExtendedCadMeasureMetric::parse("point-to-plane-distance").is_some());
    assert!(ExtendedCadMeasureMetric::parse("coaxial-bore-alignment").is_some());
    assert!(ExtendedCadMeasureMetric::parse("bore-diameter").is_none());

    assert!(ModelTransformAction::parse("convert-y-up-to-z-up").is_some());
    assert!(ModelTransformAction::parse("mirror-across-yz-plane").is_some());
    assert!(ModelTransformAction::parse("scale-zero").is_none());

    assert!(ProjectValidationFault::parse("missing-tool-reference").is_some());
    assert!(ProjectValidationFault::parse("zero-spindle-speed").is_some());
    assert!(ProjectValidationFault::parse("excluded-target-body").is_some());
    assert!(ProjectValidationFault::parse("rotary-op-on-3-axis-machine").is_some());
    assert!(ProjectValidationFault::parse("unknown-fault").is_none());

    assert!(StepRevisionChange::parse("removed-edge-loop").is_some());
    assert!(StepRevisionChange::parse("ambiguous-face-rematch").is_some());
}

#[test]
fn negative_curved_multi_hole_and_nested_assembly_verifiers_reject_defects() {
    let flat_step =
        build_parametric_plate_step("flat.step", [40.0, 30.0, 10.0], 0.0, &[], &[], false).unwrap();
    let flat_doc = crate::steps::common::load_step_doc("flat.step", flat_step.as_bytes()).unwrap();

    // Planar plate has no NURBS or spherical faces -> must fail curved STEP verifier.
    assert!(matches!(
        verify_curved_step_models(
            &flat_doc,
            [40.0, 30.0, 10.0],
            &flat_doc,
            [40.0, 30.0, 10.0],
            0.25
        ),
        Err(StepError::Assertion(_))
    ));

    // Solid plate with 0 inner loops -> must fail multi-hole planar openings verifier.
    assert!(matches!(
        verify_multi_hole_planar_openings(&flat_doc, &[(20.0, 15.0, 4.0)], 10.0),
        Err(StepError::Assertion(_))
    ));

    // Wrong body count / wrong AABB -> must fail nested assembly body verifier.
    let bad_aabbs = vec![
        Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)),
        Aabb3::new(DVec3::new(50.0, 0.0, 0.0), DVec3::new(60.0, 10.0, 10.0)),
    ];
    assert!(matches!(
        verify_nested_assembly_body_aabbs(&flat_doc, &bad_aabbs, 0.05),
        Err(StepError::Assertion(_))
    ));

    // Flat planar plate has no cylindrical or NURBS face -> must fail stepped cylinder & high-knot verifiers.
    assert!(matches!(
        verify_stepped_holed_cylinder_area(&flat_doc, 10.0, 471.24),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_high_knot_bspline_surface(&flat_doc, [40.0, 30.0, 10.0]),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_featured_step_transforms(
            &flat_doc,
            &flat_doc,
            &flat_doc,
            [40.0, 30.0, 10.0],
            100.0,
            [1.25, 0.85, 1.1],
            0.05
        ),
        Err(StepError::Assertion(_))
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

    // Inverted normal on FacesOnly must fail filtered 3D pick verifier.
    let mut bad_picks = BTreeMap::new();
    bad_picks.insert(
        CadPickFilter::FacesOnly,
        DriverCadPickOutcome {
            target: Some(PickTarget::Face(doc.faces[0].id)),
            hit_point_mm: Some(DVec3::ZERO),
            ray_t: Some(1.0),
            surface_normal: Some((DVec3::ZERO, DVec3::NEG_Z)),
        },
    );
    assert!(matches!(
        verify_filtered_3d_picks(&doc, &bad_picks, DVec3::Z),
        Err(StepError::Assertion(_))
    ));

    // Too-short open chain and mismatched coplanar count must fail topology expansion verifier.
    let short_chain = vec![OrientedEdgeUse {
        edge_id: EdgeId(0),
        forward: true,
    }];
    assert!(matches!(
        verify_topology_expansions(
            Some(&short_chain),
            &[FaceId(0), FaceId(1)],
            2,
            &[FaceId(2), FaceId(3)],
            2,
            &[FaceId(4)]
        ),
        Err(StepError::Assertion(_))
    ));
    let ok_chain = vec![
        OrientedEdgeUse {
            edge_id: EdgeId(0),
            forward: true,
        },
        OrientedEdgeUse {
            edge_id: EdgeId(1),
            forward: true,
        },
        OrientedEdgeUse {
            edge_id: EdgeId(2),
            forward: true,
        },
    ];
    assert!(matches!(
        verify_topology_expansions(
            Some(&ok_chain),
            &[FaceId(0)],
            2,
            &[FaceId(2), FaceId(3)],
            2,
            &[FaceId(4)]
        ),
        Err(StepError::Assertion(_))
    ));

    // Wrong distance & non-zero coaxial pitch must fail extended measurement verifiers.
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
        copy_text_v2v_mm: "wrong".to_string(),
        copy_text_p2p_mm: "wrong".to_string(),
        copy_text_coax_mm: "wrong".to_string(),
        copy_text_v2v_in: "wrong".to_string(),
    };
    assert!(matches!(
        verify_extended_pair_metric(
            &bad_meas,
            ExtendedCadMeasureMetric::VertexToVertexDistance,
            50.0,
            0.01
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_extended_pair_metric(
            &bad_meas,
            ExtendedCadMeasureMetric::PointToPlaneDistance,
            12.0,
            0.01
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_extended_pair_metric(
            &bad_meas,
            ExtendedCadMeasureMetric::CoaxialBoreAlignment,
            4.0,
            0.01
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_copyable_measurement_readout(&bad_meas),
        Err(StepError::Assertion(_))
    ));

    // Unmirrored box (X in [0..60] instead of [-60..0]) must fail mirror bounds verifier.
    assert!(matches!(
        verify_yup_and_mirrored_bounds(&doc, &doc, [60.0, 40.0, 12.0], 0.02),
        Err(StepError::Assertion(_))
    ));

    // Inverted winding mesh (negative signed volume) must fail mirrored outward orientation verifier.
    let mut inverted_doc = doc.clone();
    for t in &mut inverted_doc.render_mesh.pick_triangles {
        std::mem::swap(&mut t.v1_mm, &mut t.v2_mm);
    }
    assert!(matches!(
        verify_mirrored_outward_orientation(&inverted_doc),
        Err(StepError::Assertion(_))
    ));

    // Genuine `ModelTransform::mirror_across_yz()` MUST pass outward orientation!
    let mirrored_doc = doc.transformed(&ModelTransform::mirror_across_yz());
    assert!(verify_mirrored_outward_orientation(&mirrored_doc).is_ok());

    // Also verify STL mirror_across_yz preserves outward normals & positive signed volume!
    let stl_box = encode_binary_stl(
        "box",
        &[
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(20.0, 10.0, 0.0),
                DVec3::new(20.0, 0.0, 0.0),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(0.0, 10.0, 0.0),
                DVec3::new(20.0, 10.0, 0.0),
            ],
            [
                DVec3::new(0.0, 0.0, 5.0),
                DVec3::new(20.0, 0.0, 5.0),
                DVec3::new(20.0, 10.0, 5.0),
            ],
            [
                DVec3::new(0.0, 0.0, 5.0),
                DVec3::new(20.0, 10.0, 5.0),
                DVec3::new(0.0, 10.0, 5.0),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(20.0, 0.0, 0.0),
                DVec3::new(20.0, 0.0, 5.0),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(20.0, 0.0, 5.0),
                DVec3::new(0.0, 0.0, 5.0),
            ],
            [
                DVec3::new(0.0, 10.0, 0.0),
                DVec3::new(20.0, 10.0, 5.0),
                DVec3::new(20.0, 10.0, 0.0),
            ],
            [
                DVec3::new(0.0, 10.0, 0.0),
                DVec3::new(0.0, 10.0, 5.0),
                DVec3::new(20.0, 10.0, 5.0),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(0.0, 0.0, 5.0),
                DVec3::new(0.0, 10.0, 5.0),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(0.0, 10.0, 5.0),
                DVec3::new(0.0, 10.0, 0.0),
            ],
            [
                DVec3::new(20.0, 0.0, 0.0),
                DVec3::new(20.0, 10.0, 5.0),
                DVec3::new(20.0, 0.0, 5.0),
            ],
            [
                DVec3::new(20.0, 0.0, 0.0),
                DVec3::new(20.0, 10.0, 0.0),
                DVec3::new(20.0, 10.0, 5.0),
            ],
        ],
    );
    let stl_doc = chip_cad::load_mesh_cad_document(
        "box.stl",
        &stl_box,
        &chip_cad::MeshImportOptions::default(),
    )
    .unwrap();
    let stl_mir = stl_doc.transformed(&ModelTransform::mirror_across_yz());
    assert!(verify_mirrored_outward_orientation(&stl_mir).is_ok());

    // Empty reload reports must fail missing-loop & ambiguous-face reload warning verifier.
    let empty_report = CadReloadReport::default();
    let empty_proj = ProjectDocument::new("Empty");
    assert!(matches!(
        verify_reload_missing_loop_and_ambiguous_face_warnings(
            &empty_report,
            &empty_proj,
            &empty_report,
            &empty_proj
        ),
        Err(StepError::Assertion(_))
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

    // Missing progress snapshots must fail background generation verifier.
    let mut cache = ToolpathCache::new(16);
    let no_poll = DriverBackgroundGenOutcome {
        queued_count: 2,
        progress_snapshots: Vec::new(),
        event_logs: Vec::new(),
        elapsed_ms: 5,
        idle_at_end: true,
    };
    assert!(matches!(
        verify_background_generation_completed(&no_poll, &proj, &cache, 1, 0),
        Err(StepError::Assertion(_))
    ));

    // Stuck-generating or corrupted prior toolpath must fail background cancel verifier.
    let prior = empty_tp("prior");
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
    assert!(matches!(
        verify_background_cancel_clean(&ok_cancel, &stuck_proj, &cache, 1, 0, Some(&prior)),
        Err(StepError::Assertion(_))
    ));
    // Evicting prior cached entry must fail prior-cache preservation check.
    let empty_cache = ToolpathCache::new(16);
    assert!(matches!(
        verify_background_cancel_clean(&ok_cancel, &proj, &empty_cache, 1, 0, Some(&prior)),
        Err(StepError::Assertion(_))
    ));

    // Recomputing Op 1 (arc_reused = false) must fail selective cache reuse verifier.
    let tp0 = empty_tp("op_0");
    let tp1 = empty_tp("op_1");
    let snap0 = CachedOpSnapshot {
        op_id: "op_0".to_string(),
        hash: OperationInputHash([1; 32]),
        toolpath: Arc::clone(&tp0),
        segment_count: 10,
        cutting_distance_mm: 100.0,
    };
    let snap1 = CachedOpSnapshot {
        op_id: "op_1".to_string(),
        hash: OperationInputHash([2; 32]),
        toolpath: Arc::clone(&tp1),
        segment_count: 15,
        cutting_distance_mm: 150.0,
    };
    let mut bad_sel = SelectiveRegenObservation {
        op0_id: "op_0".to_string(),
        op1_id: "op_1".to_string(),
        dirty_ids_after_op1_edit: vec!["op_1".to_string()],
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
        op0_hash_after_keepout: Some(OperationInputHash([1; 32])), // unchanged -> must fail keepout!
        op1_hash_after_keepout: Some(OperationInputHash([3; 32])),
        op0_cache_hit_before_keepout_regen: false,
        op1_cache_hit_before_keepout_regen: false,
        op0_after_keepout: Some(snap0),
        op1_after_keepout: Some(snap1),
        op0_status_after_keepout: Some(OperationStatus::Clean),
        op1_status_after_keepout: Some(OperationStatus::Clean),
    };
    assert!(matches!(
        verify_selective_single_op_cache_reuse(&bad_sel),
        Err(StepError::Assertion(_))
    ));
    bad_sel.op0_arc_reused_after_gen2 = true;
    assert!(verify_selective_single_op_cache_reuse(&bad_sel).is_ok());
    assert!(matches!(
        verify_keepout_regenerated_affected_ops(&bad_sel),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_validation_backplot_binding_pure2d_and_h11_verifiers_reject_defects() {
    // Empty validation report must fail every single ProjectValidationFault verifier.
    let clean_report = ProjectValidationReport::default();
    for fault in [
        ProjectValidationFault::MissingToolReference,
        ProjectValidationFault::ZeroSpindleSpeed,
        ProjectValidationFault::ExcludedTargetBody,
        ProjectValidationFault::RotaryOpOn3AxisMachine,
    ] {
        assert!(matches!(
            verify_validation_fault_reported(&clean_report, fault),
            Err(StepError::Assertion(_))
        ));
    }

    // Wrong fault message must not satisfy another fault!
    let mut wrong_fault_rep = ProjectValidationReport::default();
    wrong_fault_rep.diagnostics.push(ValidationDiagnostic {
        severity: DiagnosticSeverity::Error,
        scope: "Op".to_string(),
        message: "referenced tool_id 'x' is not present in project tools".to_string(),
    });
    assert!(
        verify_validation_fault_reported(
            &wrong_fault_rep,
            ProjectValidationFault::MissingToolReference
        )
        .is_ok()
    );
    assert!(matches!(
        verify_validation_fault_reported(
            &wrong_fault_rep,
            ProjectValidationFault::ZeroSpindleSpeed
        ),
        Err(StepError::Assertion(_))
    ));

    // Auto-fit stock instead of ExplicitSpec must fail backplot binding verifier.
    let mut bad_tools = BTreeMap::new();
    bad_tools.insert(1, (BackplotToolSource::FallbackDefault, 8.0));
    let bad_run = BackplotRunObservation {
        label: "neg".to_string(),
        passed: true,
        initial_units: chip_gcode::UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 10,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::AutoFitFromToolpath,
        stock_kind: "box".to_string(),
        stock_size_mm: [80.0, 50.0, 16.0],
        stock_rotary_axis: None,
        header_tool_numbers: Vec::new(),
        header_tool_diameters_mm: BTreeMap::new(),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: None,
        header_safe_retract_z_mm: None,
        resolved_tools: bad_tools,
        resolved_tool_details: BTreeMap::new(),
        total_time_sec: 10.0,
        cutting_distance_mm: 50.0,
        rapid_distance_mm: 20.0,
        removed_volume_mm3: 100.0,
        critical_error_count: 0,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    };
    let bad_bp = BackplotBindingObservation {
        expected_box_size_mm: [80.0, 50.0, 16.0],
        expected_box_top_z_mm: 0.0,
        expected_cyl_dia_mm: 40.0,
        expected_cyl_len_mm: 80.0,
        expected_tool_dia_mm: 8.0,
        box_obs: bad_run.clone(),
        cyl_obs: bad_run.clone(),
    };
    assert!(matches!(
        verify_backplot_explicit_stock_and_tool_library(&bad_bp),
        Err(StepError::Assertion(_))
    ));

    // Missing machine limit warnings and non-cylindrical rotary stock must fail verifier.
    assert!(matches!(
        verify_backplot_machine_warnings_and_rotary_autofit(&bad_run, &bad_run),
        Err(StepError::Assertion(_))
    ));

    // Failed setup or empty G-code must fail batch export verifier.
    let bad_batch = BatchExportObservation {
        expected_setup_count: 2,
        outcome: DriverBatchExportOutcome {
            setup_count: 2,
            succeeded_setups: 1,
            failed_setups: 1,
            written_files: Vec::new(),
        },
        file_contents: vec![("s1.nc".to_string(), "G0 X0".to_string())],
    };
    assert!(matches!(
        verify_batch_export_all_setups(&bad_batch),
        Err(StepError::Assertion(_))
    ));

    // Unapplied keepout/plate mutations must fail keepout/plate verifier.
    let empty_proj = ProjectDocument::new("No Mutations");
    let bad_ko_plate = KeepoutPlateMutationObservation {
        fixture_idx: 0,
        updated_pin_protrusion_mm: 14.0,
        updated_clamp_yaw_deg: 90.0,
        removed_hardware_id: "pin_stop".to_string(),
        outcome: Some(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id: "sh_1".to_string(),
            created_shared_id: "sh_2".to_string(),
            detached_ok: false,
            pin_updated: true,
            clamp_updated: true,
            hardware_removed: true,
        }),
    };
    assert!(matches!(
        verify_keepout_and_plate_mutations(&empty_proj, 0, &bad_ko_plate),
        Err(StepError::Assertion(_))
    ));

    // Empty carryover outcome, clean validation report, and missing bundle roundtrip must fail.
    let bad_carry = DriverBackgroundGenOutcome {
        queued_count: 1,
        progress_snapshots: Vec::new(),
        event_logs: Vec::new(),
        elapsed_ms: 1,
        idle_at_end: false,
    };
    let empty_cache = ToolpathCache::new(8);
    assert!(matches!(
        verify_background_carryover_and_rest_completed(&bad_carry, &empty_proj, &empty_cache, 1),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_fixture_and_asset_validation_diagnostics(&clean_report),
        Err(StepError::Assertion(_))
    ));
    let bad_mesh_bundle = MeshFixtureBundleObservation {
        expected_model_id: "m1".to_string(),
        expected_fixture_model_id: "f1".to_string(),
        expected_svg_sketch_id: "sk1".to_string(),
        portable_rel_path: "/abs/wrong.stl".to_string(),
        placement_count_before: 0,
        roundtrip: None,
    };
    assert!(matches!(
        verify_mesh_fixture_svg_bundle_roundtrip(&bad_mesh_bundle),
        Err(StepError::MissingState(_))
    ));

    // Wrong sketch/op sequence must fail pure-2D reorder verifier.
    let starter = default_starter_tool_library();
    let proj_2d =
        ProjectDocument::new_pure_2d_sheet("2D Neg", 10.0, DisplayUnit::Millimeter, &starter.tools);
    assert!(matches!(
        proj_2d.setups[0].stock,
        StockConfig::RelativeBox { .. }
    ));
    let obs_2d = Pure2DReorderObservation {
        sheet_thickness_mm: 10.0,
        expected_sketch_ids: vec!["sk_a".to_string()],
        expected_op_ids: vec!["op_a".to_string()],
    };
    assert!(matches!(
        verify_pure_2d_reordered_sequence(&proj_2d, 0, &obs_2d),
        Err(StepError::Assertion(_))
    ));

    // H11 integrity: silently skipping even 1 of 5 opened samples must fail!
    let four_generated = vec![
        ("s1".to_string(), 2),
        ("s2".to_string(), 1),
        ("s3".to_string(), 3),
        ("s4".to_string(), 2),
    ];
    assert!(matches!(
        verify_all_opened_samples_generated(5, &four_generated),
        Err(StepError::Assertion(_))
    ));
    let four_validated = vec![
        ("s1".to_string(), ProjectValidationReport::default()),
        ("s2".to_string(), ProjectValidationReport::default()),
        ("s3".to_string(), ProjectValidationReport::default()),
        ("s4".to_string(), ProjectValidationReport::default()),
    ];
    assert!(matches!(
        verify_all_opened_samples_validated_zero_errors(5, &four_validated),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn periodic_bspline_sleeve_verifier_rejects_missing_nurbs_and_nonfinite_normals() {
    use crate::steps::cad::step_surfaces_extra_p45::{
        verify_periodic_bspline_sleeve_doc, verify_slanted_periodic_tube_doc,
    };

    let empty = chip_cad::CadDocument::empty();
    assert!(matches!(
        verify_periodic_bspline_sleeve_doc(&empty, [40.0, 24.0, 24.0]),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_slanted_periodic_tube_doc(&empty, [24.0, 24.0, 28.0]),
        Err(StepError::Assertion(_))
    ));
}
