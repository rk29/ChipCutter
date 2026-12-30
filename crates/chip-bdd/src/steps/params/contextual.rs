//! Strictly `kebab-case` closed-set [`StepParam`] domain enums for composable contextual BDD
//! `Given` step templates (contextual composition, per the behavior testing rules).
//!
//! Every enum is registered via [`StepRegistry::register_param`] so `validate_templates()`
//! mechanically enforces `^[a-z0-9]+(-[a-z0-9]+)*$` tokens globally with zero unused variants.

use chip_cam::OperationKind;

use crate::{
    builders::world_context::{
        ContextCutterClass, ContextFaultSpec, ContextFixtureSpec, ContextKeepoutSpec,
        ContextMachineClass, ContextSetupKind, ContextStockPreset,
    },
    context::ModelArchetype,
    registry::StepRegistry,
    template::StepParam,
};

/// Registers every contextual `kebab-case` [`StepParam`] domain enum on `reg`.
pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ModelArchetype>();
    reg.register_param::<SetupKind>();
    reg.register_param::<StockPreset>();
    reg.register_param::<CutterClass>();
    reg.register_param::<CamOpKind>();
    reg.register_param::<BoundaryMode>();
    reg.register_param::<BoundaryContainmentModifier>();
    reg.register_param::<BoundaryRegionModifier>();
    reg.register_param::<Adaptive3DRoughingModifier>();
    reg.register_param::<WaterlinePassModifier>();
    reg.register_param::<FinishingPassModifier>();
    reg.register_param::<PocketBoundaryModifier>();
    reg.register_param::<PocketStrategyModifier>();
    reg.register_param::<PocketFinishAndRestModifier>();
    reg.register_param::<ContourAndAllowanceModifier>();
    reg.register_param::<VCarveAndSetupRegionModifier>();
    reg.register_param::<DrillingThreadingModifier>();
    reg.register_param::<UndercutDeburrModifier>();
    reg.register_param::<GrooveAndDovetailModifier>();
    reg.register_param::<RotaryIndexedModifier>();
    reg.register_param::<RotaryWrappedModifier>();
    reg.register_param::<CavityEntryMode>();
    reg.register_param::<FixturePreset>();
    reg.register_param::<KeepoutPreset>();
    reg.register_param::<MachineClass>();
    reg.register_param::<SimFaultMode>();
}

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
        "pocketed-plate",
        "through-hole-plate",
        "deep-bore-plate",
        "threaded-bore-plate",
        "stepped-boss-plate",
        "curved-dome",
        "bossed-curved-plate",
        "overhanging-roof",
        "stepped-shelf-wall",
        "overhanging-t-flange",
        "tall-overhanging-t-flange",
        "overhanging-bridge",
        "prismatic-bracket",
        "overhang-flange",
        "sloped-overhanging-wall",
        "filleted-pocket-plate",
        "deep-filleted-pocket-plate",
        "rotary-shaft",
        "helical-flute-shaft",
        "lobed-rotary-shaft",
        "rotary-square-bar",
        "box-crankshaft",
        "eccentric-crankshaft",
        "eccentric-void-shaft",
        "u-channel-bracket",
        "stubbed-rotary-flat-bar",
        "stepped-sloped-dome",
        "closed-cavity-mold",
        "dual-boss-plate",
        "torus-cone-fillet-housing",
        "cylindrical-boss",
    ];

    fn parse(token: &str) -> Option<Self> {
        Self::from_kebab_str(token)
    }
}

define_step_param! {
    /// Axis/workflow kind for contextual setup steps.
    pub enum SetupKind {
        ThreeAxis => "3-axis",
        Pure2D => "pure-2d",
        FourAxisRotary => "4-axis-rotary",
        TwoLinearPlusRotary => "2-linear-plus-rotary",
        Indexed3Plus1 => "indexed-3-plus-1",
    }
}

impl SetupKind {
    #[must_use]
    pub const fn to_context(self) -> ContextSetupKind {
        match self {
            Self::ThreeAxis => ContextSetupKind::ThreeAxis,
            Self::Pure2D => ContextSetupKind::Pure2D,
            Self::FourAxisRotary => ContextSetupKind::FourAxisRotary,
            Self::TwoLinearPlusRotary => ContextSetupKind::TwoLinearPlusRotary,
            Self::Indexed3Plus1 => ContextSetupKind::Indexed3Plus1,
        }
    }
}

