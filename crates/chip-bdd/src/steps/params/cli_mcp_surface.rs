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
}
