use chip_tools::{
    AnalyticCutterEnvelope, CutterEnvelopeShape, CutterGeometry, Tool, ToolAssemblyEnvelope,
};

/// Full-assembly upper shank, collet nut, and tapered holder clearance envelope (`mm` above cutter
/// tip) derived from [`ToolAssemblyEnvelope::from_tool`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AssemblyClearanceSpec {
    /// Axial height above tip (`mm`) where the non-cutting shank begins (uses relieved-neck reach
    /// for necked tools, `flute_length_mm` for standard tools).
    pub flute_length_mm: f64,
    /// Axial height above tip (`mm`) where the collet nut / tool holder begins.
    pub stickout_length_mm: f64,
    /// Physical non-cutting shank radius (`mm`, before radial stock allowance).
    pub shank_radius_mm: f64,
    /// Physical collet nut cylinder radius (`mm`, before `holder_clearance_mm`).
    pub holder_nut_radius_mm: f64,
    /// Physical upper holder body radius (`mm`, before `holder_clearance_mm`).
    pub holder_body_radius_mm: f64,
    /// Axial height (`mm`) where the tapered holder cone starts expanding from nut to body.
    pub holder_cone_z0: f64,
    /// Axial height (`mm`) where the tapered holder cone reaches `holder_body_radius_mm`.
    pub holder_cone_z1: f64,
    /// Radial & axial safety clearance margin (`mm`) applied around the collet nut and holder cone.
    pub holder_clearance_mm: f64,
    /// Radial stock allowance (`mm`) applied around the wider non-cutting shank tier.
    pub stock_radial_mm: f64,
}

impl AssemblyClearanceSpec {
    /// Effective horizontal shank clearance radius (`mm`), honoring radial stock-to-leave and a
    /// safe non-cutting shank clearance margin (`>= 0.5 * holder_clearance_mm`) so spinning wider
    /// shanks never rub thin uncut roughing skins on unreached overhang walls.
    #[inline]
    pub fn effective_shank_radius_mm(&self) -> f64 {
        (self.shank_radius_mm + self.stock_radial_mm.max(0.5 * self.holder_clearance_mm)).max(0.0)
    }

    /// Effective horizontal collet nut clearance radius (`mm`).
    #[inline]
    pub fn effective_holder_nut_radius_mm(&self) -> f64 {
        (self.holder_nut_radius_mm + self.holder_clearance_mm).max(0.0)
    }

    /// Effective horizontal upper holder body clearance radius (`mm`).
    #[inline]
    pub fn effective_holder_body_radius_mm(&self) -> f64 {
        (self.holder_body_radius_mm + self.holder_clearance_mm).max(0.0)
    }

    /// Maximum radial reach (`mm`) of any shank or holder tier in this assembly spec.
    #[inline]
    pub fn max_radius_mm(&self) -> f64 {
        self.effective_shank_radius_mm()
            .max(self.effective_holder_nut_radius_mm())
            .max(self.effective_holder_body_radius_mm())
    }
}

