//! Strictly `kebab-case` closed-set [`StepParam`] domain enums for composable contextual BDD
//! `Given` step templates (`Phase 40`, Rule 1 & Rule 4).
//!
//! Every enum sets `REQUIRE_KEBAB_CASE = true` and is registered via
//! [`StepRegistry::register_kebab_param`] so `validate_templates()` mechanically enforces
//! `^[a-z0-9]+(-[a-z0-9]+)*$` tokens with zero unused variants.

use chip_cam::OperationKind;

use crate::{
    builders::world_context::{
        ContextCutterClass, ContextFaultSpec, ContextFixtureSpec, ContextSetupKind,
        ContextStockPreset,
    },
    context::ModelArchetype,
    registry::StepRegistry,
    template::StepParam,
};

/// Registers every contextual `kebab-case` [`StepParam`] domain enum on `reg`.
pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_kebab_param::<ModelArchetype>();
    reg.register_kebab_param::<SetupKind>();
    reg.register_kebab_param::<StockPreset>();
    reg.register_kebab_param::<CutterClass>();
    reg.register_kebab_param::<CamOpKind>();
    reg.register_kebab_param::<BoundaryMode>();
    reg.register_kebab_param::<BoundaryModifier>();
    reg.register_kebab_param::<OpPassModifier>();
    reg.register_kebab_param::<FixturePreset>();
    reg.register_kebab_param::<SimFaultMode>();
}

// ── ModelArchetype ───────────────────────────────────────────────────────────────────────────────

impl StepParam for ModelArchetype {
    const TYPE_NAME: &'static str = "ModelArchetype";
    const VARIANTS: &'static [&'static str] = &[
        "circular-dome",
        "hollow-ring",
        "concave-waisted",
        "overhanging-wall",
        "machined-plate",
        "l-shaped-raised-boss",
        "pocketed-plate-with-island",
        "prismatic-block",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        Self::from_kebab_str(token)
    }
}

// ── SetupKind ────────────────────────────────────────────────────────────────────────────────────

/// Axis/workflow kind for contextual setup steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupKind {
    ThreeAxis,
    Pure2D,
}

impl SetupKind {
    #[must_use]
    pub const fn to_context(self) -> ContextSetupKind {
        match self {
            Self::ThreeAxis => ContextSetupKind::ThreeAxis,
            Self::Pure2D => ContextSetupKind::Pure2D,
        }
    }
}

impl StepParam for SetupKind {
    const TYPE_NAME: &'static str = "SetupKind";
    const VARIANTS: &'static [&'static str] = &["3-axis", "pure-2d"];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "3-axis" => Some(Self::ThreeAxis),
            "pure-2d" => Some(Self::Pure2D),
            _ => None,
        }
    }
}

// ── StockPreset ──────────────────────────────────────────────────────────────────────────────────

/// Auto-sized stock geometry preset for contextual setup steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockPreset {
    RectangularBox,
    ExtendedRectangularBox,
    ExactModelBox,
    Cylindrical,
    DeepRectangularBox,
}

impl StockPreset {
    #[must_use]
    pub const fn to_context(self) -> ContextStockPreset {
        match self {
            Self::RectangularBox => ContextStockPreset::RectangularBox,
            Self::ExtendedRectangularBox => ContextStockPreset::ExtendedRectangularBox,
            Self::ExactModelBox => ContextStockPreset::ExactModelBox,
            Self::Cylindrical => ContextStockPreset::Cylindrical,
            Self::DeepRectangularBox => ContextStockPreset::DeepRectangularBox,
        }
    }
}

impl StepParam for StockPreset {
    const TYPE_NAME: &'static str = "StockPreset";
    const VARIANTS: &'static [&'static str] = &[
        "rectangular-box",
        "extended-rectangular-box",
        "exact-model-box",
        "cylindrical",
        "deep-rectangular-box",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rectangular-box" => Some(Self::RectangularBox),
            "extended-rectangular-box" => Some(Self::ExtendedRectangularBox),
            "exact-model-box" => Some(Self::ExactModelBox),
            "cylindrical" => Some(Self::Cylindrical),
            "deep-rectangular-box" => Some(Self::DeepRectangularBox),
            _ => None,
        }
    }
}

// ── CutterClass ──────────────────────────────────────────────────────────────────────────────────

/// Semantic cutter equivalence class for contextual operation steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutterClass {
    Lollipop,
    LargerFlatEndmill,
    SmallerFlatEndmill,
    ShortStickoutEndmill,
    ShortFluteEndmill,
}

impl CutterClass {
    #[must_use]
    pub const fn to_context(self) -> ContextCutterClass {
        match self {
            Self::Lollipop => ContextCutterClass::Lollipop,
            Self::LargerFlatEndmill => ContextCutterClass::LargerFlatEndmill,
            Self::SmallerFlatEndmill => ContextCutterClass::SmallerFlatEndmill,
            Self::ShortStickoutEndmill => ContextCutterClass::ShortStickoutEndmill,
            Self::ShortFluteEndmill => ContextCutterClass::ShortFluteEndmill,
        }
    }
}