define_step_param! {
    /// Auto-sized stock geometry preset for contextual setup steps.
    pub enum StockPreset {
        RectangularBox => "rectangular-box",
        ExtendedRectangularBox => "extended-rectangular-box",
        FacingAllowanceBox => "facing-allowance-box",
        ExactModelBox => "exact-model-box",
        Cylindrical => "cylindrical",
        DeepRectangularBox => "deep-rectangular-box",
        RectangularBoxRotary => "rectangular-box-rotary",
        TwoSidedAllowanceBox => "two-sided-allowance-box",
        Flipped180CarryoverBox => "flipped-180-carryover-box",
        Indexed90CarryoverBox => "indexed-90-carryover-box",
        CarryoverBox => "carryover-box",
        OversizedForMachineTravel => "oversized-for-machine-travel",
        FixturePlateBox => "fixture-plate-box",
        FixturePlateFlipBox => "fixture-plate-flip-box",
        ViseCapacityBox => "vise-capacity-box",
        OversizedViseBox => "oversized-vise-box",
        ThroughCutBox => "through-cut-box",
        RiserBlockBox => "riser-block-box",
        CylindricalBarX => "cylindrical-bar-x",
        ArbitraryOrientationBox => "arbitrary-orientation-box",
    }
}

impl StockPreset {
    #[must_use]
    pub const fn to_context(self) -> ContextStockPreset {
        match self {
            Self::RectangularBox => ContextStockPreset::RectangularBox,
            Self::ExtendedRectangularBox => ContextStockPreset::ExtendedRectangularBox,
            Self::FacingAllowanceBox => ContextStockPreset::FacingAllowanceBox,
            Self::ExactModelBox => ContextStockPreset::ExactModelBox,
            Self::Cylindrical => ContextStockPreset::Cylindrical,
            Self::DeepRectangularBox => ContextStockPreset::DeepRectangularBox,
            Self::RectangularBoxRotary => ContextStockPreset::RectangularBoxRotary,
            Self::TwoSidedAllowanceBox => ContextStockPreset::TwoSidedAllowanceBox,
            Self::Flipped180CarryoverBox => ContextStockPreset::Flipped180CarryoverBox,
            Self::Indexed90CarryoverBox => ContextStockPreset::Indexed90CarryoverBox,
            Self::CarryoverBox => ContextStockPreset::CarryoverBox,
            Self::OversizedForMachineTravel => ContextStockPreset::OversizedForMachineTravel,
            Self::FixturePlateBox => ContextStockPreset::FixturePlateBox,
            Self::FixturePlateFlipBox => ContextStockPreset::FixturePlateFlipBox,
            Self::ViseCapacityBox => ContextStockPreset::ViseCapacityBox,
            Self::OversizedViseBox => ContextStockPreset::OversizedViseBox,
            Self::ThroughCutBox => ContextStockPreset::ThroughCutBox,
            Self::RiserBlockBox => ContextStockPreset::RiserBlockBox,
            Self::CylindricalBarX => ContextStockPreset::CylindricalBarX,
            Self::ArbitraryOrientationBox => ContextStockPreset::ArbitraryOrientationBox,
        }
    }
}

define_step_param! {
    /// Semantic cutter equivalence class for contextual operation steps.
    pub enum CutterClass {
        FlatEndmill => "flat-endmill",
        BullNose => "bull-nose",
        BallNose => "ball-nose",
        SmallerBallNose => "smaller-ball-nose",
        ChamferMill => "chamfer-mill",
        VBit => "v-bit",
        TwistDrill => "twist-drill",
        LargerTwistDrill => "larger-twist-drill",
        ThreadMill => "thread-mill",
        PitchMismatchedThreadMill => "pitch-mismatched-thread-mill",
        OversizedThreadMill => "oversized-thread-mill",
        Lollipop => "lollipop",
        SlotMill => "slot-mill",
        WideNeckSlotMill => "wide-neck-slot-mill",
        DovetailCutter => "dovetail-cutter",
        MismatchedAngleDovetailCutter => "mismatched-angle-dovetail-cutter",
        LargerFlatEndmill => "larger-flat-endmill",
        SmallerFlatEndmill => "smaller-flat-endmill",
        ShortStickoutEndmill => "short-stickout-endmill",
        ShortFluteEndmill => "short-flute-endmill",
        ReducedFluteWiderShank => "reduced-flute-wider-shank",
        LimitedStickout => "limited-stickout",
        FaceMill => "face-mill",
        SpotDrill => "spot-drill",
    }
}