/// Exact canonical `f64` lower contact profile of a milling cutter for 3-axis Drop-Cutter
/// and Push-Cutter surface contact evaluation (`mm`).
///
/// Radial stock-to-leave (`stock_radial_mm`) is folded analytically via exact horizontal disk
/// Minkowski dilation inside [`AnalyticCutterEnvelope::with_stock_allowance`]:
/// - `Flat(R)` ⊕ `Disk(s_r)` = `Flat(R + s_r)`
/// - `Ball(R)` ⊕ `Disk(s_r)` = `BullNose(flat = s_r, corner = R)` (preserves exact `h(0) = 0` on flats!)
/// - `TaperedBall(r_flat, R, r_top, α)` ⊕ `Disk(s_r)` = `TaperedBall(r_flat + s_r, R, r_top + s_r, α)`
/// - `BullNose(r0, rc)` ⊕ `Disk(s_r)` = `BullNose(r0 + s_r, rc)`
/// - `TaperedVBit(r0, r1, α)` ⊕ `Disk(s_r)` = `TaperedVBit(r0 + s_r, r1 + s_r, α)`
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SurfaceCutterShape {
    Flat {
        radius_mm: f64,
    },
    Ball {
        radius_mm: f64,
    },
    /// Tapered ball-nose endmill (`TaperedBallEndmill`) with exact `C^1` tangent sphere-to-cone
    /// join at `(flat_radius_mm + r_tan_mm, z_tan_mm)` and full upper cutting radius
    /// `upper_radius_mm` at `flute_length_mm`.
    TaperedBall {
        flat_radius_mm: f64,
        ball_radius_mm: f64,
        upper_radius_mm: f64,
        taper_angle_rad: f64,
        tan_taper_angle: f64,
        z_tan_mm: f64,
        r_tan_mm: f64,
    },
    BullNose {
        flat_radius_mm: f64,
        corner_radius_mm: f64,
    },
    TaperedVBit {
        tip_radius_mm: f64,
        upper_radius_mm: f64,
        half_angle_rad: f64,
    },
}

