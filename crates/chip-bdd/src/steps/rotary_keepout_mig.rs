//! BDD step bindings, state, and negative assertion tests for migrated 4th-axis rotary,
//! fixture/keep-out avoidance, tool reach inspection, and Machinability Advisor scenarios.
//!
//! Covers:
//! - `behavior/cam/rotary_4axis_strategies.feature` (10 scenarios)
//! - `behavior/setups/keepout_and_fixture_avoidance.feature` (6 scenarios)
//! - `behavior/cam/reach_and_machinability_advisor.feature` (4 scenarios)

use chip_cad::{
    CadDocument, CadKernel, FaceId, MeshImportOptions, MonstertruckKernel, SurfaceKind,
    find_same_diameter_holes, load_mesh_cad_document,
};
use chip_cam::{
    Adaptive3DParams, AvoidRegionConfig, AxisAnchor, BoxAnchor27, ClEvent, Contour2DParams,
    Deburr3DParams, DrillBoreParams, FacingParams, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody,
    FixtureKind, FixtureZRef, GeneratedToolpath, GeometrySelectionItem, HeightReference,
    HeightSpec, HoleMachiningMode, MachinabilityCheckKind, MachinabilitySeverity,
    MachiningBoundaryMode, MotionRole, Operation, OperationKind, OperationRotaryMode,
    Parallel3DParams, Pocket2DParams, PocketStrategyKind, ReachAnalysisResult, ReachIssueKind,
    ReachSeverity, ResolvedRotaryConfig, ResolvedSetup, Rotary2LinearParams, Rotary4AxisPattern,
    Rotary4AxisSimParams, RotaryAxialBoundaryConfig, RotaryAxialBoundaryMode, RotaryAxisKind,
    RotaryCutDirection, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, Scallop3DParams,
    SegmentMotion3D, Setup, SetupMachinabilityReport, StockAxis, StockConfig, StrategyParams,
    ToolContainmentMode, ToolpathBuilder, VCarveParams, Waterline3DParams, WcsOrientationMode,
    WcsOriginMode, WorkOffsetSlot, extract_selection_features,
};
use chip_fixtures::{
    sample_helical_flute_shaft_stl_bytes, sample_multi_feature_bracket_step,
    sample_rotary_shaft_stl_bytes, sample_sculpted_dome_stl_bytes,
};
use chip_machines::{
    MachineDefinition, builtin_carvera_air_machine, builtin_carvera_z1_machine,
    builtin_milo_1_5_machine,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{
    ModelEntry, ProjectDocument, ProjectMachinabilityReport, ToolpathCache, compute_sha256_hex,
    generate_project_blocking,
};
use chip_sim::{
    SetupSimulationResult, SimEngineKind, SimIssueKind, SimResolution, SimVerificationConfig,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_stock::StockErrorReport;
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CoolantMode, CutterGeometry,
    ProjectMaterialSelection, SpindleDirection, Tool, ToolId, default_starter_tool_library,
};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{Face, Point3, Solid, Vector3, Wire, builder};

use crate::{
    driver::{DriverGenerateRequest, DriverSimResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

// ── State structs ────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct Rotary2LinearAxesState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_x_cfg: Setup,
    pub setup_y_cfg: Setup,
    pub setup_x: ResolvedSetup,
    pub setup_y: ResolvedSetup,
    pub op_spiral: Operation,
    pub op_axial: Operation,
    pub tp_x_spiral: Option<GeneratedToolpath>,
    pub tp_x_axial: Option<GeneratedToolpath>,
    pub tp_y_spiral: Option<GeneratedToolpath>,
    pub sim_x_critical: usize,
    pub sim_y_critical: usize,
    pub sim_x_removed_mm3: f64,
    pub sim_y_removed_mm3: f64,
}

#[derive(Debug, Clone)]
pub struct WrapPocketState {
    pub wrap_radius_mm: f64,
    pub pocket_arc_height_mm: f64,
    pub pocket_depth_mm: f64,
    pub tool_radius_mm: f64,
    pub resolved_rotary: ResolvedRotaryConfig,
}

#[derive(Debug, Clone)]
pub struct IndexedFourFlatsState {
    pub expected_angles_deg: Vec<f64>,
    pub safe_z_wcs: f64,
}

#[derive(Debug, Clone)]
pub struct Rotary4AxisHelicalState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_x_cfg: Setup,
    pub setup_y_cfg: Setup,
    pub setup_x: ResolvedSetup,
    pub setup_y: ResolvedSetup,
    pub op_spiral: Operation,
    pub op_flow: Operation,
    pub lateral_offset_mm: f64,
    pub tp_x_spiral: Option<GeneratedToolpath>,
    pub tp_x_flow: Option<GeneratedToolpath>,
    pub tp_y_spiral: Option<GeneratedToolpath>,
    pub sim_x_critical: usize,
    pub sim_y_critical: usize,
    pub sim_x_removed_mm3: f64,
}

#[derive(Debug, Clone)]
pub struct RotaryRejectState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_cfg: Setup,
    pub resolved: ResolvedSetup,
    pub op: Operation,
    pub gen_err_msg: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SteppedCeilingState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_cfg: Setup,
    pub resolved: ResolvedSetup,
    pub op_2l_full: Operation,
    pub op_2l_low: Operation,
    pub op_4a_full: Operation,
    pub op_4a_low: Operation,
    pub pass_2l_full: usize,
    pub pass_2l_low: usize,
    pub pass_4a_full: usize,
    pub pass_4a_low: usize,
    pub sim_checks: Vec<CeilingSimMetric>,
}

#[derive(Debug, Clone)]
pub struct CeilingSimMetric {
    pub label: String,
    pub critical_count: usize,
    pub max_gouge_mm: f64,
    pub max_allowed_mm: f64,
}

#[derive(Debug, Clone)]
pub struct ChuckGuardCasesState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub cases: Vec<(Setup, Vec<SketchLayer>, Operation, String)>,
    pub results: Vec<(String, Option<String>)>,
}

#[derive(Debug, Clone)]
pub struct RotaryCuspQualityState {
    pub doc_4ax: CadDocument,
    pub stl_4ax: Vec<u8>,
    pub doc_2lin: CadDocument,
    pub stl_2lin: Vec<u8>,
    pub tool: Tool,
    pub setup_4ax_cfg: Setup,
    pub setup_2lin_cfg: Setup,
    pub resolved_4ax: ResolvedSetup,
    pub resolved_2lin: ResolvedSetup,
    pub op_4ax: Operation,
    pub op_2lin: Operation,
    pub gouge_tol_mm: f64,
    pub metrics_4ax: Option<RotaryZoneQualityMetrics>,
    pub metrics_2lin: Option<RotaryZoneQualityMetrics>,
}

#[derive(Debug, Clone)]
pub struct RotaryZoneQualityMetrics {
    pub critical_count: usize,
    pub critical_summary: String,
    pub sample_count: usize,
    pub rms_mm: f64,
    pub signed_bias_mm: f64,
    pub max_gouge_mm: f64,
    pub in_tol_pct: f64,
}

#[derive(Debug, Clone)]
pub struct RotaryMetrologyState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub tool: Tool,
    pub setup_cfg: Setup,
    pub resolved: ResolvedSetup,
    pub toolpath: GeneratedToolpath,
    pub op_name: String,
    pub tight_tol_mm: f64,
    pub loose_tol_mm: f64,
    pub report: Option<StockErrorReport>,
    pub tight_report: Option<StockErrorReport>,
    pub loose_report: Option<StockErrorReport>,
}

#[derive(Debug, Clone)]
pub struct RapidAvoidState {
    pub project: ProjectDocument,
    pub cad_doc: CadDocument,
    pub step_bytes: Vec<u8>,
    pub clamp_id: String,
    pub lifts_off: usize,
    pub lifts_on: usize,
    pub collision_off: bool,
    pub collision_on: bool,
}

#[derive(Debug, Clone)]
pub struct FixtureTrim25d3dState {
    pub project_25d: ProjectDocument,
    pub cad_25d: CadDocument,
    pub bytes_25d: Vec<u8>,
    pub project_3d: ProjectDocument,
    pub cad_3d: CadDocument,
    pub bytes_3d: Vec<u8>,
    pub checks: Vec<FixtureTrimSimCheck>,
}

#[derive(Debug, Clone)]
pub struct FixtureTrimSimCheck {
    pub label: String,
    pub fixture_collisions: usize,
    pub rapid_hits: usize,
    pub target_gouges: usize,
    pub check_target_gouges: bool,
    pub removed_volume_mm3: f64,
    pub min_expected_removed_mm3: f64,
}

#[derive(Debug, Clone)]
pub struct MultiOpKeepoutState {
    pub contour_rect_wcs: [f64; 4],
    pub contour_min_clr_mm: f64,
    pub contour_tp: Option<GeneratedToolpath>,
    pub vcarve_rect_wcs: [f64; 4],
    pub vcarve_min_clr_mm: f64,
    pub vcarve_flat_min_clr_mm: f64,
    pub vcarve_tp: Option<GeneratedToolpath>,
    pub vcarve_flat_tp: Option<GeneratedToolpath>,
    pub drill_total_holes: usize,
    pub drill_tp: Option<GeneratedToolpath>,
    pub deburr_rect_wcs: [f64; 4],
    pub deburr_min_clr_mm: f64,
    pub deburr_tp: Option<GeneratedToolpath>,
    pub waterline_rect_wcs: [f64; 4],
    pub waterline_tp: Option<GeneratedToolpath>,
    // Setup parameters saved for When step
    pub radial_clearance_mm: f64,
    pub contour_depth_mm: f64,
    pub vcarve_flat_depth_mm: f64,
}

#[derive(Debug, Clone)]
pub struct FullBlockedKeepoutState {
    pub doc: CadDocument,
    pub stl_bytes: Vec<u8>,
    pub setup_cfg: Setup,
    pub sketches: Vec<SketchLayer>,
    pub resolved: ResolvedSetup,
    pub op: Operation,
    pub tool: Tool,
    pub gen_err_msg: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RotaryAxialKeepoutState {
    pub excluded_half_x_mm: f64,
    pub safe_retract_z_min_mm: f64,
}

#[derive(Debug, Clone)]
pub struct IndexedFixtureAvoidState {
    pub clamp_half_xy_mm: f64,
    pub min_clearance_mm: f64,
}

#[derive(Debug, Clone)]
pub struct ReachCornerHoleState {
    pub doc_3d: CadDocument,
    pub step_bytes: Vec<u8>,
    pub fillet_face_id: FaceId,
    pub setup_3d: Setup,
    pub rs_3d: ResolvedSetup,
    pub sketch_2d: SketchLayer,
    pub setup_2d: Setup,
    pub rs_2d: ResolvedSetup,
    pub fillet_r_mm: f64,
    pub big_tool: Tool,
    pub small_tool: Tool,
    pub res_3d_big: Option<ReachAnalysisResult>,
    pub res_3d_small: Option<ReachAnalysisResult>,
    pub res_2d_big: Option<ReachAnalysisResult>,
    pub res_2d_small: Option<ReachAnalysisResult>,
}

#[derive(Debug, Clone)]
pub struct ReachDepthNeckState {
    pub doc: CadDocument,
    pub step_bytes: Vec<u8>,
    pub setup: Setup,
    pub rs: ResolvedSetup,
    pub pocket_depth_mm: f64,
    pub short_flute_tool: Tool,
    pub short_stickout_tool: Tool,
    pub relieved_tool: Tool,
    pub res_flute: Option<ReachAnalysisResult>,
    pub res_stickout: Option<ReachAnalysisResult>,
    pub res_relieved: Option<ReachAnalysisResult>,
}

#[derive(Debug, Clone)]
pub struct AdvisorPowerDepthState {
    pub air: MachineDefinition,
    pub z1: MachineDefinition,
    pub milo: MachineDefinition,
    pub facing_proj: ProjectDocument,
    pub reduced_stepdown_mm: f64,
    pub reduced_stepover_mm: f64,
    pub slotting_proj: ProjectDocument,
    pub rep_face_bad: Option<ProjectMachinabilityReport>,
    pub rep_face_ok: Option<ProjectMachinabilityReport>,
    pub rep_z1: Option<ProjectMachinabilityReport>,
    pub rep_milo: Option<ProjectMachinabilityReport>,
}

#[derive(Debug, Clone)]
pub struct AdvisorHelicalBoreState {
    pub machine: MachineDefinition,
    pub setup: Setup,
    pub sketches: Vec<SketchLayer>,
    pub rep_initial: Option<SetupMachinabilityReport>,
    pub rep_fixed: Option<SetupMachinabilityReport>,
}

/// Consolidated state stored on [`BddWorld`] for all 20 migrated scenarios.
#[derive(Debug, Default)]
pub struct RotaryKeepoutMigState {
    pub sim_both_engines: bool,
    pub rotary_2lin_axes: Option<Rotary2LinearAxesState>,
    pub wrap_pocket: Option<WrapPocketState>,
    pub indexed_four_flats: Option<IndexedFourFlatsState>,
    pub rotary_4ax_helical: Option<Rotary4AxisHelicalState>,
    pub rotary_reject: Option<RotaryRejectState>,
    pub stepped_ceiling: Option<SteppedCeilingState>,
    pub chuck_guard_cases: Option<ChuckGuardCasesState>,
    pub rotary_cusp_quality: Option<RotaryCuspQualityState>,
    pub rotary_metrology: Option<RotaryMetrologyState>,
    pub rapid_avoid: Option<RapidAvoidState>,
    pub fixture_trim_25d_3d: Option<FixtureTrim25d3dState>,
    pub multi_op_keepout: Option<MultiOpKeepoutState>,
    pub full_blocked_keepout: Option<FullBlockedKeepoutState>,
    pub rotary_axial_keepout: Option<RotaryAxialKeepoutState>,
    pub indexed_fixture_avoid: Option<IndexedFixtureAvoidState>,
    pub reach_corner_hole: Option<ReachCornerHoleState>,
    pub reach_depth_neck: Option<ReachDepthNeckState>,
    pub advisor_power_depth: Option<AdvisorPowerDepthState>,
    pub advisor_helical_bore: Option<AdvisorHelicalBoreState>,
}

// ── Step registration ────────────────────────────────────────────────────────────────────────────

pub fn register(reg: &mut StepRegistry) {
    // Shared reusable rotary stock simulation step
    reg.when(
        "I run 4th-axis rotary stock simulation for the setup",
        when_run_rotary_stock_simulation_for_setup,
    );

    // ── rotary_4axis_strategies.feature ────────────────────────────────────────────────────────
    reg.given(
        "a 2-linear-plus-rotary setup with a 3D rotary shaft inside cylindrical stock configured for continuous spiral and axial-parallel machining across rotary axes",
        given_rotary_2linear_axes,
    );
    reg.when(
        "I generate and simulate the 2-linear-plus-rotary toolpaths across rotary axes",
        when_gen_sim_rotary_2linear_axes,
    );
    reg.then(
        "every 2-linear-plus-rotary move stays locked to the rotary centerline and stock simulation removes material with zero collisions",
        then_rotary_2linear_axes_ok,
    );

    reg.given(
        "a 2-linear-plus-rotary setup with a wrapped 2D rectangular pocket sketch on cylindrical stock",
        given_wrapped_2d_pocket,
    );
    reg.then(
        "every wrapped pocket move stays locked to the rotary centerline, spans the expected rotary angle and cut radius, and simulates with zero collisions",
        then_wrapped_2d_pocket_ok,
    );

    reg.given(
        "a 4th-axis rotary setup with a 3D rotary shaft and indexed 3+1 pocket operations across all four shaft faces",
        given_indexed_four_flats,
    );
    reg.then(
        "every indexed operation emits its rotary index angle, retracts to rotary clearance at entry and exit, and simulates with zero collisions",
        then_indexed_four_flats_ok,
    );

    reg.given(
        "a simultaneous 4th-axis setup with a helical flute shaft configured for auto-tilt spiral and offset flowline machining across rotary axes",
        given_rotary_4axis_helical,
    );
    reg.when(
        "I generate and simulate the simultaneous 4th-axis helical flute toolpaths",
        when_gen_sim_rotary_4axis_helical,
    );
    reg.then(
        "the simultaneous 4th-axis passes move smoothly off the rotary centerline, honor the lateral offset, and simulate with zero collisions",
        then_rotary_4axis_helical_ok,
    );

    reg.given(
        "a centerline-locked 2-linear-plus-rotary setup containing a simultaneous 4th-axis operation",
        given_sim4ax_on_2linear_setup,
    );
    reg.when(
        "I attempt to generate toolpaths for the rotary setup",
        when_attempt_gen_rotary_reject,
    );
    reg.then(
        "rotary toolpath generation fails with an invalid rotary setup error",
        then_rotary_reject_invalid_setup,
    );

    reg.given(
        "a 4th-axis rotary setup with a stepped shaft configured with full stock-top and lowered outer radial top heights",
        given_stepped_shaft_ceiling,
    );
    reg.when(
        "I generate and simulate the rotary roughing operations at both radial top heights",
        when_gen_sim_stepped_ceiling,
    );
    reg.then(
        "lowering the outer radial top height reduces roughing passes for both rotary modes while remaining collision-free and gouge-free",
        then_stepped_ceiling_ok,
    );

    reg.given(
        "a 4th-axis rotary setup with wrapped and indexed operations intruding into the rotary chuck keep-out zone",
        given_chuck_intruding_wrapped_and_indexed,
    );
    reg.when(
        "I attempt to generate the chuck-intruding wrapped and indexed rotary toolpaths",
        when_attempt_gen_chuck_intruding,
    );
    reg.then(
        "every chuck-intruding rotary operation is rejected with a rotary chuck keep-out error",
        then_chuck_intruding_rejected,
    );

    reg.given(
        "a 4th-axis rotary setup with a wrapped 2D operation whose contour width exceeds a full circumference",
        given_wrap_over_360_setup,
    );
    reg.then(
        "the generated wrapped toolpath succeeds and emits a full-circumference overlap warning",
        then_wrap_over_360_warns,
    );

    reg.given(
        "4th-axis rotary setups configured for simultaneous and 2-linear-plus-rotary cusp-height finishing",
        given_rotary_cusp_finishing,
    );
    reg.when(
        "I generate and simulate the cusp-height rotary finishing toolpaths",
        when_gen_sim_rotary_cusp_finishing,
    );
    reg.then(
        "both rotary finishing simulations achieve zero collisions and stay within gouge and surface accuracy tolerances",
        then_rotary_cusp_finishing_ok,
    );

    reg.given(
        "a 4th-axis rotary setup with a 3D shaft target and a rotary turning operation",
        given_rotary_metrology_setup,
    );
    reg.when(
        "I run volumetric rotary stock simulation and evaluate metrology across tighter and looser tolerances",
        when_run_rotary_metrology_sweep,
    );
    reg.then(
        "rotary stock simulation reports finite per-operation surface metrology and in-tolerance coverage increases monotonically with looser tolerance",
        then_rotary_metrology_ok,
    );

    // ── keepout_and_fixture_avoidance.feature ──────────────────────────────────────────────────
    reg.given(
        "a setup with multiple drilled holes and a toe clamp positioned across the rapid path between holes",
        given_drill_holes_with_bridge_clamp,
    );
    reg.when(
        "I generate and simulate toolpaths with automatic rapid fixture avoidance disabled and then enabled",
        when_gen_sim_rapid_avoid_off_vs_on,
    );
    reg.then(
        "disabling automatic rapid fixture avoidance reports a fixture collision while enabling it lifts rapid moves cleanly with zero fixture collisions",
        then_rapid_avoid_off_vs_on_ok,
    );

    reg.given(
        "2.5D and 3D setups with workholding clamps overlapping the machining zone, a spoilboard beneath the stock, and Avoid All Setup Fixtures enabled",
        given_fixture_trimmed_25d_and_3d,
    );
    reg.when(
        "I generate and simulate the fixture-trimmed 2.5D and 3D setups",
        when_gen_sim_fixture_trimmed_25d_and_3d,
    );
    reg.then(
        "cutting passes avoid all clamps while ignoring the spoilboard beneath the stock and simulate with zero fixture collisions or target gouges",
        then_fixture_trimmed_25d_and_3d_ok,
    );

    reg.given(
        "contour, V-Carve, drilling, 3D surfacing, and 3D edge deburring operations paired with sketched keep-out regions",
        given_multi_op_keepout_scenarios,
    );
    reg.when(
        "I generate toolpaths for all keep-out protected operations",
        when_gen_multi_op_keepout,
    );
    reg.then(
        "every operation excludes cutting moves inside its inflated keep-out region, skips blocked holes with a warning, and cuts remaining unblocked areas",
        then_multi_op_keepout_ok,
    );

    reg.given(
        "a 3D surfacing operation whose keep-out region covers the entire machining area",
        given_fully_blocked_keepout_op,
    );
    reg.when(
        "I attempt to generate toolpaths for the fully blocked operation",
        when_attempt_gen_fully_blocked,
    );
    reg.then(
        "toolpath generation fails with an empty toolpath error",
        then_fully_blocked_empty_toolpath,
    );

    reg.given(
        "a 4th-axis rotary setup with a rotary axial keep-out band across the center of the workpiece",
        given_rotary_axial_keepout_setup,
    );
    reg.then(
        "rotary passes machine both sides of the axial keep-out band with safe radial retracts across the obstruction and zero collisions",
        then_rotary_axial_keepout_ok,
    );

    reg.given(
        "an indexed 3+1 rotary setup with a top-side workholding fixture and facing operations at opposite index angles with fixture avoidance enabled",
        given_indexed_fixture_avoid_setup,
    );
    reg.then(
        "the active-face indexed pass excludes the top-side fixture while the opposite-face indexed pass machines across the center unobstructed",
        then_indexed_fixture_avoid_ok,
    );

    // ── reach_and_machinability_advisor.feature ────────────────────────────────────────────────
    reg.given(
        "a 3D pocket with a tight concave corner fillet and a 2D sketch with rounded corners and a small hole",
        given_reach_corner_and_hole,
    );
    reg.when(
        "I inspect tool reach with an oversized flat endmill and then with a smaller flat endmill",
        when_inspect_reach_big_and_small,
    );
    reg.then(
        "tool reach inspection flags tight concave corners and the blocked hole for the oversized cutter and clears all reach issues for the smaller cutter",
        then_reach_corner_and_hole_ok,
    );

    reg.given(
        "a deep 3D pocket exceeding a standard cutter's flute length and stickout",
        given_reach_deep_pocket,
    );
    reg.when(
        "I inspect tool reach with a short-flute cutter, a short-stickout cutter, and a relieved-neck cutter",
        when_inspect_reach_depth_and_neck,
    );
    reg.then(
        "tool reach inspection flags a flute-length warning for the short-flute cutter, a critical stickout error for the short-stickout cutter, and zero issues for the relieved-neck cutter",
        then_reach_deep_pocket_ok,
    );

    reg.given(
        "a facing operation with excessive cut depth on a desktop router and a heavy slotting operation evaluated on both a lower-power machine and a higher-power mill",
        given_advisor_power_and_depth,
    );
    reg.when(
        "I run the Machinability Advisor across both machines and after reducing the facing cut depth",
        when_run_advisor_power_and_depth,
    );
    reg.then(
        "the Machinability Advisor flags spindle-power stall only on the lower-power machine and clears the facing hazard once cut depth is reduced",
        then_advisor_power_and_depth_ok,
    );

    reg.given(
        "a deep helical bore operation in aluminum without inner-arc feed compensation, with a full-depth finish pass, and without chip-clearing retracts",
        given_advisor_deep_helical_bore,
    );
    reg.when(
        "I run the Machinability Advisor on the deep helical bore and apply all recommended fixes",
        when_run_and_fix_deep_helical_bore,
    );
    reg.then(
        "the initial report flags inner-arc overload, full-depth finish, and chip-evacuation hazards, and applying the recommended fixes clears all hazards",
        then_advisor_deep_helical_bore_ok,
    );
}

// ── Shared helpers ───────────────────────────────────────────────────────────────────────────────

fn find_starter_ball(diameter_mm: f64) -> Result<Tool, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::BallEndmill { diameter_mm: d, .. } if (d - diameter_mm).abs() < 0.5
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "starter library missing ball endmill Ø{diameter_mm}"
            ))
        })
}

