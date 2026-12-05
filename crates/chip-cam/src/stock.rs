use chip_cad::{
    BodyId, CadDocument, CurveKind, align_edge_rotation_matrix, axis_angle_rotation_matrix,
    euler_xyz_deg_to_rotation_matrix, rotation_matrix_to_xyz_euler_deg,
};
use chip_geom2d::{PocketRegion2D, RegionSet2D, region_from_convex_hull_2d};
use chip_math::{
    Aabb3, ArcPolyline2D, ArcSegment2D, DMat3, DVec2, DVec3, EvalContext, ParamLength, RigidFrame3,
};
use serde::{Deserialize, Serialize};

use crate::wcs::CamError;

#[inline]
fn clean_stock_scalar(v: f64) -> f64 {
    if v.abs() <= 1e-9 { 0.0 } else { v }
}

fn is_zero_vec3(v: &[f64; 3]) -> bool {
    v.iter().all(|x| x.abs() <= 1e-9)
}

/// Arbitrary 3D rigid orientation & placement transform (`SE(3)`) applied to a Setup's raw stock
/// in Setup-WCS space about the nominal stock center `c_0`:
/// `p_wcs' = R_stock * (p_wcs - c_0) + c_0 + translate_mm`, where
/// `R_stock = Rz(rz) * Ry(ry) * Rx(rx)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StockTransform {
    #[serde(default, skip_serializing_if = "is_zero_vec3")]
    pub rotate_deg: [f64; 3],
    #[serde(default, skip_serializing_if = "is_zero_vec3")]
    pub translate_mm: [f64; 3],
}

impl Default for StockTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl StockTransform {
    /// Identity stock transform (`rotate_deg = [0, 0, 0]`, `translate_mm = [0, 0, 0]`).
    pub const IDENTITY: Self = Self {
        rotate_deg: [0.0, 0.0, 0.0],
        translate_mm: [0.0, 0.0, 0.0],
    };

    /// Direct Euler `Rx/Ry/Rz` (degrees) + XYZ translation (`mm`) constructor.
    pub const fn with_euler_deg(rotate_deg: [f64; 3], translate_mm: [f64; 3]) -> Self {
        Self {
            rotate_deg,
            translate_mm,
        }
    }

    /// Returns `true` when both rotation and translation are zero within `1e-9`.
    #[inline]
    pub fn is_identity(&self) -> bool {
        is_zero_vec3(&self.rotate_deg) && is_zero_vec3(&self.translate_mm)
    }

    /// Returns `true` when any Euler rotation angle is non-zero (`> 1e-9 deg`).
    #[inline]
    pub fn has_rotation(&self) -> bool {
        !is_zero_vec3(&self.rotate_deg)
    }

    /// Returns `true` when the stock is tilted out of the Setup XY plane
    /// (`|R_stock * Z_wcs · Z_wcs| < 1.0 - 1e-6`), requiring volumetric `Tri-Dexel` simulation.
    ///
    /// Pure Z-axis yaw rotations (`Rz`) return `false`.
    #[inline]
    pub fn has_xy_tilt(&self) -> bool {
        if !self.has_rotation() {
            return false;
        }
        let r = self.rotation_matrix();
        (r * DVec3::Z).dot(DVec3::Z).abs() < 1.0 - 1e-6
    }

    /// Validates that all rotation and translation components are finite.
    pub fn validate(&self) -> Result<(), CamError> {
        for (name, v) in [
            ("stock_transform.rotate_deg[0]", self.rotate_deg[0]),
            ("stock_transform.rotate_deg[1]", self.rotate_deg[1]),
            ("stock_transform.rotate_deg[2]", self.rotate_deg[2]),
            ("stock_transform.translate_mm[0]", self.translate_mm[0]),
            ("stock_transform.translate_mm[1]", self.translate_mm[1]),
            ("stock_transform.translate_mm[2]", self.translate_mm[2]),
        ] {
            if !v.is_finite() {
                return Err(CamError::InvalidParameter {
                    param: name,
                    value: v,
                    reason: "must be finite (not NaN or Inf)",
                });
            }
        }
        Ok(())
    }

    /// Exact `f64` rotation matrix `R_stock = Rz(rz) * Ry(ry) * Rx(rx)`.
    #[inline]
    pub fn rotation_matrix(&self) -> DMat3 {
        if !self.has_rotation() {
            DMat3::IDENTITY
        } else {
            euler_xyz_deg_to_rotation_matrix(self.rotate_deg)
        }
    }

    /// Canonical rigid [`RigidFrame3`] mapping nominal stock-centered local coordinates
    /// (`q = p_wcs - nominal_center_wcs`) into transformed Setup-WCS coordinates
    /// (`R_stock * q + nominal_center_wcs + translate_mm`).
    #[inline]
    pub fn to_rigid_frame(&self, nominal_center_wcs: DVec3) -> RigidFrame3 {
        let origin_mm = nominal_center_wcs + DVec3::from_array(self.translate_mm);
        if !self.has_rotation() {
            RigidFrame3::IDENTITY.with_origin(origin_mm)
        } else {
            let r = self.rotation_matrix();
            RigidFrame3 {
                origin_mm,
                x_axis: r.x_axis,
                y_axis: r.y_axis,
                z_axis: r.z_axis,
            }
        }
    }

    /// Composes an incremental rotation around an arbitrary finite non-zero 3D `axis` by
    /// `angle_deg` onto `self` (`R' = R_axis_angle * R_stock`), preserving `translate_mm`.
    pub fn rotated_axis_angle_deg(&self, axis: DVec3, angle_deg: f64) -> Result<Self, CamError> {
        self.validate()?;
        if !angle_deg.is_finite() {
            return Err(CamError::InvalidParameter {
                param: "angle_deg",
                value: angle_deg,
                reason: "must be finite",
            });
        }
        if !axis.is_finite() || axis.length_squared() <= 1e-12 {
            return Err(CamError::InvalidParameter {
                param: "axis",
                value: axis.length(),
                reason: "must be finite and non-zero length",
            });
        }
        let delta = axis_angle_rotation_matrix(axis, angle_deg).map_err(|_| {
            CamError::InvalidParameter {
                param: "axis",
                value: axis.length(),
                reason: "must be finite and non-zero length",
            }
        })?;
        let new_r = delta * self.rotation_matrix();
        Ok(Self {
            rotate_deg: rotation_matrix_to_xyz_euler_deg(new_r),
            translate_mm: self.translate_mm,
        })
    }

