//! Closed-set [`StepParam`] domain enums for GUI, Project Browser, Workspace, Undo/Redo, and MCP
//! automation BDD step templates.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ViewportPickRole>();
    reg.register_param::<BrowserDupTarget>();
    reg.register_param::<AutomationServerMode>();
    reg.register_param::<UndoRestoreScope>();
    reg.register_param::<FormulaInputKind>();
    reg.register_param::<GalleryFilterAction>();
    reg.register_param::<BrowserProjectFixture>();
    reg.register_param::<BrowserHoverTarget>();
    reg.register_param::<BrowserRowKind>();
    reg.register_param::<BrowserRowToggleControl>();
    reg.register_param::<InlineRenameAction>();
    reg.register_param::<InlineRenameOutcome>();
    reg.register_param::<HistoryAction>();
    reg.register_param::<HistoryRestoreAction>();
    reg.register_param::<McpToolGroup>();
    reg.register_param::<McpResourceKind>();
    reg.register_param::<McpPromptKind>();
    reg.register_param::<McpWritePolicy>();
}

// ── ViewportPickRole ─────────────────────────────────────────────────────────────────────────────

/// Target role for 3D viewport CAD geometry picking (`cutting` vs `keep-out`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportPickRole {
    Cutting,
    KeepOut,
}

impl StepParam for ViewportPickRole {
    const TYPE_NAME: &'static str = "ViewportPickRole";
    const VARIANTS: &'static [&'static str] = &["cutting", "keep-out"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "cutting" => Some(Self::Cutting),
            "keep-out" => Some(Self::KeepOut),
            _ => None,
        }
    }
}

// ── BrowserDupTarget ─────────────────────────────────────────────────────────────────────────────

/// Project Browser tree item duplicated via its context menu (`fixture` vs `setup`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserDupTarget {
    Fixture,
    Setup,
}

impl StepParam for BrowserDupTarget {
    const TYPE_NAME: &'static str = "BrowserDupTarget";
    const VARIANTS: &'static [&'static str] = &["fixture", "setup"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fixture" => Some(Self::Fixture),
            "setup" => Some(Self::Setup),
            _ => None,
        }
    }
}

// ── AutomationServerMode ─────────────────────────────────────────────────────────────────────────

/// Embedded desktop MCP automation server binding/auth configuration mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationServerMode {
    Local,
    AuthenticatedNetwork,
    UnauthenticatedNetwork,
}

impl StepParam for AutomationServerMode {
    const TYPE_NAME: &'static str = "AutomationServerMode";
    const VARIANTS: &'static [&'static str] =
        &["local", "authenticated-network", "unauthenticated-network"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "local" => Some(Self::Local),
            "authenticated-network" => Some(Self::AuthenticatedNetwork),
            "unauthenticated-network" => Some(Self::UnauthenticatedNetwork),
            _ => None,
        }
    }
}

// ── UndoRestoreScope ─────────────────────────────────────────────────────────────────────────────

/// Target state verified after invoking Undo (`cutting preset` vs `project state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoRestoreScope {
    CuttingPreset,
    ProjectState,
}

impl StepParam for UndoRestoreScope {
    const TYPE_NAME: &'static str = "UndoRestoreScope";
    const VARIANTS: &'static [&'static str] = &["cutting-preset", "project-state"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "cutting-preset" => Some(Self::CuttingPreset),
            "project-state" => Some(Self::ProjectState),
            _ => None,
        }
    }
}

// ── FormulaInputKind ─────────────────────────────────────────────────────────────────────────────

/// Formula expression input test case (`valid mixed-unit and variable` vs `invalid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaInputKind {
    ValidMixedUnitAndVariables,
    InvalidExpression,
}

impl StepParam for FormulaInputKind {
    const TYPE_NAME: &'static str = "FormulaInputKind";
    const VARIANTS: &'static [&'static str] = &[
        "valid-mixed-unit-and-variable-formulas",
        "invalid-formula-expression",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "valid-mixed-unit-and-variable-formulas" => Some(Self::ValidMixedUnitAndVariables),
            "invalid-formula-expression" => Some(Self::InvalidExpression),
            _ => None,
        }
    }
}

// ── GalleryFilterAction ──────────────────────────────────────────────────────────────────────────

/// Sample Projects Gallery filter interaction step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryFilterAction {
    SwitchCategories,
    SearchQuery,
    ClearFilter,
}

