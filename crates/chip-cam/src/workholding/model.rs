use chip_bvh::TriMesh3D;
use chip_geom2d::RegionSet2D;
use chip_math::{Aabb3, DVec2, DVec3, EvalContext, ParamLength};
use serde::{Deserialize, Serialize};

use crate::{rotary::RotaryAxisKind, stock::ResolvedStockGeometry};

use super::{
    catalog_model::{
        Block123Layout, InceptionJawMode, ParallelsPreset, ParallelsSpec, SetupBlock123Spec,
        VBlockSpec, VisePreset,
    },
    plate_grid::{
        FixturePlateClampFootprint2D, FixturePlateGridHole, validate_fixture_plate_slots,
    },
};

/// Canonical minimum strap-tail margin (`mm`) required behind the bolt/anchor center on both
/// toe clamps and modular fixture-plate clamps (`nose_overhang < strap_length - margin`).
pub const CLAMP_NOSE_OVERHANG_MARGIN_MM: f64 = 1e-4;

/// Severity of a parameter validation issue produced by [`FixtureBody::validate_params`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkholdingValidationSeverity {
    Warning,
    Error,
}

/// Structured parameter validation diagnostic produced by [`FixtureBody::validate_params`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkholdingValidationIssue {
    pub severity: WorkholdingValidationSeverity,
    pub message: String,
    /// When `true`, downstream mesh resolution should be skipped to avoid duplicate error reports.
    pub blocks_mesh_resolution: bool,
}

impl WorkholdingValidationIssue {
    #[inline]
    pub const fn is_error(&self) -> bool {
        matches!(self.severity, WorkholdingValidationSeverity::Error)
    }

    pub(super) fn error(message: impl Into<String>, blocks_mesh_resolution: bool) -> Self {
        Self {
            severity: WorkholdingValidationSeverity::Error,
            message: message.into(),
            blocks_mesh_resolution,
        }
    }

    pub(super) fn warning(message: impl Into<String>) -> Self {
        Self {
            severity: WorkholdingValidationSeverity::Warning,
            message: message.into(),
            blocks_mesh_resolution: false,
        }
    }
}

pub(super) fn default_true() -> bool {
    true
}

fn default_clearance_margin() -> ParamLength {
    ParamLength::from_mm(1.0)
}

pub(super) fn default_zero_length() -> ParamLength {
    ParamLength::from_mm(0.0)
}

pub(super) fn default_zero_xy() -> [ParamLength; 2] {
    [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)]
}

fn default_zero_xyz() -> [ParamLength; 3] {
    [
        ParamLength::from_mm(0.0),
        ParamLength::from_mm(0.0),
        ParamLength::from_mm(0.0),
    ]
}

pub(super) fn is_zero_param_length(p: &ParamLength) -> bool {
    p.expr.as_deref().is_none_or(|s| s.trim().is_empty()) && p.value_mm.abs() <= 1e-9
}

pub(super) fn is_zero_xy(v: &[ParamLength; 2]) -> bool {
    v.iter().all(is_zero_param_length)
}

fn is_zero_xyz(v: &[ParamLength; 3]) -> bool {
    v.iter().all(is_zero_param_length)
}

fn is_zero_angles(a: &[f64; 3]) -> bool {
    a.iter().all(|v| v.abs() <= 1e-12)
}

pub(super) fn is_zero_angle(v: &f64) -> bool {
    v.abs() <= 1e-12
}

fn default_z_ref_stock_top() -> FixtureZRef {
    FixtureZRef::StockTop
}

pub(super) fn default_z_ref_stock_bottom() -> FixtureZRef {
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

/// Standard modular fixture plate catalog presets (SMW metric, Carvera Air, imperial, micro, and custom).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixturePlatePreset {
    /// SMW metric `20.0 mm` pitch staggered-row (`+1/2 pitch X & Y`) combined M6 threaded + `6.0 mm` locating dowel grid (`300 x 200 x 12.7 mm`).
    #[default]
    SmwMetric20mm,
    /// SMW Makera Carvera Air `20.0 mm` pitch staggered-row (`+1/2 pitch X & Y`) M6 threaded grid (`306 x 222 x 17.8 mm`).
    SmwCarveraAir20mm,
    /// SMW imperial `0.500"` (`12.7 mm`) pitch alternating `1/4-20` threaded + `1/4"` (`6.35 mm`) reamed dowel grid.
    SmwImperialHalfInch,
    /// SMW imperial `1.000"` (`25.4 mm`) pitch alternating `1/4-20` / `3/8-16` threaded + `1/4"` (`6.35 mm`) reamed dowel grid.
    SmwImperialOneInch,
    /// SMW micro `10.0 mm` pitch alternating M4 threaded + `3.0 mm` reamed dowel grid (`150 x 100 x 10.0 mm`).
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
            Self::SmwMetric20mm => "SMW Metric 20 mm (Staggered M6 / 6mm Dowel)",
            Self::SmwCarveraAir20mm => "SMW Carvera Air 20 mm (Staggered M6)",
            Self::SmwImperialHalfInch => "SMW Imperial 1/2\" (1/4-20 / 1/4\" Dowel)",
            Self::SmwImperialOneInch => "SMW Imperial 1\" (1/4-20 / 1/4\" Dowel)",
            Self::SmwMicro10mm => "SMW Micro 10 mm (M4 / 3mm Dowel)",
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
            Self::SmwMetric20mm | Self::SmwCarveraAir20mm => FixtureGridPattern::StaggeredCombined,
            Self::SmwImperialHalfInch
            | Self::SmwImperialOneInch
            | Self::SmwMicro10mm
            | Self::Custom => FixtureGridPattern::AlternatingCheckerboard,
        }
    }
}

/// Number of chuck jaws on a [`FixtureKind::RotaryModule`] workholding fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotaryChuckKind {
    /// 3-jaw self-centering chuck with jaws spaced `120 deg` apart.
    ThreeJaw,
    /// 4-jaw chuck with jaws spaced `90 deg` apart (default for Makera 50 mm Sanou K02-50 chucks).
    #[default]
    FourJaw,
}

impl RotaryChuckKind {
    pub const ALL: [Self; 2] = [Self::FourJaw, Self::ThreeJaw];

    pub const fn label(self) -> &'static str {
        match self {
            Self::ThreeJaw => "3-Jaw Chuck (120 deg)",
            Self::FourJaw => "4-Jaw Chuck (90 deg)",
        }
    }

    pub const fn jaw_count(self) -> usize {
        match self {
            Self::ThreeJaw => 3,
            Self::FourJaw => 4,
        }
    }
}

/// Stepped jaw mounting orientation on a [`FixtureKind::RotaryModule`] chuck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotaryJawOrientation {
    /// Standard inward-stepped jaws for clamping smaller-diameter round or square bar stock.
    Forward,
    /// Reversed outward-stepped jaws for clamping larger-diameter workpieces (Makera K02-50 default).
    #[default]
    Reverse,
}