fn find_starter_flat(max_d: f64, min_d: f64) -> Result<Tool, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm: d, .. } if d >= min_d && d <= max_d
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "starter library missing flat endmill in [{min_d}, {max_d}] mm"
            ))
        })
}

fn make_flat_tool(id: &str, num: u32, d: f64, flute_len: f64, stickout: f64) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .unwrap_or_else(|| Tool {
            id: ToolId(id.to_string()),
            tool_number: num,
            length_offset_number: num,
            diameter_offset_number: num,
            name: format!("Flat Ø{d:.2}mm"),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Disabled,
            stickout_length_mm: stickout,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: d,
                flute_length_mm: flute_len,
                overall_length_mm: (stickout + 20.0).max(50.0),
                shank_diameter_mm: d,
                flutes: 3,
            },
            presets: Vec::new(),
        });
    t.id = ToolId(id.to_string());
    t.tool_number = num;
    t.length_offset_number = num;
    t.diameter_offset_number = num;
    t.name = format!("Flat Ø{d:.2}mm");
    t.stickout_length_mm = stickout;
    t.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: d,
        flute_length_mm: flute_len,
        overall_length_mm: (stickout + 20.0).max(50.0),
        shank_diameter_mm: d,
        flutes: 3,
    };
    t
}

fn make_ball_tool(id: &str, num: u32, d: f64, flute_len: f64, stickout: f64) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .unwrap_or_else(|| make_flat_tool(id, num, d, flute_len, stickout));
    t.id = ToolId(id.to_string());
    t.tool_number = num;
    t.length_offset_number = num;
    t.diameter_offset_number = num;
    t.name = format!("Ball Ø{d:.2}mm");
    t.stickout_length_mm = stickout;
    t.geometry = CutterGeometry::BallEndmill {
        diameter_mm: d,
        flute_length_mm: flute_len,
        overall_length_mm: (stickout + 20.0).max(50.0),
        shank_diameter_mm: d,
        flutes: 2,
    };
    t
}

fn make_vbit_tool(id: &str, num: u32, d: f64, angle_deg: f64) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .unwrap_or_else(|| make_flat_tool(id, num, d, 16.0, 30.0));
    t.id = ToolId(id.to_string());
    t.tool_number = num;
    t.length_offset_number = num;
    t.diameter_offset_number = num;
    t.name = format!("V-Bit Ø{d:.1}mm {angle_deg:.0}°");
    t.stickout_length_mm = 30.0;
    t.geometry = CutterGeometry::ChamferMill {
        diameter_mm: d,
        tip_diameter_mm: 0.2,
        included_angle_deg: angle_deg,
        flute_length_mm: 16.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: d,
        flutes: 2,
    };
    t
}

fn make_drill_tool(id: &str, num: u32, d: f64) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .unwrap_or_else(|| make_flat_tool(id, num, d, 30.0, 40.0));
    t.id = ToolId(id.to_string());
    t.tool_number = num;
    t.length_offset_number = num;
    t.diameter_offset_number = num;
    t.name = format!("Drill Ø{d:.1}mm");
    t.stickout_length_mm = 40.0;
    t.geometry = CutterGeometry::TwistDrill {
        diameter_mm: d,
        point_angle_deg: 118.0,
        flute_length_mm: 30.0,
        overall_length_mm: 65.0,
        shank_diameter_mm: d,
        flutes: 2,
    };
    t
}

fn make_relieved_neck_tool(
    d_mm: f64,
    neck_d_mm: f64,
    flute_mm: f64,
    neck_len_mm: f64,
    stickout_mm: f64,
) -> Tool {
    Tool {
        id: ToolId("relieved_neck".to_string()),
        tool_number: 2,
        length_offset_number: 2,
        diameter_offset_number: 2,
        name: "Relieved Neck Cutter".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: stickout_mm,
        geometry: CutterGeometry::LollipopEndmill {
            diameter_mm: d_mm,
            neck_diameter_mm: neck_d_mm,
            neck_length_mm: neck_len_mm,
            flute_length_mm: flute_mm,
            overall_length_mm: stickout_mm + 20.0,
            shank_diameter_mm: d_mm,
            flutes: 3,
        },
        presets: Vec::new(),
    }
}

fn make_rect_sketch(
    id: &str,
    name: &str,
    setup_id: &str,
    x_min: f64,
    y_min: f64,
    width: f64,
    height: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: format!("{id}_rect"),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::FrontLeft,
            x: ParamLength::from_mm(x_min),
            y: ParamLength::from_mm(y_min),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    sk
}

fn make_centered_rect_sketch(
    id: &str,
    name: &str,
    setup_id: &str,
    cx: f64,
    cy: f64,
    width: f64,
    height: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: format!("{id}_rect"),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(cx),
            y: ParamLength::from_mm(cy),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    sk
}

fn box_stl_bytes(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Vec<u8> {
    let v = [
        DVec3::new(x0, y0, z0),
        DVec3::new(x1, y0, z0),
        DVec3::new(x1, y1, z0),
        DVec3::new(x0, y1, z0),
        DVec3::new(x0, y0, z1),
        DVec3::new(x1, y0, z1),
        DVec3::new(x1, y1, z1),
        DVec3::new(x0, y1, z1),
    ];
    let quads = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 4, 7, 3],
        [1, 2, 6, 5],
    ];
    let mut tris = Vec::new();
    for [a, b, c, d] in quads {
        tris.push([v[a], v[b], v[c]]);
        tris.push([v[a], v[c], v[d]]);
    }
    let mut bytes = Vec::with_capacity(84 + tris.len() * 50);
    bytes.extend_from_slice(&[0u8; 80]);
    bytes.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for [a, b, c] in tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for p in [n, a, b, c] {
            bytes.extend_from_slice(&(p.x as f32).to_le_bytes());
            bytes.extend_from_slice(&(p.y as f32).to_le_bytes());
            bytes.extend_from_slice(&(p.z as f32).to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    bytes
}

fn build_rotary_lobe_stl_bytes(x0: f64, x1: f64, r_base: f64, r_amp: f64) -> Vec<u8> {
    let nx = 20usize;
    let nt = 36usize;
    let mut tris: Vec<[DVec3; 3]> = Vec::new();

    let pt = |ix: usize, it: usize| -> DVec3 {
        let u = ix as f64 / nx as f64;
        let x = x0 + u * (x1 - x0);
        let th = (it % nt) as f64 * (std::f64::consts::TAU / nt as f64);
        let r = r_base + r_amp * (0.5 + 0.5 * (2.0 * th).cos());
        DVec3::new(x, r * th.cos(), r * th.sin())
    };

    for ix in 0..nx {
        for it in 0..nt {
            let p00 = pt(ix, it);
            let p10 = pt(ix + 1, it);
            let p11 = pt(ix + 1, it + 1);
            let p01 = pt(ix, it + 1);
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }
    let c0 = DVec3::new(x0, 0.0, 0.0);
    let c1 = DVec3::new(x1, 0.0, 0.0);
    for it in 0..nt {
        tris.push([c0, pt(0, it + 1), pt(0, it)]);
        tris.push([c1, pt(nx, it), pt(nx, it + 1)]);
    }

    let mut bytes = Vec::with_capacity(84 + tris.len() * 50);
    bytes.extend_from_slice(&[0u8; 80]);
    bytes.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for [a, b, c] in tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for v in [n, a, b, c] {
            bytes.extend_from_slice(&(v.x as f32).to_le_bytes());
            bytes.extend_from_slice(&(v.y as f32).to_le_bytes());
            bytes.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    bytes
}

/// Builds a real manifold STEP L-plate of height `pocket_depth_mm` whose single concave interior
/// corner is a 90° vertical cylindrical fillet of radius `fillet_r_mm`, with zero sharp interior
/// corners and zero narrow opposing walls.
fn build_filleted_l_plate_step(
    file_name: &str,
    fillet_r_mm: f64,
    pocket_depth_mm: f64,
) -> Result<(CadDocument, Vec<u8>, FaceId), StepError> {
    let r = fillet_r_mm;
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let p0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let p1 = builder::vertex(Point3::new(40.0, 0.0, 0.0));
    let p2 = builder::vertex(Point3::new(40.0, 20.0, 0.0));
    let p3 = builder::vertex(Point3::new(20.0 + r, 20.0, 0.0));
    let p4 = builder::vertex(Point3::new(20.0, 20.0 + r, 0.0));
    let p5 = builder::vertex(Point3::new(20.0, 40.0, 0.0));
    let p6 = builder::vertex(Point3::new(0.0, 40.0, 0.0));

    let arc_mid = Point3::new(
        20.0 + r * (1.0 - inv_sqrt2),
        20.0 + r * (1.0 - inv_sqrt2),
        0.0,
    );
    let fillet_arc = builder::circle_arc(&p3, &p4, arc_mid);

    let wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        fillet_arc,
        builder::line(&p4, &p5),
        builder::line(&p5, &p6),
        builder::line(&p6, &p0),
    ]
    .into();
    let bottom_face: Face = builder::try_attach_plane(vec![wire])
        .map_err(|e| StepError::Execution(format!("attach L-plate bottom face: {e}")))?;
    let solid: Solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, pocket_depth_mm));
    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: file_name.to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    let step_text = CompleteStepDisplay::new(models, header).to_string();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step_text.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load filleted L-plate STEP: {e}")))?;
    let fillet_face_id = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm - fillet_r_mm).abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "filleted L-plate STEP missing concave R{fillet_r_mm:.2} cylinder face"
            ))
        })?
        .id;
    Ok((doc, step_text.into_bytes(), fillet_face_id))
}

fn make_single_setup_project(
    name: &str,
    model_file: Option<(&str, &[u8])>,
    setup: Setup,
    sketches: Vec<SketchLayer>,
    tools: Vec<Tool>,
    ops: Vec<Operation>,
) -> ProjectDocument {
    let mut project = ProjectDocument::new(name);
    if let Some((fname, bytes)) = model_file {
        let sha = compute_sha256_hex(bytes);
        project.models.push(ModelEntry::new("model_1", fname, &sha));
    }
    for t in &tools {
        project.ensure_tool_embedded(t);
    }
    let mut s = setup;
    s.operations = ops;
    project.setups = vec![s];
    project.sketches = sketches;
    project
}

fn count_cutting_samples_within_rect_clearance(
    tp: &GeneratedToolpath,
    rect: [f64; 4],
    min_clearance_mm: f64,
) -> usize {
    let [rx0, ry0, rx1, ry1] = rect;
    let mut hits = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let len = seg.length_mm();
        let steps = ((len / 0.25).ceil() as usize).clamp(2, 64);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            let dx = (rx0 - p.x).max(0.0).max(p.x - rx1);
            let dy = (ry0 - p.y).max(0.0).max(p.y - ry1);
            if dx.hypot(dy) < min_clearance_mm {
                hits += 1;
                break;
            }
        }
    }
    hits
}

// ── Public verification helpers (unit-tested negatively below) ───────────────────────────────────

/// Verifies every segment in `tp` stays strictly locked on the cross-axis centerline.
pub fn verify_rotary_centerline_lock(
    tp: &GeneratedToolpath,
    axis: RotaryAxisKind,
    center_wcs: DVec3,
    tol_mm: f64,
) -> Result<(), StepError> {
    if tp.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "rotary toolpath contains zero segments".to_string(),
        ));
    }
    for (idx, seg) in tp.segments_wcs.iter().enumerate() {
        let (d0, d1) = match axis {
            RotaryAxisKind::XAxis => (
                (seg.start_wcs.y - center_wcs.y).abs(),
                (seg.end_wcs.y - center_wcs.y).abs(),
            ),
            RotaryAxisKind::YAxis => (
                (seg.start_wcs.x - center_wcs.x).abs(),
                (seg.end_wcs.x - center_wcs.x).abs(),
            ),
            RotaryAxisKind::ZAxis => (
                (seg.start_wcs.x - center_wcs.x).hypot(seg.start_wcs.y - center_wcs.y),
                (seg.end_wcs.x - center_wcs.x).hypot(seg.end_wcs.y - center_wcs.y),
            ),
        };
        if d0 > tol_mm || d1 > tol_mm {
            return Err(StepError::Assertion(format!(
                "segment {idx} violated {axis:?} centerline lock: offsets ({d0:.6}, {d1:.6}) > {tol_mm}"
            )));
        }
    }
    Ok(())
}

/// Verifies an indexed 3+1 toolpath emits its index event, enters/exits at clearance Z,
/// and maintains a constant rotary angle on all segments.
pub fn verify_indexed_rotary_retract_and_angle(
    tp: &GeneratedToolpath,
    expected_angle_deg: f64,
    safe_z_wcs: f64,
) -> Result<(), StepError> {
    if !tp.events.iter().any(|e| {
        matches!(
            e,
            ClEvent::RotaryIndex { angle_deg, .. } if (angle_deg - expected_angle_deg).abs() < 1e-6
        )
    }) {
        return Err(StepError::Assertion(format!(
            "indexed toolpath missing RotaryIndex event for {expected_angle_deg:.2}°"
        )));
    }
    let first = tp
        .segments_wcs
        .first()
        .ok_or_else(|| StepError::Assertion("indexed toolpath has zero segments".to_string()))?;
    let last = tp
        .segments_wcs
        .last()
        .ok_or_else(|| StepError::Assertion("indexed toolpath has zero segments".to_string()))?;
    if first.start_wcs.z < safe_z_wcs - 1e-3 || last.end_wcs.z < safe_z_wcs - 1e-3 {
        return Err(StepError::Assertion(format!(
            "indexed toolpath entry/exit Z ({:.3}, {:.3}) fell below rotary clearance Z {safe_z_wcs:.3}",
            first.start_wcs.z, last.end_wcs.z
        )));
    }
    for (idx, seg) in tp.segments_wcs.iter().enumerate() {
        if (seg.start_rotary_deg - expected_angle_deg).abs() > 1e-6
            || (seg.end_rotary_deg - expected_angle_deg).abs() > 1e-6
        {
            return Err(StepError::Assertion(format!(
                "indexed segment {idx} rotary angle ({:.3}->{:.3}) diverged from {expected_angle_deg:.3}°",
                seg.start_rotary_deg, seg.end_rotary_deg
            )));
        }
    }
    Ok(())
}

/// Verifies no cutting segments enter the inflated keep-out rectangle `[rx0, ry0, rx1, ry1]`.
pub fn verify_no_cuts_inside_keepout_rect(
    label: &str,
    tp: &GeneratedToolpath,
    rect: [f64; 4],
    min_clearance_mm: f64,
) -> Result<(), StepError> {
    let hits = count_cutting_samples_within_rect_clearance(tp, rect, min_clearance_mm);
    if hits > 0 {
        return Err(StepError::Assertion(format!(
            "{label}: found {hits} cutting segment(s) inside keep-out rect {rect:?} (clearance {min_clearance_mm:.3} mm)"
        )));
    }
    Ok(())
}

/// Verifies a rotary toolpath stays outside the axial band `(-excluded_half_x, +excluded_half_x)`,
/// cuts both sides, and only crosses the band via rapid moves at `Z >= safe_retract_z_min`.
pub fn verify_rotary_axial_keepout_band(
    label: &str,
    tp: &GeneratedToolpath,
    excluded_half_x_mm: f64,
    safe_retract_z_min_mm: f64,
) -> Result<(), StepError> {
    let tol_x = excluded_half_x_mm - 0.05;
    let cross_x = excluded_half_x_mm - 0.5;
    let mut cut_left = false;
    let mut cut_right = false;
    let mut crossed_at_safe_z = false;

    for seg in &tp.segments_wcs {
        let x0 = seg.start_wcs.x;
        let x1 = seg.end_wcs.x;
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            if (x0 < -cross_x && x1 > cross_x) || (x0 > cross_x && x1 < -cross_x) {
                if seg.start_wcs.z < safe_retract_z_min_mm || seg.end_wcs.z < safe_retract_z_min_mm
                {
                    return Err(StepError::Assertion(format!(
                        "{label}: rapid across excluded band dropped below safe radial retract Z >= {safe_retract_z_min_mm:.2} (got {:.2} -> {:.2})",
                        seg.start_wcs.z, seg.end_wcs.z
                    )));
                }
                crossed_at_safe_z = true;
            }
        } else {
            let x_lo = x0.min(x1);
            let x_hi = x0.max(x1);
            if !(x_hi <= -tol_x || x_lo >= tol_x) {
                return Err(StepError::Assertion(format!(
                    "{label}: cutting segment [{x0:.2}..{x1:.2}] intruded into excluded axial band (-{excluded_half_x_mm:.2}, +{excluded_half_x_mm:.2})"
                )));
            }
            if x_hi <= -tol_x {
                cut_left = true;
            }
            if x_lo >= tol_x {
                cut_right = true;
            }
        }
    }
    if !(cut_left && cut_right) {
        return Err(StepError::Assertion(format!(
            "{label}: expected cuts on both sides of keep-out band (left={cut_left}, right={cut_right})"
        )));
    }
    if !crossed_at_safe_z {
        return Err(StepError::Assertion(format!(
            "{label}: expected safe radial rapid retract across excluded band"
        )));
    }
    Ok(())
}