impl StepParam for GalleryFilterAction {
    const TYPE_NAME: &'static str = "GalleryFilterAction";
    const VARIANTS: &'static [&'static str] = &[
        "switching-category-filters",
        "entering-search-query",
        "clearing-filter",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "switching-category-filters" => Some(Self::SwitchCategories),
            "entering-search-query" => Some(Self::SearchQuery),
            "clearing-filter" => Some(Self::ClearFilter),
            _ => None,
        }
    }
}

// ── BrowserProjectFixture ────────────────────────────────────────────────────────────────────────

/// Preconfigured Project Browser workspace fixture for GUI interaction scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserProjectFixture {
    HiddenOperation,
    NamedOperation,
    KeepOutAndSetups,
    Sketch,
    ContextMenuItems,
    InspectorSelectionHierarchy,
    MultipleReorderableSections,
}

impl StepParam for BrowserProjectFixture {
    const TYPE_NAME: &'static str = "BrowserProjectFixture";
    const VARIANTS: &'static [&'static str] = &[
        "hidden-operation",
        "named-operation",
        "keep-out-region-and-setups",
        "sketch",
        "context-menu-items",
        "inspector-selection-hierarchy",
        "multiple-reorderable-sections",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "hidden-operation" => Some(Self::HiddenOperation),
            "named-operation" => Some(Self::NamedOperation),
            "keep-out-region-and-setups" => Some(Self::KeepOutAndSetups),
            "sketch" => Some(Self::Sketch),
            "context-menu-items" => Some(Self::ContextMenuItems),
            "inspector-selection-hierarchy" => Some(Self::InspectorSelectionHierarchy),
            "multiple-reorderable-sections" => Some(Self::MultipleReorderableSections),
            _ => None,
        }
    }
}

// ── BrowserHoverTarget ───────────────────────────────────────────────────────────────────────────

/// Target Project Browser row or control hovered during hover-stationarity tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserHoverTarget {
    HiddenOpVisibility,
    KeepOutSuppression,
    SingleSetupRow,
    FirstSetupRowAfterAddingSecond,
    SketchVisibility,
}

impl StepParam for BrowserHoverTarget {
    const TYPE_NAME: &'static str = "BrowserHoverTarget";
    const VARIANTS: &'static [&'static str] = &[
        "hidden-operation-visibility-control",
        "keep-out-region-suppression-control",
        "single-setup-row",
        "first-setup-row-after-adding-second",
        "sketch-visibility-control",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "hidden-operation-visibility-control" => Some(Self::HiddenOpVisibility),
            "keep-out-region-suppression-control" => Some(Self::KeepOutSuppression),
            "single-setup-row" => Some(Self::SingleSetupRow),
            "first-setup-row-after-adding-second" => Some(Self::FirstSetupRowAfterAddingSecond),
            "sketch-visibility-control" => Some(Self::SketchVisibility),
            _ => None,
        }
    }
}

// ── BrowserRowKind ───────────────────────────────────────────────────────────────────────────────

/// Project Browser tree row category verified for hover-control stationarity and leftmost Delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserRowKind {
    Operation,
    KeepOutRegion,
    Setup,
    Sketch,
}

impl StepParam for BrowserRowKind {
    const TYPE_NAME: &'static str = "BrowserRowKind";
    const VARIANTS: &'static [&'static str] = &["operation", "keep-out-region", "setup", "sketch"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "operation" => Some(Self::Operation),
            "keep-out-region" => Some(Self::KeepOutRegion),
            "setup" => Some(Self::Setup),
            "sketch" => Some(Self::Sketch),
            _ => None,
        }
    }
}

// ── BrowserRowToggleControl ──────────────────────────────────────────────────────────────────────

/// Project Browser row status toggle control clicked to verify safe non-destructive toggling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserRowToggleControl {
    OperationVisibility,
    KeepOutSuppression,
    SketchVisibility,
}

impl StepParam for BrowserRowToggleControl {
    const TYPE_NAME: &'static str = "BrowserRowToggleControl";
    const VARIANTS: &'static [&'static str] = &[
        "operation-visibility-control",
        "keep-out-suppression-control",
        "sketch-visibility-control",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "operation-visibility-control" => Some(Self::OperationVisibility),
            "keep-out-suppression-control" => Some(Self::KeepOutSuppression),
            "sketch-visibility-control" => Some(Self::SketchVisibility),
            _ => None,
        }
    }
}

// ── InlineRenameAction ───────────────────────────────────────────────────────────────────────────

/// Inline rename completion gesture in the Project Browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineRenameAction {
    CancelWithEscape,
    CommitWithEnter,
}

impl StepParam for InlineRenameAction {
    const TYPE_NAME: &'static str = "InlineRenameAction";
    const VARIANTS: &'static [&'static str] = &["canceling-with-escape", "committing-with-enter"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "canceling-with-escape" => Some(Self::CancelWithEscape),
            "committing-with-enter" => Some(Self::CommitWithEnter),
            _ => None,
        }
    }
}

