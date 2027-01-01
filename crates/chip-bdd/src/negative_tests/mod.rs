//! Domain-organized deterministic negative-assertion unit tests for BDD `Then` verifiers,
//! plus shared test harness helpers, baseline DTO builders, and declarative mutation-table macros.

use std::{collections::BTreeMap, sync::OnceLock};

use chip_cam::{
    GeneratedToolpath, MachinabilityFinding, MachinabilitySeverity, MotionRole, Operation,
    OperationKind, OperationMachinabilityReport, OperationStatus, ReachAnalysisResult,
    SegmentMotion3D, ToolpathInspectionReport, ToolpathSegment3D, ToolpathStats,
    ToolpathSummaryReport, WorkOffsetSlot,
};
use chip_gcode::UnitsFallback;
use chip_gui::app::status_bar::{StatusBarMcpPillState, StatusBarSnapshot};
use chip_math::DVec3;
use chip_post::PostOutputFile;
use chip_project::{
    BackplotStockSource, ProjectDocument, SetupClearanceReport, SetupInspectionReport,
    StockBorderMargins,
};
use chip_sim::{
    SimDiagnostic, SimDiagnosticCounts, SimEngineKind, SimIssueKind, SimSeverity,
    chip_stock::ActiveSimBackendInfo,
};
use chip_tools::{CutterGeometry, default_starter_tool_library};
use egui::{Pos2, Rect, vec2};

use crate::{
    build_default_registry,
    builders::gui_harness::ModalStabilityReport,
    driver::{
        BackplotRunObservation, DriverKind, DriverRayProbeResult, DriverRaySpan, DriverSimResult,
        GuiViewportRenderStats, measurement_queries_types::SimulationMetricsReport,
    },
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx},
    registry::{StepError, StepKind, StepRegistry},
    template::{StepParam, is_valid_kebab_case},
    world::BddWorld,
};

// ── Declarative Mutation-Table & Negative-Assertion Macros ───────────────────────────────────────

/// Forces higher-ranked lifetime (`for<'a> Fn(&'a T) -> R`) inference on unannotated closures
/// passed into [`assert_rejects_mutations!`].
#[inline]
pub(crate) fn __hrtb<T: ?Sized, R, F: Fn(&T) -> R>(f: F) -> F {
    f
}

