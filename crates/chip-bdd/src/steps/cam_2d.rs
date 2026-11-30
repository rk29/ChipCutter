//! Rule 3 BDD steps for Tool Library, Fusion 360 Import, Cutter Validation, 2.5D Operations
//! (Facing, Pocket, Contour Tabs & Rest, Drilling/Helical Boring, Thread Milling,
//! Chamfer/Engraving), and Two-Stage V-Carve Clearing & V-Inlay Male Plugs.

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    ArcDir, BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ClEvent, ContourCompensation,
    DrillCycleKind, EntryStrategy, FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, MachiningBoundaryMode,
    ManualTabAnchor, MotionRole, Operation, OperationKind, PocketBoundaryMode, PocketPassOrder,
    PocketStrategyKind, RestMachiningConfig, RestMachiningMode, SegmentMotion3D, Setup,
    StockConfig, StrategyParams, TabPlacementMode, TabProfileKind, ThreadCutDirection,
    ThreadFormKind, ThreadHandedness, ToolContainmentMode, VCarveClearingKind, VCarveInlayMode,
    WcsOriginMode, WorkOffsetSlot, compute_thread_mill_centerline_feed,
    compute_thread_minor_diameter_mm,
};
use chip_math::{
    Aabb2, ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit,
    METERS_PER_FOOT, MM_PER_INCH, ParamLength,
};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, compute_sha256_hex,
    generate_project_blocking, validate_project,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ChipThinningHint, CoolantMode, CutterGeometry, CuttingPreset, FusionImportError,
    FusionImportReport, SpindleDirection, SurfaceSpeedPresetSpec, Tool, ToolId, chipload_from_feed,
    compute_adaptive_thinning_feed, compute_radial_chip_thinning, feed_from_chipload,
    rpm_from_surface_speed, surface_speed_from_rpm,
};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{Face, Point3, Shell, Solid, Vector3, Wire, builder};

use crate::{
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::{BddWorld, HoldingTabsState},
};

/// Scenario state for Tool Library, Validation, and 2.5D CAM strategies carried on [`BddWorld`].
#[derive(Default)]
pub struct Cam2dState {
    // Feeds & speeds
    pub fs_diameter_mm: f64,
    pub fs_flutes: u32,
    pub fs_vc_initial: f64,
    pub fs_fz_initial: f64,
    pub fs_vc_updated: f64,
    pub fs_rpm_updated: f64,
    pub fs_fz_updated: f64,
    pub fs_vf_updated: f64,
    pub fs_stepover_mm: f64,
    pub fs_preset_after_vc_lock: Option<CuttingPreset>,
    pub fs_preset_after_vc_unlock: Option<CuttingPreset>,
    pub fs_preset_after_rpm: Option<CuttingPreset>,
    pub fs_preset_after_fz: Option<CuttingPreset>,
    pub fs_preset_after_vf: Option<CuttingPreset>,
    pub fs_thinning_hint: Option<ChipThinningHint>,
    pub fs_no_thinning_hint: Option<ChipThinningHint>,
    pub fs_adaptive_feed: f64,

    // Fusion 360 import (valid)
    pub fusion_archive_bytes: Vec<u8>,
    pub fusion_metric_flat_d_mm: f64,
    pub fusion_metric_flat_rpm: f64,
    pub fusion_metric_flat_fz: f64,
    pub fusion_inch_ball_d_in: f64,
    pub fusion_inch_ball_sfm: f64,
    pub fusion_chamfer_angle_deg: f64,
    pub fusion_drill_d_mm: f64,
    pub fusion_thread_pitch_mm: f64,
    pub fusion_unsupported_type: String,
    pub fusion_report: Option<FusionImportReport>,

    // Fusion 360 import (invalid / path-traversal)
    pub fusion_malformed_bytes: Vec<u8>,
    pub fusion_traversal_bytes: Vec<u8>,
    pub fusion_malformed_result: Option<Result<FusionImportReport, FusionImportError>>,
    pub fusion_traversal_result: Option<Result<FusionImportReport, FusionImportError>>,

    // Validation & generation error capture
    pub validation_report: Option<ProjectValidationReport>,
    pub invalid_tool_names: Vec<String>,
    pub incompatible_op_ids: Vec<String>,
    pub last_gen_errors: Vec<(String, String)>,

    // Facing boundaries
    pub facing_part_x_mm: f64,
    pub facing_part_y_mm: f64,
    pub facing_top_allow_mm: f64,
    pub facing_side_allow_mm: f64,
    pub facing_sel_w_mm: f64,
    pub facing_sel_h_mm: f64,
    pub facing_tool_r_mm: f64,

    // 2D Pocket enclosed + outside boss
    pub pocket_stock_x_mm: f64,
    pub pocket_stock_y_mm: f64,
    pub pocket_enclosed_w_mm: f64,
    pub pocket_enclosed_h_mm: f64,
    pub pocket_boss_w_mm: f64,
    pub pocket_boss_h_mm: f64,
    pub pocket_tool_r_mm: f64,
    pub pocket_depth_mm: f64,

    // 2D Rest machining
    pub rest_pocket_w_mm: f64,
    pub rest_pocket_h_mm: f64,
    pub rest_rough_d_mm: f64,
    pub rest_finish_d_mm: f64,

    // Drilling cycles
    pub drill_plate_thick_mm: f64,
    pub drill_dia_mm: f64,
    pub drill_point_angle_deg: f64,
    pub drill_breakthrough_extra_mm: f64,
    pub drill_peck_depth_mm: f64,
    pub drill_hole_count: usize,

    // Helical bore
    pub bore_depth_mm: f64,
    pub bore_hole_d_mm: f64,
    pub bore_tool_d_mm: f64,
    pub bore_base_cut_feed: f64,
    pub bore_base_ramp_feed: f64,
    pub bore_chip_clear_depth_mm: f64,
    pub bore_r_plane_z_wcs: f64,

    // Helical thread milling
    pub thread_major_d_mm: f64,
    pub thread_minor_d_mm: f64,
    pub thread_pitch_mm: f64,
    pub thread_tool_d_mm: f64,
    pub thread_edge_feed_mm_min: f64,

    // Edge chamfering
    pub chamfer_width_mm: f64,
    pub chamfer_tip_offset_mm: f64,
    pub chamfer_tip_dia_mm: f64,
    pub chamfer_included_deg: f64,
    pub chamfer_upper_z_wcs: f64,
    pub chamfer_lower_floor_z_wcs: f64,
    pub chamfer_boss_half_x_mm: f64,
    pub chamfer_boss_half_y_mm: f64,

    // Curve trace engraving
    pub trace_strokes: Vec<ArcPolyline2D>,
    pub trace_depth_mm: f64,
    pub trace_retract_z_wcs: f64,

    // Two-stage flat-depth V-Carve
    pub vcarve_flat_depth_mm: f64,
    pub vcarve_angle_deg: f64,
    pub vcarve_tip_dia_mm: f64,
    pub vcarve_clear_tool_id: String,
    pub vcarve_clear_tool_r_mm: f64,
    pub vcarve_shape_half_w_mm: f64,
    pub vcarve_shape_half_h_mm: f64,
    pub vcarve_contour_wcs: Option<ArcPolyline2D>,

    // V-Inlay male plug
    pub inlay_start_depth_mm: f64,
    pub inlay_glue_gap_mm: f64,
    pub inlay_border_margin_mm: f64,
    pub inlay_angle_deg: f64,
    pub inlay_tip_dia_mm: f64,
    pub inlay_artwork_aabb: Option<Aabb2>,
    pub inlay_mirrored_solid_probe: DVec2,
    pub inlay_unmirrored_only_probe: DVec2,
}

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When steps (Rule 4)
    reg.when("I validate the project", when_validate_project);
    reg.when(
        "I attempt to generate toolpaths for the setup",
        when_attempt_generate_toolpaths_for_setup,
    );

    // File 1: tool_library_and_fusion_import.feature
    reg.given(
        "a cutting tool preset with a generated cutter diameter, flute count, surface speed, and target chipload",
        given_cutting_tool_preset_params,
    );
    reg.when(
        "I update the preset surface speed, spindle speed, chipload, feedrate, and radial stepover below half the cutter diameter",
        when_update_feeds_and_speeds,
    );
    reg.then(
        "the coupled spindle speed, surface speed, feedrate, and chipload obey exact cutting kinematics",
        then_feeds_and_speeds_obey_kinematics,
    );
    reg.then(
        "radial chip thinning reports the thinned chip ratio and a higher compensated feedrate within safe limits",
        then_radial_chip_thinning_accurate,
    );
    reg.given(
        "a Fusion 360 tool library archive containing supported metric and inch cutters with presets alongside an unsupported tool type",
        given_fusion_archive_supported_and_unsupported,
    );
    reg.when(
        "I import the Fusion 360 tool library",
        when_import_fusion_library,
    );
    reg.then(
        "every supported cutter and cutting preset is converted accurately to canonical millimeter dimensions",
        then_fusion_cutters_and_presets_converted,
    );
    reg.then(
        "the import report includes a warning for the unsupported tool type without failing the import",
        then_fusion_warns_on_unsupported_type,
    );
    reg.given(
        "a malformed Fusion 360 tool library file and a Fusion 360 tool archive containing an unsafe path-traversal entry",
        given_invalid_and_traversal_fusion_archives,
    );
    reg.when(
        "I attempt to import both invalid Fusion 360 tool libraries",
        when_attempt_import_invalid_fusion_libraries,
    );
    reg.then(
        "importing the malformed file fails with a clear syntax or archive error",
        then_fusion_malformed_fails,
    );
    reg.then(
        "importing the path-traversal archive is rejected with an unsafe archive entry error",
        then_fusion_traversal_rejected,
    );

    // File 2: tool_and_cutter_validation.feature
    reg.given(
        "a project whose tool library contains cutters with invalid physical dimensions",
        given_project_with_invalid_dimension_cutters,
    );
    reg.then(
        "project validation fails with clear errors describing each invalid cutter dimension",
        then_validation_reports_invalid_cutter_dimensions,
    );
    reg.given(
        "a setup containing machining operations assigned incompatible cutter types",
        given_setup_with_incompatible_cutter_ops,
    );
    reg.when(
        "I validate the project and attempt toolpath generation for the setup",
        when_validate_and_attempt_generate,
    );
    reg.then(
        "both project validation and toolpath generation reject every incompatible cutter assignment with a clear error",
        then_incompatible_cutters_rejected_both_ways,
    );

    // File 3: facing_and_pocket_2d.feature
    reg.given(
        "a setup on a part with stock allowance configured with facing operations for stock box, model silhouette, and selected region boundaries",
        given_setup_with_three_facing_boundaries,
    );
    reg.then(
        "each facing toolpath machines the top allowance cleanly within its configured boundary and tool containment",
        then_facing_boundaries_and_containment_respected,
    );
    reg.given(
        "a setup with an enclosed pocket operation and an outside-boss clearing operation to the stock boundary",
        given_setup_with_enclosed_and_outside_boss_pockets,
    );
    reg.then(
        "the enclosed pocket enters via a helical ramp inside the pocket walls",
        then_enclosed_pocket_uses_helical_entry,
    );
    reg.then(
        "the outside-boss pocket enters from open air outside the stock edge while clearing around the raised boss without gouging it",
        then_outside_boss_pocket_uses_open_air_entry_and_spares_boss,
    );
    reg.given(
        "a setup with a 2D Pocket operation whose pocket is narrower than the assigned cutter diameter",
        given_setup_with_narrow_pocket,
    );
    reg.given(
        "a setup with a wide enclosed inside-out 2D Pocket operation whose interior is much larger than the minimum helix diameter",
        given_setup_with_wide_inside_out_pocket_small_leaf,
    );
    reg.then(
        "toolpath generation fails with a clear error stating the pocket is too narrow for the cutter",
        then_narrow_pocket_generation_fails,
    );

    // File 4: contour_tabs_and_rest.feature
    reg.given(
        "a setup with an outer perimeter contour operation configured with rectangular holding tabs shorter than the part height",
        given_setup_with_outer_contour_rectangular_tabs,
    );
    reg.then(
        "the toolpath retracts vertically up and bridges horizontally across every generated rectangular tab location",
        then_toolpath_retracts_vertically_over_rectangular_tabs,
    );
    reg.given(
        "a setup with a pocket roughed by a larger cutter followed by a 2D rest machining finishing operation using a smaller cutter",
        given_setup_with_2d_rest_machining,
    );
    reg.then(
        "the rest machining toolpath cuts only the tight corner material left uncut by the larger roughing cutter",
        then_rest_machining_cuts_only_uncut_corners,
    );

    // File 5: drilling_and_helical_boring.feature
    reg.given(
        "a setup with a through-hole plate configured with deep peck drilling and chip-breaking drilling operations with drill-tip breakthrough enabled",
        given_setup_with_peck_and_chipbreak_drilling,
    );
    reg.then(
        "each drilling operation emits its configured drilling cycle with tip breakthrough depth past the bottom of the plate",
        then_drilling_emits_cycles_with_tip_breakthrough,
    );
    reg.given(
        "a setup with a deep cylindrical bore configured for helical bore milling with inner-arc feed compensation and a chip-clear retract depth",
        given_setup_with_deep_helical_bore,
    );
    reg.then(
        "the helical bore toolpath reduces centerline feedrates proportionally to the inner orbit radius",
        then_helical_bore_compensates_inner_arc_feed,
    );
    reg.then(
        "the toolpath performs intermediate chip-clear retracts to the retract plane between deep helical stages",
        then_helical_bore_performs_chip_clear_retracts,
    );
    reg.given(
        "a setup with drilling and helical boring operations targeting a hole smaller than the assigned cutter diameter",
        given_setup_with_undersized_hole_for_drill_and_bore,
    );
    reg.then(
        "toolpath generation fails for both operations with a clear error stating the hole is smaller than the cutter",
        then_undersized_hole_fails_for_both_ops,
    );

    // File 6: helical_thread_milling.feature
    reg.given(
        "a setup with a pre-drilled pilot hole configured for internal helical thread milling with centerline feed compensation",
        given_setup_with_internal_thread_milling,
    );
    reg.then(
        "the thread milling toolpath enters and exits tangentially with helical arcs at the configured thread pitch",
        then_thread_mill_has_tangential_helical_passes_at_pitch,
    );
    reg.then(
        "the cutting pass feedrate is scaled by the centerline-to-major-diameter compensation ratio",
        then_thread_mill_scales_centerline_feed,
    );
    reg.given(
        "a setup with thread milling operations that have a multi-form pitch mismatch or insufficient pilot-hole clearance",
        given_setup_with_invalid_thread_mill_ops,
    );
    reg.then(
        "toolpath generation fails for both thread milling operations with clear geometry errors",
        then_invalid_thread_mill_ops_fail,
    );

    // File 7: chamfer_and_engraving.feature
    reg.given(
        "a setup with a stepped part configured with an edge chamfer operation whose tip depth stays clear of the adjacent lower floor",
        given_setup_with_stepped_edge_chamfer,
    );
    reg.then(
        "the chamfer toolpath cuts along the offset upper edge at the exact chamfer tip depth strictly above the adjacent lower floor",
        then_edge_chamfer_clear_of_adjacent_floor,
    );
    reg.given(
        "a setup on flat stock with open single-line strokes configured for a curve trace engraving operation at a positive cutting depth",
        given_setup_with_curve_trace_engraving,
    );
    reg.then(
        "the engraving toolpath traces every open stroke along its centerline at the configured cutting depth and retracts between strokes",
        then_curve_trace_follows_open_strokes_at_depth,
    );

    // File 8: vcarve_clearing_and_inlay.feature
    reg.given(
        "a setup on flat stock with a wide closed vector shape configured for two-stage flat-depth V-Carving with a clearing endmill and a V-bit",
        given_setup_with_two_stage_flat_vcarve,
    );
    reg.then(
        "the clearing endmill clears the flat-bottom interior at the configured carve depth inset from the bevel walls",
        then_vcarve_clearing_endmill_clears_interior_inset,
    );
    reg.then(
        "the V-bit finishes the perimeter bevels and corners down to the configured carve depth without cutting outside the outline",
        then_vcarve_vbit_finishes_bevels_inside_outline,
    );
    reg.given(
        "a setup on flat stock with an asymmetric closed vector shape configured for a V-inlay male plug with a start depth and glue gap",
        given_setup_with_vcarve_male_plug_inlay,
    );
    reg.then(
        "the V-inlay male plug toolpath carves a bordered pocket down to the combined start depth and glue gap around the mirrored plug",
        then_inlay_plug_carves_bordered_pocket_to_depth,
    );
    reg.then(
        "the uncut raised plug matches the horizontally mirrored outline inset for the V-bit bevel at the start depth",
        then_inlay_plug_matches_mirrored_eroded_outline,
    );
}

// ── Shared helpers ───────────────────────────────────────────────────────────────────────────────

