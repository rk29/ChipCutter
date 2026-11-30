//! BDD steps for 3D Surfacing & Overhang Protection, Undercuts & 3D Deburring,
//! 4th-Axis Rotary Machining, Operation Lifecycle/Rest Invalidation, Feedrate Optimization,
//! and the Machinability Advisor (`Rule 3`, `Rule 4`, `Rule 7`).

use std::sync::{Arc, atomic::AtomicBool};

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, OrientedEdgeUse, SurfaceKind,
    load_mesh_cad_document,
};
use chip_cam::{
    BoxAnchor27, ClEvent, DovetailMode, DrillCycleKind, FeedOptimizationConfig, FixedBoxXyAlign,
    FixedBoxZAlign, GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec,
    HoleMachiningMode, MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity,
    MachiningBoundaryMode, MotionRole, Operation, OperationKind, OperationMachinabilityReport,
    OperationRotaryMode, OperationStatus, ParallelCutDirection, PocketStrategyKind,
    ResolvedRotaryConfig, RestMachiningMode, RotaryAxialBoundaryMode, RotaryAxisKind,
    RotaryCutDirection, RotaryDriveMode, RotaryPatternMode, SegmentMotion3D, Setup,
    SlotUndercutMode, StockAxis, StockConfig, StrategyParams, ToolContainmentMode,
    UndercutEntryMode, WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath_with_rest,
    rotary_chuck_guard_u, validate_toolpath_rotary_chuck_clearance,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{
    ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength,
};
use chip_post::resolve_post_profile;
use chip_project::{
    BatchGenerationReport, DiagnosticSeverity, ModelEntry, ProjectDocument,
    ProjectValidationReport, compute_sha256_hex, generate_project_blocking,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CoolantMode, CutterGeometry, CuttingPreset, MILD_STEEL_1018_ID,
    ProjectMaterialSelection, SpindleDirection, SurfaceSpeedPresetSpec, Tool, ToolId,
};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{Point3, Solid, Vector3, Wire, builder};

use crate::{
    driver::{DriverGenerateRequest, DriverPostRequest},
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

// ── Dedicated BddWorld sub-state (`Cam3dState`) ──────────────────────────────────────────────────

/// State for Scenario 1: 3-axis roughing/finishing machining boundaries & rest machining.
#[derive(Debug, Clone)]
pub struct SurfaceBoundaryRestState {
    pub boundary_half_x_mm: f64,
    pub boundary_half_y_mm: f64,
    pub boss_radius_mm: f64,
    pub rough_tool_d_mm: f64,
    pub finish_tool_d_mm: f64,
    pub sketch_id: String,
    pub sketch_entity_id: String,
}

/// State for Scenario 2: 3-axis finishing overhang roof protection.
#[derive(Debug, Clone)]
pub struct OverhangProtectionState {
    pub roof_half_x_mm: f64,
    pub stem_half_x_mm: f64,
    pub part_ly_mm: f64,
    pub base_top_z_wcs: f64,
    pub roof_bottom_z_wcs: f64,
    pub roof_top_z_wcs: f64,
    pub finish_tool_d_mm: f64,
}

/// State for Scenario 3: 3D edge deburring wall-clearance trimming.
#[derive(Debug, Clone)]
pub struct DeburrWallClearanceState {
    pub wall_x_wcs: f64,
    pub wall_top_z_wcs: f64,
    pub shelf_top_z_wcs: f64,
    pub wall_clearance_mm: f64,
    pub chamfer_width_mm: f64,
    pub tip_offset_mm: f64,
    pub cutter_diameter_mm: f64,
}

/// State for Scenario 4: T-slot & dovetail undercut open-air entry/exit.
#[derive(Debug, Clone)]
pub struct UndercutOpenAirState {
    pub stock_half_x_mm: f64,
    pub stock_top_z_wcs: f64,
    pub tslot_tool_r_mm: f64,
    pub dovetail_tool_r_mm: f64,
}

/// State for Scenario 5: invalid undercut / underside deburr validation errors.
#[derive(Debug, Clone)]
pub struct UndercutValidationState {
    pub bad_deburr_op_id: String,
    pub bad_dovetail_op_id: String,
    pub bad_tslot_op_id: String,
    pub validation_report: Option<ProjectValidationReport>,
}

/// State for Scenario 6: 4th-axis rotary axial/angular bounds & chuck keep-out.
#[derive(Debug, Clone)]
pub struct RotaryBoundsState {
    pub explicit_u_start_mm: f64,
    pub explicit_u_end_mm: f64,
    pub start_angle_deg: f64,
    pub end_angle_deg: f64,
    pub chuck_guard_u_mm: f64,
    pub resolved_rotary: ResolvedRotaryConfig,
    pub tool_d_mm: f64,
}

/// State for Scenario 7: indexed multi-angle rotary stock carryover.
#[derive(Debug, Clone)]
pub struct RotaryIndexedCarryoverState {
    pub angle_first_deg: f64,
    pub angle_second_deg: f64,
}

/// State for Scenario 8: inverted rotary angular span & wrapped chuck intrusion validation.
#[derive(Debug, Clone)]
pub struct RotaryValidationState {
    pub inverted_op_id: String,
    pub wrap_chuck_op_id: String,
    pub validation_report: Option<ProjectValidationReport>,
}

/// State for Scenario 9: operation suppression & upstream roughing rest invalidation.
#[derive(Debug, Clone)]
pub struct OperationLifecycleState {
    pub rough_op_id: String,
    pub rest_op_id: String,
    pub suppressed_op_id: String,
    pub suppressed_op_name: String,
    pub suppressed_tool_number: u32,
    pub regen_batch: Option<BatchGenerationReport>,
}

/// State for Scenario 10: engagement-aware feedrate optimization vs baseline.
#[derive(Debug, Clone)]
pub struct FeedOptComparisonState {
    pub nominal_cut_feed_mm_min: f64,
    pub min_feed_fraction: f64,
    pub tool_radius_mm: f64,
    pub concave_arc_radius_mm: f64,
    pub baseline_pocket: Option<Arc<GeneratedToolpath>>,
    pub optimized_pocket: Option<Arc<GeneratedToolpath>>,
    pub baseline_drill: Option<Arc<GeneratedToolpath>>,
    pub optimized_drill: Option<Arc<GeneratedToolpath>>,
}

/// State for Scenario 11: Machinability Advisor critical hazard detection & fix resolution.
#[derive(Debug, Clone)]
pub struct MachinabilityAdvisorState {
    pub machine: MachineDefinition,
    pub initial_report: Option<OperationMachinabilityReport>,
    pub applied_fix_kind: Option<MachinabilityCheckKind>,
    pub applied_fix: Option<MachinabilityFix>,
    pub after_fix_report: Option<OperationMachinabilityReport>,
}

/// Consolidated scenario state for all 3D, Undercut, Rotary, Lifecycle, FeedOpt & Advisor steps.
#[derive(Debug, Clone, Default)]
pub struct Cam3dState {
    pub surface_boundary_rest: Option<SurfaceBoundaryRestState>,
    pub overhang_protection: Option<OverhangProtectionState>,
    pub deburr_wall: Option<DeburrWallClearanceState>,
    pub undercut_open_air: Option<UndercutOpenAirState>,
    pub undercut_validation: Option<UndercutValidationState>,
    pub rotary_bounds: Option<RotaryBoundsState>,
    pub rotary_indexed: Option<RotaryIndexedCarryoverState>,
    pub rotary_validation: Option<RotaryValidationState>,
    pub lifecycle: Option<OperationLifecycleState>,
    pub feed_opt: Option<FeedOptComparisonState>,
    pub advisor: Option<MachinabilityAdvisorState>,
}

// ── Step Registration ────────────────────────────────────────────────────────────────────────────

pub fn register(reg: &mut StepRegistry) {
    // File 1: surface_3d_and_overhangs.feature
    reg.given(
        "a setup with a curved 3D part containing a raised boss and a selected machining boundary inside the part",
        given_setup_with_bossed_3d_part_and_boundary,
    );
    reg.given(
        "a 3-axis roughing operation followed by a smaller ball-nose 3-axis finishing operation with rest machining inside that machining boundary",
        given_3axis_roughing_and_rest_finishing_ops,
    );
    reg.then(
        "both the 3-axis roughing and finishing cutting passes stay strictly within the configured machining boundary",
        then_3axis_ops_stay_within_machining_boundary,
    );
    reg.then(
        "the rest-machined 3-axis finishing pass focuses on remaining stock around the boss and skips already cleared flat areas",
        then_rest_3axis_finishing_focuses_on_boss_and_skips_flats,
    );

    reg.given(
        "a setup with a 3D part featuring an overhanging roof above a lower floor",
        given_setup_with_overhanging_roof_3d_part,
    );
    reg.given(
        "a 3-axis finishing operation covering both the overhanging roof and the lower floor",
        given_3axis_finishing_over_roof_and_floor,
    );
    reg.then(
        "no 3-axis finishing cutting pass plunges vertically through the overhanging roof or dives steeply off the overhang cliff",
        then_no_vertical_plunge_through_overhang_roof,
    );

    // File 2: undercuts_and_3d_deburr.feature
    reg.given(
        "a setup with a stepped 3D part whose lower shelf edge meets an adjacent vertical wall",
        given_setup_with_stepped_shelf_adjacent_wall,
    );
    reg.given(
        "a 3D edge deburring operation configured with a positive wall clearance on that shelf edge",
        given_deburr3d_with_wall_clearance_on_shelf_edge,
    );
    reg.then(
        "the 3D deburring cutting pass trims back short of the adjacent wall by at least the generated wall clearance without gouging nearby faces",
        then_deburr3d_trims_clear_of_adjacent_wall,
    );

    reg.given(
        "a setup with raw stock and open-ended T-slot and dovetail undercut operations using matching relieved-neck cutters",
        given_setup_with_open_ended_tslot_and_dovetail,
    );
    reg.then(
        "both the T-slot and dovetail undercut toolpaths perform all vertical plunges and retracts in open air outside the overhanging roof",
        then_undercut_plunges_and_retracts_in_open_air,
    );

    reg.given(
        "a setup containing an underside 3D deburr operation with a non-lollipop cutter, a dovetail operation with a mismatched cutter angle, and a T-slot operation with insufficient neck clearance",
        given_setup_with_invalid_undercut_and_deburr_ops,
    );
    reg.when(
        "I validate the undercut and deburr operations in the project",
        when_validate_undercut_and_deburr_ops,
    );
    reg.then(
        "validation rejects each invalid configuration with a clear error explaining the cutter, angle, or neck clearance violation",
        then_validation_rejects_invalid_undercut_and_deburr_ops,
    );

    // File 3: rotary_4axis_machining.feature
    reg.given(
        "a 4th-axis rotary setup with a 3D shaft inside cylindrical stock and a rotary chuck keep-out zone",
        given_rotary_setup_with_shaft_and_chuck,
    );
    reg.given(
        "a 4th-axis rotary surfacing operation configured with explicit axial bounds and a partial angular span extending toward the chuck",
        given_rotary_surfacing_with_explicit_bounds_and_sector,
    );
    reg.then(
        "every rotary cutting move stays within the configured axial and angular bounds and outside the rotary chuck keep-out clearance",
        then_rotary_cuts_stay_within_bounds_and_clear_of_chuck,
    );

    reg.given(
        "a 4th-axis rotary setup with a 3D bar inside cylindrical stock and sequential indexed roughing operations at distinct rotary angles with rest machining enabled",
        given_indexed_rotary_setup_with_sequential_rest_ops,
    );
    reg.then(
        "the subsequent indexed rotary roughing pass carries remaining stock from the preceding angle and cuts less material than without stock carryover",
        then_indexed_rotary_carries_stock_and_cuts_less,
    );

    reg.given(
        "a 4th-axis rotary setup containing a rotary operation with an inverted angular span and a wrapped 2D operation intruding into the rotary chuck keep-out zone",
        given_rotary_setup_with_inverted_span_and_chuck_wrap,
    );
    reg.when(
        "I validate the rotary operations in the project",
        when_validate_rotary_ops,
    );
    reg.then(
        "validation fails with an error for the inverted rotary angular span",
        then_validation_fails_for_inverted_rotary_span,
    );
    reg.then(
        "validation emits a warning that the wrapped geometry intrudes into the rotary chuck keep-out zone",
        then_validation_warns_wrapped_chuck_intrusion,
    );

    // File 4: operation_lifecycle_and_advisor.feature
    reg.given(
        "a setup containing an upstream roughing operation, a downstream rest machining operation, and an additional milling operation with generated toolpaths",
        given_setup_with_rough_rest_and_extra_generated_ops,
    );
    reg.when(
        "I suppress the additional operation, regenerate toolpaths, and post G-code for the setup",
        when_suppress_extra_op_regenerate_and_post,
    );
    reg.when(
        "I edit the upstream roughing operation parameters",
        when_edit_upstream_roughing_op,
    );
    reg.then(
        "the suppressed operation is excluded from both generated toolpaths and posted G-code",
        then_suppressed_op_excluded_from_gen_and_post,
    );
    reg.then(
        "both the edited roughing operation and the downstream rest machining operation are flagged out of date",
        then_edited_rough_and_downstream_rest_flagged_dirty,
    );

    reg.given(
        "a setup containing a pocket operation with sharp corners and tight concave arcs alongside a canned drill cycle operation",
        given_setup_with_corner_arc_pocket_and_canned_drill,
    );
    reg.when(
        "I generate toolpaths with engagement-aware feedrate optimization enabled and compare against unoptimized toolpaths",
        when_generate_and_compare_feed_optimization,
    );
    reg.then(
        "cutting moves entering sharp corners and concave arcs slow down below the nominal feedrate",
        then_feed_opt_slows_corners_and_concave_arcs,
    );
    reg.then(
        "rapid moves, plunge moves, and canned drill cycles remain completely unaltered",
        then_feed_opt_preserves_rapids_plunges_and_drills,
    );

    reg.given(
        "a setup targeting a low-power desktop machine profile and a metal workpiece material with an overly aggressive cutting operation",
        given_setup_targeting_low_power_machine_with_aggressive_cut,
    );
    reg.when(
        "I run the Machinability Advisor and apply the recommended fix for the critical hazard",
        when_run_advisor_and_apply_recommended_fix,
    );
    reg.then(
        "the initial Machinability Advisor report flags a critical cutting hazard with a recommended fix",
        then_initial_advisor_flags_critical_hazard_with_fix,
    );
    reg.then(
        "re-running the Machinability Advisor after applying the fix resolves that critical hazard",
        then_advisor_after_fix_resolves_critical_hazard,
    );
}

// ── Shared Tool & Geometry Builders ──────────────────────────────────────────────────────────────

fn make_flat_endmill(id: &str, tool_number: u32, diameter_mm: f64, flute_len_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm Flat Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (flute_len_mm + 8.0).max(24.0),
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: flute_len_mm,
            overall_length_mm: (flute_len_mm + 32.0).max(55.0),
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_flat",
            name: "Aluminum 6061",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.035,
            default_stepdown_mm: (0.4 * diameter_mm).clamp(1.0, 4.0),
            default_stepover_mm: 0.35 * diameter_mm,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_ball_endmill(id: &str, tool_number: u32, diameter_mm: f64, flute_len_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm Ball-Nose Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (flute_len_mm + 8.0).max(24.0),
        geometry: CutterGeometry::BallEndmill {
            diameter_mm,
            flute_length_mm: flute_len_mm,
            overall_length_mm: (flute_len_mm + 32.0).max(55.0),
            shank_diameter_mm: diameter_mm,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_ball",
            name: "Aluminum 6061 Finishing",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 200.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 0.35 * diameter_mm,
            default_stepover_mm: 0.25 * diameter_mm,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_chamfer_mill(id: &str, tool_number: u32, diameter_mm: f64, angle_deg: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm {angle_deg:.0}deg Chamfer Mill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm,
            tip_diameter_mm: 0.2,
            included_angle_deg: angle_deg,
            flute_length_mm: 0.5 * diameter_mm + 2.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: diameter_mm,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_chamfer",
            name: "Aluminum 6061 Deburr",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 1.0,
            default_stepover_mm: 1.0,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_slot_mill(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    cutting_thickness_mm: f64,
    neck_diameter_mm: f64,
    neck_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm T-Slot Cutter"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (neck_length_mm + cutting_thickness_mm + 6.0).max(28.0),
        geometry: CutterGeometry::SlotMill {
            diameter_mm,
            cutting_thickness_mm,
            corner_radius_mm: 0.2,
            neck_diameter_mm,
            neck_length_mm,
            shank_diameter_mm: neck_diameter_mm.max(6.0),
            overall_length_mm: 60.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_slot",
            name: "Aluminum 6061 T-Slot",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 150.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: cutting_thickness_mm * 0.8,
            default_stepover_mm: 1.0,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_dovetail_cutter(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    side_angle_deg: f64,
    cutting_height_mm: f64,
    neck_diameter_mm: f64,
    neck_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm {side_angle_deg:.0}deg Dovetail Cutter"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (neck_length_mm + cutting_height_mm + 6.0).max(28.0),
        geometry: CutterGeometry::DovetailCutter {
            diameter_mm,
            side_angle_deg,
            cutting_height_mm,
            corner_radius_mm: 0.2,
            neck_diameter_mm,
            neck_length_mm,
            shank_diameter_mm: neck_diameter_mm.max(6.0),
            overall_length_mm: 60.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_dove",
            name: "Aluminum 6061 Dovetail",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: cutting_height_mm,
            default_stepover_mm: 0.8,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_twist_drill(id: &str, tool_number: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm Twist Drill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::TwistDrill {
            diameter_mm,
            point_angle_deg: 118.0,
            flute_length_mm: 24.0,
            overall_length_mm: 58.0,
            shank_diameter_mm: diameter_mm,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_drill",
            name: "Aluminum 6061 Drill",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 80.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: diameter_mm * 0.5,
            default_stepover_mm: diameter_mm,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn write_binary_stl(tris: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(84 + tris.len() * 50);
    bytes.extend_from_slice(&[0u8; 80]);
    bytes.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nx = ab[1] * ac[2] - ab[2] * ac[1];
        let ny = ab[2] * ac[0] - ab[0] * ac[2];
        let nz = ab[0] * ac[1] - ab[1] * ac[0];
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        for v in [nx / len, ny / len, nz / len] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        for pt in [a, b, c] {
            for v in pt {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    bytes
}

/// Builds a watertight binary STL of a flat plate `[-lx/2..lx/2] x [-ly/2..ly/2]` at height `base_h`
/// topped by a centered raised cylindrical boss of radius `boss_r` and height `boss_h`, creating a
/// crisp concave corner crease around `r = boss_r` surrounded by a wide flat plateau.
fn build_bossed_plate_stl(
    lx: f64,
    ly: f64,
    base_h: f64,
    boss_r: f64,
    boss_h: f64,
    grid_n: usize,
) -> Vec<u8> {
    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let dx = lx / grid_n as f64;
    let dy = ly / grid_n as f64;
    let top_z = |x: f64, y: f64| -> f64 {
        let r = x.hypot(y);
        if r <= boss_r {
            // Smooth crown on top of a steep cylindrical shoulder so there is a sharp concave valley at r = boss_r
            let u = (r / boss_r).clamp(0.0, 1.0);
            base_h + boss_h * (0.75 + 0.25 * (1.0 - u * u))
        } else {
            base_h
        }
    };

    let mut tris: Vec<[[f32; 3]; 3]> = Vec::with_capacity(grid_n * grid_n * 2 + grid_n * 8 + 2);
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        for ix in 0..grid_n {
            let x0 = -half_x + ix as f64 * dx;
            let x1 = -half_x + (ix + 1) as f64 * dx;
            let p00 = [x0 as f32, y0 as f32, top_z(x0, y0) as f32];
            let p10 = [x1 as f32, y0 as f32, top_z(x1, y0) as f32];
            let p11 = [x1 as f32, y1 as f32, top_z(x1, y1) as f32];
            let p01 = [x0 as f32, y1 as f32, top_z(x0, y1) as f32];
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    // Bottom face (Z = 0)
    let b00 = [-half_x as f32, -half_y as f32, 0.0];
    let b10 = [half_x as f32, -half_y as f32, 0.0];
    let b11 = [half_x as f32, half_y as f32, 0.0];
    let b01 = [-half_x as f32, half_y as f32, 0.0];
    tris.push([b00, b11, b10]);
    tris.push([b00, b01, b11]);

    // Perimeter side walls
    for ix in 0..grid_n {
        let x0 = -half_x + ix as f64 * dx;
        let x1 = -half_x + (ix + 1) as f64 * dx;
        // Front wall (-Y)
        let f0 = [x0 as f32, -half_y as f32, 0.0];
        let f1 = [x1 as f32, -half_y as f32, 0.0];
        let f2 = [x1 as f32, -half_y as f32, top_z(x1, -half_y) as f32];
        let f3 = [x0 as f32, -half_y as f32, top_z(x0, -half_y) as f32];
        tris.push([f0, f2, f1]);
        tris.push([f0, f3, f2]);
        // Back wall (+Y)
        let k0 = [x0 as f32, half_y as f32, 0.0];
        let k1 = [x1 as f32, half_y as f32, 0.0];
        let k2 = [x1 as f32, half_y as f32, top_z(x1, half_y) as f32];
        let k3 = [x0 as f32, half_y as f32, top_z(x0, half_y) as f32];
        tris.push([k0, k1, k2]);
        tris.push([k0, k2, k3]);
    }
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        // Left wall (-X)
        let l0 = [-half_x as f32, y0 as f32, 0.0];
        let l1 = [-half_x as f32, y1 as f32, 0.0];
        let l2 = [-half_x as f32, y1 as f32, top_z(-half_x, y1) as f32];
        let l3 = [-half_x as f32, y0 as f32, top_z(-half_x, y0) as f32];
        tris.push([l0, l1, l2]);
        tris.push([l0, l2, l3]);
        // Right wall (+X)
        let r0 = [half_x as f32, y0 as f32, 0.0];
        let r1 = [half_x as f32, y1 as f32, 0.0];
        let r2 = [half_x as f32, y1 as f32, top_z(half_x, y1) as f32];
        let r3 = [half_x as f32, y0 as f32, top_z(half_x, y0) as f32];
        tris.push([r0, r2, r1]);
        tris.push([r0, r3, r2]);
    }

    write_binary_stl(&tris)
}

/// Builds a watertight binary STL of a lobed/tapered rotary shaft centered along the X axis
/// (`X in [-len/2, +len/2]`, radial envelope `<= base_r + lobe_amp`).
fn build_rotary_shaft_stl(
    len_mm: f64,
    base_r_mm: f64,
    lobe_amp_mm: f64,
    n_u: usize,
    n_th: usize,
) -> Vec<u8> {
    let half_l = 0.5 * len_mm;
    let du = len_mm / n_u as f64;
    let dth = std::f64::consts::TAU / n_th as f64;
    let radius_at = |u: f64, th: f64| -> f64 {
        let u_norm = (u / half_l).clamp(-1.0, 1.0);
        let axial_env = 0.5 * (1.0 + (std::f64::consts::PI * u_norm).cos());
        let lobe = 0.5 * (1.0 + (2.0 * th).cos());
        base_r_mm + lobe_amp_mm * axial_env * lobe
    };
    let pt = |u: f64, th: f64| -> [f32; 3] {
        let r = radius_at(u, th);
        [u as f32, (r * th.cos()) as f32, (r * th.sin()) as f32]
    };

    let mut tris: Vec<[[f32; 3]; 3]> = Vec::with_capacity(n_u * n_th * 2 + n_th * 2);
    for iu in 0..n_u {
        let u0 = -half_l + iu as f64 * du;
        let u1 = -half_l + (iu + 1) as f64 * du;
        for ith in 0..n_th {
            let th0 = ith as f64 * dth;
            let th1 = ((ith + 1) % n_th) as f64 * dth;
            let p00 = pt(u0, th0);
            let p10 = pt(u1, th0);
            let p11 = pt(u1, th1);
            let p01 = pt(u0, th1);
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    // End caps at -half_l and +half_l
    let c_neg = [-half_l as f32, 0.0, 0.0];
    let c_pos = [half_l as f32, 0.0, 0.0];
    for ith in 0..n_th {
        let th0 = ith as f64 * dth;
        let th1 = ((ith + 1) % n_th) as f64 * dth;
        tris.push([c_neg, pt(-half_l, th1), pt(-half_l, th0)]);
        tris.push([c_pos, pt(half_l, th0), pt(half_l, th1)]);
    }

    write_binary_stl(&tris)
}

/// Serializes an extruded `monstertruck_modeling::Solid` to STEP text.
fn serialize_solid_step(solid: Solid, filename: &str) -> Result<String, StepError> {
    let compressed = solid.compress();
    let models = StepModels::from_iter([&compressed]);
    let header = StepHeaderDescriptor {
        file_name: filename.to_string(),
        ..Default::default()
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

/// Extrudes a closed XZ polygon (ordered CCW in XZ viewed from -Y, extruded along +Y by `ly`).
fn build_extruded_xz_profile_step(
    xz_pts: &[(f64, f64)],
    ly: f64,
    filename: &str,
) -> Result<String, StepError> {
    let verts: Vec<_> = xz_pts
        .iter()
        .map(|&(x, z)| builder::vertex(Point3::new(x, 0.0, z)))
        .collect();
    let mut edges = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        edges.push(builder::line(&verts[i], &verts[(i + 1) % verts.len()]));
    }
    let profile_wire: Wire = edges.into();
    let front_face = builder::try_attach_plane(vec![profile_wire.inverse()])
        .map_err(|e| StepError::Execution(format!("attach extruded XZ profile plane: {e}")))?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, ly, 0.0));
    serialize_solid_step(solid, filename)
}

/// Builds a closed rectangular `ArcPolyline2D` centered at `(0, 0)` with half-extents `(hx, hy)`.
fn closed_rect_polyline(hx: f64, hy: f64) -> ArcPolyline2D {
    let pts = [
        DVec2::new(-hx, -hy),
        DVec2::new(hx, -hy),
        DVec2::new(hx, hy),
        DVec2::new(-hx, hy),
    ];
    let mut segs = Vec::with_capacity(4);
    for i in 0..4 {
        segs.push(ArcSegment2D::Line {
            start: pts[i],
            end: pts[(i + 1) % 4],
        });
    }
    ArcPolyline2D {
        segments: segs,
        closed: true,
    }
}

/// Computes total cutting length (`Cut | FinishCut`) of a [`GeneratedToolpath`].
fn cutting_path_length_mm(tp: &GeneratedToolpath) -> f64 {
    tp.segments_wcs
        .iter()
        .filter(|seg| {
            matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } | SegmentMotion3D::Arc {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                }
            )
        })
        .map(|s| s.length_mm())
        .sum()
}

// ── Scenario 1: 3-Axis Roughing/Finishing Boundaries & Rest Machining ────────────────────────────

fn given_setup_with_bossed_3d_part_and_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s1_part_x_mm", 60.0, 76.0, 4.0);
    let ly = world.rng.f64_step("s1_part_y_mm", 56.0, 72.0, 4.0);
    let base_h = world.rng.f64_step("s1_base_h_mm", 5.0, 8.0, 1.0);
    let boss_h = world.rng.f64_step("s1_boss_h_mm", 6.0, 9.0, 1.0);
    let boss_r = world.rng.f64_step("s1_boss_r_mm", 7.0, 10.0, 1.0);
    let margin = world.rng.f64_step("s1_boundary_inset_mm", 6.0, 9.0, 1.0);

    let bx = (0.5 * lx - margin).max(boss_r + 12.0);
    let by = (0.5 * ly - margin).max(boss_r + 12.0);
    world
        .rng
        .record_param("s1_boundary_half_x_mm", format!("{bx:.4}"));
    world
        .rng
        .record_param("s1_boundary_half_y_mm", format!("{by:.4}"));

    let stl_bytes = build_bossed_plate_stl(lx, ly, base_h, boss_r, boss_h, 36);
    let cad_doc = load_mesh_cad_document(
        "bdd_bossed_part.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load bossed STL: {e}")))?;
    let sha = compute_sha256_hex(&stl_bytes);

    let mut project = ProjectDocument::new("3D Boundary & Rest Machining Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_bossed_part.stl", &sha));
    world.set_primary_model_bytes("bdd_bossed_part.stl", stl_bytes);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — 3D Boundary & Rest",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(base_h + boss_h + 1.0),
        round_increment_mm: None,
    };

    // Closed rectangular machining boundary sketch centered in WCS XY
    let sketch_id = "sk_machining_boundary".to_string();
    let entity_id = "ent_boundary_rect".to_string();
    let mut sk = SketchLayer::new(&sketch_id, "Machining Boundary", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: entity_id.clone(),
        name: "Boundary Rectangle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(bx, by)),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.surface_boundary_rest = Some(SurfaceBoundaryRestState {
        boundary_half_x_mm: bx,
        boundary_half_y_mm: by,
        boss_radius_mm: boss_r,
        rough_tool_d_mm: 0.0,
        finish_tool_d_mm: 0.0,
        sketch_id,
        sketch_entity_id: entity_id,
    });
    Ok(())
}

fn given_3axis_roughing_and_rest_finishing_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let rough_d = world.rng.f64_step("s1_rough_tool_d_mm", 8.0, 10.0, 2.0);
    let finish_d = world.rng.f64_step("s1_finish_tool_d_mm", 3.0, 4.0, 1.0);
    let radial_stl = world.rng.f64_step("s1_rough_radial_stl_mm", 0.3, 0.5, 0.1);
    let axial_stl = world.rng.f64_step("s1_rough_axial_stl_mm", 0.3, 0.5, 0.1);

    let (sketch_id, entity_id) = {
        let st = world
            .cam_3d
            .surface_boundary_rest
            .as_mut()
            .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
        st.rough_tool_d_mm = rough_d;
        st.finish_tool_d_mm = finish_d;
        (st.sketch_id.clone(), st.sketch_entity_id.clone())
    };

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let rough_tool = make_flat_endmill("bdd_s1_rough", 1, rough_d, 20.0);
    let finish_tool = make_ball_endmill("bdd_s1_finish", 2, finish_d, 18.0);
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&finish_tool);

    let boundary_sel = GeometrySelectionItem::SketchEntity {
        sketch_id,
        entity_id,
        reverse: false,
        side_flip: false,
    };

    // Op 0: Adaptive3D roughing inside the selected boundary
    let mut op_rough = Operation::new(
        "op_s1_rough",
        "3D Adaptive Rough",
        OperationKind::Adaptive3D,
    );
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    op_rough.selections = vec![boundary_sel.clone()];
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    if let StrategyParams::Adaptive3D(p) = op_rough.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.max_roughing_stepdown = ParamLength::from_mm(3.0);
        p.fine_stepdown = ParamLength::from_mm(0.0);
    }

    // Op 1: Parallel3D finishing with Rest Machining from preceding roughing inside the same boundary
    let mut op_finish = Operation::new(
        "op_s1_finish_rest",
        "3D Parallel Rest Finish",
        OperationKind::Parallel3D,
    );
    op_finish.tool_id = Some(finish_tool.id.clone());
    op_finish.preset_id = finish_tool.presets.first().map(|p| p.id.clone());
    op_finish.selections = vec![boundary_sel];
    op_finish.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.2);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_finish.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_finish.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op_finish.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec![op_rough.id.clone()],
    };
    if let StrategyParams::Parallel3D(p) = op_finish.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.stepover = ParamLength::from_mm(0.35 * finish_d);
        p.pass_angle_deg = 0.0;
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations = vec![op_rough, op_finish];
    Ok(())
}

/// Verifies every cutting move in `tp` stays inside `[-hx + tool_r, +hx - tool_r] x [-hy + tool_r, +hy - tool_r]`
/// within `tol_mm`. Exposed publicly for negative unit testing.
pub fn verify_toolpath_inside_rect_boundary(
    tp: &GeneratedToolpath,
    boundary_half_x_mm: f64,
    boundary_half_y_mm: f64,
    tool_radius_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    let lim_x = boundary_half_x_mm - tool_radius_mm + tol_mm;
    let lim_y = boundary_half_y_mm - tool_radius_mm + tol_mm;
    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        let is_cut = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } | SegmentMotion3D::Arc {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        );
        if !is_cut {
            continue;
        }
        cut_count += 1;
        for pt in [seg.start_wcs, seg.end_wcs] {
            if pt.x.abs() > lim_x || pt.y.abs() > lim_y {
                return Err(StepError::Assertion(format!(
                    "cutting move point ({:.3}, {:.3}) exceeds configured machining boundary inset limit (±{lim_x:.3}, ±{lim_y:.3})",
                    pt.x, pt.y
                )));
            }
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "expected non-empty cutting passes inside machining boundary".to_string(),
        ));
    }
    Ok(())
}

