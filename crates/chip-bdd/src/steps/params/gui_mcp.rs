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
    reg.register_param::<GuiModalKind>();
    reg.register_param::<InspectorTabKind>();
    reg.register_param::<InspectorTargetKind>();
    reg.register_param::<WorkspaceShortcutKind>();
    reg.register_param::<CliWorkflowKind>();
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

// ── GuiModalKind ─────────────────────────────────────────────────────────────────────────────────

/// Desktop modal dialog opened and audited for 10-frame layout stability and ASCII glyph hygiene
/// (`p44-m6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuiModalKind {
    ToolLibrary,
    MachineManager,
    PostProfileInspector,
    Settings,
    ProjectProperties,
    FlipJigWizard,
    FixturePlateWizard,
    SoftJawWizard,
    MeshImport,
    VectorImport,
    CommandPalette,
    ShortcutsCheatsheet,
    About,
    WelcomeModal,
}

impl GuiModalKind {
    /// Canonical `egui::Id::unique(...)` string for this modal's outer window/area rect.
    #[must_use]
    pub const fn window_id(self) -> &'static str {
        match self {
            Self::ToolLibrary => "chipcutter_tool_library_modal",
            Self::MachineManager => "chipcutter_machine_manager_modal",
            Self::PostProfileInspector => "chipcutter_post_profile_inspector_modal",
            Self::Settings => "chipcutter_application_settings_modal",
            Self::ProjectProperties => "chipcutter_project_properties_modal",
            Self::FlipJigWizard => "chipcutter_flip_jig_wizard_modal",
            Self::FixturePlateWizard => "chipcutter_fixture_plate_wizard_modal",
            Self::SoftJawWizard => "chipcutter_soft_jaw_wizard_modal",
            Self::MeshImport => "chipcutter_mesh_import_modal",
            Self::VectorImport => "chipcutter_vector_import_modal",
            Self::CommandPalette => "chipcutter_command_palette",
            Self::ShortcutsCheatsheet => "chipcutter_shortcut_cheatsheet",
            Self::About => "chipcutter_about_modal",
            Self::WelcomeModal => "chipcutter_welcome_modal",
        }
    }
}

impl StepParam for GuiModalKind {
    const TYPE_NAME: &'static str = "GuiModalKind";
    const VARIANTS: &'static [&'static str] = &[
        "tool-library",
        "machine-manager",
        "post-profile-inspector",
        "settings",
        "project-properties",
        "flip-jig-wizard",
        "fixture-plate-wizard",
        "soft-jaw-wizard",
        "mesh-import",
        "vector-import",
        "command-palette",
        "shortcuts-cheatsheet",
        "about",
        "welcome-modal",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tool-library" => Some(Self::ToolLibrary),
            "machine-manager" => Some(Self::MachineManager),
            "post-profile-inspector" => Some(Self::PostProfileInspector),
            "settings" => Some(Self::Settings),
            "project-properties" => Some(Self::ProjectProperties),
            "flip-jig-wizard" => Some(Self::FlipJigWizard),
            "fixture-plate-wizard" => Some(Self::FixturePlateWizard),
            "soft-jaw-wizard" => Some(Self::SoftJawWizard),
            "mesh-import" => Some(Self::MeshImport),
            "vector-import" => Some(Self::VectorImport),
            "command-palette" => Some(Self::CommandPalette),
            "shortcuts-cheatsheet" => Some(Self::ShortcutsCheatsheet),
            "about" => Some(Self::About),
            "welcome-modal" => Some(Self::WelcomeModal),
            _ => None,
        }
    }
}

// ── InspectorTabKind ─────────────────────────────────────────────────────────────────────────────

/// Desktop inspector or workspace pane tab workflow exercised headlessly (`p44-m6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InspectorTabKind {
    Passes25dAndSpecialty,
    Passes3dAndRotary,
    OpSharedTabsAndAdvisor,
    SetupAllTabs,
    SketchAuthoring,
    SimulationHud,
    GCodePreview,
    DiagnosticsLog,
    BackplotInspector,
    KeepoutInspector,
}

