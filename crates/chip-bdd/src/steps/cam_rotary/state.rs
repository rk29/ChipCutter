//! Scenario state structs stored on [`crate::world::BddWorld`] for 4th-axis rotary machining
//! scenarios.

use chip_cam::{ResolvedRotaryConfig, RotaryAxisKind};
use chip_stock::StockErrorReport;

#[derive(Debug, Clone)]
pub struct SingleRotary2LinearState {
    pub axis: RotaryAxisKind,
    pub is_spiral: bool,
    pub resolved_rotary: ResolvedRotaryConfig,
}

#[derive(Debug, Clone)]
pub struct WrapPocketState {
    pub wrap_radius_mm: f64,
    pub pocket_arc_height_mm: f64,
    pub pocket_depth_mm: f64,
    pub tool_radius_mm: f64,
    pub center_wcs: chip_math::DVec3,
}

#[derive(Debug, Clone)]
pub struct IndexedFourFlatsState {
    pub expected_angles_deg: Vec<f64>,
    pub safe_z_wcs: f64,
}

#[derive(Debug, Clone)]
pub struct SingleRotary4AxisState {
    pub axis: RotaryAxisKind,
    pub lateral_offset_mm: Option<f64>,
    pub resolved_rotary: ResolvedRotaryConfig,
}

#[derive(Debug, Clone)]
pub struct SingleSteppedCeilingState {
    pub label: String,
    pub low_setup_idx: usize,
    pub full_setup_idx: usize,
}

#[derive(Debug, Clone)]
pub struct RotaryCuspQualityState {
    pub setup_4ax_idx: usize,
    pub setup_2lin_idx: usize,
    pub gouge_tol_mm: f64,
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
    pub op_name: String,
    pub tight_tol_mm: f64,
    pub loose_tol_mm: f64,
    pub tight_report: Option<StockErrorReport>,
    pub loose_report: Option<StockErrorReport>,
}

#[derive(Debug, Clone)]
pub struct SingleBoxStockRotaryState {
    pub label: String,
    pub r_stock_mm: f64,
    pub max_stepdown_mm: f64,
    pub stepover_mm: f64,
}

#[derive(Debug, Clone, Default)]
pub struct RotaryOffAxisReachState {
    pub max_gouge_mm: f64,
    pub crankpin_underside_excess_mm: f64,
    pub left_journal_underside_excess_mm: f64,
    pub right_journal_underside_excess_mm: f64,
}

/// Consolidated state stored on [`crate::world::BddWorld`] for 4th-axis rotary machining scenarios.
#[derive(Clone, Default)]
pub struct CamRotaryState {
    pub rotary_2lin_single: Option<SingleRotary2LinearState>,
    pub wrap_pocket: Option<WrapPocketState>,
    pub indexed_four_flats: Option<IndexedFourFlatsState>,
    pub rotary_4ax_single: Option<SingleRotary4AxisState>,
    pub stepped_ceiling: Option<SingleSteppedCeilingState>,
    pub rotary_cusp_quality: Option<RotaryCuspQualityState>,
    pub rotary_metrology: Option<RotaryMetrologyState>,
    pub box_stock_single: Option<SingleBoxStockRotaryState>,
    pub rotary_offaxis_reach: Option<RotaryOffAxisReachState>,
}