impl StepParam for CutterClass {
    const TYPE_NAME: &'static str = "CutterClass";
    const VARIANTS: &'static [&'static str] = &[
        "lollipop",
        "larger-flat-endmill",
        "smaller-flat-endmill",
        "short-stickout-endmill",
        "short-flute-endmill",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "lollipop" => Some(Self::Lollipop),
            "larger-flat-endmill" => Some(Self::LargerFlatEndmill),
            "smaller-flat-endmill" => Some(Self::SmallerFlatEndmill),
            "short-stickout-endmill" => Some(Self::ShortStickoutEndmill),
            "short-flute-endmill" => Some(Self::ShortFluteEndmill),
            _ => None,
        }
    }
}

// ── CamOpKind ────────────────────────────────────────────────────────────────────────────────────

/// CAM operation strategy kind for contextual operation steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CamOpKind {
    Parallel3D,
    Scallop3D,
    Adaptive3D,
    Facing,
    Undercut3D,
    Deburr3D,
    Pocket2D,
    Adaptive2D,
    Contour2D,
}

impl CamOpKind {
    #[must_use]
    pub const fn operation_kind(self) -> OperationKind {
        match self {
            Self::Parallel3D => OperationKind::Parallel3D,
            Self::Scallop3D => OperationKind::Scallop3D,
            Self::Adaptive3D => OperationKind::Adaptive3D,
            Self::Facing => OperationKind::Facing,
            Self::Undercut3D => OperationKind::Undercut3D,
            Self::Deburr3D => OperationKind::Deburr3D,
            Self::Pocket2D | Self::Adaptive2D => OperationKind::Pocket2D,
            Self::Contour2D => OperationKind::Contour2D,
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Parallel3D => "3D Parallel",
            Self::Scallop3D => "3D Scallop",
            Self::Adaptive3D => "3D Adaptive",
            Self::Facing => "Facing",
            Self::Undercut3D => "3D Undercut",
            Self::Deburr3D => "3D Edge Deburring",
            Self::Pocket2D => "2D Pocket",
            Self::Adaptive2D => "2D Adaptive",
            Self::Contour2D => "2D Contour",
        }
    }
}

impl StepParam for CamOpKind {
    const TYPE_NAME: &'static str = "CamOpKind";
    const VARIANTS: &'static [&'static str] = &[
        "3d-parallel",
        "3d-scallop",
        "3d-adaptive",
        "facing",
        "3d-undercut",
        "3d-edge-deburring",
        "2d-pocket",
        "2d-adaptive",
        "2d-contour",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "3d-parallel" => Some(Self::Parallel3D),
            "3d-scallop" => Some(Self::Scallop3D),
            "3d-adaptive" => Some(Self::Adaptive3D),
            "facing" => Some(Self::Facing),
            "3d-undercut" => Some(Self::Undercut3D),
            "3d-edge-deburring" => Some(Self::Deburr3D),
            "2d-pocket" => Some(Self::Pocket2D),
            "2d-adaptive" => Some(Self::Adaptive2D),
            "2d-contour" => Some(Self::Contour2D),
            _ => None,
        }
    }
}

// ── BoundaryMode ─────────────────────────────────────────────────────────────────────────────────

/// 3D machining boundary mode applied to the active contextual operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryMode {
    StockBox,
    ModelSilhouette,
    ModelBoundingBox,
    SelectedRegion,
    FullPart,
}

impl StepParam for BoundaryMode {
    const TYPE_NAME: &'static str = "BoundaryMode";
    const VARIANTS: &'static [&'static str] = &[
        "stock-box",
        "model-silhouette",
        "model-bounding-box",
        "selected-region",
        "full-part",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-box" => Some(Self::StockBox),
            "model-silhouette" => Some(Self::ModelSilhouette),
            "model-bounding-box" => Some(Self::ModelBoundingBox),
            "selected-region" => Some(Self::SelectedRegion),
            "full-part" => Some(Self::FullPart),
            _ => None,
        }
    }
}

// ── BoundaryModifier ─────────────────────────────────────────────────────────────────────────────

/// Contrasting boundary containment, offset, or region modifier applied to the active operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryModifier {
    ToolInside,
    ToolCenter,
    ToolOutside,
    NegativeOffset,
    NoContours,
    FilledThroughHoles,
    UnfilledThroughHoles,
    SignedPerSideOffsets,
    CollapsedNegativeOffsets,
    HalfPartRegion,
    LShapedDeckAroundBoss,
}