fn make_flat_tool(id: &str, tool_number: u32, diameter_mm: f64) -> Tool {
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
        stickout_length_mm: 32.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: 24.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_flat",
            name: "Aluminum 6061",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 3.0,
            default_stepover_mm: diameter_mm * 0.4,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_drill_tool(id: &str, tool_number: u32, diameter_mm: f64, point_angle_deg: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm {point_angle_deg:.0}° Twist Drill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 40.0,
        geometry: CutterGeometry::TwistDrill {
            diameter_mm,
            point_angle_deg,
            flute_length_mm: 32.0,
            overall_length_mm: 75.0,
            shank_diameter_mm: diameter_mm,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_drill",
            name: "Aluminum 6061 Drill",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 90.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: diameter_mm * 0.8,
            default_stepover_mm: diameter_mm,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

fn make_chamfer_vbit(
    id: &str,
    tool_number: u32,
    outer_dia_mm: f64,
    tip_dia_mm: f64,
    included_angle_deg: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{outer_dia_mm:.1}mm {included_angle_deg:.0}° Chamfer/V-Bit"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm: outer_dia_mm,
            tip_diameter_mm: tip_dia_mm,
            included_angle_deg,
            flute_length_mm: 18.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: outer_dia_mm.min(6.35),
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "vbit_preset",
            name: "Chamfer / V-Carve",
            material: "Aluminum / Hardwood",
            diameter_mm: outer_dia_mm,
            flutes: 2,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 2.5,
            default_stepover_mm: 0.5,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_thread_mill_tool(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    pitch_mm: f64,
    teeth_count: u32,
) -> Tool {
    let flute_len = (pitch_mm * f64::from(teeth_count.max(1))).max(0.8);
    let neck_len = (flute_len + 14.0).max(20.0);
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("Ø{diameter_mm:.2}mm P{pitch_mm:.2} Thread Mill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: neck_len + 8.0,
        geometry: CutterGeometry::ThreadMill {
            diameter_mm,
            neck_diameter_mm: diameter_mm * 0.65,
            neck_length_mm: neck_len,
            pitch_mm,
            teeth_count,
            thread_angle_deg: 60.0,
            flute_length_mm: flute_len,
            overall_length_mm: neck_len + 25.0,
            shank_diameter_mm: diameter_mm.max(6.0),
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_thread",
            name: "Aluminum Thread Mill",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.02,
            default_stepdown_mm: pitch_mm,
            default_stepover_mm: 0.5,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

fn closed_polygon_polyline(verts: &[DVec2]) -> ArcPolyline2D {
    let n = verts.len();
    let mut segs = Vec::with_capacity(n);
    for i in 0..n {
        segs.push(ArcSegment2D::Line {
            start: verts[i],
            end: verts[(i + 1) % n],
        });
    }
    ArcPolyline2D {
        segments: segs,
        closed: true,
    }
}

fn open_polyline(verts: &[DVec2]) -> ArcPolyline2D {
    let mut segs = Vec::with_capacity(verts.len().saturating_sub(1));
    for pair in verts.windows(2) {
        segs.push(ArcSegment2D::Line {
            start: pair[0],
            end: pair[1],
        });
    }
    ArcPolyline2D {
        segments: segs,
        closed: false,
    }
}

fn rect_ccw(cx: f64, cy: f64, w: f64, h: f64) -> ArcPolyline2D {
    let hx = 0.5 * w;
    let hy = 0.5 * h;
    closed_polygon_polyline(&[
        DVec2::new(cx - hx, cy - hy),
        DVec2::new(cx + hx, cy - hy),
        DVec2::new(cx + hx, cy + hy),
        DVec2::new(cx - hx, cy + hy),
    ])
}

fn active_op_toolpath(
    world: &BddWorld,
    op_idx: usize,
) -> Result<std::sync::Arc<GeneratedToolpath>, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, op_idx, world.cad_revision)
        .map(|(_, tp)| tp)
        .ok_or_else(|| StepError::MissingState(format!("cached toolpath for op {op_idx}")))
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Builds a minimal stored (method 0) ZIP archive in memory (zero extra crate dependencies).
fn build_stored_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for &(name, data) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = data.len() as u32;

        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory file header
        central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u32.to_le_bytes());
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central_dir);

    // End of central directory record
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Builds a manifold stepped boss STEP solid:
/// base block `[0..base_x] × [0..base_y] × [0..base_h]` with centered raised boss
/// `[margin..base_x-margin] × [margin..base_y-margin] × [base_h..base_h+boss_h]`.
fn build_stepped_boss_step(
    base_x: f64,
    base_y: f64,
    base_h: f64,
    margin: f64,
    boss_h: f64,
) -> Result<String, StepError> {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(base_x, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(base_x, base_y, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, base_y, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();
    let base_face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("stepped base plane: {e}")))?;
    let base_solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, base_h));
    let mut shell_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = shell_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty base shell".to_string()))?;
    let mut step_wires = old_top.boundaries();

    // Raised boss extruded upward from `z = base_h` to `z = base_h + boss_h`
    let b0 = builder::vertex(Point3::new(margin, margin, base_h));
    let b1 = builder::vertex(Point3::new(base_x - margin, margin, base_h));
    let b2 = builder::vertex(Point3::new(base_x - margin, base_y - margin, base_h));
    let b3 = builder::vertex(Point3::new(margin, base_y - margin, base_h));
    let boss_wire: Wire = vec![
        builder::line(&b0, &b1),
        builder::line(&b1, &b2),
        builder::line(&b2, &b3),
        builder::line(&b3, &b0),
    ]
    .into();
    let boss_base = builder::try_attach_plane(vec![boss_wire])
        .map_err(|e| StepError::Execution(format!("boss base plane: {e}")))?;
    let boss_solid = builder::extrude(&boss_base, Vector3::new(0.0, 0.0, boss_h));
    let mut boss_faces: Vec<Face> = boss_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing boss shell".to_string()))?
        .into_iter()
        .collect();
    // Remove the bottom face of the boss (index 0) where it joins `old_top`
    let boss_bottom = boss_faces.remove(0);
    let boss_footprint_wire = boss_bottom
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing boss footprint wire".to_string()))?;
    // `boss_bottom` faces -Z (CW viewed from +Z), which is already the right hole winding for `step_wires` (+Z top face)!
    step_wires.push(boss_footprint_wire);

    let step_face = builder::try_attach_plane(step_wires)
        .map_err(|e| StepError::Execution(format!("stepped flange face: {e}")))?;
    shell_faces.push(step_face);
    shell_faces.extend(boss_faces);

    let shell: Shell = shell_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("non-manifold stepped boss solid: {e}")))?;
    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: "bdd_stepped_boss.step".to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

// ── Shared canonical When steps ──────────────────────────────────────────────────────────────────

fn when_validate_project(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let report = validate_project(project, None, world.cad_doc.as_ref());
    world.cam_2d.validation_report = Some(report);
    Ok(())
}

fn when_attempt_generate_toolpaths_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let batch = generate_project_blocking(
        project,
        cad_doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    world.cam_2d.last_gen_errors = batch.errors;
    Ok(())
}

// ── File 1: Tool Library Feeds/Speeds & Fusion 360 Import ────────────────────────────────────────

fn given_cutting_tool_preset_params(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_cutting_tool_preset_params")?;
    let d = world.rng.f64_step("fs_diameter_mm", 3.0, 12.0, 1.0);
    let flutes = world.rng.u32_range("fs_flutes", 2, 6);
    let vc0 = world
        .rng
        .f64_step("fs_vc_initial_m_min", 100.0, 260.0, 10.0);
    let fz0 = world
        .rng
        .f64_step("fs_fz_initial_mm_tooth", 0.015, 0.055, 0.005);
    let vc1 = world
        .rng
        .f64_step("fs_vc_updated_m_min", 120.0, 320.0, 15.0);
    let rpm1 = world
        .rng
        .f64_step("fs_rpm_updated", 6_000.0, 22_000.0, 500.0);
    let fz1 = world
        .rng
        .f64_step("fs_fz_updated_mm_tooth", 0.020, 0.070, 0.005);
    let vf1 = world
        .rng
        .f64_step("fs_vf_updated_mm_min", 400.0, 2_400.0, 50.0);
    let ae_frac = world.rng.f64_range("fs_ae_fraction", 0.08, 0.35);

    world.cam_2d.fs_diameter_mm = d;
    world.cam_2d.fs_flutes = flutes;
    world.cam_2d.fs_vc_initial = vc0;
    world.cam_2d.fs_fz_initial = fz0;
    world.cam_2d.fs_vc_updated = vc1;
    world.cam_2d.fs_rpm_updated = rpm1;
    world.cam_2d.fs_fz_updated = fz1;
    world.cam_2d.fs_vf_updated = vf1;
    world.cam_2d.fs_stepover_mm = d * ae_frac;
    Ok(())
}

fn when_update_feeds_and_speeds(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &mut world.cam_2d;
    let base = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: "bdd_fs",
        name: "BDD Preset",
        material: "Aluminum 6061",
        diameter_mm: st.fs_diameter_mm,
        flutes: st.fs_flutes,
        surface_speed_m_min: st.fs_vc_initial,
        chipload_mm_tooth: st.fs_fz_initial,
        default_stepdown_mm: st.fs_diameter_mm * 0.5,
        default_stepover_mm: st.fs_stepover_mm,
        coolant_override: None,
    });

    let mut p_vc_lock = base.clone();
    p_vc_lock.set_surface_speed_m_min(st.fs_vc_updated, st.fs_diameter_mm, st.fs_flutes, true);

    let mut p_vc_unlock = base.clone();
    p_vc_unlock.set_surface_speed_m_min(st.fs_vc_updated, st.fs_diameter_mm, st.fs_flutes, false);

    let mut p_rpm = base.clone();
    p_rpm.set_spindle_rpm(st.fs_rpm_updated, st.fs_diameter_mm, st.fs_flutes, true);

    let mut p_fz = base.clone();
    p_fz.set_chipload_mm_tooth(st.fs_fz_updated, st.fs_flutes);

    let mut p_vf = base.clone();
    p_vf.set_cutting_feed_mm_min(st.fs_vf_updated, st.fs_flutes);

    st.fs_thinning_hint = compute_radial_chip_thinning(
        st.fs_diameter_mm,
        st.fs_stepover_mm,
        base.chipload_mm_tooth,
        base.cutting_feed_mm_min,
    );
    st.fs_no_thinning_hint = compute_radial_chip_thinning(
        st.fs_diameter_mm,
        st.fs_diameter_mm * 0.55,
        base.chipload_mm_tooth,
        base.cutting_feed_mm_min,
    );
    st.fs_adaptive_feed = compute_adaptive_thinning_feed(
        st.fs_diameter_mm,
        st.fs_stepover_mm,
        base.cutting_feed_mm_min,
        2.5,
    );

    st.fs_preset_after_vc_lock = Some(p_vc_lock);
    st.fs_preset_after_vc_unlock = Some(p_vc_unlock);
    st.fs_preset_after_rpm = Some(p_rpm);
    st.fs_preset_after_fz = Some(p_fz);
    st.fs_preset_after_vf = Some(p_vf);
    Ok(())
}

/// Verifies coupled RPM/Vc/Vf/fz kinematics on a [`CuttingPreset`] update.
/// Exposed publicly for negative unit testing.
pub fn verify_coupled_feeds_and_speeds(
    preset: &CuttingPreset,
    diameter_mm: f64,
    flutes: u32,
    expected_vc: f64,
    expected_fz: f64,
) -> Result<(), StepError> {
    let expected_rpm = rpm_from_surface_speed(expected_vc, diameter_mm)
        .ok_or_else(|| StepError::Assertion("invalid expected surface speed".to_string()))?;
    let expected_vf = feed_from_chipload(expected_rpm, flutes, expected_fz);
    if (preset.spindle_rpm - expected_rpm).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "spindle_rpm {:.4} != expected {:.4}",
            preset.spindle_rpm, expected_rpm
        )));
    }
    if (preset.cutting_feed_mm_min - expected_vf).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "cutting_feed_mm_min {:.4} != expected {:.4}",
            preset.cutting_feed_mm_min, expected_vf
        )));
    }
    if (preset.chipload_mm_tooth - expected_fz).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "chipload_mm_tooth {:.6} != expected {:.6}",
            preset.chipload_mm_tooth, expected_fz
        )));
    }
    Ok(())
}

fn then_feeds_and_speeds_obey_kinematics(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let d = st.fs_diameter_mm;
    let z = st.fs_flutes;

    let p_vc_lock = st
        .fs_preset_after_vc_lock
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_vc_lock".to_string()))?;
    verify_coupled_feeds_and_speeds(p_vc_lock, d, z, st.fs_vc_updated, st.fs_fz_initial)?;

    // With lock_chipload = false, cutting feed stays at initial feed while chipload recalculates!
    let p_vc_unlock = st
        .fs_preset_after_vc_unlock
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_vc_unlock".to_string()))?;
    let rpm_init = rpm_from_surface_speed(st.fs_vc_initial, d)
        .ok_or_else(|| StepError::Assertion("rpm_init".to_string()))?;
    let vf_init = feed_from_chipload(rpm_init, z, st.fs_fz_initial);
    let rpm_upd = rpm_from_surface_speed(st.fs_vc_updated, d)
        .ok_or_else(|| StepError::Assertion("rpm_upd".to_string()))?;
    let expected_fz_unlock = chipload_from_feed(rpm_upd, z, vf_init)
        .ok_or_else(|| StepError::Assertion("fz_unlock".to_string()))?;
    verify_coupled_feeds_and_speeds(p_vc_unlock, d, z, st.fs_vc_updated, expected_fz_unlock)?;

    // Updating RPM recalculates surface speed & scales feed with locked chipload
    let p_rpm = st
        .fs_preset_after_rpm
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_rpm".to_string()))?;
    let expected_vc_from_rpm = surface_speed_from_rpm(st.fs_rpm_updated, d)
        .ok_or_else(|| StepError::Assertion("vc_from_rpm".to_string()))?;
    verify_coupled_feeds_and_speeds(p_rpm, d, z, expected_vc_from_rpm, st.fs_fz_initial)?;

    // Updating chipload recalculates feedrate
    let p_fz = st
        .fs_preset_after_fz
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_fz".to_string()))?;
    verify_coupled_feeds_and_speeds(p_fz, d, z, st.fs_vc_initial, st.fs_fz_updated)?;

    // Updating cutting feed recalculates chipload
    let p_vf = st
        .fs_preset_after_vf
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_vf".to_string()))?;
    let expected_fz_from_vf = chipload_from_feed(rpm_init, z, st.fs_vf_updated)
        .ok_or_else(|| StepError::Assertion("fz_from_vf".to_string()))?;
    verify_coupled_feeds_and_speeds(p_vf, d, z, st.fs_vc_initial, expected_fz_from_vf)?;

    Ok(())
}

/// Verifies radial chip thinning ratio, thinned chip thickness, and compensated feedrate.
/// Exposed publicly for negative unit testing.
pub fn verify_radial_chip_thinning_hint(
    hint: Option<ChipThinningHint>,
    diameter_mm: f64,
    stepover_mm: f64,
    nominal_fz: f64,
    nominal_feed: f64,
) -> Result<(), StepError> {
    let h = hint.ok_or_else(|| {
        StepError::Assertion("expected radial chip thinning hint for ae < 0.5*D".to_string())
    })?;
    let ae_over_d = stepover_mm / diameter_mm;
    let expected_ratio = (2.0 * (ae_over_d * (1.0 - ae_over_d)).sqrt()).clamp(0.05, 1.0);
    let expected_hex = nominal_fz * expected_ratio;
    let expected_boost = (1.0 / expected_ratio).min(2.5);
    let expected_comp = nominal_feed * expected_boost;

    if (h.thickness_ratio - expected_ratio).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "thickness_ratio {:.6} != expected {:.6}",
            h.thickness_ratio, expected_ratio
        )));
    }
    if (h.actual_hex_mm - expected_hex).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "actual_hex_mm {:.6} != expected {:.6}",
            h.actual_hex_mm, expected_hex
        )));
    }
    if (h.compensated_feed_mm_min - expected_comp).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "compensated_feed_mm_min {:.4} != expected {:.4}",
            h.compensated_feed_mm_min, expected_comp
        )));
    }
    if h.compensated_feed_mm_min <= nominal_feed
        || h.compensated_feed_mm_min > nominal_feed * 2.5 + 1e-4
    {
        return Err(StepError::Assertion(format!(
            "compensated feed {:.2} out of safe range ({:.2}, {:.2}]",
            h.compensated_feed_mm_min,
            nominal_feed,
            nominal_feed * 2.5
        )));
    }
    Ok(())
}

fn then_radial_chip_thinning_accurate(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let rpm_init = rpm_from_surface_speed(st.fs_vc_initial, st.fs_diameter_mm)
        .ok_or_else(|| StepError::Assertion("rpm_init".to_string()))?;
    let vf_init = feed_from_chipload(rpm_init, st.fs_flutes, st.fs_fz_initial);

    verify_radial_chip_thinning_hint(
        st.fs_thinning_hint,
        st.fs_diameter_mm,
        st.fs_stepover_mm,
        st.fs_fz_initial,
        vf_init,
    )?;

    if st.fs_no_thinning_hint.is_some() {
        return Err(StepError::Assertion(
            "radial chip thinning should be None when stepover >= 0.5 * diameter".to_string(),
        ));
    }

    if let Some(h) = st.fs_thinning_hint
        && (st.fs_adaptive_feed - h.compensated_feed_mm_min).abs() > 1e-3
    {
        return Err(StepError::Assertion(format!(
            "adaptive thinning feed {:.3} != radial chip thinning compensated feed {:.3}",
            st.fs_adaptive_feed, h.compensated_feed_mm_min
        )));
    }
    Ok(())
}

