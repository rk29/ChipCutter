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
    reg.register_param::<ToolChangePostTarget>();
    reg.register_param::<ToolReachFinding>();
    reg.register_param::<MaterialMatchScope>();
    reg.register_param::<SpindleStallOutcome>();
    reg.register_param::<AdvisorHazardOutcome>();
    reg.register_param::<OverhangReachCutter>();
    reg.register_param::<ThreadMillFault>();
    reg.register_param::<UncoveredMaterialScope>();
    reg.register_param::<InvalidAssetFixture>();
    reg.register_param::<FileLoadAction>();
    reg.register_param::<InvalidAssetTarget>();
    reg.register_param::<InvalidAssetFault>();
    reg.register_param::<StepRevisionChange>();
    reg.register_param::<OperationFlagStatus>();
    reg.register_param::<PostDialect>();
    reg.register_param::<ThreadMillArcMode>();
    reg.register_param::<InchDrillMode>();
    reg.register_param::<InchDrillOutput>();
    reg.register_param::<TypographyStyle>();
    reg.register_param::<CadMeasurementMetric>();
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
        &["zero errors", "a validation error", "a validation warning"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero errors" => Some(Self::ZeroErrors),
            "a validation error" => Some(Self::ValidationError),
            "a validation warning" => Some(Self::ValidationWarning),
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
    DxfInchOverride,
    TriangleMeshInchOverride,
    SvgWithDpiScale,
    Fusion360ToolLibrary,
}

impl StepParam for ImportAssetKind {
    const TYPE_NAME: &'static str = "ImportAssetKind";
    const VARIANTS: &'static [&'static str] = &[
        "STEP model",
        "DXF drawing with an inch unit override",
        "triangle mesh with an inch unit override",
        "SVG artwork with a configured DPI scale",
        "Fusion 360 tool library",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "STEP model" => Some(Self::StepModel),
            "DXF drawing with an inch unit override" => Some(Self::DxfInchOverride),
            "triangle mesh with an inch unit override" => Some(Self::TriangleMeshInchOverride),
            "SVG artwork with a configured DPI scale" => Some(Self::SvgWithDpiScale),
            "Fusion 360 tool library" => Some(Self::Fusion360ToolLibrary),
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
    const VARIANTS: &'static [&'static str] = &["higher-power mill", "lower-power machine"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "higher-power mill" => Some(Self::HigherPowerMill),
            "lower-power machine" => Some(Self::LowerPowerMachine),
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
    const VARIANTS: &'static [&'static str] = &["generated toolpaths", "posted G-code"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "generated toolpaths" => Some(Self::GeneratedToolpaths),
            "posted G-code" => Some(Self::PostedGcode),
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
}

impl StepParam for PostRejectReason {
    const TYPE_NAME: &'static str = "PostRejectReason";
    const VARIANTS: &'static [&'static str] =
        &["empty setup", "unsafe injected control characters"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "empty setup" => Some(Self::EmptySetup),
            "unsafe injected control characters" => Some(Self::UnsafeInjectedControlChars),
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
        "its top planar face",
        "a side planar face perpendicular to the setup spindle axis",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "its top planar face" => Some(Self::TopPlanarFace),
            "a side planar face perpendicular to the setup spindle axis" => {
                Some(Self::SidePlanarFacePerpendicularToSpindle)
            }
            _ => None,
        }
    }
}

// ── ToolChangePostTarget ─────────────────────────────────────────────────────────────────────────

/// Multi-tool posting target profile (`ATC-capable machine` vs `split-by-tool post-processor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolChangePostTarget {
    AtcCapableMachine,
    SplitByToolPostProcessor,
}

impl StepParam for ToolChangePostTarget {
    const TYPE_NAME: &'static str = "ToolChangePostTarget";
    const VARIANTS: &'static [&'static str] =
        &["an ATC-capable machine", "a split-by-tool post-processor"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "an ATC-capable machine" => Some(Self::AtcCapableMachine),
            "a split-by-tool post-processor" => Some(Self::SplitByToolPostProcessor),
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
        "zero reach issues",
        "a critical stickout error",
        "a flute-length warning",
        "tight concave corners and a blocked hole",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero reach issues" => Some(Self::ZeroIssues),
            "a critical stickout error" => Some(Self::CriticalStickoutError),
            "a flute-length warning" => Some(Self::FluteLengthWarning),
            "tight concave corners and a blocked hole" => Some(Self::TightCornersAndBlockedHole),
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
    const VARIANTS: &'static [&'static str] = &[
        "exact built-in workpiece materials",
        "a related alloy without an exact preset",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "exact built-in workpiece materials" => Some(Self::ExactBuiltinMaterials),
            "a related alloy without an exact preset" => Some(Self::RelatedAlloyFallback),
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
    const VARIANTS: &'static [&'static str] = &[
        "flags a critical spindle-power stall",
        "reports no spindle-power stall",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flags a critical spindle-power stall" => Some(Self::FlagsCriticalStall),
            "reports no spindle-power stall" => Some(Self::ReportsNoStall),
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
    const VARIANTS: &'static [&'static str] =
        &["a critical cutting hazard", "zero critical hazards"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "a critical cutting hazard" => Some(Self::CriticalCuttingHazard),
            "zero critical hazards" => Some(Self::ZeroCriticalHazards),
            _ => None,
        }
    }
}

// ── OverhangReachCutter ──────────────────────────────────────────────────────────────────────────

