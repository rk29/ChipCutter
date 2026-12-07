//! Shared stock surface color constants, visual coloring modes, and heatmap/operation color
//! resolvers across Heightfield (`heightfield/mesher.rs`), Tri-Dexel (`tridexel/mesher.rs`), and
//! Cylindrical (`cylindrical/mesher.rs`) stock mesh builders.

use serde::{Deserialize, Serialize};

use crate::types::UNCUT_OP_IDX;

/// Visual coloring mode for simulated 3D stock meshes (`Heightfield`, `TriDexel`, and 4th-axis `CylindricalStock`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimStockColorMode {
    /// Uniform machined metallic shading (raw uncut stock slightly darker).
    Metallic,
    /// Distinct color per machining operation / tool (`OPERATION_STOCK_PALETTE`).
    #[default]
    ByOperation,
    /// Signed surface-deviation heatmap comparing machined stock against target geometry:
    /// Green = within `±tolerance_mm`, Cyan -> Blue = uncut excess (`+`), Yellow -> Red = gouge (`-`).
    ErrorHeatmap {
        tolerance_mm: f64,
        max_scale_mm: f64,
    },
    /// Effective peripheral cutting-speed heatmap (`m/min`):
    /// Deep violet/magenta (`0` / rubbing) -> Amber (under-speed) -> Emerald green (optimal SFM) -> Orange/Red (over-speed / spike).
    CuttingSpeedHeatmap {
        min_m_min: f64,
        target_m_min: f64,
        max_m_min: f64,
    },
    /// Predicted surface finish / cusp-height heatmap (`µm`):
    /// Emerald/teal (smooth) -> Warm yellow (moderate cusp) -> Coral/red (rough cusp, rubbing, or dwell).
    FinishEstimateHeatmap {
        target_cusp_um: f64,
        max_cusp_um: f64,
    },
}

impl SimStockColorMode {
    /// Returns `true` for post-pass surface cutting-speed and finish-estimate heatmap modes that
    /// require per-vertex operation tags (`SimStockMesh::vertex_op_idx`).
    #[inline]
    pub const fn is_surface_analysis_heatmap(self) -> bool {
        matches!(
            self,
            Self::CuttingSpeedHeatmap { .. } | Self::FinishEstimateHeatmap { .. }
        )
    }
}

#[inline]
fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 4] {
    let u = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
        1.0,
    ]
}

/// Maps an effective peripheral cutting speed `vc_m_min` (`m/min`) to a perceptual RGBA ramp
/// against a material's recommended cutting-speed band `[min_m_min, max_m_min]`:
/// deep violet/magenta (`0` / rubbing) -> amber (under-speed) -> emerald green (optimal) -> orange/red (over-speed / spike).
#[inline]
pub fn cutting_speed_to_heatmap_rgba(
    vc_m_min: f64,
    min_m_min: f64,
    target_m_min: f64,
    max_m_min: f64,
) -> [f32; 4] {
    const VIOLET_RUB: [f32; 3] = [0.56, 0.14, 0.72];
    const MAGENTA_RUB: [f32; 3] = [0.78, 0.18, 0.56];
    const AMBER_LOW: [f32; 3] = [0.95, 0.68, 0.18];
    const EMERALD_OPT: [f32; 3] = [0.16, 0.78, 0.42];
    const ORANGE_HIGH: [f32; 3] = [0.96, 0.46, 0.14];
    const RED_SPIKE: [f32; 3] = [0.92, 0.16, 0.18];

    let lo = min_m_min.max(1.0);
    let hi = max_m_min.max(lo + 1.0);
    let tgt = target_m_min.clamp(lo, hi);
    let rub = 0.25 * lo;
    let spike = 1.35 * hi;

    if !vc_m_min.is_finite() || vc_m_min <= 0.0 {
        return [VIOLET_RUB[0], VIOLET_RUB[1], VIOLET_RUB[2], 1.0];
    }
    if vc_m_min <= rub {
        let t = (vc_m_min / rub.max(1e-6)) as f32;
        return lerp_rgb(VIOLET_RUB, MAGENTA_RUB, t);
    }
    if vc_m_min < lo {
        let t = ((vc_m_min - rub) / (lo - rub).max(1e-6)) as f32;
        return lerp_rgb(MAGENTA_RUB, AMBER_LOW, t);
    }
    if vc_m_min <= tgt {
        let span = (tgt - lo).max(1e-6);
        let t = ((vc_m_min - lo) / span) as f32;
        return lerp_rgb([0.52, 0.78, 0.28], EMERALD_OPT, t);
    }
    if vc_m_min <= hi {
        let span = (hi - tgt).max(1e-6);
        let t = ((vc_m_min - tgt) / span) as f32;
        return lerp_rgb(EMERALD_OPT, [0.68, 0.80, 0.22], t);
    }
    let t = ((vc_m_min - hi) / (spike - hi).max(1e-6)) as f32;
    lerp_rgb(ORANGE_HIGH, RED_SPIKE, t)
}

