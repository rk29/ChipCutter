//! Closed-set [`StepParam`] domain enums for Phase 45 Milestone `p45-m5` honest CLI human-output /
//! error-exit scenarios and MCP HTTP session / transport / executor error scenarios (`equivalence-class value discipline` &
//! `the reusable step-library rule`).

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<CliHumanInspectCmd>();
    reg.register_param::<CliHumanCatalogCmd>();
    reg.register_param::<CliHumanPipelineCmd>();
    reg.register_param::<CliErrorCase>();
    reg.register_param::<McpHttpRejectCase>();
    reg.register_param::<McpExecutorErrorCase>();
}

// ── CliHumanInspectCmd ───────────────────────────────────────────────────────────────────────────

/// Human-readable CLI inspection command exercised without `--json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliHumanInspectCmd {
    Inspect,
    SetupInspect,
    OpInspect,
    Measure,
    Validate,
}

impl CliHumanInspectCmd {
    pub const ALL: [Self; 5] = [
        Self::Inspect,
        Self::SetupInspect,
        Self::OpInspect,
        Self::Measure,
        Self::Validate,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inspect => "inspect",
            Self::SetupInspect => "setup-inspect",
            Self::OpInspect => "op-inspect",
            Self::Measure => "measure",
            Self::Validate => "validate",
        }
    }
}

impl StepParam for CliHumanInspectCmd {
    const TYPE_NAME: &'static str = "CliHumanInspectCmd";
    const VARIANTS: &'static [&'static str] = &[
        "inspect",
        "setup-inspect",
        "op-inspect",
        "measure",
        "validate",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "inspect" => Some(Self::Inspect),
            "setup-inspect" => Some(Self::SetupInspect),
            "op-inspect" => Some(Self::OpInspect),
            "measure" => Some(Self::Measure),
            "validate" => Some(Self::Validate),
            _ => None,
        }
    }
}

// ── CliHumanCatalogCmd ───────────────────────────────────────────────────────────────────────────

/// Human-readable CLI shop-catalog listing command exercised without `--json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliHumanCatalogCmd {
    Tools,
    Machines,
    Posts,
    Materials,
    Samples,
}

impl CliHumanCatalogCmd {
    pub const ALL: [Self; 5] = [
        Self::Tools,
        Self::Machines,
        Self::Posts,
        Self::Materials,
        Self::Samples,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tools => "tools-list",
            Self::Machines => "machines-list",
            Self::Posts => "posts-list",
            Self::Materials => "materials-list",
            Self::Samples => "samples-list",
        }
    }
}

impl StepParam for CliHumanCatalogCmd {
    const TYPE_NAME: &'static str = "CliHumanCatalogCmd";
    const VARIANTS: &'static [&'static str] = &[
        "tools-list",
        "machines-list",
        "posts-list",
        "materials-list",
        "samples-list",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tools-list" => Some(Self::Tools),
            "machines-list" => Some(Self::Machines),
            "posts-list" => Some(Self::Posts),
            "materials-list" => Some(Self::Materials),
            "samples-list" => Some(Self::Samples),
            _ => None,
        }
    }
}

// ── CliHumanPipelineCmd ──────────────────────────────────────────────────────────────────────────

/// Human-readable CLI CAM execution, verification, and posting command exercised without `--json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliHumanPipelineCmd {
    Generate,
    Sim,
    Advisor,
    VerifyGcode,
    Post,
}

impl CliHumanPipelineCmd {
    pub const ALL: [Self; 5] = [
        Self::Generate,
        Self::Sim,
        Self::Advisor,
        Self::VerifyGcode,
        Self::Post,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Generate => "generate",
            Self::Sim => "sim",
            Self::Advisor => "advisor",
            Self::VerifyGcode => "verify-gcode",
            Self::Post => "post",
        }
    }
}

impl StepParam for CliHumanPipelineCmd {
    const TYPE_NAME: &'static str = "CliHumanPipelineCmd";
    const VARIANTS: &'static [&'static str] =
        &["generate", "sim", "advisor", "verify-gcode", "post"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "generate" => Some(Self::Generate),
            "sim" => Some(Self::Sim),
            "advisor" => Some(Self::Advisor),
            "verify-gcode" => Some(Self::VerifyGcode),
            "post" => Some(Self::Post),
            _ => None,
        }
    }
}

// ── CliErrorCase ─────────────────────────────────────────────────────────────────────────────────

