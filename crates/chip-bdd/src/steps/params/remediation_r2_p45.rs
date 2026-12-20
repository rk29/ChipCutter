//! Closed-set [`StepParam`] domain enums for command-line automation scenarios
//! covering setups, model transforms, shop profiles, operations, and workholding.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<CliStockMode>();
    reg.register_param::<CliTransformScope>();
    reg.register_param::<CliProfileDomain>();
    reg.register_param::<CliOpStrategyFamily>();
    reg.register_param::<CliFixtureKind>();
    reg.register_param::<CliWorkholdingWizardKind>();
}

// ── CliStockMode ─────────────────────────────────────────────────────────────────────────────────

/// Setup stock geometry shape mode configured via `chipcutter setup set-stock --mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliStockMode {
    RelativeBox,
    FixedBox,
    RelativeCylinder,
    FixedCylinder,
}

impl CliStockMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RelativeBox => "relative-box",
            Self::FixedBox => "fixed-box",
            Self::RelativeCylinder => "relative-cylinder",
            Self::FixedCylinder => "fixed-cylinder",
        }
    }
}

impl StepParam for CliStockMode {
    const TYPE_NAME: &'static str = "CliStockMode";
    const VARIANTS: &'static [&'static str] = &[
        "relative-box",
        "fixed-box",
        "relative-cylinder",
        "fixed-cylinder",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "relative-box" => Some(Self::RelativeBox),
            "fixed-box" => Some(Self::FixedBox),
            "relative-cylinder" => Some(Self::RelativeCylinder),
            "fixed-cylinder" => Some(Self::FixedCylinder),
            _ => None,
        }
    }
}

// ── CliTransformScope ────────────────────────────────────────────────────────────────────────────

/// Target scope for command-line CAD model / setup pose transformation commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliTransformScope {
    ProjectModel,
    SetupPose,
    PartPlacement,
}

impl CliTransformScope {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProjectModel => "project-model",
            Self::SetupPose => "setup-pose",
            Self::PartPlacement => "part-placement",
        }
    }
}

impl StepParam for CliTransformScope {
    const TYPE_NAME: &'static str = "CliTransformScope";
    const VARIANTS: &'static [&'static str] = &["project-model", "setup-pose", "part-placement"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "project-model" => Some(Self::ProjectModel),
            "setup-pose" => Some(Self::SetupPose),
            "part-placement" => Some(Self::PartPlacement),
            _ => None,
        }
    }
}

// ── CliProfileDomain ─────────────────────────────────────────────────────────────────────────────

/// Shop configuration profile domain managed via `posts` or `machines` CLI subcommands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliProfileDomain {
    PostProcessor,
    MachineDefinition,
}

impl CliProfileDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PostProcessor => "post-processor",
            Self::MachineDefinition => "machine-definition",
        }
    }
}

impl StepParam for CliProfileDomain {
    const TYPE_NAME: &'static str = "CliProfileDomain";
    const VARIANTS: &'static [&'static str] = &["post-processor", "machine-definition"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "post-processor" => Some(Self::PostProcessor),
            "machine-definition" => Some(Self::MachineDefinition),
            _ => None,
        }
    }
}

// ── CliOpStrategyFamily ──────────────────────────────────────────────────────────────────────────

/// Machining strategy family exercised via `chipcutter op add` and `op edit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliOpStrategyFamily {
    Milling2d,
    Surfacing3d,
    SpecialtyCutting,
    RotaryIndexing,
}

impl CliOpStrategyFamily {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Milling2d => "2d-milling",
            Self::Surfacing3d => "3d-surfacing",
            Self::SpecialtyCutting => "specialty-cutting",
            Self::RotaryIndexing => "rotary-indexing",
        }
    }
}

impl StepParam for CliOpStrategyFamily {
    const TYPE_NAME: &'static str = "CliOpStrategyFamily";
    const VARIANTS: &'static [&'static str] = &[
        "2d-milling",
        "3d-surfacing",
        "specialty-cutting",
        "rotary-indexing",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "2d-milling" => Some(Self::Milling2d),
            "3d-surfacing" => Some(Self::Surfacing3d),
            "specialty-cutting" => Some(Self::SpecialtyCutting),
            "rotary-indexing" => Some(Self::RotaryIndexing),
            _ => None,
        }
    }
}

// ── CliFixtureKind ───────────────────────────────────────────────────────────────────────────────

/// Parametric workholding fixture kind managed via `chipcutter workholding add-*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliFixtureKind {
    Vise,
    Clamp,
    Spoilboard,
    VBlock,
    Parallels,
    Block123,
    Rotary,
}

impl CliFixtureKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vise => "vise",
            Self::Clamp => "clamp",
            Self::Spoilboard => "spoilboard",
            Self::VBlock => "vblock",
            Self::Parallels => "parallels",
            Self::Block123 => "block-123",
            Self::Rotary => "rotary",
        }
    }
}

impl StepParam for CliFixtureKind {
    const TYPE_NAME: &'static str = "CliFixtureKind";
    const VARIANTS: &'static [&'static str] = &[
        "vise",
        "clamp",
        "spoilboard",
        "vblock",
        "parallels",
        "block-123",
        "rotary",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "vise" => Some(Self::Vise),
            "clamp" => Some(Self::Clamp),
            "spoilboard" => Some(Self::Spoilboard),
            "vblock" => Some(Self::VBlock),
            "parallels" => Some(Self::Parallels),
            "block-123" => Some(Self::Block123),
            "rotary" => Some(Self::Rotary),
            _ => None,
        }
    }
}

// ── CliWorkholdingWizardKind ─────────────────────────────────────────────────────────────────────

/// Multi-setup workholding wizard subcommand under `chipcutter workholding`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliWorkholdingWizardKind {
    FlipJig,
    PlateFlip,
    SoftJaws,
}

impl CliWorkholdingWizardKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FlipJig => "flip-jig",
            Self::PlateFlip => "plate-flip",
            Self::SoftJaws => "soft-jaws",
        }
    }
}

impl StepParam for CliWorkholdingWizardKind {
    const TYPE_NAME: &'static str = "CliWorkholdingWizardKind";
    const VARIANTS: &'static [&'static str] = &["flip-jig", "plate-flip", "soft-jaws"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flip-jig" => Some(Self::FlipJig),
            "plate-flip" => Some(Self::PlateFlip),
            "soft-jaws" => Some(Self::SoftJaws),
            _ => None,
        }
    }
}
