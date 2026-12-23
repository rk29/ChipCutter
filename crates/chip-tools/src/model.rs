use std::{fmt, ops::RangeInclusive};

use chip_math::{DisplayUnit, EvalContext};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::feeds_speeds::CuttingPreset;

/// Canonical UI and validation clamp range (`deg`) for chamfer / V-bit full included angle.
pub const CHAMFER_INCLUDED_ANGLE_DEG_RANGE: RangeInclusive<f64> = 5.0..=170.0;

/// Canonical UI and validation clamp range (`deg`) for tapered ball-nose per-side half-angle.
pub const TAPER_ANGLE_DEG_RANGE: RangeInclusive<f64> = 0.5..=44.0;

/// Canonical UI and validation clamp range (`deg`) for twist drill tip point angle.
pub const DRILL_POINT_ANGLE_DEG_RANGE: RangeInclusive<f64> = 60.0..=160.0;

/// Canonical UI and validation clamp range (`deg`) for dovetail cutter side flank angle.
pub const DOVETAIL_SIDE_ANGLE_DEG_RANGE: RangeInclusive<f64> = 15.5..=84.5;

/// Canonical UI and validation clamp range (`deg`) for thread mill included flank angle.
pub const THREAD_ANGLE_DEG_RANGE: RangeInclusive<f64> = 29.0..=90.0;

/// Canonical UI clamp range (`RPM`) for spindle speed editors across tool presets and operations.
pub const SPINDLE_RPM_RANGE: RangeInclusive<f64> = 100.0..=60_000.0;

/// Canonical discriminant identifying all 11 supported [`CutterGeometry`] variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutterKind {
    FlatEndmill,
    BullNoseEndmill,
    BallEndmill,
    TaperedBallEndmill,
    ChamferMill,
    TwistDrill,
    FaceMill,
    ThreadMill,
    LollipopEndmill,
    SlotMill,
    DovetailCutter,
}

impl CutterKind {
    /// All 11 supported cutter kinds in canonical UI selector order.
    pub const ALL: [Self; 11] = [
        Self::FlatEndmill,
        Self::BullNoseEndmill,
        Self::BallEndmill,
        Self::TaperedBallEndmill,
        Self::ChamferMill,
        Self::TwistDrill,
        Self::FaceMill,
        Self::ThreadMill,
        Self::LollipopEndmill,
        Self::SlotMill,
        Self::DovetailCutter,
    ];

    /// Canonical kebab-case slug used by CLI flags and external specifications.
    pub const fn canonical_slug(self) -> &'static str {
        match self {
            Self::FlatEndmill => "flat",
            Self::BullNoseEndmill => "bull-nose",
            Self::BallEndmill => "ball",
            Self::TaperedBallEndmill => "tapered-ball",
            Self::ChamferMill => "chamfer",
            Self::TwistDrill => "drill",
            Self::FaceMill => "face-mill",
            Self::ThreadMill => "thread-mill",
            Self::LollipopEndmill => "lollipop",
            Self::SlotMill => "slot-mill",
            Self::DovetailCutter => "dovetail",
        }
    }

    /// Short identifier prefix used when auto-generating tool IDs.
    pub const fn id_prefix(self) -> &'static str {
        match self {
            Self::FlatEndmill => "flat",
            Self::BullNoseEndmill => "bull",
            Self::BallEndmill => "ball",
            Self::TaperedBallEndmill => "tapered_ball",
            Self::ChamferMill => "chamfer",
            Self::TwistDrill => "drill",
            Self::FaceMill => "face",
            Self::ThreadMill => "thread",
            Self::LollipopEndmill => "lollipop",
            Self::SlotMill => "slot",
            Self::DovetailCutter => "dovetail",
        }
    }

    /// Human-readable display label for UI selectors and summaries.
    pub const fn label(self) -> &'static str {
        match self {
            Self::FlatEndmill => "Flat Endmill",
            Self::BullNoseEndmill => "Bull-Nose Endmill",
            Self::BallEndmill => "Ball Endmill",
            Self::TaperedBallEndmill => "Tapered Ball Endmill",
            Self::ChamferMill => "Chamfer / Spot Mill",
            Self::TwistDrill => "Twist Drill",
            Self::FaceMill => "Face / Fly Cutter",
            Self::ThreadMill => "Thread Mill",
            Self::LollipopEndmill => "Lollipop Endmill",
            Self::SlotMill => "Slot / T-Slot Mill",
            Self::DovetailCutter => "Dovetail Cutter",
        }
    }

    /// Parses any canonical cutter slug or documented alias (hyphen or underscore forms).
    /// Returns an explicit error on empty or unrecognized slugs.
    pub fn from_slug(raw: &str) -> Result<Self, String> {
        let norm = raw.trim().to_ascii_lowercase().replace('_', "-");
        match norm.as_str() {
            "flat" | "flat-endmill" | "endmill" => Ok(Self::FlatEndmill),
            "bull-nose" | "bullnose" | "bull-nose-endmill" | "bullnose-endmill" | "bull" => {
                Ok(Self::BullNoseEndmill)
            }
            "ball" | "ball-endmill" | "ball-nose" | "ballnose" => Ok(Self::BallEndmill),
            "tapered-ball" | "tapered-ball-endmill" | "tapered-ball-nose" | "taperedball" => {
                Ok(Self::TaperedBallEndmill)
            }
            "chamfer" | "chamfer-mill" | "v-bit" | "vbit" | "spot" | "spot-drill" => {
                Ok(Self::ChamferMill)
            }
            "drill" | "twist-drill" | "twistdrill" => Ok(Self::TwistDrill),
            "face-mill" | "facemill" | "face" | "fly-cutter" => Ok(Self::FaceMill),
            "thread-mill" | "threadmill" | "thread" => Ok(Self::ThreadMill),
            "lollipop" | "lollipop-endmill" | "lollipop-cutter" => Ok(Self::LollipopEndmill),
            "slot-mill" | "slotmill" | "slot" | "tslot" | "t-slot" | "t-slot-mill" | "keyway" => {
                Ok(Self::SlotMill)
            }
            "dovetail" | "dovetail-cutter" | "dovetail-mill" => Ok(Self::DovetailCutter),
            other => Err(format!(
                "unknown cutter-kind '{other}'; expected flat, bull-nose, ball, tapered-ball, chamfer, drill, face-mill, thread-mill, lollipop, slot-mill, or dovetail"
            )),
        }
    }
}

/// Stable identifier of a [`Tool`] inside a library or `.chip.toml` project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ToolId(pub String);

