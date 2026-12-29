//! Closed-set `StepParam` enums for command-architecture parity, lifecycle/config/workholding/sketch/persistence faults, and machine setup catalogs.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<OpLifecycleChange>();
    reg.register_param::<SetupLifecycleFault>();
    reg.register_param::<SetupConfigChange>();
    reg.register_param::<SetupConfigFault>();
    reg.register_param::<KeepOutChange>();
    reg.register_param::<KeepOutFault>();
    reg.register_param::<OpConfigFault>();
    reg.register_param::<WorkholdingFixtureFault>();
    reg.register_param::<PlateHardwareFault>();
    reg.register_param::<PlacementFault>();
    reg.register_param::<ProjectPropertyFault>();
    reg.register_param::<ToolLibraryFault>();
    reg.register_param::<SketchAuthoringFault>();
    reg.register_param::<ModelRoleParam>();
    reg.register_param::<ModelReloadFault>();
    reg.register_param::<PersistenceGenFault>();
    reg.register_param::<CliWorkholdingCompletenessAction>();
    reg.register_param::<CliKeepoutCompletenessAction>();
    reg.register_param::<CliSketchCompletenessAction>();
    reg.register_param::<CliCompletenessFault>();
    reg.register_param::<CanonicalDtoReportKind>();
    reg.register_param::<AdvisorFixScope>();
    reg.register_param::<MachineSetupCatalogKind>();
}

/// Upstream roughing operation lifecycle change applied before verifying downstream Rest Machining
/// invalidation across all 4 surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpLifecycleChange {
    ReorderAfterRest,
    SuppressOperation,
    DuplicateOperation,
    RemoveOperation,
}

impl StepParam for OpLifecycleChange {
    const TYPE_NAME: &'static str = "OpLifecycleChange";
    const VARIANTS: &'static [&'static str] = &[
        "reorder-after-rest",
        "suppress-operation",
        "duplicate-operation",
        "remove-operation",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "reorder-after-rest" => Some(Self::ReorderAfterRest),
            "suppress-operation" => Some(Self::SuppressOperation),
            "duplicate-operation" => Some(Self::DuplicateOperation),
            "remove-operation" => Some(Self::RemoveOperation),
            _ => None,
        }
    }
}

/// Single-fault invalid setup lifecycle request class verified identically across GUI, CLI, MCP,
/// and InProcess surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetupLifecycleFault {
    BlankSetupName,
    OutOfRangeSetupIndex,
    RemovingLastSetup,
}

impl StepParam for SetupLifecycleFault {
    const TYPE_NAME: &'static str = "SetupLifecycleFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-setup-name",
        "out-of-range-setup-index",
        "removing-last-setup",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-setup-name" => Some(Self::BlankSetupName),
            "out-of-range-setup-index" => Some(Self::OutOfRangeSetupIndex),
            "removing-last-setup" => Some(Self::RemovingLastSetup),
            _ => None,
        }
    }
}

/// Upstream setup configuration edit verified for transitive carryover invalidation across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetupConfigChange {
    StockAllowance,
    WorkOrigin,
    RotaryConfiguration,
    TargetBodies,
}

impl StepParam for SetupConfigChange {
    const TYPE_NAME: &'static str = "SetupConfigChange";
    const VARIANTS: &'static [&'static str] = &[
        "stock-allowance",
        "work-origin",
        "rotary-configuration",
        "target-bodies",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-allowance" => Some(Self::StockAllowance),
            "work-origin" => Some(Self::WorkOrigin),
            "rotary-configuration" => Some(Self::RotaryConfiguration),
            "target-bodies" => Some(Self::TargetBodies),
            _ => None,
        }
    }
}

/// Single-fault invalid setup configuration request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetupConfigFault {
    SelfCarryoverLink,
    CyclicCarryoverLink,
    MissingFixturePinOrigin,
    BlankPostProfile,
    NonFiniteStockTransform,
}

impl StepParam for SetupConfigFault {
    const TYPE_NAME: &'static str = "SetupConfigFault";
    const VARIANTS: &'static [&'static str] = &[
        "self-carryover-link",
        "cyclic-carryover-link",
        "missing-fixture-pin-origin",
        "blank-post-profile",
        "non-finite-stock-transform",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "self-carryover-link" => Some(Self::SelfCarryoverLink),
            "cyclic-carryover-link" => Some(Self::CyclicCarryoverLink),
            "missing-fixture-pin-origin" => Some(Self::MissingFixturePinOrigin),
            "blank-post-profile" => Some(Self::BlankPostProfile),
            "non-finite-stock-transform" => Some(Self::NonFiniteStockTransform),
            _ => None,
        }
    }
}

