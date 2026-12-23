use chip_math::{Aabb3, EvalContext, ParamLength};
use serde::{Deserialize, Serialize};

use crate::stock::{ResolvedStockGeometry, StockAxis};

use super::model::{
    FixtureZRef, ViseClampAxis, WorkholdingValidationIssue, default_true,
    default_z_ref_stock_bottom, default_zero_length, default_zero_xy, is_zero_angle,
    is_zero_param_length, is_zero_xy,
};

// ============================================================================
// 1. Inception Machines Low Profile Vise & Vise Presets (Backlog 4.6)
// ============================================================================

/// Built-in machinist vise catalog presets for [`super::model::FixtureKind::ViseJaws`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisePreset {
    /// Standard 100 mm (4 in) Kurt-style machinist vise (default — preserves legacy behavior).
    #[default]
    #[serde(alias = "custom")]
    Generic,
    /// Inception Machines Low Profile Vise (`210 x 75 x 35 mm` body, `20 mm` jaws, `128 mm` max
    /// jaw opening, reversible serrated / `3.0 mm` smooth step jaws, M6 `75–100 mm` mounting grid).
    InceptionLowProfile,
}

/// Dimensional specification for a built-in [`VisePreset`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisePresetDims {
    pub jaw_width_mm: f64,
    pub jaw_thickness_mm: f64,
    pub jaw_height_mm: f64,
    pub grip_depth_mm: f64,
    pub include_parallels: bool,
    pub include_vise_body: bool,
    pub body_length_mm: f64,
    pub body_height_mm: f64,
    pub max_jaw_opening_mm: f64,
}

impl VisePreset {
    pub const ALL: [Self; 2] = [Self::Generic, Self::InceptionLowProfile];

    #[inline]
    pub const fn is_generic(&self) -> bool {
        matches!(self, Self::Generic)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Generic => "Generic Mill Vise (100 mm / 4 in)",
            Self::InceptionLowProfile => "Inception Machines Low Profile Vise (75 mm / 128 mm cap)",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Generic => "Machinist Vise",
            Self::InceptionLowProfile => "Inception Low Profile Vise",
        }
    }

    /// Supported M6 wasteboard / fixture-plate mounting grid spacing range `(min_mm, max_mm)`.
    pub const fn mounting_grid_range_mm(self) -> Option<(f64, f64)> {
        match self {
            Self::Generic => None,
            Self::InceptionLowProfile => Some((75.0, 100.0)),
        }
    }

    pub const fn default_dims(self) -> VisePresetDims {
        match self {
            Self::Generic => VisePresetDims {
                jaw_width_mm: 100.0,
                jaw_thickness_mm: 18.0,
                jaw_height_mm: 38.0,
                grip_depth_mm: 5.0,
                include_parallels: true,
                include_vise_body: false,
                body_length_mm: 0.0,
                body_height_mm: 0.0,
                max_jaw_opening_mm: 0.0,
            },
            Self::InceptionLowProfile => VisePresetDims {
                jaw_width_mm: 75.0,
                jaw_thickness_mm: 14.0,
                jaw_height_mm: 20.0,
                grip_depth_mm: 6.0,
                include_parallels: false,
                include_vise_body: true,
                body_length_mm: 210.0,
                body_height_mm: 35.0,
                max_jaw_opening_mm: 128.0,
            },
        }
    }
}

/// Reversible jaw orientation on the Inception Machines Low Profile Vise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InceptionJawMode {
    /// Flush vertical serrated gripping face (`step_shelf = 0 mm`, default `grip_depth = 6.0 mm`).
    #[default]
    Serrated,
    /// Reversed smooth jaw face with built-in `3.0 mm` step shelf (`step_shelf = 3.0 x 3.0 mm`,
    /// default `grip_depth = 3.0 mm`).
    #[serde(alias = "reversible_step_3mm")]
    StepSmooth3mm,
}

impl InceptionJawMode {
    pub const ALL: [Self; 2] = [Self::Serrated, Self::StepSmooth3mm];

