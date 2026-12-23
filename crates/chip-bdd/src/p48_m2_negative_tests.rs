//! Deterministic negative-assertion unit tests for Milestone `p48-m2` (`behavior/cad/`,
//! `behavior/simulation/`, `behavior/post/`, and `behavior/project/`).
//!
//! Every new or tightened `Then` verifier introduced in `p48-m2` is proven to return
//! `Err(StepError::Assertion(_))` when given violated, inverted, or missing domain state.

use std::collections::BTreeMap;

use chip_cad::{
    BodyId, CadDocument, CadError, FaceId, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind,
    SurfaceKind, TriangleMeshBody, load_model_bytes_cad_doc,
};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_gui::panels::simulation::{SimStockDisplayMode, ViewportStockHeatmapLegend};
use chip_machines::builtin_machine_definitions;
use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_post::{PostOutputFile, resolve_post_profile};
use chip_project::{
    BackplotStockSource, CadReloadReport, DiagnosticSeverity, ProjectDocument,
    ProjectValidationReport, ValidationDiagnostic,
};
use chip_sim::SimResolution;
use chip_stock::SimStockColorMode;

use crate::{
    driver::{
        BackplotParseDiagObs, BackplotRunObservation, DriverCadPickOutcome,
        DriverKeepoutPlateMutationOutcome, DriverSimResult, DriverTimelineScrubReport,
        DriverTimelineScrubSample,
    },
    registry::StepError,
    steps::{
        cad::{
            mesh_edge_cases_p45::{
                verify_mesh_import_error_class, verify_single_stl_format_and_bounds,
            },
            step_surfaces_extra_p45::{
                build_periodic_bspline_sleeve_step, verify_periodic_bspline_sleeve_doc,
                verify_single_featured_step_transform,
            },
            step_topology_p45::{
                verify_reload_warning_change, verify_single_3d_pick,
                verify_single_curved_step_model, verify_single_model_transform_action,
                verify_single_topology_expansion,
            },
        },
        params::{
            BackplotDialectFeature, BackplotStockShape, CadPickFilter, CurvedStepKind,
            FeaturedStepTransformKind, MachineLimitViolation, MeshImportErrorClass,
            ModelTransformAction, ReloadWarningChange, ShapedCutterProfile, SimResolutionTier,
            TimelineScrubPoint, TopologyExpansionRule, ViewportHeatmapMode,
        },
        post::{
            verify_machine_limit_violation_report, verify_post_emits_coolant_and_canned_cycles,
            verify_post_emits_cutter_comp_and_vertical_arcs,
            verify_post_emits_line_numbers_and_path_blending,
            verify_reimported_machine_profile_matches, verify_reimported_post_profile_matches,
        },
        project_dispatch_cache_p45::{
            BackplotBindingObservation, KeepoutPlateMutationObservation,
            verify_backplot_machine_warnings, verify_backplot_rotary_autofit,
            verify_backplot_single_stock_binding, verify_detached_shared_keepout_unlinked,
            verify_fixture_plate_hardware_mutations, verify_keepout_promote_and_detach,
            verify_op_links_promoted_shared_keepout, verify_op_restores_local_keepout_selections,
            verify_plate_clamp_yaw, verify_plate_datum_pin_protrusion,
            verify_plate_stop_pin_absent, verify_promoted_shared_keepout_present,
        },
        simulation::{
            backplot_extended::{
                verify_cylindrical_rotary_headers, verify_fusion_inch_headers,
                verify_incremental_g91_positioning, verify_single_backplot_dialect_feature,
                verify_single_backplot_parse_diagnostic,
            },
            gpu_and_scrub::{
                verify_gpu_single_shaped_cutter_parity, verify_single_resolution_tier,
                verify_single_timeline_scrub_point,
            },
            standalone_backplot::{
                BackplotSingleGuiSyncObservation, PendingBackplotProgram,
                verify_backplot_single_dialect_program, verify_backplot_single_gui_cutter_sync,
                verify_backplot_single_gui_line_highlight,
                verify_backplot_single_parse_reject_kind,
            },
            state::ViewportHeatmapObservation,
            surface_finish::verify_single_viewport_heatmap_mode,
        },
    },
};

