//! Closed-set [`StepParam`] domain enums for Phase 50 (`p50-m6`) SSOT consolidation regression
//! parity scenarios.
//!
//! Every enum has `>= 2` and `<= 7` cohesive lowercase ASCII `kebab-case` variants with zero
//! unused variants (per `behavior/RULES.md`).

use chip_cam::OperationKind;
use chip_tools::CutterKind;

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<P50HolderBaseSimMode>();
    reg.register_param::<P50HolderSimMode>();
    reg.register_param::<P50SpecialtyCutter>();
    reg.register_param::<P50DefaultCutter>();
    reg.register_param::<P50StepoverStrategy>();
    reg.register_param::<P50InvalidParamKind>();
}

/// Base stock simulation mode configured for upper holder-cone collision parity scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P50HolderBaseSimMode {
    TopDown25d,
    Volumetric3d,
    RotaryCylindrical,
}

impl StepParam for P50HolderBaseSimMode {
    const TYPE_NAME: &'static str = "P50HolderBaseSimMode";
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
pub enum P50HolderSimMode {
    TopDown25d,
    GpuTopDown25d,
    Volumetric3d,
    GpuVolumetric3d,
    RotaryCylindrical,
    GpuRotaryCylindrical,
}

impl StepParam for P50HolderSimMode {
    const TYPE_NAME: &'static str = "P50HolderSimMode";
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
pub enum P50SpecialtyCutter {
    ThreadMill,
    LollipopCutter,
    SlotMill,
    DovetailCutter,
}

impl P50SpecialtyCutter {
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

impl StepParam for P50SpecialtyCutter {
    const TYPE_NAME: &'static str = "P50SpecialtyCutter";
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
pub enum P50DefaultCutter {
    ThreadMill,
    LollipopCutter,
    SlotMill,
    DovetailCutter,
    FaceMill,
    TwistDrill,
    BullNose,
}

impl P50DefaultCutter {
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

impl StepParam for P50DefaultCutter {
    const TYPE_NAME: &'static str = "P50DefaultCutter";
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
pub enum P50StepoverStrategy {
    Adaptive2D,
    Contour2D,
    Pencil3D,
    Rotary2Linear,
    Rotary4AxisSim,
    SlotUndercut,
    Dovetail,
}

impl P50StepoverStrategy {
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

impl StepParam for P50StepoverStrategy {
    const TYPE_NAME: &'static str = "P50StepoverStrategy";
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
pub enum P50InvalidParamKind {
    StockAnchor,
    HeightExpression,
    CutterKind,
    NonPositiveRpm,
}

impl StepParam for P50InvalidParamKind {
    const TYPE_NAME: &'static str = "P50InvalidParamKind";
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