    #[inline]
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Serrated)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Serrated => "Serrated Flush Jaws (6 mm grip)",
            Self::StepSmooth3mm => "Smooth 3 mm Step Jaws (Reversible)",
        }
    }

    /// Returns `(step_shelf_depth_mm, step_shelf_height_mm, default_grip_depth_mm)`.
    pub const fn default_step_and_grip_mm(self) -> (f64, f64, f64) {
        match self {
            Self::Serrated => (0.0, 0.0, 6.0),
            Self::StepSmooth3mm => (3.0, 3.0, 3.0),
        }
    }
}

// ============================================================================
// 2. Parametric V-Block Workholding Fixtures (Backlog 4.5)
// ============================================================================

/// Setup WCS axis along which a V-block's V-groove channel runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VBlockAxis {
    /// V-groove runs along WCS X (V cross-section lies in YZ plane).
    #[default]
    X,
    /// V-groove runs along WCS Y (V cross-section lies in XZ plane).
    Y,
}

impl VBlockAxis {
    pub const ALL: [Self; 2] = [Self::X, Self::Y];

    pub const fn label(self) -> &'static str {
        match self {
            Self::X => "X-Axis (Groove along X)",
            Self::Y => "Y-Axis (Groove along Y)",
        }
    }

    pub const fn to_stock_axis(self) -> StockAxis {
        match self {
            Self::X => StockAxis::X,
            Self::Y => StockAxis::Y,
        }
    }
}

/// Cross-sectional stock profile seated inside a [`VBlockSpec`] V-cradle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VBlockStockProfile {
    /// Cylindrical round bar stock seated tangent to both V-walls (`h_c = R / sin(theta / 2)`).
    #[default]
    RoundBar,
    /// Square bar stock seated 45 degrees on-diamond with its lower corner in the V-groove.
    SquareOnDiamond,
}

impl VBlockStockProfile {
    pub const ALL: [Self; 2] = [Self::RoundBar, Self::SquareOnDiamond];

    pub const fn label(self) -> &'static str {
        match self {
            Self::RoundBar => "Round Bar (Tangent V-Cradle)",
            Self::SquareOnDiamond => "Square Bar (45 deg Diamond)",
        }
    }
}

/// Vertical seating mode for [`VBlockSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VBlockSeatMode {
    /// Automatically computes V-vertex Z so stock seats accurately in the V-cradle.
    #[default]
    AutoSeatStock,
    /// Explicitly places the V-block top flat shoulders at `z_ref + z_offset`.
    ExplicitZ,
}

impl VBlockSeatMode {
    pub const ALL: [Self; 2] = [Self::AutoSeatStock, Self::ExplicitZ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::AutoSeatStock => "Auto-Seat Stock in V-Cradle",
            Self::ExplicitZ => "Explicit Top Z Datum",
        }
    }
}

/// Resolved analytic seating readout for a [`VBlockSpec`] against a setup's stock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VBlockSeatingSummary {
    /// WCS Z of the bottom vertex (apex) of the V-groove (`mm`).
    pub v_vertex_z_wcs_mm: f64,
    /// WCS Z of the top flat shoulders of the V-block (`mm`).
    pub block_top_z_wcs_mm: f64,
    /// WCS Z of the bottom base of the V-block (`mm`).
    pub block_bottom_z_wcs_mm: f64,
    /// Half-width of the V-groove opening at the top shoulders (`mm`).
    pub v_mouth_half_width_mm: f64,
    /// Vertical distance from the V-vertex to the stock center (`mm`).
    pub stock_center_above_vertex_mm: f64,
    /// `true` when the stock contacts the sloped V-walls cleanly below the top mouth lips.
    pub contacts_v_walls: bool,
}

fn default_vblock_angle_deg() -> f64 {
    90.0
}

fn default_one_u32() -> u32 {
    1
}

fn is_one_u32(v: &u32) -> bool {
    *v == 1
}

fn default_vblock_bridge_width() -> ParamLength {
    ParamLength::from_mm(18.0)
}

fn default_vblock_bridge_thickness() -> ParamLength {
    ParamLength::from_mm(10.0)
}

fn default_vblock_clamp_clearance() -> ParamLength {
    ParamLength::from_mm(8.0)
}

fn default_vblock_clamp_screw_dia() -> ParamLength {
    ParamLength::from_mm(10.0)
}

fn default_vblock_clamp_screw_height() -> ParamLength {
    ParamLength::from_mm(14.0)
}

