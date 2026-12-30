//! Closed-set [`StepParam`] domain enums for Setups, Stock, Workholding, Fixtures, Rotary, and
//! Stock Simulation BDD step templates.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<UserSimEngine>();
    reg.register_param::<UserSimBackend>();
    reg.register_param::<SimRoutingSetupKind>();
    reg.register_param::<InvalidSimConfigFault>();
    reg.register_param::<SimScope>();
    reg.register_param::<SimDiagSeverity>();
    reg.register_param::<SimCollisionKind>();
    reg.register_param::<SimReachFaultKind>();
    reg.register_param::<SimCleanOutcome>();
    reg.register_param::<RotarySimMoveCase>();
    reg.register_param::<HoldingTabShape>();
    reg.register_param::<DowelPinZDatum>();
    reg.register_param::<InvalidCarryoverRef>();
    reg.register_param::<ThroughHoleFillBehavior>();
    reg.register_param::<FixedStockFault>();
    reg.register_param::<PartStockConfig>();
    reg.register_param::<PoseRotationMode>();
    reg.register_param::<TimelineScrubPoint>();
    reg.register_param::<BackplotProgramKind>();
    reg.register_param::<SimResolutionTier>();
    reg.register_param::<BackplotDialectFeature>();
    reg.register_param::<BackplotSyntaxFault>();
    reg.register_param::<BackplotModalSafetyFault>();
    reg.register_param::<HazardousControllerCodeKind>();
    reg.register_param::<ShapedCutterProfile>();
    reg.register_param::<BackplotHazardKind>();
    reg.register_param::<BackplotDialectProgram>();
    reg.register_param::<BackplotParseRejectKind>();
    reg.register_param::<ViewportHeatmapMode>();
    reg.register_param::<SetupStockModeChoice>();
    reg.register_param::<StockValidationErrorKind>();
    reg.register_param::<SetupConfigValidationErrorKind>();
    reg.register_param::<MultiModelAlignPlane>();
    reg.register_param::<MultiModelPoseOp>();
    reg.register_param::<MultiModelArrangeFault>();
    reg.register_param::<Block123OrientationChoice>();
    reg.register_param::<MisplacedPlateHardwareKind>();
    reg.register_param::<RotaryKeepoutOpKind>();
}

define_step_param! {
    /// User-configured stock simulation engine (`top-down-25d`, `volumetric-3d`, `rotary-4-axis`).
    pub enum UserSimEngine {
        TopDown25d => "top-down-25d",
        Volumetric3d => "volumetric-3d",
        Rotary4Axis => "rotary-4-axis",
    }
}

impl UserSimEngine {
    /// Maps this user-facing simulation engine choice to the core [`chip_sim::SimEngineKind`].
    #[must_use]
    pub const fn to_sim_engine_kind(self) -> chip_sim::SimEngineKind {
        match self {
            Self::TopDown25d | Self::Rotary4Axis => chip_sim::SimEngineKind::Heightmap,
            Self::Volumetric3d => chip_sim::SimEngineKind::TriDexel,
        }
    }
}

define_step_param! {
    /// User-configured stock simulation compute backend (`auto`, `cpu`, `gpu`).
    pub enum UserSimBackend {
        Auto => "auto",
        Cpu => "cpu",
        Gpu => "gpu",
    }
}

impl UserSimBackend {
    /// Maps this user-facing compute backend choice to [`chip_sim::SimComputeBackendChoice`].
    #[must_use]
    pub const fn to_sim_backend_choice(self) -> chip_sim::SimComputeBackendChoice {
        match self {
            Self::Auto => chip_sim::SimComputeBackendChoice::Auto,
            Self::Cpu => chip_sim::SimComputeBackendChoice::Cpu,
            Self::Gpu => chip_sim::SimComputeBackendChoice::Gpu,
        }
    }
}

