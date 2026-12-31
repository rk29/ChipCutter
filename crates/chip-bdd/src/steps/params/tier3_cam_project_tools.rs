//! Closed-set [`StepParam`] domain enums for Machinability Advisor auto-fixes, strategy validation
//! faults, extended CAM engineering modes, backplot header inference, project validation faults,
//! library drift detection, specialty cutter validation, material presets, thread tables, and
//! Fusion 360 imports.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<AdvisorFixKind>();
    reg.register_param::<StepoverFixStrategy>();
    reg.register_param::<UndercutValidationFault>();
    reg.register_param::<StrategyRotaryValidationFault>();
    reg.register_param::<ExtendedStrategyMode>();
    reg.register_param::<CamFeedRotaryStockMode>();
    reg.register_param::<BackplotStandardCutter>();
    reg.register_param::<BackplotSpecialtyCutter>();
    reg.register_param::<BackplotHeaderStockMode>();
    reg.register_param::<ProjectSetupValidationFault>();
    reg.register_param::<ProjectOpValidationFault>();
    reg.register_param::<LibraryDriftCutterKind>();
    reg.register_param::<MachineRotaryDriftKind>();
    reg.register_param::<CoreToolValidationFault>();
    reg.register_param::<SpecialtyToolValidationFault>();
    reg.register_param::<CutterConversionTarget>();
    reg.register_param::<WorkpieceMaterialFamily>();
    reg.register_param::<ThreadStandardCase>();
    reg.register_param::<FusionImportVariant>();
    reg.register_param::<SpecialtyCaliperCutter>();
}