/// Maps an estimated surface cusp / roughness proxy (`cusp_um`, `µm`) to a perceptual RGBA ramp:
/// emerald/teal (smooth predicted finish) -> warm yellow (moderate cusp) -> coral/red (rough cusp, rubbing, or dwell).
#[inline]
pub fn finish_estimate_to_heatmap_rgba(
    cusp_um: f64,
    target_cusp_um: f64,
    max_cusp_um: f64,
) -> [f32; 4] {
    const TEAL_SMOOTH: [f32; 3] = [0.14, 0.76, 0.56];
    const EMERALD_GOOD: [f32; 3] = [0.22, 0.80, 0.40];
    const YELLOW_MOD: [f32; 3] = [0.96, 0.80, 0.20];
    const CORAL_ROUGH: [f32; 3] = [0.92, 0.22, 0.22];

    let tgt = target_cusp_um.max(0.5);
    let hi = max_cusp_um.max(tgt + 1.0);
    let mid = 0.5 * (tgt + hi);

    if !cusp_um.is_finite() || cusp_um <= 0.0 {
        return [TEAL_SMOOTH[0], TEAL_SMOOTH[1], TEAL_SMOOTH[2], 1.0];
    }
    if cusp_um <= tgt {
        let t = (cusp_um / tgt) as f32;
        return lerp_rgb(TEAL_SMOOTH, EMERALD_GOOD, t);
    }
    if cusp_um <= mid {
        let t = ((cusp_um - tgt) / (mid - tgt).max(1e-6)) as f32;
        return lerp_rgb(EMERALD_GOOD, YELLOW_MOD, t);
    }
    let t = ((cusp_um - mid) / (hi - mid).max(1e-6)) as f32;
    lerp_rgb(YELLOW_MOD, CORAL_ROUGH, t)
}

/// Maps a signed surface deviation (`+` = uncut excess, `-` = overcut/gouge) to a perceptual
/// diverging RGBA color for the 3D stock comparison heatmap.
#[inline]
pub fn deviation_to_heatmap_rgba(
    signed_dev_mm: f64,
    tolerance_mm: f64,
    max_scale_mm: f64,
) -> [f32; 4] {
    let tol = tolerance_mm.max(1e-4);
    let span = (max_scale_mm - tol).max(tol);
    let abs_d = signed_dev_mm.abs();
    if abs_d <= tol {
        return [0.18, 0.78, 0.36, 1.0]; // In-tolerance emerald green
    }
    let t = ((abs_d - tol) / span).clamp(0.0, 1.0) as f32;
    if signed_dev_mm > 0.0 {
        [
            0.22 + t * (0.12 - 0.22),
            0.80 + t * (0.28 - 0.80),
            0.94 + t * (0.88 - 0.94),
            1.0,
        ]
    } else {
        [
            0.98 + t * (0.94 - 0.98),
            0.78 + t * (0.16 - 0.78),
            0.16 + t * (0.20 - 0.16),
            1.0,
        ]
    }
}