/// Shared keep-out mutation verified for scoped Rest Machining invalidation across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeepOutChange {
    ClearanceUpdate,
    SuppressionToggle,
    UnlinkFromOperation,
    RemoveSharedRegion,
}

impl StepParam for KeepOutChange {
    const TYPE_NAME: &'static str = "KeepOutChange";
    const VARIANTS: &'static [&'static str] = &[
        "clearance-update",
        "suppression-toggle",
        "unlink-from-operation",
        "remove-shared-region",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "clearance-update" => Some(Self::ClearanceUpdate),
            "suppression-toggle" => Some(Self::SuppressionToggle),
            "unlink-from-operation" => Some(Self::UnlinkFromOperation),
            "remove-shared-region" => Some(Self::RemoveSharedRegion),
            _ => None,
        }
    }
}

/// Single-fault invalid shared keep-out request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeepOutFault {
    DuplicateKeepOutId,
    UnknownKeepOutId,
    NegativeKeepOutClearance,
}

impl StepParam for KeepOutFault {
    const TYPE_NAME: &'static str = "KeepOutFault";
    const VARIANTS: &'static [&'static str] = &[
        "duplicate-keepout-id",
        "unknown-keepout-id",
        "negative-keepout-clearance",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "duplicate-keepout-id" => Some(Self::DuplicateKeepOutId),
            "unknown-keepout-id" => Some(Self::UnknownKeepOutId),
            "negative-keepout-clearance" => Some(Self::NegativeKeepOutClearance),
            _ => None,
        }
    }
}

/// Single-fault invalid operation configuration request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpConfigFault {
    IncompatibleCutterKind,
    DuplicateOperationId,
    OutOfRangeOperationIndex,
    NonFiniteFeedrateOverride,
    BlankOperationName,
}

impl StepParam for OpConfigFault {
    const TYPE_NAME: &'static str = "OpConfigFault";
    const VARIANTS: &'static [&'static str] = &[
        "incompatible-cutter-kind",
        "duplicate-operation-id",
        "out-of-range-operation-index",
        "non-finite-feedrate-override",
        "blank-operation-name",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "incompatible-cutter-kind" => Some(Self::IncompatibleCutterKind),
            "duplicate-operation-id" => Some(Self::DuplicateOperationId),
            "out-of-range-operation-index" => Some(Self::OutOfRangeOperationIndex),
            "non-finite-feedrate-override" => Some(Self::NonFiniteFeedrateOverride),
            "blank-operation-name" => Some(Self::BlankOperationName),
            _ => None,
        }
    }
}

/// Single-fault invalid workholding fixture request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkholdingFixtureFault {
    OutOfRangeFixtureIndex,
    DuplicateFixtureId,
    OutOfRangeReorderSlot,
    BlankFixtureName,
}

impl StepParam for WorkholdingFixtureFault {
    const TYPE_NAME: &'static str = "WorkholdingFixtureFault";
    const VARIANTS: &'static [&'static str] = &[
        "out-of-range-fixture-index",
        "duplicate-fixture-id",
        "out-of-range-reorder-slot",
        "blank-fixture-name",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "out-of-range-fixture-index" => Some(Self::OutOfRangeFixtureIndex),
            "duplicate-fixture-id" => Some(Self::DuplicateFixtureId),
            "out-of-range-reorder-slot" => Some(Self::OutOfRangeReorderSlot),
            "blank-fixture-name" => Some(Self::BlankFixtureName),
            _ => None,
        }
    }
}

/// Single-fault invalid fixture plate hardware request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlateHardwareFault {
    OutOfBoundsPlateSlot,
    WrongPlateHoleKind,
    DuplicateHardwareId,
    UnknownHardwareId,
}

impl StepParam for PlateHardwareFault {
    const TYPE_NAME: &'static str = "PlateHardwareFault";
    const VARIANTS: &'static [&'static str] = &[
        "out-of-bounds-plate-slot",
        "wrong-plate-hole-kind",
        "duplicate-hardware-id",
        "unknown-hardware-id",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "out-of-bounds-plate-slot" => Some(Self::OutOfBoundsPlateSlot),
            "wrong-plate-hole-kind" => Some(Self::WrongPlateHoleKind),
            "duplicate-hardware-id" => Some(Self::DuplicateHardwareId),
            "unknown-hardware-id" => Some(Self::UnknownHardwareId),
            _ => None,
        }
    }
}

