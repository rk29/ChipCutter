use chip_bvh::TriMesh3D;
use chip_geom2d::RegionSet2D;
use chip_math::{Aabb3, DVec2, DVec3, EvalContext, ParamLength};
use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

fn default_clearance_margin() -> ParamLength {
    ParamLength::from_mm(1.0)
}

fn default_zero_length() -> ParamLength {
    ParamLength::from_mm(0.0)
}

fn default_zero_xy() -> [ParamLength; 2] {
    [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)]
}

fn default_zero_xyz() -> [ParamLength; 3] {
    [
        ParamLength::from_mm(0.0),
        ParamLength::from_mm(0.0),
        ParamLength::from_mm(0.0),
    ]
}

fn is_zero_param_length(p: &ParamLength) -> bool {
    p.expr.as_deref().is_none_or(|s| s.trim().is_empty()) && p.value_mm.abs() <= 1e-9
}

fn is_zero_xy(v: &[ParamLength; 2]) -> bool {
    v.iter().all(is_zero_param_length)
}

fn is_zero_xyz(v: &[ParamLength; 3]) -> bool {
    v.iter().all(is_zero_param_length)
}

fn is_zero_angles(a: &[f64; 3]) -> bool {
    a.iter().all(|v| v.abs() <= 1e-12)
}

fn is_zero_angle(v: &f64) -> bool {
    v.abs() <= 1e-12
}

fn default_z_ref_stock_top() -> FixtureZRef {
    FixtureZRef::StockTop
}

fn default_z_ref_stock_bottom() -> FixtureZRef {
    FixtureZRef::StockBottom
}

/// Principal Setup WCS axis along which vise jaws clamp the workpiece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViseClampAxis {
    /// Front (`-Y`) and Rear (`+Y`) jaws clamping along WCS Y (standard vertical mill vise).
    #[default]
    Y,
    /// Left (`-X`) and Right (`+X`) jaws clamping along WCS X.
    X,
}

impl ViseClampAxis {
    pub const ALL: [Self; 2] = [Self::Y, Self::X];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Y => "Y-Axis (Front / Rear Jaws)",
            Self::X => "X-Axis (Left / Right Jaws)",
        }
    }
}

/// Which side of the vise carries the stationary fixed jaw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViseFixedSide {
    /// Rear (`+Y`) or Right (`+X`) fixed jaw (standard Kurt-style mill vise).
    #[default]
    Positive,
    /// Front (`-Y`) or Left (`-X`) fixed jaw.
    Negative,
}

impl ViseFixedSide {
    pub const ALL: [Self; 2] = [Self::Positive, Self::Negative];

    pub const fn label(self, axis: ViseClampAxis) -> &'static str {
        match (self, axis) {
            (Self::Positive, ViseClampAxis::Y) => "Rear (+Y) Fixed Jaw",
            (Self::Negative, ViseClampAxis::Y) => "Front (-Y) Fixed Jaw",
            (Self::Positive, ViseClampAxis::X) => "Right (+X) Fixed Jaw",
            (Self::Negative, ViseClampAxis::X) => "Left (-X) Fixed Jaw",
        }
    }
}

/// Setup-relative Z datum used to position toe clamps and spoilboards parametrically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureZRef {
    #[default]
    StockTop,
    StockBottom,
    WcsOrigin,
}

impl FixtureZRef {
    pub const ALL: [Self; 3] = [Self::StockTop, Self::StockBottom, Self::WcsOrigin];

    pub const fn label(self) -> &'static str {
        match self {
            Self::StockTop => "Stock Top",
            Self::StockBottom => "Stock Bottom",
            Self::WcsOrigin => "WCS Origin (Z = 0)",
        }
    }

    #[inline]
    pub fn resolve_z_wcs(self, stock_aabb: &Aabb3) -> f64 {
        match self {
            Self::StockTop => stock_aabb.max.z,
            Self::StockBottom => stock_aabb.min.z,
            Self::WcsOrigin => 0.0,
        }
    }
}

use super::plate_grid::FixturePlateGridHole;

