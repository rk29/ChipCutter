//! Shared canonical `f64` millimeter analytic cutter envelope (`AnalyticCutterEnvelope`)
//! used by `chip-cam` (3D Drop-Cutter / Push-Cutter contact), `chip-stock` / `chip-sim`
//! (Heightmap, Tri-Dexel, and Cylindrical stock removal & verification), and `chip-gui`
//! (2D Tool Library schematics & 3D viewport cutter meshes via [`AnalyticCutterEnvelope::revolved_profile`]).

mod holder;
mod profile;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::model::{CutterGeometry, Tool};

pub use holder::HolderProfile;
pub use profile::{ProfileExtent, ProfileStation, ProfileZone};

/// Canonical shape classification of an [`AnalyticCutterEnvelope`] in `f64` millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CutterEnvelopeShape {
    Flat {
        radius_mm: f64,
    },
    BullNose {
        flat_radius_mm: f64,
        corner_radius_mm: f64,
    },
    Ball {
        radius_mm: f64,
    },
    /// Tapered ball-nose endmill (`TaperedBallEndmill`) with exact tangent sphere-to-cone join.
    ///
    /// Under horizontal Minkowski disk dilation by `sr >= 0`, `flat_radius_mm = sr` and
    /// `upper_radius_mm` increases by `sr`, preserving exact `dz(0) = 0` and `C^1` tangency
    /// at `(flat_radius_mm + r_tan_mm, z_tan_mm)`.
    TaperedBall {
        flat_radius_mm: f64,
        ball_radius_mm: f64,
        upper_radius_mm: f64,
        taper_angle_rad: f64,
        tan_taper_angle: f64,
        z_tan_mm: f64,
        r_tan_mm: f64,
    },
    /// Conical tip (`ChamferMill` or `TwistDrill`).
    Conical {
        tip_radius_mm: f64,
        upper_radius_mm: f64,
        half_angle_rad: f64,
        tan_half_angle: f64,
    },
    /// Face / fly mill with optional corner radius and 45° outer lead bevel.
    Face {
        flat_radius_mm: f64,
        bottom_radius_mm: f64,
        outer_radius_mm: f64,
        corner_radius_mm: f64,
    },
    /// Non-monotonic relieved-neck V-tooth thread mill.
    ThreadMill {
        cutting_radius_mm: f64,
        neck_radius_mm: f64,
        neck_length_mm: f64,
        pitch_mm: f64,
        teeth_count: u32,
        thread_angle_deg: f64,
    },
    /// Non-monotonic relieved-neck spherical undercut cutter (`LollipopEndmill`).
    Lollipop {
        flat_radius_mm: f64,
        sphere_radius_mm: f64,
        neck_radius_mm: f64,
        neck_length_mm: f64,
        z_neck_join_mm: f64,
    },
    /// Non-monotonic relieved-neck horizontal disc / T-slot / keyway cutter (`SlotMill`).
    SlotMill {
        flat_radius_mm: f64,
        cutting_radius_mm: f64,
        cutting_thickness_mm: f64,
        corner_radius_mm: f64,
        neck_radius_mm: f64,
        neck_length_mm: f64,
    },
    /// Non-monotonic relieved-neck inverted conical dovetail cutter (`DovetailCutter`).
    Dovetail {
        bottom_radius_mm: f64,
        top_radius_mm: f64,
        cutting_height_mm: f64,
        side_angle_rad: f64,
        tan_side_angle: f64,
        corner_radius_mm: f64,
        neck_radius_mm: f64,
        neck_length_mm: f64,
    },
}

impl CutterEnvelopeShape {
    /// Computes the effective cutting contact diameter `D_eff(theta, dz)` (`mm`) where
    /// `contact_normal_z` is the axial cosine `|n · a|` between the workpiece surface normal
    /// and the stock-local spindle axis (`1.0` = flat bottom perpendicular to spindle, `0.0` =
    /// vertical wall parallel to spindle) and `contact_z_above_tip_mm` is the axial contact
    /// height `Δz >= 0` above the cutter tip (`mm`).
    #[inline]
    pub fn effective_contact_diameter_mm(
        &self,
        contact_normal_z: f64,
        contact_z_above_tip_mm: f64,
    ) -> f64 {
        let cos_theta = if contact_normal_z.is_finite() {
            contact_normal_z.abs().clamp(0.0, 1.0)
        } else {
            1.0
        };
        let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
        let dz = if contact_z_above_tip_mm.is_finite() {
            contact_z_above_tip_mm.max(0.0)
        } else {
            0.0
        };

        match *self {
            Self::Ball { radius_mm } => 2.0 * radius_mm.max(0.0) * sin_theta,
            Self::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
                ..
            } => {
                let r_flat = flat_radius_mm.max(0.0);
                let r_ball = ball_radius_mm.max(0.0);
                let r_upper = upper_radius_mm.max(r_flat);
                if dz <= z_tan_mm {
                    let r_sphere = (r_flat + r_ball * sin_theta).min(r_flat + r_tan_mm);
                    2.0 * r_sphere.min(r_upper)
                } else {
                    let r_join = r_flat + r_tan_mm;
                    let r_cone = (r_join + (dz - z_tan_mm) * tan_taper_angle.max(0.0))
                        .clamp(r_join.min(r_upper), r_upper);
                    2.0 * r_cone
                }
            }
            Self::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => {
                let r_flat = flat_radius_mm.max(0.0);
                let r_c = corner_radius_mm.max(0.0);
                2.0 * (r_flat + r_c * sin_theta)
            }
            Self::Conical {
                tip_radius_mm,
                upper_radius_mm,
                tan_half_angle,
                ..
            } => {
                let r_tip = tip_radius_mm.max(0.0);
                let r_upper = upper_radius_mm.max(r_tip);
                let r_dz = (r_tip + dz * tan_half_angle.max(0.0)).clamp(r_tip, r_upper);
                2.0 * r_dz
            }
            Self::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                ..
            } => 2.0 * (flat_radius_mm.max(0.0) + sphere_radius_mm.max(0.0) * sin_theta),
            Self::Flat { radius_mm } => 2.0 * radius_mm.max(0.0),
            Self::Face {
                outer_radius_mm, ..
            } => 2.0 * outer_radius_mm.max(0.0),
            Self::SlotMill {
                cutting_radius_mm, ..
            }
            | Self::ThreadMill {
                cutting_radius_mm, ..
            } => 2.0 * cutting_radius_mm.max(0.0),
            Self::Dovetail {
                bottom_radius_mm,
                top_radius_mm,
                cutting_height_mm,
                tan_side_angle,
                ..
            } => {
                let r_bot = bottom_radius_mm.max(0.0);
                let r_top = top_radius_mm.clamp(0.0, r_bot);
                if dz > 0.0 && dz <= cutting_height_mm {
                    let r_dz = (r_bot - dz / tan_side_angle.max(1e-6)).clamp(r_top, r_bot);
                    2.0 * r_dz
                } else {
                    2.0 * r_bot
                }
            }
        }
    }
}

/// Exact canonical `f64` millimeter analytic envelope covering all 11 [`CutterGeometry`] variants,
/// including exact horizontal Minkowski disk dilation for radial/axial stock-to-leave, reconciled
/// conical upper-radius bounds, tangent sphere-to-cone `TaperedBall` math, and non-monotonic
/// relieved-neck profiles (`ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnalyticCutterEnvelope {
    shape: CutterEnvelopeShape,
    cutting_radius_mm: f64,
    flute_length_mm: f64,
    overall_length_mm: f64,
    shank_radius_mm: f64,
    stock_radial_mm: f64,
    stock_axial_mm: f64,
}