impl SurfaceCutterShape {
    /// Derives the canonical [`SurfaceCutterShape`] directly from [`AnalyticCutterEnvelope`]
    /// so every dilation/shrink transformation stays single-source-of-truth with `chip-tools`.
    pub fn from_envelope(envelope: &AnalyticCutterEnvelope) -> Self {
        match envelope.shape() {
            CutterEnvelopeShape::Flat { radius_mm } => Self::Flat { radius_mm },
            CutterEnvelopeShape::Ball { radius_mm } => Self::Ball { radius_mm },
            CutterEnvelopeShape::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                taper_angle_rad,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
            } => Self::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                taper_angle_rad,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
            },
            CutterEnvelopeShape::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => Self::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            },
            CutterEnvelopeShape::Conical {
                tip_radius_mm,
                upper_radius_mm,
                half_angle_rad,
                ..
            } => {
                if upper_radius_mm - tip_radius_mm <= 1e-6 {
                    Self::Flat {
                        radius_mm: upper_radius_mm,
                    }
                } else {
                    Self::TaperedVBit {
                        tip_radius_mm,
                        upper_radius_mm,
                        half_angle_rad,
                    }
                }
            }
            CutterEnvelopeShape::Face {
                flat_radius_mm,
                corner_radius_mm,
                ..
            } => {
                if corner_radius_mm <= 1e-6 {
                    Self::Flat {
                        radius_mm: flat_radius_mm,
                    }
                } else {
                    Self::BullNose {
                        flat_radius_mm,
                        corner_radius_mm,
                    }
                }
            }
            CutterEnvelopeShape::ThreadMill {
                cutting_radius_mm, ..
            } => Self::Flat {
                radius_mm: cutting_radius_mm,
            },
            CutterEnvelopeShape::Lollipop {
                flat_radius_mm,
                sphere_radius_mm,
                ..
            } => {
                if flat_radius_mm <= 1e-9 {
                    Self::Ball {
                        radius_mm: sphere_radius_mm,
                    }
                } else {
                    Self::BullNose {
                        flat_radius_mm,
                        corner_radius_mm: sphere_radius_mm,
                    }
                }
            }
            CutterEnvelopeShape::SlotMill {
                flat_radius_mm,
                cutting_radius_mm,
                corner_radius_mm,
                ..
            } => {
                if corner_radius_mm <= 1e-6 {
                    Self::Flat {
                        radius_mm: cutting_radius_mm,
                    }
                } else {
                    Self::BullNose {
                        flat_radius_mm,
                        corner_radius_mm,
                    }
                }
            }
            CutterEnvelopeShape::Dovetail {
                bottom_radius_mm,
                corner_radius_mm,
                ..
            } => {
                if corner_radius_mm <= 1e-6 {
                    Self::Flat {
                        radius_mm: bottom_radius_mm,
                    }
                } else {
                    Self::BullNose {
                        flat_radius_mm: (bottom_radius_mm - corner_radius_mm).max(0.0),
                        corner_radius_mm,
                    }
                }
            }
        }
    }

    /// Maximum horizontal contact radius (`mm`) of this shape (full upper cutting radius at
    /// `flute_length_mm` for tapered cutters so BVH queries and overhang guards protect steep walls).
    #[inline]
    pub fn max_radius_mm(&self) -> f64 {
        match *self {
            Self::Flat { radius_mm } | Self::Ball { radius_mm } => radius_mm,
            Self::TaperedBall {
                flat_radius_mm,
                upper_radius_mm,
                ..
            } => upper_radius_mm.max(flat_radius_mm),
            Self::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => flat_radius_mm + corner_radius_mm,
            Self::TaperedVBit {
                tip_radius_mm,
                upper_radius_mm,
                ..
            } => upper_radius_mm.max(tip_radius_mm),
        }
    }

    /// Effective tip/corner radius (`mm`) governing corner-fillet reach and 3D rest-machining
    /// morphological erosion (`flat_radius_mm + ball_radius_mm` for `TaperedBall`, `max_radius_mm`
    /// for cylindrical/ball/bull-nose cutters).
    #[inline]
    pub fn tip_radius_mm(&self) -> f64 {
        match *self {
            Self::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                ..
            } => (flat_radius_mm + ball_radius_mm).min(upper_radius_mm),
            Self::TaperedVBit { tip_radius_mm, .. } => tip_radius_mm,
            _ => self.max_radius_mm(),
        }
    }

    /// Lower contact profile height `h(d) >= 0` above tip at radial distance `d >= 0`.
    /// Returns `None` if `d > self.max_radius_mm() + 1e-9`.
    #[inline]
    pub fn profile_height_at_radius(&self, d: f64) -> Option<f64> {
        if !d.is_finite() || d < -1e-9 {
            return None;
        }
        let r = d.max(0.0);
        match *self {
            Self::Flat { radius_mm } => (r <= radius_mm + 1e-9).then_some(0.0),
            Self::Ball { radius_mm } => {
                if r > radius_mm + 1e-9 {
                    None
                } else {
                    let rc = r.min(radius_mm);
                    Some(radius_mm - (radius_mm * radius_mm - rc * rc).max(0.0).sqrt())
                }
            }
            Self::TaperedBall {
                flat_radius_mm,
                ball_radius_mm,
                upper_radius_mm,
                tan_taper_angle,
                z_tan_mm,
                r_tan_mm,
                ..
            } => {
                if r > upper_radius_mm + 1e-9 {
                    None
                } else if r <= flat_radius_mm {
                    Some(0.0)
                } else {
                    let rc = r.min(upper_radius_mm);
                    let r_join = flat_radius_mm + r_tan_mm;
                    if rc <= r_join {
                        let dr = (rc - flat_radius_mm).min(ball_radius_mm);
                        Some(
                            ball_radius_mm
                                - (ball_radius_mm * ball_radius_mm - dr * dr).max(0.0).sqrt(),
                        )
                    } else {
                        Some(z_tan_mm + (rc - r_join) / tan_taper_angle.max(1e-9))
                    }
                }
            }
            Self::BullNose {
                flat_radius_mm,
                corner_radius_mm,
            } => {
                let r_max = flat_radius_mm + corner_radius_mm;
                if r > r_max + 1e-9 {
                    None
                } else if r <= flat_radius_mm {
                    Some(0.0)
                } else {
                    let dr = (r - flat_radius_mm).min(corner_radius_mm);
                    Some(
                        corner_radius_mm
                            - (corner_radius_mm * corner_radius_mm - dr * dr)
                                .max(0.0)
                                .sqrt(),
                    )
                }
            }
            Self::TaperedVBit {
                tip_radius_mm,
                upper_radius_mm,
                half_angle_rad,
            } => {
                if r > upper_radius_mm + 1e-9 {
                    None
                } else if r <= tip_radius_mm {
                    Some(0.0)
                } else {
                    let tan_a = half_angle_rad.tan().max(1e-9);
                    Some((r.min(upper_radius_mm) - tip_radius_mm) / tan_a)
                }
            }
        }
    }
}

