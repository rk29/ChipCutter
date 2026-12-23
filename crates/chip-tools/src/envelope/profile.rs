//! Canonical revolved half-profile generator (`AnalyticCutterEnvelope::revolved_profile`)
//! shared by both 2D Tool Library schematics and 3D viewport cutter meshes.

use std::f64::consts::FRAC_PI_2;

use super::{AnalyticCutterEnvelope, CutterEnvelopeShape};

/// Axial functional zone of a revolved cutter profile station.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProfileZone {
    /// Active cutting flute / cutting head geometry (`z in [0, flute_length_mm]`).
    Cutting,
    /// Relieved non-cutting neck (`z in (flute_length_mm, neck_length_mm]`) for undercut cutters.
    Neck,
    /// Non-cutting shank and shoulder transition above the flutes or relieved neck.
    Shank,
    /// Collet nut, tapered holder cone, and upper holder body above `stickout_length_mm`.
    Holder,
}

/// Single `(r_mm, z_mm)` station along a revolved cutter half-profile (`tip = (0, 0)`, axis = `+Z`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProfileStation {
    pub r_mm: f64,
    pub z_mm: f64,
    pub zone: ProfileZone,
}

/// Axial upper extent of a revolved cutter profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProfileExtent {
    /// Full cutter overall length (`overall_length_mm`), used by 2D Tool Library schematics.
    OverallLength,
    /// Exposed stickout below collet/holder (`stickout_length_mm`), used by 3D viewport meshes.
    Stickout { stickout_length_mm: f64 },
}

#[inline]
fn push_station(out: &mut Vec<ProfileStation>, r_mm: f64, z_mm: f64, zone: ProfileZone) {
    let r = r_mm.max(0.0);
    let z = z_mm.max(0.0);
    if let Some(prev) = out.last()
        && prev.zone == zone
        && (r - prev.r_mm).hypot(z - prev.z_mm) <= 1e-7
    {
        return;
    }
    out.push(ProfileStation {
        r_mm: r,
        z_mm: z,
        zone,
    });
}

fn append_monotonic_shank(
    out: &mut Vec<ProfileStation>,
    r_flute_top: f64,
    flute_top_z: f64,
    shank_radius_mm: f64,
    top_z: f64,
) {
    if top_z <= flute_top_z + 1e-6 {
        return;
    }
    push_station(out, r_flute_top, flute_top_z, ProfileZone::Shank);
    if (shank_radius_mm - r_flute_top).abs() > 1e-5 {
        let avail = (top_z - flute_top_z).max(0.0);
        let taper_h = ((shank_radius_mm - r_flute_top).abs() * 1.2)
            .min(2.5)
            .min(avail);
        push_station(
            out,
            shank_radius_mm,
            flute_top_z + taper_h,
            ProfileZone::Shank,
        );
    }
    push_station(out, shank_radius_mm, top_z, ProfileZone::Shank);
}

fn append_relieved_neck_and_shank(
    out: &mut Vec<ProfileStation>,
    neck_radius_mm: f64,
    head_top_z: f64,
    neck_length_mm: f64,
    shank_radius_mm: f64,
    top_z: f64,
) {
    let neck_top_z = neck_length_mm.max(head_top_z).min(top_z);
    if neck_top_z > head_top_z + 1e-6 {
        push_station(out, neck_radius_mm, head_top_z, ProfileZone::Neck);
        push_station(out, neck_radius_mm, neck_top_z, ProfileZone::Neck);
    }
    if top_z > neck_top_z + 1e-6 {
        push_station(out, neck_radius_mm, neck_top_z, ProfileZone::Shank);
        if (shank_radius_mm - neck_radius_mm).abs() > 1e-5 {
            let avail = (top_z - neck_top_z).max(0.0);
            let taper_h = ((shank_radius_mm - neck_radius_mm).abs() * 1.2)
                .clamp(0.4, 2.5)
                .min(avail);
            push_station(
                out,
                shank_radius_mm,
                neck_top_z + taper_h,
                ProfileZone::Shank,
            );
        }
        push_station(out, shank_radius_mm, top_z, ProfileZone::Shank);
    }
}

