//! Typed observation DTOs for interactive simulation timeline playback transitions,
//! cancellation checks, GPU LRU checkpoint scrubbing, and stock preview shading modes.

use chip_math::DVec3;

/// Captured state of a simulation timeline playback or checkpoint-restore action.
#[derive(Debug, Clone, PartialEq)]
pub struct SimPlaybackObservation {
    pub motion_code: String,
    pub time_sec: f64,
    pub total_time_sec: f64,
    pub global_seg_idx: usize,
    pub prev_seg_idx: usize,
    pub op_idx: usize,
    pub op_name: String,
    pub second_op_start_sec: f64,
    pub next_tool_change_sec: f64,
    pub tool_number: u32,
    pub tip_pos_wcs: DVec3,
    pub baseline_tip_z_wcs: f64,
    pub commanded_feed_mm_min: f64,
    pub tool_change_from_tool: Option<u32>,
    pub tool_change_to_tool: Option<u32>,
    pub tool_change_progress_t: Option<f64>,
    pub distance_sample_time_sec: f64,
    pub restored_volume_mm3: f64,
    pub final_volume_mm3: f64,
    pub initial_volume_mm3: f64,
    pub gpu_checkpoint_hits: u64,
    pub gpu_checkpoint_cached: usize,
    pub gpu_mid_volume_mm3: f64,
}

/// Captured state of a cancelled stock simulation run.
#[derive(Debug, Clone, PartialEq)]
pub struct SimCancelObservation {
    pub cancelled: bool,
    pub error_message: String,
    pub prior_setup_count: usize,
    pub prior_op_count: usize,
}

/// Captured mesh and metrology summary for a stock preview shading mode (`Metallic`,
/// `ErrorHeatmap`, or `SmoothPreview`).
#[derive(Debug, Clone, PartialEq)]
pub struct SimPreviewShadingObservation {
    pub stock_kind: String,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub non_flat_quad_count: usize,
    pub distinct_color_count: usize,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub volume_delta_mm3: f64,
    pub metrology_invariant: bool,
}