impl AnalyticCutterEnvelope {
    /// Builds the exact analytic `f64` mm envelope for any of the 11 [`CutterGeometry`] variants.
    pub fn from_geometry(geom: &CutterGeometry) -> Self {
        let mut flute_length_mm = geom.flute_length_mm().max(0.1);
        let overall_length_mm = geom.overall_length_mm().max(flute_length_mm);
        let shank_radius_mm = (0.5 * geom.shank_diameter_mm()).max(0.25);

        let (cutting_radius_mm, shape) = match *geom {
            CutterGeometry::FlatEndmill { diameter_mm, .. } => {
                let r = (0.5 * diameter_mm).max(1e-4);
                (r, CutterEnvelopeShape::Flat { radius_mm: r })
            }
            CutterGeometry::BullNoseEndmill {
                diameter_mm,
                corner_radius_mm,
                ..
            } => {
                let r = (0.5 * diameter_mm).max(1e-4);
                let rc = corner_radius_mm.clamp(0.0, r);
                let flat_r = (r - rc).max(0.0);
                let shape = if rc <= 1e-6 {
                    CutterEnvelopeShape::Flat { radius_mm: r }
                } else if flat_r <= 1e-9 {
                    CutterEnvelopeShape::Ball { radius_mm: rc }
                } else {
                    CutterEnvelopeShape::BullNose {
                        flat_radius_mm: flat_r,
                        corner_radius_mm: rc,
                    }
                };
                (r, shape)
            }
            CutterGeometry::BallEndmill { diameter_mm, .. } => {
                let r = (0.5 * diameter_mm).max(1e-4);
                (r, CutterEnvelopeShape::Ball { radius_mm: r })
            }
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm,
                taper_angle_deg,
                ..
            } => {
                let r_ball = (0.5 * tip_diameter_mm).max(1e-4);
                let taper_angle_rad = taper_angle_deg.clamp(0.05, 85.0).to_radians();
                let (sin_a, cos_a) = taper_angle_rad.sin_cos();
                let tan_taper_angle = taper_angle_rad.tan().max(1e-6);
                let r_tan_mm = r_ball * cos_a;
                let z_tan_mm = r_ball * (1.0 - sin_a);
                let r_cap = shank_radius_mm.max(r_tan_mm);
                let upper_radius_mm = if flute_length_mm <= z_tan_mm {
                    (2.0 * r_ball * flute_length_mm - flute_length_mm * flute_length_mm)
                        .max(0.0)
                        .sqrt()
                        .min(r_cap)
                } else {
                    (r_tan_mm + (flute_length_mm - z_tan_mm) * tan_taper_angle).min(r_cap)
                }
                .max(1e-4);
                (
                    upper_radius_mm,
                    CutterEnvelopeShape::TaperedBall {
                        flat_radius_mm: 0.0,
                        ball_radius_mm: r_ball,
                        upper_radius_mm,
                        taper_angle_rad,
                        tan_taper_angle,
                        z_tan_mm,
                        r_tan_mm,
                    },
                )
            }
            CutterGeometry::ChamferMill {
                diameter_mm,
                tip_diameter_mm,
                included_angle_deg,
                ..
            } => {
                let r_nominal = (0.5 * diameter_mm).max(1e-4);
                let r_tip = (0.5 * tip_diameter_mm).clamp(0.0, r_nominal);
                let half_angle_rad = (0.5 * included_angle_deg).clamp(1.0, 89.5).to_radians();
                let tan_half_angle = half_angle_rad.tan().max(1e-6);
                let r_max_at_flute = r_tip + flute_length_mm * tan_half_angle;
                let r_upper = r_nominal.min(r_max_at_flute).max(r_tip.max(1e-4));
                (
                    r_upper,
                    CutterEnvelopeShape::Conical {
                        tip_radius_mm: r_tip,
                        upper_radius_mm: r_upper,
                        half_angle_rad,
                        tan_half_angle,
                    },
                )
            }
            CutterGeometry::TwistDrill {
                diameter_mm,
                point_angle_deg,
                ..
            } => {
                let r_nominal = (0.5 * diameter_mm).max(1e-4);
                let half_angle_rad = (0.5 * point_angle_deg).clamp(5.0, 89.5).to_radians();
                let tan_half_angle = half_angle_rad.tan().max(1e-6);
                let r_max_at_flute = flute_length_mm * tan_half_angle;
                let r_upper = r_nominal.min(r_max_at_flute).max(1e-4);
                (
                    r_upper,
                    CutterEnvelopeShape::Conical {
                        tip_radius_mm: 0.0,
                        upper_radius_mm: r_upper,
                        half_angle_rad,
                        tan_half_angle,
                    },
                )
            }
            CutterGeometry::FaceMill {
                cutting_diameter_mm,
                outside_diameter_mm,
                corner_radius_mm,
                ..
            } => {
                let bottom_r = (0.5 * cutting_diameter_mm).max(1e-4);
                let outer_r = (0.5 * outside_diameter_mm).max(bottom_r);
                let rc = corner_radius_mm.clamp(0.0, bottom_r);
                let flat_r = (bottom_r - rc).max(0.0);
                (
                    outer_r,
                    CutterEnvelopeShape::Face {
                        flat_radius_mm: flat_r,
                        bottom_radius_mm: bottom_r,
                        outer_radius_mm: outer_r,
                        corner_radius_mm: rc,
                    },
                )
            }
            CutterGeometry::ThreadMill {
                diameter_mm,
                neck_diameter_mm,
                neck_length_mm,
                pitch_mm,
                teeth_count,
                thread_angle_deg,
                ..
            } => {
                let r = (0.5 * diameter_mm).max(1e-4);
                let neck_r = (0.5 * neck_diameter_mm).clamp(0.02_f64.min(r), r);
                let neck_len = neck_length_mm.max(flute_length_mm);
                (
                    r,
                    CutterEnvelopeShape::ThreadMill {
                        cutting_radius_mm: r,
                        neck_radius_mm: neck_r,
                        neck_length_mm: neck_len,
                        pitch_mm: pitch_mm.max(0.05),
                        teeth_count: teeth_count.max(1),
                        thread_angle_deg: thread_angle_deg.clamp(29.0, 90.0),
                    },
                )
            }
            CutterGeometry::LollipopEndmill {
                diameter_mm,
                neck_diameter_mm,
                neck_length_mm,
                ..
            } => {
                let r = (0.5 * diameter_mm).max(1e-4);
                let neck_r = (0.5 * neck_diameter_mm).clamp(0.02_f64.min(r), r);
                let z_geom_join = r + (r * r - neck_r * neck_r).max(0.0).sqrt();
                let z_neck_join_mm = z_geom_join.min(flute_length_mm.max(r));
                flute_length_mm = z_neck_join_mm;
                let neck_len = neck_length_mm.max(z_neck_join_mm);
                (
                    r,
                    CutterEnvelopeShape::Lollipop {
                        flat_radius_mm: 0.0,
                        sphere_radius_mm: r,
                        neck_radius_mm: neck_r,
                        neck_length_mm: neck_len,
                        z_neck_join_mm,
                    },
                )
            }
            CutterGeometry::SlotMill {
                diameter_mm,
                cutting_thickness_mm,
                corner_radius_mm,
                neck_diameter_mm,
                neck_length_mm,
                ..
            } => {
                let r = (0.5 * diameter_mm).max(1e-4);
                let h = cutting_thickness_mm.max(0.05);
                let rc = corner_radius_mm.clamp(0.0, (0.5 * h).min(r));
                let flat_r = (r - rc).max(0.0);
                let neck_r = (0.5 * neck_diameter_mm).clamp(0.02_f64.min(r), r);
                let neck_len = neck_length_mm.max(h);
                flute_length_mm = h;
                (
                    r,
                    CutterEnvelopeShape::SlotMill {
                        flat_radius_mm: flat_r,
                        cutting_radius_mm: r,
                        cutting_thickness_mm: h,
                        corner_radius_mm: rc,
                        neck_radius_mm: neck_r,
                        neck_length_mm: neck_len,
                    },
                )
            }
            CutterGeometry::DovetailCutter {
                diameter_mm,
                side_angle_deg,
                cutting_height_mm,
                corner_radius_mm,
                neck_diameter_mm,
                neck_length_mm,
                ..
            } => {
                let r_bot = (0.5 * diameter_mm).max(1e-4);
                let h = cutting_height_mm.max(0.05);
                let rc = corner_radius_mm.clamp(0.0, (0.5 * h).min(r_bot));
                let angle_clamped = side_angle_deg.clamp(15.0, 85.0);
                let side_angle_rad = angle_clamped.to_radians();
                let tan_side_angle = side_angle_rad.tan().max(1e-6);
                let top_r = (0.5
                    * CutterGeometry::dovetail_top_diameter_mm(diameter_mm, angle_clamped, h, rc))
                .clamp(0.0, r_bot);
                let neck_r = (0.5 * neck_diameter_mm).clamp(0.02_f64.min(r_bot), r_bot);
                let neck_len = neck_length_mm.max(h);
                flute_length_mm = h;
                (
                    r_bot,
                    CutterEnvelopeShape::Dovetail {
                        bottom_radius_mm: r_bot,
                        top_radius_mm: top_r,
                        cutting_height_mm: h,
                        side_angle_rad,
                        tan_side_angle,
                        corner_radius_mm: rc,
                        neck_radius_mm: neck_r,
                        neck_length_mm: neck_len,
                    },
                )
            }
        };