impl CutterClass {
    #[must_use]
    pub const fn to_context(self) -> ContextCutterClass {
        match self {
            Self::FlatEndmill => ContextCutterClass::FlatEndmill,
            Self::BullNose => ContextCutterClass::BullNose,
            Self::BallNose => ContextCutterClass::BallEndmill,
            Self::SmallerBallNose => ContextCutterClass::SmallerBallEndmill,
            Self::ChamferMill => ContextCutterClass::ChamferMill,
            Self::VBit => ContextCutterClass::VBit,
            Self::TwistDrill => ContextCutterClass::TwistDrill,
            Self::LargerTwistDrill => ContextCutterClass::LargerTwistDrill,
            Self::ThreadMill => ContextCutterClass::ThreadMill,
            Self::PitchMismatchedThreadMill => ContextCutterClass::PitchMismatchedThreadMill,
            Self::OversizedThreadMill => ContextCutterClass::OversizedThreadMill,
            Self::Lollipop => ContextCutterClass::Lollipop,
            Self::SlotMill => ContextCutterClass::SlotMill,
            Self::WideNeckSlotMill => ContextCutterClass::WideNeckSlotMill,
            Self::DovetailCutter => ContextCutterClass::DovetailCutter,
            Self::MismatchedAngleDovetailCutter => {
                ContextCutterClass::MismatchedAngleDovetailCutter
            }
            Self::LargerFlatEndmill => ContextCutterClass::LargerFlatEndmill,
            Self::SmallerFlatEndmill => ContextCutterClass::SmallerFlatEndmill,
            Self::ShortStickoutEndmill => ContextCutterClass::ShortStickoutEndmill,
            Self::ShortFluteEndmill => ContextCutterClass::ShortFluteEndmill,
            Self::ReducedFluteWiderShank => ContextCutterClass::ReducedFluteWiderShank,
            Self::LimitedStickout => ContextCutterClass::LimitedStickout,
            Self::FaceMill => ContextCutterClass::FaceMill,
            Self::SpotDrill => ContextCutterClass::SpotDrill,
        }
    }
}

define_step_param! {
    /// CAM operation strategy kind for contextual operation steps.
    pub enum CamOpKind {
        Parallel3D => "3d-parallel",
        Scallop3D => "3d-scallop",
        Pencil3D => "3d-pencil",
        Adaptive3D => "3d-adaptive",
        Waterline3D => "3d-waterline",
        Facing => "facing",
        Undercut3D => "3d-undercut",
        SlotUndercut => "slot-undercut",
        Dovetail => "dovetail",
        Deburr3D => "3d-edge-deburring",
        Pocket2D => "2d-pocket",
        Adaptive2D => "2d-adaptive",
        Contour2D => "2d-contour",
        Drilling => "drilling",
        HelicalBore => "helical-bore",
        HelicalThreadMill => "helical-thread-mill",
        EdgeChamfer => "edge-chamfer",
        CurveTrace => "curve-trace",
        VCarve => "v-carve",
        Rotary2Linear => "rotary-2-linear",
        Rotary4AxisSim => "rotary-4-axis-sim",
        RotaryWrap => "rotary-wrap",
    }
}