/// Asserts that a baseline fixture passes `$verify`, and that EVERY listed mutation on a fresh
/// clone of the baseline fails (either `is_err()` or strictly `Err(StepError::Assertion(_))`).
///
/// Forms:
/// - `assert_rejects_mutations!(base, verify_fn, [|x| x.a = false, "named" => |x| x.b = 0]);`
/// - `assert_rejects_mutations!(fields: base, verify_fn, [a = false, b = 0]);`
/// - `assert_rejects_mutations!(assertion: base, verify_fn, [|x| x.a = false, ...]);`
macro_rules! assert_rejects_mutations {
    (fields: $base:expr, $verify:expr, [$($field:ident = $val:expr),+ $(,)?] $(,)?) => {{
        let __base = &$base;
        let __verify = $crate::negative_tests::__hrtb($verify);
        let __ok = __verify(__base);
        assert!(
            __ok.is_ok(),
            "baseline fixture failed verifier unexpectedly: {__ok:?}"
        );
        $(
            {
                let mut __mut = __base.clone();
                __mut.$field = $val;
                let __res = __verify(&__mut);
                assert!(
                    __res.is_err(),
                    "mutation `{} = {}` was unexpectedly accepted (expected Err, got {__res:?})",
                    stringify!($field),
                    stringify!($val),
                );
            }
        )+
    }};
    (assertion_fields: $base:expr, $verify:expr, [$($field:ident = $val:expr),+ $(,)?] $(,)?) => {{
        let __base = &$base;
        let __verify = $crate::negative_tests::__hrtb($verify);
        let __ok = __verify(__base);
        assert!(
            __ok.is_ok(),
            "baseline fixture failed verifier unexpectedly: {__ok:?}"
        );
        $(
            {
                let mut __mut = __base.clone();
                __mut.$field = $val;
                let __res = __verify(&__mut);
                assert!(
                    matches!(__res, Err($crate::registry::StepError::Assertion(_))),
                    "mutation `{} = {}` expected Err(StepError::Assertion(_)), got {__res:?}",
                    stringify!($field),
                    stringify!($val),
                );
            }
        )+
    }};
    (assertion: $base:expr, $verify:expr, [$($case:tt)+] $(,)?) => {{
        let __base = &$base;
        let __verify = $crate::negative_tests::__hrtb($verify);
        let __ok = __verify(__base);
        assert!(
            __ok.is_ok(),
            "baseline fixture failed verifier unexpectedly: {__ok:?}"
        );
        assert_rejects_mutations!(@step_assertion __base, __verify, $($case)+);
    }};
    ($base:expr, $verify:expr, [$($case:tt)+] $(,)?) => {{
        let __base = &$base;
        let __verify = $crate::negative_tests::__hrtb($verify);
        let __ok = __verify(__base);
        assert!(
            __ok.is_ok(),
            "baseline fixture failed verifier unexpectedly: {__ok:?}"
        );
        assert_rejects_mutations!(@step_err __base, __verify, $($case)+);
    }};
    (@step_err $base:ident, $verify:ident, $name:literal => |$v:ident| $body:expr $(, $($rest:tt)*)?) => {{
        let mut $v = $base.clone();
        $body;
        let __res = $verify(&$v);
        assert!(
            __res.is_err(),
            "mutation case `{}` was unexpectedly accepted (expected Err, got {__res:?})",
            $name,
        );
        $( assert_rejects_mutations!(@step_err $base, $verify, $($rest)*); )?
    }};
    (@step_err $base:ident, $verify:ident, |$v:ident| $body:expr $(, $($rest:tt)*)?) => {{
        let mut $v = $base.clone();
        $body;
        let __res = $verify(&$v);
        assert!(
            __res.is_err(),
            "mutation `{}` was unexpectedly accepted (expected Err, got {__res:?})",
            stringify!($body),
        );
        $( assert_rejects_mutations!(@step_err $base, $verify, $($rest)*); )?
    }};
    (@step_err $base:ident, $verify:ident $(,)?) => {};
    (@step_assertion $base:ident, $verify:ident, $name:literal => |$v:ident| $body:expr $(, $($rest:tt)*)?) => {{
        let mut $v = $base.clone();
        $body;
        let __res = $verify(&$v);
        assert!(
            matches!(__res, Err($crate::registry::StepError::Assertion(_))),
            "mutation case `{}` expected Err(StepError::Assertion(_)), got {__res:?}",
            $name,
        );
        $( assert_rejects_mutations!(@step_assertion $base, $verify, $($rest)*); )?
    }};
    (@step_assertion $base:ident, $verify:ident, |$v:ident| $body:expr $(, $($rest:tt)*)?) => {{
        let mut $v = $base.clone();
        $body;
        let __res = $verify(&$v);
        assert!(
            matches!(__res, Err($crate::registry::StepError::Assertion(_))),
            "mutation `{}` expected Err(StepError::Assertion(_)), got {__res:?}",
            stringify!($body),
        );
        $( assert_rejects_mutations!(@step_assertion $base, $verify, $($rest)*); )?
    }};
    (@step_assertion $base:ident, $verify:ident $(,)?) => {};
}

/// Asserts that `res` is `Err(StepError::Assertion(_))` with a concise panic message.
macro_rules! assert_step_assertion_err {
    ($res:expr) => {{
        let __res = $res;
        assert!(
            matches!(__res, Err($crate::registry::StepError::Assertion(_))),
            "`{}` expected Err(StepError::Assertion(_)), got {__res:?}",
            stringify!($res),
        );
    }};
    ($res:expr, $label:expr) => {{
        let __res = $res;
        assert!(
            matches!(__res, Err($crate::registry::StepError::Assertion(_))),
            "{}: expected Err(StepError::Assertion(_)), got {__res:?}",
            $label,
        );
    }};
}

pub(crate) use assert_step_assertion_err;

// ── Shared Registry & World Harness ──────────────────────────────────────────────────────────────

/// Shared cached default [`StepRegistry`] built once per test binary.
pub(crate) fn default_registry() -> &'static StepRegistry {
    static REG: OnceLock<StepRegistry> = OnceLock::new();
    REG.get_or_init(build_default_registry)
}