        Self {
            shape,
            cutting_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_radius_mm,
            stock_radial_mm: 0.0,
            stock_axial_mm: 0.0,
        }
    }

    /// Returns a dilated copy of `self` folding radial stock-to-leave (`radial_mm >= 0`) via exact
    /// horizontal Minkowski disk dilation and recording axial stock-to-leave (`axial_mm >= 0`):
    /// - `Flat(R) ⊕ Disk(sr)` = `Flat(R + sr)`
    /// - `Ball(R) ⊕ Disk(sr)` = `BullNose(flat = sr, corner = R)` (preserves exact `dz(0) = 0` on flats)
    /// - `TaperedBall(flat, R, r_top, α) ⊕ Disk(sr)` = `TaperedBall(flat + sr, R, r_top + sr, α)`
    /// - `BullNose(r0, rc) ⊕ Disk(sr)` = `BullNose(r0 + sr, rc)`
    /// - `Conical(r0, r1, α) ⊕ Disk(sr)` = `Conical(r0 + sr, r1 + sr, α)`
    /// - `Face(r0, rb, ro, rc) ⊕ Disk(sr)` = `Face(r0 + sr, rb + sr, ro + sr, rc)`
    /// - `ThreadMill(R, Rn) ⊕ Disk(sr)` = `ThreadMill(R + sr, Rn + sr)`
    pub fn with_stock_allowance(&self, radial_mm: f64, axial_mm: f64) -> Self {
        let sr = radial_mm.max(0.0);
        let sz = axial_mm.max(0.0);
        if sr <= 0.0 && sz <= 0.0 {
            return *self;
        }

        let (cutting_radius_mm, shape) = match self.shape {
            CutterEnvelopeShape::Flat { radius_mm } => {
                let r = radius_mm + sr;
                (r, CutterEnvelopeShape::Flat { radius_mm: r })
            }
            CutterEnvelopeShape::Ball { radius_mm } => {
                let r_max = radius_mm + sr;
                let shape = if sr > 1e-9 {
                    CutterEnvelopeShape::BullNose {
                        flat_radius_mm: sr,
                        corner_radius_mm: radius_mm,
                    }
                } else {
                    CutterEnvelopeShape::Ball { radius_mm }
                };
                (r_max, shape)
            }
            CutterEnvelopeShape::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                taper_angle_rad,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
            } => {
                let new_upper = upper_radius_mm + sr;
                (
                    new_upper,
                    CutterEnvelopeShape::TaperedBall {
                        flat_radius_mm: flat_radius_mm + sr,
                        ball_radius_mm,
                        upper_radius_mm: new_upper,
                        taper_angle_rad,
                        tan_taper_angle,
                        z_tan_mm,
                        r_tan_mm,
                    },
                )
            }
            CutterEnvelopeShape::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => {
                let new_flat = flat_radius_mm + sr;
                (
                    new_flat + corner_radius_mm,
                    CutterEnvelopeShape::BullNose {
                        flat_radius_mm: new_flat,
                        corner_radius_mm,
                    },
                )
            }
            CutterEnvelopeShape::Conical {
                tip_radius_mm,
                upper_radius_mm,
                half_angle_rad,
                tan_half_angle,
            } => {
                let new_upper = upper_radius_mm + sr;
                (
                    new_upper,
                    CutterEnvelopeShape::Conical {
                        tip_radius_mm: tip_radius_mm + sr,
                        upper_radius_mm: new_upper,
                        half_angle_rad,
                        tan_half_angle,
                    },
                )
            }
            CutterEnvelopeShape::Face {
                flat_radius_mm,
                bottom_radius_mm,
                outer_radius_mm,
                corner_radius_mm,
            } => {
                let new_outer = outer_radius_mm + sr;
                (
                    new_outer,
                    CutterEnvelopeShape::Face {
                        flat_radius_mm: flat_radius_mm + sr,
                        bottom_radius_mm: bottom_radius_mm + sr,
                        outer_radius_mm: new_outer,
                        corner_radius_mm,
                    },
                )
            }
            CutterEnvelopeShape::ThreadMill {
                cutting_radius_mm,
                neck_radius_mm,
                neck_length_mm,
                pitch_mm,
                teeth_count,
                thread_angle_deg,
            } => {
                let new_cut = cutting_radius_mm + sr;
                (
                    new_cut,
                    CutterEnvelopeShape::ThreadMill {
                        cutting_radius_mm: new_cut,
                        neck_radius_mm: neck_radius_mm + sr,
                        neck_length_mm,
                        pitch_mm,
                        teeth_count,
                        thread_angle_deg,
                    },
                )
            }
            CutterEnvelopeShape::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                neck_radius_mm,
                neck_length_mm,
                z_neck_join_mm,
            } => {
                let new_flat = flat_radius_mm + sr;
                (
                    new_flat + sphere_radius_mm,
                    CutterEnvelopeShape::Lollipop {
                        flat_radius_mm: new_flat,
                        sphere_radius_mm,
                        neck_radius_mm: neck_radius_mm + sr,
                        neck_length_mm,
                        z_neck_join_mm,
                    },
                )
            }
            CutterEnvelopeShape::SlotMill {
                flat_radius_mm,
                cutting_radius_mm,
                cutting_thickness_mm,
                corner_radius_mm,
                neck_radius_mm,
                neck_length_mm,
            } => {
                let new_cut = cutting_radius_mm + sr;
                (
                    new_cut,
                    CutterEnvelopeShape::SlotMill {
                        flat_radius_mm: flat_radius_mm + sr,
                        cutting_radius_mm: new_cut,
                        cutting_thickness_mm,
                        corner_radius_mm,
                        neck_radius_mm: neck_radius_mm + sr,
                        neck_length_mm,
                    },
                )
            }
            CutterEnvelopeShape::Dovetail {
                bottom_radius_mm,
                top_radius_mm,
                cutting_height_mm,
                side_angle_rad,
                tan_side_angle,
                corner_radius_mm,
                neck_radius_mm,
                neck_length_mm,
            } => {
                let new_bot = bottom_radius_mm + sr;
                (
                    new_bot,
                    CutterEnvelopeShape::Dovetail {
                        bottom_radius_mm: new_bot,
                        top_radius_mm: top_radius_mm + sr,
                        cutting_height_mm,
                        side_angle_rad,
                        tan_side_angle,
                        corner_radius_mm,
                        neck_radius_mm: neck_radius_mm + sr,
                        neck_length_mm,
                    },
                )
            }
        };

        Self {
            shape,
            cutting_radius_mm,
            flute_length_mm: self.flute_length_mm,
            overall_length_mm: self.overall_length_mm,
            shank_radius_mm: self.shank_radius_mm + sr,
            stock_radial_mm: self.stock_radial_mm + sr,
            stock_axial_mm: self.stock_axial_mm + sz,
        }
    }

    /// Returns a radially shrunk copy of `self` (`shrink_mm >= 0`) used for grazing-tolerant
    /// overhang checks so flush vertical walls and modeled hole cylinders do not false-trigger.
    pub fn with_radial_shrink(&self, shrink_mm: f64) -> Self {
        let s = shrink_mm.max(0.0);
        if s <= 1e-9 {
            return *self;
        }
        let (cutting_radius_mm, shape) = match self.shape {
            CutterEnvelopeShape::Flat { radius_mm } => {
                let r = (radius_mm - s).max(0.05);
                (r, CutterEnvelopeShape::Flat { radius_mm: r })
            }
            CutterEnvelopeShape::Ball { radius_mm } => {
                let r = (radius_mm - s).max(0.05);
                (r, CutterEnvelopeShape::Ball { radius_mm: r })
            }
            CutterEnvelopeShape::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                taper_angle_rad,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
            } => {
                let (new_flat, new_ball, new_r_tan, new_z_tan) = if flat_radius_mm >= s {
                    (flat_radius_mm - s, ball_radius_mm, r_tan_mm, z_tan_mm)
                } else {
                    let rem = s - flat_radius_mm;
                    let nb = (ball_radius_mm - rem).max(0.05);
                    let (sin_a, cos_a) = taper_angle_rad.sin_cos();
                    (0.0, nb, nb * cos_a, nb * (1.0 - sin_a))
                };
                let r_max_flute = new_flat
                    + new_r_tan
                    + (self.flute_length_mm - new_z_tan).max(0.0) * tan_taper_angle;
                let new_upper = (upper_radius_mm - s).max(0.05).min(r_max_flute.max(0.05));
                (
                    new_upper,
                    CutterEnvelopeShape::TaperedBall {
                        flat_radius_mm: new_flat,
                        ball_radius_mm: new_ball,
                        upper_radius_mm: new_upper,
                        taper_angle_rad,
                        tan_taper_angle,
                        z_tan_mm: new_z_tan,
                        r_tan_mm: new_r_tan,
                    },
                )
            }
            CutterEnvelopeShape::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => {
                if flat_radius_mm >= s {
                    let new_flat = flat_radius_mm - s;
                    (
                        new_flat + corner_radius_mm,
                        CutterEnvelopeShape::BullNose {
                            flat_radius_mm: new_flat,
                            corner_radius_mm,
                        },
                    )
                } else {
                    let rem = s - flat_radius_mm;
                    let r = (corner_radius_mm - rem).max(0.05);
                    (r, CutterEnvelopeShape::Ball { radius_mm: r })
                }
            }
            CutterEnvelopeShape::Conical {
                tip_radius_mm,
                upper_radius_mm,
                half_angle_rad,
                tan_half_angle,
            } => {
                let new_upper = (upper_radius_mm - s).max(0.05);
                let new_tip = (tip_radius_mm - s).max(0.0).min(new_upper);
                (
                    new_upper,
                    CutterEnvelopeShape::Conical {
                        tip_radius_mm: new_tip,
                        upper_radius_mm: new_upper,
                        half_angle_rad,
                        tan_half_angle,
                    },
                )
            }
            CutterEnvelopeShape::Face {
                flat_radius_mm,
                bottom_radius_mm,
                outer_radius_mm,
                corner_radius_mm,
            } => {
                let new_outer = (outer_radius_mm - s).max(0.05);
                let new_bottom = (bottom_radius_mm - s).max(0.05).min(new_outer);
                let new_flat = (flat_radius_mm - s).max(0.0).min(new_bottom);
                let new_rc = corner_radius_mm.min(new_bottom - new_flat).max(0.0);
                (
                    new_outer,
                    CutterEnvelopeShape::Face {
                        flat_radius_mm: new_flat,
                        bottom_radius_mm: new_bottom,
                        outer_radius_mm: new_outer,
                        corner_radius_mm: new_rc,
                    },
                )
            }
            CutterEnvelopeShape::ThreadMill {
                cutting_radius_mm,
                neck_radius_mm,
                neck_length_mm,
                pitch_mm,
                teeth_count,
                thread_angle_deg,
            } => {
                let new_cut = (cutting_radius_mm - s).max(0.05);
                let new_neck = (neck_radius_mm - s).max(0.05).min(new_cut);
                (
                    new_cut,
                    CutterEnvelopeShape::ThreadMill {
                        cutting_radius_mm: new_cut,
                        neck_radius_mm: new_neck,
                        neck_length_mm,
                        pitch_mm,
                        teeth_count,
                        thread_angle_deg,
                    },
                )
            }
            CutterEnvelopeShape::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                neck_radius_mm,
                neck_length_mm,
                z_neck_join_mm,
            } => {
                let (new_flat, new_sphere) = if flat_radius_mm >= s {
                    (flat_radius_mm - s, sphere_radius_mm)
                } else {
                    (0.0, (sphere_radius_mm - (s - flat_radius_mm)).max(0.05))
                };
                let new_cut = new_flat + new_sphere;
                let new_neck = (neck_radius_mm - s).max(0.05).min(new_cut);
                (
                    new_cut,
                    CutterEnvelopeShape::Lollipop {
                        flat_radius_mm: new_flat,
                        sphere_radius_mm: new_sphere,
                        neck_radius_mm: new_neck,
                        neck_length_mm,
                        z_neck_join_mm,
                    },
                )
            }
            CutterEnvelopeShape::SlotMill {
                flat_radius_mm,
                cutting_radius_mm,
                cutting_thickness_mm,
                corner_radius_mm,
                neck_radius_mm,
                neck_length_mm,
            } => {
                let new_cut = (cutting_radius_mm - s).max(0.05);
                let new_flat = (flat_radius_mm - s).max(0.0).min(new_cut);
                let new_rc = corner_radius_mm.min(new_cut - new_flat).max(0.0);
                let new_neck = (neck_radius_mm - s).max(0.05).min(new_cut);
                (
                    new_cut,
                    CutterEnvelopeShape::SlotMill {
                        flat_radius_mm: new_flat,
                        cutting_radius_mm: new_cut,
                        cutting_thickness_mm,
                        corner_radius_mm: new_rc,
                        neck_radius_mm: new_neck,
                        neck_length_mm,
                    },
                )
            }
            CutterEnvelopeShape::Dovetail {
                bottom_radius_mm,
                top_radius_mm,
                cutting_height_mm,
                side_angle_rad,
                tan_side_angle,
                corner_radius_mm,
                neck_radius_mm,
                neck_length_mm,
            } => {
                let new_bot = (bottom_radius_mm - s).max(0.05);
                let new_top = (top_radius_mm - s).max(0.05).min(new_bot);
                let new_neck = (neck_radius_mm - s).max(0.05).min(new_top);
                let new_rc = corner_radius_mm.min(new_bot).max(0.0);
                (
                    new_bot,
                    CutterEnvelopeShape::Dovetail {
                        bottom_radius_mm: new_bot,
                        top_radius_mm: new_top,
                        cutting_height_mm,
                        side_angle_rad,
                        tan_side_angle,
                        corner_radius_mm: new_rc,
                        neck_radius_mm: new_neck,
                        neck_length_mm,
                    },
                )
            }
        };

        Self {
            shape,
            cutting_radius_mm,
            flute_length_mm: self.flute_length_mm,
            overall_length_mm: self.overall_length_mm,
            shank_radius_mm: (self.shank_radius_mm - s).max(0.05),
            stock_radial_mm: (self.stock_radial_mm - s).max(0.0),
            stock_axial_mm: self.stock_axial_mm,
        }
    }

    #[inline]
    pub const fn shape(&self) -> CutterEnvelopeShape {
        self.shape
    }

    /// Computes the effective cutting contact diameter `D_eff(theta, dz)` (`mm`) for surface
    /// cutting-speed evaluation (`Vc_eff = π * D_eff * RPM / 1000`).
    #[inline]
    pub fn effective_contact_diameter_mm(
        &self,
        contact_normal_z: f64,
        contact_z_above_tip_mm: f64,
    ) -> f64 {
        self.shape
            .effective_contact_diameter_mm(contact_normal_z, contact_z_above_tip_mm)
    }

    /// Maximum horizontal cutting envelope radius (`mm`), including any radial stock allowance.
    #[inline]
    pub const fn cutting_radius_mm(&self) -> f64 {
        self.cutting_radius_mm
    }

    #[inline]
    pub const fn flute_length_mm(&self) -> f64 {
        self.flute_length_mm
    }

    #[inline]
    pub const fn overall_length_mm(&self) -> f64 {
        self.overall_length_mm
    }

    #[inline]
    pub const fn shank_radius_mm(&self) -> f64 {
        self.shank_radius_mm
    }

    #[inline]
    pub const fn stock_radial_mm(&self) -> f64 {
        self.stock_radial_mm
    }

    #[inline]
    pub const fn stock_axial_mm(&self) -> f64 {
        self.stock_axial_mm
    }

    #[inline]
    pub const fn is_thread_mill(&self) -> bool {
        matches!(self.shape, CutterEnvelopeShape::ThreadMill { .. })
    }

    /// Returns `true` for non-monotonic undercut cutters with a relieved cylindrical neck
    /// (`ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`).
    #[inline]
    pub const fn has_relieved_neck(&self) -> bool {
        matches!(
            self.shape,
            CutterEnvelopeShape::ThreadMill { .. }
                | CutterEnvelopeShape::Lollipop { .. }
                | CutterEnvelopeShape::SlotMill { .. }
                | CutterEnvelopeShape::Dovetail { .. }
        )
    }

    /// Returns `true` for bounded-head relieved-neck undercut cutters (`Lollipop`, `SlotMill`,
    /// `Dovetail`) whose single continuous cutting head occupies `[dz_lo(r), dz_hi(r)]`.
    #[inline]
    pub const fn has_bounded_undercut_head(&self) -> bool {
        matches!(
            self.shape,
            CutterEnvelopeShape::Lollipop { .. }
                | CutterEnvelopeShape::SlotMill { .. }
                | CutterEnvelopeShape::Dovetail { .. }
        )
    }

    /// Relieved neck radius (`mm`) for relieved-neck undercut cutters; equals `cutting_radius_mm`
    /// for monotonic cutters.
    #[inline]
    pub const fn neck_radius_mm(&self) -> f64 {
        match self.shape {
            CutterEnvelopeShape::ThreadMill { neck_radius_mm, .. }
            | CutterEnvelopeShape::Lollipop { neck_radius_mm, .. }
            | CutterEnvelopeShape::SlotMill { neck_radius_mm, .. }
            | CutterEnvelopeShape::Dovetail { neck_radius_mm, .. } => neck_radius_mm,
            _ => self.cutting_radius_mm,
        }
    }

    /// Usable relieved-neck reach (`mm`) for relieved-neck cutters; equals `flute_length_mm`
    /// for monotonic cutters.
    #[inline]
    pub const fn effective_reach_mm(&self) -> f64 {
        match self.shape {
            CutterEnvelopeShape::ThreadMill { neck_length_mm, .. }
            | CutterEnvelopeShape::Lollipop { neck_length_mm, .. }
            | CutterEnvelopeShape::SlotMill { neck_length_mm, .. }
            | CutterEnvelopeShape::Dovetail { neck_length_mm, .. } => neck_length_mm,
            _ => self.flute_length_mm,
        }
    }

    /// Height above the cutter tip (`mm`) over which the cutter radius expands from tip to `cutting_radius_mm`.
    #[inline]
    pub fn tip_profile_height_mm(&self) -> f64 {
        match self.shape {
            CutterEnvelopeShape::Flat { .. } => 0.0,
            CutterEnvelopeShape::Ball { radius_mm } => radius_mm.min(self.flute_length_mm),
            CutterEnvelopeShape::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
                ..
            } => {
                let r_join = flat_radius_mm + r_tan_mm;
                if upper_radius_mm <= r_join {
                    let dr = (upper_radius_mm - flat_radius_mm).clamp(0.0, ball_radius_mm);
                    (ball_radius_mm - (ball_radius_mm * ball_radius_mm - dr * dr).max(0.0).sqrt())
                        .min(self.flute_length_mm)
                } else {
                    (z_tan_mm + (upper_radius_mm - r_join) / tan_taper_angle.max(1e-9))
                        .min(self.flute_length_mm)
                }
            }
            CutterEnvelopeShape::BullNose {
                corner_radius_mm, ..
            } => corner_radius_mm.min(self.flute_length_mm),
            CutterEnvelopeShape::Conical {
                tip_radius_mm,
                upper_radius_mm,
                tan_half_angle,
                ..
            } => ((upper_radius_mm - tip_radius_mm).max(0.0) / tan_half_angle.max(1e-9))
                .min(self.flute_length_mm),
            CutterEnvelopeShape::Face {
                bottom_radius_mm,
                outer_radius_mm,
                corner_radius_mm,
                ..
            } => (corner_radius_mm + (outer_radius_mm - bottom_radius_mm).max(0.0))
                .min(self.flute_length_mm),
            CutterEnvelopeShape::ThreadMill { .. } => 0.0,
            CutterEnvelopeShape::Lollipop {
                sphere_radius_mm, ..
            } => sphere_radius_mm,
            CutterEnvelopeShape::SlotMill {
                corner_radius_mm, ..
            }
            | CutterEnvelopeShape::Dovetail {
                corner_radius_mm, ..
            } => corner_radius_mm,
        }
    }

    /// Returns `cot(α) = 1 / tan(α)` when the cutter has a conical flute flank
    /// (`ChamferMill`, `TwistDrill`, or `TaperedBallEndmill`), or `None` otherwise.
    #[inline]
    pub fn conical_slope_cot(&self) -> Option<f64> {
        match self.shape {
            CutterEnvelopeShape::Conical { tan_half_angle, .. } => {
                Some(1.0 / tan_half_angle.max(1e-6))
            }
            CutterEnvelopeShape::TaperedBall {
                tan_taper_angle, ..
            } => Some(1.0 / tan_taper_angle.max(1e-6)),
            _ => None,
        }
    }

    /// Returns `(z_start, tooth_step, n_teeth, tan_half_angle)` describing the periodic V-tooth
    /// cutting band of a [`CutterGeometry::ThreadMill`] within `z ∈ [0, flute_length_mm]`.
    #[inline]
    pub fn thread_mill_tooth_band_params(&self) -> (f64, f64, u32, f64) {
        match self.shape {
            CutterEnvelopeShape::ThreadMill {
                pitch_mm,
                teeth_count,
                thread_angle_deg,
                ..
            } => {
                let n = teeth_count.max(1);
                let lf = self.flute_length_mm.max(1e-4);
                let pitch = pitch_mm.max(0.05);
                let tooth_step = if n == 1 {
                    lf
                } else if (n as f64) * pitch <= lf + 1e-6 {
                    pitch
                } else {
                    lf / (n as f64)
                };
                let band_h = (n as f64) * tooth_step;
                let z_start = 0.5 * (lf - band_h).max(0.0);
                let half_rad = (0.5 * thread_angle_deg.clamp(29.0, 90.0)).to_radians();
                let tan_half = half_rad.tan().max(1e-6);
                (z_start, tooth_step, n, tan_half)
            }
            _ => (0.0, self.flute_length_mm.max(1e-4), 1, 1.0),
        }
    }

    /// Evaluates the V-tooth radial envelope `R_tooth(z_local)` inside `[0, flute_length_mm]`
    /// for a [`CutterGeometry::ThreadMill`], clamped to `[neck_radius_mm, cutting_radius_mm]`.
    /// For non-thread-mill cutters, returns `cutting_radius_mm`.
    #[inline]
    pub fn thread_mill_tooth_radius_at_z(&self, z_local: f64) -> f64 {
        let CutterEnvelopeShape::ThreadMill {
            cutting_radius_mm,
            neck_radius_mm,
            ..
        } = self.shape
        else {
            return self.cutting_radius_mm;
        };
        let (z_start, tooth_step, n, tan_half) = self.thread_mill_tooth_band_params();
        let band_h = (n as f64) * tooth_step;
        if z_local < z_start - 1e-9 || z_local > z_start + band_h + 1e-9 {
            return neck_radius_mm;
        }
        let local = (z_local - z_start).clamp(0.0, band_h);
        let idx = ((local / tooth_step).floor() as u32).min(n - 1);
        let z_crest = z_start + (idx as f64 + 0.5) * tooth_step;
        let dz_from_crest = (z_local - z_crest).abs();
        let r_flank = cutting_radius_mm - dz_from_crest / tan_half;
        r_flank.clamp(neck_radius_mm, cutting_radius_mm)
    }

    /// Evaluates axial offset `dz >= 0` from the cutter tip `(0, 0, 0)` to the lower cutting
    /// envelope at radial distance `r_mm` (`0 <= r_mm <= cutting_radius_mm`).
    /// Returns `None` if `r_mm` is non-finite, negative, or exceeds `cutting_radius_mm + 1e-9`.
    #[inline]
    pub fn profile_dz_at_radius(&self, r_mm: f64) -> Option<f64> {
        if !r_mm.is_finite() || r_mm < 0.0 || r_mm > self.cutting_radius_mm + 1e-9 {
            return None;
        }
        let r = r_mm.min(self.cutting_radius_mm);
        let dz = match self.shape {
            CutterEnvelopeShape::Flat { .. } => 0.0,
            CutterEnvelopeShape::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => {
                if r <= flat_radius_mm || corner_radius_mm <= 1e-9 {
                    0.0
                } else {
                    let dr = (r - flat_radius_mm).min(corner_radius_mm);
                    corner_radius_mm
                        - (corner_radius_mm * corner_radius_mm - dr * dr)
                            .max(0.0)
                            .sqrt()
                }
            }
            CutterEnvelopeShape::Ball { radius_mm } => {
                let rc = r.min(radius_mm);
                radius_mm - (radius_mm * radius_mm - rc * rc).max(0.0).sqrt()
            }
            CutterEnvelopeShape::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
                ..
            } => {
                if r <= flat_radius_mm {
                    0.0
                } else {
                    let r_join = flat_radius_mm + r_tan_mm;
                    if r <= r_join {
                        let dr = (r - flat_radius_mm).min(ball_radius_mm);
                        (ball_radius_mm
                            - (ball_radius_mm * ball_radius_mm - dr * dr).max(0.0).sqrt())
                        .min(self.flute_length_mm)
                    } else {
                        (z_tan_mm + (r - r_join) / tan_taper_angle).min(self.flute_length_mm)
                    }
                }
            }
            CutterEnvelopeShape::Conical {
                tip_radius_mm,
                tan_half_angle,
                ..
            } => {
                if r <= tip_radius_mm {
                    0.0
                } else {
                    ((r - tip_radius_mm) / tan_half_angle).min(self.flute_length_mm)
                }
            }
            CutterEnvelopeShape::Face {
                flat_radius_mm,
                bottom_radius_mm,
                corner_radius_mm,
                ..
            } => {
                if r <= flat_radius_mm {
                    0.0
                } else if r <= bottom_radius_mm {
                    if corner_radius_mm <= 1e-9 {
                        0.0
                    } else {
                        let dr = (r - flat_radius_mm).min(corner_radius_mm);
                        corner_radius_mm
                            - (corner_radius_mm * corner_radius_mm - dr * dr)
                                .max(0.0)
                                .sqrt()
                    }
                } else {
                    corner_radius_mm + (r - bottom_radius_mm)
                }
            }
            CutterEnvelopeShape::ThreadMill {
                cutting_radius_mm,
                neck_radius_mm,
                ..
            } => {
                if r <= neck_radius_mm {
                    0.0
                } else {
                    let (z_start, tooth_step, _n, tan_half) = self.thread_mill_tooth_band_params();
                    let z_first_crest = z_start + 0.5 * tooth_step;
                    (z_first_crest - (cutting_radius_mm - r).max(0.0) * tan_half).max(0.0)
                }
            }
            CutterEnvelopeShape::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                ..
            } => {
                if r <= flat_radius_mm {
                    0.0
                } else {
                    let dr = (r - flat_radius_mm).min(sphere_radius_mm);
                    sphere_radius_mm
                        - (sphere_radius_mm * sphere_radius_mm - dr * dr)
                            .max(0.0)
                            .sqrt()
                }
            }
            CutterEnvelopeShape::SlotMill {
                flat_radius_mm,
                corner_radius_mm,
                ..
            } => {
                if r <= flat_radius_mm || corner_radius_mm <= 1e-9 {
                    0.0
                } else {
                    let dr = (r - flat_radius_mm).min(corner_radius_mm);
                    corner_radius_mm
                        - (corner_radius_mm * corner_radius_mm - dr * dr)
                            .max(0.0)
                            .sqrt()
                }
            }
            CutterEnvelopeShape::Dovetail {
                bottom_radius_mm,
                corner_radius_mm,
                ..
            } => {
                let r_c = (bottom_radius_mm - corner_radius_mm).max(0.0);
                if r <= r_c || corner_radius_mm <= 1e-9 {
                    0.0
                } else {
                    let dr = (r - r_c).min(corner_radius_mm);
                    corner_radius_mm
                        - (corner_radius_mm * corner_radius_mm - dr * dr)
                            .max(0.0)
                            .sqrt()
                }
            }
        };
        Some(dz)
    }

    /// Evaluates the exact bounded axial cutting interval `(dz_lo, dz_hi)` above the cutter tip
    /// `(0, 0, 0)` at radial distance `r_mm` (`0 <= r_mm <= cutting_radius_mm`).
    ///
    /// - Monotonic cutters (`Flat`, `BullNose`, `Ball`, `TaperedBall`, `Conical`, `Face`): returns
    ///   `(profile_dz_at_radius(r), flute_length_mm)`.
    /// - Bounded undercut cutters (`Lollipop`, `SlotMill`, `Dovetail`): returns the exact bounded
    ///   cutting-head span `[dz_lo(r), dz_hi(r)]` leaving overhanging roofs above `dz_hi` intact.
    /// - `ThreadMill`: returns the bounding interval spanning its V-tooth band at radius `r`
    ///   (use [`Self::push_thread_mill_axial_intervals_at_radius`] for individual multi-tooth bands).
    #[inline]
    pub fn cutting_z_interval_at_radius(&self, r_mm: f64) -> Option<(f64, f64)> {
        if !r_mm.is_finite() || r_mm < 0.0 || r_mm > self.cutting_radius_mm + 1e-9 {
            return None;
        }
        let r = r_mm.min(self.cutting_radius_mm);
        match self.shape {
            CutterEnvelopeShape::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                z_neck_join_mm,
                ..
            } => {
                if r <= flat_radius_mm {
                    Some((0.0, z_neck_join_mm))
                } else {
                    let dr = (r - flat_radius_mm).min(sphere_radius_mm);
                    let half_h = (sphere_radius_mm * sphere_radius_mm - dr * dr)
                        .max(0.0)
                        .sqrt();
                    let dz_lo = (sphere_radius_mm - half_h).max(0.0);
                    let dz_hi = (sphere_radius_mm + half_h).min(z_neck_join_mm);
                    Some((dz_lo, dz_hi.max(dz_lo)))
                }
            }
            CutterEnvelopeShape::SlotMill {
                flat_radius_mm,
                cutting_thickness_mm,
                corner_radius_mm,
                ..
            } => {
                let dz_lo = if r <= flat_radius_mm || corner_radius_mm <= 1e-9 {
                    0.0
                } else {
                    let dr = (r - flat_radius_mm).min(corner_radius_mm);
                    corner_radius_mm
                        - (corner_radius_mm * corner_radius_mm - dr * dr)
                            .max(0.0)
                            .sqrt()
                };
                let dz_hi = (cutting_thickness_mm - dz_lo).max(dz_lo);
                Some((dz_lo, dz_hi))
            }
            CutterEnvelopeShape::Dovetail {
                bottom_radius_mm,
                cutting_height_mm,
                side_angle_rad,
                tan_side_angle,
                corner_radius_mm,
                ..
            } => {
                if corner_radius_mm <= 1e-9 {
                    let dz_hi =
                        ((bottom_radius_mm - r) * tan_side_angle).clamp(0.0, cutting_height_mm);
                    Some((0.0, dz_hi))
                } else {
                    let r_c = (bottom_radius_mm - corner_radius_mm).max(0.0);
                    let dz_lo = if r <= r_c {
                        0.0
                    } else {
                        let dr = (r - r_c).min(corner_radius_mm);
                        corner_radius_mm
                            - (corner_radius_mm * corner_radius_mm - dr * dr)
                                .max(0.0)
                                .sqrt()
                    };
                    let (sin_a, cos_a) = side_angle_rad.sin_cos();
                    let r_tan = r_c + corner_radius_mm * sin_a;
                    let dz_hi = if r >= r_tan {
                        let dr = (r - r_c).min(corner_radius_mm);
                        (corner_radius_mm
                            + (corner_radius_mm * corner_radius_mm - dr * dr)
                                .max(0.0)
                                .sqrt())
                        .min(cutting_height_mm)
                    } else {
                        (corner_radius_mm
                            + (corner_radius_mm - (r - r_c) * sin_a) / cos_a.max(1e-6))
                        .clamp(dz_lo, cutting_height_mm)
                    };
                    Some((dz_lo, dz_hi.max(dz_lo)))
                }
            }
            CutterEnvelopeShape::ThreadMill {
                cutting_radius_mm,
                neck_radius_mm,
                ..
            } => {
                if r <= neck_radius_mm {
                    Some((0.0, self.flute_length_mm))
                } else {
                    let (z_start, tooth_step, n, tan_half) = self.thread_mill_tooth_band_params();
                    let half_w = (cutting_radius_mm - r).max(0.0) * tan_half;
                    let lo = (z_start + 0.5 * tooth_step - half_w).max(z_start);
                    let last_lo = z_start + ((n - 1) as f64) * tooth_step;
                    let hi = (last_lo + 0.5 * tooth_step + half_w).min(last_lo + tooth_step);
                    (hi >= lo - 1e-9).then_some((lo, hi.max(lo)))
                }
            }
            _ => {
                let dz_lo = self.profile_dz_at_radius(r)?;
                Some((dz_lo, self.flute_length_mm.max(dz_lo)))
            }
        }
    }

    /// Evaluates the exact cutting-head horizontal radius `r(dz)` strictly within the cutting
    /// head axial range `dz ∈ [0, flute_length_mm]`. Returns `None` outside the cutting head
    /// (including in the non-cutting relieved neck or shank zones).
    #[inline]
    pub fn cutting_radius_at_dz(&self, dz_mm: f64) -> Option<f64> {
        if !dz_mm.is_finite() || dz_mm < -1e-9 || dz_mm > self.flute_length_mm + 1e-9 {
            return None;
        }
        let dz = dz_mm.clamp(0.0, self.flute_length_mm);
        let r = match self.shape {
            CutterEnvelopeShape::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                z_neck_join_mm,
                ..
            } => {
                if dz > z_neck_join_mm + 1e-9 {
                    return None;
                }
                (flat_radius_mm + (2.0 * sphere_radius_mm * dz - dz * dz).max(0.0).sqrt())
                    .min(self.cutting_radius_mm)
            }
            CutterEnvelopeShape::SlotMill {
                flat_radius_mm,
                cutting_radius_mm,
                cutting_thickness_mm,
                corner_radius_mm,
                ..
            } => {
                if dz > cutting_thickness_mm + 1e-9 {
                    return None;
                }
                if corner_radius_mm > 1e-9 && dz < corner_radius_mm {
                    (flat_radius_mm + (2.0 * corner_radius_mm * dz - dz * dz).max(0.0).sqrt())
                        .min(cutting_radius_mm)
                } else if corner_radius_mm > 1e-9 && dz > cutting_thickness_mm - corner_radius_mm {
                    let dtop = (cutting_thickness_mm - dz).max(0.0);
                    (flat_radius_mm
                        + (2.0 * corner_radius_mm * dtop - dtop * dtop)
                            .max(0.0)
                            .sqrt())
                    .min(cutting_radius_mm)
                } else {
                    cutting_radius_mm
                }
            }
            CutterEnvelopeShape::Dovetail {
                bottom_radius_mm,
                top_radius_mm,
                cutting_height_mm,
                side_angle_rad,
                tan_side_angle,
                corner_radius_mm,
                ..
            } => {
                if dz > cutting_height_mm + 1e-9 {
                    return None;
                }
                if corner_radius_mm <= 1e-9 {
                    (bottom_radius_mm - dz / tan_side_angle).clamp(top_radius_mm, bottom_radius_mm)
                } else {
                    let (sin_a, cos_a) = side_angle_rad.sin_cos();
                    let r_c = (bottom_radius_mm - corner_radius_mm).max(0.0);
                    let z_tan = corner_radius_mm * (1.0 + cos_a);
                    if dz <= z_tan {
                        let d = dz - corner_radius_mm;
                        (r_c + (corner_radius_mm * corner_radius_mm - d * d)
                            .max(0.0)
                            .sqrt())
                        .min(bottom_radius_mm)
                    } else {
                        let r_tan = r_c + corner_radius_mm * sin_a;
                        (r_tan - (dz - z_tan) / tan_side_angle)
                            .clamp(top_radius_mm, bottom_radius_mm)
                    }
                }
            }
            CutterEnvelopeShape::ThreadMill { .. } => self.thread_mill_tooth_radius_at_z(dz),
            _ => return self.radius_at_dz(dz),
        };
        Some(r.max(0.0))
    }

    /// Evaluates the full revolved assembly radius `R(dz)` at axial height `dz_mm >= 0` above the
    /// cutter tip across the cutting head `[0, flute_length_mm]`, relieved neck
    /// `(flute_length_mm, neck_length_mm]` (for relieved-neck cutters), and cylindrical shank above.
    #[inline]
    pub fn assembly_radius_at_dz(&self, dz_mm: f64) -> Option<f64> {
        if !dz_mm.is_finite() || dz_mm < -1e-9 {
            return None;
        }
        let dz = dz_mm.max(0.0);
        if dz <= self.flute_length_mm + 1e-9 {
            return self.cutting_radius_at_dz(dz);
        }
        if self.has_relieved_neck() && dz <= self.effective_reach_mm() + 1e-9 {
            return Some(self.neck_radius_mm());
        }
        Some(self.shank_radius_mm)
    }

    /// Evaluates the exact cutting envelope radius `r(dz) >= 0` at axial height `dz_mm >= 0` above
    /// the cutter tip `(0, 0, 0)` (exact inverse of [`Self::profile_dz_at_radius`]).
    ///
    /// Returns `None` if `dz_mm` is non-finite or `< -1e-9`. For relieved-neck cutters
    /// (`ThreadMill`, `Lollipop`, `SlotMill`, `Dovetail`), returns the cutting-head radius in
    /// `[0, flute_length_mm]`, `neck_radius_mm` along `(flute_length_mm, neck_length_mm]`, and
    /// `shank_radius_mm` above `neck_length_mm`.
    #[inline]
    pub fn radius_at_dz(&self, dz_mm: f64) -> Option<f64> {
        if !dz_mm.is_finite() || dz_mm < -1e-9 {
            return None;
        }
        let dz = dz_mm.max(0.0);
        let r = match self.shape {
            CutterEnvelopeShape::Flat { radius_mm } => radius_mm,
            CutterEnvelopeShape::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => {
                if corner_radius_mm <= 1e-9 || dz >= corner_radius_mm {
                    flat_radius_mm + corner_radius_mm
                } else {
                    (flat_radius_mm + (2.0 * corner_radius_mm * dz - dz * dz).max(0.0).sqrt())
                        .min(self.cutting_radius_mm)
                }
            }
            CutterEnvelopeShape::Ball { radius_mm } => {
                if dz >= radius_mm {
                    radius_mm
                } else {
                    (2.0 * radius_mm * dz - dz * dz)
                        .max(0.0)
                        .sqrt()
                        .min(self.cutting_radius_mm)
                }
            }
            CutterEnvelopeShape::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
                ..
            } => {
                if dz <= z_tan_mm {
                    (flat_radius_mm + (2.0 * ball_radius_mm * dz - dz * dz).max(0.0).sqrt())
                        .min(upper_radius_mm)
                } else {
                    (flat_radius_mm + r_tan_mm + (dz - z_tan_mm) * tan_taper_angle)
                        .min(upper_radius_mm)
                }
            }
            CutterEnvelopeShape::Conical {
                tip_radius_mm,
                upper_radius_mm,
                tan_half_angle,
                ..
            } => (tip_radius_mm + dz * tan_half_angle).min(upper_radius_mm),
            CutterEnvelopeShape::Face {
                flat_radius_mm,
                bottom_radius_mm,
                outer_radius_mm,
                corner_radius_mm,
            } => {
                if dz < corner_radius_mm && corner_radius_mm > 1e-9 {
                    (flat_radius_mm + (2.0 * corner_radius_mm * dz - dz * dz).max(0.0).sqrt())
                        .min(bottom_radius_mm)
                } else {
                    (bottom_radius_mm + (dz - corner_radius_mm)).min(outer_radius_mm)
                }
            }
            CutterEnvelopeShape::ThreadMill { .. }
            | CutterEnvelopeShape::Lollipop { .. }
            | CutterEnvelopeShape::SlotMill { .. }
            | CutterEnvelopeShape::Dovetail { .. } => {
                return self.assembly_radius_at_dz(dz);
            }
        };
        Some(r.max(0.0))
    }

    /// Evaluates the height-dependent cutter radius `R(z_local)` at axial height `z_local` above
    /// the cutter tip within `[0, overall_length_mm]`, supporting non-monotonic undercut profiles
    /// such as relieved-neck thread mills, lollipops, slot mills, and dovetail cutters.
    #[inline]
    pub fn cutter_radius_at_z(&self, z_local: f64) -> Option<f64> {
        let max_z = self.overall_length_mm.max(self.effective_reach_mm());
        self.cutter_radius_at_z_within(z_local, max_z)
    }

    /// Evaluates the height-dependent cutter radius `R(z_local)` clipped to `[0, max_z_mm]`
    /// (e.g., `stickout_length_mm` when verifying a mounted tool assembly):
    /// - `[0, flute_length_mm]`: cutting-tooth / cutting-head envelope
    /// - `(flute_length_mm, neck_length_mm]`: relieved neck for relieved-neck undercut cutters
    /// - `(effective_reach_mm, max_z_mm]`: cylindrical shank (`shank_radius_mm`)
    #[inline]
    pub fn cutter_radius_at_z_within(&self, z_local: f64, max_z_mm: f64) -> Option<f64> {
        let max_z = max_z_mm.max(self.effective_reach_mm());
        if !z_local.is_finite() || z_local < -1e-9 || z_local > max_z + 1e-9 {
            return None;
        }
        let z = z_local.clamp(0.0, max_z);
        self.assembly_radius_at_dz(z)
    }

    /// Appends exact local axial intervals `(dz_lo, dz_hi)` where a [`CutterGeometry::ThreadMill`]
    /// occupies radial distance `r_mm` from the spindle axis (non-monotonic undercut support):
    /// - `r_mm > cutting_radius_mm`: pushes nothing
    /// - `r_mm <= neck_radius_mm`: pushes `(0.0, neck_length_mm)` (core + relieved neck)
    /// - `neck_radius_mm < r_mm <= cutting_radius_mm`: pushes one V-tooth interval per tooth.
    #[inline]
    pub fn push_thread_mill_axial_intervals_at_radius(&self, r_mm: f64, out: &mut Vec<(f64, f64)>) {
        let CutterEnvelopeShape::ThreadMill {
            cutting_radius_mm,
            neck_radius_mm,
            neck_length_mm,
            ..
        } = self.shape
        else {
            return;
        };
        if !r_mm.is_finite() || r_mm < 0.0 || r_mm > cutting_radius_mm + 1e-9 {
            return;
        }
        if r_mm <= neck_radius_mm + 1e-9 {
            out.push((0.0, neck_length_mm));
            return;
        }
        let (z_start, tooth_step, n, tan_half) = self.thread_mill_tooth_band_params();
        let half_w = (cutting_radius_mm - r_mm).max(0.0) * tan_half;
        for k in 0..n {
            let z_k_lo = z_start + (k as f64) * tooth_step;
            let z_k_hi = z_k_lo + tooth_step;
            let z_crest = z_k_lo + 0.5 * tooth_step;
            let lo = (z_crest - half_w).max(z_k_lo);
            let hi = (z_crest + half_w).min(z_k_hi);
            if hi > lo + 1e-9 {
                out.push((lo, hi));
            }
        }
    }

    /// Returns all exact local axial intervals `(dz_lo, dz_hi)` where a [`CutterGeometry::ThreadMill`]
    /// occupies radial distance `r_mm` from the spindle axis.
    pub fn thread_mill_axial_intervals_at_radius(&self, r_mm: f64) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        self.push_thread_mill_axial_intervals_at_radius(r_mm, &mut out);
        out
    }
}

