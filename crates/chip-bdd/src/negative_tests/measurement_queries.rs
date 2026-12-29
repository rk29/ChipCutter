//! Deterministic negative-assertion unit tests for all Phase 54 (`p54-m1`–`p54-m10`) measurement,
//! inspection, quantitative simulation metrology, single-fault query rejection, and
//! `SetOperationBottomHeightWcs` Undo `Then` verifiers.
//!
//! Proves that every new and refactored quantitative & measurement verifier fails cleanly on
//! missing, defective, inverted, NaN/Inf, out-of-range, or mismatched-error-code state across:
//! - All comparison operators (`<`, `<=`, `>`, `>=`, `between`)
//! - Quantitative Simulation Metrology (`simulation_metrology_quantitative_stats.feature`)
//! - Tool B1: Interactive Simulated Stock Caliper (`interactive_stock_caliper.feature`)
//! - Tool B2: Toolpath Geometry, Kinematics, & Clearance Inspector (`toolpath_geometry_and_clearance_inspector.feature`)
//! - Tool B3: Setup Clearance & Layout Measurement (`setup_layout_clearance_measurement.feature`)
//! - Tool B4: 2D Sketch & Vector Dimension / Entity Inspector (`sketch_dimension_and_entity_inspector.feature`)
//! - Tool B5: Cutter, Taper, & Holder Profile Caliper (`cutter_and_holder_profile_caliper.feature`)
//! - Tool B6: Extended CAD Entity & Surface Topology Inspector + `SetOperationBottomHeightWcs` Undo
//!   (`extended_cad_topology_and_entity_measure.feature`)