/// Verifies machined-zone rotary surface accuracy metrics against tolerances.
pub fn verify_rotary_zone_quality_metrics(
    label: &str,
    m: &RotaryZoneQualityMetrics,
    max_rms_mm: f64,
    max_abs_bias_mm: f64,
    max_gouge_mm: f64,
    min_in_tol_pct: f64,
) -> Result<(), StepError> {
    if m.critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected 0 critical simulation errors, got {} ({})",
            m.critical_count, m.critical_summary
        )));
    }
    if m.sample_count < 10_000 {
        return Err(StepError::Assertion(format!(
            "{label}: insufficient machined-zone samples ({})",
            m.sample_count
        )));
    }
    if m.rms_mm > max_rms_mm {
        return Err(StepError::Assertion(format!(
            "{label}: RMS {:.4} mm exceeded {max_rms_mm:.4} mm",
            m.rms_mm
        )));
    }
    if m.signed_bias_mm.abs() >= max_abs_bias_mm {
        return Err(StepError::Assertion(format!(
            "{label}: |bias| {:.4} mm >= {max_abs_bias_mm:.4} mm",
            m.signed_bias_mm.abs()
        )));
    }
    if m.max_gouge_mm > max_gouge_mm {
        return Err(StepError::Assertion(format!(
            "{label}: max_gouge {:.4} mm exceeded {max_gouge_mm:.4} mm",
            m.max_gouge_mm
        )));
    }
    if m.in_tol_pct < min_in_tol_pct {
        return Err(StepError::Assertion(format!(
            "{label}: in-tolerance coverage {:.1}% fell below {min_in_tol_pct:.1}%",
            m.in_tol_pct
        )));
    }
    Ok(())
}

/// Verifies monotonic in-tolerance surface coverage when tolerance is loosened.
pub fn verify_monotonic_tolerance_coverage(
    tight: &StockErrorReport,
    loose: &StockErrorReport,
) -> Result<(), StepError> {
    if loose.in_tolerance_surface_pct + 1e-6 < tight.in_tolerance_surface_pct {
        return Err(StepError::Assertion(format!(
            "loose tolerance coverage ({:.2}%) dropped below tight tolerance coverage ({:.2}%)",
            loose.in_tolerance_surface_pct, tight.in_tolerance_surface_pct
        )));
    }
    Ok(())
}

// ── Shared reusable rotary stock simulation step ─────────────────────────────────────────────────

fn when_run_rotary_stock_simulation_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let engines: &[SimEngineKind] = if world.rotary_keepout_mig.sim_both_engines {
        &[SimEngineKind::Heightmap, SimEngineKind::TriDexel]
    } else {
        &[SimEngineKind::Heightmap]
    };

    let mut results = Vec::with_capacity(engines.len());
    for &engine in engines {
        let req = DriverSimSetupRequest::new(
            project,
            world.active_setup_idx,
            cad_doc,
            world.cad_revision,
            &world.toolpath_cache,
            model_ref,
            SimResolution::Standard,
            engine,
            SimVerificationConfig::default(),
        );
        let sim = world.driver.simulate_setup(req)?;
        results.push(sim);
    }
    world.mark_driver_exercised();
    world.driver_sim_results = results;
    Ok(())
}

// ── Scenario R1: 2-linear-plus-rotary across X and Y axes ────────────────────────────────────────

fn given_rotary_2linear_axes(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let ball_6mm = find_starter_ball(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.0, 44.0, 0.5);
    let clearance_offset = world
        .rng
        .f64_step("clearance_radial_offset_mm", 10.0, 14.0, 1.0);
    let spiral_stepover = world.rng.f64_step("spiral_stepover_mm", 1.5, 2.0, 0.25);
    let stepdown = world.rng.f64_step("max_stepdown_mm", 2.5, 3.5, 0.5);

    let mut setup_x = Setup::new("setup_rot_x", "Rotary Shaft X/A", WorkOffsetSlot::G54);
    setup_x.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup_x.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_x.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_x.rotary.axis = RotaryAxisKind::XAxis;
    setup_x.rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset);
    let resolved_x = setup_x
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup_x: {e}")))?;

    let mut setup_y = Setup::new("setup_rot_y", "Rotary Shaft Y/B", WorkOffsetSlot::G54);
    setup_y.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 1,
        extra_z_rot_deg: 0.0,
    };
    setup_y.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup_y.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_y.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_y.rotary.axis = RotaryAxisKind::YAxis;
    setup_y.rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset);
    let resolved_y = setup_y
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup_y: {e}")))?;

    let mut op_spiral = Operation::new(
        "op_rot_spiral",
        "Rotary Spiral",
        OperationKind::Rotary2Linear,
    );
    op_spiral.tool_id = Some(ball_6mm.id.clone());
    op_spiral.passes.multiple_depths = true;
    op_spiral.passes.max_stepdown = ParamLength::from_mm(stepdown);
    if let StrategyParams::Rotary2Linear(p) = op_spiral.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.stepover = ParamLength::from_mm(spiral_stepover);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
        p.angular_sample_deg = 5.0;
        p.axial_sample_step = ParamLength::from_mm(1.0);
    }

    let mut op_axial = Operation::new(
        "op_rot_axial",
        "Rotary Axial Parallel",
        OperationKind::Rotary2Linear,
    );
    op_axial.tool_id = Some(ball_6mm.id.clone());
    if let StrategyParams::Rotary2Linear(p) = op_axial.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.stepover = ParamLength::from_mm(3.0);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
        p.angular_sample_deg = 5.0;
        p.axial_sample_step = ParamLength::from_mm(1.0);
    }

    world.rotary_keepout_mig.rotary_2lin_axes = Some(Rotary2LinearAxesState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_x_cfg: setup_x,
        setup_y_cfg: setup_y,
        setup_x: resolved_x,
        setup_y: resolved_y,
        op_spiral,
        op_axial,
        tp_x_spiral: None,
        tp_x_axial: None,
        tp_y_spiral: None,
        sim_x_critical: 0,
        sim_y_critical: 0,
        sim_x_removed_mm3: 0.0,
        sim_y_removed_mm3: 0.0,
    });
    Ok(())
}

fn when_gen_sim_rotary_2linear_axes(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rotary_2lin_axes
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_2lin_axes".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));

    let mut proj_x = make_single_setup_project(
        "Rotary 2Lin X",
        model_ref,
        st.setup_x_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone(), st.op_axial.clone()],
    );
    let mut cache_x = ToolpathCache::new(16);
    let out_x = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_x,
        cad_doc: &st.doc,
        cad_revision: 1,
        cache: &mut cache_x,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_x.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 2-linear X failed: {:?}",
            out_x.errors
        )));
    }
    let (_, tp_x_spiral) = cache_x
        .get_for_operation(&proj_x, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let (_, tp_x_axial) = cache_x
        .get_for_operation(&proj_x, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_axial".to_string()))?;
    let sim_x = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &proj_x,
        0,
        &st.doc,
        1,
        &cache_x,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;

    let mut proj_y = make_single_setup_project(
        "Rotary 2Lin Y",
        model_ref,
        st.setup_y_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone()],
    );
    let mut cache_y = ToolpathCache::new(16);
    let out_y = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_y,
        cad_doc: &st.doc,
        cad_revision: 1,
        cache: &mut cache_y,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_y.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 2-linear Y failed: {:?}",
            out_y.errors
        )));
    }
    let (_, tp_y_spiral) = cache_y
        .get_for_operation(&proj_y, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;
    let sim_y = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &proj_y,
        0,
        &st.doc,
        1,
        &cache_y,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();

    st.sim_x_critical = sim_x.critical_error_count;
    st.sim_y_critical = sim_y.critical_error_count;
    st.sim_x_removed_mm3 = sim_x.removed_volume_mm3;
    st.sim_y_removed_mm3 = sim_y.removed_volume_mm3;
    st.tp_x_spiral = Some((*tp_x_spiral).clone());
    st.tp_x_axial = Some((*tp_x_axial).clone());
    st.tp_y_spiral = Some((*tp_y_spiral).clone());
    world.rotary_keepout_mig.rotary_2lin_axes = Some(st);
    Ok(())
}

fn then_rotary_2linear_axes_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_2lin_axes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_2lin_axes".to_string()))?;
    let rot_x = st
        .setup_x
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_x.rotary".to_string()))?;
    let rot_y = st
        .setup_y
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_y.rotary".to_string()))?;
    let tp_xs = st
        .tp_x_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let tp_xa = st
        .tp_x_axial
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_axial".to_string()))?;
    let tp_ys = st
        .tp_y_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;

    if tp_xs.segments_wcs.len() <= 150 {
        return Err(StepError::Assertion(format!(
            "spiral should produce dense rotary motion, got {}",
            tp_xs.segments_wcs.len()
        )));
    }
    verify_rotary_centerline_lock(tp_xs, RotaryAxisKind::XAxis, rot_x.center_wcs, 1e-9)?;
    verify_rotary_centerline_lock(tp_xa, RotaryAxisKind::XAxis, rot_x.center_wcs, 1e-9)?;
    verify_rotary_centerline_lock(tp_ys, RotaryAxisKind::YAxis, rot_y.center_wcs, 1e-9)?;

    if st.sim_x_critical != 0 || st.sim_y_critical != 0 {
        return Err(StepError::Assertion(format!(
            "2-linear-plus-rotary simulation reported critical errors (X={}, Y={})",
            st.sim_x_critical, st.sim_y_critical
        )));
    }
    if st.sim_x_removed_mm3 <= 1_200.0 || st.sim_y_removed_mm3 <= 1_000.0 {
        return Err(StepError::Assertion(format!(
            "expected substantial rotary stock removal (X={:.1}, Y={:.1} mm³)",
            st.sim_x_removed_mm3, st.sim_y_removed_mm3
        )));
    }
    Ok(())
}

// ── Scenario R2: Wrapped 2D rectangular pocket ───────────────────────────────────────────────────

fn given_wrapped_2d_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let wrap_r = world.rng.f64_step("wrap_radius_mm", 18.0, 23.0, 1.0);
    let pocket_w = world.rng.f64_step("pocket_axial_w_mm", 18.0, 26.0, 2.0);
    let pocket_h = world.rng.f64_step("pocket_arc_h_mm", 16.0, 22.0, 2.0);
    let pocket_depth = world.rng.f64_step("pocket_depth_mm", 1.5, 2.5, 0.5);
    let clr_offset = world.rng.f64_step("clearance_offset_mm", 8.0, 12.0, 1.0);

    let flat_small = find_starter_flat(3.9, 1.0)?;
    let tool_r = 0.5 * flat_small.geometry.cutting_diameter_mm();

    let mut project = ProjectDocument::new("Wrapped Cylinder Pocket");
    project.tools.push(flat_small.clone());
    let setup = &mut project.setups[0];
    setup.id = "setup_wrap_2d".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(2.0 * wrap_r),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);

    let sk = make_centered_rect_sketch(
        "sk_wrap_slot",
        "Wrap Slot",
        &setup.id,
        0.0,
        0.0,
        pocket_w,
        pocket_h,
    );
    project.sketches.push(sk);

    let mut op = Operation::new("op_wrap_pocket", "Wrapped Slot", OperationKind::Pocket2D);
    op.tool_id = Some(flat_small.id.clone());
    op.selections.push(GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_wrap_slot".to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -pocket_depth);
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(wrap_r),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    project.setups[0].operations.push(op);

    let cad_doc = CadDocument::empty();
    let resolved = project.setups[0]
        .resolve_with_sketches(&cad_doc, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve wrap setup: {e}")))?;
    let resolved_rotary = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("missing resolved rotary config".to_string()))?;

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.rotary_keepout_mig.sim_both_engines = false;
    world.rotary_keepout_mig.wrap_pocket = Some(WrapPocketState {
        wrap_radius_mm: wrap_r,
        pocket_arc_height_mm: pocket_h,
        pocket_depth_mm: pocket_depth,
        tool_radius_mm: tool_r,
        resolved_rotary,
    });
    Ok(())
}

fn then_wrapped_2d_pocket_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .rotary_keepout_mig
        .wrap_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wrap_pocket".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("wrapped pocket toolpath".to_string()))?;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("wrapped pocket sim".to_string()))?;

    verify_rotary_centerline_lock(
        &tp,
        RotaryAxisKind::XAxis,
        st.resolved_rotary.center_wcs,
        1e-9,
    )?;

    let mut min_deg = f64::INFINITY;
    let mut max_deg = f64::NEG_INFINITY;
    let mut min_r = f64::INFINITY;
    for seg in &tp.segments_wcs {
        min_deg = min_deg.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
        max_deg = max_deg.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
        min_r = min_r
            .min(seg.start_wcs.z - st.resolved_rotary.center_wcs.z)
            .min(seg.end_wcs.z - st.resolved_rotary.center_wcs.z);
    }

    let expected_deg =
        ((0.5 * st.pocket_arc_height_mm - st.tool_radius_mm) / st.wrap_radius_mm).to_degrees();
    if (max_deg - expected_deg).abs() >= 1.2 || (min_deg + expected_deg).abs() >= 1.2 {
        return Err(StepError::Assertion(format!(
            "expected wrapped angular span ±{expected_deg:.2}°, got [{min_deg:.2}°, {max_deg:.2}°]"
        )));
    }
    let expected_floor_r = st.wrap_radius_mm - st.pocket_depth_mm;
    if (min_r - expected_floor_r).abs() >= 0.06 {
        return Err(StepError::Assertion(format!(
            "expected wrapped cut floor radius {expected_floor_r:.3} mm, got {min_r:.3} mm"
        )));
    }
    if sim.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "wrapped pocket simulation reported {} critical error(s): {:?}",
            sim.critical_error_count, sim.diagnostics
        )));
    }
    if sim.removed_volume_mm3 <= 300.0 {
        return Err(StepError::Assertion(format!(
            "expected > 300 mm³ removed by wrapped pocket, got {:.1}",
            sim.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Scenario R3: Indexed 3+1 across four shaft faces ─────────────────────────────────────────────

fn given_indexed_four_flats(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let cad_doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat(6.5, 5.5)?;

    let clr_offset = world.rng.f64_step("clearance_offset_mm", 10.0, 14.0, 1.0);
    let stepdown = world.rng.f64_step("stepdown_mm", 1.8, 2.4, 0.2);
    let cut_depth = world.rng.f64_step("flat_cut_depth_mm", 4.4, 5.0, 0.2);

    let mut project = ProjectDocument::new("Indexed Four Flats");
    let sha = compute_sha256_hex(&stl);
    project
        .models
        .push(ModelEntry::new("model_1", "rotary_shaft.stl", &sha));
    world.set_primary_model_bytes("rotary_shaft.stl", stl);
    project.tools.push(flat_6mm.clone());
    let setup = &mut project.setups[0];
    setup.id = "setup_idx_3p1".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);

    let sk = make_centered_rect_sketch(
        "sk_flats",
        "Wrench Flats",
        &setup.id,
        -15.5,
        0.0,
        18.0,
        36.0,
    );
    project.sketches.push(sk);

    let angles = vec![0.0_f64, 90.0, 180.0, 270.0];
    for (idx, &angle_deg) in angles.iter().enumerate() {
        let mut op = Operation::new(
            format!("op_flat_{idx}"),
            format!("Indexed Flat {angle_deg:.0}°"),
            OperationKind::Pocket2D,
        );
        op.tool_id = Some(flat_6mm.id.clone());
        op.selections.push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_flats".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.5);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(stepdown);
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        project.setups[0].operations.push(op);
    }

    let resolved = project.setups[0]
        .resolve_with_sketches(&cad_doc, &project.sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve indexed setup: {e}")))?;
    let rot = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("missing resolved rotary".to_string()))?;
    let safe_z = rot.center_wcs.z + rot.clearance_radius_mm;

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.rotary_keepout_mig.sim_both_engines = false;
    world.rotary_keepout_mig.indexed_four_flats = Some(IndexedFourFlatsState {
        expected_angles_deg: angles,
        safe_z_wcs: safe_z,
    });
    Ok(())
}

fn then_indexed_four_flats_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .rotary_keepout_mig
        .indexed_four_flats
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed_four_flats".to_string()))?;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("indexed sim".to_string()))?;

    for (idx, &angle_deg) in st.expected_angles_deg.iter().enumerate() {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, 0, idx, world.cad_revision)
            .ok_or_else(|| StepError::MissingState(format!("indexed op {idx} toolpath")))?;
        verify_indexed_rotary_retract_and_angle(&tp, angle_deg, st.safe_z_wcs)?;
    }

    if sim.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "indexed 3+1 simulation reported {} critical error(s): {:?}",
            sim.critical_error_count, sim.diagnostics
        )));
    }
    if sim.removed_volume_mm3 <= 2_500.0 {
        return Err(StepError::Assertion(format!(
            "expected substantial removal across four indexed flats, got {:.1} mm³",
            sim.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Scenario R4: Simultaneous 4th-axis off-centerline helical flutes ─────────────────────────────

fn given_rotary_4axis_helical(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_helical_flute_shaft_stl_bytes();
    let doc = load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load helical flute shaft: {e}")))?;
    let ball_6mm = find_starter_ball(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.5, 43.5, 0.5);
    let max_tilt = world.rng.f64_step("max_tilt_deg", 16.0, 20.0, 1.0);
    let lateral_off = world.rng.f64_step("lateral_offset_mm", 2.0, 3.0, 0.25);
    let stepover = world.rng.f64_step("spiral_stepover_mm", 1.8, 2.2, 0.2);
    let clr_offset = world.rng.f64_step("clearance_offset_mm", 10.0, 14.0, 1.0);

    let mut setup_x = Setup::new("s_4ax_x", "Simultaneous 4-Axis X/A", WorkOffsetSlot::G54);
    setup_x.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_x.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_x.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_x.rotary.axis = RotaryAxisKind::XAxis;
    setup_x.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
    let resolved_x = setup_x
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax setup_x: {e}")))?;

    let mut setup_y = Setup::new("s_4ax_y", "Simultaneous 4-Axis Y/B", WorkOffsetSlot::G54);
    setup_y.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 1,
        extra_z_rot_deg: 0.0,
    };
    setup_y.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_y.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_y.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_y.rotary.axis = RotaryAxisKind::YAxis;
    setup_y.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
    let resolved_y = setup_y
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax setup_y: {e}")))?;

    let mut op_spiral = Operation::new(
        "op_4ax_spiral",
        "Simultaneous 4-Axis Spiral",
        OperationKind::Rotary4AxisSim,
    );
    op_spiral.tool_id = Some(ball_6mm.id.clone());
    op_spiral.passes.multiple_depths = true;
    op_spiral.passes.max_stepdown = ParamLength::from_mm(3.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_spiral.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = max_tilt;
        p.tilt_smoothing_window = 3;
        p.stepover = ParamLength::from_mm(stepover);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
    }

    let mut op_flow = Operation::new(
        "op_4ax_flow",
        "Simultaneous 4-Axis Flowline",
        OperationKind::Rotary4AxisSim,
    );
    op_flow.tool_id = Some(ball_6mm.id.clone());
    op_flow.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_flow.strategy_mut() {
        p.pattern = Rotary4AxisPattern::HelicalFlowline;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.tilt_mode = RotaryTiltMode::FixedLateralOffset;
        p.lateral_offset = ParamLength::from_mm(lateral_off);
        p.stepover = ParamLength::from_mm(4.0);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
    }

    world.rotary_keepout_mig.rotary_4ax_helical = Some(Rotary4AxisHelicalState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_x_cfg: setup_x,
        setup_y_cfg: setup_y,
        setup_x: resolved_x,
        setup_y: resolved_y,
        op_spiral,
        op_flow,
        lateral_offset_mm: lateral_off,
        tp_x_spiral: None,
        tp_x_flow: None,
        tp_y_spiral: None,
        sim_x_critical: 0,
        sim_y_critical: 0,
        sim_x_removed_mm3: 0.0,
    });
    Ok(())
}

fn when_gen_sim_rotary_4axis_helical(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rotary_4ax_helical
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_4ax_helical".to_string()))?;

    let model_ref = Some(("helical_flute_shaft.stl", st.stl_bytes.as_slice()));

    let mut proj_x = make_single_setup_project(
        "Rotary 4Ax X",
        model_ref,
        st.setup_x_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone(), st.op_flow.clone()],
    );
    let mut cache_x = ToolpathCache::new(16);
    let out_x = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_x,
        cad_doc: &st.doc,
        cad_revision: 1,
        cache: &mut cache_x,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_x.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 4ax X failed: {:?}",
            out_x.errors
        )));
    }
    let (_, tp_x_spiral) = cache_x
        .get_for_operation(&proj_x, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let (_, tp_x_flow) = cache_x
        .get_for_operation(&proj_x, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_x_flow".to_string()))?;
    let sim_x = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &proj_x,
        0,
        &st.doc,
        1,
        &cache_x,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;

    let mut proj_y = make_single_setup_project(
        "Rotary 4Ax Y",
        model_ref,
        st.setup_y_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_spiral.clone()],
    );
    let mut cache_y = ToolpathCache::new(16);
    let out_y = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_y,
        cad_doc: &st.doc,
        cad_revision: 1,
        cache: &mut cache_y,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_y.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 4ax Y failed: {:?}",
            out_y.errors
        )));
    }
    let (_, tp_y_spiral) = cache_y
        .get_for_operation(&proj_y, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;
    let sim_y = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &proj_y,
        0,
        &st.doc,
        1,
        &cache_y,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();

    st.sim_x_critical = sim_x.critical_error_count;
    st.sim_y_critical = sim_y.critical_error_count;
    st.sim_x_removed_mm3 = sim_x.removed_volume_mm3;
    st.tp_x_spiral = Some((*tp_x_spiral).clone());
    st.tp_x_flow = Some((*tp_x_flow).clone());
    st.tp_y_spiral = Some((*tp_y_spiral).clone());
    world.rotary_keepout_mig.rotary_4ax_helical = Some(st);
    Ok(())
}