impl StepParam for InspectorTabKind {
    const TYPE_NAME: &'static str = "InspectorTabKind";
    const VARIANTS: &'static [&'static str] = &[
        "passes-25d-and-specialty",
        "passes-3d-and-rotary",
        "op-shared-tabs-and-advisor",
        "setup-all-tabs",
        "sketch-authoring",
        "simulation-hud",
        "gcode-preview",
        "diagnostics-log",
        "backplot-inspector",
        "keepout-inspector",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "passes-25d-and-specialty" => Some(Self::Passes25dAndSpecialty),
            "passes-3d-and-rotary" => Some(Self::Passes3dAndRotary),
            "op-shared-tabs-and-advisor" => Some(Self::OpSharedTabsAndAdvisor),
            "setup-all-tabs" => Some(Self::SetupAllTabs),
            "sketch-authoring" => Some(Self::SketchAuthoring),
            "simulation-hud" => Some(Self::SimulationHud),
            "gcode-preview" => Some(Self::GCodePreview),
            "diagnostics-log" => Some(Self::DiagnosticsLog),
            "backplot-inspector" => Some(Self::BackplotInspector),
            "keepout-inspector" => Some(Self::KeepoutInspector),
            _ => None,
        }
    }
}

// ── InspectorTargetKind ──────────────────────────────────────────────────────────────────────────

/// Active desktop workspace target bound to an [`InspectorTabKind`] step (`p44-m6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InspectorTargetKind {
    Operation,
    Setup,
    Sketch,
    Workspace,
    Backplot,
    KeepOutRegion,
}

impl StepParam for InspectorTargetKind {
    const TYPE_NAME: &'static str = "InspectorTargetKind";
    const VARIANTS: &'static [&'static str] = &[
        "operation",
        "setup",
        "sketch",
        "workspace",
        "backplot",
        "keep-out-region",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "operation" => Some(Self::Operation),
            "setup" => Some(Self::Setup),
            "sketch" => Some(Self::Sketch),
            "workspace" => Some(Self::Workspace),
            "backplot" => Some(Self::Backplot),
            "keep-out-region" => Some(Self::KeepOutRegion),
            _ => None,
        }
    }
}

// ── WorkspaceShortcutKind ────────────────────────────────────────────────────────────────────────

/// Desktop keyboard shortcut, 3D gizmo drag, and viewport overlay interaction workflow (`p44-m6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceShortcutKind {
    CommandPaletteAndEscapeCascade,
    PartGizmoTranslateRotate,
    ViewportOverlaysAndTabPick,
}

impl StepParam for WorkspaceShortcutKind {
    const TYPE_NAME: &'static str = "WorkspaceShortcutKind";
    const VARIANTS: &'static [&'static str] = &[
        "command-palette-and-escape-cascade",
        "part-gizmo-translate-rotate",
        "viewport-overlays-and-tab-pick",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "command-palette-and-escape-cascade" => Some(Self::CommandPaletteAndEscapeCascade),
            "part-gizmo-translate-rotate" => Some(Self::PartGizmoTranslateRotate),
            "viewport-overlays-and-tab-pick" => Some(Self::ViewportOverlaysAndTabPick),
            _ => None,
        }
    }
}

// ── CliWorkflowKind ──────────────────────────────────────────────────────────────────────────────

/// End-to-end command-line subcommand and flag parity workflows exercised in `p44-m5`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CliWorkflowKind {
    ProjectAndSetupCrud,
    OpAndKeepoutCrud,
    ToolsFullCrud,
    WorkholdingAndSamples,
    VerifyGcodeFlags,
    ValidateSimMeasureFlags,
}

impl StepParam for CliWorkflowKind {
    const TYPE_NAME: &'static str = "CliWorkflowKind";
    const VARIANTS: &'static [&'static str] = &[
        "project-and-setup-crud",
        "op-and-keepout-crud",
        "tools-full-crud",
        "workholding-and-samples",
        "verify-gcode-flags",
        "validate-sim-measure-flags",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "project-and-setup-crud" => Some(Self::ProjectAndSetupCrud),
            "op-and-keepout-crud" => Some(Self::OpAndKeepoutCrud),
            "tools-full-crud" => Some(Self::ToolsFullCrud),
            "workholding-and-samples" => Some(Self::WorkholdingAndSamples),
            "verify-gcode-flags" => Some(Self::VerifyGcodeFlags),
            "validate-sim-measure-flags" => Some(Self::ValidateSimMeasureFlags),
            _ => None,
        }
    }
}