use chip_cad::{
    CadMeasurementReport, CadModelInspectionReport, FaceTopologyDetail, MeasureSnapTarget,
    MeasurementResult, StepUnitKind,
};
use chip_cam::{
    DetectedEntryMode, HeightReference, HeightSpec, Operation, OperationKind,
    ToolpathInspectionReport, ToolpathSummaryReport, WorkOffsetSlot,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{
    CommandOutcome, FlipJigDowelReadout, ParallelsClearanceReadout, ProjectCommand,
    ProjectDocument, ProjectSession, QueryError, SetupClearanceReport, SetupInspectionReport,
    StockBorderMargins, ViseClearanceReadout,
};
use chip_sim::{
    MultiSetupSimulationMetrics, SimDiagnosticCounts, SimEngineKind, StockCaliperReport,
    SurfaceFinishReport, TabVerificationReport,
    chip_stock::{
        ActiveSimBackendInfo, RotaryUZoneSummary, RotaryUZonesReport, StockErrorReport,
        StockGrooveSectionReport, StockPointProbeReport, StockRayProbeReport,
    },
};
use chip_sketch::{
    SketchEntityInspection, SketchEntityPairDistance, SketchInspectionReport, SketchResolvedPlane,
};
use chip_tools::{AxialProfileProbe, CutterKind, CutterProfileZone, ToolProfileReport};

use crate::{
    build_default_registry,
    driver::measurement_queries_types::SimulationMetricsReport,
    gen_ctx::GenCtx,
    registry::{StepError, StepKind},
    steps::{
        measurement_layout_clearances::{
            verify_layout_clearance_oob_error, verify_setup_clearance_gt_retract,
            verify_setup_stock_exceeds_model_axis,
        },
        measurement_quant_stats::{QuantCmp, assert_quant_between, assert_quant_metric},
    },
    world::BddWorld,
};

fn invoke_then(world: &mut BddWorld, step_text: &str) -> Result<(), StepError> {
    let reg = build_default_registry();
    let resolved = reg.resolve(StepKind::Then, step_text)?;
    resolved.invoke(world)
}

fn empty_sim_metrics() -> SimulationMetricsReport {
    SimulationMetricsReport {
        setup_id: "setup_1".into(),
        setup_name: "Setup 1".into(),
        engine: SimEngineKind::default(),
        backend: ActiveSimBackendInfo::cpu(),
        stock_kind: "heightfield".into(),
        carried_over_from_setup: None,
        passed: true,
        initial_stock_volume_mm3: 1000.0,
        starting_stock_volume_mm3: 1000.0,
        remaining_stock_volume_mm3: 1000.0,
        removed_volume_mm3: 0.0,
        total_time_sec: 0.0,
        cutting_time_sec: 0.0,
        rapid_time_sec: 0.0,
        dwell_time_sec: 0.0,
        tool_change_time_sec: 0.0,
        total_distance_mm: 0.0,
        critical_error_count: 0,
        warning_count: 0,
        diagnostic_count: 0,
        issue_counts: SimDiagnosticCounts::default(),
        diagnostics: Vec::new(),
        error_report: None,
        surface_finish_report: None,
        multi_setup: None,
    }
}

pub(super) fn empty_toolpath_report() -> ToolpathInspectionReport {
    ToolpathInspectionReport {
        summary: ToolpathSummaryReport {
            op_id: "op_1".into(),
            op_name: "Op 1".into(),
            op_kind: OperationKind::Pocket2D,
            pass_count: 0,
            segment_count: 0,
            rapid_move_count: 0,
            linear_move_count: 0,
            arc_move_count: 0,
            drill_cycle_count: 0,
            plunge_move_count: 0,
            ramp_move_count: 0,
            lead_in_move_count: 0,
            cut_move_count: 0,
            finish_cut_move_count: 0,
            lead_out_move_count: 0,
            tab_ramp_move_count: 0,
            link_transition_move_count: 0,
            cutting_distance_mm: 0.0,
            rapid_distance_mm: 0.0,
            est_cutting_time_sec: 0.0,
            est_rapid_time_sec: 0.0,
            total_est_time_sec: 0.0,
            min_feed_mm_min: 1000.0,
            max_feed_mm_min: 1000.0,
            tab_marker_count: 0,
            tab_markers_wcs: Vec::new(),
            rapid_lifts_inserted: 0,
            max_lifted_z_wcs: 0.0,
            bounds_min_wcs: [0.0; 3],
            bounds_max_wcs: [0.0; 3],
            warnings: Vec::new(),
        },
        cutting_bounds_min_wcs: [0.0; 3],
        cutting_bounds_max_wcs: [0.0; 3],
        rapid_bounds_min_wcs: [0.0; 3],
        rapid_bounds_max_wcs: [0.0; 3],
        min_rapid_z_wcs: None,
        max_rapid_z_wcs: None,
        min_retract_z_wcs: None,
        rotary_angle_min_deg: None,
        rotary_angle_max_deg: None,
        rotary_angular_span_deg: 0.0,
        rotary_r_min_mm: None,
        rotary_r_max_mm: None,
        rotary_u_min_mm: None,
        rotary_u_max_mm: None,
        stock_max_outside_xy_mm: 0.0,
        stock_min_margin_xy_mm: 0.0,
        distinct_z_levels_wcs: Vec::new(),
        distinct_z_level_count: 0,
        min_stepdown_mm: None,
        max_stepdown_mm: None,
        stepdown_uniform: false,
        min_stepover_mm: None,
        max_stepover_mm: None,
        median_stepover_mm: None,
        theoretical_cusp_mm: None,
        detected_entry_modes: Vec::new(),
        helical_pitch_mm: None,
        helical_orbit_radius_mm: None,
        tab_marker_vs_ramp_center_err_mm: None,
        min_tab_bridge_z_wcs: None,
        min_tab_bridge_height_mm: None,
        min_fixture_clearance_3d_mm: None,
        min_fixture_clearance_xy_mm: None,
        min_fixture_clearance_z_mm: None,
        min_rapid_over_fixture_z_clearance_mm: None,
        min_keepout_clearance_xy_mm: None,
        min_chuck_clearance_mm: None,
        min_tailstock_clearance_mm: None,
        min_island_clearance_xy_mm: None,
        min_wall_clearance_xy_mm: None,
        min_relieved_neck_clearance_mm: None,
        climb_cutting_share_pct: 0.0,
        conventional_cutting_share_pct: 100.0,
        feed_min_mm_min: 1000.0,
        feed_median_mm_min: 1000.0,
        feed_max_mm_min: 1000.0,
        corner_slowdown_count: 0,
        drill_cycle_kinds: Vec::new(),
        max_drill_tip_breakthrough_mm: None,
        cutter_comp_left_count: 0,
        cutter_comp_right_count: 0,
        arc_xy_count: 0,
        arc_xz_count: 0,
        arc_yz_count: 0,
        vcarve_corner_ramp_angle_deg: None,
        longest_horizontal_rapid_wcs: None,
    }
}

fn empty_setup_inspection() -> SetupInspectionReport {
    SetupInspectionReport {
        setup_idx: 0,
        setup_id: "setup_1".into(),
        setup_name: "Setup 1".into(),
        wcs_slot: WorkOffsetSlot::G54,
        post_profile: "grbl".into(),
        wcs_origin_world_mm: [0.0; 3],
        wcs_x_axis: [1.0, 0.0, 0.0],
        wcs_y_axis: [0.0, 1.0, 0.0],
        wcs_z_axis: [0.0, 0.0, 1.0],
        model_aabb_min_wcs: [0.0; 3],
        model_aabb_max_wcs: [50.0, 40.0, 10.0],
        model_size_mm: [50.0, 40.0, 10.0],
        stock_kind: "box".into(),
        stock_aabb_min_wcs: [0.0; 3],
        stock_aabb_max_wcs: [50.0, 40.0, 10.0],
        stock_size_mm: [50.0, 40.0, 10.0],
        stock_cylinder_radius_mm: None,
        stock_cylinder_length_mm: None,
        clearance_z_wcs: 5.0,
        retract_z_wcs: 5.0,
        rotary: None,
        probed_pin_datum: None,
        fixture_plate_wcs_shift_xy_mm: None,
        placement_count: 0,
        enabled_fixture_count: 0,
        operation_count: 0,
        fixtures: Vec::new(),
    }
}

fn empty_setup_clearances() -> SetupClearanceReport {
    SetupClearanceReport {
        setup_idx: 0,
        setup_id: "setup_1".into(),
        setup_name: "Setup 1".into(),
        placed_instance_count: 0,
        instances: Vec::new(),
        part_pair_gaps: Vec::new(),
        min_part_to_part_gap_mm: None,
        polar_angular_spacing_deg: None,
        stock_border_margins: StockBorderMargins {
            min_x_mm: 0.0,
            max_x_mm: 0.0,
            min_y_mm: 0.0,
            max_y_mm: 0.0,
            min_z_mm: 0.0,
            max_z_mm: 0.0,
            min_xy_margin_mm: 0.0,
        },
        min_fixture_to_fixture_gap_mm: None,
        min_stock_to_fixture_gap_mm: None,
        vise_readouts: Vec::new(),
        parallels_readouts: Vec::new(),
        vblock_readouts: Vec::new(),
        clamp_readouts: Vec::new(),
        block123_readouts: Vec::new(),
        flip_jig_dowel_readouts: Vec::new(),
    }
}

fn empty_cad_inspection() -> CadModelInspectionReport {
    CadModelInspectionReport {
        source_name: "part.step".into(),
        detected_unit: StepUnitKind::Millimeter,
        detected_unit_label: "mm".into(),
        applied_unit_label: "mm".into(),
        has_3d_geometry: true,
        aabb_min_mm: [0.0; 3],
        aabb_max_mm: [10.0, 10.0, 5.0],
        size_mm: [10.0, 10.0, 5.0],
        z_range_mm: [0.0, 5.0],
        body_count: 1,
        bodies: Vec::new(),
        face_count: 1,
        planar_face_count: 1,
        cylindrical_face_count: 0,
        internal_cylindrical_face_count: 0,
        external_cylindrical_face_count: 0,
        conical_face_count: 0,
        toroidal_face_count: 0,
        freeform_face_count: 0,
        logical_coaxial_holes: Vec::new(),
        edge_count: 4,
        line_edge_count: 4,
        circle_arc_edge_count: 0,
        ellipse_arc_edge_count: 0,
        freeform_edge_count: 0,
        welded_vertex_count: 4,
        mesh_summary: None,
        all_face_normals_outward: false,
        faces_topology: None,
        topology_expansion: None,
    }
}

#[test]
fn quant_comparison_operators_and_between_reject_boundary_inverted_and_non_finite() {
    // Direct operator truth table (<, <=, >, >=)
    assert!(QuantCmp::Lt.holds(4.9, 5.0));
    assert!(!QuantCmp::Lt.holds(5.0, 5.0));
    assert!(!QuantCmp::Lt.holds(5.1, 5.0));

    assert!(QuantCmp::Le.holds(5.0, 5.0));
    assert!(!QuantCmp::Le.holds(5.0001, 5.0));

    assert!(QuantCmp::Gt.holds(5.1, 5.0));
    assert!(!QuantCmp::Gt.holds(5.0, 5.0));
    assert!(!QuantCmp::Gt.holds(4.9, 5.0));

    assert!(QuantCmp::Ge.holds(5.0, 5.0));
    assert!(!QuantCmp::Ge.holds(4.9999, 5.0));

    // NaN / Inf must always fail for every operator
    for op in [QuantCmp::Lt, QuantCmp::Le, QuantCmp::Gt, QuantCmp::Ge] {
        assert!(!op.holds(f64::NAN, 1.0));
        assert!(!op.holds(1.0, f64::NAN));
        assert!(!op.holds(f64::INFINITY, 1.0));
        assert!(!op.holds(f64::NEG_INFINITY, 1.0));
    }

    // assert_quant_metric & assert_quant_between negative checks + value_log recording
    let mut world = BddWorld::new(GenCtx::new(54));
    assert!(assert_quant_metric(&mut world, "test.gt", 1.0, QuantCmp::Gt, 1.0, "mm").is_err());
    assert!(assert_quant_metric(&mut world, "test.ge", 0.9, QuantCmp::Ge, 1.0, "mm").is_err());
    assert!(assert_quant_metric(&mut world, "test.lt", 2.0, QuantCmp::Lt, 2.0, "mm").is_err());
    assert!(assert_quant_metric(&mut world, "test.le", 2.1, QuantCmp::Le, 2.0, "mm").is_err());

    assert!(assert_quant_between(&mut world, "test.between", 0.9, 1.0, 5.0, "mm").is_err());
    assert!(assert_quant_between(&mut world, "test.between", 5.1, 1.0, 5.0, "mm").is_err());
    assert!(assert_quant_between(&mut world, "test.between", 3.0, 5.0, 1.0, "mm").is_err());
    assert!(assert_quant_between(&mut world, "test.between", f64::NAN, 1.0, 5.0, "mm").is_err());
    assert!(assert_quant_between(&mut world, "test.between", 3.0, 1.0, 5.0, "mm").is_ok());
    assert!(!world.value_log.entries().is_empty());
}

#[test]
fn neg_simulation_metrology_verifiers_reject_defective_missing_and_wrong_error() {
    let mut world = BddWorld::new(GenCtx::new(5401));
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation removed volume is > 10 mm3"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the simulation metrology query is rejected with a unsimulated-setup error"
        )
        .is_err()
    );

    let mut bad = empty_sim_metrics();
    bad.error_report = Some(StockErrorReport {
        tolerance_mm: 0.05,
        target_volume_mm3: 500.0,
        excess_volume_mm3: 500.0,
        gouge_volume_mm3: 10.0,
        total_error_volume_mm3: 510.0,
        error_volume_pct_of_target: 102.0,
        material_removal_efficiency_pct: 0.0,
        sample_count: 100,
        rms_error_mm: 0.45,
        excess_rms_mm: 0.40,
        gouge_rms_mm: 0.20,
        mean_abs_error_mm: 0.35,
        mean_signed_error_mm: 0.25,
        p95_abs_error_mm: 0.48,
        p99_abs_error_mm: 0.50,
        max_excess_mm: 0.50,
        max_excess_location_wcs: None,
        max_gouge_mm: 0.50,
        max_gouge_location_wcs: None,
        in_tolerance_surface_pct: 40.0,
        per_operation: Vec::new(),
        holding_stub_volume_mm3: Some(0.0),
        part_excess_volume_mm3: Some(500.0),
    });
    bad.surface_finish_report = Some(SurfaceFinishReport {
        analyzed_vertex_count: 10,
        min_vc_m_min: 0.0,
        median_vc_m_min: 0.0,
        p95_vc_m_min: 0.0,
        max_vc_m_min: 0.0,
        min_surface_feed_mm_min: 0.0,
        median_surface_feed_mm_min: 0.0,
        max_surface_feed_mm_min: 0.0,
        rubbing_area_pct: 0.0,
        dwell_area_pct: 0.0,
        speed_spike_area_pct: 0.0,
        median_estimated_cusp_um: 50.0,
        p95_estimated_cusp_um: 80.0,
        estimated_finish_score: 10.0,
        material_recommended_vc_range_m_min: (50.0, 200.0),
        per_operation: Vec::new(),
    });
    bad.multi_setup = Some(MultiSetupSimulationMetrics {
        setup_count: 2,
        setup_ids: vec!["setup_1".into(), "setup_2".into()],
        all_passed: false,
        total_time_sec: 0.0,
        total_cutting_time_sec: 0.0,
        total_rapid_time_sec: 0.0,
        total_tool_change_time_sec: 0.0,
        initial_stock_volume_mm3: 1000.0,
        final_remaining_volume_mm3: 1000.0,
        cumulative_removed_volume_mm3: 0.0,
        total_critical_errors: 0,
        total_warnings: 0,
        final_max_gouge_mm: Some(0.80),
        final_rms_error_mm: Some(0.45),
        final_in_tolerance_surface_pct: Some(25.0),
        final_error_report: None,
    });
    world.measurement_queries.last_sim_metrics = Some(bad);

    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation removed volume is > 10 mm3"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation remaining volume is < simulation initial volume"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation max gouge is <= 0.1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation RMS deviation is <= 0.1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation in-tolerance surface coverage is >= 80 %"
        )
        .is_err()
    );
    assert!(invoke_then(&mut world, "I expect that simulation cycle time is > 1 s").is_err());
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation median surface speed is > 5 m/min"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation center-tip rubbing area is > 1 %"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation finish score is between 50 and 100"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that cumulative removed volume is > single-setup removed volume"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that cumulative max gouge is <= 0.1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that cumulative in-tolerance surface coverage is >= 80 %"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that simulation holding stub volume is > 1 mm3"
        )
        .is_err()
    );

    world.measurement_queries.last_query_error = Some(QueryError::SetupOutOfRange {
        setup_idx: 5,
        setup_count: 1,
    });
    assert!(
        invoke_then(
            &mut world,
            "the simulation metrology query is rejected with a unsimulated-setup error"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the simulation metrology query is rejected with a out-of-range-setup-index error"
        )
        .is_ok()
    );
}

