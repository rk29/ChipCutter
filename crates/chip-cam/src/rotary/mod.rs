//! Configurable 4th-axis rotary kinematics, cylindrical coordinate transforms, inverse-time (`G93`)
//! and angular (`G94`) feedrate helpers, and multi-turn / shortest-path unwinding (`03-setups-wcs.md`
//! & Milestone 19).

mod indexed;
mod surface_drop;
mod window;

use chip_math::{Aabb3, DVec3, EvalContext, ParamLength};
use serde::{Deserialize, Serialize};

use crate::{
    heights::HeightReference,
    stock::{ResolvedStockGeometry, StockAxis},
    workholding::{FixtureBody, FixtureKind},
};

pub use indexed::{build_indexed_virtual_setup, compute_index_angle_for_normal};
#[cfg(test)]
pub use surface_drop::{build_rotated_strip_mesh, drop_cutter_rotary_at};
pub use surface_drop::{
    detect_rotary_axial_undercut_warning, drop_cutter_rotary_z_rel, estimate_rotary_flank_cos_phi,
    mesh_has_steep_circumferential_overhang,
};
pub use window::{
    ResolvedRotaryWindow, RotaryWindowInput, project_selections_onto_rotary_axis,
    resolve_rotary_window, validate_toolpath_rotary_chuck_clearance,
};

/// Principal Setup WCS axis around which the 4th-axis rotary chuck rotates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotaryAxisKind {
    /// Rotary axis aligned along WCS `X` (standard `A`-axis).
    #[default]
    XAxis,
    /// Rotary axis aligned along WCS `Y` (standard `B`-axis).
    YAxis,
    /// Rotary axis aligned along WCS `Z` (standard `C`-axis rotary table).
    ZAxis,
}

impl RotaryAxisKind {
    pub const ALL: [Self; 3] = [Self::XAxis, Self::YAxis, Self::ZAxis];

    pub const fn label(self) -> &'static str {
        match self {
            Self::XAxis => "X Axis (A-Axis)",
            Self::YAxis => "Y Axis (B-Axis)",
            Self::ZAxis => "Z Axis (C-Axis)",
        }
    }

    pub const fn default_letter(self) -> char {
        match self {
            Self::XAxis => 'A',
            Self::YAxis => 'B',
            Self::ZAxis => 'C',
        }
    }

    pub const fn to_stock_axis(self) -> StockAxis {
        match self {
            Self::XAxis => StockAxis::X,
            Self::YAxis => StockAxis::Y,
            Self::ZAxis => StockAxis::Z,
        }
    }

    /// Right-handed orthonormal basis `(e1, e2, u_axis)` such that `e1 × e2 = u_axis`.
    ///
    /// For `XAxis` (`A`) and `YAxis` (`B`), `e1 = +Z` so `θ = 0°` always points straight up
    /// toward the spindle. For `ZAxis` (`C`), `e1 = +X` and `e2 = +Y`.
    pub const fn basis(self) -> (DVec3, DVec3, DVec3) {
        match self {
            Self::XAxis => (
                DVec3::new(0.0, 0.0, 1.0),
                DVec3::new(0.0, -1.0, 0.0),
                DVec3::new(1.0, 0.0, 0.0),
            ),
            Self::YAxis => (
                DVec3::new(0.0, 0.0, 1.0),
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
            ),
            Self::ZAxis => (
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(0.0, 1.0, 0.0),
                DVec3::new(0.0, 0.0, 1.0),
            ),
        }
    }

    /// Unit vector along the rotary axis in Setup WCS coordinates.
    pub const fn axis_unit(self) -> DVec3 {
        self.basis().2
    }

    /// Human-readable labels for the two perpendicular centerline offset coordinates `(e1, e2)`.
    pub const fn offset_axis_labels(self) -> (&'static str, &'static str) {
        match self {
            Self::XAxis => ("Center Y", "Center Z"),
            Self::YAxis => ("Center X", "Center Z"),
            Self::ZAxis => ("Center X", "Center Y"),
        }
    }
}

/// Positive angular rotation polarity around the configured rotary axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotaryDirection {
    /// Standard ISO right-hand rule (`+θ` curls CCW when looking from `+axis` toward origin).
    #[default]
    RightHandCcw,
    /// Inverted polarity (`+θ` curls CW when looking from `+axis` toward origin).
    LeftHandCw,
}

impl RotaryDirection {
    pub const ALL: [Self; 2] = [Self::RightHandCcw, Self::LeftHandCw];

    pub const fn label(self) -> &'static str {
        match self {
            Self::RightHandCcw => "Right-Hand Rule (CCW)",
            Self::LeftHandCw => "Inverted (CW)",
        }
    }

    #[inline]
    pub const fn sign(self) -> f64 {
        match self {
            Self::RightHandCcw => 1.0,
            Self::LeftHandCw => -1.0,
        }
    }
}

/// Active 4th-axis kinematic drive mode on a [`crate::setup::Setup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotaryDriveMode {
    /// Standard 3-axis `X/Y/Z` setup (no rotary axis active).
    #[default]
    Disabled3Axis,
    /// Centerline-locked rotary mode driving two linear axes + rotary (`Z+X+A` or `Z+Y+B`).
    TwoLinearPlusRotary,
    /// Positional `3+1` multi-face indexing between 2.5D/3-axis operations.
    Indexed3Plus1,
    /// Full simultaneous 4-axis milling operating `X + Y + Z + Rotary` together.
    Simultaneous4Axis,
}

impl RotaryDriveMode {
    pub const ALL: [Self; 4] = [
        Self::Disabled3Axis,
        Self::TwoLinearPlusRotary,
        Self::Indexed3Plus1,
        Self::Simultaneous4Axis,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled3Axis => "Disabled (3-Axis)",
            Self::TwoLinearPlusRotary => "2-Linear + Rotary (Z+X / Z+Y)",
            Self::Indexed3Plus1 => "Indexed 3+1 Positioning",
            Self::Simultaneous4Axis => "Simultaneous 4-Axis (X+Y+Z+R)",
        }
    }

    #[inline]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Disabled3Axis)
    }
}

pub use chip_cl::RotaryUnwindMode;

fn default_zero_len() -> ParamLength {
    ParamLength::from_mm(0.0)
}

fn default_rotary_clearance_offset() -> ParamLength {
    ParamLength::from_mm(10.0)
}

fn default_chuck_length() -> ParamLength {
    ParamLength::from_mm(20.0)
}

fn default_chuck_diameter() -> ParamLength {
    ParamLength::from_mm(65.0)
}

fn default_wrap_radius() -> ParamLength {
    ParamLength {
        expr: Some("rotary_radius".to_string()),
        value_mm: 20.0,
    }
}

/// Per-operation 4th-axis rotary orientation or cylindrical wrapping configuration (`Operation::rotary`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum OperationRotaryMode {
    /// Standard 3-axis (or `0°` unrotated) operation.
    #[default]
    None,
    /// Positional **`3+1` Indexed** machining: rotates the rotary axis to `angle_deg` at safe
    /// clearance radius before executing the operation along the indexed `+Z` spindle direction.
    Indexed3Plus1 {
        #[serde(default)]
        angle_deg: f64,
    },
    /// **2-Linear + Rotary Cylindrical Wrapping** (`Z+X+A` or `Z+Y+B`): wraps a flat 2D operation
    /// (`Contour2D`, `Pocket2D`, `ChamferTrace`, `VCarve`, `DrillBore`) onto `wrap_radius` while
    /// strictly locking the cross-axis at the rotary centerline.
    WrapCylinder {
        #[serde(default = "default_wrap_radius")]
        wrap_radius: ParamLength,
        #[serde(default = "default_zero_len")]
        axial_offset: ParamLength,
        #[serde(default)]
        angle_offset_deg: f64,
    },
}

impl OperationRotaryMode {
    #[inline]
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::None => "None (0° / Standard)",
            Self::Indexed3Plus1 { .. } => "Indexed 3+1 Angle",
            Self::WrapCylinder { .. } => "Wrap 2D on Cylinder (Z+X / Z+Y)",
        }
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        if let Self::WrapCylinder {
            wrap_radius,
            axial_offset,
            ..
        } = self
        {
            let _ = wrap_radius.reevaluate(ctx);
            let _ = axial_offset.reevaluate(ctx);
        }
    }
}

/// Setup-level 4th-axis rotary kinematics configuration (`Setup::rotary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotaryConfig {
    #[serde(default)]
    pub mode: RotaryDriveMode,
    #[serde(default)]
    pub axis: RotaryAxisKind,
    #[serde(default)]
    pub direction: RotaryDirection,
    /// Optional explicit G-code axis letter override (`'A'`, `'B'`, or `'C'`); `None` uses `axis.default_letter()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_letter_override: Option<char>,
    /// Perpendicular WCS offset of the rotary centerline from `(0, 0, 0)` along the two non-rotary axes:
    /// - `XAxis`: `[center_y_wcs, center_z_wcs]`
    /// - `YAxis`: `[center_x_wcs, center_z_wcs]`
    /// - `ZAxis`: `[center_x_wcs, center_y_wcs]`
    #[serde(default = "default_center_offset_pair")]
    pub center_offset_wcs: [ParamLength; 2],
    /// Extra radial clearance (`mm`) added outside the stock's outer radius for safe index rotations.
    #[serde(default = "default_rotary_clearance_offset")]
    pub clearance_radial_offset: ParamLength,
    /// When `false` (default), the rotary chuck sits at the `-u` stock end; when `true`, at `+u`.
    #[serde(default)]
    pub chuck_end_positive: bool,
    /// Axial keep-out collar length (`mm`) representing the rotary chuck jaws.
    #[serde(default = "default_chuck_length")]
    pub chuck_length: ParamLength,
    /// Outer diameter (`mm`) of the rotary chuck body for viewport gizmo & collision checks.
    #[serde(default = "default_chuck_diameter")]
    pub chuck_diameter: ParamLength,
    #[serde(default)]
    pub unwind_mode: RotaryUnwindMode,
}

fn default_center_offset_pair() -> [ParamLength; 2] {
    [default_zero_len(), default_zero_len()]
}

