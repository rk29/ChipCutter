//! Extended CAM Strategies, Undercut Presets, Thread Milling Options, and Machinability Advisor
//! BDD steps (`behavior/cam/untested_strategies_and_advisor.feature`, `p44-m3`).

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{
    BoxAnchor27, DetectedEntryMode, DovetailMode, DrillCycleKind, FixedBoxXyAlign, FixedBoxZAlign,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, MachiningBoundaryMode,
    Operation, OperationKind, OperationRotaryMode, ParallelCutDirection, SlotUndercutMode,
    SlotUndercutPreset, StockAxis, StockConfig, StrategyParams, ThreadCutDirection, ThreadFormKind,
    ThreadHandedness, ToolContainmentMode, UndercutEntryMode, WcsOriginMode,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_project::{ModelEntry, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ThreadStandardKind, find_thread_spec, suggest_thread_for_hole_diameter,
    thread_specs_for_standard,
};

use super::extended_strategies_suite::{
    apply_angled_one_way_climb_facing, apply_cusp_driven_undercut_leadout,
    apply_multi_pass_spring_deburr, given_advisor_single_hazard, given_auto_by_tool_margin_bore,
    given_beveled_edge_plate_model, given_compensated_margin_curve_trace,
    given_margin_hole_drill_cycle, given_modeled_face_chamfer, given_spiral_wear_contour,
    then_advisor_fixes_resolve_single_hazard, then_advisor_flags_single_hazard,
    then_angled_face_mill_emits_cuts, then_auto_by_tool_bore_emits_arcs,
    then_compensated_trace_emits_cuts, then_deburr_multi_pass_spring_emits_passes,
    then_margin_hole_drill_emits_cycle, then_modeled_face_chamfer_emits_cuts,
    then_spiral_wear_contour_emits_comp_and_ramp, then_undercut_cusp_and_leadout_valid,
};
use crate::{
    builders::{
        geometry::{open_polyline, rect_ccw_centered},
        model_archetypes::build_extruded_xz_profile_step,
        project::relative_box_stock_with_sheet,
        tools::{
            ball_endmill, dovetail_cutter, find_starter_flat_endmill, flat_endmill, slot_mill,
            thread_mill, twist_drill,
        },
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::sketch_layer_all,
        measurement_toolpath_inspector::query_toolpath_inspection_ok,
        params::{FinishingPassModifier, GrooveAndDovetailModifier, UndercutDeburrModifier},
    },
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_keyway_entry_bore_center_toolpath, verify_keyway_side_groove_and_rail,
    verify_left_hand_metric_thread_toolpath, verify_open_air_undercut_toolpath,
    verify_parallel_cross_and_scallop_inside_out, verify_parallel_cross_pass_toolpath,
    verify_pencil_valley_toolpath, verify_scallop_inside_out_toolpath,
    verify_wrapped_rotary_toolpath,
};

#[cfg(test)]
#[inline]
pub(super) fn motion_is_cutting(m: &chip_cam::SegmentMotion3D) -> bool {
    matches!(
        m,
        chip_cam::SegmentMotion3D::Linear {
            role: chip_cam::MotionRole::Cut
                | chip_cam::MotionRole::FinishCut
                | chip_cam::MotionRole::Ramp
                | chip_cam::MotionRole::Plunge,
            ..
        } | chip_cam::SegmentMotion3D::Arc {
            role: chip_cam::MotionRole::Cut
                | chip_cam::MotionRole::FinishCut
                | chip_cam::MotionRole::Ramp
                | chip_cam::MotionRole::Plunge,
            ..
        }
    )
}

/// State for (`3d-pencil`).
#[derive(Debug, Clone)]
pub struct PencilValleyState {
    pub op_idx: usize,
    pub ref_tool_d_mm: f64,
    pub finish_tool_d_mm: f64,
    pub num_offset_passes: u32,
}

/// State for (`3d-parallel` cross-pass + `3d-scallop` constant-cusp inside-out).
#[derive(Debug, Clone)]
pub struct ParallelScallopExtendedState {
    pub parallel_op_idx: Option<usize>,
    pub scallop_op_idx: Option<usize>,
    pub pass_angle_deg: f64,
    pub min_slope_deg: f64,
    pub max_slope_deg: f64,
}

/// State for (`rotary-wrap`).
#[derive(Debug, Clone)]
pub struct RotaryWrapExtendedState {
    pub op_idx: usize,
    pub wrap_radius_mm: f64,
    pub pocket_arc_h_mm: f64,
    pub pocket_depth_mm: f64,
    pub tool_radius_mm: f64,
}

/// State for (keyway + side-groove + external dovetail rail).
#[derive(Debug, Clone, Default)]
pub struct ExtendedUndercutsState {
    pub stock_half_x_mm: f64,
    pub stock_half_y_mm: f64,
    pub keyway_op_idx: Option<usize>,
    pub keyway_bore_xy: DVec2,
    pub side_groove_op_idx: Option<usize>,
    pub external_rail_op_idx: Option<usize>,
}

/// State for (left-hand conventional multi-pass spring metric thread mill).
#[derive(Debug, Clone)]
pub struct LeftHandThreadState {
    pub op_idx: usize,
    pub designation: String,
    pub major_diameter_mm: f64,
    pub pitch_mm: f64,
    pub radial_passes: u32,
    pub spring_passes: u32,
}

/// State for (facing + spot/simple/auto drill + modeled-face chamfer + spiral wear contour).
#[derive(Debug, Clone, Default)]
pub struct MultiStrategySuiteState {
    pub facing_op_idx: Option<usize>,
    pub facing_angle_deg: f64,
    pub spot_drill_op_idx: Option<usize>,
    pub simple_drill_op_idx: Option<usize>,
    pub auto_bore_op_idx: Option<usize>,
    pub dec_peck_op_idx: Option<usize>,
    pub modeled_chamfer_op_idx: Option<usize>,
    pub trace_op_idx: Option<usize>,
    pub contour_op_idx: Option<usize>,
}

/// State for (multi-pass spring 3D deburr + cusp-driven 3D undercut).
#[derive(Debug, Clone, Default)]
pub struct ExtendedDeburrUndercutState {
    pub deburr_op_idx: Option<usize>,
    pub undercut_op_idx: Option<usize>,
    pub deburr_passes: u32,
    pub undercut_lead_out_mm: f64,
}

/// Consolidated extended CAM scenario state attached to [`crate::steps::cam_3d::Cam3dState`].
#[derive(Debug, Clone, Default)]
pub struct ExtendedCamState {
    pub pencil: Option<PencilValleyState>,
    pub parallel_scallop: Option<ParallelScallopExtendedState>,
    pub rotary_wrap: Option<RotaryWrapExtendedState>,
    pub undercuts: Option<ExtendedUndercutsState>,
    pub thread_lh: Option<LeftHandThreadState>,
    pub multi_suite: Option<MultiStrategySuiteState>,
    pub deburr_undercut: Option<ExtendedDeburrUndercutState>,
}

/// Registers `Given` and `Then` step bindings for `behavior/cam/untested_strategies_and_advisor.feature`.
pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a beveled-edge prismatic plate 3D model",
        given_beveled_edge_plate_model,
    );
    reg.given(
        "the facing operation uses angled one-way climb passes",
        apply_angled_one_way_climb_facing,
    );
    reg.given_param(
        "the margin hole drilling operation uses {cycle:MarginDrillCycleKind}",
        given_margin_hole_drill_cycle,
    );
    reg.given(
        "the margin hole uses auto-by-tool helical bore dispatch",
        given_auto_by_tool_margin_bore,
    );
    reg.given(
        "the edge chamfer targets the modeled 45-degree beveled face",
        given_modeled_face_chamfer,
    );
    reg.given(
        "the curve trace follows an open margin line with left-climb compensation",
        given_compensated_margin_curve_trace,
    );
    reg.given(
        "the 2D contour uses continuous spiral ramp with wear compensation",
        given_spiral_wear_contour,
    );
    reg.given_param(
        "the operation is configured to trigger the {hazard:AdvisorSingleHazardKind} advisor hazard",
        given_advisor_single_hazard,
    );
    reg.then(
        "the 3D pencil valley cleanup toolpath traces concave fillet valleys below the top surface",
        then_pencil_valley_traces_cleanly,
    );
    reg.then(
        "the 3D parallel cross-pass operation emits orthogonal one-way climb passes with rapid resets",
        then_parallel_cross_pass_honors_options,
    );
    reg.then(
        "the 3D scallop constant-cusp operation emits concentric passes expanding radially outward",
        then_scallop_constant_cusp_inside_out,
    );
    reg.then(
        "the wrapped 4-axis rotary toolpath maps the 2D sketch onto the cylindrical radius and angular span",
        then_wrapped_rotary_maps_sketch_accurately,
    );
    reg.then(
        "the keyway undercut enters and retracts exclusively at the entry bore center",
        then_keyway_enters_at_bore_center,
    );
    reg.then(
        "the side-groove undercut enters past the stock boundary in open air",
        then_side_groove_enters_in_open_air,
    );
    reg.then(
        "the external dovetail rail enters past the stock boundary in open air",
        then_external_rail_enters_in_open_air,
    );
    reg.then(
        "the left-hand thread milling toolpath emits multi-pass conventional helical cuts and spring passes matching the standard metric thread lookup",
        then_left_hand_thread_matches_metric_lookup,
    );
    reg.then(
        "the angled face-mill facing toolpath emits cutting passes across the top face",
        then_angled_face_mill_emits_cuts,
    );
    reg.then_param(
        "the margin hole drilling toolpath emits the {cycle:MarginDrillCycleKind} canned cycle",
        then_margin_hole_drill_emits_cycle,
    );
    reg.then(
        "the auto-by-tool hole operation emits helical bore arc moves",
        then_auto_by_tool_bore_emits_arcs,
    );
    reg.then(
        "the modeled-face chamfer emits cutting passes along the beveled face",
        then_modeled_face_chamfer_emits_cuts,
    );
    reg.then(
        "the compensated curve trace emits cutting passes along the open line",
        then_compensated_trace_emits_cuts,
    );
    reg.then(
        "the 2D contour emits cutter wear compensation and continuous spiral descent",
        then_spiral_wear_contour_emits_comp_and_ramp,
    );
    reg.then_param(
        "the Machinability Advisor flags {hazard:AdvisorSingleHazardKind} with a recommended fix",
        then_advisor_flags_single_hazard,
    );
    reg.then_param(
        "applying the recommended Machinability Advisor fixes resolves {hazard:AdvisorSingleHazardKind}",
        then_advisor_fixes_resolve_single_hazard,
    );
    reg.then(
        "the 3D edge deburring operation emits extended multi-pass spring passes",
        then_deburr_multi_pass_spring_emits_passes,
    );
    reg.then(
        "the 3D undercut operation maintains cusp height across multiple Z levels with horizontal lead-out retracts",
        then_undercut_cusp_and_leadout_valid,
    );
}

