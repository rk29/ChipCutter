use serde::{Deserialize, Serialize};

use crate::{materials::WorkpieceMaterialProfile, model::CoolantMode};

/// Radial chip thinning diagnostic when `stepover_mm < 0.5 * diameter_mm`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChipThinningHint {
    /// Ratio `h_ex / f_z` in `(0, 1)`.
    pub thickness_ratio: f64,
    /// Actual maximum chip thickness (`mm`) experienced at the current radial stepover without compensation.
    pub actual_hex_mm: f64,
    /// Compensated cutting feedrate (`mm/min`) required to restore the target `chipload_mm_tooth`
    /// (capped at `2.5x` nominal feedrate for spindle/rigidity safety).
    pub compensated_feed_mm_min: f64,
}

/// Computes `RPM = (Vc_m_min * 1000) / (π * D_mm)`.
#[inline]
pub fn rpm_from_surface_speed(vc_m_min: f64, diameter_mm: f64) -> Option<f64> {
    if !vc_m_min.is_finite() || !diameter_mm.is_finite() || vc_m_min <= 0.0 || diameter_mm <= 1e-9 {
        return None;
    }
    Some((vc_m_min * 1000.0) / (std::f64::consts::PI * diameter_mm))
}

/// Computes `Vc_m_min = (π * D_mm * RPM) / 1000`.
#[inline]
pub fn surface_speed_from_rpm(rpm: f64, diameter_mm: f64) -> Option<f64> {
    if !rpm.is_finite() || !diameter_mm.is_finite() || rpm <= 0.0 || diameter_mm <= 1e-9 {
        return None;
    }
    Some((std::f64::consts::PI * diameter_mm * rpm) / 1000.0)
}

/// Computes `Vf = RPM * flutes * fz`.
#[inline]
pub fn feed_from_chipload(rpm: f64, flutes: u32, chipload_mm_tooth: f64) -> f64 {
    if flutes == 0 || rpm <= 0.0 || chipload_mm_tooth <= 0.0 {
        0.0
    } else {
        rpm * (flutes as f64) * chipload_mm_tooth
    }
}

/// Computes `fz = Vf / (RPM * flutes)`.
#[inline]
pub fn chipload_from_feed(rpm: f64, flutes: u32, feed_mm_min: f64) -> Option<f64> {
    let denom = rpm * (flutes as f64);
    if !denom.is_finite() || denom <= 1e-9 || !feed_mm_min.is_finite() || feed_mm_min < 0.0 {
        None
    } else {
        Some(feed_mm_min / denom)
    }
}

/// Computes radial chip thinning when `0 < stepover_mm < 0.5 * diameter_mm`.
pub fn compute_radial_chip_thinning(
    diameter_mm: f64,
    stepover_mm: f64,
    chipload_mm_tooth: f64,
    cutting_feed_mm_min: f64,
) -> Option<ChipThinningHint> {
    if diameter_mm <= 1e-6
        || stepover_mm <= 1e-6
        || stepover_mm >= 0.5 * diameter_mm - 1e-6
        || chipload_mm_tooth <= 0.0
    {
        return None;
    }
    let ae_over_d = (stepover_mm / diameter_mm).clamp(1e-6, 0.5);
    let ratio = (2.0 * (ae_over_d * (1.0 - ae_over_d)).sqrt()).clamp(0.05, 1.0);
    let actual_hex_mm = chipload_mm_tooth * ratio;
    let boost = (1.0 / ratio).min(2.5);
    Some(ChipThinningHint {
        thickness_ratio: ratio,
        actual_hex_mm,
        compensated_feed_mm_min: cutting_feed_mm_min * boost,
    })
}