/// Complete analytical cutter contact envelope including axial stock-to-leave, flute height,
/// and optional full-assembly shank & holder clearance tiers, backed by the shared
/// [`AnalyticCutterEnvelope`] from `chip-tools`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceCutterProfile {
    pub shape: SurfaceCutterShape,
    pub flute_length_mm: f64,
    pub stock_axial_mm: f64,
    /// Optional non-cutting shank, collet nut, and tapered holder clearance envelope (`None` for
    /// flute-only [`SurfaceCutterProfile::from_tool_geometry`], `Some(...)` for
    /// [`SurfaceCutterProfile::from_tool`]).
    pub assembly: Option<AssemblyClearanceSpec>,
    envelope: AnalyticCutterEnvelope,
}

impl SurfaceCutterProfile {
    /// Builds an exact analytical flute-only [`SurfaceCutterProfile`] from a tool's
    /// [`CutterGeometry`] and radial/axial stock-to-leave allowances (`mm`).
    ///
    /// Leaves `assembly: None` for zero-overhead flute-only analytical queries.
    pub fn from_tool_geometry(
        geom: &CutterGeometry,
        stock_radial_mm: f64,
        stock_axial_mm: f64,
    ) -> Self {
        let envelope = AnalyticCutterEnvelope::from_geometry(geom)
            .with_stock_allowance(stock_radial_mm, stock_axial_mm);
        let flute_length_mm = envelope.flute_length_mm();
        let shape = SurfaceCutterShape::from_envelope(&envelope);

        Self {
            shape,
            flute_length_mm,
            stock_axial_mm: envelope.stock_axial_mm(),
            assembly: None,
            envelope,
        }
    }

    /// Builds a full-assembly [`SurfaceCutterProfile`] from [`Tool`] including non-cutting shank,
    /// collet nut, and tapered holder clearance derived from [`ToolAssemblyEnvelope::from_tool`].
    pub fn from_tool(
        tool: &Tool,
        stock_radial_mm: f64,
        stock_axial_mm: f64,
        holder_clearance_mm: f64,
    ) -> Self {
        let mut prof = Self::from_tool_geometry(&tool.geometry, stock_radial_mm, stock_axial_mm);
        let asm = ToolAssemblyEnvelope::from_tool(tool);
        let shank_start_z = if asm.has_relieved_neck() {
            asm.neck_length_mm().max(asm.flute_length_mm())
        } else {
            asm.flute_length_mm()
        };
        prof.assembly = Some(AssemblyClearanceSpec {
            flute_length_mm: shank_start_z.max(0.1),
            stickout_length_mm: asm.stickout_length_mm.max(shank_start_z),
            shank_radius_mm: asm.shank_radius_mm(),
            holder_nut_radius_mm: asm.holder_nut_radius_mm,
            holder_body_radius_mm: asm.holder_body_radius_mm,
            holder_cone_z0: asm.holder_cone_z0,
            holder_cone_z1: asm.holder_cone_z1,
            holder_clearance_mm: holder_clearance_mm.max(0.0),
            stock_radial_mm: stock_radial_mm.max(0.0),
        });
        prof
    }

    /// Returns a copy of `self` with an additional horizontal radial clearance margin (`extra_radial_mm >= 0`)
    /// folded analytically via horizontal disk Minkowski dilation (leaving flat axial contact heights exact).
    pub fn with_extra_radial_margin(&self, extra_radial_mm: f64) -> Self {
        let sr = extra_radial_mm.max(0.0);
        if sr <= 1e-9 {
            return *self;
        }
        let envelope = self.envelope.with_stock_allowance(sr, 0.0);
        let shape = SurfaceCutterShape::from_envelope(&envelope);
        let assembly = self.assembly.map(|mut asm| {
            asm.shank_radius_mm += sr;
            asm.holder_nut_radius_mm += sr;
            asm.holder_body_radius_mm += sr;
            asm
        });
        Self {
            shape,
            flute_length_mm: self.flute_length_mm,
            stock_axial_mm: self.stock_axial_mm,
            assembly,
            envelope,
        }
    }