/// Dispatches extended 3D finishing [`FinishingPassModifier`] variants.
pub(crate) fn apply_extended_finishing_modifier(
    world: &mut BddWorld,
    modifier: FinishingPassModifier,
) -> Result<(), StepError> {
    match modifier {
        FinishingPassModifier::PencilValleyCleanupFromReference => {
            apply_pencil_valley_cleanup(world)
        }
        FinishingPassModifier::ParallelCrossPassOneWayClimbSlope => {
            apply_parallel_cross_pass_slope(world)
        }
        FinishingPassModifier::ScallopConstantCuspInsideOut => apply_scallop_constant_cusp(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported extended finishing pass modifier `{other:?}`"
        ))),
    }
}

/// Dispatches extended groove/dovetail [`GrooveAndDovetailModifier`] variants.
pub(crate) fn apply_extended_groove_dovetail_modifier(
    world: &mut BddWorld,
    modifier: GrooveAndDovetailModifier,
) -> Result<(), StepError> {
    match modifier {
        GrooveAndDovetailModifier::KeywayEntryBoreCenter => apply_keyway_entry_bore_center(world),
        GrooveAndDovetailModifier::SideGrooveUndercut => apply_side_groove_undercut(world),
        GrooveAndDovetailModifier::ExternalDovetailRail => apply_external_dovetail_rail(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported extended groove/dovetail pass modifier `{other:?}`"
        ))),
    }
}

/// Dispatches extended undercut/deburr [`UndercutDeburrModifier`] variants.
pub(crate) fn apply_extended_undercut_deburr_modifier(
    world: &mut BddWorld,
    modifier: UndercutDeburrModifier,
) -> Result<(), StepError> {
    match modifier {
        UndercutDeburrModifier::MultiPassSpringDeburrExtensions => {
            apply_multi_pass_spring_deburr(world)
        }
        UndercutDeburrModifier::CuspDrivenUndercutLeadoutClearance => {
            apply_cusp_driven_undercut_leadout(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported extended undercut/deburr pass modifier `{other:?}`"
        ))),
    }
}

/// Applies the left-hand multi-pass spring metric thread-milling modifier.
pub(crate) fn apply_left_hand_metric_thread_modifier(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    apply_left_hand_metric_thread(world)
}

/// Applies the wrapped cylindrical sketch pocket modifier.
pub(crate) fn apply_wrapped_cylindrical_sketch_modifier(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    apply_wrapped_cylindrical_sketch(world)
}

// ── 3D Pencil Valley Cleanup ─────────────────────────────────────────────────────────