/// Parametric specification for a precision V-block fixture (`FixtureKind::VBlock`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VBlockSpec {
    #[serde(default)]
    pub axis: VBlockAxis,
    /// Included V-groove angle in degrees (default `90.0 deg`; validated in `[30.0, 150.0]`).
    #[serde(default = "default_vblock_angle_deg")]
    pub v_angle_deg: f64,
    /// Overall V-block width transverse to the V-groove (`mm`, default `50.0 mm`).
    pub block_width: ParamLength,
    /// Individual V-block length along the V-groove (`mm`, default `60.0 mm`).
    pub block_length: ParamLength,
    /// Overall V-block height from base to top flat shoulders (`mm`, default `40.0 mm`).
    pub block_height: ParamLength,
    /// Vertical depth of the V-groove measured downward from top shoulders (`mm`, default `18.0 mm`).
    pub groove_depth: ParamLength,
    /// Number of matched V-blocks along `axis` (`1` single block or `2` matched pair).
    #[serde(default = "default_one_u32", skip_serializing_if = "is_one_u32")]
    pub pair_count: u32,
    /// Center-to-center spacing along `axis` when `pair_count == 2` (`0` = auto-span stock ends).
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub pair_spacing: ParamLength,
    #[serde(default)]
    pub stock_profile: VBlockStockProfile,
    #[serde(default)]
    pub seat_mode: VBlockSeatMode,
    /// XY offset of the V-block center relative to stock XY center (`mm`).
    #[serde(default = "default_zero_xy", skip_serializing_if = "is_zero_xy")]
    pub center_offset_xy: [ParamLength; 2],
    #[serde(default = "default_z_ref_stock_bottom")]
    pub z_ref: FixtureZRef,
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub z_offset: ParamLength,
    /// Include an overhead yoke/bridge strap clamp with vertical clamping screw tower.
    #[serde(default)]
    pub include_bridge_clamp: bool,
    #[serde(default = "default_vblock_bridge_width")]
    pub bridge_width: ParamLength,
    #[serde(default = "default_vblock_bridge_thickness")]
    pub bridge_thickness: ParamLength,
    #[serde(default = "default_vblock_clamp_clearance")]
    pub clamp_clearance_above_stock: ParamLength,
    #[serde(default = "default_vblock_clamp_screw_dia")]
    pub clamp_screw_diameter: ParamLength,
    #[serde(default = "default_vblock_clamp_screw_height")]
    pub clamp_screw_height: ParamLength,
}

impl Default for VBlockSpec {
    fn default() -> Self {
        Self {
            axis: VBlockAxis::X,
            v_angle_deg: default_vblock_angle_deg(),
            block_width: ParamLength::from_mm(50.0),
            block_length: ParamLength::from_mm(60.0),
            block_height: ParamLength::from_mm(40.0),
            groove_depth: ParamLength::from_mm(18.0),
            pair_count: 1,
            pair_spacing: default_zero_length(),
            stock_profile: VBlockStockProfile::RoundBar,
            seat_mode: VBlockSeatMode::AutoSeatStock,
            center_offset_xy: default_zero_xy(),
            z_ref: FixtureZRef::StockBottom,
            z_offset: default_zero_length(),
            include_bridge_clamp: false,
            bridge_width: default_vblock_bridge_width(),
            bridge_thickness: default_vblock_bridge_thickness(),
            clamp_clearance_above_stock: default_vblock_clamp_clearance(),
            clamp_screw_diameter: default_vblock_clamp_screw_dia(),
            clamp_screw_height: default_vblock_clamp_screw_height(),
        }
    }
}