/// Negative CLI error-exit condition verifying non-zero status and actionable stderr messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliErrorCase {
    MissingProjectFile,
    UnknownSetupId,
    UnknownOperationId,
    UnknownToolId,
    UnknownMachineId,
    UnknownPostId,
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

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingProjectFile => "missing-project-file",
            Self::UnknownSetupId => "unknown-setup-id",
            Self::UnknownOperationId => "unknown-operation-id",
            Self::UnknownToolId => "unknown-tool-id",
            Self::UnknownMachineId => "unknown-machine-id",
            Self::UnknownPostId => "unknown-post-id",
        }
    }
}

impl StepParam for CliErrorCase {
    const TYPE_NAME: &'static str = "CliErrorCase";
    const VARIANTS: &'static [&'static str] = &[
        "missing-project-file",
        "unknown-setup-id",
        "unknown-operation-id",
        "unknown-tool-id",
        "unknown-machine-id",
        "unknown-post-id",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "missing-project-file" => Some(Self::MissingProjectFile),
            "unknown-setup-id" => Some(Self::UnknownSetupId),
            "unknown-operation-id" => Some(Self::UnknownOperationId),
            "unknown-tool-id" => Some(Self::UnknownToolId),
            "unknown-machine-id" => Some(Self::UnknownMachineId),
            "unknown-post-id" => Some(Self::UnknownPostId),
            _ => None,
        }
    }
}

// ── McpHttpRejectCase ────────────────────────────────────────────────────────────────────────────

/// Negative MCP HTTP transport security or protocol framing rejection probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum McpHttpRejectCase {
    MalformedPayload,
    UnknownMethod,
    InvalidSessionToken,
    DisallowedBrowserOrigin,
    NonLocalHostHeader,
}

impl McpHttpRejectCase {
    pub const ALL: [Self; 5] = [
        Self::MalformedPayload,
        Self::UnknownMethod,
        Self::InvalidSessionToken,
        Self::DisallowedBrowserOrigin,
        Self::NonLocalHostHeader,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MalformedPayload => "malformed-payload",
            Self::UnknownMethod => "unknown-method",
            Self::InvalidSessionToken => "invalid-session-token",
            Self::DisallowedBrowserOrigin => "disallowed-browser-origin",
            Self::NonLocalHostHeader => "non-local-host-header",
        }
    }
}

impl StepParam for McpHttpRejectCase {
    const TYPE_NAME: &'static str = "McpHttpRejectCase";
    const VARIANTS: &'static [&'static str] = &[
        "malformed-payload",
        "unknown-method",
        "invalid-session-token",
        "disallowed-browser-origin",
        "non-local-host-header",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "malformed-payload" => Some(Self::MalformedPayload),
            "unknown-method" => Some(Self::UnknownMethod),
            "invalid-session-token" => Some(Self::InvalidSessionToken),
            "disallowed-browser-origin" => Some(Self::DisallowedBrowserOrigin),
            "non-local-host-header" => Some(Self::NonLocalHostHeader),
            _ => None,
        }
    }
}

// ── McpExecutorErrorCase ─────────────────────────────────────────────────────────────────────────

/// Negative MCP executor, resource, prompt, or read-only write-gate error condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum McpExecutorErrorCase {
    UnopenedProject,
    MissingIdentifier,
    UnknownResource,
    UnknownPrompt,
    ReadOnlyWriteAttempt,
}

impl McpExecutorErrorCase {
    pub const ALL: [Self; 5] = [
        Self::UnopenedProject,
        Self::MissingIdentifier,
        Self::UnknownResource,
        Self::UnknownPrompt,
        Self::ReadOnlyWriteAttempt,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnopenedProject => "unopened-project",
            Self::MissingIdentifier => "missing-identifier",
            Self::UnknownResource => "unknown-resource",
            Self::UnknownPrompt => "unknown-prompt",
            Self::ReadOnlyWriteAttempt => "read-only-write-attempt",
        }
    }
}

impl StepParam for McpExecutorErrorCase {
    const TYPE_NAME: &'static str = "McpExecutorErrorCase";
    const VARIANTS: &'static [&'static str] = &[
        "unopened-project",
        "missing-identifier",
        "unknown-resource",
        "unknown-prompt",
        "read-only-write-attempt",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unopened-project" => Some(Self::UnopenedProject),
            "missing-identifier" => Some(Self::MissingIdentifier),
            "unknown-resource" => Some(Self::UnknownResource),
            "unknown-prompt" => Some(Self::UnknownPrompt),
            "read-only-write-attempt" => Some(Self::ReadOnlyWriteAttempt),
            _ => None,
        }
    }
}