fn apply_pencil_valley_cleanup(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let finish_d = world.rng.f64_step("pencil_finish_d_mm", 2.5, 3.0, 0.5);
    let ref_d = world.rng.f64_step("pencil_ref_d_mm", 8.0, 10.0, 2.0);
    let num_offsets = world.rng.u32_range("pencil_offset_passes", 1, 2);

    // Build a true concave stepped trough / valley block (shoulders at Z=12 mm dropping down
    // steep walls into a Z=4 mm floor) so Pencil3D detects genuine concave floor-to-wall valleys
    // where a larger reference ball leaves residual stock inside the model silhouette.
    let profile = [
        (0.0, 0.0),
        (50.0, 0.0),
        (50.0, 12.0),
        (38.0, 12.0),
        (36.0, 4.0),
        (14.0, 4.0),
        (12.0, 12.0),
        (0.0, 12.0),
    ];
    let file_name = "bdd_pencil_concave_valley.step";
    let step_text = build_extruded_xz_profile_step(&profile, 36.0, file_name)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step_text.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load pencil valley STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());
    {
        let mut project = world.edit_project_doc()?;
        project.models = vec![ModelEntry::new("model_pencil_valley", file_name, &sha)];
    }
    world.set_primary_model_bytes(file_name, step_text.into_bytes());
    world.cad_doc = Some(doc);
    {
        let mut setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = relative_box_stock_with_sheet(0.0, 0.0, 0.0, 12.0);
    }

    let tool = ball_endmill("ctx_pencil_ball", 21, finish_d)
        .flute_length(16.0)
        .stickout(28.0)
        .overall_length(55.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
    }

    // Add a quick 3D Adaptive roughing op BEFORE the Pencil op so volumetric stock simulation
    // clears bulk material above the concave valley before the small pencil ball enters!
    let rough_d = 6.0;
    let rough_tool = flat_endmill("ctx_pencil_rough", 1, rough_d)
        .flute_length(20.0)
        .stickout(30.0)
        .build();
    let rough_id = rough_tool.id.clone();
    let rough_preset = rough_tool.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&rough_tool);
    }

    let mut rough_op = Operation::new(
        "op_pencil_prerough",
        "Pre-Rough Filleted Pocket",
        OperationKind::Adaptive3D,
    );
    rough_op.tool_id = Some(rough_id);
    rough_op.preset_id = rough_preset;
    rough_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    rough_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.25);
    rough_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.15);
    if let StrategyParams::Adaptive3D(p) = rough_op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.max_roughing_stepdown = ParamLength::from_mm(4.5);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.detect_flats = true;
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pencil3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.reference_tool_diameter = ParamLength::from_mm(ref_d);
        p.valley_threshold = ParamLength::from_mm(0.05);
        p.num_offset_passes = num_offsets;
        p.offset_stepover = ParamLength::from_mm(0.35);
    }

    drop(op);
    // Prepend roughing op so pencil op moves to `op_idx + 1`.
    let mut setup = active_setup_mut(world)?;
    setup.operations.insert(op_idx, rough_op);
    let pencil_op_idx = op_idx + 1;
    drop(setup);
    world.cursor.active_op_idx = Some(pencil_op_idx);

    world.cam_3d.extended.pencil = Some(PencilValleyState {
        op_idx: pencil_op_idx,
        ref_tool_d_mm: ref_d,
        finish_tool_d_mm: finish_d,
        num_offset_passes: num_offsets,
    });
    Ok(())
}

fn then_pencil_valley_traces_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_3d
        .extended
        .pencil
        .as_ref()
        .ok_or_else(|| StepError::MissingState("extended.pencil".to_string()))?
        .op_idx;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    let cut_segs = rep.summary.cut_move_count
        + rep.summary.finish_cut_move_count
        + rep.summary.ramp_move_count
        + rep.summary.plunge_move_count;
    if cut_segs < 4 {
        return Err(StepError::Assertion(format!(
            "3D pencil valley cleanup expected >= 4 cutting segments, got {cut_segs}"
        )));
    }
    let z_min = rep.cutting_bounds_min_wcs[2];
    if !z_min.is_finite() || z_min >= -0.2 {
        return Err(StepError::Assertion(format!(
            "3D pencil valley cleanup did not descend into concave pocket valley (z_min={z_min:.3})"
        )));
    }
    Ok(())
}

// ── 3D Parallel Cross-Pass & 3D Scallop Constant-Cusp Inside-Out ─────────────────────

fn apply_parallel_cross_pass_slope(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let pass_angle = world.rng.f64_step("par_cross_angle_deg", 0.0, 30.0, 15.0);
    let min_slope = 0.0;
    let max_slope = 75.0;

    let ball = ball_endmill("ctx_par_scallop_ball", 2, 5.0)
        .flute_length(18.0)
        .stickout(28.0)
        .build();
    let ball_id = ball.id.clone();
    let ball_preset = ball.presets.first().map(|p| p.id.clone());

    // Pre-rough the stepped-sloped-dome so volumetric simulation has clean stock for finishing!
    let rough_tool = flat_endmill("ctx_dome_rough", 1, 6.0)
        .flute_length(20.0)
        .stickout(30.0)
        .build();
    let rough_id = rough_tool.id.clone();
    let rough_preset = rough_tool.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&rough_tool);
        project.ensure_tool_embedded(&ball);
    }

    let mut rough_op = Operation::new(
        "op_dome_prerough",
        "Pre-Rough Stepped Dome",
        OperationKind::Adaptive3D,
    );
    rough_op.tool_id = Some(rough_id);
    rough_op.preset_id = rough_preset;
    rough_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    rough_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.25);
    rough_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.20);
    if let StrategyParams::Adaptive3D(p) = rough_op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.max_roughing_stepdown = ParamLength::from_mm(4.5);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.detect_flats = true;
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(ball_id);
    op.preset_id = ball_preset;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(0.08);
        p.stepover = ParamLength::from_mm(1.8);
        p.pass_angle_deg = pass_angle;
        p.cross_pass = true;
        p.cut_direction = ParallelCutDirection::OneWayClimb;
        p.min_slope_deg = min_slope;
        p.max_slope_deg = max_slope;
    }

    drop(op);
    let mut setup = active_setup_mut(world)?;
    setup.operations.insert(op_idx, rough_op);
    let par_idx = op_idx + 1;
    drop(setup);
    world.cursor.active_op_idx = Some(par_idx);

    world.cam_3d.extended.parallel_scallop = Some(ParallelScallopExtendedState {
        parallel_op_idx: Some(par_idx),
        scallop_op_idx: None,
        pass_angle_deg: pass_angle,
        min_slope_deg: min_slope,
        max_slope_deg: max_slope,
    });
    Ok(())
}

fn apply_scallop_constant_cusp(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, op_idx) = world.cursor.require_op_coords()?;

    // Ensure standalone 3D Scallop has both the ball endmill and a pre-roughing op so volumetric
    // simulation evaluates finishing against roughed stock cleanly.
    let has_prerough = world
        .project_doc()
        .and_then(|p| p.setups.get(world.active_setup_idx))
        .is_some_and(|s| s.operations.iter().any(|o| o.id == "op_dome_prerough"));

    let ball = ball_endmill("ctx_par_scallop_ball", 2, 5.0)
        .flute_length(18.0)
        .stickout(28.0)
        .build();
    let ball_id = ball.id.clone();
    let ball_preset = ball.presets.first().map(|p| p.id.clone());

    let rough_tool = flat_endmill("ctx_dome_rough", 1, 6.0)
        .flute_length(20.0)
        .stickout(30.0)
        .build();
    let rough_id = rough_tool.id.clone();
    let rough_preset = rough_tool.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&ball);
        if !has_prerough {
            project.ensure_tool_embedded(&rough_tool);
        }
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(ball_id);
    op.preset_id = ball_preset;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Scallop3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.cusp_height = ParamLength::from_mm(0.08);
        p.max_stepover = ParamLength::from_mm(1.8);
        p.min_stepover = ParamLength::from_mm(0.45);
        p.climb_milling = true;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 78.0;
        p.inside_out = true;
    }

    let scallop_idx = if !has_prerough {
        let mut rough_op = Operation::new(
            "op_dome_prerough",
            "Pre-Rough Stepped Dome",
            OperationKind::Adaptive3D,
        );
        rough_op.tool_id = Some(rough_id);
        rough_op.preset_id = rough_preset;
        rough_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        rough_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.25);
        rough_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.20);
        if let StrategyParams::Adaptive3D(p) = rough_op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
            p.max_roughing_stepdown = ParamLength::from_mm(4.5);
            p.fine_stepdown = ParamLength::from_mm(0.0);
            p.detect_flats = true;
        }
        drop(op);
        let mut setup = active_setup_mut(world)?;
        setup.operations.insert(op_idx, rough_op);
        let idx = op_idx + 1;
        drop(setup);
        world.cursor.active_op_idx = Some(idx);
        idx
    } else {
        drop(op);
        op_idx
    };

    if let Some(st) = world.cam_3d.extended.parallel_scallop.as_mut() {
        st.scallop_op_idx = Some(scallop_idx);
    } else {
        world.cam_3d.extended.parallel_scallop = Some(ParallelScallopExtendedState {
            parallel_op_idx: None,
            scallop_op_idx: Some(scallop_idx),
            pass_angle_deg: 0.0,
            min_slope_deg: 0.0,
            max_slope_deg: 78.0,
        });
    }
    Ok(())
}