/// Standard modular fixture plate catalog presets (SMW metric, Carvera Air, imperial, micro, and custom).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixturePlatePreset {
    /// SMW metric `20.0 mm` pitch alternating M6 threaded + `Ø6.0 mm` reamed dowel grid (`300 × 200 × 12.7 mm`).
    #[default]
    SmwMetric20mm,
    /// SMW Makera Carvera Air `20.0 mm` pitch staggered-row (`+½ pitch X & Y`) M6 threaded grid (`306 × 222 × 17.8 mm`).
    SmwCarveraAir20mm,
    /// SMW imperial `0.500"` (`12.7 mm`) pitch alternating `1/4-20` threaded + `Ø1/4"` (`6.35 mm`) reamed dowel grid.
    SmwImperialHalfInch,
    /// SMW imperial `1.000"` (`25.4 mm`) pitch alternating `1/4-20` / `3/8-16` threaded + `Ø1/4"` (`6.35 mm`) reamed dowel grid.
    SmwImperialOneInch,
    /// SMW micro `10.0 mm` pitch alternating M4 threaded + `Ø3.0 mm` reamed dowel grid (`150 × 100 × 10.0 mm`).
    SmwMicro10mm,
    /// User-specified grid pitch, hole pattern, hole diameters, and plate dimensions.
    Custom,
}

impl FixturePlatePreset {
    pub const ALL: [Self; 6] = [
        Self::SmwMetric20mm,
        Self::SmwCarveraAir20mm,
        Self::SmwImperialHalfInch,
        Self::SmwImperialOneInch,
        Self::SmwMicro10mm,
        Self::Custom,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SmwMetric20mm => "SMW Metric 20 mm (M6 / Ø6 Dowel)",
            Self::SmwCarveraAir20mm => "SMW Carvera Air 20 mm (Staggered M6)",
            Self::SmwImperialHalfInch => "SMW Imperial 1/2\" (1/4-20 / Ø1/4\" Dowel)",
            Self::SmwImperialOneInch => "SMW Imperial 1\" (1/4-20 / Ø1/4\" Dowel)",
            Self::SmwMicro10mm => "SMW Micro 10 mm (M4 / Ø3 Dowel)",
            Self::Custom => "Custom Modular Grid Plate",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::SmwMetric20mm => "SMW 20mm Fixture Plate",
            Self::SmwCarveraAir20mm => "SMW Carvera Air 20mm Plate",
            Self::SmwImperialHalfInch => "SMW 1/2\" Fixture Plate",
            Self::SmwImperialOneInch => "SMW 1\" Fixture Plate",
            Self::SmwMicro10mm => "SMW Micro 10mm Plate",
            Self::Custom => "Custom Fixture Plate",
        }
    }

    pub const fn default_pitch_mm(self) -> f64 {
        match self {
            Self::SmwMetric20mm | Self::SmwCarveraAir20mm | Self::Custom => 20.0,
            Self::SmwImperialHalfInch => 12.7,
            Self::SmwImperialOneInch => 25.4,
            Self::SmwMicro10mm => 10.0,
        }
    }

    pub const fn default_slab_dims_mm(self) -> (f64, f64, f64) {
        match self {
            Self::SmwMetric20mm => (300.0, 200.0, 12.7),
            Self::SmwCarveraAir20mm => (306.0, 222.0, 17.8),
            Self::SmwImperialHalfInch => (304.8, 203.2, 12.7),
            Self::SmwImperialOneInch => (304.8, 203.2, 19.05),
            Self::SmwMicro10mm => (150.0, 100.0, 10.0),
            Self::Custom => (250.0, 180.0, 12.7),
        }
    }

    pub const fn default_hole_diameters_mm(self) -> (f64, f64) {
        match self {
            Self::SmwMetric20mm | Self::SmwCarveraAir20mm | Self::Custom => (6.0, 6.0),
            Self::SmwImperialHalfInch | Self::SmwImperialOneInch => (6.35, 6.35),
            Self::SmwMicro10mm => (4.0, 3.0),
        }
    }

    pub const fn default_pattern(self) -> FixtureGridPattern {
        match self {
            Self::SmwCarveraAir20mm => FixtureGridPattern::StaggeredCombined,
            Self::SmwMetric20mm
            | Self::SmwImperialHalfInch
            | Self::SmwImperialOneInch
            | Self::SmwMicro10mm
            | Self::Custom => FixtureGridPattern::AlternatingCheckerboard,
        }
    }
}