impl StepParam for BoundaryModifier {
    const TYPE_NAME: &'static str = "BoundaryModifier";
    const VARIANTS: &'static [&'static str] = &[
        "tool-inside",
        "tool-center",
        "tool-outside",
        "negative-offset",
        "no-contours",
        "filled-through-holes",
        "unfilled-through-holes",
        "signed-per-side-offsets",
        "collapsed-negative-offsets",
        "half-part-region",
        "l-shaped-deck-around-boss",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tool-inside" => Some(Self::ToolInside),
            "tool-center" => Some(Self::ToolCenter),
            "tool-outside" => Some(Self::ToolOutside),
            "negative-offset" => Some(Self::NegativeOffset),
            "no-contours" => Some(Self::NoContours),
            "filled-through-holes" => Some(Self::FilledThroughHoles),
            "unfilled-through-holes" => Some(Self::UnfilledThroughHoles),
            "signed-per-side-offsets" => Some(Self::SignedPerSideOffsets),
            "collapsed-negative-offsets" => Some(Self::CollapsedNegativeOffsets),
            "half-part-region" => Some(Self::HalfPartRegion),
            "l-shaped-deck-around-boss" => Some(Self::LShapedDeckAroundBoss),
            _ => None,
        }
    }
}

// ── OpPassModifier ───────────────────────────────────────────────────────────────────────────────

/// 2.5D operation pass/boundary behavior modifier applied to the active contextual operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpPassModifier {
    ClosedOuterBoundary,
    OpenOuterBoundary,
    InsideOutIslandSliver,
    RadialStockToLeave,
    RestMachiningFromPrevious,
    OpenChainTangentialExtension,
    ClipToStockBounds,
}

impl StepParam for OpPassModifier {
    const TYPE_NAME: &'static str = "OpPassModifier";
    const VARIANTS: &'static [&'static str] = &[
        "closed-outer-boundary",
        "open-outer-boundary",
        "inside-out-island-sliver",
        "radial-stock-to-leave",
        "rest-machining-from-previous",
        "open-chain-tangential-extension",
        "clip-to-stock-bounds",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "closed-outer-boundary" => Some(Self::ClosedOuterBoundary),
            "open-outer-boundary" => Some(Self::OpenOuterBoundary),
            "inside-out-island-sliver" => Some(Self::InsideOutIslandSliver),
            "radial-stock-to-leave" => Some(Self::RadialStockToLeave),
            "rest-machining-from-previous" => Some(Self::RestMachiningFromPrevious),
            "open-chain-tangential-extension" => Some(Self::OpenChainTangentialExtension),
            "clip-to-stock-bounds" => Some(Self::ClipToStockBounds),
            _ => None,
        }
    }
}

// ── FixturePreset ────────────────────────────────────────────────────────────────────────────────

/// Workholding fixture preset attached to the active contextual setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixturePreset {
    WorkholdingClampOverlappingCut,
    SpoilboardWithAllowedOvercut,
}

impl FixturePreset {
    #[must_use]
    pub const fn to_context(self) -> ContextFixtureSpec {
        match self {
            Self::WorkholdingClampOverlappingCut => {
                ContextFixtureSpec::WorkholdingClampOverlappingCut
            }
            Self::SpoilboardWithAllowedOvercut => ContextFixtureSpec::SpoilboardWithAllowedOvercut,
        }
    }
}

impl StepParam for FixturePreset {
    const TYPE_NAME: &'static str = "FixturePreset";
    const VARIANTS: &'static [&'static str] = &[
        "workholding-clamp-overlapping-cut",
        "spoilboard-with-allowed-overcut",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "workholding-clamp-overlapping-cut" => Some(Self::WorkholdingClampOverlappingCut),
            "spoilboard-with-allowed-overcut" => Some(Self::SpoilboardWithAllowedOvercut),
            _ => None,
        }
    }
}

// ── SimFaultMode ─────────────────────────────────────────────────────────────────────────────────

/// Intentional machining fault mode injected on the active contextual operation for simulation
/// crash/gouge verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimFaultMode {
    RapidBelowStockTop,
    OverTolerancePartGouge,
    ShortStickoutDeepPocket,
    ExceedingFluteDepth,
}

impl SimFaultMode {
    #[must_use]
    pub const fn to_context(self) -> ContextFaultSpec {
        match self {
            Self::RapidBelowStockTop => ContextFaultSpec::RapidBelowStockTop,
            Self::OverTolerancePartGouge => ContextFaultSpec::OverTolerancePartGouge,
            Self::ShortStickoutDeepPocket => ContextFaultSpec::ShortStickoutDeepPocket,
            Self::ExceedingFluteDepth => ContextFaultSpec::ExceedingFluteDepth,
        }
    }
}

impl StepParam for SimFaultMode {
    const TYPE_NAME: &'static str = "SimFaultMode";
    const VARIANTS: &'static [&'static str] = &[
        "rapid-below-stock-top",
        "over-tolerance-part-gouge",
        "short-stickout-deep-pocket",
        "exceeding-flute-depth",
    ];
    const REQUIRE_KEBAB_CASE: bool = true;

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rapid-below-stock-top" => Some(Self::RapidBelowStockTop),
            "over-tolerance-part-gouge" => Some(Self::OverTolerancePartGouge),
            "short-stickout-deep-pocket" => Some(Self::ShortStickoutDeepPocket),
            "exceeding-flute-depth" => Some(Self::ExceedingFluteDepth),
            _ => None,
        }
    }
}