impl VBlockSpec {
    /// Computes the exact analytic seating height of `stock` in this V-block cradle.
    pub fn resolve_seating(&self, stock: &ResolvedStockGeometry) -> VBlockSeatingSummary {
        let stock_aabb = stock.aabb_wcs();
        let stock_size = if stock_aabb.is_valid() {
            stock_aabb.size()
        } else {
            chip_math::DVec3::new(60.0, 25.0, 25.0)
        };
        let alpha = 0.5 * self.v_angle_deg.clamp(30.0, 150.0).to_radians();
        let sin_a = alpha.sin().max(1e-6);
        let cos_a = alpha.cos();
        let tan_a = alpha.tan().max(1e-6);

        let groove_d = self.groove_depth.value_mm.max(0.0);
        let block_h = self.block_height.value_mm.max(0.0);
        let z_off = self.z_offset.value_mm;
        let v_mouth = groove_d * tan_a;

        match self.seat_mode {
            VBlockSeatMode::ExplicitZ => {
                let block_top = self.z_ref.resolve_z_wcs(&stock_aabb) + z_off;
                let v_vertex = block_top - groove_d;
                let block_bot = block_top - block_h;
                let stock_center_z = if stock_aabb.is_valid() {
                    stock_aabb.center().z
                } else {
                    block_top
                };
                VBlockSeatingSummary {
                    v_vertex_z_wcs_mm: v_vertex,
                    block_top_z_wcs_mm: block_top,
                    block_bottom_z_wcs_mm: block_bot,
                    v_mouth_half_width_mm: v_mouth,
                    stock_center_above_vertex_mm: stock_center_z - v_vertex,
                    contacts_v_walls: true,
                }
            }
            VBlockSeatMode::AutoSeatStock => match self.stock_profile {
                VBlockStockProfile::RoundBar => {
                    let (radius, z_center) = match *stock {
                        ResolvedStockGeometry::Cylinder {
                            axis,
                            center_wcs,
                            radius_mm,
                            ..
                        } if axis == self.axis.to_stock_axis() => {
                            (radius_mm.max(0.5), center_wcs.z)
                        }
                        _ => {
                            let transverse = match self.axis {
                                VBlockAxis::X => stock_size.y,
                                VBlockAxis::Y => stock_size.x,
                            };
                            let r = (0.5 * transverse).max(0.5);
                            let zc = if stock_aabb.is_valid() {
                                stock_aabb.min.z + r
                            } else {
                                0.0
                            };
                            (r, zc)
                        }
                    };
                    let v_contact = radius * cos_a;
                    let (v_vertex, contacts_v_walls) = if v_contact <= v_mouth + 1e-6 {
                        let h_c = radius / sin_a;
                        (z_center - h_c + z_off, true)
                    } else {
                        let dz_lip = (radius * radius - v_mouth * v_mouth).max(0.0).sqrt();
                        let block_top = z_center - dz_lip + z_off;
                        (block_top - groove_d, false)
                    };
                    let block_top = v_vertex + groove_d;
                    let block_bot = block_top - block_h;
                    VBlockSeatingSummary {
                        v_vertex_z_wcs_mm: v_vertex,
                        block_top_z_wcs_mm: block_top,
                        block_bottom_z_wcs_mm: block_bot,
                        v_mouth_half_width_mm: v_mouth,
                        stock_center_above_vertex_mm: z_center - v_vertex,
                        contacts_v_walls,
                    }
                }
                VBlockStockProfile::SquareOnDiamond => {
                    let transverse_half = 0.5
                        * match self.axis {
                            VBlockAxis::X => stock_size.y,
                            VBlockAxis::Y => stock_size.x,
                        };
                    let z_stock_bot = if stock_aabb.is_valid() {
                        stock_aabb.min.z
                    } else {
                        0.0
                    };
                    let v_vertex = if alpha >= std::f64::consts::FRAC_PI_4 - 1e-9 {
                        z_stock_bot + z_off
                    } else {
                        z_stock_bot + transverse_half - transverse_half / tan_a + z_off
                    };
                    let block_top = v_vertex + groove_d;
                    let block_bot = block_top - block_h;
                    let stock_center_z = if stock_aabb.is_valid() {
                        stock_aabb.center().z
                    } else {
                        v_vertex + transverse_half
                    };
                    let contacts_v_walls = transverse_half <= v_mouth + 1e-6;
                    VBlockSeatingSummary {
                        v_vertex_z_wcs_mm: v_vertex,
                        block_top_z_wcs_mm: block_top,
                        block_bottom_z_wcs_mm: block_bot,
                        v_mouth_half_width_mm: v_mouth,
                        stock_center_above_vertex_mm: stock_center_z - v_vertex,
                        contacts_v_walls,
                    }
                }
            },
        }
    }