/// Verifies that rest-machined 3D finishing produces non-empty cuts near the boss crease while
/// removing strictly less cutting path length than a full non-rest baseline and avoiding outer flat corners.
/// Exposed publicly for negative unit testing.
pub fn verify_rest_finishing_focuses_on_boss_and_skips_flats(
    tp_rest: &GeneratedToolpath,
    tp_full_baseline: &GeneratedToolpath,
    boss_radius_mm: f64,
    rough_tool_d_mm: f64,
    boundary_half_x_mm: f64,
    boundary_half_y_mm: f64,
) -> Result<(), StepError> {
    let rest_len = cutting_path_length_mm(tp_rest);
    let full_len = cutting_path_length_mm(tp_full_baseline);
    if rest_len <= 1.0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing pass emitted negligible cutting length ({rest_len:.3} mm)"
        )));
    }
    if full_len <= 1.0 {
        return Err(StepError::Assertion(
            "full non-rest baseline finishing toolpath has negligible cutting length".to_string(),
        ));
    }
    if rest_len >= 0.85 * full_len {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing cut length ({rest_len:.2} mm) did not substantially skip cleared flats compared to full finishing ({full_len:.2} mm)"
        )));
    }

    // Verify cutting passes actually engage the boss crease vicinity and skip the far flat outer margin
    let crease_outer_r = boss_radius_mm + 0.75 * rough_tool_d_mm + 2.0;
    let mut near_boss_pts = 0usize;
    let mut far_flat_pts = 0usize;
    let far_thresh_r = (boss_radius_mm + rough_tool_d_mm + 4.5)
        .min(boundary_half_x_mm.min(boundary_half_y_mm) - 1.0);

    for seg in &tp_rest.segments_wcs {
        if !matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut | MotionRole::Cut,
                ..
            }
        ) {
            continue;
        }
        let mid = seg.sample_point(0.5);
        let r = mid.x.hypot(mid.y);
        if r <= crease_outer_r {
            near_boss_pts += 1;
        }
        if r > far_thresh_r {
            far_flat_pts += 1;
        }
    }

    if near_boss_pts == 0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing emitted zero cutting passes near the boss crease (r <= {crease_outer_r:.2} mm)"
        )));
    }
    if far_flat_pts > 0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing emitted {far_flat_pts} cutting move(s) on already cleared outer flat area (r > {far_thresh_r:.2} mm)"
        )));
    }
    Ok(())
}

