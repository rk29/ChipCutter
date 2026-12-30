//! Closed-set `StepParam` enums for CAM strategies, cutters, rotary/tapered tooling, V-carve arcs, and mesh feature CAM.

use chip_cam::OperationKind;

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<CamGenErrorKind>();
    reg.register_param::<CamToolValidationErrorKind>();
    reg.register_param::<InvalidCutterDimensionFault>();
    reg.register_param::<CamBoundaryGenWarningKind>();
    reg.register_param::<DrillBreakthroughCycle>();
    reg.register_param::<FacingBoundaryCase>();
    reg.register_param::<BoxContainmentMode>();
    reg.register_param::<UndercutContainmentMode>();
    reg.register_param::<PocketAdaptiveOptionKind>();
    reg.register_param::<ReachLimitWarnKind>();
    reg.register_param::<DeepPocketReachCutter>();
    reg.register_param::<RotaryAxisChoice>();
    reg.register_param::<Rotary2LinearPattern>();
    reg.register_param::<RotaryChuckEnd>();
    reg.register_param::<RotaryChuckIntrusionMode>();
    reg.register_param::<CamRotaryGenErrorKind>();
    reg.register_param::<BlindSlotRejectFault>();
    reg.register_param::<FusionSpecialtyCutterKind>();
    reg.register_param::<MarginDrillCycleKind>();
    reg.register_param::<AdvisorSingleHazardKind>();
    reg.register_param::<TaperedBallFault>();
    reg.register_param::<FusionTaperedCutterKind>();
    reg.register_param::<ImportedTaperedKind>();
    reg.register_param::<TaperedGrooveCutter>();
    reg.register_param::<TaperedSimMode>();
    reg.register_param::<ArcPostDialect>();
    reg.register_param::<ArcPostUnits>();
    reg.register_param::<VcarveArcFaultKind>();
    reg.register_param::<VcarveArcDiagnosticKind>();
    reg.register_param::<VerticalWallOpKind>();
    reg.register_param::<VerticalWallStrategy>();
    reg.register_param::<MeshCamStrategy>();
    reg.register_param::<MeshCamCutter>();
    reg.register_param::<RotarySpiralCoverageMode>();
}

