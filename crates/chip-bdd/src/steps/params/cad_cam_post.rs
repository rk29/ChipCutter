//! Closed-set [`StepParam`] domain enums for CAD, Sketches, Tools, Materials, CAM, Project,
//! Validation, and Post-Processing BDD step templates.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ValidationOutcome>();
    reg.register_param::<EnableDisable>();
    reg.register_param::<ProfileKind>();
    reg.register_param::<ImportCadMeshAssetKind>();
    reg.register_param::<ImportVectorToolAssetKind>();
    reg.register_param::<MachinePowerTier>();
    reg.register_param::<SuppressionOutput>();
    reg.register_param::<PostRejectReason>();
    reg.register_param::<SketchAnchorFace>();
    reg.register_param::<ToolReachFinding>();
    reg.register_param::<MaterialMatchScope>();
    reg.register_param::<SpindleStallOutcome>();
    reg.register_param::<AdvisorHazardOutcome>();
    reg.register_param::<ThreadMillFault>();
    reg.register_param::<UncoveredMaterialScope>();
    reg.register_param::<StepRevisionChange>();
    reg.register_param::<OperationFlagStatus>();
    reg.register_param::<PostDialect>();
    reg.register_param::<RotaryUnwindChoice>();
    reg.register_param::<ThreadMillArcMode>();
    reg.register_param::<InchDrillMode>();
    reg.register_param::<InchDrillOutput>();
    reg.register_param::<TypographyStyle>();
    reg.register_param::<CadMeasurementMetric>();
    reg.register_param::<SketchPrimitiveKind>();
    reg.register_param::<SketchFitMode>();
    reg.register_param::<InvalidGroupScaleKind>();
    reg.register_param::<VectorParseErrorKind>();
    reg.register_param::<FusionArchiveFault>();
    reg.register_param::<FusionArchiveErrorKind>();
    reg.register_param::<SampleCategoryKind>();
    reg.register_param::<MeshEdgeAssetKind>();
    reg.register_param::<MeshErrorFixture>();
    reg.register_param::<HersheyFontChoice>();
    reg.register_param::<SketchSnapTarget>();
    reg.register_param::<SketchPickEntityKind>();
    reg.register_param::<VectorErrorFixture>();
    reg.register_param::<UndercutPresetKind>();
    reg.register_param::<ChipzUnpackFault>();
    reg.register_param::<ChipzPackFault>();
    reg.register_param::<StepSurfaceAssetKind>();
    reg.register_param::<CadPickFilter>();
    reg.register_param::<TopologyExpansionRule>();
    reg.register_param::<ExtendedCadMeasureMetric>();
    reg.register_param::<ModelTransformAction>();
    reg.register_param::<ProjectValidationFault>();
    reg.register_param::<MachineLimitViolation>();
    reg.register_param::<PortableBundleFault>();
    reg.register_param::<PortableBundleErrorKind>();
    reg.register_param::<InvalidProjectFileFault>();
    reg.register_param::<ProjectOpenErrorKind>();
    reg.register_param::<BackplotStockShape>();
    reg.register_param::<FixtureAssetValidationFault>();
    reg.register_param::<ValidationSeverityKind>();
    reg.register_param::<MeshImportErrorClass>();
    reg.register_param::<ExtendedMeshAssetKind>();
    reg.register_param::<MeshArchiveFault>();
    reg.register_param::<MeshArchiveErrorKind>();
    reg.register_param::<InvalidModelScaleKind>();
    reg.register_param::<EntityMeasureMetric>();
    reg.register_param::<InvalidStepFixture>();
    reg.register_param::<StepImportErrorClass>();
    reg.register_param::<CurvedStepKind>();
    reg.register_param::<ReloadWarningChange>();
    reg.register_param::<FeaturedStepTransformKind>();
}

// ── ValidationOutcome ────────────────────────────────────────────────────────────────────────────

/// Project validation diagnostic outcome asserted across validation scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationOutcome {
    ZeroErrors,
    ValidationWarning,
}

impl StepParam for ValidationOutcome {
    const TYPE_NAME: &'static str = "ValidationOutcome";
    const VARIANTS: &'static [&'static str] = &["zero-errors", "validation-warning"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-errors" => Some(Self::ZeroErrors),
            "validation-warning" => Some(Self::ValidationWarning),
            _ => None,
        }
    }
}

// ── EnableDisable ────────────────────────────────────────────────────────────────────────────────

/// Binary feature toggle state (`disabled` vs `enabled`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnableDisable {
    Disable,
    Enable,
}

impl StepParam for EnableDisable {
    const TYPE_NAME: &'static str = "EnableDisable";
    const VARIANTS: &'static [&'static str] = &["disabled", "enabled"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "disabled" => Some(Self::Disable),
            "enabled" => Some(Self::Enable),
            _ => None,
        }
    }
}

// ── ProfileKind ──────────────────────────────────────────────────────────────────────────────────

/// Built-in read-only profile category (`machine` vs `post-processor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileKind {
    Machine,
    PostProcessor,
}

impl StepParam for ProfileKind {
    const TYPE_NAME: &'static str = "ProfileKind";
    const VARIANTS: &'static [&'static str] = &["machine", "post-processor"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "machine" => Some(Self::Machine),
            "post-processor" => Some(Self::PostProcessor),
            _ => None,
        }
    }
}

// ── ImportCadMeshAssetKind ───────────────────────────────────────────────────────────────────────

/// External 3D CAD (STEP) or triangle mesh (STL/OBJ/3MF) asset imported in import scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportCadMeshAssetKind {
    StepModel,
    MultiBodyStep,
    StepAssembly,
    TriangleMeshInchOverride,
    ThreeMfNativeUnits,
    ThreeMfMultiObject,
    ObjNgonMesh,
}

impl StepParam for ImportCadMeshAssetKind {
    const TYPE_NAME: &'static str = "ImportCadMeshAssetKind";
    const VARIANTS: &'static [&'static str] = &[
        "step-model",
        "multi-body-step",
        "step-assembly",
        "triangle-mesh-inch-override",
        "3mf-native-units",
        "3mf-multi-object",
        "obj-ngon-mesh",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "step-model" => Some(Self::StepModel),
            "multi-body-step" => Some(Self::MultiBodyStep),
            "step-assembly" => Some(Self::StepAssembly),
            "triangle-mesh-inch-override" => Some(Self::TriangleMeshInchOverride),
            "3mf-native-units" => Some(Self::ThreeMfNativeUnits),
            "3mf-multi-object" => Some(Self::ThreeMfMultiObject),
            "obj-ngon-mesh" => Some(Self::ObjNgonMesh),
            _ => None,
        }
    }
}

// ── ImportVectorToolAssetKind ────────────────────────────────────────────────────────────────────

/// External 2D vector drawing (DXF/SVG) or tool library (Fusion 360) asset imported in scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportVectorToolAssetKind {
    DxfInchOverride,
    SvgWithDpiScale,
    DxfArcsSplinesBlocks,
    SvgNestedTransforms,
    Fusion360ToolLibrary,
    Fusion360JsonLibrary,
}