fn then_3axis_ops_stay_within_machining_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .surface_boundary_rest
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp_rough) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached 3D roughing toolpath".to_string()))?;
    let (_, tp_finish) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 1, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached 3D finishing toolpath".to_string()))?;

    verify_toolpath_inside_rect_boundary(
        &tp_rough,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
        0.5 * st.rough_tool_d_mm,
        0.35,
    )?;
    verify_toolpath_inside_rect_boundary(
        &tp_finish,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
        0.5 * st.finish_tool_d_mm,
        0.35,
    )?;
    Ok(())
}

fn then_rest_3axis_finishing_focuses_on_boss_and_skips_flats(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .surface_boundary_rest
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let (_, tp_rest) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 1, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached rest 3D finishing toolpath".to_string()))?;

    // Build an identical non-rest baseline Parallel3D toolpath to quantify rest savings directly
    let setup = &project.setups[world.active_setup_idx];
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup for baseline: {e}")))?;
    let mut full_op = setup.operations[1].clone();
    full_op.passes.rest_machining.mode = RestMachiningMode::Disabled;
    let finish_tool_id = full_op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("finish tool_id".to_string()))?;
    let finish_tool = project
        .tool(finish_tool_id)
        .ok_or_else(|| StepError::MissingState("finish tool".to_string()))?;
    let cancel = AtomicBool::new(false);
    let tp_full = generate_operation_toolpath_with_rest(&chip_cam::OperationGenRequest {
        doc: cad_doc,
        sketches: &project.sketches,
        setup: &resolved,
        op: &full_op,
        tool: finish_tool,
        clearing_tool: None,
        display_unit: project.display_units,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &project.avoid_regions,
        cancel: &cancel,
    })
    .map_err(|e| StepError::Execution(format!("generate non-rest baseline: {e}")))?;

    verify_rest_finishing_focuses_on_boss_and_skips_flats(
        &tp_rest,
        &tp_full,
        st.boss_radius_mm,
        st.rough_tool_d_mm,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
    )
}

// ── Scenario 2: 3-Axis Finishing Overhang Roof Protection ────────────────────────────────────────

fn given_setup_with_overhanging_roof_3d_part(world: &mut BddWorld) -> Result<(), StepError> {
    let base_half_x = world.rng.f64_step("s2_base_half_x_mm", 34.0, 42.0, 2.0);
    let roof_half_x = world.rng.f64_step("s2_roof_half_x_mm", 18.0, 24.0, 2.0);
    let overhang_wing = world.rng.f64_step("s2_overhang_wing_mm", 7.0, 10.0, 1.0);
    let stem_half_x = (roof_half_x - overhang_wing).max(6.0);
    let ly = world.rng.f64_step("s2_part_ly_mm", 28.0, 38.0, 2.0);
    let base_h = world.rng.f64_step("s2_base_h_mm", 4.0, 6.0, 1.0);
    let cavity_h = world.rng.f64_step("s2_cavity_h_mm", 7.0, 10.0, 1.0);
    let roof_t = world.rng.f64_step("s2_roof_t_mm", 4.0, 6.0, 1.0);

    let roof_bot_z = base_h + cavity_h;
    let roof_top_z = roof_bot_z + roof_t;

    // Extruded symmetric T-overhang above a wide exposed lower floor
    let profile = [
        (-base_half_x, 0.0),
        (base_half_x, 0.0),
        (base_half_x, base_h),
        (stem_half_x, base_h),
        (stem_half_x, roof_bot_z),
        (roof_half_x, roof_bot_z),
        (roof_half_x, roof_top_z),
        (-roof_half_x, roof_top_z),
        (-roof_half_x, roof_bot_z),
        (-stem_half_x, roof_bot_z),
        (-stem_half_x, base_h),
        (-base_half_x, base_h),
    ];
    let step_text = build_extruded_xz_profile_step(&profile, ly, "bdd_overhang_roof.step")?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_overhang_roof.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load overhang roof STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());

    let mut project = ProjectDocument::new("3D Finishing Overhang Protection Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_overhang_roof.step", &sha));
    world.set_primary_model_bytes("bdd_overhang_roof.step", step_text.into_bytes());

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Overhang Finishing",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(roof_top_z + 0.5),
        round_increment_mm: None,
    };

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve overhang setup: {e}")))?;
    let z_shift = resolved.model_aabb_wcs.max.z - roof_top_z;

    project.setups = vec![setup];
    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.overhang_protection = Some(OverhangProtectionState {
        roof_half_x_mm: roof_half_x,
        stem_half_x_mm: stem_half_x,
        part_ly_mm: ly,
        base_top_z_wcs: base_h + z_shift,
        roof_bottom_z_wcs: roof_bot_z + z_shift,
        roof_top_z_wcs: roof_top_z + z_shift,
        finish_tool_d_mm: 0.0,
    });
    Ok(())
}

fn given_3axis_finishing_over_roof_and_floor(world: &mut BddWorld) -> Result<(), StepError> {
    let ball_d = world.rng.f64_step("s2_ball_d_mm", 3.0, 5.0, 1.0);
    if let Some(st) = world.cam_3d.overhang_protection.as_mut() {
        st.finish_tool_d_mm = ball_d;
    }

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool = make_ball_endmill("bdd_s2_ball", 1, ball_d, 20.0);
    project.ensure_tool_embedded(&tool);

    let mut op = Operation::new(
        "op_s2_finish",
        "Parallel 3D Overhang Finish",
        OperationKind::Parallel3D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.2);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.stepover = ParamLength::from_mm(0.55 * ball_d);
        // Pass along X so scanlines cross directly over the overhanging roof cliff onto the exposed lower floor
        p.pass_angle_deg = 0.0;
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    project.setups[world.active_setup_idx].operations = vec![op];
    Ok(())
}

