//! Deterministic negative-assertion unit tests for Milestone `p48-m2` (`behavior/cad/`,
//! `behavior/simulation/`, `behavior/post/`, and `behavior/project/`).

use chip_cad::{
    BodyId, CadDocument, CadError, FaceId, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind,
    SurfaceKind, TriangleMeshBody, load_model_bytes_cad_doc,
};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_gui::panels::simulation::{SimStockDisplayMode, ViewportStockHeatmapLegend};
use chip_machines::builtin_machine_definitions;
use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_post::resolve_post_profile;
use chip_project::{
    CadReloadReport, DiagnosticSeverity, ProjectDocument, ProjectValidationReport,
    ValidationDiagnostic,
};
use chip_sim::SimResolution;
use chip_stock::SimStockColorMode;

use super::{blank_backplot_obs, make_driver_sim, make_post_file};
use crate::{
    driver::{
        BackplotParseDiagObs, DriverCadPickOutcome, DriverKeepoutPlateMutationOutcome,
        DriverSimResult, DriverTimelineScrubReport, DriverTimelineScrubSample,
    },
    steps::{
        cad::{
            mesh_edge_cases::{
                verify_mesh_import_error_class, verify_single_stl_format_and_bounds,
            },
            step_surfaces_extra::{
                build_periodic_bspline_sleeve_step, verify_periodic_bspline_sleeve_doc,
                verify_single_featured_step_transform,
            },
            step_topology::{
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
        project_dispatch_cache::{
            BackplotBindingObservation, KeepoutPlateMutationObservation,
            verify_backplot_machine_warnings, verify_backplot_rotary_autofit,
            verify_backplot_single_stock_binding, verify_detached_shared_keepout_unlinked,
            verify_fixture_plate_hardware_mutations, verify_keepout_promote_and_detach,
            verify_op_links_promoted_shared_keepout, verify_op_restores_local_keepout_selections,
            verify_plate_clamp_yaw, verify_plate_datum_pin_protrusion,
            verify_plate_stop_pin_absent, verify_promoted_shared_keepout_present,
        },
        simulation::{
            backplot_dialects_and_faults::{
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

fn blank_driver_sim(
    backend_is_gpu: bool,
    initial_mm3: f64,
    remaining_mm3: f64,
    removed_mm3: f64,
) -> DriverSimResult {
    DriverSimResult {
        stock_kind: "tri_dexel".into(),
        initial_stock_volume_mm3: initial_mm3,
        starting_stock_volume_mm3: initial_mm3,
        remaining_stock_volume_mm3: remaining_mm3,
        removed_volume_mm3: removed_mm3,
        total_time_sec: 10.0,
        backend_is_gpu,
        ..make_driver_sim(Vec::new())
    }
}

fn synthetic_mesh_doc(format: MeshFormat, size: [f64; 3]) -> CadDocument {
    let [sx, sy, sz] = size;
    let aabb = Aabb3::new(DVec3::ZERO, DVec3::new(sx, sy, sz));
    let mut doc = CadDocument::empty();
    doc.meshes.push(TriangleMeshBody {
        id: BodyId(1),
        name: "box".into(),
        format,
        detected_unit: Some(MeshUnitKind::Millimeter),
        applied_unit: MeshUnitKind::Millimeter,
        vertices_mm: vec![
            DVec3::ZERO,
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
    });
    doc
}

// ── 1. behavior/post/ negative assertions ────────────────────────────────────────────────────────

#[test]
fn negative_post_control_group_verifiers_reject_missing_codes() {
    let empty_file = make_post_file("test.nc", "G90 G21\nG0 Z10\nM30\n");
    assert_step_assertion_err!(verify_post_emits_cutter_comp_and_vertical_arcs(
        std::slice::from_ref(&empty_file)
    ));
    assert_step_assertion_err!(verify_post_emits_coolant_and_canned_cycles(
        std::slice::from_ref(&empty_file)
    ));
    assert_step_assertion_err!(verify_post_emits_line_numbers_and_path_blending(&[
        empty_file
    ]));
}

#[test]
fn negative_post_reimported_profile_verifiers_reject_builtin_and_drift() {
    let Some(mut machine) = builtin_machine_definitions().into_iter().next() else {
        panic!("expected at least one built-in machine definition");
    };
    machine.is_builtin = false;
    assert_rejects_mutations!(
        assertion: machine,
        |m| verify_reimported_machine_profile_matches(&machine, m),
        [|m| m.is_builtin = true, |m| m.spindle.max_rpm += 500.0]
    );

    let mut post = match resolve_post_profile("grbl", None) {
        Ok(p) => p,
        Err(e) => panic!("builtin grbl post profile missing: {e}"),
    };
    post.is_builtin = false;
    assert_rejects_mutations!(
        assertion_fields: post,
        |p| verify_reimported_post_profile_matches(&post, p),
        [is_builtin = true]
    );
}

#[test]
fn negative_post_machine_limit_violation_rejects_clean_and_mismatched_reports() {
    let clean_report = ProjectValidationReport::default();
    for v in [
        MachineLimitViolation::SpindleRpmExceedsMax,
        MachineLimitViolation::FeedrateExceedsMax,
        MachineLimitViolation::RotaryOpOn3AxisMachine,
        MachineLimitViolation::ZeroRotaryClearance,
    ] {
        assert_step_assertion_err!(verify_machine_limit_violation_report(&clean_report, v));
    }

    let spindle_only = ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "setup:s1/op:op1".into(),
            message: "spindle speed exceeds machine limit".into(),
        }],
    };
    assert!(
        verify_machine_limit_violation_report(
            &spindle_only,
            MachineLimitViolation::SpindleRpmExceedsMax
        )
        .is_ok()
    );
    assert_step_assertion_err!(verify_machine_limit_violation_report(
        &spindle_only,
        MachineLimitViolation::FeedrateExceedsMax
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
    assert_step_assertion_err!(verify_backplot_single_stock_binding(
        &empty_obs,
        BackplotStockShape::ExplicitBox
    ));
    assert_step_assertion_err!(verify_backplot_single_stock_binding(
        &empty_obs,
        BackplotStockShape::ExplicitCylinder
    ));

    let clean_run = blank_backplot_obs();
    assert_step_assertion_err!(verify_backplot_machine_warnings(&clean_run));
    assert_step_assertion_err!(verify_backplot_rotary_autofit(&clean_run));
}

#[test]
fn negative_project_keepout_and_fixture_plate_mutation_verifiers() {
    let project = ProjectDocument::new("neg_proj");
    let empty_obs = KeepoutPlateMutationObservation {
        fixture_idx: 0,
        updated_pin_protrusion_mm: 12.0,
        updated_clamp_yaw_deg: 45.0,
        removed_hardware_id: "hw1".into(),
        outcome: Some(DriverKeepoutPlateMutationOutcome::default()),
    };
    assert_step_assertion_err!(verify_keepout_promote_and_detach(&project, 0, &empty_obs));
    assert_step_assertion_err!(verify_fixture_plate_hardware_mutations(
        &project, 0, &empty_obs
    ));
    assert_step_assertion_err!(verify_promoted_shared_keepout_present(&project, &empty_obs));
    assert_step_assertion_err!(verify_op_restores_local_keepout_selections(
        &project, 0, &empty_obs
    ));
    assert_step_assertion_err!(verify_plate_datum_pin_protrusion(&project, 0, &empty_obs));
    assert_step_assertion_err!(verify_plate_clamp_yaw(&project, 0, &empty_obs));
    assert_step_assertion_err!(verify_plate_stop_pin_absent(&project, 0, &empty_obs));

    let mut linked_proj = ProjectDocument::new("linked_proj");
    let mut op = chip_cam::Operation::new("op1", "Face", chip_cam::OperationKind::Facing);
    op.avoid.shared_region_ids.push("sh_1".into());
    linked_proj.setups[0].operations.push(op);
    let mut linked_obs = empty_obs;
    linked_obs.outcome = Some(DriverKeepoutPlateMutationOutcome {
        promoted_shared_id: "sh_1".into(),
        ..Default::default()
    });
    assert!(verify_op_links_promoted_shared_keepout(&linked_proj, 0, &linked_obs).is_ok());
    assert_step_assertion_err!(verify_detached_shared_keepout_unlinked(
        &linked_proj,
        0,
        &linked_obs
    ));
    linked_proj.setups[0].operations[0]
        .avoid
        .shared_region_ids
        .clear();
    assert_step_assertion_err!(verify_op_links_promoted_shared_keepout(
        &linked_proj,
        0,
        &linked_obs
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
        assert_step_assertion_err!(verify_mesh_import_error_class(class, None));
    }
    let parse_err = CadError::MeshParse {
        format: "STL",
        detail: "bad header".into(),
    };
    assert_step_assertion_err!(verify_mesh_import_error_class(
        MeshImportErrorClass::UnsafeArchivePath,
        Some(&parse_err)
    ));
    assert!(
        verify_mesh_import_error_class(MeshImportErrorClass::MeshParseError, Some(&parse_err))
            .is_ok()
    );

    let doc = synthetic_mesh_doc(MeshFormat::StlAscii, [10.0, 10.0, 5.0]);
    assert_step_assertion_err!(verify_single_stl_format_and_bounds(
        &doc,
        MeshFormat::StlBinary,
        [10.0, 10.0, 5.0],
        0.5,
        "wrong_fmt"
    ));
    assert_step_assertion_err!(verify_single_stl_format_and_bounds(
        &doc,
        MeshFormat::StlAscii,
        [25.0, 10.0, 5.0],
        0.5,
        "wrong_bounds"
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
    assert_rejects_mutations!(
        assertion: doc,
        |d| verify_periodic_bspline_sleeve_doc(d, expected),
        [
            "inverted pick triangle winding" => |d| {
                for tri in &mut d.render_mesh.pick_triangles {
                    std::mem::swap(&mut tri.v1_mm, &mut tri.v2_mm);
                }
            },
            "open interior seam on lateral OtherNurbs face" => |d| {
                let Some(lateral_id) = d.faces.iter().find(|f| matches!(f.surface, SurfaceKind::OtherNurbs)).map(|f| f.id) else {
                    panic!("periodic sleeve missing lateral OtherNurbs face");
                };
                let Some(pos) = d.render_mesh.pick_triangles.iter().position(|t| t.face_id == lateral_id) else {
                    panic!("lateral OtherNurbs face missing pick triangles");
                };
                d.render_mesh.pick_triangles.remove(pos);
            },
        ]
    );
}

#[test]
fn negative_cad_topology_single_target_verifiers_reject_empty_and_mismatched_state() {
    let empty_doc = CadDocument::empty();
    assert_step_assertion_err!(verify_single_curved_step_model(
        CurvedStepKind::FreeformCurvedStep,
        &empty_doc,
        [40.0, 30.0, 10.0],
        0.5
    ));
    assert_step_assertion_err!(verify_single_curved_step_model(
        CurvedStepKind::SphericalDomeStep,
        &empty_doc,
        [40.0, 40.0, 20.0],
        0.5
    ));

    let empty_pick = DriverCadPickOutcome {
        target: None,
        hit_point_mm: None,
        surface_normal: None,
        ray_t: None,
    };
    assert_step_assertion_err!(verify_single_3d_pick(
        &empty_doc,
        CadPickFilter::FacesOnly,
        &empty_pick,
        DVec3::Z
    ));
    assert_step_assertion_err!(verify_single_topology_expansion(
        TopologyExpansionRule::OpenEdgeChain,
        Some(&[]),
        &[],
        2
    ));
    assert_step_assertion_err!(verify_single_topology_expansion(
        TopologyExpansionRule::CoplanarFaces,
        None,
        &[FaceId(1)],
        2
    ));
    assert_step_assertion_err!(verify_single_model_transform_action(
        ModelTransformAction::ConvertYUpToZUp,
        &empty_doc,
        [40.0, 20.0, 30.0],
        0.5
    ));
    assert_step_assertion_err!(verify_single_featured_step_transform(
        FeaturedStepTransformKind::FitAxisScale,
        &empty_doc,
        [40.0, 30.0, 12.0],
        80.0,
        [1.2, 1.0, 1.0],
        0.5,
    ));

    let empty_report = CadReloadReport {
        model_id: "m1".into(),
        new_sha256: "deadbeef".into(),
        ..Default::default()
    };
    let proj = ProjectDocument::new("reload_neg");
    assert_step_assertion_err!(verify_reload_warning_change(
        ReloadWarningChange::RemovedEdgeLoop,
        &empty_report,
        &proj
    ));
    assert_step_assertion_err!(verify_reload_warning_change(
        ReloadWarningChange::AmbiguousFaceRematch,
        &empty_report,
        &proj
    ));
}

// ── 4. behavior/simulation/ negative assertions ──────────────────────────────────────────────────

#[test]
fn negative_simulation_single_backplot_dialect_and_parse_diagnostic_verifiers() {
    let mut obs = blank_backplot_obs();
    obs.total_segments = 2;
    assert_step_assertion_err!(verify_single_backplot_dialect_feature(
        &obs,
        BackplotDialectFeature::VerticalPlaneArcs,
        None,
        &[],
        0
    ));

    obs.parse_diagnostics = vec![BackplotParseDiagObs {
        line: 2,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::SyntaxError,
        code: None,
        message: "unexpected token".into(),
        raw_line: "G0 X10 @".into(),
    }];
    assert_step_assertion_err!(verify_single_backplot_parse_diagnostic(
        &obs,
        2,
        ParseDiagnosticKind::SyntaxError,
        ParseSeverity::Error
    ));
    assert_step_assertion_err!(verify_single_backplot_parse_diagnostic(
        &obs,
        2,
        ParseDiagnosticKind::SyntaxError,
        ParseSeverity::Warning
    ));

    let mut g91_obs = blank_backplot_obs();
    g91_obs.cutting_distance_mm = 10.0;
    assert_step_assertion_err!(verify_incremental_g91_positioning(&g91_obs, 30.0, 1.0));
    assert_step_assertion_err!(verify_fusion_inch_headers(
        &blank_backplot_obs(),
        [100.0, 50.0, 20.0],
        &[(1, 6.35)]
    ));
    assert_step_assertion_err!(verify_cylindrical_rotary_headers(
        &blank_backplot_obs(),
        40.0,
        80.0
    ));
}

#[test]
fn negative_simulation_standalone_backplot_single_target_verifiers() {
    let prog = PendingBackplotProgram {
        label: "inch".into(),
        gcode_text: String::new(),
        expected_units: Some(UnitsFallback::Inches),
        expected_rotary_axis: None,
    };
    assert_step_assertion_err!(verify_backplot_single_dialect_program(
        &prog,
        &blank_backplot_obs()
    ));
    assert_step_assertion_err!(verify_backplot_single_parse_reject_kind(
        &blank_backplot_obs(),
        ParseDiagnosticKind::UnsupportedCode,
        &[2]
    ));

    let mut bad_gui = BackplotSingleGuiSyncObservation {
        expected_line: 8,
        active_line: Some(8),
        cutter_tip_wcs: Some(DVec3::new(32.0, 12.0, -4.0)),
        expected_tip_wcs: DVec3::new(32.0, 12.0, -4.0),
        preview_highlighted_line: true,
        project_unmutated: false,
    };
    assert_step_assertion_err!(verify_backplot_single_gui_cutter_sync(&bad_gui));
    bad_gui.project_unmutated = true;
    bad_gui.cutter_tip_wcs = Some(DVec3::ZERO);
    assert_step_assertion_err!(verify_backplot_single_gui_cutter_sync(&bad_gui));
    bad_gui.active_line = Some(7);
    assert_step_assertion_err!(verify_backplot_single_gui_line_highlight(&bad_gui));
}

#[test]
fn negative_simulation_gpu_shaped_cutter_resolution_tier_scrub_and_heatmap_verifiers() {
    let cpu = blank_driver_sim(false, 10_000.0, 9_500.0, 500.0);
    let gpu_fallback = blank_driver_sim(false, 10_000.0, 9_500.0, 500.0);
    let gpu_zero_removal = blank_driver_sim(true, 10_000.0, 10_000.0, 0.0);
    let gpu_ok = blank_driver_sim(true, 10_000.0, 9_500.0, 500.0);

    assert_step_assertion_err!(verify_gpu_single_shaped_cutter_parity(
        &cpu,
        &gpu_ok,
        0,
        ShapedCutterProfile::BallNose
    ));
    assert_step_assertion_err!(verify_gpu_single_shaped_cutter_parity(
        &cpu,
        &gpu_fallback,
        1,
        ShapedCutterProfile::VBit
    ));
    assert_step_assertion_err!(verify_gpu_single_shaped_cutter_parity(
        &cpu,
        &gpu_zero_removal,
        1,
        ShapedCutterProfile::DovetailCutter
    ));

    let mut bad_tier = blank_driver_sim(false, 10_000.0, 9_500.0, 500.0);
    bad_tier.critical_error_count = 1;
    assert_step_assertion_err!(verify_single_resolution_tier(&[], SimResolutionTier::Fast));
    assert_step_assertion_err!(verify_single_resolution_tier(
        &[(SimResolution::Fine, bad_tier)],
        SimResolutionTier::Standard
    ));

    let bad_scrub = DriverTimelineScrubReport {
        total_time_sec: 10.0,
        initial_volume_mm3: 10_000.0,
        final_volume_mm3: 9_000.0,
        samples: vec![
            DriverTimelineScrubSample {
                label: "midpoint".into(),
                time_sec: 5.0,
                remaining_volume_mm3: 10_500.0,
                global_seg_idx: 1,
                op_id: "op1".into(),
                tip_pos_wcs: DVec3::ZERO,
            },
            DriverTimelineScrubSample {
                label: "end".into(),
                time_sec: 10.0,
                remaining_volume_mm3: 9_999.0,
                global_seg_idx: 2,
                op_id: "op1".into(),
                tip_pos_wcs: DVec3::ZERO,
            },
        ],
        crash_diagnostic: None,
        crash_sample: None,
    };
    for pt in [
        TimelineScrubPoint::Midpoint,
        TimelineScrubPoint::End,
        TimelineScrubPoint::CrashTimestamp,
    ] {
        assert_step_assertion_err!(verify_single_timeline_scrub_point(&bad_scrub, pt));
    }

    let make_obs = |x: f32| ViewportHeatmapObservation {
        requested_mode: SimStockDisplayMode::ErrorHeatmap,
        active_mode: SimStockDisplayMode::ErrorHeatmap,
        legend: Some(ViewportStockHeatmapLegend {
            mode: SimStockDisplayMode::ErrorHeatmap,
            title: "Error Deviation Heatmap",
            unit_label: "mm",
            low_label: "0".into(),
            mid_label: "0.05".into(),
            high_label: "0.1".into(),
            summary_line: "RMS 0.02 mm".into(),
            color_mode: SimStockColorMode::ErrorHeatmap {
                tolerance_mm: 0.05,
                max_scale_mm: 0.1,
            },
        }),
        painted_rect: Some(egui::Rect::from_min_size(
            egui::pos2(x, 10.0),
            egui::vec2(200.0, 28.0),
        )),
        rendered_texts: vec!["Error Deviation Heatmap".into()],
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
    assert_step_assertion_err!(verify_single_viewport_heatmap_mode(
        &[make_obs(10.0), make_obs(14.0)],
        DisplayUnit::Millimeter,
        ViewportHeatmapMode::Error
    ));
    assert_step_assertion_err!(verify_single_viewport_heatmap_mode(
        &[make_obs(10.0), make_obs(10.0)],
        DisplayUnit::Millimeter,
        ViewportHeatmapMode::CuttingSpeed
    ));
}
