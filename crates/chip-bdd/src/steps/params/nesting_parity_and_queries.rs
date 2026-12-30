//! Closed-set `StepParam` enums for 2D nesting/patterns, cross-surface SSOT parity, and read-only measurement queries.

use chip_cam::OperationKind;
use chip_tools::CutterKind;

use crate::registry::StepRegistry;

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

define_step_param! {
    /// Grain-direction rotation constraint for 2D sheet nesting scenarios.
    pub enum GrainRotationMode {
        Locked => "locked",
        GrainParallel => "grain-parallel",
        Orthogonal => "orthogonal",
        AngleStep => "angle-step",
    }

    /// Setup Inspector part pattern mode exercised in GUI nesting/pattern scenarios.
    pub enum PartPatternUiMode {
        RectangularArray => "rectangular-array",
        PolarArray => "polar-array",
        Mirrored => "mirrored",
    }

    /// Desktop workspace theme variant for tabbed workspace UI checks.
    pub enum WorkspaceThemeKind {
        Light => "light",
        Dark => "dark",
    }

    /// Single invalid rectangular part-pattern parameter fault.
    pub enum PartPatternFault {
        NonPositiveCount => "non-positive-count",
        NegativeSpacing => "negative-spacing",
    }

    /// Single invalid 2D sheet nesting parameter fault.
    pub enum SheetNestFault {
        NonPositiveSheetWidth => "non-positive-sheet-width",
        NonPositiveSheetHeight => "non-positive-sheet-height",
        NegativeToolClearance => "negative-tool-clearance",
        NegativeBorderMargin => "negative-border-margin",
    }

    /// Base stock simulation mode configured for upper holder-cone collision parity scenarios.
    pub enum HolderBaseSimMode {
        TopDown25d => "top-down-25d",
        Volumetric3d => "volumetric-3d",
        RotaryCylindrical => "rotary-cylindrical",
    }

    /// CPU/GPU stock simulation backend asserted in holder-collision parity scenarios.
    pub enum HolderSimMode {
        TopDown25d => "top-down-25d",
        GpuTopDown25d => "gpu-top-down-25d",
        Volumetric3d => "volumetric-3d",
        GpuVolumetric3d => "gpu-volumetric-3d",
        RotaryCylindrical => "rotary-cylindrical",
        GpuRotaryCylindrical => "gpu-rotary-cylindrical",
    }

    /// Specialty undercut / threading cutter kind verified in G-code header backplot round-trips.
    pub enum SpecialtyCutterKind {
        ThreadMill => "thread-mill",
        LollipopCutter => "lollipop-cutter",
        SlotMill => "slot-mill",
        DovetailCutter => "dovetail-cutter",
    }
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

define_step_param! {
    /// Default cutter kind created via canonical `CutterGeometry::default_for_kind` across all surfaces.
    pub enum DefaultCutterKind {
        ThreadMill => "thread-mill",
        LollipopCutter => "lollipop-cutter",
        SlotMill => "slot-mill",
        DovetailCutter => "dovetail-cutter",
        FaceMill => "face-mill",
        TwistDrill => "twist-drill",
        BullNose => "bull-nose",
    }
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

define_step_param! {
    /// Operation strategy verified for canonical `StrategyParams::set_stepover` persistence parity.
    pub enum StepoverStrategyKind {
        Adaptive2D => "2d-adaptive",
        Contour2D => "2d-contour",
        Pencil3D => "3d-pencil",
        Rotary2Linear => "rotary-2-linear",
        Rotary4AxisSim => "rotary-4-axis-sim",
        SlotUndercut => "slot-undercut",
        Dovetail => "dovetail",
    }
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

define_step_param! {
    /// Single-fault invalid domain parameter kind verified for explicit parse-error rejection.
    pub enum InvalidCamParamKind {
        StockAnchor => "stock-anchor",
        HeightExpression => "height-expression",
        CutterKind => "cutter-kind",
        NonPositiveRpm => "non-positive-rpm",
    }

    /// Single-fault invalid simulation metrology query class.
    pub enum SimMetrologyFault {
        UnsimulatedSetup => "unsimulated-setup",
        OutOfRangeSetupIndex => "out-of-range-setup-index",
    }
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

define_step_param! {
    /// Single-fault invalid simulated-stock caliper query class.
    pub enum StockCaliperFault {
        UnsimulatedSetup => "unsimulated-setup",
        ZeroLengthRay => "zero-length-ray",
        OutOfRangeSetupIndex => "out-of-range-setup-index",
    }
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