/// Verifies that 3-axis finishing covers both the overhanging roof and exposed lower floor,
/// NEVER plunges through the overhanging roof footprint below `roof_top_z_wcs`, and NEVER dives
/// steeply (`> 70°` downward with drop > `max_drop_mm`) on a `FinishCut` move off the overhang cliff.
/// Exposed publicly for negative unit testing.
pub fn verify_finishing_overhang_protection(
    tp: &GeneratedToolpath,
    st: &OverhangProtectionState,
) -> Result<(), StepError> {
    const TAN_70_DEG: f64 = 2.747_477_419_454_622;
    let tool_r = 0.5 * st.finish_tool_d_mm;
    let max_drop_mm = (0.5 * st.finish_tool_d_mm).max(1.5);
    let roof_inner_x = (st.roof_half_x_mm - tool_r - 0.35).max(0.5 * st.stem_half_x_mm);
    let roof_inner_y = 0.5 * st.part_ly_mm - tool_r - 0.35;

    let mut roof_cut_count = 0usize;
    let mut lower_floor_cut_count = 0usize;

    for seg in &tp.segments_wcs {
        let is_non_rapid = !matches!(seg.motion, SegmentMotion3D::Rapid);
        let is_finish_cut = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut | MotionRole::Cut,
                ..
            }
        );

        if is_finish_cut {
            let dz_drop = seg.start_wcs.z - seg.end_wcs.z;
            let dxy = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
            if dz_drop > max_drop_mm && dz_drop > TAN_70_DEG * dxy {
                return Err(StepError::Assertion(format!(
                    "3-axis finishing emitted an unprotected steep downward FinishCut dive off overhang cliff: {:?} -> {:?} (dz_drop={dz_drop:.3} mm, dxy={dxy:.3} mm)",
                    seg.start_wcs, seg.end_wcs
                )));
            }
            let mid = seg.sample_point(0.5);
            if mid.x.abs() <= roof_inner_x && mid.z >= st.roof_top_z_wcs - 0.5 {
                roof_cut_count += 1;
            }
            if mid.x.abs() >= st.roof_half_x_mm + tool_r + 0.5 && mid.z <= st.base_top_z_wcs + 0.5 {
                lower_floor_cut_count += 1;
            }
        }

        if is_non_rapid {
            // Sample points along segment: inside the overhanging roof interior footprint,
            // tool tip MUST NEVER drop below the roof top surface (would plunge through roof!).
            for k in 0..=4 {
                let pt = seg.sample_point(k as f64 / 4.0);
                if pt.x.abs() < roof_inner_x
                    && pt.y.abs() < roof_inner_y
                    && pt.z < st.roof_top_z_wcs - 0.25
                {
                    return Err(StepError::Assertion(format!(
                        "3-axis finishing move penetrated beneath overhanging roof at ({:.2}, {:.2}, {:.2}) (roof top Z={:.2} mm, roof bottom Z={:.2} mm)",
                        pt.x, pt.y, pt.z, st.roof_top_z_wcs, st.roof_bottom_z_wcs
                    )));
                }
            }
        }
    }

    if roof_cut_count == 0 {
        return Err(StepError::Assertion(
            "3-axis finishing emitted zero cutting passes across the overhanging roof".to_string(),
        ));
    }
    if lower_floor_cut_count == 0 {
        return Err(StepError::Assertion(
            "3-axis finishing emitted zero cutting passes across the exposed lower floor"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_no_vertical_plunge_through_overhang_roof(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .overhang_protection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("overhang_protection".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached overhang finishing toolpath".to_string()))?;
    verify_finishing_overhang_protection(&tp, st)
}

// ── Scenario 3: 3D Edge Deburring Wall-Clearance Trimming ────────────────────────────────────────

fn given_setup_with_stepped_shelf_adjacent_wall(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s3_part_x_mm", 54.0, 72.0, 4.0);
    let ly = world.rng.f64_step("s3_part_y_mm", 32.0, 46.0, 2.0);
    let wall_w = world.rng.f64_step("s3_wall_w_mm", 12.0, 18.0, 2.0);
    let shelf_h = world.rng.f64_step("s3_shelf_h_mm", 8.0, 12.0, 2.0);
    let wall_extra = world.rng.f64_step("s3_wall_extra_h_mm", 12.0, 18.0, 2.0);
    let wall_h = shelf_h + wall_extra;

    // L-shaped stepped block: tall vertical wall on X in [0, wall_w], lower shelf on X in [wall_w, lx]
    let profile = [
        (0.0, 0.0),
        (lx, 0.0),
        (lx, shelf_h),
        (wall_w, shelf_h),
        (wall_w, wall_h),
        (0.0, wall_h),
    ];
    let step_text = build_extruded_xz_profile_step(&profile, ly, "bdd_stepped_deburr.step")?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_stepped_deburr.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load stepped deburr STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());

    let mut project = ProjectDocument::new("3D Edge Deburring Wall Clearance Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_stepped_deburr.step", &sha));
    world.set_primary_model_bytes("bdd_stepped_deburr.step", step_text.into_bytes());

    let mut setup = Setup::new("setup_1", "Setup 1 — 3D Deburr", WorkOffsetSlot::G54);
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
        sheet_thickness_z: ParamLength::from_mm(wall_h),
        round_increment_mm: None,
    };

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve stepped deburr setup: {e}")))?;
    let wall_pt_wcs = resolved
        .frame
        .world_to_local_point(DVec3::new(wall_w, 0.0, wall_h));
    let shelf_pt_wcs = resolved
        .frame
        .world_to_local_point(DVec3::new(wall_w, 0.0, shelf_h));

    project.setups = vec![setup];
    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.deburr_wall = Some(DeburrWallClearanceState {
        wall_x_wcs: wall_pt_wcs.x,
        wall_top_z_wcs: wall_pt_wcs.z,
        shelf_top_z_wcs: shelf_pt_wcs.z,
        wall_clearance_mm: 0.0,
        chamfer_width_mm: 0.0,
        tip_offset_mm: 0.0,
        cutter_diameter_mm: 0.0,
    });
    Ok(())
}

fn given_deburr3d_with_wall_clearance_on_shelf_edge(world: &mut BddWorld) -> Result<(), StepError> {
    let cutter_d = world.rng.f64_step("s3_chamfer_d_mm", 6.0, 8.0, 2.0);
    let chamfer_w = world.rng.f64_step("s3_chamfer_w_mm", 0.4, 0.7, 0.1);
    let tip_offset = world.rng.f64_step("s3_tip_offset_mm", 0.5, 0.8, 0.1);
    // Positive wall clearance compatible with the chamfer bevel wedge margin
    let wall_clear = world.rng.f64_step("s3_wall_clearance_mm", 0.10, 0.20, 0.05);

    let (wall_x_wcs, shelf_z_wcs) = {
        let st = world
            .cam_3d
            .deburr_wall
            .as_mut()
            .ok_or_else(|| StepError::MissingState("deburr_wall".to_string()))?;
        st.cutter_diameter_mm = cutter_d;
        st.chamfer_width_mm = chamfer_w;
        st.tip_offset_mm = tip_offset;
        st.wall_clearance_mm = wall_clear;
        (st.wall_x_wcs, st.shelf_top_z_wcs)
    };

    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let resolved = project.setups[world.active_setup_idx]
        .resolve_immutable(cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve deburr setup: {e}")))?;

    // Find the horizontal convex shelf edge at Z ≈ shelf_z_wcs running from X = wall_x_wcs outward along +X
    let target_edge = cad_doc
        .edges
        .iter()
        .find(|edge| {
            let b_min = resolved.frame.world_to_local_point(edge.aabb_mm.min);
            let b_max = resolved.frame.world_to_local_point(edge.aabb_mm.max);
            let z_lo = b_min.z.min(b_max.z);
            let z_hi = b_min.z.max(b_max.z);
            let x_lo = b_min.x.min(b_max.x);
            let x_hi = b_min.x.max(b_max.x);
            let y_lo = b_min.y.min(b_max.y);
            let y_hi = b_min.y.max(b_max.y);
            (z_lo - shelf_z_wcs).abs() < 0.05
                && (z_hi - shelf_z_wcs).abs() < 0.05
                && (x_lo - wall_x_wcs).abs() < 0.05
                && (x_hi - x_lo) > 15.0
                && (y_hi - y_lo) < 0.05
                && y_lo.abs() < 0.05
        })
        .ok_or_else(|| {
            StepError::Execution("failed to locate stepped shelf edge meeting wall".to_string())
        })?;
    let edge_binding = cad_doc
        .bind_edge(target_edge.id)
        .ok_or_else(|| StepError::Execution("failed to bind stepped shelf edge".to_string()))?;
    let body_id = cad_doc
        .bodies
        .first()
        .map(|b| b.id)
        .ok_or_else(|| StepError::Execution("missing CAD body for deburr".to_string()))?;

    let tool = make_chamfer_mill("bdd_s3_chamfer", 1, cutter_d, 90.0);
    project.ensure_tool_embedded(&tool);

    let mut op = Operation::new("op_s3_deburr", "3D Shelf Deburr", OperationKind::Deburr3D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections = vec![GeometrySelectionItem::OpenChain {
        body_id,
        start_edge: edge_binding.clone(),
        end_edge: edge_binding,
        resolved_edges: vec![OrientedEdgeUse {
            edge_id: target_edge.id,
            forward: true,
        }],
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Deburr3D(p) = op.strategy_mut() {
        p.auto_detect_edges = false;
        p.chamfer_width = ParamLength::from_mm(chamfer_w);
        p.tip_offset = ParamLength::from_mm(tip_offset);
        p.wall_clearance = ParamLength::from_mm(wall_clear);
        p.edge_extension = ParamLength::from_mm(0.0);
    }

    project.setups[world.active_setup_idx].operations = vec![op];
    Ok(())
}

/// Verifies that the 3D deburring cutting pass trims back short of the adjacent raised wall
/// (`x <= wall_x_wcs, y >= 0.0`) by at least `0.5 * cutter_diameter_mm + wall_clearance_mm - tol_mm`
/// in exact 2D Euclidean distance without gouging nearby faces.
/// Exposed publicly for negative unit testing.
pub fn verify_deburr3d_wall_clearance(
    tp: &GeneratedToolpath,
    st: &DeburrWallClearanceState,
    tol_mm: f64,
) -> Result<(), StepError> {
    let tool_r = 0.5 * st.cutter_diameter_mm;
    let min_safe_dist = tool_r + st.wall_clearance_mm - tol_mm;
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        let is_cut = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } | SegmentMotion3D::Arc {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        );
        if !is_cut {
            continue;
        }
        cut_count += 1;
        for k in 0..=4 {
            let pt = seg.sample_point(k as f64 / 4.0);
            if pt.z < st.wall_top_z_wcs - 0.05 {
                // Nearest point on raised vertical wall solid (`x <= wall_x_wcs, y >= 0.0`)
                let dx = (pt.x - st.wall_x_wcs).max(0.0);
                let dy = (0.0 - pt.y).max(0.0);
                let wall_dist = dx.hypot(dy);
                if wall_dist < min_safe_dist {
                    return Err(StepError::Assertion(format!(
                        "3D deburr cutting pass intruded toward adjacent wall at ({:.3}, {:.3}): wall distance={wall_dist:.3} mm < min safe {min_safe_dist:.3} mm (cutter R={tool_r:.3} mm, wall clearance={:.3} mm)",
                        pt.x, pt.y, st.wall_clearance_mm
                    )));
                }
            }
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "3D deburr emitted zero cutting segments along the open shelf edge".to_string(),
        ));
    }
    Ok(())
}

fn then_deburr3d_trims_clear_of_adjacent_wall(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .deburr_wall
        .as_ref()
        .ok_or_else(|| StepError::MissingState("deburr_wall".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached deburr3d toolpath".to_string()))?;
    verify_deburr3d_wall_clearance(&tp, st, 0.08)
}

// ── Scenario 4: Undercut T-Slot & Dovetail Open-Air Entry/Exit ───────────────────────────────────

fn given_setup_with_open_ended_tslot_and_dovetail(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s4_stock_x_mm", 80.0, 110.0, 10.0);
    let ly = world.rng.f64_step("s4_stock_y_mm", 70.0, 90.0, 10.0);
    let lz = world.rng.f64_step("s4_stock_z_mm", 22.0, 28.0, 2.0);
    let half_x = 0.5 * lx;

    // T-slot parameters & matched relieved-neck T-slot cutter
    let tslot_tool_d = world.rng.f64_step("s4_tslot_tool_d_mm", 10.0, 12.0, 2.0);
    let tslot_width = tslot_tool_d + world.rng.f64_step("s4_tslot_extra_w_mm", 2.0, 3.0, 0.5);
    let tslot_throat = world.rng.f64_step("s4_tslot_throat_w_mm", 8.0, 9.0, 0.5);
    let tslot_neck_d = (tslot_throat - (tslot_width - tslot_tool_d) - 1.5).clamp(4.0, 5.5);
    let tslot_height = world.rng.f64_step("s4_tslot_height_mm", 5.0, 6.5, 0.5);
    let tslot_depth = world.rng.f64_step("s4_tslot_depth_mm", 12.0, 15.0, 1.0);

    // Dovetail parameters & matched relieved-neck dovetail cutter (sized so top_d >= 6 mm > neck_d)
    let dove_angle = world
        .rng
        .pick("s4_dovetail_angle_deg", &[45.0_f64, 60.0_f64])
        .copied()
        .unwrap_or(60.0);
    let dove_depth = world.rng.f64_step("s4_dovetail_depth_mm", 3.5, 4.5, 0.5);
    let dove_tool_d = (2.0 * dove_depth / dove_angle.to_radians().tan() + 6.5).ceil();
    let dove_top_d =
        CutterGeometry::dovetail_top_diameter_mm(dove_tool_d, dove_angle, dove_depth, 0.2);
    let dove_throat = (dove_top_d + 2.0).ceil();
    let dove_neck_d = (dove_top_d - 1.5).max(3.5);
    let dove_bottom_z = -(dove_depth + 6.0);

    let entry_mode = world
        .rng
        .pick(
            "s4_entry_mode",
            &[
                UndercutEntryMode::OpenEnd,
                UndercutEntryMode::BothEndsThrough,
            ],
        )
        .copied()
        .unwrap_or(UndercutEntryMode::OpenEnd);

    let mut project = ProjectDocument::new("Undercut Open-Air Entry Exit Project");
    let tslot_tool = make_slot_mill(
        "bdd_s4_tslot",
        1,
        tslot_tool_d,
        3.5,
        tslot_neck_d,
        tslot_depth + 4.0,
    );
    let dove_tool = make_dovetail_cutter(
        "bdd_s4_dove",
        2,
        dove_tool_d,
        dove_angle,
        dove_depth + 1.0,
        dove_neck_d,
        dove_bottom_z.abs() + 4.0,
    );
    project.ensure_tool_embedded(&tslot_tool);
    project.ensure_tool_embedded(&dove_tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Undercuts", WorkOffsetSlot::G54);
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

    // Sketch with two full-through open-ended centerlines from -half_x to +half_x
    let mut sk = SketchLayer::new("sk_undercuts", "Undercut Centerlines", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_tslot".to_string(),
        name: "T-Slot Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-half_x, -15.0),
                end: DVec2::new(half_x, -15.0),
            }],
            closed: false,
        }),
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_dovetail".to_string(),
        name: "Dovetail Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-half_x, 15.0),
                end: DVec2::new(half_x, 15.0),
            }],
            closed: false,
        }),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    // Op 0: T-Slot Undercut
    let mut op_tslot = Operation::new(
        "op_s4_tslot",
        "T-Slot Undercut",
        OperationKind::SlotUndercut,
    );
    op_tslot.tool_id = Some(tslot_tool.id.clone());
    op_tslot.preset_id = tslot_tool.presets.first().map(|p| p.id.clone());
    op_tslot.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_undercuts".to_string(),
        entity_id: "ent_tslot".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_tslot.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_tslot.heights.bottom = HeightSpec::new(HeightReference::StockTop, -tslot_depth);
    if let StrategyParams::SlotUndercut(p) = op_tslot.strategy_mut() {
        p.mode = SlotUndercutMode::TSlot;
        p.slot_width = ParamLength::from_mm(tslot_width);
        p.throat_width = ParamLength::from_mm(tslot_throat);
        p.slot_height = ParamLength::from_mm(tslot_height);
        p.entry_mode = entry_mode;
        p.entry_extension = ParamLength::from_mm(0.5 * tslot_tool_d + 2.5);
    }

    // Op 1: Internal Dovetail Undercut
    let mut op_dove = Operation::new("op_s4_dove", "Dovetail Undercut", OperationKind::Dovetail);
    op_dove.tool_id = Some(dove_tool.id.clone());
    op_dove.preset_id = dove_tool.presets.first().map(|p| p.id.clone());
    op_dove.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_undercuts".to_string(),
        entity_id: "ent_dovetail".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_dove.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_dove.heights.bottom = HeightSpec::new(HeightReference::StockTop, dove_bottom_z);
    if let StrategyParams::Dovetail(p) = op_dove.strategy_mut() {
        p.mode = DovetailMode::InternalSlot;
        p.side_angle_deg = dove_angle;
        p.top_throat_width = ParamLength::from_mm(dove_throat);
        p.dovetail_depth = ParamLength::from_mm(dove_depth);
        p.entry_mode = entry_mode;
        p.entry_extension = ParamLength::from_mm(0.5 * dove_tool_d + 2.5);
    }

    setup.operations = vec![op_tslot, op_dove];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.undercut_open_air = Some(UndercutOpenAirState {
        stock_half_x_mm: half_x,
        stock_top_z_wcs: 0.0,
        tslot_tool_r_mm: 0.5 * tslot_tool_d,
        dovetail_tool_r_mm: 0.5 * dove_tool_d,
    });
    Ok(())
}

/// Verifies an undercut toolpath cuts horizontally beneath `stock_top_z_wcs` inside the stock while
/// performing ALL vertical moves (`|dz| > 1e-4`) strictly in open air outside `stock_half_x_mm + tool_r_mm`.
/// Exposed publicly for negative unit testing.
pub fn verify_undercut_open_air_entry_exit(
    tp: &GeneratedToolpath,
    stock_half_x_mm: f64,
    stock_top_z_wcs: f64,
    tool_r_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    let min_open_air_x = stock_half_x_mm + tool_r_mm - 0.05;
    let mut interior_horizontal_cuts = 0usize;

    for seg in &tp.segments_wcs {
        let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
        if dz > 1e-4 {
            // Any vertical plunge/retract reaching below stock top MUST occur completely outside stock footprint
            if (seg.start_wcs.z < stock_top_z_wcs - 1e-3 || seg.end_wcs.z < stock_top_z_wcs - 1e-3)
                && (seg.start_wcs.x.abs() < min_open_air_x || seg.end_wcs.x.abs() < min_open_air_x)
            {
                return Err(StepError::Assertion(format!(
                    "{label} vertical move {:?} -> {:?} plunged/retracted through overhanging roof inside |X| < {min_open_air_x:.2} mm",
                    seg.start_wcs, seg.end_wcs
                )));
            }
        } else if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) && seg.start_wcs.z < stock_top_z_wcs - 0.5
        {
            let mid = seg.sample_point(0.5);
            if mid.x.abs() < stock_half_x_mm {
                interior_horizontal_cuts += 1;
            }
        }
    }

    if interior_horizontal_cuts == 0 {
        return Err(StepError::Assertion(format!(
            "{label} emitted zero horizontal undercut passes beneath stock top"
        )));
    }
    Ok(())
}

fn then_undercut_plunges_and_retracts_in_open_air(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .undercut_open_air
        .as_ref()
        .ok_or_else(|| StepError::MissingState("undercut_open_air".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp_tslot) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached T-slot toolpath".to_string()))?;
    let (_, tp_dove) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 1, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached dovetail toolpath".to_string()))?;

    verify_undercut_open_air_entry_exit(
        &tp_tslot,
        st.stock_half_x_mm,
        st.stock_top_z_wcs,
        st.tslot_tool_r_mm,
        "T-Slot undercut",
    )?;
    verify_undercut_open_air_entry_exit(
        &tp_dove,
        st.stock_half_x_mm,
        st.stock_top_z_wcs,
        st.dovetail_tool_r_mm,
        "Dovetail undercut",
    )?;
    Ok(())
}

// ── Scenario 5: Invalid Undercut / Underside Deburr Validation Errors ────────────────────────────

fn given_setup_with_invalid_undercut_and_deburr_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s5_plate_x_mm", 70.0, 90.0, 10.0);
    let ly = world.rng.f64_step("s5_plate_y_mm", 60.0, 80.0, 10.0);
    let lz = world.rng.f64_step("s5_plate_z_mm", 18.0, 24.0, 2.0);
    let step_text = build_parametric_plate_step(
        "bdd_invalid_undercut.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[],
        false,
    )?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_invalid_undercut.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());

    let chamfer_d = world.rng.f64_step("s5_chamfer_d_mm", 6.0, 8.0, 2.0);
    let target_dove_angle = world
        .rng
        .pick("s5_target_dove_angle", &[45.0_f64, 60.0_f64])
        .copied()
        .unwrap_or(60.0);
    let wrong_dove_angle = if (target_dove_angle - 60.0).abs() < 1.0 {
        45.0
    } else {
        60.0
    };
    let throat_w = world.rng.f64_step("s5_throat_w_mm", 7.0, 9.0, 0.5);
    let oversized_neck_d = throat_w + world.rng.f64_step("s5_neck_excess_mm", 0.5, 1.5, 0.5);

    let mut project = ProjectDocument::new("Invalid Undercut & Deburr Validation Project");
    project.models.push(ModelEntry::new(
        "model_1",
        "bdd_invalid_undercut.step",
        &sha,
    ));
    world.set_primary_model_bytes("bdd_invalid_undercut.step", step_text.into_bytes());

    let chamfer_tool = make_chamfer_mill("bdd_s5_chamfer", 1, chamfer_d, 90.0);
    let bad_dove_tool =
        make_dovetail_cutter("bdd_s5_bad_dove", 2, 12.0, wrong_dove_angle, 6.0, 5.0, 18.0);
    let bad_slot_tool = make_slot_mill("bdd_s5_bad_slot", 3, 14.0, 4.0, oversized_neck_d, 18.0);
    project.ensure_tool_embedded(&chamfer_tool);
    project.ensure_tool_embedded(&bad_dove_tool);
    project.ensure_tool_embedded(&bad_slot_tool);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Invalid Undercuts",
        WorkOffsetSlot::G54,
    );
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
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    let mut sk = SketchLayer::new("sk_s5", "Slot Lines", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_line".to_string(),
        name: "Slot Axis".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-0.5 * lx, 0.0),
                end: DVec2::new(0.5 * lx, 0.0),
            }],
            closed: false,
        }),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    // 1. Underside 3D deburr with non-lollipop chamfer mill
    let mut op_deburr = Operation::new(
        "op_s5_bad_deburr",
        "Underside Deburr Bad Tool",
        OperationKind::Deburr3D,
    );
    op_deburr.tool_id = Some(chamfer_tool.id.clone());
    if let StrategyParams::Deburr3D(p) = op_deburr.strategy_mut() {
        p.auto_detect_edges = true;
        p.allow_underside_back_chamfer = true;
    }

    // 2. Dovetail with mismatched cutter angle
    let mut op_dove = Operation::new(
        "op_s5_bad_dove",
        "Dovetail Angle Mismatch",
        OperationKind::Dovetail,
    );
    op_dove.tool_id = Some(bad_dove_tool.id.clone());
    op_dove.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s5".to_string(),
        entity_id: "ent_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_dove.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_dove.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    if let StrategyParams::Dovetail(p) = op_dove.strategy_mut() {
        p.mode = DovetailMode::InternalSlot;
        p.side_angle_deg = target_dove_angle;
        p.top_throat_width = ParamLength::from_mm(11.0);
        p.dovetail_depth = ParamLength::from_mm(4.5);
    }

    // 3. T-slot with insufficient neck clearance (neck_diameter >= throat_width)
    let mut op_slot = Operation::new(
        "op_s5_bad_slot",
        "T-Slot Neck Clearance Error",
        OperationKind::SlotUndercut,
    );
    op_slot.tool_id = Some(bad_slot_tool.id.clone());
    op_slot.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s5".to_string(),
        entity_id: "ent_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_slot.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_slot.heights.bottom = HeightSpec::new(HeightReference::StockTop, -12.0);
    if let StrategyParams::SlotUndercut(p) = op_slot.strategy_mut() {
        p.mode = SlotUndercutMode::TSlot;
        p.slot_width = ParamLength::from_mm(16.0);
        p.throat_width = ParamLength::from_mm(throat_w);
        p.slot_height = ParamLength::from_mm(5.0);
    }

    setup.operations = vec![op_deburr, op_dove, op_slot];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.undercut_validation = Some(UndercutValidationState {
        bad_deburr_op_id: "op_s5_bad_deburr".to_string(),
        bad_dovetail_op_id: "op_s5_bad_dove".to_string(),
        bad_tslot_op_id: "op_s5_bad_slot".to_string(),
        validation_report: None,
    });
    Ok(())
}