fn blank_backplot_obs() -> BackplotRunObservation {
    BackplotRunObservation {
        label: "neg_test".to_string(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 0,
        section_count: 0,
        tool_numbers_used: Vec::new(),
        stock_source: BackplotStockSource::AutoFitFromToolpath,
        stock_kind: "box".to_string(),
        stock_size_mm: [0.0, 0.0, 0.0],
        stock_rotary_axis: None,
        header_tool_numbers: Vec::new(),
        header_tool_diameters_mm: BTreeMap::new(),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: None,
        header_safe_retract_z_mm: None,
        resolved_tools: BTreeMap::new(),
        resolved_tool_details: BTreeMap::new(),
        total_time_sec: 0.0,
        cutting_distance_mm: 0.0,
        rapid_distance_mm: 0.0,
        removed_volume_mm3: 0.0,
        critical_error_count: 0,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    }
}

fn blank_driver_sim(
    backend_is_gpu: bool,
    initial_mm3: f64,
    remaining_mm3: f64,
    removed_mm3: f64,
) -> DriverSimResult {
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "tri_dexel".to_string(),
        initial_stock_volume_mm3: initial_mm3,
        starting_stock_volume_mm3: initial_mm3,
        remaining_stock_volume_mm3: remaining_mm3,
        removed_volume_mm3: removed_mm3,
        total_time_sec: 10.0,
        critical_error_count: 0,
        warning_count: 0,
        diagnostics: Vec::new(),
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu,
        exported_stock_stl_bytes: None,
    }
}

fn sample_post_file(content: &str) -> PostOutputFile {
    PostOutputFile {
        filename: "test.nc".to_string(),
        content: content.to_string(),
        line_count: content.lines().count(),
        max_line_chars: 32,
        tool_numbers: vec![1],
        operation_names: vec!["Op 1".to_string()],
        est_time_sec: 5.0,
        warnings: Vec::new(),
    }
}

fn synthetic_mesh_doc(format: MeshFormat, size: [f64; 3]) -> CadDocument {
    let [sx, sy, sz] = size;
    let aabb = Aabb3::new(DVec3::ZERO, DVec3::new(sx, sy, sz));
    let body = TriangleMeshBody {
        id: BodyId(1),
        name: "box".to_string(),
        format,
        detected_unit: Some(MeshUnitKind::Millimeter),
        applied_unit: MeshUnitKind::Millimeter,
        vertices_mm: vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(sx, 0.0, 0.0),
            DVec3::new(sx, sy, sz),
        ],
        triangles: vec![MeshTriangle {
            indices: [0, 1, 2],
            normal: DVec3::Z,
            aabb,
        }],
        aabb_mm: aabb,
        diagnostics: MeshDiagnostics {
            raw_triangle_count: 1,
            valid_triangle_count: 1,
            welded_vertex_count: 3,
            degenerate_triangles_removed: 0,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: sx * sy * sz,
        },
    };
    let mut doc = CadDocument::empty();
    doc.meshes.push(body);
    doc
}

// ── 1. behavior/post/ negative assertions ────────────────────────────────────────────────────────