    /// Validates V-block dimensional and cradle-angle constraints shared by project validation and
    /// 3D mesh generation.
    pub fn validate_params(&self) -> Vec<WorkholdingValidationIssue> {
        let mut issues = Vec::new();
        if !self.v_angle_deg.is_finite() || !(30.0..=150.0).contains(&self.v_angle_deg) {
            issues.push(WorkholdingValidationIssue::error(
                format!(
                    "V-block v_angle_deg ({:.2} deg) must lie within [30.0, 150.0] degrees.",
                    self.v_angle_deg
                ),
                true,
            ));
        }
        let bw = self.block_width.value_mm;
        let bl = self.block_length.value_mm;
        let bh = self.block_height.value_mm;
        let gd = self.groove_depth.value_mm;
        if !bw.is_finite()
            || bw <= 1e-6
            || !bl.is_finite()
            || bl <= 1e-6
            || !bh.is_finite()
            || bh <= 1e-6
            || !gd.is_finite()
            || gd <= 1e-6
        {
            issues.push(WorkholdingValidationIssue::error(
                "V-block dimensions (block_width, block_length, block_height, groove_depth) must be finite and > 0.",
                true,
            ));
        } else {
            if gd >= bh - 1.0 {
                issues.push(WorkholdingValidationIssue::error(
                    format!(
                        "V-block groove_depth ({gd:.2} mm) must be strictly less than block_height - 1.0 mm ({:.2} mm).",
                        bh - 1.0
                    ),
                    true,
                ));
            }
            if self.v_angle_deg.is_finite() && (30.0..=150.0).contains(&self.v_angle_deg) {
                let mouth = 2.0 * gd * (0.5 * self.v_angle_deg.to_radians()).tan();
                if mouth >= bw - 0.5 {
                    issues.push(WorkholdingValidationIssue::error(
                        format!(
                            "V-block V-groove mouth width ({mouth:.2} mm) exceeds usable block_width ({bw:.2} mm)."
                        ),
                        true,
                    ));
                }
            }
        }
        if self.pair_count == 0 || self.pair_count > 2 {
            issues.push(WorkholdingValidationIssue::error(
                format!("V-block pair_count ({}) must be 1 or 2.", self.pair_count),
                true,
            ));
        } else if self.pair_count == 2
            && self.pair_spacing.value_mm > 1e-4
            && self.pair_spacing.value_mm < bl - 1e-4
        {
            issues.push(WorkholdingValidationIssue::warning(format!(
                "V-block pair_spacing ({:.2} mm) is smaller than block_length ({bl:.2} mm); twin V-blocks overlap.",
                self.pair_spacing.value_mm
            )));
        }
        issues
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        let _ = self.block_width.reevaluate(ctx);
        let _ = self.block_length.reevaluate(ctx);
        let _ = self.block_height.reevaluate(ctx);
        let _ = self.groove_depth.reevaluate(ctx);
        let _ = self.pair_spacing.reevaluate(ctx);
        for v in &mut self.center_offset_xy {
            let _ = v.reevaluate(ctx);
        }
        let _ = self.z_offset.reevaluate(ctx);
        let _ = self.bridge_width.reevaluate(ctx);
        let _ = self.bridge_thickness.reevaluate(ctx);
        let _ = self.clamp_clearance_above_stock.reevaluate(ctx);
        let _ = self.clamp_screw_diameter.reevaluate(ctx);
        let _ = self.clamp_screw_height.reevaluate(ctx);
    }
}

// ============================================================================
// 3. Machinist Parallels Pair (Backlog 4.7)
// ============================================================================

/// Standard matched machinist parallels catalog presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParallelsPreset {
    /// Imperial thin parallels: `1/8" x 1" x 6"` (`3.175 x 25.4 x 152.4 mm`).
    ThinEighthInch,
    /// Metric thin parallels: `3.0 x 24.0 x 150.0 mm`.
    #[default]
    Thin3mm,
    /// Imperial heavy parallels: `1/4" x 1" x 6"` (`6.35 x 25.4 x 152.4 mm`).
    HeavyQuarterInch,
    /// Metric heavy parallels: `6.0 x 24.0 x 150.0 mm`.
    #[serde(alias = "metric_6mm")]
    Heavy6mm,
    /// Custom parallel bar dimensions.
    Custom,
}