fn when_validate_undercut_and_deburr_ops(world: &mut BddWorld) -> Result<(), StepError> {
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
    let report = world
        .driver
        .validate_project(project, None, Some(cad_doc), model_ref, None)?;
    world.mark_driver_exercised();
    let st = world
        .cam_3d
        .undercut_validation
        .as_mut()
        .ok_or_else(|| StepError::MissingState("undercut_validation".to_string()))?;
    st.validation_report = Some(report);
    Ok(())
}

/// Verifies `report` contains clear `Error` diagnostics for the incompatible underside deburr tool,
/// mismatched dovetail angle, and insufficient T-slot neck clearance.
/// Exposed publicly for negative unit testing.
pub fn verify_invalid_undercut_and_deburr_errors(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let errors: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.as_str())
        .collect();

    let has_lollipop_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("lollipop") && low.contains("underside")
    });
    if !has_lollipop_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting non-lollipop cutter for underside deburr; errors: {errors:?}"
        )));
    }

    let has_angle_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("dovetail") && low.contains("angle") && low.contains("mismatch")
    });
    if !has_angle_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting mismatched dovetail cutter angle; errors: {errors:?}"
        )));
    }

    let has_neck_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("neck") && (low.contains("throat") || low.contains("collides"))
    });
    if !has_neck_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting insufficient T-slot neck clearance; errors: {errors:?}"
        )));
    }
    Ok(())
}

fn then_validation_rejects_invalid_undercut_and_deburr_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .undercut_validation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("undercut_validation".to_string()))?;
    let report = st
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_invalid_undercut_and_deburr_errors(report)
}

// ── Scenario 6: 4th-Axis Rotary Bounds & Chuck Keep-Out ──────────────────────────────────────────

fn given_rotary_setup_with_shaft_and_chuck(world: &mut BddWorld) -> Result<(), StepError> {
    let shaft_len = world.rng.f64_step("s6_shaft_len_mm", 70.0, 90.0, 5.0);
    let base_r = world.rng.f64_step("s6_shaft_base_r_mm", 9.0, 12.0, 1.0);
    let lobe_amp = world.rng.f64_step("s6_lobe_amp_mm", 2.0, 3.5, 0.5);
    let stock_d = 2.0 * (base_r + lobe_amp + 2.0);
    let chuck_len = world.rng.f64_step("s6_chuck_len_mm", 14.0, 20.0, 2.0);
    let chuck_d = stock_d + 16.0;

    let stl_bytes = build_rotary_shaft_stl(shaft_len, base_r, lobe_amp, 24, 36);
    let cad_doc = load_mesh_cad_document(
        "bdd_rotary_shaft.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load rotary shaft STL: {e}")))?;
    let sha = compute_sha256_hex(&stl_bytes);

    let mut project = ProjectDocument::new("4th-Axis Rotary Bounds Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_rotary_shaft.stl", &sha));
    world.set_primary_model_bytes("bdd_rotary_shaft.stl", stl_bytes);

    let mut setup = Setup::new("setup_1", "Setup 1 — 4th-Axis Rotary", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_d),
        length: ParamLength::from_mm(shaft_len),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup.rotary.chuck_diameter = ParamLength::from_mm(chuck_d);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(5.0);

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve rotary setup: {e}")))?;
    let rot = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("rotary config did not resolve".to_string()))?;

    project.setups = vec![setup];
    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.rotary_bounds = Some(RotaryBoundsState {
        explicit_u_start_mm: 0.0,
        explicit_u_end_mm: 0.0,
        start_angle_deg: 0.0,
        end_angle_deg: 360.0,
        chuck_guard_u_mm: 0.0,
        resolved_rotary: rot,
        tool_d_mm: 0.0,
    });
    Ok(())
}

fn given_rotary_surfacing_with_explicit_bounds_and_sector(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("s6_rotary_ball_d_mm", 4.0, 6.0, 2.0);
    let start_ang = world.rng.f64_step("s6_start_ang_deg", 20.0, 70.0, 10.0);
    let ang_span = world.rng.f64_step("s6_ang_span_deg", 110.0, 180.0, 10.0);
    let end_ang = start_ang + ang_span;
    let right_trim = world.rng.f64_step("s6_u_end_trim_mm", 6.0, 12.0, 2.0);

    let (rot, u_start_req, u_end_req, guard_u) = {
        let st = world
            .cam_3d
            .rotary_bounds
            .as_mut()
            .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
        let rot = st.resolved_rotary;
        let guard_u = rotary_chuck_guard_u(&rot, tool_d);
        // Intentionally request `explicit_u_start` reaching into the -X chuck keep-out zone
        // so the rotary window MUST clamp it to `guard_u`!
        let u_start_req = rot.stock_u_min + 2.0;
        let u_end_req = (rot.stock_u_max - right_trim).max(guard_u + 14.0);
        st.explicit_u_start_mm = u_start_req;
        st.explicit_u_end_mm = u_end_req;
        st.start_angle_deg = start_ang;
        st.end_angle_deg = end_ang;
        st.chuck_guard_u_mm = guard_u;
        st.tool_d_mm = tool_d;
        (rot, u_start_req, u_end_req, guard_u)
    };
    let _ = rot;
    world
        .rng
        .record_param("s6_chuck_guard_u_mm", format!("{guard_u:.4}"));
    world
        .rng
        .record_param("s6_explicit_u_start_mm", format!("{u_start_req:.4}"));
    world
        .rng
        .record_param("s6_explicit_u_end_mm", format!("{u_end_req:.4}"));

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool = make_ball_endmill("bdd_s6_ball", 1, tool_d, 20.0);
    project.ensure_tool_embedded(&tool);

    let mut op = Operation::new(
        "op_s6_rotary",
        "4th-Axis Rotary Surfacing",
        OperationKind::Rotary2Linear,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.stepover = ParamLength::from_mm(3.0);
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.axial_boundary.explicit_u_start = ParamLength::from_mm(u_start_req);
        p.axial_boundary.explicit_u_end = ParamLength::from_mm(u_end_req);
        p.axial_boundary.start_angle_deg = start_ang;
        p.axial_boundary.end_angle_deg = end_ang;
    }

    project.setups[world.active_setup_idx].operations = vec![op];
    Ok(())
}

/// Verifies every rotary cutting segment stays within `[effective_u_start, u_end]`, within
/// `[start_angle_deg, end_angle_deg]`, and strictly clears the rotary chuck keep-out zone.
/// Exposed publicly for negative unit testing.
pub fn verify_rotary_bounds_and_chuck_clearance(
    tp: &GeneratedToolpath,
    st: &RotaryBoundsState,
) -> Result<(), StepError> {
    validate_toolpath_rotary_chuck_clearance(
        tp,
        &st.resolved_rotary,
        st.tool_d_mm,
        None,
        "4th-Axis Rotary Surfacing",
    )
    .map_err(|e| StepError::Assertion(format!("rotary chuck clearance failed: {e}")))?;

    let effective_u_min = st.explicit_u_start_mm.max(st.chuck_guard_u_mm);
    let effective_u_max = st.explicit_u_end_mm;
    let u_tol = 0.25;
    let ang_tol = 0.5;
    let mut rotary_cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            rotary_cut_count += 1;
            for pt in [seg.start_wcs, seg.end_wcs] {
                let u = pt.x; // XAxis rotary
                if u < effective_u_min - u_tol || u > effective_u_max + u_tol {
                    return Err(StepError::Assertion(format!(
                        "rotary cutting move axial U={u:.3} mm violates clamped axial bounds [{effective_u_min:.3}, {effective_u_max:.3}] mm (chuck guard={:.3} mm)",
                        st.chuck_guard_u_mm
                    )));
                }
            }
            for ang in [seg.start_rotary_deg, seg.end_rotary_deg] {
                if ang < st.start_angle_deg - ang_tol || ang > st.end_angle_deg + ang_tol {
                    return Err(StepError::Assertion(format!(
                        "rotary cutting move angle {ang:.2}° violates configured angular span [{:.2}°, {:.2}°]",
                        st.start_angle_deg, st.end_angle_deg
                    )));
                }
            }
        }
    }

    if rotary_cut_count == 0 {
        return Err(StepError::Assertion(
            "4th-axis rotary operation emitted zero rotary cutting moves".to_string(),
        ));
    }
    Ok(())
}

fn then_rotary_cuts_stay_within_bounds_and_clear_of_chuck(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_bounds
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached rotary surfacing toolpath".to_string()))?;
    verify_rotary_bounds_and_chuck_clearance(&tp, st)
}

// ── Scenario 7: Indexed Multi-Angle Rotary Stock Carryover ───────────────────────────────────────

fn given_indexed_rotary_setup_with_sequential_rest_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let bar_len = world.rng.f64_step("s7_bar_len_mm", 44.0, 56.0, 4.0);
    let bar_side = world.rng.f64_step("s7_bar_side_mm", 14.0, 18.0, 2.0);
    // Inscribed square bar inside cylindrical stock (stock radius comfortably > half-diagonal)
    let stock_d = ((bar_side * std::f64::consts::SQRT_2) + 8.0).ceil();
    let tool_d = world.rng.f64_step("s7_tool_d_mm", 6.0, 8.0, 2.0);
    let angle_first = 0.0_f64;
    let angle_second = world
        .rng
        .pick("s7_second_index_deg", &[90.0_f64, 270.0_f64])
        .copied()
        .unwrap_or(90.0);

    // Extrude a square bar centered in YZ around (0, 0) along X in [0, bar_len]
    let step_text = build_parametric_plate_step(
        "bdd_indexed_bar.step",
        [bar_len, bar_side, bar_side],
        -0.5 * bar_side,
        &[],
        &[],
        false,
    )?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_indexed_bar.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load indexed bar STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());

    let mut project = ProjectDocument::new("Indexed Multi-Angle Rotary Carryover Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_indexed_bar.step", &sha));
    world.set_primary_model_bytes("bdd_indexed_bar.step", step_text.into_bytes());
    let tool = make_flat_endmill("bdd_s7_flat", 1, tool_d, 22.0);
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Indexed 3+1 Carryover",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_d),
        length: ParamLength::from_mm(bar_len + 8.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(0.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(stock_d + 8.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(5.0);

    let make_indexed_adaptive = |id: &str, name: &str, angle_deg: f64, rest: bool| -> Operation {
        let mut op = Operation::new(id, name, OperationKind::Adaptive3D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = tool.presets.first().map(|p| p.id.clone());
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        // Cut down to the centerline (Z = 0) across full StockBox so the 0° pass removes the upper
        // quadrants of cylindrical stock that overlap with the subsequent 90°/270° indexed roughing pass!
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -0.5 * bar_side);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
        if rest {
            op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
                source_op_ids: vec!["op_s7_idx0".to_string()],
            };
        }
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
            p.max_roughing_stepdown = ParamLength::from_mm(3.5);
            p.fine_stepdown = ParamLength::from_mm(0.0);
            p.adaptive.optimal_load = ParamLength::from_mm(0.45 * tool_d);
        }
        op
    };

    let op0 = make_indexed_adaptive("op_s7_idx0", "Indexed 0deg Rough", angle_first, false);
    let op1 = make_indexed_adaptive("op_s7_idx1", "Indexed Next Rest Rough", angle_second, true);
    setup.operations = vec![op0, op1];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.rotary_indexed = Some(RotaryIndexedCarryoverState {
        angle_first_deg: angle_first,
        angle_second_deg: angle_second,
    });
    Ok(())
}

/// Verifies that the second indexed rotary roughing pass operates at `angle_second_deg` and cuts
/// strictly less material (shorter cutting path length) with in-setup rotary carryover than without.
/// Exposed publicly for negative unit testing.
pub fn verify_indexed_rotary_carryover_reduction(
    tp_first: &GeneratedToolpath,
    tp_second_with_carryover: &GeneratedToolpath,
    tp_second_without_carryover: &GeneratedToolpath,
    angle_first_deg: f64,
    angle_second_deg: f64,
) -> Result<(), StepError> {
    let first_len = cutting_path_length_mm(tp_first);
    if first_len <= 1.0 {
        return Err(StepError::Assertion(format!(
            "first indexed rotary operation at {angle_first_deg:.1}° emitted negligible cutting length ({first_len:.2} mm)"
        )));
    }

    // Verify second toolpath carries the expected rotary index angle (in ClEvent::RotaryIndex and segments)
    let has_expected_angle = tp_second_with_carryover.events.iter().any(|ev| {
        matches!(
            ev,
            ClEvent::RotaryIndex { angle_deg, .. }
                if (*angle_deg - angle_second_deg).abs() < 0.5
        )
    }) || tp_second_with_carryover.segments_wcs.iter().any(|seg| {
        (seg.start_rotary_deg - angle_second_deg).abs() < 0.5
            && (seg.end_rotary_deg - angle_second_deg).abs() < 0.5
    });
    if !has_expected_angle {
        return Err(StepError::Assertion(format!(
            "second indexed rotary toolpath did not position to expected index angle {angle_second_deg:.1}°"
        )));
    }

    let with_len = cutting_path_length_mm(tp_second_with_carryover);
    let without_len = cutting_path_length_mm(tp_second_without_carryover);
    if without_len <= 1.0 {
        return Err(StepError::Assertion(
            "baseline indexed rotary operation without carryover emitted negligible cutting length"
                .to_string(),
        ));
    }
    if with_len >= without_len - 1.0 {
        return Err(StepError::Assertion(format!(
            "indexed rotary carryover did not reduce cutting path length at {angle_second_deg:.1}°: with carryover={with_len:.2} mm vs without carryover={without_len:.2} mm"
        )));
    }
    Ok(())
}

fn then_indexed_rotary_carries_stock_and_cuts_less(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_indexed
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_indexed".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let (_, tp0) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached indexed op 0 toolpath".to_string()))?;
    let (_, tp1_carryover) = world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 1, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("cached indexed op 1 toolpath".to_string()))?;

    // Compute baseline Op 1 with rest machining disabled (no carryover stock)
    let setup = &project.setups[world.active_setup_idx];
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve indexed setup for baseline: {e}")))?;
    let mut op1_no_rest = setup.operations[1].clone();
    op1_no_rest.passes.rest_machining.mode = RestMachiningMode::Disabled;
    let tool_id = op1_no_rest
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("indexed tool".to_string()))?;
    let cancel = AtomicBool::new(false);
    let tp1_baseline = generate_operation_toolpath_with_rest(&chip_cam::OperationGenRequest {
        doc: cad_doc,
        sketches: &project.sketches,
        setup: &resolved,
        op: &op1_no_rest,
        tool,
        clearing_tool: None,
        display_unit: project.display_units,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &project.avoid_regions,
        cancel: &cancel,
    })
    .map_err(|e| {
        StepError::Execution(format!("generate indexed baseline without carryover: {e}"))
    })?;

    verify_indexed_rotary_carryover_reduction(
        &tp0,
        &tp1_carryover,
        &tp1_baseline,
        st.angle_first_deg,
        st.angle_second_deg,
    )
}