#[test]
fn neg_tool_b1_stock_caliper_verifiers_reject_defective_inverted_and_mismatched_reports() {
    let mut world = BddWorld::new(GenCtx::new(5402));

    world.measurement_queries.last_stock_caliper =
        Some(StockCaliperReport::Point(StockPointProbeReport {
            query_point_wcs: [0.0, 0.0, 0.0],
            stock_kind: "heightfield".into(),
            hit: true,
            surface_z_wcs: Some(0.0),
            bottom_z_wcs: Some(-10.0),
            initial_top_z_wcs: Some(0.0),
            remaining_thickness_mm: Some(9.8),
            cut_depth_mm: Some(0.2),
            target_z_wcs: Some(-5.0),
            target_deviation_mm: Some(4.8),
            rotary_u_mm: None,
            rotary_theta_deg: None,
            rotary_radius_mm: None,
            rotary_initial_radius_mm: None,
            rotary_target_radius_mm: None,
            rotary_target_deviation_mm: None,
        }));
    assert!(
        invoke_then(
            &mut world,
            "I expect that probed stock cut depth is between 4 and 6 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that probed stock target deviation is between -0.5 and 0.5 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that probed stock solid span count is >= 2"
        )
        .is_err()
    );

    world.measurement_queries.last_stock_caliper =
        Some(StockCaliperReport::Ray(StockRayProbeReport {
            origin_wcs: [0.0, 0.0, 20.0],
            dir_wcs: [0.0, 0.0, -1.0],
            hit: true,
            span_count: 1,
            spans: Vec::new(),
            cavities: Vec::new(),
            max_cavity_height_mm: None,
        }));
    assert!(
        invoke_then(
            &mut world,
            "I expect that probed stock solid span count is >= 2"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that probed stock undercut cavity height is between 2 and 6 mm"
        )
        .is_err()
    );

    world.measurement_queries.last_stock_caliper =
        Some(StockCaliperReport::VerifyTabs(TabVerificationReport {
            total_tabs: 2,
            intact_tabs: 0,
            failed_tabs: 2,
            passed: false,
            min_bridge_height_mm: 0.1,
            max_bridge_height_mm: 0.2,
            mean_bridge_height_mm: 0.1,
            max_kerf_bottom_clearance_mm: 4.5,
            checks: Vec::new(),
        }));
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured tab bridge height is between 1.5 and 3.5 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured adjacent kerf clearance reaches the stock bottom within 0.5 mm"
        )
        .is_err()
    );

    world.measurement_queries.last_stock_caliper = Some(StockCaliperReport::GrooveSection(
        StockGrooveSectionReport {
            start_xy_wcs: [0.0, 0.0],
            end_xy_wcs: [10.0, 0.0],
            z_ref_wcs: 0.0,
            sample_count: 10,
            min_z_wcs: -0.2,
            max_z_wcs: 0.0,
            groove_depth_mm: 0.2,
            top_width_mm: 1.0,
            bottom_width_mm: 2.0,
        },
    ));
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured groove top width is > measured groove bottom width"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured groove depth is between 2 and 4 mm"
        )
        .is_err()
    );

    world.measurement_queries.last_stock_caliper =
        Some(StockCaliperReport::RotaryUZones(RotaryUZonesReport {
            zones: vec![
                RotaryUZoneSummary {
                    u_min_mm: 0.0,
                    u_max_mm: 10.0,
                    sample_count: 10,
                    min_radius_mm: 8.0,
                    max_radius_mm: 9.0,
                    mean_radius_mm: 8.5,
                    target_sample_count: 10,
                    rms_mm: 0.0,
                    signed_bias_mm: 0.0,
                    max_gouge_mm: 0.0,
                    in_tol_pct: 100.0,
                },
                RotaryUZoneSummary {
                    u_min_mm: 10.0,
                    u_max_mm: 30.0,
                    sample_count: 20,
                    min_radius_mm: 9.0,
                    max_radius_mm: 12.0,
                    mean_radius_mm: 10.5,
                    target_sample_count: 20,
                    rms_mm: 0.0,
                    signed_bias_mm: 0.0,
                    max_gouge_mm: 0.0,
                    in_tol_pct: 100.0,
                },
            ],
            sample_count: 30,
            rms_mm: 0.0,
            signed_bias_mm: 0.0,
            max_gouge_mm: 0.0,
            in_tol_pct: 100.0,
        }));
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured rotary stub minimum radius is > measured rotary machined maximum radius"
        )
        .is_err()
    );

    world.measurement_queries.last_query_error = Some(QueryError::InvalidProbeGeometry {
        reason: "zero-length ray".into(),
    });
    assert!(
        invoke_then(
            &mut world,
            "the stock caliper query is rejected with a unsimulated-setup error"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the stock caliper query is rejected with a zero-length-ray error"
        )
        .is_ok()
    );
}