/// Creates a deterministic `InProcess` [`BddWorld`] seeded for `id`.
pub(crate) fn fresh_world(id: &str) -> BddWorld {
    BddWorld::new_with_driver(
        GenCtx::for_scenario(id, DEFAULT_BASE_SEED, 0),
        DriverKind::InProcess,
    )
}

/// Resolves and invokes `(kind, text)` against `world` using the shared [`default_registry`].
pub(crate) fn invoke_step(
    kind: StepKind,
    text: &str,
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let resolved = match default_registry().resolve(kind, text) {
        Ok(r) => r,
        Err(err) => panic!("expected step `{kind} {text}` to resolve cleanly, got: {err}"),
    };
    resolved.invoke(world)
}

/// Resolves and invokes a `Then` step against `world` using the shared [`default_registry`].
pub(crate) fn invoke_then(world: &mut BddWorld, step_text: &str) -> Result<(), StepError> {
    let resolved = default_registry().resolve(StepKind::Then, step_text)?;
    resolved.invoke(world)
}

/// Asserts that `Then <step_text>` resolves and succeeds on `world`.
pub(crate) fn run_then_ok(world: &mut BddWorld, step_text: &str) {
    let res = invoke_then(world, step_text);
    assert!(
        res.is_ok(),
        "expected `Then {step_text}` to pass, got {res:?}"
    );
}

/// Asserts that `Then <step_text>` resolves and returns `Err(StepError::Assertion(_))`.
pub(crate) fn run_then_err(world: &mut BddWorld, step_text: &str) {
    let res = invoke_then(world, step_text);
    assert!(
        matches!(res, Err(StepError::Assertion(_))),
        "expected `Then {step_text}` to fail with StepError::Assertion, got {res:?}"
    );
}

/// Asserts that every `Then` step in `steps` fails (`is_err()`) on `world`.
pub(crate) fn run_all_then_err(world: &mut BddWorld, steps: &[&str]) {
    for &step in steps {
        let res = invoke_then(world, step);
        assert!(res.is_err(), "expected `Then {step}` to fail, got {res:?}");
    }
}

/// Asserts that every `Then` step in `steps` fails with `Err(StepError::Assertion(_))` on `world`.
pub(crate) fn run_all_then_assertion_err(world: &mut BddWorld, steps: &[&str]) {
    for &step in steps {
        run_then_err(world, step);
    }
}

/// Asserts that `res` is `Err(StepError::Assertion(_))`.
pub(crate) fn assert_assertion_err<T: std::fmt::Debug>(res: Result<T, StepError>, label: &str) {
    assert!(
        matches!(res, Err(StepError::Assertion(_))),
        "{label}: expected Err(StepError::Assertion(_)), got {res:?}"
    );
}

/// Verifies strict `StepParam` hygiene: `>= 2` valid kebab-case variants and rejects malformed tokens.
pub(crate) fn assert_step_param_hygiene<T: StepParam>() {
    assert!(
        T::VARIANTS.len() >= 2,
        "{} must define at least 2 variants",
        T::TYPE_NAME
    );
    for &tok in T::VARIANTS {
        assert!(
            is_valid_kebab_case(tok),
            "{} token '{tok}' is not valid kebab-case",
            T::TYPE_NAME
        );
        assert!(
            T::parse(tok).is_some(),
            "{} failed to parse registered token '{tok}'",
            T::TYPE_NAME
        );
    }
    for bad in [
        "",
        "InvalidToken",
        "snake_case",
        " unknown",
        "nonexistent-x",
    ] {
        assert!(
            T::parse(bad).is_none(),
            "{} erroneously accepted malformed token '{bad}'",
            T::TYPE_NAME
        );
    }
}

// ── Shared Baseline DTO & Fixture Builders ───────────────────────────────────────────────────────

pub(crate) fn valid_stability(id: &str) -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: id.to_string(),
        frame_count: 10,
        settled_rect: Rect::from_min_size(Pos2::new(80.0, 60.0), vec2(520.0, 440.0)),
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        rendered_texts: vec!["OK".to_string()],
    }
}

pub(crate) fn valid_render_stats() -> GuiViewportRenderStats {
    GuiViewportRenderStats {
        width: 320,
        height: 240,
        png_byte_len: 8_192,
        decoded_width: 320,
        decoded_height: 240,
        total_pixels: 320 * 240,
        non_background_pixels: 12_000,
        distinct_quantized_colors: 20,
        diff_pixels_vs_baseline: 1_800,
        mean_abs_rgb_delta_vs_baseline: 4.5,
    }
}