fn then_rotary_4axis_helical_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_4ax_helical
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_4ax_helical".to_string()))?;
    let rot_x = st
        .setup_x
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_x.rotary".to_string()))?;
    let rot_y = st
        .setup_y
        .rotary
        .ok_or_else(|| StepError::MissingState("setup_y.rotary".to_string()))?;
    let tp_xs = st
        .tp_x_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_spiral".to_string()))?;
    let tp_xf = st
        .tp_x_flow
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_x_flow".to_string()))?;
    let tp_ys = st
        .tp_y_spiral
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tp_y_spiral".to_string()))?;

    let mut max_abs_y = 0.0_f64;
    let mut max_dy_cut = 0.0_f64;
    for seg in &tp_xs.segments_wcs {
        max_abs_y = max_abs_y
            .max((seg.start_wcs.y - rot_x.center_wcs.y).abs())
            .max((seg.end_wcs.y - rot_x.center_wcs.y).abs());
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            max_dy_cut = max_dy_cut.max((seg.end_wcs.y - seg.start_wcs.y).abs());
        }
    }
    if max_abs_y <= 1.2 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis X/A auto-tilt did not move off centerline: max |Y|={max_abs_y:.3}"
        )));
    }
    if max_dy_cut >= 2.5 {
        return Err(StepError::Assertion(format!(
            "smoothed cross-axis step too abrupt: max |dY|={max_dy_cut:.3}"
        )));
    }

    let expected_y = rot_x.center_wcs.y + st.lateral_offset_mm;
    if !tp_xf
        .segments_wcs
        .iter()
        .all(|s| (s.start_wcs.y - expected_y).abs() < 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "fixed lateral offset flowline did not stay at Y={expected_y:.3}"
        )));
    }

    let max_abs_x = tp_ys
        .segments_wcs
        .iter()
        .map(|s| {
            (s.start_wcs.x - rot_y.center_wcs.x)
                .abs()
                .max((s.end_wcs.x - rot_y.center_wcs.x).abs())
        })
        .fold(0.0_f64, f64::max);
    if max_abs_x <= 1.2 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis Y/B auto-tilt did not move off centerline: max |X|={max_abs_x:.3}"
        )));
    }

    if st.sim_x_critical != 0 || st.sim_y_critical != 0 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4-axis simulation reported critical errors (X={}, Y={})",
            st.sim_x_critical, st.sim_y_critical
        )));
    }
    if st.sim_x_removed_mm3 <= 2_000.0 {
        return Err(StepError::Assertion(format!(
            "expected substantial helical flute removal, got {:.1} mm³",
            st.sim_x_removed_mm3
        )));
    }
    Ok(())
}

// ── Scenario R5: Simultaneous 4th-axis rejected on 2-linear-plus-rotary setup ────────────────────

fn given_sim4ax_on_2linear_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_helical_flute_shaft_stl_bytes();
    let doc = load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load helical shaft: {e}")))?;
    let ball_6mm = find_starter_ball(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 40.0, 46.0, 1.0);
    let use_y = world.rng.bool_choice("use_y_rotary_axis");

    let mut setup = Setup::new("s_2lin_reject", "2-Linear Only", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: if use_y { StockAxis::Y } else { StockAxis::X },
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup.rotary.axis = if use_y {
        RotaryAxisKind::YAxis
    } else {
        RotaryAxisKind::XAxis
    };
    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 2-linear setup: {e}")))?;

    let mut op = Operation::new(
        "op_4ax_reject",
        "Simultaneous 4-Axis Spiral",
        OperationKind::Rotary4AxisSim,
    );
    op.tool_id = Some(ball_6mm.id.clone());
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
    }

    world.rotary_keepout_mig.rotary_reject = Some(RotaryRejectState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_cfg: setup,
        resolved,
        op,
        gen_err_msg: None,
    });
    Ok(())
}

fn when_attempt_gen_rotary_reject(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rotary_reject
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_reject".to_string()))?;
    let model_ref = Some(("helical_flute_shaft.stl", st.stl_bytes.as_slice()));
    let mut proj = make_single_setup_project(
        "Rotary Reject",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op.clone()],
    );
    let mut cache = ToolpathCache::new(8);
    let out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj,
        cad_doc: &st.doc,
        cad_revision: 1,
        cache: &mut cache,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    st.gen_err_msg = out.errors.into_iter().next().map(|(_, m)| m);
    world.rotary_keepout_mig.rotary_reject = Some(st);
    Ok(())
}

fn then_rotary_reject_invalid_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_reject
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_reject".to_string()))?;
    match st.gen_err_msg.as_deref() {
        Some(msg)
            if msg
                .to_ascii_lowercase()
                .contains("invalid 4th-axis rotary configuration")
                || msg.to_ascii_lowercase().contains("simultaneous") =>
        {
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected InvalidRotarySetup error, got {other:?}"
        ))),
    }
}

// ── Scenario R6: Lowering outer radial top height on stepped rotary shaft ────────────────────────

fn given_stepped_shaft_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let ball_6mm = find_starter_ball(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 42.0, 44.0, 0.5);
    let lowered_r = world.rng.f64_step("lowered_top_radius_mm", 16.0, 17.5, 0.5);
    let stepdown = world.rng.f64_step("stepdown_mm", 1.8, 2.2, 0.2);

    let mut setup = Setup::new("setup_ceil", "Stepped Shaft Ceiling", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve stepped ceiling setup: {e}")))?;

    let groove_boundary = RotaryAxialBoundaryConfig {
        axial_boundary_mode: RotaryAxialBoundaryMode::ExplicitRange,
        explicit_u_start: ParamLength::from_mm(-2.0),
        explicit_u_end: ParamLength::from_mm(7.0),
        ..Default::default()
    };

    let mut op_2l_full =
        Operation::new("op_2l_full", "2Lin Full Top", OperationKind::Rotary2Linear);
    op_2l_full.tool_id = Some(ball_6mm.id.clone());
    op_2l_full.passes.multiple_depths = true;
    op_2l_full.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op_2l_full.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    if let StrategyParams::Rotary2Linear(p) = op_2l_full.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.stepover = ParamLength::from_mm(2.0);
        p.axial_boundary = groove_boundary.clone();
    }
    let mut op_2l_low = op_2l_full.clone();
    op_2l_low.id = "op_2l_low".to_string();
    op_2l_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);

    let mut op_4a_full =
        Operation::new("op_4a_full", "4Ax Full Top", OperationKind::Rotary4AxisSim);
    op_4a_full.tool_id = Some(ball_6mm.id.clone());
    op_4a_full.passes.multiple_depths = true;
    op_4a_full.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op_4a_full.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_4a_full.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::SimultaneousSpiral,
        tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
        stepover: ParamLength::from_mm(2.0),
        axial_boundary: groove_boundary,
        ..Default::default()
    }));
    let mut op_4a_low = op_4a_full.clone();
    op_4a_low.id = "op_4a_low".to_string();
    op_4a_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);

    world.rotary_keepout_mig.stepped_ceiling = Some(SteppedCeilingState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_cfg: setup,
        resolved,
        op_2l_full,
        op_2l_low,
        op_4a_full,
        op_4a_low,
        pass_2l_full: 0,
        pass_2l_low: 0,
        pass_4a_full: 0,
        pass_4a_low: 0,
        sim_checks: Vec::new(),
    });
    Ok(())
}

fn when_gen_sim_stepped_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .stepped_ceiling
        .take()
        .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    let mut proj_all = make_single_setup_project(
        "Stepped Ceiling Gen",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![
            st.op_2l_full.clone(),
            st.op_2l_low.clone(),
            st.op_4a_full.clone(),
            st.op_4a_low.clone(),
        ],
    );
    let mut cache_all = ToolpathCache::new(16);
    let out_all = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_all,
        cad_doc: &st.doc,
        cad_revision: 1,
        cache: &mut cache_all,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_all.is_ok() {
        return Err(StepError::Execution(format!(
            "gen stepped ceiling failed: {:?}",
            out_all.errors
        )));
    }
    let (_, tp_2l_full) = cache_all
        .get_for_operation(&proj_all, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_2l_full".to_string()))?;
    let (_, tp_2l_low) = cache_all
        .get_for_operation(&proj_all, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_2l_low".to_string()))?;
    let (_, tp_4a_full) = cache_all
        .get_for_operation(&proj_all, 0, 2, 1)
        .ok_or_else(|| StepError::MissingState("tp_4a_full".to_string()))?;
    let (_, tp_4a_low) = cache_all
        .get_for_operation(&proj_all, 0, 3, 1)
        .ok_or_else(|| StepError::MissingState("tp_4a_low".to_string()))?;

    st.pass_2l_full = tp_2l_full.stats.pass_count;
    st.pass_2l_low = tp_2l_low.stats.pass_count;
    st.pass_4a_full = tp_4a_full.stats.pass_count;
    st.pass_4a_low = tp_4a_low.stats.pass_count;
    st.sim_checks.clear();

    for (label, op) in [
        ("2-linear lowered ceiling", st.op_2l_low.clone()),
        ("4-axis lowered ceiling", st.op_4a_low.clone()),
    ] {
        let mut proj_sim = make_single_setup_project(
            label,
            model_ref,
            st.setup_cfg.clone(),
            Vec::new(),
            vec![st.tool.clone()],
            vec![op],
        );
        let mut cache_sim = ToolpathCache::new(8);
        if world.driver_kind == crate::driver::DriverKind::InProcess {
            let _ = world.driver.generate_project(DriverGenerateRequest {
                project: &mut proj_sim,
                cad_doc: &st.doc,
                cad_revision: 1,
                cache: &mut cache_sim,
                model_bytes: model_ref,
                setup_filter: None,
                op_filter: None,
            })?;
        }
        for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
            let sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
                &proj_sim,
                0,
                &st.doc,
                1,
                &cache_sim,
                model_ref,
                SimResolution::Standard,
                engine,
                SimVerificationConfig::default(),
            ))?;
            let err_rep = sim.error_report.as_ref().ok_or_else(|| {
                StepError::Assertion(format!("{label} ({engine:?}): missing StockErrorReport"))
            })?;
            let max_allowed = match engine {
                SimEngineKind::Heightmap => 0.015,
                _ => 0.12,
            };
            st.sim_checks.push(CeilingSimMetric {
                label: format!("{label} ({engine:?})"),
                critical_count: sim.critical_error_count,
                max_gouge_mm: err_rep.max_gouge_mm,
                max_allowed_mm: max_allowed,
            });
        }
    }
    world.mark_driver_exercised();
    world.rotary_keepout_mig.stepped_ceiling = Some(st);
    Ok(())
}

fn then_stepped_ceiling_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .stepped_ceiling
        .as_ref()
        .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;

    if st.pass_2l_low >= st.pass_2l_full {
        return Err(StepError::Assertion(format!(
            "lowered radial top did not reduce 2-linear passes ({} vs {})",
            st.pass_2l_low, st.pass_2l_full
        )));
    }
    if st.pass_4a_low >= st.pass_4a_full {
        return Err(StepError::Assertion(format!(
            "lowered radial top did not reduce 4-axis passes ({} vs {})",
            st.pass_4a_low, st.pass_4a_full
        )));
    }
    if st.sim_checks.len() < 4 {
        return Err(StepError::Assertion(
            "expected all 4 ceiling simulation checks to run".to_string(),
        ));
    }
    for chk in &st.sim_checks {
        if chk.critical_count != 0 {
            return Err(StepError::Assertion(format!(
                "{}: expected 0 critical collisions, got {}",
                chk.label, chk.critical_count
            )));
        }
        if chk.max_gouge_mm > chk.max_allowed_mm {
            return Err(StepError::Assertion(format!(
                "{}: max_gouge {:.4} mm exceeded {:.4} mm",
                chk.label, chk.max_gouge_mm, chk.max_allowed_mm
            )));
        }
    }
    Ok(())
}

// ── Scenario R7: Chuck keep-out guard on wrapped and indexed operations ──────────────────────────

fn given_chuck_intruding_wrapped_and_indexed(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat(6.5, 5.5)?;

    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 24.0, 2.0);
    let idx_angle = world.rng.f64_step("indexed_angle_deg", 30.0, 270.0, 30.0);
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.5, 2.5, 0.5);

    let mut cases = Vec::new();
    for (chuck_pos, x_center) in [(false, -36.0), (true, 36.0)] {
        let mut setup = Setup::new("setup_chuck_guard", "Chuck Guard", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(40.0),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.chuck_end_positive = chuck_pos;
        setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);

        let sk = make_centered_rect_sketch(
            "sk_chuck_hit",
            "Chuck Hit",
            &setup.id,
            x_center,
            0.0,
            14.0,
            14.0,
        );
        let sketches = vec![sk];
        let _resolved = setup
            .resolve_with_sketches(&doc, &sketches, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve chuck guard setup: {e}")))?;

        let mut op_wrap = Operation::new("op_wrap_hit", "Wrap Chuck Hit", OperationKind::Pocket2D);
        op_wrap.tool_id = Some(flat_6mm.id.clone());
        op_wrap
            .selections
            .push(GeometrySelectionItem::SketchLayerAll {
                sketch_id: "sk_chuck_hit".to_string(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            });
        op_wrap.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_wrap.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op_wrap.rotary = OperationRotaryMode::WrapCylinder {
            wrap_radius: ParamLength::from_mm(20.0),
            axial_offset: ParamLength::from_mm(0.0),
            angle_offset_deg: 0.0,
        };

        let mut op_idx = op_wrap.clone();
        op_idx.id = "op_idx_hit".to_string();
        op_idx.name = "Indexed Chuck Hit".to_string();
        op_idx.rotary = OperationRotaryMode::Indexed3Plus1 {
            angle_deg: idx_angle,
        };

        let end_lbl = if chuck_pos { "+U" } else { "-U" };
        cases.push((
            setup.clone(),
            sketches.clone(),
            op_wrap,
            format!("WrapCylinder ({end_lbl} chuck)"),
        ));
        cases.push((
            setup,
            sketches,
            op_idx,
            format!("Indexed3Plus1 ({end_lbl} chuck)"),
        ));
    }

    world.rotary_keepout_mig.chuck_guard_cases = Some(ChuckGuardCasesState {
        doc,
        stl_bytes: stl,
        tool: flat_6mm,
        cases,
        results: Vec::new(),
    });
    Ok(())
}

fn when_attempt_gen_chuck_intruding(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .chuck_guard_cases
        .take()
        .ok_or_else(|| StepError::MissingState("chuck_guard_cases".to_string()))?;
    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    st.results.clear();
    for (setup, sketches, op, label) in &st.cases {
        let mut proj = make_single_setup_project(
            label,
            model_ref,
            setup.clone(),
            sketches.clone(),
            vec![st.tool.clone()],
            vec![op.clone()],
        );
        let mut cache = ToolpathCache::new(8);
        let out = world.driver.generate_project(DriverGenerateRequest {
            project: &mut proj,
            cad_doc: &st.doc,
            cad_revision: 1,
            cache: &mut cache,
            model_bytes: model_ref,
            setup_filter: None,
            op_filter: None,
        })?;
        st.results
            .push((label.clone(), out.errors.into_iter().next().map(|(_, m)| m)));
    }
    world.mark_driver_exercised();
    world.rotary_keepout_mig.chuck_guard_cases = Some(st);
    Ok(())
}

fn then_chuck_intruding_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .chuck_guard_cases
        .as_ref()
        .ok_or_else(|| StepError::MissingState("chuck_guard_cases".to_string()))?;
    if st.results.len() != 4 {
        return Err(StepError::Assertion(format!(
            "expected 4 chuck guard cases, got {}",
            st.results.len()
        )));
    }
    for (label, err_msg) in &st.results {
        match err_msg.as_deref() {
            Some(reason) if reason.contains("chuck keep-out") => {}
            other => {
                return Err(StepError::Assertion(format!(
                    "{label}: expected InvalidRotarySetup mentioning chuck keep-out, got {other:?}"
                )));
            }
        }
    }
    Ok(())
}

// ── Scenario R8: WrapCylinder > 360° overlap warning ─────────────────────────────────────────────