#[test]
fn neg_tool_b2_toolpath_inspector_verifiers_reject_defective_reports_and_wrong_errors() {
    let mut world = BddWorld::new(GenCtx::new(5403));

    let mut bad = empty_toolpath_report();
    bad.distinct_z_level_count = 1;
    bad.max_stepdown_mm = Some(5.5);
    bad.summary.pass_count = 0;
    bad.summary.cutting_distance_mm = 0.0;
    bad.min_fixture_clearance_3d_mm = Some(0.2);
    bad.min_keepout_clearance_xy_mm = Some(0.1);
    bad.tab_marker_vs_ramp_center_err_mm = Some(3.2);
    bad.min_tab_bridge_height_mm = Some(0.2);
    bad.climb_cutting_share_pct = 20.0;
    bad.feed_min_mm_min = 1200.0;
    bad.feed_max_mm_min = 1200.0;
    bad.corner_slowdown_count = 0;
    bad.rotary_angular_span_deg = 15.0;
    bad.min_chuck_clearance_mm = Some(-0.5);
    world.measurement_queries.last_toolpath_inspection = Some(bad);

    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath distinct Z level count is >= 2"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath maximum stepdown is <= 2 mm"
        )
        .is_err()
    );
    assert!(invoke_then(&mut world, "I expect that toolpath pass count is >= 1").is_err());
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath cutting distance is > 10 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected toolpath reports helical-ramp entry classification"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected toolpath reports open-air-entry entry classification"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath minimum fixture clearance is >= 1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath minimum keep-out clearance is >= 1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath tab marker count is >= 2"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath tab ramp center error is <= 0.5 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath minimum tab bridge Z is >= 1.5 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath climb cutting share is >= 80 %"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath minimum cutting feedrate is < toolpath maximum cutting feedrate"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath corner slowdown count is >= 1"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath rotary angular span is > 90 degrees"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that toolpath minimum chuck clearance is > 1 mm"
        )
        .is_err()
    );

    if let Some(rep) = world.measurement_queries.last_toolpath_inspection.as_mut() {
        rep.detected_entry_modes
            .push(DetectedEntryMode::HelicalRamp);
    }
    assert!(
        invoke_then(
            &mut world,
            "the inspected toolpath reports helical-ramp entry classification"
        )
        .is_ok()
    );

    world.measurement_queries.last_query_error = Some(QueryError::ToolpathNotGenerated {
        setup_id: "setup_1".into(),
        op_id: "op_1".into(),
    });
    assert!(
        invoke_then(
            &mut world,
            "the toolpath inspection query is rejected with a out-of-range-operation-index error"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the toolpath inspection query is rejected with a ungenerated-operation error"
        )
        .is_ok()
    );
}