define_step_param! {
    /// Deterministic 1-click Machinability Advisor fix variants.
    pub enum AdvisorFixKind {
        SetStepover => "set-stepover",
        SetCuttingFeed => "set-cutting-feed",
        SetRampFeed => "set-ramp-feed",
        SetPlungeFeed => "set-plunge-feed",
        DisableDeepBoreFinishPass => "disable-deep-bore-finish-pass",
        EnableBorePeckRetract => "enable-bore-peck-retract",
    }

    /// CAM strategy kinds verified under a 1-click stepover Machinability Advisor fix.
    pub enum StepoverFixStrategy {
        Facing => "facing",
        Contour2D => "contour-2d",
        Adaptive2D => "adaptive-2d",
        Adaptive3D => "adaptive-3d",
        Parallel3D => "parallel-3d",
        Scallop3D => "scallop-3d",
        SlotUndercut => "slot-undercut",
        Rotary2Linear => "rotary-2-linear",
    }

    /// Single-fault undercut and 3D deburr strategy validation defects.
    pub enum UndercutValidationFault {
        DeburrZeroWidth => "deburr-zero-width",
        DeburrUndersideNonLollipop => "deburr-underside-non-lollipop",
        DeburrChamferSpanExceeded => "deburr-chamfer-span-exceeded",
        SlotOversizedDiameter => "slot-oversized-diameter",
        SlotNeckCollidesThroat => "slot-neck-collides-throat",
        SlotFlatEndmillTslot => "slot-flat-endmill-tslot",
        DovetailAngleMismatch => "dovetail-angle-mismatch",
        DovetailShallowCutHeight => "dovetail-shallow-cut-height",
    }

    /// Single-fault undercut depth, 3D undercut, and 4th-axis rotary validation defects.
    pub enum StrategyRotaryValidationFault {
        DovetailNeckExceedsThroat => "dovetail-neck-exceeds-throat",
        DovetailUpperFlankExceedsThroat => "dovetail-upper-flank-exceeds-throat",
        Undercut3DZeroStepdown => "undercut-3d-zero-stepdown",
        Undercut3DInvalidOverhangAngle => "undercut-3d-invalid-overhang-angle",
        RotarySimWithoutSimultaneousMode => "rotary-sim-without-simultaneous-mode",
        RotaryInvalidAngularSpan => "rotary-invalid-angular-span",
        SlotNeckShorterThanDepth => "slot-neck-shorter-than-depth",
        DovetailNeckShorterThanDepth => "dovetail-neck-shorter-than-depth",
    }

    /// Extended 2.5D and 3D machining strategy modes verified end-to-end.
    pub enum ExtendedStrategyMode {
        FacingZigzagWithIsland => "facing-zigzag-with-island",
        OpenContourLeadsWearComp => "open-contour-leads-wear-comp",
        PocketCenterBoreEntry => "pocket-center-bore-entry",
        PocketPlungeZigzag => "pocket-plunge-zigzag",
        MultiHole2OptDrill => "multi-hole-2opt-drill",
        ExternalRightHandThread => "external-right-hand-thread",
        Parallel3DConventional => "parallel-3d-conventional",
        Waterline3DSlopeFilter => "waterline-3d-slope-filter",
    }

    /// Feed optimization, rotary direction, stock conversion, and fixture plate engineering modes.
    pub enum CamFeedRotaryStockMode {
        CornerArcFeedOptimization => "corner-arc-feed-optimization",
        RotaryLeftHandCw => "rotary-left-hand-cw",
        StockRelativeToFixedBox => "stock-relative-to-fixed-box",
        StockFixedBoxToCylinder => "stock-fixed-box-to-cylinder",
        FixturePlateCombinedGrid => "fixture-plate-combined-grid",
        FixturePlateOutOfBounds => "fixture-plate-out-of-bounds",
    }

    /// Standard cutter shapes inferred from standalone backplot G-code header comments.
    pub enum BackplotStandardCutter {
        FlatEndmill => "flat-endmill",
        BallEndmill => "ball-endmill",
        BullNose => "bull-nose",
        TaperedBall => "tapered-ball",
        ChamferMill => "chamfer-mill",
        TwistDrill => "twist-drill",
    }

    /// Specialty cutter shapes inferred from standalone backplot G-code header comments.
    pub enum BackplotSpecialtyCutter {
        FaceMill => "face-mill",
        ThreadMill => "thread-mill",
        LollipopEndmill => "lollipop-endmill",
        SlotMill => "slot-mill",
        DovetailCutter => "dovetail-cutter",
    }

    /// Standalone backplot stock WCS origin and rotary axis inference modes.
    pub enum BackplotHeaderStockMode {
        TopCenter => "top-center",
        TopFrontLeft => "top-front-left",
        BottomBackRight => "bottom-back-right",
        FusionOffsetBlock => "fusion-offset-block",
        CylinderXHeader => "cylinder-x-header",
        BAxisAutofit => "b-axis-autofit",
        CAxisAutofit => "c-axis-autofit",
    }

    /// Single-fault project model, machine, carryover, and datum-pin validation diagnostics.
    pub enum ProjectSetupValidationFault {
        UnknownMachineFallback => "unknown-machine-fallback",
        ModifiedModelDigest => "modified-model-digest",
        MissingModelFile => "missing-model-file",
        CarryoverSelfReference => "carryover-self-reference",
        CarryoverMissingSource => "carryover-missing-source",
        CarryoverForwardOrder => "carryover-forward-order",
        DatumPinMissingFixture => "datum-pin-missing-fixture",
        DatumPinMissingPin => "datum-pin-missing-pin",
    }

    /// Single-fault project operation, rotary, workholding, rest, and clearing-tool diagnostics.
    pub enum ProjectOpValidationFault {
        RotaryClearanceTooSmall => "rotary-clearance-too-small",
        RotaryWith3AxisPost => "rotary-with-3axis-post",
        PartRoleImportedFixture => "part-role-imported-fixture",
        SafeRapidZExceedsTravel => "safe-rapid-z-exceeds-travel",
        RestOpNoPreceding => "rest-op-no-preceding",
        MissingKeepoutFixture => "missing-keepout-fixture",
        IncompatibleClearingTool => "incompatible-clearing-tool",
        Surface3DOnPure2D => "surface-3d-on-pure-2d",
    }

    /// Specialty cutter shapes audited for load-time library drift detection.
    pub enum LibraryDriftCutterKind {
        BullNose => "bull-nose",
        TaperedBall => "tapered-ball",
        ChamferMill => "chamfer-mill",
        FaceMill => "face-mill",
        ThreadMill => "thread-mill",
        LollipopEndmill => "lollipop-endmill",
        SlotMill => "slot-mill",
        DovetailCutter => "dovetail-cutter",
    }

    /// 4th-axis machine and setup parameter drift detection cases.
    pub enum MachineRotaryDriftKind {
        RotaryPostProfile => "rotary-post-profile",
        RotaryChuckDiameter => "rotary-chuck-diameter",
        RotaryChuckLength => "rotary-chuck-length",
        RotaryOn3AxisMachine => "rotary-on-3axis-machine",
        ToolKindMismatch => "tool-kind-mismatch",
    }

    /// Core cutter geometry single-fault validation defects.
    pub enum CoreToolValidationFault {
        EmptyIdentity => "empty-identity",
        ZeroFlutes => "zero-flutes",
        FluteExceedsOverall => "flute-exceeds-overall",
        StickoutShorterThanFlutes => "stickout-shorter-than-flutes",
        BullNoseRadiusTooLarge => "bull-nose-radius-too-large",
        ChamferAngleOutOfRange => "chamfer-angle-out-of-range",
        ChamferTipExceedsDiameter => "chamfer-tip-exceeds-diameter",
        FaceMillOutsideSmallerThanCutting => "face-mill-outside-smaller-than-cutting",
    }

    /// Specialty relieved-neck and tapered cutter single-fault validation defects.
    pub enum SpecialtyToolValidationFault {
        ThreadMillNeckTooWide => "thread-mill-neck-too-wide",
        ThreadMillZeroPitch => "thread-mill-zero-pitch",
        ThreadMillZeroTeeth => "thread-mill-zero-teeth",
        ThreadMillInvalidAngle => "thread-mill-invalid-angle",
        LollipopFluteExceedsSphere => "lollipop-flute-exceeds-sphere",
        SlotMillInvalidCornerRadius => "slot-mill-invalid-corner-radius",
        DovetailAngleOutOfRange => "dovetail-angle-out-of-range",
        TaperedBallFluteTooShort => "tapered-ball-flute-too-short",
    }

    /// Target cutter geometry kinds for `default_for_kind_preserving` conversion checks.
    pub enum CutterConversionTarget {
        BallEndmill => "ball-endmill",
        BullNose => "bull-nose",
        TaperedBall => "tapered-ball",
        ChamferMill => "chamfer-mill",
        FaceMill => "face-mill",
        ThreadMill => "thread-mill",
        LollipopEndmill => "lollipop-endmill",
        DovetailCutter => "dovetail-cutter",
    }

    /// Workpiece material families evaluated for physics-derived cutting presets.
    pub enum WorkpieceMaterialFamily {
        Brass => "brass",
        MildSteel => "mild-steel",
        Acrylic => "acrylic",
        Hardwood => "hardwood",
        CustomComposite => "custom-composite",
    }

    /// Thread-table standard lookup and hole-suggestion cases.
    pub enum ThreadStandardCase {
        UncQuarter20 => "unc-quarter-20",
        UnfTen32 => "unf-ten-32",
        MetricFineM10x1 => "metric-fine-m10x1",
        HoleDiameterSuggestion => "hole-diameter-suggestion",
    }

    /// Fusion 360 tool library import payload formats and error cases.
    pub enum FusionImportVariant {
        BareWrappedJson => "bare-wrapped-json",
        BareArrayJson => "bare-array-json",
        TaperedBallMill => "tapered-ball-mill",
        TaperedConicalMill => "tapered-conical-mill",
        SpotDrillOmittedLengths => "spot-drill-omitted-lengths",
        MissingJsonArchiveError => "missing-json-archive-error",
    }

    /// Specialty cutters audited for axial profile caliper zone classification.
    pub enum SpecialtyCaliperCutter {
        ThreadMill => "thread-mill",
        LollipopEndmill => "lollipop-endmill",
        SlotMill => "slot-mill",
        DovetailCutter => "dovetail-cutter",
        TaperedBall => "tapered-ball",
        FaceMill => "face-mill",
    }
}