fn given_wrap_over_360_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let cad_doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat(6.5, 5.5)?;

    let wrap_r = world.rng.f64_step("wrap_radius_mm", 18.0, 22.0, 1.0);
    let circ = std::f64::consts::TAU * wrap_r;
    let over_factor = world.rng.f64_step("over_wrap_factor", 1.15, 1.35, 0.05);
    let wide_h = circ * over_factor;
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.2, 2.0, 0.2);

    let mut project = ProjectDocument::new("Over 360 Wrap");
    let sha = compute_sha256_hex(&stl);
    project
        .models
        .push(ModelEntry::new("model_1", "rotary_shaft.stl", &sha));
    world.set_primary_model_bytes("rotary_shaft.stl", stl);
    project.tools.push(flat_6mm.clone());
    let setup = &mut project.setups[0];
    setup.id = "setup_wrap_360".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(2.0 * wrap_r),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);

    let sk = make_centered_rect_sketch(
        "sk_wide",
        "Over 360 Wrap",
        &setup.id,
        0.0,
        0.0,
        12.0,
        wide_h,
    );
    project.sketches.push(sk);

    let mut op = Operation::new("op_wrap_360", "Wrap Over 360", OperationKind::Pocket2D);
    op.tool_id = Some(flat_6mm.id.clone());
    op.selections.push(GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_wide".to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(wrap_r),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_wrap_over_360_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("wrap 360 toolpath".to_string()))?;
    if !tp.warnings.iter().any(|w| w.contains("360°")) {
        return Err(StepError::Assertion(format!(
            "expected full-circumference (360°) overlap warning, got: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

// ── Scenario R9: Rotary finishing with cusp-height control quality oracle ────────────────────────

fn given_rotary_cusp_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let ball_6 = find_starter_ball(6.0)?;
    let cusp = world.rng.f64_step("cusp_height_mm", 0.014, 0.018, 0.002);
    let gouge_tol = world
        .rng
        .f64_step("gouge_tolerance_mm", 0.025, 0.035, 0.005);
    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.5, 43.0, 0.5);
    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 22.0, 2.0);

    let stl_4ax = sample_helical_flute_shaft_stl_bytes();
    let doc_4ax =
        load_mesh_cad_document("helical_flute.stl", &stl_4ax, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load helical flute: {e}")))?;
    let mut setup_4ax = Setup::new("s_4ax_cusp", "4-Axis Quality", WorkOffsetSlot::G54);
    setup_4ax.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_4ax.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_4ax.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_4ax.rotary.axis = RotaryAxisKind::XAxis;
    setup_4ax.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup_4ax.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    let resolved_4ax = setup_4ax
        .resolve(&doc_4ax, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax cusp setup: {e}")))?;

    let mut op_4ax = Operation::new(
        "op_4ax_fin",
        "4-Axis Helical Finish (Cusp)",
        OperationKind::Rotary4AxisSim,
    );
    op_4ax.tool_id = Some(ball_6.id.clone());
    op_4ax.passes.multiple_depths = false;
    op_4ax.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::SimultaneousSpiral,
        tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
        max_tilt_deg: 18.0,
        tilt_smoothing_window: 3,
        use_cusp_height: true,
        cusp_height: ParamLength::from_mm(cusp),
        stepover: ParamLength::from_mm(1.5),
        axial_boundary: RotaryAxialBoundaryConfig {
            axial_margin_start: ParamLength::from_mm(11.0),
            axial_margin_end: ParamLength::from_mm(11.0),
            ..Default::default()
        },
        ..Default::default()
    }));

    let stl_2lin = sample_rotary_shaft_stl_bytes();
    let doc_2lin =
        load_mesh_cad_document("rotary_shaft.stl", &stl_2lin, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let mut setup_2lin = Setup::new("s_2lin_cusp", "2-Linear Quality", WorkOffsetSlot::G54);
    setup_2lin.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_2lin.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_2lin.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_2lin.rotary.axis = RotaryAxisKind::XAxis;
    setup_2lin.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup_2lin.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    let resolved_2lin = setup_2lin
        .resolve(&doc_2lin, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 2lin cusp setup: {e}")))?;

    let mut op_2lin = Operation::new(
        "op_2lin_fin",
        "Rotary 2-Linear Finish (Cusp)",
        OperationKind::Rotary2Linear,
    );
    op_2lin.tool_id = Some(ball_6.id.clone());
    op_2lin.passes.multiple_depths = false;
    if let StrategyParams::Rotary2Linear(p) = op_2lin.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(cusp);
        p.stepover = ParamLength::from_mm(1.5);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
    }

    world.rotary_keepout_mig.rotary_cusp_quality = Some(RotaryCuspQualityState {
        doc_4ax,
        stl_4ax,
        doc_2lin,
        stl_2lin,
        tool: ball_6,
        setup_4ax_cfg: setup_4ax,
        setup_2lin_cfg: setup_2lin,
        resolved_4ax,
        resolved_2lin,
        op_4ax,
        op_2lin,
        gouge_tol_mm: gouge_tol,
        metrics_4ax: None,
        metrics_2lin: None,
    });
    Ok(())
}

fn driver_sim_to_rotary_zone_metrics(
    sim: &DriverSimResult,
    u_filter: impl Fn(f64) -> bool,
) -> Result<RotaryZoneQualityMetrics, StepError> {
    if let Some(full) = sim.full_result.as_ref() {
        return measure_cylindrical_zone(full, u_filter);
    }
    let zm = sim.rotary_zone_metrics.as_ref().ok_or_else(|| {
        StepError::Assertion("missing rotary_zone_metrics from CLI simulation".to_string())
    })?;
    let critical_summary = sim
        .diagnostics
        .iter()
        .map(|d| format!("{:?}/{:?}: {}", d.severity, d.kind, d.message))
        .collect::<Vec<_>>()
        .join("; ");
    Ok(RotaryZoneQualityMetrics {
        critical_count: sim.critical_error_count,
        critical_summary,
        sample_count: zm.sample_count,
        rms_mm: zm.rms_mm,
        signed_bias_mm: zm.signed_bias_mm,
        max_gouge_mm: zm.max_gouge_mm,
        in_tol_pct: zm.in_tol_pct,
    })
}

fn measure_cylindrical_zone(
    sim: &SetupSimulationResult,
    u_filter: impl Fn(f64) -> bool,
) -> Result<RotaryZoneQualityMetrics, StepError> {
    let cyl = sim
        .as_cylindrical()
        .ok_or_else(|| StepError::Assertion("expected cylindrical stock result".to_string()))?;
    let mut sum_sq = 0.0_f64;
    let mut sum_signed = 0.0_f64;
    let mut max_gouge = 0.0_f64;
    let mut in_tol = 0usize;
    let mut total = 0usize;
    for iu in 0..cyl.nu {
        let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
        if !u_filter(u) {
            continue;
        }
        for it in 0..cyl.ntheta {
            let idx = iu * cyl.ntheta + it;
            let rt = f64::from(cyl.r_target[idx]);
            if rt < 0.0 {
                continue;
            }
            let dev = f64::from(cyl.r_stock[idx]) - rt;
            sum_sq += dev * dev;
            sum_signed += dev;
            if dev < 0.0 {
                max_gouge = max_gouge.max(-dev);
            }
            if dev.abs() <= 0.05 {
                in_tol += 1;
            }
            total += 1;
        }
    }
    let denom = total.max(1) as f64;
    let critical_summary = sim
        .diagnostics
        .iter()
        .map(|d| format!("{:?}/{:?}: {}", d.severity, d.kind, d.message))
        .collect::<Vec<_>>()
        .join("; ");
    Ok(RotaryZoneQualityMetrics {
        critical_count: sim.critical_error_count(),
        critical_summary,
        sample_count: total,
        rms_mm: (sum_sq / denom).sqrt(),
        signed_bias_mm: sum_signed / denom,
        max_gouge_mm: max_gouge,
        in_tol_pct: 100.0 * (in_tol as f64) / denom,
    })
}

fn when_gen_sim_rotary_cusp_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rotary_cusp_quality
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_cusp_quality".to_string()))?;

    let verify_cfg = SimVerificationConfig {
        gouge_tol_mm: st.gouge_tol_mm,
        ..SimVerificationConfig::default()
    };

    let model_4ax = Some(("helical_flute.stl", st.stl_4ax.as_slice()));
    let mut proj_4ax = make_single_setup_project(
        "4Ax Cusp Finish",
        model_4ax,
        st.setup_4ax_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_4ax.clone()],
    );
    let mut cache_4ax = ToolpathCache::new(8);
    if world.driver_kind == crate::driver::DriverKind::InProcess {
        let out = world.driver.generate_project(DriverGenerateRequest {
            project: &mut proj_4ax,
            cad_doc: &st.doc_4ax,
            cad_revision: 1,
            cache: &mut cache_4ax,
            model_bytes: model_4ax,
            setup_filter: None,
            op_filter: None,
        })?;
        if !out.is_ok() {
            return Err(StepError::Execution(format!(
                "gen 4ax cusp failed: {:?}",
                out.errors
            )));
        }
    }
    let mut req_4ax = DriverSimSetupRequest::new(
        &proj_4ax,
        0,
        &st.doc_4ax,
        1,
        &cache_4ax,
        model_4ax,
        SimResolution::Fine,
        SimEngineKind::Heightmap,
        verify_cfg,
    );
    req_4ax.rotary_u_zones = vec![(-27.5, 27.5)];
    let sim_4ax = world.driver.simulate_setup(req_4ax)?;
    st.metrics_4ax = Some(driver_sim_to_rotary_zone_metrics(&sim_4ax, |u| {
        (-27.5..=27.5).contains(&u)
    })?);

    let model_2lin = Some(("rotary_shaft.stl", st.stl_2lin.as_slice()));
    let mut proj_2lin = make_single_setup_project(
        "2Lin Cusp Finish",
        model_2lin,
        st.setup_2lin_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_2lin.clone()],
    );
    let mut cache_2lin = ToolpathCache::new(8);
    if world.driver_kind == crate::driver::DriverKind::InProcess {
        let out = world.driver.generate_project(DriverGenerateRequest {
            project: &mut proj_2lin,
            cad_doc: &st.doc_2lin,
            cad_revision: 1,
            cache: &mut cache_2lin,
            model_bytes: model_2lin,
            setup_filter: None,
            op_filter: None,
        })?;
        if !out.is_ok() {
            return Err(StepError::Execution(format!(
                "gen 2lin cusp failed: {:?}",
                out.errors
            )));
        }
    }
    let mut req_2lin = DriverSimSetupRequest::new(
        &proj_2lin,
        0,
        &st.doc_2lin,
        1,
        &cache_2lin,
        model_2lin,
        SimResolution::Fine,
        SimEngineKind::Heightmap,
        verify_cfg,
    );
    req_2lin.rotary_u_zones = vec![(0.0, 5.0), (14.0, 26.0)];
    let sim_2lin = world.driver.simulate_setup(req_2lin)?;
    world.mark_driver_exercised();
    st.metrics_2lin = Some(driver_sim_to_rotary_zone_metrics(&sim_2lin, |u| {
        (0.0..=5.0).contains(&u) || (14.0..=26.0).contains(&u)
    })?);
    world.rotary_keepout_mig.rotary_cusp_quality = Some(st);
    Ok(())
}

fn then_rotary_cusp_finishing_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_cusp_quality
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_cusp_quality".to_string()))?;
    let m4 = st
        .metrics_4ax
        .as_ref()
        .ok_or_else(|| StepError::MissingState("metrics_4ax".to_string()))?;
    let m2 = st
        .metrics_2lin
        .as_ref()
        .ok_or_else(|| StepError::MissingState("metrics_2lin".to_string()))?;

    verify_rotary_zone_quality_metrics(
        "Simultaneous 4-axis cusp finish",
        m4,
        0.08,
        0.03,
        st.gouge_tol_mm,
        85.0,
    )?;
    verify_rotary_zone_quality_metrics(
        "2-linear-plus-rotary cusp finish",
        m2,
        0.05,
        0.02,
        st.gouge_tol_mm,
        90.0,
    )?;
    Ok(())
}

// ── Scenario R10: Rotary stock simulation per-op metrology & monotonic tolerance sweep ───────────

fn given_rotary_metrology_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat(6.5, 5.5)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 42.0, 46.0, 1.0);
    let cut_r = world.rng.f64_step("turn_radius_mm", 18.5, 19.5, 0.5);
    let tight_tol = world.rng.f64_step("tight_tol_mm", 0.01, 0.02, 0.005);
    let loose_tol = world.rng.f64_step("loose_tol_mm", 3.0, 6.0, 1.0);

    let mut setup = Setup::new("s_shaft_err", "Rotary Shaft Error", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve metrology setup: {e}")))?;

    let mut b = ToolpathBuilder::new("op_turn");
    b.rotary_rapid_to(DVec3::new(-10.0, 0.0, 30.0), 0.0);
    b.rotary_linear_to(
        DVec3::new(-10.0, 0.0, cut_r),
        0.0,
        400.0,
        cut_r,
        MotionRole::Plunge,
    );
    b.rotary_linear_to(
        DVec3::new(10.0, 0.0, cut_r),
        360.0,
        800.0,
        cut_r,
        MotionRole::Cut,
    );
    b.rotary_rapid_to(DVec3::new(10.0, 0.0, 30.0), 360.0);
    let tp = b.finish();

    world.rotary_keepout_mig.rotary_metrology = Some(RotaryMetrologyState {
        doc,
        stl_bytes: stl,
        tool: flat_6mm,
        setup_cfg: setup,
        resolved,
        toolpath: tp,
        op_name: "Rotary Rough".to_string(),
        tight_tol_mm: tight_tol,
        loose_tol_mm: loose_tol,
        report: None,
        tight_report: None,
        loose_report: None,
    });
    Ok(())
}

fn when_run_rotary_metrology_sweep(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rotary_metrology
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    let mut op_turn = Operation::new("op_turn", &st.op_name, OperationKind::Rotary2Linear);
    op_turn.tool_id = Some(st.tool.id.clone());
    op_turn.feed_overrides.spindle_rpm = Some(10_000.0);
    let proj = make_single_setup_project(
        "Rotary Metrology",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![op_turn],
    );
    let empty_cache = ToolpathCache::new(4);
    let cl_override = vec![("op_turn".to_string(), st.toolpath.clone())];

    let mut req_base = DriverSimSetupRequest::new(
        &proj,
        0,
        &st.doc,
        1,
        &empty_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req_base.cl_override = Some(&cl_override);
    let sim = world.driver.simulate_setup(req_base)?;
    st.report = sim.error_report.clone();

    if let Some(full) = sim.full_result.as_ref() {
        st.tight_report = full.compute_error_report_at_tolerance(st.tight_tol_mm);
        st.loose_report = full.compute_error_report_at_tolerance(st.loose_tol_mm);
    } else {
        let mut req_tight = DriverSimSetupRequest::new(
            &proj,
            0,
            &st.doc,
            1,
            &empty_cache,
            model_ref,
            SimResolution::Standard,
            SimEngineKind::TriDexel,
            SimVerificationConfig::default(),
        );
        req_tight.tolerance_mm = Some(st.tight_tol_mm);
        req_tight.cl_override = Some(&cl_override);
        st.tight_report = world.driver.simulate_setup(req_tight)?.error_report;

        let mut req_loose = DriverSimSetupRequest::new(
            &proj,
            0,
            &st.doc,
            1,
            &empty_cache,
            model_ref,
            SimResolution::Standard,
            SimEngineKind::TriDexel,
            SimVerificationConfig::default(),
        );
        req_loose.tolerance_mm = Some(st.loose_tol_mm);
        req_loose.cl_override = Some(&cl_override);
        st.loose_report = world.driver.simulate_setup(req_loose)?.error_report;
    }
    world.mark_driver_exercised();
    world.rotary_keepout_mig.rotary_metrology = Some(st);
    Ok(())
}

fn then_rotary_metrology_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;
    let rep = st
        .report
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing rotary error_report".to_string()))?;
    let tight = st.tight_report.as_ref().ok_or_else(|| {
        StepError::Assertion("tight tolerance recompute returned None".to_string())
    })?;
    let loose = st.loose_report.as_ref().ok_or_else(|| {
        StepError::Assertion("loose tolerance recompute returned None".to_string())
    })?;

    if rep.target_volume_mm3 <= 10_000.0
        || rep.sample_count <= 1_000
        || !rep.rms_error_mm.is_finite()
        || rep.rms_error_mm < 0.0
        || rep.total_error_volume_mm3 <= 0.0
    {
        return Err(StepError::Assertion(format!(
            "invalid rotary metrology summary: target_vol={:.1}, samples={}, rms={:.4}, err_vol={:.1}",
            rep.target_volume_mm3, rep.sample_count, rep.rms_error_mm, rep.total_error_volume_mm3
        )));
    }
    if rep.per_operation.len() != 1 || rep.per_operation[0].op_name != st.op_name {
        return Err(StepError::Assertion(format!(
            "expected 1 per-operation entry named '{}', got {:?}",
            st.op_name, rep.per_operation
        )));
    }
    verify_monotonic_tolerance_coverage(tight, loose)?;
    Ok(())
}

// ── Scenario K1: Automatic rapid fixture avoidance off vs on ─────────────────────────────────────

fn given_drill_holes_with_bridge_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("plate_x_mm", 90.0, 110.0, 5.0);
    let ly = world.rng.f64_step("plate_y_mm", 70.0, 90.0, 5.0);
    let lz = world.rng.f64_step("plate_z_mm", 14.0, 18.0, 2.0);
    let hole_r = 3.0;
    let margin = 15.0;
    let holes = [
        (margin, margin, hole_r),
        (lx - margin, margin, hole_r),
        (lx - margin, ly - margin, hole_r),
        (margin, ly - margin, hole_r),
    ];
    let step = build_parametric_plate_step(
        "rapid_avoid_plate.step",
        [lx, ly, lz],
        0.0,
        &holes,
        &[],
        false,
    )?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "rapid_avoid_plate.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load parametric plate STEP: {e}")))?;

    let drill = make_drill_tool("drill_6", 1, 6.0);
    let retract_z = world.rng.f64_step("retract_z_mm", 3.5, 4.5, 0.5);
    let strap_h = world.rng.f64_step("strap_height_mm", 7.0, 10.0, 1.0);
    let stud_h = world.rng.f64_step("stud_height_mm", 8.0, 12.0, 1.0);

    let mut project = ProjectDocument::new("Rapid Fixture Avoidance");
    let sha = compute_sha256_hex(step.as_bytes());
    project
        .models
        .push(ModelEntry::new("model_1", "rapid_avoid_plate.step", &sha));
    project.tools.push(drill.clone());
    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    let seed_hole = cad_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm - hole_r).abs() < 1e-2
            )
        })
        .ok_or_else(|| StepError::Execution("failed to find cylindrical hole face".to_string()))?
        .id;

    let mut hole_items = Vec::new();
    for fid in find_same_diameter_holes(&cad_doc, seed_hole, 1e-2, 1e-2) {
        let binding = cad_doc
            .bind_face(fid)
            .ok_or_else(|| StepError::Execution("bind hole face failed".to_string()))?;
        hole_items.push(GeometrySelectionItem::CylindricalHole { binding });
    }

    let mut op = Operation::new("op_drill_4", "Drill 4 Holes", OperationKind::DrillBore);
    op.tool_id = Some(drill.id.clone());
    op.selections = hole_items;
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z);
    op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -5.0);
    op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
        mode: HoleMachiningMode::Drill,
        ..DrillBoreParams::default()
    }));
    project.setups[0].operations.push(op);

    // Generate baseline without fixtures to locate the longest horizontal rapid between holes
    let mut base_cache = ToolpathCache::new(16);
    let base_batch = generate_project_blocking(&mut project, &cad_doc, &mut base_cache, 1);
    if !base_batch.is_ok() || base_batch.generated.is_empty() {
        return Err(StepError::Execution(format!(
            "baseline drill generation failed: {:?}",
            base_batch.errors
        )));
    }
    let longest_rapid = base_batch
        .generated
        .iter()
        .flat_map(|(_, _, tp)| tp.segments_wcs.iter())
        .filter(|seg| matches!(seg.motion, SegmentMotion3D::Rapid))
        .max_by(|a, b| {
            let la = (a.end_wcs.x - a.start_wcs.x).hypot(a.end_wcs.y - a.start_wcs.y);
            let lb = (b.end_wcs.x - b.start_wcs.x).hypot(b.end_wcs.y - b.start_wcs.y);
            la.total_cmp(&lb)
        })
        .ok_or_else(|| {
            StepError::Execution("no horizontal rapid found between holes".to_string())
        })?;

    let dxy = DVec2::new(
        longest_rapid.end_wcs.x - longest_rapid.start_wcs.x,
        longest_rapid.end_wcs.y - longest_rapid.start_wcs.y,
    );
    let mid = longest_rapid.start_wcs.lerp(longest_rapid.end_wcs, 0.5);
    let perp_yaw_deg = dxy.y.atan2(dxy.x).to_degrees() + 90.0;
    let clamp_id = "bridge_clamp".to_string();
    let mut clamp = FixtureBody::default_toe_clamp(
        clamp_id.clone(),
        "Bridge Toe Clamp",
        DVec2::new(mid.x, mid.y),
        perp_yaw_deg,
    );
    if let FixtureKind::ToeClamp {
        strap_length,
        strap_width,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *strap_length = ParamLength::from_mm(22.0);
        *strap_width = ParamLength::from_mm(8.0);
        *strap_height = ParamLength::from_mm(strap_h);
        *stud_height_above_strap = ParamLength::from_mm(stud_h);
    }
    project.setups[0].fixtures.push(clamp);

    world.rotary_keepout_mig.rapid_avoid = Some(RapidAvoidState {
        project,
        cad_doc,
        step_bytes: step.into_bytes(),
        clamp_id,
        lifts_off: 0,
        lifts_on: 0,
        collision_off: false,
        collision_on: false,
    });
    Ok(())
}

fn when_gen_sim_rapid_avoid_off_vs_on(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rapid_avoid
        .take()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;

    let model_ref = Some(("rapid_avoid_plate.step", st.step_bytes.as_slice()));

    // 1. Disabled
    st.project.setups[0].auto_avoid_fixtures_on_rapids = false;
    let mut cache_off = ToolpathCache::new(16);
    let batch_off = world.driver.generate_project(DriverGenerateRequest {
        project: &mut st.project,
        cad_doc: &st.cad_doc,
        cad_revision: 1,
        cache: &mut cache_off,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !batch_off.is_ok() {
        return Err(StepError::Execution(format!(
            "auto_avoid=false gen failed: {:?}",
            batch_off.errors
        )));
    }
    st.lifts_off = batch_off
        .generated
        .iter()
        .map(|(_, _, tp)| tp.rapid_lifts_inserted)
        .sum();
    let sim_off = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &st.project,
        0,
        &st.cad_doc,
        1,
        &cache_off,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    st.collision_off = sim_off.diagnostics.iter().any(|d| {
        d.kind == SimIssueKind::FixtureCollision && d.fixture_id.as_deref() == Some(&st.clamp_id)
    });

    // 2. Enabled
    st.project.setups[0].auto_avoid_fixtures_on_rapids = true;
    let mut cache_on = ToolpathCache::new(16);
    let batch_on = world.driver.generate_project(DriverGenerateRequest {
        project: &mut st.project,
        cad_doc: &st.cad_doc,
        cad_revision: 1,
        cache: &mut cache_on,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !batch_on.is_ok() {
        return Err(StepError::Execution(format!(
            "auto_avoid=true gen failed: {:?}",
            batch_on.errors
        )));
    }
    st.lifts_on = batch_on
        .generated
        .iter()
        .map(|(_, _, tp)| tp.rapid_lifts_inserted)
        .sum();
    let sim_on = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &st.project,
        0,
        &st.cad_doc,
        1,
        &cache_on,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();
    st.collision_on = sim_on
        .diagnostics
        .iter()
        .any(|d| d.kind == SimIssueKind::FixtureCollision);
    world.rotary_keepout_mig.rapid_avoid = Some(st);
    Ok(())
}

fn then_rapid_avoid_off_vs_on_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rapid_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;

    if st.lifts_off != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 rapid lifts when disabled, got {}",
            st.lifts_off
        )));
    }
    if !st.collision_off {
        return Err(StepError::Assertion(
            "expected FixtureCollision on bridge clamp when automatic rapid avoidance is disabled"
                .to_string(),
        ));
    }
    if st.lifts_on < 1 {
        return Err(StepError::Assertion(
            "expected >= 1 rapid lift inserted when automatic rapid avoidance is enabled"
                .to_string(),
        ));
    }
    if st.collision_on {
        return Err(StepError::Assertion(
            "expected 0 FixtureCollision diagnostics once automatic rapid avoidance is enabled"
                .to_string(),
        ));
    }
    Ok(())
}