/// Computes the radial chip-thinning compensated cutting feedrate (`mm/min`) for constant-engagement
/// **2D Adaptive Clearing** (`04-tool-library.md` & `05-operations.md` §3):
/// - When `0 < optimal_load_mm < 0.5 * diameter_mm`, scales `nominal_feed_mm_min` by
///   `D / (2 * sqrt(ae * (D - ae)))` clamped to `[1.0, max_multiplier]`.
/// - Returns `nominal_feed_mm_min` unchanged when `optimal_load_mm >= 0.5 * diameter_mm`.
pub fn compute_adaptive_thinning_feed(
    diameter_mm: f64,
    optimal_load_mm: f64,
    nominal_feed_mm_min: f64,
    max_multiplier: f64,
) -> f64 {
    if !nominal_feed_mm_min.is_finite() || nominal_feed_mm_min <= 0.0 {
        return 0.0;
    }
    let cap = if max_multiplier.is_finite() {
        max_multiplier.clamp(1.0, 5.0)
    } else {
        1.0
    };
    if !diameter_mm.is_finite()
        || !optimal_load_mm.is_finite()
        || diameter_mm <= 1e-6
        || optimal_load_mm <= 1e-6
        || optimal_load_mm >= 0.5 * diameter_mm - 1e-6
    {
        return nominal_feed_mm_min;
    }
    let ae_over_d = (optimal_load_mm / diameter_mm).clamp(1e-6, 0.5);
    let ratio = (2.0 * (ae_over_d * (1.0 - ae_over_d)).sqrt()).clamp(0.05, 1.0);
    let boost = (1.0 / ratio).clamp(1.0, cap);
    nominal_feed_mm_min * boost
}

/// Input parameters for constructing a [`CuttingPreset`] from surface speed (`m/min`) and chipload (`mm/tooth`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceSpeedPresetSpec<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub material: &'a str,
    pub diameter_mm: f64,
    pub flutes: u32,
    pub surface_speed_m_min: f64,
    pub chipload_mm_tooth: f64,
    pub default_stepdown_mm: f64,
    pub default_stepover_mm: f64,
    pub coolant_override: Option<CoolantMode>,
}

/// Per-material cutting parameters coupled via `RPM ↔ Surface Speed` and `Chipload ↔ Feedrate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CuttingPreset {
    pub id: String,
    pub name: String,
    pub material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_id: Option<String>,
    pub spindle_rpm: f64,
    pub surface_speed_m_min: f64,
    pub cutting_feed_mm_min: f64,
    pub chipload_mm_tooth: f64,
    pub lead_feed_mm_min: f64,
    pub ramp_feed_mm_min: f64,
    pub plunge_feed_mm_min: f64,
    pub default_stepdown_mm: f64,
    pub default_stepover_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimal_load_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coolant_override: Option<CoolantMode>,
}

impl CuttingPreset {
    /// Derives canonical secondary feedrates `(lead_mm_min, ramp_mm_min, plunge_mm_min)` from a
    /// primary `cutting_feed_mm_min` (`lead = 0.8 * vf`, `ramp = 0.5 * vf`, `plunge = max(vf / 3, 10)`).
    #[inline]
    pub fn default_secondary_feeds(cutting_feed_mm_min: f64) -> (f64, f64, f64) {
        (
            0.8 * cutting_feed_mm_min,
            0.5 * cutting_feed_mm_min,
            (cutting_feed_mm_min / 3.0).max(10.0),
        )
    }

    /// Creates a consistent preset from surface speed (`m/min`) and chipload (`mm/tooth`),
    /// deriving `lead = 0.8 * feed`, `ramp = 0.5 * feed`, and `plunge = max(feed / 3, 10)` per `04-tool-library.md`.
    pub fn from_surface_speed(spec: SurfaceSpeedPresetSpec<'_>) -> Self {
        let rpm =
            rpm_from_surface_speed(spec.surface_speed_m_min, spec.diameter_mm).unwrap_or(10_000.0);
        let feed = feed_from_chipload(rpm, spec.flutes, spec.chipload_mm_tooth);
        let (lead_feed_mm_min, ramp_feed_mm_min, plunge_feed_mm_min) =
            Self::default_secondary_feeds(feed);
        Self {
            id: spec.id.to_string(),
            name: spec.name.to_string(),
            material: spec.material.to_string(),
            material_id: None,
            spindle_rpm: rpm,
            surface_speed_m_min: spec.surface_speed_m_min,
            cutting_feed_mm_min: feed,
            chipload_mm_tooth: spec.chipload_mm_tooth,
            lead_feed_mm_min,
            ramp_feed_mm_min,
            plunge_feed_mm_min,
            default_stepdown_mm: spec.default_stepdown_mm,
            default_stepover_mm: spec.default_stepover_mm,
            optimal_load_mm: None,
            coolant_override: spec.coolant_override,
        }
    }

    /// Builder helper attaching an optional Adaptive Clearing `optimal_load_mm` (`ae_adaptive`) target.
    pub fn with_optimal_load_mm(mut self, optimal_load_mm: f64) -> Self {
        if optimal_load_mm.is_finite() && optimal_load_mm > 0.0 {
            self.optimal_load_mm = Some(optimal_load_mm);
        }
        self
    }