/// Hole layout rule mapping integer [`GridCoord`]s to threaded vs. reamed-dowel holes
/// (rectangular or `+½ pitch X & Y` staggered rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureGridPattern {
    /// Rectangular grid: even `(col + row)` = threaded, odd `(col + row)` = reamed dowel.
    #[default]
    AlternatingCheckerboard,
    /// Rectangular grid: every coordinate accepts both threaded clamp bolts and reamed locating pins.
    AllCombinedThreadedAndDowel,
    /// Rectangular grid: even `row` = threaded, odd `row` = reamed dowel.
    RowsAlternating,
    /// Staggered rows (`+½ pitch` in both X and Y on odd rows): every slot accepts both M6 clamp
    /// bolts and threaded locating pin adapters (default for `SmwCarveraAir20mm`).
    StaggeredCombined,
    /// Staggered rows (`+½ pitch` in both X and Y on odd rows): even `row` = threaded, odd `row` =
    /// reamed dowel.
    StaggeredRowsAlternating,
}

impl FixtureGridPattern {
    pub const ALL: [Self; 5] = [
        Self::AlternatingCheckerboard,
        Self::AllCombinedThreadedAndDowel,
        Self::RowsAlternating,
        Self::StaggeredCombined,
        Self::StaggeredRowsAlternating,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::AlternatingCheckerboard => "Alternating Checkerboard",
            Self::AllCombinedThreadedAndDowel => "All Combined (Threaded + Dowel)",
            Self::RowsAlternating => "Alternating Rows",
            Self::StaggeredCombined => "Staggered Combined (+½ Pitch X & Y)",
            Self::StaggeredRowsAlternating => "Staggered Alternating Rows (+½ Pitch X & Y)",
        }
    }

    /// Returns `true` for staggered-row patterns where odd rows are offset by `+½ pitch` in X and
    /// neighboring rows are spaced by `½ pitch` in Y.
    #[inline]
    pub const fn is_staggered(self) -> bool {
        matches!(
            self,
            Self::StaggeredCombined | Self::StaggeredRowsAlternating
        )
    }
}

/// Functional hole type at a modular fixture plate grid slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureGridHoleKind {
    Threaded,
    ReamedDowel,
    CombinedThreadedAndDowel,
}

impl FixtureGridHoleKind {
    pub const fn accepts_dowel_pin(self) -> bool {
        matches!(self, Self::ReamedDowel | Self::CombinedThreadedAndDowel)
    }

    pub const fn accepts_clamp_bolt(self) -> bool {
        matches!(self, Self::Threaded | Self::CombinedThreadedAndDowel)
    }

    pub const fn satisfies(self, required: Self) -> bool {
        matches!(
            (self, required),
            (Self::CombinedThreadedAndDowel, _)
                | (Self::Threaded, Self::Threaded)
                | (Self::ReamedDowel, Self::ReamedDowel)
        )
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Threaded => "Threaded",
            Self::ReamedDowel => "Reamed Dowel",
            Self::CombinedThreadedAndDowel => "Combined Threaded & Dowel",
        }
    }
}

/// Deterministic integer grid coordinate `(col, row)` relative to a fixture plate's grid origin `(0, 0)`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct GridCoord {
    pub col: i32,
    pub row: i32,
}

impl GridCoord {
    pub const fn new(col: i32, row: i32) -> Self {
        Self { col, row }
    }
}

/// Grid-snapped precision locating dowel pin mounted into a modular fixture plate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixturePlatePin {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub is_reference_datum: bool,
    pub grid: GridCoord,
    pub diameter: ParamLength,
    pub protrusion: ParamLength,
}

impl FixturePlatePin {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        grid: GridCoord,
        diameter_mm: f64,
        protrusion_mm: f64,
        is_reference_datum: bool,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            is_reference_datum,
            grid,
            diameter: ParamLength::from_mm(diameter_mm),
            protrusion: ParamLength::from_mm(protrusion_mm),
        }
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        let _ = self.diameter.reevaluate(ctx);
        let _ = self.protrusion.reevaluate(ctx);
    }
}