impl Default for RotaryConfig {
    fn default() -> Self {
        Self {
            mode: RotaryDriveMode::Disabled3Axis,
            axis: RotaryAxisKind::XAxis,
            direction: RotaryDirection::RightHandCcw,
            axis_letter_override: None,
            center_offset_wcs: default_center_offset_pair(),
            clearance_radial_offset: default_rotary_clearance_offset(),
            chuck_end_positive: false,
            chuck_length: default_chuck_length(),
            chuck_diameter: default_chuck_diameter(),
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }
    }
}

impl RotaryConfig {
    #[inline]
    pub const fn is_disabled(&self) -> bool {
        !self.mode.is_enabled()
    }

    #[inline]
    pub const fn is_enabled(&self) -> bool {
        self.mode.is_enabled()
    }

    /// Effective rotary axis letter (`'A'`, `'B'`, or `'C'`).
    pub fn effective_axis_letter(&self) -> char {
        self.axis_letter_override
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| matches!(c, 'A' | 'B' | 'C'))
            .unwrap_or_else(|| self.axis.default_letter())
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        let _ = self.center_offset_wcs[0].reevaluate(ctx);
        let _ = self.center_offset_wcs[1].reevaluate(ctx);
        let _ = self.clearance_radial_offset.reevaluate(ctx);
        let _ = self.chuck_length.reevaluate(ctx);
        let _ = self.chuck_diameter.reevaluate(ctx);
    }

    /// Resolves this [`RotaryConfig`] against the evaluated Setup WCS stock bounds.
    pub fn resolve(
        &self,
        stock: &ResolvedStockGeometry,
        eval_ctx: &EvalContext,
    ) -> Option<ResolvedRotaryConfig> {
        self.resolve_with_fixtures(stock, eval_ctx, &[])
    }

    /// Resolves this [`RotaryConfig`] against `stock` and any enabled [`FixtureKind::RotaryModule`]
    /// workholding fixture on the setup so the rotary axial keep-out envelope reflects the real
    /// jaw tip and optional tailstock live-center tip.
    ///
    /// Bit-for-bit identical to [`Self::resolve`] when no enabled `RotaryModule` fixture is present.
    pub fn resolve_with_fixtures(
        &self,
        stock: &ResolvedStockGeometry,
        eval_ctx: &EvalContext,
        fixtures: &[FixtureBody],
    ) -> Option<ResolvedRotaryConfig> {
        if self.is_disabled() {
            return None;
        }
        let mut cfg = self.clone();
        cfg.reevaluate(eval_ctx);

        let a = cfg.center_offset_wcs[0].value_mm;
        let b = cfg.center_offset_wcs[1].value_mm;
        let center_wcs = match cfg.axis {
            RotaryAxisKind::XAxis => DVec3::new(0.0, a, b),
            RotaryAxisKind::YAxis => DVec3::new(a, 0.0, b),
            RotaryAxisKind::ZAxis => DVec3::new(a, b, 0.0),
        };

        let (stock_u_min, stock_u_max, stock_outer_radius_mm) =
            compute_stock_rotary_envelope(stock, cfg.axis, center_wcs);
        let clearance_offset = cfg.clearance_radial_offset.value_mm.max(0.0);
        let clearance_radius_mm = stock_outer_radius_mm + clearance_offset;
        let chuck_len = cfg.chuck_length.value_mm.max(0.0);
        let mut chuck_radius_mm = (0.5 * cfg.chuck_diameter.value_mm).max(stock_outer_radius_mm);
        let (mut chuck_u_min, mut chuck_u_max) = if cfg.chuck_end_positive {
            (stock_u_max, stock_u_max + chuck_len)
        } else {
            (stock_u_min - chuck_len, stock_u_min)
        };
        let mut tailstock_tip_u_mm = None;

        if let Some(rot_spec) = fixtures.iter().find_map(|f| {
            if !f.enabled {
                return None;
            }
            match &f.kind {
                FixtureKind::RotaryModule(spec) if spec.axis == cfg.axis => Some(spec),
                _ => None,
            }
        }) {
            let mut eval_spec = (**rot_spec).clone();
            eval_spec.reevaluate(eval_ctx);
            let placement = eval_spec.resolve_placement(stock);
            let fix_chuck_len = eval_spec.chuck_length.value_mm.max(0.0);
            if eval_spec.chuck_end_positive == cfg.chuck_end_positive {
                if cfg.chuck_end_positive {
                    chuck_u_min = placement.jaw_tip_u_mm.min(placement.chuck_face_u_mm);
                    chuck_u_max =
                        (placement.chuck_face_u_mm + fix_chuck_len).max(placement.jaw_tip_u_mm);
                } else {
                    chuck_u_min =
                        (placement.chuck_face_u_mm - fix_chuck_len).min(placement.jaw_tip_u_mm);
                    chuck_u_max = placement.jaw_tip_u_mm.max(placement.chuck_face_u_mm);
                }
                chuck_radius_mm =
                    (0.5 * eval_spec.chuck_diameter.value_mm).max(stock_outer_radius_mm);
                tailstock_tip_u_mm = placement.tailstock_tip_u_mm;
            }
        }

        Some(ResolvedRotaryConfig {
            mode: cfg.mode,
            axis: cfg.axis,
            direction: cfg.direction,
            axis_letter: cfg.effective_axis_letter(),
            center_wcs,
            stock_u_min,
            stock_u_max,
            stock_outer_radius_mm,
            clearance_radius_mm,
            chuck_end_positive: cfg.chuck_end_positive,
            chuck_u_min,
            chuck_u_max,
            chuck_radius_mm,
            tailstock_tip_u_mm,
            unwind_mode: cfg.unwind_mode,
        })
    }
}

/// Concrete resolved 4th-axis rotary kinematics in canonical Setup WCS millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedRotaryConfig {
    pub mode: RotaryDriveMode,
    pub axis: RotaryAxisKind,
    pub direction: RotaryDirection,
    pub axis_letter: char,
    /// Point lying on the rotary centerline in Setup WCS (`mm`).
    pub center_wcs: DVec3,
    /// Axial span `[u_min, u_max]` of the raw stock along `axis.axis_unit()`.
    pub stock_u_min: f64,
    pub stock_u_max: f64,
    /// Maximum outer radius (`mm`) of the raw stock relative to `center_wcs`.
    pub stock_outer_radius_mm: f64,
    /// Safe radial clearance radius (`mm`) for indexed rotary positioning moves.
    pub clearance_radius_mm: f64,
    pub chuck_end_positive: bool,
    pub chuck_u_min: f64,
    pub chuck_u_max: f64,
    pub chuck_radius_mm: f64,
    /// Optional axial coordinate (`mm` along `axis`) of an enabled [`FixtureKind::RotaryModule`]
    /// tailstock live-center tip on the end opposite the chuck (`None` when no tailstock is active).
    pub tailstock_tip_u_mm: Option<f64>,
    pub unwind_mode: RotaryUnwindMode,
}

impl ResolvedRotaryConfig {
    /// Rotates a WCS point around this rotary axis by `angle_deg` honoring `self.direction`.
    #[inline]
    pub fn rotate_point_wcs(&self, pt_wcs: DVec3, angle_deg: f64) -> DVec3 {
        rotate_point_about_axis(
            pt_wcs,
            self.center_wcs,
            self.axis,
            angle_deg,
            self.direction,
        )
    }

    /// Transforms a WCS point into cylindrical coordinates `(u_axial_mm, theta_rad, radius_mm)`
    /// relative to this rotary centerline (`θ = 0` along `e1`, increasing with `self.direction`).
    #[inline]
    pub fn wcs_to_cylindrical(&self, pt_wcs: DVec3) -> (f64, f64, f64) {
        wcs_to_cylindrical(pt_wcs, self)
    }

    /// Converts cylindrical coordinates `(u_axial_mm, theta_rad, radius_mm)` back into Setup WCS.
    #[inline]
    pub fn cylindrical_to_wcs(&self, u_axial: f64, theta_rad: f64, radius_mm: f64) -> DVec3 {
        cylindrical_to_wcs(u_axial, theta_rad, radius_mm, self)
    }

    /// Resolves canonical `(r_max, r_min)` radial bounds (`mm` from rotary centerline) for a
    /// native 4th-axis rotary operation.
    ///
    /// When `top_height_ref == HeightReference::StockTop`, `r_max` starts from the circumscribed
    /// stock outer radius (`self.stock_outer_radius_mm + top_offset_mm`, e.g., `half * sqrt(2)`
    /// for square box stock) rather than the flat Z-top height (`half`), clamped cleanly to
    /// `[r_min, self.stock_outer_radius_mm.max(r_min)]`.
    #[inline]
    pub fn resolve_radial_bounds(
        &self,
        top_height_ref: HeightReference,
        top_offset_mm: f64,
        top_z_wcs: f64,
        bottom_z_wcs: f64,
    ) -> (f64, f64) {
        let r_floor = (bottom_z_wcs - self.center_wcs.z).max(0.0);
        let r_top_requested = if top_height_ref == HeightReference::StockTop {
            self.stock_outer_radius_mm + top_offset_mm
        } else {
            top_z_wcs - self.center_wcs.z
        };
        let r_ceiling = if r_top_requested < self.stock_outer_radius_mm - 1e-6 {
            r_top_requested.clamp(r_floor, self.stock_outer_radius_mm.max(r_floor))
        } else {
            self.stock_outer_radius_mm.max(r_floor)
        };
        (r_ceiling, r_floor)
    }
}