    /// Composes a shortest-arc rotation aligning `local_axis` (expressed in current stock-rotated
    /// Setup WCS coordinates) with `target_wcs_axis`.
    pub fn from_axis_alignment(
        &self,
        local_axis: DVec3,
        target_wcs_axis: DVec3,
    ) -> Result<Self, CamError> {
        self.validate()?;
        if !local_axis.is_finite() || local_axis.length_squared() <= 1e-12 {
            return Err(CamError::InvalidParameter {
                param: "local_axis",
                value: local_axis.length(),
                reason: "must be finite and non-zero length",
            });
        }
        if !target_wcs_axis.is_finite() || target_wcs_axis.length_squared() <= 1e-12 {
            return Err(CamError::InvalidParameter {
                param: "target_wcs_axis",
                value: target_wcs_axis.length(),
                reason: "must be finite and non-zero length",
            });
        }
        let delta = align_edge_rotation_matrix(local_axis, target_wcs_axis).map_err(|_| {
            CamError::InvalidParameter {
                param: "local_axis",
                value: local_axis.z,
                reason: "axis direction cannot be aligned with target axis",
            }
        })?;
        let new_r = delta * self.rotation_matrix();
        Ok(Self {
            rotate_deg: rotation_matrix_to_xyz_euler_deg(new_r),
            translate_mm: self.translate_mm,
        })
    }

    /// Adds an incremental Setup-WCS translation `delta_mm`.
    pub fn translated_by(&self, delta_mm: DVec3) -> Self {
        if !delta_mm.is_finite() {
            return *self;
        }
        Self {
            rotate_deg: self.rotate_deg,
            translate_mm: [
                clean_stock_scalar(self.translate_mm[0] + delta_mm.x),
                clean_stock_scalar(self.translate_mm[1] + delta_mm.y),
                clean_stock_scalar(self.translate_mm[2] + delta_mm.z),
            ],
        }
    }
}

/// Principal WCS axis along which Cylindrical Stock is oriented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum StockAxis {
    X,
    Y,
    #[default]
    Z,
}

impl StockAxis {
    pub const ALL: [Self; 3] = [Self::Z, Self::X, Self::Y];

    pub const fn label(self) -> &'static str {
        match self {
            Self::X => "WCS X Axis",
            Self::Y => "WCS Y Axis",
            Self::Z => "WCS Z Axis (Vertical Bar)",
        }
    }

    #[inline]
    pub const fn unit_vec(self) -> DVec3 {
        match self {
            Self::X => DVec3::X,
            Self::Y => DVec3::Y,
            Self::Z => DVec3::Z,
        }
    }
}

/// XY alignment of CAD model inside Fixed-Size Box Stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum FixedBoxXyAlign {
    #[default]
    CenterXy,
    OffsetFromFrontLeft {
        dx: ParamLength,
        dy: ParamLength,
    },
}

/// Z alignment of CAD model inside Fixed-Size Box Stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum FixedBoxZAlign {
    OffsetFromTop { top_allowance: ParamLength },
    OffsetFromBottom { bottom_allowance: ParamLength },
    CenterZ,
}

impl Default for FixedBoxZAlign {
    fn default() -> Self {
        Self::OffsetFromTop {
            top_allowance: ParamLength::from_mm(1.0),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_sheet_thickness() -> ParamLength {
    ParamLength::from_mm(12.0)
}

fn is_default_sheet_thickness(p: &ParamLength) -> bool {
    p.expr.as_deref().is_none_or(|s| s.trim().is_empty()) && (p.value_mm - 12.0).abs() <= 1e-9
}

/// Parametric Stock definition in oriented Setup WCS axes (`03-setups-wcs.md`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StockConfig {
    RelativeBox {
        side_pos_x: ParamLength,
        side_neg_x: ParamLength,
        side_pos_y: ParamLength,
        side_neg_y: ParamLength,
        #[serde(default = "default_true")]
        symmetric_xy: bool,
        top_offset_z: ParamLength,
        bottom_offset_z: ParamLength,
        /// Nominal sheet Z thickness (`mm`) used when resolving Pure-2D projects (`models = []`).
        #[serde(
            default = "default_sheet_thickness",
            skip_serializing_if = "is_default_sheet_thickness"
        )]
        sheet_thickness_z: ParamLength,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        round_increment_mm: Option<f64>,
    },
    FixedBox {
        width_x: ParamLength,
        depth_y: ParamLength,
        height_z: ParamLength,
        #[serde(default)]
        xy_align: FixedBoxXyAlign,
        #[serde(default)]
        z_align: FixedBoxZAlign,
    },
    RelativeCylinder {
        #[serde(default)]
        axis: StockAxis,
        radial_offset: ParamLength,
        top_offset: ParamLength,
        bottom_offset: ParamLength,
    },
    FixedCylinder {
        #[serde(default)]
        axis: StockAxis,
        diameter: ParamLength,
        length: ParamLength,
        axial_top_offset: ParamLength,
    },
}

