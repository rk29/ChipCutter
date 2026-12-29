//! Closed-set `StepParam` enums for 2D nesting/patterns, cross-surface SSOT parity, and read-only measurement queries.

use chip_cam::OperationKind;
use chip_tools::CutterKind;

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<GrainRotationMode>();
    reg.register_param::<WorkspaceThemeKind>();
    reg.register_param::<PartPatternFault>();
    reg.register_param::<SheetNestFault>();
    reg.register_param::<HolderBaseSimMode>();
    reg.register_param::<HolderSimMode>();
    reg.register_param::<SpecialtyCutterKind>();
    reg.register_param::<DefaultCutterKind>();
    reg.register_param::<StepoverStrategyKind>();
    reg.register_param::<InvalidCamParamKind>();
    reg.register_param::<SimMetrologyFault>();
    reg.register_param::<StockCaliperFault>();
}

/// Grain-direction rotation constraint for 2D sheet nesting scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrainRotationMode {
    Locked,
    GrainParallel,
    Orthogonal,
    AngleStep,
}

impl StepParam for GrainRotationMode {
    const TYPE_NAME: &'static str = "GrainRotationMode";
    const VARIANTS: &'static [&'static str] =
        &["locked", "grain-parallel", "orthogonal", "angle-step"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "locked" => Some(Self::Locked),
            "grain-parallel" => Some(Self::GrainParallel),
            "orthogonal" => Some(Self::Orthogonal),
            "angle-step" => Some(Self::AngleStep),
            _ => None,
        }
    }
}

/// Setup Inspector part pattern mode exercised in GUI nesting/pattern scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartPatternUiMode {
    RectangularArray,
    PolarArray,
    Mirrored,
}

impl StepParam for PartPatternUiMode {
    const TYPE_NAME: &'static str = "PartPatternUiMode";
    const VARIANTS: &'static [&'static str] = &["rectangular-array", "polar-array", "mirrored"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rectangular-array" => Some(Self::RectangularArray),
            "polar-array" => Some(Self::PolarArray),
            "mirrored" => Some(Self::Mirrored),
            _ => None,
        }
    }
}

/// Desktop workspace theme variant for tabbed workspace UI checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceThemeKind {
    Light,
    Dark,
}

impl StepParam for WorkspaceThemeKind {
    const TYPE_NAME: &'static str = "WorkspaceThemeKind";
    const VARIANTS: &'static [&'static str] = &["light", "dark"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Single invalid rectangular part-pattern parameter fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartPatternFault {
    NonPositiveCount,
    NegativeSpacing,
}

impl StepParam for PartPatternFault {
    const TYPE_NAME: &'static str = "PartPatternFault";
    const VARIANTS: &'static [&'static str] = &["non-positive-count", "negative-spacing"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "non-positive-count" => Some(Self::NonPositiveCount),
            "negative-spacing" => Some(Self::NegativeSpacing),
            _ => None,
        }
    }
}

/// Single invalid 2D sheet nesting parameter fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetNestFault {
    NonPositiveSheetWidth,
    NonPositiveSheetHeight,
    NegativeToolClearance,
    NegativeBorderMargin,
}

impl StepParam for SheetNestFault {
    const TYPE_NAME: &'static str = "SheetNestFault";
    const VARIANTS: &'static [&'static str] = &[
        "non-positive-sheet-width",
        "non-positive-sheet-height",
        "negative-tool-clearance",
        "negative-border-margin",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "non-positive-sheet-width" => Some(Self::NonPositiveSheetWidth),
            "non-positive-sheet-height" => Some(Self::NonPositiveSheetHeight),
            "negative-tool-clearance" => Some(Self::NegativeToolClearance),
            "negative-border-margin" => Some(Self::NegativeBorderMargin),
            _ => None,
        }
    }
}

/// Base stock simulation mode configured for upper holder-cone collision parity scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolderBaseSimMode {
    TopDown25d,
    Volumetric3d,
    RotaryCylindrical,
}

impl StepParam for HolderBaseSimMode {
    const TYPE_NAME: &'static str = "HolderBaseSimMode";
    const VARIANTS: &'static [&'static str] =
        &["top-down-25d", "volumetric-3d", "rotary-cylindrical"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "top-down-25d" => Some(Self::TopDown25d),
            "volumetric-3d" => Some(Self::Volumetric3d),
            "rotary-cylindrical" => Some(Self::RotaryCylindrical),
            _ => None,
        }
    }
}

/// CPU/GPU stock simulation backend asserted in holder-collision parity scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolderSimMode {
    TopDown25d,
    GpuTopDown25d,
    Volumetric3d,
    GpuVolumetric3d,
    RotaryCylindrical,
    GpuRotaryCylindrical,
}

