//! Deterministic negative-assertion unit tests for Milestone `p48-m3` (`behavior/cam/`,
//! `behavior/setups/`, and `behavior/sketches/`).

use chip_cad::FaceId;
use chip_cam::{
    ArcDir, ArcPlane, ClEvent, CutterCompMode, DrillCycleKind, GeneratedToolpath,
    MachinabilityCheckKind, MachinabilityFinding, MachinabilitySeverity, MotionRole, OperationKind,
    PartSelector, ReachAnalysisResult, RotaryAxisKind, SegmentMotion3D, SetupMachinabilityReport,
    SheetNestPlacementRecord, SheetNestReport, StockTransform, ToolpathSegment3D,
};
use chip_math::{ArcPolyline2D, DVec2, DVec3, ParamLength};
use chip_project::{
    DiagnosticSeverity, ProjectMachinabilityReport, ProjectValidationReport, ValidationDiagnostic,
};
use chip_sim::{SimIssueKind, SimSeverity};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_stock::StockErrorReport;
use chip_tools::{CoolantMode, FusionImportReport, ToolLibrary};

use super::{
    assert_assertion_err, empty_tp, lin_cut, lin_rapid, make_driver_sim,
    make_op_machinability_report, make_sim_diag,
};
use crate::{
    builders::tools::flat_endmill,
    driver::{
        nesting_patterns_types::{P47RejectedRequestOutcome, P47SheetNestOutcome},
        part_placement_types::{
            P46AlignReport, P46ArrangeReport, P46PartBounds, P46SketchTransformReport,
        },
    },
    steps::{
        cam_2d::{
            verify_adaptive_both_ways_micro_lift, verify_adaptive_climb_thinned,
            verify_adaptive_conventional_nominal, verify_empty_selection_pocket_error,
            verify_finishing_plate_clearance, verify_fusion_malformed_rejected,
            verify_oversized_stepover_pocket_error, verify_rest_corner_slowdown,
        },
        cam_3d::{
            verify_advisor_single_hazard_flagged, verify_advisor_single_hazard_resolved,
            verify_angled_face_mill_toolpath, verify_auto_by_tool_bore_toolpath,
            verify_blind_slot_rejection_error, verify_compensated_trace_toolpath,
            verify_deburr_multi_pass_spring_toolpath, verify_dovetail_angle_mismatch_error,
            verify_fusion_coolant_modes, verify_fusion_zero_diameter_skipped,
            verify_incompatible_underside_deburr_error, verify_insufficient_neck_clearance_error,
            verify_keyway_entry_bore_center_toolpath, verify_margin_drill_cycle_toolpath,
            verify_modeled_face_chamfer_toolpath, verify_open_air_undercut_toolpath,
            verify_parallel_cross_pass_toolpath, verify_rotary2linear_step_window,
            verify_scallop_inside_out_toolpath, verify_single_specialty_fusion_cutter,
            verify_spiral_wear_contour_toolpath, verify_undercut_cusp_and_leadout_toolpath,
            verify_waterline_by_depth_region_conventional, verify_waterline_by_level_climb,
            verify_waterline_even_stepdowns, verify_waterline_uneven_stepdowns,
        },
        cam_boundaries::{
            verify_3axis_reach_limit_warning, verify_overhang_avoiding_drilling_skips_occluded,
            verify_overhang_bridge_default_warning, verify_prismatic_op_zero_overhang_warnings,
        },
        cam_rotary::{
            verify_box_stock_rotary_metrics, verify_fixed_lateral_offset_flowline,
            verify_polar_void_vs_volumetric_warning, verify_rotary_gen_error,
            verify_simultaneous_4axis_off_centerline, verify_stubbed_shaft_metrology,
            verify_wrap_over_360_warning,
        },
        keepout_reach::{
            verify_deep_helical_bore_three_hazards, verify_single_tool_reach_finding,
            verify_spindle_power_tier_outcome,
        },
        orientation_workholding::verify_reloaded_stock_transform,
        params::{
            AdvisorSingleHazardKind, BlindSlotRejectFault, CamRotaryGenErrorKind,
            FusionSpecialtyCutterKind, GrainRotationMode, HersheyFontChoice, MachinePowerTier,
            MarginDrillCycleKind, MultiModelAlignPlane, MultiModelArrangeFault, PartPatternFault,
            ReachLimitWarnKind, SheetNestFault, SketchFitMode, SpindleStallOutcome,
            StockValidationErrorKind, ToolReachFinding, VectorErrorFixture, VectorParseErrorKind,
        },
        setups::{
            multimodel_placement::{
                verify_aligned_single_plane, verify_linear_x_arranged_parts,
                verify_single_arrange_fault_rejected, verify_wrapped_grid_arranged_parts,
            },
            nesting_patterns::{
                verify_part_pattern_fault_rejected, verify_sheet_nest_fault_rejected,
                verify_single_grain_rotation_outcome,
            },
            verify_inverted_heights_validation_error, verify_stock_validation_error,
        },
        simulation::verify_zero_rapid_into_stock_in_results,
        sketches_group_transforms::{
            verify_layer_centered_at_origin, verify_layer_rotated, verify_layer_translated,
            verify_min_regions_regenerated, verify_single_axis_fit,
        },
        sketches_hershey_snap::{
            HersheyFontObservation, verify_single_hershey_font_open_strokes,
            verify_vector_parse_error,
        },
        sketches_vector_and_fonts::{
            verify_imported_vector_min_regions, verify_linear_hole_grid_shifted,
            verify_removed_entity_and_remaining_regions, verify_sketch_regions_and_holes,
        },
    },
    workflows::orientation_workholding::OrientedStockRequest,
};