#[test]
fn neg_tool_b3_setup_layout_clearance_verifiers_reject_defective_reports() {
    let mut world = BddWorld::new(GenCtx::new(5404));

    let mut insp = empty_setup_inspection();
    assert!(verify_setup_stock_exceeds_model_axis(&insp, 0, 4.0, 0.1).is_err());
    assert!(verify_setup_clearance_gt_retract(&insp).is_err());
    assert!(verify_layout_clearance_oob_error(None).is_err());
    assert!(
        verify_layout_clearance_oob_error(Some(&QueryError::SketchNotFound {
            sketch_id: "sk".into()
        }))
        .is_err()
    );
    assert!(
        verify_layout_clearance_oob_error(Some(&QueryError::SetupOutOfRange {
            setup_idx: 9,
            setup_count: 1
        }))
        .is_ok()
    );

    insp.clearance_z_wcs = 15.0;
    insp.retract_z_wcs = 5.0;
    insp.stock_size_mm[0] = 54.0;
    assert!(verify_setup_stock_exceeds_model_axis(&insp, 0, 4.0, 0.1).is_ok());
    assert!(verify_setup_clearance_gt_retract(&insp).is_ok());

    let mut bad_clr = empty_setup_clearances();
    bad_clr.placed_instance_count = 1;
    bad_clr.min_part_to_part_gap_mm = Some(0.5);
    bad_clr.stock_border_margins.min_xy_margin_mm = 0.2;
    bad_clr.polar_angular_spacing_deg = Some(15.0);
    bad_clr.min_fixture_to_fixture_gap_mm = Some(0.0);
    bad_clr.vise_readouts.push(ViseClearanceReadout {
        fixture_id: "vise_1".into(),
        fixture_name: "Vise".into(),
        jaw_engagement_height_mm: 0.0,
        stock_bottom_to_base_z_mm: 0.0,
        jaw_opening_mm: 50.0,
        built_in_parallels_channel_width_mm: None,
    });
    bad_clr.parallels_readouts.push(ParallelsClearanceReadout {
        fixture_id: "par_1".into(),
        fixture_name: "Parallels".into(),
        clear_channel_width_mm: 0.0,
        through_cut_clearance_mm: 0.0,
        stock_bottom_z_wcs_mm: -10.0,
        bed_z_wcs_mm: -20.0,
    });
    bad_clr.flip_jig_dowel_readouts.push(FlipJigDowelReadout {
        fixture_id: "jig_1".into(),
        fixture_name: "Flip Jig".into(),
        pin_count: 2,
        symmetry_error_mm: 2.5,
        min_dowel_to_part_clearance_mm: 0.0,
    });
    world.measurement_queries.last_setup_clearances = Some(bad_clr);

    assert!(
        invoke_then(
            &mut world,
            "I expect that layout minimum part-to-part gap is >= 3 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout minimum stock border margin is >= 2 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout placed instance count is 4"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout polar angular spacing is between 55 and 65 degrees"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout vise jaw engagement height is > 1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout parallels open channel width is > 5 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout minimum fixture-to-fixture gap is > 1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout flip-jig dowel symmetry error is <= 0.1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that layout minimum dowel-to-part clearance is > 1 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the layout clearance query is rejected with an out-of-range-setup-index error"
        )
        .is_err()
    );
}