pub(crate) fn make_status_bar_snapshot(
    connected_agent_count: usize,
    mcp_state: StatusBarMcpPillState,
    mcp_pill_label: &str,
    mcp_tooltip: &str,
) -> StatusBarSnapshot {
    StatusBarSnapshot {
        dirty: false,
        setup_name: "Setup 1".to_string(),
        wcs_label: "G54".to_string(),
        units_label: "mm",
        sim_summary: "Heightmap (CPU)".to_string(),
        active_job: None,
        active_job_label: None,
        mcp_pill_label: mcp_pill_label.to_string(),
        mcp_state,
        mcp_tooltip: mcp_tooltip.to_string(),
        connected_agent_count,
    }
}

pub(crate) fn make_driver_sim(diagnostics: Vec<SimDiagnostic>) -> DriverSimResult {
    let counts = SimDiagnosticCounts::from_diagnostics(&diagnostics);
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "Box".to_string(),
        initial_stock_volume_mm3: 1000.0,
        starting_stock_volume_mm3: 1000.0,
        remaining_stock_volume_mm3: 900.0,
        removed_volume_mm3: 100.0,
        total_time_sec: 12.0,
        critical_error_count: counts.critical_errors,
        warning_count: counts.warnings,
        diagnostics,
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu: false,
        exported_stock_stl_bytes: None,
    }
}

pub(crate) fn make_sim_diag(
    kind: SimIssueKind,
    severity: SimSeverity,
    op_id: &str,
) -> SimDiagnostic {
    SimDiagnostic {
        severity,
        kind,
        op_idx: 0,
        op_id: op_id.to_string(),
        op_name: "Test Op".to_string(),
        tool_number: 1,
        global_seg_idx: 0,
        timeline_time_sec: 0.5,
        location_wcs: DVec3::ZERO,
        max_excess_mm: 1.5,
        message: "synthetic diagnostic".to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    }
}

pub(crate) fn make_post_file(filename: &str, content: &str) -> PostOutputFile {
    let max_line_chars = content.lines().map(str::len).max().unwrap_or(0);
    PostOutputFile {
        filename: filename.to_string(),
        content: content.to_string(),
        tool_numbers: vec![1],
        operation_names: vec!["Op 1".to_string()],
        est_time_sec: 10.0,
        line_count: content.lines().count(),
        max_line_chars,
        warnings: Vec::new(),
    }
}

pub(crate) fn make_reach_result(amber: usize, crimson: usize) -> ReachAnalysisResult {
    ReachAnalysisResult {
        tool_name: "Test Endmill".to_string(),
        tool_diameter_mm: 6.0,
        tool_flute_length_mm: 12.0,
        tool_effective_reach_mm: 12.0,
        tool_stickout_length_mm: 18.0,
        min_internal_radius_mm: None,
        has_sharp_internal_corners: false,
        max_feature_depth_mm: 10.0,
        amber_count: amber,
        crimson_count: crimson,
        tight_corner_count: 0,
        narrow_slot_count: 0,
        flute_exceeded_count: amber,
        stickout_exceeded_count: crimson,
        highlight_faces: Vec::new(),
        highlight_edges: Vec::new(),
    }
}

pub(crate) fn make_op_machinability_report(
    severity: MachinabilitySeverity,
    findings: Vec<MachinabilityFinding>,
) -> OperationMachinabilityReport {
    OperationMachinabilityReport {
        setup_id: "setup_1".to_string(),
        setup_name: "Setup 1".to_string(),
        op_id: "op_1".to_string(),
        op_name: "Op 1".to_string(),
        op_kind: OperationKind::Facing,
        tool_id: None,
        tool_name: None,
        suppressed: false,
        severity,
        axial_depth_mm: 1.0,
        radial_engagement_mm: 3.0,
        total_cut_depth_mm: 1.0,
        metrics: None,
        findings,
    }
}

pub(crate) fn empty_tp() -> GeneratedToolpath {
    GeneratedToolpath {
        op_id: "op_test".to_string(),
        segments_wcs: Vec::new(),
        events: Vec::new(),
        stats: ToolpathStats::default(),
        warnings: Vec::new(),
        tab_markers_wcs: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    }
}