impl CamOpKind {
    #[must_use]
    pub const fn operation_kind(self) -> OperationKind {
        match self {
            Self::Parallel3D => OperationKind::Parallel3D,
            Self::Scallop3D => OperationKind::Scallop3D,
            Self::Pencil3D => OperationKind::Pencil3D,
            Self::Adaptive3D => OperationKind::Adaptive3D,
            Self::Waterline3D => OperationKind::Waterline3D,
            Self::Facing => OperationKind::Facing,
            Self::Undercut3D => OperationKind::Undercut3D,
            Self::SlotUndercut => OperationKind::SlotUndercut,
            Self::Dovetail => OperationKind::Dovetail,
            Self::Deburr3D => OperationKind::Deburr3D,
            Self::Pocket2D | Self::Adaptive2D | Self::RotaryWrap => OperationKind::Pocket2D,
            Self::Contour2D => OperationKind::Contour2D,
            Self::Drilling | Self::HelicalBore => OperationKind::DrillBore,
            Self::HelicalThreadMill => OperationKind::ThreadMill,
            Self::EdgeChamfer | Self::CurveTrace => OperationKind::ChamferTrace,
            Self::VCarve => OperationKind::VCarve,
            Self::Rotary2Linear => OperationKind::Rotary2Linear,
            Self::Rotary4AxisSim => OperationKind::Rotary4AxisSim,
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Parallel3D => "3D Parallel",
            Self::Scallop3D => "3D Scallop",
            Self::Pencil3D => "3D Pencil",
            Self::Adaptive3D => "3D Adaptive",
            Self::Waterline3D => "3D Waterline",
            Self::Facing => "Facing",
            Self::Undercut3D => "3D Undercut",
            Self::SlotUndercut => "T-Slot Undercut",
            Self::Dovetail => "Dovetail Undercut",
            Self::Deburr3D => "3D Edge Deburring",
            Self::Pocket2D => "2D Pocket",
            Self::Adaptive2D => "2D Adaptive",
            Self::Contour2D => "2D Contour",
            Self::Drilling => "Drilling",
            Self::HelicalBore => "Helical Bore",
            Self::HelicalThreadMill => "Helical Thread Mill",
            Self::EdgeChamfer => "Edge Chamfer",
            Self::CurveTrace => "Curve Trace",
            Self::VCarve => "V-Carve",
            Self::Rotary2Linear => "Rotary 2-Linear",
            Self::Rotary4AxisSim => "Simultaneous 4-Axis",
            Self::RotaryWrap => "Rotary Wrap",
        }
    }
}