fn given_fusion_archive_supported_and_unsupported(world: &mut BddWorld) -> Result<(), StepError> {
    let flat_d = world.rng.f64_step("fusion_flat_d_mm", 4.0, 10.0, 1.0);
    let flat_rpm = world
        .rng
        .f64_step("fusion_flat_rpm", 10_000.0, 20_000.0, 1_000.0);
    let flat_fz = world.rng.f64_step("fusion_flat_fz", 0.02, 0.05, 0.005);
    let ball_d_in = world.rng.f64_step("fusion_ball_d_in", 0.125, 0.375, 0.125);
    let ball_sfm = world.rng.f64_step("fusion_ball_sfm", 400.0, 800.0, 50.0);
    let chamfer_ang = *world
        .rng
        .pick("fusion_chamfer_ang", &[60.0_f64, 90.0_f64])
        .ok_or_else(|| StepError::Execution("pick chamfer angle".to_string()))?;
    let drill_d = world.rng.f64_step("fusion_drill_d_mm", 3.0, 8.0, 0.5);
    let tm_pitch = *world
        .rng
        .pick("fusion_tm_pitch", &[1.0_f64, 1.25_f64, 1.5_f64])
        .ok_or_else(|| StepError::Execution("pick tm pitch".to_string()))?;
    let unsupported = "form mill".to_string();

    let json = format!(
        r#"{{
  "data": [
    {{
      "type": "flat end mill",
      "unit": "millimeters",
      "description": "Metric Flat Endmill",
      "guid": "bdd-flat-1",
      "geometry": {{ "DC": {flat_d}, "LCF": 18.0, "OAL": 55.0, "SFDM": {flat_d}, "NOF": 3 }},
      "post-process": {{ "number": 1, "clockwise": true, "coolant": "air" }},
      "start-values": {{
        "presets": [{{
          "guid": "preset-al",
          "name": "Aluminum Rough",
          "n": {flat_rpm},
          "f_z": {flat_fz}
        }}]
      }}
    }},
    {{
      "type": "ball end mill",
      "unit": "inches",
      "description": "Inch Ball Endmill",
      "guid": "bdd-ball-2",
      "geometry": {{ "DC": {ball_d_in}, "LCF": 0.75, "OAL": 2.5, "SFDM": {ball_d_in}, "NOF": 2 }},
      "post-process": {{ "number": 2, "clockwise": true, "coolant": "mist" }},
      "start-values": {{
        "presets": [{{
          "guid": "preset-finish",
          "name": "3D Finish",
          "v_c": {ball_sfm},
          "f_z": 0.001
        }}]
      }}
    }},
    {{
      "type": "chamfer mill",
      "unit": "millimeters",
      "description": "Chamfer Mill",
      "guid": "bdd-chamfer-3",
      "geometry": {{ "DC": 10.0, "TPD": 0.5, "SIG": {chamfer_ang}, "LCF": 12.0, "OAL": 50.0, "NOF": 2 }},
      "post-process": {{ "number": 3 }}
    }},
    {{
      "type": "drill",
      "unit": "millimeters",
      "description": "Twist Drill",
      "guid": "bdd-drill-4",
      "geometry": {{ "DC": {drill_d}, "SIG": 118.0, "LCF": 30.0, "OAL": 65.0, "NOF": 2 }},
      "post-process": {{ "number": 4 }}
    }},
    {{
      "type": "thread mill",
      "unit": "millimeters",
      "description": "ISO Thread Mill",
      "guid": "bdd-tm-5",
      "geometry": {{ "DC": 5.0, "TP": {tm_pitch}, "LCF": 1.5, "OAL": 50.0, "ND": 3.2, "LN": 18.0, "NOF": 3 }},
      "post-process": {{ "number": 5 }}
    }},
    {{
      "type": "{unsupported}",
      "unit": "millimeters",
      "description": "Custom Exotic Form Cutter",
      "guid": "bdd-unsupported-6",
      "geometry": {{ "DC": 12.0, "LCF": 15.0, "OAL": 60.0, "NOF": 2 }},
      "post-process": {{ "number": 6 }}
    }}
  ]
}}"#
    );

    world.cam_2d.fusion_archive_bytes = build_stored_zip_bytes(&[("tools.json", json.as_bytes())]);
    world.cam_2d.fusion_metric_flat_d_mm = flat_d;
    world.cam_2d.fusion_metric_flat_rpm = flat_rpm;
    world.cam_2d.fusion_metric_flat_fz = flat_fz;
    world.cam_2d.fusion_inch_ball_d_in = ball_d_in;
    world.cam_2d.fusion_inch_ball_sfm = ball_sfm;
    world.cam_2d.fusion_chamfer_angle_deg = chamfer_ang;
    world.cam_2d.fusion_drill_d_mm = drill_d;
    world.cam_2d.fusion_thread_pitch_mm = tm_pitch;
    world.cam_2d.fusion_unsupported_type = unsupported;
    Ok(())
}

fn when_import_fusion_library(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cam_2d.fusion_archive_bytes.clone();
    let report = world
        .driver
        .import_fusion_tools("tools", &bytes, "BDD Shop Tools")?
        .map_err(|e| StepError::Execution(format!("import_fusion_tools failed: {e}")))?;
    world.mark_driver_exercised();
    world.cam_2d.fusion_report = Some(report);
    Ok(())
}

fn then_fusion_cutters_and_presets_converted(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let rep = st
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_report".to_string()))?;

    if rep.imported_tool_count != 5 {
        return Err(StepError::Assertion(format!(
            "expected 5 supported Fusion tools, got {}",
            rep.imported_tool_count
        )));
    }
    if rep.imported_preset_count != 2 {
        return Err(StepError::Assertion(format!(
            "expected 2 imported presets, got {}",
            rep.imported_preset_count
        )));
    }

    let flat = rep
        .library
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .ok_or_else(|| StepError::Assertion("missing imported FlatEndmill".to_string()))?;
    if (flat.geometry.cutting_diameter_mm() - st.fusion_metric_flat_d_mm).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "imported flat diameter {:.4} != expected {:.4}",
            flat.geometry.cutting_diameter_mm(),
            st.fusion_metric_flat_d_mm
        )));
    }
    let flat_preset = flat
        .presets
        .first()
        .ok_or_else(|| StepError::Assertion("missing flat preset".to_string()))?;
    let expected_vf = feed_from_chipload(st.fusion_metric_flat_rpm, 3, st.fusion_metric_flat_fz);
    if (flat_preset.cutting_feed_mm_min - expected_vf).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "imported flat preset feed {:.2} != expected {:.2}",
            flat_preset.cutting_feed_mm_min, expected_vf
        )));
    }

    let ball = rep
        .library
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .ok_or_else(|| StepError::Assertion("missing imported BallEndmill".to_string()))?;
    let expected_ball_mm = st.fusion_inch_ball_d_in * MM_PER_INCH;
    if (ball.geometry.cutting_diameter_mm() - expected_ball_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "imported inch ball diameter {:.4} mm != expected {:.4} mm",
            ball.geometry.cutting_diameter_mm(),
            expected_ball_mm
        )));
    }
    if ball.native_unit != DisplayUnit::Inch {
        return Err(StepError::Assertion(format!(
            "expected inch native_unit for ball mill, got {:?}",
            ball.native_unit
        )));
    }
    let ball_preset = ball
        .presets
        .first()
        .ok_or_else(|| StepError::Assertion("missing ball preset".to_string()))?;
    let expected_vc_m_min = st.fusion_inch_ball_sfm * METERS_PER_FOOT;
    if (ball_preset.surface_speed_m_min - expected_vc_m_min).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "imported inch SFM converted to {:.3} m/min != expected {:.3} m/min",
            ball_preset.surface_speed_m_min, expected_vc_m_min
        )));
    }

    let has_chamfer = rep.library.tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::ChamferMill {
                included_angle_deg,
                ..
            } if (included_angle_deg - st.fusion_chamfer_angle_deg).abs() < 1e-3
        )
    });
    if !has_chamfer {
        return Err(StepError::Assertion(
            "missing imported ChamferMill with expected angle".to_string(),
        ));
    }
    let has_drill = rep.library.tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::TwistDrill { diameter_mm, .. }
                if (diameter_mm - st.fusion_drill_d_mm).abs() < 1e-4
        )
    });
    if !has_drill {
        return Err(StepError::Assertion(
            "missing imported TwistDrill with expected diameter".to_string(),
        ));
    }
    let has_tm = rep.library.tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::ThreadMill { pitch_mm, .. }
                if (pitch_mm - st.fusion_thread_pitch_mm).abs() < 1e-4
        )
    });
    if !has_tm {
        return Err(StepError::Assertion(
            "missing imported ThreadMill with expected pitch".to_string(),
        ));
    }

    Ok(())
}

fn then_fusion_warns_on_unsupported_type(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let rep = st
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_report".to_string()))?;
    let warned = rep
        .warnings
        .iter()
        .any(|w| w.to_ascii_lowercase().contains(&st.fusion_unsupported_type));
    if !warned {
        return Err(StepError::Assertion(format!(
            "expected warning mentioning '{}', got warnings: {:?}",
            st.fusion_unsupported_type, rep.warnings
        )));
    }
    Ok(())
}

fn given_invalid_and_traversal_fusion_archives(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("fusion_bad_suffix", 100, 999);
    let malformed = format!("{{ \"data\": [ {{ \"type\": \"flat end mill\", \"broken_{suffix}");
    let valid_json = format!(
        r#"{{"data":[{{"type":"flat end mill","unit":"millimeters","description":"T{suffix}","geometry":{{"DC":6.0,"NOF":2}}}}]}}"#
    );
    let traversal_entry = format!("../escape_{suffix}/tools.json");
    let traversal_zip = build_stored_zip_bytes(&[(&traversal_entry, valid_json.as_bytes())]);

    world.cam_2d.fusion_malformed_bytes = malformed.into_bytes();
    world.cam_2d.fusion_traversal_bytes = traversal_zip;
    Ok(())
}

fn when_attempt_import_invalid_fusion_libraries(world: &mut BddWorld) -> Result<(), StepError> {
    let malformed = world.cam_2d.fusion_malformed_bytes.clone();
    let traversal = world.cam_2d.fusion_traversal_bytes.clone();
    let res_malformed = world
        .driver
        .import_fusion_tools("json", &malformed, "Malformed Fusion")?;
    let res_traversal =
        world
            .driver
            .import_fusion_tools("tools", &traversal, "Traversal Fusion")?;
    world.mark_driver_exercised();
    world.cam_2d.fusion_malformed_result = Some(res_malformed);
    world.cam_2d.fusion_traversal_result = Some(res_traversal);
    Ok(())
}

fn then_fusion_malformed_fails(world: &mut BddWorld) -> Result<(), StepError> {
    let res = world
        .cam_2d
        .fusion_malformed_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_malformed_result".to_string()))?;
    match res {
        Err(FusionImportError::Json(_) | FusionImportError::Zip(_)) => Ok(()),
        Err(other) => Err(StepError::Assertion(format!(
            "expected Json or Zip error for malformed Fusion file, got: {other}"
        ))),
        Ok(_) => Err(StepError::Assertion(
            "malformed Fusion 360 file unexpectedly succeeded".to_string(),
        )),
    }
}

/// Verifies that importing a path-traversal `.tools` archive returns `UnsafeArchiveEntry`.
/// Exposed publicly for negative unit testing.
pub fn verify_fusion_traversal_rejected(
    res: &Result<FusionImportReport, FusionImportError>,
) -> Result<(), StepError> {
    match res {
        Err(FusionImportError::UnsafeArchiveEntry { .. }) => Ok(()),
        Err(other) => Err(StepError::Assertion(format!(
            "expected UnsafeArchiveEntry for path-traversal archive, got: {other}"
        ))),
        Ok(rep) => Err(StepError::Assertion(format!(
            "path-traversal Fusion `.tools` archive unexpectedly succeeded (imported {} tool(s))!",
            rep.imported_tool_count
        ))),
    }
}

fn then_fusion_traversal_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let res = world
        .cam_2d
        .fusion_traversal_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_traversal_result".to_string()))?;
    verify_fusion_traversal_rejected(res)
}

// ── File 2: Tool Geometry & Operation Cutter Compatibility Validation ────────────────────────────

fn given_project_with_invalid_dimension_cutters(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_project_with_invalid_dimension_cutters")?;
    let d_valid = world.rng.f64_step("val_tool_dia_mm", 4.0, 10.0, 1.0);
    let bad_dia = -world.rng.f64_step("val_neg_dia_mm", 0.5, 4.0, 0.5);
    let flute_len = world.rng.f64_step("val_flute_mm", 18.0, 26.0, 2.0);
    let short_stickout = flute_len - world.rng.f64_step("val_stickout_short_mm", 3.0, 8.0, 1.0);
    let bad_corner_r = 0.5 * d_valid + world.rng.f64_step("val_bad_cr_mm", 0.5, 2.0, 0.5);
    let bad_angle = world.rng.f64_step("val_bad_angle_deg", 185.0, 220.0, 5.0);

    let mut t1 = make_flat_tool("bad_dia", 1, d_valid);
    t1.name = "Negative Diameter Cutter".to_string();
    t1.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: bad_dia,
        flute_length_mm: 15.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: d_valid,
        flutes: 2,
    };

    let mut t2 = make_flat_tool("bad_stickout", 2, d_valid);
    t2.name = "Short Stickout Cutter".to_string();
    t2.stickout_length_mm = short_stickout;
    t2.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: d_valid,
        flute_length_mm: flute_len,
        overall_length_mm: 60.0,
        shank_diameter_mm: d_valid,
        flutes: 3,
    };

    let mut t3 = make_flat_tool("bad_bullnose", 3, d_valid);
    t3.name = "Oversized Corner Radius Bullnose".to_string();
    t3.geometry = CutterGeometry::BullNoseEndmill {
        diameter_mm: d_valid,
        corner_radius_mm: bad_corner_r,
        flute_length_mm: 16.0,
        overall_length_mm: 55.0,
        shank_diameter_mm: d_valid,
        flutes: 3,
    };

    let mut t4 = make_drill_tool("bad_drill_angle", 4, d_valid, bad_angle);
    t4.name = "Invalid Point Angle Drill".to_string();

    let mut project = ProjectDocument::new("Invalid Cutter Validation Project");
    let invalid_names = vec![
        t1.name.clone(),
        t2.name.clone(),
        t3.name.clone(),
        t4.name.clone(),
    ];
    project.ensure_tool_embedded(&t1);
    project.ensure_tool_embedded(&t2);
    project.ensure_tool_embedded(&t3);
    project.ensure_tool_embedded(&t4);

    world.project = Some(project);
    world.cad_doc = None;
    world.cam_2d.invalid_tool_names = invalid_names;
    Ok(())
}

/// Verifies that every expected invalid cutter name appears in an `Error` diagnostic.
/// Exposed publicly for negative unit testing.
pub fn verify_invalid_cutter_diagnostics(
    report: &ProjectValidationReport,
    expected_tool_names: &[String],
) -> Result<(), StepError> {
    if report.error_count() == 0 {
        return Err(StepError::Assertion(
            "expected project validation to report errors for invalid cutters".to_string(),
        ));
    }
    for name in expected_tool_names {
        let found = report
            .diagnostics
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error && d.message.contains(name.as_str()));
        if !found {
            return Err(StepError::Assertion(format!(
                "missing Error diagnostic for invalid cutter '{name}'; diagnostics: {:?}",
                report.diagnostics
            )));
        }
    }
    Ok(())
}

fn then_validation_reports_invalid_cutter_dimensions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_invalid_cutter_diagnostics(report, &world.cam_2d.invalid_tool_names)
}

fn given_setup_with_incompatible_cutter_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_incompatible_cutter_ops")?;
    let lx = world.rng.f64_step("incompat_lx_mm", 60.0, 80.0, 4.0);
    let ly = world.rng.f64_step("incompat_ly_mm", 50.0, 70.0, 4.0);
    let lz = world.rng.f64_step("incompat_lz_mm", 12.0, 18.0, 2.0);
    let hole_r = world.rng.f64_step("incompat_hole_r_mm", 3.0, 5.0, 0.5);
    let tool_d = world.rng.f64_step("incompat_tool_d_mm", 4.0, 6.0, 1.0);

    let step = build_parametric_plate_step(
        "bdd_incompat.step",
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx, 0.5 * ly, hole_r)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_incompat.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load incompat STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind cylinder face".to_string()))?;

    let flat = make_flat_tool("incompat_flat", 1, tool_d);
    let drill = make_drill_tool("incompat_drill", 2, tool_d, 118.0);

    let mut project = ProjectDocument::new("Incompatible Cutter Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_incompat.step", &sha));
    project.ensure_tool_embedded(&flat);
    project.ensure_tool_embedded(&drill);

    let mut sk = SketchLayer::new("sk_incompat", "Pocket Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_rect".to_string(),
        name: "Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw(0.0, 0.0, 24.0, 24.0)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing sketch region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — Incompatible", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    // Op 1: VCarve assigned a FlatEndmill (incompatible!)
    let mut op_vcarve = Operation::new("op_bad_vcarve", "Bad VCarve", OperationKind::VCarve);
    op_vcarve.tool_id = Some(flat.id.clone());
    op_vcarve.preset_id = flat.presets.first().map(|p| p.id.clone());
    op_vcarve
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_incompat".to_string(),
            region_id: reg_id.clone(),
        });

    // Op 2: ThreadMill assigned a FlatEndmill (incompatible!)
    let mut op_tm = Operation::new("op_bad_tm", "Bad Thread Mill", OperationKind::ThreadMill);
    op_tm.tool_id = Some(flat.id.clone());
    op_tm.preset_id = flat.presets.first().map(|p| p.id.clone());
    op_tm
        .selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });

    // Op 3: Pocket2D assigned a TwistDrill (incompatible!)
    let mut op_pkt = Operation::new("op_bad_pkt", "Bad Pocket", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(drill.id.clone());
    op_pkt.preset_id = drill.presets.first().map(|p| p.id.clone());
    op_pkt.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_incompat".to_string(),
        region_id: reg_id,
    });

    setup.operations = vec![op_vcarve, op_tm, op_pkt];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.incompatible_op_ids = vec![
        "Bad VCarve".to_string(),
        "Bad Thread Mill".to_string(),
        "Bad Pocket".to_string(),
    ];
    Ok(())
}

fn when_validate_and_attempt_generate(world: &mut BddWorld) -> Result<(), StepError> {
    when_validate_project(world)?;
    when_attempt_generate_toolpaths_for_setup(world)?;
    Ok(())
}

fn then_incompatible_cutters_rejected_both_ways(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;

    for op_id in &world.cam_2d.incompatible_op_ids {
        let val_rejected = report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error
                && d.message.to_ascii_lowercase().contains("incompatible")
                && (d.scope.contains(op_id.as_str()) || d.message.contains(op_id.as_str()))
        });
        if !val_rejected {
            return Err(StepError::Assertion(format!(
                "validation did not emit incompatible cutter error for '{op_id}'; diagnostics: {:?}",
                report.diagnostics
            )));
        }

        let gen_rejected = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
            scope.contains(op_id.as_str()) && msg.to_ascii_lowercase().contains("incompatible")
        });
        if !gen_rejected {
            return Err(StepError::Assertion(format!(
                "toolpath generation did not reject incompatible cutter for '{op_id}'; errors: {:?}",
                world.cam_2d.last_gen_errors
            )));
        }
    }
    Ok(())
}