#[test]
fn negative_post_control_group_verifiers_reject_missing_codes() {
    let empty_file = sample_post_file("G90 G21\nG0 Z10\nM30\n");
    assert!(matches!(
        verify_post_emits_cutter_comp_and_vertical_arcs(std::slice::from_ref(&empty_file)),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_post_emits_coolant_and_canned_cycles(std::slice::from_ref(&empty_file)),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_post_emits_line_numbers_and_path_blending(&[empty_file]),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_post_reimported_profile_verifiers_reject_builtin_and_drift() {
    let Some(mut machine) = builtin_machine_definitions().into_iter().next() else {
        panic!("expected at least one built-in machine definition");
    };
    machine.is_builtin = false;
    let mut bad_machine = machine.clone();
    bad_machine.is_builtin = true;
    assert!(matches!(
        verify_reimported_machine_profile_matches(&machine, &bad_machine),
        Err(StepError::Assertion(_))
    ));
    bad_machine.is_builtin = false;
    bad_machine.spindle.max_rpm += 500.0;
    assert!(matches!(
        verify_reimported_machine_profile_matches(&machine, &bad_machine),
        Err(StepError::Assertion(_))
    ));

    let mut post = match resolve_post_profile("grbl", None) {
        Ok(p) => p,
        Err(e) => panic!("builtin grbl post profile missing: {e}"),
    };
    post.is_builtin = false;
    let mut bad_post = post.clone();
    bad_post.is_builtin = true;
    assert!(matches!(
        verify_reimported_post_profile_matches(&post, &bad_post),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_post_machine_limit_violation_rejects_clean_and_mismatched_reports() {
    let clean_report = ProjectValidationReport {
        diagnostics: Vec::new(),
    };
    for v in [
        MachineLimitViolation::SpindleRpmExceedsMax,
        MachineLimitViolation::FeedrateExceedsMax,
        MachineLimitViolation::RotaryOpOn3AxisMachine,
        MachineLimitViolation::ZeroRotaryClearance,
    ] {
        assert!(matches!(
            verify_machine_limit_violation_report(&clean_report, v),
            Err(StepError::Assertion(_))
        ));
    }

    let spindle_only = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "setup:s1/op:op1".to_string(),
            message: "spindle speed exceeds machine limit".to_string(),
        }],
    };
    assert!(
        verify_machine_limit_violation_report(
            &spindle_only,
            MachineLimitViolation::SpindleRpmExceedsMax
        )
        .is_ok()
    );
    assert!(matches!(
        verify_machine_limit_violation_report(
            &spindle_only,
            MachineLimitViolation::FeedrateExceedsMax
        ),
        Err(StepError::Assertion(_))
    ));
}

// ── 2. behavior/project/ negative assertions ─────────────────────────────────────────────────────

#[test]
fn negative_project_backplot_single_stock_and_machine_limit_verifiers() {
    let empty_obs = BackplotBindingObservation {
        expected_box_size_mm: [100.0, 80.0, 20.0],
        expected_box_top_z_mm: 0.0,
        expected_cyl_dia_mm: 40.0,
        expected_cyl_len_mm: 80.0,
        expected_tool_dia_mm: 6.0,
        box_obs: blank_backplot_obs(),
        cyl_obs: blank_backplot_obs(),
    };
    assert!(matches!(
        verify_backplot_single_stock_binding(&empty_obs, BackplotStockShape::ExplicitBox),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_backplot_single_stock_binding(&empty_obs, BackplotStockShape::ExplicitCylinder),
        Err(StepError::Assertion(_))
    ));

    let clean_run = blank_backplot_obs();
    assert!(matches!(
        verify_backplot_machine_warnings(&clean_run),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_backplot_rotary_autofit(&clean_run),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_project_keepout_and_fixture_plate_mutation_verifiers() {
    let project = ProjectDocument::new("neg_proj");
    let empty_obs = KeepoutPlateMutationObservation {
        fixture_idx: 0,
        updated_pin_protrusion_mm: 12.0,
        updated_clamp_yaw_deg: 45.0,
        removed_hardware_id: "hw1".to_string(),
        outcome: Some(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id: String::new(),
            created_shared_id: String::new(),
            detached_ok: false,
            pin_updated: false,
            clamp_updated: false,
            hardware_removed: false,
        }),
    };
    assert!(matches!(
        verify_keepout_promote_and_detach(&project, 0, &empty_obs),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_fixture_plate_hardware_mutations(&project, 0, &empty_obs),
        Err(StepError::Assertion(_))
    ));
    // Single-action current-state atomic verifiers for promoted keep-out, detach, and plate hardware:
    assert!(matches!(
        verify_promoted_shared_keepout_present(&project, &empty_obs),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_op_restores_local_keepout_selections(&project, 0, &empty_obs),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_plate_datum_pin_protrusion(&project, 0, &empty_obs),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_plate_clamp_yaw(&project, 0, &empty_obs),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_plate_stop_pin_absent(&project, 0, &empty_obs),
        Err(StepError::Assertion(_))
    ));

    // Verify op-link and unlink verifiers fail when violated:
    let mut linked_proj = ProjectDocument::new("linked_proj");
    let mut op = chip_cam::Operation::new("op1", "Face", chip_cam::OperationKind::Facing);
    op.avoid.shared_region_ids.push("sh_1".to_string());
    linked_proj.setups[0].operations.push(op);
    let mut linked_obs = empty_obs.clone();
    linked_obs.outcome = Some(DriverKeepoutPlateMutationOutcome {
        promoted_shared_id: "sh_1".to_string(),
        ..Default::default()
    });
    assert!(verify_op_links_promoted_shared_keepout(&linked_proj, 0, &linked_obs).is_ok());
    assert!(matches!(
        verify_detached_shared_keepout_unlinked(&linked_proj, 0, &linked_obs),
        Err(StepError::Assertion(_))
    ));
    linked_proj.setups[0].operations[0]
        .avoid
        .shared_region_ids
        .clear();
    assert!(matches!(
        verify_op_links_promoted_shared_keepout(&linked_proj, 0, &linked_obs),
        Err(StepError::Assertion(_))
    ));
    assert!(verify_detached_shared_keepout_unlinked(&linked_proj, 0, &linked_obs).is_ok());
}

// ── 3. behavior/cad/ negative assertions ─────────────────────────────────────────────────────────

#[test]
fn negative_cad_mesh_import_error_class_and_stl_format_verifiers() {
    for class in [
        MeshImportErrorClass::MeshParseError,
        MeshImportErrorClass::UnsafeArchivePath,
        MeshImportErrorClass::EmptyInput,
        MeshImportErrorClass::UnsupportedMeshFormat,
    ] {
        assert!(matches!(
            verify_mesh_import_error_class(class, None),
            Err(StepError::Assertion(_))
        ));
    }
    let parse_err = CadError::MeshParse {
        format: "STL",
        detail: "bad header".to_string(),
    };
    assert!(matches!(
        verify_mesh_import_error_class(MeshImportErrorClass::UnsafeArchivePath, Some(&parse_err)),
        Err(StepError::Assertion(_))
    ));
    assert!(
        verify_mesh_import_error_class(MeshImportErrorClass::MeshParseError, Some(&parse_err))
            .is_ok()
    );

    let doc = synthetic_mesh_doc(MeshFormat::StlAscii, [10.0, 10.0, 5.0]);
    assert!(matches!(
        verify_single_stl_format_and_bounds(
            &doc,
            MeshFormat::StlBinary,
            [10.0, 10.0, 5.0],
            0.5,
            "wrong_fmt"
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_stl_format_and_bounds(
            &doc,
            MeshFormat::StlAscii,
            [25.0, 10.0, 5.0],
            0.5,
            "wrong_bounds"
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_cad_periodic_bspline_sleeve_rejects_inverted_normals_and_open_seam() {
    let step = build_periodic_bspline_sleeve_step(40.0, 14.0);
    let doc = match load_model_bytes_cad_doc("periodic_sleeve.step", step.as_bytes(), None) {
        Ok(d) => d,
        Err(e) => panic!("failed to import periodic sleeve fixture: {e}"),
    };
    let expected = [40.0, 28.0, 28.0];
    assert!(
        verify_periodic_bspline_sleeve_doc(&doc, expected).is_ok(),
        "valid periodic B-spline sleeve must pass"
    );

    // 1. Invert every pick triangle winding -> negative signed volume + inward radial normals MUST fail!
    let mut inverted = doc.clone();
    for tri in &mut inverted.render_mesh.pick_triangles {
        std::mem::swap(&mut tri.v1_mm, &mut tri.v2_mm);
    }
    assert!(matches!(
        verify_periodic_bspline_sleeve_doc(&inverted, expected),
        Err(StepError::Assertion(_))
    ));

    // 2. Delete one triangle from the lateral OtherNurbs face -> open interior seam MUST fail!
    let mut holed = doc.clone();
    let Some(lateral_id) = holed
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::OtherNurbs))
        .map(|f| f.id)
    else {
        panic!("periodic sleeve missing lateral OtherNurbs face");
    };
    let Some(remove_pos) = holed
        .render_mesh
        .pick_triangles
        .iter()
        .position(|t| t.face_id == lateral_id)
    else {
        panic!("lateral OtherNurbs face missing pick triangles");
    };
    holed.render_mesh.pick_triangles.remove(remove_pos);
    assert!(matches!(
        verify_periodic_bspline_sleeve_doc(&holed, expected),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_cad_topology_single_target_verifiers_reject_empty_and_mismatched_state() {
    let empty_doc = CadDocument::empty();

    assert!(matches!(
        verify_single_curved_step_model(
            CurvedStepKind::FreeformCurvedStep,
            &empty_doc,
            [40.0, 30.0, 10.0],
            0.5
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_curved_step_model(
            CurvedStepKind::SphericalDomeStep,
            &empty_doc,
            [40.0, 40.0, 20.0],
            0.5
        ),
        Err(StepError::Assertion(_))
    ));

    let empty_pick = DriverCadPickOutcome {
        target: None,
        hit_point_mm: None,
        surface_normal: None,
        ray_t: None,
    };
    assert!(matches!(
        verify_single_3d_pick(&empty_doc, CadPickFilter::FacesOnly, &empty_pick, DVec3::Z),
        Err(StepError::Assertion(_))
    ));

    assert!(matches!(
        verify_single_topology_expansion(TopologyExpansionRule::OpenEdgeChain, Some(&[]), &[], 2),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_topology_expansion(
            TopologyExpansionRule::CoplanarFaces,
            None,
            &[FaceId(1)],
            2
        ),
        Err(StepError::Assertion(_))
    ));

    assert!(matches!(
        verify_single_model_transform_action(
            ModelTransformAction::ConvertYUpToZUp,
            &empty_doc,
            [40.0, 20.0, 30.0],
            0.5
        ),
        Err(StepError::Assertion(_))
    ));

    assert!(matches!(
        verify_single_featured_step_transform(
            FeaturedStepTransformKind::FitAxisScale,
            &empty_doc,
            [40.0, 30.0, 12.0],
            80.0,
            [1.2, 1.0, 1.0],
            0.5
        ),
        Err(StepError::Assertion(_))
    ));

    let empty_report = CadReloadReport {
        model_id: "m1".to_string(),
        new_sha256: "deadbeef".to_string(),
        setup_wcs_warnings: Vec::new(),
        operation_outcomes: Vec::new(),
        rebound_dirty_count: 0,
        needs_repick_count: 0,
    };
    let proj = ProjectDocument::new("reload_neg");
    assert!(matches!(
        verify_reload_warning_change(ReloadWarningChange::RemovedEdgeLoop, &empty_report, &proj),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_reload_warning_change(
            ReloadWarningChange::AmbiguousFaceRematch,
            &empty_report,
            &proj
        ),
        Err(StepError::Assertion(_))
    ));
}

// ── 4. behavior/simulation/ negative assertions ──────────────────────────────────────────────────

#[test]
fn negative_simulation_single_backplot_dialect_and_parse_diagnostic_verifiers() {
    let mut obs = blank_backplot_obs();
    obs.total_segments = 2;
    assert!(matches!(
        verify_single_backplot_dialect_feature(
            &obs,
            BackplotDialectFeature::VerticalPlaneArcs,
            None,
            &[],
            0
        ),
        Err(StepError::Assertion(_))
    ));

    obs.passed = true;
    obs.parse_diagnostics = vec![BackplotParseDiagObs {
        line: 2,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::SyntaxError,
        code: None,
        message: "unexpected token".to_string(),
        raw_line: "G0 X10 @".to_string(),
    }];
    assert!(matches!(
        verify_single_backplot_parse_diagnostic(
            &obs,
            2,
            ParseDiagnosticKind::SyntaxError,
            ParseSeverity::Error
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_backplot_parse_diagnostic(
            &obs,
            2,
            ParseDiagnosticKind::SyntaxError,
            ParseSeverity::Warning
        ),
        Err(StepError::Assertion(_))
    ));

    let mut g91_obs = blank_backplot_obs();
    g91_obs.cutting_distance_mm = 10.0;
    assert!(matches!(
        verify_incremental_g91_positioning(&g91_obs, 30.0, 1.0),
        Err(StepError::Assertion(_))
    ));

    assert!(matches!(
        verify_fusion_inch_headers(&blank_backplot_obs(), [100.0, 50.0, 20.0], &[(1, 6.35)]),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_cylindrical_rotary_headers(&blank_backplot_obs(), 40.0, 80.0),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_simulation_standalone_backplot_single_target_verifiers() {
    let prog = PendingBackplotProgram {
        label: "inch".to_string(),
        gcode_text: String::new(),
        expected_units: Some(UnitsFallback::Inches),
        expected_rotary_axis: None,
    };
    assert!(matches!(
        verify_backplot_single_dialect_program(&prog, &blank_backplot_obs()),
        Err(StepError::Assertion(_))
    ));

    assert!(matches!(
        verify_backplot_single_parse_reject_kind(
            &blank_backplot_obs(),
            ParseDiagnosticKind::UnsupportedCode,
            &[2]
        ),
        Err(StepError::Assertion(_))
    ));

    let mut bad_gui = BackplotSingleGuiSyncObservation {
        expected_line: 8,
        active_line: Some(8),
        cutter_tip_wcs: Some(DVec3::new(32.0, 12.0, -4.0)),
        expected_tip_wcs: DVec3::new(32.0, 12.0, -4.0),
        preview_highlighted_line: true,
        project_unmutated: false,
    };
    assert!(matches!(
        verify_backplot_single_gui_cutter_sync(&bad_gui),
        Err(StepError::Assertion(_))
    ));
    bad_gui.project_unmutated = true;
    bad_gui.cutter_tip_wcs = Some(DVec3::ZERO);
    assert!(matches!(
        verify_backplot_single_gui_cutter_sync(&bad_gui),
        Err(StepError::Assertion(_))
    ));
    bad_gui.active_line = Some(7);
    assert!(matches!(
        verify_backplot_single_gui_line_highlight(&bad_gui),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn negative_simulation_gpu_shaped_cutter_resolution_tier_scrub_and_heatmap_verifiers() {
    let cpu = blank_driver_sim(false, 10_000.0, 9_500.0, 500.0);
    let gpu_fallback = blank_driver_sim(false, 10_000.0, 9_500.0, 500.0);
    let gpu_zero_removal = blank_driver_sim(true, 10_000.0, 10_000.0, 0.0);
    let gpu_ok = blank_driver_sim(true, 10_000.0, 9_500.0, 500.0);

    assert!(matches!(
        verify_gpu_single_shaped_cutter_parity(&cpu, &gpu_ok, 0, ShapedCutterProfile::BallNose),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_gpu_single_shaped_cutter_parity(&cpu, &gpu_fallback, 1, ShapedCutterProfile::VBit),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_gpu_single_shaped_cutter_parity(
            &cpu,
            &gpu_zero_removal,
            1,
            ShapedCutterProfile::DovetailCutter
        ),
        Err(StepError::Assertion(_))
    ));

    let mut bad_tier = blank_driver_sim(false, 10_000.0, 9_500.0, 500.0);
    bad_tier.critical_error_count = 1;
    assert!(matches!(
        verify_single_resolution_tier(&[], SimResolutionTier::Fast),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_resolution_tier(
            &[(SimResolution::Fine, bad_tier)],
            SimResolutionTier::Standard
        ),
        Err(StepError::Assertion(_))
    ));

    let bad_scrub = DriverTimelineScrubReport {
        total_time_sec: 10.0,
        initial_volume_mm3: 10_000.0,
        final_volume_mm3: 9_000.0,
        samples: vec![
            DriverTimelineScrubSample {
                label: "midpoint".to_string(),
                time_sec: 5.0,
                remaining_volume_mm3: 10_500.0,
                global_seg_idx: 1,
                op_id: "op1".to_string(),
                tip_pos_wcs: DVec3::ZERO,
            },
            DriverTimelineScrubSample {
                label: "end".to_string(),
                time_sec: 10.0,
                remaining_volume_mm3: 9_999.0,
                global_seg_idx: 2,
                op_id: "op1".to_string(),
                tip_pos_wcs: DVec3::ZERO,
            },
        ],
        crash_diagnostic: None,
        crash_sample: None,
    };
    assert!(matches!(
        verify_single_timeline_scrub_point(&bad_scrub, TimelineScrubPoint::Midpoint),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_timeline_scrub_point(&bad_scrub, TimelineScrubPoint::End),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_timeline_scrub_point(&bad_scrub, TimelineScrubPoint::CrashTimestamp),
        Err(StepError::Assertion(_))
    ));

    let make_obs = |x: f32| ViewportHeatmapObservation {
        requested_mode: SimStockDisplayMode::ErrorHeatmap,
        active_mode: SimStockDisplayMode::ErrorHeatmap,
        legend: Some(ViewportStockHeatmapLegend {
            mode: SimStockDisplayMode::ErrorHeatmap,
            title: "Error Deviation Heatmap",
            unit_label: "mm",
            low_label: "0".to_string(),
            mid_label: "0.05".to_string(),
            high_label: "0.1".to_string(),
            summary_line: "RMS 0.02 mm".to_string(),
            color_mode: SimStockColorMode::ErrorHeatmap {
                tolerance_mm: 0.05,
                max_scale_mm: 0.1,
            },
        }),
        painted_rect: Some(egui::Rect::from_min_size(
            egui::pos2(x, 10.0),
            egui::vec2(200.0, 28.0),
        )),
        rendered_texts: vec!["Error Deviation Heatmap".to_string()],
        has_stock_visual: true,
        has_surface_finish_report: false,
        analyzed_vertex_count: 0,
    };
    assert!(
        verify_single_viewport_heatmap_mode(
            &[make_obs(10.0), make_obs(10.5)],
            DisplayUnit::Millimeter,
            ViewportHeatmapMode::Error
        )
        .is_ok()
    );
    assert!(matches!(
        verify_single_viewport_heatmap_mode(
            &[make_obs(10.0), make_obs(14.0)],
            DisplayUnit::Millimeter,
            ViewportHeatmapMode::Error
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_single_viewport_heatmap_mode(
            &[make_obs(10.0), make_obs(10.0)],
            DisplayUnit::Millimeter,
            ViewportHeatmapMode::CuttingSpeed
        ),
        Err(StepError::Assertion(_))
    ));
}