impl fmt::Display for ToolId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Spindle rotation direction (`M3` vs `M4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpindleDirection {
    #[default]
    Cw,
    Ccw,
}

impl SpindleDirection {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cw => "CW (M3)",
            Self::Ccw => "CCW (M4)",
        }
    }
}

/// Coolant command mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CoolantMode {
    #[default]
    Disabled,
    Flood,
    Mist,
    AirBlast,
}

impl CoolantMode {
    pub const ALL: [Self; 4] = [Self::Disabled, Self::Flood, Self::Mist, Self::AirBlast];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled (M9)",
            Self::Flood => "Flood (M8)",
            Self::Mist => "Mist (M7)",
            Self::AirBlast => "Air Blast",
        }
    }
}

/// Physical cutter geometry stored in canonical `f64` millimeters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CutterGeometry {
    FlatEndmill {
        diameter_mm: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    BullNoseEndmill {
        diameter_mm: f64,
        corner_radius_mm: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    BallEndmill {
        diameter_mm: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    #[serde(rename = "tapered_ball_endmill")]
    TaperedBallEndmill {
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    ChamferMill {
        diameter_mm: f64,
        tip_diameter_mm: f64,
        included_angle_deg: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    TwistDrill {
        diameter_mm: f64,
        point_angle_deg: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    FaceMill {
        cutting_diameter_mm: f64,
        outside_diameter_mm: f64,
        corner_radius_mm: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    #[serde(rename = "thread_mill")]
    ThreadMill {
        diameter_mm: f64,
        neck_diameter_mm: f64,
        neck_length_mm: f64,
        pitch_mm: f64,
        teeth_count: u32,
        thread_angle_deg: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    #[serde(rename = "lollipop_endmill")]
    LollipopEndmill {
        diameter_mm: f64,
        neck_diameter_mm: f64,
        neck_length_mm: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    #[serde(rename = "slot_mill")]
    SlotMill {
        diameter_mm: f64,
        cutting_thickness_mm: f64,
        corner_radius_mm: f64,
        neck_diameter_mm: f64,
        neck_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
    #[serde(rename = "dovetail_cutter")]
    DovetailCutter {
        diameter_mm: f64,
        side_angle_deg: f64,
        cutting_height_mm: f64,
        corner_radius_mm: f64,
        neck_diameter_mm: f64,
        neck_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    },
}

impl CutterGeometry {
    /// Exact sphere-to-cone tangency point `(r_tan_mm, z_tan_mm)` above the tip `(0, 0)` for a
    /// tapered ball-nose endmill with tip diameter `tip_diameter_mm` (`R = D_tip / 2`) and
    /// per-side taper half-angle `taper_angle_deg` (`α`):
    /// `r_tan = R * cos(α)`, `z_tan = R * (1 - sin(α))`.
    #[inline]
    pub fn tapered_ball_tangent_point_mm(tip_diameter_mm: f64, taper_angle_deg: f64) -> (f64, f64) {
        let r = (0.5 * tip_diameter_mm).max(0.0);
        let alpha = taper_angle_deg.clamp(0.0, 89.0).to_radians();
        let (sin_a, cos_a) = alpha.sin_cos();
        (r * cos_a, r * (1.0 - sin_a))
    }

    /// Analytic upper cutting diameter (`mm`) at `z = flute_length_mm` for a tapered ball-nose
    /// endmill, capped by `shank_diameter_mm` (or the hemisphere chord diameter if
    /// `flute_length_mm <= z_tan`).
    #[inline]
    pub fn tapered_ball_top_diameter_mm(
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        shank_diameter_mm: f64,
    ) -> f64 {
        let r = (0.5 * tip_diameter_mm).max(0.0);
        let r_shank = (0.5 * shank_diameter_mm).max(r);
        let lf = flute_length_mm.max(0.0);
        let (r_tan, z_tan) = Self::tapered_ball_tangent_point_mm(tip_diameter_mm, taper_angle_deg);
        let r_top = if lf <= z_tan {
            (2.0 * r * lf - lf * lf).max(0.0).sqrt().min(r_shank)
        } else {
            let tan_a = taper_angle_deg.clamp(0.0, 89.0).to_radians().tan();
            (r_tan + (lf - z_tan) * tan_a).min(r_shank)
        };
        2.0 * r_top
    }

    /// Analytic axial height of a spherical lollipop head up to the relieved neck join:
    /// `R + sqrt(R^2 - r_neck^2)`.
    #[inline]
    pub fn lollipop_sphere_height_mm(diameter_mm: f64, neck_diameter_mm: f64) -> f64 {
        let r = (0.5 * diameter_mm).max(0.0);
        let r_neck = (0.5 * neck_diameter_mm).clamp(0.0, r);
        r + (r * r - r_neck * r_neck).max(0.0).sqrt()
    }

    /// Analytic minor top diameter (`D_top`) of an inverted conical dovetail cutter at
    /// `dz = cutting_height_mm`, accounting for any bottom corner fillet `corner_radius_mm`.
    #[inline]
    pub fn dovetail_top_diameter_mm(
        diameter_mm: f64,
        side_angle_deg: f64,
        cutting_height_mm: f64,
        corner_radius_mm: f64,
    ) -> f64 {
        let r_bot = (0.5 * diameter_mm).max(0.0);
        let h = cutting_height_mm.max(0.0);
        let alpha = side_angle_deg.clamp(1.0, 89.0).to_radians();
        let tan_a = alpha.tan().max(1e-6);
        let rc = corner_radius_mm.max(0.0);
        let r_top = if rc <= 1e-9 {
            r_bot - h / tan_a
        } else {
            let (sin_a, cos_a) = alpha.sin_cos();
            let r_c = (r_bot - rc).max(0.0);
            let z_tan = rc * (1.0 + cos_a);
            if h <= z_tan {
                let dz = h - rc;
                r_c + (rc * rc - dz * dz).max(0.0).sqrt()
            } else {
                let r_tan = r_c + rc * sin_a;
                r_tan - (h - z_tan) / tan_a
            }
        };
        2.0 * r_top
    }

    /// Returns the canonical [`CutterKind`] discriminant for this geometry.
    pub const fn kind(&self) -> CutterKind {
        match self {
            Self::FlatEndmill { .. } => CutterKind::FlatEndmill,
            Self::BullNoseEndmill { .. } => CutterKind::BullNoseEndmill,
            Self::BallEndmill { .. } => CutterKind::BallEndmill,
            Self::TaperedBallEndmill { .. } => CutterKind::TaperedBallEndmill,
            Self::ChamferMill { .. } => CutterKind::ChamferMill,
            Self::TwistDrill { .. } => CutterKind::TwistDrill,
            Self::FaceMill { .. } => CutterKind::FaceMill,
            Self::ThreadMill { .. } => CutterKind::ThreadMill,
            Self::LollipopEndmill { .. } => CutterKind::LollipopEndmill,
            Self::SlotMill { .. } => CutterKind::SlotMill,
            Self::DovetailCutter { .. } => CutterKind::DovetailCutter,
        }
    }

    pub const fn kind_label(&self) -> &'static str {
        self.kind().label()
    }

    /// Constructs canonical, physically valid default [`CutterGeometry`] for `kind` at
    /// cutting diameter `diameter_mm`.
    ///
    /// Guarantees all [`Tool::validate`] invariants across every finite positive diameter
    /// (`> 0.0`), including:
    /// - Micro `BullNoseEndmill`: `corner_radius_mm = (0.1 * d).min(0.45 * d)` strictly `< 0.5 * d`
    /// - `LollipopEndmill`: `flute_length_mm = CutterGeometry::lollipop_sphere_height_mm(d, nd)`
    /// - `FaceMill`: canonical `outside_diameter_mm = d + 2.0`
    /// - `TwistDrill`: canonical `2` flutes and `118°` point angle
    /// - `DovetailCutter`: derived top diameter strictly `> 0` and `neck_diameter_mm < top_d`
    #[must_use]
    pub fn default_for_kind(kind: CutterKind, diameter_mm: f64) -> Self {
        let d = diameter_mm;
        let d_pos = if d.is_finite() && d > 0.0 { d } else { 6.0 };
        match kind {
            CutterKind::FlatEndmill => {
                let fl = (d_pos * 3.0).max(8.0);
                let oal = (fl * 2.5).max(50.0);
                Self::FlatEndmill {
                    diameter_mm: d,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: d_pos,
                    flutes: 3,
                }
            }
            CutterKind::BullNoseEndmill => {
                let fl = (d_pos * 3.0).max(8.0);
                let oal = (fl * 2.5).max(50.0);
                let cr = (0.1 * d_pos).min(0.45 * d_pos);
                Self::BullNoseEndmill {
                    diameter_mm: d,
                    corner_radius_mm: cr,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: d_pos,
                    flutes: 3,
                }
            }
            CutterKind::BallEndmill => {
                let fl = (d_pos * 3.0).max(8.0);
                let oal = (fl * 2.5).max(50.0);
                Self::BallEndmill {
                    diameter_mm: d,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: d_pos,
                    flutes: 2,
                }
            }
            CutterKind::TaperedBallEndmill => {
                let taper = 5.0_f64;
                let (_, z_tan) = Self::tapered_ball_tangent_point_mm(d_pos, taper);
                let fl = (d_pos * 15.0).clamp(12.0, 25.0).max(z_tan + 0.5);
                let oal = (fl * 2.5).max(38.0);
                let shank = d_pos.max(3.175);
                Self::TaperedBallEndmill {
                    tip_diameter_mm: d,
                    taper_angle_deg: taper,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes: 2,
                }
            }
            CutterKind::ChamferMill => {
                let fl = (d_pos * 1.5).max(6.0);
                let oal = (fl * 3.0).max(50.0);
                let tip = 0.2_f64.min(0.2 * d_pos);
                Self::ChamferMill {
                    diameter_mm: d,
                    tip_diameter_mm: tip,
                    included_angle_deg: 90.0,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: d_pos,
                    flutes: 2,
                }
            }
            CutterKind::TwistDrill => {
                let fl = (d_pos * 6.0).max(20.0);
                let oal = (fl * 1.6).max(60.0);
                Self::TwistDrill {
                    diameter_mm: d,
                    point_angle_deg: 118.0,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: d_pos,
                    flutes: 2,
                }
            }
            CutterKind::FaceMill => {
                let fl = 8.0_f64;
                let oal = 45.0_f64;
                Self::FaceMill {
                    cutting_diameter_mm: d,
                    outside_diameter_mm: d + 2.0,
                    corner_radius_mm: 0.4_f64.min(0.25 * d_pos),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: (d_pos * 0.4).max(12.0),
                    flutes: 4,
                }
            }
            CutterKind::ThreadMill => {
                let pitch = 1.25_f64.min(0.5 * d_pos);
                let teeth = 1_u32;
                let fl = pitch * f64::from(teeth);
                let nl = (fl * 3.0).max(16.0).max(fl + 1.0);
                let oal = (nl * 2.5).max(50.0).max(nl + 4.0);
                let nd = 0.55 * d_pos;
                Self::ThreadMill {
                    diameter_mm: d,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    pitch_mm: pitch,
                    teeth_count: teeth,
                    thread_angle_deg: 60.0,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: d_pos,
                    flutes: 3,
                }
            }
            CutterKind::LollipopEndmill => {
                let nd = 0.55 * d_pos;
                let fl = Self::lollipop_sphere_height_mm(d_pos, nd);
                let nl = (d_pos * 3.0).max(18.0).max(fl + 1.0);
                let oal = (nl * 2.5).max(55.0).max(nl + 4.0);
                Self::LollipopEndmill {
                    diameter_mm: d,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: d_pos,
                    flutes: 3,
                }
            }
            CutterKind::SlotMill => {
                let ct = (0.33 * d_pos).min(6.0);
                let nd = 0.45 * d_pos;
                let nl = (ct * 4.0).max(16.0).max(ct + 1.0);
                let oal = (nl * 2.5).max(55.0).max(nl + 4.0);
                Self::SlotMill {
                    diameter_mm: d,
                    cutting_thickness_mm: ct,
                    corner_radius_mm: 0.0,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    overall_length_mm: oal,
                    shank_diameter_mm: nd.max(6.0),
                    flutes: 4,
                }
            }
            CutterKind::DovetailCutter => {
                let side = 60.0_f64;
                let ch = (0.35 * d_pos).min(6.0);
                let cr = 0.0_f64;
                let top_d = Self::dovetail_top_diameter_mm(d_pos, side, ch, cr);
                let nd = 0.85 * top_d;
                let nl = (ch * 3.0).max(16.0).max(ch + 1.0);
                let oal = (nl * 2.5).max(55.0).max(nl + 4.0);
                Self::DovetailCutter {
                    diameter_mm: d,
                    side_angle_deg: side,
                    cutting_height_mm: ch,
                    corner_radius_mm: cr,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    overall_length_mm: oal,
                    shank_diameter_mm: nd.max(6.0),
                    flutes: 4,
                }
            }
        }
    }

    /// Constructs canonical [`CutterGeometry`] for `kind` while preserving compatible user-authored
    /// dimensions (cutting diameter, flute/overall lengths, shank diameter, flute count) from `prev`.
    /// Used by interactive UI cutter-type switching so switching variants never yields invalid geometry.
    #[must_use]
    pub fn default_for_kind_preserving(kind: CutterKind, prev: &Self) -> Self {
        let d = prev.cutting_diameter_mm();
        let d_pos = if d.is_finite() && d > 0.0 { d } else { 6.0 };
        let prev_fl = prev.flute_length_mm();
        let prev_oal = prev.overall_length_mm();
        let prev_shk = prev.shank_diameter_mm();
        let prev_flutes = prev.flutes().max(1);
        let mut geom = Self::default_for_kind(kind, d_pos);
        match &mut geom {
            Self::FlatEndmill {
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            }
            | Self::BullNoseEndmill {
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            }
            | Self::BallEndmill {
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            }
            | Self::ChamferMill {
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            }
            | Self::FaceMill {
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            } => {
                if prev_fl.is_finite() && prev_fl > 0.0 {
                    *flute_length_mm = prev_fl;
                }
                if prev_oal.is_finite() && prev_oal >= *flute_length_mm {
                    *overall_length_mm = prev_oal;
                } else {
                    *overall_length_mm = overall_length_mm.max(*flute_length_mm + 10.0);
                }
                if prev_shk.is_finite() && prev_shk > 0.0 {
                    *shank_diameter_mm = prev_shk;
                }
                *flutes = prev_flutes;
            }
            Self::TwistDrill {
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                ..
            } => {
                if prev_fl.is_finite() && prev_fl > 0.0 {
                    *flute_length_mm = prev_fl;
                }
                if prev_oal.is_finite() && prev_oal >= *flute_length_mm {
                    *overall_length_mm = prev_oal;
                } else {
                    *overall_length_mm = overall_length_mm.max(*flute_length_mm + 10.0);
                }
                if prev_shk.is_finite() && prev_shk > 0.0 {
                    *shank_diameter_mm = prev_shk;
                }
            }
            Self::TaperedBallEndmill {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
            } => {
                let shk = if prev_shk.is_finite() && prev_shk > 0.0 {
                    prev_shk.max(3.175)
                } else {
                    shank_diameter_mm.max(3.175)
                };
                let tip = if d_pos < shk - 0.1 {
                    d_pos.max(0.1)
                } else {
                    (shk / 3.0).clamp(0.5, 2.0)
                };
                *tip_diameter_mm = tip;
                *shank_diameter_mm = shk.max(tip);
                let (_, z_tan) =
                    Self::tapered_ball_tangent_point_mm(*tip_diameter_mm, *taper_angle_deg);
                if prev_fl.is_finite() && prev_fl > 0.0 {
                    *flute_length_mm = prev_fl.max(z_tan + 2.0);
                }
                if prev_oal.is_finite() {
                    *overall_length_mm = prev_oal.max(*flute_length_mm + 15.0);
                }
                *flutes = prev_flutes.clamp(1, 12);
            }
            Self::ThreadMill {
                neck_diameter_mm,
                neck_length_mm,
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            }
            | Self::LollipopEndmill {
                neck_diameter_mm,
                neck_length_mm,
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            } => {
                if prev_oal.is_finite() {
                    *overall_length_mm = prev_oal.max(*neck_length_mm + 4.0);
                }
                if prev_fl.is_finite() && prev_fl > 0.0 {
                    *neck_length_mm = prev_fl
                        .max(*flute_length_mm + 4.0)
                        .min(*overall_length_mm - 4.0)
                        .max(*flute_length_mm + 0.5);
                }
                if prev_shk.is_finite() && prev_shk > 0.0 {
                    *shank_diameter_mm = prev_shk.max(*neck_diameter_mm);
                }
                *flutes = prev_flutes.clamp(1, 12);
            }
            Self::SlotMill {
                cutting_thickness_mm,
                neck_diameter_mm,
                neck_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            } => {
                if prev_oal.is_finite() {
                    *overall_length_mm = prev_oal.max(*neck_length_mm + 4.0);
                }
                if prev_fl.is_finite() && prev_fl > 0.0 {
                    *neck_length_mm = prev_fl
                        .max(*cutting_thickness_mm + 4.0)
                        .min(*overall_length_mm - 4.0)
                        .max(*cutting_thickness_mm + 0.5);
                }
                if prev_shk.is_finite() && prev_shk > 0.0 {
                    *shank_diameter_mm = prev_shk.max(*neck_diameter_mm);
                }
                *flutes = prev_flutes.clamp(2, 12);
            }
            Self::DovetailCutter {
                cutting_height_mm,
                neck_diameter_mm,
                neck_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            } => {
                if prev_oal.is_finite() {
                    *overall_length_mm = prev_oal.max(*neck_length_mm + 4.0);
                }
                if prev_fl.is_finite() && prev_fl > 0.0 {
                    *neck_length_mm = prev_fl
                        .max(*cutting_height_mm + 4.0)
                        .min(*overall_length_mm - 4.0)
                        .max(*cutting_height_mm + 0.5);
                }
                if prev_shk.is_finite() && prev_shk > 0.0 {
                    *shank_diameter_mm = prev_shk.max(*neck_diameter_mm);
                }
                *flutes = prev_flutes.clamp(2, 12);
            }
        }
        geom
    }

    /// Canonical valid holder stickout (`mm`) for this cutter geometry: strictly
    /// `>= flute_length_mm()` (and `>= neck_length + 2.0` for relieved-neck cutters) while
    /// remaining `<= overall_length_mm()`.
    #[must_use]
    pub fn default_stickout_length_mm(&self) -> f64 {
        let oal = self.overall_length_mm();
        let fl = self.flute_length_mm();
        let preferred = match *self {
            Self::ThreadMill { neck_length_mm, .. }
            | Self::LollipopEndmill { neck_length_mm, .. }
            | Self::SlotMill { neck_length_mm, .. }
            | Self::DovetailCutter { neck_length_mm, .. } => (neck_length_mm + 2.0).max(fl),
            _ => fl + 4.0,
        };
        preferred.min(oal).max(fl)
    }

    pub fn cutting_diameter_mm(&self) -> f64 {
        match *self {
            Self::FlatEndmill { diameter_mm, .. }
            | Self::BullNoseEndmill { diameter_mm, .. }
            | Self::BallEndmill { diameter_mm, .. }
            | Self::ChamferMill { diameter_mm, .. }
            | Self::TwistDrill { diameter_mm, .. }
            | Self::ThreadMill { diameter_mm, .. }
            | Self::LollipopEndmill { diameter_mm, .. }
            | Self::SlotMill { diameter_mm, .. }
            | Self::DovetailCutter { diameter_mm, .. } => diameter_mm,
            Self::TaperedBallEndmill {
                tip_diameter_mm, ..
            } => tip_diameter_mm,
            Self::FaceMill {
                cutting_diameter_mm,
                ..
            } => cutting_diameter_mm,
        }
    }

    /// Tip cutting diameter (`mm`) at `z = 0` (`tip_diameter_mm` for chamfer and tapered ball-nose
    /// cutters, `0.0` for pointed twist drills, and `cutting_diameter_mm()` otherwise).
    pub fn tip_diameter_mm(&self) -> f64 {
        match *self {
            Self::ChamferMill {
                tip_diameter_mm, ..
            } => tip_diameter_mm.max(0.0),
            Self::TaperedBallEndmill {
                tip_diameter_mm, ..
            } => tip_diameter_mm,
            Self::TwistDrill { .. } => 0.0,
            _ => self.cutting_diameter_mm(),
        }
    }

    /// Maximum physical cutting diameter (`mm`) reached across `z in [0, flute_length_mm]`,
    /// reconciled against `flute_length_mm` and `shank_diameter_mm` for tapered/conical tools.
    pub fn max_cutting_diameter_mm(&self) -> f64 {
        match *self {
            Self::TaperedBallEndmill {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                ..
            } => Self::tapered_ball_top_diameter_mm(
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
            ),
            Self::ChamferMill {
                diameter_mm,
                tip_diameter_mm,
                included_angle_deg,
                flute_length_mm,
                ..
            } => {
                let tip = tip_diameter_mm.clamp(0.0, diameter_mm.max(0.0));
                let half_rad = (0.5 * included_angle_deg).clamp(1.0, 89.5).to_radians();
                let at_flute = tip + 2.0 * flute_length_mm.max(0.0) * half_rad.tan();
                diameter_mm.min(at_flute).max(tip)
            }
            Self::TwistDrill {
                diameter_mm,
                point_angle_deg,
                flute_length_mm,
                ..
            } => {
                let half_rad = (0.5 * point_angle_deg).clamp(5.0, 89.5).to_radians();
                let at_flute = 2.0 * flute_length_mm.max(0.0) * half_rad.tan();
                diameter_mm.min(at_flute).max(0.0)
            }
            Self::FaceMill {
                outside_diameter_mm,
                ..
            } => outside_diameter_mm,
            _ => self.cutting_diameter_mm(),
        }
    }

    /// Nominal bottom corner fillet radius (`mm`) of this cutter (`0.5 * diameter` for
    /// `BallEndmill` / `LollipopEndmill`, explicit `corner_radius_mm` for bull-nose / face /
    /// slot / dovetail cutters, `0.0` otherwise).
    pub fn corner_radius_mm(&self) -> f64 {
        match *self {
            Self::BullNoseEndmill {
                corner_radius_mm, ..
            }
            | Self::FaceMill {
                corner_radius_mm, ..
            }
            | Self::SlotMill {
                corner_radius_mm, ..
            }
            | Self::DovetailCutter {
                corner_radius_mm, ..
            } => corner_radius_mm.max(0.0),
            Self::BallEndmill { diameter_mm, .. } | Self::LollipopEndmill { diameter_mm, .. } => {
                (0.5 * diameter_mm).max(0.0)
            }
            Self::TaperedBallEndmill {
                tip_diameter_mm, ..
            } => (0.5 * tip_diameter_mm).max(0.0),
            _ => 0.0,
        }
    }

    pub fn flute_length_mm(&self) -> f64 {
        match *self {
            Self::FlatEndmill {
                flute_length_mm, ..
            }
            | Self::BullNoseEndmill {
                flute_length_mm, ..
            }
            | Self::BallEndmill {
                flute_length_mm, ..
            }
            | Self::TaperedBallEndmill {
                flute_length_mm, ..
            }
            | Self::ChamferMill {
                flute_length_mm, ..
            }
            | Self::TwistDrill {
                flute_length_mm, ..
            }
            | Self::FaceMill {
                flute_length_mm, ..
            }
            | Self::ThreadMill {
                flute_length_mm, ..
            }
            | Self::LollipopEndmill {
                flute_length_mm, ..
            } => flute_length_mm,
            Self::SlotMill {
                cutting_thickness_mm,
                ..
            } => cutting_thickness_mm,
            Self::DovetailCutter {
                cutting_height_mm, ..
            } => cutting_height_mm,
        }
    }

    pub fn overall_length_mm(&self) -> f64 {
        match *self {
            Self::FlatEndmill {
                overall_length_mm, ..
            }
            | Self::BullNoseEndmill {
                overall_length_mm, ..
            }
            | Self::BallEndmill {
                overall_length_mm, ..
            }
            | Self::TaperedBallEndmill {
                overall_length_mm, ..
            }
            | Self::ChamferMill {
                overall_length_mm, ..
            }
            | Self::TwistDrill {
                overall_length_mm, ..
            }
            | Self::FaceMill {
                overall_length_mm, ..
            }
            | Self::ThreadMill {
                overall_length_mm, ..
            }
            | Self::LollipopEndmill {
                overall_length_mm, ..
            }
            | Self::SlotMill {
                overall_length_mm, ..
            }
            | Self::DovetailCutter {
                overall_length_mm, ..
            } => overall_length_mm,
        }
    }

    pub fn shank_diameter_mm(&self) -> f64 {
        match *self {
            Self::FlatEndmill {
                shank_diameter_mm, ..
            }
            | Self::BullNoseEndmill {
                shank_diameter_mm, ..
            }
            | Self::BallEndmill {
                shank_diameter_mm, ..
            }
            | Self::TaperedBallEndmill {
                shank_diameter_mm, ..
            }
            | Self::ChamferMill {
                shank_diameter_mm, ..
            }
            | Self::TwistDrill {
                shank_diameter_mm, ..
            }
            | Self::FaceMill {
                shank_diameter_mm, ..
            }
            | Self::ThreadMill {
                shank_diameter_mm, ..
            }
            | Self::LollipopEndmill {
                shank_diameter_mm, ..
            }
            | Self::SlotMill {
                shank_diameter_mm, ..
            }
            | Self::DovetailCutter {
                shank_diameter_mm, ..
            } => shank_diameter_mm,
        }
    }

    pub fn flutes(&self) -> u32 {
        match *self {
            Self::FlatEndmill { flutes, .. }
            | Self::BullNoseEndmill { flutes, .. }
            | Self::BallEndmill { flutes, .. }
            | Self::TaperedBallEndmill { flutes, .. }
            | Self::ChamferMill { flutes, .. }
            | Self::TwistDrill { flutes, .. }
            | Self::FaceMill { flutes, .. }
            | Self::ThreadMill { flutes, .. }
            | Self::LollipopEndmill { flutes, .. }
            | Self::SlotMill { flutes, .. }
            | Self::DovetailCutter { flutes, .. } => flutes,
        }
    }

    /// Included tip angle in radians (`included_angle` for chamfer mills, `point_angle` for drills,
    /// `2 * taper_angle` for tapered ball endmills, `π` for flat-bottomed cutters).
    pub fn tip_angle_rad(&self) -> f64 {
        match *self {
            Self::ChamferMill {
                included_angle_deg, ..
            } => included_angle_deg.to_radians(),
            Self::TaperedBallEndmill {
                taper_angle_deg, ..
            } => (2.0 * taper_angle_deg).to_radians(),
            Self::TwistDrill {
                point_angle_deg, ..
            } => point_angle_deg.to_radians(),
            _ => std::f64::consts::PI,
        }
    }
}

/// Validation failure on a [`Tool`] definition.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ToolValidationError {
    #[error("tool '{name}' has an empty ID or name")]
    EmptyIdentity { name: String },
    #[error("tool '{name}' cutting diameter ({diameter_mm} mm) must be finite and > 0")]
    InvalidDiameter { name: String, diameter_mm: f64 },
    #[error("tool '{name}' flute count must be >= 1")]
    ZeroFlutes { name: String },
    #[error(
        "tool '{name}' flute length ({flute_mm} mm) must be > 0 and <= overall length ({overall_mm} mm)"
    )]
    InvalidLengths {
        name: String,
        flute_mm: f64,
        overall_mm: f64,
    },
    #[error(
        "tool '{name}' stickout length ({stickout_mm} mm) must be >= flute length ({flute_mm} mm)"
    )]
    StickoutShorterThanFlutes {
        name: String,
        stickout_mm: f64,
        flute_mm: f64,
    },
    #[error(
        "bull-nose tool '{name}' corner radius ({radius_mm} mm) must satisfy 0 < R < D/2 ({half_d_mm} mm)"
    )]
    InvalidBullNoseRadius {
        name: String,
        radius_mm: f64,
        half_d_mm: f64,
    },
    #[error("chamfer/drill tool '{name}' angle ({angle_deg}°) must satisfy 0° < angle < 180°")]
    InvalidTipAngle { name: String, angle_deg: f64 },
    #[error(
        "chamfer tool '{name}' tip diameter ({tip_mm} mm) must satisfy 0 <= tip < diameter ({diameter_mm} mm)"
    )]
    InvalidChamferTip {
        name: String,
        tip_mm: f64,
        diameter_mm: f64,
    },
    #[error(
        "face mill '{name}' outside diameter ({outside_mm} mm) must be >= cutting diameter ({cutting_mm} mm)"
    )]
    InvalidFaceMillOutsideDiameter {
        name: String,
        cutting_mm: f64,
        outside_mm: f64,
    },
    #[error(
        "thread mill '{name}' neck diameter ({neck_diameter_mm} mm) must satisfy 0 < neck < cutting diameter ({diameter_mm} mm)"
    )]
    InvalidThreadMillNeck {
        name: String,
        neck_diameter_mm: f64,
        diameter_mm: f64,
    },
    #[error("thread mill '{name}' pitch ({pitch_mm} mm) must be finite and > 0")]
    InvalidThreadMillPitch { name: String, pitch_mm: f64 },
    #[error("thread mill '{name}' teeth count must be >= 1")]
    InvalidThreadMillTeethCount { name: String },
    #[error("thread mill '{name}' thread angle ({angle_deg}°) must be within 29°..=90°")]
    InvalidThreadMillAngle { name: String, angle_deg: f64 },
    #[error(
        "thread mill '{name}' neck length ({neck_length_mm} mm) must satisfy flute length ({flute_mm} mm) <= neck length < overall length ({overall_mm} mm)"
    )]
    InvalidThreadMillReach {
        name: String,
        flute_mm: f64,
        neck_length_mm: f64,
        overall_mm: f64,
    },
    #[error(
        "undercut tool '{name}' neck diameter ({neck_diameter_mm} mm) must satisfy 0 < neck < cutting diameter ({diameter_mm} mm)"
    )]
    InvalidRelievedNeck {
        name: String,
        neck_diameter_mm: f64,
        diameter_mm: f64,
    },
    #[error(
        "undercut tool '{name}' neck length ({neck_length_mm} mm) must satisfy cutting height ({cutting_height_mm} mm) <= neck length < overall length ({overall_mm} mm)"
    )]
    InvalidRelievedReach {
        name: String,
        cutting_height_mm: f64,
        neck_length_mm: f64,
        overall_mm: f64,
    },
    #[error(
        "lollipop endmill '{name}' flute height ({flute_mm} mm) must satisfy 0 < flute <= sphere diameter ({diameter_mm} mm)"
    )]
    InvalidLollipopHeight {
        name: String,
        flute_mm: f64,
        diameter_mm: f64,
    },
    #[error(
        "slot/dovetail tool '{name}' corner radius ({radius_mm} mm) must satisfy 0 <= R <= {max_radius_mm:.3} mm"
    )]
    InvalidUndercutCornerRadius {
        name: String,
        radius_mm: f64,
        max_radius_mm: f64,
    },
    #[error("dovetail cutter '{name}' side angle ({angle_deg}°) must satisfy 15° < angle < 85°")]
    InvalidDovetailAngle { name: String, angle_deg: f64 },
    #[error(
        "dovetail cutter '{name}' neck diameter ({neck_diameter_mm} mm) must satisfy 0 < neck <= derived top diameter ({top_diameter_mm:.3} mm)"
    )]
    InvalidDovetailTopNeck {
        name: String,
        neck_diameter_mm: f64,
        top_diameter_mm: f64,
    },
    #[error(
        "tapered ball endmill '{name}' taper angle ({angle_deg}°) must satisfy 0° < angle < 45°"
    )]
    InvalidTaperAngle { name: String, angle_deg: f64 },
    #[error(
        "tapered ball endmill '{name}' dimensions invalid: tip ({tip_diameter_mm:.3} mm) must satisfy 0 < tip <= shank ({shank_diameter_mm:.3} mm) and flute length ({flute_length_mm:.3} mm) >= tangent height ({min_flute_length_mm:.3} mm)"
    )]
    InvalidTaperedBallDimensions {
        name: String,
        tip_diameter_mm: f64,
        shank_diameter_mm: f64,
        flute_length_mm: f64,
        min_flute_length_mm: f64,
    },
}

/// Complete CNC cutting tool definition with machine metadata and per-material [`CuttingPreset`]s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    pub id: ToolId,
    pub tool_number: u32,
    pub length_offset_number: u32,
    pub diameter_offset_number: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_id: Option<String>,
    /// Original authoring unit (`mm` vs `in`) so imperial cutters display cleanly as `0.2500 in`.
    #[serde(default)]
    pub native_unit: DisplayUnit,
    #[serde(default)]
    pub spindle_direction: SpindleDirection,
    #[serde(default)]
    pub default_coolant: CoolantMode,
    pub stickout_length_mm: f64,
    pub geometry: CutterGeometry,
    #[serde(default)]
    pub presets: Vec<CuttingPreset>,
}

impl Tool {
    /// Validates physical cutter geometry and machine metadata invariants.
    pub fn validate(&self) -> Result<(), ToolValidationError> {
        if self.id.0.trim().is_empty() || self.name.trim().is_empty() {
            return Err(ToolValidationError::EmptyIdentity {
                name: self.name.clone(),
            });
        }
        let d = self.geometry.cutting_diameter_mm();
        if !d.is_finite() || d <= 0.0 {
            return Err(ToolValidationError::InvalidDiameter {
                name: self.name.clone(),
                diameter_mm: d,
            });
        }
        if self.geometry.flutes() == 0 {
            return Err(ToolValidationError::ZeroFlutes {
                name: self.name.clone(),
            });
        }
        let flute_mm = self.geometry.flute_length_mm();
        let overall_mm = self.geometry.overall_length_mm();
        if !flute_mm.is_finite()
            || !overall_mm.is_finite()
            || flute_mm <= 0.0
            || flute_mm > overall_mm + 1e-6
        {
            return Err(ToolValidationError::InvalidLengths {
                name: self.name.clone(),
                flute_mm,
                overall_mm,
            });
        }
        if !self.stickout_length_mm.is_finite() || self.stickout_length_mm + 1e-6 < flute_mm {
            return Err(ToolValidationError::StickoutShorterThanFlutes {
                name: self.name.clone(),
                stickout_mm: self.stickout_length_mm,
                flute_mm,
            });
        }

        match self.geometry {
            CutterGeometry::BullNoseEndmill {
                diameter_mm,
                corner_radius_mm,
                ..
            } => {
                let half_d = 0.5 * diameter_mm;
                if !corner_radius_mm.is_finite()
                    || corner_radius_mm <= 0.0
                    || corner_radius_mm >= half_d - 1e-6
                {
                    return Err(ToolValidationError::InvalidBullNoseRadius {
                        name: self.name.clone(),
                        radius_mm: corner_radius_mm,
                        half_d_mm: half_d,
                    });
                }
            }
            CutterGeometry::ChamferMill {
                diameter_mm,
                tip_diameter_mm,
                included_angle_deg,
                ..
            } => {
                if !included_angle_deg.is_finite()
                    || included_angle_deg <= 0.0
                    || included_angle_deg >= 180.0
                {
                    return Err(ToolValidationError::InvalidTipAngle {
                        name: self.name.clone(),
                        angle_deg: included_angle_deg,
                    });
                }
                if !tip_diameter_mm.is_finite()
                    || tip_diameter_mm < 0.0
                    || tip_diameter_mm >= diameter_mm - 1e-6
                {
                    return Err(ToolValidationError::InvalidChamferTip {
                        name: self.name.clone(),
                        tip_mm: tip_diameter_mm,
                        diameter_mm,
                    });
                }
            }
            CutterGeometry::TwistDrill {
                point_angle_deg, ..
            } => {
                if !point_angle_deg.is_finite()
                    || point_angle_deg <= 0.0
                    || point_angle_deg >= 180.0
                {
                    return Err(ToolValidationError::InvalidTipAngle {
                        name: self.name.clone(),
                        angle_deg: point_angle_deg,
                    });
                }
            }
            CutterGeometry::FaceMill {
                cutting_diameter_mm,
                outside_diameter_mm,
                ..
            } => {
                if !outside_diameter_mm.is_finite()
                    || outside_diameter_mm + 1e-6 < cutting_diameter_mm
                {
                    return Err(ToolValidationError::InvalidFaceMillOutsideDiameter {
                        name: self.name.clone(),
                        cutting_mm: cutting_diameter_mm,
                        outside_mm: outside_diameter_mm,
                    });
                }
            }
            CutterGeometry::ThreadMill {
                diameter_mm,
                neck_diameter_mm,
                neck_length_mm,
                pitch_mm,
                teeth_count,
                thread_angle_deg,
                flute_length_mm,
                overall_length_mm,
                ..
            } => {
                if !neck_diameter_mm.is_finite()
                    || neck_diameter_mm <= 0.0
                    || neck_diameter_mm >= diameter_mm - 1e-6
                {
                    return Err(ToolValidationError::InvalidThreadMillNeck {
                        name: self.name.clone(),
                        neck_diameter_mm,
                        diameter_mm,
                    });
                }
                if !pitch_mm.is_finite() || pitch_mm <= 0.0 {
                    return Err(ToolValidationError::InvalidThreadMillPitch {
                        name: self.name.clone(),
                        pitch_mm,
                    });
                }
                if teeth_count == 0 {
                    return Err(ToolValidationError::InvalidThreadMillTeethCount {
                        name: self.name.clone(),
                    });
                }
                if !thread_angle_deg.is_finite() || !(29.0..=90.0).contains(&thread_angle_deg) {
                    return Err(ToolValidationError::InvalidThreadMillAngle {
                        name: self.name.clone(),
                        angle_deg: thread_angle_deg,
                    });
                }
                if !neck_length_mm.is_finite()
                    || neck_length_mm + 1e-6 < flute_length_mm
                    || overall_length_mm <= neck_length_mm + 1e-6
                {
                    return Err(ToolValidationError::InvalidThreadMillReach {
                        name: self.name.clone(),
                        flute_mm: flute_length_mm,
                        neck_length_mm,
                        overall_mm: overall_length_mm,
                    });
                }
            }
            CutterGeometry::LollipopEndmill {
                diameter_mm,
                neck_diameter_mm,
                neck_length_mm,
                flute_length_mm,
                overall_length_mm,
                ..
            } => {
                if !neck_diameter_mm.is_finite()
                    || neck_diameter_mm <= 0.0
                    || neck_diameter_mm >= diameter_mm - 1e-6
                {
                    return Err(ToolValidationError::InvalidRelievedNeck {
                        name: self.name.clone(),
                        neck_diameter_mm,
                        diameter_mm,
                    });
                }
                if flute_length_mm > diameter_mm + 1e-6 {
                    return Err(ToolValidationError::InvalidLollipopHeight {
                        name: self.name.clone(),
                        flute_mm: flute_length_mm,
                        diameter_mm,
                    });
                }
                if !neck_length_mm.is_finite()
                    || neck_length_mm + 1e-6 < flute_length_mm
                    || overall_length_mm <= neck_length_mm + 1e-6
                {
                    return Err(ToolValidationError::InvalidRelievedReach {
                        name: self.name.clone(),
                        cutting_height_mm: flute_length_mm,
                        neck_length_mm,
                        overall_mm: overall_length_mm,
                    });
                }
            }
            CutterGeometry::SlotMill {
                diameter_mm,
                cutting_thickness_mm,
                corner_radius_mm,
                neck_diameter_mm,
                neck_length_mm,
                overall_length_mm,
                ..
            } => {
                if !neck_diameter_mm.is_finite()
                    || neck_diameter_mm <= 0.0
                    || neck_diameter_mm >= diameter_mm - 1e-6
                {
                    return Err(ToolValidationError::InvalidRelievedNeck {
                        name: self.name.clone(),
                        neck_diameter_mm,
                        diameter_mm,
                    });
                }
                let max_rc = (0.5 * cutting_thickness_mm)
                    .min(0.5 * diameter_mm - 1e-4)
                    .max(0.0);
                if !corner_radius_mm.is_finite()
                    || corner_radius_mm < 0.0
                    || corner_radius_mm > max_rc + 1e-6
                {
                    return Err(ToolValidationError::InvalidUndercutCornerRadius {
                        name: self.name.clone(),
                        radius_mm: corner_radius_mm,
                        max_radius_mm: max_rc,
                    });
                }
                if !neck_length_mm.is_finite()
                    || neck_length_mm + 1e-6 < cutting_thickness_mm
                    || overall_length_mm <= neck_length_mm + 1e-6
                {
                    return Err(ToolValidationError::InvalidRelievedReach {
                        name: self.name.clone(),
                        cutting_height_mm: cutting_thickness_mm,
                        neck_length_mm,
                        overall_mm: overall_length_mm,
                    });
                }
            }
            CutterGeometry::DovetailCutter {
                diameter_mm,
                side_angle_deg,
                cutting_height_mm,
                corner_radius_mm,
                neck_diameter_mm,
                neck_length_mm,
                overall_length_mm,
                ..
            } => {
                if !side_angle_deg.is_finite() || side_angle_deg <= 15.0 || side_angle_deg >= 85.0 {
                    return Err(ToolValidationError::InvalidDovetailAngle {
                        name: self.name.clone(),
                        angle_deg: side_angle_deg,
                    });
                }
                let max_rc = (0.5 * cutting_height_mm)
                    .min(0.5 * diameter_mm - 1e-4)
                    .max(0.0);
                if !corner_radius_mm.is_finite()
                    || corner_radius_mm < 0.0
                    || corner_radius_mm > max_rc + 1e-6
                {
                    return Err(ToolValidationError::InvalidUndercutCornerRadius {
                        name: self.name.clone(),
                        radius_mm: corner_radius_mm,
                        max_radius_mm: max_rc,
                    });
                }
                if !neck_diameter_mm.is_finite()
                    || neck_diameter_mm <= 0.0
                    || neck_diameter_mm >= diameter_mm - 1e-6
                {
                    return Err(ToolValidationError::InvalidRelievedNeck {
                        name: self.name.clone(),
                        neck_diameter_mm,
                        diameter_mm,
                    });
                }
                let top_d = CutterGeometry::dovetail_top_diameter_mm(
                    diameter_mm,
                    side_angle_deg,
                    cutting_height_mm,
                    corner_radius_mm,
                );
                if !top_d.is_finite() || top_d <= 1e-4 || neck_diameter_mm > top_d + 1e-6 {
                    return Err(ToolValidationError::InvalidDovetailTopNeck {
                        name: self.name.clone(),
                        neck_diameter_mm,
                        top_diameter_mm: top_d.max(0.0),
                    });
                }
                if !neck_length_mm.is_finite()
                    || neck_length_mm + 1e-6 < cutting_height_mm
                    || overall_length_mm <= neck_length_mm + 1e-6
                {
                    return Err(ToolValidationError::InvalidRelievedReach {
                        name: self.name.clone(),
                        cutting_height_mm,
                        neck_length_mm,
                        overall_mm: overall_length_mm,
                    });
                }
            }
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                ..
            } => {
                if !taper_angle_deg.is_finite() || taper_angle_deg <= 0.0 || taper_angle_deg >= 45.0
                {
                    return Err(ToolValidationError::InvalidTaperAngle {
                        name: self.name.clone(),
                        angle_deg: taper_angle_deg,
                    });
                }
                let (_, z_tan) =
                    CutterGeometry::tapered_ball_tangent_point_mm(tip_diameter_mm, taper_angle_deg);
                if !shank_diameter_mm.is_finite()
                    || shank_diameter_mm <= 0.0
                    || tip_diameter_mm > shank_diameter_mm + 1e-6
                    || flute_length_mm + 1e-6 < z_tan
                {
                    return Err(ToolValidationError::InvalidTaperedBallDimensions {
                        name: self.name.clone(),
                        tip_diameter_mm,
                        shank_diameter_mm,
                        flute_length_mm,
                        min_flute_length_mm: z_tan,
                    });
                }
            }
            CutterGeometry::FlatEndmill { .. } | CutterGeometry::BallEndmill { .. } => {}
        }

        Ok(())
    }

    /// Injects tool-scoped variables (`tool_d`, `tool_r`, `flute_len`, `flutes`, `tip_angle`)
    /// into an [`EvalContext`] per `01-architecture.md`.
    pub fn populate_eval_context(&self, ctx: &mut EvalContext) {
        let d = self.geometry.cutting_diameter_mm();
        ctx.set_var("tool_d", d);
        ctx.set_var("tool_r", 0.5 * d);
        ctx.set_var("flute_len", self.geometry.flute_length_mm());
        ctx.set_scalar_var("flutes", self.geometry.flutes() as f64);
        ctx.set_scalar_var("tip_angle", self.geometry.tip_angle_rad());
    }

    /// Formats a concise display label such as `"T1 — Ø6.000 mm Flat Endmill (6mm 3FL Carbide)"`.
    pub fn summary_label(&self) -> String {
        let d = self.geometry.cutting_diameter_mm();
        format!(
            "T{} — Ø{} {} ({})",
            self.tool_number,
            self.native_unit.format_length(d),
            self.geometry.kind_label(),
            self.name
        )
    }
}

/// Returns `true` when `candidate` is an exact machine-swap match for `reference`:
/// identical [`ToolId`], same [`CutterGeometry`] variant, and cutting diameter within `1e-3 mm`.
pub fn is_exact_tool_match(candidate: &Tool, reference: &Tool) -> bool {
    candidate.id == reference.id
        && std::mem::discriminant(&candidate.geometry)
            == std::mem::discriminant(&reference.geometry)
        && (candidate.geometry.cutting_diameter_mm() - reference.geometry.cutting_diameter_mm())
            .abs()
            < 1e-3
}

/// Ranks `candidates` as replacements for `reference` in deterministic preference order:
/// 1. Same [`CutterGeometry`] variant first,
/// 2. Closest cutting diameter (`mm`),
/// 3. Closest flute count,
/// 4. Lowest `tool_number`,
/// 5. Lexicographic `id`.
pub fn rank_replacement_tools(reference: &Tool, candidates: &[Tool]) -> Vec<Tool> {
    let ref_disc = std::mem::discriminant(&reference.geometry);
    let ref_dia = reference.geometry.cutting_diameter_mm();
    let ref_flutes = reference.geometry.flutes();

    let mut ranked = candidates.to_vec();
    ranked.sort_by(|a, b| {
        let a_same = std::mem::discriminant(&a.geometry) == ref_disc;
        let b_same = std::mem::discriminant(&b.geometry) == ref_disc;
        b_same
            .cmp(&a_same)
            .then_with(|| {
                let da = (a.geometry.cutting_diameter_mm() - ref_dia).abs();
                let db = (b.geometry.cutting_diameter_mm() - ref_dia).abs();
                da.total_cmp(&db)
            })
            .then_with(|| {
                let fa = a.geometry.flutes().abs_diff(ref_flutes);
                let fb = b.geometry.flutes().abs_diff(ref_flutes);
                fa.cmp(&fb)
            })
            .then_with(|| a.tool_number.cmp(&b.tool_number))
            .then_with(|| a.id.cmp(&b.id))
    });
    ranked
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn make_tapered_ball(
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        overall_length_mm: f64,
        shank_diameter_mm: f64,
        flutes: u32,
    ) -> Tool {
        Tool {
            id: ToolId("tb_test".to_string()),
            tool_number: 28,
            length_offset_number: 28,
            diameter_offset_number: 28,
            name: "5° R0.5mm Tapered Ball".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Disabled,
            stickout_length_mm: overall_length_mm.min(flute_length_mm.max(1.0) + 5.0),
            geometry: CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                overall_length_mm,
                shank_diameter_mm,
                flutes,
            },
            presets: Vec::new(),
        }
    }

    #[test]
    fn tapered_ball_validation_and_serde_backward_compatibility() {
        let valid = make_tapered_ball(1.0, 5.0, 15.0, 38.0, 3.175, 2);
        valid.validate().unwrap();
        assert_eq!(valid.geometry.kind_label(), "Tapered Ball Endmill");
        assert!((valid.geometry.cutting_diameter_mm() - 1.0).abs() < 1e-12);
        assert!((valid.geometry.tip_diameter_mm() - 1.0).abs() < 1e-12);
        assert!((valid.geometry.corner_radius_mm() - 0.5).abs() < 1e-12);
        assert!((valid.geometry.max_cutting_diameter_mm() - 3.175).abs() < 1e-9);

        // Zero tip diameter rejected
        assert!(matches!(
            make_tapered_ball(0.0, 5.0, 15.0, 38.0, 3.175, 2).validate(),
            Err(ToolValidationError::InvalidDiameter { .. })
        ));
        // Out-of-range taper angles rejected (0°, negative, >= 45°)
        for bad_angle in [0.0, -2.0, 45.0, 60.0, f64::NAN] {
            assert!(matches!(
                make_tapered_ball(1.0, bad_angle, 15.0, 38.0, 3.175, 2).validate(),
                Err(ToolValidationError::InvalidTaperAngle { .. })
            ));
        }
        // Tip wider than shank rejected
        assert!(matches!(
            make_tapered_ball(4.0, 5.0, 15.0, 38.0, 3.175, 2).validate(),
            Err(ToolValidationError::InvalidTaperedBallDimensions { .. })
        ));
        // Flute shorter than tangent hemisphere height rejected
        assert!(matches!(
            make_tapered_ball(2.0, 5.0, 0.2, 38.0, 3.175, 2).validate(),
            Err(ToolValidationError::InvalidTaperedBallDimensions { .. })
        ));
        // Zero flutes rejected
        assert!(matches!(
            make_tapered_ball(1.0, 5.0, 15.0, 38.0, 3.175, 0).validate(),
            Err(ToolValidationError::ZeroFlutes { .. })
        ));

        // TOML round-trip of TaperedBallEndmill & backward compatibility of legacy BallEndmill
        let toml_tb = toml::to_string(&valid.geometry).unwrap();
        assert!(toml_tb.contains("type = \"tapered_ball_endmill\""));
        let decoded_tb: CutterGeometry = toml::from_str(&toml_tb).unwrap();
        assert_eq!(decoded_tb, valid.geometry);

        let legacy_ball_toml = r#"
type = "ball_endmill"
diameter_mm = 3.175
flute_length_mm = 10.0
overall_length_mm = 38.0
shank_diameter_mm = 3.175
flutes = 2
"#;
        let decoded_ball: CutterGeometry = toml::from_str(legacy_ball_toml).unwrap();
        assert!(matches!(
            decoded_ball,
            CutterGeometry::BallEndmill { diameter_mm, flutes: 2, .. } if (diameter_mm - 3.175).abs() < 1e-12
        ));
    }

    #[test]
    fn cutter_kind_from_slug_covers_all_11_variants_and_rejects_unknown() {
        for kind in CutterKind::ALL {
            assert_eq!(CutterKind::from_slug(kind.canonical_slug()).unwrap(), kind);
            assert_eq!(
                CutterKind::from_slug(&kind.canonical_slug().replace('-', "_")).unwrap(),
                kind
            );
        }
        let aliases = [
            ("flat_endmill", CutterKind::FlatEndmill),
            ("endmill", CutterKind::FlatEndmill),
            ("bull_nose", CutterKind::BullNoseEndmill),
            ("bullnose", CutterKind::BullNoseEndmill),
            ("ball-endmill", CutterKind::BallEndmill),
            ("tapered_ball", CutterKind::TaperedBallEndmill),
            ("tapered-ball-nose", CutterKind::TaperedBallEndmill),
            ("v-bit", CutterKind::ChamferMill),
            ("vbit", CutterKind::ChamferMill),
            ("twist-drill", CutterKind::TwistDrill),
            ("face_mill", CutterKind::FaceMill),
            ("thread_mill", CutterKind::ThreadMill),
            ("lollipop-cutter", CutterKind::LollipopEndmill),
            ("lollipop_endmill", CutterKind::LollipopEndmill),
            ("slot_mill", CutterKind::SlotMill),
            ("t-slot", CutterKind::SlotMill),
            ("dovetail-cutter", CutterKind::DovetailCutter),
        ];
        for (raw, expected) in aliases {
            assert_eq!(
                CutterKind::from_slug(raw).unwrap(),
                expected,
                "failed alias {raw}"
            );
        }
        for bad in ["", "   ", "laser-beam", "unknown_cutter", "flat2"] {
            assert!(
                CutterKind::from_slug(bad).is_err(),
                "expected error for unknown cutter slug '{bad}'"
            );
        }
    }

    #[test]
    fn default_for_kind_is_valid_across_all_11_kinds_including_micro_bull_nose_and_lollipop() {
        for kind in CutterKind::ALL {
            for dia in [0.15, 0.35, 1.0, 6.0, 12.0, 50.0] {
                let geom = CutterGeometry::default_for_kind(kind, dia);
                assert_eq!(geom.kind(), kind);
                assert!((geom.cutting_diameter_mm() - dia).abs() < 1e-12);
                let tool = Tool {
                    id: ToolId(format!("t_{}_{dia}", kind.id_prefix())),
                    tool_number: 1,
                    length_offset_number: 1,
                    diameter_offset_number: 1,
                    name: format!("Default {}", kind.label()),
                    vendor: None,
                    product_id: None,
                    native_unit: DisplayUnit::Millimeter,
                    spindle_direction: SpindleDirection::Cw,
                    default_coolant: CoolantMode::Flood,
                    stickout_length_mm: geom.default_stickout_length_mm(),
                    geometry: geom.clone(),
                    presets: Vec::new(),
                };
                tool.validate()
                    .unwrap_or_else(|e| panic!("kind={kind:?} dia={dia} invalid: {e}"));

                match geom {
                    CutterGeometry::BullNoseEndmill {
                        diameter_mm,
                        corner_radius_mm,
                        ..
                    } => {
                        assert!(corner_radius_mm > 0.0);
                        assert!(
                            corner_radius_mm < 0.5 * diameter_mm,
                            "micro bull-nose corner_radius {corner_radius_mm} must be < half dia {}",
                            0.5 * diameter_mm
                        );
                    }
                    CutterGeometry::LollipopEndmill {
                        diameter_mm,
                        neck_diameter_mm,
                        flute_length_mm,
                        ..
                    } => {
                        let expected_h = CutterGeometry::lollipop_sphere_height_mm(
                            diameter_mm,
                            neck_diameter_mm,
                        );
                        assert!((flute_length_mm - expected_h).abs() < 1e-12);
                    }
                    CutterGeometry::FaceMill {
                        cutting_diameter_mm,
                        outside_diameter_mm,
                        ..
                    } => {
                        assert!((outside_diameter_mm - (cutting_diameter_mm + 2.0)).abs() < 1e-12);
                    }
                    CutterGeometry::TwistDrill {
                        point_angle_deg,
                        flutes,
                        ..
                    } => {
                        assert_eq!(flutes, 2);
                        assert!((point_angle_deg - 118.0).abs() < 1e-12);
                    }
                    _ => {}
                }
            }
        }

        // Switching a standard 6 mm flat endmill to TaperedBallEndmill keeps a tapered tip < shank
        let std_flat = CutterGeometry::default_for_kind(CutterKind::FlatEndmill, 6.0);
        let switched_tb =
            CutterGeometry::default_for_kind_preserving(CutterKind::TaperedBallEndmill, &std_flat);
        if let CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            shank_diameter_mm,
            ..
        } = switched_tb
        {
            assert!(
                tip_diameter_mm < shank_diameter_mm,
                "switched TaperedBallEndmill must taper from a smaller tip to shank"
            );
            let upper = CutterGeometry::tapered_ball_top_diameter_mm(
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
            );
            assert!(
                upper > tip_diameter_mm,
                "switched TaperedBallEndmill derived upper diameter ({upper}) must exceed tip ({tip_diameter_mm})"
            );
        } else {
            panic!("expected TaperedBallEndmill");
        }

        // Switching a micro 0.15 mm flat endmill to bull-nose preserves validity
        let micro_flat = CutterGeometry::default_for_kind(CutterKind::FlatEndmill, 0.15);
        for target in CutterKind::ALL {
            let switched = CutterGeometry::default_for_kind_preserving(target, &micro_flat);
            let tool = Tool {
                id: ToolId("micro_switch".to_string()),
                tool_number: 2,
                length_offset_number: 2,
                diameter_offset_number: 2,
                name: "Micro Switched".to_string(),
                vendor: None,
                product_id: None,
                native_unit: DisplayUnit::Millimeter,
                spindle_direction: SpindleDirection::Cw,
                default_coolant: CoolantMode::Disabled,
                stickout_length_mm: switched.default_stickout_length_mm(),
                geometry: switched,
                presets: Vec::new(),
            };
            tool.validate()
                .unwrap_or_else(|e| panic!("preserving switch to {target:?} invalid: {e}"));
        }
    }
}