/// Grid-snapped low-profile bolt-down clamp mounted onto a threaded hole of a modular fixture plate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixturePlateClamp {
    pub id: String,
    pub name: String,
    /// Orientation yaw angle (`deg` in Setup XY; `0°` = clamp nose extends toward `+X`).
    #[serde(default, skip_serializing_if = "is_zero_angle")]
    pub yaw_deg: f64,
    /// Vertical Z datum plane where the underside of the clamp strap seats (defaults to `StockTop`).
    #[serde(default)]
    pub z_reference: FixtureZRef,
    pub bolt_grid: GridCoord,
    /// Signed Z offset from `z_reference` (`mm`, default `0.0`).
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub z_offset: ParamLength,
    pub strap_length: ParamLength,
    pub strap_width: ParamLength,
    pub strap_height: ParamLength,
    /// Distance from bolt center forward toward the clamp nose along `yaw_deg`.
    pub nose_overhang: ParamLength,
    pub bolt_diameter: ParamLength,
    pub bolt_head_height: ParamLength,
}

impl FixturePlateClamp {
    pub fn default_at(
        id: impl Into<String>,
        name: impl Into<String>,
        bolt_grid: GridCoord,
        yaw_deg: f64,
        bolt_diameter_mm: f64,
    ) -> Self {
        let head_dia = (bolt_diameter_mm * 1.5).max(4.0);
        Self {
            id: id.into(),
            name: name.into(),
            yaw_deg,
            z_reference: FixtureZRef::StockTop,
            bolt_grid,
            z_offset: ParamLength::from_mm(0.0),
            strap_length: ParamLength::from_mm(32.0),
            strap_width: ParamLength::from_mm(16.0),
            strap_height: ParamLength::from_mm(10.0),
            nose_overhang: ParamLength::from_mm(18.0),
            bolt_diameter: ParamLength::from_mm(head_dia),
            bolt_head_height: ParamLength::from_mm(6.0),
        }
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        let _ = self.z_offset.reevaluate(ctx);
        let _ = self.strap_length.reevaluate(ctx);
        let _ = self.strap_width.reevaluate(ctx);
        let _ = self.strap_height.reevaluate(ctx);
        let _ = self.nose_overhang.reevaluate(ctx);
        let _ = self.bolt_diameter.reevaluate(ctx);
        let _ = self.bolt_head_height.reevaluate(ctx);
    }
}

/// Lightweight resolved grid-hole overlay metadata attached to [`ResolvedFixtureSolid`] for
/// `FixtureKind::FixturePlate` so viewports and wizards can render/query holes without bloating
/// the collision `TriMesh3D` / `FlatBvh`.
#[derive(Debug, Clone, PartialEq)]
pub struct FixturePlateGridOverlay {
    pub preset: FixturePlatePreset,
    pub origin_xy_wcs: DVec2,
    pub z_top_wcs: f64,
    pub plate_width_x_mm: f64,
    pub plate_depth_y_mm: f64,
    pub grid_pitch_mm: f64,
    pub hole_pattern: FixtureGridPattern,
    pub threaded_hole_dia_mm: f64,
    pub dowel_hole_dia_mm: f64,
    pub holes: Vec<FixturePlateGridHole>,
}

