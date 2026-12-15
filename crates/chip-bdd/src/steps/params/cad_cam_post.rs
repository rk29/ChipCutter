//! Closed-set [`StepParam`] domain enums for CAD, Sketches, Tools, Materials, CAM, Project,
//! Validation, and Post-Processing BDD step templates.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ValidationOutcome>();
    reg.register_param::<EnableDisable>();
    reg.register_param::<ProfileKind>();
    reg.register_param::<ImportAssetKind>();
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
    reg.register_param::<InvalidAssetFixture>();
    reg.register_param::<FileLoadAction>();
    reg.register_param::<InvalidAssetTarget>();
    reg.register_param::<InvalidAssetFault>();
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
    reg.register_param::<SketchEntityEdit>();
    reg.register_param::<SampleCategoryKind>();
    reg.register_param::<MeshEdgeAssetKind>();
    reg.register_param::<MeshErrorFixture>();
    reg.register_param::<HersheyFontChoice>();
    reg.register_param::<SketchSnapTarget>();
    reg.register_param::<SketchPickEntityKind>();
    reg.register_param::<VectorErrorFixture>();
    reg.register_param::<UndercutPresetKind>();
}

// ── ValidationOutcome ────────────────────────────────────────────────────────────────────────────

/// Project validation diagnostic outcome asserted across validation scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationOutcome {
    ZeroErrors,
    ValidationError,
    ValidationWarning,
}

impl StepParam for ValidationOutcome {
    const TYPE_NAME: &'static str = "ValidationOutcome";
    const VARIANTS: &'static [&'static str] =
        &["zero-errors", "validation-error", "validation-warning"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-errors" => Some(Self::ZeroErrors),
            "validation-error" => Some(Self::ValidationError),
            "validation-warning" => Some(Self::ValidationWarning),
            _ => None,
        }
    }
}

// ── EnableDisable ────────────────────────────────────────────────────────────────────────────────

/// Binary feature toggle verb (`disable` vs `enable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnableDisable {
    Disable,
    Enable,
}

impl StepParam for EnableDisable {
    const TYPE_NAME: &'static str = "EnableDisable";
    const VARIANTS: &'static [&'static str] = &["disable", "enable"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "disable" => Some(Self::Disable),
            "enable" => Some(Self::Enable),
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

// ── ImportAssetKind ──────────────────────────────────────────────────────────────────────────────

/// External CAD, vector, or tool library asset imported in import scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportAssetKind {
    StepModel,
    MultiBodyStep,
    StepAssembly,
    DxfInchOverride,
    TriangleMeshInchOverride,
    SvgWithDpiScale,
    Fusion360ToolLibrary,
    ThreeMfNativeUnits,
    ThreeMfMultiObject,
    ObjNgonMesh,
    DxfArcsSplinesBlocks,
    SvgNestedTransforms,
    Fusion360JsonLibrary,
}

impl StepParam for ImportAssetKind {
    const TYPE_NAME: &'static str = "ImportAssetKind";
    const VARIANTS: &'static [&'static str] = &[
        "step-model",
        "multi-body-step",
        "step-assembly",
        "dxf-inch-override",
        "triangle-mesh-inch-override",
        "svg-with-dpi-scale",
        "fusion-360-tool-library",
        "3mf-native-units",
        "3mf-multi-object",
        "obj-ngon-mesh",
        "dxf-arcs-splines-blocks",
        "svg-nested-transforms",
        "fusion-360-json-library",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "step-model" => Some(Self::StepModel),
            "multi-body-step" => Some(Self::MultiBodyStep),
            "step-assembly" => Some(Self::StepAssembly),
            "dxf-inch-override" => Some(Self::DxfInchOverride),
            "triangle-mesh-inch-override" => Some(Self::TriangleMeshInchOverride),
            "svg-with-dpi-scale" => Some(Self::SvgWithDpiScale),
            "fusion-360-tool-library" => Some(Self::Fusion360ToolLibrary),
            "3mf-native-units" => Some(Self::ThreeMfNativeUnits),
            "3mf-multi-object" => Some(Self::ThreeMfMultiObject),
            "obj-ngon-mesh" => Some(Self::ObjNgonMesh),
            "dxf-arcs-splines-blocks" => Some(Self::DxfArcsSplinesBlocks),
            "svg-nested-transforms" => Some(Self::SvgNestedTransforms),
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
    TightCornersAndBlockedHole,
}