impl StepParam for ImportVectorToolAssetKind {
    const TYPE_NAME: &'static str = "ImportVectorToolAssetKind";
    const VARIANTS: &'static [&'static str] = &[
        "dxf-inch-override",
        "svg-with-dpi-scale",
        "dxf-arcs-splines-blocks",
        "svg-nested-transforms",
        "fusion-360-tool-library",
        "fusion-360-json-library",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "dxf-inch-override" => Some(Self::DxfInchOverride),
            "svg-with-dpi-scale" => Some(Self::SvgWithDpiScale),
            "dxf-arcs-splines-blocks" => Some(Self::DxfArcsSplinesBlocks),
            "svg-nested-transforms" => Some(Self::SvgNestedTransforms),
            "fusion-360-tool-library" => Some(Self::Fusion360ToolLibrary),
            "fusion-360-json-library" => Some(Self::Fusion360JsonLibrary),
            _ => None,
        }
    }
}

// ── MachinePowerTier ─────────────────────────────────────────────────────────────────────────────

/// Machine spindle-power profile tier compared by the Machinability Advisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachinePowerTier {
    HigherPowerMill,
    LowerPowerMachine,
}

impl StepParam for MachinePowerTier {
    const TYPE_NAME: &'static str = "MachinePowerTier";
    const VARIANTS: &'static [&'static str] = &["higher-power-mill", "lower-power-machine"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "higher-power-mill" => Some(Self::HigherPowerMill),
            "lower-power-machine" => Some(Self::LowerPowerMachine),
            _ => None,
        }
    }
}

// ── SuppressionOutput ────────────────────────────────────────────────────────────────────────────

/// Downstream artifact from which a suppressed operation must be excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppressionOutput {
    GeneratedToolpaths,
    PostedGcode,
}

impl StepParam for SuppressionOutput {
    const TYPE_NAME: &'static str = "SuppressionOutput";
    const VARIANTS: &'static [&'static str] = &["generated-toolpaths", "posted-gcode"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "generated-toolpaths" => Some(Self::GeneratedToolpaths),
            "posted-gcode" => Some(Self::PostedGcode),
            _ => None,
        }
    }
}

// ── PostRejectReason ─────────────────────────────────────────────────────────────────────────────

/// Unsafe or empty post-processing condition that must be rejected with a clear error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostRejectReason {
    EmptySetup,
    UnsafeInjectedControlChars,
    ExtendedWcsUnsupported,
}

impl StepParam for PostRejectReason {
    const TYPE_NAME: &'static str = "PostRejectReason";
    const VARIANTS: &'static [&'static str] = &[
        "empty-setup",
        "unsafe-control-characters",
        "extended-wcs-unsupported",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "empty-setup" => Some(Self::EmptySetup),
            "unsafe-control-characters" => Some(Self::UnsafeInjectedControlChars),
            "extended-wcs-unsupported" => Some(Self::ExtendedWcsUnsupported),
            _ => None,
        }
    }
}

// ── SketchAnchorFace ─────────────────────────────────────────────────────────────────────────────

/// Planar CAD face to which a 3D face-anchored 2D sketch is bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchAnchorFace {
    TopPlanarFace,
    SidePlanarFacePerpendicularToSpindle,
}

impl StepParam for SketchAnchorFace {
    const TYPE_NAME: &'static str = "SketchAnchorFace";
    const VARIANTS: &'static [&'static str] = &[
        "top-planar-face",
        "side-planar-face-perpendicular-to-spindle",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "top-planar-face" => Some(Self::TopPlanarFace),
            "side-planar-face-perpendicular-to-spindle" => {
                Some(Self::SidePlanarFacePerpendicularToSpindle)
            }
            _ => None,
        }
    }
}

// ── ToolReachFinding ─────────────────────────────────────────────────────────────────────────────

/// Tool reach inspection finding asserted in reach-advisor scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolReachFinding {
    ZeroIssues,
    CriticalStickoutError,
    FluteLengthWarning,
    TightCornerWarning,
    TightCornersAndBlockedHole,
}

impl StepParam for ToolReachFinding {
    const TYPE_NAME: &'static str = "ToolReachFinding";
    const VARIANTS: &'static [&'static str] = &[
        "zero-reach-issues",
        "critical-stickout-error",
        "flute-length-warning",
        "tight-corner-warning",
        "tight-corners-and-blocked-hole",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-reach-issues" => Some(Self::ZeroIssues),
            "critical-stickout-error" => Some(Self::CriticalStickoutError),
            "flute-length-warning" => Some(Self::FluteLengthWarning),
            "tight-corner-warning" => Some(Self::TightCornerWarning),
            "tight-corners-and-blocked-hole" => Some(Self::TightCornersAndBlockedHole),
            _ => None,
        }
    }
}

// ── MaterialMatchScope ───────────────────────────────────────────────────────────────────────────

/// Material matching scope evaluated against starter tool library presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialMatchScope {
    ExactBuiltinMaterials,
    RelatedAlloyFallback,
}

impl StepParam for MaterialMatchScope {
    const TYPE_NAME: &'static str = "MaterialMatchScope";
    const VARIANTS: &'static [&'static str] =
        &["exact-builtin-materials", "related-alloy-fallback"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "exact-builtin-materials" => Some(Self::ExactBuiltinMaterials),
            "related-alloy-fallback" => Some(Self::RelatedAlloyFallback),
            _ => None,
        }
    }
}

// ── SpindleStallOutcome ──────────────────────────────────────────────────────────────────────────

/// Expected Machinability Advisor spindle-power stall outcome for a machine power tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpindleStallOutcome {
    FlagsCriticalStall,
    ReportsNoStall,
}

impl StepParam for SpindleStallOutcome {
    const TYPE_NAME: &'static str = "SpindleStallOutcome";
    const VARIANTS: &'static [&'static str] =
        &["flags-critical-spindle-stall", "reports-no-spindle-stall"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flags-critical-spindle-stall" => Some(Self::FlagsCriticalStall),
            "reports-no-spindle-stall" => Some(Self::ReportsNoStall),
            _ => None,
        }
    }
}

// ── AdvisorHazardOutcome ─────────────────────────────────────────────────────────────────────────

/// Expected Machinability Advisor critical hazard finding outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvisorHazardOutcome {
    CriticalCuttingHazard,
    ZeroCriticalHazards,
}

impl StepParam for AdvisorHazardOutcome {
    const TYPE_NAME: &'static str = "AdvisorHazardOutcome";
    const VARIANTS: &'static [&'static str] = &["critical-cutting-hazard", "zero-critical-hazards"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "critical-cutting-hazard" => Some(Self::CriticalCuttingHazard),
            "zero-critical-hazards" => Some(Self::ZeroCriticalHazards),
            _ => None,
        }
    }
}

// ── ThreadMillFault ──────────────────────────────────────────────────────────────────────────────

/// Injected helical thread milling fault verified in volumetric stock simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadMillFault {
    UnDrilledPlungeIntoSolidStock,
    OverDepthExceedingNeckReach,
}

impl StepParam for ThreadMillFault {
    const TYPE_NAME: &'static str = "ThreadMillFault";
    const VARIANTS: &'static [&'static str] = &[
        "un-drilled-plunge-into-solid-stock",
        "over-depth-exceeding-neck-reach",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "un-drilled-plunge-into-solid-stock" => Some(Self::UnDrilledPlungeIntoSolidStock),
            "over-depth-exceeding-neck-reach" => Some(Self::OverDepthExceedingNeckReach),
            _ => None,
        }
    }
}

// ── UncoveredMaterialScope ───────────────────────────────────────────────────────────────────────