// ── Scenario 8: Inverted Rotary Angular Span Error & Wrapped Chuck Intrusion Warning ─────────────

fn given_rotary_setup_with_inverted_span_and_chuck_wrap(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let shaft_len = world.rng.f64_step("s8_shaft_len_mm", 70.0, 90.0, 5.0);
    let stock_d = world.rng.f64_step("s8_stock_d_mm", 24.0, 32.0, 2.0);
    let chuck_len = world.rng.f64_step("s8_chuck_len_mm", 14.0, 20.0, 2.0);
    let start_ang = world.rng.f64_step("s8_inv_start_deg", 190.0, 300.0, 10.0);
    let end_ang = world.rng.f64_step("s8_inv_end_deg", 20.0, 160.0, 10.0);

    let stl_bytes = build_rotary_shaft_stl(shaft_len, 0.5 * stock_d - 2.0, 1.5, 16, 24);
    let cad_doc = load_mesh_cad_document(
        "bdd_rotary_val_shaft.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load rotary validation STL: {e}")))?;
    let sha = compute_sha256_hex(&stl_bytes);

    let mut project = ProjectDocument::new("Rotary Validation Errors & Warnings Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_rotary_val_shaft.stl", &sha));
    world.set_primary_model_bytes("bdd_rotary_val_shaft.stl", stl_bytes);

    let tool = make_ball_endmill("bdd_s8_ball", 1, 4.0, 18.0);
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Rotary Validation",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_d),
        length: ParamLength::from_mm(shaft_len),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup.rotary.chuck_diameter = ParamLength::from_mm(stock_d + 16.0);

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve rotary validation setup: {e}")))?;
    let rot = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("missing resolved rotary".to_string()))?;
    let guard_u = rotary_chuck_guard_u(&rot, 4.0);

    // Sketch contour extending deeply into the -X rotary chuck keep-out zone (`x_min < guard_u - 4.0`)
    let wrap_x_min = (guard_u - 6.0).max(rot.stock_u_min);
    let wrap_x_max = (guard_u + 14.0).min(rot.stock_u_max - 4.0);
    let mut sk = SketchLayer::new("sk_s8_wrap", "Wrapped Chuck Contour", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_wrap_rect".to_string(),
        name: "Intruding Wrapped Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![
                ArcSegment2D::Line {
                    start: DVec2::new(wrap_x_min, -6.0),
                    end: DVec2::new(wrap_x_max, -6.0),
                },
                ArcSegment2D::Line {
                    start: DVec2::new(wrap_x_max, -6.0),
                    end: DVec2::new(wrap_x_max, 6.0),
                },
                ArcSegment2D::Line {
                    start: DVec2::new(wrap_x_max, 6.0),
                    end: DVec2::new(wrap_x_min, 6.0),
                },
                ArcSegment2D::Line {
                    start: DVec2::new(wrap_x_min, 6.0),
                    end: DVec2::new(wrap_x_min, -6.0),
                },
            ],
            closed: true,
        }),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    // Op 0: Native rotary op with inverted angular span (`start_ang > end_ang`)
    let mut op_inv = Operation::new(
        "op_s8_inverted",
        "Inverted Angular Span Rotary",
        OperationKind::Rotary2Linear,
    );
    op_inv.tool_id = Some(tool.id.clone());
    if let StrategyParams::Rotary2Linear(p) = op_inv.strategy_mut() {
        p.axial_boundary.start_angle_deg = start_ang;
        p.axial_boundary.end_angle_deg = end_ang;
    }

    // Op 1: Wrapped 2D contour intruding into the rotary chuck keep-out zone
    let mut op_wrap = Operation::new(
        "op_s8_wrap_chuck",
        "Wrapped Contour In Chuck",
        OperationKind::Contour2D,
    );
    op_wrap.tool_id = Some(tool.id.clone());
    op_wrap.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(0.5 * stock_d),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    op_wrap.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s8_wrap".to_string(),
        entity_id: "ent_wrap_rect".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_wrap.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_wrap.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);

    setup.operations = vec![op_inv, op_wrap];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.rotary_validation = Some(RotaryValidationState {
        inverted_op_id: "op_s8_inverted".to_string(),
        wrap_chuck_op_id: "op_s8_wrap_chuck".to_string(),
        validation_report: None,
    });
    Ok(())
}

fn when_validate_rotary_ops(world: &mut BddWorld) -> Result<(), StepError> {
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
    let report = world
        .driver
        .validate_project(project, None, Some(cad_doc), model_ref, None)?;
    world.mark_driver_exercised();
    let st = world
        .cam_3d
        .rotary_validation
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rotary_validation".to_string()))?;
    st.validation_report = Some(report);
    Ok(())
}

/// Verifies `report` contains an `Error` for an inverted rotary angular span.
/// Exposed publicly for negative unit testing.
pub fn verify_inverted_rotary_span_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error
            && d.message.to_ascii_lowercase().contains("angular span")
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected Error diagnostic for inverted rotary angular span; got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies `report` contains a `Warning` for wrapped 2D geometry intruding into the rotary chuck keep-out zone.
/// Exposed publicly for negative unit testing.
pub fn verify_wrapped_chuck_intrusion_warning(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        let low = d.message.to_ascii_lowercase();
        d.severity == DiagnosticSeverity::Warning
            && low.contains("wrapped")
            && low.contains("chuck")
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected Warning diagnostic for wrapped geometry intruding into rotary chuck; got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

fn then_validation_fails_for_inverted_rotary_span(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_validation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_validation".to_string()))?;
    let report = st
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_inverted_rotary_span_error(report)
}

fn then_validation_warns_wrapped_chuck_intrusion(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_validation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_validation".to_string()))?;
    let report = st
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_wrapped_chuck_intrusion_warning(report)
}

// ── Scenario 9: Operation Suppression & Upstream Rest Invalidation ───────────────────────────────

fn given_setup_with_rough_rest_and_extra_generated_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s9_plate_x_mm", 70.0, 90.0, 10.0);
    let ly = world.rng.f64_step("s9_plate_y_mm", 60.0, 80.0, 10.0);
    let lz = world.rng.f64_step("s9_plate_z_mm", 12.0, 18.0, 2.0);
    let pocket_w = world.rng.f64_step("s9_pocket_w_mm", 34.0, 44.0, 2.0);
    let pocket_h = world.rng.f64_step("s9_pocket_h_mm", 28.0, 36.0, 2.0);
    let rough_d = world.rng.f64_step("s9_rough_d_mm", 8.0, 10.0, 2.0);
    let rest_d = world.rng.f64_step("s9_rest_d_mm", 3.0, 4.0, 1.0);
    let extra_tnum = world.rng.u32_range("s9_extra_tnum", 7, 15);

    let step_text =
        build_parametric_plate_step("bdd_lifecycle.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_lifecycle.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load lifecycle plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());

    let mut project = ProjectDocument::new("Operation Lifecycle & Rest Invalidation Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_lifecycle.step", &sha));
    world.set_primary_model_bytes("bdd_lifecycle.step", step_text.into_bytes());

    let rough_tool = make_flat_endmill("bdd_s9_rough", 1, rough_d, 20.0);
    let rest_tool = make_flat_endmill("bdd_s9_rest", 2, rest_d, 16.0);
    let extra_tool = make_flat_endmill("bdd_s9_extra", extra_tnum, 6.0, 18.0);
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&rest_tool);
    project.ensure_tool_embedded(&extra_tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Lifecycle", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + 1.0),
        round_increment_mm: None,
    };

    let mut sk = SketchLayer::new("sk_s9_pocket", "Pocket Boundary", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_s9_pkt".to_string(),
        name: "Pocket Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(0.5 * pocket_w, 0.5 * pocket_h)),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let pkt_sel = GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s9_pocket".to_string(),
        entity_id: "ent_s9_pkt".to_string(),
        reverse: false,
        side_flip: false,
    };

    // Op 0: Upstream pocket roughing
    let mut op_rough = Operation::new("op_s9_rough", "Pocket Roughing", OperationKind::Pocket2D);
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    op_rough.selections = vec![pkt_sel.clone()];
    op_rough.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -5.0);
    op_rough.passes.max_stepdown = ParamLength::from_mm(2.5);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.4);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    // Op 1: Downstream rest machining referencing preceding roughing
    let mut op_rest = Operation::new("op_s9_rest", "Pocket Rest Cleanup", OperationKind::Pocket2D);
    op_rest.tool_id = Some(rest_tool.id.clone());
    op_rest.preset_id = rest_tool.presets.first().map(|p| p.id.clone());
    op_rest.selections = vec![pkt_sel];
    op_rest.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_rest.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -5.0);
    op_rest.passes.max_stepdown = ParamLength::from_mm(2.5);
    op_rest.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_rest.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec![op_rough.id.clone()],
    };

    // Op 2: Additional facing operation to be suppressed
    let extra_name = "Extra Top Facing Op".to_string();
    let mut op_extra = Operation::new("op_s9_extra", &extra_name, OperationKind::Facing);
    op_extra.tool_id = Some(extra_tool.id.clone());
    op_extra.preset_id = extra_tool.presets.first().map(|p| p.id.clone());
    op_extra.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_extra.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);

    setup.operations = vec![op_rough, op_rest, op_extra];
    project.setups = vec![setup];

    // Initial full generation so all 3 operations start clean & cached
    let init_batch = generate_project_blocking(
        &mut project,
        &cad_doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !init_batch.is_ok() {
        return Err(StepError::Execution(format!(
            "initial lifecycle generation errors: {:?}",
            init_batch.errors
        )));
    }

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.cam_3d.lifecycle = Some(OperationLifecycleState {
        rough_op_id: "op_s9_rough".to_string(),
        rest_op_id: "op_s9_rest".to_string(),
        suppressed_op_id: "op_s9_extra".to_string(),
        suppressed_op_name: extra_name,
        suppressed_tool_number: extra_tnum,
        regen_batch: None,
    });
    Ok(())
}

fn when_suppress_extra_op_regenerate_and_post(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    // Suppress Op 2 via the active driver and clear cache so regeneration cleanly records every active op
    let suppress_id = project.setups[world.active_setup_idx].operations[2]
        .id
        .clone();
    world.driver.suppress_operation(
        &mut project,
        world.active_setup_idx,
        &suppress_id,
        model_ref,
    )?;
    world.toolpath_cache.clear();
    let regen_out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !regen_out.is_ok() {
        world.project = Some(project);
        return Err(StepError::Execution(format!(
            "regeneration after suppression failed: {:?}",
            regen_out.errors
        )));
    }
    let regen_batch = BatchGenerationReport {
        generated: regen_out.generated,
        errors: regen_out.errors,
    };

    // Post G-code for the setup using its resolved post profile
    let setup = &project.setups[world.active_setup_idx];
    let profile = resolve_post_profile(&setup.post_profile, None)
        .map_err(|e| StepError::Execution(format!("resolve post profile: {e}")))?;
    let files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: &profile,
            program_stem: "bdd_lifecycle_job",
        })?
        .map_err(|e| StepError::Execution(format!("post_project_setup failed: {e}")))?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.posted_files = files;
    if let Some(st) = world.cam_3d.lifecycle.as_mut() {
        st.regen_batch = Some(regen_batch);
    }
    Ok(())
}

fn when_edit_upstream_roughing_op(world: &mut BddWorld) -> Result<(), StepError> {
    let new_stepdown = world.rng.f64_step("s9_edited_stepdown_mm", 1.2, 2.0, 0.2);
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let rough_id = project.setups[world.active_setup_idx].operations[0]
        .id
        .clone();
    let _invalidated = world.driver.edit_operation_stepdown(
        &mut project,
        world.active_setup_idx,
        &rough_id,
        new_stepdown,
        model_ref,
    )?;
    world.mark_driver_exercised();
    world.project = Some(project);
    Ok(())
}

/// Verifies that the suppressed operation was excluded from both `regen_batch` and `posted_files`.
/// Exposed publicly for negative unit testing.
pub fn verify_suppressed_excluded_from_gen_and_post(
    regen_batch: &BatchGenerationReport,
    posted_files: &[chip_post::PostOutputFile],
    suppressed_op_name: &str,
    suppressed_tool_number: u32,
) -> Result<(), StepError> {
    if regen_batch.generated.is_empty() {
        return Err(StepError::Assertion(
            "regeneration produced zero toolpaths for active operations".to_string(),
        ));
    }
    if regen_batch.generated.iter().any(|(scope, op_id, _)| {
        scope.contains(suppressed_op_name) || op_id.contains(suppressed_op_name)
    }) {
        return Err(StepError::Assertion(format!(
            "suppressed operation '{suppressed_op_name}' appeared in regenerated batch"
        )));
    }
    if posted_files.is_empty() {
        return Err(StepError::Assertion(
            "posting produced zero G-code output files".to_string(),
        ));
    }
    for f in posted_files {
        if f.operation_names.iter().any(|n| n == suppressed_op_name) {
            return Err(StepError::Assertion(format!(
                "suppressed operation '{suppressed_op_name}' appeared in posted file '{}' operation_names: {:?}",
                f.filename, f.operation_names
            )));
        }
        if f.tool_numbers.contains(&suppressed_tool_number) {
            return Err(StepError::Assertion(format!(
                "suppressed operation tool T{suppressed_tool_number} appeared in posted file '{}' tool_numbers: {:?}",
                f.filename, f.tool_numbers
            )));
        }
        if f.content.contains(suppressed_op_name) {
            return Err(StepError::Assertion(format!(
                "suppressed operation '{suppressed_op_name}' leaked into posted G-code content of '{}'",
                f.filename
            )));
        }
    }
    Ok(())
}