fn rot_cut(a: DVec3, b: DVec3, a0: f64, a1: f64) -> ToolpathSegment3D {
    ToolpathSegment3D {
        start_wcs: a,
        end_wcs: b,
        start_rotary_deg: a0,
        end_rotary_deg: a1,
        motion: SegmentMotion3D::Linear {
            feed_mm_min: 500.0,
            role: MotionRole::Cut,
        },
    }
}

fn make_setup_report(findings: Vec<MachinabilityFinding>) -> SetupMachinabilityReport {
    let sev = findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(MachinabilitySeverity::Ok);
    let mut op_rep = make_op_machinability_report(sev, findings);
    op_rep.op_kind = OperationKind::Pocket2D;
    let mut proj_rep = ProjectMachinabilityReport {
        project_name: "Test Project".into(),
        machine_id: "test_machine".into(),
        machine_name: "Test Machine".into(),
        material_id: "test_material".into(),
        material_name: "Test Material".into(),
        severity: MachinabilitySeverity::Ok,
        critical_count: 0,
        warning_count: 0,
        info_count: 0,
        setups: vec![SetupMachinabilityReport {
            setup_id: "setup_1".into(),
            setup_name: "Setup 1".into(),
            severity: MachinabilitySeverity::Ok,
            critical_count: 0,
            warning_count: 0,
            info_count: 0,
            operations: vec![op_rep],
        }],
    };
    proj_rep.recompute_counts();
    proj_rep.setups.remove(0)
}

// ── 1. Sketches Negative Tests ───────────────────────────────────────────────────────────────────