    /// Builder helper attaching a canonical built-in workpiece material ID (e.g., `"aluminum-6061-t6"`).
    pub fn with_material_id(mut self, material_id: impl Into<String>) -> Self {
        let id = material_id.into();
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            self.material_id = Some(trimmed.to_string());
        }
        self
    }

    /// Updates **Surface Speed (`m/min`)**, recalculating **Spindle RPM** and either preserving
    /// `chipload_mm_tooth` (`lock_chipload = true`, scaling linear feeds proportionally) or
    /// preserving `cutting_feed_mm_min` (`lock_chipload = false`, updating `chipload_mm_tooth`).
    pub fn set_surface_speed_m_min(
        &mut self,
        vc_m_min: f64,
        diameter_mm: f64,
        flutes: u32,
        lock_chipload: bool,
    ) {
        let Some(new_rpm) = rpm_from_surface_speed(vc_m_min, diameter_mm) else {
            return;
        };
        self.surface_speed_m_min = vc_m_min;
        self.apply_new_rpm(new_rpm, flutes, lock_chipload);
    }

    /// Updates **Spindle RPM**, recalculating **Surface Speed (`m/min`)** and coupling feedrate/chipload.
    pub fn set_spindle_rpm(
        &mut self,
        rpm: f64,
        diameter_mm: f64,
        flutes: u32,
        lock_chipload: bool,
    ) {
        if !rpm.is_finite() || rpm <= 0.0 {
            return;
        }
        if let Some(vc) = surface_speed_from_rpm(rpm, diameter_mm) {
            self.surface_speed_m_min = vc;
        }
        self.apply_new_rpm(rpm, flutes, lock_chipload);
    }

    fn apply_new_rpm(&mut self, new_rpm: f64, flutes: u32, lock_chipload: bool) {
        let old_feed = self.cutting_feed_mm_min;
        self.spindle_rpm = new_rpm;
        if lock_chipload {
            let new_feed = feed_from_chipload(new_rpm, flutes, self.chipload_mm_tooth);
            self.scale_secondary_feeds(old_feed, new_feed);
            self.cutting_feed_mm_min = new_feed;
        } else if let Some(new_fz) = chipload_from_feed(new_rpm, flutes, self.cutting_feed_mm_min) {
            self.chipload_mm_tooth = new_fz;
        }
    }

    /// Updates **Chipload (`mm/tooth`)**, recalculating **Cutting Feedrate (`mm/min`)** and scaling secondary feeds.
    pub fn set_chipload_mm_tooth(&mut self, fz_mm: f64, flutes: u32) {
        if !fz_mm.is_finite() || fz_mm <= 0.0 {
            return;
        }
        let old_feed = self.cutting_feed_mm_min;
        let new_feed = feed_from_chipload(self.spindle_rpm, flutes, fz_mm);
        self.chipload_mm_tooth = fz_mm;
        self.scale_secondary_feeds(old_feed, new_feed);
        self.cutting_feed_mm_min = new_feed;
    }

    /// Updates **Cutting Feedrate (`mm/min`)**, recalculating **Chipload (`mm/tooth`)** and scaling secondary feeds.
    pub fn set_cutting_feed_mm_min(&mut self, vf_mm_min: f64, flutes: u32) {
        if !vf_mm_min.is_finite() || vf_mm_min <= 0.0 {
            return;
        }
        let old_feed = self.cutting_feed_mm_min;
        if let Some(fz) = chipload_from_feed(self.spindle_rpm, flutes, vf_mm_min) {
            self.chipload_mm_tooth = fz;
        }
        self.scale_secondary_feeds(old_feed, vf_mm_min);
        self.cutting_feed_mm_min = vf_mm_min;
    }

    fn scale_secondary_feeds(&mut self, old_feed: f64, new_feed: f64) {
        if old_feed > 1e-6 && new_feed > 0.0 {
            let ratio = new_feed / old_feed;
            self.lead_feed_mm_min *= ratio;
            self.ramp_feed_mm_min *= ratio;
            self.plunge_feed_mm_min *= ratio;
        } else if new_feed > 0.0 {
            self.lead_feed_mm_min = 0.8 * new_feed;
            self.ramp_feed_mm_min = 0.5 * new_feed;
            self.plunge_feed_mm_min = new_feed / 3.0;
        }
    }
}

