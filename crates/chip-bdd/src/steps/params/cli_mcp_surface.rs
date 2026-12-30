//! Closed-set `StepParam` enums for CLI and MCP surface commands, catalog queries, and structured fault envelopes.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<CliHumanInspectCmd>();
    reg.register_param::<CliHumanCatalogCmd>();
    reg.register_param::<CliHumanPipelineCmd>();
    reg.register_param::<CliErrorCase>();
    reg.register_param::<McpHttpRejectCase>();
    reg.register_param::<McpExecutorErrorCase>();
    reg.register_param::<CliStockMode>();
    reg.register_param::<CliTransformScope>();
    reg.register_param::<CliProfileDomain>();
    reg.register_param::<CliInspectFormatKind>();
    reg.register_param::<CliOpStrategyFamily>();
    reg.register_param::<McpBackplotStockKind>();
    reg.register_param::<CliSketchEntityAction>();
    reg.register_param::<CliGlobalToolAction>();
    reg.register_param::<CliPresetCrudAction>();
    reg.register_param::<CliRejectDomain>();
    reg.register_param::<CliSetupConfigAction>();
    reg.register_param::<CliOpLifecycleAction>();
    reg.register_param::<CliProjectKeepoutAction>();
    reg.register_param::<CliCustomProfileAction>();
    reg.register_param::<CliBuiltinProfileMutation>();
    reg.register_param::<CliPipelineCommandAction>();
    reg.register_param::<CliSimEngineKind>();
    reg.register_param::<CliParityModelAction>();
    reg.register_param::<CliParitySetupAction>();
    reg.register_param::<CliParityOpAction>();
    reg.register_param::<CliParityKeepoutAction>();
    reg.register_param::<CliParityToolsAction>();
    reg.register_param::<CliParityCatalogFixtureAction>();
    reg.register_param::<CliParityVerifyGcodeCase>();
    reg.register_param::<McpProjectQueryAction>();
    reg.register_param::<McpSetupCatalogAction>();
    reg.register_param::<McpFixtureKeepoutToolAction>();
    reg.register_param::<McpOpBundleAction>();
    reg.register_param::<McpRotaryPoseAction>();
    reg.register_param::<McpSketchEditAction>();
    reg.register_param::<McpProfileDomain>();
    reg.register_param::<McpEdgeRejectCase>();
    reg.register_param::<McpSimProbeAction>();
}

define_step_param! {
    /// Human-readable CLI inspection command exercised without `--json`.
    pub enum CliHumanInspectCmd {
        Inspect => "inspect",
        SetupInspect => "setup-inspect",
        OpInspect => "op-inspect",
        Measure => "measure",
        Validate => "validate",
    }
}

impl CliHumanInspectCmd {
    pub const ALL: [Self; 5] = [
        Self::Inspect,
        Self::SetupInspect,
        Self::OpInspect,
        Self::Measure,
        Self::Validate,
    ];
}

define_step_param! {
    /// Human-readable CLI shop-catalog listing command exercised without `--json`.
    pub enum CliHumanCatalogCmd {
        Tools => "tools-list",
        Machines => "machines-list",
        Posts => "posts-list",
        Materials => "materials-list",
        Samples => "samples-list",
    }
}

impl CliHumanCatalogCmd {
    pub const ALL: [Self; 5] = [
        Self::Tools,
        Self::Machines,
        Self::Posts,
        Self::Materials,
        Self::Samples,
    ];
}

define_step_param! {
    /// Human-readable CLI CAM execution, verification, and posting command exercised without `--json`.
    pub enum CliHumanPipelineCmd {
        Generate => "generate",
        Sim => "sim",
        Advisor => "advisor",
        VerifyGcode => "verify-gcode",
        Post => "post",
    }
}

impl CliHumanPipelineCmd {
    pub const ALL: [Self; 5] = [
        Self::Generate,
        Self::Sim,
        Self::Advisor,
        Self::VerifyGcode,
        Self::Post,
    ];
}

