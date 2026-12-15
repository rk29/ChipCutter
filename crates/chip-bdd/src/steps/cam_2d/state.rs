//! Scenario state for Tool Library, Validation, and 2.5D CAM strategies carried on [`crate::world::BddWorld`].

use chip_math::{Aabb2, ArcPolyline2D, DVec2};
use chip_project::ProjectValidationReport;
use chip_tools::{ChipThinningHint, CuttingPreset, FusionImportError, FusionImportReport};

use crate::registry::StepHandler;

/// Scenario state for Tool Library, Validation, and 2.5D CAM strategies carried on [`crate::world::BddWorld`].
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
    pub expected_validation_error: Option<StepHandler>,
    pub expected_validation_warning: Option<StepHandler>,
    pub expected_gen_error: Option<StepHandler>,
    pub expected_import_error: Option<StepHandler>,
    pub expected_reload_check: Option<StepHandler>,
    pub expected_undo_check: Option<StepHandler>,
    pub expected_model_bounds_check: Option<StepHandler>,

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

    // p45-m4: Extended presets, external thread, adaptive V-Carve, narrow-slot reach & rest feed_opt
    pub p45_tslot_preset: Option<(usize, chip_cam::SlotUndercutPreset)>,
    pub p45_keyway_preset: Option<(usize, chip_cam::SlotUndercutPreset)>,
    pub p45_ext_thread_op: Option<(usize, f64, f64, f64, f64)>,
    pub p45_vcarve_adaptive_op: Option<usize>,
    pub p45_narrow_slot_reach: Option<P45NarrowSlotReachState>,
}

/// State for `p45-m4` narrow-slot reach, 2D rest corner slowdown, and staggered fixture plate.
#[derive(Debug, Clone)]
pub struct P45NarrowSlotReachState {
    pub rough_op_idx: usize,
    pub finish_op_idx: Option<usize>,
    pub rough_tool_id: chip_tools::ToolId,
    pub narrow_slot_width_mm: f64,
    pub plate_top_z_wcs: f64,
    pub nominal_finish_feed_mm_min: f64,
    pub reach_result: Option<chip_cam::ReachAnalysisResult>,
}