/// Computes `(u_min, u_max, max_radius_mm)` of `stock` relative to `center_wcs` along `axis`.
pub fn compute_stock_rotary_envelope(
    stock: &ResolvedStockGeometry,
    axis: RotaryAxisKind,
    center_wcs: DVec3,
) -> (f64, f64, f64) {
    let (e1, e2, u_vec) = axis.basis();
    match *stock {
        ResolvedStockGeometry::Cylinder {
            axis: stock_axis,
            center_wcs: cyl_center,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } if stock_axis == axis.to_stock_axis() && stock.is_axis_aligned() => {
            let perp = cyl_center - center_wcs;
            let ecc = perp.dot(e1).hypot(perp.dot(e2));
            (min_axial_mm, max_axial_mm, radius_mm + ecc)
        }
        ResolvedStockGeometry::Box { aabb_wcs, .. } => {
            if stock.is_axis_aligned() {
                aabb_rotary_envelope(&aabb_wcs, axis, center_wcs)
            } else {
                points_rotary_envelope(&stock.corners_wcs(), axis, center_wcs)
            }
        }
        ResolvedStockGeometry::Cylinder {
            center_wcs: cyl_center,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            aabb_wcs,
            ..
        } => {
            if stock.is_axis_aligned() {
                aabb_rotary_envelope(&aabb_wcs, axis, center_wcs)
            } else if let Some((ce1, ce2, cu)) = stock.cylinder_orthonormal_basis() {
                const N: usize = 64;
                let half_len = 0.5 * (max_axial_mm - min_axial_mm).abs();
                let mut u_min = f64::INFINITY;
                let mut u_max = f64::NEG_INFINITY;
                let mut r_max = 0.0_f64;
                for sign in [-1.0_f64, 1.0_f64] {
                    let cap_c = cyl_center + cu * (sign * half_len);
                    for i in 0..N {
                        let a = (i as f64) * std::f64::consts::TAU / (N as f64);
                        let (s, c) = a.sin_cos();
                        let p = cap_c + (ce1 * c + ce2 * s) * radius_mm;
                        let u = p.dot(u_vec);
                        let rel = p - center_wcs;
                        let r = rel.dot(e1).hypot(rel.dot(e2));
                        u_min = u_min.min(u);
                        u_max = u_max.max(u);
                        r_max = r_max.max(r);
                    }
                }
                if !u_min.is_finite() {
                    (0.0, 0.0, 0.0)
                } else {
                    (u_min, u_max, r_max)
                }
            } else {
                aabb_rotary_envelope(&aabb_wcs, axis, center_wcs)
            }
        }
    }
}

fn points_rotary_envelope(
    pts: &[DVec3],
    axis: RotaryAxisKind,
    center_wcs: DVec3,
) -> (f64, f64, f64) {
    let (e1, e2, u_vec) = axis.basis();
    let mut u_min = f64::INFINITY;
    let mut u_max = f64::NEG_INFINITY;
    let mut r_max = 0.0_f64;
    for &p in pts {
        let u = p.dot(u_vec);
        let rel = p - center_wcs;
        let r = rel.dot(e1).hypot(rel.dot(e2));
        u_min = u_min.min(u);
        u_max = u_max.max(u);
        r_max = r_max.max(r);
    }
    if !u_min.is_finite() {
        (0.0, 0.0, 0.0)
    } else {
        (u_min, u_max, r_max)
    }
}

fn aabb_rotary_envelope(aabb: &Aabb3, axis: RotaryAxisKind, center_wcs: DVec3) -> (f64, f64, f64) {
    let (e1, e2, u_vec) = axis.basis();
    let mut u_min = f64::INFINITY;
    let mut u_max = f64::NEG_INFINITY;
    let mut r_max = 0.0_f64;

    for x in [aabb.min.x, aabb.max.x] {
        for y in [aabb.min.y, aabb.max.y] {
            for z in [aabb.min.z, aabb.max.z] {
                let p = DVec3::new(x, y, z);
                let u = p.dot(u_vec);
                let rel = p - center_wcs;
                let r = rel.dot(e1).hypot(rel.dot(e2));
                u_min = u_min.min(u);
                u_max = u_max.max(u);
                r_max = r_max.max(r);
            }
        }
    }
    if !u_min.is_finite() {
        (0.0, 0.0, 0.0)
    } else {
        (u_min, u_max, r_max)
    }
}

/// Rotates `pt_wcs` around the line passing through `center_wcs` with direction `axis.axis_unit()`
/// by `angle_deg` honoring `direction` polarity.
#[inline]
pub fn rotate_point_about_axis(
    pt_wcs: DVec3,
    center_wcs: DVec3,
    axis: RotaryAxisKind,
    angle_deg: f64,
    direction: RotaryDirection,
) -> DVec3 {
    let (e1, e2, u_vec) = axis.basis();
    let rel = pt_wcs - center_wcs;
    let u = rel.dot(u_vec);
    let c1 = rel.dot(e1);
    let c2 = rel.dot(e2);
    let a = (angle_deg * direction.sign()).to_radians();
    let (sin_a, cos_a) = a.sin_cos();
    let r1 = c1 * cos_a - c2 * sin_a;
    let r2 = c1 * sin_a + c2 * cos_a;
    center_wcs + u_vec * u + e1 * r1 + e2 * r2
}

/// Converts a Setup WCS point into cylindrical coordinates `(u_axial_mm, theta_rad, radius_mm)`.
///
/// `u_axial_mm` is the absolute projection `pt_wcs · u_axis`, `theta_rad ∈ (-π, π]` follows
/// `rotary.direction`, and `radius_mm >= 0` is perpendicular distance to the rotary centerline.
#[inline]
pub fn wcs_to_cylindrical(pt_wcs: DVec3, rotary: &ResolvedRotaryConfig) -> (f64, f64, f64) {
    let (e1, e2, u_vec) = rotary.axis.basis();
    let u_axial = pt_wcs.dot(u_vec);
    let rel = pt_wcs - rotary.center_wcs;
    let c1 = rel.dot(e1);
    let c2 = rel.dot(e2) * rotary.direction.sign();
    let r = c1.hypot(c2);
    let theta_rad = c2.atan2(c1);
    (u_axial, theta_rad, r)
}

/// Converts cylindrical coordinates `(u_axial_mm, theta_rad, radius_mm)` back into Setup WCS.
#[inline]
pub fn cylindrical_to_wcs(
    u_axial: f64,
    theta_rad: f64,
    radius_mm: f64,
    rotary: &ResolvedRotaryConfig,
) -> DVec3 {
    let (e1, e2, u_vec) = rotary.axis.basis();
    let (sin_t, cos_t) = theta_rad.sin_cos();
    let c1 = radius_mm * cos_t;
    let c2 = radius_mm * sin_t * rotary.direction.sign();
    let u_center = rotary.center_wcs.dot(u_vec);
    rotary.center_wcs + u_vec * (u_axial - u_center) + e1 * c1 + e2 * c2
}

/// Minimum axial safety clearance (`mm`) added beyond the cutter radius from the rotary chuck face.
pub const ROTARY_CHUCK_GUARD_CLEARANCE_MM: f64 = 0.5;

/// Computes the hard rotary chuck keep-out boundary plane coordinate (`mm` along `rot.axis`)
/// for a cutter of `tool_diameter_mm`:
/// - When `!rot.chuck_end_positive` (chuck at `-U`): `chuck_u_max + tool_r + 0.5 mm`
///   (tool centerline must satisfy `u >= chuck_guard_u`).
/// - When `rot.chuck_end_positive` (chuck at `+U`): `chuck_u_min - (tool_r + 0.5 mm)`
///   (tool centerline must satisfy `u <= chuck_guard_u`).
#[inline]
pub fn rotary_chuck_guard_u(rot: &ResolvedRotaryConfig, tool_diameter_mm: f64) -> f64 {
    let tool_r = 0.5 * tool_diameter_mm.max(0.1);
    let guard = tool_r + ROTARY_CHUCK_GUARD_CLEARANCE_MM;
    if rot.chuck_end_positive {
        rot.chuck_u_min - guard
    } else {
        rot.chuck_u_max + guard
    }
}

/// Computes the hard tailstock keep-out boundary plane coordinate (`mm` along `rot.axis`)
/// when an enabled [`crate::workholding::FixtureKind::RotaryModule`] provides a tailstock live center:
/// - When `!rot.chuck_end_positive` (tailstock at `+U`): `tailstock_tip_u - (tool_r + 0.5 mm)`
///   (tool centerline must satisfy `u <= tailstock_guard_u`).
/// - When `rot.chuck_end_positive` (tailstock at `-U`): `tailstock_tip_u + (tool_r + 0.5 mm)`
///   (tool centerline must satisfy `u >= tailstock_guard_u`).
#[inline]
pub fn rotary_tailstock_guard_u(rot: &ResolvedRotaryConfig, tool_diameter_mm: f64) -> Option<f64> {
    let tip_u = rot.tailstock_tip_u_mm?;
    let tool_r = 0.5 * tool_diameter_mm.max(0.1);
    let guard = tool_r + ROTARY_CHUCK_GUARD_CLEARANCE_MM;
    Some(if rot.chuck_end_positive {
        tip_u + guard
    } else {
        tip_u - guard
    })
}

/// Evaluates the exact analytical raw stock outer radius (`mm` from `rot.center_wcs`) directly
/// under the `+Z` (`e1`) spindle centerline at axial coordinate `u` (`mm`) when the 4th-axis
/// rotary chuck is positioned at `theta_deg` (degrees, honoring `rot.direction`).
///
/// Matches `chip-stock`'s analytical Box/Cylinder ray exit in workpiece coordinates and returns
/// `0.0` when the ray misses the raw stock (e.g., outside axial bounds).
pub fn eval_rotary_stock_radius_mm(
    stock: &ResolvedStockGeometry,
    rot: &ResolvedRotaryConfig,
    u: f64,
    theta_deg: f64,
) -> f64 {
    if !u.is_finite() || !theta_deg.is_finite() {
        return 0.0;
    }
    let (e1, e2, u_vec) = rot.axis.basis();
    let a = (theta_deg * rot.direction.sign()).to_radians();
    let (sin_a, cos_a) = a.sin_cos();
    // Machine `+e1` rotated by `-theta_deg` into workpiece coordinates:
    let d_rad = e1 * cos_a - e2 * sin_a;
    let u_center = rot.center_wcs.dot(u_vec);
    let origin = rot.center_wcs + u_vec * (u - u_center);

    match *stock {
        ResolvedStockGeometry::Cylinder {
            axis,
            center_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } if axis == rot.axis.to_stock_axis() && stock.is_axis_aligned() => {
            if u < min_axial_mm - 1e-4 || u > max_axial_mm + 1e-4 {
                return 0.0;
            }
            let rel = origin - center_wcs;
            let perp_o = rel - u_vec * rel.dot(u_vec);
            let b = perp_o.dot(d_rad);
            let c = perp_o.length_squared() - radius_mm * radius_mm;
            let disc = b * b - c;
            if disc < 0.0 {
                0.0
            } else {
                (-b + disc.sqrt()).max(0.0)
            }
        }
        ResolvedStockGeometry::Box { aabb_wcs, .. }
        | ResolvedStockGeometry::Cylinder { aabb_wcs, .. }
            if stock.is_axis_aligned() =>
        {
            ray_exit_aabb_distance(origin, d_rad, &aabb_wcs).unwrap_or(0.0)
        }
        _ => stock
            .ray_intersect_wcs(origin, d_rad)
            .map_or(0.0, |(_, t_max)| t_max.max(0.0)),
    }
}