#[test]
fn neg_tool_b4_sketch_dimension_inspector_verifiers_reject_defective_reports() {
    let mut world = BddWorld::new(GenCtx::new(5405));

    let bad_sketch = SketchInspectionReport {
        sketch_id: "sk_1".into(),
        sketch_name: "Sketch 1".into(),
        visible: true,
        has_geometry: true,
        aabb_min_xy: [0.0, 0.0],
        aabb_max_xy: [20.0, 20.0],
        size_xy: [20.0, 20.0],
        entity_count: 1,
        entities: vec![SketchEntityInspection {
            index: 0,
            id: "e_0".into(),
            name: "Bolt Circle".into(),
            kind: "bolt_circle".into(),
            sub_layer: None,
            is_construction: false,
            aabb_min_xy: [0.0, 0.0],
            aabb_max_xy: [20.0, 20.0],
            size_xy: [20.0, 20.0],
            closed: true,
            segment_count: 2,
            total_length_mm: 20.0,
            signed_area_mm2: None,
            center_xy: Some([10.0, 10.0]),
            diameter_mm: Some(2.0),
            radius_mm: Some(1.0),
            arc_radii_mm: Vec::new(),
            hole_centers_xy: vec![[5.0, 10.0], [15.0, 10.0]],
            hole_diameters_mm: vec![2.0, 2.0],
            bolt_circle_radius_mm: Some(5.0),
            text_mode: Some("outline".into()),
            text_cap_height_mm: Some(2.0),
            text_line_count: Some(1),
            text_mirror_x: Some(false),
        }],
        closed_region_count: 0,
        total_inner_island_count: 0,
        regions: Vec::new(),
        open_chain_count: 3,
        endpoint_healed_count: 0,
        has_healed_endpoints: false,
        circle_count: 0,
        sub_layers: Vec::new(),
        resolved_plane_wcs: Some(SketchResolvedPlane {
            origin_wcs: [0.0, 0.0, 0.0],
            normal_wcs: [0.0, 0.0, 1.0],
            z_wcs: 0.0,
            is_face_anchored: false,
        }),
        pair_distance: Some(SketchEntityPairDistance {
            entity_a_idx: 0,
            entity_b_idx: 1,
            entity_a_id: "e_0".into(),
            entity_b_id: "e_1".into(),
            center_a_xy: [0.0, 0.0],
            center_b_xy: [1.0, 0.0],
            center_distance_mm: 1.0,
            delta_xy_mm: [1.0, 0.0],
            min_edge_distance_mm: 0.5,
        }),
    };
    world.measurement_queries.last_sketch_inspection = Some(bad_sketch);

    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected sketch bolt-circle hole count is 6"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected sketch bolt-circle radius is between 15 and 25 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected sketch hole diameter is between 5 and 8 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected sketch text cap height is between 8 and 12 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected sketch reports open single-stroke typography"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected sketch reports mirrored text orientation"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected sketch closed region count is >= 1"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected sketch inner island count is >= 1"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected sketch open chain count is 0"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected sketch reports a resolved 3D plane anchored to the selected part face"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured sketch entity distance is between 10 and 15 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the sketch inspection query is rejected with a sketch-not-found error"
        )
        .is_err()
    );

    world.measurement_queries.last_query_error = Some(QueryError::SketchNotFound {
        sketch_id: "missing".into(),
    });
    assert!(
        invoke_then(
            &mut world,
            "the sketch inspection query is rejected with a sketch-not-found error"
        )
        .is_ok()
    );
}