define_step_param! {
    /// Negative CLI error-exit condition verifying non-zero status and actionable stderr messages.
    pub enum CliErrorCase {
        MissingProjectFile => "missing-project-file",
        UnknownSetupId => "unknown-setup-id",
        UnknownOperationId => "unknown-operation-id",
        UnknownToolId => "unknown-tool-id",
        UnknownMachineId => "unknown-machine-id",
        UnknownPostId => "unknown-post-id",
    }
}

impl CliErrorCase {
    pub const ALL: [Self; 6] = [
        Self::MissingProjectFile,
        Self::UnknownSetupId,
        Self::UnknownOperationId,
        Self::UnknownToolId,
        Self::UnknownMachineId,
        Self::UnknownPostId,
    ];
}

define_step_param! {
    /// Negative MCP HTTP transport security or protocol framing rejection probe.
    pub enum McpHttpRejectCase {
        MalformedPayload => "malformed-payload",
        UnknownMethod => "unknown-method",
        InvalidSessionToken => "invalid-session-token",
        DisallowedBrowserOrigin => "disallowed-browser-origin",
        NonLocalHostHeader => "non-local-host-header",
    }
}

impl McpHttpRejectCase {
    pub const ALL: [Self; 5] = [
        Self::MalformedPayload,
        Self::UnknownMethod,
        Self::InvalidSessionToken,
        Self::DisallowedBrowserOrigin,
        Self::NonLocalHostHeader,
    ];
}

define_step_param! {
    /// Negative MCP executor, resource, or prompt error condition.
    pub enum McpExecutorErrorCase {
        UnopenedProject => "unopened-project",
        MissingIdentifier => "missing-identifier",
        UnknownResource => "unknown-resource",
        UnknownPrompt => "unknown-prompt",
    }
}

impl McpExecutorErrorCase {
    pub const ALL: [Self; 4] = [
        Self::UnopenedProject,
        Self::MissingIdentifier,
        Self::UnknownResource,
        Self::UnknownPrompt,
    ];
}

define_step_param! {
    /// Setup stock geometry shape mode configured via `chipcutter setup set-stock --mode`.
    pub enum CliStockMode {
        RelativeBox => "relative-box",
        FixedBox => "fixed-box",
        RelativeCylinder => "relative-cylinder",
        FixedCylinder => "fixed-cylinder",
    }

    /// Target scope for command-line CAD model / setup pose transformation commands.
    pub enum CliTransformScope {
        ProjectModel => "project-model",
        SetupPose => "setup-pose",
        PartPlacement => "part-placement",
    }

    /// Shop configuration profile domain managed via `posts` or `machines` CLI subcommands.
    pub enum CliProfileDomain {
        PostProcessor => "post-processor",
        MachineDefinition => "machine-definition",
    }

    /// Machining strategy family exercised via `chipcutter op add` and `op edit`.
    pub enum CliOpStrategyFamily {
        Milling2d => "2d-milling",
        Surfacing3d => "3d-surfacing",
        SpecialtyCutting => "specialty-cutting",
        RotaryIndexing => "rotary-indexing",
    }

    /// File format inspected via `chipcutter inspect` CLI subcommand.
    pub enum CliInspectFormatKind {
        Step => "step",
        Mesh => "mesh",
        Vector2d => "vector-2d",
    }
}

impl CliInspectFormatKind {
    #[must_use]
    pub const fn expected_json_kind(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Mesh => "mesh",
            Self::Vector2d => "vector_2d",
        }
    }
}