/// Parametric or imported 3D workholding hardware specification attached to a [`Setup`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FixtureKind {
    /// Two-jaw machinist vise with optional stepped soft-jaw shelves and under-stock parallels.
    ViseJaws {
        #[serde(default)]
        clamp_axis: ViseClampAxis,
        jaw_width: ParamLength,
        jaw_thickness: ParamLength,
        jaw_height: ParamLength,
        /// Height of stock bottom gripped upward inside the jaws (`jaw_top_z = stock_min_z + grip_depth`).
        grip_depth: ParamLength,
        /// Optional inward step-shelf depth under stock bottom (`0` = flat jaws).
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        step_shelf_depth: ParamLength,
        /// Optional step-shelf vertical thickness below stock bottom (`0` = flat jaws).
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        step_shelf_height: ParamLength,
        /// Include a pair of machinist parallels sitting beneath stock bottom against the inner jaw faces.
        #[serde(default)]
        include_parallels: bool,
        /// Thickness of each parallel bar (`mm`, default `3.175 mm` / `1/8 in`).
        #[serde(default = "default_parallel_thickness")]
        parallel_thickness: ParamLength,
        /// Shift jaws along the jaw-width axis relative to stock center.
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        center_offset_along_jaw: ParamLength,
        #[serde(default)]
        fixed_jaw_side: ViseFixedSide,
    },
    /// Toe / strap clamp with nose overhang, heel riser block, and vertical T-slot stud + nut tower.
    ToeClamp {
        /// Clamp nose contact center in Setup WCS XY.
        anchor_xy: [ParamLength; 2],
        #[serde(default = "default_z_ref_stock_top")]
        z_reference: FixtureZRef,
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        z_offset: ParamLength,
        /// Outward approach yaw angle (`deg` in Setup XY; `0°` = clamp body extends toward `+X`).
        #[serde(default, skip_serializing_if = "is_zero_angle")]
        yaw_deg: f64,
        strap_length: ParamLength,
        strap_width: ParamLength,
        strap_height: ParamLength,
        /// How far the clamp nose overlaps inward onto the stock edge.
        nose_overhang: ParamLength,
        /// Clamping stud / bolt outer diameter (`0` omits stud tower).
        stud_diameter: ParamLength,
        /// Height of clamping stud + nut protruding above the top of the strap.
        stud_height_above_strap: ParamLength,
    },
    /// Sacrificial MDF / aluminum spoilboard or tooling plate beneath the workpiece.
    Spoilboard {
        #[serde(default = "default_z_ref_stock_bottom")]
        z_top_ref: FixtureZRef,
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        z_offset: ParamLength,
        thickness: ParamLength,
        /// XY overhang extending outward beyond the stock XY footprint.
        margin_xy: ParamLength,
    },
    /// Generic oriented rectangular 3D keep-out volume in Setup WCS.
    BoxKeepOut {
        center_wcs: [ParamLength; 3],
        size_wcs: [ParamLength; 3],
        #[serde(default, skip_serializing_if = "is_zero_angle")]
        yaw_deg: f64,
    },
    /// Vertical cylindrical keep-out pillar (dowel pin, bolt head, cam clamp, or rotary chuck boss).
    CylinderKeepOut {
        center_xy_wcs: [ParamLength; 2],
        z_bottom: ParamLength,
        z_top: ParamLength,
        diameter: ParamLength,
    },
    /// Imported 3D STEP/STL/OBJ/3MF fixture solid referencing a `ModelEntry` (`role = "fixture"`).
    ImportedModel {
        model_id: String,
        #[serde(default = "default_zero_xyz", skip_serializing_if = "is_zero_xyz")]
        offset_wcs: [ParamLength; 3],
        #[serde(default, skip_serializing_if = "is_zero_angles")]
        rotate_deg: [f64; 3],
    },
    /// Parametric modular fixture plate (SMW metric/imperial/micro or custom grid) with
    /// grid-snapped precision locating dowel pins and low-profile bolt-down clamps.
    FixturePlate {
        #[serde(default)]
        preset: FixturePlatePreset,
        #[serde(default = "default_z_ref_stock_bottom")]
        z_top_ref: FixtureZRef,
        #[serde(default)]
        hole_pattern: FixtureGridPattern,
        grid_pitch: ParamLength,
        #[serde(default = "default_zero_xy", skip_serializing_if = "is_zero_xy")]
        origin_xy_wcs: [ParamLength; 2],
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        z_offset: ParamLength,
        plate_width_x: ParamLength,
        plate_depth_y: ParamLength,
        plate_thickness: ParamLength,
        threaded_hole_dia: ParamLength,
        dowel_hole_dia: ParamLength,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pins: Vec<FixturePlatePin>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        clamps: Vec<FixturePlateClamp>,
    },
}

fn default_parallel_thickness() -> ParamLength {
    ParamLength::from_mm(3.175)
}