#[test]
fn neg_tool_b5_cutter_profile_caliper_verifiers_reject_defective_reports_and_zones() {
    let mut world = BddWorld::new(GenCtx::new(5406));

    let bad_profile = ToolProfileReport {
        tool_id: "t_1".into(),
        tool_number: 1,
        tool_name: "Tapered Ball".into(),
        cutter_kind: CutterKind::TaperedBallEndmill,
        cutting_diameter_mm: 6.0,
        tip_diameter_mm: Some(1.0),
        upper_diameter_mm: 6.0,
        corner_radius_mm: Some(0.5),
        taper_half_angle_deg: Some(1.0),
        included_angle_deg: None,
        flute_length_mm: 20.0,
        neck_diameter_mm: Some(4.0),
        neck_length_mm: Some(8.0),
        shank_diameter_mm: 6.0,
        overall_length_mm: 60.0,
        stickout_length_mm: 35.0,
        effective_non_rubbing_reach_mm: 28.0,
        holder_start_z_mm: 35.0,
        holder_nut_diameter_mm: 16.0,
        holder_body_diameter_mm: 24.0,
        holder_steps: Vec::new(),
        probes: vec![AxialProfileProbe {
            dz_mm: 5.0,
            radius_mm: 0.5,
            diameter_mm: 1.0,
            zone: CutterProfileZone::Flute,
        }],
    };
    world.measurement_queries.last_tool_profile = Some(bad_profile);

    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected cutter tip diameter is between 2 and 4 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected cutter taper half-angle is between 4 and 8 degrees"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected cutter diameter at probed height is > 3 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected cutter axial zone at probed height is holder"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected cutter axial zone at probed height is neck"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the inspected cutter axial zone at probed height is flute"
        )
        .is_ok()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected holder step count is >= 2"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that inspected holder starting height is between 10 and 20 mm"
        )
        .is_err()
    );

    world.measurement_queries.last_query_error =
        Some(QueryError::NegativeAxialHeight { dz_mm: -3.0 });
    assert!(
        invoke_then(
            &mut world,
            "the cutter profile query is rejected with a unknown-tool-id error"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the cutter profile query is rejected with a negative-axial-height error"
        )
        .is_ok()
    );
}