#[test]
fn neg_p48_m3_sketches_hershey_vector_and_transforms_reject_defects() {
    let closed_obs = HersheyFontObservation {
        font: HersheyFontChoice::SimplexSans,
        cap_height_mm: 8.0,
        strokes: vec![ArcPolyline2D::circle(DVec2::ZERO, 4.0)],
        region_count: 1,
    };
    assert_assertion_err(
        verify_single_hershey_font_open_strokes(&closed_obs, 8.0),
        "Hershey region_count=1",
    );
    assert_assertion_err(
        verify_vector_parse_error(
            VectorParseErrorKind::SvgParseError,
            VectorErrorFixture::MalformedSvgFile,
            None,
        ),
        "missing SVG parse error",
    );
    assert_assertion_err(
        verify_vector_parse_error(
            VectorParseErrorKind::SvgParseError,
            VectorErrorFixture::MalformedDxfFile,
            Some("dxf parse failed"),
        ),
        "mismatched SVG error kind",
    );

    let mut sk = SketchLayer::new("sk1", "Test", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "hole_keep".into(),
        name: "Hole".into(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(6.0),
        ),
    });
    assert_assertion_err(
        verify_sketch_regions_and_holes(&sk, 2, 4),
        "wrong region/hole counts",
    );
    assert_assertion_err(
        verify_removed_entity_and_remaining_regions(&sk, "hole_keep", 1),
        "removed entity present",
    );
    let before = vec![DVec2::ZERO, DVec2::X, DVec2::Y, DVec2::ONE];
    assert_assertion_err(
        verify_linear_hole_grid_shifted(&before, &before, 10.0, 5.0),
        "unshifted hole grid",
    );
    assert_assertion_err(
        verify_imported_vector_min_regions("SVG", 0, 2),
        "too few imported regions",
    );

    let pre = P46SketchTransformReport {
        sketch_id: "sk1".into(),
        entity_count: 2,
        region_count: 1,
        bbox_min_mm: [0.0, 0.0],
        bbox_max_mm: [20.0, 10.0],
        entity_centers: vec![[10.0, 5.0]],
        circle_radii: vec![3.0],
    };
    assert_assertion_err(
        verify_min_regions_regenerated(
            &P46SketchTransformReport {
                region_count: 0,
                ..pre.clone()
            },
            1,
        ),
        "zero regions",
    );
    assert_assertion_err(
        verify_single_axis_fit(&pre, SketchFitMode::FitWidth, 50.0, 2.0),
        "width mismatch",
    );
    assert_assertion_err(
        verify_layer_translated(&pre, &pre, 12.0, -4.0),
        "untranslated",
    );
    assert_assertion_err(verify_layer_centered_at_origin(&pre, &pre), "off-origin");
    assert_assertion_err(verify_layer_rotated(&pre, &pre, 90.0), "unrotated");
}

// ── 2. Setups Negative Tests ─────────────────────────────────────────────────────────────────────