// ── Scenario K2: Avoid All Setup Fixtures trims 2.5D & 3D while ignoring spoilboard ──────────────

fn given_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let radial_clr = world
        .rng
        .f64_step("avoid_radial_clearance_mm", 0.8, 1.4, 0.2);
    let overhang_25d = world.rng.f64_step("clamp_25d_overhang_mm", 7.0, 9.5, 0.5);
    let overhang_3d = world.rng.f64_step("clamp_3d_overhang_mm", 9.0, 11.0, 0.5);

    // 1. 2.5D Facing + Pocket2D with east toe clamp + spoilboard beneath stock
    let mut project_25d = ProjectDocument::new("Fixture Trimmed 2.5D");
    let tool_25d = make_flat_tool("flat_6", 1, 6.0, 20.0, 40.0);
    project_25d.tools.push(tool_25d.clone());
    let box_bytes = box_stl_bytes(-40.0, -30.0, -20.0, 40.0, 30.0, -1.0);
    let sha_25d = compute_sha256_hex(&box_bytes);
    project_25d
        .models
        .push(ModelEntry::new("model_1", "block.stl", &sha_25d));
    let cad_25d = load_mesh_cad_document("block.stl", &box_bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load 2.5D block STL: {e}")))?;

    let setup = &mut project_25d.setups[0];
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.auto_avoid_fixtures_on_rapids = true;
    let mut clamp =
        FixtureBody::default_toe_clamp("clamp_east", "East Toe Clamp", DVec2::new(40.0, 0.0), 0.0);
    if let FixtureKind::ToeClamp {
        nose_overhang,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *nose_overhang = ParamLength::from_mm(overhang_25d);
        *strap_height = ParamLength::from_mm(8.0);
        *stud_height_above_strap = ParamLength::from_mm(6.0);
    }
    setup.fixtures.push(clamp);
    setup
        .fixtures
        .push(FixtureBody::default_spoilboard("spoil_1", "MDF Spoilboard"));

    let sk_pkt = make_rect_sketch("sk_pkt", "Top Pocket", &setup.id, -35.0, -22.0, 70.0, 44.0);
    project_25d.sketches.push(sk_pkt);

    let mut op_face = Operation::new("op_face", "Face Around Clamp", OperationKind::Facing);
    op_face.tool_id = Some(tool_25d.id.clone());
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
    op_face.avoid.avoid_all_fixtures = true;
    op_face.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project_25d.setups[0].operations.push(op_face);

    let mut op_pkt = Operation::new("op_pkt", "Pocket Around Clamp", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(tool_25d.id.clone());
    op_pkt
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_pkt".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_pkt.heights.top = HeightSpec::new(HeightReference::StockTop, -1.0);
    op_pkt.heights.bottom = HeightSpec::new(HeightReference::StockTop, -5.0);
    op_pkt.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
        strategy: PocketStrategyKind::ContourParallel,
        stepover: ParamLength::from_mm(2.5),
        ..Pocket2DParams::default()
    }));
    op_pkt.avoid.avoid_all_fixtures = true;
    op_pkt.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project_25d.setups[0].operations.push(op_pkt);

    // 2. 3D Adaptive + Parallel on sculpted dome with pedestal toe clamp
    let dome_stl = sample_sculpted_dome_stl_bytes();
    let cad_3d = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;

    let mut project_3d = ProjectDocument::new("Fixture Trimmed 3D");
    let sha_3d = compute_sha256_hex(&dome_stl);
    project_3d
        .models
        .push(ModelEntry::new("model_1", "sculpted_dome.stl", &sha_3d));
    let rough_tool = make_flat_tool("flat_6", 1, 6.0, 26.0, 48.0);
    let fin_tool = make_ball_tool("ball_6", 2, 6.0, 26.0, 48.0);
    project_3d.tools = vec![rough_tool.clone(), fin_tool.clone()];

    let s3 = &mut project_3d.setups[0];
    s3.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    s3.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    s3.auto_avoid_fixtures_on_rapids = true;

    let mut dome_clamp = FixtureBody::default_toe_clamp(
        "clamp_dome_east",
        "Pedestal Toe Clamp",
        DVec2::new(70.0, 35.0),
        0.0,
    );
    if let FixtureKind::ToeClamp {
        z_reference,
        z_offset,
        nose_overhang,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut dome_clamp.kind
    {
        *z_reference = FixtureZRef::StockBottom;
        *z_offset = ParamLength::from_mm(8.0);
        *nose_overhang = ParamLength::from_mm(overhang_3d);
        *strap_height = ParamLength::from_mm(10.0);
        *stud_height_above_strap = ParamLength::from_mm(8.0);
    }
    s3.fixtures.push(dome_clamp);

    let mut op_adap = Operation::new("op_adap3d", "Adaptive 3D", OperationKind::Adaptive3D);
    op_adap.tool_id = Some(rough_tool.id.clone());
    op_adap.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_adap.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 8.0);
    op_adap.passes.stock_to_leave_radial = ParamLength::from_mm(0.5);
    op_adap.passes.stock_to_leave_axial = ParamLength::from_mm(0.3);
    let mut adap_p = Adaptive3DParams {
        max_roughing_stepdown: ParamLength::from_mm(6.0),
        fine_stepdown: ParamLength::from_mm(0.0),
        ..Default::default()
    };
    adap_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    adap_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    op_adap.strategy = Some(StrategyParams::Adaptive3D(adap_p));
    op_adap.avoid.avoid_all_fixtures = true;
    op_adap.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project_3d.setups[0].operations.push(op_adap);

    let mut op_par = Operation::new("op_par3d", "Parallel 3D", OperationKind::Parallel3D);
    op_par.tool_id = Some(fin_tool.id.clone());
    op_par.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 8.0);
    let mut par_p = Parallel3DParams {
        stepover: ParamLength::from_mm(2.0),
        use_cusp_height: false,
        ..Default::default()
    };
    par_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    par_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    op_par.strategy = Some(StrategyParams::Parallel3D(par_p));
    op_par.avoid.avoid_all_fixtures = true;
    op_par.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project_3d.setups[0].operations.push(op_par);

    world.rotary_keepout_mig.fixture_trim_25d_3d = Some(FixtureTrim25d3dState {
        project_25d,
        cad_25d,
        bytes_25d: box_bytes,
        project_3d,
        cad_3d,
        bytes_3d: dome_stl,
        checks: Vec::new(),
    });
    Ok(())
}

fn when_gen_sim_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .fixture_trim_25d_3d
        .take()
        .ok_or_else(|| StepError::MissingState("fixture_trim_25d_3d".to_string()))?;
    st.checks.clear();

    for (label, proj, cad, model_ref, min_removed, check_target_gouges) in [
        (
            "2.5D Facing+Pocket",
            &mut st.project_25d,
            &st.cad_25d,
            Some(("block.stl", st.bytes_25d.as_slice())),
            5_000.0,
            false,
        ),
        (
            "3D Adaptive+Parallel",
            &mut st.project_3d,
            &st.cad_3d,
            Some(("sculpted_dome.stl", st.bytes_3d.as_slice())),
            20_000.0,
            true,
        ),
    ] {
        let mut cache = ToolpathCache::new(16);
        if world.driver_kind == crate::driver::DriverKind::InProcess {
            let rep = world.driver.generate_project(DriverGenerateRequest {
                project: proj,
                cad_doc: cad,
                cad_revision: 1,
                cache: &mut cache,
                model_bytes: model_ref,
                setup_filter: None,
                op_filter: None,
            })?;
            if !rep.is_ok() {
                return Err(StepError::Execution(format!(
                    "{label} generation errors: {:?}",
                    rep.errors
                )));
            }
        }
        for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
            let sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
                proj,
                0,
                cad,
                1,
                &cache,
                model_ref,
                SimResolution::Standard,
                engine,
                SimVerificationConfig::default(),
            ))?;
            let fixture_collisions = sim
                .diagnostics
                .iter()
                .filter(|d| d.kind == SimIssueKind::FixtureCollision)
                .count();
            let rapid_hits = sim
                .diagnostics
                .iter()
                .filter(|d| d.kind == SimIssueKind::RapidIntoStock)
                .count();
            let target_gouges = sim
                .diagnostics
                .iter()
                .filter(|d| d.kind == SimIssueKind::TargetModelGouge)
                .count();
            st.checks.push(FixtureTrimSimCheck {
                label: format!("{label} ({engine:?})"),
                fixture_collisions,
                rapid_hits,
                target_gouges,
                check_target_gouges,
                removed_volume_mm3: sim.removed_volume_mm3,
                min_expected_removed_mm3: min_removed,
            });
        }
    }
    world.mark_driver_exercised();
    world.rotary_keepout_mig.fixture_trim_25d_3d = Some(st);
    Ok(())
}

fn then_fixture_trimmed_25d_and_3d_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .fixture_trim_25d_3d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_trim_25d_3d".to_string()))?;
    if st.checks.len() != 4 {
        return Err(StepError::Assertion(format!(
            "expected 4 fixture-trim simulation checks, got {}",
            st.checks.len()
        )));
    }
    for chk in &st.checks {
        if chk.fixture_collisions != 0 {
            return Err(StepError::Assertion(format!(
                "{}: expected 0 FixtureCollision, got {}",
                chk.label, chk.fixture_collisions
            )));
        }
        if chk.rapid_hits != 0 {
            return Err(StepError::Assertion(format!(
                "{}: expected 0 RapidIntoStock, got {}",
                chk.label, chk.rapid_hits
            )));
        }
        if chk.check_target_gouges && chk.target_gouges != 0 {
            return Err(StepError::Assertion(format!(
                "{}: expected 0 TargetModelGouge, got {}",
                chk.label, chk.target_gouges
            )));
        }
        if chk.removed_volume_mm3 <= chk.min_expected_removed_mm3 {
            return Err(StepError::Assertion(format!(
                "{}: removed {:.1} mm³ <= {:.1} mm³ (spoilboard or over-trimming blocked valid cuts)",
                chk.label, chk.removed_volume_mm3, chk.min_expected_removed_mm3
            )));
        }
    }
    Ok(())
}

// ── Scenario K3: Multi-op sketch keep-out (Contour, VCarve, Drill, Deburr3D, Waterline3D) ────────

fn given_multi_op_keepout_scenarios(world: &mut BddWorld) -> Result<(), StepError> {
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 1.0, 1.6, 0.2);
    let contour_depth = world.rng.f64_step("contour_depth_mm", 3.0, 5.0, 0.5);
    let vcarve_flat_depth = world.rng.f64_step("vcarve_flat_depth_mm", 1.8, 2.4, 0.2);

    world.rotary_keepout_mig.multi_op_keepout = Some(MultiOpKeepoutState {
        contour_rect_wcs: [0.0; 4],
        contour_min_clr_mm: 0.0,
        contour_tp: None,
        vcarve_rect_wcs: [0.0; 4],
        vcarve_min_clr_mm: 0.0,
        vcarve_flat_min_clr_mm: 0.0,
        vcarve_tp: None,
        vcarve_flat_tp: None,
        drill_total_holes: 0,
        drill_tp: None,
        deburr_rect_wcs: [0.0; 4],
        deburr_min_clr_mm: 0.0,
        deburr_tp: None,
        waterline_rect_wcs: [0.0; 4],
        waterline_tp: None,
        radial_clearance_mm: radial_clr,
        contour_depth_mm: contour_depth,
        vcarve_flat_depth_mm: vcarve_flat_depth,
    });
    Ok(())
}