define_step_param! {
    /// Stock simulation engine scope referenced in diagnostic and clean-pass assertions.
    pub enum SimScope {
        Setup => "setup",
        Volumetric => "volumetric",
        Rotary4thAxis => "4th-axis-rotary",
    }

    /// Diagnostic severity qualifier asserted on stock simulation diagnostics.
    pub enum SimDiagSeverity {
        Critical => "critical",
        Any => "any",
    }

    /// Stock simulation collision and gouge diagnostic kind.
    pub enum SimCollisionKind {
        FixtureCollision => "fixture-collision",
        RapidCrash => "rapid-crash",
        TargetPartGouge => "target-part-gouge",
        ToolHolderCollision => "tool-holder-collision",
        ChuckCollision => "chuck-collision",
    }

    /// Stock simulation tool reach, plunge, neck, and shank interference diagnostic kind.
    pub enum SimReachFaultKind {
        FluteReach => "flute-reach",
        UnsafePlunge => "unsafe-plunge",
        NeckReachCollision => "neck-reach-collision",
        ShankCollision => "shank-collision",
    }

    /// Clean-pass zero-issue simulation outcome verified across setups, rotary, and volumetric engines.
    pub enum SimCleanOutcome {
        CriticalCrashesOrGouges => "critical-crashes-or-gouges",
        FixtureCollisions => "fixture-collisions",
        RapidIntoStockCrashes => "rapid-into-stock-crashes",
        Collisions => "collisions",
        ShankRubs => "shank-rubs",
        TargetPartGougesOrHolderCollisions => "target-part-gouges-or-holder-collisions",
        ThreadMillFluteReach => "thread-mill-flute-reach-diagnostics",
    }

    /// Rotary stock simulation test move configuration.
    pub enum RotarySimMoveCase {
        ValidCuttingMoves => "valid-rotary-cutting-moves",
        ChuckIntrudingMove => "chuck-intruding-rotary-move",
    }

    /// Holding tab profile shape (`rectangular` vs `triangular`).
    pub enum HoldingTabShape {
        Rectangular => "rectangular",
        Triangular => "triangular",
    }

    /// Top Z datum surface when anchoring WCS to a modular fixture-plate reference dowel pin.
    pub enum DowelPinZDatum {
        Plate => "plate",
        Stock => "stock",
    }

    /// Invalid setup stock carryover reference direction (`a later` vs `the same`).
    pub enum InvalidCarryoverRef {
        Later => "later",
        Same => "same",
    }

    /// Expected 3D model-silhouette through-hole machining behavior around a central through-hole void.
    pub enum ThroughHoleFillBehavior {
        FilledMachinesInside => "filling-through-holes-machines-inside",
        UnfilledSkips => "keeping-through-holes-unfilled-skips",
    }

    /// Invalid fixed box stock configuration tested by validation scenarios.
    pub enum FixedStockFault {
        SmallerThanPart => "smaller-than-part",
        NonPositiveDimension => "non-positive-dimension",
    }

    /// Initial stock wrapper around a generated 3D part model in setup scenarios.
    pub enum PartStockConfig {
        Default => "default-stock",
        RelativeBox => "relative-box-stock",
        Cylindrical => "cylindrical-stock",
    }

    /// Rotation representation used when orienting a per-setup part model pose.
    pub enum PoseRotationMode {
        AxisAngle => "axis-angle",
        EulerAngles => "euler-angles",
    }

    /// Target checkpoint timestamp scrubbed along a multi-operation simulation timeline.
    pub enum TimelineScrubPoint {
        Midpoint => "midpoint",
        End => "end",
        CrashTimestamp => "crash-timestamp",
    }

    /// Focused external G-code program archetype exercised in standalone backplot edge-case scenarios.
    pub enum BackplotProgramKind {
        RModeMinorAndMajorArcs => "r-mode-minor-and-major-arcs",
        InvalidRArcFaults => "invalid-r-arc-faults",
        IncrementalG91Positioning => "incremental-g91-positioning",
        InverseTimeG93Rotary => "inverse-time-g93-rotary",
        FusionInchHeaders => "fusion-inch-headers",
        CylindricalRotaryHeaders => "cylindrical-rotary-headers",
        CannedCycleRetractPlanes => "canned-cycle-retract-planes",
        MalformedCannedCycles => "malformed-canned-cycles",
    }

    /// Stock simulation grid resolution tier (`fast`, `standard`, `fine`).
    pub enum SimResolutionTier {
        Fast => "fast",
        Standard => "standard",
        Fine => "fine",
    }
}