impl ParallelsPreset {
    pub const ALL: [Self; 5] = [
        Self::ThinEighthInch,
        Self::Thin3mm,
        Self::HeavyQuarterInch,
        Self::Heavy6mm,
        Self::Custom,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::ThinEighthInch => "1/8\" Thin Parallels (3.175 x 25.4 x 152.4 mm)",
            Self::Thin3mm => "3 mm Thin Parallels (3 x 24 x 150 mm)",
            Self::HeavyQuarterInch => "1/4\" Heavy Parallels (6.35 x 25.4 x 152.4 mm)",
            Self::Heavy6mm => "6 mm Heavy Parallels (6 x 24 x 150 mm)",
            Self::Custom => "Custom Parallels Pair",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::ThinEighthInch => "1/8\" Parallels Pair",
            Self::Thin3mm => "3mm Parallels Pair",
            Self::HeavyQuarterInch => "1/4\" Parallels Pair",
            Self::Heavy6mm => "6mm Parallels Pair",
            Self::Custom => "Machinist Parallels",
        }
    }

    /// Returns `(thickness_width_mm, height_mm, length_mm)`.
    pub const fn default_dims_mm(self) -> (f64, f64, f64) {
        match self {
            Self::ThinEighthInch | Self::Custom => (3.175, 25.4, 152.4),
            Self::Thin3mm => (3.0, 24.0, 150.0),
            Self::HeavyQuarterInch => (6.35, 25.4, 152.4),
            Self::Heavy6mm => (6.0, 24.0, 150.0),
        }
    }
}

/// Elevation and open through-cut channel summary for a [`ParallelsSpec`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParallelsElevationSummary {
    /// WCS Z of the top supporting face of the parallels (`mm`).
    pub stock_bottom_z_wcs_mm: f64,
    /// WCS Z of the table / vise bed beneath the parallels (`mm`).
    pub bed_z_wcs_mm: f64,
    /// Outer-to-outer span across the clamping axis (`mm`).
    pub outer_span_mm: f64,
    /// Open inner through-cut channel width between the two parallel bars (`mm`).
    pub clear_channel_width_mm: f64,
    /// Vertical clearance beneath the stock bottom down to the table/vise bed (`mm`).
    pub through_cut_clearance_mm: f64,
}

/// Parametric specification for matched twin machinist parallels (`FixtureKind::ParallelsPair`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParallelsSpec {
    #[serde(default)]
    pub preset: ParallelsPreset,
    /// Clamping axis across which the two parallel bars are spaced (`Y` = bars run along X).
    #[serde(default)]
    pub clamp_axis: ViseClampAxis,
    /// Thickness of each parallel bar across `clamp_axis` (`mm`).
    pub parallel_width: ParamLength,
    /// Vertical elevation height of each parallel bar (`mm`).
    pub parallel_height: ParamLength,
    /// Length of each parallel bar along the non-clamping axis (`mm`).
    pub parallel_length: ParamLength,
    /// When `true` (default), outer bar faces align flush with the stock clamping edges.
    #[serde(default = "default_true")]
    pub auto_space_to_stock: bool,
    /// Explicit outer-to-outer span across `clamp_axis` used when `!auto_space_to_stock`.
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub explicit_spacing: ParamLength,
    #[serde(default = "default_z_ref_stock_bottom")]
    pub z_top_ref: FixtureZRef,
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub z_offset: ParamLength,
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub center_offset_along_bar: ParamLength,
}

impl Default for ParallelsSpec {
    fn default() -> Self {
        Self::from_preset(ParallelsPreset::Thin3mm)
    }
}

impl ParallelsSpec {
    pub fn from_preset(preset: ParallelsPreset) -> Self {
        let (w, h, l) = preset.default_dims_mm();
        Self {
            preset,
            clamp_axis: ViseClampAxis::Y,
            parallel_width: ParamLength::from_mm(w),
            parallel_height: ParamLength::from_mm(h),
            parallel_length: ParamLength::from_mm(l),
            auto_space_to_stock: true,
            explicit_spacing: default_zero_length(),
            z_top_ref: FixtureZRef::StockBottom,
            z_offset: default_zero_length(),
            center_offset_along_bar: default_zero_length(),
        }
    }