/// Physical portion of the revolved cutter assembly (flutes, non-cutting shank/neck, or collet/holder).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolAssemblyPart {
    Flute,
    Shank,
    Holder,
}

impl ToolAssemblyPart {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Flute => "Cutter flutes",
            Self::Shank => "Non-cutting shank",
            Self::Holder => "Holder/collet",
        }
    }
}

/// Canonical full revolved tool assembly envelope (cutting flutes, relieved neck, non-cutting
/// shank, collet nut, tapered holder body, effective non-rubbing reach, and plunge limits)
/// shared across `chip-cam`, `chip-stock`, and `chip-sim`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolAssemblyEnvelope {
    pub envelope: AnalyticCutterEnvelope,
    pub holder: HolderProfile,
    pub stickout_length_mm: f64,
    pub holder_nut_radius_mm: f64,
    pub holder_body_radius_mm: f64,
    pub holder_cone_z0: f64,
    pub holder_cone_z1: f64,
    pub effective_non_rubbing_reach_mm: f64,
    pub is_center_cutting: bool,
    pub max_safe_plunge_depth_mm: f64,
}

impl ToolAssemblyEnvelope {
    /// Builds the canonical revolved assembly envelope for `tool` (`nut_r = max(shank_r * 2.2, 12.0, shank_r + 4.0)`).
    pub fn from_tool(tool: &Tool) -> Self {
        let envelope = AnalyticCutterEnvelope::from_geometry(&tool.geometry);
        let flute_length_mm = envelope.flute_length_mm();
        let stickout_length_mm = tool.stickout_length_mm.max(flute_length_mm);
        let holder =
            HolderProfile::from_shank_and_stickout(envelope.shank_radius_mm(), stickout_length_mm);
        let holder_nut_radius_mm = holder.nut_radius_mm;
        let holder_body_radius_mm = holder.body_radius_mm;
        let holder_cone_z0 = holder.cone_z0_mm;
        let holder_cone_z1 = holder.cone_z1_mm;

        let raw_flute = tool.geometry.flute_length_mm().max(0.0);
        let raw_stickout = tool.stickout_length_mm.max(raw_flute);
        let d_cut = tool.geometry.cutting_diameter_mm();
        let effective_non_rubbing_reach_mm = match tool.geometry {
            CutterGeometry::ThreadMill {
                neck_diameter_mm,
                neck_length_mm,
                ..
            }
            | CutterGeometry::LollipopEndmill {
                neck_diameter_mm,
                neck_length_mm,
                ..
            }
            | CutterGeometry::SlotMill {
                neck_diameter_mm,
                neck_length_mm,
                ..
            }
            | CutterGeometry::DovetailCutter {
                neck_diameter_mm,
                neck_length_mm,
                ..
            } => {
                if neck_diameter_mm + 1e-3 < d_cut {
                    neck_length_mm.max(raw_flute).min(raw_stickout)
                } else {
                    raw_flute
                }
            }
            _ => {
                let shank = tool.geometry.shank_diameter_mm();
                if shank > 0.0 && shank + 1e-3 < d_cut {
                    raw_stickout
                } else {
                    raw_flute
                }
            }
        };

        let (is_center_cutting, max_safe_plunge_depth_mm) = match tool.geometry {
            CutterGeometry::FlatEndmill { diameter_mm, .. }
            | CutterGeometry::BullNoseEndmill { diameter_mm, .. }
            | CutterGeometry::BallEndmill { diameter_mm, .. } => {
                (true, (1.5 * diameter_mm).min(flute_length_mm))
            }
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm, ..
            } => (true, (1.5 * tip_diameter_mm).min(flute_length_mm)),
            CutterGeometry::LollipopEndmill { diameter_mm, .. } => {
                (true, (0.5 * diameter_mm).min(flute_length_mm))
            }
            CutterGeometry::ChamferMill { .. } | CutterGeometry::TwistDrill { .. } => {
                (true, flute_length_mm)
            }
            CutterGeometry::FaceMill { .. }
            | CutterGeometry::ThreadMill { .. }
            | CutterGeometry::SlotMill { .. }
            | CutterGeometry::DovetailCutter { .. } => (false, 0.0),
        };

