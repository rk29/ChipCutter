//! Closed-set [`StepParam`] domain enums for command completeness, report schema parity,
//! advisor severity scope, and machine setup library commands.

use crate::{registry::StepRegistry, template::StepParam};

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

/// Registers all command-completeness, DTO parity, advisor scope, and machine library enums.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<CliWorkholdingCompletenessAction>();
    reg.register_param::<CliKeepoutCompletenessAction>();
    reg.register_param::<CliSketchCompletenessAction>();
    reg.register_param::<CliCompletenessFault>();
    reg.register_param::<CanonicalDtoReportKind>();
    reg.register_param::<AdvisorFixScope>();
    reg.register_param::<MachineSetupCatalogKind>();
}