define_step_param! {
    /// Concrete CAM toolpath generation failure class asserted in negative CAM scenarios.
    pub enum CamGenErrorKind {
        Requires3dModel => "requires-3d-model",
        HoleSmallerThanCutter => "hole-smaller-than-cutter",
        CutterExceedsPocketWidth => "cutter-exceeds-pocket-width",
        ThreadPitchMismatch => "thread-pitch-mismatch",
        InsufficientPilotClearance => "insufficient-pilot-clearance",
        EmptyPocketSelection => "empty-pocket-selection",
        OversizedPocketStepover => "oversized-pocket-stepover",
        SlopeBandExcludesAllGeometry => "slope-band-excludes-all-geometry",
    }

    /// Concrete CAM tool/operation project validation error class.
    pub enum CamToolValidationErrorKind {
        InvalidCutterDimensions => "invalid-cutter-dimensions",
        IncompatibleCutterForOperation => "incompatible-cutter-for-operation",
        IncompatibleUndersideDeburrCutter => "incompatible-underside-deburr-cutter",
        DovetailAngleMismatch => "dovetail-angle-mismatch",
        InsufficientNeckClearance => "insufficient-neck-clearance",
        InvertedRotaryAngularSpan => "inverted-rotary-angular-span",
    }

    /// Single invalid cutter dimension fixture for cutter validation negative outlines.
    pub enum InvalidCutterDimensionFault {
        NegativeDiameter => "negative-diameter",
        StickoutShorterThanFlutes => "stickout-shorter-than-flutes",
        OversizedCornerRadius => "oversized-corner-radius",
        InvalidDrillPointAngle => "invalid-drill-point-angle",
    }

    /// Concrete CAM toolpath generation warning class asserted in boundary and entry-mode scenarios.
    pub enum CamBoundaryGenWarningKind {
        EmptySelectedRegionsFallback => "empty-selected-regions-fallback",
        CollapsedModelBoundingBox => "collapsed-model-bounding-box",
        NarrowSlotHelicalFallback => "narrow-slot-helical-fallback",
        OverhangingGeometry => "overhanging-geometry",
        WrappedContourExceeds360 => "wrapped-contour-exceeds-360",
    }

    /// Canned drilling cycle kind verified with drill-tip breakthrough compensation.
    pub enum DrillBreakthroughCycle {
        DeepPeck => "deep-peck",
        ChipBreaking => "chip-breaking",
    }

    /// Facing boundary + tool containment envelope verified per outline row.
    pub enum FacingBoundaryCase {
        StockBoxToolOutside => "stock-box-tool-outside",
        ModelSilhouetteToolCenter => "model-silhouette-tool-center",
        SelectedRegionToolInside => "selected-region-tool-inside",
    }

    /// 3D Adaptive box-stock tool containment / negative offset verification mode.
    pub enum BoxContainmentMode {
        ToolInside => "tool-inside",
        ToolCenter => "tool-center",
        ToolOutside => "tool-outside",
        NegativeOffset => "negative-offset",
    }

    /// 3D undercut selected-region containment verification mode.
    pub enum UndercutContainmentMode {
        ToolInside => "tool-inside",
        ToolOutside => "tool-outside",
    }

    /// 2D Adaptive clearing cut-direction / chip-thinning / micro-lift option verified per row.
    pub enum PocketAdaptiveOptionKind {
        ClimbWithChipThinning => "adaptive-climb-with-chip-thinning",
        ConventionalWithoutChipThinning => "adaptive-conventional-without-chip-thinning",
        BothWaysWithMicroLift => "adaptive-both-ways-with-micro-lift",
    }

    /// Reach-limit warning class emitted by 3-axis operations beneath an overhanging flange.
    pub enum ReachLimitWarnKind {
        Shank => "shank",
        Holder => "holder",
    }

    /// Cutter profile inspected against a deep filleted pocket for flute/stickout/neck reach.
    pub enum DeepPocketReachCutter {
        ShortFlute => "short-flute",
        ShortStickout => "short-stickout",
        RelievedNeck => "relieved-neck",
    }

    /// 4th-axis rotary spindle axis orientation (`x-axis` / A vs `y-axis` / B).
    pub enum RotaryAxisChoice {
        XAxis => "x-axis",
        YAxis => "y-axis",
    }

    /// 2-linear-plus-rotary surface machining pass pattern.
    pub enum Rotary2LinearPattern {
        ContinuousSpiral => "continuous-spiral",
        AxialParallel => "axial-parallel",
    }

    /// Axial end of the rotary cylinder where the 4th-axis chuck is mounted.
    pub enum RotaryChuckEnd {
        NegativeU => "negative-u",
        PositiveU => "positive-u",
    }

    /// Rotary machining mode tested against the rotary chuck keep-out safety guard.
    pub enum RotaryChuckIntrusionMode {
        WrapCylinder => "wrapped-cylinder",
        Indexed3Plus1 => "indexed-3-plus-1",
    }

    /// Concrete 4th-axis rotary toolpath generation safety/compatibility failure class.
    pub enum CamRotaryGenErrorKind {
        RequiresSimultaneous4AxisSetup => "requires-simultaneous-4-axis-setup",
        RotaryChuckIntrusion => "rotary-chuck-intrusion",
    }

    /// Single-fault blind T-slot undercut rejection reason (`cam_tools_and_cad_edge_coverage.feature`).
    pub enum BlindSlotRejectFault {
        MissingEntryBore => "missing-entry-bore",
        NeckReachExceeded => "neck-reach-exceeded",
    }

    /// Specialty Fusion 360 cutter profile imported & dimension-verified per outline row.
    pub enum FusionSpecialtyCutterKind {
        BullNose => "bull-nose",
        FaceMill => "face-mill",
        Lollipop => "lollipop",
        SlotMill => "slot-mill",
        Dovetail => "dovetail",
        Engraving => "engraving",
    }

    /// Canned drilling cycle verified on margin holes (`untested_strategies_and_advisor.feature`).
    pub enum MarginDrillCycleKind {
        SpotDrillWithDwell => "spot-drill-with-dwell",
        SimpleDrill => "simple-drill",
        DecreasingPeck => "decreasing-peck",
    }

    /// Single Machinability Advisor cutting hazard verified for detection & fix resolution.
    pub enum AdvisorSingleHazardKind {
        ToolDeflectionSnap => "tool-deflection-snap",
        ThinChipRubbing => "thin-chip-rubbing",
        ChiploadOverload => "chipload-overload",
        SlowOpenAirPlunge => "slow-open-air-plunge",
        PresetMaterialMismatch => "preset-material-mismatch",
    }

    /// Single-fault validation defect for authoring an invalid tapered ball-nose cutter.
    pub enum TaperedBallFault {
        ZeroTipDiameter => "zero-tip-diameter",
        TaperAngleOutOfRange => "taper-angle-out-of-range",
        TipWiderThanShank => "tip-wider-than-shank",
    }

    /// Fusion 360 tapered/engraving cutter kind imported in Phase 49 import parity scenarios.
    pub enum FusionTaperedCutterKind {
        TaperedBallNose => "tapered-ball-nose",
        EngravingVBit => "engraving-v-bit",
    }

    /// Expected ChipCutter cutter kind after importing a Fusion 360 tapered or engraving cutter.
    pub enum ImportedTaperedKind {
        TaperedBallNose => "tapered-ball-nose",
        ChamferMill => "chamfer-mill",
    }

    /// Tapered cutter profile used in CPU/GPU single-slot groove-width stock simulation scenarios.
    pub enum TaperedGrooveCutter {
        NarrowVBit => "narrow-v-bit",
        TaperedBallNose => "tapered-ball-nose",
    }

    /// Stock simulation mode verified for CPU/GPU remaining-stock volume parity in tapered-cutter tests.
    pub enum TaperedSimMode {
        TopDown25d => "top-down-25d",
        Volumetric3d => "volumetric-3d",
    }

    /// Built-in CNC post-processor dialect exercised by V-Carve arc integrity & `G91.1` scenarios.
    pub enum ArcPostDialect {
        Carvera => "carvera",
        Grbl => "grbl",
        LinuxCnc => "linuxcnc",
    }
}