impl StepParam for ToolReachFinding {
    const TYPE_NAME: &'static str = "ToolReachFinding";
    const VARIANTS: &'static [&'static str] = &[
        "zero-reach-issues",
        "critical-stickout-error",
        "flute-length-warning",
        "tight-corners-and-blocked-hole",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-reach-issues" => Some(Self::ZeroIssues),
            "critical-stickout-error" => Some(Self::CriticalStickoutError),
            "flute-length-warning" => Some(Self::FluteLengthWarning),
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

// ── InvalidAssetFixture ──────────────────────────────────────────────────────────────────────────

/// Malformed, corrupted, unsupported-version, or path-traversal asset prepared on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidAssetFixture {
    EmptyStepFile,
    MalformedStepFile,
    InvalidMeshArchive,
    MalformedVectorFile,
    InvalidFusionArchives,
    InvalidProjectFiles,
    InvalidChipzBundles,
    GCodeOversizedFile,
    ThreeMfOversizedArchive,
    CorruptFontFile,
    ChipzSecurityMatrix,
}

impl StepParam for InvalidAssetFixture {
    const TYPE_NAME: &'static str = "InvalidAssetFixture";
    const VARIANTS: &'static [&'static str] = &[
        "empty-step-file",
        "malformed-step-file",
        "invalid-mesh-archive",
        "malformed-vector-file",
        "invalid-fusion-archives",
        "invalid-project-files",
        "invalid-chipz-bundles",
        "gcode-oversized-file",
        "3mf-oversized-archive",
        "corrupt-font-file",
        "chipz-security-matrix",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "empty-step-file" => Some(Self::EmptyStepFile),
            "malformed-step-file" => Some(Self::MalformedStepFile),
            "invalid-mesh-archive" => Some(Self::InvalidMeshArchive),
            "malformed-vector-file" => Some(Self::MalformedVectorFile),
            "invalid-fusion-archives" => Some(Self::InvalidFusionArchives),
            "invalid-project-files" => Some(Self::InvalidProjectFiles),
            "invalid-chipz-bundles" => Some(Self::InvalidChipzBundles),
            "gcode-oversized-file" => Some(Self::GCodeOversizedFile),
            "3mf-oversized-archive" => Some(Self::ThreeMfOversizedArchive),
            "corrupt-font-file" => Some(Self::CorruptFontFile),
            "chipz-security-matrix" => Some(Self::ChipzSecurityMatrix),
            _ => None,
        }
    }
}

// ── FileLoadAction ───────────────────────────────────────────────────────────────────────────────

/// File or archive loading verb (`import`, `open`, `unpack`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileLoadAction {
    Import,
    Open,
    Unpack,
}

impl StepParam for FileLoadAction {
    const TYPE_NAME: &'static str = "FileLoadAction";
    const VARIANTS: &'static [&'static str] = &["import", "open", "unpack"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "import" => Some(Self::Import),
            "open" => Some(Self::Open),
            "unpack" => Some(Self::Unpack),
            _ => None,
        }
    }
}

// ── InvalidAssetTarget ───────────────────────────────────────────────────────────────────────────

/// Target invalid file/bundle kind passed to a negative load attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidAssetTarget {
    File,
    ProjectFiles,
    ChipzBundles,
}

impl StepParam for InvalidAssetTarget {
    const TYPE_NAME: &'static str = "InvalidAssetTarget";
    const VARIANTS: &'static [&'static str] = &["file", "project-files", "chipz-bundles"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "file" => Some(Self::File),
            "project-files" => Some(Self::ProjectFiles),
            "chipz-bundles" => Some(Self::ChipzBundles),
            _ => None,
        }
    }
}

// ── InvalidAssetFault ────────────────────────────────────────────────────────────────────────────

/// Specific malformed/corrupt/path-traversal/future-version fault rejected during loading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidAssetFault {
    InvalidFile,
    MalformedFusionArchive,
    PathTraversalFusionArchive,
    CorruptedProjectFile,
    UnsupportedFutureProjectVersion,
    CorruptedChipzBundle,
    PathTraversalChipzBundle,
    GCodeOversizedFile,
    ThreeMfOversizedArchive,
    CorruptFontFile,
    ChipzOversizedArchive,
    ChipzExternalAsset,
    ChipzMissingManifest,
    ChipzMissingModel,
    ChipzChecksumMismatch,
}