#[test]
fn neg_p48_m3_setups_validation_arrange_pattern_and_nesting_reject_defects() {
    let empty_val = ProjectValidationReport::default();
    assert_assertion_err(
        verify_inverted_heights_validation_error(&empty_val),
        "missing inverted height",
    );
    assert_assertion_err(
        verify_stock_validation_error(&empty_val, StockValidationErrorKind::StockSmallerThanPart),
        "missing stock-smaller",
    );
    assert_assertion_err(
        verify_stock_validation_error(&empty_val, StockValidationErrorKind::SameSetupCarryover),
        "missing same-setup carryover",
    );
    let wrong_val = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "Setup".into(),
            message: "unrelated warning".into(),
        }],
    };
    assert_assertion_err(
        verify_stock_validation_error(&wrong_val, StockValidationErrorKind::NonPositiveStockBounds),
        "wrong error text",
    );

    let p_a = P46PartBounds {
        part_key: "part_a".into(),
        model_id: "part_a".into(),
        min_mm: [0.0; 3],
        max_mm: [20.0, 20.0, 10.0],
        translate_mm: [0.0; 3],
        rotate_deg: [0.0; 3],
    };
    let p_b = P46PartBounds {
        part_key: "part_b".into(),
        model_id: "part_b".into(),
        min_mm: [5.0, 0.0, 4.0],
        max_mm: [25.0, 20.0, 24.0],
        translate_mm: [5.0, 0.0, 4.0],
        rotate_deg: [0.0; 3],
    };
    let overlapping = P46ArrangeReport {
        row_count: 1,
        stock_bottom_z: 0.0,
        parts: vec![p_a.clone(), p_b.clone()],
    };
    assert_assertion_err(
        verify_linear_x_arranged_parts(&overlapping, 5.0),
        "overlapping linear-x",
    );
    assert_assertion_err(
        verify_wrapped_grid_arranged_parts(&overlapping, 5.0),
        "overlapping wrapped-grid",
    );
    assert_assertion_err(
        verify_aligned_single_plane(
            &[p_a.clone(), p_b.clone()],
            &P46AlignReport {
                parts: vec![p_a.clone(), p_b],
            },
            MultiModelAlignPlane::Bottom,
        ),
        "misaligned bottom",
    );
    assert_assertion_err(
        verify_single_arrange_fault_rejected(
            Some("unrelated failure"),
            MultiModelArrangeFault::NegativeSpacing,
            std::slice::from_ref(&p_a),
            std::slice::from_ref(&p_a),
        ),
        "unrelated arrange fault",
    );

    let bad_rej = P47RejectedRequestOutcome {
        rejected: true,
        error_message: "generic unrelated failure".into(),
        placements_unchanged: true,
    };
    assert_assertion_err(
        verify_part_pattern_fault_rejected(&bad_rej, PartPatternFault::NonPositiveCount),
        "mismatched pattern fault",
    );
    assert_assertion_err(
        verify_sheet_nest_fault_rejected(&bad_rej, SheetNestFault::NonPositiveSheetWidth),
        "mismatched sheet nest fault",
    );

    let bad_grain = P47SheetNestOutcome {
        report: SheetNestReport {
            setup_id: "setup_1".into(),
            sheet_width_mm: 200.0,
            sheet_height_mm: 150.0,
            border_margin_mm: 6.0,
            effective_spacing_mm: 6.0,
            requested_count: 1,
            placed_count: 1,
            utilization_pct: 20.0,
            placed_instances: vec![SheetNestPlacementRecord {
                part_key: "m1#inst_1".into(),
                source_part: PartSelector::whole_model("m1"),
                instance_id: "inst_1".into(),
                translate_xy_mm: [10.0, 10.0],
                rotate_z_deg: 37.0,
                mirror_x: false,
                bounds_min_xy_mm: [10.0, 10.0],
                bounds_max_xy_mm: [40.0, 30.0],
                area_mm2: 600.0,
            }],
            unplaced_overflow: Vec::new(),
            used_bounds_xy_mm: Some([[10.0, 10.0], [40.0, 30.0]]),
            stock_synced: true,
            shared_tab_pairs: Vec::new(),
        },
        placements: Vec::new(),
        stock_box_dims_mm: Some([200.0, 150.0, 12.0]),
        placed_2d_aabbs: Vec::new(),
        min_inter_part_clearance_mm: None,
        all_within_border_margin: true,
    };
    assert_assertion_err(
        verify_single_grain_rotation_outcome(GrainRotationMode::Locked, 0.0, &bad_grain),
        "Locked grain rotated",
    );

    let stk_req = OrientedStockRequest {
        part_size_xyz_mm: [40.0, 30.0, 12.0],
        tilt_rx_deg: 8.0,
        tilt_ry_deg: 0.0,
        yaw_rz_deg: 15.0,
        translate_mm: [1.0, -1.0, 1.0],
        stock_margin_xy_mm: 12.0,
        stock_margin_top_mm: 6.0,
        stock_margin_bottom_mm: 6.0,
    };
    assert_assertion_err(
        verify_reloaded_stock_transform(&stk_req, StockTransform::default()),
        "drifted stock transform",
    );

    let bad_sim = make_driver_sim(vec![make_sim_diag(
        SimIssueKind::RapidIntoStock,
        SimSeverity::CriticalError,
        "op_1",
    )]);
    assert_assertion_err(
        verify_zero_rapid_into_stock_in_results(&[bad_sim], "multi-setup"),
        "non-zero RapidIntoStock",
    );
}

// ── 3. CAM 2D, Waterline, & Deburr/Undercut Negative Tests ───────────────────────────────────────

#[test]
fn neg_p48_m3_cam_2d_waterline_and_deburr_reject_defects() {
    let flat_feed_tp = GeneratedToolpath {
        segments_wcs: vec![lin_cut(DVec3::ZERO, DVec3::new(10.0, 0.0, -5.0), 800.0)],
        ..empty_tp()
    };
    assert_assertion_err(
        verify_rest_corner_slowdown(&flat_feed_tp),
        "no corner slowdown",
    );
    assert_assertion_err(
        verify_finishing_plate_clearance(&flat_feed_tp, -4.0),
        "finishing encroached plate",
    );

    let e = empty_tp();
    assert_assertion_err(
        verify_adaptive_climb_thinned(&e, 1000.0),
        "empty adaptive climb",
    );
    assert_assertion_err(
        verify_adaptive_conventional_nominal(&e, 1000.0),
        "empty adaptive conv",
    );
    assert_assertion_err(
        verify_adaptive_both_ways_micro_lift(&e, -3.0, 0.25, 5.0),
        "empty adaptive both-ways",
    );
    assert_assertion_err(
        verify_empty_selection_pocket_error(&[]),
        "missing empty-selection error",
    );
    assert_assertion_err(
        verify_oversized_stepover_pocket_error(&[]),
        "missing oversized-stepover error",
    );
    let ok_import = Ok(FusionImportReport {
        library: ToolLibrary::default(),
        imported_tool_count: 1,
        imported_preset_count: 0,
        warnings: Vec::new(),
    });
    assert_assertion_err(
        verify_fusion_malformed_rejected(&ok_import),
        "malformed Fusion succeeded",
    );

    let empty_val = ProjectValidationReport::default();
    assert_assertion_err(
        verify_incompatible_underside_deburr_error(&empty_val),
        "missing underside deburr error",
    );
    assert_assertion_err(
        verify_dovetail_angle_mismatch_error(&empty_val),
        "missing dovetail angle error",
    );
    assert_assertion_err(
        verify_insufficient_neck_clearance_error(&empty_val),
        "missing neck clearance error",
    );

    assert_assertion_err(
        verify_waterline_even_stepdowns(&e, 0.0, -8.0, 2.5, 4),
        "empty waterline even",
    );
    assert_assertion_err(
        verify_waterline_uneven_stepdowns(&e, 0.0, 2.5, 0.5, 4),
        "empty waterline uneven",
    );
    assert_assertion_err(
        verify_waterline_by_level_climb(&e, 15.0),
        "empty waterline by-level",
    );
    assert_assertion_err(
        verify_waterline_by_depth_region_conventional(&e, 15.0),
        "empty waterline by-depth",
    );
}