// ── InlineRenameOutcome ──────────────────────────────────────────────────────────────────────────

/// Expected operation-name outcome after finishing inline rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineRenameOutcome {
    CancelsAndPreservesOriginal,
    CommitsAndAppliesNew,
}

impl StepParam for InlineRenameOutcome {
    const TYPE_NAME: &'static str = "InlineRenameOutcome";
    const VARIANTS: &'static [&'static str] =
        &["cancels-and-preserves-original", "commits-and-applies-new"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "cancels-and-preserves-original" => Some(Self::CancelsAndPreservesOriginal),
            "commits-and-applies-new" => Some(Self::CommitsAndAppliesNew),
            _ => None,
        }
    }
}

// ── HistoryAction ────────────────────────────────────────────────────────────────────────────────

/// Document history traversal command (`Undo` vs `Redo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryAction {
    Undo,
    Redo,
}

impl StepParam for HistoryAction {
    const TYPE_NAME: &'static str = "HistoryAction";
    const VARIANTS: &'static [&'static str] = &["undo", "redo"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "undo" => Some(Self::Undo),
            "redo" => Some(Self::Redo),
            _ => None,
        }
    }
}

// ── HistoryRestoreAction ─────────────────────────────────────────────────────────────────────────

/// History restoration assertion subject (`Undo restores` vs `Undo and Redo restore`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryRestoreAction {
    UndoRestores,
    UndoAndRedoRestore,
}

impl StepParam for HistoryRestoreAction {
    const TYPE_NAME: &'static str = "HistoryRestoreAction";
    const VARIANTS: &'static [&'static str] = &["undo-restores", "undo-and-redo-restore"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "undo-restores" => Some(Self::UndoRestores),
            "undo-and-redo-restore" => Some(Self::UndoAndRedoRestore),
            _ => None,
        }
    }
}

// ── McpToolGroup ─────────────────────────────────────────────────────────────────────────────────

/// Grouped MCP automation tool workflow families exercised end-to-end (`p44-m1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpToolGroup {
    ProjectCadReach,
    SetupsWorkholdingKeepouts,
    ToolsOpsAdvisorBackplot,
    GuiFocusAndBackplot,
}

impl StepParam for McpToolGroup {
    const TYPE_NAME: &'static str = "McpToolGroup";
    const VARIANTS: &'static [&'static str] = &[
        "project-cad-reach",
        "setups-workholding-keepouts",
        "tools-ops-advisor-backplot",
        "gui-focus-and-backplot",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "project-cad-reach" => Some(Self::ProjectCadReach),
            "setups-workholding-keepouts" => Some(Self::SetupsWorkholdingKeepouts),
            "tools-ops-advisor-backplot" => Some(Self::ToolsOpsAdvisorBackplot),
            "gui-focus-and-backplot" => Some(Self::GuiFocusAndBackplot),
            _ => None,
        }
    }
}

// ── McpResourceKind ──────────────────────────────────────────────────────────────────────────────

/// MCP resource catalog groups (`project-and-catalog` static vs `setup-and-operation` templates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpResourceKind {
    ProjectAndCatalog,
    SetupAndOperation,
}

impl StepParam for McpResourceKind {
    const TYPE_NAME: &'static str = "McpResourceKind";
    const VARIANTS: &'static [&'static str] = &["project-and-catalog", "setup-and-operation"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "project-and-catalog" => Some(Self::ProjectAndCatalog),
            "setup-and-operation" => Some(Self::SetupAndOperation),
            _ => None,
        }
    }
}

// ── McpPromptKind ────────────────────────────────────────────────────────────────────────────────

/// MCP guided machinist prompt template selector (`p44-m1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpPromptKind {
    GuidedMachiningTemplates,
}

impl StepParam for McpPromptKind {
    const TYPE_NAME: &'static str = "McpPromptKind";
    const VARIANTS: &'static [&'static str] = &["guided-machining-templates"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "guided-machining-templates" => Some(Self::GuidedMachiningTemplates),
            _ => None,
        }
    }
}

// ── McpWritePolicy ───────────────────────────────────────────────────────────────────────────────

/// MCP server write-gating policy (`read-only` default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpWritePolicy {
    ReadOnly,
}

impl StepParam for McpWritePolicy {
    const TYPE_NAME: &'static str = "McpWritePolicy";
    const VARIANTS: &'static [&'static str] = &["read-only"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "read-only" => Some(Self::ReadOnly),
            _ => None,
        }
    }
}