// ── File 3: Facing & 2D Pocket ───────────────────────────────────────────────────────────────────

fn given_setup_with_three_facing_boundaries(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_three_facing_boundaries")?;
    let lx = world.rng.f64_step("face_lx_mm", 56.0, 76.0, 4.0);
    let ly = world.rng.f64_step("face_ly_mm", 44.0, 60.0, 4.0);
    let lz = world.rng.f64_step("face_lz_mm", 12.0, 18.0, 2.0);
    let top_allow = world.rng.f64_step("face_top_allow_mm", 1.5, 3.0, 0.5);
    let side_allow = world.rng.f64_step("face_side_allow_mm", 8.0, 12.0, 2.0);
    let tool_d = world.rng.f64_step("face_tool_d_mm", 4.0, 8.0, 2.0);
    let sel_w = lx - world.rng.f64_step("face_sel_inset_x_mm", 16.0, 22.0, 2.0);
    let sel_h = ly - world.rng.f64_step("face_sel_inset_y_mm", 14.0, 18.0, 2.0);

    let step = build_parametric_plate_step("bdd_face.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_face.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load facing STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let tool = make_flat_tool("face_flat", 1, tool_d);
    let mut project = ProjectDocument::new("Facing Boundary Modes Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_face.step", &sha));
    project.ensure_tool_embedded(&tool);

    let mut sk = SketchLayer::new("sk_face_sel", "Facing Region", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_face_rect".to_string(),
        name: "Selected Region".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw(0.0, 0.0, sel_w, sel_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing facing sketch region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Facing Boundaries",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_allow),
        side_neg_x: ParamLength::from_mm(side_allow),
        side_pos_y: ParamLength::from_mm(side_allow),
        side_neg_y: ParamLength::from_mm(side_allow),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_allow),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + top_allow),
        round_increment_mm: None,
    };

    let make_face_op = |id: &str,
                        name: &str,
                        mode: MachiningBoundaryMode,
                        containment: ToolContainmentMode,
                        sels: Vec<GeometrySelectionItem>| {
        let mut op = Operation::new(id, name, OperationKind::Facing);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = tool.presets.first().map(|p| p.id.clone());
        op.selections = sels;
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.passes.multiple_depths = false;
        if let StrategyParams::Facing(p) = op.strategy_mut() {
            p.boundary.boundary_mode = mode;
            p.boundary.tool_containment = containment;
            p.boundary.boundary_offset = ParamLength::from_mm(0.0);
            p.stepover = ParamLength::from_mm(tool_d * 0.65);
            p.pass_extension = ParamLength::from_mm(tool_d * 0.5);
        }
        op
    };

    let op_stock = make_face_op(
        "op_face_stock",
        "Face StockBox",
        MachiningBoundaryMode::StockBox,
        ToolContainmentMode::ToolOutsideBoundary,
        Vec::new(),
    );
    let op_sil = make_face_op(
        "op_face_sil",
        "Face ModelSilhouette",
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        Vec::new(),
    );
    let op_sel = make_face_op(
        "op_face_sel",
        "Face SelectedRegion",
        MachiningBoundaryMode::SelectedRegions,
        ToolContainmentMode::ToolInsideBoundary,
        vec![GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_face_sel".to_string(),
            region_id: reg_id,
        }],
    );

    setup.operations = vec![op_stock, op_sil, op_sel];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.facing_part_x_mm = lx;
    world.cam_2d.facing_part_y_mm = ly;
    world.cam_2d.facing_top_allow_mm = top_allow;
    world.cam_2d.facing_side_allow_mm = side_allow;
    world.cam_2d.facing_sel_w_mm = sel_w;
    world.cam_2d.facing_sel_h_mm = sel_h;
    world.cam_2d.facing_tool_r_mm = 0.5 * tool_d;
    Ok(())
}

fn cutting_xy_aabb(tp: &GeneratedToolpath) -> Option<(Aabb2, f64)> {
    let mut aabb = Aabb2::EMPTY;
    let mut min_z = f64::INFINITY;
    let mut any = false;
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
        any = true;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            aabb.extend_point(DVec2::new(pt.x, pt.y));
            min_z = min_z.min(pt.z);
        }
    }
    any.then_some((aabb, min_z))
}

/// Verifies facing cutting-pass XY bounds and Z depth against expected containment half-extents.
/// Exposed publicly for negative unit testing.
pub fn verify_facing_bounds_and_z(
    tp: &GeneratedToolpath,
    max_allowed_hx: f64,
    max_allowed_hy: f64,
    expected_z: f64,
    label: &str,
) -> Result<(), StepError> {
    let (aabb, min_z) = cutting_xy_aabb(tp)
        .ok_or_else(|| StepError::Assertion(format!("{label}: produced zero cutting passes")))?;
    if (min_z - expected_z).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "{label}: cut Z={min_z:.3} mm != expected top allowance Z={expected_z:.3} mm"
        )));
    }
    let tol = 0.25;
    if aabb.min.x < -max_allowed_hx - tol
        || aabb.max.x > max_allowed_hx + tol
        || aabb.min.y < -max_allowed_hy - tol
        || aabb.max.y > max_allowed_hy + tol
    {
        return Err(StepError::Assertion(format!(
            "{label}: cutting XY bounds [{:.2}..{:.2}] x [{:.2}..{:.2}] exceeded allowed ±{max_allowed_hx:.2} x ±{max_allowed_hy:.2}",
            aabb.min.x, aabb.max.x, aabb.min.y, aabb.max.y
        )));
    }
    Ok(())
}

fn then_facing_boundaries_and_containment_respected(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp_stock = active_op_toolpath(world, 0)?;
    let tp_sil = active_op_toolpath(world, 1)?;
    let tp_sel = active_op_toolpath(world, 2)?;
    let target_z = -st.facing_top_allow_mm;

    let (stock_aabb, stock_z) = cutting_xy_aabb(&tp_stock)
        .ok_or_else(|| StepError::Assertion("StockBox facing produced zero cuts".to_string()))?;
    if (stock_z - target_z).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "StockBox facing cut Z={stock_z:.3} != {target_z:.3}"
        )));
    }
    let stock_hx = 0.5 * st.facing_part_x_mm + st.facing_side_allow_mm;
    if stock_aabb.max.x < stock_hx {
        return Err(StepError::Assertion(format!(
            "StockBox ToolOutsideBoundary facing max X {:.2} did not extend beyond stock edge {stock_hx:.2}",
            stock_aabb.max.x
        )));
    }

    // ModelSilhouette + ToolCenterOnBoundary: stays within model half-extents!
    verify_facing_bounds_and_z(
        &tp_sil,
        0.5 * st.facing_part_x_mm,
        0.5 * st.facing_part_y_mm,
        target_z,
        "ModelSilhouette CenterOnBoundary",
    )?;
    let (sil_aabb, _) = cutting_xy_aabb(&tp_sil)
        .ok_or_else(|| StepError::Assertion("ModelSilhouette empty".to_string()))?;
    if sil_aabb.max.x >= stock_aabb.max.x - 1.0 {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette max X ({:.2}) was not strictly narrower than StockBox ({:.2})",
            sil_aabb.max.x, stock_aabb.max.x
        )));
    }

    // SelectedRegions + ToolInsideBoundary: center stays inside selected region eroded by tool_r!
    verify_facing_bounds_and_z(
        &tp_sel,
        0.5 * st.facing_sel_w_mm - st.facing_tool_r_mm,
        0.5 * st.facing_sel_h_mm - st.facing_tool_r_mm,
        target_z,
        "SelectedRegions ToolInsideBoundary",
    )?;

    Ok(())
}

fn given_setup_with_enclosed_and_outside_boss_pockets(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_enclosed_and_outside_boss_pockets")?;
    let tool_d = world.rng.f64_step("pkt_tool_d_mm", 4.0, 6.0, 1.0);
    let stock_x = world.rng.f64_step("pkt_stock_x_mm", 80.0, 100.0, 4.0);
    let stock_y = world.rng.f64_step("pkt_stock_y_mm", 68.0, 84.0, 4.0);
    let stock_z = world.rng.f64_step("pkt_stock_z_mm", 14.0, 20.0, 2.0);
    let enc_w = world.rng.f64_step("pkt_enc_w_mm", 32.0, 44.0, 4.0);
    let enc_h = world.rng.f64_step("pkt_enc_h_mm", 26.0, 36.0, 2.0);
    let boss_w = world.rng.f64_step("pkt_boss_w_mm", 22.0, 30.0, 2.0);
    let boss_h = world.rng.f64_step("pkt_boss_h_mm", 18.0, 26.0, 2.0);
    let depth = world.rng.f64_step("pkt_depth_mm", 4.0, 7.0, 1.0);

    let tool = make_flat_tool("pkt_flat", 1, tool_d);
    let mut project = ProjectDocument::new("2D Pocket Enclosed & Outside Boss Project");
    project.ensure_tool_embedded(&tool);

    let mut sk_enc = SketchLayer::new("sk_enc", "Enclosed Pocket", "setup_1");
    sk_enc.entities.push(SketchEntityEntry {
        id: "ent_enc".to_string(),
        name: "Enclosed Cavity".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw(0.0, 0.0, enc_w, enc_h)),
    });
    sk_enc.rebuild_regions(None);
    let enc_reg = sk_enc
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing enclosed pocket region".to_string()))?;

    let mut sk_boss = SketchLayer::new("sk_boss", "Raised Boss", "setup_1");
    sk_boss.entities.push(SketchEntityEntry {
        id: "ent_boss".to_string(),
        name: "Central Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw(0.0, 0.0, boss_w, boss_h)),
    });
    sk_boss.rebuild_regions(None);
    let boss_reg = sk_boss
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing boss region".to_string()))?;

    project.sketches.push(sk_enc);
    project.sketches.push(sk_boss);

    let mut setup = Setup::new("setup_1", "Setup 1 — 2D Pockets", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x),
        depth_y: ParamLength::from_mm(stock_y),
        height_z: ParamLength::from_mm(stock_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op_enc = Operation::new("op_enc", "Enclosed Pocket", OperationKind::Pocket2D);
    op_enc.tool_id = Some(tool.id.clone());
    op_enc.preset_id = tool.presets.first().map(|p| p.id.clone());
    op_enc.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_enc".to_string(),
        region_id: enc_reg,
    });
    op_enc.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_enc.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_enc.passes.multiple_depths = false;
    op_enc.linking.entry_mode = EntryStrategy::HelicalRamp;
    op_enc.linking.ramp_angle_deg = 3.0;
    op_enc.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op_enc.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::OutsideIn;
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
    }

    let mut op_boss = Operation::new("op_boss", "Outside Boss Clear", OperationKind::Pocket2D);
    op_boss.tool_id = Some(tool.id.clone());
    op_boss.preset_id = tool.presets.first().map(|p| p.id.clone());
    op_boss
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_boss".to_string(),
            region_id: boss_reg,
        });
    op_boss.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_boss.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_boss.passes.multiple_depths = false;
    if let StrategyParams::Pocket2D(p) = op_boss.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::ClearOutsideSelectedToStock;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(tool_d * 0.5);
    }

    setup.operations = vec![op_enc, op_boss];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.pocket_stock_x_mm = stock_x;
    world.cam_2d.pocket_stock_y_mm = stock_y;
    world.cam_2d.pocket_enclosed_w_mm = enc_w;
    world.cam_2d.pocket_enclosed_h_mm = enc_h;
    world.cam_2d.pocket_boss_w_mm = boss_w;
    world.cam_2d.pocket_boss_h_mm = boss_h;
    world.cam_2d.pocket_tool_r_mm = 0.5 * tool_d;
    world.cam_2d.pocket_depth_mm = depth;
    Ok(())
}

/// Verifies enclosed pocket enters with descending helical `Ramp` arcs inside the pocket bounds.
/// Exposed publicly for negative unit testing.
pub fn verify_enclosed_pocket_helical_entry(
    tp: &GeneratedToolpath,
    half_w: f64,
    half_h: f64,
    tool_r: f64,
) -> Result<(), StepError> {
    let mut helical_ramps = 0usize;
    let lim_x = half_w - tool_r + 0.15;
    let lim_y = half_h - tool_r + 0.15;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            role: MotionRole::Ramp,
            ..
        } = seg.motion
            && seg.end_wcs.z < seg.start_wcs.z - 1e-4
        {
            helical_ramps += 1;
        }
        let is_in_cut = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut | MotionRole::Ramp,
                ..
            } | SegmentMotion3D::Arc {
                role: MotionRole::Cut | MotionRole::FinishCut | MotionRole::Ramp,
                ..
            }
        );
        if is_in_cut {
            for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                if pt.x.abs() > lim_x || pt.y.abs() > lim_y {
                    return Err(StepError::Assertion(format!(
                        "enclosed pocket cut ({:.2}, {:.2}) exceeded pocket wall clearance ±({lim_x:.2}, {lim_y:.2})",
                        pt.x, pt.y
                    )));
                }
            }
        }
    }
    if helical_ramps == 0 {
        return Err(StepError::Assertion(
            "enclosed pocket toolpath contained zero descending helical Ramp arcs".to_string(),
        ));
    }
    if !tp.warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "enclosed pocket helical entry emitted unexpected warnings: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

fn then_enclosed_pocket_uses_helical_entry(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_enclosed_pocket_helical_entry(
        &tp,
        0.5 * st.pocket_enclosed_w_mm,
        0.5 * st.pocket_enclosed_h_mm,
        st.pocket_tool_r_mm,
    )
}

fn then_outside_boss_pocket_uses_open_air_entry_and_spares_boss(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 1)?;
    let stock_hx = 0.5 * st.pocket_stock_x_mm;
    let stock_hy = 0.5 * st.pocket_stock_y_mm;
    let boss_hx = 0.5 * st.pocket_boss_w_mm;
    let boss_hy = 0.5 * st.pocket_boss_h_mm;
    let tool_r = st.pocket_tool_r_mm;

    let mut first_plunge_xy: Option<DVec2> = None;
    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if first_plunge_xy.is_none()
            && matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Plunge,
                    ..
                }
            )
            && seg.end_wcs.z < -0.5
        {
            first_plunge_xy = Some(DVec2::new(seg.end_wcs.x, seg.end_wcs.y));
        }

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
        if is_cut {
            cut_count += 1;
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let p = seg.sample_point(t);
                // Exact Euclidean distance from cutter center to the raised boss rectangle MUST be >= tool_r!
                let dx = (p.x.abs() - boss_hx).max(0.0);
                let dy = (p.y.abs() - boss_hy).max(0.0);
                let dist_to_boss = dx.hypot(dy);
                if dist_to_boss < tool_r - 0.15 {
                    return Err(StepError::Assertion(format!(
                        "outside-boss clearing gouged raised boss at ({:.2}, {:.2}): distance to boss {dist_to_boss:.3} mm < tool_r {tool_r:.3} mm",
                        p.x, p.y
                    )));
                }
            }
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "outside-boss clearing produced zero cutting segments".to_string(),
        ));
    }
    let plunge = first_plunge_xy.ok_or_else(|| {
        StepError::Assertion(
            "outside-boss clearing did not perform an open-air vertical plunge entry".to_string(),
        )
    })?;
    if plunge.x.abs() < stock_hx - 0.1 && plunge.y.abs() < stock_hy - 0.1 {
        return Err(StepError::Assertion(format!(
            "outside-boss entry plunge at ({:.2}, {:.2}) fell inside raw stock ±({stock_hx:.2}, {stock_hy:.2}) instead of open air",
            plunge.x, plunge.y
        )));
    }
    Ok(())
}