// ── 4. Overhang, Reach, & Advisor Negative Tests ─────────────────────────────────────────────────

#[test]
fn neg_p48_m3_overhang_reach_and_advisor_reject_defects() {
    let e = empty_tp();
    assert_assertion_err(
        verify_3axis_reach_limit_warning(&e, ReachLimitWarnKind::Shank),
        "missing shank reach",
    );
    assert_assertion_err(
        verify_3axis_reach_limit_warning(&e, ReachLimitWarnKind::Holder),
        "missing holder reach",
    );
    assert_assertion_err(
        verify_overhang_bridge_default_warning(&e, OperationKind::Pocket2D),
        "missing pocket overhang",
    );
    assert_assertion_err(
        verify_overhang_avoiding_drilling_skips_occluded(&e),
        "missing occluded-hole skip",
    );
    let mut bad_prism = empty_tp();
    bad_prism
        .warnings
        .push("Detected overhanging roof above pocket".into());
    assert_assertion_err(
        verify_prismatic_op_zero_overhang_warnings(&bad_prism),
        "false overhang warning",
    );

    let empty_reach = ReachAnalysisResult::default();
    assert_assertion_err(
        verify_single_tool_reach_finding(
            &empty_reach,
            ToolReachFinding::TightCornerWarning,
            Some(FaceId(1)),
            Some(1.5),
            None,
        ),
        "missing tight-corner warning",
    );
    assert_assertion_err(
        verify_single_tool_reach_finding(
            &empty_reach,
            ToolReachFinding::FluteLengthWarning,
            None,
            None,
            Some(25.0),
        ),
        "missing flute-length warning",
    );

    let ok_op = make_op_machinability_report(MachinabilitySeverity::Ok, Vec::new());
    assert_assertion_err(
        verify_spindle_power_tier_outcome(
            &ok_op,
            MachinePowerTier::LowerPowerMachine,
            SpindleStallOutcome::FlagsCriticalStall,
        ),
        "missing spindle stall",
    );
    assert_assertion_err(
        verify_deep_helical_bore_three_hazards(&ok_op),
        "missing three deep helical hazards",
    );

    let empty_setup = make_setup_report(Vec::new());
    for hazard in [
        AdvisorSingleHazardKind::ToolDeflectionSnap,
        AdvisorSingleHazardKind::ThinChipRubbing,
        AdvisorSingleHazardKind::ChiploadOverload,
        AdvisorSingleHazardKind::SlowOpenAirPlunge,
        AdvisorSingleHazardKind::PresetMaterialMismatch,
    ] {
        assert_assertion_err(
            verify_advisor_single_hazard_flagged(&empty_setup, hazard),
            "missing single advisor hazard",
        );
    }
    let unresolved = make_setup_report(vec![MachinabilityFinding {
        kind: MachinabilityCheckKind::ChiploadOverload,
        severity: MachinabilitySeverity::Critical,
        title: "Chipload overload".into(),
        detail: "exceeds limit".into(),
        suggested_fix: None,
    }]);
    assert_assertion_err(
        verify_advisor_single_hazard_resolved(
            &unresolved,
            AdvisorSingleHazardKind::ChiploadOverload,
        ),
        "unresolved ChiploadOverload",
    );
}