/// Single-fault invalid part placement, pattern, or sheet nesting request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlacementFault {
    NonFinitePartPose,
    NegativeArrangeSpacing,
    UnknownPatternId,
    OversizedSheetNestPart,
}

impl StepParam for PlacementFault {
    const TYPE_NAME: &'static str = "PlacementFault";
    const VARIANTS: &'static [&'static str] = &[
        "non-finite-part-pose",
        "negative-arrange-spacing",
        "unknown-pattern-id",
        "oversized-sheet-nest-part",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "non-finite-part-pose" => Some(Self::NonFinitePartPose),
            "negative-arrange-spacing" => Some(Self::NegativeArrangeSpacing),
            "unknown-pattern-id" => Some(Self::UnknownPatternId),
            "oversized-sheet-nest-part" => Some(Self::OversizedSheetNestPart),
            _ => None,
        }
    }
}

/// Single-fault invalid project property or machine swap request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectPropertyFault {
    BlankProjectName,
    UnknownMachineProfile,
    UnknownDisplayUnit,
    InvalidSwapTargetMachine,
    UnknownSwapReplacementCutter,
}

impl StepParam for ProjectPropertyFault {
    const TYPE_NAME: &'static str = "ProjectPropertyFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-project-name",
        "unknown-machine-profile",
        "unknown-display-unit",
        "invalid-swap-target-machine",
        "unknown-swap-replacement-cutter",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-project-name" => Some(Self::BlankProjectName),
            "unknown-machine-profile" => Some(Self::UnknownMachineProfile),
            "unknown-display-unit" => Some(Self::UnknownDisplayUnit),
            "invalid-swap-target-machine" => Some(Self::InvalidSwapTargetMachine),
            "unknown-swap-replacement-cutter" => Some(Self::UnknownSwapReplacementCutter),
            _ => None,
        }
    }
}

/// Single-fault invalid embedded project tool library request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolLibraryFault {
    DuplicateCutterId,
    InvalidCutterGeometry,
    ReferencedPrimaryCutterWithoutForce,
    ReferencedVCarveClearingCutterWithoutForce,
    UnknownCutterId,
}

impl StepParam for ToolLibraryFault {
    const TYPE_NAME: &'static str = "ToolLibraryFault";
    const VARIANTS: &'static [&'static str] = &[
        "duplicate-cutter-id",
        "invalid-cutter-geometry",
        "referenced-primary-cutter-without-force",
        "referenced-vcarve-clearing-cutter-without-force",
        "unknown-cutter-id",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "duplicate-cutter-id" => Some(Self::DuplicateCutterId),
            "invalid-cutter-geometry" => Some(Self::InvalidCutterGeometry),
            "referenced-primary-cutter-without-force" => {
                Some(Self::ReferencedPrimaryCutterWithoutForce)
            }
            "referenced-vcarve-clearing-cutter-without-force" => {
                Some(Self::ReferencedVCarveClearingCutterWithoutForce)
            }
            "unknown-cutter-id" => Some(Self::UnknownCutterId),
            _ => None,
        }
    }
}

/// Single-fault invalid 2D sketch authoring or transform request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SketchAuthoringFault {
    BlankSketchName,
    DuplicateEntityId,
    NonFiniteMoveOffset,
    ZeroLayerScaleFactor,
    OutOfRangeSketchIndex,
}

impl StepParam for SketchAuthoringFault {
    const TYPE_NAME: &'static str = "SketchAuthoringFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-sketch-name",
        "duplicate-entity-id",
        "non-finite-move-offset",
        "zero-layer-scale-factor",
        "out-of-range-sketch-index",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-sketch-name" => Some(Self::BlankSketchName),
            "duplicate-entity-id" => Some(Self::DuplicateEntityId),
            "non-finite-move-offset" => Some(Self::NonFiniteMoveOffset),
            "zero-layer-scale-factor" => Some(Self::ZeroLayerScaleFactor),
            "out-of-range-sketch-index" => Some(Self::OutOfRangeSketchIndex),
            _ => None,
        }
    }
}