/// Computes the exit distance `t_max >= 0` of ray `origin + t * dir` leaving `aabb`.
fn ray_exit_aabb_distance(origin: DVec3, dir: DVec3, aabb: &Aabb3) -> Option<f64> {
    if !aabb.is_valid() {
        return None;
    }
    let mut t_min = f64::NEG_INFINITY;
    let mut t_max = f64::INFINITY;
    for axis in 0..3 {
        let (o, d, bmin, bmax) = match axis {
            0 => (origin.x, dir.x, aabb.min.x, aabb.max.x),
            1 => (origin.y, dir.y, aabb.min.y, aabb.max.y),
            _ => (origin.z, dir.z, aabb.min.z, aabb.max.z),
        };
        if d.abs() < 1e-12 {
            if o < bmin - 1e-6 || o > bmax + 1e-6 {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = (bmin - o) * inv;
            let mut t1 = (bmax - o) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0);
            t_max = t_max.min(t1);
            if t_min > t_max + 1e-9 {
                return None;
            }
        }
    }
    if t_max >= 0.0 { Some(t_max) } else { None }
}

/// Evaluates the exact maximum raw stock height `z_rel` (`mm` above `rot.center_wcs.z`)
/// intersecting a cylindrical cutter footprint of radius `tool_r` centered at `(u, c_cross)`
/// in machine coordinates when the rotary axis is positioned at `theta_deg`.
///
/// Accounts for both finite cutter diameter (`tool_r`) and simultaneous 4-axis lateral shift
/// (`c_cross`), reducing identically to [`eval_rotary_stock_radius_mm`] when `c_cross == 0`
/// and `tool_r == 0`. Returns `0.0` when the cutter footprint is strictly in air.
pub fn eval_rotary_stock_z_rel_under_cutter(
    stock: &ResolvedStockGeometry,
    rot: &ResolvedRotaryConfig,
    u: f64,
    c_cross: f64,
    tool_r: f64,
    theta_deg: f64,
) -> f64 {
    if !u.is_finite() || !c_cross.is_finite() || !tool_r.is_finite() || !theta_deg.is_finite() {
        return 0.0;
    }
    let tr = tool_r.max(0.0);
    if c_cross.abs() <= 1e-12 && tr <= 1e-12 {
        return eval_rotary_stock_radius_mm(stock, rot, u, theta_deg);
    }
    let r2_center = match rot.axis {
        // XAxis: e1 = +Z, e2 = -Y, c_cross is along +Y -> r2 = -c_cross
        RotaryAxisKind::XAxis => -c_cross,
        // YAxis: e1 = +Z, e2 = +X, c_cross is along +X -> r2 = +c_cross
        RotaryAxisKind::YAxis => c_cross,
        RotaryAxisKind::ZAxis => return 0.0,
    };
    let r2_lo = r2_center - tr;
    let r2_hi = r2_center + tr;

    let (e1, e2, _u_vec) = rot.axis.basis();
    let a = (theta_deg * rot.direction.sign()).to_radians();
    let (sin_a, cos_a) = a.sin_cos();

    match *stock {
        ResolvedStockGeometry::Cylinder {
            axis,
            center_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } if axis == rot.axis.to_stock_axis() && stock.is_axis_aligned() => {
            if u + tr < min_axial_mm - 1e-4 || u - tr > max_axial_mm + 1e-4 {
                return 0.0;
            }
            let rel = center_wcs - rot.center_wcs;
            let c1 = rel.dot(e1);
            let c2 = rel.dot(e2);
            let rc1 = c1 * cos_a - c2 * sin_a;
            let rc2 = c1 * sin_a + c2 * cos_a;
            let d2 = if rc2 < r2_lo {
                r2_lo - rc2
            } else if rc2 > r2_hi {
                rc2 - r2_hi
            } else {
                0.0
            };
            if d2 > radius_mm + 1e-9 {
                0.0
            } else {
                (rc1 + (radius_mm * radius_mm - d2 * d2).max(0.0).sqrt()).max(0.0)
            }
        }
        ResolvedStockGeometry::Box { aabb_wcs, .. }
        | ResolvedStockGeometry::Cylinder { aabb_wcs, .. } => {
            if !aabb_wcs.is_valid() {
                return 0.0;
            }
            let (u_min, u_max, c2_lo, c2_hi) = match rot.axis {
                RotaryAxisKind::XAxis => (
                    aabb_wcs.min.x,
                    aabb_wcs.max.x,
                    -(aabb_wcs.max.y - rot.center_wcs.y),
                    -(aabb_wcs.min.y - rot.center_wcs.y),
                ),
                RotaryAxisKind::YAxis => (
                    aabb_wcs.min.y,
                    aabb_wcs.max.y,
                    aabb_wcs.min.x - rot.center_wcs.x,
                    aabb_wcs.max.x - rot.center_wcs.x,
                ),
                RotaryAxisKind::ZAxis => return 0.0,
            };
            if u + tr < u_min - 1e-4 || u - tr > u_max + 1e-4 {
                return 0.0;
            }
            let c1_lo = aabb_wcs.min.z - rot.center_wcs.z;
            let c1_hi = aabb_wcs.max.z - rot.center_wcs.z;
            let rot2 = |c1: f64, c2: f64| -> (f64, f64) {
                (c1 * cos_a - c2 * sin_a, c1 * sin_a + c2 * cos_a)
            };
            let corners = [
                rot2(c1_lo, c2_lo),
                rot2(c1_hi, c2_lo),
                rot2(c1_hi, c2_hi),
                rot2(c1_lo, c2_hi),
            ];

            let mut max_r1 = f64::NEG_INFINITY;
            for &(p1, p2) in &corners {
                if p2 >= r2_lo - 1e-9 && p2 <= r2_hi + 1e-9 {
                    max_r1 = max_r1.max(p1);
                }
            }
            for i in 0..4 {
                let (a1, a2) = corners[i];
                let (b1, b2) = corners[(i + 1) % 4];
                let dr2 = b2 - a2;
                if dr2.abs() > 1e-12 {
                    for r2_b in [r2_lo, r2_hi] {
                        let t = (r2_b - a2) / dr2;
                        if (-1e-9..=1.0 + 1e-9).contains(&t) {
                            let r1_hit = a1 + t.clamp(0.0, 1.0) * (b1 - a1);
                            max_r1 = max_r1.max(r1_hit);
                        }
                    }
                }
            }
            if max_r1.is_finite() {
                max_r1.max(0.0)
            } else {
                0.0
            }
        }
    }
}