/// Cutter reach limitation configuration tested on the overhanging T-flange part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverhangReachCutter {
    ReducedFluteWiderShank,
    LimitedStickout,
}

impl StepParam for OverhangReachCutter {
    const TYPE_NAME: &'static str = "OverhangReachCutter";
    const VARIANTS: &'static [&'static str] = &["reduced-flute wider-shank", "limited-stickout"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "reduced-flute wider-shank" => Some(Self::ReducedFluteWiderShank),
            "limited-stickout" => Some(Self::LimitedStickout),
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
        "un-drilled plunge into solid stock",
        "over-depth pass exceeding cutter neck reach",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "un-drilled plunge into solid stock" => Some(Self::UnDrilledPlungeIntoSolidStock),
            "over-depth pass exceeding cutter neck reach" => {
                Some(Self::OverDepthExceedingNeckReach)
            }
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
}

impl StepParam for InvalidAssetFixture {
    const TYPE_NAME: &'static str = "InvalidAssetFixture";
    const VARIANTS: &'static [&'static str] = &[
        "an empty STEP file",
        "a malformed or geometry-less STEP file",
        "a malformed or path-traversal triangle mesh archive",
        "a malformed DXF or SVG vector file",
        "malformed and path-traversal Fusion 360 tool archives",
        "corrupted and future-format project files",
        "corrupted and path-traversal portable .chipz bundles",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "an empty STEP file" => Some(Self::EmptyStepFile),
            "a malformed or geometry-less STEP file" => Some(Self::MalformedStepFile),
            "a malformed or path-traversal triangle mesh archive" => Some(Self::InvalidMeshArchive),
            "a malformed DXF or SVG vector file" => Some(Self::MalformedVectorFile),
            "malformed and path-traversal Fusion 360 tool archives" => {
                Some(Self::InvalidFusionArchives)
            }
            "corrupted and future-format project files" => Some(Self::InvalidProjectFiles),
            "corrupted and path-traversal portable .chipz bundles" => {
                Some(Self::InvalidChipzBundles)
            }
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
    const VARIANTS: &'static [&'static str] = &["file", "project files", "portable .chipz bundles"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "file" => Some(Self::File),
            "project files" => Some(Self::ProjectFiles),
            "portable .chipz bundles" => Some(Self::ChipzBundles),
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
}

impl StepParam for InvalidAssetFault {
    const TYPE_NAME: &'static str = "InvalidAssetFault";
    const VARIANTS: &'static [&'static str] = &[
        "invalid file",
        "malformed Fusion 360 archive",
        "path-traversal Fusion 360 archive",
        "corrupted project file",
        "unsupported future project version",
        "corrupted portable .chipz bundle",
        "path-traversal portable .chipz bundle",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "invalid file" => Some(Self::InvalidFile),
            "malformed Fusion 360 archive" => Some(Self::MalformedFusionArchive),
            "path-traversal Fusion 360 archive" => Some(Self::PathTraversalFusionArchive),
            "corrupted project file" => Some(Self::CorruptedProjectFile),
            "unsupported future project version" => Some(Self::UnsupportedFutureProjectVersion),
            "corrupted portable .chipz bundle" => Some(Self::CorruptedChipzBundle),
            "path-traversal portable .chipz bundle" => Some(Self::PathTraversalChipzBundle),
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
}

impl StepParam for StepRevisionChange {
    const TYPE_NAME: &'static str = "StepRevisionChange";
    const VARIANTS: &'static [&'static str] = &[
        "a moved cylindrical bore",
        "a removed cylindrical bore",
        "a shifted top planar face height",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "a moved cylindrical bore" => Some(Self::MovedBore),
            "a removed cylindrical bore" => Some(Self::RemovedBore),
            "a shifted top planar face height" => Some(Self::ShiftedTopPlanarFaceHeight),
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
    const VARIANTS: &'static [&'static str] = &[
        "out of date and needing regeneration",
        "needing re-selection",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "out of date and needing regeneration" => Some(Self::OutOfDateNeedsRegen),
            "needing re-selection" => Some(Self::NeedsReselection),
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
}

impl StepParam for PostDialect {
    const TYPE_NAME: &'static str = "PostDialect";
    const VARIANTS: &'static [&'static str] = &["GRBL", "LinuxCNC"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "GRBL" => Some(Self::Grbl),
            "LinuxCNC" => Some(Self::LinuxCnc),
            _ => None,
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
        "inch mode with canned drill cycles at scaled hole coordinates",
        "linear peck moves without canned cycle commands",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "inch mode with canned drill cycles at scaled hole coordinates" => {
                Some(Self::CannedCyclesAtScaledCoords)
            }
            "linear peck moves without canned cycle commands" => {
                Some(Self::ExpandedLinearPeckMoves)
            }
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
    const VARIANTS: &'static [&'static str] = &["outline", "single-line engraving"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "outline" => Some(Self::Outline),
            "single-line engraving" => Some(Self::SingleLineEngraving),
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
}

impl StepParam for CadMeasurementMetric {
    const TYPE_NAME: &'static str = "CadMeasurementMetric";
    const VARIANTS: &'static [&'static str] = &[
        "bore diameter",
        "bore center-to-center spacing",
        "parallel face gap",
        "dihedral angle",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "bore diameter" => Some(Self::BoreDiameter),
            "bore center-to-center spacing" => Some(Self::BoreCenterSpacing),
            "parallel face gap" => Some(Self::ParallelFaceGap),
            "dihedral angle" => Some(Self::DihedralAngle),
            _ => None,
        }
    }
}