impl SimResolutionTier {
    #[must_use]
    pub const fn to_sim_resolution(self) -> chip_sim::SimResolution {
        match self {
            Self::Fast => chip_sim::SimResolution::Standard,
            Self::Standard => chip_sim::SimResolution::Fine,
            Self::Fine => chip_sim::SimResolution::Ultra,
        }
    }
}

define_step_param! {
    /// Extended standalone backplot dialect capability exercised in isolation.
    pub enum BackplotDialectFeature {
        VerticalPlaneArcs => "vertical-plane-arcs",
        AbsoluteArcCenters => "absolute-arc-centers",
        CannedCyclesWithToolChanges => "canned-cycles-with-tool-changes",
        HeaderStockToolHints => "header-stock-tool-hints",
    }

    /// Single syntax-level G-code parse fault surfaced with an exact line number.
    pub enum BackplotSyntaxFault {
        SyntaxError => "syntax-error",
        UnclosedComment => "unclosed-comment",
        NonFiniteNumber => "non-finite-number",
        UnknownCode => "unknown-code",
    }

    /// Single modal or safety G-code parse diagnostic surfaced with an exact line number.
    pub enum BackplotModalSafetyFault {
        ToolLengthOffset => "tool-length-offset",
        BlockDelete => "block-delete",
        WcsSwitch => "wcs-switch",
        SpindleNotRunning => "spindle-not-running",
        InvalidFeedrate => "invalid-feedrate",
        AmbiguousDwell => "ambiguous-dwell",
        MachineRetract => "machine-retract",
    }

    /// Individual hazardous controller G/M code that must emit an `UnsupportedCode` diagnostic.
    pub enum HazardousControllerCodeKind {
        CoordinateRotationG68 => "coordinate-rotation-g68",
        CoordinateScalingG51 => "coordinate-scaling-g51",
        ProbingG38 => "probing-g38",
        ThreadingG33 => "threading-g33",
        RigidTappingG84 => "rigid-tapping-g84",
        SmoothingG51 => "smoothing-g5-1",
        SubprogramReturnM99 => "subprogram-return-m99",
    }

    /// Individual shaped cutter profile exercised for GPU-vs-CPU volumetric stock parity.
    pub enum ShapedCutterProfile {
        BallNose => "ball-nose",
        VBit => "v-bit",
        Lollipop => "lollipop",
        ChamferMill => "chamfer-mill",
        DovetailCutter => "dovetail-cutter",
        ThreadMill => "thread-mill",
    }

    /// Individual physical machining hazard detected during standalone external G-code simulation.
    pub enum BackplotHazardKind {
        FluteReach => "flute-reach",
        ToolHolderCollision => "tool-holder-collision",
        UnsafePlunge => "unsafe-plunge",
    }

    /// Valid standalone external G-code program dialect family.
    pub enum BackplotDialectProgram {
        ImperialInch => "imperial-inch",
        CircularArcs => "circular-arcs",
        CannedDrilling => "canned-drilling",
        Rotary4thAxis => "4th-axis-rotary",
    }

    /// Error-severity parse rejection class verified in standalone G-code backplot.
    pub enum BackplotParseRejectKind {
        UnsupportedControllerCode => "unsupported-controller-code",
        MalformedArcGeometry => "malformed-arc-geometry",
    }

    /// Stock simulation viewport heatmap display mode (`error`, `cutting-speed`, `surface-finish`).
    pub enum ViewportHeatmapMode {
        Error => "error",
        CuttingSpeed => "cutting-speed",
        SurfaceFinish => "surface-finish",
    }

    /// Individual setup stock mode exercised in `stock_modes_and_validation.feature`.
    pub enum SetupStockModeChoice {
        RelativeBox => "relative-box",
        FixedBox => "fixed-box",
        RelativeCylinder => "relative-cylinder",
        FixedCylinder => "fixed-cylinder",
    }

    /// Specific stock validation error reason asserted in `stock_modes_and_validation.feature`.
    pub enum StockValidationErrorKind {
        StockSmallerThanPart => "stock-smaller-than-part",
        NonPositiveStockBounds => "non-positive-stock-bounds",
        SameSetupCarryover => "same-setup-carryover",
        LaterSetupCarryover => "later-setup-carryover",
    }

    /// Specific setup configuration validation error reason asserted across `behavior/setups/`.
    pub enum SetupConfigValidationErrorKind {
        StockExceedsViseJawCapacity => "stock-exceeds-vise-jaw-capacity",
        InvertedZHeightPlanes => "inverted-z-height-planes",
        RotaryOpOn3AxisSetup => "rotary-op-on-3-axis-setup",
        CadFeatureWcsOnPure2d => "cad-feature-wcs-on-pure-2d",
        NegativeKeepoutClearance => "negative-keepout-clearance",
    }

    /// Shared reference plane for multi-model part alignment (`bottom`, `top`, `center`).
    pub enum MultiModelAlignPlane {
        Bottom => "bottom",
        Top => "top",
        Center => "center",
    }

    /// Individual part pose operation (`axis-angle`, `flat-face`, `z-level`).
    pub enum MultiModelPoseOp {
        AxisAngle => "axis-angle",
        FlatFace => "flat-face",
        ZLevel => "z-level",
    }

    /// Single invalid arrangement fault (`negative-spacing`, `unknown-part-id`).
    pub enum MultiModelArrangeFault {
        NegativeSpacing => "negative-spacing",
        UnknownPartId => "unknown-part-id",
    }

    /// Face-up orientation for 1-2-3 setup block workholding (`flat-1-up`, `on-edge-2-up`, `standing-3-up`).
    #[allow(clippy::enum_variant_names)]
    pub enum Block123OrientationChoice {
        Flat1Up => "flat-1-up",
        OnEdge2Up => "on-edge-2-up",
        Standing3Up => "standing-3-up",
    }
}