impl ArcPostDialect {
    /// Built-in post profile identifier in `chip-post`.
    #[must_use]
    pub const fn profile_id(self) -> &'static str {
        match self {
            Self::Carvera => "carvera",
            Self::Grbl => "grbl",
            Self::LinuxCnc => "linuxcnc",
        }
    }
}

define_step_param! {
    /// Output unit mode (`G21` metric vs. `G20` inch) for V-Carve arc posting scenarios.
    pub enum ArcPostUnits {
        Metric => "metric",
        Inch => "inch",
    }

    /// Single-fault unsafe arc geometry injected into an external G-code program for backplot auditing.
    pub enum VcarveArcFaultKind {
        EndpointRadiusMismatch => "endpoint-radius-mismatch",
        ExcessiveRadiusSweep => "excessive-radius-sweep",
        CollapsedEndpointArc => "collapsed-endpoint-arc",
    }

    /// Expected structured arc-geometry warning emitted by `chip-gcode` standalone backplot.
    pub enum VcarveArcDiagnosticKind {
        ArcRadiusMismatch => "arc-radius-mismatch",
        ArcWraparoundRisk => "arc-wraparound-risk",
        ImplicitFullCircleArc => "implicit-full-circle-arc",
    }
}

impl VcarveArcDiagnosticKind {
    /// Exact structured diagnostic token emitted by `chip-gcode::arcs`.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::ArcRadiusMismatch => "arc-radius-mismatch",
            Self::ArcWraparoundRisk => "arc-wraparound-risk",
            Self::ImplicitFullCircleArc => "implicit-full-circle-arc",
        }
    }
}

define_step_param! {
    /// Pocket/Adaptive operation kind for single vertical-face open pocketing.
    pub enum VerticalWallOpKind {
        Pocket2D => "2d-pocket",
        Adaptive2D => "2d-adaptive",
    }

    /// Clearing strategy mode applied to single vertical-face open pocketing.
    pub enum VerticalWallStrategy {
        Contour => "vertical-wall-contour",
        ZigZag => "vertical-wall-zig-zag",
        Adaptive => "vertical-wall-adaptive",
    }

    /// 2.5D CAM strategy executed directly on detected STL triangle-mesh features.
    pub enum MeshCamStrategy {
        Facing => "facing",
        Pocket2D => "2d-pocket",
        Contour2D => "2d-contour",
        DrillBore => "drill-bore",
    }
}

impl MeshCamStrategy {
    #[must_use]
    pub const fn operation_kind(self) -> OperationKind {
        match self {
            Self::Facing => OperationKind::Facing,
            Self::Pocket2D => OperationKind::Pocket2D,
            Self::Contour2D => OperationKind::Contour2D,
            Self::DrillBore => OperationKind::DrillBore,
        }
    }
}

define_step_param! {
    /// Cutter class paired with a 2.5D CAM operation on an imported prismatic STL mesh.
    pub enum MeshCamCutter {
        FaceMill => "face-mill",
        FlatEndmill => "flat-endmill",
        TwistDrill => "twist-drill",
    }

    /// Closed-set simultaneous 4th-axis spiral angular/stock coverage mode (`p45-r1`).
    pub enum RotarySpiralCoverageMode {
        PartialSector => "partial-sector",
        FullTurnBoxStock => "full-turn-box-stock",
    }
}