impl Default for StockConfig {
    fn default() -> Self {
        Self::RelativeBox {
            side_pos_x: ParamLength::from_mm(2.0),
            side_neg_x: ParamLength::from_mm(2.0),
            side_pos_y: ParamLength::from_mm(2.0),
            side_neg_y: ParamLength::from_mm(2.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(1.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: default_sheet_thickness(),
            round_increment_mm: None,
        }
    }
}

impl StockConfig {
    pub const fn kind_label(&self) -> &'static str {
        match self {
            Self::RelativeBox { .. } => "Relative Box Stock",
            Self::FixedBox { .. } => "Fixed-Size Box Stock",
            Self::RelativeCylinder { .. } => "Relative Cylindrical Stock",
            Self::FixedCylinder { .. } => "Fixed Cylindrical Stock",
        }
    }

    /// Evaluates the nominal Z sheet thickness (`mm`) used to form the virtual part Z span
    /// `[-thickness, 0]` in Pure-2D projects (`doc.bodies.is_empty()`).
    pub fn pure_2d_sheet_thickness_mm(&self, display_unit: chip_math::DisplayUnit) -> f64 {
        let ctx = EvalContext::new(display_unit);
        match self {
            Self::RelativeBox {
                sheet_thickness_z, ..
            } => {
                let mut p = sheet_thickness_z.clone();
                let _ = p.reevaluate(&ctx);
                if p.value_mm.is_finite() && p.value_mm > 0.05 {
                    p.value_mm
                } else {
                    12.0
                }
            }
            Self::FixedBox { height_z, .. } => {
                let mut p = height_z.clone();
                let _ = p.reevaluate(&ctx);
                if p.value_mm.is_finite() && p.value_mm > 0.05 {
                    p.value_mm
                } else {
                    12.0
                }
            }
            Self::FixedCylinder { length, .. } => {
                let mut p = length.clone();
                let _ = p.reevaluate(&ctx);
                if p.value_mm.is_finite() && p.value_mm > 0.05 {
                    p.value_mm
                } else {
                    12.0
                }
            }
            Self::RelativeCylinder { .. } => 12.0,
        }
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        match self {
            Self::RelativeBox {
                side_pos_x,
                side_neg_x,
                side_pos_y,
                side_neg_y,
                top_offset_z,
                bottom_offset_z,
                sheet_thickness_z,
                ..
            } => {
                for p in [
                    side_pos_x,
                    side_neg_x,
                    side_pos_y,
                    side_neg_y,
                    top_offset_z,
                    bottom_offset_z,
                    sheet_thickness_z,
                ] {
                    let _ = p.reevaluate(ctx);
                }
            }
            Self::FixedBox {
                width_x,
                depth_y,
                height_z,
                xy_align,
                z_align,
            } => {
                let _ = width_x.reevaluate(ctx);
                let _ = depth_y.reevaluate(ctx);
                let _ = height_z.reevaluate(ctx);
                if let FixedBoxXyAlign::OffsetFromFrontLeft { dx, dy } = xy_align {
                    let _ = dx.reevaluate(ctx);
                    let _ = dy.reevaluate(ctx);
                }
                match z_align {
                    FixedBoxZAlign::OffsetFromTop { top_allowance } => {
                        let _ = top_allowance.reevaluate(ctx);
                    }
                    FixedBoxZAlign::OffsetFromBottom { bottom_allowance } => {
                        let _ = bottom_allowance.reevaluate(ctx);
                    }
                    FixedBoxZAlign::CenterZ => {}
                }
            }
            Self::RelativeCylinder {
                radial_offset,
                top_offset,
                bottom_offset,
                ..
            } => {
                let _ = radial_offset.reevaluate(ctx);
                let _ = top_offset.reevaluate(ctx);
                let _ = bottom_offset.reevaluate(ctx);
            }
            Self::FixedCylinder {
                diameter,
                length,
                axial_top_offset,
                ..
            } => {
                let _ = diameter.reevaluate(ctx);
                let _ = length.reevaluate(ctx);
                let _ = axial_top_offset.reevaluate(ctx);
            }
        }
    }

    /// Computes unshifted stock bounds in the rotation-only WCS frame (`origin == ZERO`) around `model_rot_aabb`.
    pub fn compute_oriented_bounds(
        &self,
        model_rot_aabb: &Aabb3,
    ) -> Result<ResolvedStockGeometry, CamError> {
        let model_size = model_rot_aabb.size();
        match self {
            Self::RelativeBox {
                side_pos_x,
                side_neg_x,
                side_pos_y,
                side_neg_y,
                symmetric_xy,
                top_offset_z,
                bottom_offset_z,
                round_increment_mm,
                ..
            } => {
                let px = side_pos_x.value_mm.max(0.0);
                let nx = if *symmetric_xy {
                    px
                } else {
                    side_neg_x.value_mm.max(0.0)
                };
                let py = side_pos_y.value_mm.max(0.0);
                let ny = if *symmetric_xy {
                    py
                } else {
                    side_neg_y.value_mm.max(0.0)
                };
                let tz = top_offset_z.value_mm.max(0.0);
                let bz = bottom_offset_z.value_mm.max(0.0);

                let mut min = DVec3::new(
                    model_rot_aabb.min.x - nx,
                    model_rot_aabb.min.y - ny,
                    model_rot_aabb.min.z - bz,
                );
                let mut max = DVec3::new(
                    model_rot_aabb.max.x + px,
                    model_rot_aabb.max.y + py,
                    model_rot_aabb.max.z + tz,
                );

                if let Some(inc) = *round_increment_mm
                    && inc.is_finite()
                    && inc > 1e-4
                {
                    let cur_sz = max - min;
                    let rounded = DVec3::new(
                        (cur_sz.x / inc).ceil() * inc,
                        (cur_sz.y / inc).ceil() * inc,
                        (cur_sz.z / inc).ceil() * inc,
                    );
                    let extra = (rounded - cur_sz).max(DVec3::ZERO);
                    // Expand symmetrically in XY and on bottom Z
                    min.x -= 0.5 * extra.x;
                    max.x += 0.5 * extra.x;
                    min.y -= 0.5 * extra.y;
                    max.y += 0.5 * extra.y;
                    min.z -= extra.z;
                }

                Ok(ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
                    min, max,
                )))
            }
            Self::FixedBox {
                width_x,
                depth_y,
                height_z,
                xy_align,
                z_align,
            } => {
                let wx = width_x.value_mm;
                let dy = depth_y.value_mm;
                let hz = height_z.value_mm;
                for (name, v) in [("width_x", wx), ("depth_y", dy), ("height_z", hz)] {
                    if !v.is_finite() || v <= 0.0 {
                        return Err(CamError::InvalidStockDimension {
                            field: name,
                            value_mm: v,
                        });
                    }
                }
                if wx + 1e-4 < model_size.x {
                    return Err(CamError::StockSmallerThanModel {
                        axis: "X",
                        stock_mm: wx,
                        model_mm: model_size.x,
                    });
                }
                if dy + 1e-4 < model_size.y {
                    return Err(CamError::StockSmallerThanModel {
                        axis: "Y",
                        stock_mm: dy,
                        model_mm: model_size.y,
                    });
                }
                if hz + 1e-4 < model_size.z {
                    return Err(CamError::StockSmallerThanModel {
                        axis: "Z",
                        stock_mm: hz,
                        model_mm: model_size.z,
                    });
                }

                let (min_x, min_y) = match xy_align {
                    FixedBoxXyAlign::CenterXy => {
                        let c = model_rot_aabb.center();
                        (c.x - 0.5 * wx, c.y - 0.5 * dy)
                    }
                    FixedBoxXyAlign::OffsetFromFrontLeft { dx, dy: off_y } => (
                        model_rot_aabb.min.x - dx.value_mm,
                        model_rot_aabb.min.y - off_y.value_mm,
                    ),
                };
                let max_z = match z_align {
                    FixedBoxZAlign::OffsetFromTop { top_allowance } => {
                        model_rot_aabb.max.z + top_allowance.value_mm
                    }
                    FixedBoxZAlign::OffsetFromBottom { bottom_allowance } => {
                        model_rot_aabb.min.z - bottom_allowance.value_mm + hz
                    }
                    FixedBoxZAlign::CenterZ => model_rot_aabb.center().z + 0.5 * hz,
                };
                let min_z = max_z - hz;

                Ok(ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
                    DVec3::new(min_x, min_y, min_z),
                    DVec3::new(min_x + wx, min_y + dy, max_z),
                )))
            }
            Self::RelativeCylinder {
                axis,
                radial_offset,
                top_offset,
                bottom_offset,
            } => {
                let ro = radial_offset.value_mm.max(0.0);
                let to = top_offset.value_mm.max(0.0);
                let bo = bottom_offset.value_mm.max(0.0);
                let c = model_rot_aabb.center();
                let (rad_model, min_ax, max_ax) = match axis {
                    StockAxis::Z => (
                        0.5 * model_size.x.hypot(model_size.y),
                        model_rot_aabb.min.z - bo,
                        model_rot_aabb.max.z + to,
                    ),
                    StockAxis::X => (
                        0.5 * model_size.y.hypot(model_size.z),
                        model_rot_aabb.min.x - bo,
                        model_rot_aabb.max.x + to,
                    ),
                    StockAxis::Y => (
                        0.5 * model_size.x.hypot(model_size.z),
                        model_rot_aabb.min.y - bo,
                        model_rot_aabb.max.y + to,
                    ),
                };
                let radius_mm = (rad_model + ro).max(0.5);
                Ok(build_cylinder_stock(*axis, c, radius_mm, min_ax, max_ax))
            }
            Self::FixedCylinder {
                axis,
                diameter,
                length,
                axial_top_offset,
            } => {
                let d = diameter.value_mm;
                let len = length.value_mm;
                if !d.is_finite() || d <= 0.0 {
                    return Err(CamError::InvalidStockDimension {
                        field: "diameter",
                        value_mm: d,
                    });
                }
                if !len.is_finite() || len <= 0.0 {
                    return Err(CamError::InvalidStockDimension {
                        field: "length",
                        value_mm: len,
                    });
                }
                let radius_mm = 0.5 * d;
                let c = model_rot_aabb.center();
                let top_allow = axial_top_offset.value_mm;
                let max_ax = match axis {
                    StockAxis::Z => model_rot_aabb.max.z + top_allow,
                    StockAxis::X => model_rot_aabb.max.x + top_allow,
                    StockAxis::Y => model_rot_aabb.max.y + top_allow,
                };
                let min_ax = max_ax - len;
                Ok(build_cylinder_stock(*axis, c, radius_mm, min_ax, max_ax))
            }
        }
    }
}