impl RotaryJawOrientation {
    pub const ALL: [Self; 2] = [Self::Reverse, Self::Forward];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Forward => "Forward Jaws (Small Stock)",
            Self::Reverse => "Reverse Jaws (Large Stock)",
        }
    }
}

/// Built-in 4th-axis rotary module catalog presets for [`FixtureKind::RotaryModule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotaryFixturePreset {
    /// Makera Carvera Air harmonic-drive 4th-axis rotary module (50 mm 4-jaw Sanou K02-50 reversible chuck + tailstock).
    #[default]
    #[serde(rename = "carvera_air_4th_axis")]
    CarveraAir4thAxis,
    /// Makera Z1 compact 4th-axis rotary module (50 mm 4-jaw reversible chuck + compact headstock/tailstock).
    #[serde(rename = "makera_z1_4th_axis")]
    MakeraZ14thAxis,
    /// User-parameterized custom 4th-axis rotary headstock, 3-jaw or 4-jaw chuck, and optional tailstock.
    Custom,
}

/// Dimensional specification for a built-in [`RotaryFixturePreset`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotaryPresetDims {
    pub chuck_kind: RotaryChuckKind,
    pub jaw_orientation: RotaryJawOrientation,
    pub headstock_length_mm: f64,
    pub headstock_width_mm: f64,
    pub headstock_height_mm: f64,
    pub chuck_diameter_mm: f64,
    pub chuck_length_mm: f64,
    pub jaw_protrusion_mm: f64,
    pub jaw_radial_step_mm: f64,
    pub include_tailstock: bool,
    pub tailstock_length_mm: f64,
    pub tailstock_width_mm: f64,
    pub tailstock_height_mm: f64,
    pub center_cone_length_mm: f64,
    pub include_base_plate: bool,
    pub base_plate_thickness_mm: f64,
    pub base_plate_width_mm: f64,
}

impl RotaryFixturePreset {
    pub const ALL: [Self; 3] = [Self::CarveraAir4thAxis, Self::MakeraZ14thAxis, Self::Custom];