/// Workpiece material scope lacking an authored cutting preset on the assigned cutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UncoveredMaterialScope {
    Target,
    Active,
}

impl StepParam for UncoveredMaterialScope {
    const TYPE_NAME: &'static str = "UncoveredMaterialScope";
    const VARIANTS: &'static [&'static str] = &["target", "active"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "target" => Some(Self::Target),
            "active" => Some(Self::Active),
            _ => None,
        }
    }
}

// ── StepRevisionChange ───────────────────────────────────────────────────────────────────────────

/// Geometric revision introduced when reloading a STEP model for associative rebinding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepRevisionChange {
    MovedBore,
    RemovedBore,
    ShiftedTopPlanarFaceHeight,
    ShiftedLoopEdge,
    RemovedEdgeLoop,
    AmbiguousFaceRematch,
}

impl StepParam for StepRevisionChange {
    const TYPE_NAME: &'static str = "StepRevisionChange";
    const VARIANTS: &'static [&'static str] = &[
        "moved-cylindrical-bore",
        "removed-cylindrical-bore",
        "shifted-top-planar-face-height",
        "shifted-loop-edge",
        "removed-edge-loop",
        "ambiguous-face-rematch",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "moved-cylindrical-bore" => Some(Self::MovedBore),
            "removed-cylindrical-bore" => Some(Self::RemovedBore),
            "shifted-top-planar-face-height" => Some(Self::ShiftedTopPlanarFaceHeight),
            "shifted-loop-edge" => Some(Self::ShiftedLoopEdge),
            "removed-edge-loop" => Some(Self::RemovedEdgeLoop),
            "ambiguous-face-rematch" => Some(Self::AmbiguousFaceRematch),
            _ => None,
        }
    }
}

// ── OperationFlagStatus ──────────────────────────────────────────────────────────────────────────

/// Post-reload operation status flag asserted after associative STEP revision reload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationFlagStatus {
    OutOfDateNeedsRegen,
    NeedsReselection,
}

impl StepParam for OperationFlagStatus {
    const TYPE_NAME: &'static str = "OperationFlagStatus";
    const VARIANTS: &'static [&'static str] = &["out-of-date-needs-regen", "needs-reselection"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "out-of-date-needs-regen" => Some(Self::OutOfDateNeedsRegen),
            "needs-reselection" => Some(Self::NeedsReselection),
            _ => None,
        }
    }
}

// ── PostDialect ──────────────────────────────────────────────────────────────────────────────────

/// Controller G-code dialect verified for probed-pin offset headers and opt-in probe macros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostDialect {
    Grbl,
    LinuxCnc,
    Carvera,
    Carvera4Axis,
}

impl StepParam for PostDialect {
    const TYPE_NAME: &'static str = "PostDialect";
    const VARIANTS: &'static [&'static str] = &["grbl", "linuxcnc", "carvera", "carvera-4-axis"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "grbl" => Some(Self::Grbl),
            "linuxcnc" => Some(Self::LinuxCnc),
            "carvera" => Some(Self::Carvera),
            "carvera-4-axis" => Some(Self::Carvera4Axis),
            _ => None,
        }
    }
}

impl PostDialect {
    /// Returns the built-in post-processor profile ID corresponding to this dialect.
    #[must_use]
    pub const fn profile_id(self) -> &'static str {
        match self {
            Self::Grbl => "grbl",
            Self::LinuxCnc => "linuxcnc",
            Self::Carvera => "carvera",
            Self::Carvera4Axis => "carvera_4axis",
        }
    }
}

// ── RotaryUnwindChoice ───────────────────────────────────────────────────────────────────────────

/// Explicit 4-axis rotary unwind mode configured on a rotary setup (`M9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryUnwindChoice {
    Continuous,
    Modulo0To360,
    WrapShortestPath,
}

impl StepParam for RotaryUnwindChoice {
    const TYPE_NAME: &'static str = "RotaryUnwindChoice";
    const VARIANTS: &'static [&'static str] =
        &["continuous", "modulo-0-to-360", "wrap-shortest-path"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "continuous" => Some(Self::Continuous),
            "modulo-0-to-360" => Some(Self::Modulo0To360),
            "wrap-shortest-path" => Some(Self::WrapShortestPath),
            _ => None,
        }
    }
}

impl RotaryUnwindChoice {
    /// Maps this step parameter to the domain [`chip_cam::RotaryUnwindMode`].
    #[must_use]
    pub const fn to_unwind_mode(self) -> chip_cam::RotaryUnwindMode {
        match self {
            Self::Continuous => chip_cam::RotaryUnwindMode::ContinuousMultiTurn,
            Self::Modulo0To360 => chip_cam::RotaryUnwindMode::Modulo0To360,
            Self::WrapShortestPath => chip_cam::RotaryUnwindMode::WrapShortestPath,
        }
    }
}

// ── ThreadMillArcMode ────────────────────────────────────────────────────────────────────────────

/// Thread milling post-processor helical arc emission mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadMillArcMode {
    NativeHelical,
    ArcSplitting,
}

impl StepParam for ThreadMillArcMode {
    const TYPE_NAME: &'static str = "ThreadMillArcMode";
    const VARIANTS: &'static [&'static str] = &["native-helical", "arc-splitting"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "native-helical" => Some(Self::NativeHelical),
            "arc-splitting" => Some(Self::ArcSplitting),
            _ => None,
        }
    }
}

// ── InchDrillMode ────────────────────────────────────────────────────────────────────────────────

/// Inch-unit peck-drilling post-processor cycle mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InchDrillMode {
    Native,
    Expanded,
}

impl StepParam for InchDrillMode {
    const TYPE_NAME: &'static str = "InchDrillMode";
    const VARIANTS: &'static [&'static str] = &["native", "expanded"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "native" => Some(Self::Native),
            "expanded" => Some(Self::Expanded),
            _ => None,
        }
    }
}

// ── InchDrillOutput ──────────────────────────────────────────────────────────────────────────────

/// Expected inch-unit peck-drilling G-code emission behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InchDrillOutput {
    CannedCyclesAtScaledCoords,
    ExpandedLinearPeckMoves,
}

impl StepParam for InchDrillOutput {
    const TYPE_NAME: &'static str = "InchDrillOutput";
    const VARIANTS: &'static [&'static str] = &[
        "canned-cycles-at-scaled-inch-coords",
        "expanded-linear-peck-moves",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "canned-cycles-at-scaled-inch-coords" => Some(Self::CannedCyclesAtScaledCoords),
            "expanded-linear-peck-moves" => Some(Self::ExpandedLinearPeckMoves),
            _ => None,
        }
    }
}

// ── TypographyStyle ──────────────────────────────────────────────────────────────────────────────

/// CAM typography geometry style placed into a 2D sketch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypographyStyle {
    Outline,
    SingleLineEngraving,
}

impl StepParam for TypographyStyle {
    const TYPE_NAME: &'static str = "TypographyStyle";
    const VARIANTS: &'static [&'static str] = &["outline", "single-line-engraving"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "outline" => Some(Self::Outline),
            "single-line-engraving" => Some(Self::SingleLineEngraving),
            _ => None,
        }
    }
}

// ── CadMeasurementMetric ─────────────────────────────────────────────────────────────────────────

/// Geometric quantity reported by the CAD measurement tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadMeasurementMetric {
    BoreDiameter,
    BoreCenterSpacing,
    ParallelFaceGap,
    DihedralAngle,
    EdgeLength,
    BoreToFace,
    MeshHitDistance,
}