fn build_cylinder_stock(
    axis: StockAxis,
    center: DVec3,
    radius_mm: f64,
    min_axial_mm: f64,
    max_axial_mm: f64,
) -> ResolvedStockGeometry {
    ResolvedStockGeometry::axis_aligned_cylinder(
        axis,
        center,
        radius_mm,
        min_axial_mm,
        max_axial_mm,
    )
}

/// Concrete evaluated 3D stock shape in active Setup WCS coordinates (`mm`), preserving exact
/// rigid orientation (`frame_wcs` / `axis_dir_wcs`) alongside its tight Setup-WCS `aabb_wcs`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResolvedStockGeometry {
    Box {
        aabb_wcs: Aabb3,
        local_half_extents_mm: DVec3,
        frame_wcs: RigidFrame3,
    },
    Cylinder {
        axis: StockAxis,
        center_wcs: DVec3,
        axis_dir_wcs: DVec3,
        radius_mm: f64,
        min_axial_mm: f64,
        max_axial_mm: f64,
        aabb_wcs: Aabb3,
    },
}

fn rect_region_2d_local(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> RegionSet2D {
    if max_x - min_x <= 1e-4 || max_y - min_y <= 1e-4 {
        return RegionSet2D::empty();
    }
    let p0 = DVec2::new(min_x, min_y);
    let p1 = DVec2::new(max_x, min_y);
    let p2 = DVec2::new(max_x, max_y);
    let p3 = DVec2::new(min_x, max_y);
    let outer = ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line { start: p0, end: p1 },
            ArcSegment2D::Line { start: p1, end: p2 },
            ArcSegment2D::Line { start: p2, end: p3 },
            ArcSegment2D::Line { start: p3, end: p0 },
        ],
        closed: true,
    };
    RegionSet2D::from_single(PocketRegion2D::new(outer, Vec::new()))
}

impl ResolvedStockGeometry {
    /// Constructs an axis-aligned rectangular box stock from an exact Setup-WCS [`Aabb3`].
    #[inline]
    pub fn axis_aligned_box(aabb_wcs: Aabb3) -> Self {
        let (origin_mm, local_half_extents_mm) = if aabb_wcs.is_valid() {
            (aabb_wcs.center(), 0.5 * aabb_wcs.size())
        } else {
            (DVec3::ZERO, DVec3::ZERO)
        };
        Self::Box {
            aabb_wcs,
            local_half_extents_mm,
            frame_wcs: RigidFrame3::IDENTITY.with_origin(origin_mm),
        }
    }