impl FixtureKind {
    pub const fn short_badge(&self) -> &'static str {
        match self {
            Self::ViseJaws { .. } => "Vise",
            Self::ToeClamp { .. } => "Clamp",
            Self::Spoilboard { .. } => "Spoilboard",
            Self::BoxKeepOut { .. } => "Box",
            Self::CylinderKeepOut { .. } => "Cylinder",
            Self::ImportedModel { .. } => "Model",
            Self::FixturePlate { .. } => "Plate",
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::ViseJaws { .. } => "Vise Jaws + Parallels",
            Self::ToeClamp { .. } => "Toe / Strap Clamp",
            Self::Spoilboard { .. } => "Spoilboard / Tooling Plate",
            Self::BoxKeepOut { .. } => "Box Keep-Out Zone",
            Self::CylinderKeepOut { .. } => "Cylinder Keep-Out Pin",
            Self::ImportedModel { .. } => "Imported 3D Fixture Model",
            Self::FixturePlate { .. } => "Modular Fixture Plate",
        }
    }

    pub const fn default_color_rgba(&self) -> [f32; 4] {
        match self {
            // Machined steel gray for vise jaws
            Self::ViseJaws { .. } => [0.50, 0.56, 0.64, 0.38],
            // Anodized shop red for toe clamps
            Self::ToeClamp { .. } => [0.88, 0.26, 0.24, 0.44],
            // Warm MDF tan for spoilboards
            Self::Spoilboard { .. } => [0.78, 0.61, 0.40, 0.34],
            // High-visibility amber for keep-out volumes
            Self::BoxKeepOut { .. } | Self::CylinderKeepOut { .. } => [0.94, 0.68, 0.16, 0.38],
            // Slate blue for imported 3D fixture solids
            Self::ImportedModel { .. } => [0.40, 0.58, 0.82, 0.40],
            // Anodized aluminum slate for modular fixture plates
            Self::FixturePlate { .. } => [0.42, 0.50, 0.60, 0.42],
        }
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        match self {
            Self::ViseJaws {
                jaw_width,
                jaw_thickness,
                jaw_height,
                grip_depth,
                step_shelf_depth,
                step_shelf_height,
                parallel_thickness,
                center_offset_along_jaw,
                ..
            } => {
                let _ = jaw_width.reevaluate(ctx);
                let _ = jaw_thickness.reevaluate(ctx);
                let _ = jaw_height.reevaluate(ctx);
                let _ = grip_depth.reevaluate(ctx);
                let _ = step_shelf_depth.reevaluate(ctx);
                let _ = step_shelf_height.reevaluate(ctx);
                let _ = parallel_thickness.reevaluate(ctx);
                let _ = center_offset_along_jaw.reevaluate(ctx);
            }
            Self::ToeClamp {
                anchor_xy,
                z_offset,
                strap_length,
                strap_width,
                strap_height,
                nose_overhang,
                stud_diameter,
                stud_height_above_strap,
                ..
            } => {
                for v in anchor_xy {
                    let _ = v.reevaluate(ctx);
                }
                let _ = z_offset.reevaluate(ctx);
                let _ = strap_length.reevaluate(ctx);
                let _ = strap_width.reevaluate(ctx);
                let _ = strap_height.reevaluate(ctx);
                let _ = nose_overhang.reevaluate(ctx);
                let _ = stud_diameter.reevaluate(ctx);
                let _ = stud_height_above_strap.reevaluate(ctx);
            }
            Self::Spoilboard {
                z_offset,
                thickness,
                margin_xy,
                ..
            } => {
                let _ = z_offset.reevaluate(ctx);
                let _ = thickness.reevaluate(ctx);
                let _ = margin_xy.reevaluate(ctx);
            }
            Self::BoxKeepOut {
                center_wcs,
                size_wcs,
                ..
            } => {
                for v in center_wcs {
                    let _ = v.reevaluate(ctx);
                }
                for v in size_wcs {
                    let _ = v.reevaluate(ctx);
                }
            }
            Self::CylinderKeepOut {
                center_xy_wcs,
                z_bottom,
                z_top,
                diameter,
            } => {
                for v in center_xy_wcs {
                    let _ = v.reevaluate(ctx);
                }
                let _ = z_bottom.reevaluate(ctx);
                let _ = z_top.reevaluate(ctx);
                let _ = diameter.reevaluate(ctx);
            }
            Self::ImportedModel { offset_wcs, .. } => {
                for v in offset_wcs {
                    let _ = v.reevaluate(ctx);
                }
            }
            Self::FixturePlate {
                grid_pitch,
                origin_xy_wcs,
                z_offset,
                plate_width_x,
                plate_depth_y,
                plate_thickness,
                threaded_hole_dia,
                dowel_hole_dia,
                pins,
                clamps,
                ..
            } => {
                let _ = grid_pitch.reevaluate(ctx);
                for v in origin_xy_wcs {
                    let _ = v.reevaluate(ctx);
                }
                let _ = z_offset.reevaluate(ctx);
                let _ = plate_width_x.reevaluate(ctx);
                let _ = plate_depth_y.reevaluate(ctx);
                let _ = plate_thickness.reevaluate(ctx);
                let _ = threaded_hole_dia.reevaluate(ctx);
                let _ = dowel_hole_dia.reevaluate(ctx);
                for pin in pins {
                    pin.reevaluate(ctx);
                }
                for clamp in clamps {
                    clamp.reevaluate(ctx);
                }
            }
        }
    }
}