// ── 5. Rotary & Box-Stock Metrology Negative Tests ───────────────────────────────────────────────

#[test]
fn neg_p48_m3_rotary_and_metrology_reject_defects() {
    let centerline_tp = GeneratedToolpath {
        segments_wcs: vec![rot_cut(
            DVec3::new(0.0, 0.0, 20.0),
            DVec3::new(10.0, 0.0, 20.0),
            0.0,
            90.0,
        )],
        ..empty_tp()
    };
    assert_assertion_err(
        verify_simultaneous_4axis_off_centerline(
            &centerline_tp,
            RotaryAxisKind::XAxis,
            DVec3::ZERO,
        ),
        "stayed on centerline",
    );
    assert_assertion_err(
        verify_fixed_lateral_offset_flowline(&centerline_tp, 0.0, 4.0),
        "missed +4 mm offset",
    );
    assert_assertion_err(
        verify_rotary_gen_error(
            &[("op".into(), "unrelated error".into())],
            CamRotaryGenErrorKind::RequiresSimultaneous4AxisSetup,
        ),
        "wrong rotary gen error",
    );
    assert_assertion_err(
        verify_wrap_over_360_warning(&empty_tp()),
        "missing 360-deg wrap warning",
    );
    assert_assertion_err(
        verify_box_stock_rotary_metrics("Spiral", &empty_tp(), 20.0, 2.0, 1.5),
        "empty box-stock rotary",
    );
    assert_assertion_err(
        verify_polar_void_vs_volumetric_warning(false, true, false),
        "missing polar void warning",
    );
    assert_assertion_err(
        verify_polar_void_vs_volumetric_warning(true, true, true),
        "unexpected volumetric polar void",
    );

    let bad_metrology = StockErrorReport {
        tolerance_mm: 0.1,
        target_volume_mm3: 10_000.0,
        excess_volume_mm3: 500.0,
        gouge_volume_mm3: 0.0,
        total_error_volume_mm3: 500.0,
        error_volume_pct_of_target: 5.0,
        material_removal_efficiency_pct: 95.0,
        sample_count: 100,
        rms_error_mm: 0.05,
        excess_rms_mm: 0.05,
        gouge_rms_mm: 0.0,
        mean_abs_error_mm: 0.02,
        mean_signed_error_mm: 0.02,
        p95_abs_error_mm: 0.08,
        p99_abs_error_mm: 0.09,
        max_excess_mm: 0.10,
        max_gouge_mm: 0.0,
        max_excess_location_wcs: None,
        max_gouge_location_wcs: None,
        in_tolerance_surface_pct: 99.0,
        per_operation: Vec::new(),
        holding_stub_volume_mm3: None,
        part_excess_volume_mm3: None,
    };
    assert_assertion_err(
        verify_stubbed_shaft_metrology(Some(&bad_metrology), Some(&bad_metrology)),
        "missing stub metrics",
    );

    let out_of_u = GeneratedToolpath {
        segments_wcs: vec![rot_cut(
            DVec3::new(35.0, 0.0, 20.0),
            DVec3::new(36.0, 0.0, 20.0),
            60.0,
            90.0,
        )],
        ..empty_tp()
    };
    assert_assertion_err(
        verify_rotary2linear_step_window(&out_of_u, (30.0, 150.0), (0.0, 12.0)),
        "outside axial U bounds",
    );
}

// ── 6. Batch 4B Extended Strategies & Fusion Specialty Cutters Negative Tests ────────────────────