fn when_gen_multi_op_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .multi_op_keepout
        .take()
        .ok_or_else(|| StepError::MissingState("multi_op_keepout".to_string()))?;

    // 1. Contour2D + VCarve (single-stage + two-stage flat clearing)
    let mut setup_2d = Setup::new("s1", "2D Keepout Setup", WorkOffsetSlot::G54);
    setup_2d.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_2d.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(15.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let sk_part = make_rect_sketch("sk_part", "Part Profile", "s1", -40.0, -25.0, 80.0, 50.0);
    let sk_avoid = make_rect_sketch("sk_avoid", "Keep-Out", "s1", 30.0, -12.0, 20.0, 24.0);
    let sketches_cnt = vec![sk_part, sk_avoid];
    let cad_empty = CadDocument::empty();
    let rs_cnt = setup_2d
        .resolve_with_sketches(&cad_empty, &sketches_cnt, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve contour keepout setup: {e}")))?;

    let flat6 = make_flat_tool("flat_6", 1, 6.0, 18.0, 30.0);
    let mut op_cnt = Operation::new("op_cnt", "Contour Keepout", OperationKind::Contour2D);
    op_cnt.tool_id = Some(flat6.id.clone());
    op_cnt
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_part".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_cnt.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_cnt.heights.bottom = HeightSpec::new(HeightReference::StockTop, -st.contour_depth_mm);
    op_cnt.strategy = Some(StrategyParams::Contour2D(Contour2DParams::default()));
    op_cnt
        .avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_avoid".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_cnt.avoid.radial_clearance = ParamLength::from_mm(st.radial_clearance_mm);
    let mut proj_cnt = make_single_setup_project(
        "Contour Keepout",
        None,
        setup_2d.clone(),
        sketches_cnt,
        vec![flat6.clone()],
        vec![op_cnt],
    );
    let mut cache_cnt = ToolpathCache::new(8);
    let out_cnt = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_cnt,
        cad_doc: &cad_empty,
        cad_revision: 1,
        cache: &mut cache_cnt,
        model_bytes: None,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_cnt.is_ok() {
        return Err(StepError::Execution(format!(
            "gen contour keepout: {:?}",
            out_cnt.errors
        )));
    }
    let (_, tp_cnt) = cache_cnt
        .get_for_operation(&proj_cnt, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_cnt".to_string()))?;
    let ox = rs_cnt.frame.origin_mm.x;
    let oy = rs_cnt.frame.origin_mm.y;
    st.contour_rect_wcs = [30.0 - ox, -12.0 - oy, 50.0 - ox, 12.0 - oy];
    st.contour_min_clr_mm = 3.0 + st.radial_clearance_mm - 0.15;
    st.contour_tp = Some((*tp_cnt).clone());

    // VCarve
    let sk_v = make_rect_sketch("sk_vstrip", "V-Strip", "s1", -40.0, -4.0, 80.0, 8.0);
    let sk_v_avoid = make_rect_sketch("sk_vavoid", "V-Avoid", "s1", -5.0, -10.0, 10.0, 20.0);
    let v_sketches = vec![sk_v, sk_v_avoid];
    let rs_vc = setup_2d
        .resolve_with_sketches(&cad_empty, &v_sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve vcarve keepout setup: {e}")))?;
    let vbit = make_vbit_tool("v90", 2, 12.0, 90.0);
    let mut op_vc = Operation::new("op_vc", "VCarve Keepout", OperationKind::VCarve);
    op_vc.tool_id = Some(vbit.id.clone());
    op_vc
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_vstrip".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_vc.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_vc.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    op_vc.strategy = Some(StrategyParams::VCarve(VCarveParams::default()));
    op_vc
        .avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_vavoid".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_vc.avoid.radial_clearance = ParamLength::from_mm(st.radial_clearance_mm);

    let mut op_vc_flat = op_vc.clone();
    op_vc_flat.id = "op_vc_flat".to_string();
    op_vc_flat.name = "VCarve Flat Keepout".to_string();
    op_vc_flat.strategy = Some(StrategyParams::VCarve(VCarveParams {
        flat_depth: Some(ParamLength::from_mm(st.vcarve_flat_depth_mm)),
        clearing_tool_id: Some(flat6.id.clone()),
        ..Default::default()
    }));
    let mut proj_vc = make_single_setup_project(
        "VCarve Keepout",
        None,
        setup_2d,
        v_sketches,
        vec![vbit, flat6],
        vec![op_vc, op_vc_flat],
    );
    let mut cache_vc = ToolpathCache::new(8);
    let out_vc = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_vc,
        cad_doc: &cad_empty,
        cad_revision: 1,
        cache: &mut cache_vc,
        model_bytes: None,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_vc.is_ok() {
        return Err(StepError::Execution(format!(
            "gen vcarve keepout: {:?}",
            out_vc.errors
        )));
    }
    let (_, tp_vc) = cache_vc
        .get_for_operation(&proj_vc, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_vc".to_string()))?;
    let (_, tp_vc_flat) = cache_vc
        .get_for_operation(&proj_vc, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_vc_flat".to_string()))?;
    let ox_vc = rs_vc.frame.origin_mm.x;
    let oy_vc = rs_vc.frame.origin_mm.y;
    st.vcarve_rect_wcs = [-5.0 - ox_vc, -10.0 - oy_vc, 5.0 - ox_vc, 10.0 - oy_vc];
    st.vcarve_min_clr_mm = 6.0 + st.radial_clearance_mm - 0.15;
    st.vcarve_flat_min_clr_mm = 3.0 + st.radial_clearance_mm - 0.15;
    st.vcarve_tp = Some((*tp_vc).clone());
    st.vcarve_flat_tp = Some((*tp_vc_flat).clone());

    // 2. DrillBore + Deburr3D on bracket STEP
    let step = sample_multi_feature_bracket_step(false)
        .map_err(|e| StepError::Execution(format!("build bracket step: {e}")))?;
    let doc_br = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load bracket step: {e}")))?;
    let mut setup_br = Setup::new("s1", "Bracket Setup", WorkOffsetSlot::G54);
    setup_br.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let r3_seed = doc_br
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm - 3.0).abs() < 1e-3
            )
        })
        .ok_or_else(|| StepError::Execution("missing Ø6mm hole on bracket".to_string()))?
        .id;
    let mut hole_items = Vec::new();
    for fid in find_same_diameter_holes(&doc_br, r3_seed, 1e-3, 1e-3) {
        let binding = doc_br
            .bind_face(fid)
            .ok_or_else(|| StepError::Execution("bind bracket hole failed".to_string()))?;
        hole_items.push(GeometrySelectionItem::CylindricalHole { binding });
    }
    let rs_tmp = setup_br
        .resolve(&doc_br, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve bracket setup: {e}")))?;
    let sum = extract_selection_features(&doc_br, &rs_tmp, &hole_items)
        .map_err(|e| StepError::Execution(format!("extract hole features: {e}")))?;
    st.drill_total_holes = sum.features.len();
    let first_hole_xy = match sum.features.first() {
        Some(chip_cam::ExtractedFeature25D::CylindricalHole { center_wcs, .. }) => *center_wcs,
        _ => {
            return Err(StepError::Execution(
                "expected cylindrical hole feature on bracket".to_string(),
            ));
        }
    };

    let sk_hole_avoid = make_rect_sketch(
        "sk_hole_avoid",
        "Clamp Over Hole 1",
        "s1",
        first_hole_xy.x - 7.0,
        first_hole_xy.y - 7.0,
        14.0,
        14.0,
    );
    let br_sketches = vec![sk_hole_avoid];

    let drill6 = make_drill_tool("d6", 3, 6.0);
    let mut op_drill = Operation::new("op_drill", "Drill 4 Holes", OperationKind::DrillBore);
    op_drill.tool_id = Some(drill6.id.clone());
    op_drill.selections = hole_items;
    op_drill.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
        mode: HoleMachiningMode::Drill,
        ..DrillBoreParams::default()
    }));
    op_drill
        .avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_hole_avoid".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });

    let chamf6 = make_vbit_tool("ch6", 4, 6.0, 90.0);
    let mut op_deb = Operation::new("op_deb", "Deburr Keepout", OperationKind::Deburr3D);
    op_deb.tool_id = Some(chamf6.id.clone());
    op_deb.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_deb.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_deb.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams::default()));
    op_deb
        .avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_hole_avoid".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_deb.avoid.radial_clearance = ParamLength::from_mm(st.radial_clearance_mm);

    let br_ref = Some(("bracket.step", step.as_bytes()));
    let mut proj_br = make_single_setup_project(
        "Bracket Keepout",
        br_ref,
        setup_br,
        br_sketches,
        vec![drill6, chamf6],
        vec![op_drill, op_deb],
    );
    let mut cache_br = ToolpathCache::new(8);
    let out_br = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_br,
        cad_doc: &doc_br,
        cad_revision: 1,
        cache: &mut cache_br,
        model_bytes: br_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !out_br.is_ok() {
        return Err(StepError::Execution(format!(
            "gen bracket keepout: {:?}",
            out_br.errors
        )));
    }
    let (_, tp_drill) = cache_br
        .get_for_operation(&proj_br, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_drill".to_string()))?;
    let (_, tp_deb) = cache_br
        .get_for_operation(&proj_br, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_deb".to_string()))?;
    st.drill_tp = Some((*tp_drill).clone());
    st.deburr_tp = Some((*tp_deb).clone());
    st.deburr_rect_wcs = [
        first_hole_xy.x - 7.0,
        first_hole_xy.y - 7.0,
        first_hole_xy.x + 7.0,
        first_hole_xy.y + 7.0,
    ];
    st.deburr_min_clr_mm = 3.0 + st.radial_clearance_mm - 0.15;

    // 3. Waterline3D on sculpted dome
    let dome_stl = sample_sculpted_dome_stl_bytes();
    let doc_dome = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;
    let mut setup_dome = Setup::new("s1", "Dome", WorkOffsetSlot::G54);
    setup_dome.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let sk_half = make_rect_sketch("sk_right", "Right Half Avoid", "s1", 45.0, -5.0, 35.0, 80.0);
    let dome_sketches = vec![sk_half];
    let ball6 = make_ball_tool("ball_6", 1, 6.0, 24.0, 40.0);
    let mut op_wl = Operation::new("op_wl", "Waterline Keepout", OperationKind::Waterline3D);
    op_wl.tool_id = Some(ball6.id.clone());
    op_wl.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_wl.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 12.0);
    op_wl.passes.max_stepdown = ParamLength::from_mm(4.0);
    op_wl.strategy = Some(StrategyParams::Waterline3D(Waterline3DParams::default()));
    op_wl
        .avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_right".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    let dome_ref = Some(("sculpted_dome.stl", dome_stl.as_slice()));
    let mut proj_dome = make_single_setup_project(
        "Dome Waterline Keepout",
        dome_ref,
        setup_dome,
        dome_sketches,
        vec![ball6],
        vec![op_wl],
    );
    let mut cache_dome = ToolpathCache::new(8);
    let out_dome = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj_dome,
        cad_doc: &doc_dome,
        cad_revision: 1,
        cache: &mut cache_dome,
        model_bytes: dome_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    if !out_dome.is_ok() {
        return Err(StepError::Execution(format!(
            "gen waterline keepout: {:?}",
            out_dome.errors
        )));
    }
    let (_, tp_wl) = cache_dome
        .get_for_operation(&proj_dome, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_wl".to_string()))?;
    st.waterline_tp = Some((*tp_wl).clone());
    st.waterline_rect_wcs = [41.7, -5.0, 80.0, 75.0];
    world.rotary_keepout_mig.multi_op_keepout = Some(st);
    Ok(())
}

fn then_multi_op_keepout_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .multi_op_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_op_keepout".to_string()))?;

    let tp_cnt = st
        .contour_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("contour_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect(
        "Contour2D",
        tp_cnt,
        st.contour_rect_wcs,
        st.contour_min_clr_mm,
    )?;
    if tp_cnt.stats.pass_count < 1 {
        return Err(StepError::Assertion(
            "Contour2D produced 0 passes".to_string(),
        ));
    }

    let tp_vc = st
        .vcarve_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("vcarve_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect("VCarve", tp_vc, st.vcarve_rect_wcs, st.vcarve_min_clr_mm)?;
    if tp_vc.stats.pass_count < 2 {
        return Err(StepError::Assertion(format!(
            "VCarve should carve both unblocked halves, got {} pass(es)",
            tp_vc.stats.pass_count
        )));
    }

    let tp_vc_flat = st
        .vcarve_flat_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("vcarve_flat_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect(
        "VCarve flat-depth clearing",
        tp_vc_flat,
        st.vcarve_rect_wcs,
        st.vcarve_flat_min_clr_mm,
    )?;

    let tp_drill = st
        .drill_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("drill_tp".to_string()))?;
    if tp_drill.stats.pass_count != st.drill_total_holes.saturating_sub(1) {
        return Err(StepError::Assertion(format!(
            "expected {} of {} holes drilled, got {}",
            st.drill_total_holes.saturating_sub(1),
            st.drill_total_holes,
            tp_drill.stats.pass_count
        )));
    }
    if !tp_drill
        .warnings
        .iter()
        .any(|w| w.contains("Skipped 1 hole(s) inside Avoid / Keep-Out region"))
    {
        return Err(StepError::Assertion(format!(
            "expected structured hole skip warning, got {:?}",
            tp_drill.warnings
        )));
    }

    let tp_deb = st
        .deburr_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("deburr_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect(
        "Deburr3D",
        tp_deb,
        st.deburr_rect_wcs,
        st.deburr_min_clr_mm,
    )?;
    if tp_deb.stats.pass_count < 1 {
        return Err(StepError::Assertion(
            "Deburr3D produced 0 passes".to_string(),
        ));
    }

    let tp_wl = st
        .waterline_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("waterline_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect("Waterline3D", tp_wl, st.waterline_rect_wcs, 1e-6)?;
    Ok(())
}

// ── Scenario K4: 100%-excluded cutting area returns EmptyToolpath ────────────────────────────────

fn given_fully_blocked_keepout_op(world: &mut BddWorld) -> Result<(), StepError> {
    let dome_stl = sample_sculpted_dome_stl_bytes();
    let doc = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;
    let margin = world.rng.f64_step("cover_margin_mm", 5.0, 15.0, 2.5);
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 0.5, 1.5, 0.25);

    let mut setup = Setup::new("s1", "Dome", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let sk_full = make_rect_sketch(
        "sk_full",
        "Full Avoid",
        "s1",
        -margin,
        -margin,
        70.0 + 2.0 * margin,
        70.0 + 2.0 * margin,
    );
    let sketches = vec![sk_full];
    let resolved = setup
        .resolve_with_sketches(&doc, &sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve dome setup: {e}")))?;
    let ball6 = make_ball_tool("ball_6", 1, 6.0, 24.0, 40.0);

    let mut op = Operation::new("op_sc", "Scallop Blocked", OperationKind::Scallop3D);
    op.tool_id = Some(ball6.id.clone());
    op.strategy = Some(StrategyParams::Scallop3D(Scallop3DParams::default()));
    op.avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_full".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op.avoid.radial_clearance = ParamLength::from_mm(radial_clr);

    world.rotary_keepout_mig.full_blocked_keepout = Some(FullBlockedKeepoutState {
        doc,
        stl_bytes: dome_stl,
        setup_cfg: setup,
        sketches,
        resolved,
        op,
        tool: ball6,
        gen_err_msg: None,
    });
    Ok(())
}

fn when_attempt_gen_fully_blocked(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .full_blocked_keepout
        .take()
        .ok_or_else(|| StepError::MissingState("full_blocked_keepout".to_string()))?;
    let model_ref = Some(("sculpted_dome.stl", st.stl_bytes.as_slice()));
    let mut proj = make_single_setup_project(
        "Fully Blocked Keepout",
        model_ref,
        st.setup_cfg.clone(),
        st.sketches.clone(),
        vec![st.tool.clone()],
        vec![st.op.clone()],
    );
    let mut cache = ToolpathCache::new(8);
    let out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut proj,
        cad_doc: &st.doc,
        cad_revision: 1,
        cache: &mut cache,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    st.gen_err_msg = out.errors.into_iter().next().map(|(_, m)| m);
    world.rotary_keepout_mig.full_blocked_keepout = Some(st);
    Ok(())
}

fn then_fully_blocked_empty_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .full_blocked_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("full_blocked_keepout".to_string()))?;
    match st.gen_err_msg.as_deref() {
        Some(msg) if msg.to_ascii_lowercase().contains("empty toolpath") => Ok(()),
        other => Err(StepError::Assertion(format!(
            "expected EmptyToolpath error when keep-out covers entire area, got {other:?}"
        ))),
    }
}

// ── Scenario K5: Rotary axial keep-out splits passes with safe radial retracts ───────────────────

fn given_rotary_axial_keepout_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl_bytes = build_rotary_lobe_stl_bytes(-30.0, 30.0, 12.0, 3.0);
    let cad_doc =
        load_mesh_cad_document("rotary_lobe.stl", &stl_bytes, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load rotary lobe STL: {e}")))?;

    let band_half_x = world.rng.f64_step("band_half_x_mm", 3.5, 4.5, 0.5);
    let axial_clr = world.rng.f64_step("axial_clearance_mm", 0.8, 1.4, 0.2);
    let clr_offset = world
        .rng
        .f64_step("clearance_radial_offset_mm", 8.5, 11.0, 0.5);
    let stock_r = 17.0;

    let mut project = ProjectDocument::new("Rotary Axial Keep-Out");
    let sha = compute_sha256_hex(&stl_bytes);
    project
        .models
        .push(ModelEntry::new("model_1", "rotary_lobe.stl", &sha));
    world.set_primary_model_bytes("rotary_lobe.stl", stl_bytes);
    let ball6 = make_ball_tool("ball_6", 1, 6.0, 24.0, 42.0);
    project.tools.push(ball6.clone());

    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(2.0 * stock_r),
        length: ParamLength::from_mm(60.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(25.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(60.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);

    let sk_band = make_rect_sketch(
        "sk_band",
        "Steady Rest Band",
        &setup.id,
        -band_half_x,
        -15.0,
        2.0 * band_half_x,
        30.0,
    );
    project.sketches.push(sk_band);

    let mut op_2lin = Operation::new("op_r2l", "Rotary 2-Linear", OperationKind::Rotary2Linear);
    op_2lin.tool_id = Some(ball6.id.clone());
    op_2lin.passes.multiple_depths = false;
    op_2lin.strategy = Some(StrategyParams::Rotary2Linear(Rotary2LinearParams {
        pattern: RotaryPatternMode::ContinuousSpiral,
        stepover: ParamLength::from_mm(2.5),
        use_cusp_height: false,
        ..Default::default()
    }));
    op_2lin
        .avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_band".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_2lin.avoid.axial_clearance = ParamLength::from_mm(axial_clr);
    project.setups[0].operations.push(op_2lin);

    let mut op_4ax = Operation::new("op_r4a", "Rotary 4-Axis Sim", OperationKind::Rotary4AxisSim);
    op_4ax.tool_id = Some(ball6.id.clone());
    op_4ax.passes.multiple_depths = false;
    op_4ax.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::HelicalFlowline,
        stepover: ParamLength::from_mm(3.0),
        use_cusp_height: false,
        ..Default::default()
    }));
    op_4ax
        .avoid
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_band".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_4ax.avoid.axial_clearance = ParamLength::from_mm(axial_clr);
    project.setups[0].operations.push(op_4ax);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.rotary_keepout_mig.sim_both_engines = true;
    world.rotary_keepout_mig.rotary_axial_keepout = Some(RotaryAxialKeepoutState {
        excluded_half_x_mm: band_half_x + 3.0 + axial_clr,
        safe_retract_z_min_mm: stock_r + clr_offset - 1.0,
    });
    Ok(())
}

fn then_rotary_axial_keepout_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .rotary_keepout_mig
        .rotary_axial_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_axial_keepout".to_string()))?;

    for (o_idx, label) in [(0, "Rotary2Linear"), (1, "Rotary4AxisSim")] {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, 0, o_idx, world.cad_revision)
            .ok_or_else(|| StepError::MissingState(format!("{label} toolpath")))?;
        verify_rotary_axial_keepout_band(
            label,
            &tp,
            st.excluded_half_x_mm,
            st.safe_retract_z_min_mm,
        )?;
    }

    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(
            "expected both cylindrical and volumetric rotary simulation results".to_string(),
        ));
    }
    for (idx, sim) in world.driver_sim_results.iter().enumerate() {
        let bad: Vec<_> = sim
            .diagnostics
            .iter()
            .filter(|d| {
                matches!(
                    d.kind,
                    SimIssueKind::RapidIntoStock
                        | SimIssueKind::TargetModelGouge
                        | SimIssueKind::FixtureCollision
                )
            })
            .collect();
        if !bad.is_empty() {
            return Err(StepError::Assertion(format!(
                "rotary axial keep-out sim #{idx} reported crashes/gouges: {bad:?}"
            )));
        }
    }
    Ok(())
}

// ── Scenario K6: Indexed 3+1 fixture avoidance orientation awareness ─────────────────────────────

fn given_indexed_fixture_avoid_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let box_bytes = box_stl_bytes(-20.0, -15.0, -15.0, 20.0, 15.0, 15.0);
    let cad_doc = load_mesh_cad_document(
        "indexed_block.stl",
        &box_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load indexed block STL: {e}")))?;

    let clamp_w = world.rng.f64_step("clamp_box_width_mm", 8.0, 11.0, 1.0);
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 0.4, 0.8, 0.2);
    let cut_depth = world.rng.f64_step("face_cut_depth_mm", 1.5, 2.5, 0.5);

    let mut project = ProjectDocument::new("Indexed Fixture Avoidance");
    let sha = compute_sha256_hex(&box_bytes);
    project
        .models
        .push(ModelEntry::new("model_1", "indexed_block.stl", &sha));
    world.set_primary_model_bytes("indexed_block.stl", box_bytes);
    let flat6 = make_flat_tool("flat_6", 1, 6.0, 20.0, 35.0);
    project.tools.push(flat6.clone());

    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(34.0),
        length: ParamLength::from_mm(40.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(9.0);

    let mut top_fix =
        FixtureBody::default_box_keepout("top_blk", "Top Clamp Block", DVec3::new(0.0, 0.0, 15.0));
    if let FixtureKind::BoxKeepOut { size_wcs, .. } = &mut top_fix.kind {
        *size_wcs = [
            ParamLength::from_mm(clamp_w),
            ParamLength::from_mm(clamp_w),
            ParamLength::from_mm(10.0),
        ];
    }
    setup.fixtures.push(top_fix);

    let mut face_p = FacingParams::default();
    face_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    face_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    face_p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(-2.0);

    let mut op_0 = Operation::new("op_a0", "Face A0", OperationKind::Facing);
    op_0.tool_id = Some(flat6.id.clone());
    op_0.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 0.0 };
    op_0.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_0.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op_0.strategy = Some(StrategyParams::Facing(face_p));
    op_0.avoid = AvoidRegionConfig {
        avoid_all_fixtures: true,
        radial_clearance: ParamLength::from_mm(radial_clr),
        axial_clearance: ParamLength::from_mm(0.5),
        ..AvoidRegionConfig::default()
    };

    let mut op_180 = op_0.clone();
    op_180.id = "op_a180".to_string();
    op_180.name = "Face A180".to_string();
    op_180.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 180.0 };

    project.setups[0].operations.push(op_0);
    project.setups[0].operations.push(op_180);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.rotary_keepout_mig.indexed_fixture_avoid = Some(IndexedFixtureAvoidState {
        clamp_half_xy_mm: 0.5 * clamp_w,
        min_clearance_mm: 3.0 + radial_clr - 0.15,
    });
    Ok(())
}

fn then_indexed_fixture_avoid_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .rotary_keepout_mig
        .indexed_fixture_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed_fixture_avoid".to_string()))?;

    let (_, tp_0) = world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("op_a0 toolpath".to_string()))?;
    let (_, tp_180) = world
        .toolpath_cache
        .get_for_operation(project, 0, 1, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("op_a180 toolpath".to_string()))?;

    let h = st.clamp_half_xy_mm;
    verify_no_cuts_inside_keepout_rect("Indexed A=0°", &tp_0, [-h, -h, h, h], st.min_clearance_mm)?;

    let hits_a180 =
        count_cutting_samples_within_rect_clearance(&tp_180, [-3.0, -3.0, 3.0, 3.0], 1e-6);
    if hits_a180 == 0 {
        return Err(StepError::Assertion(
            "Indexed A=180° rotated top fixture underneath workpiece, so center should be machined!"
                .to_string(),
        ));
    }
    Ok(())
}

// ── Scenario A1: Tool reach inspection for tight concave corners & blocked holes ─────────────────

fn zero_margin_setup(doc: &CadDocument) -> Result<(Setup, ResolvedSetup), StepError> {
    let mut setup = Setup::new("setup_1", "Op 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let rs = setup
        .resolve(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve reach setup: {e}")))?;
    Ok((setup, rs))
}

fn given_reach_corner_and_hole(world: &mut BddWorld) -> Result<(), StepError> {
    let fillet_r = world.rng.f64_step("fillet_radius_mm", 1.8, 2.4, 0.2);
    let pocket_depth = world.rng.f64_step("pocket_depth_mm", 8.0, 12.0, 1.0);
    let big_d = 2.0 * fillet_r + world.rng.f64_step("big_extra_d_mm", 1.5, 2.5, 0.5);
    let small_d = (2.0 * fillet_r - 0.8).max(1.5);
    let hole_d = 2.0 * fillet_r;

    let (doc_3d, step_bytes, fillet_face_id) =
        build_filleted_l_plate_step("reach_corner.step", fillet_r, pocket_depth)?;
    let (setup_3d, rs_3d) = zero_margin_setup(&doc_3d)?;

    let mut sk = SketchLayer::new("sk_1", "Panel", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "r1".to_string(),
        name: "Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::FrontLeft,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(50.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(fillet_r),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "c1".to_string(),
        name: "Small Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(25.0),
            ParamLength::from_mm(15.0),
            ParamLength::from_mm(hole_d),
        ),
    });

    let setup_2d = Setup::new("setup_1", "Pure 2D", WorkOffsetSlot::G54);
    let rs_2d = setup_2d
        .resolve_with_sketches(
            &CadDocument::empty(),
            &[sk.clone()],
            DisplayUnit::Millimeter,
        )
        .map_err(|e| StepError::Execution(format!("resolve 2d reach setup: {e}")))?;

    let big_tool = make_flat_tool("big_flat", 1, big_d, 18.0, 25.0);
    let small_tool = make_flat_tool("small_flat", 2, small_d, 18.0, 25.0);

    world.rotary_keepout_mig.reach_corner_hole = Some(ReachCornerHoleState {
        doc_3d,
        step_bytes,
        fillet_face_id,
        setup_3d,
        rs_3d,
        sketch_2d: sk,
        setup_2d,
        rs_2d,
        fillet_r_mm: fillet_r,
        big_tool,
        small_tool,
        res_3d_big: None,
        res_3d_small: None,
        res_2d_big: None,
        res_2d_small: None,
    });
    Ok(())
}

fn when_inspect_reach_big_and_small(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .reach_corner_hole
        .take()
        .ok_or_else(|| StepError::MissingState("reach_corner_hole".to_string()))?;

    let model_ref = Some(("reach_corner.step", st.step_bytes.as_slice()));
    let proj_3d = make_single_setup_project(
        "Reach 3D",
        model_ref,
        st.setup_3d.clone(),
        Vec::new(),
        vec![st.big_tool.clone(), st.small_tool.clone()],
        Vec::new(),
    );
    st.res_3d_big =
        Some(
            world
                .driver
                .analyze_tool_reach(&proj_3d, 0, &st.doc_3d, model_ref, &st.big_tool)?,
        );
    st.res_3d_small = Some(world.driver.analyze_tool_reach(
        &proj_3d,
        0,
        &st.doc_3d,
        model_ref,
        &st.small_tool,
    )?);

    let empty = CadDocument::empty();
    let proj_2d = make_single_setup_project(
        "Reach 2D",
        None,
        st.setup_2d.clone(),
        vec![st.sketch_2d.clone()],
        vec![st.big_tool.clone(), st.small_tool.clone()],
        Vec::new(),
    );
    st.res_2d_big =
        Some(
            world
                .driver
                .analyze_tool_reach(&proj_2d, 0, &empty, None, &st.big_tool)?,
        );
    st.res_2d_small =
        Some(
            world
                .driver
                .analyze_tool_reach(&proj_2d, 0, &empty, None, &st.small_tool)?,
        );
    world.mark_driver_exercised();
    world.rotary_keepout_mig.reach_corner_hole = Some(st);
    Ok(())
}