/// Verifies that editing the upstream roughing op flagged both itself and the downstream rest op
/// `OperationStatus::Dirty` AND invalidated cached entries for both operations.
/// Exposed publicly for negative unit testing.
pub fn verify_upstream_edit_flags_downstream_rest_dirty(
    project: &ProjectDocument,
    setup_idx: usize,
    rough_idx: usize,
    rest_idx: usize,
    cache: &chip_project::ToolpathCache,
    cad_revision: u64,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState("setup".to_string()))?;
    let rough_op = setup
        .operations
        .get(rough_idx)
        .ok_or_else(|| StepError::MissingState("rough op".to_string()))?;
    let rest_op = setup
        .operations
        .get(rest_idx)
        .ok_or_else(|| StepError::MissingState("rest op".to_string()))?;

    if rough_op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "edited upstream roughing op '{}' status is {:?}, expected Dirty",
            rough_op.name, rough_op.runtime_status
        )));
    }
    if rest_op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "downstream rest op '{}' status is {:?}, expected Dirty after upstream edit",
            rest_op.name, rest_op.runtime_status
        )));
    }
    if cache
        .get_for_operation(project, setup_idx, rough_idx, cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "edited upstream roughing op unexpectedly remained valid in ToolpathCache".to_string(),
        ));
    }
    if cache
        .get_for_operation(project, setup_idx, rest_idx, cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "downstream rest op unexpectedly remained valid in ToolpathCache after upstream edit"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_suppressed_op_excluded_from_gen_and_post(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .lifecycle
        .as_ref()
        .ok_or_else(|| StepError::MissingState("lifecycle".to_string()))?;
    let regen_batch = st
        .regen_batch
        .as_ref()
        .ok_or_else(|| StepError::MissingState("regen_batch".to_string()))?;
    verify_suppressed_excluded_from_gen_and_post(
        regen_batch,
        &world.posted_files,
        &st.suppressed_op_name,
        st.suppressed_tool_number,
    )
}

fn then_edited_rough_and_downstream_rest_flagged_dirty(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_upstream_edit_flags_downstream_rest_dirty(
        project,
        world.active_setup_idx,
        0,
        1,
        &world.toolpath_cache,
        world.cad_revision,
    )
}

// ── Scenario 10: Engagement-Aware Feedrate Optimization ──────────────────────────────────────────

fn given_setup_with_corner_arc_pocket_and_canned_drill(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("s10_mill_d_mm", 4.0, 6.0, 2.0);
    let tool_r = 0.5 * tool_d;
    let drill_d = world.rng.f64_step("s10_drill_d_mm", 4.0, 6.0, 1.0);
    let nom_feed = world
        .rng
        .f64_step("s10_nom_feed_mm_min", 700.0, 1100.0, 100.0);
    let plunge_feed = world
        .rng
        .f64_step("s10_plunge_feed_mm_min", 200.0, 320.0, 40.0);
    let min_frac = world.rng.f64_step("s10_min_feed_frac", 0.35, 0.50, 0.05);
    // Fillet radius on one corner sized strictly inside `(1.5 * tool_r, 3.0 * tool_r)` so the offset
    // toolpath arc radius `R_arc = fillet_r - tool_r` is strictly in `(tool_r, 4 * tool_r)`? Wait:
    // internal_arc_feed_scale triggers for `tool_r < R_arc < 4.0 * tool_r`!
    // So if contour corner fillet radius is `R_wall = 2.6 * tool_r`, offset interior path arc radius
    // is `R_arc = R_wall - tool_r = 1.6 * tool_r`, which is strictly in `(tool_r, 4 * tool_r)`!
    let fillet_r = (2.6 * tool_r).max(tool_r + 2.5);
    let expected_arc_r = fillet_r - tool_r;

    let lx = 80.0;
    let ly = 70.0;
    let lz = 16.0;
    let hole_x = world.rng.f64_step("s10_hole_x_mm", 22.0, 30.0, 2.0);
    let hole_y = world.rng.f64_step("s10_hole_y_mm", 18.0, 24.0, 2.0);
    let step_text = build_parametric_plate_step(
        "bdd_feedopt_plate.step",
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx + hole_x, 0.5 * ly + hole_y, 0.5 * drill_d)],
        &[],
        false,
    )?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_feedopt_plate.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load feedopt plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step_text.as_bytes());

    let hole_face = cad_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .ok_or_else(|| StepError::Execution("missing cylindrical hole face".to_string()))?;
    let hole_binding = cad_doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind cylindrical hole face".to_string()))?;

    let mut project = ProjectDocument::new("Feedrate Optimization Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_feedopt_plate.step", &sha));
    world.set_primary_model_bytes("bdd_feedopt_plate.step", step_text.into_bytes());
    let mill = make_flat_endmill("bdd_s10_mill", 1, tool_d, 18.0);
    let drill = make_twist_drill("bdd_s10_drill", 2, drill_d);
    project.ensure_tool_embedded(&mill);
    project.ensure_tool_embedded(&drill);

    let mut setup = Setup::new("setup_1", "Setup 1 — Feed Opt", WorkOffsetSlot::G54);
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
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    // Closed CCW pocket contour with 3 sharp 90° corners AND 1 concave fillet arc of radius `fillet_r`
    // centered at `(hx - fillet_r, hy - fillet_r)`!
    let hx = 18.0;
    let hy = 15.0;
    let r = fillet_r;
    let arc_center = DVec2::new(hx - r, hy - r);
    let poly = ArcPolyline2D {
        segments: vec![
            // Bottom edge: (-hx, -hy) -> (hx, -hy) (sharp 90° corners at both ends)
            ArcSegment2D::Line {
                start: DVec2::new(-hx, -hy),
                end: DVec2::new(hx, -hy),
            },
            // Right edge: (hx, -hy) -> (hx, hy - r)
            ArcSegment2D::Line {
                start: DVec2::new(hx, -hy),
                end: DVec2::new(hx, hy - r),
            },
            // Concave top-right fillet arc (CCW)
            ArcSegment2D::Arc {
                start: DVec2::new(hx, hy - r),
                end: DVec2::new(hx - r, hy),
                center: arc_center,
                radius: r,
                ccw: true,
            },
            // Top edge: (hx - r, hy) -> (-hx, hy)
            ArcSegment2D::Line {
                start: DVec2::new(hx - r, hy),
                end: DVec2::new(-hx, hy),
            },
            // Left edge: (-hx, hy) -> (-hx, -hy)
            ArcSegment2D::Line {
                start: DVec2::new(-hx, hy),
                end: DVec2::new(-hx, -hy),
            },
        ],
        closed: true,
    };
    let mut sk = SketchLayer::new("sk_s10", "Corner & Arc Pocket", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_s10_pkt".to_string(),
        name: "Mixed Corner Arc Loop".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(poly),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    // Op 0: Contour-parallel pocket pass offsetting INWARD so all 90° interior corners stay sharp
    // and the concave top-right fillet arc stays an internal G17 arc of radius `fillet_r - tool_r`!
    let mut op_pkt = Operation::new("op_s10_pkt", "Corner & Arc Pocket", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(mill.id.clone());
    op_pkt.preset_id = mill.presets.first().map(|p| p.id.clone());
    op_pkt.feed_overrides.cutting_feed_mm_min = Some(nom_feed);
    op_pkt.feed_overrides.plunge_feed_mm_min = Some(plunge_feed);
    op_pkt.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s10".to_string(),
        entity_id: "ent_s10_pkt".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_pkt.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_pkt.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op_pkt.passes.multiple_depths = false;
    op_pkt.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_pkt.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op_pkt.passes.feed_optimization = FeedOptimizationConfig::default();
    op_pkt.linking.lead_in.enabled = false;
    op_pkt.linking.lead_out.enabled = false;
    op_pkt.linking.entry_mode = chip_cam::EntryStrategy::Plunge;
    if let StrategyParams::Pocket2D(p) = op_pkt.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(0.55 * tool_d);
    }

    // Op 1: Canned drill cycle operation
    let mut op_drill = Operation::new(
        "op_s10_drill",
        "Canned Peck Drill",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(drill.id.clone());
    op_drill.preset_id = drill.presets.first().map(|p| p.id.clone());
    op_drill.feed_overrides.plunge_feed_mm_min = Some(plunge_feed);
    op_drill.selections = vec![GeometrySelectionItem::CylindricalHole {
        binding: hole_binding,
    }];
    op_drill.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_drill.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    op_drill.passes.feed_optimization = FeedOptimizationConfig::default();
    if let StrategyParams::DrillBore(p) = op_drill.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::DeepPeck;
        p.peck_depth = ParamLength::from_mm(3.0);
    }

    setup.operations = vec![op_pkt, op_drill];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.feed_opt = Some(FeedOptComparisonState {
        nominal_cut_feed_mm_min: nom_feed,
        min_feed_fraction: min_frac,
        tool_radius_mm: tool_r,
        concave_arc_radius_mm: expected_arc_r,
        baseline_pocket: None,
        optimized_pocket: None,
        baseline_drill: None,
        optimized_drill: None,
    });
    Ok(())
}

fn when_generate_and_compare_feed_optimization(world: &mut BddWorld) -> Result<(), StepError> {
    let min_frac = world
        .cam_3d
        .feed_opt
        .as_ref()
        .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?
        .min_feed_fraction;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    // 1. Baseline generation with feed optimization disabled
    for op in &mut project.setups[world.active_setup_idx].operations {
        op.passes.feed_optimization.enabled = false;
    }
    world.toolpath_cache.clear();
    let base_out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    if !base_out.is_ok() {
        world.project = Some(project);
        return Err(StepError::Execution(format!(
            "baseline feedopt generation failed: {:?}",
            base_out.errors
        )));
    }
    let (_, base_pkt) = world
        .toolpath_cache
        .get_for_operation(&project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("baseline pocket toolpath".to_string()))?;
    let (_, base_drill) = world
        .toolpath_cache
        .get_for_operation(&project, world.active_setup_idx, 1, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("baseline drill toolpath".to_string()))?;

    // 2. Optimized generation with corner slowdown + internal arc scaling enabled on BOTH ops
    let opt_cfg = FeedOptimizationConfig {
        enabled: true,
        corner_slowdown: true,
        min_feed_fraction: min_frac,
        corner_angle_threshold_deg: 25.0,
        slowdown_distance: ParamLength::from_mm(4.0),
        internal_arc_scaling: true,
        chip_thinning_boost: false,
        max_thinning_multiplier: 1.5,
    };
    for op in &mut project.setups[world.active_setup_idx].operations {
        op.passes.feed_optimization = opt_cfg.clone();
    }
    world.toolpath_cache.clear();
    let opt_out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    if !opt_out.is_ok() {
        world.project = Some(project);
        return Err(StepError::Execution(format!(
            "optimized feedopt generation failed: {:?}",
            opt_out.errors
        )));
    }
    let (_, opt_pkt) = world
        .toolpath_cache
        .get_for_operation(&project, world.active_setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("optimized pocket toolpath".to_string()))?;
    let (_, opt_drill) = world
        .toolpath_cache
        .get_for_operation(&project, world.active_setup_idx, 1, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("optimized drill toolpath".to_string()))?;

    world.project = Some(project);
    let st = world
        .cam_3d
        .feed_opt
        .as_mut()
        .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?;
    st.baseline_pocket = Some(base_pkt);
    st.optimized_pocket = Some(opt_pkt);
    st.baseline_drill = Some(base_drill);
    st.optimized_drill = Some(opt_drill);
    Ok(())
}

/// Verifies that engagement-aware feedrate optimization slowed BOTH linear cutting moves approaching
/// sharp corners AND concave `G17` cutting arc moves below `nominal_cut_feed_mm_min` (while respecting
/// `min_feed_fraction`). Exposed publicly for negative unit testing.
pub fn verify_feed_opt_slows_corners_and_concave_arcs(
    baseline: &GeneratedToolpath,
    optimized: &GeneratedToolpath,
    nominal_cut_feed_mm_min: f64,
    min_feed_fraction: f64,
) -> Result<(), StepError> {
    let min_allowed_feed = nominal_cut_feed_mm_min * min_feed_fraction - 0.5;
    let base_min_linear = baseline
        .events
        .iter()
        .filter_map(|ev| match *ev {
            ClEvent::LinearMove {
                feed_mm_min,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => Some(feed_mm_min),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);

    let mut opt_slowed_linear = 0usize;
    let mut opt_slowed_arc = 0usize;
    let mut opt_total_arc = 0usize;

    for ev in &optimized.events {
        match *ev {
            ClEvent::LinearMove {
                feed_mm_min,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => {
                if feed_mm_min < min_allowed_feed {
                    return Err(StepError::Assertion(format!(
                        "optimized linear cut feed {feed_mm_min:.2} dropped below min floor {min_allowed_feed:.2}"
                    )));
                }
                if feed_mm_min < base_min_linear - 1.0 {
                    opt_slowed_linear += 1;
                }
            }
            ClEvent::ArcMove {
                feed_mm_min,
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => {
                opt_total_arc += 1;
                if feed_mm_min < min_allowed_feed {
                    return Err(StepError::Assertion(format!(
                        "optimized arc cut feed {feed_mm_min:.2} dropped below min floor {min_allowed_feed:.2}"
                    )));
                }
                if feed_mm_min < nominal_cut_feed_mm_min - 1.0 {
                    opt_slowed_arc += 1;
                }
            }
            _ => {}
        }
    }

    if opt_slowed_linear == 0 {
        return Err(StepError::Assertion(format!(
            "expected corner slowdown to reduce linear cutting feed below baseline {base_min_linear:.2} mm/min"
        )));
    }
    if opt_total_arc == 0 || opt_slowed_arc == 0 {
        return Err(StepError::Assertion(format!(
            "expected internal concave arc scaling to slow arc cutting feed below {nominal_cut_feed_mm_min:.2} mm/min (arcs={opt_total_arc}, slowed={opt_slowed_arc})"
        )));
    }
    Ok(())
}

/// Verifies rapid moves, plunge moves, and canned drill cycles are 100% unaltered by feed optimization.
/// Exposed publicly for negative unit testing.
pub fn verify_feed_opt_preserves_rapids_plunges_and_drills(
    baseline_pkt: &GeneratedToolpath,
    optimized_pkt: &GeneratedToolpath,
    baseline_drill: &GeneratedToolpath,
    optimized_drill: &GeneratedToolpath,
) -> Result<(), StepError> {
    let extract_rapids = |tp: &GeneratedToolpath| -> Vec<DVec3> {
        tp.events
            .iter()
            .filter_map(|ev| match *ev {
                ClEvent::RapidMove { end_wcs } => Some(end_wcs),
                _ => None,
            })
            .collect()
    };
    let extract_plunges = |tp: &GeneratedToolpath| -> Vec<(DVec3, f64)> {
        tp.events
            .iter()
            .filter_map(|ev| match *ev {
                ClEvent::LinearMove {
                    end_wcs,
                    feed_mm_min,
                    role: MotionRole::Plunge,
                } => Some((end_wcs, feed_mm_min)),
                _ => None,
            })
            .collect()
    };

    let base_rapids = extract_rapids(baseline_pkt);
    let opt_rapids = extract_rapids(optimized_pkt);
    if base_rapids.is_empty() || base_rapids != opt_rapids {
        return Err(StepError::Assertion(format!(
            "rapid moves altered by feedrate optimization (base={}, opt={})",
            base_rapids.len(),
            opt_rapids.len()
        )));
    }

    let base_plunges = extract_plunges(baseline_pkt);
    let opt_plunges = extract_plunges(optimized_pkt);
    if base_plunges.is_empty() || base_plunges != opt_plunges {
        return Err(StepError::Assertion(format!(
            "plunge moves altered by feedrate optimization (base={base_plunges:?}, opt={opt_plunges:?})"
        )));
    }

    let has_drill_cycle = baseline_drill
        .events
        .iter()
        .any(|ev| matches!(ev, ClEvent::DrillCycle { .. }));
    if !has_drill_cycle {
        return Err(StepError::Assertion(
            "baseline drill operation emitted zero canned DrillCycle events".to_string(),
        ));
    }
    if baseline_drill.events != optimized_drill.events {
        return Err(StepError::Assertion(
            "canned drill cycle operation was altered by feedrate optimization".to_string(),
        ));
    }
    Ok(())
}

fn then_feed_opt_slows_corners_and_concave_arcs(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .feed_opt
        .as_ref()
        .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?;
    let base_pkt = st
        .baseline_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_pocket".to_string()))?;
    let opt_pkt = st
        .optimized_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("optimized_pocket".to_string()))?;
    verify_feed_opt_slows_corners_and_concave_arcs(
        base_pkt,
        opt_pkt,
        st.nominal_cut_feed_mm_min,
        st.min_feed_fraction,
    )
}

fn then_feed_opt_preserves_rapids_plunges_and_drills(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .feed_opt
        .as_ref()
        .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?;
    let base_pkt = st
        .baseline_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_pocket".to_string()))?;
    let opt_pkt = st
        .optimized_pocket
        .as_ref()
        .ok_or_else(|| StepError::MissingState("optimized_pocket".to_string()))?;
    let base_drill = st
        .baseline_drill
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_drill".to_string()))?;
    let opt_drill = st
        .optimized_drill
        .as_ref()
        .ok_or_else(|| StepError::MissingState("optimized_drill".to_string()))?;
    verify_feed_opt_preserves_rapids_plunges_and_drills(base_pkt, opt_pkt, base_drill, opt_drill)
}

// ── Scenario 11: Machinability Advisor Critical Hazard Detection & Fix ───────────────────────────

fn given_setup_targeting_low_power_machine_with_aggressive_cut(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let low_power_machines: Vec<MachineDefinition> = builtin_machine_definitions()
        .into_iter()
        .filter(|m| m.spindle.power_watts.is_some_and(|w| w <= 350.0))
        .collect();
    let machine = world
        .rng
        .pick("s11_low_power_machine", &low_power_machines)
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("no built-in low-power machine profile found".to_string())
        })?;

    let material_id = world
        .rng
        .pick(
            "s11_workpiece_material",
            &[ALUMINUM_6061_T6_ID, MILD_STEEL_1018_ID],
        )
        .copied()
        .unwrap_or(ALUMINUM_6061_T6_ID);

    let tool_d = world.rng.f64_step("s11_tool_d_mm", 5.0, 6.0, 1.0);
    let aggressive_stepdown = world.rng.f64_step("s11_stepdown_mm", 3.0, 4.5, 0.5);
    let aggressive_feed = world.rng.f64_step("s11_feed_mm_min", 900.0, 1200.0, 100.0);
    let rpm =
        (machine.spindle.max_rpm * 0.7).clamp(machine.spindle.min_rpm, machine.spindle.max_rpm);
    world.rng.record_param("s11_rpm", format!("{rpm:.1}"));

    let mut project = ProjectDocument::new("Machinability Advisor Hazard Project");
    project.machine_id = Some(machine.id.clone());
    project.workpiece_material = Some(ProjectMaterialSelection::builtin(material_id));

    let tool = make_flat_endmill("bdd_s11_flat", 1, tool_d, 16.0);
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Machinability", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };

    let mut op = Operation::new(
        "op_s11_heavy",
        "Aggressive Heavy Slot",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.feed_overrides.spindle_rpm = Some(rpm);
    op.feed_overrides.cutting_feed_mm_min = Some(aggressive_feed);
    op.feed_overrides.plunge_feed_mm_min = Some(300.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(aggressive_stepdown);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);

    setup.operations = vec![op];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
    });
    Ok(())
}