define_step_param! {
    /// 3D machining boundary mode applied to the active contextual operation.
    pub enum BoundaryMode {
        StockBox => "stock-box",
        ModelSilhouette => "model-silhouette",
        ModelBoundingBox => "model-bounding-box",
        SelectedRegion => "selected-region",
    }

    /// Boundary containment and offset modifier applied to the active operation.
    pub enum BoundaryContainmentModifier {
        ToolInside => "tool-inside",
        ToolCenter => "tool-center",
        ToolOutside => "tool-outside",
        NegativeOffset => "negative-offset",
        NoContours => "no-contours",
        SignedPerSideOffsets => "signed-per-side-offsets",
        CollapsedNegativeOffsets => "collapsed-negative-offsets",
    }

    /// Boundary silhouette hole-filling or selected-region geometry modifier.
    pub enum BoundaryRegionModifier {
        FilledThroughHoles => "filled-through-holes",
        UnfilledThroughHoles => "unfilled-through-holes",
        HalfPartRegion => "half-part-region",
        LShapedDeckAroundBoss => "l-shaped-deck-around-boss",
        InsetBossRegion => "inset-boss-region",
    }

    /// 3D Adaptive roughing pass modifier applied to the active contextual operation.
    pub enum Adaptive3DRoughingModifier {
        CoarseOnlyNoFlatsAdaptive3D => "coarse-only-no-flats-adaptive-3d",
        FineStepupAndDetectFlatsAdaptive3D => "fine-stepup-and-detect-flats-adaptive-3d",
        EnclosedCavityHelicalFullClearance => "enclosed-cavity-helical-full-clearance",
        FullClearingAdaptive3D => "full-clearing-adaptive-3d",
        AnalyticalPreviousToolRestAdaptive3D => "analytical-previous-tool-rest-adaptive-3d",
    }

    /// 3D Waterline stepdown, slope, and ordering pass modifier.
    pub enum WaterlinePassModifier {
        UniformStepdownNoFlats => "uniform-stepdown-no-flats-waterline",
        AdaptiveCuspAndDetectFlats => "adaptive-cusp-and-detect-flats-waterline",
        UniformEvenStepdown => "uniform-even-stepdown-waterline",
        UniformUnevenStepdown => "uniform-uneven-stepdown-waterline",
        SteepWallsOnly => "steep-walls-only-waterline",
        ExcludedSlopeBand => "excluded-slope-band-waterline",
        ByLevelClimb => "by-level-climb-waterline",
        ByDepthRegionConventional => "by-depth-region-conventional-waterline",
    }

    /// 3D surface finishing, gouge-tolerance, lifecycle, and feed-optimization pass modifier.
    pub enum FinishingPassModifier {
        WaterlineRampedWithStockAllowance => "waterline-ramped-with-stock-allowance",
        PositiveGougeTolerance => "positive-gouge-tolerance",
        LifecyclePregeneratedExtra => "lifecycle-pregenerated-extra",
        CornerAndConcaveArcPocket => "corner-and-concave-arc-pocket",
        AggressiveLowPowerCut => "aggressive-low-power-cut",
        PencilValleyCleanupFromReference => "pencil-valley-cleanup-from-reference",
        ParallelCrossPassOneWayClimbSlope => "parallel-cross-pass-one-way-climb-slope",
        ScallopConstantCuspInsideOut => "scallop-constant-cusp-inside-out",
    }

    /// 2D pocket outer-boundary, boss, and cavity geometry pass modifier.
    pub enum PocketBoundaryModifier {
        ClosedOuterBoundary => "closed-outer-boundary",
        OpenOuterBoundary => "open-outer-boundary",
        InsideOutIslandSliver => "inside-out-island-sliver",
        EnclosedHelicalPocket => "enclosed-helical-pocket",
        OutsideBossToStock => "outside-boss-to-stock",
        UndersizedNarrowPocket => "undersized-narrow-pocket",
        WideInsideOutPocket => "wide-inside-out-pocket",
        SharpCornerPocket => "sharp-corner-pocket",
    }

    /// 2D pocket clearing pattern and adaptive engagement strategy modifier.
    pub enum PocketStrategyModifier {
        OpenChannelContourParallel => "open-channel-contour-parallel",
        OpenChannelZigZag => "open-channel-zig-zag",
        OpenChannelAdaptive => "open-channel-adaptive",
        ZigZagAxisAlignedPocket => "zig-zag-axis-aligned-pocket",
        ZigZagAngledPocket => "zig-zag-angled-pocket",
        AdaptiveClimbWithChipThinning => "adaptive-climb-with-chip-thinning",
        AdaptiveConventionalWithoutChipThinning => "adaptive-conventional-without-chip-thinning",
        AdaptiveBothWaysWithMicroLift => "adaptive-both-ways-with-micro-lift",
    }

    /// 2D pocket wall-finishing, multi-depth retract, rest-machining, and edge-case modifier.
    pub enum PocketFinishAndRestModifier {
        PocketWithWallFinishLeadsAndAllowance => "pocket-with-wall-finish-leads-and-allowance",
        PocketWithoutWallFinish => "pocket-without-wall-finish",
        EvenStepdownMinimumRetractPocket => "even-stepdown-minimum-retract-pocket",
        UnevenStepdownFullClearancePocket => "uneven-stepdown-full-clearance-pocket",
        AnalyticalPreviousToolRestPocket => "analytical-previous-tool-rest-pocket",
        EmptySelectionPocket => "empty-selection-pocket",
        OversizedStepoverPocket => "oversized-stepover-pocket",
    }

    /// 2D contour profile, seam-tab, open-chain extension, and stock-to-leave/rest pass modifier.
    pub enum ContourAndAllowanceModifier {
        RadialStockToLeave => "radial-stock-to-leave",
        RestMachiningFromPrevious => "rest-machining-from-previous",
        OpenChainTangentialExtension => "open-chain-tangential-extension",
        ClipToStockBounds => "clip-to-stock-bounds",
        OuterPerimeterProfile => "outer-perimeter-profile",
        RoughingAndFinishingPasses => "roughing-and-finishing-passes",
        AutomaticSeamTabs => "automatic-seam-tabs",
        AcuteCornerContour => "acute-corner-contour",
    }

    /// V-Carve clearing/inlay, fixture-avoidance clearance, and setup/post pocket region modifier.
    pub enum VCarveAndSetupRegionModifier {
        FixtureAvoidanceClearance => "fixture-avoidance-clearance",
        TwoStageFlatClearing => "two-stage-flat-clearing",
        MaleInlayPlug => "male-inlay-plug",
        SharedFacePocketRegion => "shared-face-pocket-region",
        TwoZoneAcrossStockPockets => "two-zone-across-stock-pockets",
        CentralThroughCutPocket => "central-through-cut-pocket",
    }

    /// Drilling, helical boring, and helical thread-milling pass modifier.
    pub enum DrillingThreadingModifier {
        DeepPeckBreakthrough => "deep-peck-breakthrough",
        ChipBreakingBreakthrough => "chip-breaking-breakthrough",
        InnerArcFeedAndChipClear => "inner-arc-feed-and-chip-clear",
        CenterlineFeedCompensation => "centerline-feed-compensation",
        PilotHoleThroughPlate => "pilot-hole-through-plate",
        PreDrilledInternalThread => "pre-drilled-internal-thread",
        ThreadMillFaultTarget => "thread-mill-fault-target",
        LeftHandMultiPassSpringMetricThread => "left-hand-multi-pass-spring-metric-thread",
    }

    /// 3D edge deburring, lollipop neck clearance, and open/back-chamfer undercut pass modifier.
    pub enum UndercutDeburrModifier {
        ShelfWallClearance => "shelf-wall-clearance",
        OpenEndedUndercut => "open-ended-undercut",
        UndersideBackChamfer => "underside-back-chamfer",
        AutoDetectSharpUpperEdges => "auto-detect-sharp-upper-edges",
        PositiveNeckClearance => "positive-neck-clearance",
        MissingPreslotUndercut => "missing-preslot-undercut",
        MultiPassSpringDeburrExtensions => "multi-pass-spring-deburr-extensions",
        CuspDrivenUndercutLeadoutClearance => "cusp-driven-undercut-leadout-clearance",
    }

    /// T-slot, keyway, side-groove, and external dovetail undercut pass modifier.
    pub enum GrooveAndDovetailModifier {
        OverhangingRoofTslotUndercut => "overhanging-roof-tslot-undercut",
        KeywayEntryBoreCenter => "keyway-entry-bore-center",
        SideGrooveUndercut => "side-groove-undercut",
        ExternalDovetailRail => "external-dovetail-rail",
    }

    /// Indexed 3+1 rotary angle, axial sector, multi-flat, and turning metrology pass modifier.
    pub enum RotaryIndexedModifier {
        ExplicitAxialSectorTowardChuck => "explicit-axial-sector-toward-chuck",
        IndexedInitialAngle => "indexed-initial-angle",
        IndexedRestCarryoverAngle => "indexed-rest-carryover-angle",
        InvertedAngularSpan => "inverted-angular-span",
        IndexedFourShaftFlats => "indexed-four-shaft-flats",
        IndexedOpenFlatPreservingStubs => "indexed-open-flat-preserving-stubs",
        RotaryTurningMetrology => "rotary-turning-metrology",
    }

    /// Continuous 4th-axis wrapped, cusp-height, and eccentric rotary pass modifier.
    pub enum RotaryWrappedModifier {
        WrappedChuckIntrusion => "wrapped-chuck-intrusion",
        WrappedCylindricalPocket => "wrapped-cylindrical-pocket",
        Over360WrappedContour => "over-360-wrapped-contour",
        CuspHeightRotaryFinishing => "cusp-height-rotary-finishing",
        EccentricMultiDepthRoughing => "eccentric-multi-depth-roughing",
        EccentricAutoTiltFinishing => "eccentric-auto-tilt-finishing",
        WrappedCylindricalSketchPocket => "wrapped-cylindrical-sketch-pocket",
    }

    /// Closed-cavity Z entry mode selected by contextual 2D pocket operation steps.
    pub enum CavityEntryMode {
        LinearRamp => "linear-ramp",
        DirectPlunge => "direct-plunge",
        PreDrilled => "pre-drilled",
        NarrowSlotHelicalFallback => "narrow-slot-helical-fallback",
    }

    /// Workholding fixture preset attached to the active contextual setup.
    pub enum FixturePreset {
        WorkholdingClampOverlappingCut => "workholding-clamp-overlapping-cut",
        WorkholdingClampWithClearance => "workholding-clamp-with-clearance",
        SpoilboardWithAllowedOvercut => "spoilboard-with-allowed-overcut",
        RotaryChuckKeepout => "rotary-chuck-keepout",
        RotaryChuckAndTailstock => "rotary-chuck-and-tailstock",
        BridgeToeClampAcrossRapids => "bridge-toe-clamp-across-rapids",
        TopSideIndexedClamp => "top-side-indexed-clamp",
    }
}