impl StepParam for InvalidAssetFault {
    const TYPE_NAME: &'static str = "InvalidAssetFault";
    const VARIANTS: &'static [&'static str] = &[
        "invalid-file",
        "malformed-fusion-360-archive",
        "path-traversal-fusion-360-archive",
        "corrupted-project-file",
        "unsupported-future-project-version",
        "corrupted-chipz-bundle",
        "path-traversal-chipz-bundle",
        "gcode-oversized-file",
        "3mf-oversized-archive",
        "corrupt-font-file",
        "chipz-oversized-archive",
        "chipz-external-asset",
        "chipz-missing-manifest",
        "chipz-missing-model",
        "chipz-checksum-mismatch",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "invalid-file" => Some(Self::InvalidFile),
            "malformed-fusion-360-archive" => Some(Self::MalformedFusionArchive),
            "path-traversal-fusion-360-archive" => Some(Self::PathTraversalFusionArchive),
            "corrupted-project-file" => Some(Self::CorruptedProjectFile),
            "unsupported-future-project-version" => Some(Self::UnsupportedFutureProjectVersion),
            "corrupted-chipz-bundle" => Some(Self::CorruptedChipzBundle),
            "path-traversal-chipz-bundle" => Some(Self::PathTraversalChipzBundle),
            "gcode-oversized-file" => Some(Self::GCodeOversizedFile),
            "3mf-oversized-archive" => Some(Self::ThreeMfOversizedArchive),
            "corrupt-font-file" => Some(Self::CorruptFontFile),
            "chipz-oversized-archive" => Some(Self::ChipzOversizedArchive),
            "chipz-external-asset" => Some(Self::ChipzExternalAsset),
            "chipz-missing-manifest" => Some(Self::ChipzMissingManifest),
            "chipz-missing-model" => Some(Self::ChipzMissingModel),
            "chipz-checksum-mismatch" => Some(Self::ChipzChecksumMismatch),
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
}

impl StepParam for StepRevisionChange {
    const TYPE_NAME: &'static str = "StepRevisionChange";
    const VARIANTS: &'static [&'static str] = &[
        "moved-cylindrical-bore",
        "removed-cylindrical-bore",
        "shifted-top-planar-face-height",
        "shifted-loop-edge",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "moved-cylindrical-bore" => Some(Self::MovedBore),
            "removed-cylindrical-bore" => Some(Self::RemovedBore),
            "shifted-top-planar-face-height" => Some(Self::ShiftedTopPlanarFaceHeight),
            "shifted-loop-edge" => Some(Self::ShiftedLoopEdge),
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

// ── SketchEntityEdit ─────────────────────────────────────────────────────────────────────────────

/// Mutation applied to the active entity in a 2D sketch (`move` vs `remove`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchEntityEdit {
    Move,
    Remove,
}

impl StepParam for SketchEntityEdit {
    const TYPE_NAME: &'static str = "SketchEntityEdit";
    const VARIANTS: &'static [&'static str] = &["move", "remove"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "move" => Some(Self::Move),
            "remove" => Some(Self::Remove),
            _ => None,
        }
    }
}

// ── SampleCategoryKind ───────────────────────────────────────────────────────────────────────────

/// Built-in sample and tutorial catalog family opened in sample-coverage scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleCategoryKind {
    Milling2d,
    Surfacing3d,
    Rotary4Axis,
    VcarveInlay,
    WorkholdingWizards,
    Tutorials2dAnd3d,
}

impl StepParam for SampleCategoryKind {
    const TYPE_NAME: &'static str = "SampleCategoryKind";
    const VARIANTS: &'static [&'static str] = &[
        "2d-milling",
        "3d-surfacing",
        "4-axis-rotary",
        "vcarve-inlay",
        "workholding-wizards",
        "2d-and-3d-tutorials",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "2d-milling" => Some(Self::Milling2d),
            "3d-surfacing" => Some(Self::Surfacing3d),
            "4-axis-rotary" => Some(Self::Rotary4Axis),
            "vcarve-inlay" => Some(Self::VcarveInlay),
            "workholding-wizards" => Some(Self::WorkholdingWizards),
            "2d-and-3d-tutorials" => Some(Self::Tutorials2dAnd3d),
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
    EmptyDxfFile,
    MalformedSvgXml,
}

impl StepParam for VectorErrorFixture {
    const TYPE_NAME: &'static str = "VectorErrorFixture";
    const VARIANTS: &'static [&'static str] = &["empty-dxf-file", "malformed-svg-xml"];

    fn parse(token: &str) -> Option<Self> {
        match token {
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