    pub const fn label(self) -> &'static str {
        match self {
            Self::CarveraAir4thAxis => "Carvera Air 4th-Axis (4-Jaw 50 mm)",
            Self::MakeraZ14thAxis => "Makera Z1 4th-Axis (4-Jaw 50 mm)",
            Self::Custom => "Custom 4th-Axis Rotary Module",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::CarveraAir4thAxis => "Carvera Air 4th-Axis",
            Self::MakeraZ14thAxis => "Makera Z1 4th-Axis",
            Self::Custom => "Custom Rotary Module",
        }
    }

    /// Selects the most appropriate built-in rotary preset for a target CNC machine ID.
    pub fn default_for_machine_id(machine_id: &str) -> Self {
        let norm = machine_id.trim();
        if norm.eq_ignore_ascii_case("carvera-z1") || norm.eq_ignore_ascii_case("makera-z1") {
            Self::MakeraZ14thAxis
        } else if norm.eq_ignore_ascii_case("carvera-air") || norm.eq_ignore_ascii_case("carvera") {
            Self::CarveraAir4thAxis
        } else {
            Self::Custom
        }
    }

    pub const fn default_dims(self) -> RotaryPresetDims {
        match self {
            Self::CarveraAir4thAxis => RotaryPresetDims {
                chuck_kind: RotaryChuckKind::FourJaw,
                jaw_orientation: RotaryJawOrientation::Reverse,
                headstock_length_mm: 62.0,
                headstock_width_mm: 82.0,
                headstock_height_mm: 86.0,
                chuck_diameter_mm: 50.0,
                chuck_length_mm: 20.0,
                jaw_protrusion_mm: 14.0,
                jaw_radial_step_mm: 6.0,
                include_tailstock: true,
                tailstock_length_mm: 44.0,
                tailstock_width_mm: 68.0,
                tailstock_height_mm: 82.0,
                center_cone_length_mm: 16.0,
                include_base_plate: true,
                base_plate_thickness_mm: 12.0,
                base_plate_width_mm: 90.0,
            },
            Self::MakeraZ14thAxis => RotaryPresetDims {
                chuck_kind: RotaryChuckKind::FourJaw,
                jaw_orientation: RotaryJawOrientation::Reverse,
                headstock_length_mm: 52.0,
                headstock_width_mm: 72.0,
                headstock_height_mm: 76.0,
                chuck_diameter_mm: 50.0,
                chuck_length_mm: 20.0,
                jaw_protrusion_mm: 12.0,
                jaw_radial_step_mm: 5.0,
                include_tailstock: true,
                tailstock_length_mm: 36.0,
                tailstock_width_mm: 60.0,
                tailstock_height_mm: 72.0,
                center_cone_length_mm: 14.0,
                include_base_plate: true,
                base_plate_thickness_mm: 10.0,
                base_plate_width_mm: 78.0,
            },
            Self::Custom => RotaryPresetDims {
                chuck_kind: RotaryChuckKind::ThreeJaw,
                jaw_orientation: RotaryJawOrientation::Forward,
                headstock_length_mm: 70.0,
                headstock_width_mm: 90.0,
                headstock_height_mm: 95.0,
                chuck_diameter_mm: 65.0,
                chuck_length_mm: 28.0,
                jaw_protrusion_mm: 16.0,
                jaw_radial_step_mm: 7.0,
                include_tailstock: false,
                tailstock_length_mm: 48.0,
                tailstock_width_mm: 74.0,
                tailstock_height_mm: 90.0,
                center_cone_length_mm: 18.0,
                include_base_plate: true,
                base_plate_thickness_mm: 12.0,
                base_plate_width_mm: 96.0,
            },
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
        Self::default_for_pitch(id, name, bolt_grid, yaw_deg, bolt_diameter_mm, 20.0)
    }

    /// Creates a bolt-down plate clamp with canonical strap & bolt-head proportions for `pitch_mm`
    /// (compact hardware for `pitch_mm <= 12.0 mm`, standard M6/SMW hardware above `12.0 mm`).
    pub fn default_for_pitch(
        id: impl Into<String>,
        name: impl Into<String>,
        bolt_grid: GridCoord,
        yaw_deg: f64,
        threaded_hole_dia_mm: f64,
        pitch_mm: f64,
    ) -> Self {
        let head_dia = (threaded_hole_dia_mm * 1.5).max(4.0);
        let (strap_length, strap_width, strap_height, nose_overhang, bolt_head_height) =
            if pitch_mm <= 12.0 {
                (20.0, 10.0, 6.0, 11.0, 4.0)
            } else {
                (32.0, 16.0, 10.0, 18.0, 6.0)
            };
        Self {
            id: id.into(),
            name: name.into(),
            yaw_deg,
            z_reference: FixtureZRef::StockTop,
            bolt_grid,
            z_offset: ParamLength::from_mm(0.0),
            strap_length: ParamLength::from_mm(strap_length),
            strap_width: ParamLength::from_mm(strap_width),
            strap_height: ParamLength::from_mm(strap_height),
            nose_overhang: ParamLength::from_mm(nose_overhang),
            bolt_diameter: ParamLength::from_mm(head_dia),
            bolt_head_height: ParamLength::from_mm(bolt_head_height),
        }
    }

    /// Computes this clamp's resolved 2D XY strap and bolt footprint anchored at `bolt_xy`.
    #[inline]
    pub fn footprint_2d(&self, bolt_xy: DVec2) -> FixturePlateClampFootprint2D {
        FixturePlateClampFootprint2D::from_params(
            bolt_xy,
            self.yaw_deg,
            self.strap_length.value_mm,
            self.strap_width.value_mm,
            self.nose_overhang.value_mm,
            self.bolt_diameter.value_mm,
        )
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

fn default_rotary_stock_grip_depth() -> ParamLength {
    ParamLength::from_mm(10.0)
}

/// Resolved axial & radial placement summary of a [`RotaryModuleSpec`] relative to a setup's
/// [`ResolvedStockGeometry`]. Shared single source of truth across 3D mesh generation,
/// rotary axial toolpath guards, and UI readouts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotaryModulePlacement {
    /// Axial WCS coordinate of the chuck body front face (`mm` along `axis`).
    pub chuck_face_u_mm: f64,
    /// Axial WCS coordinate of the chuck jaw inner tips nearest the machining zone (`mm`).
    pub jaw_tip_u_mm: f64,
    /// Axial WCS coordinate of the tailstock live-center tip (`Some` when `include_tailstock`).
    pub tailstock_tip_u_mm: Option<f64>,
    /// Whether every chuck jaw's required radial opening fits within the chuck's jaw capacity.
    pub stock_radial_clearance_ok: bool,
    /// Maximum radial extent (`mm` from rotary centerline) required to grip the stock across all jaws.
    pub required_grip_radius_mm: f64,
    /// Maximum rated external jaw grip radius (`mm`) for this chuck diameter & jaw orientation.
    pub max_jaw_grip_radius_mm: f64,
}

/// Right-handed orthonormal frame `(origin, e_u, e_v, e_w)` aligned to `axis` with `+e_w` pointing
/// toward `+Z` for horizontal rotary axes (`XAxis` / `YAxis`).
pub(crate) fn rotary_module_frame(
    axis: RotaryAxisKind,
    center_offset_wcs: [f64; 2],
) -> (DVec3, DVec3, DVec3, DVec3) {
    match axis {
        RotaryAxisKind::XAxis => (
            DVec3::new(0.0, center_offset_wcs[0], center_offset_wcs[1]),
            DVec3::X,
            DVec3::Y,
            DVec3::Z,
        ),
        RotaryAxisKind::YAxis => (
            DVec3::new(center_offset_wcs[0], 0.0, center_offset_wcs[1]),
            DVec3::Y,
            DVec3::NEG_X,
            DVec3::Z,
        ),
        RotaryAxisKind::ZAxis => (
            DVec3::new(center_offset_wcs[0], center_offset_wcs[1], 0.0),
            DVec3::Z,
            DVec3::X,
            DVec3::Y,
        ),
    }
}

fn ray_2d_exit_box_distance(
    dx: f64,
    dy: f64,
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
) -> Option<f64> {
    let mut t_min = f64::NEG_INFINITY;
    let mut t_max = f64::INFINITY;
    for (d, lo, hi) in [(dx, x_min, x_max), (dy, y_min, y_max)] {
        if d.abs() < 1e-12 {
            if 0.0 < lo - 1e-9 || 0.0 > hi + 1e-9 {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = lo * inv;
            let mut t1 = hi * inv;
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
    if t_max > 0.0 { Some(t_max) } else { None }
}

/// Computes the stock's radial extent (`mm` from rotary centerline `origin`) along ray
/// `e_r = e_v * cos(th) + e_w * sin(th)` in the transverse `(v, w)` plane, clamped `>= 2.0 mm`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn jaw_stock_radial_extent_mm(
    stock: &ResolvedStockGeometry,
    axis: RotaryAxisKind,
    origin: DVec3,
    e_u: DVec3,
    e_v: DVec3,
    e_w: DVec3,
    th: f64,
) -> f64 {
    const MIN_R: f64 = 2.0;
    let (s, c) = th.sin_cos();
    match *stock {
        ResolvedStockGeometry::Cylinder {
            axis: stock_axis,
            center_wcs,
            radius_mm,
            ..
        } if stock_axis == axis.to_stock_axis() && stock.is_axis_aligned() => {
            let rel = center_wcs - origin;
            let dv = rel.dot(e_v);
            let dw = rel.dot(e_w);
            let proj = dv * c + dw * s;
            let disc = proj * proj - (dv * dv + dw * dw - radius_mm * radius_mm);
            if disc >= 0.0 {
                (proj + disc.sqrt()).max(MIN_R)
            } else {
                radius_mm.max(MIN_R)
            }
        }
        ResolvedStockGeometry::Box { aabb_wcs, .. }
        | ResolvedStockGeometry::Cylinder { aabb_wcs, .. }
            if stock.is_axis_aligned() =>
        {
            if !aabb_wcs.is_valid() {
                return MIN_R;
            }
            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            let mut w_min = f64::INFINITY;
            let mut w_max = f64::NEG_INFINITY;
            for x in [aabb_wcs.min.x, aabb_wcs.max.x] {
                for y in [aabb_wcs.min.y, aabb_wcs.max.y] {
                    for z in [aabb_wcs.min.z, aabb_wcs.max.z] {
                        let rel = DVec3::new(x, y, z) - origin;
                        let v = rel.dot(e_v);
                        let w = rel.dot(e_w);
                        v_min = v_min.min(v);
                        v_max = v_max.max(v);
                        w_min = w_min.min(w);
                        w_max = w_max.max(w);
                    }
                }
            }
            ray_2d_exit_box_distance(c, s, v_min, v_max, w_min, w_max)
                .unwrap_or(MIN_R)
                .max(MIN_R)
        }
        _ => {
            let e_r = e_v * c + e_w * s;
            let aabb = stock.aabb_wcs();
            let u_mid = if aabb.is_valid() {
                aabb.center().dot(e_u)
            } else {
                0.0
            };
            let ray_o = origin + e_u * u_mid;
            stock
                .ray_intersect_wcs(ray_o, e_r)
                .map_or(MIN_R, |(_, t_max)| t_max.max(MIN_R))
        }
    }
}

/// Parametric geometry specification for a [`FixtureKind::RotaryModule`] workholding assembly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotaryModuleSpec {
    #[serde(default)]
    pub preset: RotaryFixturePreset,
    #[serde(default)]
    pub axis: RotaryAxisKind,
    /// When `false` (default), headstock & chuck sit at the `-u` stock end; when `true`, at `+u`.
    #[serde(default)]
    pub chuck_end_positive: bool,
    /// Perpendicular WCS centerline offset matching `RotaryConfig::center_offset_wcs`.
    #[serde(default = "default_zero_xy", skip_serializing_if = "is_zero_xy")]
    pub center_offset_wcs: [ParamLength; 2],
    /// Axial engagement depth (`mm`) of the stock blank clamped inside the chuck jaws (default `10.0 mm`).
    #[serde(default = "default_rotary_stock_grip_depth")]
    pub stock_grip_depth: ParamLength,
    /// Stock-relative axial shift of the chuck & jaws along `axis` (`+` toward `+U`, `-` toward `-U`).
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub chuck_axial_offset: ParamLength,
    /// Legacy optional explicit axial coordinate of the chuck face along `axis`; `None` clamps stock via `stock_grip_depth` + `chuck_axial_offset`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chuck_face_u: Option<ParamLength>,
    pub headstock_length: ParamLength,
    pub headstock_width: ParamLength,
    pub headstock_height: ParamLength,
    #[serde(default)]
    pub chuck_kind: RotaryChuckKind,
    #[serde(default)]
    pub jaw_orientation: RotaryJawOrientation,
    pub chuck_diameter: ParamLength,
    pub chuck_length: ParamLength,
    pub jaw_protrusion: ParamLength,
    pub jaw_radial_step: ParamLength,
    #[serde(default = "default_true")]
    pub include_tailstock: bool,
    /// Stock-relative axial shift of the tailstock live-center tip along `axis` (`+` toward `+U`, `-` toward `-U`).
    #[serde(
        default = "default_zero_length",
        skip_serializing_if = "is_zero_param_length"
    )]
    pub tailstock_axial_offset: ParamLength,
    /// Legacy optional explicit axial coordinate of the tailstock live-center tip; `None` auto-aligns to opposite stock end + `tailstock_axial_offset`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailstock_u_offset: Option<ParamLength>,
    pub tailstock_length: ParamLength,
    pub tailstock_width: ParamLength,
    pub tailstock_height: ParamLength,
    pub center_cone_length: ParamLength,
    #[serde(default = "default_true")]
    pub include_base_plate: bool,
    pub base_plate_thickness: ParamLength,
    pub base_plate_width: ParamLength,
}