impl StepParam for CadMeasurementMetric {
    const TYPE_NAME: &'static str = "CadMeasurementMetric";
    const VARIANTS: &'static [&'static str] = &[
        "bore-diameter",
        "bore-center-spacing",
        "parallel-face-gap",
        "dihedral-angle",
        "edge-length",
        "bore-to-face",
        "mesh-hit-distance",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "bore-diameter" => Some(Self::BoreDiameter),
            "bore-center-spacing" => Some(Self::BoreCenterSpacing),
            "parallel-face-gap" => Some(Self::ParallelFaceGap),
            "dihedral-angle" => Some(Self::DihedralAngle),
            "edge-length" => Some(Self::EdgeLength),
            "bore-to-face" => Some(Self::BoreToFace),
            "mesh-hit-distance" => Some(Self::MeshHitDistance),
            _ => None,
        }
    }
}

// ── SketchPrimitiveKind ──────────────────────────────────────────────────────────────────────────

/// Parametric 2D sketch primitive authored in extended sketch authoring scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchPrimitiveKind {
    Slot,
    RegularPolygon,
    ArcPolyline,
    LinearHoleGrid,
}

impl StepParam for SketchPrimitiveKind {
    const TYPE_NAME: &'static str = "SketchPrimitiveKind";
    const VARIANTS: &'static [&'static str] = &[
        "slot",
        "regular-polygon",
        "arc-polyline",
        "linear-hole-grid",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "slot" => Some(Self::Slot),
            "regular-polygon" => Some(Self::RegularPolygon),
            "arc-polyline" => Some(Self::ArcPolyline),
            "linear-hole-grid" => Some(Self::LinearHoleGrid),
            _ => None,
        }
    }
}

// ── SketchFitMode ────────────────────────────────────────────────────────────────────────────────

/// Overall dimension axis targeted when fitting a 2D drawing group while preserving aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchFitMode {
    FitWidth,
    FitHeight,
}

impl StepParam for SketchFitMode {
    const TYPE_NAME: &'static str = "SketchFitMode";
    const VARIANTS: &'static [&'static str] = &["fit-width", "fit-height"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fit-width" => Some(Self::FitWidth),
            "fit-height" => Some(Self::FitHeight),
            _ => None,
        }
    }
}

// ── InvalidGroupScaleKind ────────────────────────────────────────────────────────────────────────

/// Non-positive group scale factor kind rejected by 2D sketch group transforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidGroupScaleKind {
    ZeroScale,
    NegativeScale,
}

impl StepParam for InvalidGroupScaleKind {
    const TYPE_NAME: &'static str = "InvalidGroupScaleKind";
    const VARIANTS: &'static [&'static str] = &["zero-scale", "negative-scale"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-scale" => Some(Self::ZeroScale),
            "negative-scale" => Some(Self::NegativeScale),
            _ => None,
        }
    }
}

// ── VectorParseErrorKind ─────────────────────────────────────────────────────────────────────────

/// Format-specific 2D vector parse error expected when rejecting an invalid DXF or SVG file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorParseErrorKind {
    DxfParseError,
    SvgParseError,
}

impl StepParam for VectorParseErrorKind {
    const TYPE_NAME: &'static str = "VectorParseErrorKind";
    const VARIANTS: &'static [&'static str] = &["dxf-parse-error", "svg-parse-error"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "dxf-parse-error" => Some(Self::DxfParseError),
            "svg-parse-error" => Some(Self::SvgParseError),
            _ => None,
        }
    }
}

// ── FusionArchiveFault ───────────────────────────────────────────────────────────────────────────

/// Single invalid Fusion 360 tool archive prepared on disk for negative import testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FusionArchiveFault {
    MalformedArchive,
    PathTraversalArchive,
}

impl StepParam for FusionArchiveFault {
    const TYPE_NAME: &'static str = "FusionArchiveFault";
    const VARIANTS: &'static [&'static str] = &["malformed-archive", "path-traversal-archive"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "malformed-archive" => Some(Self::MalformedArchive),
            "path-traversal-archive" => Some(Self::PathTraversalArchive),
            _ => None,
        }
    }
}

// ── FusionArchiveErrorKind ───────────────────────────────────────────────────────────────────────

/// Concrete Fusion 360 tool archive rejection error class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FusionArchiveErrorKind {
    ArchiveParseError,
    UnsafeArchivePathError,
}

impl StepParam for FusionArchiveErrorKind {
    const TYPE_NAME: &'static str = "FusionArchiveErrorKind";
    const VARIANTS: &'static [&'static str] = &["archive-parse-error", "unsafe-archive-path-error"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "archive-parse-error" => Some(Self::ArchiveParseError),
            "unsafe-archive-path-error" => Some(Self::UnsafeArchivePathError),
            _ => None,
        }
    }
}

// ── SampleCategoryKind ───────────────────────────────────────────────────────────────────────────

/// Built-in sample catalog family opened in sample-coverage scenarios (`H11`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleCategoryKind {
    Milling2d,
    Surfacing3d,
    Rotary4Axis,
    VcarveInlay,
    WorkholdingWizards,
}

impl StepParam for SampleCategoryKind {
    const TYPE_NAME: &'static str = "SampleCategoryKind";
    const VARIANTS: &'static [&'static str] = &[
        "2d-milling",
        "3d-surfacing",
        "4-axis-rotary",
        "vcarve-inlay",
        "workholding-wizards",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "2d-milling" => Some(Self::Milling2d),
            "3d-surfacing" => Some(Self::Surfacing3d),
            "4-axis-rotary" => Some(Self::Rotary4Axis),
            "vcarve-inlay" => Some(Self::VcarveInlay),
            "workholding-wizards" => Some(Self::WorkholdingWizards),
            _ => None,
        }
    }
}

// ── MeshEdgeAssetKind ────────────────────────────────────────────────────────────────────────────

/// Triangle mesh format edge-case asset imported in `mesh_format_edge_cases.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshEdgeAssetKind {
    AsciiStlBlock,
    BinaryStlSolidHeader,
    ObjUnitCommentRelative,
    ThreeMfMirroredNestedAssembly,
    MinimalThreeMfMeterFallback,
}

impl StepParam for MeshEdgeAssetKind {
    const TYPE_NAME: &'static str = "MeshEdgeAssetKind";
    const VARIANTS: &'static [&'static str] = &[
        "ascii-stl-block",
        "binary-stl-solid-header",
        "obj-unit-comment-relative",
        "3mf-mirrored-nested-assembly",
        "minimal-3mf-meter-fallback",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "ascii-stl-block" => Some(Self::AsciiStlBlock),
            "binary-stl-solid-header" => Some(Self::BinaryStlSolidHeader),
            "obj-unit-comment-relative" => Some(Self::ObjUnitCommentRelative),
            "3mf-mirrored-nested-assembly" => Some(Self::ThreeMfMirroredNestedAssembly),
            "minimal-3mf-meter-fallback" => Some(Self::MinimalThreeMfMeterFallback),
            _ => None,
        }
    }
}

// ── MeshErrorFixture ─────────────────────────────────────────────────────────────────────────────