define_step_param! {
    /// Closed-set stock definition mode for external G-code backplot verification (`p45-r1`).
    pub enum McpBackplotStockKind {
        ExplicitBox => "explicit-box",
        CenteredBox => "centered-box",
        CylindricalBar => "cylindrical-bar",
    }

    /// Sketch entity mutation exercised via `chipcutter sketch` CLI subcommands.
    pub enum CliSketchEntityAction {
        Move => "move",
        SetConstruction => "set-construction",
        Remove => "remove",
    }

    /// Global tool library CRUD or filter action exercised via `chipcutter tools` CLI subcommands.
    pub enum CliGlobalToolAction {
        Add => "add",
        ListPreferred => "list-preferred",
        Duplicate => "duplicate",
        Remove => "remove",
    }

    /// Cutting preset lifecycle action exercised via `chipcutter tools preset` CLI subcommands.
    pub enum CliPresetCrudAction {
        AddManual => "add-manual",
        DeriveMaterial => "derive-material",
        DeleteDerived => "delete-derived",
    }

    /// Domain of invalid CLI inputs expected to exit non-zero with diagnostics.
    pub enum CliRejectDomain {
        Sketch => "sketch",
        Tools => "tools",
        Calculator => "calculator",
        Setup => "setup",
        NonRigidTransform => "non-rigid-transform",
        Operation => "operation",
        Workholding => "workholding",
    }

    /// Setup configuration toggle or override exercised via `chipcutter setup` CLI subcommands.
    pub enum CliSetupConfigAction {
        LinkCarryover => "link-carryover",
        ClearCarryover => "clear-carryover",
        EnableIndexedRotary => "enable-indexed-rotary",
        DisableRotary => "disable-rotary",
        SetPostGrbl => "set-post-grbl",
        RestrictTargetBodies => "restrict-target-bodies",
        ClearTargetBodies => "clear-target-bodies",
    }

    /// Operation lifecycle mutation exercised via `chipcutter op` CLI subcommands.
    pub enum CliOpLifecycleAction {
        Suppress => "suppress",
        Duplicate => "duplicate",
        ReorderFirst => "reorder-first",
        Remove => "remove",
    }

    /// Project, machine-swap, or keep-out command exercised via CLI subcommands.
    pub enum CliProjectKeepoutAction {
        NewPure2d => "new-pure-2d",
        SetMaterialAl6061 => "set-material-al6061",
        CanonicalSave => "canonical-save",
        MachineSwapDryRun => "machine-swap-dry-run",
        MachineSwapApply => "machine-swap-apply",
        KeepoutAddBox => "keepout-add-box",
        KeepoutApplySetup => "keepout-apply-setup",
        KeepoutRemoveBox => "keepout-remove-box",
    }

    /// Custom shop profile lifecycle command exercised via `chipcutter posts` / `machines`.
    pub enum CliCustomProfileAction {
        Clone => "clone",
        Edit => "edit",
        Export => "export",
        Delete => "delete",
        Import => "import",
    }

    /// Disallowed mutation attempted against a built-in shop profile.
    pub enum CliBuiltinProfileMutation {
        Edit => "edit",
        Delete => "delete",
    }

    /// CAM pipeline advisor, validation, verification, or bundle command exercised via CLI.
    pub enum CliPipelineCommandAction {
        AdvisorStrictCheck => "advisor-strict-check",
        AdvisorAutoFix => "advisor-auto-fix",
        VerifyGcodeStrictCrash => "verify-gcode-strict-crash",
        ValidateMissingTool => "validate-missing-tool",
        ValidateStrictPhysics => "validate-strict-physics",
        BundlePack => "bundle-pack",
        BundleUnpack => "bundle-unpack",
    }

    /// Stock simulation engine exercised via `chipcutter simulate` CLI subcommand.
    pub enum CliSimEngineKind {
        TriDexel => "tri-dexel",
        Heightmap => "heightmap",
    }

    /// Secondary model add/remove action in CLI subcommand parity scenarios.
    pub enum CliParityModelAction {
        Add => "add",
        Remove => "remove",
    }

    /// Secondary setup configuration or lifecycle action in CLI parity scenarios.
    pub enum CliParitySetupAction {
        SetFixedBoxStock => "set-fixed-box-stock",
        SetPostLinuxcnc => "set-post-linuxcnc",
        Duplicate => "duplicate",
        Remove => "remove",
    }

    /// Operation lifecycle mutation in CLI subcommand parity scenarios.
    pub enum CliParityOpAction {
        Suppress => "suppress",
        Unsuppress => "unsuppress",
        Duplicate => "duplicate",
        ReorderSecondFirst => "reorder-second-first",
    }

    /// Shared keep-out mutation in CLI subcommand parity scenarios.
    pub enum CliParityKeepoutAction {
        Add => "add",
        Edit => "edit",
        Link => "link",
    }

    /// Tool library edit, preset, prune, or sync action in CLI parity scenarios.
    pub enum CliParityToolsAction {
        Edit => "edit",
        Duplicate => "duplicate",
        PruneUnused => "prune-unused",
        PresetAdd => "preset-add",
        PresetDelete => "preset-delete",
        SyncMachine => "sync-machine",
    }

    /// Post catalog query or custom STEP fixture action in CLI parity scenarios.
    pub enum CliParityCatalogFixtureAction {
        ListPosts => "list-posts",
        InspectGrbl => "inspect-grbl",
        AttachStepFixture => "attach-step-fixture",
        RemoveStepFixture => "remove-step-fixture",
    }

    /// Verify-gcode parser option exercised in CLI parity scenarios.
    pub enum CliParityVerifyGcodeCase {
        InchFallback => "inch-fallback",
        AbsArc => "abs-arc",
    }

    /// Project or CAD query action exercised over MCP local automation.
    pub enum McpProjectQueryAction {
        ProjectNewPure2d => "project-new-pure-2d",
        ProjectSave => "project-save",
        ProjectSwapMilo => "project-swap-milo",
        MeasureEntities => "measure-entities",
        ReachAnalysis => "reach-analysis",
    }

    /// Setup, sketch, or sample catalog action exercised over MCP local automation.
    pub enum McpSetupCatalogAction {
        SetupInspect => "setup-inspect",
        SetupDuplicate => "setup-duplicate",
        SetupRenameSecondary => "setup-rename-secondary",
        SetupRemoveSecondary => "setup-remove-secondary",
        SketchCreate => "sketch-create",
        SampleCatalogList => "sample-catalog-list",
    }

    /// Fixture, keep-out, or tool library mutation exercised over MCP local automation.
    pub enum McpFixtureKeepoutToolAction {
        ViseAdd => "vise-add",
        ViseRemove => "vise-remove",
        KeepoutAdd => "keepout-add",
        KeepoutRemove => "keepout-remove",
        ToolAdd => "tool-add",
        ToolRemoveSpare => "tool-remove-spare",
    }

    /// Operation or bundle/backplot action exercised over MCP local automation.
    pub enum McpOpBundleAction {
        OpAddFacing => "op-add-facing",
        OpEditFacing => "op-edit-facing",
        OpRemoveFacing => "op-remove-facing",
        VerifyGcodeValid => "verify-gcode-valid",
        BundlePack => "bundle-pack",
        BundleUnpack => "bundle-unpack",
    }

    /// Rotary setup, WCS datum, or part pose action exercised over MCP local automation.
    pub enum McpRotaryPoseAction {
        RotaryCylinder => "rotary-cylinder",
        WcsDatums => "wcs-datums",
        RigidPoses => "rigid-poses",
        InvalidRotaryAxis => "invalid-rotary-axis",
    }

    /// Parametric sketch edit or removal action exercised over MCP local automation.
    pub enum McpSketchEditAction {
        TranslateCircle => "translate-circle",
        SetConstruction => "set-construction",
        ExtractFeatures => "extract-features",
        RemoveCircle => "remove-circle",
        RemoveSketch => "remove-sketch",
    }

    /// Profile domain managed via MCP automation (`machine` or `post`).
    pub enum McpProfileDomain {
        Machine => "machine",
        Post => "post",
    }

    /// Structured MCP error rejection probe across fixtures, wizards, and backplot.
    pub enum McpEdgeRejectCase {
        InvalidWorkholdingFixture => "invalid-workholding-fixture",
        UnknownWorkholdingWizard => "unknown-workholding-wizard",
        InvalidBackplotStock => "invalid-backplot-stock",
    }

    /// Extended stock simulation probe or export action exercised over MCP automation.
    pub enum McpSimProbeAction {
        RayProbesAndSmooth => "ray-probes-and-smooth",
        HoldingTabBridges => "holding-tab-bridges",
        ExportStockStl => "export-stock-stl",
    }
}