/// Per-vertex cutting-state flags classifying rubbing, dwell, and velocity spikes against a
/// [`WorkpieceMaterialProfile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SurfaceCutFlags {
    /// Effective surface speed `Vc_eff < 0.25 * Vc_min` or local chipload `fz < min_chip_thickness_mm`.
    pub is_rubbing: bool,
    /// Local surface feed velocity dropped below `0.15 * nominal_feed_mm_min` (stall / corner dwell).
    pub is_dwell: bool,
    /// Local surface feed velocity exceeded `1.35 * nominal_feed_mm_min` or `Vc_eff > 1.35 * Vc_max`.
    pub is_speed_spike: bool,
}

/// Deterministic theoretical surface finish & cusp-height estimate for a machined surface point.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SurfaceFinishEstimate {
    /// Combined theoretical scallop/cusp height plus rubbing/dwell roughness proxy (`µm`).
    pub estimated_cusp_um: f64,
    /// Normalized surface finish quality score in `[0.0, 1.0]` (`1.0` = smoothest).
    pub finish_score: f64,
}

/// Computes effective peripheral cutting speed `Vc_eff = π * D_eff * RPM / 1000.0` (`m/min`).
/// Returns `0.0` for center-tip zero-diameter contact (`D_eff <= 0.0`) or non-finite inputs.
#[inline]
pub fn effective_cutting_speed_m_min(effective_diameter_mm: f64, spindle_rpm: f64) -> f64 {
    if !effective_diameter_mm.is_finite()
        || !spindle_rpm.is_finite()
        || effective_diameter_mm <= 0.0
        || spindle_rpm <= 0.0
    {
        return 0.0;
    }
    (std::f64::consts::PI * effective_diameter_mm * spindle_rpm) / 1000.0
}

/// Computes local effective chipload `fz = v_surf / (RPM * max(flutes, 1))` (`mm/tooth`).
/// Returns `0.0` for non-positive or non-finite inputs.
#[inline]
pub fn effective_chipload_mm_tooth(surface_feed_mm_min: f64, spindle_rpm: f64, flutes: u32) -> f64 {
    let denom = spindle_rpm * f64::from(flutes.max(1));
    if !surface_feed_mm_min.is_finite()
        || !denom.is_finite()
        || surface_feed_mm_min <= 0.0
        || denom <= 1e-9
    {
        return 0.0;
    }
    surface_feed_mm_min / denom
}

/// Classifies rubbing, dwell, and speed-spike zones for a machined surface contact against
/// `material`'s recommended cutting-speed envelope and minimum chip thickness.
#[inline]
pub fn classify_surface_cut(
    vc_eff_m_min: f64,
    chipload_mm_tooth: f64,
    surface_feed_mm_min: f64,
    nominal_feed_mm_min: f64,
    material: &WorkpieceMaterialProfile,
) -> SurfaceCutFlags {
    let (vc_min, vc_max) = material.recommended_sfm_range_m_min;
    let vc = if vc_eff_m_min.is_finite() {
        vc_eff_m_min.max(0.0)
    } else {
        0.0
    };
    let fz = if chipload_mm_tooth.is_finite() {
        chipload_mm_tooth.max(0.0)
    } else {
        0.0
    };
    let v_surf = if surface_feed_mm_min.is_finite() {
        surface_feed_mm_min.max(0.0)
    } else {
        0.0
    };
    let v_nom = if nominal_feed_mm_min.is_finite() {
        nominal_feed_mm_min.max(0.0)
    } else {
        0.0
    };

    let low_vc_rub = vc_min > 1e-6 && vc < 0.25 * vc_min;
    let thin_chip_rub =
        material.min_chip_thickness_mm > 1e-9 && fz < material.min_chip_thickness_mm;
    let is_rubbing = low_vc_rub || thin_chip_rub;

    let is_dwell = v_nom > 1e-6 && v_surf < 0.15 * v_nom;
    let feed_spike = v_nom > 1e-6 && v_surf > 1.35 * v_nom;
    let vc_spike = vc_max > 1e-6 && vc > 1.35 * vc_max;
    let is_speed_spike = feed_spike || vc_spike;

    SurfaceCutFlags {
        is_rubbing,
        is_dwell,
        is_speed_spike,
    }
}