pub(crate) fn lin_cut(a: DVec3, b: DVec3, feed: f64) -> ToolpathSegment3D {
    ToolpathSegment3D {
        start_wcs: a,
        end_wcs: b,
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
        motion: SegmentMotion3D::Linear {
            feed_mm_min: feed,
            role: MotionRole::Cut,
        },
    }
}

pub(crate) fn lin_rapid(a: DVec3, b: DVec3) -> ToolpathSegment3D {
    ToolpathSegment3D {
        start_wcs: a,
        end_wcs: b,
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
        motion: SegmentMotion3D::Rapid,
    }
}

pub(crate) fn z_probe(x: f64, y: f64, z_bottom: f64, z_top: f64) -> DriverRayProbeResult {
    DriverRayProbeResult {
        origin_wcs: [x, y, z_bottom - 5.0],
        dir_wcs: [0.0, 0.0, 1.0],
        hit: true,
        span_count: 1,
        spans: vec![DriverRaySpan {
            t_enter: 5.0,
            t_exit: 5.0 + (z_top - z_bottom),
            length_mm: z_top - z_bottom,
            entry_wcs: [x, y, z_bottom],
            exit_wcs: [x, y, z_top],
        }],
    }
}

pub(crate) fn empty_sim_metrics() -> SimulationMetricsReport {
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

pub(crate) fn empty_toolpath_report() -> ToolpathInspectionReport {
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

pub(crate) fn empty_setup_inspection() -> SetupInspectionReport {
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

pub(crate) fn empty_setup_clearances() -> SetupClearanceReport {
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

pub(crate) fn blank_backplot_obs() -> BackplotRunObservation {
    BackplotRunObservation {
        label: "neg_test".into(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 0,
        section_count: 0,
        tool_numbers_used: Vec::new(),
        stock_source: BackplotStockSource::AutoFitFromToolpath,
        stock_kind: "box".into(),
        stock_size_mm: [0.0; 3],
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

pub(crate) fn sample_project(name: &str) -> ProjectDocument {
    let mut proj = ProjectDocument::new(name);
    let Some(flat) = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    else {
        panic!("starter flat endmill missing");
    };
    let tid = flat.id.clone();
    proj.tools.push(flat);
    let mut op = Operation::new("op_1", "Pocket 1", OperationKind::Pocket2D);
    op.tool_id = Some(tid);
    op.runtime_status = OperationStatus::Dirty;
    proj.setups[0].operations.push(op);
    proj
}

mod advisor_and_tools_faults;
mod atomic_step_verifiers;
mod backplot_cad_sketch_gui;
mod bundle_sketch_mesh;
mod cad_sim_clarity;
mod cad_topology_picking;
mod cam_advisor_post_backplot;
mod cam_config_commands;
mod cam_finishing_and_advisor;
mod cam_mcp_edge_coverage;
mod cam_setups_post_clarity;
mod cli_and_mcp_errors;
mod cli_command_coverage;
mod cli_mcp_project_clarity;
mod cli_reports_and_presets;
mod cli_workflows;
mod command_and_dto_parity;
mod cross_surface_parity;
mod dedicated_backplot_tabs;
mod engine_routing;
mod gui_behavioral_clarity;
mod gui_desktop_ux;
mod gui_inspector_coverage;
mod gui_mcp_bridge_and_viewport;
mod gui_shell_panels_coverage;
mod gui_toolbar_and_panels;
mod gui_workflows;
mod lifecycle_commands;
mod machine_post_editor_tabs;
mod machine_tab_and_diagram_clarity;
mod mcp_authoring_and_resources;
mod mcp_surface;
mod measurement_queries;
mod mesh_codec_and_gcode;
mod mesh_features_vcarve;
mod mesh_math_gcode_sketches;
mod models_persistence_commands;
mod multimodel_and_backplot;
mod nesting_patterns_and_tabs;
mod operation_inspector_visuals;
mod param_parsing_extended;
mod part_placement_and_gizmos;
mod pocket_and_clearing;
mod portable_profile_refs;
mod post_dialects_and_samples;
mod project_tools_sketch_commands;
mod sim_timeline_and_stock;
mod tapered_cutters;
mod tool_library_editor_tabs;
mod workholding_placement_commands;