/// Single malformed or unsafe triangle mesh file tested in mesh rejection scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MeshErrorFixture {
    TruncatedBinaryStl,
    UnsafePath3mf,
    EmptyMeshFile,
    CorruptObjFaceIndex,
    NonFiniteBinaryStl,
    MalformedAsciiStlVertex,
    InvalidAsciiStlFloat,
    NonFiniteAsciiStlVertex,
    EmptyAsciiStlFacets,
    MalformedObjVertex,
    NonFiniteObjVertex,
    UnsupportedMeshExtension,
    Corrupt3mfZip,
    MissingModel3mf,
    Invalid3mfTransform,
    CyclicComponent3mf,
    Missing3mfObjectRef,
    OutOfBounds3mfTriangle,
    EmptyTriangles3mf,
    Malformed3mfVertexXml,
    Invalid3mfVertexFloat,
    NonFinite3mfVertex,
    Missing3mfTriangleAttr,
    Invalid3mfTriangleIndex,
    Missing3mfObjectId,
    Invalid3mfObjectId,
    NonUtf83mfModel,
    BackslashUnsafe3mf,
}

impl StepParam for MeshErrorFixture {
    const TYPE_NAME: &'static str = "MeshErrorFixture";
    const VARIANTS: &'static [&'static str] = &[
        "truncated-binary-stl",
        "unsafe-path-3mf",
        "empty-mesh-file",
        "corrupt-obj-face-index",
        "non-finite-binary-stl",
        "malformed-ascii-stl-vertex",
        "invalid-ascii-stl-float",
        "non-finite-ascii-stl-vertex",
        "empty-ascii-stl-facets",
        "malformed-obj-vertex",
        "non-finite-obj-vertex",
        "unsupported-mesh-extension",
        "corrupt-3mf-zip",
        "missing-model-3mf",
        "invalid-3mf-transform",
        "cyclic-component-3mf",
        "missing-3mf-object-ref",
        "out-of-bounds-3mf-triangle",
        "empty-triangles-3mf",
        "malformed-3mf-vertex-xml",
        "invalid-3mf-vertex-float",
        "non-finite-3mf-vertex",
        "missing-3mf-triangle-attr",
        "invalid-3mf-triangle-index",
        "missing-3mf-object-id",
        "invalid-3mf-object-id",
        "non-utf8-3mf-model",
        "backslash-unsafe-3mf",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "truncated-binary-stl" => Some(Self::TruncatedBinaryStl),
            "unsafe-path-3mf" => Some(Self::UnsafePath3mf),
            "empty-mesh-file" => Some(Self::EmptyMeshFile),
            "corrupt-obj-face-index" => Some(Self::CorruptObjFaceIndex),
            "non-finite-binary-stl" => Some(Self::NonFiniteBinaryStl),
            "malformed-ascii-stl-vertex" => Some(Self::MalformedAsciiStlVertex),
            "invalid-ascii-stl-float" => Some(Self::InvalidAsciiStlFloat),
            "non-finite-ascii-stl-vertex" => Some(Self::NonFiniteAsciiStlVertex),
            "empty-ascii-stl-facets" => Some(Self::EmptyAsciiStlFacets),
            "malformed-obj-vertex" => Some(Self::MalformedObjVertex),
            "non-finite-obj-vertex" => Some(Self::NonFiniteObjVertex),
            "unsupported-mesh-extension" => Some(Self::UnsupportedMeshExtension),
            "corrupt-3mf-zip" => Some(Self::Corrupt3mfZip),
            "missing-model-3mf" => Some(Self::MissingModel3mf),
            "invalid-3mf-transform" => Some(Self::Invalid3mfTransform),
            "cyclic-component-3mf" => Some(Self::CyclicComponent3mf),
            "missing-3mf-object-ref" => Some(Self::Missing3mfObjectRef),
            "out-of-bounds-3mf-triangle" => Some(Self::OutOfBounds3mfTriangle),
            "empty-triangles-3mf" => Some(Self::EmptyTriangles3mf),
            "malformed-3mf-vertex-xml" => Some(Self::Malformed3mfVertexXml),
            "invalid-3mf-vertex-float" => Some(Self::Invalid3mfVertexFloat),
            "non-finite-3mf-vertex" => Some(Self::NonFinite3mfVertex),
            "missing-3mf-triangle-attr" => Some(Self::Missing3mfTriangleAttr),
            "invalid-3mf-triangle-index" => Some(Self::Invalid3mfTriangleIndex),
            "missing-3mf-object-id" => Some(Self::Missing3mfObjectId),
            "invalid-3mf-object-id" => Some(Self::Invalid3mfObjectId),
            "non-utf8-3mf-model" => Some(Self::NonUtf83mfModel),
            "backslash-unsafe-3mf" => Some(Self::BackslashUnsafe3mf),
            _ => None,
        }
    }
}

// ── HersheyFontChoice ────────────────────────────────────────────────────────────────────────────

/// Built-in single-line Hershey engraving font family (`chip_sketch::HersheyFontKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HersheyFontChoice {
    SimplexSans,
    DuplexRoman,
    Monospace,
    Script,
}

impl StepParam for HersheyFontChoice {
    const TYPE_NAME: &'static str = "HersheyFontChoice";
    const VARIANTS: &'static [&'static str] =
        &["simplex-sans", "duplex-roman", "monospace", "script"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "simplex-sans" => Some(Self::SimplexSans),
            "duplex-roman" => Some(Self::DuplexRoman),
            "monospace" => Some(Self::Monospace),
            "script" => Some(Self::Script),
            _ => None,
        }
    }
}

impl HersheyFontChoice {
    /// Maps this step token to [`chip_sketch::HersheyFontKind`].
    #[must_use]
    pub const fn to_font_kind(self) -> chip_sketch::HersheyFontKind {
        match self {
            Self::SimplexSans => chip_sketch::HersheyFontKind::SimplexSans,
            Self::DuplexRoman => chip_sketch::HersheyFontKind::DuplexRoman,
            Self::Monospace => chip_sketch::HersheyFontKind::Mono,
            Self::Script => chip_sketch::HersheyFontKind::Script,
        }
    }
}

// ── SketchSnapTarget ─────────────────────────────────────────────────────────────────────────────

/// 2D sketch snapping geometric target exercised by `snap_sketch_point_2d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SketchSnapTarget {
    Grid,
    Origin,
    Endpoint,
    Midpoint,
    Center,
    Quadrant,
}

impl StepParam for SketchSnapTarget {
    const TYPE_NAME: &'static str = "SketchSnapTarget";
    const VARIANTS: &'static [&'static str] = &[
        "grid", "origin", "endpoint", "midpoint", "center", "quadrant",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "grid" => Some(Self::Grid),
            "origin" => Some(Self::Origin),
            "endpoint" => Some(Self::Endpoint),
            "midpoint" => Some(Self::Midpoint),
            "center" => Some(Self::Center),
            "quadrant" => Some(Self::Quadrant),
            _ => None,
        }
    }
}

// ── SketchPickEntityKind ─────────────────────────────────────────────────────────────────────────

/// 2D sketch entity kind targeted during interactive 2D sketch picking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SketchPickEntityKind {
    Line,
    Arc,
    Circle,
    Rectangle,
    Text,
}

impl StepParam for SketchPickEntityKind {
    const TYPE_NAME: &'static str = "SketchPickEntityKind";
    const VARIANTS: &'static [&'static str] = &["line", "arc", "circle", "rectangle", "text"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "line" => Some(Self::Line),
            "arc" => Some(Self::Arc),
            "circle" => Some(Self::Circle),
            "rectangle" => Some(Self::Rectangle),
            "text" => Some(Self::Text),
            _ => None,
        }
    }
}