impl StepParam for HolderSimMode {
    const TYPE_NAME: &'static str = "HolderSimMode";
    const VARIANTS: &'static [&'static str] = &[
        "top-down-25d",
        "gpu-top-down-25d",
        "volumetric-3d",
        "gpu-volumetric-3d",
        "rotary-cylindrical",
        "gpu-rotary-cylindrical",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "top-down-25d" => Some(Self::TopDown25d),
            "gpu-top-down-25d" => Some(Self::GpuTopDown25d),
            "volumetric-3d" => Some(Self::Volumetric3d),
            "gpu-volumetric-3d" => Some(Self::GpuVolumetric3d),
            "rotary-cylindrical" => Some(Self::RotaryCylindrical),
            "gpu-rotary-cylindrical" => Some(Self::GpuRotaryCylindrical),
            _ => None,
        }
    }
}

/// Specialty undercut / threading cutter kind verified in G-code header backplot round-trips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialtyCutterKind {
    ThreadMill,
    LollipopCutter,
    SlotMill,
    DovetailCutter,
}

impl SpecialtyCutterKind {
    #[must_use]
    pub const fn to_cutter_kind(self) -> CutterKind {
        match self {
            Self::ThreadMill => CutterKind::ThreadMill,
            Self::LollipopCutter => CutterKind::LollipopEndmill,
            Self::SlotMill => CutterKind::SlotMill,
            Self::DovetailCutter => CutterKind::DovetailCutter,
        }
    }
}

impl StepParam for SpecialtyCutterKind {
    const TYPE_NAME: &'static str = "SpecialtyCutterKind";
    const VARIANTS: &'static [&'static str] = &[
        "thread-mill",
        "lollipop-cutter",
        "slot-mill",
        "dovetail-cutter",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "thread-mill" => Some(Self::ThreadMill),
            "lollipop-cutter" => Some(Self::LollipopCutter),
            "slot-mill" => Some(Self::SlotMill),
            "dovetail-cutter" => Some(Self::DovetailCutter),
            _ => None,
        }
    }
}

/// Default cutter kind created via canonical `CutterGeometry::default_for_kind` across all surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultCutterKind {
    ThreadMill,
    LollipopCutter,
    SlotMill,
    DovetailCutter,
    FaceMill,
    TwistDrill,
    BullNose,
}

impl DefaultCutterKind {
    #[must_use]
    pub const fn to_cutter_kind(self) -> CutterKind {
        match self {
            Self::ThreadMill => CutterKind::ThreadMill,
            Self::LollipopCutter => CutterKind::LollipopEndmill,
            Self::SlotMill => CutterKind::SlotMill,
            Self::DovetailCutter => CutterKind::DovetailCutter,
            Self::FaceMill => CutterKind::FaceMill,
            Self::TwistDrill => CutterKind::TwistDrill,
            Self::BullNose => CutterKind::BullNoseEndmill,
        }
    }

    /// Canonical CLI `--type` / MCP `cutter_type` slug for this cutter kind.
    #[must_use]
    pub const fn cli_mcp_slug(self) -> &'static str {
        match self {
            Self::ThreadMill => "thread-mill",
            Self::LollipopCutter => "lollipop",
            Self::SlotMill => "slot-mill",
            Self::DovetailCutter => "dovetail",
            Self::FaceMill => "face-mill",
            Self::TwistDrill => "drill",
            Self::BullNose => "bull-nose",
        }
    }

    /// Exact GUI Tool Library `"Cutter Type"` combo-box label for this cutter kind.
    #[must_use]
    pub const fn gui_combo_label(self) -> &'static str {
        self.to_cutter_kind().label()
    }
}

impl StepParam for DefaultCutterKind {
    const TYPE_NAME: &'static str = "DefaultCutterKind";
    const VARIANTS: &'static [&'static str] = &[
        "thread-mill",
        "lollipop-cutter",
        "slot-mill",
        "dovetail-cutter",
        "face-mill",
        "twist-drill",
        "bull-nose",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "thread-mill" => Some(Self::ThreadMill),
            "lollipop-cutter" => Some(Self::LollipopCutter),
            "slot-mill" => Some(Self::SlotMill),
            "dovetail-cutter" => Some(Self::DovetailCutter),
            "face-mill" => Some(Self::FaceMill),
            "twist-drill" => Some(Self::TwistDrill),
            "bull-nose" => Some(Self::BullNose),
            _ => None,
        }
    }
}

/// Operation strategy verified for canonical `StrategyParams::set_stepover` persistence parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepoverStrategyKind {
    Adaptive2D,
    Contour2D,
    Pencil3D,
    Rotary2Linear,
    Rotary4AxisSim,
    SlotUndercut,
    Dovetail,
}