    /// Returns a radially shrunk copy of `self` (`shrink_mm >= 0`) used for grazing-tolerant
    /// 2.5D overhang checks so flush vertical walls and modeled hole cylinders do not false-trigger.
    pub fn with_radial_shrink(&self, shrink_mm: f64) -> Self {
        let s = shrink_mm.max(0.0);
        if s <= 1e-9 {
            return *self;
        }
        let envelope = self.envelope.with_radial_shrink(s);
        let shape = SurfaceCutterShape::from_envelope(&envelope);
        let assembly = self.assembly.map(|mut asm| {
            asm.shank_radius_mm = (asm.shank_radius_mm - s).max(0.05);
            asm.holder_nut_radius_mm = (asm.holder_nut_radius_mm - s).max(0.05);
            asm.holder_body_radius_mm =
                (asm.holder_body_radius_mm - s).max(asm.holder_nut_radius_mm);
            asm
        });
        Self {
            shape,
            flute_length_mm: self.flute_length_mm,
            stock_axial_mm: self.stock_axial_mm,
            assembly,
            envelope,
        }
    }

    /// Underlying shared [`AnalyticCutterEnvelope`] from `chip-tools`.
    #[inline]
    pub const fn envelope(&self) -> &AnalyticCutterEnvelope {
        &self.envelope
    }

    /// Maximum horizontal contact radius (`mm`) of the cutting flutes (including radial stock).
    #[inline]
    pub fn max_radius_mm(&self) -> f64 {
        self.shape.max_radius_mm()
    }

    /// Effective tip/corner contact radius (`mm`) governing corner-fillet reach and 3D rest-mask
    /// morphological erosion.
    #[inline]
    pub fn tip_radius_mm(&self) -> f64 {
        self.shape.tip_radius_mm()
    }

    /// Maximum horizontal clearance radius (`mm`) across the full revolved assembly (flutes,
    /// wider shank, collet nut, and upper holder body).
    #[inline]
    pub fn max_assembly_radius_mm(&self) -> f64 {
        match self.assembly {
            Some(asm) => self.max_radius_mm().max(asm.max_radius_mm()),
            None => self.max_radius_mm(),
        }
    }

    /// Returns `true` when any wider-shank or holder tier of `self.assembly` can vertically
    /// overlap `surface_max_z` when the cutter tip descends to `z_floor`.
    #[inline]
    pub fn assembly_can_overlap(&self, surface_max_z: f64, z_floor: f64) -> bool {
        let Some(asm) = self.assembly else {
            return false;
        };
        let r_flute = self.max_radius_mm();
        let wider_shank = asm.effective_shank_radius_mm() > r_flute + 1e-6
            && surface_max_z + self.stock_axial_mm > z_floor + asm.flute_length_mm - 1e-4;
        let holder_can_hit =
            surface_max_z + asm.holder_clearance_mm > z_floor + asm.stickout_length_mm - 1e-4;
        wider_shank || holder_can_hit
    }

    /// Tightest horizontal query/padding radius (`mm`) required across all tiers that can actually
    /// overlap `surface_max_z` at minimum tip height `z_floor`.
    #[inline]
    pub fn effective_query_radius_mm(&self, surface_max_z: f64, z_floor: f64) -> f64 {
        let r_flute = self.max_radius_mm();
        let Some(asm) = self.assembly else {
            return r_flute;
        };
        let mut r = r_flute;
        if asm.effective_shank_radius_mm() > r_flute + 1e-6
            && surface_max_z + self.stock_axial_mm > z_floor + asm.flute_length_mm - 1e-4
        {
            r = r.max(asm.effective_shank_radius_mm());
        }
        if surface_max_z + asm.holder_clearance_mm > z_floor + asm.stickout_length_mm - 1e-4 {
            r = r.max(asm.effective_holder_nut_radius_mm());
        }
        if surface_max_z + asm.holder_clearance_mm > z_floor + asm.holder_cone_z0 - 1e-4 {
            r = r.max(asm.effective_holder_body_radius_mm());
        }
        r
    }