/// Semantic model role verified in model metadata scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRoleParam {
    Part,
    Fixture,
}

impl StepParam for ModelRoleParam {
    const TYPE_NAME: &'static str = "ModelRoleParam";
    const VARIANTS: &'static [&'static str] = &["part", "fixture"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "part" => Some(Self::Part),
            "fixture" => Some(Self::Fixture),
            _ => None,
        }
    }
}

/// Single-fault classes for model management and associative CAD reload rejection scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelReloadFault {
    DuplicateModelId,
    UnknownModelId,
    NonFiniteModelTransform,
    OutOfRangeModelIndex,
    ReloadNeedsRepickRejected,
}

impl ModelReloadFault {
    #[must_use]
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::DuplicateModelId => "duplicate-model-id",
            Self::UnknownModelId => "unknown-model-id",
            Self::NonFiniteModelTransform => "non-finite-model-transform",
            Self::OutOfRangeModelIndex => "out-of-range-model-index",
            Self::ReloadNeedsRepickRejected => "reload-needs-repick-rejected",
        }
    }
}

impl StepParam for ModelReloadFault {
    const TYPE_NAME: &'static str = "ModelReloadFault";
    const VARIANTS: &'static [&'static str] = &[
        "duplicate-model-id",
        "unknown-model-id",
        "non-finite-model-transform",
        "out-of-range-model-index",
        "reload-needs-repick-rejected",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "duplicate-model-id" => Some(Self::DuplicateModelId),
            "unknown-model-id" => Some(Self::UnknownModelId),
            "non-finite-model-transform" => Some(Self::NonFiniteModelTransform),
            "out-of-range-model-index" => Some(Self::OutOfRangeModelIndex),
            "reload-needs-repick-rejected" => Some(Self::ReloadNeedsRepickRejected),
            _ => None,
        }
    }
}

/// Single-fault classes for project creation and filtered toolpath generation rejection scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistenceGenFault {
    BlankNewProjectName,
    UnknownNewProjectMachine,
    UnknownFilteredOpId,
}

impl PersistenceGenFault {
    #[must_use]
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::BlankNewProjectName => "blank-new-project-name",
            Self::UnknownNewProjectMachine => "unknown-new-project-machine",
            Self::UnknownFilteredOpId => "unknown-filtered-op-id",
        }
    }
}

impl StepParam for PersistenceGenFault {
    const TYPE_NAME: &'static str = "PersistenceGenFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-new-project-name",
        "unknown-new-project-machine",
        "unknown-filtered-op-id",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-new-project-name" => Some(Self::BlankNewProjectName),
            "unknown-new-project-machine" => Some(Self::UnknownNewProjectMachine),
            "unknown-filtered-op-id" => Some(Self::UnknownFilteredOpId),
            _ => None,
        }
    }
}

/// Command-line workholding completeness actions (`workholding {edit, duplicate, reorder,
/// set-auto-avoid, remove --hardware-id, edit-pin, edit-plate-clamp}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliWorkholdingCompletenessAction {
    EditFixture,
    DuplicateFixture,
    ReorderFixture,
    SetAutoAvoid,
    RemovePlateHardware,
    EditPlatePin,
    EditPlateClamp,
}

impl StepParam for CliWorkholdingCompletenessAction {
    const TYPE_NAME: &'static str = "CliWorkholdingCompletenessAction";
    const VARIANTS: &'static [&'static str] = &[
        "edit-fixture",
        "duplicate-fixture",
        "reorder-fixture",
        "set-auto-avoid",
        "remove-plate-hardware",
        "edit-plate-pin",
        "edit-plate-clamp",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "edit-fixture" => Some(Self::EditFixture),
            "duplicate-fixture" => Some(Self::DuplicateFixture),
            "reorder-fixture" => Some(Self::ReorderFixture),
            "set-auto-avoid" => Some(Self::SetAutoAvoid),
            "remove-plate-hardware" => Some(Self::RemovePlateHardware),
            "edit-plate-pin" => Some(Self::EditPlatePin),
            "edit-plate-clamp" => Some(Self::EditPlateClamp),
            _ => None,
        }
    }
}

/// Command-line keep-out completeness actions (`keepout {promote, detach, reorder}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliKeepoutCompletenessAction {
    PromoteToShared,
    DetachToLocal,
    ReorderShared,
}