        Self {
            envelope,
            holder,
            stickout_length_mm,
            holder_nut_radius_mm,
            holder_body_radius_mm,
            holder_cone_z0,
            holder_cone_z1,
            effective_non_rubbing_reach_mm,
            is_center_cutting,
            max_safe_plunge_depth_mm,
        }
    }

    #[inline]
    pub const fn cutting_radius_mm(&self) -> f64 {
        self.envelope.cutting_radius_mm()
    }

    #[inline]
    pub const fn flute_length_mm(&self) -> f64 {
        self.envelope.flute_length_mm()
    }

    #[inline]
    pub const fn overall_length_mm(&self) -> f64 {
        self.envelope.overall_length_mm()
    }

    #[inline]
    pub const fn shank_radius_mm(&self) -> f64 {
        self.envelope.shank_radius_mm()
    }

    #[inline]
    pub const fn neck_radius_mm(&self) -> f64 {
        self.envelope.neck_radius_mm()
    }

    #[inline]
    pub fn neck_length_mm(&self) -> f64 {
        self.envelope.effective_reach_mm()
    }

    #[inline]
    pub const fn is_thread_mill(&self) -> bool {
        self.envelope.is_thread_mill()
    }

    #[inline]
    pub const fn has_relieved_neck(&self) -> bool {
        self.envelope.has_relieved_neck()
    }

    #[inline]
    pub const fn has_bounded_undercut_head(&self) -> bool {
        self.envelope.has_bounded_undercut_head()
    }

    #[inline]
    pub fn max_assembly_radius_mm(&self) -> f64 {
        self.cutting_radius_mm()
            .max(self.shank_radius_mm())
            .max(self.holder_body_radius_mm)
    }

    /// Evaluates the collet nut / tapered holder cone radius at `dz >= stickout_length_mm`.
    #[inline]
    pub fn holder_radius_at_dz(&self, dz: f64) -> f64 {
        self.holder.clamped_radius_at_dz(dz)
    }

    /// Generates the canonical full-assembly revolved half-profile `(r_mm, z_mm, zone)` combining
    /// the exposed cutter flutes/neck/shank up to `stickout_length_mm` with the canonical
    /// [`HolderProfile`] stations (`ProfileZone::Holder`) starting cleanly at `stickout_length_mm`.
    pub fn revolved_assembly_profile(&self, arc_segments: usize) -> Vec<ProfileStation> {
        let mut stations = self.envelope.revolved_profile(
            ProfileExtent::Stickout {
                stickout_length_mm: self.stickout_length_mm,
            },
            arc_segments,
        );
        let (top_r, top_z) = stations
            .last()
            .map_or((self.shank_radius_mm(), self.stickout_length_mm), |st| {
                (st.r_mm, st.z_mm)
            });
        let holder = if top_z > self.holder.stickout_length_mm + 1e-6 {
            self.holder.shifted_to_stickout(top_z)
        } else {
            self.holder
        };
        stations.extend(holder.revolved_stations(top_r));
        stations
    }

    /// Evaluates the full revolved assembly radius at axial height `dz >= 0` above the cutter tip,
    /// spanning cutting flutes, relieved neck, non-cutting shank, collet nut, and tapered holder cone.
    #[inline]
    pub fn radius_at_dz(&self, dz: f64) -> Option<f64> {
        if !dz.is_finite() || dz < -1e-9 {
            return None;
        }
        let z = dz.max(0.0);
        if z < self.stickout_length_mm {
            self.envelope.assembly_radius_at_dz(z)
        } else {
            self.holder.radius_at_dz(z)
        }
    }

    /// Returns the lowest axial height `dz >= 0` above the tip where the assembly reaches radial
    /// distance `r_eff` from the spindle axis, paired with the corresponding [`ToolAssemblyPart`].
    #[inline]
    pub fn min_dz_and_part_for_radius(&self, r_eff: f64) -> Option<(f64, ToolAssemblyPart)> {
        if !r_eff.is_finite() || r_eff < 0.0 {
            return None;
        }
        if r_eff <= self.cutting_radius_mm() + 1e-9
            && let Some(dz) = self.envelope.profile_dz_at_radius(r_eff)
        {
            return Some((dz, ToolAssemblyPart::Flute));
        }
        if self.stickout_length_mm > self.flute_length_mm() + 1e-6
            && r_eff <= self.shank_radius_mm() + 1e-9
        {
            let shank_z = if self.has_relieved_neck() {
                if r_eff <= self.neck_radius_mm() + 1e-9 {
                    self.flute_length_mm()
                } else {
                    self.neck_length_mm()
                }
            } else {
                self.flute_length_mm()
            };
            return Some((shank_z, ToolAssemblyPart::Shank));
        }
        self.holder
            .min_dz_for_radius(r_eff)
            .map(|dz| (dz, ToolAssemblyPart::Holder))
    }
}