    pub fn apply_preset(&mut self, preset: ParallelsPreset) {
        let (w, h, l) = preset.default_dims_mm();
        self.preset = preset;
        if preset != ParallelsPreset::Custom {
            self.parallel_width = ParamLength::from_mm(w);
            self.parallel_height = ParamLength::from_mm(h);
            self.parallel_length = ParamLength::from_mm(l);
        }
    }

    /// Resolves stock Z-elevation, bed Z, and central through-cut channel width against `stock`.
    pub fn resolved_elevation_summary(
        &self,
        stock: &ResolvedStockGeometry,
    ) -> ParallelsElevationSummary {
        let stock_aabb = stock.aabb_wcs();
        self.resolved_elevation_summary_for_aabb(stock_aabb.is_valid().then_some(&stock_aabb))
    }

    /// Resolves stock Z-elevation, bed Z, and central through-cut channel width against an
    /// optional evaluated stock [`Aabb3`].
    pub fn resolved_elevation_summary_for_aabb(
        &self,
        stock_aabb: Option<&Aabb3>,
    ) -> ParallelsElevationSummary {
        let aabb = stock_aabb.copied().unwrap_or(Aabb3::EMPTY);
        let z_top = self.z_top_ref.resolve_z_wcs(&aabb) + self.z_offset.value_mm;
        let h = self.parallel_height.value_mm.max(0.0);
        let w = self.parallel_width.value_mm.max(0.0);
        let outer_span = if self.auto_space_to_stock && aabb.is_valid() {
            match self.clamp_axis {
                ViseClampAxis::Y => (aabb.max.y - aabb.min.y).max(0.0),
                ViseClampAxis::X => (aabb.max.x - aabb.min.x).max(0.0),
            }
        } else {
            self.explicit_spacing.value_mm.max(0.0)
        };
        ParallelsElevationSummary {
            stock_bottom_z_wcs_mm: z_top,
            bed_z_wcs_mm: z_top - h,
            outer_span_mm: outer_span,
            clear_channel_width_mm: outer_span - 2.0 * w,
            through_cut_clearance_mm: h,
        }
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        let _ = self.parallel_width.reevaluate(ctx);
        let _ = self.parallel_height.reevaluate(ctx);
        let _ = self.parallel_length.reevaluate(ctx);
        let _ = self.explicit_spacing.reevaluate(ctx);
        let _ = self.z_offset.reevaluate(ctx);
        let _ = self.center_offset_along_bar.reevaluate(ctx);
    }
}

// ============================================================================
// 4. 1-2-3 Setup Blocks (Backlog 4.7)
// ============================================================================

/// Dimensional standard for precision ground 1-2-3 setup blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Block123Standard {
    /// Imperial `1" x 2" x 3"` (`25.4 x 50.8 x 76.2 mm`).
    #[default]
    Imperial123,
    /// Metric `25 x 50 x 75 mm`.
    Metric255075,
}

impl Block123Standard {
    pub const ALL: [Self; 2] = [Self::Imperial123, Self::Metric255075];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Imperial123 => "Imperial 1-2-3 (25.4 x 50.8 x 76.2 mm)",
            Self::Metric255075 => "Metric 25-50-75 (25 x 50 x 75 mm)",
        }
    }

    /// Returns `(d1, d2, d3)` canonical edge lengths in `mm`.
    pub const fn base_dims_mm(self) -> (f64, f64, f64) {
        match self {
            Self::Imperial123 => (25.4, 50.8, 76.2),
            Self::Metric255075 => (25.0, 50.0, 75.0),
        }
    }
}

/// Orthogonal face-up orientation of a 1-2-3 setup block determining its vertical Z height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Block123Orientation {
    /// Laying flat (`1"` / `25 mm` tall): `[76.2, 50.8, 25.4]` mm (`[75, 50, 25]` mm).
    #[default]
    Flat1Up,
    /// Standing on edge (`2"` / `50 mm` tall): `[76.2, 25.4, 50.8]` mm (`[75, 25, 50]` mm).
    #[serde(alias = "edge2_up")]
    OnEdge2Up,
    /// Standing upright (`3"` / `75 mm` tall): `[50.8, 25.4, 76.2]` mm (`[50, 25, 75]` mm).
    #[serde(alias = "upright3_up")]
    Standing3Up,
}