// ── VectorErrorFixture ───────────────────────────────────────────────────────────────────────────

/// Single empty or malformed 2D vector drawing fixture rejected during import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VectorErrorFixture {
    MalformedDxfFile,
    MalformedSvgFile,
    EmptyDxfFile,
    MalformedSvgXml,
}

impl StepParam for VectorErrorFixture {
    const TYPE_NAME: &'static str = "VectorErrorFixture";
    const VARIANTS: &'static [&'static str] = &[
        "malformed-dxf-file",
        "malformed-svg-file",
        "empty-dxf-file",
        "malformed-svg-xml",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "malformed-dxf-file" => Some(Self::MalformedDxfFile),
            "malformed-svg-file" => Some(Self::MalformedSvgFile),
            "empty-dxf-file" => Some(Self::EmptyDxfFile),
            "malformed-svg-xml" => Some(Self::MalformedSvgXml),
            _ => None,
        }
    }
}

// ── UndercutPresetKind ───────────────────────────────────────────────────────────────────────────

/// Standard metric groove preset family applied to a slot-undercut operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndercutPresetKind {
    StandardMetricTSlot,
    StandardMetricKeyway,
}

impl StepParam for UndercutPresetKind {
    const TYPE_NAME: &'static str = "UndercutPresetKind";
    const VARIANTS: &'static [&'static str] = &["standard-metric-t-slot", "standard-metric-keyway"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "standard-metric-t-slot" => Some(Self::StandardMetricTSlot),
            "standard-metric-keyway" => Some(Self::StandardMetricKeyway),
            _ => None,
        }
    }
}

// ── ChipzUnpackFault (M2) ────────────────────────────────────────────────────────────────────────

/// Single invalid portable `.chipz` archive fault rejected during bundle unpacking (`M2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipzUnpackFault {
    OversizedArchive,
    MissingManifest,
    ChecksumMismatch,
}

impl StepParam for ChipzUnpackFault {
    const TYPE_NAME: &'static str = "ChipzUnpackFault";
    const VARIANTS: &'static [&'static str] = &[
        "chipz-oversized-archive",
        "chipz-missing-manifest",
        "chipz-checksum-mismatch",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "chipz-oversized-archive" => Some(Self::OversizedArchive),
            "chipz-missing-manifest" => Some(Self::MissingManifest),
            "chipz-checksum-mismatch" => Some(Self::ChecksumMismatch),
            _ => None,
        }
    }
}

// ── ChipzPackFault (M2) ──────────────────────────────────────────────────────────────────────────

/// Single unsafe or incomplete project fault rejected during `.chipz` bundle packing (`M2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipzPackFault {
    ExternalAsset,
    MissingModel,
}

impl StepParam for ChipzPackFault {
    const TYPE_NAME: &'static str = "ChipzPackFault";
    const VARIANTS: &'static [&'static str] = &["chipz-external-asset", "chipz-missing-model"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "chipz-external-asset" => Some(Self::ExternalAsset),
            "chipz-missing-model" => Some(Self::MissingModel),
            _ => None,
        }
    }
}

// ── StepSurfaceAssetKind (p45-m3) ────────────────────────────────────────────────────────────────

/// Curved surface, multi-hole planar, stepped holed cylinder, and nested assembly STEP assets (`p45-m3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepSurfaceAssetKind {
    FreeformCurvedStep,
    SphericalDomeStep,
    MultiHolePlateStep,
    NestedTransformedStepAssembly,
    SteppedHoledCylinderStep,
    HighKnotBsplineStep,
}

impl StepParam for StepSurfaceAssetKind {
    const TYPE_NAME: &'static str = "StepSurfaceAssetKind";
    const VARIANTS: &'static [&'static str] = &[
        "freeform-curved-step",
        "spherical-dome-step",
        "multi-hole-plate-step",
        "nested-transformed-step-assembly",
        "stepped-holed-cylinder-step",
        "high-knot-bspline-step",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "freeform-curved-step" => Some(Self::FreeformCurvedStep),
            "spherical-dome-step" => Some(Self::SphericalDomeStep),
            "multi-hole-plate-step" => Some(Self::MultiHolePlateStep),
            "nested-transformed-step-assembly" => Some(Self::NestedTransformedStepAssembly),
            "stepped-holed-cylinder-step" => Some(Self::SteppedHoledCylinderStep),
            "high-knot-bspline-step" => Some(Self::HighKnotBsplineStep),
            _ => None,
        }
    }
}

// ── CadPickFilter (p45-m3) ───────────────────────────────────────────────────────────────────────

/// Filtered 3D viewport picking mode corresponding to [`chip_cad::PickFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CadPickFilter {
    FacesOnly,
    EdgesOnly,
    EdgeLoops,
    CylindricalHolesOnly,
}

impl StepParam for CadPickFilter {
    const TYPE_NAME: &'static str = "CadPickFilter";
    const VARIANTS: &'static [&'static str] = &[
        "faces-only",
        "edges-only",
        "edge-loops",
        "cylindrical-holes-only",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "faces-only" => Some(Self::FacesOnly),
            "edges-only" => Some(Self::EdgesOnly),
            "edge-loops" => Some(Self::EdgeLoops),
            "cylindrical-holes-only" => Some(Self::CylindricalHolesOnly),
            _ => None,
        }
    }
}

impl CadPickFilter {
    /// Converts this step token into [`chip_cad::PickFilter`].
    #[must_use]
    pub const fn to_pick_filter(self) -> chip_cad::PickFilter {
        match self {
            Self::FacesOnly => chip_cad::PickFilter::FacesOnly,
            Self::EdgesOnly => chip_cad::PickFilter::EdgesOnly,
            Self::EdgeLoops => chip_cad::PickFilter::EdgeLoops,
            Self::CylindricalHolesOnly => chip_cad::PickFilter::CylindricalHolesOnly,
        }
    }
}

// ── TopologyExpansionRule (p45-m3) ───────────────────────────────────────────────────────────────

/// Connected-feature selection expansion rule in [`chip_cad::topology`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TopologyExpansionRule {
    OpenEdgeChain,
    CoplanarFaces,
    MatchingDiameterHoles,
    CoaxialBores,
}

impl StepParam for TopologyExpansionRule {
    const TYPE_NAME: &'static str = "TopologyExpansionRule";
    const VARIANTS: &'static [&'static str] = &[
        "open-edge-chain",
        "coplanar-faces",
        "matching-diameter-holes",
        "coaxial-bores",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "open-edge-chain" => Some(Self::OpenEdgeChain),
            "coplanar-faces" => Some(Self::CoplanarFaces),
            "matching-diameter-holes" => Some(Self::MatchingDiameterHoles),
            "coaxial-bores" => Some(Self::CoaxialBores),
            _ => None,
        }
    }
}

// ── ExtendedCadMeasureMetric (p45-m3) ────────────────────────────────────────────────────────────

/// Extended two-entity measurement metric verified alongside copyable readout (`p45-m3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedCadMeasureMetric {
    VertexToVertexDistance,
    PointToPlaneDistance,
    CoaxialBoreAlignment,
}