#[test]
fn neg_tool_b6_cad_topology_and_set_operation_bottom_height_undo() {
    let mut world = BddWorld::new(GenCtx::new(5407));

    let mut bad_cad = empty_cad_inspection();
    bad_cad.faces_topology = Some(vec![
        FaceTopologyDetail {
            face_id: 0,
            body_id: 0,
            surface_kind: "plane".into(),
            area_mm2: 100.0,
            normal_or_axis: [0.0, 0.0, 1.0],
            aabb_min_mm: [0.0, 0.0, 5.0],
            aabb_max_mm: [10.0, 10.0, 5.0],
            outward_normal_ok: false,
            inner_loop_count: 0,
            is_periodic_surface: false,
            periodic_seam_closed: true,
        },
        FaceTopologyDetail {
            face_id: 1,
            body_id: 0,
            surface_kind: "cylinder".into(),
            area_mm2: 50.0,
            normal_or_axis: [0.0, 0.0, 1.0],
            aabb_min_mm: [0.0, 0.0, 0.0],
            aabb_max_mm: [10.0, 10.0, 5.0],
            outward_normal_ok: true,
            inner_loop_count: 0,
            is_periodic_surface: true,
            periodic_seam_closed: false,
        },
    ]);
    world.measurement_queries.last_cad_inspection = Some(bad_cad);

    assert!(
        invoke_then(
            &mut world,
            "I expect that model size X is between 20 and 30 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that model size Y is between 20 and 30 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that model size Z is between 20 and 30 mm"
        )
        .is_err()
    );
    assert!(invoke_then(&mut world, "I expect that model planar face count is >= 6").is_err());
    assert!(
        invoke_then(
            &mut world,
            "every inspected surface face reports an outward surface normal"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that top planar deck inner hole loop count is >= 1"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the curved periodic sleeve reports a closed periodic surface boundary"
        )
        .is_err()
    );

    let pt_a = MeasureSnapTarget::BRepVertex {
        pos_wcs: DVec3::new(0.0, 0.0, 0.0),
    };
    let pt_b = MeasureSnapTarget::BRepVertex {
        pos_wcs: DVec3::new(1.0, 0.0, 0.5),
    };
    world.measurement_queries.last_cad_measure = Some(CadMeasurementReport {
        target_a: pt_a,
        target_b: Some(pt_b),
        result: MeasurementResult::PointToPoint {
            p1_wcs: DVec3::ZERO,
            p2_wcs: DVec3::new(1.0, 0.0, 0.5),
            distance_3d_mm: 1.118,
            distance_xy_mm: 1.0,
            delta_wcs: DVec3::new(1.0, 0.0, 0.5),
        },
        anchor_a_wcs: [0.0, 0.0, 0.0],
        anchor_b_wcs: Some([1.0, 0.0, 0.5]),
        primary_value_mm: Some(1.118),
        distance_3d_mm: Some(1.118),
        distance_xy_mm: Some(1.0),
        delta_wcs: Some([1.0, 0.0, 0.5]),
        perpendicular_gap_mm: None,
        acute_angle_deg: None,
        supplementary_angle_deg: None,
        min_wall_thickness_mm: None,
        suggested_bottom_z_wcs: None,
        summary_mm: "bad".into(),
    });
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured vertex delta X is between 10 and 20 mm"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "I expect that measured vertex delta Z is between 5 and 10 mm"
        )
        .is_err()
    );

    world.measurement_queries.last_query_error = Some(QueryError::FaceNotFound { face_id: 999 });
    assert!(
        invoke_then(
            &mut world,
            "the CAD entity measurement query is rejected with a unknown-edge-id error"
        )
        .is_err()
    );
    assert!(
        invoke_then(
            &mut world,
            "the CAD entity measurement query is rejected with a unknown-face-id error"
        )
        .is_ok()
    );

    // SetOperationBottomHeightWcs command + atomic Undo + negative validation
    let mut doc = ProjectDocument::new("P54 Bottom Height Undo Test");
    let mut op = Operation::new("op_pkt", "Pocket 1", OperationKind::Pocket2D);
    op.heights.bottom = HeightSpec {
        reference: HeightReference::WcsOrigin,
        offset: ParamLength::from_mm(-3.0),
    };
    doc.setups[0].operations.push(op);

    let mut session = ProjectSession::new(doc);
    assert!(
        session
            .execute(ProjectCommand::SetOperationBottomHeightWcs {
                setup_idx: 0,
                op_idx: 0,
                z_wcs: f64::NAN,
            })
            .is_err()
    );
    assert!(!session.can_undo());

    let outcome = session.execute(ProjectCommand::SetOperationBottomHeightWcs {
        setup_idx: 0,
        op_idx: 0,
        z_wcs: -8.5,
    });
    assert!(matches!(
        outcome,
        Ok(CommandOutcome::OperationBottomHeightUpdated { changed: true, .. })
    ));
    assert!(
        (session.doc().setups[0].operations[0]
            .heights
            .bottom
            .offset
            .value_mm
            - (-8.5))
            .abs()
            < 1e-6
    );
    assert!(session.undo().is_some());
    assert!(
        (session.doc().setups[0].operations[0]
            .heights
            .bottom
            .offset
            .value_mm
            - (-3.0))
            .abs()
            < 1e-6
    );
}