impl StepParam for CliKeepoutCompletenessAction {
    const TYPE_NAME: &'static str = "CliKeepoutCompletenessAction";
    const VARIANTS: &'static [&'static str] =
        &["promote-to-shared", "detach-to-local", "reorder-shared"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "promote-to-shared" => Some(Self::PromoteToShared),
            "detach-to-local" => Some(Self::DetachToLocal),
            "reorder-shared" => Some(Self::ReorderShared),
            _ => None,
        }
    }
}

/// Command-line sketch completeness actions (`sketch {remove, duplicate, reorder, edit,
/// duplicate-entity}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliSketchCompletenessAction {
    RemoveSketch,
    DuplicateSketch,
    ReorderSketch,
    EditSketch,
    DuplicateEntity,
}

impl StepParam for CliSketchCompletenessAction {
    const TYPE_NAME: &'static str = "CliSketchCompletenessAction";
    const VARIANTS: &'static [&'static str] = &[
        "remove-sketch",
        "duplicate-sketch",
        "reorder-sketch",
        "edit-sketch",
        "duplicate-entity",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "remove-sketch" => Some(Self::RemoveSketch),
            "duplicate-sketch" => Some(Self::DuplicateSketch),
            "reorder-sketch" => Some(Self::ReorderSketch),
            "edit-sketch" => Some(Self::EditSketch),
            "duplicate-entity" => Some(Self::DuplicateEntity),
            _ => None,
        }
    }
}

/// Single-fault negative argument classes for command-line completeness rejection scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliCompletenessFault {
    UnknownFixtureEdit,
    OutOfRangeSketchReorder,
    NonPositiveTabWidth,
    UnknownModelEdit,
}

impl StepParam for CliCompletenessFault {
    const TYPE_NAME: &'static str = "CliCompletenessFault";
    const VARIANTS: &'static [&'static str] = &[
        "unknown-fixture-edit",
        "out-of-range-sketch-reorder",
        "non-positive-tab-width",
        "unknown-model-edit",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unknown-fixture-edit" => Some(Self::UnknownFixtureEdit),
            "out-of-range-sketch-reorder" => Some(Self::OutOfRangeSketchReorder),
            "non-positive-tab-width" => Some(Self::NonPositiveTabWidth),
            "unknown-model-edit" => Some(Self::UnknownModelEdit),
            _ => None,
        }
    }
}

/// Canonical JSON report DTO families verified across CLI, MCP, GUI, and InProcess surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonicalDtoReportKind {
    GenerateReport,
    ClExportBundle,
    BuildSummary,
    AdvisorFixReport,
    VerifyGcodeReport,
    ProjectSimReport,
}

impl StepParam for CanonicalDtoReportKind {
    const TYPE_NAME: &'static str = "CanonicalDtoReportKind";
    const VARIANTS: &'static [&'static str] = &[
        "generate-report",
        "cl-export-bundle",
        "build-summary",
        "advisor-fix-report",
        "verify-gcode-report",
        "project-sim-report",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "generate-report" => Some(Self::GenerateReport),
            "cl-export-bundle" => Some(Self::ClExportBundle),
            "build-summary" => Some(Self::BuildSummary),
            "advisor-fix-report" => Some(Self::AdvisorFixReport),
            "verify-gcode-report" => Some(Self::VerifyGcodeReport),
            "project-sim-report" => Some(Self::ProjectSimReport),
            _ => None,
        }
    }
}

/// Machinability advisor auto-fix severity scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvisorFixScope {
    CriticalOnly,
    AllSeverities,
}

impl StepParam for AdvisorFixScope {
    const TYPE_NAME: &'static str = "AdvisorFixScope";
    const VARIANTS: &'static [&'static str] = &["critical-only", "all-severities"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "critical-only" => Some(Self::CriticalOnly),
            "all-severities" => Some(Self::AllSeverities),
            _ => None,
        }
    }
}

/// Machine setup global library catalog kinds managed by typed library commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineSetupCatalogKind {
    GlobalTool,
    UserMachine,
    UserPost,
}

impl StepParam for MachineSetupCatalogKind {
    const TYPE_NAME: &'static str = "MachineSetupCatalogKind";
    const VARIANTS: &'static [&'static str] = &["global-tool", "user-machine", "user-post"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "global-tool" => Some(Self::GlobalTool),
            "user-machine" => Some(Self::UserMachine),
            "user-post" => Some(Self::UserPost),
            _ => None,
        }
    }
}
