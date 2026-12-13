//! Modal canned drilling cycles (`G81`/`G82`/`G83`/`G73` + `G98`/`G99` + `G80`).

use chip_cl::{DrillCycleKind, DrillCycleSpec};
use chip_math::DVec3;

use crate::modal::{MotionMode, RetractMode};

/// Persistent modal state retained across canned drilling blocks until `G80` or another motion mode.
#[derive(Debug, Clone, Default)]
pub(crate) struct CannedCycleState {
    pub active: bool,
    pub z_bottom_mm: Option<f64>,
    pub r_plane_mm: Option<f64>,
    pub q_peck_mm: Option<f64>,
    pub p_dwell_sec: Option<f64>,
    pub initial_z_mm: f64,
}

impl CannedCycleState {
    pub(crate) fn cancel(&mut self) {
        self.active = false;
        self.z_bottom_mm = None;
        self.r_plane_mm = None;
        self.q_peck_mm = None;
        self.p_dwell_sec = None;
    }
}

/// Parameters for resolving one canned-cycle hole invocation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CannedCycleResolveInput {
    pub motion_mode: MotionMode,
    pub retract_mode: RetractMode,
    pub hole_xy_mm: (f64, f64),
    pub z_mm: Option<f64>,
    pub r_mm: Option<f64>,
    pub q_mm: Option<f64>,
    pub p_sec: Option<f64>,
    pub feed_mm_min: f64,
    pub max_pecks_per_hole: usize,
}

/// Validation failure returned when a canned drill cycle has unsafe or missing parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CannedCycleError {
    pub message: String,
}

/// Updates sticky canned-cycle state and builds a validated [`DrillCycleSpec`].
pub(crate) fn resolve_canned_cycle(
    state: &mut CannedCycleState,
    input: &CannedCycleResolveInput,
) -> Result<DrillCycleSpec, CannedCycleError> {
    if let Some(z) = input.z_mm {
        state.z_bottom_mm = Some(z);
    }
    if let Some(r) = input.r_mm {
        state.r_plane_mm = Some(r);
    }
    if let Some(q) = input.q_mm {
        state.q_peck_mm = Some(q);
    }
    if let Some(p) = input.p_sec {
        state.p_dwell_sec = Some(p);
    }

    let kind = match input.motion_mode {
        MotionMode::DrillSimple => DrillCycleKind::Simple,
        MotionMode::DrillDwell => DrillCycleKind::Spot,
        MotionMode::DrillDeepPeck => DrillCycleKind::DeepPeck,
        MotionMode::DrillChipBreak => DrillCycleKind::ChipBreak,
        _ => {
            return Err(CannedCycleError {
                message: "internal error: non-canned motion mode passed to drill cycle resolver"
                    .to_string(),
            });
        }
    };

    let Some(z_bottom) = state.z_bottom_mm else {
        return Err(CannedCycleError {
            message: "canned drilling cycle is missing required Z bottom depth".to_string(),
        });
    };
    let Some(r_plane) = state.r_plane_mm else {
        return Err(CannedCycleError {
            message: "canned drilling cycle is missing required R retract plane".to_string(),
        });
    };
    if !z_bottom.is_finite() || !r_plane.is_finite() {
        return Err(CannedCycleError {
            message: "canned drilling cycle Z or R value is non-finite".to_string(),
        });
    }
    if z_bottom > r_plane + 1e-5 {
        return Err(CannedCycleError {
            message: format!(
                "canned drilling cycle Z bottom ({z_bottom:.3} mm) is above R plane ({r_plane:.3} mm)"
            ),
        });
    }
    if !input.feed_mm_min.is_finite() || input.feed_mm_min <= 1e-6 {
        return Err(CannedCycleError {
            message: "canned drilling cycle requires positive active feedrate F > 0".to_string(),
        });
    }

    let peck_q_mm = match kind {
        DrillCycleKind::DeepPeck | DrillCycleKind::ChipBreak => {
            let Some(q) = state.q_peck_mm else {
                return Err(CannedCycleError {
                    message: "peck drilling cycle (G83/G73) is missing required positive Q peck increment".to_string(),
                });
            };
            if !q.is_finite() || q <= 1e-5 {
                return Err(CannedCycleError {
                    message: format!(
                        "peck drilling cycle (G83/G73) requires Q > 0 (got {q:.6} mm)"
                    ),
                });
            }
            let depth = (r_plane - z_bottom).max(0.0);
            let peck_count = (depth / q).ceil();
            let max_pecks = input.max_pecks_per_hole.max(1);
            if !peck_count.is_finite() || peck_count > max_pecks as f64 {
                return Err(CannedCycleError {
                    message: format!(
                        "peck drilling cycle requires {peck_count:.0} pecks, exceeding safety ceiling of {max_pecks} pecks per hole"
                    ),
                });
            }
            q
        }
        DrillCycleKind::Simple | DrillCycleKind::Spot => 0.0,
    };

    let dwell_sec = match kind {
        DrillCycleKind::Spot => {
            let p = state.p_dwell_sec.unwrap_or(0.0);
            if !p.is_finite() || p < 0.0 {
                return Err(CannedCycleError {
                    message: format!("G82 dwell P ({p}) must be finite and >= 0"),
                });
            }
            p
        }
        _ => 0.0,
    };

    let clear_z_wcs = match input.retract_mode {
        RetractMode::InitialZ => state.initial_z_mm.max(r_plane),
        RetractMode::RPlane => r_plane,
    };

    Ok(DrillCycleSpec {
        kind,
        bottom_wcs: DVec3::new(input.hole_xy_mm.0, input.hole_xy_mm.1, z_bottom),
        r_plane_z_wcs: r_plane,
        clear_z_wcs,
        peck_q_mm,
        decreasing_factor: None,
        min_peck_mm: peck_q_mm.min(0.5),
        chip_break_retract_mm: 0.5,
        dwell_sec,
        feed_mm_min: input.feed_mm_min,
    })
}