    /// Height above the cutter tip (`mm`) over which the cutter radius expands from tip to `max_radius_mm`.
    #[inline]
    pub fn tip_profile_height_mm(&self) -> f64 {
        self.envelope
            .tip_profile_height_mm()
            .min(self.flute_length_mm)
    }

    /// Height `h(d) >= 0` of the cutter's lower contact surface above `z_tip` at radial distance `d`
    /// (`0 <= d <= max_radius_mm()`). Returns `None` if `d > max_radius_mm() + 1e-9`.
    #[inline]
    pub fn profile_height_at_radius(&self, d: f64) -> Option<f64> {
        self.shape.profile_height_at_radius(d)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::approx_eq;
    use chip_tools::CutterGeometry;

    use super::*;

    #[test]
    fn with_radial_shrink_keeps_envelope_consistent_with_shape() {
        let cases = [
            CutterGeometry::FlatEndmill {
                diameter_mm: 8.0,
                flute_length_mm: 24.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 8.0,
                flutes: 3,
            },
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 20.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            CutterGeometry::BullNoseEndmill {
                diameter_mm: 10.0,
                corner_radius_mm: 2.0,
                flute_length_mm: 24.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 10.0,
                flutes: 3,
            },
            CutterGeometry::ChamferMill {
                diameter_mm: 8.0,
                tip_diameter_mm: 1.0,
                included_angle_deg: 90.0,
                flute_length_mm: 12.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 8.0,
                flutes: 2,
            },
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: 1.0,
                taper_angle_deg: 5.0,
                flute_length_mm: 15.0,
                overall_length_mm: 38.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            },
        ];

        let shrink = 0.25;
        for geom in cases {
            let base = SurfaceCutterProfile::from_tool_geometry(&geom, 0.0, 0.0);
            let dilated = base.with_extra_radial_margin(0.2);
            let shrunk = base.with_radial_shrink(shrink);
            for prof in [base, dilated, shrunk] {
                assert!(
                    approx_eq(
                        prof.max_radius_mm(),
                        prof.envelope().cutting_radius_mm(),
                        1e-9
                    ),
                    "envelope cutting_radius_mm ({}) must match shape max_radius_mm ({}) for {geom:?}",
                    prof.envelope().cutting_radius_mm(),
                    prof.max_radius_mm(),
                );
                for frac in [0.0, 0.25, 0.5, 0.8, 1.0] {
                    let r_test = prof.max_radius_mm() * frac;
                    let h_shape = prof.profile_height_at_radius(r_test).unwrap();
                    let h_env = prof.envelope().profile_dz_at_radius(r_test).unwrap();
                    assert!(
                        approx_eq(h_shape, h_env, 1e-9),
                        "profile height mismatch at r={r_test} for {geom:?}: shape={h_shape} env={h_env}"
                    );
                }
                let r_outside = prof.max_radius_mm() + 0.1;
                assert!(prof.profile_height_at_radius(r_outside).is_none());
                assert!(prof.envelope().profile_dz_at_radius(r_outside).is_none());
            }
        }
    }

    #[test]
    fn micro_flute_length_below_1mm_is_preserved_without_clamping() {
        let micro_v = CutterGeometry::ChamferMill {
            diameter_mm: 3.175,
            tip_diameter_mm: 0.1,
            included_angle_deg: 20.0,
            flute_length_mm: 0.6,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 1,
        };
        let prof = SurfaceCutterProfile::from_tool_geometry(&micro_v, 0.0, 0.0);
        assert!(approx_eq(prof.flute_length_mm, 0.6, 1e-9));
        let expected_upper_r = 0.05 + 0.6 * 10.0_f64.to_radians().tan();
        assert!(approx_eq(prof.max_radius_mm(), expected_upper_r, 1e-9));
    }
}