fn given_setup_with_narrow_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_narrow_pocket")?;
    let tool_d = world.rng.f64_step("narrow_tool_d_mm", 6.0, 12.0, 2.0);
    let pocket_w = tool_d * world.rng.f64_range("narrow_ratio", 0.55, 0.85);
    let pocket_h = tool_d * 3.0;

    let tool = make_flat_tool("narrow_flat", 1, tool_d);
    let mut project = ProjectDocument::new("Narrow Pocket Error Project");
    project.ensure_tool_embedded(&tool);

    let mut sk = SketchLayer::new("sk_narrow", "Narrow Slot", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_narrow".to_string(),
        name: "Narrow Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw(0.0, 0.0, pocket_w, pocket_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing narrow pocket region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — Narrow Pocket", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_narrow", "Narrow Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_narrow".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

fn then_narrow_pocket_generation_fails(world: &mut BddWorld) -> Result<(), StepError> {
    let matched = world.cam_2d.last_gen_errors.iter().any(|(_, msg)| {
        let lower = msg.to_ascii_lowercase();
        lower.contains("cannot accommodate cutter")
            || lower.contains("narrow")
            || lower.contains("no collision-free interior offset")
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected PocketTooNarrowForTool error, got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}

fn given_setup_with_wide_inside_out_pocket_small_leaf(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_wide_inside_out_pocket_small_leaf")?;
    // Wide enclosed pocket (`> 5 * tool_d`) whose half-height modulo `stepover` leaves a thin
    // innermost leaf offset ring (`< min_helix_r`), exercising the inside-out helical entry defect
    // where `collect_tree_inside_out` checks only the innermost collapsed leaf ring instead of the
    // full collision-free eroded cavity.
    let tool_d = world.rng.f64_step("io_pkt_tool_d_mm", 4.0, 6.0, 1.0);
    let stepover = tool_d * 0.45;
    let rings = world.rng.u32_range("io_pkt_rings", 4, 6) as f64;
    let finish_step = 0.2;
    let leaf_rem = tool_d * 0.04; // strictly positive, strictly < min_helix_r (0.2 * tool_d)
    let enc_h = 2.0 * (0.5 * tool_d + finish_step + rings * stepover + leaf_rem);
    let enc_w = enc_h + world.rng.f64_step("io_pkt_extra_w_mm", 8.0, 16.0, 2.0);
    let depth = world.rng.f64_step("io_pkt_depth_mm", 4.0, 6.0, 1.0);

    let tool = make_flat_tool("io_pkt_flat", 1, tool_d);
    let mut project = ProjectDocument::new("Inside-Out Wide Pocket Helical Entry Project");
    project.ensure_tool_embedded(&tool);

    let mut sk = SketchLayer::new("sk_io_pkt", "Wide Pocket", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_io_pkt".to_string(),
        name: "Wide Enclosed Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw(0.0, 0.0, enc_w, enc_h)),
    });
    sk.rebuild_regions(None);
    let reg_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("missing wide inside-out pocket region".to_string())
        })?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Inside-Out Pocket",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(enc_w + 20.0),
        depth_y: ParamLength::from_mm(enc_h + 20.0),
        height_z: ParamLength::from_mm(14.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_io_pkt", "Inside-Out Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_io_pkt".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(stepover);
        p.finish_wall_pass = true;
        p.finish_wall_stepover = ParamLength::from_mm(finish_step);
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.pocket_enclosed_w_mm = enc_w;
    world.cam_2d.pocket_enclosed_h_mm = enc_h;
    world.cam_2d.pocket_tool_r_mm = 0.5 * tool_d;
    world.cam_2d.pocket_depth_mm = depth;
    Ok(())
}

// ── File 4: Rectangular Holding Tabs & 2D Rest Machining ─────────────────────────────────────────

fn given_setup_with_outer_contour_rectangular_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_outer_contour_rectangular_tabs")?;
    // Keep `lx > ly` strictly so the longest-edge contour seam sits on `y = ±half_y` near `x = 0`,
    // cleanly separated from manual tab positions (the seam-crossing edge case is tracked separately).
    let lx = world.rng.f64_step("rtabs_lx_mm", 56.0, 72.0, 4.0);
    let ly = world.rng.f64_step("rtabs_ly_mm", 36.0, 48.0, 4.0);
    let lz = world.rng.f64_step("rtabs_lz_mm", 8.0, 14.0, 2.0);
    let tab_count = world.rng.u32_range("rtabs_count", 2, 4);
    let tab_width = world.rng.f64_step("rtabs_width_mm", 5.0, 8.0, 1.0);
    let tab_height = world
        .rng
        .f64_step("rtabs_height_mm", 2.0, (lz * 0.4).min(4.0), 0.5);
    let tool_d = world.rng.f64_step("rtabs_tool_d_mm", 3.0, 5.0, 1.0);

    let step = build_parametric_plate_step("bdd_rtabs.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_rtabs.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load rectangular tabs STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let bottom_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                    if normal.z < -0.99 && origin_mm.z.abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Execution("missing bottom face for rectangular tabs".to_string())
        })?;
    let outer_loop = bottom_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom face missing outer_loop".to_string()))?;
    let loop_bind = doc
        .bind_loop(outer_loop)
        .ok_or_else(|| StepError::Execution("bind outer_loop".to_string()))?;

    let tool = make_flat_tool("rtabs_flat", 1, tool_d);
    let mut project = ProjectDocument::new("Rectangular Holding Tabs Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_rtabs.step", &sha));
    project.ensure_tool_embedded(&tool);

    let xy_margin = tool_d + 4.0;
    let mut setup = Setup::new("setup_1", "Setup 1 — Rect Tabs", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    let resolved = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve rect tabs setup: {e}")))?;
    let part_bottom_z_wcs = resolved.model_aabb_wcs.min.z;

    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let candidate_xy = [
        DVec2::new(-half_x, world.rng.f64_step("rtab_0_y", -4.0, 4.0, 1.0)),
        DVec2::new(half_x, world.rng.f64_step("rtab_1_y", -4.0, 4.0, 1.0)),
        DVec2::new(world.rng.f64_step("rtab_2_x", -14.0, -9.0, 1.0), half_y),
        DVec2::new(world.rng.f64_step("rtab_3_x", 9.0, 14.0, 1.0), -half_y),
    ];

    let sel_items = vec![GeometrySelectionItem::ClosedLoop {
        binding: loop_bind,
        reverse: false,
        side_flip: false,
    }];
    let extracted =
        chip_cam::extract_selection_features_with_sketches(&doc, &[], &resolved, &sel_items)
            .map_err(|e| StepError::Execution(format!("extract rect tabs contour: {e}")))?;
    let contour_poly = extracted
        .features
        .iter()
        .find_map(|f| match f {
            chip_cam::ExtractedFeature25D::Contour { polyline_wcs, .. } => Some(polyline_wcs),
            _ => None,
        })
        .ok_or_else(|| StepError::Execution("missing contour polyline".to_string()))?;
    let perim = contour_poly.perimeter().max(1.0);
    let mut manual_anchors = Vec::with_capacity(tab_count as usize);
    for pt_xy in candidate_xy.into_iter().take(tab_count as usize) {
        let proj = contour_poly
            .project_point(pt_xy)
            .ok_or_else(|| StepError::Execution("project rect tab anchor".to_string()))?;
        let world_pt = resolved.frame.local_to_world_point(DVec3::new(
            proj.point.x,
            proj.point.y,
            part_bottom_z_wcs,
        ));
        manual_anchors.push(ManualTabAnchor {
            contour_index: 0,
            s_norm: (proj.s_mm / perim).clamp(0.0, 1.0),
            world_point_mm: world_pt,
        });
    }

    let mut op = Operation::new(
        "op_rect_tabs",
        "Outer Contour Rect Tabs",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections = sel_items;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm((lz * 0.45).max(2.0));
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.tabs.enabled = true;
        p.tabs.placement = TabPlacementMode::Manual;
        p.tabs.manual_anchors = manual_anchors;
        p.tabs.profile = TabProfileKind::Rectangular;
        p.tabs.width = ParamLength::from_mm(tab_width);
        p.tabs.height = ParamLength::from_mm(tab_height);
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    // Populate shared `holding_tabs` state so canonical `sim.rs` tab bridge assertion works seamlessly!
    world.holding_tabs = Some(HoldingTabsState {
        part_height_mm: lz,
        tab_count,
        tab_width_mm: tab_width,
        tab_height_mm: tab_height,
        ramp_angle_deg: 90.0,
        part_bottom_z_wcs,
        outer_contour_wcs: contour_poly.clone(),
    });
    Ok(())
}

/// Verifies rectangular holding tabs emit vertical lift (`TabRamp`), horizontal bridge at `tab_top_z`,
/// and vertical plunge (`Plunge`) over every generated tab location.
/// Exposed publicly for negative unit testing.
pub fn verify_rectangular_tab_vertical_retracts(
    tp: &GeneratedToolpath,
    expected_tab_count: u32,
    tab_top_z_wcs: f64,
    tool_r: f64,
) -> Result<(), StepError> {
    if tp.tab_markers_wcs.len() != expected_tab_count as usize {
        return Err(StepError::Assertion(format!(
            "expected {expected_tab_count} tab markers, got {}",
            tp.tab_markers_wcs.len()
        )));
    }
    if tp.tab_markers_wcs.iter().any(|m| m.is_triangular) {
        return Err(StepError::Assertion(
            "rectangular tab markers were incorrectly marked triangular".to_string(),
        ));
    }

    // Collect pure vertical lifts (`TabRamp`), flat bridge spans (`TabRamp` at `tab_top_z`), and vertical plunges (`Plunge`)
    let mut lifts: Vec<DVec2> = Vec::new();
    let mut bridges: Vec<DVec2> = Vec::new();
    let mut plunges: Vec<DVec2> = Vec::new();
    for seg in &tp.segments_wcs {
        let xy_len = DVec2::new(
            seg.end_wcs.x - seg.start_wcs.x,
            seg.end_wcs.y - seg.start_wcs.y,
        )
        .length();
        let dz = seg.end_wcs.z - seg.start_wcs.z;
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::TabRamp,
                ..
            } => {
                if xy_len < 1e-4 && dz > 0.1 && (seg.end_wcs.z - tab_top_z_wcs).abs() < 0.08 {
                    lifts.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
                } else if xy_len > 0.2
                    && (seg.start_wcs.z - tab_top_z_wcs).abs() < 0.08
                    && (seg.end_wcs.z - tab_top_z_wcs).abs() < 0.08
                {
                    let mid = seg.sample_point(0.5);
                    bridges.push(DVec2::new(mid.x, mid.y));
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge,
                ..
            } if xy_len < 1e-4 && dz < -0.1 && (seg.start_wcs.z - tab_top_z_wcs).abs() < 0.08 => {
                plunges.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
            }
            _ => {}
        }
    }

    for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
        let c = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
        let max_dist = 0.5 * tab.width_mm + tool_r + 2.5;
        let has_lift = lifts.iter().any(|p| p.distance(c) <= max_dist);
        let has_bridge = bridges.iter().any(|p| p.distance(c) <= tool_r + 2.0);
        let has_plunge = plunges.iter().any(|p| p.distance(c) <= max_dist);
        if !has_lift || !has_bridge || !has_plunge {
            return Err(StepError::Assertion(format!(
                "rectangular tab #{idx} at ({:.2}, {:.2}) missing vertical retract pattern (lift={has_lift}, bridge={has_bridge}, plunge={has_plunge})",
                c.x, c.y
            )));
        }
    }
    Ok(())
}

fn then_toolpath_retracts_vertically_over_rectangular_tabs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .holding_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("holding_tabs".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tp = active_op_toolpath(world, 0)?;
    let tool_id = project.setups[world.active_setup_idx].operations[0]
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rect tab tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("rect tab tool".to_string()))?;
    let tab_top_z = st.part_bottom_z_wcs + st.tab_height_mm;
    verify_rectangular_tab_vertical_retracts(
        &tp,
        st.tab_count,
        tab_top_z,
        0.5 * tool.geometry.cutting_diameter_mm(),
    )
}

fn given_setup_with_2d_rest_machining(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_2d_rest_machining")?;
    let pw = world.rng.f64_step("rest_pw_mm", 44.0, 60.0, 4.0);
    let ph = world.rng.f64_step("rest_ph_mm", 36.0, 52.0, 4.0);
    let d_rough = world.rng.f64_step("rest_d_rough_mm", 10.0, 14.0, 2.0);
    let d_finish = world.rng.f64_step("rest_d_finish_mm", 3.0, 4.0, 0.5);
    let depth = world.rng.f64_step("rest_depth_mm", 4.0, 7.0, 1.0);

    let rough_tool = make_flat_tool("rest_rough", 1, d_rough);
    let finish_tool = make_flat_tool("rest_finish", 2, d_finish);

    let mut project = ProjectDocument::new("2D Rest Machining Project");
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&finish_tool);

    let mut sk = SketchLayer::new("sk_rest", "Sharp-Corner Pocket", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_rest_pkt".to_string(),
        name: "Square-Corner Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw(0.0, 0.0, pw, ph)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing rest pocket region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — 2D Rest", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(pw + 20.0),
        depth_y: ParamLength::from_mm(ph + 20.0),
        height_z: ParamLength::from_mm(14.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op_rough = Operation::new("op_rough", "Rough Pocket", OperationKind::Pocket2D);
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    op_rough
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_rest".to_string(),
            region_id: reg_id.clone(),
        });
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_rough.passes.multiple_depths = false;
    if let StrategyParams::Pocket2D(p) = op_rough.strategy_mut() {
        p.stepover = ParamLength::from_mm(d_rough * 0.45);
    }

    let mut op_rest = Operation::new("op_rest", "Rest Corner Finish", OperationKind::Pocket2D);
    op_rest.tool_id = Some(finish_tool.id.clone());
    op_rest.preset_id = finish_tool.presets.first().map(|p| p.id.clone());
    op_rest
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_rest".to_string(),
            region_id: reg_id,
        });
    op_rest.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rest.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_rest.passes.multiple_depths = false;
    op_rest.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec!["op_rough".to_string()],
        },
        rest_overlap: ParamLength::from_mm(0.3),
        min_rest_thickness: ParamLength::from_mm(0.05),
    };
    if let StrategyParams::Pocket2D(p) = op_rest.strategy_mut() {
        p.stepover = ParamLength::from_mm(d_finish * 0.4);
    }

    setup.operations = vec![op_rough, op_rest];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.rest_pocket_w_mm = pw;
    world.cam_2d.rest_pocket_h_mm = ph;
    world.cam_2d.rest_rough_d_mm = d_rough;
    world.cam_2d.rest_finish_d_mm = d_finish;
    Ok(())
}

/// Verifies 2D rest machining cuts tight corners without cutting inside the cleared central core.
/// Exposed publicly for negative unit testing.
pub fn verify_rest_cuts_restricted_to_corners(
    tp: &GeneratedToolpath,
    pocket_w: f64,
    pocket_h: f64,
    rough_r: f64,
) -> Result<(), StepError> {
    let hx = 0.5 * pocket_w;
    let hy = 0.5 * pocket_h;
    // Central interior core already fully cleared by roughing cutter (inset well inside rough_r)
    let core_hx = (hx - rough_r - 2.0).max(2.0);
    let core_hy = (hy - rough_r - 2.0).max(2.0);

    let corners = [
        DVec2::new(-hx, -hy),
        DVec2::new(hx, -hy),
        DVec2::new(hx, hy),
        DVec2::new(-hx, hy),
    ];
    let mut corner_hit = [false; 4];
    let mut cut_segs = 0usize;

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
        cut_segs += 1;
        for t in [0.0, 0.5, 1.0] {
            let p3 = seg.sample_point(t);
            let p2 = DVec2::new(p3.x, p3.y);
            if p2.x.abs() < core_hx && p2.y.abs() < core_hy {
                return Err(StepError::Assertion(format!(
                    "rest machining cut inside already-cleared central core at ({:.2}, {:.2}) (core ±{core_hx:.2} x ±{core_hy:.2})",
                    p2.x, p2.y
                )));
            }
            for (ci, &corner) in corners.iter().enumerate() {
                if p2.distance(corner) <= rough_r * 1.8 {
                    corner_hit[ci] = true;
                }
            }
        }
    }

    if cut_segs == 0 {
        return Err(StepError::Assertion(
            "2D rest machining produced zero cutting passes".to_string(),
        ));
    }
    if !corner_hit.iter().all(|&h| h) {
        return Err(StepError::Assertion(format!(
            "2D rest machining missed one or more uncut corners: {corner_hit:?}"
        )));
    }
    Ok(())
}

fn then_rest_machining_cuts_only_uncut_corners(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp_rest = active_op_toolpath(world, 1)?;
    verify_rest_cuts_restricted_to_corners(
        &tp_rest,
        st.rest_pocket_w_mm,
        st.rest_pocket_h_mm,
        0.5 * st.rest_rough_d_mm,
    )
}

// ── File 5: Drilling & Helical Bore Milling ──────────────────────────────────────────────────────

fn given_setup_with_peck_and_chipbreak_drilling(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_peck_and_chipbreak_drilling")?;
    let lx = world.rng.f64_step("drill_lx_mm", 64.0, 84.0, 4.0);
    let ly = world.rng.f64_step("drill_ly_mm", 48.0, 64.0, 4.0);
    let lz = world.rng.f64_step("drill_lz_mm", 10.0, 18.0, 2.0);
    let drill_d = world.rng.f64_step("drill_dia_mm", 5.0, 8.0, 1.0);
    let point_angle = *world
        .rng
        .pick("drill_point_angle_deg", &[118.0_f64, 135.0_f64])
        .ok_or_else(|| StepError::Execution("pick drill point angle".to_string()))?;
    let extra = world
        .rng
        .f64_step("drill_breakthrough_extra_mm", 0.5, 1.5, 0.25);
    let peck_q = world.rng.f64_step("drill_peck_q_mm", 2.0, 4.0, 0.5);

    let holes = [
        (0.3 * lx, 0.5 * ly, 0.5 * drill_d),
        (0.7 * lx, 0.5 * ly, 0.5 * drill_d),
    ];
    let step =
        build_parametric_plate_step("bdd_drill.step", [lx, ly, lz], 0.0, &holes, &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_drill.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load drill STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut hole_sels = Vec::new();
    for f in &doc.faces {
        if matches!(f.surface, SurfaceKind::Cylinder { .. })
            && let Some(binding) = doc.bind_face(f.id)
        {
            hole_sels.push(GeometrySelectionItem::CylindricalHole { binding });
        }
    }
    if hole_sels.is_empty() {
        return Err(StepError::Execution(
            "failed to find cylindrical through-holes in drill plate".to_string(),
        ));
    }

    let drill = make_drill_tool("bdd_drill_1", 1, drill_d, point_angle);
    let mut project = ProjectDocument::new("Drilling Cycles & Tip Breakthrough Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_drill.step", &sha));
    project.ensure_tool_embedded(&drill);

    let mut setup = Setup::new("setup_1", "Setup 1 — Drilling", WorkOffsetSlot::G54);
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

    let make_drill_op = |id: &str, name: &str, kind: DrillCycleKind| {
        let mut op = Operation::new(id, name, OperationKind::DrillBore);
        op.tool_id = Some(drill.id.clone());
        op.preset_id = drill.presets.first().map(|p| p.id.clone());
        op.selections = hole_sels.clone();
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        if let StrategyParams::DrillBore(p) = op.strategy_mut() {
            p.mode = HoleMachiningMode::Drill;
            p.cycle_kind = kind;
            p.peck_depth = ParamLength::from_mm(peck_q);
            p.chip_break_retract = ParamLength::from_mm(0.6);
            p.tip_breakthrough = true;
            p.breakthrough_extra = ParamLength::from_mm(extra);
        }
        op
    };

    setup.operations = vec![
        make_drill_op("op_peck", "Deep Peck Drill", DrillCycleKind::DeepPeck),
        make_drill_op("op_chip", "Chip-Breaking Drill", DrillCycleKind::ChipBreak),
    ];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.drill_plate_thick_mm = lz;
    world.cam_2d.drill_dia_mm = drill_d;
    world.cam_2d.drill_point_angle_deg = point_angle;
    world.cam_2d.drill_breakthrough_extra_mm = extra;
    world.cam_2d.drill_peck_depth_mm = peck_q;
    world.cam_2d.drill_hole_count = holes.len();
    Ok(())
}