impl StepParam for ExtendedCadMeasureMetric {
    const TYPE_NAME: &'static str = "ExtendedCadMeasureMetric";
    const VARIANTS: &'static [&'static str] = &[
        "vertex-to-vertex-distance",
        "point-to-plane-distance",
        "coaxial-bore-alignment",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "vertex-to-vertex-distance" => Some(Self::VertexToVertexDistance),
            "point-to-plane-distance" => Some(Self::PointToPlaneDistance),
            "coaxial-bore-alignment" => Some(Self::CoaxialBoreAlignment),
            _ => None,
        }
    }
}

// ── ModelTransformAction (p45-m3) ────────────────────────────────────────────────────────────────

/// Non-destructive orientation or reflection preset applied to a CAD model (`p45-m3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelTransformAction {
    ConvertYUpToZUp,
    MirrorAcrossYzPlane,
}

impl StepParam for ModelTransformAction {
    const TYPE_NAME: &'static str = "ModelTransformAction";
    const VARIANTS: &'static [&'static str] = &["convert-y-up-to-z-up", "mirror-across-yz-plane"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "convert-y-up-to-z-up" => Some(Self::ConvertYUpToZUp),
            "mirror-across-yz-plane" => Some(Self::MirrorAcrossYzPlane),
            _ => None,
        }
    }
}

// ── ProjectValidationFault (p45-m3) ──────────────────────────────────────────────────────────────

/// Individual invalid project configuration rule verified by project validation (`p45-m3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectValidationFault {
    MissingToolReference,
    ZeroSpindleSpeed,
    ExcludedTargetBody,
    RotaryOpOn3AxisMachine,
}

impl StepParam for ProjectValidationFault {
    const TYPE_NAME: &'static str = "ProjectValidationFault";
    const VARIANTS: &'static [&'static str] = &[
        "missing-tool-reference",
        "zero-spindle-speed",
        "excluded-target-body",
        "rotary-op-on-3-axis-machine",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "missing-tool-reference" => Some(Self::MissingToolReference),
            "zero-spindle-speed" => Some(Self::ZeroSpindleSpeed),
            "excluded-target-body" => Some(Self::ExcludedTargetBody),
            "rotary-op-on-3-axis-machine" => Some(Self::RotaryOpOn3AxisMachine),
            _ => None,
        }
    }
}

// ── MachineLimitViolation ────────────────────────────────────────────────────────────────────────

/// Single-fault machine-limit violation verified independently by project validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MachineLimitViolation {
    SpindleRpmExceedsMax,
    FeedrateExceedsMax,
    RotaryOpOn3AxisMachine,
    ZeroRotaryClearance,
}

impl StepParam for MachineLimitViolation {
    const TYPE_NAME: &'static str = "MachineLimitViolation";
    const VARIANTS: &'static [&'static str] = &[
        "spindle-rpm-exceeds-max",
        "feedrate-exceeds-max",
        "rotary-op-on-3-axis-machine",
        "zero-rotary-clearance",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "spindle-rpm-exceeds-max" => Some(Self::SpindleRpmExceedsMax),
            "feedrate-exceeds-max" => Some(Self::FeedrateExceedsMax),
            "rotary-op-on-3-axis-machine" => Some(Self::RotaryOpOn3AxisMachine),
            "zero-rotary-clearance" => Some(Self::ZeroRotaryClearance),
            _ => None,
        }
    }
}

// ── PortableBundleFault & PortableBundleErrorKind ────────────────────────────────────────────────

/// Single-fault `.chipz` archive fixture kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortableBundleFault {
    CorruptedChipzBundle,
    PathTraversalChipzBundle,
}

impl StepParam for PortableBundleFault {
    const TYPE_NAME: &'static str = "PortableBundleFault";
    const VARIANTS: &'static [&'static str] =
        &["corrupted-chipz-bundle", "path-traversal-chipz-bundle"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "corrupted-chipz-bundle" => Some(Self::CorruptedChipzBundle),
            "path-traversal-chipz-bundle" => Some(Self::PathTraversalChipzBundle),
            _ => None,
        }
    }
}

/// Concrete unpack error class asserted for malformed or unsafe `.chipz` bundles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortableBundleErrorKind {
    ArchiveCorrupt,
    UnsafeArchivePath,
}

impl StepParam for PortableBundleErrorKind {
    const TYPE_NAME: &'static str = "PortableBundleErrorKind";
    const VARIANTS: &'static [&'static str] = &["archive-corrupt", "unsafe-archive-path"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "archive-corrupt" => Some(Self::ArchiveCorrupt),
            "unsafe-archive-path" => Some(Self::UnsafeArchivePath),
            _ => None,
        }
    }
}

// ── InvalidProjectFileFault & ProjectOpenErrorKind ───────────────────────────────────────────────

/// Single-fault `.chip.toml` project file fixture kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidProjectFileFault {
    CorruptedProjectToml,
    UnsupportedFutureSchema,
}

impl StepParam for InvalidProjectFileFault {
    const TYPE_NAME: &'static str = "InvalidProjectFileFault";
    const VARIANTS: &'static [&'static str] =
        &["corrupted-project-toml", "unsupported-future-schema"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "corrupted-project-toml" => Some(Self::CorruptedProjectToml),
            "unsupported-future-schema" => Some(Self::UnsupportedFutureSchema),
            _ => None,
        }
    }
}

/// Concrete project-open error class asserted for invalid `.chip.toml` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectOpenErrorKind {
    TomlParseError,
    UnsupportedSchemaVersion,
}

impl StepParam for ProjectOpenErrorKind {
    const TYPE_NAME: &'static str = "ProjectOpenErrorKind";
    const VARIANTS: &'static [&'static str] = &["toml-parse-error", "unsupported-schema-version"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "toml-parse-error" => Some(Self::TomlParseError),
            "unsupported-schema-version" => Some(Self::UnsupportedSchemaVersion),
            _ => None,
        }
    }
}

// ── BackplotStockShape ───────────────────────────────────────────────────────────────────────────

/// Explicit stock shape bound to standalone G-code backplot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotStockShape {
    ExplicitBox,
    ExplicitCylinder,
}

impl StepParam for BackplotStockShape {
    const TYPE_NAME: &'static str = "BackplotStockShape";
    const VARIANTS: &'static [&'static str] = &["explicit-box", "explicit-cylinder"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "explicit-box" => Some(Self::ExplicitBox),
            "explicit-cylinder" => Some(Self::ExplicitCylinder),
            _ => None,
        }
    }
}

// ── FixtureAssetValidationFault & ValidationSeverityKind ─────────────────────────────────────────

/// Single-fault workholding fixture or project asset validation fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureAssetValidationFault {
    InvalidVBlock,
    InvalidParallels,
    Invalid123Block,
    MissingImportedFixture,
    NegativeSharedKeepout,
    UnregisteredSketchAsset,
}

impl StepParam for FixtureAssetValidationFault {
    const TYPE_NAME: &'static str = "FixtureAssetValidationFault";
    const VARIANTS: &'static [&'static str] = &[
        "invalid-v-block",
        "invalid-parallels",
        "invalid-1-2-3-block",
        "missing-imported-fixture",
        "negative-shared-keepout",
        "unregistered-sketch-asset",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "invalid-v-block" => Some(Self::InvalidVBlock),
            "invalid-parallels" => Some(Self::InvalidParallels),
            "invalid-1-2-3-block" => Some(Self::Invalid123Block),
            "missing-imported-fixture" => Some(Self::MissingImportedFixture),
            "negative-shared-keepout" => Some(Self::NegativeSharedKeepout),
            "unregistered-sketch-asset" => Some(Self::UnregisteredSketchAsset),
            _ => None,
        }
    }
}

