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

impl Cam2dState {
    /// Clones pure-data 2.5D CAM state for [`crate::prefix_cache::PrefixSnapshot`], returning
    /// `None` if non-cloneable [`FusionImportError`] results are currently held.
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.fusion_malformed_result.is_some() || self.fusion_traversal_result.is_some() {
            return None;
        }
        Some(Self {
            fs_diameter_mm: self.fs_diameter_mm,
            fs_flutes: self.fs_flutes,
            fs_vc_initial: self.fs_vc_initial,
            fs_fz_initial: self.fs_fz_initial,
            fs_vc_updated: self.fs_vc_updated,
            fs_rpm_updated: self.fs_rpm_updated,
            fs_fz_updated: self.fs_fz_updated,
            fs_vf_updated: self.fs_vf_updated,
            fs_stepover_mm: self.fs_stepover_mm,
            fs_preset_after_vc_lock: self.fs_preset_after_vc_lock.clone(),
            fs_preset_after_vc_unlock: self.fs_preset_after_vc_unlock.clone(),
            fs_preset_after_rpm: self.fs_preset_after_rpm.clone(),
            fs_preset_after_fz: self.fs_preset_after_fz.clone(),
            fs_preset_after_vf: self.fs_preset_after_vf.clone(),
            fs_thinning_hint: self.fs_thinning_hint,
            fs_no_thinning_hint: self.fs_no_thinning_hint,
            fs_adaptive_feed: self.fs_adaptive_feed,
            fusion_archive_bytes: self.fusion_archive_bytes.clone(),
            fusion_metric_flat_d_mm: self.fusion_metric_flat_d_mm,
            fusion_metric_flat_rpm: self.fusion_metric_flat_rpm,
            fusion_metric_flat_fz: self.fusion_metric_flat_fz,
            fusion_inch_ball_d_in: self.fusion_inch_ball_d_in,
            fusion_inch_ball_sfm: self.fusion_inch_ball_sfm,
            fusion_chamfer_angle_deg: self.fusion_chamfer_angle_deg,
            fusion_drill_d_mm: self.fusion_drill_d_mm,
            fusion_thread_pitch_mm: self.fusion_thread_pitch_mm,
            fusion_unsupported_type: self.fusion_unsupported_type.clone(),
            fusion_report: self.fusion_report.clone(),
            fusion_malformed_bytes: self.fusion_malformed_bytes.clone(),
            fusion_traversal_bytes: self.fusion_traversal_bytes.clone(),
            fusion_malformed_result: None,
            fusion_traversal_result: None,
            validation_report: self.validation_report.clone(),
            invalid_tool_names: self.invalid_tool_names.clone(),
            incompatible_op_ids: self.incompatible_op_ids.clone(),
            last_gen_errors: self.last_gen_errors.clone(),
            expected_validation_error: self.expected_validation_error,
            expected_validation_warning: self.expected_validation_warning,
            expected_gen_error: self.expected_gen_error,
            expected_reload_check: self.expected_reload_check,
            expected_undo_check: self.expected_undo_check,
            expected_model_bounds_check: self.expected_model_bounds_check,
            facing_part_x_mm: self.facing_part_x_mm,
            facing_part_y_mm: self.facing_part_y_mm,
            facing_top_allow_mm: self.facing_top_allow_mm,
            facing_side_allow_mm: self.facing_side_allow_mm,
            facing_sel_w_mm: self.facing_sel_w_mm,
            facing_sel_h_mm: self.facing_sel_h_mm,
            facing_tool_r_mm: self.facing_tool_r_mm,
            pocket_stock_x_mm: self.pocket_stock_x_mm,
            pocket_stock_y_mm: self.pocket_stock_y_mm,
            pocket_enclosed_w_mm: self.pocket_enclosed_w_mm,
            pocket_enclosed_h_mm: self.pocket_enclosed_h_mm,
            pocket_boss_w_mm: self.pocket_boss_w_mm,
            pocket_boss_h_mm: self.pocket_boss_h_mm,
            pocket_tool_r_mm: self.pocket_tool_r_mm,
            pocket_depth_mm: self.pocket_depth_mm,
            rest_pocket_w_mm: self.rest_pocket_w_mm,
            rest_pocket_h_mm: self.rest_pocket_h_mm,
            rest_rough_d_mm: self.rest_rough_d_mm,
            rest_finish_d_mm: self.rest_finish_d_mm,
            drill_plate_thick_mm: self.drill_plate_thick_mm,
            drill_dia_mm: self.drill_dia_mm,
            drill_point_angle_deg: self.drill_point_angle_deg,
            drill_breakthrough_extra_mm: self.drill_breakthrough_extra_mm,
            drill_peck_depth_mm: self.drill_peck_depth_mm,
            drill_hole_count: self.drill_hole_count,
            bore_depth_mm: self.bore_depth_mm,
            bore_hole_d_mm: self.bore_hole_d_mm,
            bore_tool_d_mm: self.bore_tool_d_mm,
            bore_base_cut_feed: self.bore_base_cut_feed,
            bore_base_ramp_feed: self.bore_base_ramp_feed,
            bore_chip_clear_depth_mm: self.bore_chip_clear_depth_mm,
            bore_r_plane_z_wcs: self.bore_r_plane_z_wcs,
            thread_major_d_mm: self.thread_major_d_mm,
            thread_minor_d_mm: self.thread_minor_d_mm,
            thread_pitch_mm: self.thread_pitch_mm,
            thread_tool_d_mm: self.thread_tool_d_mm,
            thread_edge_feed_mm_min: self.thread_edge_feed_mm_min,
            chamfer_width_mm: self.chamfer_width_mm,
            chamfer_tip_offset_mm: self.chamfer_tip_offset_mm,
            chamfer_tip_dia_mm: self.chamfer_tip_dia_mm,
            chamfer_included_deg: self.chamfer_included_deg,
            chamfer_upper_z_wcs: self.chamfer_upper_z_wcs,
            chamfer_lower_floor_z_wcs: self.chamfer_lower_floor_z_wcs,
            chamfer_boss_half_x_mm: self.chamfer_boss_half_x_mm,
            chamfer_boss_half_y_mm: self.chamfer_boss_half_y_mm,
            trace_strokes: self.trace_strokes.clone(),
            trace_depth_mm: self.trace_depth_mm,
            trace_retract_z_wcs: self.trace_retract_z_wcs,
            vcarve_flat_depth_mm: self.vcarve_flat_depth_mm,
            vcarve_angle_deg: self.vcarve_angle_deg,
            vcarve_tip_dia_mm: self.vcarve_tip_dia_mm,
            vcarve_clear_tool_id: self.vcarve_clear_tool_id.clone(),
            vcarve_clear_tool_r_mm: self.vcarve_clear_tool_r_mm,
            vcarve_shape_half_w_mm: self.vcarve_shape_half_w_mm,
            vcarve_shape_half_h_mm: self.vcarve_shape_half_h_mm,
            vcarve_contour_wcs: self.vcarve_contour_wcs.clone(),
            inlay_start_depth_mm: self.inlay_start_depth_mm,
            inlay_glue_gap_mm: self.inlay_glue_gap_mm,
            inlay_border_margin_mm: self.inlay_border_margin_mm,
            inlay_angle_deg: self.inlay_angle_deg,
            inlay_tip_dia_mm: self.inlay_tip_dia_mm,
            inlay_artwork_aabb: self.inlay_artwork_aabb,
            inlay_mirrored_solid_probe: self.inlay_mirrored_solid_probe,
            inlay_unmirrored_only_probe: self.inlay_unmirrored_only_probe,
            p45_tslot_preset: self.p45_tslot_preset,
            p45_keyway_preset: self.p45_keyway_preset,
            p45_ext_thread_op: self.p45_ext_thread_op,
            p45_vcarve_adaptive_op: self.p45_vcarve_adaptive_op,
            p45_narrow_slot_reach: self.p45_narrow_slot_reach.clone(),
        })
    }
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