impl RotaryModuleSpec {
    pub fn from_preset(preset: RotaryFixturePreset) -> Self {
        let d = preset.default_dims();
        Self {
            preset,
            axis: RotaryAxisKind::XAxis,
            chuck_end_positive: false,
            center_offset_wcs: default_zero_xy(),
            stock_grip_depth: default_rotary_stock_grip_depth(),
            chuck_axial_offset: default_zero_length(),
            chuck_face_u: None,
            headstock_length: ParamLength::from_mm(d.headstock_length_mm),
            headstock_width: ParamLength::from_mm(d.headstock_width_mm),
            headstock_height: ParamLength::from_mm(d.headstock_height_mm),
            chuck_kind: d.chuck_kind,
            jaw_orientation: d.jaw_orientation,
            chuck_diameter: ParamLength::from_mm(d.chuck_diameter_mm),
            chuck_length: ParamLength::from_mm(d.chuck_length_mm),
            jaw_protrusion: ParamLength::from_mm(d.jaw_protrusion_mm),
            jaw_radial_step: ParamLength::from_mm(d.jaw_radial_step_mm),
            include_tailstock: d.include_tailstock,
            tailstock_axial_offset: default_zero_length(),
            tailstock_u_offset: None,
            tailstock_length: ParamLength::from_mm(d.tailstock_length_mm),
            tailstock_width: ParamLength::from_mm(d.tailstock_width_mm),
            tailstock_height: ParamLength::from_mm(d.tailstock_height_mm),
            center_cone_length: ParamLength::from_mm(d.center_cone_length_mm),
            include_base_plate: d.include_base_plate,
            base_plate_thickness: ParamLength::from_mm(d.base_plate_thickness_mm),
            base_plate_width: ParamLength::from_mm(d.base_plate_width_mm),
        }
    }

    /// Resolves exact axial chuck face, jaw tip, tailstock tip, and radial jaw grip capacity
    /// relative to `stock` as the single source of truth shared by 3D mesh generation,
    /// rotary axial toolpath guards, and UI readouts.
    pub fn resolve_placement(&self, stock: &ResolvedStockGeometry) -> RotaryModulePlacement {
        let center_offset = [
            self.center_offset_wcs[0].value_mm,
            self.center_offset_wcs[1].value_mm,
        ];
        let (origin, e_u, e_v, e_w) = rotary_module_frame(self.axis, center_offset);
        let stock_aabb = stock.aabb_wcs();
        let (stock_u_min, stock_u_max) = if stock_aabb.is_valid() {
            match self.axis {
                RotaryAxisKind::XAxis => (stock_aabb.min.x, stock_aabb.max.x),
                RotaryAxisKind::YAxis => (stock_aabb.min.y, stock_aabb.max.y),
                RotaryAxisKind::ZAxis => (stock_aabb.min.z, stock_aabb.max.z),
            }
        } else {
            (-50.0, 50.0)
        };

        let jaw_len = self.jaw_protrusion.value_mm.max(0.0);
        let grip = self.stock_grip_depth.value_mm.max(0.0);
        let chuck_off = self.chuck_axial_offset.value_mm;
        let tail_off = self.tailstock_axial_offset.value_mm;

        let (chuck_face_u_mm, jaw_tip_u_mm) = match &self.chuck_face_u {
            Some(explicit) => {
                let face = explicit.value_mm;
                let tip = if self.chuck_end_positive {
                    face - jaw_len
                } else {
                    face + jaw_len
                };
                (face, tip)
            }
            None => {
                if self.chuck_end_positive {
                    let tip = stock_u_max - grip + chuck_off;
                    (tip + jaw_len, tip)
                } else {
                    let tip = stock_u_min + grip + chuck_off;
                    (tip - jaw_len, tip)
                }
            }
        };

        let tailstock_tip_u_mm = if self.include_tailstock {
            Some(match &self.tailstock_u_offset {
                Some(explicit) => explicit.value_mm,
                None => {
                    let base = if self.chuck_end_positive {
                        stock_u_min
                    } else {
                        stock_u_max
                    };
                    base + tail_off
                }
            })
        } else {
            None
        };

        let jaw_count = self.chuck_kind.jaw_count();
        let mut required_grip_radius_mm = 0.0_f64;
        for k in 0..jaw_count {
            let th = std::f64::consts::TAU * (k as f64) / (jaw_count as f64);
            let r_k = jaw_stock_radial_extent_mm(stock, self.axis, origin, e_u, e_v, e_w, th);
            required_grip_radius_mm = required_grip_radius_mm.max(r_k);
        }

        let chuck_r = (0.5 * self.chuck_diameter.value_mm).max(0.0);
        let max_jaw_grip_radius_mm = match self.jaw_orientation {
            RotaryJawOrientation::Forward => chuck_r * 0.90,
            RotaryJawOrientation::Reverse => chuck_r * 1.20,
        };
        let stock_radial_clearance_ok = required_grip_radius_mm <= max_jaw_grip_radius_mm + 1e-4;

        RotaryModulePlacement {
            chuck_face_u_mm,
            jaw_tip_u_mm,
            tailstock_tip_u_mm,
            stock_radial_clearance_ok,
            required_grip_radius_mm,
            max_jaw_grip_radius_mm,
        }
    }

