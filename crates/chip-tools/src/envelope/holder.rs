//! Canonical tool holder / collet nut meridional geometry (`HolderProfile`),
//! shared across `chip-cam` clearance checks, `chip-stock` CPU/GPU sweep kernels,
//! `chip-gui` 3D viewport cutter meshes, and `chip-gui` 2D Tool Library schematics.

use super::{ProfileStation, ProfileZone};

/// Axial height (`mm`) of the cylindrical collet nut above `stickout_length_mm` before
/// the tapered holder cone begins.
pub const DEFAULT_HOLDER_NUT_HEIGHT_MM: f64 = 18.0;

/// Axial height (`mm`) of the tapered holder cone transitioning from `nut_radius_mm`
/// to `body_radius_mm`.
pub const DEFAULT_HOLDER_CONE_HEIGHT_MM: f64 = 10.0;

/// Finite visual extension (`mm`) of the upper holder body above `cone_z1_mm` used
/// strictly for 3D meshes and 2D schematics while collision queries extend to `+∞`.
pub const DEFAULT_HOLDER_VISUAL_BODY_HEIGHT_MM: f64 = 14.0;

/// Ratio of upper holder body radius to collet nut radius (`1.25×`).
pub const DEFAULT_HOLDER_BODY_TO_NUT_RATIO: f64 = 1.25;

/// Canonical revolved tool-holder / collet envelope above `stickout_length_mm` (`f64` mm).
///
/// Analytic collision profile (`z >= stickout_length_mm`, extending upward to `+∞`):
/// - `[stickout_length_mm, cone_z0_mm]`: cylindrical collet nut at `nut_radius_mm`
/// - `(cone_z0_mm, cone_z1_mm)`: linear cone from `nut_radius_mm` to `body_radius_mm`
/// - `[cone_z1_mm, +∞)`: upper holder/spindle body cylinder at `body_radius_mm`
///
/// Finite visual termination for 3D meshes and 2D schematics stops cleanly at
/// `visual_body_top_z_mm` with an exact flat step at `z = stickout_length_mm`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HolderProfile {
    pub stickout_length_mm: f64,
    pub nut_radius_mm: f64,
    pub body_radius_mm: f64,
    pub cone_z0_mm: f64,
    pub cone_z1_mm: f64,
    pub visual_body_top_z_mm: f64,
}

impl HolderProfile {
    /// Builds the canonical holder profile from shank radius and stickout length (`mm`).
    #[inline]
    pub fn from_shank_and_stickout(shank_radius_mm: f64, stickout_length_mm: f64) -> Self {
        let shank_r = shank_radius_mm.max(0.25);
        let stickout = stickout_length_mm.max(0.0);
        let nut_radius_mm = (shank_r * 2.2).max(12.0).max(shank_r + 4.0);
        let body_radius_mm = nut_radius_mm * DEFAULT_HOLDER_BODY_TO_NUT_RATIO;
        let cone_z0_mm = stickout + DEFAULT_HOLDER_NUT_HEIGHT_MM;
        let cone_z1_mm = cone_z0_mm + DEFAULT_HOLDER_CONE_HEIGHT_MM;
        let visual_body_top_z_mm = cone_z1_mm + DEFAULT_HOLDER_VISUAL_BODY_HEIGHT_MM;
        Self {
            stickout_length_mm: stickout,
            nut_radius_mm,
            body_radius_mm,
            cone_z0_mm,
            cone_z1_mm,
            visual_body_top_z_mm,
        }
    }

    /// Evaluates the exact holder radius (`mm`) at axial height `dz` above the cutter tip.
    ///
    /// Returns `None` for non-finite values or `dz < stickout_length_mm`, `nut_radius_mm` on
    /// `[stickout_length_mm, cone_z0_mm]`, linearly interpolated radius on
    /// `(cone_z0_mm, cone_z1_mm)`, and `body_radius_mm` for `dz >= cone_z1_mm` (extending to `+∞`).
    #[inline]
    pub fn radius_at_dz(&self, dz: f64) -> Option<f64> {
        if !dz.is_finite() || dz < self.stickout_length_mm {
            return None;
        }
        Some(self.clamped_radius_at_dz(dz))
    }