/// First-class 3D workholding fixture record persisted inside `Setup.fixtures`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixtureBody {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Safety clearance halo (`mm`, default `1.0 mm`) enforced for rapid avoidance & collision checks.
    #[serde(default = "default_clearance_margin")]
    pub clearance_margin: ParamLength,
    /// Permitted sacrificial overcut (`mm`, default `0.0 mm`; e.g. `0.5 mm` on a spoilboard).
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub allowed_overcut: ParamLength,
    pub kind: FixtureKind,
    /// Optional RGBA color override for 3D viewport rendering (uses deterministic kind default if `None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_rgba: Option<[f32; 4]>,
}

impl FixtureBody {
    /// Creates a standard 100 mm (4 in) Kurt-style mill vise clamping along WCS Y with parallels.
    pub fn default_vise(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::ViseJaws {
                clamp_axis: ViseClampAxis::Y,
                jaw_width: ParamLength::from_mm(100.0),
                jaw_thickness: ParamLength::from_mm(18.0),
                jaw_height: ParamLength::from_mm(38.0),
                grip_depth: ParamLength::from_mm(5.0),
                step_shelf_depth: ParamLength::from_mm(0.0),
                step_shelf_height: ParamLength::from_mm(0.0),
                include_parallels: true,
                parallel_thickness: default_parallel_thickness(),
                center_offset_along_jaw: ParamLength::from_mm(0.0),
                fixed_jaw_side: ViseFixedSide::Positive,
            },
            color_rgba: None,
        }
    }

    /// Creates a standard toe/strap clamp anchored at `anchor_xy_mm` pointing outward along `yaw_deg`.
    pub fn default_toe_clamp(
        id: impl Into<String>,
        name: impl Into<String>,
        anchor_xy_mm: DVec2,
        yaw_deg: f64,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::ToeClamp {
                anchor_xy: [
                    ParamLength::from_mm(anchor_xy_mm.x),
                    ParamLength::from_mm(anchor_xy_mm.y),
                ],
                z_reference: FixtureZRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
                yaw_deg,
                strap_length: ParamLength::from_mm(45.0),
                strap_width: ParamLength::from_mm(16.0),
                strap_height: ParamLength::from_mm(10.0),
                nose_overhang: ParamLength::from_mm(6.0),
                stud_diameter: ParamLength::from_mm(8.0),
                stud_height_above_strap: ParamLength::from_mm(12.0),
            },
            color_rgba: None,
        }
    }

    /// Creates a sacrificial MDF spoilboard sitting flush beneath stock bottom with `0.5 mm` overcut allowance.
    pub fn default_spoilboard(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(0.5),
            allowed_overcut: ParamLength::from_mm(0.5),
            kind: FixtureKind::Spoilboard {
                z_top_ref: FixtureZRef::StockBottom,
                z_offset: ParamLength::from_mm(0.0),
                thickness: ParamLength::from_mm(18.0),
                margin_xy: ParamLength::from_mm(25.0),
            },
            color_rgba: None,
        }
    }

    /// Creates a generic rectangular keep-out block in Setup WCS.
    pub fn default_box_keepout(
        id: impl Into<String>,
        name: impl Into<String>,
        center_wcs: DVec3,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::BoxKeepOut {
                center_wcs: [
                    ParamLength::from_mm(center_wcs.x),
                    ParamLength::from_mm(center_wcs.y),
                    ParamLength::from_mm(center_wcs.z),
                ],
                size_wcs: [
                    ParamLength::from_mm(25.0),
                    ParamLength::from_mm(25.0),
                    ParamLength::from_mm(15.0),
                ],
                yaw_deg: 0.0,
            },
            color_rgba: None,
        }
    }

    /// Creates a cylindrical keep-out pillar (bolt head, dowel pin, or cam clamp) in Setup WCS.
    pub fn default_cylinder_keepout(
        id: impl Into<String>,
        name: impl Into<String>,
        center_xy_wcs: DVec2,
        z_bottom_mm: f64,
        z_top_mm: f64,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::CylinderKeepOut {
                center_xy_wcs: [
                    ParamLength::from_mm(center_xy_wcs.x),
                    ParamLength::from_mm(center_xy_wcs.y),
                ],
                z_bottom: ParamLength::from_mm(z_bottom_mm),
                z_top: ParamLength::from_mm(z_top_mm),
                diameter: ParamLength::from_mm(14.0),
            },
            color_rgba: None,
        }
    }

    /// Creates an imported 3D fixture referencing `model_id` (`ModelRole::Fixture`).
    pub fn default_imported_model(
        id: impl Into<String>,
        name: impl Into<String>,
        model_id: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::ImportedModel {
                model_id: model_id.into(),
                offset_wcs: default_zero_xyz(),
                rotate_deg: [0.0, 0.0, 0.0],
            },
            color_rgba: None,
        }
    }

    /// Creates a parametric modular fixture plate from a catalog [`FixturePlatePreset`] with
    /// `allowed_overcut = 0.0 mm` (aluminum/steel tooling plate—never sacrificial).
    pub fn default_fixture_plate(
        id: impl Into<String>,
        name: impl Into<String>,
        preset: FixturePlatePreset,
    ) -> Self {
        let (width_x, depth_y, thickness) = preset.default_slab_dims_mm();
        let (threaded_dia, dowel_dia) = preset.default_hole_diameters_mm();
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::FixturePlate {
                preset,
                z_top_ref: FixtureZRef::StockBottom,
                hole_pattern: preset.default_pattern(),
                grid_pitch: ParamLength::from_mm(preset.default_pitch_mm()),
                origin_xy_wcs: default_zero_xy(),
                z_offset: default_zero_length(),
                plate_width_x: ParamLength::from_mm(width_x),
                plate_depth_y: ParamLength::from_mm(depth_y),
                plate_thickness: ParamLength::from_mm(thickness),
                threaded_hole_dia: ParamLength::from_mm(threaded_dia),
                dowel_hole_dia: ParamLength::from_mm(dowel_dia),
                pins: Vec::new(),
                clamps: Vec::new(),
            },
            color_rgba: None,
        }
    }

    pub fn effective_color_rgba(&self) -> [f32; 4] {
        self.color_rgba
            .unwrap_or_else(|| self.kind.default_color_rgba())
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        let _ = self.clearance_margin.reevaluate(ctx);
        let _ = self.allowed_overcut.reevaluate(ctx);
        self.kind.reevaluate(ctx);
    }
}

/// Concrete evaluated 3D workholding solid in Setup WCS with exact `f64` [`TriMesh3D`] +
/// [`chip_bvh::FlatBvh`] spatial index and exact 2D XY keep-out footprint.
#[derive(Debug, Clone)]
pub struct ResolvedFixtureSolid {
    pub fixture_id: String,
    pub name: String,
    pub mesh_wcs: TriMesh3D,
    pub aabb_wcs: Aabb3,
    pub footprint_2d: RegionSet2D,
    pub clearance_margin_mm: f64,
    pub allowed_overcut_mm: f64,
    pub is_spoilboard: bool,
    pub color_rgba: [f32; 4],
    /// Optional lightweight grid-hole overlay metadata populated only for `FixtureKind::FixturePlate`.
    pub plate_grid_overlay: Option<FixturePlateGridOverlay>,
}