    pub fn apply_preset(&mut self, new_preset: RotaryFixturePreset) {
        let d = new_preset.default_dims();
        self.preset = new_preset;
        self.headstock_length = ParamLength::from_mm(d.headstock_length_mm);
        self.headstock_width = ParamLength::from_mm(d.headstock_width_mm);
        self.headstock_height = ParamLength::from_mm(d.headstock_height_mm);
        self.chuck_kind = d.chuck_kind;
        self.jaw_orientation = d.jaw_orientation;
        self.chuck_diameter = ParamLength::from_mm(d.chuck_diameter_mm);
        self.chuck_length = ParamLength::from_mm(d.chuck_length_mm);
        self.jaw_protrusion = ParamLength::from_mm(d.jaw_protrusion_mm);
        self.jaw_radial_step = ParamLength::from_mm(d.jaw_radial_step_mm);
        self.include_tailstock = d.include_tailstock;
        self.tailstock_length = ParamLength::from_mm(d.tailstock_length_mm);
        self.tailstock_width = ParamLength::from_mm(d.tailstock_width_mm);
        self.tailstock_height = ParamLength::from_mm(d.tailstock_height_mm);
        self.center_cone_length = ParamLength::from_mm(d.center_cone_length_mm);
        self.include_base_plate = d.include_base_plate;
        self.base_plate_thickness = ParamLength::from_mm(d.base_plate_thickness_mm);
        self.base_plate_width = ParamLength::from_mm(d.base_plate_width_mm);
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        for v in &mut self.center_offset_wcs {
            let _ = v.reevaluate(ctx);
        }
        let _ = self.stock_grip_depth.reevaluate(ctx);
        let _ = self.chuck_axial_offset.reevaluate(ctx);
        if let Some(v) = &mut self.chuck_face_u {
            let _ = v.reevaluate(ctx);
        }
        let _ = self.headstock_length.reevaluate(ctx);
        let _ = self.headstock_width.reevaluate(ctx);
        let _ = self.headstock_height.reevaluate(ctx);
        let _ = self.chuck_diameter.reevaluate(ctx);
        let _ = self.chuck_length.reevaluate(ctx);
        let _ = self.jaw_protrusion.reevaluate(ctx);
        let _ = self.jaw_radial_step.reevaluate(ctx);
        let _ = self.tailstock_axial_offset.reevaluate(ctx);
        if let Some(v) = &mut self.tailstock_u_offset {
            let _ = v.reevaluate(ctx);
        }
        let _ = self.tailstock_length.reevaluate(ctx);
        let _ = self.tailstock_width.reevaluate(ctx);
        let _ = self.tailstock_height.reevaluate(ctx);
        let _ = self.center_cone_length.reevaluate(ctx);
        let _ = self.base_plate_thickness.reevaluate(ctx);
        let _ = self.base_plate_width.reevaluate(ctx);
    }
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
        /// Optional catalog vise preset (`Generic` default preserves legacy behavior).
        #[serde(default, skip_serializing_if = "VisePreset::is_generic")]
        preset: VisePreset,
        /// Reversible jaw face mode for presets such as `InceptionLowProfile`.
        #[serde(default, skip_serializing_if = "InceptionJawMode::is_default")]
        jaw_mode: InceptionJawMode,
        /// Include watertight vise base body beneath the jaws (default `true` for `InceptionLowProfile`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        include_vise_body: bool,
        /// Overall vise base body length along `clamp_axis` (`0` = omitted / jaw-only).
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        body_length: ParamLength,
        /// Overall vise height from base bottom to jaw top (`0` = jaw-only; e.g. `35.0 mm` on Inception).
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        body_height: ParamLength,
        /// Rated maximum jaw opening (`0` = unchecked; e.g. `128.0 mm` on Inception Low Profile Vise).
        #[serde(
            default = "default_zero_length",
            skip_serializing_if = "is_zero_param_length"
        )]
        max_jaw_opening: ParamLength,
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
    /// Built-in 4th-axis rotary module workholding assembly (headstock, 3-jaw or 4-jaw chuck
    /// with forward/reverse stepped jaws, optional live-center tailstock, and mounting base plate).
    RotaryModule(Box<RotaryModuleSpec>),
    /// Parametric precision V-block cradle with analytic round/square-bar seating and optional bridge clamp.
    VBlock(Box<VBlockSpec>),
    /// Matched twin machinist parallels elevating stock with an open central through-cut channel.
    ParallelsPair(Box<ParallelsSpec>),
    /// Precision 1-2-3 imperial (`25.4x50.8x76.2 mm`) or metric (`25x50x75 mm`) setup blocks.
    SetupBlock123(Box<SetupBlock123Spec>),
}

fn default_parallel_thickness() -> ParamLength {
    ParamLength::from_mm(3.175)
}