/// Validation diagnostic severity asserted in single-fault validation outlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSeverityKind {
    Error,
    Warning,
}

impl StepParam for ValidationSeverityKind {
    const TYPE_NAME: &'static str = "ValidationSeverityKind";
    const VARIANTS: &'static [&'static str] = &["error", "warning"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "error" => Some(Self::Error),
            "warning" => Some(Self::Warning),
            _ => None,
        }
    }
}

// ── CAD & Mesh Rejection / Outline Enums ─────────────────────────────────────────────────────────

/// Concrete error class returned when rejecting an invalid STL, OBJ, or 3MF mesh fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshImportErrorClass {
    MeshParseError,
    UnsafeArchivePath,
    EmptyInput,
    UnsupportedMeshFormat,
}

impl StepParam for MeshImportErrorClass {
    const TYPE_NAME: &'static str = "MeshImportErrorClass";
    const VARIANTS: &'static [&'static str] = &[
        "mesh-parse-error",
        "unsafe-archive-path",
        "empty-input",
        "unsupported-mesh-format",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "mesh-parse-error" => Some(Self::MeshParseError),
            "unsafe-archive-path" => Some(Self::UnsafeArchivePath),
            "empty-input" => Some(Self::EmptyInput),
            "unsupported-mesh-format" => Some(Self::UnsupportedMeshFormat),
            _ => None,
        }
    }
}

/// Extended 3MF/OBJ mesh format asset kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedMeshAssetKind {
    ThreeMfNativeUnits,
    ThreeMfMultiObject,
    ObjNgonMesh,
}

impl StepParam for ExtendedMeshAssetKind {
    const TYPE_NAME: &'static str = "ExtendedMeshAssetKind";
    const VARIANTS: &'static [&'static str] =
        &["3mf-native-units", "3mf-multi-object", "obj-ngon-mesh"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "3mf-native-units" => Some(Self::ThreeMfNativeUnits),
            "3mf-multi-object" => Some(Self::ThreeMfMultiObject),
            "obj-ngon-mesh" => Some(Self::ObjNgonMesh),
            _ => None,
        }
    }
}

/// Malformed or path-traversal triangle mesh archive fixture kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshArchiveFault {
    CorruptMeshArchive,
    PathTraversalMeshArchive,
}

impl StepParam for MeshArchiveFault {
    const TYPE_NAME: &'static str = "MeshArchiveFault";
    const VARIANTS: &'static [&'static str] =
        &["corrupt-mesh-archive", "path-traversal-mesh-archive"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "corrupt-mesh-archive" => Some(Self::CorruptMeshArchive),
            "path-traversal-mesh-archive" => Some(Self::PathTraversalMeshArchive),
            _ => None,
        }
    }
}

/// Concrete rejection error class for corrupt or path-traversal triangle mesh archives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshArchiveErrorKind {
    ArchiveParseError,
    UnsafeArchivePathError,
}

impl StepParam for MeshArchiveErrorKind {
    const TYPE_NAME: &'static str = "MeshArchiveErrorKind";
    const VARIANTS: &'static [&'static str] = &["archive-parse-error", "unsafe-archive-path-error"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "archive-parse-error" => Some(Self::ArchiveParseError),
            "unsafe-archive-path-error" => Some(Self::UnsafeArchivePathError),
            _ => None,
        }
    }
}

/// Invalid non-positive model scale factor category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidModelScaleKind {
    ZeroScale,
    NegativeScale,
}

impl StepParam for InvalidModelScaleKind {
    const TYPE_NAME: &'static str = "InvalidModelScaleKind";
    const VARIANTS: &'static [&'static str] = &["zero-scale", "negative-scale"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-scale" => Some(Self::ZeroScale),
            "negative-scale" => Some(Self::NegativeScale),
            _ => None,
        }
    }
}

/// Extended single-target entity measurement metric (`edge-length`, `bore-to-face`, `mesh-hit-distance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityMeasureMetric {
    EdgeLength,
    BoreToFace,
    MeshHitDistance,
}

impl StepParam for EntityMeasureMetric {
    const TYPE_NAME: &'static str = "EntityMeasureMetric";
    const VARIANTS: &'static [&'static str] = &["edge-length", "bore-to-face", "mesh-hit-distance"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "edge-length" => Some(Self::EdgeLength),
            "bore-to-face" => Some(Self::BoreToFace),
            "mesh-hit-distance" => Some(Self::MeshHitDistance),
            _ => None,
        }
    }
}

/// Invalid STEP file fixture kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidStepFixture {
    EmptyStepFile,
    MalformedStepFile,
}

impl StepParam for InvalidStepFixture {
    const TYPE_NAME: &'static str = "InvalidStepFixture";
    const VARIANTS: &'static [&'static str] = &["empty-step-file", "malformed-step-file"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "empty-step-file" => Some(Self::EmptyStepFile),
            "malformed-step-file" => Some(Self::MalformedStepFile),
            _ => None,
        }
    }
}

/// Concrete STEP import rejection error class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepImportErrorClass {
    EmptyInput,
    StepParseError,
}

impl StepParam for StepImportErrorClass {
    const TYPE_NAME: &'static str = "StepImportErrorClass";
    const VARIANTS: &'static [&'static str] = &["empty-input", "step-parse-error"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "empty-input" => Some(Self::EmptyInput),
            "step-parse-error" => Some(Self::StepParseError),
            _ => None,
        }
    }
}

/// Curved STEP surface asset kind (`freeform-curved-step` vs `spherical-dome-step`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurvedStepKind {
    FreeformCurvedStep,
    SphericalDomeStep,
}

impl StepParam for CurvedStepKind {
    const TYPE_NAME: &'static str = "CurvedStepKind";
    const VARIANTS: &'static [&'static str] = &["freeform-curved-step", "spherical-dome-step"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "freeform-curved-step" => Some(Self::FreeformCurvedStep),
            "spherical-dome-step" => Some(Self::SphericalDomeStep),
            _ => None,
        }
    }
}

/// Associative STEP reload warning change (`removed-edge-loop` vs `ambiguous-face-rematch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadWarningChange {
    RemovedEdgeLoop,
    AmbiguousFaceRematch,
}

impl StepParam for ReloadWarningChange {
    const TYPE_NAME: &'static str = "ReloadWarningChange";
    const VARIANTS: &'static [&'static str] = &["removed-edge-loop", "ambiguous-face-rematch"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "removed-edge-loop" => Some(Self::RemovedEdgeLoop),
            "ambiguous-face-rematch" => Some(Self::AmbiguousFaceRematch),
            _ => None,
        }
    }
}

/// Featured STEP plate transform kind (`fit-axis-scale`, `non-uniform-scale`, `yz-mirror`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeaturedStepTransformKind {
    FitAxisScale,
    NonUniformScale,
    YzMirror,
}

impl StepParam for FeaturedStepTransformKind {
    const TYPE_NAME: &'static str = "FeaturedStepTransformKind";
    const VARIANTS: &'static [&'static str] = &["fit-axis-scale", "non-uniform-scale", "yz-mirror"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fit-axis-scale" => Some(Self::FitAxisScale),
            "non-uniform-scale" => Some(Self::NonUniformScale),
            "yz-mirror" => Some(Self::YzMirror),
            _ => None,
        }
    }
}