/// Estimates theoretical surface finish roughness (`estimated_cusp_um` and `[0.0, 1.0]`
/// `finish_score`) combining pass-spacing scallop cusp, feed-per-tooth cusp `fz^2 / (8 * R_eff)`,
/// and rubbing/dwell/spike surface-smear penalties.
#[inline]
pub fn estimate_surface_finish(
    effective_tip_radius_mm: f64,
    pass_spacing_mm: f64,
    chipload_mm_tooth: f64,
    flags: SurfaceCutFlags,
) -> SurfaceFinishEstimate {
    let fz = if chipload_mm_tooth.is_finite() {
        chipload_mm_tooth.max(0.0)
    } else {
        0.0
    };
    let stepover = if pass_spacing_mm.is_finite() {
        pass_spacing_mm.max(0.0)
    } else {
        0.0
    };

    let scallop_mm = if effective_tip_radius_mm.is_finite()
        && effective_tip_radius_mm > 1e-6
        && effective_tip_radius_mm < 500.0
        && stepover > 0.0
    {
        let half_s = 0.5 * stepover;
        if half_s >= effective_tip_radius_mm {
            effective_tip_radius_mm
        } else {
            effective_tip_radius_mm
                - (effective_tip_radius_mm * effective_tip_radius_mm - half_s * half_s).sqrt()
        }
    } else {
        0.0
    };

    let r_feed = if effective_tip_radius_mm.is_finite() {
        effective_tip_radius_mm.clamp(0.2, 50.0)
    } else {
        1.0
    };
    let feed_cusp_mm = (fz * fz) / (8.0 * r_feed);

    let mut cusp_um = (scallop_mm + feed_cusp_mm) * 1000.0;
    if flags.is_rubbing {
        cusp_um = cusp_um * 1.5 + 12.0;
    }
    if flags.is_dwell {
        cusp_um += 8.0;
    }
    if flags.is_speed_spike {
        cusp_um += 6.0;
    }

    let finish_score = (-cusp_um / 25.0).exp().clamp(0.0, 1.0);
    SurfaceFinishEstimate {
        estimated_cusp_um: cusp_um,
        finish_score,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::materials::{ALUMINUM_6061_T6_ID, builtin_workpiece_material_by_id};

    #[test]
    fn effective_cutting_speed_and_rubbing_classification() {
        let alu = builtin_workpiece_material_by_id(ALUMINUM_6061_T6_ID).unwrap();
        // Ball-nose center-tip (D_eff = 0) gives 0 m/min and triggers rubbing
        let vc_tip = effective_cutting_speed_m_min(0.0, 12_000.0);
        assert_eq!(vc_tip, 0.0);
        let fz_ok = effective_chipload_mm_tooth(1200.0, 12_000.0, 2);
        assert!((fz_ok - 0.05).abs() < 1e-9);
        let tip_flags = classify_surface_cut(vc_tip, fz_ok, 1200.0, 1200.0, &alu);
        assert!(tip_flags.is_rubbing);
        assert!(!tip_flags.is_dwell);
        assert!(!tip_flags.is_speed_spike);

        // Optimal wall cut (D_eff = 6 mm, 12000 RPM -> Vc ≈ 226 m/min) is clean
        let vc_wall = effective_cutting_speed_m_min(6.0, 12_000.0);
        assert!(vc_wall > alu.recommended_sfm_range_m_min.0);
        let wall_flags = classify_surface_cut(vc_wall, fz_ok, 1200.0, 1200.0, &alu);
        assert!(!wall_flags.is_rubbing);
        assert!(!wall_flags.is_dwell);
        assert!(!wall_flags.is_speed_spike);

        // Dwell and speed-spike thresholds
        let dwell_flags = classify_surface_cut(vc_wall, fz_ok, 100.0, 1200.0, &alu);
        assert!(dwell_flags.is_dwell);
        let spike_flags = classify_surface_cut(vc_wall, fz_ok, 1800.0, 1200.0, &alu);
        assert!(spike_flags.is_speed_spike);
    }

    #[test]
    fn surface_finish_estimate_penalizes_coarse_stepover_and_rubbing() {
        let clean = SurfaceCutFlags::default();
        let fine = estimate_surface_finish(3.0, 0.25, 0.04, clean);
        let coarse = estimate_surface_finish(3.0, 1.2, 0.04, clean);
        let rubbed = estimate_surface_finish(
            3.0,
            0.25,
            0.04,
            SurfaceCutFlags {
                is_rubbing: true,
                ..clean
            },
        );
        assert!(coarse.estimated_cusp_um > fine.estimated_cusp_um);
        assert!(coarse.finish_score < fine.finish_score);
        assert!(rubbed.estimated_cusp_um > fine.estimated_cusp_um + 10.0);
        assert!(rubbed.finish_score < fine.finish_score);
        assert!((0.0..=1.0).contains(&fine.finish_score));
        assert!((0.0..=1.0).contains(&rubbed.finish_score));
    }
}