/// Distinct operation color palette for **Color Stock by Operation / Tool** (`06-simulation.md` §3).
pub const OPERATION_STOCK_PALETTE: [[f32; 4]; 8] = [
    [0.34, 0.66, 0.94, 1.0], // Azure (Op 1 - e.g. Facing)
    [0.24, 0.80, 0.62, 1.0], // Mint Emerald (Op 2 - Pocket)
    [0.92, 0.64, 0.26, 1.0], // Warm Amber (Op 3 - Step)
    [0.72, 0.48, 0.94, 1.0], // Violet (Op 4 - Bore)
    [0.94, 0.44, 0.56, 1.0], // Coral Rose (Op 5 - Drill)
    [0.28, 0.80, 0.86, 1.0], // Cyan Teal (Op 6 - Contour)
    [0.86, 0.80, 0.30, 1.0], // Citrine (Op 7 - Chamfer)
    [0.58, 0.78, 0.40, 1.0], // Lime Sage (Op 8+)
];

/// Uncut raw stock top/outer surface color (sRGB RGBA).
pub const RAW_STOCK_TOP_COLOR: [f32; 4] = [0.58, 0.62, 0.67, 1.0];
/// Uncut raw stock side/bottom/end-cap surface color (sRGB RGBA).
pub const RAW_STOCK_SIDE_COLOR: [f32; 4] = [0.50, 0.54, 0.59, 1.0];
/// Machined metallic surface color when `ByOperation` coloring is off (sRGB RGBA).
pub const MACHINED_METAL_COLOR: [f32; 4] = [0.76, 0.80, 0.85, 1.0];

/// Resolves the vertex sRGB RGBA color for a stock surface cell tagged with `op_idx`.
#[inline]
pub fn op_color(op_idx: u32, color_by_op: bool, is_side: bool) -> [f32; 4] {
    if op_idx == UNCUT_OP_IDX {
        if is_side {
            RAW_STOCK_SIDE_COLOR
        } else {
            RAW_STOCK_TOP_COLOR
        }
    } else if color_by_op {
        OPERATION_STOCK_PALETTE[(op_idx as usize) % OPERATION_STOCK_PALETTE.len()]
    } else {
        MACHINED_METAL_COLOR
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn color_mode_surface_analysis_flag_classifies_all_variants() {
        assert!(!SimStockColorMode::Metallic.is_surface_analysis_heatmap());
        assert!(!SimStockColorMode::ByOperation.is_surface_analysis_heatmap());
        assert!(
            !SimStockColorMode::ErrorHeatmap {
                tolerance_mm: 0.05,
                max_scale_mm: 1.0,
            }
            .is_surface_analysis_heatmap()
        );
        assert!(
            SimStockColorMode::CuttingSpeedHeatmap {
                min_m_min: 100.0,
                target_m_min: 200.0,
                max_m_min: 300.0,
            }
            .is_surface_analysis_heatmap()
        );
        assert!(
            SimStockColorMode::FinishEstimateHeatmap {
                target_cusp_um: 5.0,
                max_cusp_um: 30.0,
            }
            .is_surface_analysis_heatmap()
        );
    }

    #[test]
    fn heatmap_ramps_produce_distinct_perceptual_zones() {
        let c_rub = cutting_speed_to_heatmap_rgba(0.0, 150.0, 250.0, 350.0);
        let c_opt = cutting_speed_to_heatmap_rgba(250.0, 150.0, 250.0, 350.0);
        let c_spike = cutting_speed_to_heatmap_rgba(500.0, 150.0, 250.0, 350.0);
        assert!(c_rub[2] > c_rub[1], "rubbing should be violet/magenta");
        assert!(
            c_opt[1] > c_opt[0] && c_opt[1] > c_opt[2],
            "optimal should be emerald green"
        );
        assert!(
            c_spike[0] > c_spike[1] && c_spike[0] > c_spike[2],
            "spike should be red"
        );

        let f_smooth = finish_estimate_to_heatmap_rgba(1.0, 5.0, 30.0);
        let f_rough = finish_estimate_to_heatmap_rgba(35.0, 5.0, 30.0);
        assert!(
            f_smooth[1] > f_smooth[0],
            "smooth finish should be teal/emerald"
        );
        assert!(f_rough[0] > f_rough[1], "rough finish should be coral/red");
    }
}