impl FixturePreset {
    #[must_use]
    pub const fn to_context(self) -> ContextFixtureSpec {
        match self {
            Self::WorkholdingClampOverlappingCut => {
                ContextFixtureSpec::WorkholdingClampOverlappingCut
            }
            Self::WorkholdingClampWithClearance => {
                ContextFixtureSpec::WorkholdingClampWithClearance
            }
            Self::SpoilboardWithAllowedOvercut => ContextFixtureSpec::SpoilboardWithAllowedOvercut,
            Self::RotaryChuckKeepout => ContextFixtureSpec::RotaryChuckKeepout,
            Self::RotaryChuckAndTailstock => ContextFixtureSpec::RotaryChuckAndTailstock,
            Self::BridgeToeClampAcrossRapids => ContextFixtureSpec::BridgeToeClampAcrossRapids,
            Self::TopSideIndexedClamp => ContextFixtureSpec::TopSideIndexedClamp,
        }
    }
}

define_step_param! {
    /// Reusable or operation-scoped keep-out region preset attached to the active contextual setup.
    pub enum KeepoutPreset {
        PositiveClearanceReusable => "positive-clearance-reusable",
        BareReusable => "bare-reusable",
        FullMachiningArea => "full-machining-area",
        RotaryAxialCenterBand => "rotary-axial-center-band",
        SketchedPartialAvoidance => "sketched-partial-avoidance",
    }
}