fn then_parallel_cross_pass_honors_options(world: &mut BddWorld) -> Result<(), StepError> {
    let par_idx = world
        .cam_3d
        .extended
        .parallel_scallop
        .as_ref()
        .and_then(|st| st.parallel_op_idx)
        .ok_or_else(|| StepError::MissingState("parallel_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, par_idx, false)?;
    let cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cuts < 4 || rep.summary.pass_count < 2 {
        return Err(StepError::Assertion(format!(
            "3D Parallel cross-pass expected >= 4 cuts across >= 2 passes, got cuts={cuts} passes={}",
            rep.summary.pass_count
        )));
    }
    if rep.summary.rapid_move_count < 4 {
        return Err(StepError::Assertion(format!(
            "3D Parallel one-way climb expected >= 4 rapid reset links, got {}",
            rep.summary.rapid_move_count
        )));
    }
    Ok(())
}

fn then_scallop_constant_cusp_inside_out(world: &mut BddWorld) -> Result<(), StepError> {
    let sca_idx = world
        .cam_3d
        .extended
        .parallel_scallop
        .as_ref()
        .and_then(|st| st.scallop_op_idx)
        .ok_or_else(|| StepError::MissingState("scallop_op_idx".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, sca_idx, false)?;
    let cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cuts < 12 || rep.summary.cutting_distance_mm <= 0.0 {
        return Err(StepError::Assertion(format!(
            "3D Scallop constant-cusp expected >= 12 cutting segments, got {cuts}"
        )));
    }
    let span_x = rep.cutting_bounds_max_wcs[0] - rep.cutting_bounds_min_wcs[0];
    let span_y = rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1];
    if span_x < 4.0 || span_y < 4.0 {
        return Err(StepError::Assertion(format!(
            "3D Scallop inside-out cutting span ({span_x:.2}, {span_y:.2}) did not expand across surface"
        )));
    }
    Ok(())
}

// ── Wrapped 4-Axis Rotary Sketch Pocket ──────────────────────────────────────────────

fn apply_wrapped_cylindrical_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let wrap_r = world.rng.f64_step("ext_wrap_r_mm", 18.0, 22.0, 1.0);
    let pocket_w = world.rng.f64_step("ext_wrap_w_mm", 16.0, 22.0, 2.0);
    let pocket_h = world.rng.f64_step("ext_wrap_h_mm", 18.0, 24.0, 2.0);
    let pocket_depth = world.rng.f64_step("ext_wrap_d_mm", 1.5, 2.5, 0.5);

    let flat_small = find_starter_flat_endmill(1.0, 3.9)?;
    let tool_r = 0.5 * flat_small.geometry.cutting_diameter_mm();
    let tool_id = flat_small.id.clone();
    let preset_id = flat_small.presets.first().map(|p| p.id.clone());

    let setup_id = {
        let mut setup = active_setup_mut(world)?;
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(2.0 * wrap_r),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        setup.id.clone()
    };

    let sk_id = format!("sk_ext_wrap_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Wrapped Cylindrical Pocket", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_wrap_rect".to_string(),
        name: "Wrapped Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, pocket_w, pocket_h)),
    });
    sk.rebuild_regions(None);
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&flat_small);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![sketch_layer_all(&sk_id)];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -pocket_depth);
    op.passes.multiple_depths = false;
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(wrap_r),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };

    drop(op);
    world.cam_3d.extended.rotary_wrap = Some(RotaryWrapExtendedState {
        op_idx,
        wrap_radius_mm: wrap_r,
        pocket_arc_h_mm: pocket_h,
        pocket_depth_mm: pocket_depth,
        tool_radius_mm: tool_r,
    });
    Ok(())
}

fn then_wrapped_rotary_maps_sketch_accurately(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .extended
        .rotary_wrap
        .as_ref()
        .ok_or_else(|| StepError::MissingState("extended.rotary_wrap".to_string()))?
        .clone();
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, st.op_idx, false)?;
    let cut_count = rep.summary.cut_move_count
        + rep.summary.finish_cut_move_count
        + rep.summary.ramp_move_count
        + rep.summary.plunge_move_count;
    if cut_count < 4 {
        return Err(StepError::Assertion(format!(
            "wrapped rotary toolpath expected >= 4 cutting segments, got {cut_count}"
        )));
    }
    let max_y_err = rep.summary.bounds_min_wcs[1]
        .abs()
        .max(rep.summary.bounds_max_wcs[1].abs());
    if max_y_err > 1e-3 {
        return Err(StepError::Assertion(format!(
            "wrapped rotary toolpath drifted off Y=0 centerline by {max_y_err:.4} mm"
        )));
    }
    let expected_span_deg =
        ((st.pocket_arc_h_mm - 2.0 * st.tool_radius_mm).max(2.0) / st.wrap_radius_mm).to_degrees();
    if rep.rotary_angular_span_deg < expected_span_deg * 0.75 {
        return Err(StepError::Assertion(format!(
            "wrapped rotary angular span {:.2} deg < expected >= {:.2} deg",
            rep.rotary_angular_span_deg,
            expected_span_deg * 0.75
        )));
    }
    let expected_floor_z = st.wrap_radius_mm - st.pocket_depth_mm;
    let min_cut_z = rep.cutting_bounds_min_wcs[2];
    if (min_cut_z - expected_floor_z).abs() > 0.35 {
        return Err(StepError::Assertion(format!(
            "wrapped rotary floor Z {min_cut_z:.3} mm differs from wrap_r - depth ({expected_floor_z:.3} mm)"
        )));
    }
    Ok(())
}

// ── Keyway (EntryBoreCenter + Preset), SideGroove, & External Dovetail Rail ──────────

fn ensure_undercut_suite_stock(world: &mut BddWorld) -> Result<(f64, f64, String), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    if let Some(ref st) = world.cam_3d.extended.undercuts
        && st.stock_half_x_mm > 0.0
    {
        let sid = world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        return Ok((st.stock_half_x_mm, st.stock_half_y_mm, sid));
    }
    let lx = world.rng.f64_step("u4_stock_x_mm", 70.0, 90.0, 10.0);
    let ly = world.rng.f64_step("u4_stock_y_mm", 60.0, 80.0, 10.0);
    let lz = world.rng.f64_step("u4_stock_z_mm", 22.0, 26.0, 2.0);
    let mut setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(lx),
        depth_y: ParamLength::from_mm(ly),
        height_z: ParamLength::from_mm(lz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let sid = setup.id.clone();
    drop(setup);
    world.cam_3d.extended.undercuts = Some(ExtendedUndercutsState {
        stock_half_x_mm: 0.5 * lx,
        stock_half_y_mm: 0.5 * ly,
        ..ExtendedUndercutsState::default()
    });
    Ok((0.5 * lx, 0.5 * ly, sid))
}