#[test]
fn neg_p48_m3_extended_strategies_and_specialty_fusion_reject_defects() {
    let e = empty_tp();
    assert_assertion_err(
        verify_parallel_cross_pass_toolpath(&e, 0.0),
        "empty parallel cross-pass",
    );
    assert_assertion_err(
        verify_scallop_inside_out_toolpath(&e),
        "empty scallop inside-out",
    );
    assert_assertion_err(
        verify_keyway_entry_bore_center_toolpath(&e, DVec2::ZERO),
        "empty keyway",
    );
    assert_assertion_err(
        verify_open_air_undercut_toolpath("side-groove", &e, 20.0),
        "empty side-groove",
    );
    assert_assertion_err(
        verify_angled_face_mill_toolpath(&e),
        "empty angled face-mill",
    );
    for cycle in [
        MarginDrillCycleKind::SpotDrillWithDwell,
        MarginDrillCycleKind::SimpleDrill,
        MarginDrillCycleKind::DecreasingPeck,
    ] {
        assert_assertion_err(
            verify_margin_drill_cycle_toolpath(&e, cycle),
            "missing drill cycle event",
        );
    }
    let bad_spot = GeneratedToolpath {
        events: vec![ClEvent::DrillCycle {
            kind: DrillCycleKind::Spot,
            bottom_wcs: DVec3::new(0.0, 0.0, -1.5),
            r_plane_z_wcs: 2.0,
            clear_z_wcs: 5.0,
            peck_q_mm: 0.0,
            decreasing_factor: None,
            min_peck_mm: 0.0,
            chip_break_retract_mm: 0.0,
            dwell_sec: 0.0,
            feed_mm_min: 200.0,
        }],
        ..empty_tp()
    };
    assert_assertion_err(
        verify_margin_drill_cycle_toolpath(&bad_spot, MarginDrillCycleKind::SpotDrillWithDwell),
        "zero dwell",
    );
    assert_assertion_err(
        verify_auto_by_tool_bore_toolpath(&e),
        "empty auto-by-tool bore",
    );
    assert_assertion_err(
        verify_modeled_face_chamfer_toolpath(&e),
        "empty modeled-face chamfer",
    );
    assert_assertion_err(
        verify_compensated_trace_toolpath(&e),
        "empty compensated trace",
    );
    let no_spiral_contour = GeneratedToolpath {
        events: vec![ClEvent::CutterComp {
            mode: CutterCompMode::WearLeft,
        }],
        segments_wcs: vec![ToolpathSegment3D {
            start_wcs: DVec3::new(0.0, 0.0, -2.0),
            end_wcs: DVec3::new(10.0, 0.0, -2.0),
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
            motion: SegmentMotion3D::Arc {
                plane: ArcPlane::XY,
                center_wcs: DVec3::new(5.0, 0.0, -2.0),
                dir: ArcDir::CCW,
                radius_mm: 5.0,
                signed_sweep_rad: std::f64::consts::PI,
                feed_mm_min: 600.0,
                role: MotionRole::Cut,
            },
        }],
        ..empty_tp()
    };
    assert_assertion_err(
        verify_spiral_wear_contour_toolpath(&no_spiral_contour),
        "no spiral Z descent",
    );
    assert_assertion_err(
        verify_deburr_multi_pass_spring_toolpath(&e, 2),
        "empty multi-pass deburr",
    );
    let mut bad_u3d = empty_tp();
    bad_u3d
        .segments_wcs
        .push(lin_rapid(DVec3::ZERO, DVec3::new(0.0, 0.0, 10.0)));
    assert_assertion_err(
        verify_undercut_cusp_and_leadout_toolpath(&bad_u3d, 2.0),
        "undercut missing Z levels",
    );

    assert_assertion_err(
        verify_blind_slot_rejection_error(
            &[("op".into(), "unrelated error".into())],
            BlindSlotRejectFault::MissingEntryBore,
        ),
        "wrong error for blind slot",
    );
    assert_assertion_err(
        verify_blind_slot_rejection_error(
            &[("op".into(), "entry bore required".into())],
            BlindSlotRejectFault::NeckReachExceeded,
        ),
        "mismatched blind slot fault",
    );

    let mut lib = ToolLibrary::default();
    lib.tools.push(
        flat_endmill("t1", 1, 8.0)
            .coolant(CoolantMode::Flood)
            .build(),
    );
    let report = FusionImportReport {
        library: lib,
        imported_tool_count: 1,
        imported_preset_count: 0,
        warnings: Vec::new(),
    };
    assert_assertion_err(
        verify_single_specialty_fusion_cutter(&report, FusionSpecialtyCutterKind::Lollipop, 8.0),
        "flat != Lollipop",
    );
    assert_assertion_err(
        verify_fusion_coolant_modes(&report),
        "missing Disabled coolant",
    );
    assert_assertion_err(
        verify_fusion_zero_diameter_skipped(&report),
        "non-zero count",
    );
}
