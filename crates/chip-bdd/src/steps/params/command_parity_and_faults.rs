//! Closed-set `StepParam` enums for command-architecture parity, lifecycle/config/workholding/sketch/persistence faults, and machine setup catalogs.

use crate::registry::StepRegistry;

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
    reg.register_param::<ParityDirtyScope>();
    reg.register_param::<ParityRollbackDomain>();
}

define_step_param! {
    /// Upstream roughing operation lifecycle change applied before verifying downstream Rest Machining
    /// invalidation across all 4 surfaces.
    pub enum OpLifecycleChange {
        ReorderAfterRest => "reorder-after-rest",
        SuppressOperation => "suppress-operation",
        DuplicateOperation => "duplicate-operation",
        RemoveOperation => "remove-operation",
    }

    /// Single-fault invalid setup lifecycle request class verified identically across GUI, CLI, MCP,
    /// and InProcess surfaces.
    pub enum SetupLifecycleFault {
        BlankSetupName => "blank-setup-name",
        OutOfRangeSetupIndex => "out-of-range-setup-index",
        RemovingLastSetup => "removing-last-setup",
    }

    /// Upstream setup configuration edit verified for transitive carryover invalidation across surfaces.
    pub enum SetupConfigChange {
        StockAllowance => "stock-allowance",
        WorkOrigin => "work-origin",
        RotaryConfiguration => "rotary-configuration",
        TargetBodies => "target-bodies",
    }

    /// Single-fault invalid setup configuration request verified across surfaces.
    pub enum SetupConfigFault {
        SelfCarryoverLink => "self-carryover-link",
        CyclicCarryoverLink => "cyclic-carryover-link",
        MissingFixturePinOrigin => "missing-fixture-pin-origin",
        BlankPostProfile => "blank-post-profile",
        NonFiniteStockTransform => "non-finite-stock-transform",
    }

    /// Shared keep-out mutation verified for scoped Rest Machining invalidation across surfaces.
    pub enum KeepOutChange {
        ClearanceUpdate => "clearance-update",
        SuppressionToggle => "suppression-toggle",
        UnlinkFromOperation => "unlink-from-operation",
        RemoveSharedRegion => "remove-shared-region",
    }

    /// Single-fault invalid shared keep-out request verified across surfaces.
    pub enum KeepOutFault {
        DuplicateKeepOutId => "duplicate-keepout-id",
        UnknownKeepOutId => "unknown-keepout-id",
        NegativeKeepOutClearance => "negative-keepout-clearance",
    }

    /// Single-fault invalid operation configuration request verified across surfaces.
    pub enum OpConfigFault {
        IncompatibleCutterKind => "incompatible-cutter-kind",
        DuplicateOperationId => "duplicate-operation-id",
        OutOfRangeOperationIndex => "out-of-range-operation-index",
        NonFiniteFeedrateOverride => "non-finite-feedrate-override",
        BlankOperationName => "blank-operation-name",
    }

    /// Single-fault invalid workholding fixture request verified across surfaces.
    pub enum WorkholdingFixtureFault {
        OutOfRangeFixtureIndex => "out-of-range-fixture-index",
        DuplicateFixtureId => "duplicate-fixture-id",
        OutOfRangeReorderSlot => "out-of-range-reorder-slot",
        BlankFixtureName => "blank-fixture-name",
    }

    /// Single-fault invalid fixture plate hardware request verified across surfaces.
    pub enum PlateHardwareFault {
        OutOfBoundsPlateSlot => "out-of-bounds-plate-slot",
        WrongPlateHoleKind => "wrong-plate-hole-kind",
        DuplicateHardwareId => "duplicate-hardware-id",
        UnknownHardwareId => "unknown-hardware-id",
    }

    /// Single-fault invalid part placement, pattern, or sheet nesting request verified across surfaces.
    pub enum PlacementFault {
        NonFinitePartPose => "non-finite-part-pose",
        NegativeArrangeSpacing => "negative-arrange-spacing",
        UnknownPatternId => "unknown-pattern-id",
        OversizedSheetNestPart => "oversized-sheet-nest-part",
    }

    /// Single-fault invalid project property or machine swap request verified across surfaces.
    pub enum ProjectPropertyFault {
        BlankProjectName => "blank-project-name",
        UnknownMachineProfile => "unknown-machine-profile",
        UnknownDisplayUnit => "unknown-display-unit",
        InvalidSwapTargetMachine => "invalid-swap-target-machine",
        UnknownSwapReplacementCutter => "unknown-swap-replacement-cutter",
    }

    /// Single-fault invalid embedded project tool library request verified across surfaces.
    pub enum ToolLibraryFault {
        DuplicateCutterId => "duplicate-cutter-id",
        InvalidCutterGeometry => "invalid-cutter-geometry",
        ReferencedPrimaryCutterWithoutForce => "referenced-primary-cutter-without-force",
        ReferencedVCarveClearingCutterWithoutForce => "referenced-vcarve-clearing-cutter-without-force",
        UnknownCutterId => "unknown-cutter-id",
    }

    /// Single-fault invalid 2D sketch authoring or transform request verified across surfaces.
    pub enum SketchAuthoringFault {
        BlankSketchName => "blank-sketch-name",
        DuplicateEntityId => "duplicate-entity-id",
        NonFiniteMoveOffset => "non-finite-move-offset",
        ZeroLayerScaleFactor => "zero-layer-scale-factor",
        OutOfRangeSketchIndex => "out-of-range-sketch-index",
    }

    /// Semantic model role verified in model metadata scenarios.
    pub enum ModelRoleParam {
        Part => "part",
        Fixture => "fixture",
    }

    /// Single-fault classes for model management and associative CAD reload rejection scenarios.
    pub enum ModelReloadFault {
        DuplicateModelId => "duplicate-model-id",
        UnknownModelId => "unknown-model-id",
        NonFiniteModelTransform => "non-finite-model-transform",
        OutOfRangeModelIndex => "out-of-range-model-index",
        ReloadNeedsRepickRejected => "reload-needs-repick-rejected",
    }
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

define_step_param! {
    /// Single-fault classes for project creation and filtered toolpath generation rejection scenarios.
    pub enum PersistenceGenFault {
        BlankNewProjectName => "blank-new-project-name",
        UnknownNewProjectMachine => "unknown-new-project-machine",
        UnknownFilteredOpId => "unknown-filtered-op-id",
    }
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

define_step_param! {
    /// Command-line workholding completeness actions (`workholding {edit, duplicate, reorder,
    /// set-auto-avoid, remove --hardware-id, edit-pin, edit-plate-clamp}`).
    pub enum CliWorkholdingCompletenessAction {
        EditFixture => "edit-fixture",
        DuplicateFixture => "duplicate-fixture",
        ReorderFixture => "reorder-fixture",
        SetAutoAvoid => "set-auto-avoid",
        RemovePlateHardware => "remove-plate-hardware",
        EditPlatePin => "edit-plate-pin",
        EditPlateClamp => "edit-plate-clamp",
    }

    /// Command-line keep-out completeness actions (`keepout {promote, detach, reorder}`).
    pub enum CliKeepoutCompletenessAction {
        PromoteToShared => "promote-to-shared",
        DetachToLocal => "detach-to-local",
        ReorderShared => "reorder-shared",
    }

    /// Command-line sketch completeness actions (`sketch {remove, duplicate, reorder, edit,
    /// duplicate-entity}`).
    pub enum CliSketchCompletenessAction {
        RemoveSketch => "remove-sketch",
        DuplicateSketch => "duplicate-sketch",
        ReorderSketch => "reorder-sketch",
        EditSketch => "edit-sketch",
        DuplicateEntity => "duplicate-entity",
    }

    /// Single-fault negative argument classes for command-line completeness rejection scenarios.
    pub enum CliCompletenessFault {
        UnknownFixtureEdit => "unknown-fixture-edit",
        OutOfRangeSketchReorder => "out-of-range-sketch-reorder",
        NonPositiveTabWidth => "non-positive-tab-width",
        UnknownModelEdit => "unknown-model-edit",
    }

    /// Canonical JSON report DTO families verified across CLI, MCP, GUI, and InProcess surfaces.
    pub enum CanonicalDtoReportKind {
        GenerateReport => "generate-report",
        ClExportBundle => "cl-export-bundle",
        BuildSummary => "build-summary",
        AdvisorFixReport => "advisor-fix-report",
        VerifyGcodeReport => "verify-gcode-report",
        ProjectSimReport => "project-sim-report",
    }

    /// Machinability advisor auto-fix severity scope.
    pub enum AdvisorFixScope {
        CriticalOnly => "critical-only",
        AllSeverities => "all-severities",
    }

    /// Machine setup global library catalog kinds managed by typed library commands.
    pub enum MachineSetupCatalogKind {
        GlobalTool => "global-tool",
        UserMachine => "user-machine",
        UserPost => "user-post",
    }

    /// Operation or setup scope verified as out-of-date (`OperationStatus::Dirty`) after a parity command.
    pub enum ParityDirtyScope {
        RoughingPocket => "roughing-pocket",
        Facing => "facing",
        Contour => "contour",
        VCarveEngraving => "vcarve-engraving",
        ActiveSetup => "active-setup",
        UpstreamSetup => "upstream-setup",
        DownstreamCarryover => "downstream-carryover",
    }

    /// Domain state verified unchanged after an invalid parity command is rejected.
    pub enum ParityRollbackDomain {
        SetupConfig => "setup-config",
        OperationConfig => "operation-config",
        SharedKeepouts => "shared-keepouts",
        SetupFixtures => "setup-fixtures",
        FixturePlateHardware => "fixture-plate-hardware",
        PartPlacements => "part-placements",
        ProjectProperties => "project-properties",
        SketchLayers => "sketch-layers",
    }
}