impl AnalyticCutterEnvelope {
    /// Generates the canonical ordered revolved half-profile `(r_mm, z_mm, zone)` from tip
    /// `(0, 0)` up to `extent`, covering all 11 [`crate::CutterGeometry`] shapes with exact
    /// sharp/tangent corners and smooth non-cutting shoulder/shank transitions.
    pub fn revolved_profile(
        &self,
        extent: ProfileExtent,
        arc_segments: usize,
    ) -> Vec<ProfileStation> {
        let arc_segs = arc_segments.clamp(4, 64);
        let top_z = match extent {
            ProfileExtent::OverallLength => self.overall_length_mm,
            ProfileExtent::Stickout { stickout_length_mm } => {
                stickout_length_mm.max(self.effective_reach_mm())
            }
        }
        .max(self.flute_length_mm);

        let mut out = Vec::with_capacity(arc_segs + 16);

        match self.shape {
            CutterEnvelopeShape::Flat { radius_mm } => {
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                push_station(&mut out, radius_mm, 0.0, ProfileZone::Cutting);
                push_station(
                    &mut out,
                    radius_mm,
                    self.flute_length_mm,
                    ProfileZone::Cutting,
                );
                append_monotonic_shank(
                    &mut out,
                    radius_mm,
                    self.flute_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => {
                let r_outer = flat_radius_mm + corner_radius_mm;
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                if flat_radius_mm > 1e-6 {
                    push_station(&mut out, flat_radius_mm, 0.0, ProfileZone::Cutting);
                }
                if corner_radius_mm > 1e-6 {
                    let z_arc_top = corner_radius_mm.min(self.flute_length_mm);
                    let theta_hi = if self.flute_length_mm >= corner_radius_mm {
                        0.0
                    } else {
                        ((z_arc_top - corner_radius_mm) / corner_radius_mm)
                            .clamp(-1.0, 1.0)
                            .asin()
                    };
                    for i in 1..=arc_segs {
                        let u = i as f64 / arc_segs as f64;
                        let th = -FRAC_PI_2 + (theta_hi + FRAC_PI_2) * u;
                        let (s, c) = th.sin_cos();
                        let r = flat_radius_mm + corner_radius_mm * c;
                        let z = (corner_radius_mm * (1.0 + s)).clamp(0.0, self.flute_length_mm);
                        push_station(&mut out, r, z, ProfileZone::Cutting);
                    }
                } else {
                    push_station(&mut out, r_outer, 0.0, ProfileZone::Cutting);
                }
                let r_flute_top = if self.flute_length_mm > corner_radius_mm + 1e-6 {
                    push_station(
                        &mut out,
                        r_outer,
                        self.flute_length_mm,
                        ProfileZone::Cutting,
                    );
                    r_outer
                } else {
                    out.last().map_or(r_outer, |st| st.r_mm)
                };
                append_monotonic_shank(
                    &mut out,
                    r_flute_top,
                    self.flute_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::Ball { radius_mm } => {
                let z_arc_top = radius_mm.min(self.flute_length_mm);
                let theta_hi = if self.flute_length_mm >= radius_mm {
                    0.0
                } else {
                    ((z_arc_top - radius_mm) / radius_mm)
                        .clamp(-1.0, 1.0)
                        .asin()
                };
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                for i in 1..=arc_segs {
                    let u = i as f64 / arc_segs as f64;
                    let th = -FRAC_PI_2 + (theta_hi + FRAC_PI_2) * u;
                    let (s, c) = th.sin_cos();
                    let r = if i == arc_segs && self.flute_length_mm >= radius_mm {
                        radius_mm
                    } else {
                        radius_mm * c
                    };
                    let z = if i == arc_segs && self.flute_length_mm >= radius_mm {
                        radius_mm
                    } else {
                        (radius_mm * (1.0 + s)).clamp(0.0, self.flute_length_mm)
                    };
                    push_station(&mut out, r, z, ProfileZone::Cutting);
                }
                let r_flute_top = if self.flute_length_mm > radius_mm + 1e-6 {
                    push_station(
                        &mut out,
                        radius_mm,
                        self.flute_length_mm,
                        ProfileZone::Cutting,
                    );
                    radius_mm
                } else {
                    out.last().map_or(radius_mm, |st| st.r_mm)
                };
                append_monotonic_shank(
                    &mut out,
                    r_flute_top,
                    self.flute_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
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
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                if flat_radius_mm > 1e-6 {
                    push_station(&mut out, flat_radius_mm, 0.0, ProfileZone::Cutting);
                }
                let reaches_tan = self.flute_length_mm >= z_tan_mm - 1e-9;
                let theta_hi = if reaches_tan {
                    -taper_angle_rad
                } else {
                    ((self.flute_length_mm - ball_radius_mm) / ball_radius_mm)
                        .clamp(-1.0, 1.0)
                        .asin()
                };
                let r_join = flat_radius_mm + r_tan_mm;
                for i in 1..=arc_segs {
                    if i == arc_segs && reaches_tan {
                        push_station(
                            &mut out,
                            r_join.min(upper_radius_mm),
                            z_tan_mm.min(self.flute_length_mm),
                            ProfileZone::Cutting,
                        );
                    } else {
                        let u = i as f64 / arc_segs as f64;
                        let th = -FRAC_PI_2 + (theta_hi + FRAC_PI_2) * u;
                        let (s, c) = th.sin_cos();
                        let r = (flat_radius_mm + ball_radius_mm * c).min(upper_radius_mm);
                        let z = (ball_radius_mm * (1.0 + s)).clamp(0.0, self.flute_length_mm);
                        push_station(&mut out, r, z, ProfileZone::Cutting);
                    }
                }
                if reaches_tan && upper_radius_mm > r_join + 1e-9 {
                    let z_cone_top = (z_tan_mm
                        + (upper_radius_mm - r_join) / tan_taper_angle.max(1e-9))
                    .min(self.flute_length_mm);
                    push_station(&mut out, upper_radius_mm, z_cone_top, ProfileZone::Cutting);
                    if self.flute_length_mm > z_cone_top + 1e-6 {
                        push_station(
                            &mut out,
                            upper_radius_mm,
                            self.flute_length_mm,
                            ProfileZone::Cutting,
                        );
                    }
                } else if self.flute_length_mm > z_tan_mm + 1e-6 {
                    push_station(
                        &mut out,
                        upper_radius_mm,
                        self.flute_length_mm,
                        ProfileZone::Cutting,
                    );
                }
                let r_flute_top = out.last().map_or(upper_radius_mm, |st| st.r_mm);
                append_monotonic_shank(
                    &mut out,
                    r_flute_top,
                    self.flute_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::Conical {
                tip_radius_mm,
                upper_radius_mm,
                tan_half_angle,
                ..
            } => {
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                if tip_radius_mm > 1e-9 {
                    push_station(&mut out, tip_radius_mm, 0.0, ProfileZone::Cutting);
                }
                let z_cone_top = ((upper_radius_mm - tip_radius_mm).max(0.0)
                    / tan_half_angle.max(1e-9))
                .min(self.flute_length_mm);
                push_station(&mut out, upper_radius_mm, z_cone_top, ProfileZone::Cutting);
                if self.flute_length_mm > z_cone_top + 1e-6 {
                    push_station(
                        &mut out,
                        upper_radius_mm,
                        self.flute_length_mm,
                        ProfileZone::Cutting,
                    );
                }
                append_monotonic_shank(
                    &mut out,
                    upper_radius_mm,
                    self.flute_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::Face {
                flat_radius_mm,
                bottom_radius_mm,
                outer_radius_mm,
                corner_radius_mm,
            } => {
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                if flat_radius_mm > 1e-6 {
                    push_station(&mut out, flat_radius_mm, 0.0, ProfileZone::Cutting);
                }
                if corner_radius_mm > 1e-6 {
                    let z_arc_top = corner_radius_mm.min(self.flute_length_mm);
                    let theta_hi = if self.flute_length_mm >= corner_radius_mm {
                        0.0
                    } else {
                        ((z_arc_top - corner_radius_mm) / corner_radius_mm)
                            .clamp(-1.0, 1.0)
                            .asin()
                    };
                    for i in 1..=arc_segs {
                        let u = i as f64 / arc_segs as f64;
                        let th = -FRAC_PI_2 + (theta_hi + FRAC_PI_2) * u;
                        let (s, c) = th.sin_cos();
                        let r = (flat_radius_mm + corner_radius_mm * c).min(bottom_radius_mm);
                        let z = (corner_radius_mm * (1.0 + s)).clamp(0.0, self.flute_length_mm);
                        push_station(&mut out, r, z, ProfileZone::Cutting);
                    }
                } else if bottom_radius_mm > flat_radius_mm + 1e-6 {
                    push_station(&mut out, bottom_radius_mm, 0.0, ProfileZone::Cutting);
                }
                if outer_radius_mm > bottom_radius_mm + 1e-6
                    && self.flute_length_mm > corner_radius_mm + 1e-6
                {
                    let z_outer = (corner_radius_mm + (outer_radius_mm - bottom_radius_mm))
                        .min(self.flute_length_mm);
                    let r_outer = (bottom_radius_mm + (z_outer - corner_radius_mm).max(0.0))
                        .min(outer_radius_mm);
                    push_station(&mut out, r_outer, z_outer, ProfileZone::Cutting);
                }
                let r_flute_top = out.last().map_or(outer_radius_mm, |st| st.r_mm);
                let z_last = out.last().map_or(0.0, |st| st.z_mm);
                if self.flute_length_mm > z_last + 1e-6 {
                    push_station(
                        &mut out,
                        r_flute_top,
                        self.flute_length_mm,
                        ProfileZone::Cutting,
                    );
                }
                append_monotonic_shank(
                    &mut out,
                    r_flute_top,
                    self.flute_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::ThreadMill {
                cutting_radius_mm,
                neck_radius_mm,
                neck_length_mm,
                ..
            } => {
                let (z_start, tooth_step, n_teeth, tan_half) = self.thread_mill_tooth_band_params();
                let flank_dz = ((cutting_radius_mm - neck_radius_mm).max(0.0) * tan_half)
                    .min(0.5 * tooth_step);

                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                let r_base = self.thread_mill_tooth_radius_at_z(0.0);
                push_station(&mut out, r_base, 0.0, ProfileZone::Cutting);
                if z_start > 1e-5 {
                    push_station(&mut out, neck_radius_mm, z_start, ProfileZone::Cutting);
                }

                for k in 0..n_teeth {
                    let z_lo = z_start + (k as f64) * tooth_step;
                    let z_crest = z_lo + 0.5 * tooth_step;
                    let z_hi = z_lo + tooth_step;
                    let r_lo = (cutting_radius_mm - (z_crest - z_lo) / tan_half)
                        .clamp(neck_radius_mm, cutting_radius_mm);
                    let r_hi = (cutting_radius_mm - (z_hi - z_crest) / tan_half)
                        .clamp(neck_radius_mm, cutting_radius_mm);
                    let z_flank_lo = z_crest - flank_dz;
                    let z_flank_hi = z_crest + flank_dz;

                    push_station(&mut out, r_lo, z_lo, ProfileZone::Cutting);
                    if z_flank_lo > z_lo + 1e-5 {
                        push_station(&mut out, neck_radius_mm, z_flank_lo, ProfileZone::Cutting);
                    }
                    push_station(&mut out, cutting_radius_mm, z_crest, ProfileZone::Cutting);
                    if z_flank_hi < z_hi - 1e-5 {
                        push_station(&mut out, neck_radius_mm, z_flank_hi, ProfileZone::Cutting);
                    }
                    push_station(&mut out, r_hi, z_hi, ProfileZone::Cutting);
                }
                push_station(
                    &mut out,
                    neck_radius_mm,
                    self.flute_length_mm,
                    ProfileZone::Cutting,
                );
                append_relieved_neck_and_shank(
                    &mut out,
                    neck_radius_mm,
                    self.flute_length_mm,
                    neck_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                neck_radius_mm,
                neck_length_mm,
                z_neck_join_mm,
            } => {
                let r_sphere = sphere_radius_mm.max(1e-4);
                let sin_join = ((z_neck_join_mm - r_sphere) / r_sphere).clamp(-1.0, 1.0);
                let theta_lo = -FRAC_PI_2;
                let theta_hi = sin_join.asin();
                let steps = (arc_segs * 2).max(12);

                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                if flat_radius_mm > 1e-6 {
                    push_station(&mut out, flat_radius_mm, 0.0, ProfileZone::Cutting);
                }
                for i in 1..=steps {
                    let u = i as f64 / steps as f64;
                    let th = theta_lo + (theta_hi - theta_lo) * u;
                    let (s, c) = th.sin_cos();
                    let r = (flat_radius_mm + r_sphere * c).max(0.0);
                    let z = if i == steps {
                        z_neck_join_mm
                    } else {
                        (r_sphere + r_sphere * s).clamp(0.0, z_neck_join_mm)
                    };
                    push_station(&mut out, r, z, ProfileZone::Cutting);
                }
                if out.last().is_some_and(|st| st.r_mm > neck_radius_mm + 1e-6) {
                    push_station(
                        &mut out,
                        neck_radius_mm,
                        z_neck_join_mm,
                        ProfileZone::Cutting,
                    );
                }
                append_relieved_neck_and_shank(
                    &mut out,
                    neck_radius_mm,
                    z_neck_join_mm,
                    neck_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::SlotMill {
                flat_radius_mm,
                cutting_radius_mm,
                cutting_thickness_mm,
                corner_radius_mm,
                neck_radius_mm,
                neck_length_mm,
            } => {
                let h = cutting_thickness_mm;
                let rc = corner_radius_mm;
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                if rc > 1e-6 {
                    push_station(&mut out, flat_radius_mm, 0.0, ProfileZone::Cutting);
                    for i in 1..=arc_segs {
                        let th = -FRAC_PI_2 + FRAC_PI_2 * (i as f64 / arc_segs as f64);
                        let (s, c) = th.sin_cos();
                        push_station(
                            &mut out,
                            flat_radius_mm + rc * c,
                            rc + rc * s,
                            ProfileZone::Cutting,
                        );
                    }
                    if h > 2.0 * rc + 1e-6 {
                        push_station(&mut out, cutting_radius_mm, h - rc, ProfileZone::Cutting);
                    }
                    for i in 1..=arc_segs {
                        let th = FRAC_PI_2 * (i as f64 / arc_segs as f64);
                        let (s, c) = th.sin_cos();
                        push_station(
                            &mut out,
                            flat_radius_mm + rc * c,
                            (h - rc) + rc * s,
                            ProfileZone::Cutting,
                        );
                    }
                } else {
                    push_station(&mut out, cutting_radius_mm, 0.0, ProfileZone::Cutting);
                    push_station(&mut out, cutting_radius_mm, h, ProfileZone::Cutting);
                }
                push_station(&mut out, neck_radius_mm, h, ProfileZone::Cutting);
                append_relieved_neck_and_shank(
                    &mut out,
                    neck_radius_mm,
                    h,
                    neck_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
            CutterEnvelopeShape::Dovetail {
                bottom_radius_mm,
                top_radius_mm,
                cutting_height_mm,
                side_angle_rad,
                corner_radius_mm,
                neck_radius_mm,
                neck_length_mm,
                ..
            } => {
                let h = cutting_height_mm;
                let rc = corner_radius_mm;
                push_station(&mut out, 0.0, 0.0, ProfileZone::Cutting);
                if rc > 1e-6 {
                    let r_c = (bottom_radius_mm - rc).max(0.0);
                    push_station(&mut out, r_c, 0.0, ProfileZone::Cutting);
                    let theta_lo = -FRAC_PI_2;
                    let z_tan = rc * (1.0 + side_angle_rad.cos());
                    let theta_hi = if h >= z_tan {
                        FRAC_PI_2 - side_angle_rad
                    } else {
                        ((h - rc) / rc).clamp(-1.0, 1.0).asin()
                    };
                    for i in 1..=arc_segs {
                        let th = theta_lo + (theta_hi - theta_lo) * (i as f64 / arc_segs as f64);
                        let (s, c) = th.sin_cos();
                        push_station(
                            &mut out,
                            r_c + rc * c,
                            (rc + rc * s).clamp(0.0, h),
                            ProfileZone::Cutting,
                        );
                    }
                } else {
                    push_station(&mut out, bottom_radius_mm, 0.0, ProfileZone::Cutting);
                }
                push_station(&mut out, top_radius_mm, h, ProfileZone::Cutting);
                push_station(&mut out, neck_radius_mm, h, ProfileZone::Cutting);
                append_relieved_neck_and_shank(
                    &mut out,
                    neck_radius_mm,
                    h,
                    neck_length_mm,
                    self.shank_radius_mm,
                    top_z,
                );
            }
        }

        out
    }
}