impl KeepoutPreset {
    #[must_use]
    pub const fn to_context(self) -> ContextKeepoutSpec {
        match self {
            Self::PositiveClearanceReusable => ContextKeepoutSpec::PositiveClearanceReusable,
            Self::BareReusable => ContextKeepoutSpec::BareReusable,
            Self::FullMachiningArea => ContextKeepoutSpec::FullMachiningArea,
            Self::RotaryAxialCenterBand => ContextKeepoutSpec::RotaryAxialCenterBand,
            Self::SketchedPartialAvoidance => ContextKeepoutSpec::SketchedPartialAvoidance,
        }
    }
}

define_step_param! {
    /// Semantic machine profile equivalence class targeted by contextual setup/post scenarios.
    pub enum MachineClass {
        AtcCapable => "atc-capable",
        SplitByTool => "split-by-tool",
        FourAxisRotary => "4-axis-rotary",
        CompactTravelLimit => "compact-travel-limit",
    }
}

impl MachineClass {
    #[must_use]
    pub const fn to_context(self) -> ContextMachineClass {
        match self {
            Self::AtcCapable => ContextMachineClass::AtcCapable,
            Self::SplitByTool => ContextMachineClass::SplitByTool,
            Self::FourAxisRotary => ContextMachineClass::FourAxisRotary,
            Self::CompactTravelLimit => ContextMachineClass::CompactTravelLimit,
        }
    }
}

define_step_param! {
    /// Intentional machining fault mode injected on the active contextual operation for simulation
    /// crash/gouge verification.
    pub enum SimFaultMode {
        RapidBelowStockTop => "rapid-below-stock-top",
        OverTolerancePartGouge => "over-tolerance-part-gouge",
        ShortStickoutDeepPocket => "short-stickout-deep-pocket",
        ExceedingFluteDepth => "exceeding-flute-depth",
    }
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