impl StepoverStrategyKind {
    #[must_use]
    pub const fn operation_kind(self) -> OperationKind {
        match self {
            Self::Adaptive2D => OperationKind::Pocket2D,
            Self::Contour2D => OperationKind::Contour2D,
            Self::Pencil3D => OperationKind::Pencil3D,
            Self::Rotary2Linear => OperationKind::Rotary2Linear,
            Self::Rotary4AxisSim => OperationKind::Rotary4AxisSim,
            Self::SlotUndercut => OperationKind::SlotUndercut,
            Self::Dovetail => OperationKind::Dovetail,
        }
    }

    /// Exact rendered field label on the GUI Operation Inspector Passes tab.
    #[must_use]
    pub const fn gui_passes_label(self) -> &'static str {
        match self {
            Self::Adaptive2D => "Optimal Load",
            Self::Contour2D => "Rough Step",
            Self::Pencil3D => "Offset Stepover",
            Self::Rotary2Linear | Self::Rotary4AxisSim => "Stepover",
            Self::SlotUndercut | Self::Dovetail => "Radial Stepover",
        }
    }
}

impl StepParam for StepoverStrategyKind {
    const TYPE_NAME: &'static str = "StepoverStrategyKind";
    const VARIANTS: &'static [&'static str] = &[
        "2d-adaptive",
        "2d-contour",
        "3d-pencil",
        "rotary-2-linear",
        "rotary-4-axis-sim",
        "slot-undercut",
        "dovetail",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "2d-adaptive" => Some(Self::Adaptive2D),
            "2d-contour" => Some(Self::Contour2D),
            "3d-pencil" => Some(Self::Pencil3D),
            "rotary-2-linear" => Some(Self::Rotary2Linear),
            "rotary-4-axis-sim" => Some(Self::Rotary4AxisSim),
            "slot-undercut" => Some(Self::SlotUndercut),
            "dovetail" => Some(Self::Dovetail),
            _ => None,
        }
    }
}

/// Single-fault invalid domain parameter kind verified for explicit parse-error rejection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidCamParamKind {
    StockAnchor,
    HeightExpression,
    CutterKind,
    NonPositiveRpm,
}

impl StepParam for InvalidCamParamKind {
    const TYPE_NAME: &'static str = "InvalidCamParamKind";
    const VARIANTS: &'static [&'static str] = &[
        "stock-anchor",
        "height-expression",
        "cutter-kind",
        "non-positive-rpm",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-anchor" => Some(Self::StockAnchor),
            "height-expression" => Some(Self::HeightExpression),
            "cutter-kind" => Some(Self::CutterKind),
            "non-positive-rpm" => Some(Self::NonPositiveRpm),
            _ => None,
        }
    }
}

/// Single-fault invalid simulation metrology query class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimMetrologyFault {
    UnsimulatedSetup,
    OutOfRangeSetupIndex,
}

impl SimMetrologyFault {
    /// Expected canonical [`chip_project::QueryError::error_code`] slug.
    #[must_use]
    pub const fn expected_error_code(self) -> &'static str {
        match self {
            Self::UnsimulatedSetup => "unsimulated-setup",
            Self::OutOfRangeSetupIndex => "out-of-range-setup-index",
        }
    }
}

impl StepParam for SimMetrologyFault {
    const TYPE_NAME: &'static str = "SimMetrologyFault";
    const VARIANTS: &'static [&'static str] = &["unsimulated-setup", "out-of-range-setup-index"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unsimulated-setup" => Some(Self::UnsimulatedSetup),
            "out-of-range-setup-index" => Some(Self::OutOfRangeSetupIndex),
            _ => None,
        }
    }
}

/// Single-fault invalid simulated-stock caliper query class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StockCaliperFault {
    UnsimulatedSetup,
    ZeroLengthRay,
    OutOfRangeSetupIndex,
}

impl StockCaliperFault {
    /// Expected canonical [`chip_project::QueryError::error_code`] slug.
    #[must_use]
    pub const fn expected_error_code(self) -> &'static str {
        match self {
            Self::UnsimulatedSetup => "unsimulated-setup",
            Self::ZeroLengthRay => "zero-length-ray",
            Self::OutOfRangeSetupIndex => "out-of-range-setup-index",
        }
    }
}

impl StepParam for StockCaliperFault {
    const TYPE_NAME: &'static str = "StockCaliperFault";
    const VARIANTS: &'static [&'static str] = &[
        "unsimulated-setup",
        "zero-length-ray",
        "out-of-range-setup-index",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unsimulated-setup" => Some(Self::UnsimulatedSetup),
            "zero-length-ray" => Some(Self::ZeroLengthRay),
            "out-of-range-setup-index" => Some(Self::OutOfRangeSetupIndex),
            _ => None,
        }
    }
}