/// Verifies emitted `ClEvent::DrillCycle` kind, count, peck depth, and exact tip-cone breakthrough Z.
/// Exposed publicly for negative unit testing.
pub fn verify_drill_cycles_and_tip_breakthrough(
    tp: &GeneratedToolpath,
    expected_kind: DrillCycleKind,
    expected_hole_count: usize,
    expected_bottom_z: f64,
    expected_peck_q: f64,
) -> Result<(), StepError> {
    let mut matched = 0usize;
    for ev in &tp.events {
        if let ClEvent::DrillCycle {
            kind,
            bottom_wcs,
            peck_q_mm,
            ..
        } = *ev
        {
            if kind != expected_kind {
                return Err(StepError::Assertion(format!(
                    "expected drill cycle {expected_kind:?}, got {kind:?}"
                )));
            }
            if (bottom_wcs.z - expected_bottom_z).abs() > 0.03 {
                return Err(StepError::Assertion(format!(
                    "drill cycle bottom Z={:.4} mm != expected tip breakthrough Z={expected_bottom_z:.4} mm",
                    bottom_wcs.z
                )));
            }
            if (peck_q_mm - expected_peck_q).abs() > 1e-4 {
                return Err(StepError::Assertion(format!(
                    "drill peck_q_mm={peck_q_mm:.3} != expected {expected_peck_q:.3}"
                )));
            }
            matched += 1;
        }
    }
    if matched != expected_hole_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_hole_count} {expected_kind:?} drill cycles, got {matched}"
        )));
    }
    Ok(())
}

fn then_drilling_emits_cycles_with_tip_breakthrough(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let half_rad = 0.5 * st.drill_point_angle_deg.to_radians();
    let tip_cone = (0.5 * st.drill_dia_mm) / half_rad.tan();
    let expected_z = -(st.drill_plate_thick_mm + tip_cone + st.drill_breakthrough_extra_mm);

    let tp_peck = active_op_toolpath(world, 0)?;
    let tp_chip = active_op_toolpath(world, 1)?;
    verify_drill_cycles_and_tip_breakthrough(
        &tp_peck,
        DrillCycleKind::DeepPeck,
        st.drill_hole_count,
        expected_z,
        st.drill_peck_depth_mm,
    )?;
    verify_drill_cycles_and_tip_breakthrough(
        &tp_chip,
        DrillCycleKind::ChipBreak,
        st.drill_hole_count,
        expected_z,
        st.drill_peck_depth_mm,
    )?;
    Ok(())
}

fn given_setup_with_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_deep_helical_bore")?;
    let tool_d = world.rng.f64_step("bore_tool_d_mm", 4.0, 6.0, 1.0);
    // Keep `hole_d` in `[1.45 * tool_d, 1.75 * tool_d]` so single-core helical bore runs clean Z stages!
    let hole_d = (tool_d * world.rng.f64_range("bore_dia_ratio", 1.48, 1.72) * 2.0).round() * 0.5;
    let lz = world.rng.f64_step("bore_depth_mm", 18.0, 26.0, 2.0);
    let stage_depth = world.rng.f64_step("bore_chip_clear_mm", 5.0, 7.0, 1.0);

    let lx = 50.0;
    let ly = 50.0;
    let step = build_parametric_plate_step(
        "bdd_bore.step",
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx, 0.5 * ly, 0.5 * hole_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_bore.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load bore STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face for bore".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind bore cylinder face".to_string()))?;

    let tool = make_flat_tool("bore_flat", 1, tool_d);
    let base_cut_feed = tool
        .presets
        .first()
        .map_or(800.0, |p| p.cutting_feed_mm_min);
    let base_ramp_feed = tool.presets.first().map_or(400.0, |p| p.ramp_feed_mm_min);

    let mut project = ProjectDocument::new("Deep Helical Bore Milling Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_bore.step", &sha));
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Setup 1 — Helical Bore", WorkOffsetSlot::G54);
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

    let mut op = Operation::new("op_bore", "Deep Helical Bore", OperationKind::DrillBore);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.heights.feed = HeightSpec::new(HeightReference::ModelTop, 2.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_inner_arc_feed_comp = true;
        p.bore_chip_clear_depth = Some(ParamLength::from_mm(stage_depth));
        p.bore_finish_pass = false;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.bore_depth_mm = lz;
    world.cam_2d.bore_hole_d_mm = hole_d;
    world.cam_2d.bore_tool_d_mm = tool_d;
    world.cam_2d.bore_base_cut_feed = base_cut_feed;
    world.cam_2d.bore_base_ramp_feed = base_ramp_feed;
    world.cam_2d.bore_chip_clear_depth_mm = stage_depth;
    world.cam_2d.bore_r_plane_z_wcs = 2.0;
    Ok(())
}

/// Verifies helical bore arc feedrates are scaled by `(orbit_r / (orbit_r + tool_r)).clamp(0.20, 1.0)`.
/// Exposed publicly for negative unit testing.
pub fn verify_helical_bore_inner_arc_feed(
    tp: &GeneratedToolpath,
    hole_d: f64,
    tool_d: f64,
    base_cut_feed: f64,
    base_ramp_feed: f64,
) -> Result<(), StepError> {
    let tool_r = 0.5 * tool_d;
    let orbit_r = 0.5 * (hole_d - tool_d);
    let expected_scale = (orbit_r / (orbit_r + tool_r)).clamp(0.20, 1.0);
    let expected_cut = base_cut_feed * expected_scale;
    let expected_ramp = base_ramp_feed * expected_scale;

    let mut checked_ramp = 0usize;
    let mut checked_cut = 0usize;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            feed_mm_min, role, ..
        } = seg.motion
        {
            match role {
                MotionRole::Ramp => {
                    checked_ramp += 1;
                    if (feed_mm_min - expected_ramp).abs() > 1.0 {
                        return Err(StepError::Assertion(format!(
                            "helical bore ramp feed {feed_mm_min:.2} != compensated {expected_ramp:.2} (base {base_ramp_feed:.2})"
                        )));
                    }
                }
                MotionRole::Cut => {
                    checked_cut += 1;
                    if (feed_mm_min - expected_cut).abs() > 1.0 {
                        return Err(StepError::Assertion(format!(
                            "helical bore cut feed {feed_mm_min:.2} != compensated {expected_cut:.2} (base {base_cut_feed:.2})"
                        )));
                    }
                }
                _ => {}
            }
        }
    }
    if checked_ramp == 0 || checked_cut == 0 {
        return Err(StepError::Assertion(format!(
            "expected helical bore Ramp and Cut arcs, found ramp={checked_ramp}, cut={checked_cut}"
        )));
    }
    Ok(())
}

fn then_helical_bore_compensates_inner_arc_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_helical_bore_inner_arc_feed(
        &tp,
        st.bore_hole_d_mm,
        st.bore_tool_d_mm,
        st.bore_base_cut_feed,
        st.bore_base_ramp_feed,
    )
}

fn then_helical_bore_performs_chip_clear_retracts(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let expected_stages = (st.bore_depth_mm / st.bore_chip_clear_depth_mm).ceil() as usize;
    let expected_retracts = expected_stages.saturating_sub(1);

    let mut chip_clear_retracts = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid)
            && seg.start_wcs.z < -0.5
            && seg.start_wcs.z > -st.bore_depth_mm + 0.5
            && (seg.end_wcs.z - st.bore_r_plane_z_wcs).abs() < 0.25
        {
            chip_clear_retracts += 1;
        }
    }

    if chip_clear_retracts < expected_retracts {
        return Err(StepError::Assertion(format!(
            "expected at least {expected_retracts} intermediate chip-clear retracts to r_plane Z={:.2} mm (depth={:.1}, stage={:.1}), found {chip_clear_retracts}",
            st.bore_r_plane_z_wcs, st.bore_depth_mm, st.bore_chip_clear_depth_mm
        )));
    }
    Ok(())
}

fn given_setup_with_undersized_hole_for_drill_and_bore(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_undersized_hole_for_drill_and_bore")?;
    let hole_d = world.rng.f64_step("small_hole_d_mm", 4.0, 6.0, 1.0);
    let tool_d = hole_d + world.rng.f64_step("oversize_tool_delta_mm", 2.0, 4.0, 1.0);
    let lz = 12.0;

    let step = build_parametric_plate_step(
        "bdd_small_hole.step",
        [50.0, 50.0, lz],
        0.0,
        &[(25.0, 25.0, 0.5 * hole_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_small_hole.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load small hole STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind cylinder face".to_string()))?;

    let big_drill = make_drill_tool("big_drill", 1, tool_d, 118.0);
    let big_endmill = make_flat_tool("big_endmill", 2, tool_d);

    let mut project = ProjectDocument::new("Undersized Hole Error Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_small_hole.step", &sha));
    project.ensure_tool_embedded(&big_drill);
    project.ensure_tool_embedded(&big_endmill);

    let mut setup = Setup::new("setup_1", "Setup 1 — Undersized Hole", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op_drill = Operation::new(
        "op_small_drill",
        "Oversized Drill",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(big_drill.id.clone());
    op_drill.preset_id = big_drill.presets.first().map(|p| p.id.clone());
    op_drill
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: hole_bind.clone(),
        });
    if let StrategyParams::DrillBore(p) = op_drill.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
    }

    let mut op_bore = Operation::new("op_small_bore", "Oversized Bore", OperationKind::DrillBore);
    op_bore.tool_id = Some(big_endmill.id.clone());
    op_bore.preset_id = big_endmill.presets.first().map(|p| p.id.clone());
    op_bore
        .selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    if let StrategyParams::DrillBore(p) = op_bore.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
    }

    setup.operations = vec![op_drill, op_bore];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

fn then_undersized_hole_fails_for_both_ops(world: &mut BddWorld) -> Result<(), StepError> {
    for op_name in ["Oversized Drill", "Oversized Bore"] {
        let matched = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
            let lower = msg.to_ascii_lowercase();
            scope.contains(op_name) && lower.contains("smaller than")
        });
        if !matched {
            return Err(StepError::Assertion(format!(
                "expected HoleSmallerThanTool error for '{op_name}', got: {:?}",
                world.cam_2d.last_gen_errors
            )));
        }
    }
    Ok(())
}

// ── File 6: Helical Thread Milling ───────────────────────────────────────────────────────────────

fn given_setup_with_internal_thread_milling(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_internal_thread_milling")?;
    let &(major_d, pitch, tool_d) = world
        .rng
        .pick(
            "thread_iso_spec",
            &[
                (8.0_f64, 1.25_f64, 4.8_f64),
                (10.0_f64, 1.5_f64, 6.0_f64),
                (12.0_f64, 1.75_f64, 7.2_f64),
            ],
        )
        .ok_or_else(|| StepError::Execution("pick ISO thread spec".to_string()))?;
    let minor_d =
        compute_thread_minor_diameter_mm(ThreadFormKind::InternalHole, major_d, pitch, 60.0);
    let lz = world.rng.f64_step("thread_plate_z_mm", 12.0, 18.0, 2.0);

    let step = build_parametric_plate_step(
        "bdd_thread.step",
        [56.0, 56.0, lz],
        0.0,
        &[(28.0, 28.0, 0.5 * minor_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_thread.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load thread STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing pilot hole cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind pilot hole face".to_string()))?;

    let tm = make_thread_mill_tool("bdd_tm_1", 1, tool_d, pitch, 1);
    let edge_feed = tm.presets.first().map_or(600.0, |p| p.cutting_feed_mm_min);

    let mut project = ProjectDocument::new("Helical Thread Milling Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_thread.step", &sha));
    project.ensure_tool_embedded(&tm);

    let mut setup = Setup::new("setup_1", "Setup 1 — Thread Mill", WorkOffsetSlot::G54);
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

    let mut op = Operation::new(
        "op_thread",
        "Internal Thread Mill",
        OperationKind::ThreadMill,
    );
    op.tool_id = Some(tm.id.clone());
    op.preset_id = tm.presets.first().map(|p| p.id.clone());
    op.selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(lz * 0.75));
    if let StrategyParams::ThreadMill(p) = op.strategy_mut() {
        p.form = ThreadFormKind::InternalHole;
        p.handedness = ThreadHandedness::RightHand;
        p.cut_direction = ThreadCutDirection::Climb;
        p.major_diameter = ParamLength::from_mm(major_d);
        p.pitch = ParamLength::from_mm(pitch);
        p.radial_passes = 2;
        p.spring_passes = 0;
        p.compensate_centerline_feed = true;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.thread_major_d_mm = major_d;
    world.cam_2d.thread_minor_d_mm = minor_d;
    world.cam_2d.thread_pitch_mm = pitch;
    world.cam_2d.thread_tool_d_mm = tool_d;
    world.cam_2d.thread_edge_feed_mm_min = edge_feed;
    Ok(())
}

/// Verifies thread milling has tangential helical LeadIn/LeadOut arcs and CCW rising helix at `pitch`.
/// Exposed publicly for negative unit testing.
pub fn verify_thread_mill_helical_entry_exit_and_pitch(
    tp: &GeneratedToolpath,
    expected_pitch_mm: f64,
) -> Result<(), StepError> {
    let mut lead_in_arcs = 0usize;
    let mut lead_out_arcs = 0usize;
    let mut helical_cut_arcs = 0usize;

    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            dir,
            signed_sweep_rad,
            role,
            ..
        } = seg.motion
        {
            let dz = seg.end_wcs.z - seg.start_wcs.z;
            match role {
                MotionRole::LeadIn if dz > 1e-4 => lead_in_arcs += 1,
                MotionRole::LeadOut if dz > 1e-4 => lead_out_arcs += 1,
                MotionRole::Cut | MotionRole::FinishCut => {
                    if dir != ArcDir::CCW {
                        return Err(StepError::Assertion(format!(
                            "expected CCW (G3) internal climb thread helix, got {dir:?}"
                        )));
                    }
                    let turns = signed_sweep_rad.abs() / std::f64::consts::TAU;
                    if turns > 0.2 {
                        let actual_pitch = dz / turns;
                        if (actual_pitch - expected_pitch_mm).abs() > 0.02 {
                            return Err(StepError::Assertion(format!(
                                "thread helix pitch {actual_pitch:.4} mm/rev != expected {expected_pitch_mm:.4} mm/rev"
                            )));
                        }
                        helical_cut_arcs += 1;
                    }
                }
                _ => {}
            }
        }
    }

    if lead_in_arcs == 0 || lead_out_arcs == 0 || helical_cut_arcs == 0 {
        return Err(StepError::Assertion(format!(
            "missing thread milling helical arcs (lead_in={lead_in_arcs}, lead_out={lead_out_arcs}, cut={helical_cut_arcs})"
        )));
    }
    Ok(())
}

fn then_thread_mill_has_tangential_helical_passes_at_pitch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tp = active_op_toolpath(world, 0)?;
    verify_thread_mill_helical_entry_exit_and_pitch(&tp, world.cam_2d.thread_pitch_mm)
}

fn then_thread_mill_scales_centerline_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let expected_feed = compute_thread_mill_centerline_feed(
        ThreadFormKind::InternalHole,
        st.thread_edge_feed_mm_min,
        st.thread_major_d_mm,
        st.thread_minor_d_mm,
        st.thread_tool_d_mm,
        true,
    );

    let mut cut_arc_count = 0usize;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            feed_mm_min,
            role: MotionRole::Cut | MotionRole::FinishCut,
            ..
        } = seg.motion
        {
            cut_arc_count += 1;
            if (feed_mm_min - expected_feed).abs() > 1.0 {
                return Err(StepError::Assertion(format!(
                    "thread mill cutting feed {feed_mm_min:.2} != centerline-compensated {expected_feed:.2} (edge feed {:.2})",
                    st.thread_edge_feed_mm_min
                )));
            }
            if feed_mm_min >= st.thread_edge_feed_mm_min {
                return Err(StepError::Assertion(format!(
                    "internal thread mill feed {feed_mm_min:.2} was not reduced below edge feed {:.2}",
                    st.thread_edge_feed_mm_min
                )));
            }
        }
    }
    if cut_arc_count == 0 {
        return Err(StepError::Assertion(
            "no cutting arcs found in thread milling toolpath".to_string(),
        ));
    }
    Ok(())
}