fn then_reach_corner_and_hole_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .reach_corner_hole
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_corner_hole".to_string()))?;
    let r3_big = st
        .res_3d_big
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_3d_big".to_string()))?;
    let r3_small = st
        .res_3d_small
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_3d_small".to_string()))?;
    let r2_big = st
        .res_2d_big
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_2d_big".to_string()))?;
    let r2_small = st
        .res_2d_small
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_2d_small".to_string()))?;

    // 3D pocket concave fillet
    if r3_big
        .min_internal_radius_mm
        .is_none_or(|r| (r - st.fillet_r_mm).abs() > 1e-3)
    {
        return Err(StepError::Assertion(format!(
            "3D min internal radius mismatch: expected {:.3}, got {:?}",
            st.fillet_r_mm, r3_big.min_internal_radius_mm
        )));
    }
    if r3_big.tight_corner_count != 1
        || r3_big.narrow_slot_count != 0
        || r3_big.crimson_count != 0
        || r3_big.amber_count < 1
        || !r3_big.highlight_faces.iter().any(|f| {
            f.face_id == Some(st.fillet_face_id)
                && f.kind == ReachIssueKind::TightCorner
                && f.severity == ReachSeverity::Warning
        })
    {
        return Err(StepError::Assertion(format!(
            "3D oversized cutter failed expected tight-corner warning: {r3_big:?}"
        )));
    }
    if r3_small.tight_corner_count != 0 || r3_small.amber_count != 0 || r3_small.crimson_count != 0
    {
        return Err(StepError::Assertion(format!(
            "3D smaller cutter should have 0 reach issues, got {r3_small:?}"
        )));
    }

    // 2D rounded rectangle (4 corners) + small circle (1 blocked hole)
    if r2_big.tight_corner_count != 4
        || r2_big.narrow_slot_count != 1
        || r2_big.amber_count != 4
        || r2_big.crimson_count != 1
    {
        return Err(StepError::Assertion(format!(
            "2D oversized cutter expected 4 tight corners & 1 blocked hole, got {r2_big:?}"
        )));
    }
    if r2_small.tight_corner_count != 0
        || r2_small.narrow_slot_count != 0
        || r2_small.amber_count != 0
        || r2_small.crimson_count != 0
    {
        return Err(StepError::Assertion(format!(
            "2D smaller cutter should clear all tight corners and hole, got {r2_small:?}"
        )));
    }
    Ok(())
}

// ── Scenario A2: Tool reach inspection for deep pocket LOC, stickout & relieved neck ─────────────

fn given_reach_deep_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let depth = world.rng.f64_step("deep_pocket_depth_mm", 16.0, 22.0, 2.0);
    let (doc, step_bytes, _fillet_face_id) =
        build_filleted_l_plate_step("reach_deep.step", 4.0, depth)?;
    let (setup, rs) = zero_margin_setup(&doc)?;

    let short_flute = make_flat_tool("short_flute", 1, 6.0, depth - 5.0, depth + 6.0);
    let short_stickout = make_flat_tool("short_stick", 2, 6.0, depth - 5.0, depth - 3.0);
    let relieved = make_relieved_neck_tool(6.0, 4.0, 5.0, depth + 2.5, depth + 7.0);

    world.rotary_keepout_mig.reach_depth_neck = Some(ReachDepthNeckState {
        doc,
        step_bytes,
        setup,
        rs,
        pocket_depth_mm: depth,
        short_flute_tool: short_flute,
        short_stickout_tool: short_stickout,
        relieved_tool: relieved,
        res_flute: None,
        res_stickout: None,
        res_relieved: None,
    });
    Ok(())
}

fn when_inspect_reach_depth_and_neck(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .reach_depth_neck
        .take()
        .ok_or_else(|| StepError::MissingState("reach_depth_neck".to_string()))?;

    let model_ref = Some(("reach_deep.step", st.step_bytes.as_slice()));
    let proj = make_single_setup_project(
        "Reach Deep Pocket",
        model_ref,
        st.setup.clone(),
        Vec::new(),
        vec![
            st.short_flute_tool.clone(),
            st.short_stickout_tool.clone(),
            st.relieved_tool.clone(),
        ],
        Vec::new(),
    );

    st.res_flute = Some(world.driver.analyze_tool_reach(
        &proj,
        0,
        &st.doc,
        model_ref,
        &st.short_flute_tool,
    )?);
    st.res_stickout = Some(world.driver.analyze_tool_reach(
        &proj,
        0,
        &st.doc,
        model_ref,
        &st.short_stickout_tool,
    )?);
    st.res_relieved =
        Some(
            world
                .driver
                .analyze_tool_reach(&proj, 0, &st.doc, model_ref, &st.relieved_tool)?,
        );
    world.mark_driver_exercised();
    world.rotary_keepout_mig.reach_depth_neck = Some(st);
    Ok(())
}

fn then_reach_deep_pocket_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .reach_depth_neck
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_depth_neck".to_string()))?;
    let r_loc = st
        .res_flute
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_flute".to_string()))?;
    let r_stick = st
        .res_stickout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_stickout".to_string()))?;
    let r_rel = st
        .res_relieved
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_relieved".to_string()))?;

    if (r_loc.max_feature_depth_mm - st.pocket_depth_mm).abs() > 1e-6
        || r_loc.flute_exceeded_count < 1
        || r_loc.stickout_exceeded_count != 0
        || r_loc.crimson_count != 0
        || r_loc.amber_count < 1
    {
        return Err(StepError::Assertion(format!(
            "short-flute cutter expected flute-length warning only, got {r_loc:?}"
        )));
    }
    if r_stick.stickout_exceeded_count < 1 || r_stick.crimson_count < 1 {
        return Err(StepError::Assertion(format!(
            "short-stickout cutter expected critical stickout error, got {r_stick:?}"
        )));
    }
    if r_rel.flute_exceeded_count != 0
        || r_rel.stickout_exceeded_count != 0
        || r_rel.amber_count != 0
        || r_rel.crimson_count != 0
    {
        return Err(StepError::Assertion(format!(
            "relieved-neck cutter expected zero reach issues, got {r_rel:?}"
        )));
    }
    Ok(())
}

// ── Scenario A3: Machinability Advisor spindle-power stall & cut-depth deflection ────────────────

fn given_advisor_power_and_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let air = builtin_carvera_air_machine();
    let z1 = builtin_carvera_z1_machine();
    let milo = builtin_milo_1_5_machine();

    let agg_stepdown = world.rng.f64_step("agg_facing_stepdown_mm", 4.1, 4.8, 0.1);
    let agg_stepover = world
        .rng
        .f64_step("agg_facing_stepover_mm", 0.50, 0.60, 0.02);
    let red_stepdown = world
        .rng
        .f64_step("red_facing_stepdown_mm", 1.8, 2.05, 0.05);
    let red_stepover = world
        .rng
        .f64_step("red_facing_stepover_mm", 0.26, 0.30, 0.02);
    let slot_stepdown = world.rng.f64_step("slot_stepdown_mm", 2.8, 3.6, 0.2);
    let slot_feed = world.rng.f64_step("slot_feed_mm_min", 780.0, 880.0, 20.0);

    let t2 = air
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();
    let mut facing_proj = ProjectDocument::new("Facing Deflection");
    facing_proj.machine_id = Some(air.id.clone());
    facing_proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    facing_proj.tools = vec![t2.clone()];
    facing_proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    facing_proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(25.0),
        height_z: ParamLength::from_mm(20.2),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let mut op_face = Operation::new("op_face", "Face Stock", OperationKind::Facing);
    op_face.tool_id = Some(t2.id.clone());
    op_face.preset_id = Some("carvera_al6061_deep".to_string());
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.08);
    op_face.passes.max_stepdown = ParamLength::from_mm(agg_stepdown);
    if let StrategyParams::Facing(p) = op_face.strategy_mut() {
        p.stepover = ParamLength::from_mm(agg_stepover);
    }
    facing_proj.setups[0].operations.push(op_face);

    let em6 = milo
        .tools
        .iter()
        .find(|t| t.tool_number == 1)
        .ok_or_else(|| StepError::Execution("Milo missing T1".to_string()))?
        .clone();
    let mut slotting_proj = ProjectDocument::new("Heavy Slotting");
    slotting_proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    slotting_proj.tools = vec![em6.clone()];
    let mut op_slot = Operation::new("op_slot", "Full Slot", OperationKind::Contour2D);
    op_slot.tool_id = Some(em6.id.clone());
    op_slot.feed_overrides.spindle_rpm = Some(12_000.0);
    op_slot.feed_overrides.cutting_feed_mm_min = Some(slot_feed);
    op_slot.passes.max_stepdown = ParamLength::from_mm(slot_stepdown);
    slotting_proj.setups[0].operations.push(op_slot);

    world.rotary_keepout_mig.advisor_power_depth = Some(AdvisorPowerDepthState {
        air,
        z1,
        milo,
        facing_proj,
        reduced_stepdown_mm: red_stepdown,
        reduced_stepover_mm: red_stepover,
        slotting_proj,
        rep_face_bad: None,
        rep_face_ok: None,
        rep_z1: None,
        rep_milo: None,
    });
    Ok(())
}

fn when_run_advisor_power_and_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .advisor_power_depth
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;

    st.rep_face_bad = Some(
        world
            .driver
            .analyze_machinability(&st.facing_proj, &st.air, None)?,
    );

    st.facing_proj.setups[0].operations[0].passes.max_stepdown =
        ParamLength::from_mm(st.reduced_stepdown_mm);
    if let StrategyParams::Facing(p) = st.facing_proj.setups[0].operations[0].strategy_mut() {
        p.stepover = ParamLength::from_mm(st.reduced_stepover_mm);
    }
    st.rep_face_ok = Some(
        world
            .driver
            .analyze_machinability(&st.facing_proj, &st.air, None)?,
    );

    st.rep_z1 = Some(
        world
            .driver
            .analyze_machinability(&st.slotting_proj, &st.z1, None)?,
    );
    st.rep_milo = Some(
        world
            .driver
            .analyze_machinability(&st.slotting_proj, &st.milo, None)?,
    );
    world.mark_driver_exercised();
    world.rotary_keepout_mig.advisor_power_depth = Some(st);
    Ok(())
}

fn then_advisor_power_and_depth_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .advisor_power_depth
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    let rep_bad = st
        .rep_face_bad
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_face_bad".to_string()))?;
    let rep_ok = st
        .rep_face_ok
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_face_ok".to_string()))?;
    let rep_z1 = st
        .rep_z1
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_z1".to_string()))?;
    let rep_milo = st
        .rep_milo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_milo".to_string()))?;

    if rep_bad.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "aggressive facing expected Critical severity, got {:?}",
            rep_bad.severity
        )));
    }
    if rep_ok.severity != MachinabilitySeverity::Ok {
        return Err(StepError::Assertion(format!(
            "reduced cut-depth facing expected Ok severity, got {:?}",
            rep_ok.severity
        )));
    }
    let z1_stall = rep_z1.setups[0].operations[0].findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::SpindlePowerStall
            && f.severity == MachinabilitySeverity::Critical
    });
    if rep_z1.severity != MachinabilitySeverity::Critical || !z1_stall {
        return Err(StepError::Assertion(format!(
            "lower-power machine expected Critical SpindlePowerStall, got {:?}",
            rep_z1.setups[0].operations[0].findings
        )));
    }
    let milo_stall = rep_milo.setups[0].operations[0]
        .findings
        .iter()
        .any(|f| f.kind == MachinabilityCheckKind::SpindlePowerStall);
    if milo_stall {
        return Err(StepError::Assertion(
            "higher-power mill should NOT flag SpindlePowerStall".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario A4: Deep helical bore hazards & applying all recommended fixes ──────────────────────

fn given_advisor_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = builtin_carvera_air_machine();
    let t2 = machine
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();

    let bore_d = world.rng.f64_step("bore_diam_mm", 4.8, 5.2, 0.1);
    let bore_depth = world.rng.f64_step("bore_depth_mm", 19.6, 21.6, 0.4);

    let mut sk = SketchLayer::new("sk_holes", "Holes", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "c1".to_string(),
        name: "Deep Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(bore_d),
        ),
    });

    let mut setup = Setup::new("setup_1", "Deep Bore Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(40.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(bore_depth),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_bore_bad", "Deep Helical Bore", OperationKind::DrillBore);
    op.tool_id = Some(t2.id.clone());
    op.preset_id = Some("carvera_al6061_deep".to_string());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bore_depth);
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_holes".to_string(),
        entity_id: "c1".to_string(),
        reverse: false,
        side_flip: false,
    });
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_finish_pass = true;
        p.bore_inner_arc_feed_comp = false;
        p.bore_chip_clear_depth = None;
    }
    setup.operations = vec![op];

    world.rotary_keepout_mig.advisor_helical_bore = Some(AdvisorHelicalBoreState {
        machine,
        setup,
        sketches: vec![sk],
        rep_initial: None,
        rep_fixed: None,
    });
    Ok(())
}

fn when_run_and_fix_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .advisor_helical_bore
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_helical_bore".to_string()))?;

    let mut proj = ProjectDocument::new("Deep Helical Bore Advisor");
    proj.machine_id = Some(st.machine.id.clone());
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    proj.tools = st.machine.tools.clone();
    proj.setups = vec![st.setup.clone()];
    proj.sketches = st.sketches.clone();

    let outcome =
        world
            .driver
            .apply_machinability_fixes(&mut proj, &st.machine, None, None, true)?;
    world.mark_driver_exercised();

    st.setup = proj.setups.into_iter().next().unwrap_or(st.setup);
    st.rep_initial = outcome.before.setups.into_iter().next();
    st.rep_fixed = outcome.after.setups.into_iter().next();
    world.rotary_keepout_mig.advisor_helical_bore = Some(st);
    Ok(())
}

fn then_advisor_deep_helical_bore_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .advisor_helical_bore
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_helical_bore".to_string()))?;
    let rep_bad = st
        .rep_initial
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_initial".to_string()))?;
    let rep_tuned = st
        .rep_fixed
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_fixed".to_string()))?;

    let findings = &rep_bad.operations[0].findings;
    if rep_bad.operations[0].severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "expected Critical initial bore severity, got {:?}",
            rep_bad.operations[0].severity
        )));
    }
    let has_inner_arc = findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::HelicalInnerArcOverload
            && f.severity == MachinabilitySeverity::Critical
    });
    let has_full_finish = findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::DeepBoreFullDepthFinish
            && f.severity == MachinabilitySeverity::Critical
    });
    let has_chip_evac = findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::DeepHoleChipEvacuation
            && f.severity == MachinabilitySeverity::Warning
    });
    if !(has_inner_arc && has_full_finish && has_chip_evac) {
        return Err(StepError::Assertion(format!(
            "missing expected helical bore hazards (inner_arc={has_inner_arc}, full_finish={has_full_finish}, chip_evac={has_chip_evac}): {findings:?}"
        )));
    }

    if rep_tuned.critical_count != 0
        || rep_tuned.warning_count != 0
        || rep_tuned.operations[0].severity != MachinabilitySeverity::Ok
    {
        return Err(StepError::Assertion(format!(
            "applying recommended fixes should clear all bore hazards, got {:?}",
            rep_tuned.operations[0].findings
        )));
    }
    Ok(())
}

// ── Negative assertion unit tests (Rule 4 self-testing) ──────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_centerline_lock_rejects_off_centerline_move() {
        let mut b = ToolpathBuilder::new("op_bad_rot");
        b.rotary_rapid_to(DVec3::new(0.0, 0.0, 25.0), 0.0);
        b.rotary_linear_to(
            DVec3::new(10.0, 1.25, 18.0),
            90.0,
            600.0,
            18.0,
            MotionRole::Cut,
        );
        let tp = b.finish();
        let err = verify_rotary_centerline_lock(&tp, RotaryAxisKind::XAxis, DVec3::ZERO, 1e-6);
        assert!(matches!(err, Err(StepError::Assertion(_))));
    }

    #[test]
    fn negative_indexed_retract_rejects_low_entry_or_missing_index_event() {
        let mut b = ToolpathBuilder::new("op_bad_idx");
        b.rotary_rapid_to(DVec3::new(0.0, 0.0, 22.0), 90.0);
        b.rotary_linear_to(
            DVec3::new(10.0, 0.0, 16.0),
            90.0,
            500.0,
            16.0,
            MotionRole::Cut,
        );
        let tp = b.finish();
        // Missing RotaryIndex event -> must fail
        assert!(matches!(
            verify_indexed_rotary_retract_and_angle(&tp, 90.0, 30.0),
            Err(StepError::Assertion(_))
        ));

        // With RotaryIndex event but Z below safe clearance -> must fail
        let mut b2 = ToolpathBuilder::new("op_low_z");
        b2.events.push(ClEvent::RotaryIndex {
            angle_deg: 90.0,
            rapid: true,
            feed_deg_min: None,
        });
        b2.rotary_rapid_to(DVec3::new(0.0, 0.0, 22.0), 90.0);
        b2.rotary_rapid_to(DVec3::new(0.0, 0.0, 32.0), 90.0);
        let tp2 = b2.finish();
        assert!(matches!(
            verify_indexed_rotary_retract_and_angle(&tp2, 90.0, 30.0),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_keepout_rect_rejects_intruding_cutting_segment() {
        let mut b = ToolpathBuilder::new("op_intrude");
        b.rapid_to(DVec3::new(-10.0, 0.0, 5.0));
        b.linear_to(DVec3::new(-10.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(10.0, 0.0, -2.0), 800.0, MotionRole::Cut);
        let tp = b.finish();
        let err = verify_no_cuts_inside_keepout_rect("TestOp", &tp, [-2.0, -2.0, 2.0, 2.0], 1.0);
        assert!(matches!(err, Err(StepError::Assertion(_))));
    }

    #[test]
    fn negative_rotary_axial_keepout_rejects_low_rapid_and_intrusion() {
        // Low rapid across band
        let mut b = ToolpathBuilder::new("op_low_rapid");
        b.rotary_linear_to(
            DVec3::new(-15.0, 0.0, 15.0),
            0.0,
            600.0,
            15.0,
            MotionRole::Cut,
        );
        b.rotary_linear_to(
            DVec3::new(-10.0, 0.0, 15.0),
            30.0,
            600.0,
            15.0,
            MotionRole::Cut,
        );
        b.rotary_rapid_to(DVec3::new(10.0, 0.0, 18.0), 30.0);
        b.rotary_linear_to(
            DVec3::new(15.0, 0.0, 15.0),
            60.0,
            600.0,
            15.0,
            MotionRole::Cut,
        );
        let tp = b.finish();
        assert!(matches!(
            verify_rotary_axial_keepout_band("TestRotary", &tp, 8.0, 25.0),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_rotary_quality_and_monotonic_coverage_reject_regressions() {
        let bad_gouge = RotaryZoneQualityMetrics {
            critical_count: 0,
            critical_summary: String::new(),
            sample_count: 15_000,
            rms_mm: 0.03,
            signed_bias_mm: 0.005,
            max_gouge_mm: 0.04, // exceeds 0.015
            in_tol_pct: 95.0,
        };
        assert!(matches!(
            verify_rotary_zone_quality_metrics("BadGouge", &bad_gouge, 0.08, 0.03, 0.015, 85.0),
            Err(StepError::Assertion(_))
        ));

        let mk_rep = |in_tol_pct: f64| StockErrorReport {
            tolerance_mm: 0.05,
            target_volume_mm3: 1000.0,
            excess_volume_mm3: 10.0,
            gouge_volume_mm3: 0.0,
            total_error_volume_mm3: 10.0,
            error_volume_pct_of_target: 1.0,
            material_removal_efficiency_pct: 99.0,
            sample_count: 1000,
            rms_error_mm: 0.02,
            excess_rms_mm: 0.02,
            gouge_rms_mm: 0.0,
            mean_abs_error_mm: 0.01,
            mean_signed_error_mm: 0.01,
            p95_abs_error_mm: 0.03,
            p99_abs_error_mm: 0.04,
            max_excess_mm: 0.05,
            max_excess_location_wcs: None,
            max_gouge_mm: 0.0,
            max_gouge_location_wcs: None,
            in_tolerance_surface_pct: in_tol_pct,
            per_operation: Vec::new(),
        };
        let tight = mk_rep(80.0);
        let loose = mk_rep(70.0); // non-monotonic regression!
        assert!(matches!(
            verify_monotonic_tolerance_coverage(&tight, &loose),
            Err(StepError::Assertion(_))
        ));
    }
}