    /// Constructs an arbitrarily oriented box stock (OBB) from its Setup-WCS [`RigidFrame3`]
    /// (centered at `frame_wcs.origin_mm`) and positive local half-extents, computing the exact
    /// tight Setup-WCS `aabb_wcs` over all 8 transformed corners.
    pub fn oriented_box(frame_wcs: RigidFrame3, local_half_extents_mm: DVec3) -> Self {
        let h = local_half_extents_mm.max(DVec3::ZERO);
        let mut aabb_wcs = Aabb3::EMPTY;
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    aabb_wcs.extend_point(frame_wcs.local_to_world_point(DVec3::new(
                        sx * h.x,
                        sy * h.y,
                        sz * h.z,
                    )));
                }
            }
        }
        Self::Box {
            aabb_wcs,
            local_half_extents_mm: h,
            frame_wcs,
        }
    }

    /// Constructs a cardinal axis-aligned cylindrical stock along `axis`.
    pub fn axis_aligned_cylinder(
        axis: StockAxis,
        center: DVec3,
        radius_mm: f64,
        min_axial_mm: f64,
        max_axial_mm: f64,
    ) -> Self {
        let aabb_wcs = match axis {
            StockAxis::Z => Aabb3::new(
                DVec3::new(center.x - radius_mm, center.y - radius_mm, min_axial_mm),
                DVec3::new(center.x + radius_mm, center.y + radius_mm, max_axial_mm),
            ),
            StockAxis::X => Aabb3::new(
                DVec3::new(min_axial_mm, center.y - radius_mm, center.z - radius_mm),
                DVec3::new(max_axial_mm, center.y + radius_mm, center.z + radius_mm),
            ),
            StockAxis::Y => Aabb3::new(
                DVec3::new(center.x - radius_mm, min_axial_mm, center.z - radius_mm),
                DVec3::new(center.x + radius_mm, max_axial_mm, center.z + radius_mm),
            ),
        };
        Self::Cylinder {
            axis,
            center_wcs: aabb_wcs.center(),
            axis_dir_wcs: axis.unit_vec(),
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            aabb_wcs,
        }
    }

    /// Constructs an arbitrarily oriented cylindrical stock centered at `center_wcs` with unit
    /// axis `axis_dir_wcs`, radius `radius_mm`, and `half_length_mm`, computing the exact analytic
    /// tight Setup-WCS `aabb_wcs`.
    pub fn oriented_cylinder(
        axis: StockAxis,
        center_wcs: DVec3,
        axis_dir_wcs: DVec3,
        radius_mm: f64,
        half_length_mm: f64,
    ) -> Self {
        let u = if axis_dir_wcs.is_finite() && axis_dir_wcs.length_squared() > 1e-12 {
            axis_dir_wcs.normalize()
        } else {
            axis.unit_vec()
        };
        let r = radius_mm.max(0.0);
        let h = half_length_mm.max(0.0);
        let ex = h * u.x.abs() + r * (1.0 - u.x * u.x).max(0.0).sqrt();
        let ey = h * u.y.abs() + r * (1.0 - u.y * u.y).max(0.0).sqrt();
        let ez = h * u.z.abs() + r * (1.0 - u.z * u.z).max(0.0).sqrt();
        let ext = DVec3::new(ex, ey, ez);
        let aabb_wcs = Aabb3::new(center_wcs - ext, center_wcs + ext);
        let c_ax = center_wcs.dot(u);
        Self::Cylinder {
            axis,
            center_wcs,
            axis_dir_wcs: u,
            radius_mm: r,
            min_axial_mm: c_ax - h,
            max_axial_mm: c_ax + h,
            aabb_wcs,
        }
    }

    #[inline]
    pub fn aabb_wcs(&self) -> Aabb3 {
        match *self {
            Self::Box { aabb_wcs, .. } | Self::Cylinder { aabb_wcs, .. } => aabb_wcs,
        }
    }

    /// Returns `true` when this stock has no rotation relative to Setup WCS cardinal axes
    /// (taking the zero-overhead axis-aligned fast path).
    #[inline]
    pub fn is_axis_aligned(&self) -> bool {
        match *self {
            Self::Box { frame_wcs, .. } => {
                frame_wcs.x_axis.dot(DVec3::X) >= 1.0 - 1e-9
                    && frame_wcs.y_axis.dot(DVec3::Y) >= 1.0 - 1e-9
                    && frame_wcs.z_axis.dot(DVec3::Z) >= 1.0 - 1e-9
            }
            Self::Cylinder {
                axis, axis_dir_wcs, ..
            } => axis_dir_wcs.dot(axis.unit_vec()) >= 1.0 - 1e-9,
        }
    }

    /// Returns `true` for a cylindrical stock whose axis is parallel to Setup WCS `±Z`.
    #[inline]
    pub fn is_z_aligned_cylinder(&self) -> bool {
        matches!(
            *self,
            Self::Cylinder { axis_dir_wcs, .. } if axis_dir_wcs.z.abs() >= 1.0 - 1e-9
        )
    }

    /// Returns the OBB center/axes [`RigidFrame3`] for `Box` stock (`None` for `Cylinder`).
    #[inline]
    pub fn box_frame_wcs(&self) -> Option<RigidFrame3> {
        match *self {
            Self::Box { frame_wcs, .. } => Some(frame_wcs),
            Self::Cylinder { .. } => None,
        }
    }

    /// Returns the local OBB half-extents `(hx, hy, hz)` for `Box` stock (`None` for `Cylinder`).
    #[inline]
    pub fn box_half_extents(&self) -> Option<DVec3> {
        match *self {
            Self::Box {
                local_half_extents_mm,
                ..
            } => Some(local_half_extents_mm),
            Self::Cylinder { .. } => None,
        }
    }

    /// Returns the 8 ordered WCS corners of a `Box` stock (or `aabb_wcs` corners for `Cylinder`):
    /// bottom `(-x,-y), (+x,-y), (+x,+y), (-x,+y)` followed by top `(-x,-y), (+x,-y), (+x,+y), (-x,+y)`.
    pub fn corners_wcs(&self) -> [DVec3; 8] {
        match *self {
            Self::Box {
                aabb_wcs,
                local_half_extents_mm,
                frame_wcs,
            } => {
                if self.is_axis_aligned() {
                    let min = aabb_wcs.min;
                    let max = aabb_wcs.max;
                    [
                        DVec3::new(min.x, min.y, min.z),
                        DVec3::new(max.x, min.y, min.z),
                        DVec3::new(max.x, max.y, min.z),
                        DVec3::new(min.x, max.y, min.z),
                        DVec3::new(min.x, min.y, max.z),
                        DVec3::new(max.x, min.y, max.z),
                        DVec3::new(max.x, max.y, max.z),
                        DVec3::new(min.x, max.y, max.z),
                    ]
                } else {
                    let h = local_half_extents_mm;
                    let signs = [
                        (-1.0, -1.0, -1.0),
                        (1.0, -1.0, -1.0),
                        (1.0, 1.0, -1.0),
                        (-1.0, 1.0, -1.0),
                        (-1.0, -1.0, 1.0),
                        (1.0, -1.0, 1.0),
                        (1.0, 1.0, 1.0),
                        (-1.0, 1.0, 1.0),
                    ];
                    signs.map(|(sx, sy, sz)| {
                        frame_wcs.local_to_world_point(DVec3::new(sx * h.x, sy * h.y, sz * h.z))
                    })
                }
            }
            Self::Cylinder { aabb_wcs, .. } => {
                let min = aabb_wcs.min;
                let max = aabb_wcs.max;
                [
                    DVec3::new(min.x, min.y, min.z),
                    DVec3::new(max.x, min.y, min.z),
                    DVec3::new(max.x, max.y, min.z),
                    DVec3::new(min.x, max.y, min.z),
                    DVec3::new(min.x, min.y, max.z),
                    DVec3::new(max.x, min.y, max.z),
                    DVec3::new(max.x, max.y, max.z),
                    DVec3::new(min.x, max.y, max.z),
                ]
            }
        }
    }

    /// Returns a right-handed orthonormal basis `(e1, e2, u)` for `Cylinder` stock with `e1 × e2 = u`
    /// where `u = axis_dir_wcs.normalize()`.
    pub fn cylinder_orthonormal_basis(&self) -> Option<(DVec3, DVec3, DVec3)> {
        match *self {
            Self::Cylinder {
                axis, axis_dir_wcs, ..
            } => {
                let u = if axis_dir_wcs.is_finite() && axis_dir_wcs.length_squared() > 1e-12 {
                    axis_dir_wcs.normalize()
                } else {
                    axis.unit_vec()
                };
                if (u - DVec3::Z).length_squared() <= 1e-12 {
                    return Some((DVec3::X, DVec3::Y, DVec3::Z));
                }
                if (u - DVec3::X).length_squared() <= 1e-12 {
                    return Some((DVec3::Y, DVec3::Z, DVec3::X));
                }
                if (u - DVec3::Y).length_squared() <= 1e-12 {
                    return Some((DVec3::Z, DVec3::X, DVec3::Y));
                }
                let fallback = if u.dot(DVec3::X).abs() < 0.9 {
                    DVec3::X
                } else {
                    DVec3::Y
                };
                let e1 = (fallback - u * fallback.dot(u)).normalize();
                let e2 = u.cross(e1).normalize();
                Some((e1, e2, u))
            }
            Self::Box { .. } => None,
        }
    }

    /// Applies a per-Setup [`StockTransform`] about the nominal stock center in Setup WCS.
    ///
    /// Returns `self` untouched (bit-for-bit) when `xf.is_identity()`.
    pub fn apply_stock_transform(self, xf: StockTransform) -> Self {
        if xf.is_identity() {
            return self;
        }
        let t = DVec3::from_array(xf.translate_mm);
        if !xf.has_rotation() {
            return self.shifted_by(t);
        }
        let r = xf.rotation_matrix();
        match self {
            Self::Box {
                local_half_extents_mm,
                frame_wcs,
                ..
            } => {
                let new_frame = RigidFrame3 {
                    origin_mm: frame_wcs.origin_mm + t,
                    x_axis: (r * frame_wcs.x_axis).normalize(),
                    y_axis: (r * frame_wcs.y_axis).normalize(),
                    z_axis: (r * frame_wcs.z_axis).normalize(),
                };
                Self::oriented_box(new_frame, local_half_extents_mm)
            }
            Self::Cylinder {
                axis,
                center_wcs,
                axis_dir_wcs,
                radius_mm,
                min_axial_mm,
                max_axial_mm,
                ..
            } => {
                let half_len = 0.5 * (max_axial_mm - min_axial_mm).abs();
                let new_center = center_wcs + t;
                let new_axis_dir = (r * axis_dir_wcs).normalize_or_zero();
                Self::oriented_cylinder(axis, new_center, new_axis_dir, radius_mm, half_len)
            }
        }
    }

    pub fn shifted_by(self, shift_wcs: DVec3) -> Self {
        match self {
            Self::Box {
                aabb_wcs,
                local_half_extents_mm,
                frame_wcs,
            } => Self::Box {
                aabb_wcs: Aabb3::new(aabb_wcs.min + shift_wcs, aabb_wcs.max + shift_wcs),
                local_half_extents_mm,
                frame_wcs: frame_wcs.with_origin(frame_wcs.origin_mm + shift_wcs),
            },
            Self::Cylinder {
                axis,
                center_wcs,
                axis_dir_wcs,
                radius_mm,
                min_axial_mm,
                max_axial_mm,
                aabb_wcs,
            } => {
                let ax_shift = if self.is_axis_aligned() {
                    match axis {
                        StockAxis::Z => shift_wcs.z,
                        StockAxis::X => shift_wcs.x,
                        StockAxis::Y => shift_wcs.y,
                    }
                } else {
                    shift_wcs.dot(axis_dir_wcs)
                };
                Self::Cylinder {
                    axis,
                    center_wcs: center_wcs + shift_wcs,
                    axis_dir_wcs,
                    radius_mm,
                    min_axial_mm: min_axial_mm + ax_shift,
                    max_axial_mm: max_axial_mm + ax_shift,
                    aabb_wcs: Aabb3::new(aabb_wcs.min + shift_wcs, aabb_wcs.max + shift_wcs),
                }
            }
        }
    }

    /// Computes the exact 2D XY stock footprint [`RegionSet2D`] in Setup WCS:
    /// - Axis-aligned `Box`: exact rectangle fast path.
    /// - Oriented `Box`: exact 2D convex hull of the 8 projected OBB corners.
    /// - Z-aligned `Cylinder`: exact circular [`ArcPolyline2D`] disk fast path.
    /// - Horizontal cardinal `Cylinder`: exact rectangle fast path.
    /// - Tilted/oriented `Cylinder`: exact 2D convex hull of 64-point top & bottom endcap samples.
    pub fn footprint_2d_wcs(&self) -> RegionSet2D {
        match *self {
            Self::Box { aabb_wcs, .. } => {
                if self.is_axis_aligned() {
                    rect_region_2d_local(
                        aabb_wcs.min.x,
                        aabb_wcs.min.y,
                        aabb_wcs.max.x,
                        aabb_wcs.max.y,
                    )
                } else {
                    let corners = self.corners_wcs();
                    let pts_2d: Vec<DVec2> = corners.iter().map(|c| DVec2::new(c.x, c.y)).collect();
                    region_from_convex_hull_2d(&pts_2d).unwrap_or_else(|| {
                        rect_region_2d_local(
                            aabb_wcs.min.x,
                            aabb_wcs.min.y,
                            aabb_wcs.max.x,
                            aabb_wcs.max.y,
                        )
                    })
                }
            }
            Self::Cylinder {
                center_wcs,
                radius_mm,
                min_axial_mm,
                max_axial_mm,
                aabb_wcs,
                ..
            } => {
                if self.is_z_aligned_cylinder() {
                    RegionSet2D::from_circle(DVec2::new(center_wcs.x, center_wcs.y), radius_mm)
                } else if self.is_axis_aligned() {
                    rect_region_2d_local(
                        aabb_wcs.min.x,
                        aabb_wcs.min.y,
                        aabb_wcs.max.x,
                        aabb_wcs.max.y,
                    )
                } else if let Some((e1, e2, u)) = self.cylinder_orthonormal_basis() {
                    const SAMPLES: usize = 64;
                    let half_len = 0.5 * (max_axial_mm - min_axial_mm).abs();
                    let mut pts_2d = Vec::with_capacity(SAMPLES * 2);
                    for sign in [-1.0_f64, 1.0_f64] {
                        let cap_c = center_wcs + u * (sign * half_len);
                        for i in 0..SAMPLES {
                            let theta = (i as f64) * std::f64::consts::TAU / (SAMPLES as f64);
                            let (s, c) = theta.sin_cos();
                            let p = cap_c + (e1 * c + e2 * s) * radius_mm;
                            pts_2d.push(DVec2::new(p.x, p.y));
                        }
                    }
                    region_from_convex_hull_2d(&pts_2d).unwrap_or_else(|| {
                        rect_region_2d_local(
                            aabb_wcs.min.x,
                            aabb_wcs.min.y,
                            aabb_wcs.max.x,
                            aabb_wcs.max.y,
                        )
                    })
                } else {
                    rect_region_2d_local(
                        aabb_wcs.min.x,
                        aabb_wcs.min.y,
                        aabb_wcs.max.x,
                        aabb_wcs.max.y,
                    )
                }
            }
        }
    }

    /// Computes the 2D XY stock footprint offset outward (`delta > 0`) or inward (`delta < 0`),
    /// preserving exact rectangle/circle fast paths when axis-aligned.
    pub fn footprint_2d_wcs_offset(&self, delta: f64) -> RegionSet2D {
        if self.is_z_aligned_cylinder()
            && let Self::Cylinder {
                center_wcs,
                radius_mm,
                ..
            } = *self
        {
            return RegionSet2D::from_circle(
                DVec2::new(center_wcs.x, center_wcs.y),
                radius_mm + delta,
            );
        }
        if self.is_axis_aligned() {
            let aabb_wcs = self.aabb_wcs();
            return rect_region_2d_local(
                aabb_wcs.min.x - delta,
                aabb_wcs.min.y - delta,
                aabb_wcs.max.x + delta,
                aabb_wcs.max.y + delta,
            );
        }
        let base = self.footprint_2d_wcs();
        if delta > 1e-5 {
            base.dilate_outward(delta)
        } else if delta < -1e-5 {
            base.erode_inward(-delta)
        } else {
            base
        }
    }

    /// Analytic ray intersection `p(t) = ray_origin + t * ray_dir` (`ray_dir` unit) against this
    /// stock geometry in Setup WCS, returning `Some((t_min, t_max))` when hit.
    pub fn ray_intersect_wcs(&self, ray_origin: DVec3, ray_dir: DVec3) -> Option<(f64, f64)> {
        match *self {
            Self::Box {
                local_half_extents_mm,
                frame_wcs,
                ..
            } => {
                let h = local_half_extents_mm;
                if h.x <= 0.0 || h.y <= 0.0 || h.z <= 0.0 {
                    return None;
                }
                let o = frame_wcs.world_to_local_point(ray_origin);
                let d = frame_wcs.world_to_local_dir(ray_dir);
                let mut t_min = f64::NEG_INFINITY;
                let mut t_max = f64::INFINITY;
                for (o_i, d_i, h_i) in [(o.x, d.x, h.x), (o.y, d.y, h.y), (o.z, d.z, h.z)] {
                    if d_i.abs() < 1e-12 {
                        if o_i < -h_i - 1e-9 || o_i > h_i + 1e-9 {
                            return None;
                        }
                    } else {
                        let inv = 1.0 / d_i;
                        let mut t0 = (-h_i - o_i) * inv;
                        let mut t1 = (h_i - o_i) * inv;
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
                Some((t_min, t_max))
            }
            Self::Cylinder {
                center_wcs,
                axis_dir_wcs,
                radius_mm,
                min_axial_mm,
                max_axial_mm,
                ..
            } => {
                let half_len = 0.5 * (max_axial_mm - min_axial_mm).abs();
                if radius_mm <= 0.0 || half_len <= 0.0 {
                    return None;
                }
                let u = axis_dir_wcs.normalize_or_zero();
                if u.length_squared() < 0.5 {
                    return None;
                }
                let m = ray_origin - center_wcs;
                let z0 = m.dot(u);
                let dz = ray_dir.dot(u);
                let (t_ax_min, t_ax_max) = if dz.abs() < 1e-12 {
                    if z0 < -half_len - 1e-9 || z0 > half_len + 1e-9 {
                        return None;
                    }
                    (f64::NEG_INFINITY, f64::INFINITY)
                } else {
                    let inv = 1.0 / dz;
                    let mut t0 = (-half_len - z0) * inv;
                    let mut t1 = (half_len - z0) * inv;
                    if t0 > t1 {
                        std::mem::swap(&mut t0, &mut t1);
                    }
                    (t0, t1)
                };

                let m_perp = m - u * z0;
                let d_perp = ray_dir - u * dz;
                let a = d_perp.length_squared();
                let b = m_perp.dot(d_perp);
                let c = m_perp.length_squared() - radius_mm * radius_mm;
                let (t_rad_min, t_rad_max) = if a < 1e-18 {
                    if c > 1e-9 {
                        return None;
                    }
                    (f64::NEG_INFINITY, f64::INFINITY)
                } else {
                    let disc = b * b - a * c;
                    if disc < 0.0 {
                        return None;
                    }
                    let sq = disc.sqrt();
                    ((-b - sq) / a, (-b + sq) / a)
                };

                let t_min = t_ax_min.max(t_rad_min);
                let t_max = t_ax_max.min(t_rad_max);
                if t_min <= t_max + 1e-9 {
                    Some((t_min, t_max))
                } else {
                    None
                }
            }
        }
    }
}

/// Computes the exact tight axis-aligned bounding box of `target_bodies` (or all bodies if empty)
/// projected along the orthonormal axes of `rot_frame` (`origin == ZERO`).
///
/// Combines analytic `CircleArc` axis-extrema with exact `f64` B-Rep triangle/edge vertices so
/// rotated/tilted solids never suffer loose world-AABB overestimation!
pub fn compute_tight_oriented_model_aabb(
    doc: &CadDocument,
    target_bodies: &[BodyId],
    rot_frame: &RigidFrame3,
) -> Result<Aabb3, CamError> {
    if !doc.has_3d_geometry() {
        return Err(CamError::EmptyCadDocument);
    }

    let include_body = |bid: BodyId| target_bodies.is_empty() || target_bodies.contains(&bid);
    let mut aabb = Aabb3::EMPTY;

    // 1. Exact `f64` triangle mesh vertices belonging to target B-Rep bodies
    for tri in &doc.render_mesh.pick_triangles {
        if let Some(face) = doc.face(tri.face_id)
            && include_body(face.body_id)
        {
            aabb.extend_point(rot_frame.world_to_local_point(tri.v0_mm));
            aabb.extend_point(rot_frame.world_to_local_point(tri.v1_mm));
            aabb.extend_point(rot_frame.world_to_local_point(tri.v2_mm));
        }
    }

    // 1b. Exact `f64` vertices from imported triangle mesh bodies (`STL` / `OBJ` / `3MF`)
    for mesh in &doc.meshes {
        if include_body(mesh.id) {
            for &v in &mesh.vertices_mm {
                aabb.extend_point(rot_frame.world_to_local_point(v));
            }
        }
    }

    // 2. Exact analytic full-circle extrema along each WCS axis `(X_wcs, Y_wcs, Z_wcs)`
    for edge in &doc.edges {
        if !include_body(edge.body_id) {
            continue;
        }
        match edge.curve {
            CurveKind::Line { start_mm, end_mm } => {
                aabb.extend_point(rot_frame.world_to_local_point(start_mm));
                aabb.extend_point(rot_frame.world_to_local_point(end_mm));
            }
            CurveKind::CircleArc {
                center_mm,
                normal,
                radius_mm,
                is_full_circle: true,
                ..
            } => {
                let c_loc = rot_frame.world_to_local_point(center_mm);
                let n_loc = rot_frame.world_to_local_dir(normal.normalize_or_zero());
                // Along axis i, a circle of radius R with unit normal n spans c_i ± R * sqrt(1 - n_i^2)
                let dx = radius_mm * (1.0 - n_loc.x * n_loc.x).max(0.0).sqrt();
                let dy = radius_mm * (1.0 - n_loc.y * n_loc.y).max(0.0).sqrt();
                let dz = radius_mm * (1.0 - n_loc.z * n_loc.z).max(0.0).sqrt();
                aabb.extend_point(c_loc - DVec3::new(dx, dy, dz));
                aabb.extend_point(c_loc + DVec3::new(dx, dy, dz));
            }
            _ => {}
        }
    }

    if !aabb.is_valid() {
        return Err(CamError::EmptyCadDocument);
    }
    Ok(aabb)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{Setup, WcsOriginMode, WorkOffsetSlot};
    use chip_math::{DisplayUnit, approx_eq};

    #[test]
    fn m130_stock_transform_tilt_validation_and_axis_angle_oracles() {
        assert!(StockTransform::IDENTITY.is_identity());
        assert!(!StockTransform::IDENTITY.has_rotation());
        assert!(!StockTransform::IDENTITY.has_xy_tilt());

        // Pure Z rotation does NOT tilt out of XY plane
        let yaw30 = StockTransform::with_euler_deg([0.0, 0.0, 30.0], [5.0, -3.0, 0.0]);
        assert!(!yaw30.is_identity());
        assert!(yaw30.has_rotation());
        assert!(!yaw30.has_xy_tilt());

        // 180-deg flip around X keeps Z vertical (|R*Z · Z| == 1)
        let flip_x = StockTransform::with_euler_deg([180.0, 0.0, 0.0], [0.0; 3]);
        assert!(!flip_x.has_xy_tilt());

        // Non-trivial X/Y tilt promotes to volumetric Tri-Dexel
        let tilt_xy = StockTransform::with_euler_deg([15.0, 10.0, 25.0], [0.0; 3]);
        assert!(tilt_xy.has_xy_tilt());

        // Axis-angle diagonal rotation composes accurately and detects XY tilt
        let diag = StockTransform::IDENTITY
            .rotated_axis_angle_deg(DVec3::new(1.0, 1.0, 0.0), 20.0)
            .unwrap();
        assert!(diag.has_xy_tilt());
        let r_expected =
            DMat3::from_axis_angle(DVec3::new(1.0, 1.0, 0.0).normalize(), 20.0_f64.to_radians());
        let r_actual = diag.rotation_matrix();
        for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
            assert!((r_actual * axis).distance(r_expected * axis) < 1e-9);
        }

        // Validation rejects NaN/Inf and zero-length axis
        assert!(
            StockTransform::with_euler_deg([f64::NAN, 0.0, 0.0], [0.0; 3])
                .validate()
                .is_err()
        );
        assert!(
            StockTransform::IDENTITY
                .rotated_axis_angle_deg(DVec3::ZERO, 15.0)
                .is_err()
        );

        // Axis alignment helper maps local X to +Y cleanly
        let aligned = StockTransform::IDENTITY
            .from_axis_alignment(DVec3::X, DVec3::Y)
            .unwrap();
        assert!((aligned.rotation_matrix() * DVec3::X).distance(DVec3::Y) < 1e-9);
    }

    #[test]
    fn m130_oriented_stock_aabb_corners_and_2d_footprints_are_exact() {
        // 80 x 40 x 20 mm box centered at origin
        let base_box = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
            DVec3::new(-40.0, -20.0, -10.0),
            DVec3::new(40.0, 20.0, 10.0),
        ));
        assert!(base_box.is_axis_aligned());
        assert_eq!(
            base_box.apply_stock_transform(StockTransform::IDENTITY),
            base_box
        );

        // Rotate 30 deg around Z and translate by (5, -3, 2)
        let xf = StockTransform::with_euler_deg([0.0, 0.0, 30.0], [5.0, -3.0, 2.0]);
        let rot_box = base_box.apply_stock_transform(xf);
        assert!(!rot_box.is_axis_aligned());

        let (s, c) = 30.0_f64.to_radians().sin_cos();
        let expected_w = 80.0 * c + 40.0 * s;
        let expected_h = 80.0 * s + 40.0 * c;
        let sz = rot_box.aabb_wcs().size();
        assert!(approx_eq(sz.x, expected_w, 1e-6));
        assert!(approx_eq(sz.y, expected_h, 1e-6));
        assert!(approx_eq(sz.z, 20.0, 1e-6));
        assert!(
            rot_box
                .aabb_wcs()
                .center()
                .distance(DVec3::new(5.0, -3.0, 2.0))
                < 1e-6
        );

        // 2D XY convex hull footprint has exact area 80 * 40 = 3200 mm^2 (much tighter than AABB!)
        let fp = rot_box.footprint_2d_wcs();
        assert!(
            (fp.total_area_mm2() - 3200.0).abs() < 1e-3,
            "rotated box footprint area should be 3200 mm^2, got {}",
            fp.total_area_mm2()
        );
        assert!(fp.total_area_mm2() < expected_w * expected_h - 500.0);

        // Tilted cylinder analytic AABB matches exact formula extent_i = h*|u_i| + r*sqrt(1 - u_i^2)
        let base_cyl = ResolvedStockGeometry::axis_aligned_cylinder(
            StockAxis::Z,
            DVec3::ZERO,
            15.0,
            -30.0,
            30.0,
        );
        let cyl_xf = StockTransform::with_euler_deg([25.0, 15.0, 0.0], [4.0, -2.0, 1.0]);
        let tilted_cyl = base_cyl.apply_stock_transform(cyl_xf);
        assert!(!tilted_cyl.is_axis_aligned());
        let u = (cyl_xf.rotation_matrix() * DVec3::Z).normalize();
        let exp_ext = DVec3::new(
            30.0 * u.x.abs() + 15.0 * (1.0 - u.x * u.x).max(0.0).sqrt(),
            30.0 * u.y.abs() + 15.0 * (1.0 - u.y * u.y).max(0.0).sqrt(),
            30.0 * u.z.abs() + 15.0 * (1.0 - u.z * u.z).max(0.0).sqrt(),
        );
        assert!(
            (0.5 * tilted_cyl.aabb_wcs().size()).distance(exp_ext) < 1e-6,
            "tilted cylinder AABB mismatch"
        );
        let cyl_fp = tilted_cyl.footprint_2d_wcs();
        assert!(cyl_fp.total_area_mm2() > std::f64::consts::PI * 15.0 * 15.0);
    }

    #[test]
    fn m130_setup_resolve_and_requires_volumetric_sim_honor_stock_transform() {
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: crate::BoxAnchor27::TOP_CENTER,
        };
        assert!(!setup.requires_volumetric_sim(&[]));

        // Pure Z rotation does not require Tri-Dexel promotion
        setup.stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 45.0], [5.0, -3.0, 0.0]);
        assert!(!setup.requires_volumetric_sim(&[]));

        let doc = CadDocument::empty();
        let resolved = setup
            .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
            .unwrap();
        assert!(!resolved.stock.is_axis_aligned());
        let expected_diag = (80.0 + 40.0) * std::f64::consts::FRAC_1_SQRT_2;
        assert!(approx_eq(
            resolved.stock.aabb_wcs().size().x,
            expected_diag,
            1e-5
        ));
        assert!(approx_eq(
            resolved.stock.aabb_wcs().size().y,
            expected_diag,
            1e-5
        ));

        // Tilted stock promotes to Tri-Dexel
        setup.stock_transform = StockTransform::with_euler_deg([15.0, 0.0, 0.0], [0.0; 3]);
        assert!(setup.requires_volumetric_sim(&[]));
    }
}