fn given_setup_with_invalid_thread_mill_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_invalid_thread_mill_ops")?;
    let major_d = 10.0;
    let target_pitch = 1.5;
    let minor_d =
        compute_thread_minor_diameter_mm(ThreadFormKind::InternalHole, major_d, target_pitch, 60.0);
    let bad_pitch = target_pitch + world.rng.f64_step("tm_pitch_mismatch_mm", 0.25, 0.75, 0.25);
    let oversized_d = minor_d + world.rng.f64_step("tm_oversize_delta_mm", 0.5, 2.0, 0.5);

    let step = build_parametric_plate_step(
        "bdd_bad_tm.step",
        [50.0, 50.0, 14.0],
        0.0,
        &[(25.0, 25.0, 0.5 * minor_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_bad_tm.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load bad tm STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind cylinder face".to_string()))?;

    let multi_mismatch_tm = make_thread_mill_tool("tm_pitch_bad", 1, 6.0, bad_pitch, 4);
    let oversized_tm = make_thread_mill_tool("tm_oversize", 2, oversized_d, target_pitch, 1);

    let mut project = ProjectDocument::new("Invalid Thread Mill Config Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_bad_tm.step", &sha));
    project.ensure_tool_embedded(&multi_mismatch_tm);
    project.ensure_tool_embedded(&oversized_tm);

    let mut setup = Setup::new("setup_1", "Setup 1 — Invalid Thread", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op_pitch = Operation::new(
        "op_tm_pitch_bad",
        "Pitch Mismatch",
        OperationKind::ThreadMill,
    );
    op_pitch.tool_id = Some(multi_mismatch_tm.id.clone());
    op_pitch.preset_id = multi_mismatch_tm.presets.first().map(|p| p.id.clone());
    op_pitch
        .selections
        .push(GeometrySelectionItem::CylindricalHole {
            binding: hole_bind.clone(),
        });
    if let StrategyParams::ThreadMill(p) = op_pitch.strategy_mut() {
        p.major_diameter = ParamLength::from_mm(major_d);
        p.pitch = ParamLength::from_mm(target_pitch);
    }

    let mut op_clear = Operation::new(
        "op_tm_clearance_bad",
        "Insufficient Pilot Clearance",
        OperationKind::ThreadMill,
    );
    op_clear.tool_id = Some(oversized_tm.id.clone());
    op_clear.preset_id = oversized_tm.presets.first().map(|p| p.id.clone());
    op_clear
        .selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });
    if let StrategyParams::ThreadMill(p) = op_clear.strategy_mut() {
        p.major_diameter = ParamLength::from_mm(major_d);
        p.pitch = ParamLength::from_mm(target_pitch);
    }

    setup.operations = vec![op_pitch, op_clear];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

fn then_invalid_thread_mill_ops_fail(world: &mut BddWorld) -> Result<(), StepError> {
    let pitch_err = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
        scope.contains("Pitch Mismatch") && msg.to_ascii_lowercase().contains("pitch")
    });
    if !pitch_err {
        return Err(StepError::Assertion(format!(
            "expected multi-form pitch mismatch error for 'Pitch Mismatch', got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    let clear_err = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
        let lower = msg.to_ascii_lowercase();
        scope.contains("Insufficient Pilot Clearance")
            && (lower.contains("too large") || lower.contains("minor"))
    });
    if !clear_err {
        return Err(StepError::Assertion(format!(
            "expected pilot-hole clearance error for 'Insufficient Pilot Clearance', got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}

// ── File 7: Edge Chamfering & Curve Trace Engraving ──────────────────────────────────────────────

fn given_setup_with_stepped_edge_chamfer(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_stepped_edge_chamfer")?;
    let base_x = world.rng.f64_step("chamf_base_x_mm", 64.0, 80.0, 4.0);
    let base_y = world.rng.f64_step("chamf_base_y_mm", 52.0, 68.0, 4.0);
    let base_h = world.rng.f64_step("chamf_base_h_mm", 6.0, 10.0, 2.0);
    let margin = world.rng.f64_step("chamf_margin_mm", 10.0, 14.0, 2.0);
    let boss_h = world.rng.f64_step("chamf_boss_h_mm", 6.0, 10.0, 1.0);
    let chamfer_w = world.rng.f64_step("chamf_width_mm", 0.6, 1.4, 0.2);
    let tip_offset = world.rng.f64_step("chamf_tip_offset_mm", 0.4, 1.0, 0.2);
    let tip_dia = world.rng.f64_step("chamf_tip_dia_mm", 0.2, 0.8, 0.2);
    let included_deg = 90.0;

    let step = build_stepped_boss_step(base_x, base_y, base_h, margin, boss_h)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_stepped_boss.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load stepped boss STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let top_z_world = base_h + boss_h;
    let boss_top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && (origin_mm.z - top_z_world).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing raised boss top planar face".to_string()))?;
    let boss_bind = doc
        .bind_face(boss_top_face.id)
        .ok_or_else(|| StepError::Execution("bind boss top face".to_string()))?;

    let chamfer_mill = make_chamfer_vbit("chamf_tool", 1, 10.0, tip_dia, included_deg);
    let mut project = ProjectDocument::new("Stepped Edge Chamfering Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_stepped_boss.step", &sha));
    project.ensure_tool_embedded(&chamfer_mill);

    let mut setup = Setup::new("setup_1", "Setup 1 — Edge Chamfer", WorkOffsetSlot::G54);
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
        sheet_thickness_z: ParamLength::from_mm(top_z_world),
        round_increment_mm: None,
    };

    let mut op = Operation::new(
        "op_chamfer",
        "Boss Top Edge Chamfer",
        OperationKind::ChamferTrace,
    );
    op.tool_id = Some(chamfer_mill.id.clone());
    op.preset_id = chamfer_mill.presets.first().map(|p| p.id.clone());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding: boss_bind });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -boss_h);
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.chamfer_source = ChamferSourceMode::SharpEdge {
            width: ParamLength::from_mm(chamfer_w),
        };
        p.tip_offset = ParamLength::from_mm(tip_offset);
        p.check_adjacent_walls = true;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.chamfer_width_mm = chamfer_w;
    world.cam_2d.chamfer_tip_offset_mm = tip_offset;
    world.cam_2d.chamfer_tip_dia_mm = tip_dia;
    world.cam_2d.chamfer_included_deg = included_deg;
    world.cam_2d.chamfer_upper_z_wcs = 0.0;
    world.cam_2d.chamfer_lower_floor_z_wcs = -boss_h;
    world.cam_2d.chamfer_boss_half_x_mm = 0.5 * base_x - margin;
    world.cam_2d.chamfer_boss_half_y_mm = 0.5 * base_y - margin;
    Ok(())
}

/// Expected geometry & kinematics parameters for edge chamfering verification.
#[derive(Debug, Clone, Copy)]
pub struct EdgeChamferExpectation {
    pub upper_z_wcs: f64,
    pub lower_floor_z_wcs: f64,
    pub chamfer_w: f64,
    pub tip_offset: f64,
    pub tip_dia: f64,
    pub included_deg: f64,
    pub boss_half_x: f64,
    pub boss_half_y: f64,
}

/// Verifies edge chamfer tip Z and radial offset are exact and strictly above `lower_floor_z_wcs`.
/// Exposed publicly for negative unit testing.
pub fn verify_edge_chamfer_kinematics_and_floor_clearance(
    tp: &GeneratedToolpath,
    exp: &EdgeChamferExpectation,
) -> Result<(), StepError> {
    let theta = 0.5 * exp.included_deg.to_radians();
    let expected_tip_z = exp.upper_z_wcs - (exp.chamfer_w / theta.tan() + exp.tip_offset);
    let expected_rad_off = 0.5 * exp.tip_dia + exp.tip_offset * theta.tan();
    let expected_hx = exp.boss_half_x + expected_rad_off;
    let expected_hy = exp.boss_half_y + expected_rad_off;

    let mut cut_count = 0usize;
    let mut max_abs_x = 0.0_f64;
    let mut max_abs_y = 0.0_f64;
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
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            if (pt.z - expected_tip_z).abs() > 0.03 {
                return Err(StepError::Assertion(format!(
                    "chamfer cut Z={:.4} mm != expected tip Z={expected_tip_z:.4} mm",
                    pt.z
                )));
            }
            if pt.z <= exp.lower_floor_z_wcs + 0.05 {
                return Err(StepError::Assertion(format!(
                    "chamfer cut Z={:.4} mm collided with or failed to clear lower floor Z={:.4} mm",
                    pt.z, exp.lower_floor_z_wcs
                )));
            }
            max_abs_x = max_abs_x.max(pt.x.abs());
            max_abs_y = max_abs_y.max(pt.y.abs());
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "edge chamfer produced zero cutting segments".to_string(),
        ));
    }
    if (max_abs_x - expected_hx).abs() > 0.15 || (max_abs_y - expected_hy).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "chamfer radial offset bounds ({max_abs_x:.3}, {max_abs_y:.3}) != expected ({expected_hx:.3}, {expected_hy:.3})"
        )));
    }
    Ok(())
}

fn then_edge_chamfer_clear_of_adjacent_floor(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_edge_chamfer_kinematics_and_floor_clearance(
        &tp,
        &EdgeChamferExpectation {
            upper_z_wcs: st.chamfer_upper_z_wcs,
            lower_floor_z_wcs: st.chamfer_lower_floor_z_wcs,
            chamfer_w: st.chamfer_width_mm,
            tip_offset: st.chamfer_tip_offset_mm,
            tip_dia: st.chamfer_tip_dia_mm,
            included_deg: st.chamfer_included_deg,
            boss_half_x: st.chamfer_boss_half_x_mm,
            boss_half_y: st.chamfer_boss_half_y_mm,
        },
    )
}

fn given_setup_with_curve_trace_engraving(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_curve_trace_engraving")?;
    let span = world.rng.f64_step("trace_span_mm", 20.0, 36.0, 4.0);
    let depth = world.rng.f64_step("trace_depth_mm", 0.3, 1.2, 0.15);
    let gap = world.rng.f64_step("trace_gap_mm", 8.0, 14.0, 2.0);

    // Two disconnected open single-line strokes (a V-chevron and an open horizontal bar)
    let stroke_a = open_polyline(&[
        DVec2::new(-0.5 * span, -0.5 * gap),
        DVec2::new(0.0, 0.5 * gap),
        DVec2::new(0.5 * span, -0.5 * gap),
    ]);
    let stroke_b = open_polyline(&[
        DVec2::new(-0.4 * span, -gap - 4.0),
        DVec2::new(0.4 * span, -gap - 4.0),
    ]);

    let engraver = make_chamfer_vbit("trace_vbit", 1, 6.0, 0.2, 60.0);
    let mut project = ProjectDocument::new("Curve Trace Engraving Project");
    project.ensure_tool_embedded(&engraver);

    let mut sk = SketchLayer::new("sk_trace", "Single-Line Strokes", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "stroke_a".to_string(),
        name: "Stroke A".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(stroke_a.clone()),
    });
    sk.entities.push(SketchEntityEntry {
        id: "stroke_b".to_string(),
        name: "Stroke B".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(stroke_b.clone()),
    });
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — Engraving", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(span + 24.0),
        depth_y: ParamLength::from_mm(gap * 2.0 + 28.0),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_trace", "Curve Trace", OperationKind::ChamferTrace);
    op.tool_id = Some(engraver.id.clone());
    op.preset_id = engraver.presets.first().map(|p| p.id.clone());
    op.selections = vec![
        GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_trace".to_string(),
            entity_id: "stroke_a".to_string(),
            reverse: false,
            side_flip: false,
        },
        GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_trace".to_string(),
            entity_id: "stroke_b".to_string(),
            reverse: false,
            side_flip: false,
        },
    ];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.mode = ChamferTraceMode::CurveTrace;
        p.trace_compensation = ContourCompensation::CenterOff;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.trace_strokes = vec![stroke_a, stroke_b];
    world.cam_2d.trace_depth_mm = depth;
    world.cam_2d.trace_retract_z_wcs = 5.0;
    Ok(())
}

/// Verifies curve trace cutting moves lie on the open stroke centerlines at `-depth` and retract between strokes.
/// Exposed publicly for negative unit testing.
pub fn verify_curve_trace_strokes(
    tp: &GeneratedToolpath,
    strokes: &[ArcPolyline2D],
    depth_mm: f64,
    retract_z_wcs: f64,
) -> Result<(), StepError> {
    let expected_z = -depth_mm;
    let mut stroke_hit = vec![false; strokes.len()];
    let mut cut_count = 0usize;
    let mut retracts_after_cut = 0usize;

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => {
                cut_count += 1;
                for t in [0.0, 0.5, 1.0] {
                    let pt = seg.sample_point(t);
                    if (pt.z - expected_z).abs() > 0.02 {
                        return Err(StepError::Assertion(format!(
                            "curve trace cut Z={:.4} mm != expected {expected_z:.4} mm",
                            pt.z
                        )));
                    }
                    let p2 = DVec2::new(pt.x, pt.y);
                    let mut best_dist = f64::INFINITY;
                    let mut best_idx = None;
                    for (si, st) in strokes.iter().enumerate() {
                        if let Some(proj) = st.project_point(p2)
                            && proj.distance_mm < best_dist
                        {
                            best_dist = proj.distance_mm;
                            best_idx = Some(si);
                        }
                    }
                    if best_dist > 0.05 {
                        return Err(StepError::Assertion(format!(
                            "curve trace cut point ({:.2}, {:.2}) deviated {best_dist:.3} mm from all strokes",
                            p2.x, p2.y
                        )));
                    }
                    if let Some(idx) = best_idx {
                        stroke_hit[idx] = true;
                    }
                }
            }
            SegmentMotion3D::Rapid
                if seg.start_wcs.z <= expected_z + 0.1 && seg.end_wcs.z >= retract_z_wcs - 0.1 =>
            {
                retracts_after_cut += 1;
            }
            _ => {}
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "curve trace engraving produced zero cutting moves".to_string(),
        ));
    }
    if !stroke_hit.iter().all(|&h| h) {
        return Err(StepError::Assertion(format!(
            "curve trace missed one or more strokes: {stroke_hit:?}"
        )));
    }
    if retracts_after_cut < strokes.len() {
        return Err(StepError::Assertion(format!(
            "expected at least {} retracts to Z={retract_z_wcs:.1} mm for {} disconnected strokes, found {retracts_after_cut}",
            strokes.len(),
            strokes.len()
        )));
    }
    Ok(())
}

fn then_curve_trace_follows_open_strokes_at_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_curve_trace_strokes(
        &tp,
        &st.trace_strokes,
        st.trace_depth_mm,
        st.trace_retract_z_wcs,
    )
}

// ── File 8: Two-Stage Flat-Depth V-Carving & V-Inlay Male Plugs ──────────────────────────────────

fn given_setup_with_two_stage_flat_vcarve(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_two_stage_flat_vcarve")?;
    let shape_w = world.rng.f64_step("vc_wide_w_mm", 38.0, 50.0, 4.0);
    let shape_h = world.rng.f64_step("vc_wide_h_mm", 28.0, 38.0, 2.0);
    let flat_depth = world.rng.f64_step("vc_flat_depth_mm", 2.0, 3.5, 0.5);
    let angle_deg = *world
        .rng
        .pick("vc_two_stage_angle", &[60.0_f64, 90.0_f64])
        .ok_or_else(|| StepError::Execution("pick V-bit angle".to_string()))?;
    let clear_d = world.rng.f64_step("vc_clear_d_mm", 3.0, 4.0, 0.5);

    let contour = rect_ccw(0.0, 0.0, shape_w, shape_h);
    let vbit = make_chamfer_vbit("vc_vbit", 2, 12.7, 0.1, angle_deg);
    let clear_mill = make_flat_tool("vc_clear_flat", 1, clear_d);

    let mut project = ProjectDocument::new("Two-Stage Flat-Depth V-Carve Project");
    project.ensure_tool_embedded(&clear_mill);
    project.ensure_tool_embedded(&vbit);

    let mut sk = SketchLayer::new("sk_vc_wide", "Wide Plaque Shape", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_wide".to_string(),
        name: "Wide Shape".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(contour.clone()),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing wide V-Carve region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Two-Stage V-Carve",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(shape_w + 20.0),
        depth_y: ParamLength::from_mm(shape_h + 20.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_vcarve_2stage", "Flat V-Carve", OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    op.preset_id = vbit.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_vc_wide".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(flat_depth + 2.0));
    op.passes.multiple_depths = false;
    if let StrategyParams::VCarve(p) = op.strategy_mut() {
        p.flat_depth = Some(ParamLength::from_mm(flat_depth));
        p.clearing_tool_id = Some(clear_mill.id.clone());
        p.clearing_preset_id = clear_mill.presets.first().map(|pr| pr.id.clone());
        p.clearing_strategy = VCarveClearingKind::ContourParallel;
        p.clearing_radial_allowance = ParamLength::from_mm(0.1);
        p.inlay_mode = VCarveInlayMode::Disabled;
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.vcarve_flat_depth_mm = flat_depth;
    world.cam_2d.vcarve_angle_deg = angle_deg;
    world.cam_2d.vcarve_tip_dia_mm = 0.1;
    world.cam_2d.vcarve_clear_tool_id = clear_mill.id.0;
    world.cam_2d.vcarve_clear_tool_r_mm = 0.5 * clear_d;
    world.cam_2d.vcarve_shape_half_w_mm = 0.5 * shape_w;
    world.cam_2d.vcarve_shape_half_h_mm = 0.5 * shape_h;
    world.cam_2d.vcarve_contour_wcs = Some(contour);
    Ok(())
}

fn then_vcarve_clearing_endmill_clears_interior_inset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let stage1 = tp.clearing_stage.as_ref().ok_or_else(|| {
        StepError::Assertion(
            "two-stage V-Carve did not generate Stage 1 clearing_stage".to_string(),
        )
    })?;
    if stage1.tool_id.0 != st.vcarve_clear_tool_id {
        return Err(StepError::Assertion(format!(
            "Stage 1 clearing tool_id '{}' != expected '{}'",
            stage1.tool_id.0, st.vcarve_clear_tool_id
        )));
    }

    let tan_theta = (0.5 * st.vcarve_angle_deg).to_radians().tan();
    let bevel_r = st.vcarve_flat_depth_mm * tan_theta + 0.5 * st.vcarve_tip_dia_mm;
    let max_x = st.vcarve_shape_half_w_mm - bevel_r - st.vcarve_clear_tool_r_mm + 0.25;
    let max_y = st.vcarve_shape_half_h_mm - bevel_r - st.vcarve_clear_tool_r_mm + 0.25;

    let (aabb, min_z) = cutting_xy_aabb(&stage1.toolpath).ok_or_else(|| {
        StepError::Assertion("Stage 1 clearing endmill produced zero cutting passes".to_string())
    })?;
    if (min_z - (-st.vcarve_flat_depth_mm)).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "Stage 1 flat clearing Z={min_z:.3} mm != expected -{:.3} mm",
            st.vcarve_flat_depth_mm
        )));
    }
    if aabb.min.x < -max_x || aabb.max.x > max_x || aabb.min.y < -max_y || aabb.max.y > max_y {
        return Err(StepError::Assertion(format!(
            "Stage 1 clearing cuts [{:.2}..{:.2}] x [{:.2}..{:.2}] encroached on V-bit bevel walls (±{max_x:.2}, ±{max_y:.2})",
            aabb.min.x, aabb.max.x, aabb.min.y, aabb.max.y
        )));
    }
    Ok(())
}