fn apply_keyway_entry_bore_center(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (half_x, _half_y, setup_id) = ensure_undercut_suite_stock(world)?;

    let bore_xy = DVec2::new(0.0, 0.0);
    let bore_dia = 10.0;
    let keyway_half_len = (half_x - 16.0).clamp(16.0, 24.0);
    let slot_depth = 8.0;

    // 1. Sketch for prep entry bore & keyway throat + centerline
    let sk_id = format!("sk_keyway_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Keyway & Entry Bore", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "e_keyway_axis".to_string(),
        name: "Keyway Axis".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-keyway_half_len, bore_xy.y),
            DVec2::new(keyway_half_len, bore_xy.y),
        ])),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_entry_bore".to_string(),
        name: "Entry Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(bore_xy.x),
            ParamLength::from_mm(bore_xy.y),
            ParamLength::from_mm(bore_dia),
        ),
    });
    sk.rebuild_regions(None);
    let bore_region_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing entry bore sketch region".to_string()))?;

    // Separate prep sketch clearing the Ø10 entry bore + 8mm vertical throat down to slot_depth
    // so volumetric 3D simulation sees genuine pre-cleared air for the non-center-cutting slot mill.
    let sk_prep_id = format!("sk_keyway_prep_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk_prep = SketchLayer::new(&sk_prep_id, "Keyway Prep", &setup_id);
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_prep_bore".to_string(),
        name: "Prep Entry Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(bore_xy.x),
            ParamLength::from_mm(bore_xy.y),
            ParamLength::from_mm(bore_dia),
        ),
    });
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_prep_throat".to_string(),
        name: "Prep Keyway Throat".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(
            bore_xy.x,
            bore_xy.y,
            2.0 * (keyway_half_len + 3.5),
            8.2,
        )),
    });
    sk_prep.rebuild_regions(None);
    let prep_regions: Vec<String> = sk_prep.regions.iter().map(|r| r.id.clone()).collect();

    let prep_flat = flat_endmill("ctx_u4_prep_flat", 1, 4.0)
        .flute_length(18.0)
        .stickout(26.0)
        .build();
    let prep_flat_id = prep_flat.id.clone();
    let prep_flat_preset = prep_flat.presets.first().map(|p| p.id.clone());

    let keyway_tool = slot_mill("ctx_u4_keyway_slot", 2, 6.0, 3.0, 4.0, 16.0);
    let keyway_tool_id = keyway_tool.id.clone();
    let keyway_preset_id = keyway_tool.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&prep_flat);
        project.ensure_tool_embedded(&keyway_tool);
        project.sketches.push(sk);
        project.sketches.push(sk_prep);
    }

    let mut prep_op = Operation::new(
        "op_u4_keyway_prep",
        "Pre-Clear Keyway Bore & Throat",
        OperationKind::Pocket2D,
    );
    prep_op.tool_id = Some(prep_flat_id);
    prep_op.preset_id = prep_flat_preset;
    for rid in prep_regions {
        prep_op
            .selections
            .push(GeometrySelectionItem::SketchRegion {
                sketch_id: sk_prep_id.clone(),
                region_id: rid,
            });
    }
    prep_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    prep_op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -slot_depth);
    prep_op.passes.multiple_depths = true;
    prep_op.passes.max_stepdown = ParamLength::from_mm(4.0);
    prep_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    prep_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    let mut op = active_op_mut(world)?;
    op.name = "DIN 6885 Keyway".to_string();
    op.tool_id = Some(keyway_tool_id);
    op.preset_id = keyway_preset_id;
    op.selections = vec![
        GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.clone(),
            entity_id: "e_keyway_axis".to_string(),
            reverse: false,
            side_flip: false,
        },
        GeometrySelectionItem::SketchRegion {
            sketch_id: sk_id,
            region_id: bore_region_id,
        },
    ];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -slot_depth);
    if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
        p.apply_preset(SlotUndercutPreset::KeywayDin6885_8mm);
        p.entry_mode = UndercutEntryMode::EntryBoreCenter;
        p.spring_pass = true;
    }

    drop(op);
    let mut setup = active_setup_mut(world)?;
    setup.operations.insert(op_idx, prep_op);
    let keyway_idx = op_idx + 1;
    drop(setup);
    world.cursor.active_op_idx = Some(keyway_idx);

    if let Some(st) = world.cam_3d.extended.undercuts.as_mut() {
        st.keyway_op_idx = Some(keyway_idx);
        st.keyway_bore_xy = bore_xy;
    }
    Ok(())
}

fn apply_side_groove_undercut(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (half_x, half_y, setup_id) = ensure_undercut_suite_stock(world)?;

    let sk_id = format!("sk_side_groove_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Side Groove Edge", &setup_id);
    // Run parallel to the exterior +X stock wall with the centerline offset outward (`half_x + 4.2`)
    // so the Ø12mm cutting rim (r=6mm) cuts a real 2.8mm-deep side groove into the +X wall while
    // the Ø5mm relieved neck (r=2.5mm) stays completely clear in open air (`x >= half_x + 0.7mm`).
    sk.entities.push(SketchEntityEntry {
        id: "e_side_groove".to_string(),
        name: "Side Groove Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(half_x + 4.2, -half_y),
            DVec2::new(half_x + 4.2, half_y),
        ])),
    });
    sk.rebuild_regions(None);

    let tool = slot_mill("ctx_u4_side_slot", 3, 12.0, 3.5, 5.0, 18.0);
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.name = "Side Groove Undercut".to_string();
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "e_side_groove".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
        p.mode = SlotUndercutMode::SideGroove;
        p.slot_width = ParamLength::from_mm(14.0);
        p.throat_width = ParamLength::from_mm(10.0);
        p.slot_height = ParamLength::from_mm(4.5);
        p.entry_mode = UndercutEntryMode::BothEndsThrough;
        p.entry_extension = ParamLength::from_mm(8.5);
        p.spring_pass = true;
    }

    drop(op);
    if let Some(st) = world.cam_3d.extended.undercuts.as_mut() {
        st.side_groove_op_idx = Some(op_idx);
    }
    Ok(())
}

fn apply_external_dovetail_rail(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (half_x, half_y, setup_id) = ensure_undercut_suite_stock(world)?;

    let sk_id = format!("sk_ext_dove_rail_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "External Dovetail Rail", &setup_id);
    // Run along the exterior -X wall of the stock block in the +Y direction so LEFT (+1 outward
    // air side in `DovetailMode::ExternalRail`) points toward -X (open air!), keeping the relieved
    // neck completely outside the stock while the 60° angled cutter undercuts the male rail.
    sk.entities.push(SketchEntityEntry {
        id: "e_dove_rail".to_string(),
        name: "External Rail Edge".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, -half_y),
            DVec2::new(-half_x, half_y),
        ])),
    });
    sk.rebuild_regions(None);

    let tool = dovetail_cutter("ctx_u4_ext_dove", 4, 14.0, 60.0, 5.5, 5.0, 18.0);
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.name = "External Dovetail Rail".to_string();
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "e_dove_rail".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -9.0);
    if let StrategyParams::Dovetail(p) = op.strategy_mut() {
        p.mode = DovetailMode::ExternalRail;
        p.side_angle_deg = 60.0;
        p.dovetail_depth = ParamLength::from_mm(4.0);
        p.entry_mode = UndercutEntryMode::BothEndsThrough;
        p.entry_extension = ParamLength::from_mm(9.5);
        p.spring_pass = true;
    }

    drop(op);
    if let Some(st) = world.cam_3d.extended.undercuts.as_mut() {
        st.external_rail_op_idx = Some(op_idx);
    }
    Ok(())
}