impl FixtureKind {
    pub const fn short_badge(&self) -> &'static str {
        match self {
            Self::ViseJaws {
                preset: VisePreset::InceptionLowProfile,
                ..
            } => "Low-Pro Vise",
            Self::ViseJaws { .. } => "Vise",
            Self::ToeClamp { .. } => "Clamp",
            Self::Spoilboard { .. } => "Spoilboard",
            Self::BoxKeepOut { .. } => "Box",
            Self::CylinderKeepOut { .. } => "Cylinder",
            Self::ImportedModel { .. } => "Model",
            Self::FixturePlate { .. } => "Plate",
            Self::RotaryModule(_) => "Rotary",
            Self::VBlock(_) => "V-Block",
            Self::ParallelsPair(_) => "Parallels",
            Self::SetupBlock123(_) => "1-2-3 Block",
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::ViseJaws {
                preset: VisePreset::InceptionLowProfile,
                ..
            } => "Inception Low Profile Vise",
            Self::ViseJaws { .. } => "Vise Jaws + Parallels",
            Self::ToeClamp { .. } => "Toe / Strap Clamp",
            Self::Spoilboard { .. } => "Spoilboard / Tooling Plate",
            Self::BoxKeepOut { .. } => "Box Keep-Out Zone",
            Self::CylinderKeepOut { .. } => "Cylinder Keep-Out Pin",
            Self::ImportedModel { .. } => "Imported 3D Fixture Model",
            Self::FixturePlate { .. } => "Modular Fixture Plate",
            Self::RotaryModule(_) => "4th-Axis Rotary Module",
            Self::VBlock(_) => "Precision V-Block",
            Self::ParallelsPair(_) => "Machinist Parallels Pair",
            Self::SetupBlock123(_) => "1-2-3 Setup Block",
        }
    }

    pub const fn default_color_rgba(&self) -> [f32; 4] {
        match self {
            // Anodized dark slate for Inception Low Profile Vise
            Self::ViseJaws {
                preset: VisePreset::InceptionLowProfile,
                ..
            } => [0.36, 0.44, 0.54, 0.42],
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
            // Anodized gunmetal blue-slate for 4th-axis rotary modules
            Self::RotaryModule(_) => [0.34, 0.44, 0.56, 0.42],
            // Ground tool-steel blue-gray for V-blocks
            Self::VBlock(_) => [0.46, 0.54, 0.62, 0.44],
            // Bright precision ground steel for machinist parallels
            Self::ParallelsPair(_) => [0.62, 0.68, 0.75, 0.44],
            // Hardened steel charcoal-blue for 1-2-3 setup blocks
            Self::SetupBlock123(_) => [0.44, 0.50, 0.58, 0.44],
        }
    }

    /// Updates a [`FixtureKind::ViseJaws`]'s parametric dimensions to match `new_preset` and `new_jaw_mode`
    /// while preserving `clamp_axis`, `fixed_jaw_side`, and `center_offset_along_jaw`.
    pub fn apply_vise_preset(&mut self, new_preset: VisePreset, new_jaw_mode: InceptionJawMode) {
        if let Self::ViseJaws {
            jaw_width,
            jaw_thickness,
            jaw_height,
            grip_depth,
            step_shelf_depth,
            step_shelf_height,
            include_parallels,
            preset,
            jaw_mode,
            include_vise_body,
            body_length,
            body_height,
            max_jaw_opening,
            ..
        } = self
        {
            let d = new_preset.default_dims();
            *preset = new_preset;
            *jaw_mode = new_jaw_mode;
            *jaw_width = ParamLength::from_mm(d.jaw_width_mm);
            *jaw_thickness = ParamLength::from_mm(d.jaw_thickness_mm);
            *jaw_height = ParamLength::from_mm(d.jaw_height_mm);
            *include_parallels = d.include_parallels;
            *include_vise_body = d.include_vise_body;
            *body_length = ParamLength::from_mm(d.body_length_mm);
            *body_height = ParamLength::from_mm(d.body_height_mm);
            *max_jaw_opening = ParamLength::from_mm(d.max_jaw_opening_mm);
            if new_preset == VisePreset::InceptionLowProfile {
                let (sd, sh, gd) = new_jaw_mode.default_step_and_grip_mm();
                *step_shelf_depth = ParamLength::from_mm(sd);
                *step_shelf_height = ParamLength::from_mm(sh);
                *grip_depth = ParamLength::from_mm(gd);
            } else {
                *step_shelf_depth = ParamLength::from_mm(0.0);
                *step_shelf_height = ParamLength::from_mm(0.0);
                *grip_depth = ParamLength::from_mm(d.grip_depth_mm);
            }
        }
    }

    /// Updates a [`FixtureKind::RotaryModule`]'s parametric dimensions to match `new_preset`
    /// while preserving axis, chuck side, and centerline offset.
    pub fn apply_rotary_preset(&mut self, new_preset: RotaryFixturePreset) {
        if let Self::RotaryModule(spec) = self {
            spec.apply_preset(new_preset);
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
                body_length,
                body_height,
                max_jaw_opening,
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
                let _ = body_length.reevaluate(ctx);
                let _ = body_height.reevaluate(ctx);
                let _ = max_jaw_opening.reevaluate(ctx);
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
            Self::RotaryModule(spec) => spec.reevaluate(ctx),
            Self::VBlock(spec) => spec.reevaluate(ctx),
            Self::ParallelsPair(spec) => spec.reevaluate(ctx),
            Self::SetupBlock123(spec) => spec.reevaluate(ctx),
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
        Self::default_vise_preset(id, name, VisePreset::Generic, InceptionJawMode::Serrated)
    }

    /// Creates a machinist vise from a catalog [`VisePreset`] and [`InceptionJawMode`].
    pub fn default_vise_preset(
        id: impl Into<String>,
        name: impl Into<String>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Self {
        let d = preset.default_dims();
        let (step_d, step_h, grip_d) = if preset == VisePreset::InceptionLowProfile {
            jaw_mode.default_step_and_grip_mm()
        } else {
            (0.0, 0.0, d.grip_depth_mm)
        };
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::ViseJaws {
                clamp_axis: ViseClampAxis::Y,
                jaw_width: ParamLength::from_mm(d.jaw_width_mm),
                jaw_thickness: ParamLength::from_mm(d.jaw_thickness_mm),
                jaw_height: ParamLength::from_mm(d.jaw_height_mm),
                grip_depth: ParamLength::from_mm(grip_d),
                step_shelf_depth: ParamLength::from_mm(step_d),
                step_shelf_height: ParamLength::from_mm(step_h),
                include_parallels: d.include_parallels,
                parallel_thickness: default_parallel_thickness(),
                center_offset_along_jaw: ParamLength::from_mm(0.0),
                fixed_jaw_side: ViseFixedSide::Positive,
                preset,
                jaw_mode,
                include_vise_body: d.include_vise_body,
                body_length: ParamLength::from_mm(d.body_length_mm),
                body_height: ParamLength::from_mm(d.body_height_mm),
                max_jaw_opening: ParamLength::from_mm(d.max_jaw_opening_mm),
            },
            color_rgba: None,
        }
    }

    /// Creates an Inception Machines Low Profile Vise (`210 x 75 x 35 mm`, `128 mm` jaw opening).
    pub fn default_inception_low_profile_vise(
        id: impl Into<String>,
        name: impl Into<String>,
        jaw_mode: InceptionJawMode,
    ) -> Self {
        Self::default_vise_preset(id, name, VisePreset::InceptionLowProfile, jaw_mode)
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

    /// Alias for [`Self::default_toe_clamp`] using canonical millimeter toe/strap clamp defaults.
    pub fn default_clamp(
        id: impl Into<String>,
        name: impl Into<String>,
        anchor_xy_mm: DVec2,
        yaw_deg: f64,
    ) -> Self {
        Self::default_toe_clamp(id, name, anchor_xy_mm, yaw_deg)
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

    /// Creates a built-in 4th-axis rotary module workholding fixture from a [`RotaryFixturePreset`].
    pub fn default_rotary_module(
        id: impl Into<String>,
        name: impl Into<String>,
        preset: RotaryFixturePreset,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::RotaryModule(Box::new(RotaryModuleSpec::from_preset(preset))),
            color_rgba: None,
        }
    }

    /// Alias for [`Self::default_rotary_module`] using canonical 4th-axis rotary chuck defaults.
    pub fn default_rotary_chuck(
        id: impl Into<String>,
        name: impl Into<String>,
        preset: RotaryFixturePreset,
    ) -> Self {
        Self::default_rotary_module(id, name, preset)
    }

    /// Creates a default precision 90-degree V-block fixture (`50 x 60 x 40 mm`).
    pub fn default_vblock(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::VBlock(Box::default()),
            color_rgba: None,
        }
    }

    /// Creates a matched pair of machinist parallels from a [`ParallelsPreset`].
    pub fn default_parallels_pair(
        id: impl Into<String>,
        name: impl Into<String>,
        preset: ParallelsPreset,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::ParallelsPair(Box::new(ParallelsSpec::from_preset(preset))),
            color_rgba: None,
        }
    }

    /// Alias for [`Self::default_parallels_pair`] using the default `3 mm` thin parallels preset.
    pub fn default_parallels(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self::default_parallels_pair(id, name, ParallelsPreset::Thin3mm)
    }

    /// Creates a default individual imperial 1-2-3 setup block (`Flat1Up`, `Single`).
    pub fn default_setup_block_123(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            clearance_margin: default_clearance_margin(),
            allowed_overcut: default_zero_length(),
            kind: FixtureKind::SetupBlock123(Box::default()),
            color_rgba: None,
        }
    }

    /// Alias for [`Self::default_setup_block_123`].
    pub fn default_block_123(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self::default_setup_block_123(id, name)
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

    /// Offsets a duplicated fixture clear of the original body so copies never overlap directly
    /// on top of each other (including yaw-projected X clearance for 1-2-3 setup blocks).
    pub fn offset_for_duplicate(&mut self) {
        match &mut self.kind {
            FixtureKind::ToeClamp { anchor_xy, .. } => {
                anchor_xy[1] = ParamLength::from_mm(anchor_xy[1].value_mm + 20.0);
            }
            FixtureKind::BoxKeepOut { center_wcs, .. } => {
                center_wcs[1] = ParamLength::from_mm(center_wcs[1].value_mm + 20.0);
            }
            FixtureKind::CylinderKeepOut { center_xy_wcs, .. } => {
                center_xy_wcs[1] = ParamLength::from_mm(center_xy_wcs[1].value_mm + 20.0);
            }
            FixtureKind::SetupBlock123(spec) => {
                let [dx, dy, _] = spec.block_dimensions_mm();
                let (s, c) = spec.yaw_deg.to_radians().sin_cos();
                let span_x = dx * c.abs() + dy * s.abs();
                spec.anchor_xy[0] =
                    ParamLength::from_mm(spec.anchor_xy[0].value_mm + span_x + 10.0);
            }
            _ => {}
        }
    }

    /// Validates all physical parameters of this fixture body (margins, vise jaw capacity, V-block
    /// geometry, parallels channel overlap, 1-2-3 block layout, clamp `nose_overhang` margin, and
    /// fixture-plate grid slots) against optional evaluated `stock_aabb`.
    pub fn validate_params(&self, stock_aabb: Option<&Aabb3>) -> Vec<WorkholdingValidationIssue> {
        let mut issues = Vec::new();
        let valid_stock_size = stock_aabb.filter(|b| b.is_valid()).map(Aabb3::size);

        if !self.clearance_margin.value_mm.is_finite() || self.clearance_margin.value_mm < -1e-9 {
            issues.push(WorkholdingValidationIssue::error(
                format!(
                    "fixture clearance_margin ({:.3} mm) must be finite and >= 0",
                    self.clearance_margin.value_mm
                ),
                false,
            ));
        }
        if !self.allowed_overcut.value_mm.is_finite() || self.allowed_overcut.value_mm < -1e-9 {
            issues.push(WorkholdingValidationIssue::error(
                format!(
                    "fixture allowed_overcut ({:.3} mm) must be finite and >= 0",
                    self.allowed_overcut.value_mm
                ),
                false,
            ));
        }

        match &self.kind {
            FixtureKind::ViseJaws {
                clamp_axis,
                jaw_height,
                grip_depth,
                include_vise_body,
                body_height,
                max_jaw_opening,
                ..
            } => {
                if let Some(stock_size) = valid_stock_size {
                    if grip_depth.value_mm > stock_size.z + 1e-4 {
                        issues.push(WorkholdingValidationIssue::warning(format!(
                            "vise grip_depth ({:.2} mm) exceeds stock height ({:.2} mm); jaws rise above stock top.",
                            grip_depth.value_mm, stock_size.z
                        )));
                    }
                    if max_jaw_opening.value_mm.is_finite() && max_jaw_opening.value_mm > 1e-4 {
                        let stock_clamp_span = match clamp_axis {
                            ViseClampAxis::Y => stock_size.y,
                            ViseClampAxis::X => stock_size.x,
                        };
                        if stock_clamp_span > max_jaw_opening.value_mm + 1e-4 {
                            issues.push(WorkholdingValidationIssue::error(
                                format!(
                                    "stock span along clamp axis ({stock_clamp_span:.2} mm) exceeds vise max jaw opening ({:.2} mm).",
                                    max_jaw_opening.value_mm
                                ),
                                false,
                            ));
                        }
                    }
                }
                if *include_vise_body
                    && body_height.value_mm > 1e-4
                    && body_height.value_mm <= jaw_height.value_mm + 1e-4
                {
                    issues.push(WorkholdingValidationIssue::error(
                        format!(
                            "vise body_height ({:.2} mm) must exceed jaw_height ({:.2} mm) when vise body is enabled.",
                            body_height.value_mm, jaw_height.value_mm
                        ),
                        true,
                    ));
                }
            }
            FixtureKind::ToeClamp {
                strap_length,
                nose_overhang,
                ..
            } => {
                let sl = strap_length.value_mm;
                let no = nose_overhang.value_mm;
                if !sl.is_finite() || sl <= 1e-6 {
                    issues.push(WorkholdingValidationIssue::error(
                        format!("toe clamp strap_length ({sl:.2} mm) must be finite and > 0."),
                        true,
                    ));
                } else if !no.is_finite() || no < -1e-9 {
                    issues.push(WorkholdingValidationIssue::error(
                        format!("toe clamp nose_overhang ({no:.2} mm) must be finite and >= 0."),
                        true,
                    ));
                } else if no >= sl - CLAMP_NOSE_OVERHANG_MARGIN_MM {
                    issues.push(WorkholdingValidationIssue::error(
                        format!(
                            "toe clamp nose_overhang ({no:.2} mm) must be smaller than strap_length ({sl:.2} mm)."
                        ),
                        true,
                    ));
                }
            }
            FixtureKind::VBlock(spec) => {
                issues.extend(spec.validate_params());
            }
            FixtureKind::ParallelsPair(spec) => {
                let pw = spec.parallel_width.value_mm;
                let ph = spec.parallel_height.value_mm;
                let pl = spec.parallel_length.value_mm;
                if !pw.is_finite()
                    || pw <= 1e-6
                    || !ph.is_finite()
                    || ph <= 1e-6
                    || !pl.is_finite()
                    || pl <= 1e-6
                {
                    issues.push(WorkholdingValidationIssue::error(
                        "parallels dimensions (parallel_width, parallel_height, parallel_length) must be finite and > 0.",
                        true,
                    ));
                } else if !spec.auto_space_to_stock
                    && (!spec.explicit_spacing.value_mm.is_finite()
                        || spec.explicit_spacing.value_mm <= 1e-4)
                {
                    issues.push(WorkholdingValidationIssue::error(
                        "parallels explicit_spacing must be finite and > 0 when auto_space_to_stock is disabled.",
                        true,
                    ));
                } else {
                    let sum = spec.resolved_elevation_summary_for_aabb(stock_aabb);
                    if sum.clear_channel_width_mm <= 0.0 {
                        issues.push(WorkholdingValidationIssue::warning(format!(
                            "twin parallel bars overlap (2 x {pw:.2} mm >= span {:.2} mm), blocking the central through-cut channel.",
                            sum.outer_span_mm
                        )));
                    }
                }
            }
            FixtureKind::SetupBlock123(spec) => {
                if !spec.yaw_deg.is_finite() {
                    issues.push(WorkholdingValidationIssue::error(
                        "1-2-3 setup block yaw_deg must be finite.",
                        true,
                    ));
                }
                if spec.layout == Block123Layout::RiserPair {
                    let sp = spec.pair_spacing.value_mm;
                    if !sp.is_finite() || sp <= 1e-4 {
                        issues.push(WorkholdingValidationIssue::error(
                            "1-2-3 setup block pair_spacing must be finite and > 0 when layout is RiserPair.",
                            true,
                        ));
                    } else {
                        let [_, dy, _] = spec.block_dimensions_mm();
                        if sp < dy - 1e-4 {
                            issues.push(WorkholdingValidationIssue::warning(format!(
                                "1-2-3 setup block pair_spacing ({sp:.2} mm) is less than block depth ({dy:.2} mm); riser blocks overlap."
                            )));
                        }
                    }
                }
            }
            FixtureKind::FixturePlate {
                hole_pattern,
                grid_pitch,
                plate_width_x,
                plate_depth_y,
                threaded_hole_dia,
                dowel_hole_dia,
                pins,
                clamps,
                ..
            } => {
                for issue in validate_fixture_plate_slots(
                    grid_pitch.value_mm,
                    *hole_pattern,
                    plate_width_x.value_mm,
                    plate_depth_y.value_mm,
                    threaded_hole_dia.value_mm,
                    dowel_hole_dia.value_mm,
                    pins,
                    clamps,
                ) {
                    if issue.is_error() {
                        issues.push(WorkholdingValidationIssue::error(issue.message, false));
                    } else {
                        issues.push(WorkholdingValidationIssue::warning(issue.message));
                    }
                }
                let datum_count = pins.iter().filter(|p| p.is_reference_datum).count();
                if datum_count > 1 {
                    issues.push(WorkholdingValidationIssue::warning(format!(
                        "fixture plate marks {datum_count} dowel pins as reference datum (at most 1 should be marked)."
                    )));
                }
                for clamp in clamps {
                    let sl = clamp.strap_length.value_mm;
                    let no = clamp.nose_overhang.value_mm;
                    if !sl.is_finite() || sl <= 1e-6 {
                        issues.push(WorkholdingValidationIssue::error(
                            format!(
                                "clamp '{}' strap_length ({sl:.2} mm) must be finite and > 0.",
                                clamp.name
                            ),
                            true,
                        ));
                    } else if !no.is_finite() || no < -1e-9 {
                        issues.push(WorkholdingValidationIssue::error(
                            format!(
                                "clamp '{}' nose_overhang ({no:.2} mm) must be finite and >= 0.",
                                clamp.name
                            ),
                            true,
                        ));
                    } else if no >= sl - CLAMP_NOSE_OVERHANG_MARGIN_MM {
                        issues.push(WorkholdingValidationIssue::error(
                            format!(
                                "clamp '{}' nose_overhang ({no:.2} mm) must be smaller than strap_length ({sl:.2} mm).",
                                clamp.name
                            ),
                            true,
                        ));
                    }
                }
            }
            _ => {}
        }

        issues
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

#[cfg(test)]
mod default_fixture_constructor_tests {
    use super::*;

    #[test]
    fn canonical_default_fixture_constructors_have_valid_millimeter_defaults() {
        let imported = FixtureBody::default_imported_model("fix_imp", "Imported Jig", "model_fix");
        assert!((imported.clearance_margin.value_mm - 1.0).abs() < 1e-9);
        assert!(matches!(
            imported.kind,
            FixtureKind::ImportedModel { ref model_id, .. } if model_id == "model_fix"
        ));

        let vise = FixtureBody::default_vise("fix_vise", "Vise");
        assert!(matches!(vise.kind, FixtureKind::ViseJaws { .. }));
        assert!(vise.validate_params(None).is_empty());

        let clamp = FixtureBody::default_clamp("fix_clamp", "Clamp", DVec2::new(10.0, 20.0), 45.0);
        assert_eq!(
            clamp,
            FixtureBody::default_toe_clamp("fix_clamp", "Clamp", DVec2::new(10.0, 20.0), 45.0)
        );
        assert!(clamp.validate_params(None).is_empty());

        let spoil = FixtureBody::default_spoilboard("fix_spoil", "Spoilboard");
        assert!(matches!(spoil.kind, FixtureKind::Spoilboard { .. }));
        assert!((spoil.allowed_overcut.value_mm - 0.5).abs() < 1e-9);

        let plate = FixtureBody::default_fixture_plate(
            "fix_plate",
            "SMW Plate",
            FixturePlatePreset::SmwMetric20mm,
        );
        assert!(matches!(plate.kind, FixtureKind::FixturePlate { .. }));

        let vblock = FixtureBody::default_vblock("fix_vb", "V-Block");
        assert!(matches!(vblock.kind, FixtureKind::VBlock(_)));

        let parallels = FixtureBody::default_parallels("fix_par", "Parallels");
        assert!(matches!(parallels.kind, FixtureKind::ParallelsPair(_)));

        let block = FixtureBody::default_block_123("fix_123", "1-2-3 Block");
        assert!(matches!(block.kind, FixtureKind::SetupBlock123(_)));

        let rotary = FixtureBody::default_rotary_chuck(
            "fix_rot",
            "Rotary",
            RotaryFixturePreset::CarveraAir4thAxis,
        );
        assert_eq!(
            rotary,
            FixtureBody::default_rotary_module(
                "fix_rot",
                "Rotary",
                RotaryFixturePreset::CarveraAir4thAxis,
            )
        );
        assert!(matches!(rotary.kind, FixtureKind::RotaryModule(_)));
    }
}