    /// Evaluates the holder radius at `dz`, clamping heights below `cone_z0_mm` to `nut_radius_mm`.
    #[inline]
    pub fn clamped_radius_at_dz(&self, dz: f64) -> f64 {
        if dz <= self.cone_z0_mm {
            self.nut_radius_mm
        } else if dz < self.cone_z1_mm {
            let span = (self.cone_z1_mm - self.cone_z0_mm).max(1e-6);
            let u = ((dz - self.cone_z0_mm) / span).clamp(0.0, 1.0);
            self.nut_radius_mm + (self.body_radius_mm - self.nut_radius_mm) * u
        } else {
            self.body_radius_mm
        }
    }

    /// Exact inverse of [`Self::radius_at_dz`]: returns the lowest axial height `dz >= stickout_length_mm`
    /// where the holder envelope reaches radial distance `r_eff` from the spindle axis.
    ///
    /// - `r_eff <= nut_radius_mm` => `Some(stickout_length_mm)`
    /// - `nut_radius_mm < r_eff <= body_radius_mm` => linear cone height in `(cone_z0_mm, cone_z1_mm]`
    /// - `r_eff > body_radius_mm` (or negative / non-finite) => `None`
    #[inline]
    pub fn min_dz_for_radius(&self, r_eff: f64) -> Option<f64> {
        if !r_eff.is_finite() || r_eff < 0.0 || r_eff > self.body_radius_mm + 1e-9 {
            return None;
        }
        if r_eff <= self.nut_radius_mm + 1e-9 {
            return Some(self.stickout_length_mm);
        }
        let dr = (self.body_radius_mm - self.nut_radius_mm).max(1e-9);
        let frac = ((r_eff - self.nut_radius_mm) / dr).clamp(0.0, 1.0);
        Some(self.cone_z0_mm + frac * (self.cone_z1_mm - self.cone_z0_mm))
    }

    /// Emits the canonical meridional half-profile stations for the holder starting with an exact
    /// flat step at `z = stickout_length_mm`:
    /// `(shank_top_r_mm, stickout) -> (nut_r, stickout) -> (nut_r, cone_z0) -> (body_r, cone_z1)
    ///  -> (body_r, visual_body_top_z) -> (0.0, visual_body_top_z)`
    /// tagged [`ProfileZone::Holder`].
    pub fn revolved_stations(&self, shank_top_r_mm: f64) -> Vec<ProfileStation> {
        let mut out = Vec::with_capacity(6);
        let push = |buf: &mut Vec<ProfileStation>, r: f64, z: f64| {
            let r = r.max(0.0);
            let z = z.max(0.0);
            if let Some(prev) = buf.last()
                && (r - prev.r_mm).hypot(z - prev.z_mm) <= 1e-7
            {
                return;
            }
            buf.push(ProfileStation {
                r_mm: r,
                z_mm: z,
                zone: ProfileZone::Holder,
            });
        };
        push(&mut out, shank_top_r_mm, self.stickout_length_mm);
        push(&mut out, self.nut_radius_mm, self.stickout_length_mm);
        push(&mut out, self.nut_radius_mm, self.cone_z0_mm);
        push(&mut out, self.body_radius_mm, self.cone_z1_mm);
        push(&mut out, self.body_radius_mm, self.visual_body_top_z_mm);
        push(&mut out, 0.0, self.visual_body_top_z_mm);
        out
    }