fn then_keyway_enters_at_bore_center(world: &mut BddWorld) -> Result<(), StepError> {
    let (kw_idx, bore_xy) = {
        let st = world
            .cam_3d
            .extended
            .undercuts
            .as_ref()
            .ok_or_else(|| StepError::MissingState("extended.undercuts".to_string()))?;
        (
            st.keyway_op_idx
                .ok_or_else(|| StepError::MissingState("keyway_op_idx".to_string()))?,
            st.keyway_bore_xy,
        )
    };
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, kw_idx, false)?;
    let kw_cuts = rep.summary.cut_move_count
        + rep.summary.finish_cut_move_count
        + rep.summary.plunge_move_count;
    if kw_cuts < 2 {
        return Err(StepError::Assertion(format!(
            "keyway toolpath expected >= 2 cutting segments, got {kw_cuts}"
        )));
    }
    if (rep.rapid_bounds_min_wcs[0] - bore_xy.x).abs() > 0.25
        || (rep.rapid_bounds_max_wcs[0] - bore_xy.x).abs() > 0.25
        || (rep.rapid_bounds_min_wcs[1] - bore_xy.y).abs() > 0.25
        || (rep.rapid_bounds_max_wcs[1] - bore_xy.y).abs() > 0.25
    {
        return Err(StepError::Assertion(format!(
            "keyway EntryBoreCenter rapids [{:.2}..{:.2}]x[{:.2}..{:.2}] drifted from bore center {bore_xy:?}",
            rep.rapid_bounds_min_wcs[0],
            rep.rapid_bounds_max_wcs[0],
            rep.rapid_bounds_min_wcs[1],
            rep.rapid_bounds_max_wcs[1]
        )));
    }
    Ok(())
}

fn then_side_groove_enters_in_open_air(world: &mut BddWorld) -> Result<(), StepError> {
    let (sg_idx, stock_hy) = {
        let st = world
            .cam_3d
            .extended
            .undercuts
            .as_ref()
            .ok_or_else(|| StepError::MissingState("extended.undercuts".to_string()))?;
        (
            st.side_groove_op_idx
                .ok_or_else(|| StepError::MissingState("side_groove_op_idx".to_string()))?,
            st.stock_half_y_mm,
        )
    };
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, sg_idx, false)?;
    let cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    let max_y = rep.summary.bounds_min_wcs[1]
        .abs()
        .max(rep.summary.bounds_max_wcs[1].abs());
    if cuts < 2
        || (!rep
            .detected_entry_modes
            .contains(&DetectedEntryMode::OpenAir)
            && max_y <= stock_hy + 0.5)
    {
        return Err(StepError::Assertion(format!(
            "side-groove expected >= 2 cuts and open-air entry past |Y|>{stock_hy:.2} (cuts={cuts}, max_y={max_y:.2}, modes={:?})",
            rep.detected_entry_modes
        )));
    }
    Ok(())
}

fn then_external_rail_enters_in_open_air(world: &mut BddWorld) -> Result<(), StepError> {
    let (rl_idx, stock_hy) = {
        let st = world
            .cam_3d
            .extended
            .undercuts
            .as_ref()
            .ok_or_else(|| StepError::MissingState("extended.undercuts".to_string()))?;
        (
            st.external_rail_op_idx
                .ok_or_else(|| StepError::MissingState("external_rail_op_idx".to_string()))?,
            st.stock_half_y_mm,
        )
    };
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, rl_idx, false)?;
    let cuts = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    let max_y = rep.summary.bounds_min_wcs[1]
        .abs()
        .max(rep.summary.bounds_max_wcs[1].abs());
    if cuts < 2
        || (!rep
            .detected_entry_modes
            .contains(&DetectedEntryMode::OpenAir)
            && max_y <= stock_hy + 0.5)
    {
        return Err(StepError::Assertion(format!(
            "external dovetail rail expected >= 2 cuts and open-air entry past |Y|>{stock_hy:.2} (cuts={cuts}, max_y={max_y:.2}, modes={:?})",
            rep.detected_entry_modes
        )));
    }
    Ok(())
}

// ── Left-Hand Conventional Multi-Pass Spring Metric Thread Mill ────────────────────────

fn apply_left_hand_metric_thread(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let (major_d, minor_d, pitch) = features.thread_spec_mm.unwrap_or((10.0, 8.376, 1.5));

    // Exercise `chip_tools::thread_tables` lookups directly!
    let metric_specs = thread_specs_for_standard(ThreadStandardKind::IsoMetricCoarse);
    let suggested = suggest_thread_for_hole_diameter(minor_d);
    let matched = metric_specs
        .iter()
        .copied()
        .find(|s| (s.major_diameter_mm - major_d).abs() < 0.05 && (s.pitch_mm - pitch).abs() < 0.02)
        .or_else(|| suggested.first().copied())
        .ok_or_else(|| {
            StepError::Execution(format!(
                "no standard ISO Metric thread table entry matching M{major_d} x {pitch}"
            ))
        })?;
    let looked_up = find_thread_spec(matched.designation).ok_or_else(|| {
        StepError::Execution(format!(
            "find_thread_spec failed for '{}'",
            matched.designation
        ))
    })?;

    let radial_passes = 2u32;
    let spring_passes = 1u32;
    let tool_d = (looked_up.major_diameter_mm * 0.55).clamp(4.0, 6.0);
    let tm = thread_mill("ctx_lh_tm", 7, tool_d, looked_up.pitch_mm, 1);
    let tm_id = tm.id.clone();
    let tm_preset = tm.presets.first().map(|p| p.id.clone());

    let pilot_d = minor_d.min(looked_up.recommended_tap_drill_mm);
    let pilot_drill = twist_drill("ctx_lh_pilot_drill", 6, pilot_d)
        .flute_length(28.0)
        .stickout(36.0)
        .build();
    let pilot_id = pilot_drill.id.clone();
    let pilot_preset = pilot_drill.presets.first().map(|p| p.id.clone());

    let setup_id = {
        let mut setup = active_setup_mut(world)?;
        setup.post_profile = "linuxcnc".to_string();
        setup.id.clone()
    };

    // Add a companion external left-hand conventional thread sketch circle outside the plate footprint
    // so posting exercises BOTH CW (`G2`, internal LH conventional) and CCW (`G3`, external LH
    // conventional) helical arcs while clearing volumetric verification cleanly!
    let ext_boss_x = 0.5 * features.size_mm.x + looked_up.major_diameter_mm + 14.0;
    let sk_id = format!("sk_lh_ext_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "External LH Boss", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "e_lh_ext".to_string(),
        name: "External LH Thread".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(ext_boss_x),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(looked_up.major_diameter_mm),
        ),
    });
    sk.rebuild_regions(None);

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&pilot_drill);
        project.ensure_tool_embedded(&tm);
        project.sketches.push(sk);
    }

    let lz = features.size_mm.z;
    let thread_depth = (lz * 0.70).max(looked_up.pitch_mm * 3.5);
    let internal_sels = {
        let mut op = active_op_mut(world)?;
        op.tool_id = Some(tm_id.clone());
        op.preset_id = tm_preset.clone();
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -thread_depth);
        if let StrategyParams::ThreadMill(p) = op.strategy_mut() {
            p.form = ThreadFormKind::InternalHole;
            p.handedness = ThreadHandedness::LeftHand;
            p.cut_direction = ThreadCutDirection::Conventional;
            p.standard_preset = Some(looked_up.designation.to_string());
            p.major_diameter = ParamLength::from_mm(looked_up.major_diameter_mm);
            p.pitch = ParamLength::from_mm(looked_up.pitch_mm);
            p.radial_passes = radial_passes;
            p.spring_passes = spring_passes;
        }
        op.selections.clone()
    };

    // Pre-drill the internal tap-drill pilot hole so volumetric verification sees a real open hole
    // before the relieved-neck thread mill enters!
    let mut pilot_op = Operation::new(
        "op_lh_pilot_drill",
        "Pre-Drill Tap Pilot Hole",
        OperationKind::DrillBore,
    );
    pilot_op.tool_id = Some(pilot_id);
    pilot_op.preset_id = pilot_preset;
    pilot_op.selections = internal_sels;
    pilot_op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    pilot_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(thread_depth + 2.0));
    if let StrategyParams::DrillBore(p) = pilot_op.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::DeepPeck;
        p.peck_depth = ParamLength::from_mm(3.0);
        p.tip_breakthrough = false;
    }

    // Companion external LH conventional op (emits G3 helical arcs alongside G2 internal helical arcs).
    let mut ext_op = Operation::new(
        "op_lh_ext",
        "External Left-Hand Thread",
        OperationKind::ThreadMill,
    );
    ext_op.tool_id = Some(tm_id);
    ext_op.preset_id = tm_preset;
    ext_op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "e_lh_ext".to_string(),
        reverse: false,
        side_flip: false,
    }];
    ext_op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    ext_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -thread_depth);
    if let StrategyParams::ThreadMill(p) = ext_op.strategy_mut() {
        p.form = ThreadFormKind::ExternalBoss;
        p.handedness = ThreadHandedness::LeftHand;
        p.cut_direction = ThreadCutDirection::Conventional;
        p.standard_preset = Some(looked_up.designation.to_string());
        p.major_diameter = ParamLength::from_mm(looked_up.major_diameter_mm);
        p.pitch = ParamLength::from_mm(looked_up.pitch_mm);
        p.radial_passes = 1;
        p.spring_passes = 0;
    }
    let mut setup = active_setup_mut(world)?;
    setup.operations.insert(op_idx, pilot_op);
    let thread_op_idx = op_idx + 1;
    setup.operations.push(ext_op);
    drop(setup);
    world.cursor.active_op_idx = Some(thread_op_idx);

    world.post_state.thread_tool = Some(tm);
    world.post_state.thread_pitch_mm = looked_up.pitch_mm;
    world.post_state.thread_revs = 2;

    world.cam_3d.extended.thread_lh = Some(LeftHandThreadState {
        op_idx: thread_op_idx,
        designation: looked_up.designation.to_string(),
        major_diameter_mm: looked_up.major_diameter_mm,
        pitch_mm: looked_up.pitch_mm,
        radial_passes,
        spring_passes,
    });
    Ok(())
}