impl Block123Orientation {
    pub const ALL: [Self; 3] = [Self::Flat1Up, Self::OnEdge2Up, Self::Standing3Up];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Flat1Up => "Flat — 1\" / 25 mm Up",
            Self::OnEdge2Up => "On Edge — 2\" / 50 mm Up",
            Self::Standing3Up => "Standing — 3\" / 75 mm Up",
        }
    }

    /// Returns `[dim_x_mm, dim_y_mm, dim_z_mm]` in local block coordinates.
    pub const fn dimensions_mm(self, standard: Block123Standard) -> [f64; 3] {
        let (d1, d2, d3) = standard.base_dims_mm();
        match self {
            Self::Flat1Up => [d3, d2, d1],
            Self::OnEdge2Up => [d3, d1, d2],
            Self::Standing3Up => [d2, d1, d3],
        }
    }

    /// Vertical Z height (`mm`) of the setup block in this orientation.
    pub const fn height_mm(self, standard: Block123Standard) -> f64 {
        self.dimensions_mm(standard)[2]
    }
}

/// Shop-floor arrangement role for [`SetupBlock123Spec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Block123Layout {
    /// Single setup block centered at `anchor_xy` with its top face at `z_ref + z_offset`.
    #[default]
    Single,
    /// Two matched setup blocks spaced symmetrically beneath stock as elevated risers.
    RiserPair,
    /// Single setup block resting with its bottom face at `z_ref + z_offset` as a vertical work stop.
    EndStop,
}

impl Block123Layout {
    pub const ALL: [Self; 3] = [Self::Single, Self::RiserPair, Self::EndStop];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Single => "Single Block (Individual)",
            Self::RiserPair => "Matched Riser Pair (Under Stock)",
            Self::EndStop => "Repeatable End Stop (Side of Stock)",
        }
    }
}

fn default_block123_pair_spacing() -> ParamLength {
    ParamLength::from_mm(80.0)
}

/// Parametric specification for 1-2-3 setup block workholding (`FixtureKind::SetupBlock123`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupBlock123Spec {
    #[serde(default)]
    pub standard: Block123Standard,
    #[serde(default)]
    pub orientation: Block123Orientation,
    #[serde(default)]
    pub layout: Block123Layout,
    /// Anchor XY position (`mm` in Setup WCS; relative offset from stock center for `RiserPair`,
    /// or explicit center for `Single` / non-zero `EndStop`).
    #[serde(default = "default_zero_xy", skip_serializing_if = "is_zero_xy")]
    pub anchor_xy: [ParamLength; 2],
    #[serde(default = "default_z_ref_stock_bottom")]
    pub z_ref: FixtureZRef,
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub z_offset: ParamLength,
    /// Yaw rotation in Setup XY plane (`deg`).
    #[serde(default, skip_serializing_if = "is_zero_angle")]
    pub yaw_deg: f64,
    /// Center-to-center spacing (`mm`) between the two blocks along local Y when `layout == RiserPair`.
    #[serde(default = "default_block123_pair_spacing")]
    pub pair_spacing: ParamLength,
}

impl Default for SetupBlock123Spec {
    fn default() -> Self {
        Self {
            standard: Block123Standard::Imperial123,
            orientation: Block123Orientation::Flat1Up,
            layout: Block123Layout::Single,
            anchor_xy: default_zero_xy(),
            z_ref: FixtureZRef::StockBottom,
            z_offset: default_zero_length(),
            yaw_deg: 0.0,
            pair_spacing: default_block123_pair_spacing(),
        }
    }
}

impl SetupBlock123Spec {
    pub const fn block_dimensions_mm(&self) -> [f64; 3] {
        self.orientation.dimensions_mm(self.standard)
    }

    pub const fn height_mm(&self) -> f64 {
        self.orientation.height_mm(self.standard)
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        for v in &mut self.anchor_xy {
            let _ = v.reevaluate(ctx);
        }
        let _ = self.z_offset.reevaluate(ctx);
        let _ = self.pair_spacing.reevaluate(ctx);
    }
}