/// Extracts contiguous inclusive `[start_idx, end_idx]` active cutting runs from a boolean mask
/// along a rotary strip `(u_i, theta_deg_i)`:
/// 1. Pads each raw active run outward by `(pad_u_mm, pad_deg)` (at least 1 sample when interior).
/// 2. Merges adjacent padded runs separated by short gaps (`|Δθ| <= merge_gap_deg` AND
///    `|Δu| <= merge_gap_u_mm`) to prevent chatter-inducing micro-retracts.
pub fn extract_padded_merged_rotary_runs(
    coords: &[(f64, f64)],
    active: &[bool],
    pad_u_mm: f64,
    pad_deg: f64,
    merge_gap_u_mm: f64,
    merge_gap_deg: f64,
) -> Vec<(usize, usize)> {
    let n = coords.len().min(active.len());
    if n == 0 {
        return Vec::new();
    }

    let mut padded: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < n {
        if !active[i] {
            i += 1;
            continue;
        }
        let raw_start = i;
        while i + 1 < n && active[i + 1] {
            i += 1;
        }
        let raw_end = i;
        i += 1;

        let mut s = raw_start;
        if s > 0 {
            s -= 1;
            while s > 0
                && (coords[raw_start].1 - coords[s].1).abs() < pad_deg
                && (coords[raw_start].0 - coords[s].0).abs() < pad_u_mm
            {
                s -= 1;
            }
        }
        let mut e = raw_end;
        if e + 1 < n {
            e += 1;
            while e + 1 < n
                && (coords[e].1 - coords[raw_end].1).abs() < pad_deg
                && (coords[e].0 - coords[raw_end].0).abs() < pad_u_mm
            {
                e += 1;
            }
        }
        padded.push((s, e));
    }

    if padded.len() <= 1 {
        return padded;
    }

    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(padded.len());
    for (s, e) in padded {
        if let Some(prev) = merged.last_mut() {
            let du = (coords[s].0 - coords[prev.1].0).abs();
            let dth = (coords[s].1 - coords[prev.1].1).abs();
            if s <= prev.1 || (dth <= merge_gap_deg && du <= merge_gap_u_mm) {
                prev.1 = prev.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }
    merged
}

/// Computes the next monotonic non-decreasing rotary angle `>= cur_th` congruent to `target_th`
/// modulo `360°`, snapping sub-microdegree floating-point wrapovers back to `cur_th`.
#[inline]
pub fn next_monotonic_rotary_deg(cur_th: f64, target_th: f64) -> f64 {
    let mut delta = (target_th - cur_th).rem_euclid(360.0);
    if delta > 360.0 - 1e-6 {
        delta = 0.0;
    }
    cur_th + delta
}

/// Finds periodic active angular bands `[theta_start_deg, theta_end_deg]` within
/// `[start_deg, start_deg + 360.0)` where raw stock under a centered cutter (`c_cross = 0`,
/// radius `tool_r`) protrudes above `r_ceil - 0.05 mm` across `[u_start, u_end]`.
///
/// Returns `(active_fraction, bands)` where each band is padded by `±pad_deg` and bands
/// separated by `<= merge_gap_deg` (including wrap-around across `start_deg + 360°`) are merged.
#[allow(clippy::too_many_arguments)]
pub fn find_box_corner_active_angular_bands(
    stock: &ResolvedStockGeometry,
    rot: &ResolvedRotaryConfig,
    u_start: f64,
    u_end: f64,
    start_deg: f64,
    tool_r: f64,
    r_ceil: f64,
    pad_deg: f64,
    merge_gap_deg: f64,
) -> (f64, Vec<(f64, f64)>) {
    const N_ANG: usize = 360;
    let u_mid = 0.5 * (u_start + u_end);
    let mut active = [false; N_ANG];
    let mut active_count = 0usize;
    for (k, slot) in active.iter_mut().enumerate() {
        let th = start_deg + (k as f64);
        let z_s = eval_rotary_stock_z_rel_under_cutter(stock, rot, u_start, 0.0, tool_r, th)
            .max(eval_rotary_stock_z_rel_under_cutter(
                stock, rot, u_mid, 0.0, tool_r, th,
            ))
            .max(eval_rotary_stock_z_rel_under_cutter(
                stock, rot, u_end, 0.0, tool_r, th,
            ));
        if r_ceil < z_s + 0.05 {
            *slot = true;
            active_count += 1;
        }
    }

    let frac = (active_count as f64) / (N_ANG as f64);
    if active_count == 0 {
        return (0.0, Vec::new());
    }
    if active_count == N_ANG {
        return (1.0, vec![(start_deg, start_deg + 360.0)]);
    }

    // Extract raw intervals in [0, 360)
    let mut raw: Vec<(f64, f64)> = Vec::new();
    let mut k = 0usize;
    while k < N_ANG {
        if !active[k] {
            k += 1;
            continue;
        }
        let s = k;
        while k + 1 < N_ANG && active[k + 1] {
            k += 1;
        }
        let e = k;
        k += 1;
        raw.push((
            start_deg + (s as f64) - pad_deg,
            start_deg + (e as f64) + 1.0 + pad_deg,
        ));
    }

    // Merge adjacent intervals
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(raw.len());
    for (s, e) in raw {
        if let Some(prev) = merged.last_mut()
            && s <= prev.1 + merge_gap_deg
        {
            prev.1 = prev.1.max(e);
            continue;
        }
        merged.push((s, e));
    }

    // Check periodic wrap-around merge between last and first interval
    if merged.len() >= 2 {
        let first_s = merged[0].0;
        let last_e = merged[merged.len() - 1].1;
        if (first_s + 360.0) <= last_e + merge_gap_deg {
            let first = merged.remove(0);
            if let Some(last) = merged.last_mut() {
                last.1 = last.1.max(first.1 + 360.0);
            }
        }
    }

    // Clamp single full-circle wrap to 360°
    if merged.len() == 1 && (merged[0].1 - merged[0].0) >= 360.0 - merge_gap_deg {
        return (1.0, vec![(start_deg, start_deg + 360.0)]);
    }

    (frac, merged)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::MeshTriangle;
    use chip_math::{DVec2, DisplayUnit, RigidFrame3, approx_eq};

    use super::*;
    use crate::{
        heights::HeightReference,
        params::{RotaryAxialBoundaryConfig, RotaryAxialBoundaryMode, ToolContainmentMode},
        selection::{ExtractedFeature25D, ExtractedSelectionSummary, GeometrySelectionItem},
        surface3d::{SurfaceCutterProfile, SurfaceMesh3D},
        wcs::CamError,
    };

    fn dummy_resolved(
        axis: RotaryAxisKind,
        dir: RotaryDirection,
        center: DVec3,
    ) -> ResolvedRotaryConfig {
        ResolvedRotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            axis,
            direction: dir,
            axis_letter: axis.default_letter(),
            center_wcs: center,
            stock_u_min: -40.0,
            stock_u_max: 40.0,
            stock_outer_radius_mm: 22.0,
            clearance_radius_mm: 32.0,
            chuck_end_positive: false,
            chuck_u_min: -60.0,
            chuck_u_max: -40.0,
            chuck_radius_mm: 32.5,
            tailstock_tip_u_mm: None,
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }
    }

    #[test]
    fn cylindrical_transforms_and_axis_rotations_roundtrip_exact_across_a_b_c() {
        let test_pt = DVec3::new(14.5, -7.25, 21.75);
        for axis in RotaryAxisKind::ALL {
            let (e1, e2, u) = axis.basis();
            // Verify strict right-handedness `e1 x e2 == u`
            assert!(e1.cross(e2).distance(u) < 1e-12);

            for dir in RotaryDirection::ALL {
                let rot = dummy_resolved(axis, dir, DVec3::new(1.5, -2.0, 3.0));
                let (u_val, theta, r) = rot.wcs_to_cylindrical(test_pt);
                let back = rot.cylindrical_to_wcs(u_val, theta, r);
                assert!(
                    back.distance(test_pt) < 1e-9,
                    "roundtrip failed for {axis:?}/{dir:?}: {back:?} vs {test_pt:?}"
                );

                // Rotating by +37° then -37° returns exact original point
                let p_fwd = rot.rotate_point_wcs(test_pt, 37.0);
                let p_back = rot.rotate_point_wcs(p_fwd, -37.0);
                assert!(p_back.distance(test_pt) < 1e-9);

                // Rotating by +90° preserves axial coordinate `u` and radius `r`
                let p90 = rot.rotate_point_wcs(test_pt, 90.0);
                let (u90, _, r90) = rot.wcs_to_cylindrical(p90);
                assert!(approx_eq(u90, u_val, 1e-9));
                assert!(approx_eq(r90, r, 1e-9));
            }
        }
    }

    #[test]
    fn rotary_config_clearance_and_index_angle_oracles_are_exact() {
        // RotaryConfig resolves clearance radius cleanly around cylindrical stock
        let cfg = RotaryConfig {
            mode: RotaryDriveMode::Indexed3Plus1,
            axis: RotaryAxisKind::XAxis,
            clearance_radial_offset: ParamLength::from_mm(12.0),
            ..Default::default()
        };
        let cyl = ResolvedStockGeometry::axis_aligned_cylinder(
            StockAxis::X,
            DVec3::ZERO,
            22.0,
            -40.0,
            40.0,
        );
        let resolved = cfg
            .resolve(&cyl, &EvalContext::new(DisplayUnit::Millimeter))
            .unwrap();
        assert!(approx_eq(resolved.stock_outer_radius_mm, 22.0, 1e-9));
        assert!(approx_eq(resolved.clearance_radius_mm, 34.0, 1e-9));
        assert_eq!(resolved.axis_letter, 'A');

        // Face-normal index angle oracle for X (A-axis) and Y (B-axis)
        let rot_a = dummy_resolved(
            RotaryAxisKind::XAxis,
            RotaryDirection::RightHandCcw,
            DVec3::ZERO,
        );
        assert!(approx_eq(
            compute_index_angle_for_normal(DVec3::Z, &rot_a).unwrap(),
            0.0,
            1e-9
        ));
        assert!(approx_eq(
            compute_index_angle_for_normal(DVec3::Y, &rot_a).unwrap(),
            90.0,
            1e-9
        ));
        assert!(approx_eq(
            compute_index_angle_for_normal(-DVec3::Z, &rot_a).unwrap(),
            180.0,
            1e-9
        ));
        assert!(approx_eq(
            compute_index_angle_for_normal(-DVec3::Y, &rot_a).unwrap(),
            270.0,
            1e-9
        ));
        assert!(compute_index_angle_for_normal(DVec3::X, &rot_a).is_none());

        // Verify rotating +Y face normal by +90 deg lands directly on +Z
        let rotated_n = rot_a.rotate_point_wcs(DVec3::Y, 90.0);
        assert!(rotated_n.distance(DVec3::Z) < 1e-9);

        let rot_b = dummy_resolved(
            RotaryAxisKind::YAxis,
            RotaryDirection::RightHandCcw,
            DVec3::ZERO,
        );
        let ang_b =
            compute_index_angle_for_normal(DVec3::new(1.0, 0.0, 1.0).normalize(), &rot_b).unwrap();
        let rotated_b = rot_b.rotate_point_wcs(DVec3::new(1.0, 0.0, 1.0).normalize(), ang_b);
        assert!(rotated_b.distance(DVec3::Z) < 1e-9);
    }

    #[test]
    fn drop_cutter_rotary_at_matches_rotated_strip_mesh_exact() {
        use chip_cad::{MeshImportOptions, load_mesh_cad_document};
        use chip_fixtures::sample_helical_flute_shaft_stl_bytes;
        use chip_tools::CutterGeometry;

        use crate::surface3d::drop_cutter_z_with_scratch;

        let stl = sample_helical_flute_shaft_stl_bytes();
        let doc = load_mesh_cad_document("flute.stl", &stl, &MeshImportOptions::default()).unwrap();
        let base_mesh_x = SurfaceMesh3D::from_cad_document(&doc, &[], &RigidFrame3::IDENTITY);
        // Also build a Y-axis rotated version of the shaft (swap X <-> Y) with a non-zero center offset
        let shift = DVec3::new(1.25, -2.5, 3.5);
        let y_verts: Vec<DVec3> = base_mesh_x
            .vertices
            .iter()
            .map(|&v| DVec3::new(v.y, v.x, v.z) + shift)
            .collect();
        let y_tris: Vec<MeshTriangle> = base_mesh_x
            .triangles
            .iter()
            .map(|t| {
                let v0 = y_verts[t.indices[0] as usize];
                let v1 = y_verts[t.indices[1] as usize];
                let v2 = y_verts[t.indices[2] as usize];
                MeshTriangle {
                    indices: t.indices,
                    normal: (v1 - v0).cross(v2 - v0).normalize_or_zero(),
                    aabb: Aabb3::from_points([v0, v1, v2]),
                }
            })
            .collect();
        let y_aabb = y_tris
            .iter()
            .fold(Aabb3::EMPTY, |acc, t| acc.union(&t.aabb));
        let base_mesh_y = SurfaceMesh3D::from_indexed_triangles(y_verts, y_tris, y_aabb);

        let cutters = [
            SurfaceCutterProfile::from_tool_geometry(
                &CutterGeometry::BallEndmill {
                    diameter_mm: 6.0,
                    flute_length_mm: 24.0,
                    overall_length_mm: 60.0,
                    shank_diameter_mm: 6.0,
                    flutes: 2,
                },
                0.0,
                0.0,
            ),
            SurfaceCutterProfile::from_tool_geometry(
                &CutterGeometry::BullNoseEndmill {
                    diameter_mm: 8.0,
                    corner_radius_mm: 1.5,
                    flute_length_mm: 24.0,
                    overall_length_mm: 60.0,
                    shank_diameter_mm: 8.0,
                    flutes: 3,
                },
                0.2,
                0.15,
            ),
            SurfaceCutterProfile::from_tool_geometry(
                &CutterGeometry::FlatEndmill {
                    diameter_mm: 6.0,
                    flute_length_mm: 24.0,
                    overall_length_mm: 60.0,
                    shank_diameter_mm: 6.0,
                    flutes: 3,
                },
                0.0,
                0.0,
            ),
        ];

        for (axis, mesh, center, u_vals) in [
            (
                RotaryAxisKind::XAxis,
                &base_mesh_x,
                DVec3::ZERO,
                [-26.0_f64, -12.3, 0.0, 14.7, 25.5],
            ),
            (
                RotaryAxisKind::YAxis,
                &base_mesh_y,
                shift,
                [
                    -26.0 + shift.y,
                    -12.3 + shift.y,
                    shift.y,
                    14.7 + shift.y,
                    25.5 + shift.y,
                ],
            ),
        ] {
            for dir in RotaryDirection::ALL {
                let rot = dummy_resolved(axis, dir, center);
                let z_floor = center.z + 2.0;
                for cutter in &cutters {
                    let r_max = cutter.max_radius_mm();
                    for &theta_deg in &[0.0_f64, 17.5, 45.0, 123.4, 210.0, 312.7] {
                        let rot_mesh = build_rotated_strip_mesh(
                            mesh,
                            &rot,
                            theta_deg,
                            u_vals[0] - 2.0,
                            u_vals[u_vals.len() - 1] + 2.0,
                            5.0 + r_max,
                            z_floor - cutter.stock_axial_mm,
                        );
                        let mut scratch = Vec::with_capacity(64);
                        for &u in &u_vals {
                            for &c_cross in &[-3.5_f64, 0.0, 2.75] {
                                let (qx, qy) = match axis {
                                    RotaryAxisKind::XAxis | RotaryAxisKind::ZAxis => {
                                        (u, center.y + c_cross)
                                    }
                                    RotaryAxisKind::YAxis => (center.x + c_cross, u),
                                };
                                let z_ref = drop_cutter_z_with_scratch(
                                    &rot_mesh,
                                    cutter,
                                    qx,
                                    qy,
                                    z_floor,
                                    &mut scratch,
                                );
                                let z_direct = drop_cutter_rotary_at(
                                    mesh,
                                    rot_ref(&rot),
                                    cutter,
                                    u,
                                    c_cross,
                                    theta_deg,
                                    z_floor,
                                );
                                match (z_ref, z_direct) {
                                    (Some(a), Some(b)) => {
                                        assert!(
                                            (a - b).abs() < 1e-9,
                                            "mismatch axis={axis:?} dir={dir:?} th={theta_deg} u={u} c={c_cross}: ref={a} direct={b} diff={}",
                                            (a - b).abs()
                                        );
                                    }
                                    (None, None) => {}
                                    (a, b) => panic!(
                                        "hit/miss mismatch axis={axis:?} dir={dir:?} th={theta_deg} u={u} c={c_cross}: ref={a:?} direct={b:?}"
                                    ),
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[inline]
    fn rot_ref(r: &ResolvedRotaryConfig) -> &ResolvedRotaryConfig {
        r
    }

    #[test]
    fn m81_resolve_rotary_window_all_four_modes_containment_and_chuck_guard_on_x_and_y_axes() {
        use chip_cad::{CadKernel, MonstertruckKernel};
        use chip_fixtures::tutorial_indexed_4side_block_step;
        use chip_math::{ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM};

        use crate::operation::{Operation, OperationKind};

        // Helper building a simple 1-triangle dummy mesh spanning `u ∈ [-20.0, +25.0]` along `axis`
        let make_mesh = |axis: RotaryAxisKind| -> SurfaceMesh3D {
            let (v0, v1, v2) = match axis {
                RotaryAxisKind::XAxis | RotaryAxisKind::ZAxis => (
                    DVec3::new(-20.0, -5.0, 12.0),
                    DVec3::new(25.0, 5.0, 12.0),
                    DVec3::new(0.0, 0.0, 18.0),
                ),
                RotaryAxisKind::YAxis => (
                    DVec3::new(-5.0, -20.0, 12.0),
                    DVec3::new(5.0, 25.0, 12.0),
                    DVec3::new(0.0, 0.0, 18.0),
                ),
            };
            let verts = vec![v0, v1, v2];
            let aabb = Aabb3::from_points([v0, v1, v2]);
            let tri = MeshTriangle {
                indices: [0, 1, 2],
                normal: (v1 - v0).cross(v2 - v0).normalize_or_zero(),
                aabb,
            };
            SurfaceMesh3D::from_indexed_triangles(verts, vec![tri], aabb)
        };

        let tool_d = 6.0_f64;
        let tool_r = 3.0_f64;

        for axis in [RotaryAxisKind::XAxis, RotaryAxisKind::YAxis] {
            let mesh = make_mesh(axis);
            for chuck_pos in [false, true] {
                let mut rot = dummy_resolved(axis, RotaryDirection::RightHandCcw, DVec3::ZERO);
                rot.chuck_end_positive = chuck_pos;
                if chuck_pos {
                    rot.chuck_u_min = 40.0;
                    rot.chuck_u_max = 60.0;
                } else {
                    rot.chuck_u_min = -60.0;
                    rot.chuck_u_max = -40.0;
                }
                let expected_guard = if chuck_pos {
                    40.0 - (tool_r + ROTARY_CHUCK_GUARD_CLEARANCE_MM)
                } else {
                    -40.0 + (tool_r + ROTARY_CHUCK_GUARD_CLEARANCE_MM)
                };

                // 1. StockBounds: nominal = [-40, +40], chuck end clamped with warning
                let b_stock = RotaryAxialBoundaryConfig {
                    axial_boundary_mode: RotaryAxialBoundaryMode::StockBounds,
                    ..Default::default()
                };
                let w_stock = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: None,
                    boundary: &b_stock,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 5.0,
                    op_name: "test_stock",
                })
                .unwrap();
                assert!(approx_eq(w_stock.nominal_u_min, -40.0, 1e-9));
                assert!(approx_eq(w_stock.nominal_u_max, 40.0, 1e-9));
                assert!(approx_eq(w_stock.chuck_guard_u, expected_guard, 1e-9));
                assert!(w_stock.clamped_by_chuck);
                assert!(!w_stock.warnings.is_empty());
                if chuck_pos {
                    assert!(approx_eq(w_stock.u_start, -40.0, 1e-9));
                    assert!(approx_eq(w_stock.u_end, expected_guard, 1e-9));
                } else {
                    assert!(approx_eq(w_stock.u_start, expected_guard, 1e-9));
                    assert!(approx_eq(w_stock.u_end, 40.0, 1e-9));
                }
                assert!(approx_eq(w_stock.r_floor, 5.0, 1e-9));
                assert!(approx_eq(w_stock.r_ceiling, 22.0, 1e-9));

                // 2. ModelBounds + ToolInside / ToolCenter / ToolOutside exact ±tool_r shifts
                for (containment, d_lo, d_hi) in [
                    (ToolContainmentMode::ToolInsideBoundary, tool_r, -tool_r),
                    (ToolContainmentMode::ToolCenterOnBoundary, 0.0, 0.0),
                    (ToolContainmentMode::ToolOutsideBoundary, -tool_r, tool_r),
                ] {
                    let b_model = RotaryAxialBoundaryConfig {
                        axial_boundary_mode: RotaryAxialBoundaryMode::ModelBounds,
                        axial_containment: containment,
                        ..Default::default()
                    };
                    let w_model = resolve_rotary_window(&RotaryWindowInput {
                        rot: &rot,
                        frame: &RigidFrame3::IDENTITY,
                        doc: None,
                        base_mesh: &mesh,
                        selections: &[],
                        extracted_selection: None,
                        boundary: &b_model,
                        tool_diameter_mm: tool_d,
                        top_height_ref: HeightReference::ModelTop,
                        top_offset_mm: 0.0,
                        top_z_wcs: 16.0, // lowered below stock_outer_radius_mm = 22.0
                        bottom_z_wcs: 4.0,
                        op_name: "test_model",
                    })
                    .unwrap();
                    assert!(approx_eq(w_model.u_start, -20.0 + d_lo, 1e-9));
                    assert!(approx_eq(w_model.u_end, 25.0 + d_hi, 1e-9));
                    assert!(!w_model.clamped_by_chuck);
                    assert!(approx_eq(w_model.r_ceiling, 16.0, 1e-9));
                    assert!(approx_eq(w_model.r_floor, 4.0, 1e-9));
                }

                // 3. Signed negative margin extends past model for shoulder overrun, AND
                //    excessive negative margin toward chuck hard-clamps cleanly at chuck_guard_u!
                let b_overrun = RotaryAxialBoundaryConfig {
                    axial_boundary_mode: RotaryAxialBoundaryMode::ModelBounds,
                    axial_containment: ToolContainmentMode::ToolCenterOnBoundary,
                    axial_margin_start: ParamLength::from_mm(-5.0),
                    axial_margin_end: ParamLength::from_mm(-4.0),
                    ..Default::default()
                };
                let w_over = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: None,
                    boundary: &b_overrun,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 0.0,
                    op_name: "test_overrun",
                })
                .unwrap();
                assert!(approx_eq(w_over.u_start, -25.0, 1e-9));
                assert!(approx_eq(w_over.u_end, 29.0, 1e-9));
                assert!(!w_over.clamped_by_chuck);

                let b_extreme = RotaryAxialBoundaryConfig {
                    axial_boundary_mode: RotaryAxialBoundaryMode::ModelBounds,
                    axial_containment: ToolContainmentMode::ToolOutsideBoundary,
                    axial_margin_start: ParamLength::from_mm(-30.0),
                    axial_margin_end: ParamLength::from_mm(-30.0),
                    ..Default::default()
                };
                let w_ext = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: None,
                    boundary: &b_extreme,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 0.0,
                    op_name: "test_extreme",
                })
                .unwrap();
                assert!(w_ext.clamped_by_chuck);
                if chuck_pos {
                    assert!(approx_eq(w_ext.u_end, expected_guard, 1e-9));
                } else {
                    assert!(approx_eq(w_ext.u_start, expected_guard, 1e-9));
                }

                // 4. SelectedGeometry: extracted contour projects cleanly onto `u_vec`,
                //    and empty selections fall back to ModelBounds with a warning
                let (p0, p1) = match axis {
                    RotaryAxisKind::XAxis | RotaryAxisKind::ZAxis => {
                        (DVec2::new(-8.5, -4.0), DVec2::new(14.5, 4.0))
                    }
                    RotaryAxisKind::YAxis => (DVec2::new(-4.0, -8.5), DVec2::new(4.0, 14.5)),
                };
                let extracted = ExtractedSelectionSummary {
                    features: vec![ExtractedFeature25D::Contour {
                        polyline_wcs: ArcPolyline2D {
                            segments: vec![ArcSegment2D::Line { start: p0, end: p1 }],
                            closed: false,
                        },
                        min_z_wcs: 0.0,
                        max_z_wcs: 10.0,
                        reverse: false,
                        side_flip: false,
                        source_edge_ids: Vec::new(),
                        adjacent_lower_floor_z_wcs: None,
                    }],
                    ..Default::default()
                };
                let b_sel = RotaryAxialBoundaryConfig {
                    axial_boundary_mode: RotaryAxialBoundaryMode::SelectedGeometry,
                    ..Default::default()
                };
                let w_sel = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: Some(&extracted),
                    boundary: &b_sel,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 0.0,
                    op_name: "test_sel",
                })
                .unwrap();
                assert!(approx_eq(w_sel.u_start, -8.5, 1e-9));
                assert!(approx_eq(w_sel.u_end, 14.5, 1e-9));
                assert!(w_sel.warnings.is_empty());

                let w_sel_empty = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: None,
                    boundary: &b_sel,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 0.0,
                    op_name: "test_sel_empty",
                })
                .unwrap();
                assert!(approx_eq(w_sel_empty.u_start, -20.0, 1e-9));
                assert!(approx_eq(w_sel_empty.u_end, 25.0, 1e-9));
                assert!(
                    w_sel_empty
                        .warnings
                        .iter()
                        .any(|w| w.contains("falling back to Model Bounds"))
                );

                // 5. ExplicitRange: exact bounds, inverted bounds normalized with warning, empty errors
                let b_exp = RotaryAxialBoundaryConfig {
                    axial_boundary_mode: RotaryAxialBoundaryMode::ExplicitRange,
                    explicit_u_start: ParamLength::from_mm(-12.0),
                    explicit_u_end: ParamLength::from_mm(18.0),
                    ..Default::default()
                };
                let w_exp = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: None,
                    boundary: &b_exp,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 0.0,
                    op_name: "test_exp",
                })
                .unwrap();
                assert!(approx_eq(w_exp.u_start, -12.0, 1e-9));
                assert!(approx_eq(w_exp.u_end, 18.0, 1e-9));

                let b_exp_inv = RotaryAxialBoundaryConfig {
                    axial_boundary_mode: RotaryAxialBoundaryMode::ExplicitRange,
                    explicit_u_start: ParamLength::from_mm(18.0),
                    explicit_u_end: ParamLength::from_mm(-12.0),
                    ..Default::default()
                };
                let w_exp_inv = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: None,
                    boundary: &b_exp_inv,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 0.0,
                    op_name: "test_exp_inv",
                })
                .unwrap();
                assert!(approx_eq(w_exp_inv.u_start, -12.0, 1e-9));
                assert!(approx_eq(w_exp_inv.u_end, 18.0, 1e-9));
                assert!(!w_exp_inv.warnings.is_empty());

                let b_exp_empty = RotaryAxialBoundaryConfig {
                    axial_boundary_mode: RotaryAxialBoundaryMode::ExplicitRange,
                    explicit_u_start: ParamLength::from_mm(5.0),
                    explicit_u_end: ParamLength::from_mm(5.0),
                    ..Default::default()
                };
                let err_empty = resolve_rotary_window(&RotaryWindowInput {
                    rot: &rot,
                    frame: &RigidFrame3::IDENTITY,
                    doc: None,
                    base_mesh: &mesh,
                    selections: &[],
                    extracted_selection: None,
                    boundary: &b_exp_empty,
                    tool_diameter_mm: tool_d,
                    top_height_ref: HeightReference::StockTop,
                    top_offset_mm: 0.0,
                    top_z_wcs: 22.0,
                    bottom_z_wcs: 0.0,
                    op_name: "test_exp_empty",
                })
                .unwrap_err();
                assert!(matches!(err_empty, CamError::InvalidRotarySetup { .. }));
            }
        }

        // 6. SelectedGeometry with real 3D STEP faces (including non-horizontal side/bevel face)
        let step = tutorial_indexed_4side_block_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("block.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let target_face = doc
            .faces
            .iter()
            .find(|f| (f.aabb_mm.max.x - f.aabb_mm.min.x) > 5.0)
            .unwrap();
        let binding = doc.bind_face(target_face.id).unwrap();
        let rot_x = dummy_resolved(
            RotaryAxisKind::XAxis,
            RotaryDirection::RightHandCcw,
            DVec3::ZERO,
        );
        let projected = project_selections_onto_rotary_axis(
            Some(&doc),
            &RigidFrame3::IDENTITY,
            &[GeometrySelectionItem::PlanarFace { binding }],
            None,
            &rot_x,
        )
        .unwrap();
        assert!(approx_eq(projected.0, target_face.aabb_mm.min.x, 0.05));
        assert!(approx_eq(projected.1, target_face.aabb_mm.max.x, 0.05));

        // 7. Operation::rotary_axial_boundary / _mut accessors
        let mut op_2lin = Operation::new("op_r2", "Rot2", OperationKind::Rotary2Linear);
        assert!(op_2lin.rotary_axial_boundary().is_some());
        op_2lin
            .rotary_axial_boundary_mut()
            .unwrap()
            .axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
        assert_eq!(
            op_2lin.rotary_axial_boundary().unwrap().axial_boundary_mode,
            RotaryAxialBoundaryMode::ExplicitRange
        );

        let mut op_4ax = Operation::new("op_r4", "Rot4", OperationKind::Rotary4AxisSim);
        assert!(op_4ax.rotary_axial_boundary().is_some());
        op_4ax
            .rotary_axial_boundary_mut()
            .unwrap()
            .axial_containment = ToolContainmentMode::ToolInsideBoundary;
        assert_eq!(
            op_4ax.rotary_axial_boundary().unwrap().axial_containment,
            ToolContainmentMode::ToolInsideBoundary
        );

        let mut op_2d = Operation::new("op_2d", "Pocket", OperationKind::Pocket2D);
        assert!(op_2d.rotary_axial_boundary().is_none());
        assert!(op_2d.rotary_axial_boundary_mut().is_none());
    }

    #[test]
    fn m120_box_stock_top_resolves_circumscribed_corner_radius_and_respects_overrides() {
        use crate::{
            boundary_preview::{resolve_preview_heights, resolve_rotary_window_for_preview},
            heights::HeightSpec,
            operation::{Operation, OperationKind},
            setup::Setup,
            stock::{FixedBoxXyAlign, FixedBoxZAlign, StockConfig},
            wcs::{AxisAnchor, BoxAnchor27, WcsOriginMode, WorkOffsetSlot},
        };

        let mut setup = Setup::new("s_box", "Box Rotary", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Center,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            },
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(60.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(40.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;

        let empty_doc = chip_cad::CadDocument::empty();
        let rs = setup.resolve(&empty_doc, DisplayUnit::Millimeter).unwrap();
        let rot = rs.rotary.unwrap();
        let expected_corner_r = 20.0_f64.hypot(20.0); // 28.28427...
        assert!(approx_eq(
            rot.stock_outer_radius_mm,
            expected_corner_r,
            1e-6
        ));
        assert!(approx_eq(rs.stock.aabb_wcs().max.z, 20.0, 1e-6));

        let eval_ctx = rs.eval_context(DisplayUnit::Millimeter);
        let mut op = Operation::new("op_rot", "Box Rotary Rough", OperationKind::Rotary2Linear);
        op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);

        // 1. Default StockTop + 0.0: must resolve r_ceiling = 28.284 mm (NOT flat face 20.0 mm!)
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        let rh = resolve_preview_heights(&op, &rs, None, None, DisplayUnit::Millimeter).unwrap();
        assert!(approx_eq(rh.top_z_wcs, 20.0, 1e-6));
        let win_default = resolve_rotary_window_for_preview(
            &op,
            &rs,
            None,
            None,
            None,
            None,
            Some(&rh),
            &eval_ctx,
        )
        .unwrap()
        .unwrap();
        assert!(
            approx_eq(win_default.r_ceiling, expected_corner_r, 1e-6),
            "StockTop + 0.0 on 40x40 box must use circumscribed radius {expected_corner_r:.4}, got {:.4}",
            win_default.r_ceiling
        );

        // 2. Negative StockTop offset (-3.0 mm): engages override at R_stock - 3.0 = 25.284 mm
        op.heights.top = HeightSpec::new(HeightReference::StockTop, -3.0);
        let rh_neg =
            resolve_preview_heights(&op, &rs, None, None, DisplayUnit::Millimeter).unwrap();
        let win_neg = resolve_rotary_window_for_preview(
            &op,
            &rs,
            None,
            None,
            None,
            None,
            Some(&rh_neg),
            &eval_ctx,
        )
        .unwrap()
        .unwrap();
        assert!(approx_eq(win_neg.r_ceiling, expected_corner_r - 3.0, 1e-6));

        // 3. Explicit WcsOrigin + 15.0 mm: genuinely overrides r_ceiling to 15.0 mm
        op.heights.top = HeightSpec::new(HeightReference::WcsOrigin, 15.0);
        let rh_orig =
            resolve_preview_heights(&op, &rs, None, None, DisplayUnit::Millimeter).unwrap();
        let win_orig = resolve_rotary_window_for_preview(
            &op,
            &rs,
            None,
            None,
            None,
            None,
            Some(&rh_orig),
            &eval_ctx,
        )
        .unwrap()
        .unwrap();
        assert!(approx_eq(win_orig.r_ceiling, 15.0, 1e-6));
    }

    #[test]
    fn m120_eval_rotary_stock_radius_and_cutter_footprint_are_exact() {
        let box_centered = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
            DVec3::new(-30.0, -20.0, -20.0),
            DVec3::new(30.0, 20.0, 20.0),
        ));
        let box_offset = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
            DVec3::new(-30.0, -10.0, -20.0),
            DVec3::new(30.0, 30.0, 20.0),
        ));
        let cyl_ecc = ResolvedStockGeometry::axis_aligned_cylinder(
            StockAxis::X,
            DVec3::new(0.0, 4.0, 0.0),
            18.0,
            -30.0,
            30.0,
        );

        let rot_x = dummy_resolved(
            RotaryAxisKind::XAxis,
            RotaryDirection::RightHandCcw,
            DVec3::ZERO,
        );
        // Centered 40x40 box: 20 mm at cardinal flats, 28.284 mm at 45° corners, 0 outside axial
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&box_centered, &rot_x, 0.0, 0.0),
            20.0,
            1e-9
        ));
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&box_centered, &rot_x, 0.0, 45.0),
            20.0_f64.hypot(20.0),
            1e-9
        ));
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&box_centered, &rot_x, 0.0, 90.0),
            20.0,
            1e-9
        ));
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&box_centered, &rot_x, 35.0, 45.0),
            0.0,
            1e-9
        ));

        // Offset box (Y in [-10, +30]): at A=+90° CCW, +Y face rotates onto +Z spindle -> R = 30
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&box_offset, &rot_x, 0.0, 90.0),
            30.0,
            1e-9
        ));
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&box_offset, &rot_x, 0.0, 270.0),
            10.0,
            1e-9
        ));

        // Eccentric cylinder (+4 mm in Y, R=18): at A=+90° CCW -> 22 mm; at A=270° -> 14 mm
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&cyl_ecc, &rot_x, 0.0, 90.0),
            22.0,
            1e-9
        ));
        assert!(approx_eq(
            eval_rotary_stock_radius_mm(&cyl_ecc, &rot_x, 0.0, 270.0),
            14.0,
            1e-9
        ));

        // Zero-radius/zero-offset cutter footprint matches centerline ray identically across all angles
        for stock in [&box_centered, &box_offset, &cyl_ecc] {
            for deg in (0..360).step_by(15) {
                let th = deg as f64;
                let r_ray = eval_rotary_stock_radius_mm(stock, &rot_x, 5.0, th);
                let r_fp = eval_rotary_stock_z_rel_under_cutter(stock, &rot_x, 5.0, 0.0, 0.0, th);
                assert!(approx_eq(r_ray, r_fp, 1e-9));
                // Finite tool_r must always be >= centerline ray
                let r_wide = eval_rotary_stock_z_rel_under_cutter(stock, &rot_x, 5.0, 0.0, 3.0, th);
                assert!(r_wide + 1e-9 >= r_ray);
            }
        }

        // At 35° on 40x40 box with tool_r=3.0, cutter edge hits tilted face at (20 + 3*sin35)/cos35
        let expected_35 = (20.0 + 3.0 * 35.0_f64.to_radians().sin()) / 35.0_f64.to_radians().cos();
        let actual_35 =
            eval_rotary_stock_z_rel_under_cutter(&box_centered, &rot_x, 0.0, 0.0, 3.0, 35.0);
        assert!(approx_eq(actual_35, expected_35, 1e-6));

        // Run extraction: pads active runs and merges gaps <= 15° while keeping large gaps split
        let coords: Vec<(f64, f64)> = (0..180).map(|i| (0.0, i as f64 * 2.0)).collect();
        let mut mask = vec![false; 180];
        for slot in &mut mask[20..25] {
            *slot = true;
        }
        for slot in &mut mask[29..33] {
            *slot = true;
        }
        for slot in &mut mask[90..95] {
            *slot = true;
        }
        let runs = extract_padded_merged_rotary_runs(&coords, &mask, 2.0, 4.0, 4.0, 15.0);
        assert_eq!(
            runs.len(),
            2,
            "short gap should merge, wide gap stays split"
        );
        assert!(runs[0].0 < 20 && runs[0].1 > 32);
        assert!(runs[1].0 < 90 && runs[1].1 > 94);

        // Monotonic angular wrapping never moves backward and avoids 360° wrap jitter
        assert!(approx_eq(
            next_monotonic_rotary_deg(100.0, 100.0),
            100.0,
            1e-9
        ));
        assert!(approx_eq(
            next_monotonic_rotary_deg(100.0, 460.0),
            100.0,
            1e-9
        ));
        assert!(approx_eq(
            next_monotonic_rotary_deg(1942.0, 5550.0),
            1950.0,
            1e-9
        ));

        // Box-corner angular bands at R = 27.6 mm on 40x40 box detect exactly 4 narrow corner bands
        let (frac, bands) = find_box_corner_active_angular_bands(
            &box_centered,
            &rot_x,
            -25.0,
            25.0,
            0.0,
            1.5875,
            27.6,
            3.0,
            15.0,
        );
        assert!(frac > 0.05 && frac < 0.30, "frac={frac}");
        assert_eq!(bands.len(), 4, "bands={bands:?}");
    }

    #[test]
    fn resolve_radial_bounds_uses_circumscribed_radius_on_square_stock_and_matches_window() {
        use crate::{
            HeightSpec, Operation, OperationKind, ResolvedSetup,
            boundary_preview::resolve_preview_heights, resolve_rotary_window_for_preview,
        };
        use chip_math::{DVec2, DisplayUnit, RigidFrame3};

        // 20 x 20 mm square bar centered on X rotary axis at center_wcs.z = 0:
        // flat top is Z = +10 mm, circumscribed corner radius is 10 * sqrt(2) ~= 14.1421 mm.
        let box_stock = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
            DVec3::new(-40.0, -10.0, -10.0),
            DVec3::new(40.0, 10.0, 10.0),
        ));
        let cfg = RotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            axis: RotaryAxisKind::XAxis,
            ..RotaryConfig::default()
        };
        let eval_ctx = EvalContext::default();
        let rot = cfg
            .resolve(&box_stock, &eval_ctx)
            .expect("rotary config resolves on square box stock");
        let expected_corner_r = 10.0 * std::f64::consts::SQRT_2;
        assert!(approx_eq(
            rot.stock_outer_radius_mm,
            expected_corner_r,
            1e-9
        ));

        // StockTop + 0 offset -> R_max = 10 * sqrt(2), NOT flat half = 10.0
        let (r_max_zero, r_min_zero) =
            rot.resolve_radial_bounds(HeightReference::StockTop, 0.0, 10.0, 3.0);
        assert!(approx_eq(r_max_zero, expected_corner_r, 1e-9));
        assert!(approx_eq(r_min_zero, 3.0, 1e-9));

        // Positive StockTop offset (+2 mm) stays clamped to circumscribed stock_outer_radius_mm
        let (r_max_pos, r_min_pos) =
            rot.resolve_radial_bounds(HeightReference::StockTop, 2.0, 12.0, 3.0);
        assert!(approx_eq(r_max_pos, expected_corner_r, 1e-9));
        assert!(approx_eq(r_min_pos, 3.0, 1e-9));

        // Negative StockTop offset (-2 mm) reduces R_max from circumscribed corner radius
        let (r_max_neg, r_min_neg) =
            rot.resolve_radial_bounds(HeightReference::StockTop, -2.0, 8.0, 3.0);
        assert!(approx_eq(r_max_neg, expected_corner_r - 2.0, 1e-9));
        assert!(approx_eq(r_min_neg, 3.0, 1e-9));

        // ModelTop / WcsOrigin use explicit top_z_wcs - center_wcs.z
        let (r_max_model, r_min_model) =
            rot.resolve_radial_bounds(HeightReference::ModelTop, 0.0, 9.0, 2.5);
        assert!(approx_eq(r_max_model, 9.0, 1e-9));
        assert!(approx_eq(r_min_model, 2.5, 1e-9));

        let (r_max_wcs, r_min_wcs) =
            rot.resolve_radial_bounds(HeightReference::WcsOrigin, 0.0, 11.5, -2.0);
        assert!(approx_eq(r_max_wcs, 11.5, 1e-9));
        assert!(approx_eq(r_min_wcs, 0.0, 1e-9));

        // Exact parity with resolve_rotary_window_for_preview
        let rs = ResolvedSetup {
            frame: RigidFrame3::IDENTITY,
            model_pose: RigidFrame3::IDENTITY,
            model_aabb_wcs: Aabb3::new(DVec3::new(-30.0, -8.0, -8.0), DVec3::new(30.0, 8.0, 8.0)),
            stock: box_stock,
            clearance_z_wcs: rot.clearance_radius_mm + 5.0,
            retract_z_wcs: rot.clearance_radius_mm,
            fixture_plate_wcs_shift_xy_mm: DVec2::ZERO,
            probed_pin_datum: None,
            rotary: Some(rot),
        };
        let mut op = Operation::new("rot_sq", "Rotary Square Bar", OperationKind::Rotary4AxisSim);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 3.0);
        let rh = resolve_preview_heights(&op, &rs, None, None, DisplayUnit::Millimeter).unwrap();
        let win = resolve_rotary_window_for_preview(
            &op,
            &rs,
            None,
            None,
            None,
            None,
            Some(&rh),
            &eval_ctx,
        )
        .unwrap()
        .unwrap();
        assert!(approx_eq(win.r_ceiling, r_max_zero, 1e-12));
        assert!(approx_eq(win.r_floor, r_min_zero, 1e-12));
    }
}