fn then_left_hand_thread_matches_metric_lookup(world: &mut BddWorld) -> Result<(), StepError> {
    let (op_idx, expected_pitch, radial_passes, spring_passes) = {
        let st = world
            .cam_3d
            .extended
            .thread_lh
            .as_ref()
            .ok_or_else(|| StepError::MissingState("extended.thread_lh".to_string()))?;
        (st.op_idx, st.pitch_mm, st.radial_passes, st.spring_passes)
    };
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    let min_passes = (radial_passes + spring_passes) as usize;
    if rep.arc_xy_count < min_passes {
        return Err(StepError::Assertion(format!(
            "expected >= {min_passes} CW bottom-up helical cutting arcs (radial={radial_passes}, spring={spring_passes}), got arc_xy={}",
            rep.arc_xy_count
        )));
    }
    if rep.conventional_cutting_share_pct < 80.0 {
        return Err(StepError::Assertion(format!(
            "internal Left-Hand Conventional thread must cut CW (>=80% conventional share), got {:.1}%",
            rep.conventional_cutting_share_pct
        )));
    }
    if let Some(pitch) = rep.helical_pitch_mm
        && (pitch - expected_pitch).abs() > 0.05
    {
        return Err(StepError::Assertion(format!(
            "helical pitch {pitch:.4} mm != standard metric lookup pitch {expected_pitch:.4} mm"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use chip_cam::{ArcDir, GeneratedToolpath, MotionRole, SegmentMotion3D};
    use chip_math::DVec2;

    use super::motion_is_cutting;
    use crate::registry::StepError;

    pub fn verify_pencil_valley_toolpath(tp: &GeneratedToolpath) -> Result<(), StepError> {
        let mut cut_segs = 0usize;
        let mut z_min = f64::INFINITY;
        for seg in &tp.segments_wcs {
            if motion_is_cutting(&seg.motion) {
                cut_segs += 1;
                z_min = z_min.min(seg.start_wcs.z).min(seg.end_wcs.z);
            }
        }
        if cut_segs < 4 {
            return Err(StepError::Assertion(format!(
                "3D pencil valley cleanup expected >= 4 cutting segments, got {cut_segs}"
            )));
        }
        if !z_min.is_finite() || z_min >= -0.2 {
            return Err(StepError::Assertion(format!(
                "3D pencil valley cleanup did not descend into concave pocket valley (z_min={z_min:.3})"
            )));
        }
        Ok(())
    }

    pub fn verify_parallel_cross_pass_toolpath(
        parallel_tp: &GeneratedToolpath,
        pass_angle_deg: f64,
    ) -> Result<(), StepError> {
        let rad = pass_angle_deg.to_radians();
        let dir_a = DVec2::new(rad.cos(), rad.sin());
        let dir_b = DVec2::new(-rad.sin(), rad.cos());

        let mut aligned_a = 0usize;
        let mut aligned_b = 0usize;
        let mut retract_links = 0usize;
        for seg in &parallel_tp.segments_wcs {
            if matches!(seg.motion, SegmentMotion3D::Rapid) {
                retract_links += 1;
                continue;
            }
            if !motion_is_cutting(&seg.motion) {
                continue;
            }
            let dxy = DVec2::new(
                seg.end_wcs.x - seg.start_wcs.x,
                seg.end_wcs.y - seg.start_wcs.y,
            );
            let len = dxy.length();
            if len < 0.15 {
                continue;
            }
            let u = dxy / len;
            if u.dot(dir_a).abs() > 0.90 {
                aligned_a += 1;
            } else if u.dot(dir_b).abs() > 0.90 {
                aligned_b += 1;
            }
        }
        if aligned_a == 0 || aligned_b == 0 {
            return Err(StepError::Assertion(
                "3D Parallel cross-pass must emit both primary and perpendicular passes"
                    .to_string(),
            ));
        }
        if retract_links < 4 {
            return Err(StepError::Assertion(format!(
                "3D Parallel one-way climb expected >= 4 rapid reset links, got {retract_links}"
            )));
        }
        Ok(())
    }

    pub fn verify_scallop_inside_out_toolpath(
        scallop_tp: &GeneratedToolpath,
    ) -> Result<(), StepError> {
        let mut scallop_radii: Vec<f64> = Vec::new();
        for seg in &scallop_tp.segments_wcs {
            if motion_is_cutting(&seg.motion) {
                let mid = seg.start_wcs.lerp(seg.end_wcs, 0.5);
                scallop_radii.push(mid.x.hypot(mid.y));
            }
        }
        if scallop_radii.len() < 12 {
            return Err(StepError::Assertion(
                "3D Scallop constant-cusp expected >= 12 cutting segments".to_string(),
            ));
        }
        let q = (scallop_radii.len() / 4).max(1);
        let first_avg = scallop_radii[..q].iter().sum::<f64>() / q as f64;
        let last_avg = scallop_radii[scallop_radii.len() - q..].iter().sum::<f64>() / q as f64;
        if last_avg <= first_avg + 0.5 {
            return Err(StepError::Assertion(
                "3D Scallop inside-out expected outward radial progression".to_string(),
            ));
        }
        Ok(())
    }

    pub fn verify_parallel_cross_and_scallop_inside_out(
        parallel_tp: &GeneratedToolpath,
        scallop_tp: &GeneratedToolpath,
        pass_angle_deg: f64,
    ) -> Result<(), StepError> {
        verify_parallel_cross_pass_toolpath(parallel_tp, pass_angle_deg)?;
        verify_scallop_inside_out_toolpath(scallop_tp)
    }

    pub fn verify_wrapped_rotary_toolpath(
        tp: &GeneratedToolpath,
        wrap_radius_mm: f64,
        pocket_arc_h_mm: f64,
        pocket_depth_mm: f64,
        tool_radius_mm: f64,
    ) -> Result<(), StepError> {
        let mut min_deg = f64::INFINITY;
        let mut max_deg = f64::NEG_INFINITY;
        let mut min_cut_z = f64::INFINITY;
        let mut max_y_err = 0.0_f64;
        let mut cut_count = 0usize;

        for seg in &tp.segments_wcs {
            let (a0, a1) = (seg.start_rotary_deg, seg.end_rotary_deg);
            if a0.is_finite() && a1.is_finite() && (a0.abs() > 1e-4 || a1.abs() > 1e-4) {
                min_deg = min_deg.min(a0).min(a1);
                max_deg = max_deg.max(a0).max(a1);
            }
            max_y_err = max_y_err
                .max(seg.start_wcs.y.abs())
                .max(seg.end_wcs.y.abs());
            if motion_is_cutting(&seg.motion) {
                cut_count += 1;
                min_cut_z = min_cut_z.min(seg.start_wcs.z).min(seg.end_wcs.z);
            }
        }
        if cut_count < 4 {
            return Err(StepError::Assertion(
                "wrapped rotary toolpath expected >= 4 cutting segments".to_string(),
            ));
        }
        if max_y_err > 1e-3 {
            return Err(StepError::Assertion(
                "wrapped rotary toolpath drifted off Y=0 centerline".to_string(),
            ));
        }
        let expected_span_deg =
            ((pocket_arc_h_mm - 2.0 * tool_radius_mm).max(2.0) / wrap_radius_mm).to_degrees();
        let actual_span_deg = max_deg - min_deg;
        if !actual_span_deg.is_finite() || actual_span_deg < expected_span_deg * 0.75 {
            return Err(StepError::Assertion(
                "wrapped rotary angular span below expected".to_string(),
            ));
        }
        let expected_floor_z = wrap_radius_mm - pocket_depth_mm;
        if (min_cut_z - expected_floor_z).abs() > 0.35 {
            return Err(StepError::Assertion(
                "wrapped rotary floor Z differs from expected".to_string(),
            ));
        }
        Ok(())
    }

    pub fn verify_keyway_entry_bore_center_toolpath(
        keyway_tp: &GeneratedToolpath,
        bore_xy: DVec2,
    ) -> Result<(), StepError> {
        let mut kw_cuts = 0usize;
        for seg in &keyway_tp.segments_wcs {
            if motion_is_cutting(&seg.motion) {
                kw_cuts += 1;
            }
            if (seg.end_wcs.z - seg.start_wcs.z).abs() > 1e-3 {
                let d0 =
                    DVec2::new(seg.start_wcs.x - bore_xy.x, seg.start_wcs.y - bore_xy.y).length();
                let d1 = DVec2::new(seg.end_wcs.x - bore_xy.x, seg.end_wcs.y - bore_xy.y).length();
                if d0 > 0.25 || d1 > 0.25 {
                    return Err(StepError::Assertion(
                        "keyway EntryBoreCenter vertical move drifted from bore center".to_string(),
                    ));
                }
            }
        }
        if kw_cuts < 2 {
            return Err(StepError::Assertion(
                "keyway toolpath expected >= 2 cutting segments".to_string(),
            ));
        }
        Ok(())
    }

    pub fn verify_open_air_undercut_toolpath(
        label: &str,
        tp: &GeneratedToolpath,
        stock_half_y_mm: f64,
    ) -> Result<(), StepError> {
        let mut cuts = 0usize;
        let mut entered_open_air = false;
        for seg in &tp.segments_wcs {
            if motion_is_cutting(&seg.motion) {
                cuts += 1;
            }
            if (seg.end_wcs.z - seg.start_wcs.z).abs() > 1e-3 && seg.end_wcs.z < -0.5 {
                if seg.start_wcs.y.abs() > stock_half_y_mm + 0.5 {
                    entered_open_air = true;
                } else {
                    return Err(StepError::Assertion(format!(
                        "{label} plunged inside stock Y bounds"
                    )));
                }
            }
        }
        if cuts < 2 || !entered_open_air {
            return Err(StepError::Assertion(format!(
                "{label} expected >= 2 cutting segments and open-air entry"
            )));
        }
        Ok(())
    }

    pub fn verify_keyway_side_groove_and_rail(
        keyway_tp: &GeneratedToolpath,
        side_groove_tp: &GeneratedToolpath,
        rail_tp: &GeneratedToolpath,
        bore_xy: DVec2,
        stock_half_y_mm: f64,
    ) -> Result<(), StepError> {
        verify_keyway_entry_bore_center_toolpath(keyway_tp, bore_xy)?;
        verify_open_air_undercut_toolpath("side-groove", side_groove_tp, stock_half_y_mm)?;
        verify_open_air_undercut_toolpath("external dovetail rail", rail_tp, stock_half_y_mm)
    }

    pub fn verify_left_hand_metric_thread_toolpath(
        tp: &GeneratedToolpath,
        expected_pitch_mm: f64,
        expected_radial_passes: u32,
        expected_spring_passes: u32,
    ) -> Result<(), StepError> {
        let mut cw_bottom_up_arcs = 0usize;
        let mut finish_pass_radii: Vec<f64> = Vec::new();
        let mut cut_radii_buckets: BTreeSet<i64> = BTreeSet::new();

        for seg in &tp.segments_wcs {
            if let SegmentMotion3D::Arc {
                dir,
                radius_mm,
                signed_sweep_rad,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } = seg.motion
            {
                let dz = seg.end_wcs.z - seg.start_wcs.z;
                let turns = signed_sweep_rad.abs() / std::f64::consts::TAU;
                if turns > 0.20 && dz.abs() > 0.05 {
                    if dir != ArcDir::CW || dz <= 0.0 {
                        return Err(StepError::Assertion(
                            "internal Left-Hand Conventional thread must cut CW bottom-up"
                                .to_string(),
                        ));
                    }
                    let actual_pitch = dz / turns;
                    if (actual_pitch - expected_pitch_mm).abs() > 0.05 {
                        return Err(StepError::Assertion(
                            "helical pitch != standard metric lookup pitch".to_string(),
                        ));
                    }
                    cw_bottom_up_arcs += 1;
                    cut_radii_buckets.insert((radius_mm * 100.0).round() as i64);
                    finish_pass_radii.push(radius_mm);
                }
            }
        }
        let min_passes = (expected_radial_passes + expected_spring_passes) as usize;
        if cw_bottom_up_arcs < min_passes {
            return Err(StepError::Assertion(
                "insufficient CW bottom-up helical cutting arcs".to_string(),
            ));
        }
        if expected_radial_passes >= 2 && cut_radii_buckets.len() < 2 {
            return Err(StepError::Assertion(
                "multi-pass thread milling expected >= 2 distinct radial stepover orbits"
                    .to_string(),
            ));
        }
        if expected_spring_passes >= 1 {
            let max_r = finish_pass_radii
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            let at_final_r = finish_pass_radii
                .iter()
                .filter(|&&r| (r - max_r).abs() < 0.02)
                .count();
            if at_final_r < 2 {
                return Err(StepError::Assertion(
                    "spring pass expected >= 2 helical passes at final orbit radius".to_string(),
                ));
            }
        }
        Ok(())
    }
}