fn when_run_advisor_and_apply_recommended_fix(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?
        .machine
        .clone();
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world.cad_doc.as_ref();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let outcome = world.driver.apply_machinability_fixes(
        &mut project,
        &machine,
        cad_doc,
        model_ref,
        false,
    )?;
    world.mark_driver_exercised();
    world.project = Some(project);

    let initial = outcome
        .before
        .setups
        .get(world.active_setup_idx)
        .and_then(|s| s.operations.first())
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("before machinability report missing op 0".to_string())
        })?;
    let after = outcome
        .after
        .setups
        .get(world.active_setup_idx)
        .and_then(|s| s.operations.first())
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("after machinability report missing op 0".to_string())
        })?;

    let primary_fix = initial
        .findings
        .iter()
        .find(|f| f.severity == MachinabilitySeverity::Critical && f.suggested_fix.is_some());
    let applied_kind = primary_fix.map(|f| f.kind);
    let applied_fix = primary_fix.and_then(|f| f.suggested_fix.clone());

    let st = world
        .cam_3d
        .advisor
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    st.initial_report = Some(initial);
    st.applied_fix_kind = applied_kind;
    st.applied_fix = applied_fix;
    st.after_fix_report = Some(after);
    Ok(())
}

/// Verifies `initial_report` flags at least one `Critical` cutting hazard carrying a recommended fix.
/// Exposed publicly for negative unit testing.
pub fn verify_initial_advisor_critical_hazard(
    initial_report: &OperationMachinabilityReport,
) -> Result<MachinabilityCheckKind, StepError> {
    if initial_report.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "expected Critical machinability severity for aggressive cut, got {:?} (findings: {:?})",
            initial_report.severity, initial_report.findings
        )));
    }
    let crit = initial_report
        .findings
        .iter()
        .find(|f| f.severity == MachinabilitySeverity::Critical && f.suggested_fix.is_some())
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "critical machinability report lacked a recommended fix: {:?}",
                initial_report.findings
            ))
        })?;
    Ok(crit.kind)
}

/// Verifies re-running the Machinability Advisor after applying the fix resolved `target_kind`
/// from `Critical` severity. Exposed publicly for negative unit testing.
pub fn verify_advisor_fix_resolved_critical_hazard(
    after_report: &OperationMachinabilityReport,
    target_kind: MachinabilityCheckKind,
) -> Result<(), StepError> {
    let still_critical = after_report
        .findings
        .iter()
        .any(|f| f.kind == target_kind && f.severity == MachinabilitySeverity::Critical);
    if still_critical {
        return Err(StepError::Assertion(format!(
            "critical hazard {target_kind:?} remained Critical even after applying its recommended fix: {:?}",
            after_report.findings
        )));
    }
    Ok(())
}

fn then_initial_advisor_flags_critical_hazard_with_fix(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let initial = st
        .initial_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("initial_report".to_string()))?;
    let _ = verify_initial_advisor_critical_hazard(initial)?;
    Ok(())
}

fn then_advisor_after_fix_resolves_critical_hazard(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let target_kind = st
        .applied_fix_kind
        .ok_or_else(|| StepError::MissingState("applied_fix_kind".to_string()))?;
    let after = st
        .after_fix_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("after_fix_report".to_string()))?;
    verify_advisor_fix_resolved_critical_hazard(after, target_kind)
}

// ── Unit & Negative Assertion Tests (Rule 4 — zero `.unwrap()` / `.expect()`) ────────────────────

#[cfg(test)]
mod tests {
    use chip_cam::{
        MachinabilityFinding, ResolvedRotaryConfig, RotaryAxisKind, RotaryDirection,
        RotaryDriveMode, RotaryUnwindMode, ToolpathBuilder,
    };
    use chip_math::DVec3;
    use chip_post::PostOutputFile;
    use chip_project::{BatchGenerationReport, ProjectValidationReport, ValidationDiagnostic};

    use super::*;

    fn dummy_resolved_rotary() -> ResolvedRotaryConfig {
        ResolvedRotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            axis: RotaryAxisKind::XAxis,
            direction: RotaryDirection::RightHandCcw,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_outer_radius_mm: 15.0,
            stock_u_min: -40.0,
            stock_u_max: 40.0,
            clearance_radius_mm: 20.0,
            chuck_end_positive: false,
            chuck_u_min: -40.0,
            chuck_u_max: -24.0,
            chuck_radius_mm: 25.0,
            unwind_mode: RotaryUnwindMode::default(),
        }
    }

    #[test]
    fn negative_boundary_and_rest_assertions_reject_violations() {
        // 1. Cut outside boundary [-20, 20] with tool_r=4 -> limit ±16 -> cut at X=19 MUST fail
        let mut b = ToolpathBuilder::new("bad_boundary");
        b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
        b.linear_to(DVec3::new(19.0, 0.0, -2.0), 800.0, MotionRole::Cut);
        let tp_bad = b.finish();
        assert!(matches!(
            verify_toolpath_inside_rect_boundary(&tp_bad, 20.0, 20.0, 4.0, 0.2),
            Err(StepError::Assertion(_))
        ));

        // 2. Rest finishing with same length as full baseline MUST fail
        let mut b_full = ToolpathBuilder::new("full");
        b_full.linear_to(DVec3::new(0.0, 0.0, -2.0), 800.0, MotionRole::FinishCut);
        b_full.linear_to(DVec3::new(20.0, 0.0, -2.0), 800.0, MotionRole::FinishCut);
        let tp_full = b_full.finish();
        assert!(matches!(
            verify_rest_finishing_focuses_on_boss_and_skips_flats(
                &tp_full, &tp_full, 8.0, 8.0, 25.0, 25.0
            ),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_overhang_protection_rejects_roof_plunge_and_steep_cliff_dive() {
        let st = OverhangProtectionState {
            roof_half_x_mm: 20.0,
            stem_half_x_mm: 10.0,
            part_ly_mm: 30.0,
            base_top_z_wcs: -15.0,
            roof_bottom_z_wcs: -5.0,
            roof_top_z_wcs: 0.0,
            finish_tool_d_mm: 4.0,
        };

        // 1. Plunge right through the roof interior at X=5, Z=-8 -> MUST fail!
        let mut b1 = ToolpathBuilder::new("roof_plunge");
        b1.linear_to(DVec3::new(5.0, 0.0, 0.0), 600.0, MotionRole::FinishCut);
        b1.linear_to(DVec3::new(5.0, 0.0, -8.0), 300.0, MotionRole::Plunge);
        assert!(matches!(
            verify_finishing_overhang_protection(&b1.finish(), &st),
            Err(StepError::Assertion(_))
        ));

        // 2. Steep downward FinishCut dive off cliff X=21 -> X=21.2, Z=0 -> Z=-15 -> MUST fail!
        let mut b2 = ToolpathBuilder::new("cliff_dive");
        b2.linear_to(DVec3::new(21.0, 0.0, 0.0), 600.0, MotionRole::FinishCut);
        b2.linear_to(DVec3::new(21.2, 0.0, -15.0), 600.0, MotionRole::FinishCut);
        assert!(matches!(
            verify_finishing_overhang_protection(&b2.finish(), &st),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_deburr_wall_clearance_and_undercut_open_air_reject_collisions() {
        // 1. Deburr cut too close to wall at X=10 (tool_r=3, clearance=0.5 -> min X=13.5, cut at 11.0 -> MUST fail!)
        let st_deb = DeburrWallClearanceState {
            wall_x_wcs: 10.0,
            wall_top_z_wcs: 25.0,
            shelf_top_z_wcs: 10.0,
            wall_clearance_mm: 0.5,
            chamfer_width_mm: 0.5,
            tip_offset_mm: 0.6,
            cutter_diameter_mm: 6.0,
        };
        let mut b_deb = ToolpathBuilder::new("wall_gouge");
        b_deb.linear_to(DVec3::new(25.0, 0.0, 9.0), 500.0, MotionRole::Cut);
        b_deb.linear_to(DVec3::new(11.0, 0.0, 9.0), 500.0, MotionRole::Cut);
        assert!(matches!(
            verify_deburr3d_wall_clearance(&b_deb.finish(), &st_deb, 0.08),
            Err(StepError::Assertion(_))
        ));

        // 2. Undercut vertical plunge at X=0 inside stock [-40, 40] -> MUST fail!
        let mut b_uc = ToolpathBuilder::new("roof_plunge_undercut");
        b_uc.rapid_to(DVec3::new(0.0, 0.0, 5.0));
        b_uc.linear_to(DVec3::new(0.0, 0.0, -12.0), 200.0, MotionRole::Plunge);
        b_uc.linear_to(DVec3::new(30.0, 0.0, -12.0), 600.0, MotionRole::Cut);
        assert!(matches!(
            verify_undercut_open_air_entry_exit(&b_uc.finish(), 40.0, 0.0, 5.0, "T-Slot"),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_validation_assertions_reject_missing_diagnostics() {
        let empty_rep = ProjectValidationReport::default();
        assert!(matches!(
            verify_invalid_undercut_and_deburr_errors(&empty_rep),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_inverted_rotary_span_error(&empty_rep),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_wrapped_chuck_intrusion_warning(&empty_rep),
            Err(StepError::Assertion(_))
        ));

        // Warning-only diagnostic must not satisfy inverted angular span Error assertion
        let mut warn_only = ProjectValidationReport::default();
        warn_only.diagnostics.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "op".to_string(),
            message: "Rotary angular span warning".to_string(),
        });
        assert!(matches!(
            verify_inverted_rotary_span_error(&warn_only),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_rotary_bounds_and_indexed_carryover_reject_violations() {
        let rot = dummy_resolved_rotary();
        let guard_u = rotary_chuck_guard_u(&rot, 4.0);
        let st = RotaryBoundsState {
            explicit_u_start_mm: -38.0,
            explicit_u_end_mm: 25.0,
            start_angle_deg: 30.0,
            end_angle_deg: 180.0,
            chuck_guard_u_mm: guard_u,
            resolved_rotary: rot,
            tool_d_mm: 4.0,
        };

        // 1. Rotary cut with angle 240° outside [30°, 180°] -> MUST fail!
        let mut b_ang = ToolpathBuilder::new("bad_rot_ang");
        b_ang.rotary_rapid_to(DVec3::new(0.0, 0.0, 22.0), 30.0);
        b_ang.rotary_linear_to(
            DVec3::new(10.0, 0.0, 12.0),
            240.0,
            500.0,
            12.0,
            MotionRole::Cut,
        );
        assert!(matches!(
            verify_rotary_bounds_and_chuck_clearance(&b_ang.finish(), &st),
            Err(StepError::Assertion(_))
        ));

        // 2. Indexed rotary with zero reduction compared to baseline -> MUST fail!
        let mut b0 = ToolpathBuilder::new("idx0");
        b0.rotary_linear_to(
            DVec3::new(0.0, 0.0, 10.0),
            0.0,
            600.0,
            10.0,
            MotionRole::Cut,
        );
        b0.rotary_linear_to(
            DVec3::new(20.0, 0.0, 10.0),
            0.0,
            600.0,
            10.0,
            MotionRole::Cut,
        );
        let mut b1 = ToolpathBuilder::new("idx1");
        b1.rotary_linear_to(
            DVec3::new(0.0, 0.0, 10.0),
            90.0,
            600.0,
            10.0,
            MotionRole::Cut,
        );
        b1.rotary_linear_to(
            DVec3::new(20.0, 0.0, 10.0),
            90.0,
            600.0,
            10.0,
            MotionRole::Cut,
        );
        let tp1 = b1.finish();
        assert!(matches!(
            verify_indexed_rotary_carryover_reduction(&b0.finish(), &tp1, &tp1, 0.0, 90.0),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_lifecycle_feed_opt_and_advisor_assertions_reject_regressions() {
        // 1. Suppressed op leaking into posted G-code -> MUST fail!
        let batch = BatchGenerationReport {
            generated: vec![(
                "setup_1/op_1".to_string(),
                "op_1".to_string(),
                Arc::new(ToolpathBuilder::new("ok").finish()),
            )],
            errors: Vec::new(),
        };
        let leaked_post = vec![PostOutputFile {
            filename: "job.nc".to_string(),
            content: "(Extra Top Facing Op)\nT9 M6\n".to_string(),
            tool_numbers: vec![1, 9],
            operation_names: vec![
                "Pocket Roughing".to_string(),
                "Extra Top Facing Op".to_string(),
            ],
            est_time_sec: 10.0,
            line_count: 2,
            max_line_chars: 25,
            warnings: Vec::new(),
        }];
        assert!(matches!(
            verify_suppressed_excluded_from_gen_and_post(
                &batch,
                &leaked_post,
                "Extra Top Facing Op",
                9
            ),
            Err(StepError::Assertion(_))
        ));

        // 2. Unchanged toolpath fed to feed_opt slowdown assertion -> MUST fail!
        let mut b_unchanged = ToolpathBuilder::new("unchanged");
        b_unchanged.rapid_to(DVec3::new(0.0, 0.0, 5.0));
        b_unchanged.linear_to(DVec3::new(0.0, 0.0, -2.0), 250.0, MotionRole::Plunge);
        b_unchanged.linear_to(DVec3::new(20.0, 0.0, -2.0), 900.0, MotionRole::Cut);
        let tp_same = b_unchanged.finish();
        assert!(matches!(
            verify_feed_opt_slows_corners_and_concave_arcs(&tp_same, &tp_same, 900.0, 0.4),
            Err(StepError::Assertion(_))
        ));

        // 3. Advisor report still Critical after fix -> MUST fail!
        let still_bad = OperationMachinabilityReport {
            setup_id: "s1".to_string(),
            setup_name: "S1".to_string(),
            op_id: "op1".to_string(),
            op_name: "Heavy".to_string(),
            op_kind: OperationKind::Contour2D,
            tool_id: None,
            tool_name: None,
            suppressed: false,
            severity: MachinabilitySeverity::Critical,
            axial_depth_mm: 4.0,
            radial_engagement_mm: 6.0,
            total_cut_depth_mm: 10.0,
            metrics: None,
            findings: vec![MachinabilityFinding {
                severity: MachinabilitySeverity::Critical,
                kind: MachinabilityCheckKind::SpindlePowerStall,
                title: "Spindle stall".to_string(),
                detail: "Exceeds limit".to_string(),
                suggested_fix: None,
            }],
        };
        // Missing suggested_fix must fail initial check
        assert!(matches!(
            verify_initial_advisor_critical_hazard(&still_bad),
            Err(StepError::Assertion(_))
        ));
        // Still-Critical finding must fail post-fix resolution check
        assert!(matches!(
            verify_advisor_fix_resolved_critical_hazard(
                &still_bad,
                MachinabilityCheckKind::SpindlePowerStall
            ),
            Err(StepError::Assertion(_))
        ));
    }
}