impl Block123OrientationChoice {
    #[must_use]
    pub const fn to_cam_orientation(self) -> chip_cam::Block123Orientation {
        match self {
            Self::Flat1Up => chip_cam::Block123Orientation::Flat1Up,
            Self::OnEdge2Up => chip_cam::Block123Orientation::OnEdge2Up,
            Self::Standing3Up => chip_cam::Block123Orientation::Standing3Up,
        }
    }
}

define_step_param! {
    /// Single incompatible fixture-plate hardware placement (`dowel-pin-on-threaded-hole`, `clamp-on-reamed-hole`).
    pub enum MisplacedPlateHardwareKind {
        DowelPinOnThreadedHole => "dowel-pin-on-threaded-hole",
        ClampOnReamedHole => "clamp-on-reamed-hole",
    }

    /// Rotary operation strategy exercised in rotary axial keep-out avoidance scenarios.
    pub enum RotaryKeepoutOpKind {
        Rotary2Linear => "rotary-2-linear",
        Rotary4AxisSim => "rotary-4-axis-sim",
    }

    /// Setup class tested for default automatic stock simulation engine selection.
    pub enum SimRoutingSetupKind {
        ThreeAxis25d => "3-axis-25d",
        ThreeDVolumetric => "3d-volumetric",
        FourthAxisRotary => "4th-axis-rotary",
    }

    /// Single-fault invalid stock simulation configuration error class.
    #[allow(clippy::enum_variant_names)]
    pub enum InvalidSimConfigFault {
        UnknownSimulationEngine => "unknown-simulation-engine",
        UnknownComputeBackend => "unknown-compute-backend",
        UnknownResolutionTier => "unknown-resolution-tier",
    }
}

impl InvalidSimConfigFault {
    /// Canonical structured error code string for this fault class.
    #[must_use]
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::UnknownSimulationEngine => "unknown-simulation-engine",
            Self::UnknownComputeBackend => "unknown-compute-backend",
            Self::UnknownResolutionTier => "unknown-resolution-tier",
        }
    }
}