fn then_vcarve_vbit_finishes_bevels_inside_outline(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let tan_theta = (0.5 * st.vcarve_angle_deg).to_radians().tan();
    let r_tip = 0.5 * st.vcarve_tip_dia_mm;

    let mut cut_count = 0usize;
    let mut min_z = f64::INFINITY;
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
        for t in [0.0, 0.5, 1.0] {
            let p = seg.sample_point(t);
            min_z = min_z.min(p.z);
            if p.z < -st.vcarve_flat_depth_mm - 0.05 {
                return Err(StepError::Assertion(format!(
                    "Stage 2 V-bit cut Z={:.3} mm exceeded flat depth -{:.3} mm",
                    p.z, st.vcarve_flat_depth_mm
                )));
            }
            let depth = (-p.z).max(0.0);
            let groove_r = r_tip + depth * tan_theta;
            if p.x.abs() + groove_r > st.vcarve_shape_half_w_mm + 0.25
                || p.y.abs() + groove_r > st.vcarve_shape_half_h_mm + 0.25
            {
                return Err(StepError::Assertion(format!(
                    "Stage 2 V-bit groove at ({:.2}, {:.2}, z={:.2}, r={groove_r:.2}) extended outside outline ±({:.2}, {:.2})",
                    p.x, p.y, p.z, st.vcarve_shape_half_w_mm, st.vcarve_shape_half_h_mm
                )));
            }
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "Stage 2 V-bit produced zero finishing passes".to_string(),
        ));
    }
    if (min_z - (-st.vcarve_flat_depth_mm)).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "Stage 2 V-bit min Z={min_z:.3} mm did not reach flat depth -{:.3} mm",
            st.vcarve_flat_depth_mm
        )));
    }
    Ok(())
}

fn given_setup_with_vcarve_male_plug_inlay(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_setup_with_vcarve_male_plug_inlay")?;
    // Asymmetric L-shape centered around X = 0 (vertical bar on the LEFT `-X`, foot extending `+X` on bottom)
    // so horizontal X-mirroring moves the vertical bar to the RIGHT (`+X`)!
    let w = world.rng.f64_step("inlay_w_mm", 28.0, 36.0, 4.0);
    let h = world.rng.f64_step("inlay_h_mm", 28.0, 36.0, 4.0);
    let arm = world.rng.f64_step("inlay_arm_mm", 10.0, 14.0, 2.0);
    let start_depth = world.rng.f64_step("inlay_start_depth_mm", 2.0, 3.0, 0.5);
    let glue_gap = world.rng.f64_step("inlay_glue_gap_mm", 1.0, 2.0, 0.5);
    let border_margin = world.rng.f64_step("inlay_border_mm", 3.0, 5.0, 1.0);
    let angle_deg = 60.0;
    let tip_dia = 0.0;

    let hx = 0.5 * w;
    let hy = 0.5 * h;
    let l_shape = closed_polygon_polyline(&[
        DVec2::new(-hx, -hy),
        DVec2::new(hx, -hy),
        DVec2::new(hx, -hy + arm),
        DVec2::new(-hx + arm, -hy + arm),
        DVec2::new(-hx + arm, hy),
        DVec2::new(-hx, hy),
    ]);
    let artwork_aabb = l_shape.exact_aabb();

    // Unmirrored top-left arm center is `(-hx + 0.5*arm, +hy - 0.5*arm)`.
    // After X-mirroring about center X = 0, the raised plug island's upper arm is at `(+hx - 0.5*arm, +hy - 0.5*arm)`!
    let mirrored_solid_probe = DVec2::new(hx - 0.5 * arm, hy - 0.5 * arm);
    let unmirrored_only_probe = DVec2::new(-hx + 0.5 * arm, hy - 0.5 * arm);

    let vbit = make_chamfer_vbit("inlay_vbit", 1, 12.7, tip_dia, angle_deg);
    let mut project = ProjectDocument::new("V-Inlay Male Plug Project");
    project.ensure_tool_embedded(&vbit);

    let mut sk = SketchLayer::new("sk_inlay", "Asymmetric Inlay Artwork", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_l_shape".to_string(),
        name: "Asymmetric L".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(l_shape),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing inlay sketch region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — V-Inlay Male Plug",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(w + 30.0),
        depth_y: ParamLength::from_mm(h + 30.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_inlay_plug", "V-Inlay Male Plug", OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    op.preset_id = vbit.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_inlay".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(start_depth + glue_gap + 2.0));
    op.passes.multiple_depths = false;
    if let StrategyParams::VCarve(p) = op.strategy_mut() {
        p.flat_depth = None;
        p.clearing_tool_id = None;
        p.inlay_mode = VCarveInlayMode::MalePlug {
            start_depth: ParamLength::from_mm(start_depth),
            glue_gap_bottom: ParamLength::from_mm(glue_gap),
            border_margin: ParamLength::from_mm(border_margin),
            auto_mirror_x: true,
        };
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.inlay_start_depth_mm = start_depth;
    world.cam_2d.inlay_glue_gap_mm = glue_gap;
    world.cam_2d.inlay_border_margin_mm = border_margin;
    world.cam_2d.inlay_angle_deg = angle_deg;
    world.cam_2d.inlay_tip_dia_mm = tip_dia;
    world.cam_2d.inlay_artwork_aabb = Some(artwork_aabb);
    world.cam_2d.inlay_mirrored_solid_probe = mirrored_solid_probe;
    world.cam_2d.inlay_unmirrored_only_probe = unmirrored_only_probe;
    Ok(())
}

fn then_inlay_plug_carves_bordered_pocket_to_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let art = st
        .inlay_artwork_aabb
        .ok_or_else(|| StepError::MissingState("inlay_artwork_aabb".to_string()))?;
    let expected_depth = st.inlay_start_depth_mm + st.inlay_glue_gap_mm;

    let (aabb, min_z) = cutting_xy_aabb(&tp)
        .ok_or_else(|| StepError::Assertion("V-Inlay male plug produced zero cuts".to_string()))?;
    if (min_z - (-expected_depth)).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug depth Z={min_z:.3} mm != expected combined -(start_depth+glue_gap) = -{expected_depth:.3} mm"
        )));
    }
    // Bordered pocket must extend outward strictly past the raw artwork XY AABB!
    if aabb.min.x >= art.min.x - 0.5
        || aabb.max.x <= art.max.x + 0.5
        || aabb.min.y >= art.min.y - 0.5
        || aabb.max.y <= art.max.y + 0.5
    {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug XY bounds [{:.2}..{:.2}] x [{:.2}..{:.2}] did not form a bordered pocket outside artwork [{:.2}..{:.2}] x [{:.2}..{:.2}]",
            aabb.min.x,
            aabb.max.x,
            aabb.min.y,
            aabb.max.y,
            art.min.x,
            art.max.x,
            art.min.y,
            art.max.y
        )));
    }
    Ok(())
}

/// Verifies V-Inlay male plug preserves the X-mirrored raised plateau while carving the unmirrored side.
/// Exposed publicly for negative unit testing.
pub fn verify_inlay_mirrored_plug_preservation(
    tp: &GeneratedToolpath,
    mirrored_solid_probe: DVec2,
    unmirrored_only_probe: DVec2,
    angle_deg: f64,
    tip_dia_mm: f64,
) -> Result<(), StepError> {
    let tan_theta = (0.5 * angle_deg).to_radians().tan();
    let r_tip = 0.5 * tip_dia_mm;

    let mut carved_unmirrored_side = false;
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
        for i in 0..=4 {
            let p3 = seg.sample_point(f64::from(i) / 4.0);
            let p2 = DVec2::new(p3.x, p3.y);
            let depth = (-p3.z).max(0.0);
            let groove_r = r_tip + depth * tan_theta;

            // Mirrored plateau center MUST remain completely untouched by V-bit cuts!
            if p2.distance(mirrored_solid_probe) < (groove_r - 0.1).max(0.5) {
                return Err(StepError::Assertion(format!(
                    "V-Inlay cut at ({:.2}, {:.2}, z={:.2}, r={groove_r:.2}) gouged the mirrored plug plateau probe ({:.2}, {:.2})",
                    p2.x, p2.y, p3.z, mirrored_solid_probe.x, mirrored_solid_probe.y
                )));
            }
            // Unmirrored-only side MUST be carved down into the bordered pocket!
            if p2.distance(unmirrored_only_probe) <= groove_r + 0.6 && depth > 1.0 {
                carved_unmirrored_side = true;
            }
        }
    }

    if !carved_unmirrored_side {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug did not carve the unmirrored-only probe ({:.2}, {:.2}) — artwork may not have been horizontally mirrored",
            unmirrored_only_probe.x, unmirrored_only_probe.y
        )));
    }
    Ok(())
}

fn then_inlay_plug_matches_mirrored_eroded_outline(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_inlay_mirrored_plug_preservation(
        &tp,
        st.inlay_mirrored_solid_probe,
        st.inlay_unmirrored_only_probe,
        st.inlay_angle_deg,
        st.inlay_tip_dia_mm,
    )
}

// ── Unit & Negative Assertion Tests (Rule 4) ─────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chip_cam::{DrillCycleSpec, TabMarker3D, ToolpathBuilder, XyArcMove};
    use chip_project::{ProjectValidationReport, ValidationDiagnostic};

    use super::*;

    #[test]
    fn negative_feeds_and_speeds_and_thinning_assertions_reject_wrong_values() {
        let mut preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "t",
            name: "T",
            material: "Al",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 3.0,
            default_stepover_mm: 1.0,
            coolant_override: None,
        });
        preset.spindle_rpm += 500.0; // Corrupt RPM!
        assert!(matches!(
            verify_coupled_feeds_and_speeds(&preset, 6.0, 3, 180.0, 0.03),
            Err(StepError::Assertion(_))
        ));

        let bad_hint = Some(ChipThinningHint {
            thickness_ratio: 0.99,
            actual_hex_mm: 0.03,
            compensated_feed_mm_min: 500.0,
        });
        assert!(matches!(
            verify_radial_chip_thinning_hint(bad_hint, 6.0, 1.0, 0.03, 900.0),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_invalid_cutter_diagnostics_and_fusion_traversal_reject_missing_errors() {
        let empty_rep = ProjectValidationReport {
            diagnostics: vec![ValidationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                scope: "tool".to_string(),
                message: "only a warning".to_string(),
            }],
        };
        assert!(matches!(
            verify_invalid_cutter_diagnostics(&empty_rep, &["Bad Cutter".to_string()]),
            Err(StepError::Assertion(_))
        ));

        let ok_fusion = Ok(FusionImportReport {
            library: chip_tools::ToolLibrary {
                schema_version: 1,
                name: "x".to_string(),
                tools: Vec::new(),
            },
            imported_tool_count: 0,
            imported_preset_count: 0,
            warnings: Vec::new(),
        });
        assert!(matches!(
            verify_fusion_traversal_rejected(&ok_fusion),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_facing_pocket_rest_and_rect_tabs_reject_defective_toolpaths() {
        // 1. Facing exceeding allowed boundary must fail
        let mut b = ToolpathBuilder::new("bad_face");
        b.rapid_to(DVec3::new(-40.0, 0.0, 5.0));
        b.linear_to(DVec3::new(-40.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(40.0, 0.0, -2.0), 900.0, MotionRole::Cut);
        let tp_face = b.finish();
        assert!(matches!(
            verify_facing_bounds_and_z(&tp_face, 20.0, 20.0, -2.0, "test"),
            Err(StepError::Assertion(_))
        ));

        // 2. Enclosed pocket without helical ramp must fail
        assert!(matches!(
            verify_enclosed_pocket_helical_entry(&tp_face, 50.0, 50.0, 3.0),
            Err(StepError::Assertion(_))
        ));

        // 3. Rest machining cutting through center (0, 0) must fail
        assert!(matches!(
            verify_rest_cuts_restricted_to_corners(&tp_face, 50.0, 40.0, 6.0),
            Err(StepError::Assertion(_))
        ));

        // 4. Rectangular tabs missing vertical lift must fail
        let mut bt = ToolpathBuilder::new("bad_rtabs");
        bt.rapid_to(DVec3::new(-10.0, -20.0, 5.0));
        bt.linear_to(DVec3::new(-10.0, -20.0, -8.0), 300.0, MotionRole::Plunge);
        bt.linear_to(DVec3::new(10.0, -20.0, -8.0), 800.0, MotionRole::Cut);
        bt.tab_markers_wcs.push(TabMarker3D {
            center_wcs: DVec3::new(0.0, -20.0, -8.0),
            tangent_xy: DVec2::new(1.0, 0.0),
            width_mm: 6.0,
            height_mm: 2.0,
            is_triangular: false,
            contour_index: 0,
            s_norm: 0.5,
        });
        let tp_rtabs = bt.finish();
        assert!(matches!(
            verify_rectangular_tab_vertical_retracts(&tp_rtabs, 1, -6.0, 2.0),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_drill_bore_thread_chamfer_trace_and_inlay_reject_defective_toolpaths() {
        // 1. Drill cycle with wrong Z depth (missing tip breakthrough) must fail
        let mut bd = ToolpathBuilder::new("bad_drill");
        bd.emit_drill_cycle(DrillCycleSpec {
            kind: DrillCycleKind::DeepPeck,
            bottom_wcs: DVec3::new(0.0, 0.0, -10.0),
            r_plane_z_wcs: 2.0,
            clear_z_wcs: 5.0,
            peck_q_mm: 3.0,
            decreasing_factor: None,
            min_peck_mm: 0.5,
            chip_break_retract_mm: 0.5,
            dwell_sec: 0.0,
            feed_mm_min: 200.0,
        });
        assert!(matches!(
            verify_drill_cycles_and_tip_breakthrough(
                &bd.finish(),
                DrillCycleKind::DeepPeck,
                1,
                -12.5,
                3.0
            ),
            Err(StepError::Assertion(_))
        ));

        // 2. Helical bore using uncompensated full feedrate must fail
        let mut bb = ToolpathBuilder::new("bad_bore");
        bb.rapid_to(DVec3::new(2.0, 0.0, 2.0));
        bb.arc_xy_to(XyArcMove {
            end_wcs: DVec3::new(-2.0, 0.0, 0.0),
            center_xy: DVec2::ZERO,
            radius_mm: 2.0,
            ccw: true,
            turns: 0,
            feed_mm_min: 500.0, // uncompensated!
            role: MotionRole::Ramp,
        });
        bb.arc_xy_to(XyArcMove {
            end_wcs: DVec3::new(2.0, 0.0, 0.0),
            center_xy: DVec2::ZERO,
            radius_mm: 2.0,
            ccw: true,
            turns: 0,
            feed_mm_min: 1000.0, // uncompensated!
            role: MotionRole::Cut,
        });
        assert!(matches!(
            verify_helical_bore_inner_arc_feed(&bb.finish(), 10.0, 6.0, 1000.0, 500.0),
            Err(StepError::Assertion(_))
        ));

        // 3. Thread mill with wrong pitch must fail
        let mut btm = ToolpathBuilder::new("bad_tm");
        btm.rapid_to(DVec3::new(2.0, 0.0, -10.0));
        btm.arc_xy_to(XyArcMove {
            end_wcs: DVec3::new(2.0, 0.0, -7.0), // 3.0 mm/rev instead of 1.5 mm/rev!
            center_xy: DVec2::ZERO,
            radius_mm: 2.0,
            ccw: true,
            turns: 1,
            feed_mm_min: 300.0,
            role: MotionRole::FinishCut,
        });
        assert!(matches!(
            verify_thread_mill_helical_entry_exit_and_pitch(&btm.finish(), 1.5),
            Err(StepError::Assertion(_))
        ));

        // 4. Edge chamfer crashing below lower floor Z must fail
        let mut bc = ToolpathBuilder::new("bad_chamfer");
        bc.rapid_to(DVec3::new(-15.0, -15.0, 5.0));
        bc.linear_to(DVec3::new(-15.0, -15.0, -8.5), 300.0, MotionRole::Plunge);
        bc.linear_to(DVec3::new(15.0, -15.0, -8.5), 600.0, MotionRole::Cut);
        assert!(matches!(
            verify_edge_chamfer_kinematics_and_floor_clearance(
                &bc.finish(),
                &EdgeChamferExpectation {
                    upper_z_wcs: 0.0,
                    lower_floor_z_wcs: -8.0,
                    chamfer_w: 1.0,
                    tip_offset: 0.5,
                    tip_dia: 0.2,
                    included_deg: 90.0,
                    boss_half_x: 14.4,
                    boss_half_y: 14.4,
                },
            ),
            Err(StepError::Assertion(_))
        ));

        // 5. Curve trace off-stroke must fail
        let stroke = open_polyline(&[DVec2::new(-10.0, 0.0), DVec2::new(10.0, 0.0)]);
        let mut btr = ToolpathBuilder::new("bad_trace");
        btr.rapid_to(DVec3::new(-10.0, 4.0, 5.0));
        btr.linear_to(DVec3::new(-10.0, 4.0, -0.5), 200.0, MotionRole::Plunge);
        btr.linear_to(DVec3::new(10.0, 4.0, -0.5), 500.0, MotionRole::Cut);
        assert!(matches!(
            verify_curve_trace_strokes(&btr.finish(), &[stroke], 0.5, 5.0),
            Err(StepError::Assertion(_))
        ));

        // 6. V-Inlay cutting through the mirrored plateau probe must fail
        let mut bi = ToolpathBuilder::new("bad_inlay");
        bi.rapid_to(DVec3::new(8.0, 8.0, 5.0));
        bi.linear_to(DVec3::new(8.0, 8.0, -3.0), 200.0, MotionRole::Plunge);
        bi.linear_to(DVec3::new(10.0, 10.0, -3.0), 600.0, MotionRole::Cut);
        assert!(matches!(
            verify_inlay_mirrored_plug_preservation(
                &bi.finish(),
                DVec2::new(9.0, 9.0),
                DVec2::new(-9.0, 9.0),
                60.0,
                0.0,
            ),
            Err(StepError::Assertion(_))
        ));
    }
}