    /// Returns a copy of `self` axially shifted upward so `stickout_length_mm == new_stickout_mm`.
    #[inline]
    pub(super) fn shifted_to_stickout(&self, new_stickout_mm: f64) -> Self {
        let dz = new_stickout_mm - self.stickout_length_mm;
        Self {
            stickout_length_mm: new_stickout_mm,
            nut_radius_mm: self.nut_radius_mm,
            body_radius_mm: self.body_radius_mm,
            cone_z0_mm: self.cone_z0_mm + dz,
            cone_z1_mm: self.cone_z1_mm + dz,
            visual_body_top_z_mm: self.visual_body_top_z_mm + dz,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{ToolAssemblyEnvelope, default_starter_tool_library, starter_undercut_tools};

    #[test]
    fn holder_profile_radius_and_min_dz_are_exact_inverses() {
        let h = HolderProfile::from_shank_and_stickout(3.0, 24.0);
        assert!((h.nut_radius_mm - 12.0).abs() < 1e-9);
        assert!((h.body_radius_mm - 15.0).abs() < 1e-9);
        assert!((h.cone_z0_mm - 42.0).abs() < 1e-9);
        assert!((h.cone_z1_mm - 52.0).abs() < 1e-9);
        assert!((h.visual_body_top_z_mm - 66.0).abs() < 1e-9);

        assert!(h.radius_at_dz(23.999).is_none());
        assert_eq!(h.radius_at_dz(24.0), Some(12.0));
        assert_eq!(h.radius_at_dz(42.0), Some(12.0));
        assert!((h.radius_at_dz(47.0).unwrap() - 13.5).abs() < 1e-9);
        assert_eq!(h.radius_at_dz(52.0), Some(15.0));
        assert_eq!(h.radius_at_dz(250.0), Some(15.0));

        assert_eq!(h.min_dz_for_radius(0.0), Some(24.0));
        assert_eq!(h.min_dz_for_radius(12.0), Some(24.0));
        assert!((h.min_dz_for_radius(13.5).unwrap() - 47.0).abs() < 1e-9);
        assert!((h.min_dz_for_radius(15.0).unwrap() - 52.0).abs() < 1e-9);
        assert!(h.min_dz_for_radius(15.001).is_none());
        assert!(h.min_dz_for_radius(-0.1).is_none());
    }

    #[test]
    fn revolved_assembly_profile_has_flat_stickout_step_and_matches_envelope() {
        let mut tools = default_starter_tool_library().tools;
        tools.extend(starter_undercut_tools());
        for tool in &tools {
            let asm = ToolAssemblyEnvelope::from_tool(tool);
            let stations = asm.revolved_assembly_profile(24);
            let holder_stations: Vec<_> = stations
                .iter()
                .filter(|s| s.zone == ProfileZone::Holder)
                .collect();
            assert!(
                holder_stations.len() >= 5,
                "'{}' must emit canonical holder stations",
                tool.name
            );
            // Exact flat step at z = stickout_z: first two stations share z == stickout_z,
            // reaching full nut_radius_mm immediately with zero phantom 6 mm chamfer.
            let stickout_z = holder_stations[0].z_mm;
            assert!(
                (stickout_z - asm.stickout_length_mm).abs() <= 1e-6,
                "'{}': holder starts at z={stickout_z}, expected stickout {}",
                tool.name,
                asm.stickout_length_mm
            );
            assert!(
                (holder_stations[1].z_mm - stickout_z).abs() <= 1e-6
                    && (holder_stations[1].r_mm - asm.holder.nut_radius_mm).abs() <= 1e-6,
                "'{}': holder must step flat to nut_r={} at z={stickout_z}, got {:?}",
                tool.name,
                asm.holder.nut_radius_mm,
                holder_stations[1]
            );
            // Upper cone and body stations match ToolAssemblyEnvelope::radius_at_dz identically
            for st in &holder_stations[1..holder_stations.len() - 1] {
                let expected = asm.radius_at_dz(st.z_mm).unwrap();
                assert!(
                    (st.r_mm - expected).abs() <= 1e-6,
                    "'{}': holder station {:?} != analytic radius {expected}",
                    tool.name,
                    st
                );
            }
            // Top cap closes cleanly to axis r = 0 at visual_body_top_z_mm
            let last = holder_stations.last().unwrap();
            assert!(last.r_mm.abs() <= 1e-6);
            assert!((last.z_mm - asm.holder.visual_body_top_z_mm).abs() <= 1e-6);
        }
    }
}
